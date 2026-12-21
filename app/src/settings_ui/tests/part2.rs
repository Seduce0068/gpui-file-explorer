// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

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

    let app_readme = include_str!("../../../README.md");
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
    let root_readme = include_str!("../../../../README.md");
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

    let app_readme = include_str!("../../../README.md");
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
    let app_readme = include_str!("../../../README.md");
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
    let readme = include_str!("../../../README.md").replace('`', "");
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
        include_str!("../../../README.md"),
        include_str!("../../../../README.md"),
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

#[test]
fn readme_f4_key_cell_uses_backticks() {
    // AG09: `readme_key_column()` removes backticks before comparing, so
    // a lone unquoted F4 key cell passes every chord check. Pin the raw
    // cell to the same backticked notation as its neighbours.
    let f4_row = include_str!("../../../README.md")
        .lines()
        .find(|line| line.contains("選択中のフォルダでターミナルを開く"))
        .expect("README must document F4");
    assert!(
        f4_row.starts_with("| `F4` |"),
        "README F4 key cell must use backticks: {f4_row}"
    );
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
