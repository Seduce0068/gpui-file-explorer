// SPDX-License-Identifier: AGPL-3.0-or-later
//! Safe filesystem operations used by the file explorer.
//!
//! Safety rules (enforced here, not only in the UI):
//!
//! - **Never overwrite an existing destination.** Callers choose
//!   [`ConflictPolicy::Fail`], [`ConflictPolicy::Skip`] or
//!   [`ConflictPolicy::Rename`]; there is deliberately no "overwrite" policy.
//! - **Never follow symlinks when deleting.** [`remove_entry_safe`] inspects
//!   `symlink_metadata` first, so a symlink to a directory is removed as a
//!   link, not recursively traversed. A directory being emptied is
//!   re-identified by its file identity (`(device, inode)` on Unix) after
//!   `read_dir` opened it and before any child is unlinked; if the path was
//!   swapped meanwhile, the delete aborts without removing anything.
//! - **Copy files atomically.** Data is written to a `.partial-*` sibling and
//!   linked/renamed into place only after a complete, flushed copy; partial
//!   files are removed on error or cancellation.
//! - **Moves keep the source on failure.** Cross-device moves copy first and
//!   delete the source only after the copy finished successfully.
//! - **Cancellation leaves no half-written destination.** The caller passes a
//!   [`CancelFlag`]; it is checked between entries and between 64 KiB chunks.
//! - **Destinations are reserved exclusively before use.** `move_entry` and
//!   `rename_entry` create an `O_EXCL`-style reservation so a concurrent
//!   creator cannot slip in between the existence check and the rename. On
//!   Unix the reservation is replaced atomically by `rename`; on Windows
//!   `rename` refuses to replace it, so it is removed first and a residual
//!   TOCTOU window remains (see `Reservation` below).
//! - **Failure cleanup only removes what we created.** `copy_entry` and the
//!   cross-device fallback of `move_entry` key cleanup on a `dest_created` flag
//!   reported by `copy_recursive`, not on a pre-copy existence snapshot. If an
//!   exclusive create loses a race to a concurrent creator, their entry is
//!   never recursively deleted.
//! - **Partial temp names are unique per operation.** A process-wide nonce
//!   joins the timestamp and PID in every `.partial-*` name, and a temp-name
//!   collision is retried instead of deleting a file we did not create.
//!
//! Residual TOCTOU (deliberately documented, not hidden): `std` exposes no
//! atomic "replace only if still ours" primitive for an entire directory tree
//! or for Windows. A concurrent creator that swaps the destination *after* our
//! copy succeeded but *before* verification/cleanup can therefore still have
//! its entry removed; the fix closes the common check→create race, not every
//! theoretically racy interleaving.
//!
//! Recursive deletion has its own residual window: `std` offers no
//! `openat`/`unlinkat`, so the parent path is resolved again for every unlink.
//! A directory swapped for a symlink *after* the identity re-check can still
//! redirect unlinks that happen later; the re-check guarantees only that
//! nothing is deleted when the swap is visible before the child loop. Targets
//! without a stable file identity in `std` (Windows and other non-Unix
//! targets) fall back to the entry-type re-check alone.
//!
//! This module is intentionally GPUI-free so it can be unit tested headlessly.
//! It is exercised by the tests below and backs the cut/copy/paste UI.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::UNKNOWN_ERROR_REASON;
use crate::model::{AppError, BoxedCause};

/// Headless test seams. All of them are thread-local and `#[cfg(test)]` only,
/// so production builds neither pay for them nor gain a new failure mode.
#[cfg(test)]
mod test_seams {
    use std::cell::{Cell, RefCell};

    thread_local! {
        /// Fail the next `sync_all` with an injected I/O error (BA04).
        pub static FAIL_NEXT_SYNC: Cell<bool> = const { Cell::new(false) };
        /// Simulate a process crash immediately after the Unix `hard_link`
        /// publish and before unlinking the partial (BA05).
        pub static CRASH_AFTER_PUBLISH: Cell<bool> = const { Cell::new(false) };
        /// Simulate a filesystem where `hard_link` is unsupported (e.g. FAT32/exFAT
        /// returning `EPERM` or FUSE/SSHFS returning `EOPNOTSUPP`/`ENOSYS`).
        #[cfg(unix)]
        pub static FORCE_HARD_LINK_ERRNO: Cell<Option<i32>> = const { Cell::new(None) };
        /// Mutate the source between the copy and verification (BA01). The
        /// callback receives the source path so the test can rewrite it with
        /// a same-length, different-content payload.
        pub static AFTER_COPY_HOOK: RefCell<Option<fn(&std::path::Path)>> = const {
            RefCell::new(None)
        };
    }
}

