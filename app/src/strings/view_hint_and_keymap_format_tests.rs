// SPDX-License-Identifier: AGPL-3.0-or-later
//! View hint and keymap format contract tests.

use super::*;

#[test]
fn load_error_hints_advertise_only_keys_available_in_each_view() {
    // ディレクトリ表示: Ctrl+L (OpenLocation) は有効。
    assert_eq!(LOAD_ERROR_HINT_DIRECTORY, LOAD_ERROR_HINT);
    for token in [concat!("F5 で", reload_word!()), "Ctrl+L"] {
        assert!(
            LOAD_ERROR_HINT_DIRECTORY.contains(token),
            "directory load-error hint: {LOAD_ERROR_HINT_DIRECTORY}"
        );
    }
    // ゴミ箱: Ctrl+L は拒否され、Esc は exit_trash を呼ばない（操作
    // キャンセル専用）。Alt+← / Backspace で戻る経路を示す。
    for token in [
        concat!("F5 で", reload_word!()),
        "Alt+← または Backspace で一覧へ戻る",
    ] {
        assert!(
            LOAD_ERROR_HINT_TRASH.contains(token),
            "trash load-error hint: {LOAD_ERROR_HINT_TRASH}"
        );
    }
    assert!(!LOAD_ERROR_HINT_TRASH.contains("Ctrl+L"));
    assert!(!LOAD_ERROR_HINT_TRASH.contains("Esc"));
    // 検索: 同様に Ctrl+L は許可外。F5 はクエリ再実行、Esc で閉じる経路を示す。
    for token in ["F5 で再検索", "Esc で閉じる"] {
        assert!(
            LOAD_ERROR_HINT_SEARCH.contains(token),
            "search load-error hint: {LOAD_ERROR_HINT_SEARCH}"
        );
    }
    assert!(!LOAD_ERROR_HINT_SEARCH.contains("Ctrl+L"));
    assert_ne!(LOAD_ERROR_HINT_TRASH, LOAD_ERROR_HINT_SEARCH);
}

#[test]
fn keymap_format_hint_covers_both_editors() {
    for token in [
        "アクション名 コード",
        "unbind アクション名",
        "open_preview ctrl+shift+p",
        "操作=キー",
        "open_preview=ctrl+shift+p",
    ] {
        assert!(
            KEYMAP_FORMAT_HINT.contains(token),
            "canonical keymap format hint: {KEYMAP_FORMAT_HINT}"
        );
    }
    assert_eq!(KEYMAP_FORMAT_HINT, keymap_format_hint!());
}

#[test]
fn keymap_input_hint_is_built_from_the_canonical_format_hint() {
    // AD03: Alt+K の入力ヒントは正規の形式ヒントをそのまま埋め込む。
    // 別々に書いた説明が drift しないことを、前方一致で固定する。
    assert!(
        KEYMAP_INPUT_HINT.starts_with(KEYMAP_FORMAT_HINT),
        "KEYMAP_INPUT_HINT must embed KEYMAP_FORMAT_HINT verbatim: {KEYMAP_INPUT_HINT}"
    );
    // 正規ヒントだけが持つ設定カード形式も、入力ヒントから読めること。
    for token in ["操作=キー", "open_preview=ctrl+shift+p"] {
        assert!(
            KEYMAP_INPUT_HINT.contains(token),
            "input hint must expose canonical token {token}: {KEYMAP_INPUT_HINT}"
        );
    }
    assert!(KEYMAP_INPUT_HINT.contains("unbind アクション名で設定を解除できます"));
}

#[test]
fn mouse_operation_descriptions_are_canonical_in_f1_and_readme() {
    // AI01/AI04: F1 と README のキー表でマウス操作の説明を共有する。
    for (key, canonical) in [
        (
            "Ctrl+クリック / Shift+クリック",
            MOUSE_SELECTION_CLICK_DESCRIPTION,
        ),
        ("ドラッグ&ドロップ", MOUSE_DRAG_DROP_DESCRIPTION),
        ("ミドルクリック", MOUSE_MIDDLE_CLICK_DESCRIPTION),
    ] {
        let (_, text) = HELP_SECTIONS
            .iter()
            .flat_map(|(_, rows)| *rows)
            .find(|(help_key, _)| *help_key == key)
            .unwrap_or_else(|| panic!("F1 must have a {key} row"));
        assert_eq!(
            *text, canonical,
            "F1 {key} row must use the canonical description"
        );
        let row = include_str!("../../README.md")
            .lines()
            .find(|line| {
                line.starts_with('|') && line.replace('`', "").contains(&format!("| {key} |"))
            })
            .unwrap_or_else(|| panic!("README must have a {key} keybinding row"));
        assert!(
            row.replace('`', "").contains(canonical),
            "README {key} row must use the canonical description: {row}"
        );
    }
}

