//! Pure status-formatting and settings-reconciliation helpers.

use crate::keymap::canonical_chord;
use crate::palette::AppPalette;
use crate::settings::{Settings, SettingsSaveError, ThemeChoice, ViewLayout, MAX_KEYMAP_OVERRIDES};
use crate::strings::{
    DIALOG_FOOTER_HINT, DIALOG_FOOTER_HINT_READ_ONLY, STATUS_ERROR_PREFIX,
    STATUS_KEYMAP_LIMIT_PREFIX, STATUS_KEYMAP_LIMIT_SUFFIX, STATUS_KEYMAP_NO_UNBIND_HINT,
    STATUS_KEYMAP_NO_UNBIND_PREFIX, STATUS_SAVED_SEARCH_CAP_HINT,
    STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX, STATUS_SETTINGS_DISCARDED, STATUS_SETTINGS_READ_ONLY,
    STATUS_SETTINGS_READ_ONLY_HINT, STATUS_SETTINGS_SAVE_CHANGED_ON_DISK,
    STATUS_SETTINGS_SAVE_FAILED, STATUS_SETTINGS_SAVE_LOCKED, STATUS_SETTINGS_SAVE_TOO_LARGE,
    THEME_LABEL_DARK, THEME_LABEL_LIGHT, THEME_LABEL_SYSTEM,
};

/// Short status label for a theme preference. Both theme entry points (the
/// Alt+Shift+T toggle and the settings overlay Save) use it so a switch is
/// reported identically (G07).
pub(crate) fn theme_choice_label(choice: ThemeChoice) -> &'static str {
    match choice {
        ThemeChoice::Light => THEME_LABEL_LIGHT,
        ThemeChoice::Dark => THEME_LABEL_DARK,
        ThemeChoice::System => THEME_LABEL_SYSTEM,
    }
}

/// Caption of a saved-search chip. The name comes first so the list can be
/// scanned quickly, with the saved query shown for confirmation (F6-49).
pub(crate) fn saved_search_caption(name: &str, query: &str) -> String {
    format!("{name}: {query}")
}

/// Status shown after a saved-search save click. Rejected saves are reported
/// explicitly so a click is never silently ignored (F6-49).
pub(crate) fn saved_search_save_status(name: &str, stored: bool) -> String {
    if stored {
        format!("検索を保存しました: {name}")
    } else {
        // 空の名前／検索語は呼び出し側で別メッセージとして扱われるため、ここ
        // は保存件数の上限に達した場合の案内とする（F6-49 / R04）。
        format!("{STATUS_SAVED_SEARCH_SAVE_FAILED_PREFIX}{name}{STATUS_SAVED_SEARCH_CAP_HINT}")
    }
}

/// Status-bar copy of a settings-card validation error. The card footer already
/// paints the raw message red; the status bar needs the error prefix to get the
/// same treatment from `status_color`. Keeping this composition in one pure
/// function lets the regression test exercise the handler's actual message
/// instead of rebuilding the prefix by hand (G13).
pub(crate) fn settings_validation_status(message: &str) -> String {
    format!("{STATUS_ERROR_PREFIX}{message}")
}

/// Status shown when Esc / backdrop dismissal drops unsaved settings edits.
/// A clean form needs no notice; only a dirty one loses work (H03).
pub(crate) fn settings_discard_status(dirty: bool) -> Option<&'static str> {
    dirty.then_some(STATUS_SETTINGS_DISCARDED)
}

/// Caption for the keymap dialog's `bind` command. Kept pure so the chord in
/// the success notice can be regression-tested against the canonical form that
/// `upsert_keymap_override` persists and F1 help displays (N06).
pub(crate) fn keymap_bind_caption(action: &str, chord: &str) -> String {
    format!(
        "キーマップを設定しました: {action} → {}",
        canonical_chord(chord)
    )
}

/// Caption for the keymap dialog's `unbind` command. Kept pure so the no-op
/// branch (K02) can be regression-tested without a GPUI `Context`.
pub(crate) fn keymap_unbind_caption(removed: bool, action: &str) -> String {
    if removed {
        format!("キーマップを解除しました: {action}")
    } else {
        format!("{STATUS_KEYMAP_NO_UNBIND_PREFIX}{action}{STATUS_KEYMAP_NO_UNBIND_HINT}")
    }
}

/// Keymap override limit notice (V04). Both the Alt+K dialog and the settings
/// card hit this cap, so the dynamic count is composed in one place only.
pub(crate) fn keymap_limit_status() -> String {
    format!("{STATUS_KEYMAP_LIMIT_PREFIX}{MAX_KEYMAP_OVERRIDES}{STATUS_KEYMAP_LIMIT_SUFFIX}")
}

/// Choose the status to show after a settings write (Bug L01). The caller's
/// success message is used only when the write succeeded; otherwise the
/// dedicated save-failure status wins, even when the UI action itself worked.
pub(crate) fn settings_save_status(saved: bool, success: String) -> String {
    if saved {
        success
    } else {
        STATUS_SETTINGS_SAVE_FAILED.to_string()
    }
}

/// Pure mapping from a save error to an accurate user-facing notice (U03).
pub(crate) fn settings_save_error_status(error: Option<SettingsSaveError>) -> Option<String> {
    match error {
        Some(SettingsSaveError::TooLarge) => Some(STATUS_SETTINGS_SAVE_TOO_LARGE.to_string()),
        Some(SettingsSaveError::Locked) => Some(STATUS_SETTINGS_SAVE_LOCKED.to_string()),
        Some(SettingsSaveError::Io) | None => None,
    }
}

/// BF04: `ChangedOnDisk` is represented as a downcastable `Io` payload so the
/// exhaustive match above stays intact, but the user must see why the write
/// was rejected and how to recover.
pub(crate) fn settings_changed_on_disk_status(settings: &Settings) -> Option<String> {
    settings
        .changed_on_disk
        .get()
        .then(|| STATUS_SETTINGS_SAVE_CHANGED_ON_DISK.to_string())
}

