// SPDX-License-Identifier: AGPL-3.0-or-later
//! Exclusive-reservation move, rename, and batch-rename operations.

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::copy::{
    copy_recursive, next_partial_nonce, verify_transfer_with_digests, ExpectedDigests,
};
use super::{
    ensure_not_into_itself, io_error, remove_entry_safe, require_directory, require_entry,
    resolve_destination, total_bytes_of, validate_file_name, validate_file_name_os,
    with_cleanup_failure, CancelFlag, ConflictPolicy, OpError, OpStats,
};

/// An exclusive reservation of a destination path, created before `fs::rename`
/// so a concurrent creator cannot slip in between the existence check and the
/// rename.
///
/// On Unix the reservation stays in place and `rename` replaces it atomically:
/// an empty directory for directory sources (POSIX permits renaming a directory
/// onto an empty directory), a regular file for everything else — including
/// symlinks, which are not directory inodes even when they point at one.
///
/// On Windows `fs::rename` refuses to replace an existing entry, so the
/// reservation is released just before the rename and `owned` is cleared.
/// Failure cleanup then leaves `path` alone because it may belong to a
/// concurrent creator. This remove-then-rename sequence keeps only the
/// check→reserve race closed; a residual TOCTOU window remains because `std`
/// exposes no atomic replace-if-absent operation on Windows. It is deliberately
/// preferred over a two-step (source → temp → destination) rename, which would
/// move the source before the collision is known and change failure semantics.
#[derive(Debug)]
pub(super) struct Reservation {
    pub(super) path: PathBuf,
    /// True only while the entry at `path` is still the one we created and may
    /// therefore be safely removed by failure cleanup.
    owned: bool,
    /// True when the reservation is a directory (Unix directory sources).
    pub(super) is_dir: bool,
}

impl Reservation {
    /// Reserve `path` exclusively. `src_is_dir` must describe the source's own
    /// file type (from `symlink_metadata`), not a symlink's target.
    pub(super) fn create(path: &Path, src_is_dir: bool) -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            if src_is_dir {
                fs::create_dir(path)?;
                return Ok(Self {
                    path: path.to_path_buf(),
                    owned: true,
                    is_dir: true,
                });
            }
        }
        let _ = src_is_dir; // not read on non-Unix platforms
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        drop(file);
        Ok(Self {
            path: path.to_path_buf(),
            owned: true,
            is_dir: false,
        })
    }

    /// Remove our reservation before a rename on platforms that cannot replace
    /// an existing entry (Windows). Afterwards `owned` is false, so cleanup
    /// will never delete an entry a concurrent creator may have placed there.
    #[cfg(any(windows, test))]
    pub(super) fn release_for_rename(&mut self) {
        if self.owned {
            let _ = fs::remove_file(&self.path);
            self.owned = false;
        }
    }

    /// Best-effort removal of the reservation we still own. A no-op once
    /// `owned` is false, so a concurrent creator's entry is never deleted.
    pub(super) fn cleanup(&mut self) {
        if !self.owned {
            return;
        }
        let removed = if self.is_dir {
            fs::remove_dir(&self.path)
        } else {
            fs::remove_file(&self.path)
        };
        if removed.is_ok() {
            self.owned = false;
        }
    }
}

/// Reserve a fresh `.rename-*` sibling for a case-only rename with O_EXCL
/// semantics. Mirrors [`reserve_partial`]: collisions are retried with a fresh
/// nonce and a colliding name is never deleted. A directory source gets an
/// empty *directory* reservation so POSIX `rename` can replace it atomically.
pub(super) fn reserve_rename_temp(
    parent: &Path,
    src_is_dir: bool,
    mut make_name: impl FnMut() -> String,
) -> Result<Reservation, OpError> {
    const RENAME_TEMP_ATTEMPTS: usize = 32;
    let mut attempts = 0usize;
    loop {
        let candidate = parent.join(make_name());
        match Reservation::create(&candidate, src_is_dir) {
            Ok(reservation) => return Ok(reservation),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                attempts += 1;
                if attempts >= RENAME_TEMP_ATTEMPTS {
                    return Err(OpError::Io {
                        path: candidate,
                        message: "一時ファイル名を確保できませんでした".to_string(),
                    });
                }
            }
            Err(error) => return Err(io_error(&candidate, error)),
        }
    }
}

