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
// ステータスバー（共通・タブ・ゴミ箱）
// ---------------------------------------------------------------------------

/// Frequently used fixed status-bar messages.
pub const STATUS_CHANGED: &str = "変更を検出しました";
/// Shown when a search snapshot cannot be refreshed automatically.
pub const STATUS_SEARCH_STALE: &str = "変更を検出しました（再検索が必要です / F5 で再検索）";
pub const STATUS_TABS_ONLY_DIRECTORY: &str = "タブはディレクトリ表示でのみ操作できます";
pub const STATUS_BOOKMARKS_ONLY_DIRECTORY: &str =
    "ブックマークはディレクトリ表示でのみ操作できます";
/// ディレクトリ表示以外のビューで機能を拒否するときの共通通知（N03）。
/// 「〜できます / 〜使えます」は肯定形に見えるが、文脈上は拒否なので warning に分類する。
pub const STATUS_PREVIEW_ONLY_DIRECTORY: &str = "プレビューはディレクトリ表示でのみ使えます";
pub const STATUS_LOCATION_ONLY_DIRECTORY: &str = "パス入力はディレクトリ表示でのみ使えます";
pub const STATUS_FUZZY_JUMP_ONLY_DIRECTORY: &str =
    "クイックジャンプはディレクトリ表示でのみ使えます";
pub const STATUS_PROPERTIES_ONLY_DIRECTORY: &str = "プロパティはディレクトリ表示でのみ表示できます";
pub const STATUS_SEARCH_ONLY_DIRECTORY: &str = "検索はディレクトリ表示でのみ使えます";
pub const STATUS_LAST_TAB: &str = "最後のタブは閉じられません";
pub const STATUS_TAB_MOVED_LEFT: &str = "タブを左へ移動しました";
pub const STATUS_TAB_MOVED_RIGHT: &str = "タブを右へ移動しました";
pub const STATUS_TRASH_NO_COPY: &str = "ゴミ箱ビューではコピーできません";
pub const STATUS_TRASH_NO_CUT: &str = "ゴミ箱ビューでは切り取りできません";
pub const STATUS_TRASH_NO_PASTE: &str = "ゴミ箱ビューでは貼り付けできません";
pub const STATUS_TRASH_NO_RENAME: &str = "ゴミ箱ビューでは名前を変更できません";
pub const STATUS_TRASH_NO_PURGE: &str = "ゴミ箱内の完全削除は未対応です";
pub const STATUS_TRASH_NO_HIDDEN: &str =
    "ゴミ箱ビューでは隠しファイルの切替はできません（ゴミ箱を出てから Ctrl+H）";
pub const STATUS_TRASH_NO_SORT: &str =
    "ゴミ箱ビューでは並び替えはできません（ゴミ箱を出てから並び替え）";
pub const STATUS_CANCELLING: &str = "キャンセルしています…";
/// コピー / 切り取り / ゴミ箱移動で選択項目がないときの共通通知。
pub const STATUS_NO_SELECTION: &str = "選択項目がありません";
pub const STATUS_NO_CLIPBOARD: &str = "コピー/切り取りした項目がありません";
pub const STATUS_OP_RUNNING: &str = "ファイル操作を実行中です（Esc でキャンセル）";
pub const STATUS_DROP_ONLY_DIRECTORY: &str = "ドロップはディレクトリ表示でのみ使えます";
pub const STATUS_DROP_NO_DESTINATION: &str = "ドロップ先のフォルダが見つかりません";
pub const STATUS_DROP_SAME_DIRECTORY: &str = "同じフォルダのためコピーしません";
pub const STATUS_DROP_NOT_FOUND: &str = "ドロップされた項目が見つかりません";
pub const STATUS_DROP_EMPTY: &str = "ドロップされた項目がありません";
pub const STATUS_TRASH_LOADING: &str = "ゴミ箱を読み込んでいます…";
pub const STATUS_FOLDER_CREATING: &str = "フォルダを作成中…";
/// BN02: キーボードの新規フォルダ操作が Directory ビュー外で拒否された通知。
/// 既存の「〜はディレクトリ表示でのみ使えます」系と同じ文形で colour 分類も共用する。
pub const STATUS_NEW_FOLDER_ONLY_DIRECTORY: &str = "新規フォルダはディレクトリ表示でのみ使えます";

/// Repeated format-string prefixes (the dynamic suffix stays at the call site).
pub const STATUS_TARGET_GONE: &str = "移動先が存在しません";
pub const STATUS_PATH_GONE: &str = "対象が存在しません";
/// サイドバーの登録済み場所が消えたときのツールチップ（T09）。
/// `F5` での再確認を案内する固定文言を一箇所に集約する。
pub const STATUS_PLACE_GONE_HINT: &str = "フォルダがありません（F5 で再確認）";
pub const STATUS_NOT_DIRECTORY: &str = "ディレクトリではありません";
pub const STATUS_UNDO_FAILED: &str = "元に戻せません";
pub const STATUS_REDO_NO_TARGET: &str = "やり直せません: 対象が存在しません";

