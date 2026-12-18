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

#[test]
fn tab_labels_are_stable_and_localized() {
    assert_eq!(SettingsTab::Appearance.label(), "外観");
    assert_eq!(SettingsTab::Files.label(), "ファイル");
    assert_eq!(SettingsTab::Shortcuts.label(), "ショートカット");
    assert_eq!(SettingsTab::Terminal.label(), "ターミナル");
    assert_eq!(SettingsTab::Personalize.label(), "個人化");
}

#[test]
fn tab_index_round_trips_through_from_index() {
    for (index, tab) in SettingsTab::ALL.iter().enumerate() {
        assert_eq!(tab.index(), index);
        assert_eq!(SettingsTab::from_index(index), *tab);
    }
    assert_eq!(SettingsTab::from_index(usize::MAX), SettingsTab::Appearance);
}

#[test]
fn default_tab_is_appearance() {
    assert_eq!(SettingsTab::default(), SettingsTab::Appearance);
}

#[test]
fn palettes_are_distinct_between_dark_and_light() {
    let dark = SettingsUiPalette::dark();
    let light = SettingsUiPalette::light();
    assert_ne!(dark, light);
    assert_ne!(dark.surface, light.surface);
    assert_ne!(dark.text, light.text);
    assert_ne!(dark.accent, light.accent);
    assert_ne!(dark.red, light.red);
}

#[test]
fn palettes_use_the_expected_catppuccin_values() {
    let dark = SettingsUiPalette::dark();
    assert_eq!(dark.surface, 0x313244);
    assert_eq!(dark.overlay, 0x3b3d50);
    assert_eq!(dark.text, 0xcdd6f4);
    assert_eq!(dark.subtext, 0xbac2de);
    assert_eq!(dark.muted, 0xb0b8d4);
    assert_eq!(dark.accent, 0x94bbfb);
    assert_eq!(dark.green, 0xa6e3a1);
    assert_eq!(dark.red, 0xf69cb5);

    let light = SettingsUiPalette::light();
    assert_eq!(light.surface, 0xd8dce6);
    assert_eq!(light.overlay, 0xc7cbd6);
    assert_eq!(light.text, 0x2c2f42);
    assert_eq!(light.subtext, 0x3c3f55);
    assert_eq!(light.muted, 0x454860);
    assert_eq!(light.accent, 0x1244ad);
    assert_eq!(light.green, 0x1b5712);
    assert_eq!(light.red, 0x9b0b2a);
}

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

#[test]
fn muted_text_meets_wcag_aa_contrast_on_surface() {
    // AR04: muted は列幅キャプションやフッターの注記など小さな文字に使う。
    // 通常文本の WCAG AA 閾値 4.5:1 を両テーマで満たすことを検算する。
    for palette in [SettingsUiPalette::dark(), SettingsUiPalette::light()] {
        let ratio = contrast_ratio(palette.muted, palette.surface);
        assert!(
            ratio >= 4.5,
            "muted #{:06x} on surface #{:06x} is {:.2}:1 (< 4.5:1)",
            palette.muted,
            palette.surface,
            ratio
        );
    }
}

#[test]
fn settings_palettes_meet_wcag_aa_contrast_on_all_surfaces() {
    const WCAG_AA_NORMAL_TEXT: f64 = 4.5;
    for (theme_name, palette) in [
        ("dark", SettingsUiPalette::dark()),
        ("light", SettingsUiPalette::light()),
    ] {
        let backgrounds = [("surface", palette.surface), ("overlay", palette.overlay)];
        let foregrounds = [
            ("text", palette.text),
            ("subtext", palette.subtext),
            ("muted", palette.muted),
            ("accent", palette.accent),
            ("green", palette.green),
            ("red", palette.red),
        ];
        for (bg_name, bg) in backgrounds {
            for (fg_name, fg) in foregrounds {
                let ratio = contrast_ratio(fg, bg);
                assert!(
                    ratio >= WCAG_AA_NORMAL_TEXT,
                    "{theme_name} SettingsUiPalette {fg_name} (#{fg:06x}) on {bg_name} (#{bg:06x}) has contrast {ratio:.2}:1 (< {WCAG_AA_NORMAL_TEXT}:1)"
                );
            }
        }
    }
}

#[test]
fn cancel_label_makes_unsaved_changes_explicit() {
    // Clean form keeps the canonical, neutral label (E13).
    assert_eq!(cancel_label(false, false), crate::strings::LABEL_CANCEL);
    assert_eq!(cancel_label(false, false), "キャンセル");
    // Dirty form names the consequence so closing is not mistaken for a
    // reversible cancel (E12).
    assert_eq!(cancel_label(true, false), "保存せず閉じる");
    // AJ07: nothing can be saved in a read-only session, so the warning
    // about discarding edits would be misleading.
    assert_eq!(cancel_label(true, true), crate::strings::LABEL_CANCEL);
    assert_eq!(cancel_label(false, true), crate::strings::LABEL_CANCEL);
}

#[test]
fn save_label_disables_the_affordance_in_read_only_sessions() {
    // AJ07: the writable path keeps the original button label.
    assert_eq!(save_label(false), "保存");
    // Read-only sessions must not offer a button that silently no-ops.
    let ro = save_label(true);
    assert_eq!(ro, "保存不可");
    assert_ne!(ro, save_label(false));
    assert!(ro.contains("保存"));
}

#[test]
fn selected_index_falls_back_to_the_first_option() {
    let options = [("details", "一覧"), ("icons", "アイコン")];
    assert_eq!(selected_index(&options, "icons"), 1);
    assert_eq!(selected_index(&options, "details"), 0);
    assert_eq!(selected_index(&options, "unknown"), 0);
}

#[test]
fn search_filter_is_case_insensitive_and_empty_matches_all() {
    assert!(matches_query("", &["テーマ"]));
    assert!(matches_query("  ", &["テーマ"]));
    assert!(matches_query("THEME", &["テーマ", "theme"]));
    assert!(matches_query("隠し", &["隠しファイル", "hidden"]));
    assert!(!matches_query("zzz", &["テーマ", "theme"]));
}

#[test]
fn tab_actions_carry_the_selected_tab() {
    let action = SettingsUiAction::Tab(SettingsTab::Terminal);
    assert_eq!(action, SettingsUiAction::Tab(SettingsTab::Terminal));
    assert_ne!(action, SettingsUiAction::Cancel);
}

#[test]
fn tabs_matching_query_finds_a_keyword_only_in_another_tab() {
    // "ターミナル" is exclusive to the Terminal tab, so a user searching it
    // while on Appearance must be told where the match lives.
    assert_eq!(
        tabs_matching_query("ターミナル"),
        vec![SettingsTab::Terminal]
    );
    // Case-insensitive English keywords behave the same way.
    assert_eq!(tabs_matching_query("TERMINAL"), vec![SettingsTab::Terminal]);
    // One keyword can span several tabs: "theme" is on both Appearance and
    // Personalize, and the result keeps display order.
    assert_eq!(
        tabs_matching_query("theme"),
        vec![SettingsTab::Appearance, SettingsTab::Personalize]
    );
}

#[test]
fn persisted_key_and_value_names_are_searchable() {
    // V07: the placeholder promises "キー名で検索", and the recovery hints
    // in strings.rs name the exact `settings.json` key. Searching that key
    // must land on the tab that actually renders it — not a zero-hit dead
    // end that forces the user to guess a Japanese label.
    // AF04: README quotes the persisted serde *values* verbatim too, so the
    // same promise covers `dark` / `details` / `modified` etc.
    let cases: &[(&str, SettingsTab)] = &[
        ("terminal_command", SettingsTab::Terminal),
        ("theme_choice", SettingsTab::Appearance),
        ("show_hidden", SettingsTab::Files),
        ("show_thumbnails", SettingsTab::Files),
        ("dark", SettingsTab::Appearance),
        ("light", SettingsTab::Appearance),
        ("system", SettingsTab::Appearance),
        ("details", SettingsTab::Appearance),
        ("icons", SettingsTab::Appearance),
        ("name", SettingsTab::Files),
        ("kind", SettingsTab::Files),
        ("size", SettingsTab::Files),
        ("modified", SettingsTab::Files),
    ];
    for (key, expected) in cases {
        assert_eq!(
            tabs_matching_query(key),
            vec![*expected],
            "persisted key or value {key} must surface {expected:?}"
        );
        // `matches_query` lowercases both sides, so uppercase input works.
        assert_eq!(
            tabs_matching_query(&key.to_uppercase()),
            vec![*expected],
            "uppercase key or value {key} must surface {expected:?}"
        );
    }
    // Guard the arrays themselves as well, so a future keyword rewrite
    // cannot drop the key/value names while the tests above still pass via
    // some unrelated substring match.
    for value in ["theme_choice", "dark", "light", "system"] {
        assert!(
            APPEARANCE_THEME_KEYWORDS.contains(&value),
            "theme keywords must contain {value}"
        );
    }
    for value in ["view", "details", "icons"] {
        assert!(
            APPEARANCE_VIEW_KEYWORDS.contains(&value),
            "view keywords must contain {value}"
        );
    }
    for value in ["sort", "name", "kind", "size", "modified"] {
        assert!(
            FILES_SORT_KEYWORDS.contains(&value),
            "sort keywords must contain {value}"
        );
    }
    assert!(FILES_HIDDEN_KEYWORDS.contains(&"show_hidden"));
    assert!(FILES_THUMBNAILS_KEYWORDS.contains(&"show_thumbnails"));
    assert!(TERMINAL_COMMAND_KEYWORDS.contains(&"terminal_command"));
}

#[test]
fn section_heading_keywords_are_searchable() {
    // AW21: these three strings had zero hits in the keyword arrays, so
    // copying a visible section heading (or the "Shell" synonym) into the
    // settings search box dead-ended with a zero-hit hint.
    for (keyword, expected) in [
        ("キーボードショートカット", SettingsTab::Shortcuts),
        ("主な既定のショートカット", SettingsTab::Shortcuts),
        ("shell", SettingsTab::Terminal),
        ("SHELL", SettingsTab::Terminal),
    ] {
        assert!(
            tabs_matching_query(keyword).contains(&expected),
            "{keyword} must surface {expected:?}"
        );
    }
}

#[test]
fn thumbnail_toggle_keywords_point_at_the_files_tab() {
    // NW09: both the visible caption words and the persisted key must lead
    // to the Files row, otherwise the "キー名で検索" promise dead-ends.
    for keyword in [
        "サムネイル",
        "画像サムネイル",
        "一覧に画像サムネイルを表示",
        "thumbnail",
        "show_thumbnails",
        "グリッド",
        "8 MiB",
        "symlink",
    ] {
        assert!(
            matches_query(keyword, FILES_THUMBNAILS_KEYWORDS),
            "{keyword} must match the thumbnail toggle row"
        );
        assert_eq!(
            tabs_matching_query(keyword),
            vec![SettingsTab::Files],
            "query {keyword} must surface only the Files tab"
        );
    }
    for word in ["サムネイル", "実画像", "グリッド", "8 MiB", "symlink"] {
        assert!(
            FILES_THUMBNAILS_DESCRIPTION.contains(word),
            "description must render the searchable word {word}"
        );
    }
}

#[test]
fn thumbnail_toggle_action_carries_the_requested_value() {
    // The host mirrors this action into `SettingsUiState::show_thumbnails`
    // and marks the form dirty before Save reads it back.
    assert_eq!(
        SettingsUiAction::ToggleThumbnails(true),
        SettingsUiAction::ToggleThumbnails(true)
    );
    assert_ne!(
        SettingsUiAction::ToggleThumbnails(true),
        SettingsUiAction::ToggleThumbnails(false)
    );
    assert_ne!(
        SettingsUiAction::ToggleThumbnails(true),
        SettingsUiAction::ToggleHidden(true)
    );
}

#[test]
fn no_match_hint_points_at_the_matching_tab_and_alt_digits() {
    // K07/L05: a hit in another tab must be actionable from the keyboard,
    // so the hint names the tab *and its exact Alt+digit* — not a generic
    // "Alt+数字" that leaves the user guessing which key to press.
    assert_eq!(
        no_match_hint(&[SettingsTab::Terminal]),
        "該当する設定がありません。ターミナル（Alt+4）タブに一致があります"
    );
    assert_eq!(
        no_match_hint(&[SettingsTab::Appearance, SettingsTab::Personalize]),
        "該当する設定がありません。外観（Alt+1）、個人化（Alt+5）タブに一致があります"
    );
    // Every tab advertises the same digit the real key handler accepts, so
    // the hint can never drift from the F1 help / README table.
    for tab in SettingsTab::ALL {
        let hint = no_match_hint(&[tab]);
        assert!(
            hint.contains(&format!("{}（Alt+{}）", tab.label(), tab.index() + 1)),
            "hint for {tab:?}: {hint}"
        );
        assert!(!hint.contains("Alt+数字"), "generic hint: {hint}");
    }
    // With no hits at all there is no page to jump to, so M14 requires a
    // recovery route instead. AR01/AS15: point at the header × clear button
    // and its keyboard equivalent (Ctrl+A → Delete); Esc is deliberately
    // absent because it discards unsaved edits.
    let none = no_match_hint(&[]);
    assert_eq!(
        none,
        "該当する設定がありません。検索欄右端の × で検索をクリアしてください（キーボードでは Ctrl+A → Delete でもクリアできます）"
    );
    assert!(none.contains("× で検索をクリア"));
    assert!(none.contains("Ctrl+A → Delete"));
    assert!(!none.contains("Esc"));
    assert!(!none.contains("Alt+"));
}

