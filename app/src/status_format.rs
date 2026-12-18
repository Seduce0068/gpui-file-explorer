// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pure status-bar, row-label, and error-formatting helpers.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gfe_core::model::{display_path, human_age_at, human_size, Entry};

use crate::strings::{
    LOAD_ERROR_NOT_FOUND_DISPLAY, LOAD_ERROR_PERMISSION_DISPLAY, SEARCH_SOURCE_LABEL_PREFIX,
    STATUS_ACCESS_DENIED, STATUS_ERROR_PREFIX, STATUS_PATH_GONE, STATUS_PRIORITY,
    STATUS_REDO_FAILED, STATUS_TRASH_ALL_FAILED, STATUS_TRASH_LOAD_FAILED_PREFIX,
    STATUS_UNDO_EXISTS_SUFFIX, STATUS_UNDO_FAILED, STATUS_UNDO_MISSING_SUFFIX,
};
use crate::ViewSource;

/// Secondary right-side status-bar slots in descending priority (U-10).
/// The watch slot is last because `STATUS_PRIORITY` lists "監視状態" last;
/// it is therefore the first slot dropped on a narrow bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecondarySlot {
    HiddenCount,
    UndoCount,
    Version,
    Watch,
}

pub(crate) const SECONDARY_SLOT_PRIORITY: &[SecondarySlot] = &[
    SecondarySlot::HiddenCount,
    SecondarySlot::UndoCount,
    SecondarySlot::Version,
    SecondarySlot::Watch,
];

/// Characters of primary status text tolerated per `STATUS_PRIORITY` tier
/// before one secondary slot is hidden.
pub(crate) const STATUS_CHAR_BUDGET_PER_TIER: usize = 16;

/// Pure width approximation: return the secondary slots that still fit beside
/// `status`. The budget scales with `STATUS_PRIORITY.len()`; every extra tier
/// of status text hides the lowest-priority remaining slot first.
pub(crate) fn visible_secondary_slots(status: &str) -> &'static [SecondarySlot] {
    let budget = STATUS_CHAR_BUDGET_PER_TIER * STATUS_PRIORITY.len();
    let over = status.chars().count().saturating_sub(budget) / STATUS_CHAR_BUDGET_PER_TIER;
    let hide = over.min(SECONDARY_SLOT_PRIORITY.len());
    &SECONDARY_SLOT_PRIORITY[..SECONDARY_SLOT_PRIORITY.len() - hide]
}

/// U-22: join several startup notices with a visible separator so none of them
/// is silently replaced by a later assignment to `status`.
pub(crate) fn join_status_notices(notices: &[String]) -> String {
    notices.join(" / ")
}

/// Status-bar text for the current selection (U-11).
///
/// `detail` is the already-formatted text for the single selected entry,
/// without a prefix. `implicit` is true when that entry was auto-selected by a
/// load/reload (the keyboard needs a target) rather than picked by the user:
/// the entry is still a real, actionable selection, but the bar shows
/// "カーソル:" instead of claiming a user-made "選択:".
pub(crate) fn selection_status_text(
    selection_count: usize,
    detail: Option<&str>,
    implicit: bool,
) -> String {
    match selection_count {
        0 => "選択なし".to_string(),
        1 => {
            let Some(detail) = detail.filter(|text| !text.is_empty()) else {
                return "選択なし".to_string();
            };
            if implicit {
                format!("カーソル: {detail}")
            } else {
                format!("選択: {detail}")
            }
        }
        count => format!("{count} 件選択"),
    }
}

