// SPDX-License-Identifier: AGPL-3.0-or-later
//! Centralized Japanese UI strings (DESIGN.md §8.4): first step toward i18n.
//!
//! Only self-contained literals live here. Messages that embed runtime values
//! stay at their call sites with `format!`.
//!
//! # 文言規約 (DESIGN.md §8.4)
//!
//! - 用語は「フォルダ / ファイル」を基本とするが、ヘルプ・ステータス・監視表示では
//!   「ディレクトリ」も許容する（エラー詳細でも従来どおり使用）。表記ゆれは
//!   `strings.rs` の定数へ集約する目標とする。
//! - 敬体は「です / ます」、ボタンは体言止め（「ゴミ箱へ移動」「キャンセル」）。
//! - キー名は i18n 前提の SCREAMING_SNAKE_CASE を維持し、P2 の `rust-i18n`
//!   移行では値だけを翻訳リソースへ差し替える（DESIGN.md §8.4）。
//!
//! # ロケール依存の並び順・大小文字比較（現状契約の明示）
//!
//! 一覧の並び順と名前の一致判定は **ロケール非依存** である。OS のロケールに
//! 暗黙依存すると表示が環境ごとに変わるため、P0 では次の契約を採る。
//!
//! - 並び順: `model::sort_entries` / `model::compare_names` が
//!   `alphanumeric_sort::compare_str` で比較する。比較キーは
//!   `str::to_lowercase()` の事前計算値で、大小文字を無視する自然順
//!   （"file2" < "file10"）。同値は大小文字を区別する比較で安定化する。
//! - 日本語の名前は Unicode スカラ値順になり **五十音順にはならない**。
//!   ICU4X によるロケール照合は P3 の未実装項目（DESIGN.md §2（機能マトリクス）/
//!   §10.8（ロードマップ）、`notes/fs-cross-platform-notes.md` §1.4）。
//! - 大小文字比較は `to_lowercase()` であり、完全な Unicode case folding でも
//!   ロケール固有の照合（トルコ語 `İ` など）でもない。NFC 正規化も行わない。
//!   そのため `ß` / `ẞ` や NFD ファイル名の一致漏れは既知の制限である。
//! - 日時・サイズの書式もロケール非依存（ローカルタイムの `YYYY-MM-DD HH:MM`
//!   と 2 進単位）。相対時刻の単語は下の `AGE_*` に集約した。
//!
//! `LABEL_*` / `KIND_*` / `AGE_*` / `VALUE_UNKNOWN` は `main.rs` / `model.rs` の
//! 表示文言の正規定義である。`model::kind_label` / `human_datetime` / `human_age`
//! はこれらの定数を参照し、下の `formatting_words_match_call_sites` /
//! `kind_words_match_call_sites` が乖離を検出する。
//!
//! # エラー・ステータスメッセージの情報量と共存ルール (F6-36)
//!
//! ## 情報量の段階
//!
//! 診断できる通知は次の 4 段で構成し、上から順に欠落しないようにする。
//!
//! 1. **種別**: `STATUS_ERROR_PREFIX` などの接頭辞で成否・種別を明示する。
//! 2. **対象**: パス / 名前 / 件数（`「{name}」`、`{n} 件`）。部分失敗では
//!    対象名を残すのに全件失敗で捨てるという非対称を作らない。
//! 3. **理由**: `OpError` / `error` の文言をそのまま連結する。
//! 4. **復帰導線**: `（Esc でキャンセル）`、`（再検索が必要です）` など次に
//!    何をすべきかを示す（既存の `STATUS_SEARCH_STALE` がこの形）。
//!
//! 実行時値は従来どおり呼び出し側の `format!` に残し、ここには自足した
//! 接頭辞・接尾辞だけを正規定義として置く。
//!
//! ## 共存ルール（競合時の優先順位）
//!
//! 表示層の優先順位は `STATUS_PRIORITY` のとおり
//! **エラー > 操作通知 > 進捗 > 選択情報 > 監視状態** で、狭い領域では
//! 後ろから省略する。空状態ではエラーがローディングより優先される。
//!
//! 1 回の操作完了内の分岐は `OP_RESULT_PRIORITY` のとおり
//! **キャンセル > 一部失敗 > 失敗のみ > 成功** である。成功と失敗が
//! 同時に起きたときは成功を消さず `STATUS_PARTIAL_FAILURE_SUFFIX` で
//! 失敗を併記し、成功項目が皆無の場合だけ `STATUS_OP_FAILED_SUFFIX` に
//! 落とす。再スキャン失敗（`STATUS_RESCAN_FAILED`）は後続の
//! `STATUS_CHANGED` で上書きせず、次回成功まで保持する。
//!
//! ステータス文言の定数化は aeb687c で呼び出し側（`main.rs`）まで移行済みで、
//! 下の定数が正規の値を提供する。文言を変更するときは呼び出し側の表示も
//! 併せて確認する。

// ---------------------------------------------------------------------------
// F1 ヘルプオーバーレイ
// ---------------------------------------------------------------------------