/// Size of the chunks used when copying file contents.
pub const COPY_CHUNK_SIZE: usize = 64 * 1024;

/// Cooperative cancellation flag shared with the background operation.
#[derive(Debug, Default)]
pub struct CancelFlag(AtomicBool);

impl CancelFlag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// What to do when the destination name already exists.
///
/// The UI always uses `Rename`; `Fail` and `Skip` are kept as part of the
/// engine API and exercised by the ops unit tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// Abort with [`OpError::AlreadyExists`] (safest default).
    Fail,
    /// Leave the existing entry untouched and report it in [`OpStats::skipped`].
    Skip,
    /// Pick a unique name (`name (1).ext`, ...) and copy alongside.
    Rename,
}

/// A failure of a filesystem operation. Messages are user-displayable.
///
/// Kept as a type alias: callers still construct `OpError::NotFound(..)` and
/// match on `OpError::Cancelled`, but the type is now the shared [`AppError`],
/// whose `source()` exposes the underlying `io::Error` when one exists.
pub type OpError = AppError;

/// Counters and lists describing a completed (or partially completed) operation.
#[derive(Debug, Default, Clone)]
pub struct OpStats {
    /// Number of regular files copied/moved.
    pub files: u64,
    /// Number of directories created.
    pub dirs: u64,
    /// Total bytes copied.
    pub bytes: u64,
    /// Entries skipped because they already existed (policy `Skip`).
    pub skipped: Vec<PathBuf>,
    /// Destination paths that were created (top-level first).
    pub created: Vec<PathBuf>,
}

fn io_error(path: &Path, err: std::io::Error) -> OpError {
    // Plain variants keep the original status text; `with_cause` swaps in the
    // cause-carrying counterpart so `source()` exposes the original failure.
    let plain = match err.kind() {
        std::io::ErrorKind::NotFound => OpError::NotFound(path.to_path_buf()),
        std::io::ErrorKind::PermissionDenied => OpError::PermissionDenied(path.to_path_buf()),
        std::io::ErrorKind::AlreadyExists => OpError::AlreadyExists(path.to_path_buf()),
        // Cross-device moves are handled by the fallback in `move_entry`; if
        // one reaches here it is a genuine unsupported operation.
        std::io::ErrorKind::CrossesDevices => OpError::Unsupported(format!(
            "異なるデバイス間の操作に失敗しました: {}",
            path.display()
        )),
        std::io::ErrorKind::IsADirectory => OpError::InvalidTarget(format!(
            "ディレクトリに対してファイル操作はできません: {}",
            path.display()
        )),
        // AV11: FsError::from_io maps Other to FsErrorKind::Unknown
        // ("エラーが発生しました"). Splitting it out of the catch-all keeps the
        // two sides symmetric; the original io text is still held by the cause
        // and surfaces in `message_ja()` as "(os text)", just like Fs.
        std::io::ErrorKind::Other => OpError::Io {
            path: path.to_path_buf(),
            message: UNKNOWN_ERROR_REASON.to_string(),
        },
        _ => OpError::Io {
            path: path.to_path_buf(),
            message: err.to_string(),
        },
    };
    plain.with_cause(BoxedCause::new(err))
}

/// Metadata of an entry that must exist, preserving dangling symlinks.
///
/// `Path::exists()` collapses every metadata failure — including `EACCES`
/// from a non-searchable parent directory — into `false`, which made callers
/// report a plain `OpError::NotFound` for an inaccessible source. Going
/// through `symlink_metadata` keeps a dangling symlink present (its own inode
/// is stat-able) and routes real failures through [`io_error`], so
/// `PermissionDenied` keeps its own variant while `NotFound` stays `NotFound`.
fn require_entry(path: &Path) -> Result<fs::Metadata, OpError> {
    fs::symlink_metadata(path).map_err(|e| io_error(path, e))
}

