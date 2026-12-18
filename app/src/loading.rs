// SPDX-License-Identifier: AGPL-3.0-or-later
//! Directory/trash loading, watcher synchronization, and sidebar list refresh for [`Explorer`].

use std::path::{Path, PathBuf};

use gpui_kit::*;

use crate::bookmark_ops::bookmark_toggle_rejection;
use crate::list_ops::directory_view_entries;
use crate::load_state::{error_state_with_fresh_generation, should_reload_after_load, LoadState};
use crate::reconcile::removed_hits_watched;
use crate::settings_status::settings_write_status;
use crate::status_format::trash_load_error_status;
use crate::strings::*;
use crate::trash_view;
use crate::view_routing::{clear_rescan_failure_after_successful_read, reload_reruns_search};
use crate::watcher::FsEvent;
use crate::{Explorer, ViewSource};
use gfe_core::model::{clamp_index, display_path, fingerprint, parent_dir, read_entries, Entry};

impl Explorer {
    // ---------------------------------------------------------------- loading

    /// BN06: the single reload path for F5 and the empty-area context menu.
    /// `reload()` deliberately no-ops in Search to protect the result listing,
    /// so that view re-runs the query instead (see `reload_reruns_search`).
    pub(super) fn reload_for_view(&mut self, cx: &mut Context<Self>) {
        if reload_reruns_search(self.view) {
            // BO07: F5 in a freshly opened, still empty search must keep the
            // input prompt. Running an empty query would replace it with the
            // "empty query" refusal, even though nothing was submitted.
            if self.search.query.is_empty() && !self.search.running {
                return;
            }
            self.run_search(cx);
        } else {
            self.reload(cx);
        }
    }

    /// Kick off an asynchronous directory read. The blocking `read_dir` runs
    /// on the GPUI background executor; the result is applied on the
    /// foreground executor only if it still belongs to the latest generation.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        // Search results are their own listing; reloading the cwd while the
        // search bar is open would replace them. The view is switched back to
        // Directory before `reload` when leaving search.
        if self.view == ViewSource::Search {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        // AS17: the superseded load's deferred flag is obsolete — the read
        // about to start already includes the watcher's edit.
        self.needs_reload_after_load = None;
        // AU08/AU09: this new generation supersedes any reconcile token in
        // flight, and the fresh read already covers a suppressed watch batch.
        self.reconcile_in_flight = None;
        self.needs_reapply_after_suppressed_watch = false;
        let generation = self.generation;
        self.load = LoadState::Loading { generation };
        self.refresh_places();
        self.refresh_mounts(cx);
        self.refresh_recent();
        self.refresh_bookmarks();
        self.update_watcher();
        if self.view == ViewSource::Trash {
            self.reload_trash(cx);
            return;
        }
        let dir = self.cwd.clone();
        // Drop the previous waiter: cancelling its Task discards the stale
        // result; the generation check is the second line of defence.
        self.load_task.take();
        let background = cx.background_spawn(async move { read_entries(&dir) });
        let task = cx.spawn(async move |this, cx| {
            let result = background.await;
            let _ = this.update(cx, |this, cx| {
                if this.load.generation() != Some(generation) {
                    return;
                }
                this.load = LoadState::Ready;
                match result {
                    Ok(entries) => {
                        let needs_reload = this.apply_loaded(entries, generation);
                        // AA01(a): F5 is a fresh read as well. End the F6-36
                        // RESCAN_FAILED hold here too, not only on reconcile;
                        // the helper leaves other success notices untouched.
                        clear_rescan_failure_after_successful_read(&mut this.status);
                        if needs_reload {
                            // Re-read after events that landed past this
                            // snapshot (finding 2). Bumps generation so this
                            // callback's own result cannot land twice.
                            this.reload(cx);
                        }
                        // Keep self-operation notifications ("ゴミ箱へ移動しました",
                        // "フォルダを作成しました", "変更を検出しました") visible; they are
                        // replaced by the next action's message.
                    }
                    Err(error) => {
                        this.all_entries.clear();
                        this.bump_listing_revision();
                        this.entries.clear();
                        // Keep the fingerprint in sync with the cleared listing.
                        // Otherwise it still describes the last successful load,
                        // so a later reconcile whose read matches that load sees
                        // `changed == false` and skips the reload. Defence in
                        // depth alongside the explicit clear-error re-apply.
                        this.fingerprint = fingerprint(&this.all_entries);
                        this.selected = 0;
                        this.selection.clear();
                        this.status.clear();
                        this.load = LoadState::Error {
                            generation,
                            error: error.message_ja(),
                        };
                    }
                }
                cx.notify();
            });
        });
        self.load_task = Some(task);
        cx.notify();
    }

