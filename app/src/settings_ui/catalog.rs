// SPDX-License-Identifier: AGPL-3.0-or-later
//! Static search keyword sets, UI descriptions, shortcut reference lines, and
//! cross-tab search matching helpers for the settings overlay.

use super::{matches_query, SettingsTab};

// Search keyword sets, one per visible row. They are shared by the per-row
// filter in `render_settings_content` and by `tabs_matching_query`, so a row and
// the cross-tab hint derived from it can never drift apart.
// M09: each array also carries the words actually rendered in that row's
// caption, description and section title — users search what they can see, not
// the internal option value. V07: the persisted `settings.json` key name is
// included as well, because recovery hints quote that exact key and the
// placeholder advertises "キー名で検索". Keep the lists in sync with the row
// markup below.
pub(super) const APPEARANCE_THEME_KEYWORDS: &[&str] = &[
    "テーマ",
    "theme",
    // V07: the persisted `settings.json` key name must be searchable too —
    // recovery hints (e.g. strings.rs) name that key, and the placeholder
    // promises "キー名で検索". Without it those hints lead to a zero-hit search.
    "theme_choice",
    // AF04: README shows the persisted serde values verbatim, so searching the
    // exact `settings.json` value must land on this editable row as well.
    "dark",
    "light",
    "system",
    "ダーク",
    "ライト",
    "システム",
    "配色",
    // AB13: 「色 / カラー」は個人化のカラーパレット（表示専用）にも一致するが、
    // 実際に変更できるのはこの外観タブのテーマ行。検索が編集可能な行へも届く
    // ように、ここにも明示的に追加する。
    "色",
    "カラー",
    "外観",
    // "アプリ全体の明るさを切り替えます（t でキーボードから切替）"
    "明るさ",
    "切り替え",
    "キーボード",
    "切替",
];
pub(super) const APPEARANCE_VIEW_KEYWORDS: &[&str] = &[
    "レイアウト",
    "view",
    // AF04: the serde values quoted in README (`"details"` / `"icons"`) are
    // what users copy out of settings.json, so they must be searchable too.
    "details",
    "icons",
    "一覧",
    "アイコン",
    "表示",
    // AC06: the section heading rendered above this row is "表示レイアウト";
    // searching the whole visible phrase must land on this row.
    "表示レイアウト",
    "外観",
    // "既定のビュー" / "詳細一覧またはアイコン一覧を選択します（v でキーボードから切替）"
    "ビュー",
    "既定のビュー",
    "詳細一覧",
    "選択",
    "キーボード",
    "切替",
];
pub(super) const APPEARANCE_ICONS_KEYWORDS: &[&str] = &[
    "アイコン",
    "標準アプリ",
    "既定アプリ",
    "開くアプリ",
    "アプリ",
    "ファイルアイコン",
    "use_default_app_icons",
    "icon",
    "default",
    "app",
    "外観",
    "表示",
    "キーボード",
    "切替",
    "a",
];
pub(super) const APPEARANCE_ICONS_DESCRIPTION: &str = concat!(
    "各ファイルを標準で開くアプリのアイコンを表示します（未検出時は MIME アイコンに自動フォールバック）",
    "（a でキーボードから切替）",
    crate::strings::settings_input_guard_note!()
);
pub(super) const FILES_HIDDEN_KEYWORDS: &[&str] = &[
    "隠しファイル",
    "hidden",
    // V07: persisted `settings.json` key name (see APPEARANCE_THEME_KEYWORDS).
    "show_hidden",
    "ファイル",
    "ドットファイル",
    // Visible on this row: "ファイルの表示" (section) / "隠しファイルを表示" (label).
    // AC06: the whole section heading is a likely search phrase, not just 表示.
    "ファイルの表示",
    "表示",
    // "名前が . で始まるファイルとフォルダを一覧に含めます（h でキーボードから切替）"
    "ドット",
    "フォルダ",
    "一覧",
    "キーボード",
    "切替",
    // AH04: the canonical directory-view-only note embedded in this row prints
    // ディレクトリ; searching that visible word must surface this row.
    "ディレクトリ",
];
pub(super) const FILES_SORT_KEYWORDS: &[&str] = &[
    "並び",
    "sort",
    "ファイル",
    "順序",
    "Alt+S",
    // AC06: the rendered section heading is "並び替え" and the row label is
    // "既定の並び順"; users copy those whole phrases into the search box.
    "並び替え",
    "既定の並び順",
    // "既定の並び順" / "…基準となる項目（Alt+S でキーボードから切替）"
    "並び順",
    "既定",
    "キーボード",
    "切替",
    "基準",
    // Y04: the radio group shows `SortKey::label()` values (main.rs
    // `sort_options`), so the visible choice labels stay searchable.
    // AF04: README also documents the persisted serde values verbatim, so the
    // exact `name`/`kind`/`size`/`modified` strings must resolve here too.
    // The direction words are the header-click wording documented in README.
    "name",
    "kind",
    "size",
    "modified",
    "名前",
    "種類",
    "サイズ",
    "更新日時",
    "昇順",
    "降順",
    // AP04: 「昇順/降順は一覧のヘッダクリックで切替」と行説明にある言葉。
    // 見えている語で検索したときに dead-end しないよう両ファイルタブ行に載せる。
    "ヘッダ",
    "チェックボックス",
    // AH04: the canonical directory-view-only note embedded in this row prints
    // ディレクトリ; searching that visible word must surface this row.
    "ディレクトリ",
];
/// NW07: keywords of the column editor row on the Files page.
pub(super) const FILES_COLUMN_KEYWORDS: &[&str] = &[
    "列",
    "一覧の列",
    "column",
    "columns",
    "column_prefs",
    // AQ04 / BN07: the canonical width note still names the advanced
    // settings.json path, and now also advertises drag / auto-save words.
    // Searching any of those visible words must surface this tab.
    "settings.json",
    "ドラッグ",
    "自動保存",
    // AR04: the note spells the full key `column_prefs.widths` (and README
    // quotes it too), so searching the whole visible key must also match —
    // `matches_query` uses `candidate.contains(needle)` and would otherwise
    // reject the longer query.
    "column_prefs.widths",
    "widths",
    "幅",
    "width",
    "順番",
    "並べ替え",
    "非表示",
    "名前",
    "種類",
    "サイズ",
    "更新日時",
    // AP04: 「一覧ヘッダに出す列」「チェックボックスで表示/非表示」は
    // 行の説明にそのまま出る語なので、検索語としても解決させる。
    "ヘッダ",
    "チェックボックス",
];
/// NW09: keywords of the thumbnail toggle row on the Files page. The persisted
/// `settings.json` key is included for the "キー名で検索" promise, alongside the
/// words actually rendered in the row caption/description.
pub(super) const FILES_THUMBNAILS_KEYWORDS: &[&str] = &[
    "サムネイル",
    "画像サムネイル",
    "一覧に画像サムネイルを表示",
    "thumbnail",
    "thumbnails",
    "show_thumbnails",
    "画像",
    "実画像",
    "一覧",
    "表示",
    "ファイルの表示",
    // AT04: DESCRIPTION / F1 の「アイコングリッド」に出る語も検索可能にする。
    "グリッド",
    "8 MiB",
    "symlink",
    // AK02: the bare-key hint rendered in FILES_THUMBNAILS_DESCRIPTION must be
    // searchable, just like the t/v/h rows.
    "キーボード",
    "切替",
    "b",
];
pub(super) const SHORTCUTS_KEYMAP_KEYWORDS: &[&str] = &[
    "ショートカット",
    "キー",
    "keymap",
    "キーバインド",
    "割り当て",
    // Users search by the chord they remember, not by the row label (H09).
    "Alt+K",
    "Ctrl+,",
    "Ctrl+Tab",
    "Ctrl+Shift+Tab",
    "F1",
    // The no-match hint names these direct-jump chords; searching that wording
    // must land on the Shortcuts page too (L03).
    "Alt+数字",
    // AW21: the exact section heading must itself be a keyword, not just its
    // "ショートカット" substring — copying the heading from the card must work.
    "キーボードショートカット",
    // Visible hint + section title ("キーボードショートカット", "操作=キー",
    // "unbind アクション名", "置き換わります", "入力します").
    "キーボード",
    "操作",
    "入力",
    "unbind",
    "置き換え",
    // AS02: `keymap_format_hint!()` (embedded in SETTINGS_KEYMAP_INPUT_HINT)
    // and the F1 Alt+K row both say 「アクション名」/「unbind アクション名」.
    // Without this alias, copying that visible word into the search box
    // dead-ends; the shorter substring 「アクション」 is covered by it too.
    "アクション名",
    // AA05/M09: SETTINGS_KEYMAP_INPUT_HINT prints the example
    // "open_preview=ctrl+shift+p; quit=ctrl+q". Users copy that wording into
    // this search box, so every token must resolve to the Shortcuts tab
    // instead of dead-ending. Lowercase chords match case-insensitively.
    "open_preview",
    "ctrl+shift+p",
    "quit",
    "ctrl+q",
    // AG01: the reserved-action note also prints `open_settings`; searching
    // that action name must surface this tab instead of dead-ending.
    "open_settings",
    // AH03: the same reserved-keys note prints the lowercase word `escape`.
    // `Esc` in SHORTCUTS_DEFAULTS_KEYWORDS does not contain it, so without this
    // alias copying the visible word into the search box dead-ends.
    "escape",
    // AP05: the input hint embeds `keymap_reset_guidance!()` and
    // `reserved_keys_note!()` ("一括リセットのボタンはありません" / "予約キーです").
    // Those visible words must resolve to this tab rather than dead-ending.
    "リセット",
    // ヒントの原文は「一括リセット」なので、そのままコピーした検索も届ける。
    "一括リセット",
    // AQ03: the same guidance prints the English word `reset` inside
    // `KeyMap::reset`. The katakana aliases above do not contain the ASCII
    // substring, so copying the visible word would otherwise dead-end.
    "reset",
    "予約キー",
    // AW01: SETTINGS_KEYMAP_INPUT_HINT embeds `keymap_format_hint!()`
    // ("形式: アクション名 コード または unbind アクション名") and the
    // 「この欄でも `unbind アクション名` で解除できます」 sentence. Copying
    // those visible words into the search box must reach this tab, not
    // dead-end with a zero-hit hint.
    "形式",
    "コード",
    "解除",
];
/// Searchable keywords of the "既定のショートカット" row group.
///
/// T07: every *chord* keyword below is a substring of a row rendered from
/// [`SHORTCUTS_DEFAULT_LINES`] (enforced by
/// `tests::every_shortcut_keyword_is_rendered`). Without that invariant a
/// search could report "一致があります" for a tab that never shows the typed
/// chord — the failure mode the `no_match_hint` comment warns about. The
/// leading non-chord aliases are search-only synonyms of visible wording
/// (section title / row text) and are listed in `tests::SEARCH_ALIAS_KEYWORDS`.
pub(super) const SHORTCUTS_DEFAULTS_KEYWORDS: &[&str] = &[
    // Search-only wording aliases (visible as the section title / row text).
    "既定",
    "default",
    // AW21: the exact section title as rendered by 「主な既定のショートカット」.
    "主な既定のショートカット",
    "ショートカット",
    "キー",
    "主な",
    "タブ",
    "直接移動",
    "Alt+数字",
    "ヘルプ",
    "キー一覧",
    "場所",
    "設定を開く",
    // Chords from the F1 help "ナビゲーション" section.
    "Enter",
    "↑",
    "↓",
    "Ctrl+L",
    "Ctrl+B",
    "Alt+←",
    "Alt+→",
    "Alt+↑",
    "Backspace",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Ctrl+P",
    "Ctrl+Shift+L",
    // AQ02: 「Ctrl+P … クイックジャンプ」「Alt+↑ / Backspace … 親フォルダ」
    // 「Ctrl+B … サイドバー」の行説明に出る語も検索可能にする。正規ラベルは
    // strings.rs の定数を参照し、表示文言との drift を防ぐ。
    crate::strings::FUZZY_JUMP_LABEL,
    crate::strings::PARENT_FOLDER_LABEL,
    "サイドバー",
    // Chords from the F1 help "選択" section.
    "Ctrl+A",
    "Ctrl+Space",
    "Shift+↑↓",
    // AT08: F1 のキー列を Home/End まで拡張したので、その完全形も検索可能にする。
    "Shift+↑↓/Home/End",
    // Chords from the F1 help "ファイル操作" section.
    "Ctrl+C",
    "Ctrl+X",
    "Ctrl+V",
    "Ctrl+Shift+C",
    "F2",
    "Delete",
    "R",
    "Ctrl+Enter",
    "Ctrl+Shift+N",
    "Ctrl+Z",
    "Ctrl+Shift+Z",
    "Ctrl+Shift+U",
    // NW08: the keyboard paths to the context menu live in the F1 row's
    // description (its key column stays "右クリック"), so make both searchable
    // from this dialog where F1 itself is disabled.
    "Shift+F10",
    "Menu",
    // Chords from the F1 help "表示" section.
    "Ctrl+1",
    "Ctrl+2",
    "Ctrl+H",
    "Ctrl+R",
    "F5",
    "Ctrl+F",
    "Ctrl+Shift+F",
    "Ctrl+I",
    "Space",
    "F3",
    "Alt+Shift+T",
    // Chords from the F1 help "タブ・ブックマーク" section.
    "Ctrl+T",
    "Ctrl+W",
    "Ctrl+Shift+T",
    "Ctrl+Tab",
    "Ctrl+Shift+Tab",
    "Ctrl+Shift+PageUp",
    "Ctrl+Shift+PageDown",
    "Ctrl+D",
    // Chords from the F1 help "その他" section, plus the settings-dialog
    // chords rendered on this tab (they live in dialog descriptions in F1).
    "F1",
    "F4",
    "Alt+T",
    "Alt+K",
    "Esc",
    // AS01: the Esc row and the footer legend both render
    // `settings_escape_hint!()` = 「Esc で閉じる（未保存変更は破棄）」.
    // 「未保存」/「破棄」are visible words, so they must resolve here as well.
    "未保存",
    "破棄",
    "Ctrl+Q",
    "Ctrl+,",
    "Alt+1",
    "Alt+2",
    "Alt+3",
    "Alt+4",
    "Alt+5",
    "Alt+1〜5",
    "Alt+S",
    // AK02: bare Files-page key for the thumbnail row (F1 help "その他").
    "b",
];

