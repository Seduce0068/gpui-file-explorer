// SPDX-License-Identifier: AGPL-3.0-or-later
//! Core string constants, status wording, and source-guard tests.

use super::*;
use crate::model::compare_names;
use std::cmp::Ordering;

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
    let readme = include_str!("../../README.md");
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

fn entry(name: &str, is_dir: bool, is_symlink: bool) -> crate::model::Entry {
    crate::model::Entry {
        name: name.into(),
        name_text: name.into(),
        sort_key: name.to_lowercase(),
        path: std::path::PathBuf::from(name),
        is_dir,
        is_file: false,
        is_symlink,
        size: 0,
        modified: None,
    }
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

#[test]
fn refusal_statuses_have_a_documented_colour_class() {
    // L06: 「操作を行わなかった / できなかった」を表す STATUS_* は成功 green
    // ではなく warning(amber) / error(red) に分類する。表示側の
    // STATUS_WARNING_MARKERS / STATUS_ERROR_MARKERS は main.rs（別担当）が
    // 管理するため、ここでは定数名→分類の正規一覧を持ち、登録漏れや
    // 文言変更を検出できるようにする。
    // 色の適用自体は main.rs の status_color が行う（このテストは分類表のみ検証）。
    let documented: &[(&str, &str, &str)] = &[
        // 既に main.rs の warning markers に登録済みの拒否通知。
        ("STATUS_NO_SELECTION", STATUS_NO_SELECTION, "warning"),
        ("STATUS_NO_CLIPBOARD", STATUS_NO_CLIPBOARD, "warning"),
        (
            "STATUS_DROP_NO_DESTINATION",
            STATUS_DROP_NO_DESTINATION,
            "warning",
        ),
        ("STATUS_REDO_NO_TARGET", STATUS_REDO_NO_TARGET, "warning"),
        ("STATUS_TRASH_NO_COPY", STATUS_TRASH_NO_COPY, "warning"),
        ("STATUS_TRASH_NO_CUT", STATUS_TRASH_NO_CUT, "warning"),
        ("STATUS_TRASH_NO_PASTE", STATUS_TRASH_NO_PASTE, "warning"),
        ("STATUS_TRASH_NO_RENAME", STATUS_TRASH_NO_RENAME, "warning"),
        ("STATUS_TRASH_NO_PURGE", STATUS_TRASH_NO_PURGE, "warning"),
        ("STATUS_TRASH_NO_HIDDEN", STATUS_TRASH_NO_HIDDEN, "warning"),
        ("STATUS_TRASH_NO_SORT", STATUS_TRASH_NO_SORT, "warning"),
        // AE04: これら3つは main.rs の warning マーカーに登録済みだったが
        // 分類表に欠けていた（Y01 の逆方向チェックが無かったため）。
        // 鮮度警告 / キャンセル完了 / 読み取り専用通知で拒否語の形を取ら
        // ないため、拒否語チェックは AMBER_STATUS_NOTICES で明示除外する。
        ("STATUS_SEARCH_STALE", STATUS_SEARCH_STALE, "warning"),
        ("STATUS_CANCELLED", STATUS_CANCELLED, "warning"),
        (
            "STATUS_SETTINGS_READ_ONLY",
            STATUS_SETTINGS_READ_ONLY,
            "warning",
        ),
        (
            "STATUS_SETTINGS_RESET_PREFIX",
            STATUS_SETTINGS_RESET_PREFIX,
            "warning",
        ),
        (
            "STATUS_KEYMAP_NO_UNBIND_PREFIX",
            STATUS_KEYMAP_NO_UNBIND_PREFIX,
            "warning",
        ),
        // AJ02: F2 名前変更の入力検証エラーも concrete failure(red)。
        (
            "STATUS_RENAME_INVALID_EMPTY",
            STATUS_RENAME_INVALID_EMPTY,
            "error",
        ),
        (
            "STATUS_RENAME_INVALID_DOT",
            STATUS_RENAME_INVALID_DOT,
            "error",
        ),
        (
            "STATUS_RENAME_INVALID_SEPARATOR",
            STATUS_RENAME_INVALID_SEPARATOR,
            "error",
        ),
        (
            "STATUS_RENAME_INVALID_NUL",
            STATUS_RENAME_INVALID_NUL,
            "error",
        ),
        (
            "STATUS_RENAME_INVALID_RESERVED_PREFIX",
            STATUS_RENAME_INVALID_RESERVED_PREFIX,
            "error",
        ),
        (
            "STATUS_RENAME_INVALID_CHAR",
            STATUS_RENAME_INVALID_CHAR,
            "error",
        ),
        // AP01: 入力検証／拒否の定数 6 種は呼び出し側が STATUS_ERROR_PREFIX を
        // 付けていたため分類表から漏れていた。prefix に依存しないよう
        // concrete failure(error) として明示的に登録する。
        (
            "STATUS_KEYMAP_FORMAT_INVALID",
            STATUS_KEYMAP_FORMAT_INVALID,
            "error",
        ),
        (
            "STATUS_KEYMAP_LIMIT_PREFIX",
            STATUS_KEYMAP_LIMIT_PREFIX,
            "error",
        ),
        (
            "STATUS_KEYMAP_INVALID_PREFIX",
            STATUS_KEYMAP_INVALID_PREFIX,
            "error",
        ),
        (
            "STATUS_TERMINAL_COMMAND_INVALID",
            STATUS_TERMINAL_COMMAND_INVALID,
            "error",
        ),
        (
            "STATUS_SAVED_SEARCH_NAME_REQUIRED",
            STATUS_SAVED_SEARCH_NAME_REQUIRED,
            "error",
        ),
        (
            "STATUS_SAVED_SEARCH_QUERY_REQUIRED",
            STATUS_SAVED_SEARCH_QUERY_REQUIRED,
            "error",
        ),
        // 既に error markers に登録済みの concrete failure。
        ("STATUS_UNDO_FAILED", STATUS_UNDO_FAILED, "error"),
        ("STATUS_REDO_FAILED", STATUS_REDO_FAILED, "error"),
        ("STATUS_RENAME_FAILED", STATUS_RENAME_FAILED, "error"),
        // AM01: set_rename_error がステータスへミラーする同期検証エラーも
        // concrete failure(red)。登録漏れだと前回の成功 green が残る。
        ("STATUS_RENAME_NO_PARENT", STATUS_RENAME_NO_PARENT, "error"),
        (
            "STATUS_RENAME_EXISTS_PREFIX",
            STATUS_RENAME_EXISTS_PREFIX,
            "error",
        ),
        ("STATUS_TARGET_GONE", STATUS_TARGET_GONE, "error"),
        // T10: 汎用の「対象が存在しません」も main.rs の error マーカーに
        // 登録済み（C_RED）なので、色分類表にも明示的に載せる。
        ("STATUS_PATH_GONE", STATUS_PATH_GONE, "error"),
        ("STATUS_TARGET_MISSING", STATUS_TARGET_MISSING, "error"),
        ("STATUS_DROP_NOT_FOUND", STATUS_DROP_NOT_FOUND, "error"),
        ("STATUS_NOT_DIRECTORY", STATUS_NOT_DIRECTORY, "error"),
        // W06: 再スキャン失敗も concrete failure（main.rs の
        // STATUS_ERROR_MARKERS に登録済み）なので error(red) と明記する。
        ("STATUS_RESCAN_FAILED", STATUS_RESCAN_FAILED, "error"),
        (
            "STATUS_SETTINGS_SAVE_FAILED",
            STATUS_SETTINGS_SAVE_FAILED,
            "error",
        ),
        (
            "STATUS_SETTINGS_SAVE_TOO_LARGE",
            STATUS_SETTINGS_SAVE_TOO_LARGE,
            "error",
        ),
        (
            "STATUS_SETTINGS_SAVE_LOCKED",
            STATUS_SETTINGS_SAVE_LOCKED,
            "error",
        ),
        (
            "STATUS_SETTINGS_SAVE_CHANGED_ON_DISK",
            STATUS_SETTINGS_SAVE_CHANGED_ON_DISK,
            "error",
        ),
        ("STATUS_TRASH_ALL_FAILED", STATUS_TRASH_ALL_FAILED, "error"),
        ("STATUS_RESTORE_FAILED", STATUS_RESTORE_FAILED, "error"),
        // X09: 起動ディレクトリの拒否も concrete failure。呼び出し側は
        // STATUS_ERROR_PREFIX を付与し、warning の「開けません」に負けないようにする。
        ("STATUS_INVALID_CLI_DIR", STATUS_INVALID_CLI_DIR, "error"),
        // R02: OS によるアクセス拒否は concrete failure なので error(red)。
        ("STATUS_ACCESS_DENIED", STATUS_ACCESS_DENIED, "error"),
        // R04 / R05: 動的な値を連結する失敗接頭辞も error(red)。
        (
            "STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX",
            STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX,
            "error",
        ),
        (
            "STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX",
            STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX,
            "error",
        ),
        // X03 / X04: 以前 main.rs の format! に埋め込まれていた接頭辞も
        // concrete failure として明示的に分類する。
        (
            "STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX",
            STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX,
            "error",
        ),
        (
            "STATUS_TRASH_LOAD_FAILED_PREFIX",
            STATUS_TRASH_LOAD_FAILED_PREFIX,
            "error",
        ),
        // Q02: P08 の「できません」拒否は STATUS_OP_FAILED_SUFFIX と同じ
        // 文言を含むため error(red)。main.rs の error マーカーにも明示登録済み。
        (
            "STATUS_SPECIAL_FILE_NO_COPY",
            STATUS_SPECIAL_FILE_NO_COPY,
            "error",
        ),
        (
            "STATUS_FOLDER_NO_PREVIEW",
            STATUS_FOLDER_NO_PREVIEW,
            "error",
        ),
        (
            "STATUS_SYMLINK_NO_PREVIEW",
            STATUS_SYMLINK_NO_PREVIEW,
            "error",
        ),
        // Q03: ブックマーク拒否は「できません」を含むが、より具体的な
        // 拒否通知として warning(amber) に分類する（main.rs 登録済み）。
        (
            "STATUS_BOOKMARK_NOT_PERSISTABLE",
            STATUS_BOOKMARK_NOT_PERSISTABLE,
            "warning",
        ),
        // 動的な値を連結する接尾も、単体で concrete failure として分類する。
        (
            "STATUS_MISSING_COUNT_SUFFIX",
            STATUS_MISSING_COUNT_SUFFIX,
            "error",
        ),
        ("STATUS_NOT_FOUND_SUFFIX", STATUS_NOT_FOUND_SUFFIX, "error"),
        // AR15: core::error::AppError の失敗フラグメントも concrete failure。
        // これらが未登録だと、prefix を付けずに status へ入った場合に
        // success green に落ちていた。
        (
            "STATUS_CORE_NOT_FOUND_PREFIX",
            STATUS_CORE_NOT_FOUND_PREFIX,
            "error",
        ),
        (
            "STATUS_CORE_UNSUPPORTED_PREFIX",
            STATUS_CORE_UNSUPPORTED_PREFIX,
            "error",
        ),
        ("STATUS_CORE_IO_FAILED", STATUS_CORE_IO_FAILED, "error"),
        (
            "STATUS_CORE_UNKNOWN_ERROR",
            STATUS_CORE_UNKNOWN_ERROR,
            "error",
        ),
        // AV08: these remaining core failure fragments were absent from
        // both the marker table and this class table, so an unprefixed
        // status carrying one of them could fall through to success green.
        (
            "STATUS_CORE_IS_A_DIRECTORY",
            STATUS_CORE_IS_A_DIRECTORY,
            "error",
        ),
        (
            "STATUS_CORE_READ_ONLY_FS",
            STATUS_CORE_READ_ONLY_FS,
            "error",
        ),
        (
            "STATUS_CORE_STORAGE_FULL",
            STATUS_CORE_STORAGE_FULL,
            "error",
        ),
        (
            "STATUS_CORE_INVALID_TARGET_PREFIX",
            STATUS_CORE_INVALID_TARGET_PREFIX,
            "error",
        ),
        // X08: Undo の存在しない対象も concrete failure（接尾辞を共有）。
        (
            "STATUS_UNDO_MISSING_SUFFIX",
            STATUS_UNDO_MISSING_SUFFIX,
            "error",
        ),
        // AS03: 対称の「既に存在します」側も concrete failure。以前は
        // main.rs のマーカー表に欠けていたため、分類表と実際の色判定が
        // 乖離していた。error として明記し main.rs にも登録する。
        (
            "STATUS_UNDO_EXISTS_SUFFIX",
            STATUS_UNDO_EXISTS_SUFFIX,
            "error",
        ),
        // L06: 未登録のため green で表示される定数。main.rs の
        // STATUS_WARNING_MARKERS に追加すべき正規一覧（下の配列と同期）。
        (
            "STATUS_TABS_ONLY_DIRECTORY",
            STATUS_TABS_ONLY_DIRECTORY,
            "warning",
        ),
        (
            "STATUS_BOOKMARKS_ONLY_DIRECTORY",
            STATUS_BOOKMARKS_ONLY_DIRECTORY,
            "warning",
        ),
        ("STATUS_LAST_TAB", STATUS_LAST_TAB, "warning"),
        (
            "STATUS_DROP_ONLY_DIRECTORY",
            STATUS_DROP_ONLY_DIRECTORY,
            "warning",
        ),
        ("STATUS_DROP_EMPTY", STATUS_DROP_EMPTY, "warning"),
        (
            "STATUS_TAB_RESTORE_EMPTY",
            STATUS_TAB_RESTORE_EMPTY,
            "warning",
        ),
        ("STATUS_UNDO_EMPTY", STATUS_UNDO_EMPTY, "warning"),
        ("STATUS_REDO_EMPTY", STATUS_REDO_EMPTY, "warning"),
        // X02: 未保存設定の破棄はデータ消失の通知であり、成功 green でも
        // 汎用エラー red でもなく warning(amber) に分類する。
        (
            "STATUS_SETTINGS_DISCARDED",
            STATUS_SETTINGS_DISCARDED,
            "warning",
        ),
        // N02: 「開けません」は「できません」を含まない拒否接尾なので、
        // 単独では成功 green に落ちていた。warning として登録する。
        (
            "STATUS_CANNOT_OPEN_SUFFIX",
            STATUS_CANNOT_OPEN_SUFFIX,
            "warning",
        ),
        // N03: ディレクトリ表示でしか使えない機能の拒否通知。
        (
            "STATUS_PREVIEW_ONLY_DIRECTORY",
            STATUS_PREVIEW_ONLY_DIRECTORY,
            "warning",
        ),
        (
            "STATUS_LOCATION_ONLY_DIRECTORY",
            STATUS_LOCATION_ONLY_DIRECTORY,
            "warning",
        ),
        (
            "STATUS_FUZZY_JUMP_ONLY_DIRECTORY",
            STATUS_FUZZY_JUMP_ONLY_DIRECTORY,
            "warning",
        ),
        (
            "STATUS_PROPERTIES_ONLY_DIRECTORY",
            STATUS_PROPERTIES_ONLY_DIRECTORY,
            "warning",
        ),
        (
            "STATUS_SEARCH_ONLY_DIRECTORY",
            STATUS_SEARCH_ONLY_DIRECTORY,
            "warning",
        ),
        // BN02: キーボードの新規フォルダも同じ拒否ファミリとして警告色にする。
        (
            "STATUS_NEW_FOLDER_ONLY_DIRECTORY",
            STATUS_NEW_FOLDER_ONLY_DIRECTORY,
            "warning",
        ),
        // N08: 動的な件数を含む上限拒否と、空の復元対象。
        ("STATUS_MAX_TABS_PREFIX", STATUS_MAX_TABS_PREFIX, "warning"),
        ("STATUS_RESTORE_EMPTY", STATUS_RESTORE_EMPTY, "warning"),
        // N09: 空の検索語は検索を実行しない拒否なので warning。
        (
            "STATUS_SEARCH_EMPTY_QUERY",
            STATUS_SEARCH_EMPTY_QUERY,
            "warning",
        ),
        // P03: 検索を開く前の操作を求める案内も拒否なので warning。
        ("STATUS_SEARCH_NOT_OPEN", STATUS_SEARCH_NOT_OPEN, "warning"),
        // Y08: 監視の初期化失敗は concrete failure だが、ステータスバーでは
        // self.status を通らず secondary slot が直接 p.yellow で描画する。
        // 色分類表にも warning として載せ、main.rs の warning マーカーにも
        // 登録して回帰を固定する（直接描画なのでマーカー自体は表示経路に
        // 乗らないが、分類の一貫性を保つ）。
        (
            "STATUS_WATCH_INIT_FAILED",
            STATUS_WATCH_INIT_FAILED,
            "warning",
        ),
        // AB07: 一部無効 / 無効 も監視状態の warning 表示。Y08 と同じく
        // self.status を通らず secondary slot が直接 p.yellow で描画する
        // ため、マーカー自体は表示経路に乗らないが、分類の一貫性のため
        // warning として登録する（main.rs のマーカー表にも追加済み）。
        ("STATUS_WATCH_PARTIAL", STATUS_WATCH_PARTIAL, "warning"),
        ("STATUS_WATCH_DISABLED", STATUS_WATCH_DISABLED, "warning"),
        // W10: 「キャンセルしています…」は操作の進行中を示す一時通知で、
        // 拒否でも失敗でもない。完了通知 STATUS_CANCELLED は warning だが、
        // 進行中は成功 green のままとする（下の検証で例外として明示）。
        ("STATUS_CANCELLING", STATUS_CANCELLING, "success"),
        // AG06: 設定保存の成功通知も success(green)。破棄通知（warning）
        // との成否の非対称をここで解消する。
        ("STATUS_SETTINGS_SAVED", STATUS_SETTINGS_SAVED, "success"),
    ];
    // W10: success 分類を許可するのは一時的な進行中通知だけ。意図なき
    // green 回帰を防ぐため、拒否語チェックの対象外もこの一覧で固定する。
    const TRANSIENT_IN_PROGRESS: &[&str] = &["STATUS_CANCELLING"];
    // AG06: 完了型の成功通知（拒否語を持たない）も success として明示する。
    const SUCCESS_NOTICES: &[&str] = &["STATUS_SETTINGS_SAVED"];
    // X02: データ消失の通知は拒否語（「〜ません」）を含まないが成功でもない。
    // 一時進行通知と同じく一般ルールの対象外とし、破棄の事実と復帰導線を
    // 個別に検証する（分類は warning 固定）。
    const DATA_LOSS_NOTICES: &[&str] = &["STATUS_SETTINGS_DISCARDED"];
    // AE04: 鮮度警告 / キャンセル完了 / 読み取り専用通知は意図的に amber
    // （warning マーカー登録済み）だが、「〜ません」等の拒否語を含まない。
    // 分類表への登録は必須としつつ、拒否語チェックだけを明示的に除外する。
    const AMBER_STATUS_NOTICES: &[&str] = &[
        "STATUS_SEARCH_STALE",
        "STATUS_CANCELLED",
        "STATUS_SETTINGS_READ_ONLY",
        "STATUS_SETTINGS_RESET_PREFIX",
    ];
    // AM01: 動的なパスを連結する既存排斥の接頭辞は拒否語（「〜ません」等）を
    // 含まないが、concrete error として分類する。一般ルールから外して
    // 接頭辞としての形も専用に検証する。
    const DYNAMIC_EXISTS_ERROR_PREFIX: &[&str] = &["STATUS_RENAME_EXISTS_PREFIX"];
    // AS03: Undo の既存排斥接尾辞（「 が既に存在します」）も拒否語を
    // 含まない concrete error。接頭辞と形状が異なるため専用の例外とする。
    const DYNAMIC_EXISTS_ERROR_SUFFIX: &[&str] = &["STATUS_UNDO_EXISTS_SUFFIX"];
    // AP01: キーマップ形式ヒントとターミナルコマンド検証は拒否語
    // （〜ません / 無効 / 最大 / ください 等）を含まないが、concrete error として
    // 分類する。DYNAMIC_EXISTS_ERROR_PREFIX と同じく一般ルールから外し、
    // それぞれの文言形状を専用に検証する。
    const VALIDATION_ERROR_NOTICES: &[&str] = &[
        "STATUS_KEYMAP_FORMAT_INVALID",
        "STATUS_TERMINAL_COMMAND_INVALID",
    ];
    // AV08: core::error の失敗フラグメントは「ディレクトリです」のように
    // 拒否語を含まないものがあるため一般ルールから外し、error 分類と
    // core 側の文言との一致を個別に固定する。
    const CORE_ERROR_FRAGMENTS: &[&str] = &[
        "STATUS_CORE_IS_A_DIRECTORY",
        "STATUS_CORE_READ_ONLY_FS",
        "STATUS_CORE_STORAGE_FULL",
        "STATUS_CORE_INVALID_TARGET_PREFIX",
    ];
    // L06 / N02 / N03 / N08 / N09 の指摘で main.rs 側への登録が必要な定数名
    // （重複・脱落を防止）。全て warning として分類されなければならない。
    const PENDING_WARNING_MARKERS: &[&str] = &[
        "STATUS_TABS_ONLY_DIRECTORY",
        "STATUS_BOOKMARKS_ONLY_DIRECTORY",
        "STATUS_LAST_TAB",
        "STATUS_DROP_ONLY_DIRECTORY",
        "STATUS_DROP_EMPTY",
        "STATUS_TAB_RESTORE_EMPTY",
        "STATUS_UNDO_EMPTY",
        "STATUS_REDO_EMPTY",
        "STATUS_CANNOT_OPEN_SUFFIX",
        "STATUS_PREVIEW_ONLY_DIRECTORY",
        "STATUS_LOCATION_ONLY_DIRECTORY",
        "STATUS_FUZZY_JUMP_ONLY_DIRECTORY",
        "STATUS_PROPERTIES_ONLY_DIRECTORY",
        "STATUS_SEARCH_ONLY_DIRECTORY",
        "STATUS_NEW_FOLDER_ONLY_DIRECTORY",
        "STATUS_MAX_TABS_PREFIX",
        "STATUS_RESTORE_EMPTY",
        "STATUS_SEARCH_EMPTY_QUERY",
        // Q03: strings.rs へ移動したブックマーク拒否も warning として固定。
        "STATUS_BOOKMARK_NOT_PERSISTABLE",
    ];
    // STATUS_DROP_SAME_DIRECTORY（「同じフォルダのためコピーしません」）と
    // STATUS_SAME_DIRECTORY_NO_MOVE（「同じフォルダのため移動しません」）は
    // 操作の拒否ではなく同一フォルダへの不要な操作を行わない情報通知として
    // green のまま（L06 対象外、Q02）。よって上の分類表には登録しない。
    let source = include_str!("mod.rs");
    let mut seen = std::collections::HashSet::new();
    for (name, message, class) in documented {
        assert!(seen.insert(*name), "duplicate classification: {name}");
        assert!(
            source.contains(&format!("pub const {name}")),
            "{name} is not declared in strings.rs"
        );
        assert!(!message.is_empty(), "{name} must not be empty");
        if TRANSIENT_IN_PROGRESS.contains(name) {
            // W10: 一時進行通知は「しています…」で終わることを固定し、
            // 拒否語の検証から除外する。
            assert!(
                message.contains("しています"),
                "{name} must be an in-progress notice: {message}"
            );
        } else if DATA_LOSS_NOTICES.contains(name) {
            // X02: 破棄の事実と、設定を開き直す導線の両方を固定する。
            assert!(
                message.contains("破棄しました") && message.contains("開き直せます"),
                "{name} must describe the loss and its recovery: {message}"
            );
        } else if SUCCESS_NOTICES.contains(name) {
            // AG06: 保存成功は「〜しました」で終わる完了通知で、拒否語を
            // 含まないため一般ルールから除外する（色は success/green）。
            assert!(*class == "success", "{name} must be success");
            assert!(
                message.ends_with("しました") && !message.contains("ません"),
                "{name} must be a success notice: {message}"
            );
        } else if AMBER_STATUS_NOTICES.contains(name) {
            // AE04: 鮮度 / キャンセル / 読み取り専用は warning として分類表に
            // 登録済みであること（下の逆方向チェック）だけを固定する。
            // 拒否語を含まないのは意図的なので一般ルールから除外する。
            assert!(*class == "warning", "{name} must be warning");
        } else if DYNAMIC_EXISTS_ERROR_PREFIX.contains(name) {
            // AM01: 「既に存在します: 」は動的なパスを受け取る失敗接頭辞。
            assert!(*class == "error", "{name} must be error");
            assert!(
                message.contains("存在します") && message.ends_with(": "),
                "{name} must be the dynamic exists-refusal prefix: {message}"
            );
        } else if DYNAMIC_EXISTS_ERROR_SUFFIX.contains(name) {
            // AS03: 動的なパスを連結する Undo の既存排斥接尾辞も error。
            assert!(*class == "error", "{name} must be error");
            assert!(
                message.starts_with(" が") && message.ends_with("既に存在します"),
                "{name} must be the dynamic exists-refusal suffix: {message}"
            );
        } else if VALIDATION_ERROR_NOTICES.contains(name) {
            // AP01: 拒否語を持たない入力検証エラーは concrete error。
            // 形式ヒント／長さと制御文字の拒否という意味を個別に固定する。
            assert!(*class == "error", "{name} must be error");
            match *name {
                "STATUS_KEYMAP_FORMAT_INVALID" => assert!(
                    message.starts_with(KEYMAP_FORMAT_HINT) && message.ends_with('。'),
                    "{name} must be the canonical keymap format hint: {message}"
                ),
                "STATUS_TERMINAL_COMMAND_INVALID" => assert!(
                    message.contains("長すぎる") && message.contains("制御文字"),
                    "{name} must describe the command validation failure: {message}"
                ),
                other => panic!("unexpected validation error notice: {other}"),
            }
        } else if CORE_ERROR_FRAGMENTS.contains(name) {
            // AV08: core 側の FsErrorKind / InvalidTarget 文言と 1:1 で
            // 対応することを固定し、マーカー登録漏れもここで止める。
            assert!(*class == "error", "{name} must be error");
            let expected = match *name {
                "STATUS_CORE_IS_A_DIRECTORY" => "ディレクトリです",
                "STATUS_CORE_READ_ONLY_FS" => "読み取り専用のファイルシステムです",
                "STATUS_CORE_STORAGE_FULL" => "空き領域がありません",
                "STATUS_CORE_INVALID_TARGET_PREFIX" => "操作できません: ",
                other => panic!("unexpected core error fragment: {other}"),
            };
            assert_eq!(*message, expected, "{name} must match core::error wording");
        } else {
            assert!(
                message.contains("ません")
                    || message.contains("のみ")
                    || message.contains("未対応")
                    // N09: 空入力の拒否（「検索語が空です」）。
                    || message.contains("空です")
                    // N08: 上限拒否の接頭辞（「タブは最大 {n} 個までです」）。
                    || message.contains("最大")
                    // P03: 事前操作を求める案内（「先に Ctrl+F で … してください」）。
                    || message.contains("ください")
                    // R02: OS による拒否（「アクセスが拒否されました」）。
                    || message.contains("拒否されました")
                    // W06: 具体的な失敗（「再スキャンに失敗しました」）。
                    || message.contains("失敗しました")
                    // AB07: 監視の一部無効 / 無効（secondary slot 直接描画）。
                    || message.contains("無効")
                    // AJ02: Windows の不正文字は「使えない文字が含まれています」。
                    || message.contains("使えない")
                    // AR15: core::error の未知エラー文言「エラーが発生しました」。
                    || message.contains("エラーが発生しました"),
                "{name} is not refusal-worded: {message}"
            );
        }
        assert!(
            *class == "warning"
                || *class == "error"
                || (*class == "success"
                    && (TRANSIENT_IN_PROGRESS.contains(name) || SUCCESS_NOTICES.contains(name))),
            "{name} has unknown class: {class}"
        );
    }
    for name in PENDING_WARNING_MARKERS {
        assert!(
            documented
                .iter()
                .any(|(n, _, class)| *n == *name && *class == "warning"),
            "{name} must be documented as a warning"
        );
    }
    // Y01: 従来はこのテストが strings.rs 自身（include_str!("mod.rs")）
    // しか見ておらず、main.rs 側の STATUS_WARNING_MARKERS /
    // STATUS_ERROR_MARKERS からマーカーを削除しても検出できなかった。
    // 分類表と実際のマーカー配列を相互照合し、脱落を即座に失敗させる。
    let palette_source = include_str!("../palette.rs");
    fn marker_array<'a>(source: &'a str, const_name: &str) -> &'a str {
        let head = format!("const {const_name}: &[&str] = &[");
        let start = source
            .find(&head)
            .unwrap_or_else(|| panic!("{const_name} is not defined in palette.rs"))
            + head.len();
        let rest = &source[start..];
        let end = rest
            .find("\n];")
            .unwrap_or_else(|| panic!("{const_name} array is not terminated"));
        &rest[..end]
    }
    fn has_marker(array: &str, name: &str) -> bool {
        array
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .any(|token| token == name)
    }
    let warning_markers = marker_array(palette_source, "STATUS_WARNING_MARKERS");
    let error_markers = marker_array(palette_source, "STATUS_ERROR_MARKERS");
    for (name, _, class) in documented {
        match *class {
            "warning" => assert!(
                has_marker(warning_markers, name),
                "{name} is documented as warning but missing from STATUS_WARNING_MARKERS"
            ),
            "error" => assert!(
                has_marker(error_markers, name),
                "{name} is documented as error but missing from STATUS_ERROR_MARKERS"
            ),
            // W10 / AG06: 一時進行通知（STATUS_CANCELLING）と保存成功通知
            // （STATUS_SETTINGS_SAVED）は success で、どちらのマーカーにも登録しない。
            "success" => {
                assert!(TRANSIENT_IN_PROGRESS.contains(name) || SUCCESS_NOTICES.contains(name))
            }
            other => panic!("{name} has unknown class: {other}"),
        }
    }
    // AE04: reverse direction. The Y01 loop above only walked
    // documented → markers, so a marker added to main.rs without a class
    // (STATUS_SEARCH_STALE / STATUS_CANCELLED / STATUS_SETTINGS_READ_ONLY)
    // went unnoticed. Require every registered marker to be documented as
    // well. Generic dynamic fragments are the sole documented exemption:
    // STATUS_ERROR_PREFIX is handled by an early return in status_color,
    // and the *_SUFFIX / partial-failure fragments are shared building
    // blocks, not per-message refusals, so they need no colour class.
    const GENERIC_ERROR_FRAGMENTS: &[&str] = &[
        "STATUS_ERROR_PREFIX",
        "STATUS_OP_FAILED_SUFFIX",
        "STATUS_PARTIAL_FAILURE_SUFFIX",
        "STATUS_TRASH_PARTIAL_FAILED",
    ];
    fn marker_names(array: &str) -> Vec<&str> {
        array
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .map(|line| line.trim().trim_end_matches(',').trim())
            .filter(|token| token.starts_with("STATUS_"))
            .collect()
    }
    for (array_name, array, expected_class) in [
        ("STATUS_WARNING_MARKERS", warning_markers, "warning"),
        ("STATUS_ERROR_MARKERS", error_markers, "error"),
    ] {
        for name in marker_names(array) {
            if expected_class == "error" && GENERIC_ERROR_FRAGMENTS.contains(&name) {
                continue;
            }
            assert!(
                documented
                    .iter()
                    .any(|(n, _, class)| { *n == name && *class == expected_class }),
                "{name} is in {array_name} but not documented as {expected_class}"
            );
        }
    }
}

