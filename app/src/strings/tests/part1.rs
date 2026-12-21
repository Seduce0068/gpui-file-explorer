// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn help_sections_are_well_formed() {
    assert!(!HELP_SECTIONS.is_empty());
    for (title, entries) in HELP_SECTIONS {
        assert!(!title.is_empty());
        assert!(!entries.is_empty());
        for (key, description) in *entries {
            assert!(!key.is_empty());
            assert!(!description.is_empty());
        }
    }
}

#[test]
fn help_sections_keep_all_expected_areas() {
    let titles: Vec<&str> = HELP_SECTIONS.iter().map(|(title, _)| *title).collect();
    for expected in [
        "ナビゲーション",
        "選択",
        "ファイル操作",
        "表示",
        "タブ・ブックマーク",
        "その他",
    ] {
        assert!(
            titles.contains(&expected),
            "missing help section: {expected}"
        );
    }
}

#[test]
fn help_lists_keymap_shortcut_and_hint() {
    let keymap_entry = HELP_SECTIONS
        .iter()
        .flat_map(|(_, entries)| *entries)
        .find(|(key, _)| *key == "Alt+K");
    assert!(keymap_entry.is_some(), "Alt+K must be listed in F1 help");
    assert!(KEYMAP_INPUT_HINT.contains("open_preview ctrl+shift+p"));
    assert!(KEYMAP_INPUT_HINT.contains("unbind アクション名"));
    assert!(KEYMAP_INPUT_HINT.contains("escape / f1"));
    // V02: `is_reserved_chord` also rejects the bare comma (Ctrl+, is fixed),
    // so the dialog hint must list it alongside escape / f1.
    assert!(KEYMAP_INPUT_HINT.contains(", も Ctrl+, 固定のため予約キー"));
    assert!(
        KEYMAP_INPUT_HINT.contains("open_settings は Ctrl+, 固定で変更できません（unbind も不可）")
    );
}

#[test]
fn help_lists_fuzzy_terminal_and_keymap_shortcuts() {
    let keys: Vec<&str> = HELP_SECTIONS
        .iter()
        .flat_map(|(_, entries)| *entries)
        .map(|(key, _)| *key)
        .collect();
    for expected in ["Ctrl+P", "F4", "Alt+K"] {
        assert!(
            keys.contains(&expected),
            "{expected} must be listed in F1 help"
        );
    }
}

#[test]
fn shared_labels_are_used_in_help_sections() {
    let find = |wanted: &str| {
        HELP_SECTIONS
            .iter()
            .flat_map(|(_, entries)| *entries)
            .find(|(key, _)| *key == wanted)
            .map(|(_, description)| *description)
    };
    assert_eq!(find("Ctrl+P"), Some(FUZZY_JUMP_LABEL));
    assert_eq!(find("Alt+↑ / Backspace"), Some(PARENT_FOLDER_LABEL));
}

