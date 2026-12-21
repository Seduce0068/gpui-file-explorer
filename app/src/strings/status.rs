// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared status-bar, notification, and refusal messages.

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
