// SPDX-License-Identifier: AGPL-3.0-or-later
#![forbid(unsafe_code)]

#[path = "../packaging/linux/build-deb.rs"]
mod build_deb;

use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";
const BUILD_NEEDLES: &[&str] = &[
  "id(\"com.android.application\") version \"8.6.1\"",
  "id(\"org.jetbrains.kotlin.android\") version \"2.0.21\"",
  "id(\"org.jetbrains.kotlin.plugin.compose\") version \"2.0.21\"",
];
const APP_NEEDLES: &[&str] =
  &["platform(\"androidx.compose:compose-bom:2024.09.02\")", "implementation(\"androidx.activity:activity-compose:1.9.3\")"];
const SETTINGS_NEEDLES: &[&str] = &["include(\":app\")"];

fn usage_text() -> &'static str {
  "Local verification loop for gpui-file-explorer.\n\n\
Gates:\n\
  app: cargo fmt/check/test/clippy; release check/test unless --no-release/--fast;\n       \
optional cargo audit/deny/vet.\n\
  poc: cargo fmt/check/test/clippy; optional cargo audit/deny/vet.\n\
  core/win32: cargo test/clippy + cross-target cargo check (wasm32, windows-gnu).\n\
  pwa: node --check sw.js/main.js, PRECACHE asset existence, node --test.\n\
  deb: packaging/linux/build-deb.rs --verify (needs built .deb; SKIPPED if absent).\n\
  desktop: desktop-file-validate on tracked .desktop.\n\
  android: native Rust static scaffold gate (XML + pinned versions).\n\n\
Options:\n\
  --fast        skip audit/vet/release; deny offline (licenses/bans/sources)\n\
  --no-release  skip app release verification\n\
  --app         app + core/win32 + cross-target checks (omit poc)\n\
  --poc         poc + core/win32 + cross-target checks (omit app)\n\
  --strict      fail when a required tool or artifact is missing\n\
  -h, --help    show this help\n"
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
      if path.join("Cargo.toml").is_file() && path.join("app").is_dir() && path.join("scripts").is_dir() {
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

fn run_command(dir: Option<&Path>, program: &str, args: &[&str]) -> Result<(), i32> {
  let mut command = Command::new(program);
  command.args(args);
  if let Some(dir) = dir {
    command.current_dir(dir);
  }
  match command.status() {
    Ok(status) if status.success() => Ok(()),
    Ok(status) => Err(status.code().unwrap_or(1)),
    Err(err) => {
      eprintln!("error: failed to run {program}: {err}");
      Err(1)
    }
  }
}

fn run_with_stdin_file(program: &str, args: &[&str], file: &Path) -> Result<(), i32> {
  let input = File::open(file).map_err(|err| {
    eprintln!("error: {}: {err}", file.display());
    1
  })?;
  match Command::new(program).args(args).stdin(Stdio::from(input)).status() {
    Ok(status) if status.success() => Ok(()),
    Ok(status) => Err(status.code().unwrap_or(1)),
    Err(err) => {
      eprintln!("error: failed to run {program}: {err}");
      Err(1)
    }
  }
}

struct State {
  repo_root: PathBuf,
  run_app: bool,
  run_poc: bool,
  run_audit: bool,
  run_deny: bool,
  run_vet: bool,
  run_release: bool,
  fast_mode: bool,
  strict_mode: bool,
  skipped_tools: Vec<String>,
  skipped_artifacts: Vec<String>,
  strict_failures: Vec<String>,
  deb_artifact_ready: bool,
  android_scaffold_ready: bool,
}

impl State {
  fn record_missing_tool(&mut self, tool: &str) {
    if self.skipped_tools.iter().any(|seen| seen == tool) {
      return;
    }
    self.skipped_tools.push(tool.to_string());
    if self.strict_mode {
      self.strict_failures.push(tool.to_string());
    }
  }

  fn record_missing_artifact(&mut self, artifact: &str) {
    if self.skipped_artifacts.iter().any(|seen| seen == artifact) {
      return;
    }
    self.skipped_artifacts.push(artifact.to_string());
    if self.strict_mode {
      self.strict_failures.push(artifact.to_string());
    }
  }
}

fn strip_js_comments(text: &str) -> String {
  let chars: Vec<char> = text.chars().collect();
  let size = chars.len();
  let mut out = String::new();
  let mut index = 0;
  let mut quote: Option<char> = None;
  while index < size {
    let ch = chars[index];
    let following = if index + 1 < size { Some(chars[index + 1]) } else { None };
    if let Some(active_quote) = quote {
      out.push(ch);
      if ch == '\\' {
        if let Some(next) = following {
          out.push(next);
          index += 2;
          continue;
        }
      }
      if ch == active_quote {
        quote = None;
      }
      index += 1;
      continue;
    }
    if ch == '\'' || ch == '"' || ch == '`' {
      quote = Some(ch);
      out.push(ch);
      index += 1;
      continue;
    }
    if ch == '/' && following == Some('/') {
      while index < size && chars[index] != '\n' {
        out.push(' ');
        index += 1;
      }
      continue;
    }
    if ch == '/' && following == Some('*') {
      out.push_str("  ");
      index += 2;
      while index < size && !(chars[index] == '*' && index + 1 < size && chars[index + 1] == '/') {
        out.push(if chars[index] == '\n' { '\n' } else { ' ' });
        index += 1;
      }
      if index < size {
        out.push_str("  ");
        index += 2;
      }
      continue;
    }
    out.push(ch);
    index += 1;
  }
  out
}

fn check_precache(repo_root: &Path) -> Result<(), i32> {
  let source_path = repo_root.join("pwa/sw.js");
  let source = match fs::read_to_string(&source_path) {
    Ok(text) => text,
    Err(err) => {
      eprintln!("error: {}: {err}", source_path.display());
      return Err(1);
    }
  };
  let cleaned = strip_js_comments(&source);
  let prefix = "const PRECACHE = [";
  let Some(start) = cleaned.find(prefix) else {
    eprintln!("error: pwa/sw.js に const PRECACHE 配列がありません");
    return Err(1);
  };
  let Some(relative_end) = cleaned[start..].find("];") else {
    eprintln!("error: pwa/sw.js の PRECACHE 配列が閉じられていません");
    return Err(1);
  };
  let end = start + relative_end;
  let block = &cleaned[start + prefix.len()..end];
  let block_chars: Vec<char> = block.chars().collect();
  let mut entries: Vec<String> = Vec::new();
  let mut index = 0;
  while index < block_chars.len() {
    let ch = block_chars[index];
    if ch == '\'' || ch == '"' {
      let mut cursor = index + 1;
      let mut content = String::new();
      while cursor < block_chars.len() && block_chars[cursor] != ch {
        content.push(block_chars[cursor]);
        cursor += 1;
      }
      if cursor < block_chars.len() {
        entries.push(content);
        index = cursor + 1;
        continue;
      }
      break;
    }
    index += 1;
  }
  if entries.is_empty() {
    eprintln!("error: pwa/sw.js の PRECACHE 配列が空です");
    return Err(1);
  }
  let required =
    ["./", "./index.html", "./manifest.webmanifest", "./main.js", "./style.css", "./pkg/gfe_core.js", "./pkg/gfe_core_bg.wasm"];
  let mut missing_required: Vec<&str> = required.iter().copied().filter(|needle| !entries.iter().any(|entry| entry == needle)).collect();
  missing_required.sort();
  if !missing_required.is_empty() {
    for entry in missing_required {
      eprintln!("error: PRECACHE に必須アセットがありません: {entry}");
    }
    return Err(1);
  }
  let pwa_dir = repo_root.join("pwa");
  let pkg_generated = pwa_dir.join("pkg").is_dir();
  let mut missing = Vec::new();
  let mut checked = 0usize;
  for entry in &entries {
    if !entry.starts_with("./") {
      eprintln!("error: PRECACHE エントリは ./ 相対である必要があります: {entry}");
      return Err(1);
    }
    let relative = &entry[2..];
    if relative.split(|ch| ch == '/' || ch == '\\').any(|segment| segment == "..") {
      eprintln!("error: PRECACHE エントリに .. は使用できません: {entry}");
      return Err(1);
    }
    if entry.contains('\\') || entry.chars().any(|c| (c as u32) < 0x20) {
      eprintln!("error: PRECACHE エントリに不正な文字があります: {entry:?}");
      return Err(1);
    }
    if !pkg_generated && relative.starts_with("pkg/") {
      continue;
    }
    checked += 1;
    if !pwa_dir.join(relative).exists() {
      missing.push(entry.clone());
    }
  }
  if !missing.is_empty() {
    for entry in missing {
      eprintln!("error: PRECACHE アセットがありません: pwa/{}", &entry[2..]);
    }
    return Err(1);
  }
  println!("照合 OK: pwa PRECACHE アセットの存在 ({checked}/{} 件)", entries.len());
  Ok(())
}

fn run_pwa_test(state: &mut State) -> Result<(), i32> {
  if find_in_path("node").is_none() {
    println!("node is not installed; skipping the PWA test suite.");
    state.record_missing_tool("node");
    return Ok(());
  }
  println!("==> pwa: node --check pwa/sw.js");
  run_command(Some(&state.repo_root), "node", &["--check", "pwa/sw.js"])?;
  println!("==> pwa: node --input-type=module --check < pwa/main.js");
  run_with_stdin_file("node", &["--input-type=module", "--check"], &state.repo_root.join("pwa/main.js"))?;
  check_precache(&state.repo_root)?;
  let has_node_test = Command::new("node")
    .args(["-e", "require('node:test')"])
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false);
  if !has_node_test {
    println!("node lacks node:test support; skipping the PWA test suite.");
    state.record_missing_tool("node:test");
    return Ok(());
  }
  println!("==> pwa: node --test pwa/main.test.js");
  run_command(Some(&state.repo_root), "node", &["--test", "pwa/main.test.js"])
}

