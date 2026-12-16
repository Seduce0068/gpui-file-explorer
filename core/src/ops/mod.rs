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
//!   link, not recursively traversed.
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
//! This module is intentionally GPUI-free so it can be unit tested headlessly.
//! It is exercised by the tests below and backs the cut/copy/paste UI.

use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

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
/// no NUL byte, and no characters that Windows reserves.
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
    {
        if name.contains('\\') {
            return Err(OpError::InvalidTarget(
                crate::strings::STATUS_RENAME_INVALID_SEPARATOR.to_string(),
            ));
        }
        const RESERVED: [&str; 22] = [
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
        ];
        let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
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
fn ensure_not_into_itself(src: &Path, dest_dir: &Path) -> Result<(), OpError> {
    if !src.is_dir() {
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

/// Process-wide, monotonically increasing nonce for `.partial-*` temp names.
///
/// Two concurrent copies in this process share the same PID and both start with
/// `stats.files == 0`. On a coarse clock the timestamp can be identical too, so
/// without this nonce they would pick the same temp path: one `create_new`
/// would fail with `AlreadyExists` and its error cleanup would delete the other
/// operation's in-progress partial. The nonce makes the name unique within the
/// process; the timestamp + PID keep it distinct from stale files of earlier
/// runs. Wrapping after `u64::MAX` is harmless because the clock component has
/// advanced by then.
static PARTIAL_NONCE: AtomicU64 = AtomicU64::new(0);

fn next_partial_nonce() -> u64 {
    PARTIAL_NONCE.fetch_add(1, Ordering::Relaxed)
}

/// Build a NAME_MAX-safe partial-file name. The destination name is deliberately
/// not embedded here (see [`copy_file_atomic`]); `files` is the per-operation
/// counter and `nonce` is the process-wide unique value from
/// [`next_partial_nonce`].
fn partial_temp_name(nanos: u128, pid: u32, files: u64, nonce: u64) -> String {
    format!(".partial-{nanos}-{pid}-{files}-{nonce}")
}

/// Reserve a fresh `.partial-*` sibling with `create_new`.
///
/// The candidate-name generator is injected so tests can force deterministic
/// `AlreadyExists` collisions; production passes [`partial_temp_name`]. A
/// colliding name is retried with a fresh candidate and is *never* deleted:
/// only the file this function successfully opens is returned, so another
/// operation's in-progress partial cannot be removed by a retry.
fn reserve_partial(
    parent: &Path,
    dest: &Path,
    mut make_name: impl FnMut() -> String,
) -> Result<(PathBuf, fs::File), OpError> {
    // Bound the retry loop so a directory pre-planted with many colliding names
    // cannot spin forever; the production nonce changes on every attempt, so
    // reaching the cap is only plausible under deliberate interference.
    const PARTIAL_CREATE_ATTEMPTS: usize = 32;
    let mut attempts = 0usize;
    loop {
        let candidate = parent.join(make_name());
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                attempts += 1;
                if attempts >= PARTIAL_CREATE_ATTEMPTS {
                    return Err(OpError::Io {
                        path: dest.to_path_buf(),
                        message: "一時ファイル名を確保できませんでした".to_string(),
                    });
                }
            }
            Err(error) => return Err(io_error(dest, error)),
        }
    }
}

/// FNV-1a (64-bit) offset basis and prime. Implemented with `std` only: the
/// copy loop folds the bytes it reads into a digest that verification can
/// re-check without a second read of the partial file at copy time.
const FNV1A_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv1a_update(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(FNV1A_PRIME)
    })
}

/// Digest of the bytes a copy actually read, captured in the 64 KiB copy loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ContentDigest {
    len: u64,
    hash: u64,
}

/// Digests captured during a copy, keyed by destination path so recursive
/// copies can verify every file against what was written.
type ExpectedDigests = HashMap<PathBuf, ContentDigest>;