// ---------------------------------------------------------------------------
// P08: 拒否文言の正規定義（呼び出し側のインラインリテラルを置き換える）
// ---------------------------------------------------------------------------

/// デバイス / ソケット / FIFO など安全にコピーできない特殊ファイルの拒否。
/// `main.rs::drop_external_into` のインラインリテラルを置き換える。
pub const STATUS_SPECIAL_FILE_NO_COPY: &str = "特殊ファイルのためコピーできません";
/// 切り取り元と貼り付け先が同じフォルダのときの通知（移動版）。
/// `main.rs::paste` のインラインリテラルを置き換える。
pub const STATUS_SAME_DIRECTORY_NO_MOVE: &str = "同じフォルダのため移動しません";
/// ディレクトリ行のプレビュー拒否。`main.rs::open_preview_selected` 用。
pub const STATUS_FOLDER_NO_PREVIEW: &str = "フォルダはプレビューできません";
/// シンボリックリンクのプレビュー拒否。`main.rs::open_preview_selected` と
/// `preview.rs::read_preview` / `read_image_preview` の 3 箇所で共用する。
pub const STATUS_SYMLINK_NO_PREVIEW: &str = "シンボリックリンクはプレビューできません";
/// Ctrl+D のブックマーク切り替えが永続化できないパス（空 / NUL / 非 UTF-8 /
/// サイズ超過）を拒否するときの通知。`main.rs::bookmark_toggle_rejection` が
/// 呼び出す（Q03: 以前は main.rs ローカルだったが、色分類表と一元化した）。
/// T04: 以前の「（非UTF-8）」は 4 つの拒否条件のうち 1 つしか示しておらず、
/// 空パスや NUL 含有では誤った理由を表示していた。全条件に共通する
/// 「保存できない形式」という表現に改める。
pub const STATUS_BOOKMARK_NOT_PERSISTABLE: &str =
    "このパスはブックマークできません（保存できない形式です）";
/// F2 リネームで対象の親ディレクトリが解決できないときの拒否（T03）。
/// `main.rs::confirm_rename` のインラインリテラルを置き換える。
pub const STATUS_RENAME_NO_PARENT: &str = "親ディレクトリがありません";
/// F2 リネームで同名の宛先が既にあるときの拒否接頭辞（T03）。
/// 動的な `{path}` が後続するため接頭辞自体を共有する。
pub const STATUS_RENAME_EXISTS_PREFIX: &str = "既に存在します: ";
/// ゴミ箱ビューでターミナルを開こうとしたときの拒否接頭辞（W01）。
/// `STATUS_CANNOT_OPEN_SUFFIX` と連結して完全な通知を組み立てる。
pub const STATUS_TRASH_NO_TERMINAL_PREFIX: &str = "ゴミ箱ではターミナルを";
/// プレビュー中のファイルの親ディレクトリが解決できないときの拒否接頭辞（W01）。
/// 同じく `STATUS_CANNOT_OPEN_SUFFIX` と連結して使用する。
pub const STATUS_FILE_NO_NEW_TAB_PREFIX: &str = "このファイルは新しいタブで";

// ---------------------------------------------------------------------------
// 操作完了サマリ
// ---------------------------------------------------------------------------

/// Suffixes used to summarize a completed file operation.
pub const OP_FILES_SUFFIX: &str = "ファイル";
pub const OP_DIRS_SUFFIX: &str = "フォルダ";
pub const OP_SKIPPED_SUFFIX: &str = "件スキップ";
pub const OP_DONE_SUFFIX: &str = "しました";

// ---------------------------------------------------------------------------
// F6-36 エラー・ステータスメッセージ（main.rs の status 通知で使用）
// ---------------------------------------------------------------------------

// aeb687c で main.rs のステータスリテラルは本定数へ移行済み。呼び出し側が
// 参照するため、値を変更すると表示文言に直接反映される。
// 一部の定数は規約データ・予備としてのみ保持され本番コードから参照されないため、
// 個別に dead_code を許可する（下の整合性テストで値の乖離を検出）。