/// Format folder/file breakdown and total file size for a multi-item selection
/// (Windows Explorer / Dolphin / Double Commander / Files style).
pub(crate) fn format_multi_selection_summary<'a>(
    entries: impl IntoIterator<Item = &'a Entry>,
) -> Option<String> {
    let mut dirs: usize = 0;
    let mut files: usize = 0;
    let mut total_bytes: u64 = 0;
    for entry in entries {
        if entry.is_dir {
            dirs += 1;
        } else {
            files += 1;
            total_bytes = total_bytes.saturating_add(entry.size);
        }
    }
    match (dirs, files) {
        (0, 0) => None,
        (d, 0) => Some(format!("フォルダ {d}")),
        (0, _) => Some(format!("合計 {}", human_size(total_bytes))),
        (d, f) => Some(format!(
            "フォルダ {d} / ファイル {f}・合計 {}",
            human_size(total_bytes)
        )),
    }
}

/// Status-bar selection label enriched with an optional multi-selection
/// size/kind breakdown while preserving [`selection_status_text`] for 0 or 1
/// selected entries.
pub(crate) fn format_selection_status(
    selection_count: usize,
    single_detail: Option<&str>,
    multi_summary: Option<&str>,
    implicit: bool,
) -> String {
    if selection_count >= 2 {
        if let Some(summary) = multi_summary.filter(|text| !text.is_empty()) {
            return format!("{selection_count} 件選択（{summary}）");
        }
    }
    selection_status_text(selection_count, single_detail, implicit)
}

/// Expression in the status bar (relaxed English/Japanese)
pub(crate) fn format_selected(entry: &Entry) -> String {
    format_selected_at(entry, SystemTime::now())
}

/// Pure variant of [`format_selected`] with a caller-supplied clock, so the
/// exact separator order and the relative age can be pinned without depending
/// on wall-clock time (BP02).
pub(crate) fn format_selected_at(entry: &Entry, now: SystemTime) -> String {
    if entry.is_dir {
        format!("{}（フォルダ）", entry.name_text)
    } else {
        format!(
            "{}（{} / {}）",
            entry.name_text,
            human_size(entry.size),
            human_age_at(entry.modified, now)
        )
    }
}

/// Name shown for a row. Search results show their path relative to the
/// search root so duplicates in different folders are distinguishable.
/// For multi-root searches, fall back to another matching root or the full path.
pub(crate) fn display_name_for(
    entry: &Entry,
    view: ViewSource,
    root: &Path,
    search_roots: &[PathBuf],
) -> String {
    if view == ViewSource::Search {
        if let Ok(relative) = entry.path.strip_prefix(root) {
            // BF19: a root path itself strips to "", which rendered as a blank
            // row label. The entry's own name is the meaningful fallback.
            return if relative.as_os_str().is_empty() {
                entry.name_text.clone()
            } else {
                relative.display().to_string()
            };
        }
        let mut best: Option<String> = None;
        for search_root in search_roots {
            if let Ok(relative) = entry.path.strip_prefix(search_root) {
                let text = if relative.as_os_str().is_empty() {
                    entry.name_text.clone()
                } else {
                    relative.display().to_string()
                };
                if best
                    .as_ref()
                    .is_none_or(|current| text.len() < current.len())
                {
                    best = Some(text);
                }
            }
        }
        if let Some(relative) = best {
            return relative;
        }
        return entry.path.display().to_string();
    }
    entry.name_text.clone()
}

/// R2-UX: origin label of a search result, derived from the walked roots.
/// The most specific matching ancestor wins so overlapping roots (for example
/// `/data` and `/data/shared`) cannot mislabel a result. `None` means the entry
/// came from outside the walked roots, in which case no badge is rendered.
pub(crate) fn source_label_for(entry: &Entry, active_roots: &[PathBuf]) -> Option<String> {
    let mut best: Option<&PathBuf> = None;
    for root in active_roots {
        if entry.path.strip_prefix(root).is_err() {
            continue;
        }
        if best.is_none_or(|current| root.components().count() > current.components().count()) {
            best = Some(root);
        }
    }
    best.map(|root| {
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| display_path(root));
        format!("{SEARCH_SOURCE_LABEL_PREFIX}{name}")
    })
}

