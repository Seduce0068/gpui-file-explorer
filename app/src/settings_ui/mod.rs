// SPDX-License-Identifier: AGPL-3.0-or-later
//! Self-contained preferences overlay for the file explorer.
//!
//! The module deliberately avoids `gpui_component::setting::{Settings, ...}`:
//! those helpers mutate their own state and cannot write back into the
//! explorer's persisted `Settings`. Instead this module only owns the *visual*
//! form and reports user intent through [`SettingsUiAction`]. The host view
//! (normally `Explorer`) implements [`SettingsUiHost`] and decides how to apply
//! each action to its own state.
//!
//! All colors are supplied through [`SettingsUiPalette`] so the same form works
//! for the dark (Catppuccin Mocha) and light (Catppuccin Latte) themes. The
//! parent builds the overlay backdrop and centres the element returned by
//! [`render_settings_content`].

// `main.rs` consumes this module's public API. A few optional helpers remain
// unused, so the allow is scoped to this file; remove it when they are wired.
#![allow(dead_code)]

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::settings::{
    is_known_column_key, ColumnPrefs, COLUMN_KEYS, COLUMN_MAX_WIDTH, COLUMN_MIN_WIDTH,
};

// ---------------------------------------------------------------------------
// Tabs
// ---------------------------------------------------------------------------

/// The five preferences pages, in the order shown in the segmented [`TabBar`].
/// Mirrors the tab layout of Dolphin/Nautilus Preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Files,
    Shortcuts,
    Terminal,
    Personalize,
}

impl SettingsTab {
    /// Display order of the tabs.
    pub const ALL: [Self; 5] = [
        Self::Appearance,
        Self::Files,
        Self::Shortcuts,
        Self::Terminal,
        Self::Personalize,
    ];

    /// Convert a [`TabBar`] click index into a tab. Out-of-range indices fall
    /// back to the first page so a stale click can never panic the host.
    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Appearance)
    }

    /// Index of this tab, matching [`SettingsTab::from_index`].
    pub fn index(self) -> usize {
        match self {
            Self::Appearance => 0,
            Self::Files => 1,
            Self::Shortcuts => 2,
            Self::Terminal => 3,
            Self::Personalize => 4,
        }
    }

    /// Localized tab caption.
    pub fn label(self) -> &'static str {
        match self {
            Self::Appearance => "外観",
            Self::Files => "ファイル",
            Self::Shortcuts => "ショートカット",
            Self::Terminal => "ターミナル",
            Self::Personalize => "個人化",
        }
    }
}

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

/// Colors used by the settings card. The host passes a palette matching the
/// active application theme; the module never reads private `main.rs` colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsUiPalette {
    /// Card background (Catppuccin `surface`).
    pub surface: u32,
    /// Borders, separators and segmented-control trough (Catppuccin `overlay`).
    pub overlay: u32,
    /// Primary row captions.
    pub text: u32,
    /// Row descriptions.
    pub subtext: u32,
    /// De-emphasized notes. AR04: still WCAG AA (4.5:1) on `surface` in both
    /// themes because the width captions and footer notes use small text.
    pub muted: u32,
    /// Section titles and selection accents (Catppuccin `blue`).
    pub accent: u32,
    /// Success / enabled hints.
    pub green: u32,
    /// Validation errors.
    pub red: u32,
}

impl SettingsUiPalette {
    /// Derive the settings dialog palette from the active `AppPalette` so
    /// every theme preset (WarmLight, Nord, High Contrast, etc.) renders
    /// consistently inside the preferences overlay.
    pub(crate) const fn from_app_palette(p: &crate::palette::AppPalette) -> Self {
        Self {
            surface: p.surface,
            overlay: p.overlay,
            text: p.text,
            subtext: p.subtext,
            muted: p.muted,
            accent: p.blue,
            green: p.green,
            red: p.red,
        }
    }

    /// Catppuccin Mocha tuned so every foreground color meets WCAG 2.1 AA
    /// (>= 4.5:1 contrast) against both `surface` and `overlay` (#46).
    pub const fn dark() -> Self {
        Self {
            surface: 0x313244,
            overlay: 0x3b3d50,
            text: 0xcdd6f4,
            subtext: 0xbac2de,
            muted: 0xb0b8d4,
            accent: 0x94bbfb,
            green: 0xa6e3a1,
            red: 0xf69cb5,
        }
    }

    /// Catppuccin Latte tuned so every foreground color meets WCAG 2.1 AA
    /// (>= 4.5:1 contrast) against both `surface` and `overlay` (#46).
    pub const fn light() -> Self {
        Self {
            surface: 0xd8dce6,
            overlay: 0xc7cbd6,
            text: 0x2c2f42,
            subtext: 0x3c3f55,
            muted: 0x454860,
            accent: 0x1244ad,
            green: 0x1b5712,
            red: 0x9b0b2a,
        }
    }
}

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

/// User intent emitted by the form. The host applies it to its own settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsUiAction {
    /// Nothing to do (used as a default / no-op callback result).
    None,
    /// Persist the edited values and close the overlay.
    Save,
    /// Discard edits and close the overlay.
    Cancel,
    /// Reset appearance & file display options in the form to shipped defaults
    /// (reversible via Cancel until Save is pressed).
    ResetDefaults,
    /// Switch to the given preferences page.
    Tab(SettingsTab),
    /// Change the theme choice (`dark` / `light` / `system`).
    SetTheme(String),
    /// Change the view layout choice (`details` / `icons`).
    SetView(String),
    /// Show or hide dot-files.
    ToggleHidden(bool),
    /// NW09: show or hide image thumbnails in the list/grid.
    ToggleThumbnails(bool),
    /// Show default-opening application icons instead of generic MIME icons.
    ToggleDefaultAppIcons(bool),
    /// Change the sort key.
    SetSort(String),
    /// Show or hide one details-view column.
    SetColumnVisible { key: String, visible: bool },
    /// Move a details-view column one step left (`-1`) or right (`+1`).
    MoveColumn { key: String, delta: isize },
    /// Replace the terminal startup command.
    SetTerminal(String),
    /// Replace the keymap overrides.
    SetKeymap(String),
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