fn run_desktop_file_validate(state: &mut State) -> Result<(), i32> {
  let desktop = "packaging/linux/gpui-file-explorer.desktop";
  let pkg =
    Path::new(desktop).file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_else(|| "gpui-file-explorer".to_string());
  let text = match fs::read_to_string(state.repo_root.join(desktop)) {
    Ok(text) => text,
    Err(err) => {
      eprintln!("error: {desktop}: {err}");
      return Err(1);
    }
  };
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
      let program = rest.split_whitespace().next().unwrap_or("");
      if program != pkg {
        eprintln!("error: {desktop} の {kind} 先頭トークンが {pkg} ではありません: {program}");
        return Err(1);
      }
    }
  }
  if exec_count == 0 || try_count == 0 {
    eprintln!("error: {desktop} に Exec / TryExec がありません");
    return Err(1);
  }
  if exec_count > 1 || try_count > 1 {
    eprintln!("error: {desktop} に Exec / TryExec の重複があります: Exec={exec_count} TryExec={try_count}");
    return Err(1);
  }
  println!("照合 OK: {desktop} の Exec / TryExec == {pkg} (重複なし)");
  if find_in_path("desktop-file-validate").is_some() {
    println!("==> desktop: desktop-file-validate {desktop}");
    run_command(Some(&state.repo_root), "desktop-file-validate", &[desktop])
  } else {
    println!("desktop-file-validate is not installed; skipping the .desktop validation.");
    state.record_missing_tool("desktop-file-validate");
    Ok(())
  }
}

fn run_deb_verify(state: &mut State) -> Result<(), i32> {
  if !state.deb_artifact_ready {
    return Ok(());
  }
  let mut missing = false;
  for tool in ["dpkg-deb", "dpkg", "realpath", "tar", "stat"] {
    if find_in_path(tool).is_none() {
      println!("{tool} is not installed; skipping the .deb verification.");
      state.record_missing_tool(tool);
      missing = true;
    }
  }
  if missing {
    return Ok(());
  }
  println!("==> deb: packaging/linux/build-deb.rs --verify");
  build_deb::run_with_args(vec!["--verify".to_string()]).map_err(|err| {
    eprintln!("error: {err}");
    1
  })
}