/// Ensure `dir` is a usable destination directory without collapsing metadata
/// failures into a boolean like `Path::is_dir()` does.
///
/// Symlinks to directories stay valid (matching `Path::is_dir()`), while a
/// permission failure is reported through `io_error` as `PermissionDenied`
/// instead of a misleading `InvalidTarget`.
fn require_directory(dir: &Path, label: &str) -> Result<(), OpError> {
    let meta = require_entry(dir)?;
    let is_dir = if meta.file_type().is_symlink() {
        fs::metadata(dir).map_err(|e| io_error(dir, e))?.is_dir()
    } else {
        meta.is_dir()
    };
    if !is_dir {
        return Err(OpError::InvalidTarget(format!(
            "{label}がディレクトリではありません: {}",
            dir.display()
        )));
    }
    Ok(())
}

/// Fold a cleanup failure into the error that triggered the cleanup.
///
/// A destination that is already gone needs no cleanup: treating `NotFound`
/// as success keeps cancellation (which often happens before `dest` is
/// created) reporting the original `OpError::Cancelled`. For every other
/// cleanup failure the returned error renders both the original failure and
/// the cleanup failure, and keeps the original error reachable through
/// `Error::source()` so its category is not lost.
fn with_cleanup_failure(primary: OpError, dest: &Path, cleanup: Result<(), OpError>) -> OpError {
    let cleanup_error = match cleanup {
        Ok(()) => return primary,
        Err(OpError::NotFound(_)) | Err(OpError::NotFoundCause(_, _)) => return primary,
        Err(error) => error,
    };
    let message = format!("{primary} … クリーンアップ失敗: {cleanup_error}");
    let path = match &primary {
        OpError::Io { path, .. } | OpError::IoCause { path, .. } => path.clone(),
        _ => dest.to_path_buf(),
    };
    OpError::Io { path, message }.with_cause(BoxedCause::new(primary))
}

/// Validate a single file name (not a path): no separators, no `.`/`..`,
/// no NUL byte, and no characters or forms that Windows reserves.
pub fn validate_file_name(name: &str) -> Result<(), OpError> {
    if name.is_empty() {
        return Err(OpError::InvalidTarget(
            crate::strings::STATUS_RENAME_INVALID_EMPTY.to_string(),
        ));
    }
    if name == "." || name == ".." {
        return Err(OpError::InvalidTarget(
            crate::strings::STATUS_RENAME_INVALID_DOT.to_string(),
        ));
    }
    if name.contains('/') {
        return Err(OpError::InvalidTarget(
            crate::strings::STATUS_RENAME_INVALID_SEPARATOR.to_string(),
        ));
    }
    if name.contains('\0') {
        return Err(OpError::InvalidTarget(
            crate::strings::STATUS_RENAME_INVALID_NUL.to_string(),
        ));
    }
    #[cfg(windows)]
    validate_windows_file_name(name)?;
    Ok(())
}