/// Mutable state of one open settings overlay. The host owns it as an
/// `Option<SettingsUiState>`: `None` means closed.
///
/// Text fields are real GPUI inputs so the user gets normal editing, selection
/// and IME behavior. The host reads them back on [`SettingsUiAction::Save`]
/// with [`SettingsUiState::terminal_value`] / [`SettingsUiState::keymap_value`].
pub struct SettingsUiState {
    /// Currently shown tab.
    pub tab: SettingsTab,
    /// Selected theme option value, filled by the host when opening.
    pub theme_choice: String,
    /// Selected view option value, filled by the host when opening.
    pub view_choice: String,
    /// Selected sort option value, filled by the host when opening.
    pub sort_choice: String,
    /// NW07: edited column visibility/order/widths, read back on Save.
    pub column_prefs: ColumnPrefs,
    /// Current "show hidden files" flag.
    pub show_hidden: bool,
    /// NW09: current "show image thumbnails" flag. Defaults to `true` to match
    /// `Settings::default`, so a host that has not wired the setter yet still
    /// previews the same value it persists.
    pub show_thumbnails: bool,
    /// Prefer default-opening application icons for regular files.
    pub use_default_app_icons: bool,
    /// Whether `ResetDefaults` was triggered so Save also restores `sort.dir` and `sort.dirs_first`.
    pub reset_sort_spec: bool,
    /// Terminal startup command editor.
    pub terminal_input: Entity<InputState>,
    /// Keymap override editor (`action=chord` entries separated by `;`).
    pub keymap_input: Entity<InputState>,
    /// Settings search box in the card header; filters rows by caption.
    pub search_input: Entity<InputState>,
    /// Focus handles for each column's `[toggle, move_up, move_down]` controls,
    /// indexed by `COLUMN_KEYS` position (#46).
    pub column_focus: Vec<[FocusHandle; 3]>,
    /// Caller-owned focus handle for the footer Reset button.
    pub reset_focus: FocusHandle,
    /// Caller-owned focus handle for the footer Cancel button (I05).
    pub cancel_focus: FocusHandle,
    /// Caller-owned focus handle for the footer Save button (I05).
    pub save_focus: FocusHandle,
    /// Validation / save error shown on the active tab.
    pub error: Option<String>,
    /// Whether any control has been edited since opening.
    pub dirty: bool,
    /// Read-only session: the dialog explains that changes are not persisted,
    /// and the Save button is disabled (AJ07 / AJ09). Defaults to `false` so
    /// existing hosts keep their writable behavior until they opt in.
    pub read_only: bool,
    /// Reserved for hosts that want to attach their own input subscriptions.
    pub subscriptions: Vec<Subscription>,
}

