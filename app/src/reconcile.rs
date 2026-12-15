// SPDX-License-Identifier: AGPL-3.0-or-later
//! Directory reconcile state machine, inactive-window backoff, name-filter
//! debounce policy, and watch-batch coalescing extracted from `main.rs`
//! (Issue #46).

use crate::model::Entry;
use crate::watcher::FsEvent;
use crate::ViewSource;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) const RECONCILE_INTERVAL: Duration = Duration::from_secs(10);
/// First backed-off reconcile interval after the window becomes inactive.
pub(crate) const RECONCILE_INACTIVE_BACKOFF_BASE: Duration = Duration::from_secs(30);
/// Upper bound on inactive-window reconcile backoff before pausing.
pub(crate) const RECONCILE_INACTIVE_MAX_INTERVAL: Duration = Duration::from_secs(120);
/// Number of backed-off inactive ticks before background reconcile pauses
/// completely until the window regains focus.
pub(crate) const RECONCILE_INACTIVE_PAUSE_AFTER: u32 = 3;

/// Debounce rapid keystrokes in the directory name filter so large folders do
/// not re-filter and re-render on every single character.
pub(crate) const DIR_NAME_FILTER_DEBOUNCE: Duration = Duration::from_millis(120);

/// Whether the 10s timer may dispatch a new directory reconcile.
///
/// A slow `read_entries` can outlive the timer interval. Starting another read
/// would accumulate an extra `Vec<Entry>` snapshot and background task; the
/// generation guard only prevents a stale result from being *applied*, not the
/// wasted concurrent read. `in_flight` is set when a read is dispatched and
/// cleared on every completion path (success or error). Kept pure so the decision
/// is unit-testable without a live GPUI `Context`.
pub(crate) fn should_start_reconcile(in_flight: bool, loading: bool, view: ViewSource) -> bool {
    !in_flight && !loading && view == ViewSource::Directory
}

/// Decision for handling an edit or Enter key in the directory name filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DirNameFilterAction {
    /// Text matches the already-applied filter and no debounce timer is pending.
    Noop,
    /// Text returned to the already-applied filter; cancel the pending timer.
    CancelPending,
    /// Cancel any pending timer and apply the filter immediately (clear or Enter).
    ApplyNow,
    /// Restart the debounce timer and apply after `Duration`.
    Debounce(Duration),
}

/// Pure debounce policy for the directory name filter.
///
/// Rapid typing coalesces behind `DIR_NAME_FILTER_DEBOUNCE`, while clearing
/// the filter (empty or whitespace-only) or pressing Enter applies immediately.
pub(crate) fn dir_name_filter_action(
    applied: &str,
    next: &str,
    immediate: bool,
    has_pending: bool,
) -> DirNameFilterAction {
    if applied == next {
        return if has_pending {
            DirNameFilterAction::CancelPending
        } else {
            DirNameFilterAction::Noop
        };
    }
    if immediate || next.trim().is_empty() {
        DirNameFilterAction::ApplyNow
    } else {
        DirNameFilterAction::Debounce(DIR_NAME_FILTER_DEBOUNCE)
    }
}

/// Next step for the background directory reconciliation loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReconcilePollDecision {
    /// Sleep `delay` and then run a reconcile tick (advancing streak to `next_streak`).
    PollAfter { delay: Duration, next_streak: u32 },
    /// Pause background polling until the window becomes active again.
    Pause,
}

