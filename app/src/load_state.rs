use std::path::PathBuf;

use crate::strings::{RELOAD_WORD, STATUS_PARTIAL_FAILURE_SUFFIX};
use crate::ViewSource;

/// Current directory load state; `Loading` and `Error` are mutually exclusive
/// by construction (DESIGN.md §5.5).
#[derive(Clone, Debug)]
pub(crate) enum LoadState {
    Loading { generation: u64 },
    Ready,
    Error { generation: u64, error: String },
}

impl LoadState {
    pub(crate) fn error_message(&self) -> Option<&str> {
        match self {
            LoadState::Error { error, .. } => Some(error),
            _ => None,
        }
    }

    pub(crate) fn is_loading(&self) -> bool {
        matches!(self, LoadState::Loading { .. })
    }

    pub(crate) fn generation(&self) -> Option<u64> {
        match self {
            LoadState::Loading { generation } | LoadState::Error { generation, .. } => {
                Some(*generation)
            }
            LoadState::Ready => None,
        }
    }
}

/// Build an error load state on a **fresh** generation.
///
/// Errors raised outside a reload callback (bad navigation path, mkdir
/// failure, trash failure) must advance `generation` before being stored:
/// the reload callback only applies when its captured generation still equals
/// `load.generation()`. Reusing the current generation lets a reload that was
/// already in flight pass that guard and replace the error with `Ready` plus
/// stale entries (concurrency finding 1). Kept pure so the rule is unit-testable
/// without a live GPUI `Context`.
pub(crate) fn error_state_with_fresh_generation(generation: &mut u64, error: String) -> LoadState {
    *generation = generation.wrapping_add(1);
    LoadState::Error {
        generation: *generation,
        error,
    }
}

/// Whether a successful background reconcile may clear a stale error overlay.
///
/// Only `Error` qualifies. `Loading` must be left alone: an explicit reload
/// may have been dispatched after the reconcile read started, and its
/// in-flight state is newer than the reconcile result.
pub(crate) fn should_clear_error_on_reconcile(load: &LoadState) -> bool {
    matches!(load, LoadState::Error { .. })
}

/// Whether a successful reconcile must (re-)apply the freshly read listing.
///
/// A changed fingerprint obviously needs a reload. A stale error overlay needs
/// one too: the error path clears `entries`, so merely flipping `load` back to
/// `Ready` would leave an empty list on screen (regression this helper guards).
/// Kept pure so the recovery decision is unit-testable — the full state machine
/// needs a live GPUI `Context` and cannot run in a unit test.
pub(crate) fn should_apply_loaded_on_reconcile(changed: bool, clear_error: bool) -> bool {
    changed || clear_error
}

/// Status for a reconcile read that skipped one or more entries.
///
/// `read_entries_with_failures` can return a usable listing together with
/// `failed` paths. Applying that listing is still useful, but reporting it as a
/// fully successful scan hides the gap; append the shared partial-failure
/// fragment so the status bar stays honest (AZ06). Kept pure for a focused test.
pub(crate) fn reconcile_partial_failure_status(failed: &[PathBuf]) -> String {
    if failed.is_empty() {
        String::new()
    } else {
        format!(
            "{}{}{} 件）",
            RELOAD_WORD,
            STATUS_PARTIAL_FAILURE_SUFFIX,
            failed.len()
        )
    }
}

/// Whether an in-flight directory reconcile may apply its freshly read listing.
///
/// `reconcile` is dispatched only from the directory view, but the user can
/// open search (Ctrl+F) while its background read is still in flight. Search
/// completion rewrites `fingerprint`, so the generation/loading guards alone
/// would let a stale reconcile callback pass and replace the search results
/// with directory entries while the search bar stays open. The view must still
/// be `Directory` when the result lands. `Trash` is rejected for the same
/// reason (its listing is owned by the trash view).
pub(crate) fn should_apply_reconcile(view: ViewSource, generation_ok: bool, loading: bool) -> bool {
    view == ViewSource::Directory && generation_ok && !loading
}

/// Whether a reconcile read is still based on the newest listing.
///
/// Watch incrementals mutate `all_entries` directly and deliberately leave
/// `generation` untouched (advancing it there would discard the deferred
/// reload flag from finding 2). A read dispatched before such an incremental
/// therefore passes the generation guard yet re-applies a snapshot missing the
/// watcher's row. Comparing the revision captured at dispatch with the current
/// one closes that gap. Kept pure for a focused test.
pub(crate) fn listing_revision_is_current(current: u64, captured: u64) -> bool {
    current == captured
}