#[test]
fn discarded_settings_notice_carries_a_recovery_hint() {
    // F6-36 の 4 段構成のうち「復帰導線」が欠けていた (I06)。破棄した事実
    // だけで終わらせず、設定を開き直す操作を括弧内に案内する。
    assert!(STATUS_SETTINGS_DISCARDED.starts_with("未保存の変更を破棄しました"));
    assert!(STATUS_SETTINGS_DISCARDED.contains("Ctrl+,"));
    assert!(STATUS_SETTINGS_DISCARDED.contains("設定を開き直せます"));
    assert!(
        STATUS_SETTINGS_DISCARDED.ends_with('）') && STATUS_SETTINGS_DISCARDED.contains('（'),
        "recovery hint must be a parenthesized suffix: {STATUS_SETTINGS_DISCARDED}"
    );
}

#[test]
fn saved_settings_notice_is_the_success_counterpart_of_discarded() {
    // AG06: 設定の成否で色が非対称にならないよう、保存成功にも専用定数を
    // 持ち、破棄通知（warning）に対する成功（green）の対を固定する。
    assert_eq!(STATUS_SETTINGS_SAVED, "設定を保存しました");
    assert!(STATUS_SETTINGS_SAVED.ends_with("しました"));
    assert!(STATUS_SETTINGS_DISCARDED.contains("しました"));
    assert_ne!(STATUS_SETTINGS_SAVED, STATUS_SETTINGS_DISCARDED);
    // 成功通知は破棄の復帰導線を誤って併記しない。
    assert!(!STATUS_SETTINGS_SAVED.contains("破棄"));
    assert!(!STATUS_SETTINGS_SAVED.contains('（'));
    let main_source = include_str!("../main.rs");
    let settings_source = include_str!("../settings_controller.rs");
    assert!(
        settings_source.contains("STATUS_SETTINGS_SAVED"),
        "settings overlay Save must route through STATUS_SETTINGS_SAVED"
    );
    assert!(
        !main_source.contains("\"設定を保存しました\"")
            && !settings_source.contains("\"設定を保存しました\""),
        "settings save success must not inline the literal"
    );
}

