// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn skip_notice_wording_is_shared() {
    // T02: コピー／移動／外部ドロップのスキップ通知は、main.rs の
    // `transfer_skip_notice` を通してこの定数だけを使う。括弧と件数接尾の
    // 定義を一箇所に固定し、3 通りのinline文言が再び増えるのを防ぐ。
    assert_eq!(STATUS_SKIPPED_PREFIX, "（");
    assert_eq!(STATUS_SKIPPED_SUFFIX, " 件をスキップ）");
    // Y02: 理由ラベルも定数へ集約し、完全一致の期待値だけで文法を固定する。
    assert_eq!(STATUS_SKIP_REASON_MISSING, "存在しない項目");
    assert_eq!(STATUS_SKIP_REASON_SPECIAL, "特殊ファイル");
    // Z03: 混在ケースで消えていた同フォルダの理由も定数へ集約する。
    assert_eq!(STATUS_SKIP_REASON_SAME_DIRECTORY, "同じフォルダ");
    assert_eq!(
        format!("{STATUS_SKIPPED_PREFIX}{STATUS_SKIP_REASON_MISSING} 2{STATUS_SKIPPED_SUFFIX}"),
        "（存在しない項目 2 件をスキップ）"
    );
    assert_eq!(
        format!("{STATUS_SKIPPED_PREFIX}{STATUS_SKIP_REASON_SPECIAL} 1{STATUS_SKIPPED_SUFFIX}"),
        "（特殊ファイル 1 件をスキップ）"
    );
    // 3 理由が混在しても区切りと件数接尾は 1 通りだけ（main.rs の
    // `transfer_skip_notice` と同じ並びで検証する）。
    assert_eq!(
        format!(
            "{STATUS_SKIPPED_PREFIX}{STATUS_SKIP_REASON_MISSING} 2 / {STATUS_SKIP_REASON_SPECIAL} 1 / {STATUS_SKIP_REASON_SAME_DIRECTORY} 3{STATUS_SKIPPED_SUFFIX}"
        ),
        "（存在しない項目 2 / 特殊ファイル 1 / 同じフォルダ 3 件をスキップ）"
    );
}

#[test]
fn dialog_footer_wording_is_canonical() {
    // Z09: 3 つのダイアログの脚文は F1 / README と同じ文言に統一する。
    assert_eq!(DIALOG_FOOTER_HINT, "Enter で保存 / Esc でキャンセル");
    assert_eq!(DIALOG_FOOTER_HINT, dialog_footer_hint!());
    // 旧来の「確定」表記が main.rs / dialogs.rs に戻っていないことを固定する。
    let main_source = include_str!("../../main.rs");
    let dialogs_source = include_str!("../../dialogs.rs");
    for (file, src) in [("main.rs", main_source), ("dialogs.rs", dialogs_source)] {
        assert!(
            !src.contains("\"Enter で確定 / Esc でキャンセル\""),
            "dialog footer in {file} must go through DIALOG_FOOTER_HINT"
        );
    }
    assert!(
        dialogs_source.matches("DIALOG_FOOTER_HINT").count()
            + dialogs_source
                .matches("dialog_footer_hint_for_session(")
                .count()
            >= 4,
        "all four dialogs must share the canonical footer"
    );
    // AF03: ラベル編集ダイアログは共通フッター + 削除案内を組み立てる。
    assert_eq!(DIALOG_FOOTER_DELETE_SUFFIX, "空にして確定すると削除");
    assert!(
        dialogs_source.contains("DIALOG_FOOTER_DELETE_SUFFIX"),
        "label dialog must compose the shared delete hint"
    );
    for (file, src) in [("main.rs", main_source), ("dialogs.rs", dialogs_source)] {
        assert!(
            !src.contains("Enter で確定 / 空にして確定すると削除 / Esc でキャンセル"),
            "label dialog in {file} must not inline the composed footer"
        );
    }
}

#[test]
fn read_only_dialog_footer_wording_is_canonical() {
    // AT01: 読み取り専用セッションでは保存がないため、共通フッターから
    // 「Enter で保存」を落とした専用文言を正規文言として固定する。
    assert_eq!(
        DIALOG_FOOTER_HINT_READ_ONLY,
        "Esc でキャンセル（読み取り専用のため保存は行われません）"
    );
    assert_ne!(DIALOG_FOOTER_HINT_READ_ONLY, DIALOG_FOOTER_HINT);
    assert!(!DIALOG_FOOTER_HINT_READ_ONLY.contains("Enter"));
    assert!(DIALOG_FOOTER_HINT_READ_ONLY.contains("Esc でキャンセル"));
    assert!(DIALOG_FOOTER_HINT_READ_ONLY.contains("読み取り専用"));
    assert!(DIALOG_FOOTER_HINT_READ_ONLY.contains("保存は行われません"));
}

