// SPDX-License-Identifier: AGPL-3.0-or-later
//! Background filesystem watcher, periodic reconcile, mount refresh, and
//! directory name-filter input handling for `Explorer`.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;

use gfe_core::model::{fingerprint, read_entries_with_failures, ReadEntriesOutcome};

use crate::load_state::{
    listing_revision_is_current, reconcile_partial_failure_status,
    should_apply_loaded_on_reconcile, should_apply_reconcile, should_clear_error_on_reconcile,
    LoadState,
};
use crate::mounts;
use crate::reconcile::*;
use crate::strings::*;
use crate::view_routing::{
    clear_rescan_failure_after_successful_read, reconcile_aware_status, search_filter_status,
};
use crate::watcher::{removed_paths, FsEvent};
use crate::{dir_name_filter_action, DirNameFilterAction, Explorer, ViewSource};

impl Explorer {
    /// Re-read the mount list off the UI thread.
    ///
    /// `/proc/mounts` is a blocking filesystem read; it now runs on the GPUI
    /// background executor and the result is applied only if the reload that
    /// requested it is still current. Called from `reload` only — never render.
    pub(super) fn refresh_mounts(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation;
        let background = cx.background_spawn(async move { mounts::list_mounts() });
        cx.spawn(async move |this, cx| {
            let mounts = background.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.mounts = mounts;
                cx.notify();
            });
        })
        .detach();
    }

    /// 10-second reconciliation: re-read the directory in the background and
    /// reload only when the content fingerprint actually changed. This covers
    /// events lost by the OS watcher (queue overflow, unwatchable paths, ...).
    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {
        // Hotplugged volumes must appear even while a non-directory view is
        // active — the directory-only work below is skipped in that case.
        // `refresh_mounts` offloads the `/proc/mounts` read and discards stale
        // results by generation, so refreshing on every 10s tick is cheap and
        // safe (a `reload` may still request one sooner).
        self.refresh_mounts(cx);
        // The trash view has its own listing; the directory reconcile must not
        // overwrite it with the current directory contents. `in_flight` also
        // rejects a tick fired while the previous `read_entries` is still
        // running (a slow read can outlive the 10s interval); otherwise the
        // reads would pile up and accumulate stale snapshots/tasks.
        if !should_start_reconcile(
            self.reconcile_in_flight.is_some(),
            self.load.is_loading(),
            self.view,
        ) {
            return;
        }
        let generation = self.generation;
        // AU08: bind the guard to the read's generation *and* directory. A
        // slow read that outlives a reload or navigation must not clear a
        // newer guard or keep blocking future ticks.
        let token = (generation, self.cwd.clone());
        self.reconcile_in_flight = Some(token.clone());
        // Watch incrementals can rewrite `all_entries` while this read is in
        // flight without touching `generation`. Capture the listing revision
        // now so a stale snapshot is not re-applied over their edits (AS02).
        let listing_revision = self.listing_revision;
        let read_dir = token.1.clone();
        let task = cx.background_spawn(async move { read_entries_with_failures(&read_dir) });
        cx.spawn(async move |this, cx| {
            let outcome = match task.await {
                Ok(outcome) => outcome,
                Err(error) => {
                    // The reconcile is the fallback for watcher events we
                    // missed; surface its failure instead of silently losing
                    // it (second cross-review H-4).
                    let _ = this.update(cx, |this, cx| {
                        // Release the guard only when this completion still
                        // belongs to the dispatched token; a reload or
                        // navigation may have superseded it (AU08).
                        if reconcile_token_matches(&this.reconcile_in_flight, token.0, &token.1) {
                            this.reconcile_in_flight = None;
                        }
                        // AS03: the failure notice is a status write, but it is
                        // still a directory-reconcile result. Ctrl+F while the
                        // read is in flight must not let it overwrite the
                        // Search view's status, so use the same guard as the
                        // success branch (generation, loading and view).
                        if should_apply_reconcile(
                            this.view,
                            this.generation == generation,
                            this.load.is_loading(),
                        ) {
                            this.status = format!("{STATUS_RESCAN_FAILED}: {error}");
                            cx.notify();
                        }
                    });
                    return;
                }
            };
            let _ = this.update(cx, |this, cx| {
                // Release the in-flight guard before any early return so a
                // later tick can always dispatch a fresh reconcile. A stale
                // completion must not clear a newer read's token (AU08).
                if reconcile_token_matches(&this.reconcile_in_flight, token.0, &token.1) {
                    this.reconcile_in_flight = None;
                }
                // The view check is essential: `open_search` does not bump
                // `self.generation`, and search completion overwrites
                // `fingerprint`. Without it a reconcile dispatched before
                // Ctrl+F would land here with generation/loading still valid
                // and replace the live search results with directory entries.
                if !should_apply_reconcile(
                    this.view,
                    this.generation == generation,
                    this.load.is_loading(),
                ) {
                    return;
                }
                // AZ06: keep the skipped-entry set alongside the usable
                // listing so a partial read is not reported as a full success.
                let ReadEntriesOutcome { entries, failed } = outcome;
                // A changed fingerprint, or a stale error overlay that must
                // be dropped, re-applies the freshly read listing. When both
                // flags are false there is nothing to rebuild, but the read
                // itself still ended the RESCAN_FAILED hold (below).
                // `Loading` is never touched here (guarded above), so an
                // explicit reload that started after this read was dispatched
                // still wins.
                let clear_error = should_clear_error_on_reconcile(&this.load);
                let changed = fingerprint(&entries) != this.fingerprint;
                // AU09: consume the deferred flag on this read, at most once.
                // A suppressed watch batch may have changed the listing
                // without leaving a fingerprint difference (rename cycles).
                let forced = should_force_reapply_after_suppressed_watch(
                    this.needs_reapply_after_suppressed_watch,
                    changed,
                    clear_error,
                );
                this.needs_reapply_after_suppressed_watch = false;
                // A watch incremental that landed after this read started
                // rewrote `all_entries` without advancing `generation`. Its
                // edit must survive: do not re-apply the older snapshot.
                let listing_current =
                    listing_revision_is_current(this.listing_revision, listing_revision);
                let applied =
                    listing_current && should_apply_loaded_on_reconcile(changed, clear_error);
                if applied {
                    // `apply_loaded` rebuilds the view and recomputes the
                    // fingerprint itself, but does not touch `load`; the
                    // explicit transition below is still needed to drop the
                    // error overlay. Calling it once here covers both paths
                    // without a double-apply when both flags are true.
                    let needs_reload = this.apply_loaded(entries, generation);
                    if clear_error {
                        this.load = LoadState::Ready;
                    }
                    if needs_reload {
                        this.reload(cx);
                    }
                } else if forced || (clear_error && !listing_current) {
                    // A dropped watch batch forces exactly one fresh full
                    // reload: the snapshot above cannot be trusted to reflect
                    // it even when the fingerprint matches. The error branch
                    // re-reads too, unless this read predates a watch edit.
                    this.reload(cx);
                }
                // AA01(b): this is a successful read even when the fingerprint
                // did not change (changed=false, clear_error=false), so the
                // clear must sit outside the apply guard above. Keeping it here
                // ends the F6-36 hold on every successful reconcile read while
                // leaving `load`/`entries` handling to the guarded branch.
                let status_cleared = clear_rescan_failure_after_successful_read(&mut this.status);
                // AZ06: a read that skipped entries is only partially
                // successful. Applying the usable listing is still right, but
                // the status must not claim a clean full success.
                let partial = reconcile_partial_failure_status(&failed);
                if !partial.is_empty() {
                    this.status = partial;
                    cx.notify();
                }
                // A no-change/no-clear tick still has nothing to render; avoid
                // adding a 10s repaint just to run the status check.
                if applied || status_cleared {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Watcher events arrive on a background thread; this foreground loop
    /// coalesces bursts and applies incremental updates where possible.
    pub(super) fn spawn_watch_loop(
        &self,
        watch_rx: async_channel::Receiver<Vec<FsEvent>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Ok(events) = watch_rx.recv().await {
                let mut batch = vec![events];
                while let Ok(more) = watch_rx.try_recv() {
                    batch.push(more);
                }
                let updated = this.update(cx, |this, cx| {
                    if this.is_suppressed() || this.op_cancel.is_some() {
                        // AU09: the batch likely describes our own mutation,
                        // whose net fingerprint can be identical (rename
                        // cycles). Defer one unconditional full re-read to the
                        // next reconcile instead of losing the event outright.
                        this.needs_reapply_after_suppressed_watch = true;
                        return;
                    }
                    let search_view = this.view == ViewSource::Search;
                    if !search_view && this.view != ViewSource::Directory {
                        return;
                    }
                    let batch: Vec<FsEvent> = batch.into_iter().flatten().collect();
                    // AZ02: a Removed event for a watched root means the OS
                    // watch may be gone; re-arm before processing the batch.
                    if !search_view && this.rearm_watcher_after_removed_root(&batch, cx) {
                        return;
                    }
                    if search_view {
                        // A search result set is a snapshot: removals can be
                        // pruned by path, but any other event may have added
                        // or moved results the snapshot cannot represent.
                        // Search forbids reconcile/reload, so a stale notice
                        // is the only recovery (AU05).
                        let removed = removed_paths(&batch);
                        // AZ01: a removed directory also invalidates every
                        // cached result beneath it. Exact-match pruning would
                        // leave `sub/a.txt` behind with no stale notice.
                        let covered: std::collections::HashSet<PathBuf> = this
                            .all_entries
                            .iter()
                            .filter(|entry| {
                                removed
                                    .iter()
                                    .any(|path| removed_path_covers_result(path, &entry.path))
                            })
                            .map(|entry| entry.path.clone())
                            .collect();
                        let needs_stale =
                            search_view_watch_needs_stale(&batch) || !covered.is_empty();
                        let mut pruned = false;
                        if !covered.is_empty() {
                            let before = this.all_entries.len();
                            this.all_entries
                                .retain(|entry| !covered.contains(&entry.path));
                            for path in &covered {
                                this.search_lines.remove(path);
                            }
                            if this.all_entries.len() != before {
                                pruned = true;
                                this.bump_listing_revision();
                                let remaining: Vec<PathBuf> = this
                                    .all_entries
                                    .iter()
                                    .map(|entry| entry.path.clone())
                                    .collect();
                                this.selection.retain(&remaining);
                                this.apply_search_filter(cx);
                            }
                        }
                        if needs_stale || pruned {
                            // AC01/AB02: a watch notice is not a successful
                            // read. Compose the rescan-failure guard first so
                            // a held RESCAN_FAILED (with its F5 hint) survives;
                            // search_filter_status then prefixes a stale
                            // warning without duplicating it.
                            let summary = if needs_stale {
                                STATUS_SEARCH_STALE
                            } else {
                                STATUS_CHANGED
                            };
                            let reconciled = reconcile_aware_status(&this.status, summary);
                            this.status = search_filter_status(&this.status, reconciled);
                            cx.notify();
                        }
                        return;
                    }
                    if this.load.is_loading() {
                        // A reload's snapshot may predate these events. Mutating
                        // `all_entries` here would be undone when its callback
                        // replaces the vec with the stale snapshot (finding 2).
                        // Defer: that exact load re-issues itself on completion.
                        // Tying the flag to its generation (AS17) prevents a
                        // later load from consuming a stale watch event.
                        this.needs_reload_after_load = this.load.generation();
                        return;
                    }
                    if batch
                        .iter()
                        .any(|event| matches!(event, FsEvent::Rescan | FsEvent::Renamed { .. }))
                    {
                        // Z02: do not overwrite a pending rescan failure here.
                        this.status = reconcile_aware_status(&this.status, STATUS_CHANGED);
                        this.reload(cx);
                        return;
                    }
                    let keep = this.selected_entry().map(|entry| entry.path.clone());
                    let mut diff =
                        coalesce_watch_batch(&this.cwd, batch, crate::model::entry_for_path);
                    let mut changed = false;
                    if !diff.removed.is_empty() {
                        let before = this.all_entries.len();
                        this.all_entries
                            .retain(|entry| !diff.removed.contains(&entry.path));
                        changed |= this.all_entries.len() != before;
                    }
                    if !diff.upserts.is_empty() {
                        for slot in &mut this.all_entries {
                            if let Some(entry) = diff.upserts.remove(&slot.path) {
                                *slot = entry;
                                changed = true;
                            }
                        }
                        for entry in diff.upserts.into_values() {
                            this.all_entries.push(entry);
                            changed = true;
                        }
                    }
                    if changed {
                        this.bump_listing_revision();
                        this.fingerprint = fingerprint(&this.all_entries);
                        this.rebuild_view(keep);
                        // Z02: an incremental update is not a successful
                        // re-read; preserve a pending rescan failure here too.
                        this.status = reconcile_aware_status(&this.status, STATUS_CHANGED);
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn spawn_reconcile_loop(&mut self, cx: &mut Context<Self>) {
        let background = cx.background_executor().clone();
        let task_gen = self.reconcile_loop_state.begin_task();
        tracing::debug!(task_gen, "reconcile loop started");
        self.reconcile_loop_task = Some(cx.spawn(async move |this, cx| loop {
            let action = match this.update(cx, |this, _cx| {
                let action = this
                    .reconcile_loop_state
                    .on_tick(task_gen, this.window_active);
                if matches!(action, ReconcileTickAction::Pause) {
                    this.reconcile_loop_task = None;
                }
                action
            }) {
                Ok(action) => action,
                Err(_) => break,
            };
            let delay = match action {
                ReconcileTickAction::SleepAndReconcile {
                    delay,
                    inactive_streak,
                } => {
                    if inactive_streak > 0 {
                        tracing::debug!(
                            task_gen,
                            inactive_streak,
                            delay_secs = delay.as_secs(),
                            "reconcile loop backing off while window inactive"
                        );
                    }
                    delay
                }
                ReconcileTickAction::Pause => {
                    tracing::debug!(task_gen, "reconcile loop paused while window inactive");
                    break;
                }
                ReconcileTickAction::ExitStale => {
                    tracing::debug!(task_gen, "reconcile loop exiting after task replacement");
                    break;
                }
            };
            background.timer(delay).await;
            let keep_running = this.update(cx, |this, cx| {
                if !this.reconcile_loop_state.is_current_task(task_gen) {
                    return false;
                }
                this.reconcile(cx);
                true
            });
            if !matches!(keep_running, Ok(true)) {
                break;
            }
        }));
    }

    /// Track window focus changes so background reconcile backs off / pauses
    /// while unfocused and catches up cleanly on activation.
    pub(super) fn on_window_activation_changed(&mut self, active: bool, cx: &mut Context<Self>) {
        let was_active = self.window_active;
        let was_paused = self.reconcile_loop_state.paused;
        let streak = self.reconcile_loop_state.inactive_streak;
        self.window_active = active;
        if self
            .reconcile_loop_state
            .on_activation_changed(was_active, active)
            == ReconcileActivationAction::ResumeAndReplaceTask
        {
            tracing::debug!(
                was_paused,
                streak,
                "window reactivated; resuming reconcile loop with catch-up"
            );
            self.reconcile(cx);
            self.spawn_reconcile_loop(cx);
        }
    }

    /// Apply or debounce an edit to the toolbar directory name filter.
    pub(super) fn handle_dir_name_filter_input(
        &mut self,
        next: String,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
        match dir_name_filter_action(
            &self.dir_name_filter_text,
            &next,
            immediate,
            self.dir_name_filter_debounce_task.is_some(),
        ) {
            DirNameFilterAction::Noop => {}
            DirNameFilterAction::CancelPending => {
                self.dir_name_filter_debounce_task = None;
            }
            DirNameFilterAction::ApplyNow => {
                self.dir_name_filter_debounce_task = None;
                self.dir_name_filter_text = next;
                self.rebuild_view(None);
                cx.notify();
            }
            DirNameFilterAction::Debounce(delay) => {
                let timer = cx.background_executor().timer(delay);
                self.dir_name_filter_debounce_task = Some(cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |this, cx| {
                        this.dir_name_filter_debounce_task = None;
                        if this.dir_name_filter_text != next {
                            this.dir_name_filter_text = next;
                            this.rebuild_view(None);
                            cx.notify();
                        }
                    });
                }));
            }
        }
    }

    /// Whether events caused by our own trash/mkdir operations should be
    /// ignored for a short moment.
    pub(super) fn is_suppressed(&self) -> bool {
        self.suppress_until
            .is_some_and(|until| Instant::now() < until)
    }

    pub(super) fn suppress_for(&mut self, duration: Duration) {
        self.suppress_until = Some(Instant::now() + duration);
    }
}