/// Placeholder of the settings-page search field. Chord names such as `Alt+K`
/// are searchable too, so the wording must advertise that (R07 / AS14).
pub(super) const SETTINGS_SEARCH_PLACEHOLDER: &str = "設定・キー名・ショートカットキーで検索…";

/// Shortcuts-tab keymap hint. Unlike the Alt+K dialog this field replaces the
/// whole override list on Save, so that consequence must be spelled out where
/// the user is typing (H04). Per-entry `unbind アクション名` is accepted here
/// too (the Save handler parses it through `parse_keymap_input`), so the hint
/// must not send users to Alt+K for something this field can do itself (K04).
/// M04: like `strings::KEYMAP_INPUT_HINT`, it also names `open_settings` as a
/// reserved action — `Ctrl+,` is fixed and cannot be rebound (or unbound)
/// from either editor, so promising otherwise here would mislead the user.
/// Z07/Z12: the reserved-key note and the `MAX_KEYMAP_OVERRIDES` cap come from
/// the canonical `strings.rs` definitions via the shared macro/literal.
/// AC08: the format itself also comes from `strings::KEYMAP_FORMAT_HINT`, so
/// the invalid-input notice in `main.rs` can quote the very same wording.
/// AI06/AI10: the "no bulk reset button" guidance is embedded from
/// `strings::keymap_reset_guidance!()` too. F1 is blocked while the settings
/// dialog owns the keyboard, so this in-card hint is the only in-app place
/// that explains how to return all overrides to their defaults.
pub(super) const SETTINGS_KEYMAP_INPUT_HINT: &str = concat!(
    crate::strings::keymap_format_hint!(),
    "複数指定は ; で区切ります（例: open_preview=ctrl+shift+p; quit=ctrl+q）。保存すると一覧は入力内容で置き換わります（一部追加ではありません）。この欄でも `unbind アクション名` で解除できます。",
    crate::strings::reserved_keys_note!(),
    "。open_settings は Ctrl+, 固定で変更できません（unbind も不可）。最大 64 件まで。",
    crate::strings::keymap_reset_guidance!()
);

