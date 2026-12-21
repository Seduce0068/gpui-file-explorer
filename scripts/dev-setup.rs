// SPDX-License-Identifier: AGPL-3.0-or-later
#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

fn pkg_config_has_xkbcommon_x11() -> bool {
  Command::new("pkg-config")
    .args(["--exists", "xkbcommon-x11"])
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false)
}

fn find_ldconfig_library(lines: &str) -> Option<String> {
  for line in lines.lines() {
    if line.contains("libxkbcommon-x11.so.0") {
      if let Some(token) = line.split_whitespace().last() {
        return Some(token.to_string());
      }
    }
  }
  None
}

fn remove_shims(repo_root: &Path) -> Result<(), String> {
  for crate_name in ["app", "poc"] {
    let native_libs = repo_root.join(crate_name).join("native-libs");
    let link = native_libs.join("libxkbcommon-x11.so");
    match fs::remove_file(&link) {
      Ok(()) => {}
      Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
      Err(err) => return Err(format!("failed to remove {}: {err}", link.display())),
    }
    let _ = fs::remove_dir(&native_libs);
  }
  Ok(())
}

fn main() {
  let repo_root = match find_repo_root() {
    Ok(path) => path,
    Err(err) => {
      eprintln!("error: {err}");
      std::process::exit(1);
    }
  };

  if pkg_config_has_xkbcommon_x11() {
    println!("xkbcommon-x11 development files found via pkg-config.");
    println!("Removing local shims (not needed on this host).");
    if let Err(err) = remove_shims(&repo_root) {
      eprintln!("error: {err}");
      std::process::exit(1);
    }
    return;
  }

  let mut runtime_lib: Option<PathBuf> = None;
  for candidate in [
    "/usr/lib/x86_64-linux-gnu/libxkbcommon-x11.so.0",
    "/usr/lib/libxkbcommon-x11.so.0",
    "/usr/lib64/libxkbcommon-x11.so.0",
    "/usr/lib/aarch64-linux-gnu/libxkbcommon-x11.so.0",
  ] {
    if Path::new(candidate).exists() {
      runtime_lib = Some(PathBuf::from(candidate));
      break;
    }
  }
  if runtime_lib.is_none() {
    if let Ok(output) = Command::new("ldconfig").arg("-p").stdout(Stdio::piped()).stderr(Stdio::null()).output() {
      let text = String::from_utf8_lossy(&output.stdout);
      if let Some(found) = find_ldconfig_library(&text) {
        runtime_lib = Some(PathBuf::from(found));
      }
    }
  }

  if pkg_config_has_xkbcommon_x11() {
    println!("xkbcommon-x11 development files found via pkg-config.");
    println!("Removing local shims (not needed on this host).");
    if let Err(err) = remove_shims(&repo_root) {
      eprintln!("error: {err}");
      std::process::exit(1);
    }
    return;
  }

  let runtime_lib = match runtime_lib {
    Some(path) if path.exists() => path,
    _ => {
      eprintln!("error: could not find libxkbcommon-x11.so.0 on this host.");
      eprintln!("Install the development package instead: sudo apt install libxkbcommon-x11-dev");
      std::process::exit(1);
    }
  };

  for crate_name in ["app", "poc"] {
    let native_libs = repo_root.join(crate_name).join("native-libs");
    if let Err(err) = fs::create_dir_all(&native_libs) {
      eprintln!("error: {}: {err}", native_libs.display());
      std::process::exit(1);
    }
    let link = native_libs.join("libxkbcommon-x11.so");
    if let Ok(meta) = fs::symlink_metadata(&link) {
      if meta.is_dir() {
        eprintln!("error: {} is a directory; refusing to replace it", link.display());
        std::process::exit(1);
      }
      if let Err(err) = fs::remove_file(&link) {
        eprintln!("error: {}: {err}", link.display());
        std::process::exit(1);
      }
    }
    if let Err(err) = symlink(&runtime_lib, &link) {
      eprintln!("error: {}: {err}", link.display());
      std::process::exit(1);
    }
    println!("Created {} -> {}", link.display(), runtime_lib.display());
  }
  println!("Each crate's build.rs adds its native-libs directory to the linker search path.");
}