/// Move `src` into `dest_dir`. Uses `rename` when possible; on `EXDEV` falls
/// back to copy-then-delete, keeping the source intact if the copy fails.
pub fn move_entry(
    src: &Path,
    dest_dir: &Path,
    policy: ConflictPolicy,
    cancel: &CancelFlag,
    mut on_progress: impl FnMut(u64),
) -> Result<OpStats, OpError> {
    if cancel.is_cancelled() {
        return Err(OpError::Cancelled);
    }
    // `src.exists()` would hide EACCES behind a `false`; `require_entry`
    // preserves the OS error category while still accepting dangling symlinks.
    require_entry(src)?;
    require_directory(dest_dir, "移動先")?;
    ensure_not_into_itself(src, dest_dir)?;

    // Same-directory move is a no-op. Also compare canonical parent/dest paths
    // so a symlinked or `..`-spelled alias of `src.parent()` is treated as the
    // same directory instead of triggering a spurious `name (1)` rename under
    // `ConflictPolicy::Rename` or `AlreadyExists` under `Fail`.
    let same_dir = src.parent() == Some(dest_dir)
        || src
            .parent()
            .and_then(|parent| fs::canonicalize(parent).ok())
            .zip(fs::canonicalize(dest_dir).ok())
            .is_some_and(|(a, b)| a == b);
    if same_dir {
        return Ok(OpStats::default());
    }

    let Some(dest) = resolve_destination(src, dest_dir, policy)? else {
        let mut stats = OpStats::default();
        stats
            .skipped
            .push(dest_dir.join(src.file_name().unwrap_or_default()));
        return Ok(stats);
    };

    // Use the source's own file type for the reservation: a symlink to a
    // directory is still a symlink inode, and `rename` cannot replace a
    // directory with a symlink.
    let src_is_dir = fs::symlink_metadata(src)
        .map(|meta| meta.file_type().is_dir())
        .unwrap_or(false);
    let mut reservation = match Reservation::create(&dest, src_is_dir) {
        Ok(reservation) => reservation,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return Err(OpError::AlreadyExists(dest));
        }
        Err(error) => return Err(io_error(&dest, error)),
    };
    // Only Windows needs the pre-rename removal. `release_for_rename` clears
    // `owned`, so a later failure cannot delete a concurrent creator's entry.
    #[cfg(windows)]
    reservation.release_for_rename();
    match fs::rename(src, &dest) {
        Ok(()) => {
            // BB06: a same-filesystem rename only changes a directory entry,
            // but the UI advances its progress bar from `stats.bytes`. Without
            // a real count the transfer stays at "0 / N bytes" and then jumps
            // straight to the final status. Measure the moved entry with the
            // same recursive estimate used for the pre-move total so a file or
            // a whole tree reports the same bytes as the copy fallback.
            let bytes = total_bytes_of(&dest, cancel);
            let mut stats = OpStats {
                bytes,
                ..Default::default()
            };
            stats.created.push(dest);
            on_progress(bytes);
            Ok(stats)
        }
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {
            // `copy_recursive` needs `dest` to be absent. Remove our own
            // reservation first (a directory for Unix directory sources), then
            // fall back to copy-then-delete, keeping the source intact until the
            // copy finished successfully. The copy path reserves `dest` itself.
            reservation.cleanup();
            let mut stats = OpStats::default();
            let progress: &mut dyn FnMut(u64) = &mut on_progress;
            // Once our reservation is released there is a window in which a
            // concurrent creator can claim `dest`. Track whether the fallback
            // copy actually created it so an `AlreadyExists` failure never
            // turns our cleanup into a recursive delete of foreign data.
            let mut dest_created = false;
            let mut digests = ExpectedDigests::new();
            if let Err(copy_err) = copy_recursive(
                src,
                &dest,
                cancel,
                &mut stats,
                progress,
                &mut dest_created,
                &mut digests,
            ) {
                let cleanup = if dest_created {
                    remove_entry_safe(&dest)
                } else {
                    Ok(())
                };
                return Err(with_cleanup_failure(copy_err, &dest, cleanup));
            }
            // The copy succeeded, so `dest` is ours; the verify/cancel paths
            // below clean it up. Residual TOCTOU: a concurrent creator that
            // swaps `dest` after our copy could still lose its entry, because
            // `std` offers no atomic "replace only if still ours" for a tree.
            if let Err(failure) = verify_transfer_with_digests(src, &dest, cancel, Some(&digests)) {
                // A rewritten source is reported without deleting the already
                // complete destination (BA01).
                let cleanup = if failure.source_changed {
                    Ok(())
                } else {
                    remove_entry_safe(&dest)
                };
                return Err(with_cleanup_failure(failure.error, &dest, cleanup));
            }
            on_progress(stats.bytes);
            if cancel.is_cancelled() {
                let cleanup = remove_entry_safe(&dest);
                return Err(with_cleanup_failure(OpError::Cancelled, &dest, cleanup));
            }
            if let Err(remove_err) = remove_entry_safe(src) {
                if src_is_dir {
                    // For a directory tree, `remove_entry_safe(src)` unlinks
                    // children one by one before failing. Rolling back `dest`
                    // here would permanently destroy files already removed from
                    // `src`. Preserve the verified `dest` and report the error.
                    return Err(OpError::Io {
                        path: src.to_path_buf(),
                        message: format!(
                            "コピーは完了し移動先（{}）は保護されましたが元ディレクトリを削除できませんでした: {remove_err}",
                            dest.display()
                        ),
                    });
                }
                // AY01 (single file/symlink): `remove_entry_safe(src)` is a
                // single unlink, so `src` survived intact. Roll back only the
                // `dest` this fallback created and keep `src` as the single
                // surviving copy, exactly like the copy/verify/cancel paths
                // above. `with_cleanup_failure` preserves the original error
                // (and reports a cleanup failure when one occurs).
                let primary = OpError::Io {
                    path: src.to_path_buf(),
                    message: format!(
                        "コピーは完了しましたが元を削除できませんでした: {remove_err}"
                    ),
                };
                let cleanup = remove_entry_safe(&dest);
                return Err(with_cleanup_failure(primary, &dest, cleanup));
            }
            stats.created.insert(0, dest);
            Ok(stats)
        }
        Err(error) => {
            // Remove only the reservation we still own; after a Windows
            // release this is a no-op and a concurrent creator's file survives.
            reservation.cleanup();
            Err(io_error(&dest, error))
        }
    }
}

