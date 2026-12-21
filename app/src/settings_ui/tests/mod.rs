// SPDX-License-Identifier: AGPL-3.0-or-later
//! Settings UI rendering, navigation, and help-key contract tests.

// Explicit imports only: the module-level `use gpui_kit::*` would shadow the
// built-in `#[test]` attribute if pulled in through `use super::*`.
use super::{
    cancel_label, footer_status_text, matches_query, next_settings_focus, no_match_hint,
    personalize_info_lines, personalize_license_info_line, personalize_source_info_line,
    personalize_version_info_line, save_label, selected_index, settings_default_app_icons_next,
    settings_focus_order, settings_footer_f1_note, settings_footer_legend, settings_hidden_next,
    settings_row_is_visible, settings_row_shortcut, settings_theme_next, settings_thumbnails_next,
    settings_view_next, tabs_matching_query, SettingsFocusTarget, SettingsRowValues, SettingsTab,
    SettingsUiAction, SettingsUiPalette, APPEARANCE_ICONS_DESCRIPTION, APPEARANCE_ICONS_KEYWORDS,
    APPEARANCE_THEME_DESCRIPTION, APPEARANCE_THEME_KEYWORDS, APPEARANCE_VIEW_DESCRIPTION,
    APPEARANCE_VIEW_KEYWORDS, FILES_COLUMN_DESCRIPTION, FILES_COLUMN_KEYWORDS,
    FILES_HIDDEN_DESCRIPTION, FILES_HIDDEN_KEYWORDS, FILES_SORT_DESCRIPTION, FILES_SORT_KEYWORDS,
    FILES_THUMBNAILS_DESCRIPTION, FILES_THUMBNAILS_KEYWORDS, PERSONALIZE_INFO_KEYWORDS,
    PERSONALIZE_PALETTE_CHANGE_HINT, PERSONALIZE_PALETTE_KEYWORDS, SEARCH_HISTORY_CHIPS_HELP,
    SETTINGS_KEYMAP_INPUT_HINT, SETTINGS_SEARCH_PLACEHOLDER, SHORTCUTS_DEFAULTS_KEYWORDS,
    SHORTCUTS_DEFAULT_LINES, SHORTCUTS_KEYMAP_KEYWORDS, TERMINAL_COMMAND_KEYWORDS,
    TERMINAL_COMMAND_SETTINGS_HINT,
};
use crate::strings::SETTINGS_INPUT_GUARD_NOTE;