/// Ctrl+P 機能のユーザー向け名称。ヘルプ・ステータス・オーバーレイ・CLI ヘルプで共用する。
pub const FUZZY_JUMP_LABEL: &str = "クイックジャンプ";
/// 親フォルダを指す共通ラベル。ヘルプとナビゲーションボタンで共用する。
pub const PARENT_FOLDER_LABEL: &str = "親フォルダ";

/// 設定ダイアログの行ショートカットがテキスト入力中に無効である旨の注記。
///
/// X13: 設定行の説明・F1 ヘルプ・README で文言が分かれていたため、ここを
/// 唯一の定義とする。`concat!` は定数識別子を受け付けないので、静的文字列へ
/// 埋め込む場合は下の `settings_input_guard_note!()` を使う。
macro_rules! settings_input_guard_note {
    () => {
        "（検索欄等の入力中は無効）"
    };
}
pub(crate) use settings_input_guard_note;

/// 入力ガード注記の正規表記（X13）。F1 ヘルプ・設定行・README の同期判定に使う。
pub const SETTINGS_INPUT_GUARD_NOTE: &str = settings_input_guard_note!();

/// 定数と `concat!` 用リテラルが同じ長さであることをコンパイル時に確認する。
/// テスト以外のビルドでも定数を参照させ、`-D warnings` の dead_code を防ぐ。
const _: () = assert!(SETTINGS_INPUT_GUARD_NOTE.len() == settings_input_guard_note!().len());

/// 再読込操作の正規表記（AF05）。
///
/// README・F1 ヘルプ・読み込み失敗ヒントで同じ語を使うための唯一の定義。
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// `reload_word!()` を使う（入力ガード注記と同じ方式）。
macro_rules! reload_word {
    () => {
        "再読込"
    };
}

/// 再読込語の正規表記（AF05）。F1 / 読み込み失敗ヒント / README の同期判定に使う。
pub const RELOAD_WORD: &str = reload_word!();

const _: () = assert!(RELOAD_WORD.len() == reload_word!().len());

/// エラー時の復帰原則（AL05 / r5-err-10）。
///
/// README の「エラーが出たら」節と F1 ヘルプの「その他」行で共用する唯一の定義。
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// `error_recovery_help!()` を使う。
macro_rules! error_recovery_help {
    () => {
        "エラー時は F5 再読込 / 親フォルダへ移動 / 名前変更で対処"
    };
}

/// エラー復帰の正規表記（AL05）。F1 / README の同期判定に使う。
pub const ERROR_RECOVERY_HELP: &str = error_recovery_help!();

const _: () = assert!(ERROR_RECOVERY_HELP.len() == error_recovery_help!().len());

/// DESIGN §6.4 の読み込み失敗文言（一覧中央の overlay 専用）。
///
/// `core::FsError` のステータス文言（「見つかりません」/「アクセスが拒否されました」）は
/// 通知側で維持し、ユーザーが次に取れる操作を添える overlay でのみ DESIGN 規定の
/// 「削除されました」/「アクセスできません」へ寄せる。
pub const LOAD_ERROR_NOT_FOUND_DISPLAY: &str = "削除されました";
pub const LOAD_ERROR_PERMISSION_DISPLAY: &str = "アクセスできません";

/// 一覧の空き領域（行以外）を右クリックしたときの専用メニュー項目。
/// 行メニューにはない「新規フォルダ／再読込」だけを並べる（DESIGN §3.2 / AC-12）。
pub const EMPTY_AREA_MENU_NEW_FOLDER: &str = "新規フォルダ";
pub const EMPTY_AREA_MENU_RELOAD: &str = "再読込 (F5)";

/// タブ右クリックメニューの項目とツールバーの設定ボタンツールチップ。
pub const TAB_MENU_NEW_TAB: &str = "新しいタブ (Ctrl+T)";
pub const TAB_MENU_DUPLICATE: &str = "タブを複製";
pub const TAB_MENU_RESTORE_CLOSED: &str = "閉じたタブを復元 (Ctrl+Shift+T)";
pub const TAB_MENU_COPY_PATH: &str = "パスをコピー";
pub const TAB_MENU_OPEN_TERMINAL: &str = "ターミナルで開く";
pub const TAB_MENU_CLOSE: &str = "タブを閉じる";
pub const TAB_MENU_CLOSE_OTHERS: &str = "他のタブを閉じる";
pub const TAB_MENU_CLOSE_LEFT: &str = "左側のタブを閉じる";
pub const TAB_MENU_CLOSE_RIGHT: &str = "右側のタブを閉じる";
pub const TOOLBAR_SETTINGS_TOOLTIP: &str = "設定 (Ctrl+,)";

// ---------------------------------------------------------------------------
// AC07 / AC08 / AC09: 追加の正規文言
//
// このブロックは 280 行目より前（本ファイルの所有範囲）に置く。280 行目以降は
// 別エージェントが所有するため、既存の `LOAD_ERROR_HINT` / ステータス定数や
// 末尾の `mod tests` はここでは変更しない。
// ---------------------------------------------------------------------------

/// 設定ダイアログにテキスト入力欄があるタブの注記（AC09）。
///
/// F1 ヘルプと `app/README.md` で同じ条件を案内するための唯一の定義。
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// `settings_input_fields_note!()` を使う。
macro_rules! settings_input_fields_note {
    () => {
        "入力欄はショートカット / ターミナルタブのみ"
    };
}

