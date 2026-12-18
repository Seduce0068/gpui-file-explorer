// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{
    braced_block_end, guard_region, production_text, source_region, unique_source_marker,
    without_comments,
};
use crate::model::SavedSearch;
use crate::settings::{Settings, SettingsSaveError};
use crate::settings_status::settings_reset_status;
use crate::strings::{
    STATUS_KEYMAP_FORMAT_INVALID, STATUS_RENAME_EXISTS_PREFIX, STATUS_RENAME_NO_PARENT,
    STATUS_SETTINGS_RESET_PREFIX,
};
// Explicit imports only: the crate-root `use gpui_kit::*` would shadow the
// built-in `#[test]` attribute if pulled in via `use crate::*`.
use crate::{
    keymap_limit_status, settings_restoring_preview_fields, settings_restoring_recent_search,
    settings_sort_next, settings_validation_status, settings_with_live_save_error,
    settings_write_status, status_color, ViewLayout, C_RED, KEYMAP_FORMAT_HINT,
    STATUS_ERROR_PREFIX, STATUS_KEYMAP_INVALID_PREFIX, STATUS_TERMINAL_COMMAND_INVALID,
};
use std::path::PathBuf;

#[test]
fn settings_validation_error_status_is_red() {
    // The settings Save path mirrors validation errors from the card footer
    // into `self.status`. AP01: those messages are now registered in
    // STATUS_ERROR_MARKERS, so they classify as concrete errors(red) even
    // without the prefix. Keep pinning the handler's prefix composition so
    // a future refactor cannot silently drop the explicit error signal.
    // Use the same helper the Save handler calls.
    // AC08: the settings-card invalid-keymap error must carry the same
    // canonical format hint as the Alt+K dialog. The Save handler needs a
    // live GPUI context, so pin its wiring in source and check that the
    // composed message still classifies as red when mirrored.
    let source = include_str!("../settings_controller.rs");
    let handler = source_region(
        source,
        "    fn on_settings_action(",
        "
}
",
    );
    assert!(handler.contains("STATUS_KEYMAP_INVALID_PREFIX"));
    assert!(
        handler.contains("KEYMAP_FORMAT_HINT"),
        "settings-card invalid-keymap error must include the shared format hint"
    );
    let invalid_keymap = format!("{STATUS_KEYMAP_INVALID_PREFIX}ctrl+x（{KEYMAP_FORMAT_HINT}）");
    // BP03: the old `contains(KEYMAP_FORMAT_HINT)` just echoed the constant
    // used to build the string. Pin the entire composed message instead.
    assert_eq!(
        invalid_keymap,
        "無効なキーマップ指定: ctrl+x（形式: アクション名 コード または unbind アクション名（例: open_preview ctrl+shift+p）。設定カードでは 操作=キー も可（例: open_preview=ctrl+shift+p））"
    );

    let messages = [
        invalid_keymap,
        keymap_limit_status(),
        STATUS_TERMINAL_COMMAND_INVALID.to_string(),
    ];
    for message in messages {
        // AP01: 赤が STATUS_ERROR_PREFIX だけに依存しないことを固定する。
        assert_eq!(status_color(&message), C_RED, "unprefixed: {message}");
        let mirrored = settings_validation_status(&message);
        assert!(
            mirrored.starts_with(STATUS_ERROR_PREFIX),
            "handler composition lost the prefix: {mirrored}"
        );
        assert_eq!(mirrored, format!("{STATUS_ERROR_PREFIX}{message}"));
        assert_eq!(status_color(&mirrored), C_RED, "mirrored: {mirrored}");
    }
}

#[test]
fn dialog_validation_errors_are_mirrored_to_a_red_status() {
    // AJ03 / AM01: Alt+K / Alt+T と F2 のダイアログ内エラーも設定カードと
    // 同じく `settings_validation_status` を通してステータスバーへミラーする。
    // ヘルパーは GPUI Context を要するため、ここではソース配線を固定し、
    // 実際のミラー文言が赤に分類されることを確認する。
    let source = include_str!("../dialog_controllers.rs");
    for (helper, param) in [
        ("fn set_keymap_error(", "error"),
        ("fn set_terminal_command_error(", "error"),
        ("fn set_rename_error(", "message"),
    ] {
        let body = source_region(source, helper, "\n    }\n");
        let mirror = format!("settings_validation_status({param})");
        assert!(
            body.contains(&mirror),
            "{helper} must mirror the dialog error into self.status"
        );
        let assignment = format!("self.status = {mirror}");
        assert!(
            body.contains(&assignment),
            "{helper} must assign the mirrored status"
        );
    }
    for message in [
        STATUS_KEYMAP_FORMAT_INVALID,
        STATUS_TERMINAL_COMMAND_INVALID,
        STATUS_RENAME_NO_PARENT,
        STATUS_RENAME_EXISTS_PREFIX,
    ] {
        let mirrored = settings_validation_status(message);
        assert_eq!(status_color(&mirrored), C_RED, "dialog error: {mirrored}");
    }
    // 動的な上限通知も同じ経路で赤になること。
    let limit = keymap_limit_status();
    assert_eq!(status_color(&settings_validation_status(&limit)), C_RED);
}