fn digest_of_file(path: &Path, cancel: &CancelFlag) -> Result<ContentDigest, OpError> {
    #[cfg(unix)]
    let pre = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
    let mut file = fs::File::open(path).map_err(|e| io_error(path, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata().map_err(|e| io_error(path, e))?;
        if !opened.is_file() || opened.dev() != pre.dev() || opened.ino() != pre.ino() {
            return Err(OpError::InvalidTarget(format!(
                "対象が開いた後に置換されました: {}",
                path.display()
            )));
        }
    }
    let mut buffer = vec![0u8; COPY_CHUNK_SIZE];
    let mut hash = FNV1A_OFFSET;
    let mut len = 0u64;
    loop {
        if cancel.is_cancelled() {
            return Err(OpError::Cancelled);
        }
        let read = file.read(&mut buffer).map_err(|e| io_error(path, e))?;
        if read == 0 {
            break;
        }
        hash = fnv1a_update(hash, &buffer[..read]);
        len += read as u64;
    }
    Ok(ContentDigest { len, hash })
}

/// Flush data to stable storage. `sync_all`'s result is fatal: silently
/// ignoring ENOSPC/EIO would report a successful copy of data that may never
/// reach disk. The test seam lets headless tests inject that failure.
fn sync_output(output: &fs::File, dest: &Path) -> Result<(), OpError> {
    #[cfg(test)]
    if test_seams::FAIL_NEXT_SYNC.with(|flag| flag.replace(false)) {
        return Err(OpError::Io {
            path: dest.to_path_buf(),
            message: "同期の失敗を注入しました".to_string(),
        });
    }
    output.sync_all().map_err(|e| io_error(dest, e))
}

/// Copy a single file atomically: write a sibling `.partial-*` file, flush,
/// then publish it. Returns the digest of the bytes read so the caller can
/// verify the destination against them. `dest` must not exist.
fn copy_file_atomic(
    src: &Path,
    dest: &Path,
    cancel: &CancelFlag,
    stats: &mut OpStats,
    progress: &mut dyn FnMut(u64),
) -> Result<(u64, ContentDigest), OpError> {
    #[cfg(unix)]
    let metadata = fs::symlink_metadata(src).map_err(|e| io_error(src, e))?;
    let parent = dest
        .parent()
        .ok_or_else(|| OpError::InvalidTarget("コピー先の親がありません".to_string()))?;
    // O_EXCL reservation with an unpredictable name: `File::create` on a
    // predictable `.partial-*` path follows a pre-planted symlink and can
    // truncate an unrelated file (CWE-59). nanos + PID + per-operation counter
    // + process-wide nonce keep concurrent copies distinct without colliding
    // with stale temp files. The destination name is deliberately *not*
    // embedded: a legal name close to NAME_MAX would otherwise push the temp
    // name past the limit and make the copy fail with ENAMETOOLONG.
    //
    // A `create_new` collision on the temp name is retried with a fresh nonce
    // instead of being reported as a destination conflict. Crucially, the error
    // path below only removes a partial we successfully opened ourselves, so a
    // retry never deletes another operation's in-progress file.
    // Report progress relative to the bytes copied by previous files, so the
    // callback receives a monotonically increasing byte count for the whole
    // operation.
    let base_bytes = stats.bytes;

    // Open the source before reserving a temp name so a missing/unreadable
    // source leaves no partial behind at all.
    let mut input = fs::File::open(src).map_err(|e| io_error(src, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = input.metadata().map_err(|e| io_error(src, e))?;
        if !opened.is_file() || opened.dev() != metadata.dev() || opened.ino() != metadata.ino() {
            return Err(OpError::InvalidTarget(format!(
                "コピー元が開いた後に置換されました: {}",
                src.display()
            )));
        }
    }

    // The O_EXCL reservation loop lives in `reserve_partial`; the injected
    // generator keeps the timestamp / PID / counter / nonce scheme unchanged.
    let files = stats.files;
    let (partial, mut output) = reserve_partial(parent, dest, || {
        partial_temp_name(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0),
            std::process::id(),
            files,
            next_partial_nonce(),
        )
    })?;

    // Apply the source mode to the partial *before* writing content, so the
    // in-progress file never exists with umask-default (typically world-
    // readable) permissions. Failure removes the partial and aborts the copy
    // rather than publishing a file with unintended permissions.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode();
        if let Err(error) = output.set_permissions(fs::Permissions::from_mode(mode)) {
            let _ = fs::remove_file(&partial);
            return Err(io_error(dest, error));
        }
    }

    let result = (|| -> Result<(u64, ContentDigest), OpError> {
        let mut buffer = vec![0u8; COPY_CHUNK_SIZE];
        let mut total = 0u64;
        let mut hash = FNV1A_OFFSET;
        loop {
            if cancel.is_cancelled() {
                return Err(OpError::Cancelled);
            }
            let read = input.read(&mut buffer).map_err(|e| io_error(src, e))?;
            if read == 0 {
                break;
            }
            // Fold exactly the bytes we write, so verification can detect a
            // source rewrite as well as a corrupted destination (BA01).
            hash = fnv1a_update(hash, &buffer[..read]);
            output
                .write_all(&buffer[..read])
                .map_err(|e| io_error(dest, e))?;
            total += read as u64;
            progress(base_bytes + total);
        }
        output.flush().map_err(|e| io_error(dest, e))?;
        // Durability failures are reported; the error path below removes the
        // partial we created instead of claiming a successful copy (BA04).
        sync_output(&output, dest)?;
        Ok((total, ContentDigest { len: total, hash }))
    })();

    let (bytes, digest) = match result {
        Ok(pair) => pair,
        Err(err) => {
            let _ = fs::remove_file(&partial);
            return Err(err);
        }
    };

    #[cfg(unix)]
    {
        // Publish the *complete* partial with an atomic, create-new hard link.
        // EEXIST protects a pre-existing destination, and there is never a
        // 0-byte destination window: after a crash `dest` is either absent or
        // the fully written file. The temporary name is unlinked afterwards;
        // both names refer to the same inode until then (BA05).
        // On filesystems that do not support hard links (FAT32/exFAT returning
        // EPERM, or FUSE/SSHFS returning EOPNOTSUPP/ENOSYS), fall back to an
        // O_EXCL (`create_new`) reservation followed by `fs::rename`.
        let link_result = {
            #[cfg(test)]
            {
                if let Some(errno) =
                    test_seams::FORCE_HARD_LINK_ERRNO.with(|cell| cell.replace(None))
                {
                    Err(std::io::Error::from_raw_os_error(errno))
                } else {
                    fs::hard_link(&partial, dest)
                }
            }
            #[cfg(not(test))]
            {
                fs::hard_link(&partial, dest)
            }
        };
        match link_result {
            Ok(()) => {
                #[cfg(test)]
                if test_seams::CRASH_AFTER_PUBLISH.with(|flag| flag.replace(false)) {
                    // Simulated crash point: leave both links in place so the
                    // test can assert the published destination is complete.
                    return Ok((bytes, digest));
                }
                let _ = fs::remove_file(&partial);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&partial);
                return Err(OpError::AlreadyExists(dest.to_path_buf()));
            }
            Err(error) if is_hard_link_unsupported(&error) => {
                match fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(dest)
                {
                    Ok(reservation) => {
                        drop(reservation);
                        if let Err(rename_err) = fs::rename(&partial, dest) {
                            let _ = fs::remove_file(dest);
                            let _ = fs::remove_file(&partial);
                            return Err(io_error(dest, rename_err));
                        }
                    }
                    Err(reserve_err) if reserve_err.kind() == ErrorKind::AlreadyExists => {
                        let _ = fs::remove_file(&partial);
                        return Err(OpError::AlreadyExists(dest.to_path_buf()));
                    }
                    Err(reserve_err) => {
                        let _ = fs::remove_file(&partial);
                        return Err(io_error(dest, reserve_err));
                    }
                }
            }
            Err(error) => {
                let _ = fs::remove_file(&partial);
                return Err(io_error(dest, error));
            }
        }
    }

    #[cfg(not(unix))]
    {
        // Windows keeps the create_new reservation + remove-then-rename
        // sequence: `std` offers no cross-platform atomic create-if-absent
        // hard-link publish there. The O_EXCL check still prevents clobbering
        // a pre-existing destination; the residual TOCTOU window between
        // removing the reservation and renaming is platform-documented.
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest)
        {
            Ok(reservation) => {
                drop(reservation);
                #[cfg(windows)]
                let _ = fs::remove_file(dest);
                if let Err(error) = fs::rename(&partial, dest) {
                    let _ = fs::remove_file(dest);
                    let _ = fs::remove_file(&partial);
                    return Err(io_error(dest, error));
                }
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&partial);
                return Err(OpError::AlreadyExists(dest.to_path_buf()));
            }
            Err(error) => {
                let _ = fs::remove_file(&partial);
                return Err(io_error(dest, error));
            }
        }
    }

    // Preserve the Unix permission bits. The partial already received the
    // source mode at creation time; re-applying after publish is a belt-and-
    // braces assertion, and a failure removes the destination instead of
    // silently keeping unintended permissions.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode();
        if let Err(error) = fs::set_permissions(dest, fs::Permissions::from_mode(mode)) {
            let _ = fs::remove_file(dest);
            return Err(io_error(dest, error));
        }
    }

    stats.files += 1;
    stats.bytes = base_bytes + bytes;
    Ok((bytes, digest))
}

