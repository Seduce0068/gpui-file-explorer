// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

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
        super::super::settings_enter_action(false, false, false),
        Some(SettingsUiAction::Save)
    );
    assert_eq!(
        super::super::settings_enter_action(true, false, false),
        Some(SettingsUiAction::Cancel)
    );
    assert_eq!(
        super::super::settings_enter_action(true, true, false),
        Some(SettingsUiAction::Cancel)
    );
    assert_eq!(
        super::super::settings_enter_action(false, true, false),
        None
    );
    // While IME composition is active, Enter must never trigger Save or Cancel.
    assert_eq!(
        super::super::settings_enter_action(false, false, true),
        None
    );
    assert_eq!(super::super::settings_enter_action(true, false, true), None);
    assert_eq!(super::super::settings_enter_action(true, true, true), None);
    assert_eq!(super::super::settings_enter_action(false, true, true), None);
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
    let app_readme = include_str!("../../../README.md");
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
    let app_readme = include_str!("../../../README.md");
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
        ("README.md", include_str!("../../../../README.md")),
        ("app/README.md", include_str!("../../../README.md")),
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