#[test]
fn alt_k_help_row_uses_canonical_dialog_footer() {
    // AG03: F1 の Alt+K 行は Z09 の共通フッターを埋め込み、古い直書き
    // リテラルを再導入しないことを固定する。
    let alt_k = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "Alt+K")
        .map(|(_, text)| *text)
        .expect("Alt+K help row must exist");
    assert!(
        alt_k.contains(DIALOG_FOOTER_HINT),
        "Alt+K row must contain the canonical footer: {alt_k}"
    );
    let source = strings_source();
    let lines: Vec<&str> = source.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim() == "\"Alt+K\",")
        .expect("Alt+K help row source must exist");
    let row = lines[start..start + 8].join("\n");
    assert!(
        row.contains("dialog_footer_hint!()"),
        "Alt+K row must embed the canonical macro: {row}"
    );
    assert!(
        !row.contains("Enter で保存 / Esc でキャンセル"),
        "Alt+K row must not inline the footer literal: {row}"
    );
}

#[test]
fn skip_reasons_and_tab_limit_are_routed_through_constants() {
    // Y02 / Y07: main.rs のコピー／移動／ドロップとタブ上限の 5 箇所に
    // inline 文言が戻らないことを、定数名の使用とリテラルの不在で固定する。
    let main_source = include_str!("../../main.rs");
    let actions_source = include_str!("../../actions_controller.rs");
    let tabs_nav_source = include_str!("../../tabs_nav.rs");
    for name in [
        "STATUS_SKIP_REASON_MISSING",
        "STATUS_SKIP_REASON_SPECIAL",
        "STATUS_SKIP_REASON_SAME_DIRECTORY",
        "STATUS_MAX_TABS_SUFFIX",
    ] {
        assert!(
            main_source.contains(name)
                || actions_source.contains(name)
                || tabs_nav_source.contains(name),
            "{name} must be used in main.rs, actions_controller.rs, or tabs_nav.rs"
        );
    }
    for src in [main_source, actions_source, tabs_nav_source] {
        for literal in [
            STATUS_SKIP_REASON_MISSING,
            STATUS_SKIP_REASON_SPECIAL,
            STATUS_SKIP_REASON_SAME_DIRECTORY,
            STATUS_MAX_TABS_SUFFIX,
        ] {
            assert!(
                !src.contains(&format!("\"{literal}\"")),
                "inline literal must go through a constant: {literal}"
            );
        }
    }
}

#[test]
fn undo_empty_wording_is_unified_across_call_sites() {
    // T09: ステータスバーと操作履歴ダイアログで助詞が違っていた（が / は）のを
    // 「は」に統一し、ダイアログ側の補足も定数経由で連結する。
    assert_eq!(STATUS_UNDO_EMPTY, "元に戻せる操作はありません");
    assert_eq!(
        format!("{STATUS_UNDO_EMPTY}{STATUS_UNDO_HISTORY_HINT}"),
        "元に戻せる操作はありません（名前変更とゴミ箱のみ記録します）"
    );
    // AI09: Redo 側も同じ履歴スコープの補足を共有し、Undo との
    // 非対称を解消する（専用の別文言は作らない）。
    assert_eq!(
        format!("{STATUS_REDO_EMPTY}{STATUS_UNDO_HISTORY_HINT}"),
        "やり直せる操作がありません（名前変更とゴミ箱のみ記録します）"
    );
    assert_eq!(
        STATUS_PLACE_GONE_HINT,
        "フォルダがありません（F5 で再確認）"
    );
    let source = include_str!("../../main.rs");
    let undo_source = include_str!("../../undo_controller.rs");
    for src in [source, undo_source] {
        assert!(
            !src.contains("\"元に戻せる操作はありません（名前変更とゴミ箱のみ記録します）\""),
            "the undo history hint must be composed from constants"
        );
        assert!(
            !src.contains("\"やり直せる操作がありません（名前変更とゴミ箱のみ記録します）\""),
            "the redo history hint must be composed from constants"
        );
    }
    assert!(
        undo_source.contains("{STATUS_REDO_EMPTY}{STATUS_UNDO_HISTORY_HINT}"),
        "redo-empty status must append the shared history hint"
    );
    assert!(
        !source.contains("Tooltip::new(\"フォルダがありません（F5 で再確認）\")"),
        "the sidebar tooltip must use STATUS_PLACE_GONE_HINT"
    );
}

#[test]
fn trash_missing_reason_fragment_is_shared() {
    // T08: `trash_undo_status` の全件失敗と一部失敗が同じ断片を連結する。
    assert_eq!(STATUS_TRASH_MISSING_REASON, "ゴミ箱にありません");
    assert_eq!(
        format!("項目が{STATUS_TRASH_MISSING_REASON}"),
        "項目がゴミ箱にありません"
    );
    assert_eq!(
        format!("1 件は{STATUS_TRASH_MISSING_REASON}"),
        "1 件はゴミ箱にありません"
    );
}

#[test]
fn bookmark_rejection_reason_is_generic() {
    // T04: `sane_path` rejects empty / NUL / non-UTF-8 / oversized paths.
    // Naming only "非UTF-8" in the notice would misreport the other three.
    assert_eq!(
        STATUS_BOOKMARK_NOT_PERSISTABLE,
        "このパスはブックマークできません（保存できない形式です）"
    );
    assert!(!STATUS_BOOKMARK_NOT_PERSISTABLE.contains("非UTF-8"));
    assert!(STATUS_BOOKMARK_NOT_PERSISTABLE.contains("保存できない形式"));
}

