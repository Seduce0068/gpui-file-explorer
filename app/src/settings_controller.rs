// SPDX-License-Identifier: AGPL-3.0-or-later
//! Preferences overlay controller and [`SettingsUiHost`] implementation for [`Explorer`].

use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::keymap::{
    parse_keymap_input, remove_keymap_override, upsert_keymap_override, KeyMap, KeymapInput,
};
use crate::modals::{ActiveModal, ModalKind};
use crate::settings::ViewLayout;
use crate::settings_nav::{clear_dialog_error, settings_tab_step};
use crate::settings_status::{
    keymap_limit_status, settings_change_affects_list, settings_discard_status,
    settings_validation_status, settings_write_needs_rollback, settings_write_status,
    theme_choice_label,
};
use crate::settings_ui::{SettingsUiAction, SettingsUiHost, SettingsUiState};
use crate::strings::*;
use crate::terminal::normalize_terminal_command;
use crate::{Explorer, ViewSource};
use gfe_core::model::SortKey;

// ---------------------------------------------------------- settings overlay

impl Explorer {
    /// Step the settings overlay's active page by `delta`, wrapping around.
    ///
    /// Delegates to the same `SettingsUiAction::Tab` handler as the `TabBar`
    /// click, so `select_tab`, stale-error clearing and `cx.notify()` all stay
    /// in one place and the segmented control follows the rendered page (G08).
    pub(super) fn cycle_settings_tab(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(tab) = self.settings_ui().map(|state| state.tab) else {
            return;
        };
        self.on_settings_action(SettingsUiAction::Tab(settings_tab_step(tab, delta)), cx);
    }

    /// Dismiss the preferences overlay with Esc or a backdrop click.
    ///
    /// Both routes bypass the footer's explicit `保存せず閉じる` label, so an
    /// edited form must say out loud that its changes were dropped (H03). The
    /// footer Cancel button keeps its own warning and still calls the plain
    /// `SettingsUiAction::Cancel` handler.
    pub(super) fn dismiss_settings_ui(&mut self, cx: &mut Context<Self>) {
        if let Some(status) =
            settings_discard_status(self.settings_ui().is_some_and(|state| state.dirty))
        {
            self.status = status.to_string();
        }
        self.on_settings_action(SettingsUiAction::Cancel, cx);
    }

    /// Ctrl+,: build the preferences overlay from the persisted settings and
    /// subscribe to its search box so typing re-renders the filtered rows.
    pub(super) fn open_settings_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_ui().is_some() {
            return;
        }
        // A restore queued by a dialog that just closed must not fire later and
        // pull focus off the settings search box (F03). Closing this overlay
        // queues a fresh restore via `SettingsUiAction::Cancel`.
        self.focus_list_on_next_render = false;
        let keymap = self
            .settings
            .keymap
            .iter()
            .map(|(action, chord)| format!("{action}={chord};"))
            .collect::<String>();
        let mut state = SettingsUiState::with_initial_values(
            window,
            cx,
            &self.settings.terminal_command,
            &keymap,
        );
        // AJ07/AJ09: let the dialog show its read-only footer and disable Save
        // instead of silently accepting edits that `Settings::save` will no-op.
        state.set_read_only(self.settings.ui_is_read_only());
        let theme_choice = match self.settings.theme_choice {
            crate::settings::ThemeChoice::Dark => "dark",
            crate::settings::ThemeChoice::Light => "light",
            crate::settings::ThemeChoice::WarmLight => "warm_light",
            crate::settings::ThemeChoice::Nord => "nord",
            crate::settings::ThemeChoice::HighContrastLight => "high_contrast_light",
            crate::settings::ThemeChoice::HighContrastDark => "high_contrast_dark",
            crate::settings::ThemeChoice::System => "system",
        };
        state.set_theme_choice(theme_choice);
        state.set_view_choice(if self.settings.view == ViewLayout::Icons {
            "icons"
        } else {
            "details"
        });
        let sort_choice = match self.settings.sort.key {
            SortKey::Name => "name",
            SortKey::Kind => "kind",
            SortKey::Size => "size",
            SortKey::Modified => "modified",
        };
        state.set_sort_choice(sort_choice);
        state.set_column_prefs(self.settings.column_prefs.clone());
        state.set_show_hidden(self.settings.show_hidden);
        state.set_show_thumbnails(self.settings.show_thumbnails);
        state.set_use_default_app_icons(self.settings.use_default_app_icons);
        state.observe_inputs(cx);
        // `observe_inputs` only watches the search box. The text editors never
        // emit `SetTerminal`/`SetKeymap`, so watch their `Change` events here to
        // keep the dirty flag (and the footer text) honest.
        for input in [state.terminal_input.clone(), state.keymap_input.clone()] {
            let subscription = cx.subscribe(&input, |this, _input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let mut had_error = false;
                    if let Some(state) = this.settings_ui_mut() {
                        state.dirty = true;
                        had_error = clear_dialog_error(&mut state.error);
                    }
                    if had_error {
                        // Save mirrors the validation error into the status bar;
                        // drop that stale message once the input is corrected.
                        this.status.clear();
                    }
                    cx.notify();
                }
            });
            state.subscriptions.push(subscription);
        }
        // The global key guard swallows keys while the overlay is open, so the
        // card must own focus. The search box is present on every tab and has
        // no default value, making it the safest representative input.
        let focus = state.search_input.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
        self.set_active_modal(Some(ActiveModal::SettingsUi(Box::new(state))), cx);
        cx.notify();
    }
}

