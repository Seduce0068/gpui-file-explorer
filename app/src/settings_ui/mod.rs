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

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::Disableable;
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
    /// Terminal startup command editor.
    pub terminal_input: Entity<InputState>,
    /// Keymap override editor (`action=chord` entries separated by `;`).
    pub keymap_input: Entity<InputState>,
    /// Settings search box in the card header; filters rows by caption.
    pub search_input: Entity<InputState>,
    /// Focus handles for each column's `[toggle, move_up, move_down]` controls,
    /// indexed by `COLUMN_KEYS` position (#46).
    pub column_focus: Vec<[FocusHandle; 3]>,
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
            terminal_input,
            keymap_input,
            search_input,
            column_focus: COLUMN_KEYS
                .iter()
                .map(|_| [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()])
                .collect(),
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
    /// current focus (column controls or `cancel_focus`), `read_only` mode,
    /// and IME composition.
    pub fn enter_action(&self, window: &Window, cx: &App) -> Option<SettingsUiAction> {
        settings_enter_action_with_column(
            self.focused_column_control(window),
            &self.column_prefs,
            self.cancel_focus.is_focused(window),
            self.read_only,
            self.is_composing(cx),
        )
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
    if ime_composing {
        return None;
    }
    if let Some((key_index, control)) = focused_column {
        return settings_column_control_action(key_index, control, prefs);
    }
    settings_enter_action(cancel_focused, read_only, false)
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

// Search keyword sets, one per visible row. They are shared by the per-row
// filter in `render_settings_content` and by `tabs_matching_query`, so a row and
// the cross-tab hint derived from it can never drift apart.
// M09: each array also carries the words actually rendered in that row's
// caption, description and section title — users search what they can see, not
// the internal option value. V07: the persisted `settings.json` key name is
// included as well, because recovery hints quote that exact key and the
// placeholder advertises "キー名で検索". Keep the lists in sync with the row
// markup below.
const APPEARANCE_THEME_KEYWORDS: &[&str] = &[
    "テーマ",
    "theme",
    // V07: the persisted `settings.json` key name must be searchable too —
    // recovery hints (e.g. strings.rs) name that key, and the placeholder
    // promises "キー名で検索". Without it those hints lead to a zero-hit search.
    "theme_choice",
    // AF04: README shows the persisted serde values verbatim, so searching the
    // exact `settings.json` value must land on this editable row as well.
    "dark",
    "light",
    "system",
    "ダーク",
    "ライト",
    "システム",
    "配色",
    // AB13: 「色 / カラー」は個人化のカラーパレット（表示専用）にも一致するが、
    // 実際に変更できるのはこの外観タブのテーマ行。検索が編集可能な行へも届く
    // ように、ここにも明示的に追加する。
    "色",
    "カラー",
    "外観",
    // "アプリ全体の明るさを切り替えます（t でキーボードから切替）"
    "明るさ",
    "切り替え",
    "キーボード",
    "切替",
];
const APPEARANCE_VIEW_KEYWORDS: &[&str] = &[
    "レイアウト",
    "view",
    // AF04: the serde values quoted in README (`"details"` / `"icons"`) are
    // what users copy out of settings.json, so they must be searchable too.
    "details",
    "icons",
    "一覧",
    "アイコン",
    "表示",
    // AC06: the section heading rendered above this row is "表示レイアウト";
    // searching the whole visible phrase must land on this row.
    "表示レイアウト",
    "外観",
    // "既定のビュー" / "詳細一覧またはアイコン一覧を選択します（v でキーボードから切替）"
    "ビュー",
    "既定のビュー",
    "詳細一覧",
    "選択",
    "キーボード",
    "切替",
];
const FILES_HIDDEN_KEYWORDS: &[&str] = &[
    "隠しファイル",
    "hidden",
    // V07: persisted `settings.json` key name (see APPEARANCE_THEME_KEYWORDS).
    "show_hidden",
    "ファイル",
    "ドットファイル",
    // Visible on this row: "ファイルの表示" (section) / "隠しファイルを表示" (label).
    // AC06: the whole section heading is a likely search phrase, not just 表示.
    "ファイルの表示",
    "表示",
    // "名前が . で始まるファイルとフォルダを一覧に含めます（h でキーボードから切替）"
    "ドット",
    "フォルダ",
    "一覧",
    "キーボード",
    "切替",
    // AH04: the canonical directory-view-only note embedded in this row prints
    // ディレクトリ; searching that visible word must surface this row.
    "ディレクトリ",
];
const FILES_SORT_KEYWORDS: &[&str] = &[
    "並び",
    "sort",
    "ファイル",
    "順序",
    "Alt+S",
    // AC06: the rendered section heading is "並び替え" and the row label is
    // "既定の並び順"; users copy those whole phrases into the search box.
    "並び替え",
    "既定の並び順",
    // "既定の並び順" / "…基準となる項目（Alt+S でキーボードから切替）"
    "並び順",
    "既定",
    "キーボード",
    "切替",
    "基準",
    // Y04: the radio group shows `SortKey::label()` values (main.rs
    // `sort_options`), so the visible choice labels stay searchable.
    // AF04: README also documents the persisted serde values verbatim, so the
    // exact `name`/`kind`/`size`/`modified` strings must resolve here too.
    // The direction words are the header-click wording documented in README.
    "name",
    "kind",
    "size",
    "modified",
    "名前",
    "種類",
    "サイズ",
    "更新日時",
    "昇順",
    "降順",
    // AP04: 「昇順/降順は一覧のヘッダクリックで切替」と行説明にある言葉。
    // 見えている語で検索したときに dead-end しないよう両ファイルタブ行に載せる。
    "ヘッダ",
    "チェックボックス",
    // AH04: the canonical directory-view-only note embedded in this row prints
    // ディレクトリ; searching that visible word must surface this row.
    "ディレクトリ",
];
/// NW07: keywords of the column editor row on the Files page.
const FILES_COLUMN_KEYWORDS: &[&str] = &[
    "列",
    "一覧の列",
    "column",
    "columns",
    "column_prefs",
    // AQ04 / BN07: the canonical width note still names the advanced
    // settings.json path, and now also advertises drag / auto-save words.
    // Searching any of those visible words must surface this tab.
    "settings.json",
    "ドラッグ",
    "自動保存",
    // AR04: the note spells the full key `column_prefs.widths` (and README
    // quotes it too), so searching the whole visible key must also match —
    // `matches_query` uses `candidate.contains(needle)` and would otherwise
    // reject the longer query.
    "column_prefs.widths",
    "widths",
    "幅",
    "width",
    "順番",
    "並べ替え",
    "非表示",
    "名前",
    "種類",
    "サイズ",
    "更新日時",
    // AP04: 「一覧ヘッダに出す列」「チェックボックスで表示/非表示」は
    // 行の説明にそのまま出る語なので、検索語としても解決させる。
    "ヘッダ",
    "チェックボックス",
];
/// NW09: keywords of the thumbnail toggle row on the Files page. The persisted
/// `settings.json` key is included for the "キー名で検索" promise, alongside the
/// words actually rendered in the row caption/description.
const FILES_THUMBNAILS_KEYWORDS: &[&str] = &[
    "サムネイル",
    "画像サムネイル",
    "一覧に画像サムネイルを表示",
    "thumbnail",
    "thumbnails",
    "show_thumbnails",
    "画像",
    "実画像",
    "一覧",
    "表示",
    "ファイルの表示",
    // AT04: DESCRIPTION / F1 の「アイコングリッド」に出る語も検索可能にする。
    "グリッド",
    "8 MiB",
    "symlink",
    // AK02: the bare-key hint rendered in FILES_THUMBNAILS_DESCRIPTION must be
    // searchable, just like the t/v/h rows.
    "キーボード",
    "切替",
    "b",
];
const SHORTCUTS_KEYMAP_KEYWORDS: &[&str] = &[
    "ショートカット",
    "キー",
    "keymap",
    "キーバインド",
    "割り当て",
    // Users search by the chord they remember, not by the row label (H09).
    "Alt+K",
    "Ctrl+,",
    "Ctrl+Tab",
    "Ctrl+Shift+Tab",
    "F1",
    // The no-match hint names these direct-jump chords; searching that wording
    // must land on the Shortcuts page too (L03).
    "Alt+数字",
    // AW21: the exact section heading must itself be a keyword, not just its
    // "ショートカット" substring — copying the heading from the card must work.
    "キーボードショートカット",
    // Visible hint + section title ("キーボードショートカット", "操作=キー",
    // "unbind アクション名", "置き換わります", "入力します").
    "キーボード",
    "操作",
    "入力",
    "unbind",
    "置き換え",
    // AS02: `keymap_format_hint!()` (embedded in SETTINGS_KEYMAP_INPUT_HINT)
    // and the F1 Alt+K row both say 「アクション名」/「unbind アクション名」.
    // Without this alias, copying that visible word into the search box
    // dead-ends; the shorter substring 「アクション」 is covered by it too.
    "アクション名",
    // AA05/M09: SETTINGS_KEYMAP_INPUT_HINT prints the example
    // "open_preview=ctrl+shift+p; quit=ctrl+q". Users copy that wording into
    // this search box, so every token must resolve to the Shortcuts tab
    // instead of dead-ending. Lowercase chords match case-insensitively.
    "open_preview",
    "ctrl+shift+p",
    "quit",
    "ctrl+q",
    // AG01: the reserved-action note also prints `open_settings`; searching
    // that action name must surface this tab instead of dead-ending.
    "open_settings",
    // AH03: the same reserved-keys note prints the lowercase word `escape`.
    // `Esc` in SHORTCUTS_DEFAULTS_KEYWORDS does not contain it, so without this
    // alias copying the visible word into the search box dead-ends.
    "escape",
    // AP05: the input hint embeds `keymap_reset_guidance!()` and
    // `reserved_keys_note!()` ("一括リセットのボタンはありません" / "予約キーです").
    // Those visible words must resolve to this tab rather than dead-ending.
    "リセット",
    // ヒントの原文は「一括リセット」なので、そのままコピーした検索も届ける。
    "一括リセット",
    // AQ03: the same guidance prints the English word `reset` inside
    // `KeyMap::reset`. The katakana aliases above do not contain the ASCII
    // substring, so copying the visible word would otherwise dead-end.
    "reset",
    "予約キー",
    // AW01: SETTINGS_KEYMAP_INPUT_HINT embeds `keymap_format_hint!()`
    // ("形式: アクション名 コード または unbind アクション名") and the
    // 「この欄でも `unbind アクション名` で解除できます」 sentence. Copying
    // those visible words into the search box must reach this tab, not
    // dead-end with a zero-hit hint.
    "形式",
    "コード",
    "解除",
];
/// Searchable keywords of the "既定のショートカット" row group.
///
/// T07: every *chord* keyword below is a substring of a row rendered from
/// [`SHORTCUTS_DEFAULT_LINES`] (enforced by
/// `tests::every_shortcut_keyword_is_rendered`). Without that invariant a
/// search could report "一致があります" for a tab that never shows the typed
/// chord — the failure mode the `no_match_hint` comment warns about. The
/// leading non-chord aliases are search-only synonyms of visible wording
/// (section title / row text) and are listed in `tests::SEARCH_ALIAS_KEYWORDS`.
const SHORTCUTS_DEFAULTS_KEYWORDS: &[&str] = &[
    // Search-only wording aliases (visible as the section title / row text).
    "既定",
    "default",
    // AW21: the exact section title as rendered by 「主な既定のショートカット」.
    "主な既定のショートカット",
    "ショートカット",
    "キー",
    "主な",
    "タブ",
    "直接移動",
    "Alt+数字",
    "ヘルプ",
    "キー一覧",
    "場所",
    "設定を開く",
    // Chords from the F1 help "ナビゲーション" section.
    "Enter",
    "↑",
    "↓",
    "Ctrl+L",
    "Ctrl+B",
    "Alt+←",
    "Alt+→",
    "Alt+↑",
    "Backspace",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Ctrl+P",
    "Ctrl+Shift+L",
    // AQ02: 「Ctrl+P … クイックジャンプ」「Alt+↑ / Backspace … 親フォルダ」
    // 「Ctrl+B … サイドバー」の行説明に出る語も検索可能にする。正規ラベルは
    // strings.rs の定数を参照し、表示文言との drift を防ぐ。
    crate::strings::FUZZY_JUMP_LABEL,
    crate::strings::PARENT_FOLDER_LABEL,
    "サイドバー",
    // Chords from the F1 help "選択" section.
    "Ctrl+A",
    "Ctrl+Space",
    "Shift+↑↓",
    // AT08: F1 のキー列を Home/End まで拡張したので、その完全形も検索可能にする。
    "Shift+↑↓/Home/End",
    // Chords from the F1 help "ファイル操作" section.
    "Ctrl+C",
    "Ctrl+X",
    "Ctrl+V",
    "Ctrl+Shift+C",
    "F2",
    "Delete",
    "R",
    "Ctrl+Enter",
    "Ctrl+Shift+N",
    "Ctrl+Z",
    "Ctrl+Shift+Z",
    "Ctrl+Shift+U",
    // NW08: the keyboard paths to the context menu live in the F1 row's
    // description (its key column stays "右クリック"), so make both searchable
    // from this dialog where F1 itself is disabled.
    "Shift+F10",
    "Menu",
    // Chords from the F1 help "表示" section.
    "Ctrl+1",
    "Ctrl+2",
    "Ctrl+H",
    "Ctrl+R",
    "F5",
    "Ctrl+F",
    "Ctrl+Shift+F",
    "Ctrl+I",
    "Space",
    "F3",
    "Alt+Shift+T",
    // Chords from the F1 help "タブ・ブックマーク" section.
    "Ctrl+T",
    "Ctrl+W",
    "Ctrl+Shift+T",
    "Ctrl+Tab",
    "Ctrl+Shift+Tab",
    "Ctrl+Shift+PageUp",
    "Ctrl+Shift+PageDown",
    "Ctrl+D",
    // Chords from the F1 help "その他" section, plus the settings-dialog
    // chords rendered on this tab (they live in dialog descriptions in F1).
    "F1",
    "F4",
    "Alt+T",
    "Alt+K",
    "Esc",
    // AS01: the Esc row and the footer legend both render
    // `settings_escape_hint!()` = 「Esc で閉じる（未保存変更は破棄）」.
    // 「未保存」/「破棄」are visible words, so they must resolve here as well.
    "未保存",
    "破棄",
    "Ctrl+Q",
    "Ctrl+,",
    "Alt+1",
    "Alt+2",
    "Alt+3",
    "Alt+4",
    "Alt+5",
    "Alt+1〜5",
    "Alt+S",
    // AK02: bare Files-page key for the thumbnail row (F1 help "その他").
    "b",
];

/// Placeholder of the settings-page search field. Chord names such as `Alt+K`
/// are searchable too, so the wording must advertise that (R07 / AS14).
const SETTINGS_SEARCH_PLACEHOLDER: &str = "設定・キー名・ショートカットキーで検索…";

/// Shortcuts-tab keymap hint. Unlike the Alt+K dialog this field replaces the
/// whole override list on Save, so that consequence must be spelled out where
/// the user is typing (H04). Per-entry `unbind アクション名` is accepted here
/// too (the Save handler parses it through `parse_keymap_input`), so the hint
/// must not send users to Alt+K for something this field can do itself (K04).
/// M04: like `strings::KEYMAP_INPUT_HINT`, it also names `open_settings` as a
/// reserved action — `Ctrl+,` is fixed and cannot be rebound (or unbound)
/// from either editor, so promising otherwise here would mislead the user.
/// Z07/Z12: the reserved-key note and the `MAX_KEYMAP_OVERRIDES` cap come from
/// the canonical `strings.rs` definitions via the shared macro/literal.
/// AC08: the format itself also comes from `strings::KEYMAP_FORMAT_HINT`, so
/// the invalid-input notice in `main.rs` can quote the very same wording.
/// AI06/AI10: the "no bulk reset button" guidance is embedded from
/// `strings::keymap_reset_guidance!()` too. F1 is blocked while the settings
/// dialog owns the keyboard, so this in-card hint is the only in-app place
/// that explains how to return all overrides to their defaults.
const SETTINGS_KEYMAP_INPUT_HINT: &str = concat!(
    crate::strings::keymap_format_hint!(),
    "複数指定は ; で区切ります（例: open_preview=ctrl+shift+p; quit=ctrl+q）。保存すると一覧は入力内容で置き換わります（一部追加ではありません）。この欄でも `unbind アクション名` で解除できます。",
    crate::strings::reserved_keys_note!(),
    "。open_settings は Ctrl+, 固定で変更できません（unbind も不可）。最大 64 件まで。",
    crate::strings::keymap_reset_guidance!()
);

/// Descriptions of the four rows with a bare-letter shortcut, plus the
/// existing Alt+S row. Kept as constants so the visible hint can be regression
/// tested without a GPUI window. F1 is blocked while the settings dialog owns
/// the keyboard, so each row still names its own key inline even though the
/// same t/v/h/b keys are also listed in `strings::HELP_SECTIONS` (N04). The
/// shared typing-guard suffix (W07/X13) comes from the single canonical
/// `strings::settings_input_guard_note!()` literal and is mirrored by the F1
/// help rows, the Shortcuts-tab Alt+S row and README;
/// `typing_guard_note_is_synced_across_row_hints_help_and_readme` keeps all of
/// them in step.
const APPEARANCE_THEME_DESCRIPTION: &str = concat!(
    "アプリ全体の明るさを切り替えます（t でキーボードから切替）",
    crate::strings::settings_input_guard_note!()
);
const APPEARANCE_VIEW_DESCRIPTION: &str = concat!(
    "詳細一覧またはアイコン一覧を選択します（v でキーボードから切替）",
    crate::strings::settings_input_guard_note!()
);
// AD06: 隠し表示と並び順はディレクトリ表示だけが対象（ゴミ箱ビューでは
// main.rs が Ctrl+H / 並び替えを拒否する）。F1 の共通注記と同じ文言を
// マクロから埋め込み、設定行とヘルプが drift しないようにする。
const FILES_HIDDEN_DESCRIPTION: &str = concat!(
    "名前が . で始まるファイルとフォルダを一覧に含めます（h でキーボードから切替）",
    crate::strings::settings_input_guard_note!(),
    "。",
    crate::strings::directory_view_only_note!()
);
const FILES_SORT_DESCRIPTION: &str = concat!(
    "ファイル一覧を開いたときの基準となる項目（Alt+S でキーボードから切替）",
    crate::strings::settings_input_guard_note!(),
    // AB14: 「昇順 / 降順」はダイアログ内の切替ではなく一覧ヘッダのクリック
    // で切り替わる。検索語がこの行に一致したとき、見た目にも根拠を示す。
    "。昇順/降順は一覧のヘッダクリックで切替",
    "。",
    crate::strings::directory_view_only_note!()
);
/// AP03 / BN07: 列幅は一覧ヘッダのドラッグで変更・自動保存される。旧「設定 UI
/// では表示のみ」という案内は撤回し、正規文言を F1 と共有する。
/// AQ07: 「最後の 1 列は非表示にできません」も F1 と同じ正規マクロから埋め込む。
const FILES_COLUMN_DESCRIPTION: &str = concat!(
    "一覧ヘッダに出す列と順番を選びます（チェックボックスで表示/非表示、↑↓で並べ替え。",
    crate::strings::last_column_visibility_note!(),
    "）。",
    crate::strings::column_width_settings_note!()
);
/// NW09: description of the thumbnail toggle. Kept as a constant so the search
/// keywords and the rendered wording cannot drift apart. AK02 adds the same
/// bare-key hint and canonical typing-guard note as the other row shortcuts.
const FILES_THUMBNAILS_DESCRIPTION: &str = concat!(
    "画像ファイルを実画像のサムネイルで一覧/グリッドに表示します（8 MiB 以下・非 symlink のみ）",
    "（b でキーボードから切替）",
    crate::strings::settings_input_guard_note!()
);

/// 表示専用のカラーパレット行に添える、編集可能なテーマ行への案内（AB13）。
///
/// パレットの見本は読み取り専用なので、「色 / カラー」で検索したユーザーが
/// 変更先を見失わないように外観タブを明示する。純粋な文字列なのでテストから
/// も参照でき、レンダリングと文言が乖離しない。
const PERSONALIZE_PALETTE_CHANGE_HINT: &str = "配色は外観タブのテーマ設定で変更できます";

/// Rows of the "主な既定のショートカット" list, kept as one constant so the
/// Shortcuts tab, F1 help (`strings::HELP_SECTIONS`) and README cannot drift
/// apart. The chord names are also searchable via `SHORTCUTS_DEFAULTS_KEYWORDS`
/// (L03/L07).
///
/// T06: this is a full 1:1 mirror of the keyboard rows in F1 help, not a loose
/// sample — `tests::shortcut_rows_and_f1_help_keys_are_bidirectional` checks
/// both directions. Each row puts the F1 help key verbatim before the ` … `
/// separator so the mirror is mechanical. Two groups are documented exceptions:
///
/// * Prose / mouse / metadata help rows (gestures, "ゴミ箱ビュー", the dialog
///   guidance entries and the license row) have no chord to render. AW20 keeps
///   the mouse-gesture rows that matter for discovery (currently
///   `ダブルクリック`) in this list even though F1 exempts them from the chord
///   mirror; they are listed in `SETTINGS_ONLY_KEYS` in the tests.
/// * `Alt+1〜5` and `Alt+S` appear in F1 help *descriptions* of the dialog
///   entries rather than as keys, because F1 is swallowed while the settings
///   dialog owns the keyboard; they are still shown here so the user can find
///   the dialog's own keys before opening it.
const SHORTCUTS_DEFAULT_LINES: &[&str] = &[
    // ナビゲーション
    "F1 … ヘルプ / キー一覧",
    "Enter … 選択項目を開く",
    // AW20: the F1 mouse row is a prose key, but the Shortcuts tab is the only
    // in-app help reachable while a dialog owns the keyboard, so mirror it.
    "ダブルクリック … ディレクトリ移動 / ファイルを既定アプリで開く",
    "↑ / ↓ … 選択項目を上下に移動",
    "Ctrl+L … 場所を入力",
    "Ctrl+B … サイドバーを表示 / 非表示",
    "Alt+← / Alt+→ … 戻る / 進む",
    "Alt+↑ / Backspace … 親フォルダ",
    "Home / End … 先頭 / 末尾へ",
    "PageUp / PageDown … ページ単位で移動",
    "Ctrl+P … クイックジャンプ",
    "Ctrl+Shift+L … サイドバーのホームへ移動",
    // 選択
    "Ctrl+A … 全選択",
    "Ctrl+Space … フォーカス行の選択を切替（非連続選択）",
    "Shift+↑↓/Home/End … 範囲選択",
    // ファイル操作
    "Ctrl+C / Ctrl+X / Ctrl+V … コピー / 切り取り / 貼り付け",
    "Ctrl+Shift+C … フォーカス行のパスをコピー",
    "F2 … 名前変更",
    "Delete … ゴミ箱へ移動（完全削除なし）",
    "R / Ctrl+Enter … 選択項目を元の場所へ復元（ゴミ箱ビュー）",
    "Ctrl+Shift+N … 新規フォルダ",
    "Ctrl+Z / Ctrl+Shift+Z … 元に戻す / やり直す（名前変更・ゴミ箱のみ）",
    "Ctrl+Shift+U … 操作の履歴を表示",
    // NW08: 右クリックと同じコンテキストメニューをキーボードで開く導線。
    // F1 行のキー列は「右クリック」のままで、説明にだけ載っているため、
    // ダイアログ内で探せるようここにキー列として掲載する（説明は F1 と同一）。
    "Shift+F10 / Menu … コンテキストメニュー（右クリック / Shift+F10 / Menu。開く / パスコピー / ゴミ箱 / ブックマーク他）",
    // 表示
    "Ctrl+1 / Ctrl+2 … 詳細リスト / アイコングリッド",
    "Ctrl+H … 隠しファイルの表示切替",
    // AG02: F1 / README と同じ正規文言へ集約する（「再読み込み」は旧表記）。
    concat!(
        "Ctrl+R / F5 … ",
        crate::strings::reload_word!(),
        " / 検索の再実行"
    ),
    "Ctrl+F … ファイルを検索",
    "Ctrl+Shift+F … 検索結果を名前で絞り込み",
    "Ctrl+I … プロパティ",
    "Space / F3 … テキストプレビュー",
    "Alt+Shift+T … テーマをダーク / ライト / システムで切替",
    // タブ・ブックマーク
    "Ctrl+T / Ctrl+W … タブを開く / 閉じる",
    "Ctrl+Shift+T … 閉じたタブを復元",
    "Ctrl+Tab / Ctrl+Shift+Tab … 次のタブ / 前のタブ",
    "Ctrl+Shift+PageUp / Ctrl+Shift+PageDown … タブを左 / 右へ移動",
    "Ctrl+D … 現在のディレクトリをブックマーク",
    // その他 / 設定ダイアログ（F1 はダイアログ内で無効なのでここに掲載）
    "F4 … ターミナルを開く",
    "Alt+T … ターミナル起動コマンドの設定",
    "Alt+K … キーボードショートカットを設定",
    // AR07: the Shortcuts tab must render the same canonical Esc wording as
    // the F1 help row and the footer legend (未保存変更は破棄).
    concat!("Esc … ", crate::strings::settings_escape_hint!()),
    "Ctrl+Q … 終了",
    "Ctrl+, … 設定を開く",
    "Alt+1〜5 … 設定ダイアログのタブへ直接移動",
    concat!(
        "Alt+S … ファイルタブの並び順を名前 → 種類 → サイズ → 更新日時の順に切替",
        crate::strings::settings_input_guard_note!()
    ),
    // AK02: 1:1 mirror of the new F1 "b" row (T06 bidirectional test).
    concat!(
        "b … 設定ダイアログのファイルタブで画像サムネイルを切替（修飾キーなし）",
        crate::strings::settings_input_guard_note!()
    ),
];
/// AI07: ターミナルタブの入力欄の説明。F4 が起動するコマンドを設定する欄
/// であることを明示するため、正規文言は `strings.rs` 1-279 の
/// `terminal_command_description!()` に置き、ここでは定数として参照する。
const TERMINAL_COMMAND_SETTINGS_HINT: &str = crate::strings::terminal_command_description!();

/// AJ10: F1 の検索履歴 / 保存検索 prose 行と同じ正規文言を共有する。
const SEARCH_HISTORY_CHIPS_HELP: &str = crate::strings::search_history_chips_description!();

const TERMINAL_COMMAND_KEYWORDS: &[&str] = &[
    "ターミナル",
    "terminal",
    // AW21: "Shell" is the same concept in the F1 / README wording; grepping
    // the keyword arrays for it previously returned zero hits.
    "shell",
    // V07: persisted `settings.json` key name; the "起動コマンドが未設定です"
    // recovery hint (strings.rs) points users at it by name.
    "terminal_command",
    "コマンド",
    "起動",
    // 正規文言: strings::TERMINAL_COMMAND_DESCRIPTION
    "作業ディレクトリ",
    "無効化",
    "フォルダ",
    "選択",
    "空欄",
];
const PERSONALIZE_PALETTE_KEYWORDS: &[&str] = &[
    "個人化",
    "パレット",
    "色",
    "カラー",
    "theme",
    // "カラーパレット" / "アクセント / 成功 / エラー"
    "カラーパレット",
    "アクセント",
    "成功",
    "エラー",
];
const PERSONALIZE_INFO_KEYWORDS: &[&str] = &[
    "個人化",
    "情報",
    "about",
    "設定",
    "バージョン",
    // "このアプリについて" and the read-only info lines.
    "このアプリ",
    "アプリ",
    "GPUI",
    "ファイルマネージャー",
    // S10: license/source rows rendered below (F1 is blocked in the dialog).
    "ライセンス",
    "AGPL",
    "ソース",
    "settings.json",
    "保存",
    "配色",
    // AW02: a read-only session renders `settings_read_only_save_note!()`
    // ("現在は読み取り専用のため保存されません") instead of the settings.json
    // save line. Copying that visible wording into the search box must still
    // land on this tab; 「専用」 is the shorter substring users may type.
    "読み取り専用",
    "専用",
];

/// Every searchable keyword group of a tab, in visible row order.
fn tab_keyword_groups(tab: SettingsTab) -> &'static [&'static [&'static str]] {
    match tab {
        SettingsTab::Appearance => &[APPEARANCE_THEME_KEYWORDS, APPEARANCE_VIEW_KEYWORDS],
        SettingsTab::Files => &[
            FILES_HIDDEN_KEYWORDS,
            FILES_THUMBNAILS_KEYWORDS,
            FILES_SORT_KEYWORDS,
            FILES_COLUMN_KEYWORDS,
        ],
        SettingsTab::Shortcuts => &[SHORTCUTS_KEYMAP_KEYWORDS, SHORTCUTS_DEFAULTS_KEYWORDS],
        SettingsTab::Terminal => &[TERMINAL_COMMAND_KEYWORDS],
        SettingsTab::Personalize => &[PERSONALIZE_PALETTE_KEYWORDS, PERSONALIZE_INFO_KEYWORDS],
    }
}

/// Tabs that contain at least one row matching `query`, in display order.
///
/// Pure and independent of any GPUI state, so the overlay can offer a hint when
/// the active tab has no matches. Like [`matches_query`], an empty (or
/// whitespace-only) query matches every tab because every row is visible.
pub fn tabs_matching_query(query: &str) -> Vec<SettingsTab> {
    SettingsTab::ALL
        .iter()
        .copied()
        .filter(|tab| {
            tab_keyword_groups(*tab)
                .iter()
                .any(|keywords| matches_query(query, keywords))
        })
        .collect()
}

/// Message shown when the active tab has no rows matching the search query.
///
/// Pure so the wording can be regression-tested without a GPUI window. When
/// another tab holds the matches, the hint names each tab together with its
/// own Alt+digit direct-jump key, giving the user an actionable keyboard route
/// to the reported page instead of a generic "Alt+数字" (K07/L05).
pub fn no_match_hint(matching_tabs: &[SettingsTab]) -> String {
    if matching_tabs.is_empty() {
        // M14: a dead end must still offer a way out. With zero hits there is
        // no tab to jump to, so point at the header × clear button (AR01) and
        // its keyboard equivalent (Ctrl+A → Delete, AS15). Esc is deliberately
        // NOT offered here: it closes the dialog and discards unsaved edits,
        // which is unsafe as a zero-hit recovery.
        "該当する設定がありません。検索欄右端の × で検索をクリアしてください（キーボードでは Ctrl+A → Delete でもクリアできます）".to_string()
    } else {
        let labels: Vec<String> = matching_tabs
            .iter()
            .map(|tab| format!("{}（Alt+{}）", tab.label(), tab.index() + 1))
            .collect();
        format!(
            "該当する設定がありません。{}タブに一致があります",
            labels.join("、")
        )
    }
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
        "light" => "system",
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

// ---------------------------------------------------------------------------
// Small building blocks
// ---------------------------------------------------------------------------

fn section_title(palette: &SettingsUiPalette, title: &str) -> impl IntoElement {
    div()
        .w_full()
        .pb_1()
        .text_sm()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(palette.accent))
        .child(title.to_string())
}

fn divider(palette: &SettingsUiPalette) -> impl IntoElement {
    div().w_full().h(px(1.0)).bg(rgb(palette.overlay)).my_2()
}

/// A label + description on the left and the control on the right, matching
/// the layout of KDE/GNOME preferences dialogs.
fn setting_row(
    palette: &SettingsUiPalette,
    label: &str,
    description: &str,
    control: impl IntoElement,
) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .py_2()
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(palette.text))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(palette.subtext))
                        .child(description.to_string()),
                ),
        )
        .child(control)
}

