// SPDX-License-Identifier: AGPL-3.0-or-later
//! Column preference settings UI tests.

// Explicit imports: the module-level `use gpui_kit::*` would shadow the
// built-in `#[test]` attribute if pulled in through `use super::*`.
use super::{
    column_ids, column_label, column_reordered, column_visibility, column_width_label,
    matches_query, tabs_matching_query, FILES_COLUMN_DESCRIPTION, FILES_COLUMN_KEYWORDS,
};
use crate::settings::{ColumnPrefs, COLUMN_KEYS, COLUMN_MAX_WIDTH, COLUMN_MIN_WIDTH};
use crate::settings_ui::SettingsTab;

#[test]
fn column_editor_keywords_are_searchable_on_the_files_tab() {
    for keyword in [
        "列",
        "column",
        "column_prefs",
        // AR04: the full key shown in the width note / README must match.
        "column_prefs.widths",
        "widths",
        "幅",
        "width",
    ] {
        assert!(
            matches_query(keyword, FILES_COLUMN_KEYWORDS),
            "{keyword} must match the column editor row"
        );
        assert_eq!(tabs_matching_query(keyword), vec![SettingsTab::Files]);
    }
    assert_eq!(
        tabs_matching_query("column_prefs.widths"),
        vec![SettingsTab::Files]
    );
    assert!(FILES_COLUMN_DESCRIPTION.contains("列"));
    assert_eq!(column_label("name"), "名前");
    assert_eq!(column_label("modified"), "更新日時");
}

#[test]
fn column_width_note_is_shared_by_row_and_f1_help() {
    // AP03 / BN07: ヘッダドラッグと自動保存を正規文言で共有する。F1 は
    // 設定ダイアログ内で無効なので、設定行の説明にも同じ案内が必要。
    let note = crate::strings::COLUMN_WIDTH_SETTINGS_NOTE;
    assert!(
        note.contains("ドラッグ") && note.contains("自動保存"),
        "canonical width note must advertise GUI drag and auto-save: {note}"
    );
    assert!(
        !note.contains("表示のみ"),
        "the stale display-only guidance must be gone: {note}"
    );
    assert!(
        note.contains("column_prefs.widths") && note.contains("settings.json"),
        "canonical width note must keep the advanced settings.json key: {note}"
    );
    assert!(
        FILES_COLUMN_DESCRIPTION.contains(note),
        "column row must embed the canonical width note: {FILES_COLUMN_DESCRIPTION}"
    );
    let f1 = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "一覧の列")
        .map(|(_, text)| text)
        .expect("F1 must have the 一覧の列 row");
    assert!(
        f1.contains(note),
        "F1 column row must embed the canonical width note: {f1}"
    );
}

#[test]
fn last_column_visibility_note_is_shared_by_row_and_f1_help() {
    // AQ07: 「最後の 1 列は非表示にできません」は F1 と設定行の両方で
    // 正規マクロから埋め込み、片方だけが drift しないようにする。
    let note = crate::strings::LAST_COLUMN_VISIBILITY_NOTE;
    assert_eq!(note, "最後の 1 列は非表示にできません");
    assert_eq!(
        FILES_COLUMN_DESCRIPTION.matches(note).count(),
        1,
        "column row must embed the canonical note once: {FILES_COLUMN_DESCRIPTION}"
    );
    let f1 = crate::strings::HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| rows.iter().copied())
        .find(|(key, _)| *key == "一覧の列")
        .map(|(_, text)| text)
        .expect("F1 must have the 一覧の列 row");
    assert_eq!(
        f1.matches(note).count(),
        1,
        "F1 column row must embed the canonical note once: {f1}"
    );
}

#[test]
fn column_visibility_helper_keeps_at_least_one_column() {
    let visible = vec!["name".to_string(), "kind".to_string()];
    assert_eq!(
        column_visibility(&visible, "size", true),
        Some(vec!["name".into(), "kind".into(), "size".into()])
    );
    assert_eq!(
        column_visibility(&visible, "kind", false),
        Some(vec!["name".into()])
    );
    // Hiding the last column, re-hiding a hidden one, and unknown keys are
    // all no-ops so the header never disappears.
    assert_eq!(column_visibility(&["name".into()], "name", false), None);
    assert_eq!(column_visibility(&visible, "size", false), None);
    assert_eq!(column_visibility(&visible, "future", true), None);
}

#[test]
fn column_reorder_helper_only_moves_visible_columns() {
    let visible = vec!["name".to_string(), "kind".to_string(), "size".to_string()];
    assert_eq!(
        column_reordered(&visible, "kind", -1),
        Some(vec!["kind".into(), "name".into(), "size".into()])
    );
    assert_eq!(
        column_reordered(&visible, "kind", 1),
        Some(vec!["name".into(), "size".into(), "kind".into()])
    );
    assert_eq!(column_reordered(&visible, "name", -1), None);
    assert_eq!(column_reordered(&visible, "size", 1), None);
    assert_eq!(column_reordered(&visible, "modified", 1), None);
}

