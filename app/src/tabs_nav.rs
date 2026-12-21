// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tab management, directory navigation, and list/grid selection controllers for [`Explorer`].

use std::path::{Path, PathBuf};

use gpui_kit::*;

use crate::column_prefs::resize_column_width;
use crate::history::NavMode;
use crate::keymap::KeyMap;
use crate::list_ops::{capped_open_paths, middle_click_tab_dir, OPEN_SELECTED_CAP};
use crate::load_state::LoadState;
use crate::places::sidebar_destinations;
use crate::settings::{Settings, TabSession, ViewLayout, MAX_TABS};
use crate::settings_status::{
    set_view_status, settings_reconciled_after_save, settings_theme_resync_needed,
    settings_write_needs_rollback, settings_write_status,
};
use crate::status_format::format_open_path_error;
use crate::strings::*;
use crate::tabs::Tab;
use crate::view_routing::forward_enabled;
use crate::ViewSource;
use crate::{Explorer, COLUMN_WIDTH_SAVE_DEBOUNCE};
use gfe_core::model::{
    clamp_index, display_path, first_index, last_index, parent_dir, step_selection, Entry,
};

impl Explorer {
    // -------------------------------------------------------------------- tabs

    /// Pure admission check for adding a tab: tabs live in the directory view
    /// only, and `MAX_TABS` is a runtime invariant shared by all four
    /// tab-creating paths (BE01/BE08).
    pub(super) fn can_open_tab(&self) -> bool {
        self.view == ViewSource::Directory && self.tabs.can_open_tab()
    }

    /// Common view guard for every tab operation. Without it, tab actions
    /// pressed in the trash view silently switched back to Directory instead
    /// of being refused (BE08).
    pub(super) fn guard_tab_view(&mut self, cx: &mut Context<Self>) -> bool {
        if self.view == ViewSource::Directory {
            return true;
        }
        self.status = STATUS_TABS_ONLY_DIRECTORY.to_string();
        cx.notify();
        false
    }

    /// Shared cap guard. The canonical refusal text is emitted at the point
    /// where every path (new tab, middle click, preview, restore) is stopped.
    pub(super) fn guard_tab_cap(&mut self, cx: &mut Context<Self>) -> bool {
        if self.tabs.can_open_tab() {
            return true;
        }
        self.status = format!("{STATUS_MAX_TABS_PREFIX}{MAX_TABS}{STATUS_MAX_TABS_SUFFIX}");
        cx.notify();
        false
    }

    /// Admission guard for all four paths that add a tab. The view is checked
    /// first so the user sees the same message as for close/navigate tab
    /// actions; the cap check is shared with the other guards (BE01).
    pub(super) fn try_new_tab(&mut self, cx: &mut Context<Self>) -> bool {
        if self.can_open_tab() {
            return true;
        }
        if !self.guard_tab_view(cx) {
            return false;
        }
        self.guard_tab_cap(cx)
    }

    /// Persist the current directory/history into the active tab.
    pub(super) fn sync_active_tab(&mut self) {
        self.tabs.sync(self.cwd.clone(), self.history.clone());
    }

    /// Mirror the open tabs and the active index into settings (the caller
    /// saves the settings file). The full per-tab navigation history is kept
    /// in the primary window's session, not in the legacy path-only fields.
    pub(super) fn persist_tabs(&mut self) {
        if self.debug.ephemeral {
            return;
        }
        self.tabs.sync(self.cwd.clone(), self.history.clone());
        self.settings.tabs = self.tabs.tabs().iter().map(|tab| tab.cwd.clone()).collect();
        self.settings.active_tab = self.tabs.active_index();
        let window = self.settings.primary_window_mut();
        window.active_tab = self.tabs.active_index();
        window.tabs = self.tabs.tabs().iter().map(TabSession::from_tab).collect();
    }

