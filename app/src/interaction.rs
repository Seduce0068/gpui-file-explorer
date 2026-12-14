use std::path::{Path, PathBuf};

use gfe_core::model::Entry;

use crate::strings::STATUS_TRASH_NO_PURGE;
use crate::ViewSource;

/// Only the *second* click activates a row. GPUI reports `click_count()` as
/// `usize`; a third click must not re-open the same entry, and keyboard clicks
/// (always 1) keep their existing dispatch. Shared by the list and grid
/// renderers so the two cannot drift.
pub(crate) fn is_activation_click(click_count: usize) -> bool {
    click_count == 2
}

/// Selection modifiers to apply for a click. The activation click returns
/// `None`: its modifiers must not rewrite the selection that the first click
/// already established (Ctrl+double-click used to toggle the row off).
pub(crate) fn selection_modifiers_for_click(
    click_count: usize,
    control: bool,
    shift: bool,
) -> Option<(bool, bool)> {
    if is_activation_click(click_count) {
        None
    } else {
        Some((control, shift))
    }
}

/// Whether rows may be dragged out to the OS as real file paths. Directory and
/// Search entries carry filesystem paths; Trash ids are not real paths, so
/// dragging them out is refused. Shared by the list and grid renderers.
pub(crate) fn drag_out_enabled(view: ViewSource) -> bool {
    matches!(view, ViewSource::Directory | ViewSource::Search)
}

/// Keyboard intent while the trash view owns the key events. Permanent
/// deletion is deliberately never returned: Delete only explains the limit
/// and points at the restore shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrashKeyAction {
    Restore,
    NoPurge,
    Ignore,
}

/// Map a keystroke to a trash-view action. `Enter` (and `Ctrl+Enter`) restore;
/// `R` is an explicit restore alias; `Delete` reports that permanent deletion
/// is unsupported. Pure so the keyboard wiring can be regression-tested.
pub(crate) fn trash_key_action(key: &str, control: bool) -> TrashKeyAction {
    if control {
        return if key == "enter" {
            TrashKeyAction::Restore
        } else {
            TrashKeyAction::Ignore
        };
    }
    match key {
        "enter" | "r" => TrashKeyAction::Restore,
        "delete" => TrashKeyAction::NoPurge,
        _ => TrashKeyAction::Ignore,
    }
}

/// Status shown for Delete in the trash view: the unsupported action plus the
/// keyboard path that actually works (F6-33).
pub(crate) fn trash_delete_status() -> String {
    format!("{STATUS_TRASH_NO_PURGE}（Enter / R で元の場所へ復元）")
}

/// Common path filter for internal row drags **and** OS drops.
///
/// Order-stable. Drops the destination itself, duplicate paths, and a path
/// already covered by an ancestor (copying the ancestor covers its children).
/// A later ancestor also evicts an earlier descendant, so input order cannot
/// change the result. Pure so the multi-drop rule is regression-testable
/// without a running GPUI window.
pub(crate) fn transferable_drop_paths(paths: &[PathBuf], destination: &Path) -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for path in paths {
        if path == destination || kept.contains(path) {
            continue;
        }
        if kept.iter().any(|earlier| path.starts_with(earlier)) {
            continue;
        }
        kept.retain(|earlier| !earlier.starts_with(path));
        kept.push(path.clone());
    }
    kept
}

/// Internal row drags go through the same filter as OS drops.
pub(crate) fn internal_drop_paths(paths: &[PathBuf], destination: &Path) -> Vec<PathBuf> {
    transferable_drop_paths(paths, destination)
}

/// Decide where a pending post-creation rename may start (F6-34).
///
/// Pure so the guard can be regression-tested: the listing must be loaded and
/// idle, we must be in the directory view with no dialog already owning the
/// keyboard, and the freshly created folder must actually be visible.
pub(crate) fn pending_rename_index(
    loading: bool,
    renaming: bool,
    directory_view: bool,
    entries: &[Entry],
    path: &Path,
) -> Option<usize> {
    if loading || renaming || !directory_view {
        return None;
    }
    entries.iter().position(|entry| entry.path == path)
}
