use std::sync::Arc;

use gfe_core::ops::CancelFlag;

/// Identity of one background operation.
///
/// Every long-running or destructive action (transfer, trash, undo, redo,
/// trash-view restore, rename) claims the shared sentinel through
/// `Explorer::begin_op` and keeps a clone of this token. Completion handlers
/// call `Explorer::finish_op`, which clears the sentinel only while `id`
/// still matches, so a late callback can never cancel a newer operation.
#[derive(Clone, Debug)]
pub(crate) struct OpToken {
    pub(crate) id: u64,
    pub(crate) cancel: Arc<CancelFlag>,
}

#[cfg(test)]
impl OpToken {
    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    pub(crate) fn cancel(&self) {
        self.cancel.cancel();
    }
}

/// Install a fresh cancellation flag and bump the *monotonic* operation id.
/// Kept as a free function so the stale-completion rule is unit-testable
/// without a GPUI context.
pub(crate) fn install_op_token(id: &mut u64, cancel: &mut Option<Arc<CancelFlag>>) -> OpToken {
    *id = id.wrapping_add(1);
    let flag = Arc::new(CancelFlag::new());
    *cancel = Some(flag.clone());
    OpToken {
        id: *id,
        cancel: flag,
    }
}

/// Clear the sentinel only when `token` still identifies the current op.
///
/// The id is deliberately **not** reset to zero: a stale completion carrying
/// the old id must stay distinguishable from a freshly started operation.
pub(crate) fn clear_op_token(
    current: u64,
    cancel: &mut Option<Arc<CancelFlag>>,
    token: &OpToken,
) -> bool {
    if current != token.id {
        return false;
    }
    *cancel = None;
    true
}

/// Whether `token` still identifies an *active* sentinel owner.
///
/// `clear_op_token` deliberately keeps the monotonic id, so the id alone also
/// matches an operation that has already settled. Requiring the live cancel
/// flag stops a queued progress event from repainting "…中…" (and restoring
/// `op_progress`) after the final status was applied. A newly started op
/// installs a fresh id *and* flag, so a legitimate current transfer still
/// passes while an old token never does.
pub(crate) fn op_is_active(
    current_id: u64,
    cancel: &Option<Arc<CancelFlag>>,
    token: &OpToken,
) -> bool {
    cancel.is_some() && current_id == token.id
}
