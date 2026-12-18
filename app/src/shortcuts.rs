// SPDX-License-Identifier: AGPL-3.0-or-later
//! Keyboard shortcut and modal key dispatch methods for `Explorer`.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::interaction::{trash_delete_status, trash_key_action, TrashKeyAction};
use crate::keymap::KeyAction;
use crate::layout::{LIST_CHROME_HEIGHT_PX, ROW_HEIGHT_PX};
use crate::modals::{ActiveModal, ModalKind};
use crate::preview;
use crate::settings::{ViewLayout, WindowBoundsState};
use crate::settings_nav::{
    settings_row_key_is_bare, settings_sort_next, settings_tab_from_digit_key,
};
use crate::settings_ui::{
    settings_row_is_visible, settings_row_shortcut, SettingsRowValues, SettingsTab,
    SettingsUiAction, SettingsUiHost,
};
use crate::strings::*;
use crate::view_routing::{
    focus_search_name_key_reaches_dispatch, search_view_key_reaches_dispatch,
    search_view_key_reaches_keymap, undo_history_key_closes,
};
use crate::{Explorer, ViewSource};

impl Explorer {
    // --------------------------------------------------------------- shortcuts

    pub(super) fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let modifiers = &event.keystroke.modifiers;
        // #46: single-source exclusive modal dispatch. Every open modal owns
        // keyboard events before F1 or the main keymap can fire.
        if let Some(modal_kind) = self.active_modal_kind() {
            match modal_kind {
                ModalKind::Renaming => {
                    // While the rename dialog is open the text input owns most keys;
                    // only Escape is handled here (Enter arrives as `InputEvent::PressEnter`).
                    if key == "escape" {
                        self.cancel_rename(window, cx);
                    }
                }
                ModalKind::LabelEditor => {
                    // The label input owns keys while open; only Escape closes it.
                    if key == "escape" {
                        self.close_label_editor(cx);
                    }
                }
                ModalKind::TerminalCommandEditor => {
                    // The command input owns keys while open; only Escape closes it.
                    if key == "escape" {
                        self.close_terminal_command_settings(window, cx);
                    }
                }
                ModalKind::KeymapEditor => {
                    // The keymap input owns keys while open; only Escape closes it.
                    // Enter arrives as `InputEvent::PressEnter`.
                    if key == "escape" {
                        self.close_keymap_settings(window, cx);
                    }
                }
                ModalKind::SettingsUi => {
                    // The preferences card owns the keyboard; its inputs receive typing.
                    // Escape cancels and Enter saves (unless IME composition is active),
                    // reusing the same action handler as the footer buttons.
                    //
                    // The main keymap binds Ctrl+Tab / Ctrl+Shift+Tab to NextTab /
                    // PrevTab, but that dispatch is unreachable while this guard holds.
                    // Reuse the chords here to step through the five settings pages
                    // instead; no settings action claimed them before (G08).
                    if key == "tab" && modifiers.control {
                        let delta = if modifiers.shift { -1 } else { 1 };
                        self.cycle_settings_tab(delta, cx);
                        return;
                    }
                    // N05: compute input focus once, ahead of Alt+S and the row
                    // shortcuts, so neither can fire while a settings text input owns
                    // the keystroke. Tab / Escape / Enter below keep their original
                    // handling and deliberately ignore this flag.
                    let typing = self.settings_ui().is_some_and(|state| {
                        [
                            Some(&state.search_input),
                            Some(&state.keymap_input),
                            Some(&state.terminal_input),
                        ]
                        .into_iter()
                        .flatten()
                        .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
                    });
                    // I05: bare Tab / Shift+Tab cycles focus through the visible
                    // controls (search box, the active tab's text editor when present,
                    // then the Cancel/Save buttons). Ctrl+Tab above still switches pages.
                    if key == "tab" {
                        if let Some(state) = self.settings_ui() {
                            state.cycle_focus(window, cx, modifiers.shift);
                        }
                        return;
                    }
                    // K07: Alt+1..Alt+5 jump straight to a page.
                    if modifiers.alt && !modifiers.control {
                        if let Some(tab) = settings_tab_from_digit_key(key) {
                            self.on_settings_action(SettingsUiAction::Tab(tab), cx);
                            return;
                        }
                        // K08: RadioGroup/Switch are not in the Tab focus cycle, so
                        // the Files-tab sort order gets its own direct chord.
                        if key == "s" && !typing {
                            let next_sort = self
                                .settings_ui()
                                .filter(|state| state.tab == SettingsTab::Files)
                                .map(|state| settings_sort_next(&state.sort_choice));
                            if let Some(next_sort) = next_sort {
                                self.on_settings_action(
                                    SettingsUiAction::SetSort(next_sort.to_string()),
                                    cx,
                                );
                                return;
                            }
                        }
                    }
                    // M08: single-letter shortcuts for settings rows outside the Tab
                    // focus cycle (theme / view / hidden).
                    let bare = settings_row_key_is_bare(modifiers);
                    let row_shortcut = if bare && !typing {
                        self.settings_ui().and_then(|state| {
                            let query = state.search_input.read(cx).value().to_string();
                            if !settings_row_is_visible(state.tab, key, &query) {
                                return None;
                            }
                            let values = SettingsRowValues {
                                theme: &state.theme_choice,
                                view: &state.view_choice,
                                hidden: state.show_hidden,
                                thumbnails: state.show_thumbnails,
                                default_app_icons: state.use_default_app_icons,
                            };
                            settings_row_shortcut(state.tab, key, values)
                        })
                    } else {
                        None
                    };
                    if let Some(action) = row_shortcut {
                        self.on_settings_action(action, cx);
                        return;
                    }
                    match key {
                        "escape" => self.dismiss_settings_ui(cx),
                        "space" if !typing => {
                            let action = self
                                .settings_ui()
                                .and_then(|state| state.focused_column_action(window));
                            if let Some(action) = action {
                                self.on_settings_action(action, cx);
                                if let Some(state) = self.settings_ui() {
                                    state.relocate_disabled_column_focus(window, cx);
                                }
                            }
                        }
                        "enter" => {
                            let action = self
                                .settings_ui()
                                .and_then(|state| state.enter_action(window, cx));
                            if let Some(action) = action {
                                match action {
                                    SettingsUiAction::Cancel => self.dismiss_settings_ui(cx),
                                    other => {
                                        self.on_settings_action(other, cx);
                                        if let Some(state) = self.settings_ui() {
                                            state.relocate_disabled_column_focus(window, cx);
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                ModalKind::Fuzzy => {
                    // F6-51: the fuzzy overlay owns the keyboard while open.
                    match key {
                        "escape" => self.close_fuzzy(cx),
                        "up" => self.move_fuzzy_selection(-1, cx),
                        "down" => self.move_fuzzy_selection(1, cx),
                        _ => {}
                    }
                }
                ModalKind::Help => {
                    // Keyboard scrolling is intentionally skipped here: the overlay
                    // body is a plain `.overflow_y_scroll()` div and `ScrollHandle`
                    // exposes no `scroll_by`. P02: F1 also closes help here.
                    if key == "escape" || key == "f1" {
                        self.close_modal_if(ModalKind::Help, cx);
                        cx.notify();
                    }
                }
                ModalKind::Location => {
                    if key == "escape" {
                        self.close_location(cx);
                    }
                }
                ModalKind::UndoHistory => {
                    if key == "escape" {
                        // AX18: a running operation owns the first Escape.
                        if self.op_cancel.is_some() {
                            self.cancel_op(cx);
                        } else {
                            self.close_modal_if(ModalKind::UndoHistory, cx);
                            cx.notify();
                        }
                        return;
                    }
                    // AW25/AX07/BC07: keep the keyboard path inside the dialog
                    // equivalent to its buttons.
                    let action =
                        self.keymap
                            .resolve(key, modifiers.control, modifiers.shift, modifiers.alt);
                    if undo_history_key_closes(action) {
                        self.close_modal_if(ModalKind::UndoHistory, cx);
                        match action {
                            KeyAction::Undo => self.undo_last(cx),
                            KeyAction::Redo => self.redo_last(cx),
                            // ToggleUndoHistory: dismissing the dialog is the action.
                            _ => cx.notify(),
                        }
                    }
                }
                ModalKind::Preview => {
                    // The preview overlay owns the keyboard: route its keys through a
                    // pure mapping so the normal keymap below is left untouched.
                    match preview::preview_key_action(key, modifiers.control) {
                        preview::PreviewKeyAction::Close => self.close_preview(cx),
                        preview::PreviewKeyAction::Next => self.move_preview(1, cx),
                        preview::PreviewKeyAction::Prev => self.move_preview(-1, cx),
                        preview::PreviewKeyAction::OpenNewTab => self.preview_open_in_new_tab(cx),
                        preview::PreviewKeyAction::None => {}
                    }
                }
                ModalKind::Properties => {
                    if key == "escape" {
                        self.close_properties(cx);
                    }
                }
            }
            return;
        }
        // P02: F1 opens help only when no modal is active.
        if key == "f1" {
            self.set_active_modal(Some(ActiveModal::Help), cx);
            cx.notify();
            return;
        }
        if self.dir_name_filter_focused(window, cx) {
            if key == "escape" {
                if self.op_cancel.is_some() {
                    self.cancel_op(cx);
                } else {
                    self.focus_handle.focus(window, cx);
                    cx.notify();
                }
            }
            return;
        }
        if self.view == ViewSource::Search {
            if key == "escape" {
                // A running operation owns the first Escape: cancel it before
                // closing the search view. The next Escape then closes search.
                if self.op_cancel.is_some() {
                    self.cancel_op(cx);
                } else {
                    self.close_search(cx);
                }
                return;
            }
            // Ctrl+Shift+F (FocusSearchName) must reach the name filter even
            // while a search text input owns the keyboard. Handle it before
            // the input-focus guard below, which swallows every other key
            // typed into the query field except Reload. Using the keymap keeps
            // rebindings; the pure helper also enforces AB01's Alt exclusion,
            // so an Alt rebind cannot bypass the normal Search-view routing.
            if focus_search_name_key_reaches_dispatch(
                modifiers.alt,
                self.keymap
                    .resolve(key, modifiers.control, modifiers.shift, modifiers.alt),
            ) {
                self.focus_search_name(window, cx);
                return;
            }
            // AE01: the query field still keeps every key while typing
            // (including F4 / Ctrl+Q), except Reload — F5 / Ctrl+R (or a rebind)
            // must reach dispatch so the advertised recovery key re-runs the
            // query. With focus on a result row / the root, the allowlist and
            // any keymap rebind of an allowed action fall through as before.
            let action =
                self.keymap
                    .resolve(key, modifiers.control, modifiers.shift, modifiers.alt);
            let reaches_keymap = search_view_key_reaches_keymap(
                &self.keymap,
                key,
                modifiers.control,
                modifiers.shift,
                modifiers.alt,
            );
            if !search_view_key_reaches_dispatch(
                self.search_input_focused(window, cx),
                action,
                reaches_keymap,
            ) {
                return;
            }
        }
        // Escape is intentionally literal here: no rebind may remove the
        // ability to cancel a running operation from the normal view.
        if key == "escape" {
            self.cancel_op(cx);
            return;
        }
        // Double Commander-style pane switch: bare Tab toggles between left and
        // right panes when dual-pane mode is active (all modal and text-input
        // focus guards have already run above).
        if key == "tab"
            && !modifiers.control
            && !modifiers.alt
            && !modifiers.shift
            && self.is_dual_pane()
            && self.view == ViewSource::Directory
        {
            self.switch_active_pane(cx);
            return;
        }
        // Page step: how many 28px rows fit into the window viewport.
        let page_step = {
            let viewport_height = window.viewport_size().height.to_f64();
            ((viewport_height - LIST_CHROME_HEIGHT_PX) / ROW_HEIGHT_PX)
                .floor()
                .max(1.0) as isize
        };
        // F6-51: one table lookup replaces the previous Ctrl / Alt / plain
        // match cascade. Unknown keys resolve to `KeyAction::None` and stay
        // no-ops, exactly as before.
        let action = self
            .keymap
            .resolve(key, modifiers.control, modifiers.shift, modifiers.alt);
        self.dispatch_key_action(action, modifiers.shift, page_step, window, cx);
    }

    /// Execute a keymap action. All context-sensitive guards (trash view,
    /// search field focus) live here so the table itself stays pure and the
    /// behaviour of every pre-existing shortcut is preserved (F6-51).
    pub(super) fn dispatch_key_action(
        &mut self,
        action: KeyAction,
        shift: bool,
        page_step: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use KeyAction::*;
        match action {
            MoveUp => self.move_selection(-1, shift, cx),
            MoveDown => self.move_selection(1, shift, cx),
            PageUp => self.move_selection(-page_step, shift, cx),
            PageDown => self.move_selection(page_step, shift, cx),
            SelectFirst => self.select_first(shift, cx),
            SelectLast => self.select_last(shift, cx),
            OpenSelected => self.open_selected(cx),
            GoParent => self.go_parent(cx),
            // AC10 / BN06: F5 and the empty-area "再読込" menu item share this
            // entry point, so the advertised "F5 で再読込" recovery hint also
            // works while searching (where `reload()` is a deliberate no-op).
            Reload => self.reload_for_view(cx),
            OpenPreview => self.open_preview_selected(cx),
            StartRename => {
                if self.view == ViewSource::Trash {
                    self.status = STATUS_TRASH_NO_RENAME.to_string();
                    cx.notify();
                } else {
                    self.start_rename(window, cx);
                }
            }
            TrashSelected => {
                if trash_key_action("delete", false) == TrashKeyAction::NoPurge
                    && self.view == ViewSource::Trash
                {
                    // Permanent deletion is intentionally not offered; tell
                    // the user which keyboard path restores instead (F6-33).
                    self.status = trash_delete_status();
                    cx.notify();
                } else {
                    self.trash_selected(window, cx);
                }
            }
            RestoreSelected => {
                // Plain `R` and Ctrl+Enter share this alias; it only acts in
                // the trash view and is harmless everywhere else.
                if self.view == ViewSource::Trash
                    && trash_key_action("enter", true) == TrashKeyAction::Restore
                {
                    self.restore_selected(cx);
                }
            }
            ToggleHidden => self.toggle_hidden(cx),
            ToggleTheme => self.toggle_theme(cx),
            FocusSidebar => self.focus_sidebar(cx),
            ToggleSidebar => {
                self.sidebar_forced_open = !self.sidebar_forced_open;
                cx.notify();
            }
            ToggleSelection => self.toggle_selection(cx),
            CopyPath => self.copy_path_for_selection(cx),
            OpenContextMenu => self.open_context_menu_for_selection(window, cx),
            SelectAll => self.select_all(cx),
            ToggleBookmark => self.toggle_current_bookmark(cx),
            OpenSearch => self.open_search(window, cx),
            FocusSearchName => self.focus_search_name(window, cx),
            OpenProperties => self.open_selected_properties(cx),
            OpenLocation => self.open_location(window, cx),
            Undo => self.undo_last(cx),
            Redo => self.redo_last(cx),
            ToggleUndoHistory => {
                if !self.close_modal_if(ModalKind::UndoHistory, cx) {
                    self.set_active_modal(Some(ActiveModal::UndoHistory), cx);
                }
                cx.notify();
            }
            NewTab => self.new_tab(cx),
            RestoreClosedTab => self.restore_closed_tab(cx),
            CloseTab => self.close_tab(cx),
            NextTab => self.next_tab(cx),
            PrevTab => self.prev_tab(cx),
            MoveTabLeft => self.move_tab_left(cx),
            MoveTabRight => self.move_tab_right(cx),
            DetailsView => self.set_view(ViewLayout::Details, cx),
            IconsView => self.set_view(ViewLayout::Icons, cx),
            NewFolder => self.new_folder(cx),
            Copy => {
                if self.view == ViewSource::Trash {
                    self.status = STATUS_TRASH_NO_COPY.to_string();
                    cx.notify();
                } else {
                    self.copy_selected(cx);
                }
            }
            Cut => {
                if self.view == ViewSource::Trash {
                    self.status = STATUS_TRASH_NO_CUT.to_string();
                    cx.notify();
                } else {
                    self.cut_selected(cx);
                }
            }
            Paste => {
                if self.view == ViewSource::Trash {
                    self.status = STATUS_TRASH_NO_PASTE.to_string();
                    cx.notify();
                } else {
                    self.paste(cx);
                }
            }
            Quit => {
                // Ctrl+Q bypasses the per-window should_close handler, so save
                // explicitly before quitting (F6-43).
                if let Some(bounds) = WindowBoundsState::from_window(window) {
                    self.window_bounds = Some(bounds);
                }
                self.persist_tabs();
                // No status bar survives `quit`, so surface the failure in the
                // log instead of silently dropping it (Bug L01).
                if !self.save_settings() {
                    // V10: log the reason recorded by `save_with_reason` so a
                    // locked / oversized settings file is diagnosable.
                    tracing::error!(
                        reason = ?self.settings.last_save_error.get(),
                        changed_on_disk = self.settings.changed_on_disk(),
                        "failed to save settings before quitting"
                    );
                }
                cx.quit();
            }
            GoBack => self.go_back(cx),
            GoForward => self.go_forward(cx),
            FuzzyJump => self.open_fuzzy_jump(window, cx),
            OpenTerminal => self.open_terminal_for_selection(cx),
            EditTerminalCommand => self.open_terminal_command_settings(window, cx),
            EditKeymap => self.open_keymap_settings(window, cx),
            OpenSettings => self.open_settings_ui(window, cx),
            None => {}
        }
    }
}