/// 入力欄タブ注記の正規表記（AC09）。F1 / README の同期判定に使う。
pub const SETTINGS_INPUT_FIELDS_NOTE: &str = settings_input_fields_note!();

const _: () = assert!(SETTINGS_INPUT_FIELDS_NOTE.len() == settings_input_fields_note!().len());

/// キーマップ入力の正規形式ヒント（AC08）。
///
/// Alt+K ダイアログ（空白区切り）と設定カード（`=` 区切り）の両方で同じ
/// 「アクション名 + コード」形式を案内するための唯一の定義。設定カードの
/// 不正入力通知（`main.rs::settings_save` の `STATUS_KEYMAP_INVALID_PREFIX`
/// 経由）でもこの文言を併記する。`concat!` は定数識別子を受け付けないので、
/// 静的文字列へ埋め込む場合は `keymap_format_hint!()` を使う。
macro_rules! keymap_format_hint {
    () => {
        "形式: アクション名 コード または unbind アクション名（例: open_preview ctrl+shift+p）。設定カードでは 操作=キー も可（例: open_preview=ctrl+shift+p）"
    };
}
pub(crate) use keymap_format_hint;

/// キーマップ形式ヒントの正規表記（AC08）。設定カードの入力欄・エラー通知の
/// 同期判定に使う。
pub const KEYMAP_FORMAT_HINT: &str = keymap_format_hint!();

const _: () = assert!(KEYMAP_FORMAT_HINT.len() == keymap_format_hint!().len());

/// 読み込み失敗時の復帰案内（AC07）。ビューごとに有効なキーが異なるため、
/// `empty_state_message` は `ViewSource` でこの 3 つを選ぶこと。
///
/// ディレクトリ表示では `Ctrl+L`（OpenLocation）が有効なので、既存の
/// [`LOAD_ERROR_HINT`] をそのまま共用する（355 行目の定義は変更しない）。
pub const LOAD_ERROR_HINT_DIRECTORY: &str = LOAD_ERROR_HINT;
/// ゴミ箱ビューから一覧へ戻るための復帰案内（AE05）。
///
/// 読み込み失敗時（`LOAD_ERROR_HINT_TRASH`）と空状態（`EMPTY_TRASH`、
/// 280 行目以降は core 所有）が同じ導線を案内するための唯一の定義。
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// `trash_exit_hint!()` を使う。
macro_rules! trash_exit_hint {
    () => {
        "Alt+← または Backspace で一覧へ戻る"
    };
}
/// ゴミ箱ビューでは `Ctrl+L` が拒否され、Esc は操作キャンセル（未操作なら
/// no-op）のため一覧へ戻らない。実際に `exit_trash` を呼ぶ Alt+← / Backspace
/// （main.rs）を案内する（AE05 で Backspace を追加）。
pub const LOAD_ERROR_HINT_TRASH: &str = concat!("F5 で", reload_word!(), " / ", trash_exit_hint!());
/// 検索ビューでは `Ctrl+L` がキー許可リストになく、Esc で閉じるのが復帰導線。
/// F5 は一覧の再読込ではなくクエリの再実行なので「再検索」と案内する（AF02、
/// `STATUS_SEARCH_STALE` と同じ語）。
pub const LOAD_ERROR_HINT_SEARCH: &str = "F5 で再検索 / Esc で閉じる";

/// ゴミ箱の復帰案内の正規表記（AE05）。F1 / README / 空状態の同期判定に使う。
pub const TRASH_EXIT_HINT: &str = trash_exit_hint!();

/// `main.rs` の rewiring が未適用でも `-D warnings` の dead_code を出さない。
/// 呼び出し側が3定数を使い始めた後も、この参照は無害に残る。
const _: () = assert!(!LOAD_ERROR_HINT_DIRECTORY.is_empty());
const _: () = assert!(!LOAD_ERROR_HINT_TRASH.is_empty());
const _: () = assert!(!LOAD_ERROR_HINT_SEARCH.is_empty());
const _: () = assert!(TRASH_EXIT_HINT.len() == trash_exit_hint!().len());
const _: () = assert!(
    LOAD_ERROR_HINT_TRASH.len()
        == concat!("F5 で", reload_word!(), " / ").len() + TRASH_EXIT_HINT.len()
);

// ---------------------------------------------------------------------------
// AK08-AK12: ダイアログ / バー / オーバーレイの固定ヒント
//
// main.rs のインラインリテラルをここへ集約する。呼び出し側が参照する前に
// 空文字列や文言の変化を検出できるよう、定数アサーションとテストを併設する。
// ---------------------------------------------------------------------------