#[test]
fn settings_unsaved_hint_has_one_canonical_wording() {
    // J08 / K13: ターミナル欄の重複は削除され、共有フッターの未変更時に
    // 表示される唯一の文言として、「保存」ボタンを明示した丁寧形を固定する。
    assert_eq!(
        STATUS_SETTINGS_UNSAVED_HINT,
        "変更は「保存」を押すまで反映されません。"
    );
    assert!(STATUS_SETTINGS_UNSAVED_HINT.contains("「保存」"));
    assert!(STATUS_SETTINGS_UNSAVED_HINT.ends_with('。'));
}

#[test]
fn cancel_hint_is_shared_by_all_in_progress_statuses() {
    // K05: one canonical parenthesized hint for every cancellable progress
    // status, instead of five hand-copied literals drifting apart.
    assert_eq!(STATUS_CANCEL_HINT, "（Esc でキャンセル）");
    assert!(STATUS_OP_RUNNING.ends_with(STATUS_CANCEL_HINT));
    assert!(STATUS_OP_IN_PROGRESS_SUFFIX.ends_with(STATUS_CANCEL_HINT));

    // The undo/redo/rename "…しています" statuses in main.rs must build on
    // that constant, not repeat the literal inline.
    let sources = [
        include_str!("../main.rs"),
        include_str!("../dialog_controllers.rs"),
        include_str!("../undo_controller.rs"),
    ];
    for (phrase, expected_sites) in [
        ("元に戻しています", 2),
        ("やり直しています", 2),
        ("名前を変更しています", 1),
    ] {
        let sites: Vec<&str> = sources
            .iter()
            .flat_map(|source| source.lines())
            .filter(|line| line.contains(phrase) && line.contains("self.status"))
            .collect();
        assert_eq!(sites.len(), expected_sites, "sites for {phrase}");
        for line in sites {
            assert!(line.contains("STATUS_CANCEL_HINT"), "not shared: {line}");
            assert!(!line.contains("Esc でキャンセル"), "inline hint: {line}");
        }
    }
}