    /// Save settings with this window's latest frame attached.
    ///
    /// All session writes go through here so the bounds observed in `render`
    /// (and the should-close hook) are persisted alongside tabs/history.
    pub(super) fn save_settings(&mut self) -> bool {
        if let Some(bounds) = self.window_bounds {
            self.settings.primary_window_mut().bounds = Some(bounds);
        }
        let saved = self.settings.save_with_reason().is_ok();
        // BH13: bookmarks, saved searches, last_dir/recent_dirs and tabs are
        // previewed in memory *before* this call, so a snapshot taken here is
        // the preview itself and restoring it is a no-op. On a real refusal the
        // persisted file (or, for ChangedOnDisk, another instance's newer file)
        // is the only source of truth for those fields: re-read it so a later
        // restart does not silently drop the preview that was never written.
        // The seven paths that snapshot before previewing still re-apply their
        // *previewed* fields in `rollback_settings`; both agree on disk fields
        // and on the live-only fingerprint/Cells (R2/BJ06/BJ07).
        if settings_write_needs_rollback(saved) && !self.settings.write_was_skipped() {
            // BK06: capture the live `theme_choice` / palette BEFORE the re-read
            // replaces `self.settings`; the resync decision compares the live
            // follow_system state against the reloaded one.
            let live_choice = self.settings.theme_choice;
            let live_palette = self.palette;
            self.settings = settings_reconciled_after_save(Settings::load(), &self.settings);
            self.keymap = KeyMap::from_settings(&self.settings);
            // R2/BJ05/BK06: the re-read can carry a different resolved `theme`
            // or a different `theme_choice` at the same resolved mode. The
            // palette / icon resolver / GPUI theme are derived state and this
            // method has no `Context`, so defer re-application to the next
            // render rather than leaving GPUI pinned when the reloaded choice
            // is `System` (or following when it is no longer `System`).
            if settings_theme_resync_needed(&live_palette, live_choice, &self.settings) {
                self.theme_resync_pending = true;
            }
        }
        saved
    }

    /// Load a tab's directory/history into the explorer. Returns whether the
    /// accompanying settings write succeeded so callers that add a success
    /// message can keep it from masking a save failure (Bug L01).
    pub(super) fn load_tab(&mut self, tab: Tab, cx: &mut Context<Self>) -> bool {
        self.clear_search();
        self.view = ViewSource::Directory;
        self.cwd = tab.cwd;
        self.history = tab.history;
        self.selection.clear();
        self.selected = 0;
        self.pending_select = None;
        self.pending_rename = None;
        self.load = LoadState::Ready;
        self.status.clear();
        self.settings.last_dir = Some(self.cwd.clone());
        self.settings.record_recent(&self.cwd);
        self.persist_tabs();
        let saved = self.save_settings();
        // `load_tab` clears the status above, so no success caption precedes
        // the write. Route through the shared helper anyway: in a read-only /
        // ephemeral session `save()` reports success without writing, and the
        // caller must see the dedicated notice (J01).
        self.status = settings_write_status(&self.settings, saved, true, String::new());
        self.clear_thumbnail_caches(cx);
        self.reload(cx);
        saved
    }

