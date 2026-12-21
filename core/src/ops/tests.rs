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

#[test]
fn partial_names_are_unique_within_one_process() {
    // Two concurrent copies share PID and start with files == 0. Even with
    // an identical (coarse) timestamp, the process-wide nonce must make the
    // temp names differ so neither operation deletes the other's partial.
    let nanos = 1_700_000_000_000_000_000u128;
    let pid = std::process::id();
    let first_nonce = next_partial_nonce();
    let second_nonce = next_partial_nonce();
    assert_ne!(first_nonce, second_nonce, "nonce must be monotonic");

    let first = partial_temp_name(nanos, pid, 0, first_nonce);
    let second = partial_temp_name(nanos, pid, 0, second_nonce);
    assert_ne!(
        first, second,
        "identical clock/PID must still yield unique names"
    );
    assert!(first.starts_with(".partial-"));
    assert!(second.starts_with(".partial-"));
    // NAME_MAX-safe: destination name is deliberately not embedded.
    assert!(first.len() < 255 && second.len() < 255);
}

#[test]
fn partial_reservation_retries_collisions_then_succeeds() {
    let dir = scratch("partial-retry");
    let dest = dir.join("dest.txt");
    // 31 collisions stay below the 32-attempt cap; the next name is free.
    let collisions: Vec<String> = (0..31).map(|i| format!("planted-{i}")).collect();
    for name in &collisions {
        write(&dir.join(name), format!("foreign-{name}").as_bytes());
    }
    let mut generator = collisions
        .iter()
        .cloned()
        .chain(std::iter::once("fresh".to_string()));
    let (partial, _file) =
        reserve_partial(&dir, &dest, || generator.next().expect("name sequence"))
            .expect("collisions below the cap must be retried");
    assert_eq!(partial, dir.join("fresh"));
    for name in &collisions {
        assert_eq!(
            fs::read(dir.join(name)).unwrap(),
            format!("foreign-{name}").as_bytes(),
            "a retry must not delete a foreign partial: {name}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn partial_reservation_exhaustion_errors_without_deleting_collisions() {
    let dir = scratch("partial-exhaust");
    let dest = dir.join("dest.txt");
    let collisions: Vec<String> = (0..32).map(|i| format!("planted-{i}")).collect();
    for name in &collisions {
        write(&dir.join(name), format!("foreign-{name}").as_bytes());
    }
    let mut generator = collisions.iter().cloned();
    let err = reserve_partial(&dir, &dest, || generator.next().expect("name sequence"))
        .expect_err("32 collisions must exhaust the retry budget");
    match &err {
        OpError::Io { path, message } => {
            assert_eq!(path, &dest, "the error must reference the destination");
            assert!(
                message.contains("一時ファイル名を確保できませんでした"),
                "unexpected message: {message}"
            );
        }
        other => panic!("unexpected error variant: {other:?}"),
    }
    for name in &collisions {
        assert_eq!(
            fs::read(dir.join(name)).unwrap(),
            format!("foreign-{name}").as_bytes(),
            "exhaustion must not delete a foreign partial: {name}"
        );
    }
    assert!(!dest.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn partial_reservation_does_not_delete_a_partial_created_during_retry() {
    let dir = scratch("partial-concurrent");
    let dest = dir.join("dest.txt");
    let occupied = dir.join("occupied");
    let foreign = dir.join("foreign-partial");
    write(&occupied, b"foreign-occupied");
    let mut call = 0;
    let (partial, _file) = reserve_partial(&dir, &dest, || {
        call += 1;
        match call {
            1 => "occupied".to_string(),
            2 => {
                // Another operation reserves its own partial between our
                // attempts; that in-progress file must survive.
                write(&foreign, b"in-progress");
                "foreign-partial".to_string()
            }
            _ => "fresh-partial".to_string(),
        }
    })
    .expect("a fresh name after two collisions must succeed");
    assert_eq!(partial, dir.join("fresh-partial"));
    assert_eq!(fs::read(&foreign).unwrap(), b"in-progress");
    assert_eq!(fs::read(&occupied).unwrap(), b"foreign-occupied");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_copies_keep_their_own_partials() {
    // Distinct destination names avoid a destination-level race, isolating
    // the temp-name race: both operations have the same PID and files == 0.
    let dir = scratch("concurrent-partials");
    let a_src = dir.join("a-src/a.txt");
    let b_src = dir.join("b-src/b.txt");
    write(&a_src, b"aaa");
    write(&b_src, b"bbb");
    // One shared destination directory: both partials are created as
    // siblings there, so a name collision would make one operation delete
    // the other's in-progress file. The destination file names differ, so
    // there is no destination-level race to confuse the result.
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let a_dest = dest_dir.clone();
    let b_dest = dest_dir.clone();
    let a = std::thread::spawn(move || {
        copy_entry(
            &a_src,
            &a_dest,
            ConflictPolicy::Fail,
            &CancelFlag::new(),
            |_| {},
        )
    });
    let b = std::thread::spawn(move || {
        copy_entry(
            &b_src,
            &b_dest,
            ConflictPolicy::Fail,
            &CancelFlag::new(),
            |_| {},
        )
    });
    assert_eq!(a.join().unwrap().unwrap().files, 1);
    assert_eq!(b.join().unwrap().unwrap().files, 1);
    assert_eq!(fs::read(dest_dir.join("a.txt")).unwrap(), b"aaa");
    assert_eq!(fs::read(dest_dir.join("b.txt")).unwrap(), b"bbb");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn validate_file_name_rejects_paths_and_dots() {
    assert!(validate_file_name("ok.txt").is_ok());
    assert!(validate_file_name("").is_err());
    assert!(validate_file_name(".").is_err());
    assert!(validate_file_name("..").is_err());
    assert!(validate_file_name("a/b").is_err());
    #[cfg(windows)]
    {
        assert!(validate_file_name("a\\b").is_err());
    }
    assert!(validate_file_name("a\0b").is_err());
}

#[cfg(unix)]
#[test]
fn validate_file_name_accepts_backslash_on_unix() {
    assert!(validate_file_name("a\\b").is_ok());
}

#[cfg(windows)]
#[test]
fn validate_file_name_rejects_windows_reserved_names() {
    // Windows treats the stem before the first dot as a device name, so a
    // legal-looking extension must not smuggle a reserved name through.
    for name in [
        "CON", "CON.txt", "PRN", "AUX", "NUL", "COM1", "COM9", "LPT1", "LPT9",
        "com1.log", // comparison is case-insensitive
    ] {
        assert!(
            validate_file_name(name).is_err(),
            "reserved Windows name must be rejected: {name}"
        );
    }
    // Names that merely start with a reserved word are ordinary file names.
    for name in ["CONSOLE.txt", "NULLED.txt", "COM10.txt", "LPT0.txt"] {
        assert!(
            validate_file_name(name).is_ok(),
            "non-reserved name must be accepted: {name}"
        );
    }
}

#[cfg(windows)]
#[test]
fn validate_file_name_rejects_windows_forbidden_chars() {
    for name in ["a<b", "a>b", "a:b", "a\"b", "a|b", "a?b", "a*b"] {
        assert!(
            validate_file_name(name).is_err(),
            "forbidden Windows character must be rejected: {name}"
        );
    }
}

#[test]
fn with_cleanup_failure_not_found_keeps_original_error() {
    let dest = Path::new("/tmp/dest.txt");
    let err = with_cleanup_failure(
        OpError::Cancelled,
        dest,
        Err(OpError::NotFound(dest.to_path_buf())),
    );
    assert!(
        matches!(err, OpError::Cancelled),
        "a missing destination needs no cleanup: {err:?}"
    );

    // The cause-carrying counterpart takes the same branch.
    let err = with_cleanup_failure(
        OpError::Cancelled,
        dest,
        Err(OpError::NotFoundCause(
            dest.to_path_buf(),
            BoxedCause::text("missing"),
        )),
    );
    assert!(
        matches!(err, OpError::Cancelled),
        "NotFoundCause must be treated like NotFound: {err:?}"
    );
}

#[test]
fn with_cleanup_failure_other_error_composes_message_and_keeps_source() {
    let dest = Path::new("/tmp/dest.txt");
    let err = with_cleanup_failure(
        OpError::Cancelled,
        dest,
        Err(OpError::PermissionDenied(dest.to_path_buf())),
    );
    let text = err.to_string();
    assert!(
        text.contains("操作はキャンセルされました")
            && text.contains("クリーンアップ失敗")
            && text.contains("アクセスが拒否されました"),
        "composed text must report both failures: {text}"
    );
    assert_eq!(
        std::error::Error::source(&err).map(ToString::to_string),
        Some("操作はキャンセルされました".to_string()),
        "the primary error must stay reachable through source()"
    );

    // An `Io`/`IoCause` primary adopts its ORIGINAL path, not the cleanup
    // destination: the error must point at the failing source operation.
    let original = Path::new("/tmp/original.txt");
    for primary in [
        OpError::Io {
            path: original.to_path_buf(),
            message: "読み取り失敗".to_string(),
        },
        OpError::IoCause {
            path: original.to_path_buf(),
            message: "読み取り失敗".to_string(),
            cause: BoxedCause::text("io failure"),
        },
    ] {
        let err = with_cleanup_failure(
            primary,
            dest,
            Err(OpError::PermissionDenied(dest.to_path_buf())),
        );
        // `Io` gets promoted to the cause-carrying `IoCause` by
        // `with_cleanup_failure`, so accept both shapes.
        let path = match &err {
            OpError::Io { path, .. } | OpError::IoCause { path, .. } => path,
            other => panic!("composed error must be Io/IoCause: {other:?}"),
        };
        assert_eq!(
            path,
            &original.to_path_buf(),
            "the primary Io path must win over the cleanup dest"
        );
    }
}

#[test]
fn copy_file_into_directory() {
    let dir = scratch("copy-file");
    let src = dir.join("a.txt");
    write(&src, b"hello");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let stats = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(stats.files, 1);
    assert_eq!(stats.bytes, 5);
    assert_eq!(fs::read(dest_dir.join("a.txt")).unwrap(), b"hello");
    assert!(src.exists(), "copy must keep the source");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_refuses_to_overwrite_by_default() {
    let dir = scratch("copy-conflict");
    let src = dir.join("a.txt");
    write(&src, b"new");
    let dest_dir = dir.join("dest");
    write(&dest_dir.join("a.txt"), b"old");

    let err = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, OpError::AlreadyExists(_)));
    assert_eq!(fs::read(dest_dir.join("a.txt")).unwrap(), b"old");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn copy_fail_keeps_preexisting_dangling_symlink() {
    let dir = scratch("copy-dangling-fail");
    let src = dir.join("a.txt");
    write(&src, b"new");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();
    let missing = Path::new("missing");
    std::os::unix::fs::symlink(missing, dest_dir.join("a.txt")).unwrap();

    // A dangling symlink reports `exists() == false` but is still an
    // existing destination entry that must never be overwritten.
    assert!(!dest_dir.join("a.txt").exists());
    assert!(dest_dir.join("a.txt").is_symlink());

    let err = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, OpError::AlreadyExists(_)));
    assert_eq!(fs::read(&src).unwrap(), b"new", "source must be unchanged");

    // The user's pre-existing symlink must survive the error cleanup,
    // still pointing at the same (missing) target.
    let link = dest_dir.join("a.txt");
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink(),
        "cleanup must not delete a pre-existing dangling symlink"
    );
    assert_eq!(fs::read_link(&link).unwrap(), missing);

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn copy_reports_cleanup_failure_alongside_copy_error() {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let dir = scratch("copy-cleanup-failure");
    let src = dir.join("tree");
    fs::create_dir(&src).unwrap();
    write(&src.join("a.bin"), b"a");
    write(&src.join("b.bin"), &[b'b'; COPY_CHUNK_SIZE + 1]);
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();
    let dest_tree = dest_dir.join("tree");

    // Make the freshly created destination read-only while the second
    // file is being copied. Its final reservation then fails with
    // PermissionDenied, and the cleanup that follows cannot remove the
    // first file (nor the directory) because the parent is read-only.
    let progress_calls = AtomicUsize::new(0);
    let err = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {
            if progress_calls.fetch_add(1, Ordering::SeqCst) == 1 {
                fs::set_permissions(&dest_tree, fs::Permissions::from_mode(0o555)).unwrap();
            }
        },
    )
    .unwrap_err();

    // Restore permissions before removing the temporary tree.
    let _ = fs::set_permissions(&dest_tree, fs::Permissions::from_mode(0o755));
    let _ = fs::set_permissions(&dest_dir, fs::Permissions::from_mode(0o755));

    let text = err.to_string();
    assert!(
        text.contains("クリーンアップ失敗"),
        "cleanup failure must be reported: {text}"
    );
    assert!(
        text.contains("アクセスが拒否されました"),
        "the original copy failure must be reported too: {text}"
    );
    assert!(
        std::error::Error::source(&err).is_some(),
        "the original failure must remain in the source chain"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn copy_rename_keeps_preexisting_dangling_symlink() {
    let dir = scratch("copy-dangling-rename");
    let src = dir.join("a.txt");
    write(&src, b"new");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();
    let missing = Path::new("missing");
    std::os::unix::fs::symlink(missing, dest_dir.join("a.txt")).unwrap();

    copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Rename,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap();

    // A fresh unique name is chosen instead of clobbering the symlink.
    let link = dest_dir.join("a.txt");
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink(),
        "the pre-existing dangling symlink must survive a rename copy"
    );
    assert_eq!(fs::read_link(&link).unwrap(), missing);
    assert_eq!(fs::read(dest_dir.join("a (1).txt")).unwrap(), b"new");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_skip_and_rename_policies() {
    let dir = scratch("copy-policies");
    let src = dir.join("a.txt");
    write(&src, b"new");
    let dest_dir = dir.join("dest");
    write(&dest_dir.join("a.txt"), b"old");

    let skipped = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Skip,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(skipped.skipped.len(), 1);
    assert_eq!(fs::read(dest_dir.join("a.txt")).unwrap(), b"old");

    copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Rename,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(fs::read(dest_dir.join("a (1).txt")).unwrap(), b"new");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_directory_recursively_and_keep_symlink() {
    let dir = scratch("copy-dir");
    let src = dir.join("tree");
    write(&src.join("sub/nested.txt"), b"nested");
    write(&src.join("top.txt"), b"top");
    #[cfg(unix)]
    std::os::unix::fs::symlink("top.txt", src.join("link.txt")).unwrap();
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let stats = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap();
    #[cfg(unix)]
    assert_eq!(stats.files, 3); // top, nested, symlink
    #[cfg(not(unix))]
    assert_eq!(stats.files, 2); // symlink creation is Unix-only in this test
    assert_eq!(stats.dirs, 2);
    assert_eq!(fs::read(dest_dir.join("tree/top.txt")).unwrap(), b"top");
    assert_eq!(
        fs::read(dest_dir.join("tree/sub/nested.txt")).unwrap(),
        b"nested"
    );
    #[cfg(unix)]
    {
        let link = dest_dir.join("tree/link.txt");
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("top.txt"));
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_reports_monotonic_byte_progress() {
    let dir = scratch("progress");
    let src = dir.join("big.bin");
    let size = (COPY_CHUNK_SIZE * 3 + 7) as u64;
    write(&src, &vec![1u8; size as usize]);
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let mut samples: Vec<u64> = Vec::new();
    let stats = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |bytes| samples.push(bytes),
    )
    .unwrap();

    assert!(!samples.is_empty(), "progress must be reported per chunk");
    assert!(
        samples.windows(2).all(|pair| pair[0] <= pair[1]),
        "progress must be monotonic: {samples:?}"
    );
    assert_eq!(samples.last().copied(), Some(stats.bytes));
    assert_eq!(stats.bytes, size);
    assert_eq!(
        fs::read(dest_dir.join("big.bin")).unwrap().len() as u64,
        size
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn total_bytes_counts_files_and_directories() {
    let dir = scratch("total");
    write(&dir.join("a.bin"), &[0u8; 10]);
    write(&dir.join("sub/b.bin"), &[0u8; 20]);
    let cancel = CancelFlag::new();
    assert_eq!(total_bytes(&[dir.join("a.bin")], &cancel), 10);
    assert_eq!(total_bytes(std::slice::from_ref(&dir), &cancel), 30);
    assert_eq!(total_bytes(&[dir.join("missing")], &cancel), 0);

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("a.bin"), dir.join("link.bin")).unwrap();
        // The symlink itself must not be followed/counted.
        assert_eq!(total_bytes(&[dir.join("link.bin")], &cancel), 0);
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn total_bytes_honours_cancel() {
    let dir = scratch("total-cancel");
    write(&dir.join("a.bin"), &[0u8; 10]);
    write(&dir.join("sub/b.bin"), &[0u8; 20]);

    // BB16: a cancelled estimate must never walk the whole tree. The
    // per-entry checks make an already-cancelled flag return a partial
    // (here empty) sum immediately, just like `dir_stats`.
    let cancelled = CancelFlag::new();
    cancelled.cancel();
    assert_eq!(total_bytes(std::slice::from_ref(&dir), &cancelled), 0);
    assert_eq!(total_bytes(&[dir.join("a.bin")], &cancelled), 0);

    let live = CancelFlag::new();
    assert_eq!(total_bytes(std::slice::from_ref(&dir), &live), 30);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_into_itself_is_rejected() {
    let dir = scratch("copy-self");
    let src = dir.join("tree");
    fs::create_dir_all(src.join("sub")).unwrap();
    write(&src.join("sub/a.txt"), b"a");

    let err = copy_entry(
        &src,
        &src.join("sub"),
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap_err();
    assert!(matches!(err, OpError::InvalidTarget(_)));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cancellation_leaves_no_partial_file() {
    let dir = scratch("cancel");
    let src = dir.join("big.bin");
    write(&src, &vec![7u8; COPY_CHUNK_SIZE * 4]);
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let cancel = CancelFlag::new();
    cancel.cancel();
    let err = copy_entry(&src, &dest_dir, ConflictPolicy::Fail, &cancel, |_| {}).unwrap_err();
    assert!(matches!(err, OpError::Cancelled));
    assert!(!dest_dir.join("big.bin").exists());
    let leftovers: Vec<_> = fs::read_dir(&dest_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".partial-"))
        .collect();
    assert!(leftovers.is_empty(), "partial files must be cleaned up");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cancellation_before_directory_copy_leaves_no_destination() {
    let dir = scratch("cancel-dir-before");
    let src = dir.join("tree");
    write(&src.join("a.txt"), b"a");
    write(&src.join("b.txt"), b"b");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    // Already cancelled: `copy_recursive` rejects the tree at its first
    // check, before it can create the destination directory.
    let cancel = CancelFlag::new();
    cancel.cancel();
    let err = copy_entry(&src, &dest_dir, ConflictPolicy::Fail, &cancel, |_| {}).unwrap_err();
    assert!(matches!(err, OpError::Cancelled));
    assert!(fs::symlink_metadata(dest_dir.join("tree")).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cancellation_mid_directory_copy_removes_destination() {
    let dir = scratch("cancel-dir-mid");
    let src = dir.join("tree");
    write(&src.join("a.txt"), b"a");
    write(&src.join("b.txt"), b"b");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    // Cancel from the progress callback after the first file was copied,
    // so `copy_recursive` has already created the destination tree when
    // it observes the cancellation and returns `Err`.
    let cancel = CancelFlag::new();
    let err = copy_entry(&src, &dest_dir, ConflictPolicy::Fail, &cancel, |_| {
        cancel.cancel()
    })
    .unwrap_err();
    assert!(matches!(err, OpError::Cancelled));
    assert!(
        fs::symlink_metadata(dest_dir.join("tree")).is_err(),
        "a cancelled directory copy must not leave a half-written destination behind"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn move_within_same_filesystem() {
    let dir = scratch("move");
    let src = dir.join("a.txt");
    write(&src, b"move me");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let stats = move_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(stats.created.len(), 1);
    assert!(!src.exists());
    assert_eq!(fs::read(dest_dir.join("a.txt")).unwrap(), b"move me");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn move_via_rename_reports_moved_bytes() {
    // BB06: the same-filesystem rename fast path must not report 0 bytes.
    let dir = scratch("move-rename-progress");
    let src = dir.join("a.txt");
    write(&src, b"move me");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let mut samples = Vec::new();
    let stats = move_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |bytes| samples.push(bytes),
    )
    .unwrap();
    assert_eq!(stats.bytes, 7);
    assert_eq!(samples.last().copied(), Some(7));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn move_directory_into_another_directory() {
    let dir = scratch("move-dir");
    let src = dir.join("folder");
    fs::create_dir(&src).unwrap();
    write(&src.join("child.txt"), b"content");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let stats = move_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(stats.created.len(), 1);
    assert!(!src.exists());
    assert_eq!(
        fs::read(dest_dir.join("folder/child.txt")).unwrap(),
        b"content"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn move_into_same_directory_is_a_noop() {
    let dir = scratch("move-noop");
    let src = dir.join("a.txt");
    write(&src, b"x");
    let stats = move_entry(&src, &dir, ConflictPolicy::Fail, &CancelFlag::new(), |_| {}).unwrap();
    assert_eq!(stats.files, 0);
    assert!(src.exists());

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn case_only_rename_recognises_dangling_symlink_by_inode() {
    use std::os::unix::fs::{symlink, MetadataExt};

    let dir = scratch("case-only-dangling");
    let target_path = dir.join("missing-target");
    let src = dir.join("Link");
    symlink(&target_path, &src).unwrap();

    // A second dirent with a DIFFERENT name sharing the SAME inode. On a
    // case-insensitive FS `Link`/`link` would already be one dirent; on
    // Linux the hard link is what lets the case-only branch be reached.
    // `src != target` also bypasses the early `target == src` return, so
    // only the inode comparison (canonicalize fails for dangling links)
    // can make this rename succeed.
    let target = dir.join("link");
    fs::hard_link(&src, &target).unwrap();
    let src_meta = fs::symlink_metadata(&src).unwrap();
    let target_meta = fs::symlink_metadata(&target).unwrap();
    assert_eq!(
        (src_meta.dev(), src_meta.ino()),
        (target_meta.dev(), target_meta.ino()),
        "fixture must share one inode across two distinct names"
    );
    assert!(target.is_symlink() && !target.exists());

    let renamed = rename_entry(&src, "link").unwrap();
    assert_eq!(renamed, target);
    assert!(
        target.is_symlink(),
        "the dangling symlink must survive the rename"
    );
    assert_eq!(
        fs::read_link(&target).unwrap(),
        target_path,
        "the symlink target must be preserved"
    );
    assert!(
        !src.is_symlink() && !src.exists(),
        "the source dirent must have moved to the new name"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn rename_entry_refuses_overwrite_of_distinct_hard_link() {
    use std::os::unix::fs::MetadataExt;

    let dir = scratch("rename-hardlink");
    let src = dir.join("alpha.txt");
    let other = dir.join("beta.txt");
    write(&src, b"shared");
    fs::hard_link(&src, &other).unwrap();

    let src_meta = fs::symlink_metadata(&src).unwrap();
    let other_meta = fs::symlink_metadata(&other).unwrap();
    assert_eq!(
        (src_meta.dev(), src_meta.ino()),
        (other_meta.dev(), other_meta.ino()),
        "fixture must share one inode across two different names"
    );

    let err = rename_entry(&src, "beta.txt").unwrap_err();
    assert!(
        matches!(err, OpError::AlreadyExists(ref p) if p == &other),
        "distinct hard link must not be treated as a case-only rename: {err:?}"
    );
    assert_eq!(fs::read(&src).unwrap(), b"shared");
    assert_eq!(fs::read(&other).unwrap(), b"shared");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rename_entry_refuses_overwrite() {
    let dir = scratch("rename");
    let src = dir.join("a.txt");
    write(&src, b"a");
    write(&dir.join("b.txt"), b"b");

    let err = rename_entry(&src, "b.txt").unwrap_err();
    assert!(matches!(err, OpError::AlreadyExists(_)));
    assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"b");

    let renamed = rename_entry(&src, "c.txt").unwrap();
    assert_eq!(renamed, dir.join("c.txt"));
    assert_eq!(fs::read(renamed).unwrap(), b"a");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn rename_entry_os_preserves_non_utf8_names() {
    use std::ffi::OsString;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let dir = scratch("rename-non-utf8");
    let src_name = OsString::from_vec(b"old-\xff.txt".to_vec());
    let dst_name = OsString::from_vec(b"new-\xfe.txt".to_vec());
    let src = dir.join(&src_name);
    write(&src, b"data");

    let renamed = rename_entry_os(&src, &dst_name).unwrap();
    assert_eq!(renamed, dir.join(&dst_name));
    assert_eq!(renamed.file_name().unwrap().as_bytes(), dst_name.as_bytes());
    assert_eq!(fs::read(&renamed).unwrap(), b"data");
    assert!(!src.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reservation_cleanup_only_removes_what_it_owns() {
    let dir = scratch("reservation-owned");
    let path = dir.join("dest");
    let mut reservation = Reservation::create(&path, false).unwrap();
    assert!(path.is_file(), "regular-file reservation expected");

    // Simulate Windows: the reservation is released before the rename, so
    // it is no longer ours to clean up.
    reservation.release_for_rename();
    assert!(!path.exists());

    // A concurrent creator claims the now-free path. Failure cleanup must
    // not delete that entry.
    write(&path, b"concurrent");
    reservation.cleanup();
    assert_eq!(
        fs::read(&path).unwrap(),
        b"concurrent",
        "cleanup must not remove a concurrent creator's file"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn reservation_for_directory_is_an_empty_directory() {
    let dir = scratch("reservation-dir");
    let path = dir.join("dest");
    let mut reservation = Reservation::create(&path, true).unwrap();
    assert!(reservation.is_dir);
    assert!(
        path.is_dir(),
        "directory sources need a directory reservation"
    );
    assert_eq!(fs::read_dir(&path).unwrap().count(), 0);

    reservation.cleanup();
    assert!(!path.exists(), "cleanup removes the reservation directory");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rename_entry_renames_directory_to_fresh_name() {
    let dir = scratch("rename-dir");
    let src = dir.join("old");
    fs::create_dir(&src).unwrap();
    write(&src.join("child.txt"), b"child");

    let renamed = rename_entry(&src, "new").unwrap();
    assert_eq!(renamed, dir.join("new"));
    assert!(renamed.is_dir());
    assert_eq!(fs::read(renamed.join("child.txt")).unwrap(), b"child");
    assert!(!src.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn rename_entry_renames_symlink_to_directory() {
    let dir = scratch("rename-link-dir");
    let folder = dir.join("folder");
    fs::create_dir(&folder).unwrap();
    let src = dir.join("link");
    std::os::unix::fs::symlink("folder", &src).unwrap();

    // `src.is_dir()` would follow the symlink and wrongly pick a directory
    // reservation; `symlink_metadata` keeps it a regular-file reservation.
    let renamed = rename_entry(&src, "link2").unwrap();
    assert_eq!(fs::read_link(&renamed).unwrap(), Path::new("folder"));
    assert!(folder.is_dir());
    assert!(!src.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn rename_entry_allows_broken_symlink_and_preserves_target() {
    let dir = scratch("rename-broken-link");
    let src = dir.join("link.txt");
    let old_target = Path::new("nonexistent-target.txt");
    std::os::unix::fs::symlink(old_target, &src).unwrap();

    // A broken symlink does not satisfy `Path::exists()` but must still be
    // treated as an existing entry, matching `copy_entry`/`move_entry`.
    assert!(!src.exists());
    assert!(src.is_symlink());

    let renamed = rename_entry(&src, "renamed-link.txt").unwrap();
    assert_eq!(renamed, dir.join("renamed-link.txt"));
    assert!(
        fs::symlink_metadata(&src).is_err(),
        "old link path must be gone"
    );

    let metadata = fs::symlink_metadata(&renamed).unwrap();
    assert!(metadata.file_type().is_symlink());
    assert_eq!(fs::read_link(&renamed).unwrap(), old_target);

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn rename_entry_refuses_to_overwrite_broken_symlink_destination() {
    let dir = scratch("rename-broken-link-dest");
    let src = dir.join("a.txt");
    write(&src, b"a");
    let dangling_target = Path::new("nonexistent-target.txt");
    std::os::unix::fs::symlink(dangling_target, dir.join("b.txt")).unwrap();

    // A dangling symlink is an existing entry even though `exists()` is
    // false; renaming onto it must fail instead of silently replacing it.
    assert!(!dir.join("b.txt").exists());
    assert!(dir.join("b.txt").is_symlink());

    let err = rename_entry(&src, "b.txt").unwrap_err();
    assert!(matches!(err, OpError::AlreadyExists(_)));
    assert_eq!(fs::read_link(dir.join("b.txt")).unwrap(), dangling_target);
    assert_eq!(fs::read(&src).unwrap(), b"a", "source must be unchanged");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn rename_entry_rolls_back_temp_when_second_rename_fails() {
    let dir = scratch("rename-rollback");
    // `src` is a symlink to a nonempty directory and the target is that
    // directory, so both paths canonicalize identically and rename_entry
    // takes the case-only branch. The first rename moves the symlink to
    // `.rename-*`; the second rename (temp symlink -> nonempty directory)
    // then fails, exercising the rollback path.
    let folder = dir.join("folder");
    fs::create_dir(&folder).unwrap();
    write(&folder.join("child.txt"), b"child");
    let src = dir.join("link");
    std::os::unix::fs::symlink("folder", &src).unwrap();

    assert!(rename_entry(&src, "folder").is_err());
    assert!(
        fs::symlink_metadata(&src).is_ok(),
        "original src must be restored after the failed second rename"
    );
    assert_eq!(fs::read_link(&src).unwrap(), Path::new("folder"));
    assert_eq!(fs::read(folder.join("child.txt")).unwrap(), b"child");

    let leftovers: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".rename-"))
        })
        .collect();
    assert!(
        leftovers.is_empty(),
        "no .rename-* temp file may be left behind: {leftovers:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn verify_transfer_accepts_matching_tree() {
    let dir = scratch("verify-ok");
    let src = dir.join("tree");
    write(&src.join("sub/nested.txt"), b"nested");
    write(&src.join("top.txt"), b"top");
    #[cfg(unix)]
    std::os::unix::fs::symlink("top.txt", src.join("link.txt")).unwrap();

    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();
    let stats = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap();
    #[cfg(unix)]
    assert_eq!(stats.files, 3);
    #[cfg(not(unix))]
    assert_eq!(stats.files, 2);

    let verified = verify_transfer(&src, &dest_dir.join("tree"), &CancelFlag::new()).unwrap();
    #[cfg(unix)]
    assert_eq!(verified.files, 3);
    #[cfg(not(unix))]
    assert_eq!(verified.files, 2);
    assert_eq!(verified.dirs, 2);
    assert_eq!(verified.bytes, 9); // "nested" (6) + "top" (3); symlinks count 0
    assert!(verify_transfer(&src, &dest_dir.join("other"), &CancelFlag::new()).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn verify_transfer_detects_missing_destination() {
    let dir = scratch("verify-missing");
    let src = dir.join("a.txt");
    write(&src, b"data");

    let err = verify_transfer(&src, &dir.join("gone.txt"), &CancelFlag::new()).unwrap_err();
    assert!(
        matches!(err, OpError::InvalidTarget(ref message) if message.contains("存在しません")),
        "unexpected error: {err:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn verify_transfer_detects_size_mismatch() {
    let dir = scratch("verify-size");
    let src = dir.join("a.bin");
    let dest = dir.join("b.bin");
    write(&src, b"12345");
    write(&dest, b"123");

    let err = verify_transfer(&src, &dest, &CancelFlag::new()).unwrap_err();
    assert!(
        matches!(err, OpError::InvalidTarget(ref message) if message.contains("サイズ")),
        "unexpected error: {err:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn verify_transfer_detects_child_mismatch() {
    let dir = scratch("verify-children");
    let src = dir.join("src");
    let dest = dir.join("dest");
    write(&src.join("a.txt"), b"a");
    write(&dest.join("b.txt"), b"a");

    let err = verify_transfer(&src, &dest, &CancelFlag::new()).unwrap_err();
    assert!(
        matches!(err, OpError::InvalidTarget(ref message) if message.contains("子要素")),
        "unexpected error: {err:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn verify_transfer_detects_symlink_target_mismatch() {
    // Both sides are symlinks, so verification must compare read_link()
    // targets instead of following either link.
    let dir = scratch("verify-link-target");
    let src = dir.join("src");
    let dest = dir.join("dest");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dest).unwrap();
    std::os::unix::fs::symlink("target-a", src.join("link")).unwrap();
    std::os::unix::fs::symlink("target-b", dest.join("link")).unwrap();

    let err = verify_transfer(&src, &dest, &CancelFlag::new()).unwrap_err();
    assert!(
        matches!(err, OpError::InvalidTarget(ref message) if message.contains("リンク先")),
        "unexpected error: {err:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn verify_transfer_detects_kind_mismatch() {
    let dir = scratch("verify-kind");
    let src_dir = dir.join("src-dir");
    let dest_file = dir.join("dest-file");
    fs::create_dir(&src_dir).unwrap();
    write(&dest_file, b"x");
    let err = verify_transfer(&src_dir, &dest_file, &CancelFlag::new()).unwrap_err();
    assert!(
        matches!(err, OpError::InvalidTarget(ref message) if message.contains("種類")),
        "unexpected error: {err:?}"
    );

    #[cfg(unix)]
    {
        // A symlink on one side and a regular file on the other is also a
        // type mismatch; symlink_metadata must not follow the link.
        let src_link = dir.join("src-link");
        let dest_plain = dir.join("dest-plain");
        std::os::unix::fs::symlink("nowhere", &src_link).unwrap();
        write(&dest_plain, b"x");
        let err = verify_transfer(&src_link, &dest_plain, &CancelFlag::new()).unwrap_err();
        assert!(
            matches!(err, OpError::InvalidTarget(ref message) if message.contains("種類")),
            "unexpected error: {err:?}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn verify_transfer_honours_a_cancelled_flag_before_touching_paths() {
    // Cancellation is checked before symlink_metadata, so even paths that
    // do not exist must report Cancelled rather than an I/O error.
    let dir = scratch("verify-cancel");
    let cancel = CancelFlag::new();
    cancel.cancel();
    for pair in [
        (dir.join("a.txt"), dir.join("b.txt")),
        (dir.join("missing-src"), dir.join("missing-dest")),
    ] {
        let err = verify_transfer(&pair.0, &pair.1, &cancel).unwrap_err();
        assert!(
            matches!(err, OpError::Cancelled),
            "unexpected error: {err:?}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn batch_rename_renames_all_entries() {
    let dir = scratch("batch-rename");
    write(&dir.join("a.txt"), b"a");
    write(&dir.join("b.txt"), b"b");

    let done = batch_rename(&[
        (dir.join("a.txt"), "one.txt".to_string()),
        (dir.join("b.txt"), "two.txt".to_string()),
    ])
    .unwrap();
    assert_eq!(done, 2);
    assert!(!dir.join("a.txt").exists());
    assert!(!dir.join("b.txt").exists());
    assert_eq!(fs::read(dir.join("one.txt")).unwrap(), b"a");
    assert_eq!(fs::read(dir.join("two.txt")).unwrap(), b"b");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn batch_rename_stops_at_first_error_and_keeps_earlier_renames() {
    let dir = scratch("batch-rename-partial");
    write(&dir.join("a.txt"), b"a");
    write(&dir.join("b.txt"), b"b");
    write(&dir.join("taken.txt"), b"taken");

    let err = batch_rename(&[
        (dir.join("a.txt"), "one.txt".to_string()),
        (dir.join("b.txt"), "taken.txt".to_string()),
    ])
    .unwrap_err();
    assert!(matches!(err, OpError::AlreadyExists(_)));
    assert_eq!(fs::read(dir.join("one.txt")).unwrap(), b"a");
    assert!(dir.join("b.txt").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remove_entry_safe_does_not_follow_symlinks() {
    let dir = scratch("remove-symlink");
    let outside = dir.join("outside");
    write(&outside.join("keep.txt"), b"keep");
    let tree = dir.join("tree");
    fs::create_dir_all(&tree).unwrap();
    write(&tree.join("own.txt"), b"own");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, tree.join("link-outside")).unwrap();

    remove_entry_safe(&tree).unwrap();
    assert!(!tree.exists());
    #[cfg(unix)]
    assert!(
        outside.join("keep.txt").exists(),
        "symlink target must survive"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(target_os = "linux")]
#[test]
fn exdev_maps_to_crosses_devices() {
    // EXDEV is 18 on Linux. The move fallback relies on std mapping it to
    // ErrorKind::CrossesDevices instead of a hard-coded raw errno.
    let err = std::io::Error::from_raw_os_error(18);
    assert_eq!(err.kind(), std::io::ErrorKind::CrossesDevices);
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

#[cfg(target_os = "linux")]
#[test]
fn move_entry_crosses_devices_via_copy_fallback() {
    let Some(dest_dir) = exdev_shm_dest_dir("move-ok") else {
        return;
    };
    let src_dir = scratch("exdev-src-ok");
    let src = src_dir.join("payload.txt");
    write(&src, b"cross-device payload");

    let stats = move_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("cross-device move should succeed via copy-then-delete");

    assert_eq!(stats.files, 1);
    assert!(
        !src.exists(),
        "source must be deleted after a successful cross-device move"
    );
    assert_eq!(
        fs::read(dest_dir.join("payload.txt")).unwrap(),
        b"cross-device payload"
    );

    let _ = fs::remove_dir_all(&src_dir);
    let _ = fs::remove_dir_all(&dest_dir);
}

#[cfg(target_os = "linux")]
#[test]
fn move_entry_crosses_devices_copy_failure_keeps_source() {
    let Some(dest_dir) = exdev_shm_dest_dir("move-fail") else {
        return;
    };
    let src_dir = scratch("exdev-src-fail");
    let src = src_dir.join("payload.txt");
    write(&src, b"do not lose me");

    // Cancel before the fallback copy starts so `copy_recursive` fails.
    // The source is only deleted after a complete copy and verification,
    // so it must survive this failure.
    let cancel = CancelFlag::new();
    cancel.cancel();
    let err = move_entry(&src, &dest_dir, ConflictPolicy::Fail, &cancel, |_| {}).unwrap_err();
    assert!(matches!(err, OpError::Cancelled));
    assert_eq!(fs::read(&src).unwrap(), b"do not lose me");
    assert!(
        fs::read_dir(&dest_dir).unwrap().next().is_none(),
        "a failed fallback copy must not leave a destination behind"
    );

    let _ = fs::remove_dir_all(&src_dir);
    let _ = fs::remove_dir_all(&dest_dir);
}

#[cfg(target_os = "linux")]
#[test]
fn move_entry_crosses_devices_source_removal_failure_rolls_back_dest() {
    use std::os::unix::fs::PermissionsExt;

    let Some(dest_dir) = exdev_shm_dest_dir("move-rollback") else {
        return;
    };
    let src_dir = scratch("exdev-src-rollback");
    let src = src_dir.join("payload.txt");
    write(&src, b"keep the source only");

    // Removing a file needs write permission on its parent directory.
    // A read-only source directory forces exactly the post-copy
    // `remove_entry_safe(src)` failure this regression targets.
    struct RestoreMode(PathBuf, u32);
    impl Drop for RestoreMode {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(self.1));
        }
    }
    let original_mode = fs::metadata(&src_dir).unwrap().permissions().mode();
    fs::set_permissions(&src_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let restore_mode = RestoreMode(src_dir.clone(), original_mode);

    let err = move_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect_err("source removal must fail while its parent is read-only");
    assert!(
        err.to_string().contains("元を削除できませんでした"),
        "the original error must survive the rollback: {err}"
    );
    assert_eq!(fs::read(&src).unwrap(), b"keep the source only");
    assert!(
        fs::read_dir(&dest_dir).unwrap().next().is_none(),
        "a failed source removal must not leave the copied destination behind"
    );

    // Retrying after the source is writable again must reuse the same
    // destination name: `payload (1).txt`, `(2)` … must not accumulate.
    drop(restore_mode);
    let stats = move_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("retry should succeed once the source can be removed");
    assert_eq!(stats.created, vec![dest_dir.join("payload.txt")]);
    let names: Vec<_> = fs::read_dir(&dest_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(
        names.len(),
        1,
        "retry must not leave a duplicate: {names:?}"
    );
    assert_eq!(names[0], "payload.txt");

    let _ = fs::remove_dir_all(&src_dir);
    let _ = fs::remove_dir_all(&dest_dir);
}

#[cfg(target_os = "linux")]
#[test]
fn move_entry_crosses_devices_directory_partial_removal_preserves_dest() {
    use std::os::unix::fs::PermissionsExt;

    let Some(dest_dir) = exdev_shm_dest_dir("move-dir-preserve") else {
        return;
    };
    let src_parent = scratch("exdev-src-dir-preserve");
    let bundle = src_parent.join("bundle");
    let locked = bundle.join("locked");
    fs::create_dir_all(&locked).unwrap();
    // `a.txt` sorts before `locked/`, so `remove_entry_safe` deletes
    // `a.txt` first and then fails when attempting to unlink `locked/b.txt`.
    write(&bundle.join("a.txt"), b"already unlinked from src");
    write(&locked.join("b.txt"), b"stuck inside read-only subdir");

    struct RestoreMode(PathBuf, u32);
    impl Drop for RestoreMode {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(self.1));
        }
    }
    let original_mode = fs::metadata(&locked).unwrap().permissions().mode();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let restore_mode = RestoreMode(locked.clone(), original_mode);

    let err = move_entry(
        &bundle,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect_err("partial directory source removal must return an error");
    assert!(
        err.to_string().contains("保護されました"),
        "error should report that dest was preserved: {err}"
    );
    // `a.txt` was removed from `src` before the failure; `dest` MUST keep
    // the complete verified copy so no data is lost.
    assert!(!bundle.join("a.txt").exists());
    let moved_bundle = dest_dir.join("bundle");
    assert_eq!(
        fs::read(moved_bundle.join("a.txt")).unwrap(),
        b"already unlinked from src"
    );
    assert_eq!(
        fs::read(moved_bundle.join("locked/b.txt")).unwrap(),
        b"stuck inside read-only subdir"
    );

    drop(restore_mode);
    let _ = fs::remove_dir_all(&src_parent);
    let _ = fs::remove_dir_all(&dest_dir);
}

#[cfg(unix)]
#[test]
fn copy_file_atomic_falls_back_when_hard_link_unsupported() {
    let src_dir = scratch("hardlink-fallback-src");
    let dest_dir = scratch("hardlink-fallback-dst");
    let src_a = src_dir.join("fat32.bin");
    let src_b = src_dir.join("sshfs.bin");
    write(&src_a, b"fat32 payload");
    write(&src_b, b"sshfs payload");

    // EPERM (raw 1 on Unix) — typical FAT32/exFAT response to link(2).
    test_seams::FORCE_HARD_LINK_ERRNO.with(|cell| cell.set(Some(1)));
    let stats_a = copy_entry(
        &src_a,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("EPERM from hard_link must fall back to O_EXCL + rename");
    assert_eq!(stats_a.files, 1);
    assert_eq!(
        fs::read(dest_dir.join("fat32.bin")).unwrap(),
        b"fat32 payload"
    );

    // EOPNOTSUPP (95 on Linux, 45 on macOS) — FUSE/SSHFS response.
    #[cfg(target_os = "linux")]
    let eopnotsupp = 95;
    #[cfg(target_os = "macos")]
    let eopnotsupp = 45;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let eopnotsupp = 1;
    test_seams::FORCE_HARD_LINK_ERRNO.with(|cell| cell.set(Some(eopnotsupp)));
    let stats_b = copy_entry(
        &src_b,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("EOPNOTSUPP from hard_link must fall back to O_EXCL + rename");
    assert_eq!(stats_b.files, 1);
    assert_eq!(
        fs::read(dest_dir.join("sshfs.bin")).unwrap(),
        b"sshfs payload"
    );

    // No `.partial-*` files should remain in dest_dir.
    let names: Vec<String> = fs::read_dir(&dest_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|n| n.starts_with(".gfe-partial-")),
        "no partial files should remain: {names:?}"
    );

    let _ = fs::remove_dir_all(&src_dir);
    let _ = fs::remove_dir_all(&dest_dir);
}

#[cfg(unix)]
#[test]
fn copy_file_atomic_fallback_protects_existing_destination() {
    let dir = scratch("hardlink-fallback-eexist");
    let src = dir.join("src.txt");
    let dest = dir.join("dest.txt");
    write(&src, b"new content");
    write(&dest, b"pre-existing content");

    test_seams::FORCE_HARD_LINK_ERRNO.with(|cell| cell.set(Some(1)));
    let mut stats = OpStats::default();
    let mut progress = |_| {};
    let err = copy_file_atomic(&src, &dest, &CancelFlag::new(), &mut stats, &mut progress)
        .expect_err("O_EXCL fallback must refuse to overwrite existing dest");
    assert!(matches!(err, OpError::AlreadyExists(_)));
    assert_eq!(fs::read(&dest).unwrap(), b"pre-existing content");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn source_in_no_search_permission_dir_reports_permission_denied() {
    use std::os::unix::fs::PermissionsExt;

    // Restore mode on drop so a failed assertion never leaves an
    // un-removable scratch directory behind.
    struct RestoreMode(PathBuf, u32);
    impl Drop for RestoreMode {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(self.1));
        }
    }

    let dir = scratch("eacces-source");
    let locked = dir.join("locked");
    fs::create_dir(&locked).unwrap();
    let src = locked.join("secret.txt");
    write(&src, b"secret");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let original_mode = fs::metadata(&locked).unwrap().permissions().mode();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let _restore = RestoreMode(locked.clone(), original_mode);

    // `Path::exists()` used to turn the EACCES into `false`, so all three
    // entry points reported `NotFound`. Each must now keep PermissionDenied.
    let copied = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    );
    assert!(
        matches!(
            copied,
            Err(OpError::PermissionDenied(_) | OpError::PermissionDeniedCause(_, _))
        ),
        "copy_entry must report PermissionDenied, got {copied:?}"
    );

    let moved = move_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    );
    assert!(
        matches!(
            moved,
            Err(OpError::PermissionDenied(_) | OpError::PermissionDeniedCause(_, _))
        ),
        "move_entry must report PermissionDenied, got {moved:?}"
    );

    let renamed = rename_entry(&src, "renamed.txt");
    assert!(
        matches!(
            renamed,
            Err(OpError::PermissionDenied(_) | OpError::PermissionDeniedCause(_, _))
        ),
        "rename_entry must report PermissionDenied, got {renamed:?}"
    );

    drop(_restore);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_file_with_name_near_name_max_succeeds() {
    let dir = scratch("long-name");
    // NAME_MAX is 255 on the target filesystems; 240 bytes is legal for
    // the destination but used to overflow `.{dest}.partial-*` (280 bytes).
    let name = format!("{}.txt", "a".repeat(236));
    assert_eq!(name.len(), 240);
    let src = dir.join(&name);
    write(&src, b"payload");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();

    let stats = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap();
    assert_eq!(stats.files, 1);
    assert_eq!(stats.bytes, 7);
    assert_eq!(fs::read(dest_dir.join(&name)).unwrap(), b"payload");
    let partials: Vec<_> = fs::read_dir(&dest_dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(".partial-"))
        .collect();
    assert!(partials.is_empty(), "temp file left behind: {partials:?}");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn require_directory_follows_a_dest_symlink_and_reports_a_dangling_one() {
    use std::error::Error as _;
    use std::os::unix::fs::symlink;

    let dir = scratch("dest-symlink");
    let real = dir.join("real-dest");
    fs::create_dir(&real).unwrap();
    let link = dir.join("link-dest");
    symlink(&real, &link).unwrap();

    // `require_directory` sees a symlink via `symlink_metadata`, then calls
    // `fs::metadata` to resolve it. A link to a real directory is a valid
    // destination for both operations.
    let copy_src = dir.join("copy.txt");
    write(&copy_src, b"copied");
    let copied = copy_entry(
        &copy_src,
        &link,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("copy into a symlinked directory must succeed");
    assert_eq!(copied.files, 1);
    assert_eq!(fs::read(real.join("copy.txt")).unwrap(), b"copied");

    let move_src = dir.join("move.txt");
    write(&move_src, b"moved");
    let moved = move_entry(
        &move_src,
        &link,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("move into a symlinked directory must succeed");
    assert_eq!(moved.created, vec![link.join("move.txt")]);
    assert!(!move_src.exists());
    assert_eq!(fs::read(real.join("move.txt")).unwrap(), b"moved");

    // A dangling link's own inode is stat-able, but the following
    // `fs::metadata` fails with ENOENT. That failure must go through
    // `io_error` and keep its `io::Error` cause instead of collapsing into
    // a plain InvalidTarget (the status bar relies on the category).
    let dangling = dir.join("dangling-dest");
    symlink(dir.join("no-such-dir"), &dangling).unwrap();
    let copy_src = dir.join("copy-dangling.txt");
    write(&copy_src, b"copy");
    let err = copy_entry(
        &copy_src,
        &dangling,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect_err("a dangling dest_dir symlink must be rejected");
    assert!(
        matches!(err, OpError::NotFoundCause(_, _)),
        "expected an io_error-derived NotFound, got {err:?}"
    );
    let io = err
        .source()
        .and_then(|cause| cause.downcast_ref::<std::io::Error>())
        .expect("io_error() must preserve the io::Error cause");
    assert_eq!(io.kind(), std::io::ErrorKind::NotFound);
    assert!(copy_src.exists(), "a failed copy must keep the source");

    let move_src = dir.join("move-dangling.txt");
    write(&move_src, b"move");
    let err = move_entry(
        &move_src,
        &dangling,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect_err("a dangling dest_dir symlink must be rejected by move too");
    assert!(
        matches!(err, OpError::NotFoundCause(_, _)),
        "expected an io_error-derived NotFound, got {err:?}"
    );
    let io = err
        .source()
        .and_then(|cause| cause.downcast_ref::<std::io::Error>())
        .expect("io_error() must preserve the io::Error cause");
    assert_eq!(io.kind(), std::io::ErrorKind::NotFound);
    assert!(move_src.exists(), "a failed move must keep the source");

    let _ = fs::remove_dir_all(&dir);
}

// ---- R2-INTEGRITY: content verification, durability, publish, BA20 ----

#[test]
fn fnv1a_known_answer_vectors_and_chunk_split_equivalence() {
    // BB01: pin the absolute hash values. The relative src/dest checks
    // would still pass if the offset, prime or fold order regressed.
    assert_eq!(fnv1a_update(FNV1A_OFFSET, b""), FNV1A_OFFSET);
    assert_eq!(fnv1a_update(FNV1A_OFFSET, b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a_update(FNV1A_OFFSET, b"foobar"), 0x8594_4171_f739_67e8);
    assert_ne!(fnv1a_update(FNV1A_OFFSET, b"\xff"), FNV1A_OFFSET);
    let whole = b"the quick brown fox jumps over the lazy dog";
    let (head, tail) = whole.split_at(11);
    assert_eq!(
        fnv1a_update(fnv1a_update(FNV1A_OFFSET, head), tail),
        fnv1a_update(FNV1A_OFFSET, whole)
    );
}

#[test]
fn verify_transfer_detects_same_length_content_mismatch() {
    let dir = scratch("verify-content");
    let src = dir.join("src.txt");
    let dest = dir.join("dest.txt");
    write(&src, b"aaaaaaaa");
    write(&dest, b"bbbbbbbb"); // identical length, different bytes
    let err = verify_transfer(&src, &dest, &CancelFlag::new()).unwrap_err();
    match &err {
        OpError::InvalidTarget(message) | OpError::InvalidTargetCause(message, _) => {
            assert!(message.contains("内容"), "unexpected message: {message}");
        }
        other => panic!("expected a content mismatch variant, got {other:?}"),
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_entry_reports_source_change_and_preserves_destination() {
    let dir = scratch("source-change");
    let src = dir.join("src.txt");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();
    write(&src, b"original-payload"); // 16 bytes

    fn rewrite_same_length(path: &Path) {
        // Same length: size-only verification would accept this (BA01).
        fs::write(path, b"modified-payload").unwrap();
    }
    test_seams::AFTER_COPY_HOOK.with(|cell| {
        *cell.borrow_mut() = Some(rewrite_same_length as fn(&Path));
    });
    let err = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap_err();
    test_seams::AFTER_COPY_HOOK.with(|cell| *cell.borrow_mut() = None);

    assert!(
        err.to_string().contains("変更されました"),
        "the user must be told the source changed, got {err:?}"
    );
    let dest = dest_dir.join("src.txt");
    assert_eq!(
        fs::read(&dest).unwrap(),
        b"original-payload",
        "a changed source must not delete the complete destination"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sync_all_failure_propagates_and_removes_partial() {
    let dir = scratch("sync-failure");
    let src = dir.join("src.txt");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();
    write(&src, b"payload");

    test_seams::FAIL_NEXT_SYNC.with(|flag| flag.set(true));
    let err = copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .unwrap_err();
    match &err {
        OpError::Io { message, .. } | OpError::IoCause { message, .. } => {
            assert!(
                message.contains("同期の失敗を注入しました"),
                "unexpected message: {message}"
            );
        }
        other => panic!("expected an injected sync failure, got {other:?}"),
    }
    assert!(!dest_dir.join("src.txt").exists());
    let leftovers: Vec<_> = fs::read_dir(&dest_dir)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().contains(".partial-"))
        .collect();
    assert!(leftovers.is_empty(), "partial left behind: {leftovers:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn unix_publish_handles_an_empty_source_file() {
    // BB13: an empty file is the boundary case for the 0-byte check above.
    // A successful copy of an empty source must still publish a real (but
    // zero-length) destination and leave no partial behind.
    let dir = scratch("publish-empty");
    let src = dir.join("empty.txt");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();
    write(&src, b"");

    copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("empty source must copy successfully");

    let dest = dest_dir.join("empty.txt");
    assert!(dest.exists(), "destination must exist even for empty input");
    assert_eq!(fs::metadata(&dest).unwrap().len(), 0);
    let partials: Vec<_> = fs::read_dir(&dest_dir)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(".partial-"))
        .collect();
    assert!(
        partials.is_empty(),
        "no partial may remain after publication"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn unix_publish_is_complete_at_simulated_crash_point() {
    let dir = scratch("publish-crash");
    let src = dir.join("src.txt");
    let dest_dir = dir.join("dest");
    fs::create_dir(&dest_dir).unwrap();
    write(&src, b"a-complete-payload");

    test_seams::CRASH_AFTER_PUBLISH.with(|flag| flag.set(true));
    copy_entry(
        &src,
        &dest_dir,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("publication already happened at the injected crash point");

    let dest = dest_dir.join("src.txt");
    assert_eq!(fs::read(&dest).unwrap(), b"a-complete-payload");
    assert!(
        fs::metadata(&dest).unwrap().len() > 0,
        "a crash must never leave a 0-byte destination"
    );
    let partials: Vec<_> = fs::read_dir(&dest_dir)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(".partial-"))
        .collect();
    assert_eq!(partials.len(), 1, "temp link remains at the crash point");
    assert!(
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)
            .is_err(),
        "EEXIST must protect the already published destination"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rename_temp_reservation_retries_collisions_then_succeeds() {
    let dir = scratch("rename-temp-retry");
    let planted = dir.join("planted");
    write(&planted, b"foreign");
    let mut generator =
        std::iter::once("planted".to_string()).chain(std::iter::once("fresh".to_string()));
    let mut reservation =
        reserve_rename_temp(&dir, false, || generator.next().expect("name sequence"))
            .expect("one collision must be retried");
    assert_eq!(reservation.path, dir.join("fresh"));
    assert_eq!(fs::read(&planted).unwrap(), b"foreign");
    reservation.cleanup();
    assert!(!dir.join("fresh").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn copy_and_move_symlink_to_dir_into_target_dir_succeeds() {
    let dir = scratch("symlink-into-target");
    let target = dir.join("target");
    let sub = target.join("sub");
    fs::create_dir_all(&sub).unwrap();
    let link = dir.join("link_to_target");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    // Copying a symlink into the directory it points to must copy the symlink
    // itself rather than tripping the directory self-containment guard.
    let copy_stats = copy_entry(
        &link,
        &target,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("copying a directory symlink into its target dir must succeed");
    let copied = target.join("link_to_target");
    assert_eq!(copy_stats.created, vec![copied.clone()]);
    assert!(fs::symlink_metadata(&copied)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(fs::read_link(&copied).unwrap(), target);

    // Moving the original symlink into a descendant of its target must also
    // succeed and relocate the symlink inode.
    let move_stats = move_entry(
        &link,
        &sub,
        ConflictPolicy::Fail,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("moving a directory symlink into a descendant of its target must succeed");
    let moved = sub.join("link_to_target");
    assert_eq!(move_stats.created, vec![moved.clone()]);
    assert!(!link.is_symlink());
    assert!(fs::symlink_metadata(&moved)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(fs::read_link(&moved).unwrap(), target);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn total_bytes_walks_nested_directories_iteratively() {
    let dir = scratch("total-bytes-nested");
    let mut current = dir.join("tree");
    fs::create_dir(&current).unwrap();
    write(&current.join("root.bin"), &[0u8; 7]);
    for depth in 0..32 {
        current = current.join(format!("d{depth}"));
        fs::create_dir(&current).unwrap();
        write(&current.join("f.bin"), &[1u8; 3]);
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("tree"), current.join("loop")).unwrap();

    assert_eq!(
        total_bytes(&[dir.join("tree")], &CancelFlag::new()),
        7 + 32 * 3
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn move_entry_honours_pre_cancelled_flag() {
    let dir = scratch("move-pre-cancelled");
    let src_dir = dir.join("src");
    let dst_dir = dir.join("dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();
    let src = src_dir.join("note.txt");
    write(&src, b"keep-me");

    let cancel = CancelFlag::new();
    cancel.cancel();
    let err = move_entry(&src, &dst_dir, ConflictPolicy::Fail, &cancel, |_| {})
        .expect_err("a pre-cancelled move must fail with Cancelled before mutating disk");
    assert!(
        matches!(err, OpError::Cancelled),
        "unexpected error: {err:?}"
    );
    assert_eq!(fs::read(&src).unwrap(), b"keep-me");
    assert!(!dst_dir.join("note.txt").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn move_into_same_directory_via_alias_path_is_a_noop() {
    let dir = scratch("move-same-dir-alias");
    let sub = dir.join("sub");
    fs::create_dir_all(&sub).unwrap();
    let src = dir.join("item.txt");
    write(&src, b"unchanged");

    // Non-canonical `..` alias pointing back to `dir`.
    let dotdot_alias = sub.join("..");
    let stats = move_entry(
        &src,
        &dotdot_alias,
        ConflictPolicy::Rename,
        &CancelFlag::new(),
        |_| {},
    )
    .expect("moving into a `..` alias of the same directory must be a no-op");
    assert!(stats.created.is_empty());
    assert!(stats.skipped.is_empty());
    assert!(src.exists());
    assert!(!dir.join("item (1).txt").exists());

    #[cfg(unix)]
    {
        let link = dir.join("alias_to_dir");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        let stats = move_entry(
            &src,
            &link,
            ConflictPolicy::Rename,
            &CancelFlag::new(),
            |_| {},
        )
        .expect("moving into a symlink alias of the same directory must be a no-op");
        assert!(stats.created.is_empty());
        assert!(stats.skipped.is_empty());
        assert!(src.exists());
        assert!(!dir.join("item (1).txt").exists());
    }

    let _ = fs::remove_dir_all(&dir);
}
