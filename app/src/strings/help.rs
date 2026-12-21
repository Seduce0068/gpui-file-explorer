// SPDX-License-Identifier: AGPL-3.0-or-later
//! F1 help overlay text and keymap input guidance.

use super::{FUZZY_JUMP_LABEL, PARENT_FOLDER_LABEL};

/// Keyboard shortcuts shown by the F1 help overlay: (section, [(key, description)]).
pub const HELP_SECTIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "ナビゲーション",
        &[
            ("Enter", "選択項目を開く"),
            ("↑ / ↓", "選択項目を上下に移動"),
            ("Ctrl+L", "パスを直接入力して移動"),
            ("Ctrl+B", "サイドバーを表示 / 非表示（狭い画面で再表示）"),
            ("Alt+← / Alt+→", "戻る / 進む"),
            ("Alt+↑ / Backspace", PARENT_FOLDER_LABEL),
            ("Home / End", "先頭 / 末尾へ"),
            ("PageUp / PageDown", "ページ単位で移動"),
            ("Ctrl+P", FUZZY_JUMP_LABEL),
            (
                "Ctrl+Shift+L",
                "サイドバーのホームへ移動（他の場所はマウスのみ）",
            ),
            // AG05: README のマウス操作表とキー文字列を一致させる（ux 側の
            // HELP_KEY_EXCEPTIONS / 同期テストと組で運用する）。
            ("ダブルクリック", "ディレクトリ移動 / ファイルを既定アプリで開く"),
            ("サイドバー / パンくずクリック", "その場所へ移動"),
        ],
    ),
    (
        "選択",
        &[
            ("Ctrl+A", "全選択"),
            ("Ctrl+Space", "フォーカス行の選択を切替（非連続選択）"),
            ("Shift+↑↓/Home/End", "範囲選択"),
            (
                "Ctrl+クリック / Shift+クリック",
                mouse_selection_click_description!(),
            ),
        ],
    ),
    (
        "ファイル操作",
        &[
            (
                "Ctrl+C / Ctrl+X / Ctrl+V",
                "コピー / 切り取り / 貼り付け（常に別名保存）",
            ),
            ("Ctrl+Shift+C", "フォーカス行のパスをコピー"),
            ("F2", "名前変更"),
            ("Delete", "ゴミ箱へ移動（完全削除なし）"),
            ("R / Ctrl+Enter", "選択項目を元の場所へ復元（ゴミ箱ビュー）"),
            (
                "ゴミ箱ビュー",
                concat!(
                    "Enter / R で復元、Delete は完全削除しません。",
                    trash_exit_hint!()
                ),
            ),
            ("Ctrl+Shift+N", "新規フォルダ"),
            ("ドラッグ&ドロップ", mouse_drag_drop_description!()),
            (
                "Ctrl+Z / Ctrl+Shift+Z",
                "元に戻す / やり直す（名前変更・ゴミ箱のみ）",
            ),
            ("Ctrl+Shift+U", "操作の履歴を表示"),
            // AG05: 右クリックのコンテキストメニューも README のキー列に合わせる。
            // NW08: 同じメニューを Shift+F10 / Menu でも開けるようになった旨を
            // 説明に追記する。キー列は既存行のままで、Shortcuts タブとの
            // 双方向同期テスト（settings_ui.rs）を壊さないようにしている。
            (
                "右クリック",
                "コンテキストメニュー（右クリック / Shift+F10 / Menu。開く / パスコピー / ゴミ箱 / ブックマーク他）",
            ),
        ],
    ),
    (
        "表示",
        &[
            ("Ctrl+1 / Ctrl+2", "詳細リスト / アイコングリッド"),
            ("Ctrl+H", "隠しファイルの表示切替"),
            // AG05: ヘッダクリックによるソートも README のキー列に合わせる。
            (
                "ヘッダクリック",
                "名前 / 種類 / サイズ / 更新日時でソート（同一列で昇順⇔降順）。アイコン表示では設定の「ファイル」タブから並び替え",
            ),
            // R41/AN03: ファイルタブの列カスタマイズを F1 にも掲載。キー列を
            // 持たない散文行なので settings_ui.rs の HELP_KEY_EXCEPTIONS に
            // `"一覧の列"` の登録が必要（親担当）。
            // AP03 / BN07: GUI ヘッダドラッグで変更・自動保存される旨を正規文言で追記する。
            (
                "一覧の列",
                concat!(
                    "設定（Ctrl+,）のファイルタブ「一覧の列」で表示列と順番を変更。",
                    "Switch で表示 / 非表示、↑↓で並べ替え（",
                    last_column_visibility_note!(),
                    "）。",
                    "行ショートカットはこれらの Switch にはありません。",
                    column_width_settings_note!()
                ),
            ),
            (
                "Ctrl+R / F5",
                concat!(reload_word!(), " / 検索の再実行"),
            ),
            ("Ctrl+F", "検索（名前 / 内容）"),
            // AJ10: 検索欄上部のチップ（検索履歴 / 保存検索）を F1 にも載せる。
            // キー列を持たない説明行なので settings_ui.rs の
            // HELP_KEY_EXCEPTIONS にも同じ文字列を登録する（ux 担当）。
            ("検索履歴 / 保存検索", search_history_chips_description!()),
            ("Ctrl+Shift+F", "検索結果を名前で絞り込み"),
            ("Ctrl+I", "プロパティ"),
            ("Space / F3", "テキストプレビュー"),
            ("Alt+Shift+T", "テーマをダーク / ライト / システムで切替"),
        ],
    ),
    (
        "タブ・ブックマーク",
        &[
            ("Ctrl+T / Ctrl+W", "タブを開く / 閉じる"),
            ("Ctrl+Shift+T", "閉じたタブを復元"),
            ("Ctrl+Tab / Ctrl+Shift+Tab", "次のタブ / 前のタブ"),
            (
                "Ctrl+Shift+PageUp / Ctrl+Shift+PageDown",
                "タブを左 / 右へ移動",
            ),
            ("ミドルクリック", mouse_middle_click_description!()),
            ("Ctrl+D", "現在のディレクトリをブックマーク"),
        ],
    ),
    (
        "その他",
        &[
            ("F1", "このヘルプ"),
            // AL05 / r5-err-10: エラー時の復帰原則を F1 にも載せる。キー列は
            // settings_ui.rs の HELP_KEY_EXCEPTIONS に登録済みの散文行。
            ("エラーが出たら", error_recovery_help!()),
            ("Ctrl+,", "設定を開く"),
            (
                "設定ダイアログ",
                concat!(
                    "Enter で保存 / ",
                    settings_escape_hint!(),
                    " / 上部の検索欄で設定項目を絞り込み（キー名でも検索可）。",
                    "一致がゼロなら検索欄右端の × で検索をクリア。",
                    "他タブに一致すると Alt+数字で移動（",
                    settings_tab_jump_keys!(),
                    "）。F1 はダイアログ内で無効なので、下部のキー凡例に必要なキーを表示"
                ),
            ),
            (
                "設定ダイアログのタブ",
                "Ctrl+Tab / Ctrl+Shift+Tab で次 / 前のタブへ移動",
            ),
            (
                "設定ダイアログのタブ（直接）",
                concat!(
                    settings_tab_jump_keys!(),
                    " で外観 / ファイル / ショートカット / ターミナル / 個人化へ直接移動"
                ),
            ),
            (
                "設定ダイアログの並び順",
                concat!(
                    "ファイルタブで Alt+S により「既定の並び順」を名前 → 種類 → サイズ → 更新日時の順に切替",
                    settings_input_guard_note!()
                ),
            ),
            (
                "設定ダイアログの行ショートカット",
                concat!(
                    "外観タブで t=配色 / v=既定のビュー / a=ファイルアイコン、ファイルタブで h=隠しファイルを切替、ファイルタブで b=画像サムネイルを切替（修飾キーなし）",
                    settings_input_guard_note!()
                ),
            ),
            // AK02: b は設定ダイアログのファイルタブ専用の行ショートカット。
            // ダイアログ内では F1 が無効なので、ここと下部のキー凡例に掲載する。
            (
                "b",
                concat!(
                    "設定ダイアログのファイルタブで画像サムネイルを切替（修飾キーなし）",
                    settings_input_guard_note!()
                ),
            ),
            (
                "設定ダイアログの操作",
                concat!(
                    "Tab / Shift+Tab で検索欄 → 入力欄 → 表示を既定に戻す / キャンセル / 保存へフォーカス移動（循環）。",
                    settings_input_fields_note!()
                ),
            ),
            ("F4", "選択中のフォルダでターミナルを開く"),
            ("Alt+T", terminal_command_description!()),
            (
                "Alt+K",
                concat!(
                    "キーボードショートカットを設定（アクション名 コード / unbind アクション名で解除、",
                    dialog_footer_hint!(),
                    "）。",
                    reserved_keys_note!(),
                    "。最大 64 件まで。",
                    keymap_reset_guidance!()
                ),
            ),
            ("Esc", settings_escape_hint!()),
            ("Ctrl+Q", "終了"),
            ("ディレクトリ表示", directory_view_only_note!()),
        ],
    ),
    (
        "ライセンス / ソース",
        &[(
            "AGPL-3.0-or-later",
            "ソース: https://github.com/Seduce0068/gpui-file-explorer",
        )],
    ),
];