#[test]
fn save_status_hint_is_the_footers_single_source() {
    // K13: the shared footer is the only renderer of the "apply on Save"
    // hint; the Terminal tab body must not repeat it.
    assert_eq!(
        footer_status_text(false, false),
        crate::strings::STATUS_SETTINGS_UNSAVED_HINT
    );
    assert_eq!(
        footer_status_text(true, false),
        crate::strings::STATUS_SETTINGS_DIRTY_HINT
    );
    assert_ne!(
        footer_status_text(true, false),
        footer_status_text(false, false)
    );
}

#[test]
fn read_only_footer_replaces_both_dirty_and_clean_hints() {
    // AJ07: the dialog must always say it is read-only, regardless of
    // whether the user touched a control, and must never point at Save.
    let ro = crate::strings::SETTINGS_READ_ONLY_FOOTER;
    assert_eq!(footer_status_text(false, true), ro);
    assert_eq!(footer_status_text(true, true), ro);
    assert_eq!(ro, crate::strings::settings_read_only_footer!());
    assert!(ro.contains("読み取り専用"));
    assert!(ro.contains("保存は行われません"));
    for writable in [
        footer_status_text(false, false),
        footer_status_text(true, false),
    ] {
        assert_ne!(ro, writable);
    }
}

#[test]
fn settings_enter_action_respects_cancel_focus_and_read_only() {
    assert_eq!(
        super::settings_enter_action(false, false, false),
        Some(SettingsUiAction::Save)
    );
    assert_eq!(
        super::settings_enter_action(true, false, false),
        Some(SettingsUiAction::Cancel)
    );
    assert_eq!(
        super::settings_enter_action(true, true, false),
        Some(SettingsUiAction::Cancel)
    );
    assert_eq!(super::settings_enter_action(false, true, false), None);
    // While IME composition is active, Enter must never trigger Save or Cancel.
    assert_eq!(super::settings_enter_action(false, false, true), None);
    assert_eq!(super::settings_enter_action(true, false, true), None);
    assert_eq!(super::settings_enter_action(true, true, true), None);
    assert_eq!(super::settings_enter_action(false, true, true), None);
}

#[test]
fn settings_footer_legend_lists_dialog_keys_without_f1() {
    // P10: F1 is blocked while the dialog owns the keyboard. The footer
    // legend must therefore name the keys that would otherwise be looked
    // up in the F1 overlay, and stay short enough for the card width.
    let legend = settings_footer_legend(false);
    for token in [
        "Enter 保存",
        crate::strings::settings_escape_hint!(),
        "Tab/Shift+Tab 移動",
        "Ctrl+Tab",
        "Ctrl+Shift+Tab",
        concat!(crate::strings::settings_tab_jump_keys!(), " 直接移動"),
    ] {
        assert!(legend.contains(token), "legend: {legend}");
    }
    // AR02: a read-only session disables Save, so the legend must stop
    // advertising Enter 保存 while keeping every other key unchanged.
    let read_only = settings_footer_legend(true);
    assert!(
        !read_only.contains("Enter 保存"),
        "read-only legend must not advertise Save: {read_only}"
    );
    for token in [
        crate::strings::settings_escape_hint!(),
        "Tab/Shift+Tab 移動",
        "Ctrl+Tab",
        "Ctrl+Shift+Tab",
        concat!(crate::strings::settings_tab_jump_keys!(), " 直接移動"),
    ] {
        assert!(read_only.contains(token), "read-only legend: {read_only}");
    }
    assert_eq!(
        legend.replace("Enter 保存 / ", ""),
        read_only,
        "only the Save entry may differ between writable and read-only"
    );
    // AG08: F1 help and README point at this legend, so the dialog must
    // explain the omission. The explanation is a separate note, not an F1
    // key entry in the legend itself.
    let note = settings_footer_f1_note();
    assert!(note.contains("F1"), "F1 note must name the key: {note}");
    assert!(
        note.contains("無効"),
        "F1 note must say it is disabled: {note}"
    );
    assert!(
        note.contains("キー凡例"),
        "F1 note must point to the legend: {note}"
    );
    assert!(
        !legend.contains("F1"),
        "F1 is blocked in the dialog, so the legend has no F1 entry: {legend}"
    );
    // Q05: naming both directions lengthens the line, but it must still fit
    // the 760px card (one compact line next to the save/cancel buttons).
    assert!(
        legend.chars().count() < 96,
        "legend must stay compact: {legend}"
    );
}

#[test]
fn direct_jump_keys_are_synced_across_legend_f1_and_readme() {
    // Y05: the footer legend, the F1 direct-jump help row and app/README
    // must spell the settings-tab jump keys with one canonical wording.
    let keys = crate::strings::SETTINGS_TAB_JUMP_KEYS;
    assert_eq!(keys, "Alt+1〜5");
    let legend = settings_footer_legend(false);
    assert!(
        legend.contains(&format!("{keys} 直接移動")),
        "footer legend must use the canonical keys: {legend}"
    );
    let read_only = settings_footer_legend(true);
    assert!(
        read_only.contains(&format!("{keys} 直接移動")),
        "read-only footer legend must keep the canonical keys: {read_only}"
    );
    let direct = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "設定ダイアログのタブ（直接）")
        .map(|(_, text)| text)
        .expect("F1 help must list the direct-jump keys");
    assert!(
        direct.starts_with(keys),
        "F1 direct-jump row must use the canonical keys: {direct}"
    );
    let app_readme = include_str!("../../README.md");
    assert!(
        app_readme.contains(keys),
        "app README must use the canonical direct-jump keys {keys}"
    );
    // The Shortcuts tab renders the same notation as a searchable row.
    assert!(
        SHORTCUTS_DEFAULT_LINES
            .iter()
            .any(|line| line.starts_with(keys)),
        "Shortcuts tab must render the canonical direct-jump keys"
    );
}

#[test]
fn shortcuts_escape_row_uses_the_canonical_settings_hint() {
    // AR07: the Shortcuts tab, the F1 help row and the footer legend must
    // all render the same Esc wording, including the discard warning.
    let expected = concat!("Esc … ", crate::strings::settings_escape_hint!());
    assert_eq!(expected, "Esc … Esc で閉じる（未保存変更は破棄）");
    assert!(
        SHORTCUTS_DEFAULT_LINES.contains(&expected),
        "Shortcuts tab must render the canonical Esc row: {expected}"
    );
    assert!(
        !SHORTCUTS_DEFAULT_LINES
            .iter()
            .any(|line| line.contains("キャンセル / ダイアログを閉じる")),
        "stale generic Esc wording in Shortcuts tab"
    );
    let f1 = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "Esc")
        .map(|(_, text)| text)
        .expect("F1 help must have an Esc row");
    assert_eq!(f1, crate::strings::settings_escape_hint!(), "{f1}");
    for read_only in [false, true] {
        assert!(
            settings_footer_legend(read_only).contains(crate::strings::settings_escape_hint!()),
            "footer legend must use the canonical Esc hint"
        );
    }
}

#[test]
fn f1_dialog_help_names_cross_tab_search_navigation() {
    // Y11: README documents that a no-match hint points at the matching
    // tab and its direct-jump key; the F1 dialog row must say the same.
    let dialog = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "設定ダイアログ")
        .map(|(_, text)| text)
        .expect("F1 help must include the settings dialog row");
    assert!(
        dialog.contains("他タブに一致すると Alt+数字で移動"),
        "F1 dialog help must explain cross-tab navigation: {dialog}"
    );
    assert!(
        dialog.contains(crate::strings::SETTINGS_TAB_JUMP_KEYS),
        "F1 dialog help must name the concrete jump keys: {dialog}"
    );
    // Z08/AR01: a zero-hit search is a dead end unless the help also names
    // the recovery route used by `no_match_hint` and app/README. That route
    // is now the header × clear button — Esc closes the dialog and would
    // discard unsaved edits, so it is no longer advertised as a recovery.
    const CLEAR_HINT: &str = "検索欄右端の × で検索をクリア";
    let zero_hit = no_match_hint(&[]);
    assert!(
        zero_hit.contains(CLEAR_HINT),
        "zero-hit hint must point at the × button: {zero_hit}"
    );
    assert!(
        !zero_hit.contains("Esc"),
        "unsafe route in hint: {zero_hit}"
    );
    assert!(
        dialog.contains(CLEAR_HINT),
        "F1 dialog help must explain zero-hit recovery: {dialog}"
    );
    let app_readme = include_str!("../../README.md");
    assert!(
        app_readme.contains(CLEAR_HINT),
        "app README must document the same zero-hit recovery"
    );

    // AC09: the Tab-cycle row must not promise an input field on every tab.
    // Only Shortcuts and Terminal render one; README:150-153 says so, and
    // the F1 row now carries the identical canonical note.
    let focus = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "設定ダイアログの操作")
        .map(|(_, text)| text)
        .expect("F1 help must include the settings focus row");
    assert!(focus.contains("Tab / Shift+Tab"), "{focus}");
    assert!(
        focus.ends_with(crate::strings::SETTINGS_INPUT_FIELDS_NOTE),
        "F1 focus row must limit input fields to the two tabs: {focus}"
    );
    assert!(
        app_readme.contains(crate::strings::SETTINGS_INPUT_FIELDS_NOTE),
        "README must state the same input-field tab limit"
    );
}

#[test]
fn f1_keymap_help_explains_unbind_and_dialog_keys() {
    // Y12: the F1 Alt+K row must match README's keymap-dialog contract —
    // unbind syntax plus Enter/Esc — not just the input format.
    let keymap = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "Alt+K")
        .map(|(_, text)| text)
        .expect("F1 help must include the Alt+K row");
    for token in [
        "unbind アクション名で解除",
        "Enter で保存",
        "Esc でキャンセル",
    ] {
        assert!(
            keymap.contains(token),
            "F1 Alt+K help must mention {token}: {keymap}"
        );
    }
}

#[test]
fn settings_search_placeholder_advertises_key_name_search() {
    // R07/AS14: chord names such as Alt+K are searchable, so the placeholder
    // must advertise both setting keys and shortcut keys rather than
    // promising only setting-label search.
    assert_eq!(
        SETTINGS_SEARCH_PLACEHOLDER,
        "設定・キー名・ショートカットキーで検索…"
    );
    assert!(SETTINGS_SEARCH_PLACEHOLDER.contains("キー名"));
    assert!(SETTINGS_SEARCH_PLACEHOLDER.contains("ショートカットキー"));
}

#[test]
fn trash_hidden_only_hint_must_not_offer_a_rejected_chord() {
    // V13/Y06: use the canonical `strings.rs` constant, not a test-local
    // copy, so this contract cannot silently drift from the rendered hint.
    let generic = crate::strings::EMPTY_HIDDEN_ONLY;
    assert!(
        generic.contains("Ctrl+H で表示"),
        "generic hint must still offer the chord outside Trash: {generic}"
    );
    let trash = crate::strings::EMPTY_HIDDEN_ONLY_TRASH;
    // The unusable chord is only suggested after leaving Trash.
    assert!(
        trash.contains("ゴミ箱を出て"),
        "Trash hint must name the exit route: {trash}"
    );
    assert!(
        !trash.contains("（Ctrl+H で表示）"),
        "Trash hint must not offer the chord unconditionally: {trash}"
    );
    assert!(
        trash.contains("Ctrl+H"),
        "Trash hint must keep the chord: {trash}"
    );
    // Keep the `{count}` substitution contract of `empty_hidden_only`.
    assert!(
        trash.contains("{count}"),
        "Trash hint must keep the count placeholder: {trash}"
    );
    assert_eq!(
        trash.replace("{count}", &3.to_string()),
        "隠しファイル 3 件が非表示です（ゴミ箱を出て Ctrl+H で表示）"
    );
    assert_eq!(
        crate::strings::empty_hidden_only_trash(3),
        "隠しファイル 3 件が非表示です（ゴミ箱を出て Ctrl+H で表示）"
    );
    assert_ne!(trash, generic);
}

#[test]
fn search_empty_hint_must_not_offer_a_rejected_chord() {
    // Z01: the same failure mode as V13 (Trash Ctrl+H), now for Search.
    // Read the real allowlists so a future change to either one breaks the
    // test instead of leaving a hint that points at a dead key.
    assert!(!crate::search_view_key_allowed("f", true, false, false));
    assert!(!crate::search_view_action_allowed(
        crate::KeyAction::OpenSearch
    ));
    // The keys the rewritten hint promises must actually reach handlers.
    assert!(crate::search_view_key_allowed("enter", false, false, false));

    let (_, hint) = crate::strings::EMPTY_SEARCH;
    assert!(
        !hint.contains("Ctrl+F") && !hint.contains("ctrl+f"),
        "Search hint must not promise the dead Ctrl+F chord: {hint}"
    );
    for token in ["検索語", "Enter", "Esc"] {
        assert!(
            hint.contains(token),
            "Search hint must name a reachable key: {hint}"
        );
    }
}

#[test]
fn settings_keymap_hint_explains_replace_and_unbind_route() {
    // H04: the shared field looks like an additive editor, so the hint must
    // say Save replaces everything. K04: it must also advertise the unbind
    // syntax this very field accepts, not point users to Alt+K only.
    // AC08: the format wording is the canonical `strings::KEYMAP_FORMAT_HINT`
    // so the save-error notice can quote the exact same guidance.
    assert!(SETTINGS_KEYMAP_INPUT_HINT.contains(crate::strings::KEYMAP_FORMAT_HINT));
    assert!(SETTINGS_KEYMAP_INPUT_HINT.contains("アクション名 コード"));
    assert!(SETTINGS_KEYMAP_INPUT_HINT.contains("操作=キー"));
    assert!(SETTINGS_KEYMAP_INPUT_HINT.contains("; で区切ります"));
    assert!(SETTINGS_KEYMAP_INPUT_HINT.contains("置き換わります（一部追加ではありません）"));
    assert!(SETTINGS_KEYMAP_INPUT_HINT.contains("この欄でも `unbind アクション名` で解除できます"));
    assert!(!SETTINGS_KEYMAP_INPUT_HINT.contains("Alt+K の unbind を使用してください"));
    // M04: the reserved-action notice from `strings::KEYMAP_INPUT_HINT`
    // must be present here too, including the fact that unbind cannot
    // release Ctrl+, — otherwise this editor promises something the save
    // handler will reject.
    assert!(SETTINGS_KEYMAP_INPUT_HINT.contains("open_settings は Ctrl+, 固定で変更できません"));
    assert!(SETTINGS_KEYMAP_INPUT_HINT.contains("unbind も不可"));
    assert!(SETTINGS_KEYMAP_INPUT_HINT
        .contains("open_settings は Ctrl+, 固定で変更できません（unbind も不可）"));
}