impl SettingsUiHost for Explorer {
    fn on_settings_action(&mut self, action: SettingsUiAction, cx: &mut Context<Self>) {
        match action {
            SettingsUiAction::None => {}
            SettingsUiAction::Tab(tab) => {
                let had_error = if let Some(state) = self.settings_ui_mut() {
                    state.select_tab(tab);
                    Some(clear_dialog_error(&mut state.error))
                } else {
                    None
                };
                if let Some(had_error) = had_error {
                    if had_error {
                        // An error raised on another tab no longer applies to
                        // the newly selected page (or its status-bar copy).
                        self.status.clear();
                    }
                    cx.notify();
                }
            }
            SettingsUiAction::SetTheme(value) => {
                let preview = match value.as_str() {
                    "light" => crate::settings::ThemeChoice::Light,
                    "warm_light" => crate::settings::ThemeChoice::WarmLight,
                    "nord" => crate::settings::ThemeChoice::Nord,
                    "high_contrast_light" => crate::settings::ThemeChoice::HighContrastLight,
                    "high_contrast_dark" => crate::settings::ThemeChoice::HighContrastDark,
                    "system" => crate::settings::ThemeChoice::System,
                    _ => crate::settings::ThemeChoice::Dark,
                };
                if let Some(state) = self.settings_ui_mut() {
                    state.set_theme_choice(value);
                    state.dirty = true;
                }
                self.preview_theme_choice(preview, cx);
            }
            SettingsUiAction::SetView(value) => {
                if let Some(state) = self.settings_ui_mut() {
                    state.set_view_choice(value);
                    state.dirty = true;
                    cx.notify();
                }
            }
            SettingsUiAction::SetSort(value) => {
                if let Some(state) = self.settings_ui_mut() {
                    state.set_sort_choice(value);
                    state.dirty = true;
                    cx.notify();
                }
            }
            SettingsUiAction::ToggleHidden(value) => {
                if let Some(state) = self.settings_ui_mut() {
                    state.set_show_hidden(value);
                    state.dirty = true;
                    cx.notify();
                }
            }
            SettingsUiAction::ToggleThumbnails(value) => {
                if let Some(state) = self.settings_ui_mut() {
                    state.set_show_thumbnails(value);
                    state.dirty = true;
                    cx.notify();
                }
            }
            SettingsUiAction::ToggleDefaultAppIcons(value) => {
                if let Some(state) = self.settings_ui_mut() {
                    state.set_use_default_app_icons(value);
                    state.dirty = true;
                }
                self.system_icon_resolver
                    .set_prefer_default_app_icons(value);
                cx.notify();
            }
            SettingsUiAction::SetColumnVisible { key, visible } => {
                if let Some(state) = self.settings_ui_mut() {
                    let next = crate::settings_ui::column_visibility(
                        &state.column_prefs.visible,
                        &key,
                        visible,
                    );
                    if let Some(visible) = next {
                        state.column_prefs.visible = visible;
                        state.dirty = true;
                        cx.notify();
                    }
                }
            }
            SettingsUiAction::MoveColumn { key, delta } => {
                if let Some(state) = self.settings_ui_mut() {
                    let next = crate::settings_ui::column_reordered(
                        &state.column_prefs.visible,
                        &key,
                        delta,
                    );
                    if let Some(visible) = next {
                        state.column_prefs.visible = visible;
                        state.dirty = true;
                        cx.notify();
                    }
                }
            }
            // The GPUI text inputs own their value; only the dirty flag is ours.
            SettingsUiAction::SetTerminal(_) | SettingsUiAction::SetKeymap(_) => {
                if let Some(state) = self.settings_ui_mut() {
                    state.dirty = true;
                    cx.notify();
                }
            }
            SettingsUiAction::ResetDefaults => {
                if self.settings.ui_is_read_only() {
                    return;
                }
                let reset = if let Some(state) = self.settings_ui_mut() {
                    let had_error = state.error.is_some();
                    let defaults = state.apply_display_defaults();
                    Some((defaults, had_error))
                } else {
                    None
                };
                if let Some((defaults, had_error)) = reset {
                    if had_error {
                        self.status.clear();
                    }
                    self.preview_theme_choice(defaults.theme_choice, cx);
                    self.system_icon_resolver
                        .set_prefer_default_app_icons(defaults.use_default_app_icons);
                    cx.notify();
                }
            }
            SettingsUiAction::Cancel => {
                let persisted = self.settings.theme_choice;
                let persisted_str = match persisted {
                    crate::settings::ThemeChoice::Light => "light",
                    crate::settings::ThemeChoice::Dark => "dark",
                    crate::settings::ThemeChoice::WarmLight => "warm_light",
                    crate::settings::ThemeChoice::Nord => "nord",
                    crate::settings::ThemeChoice::HighContrastLight => "high_contrast_light",
                    crate::settings::ThemeChoice::HighContrastDark => "high_contrast_dark",
                    crate::settings::ThemeChoice::System => "system",
                };
                let previewed_theme = self
                    .settings_ui()
                    .is_some_and(|state| state.theme_choice != persisted_str);
                if previewed_theme {
                    self.apply_theme_choice(persisted, cx);
                }
                self.system_icon_resolver
                    .set_prefer_default_app_icons(self.settings.use_default_app_icons);
                self.close_modal_if(ModalKind::SettingsUi, cx);
                self.focus_list_on_next_render = true;
                cx.notify();
            }
            SettingsUiAction::Save => {
                // Snapshot before any preview mutation. A failed write leaves
                // disk at the old values, so the UI must be put back to match
                // what the next launch will load (D13).
                let snapshot = self.settings.clone();
                // Copy the form values out of the card before mutating settings.
                let (
                    terminal_raw,
                    keymap_raw,
                    theme_choice,
                    view_choice,
                    sort_choice,
                    column_prefs,
                    show_hidden,
                    show_thumbnails,
                    use_default_app_icons,
                    reset_sort_spec,
                ) = {
                    let Some(state) = self.settings_ui() else {
                        return;
                    };
                    (
                        state.terminal_value(cx),
                        state.keymap_value(cx),
                        state.theme_choice.clone(),
                        state.view_choice.clone(),
                        state.sort_choice.clone(),
                        state.column_prefs.clone(),
                        state.show_hidden,
                        state.show_thumbnails,
                        state.use_default_app_icons,
                        state.reset_sort_spec,
                    )
                };

                // `action=chord;` entries go through the same validator as the
                // Alt+K dialog, then through the same upsert with eviction.
                let mut overrides: Vec<(String, String)> = Vec::new();
                let mut error: Option<String> = None;
                for entry in keymap_raw
                    .split(';')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                {
                    let normalized = entry.replacen('=', " ", 1);
                    match parse_keymap_input(&normalized) {
                        Some(KeymapInput::Bind { action, chord }) => {
                            if !upsert_keymap_override(&mut overrides, &action, &chord) {
                                error = Some(keymap_limit_status());
                                break;
                            }
                        }
                        Some(KeymapInput::Unbind { action }) => {
                            // Same semantics as the Alt+K dialog: removing an
                            // override that does not exist is a harmless no-op.
                            remove_keymap_override(&mut overrides, &action);
                        }
                        None => {
                            // AC08: the card's footer mirrors the Alt+K dialog
                            // error, so append the same canonical format hint.
                            error = Some(format!(
                                "{STATUS_KEYMAP_INVALID_PREFIX}{entry}（{KEYMAP_FORMAT_HINT}）"
                            ));
                            break;
                        }
                    }
                }
                if let Some(message) = error {
                    if let Some(state) = self.settings_ui_mut() {
                        state.error = Some(message.clone());
                    }
                    // The card now renders `state.error` in a shared footer
                    // visible on every tab, so the failure is no longer hidden
                    // on Shortcuts. Mirror it into the status bar too (outside
                    // the scrollable card), and prefix it so `status_color`
                    // paints it red instead of default success green. Keep the
                    // dialog open for editing.
                    self.status = settings_validation_status(&message);
                    cx.notify();
                    return;
                }

                let command = normalize_terminal_command(&terminal_raw).unwrap_or_default();
                if !self.settings.set_terminal_command(&command) {
                    let message = STATUS_TERMINAL_COMMAND_INVALID.to_string();
                    if let Some(state) = self.settings_ui_mut() {
                        state.error = Some(message.clone());
                    }
                    self.status = settings_validation_status(&message);
                    cx.notify();
                    return;
                }

                let theme = match theme_choice.as_str() {
                    "light" => crate::settings::ThemeChoice::Light,
                    "warm_light" => crate::settings::ThemeChoice::WarmLight,
                    "nord" => crate::settings::ThemeChoice::Nord,
                    "high_contrast_light" => crate::settings::ThemeChoice::HighContrastLight,
                    "high_contrast_dark" => crate::settings::ThemeChoice::HighContrastDark,
                    "system" => crate::settings::ThemeChoice::System,
                    _ => crate::settings::ThemeChoice::Dark,
                };
                // Compare against the pre-edit snapshot, not the resolved mode:
                // changing the persisted preference is worth reporting even
                // when the effective theme stays the same (e.g. System→Dark on
                // a dark desktop). Mirrors the Alt+Shift+T notice (G07).
                let theme_changed = snapshot.theme_choice != theme;
                // Resolve against the appearance GPUI observes for this window,
                // not the previously persisted mode, then push the result through
                // the single entry point that keeps `settings.theme`, the palette
                // and GPUI Component's Theme in sync for all three choices.
                self.apply_theme_choice(theme, cx);
                self.settings.view = if view_choice == "icons" {
                    ViewLayout::Icons
                } else {
                    ViewLayout::Details
                };
                self.settings.show_hidden = show_hidden;
                self.settings.show_thumbnails = show_thumbnails;
                self.settings.use_default_app_icons = use_default_app_icons;
                self.system_icon_resolver
                    .set_prefer_default_app_icons(use_default_app_icons);
                let sort_key = match sort_choice.as_str() {
                    "kind" => SortKey::Kind,
                    "size" => SortKey::Size,
                    "modified" => SortKey::Modified,
                    _ => SortKey::Name,
                };
                if reset_sort_spec {
                    self.settings.sort = gfe_core::model::SortSpec {
                        key: sort_key,
                        ..Default::default()
                    };
                } else {
                    // The form only edits the key. Keep the persisted direction
                    // (and `dirs_first`) untouched instead of deriving a default
                    // from the chosen key.
                    self.settings.sort.key = sort_key;
                }
                // Re-run the persisted-value validation before writing: the UI
                // only emits known keys and valid widths, but a defensive pass
                // keeps the on-disk file canonical even for future callers.
                let mut column_prefs = column_prefs;
                column_prefs.validate();
                self.settings.column_prefs = column_prefs;
                self.settings.keymap = overrides;
                self.keymap = KeyMap::from_settings(&self.settings);

                // Persist before refreshing the list: on failure the rollback
                // must also leave the visible entries untouched, otherwise the
                // list would keep the previewed show_hidden/sort values (D13).
                let saved = self.save_settings();
                if settings_write_needs_rollback(saved) {
                    self.rollback_settings(snapshot, cx);
                    // AX09: keep the form open and show the concrete reason in
                    // the same `state.error` slot validation errors use, so the
                    // user can correct a value and press Save again. Closing the
                    // dialog here used to make retry impossible.
                    let reason = settings_write_status(
                        &self.settings,
                        saved,
                        true,
                        STATUS_SETTINGS_SAVED.to_string(),
                    );
                    if let Some(state) = self.settings_ui_mut() {
                        state.error = Some(reason.clone());
                    }
                    self.status = reason;
                    cx.notify();
                    return;
                }
                if !self.settings.show_thumbnails {
                    self.clear_thumbnail_caches(cx);
                }
                let keep = self.selected_entry().map(|entry| entry.path.clone());
                if self.view == ViewSource::Search {
                    // AX19: a theme-only save does not change the result set or
                    // its order. Re-running the query would also trigger a
                    // second settings write whose failure was silently ignored.
                    if settings_change_affects_list(&snapshot, &self.settings) {
                        self.run_search(cx);
                    }
                } else {
                    self.rebuild_view(keep);
                }
                self.close_modal_if(ModalKind::SettingsUi, cx);
                self.focus_list_on_next_render = true;
                let success = if theme_changed {
                    format!("{STATUS_THEME_CHANGED_PREFIX}{}", theme_choice_label(theme))
                } else {
                    STATUS_SETTINGS_SAVED.to_string()
                };
                // One write-status path for every settings write: skipped
                // (read-only / ephemeral) and failed writes must not be masked
                // by the success caption (F04/J01).
                self.status = settings_write_status(&self.settings, saved, true, success);
                cx.notify();
            }
        }
    }
}