#[test]
fn theme_display_labels_are_localized() {
    // H08: the status bar and the settings overlay share one display name
    // per ThemeChoice, not the serde values (`dark` / `light` / `system`).
    assert_eq!(THEME_LABEL_DARK, "ダーク");
    assert_eq!(THEME_LABEL_LIGHT, "ライト");
    assert_eq!(THEME_LABEL_SYSTEM, "システム");
    assert_eq!(
        format!("{STATUS_THEME_CHANGED_PREFIX}{THEME_LABEL_DARK}"),
        "テーマ: ダーク"
    );
    for label in [THEME_LABEL_DARK, THEME_LABEL_LIGHT, THEME_LABEL_SYSTEM] {
        assert!(!label.is_empty());
    }
    assert_ne!(THEME_LABEL_DARK, THEME_LABEL_LIGHT);
    assert_ne!(THEME_LABEL_LIGHT, THEME_LABEL_SYSTEM);
}

#[test]
fn status_priority_keeps_errors_above_notifications() {
    assert_eq!(STATUS_PRIORITY.first(), Some(&"エラー"));
    assert_eq!(STATUS_PRIORITY.last(), Some(&"監視状態"));
    let mut seen = std::collections::HashSet::new();
    for label in STATUS_PRIORITY {
        assert!(seen.insert(*label), "duplicate priority label: {label}");
    }
}