/// Validate a single file name supplied as an OS string, preserving raw
/// non-UTF-8 bytes on Unix instead of collapsing them through lossy text.
pub fn validate_file_name_os(name: &std::ffi::OsStr) -> Result<(), OpError> {
    if let Some(text) = name.to_str() {
        return validate_file_name(text);
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let bytes = name.as_bytes();
        if bytes.is_empty() {
            return Err(OpError::InvalidTarget(
                crate::strings::STATUS_RENAME_INVALID_EMPTY.to_string(),
            ));
        }
        if bytes == b"." || bytes == b".." {
            return Err(OpError::InvalidTarget(
                crate::strings::STATUS_RENAME_INVALID_DOT.to_string(),
            ));
        }
        if bytes.contains(&b'/') {
            return Err(OpError::InvalidTarget(
                crate::strings::STATUS_RENAME_INVALID_SEPARATOR.to_string(),
            ));
        }
        if bytes.contains(&0) {
            return Err(OpError::InvalidTarget(
                crate::strings::STATUS_RENAME_INVALID_NUL.to_string(),
            ));
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        Err(OpError::InvalidTarget(
            crate::strings::STATUS_RENAME_INVALID_CHAR.to_string(),
        ))
    }
}

/// Windows-specific filename restrictions (kept unconditional so Unix CI also
/// exercises the rules via unit tests).
#[cfg_attr(not(windows), allow(dead_code))]
fn validate_windows_file_name(name: &str) -> Result<(), OpError> {
    if name.contains('\\') {
        return Err(OpError::InvalidTarget(
            crate::strings::STATUS_RENAME_INVALID_SEPARATOR.to_string(),
        ));
    }
    if name.ends_with([' ', '.']) {
        return Err(OpError::InvalidTarget(
            crate::strings::STATUS_RENAME_INVALID_CHAR.to_string(),
        ));
    }
    if name.bytes().any(|b| b < 0x20) {
        return Err(OpError::InvalidTarget(
            crate::strings::STATUS_RENAME_INVALID_CHAR.to_string(),
        ));
    }
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if RESERVED.contains(&stem.as_str()) {
        return Err(OpError::InvalidTarget(format!(
            "{}{name}",
            crate::strings::STATUS_RENAME_INVALID_RESERVED_PREFIX
        )));
    }
    if name.contains(['<', '>', ':', '"', '|', '?', '*']) {
        return Err(OpError::InvalidTarget(
            crate::strings::STATUS_RENAME_INVALID_CHAR.to_string(),
        ));
    }
    Ok(())
}

/// Numbered candidates tried by [`unique_path`] before falling back.
const UNIQUE_PATH_ATTEMPTS: usize = 10_000;

/// Return `dir/name` if free, otherwise the first free `name (N).ext`.
///
/// Builds candidate names as raw `OsString`s so non-UTF-8 file names survive
/// the rename-conflict path without lossy conversion.
pub fn unique_path(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    unique_path_with_limit(dir, name, UNIQUE_PATH_ATTEMPTS)
}

/// [`unique_path`] with an explicit attempt bound.
///
/// The bound is a parameter (rather than a `cfg(test)` constant) so tests can
/// drive the exhaustion fallback with a handful of files while production
/// still tries 10,000 candidates. On exhaustion the occupied original path is
/// returned, making the caller fail with `AlreadyExists` instead of looping
/// forever.
fn unique_path_with_limit(dir: &Path, name: &std::ffi::OsStr, attempts: usize) -> PathBuf {
    let candidate = dir.join(name);
    // A dangling symlink reports `exists() == false` but is still an occupied
    // name; skip it just like `rename_entry` does.
    if !candidate.exists() && !candidate.is_symlink() {
        return candidate;
    }
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or(name);
    let extension = path.extension();

    let append_counter = |stem: &std::ffi::OsStr, counter: usize| -> std::ffi::OsString {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::{OsStrExt, OsStringExt};
            let mut bytes = stem.as_bytes().to_vec();
            bytes.extend_from_slice(format!(" ({counter})").as_bytes());
            std::ffi::OsString::from_vec(bytes)
        }
        #[cfg(not(unix))]
        {
            let mut text = stem.to_string_lossy().into_owned();
            text.push_str(&format!(" ({counter})"));
            std::ffi::OsString::from(text)
        }
    };

    for counter in 1..=attempts {
        let mut candidate_name = append_counter(stem, counter);
        if let Some(extension) = extension {
            candidate_name.push(".");
            candidate_name.push(extension);
        }
        let candidate = dir.join(candidate_name);
        if !candidate.exists() && !candidate.is_symlink() {
            return candidate;
        }
    }
    // Practically unreachable; fall back to the original path so the caller
    // fails with AlreadyExists instead of looping forever.
    candidate
}

/// Resolve the destination path for `src` inside `dest_dir` according to
/// `policy`, without touching the filesystem beyond existence checks.
fn resolve_destination(
    src: &Path,
    dest_dir: &Path,
    policy: ConflictPolicy,
) -> Result<Option<PathBuf>, OpError> {
    let name = src
        .file_name()
        .ok_or_else(|| OpError::InvalidTarget("移動元の名前を取得できません".to_string()))?;
    let candidate = dest_dir.join(name);
    // Mirror `rename_entry`: a dangling symlink is an existing entry even
    // though `exists()` follows the link and reports false for it.
    if !candidate.exists() && !candidate.is_symlink() {
        return Ok(Some(candidate));
    }
    match policy {
        ConflictPolicy::Fail => Err(OpError::AlreadyExists(candidate)),
        ConflictPolicy::Skip => Ok(None),
        ConflictPolicy::Rename => Ok(Some(unique_path(dest_dir, name))),
    }
}