#[test]
fn error_recovery_help_is_shared_by_f1_and_readme() {
    // AL05 / r5-err-10: 復帰原則の正規文言が F1 と README で drift しない。
    let row = HELP_SECTIONS
        .iter()
        .flat_map(|(_, rows)| *rows)
        .find(|(key, _)| *key == "エラーが出たら")
        .map(|(_, text)| *text)
        .expect("その他 section must have an error-recovery help row");
    assert_eq!(
        row, ERROR_RECOVERY_HELP,
        "F1 help row must use the canonical recovery guidance"
    );
    // 正規文言が約束する 3 つの導線を F1 側でも固定する。
    for token in ["F5 再読込", "親フォルダへ移動", "名前変更"] {
        assert!(
            ERROR_RECOVERY_HELP.contains(token),
            "canonical guidance must contain {token}"
        );
        assert!(row.contains(token), "F1 row must contain {token}");
    }
    let readme = include_str!("../../../README.md");
    assert!(
        readme.contains(ERROR_RECOVERY_HELP),
        "README must quote the canonical recovery guidance"
    );
    // R41/AN01: README 全体のトークン検索ではなく、`## エラーが出たら` 節の
    // 表だけを検査する。各「表示される文言」セルが strings.rs の正規定数
    // （または動的接頭辞の前方一致部分）と一致することを固定する。
    let error_section = readme
        .split("## エラーが出たら")
        .nth(1)
        .expect("README must have the error-recovery section")
        .split("\n## ")
        .next()
        .expect("error-recovery section must terminate");
    let rows = error_section
        .lines()
        .filter(|line| line.trim_start().starts_with('|'))
        .skip(2) // 見出し行と区切り行
        .filter_map(|line| {
            let mut cells = line
                .split('|')
                .skip(1)
                .map(|cell| cell.trim().replace('`', ""));
            Some((cells.next()?, cells.next()?))
        })
        .collect::<Vec<_>>();
    let terminal_hint_head = STATUS_TERMINAL_DISABLED_HINT
        .split_once("です")
        .map_or(STATUS_TERMINAL_DISABLED_HINT, |(head, _)| head);
    let expected_messages = [
        ("STATUS_ACCESS_DENIED", STATUS_ACCESS_DENIED.to_string()),
        (
            "STATUS_RENAME_EXISTS_PREFIX",
            format!("{STATUS_RENAME_EXISTS_PREFIX}..."),
        ),
        (
            "STATUS_RESCAN_FAILED",
            STATUS_RESCAN_FAILED
                .split_once('（')
                .map_or(STATUS_RESCAN_FAILED, |(head, _)| head)
                .to_string(),
        ),
        (
            "terminal_disabled_status() prefix",
            format!("ターミナルを{STATUS_CANNOT_OPEN_SUFFIX}{terminal_hint_head}"),
        ),
    ];
    assert_eq!(
        rows.len(),
        expected_messages.len(),
        "README error table must have exactly one row per canonical message"
    );
    for (name, message) in &expected_messages {
        assert!(
            rows.iter().any(|(shown, _)| shown == message),
            "README error table must show the canonical message from {name}: {message}"
        );
    }
    for (shown, _) in &rows {
        assert!(
            expected_messages
                .iter()
                .any(|(_, message)| message == shown),
            "README error table has a message not backed by a canonical string: {shown}"
        );
    }
    // AM03: 「次の操作」列のキー導線も回帰対象にする。文言全体の一致は
    // 要求せず、キートークン（F5 / 親フォルダ / F2 / Ctrl+,）の存在を
    // エラー回復テーブル内で固定する。
    let actions = rows
        .iter()
        .map(|(_, action)| action.as_str())
        .collect::<String>();
    for token in ["F5", "親フォルダ", "F2", "Ctrl+,"] {
        assert!(
            actions.contains(token),
            "README error table must carry the recovery key {token}"
        );
    }
}

#[test]
fn help_lists_keyboard_accessibility_shortcuts() {
    let keys: Vec<&str> = HELP_SECTIONS
        .iter()
        .flat_map(|(_, entries)| *entries)
        .map(|(key, _)| *key)
        .collect();
    for expected in [
        "Ctrl+Shift+L",
        "Ctrl+Space",
        "Ctrl+Shift+C",
        "設定ダイアログの行ショートカット",
    ] {
        assert!(
            keys.contains(&expected),
            "{expected} must be listed in F1 help"
        );
    }
    let row_hint = HELP_SECTIONS
        .iter()
        .flat_map(|(_, entries)| *entries)
        .find(|(key, _)| *key == "設定ダイアログの行ショートカット")
        .map(|(_, text)| *text)
        .expect("row shortcut help entry exists");
    for token in [
        "t=配色",
        "v=既定のビュー",
        "h=隠しファイル",
        "b=画像サムネイル",
    ] {
        assert!(row_hint.contains(token), "row hint must mention {token}");
    }
}