impl SettingsUiState {
    /// Create an overlay with empty text fields.
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self::with_initial_values(window, cx, "", "")
    }

    /// Create an overlay prefilled from the host's persisted settings.
    pub fn with_initial_values(
        window: &mut Window,
        cx: &mut App,
        terminal: &str,
        keymap: &str,
    ) -> Self {
        let terminal_input = cx.new(|cx| InputState::new(window, cx).default_value(terminal));
        let keymap_input = cx.new(|cx| InputState::new(window, cx).default_value(keymap));
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(SETTINGS_SEARCH_PLACEHOLDER));
        Self {
            tab: SettingsTab::Appearance,
            theme_choice: String::new(),
            view_choice: String::new(),
            sort_choice: String::new(),
            column_prefs: ColumnPrefs::default(),
            show_hidden: false,
            show_thumbnails: true,
            use_default_app_icons: true,
            reset_sort_spec: false,
            terminal_input,
            keymap_input,
            search_input,
            column_focus: COLUMN_KEYS
                .iter()
                .map(|_| [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()])
                .collect(),
            reset_focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            save_focus: cx.focus_handle(),
            error: None,
            dirty: false,
            read_only: false,
            subscriptions: Vec::new(),
        }
    }

    /// Switch the visible page (also used by tests for tab state changes).
    pub fn select_tab(&mut self, tab: SettingsTab) {
        self.tab = tab;
    }

    /// Set the selected theme value.
    pub fn set_theme_choice(&mut self, value: impl Into<String>) {
        self.theme_choice = value.into();
    }

    /// Set the selected view-layout value.
    pub fn set_view_choice(&mut self, value: impl Into<String>) {
        self.view_choice = value.into();
    }

    /// Set the selected sort-key value.
    pub fn set_sort_choice(&mut self, value: impl Into<String>) {
        self.sort_choice = value.into();
    }

    /// Seed the column editor from persisted settings (does not mark dirty).
    pub fn set_column_prefs(&mut self, prefs: ColumnPrefs) {
        self.column_prefs = prefs;
    }

    /// Set the "show hidden files" flag.
    pub fn set_show_hidden(&mut self, value: bool) {
        self.show_hidden = value;
    }

    /// Seed the NW09 thumbnail toggle from persisted settings.
    ///
    /// Like [`Self::set_column_prefs`], this only fills the form: the host marks
    /// the overlay dirty when the user actually flips the switch.
    pub fn set_show_thumbnails(&mut self, value: bool) {
        self.show_thumbnails = value;
    }

    /// Current thumbnail toggle value, read back by the host on Save.
    pub fn get_show_thumbnails(&self) -> bool {
        self.show_thumbnails
    }

    pub fn set_use_default_app_icons(&mut self, value: bool) {
        self.use_default_app_icons = value;
    }

    pub fn get_use_default_app_icons(&self) -> bool {
        self.use_default_app_icons
    }

    /// Mark the overlay as read-only (AJ07 / AJ09).
    ///
    /// Hosts call this right after construction when the session cannot write
    /// settings; the footer and Save button then reflect that state.
    pub fn set_read_only(&mut self, value: bool) {
        self.read_only = value;
    }

    /// Current terminal command text.
    pub fn terminal_value(&self, cx: &App) -> String {
        self.terminal_input.read(cx).value().to_string()
    }

    /// Current keymap override text.
    pub fn keymap_value(&self, cx: &App) -> String {
        self.keymap_input.read(cx).value().to_string()
    }

    /// Subscribe to the search box so typing re-renders the host and refreshes
    /// the row filter in [`render_settings_content`]. Call once right after the
    /// state is constructed; the subscription lives as long as this state.
    pub fn observe_inputs<V: SettingsUiHost>(&mut self, cx: &mut Context<V>) {
        let search = self.search_input.clone();
        let subscription =
            cx.subscribe(&search, |_host: &mut V, _input, _event: &InputEvent, cx| {
                cx.notify();
            });
        self.subscriptions.push(subscription);
    }

    /// Move keyboard focus one step through the visible controls. `backwards`
    /// implements Shift+Tab. Returns `true` when a control was focused.
    ///
    /// The host calls this from its settings key guard for bare Tab; Ctrl+Tab
    /// keeps its page-switching role (I05).
    fn column_focus_handle(
        &self,
        key_index: usize,
        control: SettingsColumnControl,
    ) -> Option<&FocusHandle> {
        let handles = self.column_focus.get(key_index)?;
        Some(&handles[control.slot()])
    }

    /// Move keyboard focus one step through the visible controls. `backwards`
    /// implements Shift+Tab. Returns `true` when a control was focused.
    ///
    /// The host calls this from its settings key guard for bare Tab; Ctrl+Tab
    /// keeps its page-switching role (I05).
    pub fn cycle_focus(&self, window: &mut Window, cx: &mut App, backwards: bool) -> bool {
        // Copy the filter first: the read guard borrows `cx` immutably while
        // `focus()` below needs it mutably.
        let query = self.search_input.read(cx).value().to_string();
        let order =
            settings_focus_order_with_columns(self.tab, &query, self.read_only, &self.column_prefs);
        let current = order.iter().copied().find(|target| match target {
            SettingsFocusTarget::Search => self
                .search_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window),
            SettingsFocusTarget::Column { key_index, control } => self
                .column_focus_handle(*key_index, *control)
                .is_some_and(|handle| handle.is_focused(window)),
            SettingsFocusTarget::Keymap => self
                .keymap_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window),
            SettingsFocusTarget::Terminal => self
                .terminal_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window),
            SettingsFocusTarget::Reset => self.reset_focus.is_focused(window),
            SettingsFocusTarget::Cancel => self.cancel_focus.is_focused(window),
            SettingsFocusTarget::Save => self.save_focus.is_focused(window),
        });
        let Some(target) = next_settings_focus(&order, current, backwards) else {
            return false;
        };
        let focus = match target {
            SettingsFocusTarget::Search => self.search_input.read(cx).focus_handle(cx),
            SettingsFocusTarget::Column { key_index, control } => {
                let Some(handle) = self.column_focus_handle(key_index, control) else {
                    return false;
                };
                handle.clone()
            }
            SettingsFocusTarget::Keymap => self.keymap_input.read(cx).focus_handle(cx),
            SettingsFocusTarget::Terminal => self.terminal_input.read(cx).focus_handle(cx),
            SettingsFocusTarget::Reset => self.reset_focus.clone(),
            SettingsFocusTarget::Cancel => self.cancel_focus.clone(),
            SettingsFocusTarget::Save => self.save_focus.clone(),
        };
        focus.focus(window, cx);
        true
    }

    /// Identify which Files-tab column control currently owns keyboard focus,
    /// even if that control has just become disabled.
    fn focused_column_control(&self, window: &Window) -> Option<(usize, SettingsColumnControl)> {
        if self.tab != SettingsTab::Files {
            return None;
        }
        for (key_index, handles) in self.column_focus.iter().enumerate() {
            for control in [
                SettingsColumnControl::Toggle,
                SettingsColumnControl::MoveUp,
                SettingsColumnControl::MoveDown,
            ] {
                if handles[control.slot()].is_focused(window) {
                    return Some((key_index, control));
                }
            }
        }
        None
    }

    /// Resolve the column action if a Files-tab column control currently owns
    /// keyboard focus (used by `Space`). Disabled column controls return `None`.
    pub fn focused_column_action(&self, window: &Window) -> Option<SettingsUiAction> {
        let (key_index, control) = self.focused_column_control(window)?;
        settings_column_control_action(key_index, control, &self.column_prefs)
    }

    /// If keyboard focus currently rests on a disabled Files-tab column control
    /// (for example, `MoveUp` after reaching the first visible column or
    /// `MoveDown` after reaching the last), move focus to a valid neighbor on
    /// the same row. Returns `true` when focus was relocated.
    pub fn relocate_disabled_column_focus(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some((key_index, control)) = self.focused_column_control(window) else {
            return false;
        };
        let Some(next_control) =
            settings_column_focus_fallback(key_index, control, &self.column_prefs)
        else {
            return false;
        };
        let Some(handle) = self.column_focus_handle(key_index, next_control) else {
            return false;
        };
        handle.focus(window, cx);
        true
    }

    /// Whether any text input in the settings dialog currently has an active
    /// IME composition (marked text).
    pub fn is_composing(&self, cx: &App) -> bool {
        [&self.search_input, &self.keymap_input, &self.terminal_input]
            .into_iter()
            .any(|input| input.read(cx).is_composing())
    }

    /// Resolve what `Enter` should trigger in the settings dialog based on
    /// current focus (column controls, `reset_focus`, or `cancel_focus`),
    /// `read_only` mode, and IME composition.
    pub fn enter_action(&self, window: &Window, cx: &App) -> Option<SettingsUiAction> {
        settings_enter_action_for_controls(
            self.focused_column_control(window),
            &self.column_prefs,
            self.reset_focus.is_focused(window),
            self.cancel_focus.is_focused(window),
            self.read_only,
            self.is_composing(cx),
        )
    }

    /// Reset display/file fields to the shipped defaults derived from
    /// [`crate::settings::Settings::default`], returning the snapshot used for
    /// live preview.
    pub fn apply_display_defaults(&mut self) -> DisplayDefaults {
        let defaults = DisplayDefaults::shipped();
        self.set_theme_choice(defaults.theme_str);
        self.set_view_choice(defaults.view_str);
        self.set_sort_choice(defaults.sort_str);
        self.set_show_hidden(defaults.show_hidden);
        self.set_show_thumbnails(defaults.show_thumbnails);
        self.set_use_default_app_icons(defaults.use_default_app_icons);
        self.column_prefs = defaults.column_prefs.clone();
        self.reset_sort_spec = true;
        self.error = None;
        self.dirty = true;
        defaults
    }
}