#[test]
fn all_theme_choices_share_one_application_path() {
    // AX08: Dark / Light / System の別ルートを無くし、3 選択子すべてが
    // settings.theme / palette / icon resolver / GPUI Theme を同じ順で更新する。
    let settings_source = include_str!("../settings_controller.rs");
    let actions_source = include_str!("../actions_controller.rs");
    let apply = source_region(
        actions_source,
        "    pub(super) fn apply_theme_mode(",
        "    /// Undo an in-memory settings preview",
    );
    for step in [
        "self.settings.theme = mode;",
        "self.palette = AppPalette::for_choice(self.settings.theme_choice, mode);",
        "self.system_icon_resolver.set_prefer_dark(mode.is_dark());",
        "Theme::sync_system_appearance(None, cx);",
        "Theme::change(mode, None, cx);",
    ] {
        assert!(apply.contains(step), "apply_theme_mode lost {step:?}");
    }

    let choice = source_region(
        actions_source,
        "    pub(super) fn apply_theme_choice(",
        "    /// Undo an in-memory settings preview",
    );
    assert!(
        choice.contains("resolve_theme(choice, system)"),
        "the choice must be resolved against the observed appearance"
    );
    assert!(
        choice.contains("choice == ThemeChoice::System"),
        "only the System choice selects the sync path"
    );

    for (src, start, end, call) in [
        (
            actions_source,
            "    pub(super) fn toggle_theme(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn set_sort(",
            "self.apply_theme_choice(choice, cx);",
        ),
        (
            settings_source,
            "    fn on_settings_action(",
            "
}
",
            "self.apply_theme_choice(theme, cx);",
        ),
    ] {
        let body = source_region(src, start, end);
        assert!(body.contains(call), "{start} must use {call}");
        for duplicated in [
            "Theme::sync_system_appearance",
            "self.palette =",
            "set_prefer_dark",
        ] {
            assert!(
                !body.contains(duplicated),
                "{start} still duplicates {duplicated}"
            );
        }
    }
}

// AX09 + AX19: the failed-write branch keeps the form open and returns;
// `settings_ui = None` only runs on the successful path, where Search is
// re-run only if the list-affecting settings actually changed.
#[test]
fn settings_save_failure_keeps_the_form_open() {
    let source = include_str!("../settings_controller.rs");
    let save = source_region(
        source,
        "            SettingsUiAction::Save => {",
        "
}
",
    );
    let failure = save
        .find("if settings_write_needs_rollback(saved) {")
        .expect("rollback guard missing");
    let open = failure
        + save[failure..]
            .find('{')
            .expect("rollback guard body missing");
    let body_end = braced_block_end(save, open);
    let failed_body = &save[open..body_end];
    assert!(
        failed_body.contains("state.error = Some(reason.clone());"),
        "the dialog must show the write-failure reason"
    );
    assert!(
        failed_body.contains("return;"),
        "a failed Save must not close"
    );
    assert!(
        !failed_body.contains("self.close_modal_if(ModalKind::SettingsUi, cx)"),
        "a failed Save must leave the form open for a retry"
    );

    let success_tail = &save[body_end..];
    assert!(success_tail.contains("self.close_modal_if(ModalKind::SettingsUi, cx);"));
    assert!(
        success_tail.contains("settings_change_affects_list(&snapshot, &self.settings)"),
        "Search must only re-run when the list can actually change"
    );
    assert!(success_tail.contains("self.run_search(cx);"));
}

// AZ04: the dialog failure reason is pure, so the concrete save cause wins
// over the generic notice without needing a GPUI context.
// AZ04: a pure helper cannot prove that the two editor dialogs actually use
// it. Guard the close/keep decision in the source so a failed write can no
// longer silently discard the typed command or keymap entry.
#[test]
fn settings_editor_dialogs_keep_open_on_write_failure() {
    let source = include_str!("../dialog_controllers.rs");
    for (start, end, set_error, close) in [
        (
            "    pub(super) fn confirm_terminal_command(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn set_terminal_command_error(",
            "self.set_terminal_command_error(&reason, cx);",
            "self.close_modal_if(ModalKind::TerminalCommandEditor, cx);",
        ),
        (
            "    pub(super) fn confirm_keymap(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn set_keymap_error(",
            "self.set_keymap_error(&reason, cx);",
            "self.close_modal_if(ModalKind::KeymapEditor, cx);",
        ),
    ] {
        let body = source_region(source, start, end);
        let guard = "if settings_write_needs_rollback(saved) {";
        let at = body
            .find(guard)
            .unwrap_or_else(|| panic!("missing write guard in {start}"));
        let open = at + guard.len() - 1;
        let block_end = braced_block_end(body, open);
        let failure = &body[open..block_end];
        assert!(
            failure.contains(concat!("self", ".rollback_settings(snapshot, cx);")),
            "{start}: the failed preview must still roll back"
        );
        assert!(
            failure.contains(set_error),
            "{start}: the failure reason must reach the dialog"
        );
        assert!(
            failure.contains("return;"),
            "{start}: a failed write must keep the dialog open"
        );
        let after = &body[block_end..];
        assert!(
            after.contains(close),
            "{start}: a successful write must close the dialog"
        );
        assert!(
            !failure.contains(close),
            "{start}: a failed write must not close the dialog"
        );
    }
}