fn run_audit_check(state: &mut State, project_dir: &str) -> Result<(), i32> {
  for stale in [state.repo_root.join("app/Cargo.lock"), state.repo_root.join("poc/Cargo.lock")] {
    if stale.is_file() {
      eprintln!("ERROR: stale subcrate lockfile found: {} (workspace uses root Cargo.lock)", stale.display());
      return Err(1);
    }
  }
  if find_in_path("cargo-audit").is_none() {
    println!("cargo-audit is not installed; skipping the advisory check for {project_dir}.");
    state.record_missing_tool("cargo-audit");
    return Ok(());
  }
  let lockfile = state.repo_root.join("Cargo.lock");
  println!("==> {project_dir}: cargo audit --file {}", lockfile.display());
  let lock_arg = lockfile.to_string_lossy().into_owned();
  run_command(Some(&state.repo_root), "cargo", &["audit", "--file", &lock_arg])
}

fn run_deny_check(state: &mut State, project_dir: &str) -> Result<(), i32> {
  if find_in_path("cargo-deny").is_none() {
    println!("cargo-deny is not installed; skipping the deny check (CI runs it).");
    state.record_missing_tool("cargo-deny");
    return Ok(());
  }
  let dir = state.repo_root.join(project_dir);
  if state.fast_mode {
    println!("==> {project_dir}: cargo deny check (offline: licenses/bans/sources)");
    run_command(Some(&dir), "cargo", &["deny", "--offline", "check", "licenses", "bans", "sources"])
  } else {
    println!("==> {project_dir}: cargo deny check");
    run_command(Some(&dir), "cargo", &["deny", "check"])
  }
}

fn run_vet_check(state: &mut State, project_dir: &str) -> Result<(), i32> {
  if find_in_path("cargo-vet").is_none() {
    println!("cargo-vet is not installed; skipping.");
    state.record_missing_tool("cargo-vet");
    return Ok(());
  }
  let dir = state.repo_root.join(project_dir);
  if !dir.join("supply-chain/config.toml").is_file() {
    println!("==> {project_dir}: cargo vet skipped (no supply-chain/config.toml; run 'cargo vet init' there to enable).");
    return Ok(());
  }
  println!("==> {project_dir}: cargo vet check");
  run_command(Some(&dir), "cargo", &["vet", "check"])
}

#[derive(Debug, Clone)]
struct XmlNode {
  tag: String,
  attrs: Vec<(String, String)>,
  children: Vec<XmlNode>,
  text: String,
}

impl XmlNode {
  fn attr(&self, name: &str) -> Option<&str> {
    self.attrs.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
  }

  fn direct_children<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a XmlNode> {
    self.children.iter().filter(move |child| child.tag == tag)
  }
}

struct XmlParser {
  chars: Vec<char>,
  pos: usize,
}

impl XmlParser {
  fn new(input: &str) -> Self {
    Self { chars: input.chars().collect(), pos: 0 }
  }

  fn starts_with(&self, literal: &str) -> bool {
    let target: Vec<char> = literal.chars().collect();
    if self.pos + target.len() > self.chars.len() {
      return false;
    }
    self.chars[self.pos..self.pos + target.len()] == target[..]
  }

  fn consume(&mut self, literal: &str) -> bool {
    if self.starts_with(literal) {
      self.pos += literal.chars().count();
      true
    } else {
      false
    }
  }

  fn skip_ws(&mut self) {
    while self.pos < self.chars.len() && self.chars[self.pos].is_whitespace() {
      self.pos += 1;
    }
  }

  fn skip_misc(&mut self) -> Result<(), String> {
    loop {
      self.skip_ws();
      if self.starts_with("<!--") {
        self.pos += 4;
        let mut found = false;
        while self.pos + 2 < self.chars.len() {
          if self.chars[self.pos] == '-' && self.chars[self.pos + 1] == '-' && self.chars[self.pos + 2] == '>' {
            self.pos += 3;
            found = true;
            break;
          }
          self.pos += 1;
        }
        if !found {
          return Err("unterminated comment".to_string());
        }
        continue;
      }
      if self.starts_with("<?") {
        self.pos += 2;
        let mut found = false;
        while self.pos + 1 < self.chars.len() {
          if self.chars[self.pos] == '?' && self.chars[self.pos + 1] == '>' {
            self.pos += 2;
            found = true;
            break;
          }
          self.pos += 1;
        }
        if !found {
          return Err("unterminated processing instruction".to_string());
        }
        continue;
      }
      break;
    }
    Ok(())
  }