/// README の散文を行末で折り返したまま比較できる形に正規化する。
/// バッククォート（コード記法）と行頭のインデントを除き、各行を連結する。
fn readme_prose() -> String {
    include_str!("../../README.md")
        .lines()
        .map(|line| line.trim().replace('`', ""))
        .collect()
}

#[test]
fn trash_help_row_carries_the_canonical_exit_hint() {
    // AI02: 読み込み失敗ヒント・空状態と同じ「一覧へ戻る」導線を F1 にも載せる。
    let text = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "ゴミ箱ビュー")
        .map(|(_, text)| *text)
        .expect("trash F1 row must exist");
    assert!(
        text.contains(TRASH_EXIT_HINT),
        "F1 trash row must embed TRASH_EXIT_HINT: {text}"
    );
    let readme = readme_prose();
    assert!(
        readme.contains(TRASH_EXIT_HINT),
        "README must document the canonical trash exit hint"
    );
}

#[test]
fn keymap_reset_guidance_is_shared_by_f1_and_readme() {
    // AI06/AI10: 一括リセット UI が無い旨と既定へ戻す手順を共用する。
    let alt_k = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "Alt+K")
        .map(|(_, text)| *text)
        .expect("Alt+K F1 row must exist");
    assert!(
        alt_k.contains(KEYMAP_RESET_GUIDANCE),
        "F1 Alt+K row must embed the canonical reset guidance: {alt_k}"
    );
    let readme = readme_prose();
    assert!(
        readme.contains(KEYMAP_RESET_GUIDANCE),
        "README must embed the canonical reset guidance"
    );
    // AZ08: the dialog footer is generated from the same shared macro, so
    // the Alt+K dialog cannot drift from the card / F1 / README wording.
    assert_eq!(KEYMAP_DIALOG_FOOTER_GUIDANCE, KEYMAP_RESET_GUIDANCE);
    assert_eq!(KEYMAP_DIALOG_FOOTER_GUIDANCE, keymap_reset_guidance!());
}

#[test]
fn terminal_description_names_f4_and_matches_readme() {
    // AI07: ターミナル設定欄が F4 の起動コマンドを設定するものであることを
    // 正規文言に固定し、README も同じ語で案内する。
    for token in ["F4", "起動コマンド", "作業ディレクトリ", "空欄で無効化"] {
        assert!(
            TERMINAL_COMMAND_DESCRIPTION.contains(token),
            "canonical terminal description must name {token}: {TERMINAL_COMMAND_DESCRIPTION}"
        );
    }
    let readme = readme_prose();
    assert!(
        readme.contains(TERMINAL_COMMAND_DESCRIPTION),
        "README must embed the canonical terminal description"
    );
}

#[test]
fn settings_dialog_help_names_the_discard_warning_only_once() {
    // AD05: 旧文言「破棄され通知されます」と正規文言の二重掲載を防ぐ。
    let dialog = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "設定ダイアログ")
        .map(|(_, text)| *text)
        .expect("settings dialog row must exist");
    // AR01: the discard warning moved to the search-clear guidance in the
    // settings card and the canonical Esc hint; F1 no longer repeats it.
    assert!(
        !dialog.contains(UNSAVED_CHANGES_DISCARD_NOTE),
        "F1 must not repeat the discard warning: {dialog}"
    );
    assert!(!dialog.contains("破棄され通知されます"), "{dialog}");
}

#[test]
fn tab_move_help_key_spells_out_both_full_chords() {
    // AD04: 省略形の PageDown は選択移動行と誤一致するため、F1 側も
    // 完全な chord を2つ並べる。
    let key = HELP_SECTIONS
        .iter()
        .find(|(title, _)| *title == "タブ・ブックマーク")
        .and_then(|(_, rows)| rows.iter().find(|(key, _)| key.contains("PageUp")))
        .map(|(key, _)| *key)
        .expect("tab-move help row must exist");
    assert_eq!(key, "Ctrl+Shift+PageUp / Ctrl+Shift+PageDown");
}