#[test]
fn help_lists_settings_dialog_keys() {
    let entries: Vec<(&str, &str)> = HELP_SECTIONS
        .iter()
        .flat_map(|(_, entries)| *entries)
        .copied()
        .collect();
    let find = |wanted: &str| {
        entries
            .iter()
            .find(|(key, _)| *key == wanted)
            .map(|(_, description)| *description)
    };
    let dialog = find("設定ダイアログ").expect("settings dialog keys must be in F1 help");
    assert!(
        dialog.contains("Enter") && dialog.contains("保存"),
        "{dialog}"
    );
    // AF10: Esc の説明は設定ダイアログ専用の正規文言へ統一されたため、
    // 「キャンセル」という固定語ではなく SETTINGS_ESCAPE_HINT で検証する。
    assert!(
        dialog.contains("Esc") && dialog.contains(SETTINGS_ESCAPE_HINT),
        "{dialog}"
    );
    assert!(dialog.contains("検索"), "{dialog}");
    // R07: the dialog search covers key names too, not just setting labels.
    assert!(dialog.contains("キー名でも検索可"), "{dialog}");
    // R11 / AD05: Esc cancellation warns when unsaved changes would be
    // discarded. The warning is now spelled out by the canonical macro in
    // exactly one place; the old double-published wording must be gone.
    assert!(
        !dialog.contains(UNSAVED_CHANGES_DISCARD_NOTE),
        "F1 no longer carries the discard note: {dialog}"
    );
    assert!(!dialog.contains("破棄され通知されます"), "{dialog}");
    let tabs = find("設定ダイアログのタブ").expect("settings tab keys must be in F1 help");
    assert!(tabs.contains("Ctrl+Tab"), "{tabs}");
    assert!(tabs.contains("Ctrl+Shift+Tab"), "{tabs}");
    let direct_tabs = find("設定ダイアログのタブ（直接）")
        .expect("Alt+digit settings tab keys must be in F1 help");
    assert!(direct_tabs.contains("Alt+1〜5"), "{direct_tabs}");
    let sort = find("設定ダイアログの並び順").expect("Alt+S settings sort key must be in F1 help");
    assert!(sort.contains("Alt+S"), "{sort}");
    let focus = find("設定ダイアログの操作")
        .expect("settings dialog focus-cycling keys must be in F1 help");
    assert!(focus.contains("Tab / Shift+Tab"), "{focus}");
    assert!(
        focus.contains("検索欄") && focus.contains("フォーカス移動"),
        "{focus}"
    );
}

#[test]
fn help_settings_dialog_note_explains_f1_block_and_footer_legend() {
    // Q06: F1 is swallowed while the settings dialog owns the keyboard, so
    // the help entry itself must say so and point at the footer legend that
    // substitutes for the overlay.
    let dialog = HELP_SECTIONS
        .iter()
        .flat_map(|(_, entries)| *entries)
        .find(|(key, _)| *key == "設定ダイアログ")
        .map(|(_, description)| *description)
        .expect("settings dialog keys must be in F1 help");
    for token in ["F1", "無効", "凡例"] {
        assert!(dialog.contains(token), "settings dialog note: {dialog}");
    }
}

#[test]
fn help_lists_navigation_restore_and_trash_notes() {
    let entries: Vec<(&str, &str)> = HELP_SECTIONS
        .iter()
        .flat_map(|(_, entries)| *entries)
        .copied()
        .collect();
    let find = |wanted: &str| {
        entries
            .iter()
            .find(|(key, _)| *key == wanted)
            .map(|(_, description)| *description)
    };
    assert_eq!(find("↑ / ↓"), Some("選択項目を上下に移動"));
    assert_eq!(
        find("R / Ctrl+Enter"),
        Some("選択項目を元の場所へ復元（ゴミ箱ビュー）")
    );
    let trash_note = find("ゴミ箱ビュー").expect("trash note must be listed");
    assert!(trash_note.contains("Enter / R"));
    assert!(trash_note.contains("Delete"));
    assert!(trash_note.contains("完全削除しません"));
}