#[test]
fn rename_refusal_wording_is_centralized() {
    // T03: F2 リネームの 2 つの拒否文言は strings.rs に集約し、
    // main.rs::confirm_rename は定数経由でのみ表示する。
    assert_eq!(STATUS_RENAME_NO_PARENT, "親ディレクトリがありません");
    assert_eq!(STATUS_RENAME_EXISTS_PREFIX, "既に存在します: ");
    assert_eq!(
        format!("{STATUS_RENAME_EXISTS_PREFIX}/tmp/target"),
        "既に存在します: /tmp/target"
    );
    let source = include_str!("../../main.rs");
    assert!(
        !source.contains("set_rename_error(\"親ディレクトリがありません\""),
        "the parent rejection must go through STATUS_RENAME_NO_PARENT"
    );
    assert!(
        !source.contains("format!(\"既に存在します: {}\""),
        "the exists rejection must go through STATUS_RENAME_EXISTS_PREFIX"
    );
}

#[test]
fn newly_centralized_failure_words_keep_their_wording() {
    // R02〜R05: strings.rs へ集約した文言が従来の表示と一致することを固定する。
    assert_eq!(STATUS_ACCESS_DENIED, "アクセスが拒否されました");
    assert_eq!(
        format!("{STATUS_TERMINAL_START_PREFIX}{STATUS_OP_FAILED_SUFFIX}"),
        "ターミナルを起動できません"
    );
    // U02: 上限以外（名前／検索語が無効）でも同じ経路を通るため、
    // 上限だけを断言する文言に戻してはならない。
    assert_eq!(
        STATUS_SAVED_SEARCH_INVALID_INPUT,
        "保存できる検索の上限に達したか、名前または検索語が無効です。既存の保存検索を削除するか、入力を見直してください"
    );
    assert!(
        STATUS_SAVED_SEARCH_CAP_HINT.contains(STATUS_SAVED_SEARCH_INVALID_INPUT),
        "the composed hint must stay in sync with the standalone reason"
    );
    assert!(!STATUS_SAVED_SEARCH_CAP_HINT.contains("上限に達しました"));
    assert_eq!(
        format!("{STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX}仕事{STATUS_SAVED_SEARCH_CAP_HINT}"),
        "検索を保存できませんでした: 仕事（保存できる検索の上限に達したか、名前または検索語が無効です。既存の保存検索を削除するか、入力を見直してください）"
    );
    assert_eq!(
        format!("{STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX}/tmp/target"),
        "ラベルを設定できませんでした: /tmp/target"
    );
}

#[test]
fn bookmark_label_rejection_reasons_are_accurate_and_recoverable() {
    // U04: 理由のない接頭辞だけでは原因が分からない。各拒否理由に
    // 対処法（別パス／短いラベル／既存ラベルの削除）を添える。
    assert!(STATUS_BOOKMARK_LABEL_REASON_INVALID_PATH.contains("別のディレクトリ"));
    assert!(STATUS_BOOKMARK_LABEL_REASON_INVALID_LABEL.contains("長すぎる"));
    assert!(STATUS_BOOKMARK_LABEL_REASON_INVALID_LABEL.contains("使用できない文字"));
    assert!(STATUS_BOOKMARK_LABEL_REASON_INVALID_LABEL.contains("短いラベルに変更"));
    assert!(STATUS_BOOKMARK_LABEL_REASON_TOO_LONG.contains("短いラベルに変更"));
    assert!(STATUS_BOOKMARK_LABEL_REASON_NUL.contains("使用できない文字"));
    assert!(STATUS_BOOKMARK_LABEL_REASON_LIMIT.contains("上限に達しました"));
    assert!(STATUS_BOOKMARK_LABEL_REASON_LIMIT.contains("削除してから再試行"));
    assert_eq!(
        format!(
            "{STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX}/tmp/target{}",
            STATUS_BOOKMARK_LABEL_REASON_LIMIT
        ),
        "ラベルを設定できませんでした: /tmp/target（ラベルの保存件数が上限に達しました。不要なラベルを削除してから再試行してください）"
    );
}

#[test]
fn settings_save_failures_have_accurate_reason_wording() {
    // U03: 汎用文言は特定の原因（権限／空き容量）を断言しない。
    assert_eq!(
        STATUS_SETTINGS_SAVE_FAILED,
        "設定を保存できませんでした（ファイルの状態を確認して再試行してください）"
    );
    assert!(!STATUS_SETTINGS_SAVE_FAILED.contains("権限"));
    assert!(!STATUS_SETTINGS_SAVE_FAILED.contains("空き容量"));
    // 理由が判別できた場合は具体的な導線を出す。
    assert!(STATUS_SETTINGS_SAVE_TOO_LARGE.contains("大きすぎます"));
    assert!(STATUS_SETTINGS_SAVE_TOO_LARGE.contains("減らしてから再試行"));
    assert!(STATUS_SETTINGS_SAVE_LOCKED.contains("編集中です"));
    assert!(STATUS_SETTINGS_SAVE_LOCKED.contains("少し待ってから再試行"));
    // BF04: a lost-update refusal must explain how to recover from the
    // stale snapshot. BH05: the advertised action must actually exist —
    // F5 reloads the listing, not the settings file, so the only safe
    // recovery hint is restarting the app.
    assert!(STATUS_SETTINGS_SAVE_CHANGED_ON_DISK.contains("変更しました"));
    assert_eq!(
        STATUS_SETTINGS_SAVE_CHANGED_ON_DISK,
        "設定を保存できませんでした（別の gpui-file-explorer が設定を変更しました。アプリを再起動してやり直してください）"
    );
    assert!(STATUS_SETTINGS_SAVE_CHANGED_ON_DISK.contains("アプリを再起動"));
    assert!(!STATUS_SETTINGS_SAVE_CHANGED_ON_DISK.contains(RELOAD_WORD));
    let source = include_str!("../../main.rs");
    assert!(
        !source.contains("権限や空き容量を確認して再試行してください"),
        "the misleading generic hint must not reappear in main.rs"
    );
}