#[test]
fn column_label_and_ids_cover_every_persisted_key_and_unknown_fallback() {
    let expected = [
        ("name", "名前"),
        ("kind", "種類"),
        ("size", "サイズ"),
        ("modified", "更新日時"),
    ];
    assert_eq!(COLUMN_KEYS.len(), expected.len());
    let mut ids = Vec::new();
    for (key, label) in expected {
        assert!(COLUMN_KEYS.contains(&key), "COLUMN_KEYS must contain {key}");
        assert_eq!(column_label(key), label);
        let (switch, up, down) = column_ids(key);
        let base = format!("settings-column-{key}");
        assert_eq!(switch, base.as_str());
        assert_eq!(up, format!("{base}-up").as_str());
        assert_eq!(down, format!("{base}-down").as_str());
        ids.push((switch, up, down));
    }
    for index in 0..ids.len() {
        for other in index + 1..ids.len() {
            assert_ne!(ids[index], ids[other], "widget ids must be unique");
        }
    }
    assert_eq!(column_label("unknown"), "不明");
    assert_eq!(
        column_ids("unknown"),
        (
            "settings-column-unknown",
            "settings-column-unknown-up",
            "settings-column-unknown-down",
        )
    );
}

#[test]
fn column_no_op_branches_keep_the_original_list() {
    let visible = vec!["name".to_string(), "kind".to_string()];
    // 既に表示中の列を再表示しても順序は変わらない。
    assert_eq!(column_visibility(&visible, "name", true), None);
    assert_eq!(column_visibility(&visible, "kind", true), None);
    // 未知の列・最後の 1 列の非表示も no-op。
    assert_eq!(column_visibility(&visible, "future", false), None);
    assert_eq!(column_visibility(&["name".into()], "name", false), None);
    // delta 0 / 範囲外（負・正・極値）はすべて no-op。
    assert_eq!(column_reordered(&visible, "kind", 0), None);
    assert_eq!(column_reordered(&visible, "name", -1), None);
    assert_eq!(column_reordered(&visible, "name", -10), None);
    assert_eq!(column_reordered(&visible, "name", isize::MIN), None);
    assert_eq!(column_reordered(&visible, "kind", 1), None);
    assert_eq!(column_reordered(&visible, "kind", 10), None);
    assert_eq!(column_reordered(&visible, "kind", isize::MAX), None);
    assert_eq!(column_reordered(&visible, "future", -1), None);
    assert_eq!(column_reordered(&visible, "future", 1), None);
}

#[test]
fn column_width_label_shows_effective_width() {
    let mut prefs = ColumnPrefs::default();
    assert_eq!(column_width_label(&prefs, "name"), "自動");
    assert_eq!(column_width_label(&prefs, "kind"), "90px");
    assert_eq!(column_width_label(&prefs, "modified"), "150px");
    prefs.widths.insert("name".into(), 240.0);
    assert_eq!(column_width_label(&prefs, "name"), "240px");
}

#[test]
fn column_width_label_ignores_invalid_stored_widths() {
    // AQ05: the caption applies the same acceptance predicate as the header
    // (`main.rs::column_width`) and persisted validation. NaN, infinities,
    // out-of-range and non-positive widths must fall back to the built-in
    // default instead of being displayed verbatim.
    let mut prefs = ColumnPrefs::default();
    for invalid in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -0.1,
        COLUMN_MIN_WIDTH - 0.1,
        COLUMN_MAX_WIDTH + 0.1,
    ] {
        prefs.widths.insert("kind".into(), invalid);
        assert_eq!(
            column_width_label(&prefs, "kind"),
            "90px",
            "invalid width {invalid} must fall back to the default width"
        );
    }
    // The Name column's default is 0.0 (stretch), rendered as 自動.
    prefs.widths.insert("name".into(), f32::NAN);
    assert_eq!(column_width_label(&prefs, "name"), "自動");
}

#[test]
fn column_width_label_accepts_inclusive_range_boundaries() {
    // AQ05: both edges of the supported width range are valid overrides.
    let mut prefs = ColumnPrefs::default();
    prefs.widths.insert("kind".into(), COLUMN_MIN_WIDTH);
    assert_eq!(column_width_label(&prefs, "kind"), "60px");
    prefs.widths.insert("kind".into(), COLUMN_MAX_WIDTH);
    assert_eq!(column_width_label(&prefs, "kind"), "600px");
}
