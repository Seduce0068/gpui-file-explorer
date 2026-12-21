// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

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
    let source = strings_source();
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
    let palette_source = include_str!("../../palette.rs");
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
    let main_source = include_str!("../../main.rs");
    let settings_source = include_str!("../../settings_controller.rs");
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
        include_str!("../../main.rs"),
        include_str!("../../dialog_controllers.rs"),
        include_str!("../../undo_controller.rs"),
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
    let main_source = include_str!("../../main.rs");
    let settings_status_source = include_str!("../../settings_status/mod.rs");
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