    /// Set a load error from a path outside the reload callback.
    ///
    /// All such sites go through here so the generation is always advanced and
    /// any reload already in flight is invalidated (finding 1). The error
    /// raised *inside* the reload callback keeps its captured generation and is
    /// deliberately not routed through this helper.
    pub(super) fn set_load_error(&mut self, error: String) {
        self.load = error_state_with_fresh_generation(&mut self.generation, error);
        // AS17: that helper advances `generation`, so any flag deferred for a
        // now-superseded load must be dropped here as well.
        self.needs_reload_after_load = None;
        // The generation advanced again, so an in-flight reconcile carries a
        // stale token and must not block the next tick (AU08).
        self.reconcile_in_flight = None;
    }

    /// Load the system trash into the virtual listing (background executor).
    pub(super) fn reload_trash(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation;
        self.load = LoadState::Loading { generation };
        self.load_task.take();
        let background = cx.background_spawn(async move { trash_view::list() });
        let task = cx.spawn(async move |this, cx| {
            let result = background.await;
            let _ = this.update(cx, |this, cx| {
                if this.load.generation() != Some(generation) {
                    return;
                }
                this.load = LoadState::Ready;
                match result {
                    Ok(items) => {
                        this.trash_items = items;
                        this.apply_trash_loaded();
                        // AB06: Trash の F5 再読込も成功読み込みなので、保持中の
                        // RESCAN_FAILED を解除する。ヘルパーは RESCAN_FAILED
                        // 以外のステータスを変更しない。
                        clear_rescan_failure_after_successful_read(&mut this.status);
                    }
                    Err(error) => {
                        this.trash_items.clear();
                        this.all_entries.clear();
                        this.bump_listing_revision();
                        this.entries.clear();
                        this.selected = 0;
                        this.selection.clear();
                        this.load = LoadState::Error {
                            generation,
                            error: trash_load_error_status(&error),
                        };
                    }
                }
                cx.notify();
            });
        });
        self.load_task = Some(task);
        cx.notify();
    }

    /// Map trash items to rows without applying the directory hidden/sort
    /// filters (the trash is always newest-first).
    pub(super) fn apply_trash_loaded(&mut self) {
        let keep = self
            .entries
            .get(self.selected)
            .map(|entry| entry.path.clone());
        let entries = trash_view::entries_from_items(&self.trash_items);
        let paths: Vec<PathBuf> = entries.iter().map(|entry| entry.path.clone()).collect();
        self.selection.retain(&paths);
        let focused = keep
            .and_then(|path| paths.iter().position(|candidate| candidate == &path))
            .or_else(|| {
                self.selection
                    .paths()
                    .first()
                    .and_then(|path| paths.iter().position(|candidate| candidate == path))
            })
            .unwrap_or(0);
        self.all_entries = entries.clone();
        self.bump_listing_revision();
        self.entries = entries;
        self.fingerprint = fingerprint(&self.all_entries);
        self.selected = clamp_index(focused, self.entries.len());
        if self.selection.is_empty() {
            if let Some(entry) = self.entries.get(self.selected) {
                // Keyboard ops need a target, but the user picked nothing:
                // mark it implicit so the bar says "カーソル:".
                self.implicit_selection = true;
                self.selection.select_single(entry.path.clone());
            }
        }
        if !self.entries.is_empty() {
            self.scroll_to_entry(self.selected);
        }
        self.refresh_secondary_pane_view();
    }