/// Pure backoff/pause policy for the background reconcile timer.
///
/// While the window is active, ticks run at `RECONCILE_INTERVAL` (10s). While
/// inactive/unfocused, intervals back off exponentially (`30s -> 60s -> 120s`,
/// capped at `RECONCILE_INACTIVE_MAX_INTERVAL`) and then pause completely once
/// `inactive_streak >= RECONCILE_INACTIVE_PAUSE_AFTER` so idle CPU/I/O stays
/// minimal.
pub(crate) fn reconcile_poll_decision(
    window_active: bool,
    inactive_streak: u32,
) -> ReconcilePollDecision {
    if window_active {
        return ReconcilePollDecision::PollAfter {
            delay: RECONCILE_INTERVAL,
            next_streak: 0,
        };
    }
    if inactive_streak >= RECONCILE_INACTIVE_PAUSE_AFTER {
        return ReconcilePollDecision::Pause;
    }
    let multiplier = 1u32.checked_shl(inactive_streak).unwrap_or(u32::MAX);
    let delay = RECONCILE_INACTIVE_BACKOFF_BASE
        .saturating_mul(multiplier)
        .min(RECONCILE_INACTIVE_MAX_INTERVAL);
    ReconcilePollDecision::PollAfter {
        delay,
        next_streak: inactive_streak.saturating_add(1),
    }
}

/// Whether regaining window focus should trigger an immediate catch-up
/// reconcile and restart the active 10s loop.
pub(crate) fn should_resume_reconcile_on_activation(
    was_active: bool,
    now_active: bool,
    was_paused: bool,
    inactive_streak: u32,
) -> bool {
    !was_active && now_active && (was_paused || inactive_streak > 0)
}

/// Action emitted by [`ReconcileLoopState::on_tick`] for a background loop task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReconcileTickAction {
    /// Sleep `delay` and run a reconcile tick (reporting the updated `inactive_streak`).
    SleepAndReconcile {
        delay: Duration,
        inactive_streak: u32,
    },
    /// Pause background polling and clear the owned loop task.
    Pause,
    /// The calling task has been superseded by a newer generation; exit without mutating state.
    ExitStale,
}

/// Action emitted by [`ReconcileLoopState::on_activation_changed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReconcileActivationAction {
    /// No loop restart needed.
    Noop,
    /// Run an immediate catch-up reconcile and spawn a replacement loop task.
    ResumeAndReplaceTask,
}

/// Structured state machine for the background reconcile timer loop.
///
/// Tracks inactive backoff, pause/resume, and monotonically increasing task
/// generations so a replaced sleeping task can never clear or mutate the
/// active loop's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ReconcileLoopState {
    pub(crate) inactive_streak: u32,
    pub(crate) paused: bool,
    pub(crate) task_generation: Option<u64>,
    pub(crate) next_task_generation: u64,
}

impl ReconcileLoopState {
    /// Register a newly spawned loop task, unpausing and superseding any prior generation.
    pub(crate) fn begin_task(&mut self) -> u64 {
        self.paused = false;
        self.next_task_generation = self.next_task_generation.wrapping_add(1);
        let generation = self.next_task_generation;
        self.task_generation = Some(generation);
        generation
    }

    /// Whether `generation` still owns the active reconcile loop task.
    pub(crate) fn is_current_task(&self, generation: u64) -> bool {
        self.task_generation == Some(generation)
    }

    /// Advance the loop state on a timer tick for `generation`.
    pub(crate) fn on_tick(&mut self, generation: u64, window_active: bool) -> ReconcileTickAction {
        if !self.is_current_task(generation) {
            return ReconcileTickAction::ExitStale;
        }
        match reconcile_poll_decision(window_active, self.inactive_streak) {
            ReconcilePollDecision::PollAfter { delay, next_streak } => {
                self.inactive_streak = next_streak;
                ReconcileTickAction::SleepAndReconcile {
                    delay,
                    inactive_streak: next_streak,
                }
            }
            ReconcilePollDecision::Pause => {
                self.paused = true;
                self.task_generation = None;
                ReconcileTickAction::Pause
            }
        }
    }

    /// Update state on a window activation edge and decide whether to catch up
    /// and replace the background loop task.
    pub(crate) fn on_activation_changed(
        &mut self,
        was_active: bool,
        now_active: bool,
    ) -> ReconcileActivationAction {
        if !now_active {
            return ReconcileActivationAction::Noop;
        }
        let was_paused = self.paused;
        let streak = self.inactive_streak;
        self.inactive_streak = 0;
        if should_resume_reconcile_on_activation(was_active, now_active, was_paused, streak)
            || self.task_generation.is_none()
        {
            ReconcileActivationAction::ResumeAndReplaceTask
        } else {
            ReconcileActivationAction::Noop
        }
    }
}

