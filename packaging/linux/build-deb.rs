// SPDX-License-Identifier: AGPL-3.0-or-later
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::SystemTime;

const PKG: &str = "gpui-file-explorer";
const MAINTAINER_SCRIPTS: [&str; 2] = ["postinst", "postrm"];

fn usage() -> &'static str {
  "使い方: packaging/linux/build-deb.rs [オプション]\n\n\
オプション:\n\
  -o, --output-dir DIR  出力先（既定: packaging/linux/build）\n\
      --skip-build      release バイナリを再ビルドせず既存のものを使う\n                        \
（ソースより古い場合は拒否。app/native-libs/ は対象外）\n\
      --verify          既存ステージと .deb を現行ソース・メタデータと\n                        \
非破壊で照合（ビルド・コピー・削除なし、出力先も作らない）\n\
      --dry-run         解決済みパスと実行計画のみ表示\n\
  -h, --help            このヘルプを表示\n\n\
root では実行できません（dpkg-deb --root-owner-group が所有権を設定します）。\n"
}

fn find_repo_root() -> Result<PathBuf, String> {
  let mut starts = Vec::new();
  if let Ok(exe) = env::current_exe() {
    if let Some(parent) = exe.parent() {
      starts.push(parent.to_path_buf());
    }
  }
  if let Ok(cwd) = env::current_dir() {
    starts.push(cwd);
  }
  for start in starts {
    let mut path = start.as_path();
    loop {
      if path.join("Cargo.toml").is_file() && path.join("app/Cargo.toml").is_file() && path.join("packaging/linux").is_dir() {
        return fs::canonicalize(path).map_err(|e| e.to_string());
      }
      match path.parent() {
        Some(parent) => path = parent,
        None => break,
      }
    }
  }
  Err("repository root not found".to_string())
}