/// エラー表示の共通プレフィクス。空状態ではローディングより優先される。
pub const STATUS_ERROR_PREFIX: &str = "エラー: ";
/// `{verb}しました` に続く一部失敗の括弧。成功を消さず失敗を併記する。
pub const STATUS_PARTIAL_FAILURE_SUFFIX: &str = "しました（一部失敗: ";
/// 成功項目が皆無のときの失敗接尾（`{verb}` に続く）。
pub const STATUS_OP_FAILED_SUFFIX: &str = "できません";
/// 「開けません」系の拒否接尾（N02）。`STATUS_OP_FAILED_SUFFIX` と違い、
/// 「できません」を含まないため単独では成功 green に落ちていた。
/// main.rs の warning マーカーとして登録し、全ての呼び出し側がこれを連結する。
pub const STATUS_CANNOT_OPEN_SUFFIX: &str = "開けません";
/// CLI で渡された起動ディレクトリがフォルダでなかったときの通知（X09）。
/// 以前は main.rs ローカルで「strings.rs は対象外」という陳腐なコメントが
/// 付いていたが、色分類表と一元化するためここへ移動した。
/// 「開けません」は `STATUS_CANNOT_OPEN_SUFFIX`（warning）にも一致するため、
/// 呼び出し側は必ず `STATUS_ERROR_PREFIX` を付け、エラー接頭辞を優先させる。
pub const STATUS_INVALID_CLI_DIR: &str =
    "起動ディレクトリを開けませんでした（フォルダではありません）";
/// スキップ件数通知の開き括弧。`main.rs::transfer_skip_notice` が
/// 「{理由} {N} 件をスキップ」を囲むために使う（T02）。
pub const STATUS_SKIPPED_PREFIX: &str = "（";
/// スキップ件数通知の閉じ括弧。件数に続く「件をスキップ」と一体化させ、
/// コピー／移動／ドロップの 3 箇所で同じ文言になるよう共有する（T02）。
pub const STATUS_SKIPPED_SUFFIX: &str = " 件をスキップ）";
/// スキップ理由のラベル（存在しない項目）。Y02: main.rs のコピー／移動と
/// 外部ドロップの 3 箇所で inline に書かれていた文言をここへ集約する。
pub const STATUS_SKIP_REASON_MISSING: &str = "存在しない項目";
/// スキップ理由のラベル（特殊ファイル）。`STATUS_SKIP_REASON_MISSING` と
/// 同じく `transfer_skip_notice` の理由スロットで共有する（Y02）。
pub const STATUS_SKIP_REASON_SPECIAL: &str = "特殊ファイル";
/// スキップ理由のラベル（転送元と宛先が同じフォルダ）。
/// 混在ケース（他の項目は転送し、同フォルダの項目だけスキップする場合）で
/// `transfer_skip_notice` の理由スロットに渡すための共通定義（Z03）。
/// 全件が同フォルダの場合は専用の `STATUS_SAME_DIRECTORY_NO_MOVE` /
/// `STATUS_DROP_SAME_DIRECTORY` が使われる。
pub const STATUS_SKIP_REASON_SAME_DIRECTORY: &str = "同じフォルダ";
/// 操作中止の完了通知（進行中の `STATUS_CANCELLING` とは別フェーズ）。
pub const STATUS_CANCELLED: &str = "キャンセルしました";
/// 進行中通知の接尾（`{verb}` に続く）。
pub const STATUS_OP_IN_PROGRESS_SUFFIX: &str = "中…（Esc でキャンセル）";
/// バイト進捗が 100% に達したときの補足（`{verb}` に続く）。
/// コピー／移動のバイト転送は完了済みで、コピー先の検証（BA01）が続くことを
/// 明示する。検証は通知を出さないため、何もしないと 100% で停止したように見える
/// （BB07）。括弧は呼び出し側が付ける。
pub const STATUS_TRANSFER_VERIFY_SUFFIX: &str = "完了、検証中…";
/// キャンセル可能な操作中に表示する括弧内の案内（K05）。
/// `STATUS_OP_RUNNING` / `STATUS_OP_IN_PROGRESS_SUFFIX` と、main.rs の
/// 「…しています」系ステータスが同じ文言を共有するための唯一の定義。
pub const STATUS_CANCEL_HINT: &str = "（Esc でキャンセル）";

/// 再スキャン失敗。後続の `STATUS_CHANGED` で上書きしない（R6-A-04）。
/// V14: 失敗だけで終わらせず、手動での復帰操作（F5）を案内する。
/// AQ15: 「再読込」は `reload_word!()` を通し、F1 / README / 読み込み失敗
/// ヒントと同じ語を必ず共用する（値自体は従来と同じ）。
pub const STATUS_RESCAN_FAILED: &str =
    concat!("再スキャンに失敗しました（F5 で", reload_word!(), "）");
