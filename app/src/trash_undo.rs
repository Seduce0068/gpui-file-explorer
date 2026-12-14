//! Pure status-formatting and bookkeeping helpers for trash undo/redo.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::strings::{
    STATUS_CANCELLED, STATUS_PARTIAL_FAILURE_SUFFIX, STATUS_REDO_FAILED, STATUS_RESTORE_FAILED,
    STATUS_TRASH_MISSING_REASON,
};
use gfe_core::trash_view::RestoreByIdOutcome;

/// Status shown after undoing a trash operation. A zero restore count means
/// nothing came back, so it is reported as a failure (and the caller keeps the
/// undo entry) instead of claiming a successful "0 件" restore.
pub(crate) fn trash_undo_status(label: &str, restored: usize, missing: usize) -> String {
    if restored == 0 {
        // T08: 理由フラグメントは strings.rs の定数を共有する。
        format!("{STATUS_RESTORE_FAILED}（項目が{STATUS_TRASH_MISSING_REASON}）")
    } else if missing == 0 {
        format!("{label}を元に戻しました（{restored} 件）")
    } else {
        // M01: 一部の復元失敗は成功ではなく一部失敗として色判定される必要がある。
        // `STATUS_PARTIAL_FAILURE_SUFFIX` の "しました" を動詞の活用にそのまま
        // 使うため、直前に "元に戻" を置く（"元に戻しました（一部失敗: …"）。
        format!("{label}を元に戻{STATUS_PARTIAL_FAILURE_SUFFIX}{restored} 件、{missing} 件は{STATUS_TRASH_MISSING_REASON}）")
    }
}

/// Status for the per-item trash undo outcome (AY02). Missing ids and failed
/// restores are both "not restored", so they share the partial-failure wording
/// while the first concrete OS reason is appended instead of being swallowed
/// by a single `Err`. Pure so the split can be reported without a GPUI context.
pub(crate) fn trash_undo_outcome_status(label: &str, outcome: &RestoreByIdOutcome) -> String {
    let restored = outcome.restored_ids.len();
    let pending = outcome.missing_ids.len() + outcome.failed.len();
    let base = trash_undo_status(label, restored, pending);
    match outcome.error() {
        Some(reason) => format!("{base}: {reason}"),
        None => base,
    }
}

/// One recorded trash entry: original path paired with its byte-exact id.
pub(crate) type RecordedTrashItem = (PathBuf, OsString);

/// Split a recorded trash action by the ids that actually came back (AY02).
///
/// Restored ids belong in redo, the rest belong back in undo so a retry only
/// touches what is still missing. Pure: the outcome is supplied by the
/// background restore, so the bookkeeping split is headlessly testable.
pub(crate) fn split_undo_trash_items(
    items: &[RecordedTrashItem],
    outcome: &RestoreByIdOutcome,
) -> (Vec<RecordedTrashItem>, Vec<RecordedTrashItem>) {
    let restored: Vec<_> = items
        .iter()
        .filter(|(_, id)| outcome.restored_ids.contains(id))
        .cloned()
        .collect();
    let pending_ids = outcome.remaining_ids();
    let pending: Vec<_> = items
        .iter()
        .filter(|(_, id)| pending_ids.contains(id))
        .cloned()
        .collect();
    (restored, pending)
}

/// Status after a cancelled trash redo. Items already moved to the trash before
/// the cancellation are reported instead of being hidden behind a bare cancel
/// message, mirroring the normal (non-redo) trash path. A zero count means
/// nothing was moved, so only the cancellation is reported.
pub(crate) fn trash_redo_cancelled_status(trashed: usize) -> String {
    if trashed == 0 {
        STATUS_CANCELLED.to_string()
    } else {
        format!("{STATUS_CANCELLED}（{trashed} 件をゴミ箱へ移動済み）")
    }
}

/// Whether a completed trash redo has any recordable item ids. The ids come
/// from a separate trash listing; when that listing fails `recorded` is empty
/// even though the paths were moved. Recording `UndoAction::Trash` with no ids
/// would make every later undo restore nothing and push the empty action back
/// onto the undo stack forever (F6-15), so the redo entry is kept instead.
pub(crate) fn redo_trash_should_record_undo(recorded: &[(PathBuf, OsString)]) -> bool {
    !recorded.is_empty()
}

/// Pre-flight result for a trash redo (AY04). The trash listing is read on the
/// background executor, so the UI decides from this value instead of treating
/// a bare `path.exists()` as proof that the restored file is still ours.
pub(crate) enum TrashRedoPlan {
    /// A recorded id is still in the trash (or the listing failed): the
    /// original path may now hold a foreign file, so nothing may be trashed.
    NoTarget,
    Cancelled,
    Ready(Vec<PathBuf>),
}

/// Status for a trash redo where no path could be moved. The other redo paths
/// append the concrete OS reason after `STATUS_REDO_FAILED`; this branch used
/// to drop it and report only the generic prefix. Kept pure for regression
/// tests.
pub(crate) fn redo_trash_failed_status(failures: &[(PathBuf, String)]) -> String {
    match failures.first() {
        Some((_, reason)) => format!("{STATUS_REDO_FAILED}: {reason}"),
        None => STATUS_REDO_FAILED.to_string(),
    }
}