#[test]
fn directory_view_only_note_has_one_canonical_wording() {
    assert_eq!(
        DIRECTORY_VIEW_ONLY_NOTE,
        "一部のキーはディレクトリ表示でのみ有効です"
    );
    let note = HELP_SECTIONS
        .iter()
        .find(|(title, _)| *title == "その他")
        .and_then(|(_, rows)| rows.iter().find(|(key, _)| *key == "ディレクトリ表示"))
        .map(|(_, text)| *text)
        .expect("directory-view note row must exist");
    assert_eq!(note, DIRECTORY_VIEW_ONLY_NOTE);
}

#[test]
fn trash_exit_hint_is_shared_by_load_error_and_empty_state() {
    // AE05: ゴミ箱ビューの読み込み失敗ヒントと空状態ヒントは、同じ
    // 「一覧へ戻る」導線（Alt+← / Backspace）を共通マクロから組み立てる。
    assert_eq!(TRASH_EXIT_HINT, trash_exit_hint!());
    assert!(LOAD_ERROR_HINT_TRASH.ends_with(TRASH_EXIT_HINT));
    for token in ["Alt+←", "Backspace", "一覧へ戻る"] {
        assert!(
            TRASH_EXIT_HINT.contains(token),
            "canonical trash exit hint: {TRASH_EXIT_HINT}"
        );
    }
    let (_, empty) = EMPTY_TRASH;
    assert!(
        empty.contains(TRASH_EXIT_HINT),
        "EMPTY_TRASH must reuse the canonical exit hint: {empty}"
    );
    assert!(!empty.contains("前の場所へ"), "stale exit wording: {empty}");
    // AI02: F1 の「ゴミ箱ビュー」行も同じ正規ヒントを埋め込む。
    // 186-187 行目のコメントが宣言する F1 / README / 空状態の 3 way sync
    // のうち、F1 側の乖離をここで検出する（HELP_SECTIONS は read-only）。
    let trash_help = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "ゴミ箱ビュー")
        .map(|(_, text)| *text)
        .expect("trash-view help row must exist");
    assert!(
        trash_help.contains(TRASH_EXIT_HINT),
        "F1 trash-view row must embed the canonical exit hint: {trash_help}"
    );
}

#[test]
fn trash_sort_refusal_carries_the_exit_route() {
    // AE07: ゴミ箱の他通知と同じ「ゴミ箱を出て」導線を並び替え拒否にも載せる。
    assert!(
        STATUS_TRASH_NO_SORT.contains("ゴミ箱を出て"),
        "trash sort refusal must show the exit route: {STATUS_TRASH_NO_SORT}"
    );
    assert!(STATUS_TRASH_NO_HIDDEN.contains("ゴミ箱を出て"));
}

#[test]
fn search_stale_status_and_f1_row_offer_f5_rerun() {
    // AE08/AF02: AC10 で F5 が検索を再実行するため、通知・F1 ヘルプ・
    // 検索ビューの読み込み失敗ヒントも同じ語で案内する。
    assert!(
        STATUS_SEARCH_STALE.contains("F5 で再検索"),
        "stale search status must advertise F5: {STATUS_SEARCH_STALE}"
    );
    assert_eq!(
        LOAD_ERROR_HINT_SEARCH, "F5 で再検索 / Esc で閉じる",
        "search load-error hint must advertise re-run, not reload"
    );
    let reload = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "Ctrl+R / F5")
        .map(|(_, text)| *text)
        .expect("reload help row must exist");
    assert_eq!(
        reload,
        concat!(reload_word!(), " / 検索の再実行"),
        "F1 reload row must use the canonical reload word and mention search re-run: {reload}"
    );
}