#[test]
fn keymap_hint_examples_are_searchable() {
    // AA05/M09: the example printed in SETTINGS_KEYMAP_INPUT_HINT must not
    // dead-end in the settings search. Every token has to surface the
    // Shortcuts tab so the wording users copy from the hint finds a row.
    const EXAMPLES: &[&str] = &[
        "open_preview",
        "ctrl+shift+p",
        "quit",
        "ctrl+q",
        // AG01: the reserved-action note names `open_settings` too. It is
        // not a copy-paste example, but the same dead-end applies.
        "open_settings",
        // AH03: that note also prints the lowercase word `escape`, which
        // the `Esc` chord alias does not cover as a substring.
        "escape",
        // AS02: the format hint prints 「アクション名」; searching the
        // visible bare word 「アクション」 must also reach Shortcuts.
        "アクション",
        // AW01: the format hint and the unbind sentence print these words.
        "形式",
        "コード",
        "解除",
    ];
    let hint_lower = SETTINGS_KEYMAP_INPUT_HINT.to_lowercase();
    for example in EXAMPLES {
        assert!(
            hint_lower.contains(example),
            "hint must still show the example {example}"
        );
        assert!(
            tabs_matching_query(example).contains(&SettingsTab::Shortcuts),
            "keymap hint example {example} must surface the Shortcuts tab"
        );
    }
    assert_eq!(
        tabs_matching_query("open_settings"),
        vec![SettingsTab::Shortcuts],
        "AG01: the reserved action name must resolve to exactly the Shortcuts tab"
    );
    assert_eq!(
        tabs_matching_query("escape"),
        vec![SettingsTab::Shortcuts],
        "AH03: the visible reserved word must resolve to exactly the Shortcuts tab"
    );
    assert_eq!(
        tabs_matching_query("アクション"),
        vec![SettingsTab::Shortcuts],
        "AS02: the visible アクション word must resolve to exactly the Shortcuts tab"
    );
    for word in ["形式", "コード", "解除"] {
        assert_eq!(
            tabs_matching_query(word),
            vec![SettingsTab::Shortcuts],
            "AW01: the visible keymap hint word {word} must resolve to exactly the Shortcuts tab"
        );
    }
}

#[test]
fn visible_header_and_checkbox_words_are_searchable_on_the_files_tab() {
    // AP04: 「一覧のヘッダクリックで切替」/「一覧ヘッダに出す列」/
    // 「チェックボックスで表示/非表示」は画面に出ている語。それで検索して
    // dead-end しないよう、両ファイルタブ行のキーワードに登録する。
    assert!(FILES_SORT_DESCRIPTION.contains("一覧のヘッダクリックで切替"));
    assert!(FILES_COLUMN_DESCRIPTION.contains("一覧ヘッダ"));
    assert!(FILES_COLUMN_DESCRIPTION.contains("チェックボックス"));
    for keywords in [FILES_SORT_KEYWORDS, FILES_COLUMN_KEYWORDS] {
        assert!(keywords.contains(&"ヘッダ"));
        assert!(keywords.contains(&"チェックボックス"));
    }
    assert_eq!(tabs_matching_query("ヘッダ"), vec![SettingsTab::Files]);
    assert_eq!(
        tabs_matching_query("チェックボックス"),
        vec![SettingsTab::Files]
    );
}

#[test]
fn keymap_hint_reset_and_reserved_words_are_searchable() {
    // AP05: 入力ヒントが表示する「一括リセット」と「予約キー」は、
    // 検索ボックスにそのまま入れてもショートカットタブへ届く必要がある。
    assert!(SHORTCUTS_KEYMAP_KEYWORDS.contains(&"リセット"));
    assert!(SHORTCUTS_KEYMAP_KEYWORDS.contains(&"一括リセット"));
    assert!(SHORTCUTS_KEYMAP_KEYWORDS.contains(&"予約キー"));
    assert!(SHORTCUTS_KEYMAP_KEYWORDS.contains(&"reset"));
    for token in ["一括リセット", "予約キー"] {
        assert!(
            SETTINGS_KEYMAP_INPUT_HINT.contains(token),
            "keymap hint must still show {token}: {SETTINGS_KEYMAP_INPUT_HINT}"
        );
        assert_eq!(
            tabs_matching_query(token),
            vec![SettingsTab::Shortcuts],
            "visible word {token} must surface exactly the Shortcuts tab"
        );
    }
    // AQ03: the English word printed in `KeyMap::reset` must not dead-end.
    assert!(
        SETTINGS_KEYMAP_INPUT_HINT.contains("reset"),
        "keymap hint must still show the KeyMap::reset word: {SETTINGS_KEYMAP_INPUT_HINT}"
    );
    assert_eq!(
        tabs_matching_query("reset"),
        vec![SettingsTab::Shortcuts],
        "visible word reset must surface exactly the Shortcuts tab"
    );
}

#[test]
fn canonical_note_words_rendered_in_a_row_are_searchable() {
    // M09/AH03/AH04: a canonical note from strings.rs that a settings row
    // renders must be searchable through that row's keyword array, otherwise
    // the very word shown on screen dead-ends in the search box (AG01 was
    // `open_settings`, AH03 `escape`, AH04 `ディレクトリ`).
    struct CanonicalNoteCase {
        note: &'static str,
        words: &'static [&'static str],
        rendered_in: &'static [&'static str],
        keyword_arrays: &'static [&'static [&'static str]],
    }
    let cases: &[CanonicalNoteCase] = &[
        CanonicalNoteCase {
            note: crate::strings::RESERVED_KEYS_NOTE,
            words: crate::strings::RESERVED_CHORD_KEYS,
            rendered_in: &[SETTINGS_KEYMAP_INPUT_HINT],
            keyword_arrays: &[SHORTCUTS_KEYMAP_KEYWORDS],
        },
        CanonicalNoteCase {
            note: crate::strings::DIRECTORY_VIEW_ONLY_NOTE,
            words: &["ディレクトリ"],
            rendered_in: &[FILES_HIDDEN_DESCRIPTION, FILES_SORT_DESCRIPTION],
            keyword_arrays: &[FILES_HIDDEN_KEYWORDS, FILES_SORT_KEYWORDS],
        },
        // AQ03: the reset guidance embedded in the keymap hint prints the
        // English `KeyMap::reset`; searching that word must reach the row.
        CanonicalNoteCase {
            note: crate::strings::KEYMAP_RESET_GUIDANCE,
            words: &["reset"],
            rendered_in: &[SETTINGS_KEYMAP_INPUT_HINT],
            keyword_arrays: &[SHORTCUTS_KEYMAP_KEYWORDS],
        },
        // AQ04 / BN07: the column-width note embedded in the Files row
        // advertises drag + auto-save; both visible words must reach it.
        CanonicalNoteCase {
            note: crate::strings::COLUMN_WIDTH_SETTINGS_NOTE,
            words: &["ドラッグ", "自動保存"],
            rendered_in: &[FILES_COLUMN_DESCRIPTION],
            keyword_arrays: &[FILES_COLUMN_KEYWORDS],
        },
        // AS01: the canonical Esc hint is rendered by the Shortcuts row
        // (and the footer legend). Its visible 「未保存」/「破棄」 words
        // must stay searchable through that row's keyword array.
        CanonicalNoteCase {
            note: crate::strings::SETTINGS_ESCAPE_HINT,
            words: &["未保存", "破棄"],
            rendered_in: &[concat!("Esc … ", crate::strings::settings_escape_hint!())],
            keyword_arrays: &[SHORTCUTS_DEFAULTS_KEYWORDS],
        },
    ];
    for case in cases {
        for row in case.rendered_in {
            assert!(
                row.contains(case.note),
                "row must embed the canonical note {}: {row}",
                case.note
            );
        }
        for word in case.words {
            assert!(
                case.note.contains(word),
                "word {word} must be in the canonical note {}",
                case.note
            );
            for keywords in case.keyword_arrays {
                assert!(
                    matches_query(word, keywords),
                    "canonical note word {word} must be searchable on its row"
                );
            }
        }
    }
}

#[test]
fn reserved_keys_note_and_keymap_cap_are_synced_across_hints_and_readme() {
    // Z07: one canonical reserved-key list drives the F1 Alt+K row, both
    // keymap hints and both READMEs; a drift in any one fails here.
    let keys = crate::strings::RESERVED_CHORD_KEYS;
    let note = crate::strings::RESERVED_KEYS_NOTE;
    assert_eq!(keys, &["escape", "f1", ","]);
    for key in keys {
        assert!(note.contains(key), "reserved note must list {key}: {note}");
    }
    let alt_k = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "Alt+K")
        .map(|(_, text)| text)
        .expect("F1 help must include the Alt+K row");
    for (name, text) in [
        ("F1 Alt+K", alt_k),
        ("Alt+K dialog", crate::strings::KEYMAP_INPUT_HINT),
        ("Shortcuts tab", SETTINGS_KEYMAP_INPUT_HINT),
    ] {
        assert!(text.contains(note), "{name} must use the canonical note");
    }
    // Both READMEs must carry the same three keys in one notation.
    let readme_label = format!("`{}`", keys.join("` / `"));
    for (name, text) in [
        ("README.md", include_str!("../../../README.md")),
        ("app/README.md", include_str!("../../README.md")),
    ] {
        assert!(
            text.contains(&readme_label),
            "{name} must list the canonical reserved keys {readme_label}"
        );
    }

    // Z12: the visible "最大 64 件まで" must track the real runtime cap.
    let cap = format!("最大 {} 件まで", crate::settings::MAX_KEYMAP_OVERRIDES);
    for (name, text) in [
        ("F1 Alt+K", alt_k),
        ("Alt+K dialog", crate::strings::KEYMAP_INPUT_HINT),
        ("Shortcuts tab", SETTINGS_KEYMAP_INPUT_HINT),
    ] {
        assert!(
            text.contains(&cap),
            "{name} must advertise the real keymap cap: {cap}"
        );
    }
}

#[test]
fn tabs_matching_query_finds_shortcut_key_names() {
    // H09: chord names are the way users refer to shortcuts, so every one
    // displayed on the Shortcuts tab must surface that tab on its own.
    for key in [
        "Alt+K",
        "Alt+T",
        // R12: the theme chord is part of the default-shortcut list too.
        "Alt+Shift+T",
        // L03: settings-dialog tab/direct-jump chords and the wording used
        // by the no-match hint must be searchable as well.
        "Alt+1",
        "Alt+2",
        "Alt+3",
        "Alt+4",
        "Alt+5",
        "Alt+数字",
        "Ctrl+,",
        "Ctrl+F",
        "Ctrl+Shift+F",
        "Ctrl+L",
        "F1",
        "F4",
        "Ctrl+Shift+L",
        "Ctrl+Space",
        "Ctrl+Shift+C",
        "Ctrl+Tab",
        "Ctrl+Shift+Tab",
    ] {
        assert_eq!(
            tabs_matching_query(key),
            vec![SettingsTab::Shortcuts],
            "query {key} must surface the Shortcuts tab"
        );
        // Lowercase input is normalized by `matches_query`.
        assert_eq!(
            tabs_matching_query(&key.to_lowercase()),
            vec![SettingsTab::Shortcuts],
            "lowercase query {key} must surface the Shortcuts tab"
        );
    }
    // Alt+S names the Files-tab sort row and is also one of the default
    // shortcuts, so both pages surface in display order (L03/L07).
    assert_eq!(
        tabs_matching_query("Alt+S"),
        vec![SettingsTab::Files, SettingsTab::Shortcuts]
    );
    assert_eq!(
        tabs_matching_query("alt+s"),
        vec![SettingsTab::Files, SettingsTab::Shortcuts]
    );
}