#[test]
fn success_and_failure_conflict_keeps_success_visible() {
    // 成功項目がある失敗は「成功 + 一部失敗」の併記に解決し、失敗のみに
    // 落とさない。キャンセルは完了分岐で最も優先される。
    assert_eq!(OP_RESULT_PRIORITY[0], "キャンセル");
    assert_eq!(OP_RESULT_PRIORITY[1], "一部失敗");
    // AG07: 「失敗のみ」は成功を消さない分岐の中核で、未テストだった。
    assert_eq!(OP_RESULT_PRIORITY[2], "失敗のみ");
    assert_eq!(OP_RESULT_PRIORITY[3], "成功");
    // STATUS_PRIORITY と同じく、長さと重複を固定して分岐の増減・重複を検出する。
    assert_eq!(OP_RESULT_PRIORITY.len(), 4);
    let mut seen = std::collections::HashSet::new();
    for label in OP_RESULT_PRIORITY {
        assert!(seen.insert(*label), "duplicate priority label: {label}");
    }
    assert!(STATUS_PARTIAL_FAILURE_SUFFIX.contains("一部失敗"));
    assert!(STATUS_OP_FAILED_SUFFIX.starts_with("できません"));
    // 進行中と完了は別フェーズで、同じ文言に潰してはならない。
    assert_ne!(STATUS_CANCELLED, STATUS_CANCELLING);
}