    pub(super) fn switch_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index == self.tabs.active_index() {
            return;
        }
        self.sync_active_tab();
        if let Some(tab) = self.tabs.activate(index) {
            self.load_tab(tab, cx);
        }
    }

    pub(super) fn new_tab(&mut self, cx: &mut Context<Self>) {
        if !self.try_new_tab(cx) {
            return;
        }
        self.sync_active_tab();
        self.tabs.new_tab(self.cwd.clone());
        let tab = self.tabs.active().clone();
        self.load_tab(tab, cx);
    }

    /// Open a new tab rooted at `path` (middle click on a row / grid cell).
    pub(super) fn new_tab_at(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.guard_tab_view(cx) {
            return;
        }
        if !path.is_dir() {
            self.status = format!("{STATUS_NOT_DIRECTORY}: {}", display_path(&path));
            cx.notify();
            return;
        }
        if !self.guard_tab_cap(cx) {
            return;
        }
        self.sync_active_tab();
        self.tabs.new_tab(path.clone());
        let tab = self.tabs.active().clone();
        let saved = self.load_tab(tab, cx);
        self.status = settings_write_status(
            &self.settings,
            saved,
            true,
            format!("新しいタブで開きました: {}", display_path(&path)),
        );
        cx.notify();
    }

    /// Shared middle-click handler for list rows and grid cells.
    pub(super) fn open_row_in_new_tab(this: &mut Self, index: usize, cx: &mut Context<Self>) {
        let Some(target) = this
            .entries
            .get(index)
            .map(|entry| middle_click_tab_dir(entry, &this.cwd))
        else {
            return;
        };
        this.new_tab_at(target, cx);
    }

    fn finish_tab_mutation(
        &mut self,
        active_tab: Tab,
        active_changed: bool,
        cx: &mut Context<Self>,
    ) {
        if active_changed {
            self.load_tab(active_tab, cx);
        } else {
            self.persist_tabs();
            let saved = self.save_settings();
            self.status = settings_write_status(&self.settings, saved, true, String::new());
            cx.notify();
        }
    }

    pub(super) fn close_tab(&mut self, cx: &mut Context<Self>) {
        let active = self.tabs.active_index();
        self.close_tab_at(active, cx);
    }

    pub(super) fn close_tab_at(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.guard_tab_view(cx) {
            return;
        }
        if self.tabs.len() <= 1 {
            self.status = STATUS_LAST_TAB.to_string();
            cx.notify();
            return;
        }
        self.sync_active_tab();
        if let Some((tab, active_changed)) = self.tabs.close_at(index) {
            self.finish_tab_mutation(tab, active_changed, cx);
        }
    }

    pub(super) fn close_other_tabs(&mut self, keep_index: usize, cx: &mut Context<Self>) {
        if !self.guard_tab_view(cx) {
            return;
        }
        if self.tabs.len() <= 1 {
            self.status = STATUS_LAST_TAB.to_string();
            cx.notify();
            return;
        }
        self.sync_active_tab();
        if let Some((tab, active_changed)) = self.tabs.close_others(keep_index) {
            self.finish_tab_mutation(tab, active_changed, cx);
        }
    }

    pub(super) fn close_tabs_to_left(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.guard_tab_view(cx) {
            return;
        }
        self.sync_active_tab();
        if let Some((tab, active_changed)) = self.tabs.close_to_left(index) {
            self.finish_tab_mutation(tab, active_changed, cx);
        }
    }

    pub(super) fn close_tabs_to_right(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.guard_tab_view(cx) {
            return;
        }
        self.sync_active_tab();
        if let Some((tab, active_changed)) = self.tabs.close_to_right(index) {
            self.finish_tab_mutation(tab, active_changed, cx);
        }
    }

    pub(super) fn duplicate_tab_at(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.try_new_tab(cx) {
            return;
        }
        self.sync_active_tab();
        if let Some(tab) = self.tabs.duplicate_at(index) {
            self.load_tab(tab, cx);
        }
    }

    pub(super) fn copy_tab_path(&mut self, index: usize, cx: &mut Context<Self>) {
        self.sync_active_tab();
        if let Some(path) = self.tabs.tabs().get(index).map(|tab| tab.cwd.clone()) {
            self.copy_path(path, cx);
        }
    }

    pub(super) fn open_tab_in_terminal(&mut self, index: usize, cx: &mut Context<Self>) {
        self.sync_active_tab();
        if let Some(path) = self.tabs.tabs().get(index).map(|tab| tab.cwd.clone()) {
            self.open_terminal(path, cx);
        }
    }

    pub(super) fn restore_closed_tab(&mut self, cx: &mut Context<Self>) {
        if !self.try_new_tab(cx) {
            return;
        }
        self.sync_active_tab();
        // The whole tab (cwd + history) is reinserted, so go_back() works
        // after Ctrl+Shift+T just as it does after a session restore (BE07).
        if let Some(tab) = self.tabs.restore_last_closed() {
            let cwd = tab.cwd.clone();
            let saved = self.load_tab(tab, cx);
            self.status = settings_write_status(
                &self.settings,
                saved,
                true,
                format!("{STATUS_TAB_RESTORED}: {}", display_path(&cwd)),
            );
        } else {
            self.status = STATUS_TAB_RESTORE_EMPTY.to_string();
        }
        cx.notify();
    }

    /// Scroll to the list row containing an entry. In icon-grid mode several
    /// entries share a row, so the list index differs from the entry index
    /// (third cross-review F6-10).
    pub(super) fn scroll_to_entry(&self, entry_index: usize) {
        let row = if self.settings.view == ViewLayout::Icons {
            entry_index / self.grid_column_count.max(1)
        } else {
            entry_index
        };
        self.scroll_handle
            .scroll_to_item(row, ScrollStrategy::Nearest);
    }

    pub(super) fn next_tab(&mut self, cx: &mut Context<Self>) {
        if !self.guard_tab_view(cx) {
            return;
        }
        self.sync_active_tab();
        let tab = self.tabs.next();
        self.load_tab(tab, cx);
    }

    pub(super) fn prev_tab(&mut self, cx: &mut Context<Self>) {
        if !self.guard_tab_view(cx) {
            return;
        }
        self.sync_active_tab();
        let tab = self.tabs.prev();
        self.load_tab(tab, cx);
    }

    pub(super) fn move_tab_left(&mut self, cx: &mut Context<Self>) {
        if !self.guard_tab_view(cx) {
            return;
        }
        self.sync_active_tab();
        if self.tabs.move_active_left() {
            self.persist_tabs();
            let saved = self.save_settings();
            self.status = settings_write_status(
                &self.settings,
                saved,
                true,
                STATUS_TAB_MOVED_LEFT.to_string(),
            );
            cx.notify();
        }
    }

    pub(super) fn move_tab_right(&mut self, cx: &mut Context<Self>) {
        if !self.guard_tab_view(cx) {
            return;
        }
        self.sync_active_tab();
        if self.tabs.move_active_right() {
            self.persist_tabs();
            let saved = self.save_settings();
            self.status = settings_write_status(
                &self.settings,
                saved,
                true,
                STATUS_TAB_MOVED_RIGHT.to_string(),
            );
            cx.notify();
        }
    }

    // ------------------------------------------------------------- navigation

    pub(super) fn set_cwd(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.clear_search();
        self.view = ViewSource::Directory;
        // AU08: a reconcile reading the previous directory must not keep the
        // guard set after navigation, even before `reload` runs below.
        self.reconcile_in_flight = None;
        if path == self.cwd {
            self.reload(cx);
            return;
        }
        self.cwd = path;
        self.selected = 0;
        self.pending_select = None;
        self.pending_rename = None;
        self.load = LoadState::Ready;
        self.status.clear();
        self.settings.last_dir = Some(self.cwd.clone());
        self.settings.record_recent(&self.cwd);
        self.persist_tabs();
        let saved = self.save_settings();
        // No success caption is shown by navigation itself; still surface a
        // skipped write (read-only / ephemeral session) instead of staying
        // silent (J01).
        self.status = settings_write_status(&self.settings, saved, true, String::new());
        self.clear_thumbnail_caches(cx);
        self.reload(cx);
    }

    pub(super) fn navigate_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.navigate_with_mode(path, NavMode::Push, cx);
    }

    pub(super) fn navigate_with_mode(
        &mut self,
        path: PathBuf,
        mode: NavMode,
        cx: &mut Context<Self>,
    ) {
        if path != self.cwd && !path.is_dir() {
            self.set_load_error(format!("{STATUS_NOT_DIRECTORY}: {}", display_path(&path)));
            cx.notify();
            return;
        }
        self.clear_search();
        self.view = ViewSource::Directory;
        if path == self.cwd {
            // Re-loading the same directory must not touch history.
            self.history.apply(self.cwd.clone(), path, NavMode::Replace);
            self.reload(cx);
            return;
        }
        self.history.apply(self.cwd.clone(), path.clone(), mode);
        self.set_cwd(path, cx);
    }

    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        if self.view == ViewSource::Trash {
            self.exit_trash(cx);
            return;
        }
        // Peek first: a missing target must leave cwd and history untouched.
        let Some(target) = self.history.peek_back(&self.cwd) else {
            return;
        };
        if !target.is_dir() {
            self.status = format!("{STATUS_TARGET_GONE}: {}", display_path(&target));
            cx.notify();
            return;
        }
        if let Some(committed) = self.history.apply(self.cwd.clone(), target, NavMode::Back) {
            self.set_cwd(committed, cx);
        }
    }

    pub(super) fn go_forward(&mut self, cx: &mut Context<Self>) {
        if !forward_enabled(self.view, self.history.can_go_forward()) {
            // In the trash view Forward is disabled rather than acting as a
            // second "exit trash" button (BE15). Back/Up still leave the trash.
            return;
        }
        // Peek first: a missing target must leave cwd and history untouched.
        let Some(target) = self.history.peek_forward(&self.cwd) else {
            return;
        };
        if !target.is_dir() {
            self.status = format!("{STATUS_TARGET_GONE}: {}", display_path(&target));
            cx.notify();
            return;
        }
        if let Some(committed) = self
            .history
            .apply(self.cwd.clone(), target, NavMode::Forward)
        {
            self.set_cwd(committed, cx);
        }
    }

    pub(super) fn go_parent(&mut self, cx: &mut Context<Self>) {
        if self.view == ViewSource::Trash {
            self.exit_trash(cx);
            return;
        }
        if let Some(parent) = parent_dir(&self.cwd) {
            if parent != self.cwd {
                self.navigate_with_mode(parent, NavMode::Up, cx);
            }
        }
    }

    pub(super) fn open_selected(&mut self, cx: &mut Context<Self>) {
        if self.view == ViewSource::Trash {
            self.restore_selected(cx);
            return;
        }
        // BM07: Enter must honour the whole multi-selection, not just the
        // focused row. Paths are captured up front (a directory open reloads
        // the listing), and the cap keeps an accidental Ctrl+A + Enter from
        // launching an unbounded number of external applications.
        let (paths, dropped) = capped_open_paths(&self.action_paths(), OPEN_SELECTED_CAP);
        for path in paths {
            self.open_path(path, cx);
        }
        if dropped > 0 {
            self.status =
                format!("上限 {OPEN_SELECTED_CAP} 件まで開きます（{dropped} 件を除外しました）");
            cx.notify();
        }
    }

    pub(super) fn open_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(path) = self.entries.get(index).map(|entry| entry.path.clone()) else {
            return;
        };
        self.open_path(path, cx);
    }

    /// Open a target by path. Resolved at click time (never captured by row
    /// index) so a watcher-driven re-sort cannot redirect the action.
    pub(super) fn open_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            Err(error) => {
                self.status = format_open_path_error(&path, &error);
                if error.kind() == std::io::ErrorKind::NotFound {
                    self.reload(cx);
                } else {
                    cx.notify();
                }
                return;
            }
        };
        if meta.is_dir() {
            self.navigate_to(path, cx);
        } else {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| display_path(&path));
            // Note: GPUI's `App::open_with_system` returns `()` (fire-and-forget);
            // pre-flight metadata errors above are caught and surfaced in `status`.
            cx.open_with_system(&path);
            self.status = format!("{name} {STATUS_OPENED_DEFAULT_SUFFIX}");
            cx.notify();
        }
    }

    // -------------------------------------------------------------- selection

    /// Select one row (plain click / arrow key) and move the keyboard cursor.
    pub(super) fn select_single_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let index = clamp_index(index, self.entries.len());
        self.implicit_selection = false;
        self.selected = index;
        if let Some(entry) = self.entries.get(index) {
            self.selection.select_single(entry.path.clone());
        } else {
            self.selection.clear();
        }
        if !self.entries.is_empty() {
            self.scroll_to_entry(index);
        }
        cx.notify();
    }

    /// Apply a click with Ctrl (toggle) or Shift (range) modifiers.
    pub(super) fn select_with_modifiers(
        &mut self,
        index: usize,
        control: bool,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        let index = clamp_index(index, self.entries.len());
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        self.implicit_selection = false;
        let path = entry.path.clone();
        let paths: Vec<PathBuf> = self
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect();
        if shift {
            self.selection.select_range(&paths, &path);
        } else if control {
            self.selection.toggle(path);
        } else {
            self.selection.select_single(path);
        }
        self.selected = index;
        self.scroll_to_entry(index);
        cx.notify();
    }

    /// BM09 / BN18: apply a column width changed by dragging its header
    /// boundary. During a drag this only updates memory and notifies; the disk
    /// write is debounced by [`Self::schedule_column_width_save`] so one drag
    /// produces one settings write instead of one per mouse-move event.
    pub(super) fn set_column_width(&mut self, key: &str, width: f32, cx: &mut Context<Self>) {
        if !crate::settings::is_known_column_key(key) {
            return;
        }
        let next = resize_column_width(width, 0.0);
        if self.settings.column_prefs.widths.get(key) == Some(&next) {
            return;
        }
        self.settings
            .column_prefs
            .widths
            .insert(key.to_string(), next);
        cx.notify();
        self.schedule_column_width_save(cx);
    }

    /// BN18: restart the debounce timer. Cancelling the previous `Task` drops
    /// its pending write, so rapid moves collapse into a single flush after the
    /// drag ends.
    pub(super) fn schedule_column_width_save(&mut self, cx: &mut Context<Self>) {
        let timer = cx.background_executor().timer(COLUMN_WIDTH_SAVE_DEBOUNCE);
        self.column_width_save_task = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| this.flush_column_widths(cx));
        }));
    }

    /// BN18: the single settings write for a finished column-width drag.
    /// Keeps the same preview/rollback pattern as `set_view`.
    pub(super) fn flush_column_widths(&mut self, cx: &mut Context<Self>) -> bool {
        let snapshot = self.settings.clone();
        let saved = self.save_settings();
        if settings_write_needs_rollback(saved) {
            self.rollback_settings(snapshot, cx);
        }
        cx.notify();
        saved
    }

    /// Switch between the details list and the icon grid (persisted).
    pub(super) fn set_view(&mut self, mode: ViewLayout, cx: &mut Context<Self>) {
        if self.settings.view == mode {
            return;
        }
        // Snapshot before previewing the view switch: a failed write leaves
        // disk at the old mode, so the in-memory value must be rolled back
        // before the next render can observe the preview (D13/H01).
        let snapshot = self.settings.clone();
        self.settings.view = mode;
        let saved = self.save_settings();
        if settings_write_needs_rollback(saved) {
            self.rollback_settings(snapshot, cx);
        }
        self.status = set_view_status(&self.settings, saved, mode);
        cx.notify();
    }

    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        self.implicit_selection = false;
        let paths: Vec<PathBuf> = self
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect();
        self.selection.select_all(&paths);
        cx.notify();
    }

    pub(super) fn move_selection(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        let next = step_selection(self.selected, self.entries.len(), delta);
        self.select_with_modifiers(next, false, extend, cx);
    }

    pub(super) fn select_first(&mut self, extend: bool, cx: &mut Context<Self>) {
        self.select_with_modifiers(first_index(self.entries.len()), false, extend, cx);
    }

    pub(super) fn select_last(&mut self, extend: bool, cx: &mut Context<Self>) {
        self.select_with_modifiers(last_index(self.entries.len()), false, extend, cx);
    }

    /// Paths a row's context menu / drag should act on, resolved at event
    /// time (#45): the whole selection when the row is part of it, otherwise
    /// just the row. Rendering must never build this per row.
    pub(super) fn batch_paths_for_row(&self, row_path: &Path) -> Vec<PathBuf> {
        if self.selection.contains(row_path) {
            self.selection.paths().to_vec()
        } else {
            vec![row_path.to_path_buf()]
        }
    }

    /// Paths an action (copy/cut/trash) should apply to: the multi-selection
    /// when non-empty, otherwise the focused row.
    pub(super) fn action_paths(&self) -> Vec<PathBuf> {
        if !self.selection.is_empty() {
            return self.selection.paths().to_vec();
        }
        self.entries
            .get(self.selected)
            .map(|entry| vec![entry.path.clone()])
            .unwrap_or_default()
    }

    pub(super) fn selected_entry(&self) -> Option<&Entry> {
        self.entries.get(self.selected)
    }

    /// U-07 / BM18: keyboard access to the sidebar. Sidebar rows are click-only
    /// (`on_click`) and have no per-row `FocusHandle`; Ctrl+Shift+L therefore
    /// walks the cached destinations directly. The first press still lands on
    /// Home, and repeated presses cycle through places, bookmarks, recent and
    /// mounts (Trash stays view-only).
    pub(super) fn focus_sidebar(&mut self, cx: &mut Context<Self>) {
        let destinations =
            sidebar_destinations(&self.places, &self.bookmarks, &self.recent, &self.mounts);
        if destinations.is_empty() {
            return;
        }
        let index = self.sidebar_focus_index % destinations.len();
        self.sidebar_focus_index = (index + 1) % destinations.len();
        self.navigate_to(destinations[index].clone(), cx);
    }

    /// U-08: toggle the focused row in the non-contiguous selection from the
    /// keyboard, i.e. the keyboard equivalent of Ctrl+click. Reuses the single
    /// modifier-aware selection path so Shift ranges keep working unchanged.
    pub(super) fn toggle_selection(&mut self, cx: &mut Context<Self>) {
        let selected = self.selected;
        self.select_with_modifiers(selected, true, false, cx);
    }

    /// Keyboard path for the context-menu "パスをコピー" action (Ctrl+Shift+C).
    /// Limitation (documented): "ファイルマネージャで表示" (reveal) and
    /// "ラベルを設定…" (set label) stay context-menu-only; adding a key action
    /// for each is deferred to keep this change scoped to one high-value one.
    pub(super) fn copy_path_for_selection(&mut self, cx: &mut Context<Self>) {
        let path = self.selected_entry().map(|entry| entry.path.clone());
        if let Some(path) = path {
            self.copy_path(path, cx);
        }
    }
}