/// Start-up writes call `save_settings()` before any status bar is live, so the
/// failure must be turned into a notice here (V01). Use the concrete reason
/// recorded in `settings.last_save_error` when there is one; only fall back to
/// the generic notice for plain I/O failures / unknown causes.
pub(crate) fn startup_save_failure_status(settings: &Settings) -> String {
    settings_changed_on_disk_status(settings)
        .or_else(|| settings_save_error_status(settings.last_save_error.get()))
        .unwrap_or_else(|| STATUS_SETTINGS_SAVE_FAILED.to_string())
}

/// Read-only notice shared by startup and every skipped write (W08). When a
/// corrupt/unsupported settings file was rejected, `load_error` holds the
/// concrete reason; showing only the generic notice hides why the file is
/// read-only and what the user can do about it (F6-36: 理由 + 復帰導線).
pub(crate) fn settings_read_only_status(settings: &Settings) -> String {
    match settings.load_error.as_deref() {
        Some(reason) if !reason.is_empty() => {
            format!("{STATUS_SETTINGS_READ_ONLY}: {reason}{STATUS_SETTINGS_READ_ONLY_HINT}")
        }
        _ => STATUS_SETTINGS_READ_ONLY.to_string(),
    }
}

/// AT01: Alt+T / Alt+K のダイアログ脚文をセッションに応じて選ぶ。
/// 読み取り専用では `save_settings()` がディスクへ書き込まないため、
/// 「Enter で保存」を含まない専用文言を表示する。ダイアログ自体は
/// 従来どおり開ける（確定操作は入力内容の確認に使える）。
pub(crate) fn dialog_footer_hint_for_session(read_only: bool) -> &'static str {
    if read_only {
        DIALOG_FOOTER_HINT_READ_ONLY
    } else {
        DIALOG_FOOTER_HINT
    }
}

/// Status shown after a settings write, accounting for skipped writes (F04).
/// `save()` returns `true` for read-only / ephemeral sessions even though no
/// file was written, so those sessions must get the dedicated read-only notice
/// instead of the caller's success message — the same behaviour the settings
/// overlay already had. Rollback is still decided by the raw `saved` flag: a
/// skipped write keeps the in-memory preview for the current session.
///
/// `attempted` tells whether `save()` was actually called. No-op callers (an
/// unchanged label, a rejected saved-search add, …) never reach `save()`, so
/// there is nothing to skip: their own rejection message must survive instead
/// of being masked by `STATUS_SETTINGS_READ_ONLY` (I02).
pub(crate) fn settings_write_status(
    settings: &Settings,
    saved: bool,
    attempted: bool,
    success: String,
) -> String {
    if !attempted {
        return success;
    }
    if settings.write_was_skipped() {
        settings_read_only_status(settings)
    } else if !saved {
        // U03: prefer the concrete reason recorded by `save_with_reason`.
        settings_changed_on_disk_status(settings)
            .or_else(|| settings_save_error_status(settings.last_save_error.get()))
            .unwrap_or_else(|| settings_save_status(saved, success))
    } else {
        settings_save_status(saved, success)
    }
}

/// AW11: the startup notice naming the backup path survives in
/// `Settings::settings_reset_notice`, but the status bar moves on with the
/// first user action. Expose the same notice to the settings dialog so the
/// backup location stays inspectable for the whole session.
pub(crate) fn settings_reset_status(settings: &Settings) -> Option<String> {
    settings
        .settings_reset_notice
        .clone()
        .filter(|notice| !notice.is_empty())
}

/// Status shown after a view switch. Only a real write reports the switch; a
/// skipped (read-only / ephemeral) write shows the read-only notice and a failed
/// write shows the save-failure notice, so `set_view` never silently drops the
/// outcome of `save_settings` (H05/H14/H15).
pub(crate) fn set_view_status(settings: &Settings, saved: bool, mode: ViewLayout) -> String {
    let success = match mode {
        ViewLayout::Details => "詳細リストに切り替えました".to_string(),
        ViewLayout::Icons => "アイコングリッドに切り替えました".to_string(),
    };
    settings_write_status(settings, saved, true, success)
}

/// Pure rollback decision shared by the seven write paths that preview settings
/// in memory before persisting them (the settings overlay Save, the terminal
/// command dialog, the keymap dialog, `toggle_theme`, `set_sort`,
/// `toggle_hidden` and `set_view`). A failed write leaves disk at the old
/// values, so the previewed in-memory values must be discarded to keep both in
/// sync (D13/H01).
pub(crate) fn settings_write_needs_rollback(saved: bool) -> bool {
    !saved
}

/// AZ04: reason shown inside a settings editor dialog (Alt+T / Alt+K) when the
/// write failed. `rollback_settings` puts the persisted value back in memory,
/// so closing the dialog would throw away the user's input with no way to
/// retry: the caller keeps it open and copies this text into its `error` slot.
/// Pure so the exact reason (concrete `last_save_error` first, generic notice
/// as fallback) can be pinned without a GPUI `Context`.
pub(crate) fn settings_editor_write_failure_reason(settings: &Settings, saved: bool) -> String {
    settings_write_status(
        settings,
        saved,
        true,
        STATUS_SETTINGS_SAVE_FAILED.to_string(),
    )
}

/// AX19: whether a settings Save changed something that affects the visible
/// list (its entry set, ordering or columns). Pure so it can be tested without
/// a GPUI `Context`; a theme / keymap / terminal-command-only change must not
/// re-run the search query (which would also issue a second, unchecked save).
pub(crate) fn settings_change_affects_list(before: &Settings, after: &Settings) -> bool {
    before.sort != after.sort
        || before.column_prefs != after.column_prefs
        || before.show_hidden != after.show_hidden
        || before.show_thumbnails != after.show_thumbnails
        || before.view != after.view
}