#[test]
fn dynamic_refusal_markers_have_canonical_wording() {
    // M05/M06: 動的な値を連結する拒否 notification は接頭辞・接尾自体を
    // main.rs の色判定マーカーとして登録するため、文言の揺れをここで固定する。
    assert_eq!(STATUS_KEYMAP_NO_UNBIND_PREFIX, "解除する設定はありません: ");
    assert_eq!(STATUS_NOT_FOUND_SUFFIX, "が見つかりません");
    assert_eq!(STATUS_MISSING_COUNT_SUFFIX, " 件は既に存在しません");
    // N08: 件数を連結する上限拒否も、接頭辞自体を warning マーカーにする。
    assert_eq!(STATUS_MAX_TABS_PREFIX, "タブは最大 ");
    // Y07: 接尾も定数化し、呼び出し側に " 個までです" を残さない。
    assert_eq!(STATUS_MAX_TABS_SUFFIX, " 個までです");
    assert!(format!("{STATUS_MAX_TABS_PREFIX}8{STATUS_MAX_TABS_SUFFIX}")
        .contains(STATUS_MAX_TABS_PREFIX));
    assert!(format!("{STATUS_KEYMAP_NO_UNBIND_PREFIX}open_preview")
        .contains(STATUS_KEYMAP_NO_UNBIND_PREFIX));
    assert!(format!("保存検索{STATUS_NOT_FOUND_SUFFIX}: foo").contains(STATUS_NOT_FOUND_SUFFIX));
    assert!(format!("3{STATUS_MISSING_COUNT_SUFFIX}").contains(STATUS_MISSING_COUNT_SUFFIX));
}

