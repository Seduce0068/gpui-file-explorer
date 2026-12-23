// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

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

#[test]
fn directory_recheck_rejects_a_swapped_entry() {
    let dir = scratch("remove-recheck");
    let first = dir.join("first");
    let second = dir.join("second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    let first_meta = fs::symlink_metadata(&first).unwrap();
    let second_meta = fs::symlink_metadata(&second).unwrap();
    let expected = entry_identity(&first_meta);

    assert!(!directory_replaced(expected, &first_meta));
    if expected.is_some() {
        // Same path, different (dev, ino): nothing may be deleted.
        assert!(directory_replaced(expected, &second_meta));
    }

    #[cfg(unix)]
    {
        let link = dir.join("link");
        std::os::unix::fs::symlink(&first, &link).unwrap();
        let link_meta = fs::symlink_metadata(&link).unwrap();
        assert!(directory_replaced(expected, &link_meta));
    }

    write(&dir.join("file"), b"x");
    let file_meta = fs::symlink_metadata(dir.join("file")).unwrap();
    assert!(directory_replaced(expected, &file_meta));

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