/// Descriptions of the four rows with a bare-letter shortcut, plus the
/// existing Alt+S row. Kept as constants so the visible hint can be regression
/// tested without a GPUI window. F1 is blocked while the settings dialog owns
/// the keyboard, so each row still names its own key inline even though the
/// same t/v/h/b keys are also listed in `strings::HELP_SECTIONS` (N04). The
/// shared typing-guard suffix (W07/X13) comes from the single canonical
/// `strings::settings_input_guard_note!()` literal and is mirrored by the F1
/// help rows, the Shortcuts-tab Alt+S row and README;
/// `typing_guard_note_is_synced_across_row_hints_help_and_readme` keeps all of
/// them in step.
pub(super) const APPEARANCE_THEME_DESCRIPTION: &str = concat!(
    "アプリ全体の明るさを切り替えます（t でキーボードから切替）",
    crate::strings::settings_input_guard_note!()
);
pub(super) const APPEARANCE_VIEW_DESCRIPTION: &str = concat!(
    "詳細一覧またはアイコン一覧を選択します（v でキーボードから切替）",
    crate::strings::settings_input_guard_note!()
);
// AD06: 隠し表示と並び順はディレクトリ表示だけが対象（ゴミ箱ビューでは
// main.rs が Ctrl+H / 並び替えを拒否する）。F1 の共通注記と同じ文言を
// マクロから埋め込み、設定行とヘルプが drift しないようにする。
pub(super) const FILES_HIDDEN_DESCRIPTION: &str = concat!(
    "名前が . で始まるファイルとフォルダを一覧に含めます（h でキーボードから切替）",
    crate::strings::settings_input_guard_note!(),
    "。",
    crate::strings::directory_view_only_note!()
);
pub(super) const FILES_SORT_DESCRIPTION: &str = concat!(
    "ファイル一覧を開いたときの基準となる項目（Alt+S でキーボードから切替）",
    crate::strings::settings_input_guard_note!(),
    // AB14: 「昇順 / 降順」はダイアログ内の切替ではなく一覧ヘッダのクリック
    // で切り替わる。検索語がこの行に一致したとき、見た目にも根拠を示す。
    "。昇順/降順は一覧のヘッダクリックで切替",
    "。",
    crate::strings::directory_view_only_note!()
);
/// AP03 / BN07: 列幅は一覧ヘッダのドラッグで変更・自動保存される。旧「設定 UI
/// では表示のみ」という案内は撤回し、正規文言を F1 と共有する。
/// AQ07: 「最後の 1 列は非表示にできません」も F1 と同じ正規マクロから埋め込む。
pub(super) const FILES_COLUMN_DESCRIPTION: &str = concat!(
    "一覧ヘッダに出す列と順番を選びます（チェックボックスで表示/非表示、↑↓で並べ替え。",
    crate::strings::last_column_visibility_note!(),
    "）。",
    crate::strings::column_width_settings_note!()
);
/// NW09: description of the thumbnail toggle. Kept as a constant so the search
/// keywords and the rendered wording cannot drift apart. AK02 adds the same
/// bare-key hint and canonical typing-guard note as the other row shortcuts.
pub(super) const FILES_THUMBNAILS_DESCRIPTION: &str = concat!(
    "画像ファイルを実画像のサムネイルで一覧/グリッドに表示します（8 MiB 以下・非 symlink のみ）",
    "（b でキーボードから切替）",
    crate::strings::settings_input_guard_note!()
);