/// Restore settings from `snapshot` while keeping the **live-only** state that
/// the just-failed `save_with_reason()` recorded (AW02). Live-only means:
/// `last_save_error` / `changed_on_disk` Cells and `load_fingerprint`. All
/// three are `#[serde(skip)]` and excluded from `PartialEq`; none describes a
/// persisted preference, so carrying them across is consistent with the
/// contract that every persisted/previewed field still comes from `snapshot`.
///
/// - The two Cells keep the specific ChangedOnDisk / TooLarge / Locked notice
///   from degrading to a generic save-failure message (R2/BG01).
/// - `load_fingerprint` must be the *pre-reload* baseline, not the fresh one a
///   re-read `Settings::load()` carries. Adopting the fresh fingerprint would
///   treat another instance's write as our own and let a later save silently
///   overwrite it — i.e. remove the lost-update guard (R2/BJ06). Recovery from
///   a refused save is a restart, so the stale baseline is deliberate: every
///   later save keeps conflicting until the view is recreated.
pub(crate) fn settings_with_live_save_error(mut snapshot: Settings, live: &Settings) -> Settings {
    snapshot.last_save_error.set(live.last_save_error.get());
    snapshot.changed_on_disk.set(live.changed_on_disk.get());
    snapshot.load_fingerprint = live.load_fingerprint.clone();
    snapshot
}

/// R2/BJ07: restore **only** the fields the seven preview-then-write paths
/// mutate, leaving every disk-synced field (bookmarks, saved searches,
/// `last_dir` / `recent_dirs`, tabs, window sessions, …) at the value the
/// refused-save re-read put in `live` (BI02/BH13). Restoring the whole snapshot
/// here would undo that disk sync with the stale pre-preview values, and — via
/// [`settings_with_live_save_error`] — would also resurrect the old fingerprint
/// if it were ever re-captured. Everything else, including the live-only
/// Cells / fingerprint, is inherited from `live` by the shared helper.
pub(crate) fn settings_restoring_preview_fields(snapshot: &Settings, live: &Settings) -> Settings {
    let mut restored = live.clone();
    restored.theme = snapshot.theme;
    restored.theme_choice = snapshot.theme_choice;
    restored.view = snapshot.view;
    restored.show_hidden = snapshot.show_hidden;
    restored.show_thumbnails = snapshot.show_thumbnails;
    restored.sort = snapshot.sort;
    restored.column_prefs = snapshot.column_prefs.clone();
    restored.keymap = snapshot.keymap.clone();
    restored.terminal_command = snapshot.terminal_command.clone();
    settings_with_live_save_error(restored, live)
}

/// BK01: restore **only** `recent_searches` — the sole field
/// [`Settings::record_search`] mutates — after a refused search-history write.
/// Every other field (bookmarks, saved searches, `last_dir` / `recent_dirs`,
/// tabs, window sessions, …) stays at the value the refused-save re-read put
/// in `live` (BI02/BH13/BJ07). Restoring the whole pre-`record_search` snapshot
/// here would rewind that disk sync with stale preview values. The live-only
/// Cells / fingerprint are carried across by the shared helper.
pub(crate) fn settings_restoring_recent_search(snapshot: &Settings, live: &Settings) -> Settings {
    let mut restored = live.clone();
    restored.recent_searches = snapshot.recent_searches.clone();
    settings_with_live_save_error(restored, live)
}

/// R2/BK06: whether a refused-save re-read changed derived theme state that
/// `Explorer::save_settings` cannot re-apply itself (it has no GPUI
/// `Context`). A palette mismatch catches a resolved-mode change; the
/// `follow_system` comparison is also required because `Dark -> System` at the
/// same resolved mode leaves the palette unchanged while GPUI must switch from
/// a pinned `Theme::change` to `Theme::sync_system_appearance` (and vice versa).
pub(crate) fn settings_theme_resync_needed(
    live_palette: &AppPalette,
    live_choice: ThemeChoice,
    disk: &Settings,
) -> bool {
    live_palette != &AppPalette::for_mode(disk.theme)
        || (live_choice == ThemeChoice::System) != (disk.theme_choice == ThemeChoice::System)
}