/// Returns `true` when `fs::hard_link` failed because the target filesystem
/// does not support hard links (FAT32/exFAT return `EPERM` = 1; FUSE/SSHFS/9p
/// return `EOPNOTSUPP`/`ENOTSUP`/`ENOSYS`, mapped to `ErrorKind::Unsupported`).
#[cfg(unix)]
fn is_hard_link_unsupported(error: &std::io::Error) -> bool {
    error.kind() == ErrorKind::Unsupported || error.raw_os_error() == Some(1)
}

/// Copy a symlink as a symlink (never follow it). On non-Unix platforms this
/// is unsupported for safety: following the link could copy unintended data.
fn copy_symlink(src: &Path, dest: &Path, stats: &mut OpStats) -> Result<(), OpError> {
    #[cfg(unix)]
    {
        let target = fs::read_link(src).map_err(|e| io_error(src, e))?;
        std::os::unix::fs::symlink(&target, dest).map_err(|e| io_error(dest, e))?;
        stats.files += 1;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (src, dest, stats);
        Err(OpError::Unsupported(
            "シンボリックリンクのコピーは未対応です".to_string(),
        ))
    }
}

/// Recursively copy `src` to `dest` (which must not exist yet).
///
/// `dest_created` is flipped to `true` exactly when this call successfully
/// creates its `dest`. The flag is shared by the whole recursion: recursion is
/// top-down, so a successful creation at any depth implies the root `dest` was
/// created by this operation first, making one monotone flag sufficient to key
/// the caller's failure cleanup. When the root creation loses a race to a
/// concurrent creator it fails *before* the flag is set, so cleanup leaves that
/// foreign entry untouched (see [`copy_entry`] and `move_entry`'s EXDEV path).
/// `digests` collects the copy-time content digest of every regular file so
/// verification can compare both sides against what was actually written.
fn copy_recursive(
    src: &Path,
    dest: &Path,
    cancel: &CancelFlag,
    stats: &mut OpStats,
    progress: &mut dyn FnMut(u64),
    dest_created: &mut bool,
    digests: &mut ExpectedDigests,
) -> Result<(), OpError> {
    if cancel.is_cancelled() {
        return Err(OpError::Cancelled);
    }
    let metadata = fs::symlink_metadata(src).map_err(|e| io_error(src, e))?;

    if metadata.file_type().is_symlink() {
        copy_symlink(src, dest, stats)?;
        *dest_created = true;
        return Ok(());
    }
    if metadata.is_dir() {
        // Create with owner-only permissions first so children are never
        // copied into a world-accessible directory; the source mode is
        // applied once copying completes (below).
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new()
                .mode(0o700)
                .create(dest)
                .map_err(|e| io_error(dest, e))?;
        }
        #[cfg(not(unix))]
        fs::create_dir(dest).map_err(|e| io_error(dest, e))?;
        *dest_created = true;
        stats.dirs += 1;
        let mut entries: Vec<PathBuf> = Vec::new();
        let reader = fs::read_dir(src).map_err(|e| io_error(src, e))?;
        for entry in reader {
            let entry = entry.map_err(|e| io_error(src, e))?;
            entries.push(entry.path());
        }
        entries.sort();
        for child in entries {
            let name = child.file_name().ok_or_else(|| {
                OpError::InvalidTarget("子要素の名前を取得できません".to_string())
            })?;
            copy_recursive(
                &child,
                &dest.join(name),
                cancel,
                stats,
                progress,
                dest_created,
                digests,
            )?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = metadata.permissions().mode();
            if let Err(error) = fs::set_permissions(dest, fs::Permissions::from_mode(mode)) {
                return Err(io_error(dest, error));
            }
        }
        return Ok(());
    }
    if metadata.is_file() {
        let (_, digest) = copy_file_atomic(src, dest, cancel, stats, progress)?;
        digests.insert(dest.to_path_buf(), digest);
        *dest_created = true;
        return Ok(());
    }
    Err(OpError::Unsupported(format!(
        "特殊ファイルはコピーできません: {}",
        src.display()
    )))
}