/// 監視の状態表示。`last_error()` がある場合は理由を連結する。
pub const STATUS_WATCH_PREFIX: &str = "監視: ";
pub const STATUS_WATCH_PARTIAL: &str = "一部無効 — ";
pub const STATUS_WATCH_DISABLED: &str = "無効 — ";
pub const STATUS_WATCH_INIT_FAILED: &str = "監視の初期化に失敗しました";
/// 監視ディレクトリ数の接尾（`{count}` に続く）。
pub const STATUS_WATCH_COUNT_SUFFIX: &str = " ディレクトリ";
/// Trash view の監視スロットに表示する案内（AB08）。
/// ゴミ箱は自動更新されないため、main.rs の inline 文言を定数へ集約する。
pub const STATUS_TRASH_NO_AUTO_REFRESH: &str = "ゴミ箱（自動更新なし）";

/// OS 連携の成功 notification。戻り値を確認せずに出す現状の文言（r4-error-01）。
pub const STATUS_OPENED_DEFAULT_SUFFIX: &str = "を既定のアプリで開きました";
pub const STATUS_REVEALED_PREFIX: &str = "ファイルマネージャで表示: ";
/// キーマップの `unbind` で解除するオーバーライドがなかったときの通知接頭辞。
/// 動的な `{action}` を連結するため、接頭辞自体を色判定のマーカーとして登録する。
pub const STATUS_KEYMAP_NO_UNBIND_PREFIX: &str = "解除する設定はありません: ";
/// キーマップ解除の no-op 通知に添える復帰導線（AI08）。
///
/// F6-36 の情報量ルール（復帰導線）に従い、上書きの確認先を案内する。
/// `STATUS_SETTINGS_DISCARDED` / `STATUS_RESCAN_FAILED` /
/// `STATUS_TERMINAL_DISABLED_HINT` と同じく、失敗だけで終わらせない。
/// 動的な `{action}` の後ろに連結するため、接頭辞自体はマーカーのまま維持する。
pub const STATUS_KEYMAP_NO_UNBIND_HINT: &str =
    "（Ctrl+, で設定を開きショートカットタブで現在の上書きを確認）";
/// キーマップ入力の形式が不正なときの通知（V04）。
/// Alt+K ダイアログ専用。設定カードは `STATUS_KEYMAP_INVALID_PREFIX + KEYMAP_FORMAT_HINT`。
/// AD03: 書式の説明は `keymap_format_hint!()` に一本化する。個別に書いた
/// 文言を残すとダイアログ／設定カード／不正入力通知が drift する。
pub const STATUS_KEYMAP_FORMAT_INVALID: &str = concat!(keymap_format_hint!(), "。");
/// キーマップの上書き件数が上限に達したときの拒否通知の接頭辞（V04）。
/// 動的な件数を連結するため、接頭辞自体をマーカーとして扱う。
pub const STATUS_KEYMAP_LIMIT_PREFIX: &str = "上書きは最大 ";
/// 上限件数の後ろに続く接尾（V04）。件数と合わせて完全な通知を組み立てる。
pub const STATUS_KEYMAP_LIMIT_SUFFIX: &str = " 件までです";
/// 設定カードのキーマップ欄で指定が不正だったときの通知接頭辞（V04）。
/// 動的な `entry` が後続するため、接頭辞自体をマーカーとして扱う。
pub const STATUS_KEYMAP_INVALID_PREFIX: &str = "無効なキーマップ指定: ";
/// タブ数が上限に達したときの拒否通知の接頭辞（N08）。
/// 動的な `{n}` を連結するため、M05 と同じく接頭辞自体を warning マーカーに登録する。
pub const STATUS_MAX_TABS_PREFIX: &str = "タブは最大 ";
/// タブ数上限の後ろに続く接尾（Y07）。`STATUS_KEYMAP_LIMIT_SUFFIX` と同じく
/// 動的な件数と合わせて完全な通知を組み立てるため、呼び出し側はこの定数を使う。
pub const STATUS_MAX_TABS_SUFFIX: &str = " 個までです";
/// 設定の失敗／退避（読み込み失敗と情報量を揃える）。
/// U03: 保存失敗は権限・空き容量だけでなく、MAX_SETTINGS_BYTES 超過や
/// ロックタイムアウトでも起きる。理由を判別できない汎用経路では
/// 特定の原因を断言しない表現にする。
pub const STATUS_SETTINGS_SAVE_FAILED: &str =
    "設定を保存できませんでした（ファイルの状態を確認して再試行してください）";
/// シリアライズ結果が MAX_SETTINGS_BYTES を超えたときの理由（U03）。
/// 保存は行われず、変更はメモリ上に残る。
/// `main.rs::settings_save_error_status` が理由別通知として表示する。
pub const STATUS_SETTINGS_SAVE_TOO_LARGE: &str =
    "設定を保存できませんでした（設定データが大きすぎます。不要な履歴や保存項目を減らしてから再試行してください）";
