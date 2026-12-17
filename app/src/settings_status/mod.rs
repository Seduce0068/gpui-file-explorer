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
    THEME_LABEL_DARK, THEME_LABEL_HIGH_CONTRAST_DARK, THEME_LABEL_HIGH_CONTRAST_LIGHT,
    THEME_LABEL_LIGHT, THEME_LABEL_NORD, THEME_LABEL_SYSTEM, THEME_LABEL_WARM_LIGHT,
};

/// Short status label for a theme preference. Both theme entry points (the
/// Alt+Shift+T toggle and the settings overlay Save) use it so a switch is
/// reported identically (G07).
pub(crate) fn theme_choice_label(choice: ThemeChoice) -> &'static str {
    match choice {
        ThemeChoice::Light => THEME_LABEL_LIGHT,
        ThemeChoice::Dark => THEME_LABEL_DARK,
        ThemeChoice::WarmLight => THEME_LABEL_WARM_LIGHT,
        ThemeChoice::Nord => THEME_LABEL_NORD,
        ThemeChoice::HighContrastLight => THEME_LABEL_HIGH_CONTRAST_LIGHT,
        ThemeChoice::HighContrastDark => THEME_LABEL_HIGH_CONTRAST_DARK,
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
    restored.use_default_app_icons = snapshot.use_default_app_icons;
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
    live_palette != &AppPalette::for_choice(disk.theme_choice, disk.theme)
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
mod tests;