/// What a successful [`verify_transfer`] checked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VerifyStats {
    /// Number of regular files and symlinks verified.
    pub files: u64,
    /// Number of directories verified (including the root).
    pub dirs: u64,
    /// Total byte length of the verified regular files.
    pub bytes: u64,
}

fn verify_mismatch(path: &Path, what: &str) -> OpError {
    OpError::InvalidTarget(format!(
        "コピー先の{what}がコピー元と一致しません: {}",
        path.display()
    ))
}

/// A verification failure plus whether the *source* changed after the copy.
///
/// A changed source must not trigger the usual "delete the destination"
/// cleanup: `dest` still holds a complete copy of the bytes that were actually
/// read, and the user needs an explicit report instead of silently losing it.
#[derive(Debug)]
struct VerifyFailure {
    error: OpError,
    source_changed: bool,
}

impl VerifyFailure {
    fn mismatch(error: OpError) -> Self {
        Self {
            error,
            source_changed: false,
        }
    }

    fn source_changed(src: &Path, dest: &Path) -> Self {
        Self {
            error: OpError::InvalidTarget(format!(
                "コピー元がコピー中に変更されました: {} (コピー先: {})",
                src.display(),
                dest.display()
            )),
            source_changed: true,
        }
    }
}

fn verify_entry(
    src: &Path,
    dest: &Path,
    stats: &mut VerifyStats,
    cancel: &CancelFlag,
    expected: Option<&ExpectedDigests>,
) -> Result<(), VerifyFailure> {
    if cancel.is_cancelled() {
        return Err(VerifyFailure::mismatch(OpError::Cancelled));
    }
    let src_meta =
        fs::symlink_metadata(src).map_err(|e| VerifyFailure::mismatch(io_error(src, e)))?;
    let dest_meta = fs::symlink_metadata(dest).map_err(|e| match e.kind() {
        ErrorKind::NotFound => VerifyFailure::mismatch(OpError::InvalidTarget(format!(
            "コピー先が存在しません: {}",
            dest.display()
        ))),
        _ => VerifyFailure::mismatch(io_error(dest, e)),
    })?;

    let src_link = src_meta.file_type().is_symlink();
    let dest_link = dest_meta.file_type().is_symlink();
    if src_link || dest_link {
        if !src_link || !dest_link {
            return Err(VerifyFailure::mismatch(verify_mismatch(dest, "種類")));
        }
        let src_target =
            fs::read_link(src).map_err(|e| VerifyFailure::mismatch(io_error(src, e)))?;
        let dest_target =
            fs::read_link(dest).map_err(|e| VerifyFailure::mismatch(io_error(dest, e)))?;
        if src_target != dest_target {
            return Err(VerifyFailure::mismatch(verify_mismatch(dest, "リンク先")));
        }
        stats.files += 1;
        return Ok(());
    }

    if src_meta.is_dir() || dest_meta.is_dir() {
        if !src_meta.is_dir() || !dest_meta.is_dir() {
            return Err(VerifyFailure::mismatch(verify_mismatch(dest, "種類")));
        }
        let mut src_names: Vec<std::ffi::OsString> = Vec::new();
        for entry in fs::read_dir(src).map_err(|e| VerifyFailure::mismatch(io_error(src, e)))? {
            src_names.push(
                entry
                    .map_err(|e| VerifyFailure::mismatch(io_error(src, e)))?
                    .file_name(),
            );
        }
        let mut dest_names: Vec<std::ffi::OsString> = Vec::new();
        for entry in fs::read_dir(dest).map_err(|e| VerifyFailure::mismatch(io_error(dest, e)))? {
            dest_names.push(
                entry
                    .map_err(|e| VerifyFailure::mismatch(io_error(dest, e)))?
                    .file_name(),
            );
        }
        src_names.sort();
        dest_names.sort();
        if src_names != dest_names {
            return Err(VerifyFailure::mismatch(verify_mismatch(dest, "子要素")));
        }
        for name in src_names {
            verify_entry(&src.join(&name), &dest.join(&name), stats, cancel, expected)?;
        }
        stats.dirs += 1;
        return Ok(());
    }

    if src_meta.is_file() && dest_meta.is_file() {
        // Read both sides. Size-only verification accepted same-length,
        // different-content files and could not notice a source rewrite
        // during the copy (BA01). When a copy-time digest is available it is
        // the authority: a changed source is reported (and `dest` preserved),
        // while a changed destination is a regular mismatch.
        let captured = expected.and_then(|map| map.get(dest)).copied();
        let src_digest = digest_of_file(src, cancel).map_err(VerifyFailure::mismatch)?;
        let dest_digest = digest_of_file(dest, cancel).map_err(VerifyFailure::mismatch)?;
        let size_mismatch = || {
            VerifyFailure::mismatch(OpError::InvalidTarget(format!(
                "コピー先のサイズが一致しません: {} ({} != {})",
                dest.display(),
                dest_digest.len,
                src_digest.len
            )))
        };
        match captured {
            Some(expected_digest) => {
                // Check the source first: a rewrite must be reported as such
                // and must never trigger destination deletion, even when its
                // length changed.
                if src_digest != expected_digest {
                    return Err(VerifyFailure::source_changed(src, dest));
                }
                if src_digest.len != dest_digest.len {
                    return Err(size_mismatch());
                }
                if dest_digest != expected_digest {
                    return Err(VerifyFailure::mismatch(verify_mismatch(dest, "内容")));
                }
            }
            None => {
                // Standalone verification has no captured digest: compare the
                // two files directly so equal-length, different data still
                // fails verification.
                if src_digest.len != dest_digest.len {
                    return Err(size_mismatch());
                }
                if src_digest != dest_digest {
                    return Err(VerifyFailure::mismatch(verify_mismatch(dest, "内容")));
                }
            }
        }
        stats.files += 1;
        stats.bytes += src_digest.len;
        return Ok(());
    }

    Err(VerifyFailure::mismatch(verify_mismatch(dest, "種類")))
}