#[test]
fn empty_state_hints_name_every_filter_and_recovery_key() {
    // P05: 空状態でも「どの条件を変えるか」と「どうやって戻るか」を
    // ユーザーに示さなければならない（EMPTY_DIRECTORY は従来からキーを列挙）。
    let (_, search) = EMPTY_SEARCH;
    for token in ["検索語", "Enter", "Esc で閉じる"] {
        assert!(search.contains(token), "search hint: {search}");
    }
    // Z01: Ctrl+F is dead in the Search view (no `f` in the key allowlist
    // and no OpenSearch in the action allowlist), so it must not be offered.
    assert!(!search.contains("Ctrl+F"), "search hint: {search}");

    let (_, filtered) = EMPTY_FILTERED;
    for token in ["種別", "拡張子", "名前（Ctrl+Shift+F）"] {
        assert!(filtered.contains(token), "filtered hint: {filtered}");
    }

    let (_, directory) = EMPTY_DIRECTORY;
    for token in ["Ctrl+Shift+N", "Ctrl+V"] {
        assert!(directory.contains(token), "directory hint: {directory}");
    }

    // Q07: every empty state must also say how to get back. The trash and
    // load-error overlays are no exception — name their recovery keys.
    let (_, trash) = EMPTY_TRASH;
    // AE05: 空状態の復帰導線は正規の TRASH_EXIT_HINT を埋め込む。
    for token in ["Alt+←", "Backspace", "一覧へ戻る"] {
        assert!(trash.contains(token), "trash hint: {trash}");
    }
    assert!(trash.ends_with(TRASH_EXIT_HINT), "trash hint: {trash}");
    assert!(!trash.contains("前の場所へ"), "stale trash hint: {trash}");
    for token in ["F5", "Ctrl+L"] {
        assert!(
            LOAD_ERROR_HINT.contains(token),
            "load error hint: {LOAD_ERROR_HINT}"
        );
    }

    // T13: the hidden-files-only empty state also has to name the key that
    // recovers the hidden entries. The count is rendered, not a literal in
    // the template, so check both the template and one rendered instance.
    for token in ["Ctrl+H", "で表示"] {
        assert!(
            EMPTY_HIDDEN_ONLY.contains(token),
            "hidden-only hint: {EMPTY_HIDDEN_ONLY}"
        );
    }
    let hidden_only = empty_hidden_only(3);
    assert!(
        hidden_only.contains("3 件"),
        "hidden-only hint: {hidden_only}"
    );
    assert!(
        hidden_only.contains("Ctrl+H"),
        "hidden-only hint: {hidden_only}"
    );
    // V13: in Trash the same chord is rejected, so the hint must give the
    // exit route instead of offering Ctrl+H unconditionally.
    let trash_only = empty_hidden_only_trash(3);
    assert_eq!(
        trash_only,
        "隠しファイル 3 件が非表示です（ゴミ箱を出て Ctrl+H で表示）"
    );
    assert!(trash_only.contains("ゴミ箱を出て Ctrl+H"));
    assert!(!trash_only.contains("（Ctrl+H で表示）"));
    assert_ne!(trash_only, hidden_only);
}

#[test]
fn trash_no_hidden_hint_matches_the_empty_state_exit_route() {
    // AB11: ゴミ箱ビューで Ctrl+H が拒否される通知にも、空状態
    // (EMPTY_HIDDEN_ONLY_TRASH) と同じ「ゴミ箱を出て … Ctrl+H」の復帰導線を
    // 載せる。片方だけに導線があると漂移するので両方を同期検証する。
    assert_eq!(
        STATUS_TRASH_NO_HIDDEN,
        "ゴミ箱ビューでは隠しファイルの切替はできません（ゴミ箱を出てから Ctrl+H）"
    );
    for token in ["ゴミ箱を出て", "Ctrl+H"] {
        assert!(
            STATUS_TRASH_NO_HIDDEN.contains(token),
            "trash refusal hint: {STATUS_TRASH_NO_HIDDEN}"
        );
        assert!(
            EMPTY_HIDDEN_ONLY_TRASH.contains(token),
            "trash empty-state hint: {EMPTY_HIDDEN_ONLY_TRASH}"
        );
    }
    assert!(STATUS_TRASH_NO_HIDDEN.ends_with('）'));
}