/// 操作履歴ダイアログのフッター案内（AK08）。
pub const HISTORY_DIALOG_FOOTER_HINT: &str = "Ctrl+Shift+U / Esc で閉じる（読み取り専用）";
/// 操作履歴ダイアログの「元に戻す」ボタン（AW25）。
///
/// 履歴行自体は読み取り専用だが、最新の操作を取り消す導線をボタンで提供する。
pub const HISTORY_UNDO_BUTTON_LABEL: &str = "元に戻す";
/// 操作履歴ダイアログの「やり直す」ボタン（AX07）。
///
/// 履歴にやり直せる操作が表示される以上、ポインタでも実行できる導線が必要。
pub const HISTORY_REDO_BUTTON_LABEL: &str = "やり直す";
/// 場所入力バーの操作案内（AK09）。
pub const LOCATION_BAR_HINT: &str = "Enter で移動 / Esc で閉じる";
/// F1 ヘルプオーバーレイのフッター案内（AK10）。
pub const HELP_OVERLAY_FOOTER_HINT: &str = "F1 / Esc で閉じる（一覧はスクロールできます）";
/// プロパティダイアログの読み取り専用案内（AK11）。
pub const PROPERTIES_READ_ONLY_HINT: &str = "Esc で閉じる（読み取り専用）";
/// 検索バーの通常時の操作案内（AK12）。
pub const SEARCH_BAR_HINT: &str = "Enter で検索 / Esc で閉じる";
/// 検索実行中に検索バーへ表示するラベル（AK12）。
pub const SEARCH_IN_PROGRESS_LABEL: &str = "検索中…";
/// プレビューオーバーレイのフッター案内（AM02）。
pub const PREVIEW_OVERLAY_FOOTER_HINT: &str =
    "↑/↓ で前後のファイル、Ctrl+Enter で新タブ、Space / F3 / Esc で閉じる（読み取り専用）";
/// あいまいジャンプオーバーレイのフッター案内（AM02）。
pub const FUZZY_JUMP_OVERLAY_FOOTER_HINT: &str = "↑/↓ で選択 / Enter で移動 / Esc で閉じる";
/// プレビューの画像デコード失敗時に `Img::with_fallback` が描画する文言（BC03）。
pub const PREVIEW_IMAGE_FALLBACK_LABEL: &str = "画像を表示できません";

const _: () = assert!(!HISTORY_DIALOG_FOOTER_HINT.is_empty());
const _: () = assert!(!HISTORY_UNDO_BUTTON_LABEL.is_empty());
const _: () = assert!(!HISTORY_REDO_BUTTON_LABEL.is_empty());
const _: () = assert!(!LOCATION_BAR_HINT.is_empty());
const _: () = assert!(!HELP_OVERLAY_FOOTER_HINT.is_empty());
const _: () = assert!(!PROPERTIES_READ_ONLY_HINT.is_empty());
const _: () = assert!(!SEARCH_BAR_HINT.is_empty());
const _: () = assert!(!SEARCH_IN_PROGRESS_LABEL.is_empty());
const _: () = assert!(!PREVIEW_OVERLAY_FOOTER_HINT.is_empty());
const _: () = assert!(!FUZZY_JUMP_OVERLAY_FOOTER_HINT.is_empty());
const _: () = assert!(!PREVIEW_IMAGE_FALLBACK_LABEL.is_empty());

// ---------------------------------------------------------------------------
// AI01 / AI02 / AI04 / AI06 / AI07: F1 ・ README ・ 設定カードの共通文言
//
// 280 行目以降は別エージェントが所有するため、正規定義はすべてここに置く。
// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
// 同名のマクロを使う（他ファイルからは `pub(crate) use` されたものを参照）。
// ---------------------------------------------------------------------------

/// Ctrl+クリック / Shift+クリック の選択動作（AI04）。
///
/// F1 の旧文言「追加選択」は Ctrl+クリックがトグル動作であることを誤って
/// 示していた。README の「個別トグル」を正規とし、F1 も同じ語に揃える。
macro_rules! mouse_selection_click_description {
    () => {
        "個別トグル / 範囲選択"
    };
}
pub const MOUSE_SELECTION_CLICK_DESCRIPTION: &str = mouse_selection_click_description!();

/// ドラッグ&ドロップの対象（AI01 / AI04）。
///
/// ファイル行や空き領域へドロップした場合はカレントディレクトリへコピー
/// される（README のドラッグ&ドロップ節と `main.rs` の実装が根拠）。
macro_rules! mouse_drag_drop_description {
    () => {
        "OS からコピー / フォルダ行へドロップでそのフォルダへ / OS へドラッグ"
    };
}
pub const MOUSE_DRAG_DROP_DESCRIPTION: &str = mouse_drag_drop_description!();

/// ミドルクリックで開くタブの対象（AI01 / AI04）。
///
/// `main.rs::middle_click_tab_dir` はディレクトリ行ならそのフォルダ、
/// ファイル行ならカレントディレクトリを返す。旧 F1 行「行のフォルダを…」は
/// 後者を落としていたので、README の正確な記述を正規とする。
macro_rules! mouse_middle_click_description {
    () => {
        "行 / グリッドセルを新しいタブで開く（フォルダ行はそのフォルダ、それ以外は現在のディレクトリ）"
    };
}
pub const MOUSE_MIDDLE_CLICK_DESCRIPTION: &str = mouse_middle_click_description!();