/// Internal verification entry point that also reports whether the source
/// changed, so callers can avoid deleting a destination the user may still
/// want to inspect.
fn verify_transfer_with_digests(
    src: &Path,
    dest: &Path,
    cancel: &CancelFlag,
    expected: Option<&ExpectedDigests>,
) -> Result<VerifyStats, VerifyFailure> {
    let mut stats = VerifyStats::default();
    verify_entry(src, dest, &mut stats, cancel, expected)?;
    Ok(stats)
}

/// Verify a completed transfer: `dest` must exist and match `src` in type,
/// symlink target, directory children and the actual file contents.
///
/// Read-only and symlink-safe (never follows links). Standalone callers have
/// no copy-time digest, so both sides are hashed and compared; [`copy_entry`]
/// uses [`verify_transfer_with_digests`] to additionally detect a source that
/// was rewritten during or after the copy.
pub fn verify_transfer(
    src: &Path,
    dest: &Path,
    cancel: &CancelFlag,
) -> Result<VerifyStats, OpError> {
    verify_transfer_with_digests(src, dest, cancel, None).map_err(|failure| failure.error)
}

/// Copy `src` into `dest_dir`, honouring `policy`. Returns counters for the
/// caller's progress/status UI. `on_progress` is called once per copied file
/// with the cumulative byte count.
pub fn copy_entry(
    src: &Path,
    dest_dir: &Path,
    policy: ConflictPolicy,
    cancel: &CancelFlag,
    mut on_progress: impl FnMut(u64),
) -> Result<OpStats, OpError> {
    let progress: &mut dyn FnMut(u64) = &mut on_progress;
    // `src.exists()` would hide EACCES behind a `false`; `require_entry`
    // preserves the OS error category while still accepting dangling symlinks.
    require_entry(src)?;
    require_directory(dest_dir, "コピー先")?;
    ensure_not_into_itself(src, dest_dir)?;

    let Some(dest) = resolve_destination(src, dest_dir, policy)? else {
        let mut stats = OpStats::default();
        stats
            .skipped
            .push(dest_dir.join(src.file_name().unwrap_or_default()));
        return Ok(stats);
    };

    let mut stats = OpStats::default();
    // Ownership-aware cleanup: only a destination this operation actually
    // created may be removed on failure. A pre-copy `dest_existed` snapshot is
    // not enough — a concurrent creator can plant `dest` *after* that check and
    // before our exclusive create, and an `AlreadyExists` error must then leave
    // the foreign entry alone. `copy_recursive` reports creation through this
    // flag instead. (A pre-existing dangling symlink is likewise never created
    // by us, so it is also preserved.)
    let mut dest_created = false;
    let mut digests = ExpectedDigests::new();
    if let Err(error) = copy_recursive(
        src,
        &dest,
        cancel,
        &mut stats,
        progress,
        &mut dest_created,
        &mut digests,
    ) {
        // `copy_recursive` may already have created `dest` (or part of its
        // tree) before failing, for example on cancellation. Clean it up just
        // like the verification-failure path below and the cross-device
        // fallback in `move_entry`, so no half-written destination remains.
        // The flag guarantees we only ever delete our own entry.
        let cleanup = if dest_created {
            remove_entry_safe(&dest)
        } else {
            Ok(())
        };
        return Err(with_cleanup_failure(error, &dest, cleanup));
    }
    #[cfg(test)]
    if let Some(hook) = test_seams::AFTER_COPY_HOOK.with(|cell| *cell.borrow()) {
        hook(src);
    }
    if let Err(failure) = verify_transfer_with_digests(src, &dest, cancel, Some(&digests)) {
        // `copy_recursive` succeeded, so `dest_created` is true and the entry is
        // ours; never leave a truncated or structurally different copy behind.
        // A source that changed during/after the copy is the exception: the
        // destination still matches the bytes actually read, so keep it and
        // report the change instead of deleting it (BA01).
        // Residual TOCTOU: a concurrent creator that swaps `dest` between the
        // copy and this cleanup could still lose its entry — `std` exposes no
        // atomic "replace only if still ours" primitive for the whole tree.
        let cleanup = if failure.source_changed {
            Ok(())
        } else {
            remove_entry_safe(&dest)
        };
        return Err(with_cleanup_failure(failure.error, &dest, cleanup));
    }
    stats.created.insert(0, dest);
    progress(stats.bytes);
    Ok(stats)
}