#[test]
fn tabs_matching_query_finds_visible_caption_and_description_words() {
    // M09: searching the wording actually rendered on a row must reveal
    // that row's tab. Each word below is copied from the row markup in
    // `render_settings_content`, not from an internal option value.
    let cases: &[(&str, SettingsTab)] = &[
        ("明るさ", SettingsTab::Appearance),
        ("詳細一覧", SettingsTab::Appearance),
        ("アイコン", SettingsTab::Appearance),
        ("既定のビュー", SettingsTab::Appearance),
        // AC06: whole rendered phrases, not just their component words.
        // Copying a visible heading/label into the search box must work.
        ("表示レイアウト", SettingsTab::Appearance),
        ("ファイルの表示", SettingsTab::Files),
        ("並び替え", SettingsTab::Files),
        ("既定の並び順", SettingsTab::Files),
        // AT04: サムネイル行の説明に出る「グリッド」はファイルタブの
        // キーワードとして登録され、他タブを巻き込まないこと。
        ("グリッド", SettingsTab::Files),
        ("ドット", SettingsTab::Files),
        // Y04: the sort radio labels come from `SortKey::label()` in the
        // host's `sort_options`; searching what is visible must not dead-end.
        ("名前", SettingsTab::Files),
        ("種類", SettingsTab::Files),
        ("サイズ", SettingsTab::Files),
        ("更新日時", SettingsTab::Files),
        ("昇順", SettingsTab::Files),
        ("降順", SettingsTab::Files),
        ("作業ディレクトリ", SettingsTab::Terminal),
        ("無効化", SettingsTab::Terminal),
        ("unbind", SettingsTab::Shortcuts),
        ("直接移動", SettingsTab::Shortcuts),
        ("カラーパレット", SettingsTab::Personalize),
    ];
    for (query, expected) in cases {
        assert_eq!(
            tabs_matching_query(query),
            vec![*expected],
            "visible wording {query} must surface {expected:?}"
        );
        assert_eq!(
            tabs_matching_query(&query.to_lowercase()),
            vec![*expected],
            "lowercase wording {query} must surface {expected:?}"
        );
    }
    // AQ04: the canonical width note on the Files row also prints
    // `settings.json`, so the query now reaches both that row and the
    // Personalize info row, in tab display order. The single-tab cases
    // above keep their exact-match guarantee.
    assert_eq!(
        tabs_matching_query("settings.json"),
        vec![SettingsTab::Files, SettingsTab::Personalize]
    );
    // AC06: guard the keyword arrays themselves, so a future rewrite cannot
    // drop the rendered headings while the substring tests still pass via
    // some shorter keyword such as "表示" or "並び".
    assert!(APPEARANCE_VIEW_KEYWORDS.contains(&"表示レイアウト"));
    assert!(FILES_HIDDEN_KEYWORDS.contains(&"ファイルの表示"));
    assert!(FILES_SORT_KEYWORDS.contains(&"並び替え"));
    assert!(FILES_SORT_KEYWORDS.contains(&"既定の並び順"));
    // The display form shown in the default list is searchable verbatim,
    // alongside each individual Alt+digit chord (L03/M09).
    assert_eq!(
        tabs_matching_query("Alt+1〜5"),
        vec![SettingsTab::Shortcuts]
    );
    // AB14: the 昇順/降順 keywords above come from the README's header-click
    // behaviour, not from a toggle in this dialog. The sort row must say so
    // in its description, otherwise the search points at an invisible match.
    assert!(
        FILES_SORT_DESCRIPTION.contains("昇順/降順は一覧のヘッダクリックで切替"),
        "sort row must explain the header-click direction toggle: {FILES_SORT_DESCRIPTION}"
    );
    // AH04: both Files descriptions embed the canonical directory-view-only
    // note, so its visible word ディレクトリ must surface the Files tab.
    // Terminal also matches through 作業ディレクトリ, hence containment
    // rather than an exact single-tab result.
    for description in [FILES_HIDDEN_DESCRIPTION, FILES_SORT_DESCRIPTION] {
        assert!(
            description.contains("ディレクトリ"),
            "Files description must show the directory-only note: {description}"
        );
    }
    let directory_matches = tabs_matching_query("ディレクトリ");
    assert!(
        directory_matches.contains(&SettingsTab::Files),
        "AH04: visible ディレクトリ must surface the Files tab: {directory_matches:?}"
    );
}

#[test]
fn searching_color_words_offers_the_editable_appearance_row() {
    // AB13: 「色 / カラー」 matched only the display-only Personalize
    // palette, so the hint led users away from the editable theme radios.
    // Both queries must now surface the Appearance tab as well.
    for query in ["色", "カラー"] {
        assert!(
            APPEARANCE_THEME_KEYWORDS.contains(&query),
            "editable theme row must advertise {query}"
        );
        let matched = tabs_matching_query(query);
        assert!(
            matched.contains(&SettingsTab::Appearance),
            "query {query} must surface the editable Appearance row: {matched:?}"
        );
        assert_eq!(
            matched,
            vec![SettingsTab::Appearance, SettingsTab::Personalize],
            "query {query} must keep both tabs in display order"
        );
    }
    // The read-only palette also tells the user where the change is made.
    assert!(
        PERSONALIZE_PALETTE_CHANGE_HINT.contains("外観タブ")
            && PERSONALIZE_PALETTE_CHANGE_HINT.contains("テーマ設定で変更"),
        "palette must point at the editable theme row: {PERSONALIZE_PALETTE_CHANGE_HINT}"
    );
}

#[test]
fn personalize_version_line_matches_the_version_keyword() {
    // Q08: PERSONALIZE_INFO_KEYWORDS advertises "バージョン", so the info
    // page must actually render a version row carrying that word.
    assert!(PERSONALIZE_INFO_KEYWORDS.contains(&"バージョン"));
    let line = personalize_version_info_line();
    assert!(line.contains("バージョン"), "version line: {line}");
    assert!(
        line.contains(env!("CARGO_PKG_VERSION")),
        "version line must embed CARGO_PKG_VERSION: {line}"
    );
    assert!(matches_query("バージョン", PERSONALIZE_INFO_KEYWORDS));
}

#[test]
fn personalize_license_and_source_lines_match_f1_help() {
    // S10: F1 is swallowed while the dialog owns the keyboard, so the
    // license/source rows that otherwise live only in F1 help must be
    // repeated on the Personalize info page. Compare with HELP_SECTIONS
    // so the two copies cannot drift (same guard as Q08 for the version).
    let license = personalize_license_info_line();
    let source = personalize_source_info_line();
    let help_rows: Vec<(&str, &str)> = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .collect();
    // The F1 help stores the license as the row key and the source line as
    // its value ("ライセンス / ソース" section).
    let (help_license_key, help_source_line) = help_rows
        .iter()
        .find(|(key, value)| key.starts_with("AGPL") && value.starts_with("ソース: https://"))
        .expect("F1 help must include the license/source row");
    assert_eq!(
        license,
        format!("ライセンス: {help_license_key}"),
        "Personalize license must match F1 help: {help_license_key}"
    );
    assert_eq!(
        source, *help_source_line,
        "Personalize source must match F1 help: {help_source_line}"
    );
    // The visible words are advertised by the Personalize keywords so a
    // search lands on the page that actually renders them (M09/Q08).
    for word in ["ライセンス", "AGPL", "ソース"] {
        assert!(PERSONALIZE_INFO_KEYWORDS.contains(&word));
        assert!(matches_query(word, PERSONALIZE_INFO_KEYWORDS));
    }
    assert!(license.contains("ライセンス") && license.contains("AGPL"));
    assert!(source.contains("ソース") && source.contains("https://"));
}

#[test]
fn personalize_keywords_point_at_visible_text_on_the_page() {
    // X14/M09/AW02: a keyword that has no visible match can make the
    // no-match hint point at a tab whose rows show nothing relevant. Build
    // the visible text from the same pure helper the renderer uses so the
    // two cannot drift. Both the writable and the read-only variants are
    // included, so every keyword must appear in at least one rendered
    // line. `theme` is a search-only alias of the Japanese label 「テーマ」
    // and is the sole explicit exception.
    const SEARCH_ONLY_ALIASES: &[&str] = &["theme"];
    let visible = [
        SettingsTab::Personalize.label(),
        "カラーパレット",
        "アクセント / 成功 / エラー",
        PERSONALIZE_PALETTE_CHANGE_HINT,
        "このアプリについて",
    ]
    .join("\n");
    let visible = format!(
        "{visible}\n{}\n{}",
        personalize_info_lines(false).join("\n"),
        personalize_info_lines(true).join("\n")
    );
    let visible_lower = visible.to_lowercase();
    for keyword in PERSONALIZE_INFO_KEYWORDS
        .iter()
        .chain(PERSONALIZE_PALETTE_KEYWORDS.iter())
    {
        if SEARCH_ONLY_ALIASES.contains(keyword) {
            continue;
        }
        assert!(
            visible_lower.contains(&keyword.to_lowercase()),
            "keyword {keyword} must be visible on the Personalize tab: {visible}"
        );
        assert!(
            matches_query(keyword, PERSONALIZE_INFO_KEYWORDS)
                || matches_query(keyword, PERSONALIZE_PALETTE_KEYWORDS),
            "keyword {keyword} must be searchable"
        );
    }
    // The two keywords that motivated X14 are now rendered verbatim.
    let app_line = personalize_info_lines(false)[0].clone();
    assert!(app_line.contains("情報") && app_line.contains("about"));
    // AW02: the read-only note is rendered only in the read-only variant,
    // and copying its visible word must still land on this tab.
    assert!(personalize_info_lines(true)
        .iter()
        .any(|line| line.contains("読み取り専用")));
    for word in ["読み取り専用", "専用"] {
        assert_eq!(
            tabs_matching_query(word),
            vec![SettingsTab::Personalize],
            "AW02: the visible read-only word {word} must resolve to exactly the Personalize tab"
        );
    }
}

#[test]
fn personalize_save_hint_switch_with_read_only_state() {
    // AJ09: the writable page keeps the canonical settings.json path, while
    // a read-only page must never promise that settings will be saved.
    let writable = personalize_info_lines(false);
    let read_only = personalize_info_lines(true);
    assert_eq!(writable.len(), read_only.len());
    assert!(
        writable
            .iter()
            .any(|line| line.contains("settings.json") && line.contains("保存されます")),
        "writable page must name the save location: {writable:?}"
    );
    assert!(!writable.iter().any(|line| line.contains("読み取り専用")));
    let note = crate::strings::SETTINGS_READ_ONLY_SAVE_NOTE;
    assert_eq!(note, crate::strings::settings_read_only_save_note!());
    assert_eq!(note, "現在は読み取り専用のため保存されません");
    assert_eq!(read_only[4], note);
    assert!(!read_only.iter().any(|line| line.contains("settings.json")));
    assert!(!read_only
        .iter()
        .any(|line| line.contains("保存時に反映されます")));
    assert_eq!(
        read_only[5],
        crate::strings::SETTINGS_READ_ONLY_PALETTE_NOTE
    );
}

#[test]
fn tabs_matching_query_finds_visible_表示_on_the_files_tab() {
    // N07: "ファイルの表示" (section) and "隠しファイルを表示" (label) are
    // rendered on the Files page, so searching that word must surface it.
    // Appearance also matches through its own "表示レイアウト" section title.
    let matched = tabs_matching_query("表示");
    assert!(
        matched.contains(&SettingsTab::Files),
        "Files must surface for its visible 表示 wording: {matched:?}"
    );
    assert_eq!(matched, vec![SettingsTab::Appearance, SettingsTab::Files]);
}

#[test]
fn row_descriptions_advertise_their_bare_letter_shortcuts() {
    // N04: F1 is blocked inside the settings dialog, so each row still
    // names the key that changes it, just like the Alt+S row — even though
    // t/v/h are also listed in the F1 help (strings.rs).
    for (description, key) in [
        (APPEARANCE_THEME_DESCRIPTION, "t"),
        (APPEARANCE_VIEW_DESCRIPTION, "v"),
        (FILES_HIDDEN_DESCRIPTION, "h"),
    ] {
        assert!(
            description.contains(&format!("（{key} でキーボードから切替）")),
            "row description must advertise {key}: {description}"
        );
    }
    assert!(FILES_SORT_DESCRIPTION.contains("Alt+S でキーボードから切替"));
}

#[test]
fn typing_guard_note_is_synced_across_row_hints_help_and_readme() {
    // W07/X13: Alt+S / t / v / h are ignored while a settings text input
    // owns the keystroke. F1 is blocked inside the dialog, so every inline
    // row hint, both related F1 help rows, the Shortcuts-tab Alt+S row and
    // both READMEs must use the one canonical wording.
    let note = SETTINGS_INPUT_GUARD_NOTE;
    for description in [
        APPEARANCE_THEME_DESCRIPTION,
        APPEARANCE_VIEW_DESCRIPTION,
        FILES_HIDDEN_DESCRIPTION,
        FILES_SORT_DESCRIPTION,
    ] {
        assert!(
            description.contains(note),
            "row description must explain the typing guard: {description}"
        );
    }
    let alt_s_row = SHORTCUTS_DEFAULT_LINES
        .iter()
        .find(|line| line.contains("Alt+S …"))
        .expect("Shortcuts tab must render the Alt+S row");
    assert!(
        alt_s_row.contains(note),
        "Shortcuts Alt+S row must explain the typing guard: {alt_s_row}"
    );

    let help_rows: Vec<(&str, &str)> = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .collect();
    for (key, expected_prefix) in [
        ("設定ダイアログの並び順", "ファイルタブで Alt+S"),
        ("設定ダイアログの行ショートカット", "外観タブで t=配色"),
    ] {
        let text = help_rows
            .iter()
            .find(|(row_key, _)| *row_key == key)
            .map(|(_, text)| *text)
            .unwrap_or_else(|| panic!("F1 help must include {key} row"));
        assert!(
            text.starts_with(expected_prefix) && text.ends_with(note),
            "F1 {key} must end with the canonical typing-guard note: {text}"
        );
    }
    // The row-shortcut note must keep the separate "no modifier" hint.
    let row_shortcut_help = help_rows
        .iter()
        .find(|(key, _)| *key == "設定ダイアログの行ショートカット")
        .map(|(_, text)| *text)
        .expect("row-shortcut help row exists");
    assert!(row_shortcut_help.contains("（修飾キーなし）"));
    // AT07: 行ショートカットの要約は b（サムネイル）も漏らさず案内する。
    for token in [
        "t=配色",
        "v=既定のビュー",
        "h=隠しファイル",
        "b=画像サムネイル",
    ] {
        assert!(
            row_shortcut_help.contains(token),
            "F1 row-shortcut summary must mention {token}: {row_shortcut_help}"
        );
    }

    let app_readme = include_str!("../../README.md");
    let sort_line = app_readme
        .lines()
        .find(|line| line.contains("設定ダイアログの並び順"))
        .expect("README must document the settings sort key");
    assert!(
        sort_line.contains(note),
        "README Alt+S row must explain the typing guard: {sort_line}"
    );
    let body_paragraph = app_readme
        .split("\n\n")
        .find(|paragraph| paragraph.contains("同じ理由で、テーマは外観タブの"))
        .expect("README must explain the bare-letter row shortcuts")
        .replace('\n', "");
    assert!(
        body_paragraph.contains(note),
        "README row-shortcut body must use the canonical note: {body_paragraph}"
    );
    let root_readme = include_str!("../../../README.md");
    let root_paragraph = root_readme
        .split("\n\n")
        .find(|paragraph| paragraph.contains("外観タブは `t`（テーマ）"))
        .expect("root README must explain the bare-letter row shortcuts")
        .replace('\n', "");
    assert!(
        root_paragraph.contains(note),
        "root README must use the canonical note: {root_paragraph}"
    );
}