/// 表示専用のカラーパレット行に添える、編集可能なテーマ行への案内（AB13）。
///
/// パレットの見本は読み取り専用なので、「色 / カラー」で検索したユーザーが
/// 変更先を見失わないように外観タブを明示する。純粋な文字列なのでテストから
/// も参照でき、レンダリングと文言が乖離しない。
pub(super) const PERSONALIZE_PALETTE_CHANGE_HINT: &str = "配色は外観タブのテーマ設定で変更できます";

/// Rows of the "主な既定のショートカット" list, kept as one constant so the
/// Shortcuts tab, F1 help (`strings::HELP_SECTIONS`) and README cannot drift
/// apart. The chord names are also searchable via `SHORTCUTS_DEFAULTS_KEYWORDS`
/// (L03/L07).
///
/// T06: this is a full 1:1 mirror of the keyboard rows in F1 help, not a loose
/// sample — `tests::shortcut_rows_and_f1_help_keys_are_bidirectional` checks
/// both directions. Each row puts the F1 help key verbatim before the ` … `
/// separator so the mirror is mechanical. Two groups are documented exceptions:
///
/// * Prose / mouse / metadata help rows (gestures, "ゴミ箱ビュー", the dialog
///   guidance entries and the license row) have no chord to render. AW20 keeps
///   the mouse-gesture rows that matter for discovery (currently
///   `ダブルクリック`) in this list even though F1 exempts them from the chord
///   mirror; they are listed in `SETTINGS_ONLY_KEYS` in the tests.
/// * `Alt+1〜5` and `Alt+S` appear in F1 help *descriptions* of the dialog
///   entries rather than as keys, because F1 is swallowed while the settings
///   dialog owns the keyboard; they are still shown here so the user can find
///   the dialog's own keys before opening it.
pub(super) const SHORTCUTS_DEFAULT_LINES: &[&str] = &[
    // ナビゲーション
    "F1 … ヘルプ / キー一覧",
    "Enter … 選択項目を開く",
    // AW20: the F1 mouse row is a prose key, but the Shortcuts tab is the only
    // in-app help reachable while a dialog owns the keyboard, so mirror it.
    "ダブルクリック … ディレクトリ移動 / ファイルを既定アプリで開く",
    "↑ / ↓ … 選択項目を上下に移動",
    "Ctrl+L … 場所を入力",
    "Ctrl+B … サイドバーを表示 / 非表示",
    "Alt+← / Alt+→ … 戻る / 進む",
    "Alt+↑ / Backspace … 親フォルダ",
    "Home / End … 先頭 / 末尾へ",
    "PageUp / PageDown … ページ単位で移動",
    "Ctrl+P … クイックジャンプ",
    "Ctrl+Shift+L … サイドバーのホームへ移動",
    // 選択
    "Ctrl+A … 全選択",
    "Ctrl+Space … フォーカス行の選択を切替（非連続選択）",
    "Shift+↑↓/Home/End … 範囲選択",
    // ファイル操作
    "Ctrl+C / Ctrl+X / Ctrl+V … コピー / 切り取り / 貼り付け",
    "Ctrl+Shift+C … フォーカス行のパスをコピー",
    "F2 … 名前変更",
    "Delete … ゴミ箱へ移動（完全削除なし）",
    "R / Ctrl+Enter … 選択項目を元の場所へ復元（ゴミ箱ビュー）",
    "Ctrl+Shift+N … 新規フォルダ",
    "Ctrl+Z / Ctrl+Shift+Z … 元に戻す / やり直す（名前変更・ゴミ箱のみ）",
    "Ctrl+Shift+U … 操作の履歴を表示",
    // NW08: 右クリックと同じコンテキストメニューをキーボードで開く導線。
    // F1 行のキー列は「右クリック」のままで、説明にだけ載っているため、
    // ダイアログ内で探せるようここにキー列として掲載する（説明は F1 と同一）。
    "Shift+F10 / Menu … コンテキストメニュー（右クリック / Shift+F10 / Menu。開く / パスコピー / ゴミ箱 / ブックマーク他）",
    // 表示
    "Ctrl+1 / Ctrl+2 … 詳細リスト / アイコングリッド",
    "Ctrl+H … 隠しファイルの表示切替",
    // AG02: F1 / README と同じ正規文言へ集約する（「再読み込み」は旧表記）。
    concat!(
        "Ctrl+R / F5 … ",
        crate::strings::reload_word!(),
        " / 検索の再実行"
    ),
    "Ctrl+F … ファイルを検索",
    "Ctrl+Shift+F … 検索結果を名前で絞り込み",
    "Ctrl+I … プロパティ",
    "Space / F3 … テキストプレビュー",
    "Alt+Shift+T … テーマをダーク / ライト / システムで切替",
    // タブ・ブックマーク
    "Ctrl+T / Ctrl+W … タブを開く / 閉じる",
    "Ctrl+Shift+T … 閉じたタブを復元",
    "Ctrl+Tab / Ctrl+Shift+Tab … 次のタブ / 前のタブ",
    "Ctrl+Shift+PageUp / Ctrl+Shift+PageDown … タブを左 / 右へ移動",
    "Ctrl+D … 現在のディレクトリをブックマーク",
    // その他 / 設定ダイアログ（F1 はダイアログ内で無効なのでここに掲載）
    "F4 … ターミナルを開く",
    "Alt+T … ターミナル起動コマンドの設定",
    "Alt+K … キーボードショートカットを設定",
    // AR07: the Shortcuts tab must render the same canonical Esc wording as
    // the F1 help row and the footer legend (未保存変更は破棄).
    concat!("Esc … ", crate::strings::settings_escape_hint!()),
    "Ctrl+Q … 終了",
    "Ctrl+, … 設定を開く",
    "Alt+1〜5 … 設定ダイアログのタブへ直接移動",
    concat!(
        "Alt+S … ファイルタブの並び順を名前 → 種類 → サイズ → 更新日時の順に切替",
        crate::strings::settings_input_guard_note!()
    ),
    // AK02: 1:1 mirror of the new F1 "b" row (T06 bidirectional test).
    concat!(
        "b … 設定ダイアログのファイルタブで画像サムネイルを切替（修飾キーなし）",
        crate::strings::settings_input_guard_note!()
    ),
];
/// AI07: ターミナルタブの入力欄の説明。F4 が起動するコマンドを設定する欄
/// であることを明示するため、正規文言は `strings.rs` 1-279 の
/// `terminal_command_description!()` に置き、ここでは定数として参照する。
pub(super) const TERMINAL_COMMAND_SETTINGS_HINT: &str =
    crate::strings::terminal_command_description!();