/// sRGB 相対輝度（WCAG 2.x の定義）。0xRRGGBB を想定する。
fn relative_luminance(color: u32) -> f64 {
    let channel = |shift: u32| {
        let value = ((color >> shift) & 0xff) as f64 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// 2 色の WCAG コントラスト比（1.0〜21.0）。
fn contrast_ratio(foreground: u32, background: u32) -> f64 {
    let fg = relative_luminance(foreground);
    let bg = relative_luminance(background);
    let (lighter, darker) = if fg > bg { (fg, bg) } else { (bg, fg) };
    (lighter + 0.05) / (darker + 0.05)
}

/// F1 help rows with no keyboard chord to render on the Shortcuts tab:
/// mouse gestures, prose notes, dialog-only guidance (F1 is swallowed by
/// the settings dialog, so those are surfaced in the dialog footer) and
/// the license/source metadata row (T06).
const HELP_KEY_EXCEPTIONS: &[&str] = &[
    // AN03: files-column prose row has no keyboard chord to mirror.
    "一覧の列",
    "Ctrl+クリック / Shift+クリック",
    "ゴミ箱ビュー",
    "ドラッグ&ドロップ",
    "ミドルクリック",
    // AG05: mouse-operation rows added to F1 help to mirror README. They
    // have no keyboard chord, so neither the Shortcuts row mirror nor the
    // README chord lookup should try to match them.
    "ダブルクリック",
    "右クリック",
    "ヘッダクリック",
    "サイドバー / パンくずクリック",
    "設定ダイアログ",
    "設定ダイアログのタブ",
    "設定ダイアログのタブ（直接）",
    "設定ダイアログの並び順",
    "設定ダイアログの行ショートカット",
    "設定ダイアログの操作",
    "ディレクトリ表示",
    // AJ10: prose row documenting search-history / saved-search chips;
    // it has no keyboard chord to mirror on the Shortcuts tab.
    "検索履歴 / 保存検索",
    "エラーが出たら",
    "AGPL-3.0-or-later",
];

/// Rows shown on the Shortcuts tab whose chord appears in an F1 help
/// *description* (the dialog guidance) rather than as a help key (T06).
/// `Shift+F10 / Menu` is the NW08 context-menu row: F1 keeps the mouse
/// gesture key ("右クリック", exempt from the chord mirror) and documents
/// the two keyboard keys in that row's description only.
const SETTINGS_ONLY_KEYS: &[&str] = &[
    "Alt+1〜5",
    "Alt+S",
    "Shift+F10 / Menu",
    // AW20: F1 lists ダブルクリック as a mouse gesture (exempt from the
    // chord mirror), but the Shortcuts tab renders it for discovery.
    "ダブルクリック",
];

/// Search-only synonyms that are not literal chord rows. `default` is the
/// English alias of "既定"; `Alt+数字` is the generic wording of the
/// `Alt+1〜5` row. Everything else here is visible in the section title
/// or in a row description (T07).
const SEARCH_ALIAS_KEYWORDS: &[&str] = &[
    "既定",
    "default",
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
    // AW21: the exact defaults section title is not a rendered chord row.
    "主な既定のショートカット",
];

/// The `Alt+1〜5` display row expands to these five searchable chords;
/// the digits are not literal substrings of that row (T07/M09).
const ALT_DIGIT_KEYWORDS: &[&str] = &["Alt+1", "Alt+2", "Alt+3", "Alt+4", "Alt+5"];

/// The part of a rendered row before the ` … ` separator: its F1 help key.
fn rendered_shortcut_key(line: &str) -> &str {
    line.split_once(" … ").map_or(line, |(key, _)| key).trim()
}

/// Every atomic chord from the F1 help keyboard rows (T07).
fn help_chords() -> Vec<&'static str> {
    crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().map(|(key, _)| *key))
        .filter(|key| !HELP_KEY_EXCEPTIONS.contains(key))
        .flat_map(|key| key.split(" / "))
        .map(str::trim)
        .filter(|chord| !chord.is_empty())
        .collect()
}

/// Explicit notation differences between F1 help keys and the README key
/// column (X15). README spells arrows as Up/Down/Left/Right; a chord not
/// listed here must match the README table verbatim.
const README_KEY_ALIASES: &[(&str, &str)] = &[
    ("↑", "Up"),
    ("↓", "Down"),
    ("Alt+←", "Alt+Left"),
    ("Alt+→", "Alt+Right"),
    ("Alt+↑", "Alt+Up"),
    // AT08: F1 キー列に Home/End を含めたため、README の完全形へ写像する。
    ("Shift+↑↓/Home/End", "Shift+Up/Down/Home/End"),
];

/// Key column of the README "キーバインド" table, one normalized cell per
/// line (backticks removed) so a deleted row can be detected (X15).
fn readme_key_column() -> String {
    let mut in_section = false;
    let mut cells = Vec::new();
    for line in include_str!("../../../README.md").lines() {
        if line.starts_with("## キーバインド") {
            in_section = true;
            continue;
        }
        if !in_section {
            continue;
        }
        if line.starts_with('#') {
            break;
        }
        if line.starts_with('|') {
            if let Some(cell) = line.split('|').nth(1) {
                let cell = cell.trim().replace('`', "");
                if cell != "キー" && !cell.starts_with('-') {
                    cells.push(cell);
                }
            }
        }
    }
    assert!(
        !cells.is_empty(),
        "README キーバインド table must have parseable key cells"
    );
    cells.join("\n")
}

/// Whole-chord match inside a README key cell: `R` must not pass just
/// because `Ctrl+R` is listed (X15).
fn cell_has_chord(cell: &str, chord: &str) -> bool {
    let mut offset = 0;
    while let Some(pos) = cell[offset..].find(chord) {
        let start = offset + pos;
        let end = start + chord.len();
        let is_boundary =
            |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '+' && c != '-');
        if is_boundary(cell[..start].chars().next_back()) && is_boundary(cell[end..].chars().next())
        {
            return true;
        }
        offset = end;
    }
    false
}

mod part1;
mod part2;
mod part3;