#[test]
fn sort_columns_and_cycle_are_synced_across_readme_keywords_and_shortcuts() {
    // AM05: the header-click help row missed the 種類 column even though the
    // app exposes four sortable columns (main.rs `sort_header`,
    // FILES_SORT_KEYWORDS, README:648 and the Alt+S help). Pin the canonical
    // four-column wording and the cycle order shared by README:122 and the
    // Shortcuts-tab Alt+S row. The F1 wording is owned by strings.rs.
    const SORT_COLUMNS: [&str; 4] = ["名前", "種類", "サイズ", "更新日時"];
    const CYCLE: &str = "名前 → 種類 → サイズ → 更新日時";

    let app_readme = include_str!("../../README.md");
    let header_click_row = app_readme
        .lines()
        .find(|line| line.starts_with("| ヘッダクリック |"))
        .expect("README key table must have a ヘッダクリック row")
        .trim();
    assert_eq!(
        header_click_row,
        "| ヘッダクリック | 名前 / 種類 / サイズ / 更新日時でソート（同一列で昇順⇔降順） |",
        "README must name all four header-click sort columns"
    );
    let header_labels = header_click_row
        .split("| ヘッダクリック | ")
        .nth(1)
        .and_then(|rest| rest.split("でソート").next())
        .expect("header-click row must embed the canonical sort labels");
    assert_eq!(
        header_labels,
        SORT_COLUMNS.join(" / ").as_str(),
        "README header-click columns must match the canonical column order"
    );
    for column in SORT_COLUMNS {
        assert!(
            FILES_SORT_KEYWORDS.contains(&column),
            "FILES_SORT_KEYWORDS must expose the sortable column {column}"
        );
    }

    let sort_setting_row = app_readme
        .lines()
        .find(|line| line.contains("設定ダイアログの並び順"))
        .expect("README must document the settings sort row");
    assert!(
        sort_setting_row.contains(CYCLE),
        "README Alt+S row must list the cycle: {sort_setting_row}"
    );
    let alt_s_row = SHORTCUTS_DEFAULT_LINES
        .iter()
        .find(|line| line.contains("Alt+S …"))
        .expect("Shortcuts tab must render the Alt+S row");
    assert!(
        alt_s_row.contains(CYCLE),
        "Shortcuts Alt+S row must list the same cycle: {alt_s_row}"
    );
    assert_eq!(
        header_labels.split(" / ").collect::<Vec<_>>(),
        CYCLE.split(" → ").collect::<Vec<_>>(),
        "header-click labels and Alt+S cycle must enumerate the same columns"
    );
}

#[test]
fn reload_legend_mentions_search_rerun_in_f1_settings_and_readme() {
    // AE08: F5 は検索の再実行にも使うため、F1 ヘルプ・設定ダイアログの
    // 凡例・README の3箇所で同じ復帰/再実行導線を案内する。
    let f1 = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "Ctrl+R / F5")
        .map(|(_, text)| text)
        .expect("F1 reload row exists");
    let legend = SHORTCUTS_DEFAULT_LINES
        .iter()
        .find(|line| line.contains("Ctrl+R / F5"))
        .expect("settings legend must show the reload row");
    let app_readme = include_str!("../../README.md");
    let readme_row = app_readme
        .lines()
        .find(|line| line.contains("`Ctrl+R` / `F5`"))
        .expect("README must show the reload row");
    // AG02: 「再読」を含むだけでは旧表記「再読み込み」も通ってしまうため、
    // 正規文言を完全一致で固定し、旧表記の混入も検知する。
    let expected = concat!(crate::strings::reload_word!(), " / 検索の再実行");
    assert_eq!(
        f1, expected,
        "F1 reload row must use the canonical wording: {f1}"
    );
    let legend_desc = legend
        .split_once(" … ")
        .map_or(*legend, |(_, desc)| desc.trim());
    assert_eq!(
        legend_desc, expected,
        "settings legend must use the canonical wording: {legend_desc}"
    );
    for (name, text) in [
        ("F1 help", f1),
        ("settings legend", legend_desc),
        ("README", readme_row),
    ] {
        assert!(
            text.contains(expected),
            "{name} must explain reload and search re-run: {text}"
        );
        assert!(
            !text.contains("再読み込み"),
            "{name} must not use the stale wording 再読み込み: {text}"
        );
    }
}

#[test]
fn f1_help_notes_directory_view_only_keys() {
    // W09: F1 help lists directory-only chords without repeating the
    // constraint on each row, so the その他 section carries one short
    // common note. It is a prose row (no chord), hence HELP_KEY_EXCEPTIONS.
    // AD06: 同じ正規文言を隠しファイル / 並び順の設定行にも添える。
    let note = crate::strings::DIRECTORY_VIEW_ONLY_NOTE;
    const KEY: &str = "ディレクトリ表示";
    let other = crate::strings::HELP_SECTIONS
        .iter()
        .find(|(title, _)| *title == "その他")
        .expect("その他 section exists");
    assert!(
        other
            .1
            .iter()
            .any(|(key, text)| *key == KEY && *text == note),
        "その他 must explain the directory-view constraint"
    );
    assert!(
        HELP_KEY_EXCEPTIONS.contains(&KEY),
        "the prose note must be exempt from the chord mirror"
    );
    for description in [FILES_HIDDEN_DESCRIPTION, FILES_SORT_DESCRIPTION] {
        assert!(
            description.ends_with(note),
            "Files row must use the canonical directory-only note: {description}"
        );
    }
}

#[test]
fn search_history_chips_help_row_is_canonical_and_chord_free() {
    // AJ10: README documents the search-history / saved-search chips, and
    // F1 must carry the same canonical description. The row has no chord,
    // so it must stay in the Shortcuts-tab exception list.
    const KEY: &str = "検索履歴 / 保存検索";
    let canonical = crate::strings::SEARCH_HISTORY_CHIPS_DESCRIPTION;
    assert_eq!(canonical, SEARCH_HISTORY_CHIPS_HELP);
    assert_eq!(
        canonical,
        crate::strings::search_history_chips_description!()
    );
    let row = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == KEY)
        .unwrap_or_else(|| panic!("F1 must have a {KEY} row"));
    assert_eq!(
        row.1, canonical,
        "F1 {KEY} row must use the canonical chips description"
    );
    assert!(
        HELP_KEY_EXCEPTIONS.contains(&KEY),
        "the chord-free chips row must be exempt from the chord mirror"
    );
    let readme = include_str!("../../README.md").replace('`', "");
    for token in [
        "最近の検索:",
        "保存検索:",
        "最大 10 件",
        // AW03: main.rs renders only `.take(8)` chips, so neither README
        // nor the shared F1/settings help may claim all 10 are displayed.
        "直近 8 件",
        "最大 50 件",
        "同名は上書き",
    ] {
        assert!(
            readme.contains(token) && canonical.contains(token),
            "README and F1 must share the chip token {token}"
        );
    }
}

#[test]
fn settings_row_shortcut_maps_bare_keys_per_tab() {
    // M08: RadioGroup/Switch rows have no Tab stop and the settings guard
    // swallows the global chords, so each row gets a bare letter scoped to
    // its own page. The helper reuses the ordinary actions already handled
    // by `main.rs`, so no new match arm is required there.
    let current = SettingsRowValues {
        theme: "dark",
        view: "details",
        hidden: false,
        thumbnails: false,
        default_app_icons: true,
    };
    assert_eq!(
        settings_row_shortcut(SettingsTab::Appearance, "t", current),
        Some(SettingsUiAction::SetTheme("light".to_string()))
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Appearance, "v", current),
        Some(SettingsUiAction::SetView("icons".to_string()))
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Files, "h", current),
        Some(SettingsUiAction::ToggleHidden(true))
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Files, "b", current),
        Some(SettingsUiAction::ToggleThumbnails(true))
    );
    // Upper-case and surrounding whitespace behave like the lower-case key.
    assert_eq!(
        settings_row_shortcut(SettingsTab::Appearance, " T ", current),
        Some(SettingsUiAction::SetTheme("light".to_string()))
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Files, " B ", current),
        Some(SettingsUiAction::ToggleThumbnails(true))
    );

    // The returned value follows the current state, not a fixed default.
    let other = SettingsRowValues {
        theme: "system",
        view: "icons",
        hidden: true,
        thumbnails: true,
        default_app_icons: false,
    };
    assert_eq!(
        settings_row_shortcut(SettingsTab::Appearance, "t", other),
        Some(SettingsUiAction::SetTheme("dark".to_string()))
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Appearance, "v", other),
        Some(SettingsUiAction::SetView("details".to_string()))
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Files, "h", other),
        Some(SettingsUiAction::ToggleHidden(false))
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Files, "b", other),
        Some(SettingsUiAction::ToggleThumbnails(false))
    );
}

#[test]
fn settings_row_shortcut_ignores_other_pages_and_modified_chords() {
    let current = SettingsRowValues {
        theme: "dark",
        view: "details",
        hidden: false,
        thumbnails: false,
        default_app_icons: true,
    };
    for (tab, key) in [
        (SettingsTab::Appearance, "h"),
        (SettingsTab::Appearance, "b"),
        (SettingsTab::Files, "t"),
        (SettingsTab::Files, "v"),
        (SettingsTab::Shortcuts, "t"),
        (SettingsTab::Terminal, "h"),
        (SettingsTab::Personalize, "h"),
        // Alt+1..5 and Alt+S belong to the existing tab/sort handlers.
        (SettingsTab::Appearance, "alt+t"),
        (SettingsTab::Files, "alt+h"),
        // AK02: b is a bare key only; Alt+b belongs to the global keymap.
        (SettingsTab::Files, "alt+b"),
        (SettingsTab::Appearance, "1"),
        (SettingsTab::Files, "s"),
        (SettingsTab::Appearance, ""),
        (SettingsTab::Appearance, "tt"),
        (SettingsTab::Files, "bb"),
    ] {
        assert_eq!(
            settings_row_shortcut(tab, key, current),
            None,
            "{tab:?} + {key:?} must not claim a shortcut"
        );
    }
}

#[test]
fn settings_row_is_visible_tracks_the_search_filter() {
    // An empty query renders every row; a filter that misses the row's
    // keyword group hides it, and the host must ignore the shortcut then.
    assert!(settings_row_is_visible(SettingsTab::Appearance, "t", ""));
    assert!(settings_row_is_visible(SettingsTab::Appearance, "v", "  "));
    assert!(settings_row_is_visible(SettingsTab::Files, "h", "隠し"));
    assert!(settings_row_is_visible(
        SettingsTab::Files,
        "b",
        "サムネイル"
    ));
    assert!(!settings_row_is_visible(
        SettingsTab::Appearance,
        "t",
        "隠し"
    ));
    assert!(!settings_row_is_visible(SettingsTab::Files, "h", "テーマ"));
    assert!(!settings_row_is_visible(
        SettingsTab::Files,
        "b",
        "隠しファイル"
    ));
    assert!(!settings_row_is_visible(SettingsTab::Appearance, "s", ""));
    assert!(!settings_row_is_visible(SettingsTab::Files, "T", ""));
}

#[test]
fn settings_next_helpers_follow_the_option_lists() {
    // AX10: the row shortcuts must advance exactly one element through the
    // same value lists the radio sets render; a reordered list is a bug.
    let theme_options = [
        "dark",
        "light",
        "warm_light",
        "nord",
        "high_contrast_light",
        "high_contrast_dark",
        "system",
    ];
    for (index, value) in theme_options.iter().enumerate() {
        assert_eq!(
            settings_theme_next(value),
            theme_options[(index + 1) % theme_options.len()]
        );
    }
    let view_options = ["details", "icons"];
    for (index, value) in view_options.iter().enumerate() {
        assert_eq!(
            settings_view_next(value),
            view_options[(index + 1) % view_options.len()]
        );
    }
}

#[test]
fn settings_next_value_helpers_cycle_and_wrap() {
    // These helpers keep the value resolution pure so the row shortcut can
    // return the existing SetTheme/SetView/ToggleHidden actions directly.
    assert_eq!(settings_theme_next("dark"), "light");
    assert_eq!(settings_theme_next("light"), "warm_light");
    assert_eq!(settings_theme_next("warm_light"), "nord");
    assert_eq!(settings_theme_next("nord"), "high_contrast_light");
    assert_eq!(
        settings_theme_next("high_contrast_light"),
        "high_contrast_dark"
    );
    assert_eq!(settings_theme_next("high_contrast_dark"), "system");
    assert_eq!(settings_theme_next("system"), "dark");
    assert_eq!(settings_theme_next(""), "dark");
    assert_eq!(settings_theme_next("unknown"), "dark");

    assert_eq!(settings_view_next("details"), "icons");
    assert_eq!(settings_view_next("icons"), "details");
    assert_eq!(settings_view_next(""), "details");
    assert_eq!(settings_view_next("unknown"), "details");

    assert!(settings_hidden_next(false));
    assert!(!settings_hidden_next(true));

    assert!(settings_thumbnails_next(false));
    assert!(!settings_thumbnails_next(true));
}