/// Decide what `Enter` should do in the settings dialog.
///
/// While an IME composition is active, `Enter` confirms the composition text
/// rather than submitting or cancelling the dialog. When the Cancel button owns
/// focus, `Enter` cancels rather than saving. In a read-only session, `Enter`
/// never triggers `Save`.
pub fn settings_enter_action(
    cancel_focused: bool,
    read_only: bool,
    ime_composing: bool,
) -> Option<SettingsUiAction> {
    if ime_composing {
        return None;
    }
    if cancel_focused {
        Some(SettingsUiAction::Cancel)
    } else if read_only {
        None
    } else {
        Some(SettingsUiAction::Save)
    }
}

/// Decide what `Enter` should do in the settings dialog when a Files-tab column
/// control may own keyboard focus.
///
/// Unlike falling back to [`settings_enter_action`] on `None`, a focused but
/// currently disabled column control (such as `MoveUp` after moving a column
/// into the first slot) is consumed as a no-op (`None`) instead of accidentally
/// triggering `Save` or `Cancel`.
pub fn settings_enter_action_with_column(
    focused_column: Option<(usize, SettingsColumnControl)>,
    prefs: &ColumnPrefs,
    cancel_focused: bool,
    read_only: bool,
    ime_composing: bool,
) -> Option<SettingsUiAction> {
    settings_enter_action_for_controls(
        focused_column,
        prefs,
        false,
        cancel_focused,
        read_only,
        ime_composing,
    )
}

/// Pure Enter resolver covering column controls plus the Reset, Cancel, and
/// Save footer buttons.
pub fn settings_enter_action_for_controls(
    focused_column: Option<(usize, SettingsColumnControl)>,
    prefs: &ColumnPrefs,
    reset_focused: bool,
    cancel_focused: bool,
    read_only: bool,
    ime_composing: bool,
) -> Option<SettingsUiAction> {
    if ime_composing {
        return None;
    }
    if let Some((key_index, control)) = focused_column {
        return settings_column_control_action(key_index, control, prefs);
    }
    if reset_focused {
        return (!read_only).then_some(SettingsUiAction::ResetDefaults);
    }
    settings_enter_action(cancel_focused, read_only, false)
}

/// Resolve the persisted [`gfe_core::model::SortSpec`] when saving the settings
/// dialog. Normally the form only edits `key` and preserves `dir`/`dirs_first`,
/// but after `ResetDefaults` (`reset_sort_spec == true`), Save restores shipped
/// `dir` and `dirs_first` defaults as well.
pub fn resolved_sort_spec_for_save(
    persisted: gfe_core::model::SortSpec,
    sort_key: gfe_core::model::SortKey,
    reset_sort_spec: bool,
) -> gfe_core::model::SortSpec {
    if reset_sort_spec {
        gfe_core::model::SortSpec {
            key: sort_key,
            ..Default::default()
        }
    } else {
        gfe_core::model::SortSpec {
            key: sort_key,
            ..persisted
        }
    }
}

/// Shipped display/file defaults derived from [`crate::settings::Settings::default`]
/// so `ResetDefaults` cannot drift from persisted schema defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayDefaults {
    pub theme_choice: crate::settings::ThemeChoice,
    pub theme_str: &'static str,
    pub view_str: &'static str,
    pub sort_str: &'static str,
    pub show_hidden: bool,
    pub show_thumbnails: bool,
    pub use_default_app_icons: bool,
    pub column_prefs: ColumnPrefs,
}

impl DisplayDefaults {
    /// Build the canonical display defaults from [`crate::settings::Settings::default`].
    pub fn shipped() -> Self {
        let defaults = crate::settings::Settings::default();
        let theme_str = match defaults.theme_choice {
            crate::settings::ThemeChoice::Light => "light",
            crate::settings::ThemeChoice::Dark => "dark",
            crate::settings::ThemeChoice::WarmLight => "warm_light",
            crate::settings::ThemeChoice::Nord => "nord",
            crate::settings::ThemeChoice::HighContrastLight => "high_contrast_light",
            crate::settings::ThemeChoice::HighContrastDark => "high_contrast_dark",
            crate::settings::ThemeChoice::System => "system",
        };
        let view_str = match defaults.view {
            crate::settings::ViewLayout::Details => "details",
            crate::settings::ViewLayout::Icons => "icons",
        };
        let sort_str = match defaults.sort.key {
            gfe_core::model::SortKey::Name => "name",
            gfe_core::model::SortKey::Kind => "kind",
            gfe_core::model::SortKey::Size => "size",
            gfe_core::model::SortKey::Modified => "modified",
        };
        Self {
            theme_choice: defaults.theme_choice,
            theme_str,
            view_str,
            sort_str,
            show_hidden: defaults.show_hidden,
            show_thumbnails: defaults.show_thumbnails,
            use_default_app_icons: defaults.use_default_app_icons,
            column_prefs: defaults.column_prefs,
        }
    }
}

// ---------------------------------------------------------------------------
// Host trait
// ---------------------------------------------------------------------------

/// Implemented by the view that owns the settings overlay. Keeping the
/// callback in a trait means this module never mentions `Explorer` and the
/// parent only needs a short `impl` block plus an overlay layer in `render`.
pub trait SettingsUiHost: Render {
    /// Handle a user action emitted by the settings form.
    fn on_settings_action(&mut self, action: SettingsUiAction, cx: &mut Context<Self>);
}

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// Index of `choice` in an option list, defaulting to the first entry.
fn selected_index(options: &[(&str, &str)], choice: &str) -> usize {
    options
        .iter()
        .position(|(value, _)| *value == choice)
        .unwrap_or(0)
}