/// キーマップの一括リセットに関する案内（AI06 / AI10）。
///
/// `KeyMap::reset` に UI は配線されておらず、ボタンも存在しない。
/// F1 の Alt+K 行・設定ダイアログのショートカットタブ・README で共用する。
/// F1 は設定ダイアログ内で無効（Esc / F1 がダイアログに吸われる）ため、
/// ダイアログ内の入力ヒントがアプリ内で唯一の手掛かりになる。
macro_rules! keymap_reset_guidance {
    () => {
        "一括リセットのボタンはありません（KeyMap::reset は UI 未配線）。全既定へ戻す場合は設定ファイルの keymap を [] にするか、アクションごとに unbind してください"
    };
}
pub(crate) use keymap_reset_guidance;
pub const KEYMAP_RESET_GUIDANCE: &str = keymap_reset_guidance!();

/// AZ08: Alt+K ダイアログの脚文にも同じ一括リセット未配線の案内を出す。
/// 設定カード側の入力ヒントとこの定数は共通マクロから生成されるため、
/// 文言が片方だけ古くなることはない。F1 はダイアログ内で無効なので、
/// ダイアログ内の脚文が唯一の手掛かりになる。
pub const KEYMAP_DIALOG_FOOTER_GUIDANCE: &str = keymap_reset_guidance!();
const _: () = assert!(KEYMAP_DIALOG_FOOTER_GUIDANCE.len() == KEYMAP_RESET_GUIDANCE.len());

/// ターミナル設定欄の説明（AI07）。
///
/// この欄が F4 で起動するコマンドを設定するものであることを明示する。
/// F4 行・Alt+T 行・設定ダイアログのターミナルタブ・README で共用する。
macro_rules! terminal_command_description {
    () => {
        "F4 で開くターミナルの起動コマンドを設定（選択中のフォルダを作業ディレクトリとして起動、空欄で無効化）"
    };
}
pub(crate) use terminal_command_description;
pub const TERMINAL_COMMAND_DESCRIPTION: &str = terminal_command_description!();

/// 読み取り専用セッションで設定ダイアログのフッターに表示する文言（AJ07）。
///
/// 保存ボタンが無効であることと、変更が永続化されないことを明示する。
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// `settings_read_only_footer!()` を使う。
macro_rules! settings_read_only_footer {
    () => {
        "この設定は読み取り専用です（保存は行われません）"
    };
}
pub(crate) use settings_read_only_footer;
pub const SETTINGS_READ_ONLY_FOOTER: &str = settings_read_only_footer!();

/// 読み取り専用セッションで個人化ページに表示する保存先の注記（AJ09）。
///
/// 通常時に表示する `~/.config/.../settings.json` への保存案内と排他に使う。
macro_rules! settings_read_only_save_note {
    () => {
        "現在は読み取り専用のため保存されません"
    };
}
pub(crate) use settings_read_only_save_note;
pub const SETTINGS_READ_ONLY_SAVE_NOTE: &str = settings_read_only_save_note!();

/// 読み取り専用時の配色注記（AJ09）。通常時の「変更は保存時に反映されます」は
/// 保存できないセッションでは誤解を招くため、連動関係だけを案内する。
macro_rules! settings_read_only_palette_note {
    () => {
        "配色はテーマ設定に連動します（保存は行われません）"
    };
}
pub(crate) use settings_read_only_palette_note;
pub const SETTINGS_READ_ONLY_PALETTE_NOTE: &str = settings_read_only_palette_note!();

/// 検索履歴 / 保存検索チップの操作案内（AJ10）。
///
/// `app/README.md` の検索履歴・保存検索節と F1 ヘルプで共用する。
macro_rules! search_history_chips_description {
    () => {
        "検索語は設定に最大 10 件保存し、うち直近 8 件を検索欄が空のとき「最近の検索:」チップとして表示。保存検索は「保存検索:」欄に名前を入力して「保存」、最大 50 件を settings.json に保存。チップをクリックで呼び出し、「×」で削除（同名は上書き）"
    };
}
pub(crate) use search_history_chips_description;
pub const SEARCH_HISTORY_CHIPS_DESCRIPTION: &str = search_history_chips_description!();

/// 列幅の変更先案内（AP03 / BN07）。
///
/// 列幅は一覧ヘッダの列境界をドラッグすれば GUI で変更でき、自動保存される。
/// 設定 UI は保存済みの値を表示するが、そこから編集はしない。上級者向けの
/// settings.json 直接編集も「可能」として併記するが、主導線はドラッグである。
/// F1 の「一覧の列」行と設定ダイアログのファイルタブ行で共用する。
macro_rules! column_width_settings_note {
    () => {
        "幅は一覧ヘッダの列境界をドラッグして変更でき、自動保存されます。上級者は settings.json の column_prefs.widths を直接編集することも可能"
    };
}
pub(crate) use column_width_settings_note;
pub const COLUMN_WIDTH_SETTINGS_NOTE: &str = column_width_settings_note!();

/// 最後の 1 列を非表示にできない旨の注記（AQ07）。
///
/// F1 の「一覧の列」行と設定ダイアログのファイルタブ行で共用する唯一の定義。
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// `last_column_visibility_note!()` を使う。
macro_rules! last_column_visibility_note {
    () => {
        "最後の 1 列は非表示にできません"
    };
}
pub(crate) use last_column_visibility_note;
pub const LAST_COLUMN_VISIBILITY_NOTE: &str = last_column_visibility_note!();