/// One static line of read-only information (used by Personalize / Shortcuts).
fn info_line(palette: &SettingsUiPalette, text: &str) -> impl IntoElement {
    div()
        .w_full()
        .py_1()
        .text_xs()
        .text_color(rgb(palette.subtext))
        .child(text.to_string())
}

/// Read-only version line shown on the Personalize info page (Q08).
///
/// Pure so the wording can be regression-tested without a GPUI window. The
/// `バージョン` keyword in `PERSONALIZE_INFO_KEYWORDS` advertises this row, so
/// the rendered text must actually contain it — otherwise a search for that
/// word highlights a section with nothing matching on screen.
fn personalize_version_info_line() -> String {
    format!(
        "バージョン: gpui-file-explorer v{}",
        env!("CARGO_PKG_VERSION")
    )
}

/// Read-only license line shown on the Personalize info page (S10).
///
/// F1 help is swallowed while the settings dialog owns the keyboard, so the
/// license row that otherwise exists only in `strings::HELP_SECTIONS` is
/// repeated here. Pure like [`personalize_version_info_line`] so a sync test
/// can prove the two copies cannot drift.
fn personalize_license_info_line() -> String {
    "ライセンス: AGPL-3.0-or-later".to_string()
}

/// Read-only source line shown on the Personalize info page (S10).
///
/// Uses the same URL as the F1 help entry in `strings::HELP_SECTIONS`; the sync
/// test compares them verbatim (like Q08 for the version row).
fn personalize_source_info_line() -> String {
    "ソース: https://github.com/Seduce0068/gpui-file-explorer".to_string()
}