#[test]
fn canonical_words_are_not_english() {
    for word in [
        LABEL_CANCEL,
        KIND_FOLDER,
        KIND_LINK,
        KIND_NONE,
        AGE_FUTURE,
        AGE_JUST_NOW,
        AGE_MINUTES_SUFFIX,
        AGE_HOURS_SUFFIX,
        AGE_DAYS_SUFFIX,
        AGE_YEARS_SUFFIX,
    ] {
        assert!(!word.is_empty());
        assert!(
            !word.chars().any(|c| c.is_ascii_alphabetic()),
            "canonical word must not contain English letters: {word}"
        );
    }
}

#[test]
fn sort_and_case_contract_is_explicit() {
    // Natural, case-insensitive primary order with a deterministic
    // case-sensitive tie-break (`model::compare_names`).
    assert_eq!(compare_names("alpha", "Zebra"), Ordering::Less);
    assert_eq!(compare_names("file2", "file10"), Ordering::Less);
    assert_eq!(compare_names("ABC", "abc"), Ordering::Less);
    assert_eq!(compare_names("abc", "ABC"), Ordering::Greater);

    // Japanese names follow Unicode scalar order, NOT gojūon
    // (U+3042 'あ' < U+30A2 'ア' < U+4E00 '一').
    assert_eq!(compare_names("あ", "ア"), Ordering::Less);
    assert_eq!(compare_names("ア", "一"), Ordering::Less);

    // `to_lowercase()` is not full case folding and no NFC normalization
    // is applied: these pairs must not collapse into equality.
    assert_ne!(compare_names("ß", "ss"), Ordering::Equal);
}

#[test]
fn kind_words_match_call_sites() {
    assert_eq!(
        crate::model::kind_label(&entry("dir", true, false)),
        KIND_FOLDER
    );
    assert_eq!(
        crate::model::kind_label(&entry("link", false, true)),
        KIND_LINK
    );
    assert_eq!(
        crate::model::kind_label(&entry("README", false, false)),
        KIND_NONE
    );
}

#[test]
fn formatting_words_match_call_sites() {
    use std::time::{Duration, SystemTime};

    let age =
        |secs: u64| crate::model::human_age(Some(SystemTime::now() - Duration::from_secs(secs)));
    assert_eq!(crate::model::human_age(None), VALUE_UNKNOWN);
    assert_eq!(crate::model::human_datetime(None), VALUE_UNKNOWN);
    assert_eq!(age(1), AGE_JUST_NOW);
    assert_eq!(age(120), format!("2{AGE_MINUTES_SUFFIX}"));
    assert_eq!(age(7200), format!("2{AGE_HOURS_SUFFIX}"));
    assert_eq!(age(172_800), format!("2{AGE_DAYS_SUFFIX}"));
    assert_eq!(age(86_400 * 730), format!("2{AGE_YEARS_SUFFIX}"));
    assert_eq!(
        crate::model::human_age(Some(SystemTime::now() + Duration::from_secs(3600))),
        AGE_FUTURE
    );
}