/// Reject copying/moving a directory into itself or one of its descendants.
///
/// Inspects `symlink_metadata` so a symlink *pointing* at a directory is
/// treated as a symlink inode (matching `copy_recursive` / `move_entry`)
/// rather than falsely rejected when copied or moved into its target directory.
fn ensure_not_into_itself(src: &Path, dest_dir: &Path) -> Result<(), OpError> {
    let meta = fs::symlink_metadata(src).map_err(|e| io_error(src, e))?;
    if !meta.file_type().is_dir() {
        return Ok(());
    }
    let canonical_src = fs::canonicalize(src).map_err(|e| io_error(src, e))?;
    let canonical_dest = fs::canonicalize(dest_dir).map_err(|e| io_error(dest_dir, e))?;
    if canonical_dest == canonical_src || canonical_dest.starts_with(&canonical_src) {
        return Err(OpError::InvalidTarget(
            "ディレクトリを自身または配下へコピー/移動できません".to_string(),
        ));
    }
    Ok(())
}

/// Identity of a filesystem entry, used to detect that a directory path was
/// swapped for a different entry: `(device, inode)` on Unix.
type EntryIdentity = (u64, u64);

#[cfg(unix)]
fn entry_identity(metadata: &fs::Metadata) -> Option<EntryIdentity> {
    use std::os::unix::fs::MetadataExt;
    Some((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn entry_identity(_metadata: &fs::Metadata) -> Option<EntryIdentity> {
    // `std`'s Windows `MetadataExt` file id accessors are still unstable
    // (`windows_by_handle`), so only the entry-type re-check remains there.
    None
}

/// Whether `current` no longer describes the directory identified by
/// `expected`. Also true when the path stopped being a directory (a symlink,
/// a file, or a vanished/replaced entry).
fn directory_replaced(expected: Option<EntryIdentity>, current: &fs::Metadata) -> bool {
    if current.file_type().is_symlink() || !current.is_dir() {
        return true;
    }
    matches!(
        (expected, entry_identity(current)),
        (Some(expected), Some(current)) if expected != current
    )
}

/// Re-inspect `path` and abort if it no longer names the directory that was
/// opened, so a recursive delete never unlinks children through a swapped-in
/// symlink.
fn verify_directory_unchanged(path: &Path, expected: Option<EntryIdentity>) -> Result<(), OpError> {
    let current = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
    if directory_replaced(expected, &current) {
        return Err(OpError::InvalidTarget(format!(
            "削除対象が途中で置換されました: {}",
            path.display()
        )));
    }
    Ok(())
}

/// Process-wide, monotonically increasing nonce for `.partial-*` temp names.
///
/// Remove `path` without following symlinks. Directories are emptied
/// recursively first; a symlink is unlinked, never traversed.
pub fn remove_entry_safe(path: &Path) -> Result<(), OpError> {
    let metadata = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
    if metadata.file_type().is_symlink() || metadata.is_file() {
        return fs::remove_file(path).map_err(|e| io_error(path, e));
    }
    if metadata.is_dir() {
        let expected = entry_identity(&metadata);
        // Collect the child paths first and finish with `read_dir` before
        // recursing: holding a directory handle open while deleting its
        // children prevents removing the directory itself on Windows, and
        // mirrors `copy_recursive` / `verify_entry` above.
        let mut children: Vec<PathBuf> = Vec::new();
        // Re-verify immediately before traversing: a swapped-in symlink
        // must not redirect the recursive delete outside this directory.
        let recheck = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
        if recheck.file_type().is_symlink() || !recheck.is_dir() {
            return fs::remove_file(path).map_err(|e| io_error(path, e));
        }
        let reader = fs::read_dir(path).map_err(|e| io_error(path, e))?;
        // `read_dir` is a separate syscall from the check above: `path` can be
        // swapped for a symlink in between, and the listing would then come
        // from the link target. Abort before unlinking anything unless the
        // path still names the directory inspected at the top.
        verify_directory_unchanged(path, expected)?;
        for entry in reader {
            let entry = entry.map_err(|e| io_error(path, e))?;
            children.push(entry.path());
        }
        children.sort();
        for child in children {
            verify_directory_unchanged(path, expected)?;
            remove_entry_safe(&child)?;
        }
        verify_directory_unchanged(path, expected)?;
        return fs::remove_dir(path).map_err(|e| io_error(path, e));
    }
    Err(OpError::Unsupported(format!(
        "特殊ファイルは削除できません: {}",
        path.display()
    )))
}

/// Best-effort total size of `paths`, used for progress display.
///
/// Symlinks are not followed (counted as 0), unreadable entries are skipped,
/// and directories are walked recursively. The function never fails: an
/// incomplete total is still useful for a progress bar. `cancel` is checked
/// per entry just like [`dir_stats`]; a cancelled estimate returns the partial
/// sum gathered so far instead of walking a huge tree to completion (BB16).
pub fn total_bytes(paths: &[PathBuf], cancel: &CancelFlag) -> u64 {
    paths.iter().fold(0u64, |acc, path| {
        acc.saturating_add(total_bytes_of(path, cancel))
    })
}

/// Aggregate statistics for a directory tree (read-only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirStats {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
}

/// Walk `root` and count files/directories/bytes without following symlinks.
///
/// - symlinks are counted as one file with 0 bytes (never followed),
/// - unreadable directories/entries are skipped,
/// - `cancel` is checked per entry; a cancelled walk returns partial stats.
pub fn dir_stats(root: &Path, cancel: &CancelFlag) -> DirStats {
    let mut stats = DirStats::default();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.is_cancelled() {
            break;
        }
        let Ok(dir_meta) = fs::symlink_metadata(&dir) else {
            continue;
        };
        if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
            continue;
        }
        let Ok(reader) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in reader.flatten() {
            if cancel.is_cancelled() {
                return stats;
            }
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                stats.files = stats.files.saturating_add(1);
                continue;
            }
            if metadata.is_dir() {
                stats.dirs = stats.dirs.saturating_add(1);
                stack.push(path);
            } else if metadata.is_file() {
                stats.files = stats.files.saturating_add(1);
                stats.bytes = stats.bytes.saturating_add(metadata.len());
            }
        }
    }
    stats
}