/// Case-insensitive substring filter used by the header search box. An empty
/// query matches everything.
fn matches_query(query: &str, keywords: &[&str]) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return true;
    }
    keywords
        .iter()
        .any(|candidate| candidate.to_lowercase().contains(&needle))
}

/// Caption of the dismiss button. With unsaved edits the neutral `キャンセル`
/// would hide the fact that closing discards them, so the label names the
/// consequence instead (`E12`). In a read-only session no edit can be saved,
/// so the neutral caption is enough even when controls were touched.
fn cancel_label(dirty: bool, read_only: bool) -> &'static str {
    if dirty && !read_only {
        "保存せず閉じる"
    } else {
        crate::strings::LABEL_CANCEL
    }
}

/// Caption of the Save button (AJ07). Read-only sessions must not offer a
/// button that silently does nothing, so the label says why saving is absent.
fn save_label(read_only: bool) -> &'static str {
    if read_only {
        "保存不可"
    } else {
        "保存"
    }
}

/// Text of the single, shared save-status line in the footer.
///
/// K13: this is the only place the "changes apply on Save" hint is rendered;
/// the Terminal tab used to repeat it in its body when the form was clean.
/// AJ07: a read-only session replaces every dirty/clean hint with the canonical
/// read-only footer so users are never told to press a disabled Save button.
/// AQ06: the dirty hint comes from `strings::STATUS_SETTINGS_DIRTY_HINT`.
fn footer_status_text(dirty: bool, read_only: bool) -> &'static str {
    if read_only {
        crate::strings::settings_read_only_footer!()
    } else if dirty {
        crate::strings::STATUS_SETTINGS_DIRTY_HINT
    } else {
        crate::strings::STATUS_SETTINGS_UNSAVED_HINT
    }
}

/// Always-visible key legend of the settings dialog footer (P10).
///
/// F1 is deliberately blocked inside the dialog, so the keys users would look
/// up in the help overlay have to be shown here. Kept to one compact line to
/// fit the 760px card next to the save/cancel buttons.
///
/// AR02: a read-only session disables the Save button, so the legend must not
/// advertise `Enter 保存`. The remaining keys stay identical in both variants.
fn settings_footer_legend(read_only: bool) -> &'static str {
    if read_only {
        concat!(
            "Tab/Shift+Tab 移動 / Ctrl+Tab・Ctrl+Shift+Tab タブ / ",
            crate::strings::settings_escape_hint!(),
            " / ",
            crate::strings::settings_tab_jump_keys!(),
            " 直接移動"
        )
    } else {
        concat!(
            "Tab/Shift+Tab 移動 / Ctrl+Tab・Ctrl+Shift+Tab タブ / Enter 保存 / ",
            crate::strings::settings_escape_hint!(),
            " / ",
            crate::strings::settings_tab_jump_keys!(),
            " 直接移動"
        )
    }
}

/// AG08: F1 help and README both point to the footer legend because F1 is
/// blocked inside the dialog, but the legend itself never said why F1 is
/// missing. Close that loop with a separate short line: keeping it out of
/// [`settings_footer_legend`] preserves the compact one-line key list and
/// makes it impossible to mistake the note for an F1 key entry.
fn settings_footer_f1_note() -> &'static str {
    "F1 はダイアログ内では無効（ヘルプの代わりに下部のキー凡例を参照）"
}

// ---------------------------------------------------------------------------
// Row shortcuts for controls without a Tab stop (M08)
// ---------------------------------------------------------------------------

/// Current values needed to turn a row shortcut into a concrete action.
///
/// `SettingsUiAction` deliberately has no "cycle" variant: adding one would
/// break the exhaustive `match` in `main.rs`'s `on_settings_action`, which is
/// outside this module's scope. The existing `SetTheme` / `SetView` /
/// `ToggleHidden` / `ToggleThumbnails` actions are already wired to the
/// dirty-flag and Save path, so the helper resolves the next value here
/// instead. The caller can fill this struct straight from its `SettingsUiState`
/// fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsRowValues<'a> {
    /// Current theme choice (`dark` / `light` / `system`).
    pub theme: &'a str,
    /// Current view choice (`details` / `icons`).
    pub view: &'a str,
    /// Current "show hidden files" switch state.
    pub hidden: bool,
    /// AK02: current "show image thumbnails" switch state.
    pub thumbnails: bool,
    /// Current "use default-opening application icons" switch state.
    pub default_app_icons: bool,
}

