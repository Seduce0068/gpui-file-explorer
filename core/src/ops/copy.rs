// SPDX-License-Identifier: AGPL-3.0-or-later
//! Atomic file/directory copy and post-transfer verification primitives.

use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(test)]
use super::test_seams;
use super::{
    ensure_not_into_itself, io_error, remove_entry_safe, require_directory, require_entry,
    resolve_destination, with_cleanup_failure, CancelFlag, ConflictPolicy, OpError, OpStats,
    COPY_CHUNK_SIZE,
};

/// Two concurrent copies in this process share the same PID and both start with
/// `stats.files == 0`. On a coarse clock the timestamp can be identical too, so
/// without this nonce they would pick the same temp path: one `create_new`
/// would fail with `AlreadyExists` and its error cleanup would delete the other
/// operation's in-progress partial. The nonce makes the name unique within the
/// process; the timestamp + PID keep it distinct from stale files of earlier
/// runs. Wrapping after `u64::MAX` is harmless because the clock component has
/// advanced by then.
static PARTIAL_NONCE: AtomicU64 = AtomicU64::new(0);

pub(super) fn next_partial_nonce() -> u64 {
    PARTIAL_NONCE.fetch_add(1, Ordering::Relaxed)
}

/// Build a NAME_MAX-safe partial-file name. The destination name is deliberately
/// not embedded here (see [`copy_file_atomic`]); `files` is the per-operation
/// counter and `nonce` is the process-wide unique value from
/// [`next_partial_nonce`].
pub(super) fn partial_temp_name(nanos: u128, pid: u32, files: u64, nonce: u64) -> String {
    format!(".partial-{nanos}-{pid}-{files}-{nonce}")
}

/// Reserve a fresh `.partial-*` sibling with `create_new`.
///
/// The candidate-name generator is injected so tests can force deterministic
/// `AlreadyExists` collisions; production passes [`partial_temp_name`]. A
/// colliding name is retried with a fresh candidate and is *never* deleted:
/// only the file this function successfully opens is returned, so another
/// operation's in-progress partial cannot be removed by a retry.
pub(super) fn reserve_partial(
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
pub(super) const FNV1A_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_PRIME: u64 = 0x0000_0100_0000_01b3;

pub(super) fn fnv1a_update(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(FNV1A_PRIME)
    })
}

/// Digest of the bytes a copy actually read, captured in the 64 KiB copy loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ContentDigest {
    len: u64,
    hash: u64,
}

/// Digests captured during a copy, keyed by destination path so recursive
/// copies can verify every file against what was written.
pub(super) type ExpectedDigests = HashMap<PathBuf, ContentDigest>;

fn open_regular_nofollow(path: &Path) -> std::io::Result<fs::File> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
    }
    #[cfg(not(unix))]
    {
        fs::File::open(path)
    }
}

fn digest_of_file(path: &Path, cancel: &CancelFlag) -> Result<ContentDigest, OpError> {
    #[cfg(unix)]
    let pre = fs::symlink_metadata(path).map_err(|e| io_error(path, e))?;
    let mut file = open_regular_nofollow(path).map_err(|e| io_error(path, e))?;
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
pub(super) fn copy_file_atomic(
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
    let mut input = open_regular_nofollow(src).map_err(|e| io_error(src, e))?;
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
pub(super) fn copy_recursive(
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
pub(super) struct VerifyFailure {
    pub(super) error: OpError,
    pub(super) source_changed: bool,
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
pub(super) fn verify_transfer_with_digests(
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
/// uses `verify_transfer_with_digests` to additionally detect a source that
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

#[cfg(all(test, unix))]
mod nofollow_tests {
    use super::*;

    #[test]
    fn open_regular_nofollow_refuses_symlinks() {
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-copy-nofollow-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let real = dir.join("real.txt");
        fs::write(&real, b"hello").unwrap();
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        assert!(open_regular_nofollow(&real).is_ok());
        assert!(open_regular_nofollow(&link).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