/// Whether a Search-view watch batch invalidates the result snapshot beyond
/// the paths that can be pruned in place.
///
/// `Removed` entries can be dropped from the cached listing by path. Every
/// other event (Created / Modified / Rescan / Renamed) may add or move results
/// that the snapshot cannot represent. Neither reconcile nor reload is allowed
/// while Search is active, so marking the view stale is the only recovery.
/// Kept pure so the decision is unit-testable without a live GPUI `Context`.
pub(crate) fn search_view_watch_needs_stale(events: &[FsEvent]) -> bool {
    events
        .iter()
        .any(|event| !matches!(event, FsEvent::Removed(_)))
}

/// Whether a removed path covers a cached Search result.
///
/// Pruning results by exact path leaves the descendants of a deleted
/// directory behind (`sub/a.txt` after `sub/` vanished) while the batch holds
/// only `Removed`, so `search_view_watch_needs_stale` would report no staleness.
/// `Path::starts_with` compares whole components, so `/a/b` does not cover
/// `/a/bc`. Kept pure for a focused test (AZ01).
pub(crate) fn removed_path_covers_result(removed: &Path, result: &Path) -> bool {
    result == removed || result.starts_with(removed)
}

/// Whether a `Removed` event names one of the roots the OS watcher tracks.
///
/// The kernel can drop a watch (deleted / unmounted directory) while
/// `DirWatcher` still records it, so the manager must invalidate its set and
/// re-register before any later event can arrive (AZ02). Kept pure for a test.
pub(crate) fn removed_hits_watched(events: &[FsEvent], watched: &[PathBuf]) -> bool {
    watched.iter().any(|path| {
        events.iter().any(|event| match event {
            FsEvent::Removed(paths) => paths.contains(path),
            _ => false,
        })
    })
}

/// Coalesced O(N + M) directory watch diff for a batch of incremental events.
pub(crate) struct WatchBatchDiff {
    pub(crate) removed: std::collections::HashSet<PathBuf>,
    pub(crate) upserts: std::collections::HashMap<PathBuf, Entry>,
}

/// Coalesce a burst of incremental `Removed` / `Created` / `Modified` events
/// into a single deduplicated set of removals and upserts in O(M) time.
///
/// Later events for the same path override earlier ones, paths outside `cwd`
/// are ignored for `Created`/`Modified`, and a `Created`/`Modified` path that
/// vanished before `load_entry` could stat it is folded into `removed`.
pub(crate) fn coalesce_watch_batch(
    cwd: &Path,
    batch: Vec<FsEvent>,
    mut load_entry: impl FnMut(&Path) -> Option<Entry>,
) -> WatchBatchDiff {
    #[derive(Clone, Copy)]
    enum PathOp {
        Remove,
        Refresh,
    }

    let mut ops: std::collections::HashMap<PathBuf, PathOp> = std::collections::HashMap::new();
    for event in batch {
        match event {
            FsEvent::Removed(paths) => {
                for path in paths {
                    ops.insert(path, PathOp::Remove);
                }
            }
            FsEvent::Created(paths) | FsEvent::Modified(paths) => {
                for path in paths {
                    // Parent watches also report changes above cwd.
                    if path.parent() == Some(cwd) {
                        ops.insert(path, PathOp::Refresh);
                    }
                }
            }
            FsEvent::Rescan | FsEvent::Renamed { .. } => {}
        }
    }

    let mut removed = std::collections::HashSet::new();
    let mut upserts = std::collections::HashMap::new();
    for (path, op) in ops {
        match op {
            PathOp::Remove => {
                removed.insert(path);
            }
            PathOp::Refresh => {
                if let Some(entry) = load_entry(&path) {
                    upserts.insert(path, entry);
                } else {
                    removed.insert(path);
                }
            }
        }
    }
    WatchBatchDiff { removed, upserts }
}