/// Map a bare letter pressed on a settings page to the row it controls.
///
/// The settings card's key guard in `main.rs` swallows global shortcuts, and
/// gpui-component 0.9.1 excludes `RadioGroup` / `Switch` from the Tab focus
/// cycle, so four rows are otherwise keyboard-inaccessible while the dialog
/// is open. This mapping is deliberately pure: it takes only the page, the key
/// and the current values, and returns an *existing* action for the host to
/// pass to `SettingsUiHost::on_settings_action`.
///
/// Keys are chosen to be free in the settings guard (only Tab, Enter, Escape,
/// Alt+1..5 and Alt+S are claimed there) and are scoped per page so the same
/// letter never controls two different rows:
///
/// | Page | Key | Row | Returned action |
/// |---|---|---|---|
/// | 外観 (`Appearance`) | `t` | 配色 (テーマ) | [`SettingsUiAction::SetTheme`] with [`settings_theme_next`] |
/// | 外観 (`Appearance`) | `v` | 既定のビュー | [`SettingsUiAction::SetView`] with [`settings_view_next`] |
/// | 外観 (`Appearance`) | `a` | ファイルアイコン | [`SettingsUiAction::ToggleDefaultAppIcons`] with [`settings_default_app_icons_next`] |
/// | ファイル (`Files`) | `h` | 隠しファイルを表示 | [`SettingsUiAction::ToggleHidden`] with [`settings_hidden_next`] |
/// | ファイル (`Files`) | `b` | 一覧に画像サムネイルを表示 | [`SettingsUiAction::ToggleThumbnails`] with [`settings_thumbnails_next`] |
///
/// AK02: `b` is free on the Files page — `h` is the hidden-files row, `s` is
/// reserved for `Alt+S` sorting (and must stay unclaimed by a bare key), and
/// the settings guard only claims Tab / Enter / Escape / Alt+digit / Alt+S.
///
/// Host requirements when wiring this in `main.rs`:
/// 1. Ignore the key while a text input owns focus (search / keymap / terminal)
///    — otherwise typing the letter would also change the setting.
/// 2. Only act when [`settings_row_is_visible`] says the row survives the
///    header search filter.
/// 3. Pass the action straight to `on_settings_action`; no new handler needed.
///
/// Key matching is case-insensitive and trimmed; modified chords such as
/// `"alt+t"` are intentionally *not* recognised, leaving Alt+S and Alt+1..5
/// exclusively to the existing tab/sort handlers.
pub fn settings_row_shortcut(
    tab: SettingsTab,
    key: &str,
    current: SettingsRowValues<'_>,
) -> Option<SettingsUiAction> {
    settings_row_keywords(tab, key)?;
    let key = key.trim().to_lowercase();
    match (tab, key.as_str()) {
        (SettingsTab::Appearance, "t") => Some(SettingsUiAction::SetTheme(
            settings_theme_next(current.theme).to_string(),
        )),
        (SettingsTab::Appearance, "v") => Some(SettingsUiAction::SetView(
            settings_view_next(current.view).to_string(),
        )),
        (SettingsTab::Appearance, "a") => Some(SettingsUiAction::ToggleDefaultAppIcons(
            settings_default_app_icons_next(current.default_app_icons),
        )),
        (SettingsTab::Files, "h") => Some(SettingsUiAction::ToggleHidden(settings_hidden_next(
            current.hidden,
        ))),
        (SettingsTab::Files, "b") => Some(SettingsUiAction::ToggleThumbnails(
            settings_thumbnails_next(current.thumbnails),
        )),
        _ => None,
    }
}

/// Keyword group of the row addressed by `key` on `tab`, if any. Shared with
/// [`settings_row_is_visible`] so the shortcut and the rendered filter cannot
/// drift apart.
fn settings_row_keywords(tab: SettingsTab, key: &str) -> Option<&'static [&'static str]> {
    match (tab, key.trim().to_lowercase().as_str()) {
        (SettingsTab::Appearance, "t") => Some(APPEARANCE_THEME_KEYWORDS),
        (SettingsTab::Appearance, "v") => Some(APPEARANCE_VIEW_KEYWORDS),
        (SettingsTab::Appearance, "a") => Some(APPEARANCE_ICONS_KEYWORDS),
        (SettingsTab::Files, "h") => Some(FILES_HIDDEN_KEYWORDS),
        (SettingsTab::Files, "b") => Some(FILES_THUMBNAILS_KEYWORDS),
        _ => None,
    }
}

/// Whether the row addressed by `key` on `tab` is rendered under the current
/// header search filter. The host should require this before acting on a row
/// shortcut, so typing `t` cannot silently change a row hidden by the filter.
/// Unknown keys are never visible.
pub fn settings_row_is_visible(tab: SettingsTab, key: &str, query: &str) -> bool {
    settings_row_keywords(tab, key).is_some_and(|keywords| matches_query(query, keywords))
}

/// Next theme value for the 外観 `t` shortcut, matching the global Alt+Shift+T
/// order (Dark → Light → System → Dark). Unknown/empty values start at `dark`,
/// the same fallback as `Settings::theme_choice` deserialization.
pub fn settings_theme_next(choice: &str) -> &'static str {
    match choice {
        "dark" => "light",
        "light" => "warm_light",
        "warm_light" => "nord",
        "nord" => "high_contrast_light",
        "high_contrast_light" => "high_contrast_dark",
        "high_contrast_dark" => "system",
        _ => "dark",
    }
}

/// Next view value for the 外観 `v` shortcut, matching the `details` / `icons`
/// persisted values. Unknown/empty values start at `details`, the explorer's
/// default layout.
pub fn settings_view_next(choice: &str) -> &'static str {
    match choice {
        "details" => "icons",
        _ => "details",
    }
}

/// Next switch value for the ファイル `h` shortcut.
pub fn settings_hidden_next(current: bool) -> bool {
    !current
}

/// AK02: next switch value for the ファイル `b` shortcut (image thumbnails).
pub fn settings_thumbnails_next(current: bool) -> bool {
    !current
}

/// Toggle helper for the default-application icons switch on the Appearance tab.
pub fn settings_default_app_icons_next(current: bool) -> bool {
    !current
}

// ---------------------------------------------------------------------------
// NW07: column preference editing (pure helpers)
// ---------------------------------------------------------------------------

/// Display label of a persisted column key, matching the list header.
pub fn column_label(key: &str) -> &'static str {
    match key {
        "name" => "名前",
        "kind" => "種類",
        "size" => "サイズ",
        "modified" => "更新日時",
        _ => "不明",
    }
}

/// Stable element ids for one column row: `(switch, move-up, move-down)`.
/// Returning `'static` strings keeps the GPUI widget ids unique without
/// relying on dynamic `String` ids.
fn column_ids(key: &str) -> (&'static str, &'static str, &'static str) {
    match key {
        "name" => (
            "settings-column-name",
            "settings-column-name-up",
            "settings-column-name-down",
        ),
        "kind" => (
            "settings-column-kind",
            "settings-column-kind-up",
            "settings-column-kind-down",
        ),
        "size" => (
            "settings-column-size",
            "settings-column-size-up",
            "settings-column-size-down",
        ),
        "modified" => (
            "settings-column-modified",
            "settings-column-modified-up",
            "settings-column-modified-down",
        ),
        _ => (
            "settings-column-unknown",
            "settings-column-unknown-up",
            "settings-column-unknown-down",
        ),
    }
}

