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

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn stale_completion_keeps_a_newer_operation_sentinel() {
        let mut id = 0;
        let mut cancel = None;
        let first = install_op_token(&mut id, &mut cancel);
        assert_eq!(first.id, 1);
        assert!(cancel.is_some());

        // The UI guard normally prevents this, but a late callback from the
        // first operation must still leave the newer operation cancellable.
        let second = install_op_token(&mut id, &mut cancel);
        assert_eq!(second.id, 2);
        assert!(!clear_op_token(id, &mut cancel, &first));
        assert!(cancel.is_some(), "stale callback cleared a live flag");

        assert!(clear_op_token(id, &mut cancel, &second));
        assert!(cancel.is_none());
    }

    #[test]
    fn operation_ids_are_never_reused_after_completion() {
        let mut id = 0;
        let mut cancel = None;
        let first = install_op_token(&mut id, &mut cancel);
        assert!(clear_op_token(id, &mut cancel, &first));

        let second = install_op_token(&mut id, &mut cancel);
        assert_eq!(second.id, 2, "monotonic ids prevent an ABA mix-up");
        assert!(!clear_op_token(id, &mut cancel, &first));
        assert!(clear_op_token(id, &mut cancel, &second));
    }

    #[test]
    fn stale_progress_cannot_claim_a_settled_operation() {
        let mut id = 0;
        let mut cancel = None;
        let token = install_op_token(&mut id, &mut cancel);
        assert!(
            op_is_active(id, &cancel, &token),
            "live op accepts progress"
        );

        // `finish_op` clears the flag but deliberately keeps the monotonic id.
        assert!(clear_op_token(id, &mut cancel, &token));
        assert!(
            !op_is_active(id, &cancel, &token),
            "queued progress must not repaint the final status"
        );

        // A newer overlapping op gets a fresh id and flag; it must keep working
        // while the old token stays rejected.
        let newer = install_op_token(&mut id, &mut cancel);
        assert!(!op_is_active(id, &cancel, &token));
        assert!(op_is_active(id, &cancel, &newer));
    }

    #[test]
    fn esc_flag_is_shared_between_token_holders() {
        let mut id = 0;
        let mut cancel = None;
        let token = install_op_token(&mut id, &mut cancel);
        let background_view = token.cancel.clone();
        assert!(!token.is_cancelled());
        token.cancel(); // what Esc does through the sentinel
        assert!(background_view.is_cancelled());
        assert!(token.is_cancelled());
    }
}
