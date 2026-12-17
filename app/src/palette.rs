// SPDX-License-Identifier: AGPL-3.0-or-later
//! Theme color palette (`AppPalette`) and WCAG contrast helpers extracted from
//! `main.rs` (Issue #46).

use crate::icons::FileKind;
use crate::settings::ThemeChoice;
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

    /// Warm paper-toned light palette (Solarized/Sepia-inspired) tuned so
    /// every foreground meets WCAG 2.1 AA (>= 4.5:1) against all surfaces.
    pub(crate) const fn warm_light() -> Self {
        Self {
            base: 0xfbf6ec,
            mantle: 0xf4ecdc,
            surface: 0xe9dec8,
            overlay: 0xdccdb3,
            text: 0x262018,
            subtext: 0x382f24,
            muted: 0x453b2e,
            dim: 0x4f4335,
            blue: 0x0f4799,
            green: 0x1b5719,
            yellow: 0x6b4300,
            red: 0x991b1b,
            mauve: 0x5c2399,
            teal: 0x08555c,
            lavender: 0x323ea8,
            focus: 0xefe5d0,
        }
    }

    /// Calm Nordic slate-blue dark palette tuned so every foreground meets
    /// WCAG 2.1 AA (>= 4.5:1) against all surfaces.
    pub(crate) const fn nord() -> Self {
        Self {
            base: 0x242933,
            mantle: 0x1e222a,
            surface: 0x2e3440,
            overlay: 0x3b4252,
            text: 0xeceff4,
            subtext: 0xd8dee9,
            muted: 0xc5cddc,
            dim: 0xb7c0d1,
            blue: 0x88c0d0,
            green: 0xa3be8c,
            yellow: 0xebcb8b,
            red: 0xf5a3ad,
            mauve: 0xd4b0e0,
            teal: 0x8fbcbb,
            lavender: 0xa3bce8,
            focus: 0x2a303c,
        }
    }

    /// High-contrast light palette meeting WCAG 2.1 AAA (>= 7.0:1) on all surfaces.
    pub(crate) const fn high_contrast_light() -> Self {
        Self {
            base: 0xffffff,
            mantle: 0xf5f5f5,
            surface: 0xeaeaea,
            overlay: 0xdcdcdc,
            text: 0x000000,
            subtext: 0x141414,
            muted: 0x242424,
            dim: 0x2e2e2e,
            blue: 0x002d80,
            green: 0x004010,
            yellow: 0x4d2e00,
            red: 0x7a0014,
            mauve: 0x3d007a,
            teal: 0x003d42,
            lavender: 0x181c7a,
            focus: 0xe6f0ff,
        }
    }

    /// High-contrast dark palette meeting WCAG 2.1 AAA (>= 7.0:1) on all surfaces.
    pub(crate) const fn high_contrast_dark() -> Self {
        Self {
            base: 0x000000,
            mantle: 0x0a0a0a,
            surface: 0x181818,
            overlay: 0x242424,
            text: 0xffffff,
            subtext: 0xf0f0f0,
            muted: 0xe0e0e0,
            dim: 0xd0d0d0,
            blue: 0x80c4ff,
            green: 0x7dff9b,
            yellow: 0xffe478,
            red: 0xff8fa3,
            mauve: 0xd9a6ff,
            teal: 0x70f5e8,
            lavender: 0xa8b8ff,
            focus: 0x142238,
        }
    }

    pub(crate) fn for_mode(mode: ThemeMode) -> Self {
        if mode.is_dark() {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub(crate) fn for_choice(choice: ThemeChoice, resolved_mode: ThemeMode) -> Self {
        match choice {
            ThemeChoice::Dark => Self::dark(),
            ThemeChoice::Light => Self::light(),
            ThemeChoice::WarmLight => Self::warm_light(),
            ThemeChoice::Nord => Self::nord(),
            ThemeChoice::HighContrastLight => Self::high_contrast_light(),
            ThemeChoice::HighContrastDark => Self::high_contrast_dark(),
            ThemeChoice::System => Self::for_mode(resolved_mode),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::terminal_disabled_status;

    #[test]
    fn status_color_classifies_errors_warnings_and_success() {
        let wrapped_error = format!("{STATUS_ERROR_PREFIX}ファイルを読み取れません");
        // (status, expected colour): a table so every branch of the helper has
        // a concrete regression case, including composed messages.
        let cases = [
            (wrapped_error.as_str(), C_RED),
            (STATUS_SETTINGS_SAVE_FAILED, C_RED),
            // X01: 理由別の保存失敗も明示的な error マーカーとして赤を固定する。
            (STATUS_SETTINGS_SAVE_TOO_LARGE, C_RED),
            (STATUS_SETTINGS_SAVE_LOCKED, C_RED),
            // W06: 再スキャン失敗は ERROR_MARKERS 登録済みで red（表示は正しいが
            // 回帰表に欠けていたため、ここで明示的に固定する）。
            (STATUS_RESCAN_FAILED, C_RED),
            // Y01: 回帰表に欠けていた concrete error マーカーを全て固定する。
            (STATUS_TRASH_ALL_FAILED, C_RED),
            (STATUS_RENAME_FAILED, C_RED),
            // AN07: F2 名前変更の入力検証エラー 6 種も STATUS_ERROR_MARKERS
            // に登録済みの concrete error なので、回帰表でも赤を固定する。
            (STATUS_RENAME_INVALID_EMPTY, C_RED),
            (STATUS_RENAME_INVALID_DOT, C_RED),
            (STATUS_RENAME_INVALID_SEPARATOR, C_RED),
            (STATUS_RENAME_INVALID_NUL, C_RED),
            (STATUS_RENAME_INVALID_RESERVED_PREFIX, C_RED),
            (STATUS_RENAME_INVALID_CHAR, C_RED),
            // AM01: 同期検証の拒否文言自身も concrete error（ミラー前でも赤）。
            (STATUS_RENAME_NO_PARENT, C_RED),
            (STATUS_RENAME_EXISTS_PREFIX, C_RED),
            // AP01: キーマップ／ターミナル／保存検索の入力検証・拒否も
            // STATUS_ERROR_PREFIX に依存せず concrete error として赤を固定する。
            (STATUS_KEYMAP_FORMAT_INVALID, C_RED),
            (STATUS_KEYMAP_LIMIT_PREFIX, C_RED),
            (STATUS_KEYMAP_INVALID_PREFIX, C_RED),
            (STATUS_TERMINAL_COMMAND_INVALID, C_RED),
            (STATUS_SAVED_SEARCH_NAME_REQUIRED, C_RED),
            (STATUS_SAVED_SEARCH_QUERY_REQUIRED, C_RED),
            (STATUS_TRASH_PARTIAL_FAILED, C_RED),
            (STATUS_OP_FAILED_SUFFIX, C_RED),
            (STATUS_PARTIAL_FAILURE_SUFFIX, C_RED),
            (STATUS_NOT_FOUND_SUFFIX, C_RED),
            (STATUS_MISSING_COUNT_SUFFIX, C_RED),
            (STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX, C_RED),
            (STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX, C_RED),
            (STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX, C_RED),
            (STATUS_TRASH_LOAD_FAILED_PREFIX, C_RED),
            (STATUS_UNDO_MISSING_SUFFIX, C_RED),
            // X09 / Y01: 「開けません」を含むが concrete error なので赤。
            (STATUS_INVALID_CLI_DIR, C_RED),
            (STATUS_RESTORE_FAILED, C_RED),
            (STATUS_REDO_FAILED, C_RED),
            // AN07: UNDO 失敗も FAILED 系 concrete error として赤を固定する。
            (STATUS_UNDO_FAILED, C_RED),
            (STATUS_ACCESS_DENIED, C_RED),
            (STATUS_PATH_GONE, C_RED),
            // I01: a vanished drop/move target and a non-directory path are
            // failures, so they must not fall through to success green.
            (STATUS_TARGET_GONE, C_RED),
            (STATUS_TARGET_MISSING, C_RED),
            (STATUS_DROP_NOT_FOUND, C_RED),
            (STATUS_NOT_DIRECTORY, C_RED),
            // Q02: P08 の「できません」拒否は concrete failure として error(red)。
            (STATUS_SPECIAL_FILE_NO_COPY, C_RED),
            (STATUS_FOLDER_NO_PREVIEW, C_RED),
            (STATUS_SYMLINK_NO_PREVIEW, C_RED),
            ("コピーできません: 権限がありません", C_RED),
            ("3 件コピーしました（一部失敗: 権限がありません）", C_RED),
            (STATUS_SEARCH_STALE, C_YELLOW),
            (STATUS_CANCELLED, C_YELLOW),
            (STATUS_SETTINGS_READ_ONLY, C_YELLOW),
            // X02: 未保存設定の破棄通知は成功ではなく warning(amber)。
            (STATUS_SETTINGS_DISCARDED, C_YELLOW),
            // AG06: 設定保存の成功通知は破棄通知と対照的に success(green)。
            (STATUS_SETTINGS_SAVED, C_GREEN),
            // K03: "選択項目がありません" refuses an operation, so it is amber
            // rather than success green even without a *_FAILED phrase.
            (STATUS_NO_SELECTION, C_YELLOW),
            (STATUS_TRASH_NO_COPY, C_YELLOW),
            // Y01: 従来の回帰表になかった NO_* / TRASH_NO_* マーカーを固定する。
            (STATUS_NO_CLIPBOARD, C_YELLOW),
            (STATUS_DROP_NO_DESTINATION, C_YELLOW),
            (STATUS_TRASH_NO_CUT, C_YELLOW),
            (STATUS_TRASH_NO_PASTE, C_YELLOW),
            (STATUS_TRASH_NO_RENAME, C_YELLOW),
            (STATUS_TRASH_NO_PURGE, C_YELLOW),
            (STATUS_TRASH_NO_HIDDEN, C_YELLOW),
            (STATUS_TRASH_NO_SORT, C_YELLOW),
            (STATUS_KEYMAP_NO_UNBIND_PREFIX, C_YELLOW),
            // NO_* notices must win over the *_FAILED phrase they contain.
            (STATUS_REDO_NO_TARGET, C_YELLOW),
            // L06: refusal / empty-target notices are warnings, not success.
            (STATUS_TABS_ONLY_DIRECTORY, C_YELLOW),
            (STATUS_BOOKMARKS_ONLY_DIRECTORY, C_YELLOW),
            (STATUS_LAST_TAB, C_YELLOW),
            (STATUS_DROP_ONLY_DIRECTORY, C_YELLOW),
            (STATUS_DROP_EMPTY, C_YELLOW),
            (STATUS_TAB_RESTORE_EMPTY, C_YELLOW),
            (STATUS_UNDO_EMPTY, C_YELLOW),
            (STATUS_REDO_EMPTY, C_YELLOW),
            // N02: 「開けません」は「できません」を含まない拒否接尾。
            (STATUS_CANNOT_OPEN_SUFFIX, C_YELLOW),
            // N03: ディレクトリ表示でのみ使える機能の拒否（肯定形だが amber）。
            (STATUS_PREVIEW_ONLY_DIRECTORY, C_YELLOW),
            (STATUS_LOCATION_ONLY_DIRECTORY, C_YELLOW),
            (STATUS_FUZZY_JUMP_ONLY_DIRECTORY, C_YELLOW),
            (STATUS_PROPERTIES_ONLY_DIRECTORY, C_YELLOW),
            (STATUS_SEARCH_ONLY_DIRECTORY, C_YELLOW),
            (STATUS_NEW_FOLDER_ONLY_DIRECTORY, C_YELLOW),
            // N08 / N09: 上限・空対象・空検索語の拒否。
            (STATUS_MAX_TABS_PREFIX, C_YELLOW),
            (STATUS_RESTORE_EMPTY, C_YELLOW),
            (STATUS_SEARCH_EMPTY_QUERY, C_YELLOW),
            // P03: 検索未オープンの案内も拒否通知として amber。
            (STATUS_SEARCH_NOT_OPEN, C_YELLOW),
            // Q03: 「できません」を含むが具体的な拒否通知なので warning(amber)。
            (STATUS_BOOKMARK_NOT_PERSISTABLE, C_YELLOW),
            // Y08: 監視の初期化失敗は secondary slot で直接黄色に描画されるが、
            // 色分類でも warning マーカーとして固定する。
            (STATUS_WATCH_INIT_FAILED, C_YELLOW),
            // AC04: 部分的/無効な監視も STATUS_WARNING_MARKERS 登録済みなので、
            // 回帰表にも固定して成功 green への落下を防ぐ。
            (STATUS_WATCH_PARTIAL, C_YELLOW),
            (STATUS_WATCH_DISABLED, C_YELLOW),
            // W10: 「キャンセルしています…」は進行中の一時通知で拒否ではない。
            // 完了通知 STATUS_CANCELLED（黄色）と意図的に色を分け、成功 green
            // のままとする。strings.rs の分類表と同じ判断をここでも固定する。
            (STATUS_CANCELLING, C_GREEN),
            (STATUS_CHANGED, C_GREEN),
            // Q02: 同一フォルダへの操作は拒否ではなく不要な操作を行わない
            // 情報通知なので、従来どおり成功 green のまま。
            (STATUS_SAME_DIRECTORY_NO_MOVE, C_GREEN),
            (STATUS_DROP_SAME_DIRECTORY, C_GREEN),
            ("3 件をコピーしました", C_GREEN),
            ("", C_GREEN),
        ];
        for (status, expected) in cases {
            assert_eq!(status_color(status), expected, "status = {status:?}");
        }
        // The partial-failure suffix alone must also be classified as an error.
        assert_eq!(
            status_color(&format!(
                "移動しました{STATUS_PARTIAL_FAILURE_SUFFIX}理由）"
            )),
            C_RED
        );
        // Composed properties statuses carry a path after the sentinel.
        assert_eq!(
            status_color(&format!("{STATUS_ACCESS_DENIED}: /tmp/props")),
            C_RED
        );
        assert_eq!(
            status_color(&format!("{STATUS_PATH_GONE}: /tmp/props")),
            C_RED
        );
        // The same sentinels appear with a path appended at their call sites.
        for marker in [
            STATUS_TARGET_GONE,
            STATUS_TARGET_MISSING,
            STATUS_DROP_NOT_FOUND,
            STATUS_NOT_DIRECTORY,
        ] {
            assert_eq!(
                status_color(&format!("{marker}: /tmp/target")),
                C_RED,
                "composed status for {marker:?} must be red"
            );
        }
        // N02: 実際の 3 箇所の呼び出し文も warning になることを確認する。
        let disabled = terminal_disabled_status();
        assert!(disabled.contains(STATUS_CANNOT_OPEN_SUFFIX), "{disabled}");
        // S07: 文言は strings.rs の接尾 + 理由/復帰導線から組み立てる
        // （完全一致の文言テストは strings.rs 側に置く）。
        assert_eq!(
            disabled,
            format!("ターミナルを{STATUS_CANNOT_OPEN_SUFFIX}{STATUS_TERMINAL_DISABLED_HINT}")
        );
        assert_eq!(status_color(&disabled), C_YELLOW, "{disabled}");
        // W01: 2 箇所の拒否接頭辞も strings.rs の定数から組み立てる。
        for status in [
            format!("{STATUS_TRASH_NO_TERMINAL_PREFIX}{STATUS_CANNOT_OPEN_SUFFIX}"),
            format!("{STATUS_FILE_NO_NEW_TAB_PREFIX}{STATUS_CANNOT_OPEN_SUFFIX}"),
        ] {
            assert_eq!(status_color(&status), C_YELLOW, "{status}");
        }
        // W10: 一時進行通知は警告・エラーのどちらのマーカーにも登録しない。
        assert!(!STATUS_WARNING_MARKERS.contains(&STATUS_CANCELLING));
        assert!(!STATUS_ERROR_MARKERS.contains(&STATUS_CANCELLING));
        // N02 のマーカー追加で、明示的なエラー接頭辞付き起動エラーが
        // amber に落ちないこと（接頭辞優先）も同時に検証する。
        let cli_error = format!("{STATUS_ERROR_PREFIX}{STATUS_INVALID_CLI_DIR}");
        assert_eq!(status_color(&cli_error), C_RED, "{cli_error}");
    }

    #[test]
    fn core_error_fragments_are_classified_as_errors() {
        // AR15: core::error の失敗フラグメントは、ラップ用 prefix が無くても
        // red に分類されなければならない（未登録だと green に落ちた）。
        for status in [
            format!("{STATUS_CORE_NOT_FOUND_PREFIX}/tmp/missing"),
            format!("{STATUS_CORE_UNSUPPORTED_PREFIX}reflink"),
            format!("/tmp/x: {STATUS_CORE_IO_FAILED} (EIO)"),
            format!("/tmp/x: {STATUS_CORE_UNKNOWN_ERROR} (ENOENT)"),
            // AV08: 残り 4 種も prefix なしで赤く分類されなければならない。
            format!("/tmp/x: {STATUS_CORE_IS_A_DIRECTORY} (EISDIR)"),
            format!("/tmp/x: {STATUS_CORE_READ_ONLY_FS} (EROFS)"),
            format!("/tmp/x: {STATUS_CORE_STORAGE_FULL} (ENOSPC)"),
            format!("{STATUS_CORE_INVALID_TARGET_PREFIX}理由"),
        ] {
            assert_eq!(status_color(&status), C_RED, "status = {status:?}");
        }
        // 各定数単体（マーカーとしての完全性）も赤。
        for marker in [
            STATUS_CORE_NOT_FOUND_PREFIX,
            STATUS_CORE_UNSUPPORTED_PREFIX,
            STATUS_CORE_IO_FAILED,
            STATUS_CORE_UNKNOWN_ERROR,
            STATUS_CORE_IS_A_DIRECTORY,
            STATUS_CORE_READ_ONLY_FS,
            STATUS_CORE_STORAGE_FULL,
            STATUS_CORE_INVALID_TARGET_PREFIX,
        ] {
            assert_eq!(status_color(marker), C_RED, "marker = {marker:?}");
            assert!(STATUS_ERROR_MARKERS.contains(&marker));
        }
    }

    #[test]
    fn palette_status_color_uses_active_theme_colors() {
        let dark = AppPalette::dark();
        let light = AppPalette::light();
        // (status, Mocha expectation, Latte expectation). The pure classifier
        // returns Mocha constants, so the palette must remap them per theme.
        let cases = [
            (STATUS_SEARCH_STALE, dark.yellow, light.yellow),
            (STATUS_CANCELLED, dark.yellow, light.yellow),
            (STATUS_SETTINGS_READ_ONLY, dark.yellow, light.yellow),
            // X02: 破棄通知もテーマごとの warning 色へマップされる。
            (STATUS_SETTINGS_DISCARDED, dark.yellow, light.yellow),
            (STATUS_NO_SELECTION, dark.yellow, light.yellow),
            // Y01: 回帰表に欠けていた NO_* / keymap / bookmark の warning。
            (STATUS_NO_CLIPBOARD, dark.yellow, light.yellow),
            (STATUS_DROP_NO_DESTINATION, dark.yellow, light.yellow),
            (STATUS_TRASH_NO_CUT, dark.yellow, light.yellow),
            (STATUS_TRASH_NO_PASTE, dark.yellow, light.yellow),
            (STATUS_TRASH_NO_RENAME, dark.yellow, light.yellow),
            (STATUS_TRASH_NO_PURGE, dark.yellow, light.yellow),
            (STATUS_TRASH_NO_HIDDEN, dark.yellow, light.yellow),
            (STATUS_TRASH_NO_SORT, dark.yellow, light.yellow),
            (STATUS_KEYMAP_NO_UNBIND_PREFIX, dark.yellow, light.yellow),
            (STATUS_BOOKMARK_NOT_PERSISTABLE, dark.yellow, light.yellow),
            // Y08: 監視の初期化失敗も warning 色へマップされる。
            (STATUS_WATCH_INIT_FAILED, dark.yellow, light.yellow),
            // AC04: 部分的/無効な監視の警告もテーマ色へマップされる。
            (STATUS_WATCH_PARTIAL, dark.yellow, light.yellow),
            (STATUS_WATCH_DISABLED, dark.yellow, light.yellow),
            // L06: refusal / empty-target notices use the warning color.
            (STATUS_TABS_ONLY_DIRECTORY, dark.yellow, light.yellow),
            (STATUS_BOOKMARKS_ONLY_DIRECTORY, dark.yellow, light.yellow),
            (STATUS_LAST_TAB, dark.yellow, light.yellow),
            (STATUS_DROP_ONLY_DIRECTORY, dark.yellow, light.yellow),
            (STATUS_DROP_EMPTY, dark.yellow, light.yellow),
            (STATUS_TAB_RESTORE_EMPTY, dark.yellow, light.yellow),
            (STATUS_UNDO_EMPTY, dark.yellow, light.yellow),
            (STATUS_REDO_EMPTY, dark.yellow, light.yellow),
            (STATUS_TRASH_NO_COPY, dark.yellow, light.yellow),
            // N02 / N03 / N08 / N09: 新規の拒否通知もテーマ色へマップされる。
            (STATUS_CANNOT_OPEN_SUFFIX, dark.yellow, light.yellow),
            (STATUS_PREVIEW_ONLY_DIRECTORY, dark.yellow, light.yellow),
            (STATUS_LOCATION_ONLY_DIRECTORY, dark.yellow, light.yellow),
            (STATUS_FUZZY_JUMP_ONLY_DIRECTORY, dark.yellow, light.yellow),
            (STATUS_PROPERTIES_ONLY_DIRECTORY, dark.yellow, light.yellow),
            (STATUS_SEARCH_ONLY_DIRECTORY, dark.yellow, light.yellow),
            (STATUS_NEW_FOLDER_ONLY_DIRECTORY, dark.yellow, light.yellow),
            (STATUS_MAX_TABS_PREFIX, dark.yellow, light.yellow),
            (STATUS_RESTORE_EMPTY, dark.yellow, light.yellow),
            (STATUS_SEARCH_EMPTY_QUERY, dark.yellow, light.yellow),
            (STATUS_SEARCH_NOT_OPEN, dark.yellow, light.yellow),
            (STATUS_ERROR_PREFIX, dark.red, light.red),
            (STATUS_SETTINGS_SAVE_FAILED, dark.red, light.red),
            // X01: 理由別の保存失敗もテーマごとの error 色へマップされる。
            (STATUS_SETTINGS_SAVE_TOO_LARGE, dark.red, light.red),
            (STATUS_SETTINGS_SAVE_LOCKED, dark.red, light.red),
            (STATUS_ACCESS_DENIED, dark.red, light.red),
            (STATUS_PATH_GONE, dark.red, light.red),
            (STATUS_TARGET_GONE, dark.red, light.red),
            (STATUS_TARGET_MISSING, dark.red, light.red),
            (STATUS_DROP_NOT_FOUND, dark.red, light.red),
            (STATUS_NOT_DIRECTORY, dark.red, light.red),
            // Y01: 回帰表に欠けていた concrete error マーカーもテーマ色へ。
            (STATUS_RESCAN_FAILED, dark.red, light.red),
            (STATUS_TRASH_ALL_FAILED, dark.red, light.red),
            (STATUS_RESTORE_FAILED, dark.red, light.red),
            (STATUS_UNDO_FAILED, dark.red, light.red),
            (STATUS_RENAME_FAILED, dark.red, light.red),
            (STATUS_OP_FAILED_SUFFIX, dark.red, light.red),
            (STATUS_PARTIAL_FAILURE_SUFFIX, dark.red, light.red),
            (STATUS_NOT_FOUND_SUFFIX, dark.red, light.red),
            (STATUS_MISSING_COUNT_SUFFIX, dark.red, light.red),
            (STATUS_SPECIAL_FILE_NO_COPY, dark.red, light.red),
            (STATUS_FOLDER_NO_PREVIEW, dark.red, light.red),
            (STATUS_SYMLINK_NO_PREVIEW, dark.red, light.red),
            (STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX, dark.red, light.red),
            (STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX, dark.red, light.red),
            (STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX, dark.red, light.red),
            (STATUS_TRASH_LOAD_FAILED_PREFIX, dark.red, light.red),
            (STATUS_UNDO_MISSING_SUFFIX, dark.red, light.red),
            // X09 / Y01: 接頭辞付きでなくても concrete error として赤。
            (STATUS_INVALID_CLI_DIR, dark.red, light.red),
            ("3 件をコピーしました", dark.green, light.green),
            ("", dark.green, light.green),
        ];
        for (status, expected_dark, expected_light) in cases {
            assert_eq!(dark.status_color(status), expected_dark, "dark: {status:?}");
            assert_eq!(
                light.status_color(status),
                expected_light,
                "light: {status:?}"
            );
        }
        // Light results must not be the Mocha constants the classifier emits.
        assert_ne!(light.yellow, C_YELLOW);
        assert_ne!(light.red, C_RED);
        assert_ne!(light.status_color(STATUS_SEARCH_STALE), C_YELLOW);
        assert_ne!(light.status_color(STATUS_ERROR_PREFIX), C_RED);
    }

    #[test]
    fn palette_kind_color_uses_active_theme_colors() {
        let dark = AppPalette::dark();
        let light = AppPalette::light();
        let cases = [
            (FileKind::Folder, dark.blue, light.blue),
            (FileKind::Symlink, dark.muted, light.muted),
            (FileKind::Image, dark.green, light.green),
            (FileKind::Code, dark.lavender, light.lavender),
            (FileKind::Archive, dark.yellow, light.yellow),
            (FileKind::Pdf, dark.red, light.red),
            (FileKind::Text, dark.subtext, light.subtext),
            (FileKind::Audio, dark.mauve, light.mauve),
            (FileKind::Video, dark.teal, light.teal),
            (FileKind::Unknown, dark.muted, light.muted),
        ];
        for (kind, expected_dark, expected_light) in cases {
            assert_eq!(dark.kind_color(kind), expected_dark, "dark: {kind:?}");
            assert_eq!(light.kind_color(kind), expected_light, "light: {kind:?}");
            assert_ne!(
                expected_light, expected_dark,
                "light kind {kind:?} must not reuse the Mocha tint"
            );
        }
        // Explicit Mocha-constant checks: the light palette must not fall back.
        assert_ne!(light.kind_color(FileKind::Folder), C_BLUE);
        assert_ne!(light.kind_color(FileKind::Pdf), C_RED);
        assert_ne!(light.kind_color(FileKind::Archive), C_YELLOW);
    }

    #[test]
    fn palette_status_color_covers_all_warning_and_error_markers() {
        // Y01: マーカーの重複は strings.rs の分類表との相互照合を曖昧にし、
        // 削除漏れを見逃す原因になるため、両配列で一意性を固定する。
        for (markers, label) in [
            (STATUS_WARNING_MARKERS, "warning"),
            (STATUS_ERROR_MARKERS, "error"),
        ] {
            let mut seen = std::collections::HashSet::new();
            for marker in markers {
                assert!(seen.insert(*marker), "duplicate {label} marker: {marker}");
            }
        }
        for palette in [AppPalette::dark(), AppPalette::light()] {
            for marker in STATUS_WARNING_MARKERS {
                assert_eq!(
                    palette.status_color(marker),
                    palette.yellow,
                    "warning marker {marker:?} must be amber"
                );
            }
            for marker in STATUS_ERROR_MARKERS {
                assert_eq!(
                    palette.status_color(marker),
                    palette.red,
                    "error marker {marker:?} must be red"
                );
            }
        }
    }

    #[test]
    fn kind_colors_are_distinct_per_file_kind() {
        use std::collections::HashSet;
        let kinds = [
            FileKind::Folder,
            FileKind::Image,
            FileKind::Code,
            FileKind::Archive,
            FileKind::Pdf,
            FileKind::Text,
            FileKind::Audio,
            FileKind::Video,
            FileKind::Unknown,
        ];
        let colors: HashSet<u32> = kinds.iter().map(|kind| kind_color(*kind)).collect();
        assert_eq!(colors.len(), kinds.len(), "each kind needs its own color");
        // Symlinks intentionally reuse the muted tint already applied to them
        // in the list and grid render paths, so they are excluded above.
        assert_eq!(kind_color(FileKind::Symlink), C_MUTED);
    }

    #[test]
    fn app_palettes_meet_wcag_aa_contrast_on_all_surfaces() {
        const WCAG_AA_NORMAL_TEXT: f64 = 4.5;
        for (theme_name, palette) in [
            ("dark", AppPalette::dark()),
            ("light", AppPalette::light()),
            ("warm_light", AppPalette::warm_light()),
            ("nord", AppPalette::nord()),
            ("high_contrast_light", AppPalette::high_contrast_light()),
            ("high_contrast_dark", AppPalette::high_contrast_dark()),
        ] {
            let backgrounds = [
                ("base", palette.base),
                ("mantle", palette.mantle),
                ("surface", palette.surface),
                ("overlay", palette.overlay),
            ];
            let foregrounds = [
                ("text", palette.text),
                ("subtext", palette.subtext),
                ("muted", palette.muted),
                ("dim", palette.dim),
                ("blue", palette.blue),
                ("green", palette.green),
                ("yellow", palette.yellow),
                ("red", palette.red),
                ("mauve", palette.mauve),
                ("teal", palette.teal),
                ("lavender", palette.lavender),
            ];
            let min_ratio = if theme_name.starts_with("high_contrast_") {
                7.0
            } else {
                WCAG_AA_NORMAL_TEXT
            };
            for (bg_name, bg) in backgrounds {
                for (fg_name, fg) in foregrounds {
                    let ratio = wcag_contrast_ratio(fg, bg);
                    assert!(
                        ratio >= min_ratio,
                        "{theme_name} palette {fg_name} (#{fg:06x}) on {bg_name} (#{bg:06x}) has contrast {ratio:.2}:1 (< {min_ratio}:1)"
                    );
                }
            }
        }
    }
}