fn total_bytes_of(path: &Path, cancel: &CancelFlag) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(current) = stack.pop() {
        if cancel.is_cancelled() {
            break;
        }
        let Ok(metadata) = fs::symlink_metadata(&current) else {
            continue;
        };
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_file() {
            total = total.saturating_add(metadata.len());
        } else if metadata.is_dir() {
            let Ok(reader) = fs::read_dir(&current) else {
                continue;
            };
            for entry in reader.flatten() {
                if cancel.is_cancelled() {
                    return total;
                }
                stack.push(entry.path());
            }
        }
    }
    total
}

mod copy;
mod move_rename;

pub use copy::{copy_entry, verify_transfer, VerifyStats};
#[cfg(test)]
use copy::{
    copy_file_atomic, fnv1a_update, next_partial_nonce, partial_temp_name, reserve_partial,
    FNV1A_OFFSET,
};
pub use move_rename::{batch_rename, move_entry, rename_entry, rename_entry_os};
#[cfg(test)]
use move_rename::{reserve_rename_temp, Reservation};

#[cfg(test)]
mod dir_stats_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod windows_name_tests {
    use super::validate_windows_file_name;

    #[test]
    fn rejects_trailing_space_dot_control_chars_and_padded_reserved_names() {
        for invalid in [
            "report.txt ",
            "report.",
            "bad\x01name.txt",
            "bad\x1fname.txt",
            "bad\tname.txt",
            "con",
            "NUL.txt",
            "COM1 .txt",
            "lpt9  .log",
            "a\\b",
            "a:b",
            "a?b",
        ] {
            assert!(
                validate_windows_file_name(invalid).is_err(),
                "expected Windows filename rule to reject {invalid:?}"
            );
        }
    }

    #[test]
    fn accepts_normal_windows_filenames() {
        for valid in [
            "report.txt",
            "console.log",
            "my file (1).md",
            ".gitignore",
            "a..b.txt",
        ] {
            assert!(
                validate_windows_file_name(valid).is_ok(),
                "expected Windows filename rule to accept {valid:?}"
            );
        }
    }
}