/// Whether a watch event deferred during an in-flight load still needs a
/// follow-up reload for the load now applying.
///
/// The flag carries the generation of the load whose snapshot predates the
/// watch edit. A later load already sees that edit, so a flag from any other
/// generation must not be consumed (and is dropped when generation advances).
/// Kept pure so the rule is unit-testable without a live GPUI `Context`.
pub(crate) fn should_reload_after_load(flag: Option<u64>, generation: u64) -> bool {
    flag == Some(generation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_state_is_exclusive_and_tracks_generation() {
        use LoadState;

        let loading = LoadState::Loading { generation: 7 };
        assert!(loading.is_loading());
        assert_eq!(loading.error_message(), None);
        assert_eq!(loading.generation(), Some(7));

        let error = LoadState::Error {
            generation: 8,
            error: "読み込み失敗".to_string(),
        };
        assert!(!error.is_loading());
        assert_eq!(error.error_message(), Some("読み込み失敗"));
        assert_eq!(error.generation(), Some(8));

        let ready = LoadState::Ready;
        assert!(!ready.is_loading());
        assert_eq!(ready.error_message(), None);
        assert_eq!(ready.generation(), None);
    }

    #[test]
    fn load_error_invalidates_in_flight_reload_generation() {
        use error_state_with_fresh_generation;

        // Regression (finding 1): an error raised outside a reload callback
        // must carry a *new* generation. Otherwise an in-flight callback whose
        // captured generation still matches `load.generation()` passes its
        // guard and overwrites the error with `Ready` + stale entries.
        let mut generation = 5u64;
        let in_flight_generation = generation;
        let error = error_state_with_fresh_generation(&mut generation, "移動失敗".to_string());
        assert_eq!(generation, in_flight_generation.wrapping_add(1));
        assert_eq!(error.generation(), Some(generation));
        assert_ne!(error.generation(), Some(in_flight_generation));
        assert_eq!(error.error_message(), Some("移動失敗"));

        // The generation check is the exact guard used by the reload callback.
        let callback_generation = Some(in_flight_generation);
        let stale = callback_generation != error.generation();
        assert!(stale, "古いリロードはエラーを上書きできないこと");

        // Wrapping at the u64 boundary must not panic (release build) or
        // accidentally reuse the previous generation.
        let mut generation = u64::MAX;
        let error = error_state_with_fresh_generation(&mut generation, "迂回".to_string());
        assert_eq!(generation, 0);
        assert_eq!(error.generation(), Some(0));
    }

    #[test]
    fn reconcile_success_clears_only_error_load_state() {
        use super::{should_clear_error_on_reconcile, LoadState};

        assert!(should_clear_error_on_reconcile(&LoadState::Error {
            generation: 3,
            error: "読み込み失敗".to_string(),
        }));
        // An explicit reload may be in flight: its Loading state must win.
        assert!(!should_clear_error_on_reconcile(&LoadState::Loading {
            generation: 4
        }));
        assert!(!should_clear_error_on_reconcile(&LoadState::Ready));
    }

    #[test]
    fn reconcile_error_recovery_restores_entries() {
        use should_apply_loaded_on_reconcile;

        // Regression: after an error cleared `entries`, the fingerprint still
        // matched the last successful read (`changed == false`). A stale Error
        // overlay must nonetheless re-apply the fresh listing so the list is
        // repopulated when the overlay is cleared.
        assert!(should_apply_loaded_on_reconcile(false, true));
        // Normal change and the combined case must still re-apply exactly once.
        assert!(should_apply_loaded_on_reconcile(true, false));
        assert!(should_apply_loaded_on_reconcile(true, true));
        // No change and no error: skip rebuild/notify.
        assert!(!should_apply_loaded_on_reconcile(false, false));

        // A full state-machine test would need a live GPUI `Context<Explorer>`
        // plus the 10s timer to drive `cx.spawn`; `reconcile` cannot be invoked
        // from a unit test. The decision that caused the regression is captured
        // in the pure predicate above instead.
    }

    #[test]
    fn reconcile_result_is_applied_only_in_directory_view() {
        use super::{should_apply_reconcile, ViewSource};

        // The reported bug: search was opened while a reconcile was in flight,
        // generation still matched and no load was in progress, yet applying
        // the directory entries would overwrite the search results.
        assert!(should_apply_reconcile(ViewSource::Directory, true, false));
        assert!(!should_apply_reconcile(ViewSource::Search, true, false));
        // Trash owns its own listing too, so it must be rejected as well.
        assert!(!should_apply_reconcile(ViewSource::Trash, true, false));
        // The pre-existing generation/loading guards remain in force.
        assert!(!should_apply_reconcile(ViewSource::Directory, false, false));
        assert!(!should_apply_reconcile(ViewSource::Directory, true, true));
        assert!(!should_apply_reconcile(ViewSource::Directory, false, true));
    }
}
