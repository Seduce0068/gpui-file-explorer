// SPDX-License-Identifier: AGPL-3.0-or-later
//! Dialog and bar footer hint contract tests.

use super::*;

#[test]
fn all_hints_are_nonempty() {
    for hint in [
        HISTORY_DIALOG_FOOTER_HINT,
        HISTORY_UNDO_BUTTON_LABEL,
        HISTORY_REDO_BUTTON_LABEL,
        LOCATION_BAR_HINT,
        HELP_OVERLAY_FOOTER_HINT,
        PROPERTIES_READ_ONLY_HINT,
        SEARCH_BAR_HINT,
        SEARCH_IN_PROGRESS_LABEL,
        PREVIEW_OVERLAY_FOOTER_HINT,
        FUZZY_JUMP_OVERLAY_FOOTER_HINT,
    ] {
        assert!(!hint.is_empty(), "hint must not be empty");
        assert_eq!(hint, hint.trim(), "hint must not carry stray whitespace");
    }
}

#[test]
fn hint_wording_matches_the_main_rs_call_sites() {
    // 既存のインラインリテラルを正規文言として固定する。main.rs 側が
    // 定数へ切り替えても文言が変わらないことを保証する回帰テスト。
    assert_eq!(
        HISTORY_DIALOG_FOOTER_HINT,
        "Ctrl+Shift+U / Esc で閉じる（読み取り専用）"
    );
    // AW25: 履歴ダイアログの「元に戻す」ボタンは共有文言を参照する。
    assert_eq!(HISTORY_UNDO_BUTTON_LABEL, "元に戻す");
    // AX07: 「やり直す」ボタンも同じく共有文言を参照する。
    assert_eq!(HISTORY_REDO_BUTTON_LABEL, "やり直す");
    assert_eq!(LOCATION_BAR_HINT, "Enter で移動 / Esc で閉じる");
    assert_eq!(
        HELP_OVERLAY_FOOTER_HINT,
        "F1 / Esc で閉じる（一覧はスクロールできます）"
    );
    assert_eq!(PROPERTIES_READ_ONLY_HINT, "Esc で閉じる（読み取り専用）");
    assert_eq!(SEARCH_BAR_HINT, "Enter で検索 / Esc で閉じる");
    assert_eq!(SEARCH_IN_PROGRESS_LABEL, "検索中…");
    assert_eq!(
        PREVIEW_OVERLAY_FOOTER_HINT,
        "↑/↓ で前後のファイル、Ctrl+Enter で新タブ、Space / F3 / Esc で閉じる（読み取り専用）"
    );
    assert_eq!(
        FUZZY_JUMP_OVERLAY_FOOTER_HINT,
        "↑/↓ で選択 / Enter で移動 / Esc で閉じる"
    );
}

#[test]
fn hints_keep_their_dismiss_keys_and_read_only_notice() {
    assert!(HISTORY_DIALOG_FOOTER_HINT.contains("Ctrl+Shift+U"));
    assert!(HISTORY_DIALOG_FOOTER_HINT.contains("読み取り専用"));
    assert!(LOCATION_BAR_HINT.contains("Enter で移動"));
    assert!(HELP_OVERLAY_FOOTER_HINT.contains("スクロールできます"));
    assert!(PROPERTIES_READ_ONLY_HINT.contains("読み取り専用"));
    assert!(SEARCH_BAR_HINT.contains("Enter で検索"));
    assert!(SEARCH_IN_PROGRESS_LABEL.ends_with('…'));
    // AM02: オーバーレイのフッターは操作キーと読み取り専用の案内を落とさない。
    for token in ["↑/↓", "Ctrl+Enter", "Space", "F3", "読み取り専用"] {
        assert!(
            PREVIEW_OVERLAY_FOOTER_HINT.contains(token),
            "preview footer must explain {token}"
        );
    }
    for token in ["↑/↓", "Enter で移動"] {
        assert!(
            FUZZY_JUMP_OVERLAY_FOOTER_HINT.contains(token),
            "fuzzy-jump footer must explain {token}"
        );
    }
    for hint in [
        HISTORY_DIALOG_FOOTER_HINT,
        LOCATION_BAR_HINT,
        HELP_OVERLAY_FOOTER_HINT,
        PROPERTIES_READ_ONLY_HINT,
        SEARCH_BAR_HINT,
        PREVIEW_OVERLAY_FOOTER_HINT,
        FUZZY_JUMP_OVERLAY_FOOTER_HINT,
    ] {
        assert!(hint.contains("Esc"), "hint must explain Esc: {hint}");
    }
}

#[test]
fn overlay_footer_hints_are_wired_as_constants_in_main_rs() {
    // AM02 / AN08: 3 つのオーバーレイ（プレビュー / あいまいジャンプ /
    // F1 ヘルプ）のフッター案内は strings.rs の定数を参照して描画する。
    // 既存の文言テストだけではインライン化に戻せたため、main.rs の
    // 描画サイトを source-guard で固定する。
    let main_source = include_str!("../main.rs");
    let dialogs_source = include_str!("../dialogs.rs");
    for (render_site, constant, owner_name, owner_source) in [
        (
            ".child(PREVIEW_OVERLAY_FOOTER_HINT)",
            "PREVIEW_OVERLAY_FOOTER_HINT",
            "dialogs.rs",
            dialogs_source,
        ),
        (
            ".child(FUZZY_JUMP_OVERLAY_FOOTER_HINT)",
            "FUZZY_JUMP_OVERLAY_FOOTER_HINT",
            "dialogs.rs",
            dialogs_source,
        ),
        (
            ".child(crate::strings::HELP_OVERLAY_FOOTER_HINT)",
            "HELP_OVERLAY_FOOTER_HINT",
            "dialogs.rs",
            dialogs_source,
        ),
    ] {
        assert!(
            owner_source.contains(render_site),
            "{owner_name} must render the {constant} footer via `{render_site}`"
        );
    }
    // 定数参照が消えて文言リテラルが main.rs / dialogs.rs へ埋め込まれた場合も検出する。
    for literal in [
        PREVIEW_OVERLAY_FOOTER_HINT,
        FUZZY_JUMP_OVERLAY_FOOTER_HINT,
        HELP_OVERLAY_FOOTER_HINT,
    ] {
        for (file, src) in [("main.rs", main_source), ("dialogs.rs", dialogs_source)] {
            assert!(
                !src.contains(literal),
                "overlay footer must not be inlined into {file}: {literal}"
            );
        }
    }
}

