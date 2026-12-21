// SPDX-License-Identifier: AGPL-3.0-or-later
#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

fn is_executable(path: &Path) -> bool {
  fs::metadata(path).map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
  if binary.contains('/') {
    let path = Path::new(binary);
    return if is_executable(path) { Some(path.to_path_buf()) } else { None };
  }
  let paths = env::var_os("PATH")?;
  for dir in env::split_paths(&paths) {
    let dir = if dir.as_os_str().is_empty() { PathBuf::from(".") } else { dir };
    let candidate = dir.join(binary);
    if is_executable(&candidate) {
      return Some(candidate);
    }
  }
  None
}

fn run_in_dir(dir: &Path, program: &str, args: &[&str]) -> Result<(), String> {
  let status = Command::new(program).args(args).current_dir(dir).status().map_err(|e| format!("failed to run {program}: {e}"))?;
  if status.success() {
    Ok(())
  } else {
    Err(format!("{program} exited with {status}"))
  }
}

fn run_combined(program: &Path, args: &[&str], ld_path: Option<&str>) -> (i32, String) {
  let mut command = Command::new(program);
  command.args(args);
  if let Some(ld) = ld_path {
    command.env("LD_LIBRARY_PATH", ld);
  }
  match command.output() {
    Ok(output) => {
      let code = output.status.code().unwrap_or(1);
      let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
      let stderr = String::from_utf8_lossy(&output.stderr);
      if !stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
          text.push('\n');
        }
        text.push_str(&stderr);
      }
      (code, text)
    }
    Err(err) => (127, format!("{err}\n")),
  }
}

fn find_first_deb(dir: &Path, package: &str) -> Option<PathBuf> {
  let prefix = format!("{package}_");
  let entries = fs::read_dir(dir).ok()?;
  for entry in entries.flatten() {
    let name = entry.file_name().to_string_lossy().to_string();
    if name.starts_with(&prefix) && name.ends_with(".deb") {
      return Some(entry.path());
    }
  }
  None
}

fn find_executable_in_tree(root: &Path, binary: &str) -> Option<PathBuf> {
  let mut stack = vec![root.to_path_buf()];
  while let Some(dir) = stack.pop() {
    let entries = match fs::read_dir(&dir) {
      Ok(entries) => entries,
      Err(_) => continue,
    };
    for entry in entries.flatten() {
      let path = entry.path();
      let file_type = match entry.file_type() {
        Ok(file_type) => file_type,
        Err(_) => continue,
      };
      if file_type.is_dir() {
        stack.push(path);
      } else if file_type.is_file() {
        if entry.file_name() == binary {
          let executable = fs::metadata(&path).map(|meta| meta.permissions().mode() & 0o100 != 0).unwrap_or(false);
          if executable {
            return Some(path);
          }
        }
      }
    }
  }
  None
}

fn install_deb(tmp_dir: &Path, bin_dir: &Path, package: &str, binary: &str) -> Result<(), String> {
  if find_in_path(binary).is_some() {
    println!("{binary}: already on PATH");
    return Ok(());
  }
  let installed = bin_dir.join(binary);
  if is_executable(&installed) {
    println!("{binary}: already installed in {}", bin_dir.display());
    return Ok(());
  }
  println!("Downloading {package} (no sudo)...");
  run_in_dir(tmp_dir, "apt-get", &["download", package])?;
  let deb = find_first_deb(tmp_dir, package).ok_or_else(|| format!("could not download {package}"))?;
  let deb_arg = deb.to_string_lossy().into_owned();
  let root_arg = tmp_dir.join("root").to_string_lossy().into_owned();
  run_in_dir(tmp_dir, "dpkg-deb", &["-x", &deb_arg, &root_arg])?;
  let source = find_executable_in_tree(&tmp_dir.join("root"), binary).ok_or_else(|| format!("{binary} not found in {}", deb.display()))?;
  fs::copy(&source, &installed).map_err(|e| format!("failed to copy {} to {}: {e}", source.display(), installed.display()))?;
  fs::set_permissions(&installed, fs::Permissions::from_mode(0o755))
    .map_err(|e| format!("failed to chmod {}: {e}", installed.display()))?;
  println!("{binary}: installed to {}", installed.display());
  Ok(())
}

