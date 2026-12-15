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

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::*;
    use crate::ViewSource;
    use gfe_core::model::Entry;

    #[test]
    fn trash_keyboard_routes_restore_and_no_purge() {
        assert_eq!(trash_key_action("enter", false), TrashKeyAction::Restore);
        assert_eq!(trash_key_action("r", false), TrashKeyAction::Restore);
        assert_eq!(trash_key_action("enter", true), TrashKeyAction::Restore);
        assert_eq!(trash_key_action("delete", false), TrashKeyAction::NoPurge);
        assert_eq!(trash_key_action("delete", true), TrashKeyAction::Ignore);
        assert_eq!(trash_key_action("x", false), TrashKeyAction::Ignore);
        let status = trash_delete_status();
        assert!(status.contains("Enter"), "{status}");
        assert!(status.contains('R'), "{status}");
        assert!(status.contains("復元"), "{status}");
    }

    #[test]
    fn internal_drop_keeps_multi_selection_and_drops_self_and_duplicates() {
        let destination = PathBuf::from("/work/target");
        let dragged = vec![
            PathBuf::from("/work/a.txt"),
            destination.clone(),
            PathBuf::from("/work/b.txt"),
            PathBuf::from("/work/a.txt"),
        ];
        assert_eq!(
            internal_drop_paths(&dragged, &destination),
            vec![PathBuf::from("/work/a.txt"), PathBuf::from("/work/b.txt")]
        );
        assert!(internal_drop_paths(&[], &destination).is_empty());
    }

    #[test]
    fn drop_filter_removes_self_duplicates_and_nested_paths_in_either_order() {
        let destination = PathBuf::from("/work/target");
        let dragged = vec![
            destination.clone(),
            PathBuf::from("/work/tree"),
            PathBuf::from("/work/tree/a.txt"),
            PathBuf::from("/work/tree/sub/b.txt"),
            PathBuf::from("/work/tree/a.txt"),
            PathBuf::from("/work/other.txt"),
        ];
        let once = transferable_drop_paths(&dragged, &destination);
        assert_eq!(
            once,
            vec![
                PathBuf::from("/work/tree"),
                PathBuf::from("/work/other.txt")
            ]
        );
        let reversed = vec![
            PathBuf::from("/work/tree/sub/b.txt"),
            PathBuf::from("/work/tree"),
        ];
        assert_eq!(
            transferable_drop_paths(&reversed, &destination),
            vec![PathBuf::from("/work/tree")]
        );
        assert!(transferable_drop_paths(&[], &destination).is_empty());
        // BE06: 内部ドラッグは internal_drop_paths → drop_external_into で
        // フィルタが二重に適用される。冪等でなければ別の結果になる。
        assert_eq!(
            transferable_drop_paths(&once, &destination),
            once,
            "the shared drop filter must be idempotent: filter(filter(x)) == filter(x)"
        );
    }

    #[test]
    fn pending_rename_waits_for_a_visible_loaded_row() {
        let entries = vec![
            Entry {
                name: OsString::from("a.txt"),
                name_text: "a.txt".to_string(),
                sort_key: "a.txt".to_string(),
                path: PathBuf::from("/work/a.txt"),
                is_dir: false,
                is_file: false,
                is_symlink: false,
                size: 1,
                modified: None,
            },
            Entry {
                name: OsString::from("新しいフォルダ"),
                name_text: "新しいフォルダ".to_string(),
                sort_key: "新しいフォルダ".to_string(),
                path: PathBuf::from("/work/新しいフォルダ"),
                is_dir: true,
                is_file: false,
                is_symlink: false,
                size: 0,
                modified: None,
            },
        ];
        let target = &entries[1].path;
        assert_eq!(
            pending_rename_index(false, false, true, &entries, target),
            Some(1)
        );
        // Do not steal the keyboard while loading or while another dialog is
        // open, and never rename from a non-directory view.
        assert_eq!(
            pending_rename_index(true, false, true, &entries, target),
            None
        );
        assert_eq!(
            pending_rename_index(false, true, true, &entries, target),
            None
        );
        assert_eq!(
            pending_rename_index(false, false, false, &entries, target),
            None
        );
        assert_eq!(
            pending_rename_index(false, false, true, &entries, &PathBuf::from("/work/gone")),
            None
        );
    }

    #[test]
    fn only_the_second_click_activates_and_it_skips_selection_modifiers() {
        // 1 / 2 / 3 clicks × modifier present/absent (plus 0 and 4 guards).
        for click_count in [0, 1, 2, 3, 4] {
            for (control, shift) in [(false, false), (true, false), (false, true), (true, true)] {
                let activation = is_activation_click(click_count);
                let modifiers = selection_modifiers_for_click(click_count, control, shift);
                assert_eq!(activation, click_count == 2);
                if click_count == 2 {
                    assert_eq!(
                        modifiers, None,
                        "the activation click must not rewrite the selection"
                    );
                } else {
                    assert_eq!(modifiers, Some((control, shift)));
                }
            }
        }
    }

    #[test]
    fn drag_out_covers_directory_and_search_but_not_trash() {
        assert!(drag_out_enabled(ViewSource::Directory));
        assert!(drag_out_enabled(ViewSource::Search));
        assert!(!drag_out_enabled(ViewSource::Trash));
    }
}