// F04: `save()` reports success without writing for read-only / ephemeral
// sessions. Every write path must then show the read-only notice instead of
// its success caption, just as the settings overlay already did.
// V06: when a real write failed, `settings_write_status` must prefer the
// concrete reason recorded by `save_with_reason` over the caller's success
// caption and over the generic failure notice.
// W08: 読み取り専用の理由が settings.load_error に残っているのに表示が
// 「設定を読み取り専用で開きました」だけだと、なぜ書けないのか分からない。
// 起動時（V01）と同じ書式で理由と回復導線を併記する。
// I02: callers that never invoked `save()` have nothing to skip. Their own
// rejection caption must survive even in a read-only / ephemeral session,
// otherwise the concrete reason ("ラベルは設定されていません", the max-search
// cap, …) is lost behind the generic read-only notice.
// K02: an unbind that removes no override changes nothing, so it must not
// reach `save()`. Its own "nothing to unbind" caption has to survive even
// in a read-only session instead of becoming STATUS_SETTINGS_READ_ONLY.
// AX10: the pure `next_*` helpers and `next_theme_choice` must all follow
// the value lists actually rendered by the settings card. The source guard
// fails if the UI arrays are reordered without updating the helpers.
#[test]
fn settings_next_helpers_match_the_rendered_option_order() {
    let source = include_str!("../dialogs.rs");
    let card = source_region(
        source,
        "        let theme_options = [",
        "        let content = render_settings_content::<Explorer>(",
    );

    let theme = [
        "dark",
        "light",
        "warm_light",
        "nord",
        "high_contrast_light",
        "high_contrast_dark",
        "system",
    ];
    let view = ["details", "icons"];
    let sort = ["name", "kind", "size", "modified"];
    for options in [theme.as_slice(), view.as_slice(), sort.as_slice()] {
        let mut previous = None;
        for value in options {
            let at = card
                .find(&format!("\"{value}\""))
                .unwrap_or_else(|| panic!("rendered options lost {value:?}"));
            assert!(
                previous.is_none_or(|before| at > before),
                "option {value:?} is out of order"
            );
            previous = Some(at);
        }
    }

    for (index, value) in theme.iter().enumerate() {
        assert_eq!(
            crate::settings_ui::settings_theme_next(value),
            theme[(index + 1) % theme.len()]
        );
    }
    for (index, value) in view.iter().enumerate() {
        assert_eq!(
            crate::settings_ui::settings_view_next(value),
            view[(index + 1) % view.len()]
        );
    }
    for (index, value) in sort.iter().enumerate() {
        assert_eq!(settings_sort_next(value), sort[(index + 1) % sort.len()]);
    }
    // The enum helper and the UI string helper must agree on the same step.
    for choice in [
        crate::settings::ThemeChoice::Dark,
        crate::settings::ThemeChoice::Light,
        crate::settings::ThemeChoice::WarmLight,
        crate::settings::ThemeChoice::Nord,
        crate::settings::ThemeChoice::HighContrastLight,
        crate::settings::ThemeChoice::HighContrastDark,
        crate::settings::ThemeChoice::System,
    ] {
        let serialized = serde_json::to_string(&choice).unwrap();
        let current = serialized.trim_matches('"');
        let next = serde_json::to_string(&crate::settings::next_theme_choice(choice)).unwrap();
        assert_eq!(
            crate::settings_ui::settings_theme_next(current),
            next.trim_matches('"')
        );
    }
}