  fn parse_name(&mut self) -> Result<String, String> {
    let start = self.pos;
    let mut name = String::new();
    while self.pos < self.chars.len() {
      let ch = self.chars[self.pos];
      let allowed = ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':');
      if !allowed {
        break;
      }
      name.push(ch);
      self.pos += 1;
    }
    if self.pos == start || name.is_empty() {
      return Err(format!("invalid XML name at offset {start}"));
    }
    Ok(name)
  }

  fn decode_entities(raw: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
      if ch != '&' {
        out.push(ch);
        continue;
      }
      let mut entity = String::new();
      loop {
        match chars.next() {
          Some(';') => break,
          Some(next) => {
            entity.push(next);
            if entity.len() > 32 {
              return Err("entity reference too long".to_string());
            }
          }
          None => return Err("unterminated entity reference".to_string()),
        }
      }
      match entity.as_str() {
        "amp" => out.push('&'),
        "lt" => out.push('<'),
        "gt" => out.push('>'),
        "quot" => out.push('"'),
        "apos" => out.push('\''),
        other => {
          let parsed = if let Some(hex) = other.strip_prefix("#x").or_else(|| other.strip_prefix("#X")) {
            u32::from_str_radix(hex, 16).ok()
          } else if let Some(dec) = other.strip_prefix('#') {
            dec.parse::<u32>().ok()
          } else {
            None
          };
          let Some(code) = parsed else {
            return Err(format!("unknown entity &{other};"));
          };
          let Some(decoded) = char::from_u32(code) else {
            return Err(format!("invalid character reference &{other};"));
          };
          out.push(decoded);
        }
      }
    }
    Ok(out)
  }

  fn parse_attr_value(&mut self) -> Result<String, String> {
    if self.pos >= self.chars.len() {
      return Err("unexpected end of input in attribute".to_string());
    }
    let quote = self.chars[self.pos];
    if quote != '"' && quote != '\'' {
      return Err("attribute value is not quoted".to_string());
    }
    self.pos += 1;
    let mut raw = String::new();
    while self.pos < self.chars.len() && self.chars[self.pos] != quote {
      raw.push(self.chars[self.pos]);
      self.pos += 1;
    }
    if self.pos >= self.chars.len() {
      return Err("unterminated attribute value".to_string());
    }
    self.pos += 1;
    Self::decode_entities(&raw)
  }

  fn parse_element(&mut self, parent_ns: &std::collections::HashMap<String, String>) -> Result<XmlNode, String> {
    if !self.consume("<") {
      return Err("expected element start".to_string());
    }
    let raw_tag = self.parse_name()?;
    let mut ns = parent_ns.clone();
    let mut raw_attrs = Vec::new();
    let self_closing;
    loop {
      self.skip_ws();
      if self.starts_with("/>") {
        self.pos += 2;
        self_closing = true;
        break;
      }
      if self.consume(">") {
        self_closing = false;
        break;
      }
      let attr_name = self.parse_name()?;
      self.skip_ws();
      if !self.consume("=") {
        return Err(format!("expected '=' after attribute {attr_name}"));
      }
      self.skip_ws();
      let attr_value = self.parse_attr_value()?;
      if attr_name == "xmlns" {
        ns.insert(String::new(), attr_value);
      } else if let Some(prefix) = attr_name.strip_prefix("xmlns:") {
        ns.insert(prefix.to_string(), attr_value);
      } else {
        raw_attrs.push((attr_name, attr_value));
      }
      if self.pos >= self.chars.len() {
        return Err("unterminated start tag".to_string());
      }
    }
    let resolve_name = |raw: &str, ns_map: &std::collections::HashMap<String, String>, is_attr: bool| -> Result<String, String> {
      if let Some((prefix, local)) = raw.split_once(':') {
        let uri = if let Some(found) = ns_map.get(prefix) {
          found.as_str()
        } else if prefix == "xml" {
          "http://www.w3.org/XML/1998/namespace"
        } else {
          return Err(format!("unbound namespace prefix {prefix}"));
        };
        Ok(format!("{{{uri}}}{local}"))
      } else if !is_attr {
        if let Some(uri) = ns_map.get("") {
          if !uri.is_empty() {
            return Ok(format!("{{{uri}}}{raw}"));
          }
        }
        Ok(raw.to_string())
      } else {
        Ok(raw.to_string())
      }
    };
    let tag = resolve_name(&raw_tag, &ns, false)?;
    let mut attrs = Vec::with_capacity(raw_attrs.len());
    for (name, value) in raw_attrs {
      attrs.push((resolve_name(&name, &ns, true)?, value));
    }
    let mut node = XmlNode { tag, attrs, children: Vec::new(), text: String::new() };
    if self_closing {
      return Ok(node);
    }
    loop {
      if self.pos >= self.chars.len() {
        return Err("unexpected end of input".to_string());
      }
      if self.starts_with("</") {
        self.pos += 2;
        let closing = self.parse_name()?;
        self.skip_ws();
        if !self.consume(">") {
          return Err("unterminated end tag".to_string());
        }
        if closing != raw_tag {
          return Err(format!("mismatched closing tag </{closing}> for <{raw_tag}>"));
        }
        return Ok(node);
      }
      if self.starts_with("<!--") {
        self.skip_misc()?;
        continue;
      }
      if self.starts_with("<![CDATA[") {
        self.pos += 9;
        let mut found = false;
        while self.pos + 2 < self.chars.len() {
          if self.chars[self.pos] == ']' && self.chars[self.pos + 1] == ']' && self.chars[self.pos + 2] == '>' {
            self.pos += 3;
            found = true;
            break;
          }
          node.text.push(self.chars[self.pos]);
          self.pos += 1;
        }
        if !found {
          return Err("unterminated CDATA section".to_string());
        }
        continue;
      }
      if self.starts_with("<?") {
        self.skip_misc()?;
        continue;
      }
      if self.starts_with("<") {
        let child = self.parse_element(&ns)?;
        node.children.push(child);
        continue;
      }
      let start = self.pos;
      while self.pos < self.chars.len() && self.chars[self.pos] != '<' {
        self.pos += 1;
      }
      let raw: String = self.chars[start..self.pos].iter().collect();
      let decoded = Self::decode_entities(&raw)?;
      node.text.push_str(&decoded);
    }
  }

  fn parse_document(&mut self) -> Result<XmlNode, String> {
    self.skip_misc()?;
    if self.pos >= self.chars.len() {
      return Err("empty document".to_string());
    }
    let empty_ns = std::collections::HashMap::new();
    let root = self.parse_element(&empty_ns)?;
    self.skip_misc()?;
    if self.pos != self.chars.len() {
      return Err("trailing data after root element".to_string());
    }
    Ok(root)
  }
}

fn parse_xml(input: &str) -> Result<XmlNode, String> {
  let trimmed = input.strip_prefix('\u{feff}').unwrap_or(input);
  XmlParser::new(trimmed).parse_document()
}

fn scan_resource_refs(value: &str, qualifier: &str, refs: &mut BTreeSet<(String, String, String)>) {
  let bytes = value.as_bytes();
  let types = ["style", "string", "color", "dimen", "bool", "integer", "array"];
  let mut index = 0;
  while index < bytes.len() {
    if bytes[index] == b'@' {
      let mut cursor = index + 1;
      let framework = value[cursor..].starts_with("android:");
      if framework {
        cursor += "android:".len();
      }
      let mut matched = None;
      for kind in types {
        if value[cursor..].starts_with(kind) {
          let after = cursor + kind.len();
          if bytes.get(after) == Some(&b'/') {
            let mut name_end = after + 1;
            let name_start = name_end;
            while name_end < bytes.len() {
              let byte = bytes[name_end];
              if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.' {
                name_end += 1;
              } else {
                break;
              }
            }
            if name_end > name_start {
              matched = Some((kind, &value[name_start..name_end], name_end));
            }
          }
        }
        if matched.is_some() {
          break;
        }
      }
      if let Some((kind, name, end)) = matched {
        if !framework {
          refs.insert((qualifier.to_string(), kind.to_string(), name.to_string()));
        }
        index = end;
        continue;
      }
    }
    index += 1;
  }
}