#[test]
fn saved_search_input_errors_keep_canonical_wording() {
    // S01: 入力必須エラーは strings.rs の定数を経由し、呼び出し側では
    // `STATUS_ERROR_PREFIX` と連結する。従来の表示文言をここで固定する。
    assert_eq!(
        STATUS_SAVED_SEARCH_NAME_REQUIRED,
        "保存する検索名を入力してください"
    );
    assert_eq!(
        STATUS_SAVED_SEARCH_QUERY_REQUIRED,
        "検索語を入力してから保存してください"
    );
    assert_eq!(
        format!("{STATUS_ERROR_PREFIX}{STATUS_SAVED_SEARCH_NAME_REQUIRED}"),
        "エラー: 保存する検索名を入力してください"
    );
    assert_eq!(
        format!("{STATUS_ERROR_PREFIX}{STATUS_SAVED_SEARCH_QUERY_REQUIRED}"),
        "エラー: 検索語を入力してから保存してください"
    );
    // 回帰防止: main.rs にインライン字面が戻っていないことを確認する。
    let source = include_str!("../../main.rs");
    assert!(!source.contains("\"保存する検索名を入力してください\""));
    assert!(!source.contains("\"検索語を入力してから保存してください\""));
}

#[test]
fn terminal_disabled_hint_keeps_canonical_wording() {
    // S07: 理由と復帰導線を定数化し、「開けません」接尾と連結する。
    // AB10: STATUS_SETTINGS_READ_ONLY_HINT / DISCARDED と同じく Ctrl+, の
    // 復帰導線を明示し、未設定のままで終わらせない。
    assert_eq!(
        STATUS_TERMINAL_DISABLED_HINT,
        ": 起動コマンドが未設定です（Ctrl+, で設定を開き terminal_command を確認）"
    );
    assert!(STATUS_TERMINAL_DISABLED_HINT.contains("Ctrl+,"));
    assert!(STATUS_TERMINAL_DISABLED_HINT.contains("設定を開き"));
    assert!(STATUS_TERMINAL_DISABLED_HINT.contains("terminal_command を確認"));
    assert_eq!(
        format!("ターミナルを{STATUS_CANNOT_OPEN_SUFFIX}{STATUS_TERMINAL_DISABLED_HINT}"),
        "ターミナルを開けません: 起動コマンドが未設定です（Ctrl+, で設定を開き terminal_command を確認）"
    );
    // 回帰防止: main.rs に理由・復帰導線の字面が戻っていないことを確認する。
    let source = include_str!("../../main.rs");
    assert!(!source.contains("起動コマンドが未設定です"));
}

#[test]
fn refusal_suffixes_and_empty_notices_have_canonical_wording() {
    // N02 / N08 / N09: マーカーとして登録する文言をここで固定する。
    assert_eq!(STATUS_CANNOT_OPEN_SUFFIX, "開けません");
    assert!(!STATUS_CANNOT_OPEN_SUFFIX.contains(STATUS_OP_FAILED_SUFFIX));
    assert_eq!(STATUS_RESTORE_EMPTY, "復元対象がありません");
    assert_eq!(STATUS_SEARCH_EMPTY_QUERY, "検索語が空です");
    // P03: warning マーカーとして登録する案内文言を固定する（green 回帰防止）。
    assert_eq!(STATUS_SEARCH_NOT_OPEN, "先に Ctrl+F で検索を開いてください");
}

#[test]
fn only_directory_refusals_share_canonical_wording() {
    // N03: 5 つのインライン拒否を定数化し、表現の揺れを防ぐ。
    assert_eq!(
        STATUS_PREVIEW_ONLY_DIRECTORY,
        "プレビューはディレクトリ表示でのみ使えます"
    );
    assert_eq!(
        STATUS_LOCATION_ONLY_DIRECTORY,
        "パス入力はディレクトリ表示でのみ使えます"
    );
    assert_eq!(
        STATUS_PROPERTIES_ONLY_DIRECTORY,
        "プロパティはディレクトリ表示でのみ表示できます"
    );
    assert_eq!(
        STATUS_SEARCH_ONLY_DIRECTORY,
        "検索はディレクトリ表示でのみ使えます"
    );
    assert_eq!(
        STATUS_NEW_FOLDER_ONLY_DIRECTORY,
        "新規フォルダはディレクトリ表示でのみ使えます"
    );
    // クイックジャンプの表示名は `FUZZY_JUMP_LABEL` と常に一致させる。
    assert_eq!(
        STATUS_FUZZY_JUMP_ONLY_DIRECTORY,
        format!("{FUZZY_JUMP_LABEL}はディレクトリ表示でのみ使えます")
    );
    // いずれも「できません」を含まないため、マーカー登録が必須である。
    for message in [
        STATUS_PREVIEW_ONLY_DIRECTORY,
        STATUS_LOCATION_ONLY_DIRECTORY,
        STATUS_FUZZY_JUMP_ONLY_DIRECTORY,
        STATUS_PROPERTIES_ONLY_DIRECTORY,
        STATUS_SEARCH_ONLY_DIRECTORY,
        STATUS_NEW_FOLDER_ONLY_DIRECTORY,
    ] {
        assert!(message.contains("ディレクトリ表示でのみ"), "{message}");
        assert!(!message.contains(STATUS_OP_FAILED_SUFFIX), "{message}");
    }
}