#[test]
fn thumbnail_row_shortcut_is_mirrored_in_row_help_and_readme() {
    // AK02: the new bare key must be reachable from every surface that
    // documents row shortcuts, just like the M08 t/v/h keys.
    assert!(
        FILES_THUMBNAILS_DESCRIPTION.contains("（b でキーボードから切替）"),
        "row description must advertise its key: {FILES_THUMBNAILS_DESCRIPTION}"
    );
    assert!(
        FILES_THUMBNAILS_DESCRIPTION.contains(crate::strings::SETTINGS_INPUT_GUARD_NOTE),
        "row description must use the canonical typing-guard note"
    );
    for word in ["キーボード", "切替", "b"] {
        assert!(
            FILES_THUMBNAILS_KEYWORDS.contains(&word),
            "thumbnail keywords must stay searchable: {word}"
        );
    }
    let f1 = crate::strings::HELP_SECTIONS
        .iter()
        .find(|(title, _)| *title == "その他")
        .expect("その他 section exists")
        .1
        .iter()
        .find(|(key, _)| *key == "b")
        .map(|(_, text)| *text)
        .expect("F1 must document the b row shortcut");
    assert!(f1.contains("画像サムネイル"));
    assert!(f1.ends_with(crate::strings::SETTINGS_INPUT_GUARD_NOTE));
    assert!(
        SHORTCUTS_DEFAULT_LINES
            .iter()
            .any(|line| line.starts_with("b … 設定ダイアログのファイルタブで画像サムネイル")),
        "Shortcuts tab must mirror the F1 b row"
    );
    for readme in [
        include_str!("../../README.md"),
        include_str!("../../../README.md"),
    ] {
        let row = readme
            .lines()
            .find(|line| line.starts_with("| `b` |"))
            .expect("README keybinding table must have a `b` row");
        assert!(
            row.contains("サムネイル"),
            "README `b` row must name thumbnails: {row}"
        );
    }
}

#[test]
fn default_shortcut_list_matches_f1_help_and_search_keywords() {
    // L07: the Shortcuts tab must advertise the same keys as F1 help and
    // README. Every literal chord shown here is searchable via the
    // defaults keyword group, and the Alt+1〜5 display form expands to the
    // five individually searchable chords.
    for key in [
        "F1",
        "Ctrl+L",
        "Ctrl+F",
        "Ctrl+Shift+F",
        "F4",
        "Alt+T",
        "Alt+Shift+T",
        "Ctrl+,",
        "Alt+S",
    ] {
        assert!(
            SHORTCUTS_DEFAULT_LINES
                .iter()
                .any(|line| line.contains(key)),
            "default shortcut list must show {key}"
        );
        assert!(
            SHORTCUTS_DEFAULTS_KEYWORDS.contains(&key),
            "default shortcut keywords must contain {key}"
        );
    }
    assert!(SHORTCUTS_DEFAULT_LINES
        .iter()
        .any(|line| line.contains("Alt+1〜5")));
    for digit in 1..=5 {
        let key = format!("Alt+{digit}");
        assert!(
            SHORTCUTS_DEFAULTS_KEYWORDS.contains(&key.as_str()),
            "default shortcut keywords must contain {key}"
        );
    }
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

#[test]
fn shortcut_rows_and_f1_help_keys_are_bidirectional() {
    // T06: fail on drift in either direction. HELP_SECTIONS is the source
    // of truth for F1 help and README; the Shortcuts tab must mirror every
    // keyboard row, and must not advertise a chord F1 help cannot explain.
    let help_keys: Vec<&str> = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().map(|(key, _)| *key))
        .filter(|key| !HELP_KEY_EXCEPTIONS.contains(key))
        .collect();
    let rendered: Vec<&str> = SHORTCUTS_DEFAULT_LINES
        .iter()
        .map(|line| rendered_shortcut_key(line))
        .collect();

    for key in &help_keys {
        assert!(
            rendered.contains(key),
            "F1 help key {key} must be rendered on the Shortcuts tab"
        );
    }

    let help_text = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().flat_map(|(key, text)| [*key, *text]))
        .collect::<Vec<_>>()
        .join("\n");
    for key in &rendered {
        assert!(
            help_text.contains(key),
            "rendered shortcut {key} is undocumented in F1 help"
        );
        assert!(
            help_keys.contains(key) || SETTINGS_ONLY_KEYS.contains(key),
            "rendered shortcut {key} needs a documented exception"
        );
    }

    let mut actual = rendered;
    actual.sort_unstable();
    let mut expected = help_keys;
    expected.extend_from_slice(SETTINGS_ONLY_KEYS);
    expected.sort_unstable();
    assert_eq!(
        actual, expected,
        "Shortcuts rows must be a 1:1 mirror of F1 help keyboard rows"
    );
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
    for line in include_str!("../../README.md").lines() {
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

#[test]
fn readme_f4_key_cell_uses_backticks() {
    // AG09: `readme_key_column()` removes backticks before comparing, so
    // a lone unquoted F4 key cell passes every chord check. Pin the raw
    // cell to the same backticked notation as its neighbours.
    let f4_row = include_str!("../../README.md")
        .lines()
        .find(|line| line.contains("選択中のフォルダでターミナルを開く"))
        .expect("README must document F4");
    assert!(
        f4_row.starts_with("| `F4` |"),
        "README F4 key cell must use backticks: {f4_row}"
    );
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

#[test]
fn every_f1_help_key_has_a_readme_keybinding_row() {
    // X15: the README key column and F1 HELP_SECTIONS drifted three times.
    // Reuse the explicit `HELP_KEY_EXCEPTIONS` (prose / mouse / dialog rows
    // have no chord row in the key table) and the explicit alias list
    // above. Every remaining F1 chord must appear in a README key cell.
    let keys = readme_key_column();
    for (section, rows) in crate::strings::HELP_SECTIONS {
        for (key, _) in *rows {
            if HELP_KEY_EXCEPTIONS.contains(key) {
                continue;
            }
            for chord in key.split(" / ") {
                let chord = chord.trim();
                let expected = README_KEY_ALIASES
                    .iter()
                    .find(|(help, _)| *help == chord)
                    .map(|(_, readme)| *readme)
                    .unwrap_or(chord);
                assert!(
                    keys.lines().any(|cell| cell_has_chord(cell, expected)),
                    "F1 chord {chord} ({section}) must have a README key row ({expected})"
                );
            }
        }
    }
}

#[test]
fn readme_mouse_operations_are_documented_in_f1_help() {
    // AG05/X15/AI01: `every_f1_help_key_has_a_readme_keybinding_row` checks
    // only F1 → README, so mouse operations that lived solely on one side
    // never surfaced on the other. Mirror both directions: the four rows
    // originally README-only and the three F1-only gestures.
    const MOUSE_KEYS: &[&str] = &[
        "ダブルクリック",
        "右クリック",
        "ヘッダクリック",
        "サイドバー / パンくずクリック",
        // AI01: F1 側に既存する 3 つのマウス操作行も README キー表に
        // 載せる。README 専用だった 4 行との双方向同期を保つ。
        "Ctrl+クリック / Shift+クリック",
        "ドラッグ&ドロップ",
        "ミドルクリック",
    ];
    let readme_keys = readme_key_column();
    let help_keys: Vec<&str> = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().map(|(key, _)| *key))
        .collect();
    for key in MOUSE_KEYS {
        assert!(
            readme_keys.lines().any(|cell| cell == *key),
            "README キーバインド表に {key} 行が必要です"
        );
        assert!(
            help_keys.contains(key),
            "F1 HELP_SECTIONS must mirror README mouse operation {key}"
        );
        assert!(
            HELP_KEY_EXCEPTIONS.contains(key),
            "mouse operation {key} must be exempt from the chord mirror"
        );
    }
}

#[test]
fn settings_keymap_hint_carries_the_canonical_bulk_reset_guidance() {
    // AI06/AI10: F1 は設定ダイアログ内で無効なので、一括リセットが
    // 存在しない旨と既定へ戻す手順は設定カードの入力ヒントに載せる。
    assert!(
        SETTINGS_KEYMAP_INPUT_HINT.contains(crate::strings::KEYMAP_RESET_GUIDANCE),
        "settings keymap hint must embed KEYMAP_RESET_GUIDANCE verbatim: {SETTINGS_KEYMAP_INPUT_HINT}"
    );
    for token in [
        "一括リセットのボタンはありません",
        "keymap を [] にする",
        "unbind",
    ] {
        assert!(
            crate::strings::KEYMAP_RESET_GUIDANCE.contains(token),
            "canonical reset guidance must name {token}"
        );
    }
    let alt_k = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "Alt+K")
        .map(|(_, text)| *text)
        .expect("F1 Alt+K row must exist");
    assert!(
        alt_k.contains(crate::strings::KEYMAP_RESET_GUIDANCE),
        "F1 Alt+K row must embed the same reset guidance: {alt_k}"
    );
}

#[test]
fn terminal_settings_hint_names_the_f4_command_it_configures() {
    // AI07: ターミナルタブの説明は F4 が起動するコマンドを設定する欄
    // であることを明示し、F1 / README と同じ正規文言を使う。
    assert_eq!(
        TERMINAL_COMMAND_SETTINGS_HINT,
        crate::strings::TERMINAL_COMMAND_DESCRIPTION
    );
    for token in ["F4", "起動コマンド", "作業ディレクトリ", "空欄で無効化"] {
        assert!(
            TERMINAL_COMMAND_SETTINGS_HINT.contains(token),
            "terminal settings hint must name {token}: {TERMINAL_COMMAND_SETTINGS_HINT}"
        );
    }
}

#[test]
fn tab_move_help_and_readme_share_the_same_full_chords() {
    // AD04: 旧 F1 行 "Ctrl+Shift+PageUp / PageDown" では裸の PageDown が
    // README の選択移動行に誤一致し、タブ移動行の右半分が欠けても
    // `every_f1_help_key_has_a_readme_keybinding_row` が通っていた。
    // ヘルプ行自身の完全な chord を固定し、同じ README 行に揃うことを確認する。
    let help_key = crate::strings::HELP_SECTIONS
        .iter()
        .find(|(title, _)| *title == "タブ・ブックマーク")
        .and_then(|(_, rows)| rows.iter().find(|(key, _)| key.contains("PageUp")))
        .map(|(key, _)| *key)
        .expect("tab-move F1 row must exist");
    assert_eq!(help_key, "Ctrl+Shift+PageUp / Ctrl+Shift+PageDown");

    let keys = readme_key_column();
    let tab_row = keys
        .lines()
        .find(|cell| cell_has_chord(cell, "Ctrl+Shift+PageUp"))
        .expect("README must document Ctrl+Shift+PageUp");
    assert!(
        cell_has_chord(tab_row, "Ctrl+Shift+PageDown"),
        "README tab-move row must carry the same right chord: {tab_row}"
    );
    // 選択移動行の裸の PageDown は別用途なので、タブ移動 chord と誤認しない。
    let selection_row = keys
        .lines()
        .find(|cell| {
            cell_has_chord(cell, "PageDown") && !cell_has_chord(cell, "Ctrl+Shift+PageDown")
        })
        .expect("README must keep the selection-movement PageDown row");
    assert!(!cell_has_chord(selection_row, "Ctrl+Shift+PageDown"));
}

#[test]
fn default_shortcut_keywords_cover_every_f1_help_chord() {
    // T07: a chord shown in F1 help must be searchable from the Shortcuts
    // tab. Bare letters (e.g. "R") may also match another tab's keyword, so
    // only containment in the Shortcuts result is asserted here.
    for chord in help_chords() {
        assert!(
            SHORTCUTS_DEFAULTS_KEYWORDS.contains(&chord),
            "default shortcut keywords must contain F1 help chord {chord}"
        );
        assert!(
            tabs_matching_query(chord).contains(&SettingsTab::Shortcuts),
            "query {chord} must surface the Shortcuts tab"
        );
    }
}

#[test]
fn rendered_navigation_labels_are_searchable() {
    // AQ02: Ctrl+P / Alt+↑ / Ctrl+B 行に描画される語を検索ボックスへ
    // コピーしても zero-hit にならないことを固定する。
    for (keyword, chord) in [
        (crate::strings::FUZZY_JUMP_LABEL, "Ctrl+P"),
        (crate::strings::PARENT_FOLDER_LABEL, "Alt+↑ / Backspace"),
        ("サイドバー", "Ctrl+B"),
    ] {
        assert!(
            SHORTCUTS_DEFAULTS_KEYWORDS.contains(&keyword),
            "{keyword} must be a Shortcuts-tab search keyword"
        );
        assert!(
            tabs_matching_query(keyword).contains(&SettingsTab::Shortcuts),
            "query {keyword} must surface the Shortcuts tab"
        );
        assert!(
            SHORTCUTS_DEFAULT_LINES
                .iter()
                .any(|line| line.starts_with(chord) && line.contains(keyword)),
            "rendered row {chord} must carry the searchable wording {keyword}"
        );
    }
}

#[test]
fn every_shortcut_keyword_is_rendered() {
    // T07/M09: a chord keyword that is absent from every rendered row
    // makes no_match_hint point at a tab that never shows the typed text.
    for keyword in SHORTCUTS_DEFAULTS_KEYWORDS {
        if SEARCH_ALIAS_KEYWORDS.contains(keyword) {
            continue;
        }
        if ALT_DIGIT_KEYWORDS.contains(keyword) {
            assert!(
                SHORTCUTS_DEFAULT_LINES
                    .iter()
                    .any(|line| line.contains("Alt+1〜5")),
                "Alt+digit chords must be covered by the Alt+1〜5 row"
            );
            continue;
        }
        assert!(
            SHORTCUTS_DEFAULT_LINES
                .iter()
                .any(|line| line.contains(keyword)),
            "keyword {keyword} must appear in a rendered shortcut row"
        );
    }
}