#[test]
fn reload_wording_is_canonical_in_f1_and_readme() {
    // AF05: 「再読込」を唯一の表記とし、README の旧表記を検出する。
    assert_eq!(RELOAD_WORD, reload_word!());
    let reload = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "Ctrl+R / F5")
        .map(|(_, text)| *text)
        .expect("reload help row must exist");
    assert_eq!(reload, concat!(reload_word!(), " / 検索の再実行"));
    let readme = include_str!("../../README.md");
    let f5_row = readme
        .lines()
        .find(|line| line.contains("`Ctrl+R` / `F5`"))
        .expect("README must have the F5 row");
    let design_row = readme
        .lines()
        .find(|line| line.contains("隠しファイル切替・ソート切替"))
        .expect("README must describe in-memory rebuilds");
    for (name, line) in [("F5", f5_row), ("design", design_row)] {
        assert!(
            line.contains(RELOAD_WORD),
            "{name} row must use {RELOAD_WORD}: {line}"
        );
        assert!(
            !line.contains("再読み込み"),
            "{name} row has stale wording: {line}"
        );
    }
}

#[test]
fn settings_dialog_escape_hint_is_shared_by_f1_footer_and_readme() {
    // AF10: 設定ダイアログの Esc 案内は F1・フッター凡例・README で
    // 同じ正規文言を使う。他ダイアログの DIALOG_FOOTER_HINT とは意図的に分ける。
    assert_eq!(SETTINGS_ESCAPE_HINT, settings_escape_hint!());
    let dialog = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "設定ダイアログ")
        .map(|(_, text)| *text)
        .expect("settings dialog help row must exist");
    assert!(
        dialog.contains(SETTINGS_ESCAPE_HINT),
        "F1 settings row must use the canonical hint: {dialog}"
    );
    assert!(
        !dialog.contains("Esc でキャンセル"),
        "stale F1 wording: {dialog}"
    );
    let settings_ui = include_str!("../settings_ui/mod.rs");
    assert!(
        settings_ui.contains("crate::strings::settings_escape_hint!()"),
        "settings footer legend must embed the canonical macro"
    );
    assert!(
        !settings_ui.contains("Enter 保存 / Esc 閉じる"),
        "stale footer legend wording"
    );
    let readme = include_str!("../../README.md");
    let key_row = readme
        .lines()
        .find(|line| line.contains("| 設定ダイアログのキー |"))
        .expect("README must have the settings key row");
    let legend_row = readme
        .lines()
        .find(|line| line.contains("`Enter` 保存 /"))
        .expect("README must document the settings footer legend");
    for (name, line) in [("settings key", key_row), ("footer legend", legend_row)] {
        let normalized = line.replace('`', "");
        assert!(
            normalized.contains(SETTINGS_ESCAPE_HINT),
            "README {name} row must use the canonical hint: {line}"
        );
    }
    assert_ne!(
        SETTINGS_ESCAPE_HINT, DIALOG_FOOTER_HINT,
        "other dialogs keep the cancel wording"
    );
}

#[test]
fn help_escape_row_uses_canonical_settings_hint() {
    // AR07: F1 の Esc 行も設定ダイアログの正規案内と同じ文言に統一する。
    // 旧来の汎用表現（「キャンセル / ダイアログを閉じる」）は残さない。
    let esc = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "Esc")
        .map(|(_, text)| *text)
        .expect("F1 help must have an Esc row");
    assert_eq!(esc, settings_escape_hint!(), "{esc}");
    assert_eq!(esc, SETTINGS_ESCAPE_HINT, "{esc}");
    assert!(!esc.contains("キャンセル / ダイアログを閉じる"), "{esc}");
}

#[test]
fn readme_documents_each_view_recovery_hint_verbatim() {
    // AE02: app/README.md のビュー別ヒントが定数と漂移しないことを固定する。
    // README はキーをバッククォートで囲むため、外してから照合する。
    let readme = include_str!("../../README.md");
    for (name, constant) in [
        ("LOAD_ERROR_HINT_DIRECTORY", LOAD_ERROR_HINT_DIRECTORY),
        ("LOAD_ERROR_HINT_TRASH", LOAD_ERROR_HINT_TRASH),
        ("LOAD_ERROR_HINT_SEARCH", LOAD_ERROR_HINT_SEARCH),
    ] {
        let line = readme
            .lines()
            .find(|line| line.contains(name))
            .unwrap_or_else(|| panic!("README must document {name}"));
        let normalized = line.replace('`', "");
        assert!(
            normalized.contains(constant),
            "README {name} must match the constant ({constant}): {line}"
        );
    }
    // ゴミ箱では Ctrl+L が拒否されるので、旧来の案内が残っていないこと。
    let trash_line = readme
        .lines()
        .find(|line| line.contains("LOAD_ERROR_HINT_TRASH"))
        .expect("trash load-error hint is documented");
    assert!(
        !trash_line.contains("Ctrl+L"),
        "stale trash hint: {trash_line}"
    );
    assert!(
        !trash_line.contains("`Esc` 一覧へ戻る"),
        "stale trash hint: {trash_line}"
    );
}