#[test]
fn terminal_command_invalid_literal_has_one_definition() {
    // V03: ターミナルコマンドの入力エラーは 2 箇所で同じ文言を使っていた。
    // 定数自身がリテラルを含むため、走査用の文字列は定数から取得し、
    // 「定数定義の 1 回だけ」を検出する（テスト自身が定義を増やさない）。
    let literal = STATUS_TERMINAL_COMMAND_INVALID;
    let strings_source = strings_source();
    assert_eq!(
        strings_source.matches(literal).count(),
        1,
        "the literal must appear only in its constant definition"
    );
    let main_source = include_str!("../../main.rs");
    assert!(
        !main_source.contains(&format!("\"{literal}\"")),
        "main.rs must route through STATUS_TERMINAL_COMMAND_INVALID"
    );
    assert!(main_source.contains("STATUS_TERMINAL_COMMAND_INVALID"));
}

#[test]
fn terminal_command_disabled_literal_has_one_definition() {
    // AG04: 起動コマンド無効化の完了通知は定数定義だけに置き、main.rs の
    // 保存経路は必ずその定数を参照する。
    let literal = STATUS_TERMINAL_COMMAND_DISABLED;
    assert!(literal.ends_with("無効にしました"));
    let strings_source = strings_source();
    assert_eq!(
        strings_source.matches(literal).count(),
        1,
        "the literal must appear only in its constant definition"
    );
    let main_source = include_str!("../../main.rs");
    let dialog_controllers_source = include_str!("../../dialog_controllers.rs");
    for src in [main_source, dialog_controllers_source] {
        assert!(
            !src.contains(&format!("\"{literal}\"")),
            "terminal command paths must route through STATUS_TERMINAL_COMMAND_DISABLED"
        );
    }
    assert!(dialog_controllers_source.contains("STATUS_TERMINAL_COMMAND_DISABLED"));
}

#[test]
fn keymap_rejection_literals_have_one_definition() {
    // V04: 形式エラー・上限・無効指定の文言がダイアログと設定カードに
    // 重複していた。各リテラルは定数定義の 1 回だけに保つ。
    let strings_source = strings_source();
    // AD03: STATUS_KEYMAP_FORMAT_INVALID is composed from the canonical
    // macro, so its full text no longer appears as a standalone literal in
    // the source; assert the shared wording instead of a one-off copy.
    assert!(STATUS_KEYMAP_FORMAT_INVALID.starts_with(KEYMAP_FORMAT_HINT));
    assert!(STATUS_KEYMAP_FORMAT_INVALID.contains("open_preview=ctrl+shift+p"));
    for (name, literal) in [
        ("STATUS_KEYMAP_LIMIT_PREFIX", STATUS_KEYMAP_LIMIT_PREFIX),
        ("STATUS_KEYMAP_LIMIT_SUFFIX", STATUS_KEYMAP_LIMIT_SUFFIX),
        ("STATUS_KEYMAP_INVALID_PREFIX", STATUS_KEYMAP_INVALID_PREFIX),
    ] {
        assert_eq!(
            strings_source.matches(literal).count(),
            1,
            "{name} must have a single definition"
        );
    }
    let main_source = include_str!("../../main.rs");
    let dialog_controllers_source = include_str!("../../dialog_controllers.rs");
    let settings_status_source = include_str!("../../settings_status/mod.rs");
    for name in [
        "STATUS_KEYMAP_FORMAT_INVALID",
        "STATUS_KEYMAP_LIMIT_PREFIX",
        "STATUS_KEYMAP_LIMIT_SUFFIX",
        "STATUS_KEYMAP_INVALID_PREFIX",
    ] {
        assert!(
            main_source.contains(name)
                || dialog_controllers_source.contains(name)
                || settings_status_source.contains(name),
            "{name} must be used in main.rs, dialog_controllers.rs, or settings_status.rs"
        );
    }
    for src in [
        main_source,
        dialog_controllers_source,
        settings_status_source,
    ] {
        for literal in [
            STATUS_KEYMAP_FORMAT_INVALID,
            STATUS_KEYMAP_LIMIT_PREFIX,
            STATUS_KEYMAP_INVALID_PREFIX,
        ] {
            assert!(
                !src.contains(&format!("\"{literal}\"")),
                "inline keymap literal: {literal}"
            );
        }
        // 上限通知は接頭辞 + 動的件数 + 接尾で組み立てる（旧来の書式は禁止）。
        assert!(
            !src.contains(&format!("\"{}{{", STATUS_KEYMAP_LIMIT_PREFIX)),
            "the interpolated limit literal must go through the constants"
        );
    }
    let count = 8usize;
    let composed = format!("{STATUS_KEYMAP_LIMIT_PREFIX}{count}{STATUS_KEYMAP_LIMIT_SUFFIX}");
    assert!(composed.starts_with(STATUS_KEYMAP_LIMIT_PREFIX));
    assert!(composed.contains(&count.to_string()));
    assert!(composed.ends_with(STATUS_KEYMAP_LIMIT_SUFFIX));
}

