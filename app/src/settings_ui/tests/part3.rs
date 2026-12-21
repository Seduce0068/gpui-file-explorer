// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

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
    let source = include_str!("../mod.rs");
    let render_source = include_str!("../render.rs");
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
    let source = include_str!("../render.rs");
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
    use super::super::{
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
    use super::super::{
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
    use super::super::settings_enter_action_for_controls;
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
    use super::super::DisplayDefaults;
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

    let root_readme = include_str!("../../../../README.md");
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

    let app_readme = include_str!("../../../README.md");
    assert!(
        app_readme.contains("`a` ファイルアイコン")
            && app_readme.contains("ファイルアイコンは外観タブの `a`")
            && app_readme.contains("`t` / `v` / `a`"),
        "app/README.md must document the `a` shortcut in table, prose, and column-switch note"
    );
}

#[test]
fn resolved_sort_spec_for_save_restores_dir_and_dirs_first_only_after_reset() {
    use super::super::resolved_sort_spec_for_save;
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
    let render = include_str!("../render.rs");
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
    let render = include_str!("../render.rs");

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
    let main_rs = include_str!("../../main.rs");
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