const _: () =
    assert!(MOUSE_SELECTION_CLICK_DESCRIPTION.len() == mouse_selection_click_description!().len());
const _: () = assert!(MOUSE_DRAG_DROP_DESCRIPTION.len() == mouse_drag_drop_description!().len());
const _: () =
    assert!(MOUSE_MIDDLE_CLICK_DESCRIPTION.len() == mouse_middle_click_description!().len());
const _: () = assert!(KEYMAP_RESET_GUIDANCE.len() == keymap_reset_guidance!().len());
const _: () = assert!(TERMINAL_COMMAND_DESCRIPTION.len() == terminal_command_description!().len());
const _: () = assert!(SETTINGS_READ_ONLY_FOOTER.len() == settings_read_only_footer!().len());
const _: () = assert!(SETTINGS_READ_ONLY_SAVE_NOTE.len() == settings_read_only_save_note!().len());
const _: () =
    assert!(SETTINGS_READ_ONLY_PALETTE_NOTE.len() == settings_read_only_palette_note!().len());
const _: () =
    assert!(SEARCH_HISTORY_CHIPS_DESCRIPTION.len() == search_history_chips_description!().len());
const _: () = assert!(COLUMN_WIDTH_SETTINGS_NOTE.len() == column_width_settings_note!().len());
const _: () = assert!(LAST_COLUMN_VISIBILITY_NOTE.len() == last_column_visibility_note!().len());

/// 設定ダイアログのタブ直接移動キーの正規表記（Y05）。
///
/// フッターのキー凡例・F1 ヘルプ・README で同じ表記を使うための唯一の定義。
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// 下の `settings_tab_jump_keys!()` を使う（入力ガード注記と同じ方式）。
macro_rules! settings_tab_jump_keys {
    () => {
        "Alt+1〜5"
    };
}
pub(crate) use settings_tab_jump_keys;

/// AG02: `reload_word!()` は他モジュール（設定 UI の保存ボタン等）からも
/// 静的文字列へ埋め込むために使うため、クレート内へ再エクスポートする。
/// マクロ定義自体は所有範囲外（105 行目）にあり、ここでは再エクスポートのみ。
pub(crate) use reload_word;

/// タブ直接移動キーの正規表記（Y05）。F1 / フッター / README の同期判定に使う。
pub const SETTINGS_TAB_JUMP_KEYS: &str = settings_tab_jump_keys!();

/// 定数と `concat!` 用リテラルが同じ長さであることをコンパイル時に確認する。
const _: () = assert!(SETTINGS_TAB_JUMP_KEYS.len() == settings_tab_jump_keys!().len());

/// 未保存変更の破棄警告の唯一の定義（AB12 / AR01）。
///
/// 設定ダイアログの Esc 案内には既に `settings_escape_hint!()` に破棄警告が
/// 含まれる。AR01 で零命中ヒントが × クリア案内へ変わったため、このマクロは
/// 定数定義のみで使用し、他モジュールへの再エクスポートは不要になった。
macro_rules! unsaved_changes_discard_note {
    () => {
        "（未保存変更があると破棄されます）"
    };
}

/// 未保存変更の破棄警告の正規表記（AB12）。同期判定に使う。
pub const UNSAVED_CHANGES_DISCARD_NOTE: &str = unsaved_changes_discard_note!();

/// 定数と `concat!` 用リテラルが同じ長さであることをコンパイル時に確認する。
const _: () = assert!(UNSAVED_CHANGES_DISCARD_NOTE.len() == unsaved_changes_discard_note!().len());

/// 設定ダイアログの Esc キーの正規案内（AF10）。
///
/// 実際の挙動は「保存せず閉じる」で、未保存変更は破棄される。F1 ヘルプ・
/// 設定ダイアログのフッター凡例・app/README の3箇所で同じ文言を使うための
/// 唯一の定義。`concat!` は定数識別子を受け付けないので、静的文字列へ
/// 埋め込む場合は `settings_escape_hint!()` を使う。
/// 他のダイアログの `DIALOG_FOOTER_HINT`（280 行目以降、core 所有）は
/// 「Esc でキャンセル」のまま扱いを分ける。
macro_rules! settings_escape_hint {
    () => {
        "Esc で閉じる（未保存変更は破棄）"
    };
}
pub(crate) use settings_escape_hint;

/// 設定ダイアログの Esc 案内の正規表記（AF10）。F1 / フッター / README の同期判定に使う。
pub const SETTINGS_ESCAPE_HINT: &str = settings_escape_hint!();

const _: () = assert!(SETTINGS_ESCAPE_HINT.len() == settings_escape_hint!().len());

/// 予約キーを列挙した正規の案内文（Z07）。
///
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// `reserved_keys_note!()` を使う（入力ガード注記と同じ方式）。HELP_SECTIONS
/// より前に定義するのは Rust の macro_rules! が定義順に効くため。
macro_rules! reserved_keys_note {
    () => {
        "escape / f1 は予約キーです（, も Ctrl+, 固定のため予約キー）"
    };
}
pub(crate) use reserved_keys_note;