#[test]
fn context_menu_keys_are_documented_in_readme_f1_and_settings() {
    // NW08: F1 is swallowed by the settings dialog, so the Shortcuts row
    // is the only in-app discovery path apart from the F1 overlay. Pin the
    // keyboard keys across README, F1 help and the settings search list.
    const KEYS: &str = "Shift+F10 / Menu";
    for key in ["Shift+F10", "Menu"] {
        assert!(
            SHORTCUTS_DEFAULTS_KEYWORDS.contains(&key),
            "settings search must find context-menu key {key}"
        );
    }
    assert!(
        readme_key_column().lines().any(|cell| cell == KEYS),
        "README キーバインド表に {KEYS} 行が必要です"
    );
    let f1_text = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "右クリック")
        .map(|(_, text)| text)
        .expect("F1 の右クリック行が必要です");
    assert!(
        f1_text.contains(KEYS),
        "F1 context-menu row must name {KEYS}: {f1_text}"
    );
    let row = SHORTCUTS_DEFAULT_LINES
        .iter()
        .find(|line| line.starts_with(KEYS))
        .copied()
        .expect("Shortcuts tab must render the context-menu keyboard row");
    assert!(
        row.contains(f1_text),
        "Shortcuts row must reuse the canonical F1 wording: {row}"
    );
    assert!(
        SETTINGS_ONLY_KEYS.contains(&KEYS),
        "the keyboard-only row needs a documented bidirectional-test exception"
    );
}

#[test]
fn tabs_matching_query_is_empty_when_no_tab_matches() {
    assert!(tabs_matching_query("zzzz-存在しない設定").is_empty());
}

#[test]
fn tabs_matching_query_returns_every_tab_for_an_empty_query() {
    // Mirrors `matches_query`: an empty query makes every row visible.
    assert_eq!(tabs_matching_query(""), SettingsTab::ALL.to_vec());
    assert_eq!(tabs_matching_query("   "), SettingsTab::ALL.to_vec());
}

#[test]
fn clearing_search_restores_all_tabs_without_touching_dirty() {
    // AR01: the header × button uses gpui-kit 0.9.1's cleanable input, whose
    // clear path only rewrites the InputState text (a view-only filter).
    // `dirty` belongs to the terminal/keymap Change subscriptions, so the
    // search subscription may only notify — never mark dirty. This codebase
    // already pins cross-file contracts with `include_str!` assertions.
    let source = include_str!("mod.rs");
    let render_source = include_str!("render.rs");
    let search_row = render_source
        .lines()
        .find(|line| line.contains("Input::new(&state.search_input)"))
        .expect("search input must be rendered");
    assert!(
        search_row.contains(".cleanable(true)"),
        "search input must expose the × clear button: {search_row}"
    );
    let observe = source
        .split("pub fn observe_inputs")
        .nth(1)
        .expect("observe_inputs must exist")
        .split("/// Move keyboard focus")
        .next()
        .expect("observe_inputs body")
        .to_string();
    assert!(
        !observe.contains("dirty"),
        "search subscription must only notify, never mark dirty: {observe}"
    );

    // Clearing installs the empty query, which makes every tab match again.
    let filtered = tabs_matching_query("ターミナル");
    assert_eq!(filtered, vec![SettingsTab::Terminal]);
    assert!(filtered.len() < SettingsTab::ALL.len());
    assert_eq!(tabs_matching_query(""), SettingsTab::ALL.to_vec());
}

#[test]
fn av03_settings_card_scrolls_only_the_body() {
    // AV03: 長いショートカット一覧をスクロールしてもヘッダー / タブ bar /
    // Save・Cancel + キー凡例のあるフッターは固定で残る。スクロール id と
    // overflow は body だけを包む子 div に置き、外側のカードは高さ上限のみ
    // 持つ（include_str! による source-guard）。
    let source = include_str!("render.rs");
    let render = source
        .split("    div()\n        .w(px(card_width))")
        .nth(1)
        .expect("settings card render block must exist");
    let outer = render
        .split(".child(header)")
        .next()
        .expect("outer card must render a header child");
    assert!(
        outer.contains(".max_h(px(card_max_height))"),
        "outer card must keep the explicit pixel height cap: {outer}"
    );
    assert!(
        !outer.contains("settings-card-scroll"),
        "scroll id must not sit on the outer card: {outer}"
    );
    assert!(
        !outer.contains(".overflow_y_scroll()"),
        "outer card must not scroll: {outer}"
    );

    let lines: Vec<&str> = render.lines().collect();
    let scroll_line = lines
        .iter()
        .position(|line| line.contains(".id((\"settings-card-scroll\", state.tab.index()))"))
        .expect("scroll id must exist");
    let start = lines[..scroll_line]
        .iter()
        .rposition(|line| line.trim_end().ends_with(".child("))
        .expect("scroll id must live inside a .child(...) wrapper");
    let end = scroll_line
        + lines[scroll_line..]
            .iter()
            .position(|line| line.trim() == ")")
            .expect("scroll wrapper must close");
    let wrapper = lines[start..=end].join("\n");
    assert!(
        wrapper.contains(".flex_1()") && wrapper.contains(".min_h_0()"),
        "body wrapper must flex-shrink inside the capped card: {wrapper}"
    );
    assert!(
        wrapper.contains(".overflow_y_scroll()"),
        "body wrapper must scroll vertically: {wrapper}"
    );
    assert!(
        wrapper.contains(".overflow_x_scroll()"),
        "AW12: body wrapper must scroll horizontally for long chords: {wrapper}"
    );
    assert!(
        wrapper.contains(".child(body)"),
        "body wrapper must contain the body: {wrapper}"
    );
    for chrome in [
        ".child(header)",
        ".child(tab_bar)",
        ".child(divider",
        ".child(footer)",
    ] {
        assert!(
            !wrapper.contains(chrome),
            "fixed chrome must not scroll: {chrome} in {wrapper}"
        );
    }
    assert!(
        render.contains(".child(footer)"),
        "footer must remain a fixed sibling of the scroll wrapper"
    );
}

#[test]
fn focus_order_tracks_the_active_tab_and_search_filter() {
    use SettingsFocusTarget::{Cancel, Keymap, Reset, Save, Search, Terminal};

    // Tabs without a text editor expose only the header and footer.
    assert_eq!(
        settings_focus_order(SettingsTab::Appearance, "", false),
        vec![Search, Reset, Cancel, Save]
    );
    // Files tab includes enabled column controls when the column section matches.
    let files_order = settings_focus_order(SettingsTab::Files, "", false);
    assert_eq!(files_order.first(), Some(&Search));
    assert_eq!(files_order[files_order.len() - 3..], [Reset, Cancel, Save]);
    assert!(
        files_order
            .iter()
            .any(|target| matches!(target, SettingsFocusTarget::Column { .. })),
        "Files tab must include column controls in the Tab focus cycle"
    );
    // When the query filters out the column section, only Search/Reset/Cancel/Save remain.
    assert_eq!(
        settings_focus_order(SettingsTab::Files, "隠しファイル", false),
        vec![Search, Reset, Cancel, Save]
    );
    // Personalize has only radio/switch rows, never a text editor.
    assert_eq!(
        settings_focus_order(SettingsTab::Personalize, "", false),
        vec![Search, Reset, Cancel, Save]
    );
    // The Shortcuts/Terminal editor joins the cycle only when its row is
    // actually rendered (empty or matching query).
    assert_eq!(
        settings_focus_order(SettingsTab::Shortcuts, "", false),
        vec![Search, Keymap, Reset, Cancel, Save]
    );
    assert_eq!(
        settings_focus_order(SettingsTab::Terminal, "  ", false),
        vec![Search, Terminal, Reset, Cancel, Save]
    );
    assert_eq!(
        settings_focus_order(SettingsTab::Shortcuts, "Alt+K", false),
        vec![Search, Keymap, Reset, Cancel, Save]
    );
    assert_eq!(
        settings_focus_order(SettingsTab::Terminal, "ターミナル", false),
        vec![Search, Terminal, Reset, Cancel, Save]
    );
    // A filter that hides the editor must remove it from the cycle.
    assert_eq!(
        settings_focus_order(SettingsTab::Shortcuts, "存在しない設定", false),
        vec![Search, Reset, Cancel, Save]
    );
    assert_eq!(
        settings_focus_order(SettingsTab::Terminal, "zzz", false),
        vec![Search, Reset, Cancel, Save]
    );
    // "Alt+T" / "既定" only match the default-list row, not the keymap
    // editor row, so the editor must stay out of the focus cycle.
    assert_eq!(
        settings_focus_order(SettingsTab::Shortcuts, "Alt+T", false),
        vec![Search, Reset, Cancel, Save]
    );
    assert_eq!(
        settings_focus_order(SettingsTab::Shortcuts, "既定", false),
        vec![Search, Reset, Cancel, Save]
    );
}

#[test]
fn read_only_focus_order_omits_the_disabled_save_button() {
    use SettingsFocusTarget::{Cancel, Keymap, Reset, Save, Search, Terminal};

    // AR02: Reset and Save are disabled in a read-only session. Keyboard users
    // must never Tab onto them, on any tab or under any search filter.
    for tab in SettingsTab::ALL {
        let writable = settings_focus_order(tab, "", false);
        let read_only = settings_focus_order(tab, "", true);
        assert_eq!(
            read_only,
            writable
                .into_iter()
                .filter(|t| *t != Reset && *t != Save)
                .collect::<Vec<_>>(),
            "read-only cycle for {tab:?} must drop Reset and Save"
        );
        assert!(read_only.contains(&Search), "{tab:?} still needs Search");
        assert!(read_only.contains(&Cancel), "{tab:?} still needs Cancel");
    }
    assert_eq!(
        settings_focus_order(SettingsTab::Shortcuts, "", true),
        vec![Search, Keymap, Cancel]
    );
    assert_eq!(
        settings_focus_order(SettingsTab::Terminal, "ターミナル", true),
        vec![Search, Terminal, Cancel]
    );
}

#[test]
fn next_focus_wraps_in_both_directions() {
    use SettingsFocusTarget::{Cancel, Keymap, Save, Search};

    let order = [Search, Keymap, Cancel, Save];
    assert_eq!(next_settings_focus(&order, None, false), Some(Search));
    assert_eq!(next_settings_focus(&order, None, true), Some(Save));
    assert_eq!(
        next_settings_focus(&order, Some(Search), false),
        Some(Keymap)
    );
    assert_eq!(
        next_settings_focus(&order, Some(Keymap), true),
        Some(Search)
    );
    assert_eq!(next_settings_focus(&order, Some(Save), false), Some(Search));
    assert_eq!(next_settings_focus(&order, Some(Search), true), Some(Save));
    // A handle outside the current order (e.g. a focused radio button)
    // restarts the cycle instead of stalling.
    assert_eq!(
        next_settings_focus(&order, Some(SettingsFocusTarget::Terminal), false),
        Some(Search)
    );
    // Backwards from an unknown handle starts at the last entry.
    assert_eq!(
        next_settings_focus(&order, Some(SettingsFocusTarget::Terminal), true),
        Some(Save)
    );
    assert_eq!(next_settings_focus(&[], Some(Search), false), None);
    assert_eq!(next_settings_focus(&[], Some(Search), true), None);
}

#[test]
fn files_tab_focus_order_includes_only_enabled_column_controls() {
    use super::{
        settings_column_control_action, settings_focus_order_with_columns,
        SettingsColumnControl::{MoveDown, MoveUp, Toggle},
        SettingsFocusTarget::{Cancel, Column, Reset, Save, Search},
    };
    use crate::settings::{ColumnPrefs, COLUMN_KEYS};

    let idx = |key: &str| COLUMN_KEYS.iter().position(|k| *k == key).unwrap();
    let name_idx = idx("name");
    let kind_idx = idx("kind");
    let size_idx = idx("size");
    let modified_idx = idx("modified");

    // Visible: ["size", "name"]; hidden in canonical order: ["kind", "modified"].
    let prefs = ColumnPrefs {
        visible: vec!["size".to_string(), "name".to_string()],
        widths: Default::default(),
    };
    let order = settings_focus_order_with_columns(SettingsTab::Files, "", false, &prefs);
    assert_eq!(
        order,
        vec![
            Search,
            // First visible column ("size"): Toggle + MoveDown (MoveUp disabled)
            Column {
                key_index: size_idx,
                control: Toggle,
            },
            Column {
                key_index: size_idx,
                control: MoveDown,
            },
            // Last visible column ("name"): Toggle + MoveUp (MoveDown disabled)
            Column {
                key_index: name_idx,
                control: Toggle,
            },
            Column {
                key_index: name_idx,
                control: MoveUp,
            },
            // Hidden columns in canonical order: Toggle only
            Column {
                key_index: kind_idx,
                control: Toggle,
            },
            Column {
                key_index: modified_idx,
                control: Toggle,
            },
            Reset,
            Cancel,
            Save,
        ]
    );

    // Keyboard activation actions match visual & disabled state.
    assert_eq!(
        settings_column_control_action(size_idx, Toggle, &prefs),
        Some(SettingsUiAction::SetColumnVisible {
            key: "size".to_string(),
            visible: false,
        })
    );
    assert_eq!(
        settings_column_control_action(size_idx, MoveUp, &prefs),
        None
    );
    assert_eq!(
        settings_column_control_action(size_idx, MoveDown, &prefs),
        Some(SettingsUiAction::MoveColumn {
            key: "size".to_string(),
            delta: 1,
        })
    );
    assert_eq!(
        settings_column_control_action(name_idx, MoveUp, &prefs),
        Some(SettingsUiAction::MoveColumn {
            key: "name".to_string(),
            delta: -1,
        })
    );
    assert_eq!(
        settings_column_control_action(name_idx, MoveDown, &prefs),
        None
    );
    assert_eq!(
        settings_column_control_action(modified_idx, Toggle, &prefs),
        Some(SettingsUiAction::SetColumnVisible {
            key: "modified".to_string(),
            visible: true,
        })
    );
    assert_eq!(
        settings_column_control_action(modified_idx, MoveUp, &prefs),
        None
    );
    assert_eq!(
        settings_column_control_action(modified_idx, MoveDown, &prefs),
        None
    );
}