/// Return the visibility list after showing/hiding `key`, or `None` when the
/// request is a no-op (unknown key, already in the requested state, or hiding
/// the last remaining column). Keeping at least one column avoids an empty
/// header with no sort affordance.
pub fn column_visibility(visible: &[String], key: &str, show: bool) -> Option<Vec<String>> {
    if !is_known_column_key(key) {
        return None;
    }
    let mut next = visible.to_vec();
    let position = next.iter().position(|entry| entry == key);
    match (show, position) {
        (true, None) => {
            next.push(key.to_string());
            Some(next)
        }
        (false, Some(index)) if next.len() > 1 => {
            next.remove(index);
            Some(next)
        }
        _ => None,
    }
}

/// Return the visibility list after moving `key` by `delta` positions
/// (`-1` = left/up, `+1` = right/down), or `None` when the move is impossible.
pub fn column_reordered(visible: &[String], key: &str, delta: isize) -> Option<Vec<String>> {
    let from = visible.iter().position(|entry| entry == key)?;
    let to = if delta < 0 {
        from.checked_sub(delta.unsigned_abs())?
    } else {
        from.checked_add(delta as usize)?
    };
    if to == from || to >= visible.len() {
        return None;
    }
    let mut next = visible.to_vec();
    next.remove(from);
    next.insert(to, key.to_string());
    Some(next)
}

/// Acceptance predicate for a persisted column width (AQ05). This mirrors the
/// filter in `main.rs::column_width` and the check in
/// `settings.rs::ColumnPrefs::validate`: only finite values inside the supported
/// pixel range are usable; NaN, infinities and out-of-range values fall back to
/// the built-in default instead of being rendered verbatim.
pub(crate) fn is_valid_column_width(width: f32) -> bool {
    width.is_finite() && (COLUMN_MIN_WIDTH..=COLUMN_MAX_WIDTH).contains(&width)
}

/// Compact width caption shown next to a column row: the effective px width,
/// or 自動 for the Name column's stretch cell when no override is stored.
/// Invalid stored overrides are ignored just like the header renderer does.
pub fn column_width_label(prefs: &ColumnPrefs, key: &str) -> String {
    let width = prefs
        .widths
        .get(key)
        .copied()
        .filter(|width| is_valid_column_width(*width))
        .unwrap_or_else(|| crate::settings::default_column_width(key));
    if width <= 0.0 {
        "自動".to_string()
    } else {
        format!("{width:.0}px")
    }
}

// ---------------------------------------------------------------------------
// Focus order (I05)
// ---------------------------------------------------------------------------

/// Individual keyboard-focusable control within a Files-tab column row (#46).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsColumnControl {
    /// Visibility toggle switch for the column.
    Toggle,
    /// Move column earlier (`↑`) button.
    MoveUp,
    /// Move column later (`↓`) button.
    MoveDown,
}

impl SettingsColumnControl {
    const fn slot(self) -> usize {
        match self {
            Self::Toggle => 0,
            Self::MoveUp => 1,
            Self::MoveDown => 2,
        }
    }
}

/// Visual order of column rows in the Files tab: visible columns first in
/// stored order, followed by hidden columns in canonical [`COLUMN_KEYS`] order.
fn ordered_column_keys(prefs: &ColumnPrefs) -> Vec<String> {
    let mut ordered = prefs.visible.clone();
    for key in COLUMN_KEYS {
        let key = key.to_string();
        if !ordered.contains(&key) {
            ordered.push(key);
        }
    }
    ordered
}

/// Resolve the [`SettingsUiAction`] triggered when activating a focused column
/// control via `Enter` or `Space`. Disabled `MoveUp` / `MoveDown` controls
/// return `None`.
pub fn settings_column_control_action(
    key_index: usize,
    control: SettingsColumnControl,
    prefs: &ColumnPrefs,
) -> Option<SettingsUiAction> {
    let key = *COLUMN_KEYS.get(key_index)?;
    let position = prefs.visible.iter().position(|k| k == key);
    let visible_len = prefs.visible.len();
    match control {
        SettingsColumnControl::Toggle => Some(SettingsUiAction::SetColumnVisible {
            key: key.to_string(),
            visible: position.is_none(),
        }),
        SettingsColumnControl::MoveUp => {
            if position.is_some_and(|index| index > 0) {
                Some(SettingsUiAction::MoveColumn {
                    key: key.to_string(),
                    delta: -1,
                })
            } else {
                None
            }
        }
        SettingsColumnControl::MoveDown => {
            if position.is_some_and(|index| index + 1 < visible_len) {
                Some(SettingsUiAction::MoveColumn {
                    key: key.to_string(),
                    delta: 1,
                })
            } else {
                None
            }
        }
    }
}

/// Choose a valid fallback control on the same column row when keyboard focus
/// rests on a column control that just became disabled (for example, `MoveUp`
/// after reaching the first visible slot, `MoveDown` after reaching the last
/// visible slot, or either move button after hiding a column).
///
/// Returns `None` if the focused control is still enabled (so focus should stay
/// put) or if `key_index` is out of range.
pub fn settings_column_focus_fallback(
    key_index: usize,
    control: SettingsColumnControl,
    prefs: &ColumnPrefs,
) -> Option<SettingsColumnControl> {
    COLUMN_KEYS.get(key_index)?;
    if settings_column_control_action(key_index, control, prefs).is_some() {
        return None;
    }
    let candidates = match control {
        SettingsColumnControl::MoveUp => [
            SettingsColumnControl::MoveDown,
            SettingsColumnControl::Toggle,
        ],
        SettingsColumnControl::MoveDown => {
            [SettingsColumnControl::MoveUp, SettingsColumnControl::Toggle]
        }
        SettingsColumnControl::Toggle => return None,
    };
    candidates
        .into_iter()
        .find(|&candidate| settings_column_control_action(key_index, candidate, prefs).is_some())
}