/// F1 ヘルプの共通注記と設定行の説明で共用する、ディレクトリ表示限定の文言
/// （AD06）。`concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む
/// 場合は `directory_view_only_note!()` を使う。
macro_rules! directory_view_only_note {
    () => {
        "一部のキーはディレクトリ表示でのみ有効です"
    };
}
pub(crate) use directory_view_only_note;

/// ディレクトリ表示限定注記の正規表記。F1 / 設定行の同期判定に使う。
pub const DIRECTORY_VIEW_ONLY_NOTE: &str = directory_view_only_note!();

const _: () = assert!(DIRECTORY_VIEW_ONLY_NOTE.len() == directory_view_only_note!().len());

/// ダイアログ共通フッターのキー案内（Z09）。
/// ターミナル起動コマンド / キーマップ / 名前変更の 3 つのダイアログで
/// 同じ文言を使う唯一の定義。F1 ヘルプ（「設定ダイアログ」/ Alt+K 行）と
/// README の「Enter で保存 / Esc でキャンセル」に合わせる。
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// `dialog_footer_hint!()` を使う（入力ガード注記と同じ方式）。
/// AG03: Alt+K 行からも埋め込むため、定義を F1 ヘルプより前に置く
/// （macro_rules! は定義順に効く）。
macro_rules! dialog_footer_hint {
    () => {
        "Enter で保存 / Esc でキャンセル"
    };
}

// ---------------------------------------------------------------------------
// 空状態・読み込み
// ---------------------------------------------------------------------------

/// Empty-state title + optional hint per listing source.
pub const EMPTY_TRASH: (&str, &str) = (
    "ゴミ箱は空です",
    concat!(
        "削除した項目はここに表示されます（完全削除は未対応）。",
        trash_exit_hint!()
    ),
);
pub const EMPTY_SEARCH: (&str, &str) = (
    "一致する項目がありません",
    "検索語や絞り込みを変更して Enter（Esc で閉じる）",
);
pub const EMPTY_DIRECTORY: (&str, &str) = (
    "このフォルダは空です",
    "ここにファイルをドロップするか、Ctrl+Shift+N で新規フォルダ / Ctrl+V で貼り付け",
);
pub const EMPTY_FILTERED: (&str, &str) = (
    "絞り込みで全て除外されました",
    "種別や拡張子、名前（Ctrl+Shift+F）の条件を変更してください",
);
// AG10: サイドバーの空セクション用文言を既存の EMPTY_* と同じ場所に集約する。
// 描画側は空セクションを is_empty() で丸ごと非表示にする設計のため、現時点では
// 未使用（`-D warnings` を通すため下方の assert! で参照を保持する）。
/// 最近使った項目が空のときのサイドバー文言。
pub const EMPTY_RECENT: (&str, &str) = (
    "最近使った項目はありません",
    "フォルダを開くとここに表示されます",
);
/// ブックマークが空のときのサイドバー文言。
pub const EMPTY_BOOKMARKS: (&str, &str) = (
    "ブックマークはありません",
    "Ctrl+D で現在のフォルダをブックマークできます",
);
/// ドライブが見つからないときのサイドバー文言。
pub const EMPTY_DRIVE: (&str, &str) = (
    "ドライブが見つかりません",
    "ドライブの接続を確認してください",
);
const _: () = assert!(!EMPTY_RECENT.0.is_empty() && !EMPTY_RECENT.1.is_empty());
const _: () = assert!(!EMPTY_BOOKMARKS.0.is_empty() && !EMPTY_BOOKMARKS.1.is_empty());
const _: () = assert!(!EMPTY_DRIVE.0.is_empty() && !EMPTY_DRIVE.1.is_empty());
pub const LOADING: &str = "読み込み中…";
/// Recovery hint shown under a load error in the empty-state overlay (U-20).
pub const LOAD_ERROR_HINT: &str = concat!("F5 で", reload_word!(), " / Ctrl+L で別のパスへ移動");
/// Hidden-files-only empty state (T13): `{count}` is replaced by
/// [`empty_hidden_only`]. The recovery key `Ctrl+H` lives here, next to the
/// other empty-state hints, so it can be checked by the same regression test.
pub const EMPTY_HIDDEN_ONLY: &str = "隠しファイル {count} 件を非表示にしています（Ctrl+H で表示）";

/// Render the hidden-files-only empty-state message (T13).
///
/// `format!` requires a literal format string, so a `const` template cannot be
/// passed to it directly; the caller should use this helper instead.
pub fn empty_hidden_only(count: usize) -> String {
    EMPTY_HIDDEN_ONLY.replace("{count}", &count.to_string())
}
/// Hidden-files-only empty state in Trash view (V13): `Ctrl+H` is rejected by
/// `toggle_hidden` while Trash is open, so the hint must tell the user to leave
/// Trash first instead of suggesting a chord that cannot work here.
pub const EMPTY_HIDDEN_ONLY_TRASH: &str =
    "隠しファイル {count} 件が非表示です（ゴミ箱を出て Ctrl+H で表示）";