fn is_executable(path: &Path) -> bool {
  fs::metadata(path).map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

fn find_in_path(program: &str) -> Option<PathBuf> {
  if program.contains('/') {
    let path = Path::new(program);
    return if is_executable(path) { Some(path.to_path_buf()) } else { None };
  }
  let paths = env::var_os("PATH")?;
  for dir in env::split_paths(&paths) {
    let dir = if dir.as_os_str().is_empty() { PathBuf::from(".") } else { dir };
    let candidate = dir.join(program);
    if is_executable(&candidate) {
      return Some(candidate);
    }
  }
  None
}

fn capture_command(program: &str, args: &[&str]) -> Result<String, String> {
  let output = Command::new(program)
    .args(args)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .output()
    .map_err(|e| format!("failed to run {program}: {e}"))?;
  if !output.status.success() {
    return Err(format!("{program} failed with {}", output.status));
  }
  Ok(String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string())
}

fn files_equal(a: &Path, b: &Path) -> Result<bool, String> {
  let meta_a = fs::metadata(a).map_err(|e| format!("{}: {e}", a.display()))?;
  let meta_b = fs::metadata(b).map_err(|e| format!("{}: {e}", b.display()))?;
  if meta_a.len() != meta_b.len() {
    return Ok(false);
  }
  let mut reader_a = BufReader::new(File::open(a).map_err(|e| format!("{}: {e}", a.display()))?);
  let mut reader_b = BufReader::new(File::open(b).map_err(|e| format!("{}: {e}", b.display()))?);
  let mut buf_a = [0u8; 8192];
  let mut buf_b = [0u8; 8192];
  loop {
    let read_a = fill_buffer(&mut reader_a, &mut buf_a).map_err(|e| format!("{}: {e}", a.display()))?;
    let read_b = fill_buffer(&mut reader_b, &mut buf_b).map_err(|e| format!("{}: {e}", b.display()))?;
    if read_a != read_b || buf_a[..read_a] != buf_b[..read_b] {
      return Ok(false);
    }
    if read_a == 0 {
      return Ok(true);
    }
  }
}

fn fill_buffer<R: Read>(reader: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
  let mut filled = 0;
  while filled < buf.len() {
    match reader.read(&mut buf[filled..])? {
      0 => break,
      read => filled += read,
    }
  }
  Ok(filled)
}

fn has_exact_line(text: &str, expected: &str) -> bool {
  text.lines().any(|line| line == expected)
}

#[derive(Clone, Copy)]
enum TarSource {
  Ctrl,
  Fsys,
}

fn start_tar_pipeline(deb: &Path, source: TarSource, tar_args: &[&str]) -> Result<(Child, Child), String> {
  let option = match source {
    TarSource::Ctrl => "--ctrl-tarfile",
    TarSource::Fsys => "--fsys-tarfile",
  };
  let mut dpkg = Command::new("dpkg-deb");
  dpkg.arg(option).arg(deb).stdout(Stdio::piped()).stderr(Stdio::null());
  let mut first = dpkg.spawn().map_err(|e| format!("failed to run dpkg-deb: {e}"))?;
  let stdout = first.stdout.take().ok_or_else(|| "dpkg-deb stdout unavailable".to_string())?;
  let mut tar = Command::new("tar");
  tar.args(tar_args).stdin(Stdio::from(stdout)).stdout(Stdio::piped()).stderr(Stdio::null());
  let second = tar.spawn().map_err(|e| format!("failed to run tar: {e}"))?;
  Ok((first, second))
}

fn pipeline_capture(deb: &Path, source: TarSource, tar_args: &[&str]) -> Result<Vec<u8>, String> {
  let (mut first, mut second) = start_tar_pipeline(deb, source, tar_args)?;
  let mut output = Vec::new();
  if let Some(mut stdout) = second.stdout.take() {
    stdout.read_to_end(&mut output).map_err(|e| format!("failed to read pipeline output: {e}"))?;
  }
  let status_second = second.wait().map_err(|e| format!("failed to wait tar: {e}"))?;
  let status_first = first.wait().map_err(|e| format!("failed to wait dpkg-deb: {e}"))?;
  if !status_first.success() || !status_second.success() {
    return Err("dpkg-deb | tar pipeline failed".to_string());
  }
  Ok(output)
}

fn pipeline_matches_file(deb: &Path, source: TarSource, tar_args: &[&str], path: &Path) -> Result<bool, String> {
  let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
  let (mut first, mut second) = start_tar_pipeline(deb, source, tar_args)?;
  let mut child_out = second.stdout.take().ok_or_else(|| "tar stdout unavailable".to_string())?;
  let mut child_buf = [0u8; 8192];
  let mut file_buf = [0u8; 8192];
  let mut equal = true;
  loop {
    let child_read = fill_buffer(&mut child_out, &mut child_buf).map_err(|e| format!("failed to read pipeline: {e}"))?;
    let file_read = fill_buffer(&mut file, &mut file_buf).map_err(|e| format!("{}: {e}", path.display()))?;
    if child_read != file_read || child_buf[..child_read] != file_buf[..file_read] {
      equal = false;
      break;
    }
    if child_read == 0 {
      break;
    }
  }
  if !equal {
    let mut sink = Vec::new();
    let _ = child_out.read_to_end(&mut sink);
  }
  drop(child_out);
  let _ = second.wait();
  let _ = first.wait();
  Ok(equal)
}

struct Ctx {
  repo_root: PathBuf,
  app_dir: PathBuf,
  out_dir: PathBuf,
  stage: PathBuf,
  deb: PathBuf,
  binary: PathBuf,
  version: String,
  deb_version: String,
  arch: String,
  doc_pairs: Vec<(PathBuf, PathBuf)>,
  freshness_paths: Vec<PathBuf>,
}

impl Ctx {
  fn doc_dir(&self) -> PathBuf {
    self.stage.join(format!("usr/share/doc/{PKG}"))
  }

  fn stage_path(&self, relative: &str) -> PathBuf {
    self.stage.join(relative)
  }

  fn repo_path(&self, relative: &str) -> PathBuf {
    self.repo_root.join(relative)
  }
}

fn verify_staged_docs(ctx: &Ctx) -> Result<(), String> {
  if !ctx.stage.is_dir() {
    return Err(format!("ステージがありません: {}（--verify は既存ステージの照合のみ行います）", ctx.stage.display()));
  }
  let mut mismatches = 0;
  for (source, installed) in &ctx.doc_pairs {
    if !installed.is_file() {
      eprintln!("照合 NG (欠落): {}", installed.display());
      mismatches += 1;
    } else if !files_equal(source, installed)? {
      eprintln!("照合 NG (不一致): {} (source: {})", installed.display(), source.display());
      mismatches += 1;
    } else {
      println!("照合 OK: {}", installed.display());
    }
  }
  if mismatches != 0 {
    return Err(format!("{mismatches} 件の不一致があります（ビルド・コピー・削除は行っていません）"));
  }
  println!("すべてのステージング済みファイルが現行ソースと一致しました: {}", ctx.stage.display());
  Ok(())
}

fn verify_maintainer_scripts(ctx: &Ctx) -> Result<(), String> {
  if find_in_path("stat").is_none() {
    return Err("stat が見つかりません（maintainer script のモード検証に必要です）".to_string());
  }
  for name in MAINTAINER_SCRIPTS {
    let source = ctx.repo_path(&format!("packaging/linux/DEBIAN/{name}"));
    let installed = ctx.stage_path(&format!("DEBIAN/{name}"));
    if !is_executable(&source) {
      return Err(format!("maintainer script が実行可能ではありません: {}", source.display()));
    }
    let source_mode = fs::metadata(&source).map_err(|e| format!("{}: {e}", source.display()))?.permissions().mode() & 0o7777;
    if formatting_mode(source_mode) != "755" {
      return Err(format!("maintainer script のモードが 0755 ではありません: {} ({})", source.display(), formatting_mode(source_mode)));
    }
    if !installed.is_file() {
      return Err(format!("ステージに maintainer script がありません: {}", installed.display()));
    }
    if !is_executable(&installed) {
      return Err(format!("maintainer script が実行可能ではありません: {}", installed.display()));
    }
    let installed_mode = fs::metadata(&installed).map_err(|e| format!("{}: {e}", installed.display()))?.permissions().mode() & 0o7777;
    if formatting_mode(installed_mode) != "755" {
      return Err(format!(
        "maintainer script のモードが 0755 ではありません: {} ({})",
        installed.display(),
        formatting_mode(installed_mode)
      ));
    }
    if !files_equal(&source, &installed)? {
      return Err(format!("maintainer script が現行ソースと一致しません: {} (source: {})", installed.display(), source.display()));
    }
    println!("照合 OK: {} (0755, source と一致)", installed.display());
  }
  Ok(())
}

fn formatting_mode(mode: u32) -> String {
  format!("{mode:o}")
}

fn extract_markdown_links(text: &str) -> Vec<String> {
  let bytes = text.as_bytes();
  let mut links = Vec::new();
  let mut index = 0;
  while index + 1 < bytes.len() {
    if bytes[index] == b']' && bytes[index + 1] == b'(' {
      let start = index + 2;
      let mut end = start;
      while end < bytes.len() && bytes[end] != b')' {
        end += 1;
      }
      if end < bytes.len() {
        if end > start {
          links.push(text[start..end].to_string());
        }
        index = end + 1;
        continue;
      }
      break;
    }
    index += 1;
  }
  links
}

fn verify_notice_links(ctx: &Ctx) -> Result<(), String> {
  let doc_dir = ctx.doc_dir();
  let notices = [doc_dir.join("NOTICE.md"), doc_dir.join("NOTICE-repo.md"), doc_dir.join("NOTICE-app.md"), doc_dir.join("app/NOTICE.md")];
  if find_in_path("realpath").is_none() {
    return Err("realpath が見つかりません（NOTICE リンク検証に必要です）".to_string());
  }
  let mut mismatches = 0;
  for notice in &notices {
    if !notice.is_file() {
      eprintln!("照合 NG (欠落): {}", notice.display());
      mismatches += 1;
      continue;
    }
    let text = fs::read_to_string(notice).map_err(|e| format!("{}: {e}", notice.display()))?;
    let parent = notice.parent().unwrap_or(Path::new("."));
    for raw_target in extract_markdown_links(&text) {
      if raw_target.is_empty() || raw_target.starts_with('#') || raw_target.contains("://") || raw_target.starts_with("mailto:") {
        continue;
      }
      let target = raw_target.split('#').next().unwrap_or("");
      let target = target.split(' ').next().unwrap_or("");
      if target.is_empty() {
        continue;
      }
      let output =
        Command::new("realpath").args(["-m", "--", target]).current_dir(parent).stdout(Stdio::piped()).stderr(Stdio::null()).output();
      let output = match output {
        Ok(output) if output.status.success() => output,
        _ => {
          eprintln!("照合 NG (解決不能): {} -> {target}", notice.display());
          mismatches += 1;
          continue;
        }
      };
      let resolved = String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string();
      let doc_prefix = format!("{}/", doc_dir.display());
      if !resolved.starts_with(&doc_prefix) {
        eprintln!("照合 NG (doc 外へのリンク): {} -> {target} ({resolved})", notice.display());
        mismatches += 1;
        continue;
      }
      if !Path::new(&resolved).exists() {
        eprintln!("照合 NG (リンク先欠落): {} -> {target} ({resolved})", notice.display());
        mismatches += 1;
      } else {
        println!("照合 OK (相対リンク): {} -> {target}", notice.display());
      }
    }
  }
  if mismatches != 0 {
    return Err(format!("{mismatches} 件の切れた NOTICE 相対リンクがあります"));
  }
  println!("すべての NOTICE 相対リンクがステージ内で解決しました: {}", doc_dir.display());
  Ok(())
}

fn verify_control(ctx: &Ctx) -> Result<(), String> {
  let control_path = ctx.stage_path("DEBIAN/control");
  if !control_path.is_file() {
    return Err(format!("ステージの DEBIAN/control がありません: {}", control_path.display()));
  }
  let control = fs::read_to_string(&control_path).map_err(|e| format!("{}: {e}", control_path.display()))?;
  if !has_exact_line(&control, &format!("Package: {PKG}")) {
    return Err(format!("control の Package が不正です: {}", control_path.display()));
  }
  if !has_exact_line(&control, &format!("Version: {}", ctx.deb_version)) {
    return Err(format!("control の Version が不正です: {}", control_path.display()));
  }
  if !has_exact_line(&control, &format!("Architecture: {}", ctx.arch)) {
    return Err(format!("control の Architecture が不正です: {}", control_path.display()));
  }
  if !ctx.deb.is_file() {
    return Err(format!("既存 .deb がありません: {}（--verify は既存 .deb との照合も行います）", ctx.deb.display()));
  }
  let deb_control_bytes = pipeline_capture(&ctx.deb, TarSource::Ctrl, &["-xO", "./control"])
    .map_err(|_| format!("既存 .deb から control を読み取れません: {}", ctx.deb.display()))?;
  let deb_control = String::from_utf8_lossy(&deb_control_bytes);
  if !has_exact_line(&deb_control, &format!("Package: {PKG}")) {
    return Err(format!(".deb の control の Package が不正です: {}", ctx.deb.display()));
  }
  if !has_exact_line(&deb_control, &format!("Version: {}", ctx.deb_version)) {
    return Err(format!(".deb の control の Version が不正です: {}", ctx.deb.display()));
  }
  let stage_bytes = fs::read(&control_path).map_err(|e| format!("{}: {e}", control_path.display()))?;
  if stage_bytes == deb_control_bytes {
    println!("照合 OK: {} == {} の control", control_path.display(), ctx.deb.display());
    Ok(())
  } else {
    eprintln!("照合 NG (不一致): {} vs {} の control", control_path.display(), ctx.deb.display());
    Err("DEBIAN/control と既存 .deb のメタデータが一致しません".to_string())
  }
}

fn verify_desktop_exec(ctx: &Ctx) -> Result<(), String> {
  let desktop = ctx.stage_path(&format!("usr/share/applications/{PKG}.desktop"));
  if !desktop.is_file() {
    return Err(format!("ステージに .desktop がありません: {}", desktop.display()));
  }
  let text = fs::read_to_string(&desktop).map_err(|e| format!("{}: {e}", desktop.display()))?;
  let mut exec_count = 0usize;
  let mut try_count = 0usize;
  for line in text.lines() {
    let (kind, rest) = if let Some(rest) = line.strip_prefix("Exec=") {
      ("Exec", Some(rest))
    } else if let Some(rest) = line.strip_prefix("TryExec=") {
      ("TryExec", Some(rest))
    } else {
      ("", None)
    };
    if let Some(rest) = rest {
      if kind == "Exec" {
        exec_count += 1;
      } else {
        try_count += 1;
      }
      let token = rest.split_whitespace().next().unwrap_or("");
      if token != PKG {
        return Err(format!(".desktop の {kind} 先頭トークンが {PKG} ではありません: {token}"));
      }
    }
  }
  if exec_count == 0 || try_count == 0 {
    return Err(format!(".desktop に Exec / TryExec がありません: {}", desktop.display()));
  }
  if exec_count > 1 || try_count > 1 {
    return Err(format!(".desktop に Exec / TryExec の重複があります: Exec={exec_count} TryExec={try_count}"));
  }
  println!("照合 OK: {} の Exec / TryExec == {PKG} (重複なし)", desktop.display());
  Ok(())
}

fn find_newer_in(path: &Path, reference: SystemTime, found: &mut Option<PathBuf>) {
  if found.is_some() {
    return;
  }
  let meta = match fs::symlink_metadata(path) {
    Ok(meta) => meta,
    Err(_) => return,
  };
  if let Ok(modified) = meta.modified() {
    if modified > reference {
      *found = Some(path.to_path_buf());
      return;
    }
  }
  if meta.file_type().is_dir() {
    if let Ok(entries) = fs::read_dir(path) {
      for entry in entries.flatten() {
        find_newer_in(&entry.path(), reference, found);
        if found.is_some() {
          break;
        }
      }
    }
  }
}

fn find_newer_source(paths: &[PathBuf], binary: &Path) -> Option<PathBuf> {
  let reference = fs::metadata(binary).ok()?.modified().ok()?;
  for path in paths {
    let mut found = None;
    find_newer_in(path, reference, &mut found);
    if found.is_some() {
      return found;
    }
  }
  None
}

fn verify_staged_binary(ctx: &Ctx) -> Result<(), String> {
  let staged_binary = ctx.stage_path(&format!("usr/bin/{PKG}"));
  if !staged_binary.is_file() {
    return Err(format!("ステージにバイナリがありません: {}", staged_binary.display()));
  }
  if !is_executable(&staged_binary) {
    return Err(format!("ステージのバイナリが実行可能ではありません: {}", staged_binary.display()));
  }
  let output = Command::new(&staged_binary)
    .arg("--version")
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .output()
    .map_err(|_| format!("ステージのバイナリの --version が失敗しました: {}", staged_binary.display()))?;
  if !output.status.success() {
    return Err(format!("ステージのバイナリの --version が失敗しました: {}", staged_binary.display()));
  }
  let staged_version = String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string();
  let expected = format!("{PKG} {}", ctx.version);
  if staged_version != expected {
    return Err(format!("ステージのバイナリのバージョン不一致: {staged_version}（expected: {expected}）"));
  }
  if let Some(stale) = find_newer_source(&ctx.freshness_paths, &staged_binary) {
    return Err(format!("ステージのバイナリがソースより古いです: {}（再ビルドしてください）", stale.display()));
  }
  let member = format!("./usr/bin/{PKG}");
  let matches = pipeline_matches_file(&ctx.deb, TarSource::Fsys, &["-xO", &member], &staged_binary)?;
  if matches {
    println!("照合 OK: {} ({staged_version}) == {} の usr/bin/{PKG}", staged_binary.display(), ctx.deb.display());
    Ok(())
  } else {
    Err(format!("ステージのバイナリと {} の usr/bin/{PKG} が一致しません", ctx.deb.display()))
  }
}

fn verify_deb_payload_files(ctx: &Ctx) -> Result<(), String> {
  if !ctx.deb.is_file() {
    return Err(format!("既存 .deb がありません: {}", ctx.deb.display()));
  }
  let mut mismatches = 0;
  for (_, installed) in &ctx.doc_pairs {
    let relative = installed.strip_prefix(&ctx.stage).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let deb_member = format!("./{relative}");
    let matches = pipeline_matches_file(&ctx.deb, TarSource::Fsys, &["-xO", &deb_member], installed)?;
    if matches {
      println!("照合 OK: {} の {deb_member} == {}", ctx.deb.display(), installed.display());
    } else {
      eprintln!("照合 NG: {} の {deb_member} != {}", ctx.deb.display(), installed.display());
      mismatches += 1;
    }
  }
  let listing_bytes = pipeline_capture(&ctx.deb, TarSource::Ctrl, &["-tvf", "-"])
    .map_err(|_| format!("既存 .deb から control tarfile の一覧を読み取れません: {}", ctx.deb.display()))?;
  let listing = String::from_utf8_lossy(&listing_bytes);
  for name in MAINTAINER_SCRIPTS {
    let installed = ctx.stage_path(&format!("DEBIAN/{name}"));
    let deb_member = format!("./{name}");
    let matches = pipeline_matches_file(&ctx.deb, TarSource::Ctrl, &["-xO", &deb_member], &installed)?;
    if matches {
      println!("照合 OK: {} の control tarfile {deb_member} == {}", ctx.deb.display(), installed.display());
    } else {
      eprintln!("照合 NG: {} の control tarfile {deb_member} != {}", ctx.deb.display(), installed.display());
      mismatches += 1;
    }
    let mode = listing
      .lines()
      .find(|line| line.split_whitespace().last().map(|token| token == deb_member).unwrap_or(false))
      .and_then(|line| line.split_whitespace().next())
      .unwrap_or("");
    if mode != "-rwxr-xr-x" {
      let shown = if mode.is_empty() { "<欠落>" } else { mode };
      eprintln!("照合 NG (モード): {} の {deb_member} が 0755 ではありません ({shown})", ctx.deb.display());
      mismatches += 1;
    }
  }
  if mismatches != 0 {
    return Err(format!("{mismatches} 件の .deb ペイロード（doc/.desktop/アイコン/postinst/postrm）不一致があります"));
  }
  println!("すべての .deb ペイロードがステージと一致しました: {}", ctx.deb.display());
  Ok(())
}

fn create_parent_dirs(parent: &Path) -> std::io::Result<()> {
  if parent.exists() {
    return Ok(());
  }
  let mut missing = Vec::new();
  let mut current = parent;
  while !current.exists() {
    missing.push(current.to_path_buf());
    match current.parent() {
      Some(up) => current = up,
      None => break,
    }
  }
  for dir in missing.iter().rev() {
    fs::create_dir(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
  }
  Ok(())
}

fn install_file(source: &Path, destination: &Path, mode: u32) -> Result<(), String> {
  if let Some(parent) = destination.parent() {
    create_parent_dirs(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
  }
  fs::copy(source, destination).map_err(|e| format!("failed to copy {} -> {}: {e}", source.display(), destination.display()))?;
  fs::set_permissions(destination, fs::Permissions::from_mode(mode)).map_err(|e| format!("failed to chmod {}: {e}", destination.display()))
}

fn valid_pkg_name(name: &str) -> bool {
  let mut chars = name.chars();
  match chars.next() {
    Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit() => {}
    _ => return false,
  }
  chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '.' | '-'))
}

fn valid_pkg_prefix(prefix: &str) -> bool {
  let mut parts = prefix.splitn(2, ':');
  let name = parts.next().unwrap_or("");
  if !valid_pkg_name(name) {
    return false;
  }
  if let Some(qualifier) = parts.next() {
    if qualifier.is_empty() || !qualifier.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
      return false;
    }
  }
  true
}

