// SPDX-License-Identifier: AGPL-3.0-or-later
//! Theme color palette (`AppPalette`) and WCAG contrast helpers extracted from
//! `main.rs` (Issue #46).

use crate::icons::FileKind;
use crate::strings::*;
use gpui_kit::component::ThemeMode;

pub(crate) const C_BASE: u32 = 0x1e1e2e;
pub(crate) const C_MANTLE: u32 = 0x181825;
pub(crate) const C_SURFACE: u32 = 0x313244;
pub(crate) const C_OVERLAY: u32 = 0x3b3d50;
pub(crate) const C_TEXT: u32 = 0xcdd6f4;
pub(crate) const C_SUBTEXT: u32 = 0xbac2de;
pub(crate) const C_MUTED: u32 = 0xb0b8d4;
pub(crate) const C_DIM: u32 = 0xa6aecb;
pub(crate) const C_BLUE: u32 = 0x94bbfb;
pub(crate) const C_GREEN: u32 = 0xa6e3a1;
pub(crate) const C_YELLOW: u32 = 0xf9e2af;
pub(crate) const C_RED: u32 = 0xf69cb5;
pub(crate) const C_MAUVE: u32 = 0xcba6f7;
pub(crate) const C_TEAL: u32 = 0x94e2d5;
pub(crate) const C_LAVENDER: u32 = 0xb4befe;

/// Every hand-drawn color in the explorer, for the active light/dark theme.
///
/// GPUI Component themes its own widgets, but the file explorer paints its
/// list, sidebar, toolbar and dialogs directly. Keeping both Catppuccin
/// flavors in one `Copy` value lets a theme change refresh every surface with
/// a single field assignment (see [`Explorer::apply_theme_mode`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AppPalette {
    pub(crate) base: u32,
    pub(crate) mantle: u32,
    pub(crate) surface: u32,
    pub(crate) overlay: u32,
    pub(crate) text: u32,
    pub(crate) subtext: u32,
    pub(crate) muted: u32,
    pub(crate) dim: u32,
    pub(crate) blue: u32,
    pub(crate) green: u32,
    pub(crate) yellow: u32,
    pub(crate) red: u32,
    pub(crate) mauve: u32,
    pub(crate) teal: u32,
    pub(crate) lavender: u32,
    /// Keyboard-focus row tint (a darker/lighter step off `base`).
    pub(crate) focus: u32,
}

impl AppPalette {
    /// Catppuccin Mocha (the historical application palette).
    pub(crate) const fn dark() -> Self {
        Self {
            base: C_BASE,
            mantle: C_MANTLE,
            surface: C_SURFACE,
            overlay: C_OVERLAY,
            text: C_TEXT,
            subtext: C_SUBTEXT,
            muted: C_MUTED,
            dim: C_DIM,
            blue: C_BLUE,
            green: C_GREEN,
            yellow: C_YELLOW,
            red: C_RED,
            mauve: C_MAUVE,
            teal: C_TEAL,
            lavender: C_LAVENDER,
            focus: 0x252537,
        }
    }

    /// Catppuccin Latte tuned so every text and status color meets WCAG 2.1 AA
    /// (>= 4.5:1 contrast) against `base`, `mantle`, `surface`, and `overlay` (#46).
    pub(crate) const fn light() -> Self {
        Self {
            base: 0xeff1f5,
            mantle: 0xe6e9ef,
            surface: 0xd8dce6,
            overlay: 0xc7cbd6,
            text: 0x2c2f42,
            subtext: 0x3c3f55,
            muted: 0x454860,
            dim: 0x4c4f69,
            blue: 0x1244ad,
            green: 0x1b5712,
            yellow: 0x704304,
            red: 0x9b0b2a,
            mauve: 0x6221b5,
            teal: 0x0a565b,
            lavender: 0x3444b8,
            focus: 0xdad9e9,
        }
    }