/// 保存ロックがタイムアウトしたときの理由（U03）。
/// 別インスタンスが編集中なので、待ってから再試行する導線を示す。
/// `main.rs::settings_save_error_status` が理由別通知として表示する。
pub const STATUS_SETTINGS_SAVE_LOCKED: &str =
    "設定を保存できませんでした（別の gpui-file-explorer が設定を編集中です。少し待ってから再試行してください）";
/// ロック取得直後にディスク上の設定が読み込み時と異なっていたときの理由（BF04）。
/// BH05: F5 はディレクトリ／検索の再読込であり設定ファイルの再読込ではないため、
/// 到達できない「再読込」導線を案内せず、確実に recover できる再起動を案内する。
pub const STATUS_SETTINGS_SAVE_CHANGED_ON_DISK: &str =
    "設定を保存できませんでした（別の gpui-file-explorer が設定を変更しました。アプリを再起動してやり直してください）";
pub const STATUS_SETTINGS_READ_ONLY: &str = "設定を読み取り専用で開きました";
/// 読み取り専用通知に添える回復導線（W08）。読み込み失敗の理由を連結した後ろに
/// 置き、設定を確認する操作を案内する。
pub const STATUS_SETTINGS_READ_ONLY_HINT: &str = "（Ctrl+, で設定を確認）";
/// 壊れた設定ファイルを退避し、初期値で起動したときの通知接頭辞（AV01）。
/// 退避先パスを連結するため接頭辞自体を warning マーカーとして登録する。
/// `load_error` と異なり書き込みは継続できるので、読み取り専用文言は使わない。
pub const STATUS_SETTINGS_RESET_PREFIX: &str = "壊れた設定を退避して初期値で起動しました";
/// Esc / 背景クリックで未保存の設定変更を破棄したときの通知（H03）。
/// フッターの「保存せず閉じる」ボタンと違い、これらの操作は事前の警告がない。
/// 情報量ルール (F6-36) の「復帰導線」に従い、設定を開き直す操作を併記する（I06）。
pub const STATUS_SETTINGS_DISCARDED: &str =
    "未保存の変更を破棄しました（Ctrl+, で設定を開き直せます）";