/// Keyboard-focusable controls of the settings card, in visual order.
///
/// gpui-component 0.9.1 has per-widget focus handles (including
/// `Button::track_focus`) but no generic `TabIndex` traversal across the
/// mixed controls used here, so the card owns an explicit order instead of
/// relying on the window's global tab stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsFocusTarget {
    /// Header search box (always rendered).
    Search,
    /// Files-tab column editor control (`COLUMN_KEYS` index + control kind).
    Column {
        /// Index into [`COLUMN_KEYS`].
        key_index: usize,
        /// Which control on that column row receives focus.
        control: SettingsColumnControl,
    },
    /// Shortcuts-tab keymap editor (visible only when its row matches).
    Keymap,
    /// Terminal-tab command editor (visible only when its row matches).
    Terminal,
    /// Footer reset-display-defaults button (omitted in read-only mode).
    Reset,
    /// Footer discard button (always rendered).
    Cancel,
    /// Footer save button (always rendered).
    Save,
}

/// Focusable controls currently rendered, in tab order, using default column
/// preferences. See [`settings_focus_order_with_columns`] for custom column
/// state.
pub fn settings_focus_order(
    tab: SettingsTab,
    query: &str,
    read_only: bool,
) -> Vec<SettingsFocusTarget> {
    settings_focus_order_with_columns(tab, query, read_only, &ColumnPrefs::default())
}

/// Focusable controls currently rendered, in tab order.
///
/// Pure so the cycle can be tested without a GPUI window. The active tab's
/// text editor and enabled column controls are included only when their rows
/// survive the header search filter; an empty query matches every row,
/// mirroring [`matches_query`]. Disabled column move buttons (`↑` on the first
/// visible column, `↓` on the last visible column, and both on hidden columns)
/// are omitted so keyboard users never Tab onto a dead control.
///
/// AR02: in a read-only session the Save button is disabled, so it is left out
/// of the cycle entirely — keyboard users must not Tab onto a dead control.
pub fn settings_focus_order_with_columns(
    tab: SettingsTab,
    query: &str,
    read_only: bool,
    column_prefs: &ColumnPrefs,
) -> Vec<SettingsFocusTarget> {
    let mut order = vec![SettingsFocusTarget::Search];
    let query = query.trim();
    match tab {
        SettingsTab::Files if matches_query(query, FILES_COLUMN_KEYWORDS) => {
            let visible_len = column_prefs.visible.len();
            for key in ordered_column_keys(column_prefs) {
                let Some(key_index) = COLUMN_KEYS.iter().position(|candidate| *candidate == key)
                else {
                    continue;
                };
                let position = column_prefs.visible.iter().position(|k| *k == key);
                order.push(SettingsFocusTarget::Column {
                    key_index,
                    control: SettingsColumnControl::Toggle,
                });
                if position.is_some_and(|index| index > 0) {
                    order.push(SettingsFocusTarget::Column {
                        key_index,
                        control: SettingsColumnControl::MoveUp,
                    });
                }
                if position.is_some_and(|index| index + 1 < visible_len) {
                    order.push(SettingsFocusTarget::Column {
                        key_index,
                        control: SettingsColumnControl::MoveDown,
                    });
                }
            }
        }
        SettingsTab::Shortcuts if matches_query(query, SHORTCUTS_KEYMAP_KEYWORDS) => {
            order.push(SettingsFocusTarget::Keymap);
        }
        SettingsTab::Terminal if matches_query(query, TERMINAL_COMMAND_KEYWORDS) => {
            order.push(SettingsFocusTarget::Terminal);
        }
        _ => {}
    }
    if !read_only {
        order.push(SettingsFocusTarget::Reset);
    }
    order.push(SettingsFocusTarget::Cancel);
    if !read_only {
        order.push(SettingsFocusTarget::Save);
    }
    order
}

/// Next target after `current` in `order`, wrapping at both ends.
///
/// An unknown (or `None`) current target starts at the first entry, or the
/// last one when going backwards, so Tab always moves focus somewhere useful.
pub fn next_settings_focus(
    order: &[SettingsFocusTarget],
    current: Option<SettingsFocusTarget>,
    backwards: bool,
) -> Option<SettingsFocusTarget> {
    if order.is_empty() {
        return None;
    }
    let len = order.len();
    let index = current.and_then(|target| order.iter().position(|item| *item == target));
    let next = match index {
        Some(index) if backwards => (index + len - 1) % len,
        Some(index) => (index + 1) % len,
        None if backwards => len - 1,
        None => 0,
    };
    order.get(next).copied()
}

mod catalog;
mod render;

pub use catalog::{no_match_hint, tabs_matching_query};
#[cfg(test)]
use catalog::{
    APPEARANCE_ICONS_DESCRIPTION, APPEARANCE_THEME_DESCRIPTION, APPEARANCE_VIEW_DESCRIPTION,
    FILES_COLUMN_DESCRIPTION, FILES_HIDDEN_DESCRIPTION, FILES_SORT_DESCRIPTION,
    FILES_SORT_KEYWORDS, FILES_THUMBNAILS_DESCRIPTION, PERSONALIZE_INFO_KEYWORDS,
    PERSONALIZE_PALETTE_CHANGE_HINT, PERSONALIZE_PALETTE_KEYWORDS, SEARCH_HISTORY_CHIPS_HELP,
    SETTINGS_KEYMAP_INPUT_HINT, SHORTCUTS_DEFAULTS_KEYWORDS, SHORTCUTS_DEFAULT_LINES,
    TERMINAL_COMMAND_SETTINGS_HINT,
};
use catalog::{
    APPEARANCE_ICONS_KEYWORDS, APPEARANCE_THEME_KEYWORDS, APPEARANCE_VIEW_KEYWORDS,
    FILES_COLUMN_KEYWORDS, FILES_HIDDEN_KEYWORDS, FILES_THUMBNAILS_KEYWORDS,
    SETTINGS_SEARCH_PLACEHOLDER, SHORTCUTS_KEYMAP_KEYWORDS, TERMINAL_COMMAND_KEYWORDS,
};
pub use render::render_settings_content;
#[cfg(test)]
use render::{
    personalize_info_lines, personalize_license_info_line, personalize_source_info_line,
    personalize_version_info_line,
};

// ---------------------------------------------------------------------------
// Tests (pure — no GPUI window required)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod column_prefs_ui_tests;
#[cfg(test)]
mod tests;
