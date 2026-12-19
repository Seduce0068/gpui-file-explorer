// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`dir_stats_tests`) for `crate::ops`.

use super::{dir_stats, io_error, unique_path, unique_path_with_limit, CancelFlag, OpError};
use crate::error::UNKNOWN_ERROR_REASON;
use std::fs;
use std::path::{Path, PathBuf};

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gpui-fe-dirstats-{tag}-{}-{}",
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

fn write(path: &PathBuf, bytes: usize) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, vec![b'x'; bytes]).unwrap();
}

#[test]
fn counts_files_dirs_and_bytes() {
    let dir = scratch("counts");
    write(&dir.join("a.txt"), 5);
    write(&dir.join("sub/b.txt"), 7);
    write(&dir.join("sub/deeper/c.txt"), 11);

    let stats = dir_stats(&dir, &CancelFlag::new());
    assert_eq!(stats.files, 3);
    assert_eq!(stats.dirs, 2);
    assert_eq!(stats.bytes, 23);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn symlinks_are_counted_but_not_followed() {
    let dir = scratch("symlink");
    write(&dir.join("real.txt"), 4);
    write(&dir.join("outside/secret.txt"), 9);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("real.txt"), dir.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), dir.join("link-dir")).unwrap();
    }

    let stats = dir_stats(&dir, &CancelFlag::new());
    // real.txt + outside/secret.txt + 2 symlinks (Unix only);
    // link-dir is not followed.
    #[cfg(unix)]
    assert_eq!(stats.files, 4);
    #[cfg(not(unix))]
    assert_eq!(stats.files, 2);
    assert_eq!(stats.dirs, 1); // outside (direct child), not link-dir
    assert_eq!(stats.bytes, 13);

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn dir_stats_does_not_follow_root_directory_symlink() {
    let dir = scratch("root-symlink");
    let target = dir.join("target");
    write(&target.join("nested/secret.txt"), 42);
    let link = dir.join("root-link");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let stats = dir_stats(&link, &CancelFlag::new());
    assert_eq!(stats, super::DirStats::default());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cancellation_returns_early() {
    let dir = scratch("cancel");
    write(&dir.join("a.txt"), 1);
    let cancel = CancelFlag::new();
    cancel.cancel();
    let stats = dir_stats(&dir, &cancel);
    assert_eq!(stats, super::DirStats::default());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn io_error_maps_common_kinds() {
    let path = Path::new("/tmp/example");
    let not_found = io_error(path, std::io::Error::from(std::io::ErrorKind::NotFound));
    assert!(matches!(
        not_found,
        OpError::NotFound(_) | OpError::NotFoundCause(_, _)
    ));
    assert!(std::error::Error::source(&not_found).is_some());

    let denied = io_error(
        path,
        std::io::Error::from(std::io::ErrorKind::PermissionDenied),
    );
    assert!(matches!(
        denied,
        OpError::PermissionDenied(_) | OpError::PermissionDeniedCause(_, _)
    ));

    let exists = io_error(
        path,
        std::io::Error::from(std::io::ErrorKind::AlreadyExists),
    );
    assert!(matches!(
        exists,
        OpError::AlreadyExists(_) | OpError::AlreadyExistsCause(_, _)
    ));

    let cross = io_error(
        path,
        std::io::Error::from(std::io::ErrorKind::CrossesDevices),
    );
    assert!(matches!(
        cross,
        OpError::Unsupported(_) | OpError::UnsupportedCause(_, _)
    ));

    let is_dir = io_error(path, std::io::Error::from(std::io::ErrorKind::IsADirectory));
    assert!(matches!(
        is_dir,
        OpError::InvalidTarget(_) | OpError::InvalidTargetCause(_, _)
    ));

    let other = io_error(path, std::io::Error::other("boom"));
    assert!(matches!(
        other,
        OpError::Io { .. } | OpError::IoCause { .. }
    ));
    assert_eq!(
        std::error::Error::source(&other).map(ToString::to_string),
        Some("boom".to_string())
    );
    // AV11: Other must read like FsError::from_io's Unknown kind, with the
    // original reason kept in the cause rather than dropped.
    assert!(
        other.to_string().contains(UNKNOWN_ERROR_REASON),
        "Display: {other}"
    );
    assert_eq!(
        other.message_ja(),
        format!("/tmp/example: {UNKNOWN_ERROR_REASON} (boom)")
    );

    // Other ErrorKinds keep the concrete io text as the status message.
    let invalid = io_error(path, std::io::Error::from(std::io::ErrorKind::InvalidInput));
    assert!(invalid.message_ja().starts_with("/tmp/example: "));
    assert!(!invalid.message_ja().contains(UNKNOWN_ERROR_REASON));
}

#[test]
fn op_error_display_is_user_readable() {
    let path = Path::new("/tmp/target.txt");
    let cases: Vec<(OpError, &str)> = vec![
        (OpError::NotFound(path.to_path_buf()), "見つかりません"),
        (
            OpError::PermissionDenied(path.to_path_buf()),
            "アクセスが拒否されました",
        ),
        (OpError::AlreadyExists(path.to_path_buf()), "既に存在します"),
        (
            OpError::InvalidTarget("理由".to_string()),
            "操作できません: 理由",
        ),
        (
            OpError::Unsupported("理由".to_string()),
            "未対応の操作です: 理由",
        ),
        (OpError::Cancelled, "操作はキャンセルされました"),
        (
            OpError::Io {
                path: path.to_path_buf(),
                message: "詳細".to_string(),
            },
            "/tmp/target.txt: 詳細",
        ),
    ];
    for (error, expected) in cases {
        let text = error.to_string();
        assert!(text.contains(expected), "expected {expected:?} in {text:?}");
    }
}

#[test]
fn unique_path_exhaustion_returns_the_occupied_original_path() {
    // Contract of the practically-unreachable fallback: after every
    // numbered candidate is taken, `unique_path` returns the occupied
    // original path so the caller fails with AlreadyExists. An explicit
    // small bound exercises the real fallback without 10,001 files.
    let dir = scratch("unique-exhaustion");
    let name = std::ffi::OsStr::new("taken.txt");
    write(&dir.join("taken.txt"), 1);
    write(&dir.join("taken (1).txt"), 1);
    write(&dir.join("taken (2).txt"), 1);

    let exhausted = unique_path_with_limit(&dir, name, 2);
    assert_eq!(
        exhausted,
        dir.join("taken.txt"),
        "exhaustion must fall back to the original occupied path"
    );
    assert!(exhausted.exists());

    // Respecting the bound: one more slot stays free at limit 3, and the
    // public entry point still uses the full 10,000-candidate ladder.
    let available = unique_path_with_limit(&dir, name, 3);
    assert_eq!(available, dir.join("taken (3).txt"));
    assert!(!available.exists());
    assert_eq!(
        unique_path(&dir, name),
        dir.join("taken (3).txt"),
        "the public helper must use the production bound"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn unique_path_preserves_non_utf8_names() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let dir = scratch("non-utf8-unique");
    let name = std::ffi::OsString::from_vec(vec![b'x', 0xff, b'.', b't', b'x', b't']);
    fs::write(dir.join(&name), b"first").unwrap();

    let unique = unique_path(&dir, &name);
    let bytes = unique.file_name().unwrap().as_bytes();
    assert_eq!(
        bytes, b"x\xff (1).txt",
        "raw bytes must survive conflict rename"
    );
    assert!(!unique.exists());
    fs::write(&unique, b"second").unwrap();
    let second = unique_path(&dir, &name);
    assert_eq!(second.file_name().unwrap().as_bytes(), b"x\xff (2).txt");

    let _ = fs::remove_dir_all(&dir);
}