    pub(crate) fn for_mode(mode: ThemeMode) -> Self {
        if mode.is_dark() {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Re-map the pure `status_color` classifier's Mocha constants onto the
    /// active palette so warnings/errors stay legible on the light background.
    pub(crate) fn status_color(&self, status: &str) -> u32 {
        match status_color(status) {
            C_YELLOW => self.yellow,
            C_RED => self.red,
            _ => self.green,
        }
    }

    /// Icon tint for a file kind, from the active palette. The standalone
    /// `kind_color` stays Mocha-based for its pure unit tests; this method is
    /// what the rendered rows and cells use.
    pub(crate) fn kind_color(&self, kind: FileKind) -> u32 {
        match kind {
            FileKind::Folder => self.blue,
            FileKind::Symlink => self.muted,
            FileKind::Image => self.green,
            FileKind::Code => self.lavender,
            FileKind::Archive => self.yellow,
            FileKind::Pdf => self.red,
            FileKind::Text => self.subtext,
            FileKind::Audio => self.mauve,
            FileKind::Video => self.teal,
            FileKind::Unknown => self.muted,
        }
    }
}

/// WCAG 2.1 relative luminance for a `0xRRGGBB` sRGB color.
#[cfg(test)]
pub(crate) fn wcag_relative_luminance(rgb: u32) -> f64 {
    pub(crate) fn channel(byte: u32) -> f64 {
        let v = f64::from(byte & 0xff) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgb >> 16) + 0.7152 * channel(rgb >> 8) + 0.0722 * channel(rgb)
}

/// WCAG 2.1 contrast ratio between two `0xRRGGBB` sRGB colors.
#[cfg(test)]
pub(crate) fn wcag_contrast_ratio(fg: u32, bg: u32) -> f64 {
    let l1 = wcag_relative_luminance(fg);
    let l2 = wcag_relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Icon colour per file kind (folders are blue, everything else is tinted).
///
/// Rendering now uses [`AppPalette::kind_color`]; this Mocha-only reference
/// remains for the pure unit test that checks the kinds stay distinguishable.
#[cfg(test)]
pub(crate) fn kind_color(kind: FileKind) -> u32 {
    match kind {
        FileKind::Folder => C_BLUE,
        // Symlinks reuse the muted tint already applied to them in the list
        // and grid render paths.
        FileKind::Symlink => C_MUTED,
        FileKind::Image => C_GREEN,
        FileKind::Code => C_LAVENDER,
        FileKind::Archive => C_YELLOW,
        FileKind::Pdf => C_RED,
        FileKind::Text => C_SUBTEXT,
        FileKind::Audio => C_MAUVE,
        FileKind::Video => C_TEAL,
        FileKind::Unknown => C_MUTED,
    }
}

/// Sentinels rendered in amber: stale search, cancellation, the read-only
/// settings notice and the `STATUS_*NO_*` "not available here" notices.
/// `STATUS_NO_SELECTION` is an operation refusal, not a success, so it belongs
/// here too (K03). Several `STATUS_*FAILED` strings (e.g. "変更できません")
/// are substrings of a longer `STATUS_*NO_*` notice, so [`status_color`]
/// lets the more specific notice win when it subsumes the error fragment.
/// An explicit `STATUS_ERROR_PREFIX` still takes priority in [`status_color`],
/// so wrapped errors that happen to contain a refusal suffix stay red.
pub(crate) const STATUS_WARNING_MARKERS: &[&str] = &[
    STATUS_SEARCH_STALE,
    STATUS_CANCELLED,
    STATUS_SETTINGS_READ_ONLY,
    // AV01: 退避して初期値で起動した通知も警告（書き込み自体は可能）。
    STATUS_SETTINGS_RESET_PREFIX,
    // X02: 未保存設定の破棄はデータ消失の通知で成功ではないが、失敗でもない。
    // 「できません」も持たないため、登録しないと成功 green に落ちていた。
    STATUS_SETTINGS_DISCARDED,
    STATUS_NO_SELECTION,
    STATUS_NO_CLIPBOARD,
    STATUS_DROP_NO_DESTINATION,
    STATUS_REDO_NO_TARGET,
    STATUS_TRASH_NO_COPY,
    STATUS_TRASH_NO_CUT,
    STATUS_TRASH_NO_PASTE,
    STATUS_TRASH_NO_RENAME,
    STATUS_TRASH_NO_PURGE,
    STATUS_TRASH_NO_HIDDEN,
    STATUS_TRASH_NO_SORT,
    // Refusal / empty-target notices are warnings, never success (L06).
    STATUS_TABS_ONLY_DIRECTORY,
    STATUS_BOOKMARKS_ONLY_DIRECTORY,
    STATUS_LAST_TAB,
    // M05: no-op unbind refuses an operation, so it is amber, never success.
    STATUS_KEYMAP_NO_UNBIND_PREFIX,
    STATUS_DROP_ONLY_DIRECTORY,
    STATUS_DROP_EMPTY,
    STATUS_TAB_RESTORE_EMPTY,
    STATUS_UNDO_EMPTY,
    STATUS_REDO_EMPTY,
    // N02: 「開けません」は「できません」を含まないため、登録しないと green になる。
    STATUS_CANNOT_OPEN_SUFFIX,
    // N03: ディレクトリ表示以外での機能拒否（肯定形だが拒否通知）。
    STATUS_PREVIEW_ONLY_DIRECTORY,
    STATUS_LOCATION_ONLY_DIRECTORY,
    STATUS_FUZZY_JUMP_ONLY_DIRECTORY,
    STATUS_PROPERTIES_ONLY_DIRECTORY,
    STATUS_SEARCH_ONLY_DIRECTORY,
    STATUS_NEW_FOLDER_ONLY_DIRECTORY,
    // N08 / N09: 件数上限・空の復元対象・空の検索語も操作拒否なので amber。
    STATUS_MAX_TABS_PREFIX,
    STATUS_RESTORE_EMPTY,
    STATUS_SEARCH_EMPTY_QUERY,
    // P03: 検索を開く前の案内は操作拒否なので amber（放置すると green になる）。
    STATUS_SEARCH_NOT_OPEN,
    // Q03: ブックマーク拒否は「できません」を含むが、具体的な拒否通知として
    // warning(amber) に分類する（error マーカーより先に判定される）。
    STATUS_BOOKMARK_NOT_PERSISTABLE,
    // Y08: 監視の初期化失敗は secondary slot が直接 p.yellow で描画するが、
    // 分類表との一貫性のため warning マーカーにも登録する。
    STATUS_WATCH_INIT_FAILED,
    // AB07: 一部無効 / 無効 も secondary slot が直接 p.yellow で描画する。
    // self.status を通らないためマーカー自体は表示経路に乗らないが、Y08 と
    // 同じく分類表との一貫性のため warning に登録する。
    STATUS_WATCH_PARTIAL,
    STATUS_WATCH_DISABLED,
];

/// Sentinels rendered in red: wrapped errors and the concrete
/// `STATUS_*FAILED` / partial-failure messages.
pub(crate) const STATUS_ERROR_MARKERS: &[&str] = &[
    STATUS_ERROR_PREFIX,
    // AR15: core::error が返す失敗フラグメント。prefix を付けずに
    // self.status へミラーされても success green に落ちないようにする。
    STATUS_CORE_NOT_FOUND_PREFIX,
    STATUS_CORE_UNSUPPORTED_PREFIX,
    STATUS_CORE_IO_FAILED,
    STATUS_CORE_UNKNOWN_ERROR,
    // AV08: IsADirectory / ReadOnlyFilesystem / StorageFull / InvalidTarget の
    // 失敗フラグメントも未登録だと green に落ちうるため error に登録する。
    STATUS_CORE_IS_A_DIRECTORY,
    STATUS_CORE_READ_ONLY_FS,
    STATUS_CORE_STORAGE_FULL,
    STATUS_CORE_INVALID_TARGET_PREFIX,
    STATUS_SETTINGS_SAVE_FAILED,
    // X01: 理由別の保存失敗は「できません」部分文字列で偶然赤くなっていただけ
    // なので、明示的なマーカーとして登録して回帰を防ぐ。
    STATUS_SETTINGS_SAVE_TOO_LARGE,
    STATUS_SETTINGS_SAVE_LOCKED,
    STATUS_SETTINGS_SAVE_CHANGED_ON_DISK,
    STATUS_RESCAN_FAILED,
    STATUS_TRASH_ALL_FAILED,
    STATUS_RESTORE_FAILED,
    STATUS_UNDO_FAILED,
    STATUS_REDO_FAILED,
    STATUS_RENAME_FAILED,
    STATUS_OP_FAILED_SUFFIX,
    STATUS_PARTIAL_FAILURE_SUFFIX,
    STATUS_TRASH_PARTIAL_FAILED,
    // A denied metadata read and a vanished path are both errors even though
    // neither message carries `STATUS_ERROR_PREFIX` (H02/H07).
    STATUS_ACCESS_DENIED,
    STATUS_PATH_GONE,
    // Missing drop/move targets and non-directory paths are concrete failures
    // too, not warnings: the requested operation could not be carried out
    // (I01). Keep them out of `STATUS_WARNING_MARKERS`.
    STATUS_TARGET_GONE,
    STATUS_TARGET_MISSING,
    STATUS_DROP_NOT_FOUND,
    STATUS_NOT_DIRECTORY,
    // M06: both suffixes carry a runtime value (`{name}` / `{n}`), so the
    // fixed part itself is the marker; otherwise these refusals read as success.
    STATUS_NOT_FOUND_SUFFIX,
    STATUS_MISSING_COUNT_SUFFIX,
    // Q02: P08 の「できません」拒否は STATUS_OP_FAILED_SUFFIX に包含的だが、
    // 明示的に登録してマーカー表の完全性をテストでも固定する。
    STATUS_SPECIAL_FILE_NO_COPY,
    STATUS_FOLDER_NO_PREVIEW,
    STATUS_SYMLINK_NO_PREVIEW,
    // R04 / R05: 動的な値を連結する失敗接頭辞も concrete failure として red。
    STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX,
    STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX,
    // X03 / X04 / X08: main.rs の format! 内に埋め込まれていた接頭辞 /
    // ローカル定数を strings.rs へ移し、同じマーカー表から色を決める。
    STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX,
    STATUS_TRASH_LOAD_FAILED_PREFIX,
    STATUS_UNDO_MISSING_SUFFIX,
    // AS03: 「既に存在します」側も MISSING と対称の concrete failure なので
    // 接尾辞自体を error マーカーに登録する。呼び出し側 (undo) は現在
    // STATUS_UNDO_FAILED を連結して赤くなるが、プレフィックスが外れても
    // 成功 green に落ちないようにする。
    STATUS_UNDO_EXISTS_SUFFIX,
    // X09 / Y01: 起動ディレクトリ拒否は strings.rs の分類表で error だが、
    // 「開けません」(STATUS_CANNOT_OPEN_SUFFIX) を含むため、単体では warning に
    // 負けていた。呼び出し側は STATUS_ERROR_PREFIX を付けるが（下の status_color
    // の早期 return も参照）、分類表との整合のため明示的に error 登録する。
    STATUS_INVALID_CLI_DIR,
    // AJ02: F2 名前変更の入力検証エラーは具体的な失敗として red。
    STATUS_RENAME_INVALID_EMPTY,
    STATUS_RENAME_INVALID_DOT,
    STATUS_RENAME_INVALID_SEPARATOR,
    STATUS_RENAME_INVALID_NUL,
    STATUS_RENAME_INVALID_RESERVED_PREFIX,
    STATUS_RENAME_INVALID_CHAR,
    // AM01: F2 の同期検証拒否（親なし / 同名あり）も concrete failure として red。
    // set_rename_error がミラーしたステータスが green に落ちないようにする。
    STATUS_RENAME_NO_PARENT,
    STATUS_RENAME_EXISTS_PREFIX,
    // AP01: 入力検証／拒否の定数 6 種はこれまで STATUS_ERROR_PREFIX を付けた
    // ミラー文言だけで赤くしていたため、prefix が外れると成功 green に落ちた。
    // 分類表（strings.rs::refusal_statuses_have_a_documented_colour_class）と
    // 同期させ、単体でも concrete error として赤く判定できるようにする。
    STATUS_KEYMAP_FORMAT_INVALID,
    STATUS_KEYMAP_LIMIT_PREFIX,
    STATUS_KEYMAP_INVALID_PREFIX,
    STATUS_TERMINAL_COMMAND_INVALID,
    STATUS_SAVED_SEARCH_NAME_REQUIRED,
    STATUS_SAVED_SEARCH_QUERY_REQUIRED,
];

/// Pure colour decision for the primary status text (U-01). An explicit
/// `STATUS_ERROR_PREFIX` is always red, stale/cancelled/`NO_*` warnings are
/// amber, other errors are red, and everything else stays success green.
/// `contains` also covers composed messages such as "…しました（一部失敗: …）".
///
/// AF01: 起動時の結合通知「設定を保存できませんでした / 設定を読み取り専用で
/// 開きました」では、`STATUS_PRIORITY` の「エラー > 操作通知」に従い赤が勝た
/// なければならない。エラー配列を警告配列より先に判定するだけでは、
/// 「ゴミ箱ビューではコピーできません」等の警告通知が汎用失敗接尾
/// `STATUS_OP_FAILED_SUFFIX`（「できません」）に一致して赤に化ける。そこで
/// エラーを先に判定しつつ、そのエラー断片がより具体的な警告通知に包含される
/// 場合だけ警告を優先する。具体的なエラーは警告より先に赤へ解決され、
/// 具体的な拒否通知は warning(amber) のまま維持される。
pub(crate) fn status_color(status: &str) -> u32 {
    // 「開けません」(N02) は warning マーカーだが、起動エラー
    // "エラー: 起動ディレクトリを開けませんでした" にも現れるため、明示的な
    // 接頭辞は常に最優先で赤にする。X09 / Y01: STATUS_INVALID_CLI_DIR 自体も
    // 「開けません」を含む concrete error なので同様に早期 return する。
    if status.contains(STATUS_ERROR_PREFIX) || status.contains(STATUS_INVALID_CLI_DIR) {
        return C_RED;
    }
    // エラーを警告より先に判定する。ただし「できません」等の汎用失敗断片は
    // 「コピーできません」等の具体的な拒否通知の部分文字列なので、そのエラー
    // 断片を包含する警告が一致したときだけ警告側を優先する（包含関係が無い
    // 保存失敗 + 読み取り専用の結合通知は素通りして赤になる）。
    if STATUS_ERROR_MARKERS.iter().copied().any(|error| {
        status.contains(error)
            && !STATUS_WARNING_MARKERS
                .iter()
                .copied()
                .any(|warning| status.contains(warning) && warning.contains(error))
    }) {
        C_RED
    } else if STATUS_WARNING_MARKERS.iter().any(|m| status.contains(m)) {
        C_YELLOW
    } else {
        C_GREEN
    }
}
