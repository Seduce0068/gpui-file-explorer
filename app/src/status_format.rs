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