#[test]
fn readme_f5_row_mentions_search_rerun() {
    // AE08: README の F5 行も再検索の再実行を案内する。
    let readme = include_str!("../../README.md");
    let row = readme
        .lines()
        .find(|line| line.contains("`Ctrl+R` / `F5`"))
        .expect("README must have the F5 row");
    assert!(
        row.contains("再検索"),
        "F5 row must mention search re-run: {row}"
    );
}

#[test]
fn read_only_wording_is_canonical_for_footer_and_personalize_page() {
    // AJ07 / AJ09: 読み取り専用セッションの文言は一箇所で定義し、
    // マクロ経由の静的文字列と定数が一致することを固定する。
    assert_eq!(SETTINGS_READ_ONLY_FOOTER, settings_read_only_footer!());
    assert_eq!(
        SETTINGS_READ_ONLY_SAVE_NOTE,
        settings_read_only_save_note!()
    );
    assert_eq!(
        SETTINGS_READ_ONLY_PALETTE_NOTE,
        settings_read_only_palette_note!()
    );
    for token in ["読み取り専用", "保存は行われません"] {
        assert!(
            SETTINGS_READ_ONLY_FOOTER.contains(token),
            "read-only footer must name {token}: {SETTINGS_READ_ONLY_FOOTER}"
        );
    }
    assert_eq!(
        SETTINGS_READ_ONLY_SAVE_NOTE,
        "現在は読み取り専用のため保存されません"
    );
    assert!(!SETTINGS_READ_ONLY_SAVE_NOTE.contains("settings.json"));
    assert!(SETTINGS_READ_ONLY_PALETTE_NOTE.contains("保存は行われません"));
}

#[test]
fn search_history_chips_description_is_canonical_and_matches_readme() {
    // AJ10: F1 の prose 行と README の検索履歴 / 保存検索節で共用する。
    assert_eq!(
        SEARCH_HISTORY_CHIPS_DESCRIPTION,
        search_history_chips_description!()
    );
    let readme = include_str!("../../README.md").replace('`', "");
    for token in [
        "最近の検索:",
        "保存検索:",
        "最大 10 件",
        // AW03: only the latest 8 of the 10 stored terms are shown as
        // chips (main.rs renders `.take(8)`), so both documents must say so.
        "直近 8 件",
        "最大 50 件",
        "同名は上書き",
    ] {
        assert!(
            SEARCH_HISTORY_CHIPS_DESCRIPTION.contains(token),
            "canonical chips description must name {token}: {SEARCH_HISTORY_CHIPS_DESCRIPTION}"
        );
        assert!(
            readme.contains(token),
            "README must document the chip token {token}"
        );
    }
}

#[test]
fn terminal_description_macro_is_exported_for_other_modules() {
    // AJ01 support: 正規文言マクロが settings_ui.rs / main.rs から
    // 参照できること（pub(crate) use）を固定する。
    assert_eq!(
        TERMINAL_COMMAND_DESCRIPTION,
        terminal_command_description!()
    );
    let settings_hint = include_str!("../settings_ui/catalog.rs");
    assert!(
        settings_hint.contains("crate::strings::terminal_command_description!()"),
        "settings_ui.rs must reference the exported macro"
    );
    let main_source = include_str!("../main.rs");
    let dialogs_source = include_str!("../dialogs.rs");
    assert!(
        dialogs_source.contains("TERMINAL_COMMAND_DESCRIPTION")
            || dialogs_source.contains("terminal_command_description!()"),
        "dialogs.rs must use the canonical terminal description"
    );
    let stale = "F4 で開くターミナルの起動コマンド（空白で無効化）";
    for (file, src) in [("main.rs", main_source), ("dialogs.rs", dialogs_source)] {
        assert!(
            !src.contains(stale),
            "{file} must not repeat the stale Alt+T dialog wording"
        );
    }
}
