// SPDX-License-Identifier: AGPL-3.0-or-later
#![forbid(unsafe_code)]

use std::env;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const MARKER: &str = ".perf-fixture-marker";
const NAME_PREFIX: &str = "entry_";
const MARKER_SIGNATURE: &str = "fixture=gpui-file-explorer/read_entries";

fn usage() {
  print!(
    "Usage:\n  gen-perf-fixture.rs [--tmp-root DIR] [--cleanup] [COUNT [OUTPUT_DIR]]\n\n\
Arguments:\n  COUNT       Number of empty files (default: 1000, max: 2000000).\n  \
OUTPUT_DIR  Destination directory (default: TMP_ROOT/gpui-fe-perf-COUNT).\n              \
Must be a strict descendant of --tmp-root.\n\n\
Options:\n  --tmp-root DIR  Required. User-provided temp directory that bounds all\n                  \
writes (e.g. /tmp or the result of mktemp -d).\n  \
--cleanup       Remove OUTPUT_DIR instead of creating it. Only removes a\n                  \
directory that contains our marker file.\n  \
-h, --help      Show this help.\n"
  );
}

fn dirname(path: &str) -> String {
  let mut s = path;
  while s.len() > 1 && s.ends_with('/') {
    s = &s[..s.len() - 1];
  }
  if s.is_empty() {
    return ".".to_string();
  }
  match s.rfind('/') {
    Some(0) => "/".to_string(),
    Some(index) => {
      let trimmed = s[..index].trim_end_matches('/');
      if trimmed.is_empty() {
        "/".to_string()
      } else {
        trimmed.to_string()
      }
    }
    None => ".".to_string(),
  }
}

fn basename(path: &str) -> String {
  let mut s = path;
  while s.len() > 1 && s.ends_with('/') {
    s = &s[..s.len() - 1];
  }
  if s.is_empty() {
    return String::new();
  }
  if s == "/" {
    return "/".to_string();
  }
  match s.rfind('/') {
    Some(index) => s[index + 1..].to_string(),
    None => s.to_string(),
  }
}

fn canonicalise(path: &str) -> Result<PathBuf, String> {
  let raw = Path::new(path);
  if raw.is_dir() {
    return fs::canonicalize(raw).map_err(|e| format!("cannot resolve {path}: {e}"));
  }
  let parent = dirname(path);
  let base = basename(path);
  let parent_path = Path::new(&parent);
  if !parent_path.is_dir() {
    return Err(format!("parent directory does not exist: {parent}"));
  }
  let resolved = fs::canonicalize(parent_path).map_err(|e| format!("cannot resolve parent {parent}: {e}"))?;
  if base == "/" || base == "." || base == ".." {
    Ok(resolved)
  } else {
    Ok(resolved.join(base))
  }
}

fn has_our_marker(dir: &Path) -> bool {
  let marker = dir.join(MARKER);
  if !marker.is_file() {
    return false;
  }
  match fs::read_to_string(&marker) {
    Ok(text) => text.lines().any(|line| line == MARKER_SIGNATURE),
    Err(_) => false,
  }
}

fn format_timestamp() -> String {
  if let Ok(output) = Command::new("date").arg("+%Y-%m-%dT%H:%M:%S%:z").stdout(Stdio::piped()).stderr(Stdio::null()).output() {
    if output.status.success() {
      let text = String::from_utf8_lossy(&output.stdout);
      let trimmed = text.trim_end_matches('\n');
      if !trimmed.is_empty() {
        return trimmed.to_string();
      }
    }
  }
  let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
  let days = secs.div_euclid(86_400);
  let rem = secs.rem_euclid(86_400);
  let (year, month, day) = civil_from_days(days);
  let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
  format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}+00:00")
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
  let z = days + 719_468;
  let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
  let doe = z - era * 146_097;
  let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
  let y = yoe + era * 400;
  let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
  let mp = (5 * doy + 2) / 153;
  let d = doy - (153 * mp + 2) / 5 + 1;
  let m = if mp < 10 { mp + 3 } else { mp - 9 };
  (if m <= 2 { y + 1 } else { y }, m, d)
}

struct PartialGuard {
  path: PathBuf,
  active: bool,
}

impl Drop for PartialGuard {
  fn drop(&mut self) {
    if self.active && self.path.join(MARKER).is_file() {
      let _ = fs::remove_dir_all(&self.path);
    }
  }
}