/// Read-only application line shown on the Personalize info page (X14).
///
/// `情報` / `about` in [`PERSONALIZE_INFO_KEYWORDS`] previously pointed at a
/// page with no visible match (M09). The keywords now appear verbatim here.
fn personalize_app_info_line() -> &'static str {
    "gpui-file-explorer — GPUI 製のファイルマネージャー（情報 / about）"
}

/// Every read-only line rendered on the Personalize info page, in order.
///
/// Pure so both the renderer and the keyword-visibility test use the exact same
/// strings (X14). Duplicating the literals in the test would let the page drift
/// silently and reintroduce the M09 failure.
///
/// AJ09: a read-only session must not promise that settings will be written to
/// `settings.json`; the canonical note from `strings.rs` replaces that line.
fn personalize_info_lines(read_only: bool) -> Vec<String> {
    let (save_line, palette_line) = if read_only {
        (
            crate::strings::settings_read_only_save_note!().to_string(),
            crate::strings::settings_read_only_palette_note!().to_string(),
        )
    } else {
        (
            "設定は ~/.config/gpui-file-explorer/settings.json に保存されます。".to_string(),
            "配色はテーマ設定に連動し、変更は保存時に反映されます。".to_string(),
        )
    };
    vec![
        personalize_app_info_line().to_string(),
        personalize_version_info_line(),
        personalize_license_info_line(),
        personalize_source_info_line(),
        save_line,
        palette_line,
    ]
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// Render the centered settings card **content** only. The host wraps it in
/// the dimming backdrop and centers it in the window.
///
/// `theme_options`, `view_options` and `sort_options` are `(value, label)`
/// pairs; the host owns the concrete lists so it can localize them and map
/// values back to its own enums.
///
/// `viewport_width` comes from the host's `Window`; the card width is clamped
/// through `crate::effective_dialog_width` so narrow viewports never overflow.
pub fn render_settings_content<V: SettingsUiHost>(
    palette: &SettingsUiPalette,
    state: &SettingsUiState,
    theme_options: &[(&str, &str)],
    view_options: &[(&str, &str)],
    sort_options: &[(&str, &str)],
    viewport_width: f32,
    cx: &mut Context<V>,
) -> impl IntoElement {
    let card_width = crate::effective_dialog_width(760.0, viewport_width);
    let query_value = state.search_input.read(cx).value();
    let query = query_value.trim();

    let tab_click = cx.listener(|this: &mut V, index: &usize, _window, cx| {
        this.on_settings_action(SettingsUiAction::Tab(SettingsTab::from_index(*index)), cx);
    });
    let save_click = cx.listener(|this: &mut V, _: &ClickEvent, _window, cx| {
        this.on_settings_action(SettingsUiAction::Save, cx);
    });
    let cancel_click = cx.listener(|this: &mut V, _: &ClickEvent, _window, cx| {
        this.on_settings_action(SettingsUiAction::Cancel, cx);
    });

    // Clone the option values into owned strings: `cx.listener` callbacks must
    // be 'static and cannot borrow the option slices.
    let theme_values: Vec<String> = theme_options
        .iter()
        .map(|(value, _)| (*value).to_string())
        .collect();
    let view_values: Vec<String> = view_options
        .iter()
        .map(|(value, _)| (*value).to_string())
        .collect();
    let sort_values: Vec<String> = sort_options
        .iter()
        .map(|(value, _)| (*value).to_string())
        .collect();

    let theme_radios = RadioGroup::new("settings-theme-group")
        .selected_index(Some(selected_index(theme_options, &state.theme_choice)))
        .w(px(260.0))
        .children(theme_options.iter().map(|(_, label)| (*label).to_string()))
        .on_click(
            cx.listener(move |this: &mut V, index: &usize, _window, cx| {
                if let Some(value) = theme_values.get(*index) {
                    this.on_settings_action(SettingsUiAction::SetTheme(value.clone()), cx);
                }
            }),
        );
    let view_radios = RadioGroup::new("settings-view-group")
        .selected_index(Some(selected_index(view_options, &state.view_choice)))
        .w(px(260.0))
        .children(view_options.iter().map(|(_, label)| (*label).to_string()))
        .on_click(
            cx.listener(move |this: &mut V, index: &usize, _window, cx| {
                if let Some(value) = view_values.get(*index) {
                    this.on_settings_action(SettingsUiAction::SetView(value.clone()), cx);
                }
            }),
        );
    let sort_radios = RadioGroup::new("settings-sort-group")
        .selected_index(Some(selected_index(sort_options, &state.sort_choice)))
        .w(px(260.0))
        .children(sort_options.iter().map(|(_, label)| (*label).to_string()))
        .on_click(
            cx.listener(move |this: &mut V, index: &usize, _window, cx| {
                if let Some(value) = sort_values.get(*index) {
                    this.on_settings_action(SettingsUiAction::SetSort(value.clone()), cx);
                }
            }),
        );
    let hidden_switch = Switch::new("settings-show-hidden")
        .checked(state.show_hidden)
        .on_click(cx.listener(|this: &mut V, checked: &bool, _window, cx| {
            this.on_settings_action(SettingsUiAction::ToggleHidden(*checked), cx);
        }));
    let thumbnails_switch = Switch::new("settings-show-thumbnails")
        .checked(state.show_thumbnails)
        .on_click(cx.listener(|this: &mut V, checked: &bool, _window, cx| {
            this.on_settings_action(SettingsUiAction::ToggleThumbnails(*checked), cx);
        }));

    let show_appearance_theme = matches_query(query, APPEARANCE_THEME_KEYWORDS);
    let show_appearance_view = matches_query(query, APPEARANCE_VIEW_KEYWORDS);
    let show_files_hidden = matches_query(query, FILES_HIDDEN_KEYWORDS);
    let show_files_thumbnails = matches_query(query, FILES_THUMBNAILS_KEYWORDS);
    let show_files_sort = matches_query(query, FILES_SORT_KEYWORDS);
    let show_files_columns = matches_query(query, FILES_COLUMN_KEYWORDS);
    let show_shortcuts_keymap = matches_query(query, SHORTCUTS_KEYMAP_KEYWORDS);
    let show_shortcuts_defaults = matches_query(query, SHORTCUTS_DEFAULTS_KEYWORDS);
    let show_terminal_command = matches_query(query, TERMINAL_COMMAND_KEYWORDS);
    let show_personalize_palette = matches_query(query, PERSONALIZE_PALETTE_KEYWORDS);
    let show_personalize_info = matches_query(query, PERSONALIZE_INFO_KEYWORDS);

    // With a non-empty query, a tab with no matching rows would otherwise
    // render as a blank column. Work out which tabs do match so we can point
    // the user at them instead.
    let matching_tabs = tabs_matching_query(query);
    let current_tab_has_matches = matching_tabs.contains(&state.tab);

    let body = match state.tab {
        SettingsTab::Appearance => {
            let mut column = div().w_full().flex().flex_col().gap_2();
            if show_appearance_theme {
                column = column
                    .child(section_title(palette, "テーマ"))
                    .child(setting_row(
                        palette,
                        "配色",
                        APPEARANCE_THEME_DESCRIPTION,
                        theme_radios,
                    ));
            }
            if show_appearance_view {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "表示レイアウト"))
                    .child(setting_row(
                        palette,
                        "既定のビュー",
                        APPEARANCE_VIEW_DESCRIPTION,
                        view_radios,
                    ));
            }
            column
        }
        SettingsTab::Files => {
            let mut column = div().w_full().flex().flex_col().gap_2();
            if show_files_hidden {
                column = column
                    .child(section_title(palette, "ファイルの表示"))
                    .child(setting_row(
                        palette,
                        "隠しファイルを表示",
                        FILES_HIDDEN_DESCRIPTION,
                        hidden_switch,
                    ));
            }
            if show_files_thumbnails {
                // Both rows share the ファイルの表示 section; repeat its title
                // only when the hidden-files row was filtered out.
                if !show_files_hidden {
                    column = column.child(section_title(palette, "ファイルの表示"));
                }
                column = column.child(setting_row(
                    palette,
                    "一覧に画像サムネイルを表示",
                    FILES_THUMBNAILS_DESCRIPTION,
                    thumbnails_switch,
                ));
            }
            if show_files_sort {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "並び替え"))
                    .child(setting_row(
                        palette,
                        "既定の並び順",
                        FILES_SORT_DESCRIPTION,
                        sort_radios,
                    ));
            }
            if show_files_columns {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "一覧の列"))
                    .child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(rgb(palette.subtext))
                            .child(FILES_COLUMN_DESCRIPTION),
                    );
                // Visible columns first in the stored order, then hidden ones in
                // canonical order so every column can be re-enabled.
                let ordered = ordered_column_keys(&state.column_prefs);
                let visible_len = state.column_prefs.visible.len();
                for key in ordered {
                    let position = state.column_prefs.visible.iter().position(|k| *k == key);
                    let key_index = COLUMN_KEYS.iter().position(|candidate| *candidate == key);
                    let handles = key_index.and_then(|idx| state.column_focus.get(idx));
                    let ids = column_ids(&key);
                    let switch_key = key.clone();
                    let switch =
                        Switch::new(ids.0)
                            .checked(position.is_some())
                            .on_click(cx.listener(
                                move |this: &mut V, checked: &bool, _window, cx| {
                                    this.on_settings_action(
                                        SettingsUiAction::SetColumnVisible {
                                            key: switch_key.clone(),
                                            visible: *checked,
                                        },
                                        cx,
                                    );
                                },
                            ));
                    let accent = palette.accent;
                    let mut switch_wrap = div()
                        .rounded_sm()
                        .p(px(1.0))
                        .border_1()
                        .border_color(gpui_kit::rgba(0x0000_0000))
                        .focus(move |style| style.border_color(rgb(accent)))
                        .child(switch);
                    if let Some(handles) = handles {
                        switch_wrap = switch_wrap.track_focus(&handles[0]);
                    }
                    let up_key = key.clone();
                    let mut up = Button::new(ids.1)
                        .label("↑")
                        .disabled(position.is_none_or(|index| index == 0))
                        .on_click(
                            cx.listener(move |this: &mut V, _: &ClickEvent, _window, cx| {
                                this.on_settings_action(
                                    SettingsUiAction::MoveColumn {
                                        key: up_key.clone(),
                                        delta: -1,
                                    },
                                    cx,
                                );
                            }),
                        );
                    if let Some(handles) = handles {
                        up = up.track_focus(&handles[1]);
                    }
                    let down_key = key.clone();
                    let mut down = Button::new(ids.2)
                        .label("↓")
                        .disabled(position.is_none_or(|index| index + 1 == visible_len))
                        .on_click(
                            cx.listener(move |this: &mut V, _: &ClickEvent, _window, cx| {
                                this.on_settings_action(
                                    SettingsUiAction::MoveColumn {
                                        key: down_key.clone(),
                                        delta: 1,
                                    },
                                    cx,
                                );
                            }),
                        );
                    if let Some(handles) = handles {
                        down = down.track_focus(&handles[2]);
                    }
                    let label = column_label(&key);
                    let width = column_width_label(&state.column_prefs, &key);
                    column = column.child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_1()
                            .child(switch_wrap)
                            .child(
                                div()
                                    .w(px(72.0))
                                    .text_xs()
                                    .text_color(rgb(palette.text))
                                    .child(label),
                            )
                            .child(up)
                            .child(down)
                            .child(div().flex_1())
                            .child(div().text_xs().text_color(rgb(palette.muted)).child(width)),
                    );
                }
            }
            column
        }
        SettingsTab::Shortcuts => {
            let mut column = div().w_full().flex().flex_col().gap_2();
            if show_shortcuts_keymap {
                column = column
                    .child(section_title(palette, "キーボードショートカット"))
                    .child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(rgb(palette.subtext))
                            .child(SETTINGS_KEYMAP_INPUT_HINT),
                    )
                    .child(Input::new(&state.keymap_input).w_full());
            }
            if show_shortcuts_defaults {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "主な既定のショートカット"));
                for line in SHORTCUTS_DEFAULT_LINES {
                    column = column.child(info_line(palette, line));
                }
            }
            column
        }
        SettingsTab::Terminal => {
            let mut column = div().w_full().flex().flex_col().gap_2();
            if show_terminal_command {
                column = column
                    .child(section_title(palette, "ターミナル"))
                    .child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(rgb(palette.subtext))
                            .child(TERMINAL_COMMAND_SETTINGS_HINT),
                    )
                    .child(Input::new(&state.terminal_input).w_full());
            }
            // K13: the "changes apply on Save" hint lives only in the shared
            // footer below. Rendering it here as well showed it twice on this
            // tab whenever the form was clean.
            column
        }
        SettingsTab::Personalize => {
            let mut column = div().w_full().flex().flex_col().gap_2();
            if show_personalize_palette {
                column = column
                    .child(section_title(palette, "カラーパレット"))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_3()
                            .py_2()
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded_md()
                                    .bg(rgb(palette.accent)),
                            )
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded_md()
                                    .bg(rgb(palette.green)),
                            )
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded_md()
                                    .bg(rgb(palette.red)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(palette.subtext))
                                    .child("アクセント / 成功 / エラー"),
                            ),
                    )
                    // AB13: the swatches are display-only; point at the row
                    // that actually changes the accent colors.
                    .child(info_line(palette, PERSONALIZE_PALETTE_CHANGE_HINT));
            }
            if show_personalize_info {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "このアプリについて"));
                for line in personalize_info_lines(state.read_only) {
                    column = column.child(info_line(palette, &line));
                }
            }
            column
        }
    };

    // Replace the blank column with a hint that names the tabs holding matches.
    let body = if !query.is_empty() && !current_tab_has_matches {
        div()
            .w_full()
            .py_6()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(rgb(palette.subtext))
            .child(no_match_hint(&matching_tabs))
    } else {
        body
    };

    let header = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xl()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(palette.text))
                        .child("設定"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(palette.subtext))
                        .child("ファイルマネージャーの環境設定"),
                ),
        )
        .child(
            div()
                .w(px(240.0))
                // AR01: gpui-kit 0.9.1 の組み込み × クリアボタン。入力がある
                // ときだけ右端に出て、InputState::clean で検索欄だけを空にする。
                // 検索は設定ではないので `state.dirty` は一切書き換えない。
                .child(Input::new(&state.search_input).w_full().cleanable(true)),
        );

    let tab_bar = TabBar::new("settings-tab-bar")
        .segmented()
        .selected_index(state.tab.index())
        .children(SettingsTab::ALL.iter().map(|tab| tab.label()))
        .on_click(tab_click)
        .w_full();

    let actions = div()
        .w_full()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .text_xs()
                .text_color(rgb(if state.dirty && !state.read_only {
                    palette.red
                } else {
                    palette.muted
                }))
                .child(footer_status_text(state.dirty, state.read_only)),
        )
        .child(
            Button::new("settings-cancel")
                .label(cancel_label(state.dirty, state.read_only))
                .track_focus(&state.cancel_focus)
                .on_click(cancel_click),
        )
        .child(
            Button::new("settings-save")
                .label(save_label(state.read_only))
                .primary()
                .disabled(state.read_only)
                .track_focus(&state.save_focus)
                .on_click(save_click),
        );

    // Validation / save errors live in one shared footer above the buttons so
    // they remain visible on every tab (E01). Rendering them here instead of in
    // a single tab also avoids a duplicate display on Terminal.
    let mut footer = div().w_full().flex().flex_col().gap_2();
    if let Some(error) = &state.error {
        footer = footer.child(
            div()
                .w_full()
                .text_xs()
                .text_color(rgb(palette.red))
                .child(error.clone()),
        );
    }
    // P10: F1 is intentionally swallowed while the dialog owns the keyboard,
    // so the footer always carries its own compact key legend (no search
    // filter or unsaved-state dependency). AG08: the note above the legend
    // explains why F1 is absent instead of leaving a silent omission.
    let footer = footer
        .child(
            div()
                .w_full()
                .text_xs()
                .text_color(rgb(palette.muted))
                .child(settings_footer_f1_note()),
        )
        .child(
            div()
                .w_full()
                .text_xs()
                .text_color(rgb(palette.muted))
                .child(settings_footer_legend(state.read_only)),
        )
        .child(actions);

    div()
        .w(px(card_width))
        .max_h(relative(0.82))
        .bg(rgb(palette.surface))
        .rounded_lg()
        .border_1()
        .border_color(rgb(palette.overlay))
        .shadow_lg()
        .p_5()
        .flex()
        .flex_col()
        .gap_4()
        .child(header)
        .child(tab_bar)
        .child(divider(palette))
        // AV03: only the body scrolls. With the id/overflow on the outer card,
        // the header, tab bar and footer scrolled out of view on a long
        // Shortcuts list. `min_h_0` lets this flex child shrink to the card's
        // max height so the overflow stays inside the scroll container; the
        // fixed siblings keep their content size.
        .child(
            div()
                .id("settings-card-scroll")
                .min_h_0()
                .overflow_y_scroll()
                // AW12: long chords in the Shortcuts list are wider than the
                // card; keep the vertical scroll and allow horizontal panning
                // so no line is clipped at the right edge.
                .overflow_x_scroll()
                .child(body),
        )
        .child(divider(palette))
        .child(footer)
}

// ---------------------------------------------------------------------------
// Tests (pure — no GPUI window required)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod column_prefs_ui_tests;
#[cfg(test)]
mod tests;