/// Rename `src` to `new_name` in its current directory. Refuses to overwrite
/// an existing entry. Case-only renames go through a temporary name so they
/// work on case-insensitive filesystems too.
pub fn rename_entry(src: &Path, new_name: &str) -> Result<PathBuf, OpError> {
    validate_file_name(new_name)?;
    rename_entry_validated(src, OsStr::new(new_name))
}

/// Rename using an arbitrary OS filename so non-UTF-8 names (for example in
/// undo/redo) survive byte-for-byte without lossy conversion.
pub fn rename_entry_os(src: &Path, new_name: &OsStr) -> Result<PathBuf, OpError> {
    validate_file_name_os(new_name)?;
    rename_entry_validated(src, new_name)
}

fn rename_entry_validated(src: &Path, new_name: &OsStr) -> Result<PathBuf, OpError> {
    // `src.exists()` would hide EACCES behind a `false`; `require_entry`
    // preserves the OS error category while still accepting dangling symlinks.
    require_entry(src)?;
    let parent = src
        .parent()
        .ok_or_else(|| OpError::InvalidTarget("親ディレクトリがありません".to_string()))?;
    let target = parent.join(new_name);
    if target == src {
        return Ok(target);
    }
    // `Path::exists()` follows the link and reports false for a dangling
    // symlink; `is_symlink()` uses `symlink_metadata`, so a broken symlink is
    // still recognised as an existing entry that must never be overwritten.
    if target.exists() || target.is_symlink() {
        // Case-only rename on a case-insensitive filesystem: the target is the
        // same file. Route through a temporary name.
        // `canonicalize` fails for a dangling symlink, so fall back to inode
        // identity on Unix; Windows keeps the canonicalize path (its
        // case-insensitive FS is covered there and symlink metadata differs).
        // Only a case-only name change can hit this path: two distinct hard
        // links in the same directory share `(dev, ino)` and must still be
        // rejected as `AlreadyExists` rather than overwritten.
        let case_only_name = src
            .file_name()
            .and_then(|name| name.to_str())
            .zip(new_name.to_str())
            .is_some_and(|(src_name, target_name)| {
                src_name.to_lowercase() == target_name.to_lowercase()
            });
        #[cfg(unix)]
        let same_file = case_only_name && {
            use std::os::unix::fs::MetadataExt;
            match (fs::symlink_metadata(src), fs::symlink_metadata(&target)) {
                (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
                _ => false,
            }
        };
        #[cfg(not(unix))]
        let same_file = case_only_name
            && fs::canonicalize(src)
                .ok()
                .zip(fs::canonicalize(&target).ok())
                .is_some_and(|(a, b)| a == b);
        if !same_file {
            return Err(OpError::AlreadyExists(target));
        }
        // Short, unpredictable intermediate name: embedding `new_name` can
        // exceed NAME_MAX. Reserve it with create_new + nonce retry so a
        // pre-planted file on a case-insensitive filesystem is never
        // overwritten by the first rename (BA20).
        let src_is_dir = fs::symlink_metadata(src)
            .map(|meta| meta.file_type().is_dir())
            .unwrap_or(false);
        let mut temp_reservation = reserve_rename_temp(parent, src_is_dir, || {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            format!(
                ".rename-{}-{nanos}-{}",
                std::process::id(),
                next_partial_nonce()
            )
        })?;
        let temp = temp_reservation.path.clone();
        // Windows cannot rename onto an existing entry, so it releases the
        // reservation first and keeps the documented residual TOCTOU window.
        #[cfg(windows)]
        temp_reservation.release_for_rename();
        if let Err(error) = fs::rename(src, &temp) {
            temp_reservation.cleanup();
            return Err(io_error(src, error));
        }
        // The reservation was atomically replaced by `src`; no cleanup remains.
        temp_reservation.owned = false;
        if let Err(error) = fs::rename(&temp, &target) {
            // The first rename already removed `src`. Roll back to that path
            // so a failed second rename never leaves the entry only at the
            // hidden `.rename-*` temp name. If rollback also fails, surface the
            // temp location instead of silently losing track of the file.
            if let Err(rollback_error) = fs::rename(&temp, src) {
                return Err(OpError::Io {
                    message: format!(
                        "リネームに失敗し、元への復元もできませんでした: {error}; 一時ファイル: {}; 復元エラー: {rollback_error}",
                        temp.display()
                    ),
                    path: temp,
                });
            }
            return Err(io_error(&target, error));
        }
        return Ok(target);
    }
    // Reserve `target` with exclusive semantics before the final rename so a
    // concurrent creator cannot slip in between the existence check above and
    // the rename (the same guard `copy_entry` / `move_entry` use). Unix uses an
    // empty-directory reservation for directory sources so the rename replaces
    // it atomically instead of hitting ENOTDIR. The case-only branch above
    // deliberately has no reservation: its target already exists.
    let src_is_dir = fs::symlink_metadata(src)
        .map(|meta| meta.file_type().is_dir())
        .unwrap_or(false);
    let mut reservation = match Reservation::create(&target, src_is_dir) {
        Ok(reservation) => reservation,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return Err(OpError::AlreadyExists(target));
        }
        Err(error) => return Err(io_error(&target, error)),
    };
    // Windows cannot rename onto the reservation; releasing it clears `owned`,
    // so the failure path below cannot delete a concurrent creator's entry.
    #[cfg(windows)]
    reservation.release_for_rename();
    match fs::rename(src, &target) {
        Ok(()) => Ok(target),
        Err(error) => {
            // Remove only the reservation we still own. On Windows the
            // reservation is already released and this is a no-op; an
            // unconditional `remove_file(&target)` could delete a file placed
            // here by a concurrent creator after the release.
            reservation.cleanup();
            Err(io_error(src, error))
        }
    }
}

/// Minimal batch rename: apply [`rename_entry`] to every `(source, new_name)`
/// pair in order and return the number of successful renames.
///
/// The operation stops at the first error. Earlier renames are **not** rolled
/// back, so callers should validate names up front (for example with
/// [`validate_file_name`]) and surface the partially-completed count.
pub fn batch_rename(renames: &[(PathBuf, String)]) -> Result<usize, OpError> {
    let mut done = 0usize;
    for (src, new_name) in renames {
        rename_entry(src, new_name)?;
        done += 1;
    }
    Ok(done)
}