/// 設定オーバーレイの「保存」が成功したときの完了通知（AG06）。
/// 上記 `STATUS_SETTINGS_DISCARDED` の成否に対応する成功版で、色分類も
/// success(green) とする。テーマ変更時は個別の `STATUS_THEME_CHANGED_PREFIX`
/// 付き通知を優先するため、ここは汎用の保存完了文言だけを保持する。
pub const STATUS_SETTINGS_SAVED: &str = "設定を保存しました";
/// 設定ダイアログの共通フッターに表示する「保存」操作の案内。
/// K13 でターミナル欄の重複表示は削除され、共有フッターの未変更時
/// （dirty = false）にのみ表示される。唯一の定義として文言のゆれを防ぐ（J08）。
pub const STATUS_SETTINGS_UNSAVED_HINT: &str = "変更は「保存」を押すまで反映されません。";
/// AQ06: 設定ダイアログのフッターが dirty 時に表示する文言。
/// `settings_ui.rs::footer_status_text` のインラインリテラルをここへ集約する。
pub const STATUS_SETTINGS_DIRTY_HINT: &str = "未保存の変更があります";
/// タブ復元の成否。
pub const STATUS_TAB_RESTORED: &str = "タブを復元しました";
pub const STATUS_TAB_RESTORE_EMPTY: &str = "復元できるタブがありません";
/// フォルダ作成の成否。
pub const STATUS_FOLDER_CREATED: &str = "フォルダを作成しました";
/// AQ06: 作成したフォルダが現在表示中のフォルダでない場合の補足。
/// 動的なパスの後ろに連結するため、括弧付きの接尾だけを保持する。
pub const STATUS_FOLDER_CREATED_ELSEWHERE_HINT: &str = "（別のフォルダを表示中）";
pub const ERR_FOLDER_CREATE: &str = "フォルダを作成できません";
/// パスコピー／件数付き通知の接尾。
pub const STATUS_PATH_COPIED: &str = "パスをコピーしました";
pub const STATUS_MISSING_COUNT_SUFFIX: &str = " 件は既に存在しません";
/// 名前で指定した対象が見つからないときの共通接尾（保存検索の呼び出し／削除）。
/// 動的な `{name}` が後続するため、接尾自体を色判定のマーカーとして登録する。
pub const STATUS_NOT_FOUND_SUFFIX: &str = "が見つかりません";
/// AR15: `gfe_core::error::AppError::message_ja()` / `Display` が返す
/// 失敗フラグメント。core は色分類を持たないため、app 側で定数として保持し
/// `STATUS_ERROR_MARKERS` に登録して success green への落下を防ぐ。
/// 「見つかりません: 」「未対応の操作です: 」は動的なパス／理由が後続するため
/// 接頭辞自体をマーカーにする。
pub const STATUS_CORE_NOT_FOUND_PREFIX: &str = "見つかりません: ";
pub const STATUS_CORE_UNSUPPORTED_PREFIX: &str = "未対応の操作です: ";
/// io エラー（EIO 等）と未知エラーの理由文言。
pub const STATUS_CORE_IO_FAILED: &str = "読み取れませんでした";
pub const STATUS_CORE_UNKNOWN_ERROR: &str = "エラーが発生しました";
/// AV08: 残りの core::error 失敗フラグメント。`Display` / `message_ja()` が
/// 接頭辞なしで status にミラーされても success green に落ちないよう、
/// 以下のマーカー表と色分類表の両方に登録する。
/// 「ディレクトリです」は「ディレクトリではありません」とは異なる断片なので
/// 個別の定数として保持する。
pub const STATUS_CORE_IS_A_DIRECTORY: &str = "ディレクトリです";
pub const STATUS_CORE_READ_ONLY_FS: &str = "読み取り専用のファイルシステムです";
pub const STATUS_CORE_STORAGE_FULL: &str = "空き領域がありません";
/// InvalidTarget / InvalidTargetCause の動的な理由が後続する接頭辞。
pub const STATUS_CORE_INVALID_TARGET_PREFIX: &str = "操作できません: ";
/// Undo / Redo の「対象なし」と失敗。
/// T09: 操作履歴ダイアログ側は「元に戻せる操作はありません」だったため、
/// 助詞を「は」に統一する（状態を説明する文として自然な形）。
pub const STATUS_UNDO_EMPTY: &str = "元に戻せる操作はありません";
/// 操作履歴ダイアログが空のときの補足（T09）。`STATUS_UNDO_EMPTY` に連結する。
pub const STATUS_UNDO_HISTORY_HINT: &str = "（名前変更とゴミ箱のみ記録します）";
pub const STATUS_UNDO_EXISTS_SUFFIX: &str = " が既に存在します";
/// 元に戻す対象が既に消えているときの接尾辞（U07 / X08）。
/// 逆場合の `STATUS_UNDO_EXISTS_SUFFIX` と対称で、以前は main.rs ローカル
/// だったが、マーカー表と一元化するためここへ移動した。
pub const STATUS_UNDO_MISSING_SUFFIX: &str = " が存在しません";
pub const STATUS_REDO_EMPTY: &str = "やり直せる操作がありません";
pub const STATUS_REDO_FAILED: &str = "やり直せません";
/// AQ06: 名前変更成功通知の接頭辞。動的な旧名 / 新名が後続するため、
/// 接頭辞自体を色判定のマーカーとして扱う。
pub const STATUS_RENAME_SAVED_PREFIX: &str = "名前を変更しました: ";
pub const STATUS_RENAME_FAILED: &str = "変更できません";
pub const STATUS_TARGET_MISSING: &str = "対象は既に存在しません";
/// テーマ切替後の通知（表示名は `THEME_LABEL_*` を参照）。
pub const STATUS_THEME_CHANGED_PREFIX: &str = "テーマ: ";
/// テーマ設定の表示名。`theme_choice_label` と設定オーバーレイの選択肢で共用する（H08）。
pub const THEME_LABEL_DARK: &str = "ダーク";
pub const THEME_LABEL_LIGHT: &str = "ライト";
pub const THEME_LABEL_WARM_LIGHT: &str = "ウォームライト";
pub const THEME_LABEL_NORD: &str = "ノード";
pub const THEME_LABEL_HIGH_CONTRAST_LIGHT: &str = "ハイコントラスト（ライト）";
pub const THEME_LABEL_HIGH_CONTRAST_DARK: &str = "ハイコントラスト（ダーク）";
pub const THEME_LABEL_SYSTEM: &str = "システム";
/// ゴミ箱操作の全件失敗と部分失敗（後者は `（{n} 件失敗: 「{name}」: {reason}）` の一部）。
pub const STATUS_TRASH_ALL_FAILED: &str = "ゴミ箱へ移動できません";
pub const STATUS_TRASH_PARTIAL_FAILED: &str = " 件失敗: ";
pub const STATUS_RESTORE_FAILED: &str = "復元できません";
/// ゴミ箱に復元対象が残っていない理由フラグメント（T08）。
/// `main.rs::trash_undo_status` の全件失敗（「項目が…」）と一部失敗
/// （「{n} 件は…」）の両方で共有し、理由の文言を一箇所に固定する。
pub const STATUS_TRASH_MISSING_REASON: &str = "ゴミ箱にありません";
/// AZ07: 復元先に他人のファイルがあるため復元を見送った理由。
/// 元パスの占有は単純な失敗ではなく id 単位の衝突として扱い、undo に残して
/// 再試行可能にする。上書きは絶対に行わない。
pub const STATUS_TRASH_RESTORE_OCCUPIED: &str =
    "元の場所に同名のファイルがあるため復元しませんでした";