fn compute_depends(binary: &Path) -> Result<String, String> {
  let output =
    Command::new("ldd").arg(binary).stdout(Stdio::piped()).stderr(Stdio::null()).output().map_err(|e| format!("failed to run ldd: {e}"))?;
  let text = String::from_utf8_lossy(&output.stdout);
  let mut found = Vec::new();
  for line in text.lines() {
    let library = if line.contains("=> /") {
      line.split_whitespace().nth(2).map(|s| s.to_string())
    } else if line.starts_with('\t') && line[1..].starts_with('/') && line.contains(".so") {
      line.split_whitespace().next().map(|s| s.to_string())
    } else {
      None
    };
    let Some(library) = library else { continue };
    if library.is_empty()
      || !(library.starts_with("/lib/")
        || library.starts_with("/usr/lib/")
        || library.starts_with("/lib64/")
        || library.starts_with("/usr/lib64/"))
    {
      continue;
    }
    if !Path::new(&library).exists() {
      continue;
    }
    let dpkg_output = Command::new("dpkg").args(["-S", &library]).stdout(Stdio::piped()).stderr(Stdio::null()).output();
    let Ok(dpkg_output) = dpkg_output else { continue };
    let dpkg_text = String::from_utf8_lossy(&dpkg_output.stdout);
    let mut package = None;
    for line in dpkg_text.lines() {
      let Some(index) = line.find(": ") else { continue };
      let prefix = &line[..index];
      if !valid_pkg_prefix(prefix) {
        continue;
      }
      let name = prefix.split(':').next().unwrap_or("");
      if valid_pkg_name(name) {
        package = Some(name.to_string());
        break;
      }
    }
    if let Some(package) = package {
      if valid_pkg_name(&package) {
        found.push(package);
      }
    }
  }
  found.push("libvulkan1".to_string());
  let unique: BTreeSet<String> = found.into_iter().collect();
  let joined: Vec<String> = unique.into_iter().collect();
  Ok(joined.join(", "))
}