/// Missing-target refusal for a rename redo, symmetric to
/// [`undo_missing_status`] but classified as a redo failure. Keeping it pure
/// lets the pre-flight wording (and its red colour) be regression-tested
/// without a live GPUI `Context`.
pub(crate) fn redo_missing_status(path: &Path) -> String {
    format!(
        "{STATUS_REDO_FAILED}: {}{STATUS_UNDO_MISSING_SUFFIX}",
        display_path(path)
    )
}

/// Existing-target refusal for a rename redo, symmetric to
/// [`redo_missing_status`] and [`undo_exists_status`].
pub(crate) fn redo_exists_status(path: &Path) -> String {
    format!(
        "{STATUS_REDO_FAILED}: {}{STATUS_UNDO_EXISTS_SUFFIX}",
        display_path(path)
    )
}

/// Error text for a failed trash listing (U06). Kept pure so the wording and
/// its red colour classification can be regression-tested.
pub(crate) fn trash_load_error_status(error: &str) -> String {
    format!("{STATUS_ERROR_PREFIX}{STATUS_TRASH_LOAD_FAILED_PREFIX}{error}")
}

/// Display text of a load error: add the shared error prefix exactly once
/// (U06). Some load errors already carry it at their source (the trash path),
/// so a blind `format!` at the render site would print "エラー: エラー: …".
pub(crate) fn load_error_display_text(error: &str) -> String {
    if error.starts_with(STATUS_ERROR_PREFIX) {
        error.to_string()
    } else {
        format!("{STATUS_ERROR_PREFIX}{error}")
    }
}

/// DESIGN §6.4: 一覧中央の overlay でのみエラー文言を規定語へ寄せる。
///
/// 通知（status bar）は `FsError::message_ja()` の「見つかりません」/
/// 「アクセスが拒否されました」を維持し、ここでは「削除されました」/
/// 「アクセスできません」へ置き換える。曖昧な文言や未知のエラーはそのまま
/// 表示し、接頭辞が二重にならないよう `load_error_display_text` を通す。
pub(crate) fn load_error_overlay_text(error: &str) -> String {
    let text = load_error_display_text(error);
    if text.contains("アクセスが拒否されました") {
        text.replace("アクセスが拒否されました", LOAD_ERROR_PERMISSION_DISPLAY)
    } else if text.contains("見つかりません") {
        text.replace("見つかりません", LOAD_ERROR_NOT_FOUND_DISPLAY)
    } else {
        text
    }
}

/// Compose the missing-target undo refusal so its wording and red colour can
/// be regression-tested without a live GPUI `Context`.
pub(crate) fn undo_missing_status(path: &Path) -> String {
    format!(
        "{STATUS_UNDO_FAILED}: {}{STATUS_UNDO_MISSING_SUFFIX}",
        display_path(path)
    )
}

/// Compose the existing-target undo refusal. Symmetric to
/// [`undo_missing_status`]: the wording and red colour are regression-tested
/// without a live GPUI `Context`, and the rename undo site shares this helper.
pub(crate) fn undo_exists_status(path: &Path) -> String {
    format!(
        "{STATUS_UNDO_FAILED}: {}{STATUS_UNDO_EXISTS_SUFFIX}",
        display_path(path)
    )
}

/// Label for a tab: the directory's last component, or "ルート" for `/`.
pub(crate) fn tab_label(path: &Path) -> String {
    if path == Path::new("/") {
        return "ルート".to_string();
    }
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| display_path(path))
}

/// Version text shown at the right edge of the status bar.
pub(crate) fn version_label() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

/// Format a pre-flight `open_path` / `reveal` I/O error for the status bar.
pub(crate) fn format_open_path_error(path: &Path, error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => format!("{STATUS_PATH_GONE}: {}", display_path(path)),
        std::io::ErrorKind::PermissionDenied => {
            format!("{STATUS_ACCESS_DENIED}: {}", display_path(path))
        }
        _ => format!("{STATUS_ERROR_PREFIX}{}: {error}", display_path(path)),
    }
}