// D13: every preview-then-write path must discard its in-memory changes
// exactly when the disk write fails; a successful (or skipped) write keeps
// the preview for the current session.
// AW11: the backup notice must remain inspectable after the startup status
// line has been replaced by a later user action.
#[test]
fn settings_reset_notice_is_exposed_to_the_settings_dialog() {
    assert_eq!(settings_reset_status(&Settings::default()), None);
    let empty = Settings {
        settings_reset_notice: Some(String::new()),
        ..Settings::default()
    };
    assert_eq!(settings_reset_status(&empty), None);
    let notice = format!("{STATUS_SETTINGS_RESET_PREFIX}: /tmp/settings.bak");
    let backed_up = Settings {
        settings_reset_notice: Some(notice.clone()),
        ..Settings::default()
    };
    assert_eq!(
        settings_reset_status(&backed_up).as_deref(),
        Some(notice.as_str())
    );
    let source = include_str!("../dialogs.rs");
    assert_eq!(
        source
            .matches(concat!("settings_reset_status(&self", ".settings)"))
            .count(),
        1,
        "the settings dialog must render the persistent backup notice"
    );
}

// AW02: the rollback must not replace the failure reason recorded by the
// failed save. Exercise the same helper the rollback path calls, then feed
// the restored settings through the status function used by every caller.
#[test]
fn rollback_settings_carries_the_live_save_error_cell() {
    let source = include_str!("../main.rs");
    // Build the needle from fragments so this test's own source does not
    // contribute a second match (same convention as the guards below).
    let guard = concat!(
        "settings_restoring_preview_fields(",
        "&snapshot, &self.settings)"
    );
    // BH13/R2-BJ07: `rollback_settings` carries the live Cells (and the
    // live fingerprint) through `settings_restoring_preview_fields`, which
    // restores only previewed fields. `save_settings` now re-reads the disk
    // snapshot instead of cloning the already-previewed live value.
    let guards = production_text(source).matches(guard).count()
        + include_str!("../actions_controller.rs")
            .matches(guard)
            .count();
    assert!(
        guards >= 1,
        "rollback_settings must preserve the failure reason: {guards}"
    );
    let save_settings_body = source_region(
        include_str!("../tabs_nav.rs"),
        "    pub(super) fn save_settings(&mut self) -> bool {",
        "    /// Load a tab's directory/history",
    );
    let disk_restore = concat!(
        "settings_reconciled_after_save(",
        "Settings::load(), &self.settings)"
    );
    assert!(
        save_settings_body.contains(disk_restore),
        "save_settings must restore the re-read disk snapshot on failure"
    );
    assert!(
        save_settings_body.contains("self.keymap = KeyMap::from_settings"),
        "the restored keymap must match the restored settings"
    );

    // R2/BG01: a stale snapshot flips `changed_on_disk` on the LIVE value.
    // The rollback must carry that Cell too, otherwise the specific notice
    // degrades to the generic save-failure message on all seven paths.
    let snapshot = Settings::default();
    let live = Settings {
        view: ViewLayout::Icons,
        ..Settings::default()
    };
    live.changed_on_disk.set(true);
    let restored = settings_with_live_save_error(snapshot, &live);
    assert!(restored.changed_on_disk.get());
    assert_eq!(
        restored.view,
        ViewLayout::Details,
        "snapshot fields must still win"
    );
    let status = settings_write_status(&restored, false, true, "成功".to_string());
    assert_eq!(
        status,
        crate::STATUS_SETTINGS_SAVE_CHANGED_ON_DISK,
        "one rollback path must keep the ChangedOnDisk notice: {status}"
    );
}