#[test]
fn rescan_failure_carries_a_recovery_hint() {
    // V14: 再スキャン失敗を表示するだけでは再試行方法が分からないため、
    // F5 の再読込導線を括弧内に添える（F6-36 の「復帰導線」）。
    assert!(STATUS_RESCAN_FAILED.starts_with("再スキャンに失敗しました"));
    // AQ15: 括弧内の語は正規の `reload_word!()` と常に一致させる。
    assert_eq!(
        STATUS_RESCAN_FAILED,
        concat!("再スキャンに失敗しました（F5 で", reload_word!(), "）")
    );
    assert!(STATUS_RESCAN_FAILED.contains("（F5 で再読込）"));
    assert!(STATUS_RESCAN_FAILED.ends_with('）'));
}

#[test]
fn terminal_and_new_tab_refusals_share_the_cannot_open_suffix() {
    // W01: ゴミ箱でのターミナル拒否と、親ディレクトリが解決できない
    // 新タブ拒否の前半を定数化し、「開けません」接尾を共有する。
    assert_eq!(STATUS_TRASH_NO_TERMINAL_PREFIX, "ゴミ箱ではターミナルを");
    assert_eq!(STATUS_FILE_NO_NEW_TAB_PREFIX, "このファイルは新しいタブで");
    let trash = format!("{STATUS_TRASH_NO_TERMINAL_PREFIX}{STATUS_CANNOT_OPEN_SUFFIX}");
    let new_tab = format!("{STATUS_FILE_NO_NEW_TAB_PREFIX}{STATUS_CANNOT_OPEN_SUFFIX}");
    assert_eq!(trash, "ゴミ箱ではターミナルを開けません");
    assert_eq!(new_tab, "このファイルは新しいタブで開けません");
    // 回帰防止: main.rs にインライン字面が戻っていないことを確認する。
    let source = include_str!("../../main.rs");
    let context_menu_source = include_str!("../../context_menu.rs");
    let dialog_controllers_source = include_str!("../../dialog_controllers.rs");
    for src in [source, context_menu_source, dialog_controllers_source] {
        for literal in [
            STATUS_TRASH_NO_TERMINAL_PREFIX,
            STATUS_FILE_NO_NEW_TAB_PREFIX,
        ] {
            assert!(!src.contains(literal), "inline refusal prefix: {literal}");
        }
    }
    assert!(context_menu_source.contains("STATUS_TRASH_NO_TERMINAL_PREFIX"));
    assert!(dialog_controllers_source.contains("STATUS_FILE_NO_NEW_TAB_PREFIX"));
}

#[test]
fn search_prompt_has_one_canonical_wording() {
    // W02: 検索ビューを開いた直後の案内は定数一箇所で定義する。
    assert_eq!(
        STATUS_SEARCH_PROMPT,
        "検索語を入力して Enter（Esc で閉じる）"
    );
    let main_source = include_str!("../../main.rs");
    let search_source = include_str!("../../search_controller.rs");
    assert!(
        !main_source.contains(STATUS_SEARCH_PROMPT)
            && !search_source.contains(STATUS_SEARCH_PROMPT),
        "search prompt must not be inlined"
    );
    assert!(search_source.contains("STATUS_SEARCH_PROMPT"));
}

#[test]
fn search_summary_notices_have_one_canonical_wording() {
    // BC09/BC10: 動的な件数だけを呼び出し側が埋め、前後の定型文はここで固定する。
    assert_eq!(
        format!("{SEARCH_SUMMARY_LIMIT_PREFIX}2000{SEARCH_SUMMARY_LIMIT_SUFFIX}"),
        "（上限 2000 件に達しました）"
    );
    assert_eq!(
        format!("{SEARCH_SUMMARY_SKIPPED_LARGE_PREFIX}3{SEARCH_SUMMARY_SKIPPED_LARGE_SUFFIX}"),
        "（1MiB 超の 3 ファイルを除外）"
    );
    assert_eq!(
        format!("{SEARCH_SUMMARY_NON_UTF8_PREFIX}2{SEARCH_SUMMARY_NON_UTF8_SUFFIX}"),
        "（非 UTF-8 のため 2 件を正確に検索できませんでした）"
    );
    let source = include_str!("../../search_summary.rs");
    for name in [
        "SEARCH_SUMMARY_LIMIT_PREFIX",
        "SEARCH_SUMMARY_SKIPPED_LARGE_PREFIX",
        "SEARCH_SUMMARY_NON_UTF8_PREFIX",
    ] {
        assert!(source.contains(name), "summary notice not wired: {name}");
    }
}