#[test]
fn status_message_constants_are_nonempty() {
    // Every `pub const STATUS_*` string in this module belongs here except
    // `STATUS_PRIORITY` (a label slice with its own test below). A single
    // explicit inventory keeps the F6-36 non-empty check from silently
    // skipping a newly added message (J02).
    for message in [
        STATUS_CHANGED,
        STATUS_SEARCH_STALE,
        STATUS_TABS_ONLY_DIRECTORY,
        STATUS_BOOKMARKS_ONLY_DIRECTORY,
        STATUS_PREVIEW_ONLY_DIRECTORY,
        STATUS_LOCATION_ONLY_DIRECTORY,
        STATUS_FUZZY_JUMP_ONLY_DIRECTORY,
        STATUS_PROPERTIES_ONLY_DIRECTORY,
        STATUS_SEARCH_ONLY_DIRECTORY,
        STATUS_LAST_TAB,
        STATUS_TAB_MOVED_LEFT,
        STATUS_TAB_MOVED_RIGHT,
        STATUS_TRASH_NO_COPY,
        STATUS_TRASH_NO_CUT,
        STATUS_TRASH_NO_PASTE,
        STATUS_TRASH_NO_RENAME,
        STATUS_TRASH_NO_PURGE,
        STATUS_CANCELLING,
        STATUS_NO_CLIPBOARD,
        STATUS_OP_RUNNING,
        STATUS_DROP_ONLY_DIRECTORY,
        STATUS_DROP_NO_DESTINATION,
        STATUS_DROP_SAME_DIRECTORY,
        STATUS_DROP_NOT_FOUND,
        STATUS_DROP_EMPTY,
        STATUS_SPECIAL_FILE_NO_COPY,
        STATUS_SAME_DIRECTORY_NO_MOVE,
        STATUS_FOLDER_NO_PREVIEW,
        STATUS_SYMLINK_NO_PREVIEW,
        STATUS_BOOKMARK_NOT_PERSISTABLE,
        STATUS_RENAME_NO_PARENT,
        STATUS_RENAME_EXISTS_PREFIX,
        STATUS_TRASH_NO_TERMINAL_PREFIX,
        STATUS_FILE_NO_NEW_TAB_PREFIX,
        STATUS_TRASH_LOADING,
        STATUS_FOLDER_CREATING,
        STATUS_NEW_FOLDER_ONLY_DIRECTORY,
        STATUS_TARGET_GONE,
        STATUS_PATH_GONE,
        STATUS_PLACE_GONE_HINT,
        STATUS_NOT_DIRECTORY,
        STATUS_UNDO_FAILED,
        STATUS_REDO_NO_TARGET,
        STATUS_ERROR_PREFIX,
        STATUS_PARTIAL_FAILURE_SUFFIX,
        STATUS_OP_FAILED_SUFFIX,
        STATUS_CANNOT_OPEN_SUFFIX,
        STATUS_SKIPPED_PREFIX,
        STATUS_SKIPPED_SUFFIX,
        STATUS_SKIP_REASON_MISSING,
        STATUS_SKIP_REASON_SPECIAL,
        // AB03: 混在ケースで使う同フォルダの理由も在庫に登録する。
        STATUS_SKIP_REASON_SAME_DIRECTORY,
        STATUS_CANCELLED,
        STATUS_CANCEL_HINT,
        STATUS_TRANSFER_VERIFY_SUFFIX,
        STATUS_INVALID_CLI_DIR,
        STATUS_NO_SELECTION,
        STATUS_OP_IN_PROGRESS_SUFFIX,
        STATUS_RESCAN_FAILED,
        STATUS_WATCH_PREFIX,
        STATUS_WATCH_PARTIAL,
        STATUS_WATCH_DISABLED,
        STATUS_WATCH_INIT_FAILED,
        STATUS_WATCH_COUNT_SUFFIX,
        STATUS_TRASH_NO_AUTO_REFRESH,
        STATUS_OPENED_DEFAULT_SUFFIX,
        STATUS_REVEALED_PREFIX,
        STATUS_KEYMAP_NO_UNBIND_PREFIX,
        STATUS_KEYMAP_NO_UNBIND_HINT,
        STATUS_KEYMAP_FORMAT_INVALID,
        STATUS_KEYMAP_LIMIT_PREFIX,
        STATUS_KEYMAP_LIMIT_SUFFIX,
        STATUS_KEYMAP_INVALID_PREFIX,
        STATUS_MAX_TABS_PREFIX,
        STATUS_MAX_TABS_SUFFIX,
        STATUS_SETTINGS_SAVE_FAILED,
        STATUS_SETTINGS_SAVE_TOO_LARGE,
        STATUS_SETTINGS_SAVE_LOCKED,
        STATUS_SETTINGS_SAVE_CHANGED_ON_DISK,
        STATUS_SETTINGS_READ_ONLY,
        STATUS_SETTINGS_READ_ONLY_HINT,
        STATUS_SETTINGS_RESET_PREFIX,
        STATUS_SETTINGS_DISCARDED,
        // AG06: 保存成功も在庫に登録し、空文字列や登録漏れを検出する。
        STATUS_SETTINGS_SAVED,
        STATUS_SETTINGS_UNSAVED_HINT,
        STATUS_TAB_RESTORED,
        STATUS_TAB_RESTORE_EMPTY,
        STATUS_FOLDER_CREATED,
        ERR_FOLDER_CREATE,
        STATUS_PATH_COPIED,
        STATUS_MISSING_COUNT_SUFFIX,
        STATUS_NOT_FOUND_SUFFIX,
        // AR15: core::error 由来の失敗フラグメント。
        STATUS_CORE_NOT_FOUND_PREFIX,
        STATUS_CORE_UNSUPPORTED_PREFIX,
        STATUS_CORE_IO_FAILED,
        STATUS_CORE_UNKNOWN_ERROR,
        // AV08: 残りの core::error 失敗フラグメント。
        STATUS_CORE_IS_A_DIRECTORY,
        STATUS_CORE_READ_ONLY_FS,
        STATUS_CORE_STORAGE_FULL,
        STATUS_CORE_INVALID_TARGET_PREFIX,
        STATUS_UNDO_EMPTY,
        STATUS_UNDO_HISTORY_HINT,
        STATUS_UNDO_EXISTS_SUFFIX,
        STATUS_UNDO_MISSING_SUFFIX,
        STATUS_REDO_EMPTY,
        STATUS_REDO_FAILED,
        STATUS_RENAME_FAILED,
        STATUS_TARGET_MISSING,
        STATUS_TRASH_ALL_FAILED,
        STATUS_TRASH_NO_HIDDEN,
        STATUS_TRASH_NO_SORT,
        STATUS_TRASH_PARTIAL_FAILED,
        STATUS_RESTORE_FAILED,
        STATUS_TRASH_MISSING_REASON,
        STATUS_RESTORE_EMPTY,
        STATUS_SEARCH_EMPTY_QUERY,
        STATUS_SEARCH_NOT_OPEN,
        STATUS_SEARCH_PROMPT,
        STATUS_THEME_CHANGED_PREFIX,
        // R02〜R05: strings.rs へ集約した拒否・失敗文言。
        STATUS_ACCESS_DENIED,
        STATUS_TERMINAL_START_PREFIX,
        STATUS_TERMINAL_COMMAND_INVALID,
        // AG04: 無効化の完了通知も在庫に登録する。
        STATUS_TERMINAL_COMMAND_DISABLED,
        STATUS_TERMINAL_DISABLED_HINT,
        STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX,
        STATUS_SAVED_SEARCH_INVALID_INPUT,
        STATUS_SAVED_SEARCH_CAP_HINT,
        STATUS_SAVED_SEARCH_NAME_REQUIRED,
        STATUS_SAVED_SEARCH_QUERY_REQUIRED,
        STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX,
        STATUS_BOOKMARK_LABEL_REASON_INVALID_PATH,
        STATUS_BOOKMARK_LABEL_REASON_INVALID_LABEL,
        STATUS_BOOKMARK_LABEL_REASON_TOO_LONG,
        STATUS_BOOKMARK_LABEL_REASON_NUL,
        STATUS_BOOKMARK_LABEL_REASON_LIMIT,
        // X03 / X04: 呼び出し側の format! に残っていた接頭辞も一元化した。
        STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX,
        STATUS_TRASH_LOAD_FAILED_PREFIX,
        // AJ02: F2 名前変更の検証エラー 6 ケース。
        STATUS_RENAME_INVALID_EMPTY,
        STATUS_RENAME_INVALID_DOT,
        STATUS_RENAME_INVALID_SEPARATOR,
        STATUS_RENAME_INVALID_NUL,
        STATUS_RENAME_INVALID_RESERVED_PREFIX,
        STATUS_RENAME_INVALID_CHAR,
    ] {
        assert!(!message.is_empty(), "status message must not be empty");
    }
}

#[test]
fn trash_no_sort_shares_the_exit_trash_recovery_wording() {
    // AE07: ゴミ箱ビューの他の拒否通知と同じ「ゴミ箱を出て」導線を
    // 並び替え拒否にも載せる。片方だけ drift すると回帰を検知する。
    for message in [
        STATUS_TRASH_NO_SORT,
        STATUS_TRASH_NO_HIDDEN,
        EMPTY_HIDDEN_ONLY_TRASH,
    ] {
        assert!(
            message.contains("ゴミ箱を出て"),
            "trash refusal must show the exit route: {message}"
        );
    }
}