// R2/BJ06/BJ07: the refused-save re-read must not become a new lost-update
// baseline, and the seven rollback paths must not revive the stale
// pre-preview snapshot (which would undo the disk sync from BI02/BH13).
#[test]
fn refused_save_reconcile_and_rollback_keep_live_only_state() {
    let source = include_str!("../main.rs");

    // The shared helper must carry the live fingerprint, not the fresh one
    // a re-read `Settings::load()` supplies — otherwise a later save passes
    // the conflict check and silently overwrites another instance (BJ06).
    // BK05/BL03: `guard_region` returns the raw source slice, comments
    // included, so a commented-out carry-over line used to satisfy this
    // oracle. Strip `//` and `/* */` comments before the `contains` check so
    // it only reports real production code.
    let settings_status_source = include_str!("../settings_status/mod.rs");
    let helper_start = settings_status_source
        .find("fn settings_with_live_save_error(")
        .expect("missing settings_with_live_save_error in settings_status.rs");
    let helper_end = settings_status_source[helper_start..]
        .find("/// BH13: restore the in-memory settings")
        .expect("missing BH13 marker in settings_status.rs");
    let helper = without_comments(&settings_status_source[helper_start..helper_start + helper_end]);
    let carry_over = concat!(
        "snapshot.load_fingerprint = ",
        "live.load_fingerprint.clone();"
    );
    assert!(
        helper.contains(carry_over),
        "the live fingerprint must survive reconcile and rollback"
    );

    // The rollback region restores only previewed fields and never writes
    // the snapshot's fingerprint back over the reloaded one (BJ07).
    let actions_source = include_str!("../actions_controller.rs");
    let rollback = source_region(
        actions_source,
        "    pub(super) fn rollback_settings(&mut self, snapshot: Settings, cx: &mut Context<Self>) {",
        "    /// Re-resolve the preference when the OS switches",
    );
    assert!(
        rollback.contains("settings_restoring_preview_fields(&snapshot, &self.settings)"),
        "rollback must restore only the previewed fields"
    );
    assert!(
        !rollback.contains("settings_with_live_save_error(snapshot"),
        "rollback must not restore the whole stale snapshot"
    );
    assert!(
        !rollback.contains("load_fingerprint ="),
        "rollback must never overwrite the reloaded fingerprint"
    );

    // BK01: the search-completion path must restore only `recent_searches`.
    // A whole-snapshot restore there would rewind the BH13/BJ07 disk sync
    // performed by the refused `save_settings`. Detect every production
    // whole-snapshot restore, not just this single call site.
    let search_source = include_str!("../search_controller.rs");
    let run_search = source_region(
        search_source,
        "    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn apply_search_filter(",
    );
    let recent_restore = concat!(
        "settings_restoring_recent_search(",
        "&snapshot, &this.settings)"
    );
    assert!(
        run_search.contains(recent_restore),
        "search completion must restore only recent_searches"
    );
    let whole_snapshot = concat!("settings_with_live_save_error(", "snapshot,");
    assert_eq!(
        production_text(source).matches(whole_snapshot).count()
            + search_source.matches(whole_snapshot).count(),
        0,
        "no production path may restore the whole pre-preview snapshot"
    );

    // Pure behavior: disk-synced fields come from `live`, preview fields
    // from `snapshot`, failure Cells from `live`.
    let search = |name: &str| SavedSearch::new(name, "name:rs").expect("valid saved search");
    let live = Settings {
        bookmarks: vec![PathBuf::from("/disk/bookmark")],
        saved_searches: vec![search("disk-search")],
        last_dir: Some(PathBuf::from("/disk/last")),
        show_hidden: false,
        view: ViewLayout::Details,
        ..Settings::default()
    };
    let snapshot = Settings {
        bookmarks: vec![PathBuf::from("/stale/bookmark")],
        saved_searches: vec![search("stale-search")],
        last_dir: Some(PathBuf::from("/stale/last")),
        show_hidden: true,
        view: ViewLayout::Icons,
        ..live.clone()
    };
    live.changed_on_disk.set(true);
    live.last_save_error.set(Some(SettingsSaveError::Io));

    let restored = settings_restoring_preview_fields(&snapshot, &live);
    assert_eq!(
        restored.bookmarks, live.bookmarks,
        "the disk-synced bookmarks must survive rollback"
    );
    assert_eq!(restored.saved_searches, live.saved_searches);
    assert_eq!(restored.last_dir, live.last_dir);
    assert_eq!(
        restored.show_hidden, snapshot.show_hidden,
        "the previewed flag must revert"
    );
    assert_eq!(
        restored.view, snapshot.view,
        "the previewed view must revert"
    );
    assert!(restored.changed_on_disk.get());
    assert_eq!(restored.last_save_error.get(), Some(SettingsSaveError::Io));

    // BK01 pure behavior: only `recent_searches` comes from the snapshot;
    // the disk-synced fields and the live-only Cells stay from `live`.
    let live = Settings {
        bookmarks: vec![PathBuf::from("/disk/bookmark")],
        recent_searches: vec!["disk-query".to_string()],
        ..Settings::default()
    };
    let snapshot = Settings {
        bookmarks: vec![PathBuf::from("/stale/bookmark")],
        recent_searches: vec!["pre-search-query".to_string()],
        ..live.clone()
    };
    live.changed_on_disk.set(true);
    live.last_save_error.set(Some(SettingsSaveError::Io));
    let restored = settings_restoring_recent_search(&snapshot, &live);
    assert_eq!(restored.recent_searches, snapshot.recent_searches);
    assert_eq!(
        restored.bookmarks, live.bookmarks,
        "a search rollback must not rewind disk-synced bookmarks"
    );
    assert!(restored.changed_on_disk.get());
    assert_eq!(restored.last_save_error.get(), Some(SettingsSaveError::Io));
}