/// AJ10: F1 の検索履歴 / 保存検索 prose 行と同じ正規文言を共有する。
pub(super) const SEARCH_HISTORY_CHIPS_HELP: &str =
    crate::strings::search_history_chips_description!();

pub(super) const TERMINAL_COMMAND_KEYWORDS: &[&str] = &[
    "ターミナル",
    "terminal",
    // AW21: "Shell" is the same concept in the F1 / README wording; grepping
    // the keyword arrays for it previously returned zero hits.
    "shell",
    // V07: persisted `settings.json` key name; the "起動コマンドが未設定です"
    // recovery hint (strings.rs) points users at it by name.
    "terminal_command",
    "コマンド",
    "起動",
    // 正規文言: strings::TERMINAL_COMMAND_DESCRIPTION
    "作業ディレクトリ",
    "無効化",
    "フォルダ",
    "選択",
    "空欄",
];
pub(super) const PERSONALIZE_PALETTE_KEYWORDS: &[&str] = &[
    "個人化",
    "パレット",
    "色",
    "カラー",
    "theme",
    // "カラーパレット" / "アクセント / 成功 / エラー"
    "カラーパレット",
    "アクセント",
    "成功",
    "エラー",
];
pub(super) const PERSONALIZE_INFO_KEYWORDS: &[&str] = &[
    "個人化",
    "情報",
    "about",
    "設定",
    "バージョン",
    // "このアプリについて" and the read-only info lines.
    "このアプリ",
    "アプリ",
    "GPUI",
    "ファイルマネージャー",
    // S10: license/source rows rendered below (F1 is blocked in the dialog).
    "ライセンス",
    "AGPL",
    "ソース",
    "settings.json",
    "保存",
    "配色",
    // AW02: a read-only session renders `settings_read_only_save_note!()`
    // ("現在は読み取り専用のため保存されません") instead of the settings.json
    // save line. Copying that visible wording into the search box must still
    // land on this tab; 「専用」 is the shorter substring users may type.
    "読み取り専用",
    "専用",
];