/// Render the Trash hidden-files-only empty-state message (V13).
pub fn empty_hidden_only_trash(count: usize) -> String {
    EMPTY_HIDDEN_ONLY_TRASH.replace("{count}", &count.to_string())
}

// ---------------------------------------------------------------------------
// 実行時値と組み合わせる正規の単語（model.rs の整形関数から参照）
// ---------------------------------------------------------------------------

// 呼び出し側（model.rs）への適用済み。単語を変更するときは下の整合性テストと
// 実際の表示（`種類` 列・ステータスバーの相対時刻）を併せて確認する。
/// Placeholder for unavailable metadata（P1-02 で core へ移動、既存テスト用に保持）。
#[allow(dead_code)]
pub const VALUE_UNKNOWN: &str = "-";
/// Canonical cancel label. Do not use the English `cancel` in prompt buttons.
pub const LABEL_CANCEL: &str = "キャンセル";

/// ダイアログ共通フッターのキー案内（Z09）の正規定数。
/// ターミナル起動コマンド / キーマップ / 名前変更の 3 つのダイアログで共用し、
/// F1 ヘルプ（「設定ダイアログ」/ Alt+K 行）と README の表記に合わせる。
/// `concat!` は定数識別子を受け付けないので、静的文字列へ埋め込む場合は
/// 上の `dialog_footer_hint!()` を使う（AG03 で定義を F1 より前に移動）。
pub const DIALOG_FOOTER_HINT: &str = dialog_footer_hint!();

/// AT01: 読み取り専用セッション向けのダイアログ脚文。
/// Alt+T（ターミナル起動コマンド）と Alt+K（キーマップ）のダイアログは
/// ダイアログ自体を開いたまま、確定しても `save_settings()` が何も書き込まない
/// ため、「Enter で保存」を含まない案内を表示する。共通フッター
/// [`DIALOG_FOOTER_HINT`] と区別するため、専用の定数として定義する。
pub const DIALOG_FOOTER_HINT_READ_ONLY: &str =
    "Esc でキャンセル（読み取り専用のため保存は行われません）";

/// ブックマークラベル編集ダイアログ専用の追記案内（AF03）。
/// 空文字で確定するとラベル削除になることを示すため、共通フッター
/// [`DIALOG_FOOTER_HINT`] に続けて表示する。参照側は
/// `format!("{DIALOG_FOOTER_HINT} / {DIALOG_FOOTER_DELETE_SUFFIX}")` と組み立て、
/// 共通文言を二重定義しない。
pub const DIALOG_FOOTER_DELETE_SUFFIX: &str = "空にして確定すると削除";

/// 定数と `concat!` 用リテラルが同じ長さであることをコンパイル時に確認する。
const _: () = assert!(DIALOG_FOOTER_HINT.len() == dialog_footer_hint!().len());
const _: () = assert!(!DIALOG_FOOTER_HINT_READ_ONLY.is_empty());

/// `種類` 列のラベル（P1-02 で core へ移動、既存テスト用に保持）。
#[allow(dead_code)]
pub const KIND_FOLDER: &str = "フォルダ";
#[allow(dead_code)]
pub const KIND_LINK: &str = "リンク";
#[allow(dead_code)]
pub const KIND_NONE: &str = "—";

/// AJ02: `ops::validate_file_name` の入力エラー文言。
/// F2 名前変更ダイアログの検証エラーは、表示文言と色分類を一箇所で固定する
/// ため、ここで定義する 6 定数へ集約する（`STATUS_ERROR_MARKERS` と
/// 非空在庫にも登録済み）。動的な名前が入る Windows 予約名だけは接頭辞と
/// 接尾に分け、呼び出し側が `format!` で組み立てる。
/// リネーム入力検証の文言（P1-02: core と同じ値を維持）。
pub const STATUS_RENAME_INVALID_EMPTY: &str = "名前が空です";
pub const STATUS_RENAME_INVALID_DOT: &str = "`.` と `..` は名前として使えません";
pub const STATUS_RENAME_INVALID_SEPARATOR: &str = "名前にパス区切り文字は使えません";
pub const STATUS_RENAME_INVALID_NUL: &str = "名前に NUL 文字は使えません";
pub const STATUS_RENAME_INVALID_RESERVED_PREFIX: &str = "Windows の予約名は使えません: ";
pub const STATUS_RENAME_INVALID_CHAR: &str = "Windows で使えない文字が含まれています";

/// 相対時刻の単語。`gfe_core::strings` が正規定義（P1-02）。
/// app 側の既存テストが参照するため re-export する。
#[allow(unused_imports)]
pub use gfe_core::strings::{
    AGE_DAYS_SUFFIX, AGE_FUTURE, AGE_HOURS_SUFFIX, AGE_JUST_NOW, AGE_MINUTES_SUFFIX,
    AGE_YEARS_SUFFIX,
};

// ---------------------------------------------------------------------------
// BC02 / BC03 / BC04: preview safety source guards.
// ---------------------------------------------------------------------------

mod help;
mod status;

pub use help::*;
pub use status::*;

#[cfg(test)]
mod dialog_and_bar_hint_tests;
#[cfg(test)]
mod preview_safety_source_guard_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod view_hint_and_keymap_format_tests;