    pub(super) fn enter_trash(&mut self, cx: &mut Context<Self>) {
        if self.view == ViewSource::Trash {
            self.reload(cx);
            return;
        }
        self.clear_search();
        self.view = ViewSource::Trash;
        self.selection.clear();
        self.selected = 0;
        self.pending_select = None;
        self.pending_rename = None;
        self.status = STATUS_TRASH_LOADING.to_string();
        self.reload(cx);
    }

    pub(super) fn exit_trash(&mut self, cx: &mut Context<Self>) {
        if self.view != ViewSource::Trash {
            return;
        }
        self.view = ViewSource::Directory;
        self.selection.clear();
        self.selected = 0;
        self.status.clear();
        self.reload(cx);
    }

    /// Record that `all_entries` was replaced or edited. Every mutation site
    /// calls this so a reconcile dispatched earlier can detect a newer listing.
    pub(super) fn bump_listing_revision(&mut self) {
        self.listing_revision = self.listing_revision.wrapping_add(1);
    }

    /// Apply a freshly loaded listing, keeping the selection on the same path
    /// when possible and honouring `pending_select` (new folder).
    ///
    /// Returns `true` when a watcher event was deferred for this exact load;
    /// the caller must then trigger a fresh reload so it is not lost to this
    /// snapshot (finding 2). A flag from a superseded generation is ignored.
    pub(super) fn apply_loaded(&mut self, entries: Vec<Entry>, generation: u64) -> bool {
        let keep = self
            .pending_select
            .take()
            .or_else(|| self.selected_entry().map(|entry| entry.path.clone()));
        self.all_entries = entries;
        self.bump_listing_revision();
        self.fingerprint = fingerprint(&self.all_entries);
        self.rebuild_view(keep);
        let needs_reload = should_reload_after_load(self.needs_reload_after_load, generation);
        if needs_reload {
            self.needs_reload_after_load = None;
        }
        needs_reload
    }

    /// Re-filter and re-sort the cached listing.
    pub(super) fn rebuild_view(&mut self, keep: Option<PathBuf>) {
        let order = self.settings.sort.order();
        let name_filter = (self.view == ViewSource::Directory)
            .then_some(self.dir_name_filter_text.as_str())
            .filter(|value| !value.trim().is_empty());
        let view = directory_view_entries(
            &self.all_entries,
            self.settings.show_hidden,
            order,
            name_filter,
        );
        let paths: Vec<PathBuf> = view.iter().map(|entry| entry.path.clone()).collect();
        // Paths are the stable key: keep what still exists after a reload and
        // drop the rest, then derive the focused row.
        self.selection.retain(&paths);
        let focused = keep
            .and_then(|path| paths.iter().position(|candidate| candidate == &path))
            .or_else(|| {
                self.selection
                    .paths()
                    .first()
                    .and_then(|path| paths.iter().position(|candidate| candidate == path))
            })
            .unwrap_or(0);
        self.entries = view;
        self.selected = clamp_index(focused, self.entries.len());
        if self.selection.is_empty() {
            if let Some(entry) = self.entries.get(self.selected) {
                // Keyboard ops need a target, but the user picked nothing:
                // mark it implicit so the bar says "カーソル:".
                self.implicit_selection = true;
                self.selection.select_single(entry.path.clone());
            }
        }
        if !self.entries.is_empty() {
            self.scroll_to_entry(self.selected);
        }
    }