/// Whether the stored reconcile guard still describes the read that finished.
///
/// The guard is a `(generation, cwd)` token rather than a bool: a read that
/// outlives `reload` / `set_cwd` must neither clear the newer read's guard nor
/// keep blocking later ticks. Kept pure for a focused test.
pub(crate) fn reconcile_token_matches(
    token: &Option<(u64, PathBuf)>,
    generation: u64,
    cwd: &Path,
) -> bool {
    token.as_ref().is_some_and(|(token_generation, token_cwd)| {
        *token_generation == generation && token_cwd == cwd
    })
}

/// Whether a reconcile must re-apply its listing after a watch batch was
/// dropped during a self-initiated operation.
///
/// Suppressed batches can hide a rename cycle whose fingerprint ends up
/// unchanged; without a forced apply the dropped event would never be
/// reflected. The caller consumes the flag on this read, so it forces at most
/// one re-apply. Kept pure for a focused test.
pub(crate) fn should_force_reapply_after_suppressed_watch(
    flag: bool,
    changed: bool,
    clear_error: bool,
) -> bool {
    flag && !changed && !clear_error
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    #[test]
    fn reconcile_is_not_dispatched_while_a_read_is_in_flight() {
        use super::{should_start_reconcile, ViewSource};

        // Normal directory tick: dispatch allowed.
        assert!(should_start_reconcile(false, false, ViewSource::Directory));
        // The reported bug: a slow `read_entries` outlives the 10s timer; the
        // overlapping tick must be skipped so snapshots/tasks do not pile up.
        assert!(!should_start_reconcile(true, false, ViewSource::Directory));
        // Pre-existing guards remain in force.
        assert!(!should_start_reconcile(false, true, ViewSource::Directory));
        assert!(!should_start_reconcile(false, false, ViewSource::Search));
        assert!(!should_start_reconcile(false, false, ViewSource::Trash));
        assert!(!should_start_reconcile(true, true, ViewSource::Directory));
    }

    #[test]
    fn dir_name_filter_action_debounces_typing_and_applies_clear_or_enter_immediately() {
        use super::{dir_name_filter_action, DirNameFilterAction, DIR_NAME_FILTER_DEBOUNCE};

        // Rapid typing schedules a debounce timer.
        assert_eq!(
            dir_name_filter_action("", "r", false, false),
            DirNameFilterAction::Debounce(DIR_NAME_FILTER_DEBOUNCE)
        );
        assert_eq!(
            dir_name_filter_action("", "rs", false, true),
            DirNameFilterAction::Debounce(DIR_NAME_FILTER_DEBOUNCE)
        );
        // Pressing Enter commits immediately even for non-empty text.
        assert_eq!(
            dir_name_filter_action("", "rs", true, true),
            DirNameFilterAction::ApplyNow
        );
        // Clearing (empty or whitespace-only) applies immediately without debounce.
        assert_eq!(
            dir_name_filter_action("rs", "", false, false),
            DirNameFilterAction::ApplyNow
        );
        assert_eq!(
            dir_name_filter_action("rs", "   ", false, true),
            DirNameFilterAction::ApplyNow
        );
        // Returning to the already-applied value cancels a pending debounce timer.
        assert_eq!(
            dir_name_filter_action("", "", false, true),
            DirNameFilterAction::CancelPending
        );
        // Identical text with no pending timer is a no-op.
        assert_eq!(
            dir_name_filter_action("rs", "rs", false, false),
            DirNameFilterAction::Noop
        );
        assert_eq!(
            dir_name_filter_action("rs", "rs", true, false),
            DirNameFilterAction::Noop
        );
    }

    #[test]
    fn reconcile_poll_decision_backs_off_when_inactive_and_pauses_after_limit() {
        use super::{
            reconcile_poll_decision, should_resume_reconcile_on_activation, ReconcilePollDecision,
            RECONCILE_INACTIVE_BACKOFF_BASE, RECONCILE_INACTIVE_MAX_INTERVAL,
            RECONCILE_INACTIVE_PAUSE_AFTER, RECONCILE_INTERVAL,
        };

        // Active window polls on the steady 10s interval and resets streak.
        assert_eq!(
            reconcile_poll_decision(true, 0),
            ReconcilePollDecision::PollAfter {
                delay: RECONCILE_INTERVAL,
                next_streak: 0,
            }
        );
        assert_eq!(
            reconcile_poll_decision(true, 5),
            ReconcilePollDecision::PollAfter {
                delay: RECONCILE_INTERVAL,
                next_streak: 0,
            }
        );

        // Inactive window backs off exponentially: 30s -> 60s -> 120s (capped), then pauses.
        assert_eq!(
            reconcile_poll_decision(false, 0),
            ReconcilePollDecision::PollAfter {
                delay: RECONCILE_INACTIVE_BACKOFF_BASE,
                next_streak: 1,
            }
        );
        assert_eq!(
            reconcile_poll_decision(false, 1),
            ReconcilePollDecision::PollAfter {
                delay: RECONCILE_INACTIVE_BACKOFF_BASE * 2,
                next_streak: 2,
            }
        );
        assert_eq!(
            reconcile_poll_decision(false, 2),
            ReconcilePollDecision::PollAfter {
                delay: RECONCILE_INACTIVE_MAX_INTERVAL,
                next_streak: 3,
            }
        );
        assert_eq!(
            reconcile_poll_decision(false, RECONCILE_INACTIVE_PAUSE_AFTER),
            ReconcilePollDecision::Pause
        );
        assert_eq!(
            reconcile_poll_decision(false, u32::MAX),
            ReconcilePollDecision::Pause
        );

        // Regaining focus resumes with a catch-up reconcile only if we were
        // previously inactive and either backed off or paused.
        assert!(should_resume_reconcile_on_activation(false, true, true, 3));
        assert!(should_resume_reconcile_on_activation(false, true, false, 1));
        assert!(!should_resume_reconcile_on_activation(
            false, true, false, 0
        ));
        assert!(!should_resume_reconcile_on_activation(true, true, false, 0));
        assert!(!should_resume_reconcile_on_activation(
            true, false, false, 0
        ));
        assert!(!should_resume_reconcile_on_activation(
            false, false, true, 3
        ));
    }

    #[test]
    fn reconcile_loop_state_machine_enforces_backoff_pause_resume_and_task_replacement() {
        use super::{
            ReconcileActivationAction, ReconcileLoopState, ReconcileTickAction,
            RECONCILE_INACTIVE_BACKOFF_BASE, RECONCILE_INACTIVE_MAX_INTERVAL, RECONCILE_INTERVAL,
        };

        let mut state = ReconcileLoopState::default();
        let gen1 = state.begin_task();
        assert!(state.is_current_task(gen1));
        assert!(!state.paused);

        // Steady active polling keeps streak at 0.
        assert_eq!(
            state.on_tick(gen1, true),
            ReconcileTickAction::SleepAndReconcile {
                delay: RECONCILE_INTERVAL,
                inactive_streak: 0,
            }
        );

        // Inactive ticks back off 30s -> 60s -> 120s, then pause and clear ownership.
        assert_eq!(
            state.on_tick(gen1, false),
            ReconcileTickAction::SleepAndReconcile {
                delay: RECONCILE_INACTIVE_BACKOFF_BASE,
                inactive_streak: 1,
            }
        );
        assert_eq!(
            state.on_tick(gen1, false),
            ReconcileTickAction::SleepAndReconcile {
                delay: RECONCILE_INACTIVE_BACKOFF_BASE * 2,
                inactive_streak: 2,
            }
        );
        assert_eq!(
            state.on_tick(gen1, false),
            ReconcileTickAction::SleepAndReconcile {
                delay: RECONCILE_INACTIVE_MAX_INTERVAL,
                inactive_streak: 3,
            }
        );
        assert_eq!(state.on_tick(gen1, false), ReconcileTickAction::Pause);
        assert!(state.paused);
        assert!(!state.is_current_task(gen1));

        // Reactivating from paused triggers catch-up + replacement task.
        assert_eq!(
            state.on_activation_changed(false, true),
            ReconcileActivationAction::ResumeAndReplaceTask
        );
        assert_eq!(state.inactive_streak, 0);
        let gen2 = state.begin_task();
        assert_ne!(gen1, gen2);
        assert!(!state.paused);
        assert!(state.is_current_task(gen2));

        // Back off once, then reactivate mid-sleep: gen2 is replaced by gen3.
        assert_eq!(
            state.on_tick(gen2, false),
            ReconcileTickAction::SleepAndReconcile {
                delay: RECONCILE_INACTIVE_BACKOFF_BASE,
                inactive_streak: 1,
            }
        );
        assert_eq!(
            state.on_activation_changed(false, true),
            ReconcileActivationAction::ResumeAndReplaceTask
        );
        let gen3 = state.begin_task();
        assert!(state.is_current_task(gen3));

        // Stale gen2 ticking late must exit cleanly without pausing or mutating gen3.
        assert_eq!(state.on_tick(gen2, false), ReconcileTickAction::ExitStale);
        assert!(state.is_current_task(gen3));
        assert!(!state.paused);
        assert_eq!(state.inactive_streak, 0);

        // Quick focus flicker before any inactive tick does not churn the task.
        assert_eq!(
            state.on_activation_changed(true, false),
            ReconcileActivationAction::Noop
        );
        assert_eq!(
            state.on_activation_changed(false, true),
            ReconcileActivationAction::Noop
        );
        assert!(state.is_current_task(gen3));
    }

    #[test]
    fn coalesce_watch_batch_deduplicates_events_and_respects_order_and_cwd() {
        use super::coalesce_watch_batch;
        use crate::model::Entry;
        use crate::watcher::FsEvent;
        use std::path::Path;

        let cwd = Path::new("/tmp/watch-dir");
        let a = cwd.join("a.txt");
        let b = cwd.join("b.txt");
        let c = cwd.join("c.txt");
        let d = cwd.join("d.txt");
        let outside = PathBuf::from("/tmp/other/z.txt");

        let batch = vec![
            // Repeated Created + Modified for `a` should only load `a` once.
            FsEvent::Created(vec![a.clone(), outside.clone()]),
            FsEvent::Modified(vec![a.clone()]),
            // Created then Removed for `b` -> net removal.
            FsEvent::Created(vec![b.clone()]),
            FsEvent::Removed(vec![b.clone()]),
            // Removed then Created for `c` -> net upsert.
            FsEvent::Removed(vec![c.clone()]),
            FsEvent::Created(vec![c.clone()]),
            // Modified for `d` that vanished on disk -> folded into removal.
            FsEvent::Modified(vec![d.clone()]),
        ];

        let mut loads = 0usize;
        let diff = coalesce_watch_batch(cwd, batch, |path| {
            loads += 1;
            if path == d.as_path() {
                return None;
            }
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            Some(Entry {
                name: name.clone().into(),
                name_text: name.clone(),
                sort_key: name.to_lowercase(),
                path: path.to_path_buf(),
                is_dir: false,
                is_file: true,
                is_symlink: false,
                size: 42,
                modified: None,
            })
        });

        // Only `a`, `c`, and `d` should be probed (not `b` or `outside`, and `a` only once).
        assert_eq!(loads, 3);
        assert!(diff.upserts.contains_key(&a));
        assert!(diff.upserts.contains_key(&c));
        assert!(!diff.upserts.contains_key(&b));
        assert!(!diff.upserts.contains_key(&outside));
        assert!(diff.removed.contains(&b));
        assert!(diff.removed.contains(&d));
        assert!(!diff.removed.contains(&a));
        assert!(!diff.removed.contains(&c));
    }
}
