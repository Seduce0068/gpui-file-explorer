// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests for `crate::settings_status`.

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
    let with_reason = join_status_notices(&[STATUS_SETTINGS_SAVE_FAILED.to_string(), read_only]);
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
        set_view_status(&Settings::default(), true, ViewLayout::Icons).contains("アイコングリッド")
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