fn append_deb_extension(stage: &Path) -> PathBuf {
  let mut os: OsString = stage.as_os_str().to_os_string();
  os.push(".deb");
  PathBuf::from(os)
}

fn build_ctx(repo_root: PathBuf, out_dir: PathBuf, version: String, deb_version: String, arch: String) -> Result<Ctx, String> {
  let app_dir = repo_root.join("app");
  let stage = out_dir.join(format!("{PKG}_{deb_version}_{arch}"));
  let deb = append_deb_extension(&stage);
  let binary = app_dir.join("target/release").join(PKG);
  if !stage.starts_with(&out_dir) || stage == out_dir {
    return Err(format!("安全でないステージングパス: {}", stage.display()));
  }
  let doc_dir = stage.join(format!("usr/share/doc/{PKG}"));
  let mut doc_pairs = vec![
    (repo_root.join("app/README.md"), doc_dir.join("README.md")),
    (repo_root.join("packaging/linux/copyright"), doc_dir.join("copyright")),
    (repo_root.join("LICENSE"), doc_dir.join("LICENSE")),
    (repo_root.join("LICENSE"), doc_dir.join("app/LICENSE")),
    (repo_root.join("app/NOTICE.md"), doc_dir.join("NOTICE.md")),
    (repo_root.join("NOTICE.md"), doc_dir.join("NOTICE-repo.md")),
    (repo_root.join("app/NOTICE.md"), doc_dir.join("NOTICE-app.md")),
    (repo_root.join("app/NOTICE.md"), doc_dir.join("app/NOTICE.md")),
    (repo_root.join(format!("packaging/linux/{PKG}.desktop")), stage.join(format!("usr/share/applications/{PKG}.desktop"))),
  ];
  let icons_root = repo_root.join("packaging/linux/icons/hicolor");
  if let Ok(sizes) = fs::read_dir(&icons_root) {
    let mut size_dirs: Vec<PathBuf> = sizes.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
    size_dirs.sort();
    for size_dir in size_dirs {
      let apps_dir = size_dir.join("apps");
      if let Ok(icons) = fs::read_dir(&apps_dir) {
        let mut icon_paths: Vec<PathBuf> = icons.flatten().map(|entry| entry.path()).collect();
        icon_paths.sort();
        for icon in icon_paths {
          let icons_base = repo_root.join("packaging/linux/icons");
          let relative = icon.strip_prefix(&icons_base).map(|p| p.to_path_buf()).unwrap_or_else(|_| PathBuf::new());
          doc_pairs.push((icon.clone(), stage.join("usr/share/icons").join(relative)));
        }
      }
    }
  }
  let freshness_candidates = [
    app_dir.join("src"),
    app_dir.join("build.rs"),
    app_dir.join("Cargo.toml"),
    repo_root.join("Cargo.toml"),
    repo_root.join("Cargo.lock"),
    repo_root.join("core/src"),
    repo_root.join("core/Cargo.toml"),
  ];
  let freshness_paths: Vec<PathBuf> = freshness_candidates.into_iter().filter(|path| path.exists()).collect();
  Ok(Ctx { repo_root, app_dir, out_dir, stage, deb, binary, version, deb_version, arch, doc_pairs, freshness_paths })
}