/// Format the all-failed trash status message including `failures.len()` (#46).
pub(crate) fn format_trash_all_failed_message(failures: &[(PathBuf, String)]) -> String {
    let count = failures.len();
    let detail = failures
        .first()
        .map(|(_, message)| message.as_str())
        .unwrap_or_default();
    if detail.is_empty() {
        format!("{STATUS_TRASH_ALL_FAILED}（{count} 件失敗）")
    } else {
        format!("{STATUS_TRASH_ALL_FAILED}（{count} 件失敗）: {detail}")
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::palette::{status_color, C_RED};
    use crate::strings::{
        STATUS_ACCESS_DENIED, STATUS_ERROR_PREFIX, STATUS_PATH_GONE, STATUS_PRIORITY,
    };
    use std::ffi::OsString;
    use std::time::Duration;

    #[test]
    fn status_priority_anchors_secondary_slot_order() {
        assert_eq!(STATUS_PRIORITY.last(), Some(&"監視状態"));
        // BP01: len/last only pinned the ends — a swapped middle pair kept the
        // test green while changing the hide order. Fix the full literal order.
        assert_eq!(
            SECONDARY_SLOT_PRIORITY,
            &[
                SecondarySlot::HiddenCount,
                SecondarySlot::UndoCount,
                SecondarySlot::Version,
                SecondarySlot::Watch,
            ]
        );
    }

    #[test]
    fn visible_secondary_slots_hide_lowest_priority_first() {
        let budget = STATUS_CHAR_BUDGET_PER_TIER * STATUS_PRIORITY.len();
        assert_eq!(visible_secondary_slots(""), SECONDARY_SLOT_PRIORITY);
        let short_status = "a".repeat(budget - 1);
        assert_eq!(
            visible_secondary_slots(&short_status),
            SECONDARY_SLOT_PRIORITY
        );

        // Each extra full tier of status text hides one slot: 96/112/128/144 chars.
        let at_budget = "a".repeat(budget);
        assert_eq!(visible_secondary_slots(&at_budget), SECONDARY_SLOT_PRIORITY);
        let one = "a".repeat(budget + STATUS_CHAR_BUDGET_PER_TIER);
        assert_eq!(visible_secondary_slots(&one), &SECONDARY_SLOT_PRIORITY[..3]);
        let two = "a".repeat(budget + STATUS_CHAR_BUDGET_PER_TIER * 2);
        assert_eq!(visible_secondary_slots(&two), &SECONDARY_SLOT_PRIORITY[..2]);
        let three = "a".repeat(budget + STATUS_CHAR_BUDGET_PER_TIER * 3);
        assert_eq!(
            visible_secondary_slots(&three),
            &SECONDARY_SLOT_PRIORITY[..1]
        );
        let all = "a".repeat(budget + STATUS_CHAR_BUDGET_PER_TIER * 4);
        assert!(visible_secondary_slots(&all).is_empty());
        // Never panic or wrap even for a pathologically long status.
        let huge = "a".repeat(budget + 10_000);
        assert!(visible_secondary_slots(&huge).is_empty());
    }

    #[test]
    fn join_status_notices_keeps_every_startup_message() {
        let notices = vec![
            "設定を保存できませんでした".to_string(),
            "設定を読み取り専用で開きました: 理由".to_string(),
            "エラー: 起動ディレクトリを開けませんでした".to_string(),
        ];
        assert_eq!(
            join_status_notices(&notices),
            "設定を保存できませんでした / 設定を読み取り専用で開きました: 理由 / エラー: 起動ディレクトリを開けませんでした"
        );
        assert_eq!(join_status_notices(&[]), "");
        let single = vec!["唯一の通知".to_string()];
        assert_eq!(join_status_notices(&single), "唯一の通知");
    }

    #[test]
    fn tab_label_uses_last_component_or_root() {
        use std::path::Path;
        assert_eq!(tab_label(Path::new("/")), "ルート");
        assert_eq!(tab_label(Path::new("/home/testuser")), "testuser");
        assert_eq!(tab_label(Path::new("relative/dir")), "dir");
        // AE06: `.` / `..` have no `file_name()`, so the previously untested
        // fallback must keep the literal path via `display_path` instead of
        // yielding an empty tab label.
        assert_eq!(tab_label(Path::new(".")), ".");
        assert_eq!(tab_label(Path::new("..")), "..");
    }

    #[test]
    fn selection_status_text_distinguishes_cursor_from_selection() {
        use selection_status_text;

        // U-11: with no selection the cursor must not be reported as a choice.
        for implicit in [true, false] {
            assert_eq!(
                selection_status_text(0, Some("first.txt（フォルダ）"), implicit),
                "選択なし"
            );
        }

        // A load/reload auto-target is shown as a cursor, not a user pick.
        assert_eq!(
            selection_status_text(1, Some("__pycache__（フォルダ）"), true),
            "カーソル: __pycache__（フォルダ）"
        );
        // An explicit click / keyboard selection keeps the "選択" label.
        assert_eq!(
            selection_status_text(1, Some("first.txt（フォルダ）"), false),
            "選択: first.txt（フォルダ）"
        );

        // Missing or empty detail never claims a selection.
        assert_eq!(selection_status_text(1, None, true), "選択なし");
        assert_eq!(selection_status_text(1, None, false), "選択なし");
        assert_eq!(selection_status_text(1, Some(""), false), "選択なし");

        // Multi-selection count is independent of the implicit flag.
        for implicit in [true, false] {
            assert_eq!(
                selection_status_text(3, Some("first.txt（フォルダ）"), implicit),
                "3 件選択"
            );
        }
    }

    #[test]
    fn implicit_selection_only_changes_the_single_entry_label() {
        use selection_status_text;

        // Dogfooding regression: a fresh load auto-selects the first row and
        // must report it as a cursor, never as a user selection.
        let detail = Some("__pycache__（フォルダ）");
        assert_eq!(
            selection_status_text(1, detail, true),
            "カーソル: __pycache__（フォルダ）"
        );
        assert_eq!(
            selection_status_text(1, detail, false),
            "選択: __pycache__（フォルダ）"
        );

        // Operations still use `selection.len()`; an implicit path remains a
        // real selection internally, so only the 1-entry text differs.
        assert_eq!(selection_status_text(2, detail, true), "2 件選択");
        assert_eq!(selection_status_text(2, detail, false), "2 件選択");
    }

    #[test]
    fn display_name_for_search_prefers_matching_roots_then_full_path() {
        use super::{display_name_for, source_label_for, ViewSource};
        use crate::model::Entry;
        use std::ffi::OsString;

        let cwd = PathBuf::from("/work/project");
        let other_root = PathBuf::from("/data/shared");
        let roots = vec![cwd.clone(), other_root.clone()];

        let in_cwd = Entry {
            name: OsString::from("main.rs"),
            name_text: "main.rs".to_string(),
            sort_key: "main.rs".to_lowercase(),
            path: PathBuf::from("/work/project/src/main.rs"),
            is_dir: false,
            is_file: false,
            is_symlink: false,
            size: 1,
            modified: None,
        };
        assert_eq!(
            display_name_for(&in_cwd, ViewSource::Search, &cwd, &roots),
            "src/main.rs"
        );

        let in_other_root = Entry {
            name: OsString::from("notes.txt"),
            name_text: "notes.txt".to_string(),
            sort_key: "notes.txt".to_lowercase(),
            path: PathBuf::from("/data/shared/docs/notes.txt"),
            is_dir: false,
            is_file: false,
            is_symlink: false,
            size: 1,
            modified: None,
        };
        assert_eq!(
            display_name_for(&in_other_root, ViewSource::Search, &cwd, &roots),
            "docs/notes.txt"
        );

        let outside = Entry {
            name: OsString::from("outside.txt"),
            name_text: "outside.txt".to_string(),
            sort_key: "outside.txt".to_lowercase(),
            path: PathBuf::from("/elsewhere/outside.txt"),
            is_dir: false,
            is_file: false,
            is_symlink: false,
            size: 1,
            modified: None,
        };
        assert_eq!(
            display_name_for(&outside, ViewSource::Search, &cwd, &roots),
            "/elsewhere/outside.txt"
        );

        let nested_parent = PathBuf::from("/data");
        let nested_child = PathBuf::from("/data/shared");
        let nested_roots = vec![cwd.clone(), nested_parent.clone(), nested_child.clone()];
        assert_eq!(
            display_name_for(&in_other_root, ViewSource::Search, &cwd, &nested_roots),
            "docs/notes.txt"
        );

        // AC05: the "keep current best when a later root is longer" branch.
        // With roots in short→long order the first relative name is already
        // the shortest, so the later (longer) relative name must not replace it.
        let short_first_roots = vec![nested_child, nested_parent];
        assert_eq!(
            display_name_for(&in_other_root, ViewSource::Search, &cwd, &short_first_roots),
            "docs/notes.txt"
        );

        // R2-UX: two roots holding a file with the same name. The relative
        // paths can still be identical, so the walked-root badge is what
        // actually tells the two search results apart.
        let make_same = |path: PathBuf| Entry {
            name: OsString::from("README.md"),
            name_text: "README.md".to_string(),
            sort_key: "readme.md".to_string(),
            path,
            is_dir: false,
            is_file: false,
            is_symlink: false,
            size: 1,
            modified: None,
        };
        let first = make_same(PathBuf::from("/work/project/docs/README.md"));
        let second = make_same(PathBuf::from("/data/shared/docs/README.md"));
        assert_eq!(
            display_name_for(&first, ViewSource::Search, &cwd, &roots),
            "docs/README.md"
        );
        assert_eq!(
            display_name_for(&second, ViewSource::Search, &cwd, &roots),
            "docs/README.md"
        );
        assert_eq!(
            source_label_for(&first, &roots),
            Some("出典: project".to_string())
        );
        assert_eq!(
            source_label_for(&second, &roots),
            Some("出典: shared".to_string())
        );

        assert_eq!(
            display_name_for(&in_other_root, ViewSource::Directory, &cwd, &roots),
            "notes.txt"
        );
    }

    #[test]
    fn source_label_for_uses_the_most_specific_walked_root() {
        use crate::model::Entry;
        use crate::search_summary::{walked_search_roots, SearchRunStats};
        use std::ffi::OsString;

        let outer = PathBuf::from("/data");
        let inner = PathBuf::from("/data/shared");
        let other = PathBuf::from("/work/project");
        let roots = vec![outer.clone(), inner.clone(), other.clone()];
        let make = |path: PathBuf| Entry {
            name: OsString::from("notes.txt"),
            name_text: "notes.txt".to_string(),
            sort_key: "notes.txt".to_string(),
            path,
            is_dir: false,
            is_file: false,
            is_symlink: false,
            size: 1,
            modified: None,
        };
        let in_inner = make(PathBuf::from("/data/shared/docs/notes.txt"));
        // The inner root is the actual origin even though the outer one also
        // matches via strip_prefix.
        assert_eq!(
            source_label_for(&in_inner, &roots),
            Some("出典: shared".to_string())
        );
        assert_eq!(
            source_label_for(&in_inner, &[outer.clone(), other.clone()]),
            Some("出典: data".to_string())
        );
        assert_eq!(
            source_label_for(&make(PathBuf::from("/elsewhere/notes.txt")), &roots),
            None
        );
        // BH17: only roots the walk entered are eligible as origins.
        let walked = walked_search_roots(
            &roots,
            SearchRunStats {
                walked_roots: 2,
                ..Default::default()
            },
        );
        assert_eq!(walked, &roots[..2]);
        assert_eq!(
            source_label_for(&make(PathBuf::from("/work/project/notes.txt")), walked),
            None
        );
    }

    #[test]
    fn display_name_for_root_path_falls_back_to_entry_name() {
        // BF19: stripping a root from itself yields "", which used to render
        // a blank label for a directory that matched the query.
        use super::{display_name_for, ViewSource};
        use crate::model::Entry;
        use std::ffi::OsString;
        use std::path::PathBuf;

        let root = PathBuf::from("/work/project");
        let other_root = PathBuf::from("/data/other");
        let make = |path: PathBuf, name: &str| Entry {
            name: OsString::from(name),
            name_text: name.to_string(),
            sort_key: name.to_lowercase(),
            path,
            is_dir: true,
            is_file: false,
            is_symlink: false,
            size: 0,
            modified: None,
        };

        assert_eq!(
            display_name_for(
                &make(root.clone(), "project"),
                ViewSource::Search,
                &root,
                &[root.clone(), other_root.clone()]
            ),
            "project"
        );
        assert_eq!(
            display_name_for(
                &make(other_root.clone(), "other"),
                ViewSource::Search,
                &root,
                &[root.clone(), other_root]
            ),
            "other"
        );
    }

    #[test]
    fn version_label_matches_cargo_version() {
        let label = version_label();
        assert!(label.starts_with('v'));
        assert_eq!(&label[1..], env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn trash_load_error_is_prefixed_once_and_red() {
        // U06 / X04: ゴミ箱読み込み失敗は strings.rs の接頭辞付きで組み立てられ、
        // ステータスバー描画側での二重付与も起きない。
        let error = trash_load_error_status("permission denied");
        assert_eq!(
            error,
            format!("{STATUS_ERROR_PREFIX}{STATUS_TRASH_LOAD_FAILED_PREFIX}permission denied")
        );
        assert_eq!(status_color(&error), C_RED, "{error}");

        let plain = "読み込み失敗";
        assert_eq!(
            load_error_display_text(plain),
            format!("{STATUS_ERROR_PREFIX}{plain}")
        );
        assert_eq!(load_error_display_text(&error), error);
        let doubled = format!("{STATUS_ERROR_PREFIX}{STATUS_ERROR_PREFIX}");
        assert!(!load_error_display_text(&error).starts_with(&doubled));
    }

    #[test]
    fn undo_missing_status_keeps_wording_and_is_red() {
        // U07 / X08: 接尾辞は strings.rs の共有定数経由で組み立てられ、赤に分類される。
        assert!(STATUS_UNDO_MISSING_SUFFIX.contains("存在しません"));
        let status = undo_missing_status(std::path::Path::new("/tmp/current"));
        assert_eq!(
            status,
            format!("{STATUS_UNDO_FAILED}: /tmp/current{STATUS_UNDO_MISSING_SUFFIX}")
        );
        assert!(status.contains(STATUS_UNDO_FAILED), "{status}");
        assert_eq!(status_color(&status), C_RED, "{status}");
    }

    #[test]
    fn trash_all_failed_message_includes_failure_count_and_error_classification() {
        let failures = vec![
            (PathBuf::from("/tmp/a.txt"), "permission denied".to_string()),
            (PathBuf::from("/tmp/b.txt"), "busy".to_string()),
        ];
        let message = format_trash_all_failed_message(&failures);
        assert!(
            message.contains("2 件失敗"),
            "missing failure count: {message}"
        );
        assert!(
            message.contains("permission denied"),
            "missing detail: {message}"
        );
        assert_eq!(status_color(&message), C_RED);

        let empty_detail = vec![(PathBuf::from("/tmp/c.txt"), String::new())];
        let no_detail = format_trash_all_failed_message(&empty_detail);
        assert!(no_detail.contains("1 件失敗"), "missing count: {no_detail}");
        assert_eq!(status_color(&no_detail), C_RED);
    }

    #[test]
    fn open_path_error_formatting_classifies_not_found_and_permission_denied() {
        let path = Path::new("/tmp/secret.txt");
        let not_found = std::io::Error::new(std::io::ErrorKind::NotFound, "missing");
        let msg_nf = format_open_path_error(path, &not_found);
        assert!(msg_nf.contains(STATUS_PATH_GONE));
        assert_eq!(status_color(&msg_nf), C_RED);

        let denied = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
        let msg_pd = format_open_path_error(path, &denied);
        assert!(msg_pd.contains(STATUS_ACCESS_DENIED));
        assert_eq!(status_color(&msg_pd), C_RED);
    }

    #[test]
    fn format_selected_covers_dirs_and_files() {
        let base = Entry {
            name: OsString::from("item"),
            name_text: "item".to_string(),
            sort_key: "item".to_string(),
            path: PathBuf::from("/tmp/item"),
            is_dir: false,
            is_file: false,
            is_symlink: false,
            size: 2048,
            modified: Some(SystemTime::UNIX_EPOCH),
        };
        // BP02: starts_with/contains ignored the separator, the field order and
        // the age. Pin a fixed clock through the pure path and compare the whole
        // string; 2048 B == "2.0 K" and 180 s == "3分前".
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(180);
        assert_eq!(format_selected_at(&base, now), "item（2.0 K / 3分前）");

        let dir = Entry {
            is_dir: true,
            is_file: false,
            ..base
        };
        assert_eq!(format_selected_at(&dir, now), "item（フォルダ）");
    }

    #[test]
    fn format_multi_selection_summary_reports_breakdown_and_saturating_size() {
        let make = |name: &str, is_dir: bool, size: u64| Entry {
            name: OsString::from(name),
            name_text: name.to_string(),
            sort_key: name.to_lowercase(),
            path: PathBuf::from(format!("/tmp/{name}")),
            is_dir,
            is_file: !is_dir,
            is_symlink: false,
            size,
            modified: None,
        };
        let empty: Vec<Entry> = Vec::new();
        assert_eq!(format_multi_selection_summary(empty.iter()), None);

        let files_only = [make("a.txt", false, 1024), make("b.txt", false, 2048)];
        assert_eq!(
            format_multi_selection_summary(files_only.iter()),
            Some("合計 3.0 K".to_string())
        );

        let dirs_only = [make("d1", true, 4096), make("d2", true, 4096)];
        assert_eq!(
            format_multi_selection_summary(dirs_only.iter()),
            Some("フォルダ 2".to_string())
        );

        let mixed = [
            make("d1", true, 4096),
            make("a.txt", false, 1024),
            make("b.txt", false, 2048),
        ];
        assert_eq!(
            format_multi_selection_summary(mixed.iter()),
            Some("フォルダ 1 / ファイル 2・合計 3.0 K".to_string())
        );

        let huge = [make("huge1", false, u64::MAX), make("huge2", false, 1024)];
        let saturated = format_multi_selection_summary(huge.iter()).expect("summary");
        assert_eq!(saturated, format!("合計 {}", human_size(u64::MAX)));
    }

    #[test]
    fn format_selection_status_appends_multi_summary_and_preserves_single_states() {
        assert_eq!(
            format_selection_status(0, Some("a.txt"), Some("合計 1.0 K"), false),
            "選択なし"
        );
        assert_eq!(
            format_selection_status(1, Some("a.txt（1.0 K）"), Some("合計 1.0 K"), true),
            "カーソル: a.txt（1.0 K）"
        );
        assert_eq!(
            format_selection_status(1, Some("a.txt（1.0 K）"), None, false),
            "選択: a.txt（1.0 K）"
        );
        assert_eq!(
            format_selection_status(3, None, Some("フォルダ 1 / ファイル 2・合計 3.0 K"), false),
            "3 件選択（フォルダ 1 / ファイル 2・合計 3.0 K）"
        );
        assert_eq!(format_selection_status(2, None, None, false), "2 件選択");
        assert_eq!(
            format_selection_status(2, None, Some(""), false),
            "2 件選択"
        );
    }
}