// R2/BJ05: a refused save re-reads the disk settings without a GPUI
// `Context`, so the derived theme state must be re-applied on the next
// render. Both halves of that hand-off are pinned here.
#[test]
fn refused_save_defers_theme_resync_to_render() {
    let source = include_str!("../main.rs");
    let tabs_nav_source = include_str!("../tabs_nav.rs");
    unique_source_marker(
        tabs_nav_source,
        "    pub(super) fn save_settings(&mut self) -> bool {",
    );
    unique_source_marker(tabs_nav_source, "    /// Load a tab's directory/history");
    let save_settings_body = source_region(
        tabs_nav_source,
        "    pub(super) fn save_settings(&mut self) -> bool {",
        "    /// Load a tab's directory/history",
    );
    assert!(
        save_settings_body.contains("self.theme_resync_pending = true;"),
        "a reloaded theme must request a derived-state resync"
    );
    // BK13/BK06: the literal alone is a weak oracle — it stays true even if
    // the decision regresses to palette-only. Require the call through the
    // pure helper that also compares the live/reloaded `theme_choice`.
    assert!(
        save_settings_body
            .contains("settings_theme_resync_needed(&live_palette, live_choice, &self.settings)"),
        "save_settings must decide the resync through the pure theme helper"
    );
    let render = guard_region(
        source,
        "    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {",
        "        let tab_bar = self.tab_bar(cx);",
    );
    assert!(
        render.contains("self.apply_pending_theme_resync(cx);"),
        "render must consume the pending theme resync"
    );
    let apply = source_region(
        include_str!("../actions_controller.rs"),
        "    pub(super) fn apply_pending_theme_resync(",
        "    /// Single entry point for a persisted theme",
    );
    // BL01: a reloaded `System` theme is only a stale snapshot. The resync
    // must re-resolve it against the live window appearance before handing
    // it to the shared application path, or the palette drifts from GPUI's
    // `sync_system_appearance` result. The negative check runs on
    // comment-stripped text so a doc comment cannot satisfy it.
    let apply_code = without_comments(apply);
    assert!(
        apply_code.contains("resolve_theme(ThemeChoice::System, cx.window_appearance().into())"),
        "the resync must re-resolve System against the live window appearance"
    );
    assert!(
        !apply_code.contains("self.apply_theme_mode(self.settings.theme,"),
        "the resync must not pass the reloaded theme through unchanged"
    );
    assert!(
        apply_code.contains("self.apply_theme_mode(mode, follow_system, cx);"),
        "the resync must reuse the single theme application path"
    );
}

// BK06/BK13/BL14: any flip between System and an explicit choice at the
// same resolved mode must still request a resync: the palette cannot see
// that GPUI switched between pinned `Theme::change` and
// `Theme::sync_system_appearance`. Both the Dark and Light sides are
// covered, and Light <-> Dark is explicitly pinned as *not* a resync — the
// helper compares against System only, not against the whole choice.
// BH13: the bookmark / saved-search / navigation previews have no caller-
// side snapshot, so the refused-write path must restore the values that
// are actually on disk. Assert the fields themselves — a late
// `self.settings.clone()` snapshot restores the preview and fails here.
#[test]
fn cancelling_an_operation_closes_the_keymap_and_settings_dialogs() {
    // AW09: Escape that cancels a running op must not leave either modal
    // dialog open (their "is_open" state is the Option taken here).
    let source = include_str!("../actions_controller.rs");
    let body = source_region(
        source,
        "    pub(super) fn cancel_op(",
        "    /// Paste the internal clipboard",
    );
    for close in [
        "self.close_modal_if(ModalKind::KeymapEditor, cx)",
        "self.close_modal_if(ModalKind::SettingsUi, cx)",
    ] {
        assert!(body.contains(close), "cancel_op must run {close}: {body}");
    }
    assert!(
        body.contains("self.focus_list_on_next_render = true;"),
        "closing a dialog must restore list focus: {body}"
    );
}