fn collect_resource_refs(node: &XmlNode, qualifier: &str, refs: &mut BTreeSet<(String, String, String)>) {
  scan_resource_refs(&node.text, qualifier, refs);
  for (_, value) in &node.attrs {
    scan_resource_refs(value, qualifier, refs);
  }
  for child in &node.children {
    collect_resource_refs(child, qualifier, refs);
  }
}

fn resource_type_of(node: &XmlNode) -> Option<&'static str> {
  let tag = if node.tag == "item" { node.attr("type")? } else { node.tag.as_str() };
  match tag {
    "style" => Some("style"),
    "string" => Some("string"),
    "color" => Some("color"),
    "dimen" => Some("dimen"),
    "bool" => Some("bool"),
    "integer" => Some("integer"),
    "array" => Some("array"),
    "string-array" => Some("array"),
    "integer-array" => Some("array"),
    _ => None,
  }
}

fn collect_resource_defs(node: &XmlNode, qualifier: &str, defs: &mut BTreeSet<(String, String, String)>) {
  if let (Some(name), Some(res_type)) = (node.attr("name"), resource_type_of(node)) {
    defs.insert((qualifier.to_string(), res_type.to_string(), name.to_string()));
  }
  for child in &node.children {
    collect_resource_defs(child, qualifier, defs);
  }
}

fn strip_kotlin_comments(source: &str) -> String {
  let chars: Vec<char> = source.chars().collect();
  let size = chars.len();
  let mut out = String::new();
  let mut index = 0;
  let mut block_depth = 0usize;
  let mut in_line_comment = false;
  let mut in_raw_string = false;
  let mut quote: Option<char> = None;
  while index < size {
    let ch = chars[index];
    let following = chars.get(index + 1).copied();
    let third = chars.get(index + 2).copied();
    if in_raw_string {
      if ch == '"' && following == Some('"') && third == Some('"') {
        out.push_str("   ");
        in_raw_string = false;
        index += 3;
        continue;
      }
      out.push(if ch == '\n' { '\n' } else { ' ' });
      index += 1;
      continue;
    }
    if in_line_comment {
      if ch == '\n' {
        in_line_comment = false;
        out.push('\n');
      } else {
        out.push(' ');
      }
      index += 1;
      continue;
    }
    if block_depth > 0 {
      if ch == '/' && following == Some('*') {
        out.push_str("  ");
        block_depth += 1;
        index += 2;
        continue;
      }
      if ch == '*' && following == Some('/') {
        out.push_str("  ");
        block_depth -= 1;
        index += 2;
        continue;
      }
      out.push(if ch == '\n' { '\n' } else { ' ' });
      index += 1;
      continue;
    }
    if let Some(active_quote) = quote {
      out.push(ch);
      if ch == '\\' {
        if let Some(next) = following {
          out.push(next);
          index += 2;
          continue;
        }
      }
      if ch == active_quote {
        quote = None;
      }
      index += 1;
      continue;
    }
    if ch == '"' && following == Some('"') && third == Some('"') {
      in_raw_string = true;
      out.push_str("   ");
      index += 3;
      continue;
    }
    if ch == '/' && following == Some('/') {
      in_line_comment = true;
      out.push_str("  ");
      index += 2;
      continue;
    }
    if ch == '/' && following == Some('*') {
      block_depth = 1;
      out.push_str("  ");
      index += 2;
      continue;
    }
    if ch == '"' || ch == '\'' {
      quote = Some(ch);
    }
    out.push(ch);
    index += 1;
  }
  out
}

fn has_active_line(source: &str, needle: &str) -> bool {
  let masked = strip_kotlin_comments(source);
  let mut collapsed = String::with_capacity(masked.len());
  let mut previous_space = false;
  for ch in masked.chars() {
    if ch == ' ' {
      if previous_space {
        continue;
      }
      previous_space = true;
      collapsed.push(' ');
    } else {
      previous_space = false;
      collapsed.push(ch);
    }
  }
  collapsed.split('\n').map(|line| line.trim_end_matches('\r')).any(|line| line.contains(needle))
}

fn take_whitespace(source: &str) -> (usize, &str) {
  let mut consumed = 0;
  for (index, ch) in source.char_indices() {
    if ch.is_whitespace() {
      consumed = index + ch.len_utf8();
    } else {
      break;
    }
  }
  (consumed, &source[consumed..])
}

fn gradle_string(source: &str, key: &str) -> Option<String> {
  let mut search = 0usize;
  while let Some(relative) = source[search..].find(key) {
    let index = search + relative;
    let before_ok = index == 0
      || !matches!(
          source[..index].chars().next_back(),
          Some(prev) if prev.is_alphanumeric() || prev == '_'
      );
    let mut cursor = index + key.len();
    if before_ok {
      let (skipped, after_ws1) = take_whitespace(&source[cursor..]);
      cursor += skipped;
      if let Some(after_eq) = source[cursor..].strip_prefix('=') {
        let (skipped2, after_ws2) = take_whitespace(after_eq);
        cursor += 1 + skipped2;
        let _ = after_ws1;
        let _ = after_ws2;
        if let Some(after_quote) = source[cursor..].strip_prefix('"') {
          if let Some(end_rel) = after_quote.find('"') {
            if end_rel > 0 {
              return Some(after_quote[..end_rel].to_string());
            }
          }
        }
      }
    }
    search = index + key.len().max(1);
  }
  None
}

fn kotlin_package(source: &str) -> Option<String> {
  for raw_line in source.split('\n') {
    let line = raw_line.trim_end_matches('\r');
    let (_, after_ws) = take_whitespace(line);
    let Some(after_keyword) = after_ws.strip_prefix("package") else {
      continue;
    };
    let Some(first) = after_keyword.chars().next() else {
      continue;
    };
    if !first.is_whitespace() {
      continue;
    }
    let (_, after_ws2) = take_whitespace(after_keyword);
    let mut end = 0;
    for (index, ch) in after_ws2.char_indices() {
      if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
        end = index + ch.len_utf8();
      } else {
        break;
      }
    }
    if end > 0 {
      return Some(after_ws2[..end].to_string());
    }
  }
  None
}