/// キーマップで上書きできない予約キーの正規リスト（Z07）。
///
/// `settings::is_reserved_chord` が拒否する 3 キーをここで定義し、F1 ヘルプ・
/// Alt+K ダイアログ・設定のショートカット欄・README を同期させる。`escape` /
/// `f1` はダイアログの所有権を守り、`,` は Ctrl+, 固定（L01）を守る。
pub const RESERVED_CHORD_KEYS: &[&str] = &["escape", "f1", ","];

/// 定数を非テストビルドでも参照させ、`-D warnings` の dead_code を防ぐ。
const _: () = assert!(RESERVED_CHORD_KEYS.len() == 3);

/// 予約キー案内文の正規表記（Z07）。F1 / ダイアログ / README の同期判定に使う。
pub const RESERVED_KEYS_NOTE: &str = reserved_keys_note!();

/// 定数と `concat!` 用リテラルが同じ長さであることをコンパイル時に確認する。
const _: () = assert!(RESERVED_KEYS_NOTE.len() == reserved_keys_note!().len());

/// Keymap settings dialog (Alt+K): the input syntax and the reserved keys.
/// Text entry is used instead of raw key capture so Escape / F1 keep their
/// dialog-ownership role (see `app/src/main.rs` keymap helpers). The
/// `open_settings` notice explains why the shipped Ctrl+, cannot be moved: the
/// F1 help and the discard-recovery hint promise that chord (L01). V02/Z07: the
/// comma key is reserved too, so the hint names all three keys from
/// [`RESERVED_CHORD_KEYS`] via [`RESERVED_KEYS_NOTE`]. Z12: the 64-entry cap from
/// `settings::MAX_KEYMAP_OVERRIDES` is spelled out here too.
/// AD03: 形式の説明は `keymap_format_hint!()` に一本化する。ここで書式を
/// 再定義すると Alt+K ダイアログと設定カード／不正入力通知が drift する。
pub const KEYMAP_INPUT_HINT: &str = concat!(
    keymap_format_hint!(),
    "。unbind アクション名で設定を解除できます。",
    reserved_keys_note!(),
    "。open_settings は Ctrl+, 固定で変更できません（unbind も不可）。最大 64 件まで。"
);