/// Every searchable keyword group of a tab, in visible row order.
pub(super) fn tab_keyword_groups(tab: SettingsTab) -> &'static [&'static [&'static str]] {
    match tab {
        SettingsTab::Appearance => &[
            APPEARANCE_THEME_KEYWORDS,
            APPEARANCE_VIEW_KEYWORDS,
            APPEARANCE_ICONS_KEYWORDS,
        ],
        SettingsTab::Files => &[
            FILES_HIDDEN_KEYWORDS,
            FILES_THUMBNAILS_KEYWORDS,
            FILES_SORT_KEYWORDS,
            FILES_COLUMN_KEYWORDS,
        ],
        SettingsTab::Shortcuts => &[SHORTCUTS_KEYMAP_KEYWORDS, SHORTCUTS_DEFAULTS_KEYWORDS],
        SettingsTab::Terminal => &[TERMINAL_COMMAND_KEYWORDS],
        SettingsTab::Personalize => &[PERSONALIZE_PALETTE_KEYWORDS, PERSONALIZE_INFO_KEYWORDS],
    }
}

/// Tabs that contain at least one row matching `query`, in display order.
///
/// Pure and independent of any GPUI state, so the overlay can offer a hint when
/// the active tab has no matches. Like [`matches_query`], an empty (or
/// whitespace-only) query matches every tab because every row is visible.
pub fn tabs_matching_query(query: &str) -> Vec<SettingsTab> {
    SettingsTab::ALL
        .iter()
        .copied()
        .filter(|tab| {
            tab_keyword_groups(*tab)
                .iter()
                .any(|keywords| matches_query(query, keywords))
        })
        .collect()
}

/// Message shown when the active tab has no rows matching the search query.
///
/// Pure so the wording can be regression-tested without a GPUI window. When
/// another tab holds the matches, the hint names each tab together with its
/// own Alt+digit direct-jump key, giving the user an actionable keyboard route
/// to the reported page instead of a generic "Alt+数字" (K07/L05).
pub fn no_match_hint(matching_tabs: &[SettingsTab]) -> String {
    if matching_tabs.is_empty() {
        // M14: a dead end must still offer a way out. With zero hits there is
        // no tab to jump to, so point at the header × clear button (AR01) and
        // its keyboard equivalent (Ctrl+A → Delete, AS15). Esc is deliberately
        // NOT offered here: it closes the dialog and discards unsaved edits,
        // which is unsafe as a zero-hit recovery.
        "該当する設定がありません。検索欄右端の × で検索をクリアしてください（キーボードでは Ctrl+A → Delete でもクリアできます）".to_string()
    } else {
        let labels: Vec<String> = matching_tabs
            .iter()
            .map(|tab| format!("{}（Alt+{}）", tab.label(), tab.index() + 1))
            .collect();
        format!(
            "該当する設定がありません。{}タブに一致があります",
            labels.join("、")
        )
    }
}
