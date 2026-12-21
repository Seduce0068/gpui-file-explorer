// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn defaults_are_sane() {
    let settings = Settings::default();
    assert_eq!(settings.version, SCHEMA_VERSION);
    assert_eq!(settings.sort, SortSpec::default());
    assert_eq!(settings.sort.key, SortKey::Name);
    assert_eq!(settings.sort.dir, SortDir::Asc);
    assert!(settings.sort.dirs_first);
    assert!(!settings.show_hidden);
    assert!(settings.show_thumbnails);
    assert_eq!(settings.view, ViewLayout::Details);
    assert_eq!(settings.theme, ThemeMode::Dark);
    assert_eq!(settings.theme_choice, ThemeChoice::Dark);
    assert!(settings.last_dir.is_none());
}

#[test]
fn thumbnails_default_to_true_for_older_settings_files() {
    // The field is additive: a missing key must not silently turn the
    // Explorer-class thumbnails off for existing users.
    let empty: Settings = serde_json::from_str(r#"{}"#).unwrap();
    assert!(empty.show_thumbnails);
    let v1: Settings = serde_json::from_str(r#"{"version":1,"show_hidden":true}"#).unwrap();
    assert!(v1.show_thumbnails);
    let missing_file = Settings::load_from(&scratch("thumbnails-default-missing.json"));
    assert!(missing_file.show_thumbnails);
}

#[test]
fn thumbnail_preference_roundtrips_and_survives_validation() {
    let path = scratch("thumbnails-off.json");
    let _ = fs::remove_file(&path);
    let settings = Settings {
        show_thumbnails: false,
        ..Settings::default()
    };
    settings.save_to(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"show_thumbnails\": false"), "{text}");
    let mut loaded = Settings::load_from(&path);
    assert!(!loaded.show_thumbnails);
    loaded.validate();
    assert!(!loaded.show_thumbnails);
    fs::remove_file(&path).unwrap();
}

#[test]
fn thumbnail_preference_rejects_non_boolean_values() {
    // A bool has no range to clamp; serde type validation is the gate.
    assert!(serde_json::from_str::<Settings>(r#"{"show_thumbnails":"yes"}"#).is_err());
    assert!(serde_json::from_str::<Settings>(r#"{"show_thumbnails":1}"#).is_err());
}

#[test]
fn missing_version_deserializes_to_legacy_zero_before_migration() {
    assert_eq!(LEGACY_SCHEMA_VERSION, 0);
    // The container-level `#[serde(default)]` must not stamp the current
    // schema onto an unversioned file: `migrate()` needs to see v0 so it
    // can run older migrations once SCHEMA_VERSION is bumped.
    let parsed: Settings = serde_json::from_str(r#"{}"#).unwrap();
    assert_eq!(parsed.version, LEGACY_SCHEMA_VERSION);
    let partial: Settings = serde_json::from_str(r#"{"show_hidden":true}"#).unwrap();
    assert_eq!(partial.version, LEGACY_SCHEMA_VERSION);
    // An explicit version is still honored before migration.
    let explicit: Settings = serde_json::from_str(r#"{"version":1}"#).unwrap();
    assert_eq!(explicit.version, 1);
    // The programmatic default remains the current schema.
    assert_eq!(Settings::default().version, SCHEMA_VERSION);
}

#[test]
fn theme_defaults_to_dark_even_in_older_settings_files() {
    let loaded = Settings::load_from(&scratch("theme-default-missing.json"));
    // No file exists yet at this path, so the field-level serde default
    // (not `ThemeMode`'s own Light default) must supply dark. The same
    // default applies to the new preference field.
    assert_eq!(loaded.theme, ThemeMode::Dark);
    assert_eq!(loaded.theme_choice, ThemeChoice::Dark);

    let parsed: Settings = serde_json::from_str(r#"{"version":1,"view":"icons"}"#).unwrap();
    assert_eq!(parsed.theme, ThemeMode::Dark);
    assert_eq!(parsed.theme_choice, ThemeChoice::Dark);
    let explicit: Settings = serde_json::from_str(r#"{"version":1,"theme":"light"}"#).unwrap();
    assert_eq!(explicit.theme, ThemeMode::Light);
}

#[test]
fn next_theme_cycles_between_the_two_supported_modes() {
    assert_eq!(next_theme(ThemeMode::Dark), ThemeMode::Light);
    assert_eq!(next_theme(ThemeMode::Light), ThemeMode::Dark);
    assert_eq!(
        next_theme(next_theme(ThemeMode::Dark)),
        ThemeMode::Dark,
        "cycle must return to the starting mode"
    );
}

#[test]
fn resolve_theme_maps_choice_and_system_appearance() {
    // Explicit choices ignore the observed system appearance.
    assert_eq!(
        resolve_theme(ThemeChoice::Light, ThemeMode::Dark),
        ThemeMode::Light
    );
    assert_eq!(
        resolve_theme(ThemeChoice::Dark, ThemeMode::Light),
        ThemeMode::Dark
    );
    // Only `System` follows it.
    assert_eq!(
        resolve_theme(ThemeChoice::System, ThemeMode::Light),
        ThemeMode::Light
    );
    assert_eq!(
        resolve_theme(ThemeChoice::System, ThemeMode::Dark),
        ThemeMode::Dark
    );
}

#[test]
fn next_theme_choice_cycles_through_all_seven_options() {
    // AX10: derive expectations from the option list instead of three
    // hand-written assertions, so adding/reordering an option cannot leave
    // this helper silently out of step with the settings UI.
    let options = [
        (ThemeChoice::Dark, "dark"),
        (ThemeChoice::Light, "light"),
        (ThemeChoice::WarmLight, "warm_light"),
        (ThemeChoice::Nord, "nord"),
        (ThemeChoice::HighContrastLight, "high_contrast_light"),
        (ThemeChoice::HighContrastDark, "high_contrast_dark"),
        (ThemeChoice::System, "system"),
    ];
    for (index, (choice, persisted)) in options.iter().enumerate() {
        assert_eq!(choice.as_str(), *persisted);
        assert_eq!(ThemeChoice::parse_str(persisted), Some(*choice));
        let next = next_theme_choice(*choice);
        let (expected_choice, expected_value) = options[(index + 1) % options.len()];
        assert_eq!(next, expected_choice, "{persisted} must advance one step");
        assert_eq!(
            serde_json::to_string(&next).unwrap(),
            format!("\"{expected_value}\""),
            "the next choice must serialize to the next UI option value"
        );
    }
    let mut choice = ThemeChoice::Dark;
    for _ in 0..options.len() {
        choice = next_theme_choice(choice);
    }
    assert_eq!(choice, ThemeChoice::Dark, "cycle must return to the start");
}

#[test]
fn legacy_theme_key_reconciles_theme_choice_on_load() {
    // Old files never contain `theme_choice`; each legacy spelling must
    // produce the corresponding preference without making the load
    // read-only. This is the core backward-compatibility guarantee.
    for (tag, raw, expected) in [
        ("dark", r#"{"version":1,"theme":"dark"}"#, ThemeChoice::Dark),
        (
            "light",
            r#"{"version":1,"theme":"light"}"#,
            ThemeChoice::Light,
        ),
        (
            "system",
            r#"{"version":1,"theme":"system"}"#,
            ThemeChoice::System,
        ),
    ] {
        let path = scratch(&format!("legacy-theme-{tag}.json"));
        let _ = fs::remove_file(&path);
        fs::write(&path, raw).unwrap();
        let loaded = Settings::load_from(&path);
        assert!(!loaded.read_only, "{raw} must load without read-only");
        assert!(loaded.load_error.is_none(), "{raw}");
        assert_eq!(loaded.theme_choice, expected, "{raw}");
        fs::remove_file(&path).unwrap();
    }
}

#[test]
fn explicit_theme_choice_wins_over_legacy_theme_key() {
    let path = scratch("theme-choice-precedence.json");
    let _ = fs::remove_file(&path);
    fs::write(
        &path,
        r#"{"version":1,"theme":"light","theme_choice":"system"}"#,
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    assert!(!loaded.read_only);
    assert_eq!(loaded.theme_choice, ThemeChoice::System);
    fs::remove_file(&path).unwrap();
}

#[test]
fn theme_choice_system_roundtrips_through_json() {
    let path = scratch("theme-choice-roundtrip.json");
    let _ = fs::remove_file(&path);
    let settings = Settings {
        theme_choice: ThemeChoice::System,
        ..Settings::default()
    };
    settings.save_to(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"theme_choice\": \"system\""), "{text}");
    let loaded = Settings::load_from(&path);
    assert!(!loaded.read_only);
    assert_eq!(loaded.theme_choice, ThemeChoice::System);
    fs::remove_file(&path).unwrap();
}

#[test]
fn save_reports_failure_on_unwritable_path() {
    let dir = scratch("unwritable");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // A directory as the target path makes the final rename fail.
    let settings = Settings::default();
    assert!(settings.save_to(&dir).is_err());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn oversized_serialized_settings_are_never_written() {
    let dir = scratch("oversized-save");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    // Each query is individually valid (<= MAX_QUERY_BYTES), but enough of
    // them push the serialized document past the load-time cap. Writing
    // such a file would make the next load back it up as corrupt and lose
    // the whole session, so save_to must fail before creating any file.
    let settings = Settings {
        recent_searches: (0..9_000)
            .map(|index| format!("{index:08}-{}", "q".repeat(1_000)))
            .collect(),
        ..Settings::default()
    };
    assert!(
        serde_json::to_string(&settings).unwrap().len() as u64 > MAX_SETTINGS_BYTES,
        "test data must actually exceed the cap"
    );
    let error = settings
        .save_to(&path)
        .expect_err("an oversized save must fail");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert!(
        !path.exists(),
        "an unreadable settings file must never be written"
    );
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        leftovers.is_empty(),
        "no tmp/lock/backup file should survive: {leftovers:?}"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn missing_config_dir_reports_a_load_error() {
    // Inject `None` instead of unsetting HOME: the helper is the exact
    // branch `load()` takes when `config_dir()` is unavailable.
    let settings = Settings::load_from_optional_path(None);
    assert_eq!(settings.version, SCHEMA_VERSION);
    assert!(settings.last_dir.is_none());
    let reason = settings
        .load_error
        .as_deref()
        .expect("an unavailable config dir must be reported");
    assert!(!reason.is_empty());
    // BO18: pin both halves of the message: the cause (missing config dir)
    // and the safety promise (no write), not just a generic "設定".
    assert!(
        reason.contains("設定ディレクトリを特定できない"),
        "{reason}"
    );
    assert!(reason.contains("書き込みは行いません"), "{reason}");
}

#[test]
fn save_with_reason_records_the_failure_reason() {
    let settings = Settings::default();
    assert_eq!(settings.last_save_error.get(), None);
    // No config path available -> Io reason must be recorded for the UI.
    assert_eq!(
        settings.save_to_optional_path_with_reason(None),
        Err(SettingsSaveError::Io)
    );
    assert_eq!(settings.last_save_error.get(), Some(SettingsSaveError::Io));
    // A skipped write clears the stale reason.
    let read_only = Settings {
        read_only: true,
        ..Settings::default()
    };
    assert!(read_only.save_to_optional_path_with_reason(None).is_ok());
    assert_eq!(read_only.last_save_error.get(), None);

    let dir = scratch("save-reason");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");

    // (a) InvalidData -> TooLarge. `sanitize_paths_for_save` drops any path
    // longer than MAX_PATH_BYTES, so a single oversized *path* would be
    // filtered out before serialization. A single long search query is not
    // path-filtered: one ~8 MiB string stays fast and pushes the serialized
    // document past MAX_SETTINGS_BYTES, exercising the reason mapping.
    let oversized = Settings {
        recent_searches: vec!["q".repeat(MAX_SETTINGS_BYTES as usize + 1)],
        ..Settings::default()
    };
    assert_eq!(
        oversized.save_to_optional_path_with_reason(Some(&path)),
        Err(SettingsSaveError::TooLarge)
    );
    assert_eq!(
        oversized.last_save_error.get(),
        Some(SettingsSaveError::TooLarge)
    );
    assert!(!path.exists(), "the oversized save must not create a file");

    // (b) WouldBlock -> Locked. Pre-create a *fresh* lock file: it is not
    // stale (< 60 s), so `acquire_save_lock` times out with WouldBlock.
    let lock = dir.join("settings.json.lock");
    fs::write(&lock, b"").unwrap();
    assert_eq!(
        settings.save_to_optional_path_with_reason(Some(&path)),
        Err(SettingsSaveError::Locked)
    );
    assert_eq!(
        settings.last_save_error.get(),
        Some(SettingsSaveError::Locked)
    );
    // Release the pre-planted lock so the next save can proceed.
    fs::remove_file(&lock).unwrap();

    // (c) A real, successful save clears the stale reason to None.
    assert_eq!(
        settings.save_to_optional_path_with_reason(Some(&path)),
        Ok(())
    );
    assert_eq!(settings.last_save_error.get(), None);
    assert!(path.exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn stale_snapshot_refuses_to_overwrite_a_changed_file() {
    // BF04: A and B load the same file; A saves first, B must not replay
    // its old snapshot over A's newer settings.
    let dir = scratch("changed-on-disk");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    // R2/BG12: use a same-byte-length rewrite ("/tmp/a" -> "/tmp/b") so a
    // length check alone cannot detect A's change — the content hash must.
    fs::write(&path, r#"{"version":1,"last_dir":"/tmp/a"}"#).unwrap();

    let mut a = Settings::load_from(&path);
    let b = Settings::load_from(&path);
    a.last_dir = Some(PathBuf::from("/tmp/b"));
    a.save_to(&path).unwrap();
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("\"last_dir\": \"/tmp/b\""));

    assert_eq!(
        b.save_to_optional_path_with_reason(Some(&path)),
        Err(SettingsSaveError::ChangedOnDisk)
    );
    assert!(b.changed_on_disk());
    assert_eq!(
        b.last_save_error.get(),
        Some(SettingsSaveError::ChangedOnDisk)
    );
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("\"last_dir\": \"/tmp/b\""),
        "A's write must survive B's refused save"
    );
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        leftovers,
        vec!["settings.json"],
        "a refused save must leave no tmp/lock file: {leftovers:?}"
    );

    // A fresh load accepts the new baseline and can save normally.
    let fresh = Settings::load_from(&path);
    assert!(!fresh.changed_on_disk());
    fresh.save_to(&path).unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn fingerprint_hash_detects_same_length_same_mtime_rewrite() {
    // R2/BG12: pin the hash's role directly. Two states with identical
    // length and identical mtime differ only in content; a fingerprint
    // built from len + mtime alone would miss the rewrite and let B erase A.
    let path = PathBuf::from("/tmp/settings.json");
    let base = DiskFingerprint {
        len: 9,
        modified_ns: Some(42),
        hash: 0x1111_1111_1111_1111,
    };
    let rewritten = DiskFingerprint {
        len: base.len,
        modified_ns: base.modified_ns,
        hash: 0x2222_2222_2222_2222,
    };
    let fingerprint = LoadFingerprint::default();
    fingerprint.capture(&path, Some(base));
    assert!(
        fingerprint.conflicts_with(&path, Some(rewritten)),
        "a different hash must be a conflict even when len and mtime match"
    );
    assert!(!fingerprint.conflicts_with(&path, Some(base)));
}

#[test]
fn failed_post_save_fingerprint_keeps_lost_update_guard() {
    // BL04: after a successful write whose post-write fingerprint re-read
    // failed, capturing `None` used to disable `conflicts_with` forever.
    let path = PathBuf::from("/tmp/settings-fingerprint-guard.json");
    let base = DiskFingerprint {
        len: 10,
        modified_ns: Some(1),
        hash: 0x1111_1111_1111_1111,
    };
    let rewritten = DiskFingerprint {
        len: 10,
        modified_ns: Some(2),
        hash: 0x2222_2222_2222_2222,
    };
    let fingerprint = LoadFingerprint::default();
    fingerprint.capture(&path, Some(base));

    // The re-read after our own write failed: no new fingerprint.
    fingerprint.capture_after_save(&path, None);
    assert!(
        fingerprint.conflicts_with(&path, Some(rewritten)),
        "the stale baseline must keep the lost-update guard active"
    );

    // A successful capture still refreshes the baseline normally.
    fingerprint.capture_after_save(&path, Some(rewritten));
    assert!(
        !fingerprint.conflicts_with(&path, Some(rewritten)),
        "a successful post-write capture must establish the new baseline"
    );
    assert!(fingerprint.conflicts_with(&path, Some(base)));
}

#[test]
fn a_successful_save_refreshes_the_disk_baseline() {
    let dir = scratch("fingerprint-refresh");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let mut settings = Settings::default();
    settings.save_to(&path).unwrap();
    settings.show_hidden = true;
    // Our own previous write is the baseline, not a foreign change.
    settings.save_to(&path).unwrap();
    assert!(!settings.changed_on_disk());
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("\"show_hidden\": true"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn lock_ownership_check_fences_a_reclaimed_owner() {
    let dir = scratch("lock-fencing");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let lock = dir.join("settings.json.lock");
    let token = "1234:ours";
    fs::write(&lock, token).unwrap();
    let heartbeat = super::super::LockHeartbeat::with_interval(
        lock.clone(),
        token.to_string(),
        Duration::from_millis(20),
    );
    assert!(Settings::lock_ownership_intact(&lock, token, &heartbeat));
    fs::write(&lock, b"foreign").unwrap();
    assert!(!Settings::lock_ownership_intact(&lock, token, &heartbeat));
    heartbeat.stop();

    // A heartbeat that sees a foreign token also reports the loss, so the
    // saving thread can abandon the critical section before the rename.
    fs::write(&lock, token).unwrap();
    let heartbeat = super::super::LockHeartbeat::with_interval(
        lock.clone(),
        token.to_string(),
        Duration::from_millis(20),
    );
    fs::write(&lock, b"foreign").unwrap();
    assert!(
        poll_until(Duration::from_secs(2), || heartbeat.token_lost()),
        "the heartbeat must report a lost lock"
    );
    assert!(!Settings::lock_ownership_intact(&lock, token, &heartbeat));
    heartbeat.stop();
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn history_entry_cap_matches_runtime_back_limit() {
    // These two constants are declared in separate modules and must stay
    // equal: settings persists up to MAX_HISTORY_ENTRIES back/forward paths
    // per tab, while History bounds its back stack with DEFAULT_MAX_BACK.
    // A drift would silently truncate a restored session (V09).
    assert_eq!(
        super::super::MAX_HISTORY_ENTRIES,
        crate::history::DEFAULT_MAX_BACK
    );
}

#[test]
fn missing_config_dir_fails_to_save_except_when_nothing_was_expected() {
    // A normal session cannot save anywhere -> real failure.
    assert!(!Settings::default().save_to_optional_path(None));
    // Read-only / ephemeral sessions keep their "nothing to save" success
    // semantics even when no path is available.
    let read_only = Settings {
        read_only: true,
        ..Settings::default()
    };
    assert!(read_only.save_to_optional_path(None));
    let ephemeral = Settings {
        ephemeral: true,
        ..Settings::default()
    };
    assert!(ephemeral.save_to_optional_path(None));

    // The injectable `Some` path still performs a real write.
    let dir = scratch("optional-save");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    assert!(Settings::default().save_to_optional_path(Some(&path)));
    assert!(path.exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn write_was_skipped_tracks_read_only_and_ephemeral_sessions() {
    assert!(!Settings::default().write_was_skipped());

    let read_only = Settings {
        read_only: true,
        ..Settings::default()
    };
    assert!(read_only.write_was_skipped());

    let ephemeral = Settings {
        ephemeral: true,
        ..Settings::default()
    };
    assert!(ephemeral.write_was_skipped());

    let both = Settings {
        read_only: true,
        ephemeral: true,
        ..Settings::default()
    };
    assert!(both.write_was_skipped());
}

#[test]
fn save_removes_tmp_file_when_rename_fails() {
    let dir = scratch("tmp-cleanup");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // A directory as the target path makes the final rename fail, while
    // keeping the tmp file inside `dir` where the test can inspect it.
    let target = dir.join("settings.json");
    fs::create_dir(&target).unwrap();
    let settings = Settings::default();
    assert!(settings.save_to(&target).is_err());
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.contains("json.tmp-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "no json.tmp-* file should survive a failed rename: {leftovers:?}"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ephemeral_settings_never_write_to_disk() {
    let dir = scratch("ephemeral");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let settings = Settings {
        ephemeral: true,
        ..Settings::default()
    };
    settings.save_to(&path).unwrap();
    assert!(!path.exists(), "ephemeral settings must not create a file");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_releases_lock_file() {
    let dir = scratch("save-lock");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let lock = path.with_extension("json.lock");
    let settings = Settings::default();
    settings.save_to(&path).unwrap();
    assert!(!lock.exists(), "lock must be released after save");
    // A second save must also succeed (no stale lock left behind).
    settings.save_to(&path).unwrap();
    assert!(!lock.exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_reclaims_lock_older_than_stale_threshold() {
    // S04(a): 60 秒より古いロックはクラッシュしたプロセスの残骸として
    // 回収され、その後の保存が成功する。
    let dir = scratch("stale-lock");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let lock = path.with_extension("json.lock");
    fs::write(&lock, b"stale").unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(old)
        .unwrap();

    let settings = Settings::default();
    settings
        .save_to(&path)
        .expect("a lock older than 60 s must be reclaimed");
    assert!(path.exists(), "the settings file must be written");
    assert!(!lock.exists(), "the reclaimed lock must be released");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_times_out_on_a_fresh_lock_without_removing_it() {
    // S04(b): 生きているプロセスのロック（mtime が新しい）は決して回収せず、
    // 再試行を使い切ったら失敗する。50 回 × 10ms なのでテストは約 0.5 秒。
    let dir = scratch("fresh-lock");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let lock = path.with_extension("json.lock");
    fs::write(&lock, b"in-use").unwrap();

    let error = Settings::default()
        .save_to(&path)
        .expect_err("a fresh lock must block the save");
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    assert!(lock.exists(), "a live lock must never be removed");
    assert!(!path.exists(), "no settings file may be written");
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn save_does_not_remove_lock_when_metadata_cannot_be_read() {
    // S04(c): `create_new` はシンボリックリンクにも AlreadyExists を返すが、
    // `metadata` はリンク先を辿るため壊れたリンクでは失敗する。その場合
    // stale と判定せず、ロックを消してはならない。
    use std::os::unix::fs::symlink;

    let dir = scratch("lock-metadata-failure");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let lock = path.with_extension("json.lock");
    symlink(dir.join("missing-target"), &lock).unwrap();
    assert!(
        std::fs::symlink_metadata(&lock).is_ok(),
        "link itself exists"
    );
    assert!(std::fs::metadata(&lock).is_err(), "target must be missing");

    let error = Settings::default()
        .save_to(&path)
        .expect_err("an unreadable lock must block the save");
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
    assert!(
        std::fs::symlink_metadata(&lock).is_ok(),
        "a lock whose staleness is unknown must be preserved"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_and_load_roundtrip() {
    let dir = scratch("roundtrip");
    let _ = fs::remove_dir_all(&dir);
    let path = dir.join("settings.json");
    let settings = Settings {
        last_dir: Some(dir.clone()),
        sort: SortSpec {
            key: SortKey::Modified,
            dir: SortDir::Desc,
            dirs_first: true,
        },
        show_hidden: true,
        // Explicit commands are persisted verbatim (including when they
        // equal the platform default), so this checks plain round-trip
        // fidelity rather than a normalization rule.
        terminal_command: "custom-terminal --title build".to_string(),
        ..Settings::default()
    };
    settings.save_to(&path).expect("save should succeed");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "settings file must be private");
    }
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded, settings);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn json_shape_matches_design() {
    let dir = scratch("shape");
    let _ = fs::remove_dir_all(&dir);
    let path = dir.join("settings.json");
    let settings = Settings {
        last_dir: Some(PathBuf::from("/home/testuser/document")),
        sort: SortSpec {
            key: SortKey::Size,
            dir: SortDir::Desc,
            dirs_first: true,
        },
        show_hidden: false,
        // BP04: pin an explicit value instead of inheriting the
        // platform-dependent default, so the expected JSON is identical on
        // every target OS.
        terminal_command: "custom-terminal".to_string(),
        ..Settings::default()
    };
    settings.save_to(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    // BP04: `contains` enumeration could not catch an extra key, a missing
    // key or a wrong value on a key that happened not to be listed. Parse
    // the file and compare the complete object (key set *and* values).
    let parsed: serde_json::Value = serde_json::from_str(&text).expect("settings JSON must parse");
    let expected = serde_json::json!({
        "version": 1,
        "last_dir": "/home/testuser/document",
        "sort": {
            "key": "size",
            "dir": "desc",
            "dirs_first": true
        },
        "show_hidden": false,
        "show_thumbnails": true,
        "use_default_app_icons": true,
        "column_prefs": {
            "visible": ["name", "kind", "size", "modified"],
            "widths": {}
        },
        "view": "details",
        "theme": "dark",
        "theme_choice": "dark",
        "terminal_command": "custom-terminal",
        "keymap": [],
        "recent_dirs": [],
        "bookmarks": [],
        "bookmark_labels": [],
        "tabs": [],
        "active_tab": 0,
        "windows": [],
        "recent_searches": [],
        "saved_searches": []
    });
    assert_eq!(parsed, expected, "unexpected settings JSON:\n{text}");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn load_from_missing_file_returns_default() {
    let dir = scratch("missing");
    let _ = fs::remove_dir_all(&dir);
    let loaded = Settings::load_from(&dir.join("nope.json"));
    assert_eq!(loaded, Settings::default());
}

#[test]
fn load_from_unreadable_file_stays_read_only() {
    let dir = scratch("unreadable");
    let _ = fs::remove_dir_all(&dir);
    // A directory at the settings path makes read_to_string fail (EISDIR).
    fs::create_dir_all(&dir).unwrap();
    let loaded = Settings::load_from(&dir);
    assert!(loaded.read_only);
    assert!(loaded
        .load_error
        .as_deref()
        .is_some_and(|s| s.contains("読み込めません")));
    // A later save is a no-op and leaves the path untouched.
    loaded.save_to(&dir).unwrap();
    assert!(dir.is_dir());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn load_from_corrupt_file_returns_default_and_backs_up() {
    let dir = scratch("corrupt");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(&path, b"{ not json").unwrap();
    let loaded = Settings::load_from(&path);
    // AV01: a successful backup is reported but never makes the session
    // read-only — the startup save must still be able to write defaults.
    let notice = loaded
        .settings_reset_notice
        .as_deref()
        .expect("backup notice");
    assert!(
        notice.contains("broken"),
        "notice must name the backup: {notice}"
    );
    assert!(!loaded.read_only && loaded.load_error.is_none());
    let mut comparable = loaded;
    comparable.settings_reset_notice = None;
    assert_eq!(comparable, Settings::default());
    // Broken file is preserved under a .broken-* name, not deleted.
    let backups: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.contains("broken"))
        .collect();
    assert_eq!(backups.len(), 1, "expected a .broken-* backup: {backups:?}");
    assert!(
        backups[0].contains(&std::process::id().to_string()),
        "backup should include PID to avoid cross-process collisions: {backups:?}"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn corrupt_backup_failure_keeps_original_and_disables_save() {
    let dir = scratch("corrupt-backup-failure");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(&path, b"{ not json").unwrap();

    // Make the chosen backup path a directory so the rename must fail.
    let backup = Settings::backup_path_for(&path);
    fs::create_dir(&backup).unwrap();
    let loaded = Settings::load_from_with_backup(&path, backup);
    assert!(loaded.read_only, "must enter read-only mode");
    assert!(loaded
        .load_error
        .as_deref()
        .is_some_and(|s| s.contains("退避に失敗")));

    // Original file survives untouched; a later save is a no-op.
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");
    loaded.save_to(&path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn partial_json_uses_field_defaults() {
    let dir = scratch("partial");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(
        &path,
        br#"{ "show_hidden": true, "sort": { "key": "modified" } }"#,
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    assert!(loaded.show_hidden);
    assert_eq!(loaded.sort.key, SortKey::Modified);
    assert_eq!(loaded.sort.dir, SortDir::Asc);
    assert_eq!(loaded.version, SCHEMA_VERSION);
    assert_eq!(loaded.view, ViewLayout::Details);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn migration_keeps_v1_values() {
    let dir = scratch("migrate-v1");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(
        &path,
        br#"{ "version": 1, "show_hidden": true, "view": "icons" }"#,
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded.version, SCHEMA_VERSION);
    assert!(loaded.show_hidden);
    assert_eq!(loaded.view, ViewLayout::Icons);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn migration_treats_missing_version_as_v1() {
    let mut settings = Settings {
        version: 0,
        ..Settings::default()
    };
    settings.migrate(0);
    assert_eq!(settings.version, SCHEMA_VERSION);
}

#[test]
fn migration_normalizes_future_version_without_dropping_values() {
    let dir = scratch("migrate-future");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(
        &path,
        br#"{ "version": 42, "view": "icons", "show_hidden": true }"#,
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded.version, SCHEMA_VERSION);
    assert_eq!(loaded.view, ViewLayout::Icons);
    assert!(loaded.show_hidden);
    // Future schema is read-only so a later save cannot drop unknown fields.
    assert!(loaded.read_only);
    assert!(loaded
        .load_error
        .as_deref()
        .is_some_and(|s| s.contains("v42")));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unknown_top_level_fields_survive_a_save() {
    let dir = scratch("unknown");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(
        &path,
        br#"{ "future_field": 42, "future_object": {"enabled": true}, "view": "icons" }"#,
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded.view, ViewLayout::Icons);
    assert_eq!(loaded.sort, SortSpec::default());
    // AV25: ignoring a key at load is not enough — a later save must not
    // erase it. Top-level extras are flattened back into the JSON.
    assert_eq!(
        loaded.extra_fields.get("future_field"),
        Some(&serde_json::json!(42))
    );
    assert_eq!(
        loaded.extra_fields.get("future_object"),
        Some(&serde_json::json!({"enabled": true}))
    );
    assert!(
        !loaded.read_only,
        "unknown top-level keys are preserved on save"
    );
    let saved = dir.join("saved.json");
    loaded.save_to(&saved).unwrap();
    let text = fs::read_to_string(&saved).unwrap();
    let saved_value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        saved_value.get("future_field"),
        Some(&serde_json::json!(42))
    );
    assert_eq!(
        saved_value.get("future_object"),
        Some(&serde_json::json!({"enabled": true}))
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unknown_nested_field_keeps_the_original_file_read_only() {
    // AV21: a nested key written by a newer build cannot be represented
    // here, so save() must stay a no-op instead of silently dropping it.
    let dir = scratch("unknown-nested");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(
        &path,
        serde_json::json!({
            "version": SCHEMA_VERSION,
            "sort": { "key": "name", "dir": "asc", "dirs_first": true, "future_sort": 1 },
            "windows": [{ "tabs": [], "active_tab": 0, "future_window": true }],
        })
        .to_string(),
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    assert!(loaded.read_only);
    assert!(loaded
        .load_error
        .as_deref()
        .is_some_and(|reason| reason.contains("sort.future_sort")));
    loaded.save_to(&path).unwrap();
    assert!(fs::read_to_string(&path).unwrap().contains("future_sort"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn validate_drops_vanished_directory() {
    let dir = scratch("validate");
    let _ = fs::remove_dir_all(&dir);
    let mut settings = Settings {
        last_dir: Some(dir.clone()),
        ..Settings::default()
    };
    settings.validate();
    assert!(settings.last_dir.is_none());

    // An existing directory is kept.
    let existing = scratch("validate-existing");
    let _ = fs::remove_dir_all(&existing);
    fs::create_dir_all(&existing).unwrap();
    let mut settings = Settings {
        last_dir: Some(existing.clone()),
        ..Settings::default()
    };
    settings.validate();
    assert_eq!(settings.last_dir, Some(existing.clone()));
    fs::remove_dir_all(&existing).unwrap();
}

#[test]
fn config_path_ends_with_app_dir() {
    if let Some(path) = Settings::config_path() {
        assert!(path.ends_with(Path::new(APP_DIR).join("settings.json")));
    }
}

#[test]
fn ui_is_read_only_covers_load_error_and_ephemeral() {
    assert!(!Settings::default().ui_is_read_only());

    let read_only = Settings {
        read_only: true,
        ..Settings::default()
    };
    assert!(read_only.ui_is_read_only());

    let ephemeral = Settings {
        ephemeral: true,
        ..Settings::default()
    };
    assert!(ephemeral.ui_is_read_only());

    // A missing config dir records a load error but leaves `read_only`
    // false; the UI must still be read-only in that state.
    let load_error = Settings::load_from_optional_path(None);
    assert!(!load_error.read_only);
    assert!(load_error.load_error.is_some());
    assert!(load_error.ui_is_read_only());
    // Status-bar skip semantics are deliberately unchanged.
    assert!(!load_error.write_was_skipped());
}

#[test]
fn release_save_lock_preserves_a_foreign_lock() {
    let dir = scratch("lock-identity");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let lock = dir.join("settings.json.lock");

    fs::write(&lock, b"999999:1").unwrap();
    let error = Settings::release_save_lock(&lock, "1234:2").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(
        lock.exists(),
        "a foreign lock must never be deleted on release"
    );

    fs::write(&lock, b"1234:2").unwrap();
    Settings::release_save_lock(&lock, "1234:2").unwrap();
    assert!(!lock.exists(), "our own lock must be released");
    fs::remove_dir_all(&dir).unwrap();
}