#[test]
fn keymap_no_unbind_notice_carries_the_canonical_recovery_hint() {
    // AI08: 他の設定通知と同じく、no-op の unbind も失敗だけで終わらせず
    // 上書きの確認導線を併記する（F6-36 の情報量ルール）。
    assert_eq!(
        STATUS_KEYMAP_NO_UNBIND_HINT,
        "（Ctrl+, で設定を開きショートカットタブで現在の上書きを確認）"
    );
    for token in ["Ctrl+,", "設定を開き", "ショートカットタブ", "上書きを確認"]
    {
        assert!(
            STATUS_KEYMAP_NO_UNBIND_HINT.contains(token),
            "recovery hint must name the settings route: {STATUS_KEYMAP_NO_UNBIND_HINT}"
        );
    }
    // 接頭辞は色判定マーカーとして変更しない（マーカー一致が壊れないこと）。
    assert_eq!(STATUS_KEYMAP_NO_UNBIND_PREFIX, "解除する設定はありません: ");
    let notice =
        format!("{STATUS_KEYMAP_NO_UNBIND_PREFIX}open_preview{STATUS_KEYMAP_NO_UNBIND_HINT}");
    assert!(
        notice.starts_with(STATUS_KEYMAP_NO_UNBIND_PREFIX),
        "{notice}"
    );
    assert!(notice.ends_with(STATUS_KEYMAP_NO_UNBIND_HINT), "{notice}");
    // main.rs の no-op 分岐が正規ヒントを連結し、 inline リテラルを
    // 再導入していないことを固定する。
    let main_source = include_str!("../main.rs");
    let settings_status_source = include_str!("../settings_status/mod.rs");
    assert!(
        settings_status_source
            .contains("{STATUS_KEYMAP_NO_UNBIND_PREFIX}{action}{STATUS_KEYMAP_NO_UNBIND_HINT}"),
        "no-op unbind caption must append the canonical recovery hint"
    );
    for src in [main_source, settings_status_source] {
        assert!(
            !src.contains("\"（Ctrl+, で設定を開きショートカットタブで現在の上書きを確認）\""),
            "recovery hint must go through STATUS_KEYMAP_NO_UNBIND_HINT"
        );
    }
}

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
    let main_source = include_str!("../main.rs");
    let dialogs_source = include_str!("../dialogs.rs");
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
    let source = include_str!("mod.rs");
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
    let main_source = include_str!("../main.rs");
    let actions_source = include_str!("../actions_controller.rs");
    let tabs_nav_source = include_str!("../tabs_nav.rs");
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
    let source = include_str!("../main.rs");
    let undo_source = include_str!("../undo_controller.rs");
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
    let source = include_str!("../main.rs");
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
    let source = include_str!("../main.rs");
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
    let source = include_str!("../main.rs");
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
    let source = include_str!("../main.rs");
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
    let strings_source = include_str!("mod.rs");
    assert_eq!(
        strings_source.matches(literal).count(),
        1,
        "the literal must appear only in its constant definition"
    );
    let main_source = include_str!("../main.rs");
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
    let strings_source = include_str!("mod.rs");
    assert_eq!(
        strings_source.matches(literal).count(),
        1,
        "the literal must appear only in its constant definition"
    );
    let main_source = include_str!("../main.rs");
    let dialog_controllers_source = include_str!("../dialog_controllers.rs");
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
    let strings_source = include_str!("mod.rs");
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
    let main_source = include_str!("../main.rs");
    let dialog_controllers_source = include_str!("../dialog_controllers.rs");
    let settings_status_source = include_str!("../settings_status/mod.rs");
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
    let source = include_str!("../main.rs");
    let context_menu_source = include_str!("../context_menu.rs");
    let dialog_controllers_source = include_str!("../dialog_controllers.rs");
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
    let main_source = include_str!("../main.rs");
    let search_source = include_str!("../search_controller.rs");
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
    let source = include_str!("../search_summary.rs");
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
    let main_source = include_str!("../main.rs");
    let bookmark_ops_source = include_str!("../bookmark_ops.rs");
    let status_format_source = include_str!("../status_format.rs");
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
    let main_source = include_str!("../main.rs");
    let dialog_controllers_source = include_str!("../dialog_controllers.rs");
    let actions_source = include_str!("../actions_controller.rs");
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
    let settings_ui = include_str!("../settings_ui/mod.rs");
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
    let strings_source = include_str!("mod.rs");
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
    let palette_source = include_str!("../palette.rs");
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
    let settings_ui = include_str!("../settings_ui/tests.rs");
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
    let readme = include_str!("../../README.md");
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
    let settings_ui = include_str!("../settings_ui/tests.rs");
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