#[test]
fn read_only_hint_names_the_settings_shortcut() {
    // W08: 読み取り専用の理由を表示するとき、設定を確認する導線を
    // 括弧で添える。呼び出し側の書式は main.rs のテストで固定する。
    assert_eq!(STATUS_SETTINGS_READ_ONLY_HINT, "（Ctrl+, で設定を確認）");
    assert!(STATUS_SETTINGS_READ_ONLY_HINT.contains("Ctrl+,"));
    assert!(STATUS_SETTINGS_READ_ONLY_HINT.ends_with('）'));
}

#[test]
fn inline_status_literals_are_routed_through_shared_constants() {
    // X03 / X04 / X08 / X09: これら 4 つの文言は以前 main.rs の
    // format! または main.rs ローカル定数に埋め込まれており、色分類表と
    // 表示文言が乖離していた。正規値はここに置き、呼び出し側は定数を参照する。
    let main_source = include_str!("../../main.rs");
    let bookmark_ops_source = include_str!("../../bookmark_ops.rs");
    let status_format_source = include_str!("../../status_format.rs");
    for (name, literal, owner_name, owner_source) in [
        (
            "STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX",
            STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX,
            "bookmark_ops.rs",
            bookmark_ops_source,
        ),
        (
            "STATUS_TRASH_LOAD_FAILED_PREFIX",
            STATUS_TRASH_LOAD_FAILED_PREFIX,
            "status_format.rs",
            status_format_source,
        ),
        (
            "STATUS_UNDO_MISSING_SUFFIX",
            STATUS_UNDO_MISSING_SUFFIX,
            "status_format.rs",
            status_format_source,
        ),
        (
            "STATUS_INVALID_CLI_DIR",
            STATUS_INVALID_CLI_DIR,
            "main.rs",
            main_source,
        ),
    ] {
        assert!(
            owner_source.contains(name),
            "{name} must be used in {owner_name}"
        );
        for (file, src) in [("main.rs", main_source), (owner_name, owner_source)] {
            assert!(
                !src.contains(literal),
                "inline literal for {name} must not reappear in {file}"
            );
            assert!(
                !src.contains(&format!("const {name}")),
                "{name} must not be redefined locally in {file}"
            );
        }
    }
    // X09: 移動済みであることを示す陳腐なコメントも削除されていること。
    assert!(!main_source.contains("strings.rs is intentionally out of scope"));
}

#[test]
fn aq06_inline_status_literals_are_routed_through_constants() {
    // AQ06: 残っていた 3 箇所のインライン文言を定数へ集約したので、
    // 呼び出し側のソースにリテラルが戻っていないことを include_str! で固定する。
    let main_source = include_str!("../../main.rs");
    let dialog_controllers_source = include_str!("../../dialog_controllers.rs");
    let actions_source = include_str!("../../actions_controller.rs");
    for (name, literal) in [
        ("STATUS_RENAME_SAVED_PREFIX", STATUS_RENAME_SAVED_PREFIX),
        (
            "STATUS_FOLDER_CREATED_ELSEWHERE_HINT",
            STATUS_FOLDER_CREATED_ELSEWHERE_HINT,
        ),
    ] {
        assert!(
            main_source.contains(name)
                || dialog_controllers_source.contains(name)
                || actions_source.contains(name),
            "{name} must be used in main.rs, dialog_controllers.rs, or actions_controller.rs"
        );
        for src in [main_source, dialog_controllers_source, actions_source] {
            assert!(
                !src.contains(literal),
                "inline literal for {name} must not reappear"
            );
            assert!(
                !src.contains(&format!("const {name}")),
                "{name} must not be redefined locally"
            );
        }
    }
    let settings_ui = include_str!("../../settings_ui/mod.rs");
    assert!(
        settings_ui.contains("STATUS_SETTINGS_DIRTY_HINT"),
        "settings_ui.rs must route through STATUS_SETTINGS_DIRTY_HINT"
    );
    assert!(
        !settings_ui.contains(STATUS_SETTINGS_DIRTY_HINT),
        "dirty hint literal must not be inlined in settings_ui.rs"
    );
}