    /// Offsets of the watched directories: current dir + its parent
    /// (non-recursive), so renames/moves performed by file managers that only
    /// touch the directory entry itself still refresh the list.
    pub(super) fn watched_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.cwd.clone()];
        if let Some(parent) = parent_dir(&self.cwd) {
            if parent != self.cwd {
                dirs.push(parent);
            }
        }
        dirs
    }

    pub(super) fn update_watcher(&mut self) {
        let dirs = if self.view == ViewSource::Directory {
            self.watched_dirs()
        } else {
            Vec::new()
        };
        self.watcher.watch(&dirs);
    }

    /// Re-arm the OS watcher when a watched root was reported as removed.
    ///
    /// Without invalidation `DirWatcher::watch` short-circuits on its stale
    /// `watched` set and the lost OS watch is never restored. Invalidate first,
    /// re-register the current dirs, then reload once so the vanished path is
    /// reflected in the listing immediately (AZ02). Returns whether a rearm
    /// happened so the caller can skip the rest of the batch.
    pub(super) fn rearm_watcher_after_removed_root(
        &mut self,
        events: &[FsEvent],
        cx: &mut Context<Self>,
    ) -> bool {
        let watched = self.watcher.watched_paths().to_vec();
        if !removed_hits_watched(events, &watched) {
            return false;
        }
        self.watcher.invalidate();
        self.update_watcher();
        self.reload(cx);
        true
    }

    /// Re-check whether the cached sidebar places exist. Called from `reload`
    /// only — never from `render`.
    pub(super) fn refresh_places(&mut self) {
        for place in &mut self.places {
            if place.trash {
                place.exists = true;
            } else {
                place.exists = place.path.as_ref().is_some_and(|target| target.is_dir());
            }
        }
    }

    /// Re-check which recent directories still exist for the **display cache**
    /// only. The persisted `settings.recent_dirs` must survive a temporarily
    /// missing directory (e.g. an unmounted drive) so it reappears when back.
    /// Called from `reload` only — never from render.
    pub(super) fn refresh_recent(&mut self) {
        self.recent = self
            .settings
            .recent_dirs
            .iter()
            .filter(|path| path.is_dir())
            .cloned()
            .collect();
    }

    /// Re-check which bookmarks still exist for the display cache only; keep
    /// `settings.bookmarks` intact (see [`Self::refresh_recent`]). Called from
    /// `reload` only — never from render.
    pub(super) fn refresh_bookmarks(&mut self) {
        self.bookmarks = self
            .settings
            .bookmarks
            .iter()
            .filter(|path| path.is_dir())
            .cloned()
            .collect();
    }

    /// Toggle a bookmark for the current directory (Ctrl+D).
    pub(super) fn toggle_current_bookmark(&mut self, cx: &mut Context<Self>) {
        if self.view != ViewSource::Directory {
            self.status = STATUS_BOOKMARKS_ONLY_DIRECTORY.to_string();
            cx.notify();
            return;
        }
        let path = self.cwd.clone();
        // A non-UTF-8 path is rejected by `toggle_bookmark` (sane_path), which
        // would trip the assertion below in debug and show a false "removed"
        // message in release. Refuse it before any state is touched.
        if let Some(status) = bookmark_toggle_rejection(&path) {
            self.status = status;
            cx.notify();
            return;
        }
        let was_bookmarked = self.settings.is_bookmarked(&path);
        let added = self.settings.toggle_bookmark(&path);
        debug_assert_eq!(added, !was_bookmarked);
        let saved = self.save_settings();
        self.refresh_bookmarks();
        self.status = settings_write_status(
            &self.settings,
            saved,
            true,
            if added {
                format!("ブックマークに追加しました: {}", display_path(&path))
            } else {
                format!("ブックマークを解除しました: {}", display_path(&path))
            },
        );
        cx.notify();
    }

    /// Toggle a bookmark for an arbitrary directory row (F6-49). The sidebar
    /// cache is refreshed immediately so the label UI sees the new entry.
    pub(super) fn toggle_bookmark_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        if path.as_os_str().is_empty() {
            return;
        }
        // Mirror `toggle_current_bookmark`: a non-UTF-8 path would be rejected
        // by `toggle_bookmark` and produce a false "removed" status below.
        if let Some(status) = bookmark_toggle_rejection(path) {
            self.status = status;
            cx.notify();
            return;
        }
        let added = self.settings.toggle_bookmark(path);
        let saved = self.save_settings();
        self.refresh_bookmarks();
        self.status = settings_write_status(
            &self.settings,
            saved,
            true,
            if added {
                format!("ブックマークに追加しました: {}", display_path(path))
            } else {
                format!("ブックマークを解除しました: {}", display_path(path))
            },
        );
        cx.notify();
    }
}
