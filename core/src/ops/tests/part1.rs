// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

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