fn run_verify(ctx: &Ctx) -> Result<(), String> {
  verify_staged_docs(ctx)?;
  verify_maintainer_scripts(ctx)?;
  verify_notice_links(ctx)?;
  verify_control(ctx)?;
  verify_desktop_exec(ctx)?;
  verify_staged_binary(ctx)?;
  verify_deb_payload_files(ctx)?;
  Ok(())
}

fn run_build(ctx: &Ctx, skip_build: bool) -> Result<(), String> {
  if let Ok(meta) = fs::symlink_metadata(&ctx.stage) {
    if meta.is_dir() && !meta.file_type().is_symlink() {
      fs::remove_dir_all(&ctx.stage).map_err(|e| format!("failed to remove {}: {e}", ctx.stage.display()))?;
    } else {
      fs::remove_file(&ctx.stage).map_err(|e| format!("failed to remove {}: {e}", ctx.stage.display()))?;
    }
  }
  let deb_string = ctx.deb.to_string_lossy().to_string();
  let out_prefix = format!("{}/", ctx.out_dir.display());
  if !(deb_string.starts_with(&out_prefix) && deb_string.ends_with(".deb")) {
    return Err(format!("安全でない出力先: {}", ctx.deb.display()));
  }
  match fs::remove_file(&ctx.deb) {
    Ok(()) => {}
    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
    Err(err) => return Err(format!("failed to remove {}: {err}", ctx.deb.display())),
  }
  for dir in [ctx.stage_path("DEBIAN"), ctx.stage_path("usr/bin"), ctx.stage_path("usr/share/applications")] {
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
  }

  if !skip_build {
    println!("release ビルド中…");
    let status = Command::new("cargo")
      .args(["build", "--release", "--locked", "--manifest-path"])
      .arg(ctx.app_dir.join("Cargo.toml"))
      .arg("--target-dir")
      .arg(ctx.app_dir.join("target"))
      .status()
      .map_err(|e| format!("failed to run cargo: {e}"))?;
    if !status.success() {
      return Err(format!("cargo build failed with {status}"));
    }
  }
  if !is_executable(&ctx.binary) {
    return Err(format!("release バイナリがありません: {}（--skip-build を外して再実行してください）", ctx.binary.display()));
  }

  let output = Command::new(&ctx.binary)
    .arg("--version")
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .output()
    .map_err(|_| format!("release バイナリの --version が失敗しました: {}", ctx.binary.display()))?;
  if !output.status.success() {
    return Err(format!("release バイナリの --version が失敗しました: {}", ctx.binary.display()));
  }
  let binary_version = String::from_utf8_lossy(&output.stdout).trim_end_matches('\n').to_string();
  let expected = format!("{PKG} {}", ctx.version);
  if binary_version != expected {
    return Err(format!("release バイナリのバージョン不一致: {binary_version}（expected: {expected}）"));
  }

  if skip_build {
    let root_lock = ctx.repo_path("Cargo.lock");
    let root_lock_time = fs::metadata(&root_lock).ok().and_then(|m| m.modified().ok());
    for leftover in [ctx.app_dir.join("Cargo.lock"), ctx.repo_path("poc/Cargo.lock")] {
      if leftover.is_file() {
        let leftover_time = fs::metadata(&leftover).ok().and_then(|m| m.modified().ok());
        if let (Some(leftover_time), Some(root_lock_time)) = (leftover_time, root_lock_time) {
          if leftover_time > root_lock_time {
            eprintln!("警告: {} は workspace では未使用です（正本: {}）。", leftover.display(), root_lock.display());
          }
        }
      }
    }
    if ctx.freshness_paths.is_empty() {
      return Err("鮮度チェック対象が見つかりません".to_string());
    }
    if let Some(stale) = find_newer_source(&ctx.freshness_paths, &ctx.binary) {
      return Err(format!("release バイナリがソースより古いです: {}（--skip-build を外して再ビルドしてください）", stale.display()));
    }
  }

  println!("パッケージを構成中…");
  install_file(&ctx.binary, &ctx.stage_path(&format!("usr/bin/{PKG}")), 0o755)?;
  install_file(
    &ctx.repo_path(&format!("packaging/linux/{PKG}.desktop")),
    &ctx.stage_path(&format!("usr/share/applications/{PKG}.desktop")),
    0o644,
  )?;
  let icons_root = ctx.repo_path("packaging/linux/icons/hicolor");
  if let Ok(sizes) = fs::read_dir(&icons_root) {
    let mut size_dirs: Vec<PathBuf> = sizes.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect();
    size_dirs.sort();
    for size_dir in size_dirs {
      let apps_dir = size_dir.join("apps");
      if let Ok(icons) = fs::read_dir(&apps_dir) {
        let mut icon_paths: Vec<PathBuf> = icons.flatten().map(|entry| entry.path()).collect();
        icon_paths.sort();
        for icon in icon_paths {
          let relative =
            icon.strip_prefix(&ctx.repo_path("packaging/linux/icons")).map(|p| p.to_path_buf()).unwrap_or_else(|_| PathBuf::new());
          install_file(&icon, &ctx.stage_path(&format!("usr/share/icons/{}", relative.display())), 0o644)?;
        }
      }
    }
  }
  let doc_installs = [
    ("app/README.md", "README.md"),
    ("packaging/linux/copyright", "copyright"),
    ("LICENSE", "LICENSE"),
    ("app/NOTICE.md", "NOTICE.md"),
    ("NOTICE.md", "NOTICE-repo.md"),
    ("app/NOTICE.md", "NOTICE-app.md"),
    ("app/NOTICE.md", "app/NOTICE.md"),
    ("LICENSE", "app/LICENSE"),
  ];
  for (source, destination) in doc_installs {
    install_file(&ctx.repo_path(source), &ctx.doc_dir().join(destination), 0o644)?;
  }
  for (source, installed) in &ctx.doc_pairs {
    if !files_equal(source, installed)? {
      return Err(format!("doc が現行ソースと一致しません: {} (source: {})", installed.display(), source.display()));
    }
  }
  verify_notice_links(ctx)?;
  for name in MAINTAINER_SCRIPTS {
    install_file(&ctx.repo_path(&format!("packaging/linux/DEBIAN/{name}")), &ctx.stage_path(&format!("DEBIAN/{name}")), 0o755)?;
  }
  verify_maintainer_scripts(ctx)?;
  verify_desktop_exec(ctx)?;

  let depends = compute_depends(&ctx.binary)?;
  if depends.is_empty() {
    return Err("依存パッケージを決定できませんでした".to_string());
  }
  let du_output = capture_command("du", &["-sk", &ctx.stage.to_string_lossy()])?;
  let installed_size = du_output.split_whitespace().next().ok_or_else(|| "Installed-Size を取得できませんでした".to_string())?;
  let control = format!(
    "Package: {PKG}\nVersion: {}\nSection: utils\nPriority: optional\nArchitecture: {}\n\
Maintainer: Seduce0068 <32996406+Seduce0068@users.noreply.github.com>\n\
Installed-Size: {installed_size}\nDepends: {depends}\n\
Recommends: libfontconfig1, desktop-file-utils\n\
Homepage: https://github.com/Seduce0068/gpui-file-explorer\n\
Description: GPUI-based cross-platform file explorer\n \
A fast file explorer prototype built with GPUI (Zed's UI framework)\n \
using gpui-kit. Linux/Wayland-first, with asynchronous directory loading,\n \
file watching, safe cut/copy/paste and inline rename.\n",
    ctx.deb_version, ctx.arch
  );
  fs::write(ctx.stage_path("DEBIAN/control"), control).map_err(|e| format!("failed to write DEBIAN/control: {e}"))?;

  println!("DEB を作成中…");
  let status = Command::new("dpkg-deb")
    .args(["--root-owner-group", "--build"])
    .arg(&ctx.stage)
    .arg(&ctx.deb)
    .stdout(Stdio::null())
    .status()
    .map_err(|e| format!("failed to run dpkg-deb: {e}"))?;
  if !status.success() {
    return Err(format!("dpkg-deb --build failed with {status}"));
  }
  println!();
  println!("作成しました: {}", ctx.deb.display());
  let status = Command::new("dpkg-deb").arg("--info").arg(&ctx.deb).status().map_err(|e| format!("failed to run dpkg-deb: {e}"))?;
  if !status.success() {
    return Err(format!("dpkg-deb --info failed with {status}"));
  }
  println!();
  println!("内容（先頭 20 行）:");
  let contents = Command::new("dpkg-deb")
    .arg("--contents")
    .arg(&ctx.deb)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .output()
    .map_err(|e| format!("failed to run dpkg-deb: {e}"))?;
  if !contents.status.success() {
    return Err(format!("dpkg-deb --contents failed with {}", contents.status));
  }
  for line in String::from_utf8_lossy(&contents.stdout).lines().take(20) {
    println!("{line}");
  }
  println!();
  println!("展開して --version を確認する例:");
  println!("  dpkg-deb -x '{}' /tmp/gpui-fe-deb && /tmp/gpui-fe-deb/usr/bin/{PKG} --version", ctx.deb.display());
  Ok(())
}

