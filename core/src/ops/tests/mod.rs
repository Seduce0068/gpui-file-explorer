// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`tests`) for `crate::ops`.

use super::*;
use std::fs;
use std::path::{Path, PathBuf};

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gpui-fe-ops-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

/// Destination on a second filesystem for the EXDEV fallback tests.
/// `/dev/shm` is a tmpfs on Linux. Return `None` with a clear message when
/// it is missing/unwritable or shares a device with `/tmp`, so the tests
/// stay meaningful in restricted containers.
#[cfg(target_os = "linux")]
fn exdev_shm_dest_dir(tag: &str) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;

    let root = Path::new("/dev/shm");
    if !root.is_dir() {
        eprintln!("skip: /dev/shm is not a directory; EXDEV fallback not exercised");
        return None;
    }
    let dir = root.join(format!(
        "gpui-fe-exdev-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    if fs::create_dir(&dir).is_err() {
        eprintln!("skip: /dev/shm is not writable; EXDEV fallback not exercised");
        return None;
    }
    let device_of = |path: &Path| fs::metadata(path).ok().map(|meta| meta.dev());
    if device_of(&dir) == device_of(&std::env::temp_dir()) {
        eprintln!("skip: /tmp and /dev/shm share a device; EXDEV fallback not exercised");
        let _ = fs::remove_dir(&dir);
        return None;
    }
    Some(dir)
}

mod part1;
mod part2;