/// BH13: restore the in-memory settings from the persisted file after a real
/// write refusal. `disk` is freshly read from the settings file (see
/// `Explorer::save_settings`); previewed fields such as bookmarks, saved
/// searches, `last_dir` / `recent_dirs` and tabs must come from it, otherwise
/// a ChangedOnDisk refusal leaves them in memory and a restart loses them.
/// Only the live-only state (failure Cells and the **pre-reload** fingerprint)
/// is carried over: the Cells keep the concrete reason in the status bar
/// (AW02 / R2-BG01) and the stale fingerprint keeps the lost-update guard
/// active until the view is restarted (R2/BJ06).
///
/// Pure over `Settings` values so a regression test can assert that the
/// previewed values actually return to the disk values without a GPUI context.
pub(crate) fn settings_reconciled_after_save(disk: Settings, live: &Settings) -> Settings {
    settings_with_live_save_error(disk, live)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::bookmark_ops::bookmark_label_set_rejection;
    use crate::keymap::upsert_keymap_override;
    use crate::model::{SavedSearch, SortKey};
    use crate::palette::{status_color, C_GREEN, C_RED, C_YELLOW};
    use crate::settings::{Settings, ThemeChoice, ViewLayout};
    use crate::status_format::join_status_notices;
    use crate::strings::*;
    use gpui_kit::component::ThemeMode;

    #[test]
    fn dialog_footer_hint_switches_on_read_only() {
        // AT01: 通常は共通フッター、読み取り専用は保存を含まない専用文言。
        assert_eq!(dialog_footer_hint_for_session(false), DIALOG_FOOTER_HINT);
        assert_eq!(
            dialog_footer_hint_for_session(true),
            DIALOG_FOOTER_HINT_READ_ONLY
        );
        assert!(!dialog_footer_hint_for_session(true).contains("Enter"));
    }

    #[test]
    fn dialog_footer_hint_covers_ephemeral_and_load_error_sessions() {
        // AW03: the dialogs use `ui_is_read_only()`, so an ephemeral session or
        // an unreadable config (read_only == false) also drops the "Enter で保存"
        // promise. Those writes never reach disk.
        let ephemeral = Settings {
            ephemeral: true,
            ..Settings::default()
        };
        let load_error = Settings {
            load_error: Some("設定ディレクトリを特定できません".to_string()),
            ..Settings::default()
        };
        let normal = Settings::default();
        for settings in [&ephemeral, &load_error] {
            assert!(settings.ui_is_read_only());
            assert!(!settings.read_only, "regression guard for the old check");
            assert_eq!(
                dialog_footer_hint_for_session(settings.ui_is_read_only()),
                DIALOG_FOOTER_HINT_READ_ONLY
            );
        }
        assert!(!normal.ui_is_read_only());
        assert_eq!(
            dialog_footer_hint_for_session(normal.ui_is_read_only()),
            DIALOG_FOOTER_HINT
        );
    }

    #[test]
    fn af01_joined_save_failure_and_read_only_notice_is_red() {
        // AF01: 起動時に保存失敗と読み取り専用通知が連結されたとき、
        // strings.rs STATUS_PRIORITY の「エラー > 操作通知」に従い赤が勝つ。
        let joined = join_status_notices(&[
            STATUS_SETTINGS_SAVE_FAILED.to_string(),
            STATUS_SETTINGS_READ_ONLY.to_string(),
        ]);
        assert!(joined.contains(STATUS_SETTINGS_SAVE_FAILED), "{joined}");
        assert!(joined.contains(STATUS_SETTINGS_READ_ONLY), "{joined}");
        assert_eq!(status_color(&joined), C_RED, "{joined}");

        // W08 の理由・回復導線が付いた実際の起動文でも同じ結果になること。
        let read_only = settings_read_only_status(&Settings {
            read_only: true,
            load_error: Some("設定ファイルが壊れています".to_string()),
            ..Settings::default()
        });
        let with_reason =
            join_status_notices(&[STATUS_SETTINGS_SAVE_FAILED.to_string(), read_only]);
        assert_eq!(status_color(&with_reason), C_RED, "{with_reason}");

        // 包含ルールの確認: 一部失敗のような短いエラー断片でも、警告通知に
        // 包含されなければ（＝より具体的な拒否通知ではないので）赤が勝つ。
        let partial_with_warning = join_status_notices(&[
            format!("3 件をコピー{STATUS_PARTIAL_FAILURE_SUFFIX}権限がありません）"),
            STATUS_SETTINGS_READ_ONLY.to_string(),
        ]);
        assert_eq!(
            status_color(&partial_with_warning),
            C_RED,
            "{partial_with_warning}"
        );

        // 回帰防止: エラー配列を単純に先に判定すると「できません」を含む
        // これらの具体的な拒否通知が赤に化ける。warning(amber) を維持する。
        for warning in [
            STATUS_TRASH_NO_COPY,
            STATUS_TRASH_NO_RENAME,
            STATUS_BOOKMARK_NOT_PERSISTABLE,
        ] {
            assert_eq!(status_color(warning), C_YELLOW, "{warning}");
        }
    }

    #[test]
    fn dynamic_refusal_statuses_are_not_green() {
        // M05: 「解除する設定はありません」は操作拒否なので warning(amber)。
        let noop = keymap_unbind_caption(false, "open_preview");
        assert!(noop.contains(STATUS_KEYMAP_NO_UNBIND_PREFIX), "{noop}");
        assert_eq!(status_color(&noop), C_YELLOW, "no-op unbind: {noop}");
        // 実際に解除できた場合の成功通知は従来どおり green。
        let removed = keymap_unbind_caption(true, "open_preview");
        assert_eq!(
            status_color(&removed),
            C_GREEN,
            "successful unbind: {removed}"
        );

        // M06: 動的な名前・件数を含む拒否も concrete failure として error(red)。
        let missing_search = format!("保存検索{STATUS_NOT_FOUND_SUFFIX}: ghost");
        assert_eq!(status_color(&missing_search), C_RED, "{missing_search}");
        let missing_count = format!("3{STATUS_MISSING_COUNT_SUFFIX}");
        assert_eq!(status_color(&missing_count), C_RED, "{missing_count}");

        // AS03: Undo の「既に存在します」側も動的なパスを連結する concrete
        // failure。接尾辞単体と undo が実際に組み立てる文言の両方で赤を固定し、
        // STATUS_UNDO_FAILED が外れても green に落ちないことを保証する。
        let exists = format!("{STATUS_UNDO_FAILED}: /tmp/target{STATUS_UNDO_EXISTS_SUFFIX}");
        // BP03: `contains` on a suffix used to compose `exists` was tautological.
        assert_eq!(exists, "元に戻せません: /tmp/target が既に存在します");
        assert_eq!(
            status_color(STATUS_UNDO_EXISTS_SUFFIX),
            C_RED,
            "suffix alone must be red"
        );
        assert_eq!(status_color(&exists), C_RED, "{exists}");

        // N08: 動的な上限値を含む「タブは最大 {n} 個までです」もwarning(amber)。
        let max_tabs = format!("{STATUS_MAX_TABS_PREFIX}8{STATUS_MAX_TABS_SUFFIX}");
        // BP03: pin the composed wording literally, not against its own prefix.
        assert_eq!(max_tabs, "タブは最大 8 個までです");
        assert_eq!(status_color(&max_tabs), C_YELLOW, "{max_tabs}");
    }

    #[test]
    fn settings_discard_status_only_reports_a_dirty_form() {
        // H03: Esc / backdrop dismissal is silent for a clean form, but must
        // name the loss when the edited form is thrown away. The footer Cancel
        // button keeps its own `保存せず閉じる` label and does not use this.
        assert_eq!(settings_discard_status(false), None);
        let discarded = settings_discard_status(true).expect("dirty form must report the discard");
        assert!(
            discarded.starts_with("未保存の変更を破棄しました"),
            "{discarded}"
        );
        // I06: the notice also tells the user how to reopen the settings, and
        // the status bar mirrors the canonical constant verbatim.
        assert!(
            discarded.contains("Ctrl+, で設定を開き直せます"),
            "{discarded}"
        );
        assert_eq!(discarded, STATUS_SETTINGS_DISCARDED);
        // X02: データ消失の通知を成功色で表示してはならない。
        assert_eq!(status_color(STATUS_SETTINGS_DISCARDED), C_YELLOW);
    }

    #[test]
    fn theme_labels_are_shared_by_status_and_settings_options() {
        // H08: both entry points must report the same localized name.
        assert_eq!(theme_choice_label(ThemeChoice::Dark), THEME_LABEL_DARK);
        assert_eq!(theme_choice_label(ThemeChoice::Light), THEME_LABEL_LIGHT);
        assert_eq!(theme_choice_label(ThemeChoice::System), THEME_LABEL_SYSTEM);
        assert_eq!(
            format!(
                "{STATUS_THEME_CHANGED_PREFIX}{}",
                theme_choice_label(ThemeChoice::Light)
            ),
            "テーマ: ライト"
        );
    }

    #[cfg(unix)]
    // U03: distinguish oversized serialization from lock contention instead
    // of showing a generic permissions/disk-space hint for every failure.
    #[test]
    fn save_failure_status_uses_the_recorded_reason() {
        assert_eq!(
            settings_save_error_status(Some(SettingsSaveError::TooLarge)),
            Some(STATUS_SETTINGS_SAVE_TOO_LARGE.to_string())
        );
        assert_eq!(
            settings_save_error_status(Some(SettingsSaveError::Locked)),
            Some(STATUS_SETTINGS_SAVE_LOCKED.to_string())
        );
        assert_eq!(
            settings_save_error_status(Some(SettingsSaveError::Io)),
            None
        );
        assert_eq!(settings_save_error_status(None), None);
        // Reason-specific notices must be classified as errors in the bar.
        for reason in [SettingsSaveError::TooLarge, SettingsSaveError::Locked] {
            let status = settings_save_error_status(Some(reason)).expect("reason notice");
            assert_eq!(status_color(&status), C_RED);
        }
    }

    #[test]
    fn startup_save_failure_status_uses_the_recorded_reason() {
        let too_large = Settings {
            last_save_error: std::cell::Cell::new(Some(SettingsSaveError::TooLarge)),
            ..Settings::default()
        };
        assert_eq!(
            startup_save_failure_status(&too_large),
            STATUS_SETTINGS_SAVE_TOO_LARGE
        );
        let locked = Settings {
            last_save_error: std::cell::Cell::new(Some(SettingsSaveError::Locked)),
            ..Settings::default()
        };
        assert_eq!(
            startup_save_failure_status(&locked),
            STATUS_SETTINGS_SAVE_LOCKED
        );
        // Unknown / plain I/O failures keep the previous generic wording.
        let io = Settings {
            last_save_error: std::cell::Cell::new(Some(SettingsSaveError::Io)),
            ..Settings::default()
        };
        assert_eq!(
            startup_save_failure_status(&io),
            STATUS_SETTINGS_SAVE_FAILED
        );
        assert_eq!(
            startup_save_failure_status(&Settings::default()),
            STATUS_SETTINGS_SAVE_FAILED
        );
    }

    #[test]
    fn changed_on_disk_reason_reaches_the_user() {
        // BF04: a stale snapshot must not be silently rejected as a generic
        // I/O failure; the notice must explain the restart recovery path
        // (BH05: F5 reloads the listing, not the settings file).
        let settings = Settings::default();
        assert_eq!(settings_changed_on_disk_status(&settings), None);
        settings.changed_on_disk.set(true);
        assert_eq!(
            settings_changed_on_disk_status(&settings).as_deref(),
            Some(STATUS_SETTINGS_SAVE_CHANGED_ON_DISK)
        );
        assert_eq!(
            startup_save_failure_status(&settings),
            STATUS_SETTINGS_SAVE_CHANGED_ON_DISK
        );
    }

    #[test]
    fn settings_save_status_replaces_success_on_failed_write() {
        let success = "ブックマークに追加しました".to_string();
        assert_eq!(settings_save_status(true, success.clone()), success);
        assert_eq!(
            settings_save_status(false, success.clone()),
            STATUS_SETTINGS_SAVE_FAILED
        );
        // The failure sentinel must actually look like an error in the bar.
        assert_eq!(status_color(&settings_save_status(false, success)), C_RED);
    }

    #[test]
    fn settings_change_affects_list_only_for_list_fields() {
        let before = Settings::default();
        let mut after = before.clone();
        after.theme_choice = ThemeChoice::Light;
        after
            .keymap
            .push(("open".to_string(), "ctrl+o".to_string()));
        after.terminal_command = "konsole".to_string();
        assert!(!settings_change_affects_list(&before, &after));

        let mut sort = before.clone();
        sort.sort.key = SortKey::Modified;
        assert!(settings_change_affects_list(&before, &sort));

        let mut hidden = before.clone();
        hidden.show_hidden = true;
        assert!(settings_change_affects_list(&before, &hidden));

        let mut thumbnails = before.clone();
        thumbnails.show_thumbnails = !thumbnails.show_thumbnails;
        assert!(settings_change_affects_list(&before, &thumbnails));

        let mut view = before.clone();
        view.view = ViewLayout::Icons;
        assert!(settings_change_affects_list(&before, &view));

        let mut columns = before.clone();
        columns.column_prefs.visible.pop();
        assert!(settings_change_affects_list(&before, &columns));
    }

    #[test]
    fn settings_editor_write_failure_reason_prefers_recorded_cause() {
        let locked = Settings {
            last_save_error: std::cell::Cell::new(Some(SettingsSaveError::Locked)),
            ..Settings::default()
        };
        let reason = settings_editor_write_failure_reason(&locked, false);
        assert_eq!(reason, STATUS_SETTINGS_SAVE_LOCKED);
        assert_eq!(status_color(&reason), C_RED);

        let plain = Settings::default();
        assert_eq!(
            settings_editor_write_failure_reason(&plain, false),
            STATUS_SETTINGS_SAVE_FAILED
        );
    }

    #[test]
    fn settings_write_status_prefers_the_recorded_failure_reason() {
        let success = "ブックマークに追加しました".to_string();
        let settings = Settings::default();
        for (reason, expected) in [
            (
                crate::settings::SettingsSaveError::TooLarge,
                STATUS_SETTINGS_SAVE_TOO_LARGE,
            ),
            (
                crate::settings::SettingsSaveError::Locked,
                STATUS_SETTINGS_SAVE_LOCKED,
            ),
        ] {
            settings.last_save_error.set(Some(reason));
            let status = settings_write_status(&settings, false, true, success.clone());
            assert_eq!(status, expected, "reason must beat the success caption");
            assert_ne!(status, STATUS_SETTINGS_SAVE_FAILED);
        }
        // No recorded reason falls back to the generic failure notice.
        settings.last_save_error.set(None);
        assert_eq!(
            settings_write_status(&settings, false, true, success.clone()),
            STATUS_SETTINGS_SAVE_FAILED
        );
        // BG05: `ChangedOnDisk` は Io ペイロード詳細として伝わるため
        // `last_save_error` には残らない。changed_on_disk 単独でも成功文言より
        // 具体的な理由を優先しなければならない（ChangedOnDisk 経路の回帰固定）。
        settings.changed_on_disk.set(true);
        assert_eq!(
            settings_write_status(&settings, false, true, success.clone()),
            STATUS_SETTINGS_SAVE_CHANGED_ON_DISK
        );
        assert_ne!(
            settings_write_status(&settings, false, true, success.clone()),
            success
        );
    }

    #[test]
    fn settings_write_status_reports_skipped_writes() {
        let success = "ブックマークに追加しました".to_string();
        let writable = Settings::default();
        assert!(!writable.write_was_skipped());
        assert_eq!(
            settings_write_status(&writable, true, true, success.clone()),
            success
        );
        assert_eq!(
            settings_write_status(&writable, false, true, success.clone()),
            STATUS_SETTINGS_SAVE_FAILED
        );

        for skipped in [
            Settings {
                read_only: true,
                ..Settings::default()
            },
            Settings {
                ephemeral: true,
                ..Settings::default()
            },
            Settings {
                read_only: true,
                ephemeral: true,
                ..Settings::default()
            },
        ] {
            assert!(skipped.write_was_skipped());
            assert_eq!(
                settings_write_status(&skipped, true, true, success.clone()),
                STATUS_SETTINGS_READ_ONLY
            );
            // A skipped write must win over a failed one: reporting
            // `STATUS_SETTINGS_SAVE_FAILED` here would wrongly tell a read-only
            // user a file write was attempted and failed (G12).
            assert_eq!(
                settings_write_status(&skipped, false, true, success.clone()),
                STATUS_SETTINGS_READ_ONLY,
                "skipped writes take precedence over saved=false"
            );
        }
    }

    #[test]
    fn settings_write_status_reports_read_only_reason_and_recovery_hint() {
        let reason = "設定ファイルが壊れています";
        let settings = Settings {
            read_only: true,
            load_error: Some(reason.to_string()),
            ..Settings::default()
        };
        assert!(settings.write_was_skipped());
        let status = settings_write_status(
            &settings,
            true,
            true,
            "ブックマークに追加しました".to_string(),
        );
        assert_eq!(
            status,
            format!("{STATUS_SETTINGS_READ_ONLY}: {reason}{STATUS_SETTINGS_READ_ONLY_HINT}")
        );
        assert!(status.contains(reason), "{status}");
        assert!(status.contains(STATUS_SETTINGS_READ_ONLY_HINT), "{status}");
        assert!(!status.contains("ブックマークに追加しました"), "{status}");
        assert_eq!(status_color(&status), C_YELLOW, "{status}");
        // 起動時の通知と書き込み時の通知は同じヘルパーから組み立てる。
        assert_eq!(settings_read_only_status(&settings), status);

        // 理由が空／未設定なら汎用通知に戻し、空の ": " を出さない。
        for load_error in [Some(String::new()), None] {
            let plain = Settings {
                load_error,
                ..settings.clone()
            };
            assert_eq!(settings_read_only_status(&plain), STATUS_SETTINGS_READ_ONLY);
        }
    }

    #[test]
    fn settings_write_status_noop_keeps_caller_rejection_message() {
        let rejection = bookmark_label_set_rejection(std::path::Path::new("/tmp/target"), None);
        let skipped = Settings {
            read_only: true,
            ..Settings::default()
        };
        let ephemeral = Settings {
            ephemeral: true,
            ..Settings::default()
        };
        for settings in [Settings::default(), skipped, ephemeral] {
            // `saved` is `true` on the no-op branches, and `attempted` is false.
            assert_eq!(
                settings_write_status(&settings, true, false, rejection.clone()),
                rejection,
                "a no-op must report its own rejection verbatim"
            );
            // The generic read-only notice must not leak into the no-op path.
            assert_ne!(
                settings_write_status(&settings, true, false, rejection.clone()),
                STATUS_SETTINGS_READ_ONLY
            );
            // The same caption is still masked when a write really was skipped.
            if settings.write_was_skipped() {
                assert_eq!(
                    settings_write_status(&settings, true, true, rejection.clone()),
                    STATUS_SETTINGS_READ_ONLY
                );
            }
        }

        // The concrete saved-search rejection reason must also survive a no-op.
        let cap_reason = saved_search_save_status("仕事", false);
        assert!(
            cap_reason.contains("上限に達したか") && cap_reason.contains("無効"),
            "{cap_reason}"
        );
        assert_eq!(
            settings_write_status(
                &Settings {
                    read_only: true,
                    ..Settings::default()
                },
                true,
                false,
                cap_reason.clone()
            ),
            cap_reason
        );
    }

    #[test]
    fn keymap_unbind_noop_keeps_rejection_caption_in_read_only_session() {
        let noop = keymap_unbind_caption(false, "open_preview");
        // AI08: no-op 通知は接頭辞 + 動的な操作名 + 正規の復帰導線で組み立てる。
        // inline リテラルを再導入せず、定数の連結であることを検証する。
        assert_eq!(
            noop,
            format!("{STATUS_KEYMAP_NO_UNBIND_PREFIX}open_preview{STATUS_KEYMAP_NO_UNBIND_HINT}")
        );
        let removed = keymap_unbind_caption(true, "open_preview");
        assert_eq!(removed, "キーマップを解除しました: open_preview");
        assert_ne!(noop, removed);

        for settings in [
            Settings::default(),
            Settings {
                read_only: true,
                ..Settings::default()
            },
            Settings {
                ephemeral: true,
                ..Settings::default()
            },
        ] {
            // No-op path in `confirm_keymap`: `attempted = false`, `saved = true`.
            assert_eq!(
                settings_write_status(&settings, true, false, noop.clone()),
                noop,
                "no-op unbind must report its own rejection verbatim"
            );
            assert_ne!(
                settings_write_status(&settings, true, false, noop.clone()),
                STATUS_SETTINGS_READ_ONLY
            );
        }

        // The masked behaviour this fixes: an actually attempted unbind in a
        // read-only session *does* show the generic notice, which is why the
        // no-op must skip `save()` entirely.
        let read_only = Settings {
            read_only: true,
            ..Settings::default()
        };
        assert_eq!(
            settings_write_status(
                &read_only,
                true,
                true,
                keymap_unbind_caption(true, "open_preview")
            ),
            STATUS_SETTINGS_READ_ONLY
        );
    }

    #[test]
    fn failed_settings_write_triggers_rollback() {
        assert!(settings_write_needs_rollback(false));
        assert!(!settings_write_needs_rollback(true));
    }

    #[test]
    fn rollback_preserves_recorded_save_failure_reason() {
        for reason in [SettingsSaveError::TooLarge, SettingsSaveError::Locked] {
            let snapshot = Settings::default();
            let live = Settings {
                view: ViewLayout::Icons,
                ..Settings::default()
            };
            live.last_save_error.set(Some(reason));
            let restored = settings_with_live_save_error(snapshot, &live);
            assert_eq!(restored.last_save_error.get(), Some(reason));
            assert_eq!(
                restored.view,
                ViewLayout::Details,
                "snapshot fields must win"
            );
            let status = settings_write_status(&restored, false, true, "成功".to_string());
            let expected = settings_save_error_status(Some(reason)).expect("reason has a notice");
            assert_eq!(
                status, expected,
                "reason must reach the status bar: {status}"
            );
        }
    }

    #[test]
    fn theme_resync_detects_choice_flip_at_the_same_resolved_mode() {
        let dark_palette = AppPalette::dark();
        let light_palette = AppPalette::light();

        // Disk holds System with the mode resolved to Dark.
        let system_disk = Settings {
            theme_choice: ThemeChoice::System,
            ..Settings::default()
        };
        assert_eq!(AppPalette::for_mode(system_disk.theme), dark_palette);
        assert!(settings_theme_resync_needed(
            &dark_palette,
            ThemeChoice::Dark,
            &system_disk
        ));
        assert!(settings_theme_resync_needed(
            &dark_palette,
            ThemeChoice::Light,
            &system_disk
        ));
        assert!(!settings_theme_resync_needed(
            &dark_palette,
            ThemeChoice::System,
            &system_disk
        ));

        // Disk holds an explicit Dark choice; live switched to System.
        let dark_disk = Settings::default();
        assert_eq!(dark_disk.theme_choice, ThemeChoice::Dark);
        assert!(settings_theme_resync_needed(
            &dark_palette,
            ThemeChoice::System,
            &dark_disk
        ));
        assert!(!settings_theme_resync_needed(
            &dark_palette,
            ThemeChoice::Dark,
            &dark_disk
        ));

        // BL14: mirror image on the Light side — disk System resolved to Light
        // and an explicit Light disk with a live System preference.
        let system_disk_light = Settings {
            theme: ThemeMode::Light,
            theme_choice: ThemeChoice::System,
            ..Settings::default()
        };
        assert_eq!(AppPalette::for_mode(system_disk_light.theme), light_palette);
        assert!(settings_theme_resync_needed(
            &light_palette,
            ThemeChoice::Light,
            &system_disk_light
        ));
        assert!(settings_theme_resync_needed(
            &light_palette,
            ThemeChoice::Dark,
            &system_disk_light
        ));
        assert!(!settings_theme_resync_needed(
            &light_palette,
            ThemeChoice::System,
            &system_disk_light
        ));

        let light_disk = Settings {
            theme: ThemeMode::Light,
            theme_choice: ThemeChoice::Light,
            ..Settings::default()
        };
        assert!(settings_theme_resync_needed(
            &light_palette,
            ThemeChoice::System,
            &light_disk
        ));
        assert!(!settings_theme_resync_needed(
            &light_palette,
            ThemeChoice::Light,
            &light_disk
        ));
        // The comparison target is System only: Light -> Dark at the same
        // resolved mode is not a derived-state resync.
        assert!(!settings_theme_resync_needed(
            &light_palette,
            ThemeChoice::Dark,
            &light_disk
        ));

        // A genuine resolved-mode change is still caught by the palette half.
        assert!(settings_theme_resync_needed(
            &light_palette,
            ThemeChoice::Light,
            &dark_disk
        ));
    }

    #[test]
    fn refused_save_restores_previewed_fields_from_disk() {
        let search = |name: &str| SavedSearch::new(name, "name:rs").expect("valid saved search");
        let disk = Settings {
            last_dir: Some(PathBuf::from("/disk/last")),
            recent_dirs: vec![PathBuf::from("/disk/recent")],
            bookmarks: vec![PathBuf::from("/disk/bookmark")],
            saved_searches: vec![search("disk-search")],
            tabs: vec![PathBuf::from("/disk/tab")],
            ..Settings::default()
        };
        let live = Settings {
            last_dir: Some(PathBuf::from("/preview/last")),
            recent_dirs: vec![PathBuf::from("/preview/recent")],
            bookmarks: vec![PathBuf::from("/preview/bookmark")],
            saved_searches: vec![search("preview-search")],
            tabs: vec![PathBuf::from("/preview/tab")],
            ..disk.clone()
        };
        live.changed_on_disk.set(true);
        live.last_save_error.set(Some(SettingsSaveError::Io));

        let restored = settings_reconciled_after_save(disk.clone(), &live);
        assert_eq!(
            restored.last_dir, disk.last_dir,
            "last_dir preview must revert to the disk value"
        );
        assert_eq!(
            restored.recent_dirs, disk.recent_dirs,
            "recent_dirs preview must revert to the disk value"
        );
        assert_eq!(
            restored.bookmarks, disk.bookmarks,
            "bookmarks preview must revert to the disk value"
        );
        assert_eq!(
            restored.saved_searches, disk.saved_searches,
            "saved-search preview must revert to the disk value"
        );
        assert_eq!(
            restored.tabs, disk.tabs,
            "tabs preview must revert to the disk value"
        );
        assert!(
            restored.changed_on_disk.get(),
            "the ChangedOnDisk reason must survive the restore"
        );
        assert_eq!(restored.last_save_error.get(), Some(SettingsSaveError::Io));
    }

    #[test]
    fn set_view_status_reports_skipped_and_failed_writes() {
        let success = set_view_status(&Settings::default(), true, ViewLayout::Details);
        assert!(success.contains("詳細リスト"), "{success}");
        assert_eq!(status_color(&success), C_GREEN);
        assert!(
            set_view_status(&Settings::default(), true, ViewLayout::Icons)
                .contains("アイコングリッド")
        );

        for settings in [
            Settings {
                read_only: true,
                ..Settings::default()
            },
            Settings {
                ephemeral: true,
                ..Settings::default()
            },
        ] {
            assert!(settings.write_was_skipped());
            for mode in [ViewLayout::Details, ViewLayout::Icons] {
                assert_eq!(
                    set_view_status(&settings, true, mode),
                    STATUS_SETTINGS_READ_ONLY,
                    "a skipped view write must show the read-only notice"
                );
            }
        }

        let failed = set_view_status(&Settings::default(), false, ViewLayout::Icons);
        assert_eq!(failed, STATUS_SETTINGS_SAVE_FAILED);
        assert_eq!(status_color(&failed), C_RED);
    }

    #[test]
    fn saved_search_ui_caption_and_status_are_explicit() {
        assert_eq!(
            saved_search_caption("Todos", "TODO name:rs"),
            "Todos: TODO name:rs"
        );
        let ok = saved_search_save_status("Todos", true);
        let rejected = saved_search_save_status("Todos", false);
        assert!(ok.contains("Todos") && ok.contains("保存しました"), "{ok}");
        // 失敗時は上限到達か入力無効の両方があり得ることを正直に案内する（U02）。
        assert!(
            rejected.contains("Todos")
                && rejected.contains("できませんでした")
                && rejected.contains("上限に達したか")
                && rejected.contains("無効です")
                && rejected.contains("削除"),
            "{rejected}"
        );
        assert!(
            !rejected.contains("上限に達しました。"),
            "上限だけを断言してはならない: {rejected}"
        );
    }

    #[test]
    fn saved_search_wiring_roundtrips_through_settings() {
        use crate::settings::Settings;

        let mut settings = Settings::default();
        assert!(settings.save_search("Todos", "TODO"));
        let found = settings
            .saved_search("todos")
            .expect("lookup is case-insensitive");
        assert_eq!(found.query, "TODO");
        assert_eq!(
            saved_search_caption(&found.name, &found.query),
            "Todos: TODO"
        );
        // Saving the same name again updates the entry instead of duplicating it.
        assert!(settings.save_search("TODOS", "name:rs"));
        assert_eq!(settings.saved_searches.len(), 1);
        assert_eq!(settings.saved_search("todos").unwrap().query, "name:rs");
        assert!(settings.remove_search("todos"));
        assert!(settings.saved_search("Todos").is_none());
        assert!(!settings.remove_search("Todos"));
    }

    #[test]
    fn saved_search_cap_rejection_keeps_wording_and_is_red() {
        // R04: 上限拒否は strings.rs の接頭辞 + 理由から組み立てられ、赤に分類される。
        let rejected = saved_search_save_status("仕事", false);
        assert_eq!(
            rejected,
            "検索を保存できませんでした: 仕事（保存できる検索の上限に達したか、名前または検索語が無効です。既存の保存検索を削除するか、入力を見直してください）",
            "{rejected}"
        );
        assert_eq!(status_color(&rejected), C_RED, "{rejected}");
    }

    #[test]
    fn keymap_bind_caption_uses_the_canonical_chord() {
        let notice = keymap_bind_caption("open_preview", "shift+ctrl+p");
        assert_eq!(
            notice,
            "キーマップを設定しました: open_preview → ctrl+shift+p"
        );

        let mut overrides = Vec::new();
        assert!(upsert_keymap_override(
            &mut overrides,
            "open_preview",
            "shift+ctrl+p"
        ));
        assert_eq!(overrides[0].1, "ctrl+shift+p");
        assert!(
            notice.ends_with(overrides[0].1.as_str()),
            "notice must match the stored chord: {notice}"
        );

        // Already-canonical and bare chords are unchanged.
        assert_eq!(
            keymap_bind_caption("open_preview", "ctrl+shift+p"),
            "キーマップを設定しました: open_preview → ctrl+shift+p"
        );
        assert_eq!(
            keymap_bind_caption("reload", "f5"),
            "キーマップを設定しました: reload → f5"
        );
    }
}
