// SPDX-License-Identifier: AGPL-3.0-or-later
//! Recursive search, incremental filtering, and saved-search controller methods
//! for `Explorer`.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use gfe_core::model::{entry_for_path, fingerprint, is_hidden_name, sort_entries};
use gfe_core::search::{
    filter_results, merge_search_results_capped, name_matches, normalized_query, search_by_name,
    search_contents, search_roots, ContentSearchOptions, CountedPaths, SearchKind, SearchMode,
    SearchOptions, SearchResult, SearchScope,
};

use crate::load_state::LoadState;
use crate::search_summary::{
    search_summary_notices, walked_root_count, SearchRunStats, SEARCH_GLOBAL_CAP,
};
use crate::settings_status::{
    saved_search_save_status, settings_restoring_recent_search, settings_write_status,
};
use crate::strings::*;
use crate::transfer_ops::path_present;
use crate::view_routing::{
    clear_rescan_failure_after_successful_read, reconcile_aware_status, search_close_status,
    search_filter_status,
};
use crate::{Explorer, ViewSource};

impl Explorer {
    // ------------------------------------------------------------------- search

    /// Whether the toolbar directory-view incremental name filter owns focus.
    pub(super) fn dir_name_filter_focused(&self, window: &Window, cx: &App) -> bool {
        self.dir_name_filter
            .as_ref()
            .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Whether one of the search bar's text fields currently owns the keyboard.
    /// While typing, every key except Escape belongs to the input; once the
    /// result list (or the root) has focus, navigation can reach the keymap.
    pub(super) fn search_input_focused(&self, window: &Window, cx: &App) -> bool {
        [
            self.search.input.as_ref(),
            self.search.ext.as_ref(),
            self.search.name_filter.as_ref(),
            self.search.save_name.as_ref(),
            self.dir_name_filter.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Move keyboard focus to the search bar's optional name filter
    /// (Ctrl+Shift+F / `FocusSearchName`). Shared by normal keymap dispatch and
    /// the early Search-view handler so both paths behave identically.
    pub(super) fn focus_search_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.search.name_filter.clone() {
            let focus = input.read(cx).focus_handle(cx).clone();
            focus.focus(window, cx);
            cx.notify();
        } else {
            self.status = STATUS_SEARCH_NOT_OPEN.to_string();
            cx.notify();
        }
    }

    /// Open the search bar (Ctrl+F). Only available from the directory view.
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view == ViewSource::Search {
            if let Some(input) = &self.search.input {
                let focus = input.read(cx).focus_handle(cx).clone();
                focus.focus(window, cx);
            }
            return;
        }
        if self.view != ViewSource::Directory {
            self.status = STATUS_SEARCH_ONLY_DIRECTORY.to_string();
            cx.notify();
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe(&input, |this, _input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.run_search(cx);
            }
        });
        let ext_input = cx.new(|cx| InputState::new(window, cx));
        let ext_subscription =
            cx.subscribe(
                &ext_input,
                |this, _input, event: &InputEvent, cx| match event {
                    InputEvent::Change => this.apply_search_filter(cx),
                    InputEvent::PressEnter { .. } => this.run_search(cx),
                    _ => {}
                },
            );
        let focus = input.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
        self.search.input = Some(input);
        self.search.subscription = Some(subscription);
        self.search.ext = Some(ext_input);
        self.search.ext_subscription = Some(ext_subscription);
        let name_input = cx.new(|cx| InputState::new(window, cx));
        let name_subscription = cx.subscribe(
            &name_input,
            |this, _input, event: &InputEvent, cx| match event {
                InputEvent::Change => this.apply_search_filter(cx),
                InputEvent::PressEnter { .. } => this.run_search(cx),
                _ => {}
            },
        );
        self.search.name_filter = Some(name_input);
        self.search.name_filter_subscription = Some(name_subscription);
        // The save-name field is read when "保存" is clicked, but Enter must
        // work there too (G06). The subscription is bound to this input only,
        // so it cannot steal Enter from the query field's `run_search`.
        let save_name = cx.new(|cx| InputState::new(window, cx));
        let save_name_subscription =
            cx.subscribe(&save_name, |this, _input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save_current_search(cx);
                }
            });
        self.search.save_name = Some(save_name);
        self.search.save_name_subscription = Some(save_name_subscription);
        self.search.kind = SearchKind::All;
        self.search.mode = SearchMode::Name;
        self.search.scope = SearchScope::Current;
        self.search.query.clear();
        self.search.active_roots.clear();
        self.search.fell_back_to_cwd = false;
        self.search.last_stats = SearchRunStats::default();
        // BF06/BD18: advancing the generation alone does not stop an earlier
        // walk. Stop and drop it first so its cancellation flag, task and
        // running flag cannot outlive the generation they belonged to; the
        // same cleanup lives at the start of `run_search`.
        if let Some(cancel) = self.search.cancel.take() {
            cancel.store(true, Ordering::SeqCst);
        }
        self.search.task.take();
        self.search.running = false;
        self.search.generation = self.search.generation.wrapping_add(1);
        self.view = ViewSource::Search;
        self.selection.clear();
        self.selected = 0;
        self.status = STATUS_SEARCH_PROMPT.to_string();
        self.update_watcher();
        cx.notify();
    }

    /// Per-root result cap for a multi-root search.
    ///
    /// Every root gets the same share so an early root cannot starve later
    /// ones; `merge_search_results` applies the global cap afterwards. A
    /// single root keeps the full global budget.
    pub(super) fn per_root_cap(global_cap: usize, root_count: usize) -> usize {
        if root_count <= 1 {
            global_cap
        } else {
            // Divide the global cap fairly. Capping each root at 500 made a
            // 2-root search stop at 1000 even though the global cap was 2000
            // (third cross-review F6-07).
            global_cap.div_ceil(root_count).max(1)
        }
    }

    /// Roots that should be re-walked with the leftover global budget (BC08).
    /// Returns `(root_index, already_collected)`: the re-walk must start after
    /// `already_collected` matches, otherwise dedupe would drop every result
    /// and the unused budget would remain unused.
    pub(super) fn plan_root_rescans(
        batch_sizes: &[usize],
        per_root_cap: usize,
        global_cap: usize,
    ) -> Vec<(usize, usize)> {
        let total: usize = batch_sizes.iter().sum();
        if total >= global_cap {
            return Vec::new();
        }
        batch_sizes
            .iter()
            .enumerate()
            .filter(|(_, size)| **size >= per_root_cap)
            .map(|(index, size)| (index, *size))
            .collect()
    }

    /// Recursive search on the background executor (Enter in the search bar).
    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.search.input.clone() else {
            return;
        };
        let query = input.read(cx).value().trim().to_string();
        if query.is_empty() {
            self.status = STATUS_SEARCH_EMPTY_QUERY.to_string();
            cx.notify();
            return;
        }
        self.search.query = query.clone();
        // BP07: do NOT reset last_stats / active_roots here. The rows still on
        // screen belong to the previous walk and must keep their old roots and
        // stats until the new results are published together below.
        self.search.generation = self.search.generation.wrapping_add(1);
        let generation = self.search.generation;
        // Three layers guard against a stale result: the cooperative flag
        // stops the background walk, dropping the task discards its callback,
        // and the generation guard rejects anything still in flight.
        if let Some(cancel) = self.search.cancel.take() {
            cancel.store(true, Ordering::SeqCst);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.search.cancel = Some(cancel.clone());
        self.search.task.take();

        let include_hidden = self.settings.show_hidden;
        let mode = self.search.mode;
        let scope = self.search.scope;
        let tab_paths: Vec<PathBuf> = self.tabs.tabs().iter().map(|tab| tab.cwd.clone()).collect();
        let bookmarks = self.bookmarks.clone();
        let cwd = self.cwd.clone();
        let resolved = search_roots(scope, &cwd, &tab_paths, &bookmarks);
        let roots = resolved.roots;
        // BP07: hold the new root set for publication at completion, together
        // with the new results and their stats.
        let published_roots = roots.clone();
        let published_fell_back = resolved.fell_back_to_cwd;
        if resolved.fell_back_to_cwd {
            self.status = format!(
                "{SEARCH_IN_PROGRESS_LABEL}「{query}」（{}に有効な場所がないため現在のフォルダ）",
                scope.label()
            );
        } else if scope == SearchScope::Current {
            self.status = format!("{SEARCH_IN_PROGRESS_LABEL}「{query}」");
        } else {
            self.status = format!(
                "{SEARCH_IN_PROGRESS_LABEL}「{query}」（{} 箇所）",
                roots.len()
            );
        }
        cx.notify();
        let cancel_for_task = cancel.clone();
        let background = cx.background_spawn(async move {
            let per_root_cap = Self::per_root_cap(SEARCH_GLOBAL_CAP, roots.len());
            let skipped_large = Arc::new(AtomicUsize::new(0));
            let non_utf8 = Arc::new(AtomicUsize::new(0));
            // BD06: re-scans also expose oversized / non-UTF-8 files located
            // after the first walk's cap. Give each re-scan its own counter
            // (so the shared first-pass counters are not double-incremented)
            // and fold the totals into the summary afterwards.
            let rescan_skipped_large = Arc::new(AtomicUsize::new(0));
            let rescan_non_utf8 = Arc::new(AtomicUsize::new(0));
            // BH03: first pass and re-scans share one path set. A file already
            // reported by an earlier walk of the same root must not inflate the
            // folded total a second time.
            let counted_paths = Arc::new(Mutex::new(CountedPaths::default()));
            // BH17: report how many roots were actually walked, which can be
            // fewer than `active_roots` once the global cap or cancel hits.
            let mut walked_roots = 0usize;
            // BD15/BC/BG02: every walker invocation owns its own flag. A root
            // that hit its fair share in the first pass may be re-walked with
            // `skip` to collect the matches it dropped; a single shared flag
            // would keep reporting truncation after that re-scan recovered
            // them (e.g. the 1001st match). Only the flags of walks that still
            // describe the final result set are folded into the summary below.
            let merge_limit = AtomicBool::new(false);
            // One walker invocation. A non-zero `skip` means "continue a root
            // that already hit its fair share": the re-scan must return *new*
            // matches, not the ones already in `batches`.
            let run_root = |root: &PathBuf, cap: usize, skip: usize| {
                let call_limit = Arc::new(AtomicBool::new(false));
                let batch = match mode {
                    SearchMode::Name => search_by_name(
                        root,
                        &query,
                        SearchOptions {
                            include_hidden,
                            max_results: cap,
                            skip,
                            limit_reached: call_limit.clone(),
                            ..Default::default()
                        },
                        &cancel_for_task,
                    ),
                    SearchMode::Content => search_contents(
                        root,
                        &query,
                        ContentSearchOptions {
                            include_hidden,
                            max_results: cap,
                            skip,
                            skipped_large_files: if skip == 0 {
                                skipped_large.clone()
                            } else {
                                rescan_skipped_large.clone()
                            },
                            non_utf8_files: if skip == 0 {
                                non_utf8.clone()
                            } else {
                                rescan_non_utf8.clone()
                            },
                            limit_reached: call_limit.clone(),
                            counted_paths: Some(counted_paths.clone()),
                            ..Default::default()
                        },
                        &cancel_for_task,
                    ),
                };
                (batch, call_limit)
            };

            let mut batches: Vec<Vec<SearchResult>> = Vec::with_capacity(roots.len());
            let mut walk_flags: Vec<Arc<AtomicBool>> = Vec::with_capacity(roots.len());
            let mut total = 0usize;
            for root in &roots {
                if cancel_for_task.load(Ordering::SeqCst) || total >= SEARCH_GLOBAL_CAP {
                    break;
                }
                walked_roots += 1;
                let (batch, flag) = run_root(root, per_root_cap, 0);
                total += batch.len();
                batches.push(batch);
                walk_flags.push(flag);
            }
            // BC08: hand the unused budget to roots that hit their fair share.
            // Without this, a 2-root search with 5 and 5000 matches stops at
            // 1005 instead of 2000. Same cancel flag / generation as the walk.
            if total < SEARCH_GLOBAL_CAP {
                let batch_sizes: Vec<usize> = batches.iter().map(Vec::len).collect();
                for (index, already) in
                    Self::plan_root_rescans(&batch_sizes, per_root_cap, SEARCH_GLOBAL_CAP)
                {
                    if cancel_for_task.load(Ordering::SeqCst) || total >= SEARCH_GLOBAL_CAP {
                        break;
                    }
                    let remaining = SEARCH_GLOBAL_CAP - total;
                    let (extra, flag) = run_root(&roots[index], remaining, already);
                    total += extra.len();
                    batches.push(extra);
                    // This re-scan continued the root past its first-pass cap,
                    // so its flag supersedes the earlier one: the first-pass
                    // truncation was recovered and must not be reported.
                    walk_flags[index] = flag;
                }
            }
            let merged = merge_search_results_capped(batches, SEARCH_GLOBAL_CAP, &merge_limit);
            // BD15/BG02: `merged.len() >= cap` could not tell a full result set
            // from a truncated one; both cap paths now report explicitly, and
            // only after all re-scans have had a chance to recover overflow.
            let limit_reached = walk_flags.iter().any(|flag| flag.load(Ordering::SeqCst))
                || merge_limit.load(Ordering::SeqCst);
            let stats = SearchRunStats {
                limit_reached,
                skipped_large_files: skipped_large.load(Ordering::SeqCst)
                    + rescan_skipped_large.load(Ordering::SeqCst),
                non_utf8_files: non_utf8.load(Ordering::SeqCst)
                    + rescan_non_utf8.load(Ordering::SeqCst),
                walked_roots,
            };
            (merged, stats)
        });
        let task = cx.spawn(async move |this, cx| {
            let (entries, stats) = background.await;
            let _ = this.update(cx, |this, cx| {
                if this.search.generation != generation {
                    // BF22: no cleanup here, on purpose. A newer `run_search`
                    // has already bumped the generation, installed a fresh
                    // cancel/task and set `running = true`; clearing any of
                    // those from this superseded callback would drop the NEW
                    // search. Cleanup belongs at the start of the new run
                    // (`run_search`, and `open_search` per BF06), never on a
                    // generation-mismatch early return.
                    return;
                }
                // BP07: publish roots, stats and rows in the same update. An
                // F5 re-search used to swap active_roots at start while the old
                // rows were still on screen, so their badges named the NEW roots.
                this.search.active_roots = published_roots;
                this.search.fell_back_to_cwd = published_fell_back;
                this.search.last_stats = stats;
                this.load = LoadState::Ready;
                // AS04: re-running a query from the Search view (F5) is a
                // successful read too. Clear a held RESCAN_FAILED before
                // `apply_search_filter` composes the new result summary,
                // otherwise its guard would deliberately keep the red notice.
                clear_rescan_failure_after_successful_read(&mut this.status);
                this.search.task = None;
                this.search.cancel = None;
                // BB17: clear the dedicated progress flag with the task. Keep
                // the `load = Ready` normalization above: search runs while the
                // directory view is suspended, but dropping a stale in-flight
                // directory load stays desirable. It is not the search hint.
                this.search.running = false;
                this.search_lines = entries
                    .iter()
                    .filter_map(|result| {
                        result
                            .match_line
                            .map(|line| (result.entry.path.clone(), line))
                    })
                    .collect();
                this.all_entries = entries.into_iter().map(|result| result.entry).collect();
                this.bump_listing_revision();
                this.apply_search_filter(cx);
                // BH04: `apply_search_filter` owns the status bar. Capture the
                // completed search summary before touching settings so a write
                // failure can be merged into it instead of being lost in a log.
                let summary_status = this.status.clone();
                let snapshot = this.settings.clone();
                this.settings.record_search(&this.search.query);
                // `write_was_skipped()` covers read-only and ephemeral sessions,
                // both of which make `save()` a no-op. Log a real failure
                // instead of silently discarding the result (Bug L01).
                let saved = this.save_settings();
                if !saved && !this.settings.write_was_skipped() {
                    // BH04/BH13: disk still holds the old history. Do not keep a
                    // preview that would be lost on the next reload. BK01: revert
                    // only `recent_searches` (the sole field `record_search`
                    // touched); restoring the whole snapshot would rewind the
                    // disk sync performed by the refused `save_settings`.
                    this.settings = settings_restoring_recent_search(&snapshot, &this.settings);
                    tracing::error!(
                        reason = ?this.settings.last_save_error.get(),
                        changed_on_disk = this.settings.changed_on_disk.get(),
                        "failed to save search history"
                    );
                }
                let notice = settings_write_status(&this.settings, saved, true, String::new());
                this.status = if notice.is_empty() {
                    summary_status
                } else {
                    format!("{summary_status} {notice}")
                };
            });
        });
        self.search.task = Some(task);
        self.search.running = true;
    }

    /// Recompute the visible search results from the last search's entries
    /// (kind/extension filters). Does not re-run the search.
    pub(super) fn apply_search_filter(&mut self, cx: &mut Context<Self>) {
        let extension = self
            .search
            .ext
            .as_ref()
            .map(|input| input.read(cx).value().to_string());
        let name_filter = self
            .search
            .name_filter
            .as_ref()
            .map(|input| input.read(cx).value().to_string());
        let mut filtered = filter_results(
            &self.all_entries,
            self.search.kind,
            extension.as_deref(),
            name_filter.as_deref(),
        );
        // `all_entries` arrives path-sorted from the walker. Reuse the shared
        // comparator so the sort headers actually reorder search results,
        // keeping Directory and Search views consistent.
        sort_entries(&mut filtered, self.settings.sort.order());
        // BF08: capture the focused row *before* replacing `entries`, so the
        // same keep priority as `rebuild_view` is available afterwards.
        let keep = self.selected_entry().map(|entry| entry.path.clone());
        let paths: Vec<PathBuf> = filtered.iter().map(|entry| entry.path.clone()).collect();
        self.selection.retain(&paths);
        self.entries = filtered;
        // BK15: the watcher / reload paths fingerprint `all_entries`; use the
        // same unfiltered set here so a filter change cannot look like an
        // on-disk change (and the lost-update guard stays stable).
        self.fingerprint = fingerprint(&self.all_entries);
        if self.selection.is_empty() {
            if let Some(entry) = self.entries.first() {
                // Auto-selected search target, not a user pick.
                self.implicit_selection = true;
                self.selection.select_single(entry.path.clone());
            }
        }
        // BF08/F6-08: mirror `rebuild_view`'s priority — the row that had
        // focus, then the surviving selection's first path, then row 0. Using
        // only `selection.paths().first()` dropped the focused row whenever
        // the selection held a different (still surviving) path.
        self.selected = keep
            .and_then(|path| self.entries.iter().position(|entry| entry.path == path))
            .or_else(|| {
                self.selection
                    .paths()
                    .first()
                    .and_then(|path| self.entries.iter().position(|entry| &entry.path == path))
            })
            .unwrap_or(0);
        self.scroll_to_entry(self.selected);
        let mode_label = if self.search.mode == SearchMode::Content {
            "（内容）"
        } else {
            ""
        };
        let scope_label = match self.search.scope {
            SearchScope::Current => String::new(),
            scope => {
                if self.search.fell_back_to_cwd {
                    format!("・{}（現在のフォルダ）", scope.label())
                } else {
                    // BH17: show the roots that were really walked. A capped
                    // search can leave the tail of `active_roots` untouched.
                    let count =
                        walked_root_count(self.search.last_stats, self.search.active_roots.len());
                    if count > 0 {
                        format!("・{}（{} 箇所）", scope.label(), count)
                    } else {
                        format!("・{}", scope.label())
                    }
                }
            }
        };
        // BC09/BC10: make an incomplete search visible. These counters come
        // from the completed walk, so filtering the visible rows afterwards
        // does not hide the fact that the walk itself was bounded.
        let notices = search_summary_notices(self.search.last_stats);
        let summary = format!(
            "検索{mode_label}{scope_label}: 「{}」 {} 件{notices}",
            self.search.query,
            self.entries.len()
        );
        // AR01: a filter refresh is a watch-adjacent update, not a successful
        // read. Route it through the same RESCAN_FAILED guard as the watch
        // sites before applying the stale-warning prefix logic.
        self.status =
            search_filter_status(&self.status, reconcile_aware_status(&self.status, &summary));
        cx.notify();
    }

    /// BF05: repair the search snapshot after a successful undo/redo.
    ///
    /// `reload()` is a no-op in the Search view, so finishing an operation
    /// there otherwise leaves `all_entries` (and the summary built from it)
    /// describing the pre-operation tree. Mirror the trash-completion path:
    /// when the operation started in Search, patch the cached result set and
    /// recompute the visible rows with `apply_search_filter`; when the user
    /// switched to Search while it ran, flag the snapshot stale instead of
    /// guessing what the new result set should be (finding 3).
    pub(super) fn refresh_search_after_undo_redo(
        &mut self,
        cx: &mut Context<Self>,
        view_at_start: ViewSource,
        removed: &[PathBuf],
        restored: &[PathBuf],
    ) {
        if self.view != ViewSource::Search {
            self.reload(cx);
            return;
        }
        if view_at_start != ViewSource::Search {
            self.status = STATUS_SEARCH_STALE.to_string();
            cx.notify();
            return;
        }

        // BG08: undo/redo sets `pending_select` so the Directory listing can
        // focus the restored item. This Search patch never calls `apply_loaded`,
        // so leaving it set would leak into the selection of whichever
        // Directory listing is loaded after Search closes.
        self.pending_select.take();

        if !removed.is_empty() {
            self.all_entries
                .retain(|entry| !removed.contains(&entry.path));
        }
        // A restored path re-enters a name-mode result set only when it still
        // matches the query. Content-mode hits are left to the flagged
        // re-search: re-reading file contents here would be another walk.
        let needle = if self.search.mode == SearchMode::Name {
            normalized_query(&self.search.query)
        } else {
            None
        };
        for path in restored {
            if !path_present(path) || self.all_entries.iter().any(|entry| &entry.path == path) {
                continue;
            }
            if let Some(entry) = entry_for_path(path) {
                // BG09: mirror the walker's hidden filter. A restored dotfile
                // must not appear in the Search snapshot while hidden entries
                // are turned off; a later re-search would drop it anyway.
                if is_hidden_name(&entry.name_text) && !self.settings.show_hidden {
                    continue;
                }
                if needle
                    .as_deref()
                    .is_some_and(|needle| name_matches(&entry.name_text, needle))
                {
                    self.all_entries.push(entry);
                }
            }
        }
        self.bump_listing_revision();
        self.fingerprint = fingerprint(&self.all_entries);
        // The patch is not a fresh walk: keep the stale notice beside the
        // recomputed summary so the user knows to re-run the query.
        self.status = STATUS_SEARCH_STALE.to_string();
        self.apply_search_filter(cx);
    }

    /// Drop search state without touching the current view (used when
    /// navigating away).
    pub(super) fn clear_search(&mut self) {
        if let Some(cancel) = self.search.cancel.take() {
            cancel.store(true, Ordering::SeqCst);
        }
        self.search.task.take();
        self.search.running = false;
        // Invalidate completions already queued on the executor: a late search
        // callback checks only `search.generation`, so without this bump it
        // could overwrite `load = Ready` / `all_entries` while the directory
        // reload triggered by leaving the search view is in flight.
        self.search.generation = self.search.generation.wrapping_add(1);
        self.search.input = None;
        self.search.subscription = None;
        self.search.ext = None;
        self.search.ext_subscription = None;
        self.search.name_filter = None;
        self.search.name_filter_subscription = None;
        self.search.save_name = None;
        self.search.save_name_subscription = None;
        self.search.kind = SearchKind::All;
        self.search.mode = SearchMode::Name;
        self.search.scope = SearchScope::Current;
        self.search.query.clear();
        self.search.active_roots.clear();
        self.search.fell_back_to_cwd = false;
        self.search.last_stats = SearchRunStats::default();
        self.search_lines.clear();
    }

    pub(super) fn close_search(&mut self, cx: &mut Context<Self>) {
        if self.view != ViewSource::Search {
            return;
        }
        // BB17: snapshot the dedicated progress flag before `clear_search`
        // drops the task. Only a search that was actually running produces the
        // shared cancellation notice; closing an idle bar stays silent.
        let was_running = self.search.running;
        self.clear_search();
        self.view = ViewSource::Directory;
        self.selection.clear();
        self.selected = 0;
        self.status = search_close_status(was_running);
        // The search input is destroyed by `clear_search`; restore list focus
        // on the next render instead of leaving it on a removed element.
        self.restore_focus_next_frame();
        self.reload(cx);
    }

    /// Save the current query under the typed name (F6-49).
    pub(super) fn save_current_search(&mut self, cx: &mut Context<Self>) {
        let (Some(name_input), Some(query_input)) =
            (self.search.save_name.clone(), self.search.input.clone())
        else {
            return;
        };
        let name = name_input.read(cx).value().trim().to_string();
        let query = query_input.read(cx).value().trim().to_string();
        let stored = if name.is_empty() || query.is_empty() {
            false
        } else {
            self.settings.save_search(&name, &query)
        };
        let saved = if stored { self.save_settings() } else { true };
        self.status = if name.is_empty() {
            format!("{STATUS_ERROR_PREFIX}{STATUS_SAVED_SEARCH_NAME_REQUIRED}")
        } else if query.is_empty() {
            format!("{STATUS_ERROR_PREFIX}{STATUS_SAVED_SEARCH_QUERY_REQUIRED}")
        } else {
            settings_write_status(
                &self.settings,
                saved,
                // A rejected save (e.g. the max-search cap) never called
                // `save()`: keep the concrete rejection reason (I02).
                stored,
                saved_search_save_status(&name, stored),
            )
        };
        cx.notify();
    }

    /// Recall a saved search: load its query into the search input and run it
    /// with the currently selected mode/scope/filters (F6-49).
    pub(super) fn recall_saved_search(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(query) = self
            .settings
            .saved_search(name)
            .map(|search| search.query.clone())
        else {
            self.status = format!("保存検索{STATUS_NOT_FOUND_SUFFIX}: {name}");
            cx.notify();
            return;
        };
        if let Some(input) = self.search.input.clone() {
            input.update(cx, |state, cx| state.set_value(query, window, cx));
        }
        self.run_search(cx);
        // BF09: recalling from a saved-search chip must restore list focus as
        // the history chip does, otherwise arrow keys stay with the chip.
        self.restore_focus_next_frame();
    }

    /// Delete a saved search by name (F6-49).
    pub(super) fn delete_saved_search(&mut self, name: &str, cx: &mut Context<Self>) {
        let removed = self.settings.remove_search(name);
        let saved = if removed { self.save_settings() } else { true };
        self.status = if removed {
            settings_write_status(
                &self.settings,
                saved,
                true,
                format!("保存検索を削除しました: {name}"),
            )
        } else {
            format!("保存検索{STATUS_NOT_FOUND_SUFFIX}: {name}")
        };
        cx.notify();
    }
}
