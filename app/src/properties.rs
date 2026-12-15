use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gfe_core::model::{display_path, FsError, FsErrorKind};

use crate::modals::ModalKind;
use crate::strings::{STATUS_ACCESS_DENIED, STATUS_ERROR_PREFIX, STATUS_PATH_GONE};

/// Whether a finished properties metadata read may still be applied.
///
/// `props_serial` is bumped on every open and close, so a callback from a
/// superseded read must be discarded before it writes status, triggers a reload,
/// or (re)installs the dialog with stale content. Kept pure for a focused test.
pub(crate) fn should_apply_properties_read(current_serial: u64, read_serial: u64) -> bool {
    current_serial == read_serial
}

/// Pure predicate for `Explorer::set_active_modal`: any modal transition that
/// is not installing a Properties dialog must invalidate in-flight properties
/// metadata reads so a slow read cannot resurrect Properties and clobber the
/// newly active modal.
pub(crate) fn should_invalidate_props_read(next: Option<ModalKind>) -> bool {
    next != Some(ModalKind::Properties)
}

/// Metadata collected for the read-only properties dialog.
///
/// All fields are plain data so the blocking reads can happen on the background
/// executor and only the finished snapshot is applied on the UI thread.
#[derive(Debug)]
pub(crate) struct PropertiesSnapshot {
    pub(crate) is_symlink: bool,
    pub(crate) is_dir: bool,
    pub(crate) size: Option<u64>,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) permissions: Option<String>,
    pub(crate) symlink_target: Option<PathBuf>,
}

/// Read a file's metadata for the properties dialog.
///
/// Blocking: call from the background executor only, never from render. The
/// order and fallbacks mirror the previous inline implementation exactly.
pub(crate) fn read_properties_snapshot(path: &Path) -> Result<PropertiesSnapshot, FsError> {
    // `symlink_metadata` sees broken links too and never follows them. Keep the
    // io error so the caller can distinguish "gone" from "denied" and other
    // failures instead of always blaming a vanished path.
    let link_metadata = std::fs::symlink_metadata(path)
        .map_err(|err| FsError::from_io(path.to_path_buf(), &err))?;
    let is_symlink = link_metadata.file_type().is_symlink();
    let metadata = std::fs::metadata(path).ok().or(Some(link_metadata.clone()));
    let size = if link_metadata.is_dir() {
        None
    } else {
        metadata.as_ref().map(|metadata| metadata.len())
    };
    let modified = metadata
        .as_ref()
        .and_then(|metadata| metadata.modified().ok());
    #[cfg(unix)]
    let permissions = {
        use std::os::unix::fs::PermissionsExt;
        metadata.as_ref().map(|metadata| {
            gfe_core::model::permissions_string(metadata.permissions().mode() & 0o777)
        })
    };
    #[cfg(not(unix))]
    let permissions: Option<String> = None;
    let symlink_target = if is_symlink {
        std::fs::read_link(path).ok()
    } else {
        None
    };
    Ok(PropertiesSnapshot {
        is_symlink,
        is_dir: link_metadata.is_dir(),
        size,
        modified,
        permissions,
        symlink_target,
    })
}

/// Pure mapping from a failed properties metadata read to the UI reaction.
/// Only `NotFound` reloads the listing; a permission error and every other
/// failure keep the current view and show a distinct status.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PropertiesErrorReaction {
    PathGone,
    AccessDenied,
    Other,
}

impl PropertiesErrorReaction {
    pub(crate) fn for_error(error: &FsError) -> Self {
        match error {
            FsError::Fs { kind, .. } | FsError::FsCause { kind, .. } => match kind {
                FsErrorKind::NotFound => Self::PathGone,
                FsErrorKind::PermissionDenied => Self::AccessDenied,
                _ => Self::Other,
            },
            _ => Self::Other,
        }
    }