/// Remove `path` without following symlinks. Directories are emptied
/// recursively first; a symlink is unlinked, never traversed.
pub fn remove_entry_safe(path: &Path) -> Result<(), OpError> {
    let metadata = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
    if metadata.file_type().is_symlink() || metadata.is_file() {
        return fs::remove_file(path).map_err(|e| io_error(path, e));
    }
    if metadata.is_dir() {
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
        for entry in reader {
            let entry = entry.map_err(|e| io_error(path, e))?;
            children.push(entry.path());
        }
        children.sort();
        for child in children {
            remove_entry_safe(&child)?;
        }
        let recheck = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
        if recheck.file_type().is_symlink() || !recheck.is_dir() {
            return Err(OpError::InvalidTarget(format!(
                "削除対象が途中で置換されました: {}",
                path.display()
            )));
        }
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
    paths.iter().map(|path| total_bytes_of(path, cancel)).sum()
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
                stats.files += 1;
                continue;
            }
            if metadata.is_dir() {
                stats.dirs += 1;
                stack.push(path);
            } else if metadata.is_file() {
                stats.files += 1;
                stats.bytes += metadata.len();
            }
        }
    }
    stats
}

fn total_bytes_of(path: &Path, cancel: &CancelFlag) -> u64 {
    if cancel.is_cancelled() {
        return 0;
    }
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if metadata.file_type().is_symlink() {
        return 0;
    }
    if metadata.is_file() {
        return metadata.len();
    }
    if metadata.is_dir() {
        let Ok(reader) = fs::read_dir(path) else {
            return 0;
        };
        let mut total = 0u64;
        for entry in reader.flatten() {
            if cancel.is_cancelled() {
                break;
            }
            total += total_bytes_of(&entry.path(), cancel);
        }
        return total;
    }
    0
}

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
struct Reservation {
    path: PathBuf,
    /// True only while the entry at `path` is still the one we created and may
    /// therefore be safely removed by failure cleanup.
    owned: bool,
    /// True when the reservation is a directory (Unix directory sources).
    is_dir: bool,
}

impl Reservation {
    /// Reserve `path` exclusively. `src_is_dir` must describe the source's own
    /// file type (from `symlink_metadata`), not a symlink's target.
    fn create(path: &Path, src_is_dir: bool) -> std::io::Result<Self> {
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
    fn release_for_rename(&mut self) {
        if self.owned {
            let _ = fs::remove_file(&self.path);
            self.owned = false;
        }
    }

    /// Best-effort removal of the reservation we still own. A no-op once
    /// `owned` is false, so a concurrent creator's entry is never deleted.
    fn cleanup(&mut self) {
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
fn reserve_rename_temp(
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
    // `src.exists()` would hide EACCES behind a `false`; `require_entry`
    // preserves the OS error category while still accepting dangling symlinks.
    require_entry(src)?;
    require_directory(dest_dir, "移動先")?;
    ensure_not_into_itself(src, dest_dir)?;

    // Same-directory move is a no-op.
    if src.parent() == Some(dest_dir) {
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
            .is_some_and(|src_name| src_name.to_lowercase() == new_name.to_lowercase());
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
        temp_reservation.cleanup();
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

#[cfg(test)]
mod dir_stats_tests;
#[cfg(test)]
mod tests;