/// 復元対象が空のときの拒否通知（N08）。`STATUS_TAB_RESTORE_EMPTY` と異なり
/// 「できません / ありません」のどちらもマーカーに登録されていなかった。
pub const STATUS_RESTORE_EMPTY: &str = "復元対象がありません";
/// 空の検索語を実行したときの拒否通知（N09）。
pub const STATUS_SEARCH_EMPTY_QUERY: &str = "検索語が空です";
/// 検索を開かずに名前フィルタへフォーカスしようとしたときの案内（P03）。
/// 「先に … してください」は拒否なので warning として色分けする。
pub const STATUS_SEARCH_NOT_OPEN: &str = "先に Ctrl+F で検索を開いてください";
/// 検索ビューを開いた直後に表示する入力案内（W02）。開く操作と入力待ちの
/// 案内を一箇所で管理し、main.rs へのインライン再追加を防ぐ。
pub const STATUS_SEARCH_PROMPT: &str = "検索語を入力して Enter（Esc で閉じる）";

/// 検索サマリへ上限到達を添える接尾の定型部（`{}` に `SEARCH_GLOBAL_CAP`）。
pub const SEARCH_SUMMARY_LIMIT_PREFIX: &str = "（上限 ";
/// 上限接尾の後半。件数の後ろに続く。
pub const SEARCH_SUMMARY_LIMIT_SUFFIX: &str = " 件に達しました）";
/// 1MiB 超で読み飛ばしたファイル数を添える接尾の前半（`{}` に件数）。
pub const SEARCH_SUMMARY_SKIPPED_LARGE_PREFIX: &str = "（1MiB 超の ";
/// サイズ超過接尾の後半。件数の後ろに続く。
pub const SEARCH_SUMMARY_SKIPPED_LARGE_SUFFIX: &str = " ファイルを除外）";
/// 非 UTF-8 のため厳密に検索できなかった件数を添える接尾の前半（`{}` に件数）。
pub const SEARCH_SUMMARY_NON_UTF8_PREFIX: &str = "（非 UTF-8 のため ";
/// 非 UTF-8 接尾の後半。件数の後ろに続く。
pub const SEARCH_SUMMARY_NON_UTF8_SUFFIX: &str = " 件を正確に検索できませんでした）";
/// R2-UX: 検索結果行に付ける由来（walk 済みルート名）ラベルの接頭辞。
/// 複数ルート検索で同名ファイルを区別するためのサブテキストとして使う。
pub const SEARCH_SOURCE_LABEL_PREFIX: &str = "出典: ";

/// OS がプロパティのメタデータ読み取りを拒否したときの通知（R02）。
/// 以前は main.rs ローカルだったが、色分類表と一元化するためここへ移動した。
pub const STATUS_ACCESS_DENIED: &str = "アクセスが拒否されました";
/// ターミナル起動失敗の接頭辞（R03）。`STATUS_OP_FAILED_SUFFIX` と連結して
/// 「ターミナルを起動できません」を組み立てる。
pub const STATUS_TERMINAL_START_PREFIX: &str = "ターミナルを起動";
/// ターミナル起動コマンドが長すぎる／制御文字を含むときの入力エラー（V03）。
/// ターミナルコマンドダイアログと設定カードの両方で共有する唯一の定義。
pub const STATUS_TERMINAL_COMMAND_INVALID: &str = "コマンドが長すぎるか、制御文字を含んでいます";
/// ターミナル起動コマンドを空にして無効化したときの完了通知（AG04）。
/// `main.rs` のターミナルコマンドダイアログ保存経路から参照する。
pub const STATUS_TERMINAL_COMMAND_DISABLED: &str = "ターミナル起動コマンドを無効にしました";
/// 保存検索の保存失敗（上限超過）の接頭辞（R04）。動的な `{name}` が後続するため、
/// 接頭辞自体を error マーカーとして登録する。
pub const STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX: &str = "検索を保存できませんでした: ";
/// 保存検索が拒否された理由の一般表現（U02）。
/// `SavedSearch::new` は上限だけでなく、名前／検索語が空・長すぎる・NUL を含む
/// 場合も `None` を返す。呼び出し側が理由を判別できない現状では、上限だけを
/// 断言する文言は誤報になるため、両方を含む表現に統一する。
/// 将来 `save_search` が理由を返すようになったときの個別表示方法として保持。
#[allow(dead_code)]
pub const STATUS_SAVED_SEARCH_INVALID_INPUT: &str =
    "保存できる検索の上限に達したか、名前または検索語が無効です。既存の保存検索を削除するか、入力を見直してください";