fn extract_plugin_version(source: &str, plugin: &str) -> Option<String> {
  let needle = format!("id(\"{plugin}\")");
  let index = source.find(&needle)?;
  let mut cursor = index + needle.len();
  let (skipped, _) = take_whitespace(&source[cursor..]);
  if skipped == 0 {
    return None;
  }
  cursor += skipped;
  let after_version = source[cursor..].strip_prefix("version")?;
  cursor += "version".len();
  let (skipped2, after_ws) = take_whitespace(after_version);
  if skipped2 == 0 {
    return None;
  }
  cursor += skipped2;
  let after_quote = after_ws.strip_prefix('"')?;
  cursor += 1;
  let end = after_quote.find('"')?;
  if end == 0 {
    return None;
  }
  let _ = cursor;
  Some(after_quote[..end].to_string())
}

fn check_android_gate(repo_root: &Path) -> Result<(), i32> {
  let root = repo_root.join("android");
  let mut errors: Vec<String> = Vec::new();
  let manifest_path = root.join("app/src/main/AndroidManifest.xml");
  let manifest_root: Option<XmlNode> = match fs::read_to_string(&manifest_path).map_err(|e| e.to_string()).and_then(|text| parse_xml(&text))
  {
    Ok(node) => Some(node),
    Err(err) => {
      errors.push(format!("AndroidManifest.xml が well-formed ではありません: {err}"));
      None
    }
  };
  let name_attr = format!("{{{ANDROID_NS}}}name");
  let exported_attr = format!("{{{ANDROID_NS}}}exported");
  let mut refs: BTreeSet<(String, String, String)> = BTreeSet::new();
  let mut defs: BTreeSet<(String, String, String)> = BTreeSet::new();
  let mut launcher_activities: Vec<&XmlNode> = Vec::new();
  if let Some(root_node) = &manifest_root {
    if root_node.tag != "manifest" {
      errors.push(format!("AndroidManifest.xml のルート要素が manifest ではありません: {}", root_node.tag));
    }
    match root_node.direct_children("application").next() {
      None => errors.push("AndroidManifest.xml に <application> がありません".to_string()),
      Some(application) => {
        for activity in application.direct_children("activity") {
          for intent_filter in activity.direct_children("intent-filter") {
            let actions: Vec<&str> = intent_filter.direct_children("action").filter_map(|node| node.attr(&name_attr)).collect();
            let categories: Vec<&str> = intent_filter.direct_children("category").filter_map(|node| node.attr(&name_attr)).collect();
            if actions.contains(&"android.intent.action.MAIN") && categories.contains(&"android.intent.category.LAUNCHER") {
              launcher_activities.push(activity);
            }
          }
        }
        if launcher_activities.is_empty() {
          errors.push("AndroidManifest.xml に MAIN/LAUNCHER intent-filter を持つ <activity> がありません".to_string());
        } else {
          for activity in &launcher_activities {
            let name = activity.attr(&name_attr).filter(|value| !value.is_empty()).unwrap_or("(name なし)");
            let exported = activity.attr(&exported_attr);
            if exported != Some("true") && exported != Some("false") {
              errors.push(format!("launcher activity {name} に android:exported の明示指定（true/false）がありません"));
            }
          }
        }
      }
    }
    collect_resource_refs(root_node, "", &mut refs);
  }

  let res_dir = root.join("app/src/main/res");
  let mut values_files: Vec<PathBuf> = Vec::new();
  if let Ok(entries) = fs::read_dir(&res_dir) {
    for entry in entries.flatten() {
      let path = entry.path();
      let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        continue;
      };
      if !name.starts_with("values") || !path.is_dir() {
        continue;
      }
      if let Ok(files) = fs::read_dir(&path) {
        for file in files.flatten() {
          let file_path = file.path();
          let Some(file_name) = file_path.file_name().and_then(|n| n.to_str()) else {
            continue;
          };
          if file_name.ends_with(".xml") && file_path.is_file() {
            values_files.push(file_path);
          }
        }
      }
    }
  }
  values_files.sort();
  for values_file in values_files {
    let display_name = values_file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let parsed = fs::read_to_string(&values_file).map_err(|e| e.to_string()).and_then(|text| parse_xml(&text));
    match parsed {
      Ok(values_root) => {
        let parent_name = values_file.parent().and_then(|path| path.file_name()).and_then(|name| name.to_str()).unwrap_or("values");
        let qualifier = parent_name.strip_prefix("values").unwrap_or("").trim_start_matches('-').to_string();
        collect_resource_refs(&values_root, &qualifier, &mut refs);
        collect_resource_defs(&values_root, &qualifier, &mut defs);
      }
      Err(err) => {
        errors.push(format!("{display_name} が well-formed ではありません: {err}"));
      }
    }
  }
  for (qualifier, res_type, name) in &refs {
    if defs.contains(&(qualifier.clone(), res_type.clone(), name.clone())) {
      continue;
    }
    if !qualifier.is_empty() && defs.contains(&(String::new(), res_type.clone(), name.clone())) {
      continue;
    }
    let where_dir = if qualifier.is_empty() { "values/".to_string() } else { format!("values-{qualifier}/") };
    errors.push(format!("@{res_type}/{name} に対応する {res_type} リソース定義 (name=\"{name}\") が res/{where_dir} にありません"));
  }

  let root_gradle = match fs::read_to_string(root.join("build.gradle.kts")) {
    Ok(text) => text,
    Err(err) => {
      eprintln!("error: android/build.gradle.kts: {err}");
      return Err(1);
    }
  };
  let app_gradle = match fs::read_to_string(root.join("app/build.gradle.kts")) {
    Ok(text) => text,
    Err(err) => {
      eprintln!("error: android/app/build.gradle.kts: {err}");
      return Err(1);
    }
  };
  let settings_gradle = match fs::read_to_string(root.join("settings.gradle.kts")) {
    Ok(text) => text,
    Err(err) => {
      eprintln!("error: android/settings.gradle.kts: {err}");
      return Err(1);
    }
  };
  let namespace = gradle_string(&app_gradle, "namespace");
  let application_id = gradle_string(&app_gradle, "applicationId");
  let package_candidates: Vec<&str> =
    [namespace.as_deref(), application_id.as_deref()].into_iter().flatten().filter(|value| !value.is_empty()).collect();
  if !launcher_activities.is_empty() && package_candidates.is_empty() {
    errors.push("app/build.gradle.kts から namespace / applicationId を取得できません".to_string());
  }
  for activity in &launcher_activities {
    let Some(activity_name) = activity.attr(&name_attr) else {
      continue;
    };
    if package_candidates.is_empty() {
      break;
    }
    let mut resolved = false;
    let mut primary_relative_kt: Option<String> = None;
    let mut mismatch_report: Option<String> = None;
    for (index, package_name) in package_candidates.iter().enumerate() {
      let fqcn = if activity_name.starts_with('.') {
        format!("{package_name}{activity_name}")
      } else if activity_name.contains('.') {
        activity_name.to_string()
      } else {
        format!("{package_name}.{activity_name}")
      };
      let relative_kt = format!("{}.kt", fqcn.replace('.', "/"));
      if index == 0 {
        primary_relative_kt = Some(relative_kt.clone());
      }
      let kt_candidates = [root.join("app/src/main/java").join(&relative_kt), root.join("app/src/main/kotlin").join(&relative_kt)];
      let Some(kt_path) = kt_candidates.iter().find(|path| path.is_file()) else {
        continue;
      };
      let kt_text = match fs::read_to_string(kt_path) {
        Ok(text) => text,
        Err(err) => {
          eprintln!("error: {}: {err}", kt_path.display());
          return Err(1);
        }
      };
      let expected_pkg = fqcn.rsplit_once('.').map(|(prefix, _)| prefix).unwrap_or(&fqcn);
      if kotlin_package(&kt_text).as_deref() != Some(expected_pkg) {
        if mismatch_report.is_none() {
          let relative = kt_path.strip_prefix(&root).map(|p| p.display().to_string()).unwrap_or_else(|_| kt_path.display().to_string());
          mismatch_report = Some(format!("{relative} の package 宣言が {expected_pkg} ではありません"));
        }
        continue;
      }
      resolved = true;
      break;
    }
    if !resolved {
      if let Some(report) = mismatch_report {
        errors.push(report);
      } else {
        errors.push(format!(
          "launcher activity {activity_name} に対応する Kotlin ファイルがありません: app/src/main/java/{}",
          primary_relative_kt.as_deref().unwrap_or("")
        ));
      }
    }
  }

  for (name, source, needles) in [
    ("build.gradle.kts", root_gradle.as_str(), BUILD_NEEDLES),
    ("app/build.gradle.kts", app_gradle.as_str(), APP_NEEDLES),
    ("settings.gradle.kts", settings_gradle.as_str(), SETTINGS_NEEDLES),
  ] {
    for needle in needles {
      if !has_active_line(source, needle) {
        errors.push(format!("{name} に固定バージョンがありません: {needle}"));
      }
    }
  }
  let kotlin_android = extract_plugin_version(&root_gradle, "org.jetbrains.kotlin.android");
  let kotlin_compose = extract_plugin_version(&root_gradle, "org.jetbrains.kotlin.plugin.compose");
  if let (Some(android), Some(compose)) = (kotlin_android, kotlin_compose) {
    if android != compose {
      errors.push(format!("Kotlin Android と Compose compiler のバージョンが不一致です: {android} != {compose}"));
    }
  }
  if !errors.is_empty() {
    for error in errors {
      eprintln!("{error}");
    }
    return Err(1);
  }
  println!("照合 OK: android scaffold (manifest structure + pinned versions)");
  Ok(())
}