#[test]
fn disabled_column_controls_do_not_fall_through_on_enter_and_relocate_focus() {
    use super::{
        settings_column_focus_fallback, settings_enter_action_with_column,
        SettingsColumnControl::{MoveDown, MoveUp, Toggle},
    };
    use crate::settings::{ColumnPrefs, COLUMN_KEYS};

    let idx = |key: &str| COLUMN_KEYS.iter().position(|k| *k == key).unwrap();
    let name_idx = idx("name");
    let size_idx = idx("size");
    let modified_idx = idx("modified");

    // Two visible columns: ["size", "name"]; "modified" is hidden.
    let prefs = ColumnPrefs {
        visible: vec!["size".to_string(), "name".to_string()],
        widths: Default::default(),
    };

    // Focused disabled MoveUp on first visible column ("size") must NOT fall
    // through to Save (or Cancel) when Enter is pressed.
    assert_eq!(
        settings_enter_action_with_column(Some((size_idx, MoveUp)), &prefs, false, false, false),
        None
    );
    // Focused disabled MoveDown on last visible column ("name") also stays a no-op.
    assert_eq!(
        settings_enter_action_with_column(Some((name_idx, MoveDown)), &prefs, false, false, false),
        None
    );
    // Focused disabled move buttons on a hidden column stay a no-op.
    assert_eq!(
        settings_enter_action_with_column(
            Some((modified_idx, MoveUp)),
            &prefs,
            false,
            false,
            false
        ),
        None
    );
    assert_eq!(
        settings_enter_action_with_column(
            Some((modified_idx, MoveDown)),
            &prefs,
            false,
            false,
            false
        ),
        None
    );

    // Enabled column control still activates on Enter; IME composition blocks it.
    assert_eq!(
        settings_enter_action_with_column(Some((size_idx, MoveDown)), &prefs, false, false, false),
        Some(SettingsUiAction::MoveColumn {
            key: "size".to_string(),
            delta: 1,
        })
    );
    assert_eq!(
        settings_enter_action_with_column(Some((size_idx, MoveDown)), &prefs, false, false, true),
        None
    );
    // Without column focus, Enter still routes to Cancel or Save as before.
    assert_eq!(
        settings_enter_action_with_column(None, &prefs, false, false, false),
        Some(SettingsUiAction::Save)
    );
    assert_eq!(
        settings_enter_action_with_column(None, &prefs, true, false, false),
        Some(SettingsUiAction::Cancel)
    );
    assert_eq!(
        settings_enter_action_with_column(None, &prefs, false, true, false),
        None
    );

    // Focus fallback moves off newly disabled MoveUp/MoveDown to a valid neighbor.
    assert_eq!(
        settings_column_focus_fallback(size_idx, MoveUp, &prefs),
        Some(MoveDown)
    );
    assert_eq!(
        settings_column_focus_fallback(name_idx, MoveDown, &prefs),
        Some(MoveUp)
    );
    // Still-enabled controls keep focus where it is.
    assert_eq!(
        settings_column_focus_fallback(size_idx, MoveDown, &prefs),
        None
    );
    assert_eq!(
        settings_column_focus_fallback(name_idx, MoveUp, &prefs),
        None
    );
    assert_eq!(
        settings_column_focus_fallback(size_idx, Toggle, &prefs),
        None
    );
    // Hidden column or single-visible-column falls back to Toggle.
    assert_eq!(
        settings_column_focus_fallback(modified_idx, MoveUp, &prefs),
        Some(Toggle)
    );
    assert_eq!(
        settings_column_focus_fallback(modified_idx, MoveDown, &prefs),
        Some(Toggle)
    );
    let single_visible = ColumnPrefs {
        visible: vec!["size".to_string()],
        widths: Default::default(),
    };
    assert_eq!(
        settings_column_focus_fallback(size_idx, MoveUp, &single_visible),
        Some(Toggle)
    );
    assert_eq!(
        settings_column_focus_fallback(size_idx, MoveDown, &single_visible),
        Some(Toggle)
    );
    // Out-of-range index is safely ignored.
    assert_eq!(
        settings_column_focus_fallback(COLUMN_KEYS.len(), MoveUp, &prefs),
        None
    );
}

#[test]
fn default_app_icons_row_shortcut_and_keywords_are_consistent() {
    let current = SettingsRowValues {
        theme: "dark",
        view: "details",
        hidden: false,
        thumbnails: true,
        default_app_icons: true,
    };
    assert_eq!(
        settings_row_shortcut(SettingsTab::Appearance, "a", current),
        Some(SettingsUiAction::ToggleDefaultAppIcons(false))
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Appearance, " A ", current),
        Some(SettingsUiAction::ToggleDefaultAppIcons(false))
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Files, "a", current),
        None
    );
    assert_eq!(
        settings_row_shortcut(SettingsTab::Appearance, "alt+a", current),
        None
    );
    assert!(!settings_default_app_icons_next(true));
    assert!(settings_default_app_icons_next(false));
    assert!(settings_row_is_visible(
        SettingsTab::Appearance,
        "a",
        "use_default_app_icons"
    ));
    assert!(APPEARANCE_ICONS_KEYWORDS.contains(&"use_default_app_icons"));
    assert!(APPEARANCE_ICONS_KEYWORDS.contains(&"a"));
    assert!(APPEARANCE_ICONS_DESCRIPTION.contains("（a でキーボードから切替）"));
    assert!(APPEARANCE_ICONS_DESCRIPTION.contains(SETTINGS_INPUT_GUARD_NOTE));
}

#[test]
fn reset_button_enter_action_respects_read_only_and_ime() {
    use super::settings_enter_action_for_controls;
    use crate::settings::ColumnPrefs;

    let prefs = ColumnPrefs::default();
    assert_eq!(
        settings_enter_action_for_controls(None, &prefs, true, false, false, false),
        Some(SettingsUiAction::ResetDefaults)
    );
    assert_eq!(
        settings_enter_action_for_controls(None, &prefs, true, false, true, false),
        None,
        "read-only mode must block Enter on the Reset button"
    );
    assert_eq!(
        settings_enter_action_for_controls(None, &prefs, true, false, false, true),
        None,
        "active IME composition must swallow Enter even on Reset"
    );
}

#[test]
fn display_defaults_snapshot_matches_shipped_settings_defaults() {
    use super::DisplayDefaults;
    use crate::settings::{Settings, ThemeChoice, ViewLayout};
    use gfe_core::model::SortKey;

    let defaults = DisplayDefaults::shipped();
    let shipped = Settings::default();
    assert_eq!(defaults.theme_choice, shipped.theme_choice);
    assert_eq!(defaults.theme_choice, ThemeChoice::Dark);
    assert_eq!(defaults.theme_str, "dark");
    assert_eq!(shipped.view, ViewLayout::Details);
    assert_eq!(defaults.view_str, "details");
    assert_eq!(shipped.sort.key, SortKey::Name);
    assert_eq!(defaults.sort_str, "name");
    assert_eq!(defaults.show_hidden, shipped.show_hidden);
    assert_eq!(defaults.show_thumbnails, shipped.show_thumbnails);
    assert_eq!(
        defaults.use_default_app_icons,
        shipped.use_default_app_icons
    );
    assert_eq!(defaults.column_prefs, shipped.column_prefs);
}

#[test]
fn default_app_icons_shortcut_is_mirrored_in_f1_help_and_readmes() {
    let f1_row_help = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter())
        .find(|(key, _)| *key == "設定ダイアログの行ショートカット")
        .map(|(_, desc)| *desc)
        .expect("F1 help must list settings row shortcuts");
    assert!(
        f1_row_help.contains("a=ファイルアイコン"),
        "F1 help row shortcuts must include `a=ファイルアイコン`"
    );

    let root_readme = include_str!("../../../README.md");
    assert!(
        root_readme.contains("`a`（ファイルアイコン）"),
        "root README.md must document the `a` shortcut"
    );

    let f1_tab_cycle = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter())
        .find(|(key, _)| *key == "設定ダイアログの操作")
        .map(|(_, desc)| *desc)
        .expect("F1 help must list settings dialog Tab cycle");
    assert!(
        f1_tab_cycle.contains("表示を既定に戻す"),
        "F1 help Tab cycle must include `表示を既定に戻す`"
    );

    let app_readme = include_str!("../../README.md");
    assert!(
        app_readme.contains("`a` ファイルアイコン")
            && app_readme.contains("ファイルアイコンは外観タブの `a`")
            && app_readme.contains("`t` / `v` / `a`"),
        "app/README.md must document the `a` shortcut in table, prose, and column-switch note"
    );
}

#[test]
fn resolved_sort_spec_for_save_restores_dir_and_dirs_first_only_after_reset() {
    use super::resolved_sort_spec_for_save;
    use gfe_core::model::{SortDir, SortKey, SortSpec};

    let custom = SortSpec {
        key: SortKey::Size,
        dir: SortDir::Desc,
        dirs_first: false,
    };
    // Without ResetDefaults: editing sort key preserves dir and dirs_first.
    let preserved = resolved_sort_spec_for_save(custom, SortKey::Name, false);
    assert_eq!(preserved.key, SortKey::Name);
    assert_eq!(preserved.dir, SortDir::Desc);
    assert!(!preserved.dirs_first);

    // After ResetDefaults: Save restores shipped dir (Asc) and dirs_first (true).
    let reset = resolved_sort_spec_for_save(custom, SortKey::Name, true);
    assert_eq!(reset, SortSpec::default());

    // After ResetDefaults + picking another key: key is honoured while dir/dirs_first stay default.
    let reset_then_kind = resolved_sort_spec_for_save(custom, SortKey::Kind, true);
    assert_eq!(reset_then_kind.key, SortKey::Kind);
    assert_eq!(reset_then_kind.dir, SortDir::Asc);
    assert!(reset_then_kind.dirs_first);
}

#[test]
fn setting_row_constrains_description_column_to_wrap_inside_card() {
    let render = include_str!("render.rs");
    let fn_start = render
        .find("fn setting_row(")
        .expect("setting_row helper must exist");
    let fn_end = fn_start
        + render[fn_start..]
            .find("\n/// One static line")
            .expect("setting_row helper must terminate before info_line");
    let body = &render[fn_start..fn_end];
    let text_col_start = body
        .find(".flex_1()")
        .expect("setting_row must have a .flex_1() text column");
    let text_col_end = body
        .find(".child(control)")
        .expect("setting_row must render its right-hand control");
    let text_col = &body[text_col_start..text_col_end];
    assert!(
        text_col.contains(".min_w_0()"),
        "setting_row text column itself must set .min_w_0() so long descriptions wrap: {text_col}"
    );
    assert!(
        text_col.matches(".w_full()").count() >= 2,
        "setting_row label and description divs must both set .w_full() to wrap inside the constrained column: {text_col}"
    );
}

#[test]
fn settings_tabs_and_column_switches_expose_complete_a11y_semantics() {
    let render = include_str!("render.rs");

    let tab_bar_start = render
        .find(".id(\"settings-tab-bar\")")
        .expect("settings-tab-bar id must exist");
    let tab_bar_end = tab_bar_start
        + render[tab_bar_start..]
            .find("for (idx, tab)")
            .expect("settings-tab-bar must precede tab loop");
    let tab_bar = &render[tab_bar_start..tab_bar_end];
    assert!(
        tab_bar.contains(".role(gpui::Role::TabList)"),
        "settings-tab-bar must expose Role::TabList for its Role::Tab children: {tab_bar}"
    );

    let tab_item_start = render
        .find(".id((\"settings-tab\", idx))")
        .expect("settings-tab item must exist");
    let tab_item_end = tab_item_start
        + render[tab_item_start..]
            .find(".on_click(")
            .expect("settings-tab item must bind on_click");
    let tab_item = &render[tab_item_start..tab_item_end];
    assert!(
        tab_item.contains(".role(gpui::Role::Tab)")
            && tab_item.contains(".aria_selected(active)")
            && tab_item.contains(".aria_position_in_set(idx + 1)")
            && tab_item.contains(".aria_size_of_set(SettingsTab::ALL.len())"),
        "settings-tab items must expose Role::Tab with selected and set-position state: {tab_item}"
    );

    let switch_start = render
        .find(".id((\"settings-column-switch-wrap\", row_idx))")
        .expect("column switch wrapper must use per-row unique ID");
    let switch_end = switch_start
        + render[switch_start..]
            .find(".child(switch)")
            .expect("column switch wrapper must contain switch");
    let switch_wrap = &render[switch_start..switch_end];
    assert!(
        switch_wrap.contains(".role(gpui::Role::Switch)")
            && switch_wrap.contains(".aria_label(")
            && switch_wrap.contains(".aria_toggled("),
        "column switch wrapper must expose Role::Switch with label and toggled state: {switch_wrap}"
    );
}

#[test]
fn explorer_root_exposes_a11y_role_alongside_focus_handle() {
    let main_rs = include_str!("../main.rs");
    let start = main_rs
        .find(".id(\"explorer-root\")")
        .expect("explorer-root id must exist");
    let end = start
        + main_rs[start..]
            .find(".on_key_down(")
            .expect("explorer-root must bind on_key_down");
    let root_header = &main_rs[start..end];
    assert!(
        root_header.contains(".role(gpui::Role::Application)")
            && root_header.contains(".track_focus(&self.focus_handle)"),
        "explorer-root must declare .id(...) and Role::Application alongside .track_focus(...) to avoid GPUI a11y warnings: {root_header}"
    );
}
