// SPDX-License-Identifier: AGPL-3.0-or-later
//! Render helpers, overlay dispatch, grid rows, and per-frame startup/focus/overlay hooks for [`Explorer`].

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::button::Button;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::empty_state::empty_state_message;
use crate::interaction::pending_rename_index;
use crate::modals::ActiveModal;
use crate::settings::ViewLayout;
use crate::strings::*;
use crate::transfer_ops::transfer_progress_status;
use crate::{Explorer, ViewSource};
use gfe_core::search::{SearchKind, SearchMode, SearchScope};

impl Explorer {
    // ------------------------------------------------------------------- render

    pub(super) fn overlay(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (message, hint) = empty_state_message(
            self.view,
            self.load.is_loading(),
            self.load.error_message(),
            self.all_entries.len(),
            self.entries.len(),
        )?;
        let p = self.palette;
        let is_error = self.load.error_message().is_some();
        let color = if is_error { p.red } else { p.muted };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .occlude()
                        .max_w(px(640.0))
                        .px_4()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .child(div().text_sm().text_color(rgb(color)).child(message))
                        .children(
                            hint.map(|hint| div().text_xs().text_color(rgb(p.muted)).child(hint)),
                        )
                        // BM06: an error must always offer the next action even
                        // when the failed directory itself cannot be listed.
                        .children(is_error.then(|| {
                            Button::new("overlay-go-parent")
                                .label(format!("{PARENT_FOLDER_LABEL}へ"))
                                .on_click(cx.listener(|this, _event, window, cx| {
                                    this.focus_handle.focus(window, cx);
                                    this.go_parent(cx);
                                }))
                        })),
                ),
        )
    }

    /// One row of the icon grid: up to `columns` cells.
    pub(super) fn grid_row(
        this: &mut Self,
        row_index: usize,
        columns: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let start = row_index.checked_mul(columns)?;
        if start >= this.entries.len() {
            return None;
        }
        let end = (start + columns).min(this.entries.len());
        let mut cells = Vec::with_capacity(end - start);
        for index in start..end {
            if let Some(cell) = Self::grid_cell(this, index, cx) {
                cells.push(cell);
            }
        }
        if cells.is_empty() {
            return None;
        }
        Some(
            div()
                .flex()
                .w_full()
                .items_start()
                .gap_2()
                .px_3()
                .py_1()
                .children(cells)
                .into_any_element(),
        )
    }

    /// Start the inline rename for a freshly created folder once its row has
    /// appeared in the loaded listing. Runs in both debug and release builds:
    /// unlike the screenshot hooks below this is a real workflow feature.
    pub(super) fn apply_pending_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.pending_rename.clone() else {
            return;
        };
        let index = pending_rename_index(
            self.load.is_loading(),
            self.renaming().is_some(),
            self.view == ViewSource::Directory,
            &self.entries,
            &path,
        );
        match index {
            Some(index) => {
                self.pending_rename = None;
                self.select_single_index(index, cx);
                // The rename input must keep focus even if an earlier dialog
                // scheduled a return of focus to the list.
                self.focus_list_on_next_render = false;
                self.start_rename(window, cx);
            }
            None => {
                // The folder disappeared (watcher/undo): never leave a stale
                // rename request queued forever. While another dialog owns the
                // keyboard, keep the request for the next render instead.
                if !self.load.is_loading()
                    && self.view == ViewSource::Directory
                    && self.renaming().is_none()
                {
                    self.pending_rename = None;
                }
            }
        }
    }

    /// Development hooks evaluated before the bar elements are built.
    ///
    /// Each hook clears its own flag, so it fires once per activation. Kept
    /// out of `render()` so the drawing path stays readable.
    pub(super) fn apply_startup_hooks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Debug hooks can perform real filesystem operations (trash, drop
        // external files, rename). Never run them in release builds even if a
        // GPUI_FE_DEBUG_* variable leaks into the environment (F6-03).
        #[cfg(not(debug_assertions))]
        {
            let _ = (window, cx);
            return;
        }
        #[cfg(debug_assertions)]
        if self.debug.open_trash_once && self.view == ViewSource::Directory {
            self.debug.open_trash_once = false;
            self.enter_trash(cx);
        }
        if self.debug.grid_once {
            self.debug.grid_once = false;
            self.settings.view = ViewLayout::Icons;
        }
        if self.debug.progress_once && !self.entries.is_empty() {
            self.debug.progress_once = false;
            self.op_progress = Some((35_000_000, 100_000_000));
            self.suppress_for(Duration::from_secs(30));
            // AF06: share the canonical progress wording with the real
            // transfer path instead of inlining the cancel hint.
            self.status = transfer_progress_status("コピー", 35_000_000, 100_000_000);
        }
        if self.debug.restore_trash_once
            && self.view == ViewSource::Trash
            && !self.load.is_loading()
            && !self.entries.is_empty()
        {
            self.debug.restore_trash_once = false;
            self.restore_selected(cx);
        }
        if self.debug.select_all_once && !self.entries.is_empty() && self.selection.len() <= 1 {
            self.debug.select_all_once = false;
            self.select_all(cx);
        }
        if self.debug.open_rename_once && !self.entries.is_empty() && self.renaming().is_none() {
            self.debug.open_rename_once = false;
            self.start_rename(window, cx);
        }
        if !self.load.is_loading() {
            if self.debug.properties_once && !self.load.is_loading() && !self.entries.is_empty() {
                self.debug.properties_once = false;
                let path = self.entries[0].path.clone();
                if self.debug.properties_size {
                    self.open_properties_with_size(path, cx);
                } else {
                    self.open_properties(path, cx);
                }
            }
            if let Some(path) = self.debug.drop_path.take() {
                let source = PathBuf::from(path);
                let target = self.debug.drop_target.take().and_then(|name| {
                    self.entries
                        .iter()
                        .find(|entry| entry.name_text == name && entry.is_dir)
                        .map(|entry| entry.path.clone())
                });
                match target {
                    Some(directory) => {
                        self.drop_external_into(directory, vec![source], cx);
                    }
                    None => self.drop_external(vec![source], cx),
                }
            }
        }
        #[cfg(debug_assertions)]
        if self.debug.tabs_once && self.view == ViewSource::Directory && !self.load.is_loading() {
            self.debug.tabs_once = false;
            self.sync_active_tab();
            if let Some(home) = dirs::home_dir() {
                self.tabs.new_tab(home);
            }
            self.tabs.new_tab(PathBuf::from("/"));
            let tab = self.tabs.active().clone();
            self.load_tab(tab, cx);
            if std::env::var("GPUI_FE_DEBUG_TAB_MOVE").is_ok_and(|value| value == "left") {
                self.move_tab_left(cx);
            }
        }
        #[cfg(debug_assertions)]
        if self.debug.search_once && self.view == ViewSource::Directory && !self.load.is_loading() {
            self.debug.search_once = false;
            let query =
                std::env::var("GPUI_FE_DEBUG_SEARCH_QUERY").unwrap_or_else(|_| "txt".to_string());
            self.open_search(window, cx);
            if let Ok(mode) = std::env::var("GPUI_FE_DEBUG_SEARCH_MODE") {
                if mode == "content" {
                    self.search.mode = SearchMode::Content;
                    self.search.kind = SearchKind::All;
                }
            }
            if let Ok(kind) = std::env::var("GPUI_FE_DEBUG_SEARCH_KIND") {
                self.search.kind = match kind.as_str() {
                    "files" => SearchKind::Files,
                    "dirs" => SearchKind::Dirs,
                    _ => SearchKind::All,
                };
            }
            if let Ok(scope) = std::env::var("GPUI_FE_DEBUG_SEARCH_SCOPE") {
                self.search.scope = match scope.as_str() {
                    "tabs" => SearchScope::OpenTabs,
                    "bookmarks" => SearchScope::Bookmarks,
                    _ => SearchScope::Current,
                };
            }
            if let Ok(extension) = std::env::var("GPUI_FE_DEBUG_SEARCH_EXT") {
                if let Some(ext) = self.search.ext.clone() {
                    ext.update(cx, |state, cx| {
                        state.set_value(extension.clone(), window, cx);
                    });
                }
            }
            if let Ok(name) = std::env::var("GPUI_FE_DEBUG_SEARCH_NAME") {
                if let Some(input) = self.search.name_filter.clone() {
                    input.update(cx, |state, cx| {
                        state.set_value(name.clone(), window, cx);
                    });
                }
            }
            if let Some(input) = self.search.input.clone() {
                input.update(cx, |state, cx| {
                    state.set_value(query.clone(), window, cx);
                });
            }
            self.run_search(cx);
        }
    }

    /// Development hooks evaluated after the bars and before the dialogs.
    /// Restore list focus one frame after a dialog closes. Debug hooks live in
    /// `apply_startup_hooks` (disabled in release), but focus restoration must
    /// work in every build (finding 1 of the feature review).
    pub(super) fn apply_focus_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_list_on_next_render {
            return;
        }
        self.focus_list_on_next_render = false;
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            // A dialog may have opened between scheduling and the next frame;
            // don't steal focus from its input in that case.
            let focus = weak
                .update(cx, |this, _cx| {
                    // Any active modal (including settings_ui, rename, location,
                    // preview, fuzzy, etc.) or Search input owns focus; a queued
                    // restore from an earlier dialog close must not steal it (F03/#46).
                    let busy = this.has_active_modal()
                        || this.view == ViewSource::Search
                        || this.search.input.is_some();
                    (!busy).then(|| this.focus_handle.clone())
                })
                .ok()
                .flatten();
            if let Some(focus) = focus {
                focus.focus(window, cx);
            }
        });
    }

    pub(super) fn apply_overlay_hooks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(debug_assertions))]
        {
            let _ = (window, cx);
            return;
        }
        #[cfg(debug_assertions)]
        if self.debug.help_once {
            self.debug.help_once = false;
            self.set_active_modal(Some(ActiveModal::Help), cx);
        }
        if self.debug.location_once && !self.load.is_loading() {
            self.debug.location_once = false;
            self.open_location(window, cx);
        }
        if self.debug.undo_history_once && !self.load.is_loading() {
            self.debug.undo_history_once = false;
            self.set_active_modal(Some(ActiveModal::UndoHistory), cx);
        }
        if self.debug.undo.is_some() && !self.load.is_loading() && !self.entries.is_empty() {
            let mode = self.debug.undo.take().unwrap_or_default();
            self.run_debug_undo(&mode, cx);
        }
        if self.debug.preview_once && !self.load.is_loading() && !self.entries.is_empty() {
            self.debug.preview_once = false;
            if let Some(entry) = self
                .entries
                .iter()
                .find(|entry| !entry.is_dir && !entry.is_symlink)
            {
                let path = entry.path.clone();
                let title = entry.name_text.clone();
                self.open_preview(path, title, cx);
            }
        }
    }
}