fn copy_tree_entry(src: &Path, dest_dir: &Path) -> Result<(), String> {
  let file_name = src.file_name().ok_or_else(|| format!("invalid path: {}", src.display()))?;
  let dest = dest_dir.join(file_name);
  let meta = fs::symlink_metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
  if meta.file_type().is_symlink() {
    let target = fs::read_link(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if let Ok(existing) = fs::symlink_metadata(&dest) {
      if existing.is_dir() {
        fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
      } else {
        fs::remove_file(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
      }
    }
    symlink(&target, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
  } else if meta.is_file() {
    if dest.exists() {
      let existing = fs::symlink_metadata(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
      if existing.is_dir() {
        fs::remove_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
      } else {
        fs::remove_file(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
      }
    }
    fs::copy(src, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    fs::set_permissions(&dest, meta.permissions()).map_err(|e| format!("{}: {e}", dest.display()))?;
  }
  Ok(())
}

fn rescue_libxdo3(tmp_dir: &Path, bin_dir: &Path, lib_dir: &Path) -> Result<(), String> {
  let xdotool = bin_dir.join("xdotool");
  if !is_executable(&xdotool) {
    return Ok(());
  }
  let (_, ldd_out) = run_combined(Path::new("ldd"), &[xdotool.to_string_lossy().as_ref()], None);
  if !ldd_out.contains("not found") {
    return Ok(());
  }
  println!("xdotool: unresolved shared library detected; extracting libxdo3 privately (no sudo)...");
  let status = Command::new("apt-get").args(["download", "libxdo3"]).current_dir(tmp_dir).status();
  if !matches!(status, Ok(s) if s.success()) {
    eprintln!("warning: could not download libxdo3; ldd will report the missing dependency below");
    return Ok(());
  }
  let deb = match find_first_deb(tmp_dir, "libxdo3") {
    Some(deb) => deb,
    None => {
      eprintln!("warning: libxdo3 .deb not found after download");
      return Ok(());
    }
  };
  let deb_arg = deb.to_string_lossy().into_owned();
  let root_arg = tmp_dir.join("root").to_string_lossy().into_owned();
  run_in_dir(tmp_dir, "dpkg-deb", &["-x", &deb_arg, &root_arg])?;
  let root = tmp_dir.join("root");
  let mut stack = vec![root];
  let mut matches = Vec::new();
  while let Some(dir) = stack.pop() {
    let entries = match fs::read_dir(&dir) {
      Ok(entries) => entries,
      Err(_) => continue,
    };
    for entry in entries.flatten() {
      let path = entry.path();
      let file_type = match entry.file_type() {
        Ok(file_type) => file_type,
        Err(_) => continue,
      };
      if file_type.is_dir() {
        stack.push(path);
        continue;
      }
      let name = entry.file_name().to_string_lossy().to_string();
      if name.starts_with("libxdo.so") && (file_type.is_file() || file_type.is_symlink()) {
        matches.push(path);
      }
    }
  }
  for path in matches {
    let _ = copy_tree_entry(&path, lib_dir);
  }
  println!("libxdo3: extracted to {}", lib_dir.display());
  Ok(())
}

fn verify_linkage(path: &Path, ld_path: Option<&str>) -> bool {
  let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
  let path_arg = path.to_string_lossy().into_owned();
  let (_, ldd_out) = run_combined(Path::new("ldd"), &[&path_arg], ld_path);
  if ldd_out.contains("not found") {
    println!("ldd WARN : {name} -> unresolved dependencies:");
    for line in ldd_out.lines().filter(|line| line.contains("not found")) {
      println!("           {line}");
    }
    return false;
  }
  println!("ldd OK   : {name} (all shared libraries resolved)");
  true
}

fn smoke(label: &str, command: &Path, args: &[&str], ld_path: Option<&str>) {
  let (code, out) = run_combined(command, args, ld_path);
  if code == 0 {
    println!("smoke OK   : {label} (exit 0)");
  } else {
    println!("smoke WARN : {label} (exit {code})");
  }
  if !out.is_empty() {
    let first = out.lines().next().unwrap_or("");
    println!("             {first}");
  }
}

fn run() -> Result<(), String> {
  let home = env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
  let e2e_dir = env::var("E2E_TOOLS_DIR").unwrap_or_else(|_| format!("{home}/.local/e2e-tools"));
  let e2e_dir = PathBuf::from(e2e_dir);
  let bin_dir = e2e_dir.join("bin");
  let lib_dir = e2e_dir.join("lib");
  let tmp_dir = e2e_dir.join(".deb");
  for dir in [&bin_dir, &lib_dir, &tmp_dir] {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
  }

  install_deb(&tmp_dir, &bin_dir, "wtype", "wtype")?;
  install_deb(&tmp_dir, &bin_dir, "xdotool", "xdotool")?;
  install_deb(&tmp_dir, &bin_dir, "ydotool", "ydotool")?;

  rescue_libxdo3(&tmp_dir, &bin_dir, &lib_dir)?;

  let has_private_lib = fs::read_dir(&lib_dir)
    .map(|entries| {
      entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_string();
        name.starts_with("lib") && name.contains(".so")
      })
    })
    .unwrap_or(false);
  let mut ld_value = env::var("LD_LIBRARY_PATH").ok();
  if has_private_lib {
    let composed = match &ld_value {
      Some(previous) if !previous.is_empty() => {
        format!("{}:{previous}", lib_dir.display())
      }
      _ => lib_dir.display().to_string(),
    };
    ld_value = Some(composed);
  }
  let ld_opt = ld_value.as_deref();

  println!();
  println!("=== [A] Binary-install / link check (expected: PASS) ===");
  let mut link_warn = false;
  for binary in ["wtype", "xdotool", "ydotool"] {
    let path = bin_dir.join(binary);
    if is_executable(&path) {
      if !verify_linkage(&path, ld_opt) {
        link_warn = true;
      }
    } else {
      println!("ldd SKIP   : {binary} (not installed in {})", bin_dir.display());
    }
  }

  println!();
  println!("=== Smoke tests (binary invocations, NOT input delivery) ===");
  let xdotool = bin_dir.join("xdotool");
  if is_executable(&xdotool) {
    smoke("xdotool --version", &xdotool, &["--version"], ld_opt);
  }
  let wtype = bin_dir.join("wtype");
  if is_executable(&wtype) {
    smoke("wtype --version (best effort)", &wtype, &["--version"], ld_opt);
  }
  let ydotool = bin_dir.join("ydotool");
  if is_executable(&ydotool) {
    smoke("ydotool help", &ydotool, &["help"], ld_opt);
  }

  println!();
  println!("=== Shell setup ===");
  println!("  export PATH=\"{}:${{PATH}}\"", bin_dir.display());
  if let Some(value) = &ld_value {
    if !value.is_empty() {
      println!("  export LD_LIBRARY_PATH=\"{value}\"");
    }
  }

  println!();
  println!("=== Probe guide — two different purposes (do not confuse them) ===");
  println!();
  println!("[A] Binary-installed / link check — expected to PASS (install succeeded):");
  println!("  xdotool --version        -> exit 0, 'xdotool version ...'");
  println!("  wtype --version          -> this 0.4 build: exit 1 'Missing argument to --version'");
  println!("                              (no version flag; ldd OK is the authoritative check)");
  println!("  ydotool help             -> exit 0, command list");
  println!("  ldd '{}' | grep 'not found'   -> expected: no output", bin_dir.join("xdotool").display());
  println!();
  println!("[B] Input-delivery check — expected: does NOT prove delivery to the Wayland app:");
  println!("  xdotool getactivewindow  -> here: exit 0 + window ID (Xwayland query works),");
  println!("                              BUT that only proves the X11/Xwayland side; XTEST");
  println!("                              keys still never reach the Wayland-native gpui app");
  println!("                              ('Control input devices' portal unapproved)");
  println!("  wtype -k a               -> needs zwp_virtual_keyboard_v1; KWin does not support it");
  println!("  ydotool key F1           -> needs /dev/uinput (root:root 0600, sudo-less here)");
  println!("  => Failure here is EXPECTED. Use GPUI_FE_DEBUG_* hooks + Portal screenshots");
  println!("     for local UI-state verification (details in app/README.md).");

  println!();
  println!("NOTE: ydotool needs /dev/uinput access. This script never changes system");
  println!("permissions and never runs root commands. To enable it manually (root, optional):");
  println!("  install -d /etc/udev/rules.d");
  println!("  printf '%s\\n' 'KERNEL==\"uinput\", SUBSYSTEM==\"misc\", TAG+=\"uaccess\"' > /etc/udev/rules.d/99-uinput.rules");
  println!("  udevadm control --reload");
  println!("  udevadm trigger --subsystem-match=misc");
  println!("Then log out/in to the Wayland session and re-run: ydotool key F1");

  if link_warn {
    eprintln!("ERROR: unresolved shared libraries remain (see ldd WARN above).");
    return Err(String::new());
  }
  Ok(())
}

fn main() {
  if let Err(err) = run() {
    if !err.is_empty() {
      eprintln!("error: {err}");
    }
    std::process::exit(1);
  }
}