/// 保存検索の拒否に添える理由と復帰導線（R04 / U02）。
/// 名前は履歴上の `CAP_HINT` のまま（main.rs の既存呼び出し互換）。
pub const STATUS_SAVED_SEARCH_CAP_HINT: &str =
    "（保存できる検索の上限に達したか、名前または検索語が無効です。既存の保存検索を削除するか、入力を見直してください）";
/// 保存検索で名前が空のときの入力必須エラー（S01）。
/// `STATUS_ERROR_PREFIX` と連結して表示する（例: 「エラー: 保存する検索名を入力してください」）。
pub const STATUS_SAVED_SEARCH_NAME_REQUIRED: &str = "保存する検索名を入力してください";
/// 保存検索で検索語が空のときの入力必須エラー（S01）。
/// 同じく `STATUS_ERROR_PREFIX` と連結して表示する。
pub const STATUS_SAVED_SEARCH_QUERY_REQUIRED: &str = "検索語を入力してから保存してください";
/// ブックマークラベルの設定失敗の接頭辞（R05）。動的なパスが後続するため、
/// 接頭辞自体を error マーカーとして登録する。
pub const STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX: &str = "ラベルを設定できませんでした: ";
/// ブックマークにラベルが設定されていないときの拒否接頭辞（U05 / X03）。
/// 動的なパスが後続するため接頭辞自体を共有し、呼び出し側は
/// `STATUS_ERROR_PREFIX` を付けて組み立てる。
pub const STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX: &str = "ラベルは設定されていません: ";
/// ゴミ箱の読み込みに失敗したときのエラー接頭辞（U06 / X04）。
/// 動的な理由（`error`）が後続するため、接頭辞自体を共有する。
pub const STATUS_TRASH_LOAD_FAILED_PREFIX: &str = "ゴミ箱を読み込めません: ";
/// ブックマークラベルの拒否理由（U04）。
/// `Settings::set_bookmark_label` は bool しか返さないため、main.rs の
/// `bookmark_label_rejection_reason` が設定側と同じ条件を事前検証して
/// 接頭辞 + パスの後へ連結する。空ラベルは削除扱いで成功するため、
/// 拒否理由には含まれない。
pub const STATUS_BOOKMARK_LABEL_REASON_INVALID_PATH: &str =
    "（保存できる形式のパスではありません。別のディレクトリを指定してください）";
/// サイズ超過と NUL を含む場合の両方をまとめた、現状の API で使える表現。
pub const STATUS_BOOKMARK_LABEL_REASON_INVALID_LABEL: &str =
    "（ラベルが長すぎるか、使用できない文字を含みます。短いラベルに変更してください）";
/// 将来 `set_bookmark_label` が理由 enum を返すようになった場合の細分化。
#[allow(dead_code)]
pub const STATUS_BOOKMARK_LABEL_REASON_TOO_LONG: &str =
    "（ラベルが長すぎます。短いラベルに変更してください）";
#[allow(dead_code)]
pub const STATUS_BOOKMARK_LABEL_REASON_NUL: &str = "（ラベルに使用できない文字が含まれています）";
pub const STATUS_BOOKMARK_LABEL_REASON_LIMIT: &str =
    "（ラベルの保存件数が上限に達しました。不要なラベルを削除してから再試行してください）";
/// ターミナルが無効な理由と復帰導線（S07）。`STATUS_CANNOT_OPEN_SUFFIX` と
/// 連結して `terminal_disabled_status()` の文言を組み立てる。
pub const STATUS_TERMINAL_DISABLED_HINT: &str =
    ": 起動コマンドが未設定です（Ctrl+, で設定を開き terminal_command を確認）";

/// 表示層の優先順位（高い順）。狭いステータスバーでは後ろから省略する。
/// 実行時のスロットではなく、競合時に参照する規約データ（r5-render-09）。
/// `main.rs` の二次スロット省略ヘルパーがこの長さと末尾（"監視状態"）を
/// 参照するため、変更時はそちらの順序定数も同期させること。
pub const STATUS_PRIORITY: &[&str] = &["エラー", "操作通知", "進捗", "選択情報", "監視状態"];
/// 1 回の操作完了内での分岐順（高い順）。成功と失敗が競合しても成功を消さず、
/// 一部失敗として併記するための規約。
#[allow(dead_code)]
pub const OP_RESULT_PRIORITY: &[&str] = &["キャンセル", "一部失敗", "失敗のみ", "成功"];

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

#[cfg(test)]
mod dialog_and_bar_hint_tests;
#[cfg(test)]
mod preview_safety_source_guard_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod view_hint_and_keymap_format_tests;