fn run_android_scaffold_gate(state: &State) -> Result<(), i32> {
  if !state.android_scaffold_ready {
    return Ok(());
  }
  println!("==> android: static scaffold gate (rust: XML + pinned versions)");
  check_android_gate(&state.repo_root)
}

fn derive_states() -> Result<(), i32> {
  let repo_root = match find_repo_root() {
    Ok(path) => path,
    Err(err) => {
      eprintln!("error: {err}");
      return Err(1);
    }
  };
  if let Err(err) = env::set_current_dir(&repo_root) {
    eprintln!("error: {}: {err}", repo_root.display());
    return Err(1);
  }
  let mut run_app = true;
  let mut run_poc = true;
  let mut run_audit = true;
  let run_deny = true;
  let mut run_vet = true;
  let mut run_release = true;
  let mut fast_mode = false;
  let mut strict_mode = false;
  let mut selected_scope = false;
  for argument in env::args().skip(1) {
    match argument.as_str() {
      "--fast" => {
        run_audit = false;
        run_vet = false;
        run_release = false;
        fast_mode = true;
      }
      "--no-release" => run_release = false,
      "--strict" => strict_mode = true,
      "--app" => {
        if selected_scope {
          eprintln!("error: --app and --poc are mutually exclusive");
          return Err(2);
        }
        selected_scope = true;
        run_poc = false;
      }
      "--poc" => {
        if selected_scope {
          eprintln!("error: --app and --poc are mutually exclusive");
          return Err(2);
        }
        selected_scope = true;
        run_app = false;
      }
      "-h" | "--help" => {
        print!("{}", usage_text());
        return Ok(());
      }
      other => {
        eprintln!("error: unknown argument: {other}");
        return Err(2);
      }
    }
  }
  let mut state = State {
    repo_root: repo_root.clone(),
    run_app,
    run_poc,
    run_audit,
    run_deny,
    run_vet,
    run_release,
    fast_mode,
    strict_mode,
    skipped_tools: Vec::new(),
    skipped_artifacts: Vec::new(),
    strict_failures: Vec::new(),
    deb_artifact_ready: false,
    android_scaffold_ready: false,
  };

  let deb_build_dir = repo_root.join("packaging/linux/build");
  let deb_ready = fs::read_dir(&deb_build_dir)
    .map(|entries| entries.flatten().any(|entry| entry.file_name().to_string_lossy().ends_with(".deb")))
    .unwrap_or(false);
  state.deb_artifact_ready = deb_ready;
  if !deb_ready {
    println!("SKIPPED: deb --verify (no built .deb in packaging/linux/build/; run packaging/linux/build-deb.rs).");
    state.record_missing_artifact("deb-artifact");
  }
  if !repo_root.join("pwa/pkg/snippets").is_dir() {
    println!(
            "SKIPPED: PWA snippet generated-hash match against pwa/pkg/snippets/ (no generated tree; snippet format and all other tests still run)."
        );
    state.record_missing_artifact("pwa-wasm-artifact");
  }
  let android_dir = repo_root.join("android");
  let scaffold_files = [
    android_dir.join("settings.gradle.kts"),
    android_dir.join("app/src/main/AndroidManifest.xml"),
    android_dir.join("build.gradle.kts"),
    android_dir.join("app/build.gradle.kts"),
  ];
  let android_ready = scaffold_files.iter().all(|path| path.is_file());
  state.android_scaffold_ready = android_ready;
  if !android_ready {
    println!("SKIPPED: android scaffold static gate (android/ scaffold files missing).");
    state.record_missing_artifact("android-scaffold");
  }

  let app_dir = repo_root.join("app");
  let poc_dir = repo_root.join("poc");
  if state.run_app {
    println!("==> app: cargo fmt --all -- --check");
    run_command(Some(&app_dir), "cargo", &["fmt", "--all", "--", "--check"])?;
    println!("==> app: cargo check --all-targets --locked");
    run_command(Some(&app_dir), "cargo", &["check", "--all-targets", "--locked"])?;
    println!("==> app: cargo test --all-targets --locked");
    run_command(Some(&app_dir), "cargo", &["test", "--all-targets", "--locked"])?;
    println!("==> app: cargo clippy --all-targets --locked -- -D warnings");
    run_command(Some(&app_dir), "cargo", &["clippy", "--all-targets", "--locked", "--", "-D", "warnings"])?;
    if state.run_release {
      println!("==> app: cargo check --release --all-targets --locked");
      run_command(Some(&app_dir), "cargo", &["check", "--release", "--all-targets", "--locked"])?;
      println!("==> app: cargo test --release --all-targets --locked");
      run_command(Some(&app_dir), "cargo", &["test", "--release", "--all-targets", "--locked"])?;
    }
    if state.run_audit {
      run_audit_check(&mut state, "app")?;
    }
    if state.run_deny {
      run_deny_check(&mut state, "app")?;
    }
    if state.run_vet {
      run_vet_check(&mut state, "app")?;
    }
  }

  if state.run_app || state.run_poc {
    for member in ["core", "win32"] {
      let member_dir = repo_root.join(member);
      println!("==> {member}: cargo test --all-targets --locked");
      run_command(Some(&member_dir), "cargo", &["test", "--all-targets", "--locked"])?;
      if member == "win32" {
        println!("==> {member}: cargo clippy --all-targets --locked -- -D warnings -D clippy::undocumented_unsafe_blocks");
        run_command(
          Some(&member_dir),
          "cargo",
          &["clippy", "--all-targets", "--locked", "--", "-D", "warnings", "-D", "clippy::undocumented_unsafe_blocks"],
        )?;
      } else {
        println!("==> {member}: cargo clippy --all-targets --locked -- -D warnings");
        run_command(Some(&member_dir), "cargo", &["clippy", "--all-targets", "--locked", "--", "-D", "warnings"])?;
      }
    }
    println!("==> core: cargo check --target wasm32-unknown-unknown --lib --locked");
    run_command(
      Some(&repo_root),
      "cargo",
      &["check", "-p", "gpui-file-explorer-core", "--target", "wasm32-unknown-unknown", "--lib", "--locked"],
    )?;
    println!("==> win32: cargo check --target x86_64-pc-windows-gnu --locked");
    run_command(Some(&repo_root), "cargo", &["check", "-p", "gfe-win32", "--target", "x86_64-pc-windows-gnu", "--locked"])?;
  } else {
    println!("SKIPPED: core/win32 member tests and cross-target checks (no scope selected)");
  }

  if state.run_poc {
    println!("==> poc: cargo fmt --all -- --check");
    run_command(Some(&poc_dir), "cargo", &["fmt", "--all", "--", "--check"])?;
    println!("==> poc: cargo check --all-targets --locked");
    run_command(Some(&poc_dir), "cargo", &["check", "--all-targets", "--locked"])?;
    println!("==> poc: cargo test --all-targets --locked");
    run_command(Some(&poc_dir), "cargo", &["test", "--all-targets", "--locked"])?;
    println!("==> poc: cargo clippy --all-targets --locked -- -D warnings");
    run_command(Some(&poc_dir), "cargo", &["clippy", "--all-targets", "--locked", "--", "-D", "warnings"])?;
    if state.run_audit {
      run_audit_check(&mut state, "poc")?;
    }
    if state.run_deny {
      run_deny_check(&mut state, "poc")?;
    }
    if state.run_vet {
      run_vet_check(&mut state, "poc")?;
    }
  }

  run_pwa_test(&mut state)?;
  run_desktop_file_validate(&mut state)?;
  run_deb_verify(&mut state)?;
  run_android_scaffold_gate(&state)?;

  if !state.skipped_tools.is_empty() {
    println!();
    println!("Skipped checks (tool not installed):");
    for tool in &state.skipped_tools {
      println!("SKIPPED: {tool} not installed");
    }
  }
  if !state.skipped_artifacts.is_empty() {
    println!();
    println!("Skipped checks (build artifact not present):");
    for artifact in &state.skipped_artifacts {
      println!("SKIPPED: {artifact} not present");
    }
  }
  if !state.strict_failures.is_empty() {
    eprintln!("error: --strict: required tool(s)/artifact(s) not available: {}", state.strict_failures.join(" "));
    return Err(1);
  }
  println!("All checks passed.");
  Ok(())
}

fn main() {
  if let Err(code) = derive_states() {
    std::process::exit(code);
  }
}