#[test]
fn rename_validation_errors_are_canonical_and_classified_as_errors() {
    // AJ02: `ops::validate_file_name` の 6 ケースをここで固定する。
    // 各定数が非空で、ops.rs の現行文言と一致することを検証する。
    // テスト自身がリテラルを増やさないよう、期待値は定数から取得し、
    // 「定数定義の 1 回だけ」を source 走査で確認する。
    let strings_source = strings_source();
    for (name, message) in [
        ("STATUS_RENAME_INVALID_EMPTY", STATUS_RENAME_INVALID_EMPTY),
        ("STATUS_RENAME_INVALID_DOT", STATUS_RENAME_INVALID_DOT),
        (
            "STATUS_RENAME_INVALID_SEPARATOR",
            STATUS_RENAME_INVALID_SEPARATOR,
        ),
        ("STATUS_RENAME_INVALID_NUL", STATUS_RENAME_INVALID_NUL),
        (
            "STATUS_RENAME_INVALID_RESERVED_PREFIX",
            STATUS_RENAME_INVALID_RESERVED_PREFIX,
        ),
        ("STATUS_RENAME_INVALID_CHAR", STATUS_RENAME_INVALID_CHAR),
    ] {
        assert!(!message.is_empty(), "{name} must not be empty");
        assert_eq!(
            strings_source.matches(message).count(),
            1,
            "{name} literal must appear only in its constant definition"
        );
    }
    // 予約名だけは動的な名前を連結するため接頭辞の形を取る。
    assert!(STATUS_RENAME_INVALID_RESERVED_PREFIX.ends_with(": "));
    // 6 つの定数はすべて error 分類であり、main.rs のマーカー表に登録済み。
    let palette_source = include_str!("../../palette.rs");
    let error_markers = palette_source
        .split("const STATUS_ERROR_MARKERS: &[&str] = &[")
        .nth(1)
        .expect("STATUS_ERROR_MARKERS must exist")
        .split("\n];")
        .next()
        .expect("marker array must terminate");
    for name in [
        "STATUS_RENAME_INVALID_EMPTY",
        "STATUS_RENAME_INVALID_DOT",
        "STATUS_RENAME_INVALID_SEPARATOR",
        "STATUS_RENAME_INVALID_NUL",
        "STATUS_RENAME_INVALID_RESERVED_PREFIX",
        "STATUS_RENAME_INVALID_CHAR",
    ] {
        assert!(
            error_markers.contains(name),
            "{name} must be registered in STATUS_ERROR_MARKERS"
        );
    }
}

#[test]
fn aj10_help_row_uses_the_canonical_search_history_description() {
    // AJ10: F1 の「検索履歴 / 保存検索」行は共有文言をそのまま使い、
    // キー列を持たない行として settings_ui.rs の例外表にも登録される。
    let (_, rows) = HELP_SECTIONS
        .iter()
        .find(|(title, _)| *title == "表示")
        .expect("表示 section must exist");
    let description = rows
        .iter()
        .find(|(key, _)| *key == "検索履歴 / 保存検索")
        .map(|(_, text)| *text)
        .expect("F1 表示 must list 検索履歴 / 保存検索");
    assert_eq!(description, SEARCH_HISTORY_CHIPS_DESCRIPTION);
    let settings_ui = include_str!("../../settings_ui/tests/mod.rs");
    assert!(
        settings_ui.contains("\"検索履歴 / 保存検索\""),
        "settings_ui.rs HELP_KEY_EXCEPTIONS must register the prose row"
    );
}

#[test]
fn files_column_customization_is_documented_in_f1_and_readme() {
    // R41/AN03: 列の表示 / 非表示と並べ替えが F1・README・設定 UI の
    // 3 箇所で案内されていることを固定する。
    let (_, rows) = HELP_SECTIONS
        .iter()
        .find(|(title, _)| *title == "表示")
        .expect("表示 section must exist");
    let description = rows
        .iter()
        .find(|(key, _)| *key == "一覧の列")
        .map(|(_, text)| *text)
        .expect("F1 表示 must list the 一覧の列 row");
    for token in ["ファイルタブ", "Switch", "↑↓", "行ショートカット"] {
        assert!(
            description.contains(token),
            "F1 files-column row must mention {token}"
        );
    }
    let readme = include_str!("../../../README.md");
    let column_note = readme
        .split("**ファイルタブの「一覧の列」**")
        .nth(1)
        .expect("README must document the 一覧の列 settings section")
        .split("\n**")
        .next()
        .expect("files-column note must terminate");
    for token in ["ファイルタブ", "Switch", "↑ / ↓", "行ショートカット"] {
        assert!(
            column_note.contains(token),
            "README files-column note must mention {token}"
        );
    }
    // AP03 / BN07: 主導線はヘッダドラッグと自動保存。上級者向けの
    // settings.json キーは F1 と README でも共有する（「表示のみ」は撤回）。
    let width_note = COLUMN_WIDTH_SETTINGS_NOTE;
    assert!(
        description.contains(width_note),
        "F1 files-column row must embed the canonical width note: {description}"
    );
    let readme_flat: String = readme
        .lines()
        .map(|line| line.trim().replace('`', ""))
        .collect();
    assert!(
        !width_note.contains("表示のみ"),
        "BN07: drop the stale display-only guidance"
    );
    for token in ["ドラッグ", "自動保存"] {
        assert!(
            width_note.contains(token),
            "canonical width note must mention {token}"
        );
    }
    // app/README.md の列幅節は他担当の所有範囲なので、ここでは共通キーのみ固定する。
    for token in ["settings.json", "column_prefs.widths"] {
        assert!(
            width_note.contains(token) && readme_flat.contains(token),
            "F1 and README must share the column-width token {token}"
        );
    }
    let settings_ui = include_str!("../../settings_ui/tests/mod.rs");
    let exceptions = settings_ui
        .split("const HELP_KEY_EXCEPTIONS: &[&str] = &[")
        .nth(1)
        .expect("settings_ui.rs must define HELP_KEY_EXCEPTIONS")
        .split("];")
        .next()
        .expect("HELP_KEY_EXCEPTIONS must terminate");
    assert!(
        exceptions.contains("\"一覧の列\""),
        "settings_ui.rs HELP_KEY_EXCEPTIONS must register the prose row"
    );
}