    /// `(status text, whether to reload)` — pure so it can be tested directly.
    pub(crate) fn apply(self, path: &Path, error: &FsError) -> (String, bool) {
        match self {
            Self::PathGone => (format!("{STATUS_PATH_GONE}: {}", display_path(path)), true),
            // R02: 共有の STATUS_ACCESS_DENIED（strings.rs）を色分類表と同じく参照する。
            Self::AccessDenied => (
                format!("{STATUS_ACCESS_DENIED}: {}", display_path(path)),
                false,
            ),
            Self::Other => (
                format!("{STATUS_ERROR_PREFIX}{}", error.message_ja()),
                false,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strings::{STATUS_ACCESS_DENIED, STATUS_ERROR_PREFIX, STATUS_PATH_GONE};
    use crate::tests::f618_temp_dir;

    #[test]
    fn stale_properties_read_is_ignored_after_close_or_reopen() {
        use should_apply_properties_read;

        // Matching serial: the read still belongs to the current dialog.
        assert!(should_apply_properties_read(7, 7));
        // A superseded read (older serial) must never apply.
        assert!(!should_apply_properties_read(7, 6));
        // Close or reopen bumps the serial: the old callback is now stale even
        // though its path might be identical.
        assert!(!should_apply_properties_read(8, 7));
        // Wrapping must not accidentally let an old serial match again.
        assert!(!should_apply_properties_read(0, u64::MAX));
    }

    #[test]
    fn properties_error_reaction_distinguishes_not_found_denied_and_other() {
        let path = PathBuf::from("/tmp/props");
        let io_error =
            |kind: std::io::ErrorKind| FsError::from_io(path.clone(), &std::io::Error::from(kind));

        let missing = io_error(std::io::ErrorKind::NotFound);
        assert_eq!(
            PropertiesErrorReaction::for_error(&missing),
            PropertiesErrorReaction::PathGone
        );
        let (status, reload) = PropertiesErrorReaction::for_error(&missing).apply(&path, &missing);
        assert!(status.contains(STATUS_PATH_GONE), "{status}");
        assert!(reload, "only a gone path may trigger a reload");

        let denied = io_error(std::io::ErrorKind::PermissionDenied);
        assert_eq!(
            PropertiesErrorReaction::for_error(&denied),
            PropertiesErrorReaction::AccessDenied
        );
        let (status, reload) = PropertiesErrorReaction::for_error(&denied).apply(&path, &denied);
        assert!(status.contains(STATUS_ACCESS_DENIED), "{status}");
        assert!(!reload, "a denied read must keep the current listing");

        let other = io_error(std::io::ErrorKind::Other);
        assert_eq!(
            PropertiesErrorReaction::for_error(&other),
            PropertiesErrorReaction::Other
        );
        let (status, reload) = PropertiesErrorReaction::for_error(&other).apply(&path, &other);
        assert!(status.contains(STATUS_ERROR_PREFIX), "{status}");
        assert!(
            !reload,
            "an unrelated io error must keep the current listing"
        );
    }

    #[test]
    fn set_active_modal_invalidates_props_read_unless_installing_properties() {
        use super::{should_invalidate_props_read, ModalKind};
        assert!(!should_invalidate_props_read(Some(ModalKind::Properties)));
        assert!(should_invalidate_props_read(None));
        assert!(should_invalidate_props_read(Some(ModalKind::Help)));
        assert!(should_invalidate_props_read(Some(ModalKind::Preview)));
        assert!(should_invalidate_props_read(Some(ModalKind::Renaming)));
        assert!(should_invalidate_props_read(Some(ModalKind::Fuzzy)));
        assert!(should_invalidate_props_read(Some(ModalKind::SettingsUi)));
    }

    #[test]
    fn properties_snapshot_reads_file_metadata() {
        let dir = f618_temp_dir("file");
        let file = dir.join("sample.txt");
        std::fs::write(&file, b"abcd").unwrap();

        let snapshot = read_properties_snapshot(&file).unwrap();
        assert!(!snapshot.is_symlink);
        assert!(!snapshot.is_dir);
        assert_eq!(snapshot.size, Some(4));
        assert!(snapshot.modified.is_some());
        assert_eq!(snapshot.symlink_target, None);
        #[cfg(unix)]
        assert!(snapshot.permissions.is_some());
        #[cfg(not(unix))]
        assert!(snapshot.permissions.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn properties_snapshot_handles_dirs_and_missing_paths() {
        let dir = f618_temp_dir("dir");
        let snapshot = read_properties_snapshot(&dir).unwrap();
        assert!(snapshot.is_dir);
        assert!(!snapshot.is_symlink);
        assert_eq!(snapshot.size, None, "directory size is computed separately");

        assert!(read_properties_snapshot(&dir.join("missing")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn properties_snapshot_follows_symlink_target_for_size() {
        use std::os::unix::fs::symlink;

        let dir = f618_temp_dir("link");
        let file = dir.join("target.txt");
        std::fs::write(&file, b"12345").unwrap();
        let link = dir.join("link.txt");
        symlink(&file, &link).unwrap();

        let snapshot = read_properties_snapshot(&link).unwrap();
        assert!(snapshot.is_symlink);
        assert!(!snapshot.is_dir);
        assert_eq!(snapshot.symlink_target, Some(file));
        assert_eq!(
            snapshot.size,
            Some(5),
            "metadata follows the symlink target"
        );

        let broken = dir.join("broken");
        symlink(dir.join("nope"), &broken).unwrap();
        let broken_snapshot = read_properties_snapshot(&broken).unwrap();
        assert!(broken_snapshot.is_symlink);
        // Broken target: `metadata()` fails, so the preserved fallback is the
        // symlink's own metadata (its len is the target path length).
        assert!(broken_snapshot.size.is_some());
        assert!(
            broken_snapshot.symlink_target.is_some(),
            "read_link works on broken links"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