// H06: the pure decision helper above cannot prove that a call site exists.
// Check the source itself so a newly added or regressed write path cannot
// silently omit rollback (the `main.rs` include is compiled into the test).
// The seven preview-then-write paths are: settings overlay Save, terminal
// command dialog, keymap dialog, toggle_theme, set_sort, toggle_hidden and
// set_view. Build the needle from fragments so this test's own source does
// not contribute a match.
#[test]
fn rollback_is_called_by_all_seven_preview_then_write_paths() {
    let source = include_str!("../main.rs");
    let dialog_controllers_source = include_str!("../dialog_controllers.rs");
    let actions_source = include_str!("../actions_controller.rs");
    let tabs_nav_source = include_str!("../tabs_nav.rs");
    let settings_source = include_str!("../settings_controller.rs");
    let needle = concat!("self", ".rollback_settings(");
    let rollback_call = concat!("self", ".rollback_settings(snapshot, cx);");
    // Count only production sites: a test may quote the call as a literal
    // (e.g. to assert a failure branch still rolls back), which would
    // otherwise inflate the count without adding a write path.
    let production = production_text(source);
    let call_sites = production.matches(needle).count()
        + dialog_controllers_source.matches(needle).count()
        + actions_source.matches(needle).count()
        + tabs_nav_source.matches(needle).count()
        + settings_source.matches(needle).count();
    // BA17: the exact count is a maintenance trap (a legitimate helper
    // extraction changes it). The per-region structural checks below are
    // the real contract; keep only a floor here.
    assert!(
        call_sites >= 7,
        "each preview-then-write path must call rollback_settings"
    );
    // AX12: a bare call count cannot tell a guarded failure branch from an
    // unconditional call, nor detect a success branch that no longer
    // refreshes the view or publishes a status. Inspect each region.
    let guard = "if settings_write_needs_rollback(saved)";
    let check = |src: &str, start: &str, end: &str, success: &str, refresh: Option<&str>| {
        let region = source_region(src, start, end);
        let write = region
            .find("self.save_settings()")
            .unwrap_or_else(|| panic!("missing save in {start}"));
        let guard_at = region
            .find(guard)
            .unwrap_or_else(|| panic!("missing write guard in {start}"));
        let rollback = region
            .find(needle)
            .unwrap_or_else(|| panic!("missing rollback in {start}"));
        assert!(
            write < guard_at && guard_at < rollback,
            "{start}: save -> guarded rollback order"
        );
        let open = guard_at + guard.len();
        let brace = region[open..]
            .find('{')
            .map(|offset| open + offset)
            .expect("guard opening brace");
        let block_end = braced_block_end(region, brace);
        let failure_branch = &region[brace..block_end];
        assert!(
            failure_branch.contains(rollback_call),
            "{start}: failure branch must roll back: {failure_branch}"
        );
        let success_branch = &region[block_end..];
        assert!(
            success_branch.contains(success),
            "{start}: success branch must run {success}"
        );
        if let Some(refresh) = refresh {
            assert!(
                success_branch.contains(refresh),
                "{start}: success branch must refresh {refresh}"
            );
        }
    };
    check(
        tabs_nav_source,
        "    pub(super) fn set_view(&mut self, mode: ViewLayout, cx: &mut Context<Self>) {",
        "    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {",
        "self.status = set_view_status(",
        None,
    );
    check(
        dialog_controllers_source,
        "    pub(super) fn confirm_terminal_command(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_terminal_command_error(",
        "self.status = settings_write_status(",
        None,
    );
    check(
        dialog_controllers_source,
        "    pub(super) fn confirm_keymap(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_keymap_error(",
        "self.status = settings_write_status(",
        None,
    );
    check(
        actions_source,
        "    pub(super) fn toggle_hidden(&mut self, cx: &mut Context<Self>) {",
        "    /// Apply an already-resolved mode to the component theme, the legacy",
        "self.status = settings_write_status(",
        Some("self.rebuild_view(keep)"),
    );
    check(
        actions_source,
        "    pub(super) fn toggle_theme(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {",
        "self.status = settings_write_status(",
        None,
    );
    check(
        actions_source,
        "    pub(super) fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {",
        "    pub(super) fn new_folder(&mut self, cx: &mut Context<Self>) {",
        "self.status = settings_write_status(",
        Some("self.apply_search_filter(cx)"),
    );
    check(
        settings_source,
        "                // Persist before refreshing the list: on failure the rollback",
        "
}
",
        "self.status = settings_write_status(&self.settings, saved, true, success);",
        None,
    );
}