pub fn run_with_args(args: Vec<String>) -> Result<(), String> {
  let mut out_dir_arg: Option<String> = None;
  let mut skip_build = false;
  let mut verify = false;
  let mut dry_run = false;
  let mut index = 0;
  while index < args.len() {
    match args[index].as_str() {
      "-o" | "--output-dir" => {
        if index + 1 >= args.len() {
          return Err(format!("{} には引数が必要です", args[index]));
        }
        out_dir_arg = Some(args[index + 1].clone());
        index += 2;
        continue;
      }
      "--skip-build" => skip_build = true,
      "--verify" => verify = true,
      "--dry-run" => dry_run = true,
      "-h" | "--help" => {
        print!("{}", usage());
        return Ok(());
      }
      other => {
        eprint!("{}", usage());
        return Err(format!("不明なオプション: {other}"));
      }
    }
    index += 1;
  }

  let repo_root = find_repo_root()?;
  let app_dir = repo_root.join("app");
  let uid = capture_command("id", &["-u"])?;
  if uid.trim() == "0" {
    return Err("root では実行しないでください（通常ユーザーで実行してください）".to_string());
  }
  if find_in_path("dpkg-deb").is_none() {
    return Err("dpkg-deb が見つかりません（Debian/Ubuntu 系が必要です）".to_string());
  }
  if find_in_path("dpkg").is_none() {
    return Err("dpkg が見つかりません".to_string());
  }

  let mut source_epoch = env::var("SOURCE_DATE_EPOCH").unwrap_or_default();
  if source_epoch.is_empty() {
    let git_epoch = Command::new("git")
      .arg("-C")
      .arg(&repo_root)
      .args(["log", "-1", "--format=%ct"])
      .stdout(Stdio::piped())
      .stderr(Stdio::null())
      .output()
      .ok()
      .filter(|out| out.status.success())
      .map(|out| String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string())
      .unwrap_or_default();
    source_epoch = if git_epoch.is_empty() { "0".to_string() } else { git_epoch };
  }
  if source_epoch.is_empty() || !source_epoch.bytes().all(|b| b.is_ascii_digit()) {
    return Err(format!("SOURCE_DATE_EPOCH が不正です: {source_epoch}"));
  }
  env::set_var("SOURCE_DATE_EPOCH", &source_epoch);

  let app_toml = fs::read_to_string(app_dir.join("Cargo.toml")).map_err(|_| "app/Cargo.toml からバージョンを取得できません".to_string())?;
  let version = app_toml
    .lines()
    .find_map(|line| {
      let rest = line.strip_prefix("version = \"")?;
      let end = rest.find('"')?;
      Some(rest[..end].to_string())
    })
    .unwrap_or_default();
  if version.is_empty() {
    return Err("app/Cargo.toml からバージョンを取得できません".to_string());
  }
  let arch = capture_command("dpkg", &["--print-architecture"])?;
  let deb_version = format!("{version}-1");
  let default_out_dir = repo_root.join("packaging/linux/build");
  let out_dir = match out_dir_arg {
    Some(value) => PathBuf::from(value),
    None => default_out_dir,
  };
  if out_dir.as_os_str().is_empty() {
    return Err("出力ディレクトリが空です".to_string());
  }
  let initial_stage_name = format!("{PKG}_{deb_version}_{arch}");
  if verify && !out_dir.is_dir() {
    return Err(format!("ステージがありません: {}/{}（--verify は既存ステージの照合のみ行います）", out_dir.display(), initial_stage_name));
  }
  if !verify && !dry_run {
    fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
  }
  let out_dir_abs = if out_dir.is_dir() {
    fs::canonicalize(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?
  } else if find_in_path("realpath").is_some() {
    let resolved = capture_command("realpath", &["-m", "--", &out_dir.to_string_lossy()])?;
    PathBuf::from(resolved)
  } else {
    out_dir.clone()
  };
  if out_dir_abs.as_os_str().is_empty() {
    return Err(format!("出力ディレクトリを解決できません: {}", out_dir.display()));
  }
  let repo_root_abs = fs::canonicalize(&repo_root).map_err(|e| e.to_string())?;
  let parent_of_repo = repo_root_abs.parent().unwrap_or(Path::new("/")).to_path_buf();
  let unsafe_output = out_dir_abs == Path::new("/")
    || out_dir_abs == repo_root_abs
    || out_dir_abs == parent_of_repo
    || env::var_os("HOME").map_or(false, |home| out_dir_abs == PathBuf::from(home));
  if unsafe_output {
    return Err(format!("安全でない出力ディレクトリ: {}", out_dir.display()));
  }
  let ctx = build_ctx(repo_root_abs, out_dir_abs, version, deb_version, arch)?;

  if dry_run {
    println!("ドライラン: 削除・コピー・ビルドは行いません");
    println!("  repo root : {}", ctx.repo_root.display());
    println!("  output dir: {}", ctx.out_dir.display());
    println!("  stage     : {}", ctx.stage.display());
    println!("  deb       : {}", ctx.deb.display());
    println!("  binary    : {}", ctx.binary.display());
    println!("  version   : {} (arch: {})", ctx.deb_version, ctx.arch);
    println!("実行予定:");
    println!("  1. ステージを削除: {}", ctx.stage.display());
    println!("  2. 既存 DEB を削除: {}", ctx.deb.display());
    if skip_build {
      println!("  3. release ビルドはスキップし、既存バイナリのバージョン/鮮度を検証");
    } else {
      println!("  3. cargo build --release --locked → {}", ctx.binary.display());
    }
    println!("  4. バイナリ/.desktop/アイコン/ドキュメント/DEBIAN メンテナンススクリプトを {} へ配置", ctx.stage.display());
    println!("  5. ステージング済みファイルと現行ソースを照合");
    println!("  6. DEBIAN/control を生成して {} をビルド", ctx.deb.display());
    println!("  7. ビルド後、手動で --verify を実行してステージと .deb を照合");
    println!("  照合対象 ({} 件):", ctx.doc_pairs.len());
    for (source, installed) in &ctx.doc_pairs {
      println!("    {} -> {}", source.display(), installed.display());
    }
    return Ok(());
  }
  if verify {
    return run_verify(&ctx);
  }
  run_build(&ctx, skip_build)
}

#[allow(dead_code)]
fn main() {
  let args: Vec<String> = env::args().skip(1).collect();
  if let Err(err) = run_with_args(args) {
    eprintln!("error: {err}");
    std::process::exit(1);
  }
}