fn run() -> Result<(), String> {
  let mut tmp_root = String::new();
  let mut out_dir = String::new();
  let mut cleanup = false;
  let mut count = "1000".to_string();
  let mut count_set = false;
  let args: Vec<String> = env::args().skip(1).collect();
  let mut index = 0;
  while index < args.len() {
    let arg = &args[index];
    match arg.as_str() {
      "--tmp-root" => {
        if index + 1 >= args.len() {
          return Err("--tmp-root needs a value".to_string());
        }
        tmp_root = args[index + 1].clone();
        index += 2;
        continue;
      }
      "--cleanup" => cleanup = true,
      "-h" | "--help" => {
        usage();
        return Ok(());
      }
      "--" => {}
      _ if arg.starts_with('-') => return Err(format!("unknown option: {arg}")),
      _ => {
        if !count_set {
          count = arg.clone();
          count_set = true;
        } else if out_dir.is_empty() {
          out_dir = arg.clone();
        } else {
          return Err("too many positional arguments".to_string());
        }
      }
    }
    index += 1;
  }

  if tmp_root.is_empty() {
    return Err("--tmp-root is required (refusing to guess a write location)".to_string());
  }
  if tmp_root == "/" {
    return Err("--tmp-root must not be /".to_string());
  }
  let tmp_root_path = Path::new(&tmp_root);
  if !tmp_root_path.is_dir() {
    return Err(format!("temp root is not a directory: {tmp_root}"));
  }
  let writable = fs::metadata(tmp_root_path).map(|meta| meta.permissions().mode() & 0o222 != 0).unwrap_or(false);
  if !writable {
    return Err(format!("temp root is not writable: {tmp_root}"));
  }
  if count.is_empty() || !count.bytes().all(|b| b.is_ascii_digit()) {
    return Err(format!("COUNT must be a decimal integer: {count}"));
  }
  let count_value: u64 = count.parse().map_err(|_| format!("COUNT must be a decimal integer: {count}"))?;
  if count_value < 1 {
    return Err("COUNT must be at least 1".to_string());
  }
  if count_value > 2_000_000 {
    return Err(format!("COUNT above safety cap 2000000: {count}"));
  }

  let tmp_root_abs = canonicalise(&tmp_root)?;
  if tmp_root_abs == Path::new("/") {
    return Err("--tmp-root must not be /".to_string());
  }
  if out_dir.is_empty() {
    out_dir = format!("{}/gpui-fe-perf-{count}", tmp_root_abs.to_string_lossy());
  }
  let out_dir_abs = canonicalise(&out_dir)?;
  if out_dir_abs == tmp_root_abs || !out_dir_abs.starts_with(&tmp_root_abs) {
    return Err(format!("OUTPUT_DIR must be strictly inside --tmp-root: {}", out_dir_abs.display()));
  }

  if cleanup {
    if !out_dir_abs.exists() {
      return Err(format!("nothing to clean: {}", out_dir_abs.display()));
    }
    if !out_dir_abs.join(MARKER).is_file() {
      return Err(format!("refusing to remove a directory without our marker: {}", out_dir_abs.display()));
    }
    if !has_our_marker(&out_dir_abs) {
      return Err(format!("refusing to remove a directory whose marker was not created by this script: {}", out_dir_abs.display()));
    }
    let name = out_dir_abs.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if !name.starts_with("gpui-fe-perf-") {
      return Err(format!("refusing to remove a directory with an unexpected name: {}", out_dir_abs.display()));
    }
    fs::remove_dir_all(&out_dir_abs).map_err(|e| format!("failed to remove {}: {e}", out_dir_abs.display()))?;
    println!("removed fixture: {}", out_dir_abs.display());
    return Ok(());
  }

  let created;
  if let Ok(meta) = fs::symlink_metadata(&out_dir_abs) {
    let is_dir_not_link = meta.is_dir() && !meta.file_type().is_symlink();
    if !is_dir_not_link {
      return Err(format!("OUTPUT_DIR exists but is not a directory: {}", out_dir_abs.display()));
    }
    if !out_dir_abs.join(MARKER).is_file() {
      return Err(format!(
        "refusing to write into pre-existing directory without our marker (would overwrite user data): {}",
        out_dir_abs.display()
      ));
    }
    if !has_our_marker(&out_dir_abs) {
      return Err(format!(
        "refusing to write into pre-existing directory whose marker was not created by this script: {}",
        out_dir_abs.display()
      ));
    }
    created = false;
  } else {
    fs::create_dir_all(&out_dir_abs).map_err(|e| format!("failed to create {}: {e}", out_dir_abs.display()))?;
    created = true;
  }

  let mut guard = PartialGuard { path: out_dir_abs.clone(), active: created };

  if created {
    let marker_path = out_dir_abs.join(MARKER);
    let marker_text = format!("{MARKER_SIGNATURE}\ncount={count}\ncreated_at={}\n", format_timestamp());
    fs::write(&marker_path, marker_text).map_err(|e| format!("failed to write {}: {e}", marker_path.display()))?;
  }

  for number in 1..=count_value {
    let name = format!("{NAME_PREFIX}{number:06}");
    let file_path = out_dir_abs.join(name);
    File::create(&file_path).map_err(|e| format!("failed to create {}: {e}", file_path.display()))?;
  }

  let mut actual: u64 = 0;
  if let Ok(entries) = fs::read_dir(&out_dir_abs) {
    for entry in entries.flatten() {
      let file_name = entry.file_name();
      let name = file_name.to_string_lossy();
      if name.starts_with(NAME_PREFIX) && entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
        actual += 1;
      }
    }
  }
  if actual != count_value {
    return Err(format!("expected {count} files, found {actual}"));
  }

  guard.active = false;
  println!("created {actual} empty files in {}", out_dir_abs.display());
  Ok(())
}

fn main() {
  if let Err(err) = run() {
    eprintln!("error: {err}");
    std::process::exit(1);
  }
}