#[test]
fn reset_defaults_guards_read_only_previews_reverts_on_cancel_and_restores_sort_on_save() {
    let settings_source = include_str!("../settings_controller.rs");
    let ui_mod_source = include_str!("../settings_ui/mod.rs");

    let reset_arm = source_region(
        settings_source,
        "            SettingsUiAction::ResetDefaults => {",
        "            SettingsUiAction::Cancel => {",
    );
    let ro_pos = reset_arm
        .find("self.settings.ui_is_read_only()")
        .expect("ResetDefaults must guard read-only sessions");
    let apply_pos = reset_arm
        .find("state.apply_display_defaults()")
        .expect("ResetDefaults must delegate field resets to apply_display_defaults");
    assert!(
        ro_pos < apply_pos,
        "read-only guard must run before mutating state"
    );
    assert!(
        reset_arm.contains("self.status.clear()"),
        "ResetDefaults must clear stale status when state.error was cleared"
    );
    assert!(
        reset_arm.contains("self.preview_theme_choice(defaults.theme_choice, cx)"),
        "ResetDefaults must live-preview the default theme"
    );
    assert!(
        reset_arm.contains("set_prefer_default_app_icons(defaults.use_default_app_icons)"),
        "ResetDefaults must live-preview the default app-icon preference"
    );

    let cancel_arm = source_region(
        settings_source,
        "            SettingsUiAction::Cancel => {",
        "            SettingsUiAction::Save => {",
    );
    assert!(
        cancel_arm.contains("self.close_modal_if(ModalKind::SettingsUi, cx)"),
        "Cancel must close SettingsUi through close_modal_if/set_active_modal"
    );
    let modal_source = include_str!("../modal_accessors.rs");
    let set_modal_fn = source_region(
        modal_source,
        "    pub(super) fn set_active_modal(&mut self, next: Option<ActiveModal>, cx: &mut Context<Self>) {",
        "    pub(super) fn close_modal_if(",
    );
    assert!(
        set_modal_fn.contains("ActiveModal::SettingsUi(prev)"),
        "set_active_modal must clean up live previews on every SettingsUi exit path"
    );
    assert!(
        set_modal_fn.contains("self.apply_theme_choice(persisted, cx)"),
        "set_active_modal must revert any theme live preview including ResetDefaults"
    );
    assert!(
        set_modal_fn.contains("set_prefer_default_app_icons(self.settings.use_default_app_icons)"),
        "set_active_modal must revert the default-app-icon live preview"
    );

    let save_arm = source_region(
        settings_source,
        "            SettingsUiAction::Save => {",
        "                // Persist before refreshing the list",
    );
    assert!(
        save_arm.contains("resolved_sort_spec_for_save("),
        "Save must route sort persistence through resolved_sort_spec_for_save"
    );

    let apply_fn = source_region(
        ui_mod_source,
        "    pub fn apply_display_defaults(&mut self) -> DisplayDefaults {",
        "/// Decide what `Enter` should do in the settings dialog.",
    );
    for required in [
        "DisplayDefaults::shipped()",
        "self.set_theme_choice(defaults.theme_str)",
        "self.set_view_choice(defaults.view_str)",
        "self.set_sort_choice(defaults.sort_str)",
        "self.set_show_hidden(defaults.show_hidden)",
        "self.set_show_thumbnails(defaults.show_thumbnails)",
        "self.set_use_default_app_icons(defaults.use_default_app_icons)",
        "self.column_prefs = defaults.column_prefs.clone()",
        "self.reset_sort_spec = true",
        "self.error = None",
        "self.dirty = true",
    ] {
        assert!(
            apply_fn.contains(required),
            "apply_display_defaults must execute `{required}`"
        );
    }
}

#[test]
fn modal_dialogs_occlude_foreground_card_from_backdrop_dismissal() {
    let dialogs_source = super::without_comments(include_str!("../dialogs.rs"));
    let markers = [
        (
            "fuzzy_dialog",
            "pub(super) fn fuzzy_dialog(",
            "let body = div()",
        ),
        (
            "help_dialog",
            "pub(super) fn help_dialog(",
            "let mut body = div()",
        ),
        (
            "properties_dialog",
            "pub(super) fn properties_dialog(",
            "let mut form = div()",
        ),
        (
            "rename_dialog",
            "pub(super) fn rename_dialog(",
            "let mut form = div()",
        ),
        (
            "settings_dialog",
            "pub(super) fn settings_dialog(",
            "let mut card = div()",
        ),
        (
            "terminal_command_dialog",
            "pub(super) fn terminal_command_dialog(",
            "let mut form = div()",
        ),
        (
            "keymap_dialog",
            "pub(super) fn keymap_dialog(",
            "let mut form = div()",
        ),
        (
            "undo_history_dialog",
            "pub(super) fn undo_history_dialog(",
            "let mut body = div()",
        ),
        (
            "preview_dialog",
            "pub(super) fn preview_dialog(",
            "let mut panel = div()",
        ),
        (
            "label_dialog",
            "pub(super) fn label_dialog(",
            "let form = div()",
        ),
    ];

    assert_eq!(
        dialogs_source.matches(".child(backdrop)").count(),
        markers.len(),
        "every modal dialog with a backdrop in dialogs.rs must be covered by this test"
    );

    for (idx, (name, start, fg_decl)) in markers.iter().enumerate() {
        let body = if let Some((_, next_start, _)) = markers.get(idx + 1) {
            source_region(&dialogs_source, start, next_start)
        } else {
            let offset = dialogs_source
                .find(start)
                .unwrap_or_else(|| panic!("missing marker: {start}"));
            &dialogs_source[offset..]
        };
        assert!(
            body.contains(".child(backdrop)"),
            "{name} should render a backdrop layer"
        );
        let backdrop_stmt = source_region(body, "let backdrop = div()", ";");
        assert!(
            !backdrop_stmt.contains(".occlude()"),
            "{name} must NOT put .occlude() on the backdrop"
        );
        let fg_stmt = source_region(body, fg_decl, ";");
        assert!(
            fg_stmt.contains(".occlude()"),
            "{name} foreground container ({fg_decl}) must call .occlude() so clicks inside do not pass through to backdrop dismissal"
        );
    }

    let hooks_source = super::without_comments(include_str!("../render_hooks.rs"));
    let overlay_fn = source_region(
        &hooks_source,
        "pub(super) fn overlay(",
        "    pub(super) fn ",
    );
    assert!(
        overlay_fn.contains(".occlude()"),
        "render_hooks::overlay foreground card must call .occlude() to prevent click-through to stale rows"
    );
}