#[test]
fn dialog_and_bar_hints_are_wired_as_constants_in_main_rs() {
    // AK08-AK12: 履歴ダイアログ / 場所バー / プロパティ / 検索バーの
    // 固定ヒントも strings.rs の定数を参照して描画する。文言テストだけでは
    // main.rs へリテラルを再インライン化できてしまう（定数は他箇所で
    // 使われるため dead_code にもならない）ため、参照とリテラル未埋め込み
    // の両方を source-guard で固定する。
    let main_source = include_str!("../main.rs");
    let dialogs_source = include_str!("../dialogs.rs");
    let bars_source = concat!(
        include_str!("../bars.rs"),
        "\n",
        include_str!("../bars/menu.rs")
    );
    for (reference, constant, literal, owner_name, owner_source) in [
        (
            "crate::strings::HISTORY_DIALOG_FOOTER_HINT",
            "HISTORY_DIALOG_FOOTER_HINT",
            HISTORY_DIALOG_FOOTER_HINT,
            "dialogs.rs",
            dialogs_source,
        ),
        (
            "crate::strings::LOCATION_BAR_HINT",
            "LOCATION_BAR_HINT",
            LOCATION_BAR_HINT,
            "bars.rs",
            bars_source,
        ),
        (
            "crate::strings::PROPERTIES_READ_ONLY_HINT",
            "PROPERTIES_READ_ONLY_HINT",
            PROPERTIES_READ_ONLY_HINT,
            "dialogs.rs",
            dialogs_source,
        ),
        (
            "crate::strings::SEARCH_BAR_HINT",
            "SEARCH_BAR_HINT",
            SEARCH_BAR_HINT,
            "bars.rs",
            bars_source,
        ),
        (
            "crate::strings::SEARCH_IN_PROGRESS_LABEL",
            "SEARCH_IN_PROGRESS_LABEL",
            SEARCH_IN_PROGRESS_LABEL,
            "bars.rs",
            bars_source,
        ),
    ] {
        assert!(
            owner_source.contains(reference),
            "{owner_name} must render the {constant} hint via `{reference}`"
        );
        for (file, src) in [
            ("main.rs", main_source),
            ("dialogs.rs", dialogs_source),
            ("bars.rs", bars_source),
        ] {
            assert!(
                !src.contains(literal),
                "hint must not be inlined into {file}: {literal}"
            );
        }
    }
}

#[test]
fn history_footer_dismiss_chord_matches_the_undo_history_key_route() {
    // BC07: strings.rs のフッターが約束する Ctrl+Shift+U が main.rs の
    // モーダルガードで実際に「閉じる」操作として扱われることを双方向で固定する。
    // 文言だけを変えても、キールートだけを変えてもこのテストは落ちる。
    assert!(HISTORY_DIALOG_FOOTER_HINT.contains("Ctrl+Shift+U"));
    let shortcuts_source = include_str!("../shortcuts.rs");
    let routing_source = include_str!("../view_routing.rs");
    assert!(
        routing_source.contains("fn undo_history_key_closes(action: KeyAction) -> bool"),
        "view_routing.rs must define the pure undo-history close helper"
    );
    assert!(
        shortcuts_source.contains("undo_history_key_closes(action)"),
        "the dialog guard must dispatch through the close helper"
    );
    let helper = routing_source
        .split("fn undo_history_key_closes(action: KeyAction) -> bool")
        .nth(1)
        .expect("close helper")
        .split("/// Search-view early route for")
        .next()
        .expect("helper end");
    assert!(
        helper.contains("KeyAction::ToggleUndoHistory"),
        "Ctrl+Shift+U (ToggleUndoHistory) must be a close action"
    );
    let keymap_source = include_str!("../keymap/mod.rs");
    assert!(
        keymap_source.contains("binding(\"u\", true, false, Some(true), ToggleUndoHistory)"),
        "the advertised chord must still be bound to ToggleUndoHistory"
    );
}

#[test]
fn history_redo_button_label_is_wired_as_a_constant_in_main_rs() {
    // AX07: 「やり直す」はヘルプ文言にも同じ文字列が現れるため
    // 「main.rs にリテラルが無い」とは検証できない。ボタンの参照だけを
    // source-guard で固定し、リテラル再埋め込みを防ぐ。
    let dialogs_source = include_str!("../dialogs.rs");
    assert!(
        dialogs_source.contains("crate::strings::HISTORY_REDO_BUTTON_LABEL"),
        "history redo button must use the shared wording"
    );
    assert!(
        dialogs_source.contains("Button::new(\"undo-history-redo\")"),
        "history dialog must expose a dedicated redo button"
    );
}
