// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn lock_staleness_requires_readable_metadata() {
    let dir = scratch("lock-staleness");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let lock = dir.join("settings.json.lock");
    fs::write(&lock, b"in-use").unwrap();
    assert!(!Settings::lock_is_stale(&lock));

    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert!(Settings::lock_is_stale(&lock));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn lock_heartbeat_keeps_a_long_save_fresh_and_stops_cleanly() {
    let dir = scratch("lock-heartbeat");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let lock = dir.join("settings.json.lock");
    let token = "4242:nonce";
    fs::write(&lock, token).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert!(Settings::lock_is_stale(&lock));

    let heartbeat = super::super::LockHeartbeat::with_interval(
        lock.clone(),
        token.to_string(),
        std::time::Duration::from_millis(20),
    );
    assert!(
        poll_until(Duration::from_secs(2), || !Settings::lock_is_stale(&lock)),
        "the heartbeat must keep an in-progress save's lock fresh"
    );
    heartbeat.stop();

    // Once stopped, no further refresh happens.
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(old)
        .unwrap();
    // Observe for longer than the 20ms heartbeat interval: the lock must
    // stay stale at every sample now that the heartbeat has been stopped.
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_millis(120) {
        assert!(
            Settings::lock_is_stale(&lock),
            "the heartbeat must stop on request"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    // A foreign token is never refreshed, even while a heartbeat runs.
    fs::write(&lock, b"foreign").unwrap();
    let heartbeat = super::super::LockHeartbeat::with_interval(
        lock.clone(),
        token.to_string(),
        std::time::Duration::from_millis(20),
    );
    fs::File::options()
        .write(true)
        .open(&lock)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_millis(120) {
        assert!(
            Settings::lock_is_stale(&lock),
            "a lock that no longer carries our token must be left alone"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    heartbeat.stop();
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn detect_unknown_persisted_enum_checks_every_persisted_enum_site() {
    // Absent fields and malformed container shapes are skipped (the field
    // deserializers own those errors); a present but unrecognized enum name
    // is what the detector must catch.
    let known = [
        serde_json::json!({}),
        serde_json::json!({"sort": "not-an-object"}),
        serde_json::json!({"sort": {"key": "name", "dir": "asc"}}),
        serde_json::json!({"view": "details"}),
        serde_json::json!({"theme": "system", "theme_choice": "dark"}),
        serde_json::json!({"windows": "not-an-array"}),
        serde_json::json!({"windows": [{"tabs": []}]}),
        serde_json::json!({"column_prefs": {"visible": ["name", "size"]}}),
        serde_json::json!({"column_prefs": {"widths": {"name": 120}}}),
        serde_json::json!({"column_prefs": {"widths": "not-an-object"}}),
    ];
    for raw in known {
        assert!(
            !detect_unknown_persisted_enum(&raw),
            "unexpected unknown-enum signal for {raw}"
        );
    }

    let unknown = [
        serde_json::json!({"sort": {"key": "future"}}),
        serde_json::json!({"sort": {"dir": "future"}}),
        serde_json::json!({"view": "list"}),
        serde_json::json!({"theme": "neon"}),
        serde_json::json!({"theme_choice": "neon"}),
        serde_json::json!({"windows": [{"bounds": {"mode": "minimized"}}]}),
        serde_json::json!({"column_prefs": {"visible": [7]}}),
        serde_json::json!({"column_prefs": {"visible": ["future"]}}),
        serde_json::json!({"column_prefs": {"widths": {"future": 80}}}),
    ];
    for raw in unknown {
        assert!(
            detect_unknown_persisted_enum(&raw),
            "missed unknown enum in {raw}"
        );
    }
}

#[test]
fn detect_unknown_persisted_enum_scans_every_window_bounds_mode() {
    let all_known = serde_json::json!({
        "windows": [
            {"bounds": {"mode": "windowed"}},
            {"bounds": {"mode": "maximized"}},
            {"bounds": {"mode": "fullscreen"}}
        ]
    });
    assert!(!detect_unknown_persisted_enum(&all_known));

    // "minimized" is not a known mode and sits last: an early return after
    // the first window would miss it.
    let mixed = serde_json::json!({
        "windows": [
            {"bounds": {"mode": "windowed"}},
            {"bounds": {"mode": "minimized"}}
        ]
    });
    assert!(detect_unknown_persisted_enum(&mixed));
}

#[test]
fn salvage_settings_has_a_type_check_for_every_persisted_field() {
    let default = persisted_default_json();
    let fields = default
        .as_object()
        .expect("Settings serializes to a JSON object");
    assert_eq!(fields.len(), 20, "unexpected set of persisted fields");

    // Replace every persisted field with a value of the wrong JSON type:
    // strings become numbers, null becomes a bool, everything else becomes
    // a string. Each is rejected by its own serde type. A field added to
    // `Settings` without a matching arm in `salvage_settings` falls through
    // to `_ => true`, survives mistyped, and re-fails `from_value` at load
    // time — backing up the whole file and losing every unrelated setting
    // (AV03/BB02). This assertion keeps the salvage table and the struct in
    // lockstep without a second hand-maintained key list in production.
    let wrong_type = |value: &serde_json::Value| match value {
        serde_json::Value::String(_) => serde_json::json!(5),
        serde_json::Value::Null => serde_json::json!(true),
        _ => serde_json::json!("wrong-type-probe"),
    };
    let mistyped: serde_json::Map<String, serde_json::Value> = fields
        .iter()
        .map(|(key, value)| (key.clone(), wrong_type(value)))
        .collect();
    let SalvageResult { kept, dropped, .. } =
        salvage_settings(&serde_json::Value::Object(mistyped));

    for key in fields.keys() {
        assert!(
            dropped.iter().any(|name| name == key),
            "{key} has no explicit type check in salvage_settings"
        );
        assert!(!kept.contains_key(key), "mistyped {key} was kept");
    }
}

#[test]
fn salvage_settings_keeps_valid_defaults_and_unknown_enum_strings() {
    let default = persisted_default_json();
    let SalvageResult { kept, dropped, .. } = salvage_settings(&default);
    assert!(
        dropped.is_empty(),
        "every shipped default must survive salvage: {dropped:?}"
    );
    assert_eq!(
        kept,
        default
            .as_object()
            .expect("Settings serializes to a JSON object")
            .clone()
    );

    // BC19/BC22: an unknown enum name is a valid string for salvage — the
    // read-only signal comes from the raw cross-check, so salvage must not
    // erase a value a newer build may still understand.
    let mut raw = default;
    raw["view"] = serde_json::json!("__future_enum_value__");
    raw["sort"]["key"] = serde_json::json!("__future_enum_value__");
    raw["column_prefs"]["widths"]["__future_key__"] = serde_json::json!(80);
    raw["terminal_command"] = serde_json::json!("__future_enum_value__");
    let SalvageResult { kept, dropped, .. } = salvage_settings(&raw);
    assert!(dropped.is_empty(), "unknown enum names are not type errors");
    assert_eq!(kept["view"], raw["view"]);
    assert_eq!(kept["sort"], raw["sort"]);
    assert_eq!(kept["column_prefs"], raw["column_prefs"]);
    assert_eq!(kept["terminal_command"], raw["terminal_command"]);
    assert!(
        detect_unknown_persisted_enum(&serde_json::Value::Object(kept)),
        "salvage must not hide the unknown enum from the read-only check"
    );

    // BC18: a genuinely mistyped sibling is dropped without taking the
    // preserved enum string with it.
    raw["show_hidden"] = serde_json::json!("not-a-bool");
    let SalvageResult { kept, dropped, .. } = salvage_settings(&raw);
    assert_eq!(dropped, vec!["show_hidden"]);
    assert_eq!(kept["view"], raw["view"]);
}

#[test]
fn salvage_keeps_sibling_windows_tabs_and_history_when_one_element_is_mistyped() {
    // BF03: a single bad array element must not cost its valid siblings —
    // or the entire `windows` field.
    let raw = serde_json::json!({
        "windows": [
            {
                "bounds": 5,
                "tabs": [
                    { "cwd": "/tmp/bad", "back": ["/tmp/ok", 7], "forward": [3] },
                    { "cwd": "/tmp/good", "back": [], "forward": [] },
                    9,
                ],
                "active_tab": "not-usize",
            },
            { "tabs": [{ "cwd": "/home/testuser", "back": [], "forward": [] }] },
            "not-a-window",
        ],
        "saved_searches": [{ "name": "ok", "query": "TODO" }, "not-a-search"],
        "bookmark_labels": [
            { "path": "/home/testuser", "label": "home" },
            { "path": 7, "label": "broken" },
        ],
        "bookmarks": ["/home/testuser", 42, "/tmp"],
    });
    let SalvageResult {
        kept,
        dropped,
        nested_dropped,
    } = salvage_settings(&raw);
    assert!(
        dropped.is_empty(),
        "no whole field should be lost: {dropped:?}"
    );
    assert!(nested_dropped.iter().any(|p| p == "windows[0].bounds"));
    assert!(nested_dropped
        .iter()
        .any(|p| p == "windows[0].tabs[0].back[1]"));
    assert!(nested_dropped.iter().any(|p| p == "windows[2]"));
    let settings: Settings =
        serde_json::from_value(serde_json::Value::Object(kept)).expect("salvaged settings");
    assert_eq!(
        settings.windows.len(),
        2,
        "the valid second window must survive"
    );
    assert_eq!(
        settings.windows[0].tabs.len(),
        2,
        "only the mistyped tab should be dropped"
    );
    assert_eq!(settings.windows[0].tabs[0].cwd, PathBuf::from("/tmp/bad"));
    assert_eq!(
        settings.windows[0].tabs[0].back,
        vec![PathBuf::from("/tmp/ok")]
    );
    assert!(settings.windows[0].tabs[0].forward.is_empty());
    assert_eq!(settings.windows[0].bounds, None);
    assert_eq!(
        settings.windows[1].tabs[0].cwd,
        PathBuf::from("/home/testuser")
    );
    assert_eq!(settings.saved_searches.len(), 1);
    assert_eq!(settings.bookmark_labels.len(), 1);
    assert_eq!(
        settings.bookmarks,
        vec![PathBuf::from("/home/testuser"), PathBuf::from("/tmp")]
    );
}

#[test]
fn salvage_keeps_literal_null_bounds_without_dropping_or_backing_up() {
    // R2/BG07: `bounds` is optional, so a literal `null` is a valid "no
    // saved geometry" value. Trigger salvage with one bad top-level field
    // while every nested value — including `bounds: null` — is valid: no
    // nested element may be reported dropped and no backup may be made.
    let raw = serde_json::json!({
        "version": SCHEMA_VERSION,
        "show_hidden": "not-a-bool",
        "windows": [
            {
                "bounds": null,
                "tabs": [{ "cwd": "/tmp/ok", "back": [], "forward": [] }],
                "active_tab": 0,
            },
        ],
    });
    let SalvageResult {
        kept,
        dropped,
        nested_dropped,
    } = salvage_settings(&raw);
    assert_eq!(dropped, vec!["show_hidden"]);
    assert!(
        nested_dropped.is_empty(),
        "bounds:null is valid, not a dropped nested field: {nested_dropped:?}"
    );
    assert!(
        kept["windows"][0]
            .get("bounds")
            .is_some_and(|v| v.is_null()),
        "the legitimate bounds:null must survive salvage"
    );

    // The load path must not preserve a backup when nothing nested was
    // discarded — backing up here would falsely claim user data was lost.
    let dir = scratch("null-bounds-no-backup");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    fs::write(&path, raw.to_string()).unwrap();
    let backup = Settings::backup_path_for(&path);
    let loaded = Settings::load_from_with_backup(&path, backup.clone());
    assert_eq!(loaded.windows.len(), 1);
    assert_eq!(loaded.windows[0].bounds, None);
    assert!(!loaded.read_only && loaded.load_error.is_none());
    assert!(
        !backup.exists(),
        "no backup may be created for a valid bounds:null"
    );
    assert!(
        loaded
            .settings_reset_notice
            .as_deref()
            .is_none_or(|notice| !notice.contains("退避")),
        "no evacuation notice for a valid bounds:null"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn salvaged_nested_user_data_keeps_valid_siblings_and_backs_up_original() {
    let dir = scratch("nested-salvage-backup");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    let original = serde_json::json!({
        "version": SCHEMA_VERSION,
        "show_hidden": true,
        "bookmarks": ["/home/testuser"],
        "windows": [
            {
                "tabs": [
                    { "cwd": "/tmp/bad", "back": ["/tmp/kept"], "forward": [] },
                    7,
                ],
                "active_tab": 0,
            },
            { "tabs": [{ "cwd": "/home/testuser", "back": [], "forward": [] }] },
        ],
    });
    fs::write(&path, original.to_string()).unwrap();
    let backup = Settings::backup_path_for(&path);
    let loaded = Settings::load_from_with_backup(&path, backup.clone());

    assert_eq!(loaded.windows.len(), 2, "both valid windows survive");
    assert_eq!(loaded.windows[0].tabs.len(), 1);
    assert_eq!(
        loaded.windows[0].tabs[0].back,
        vec![PathBuf::from("/tmp/kept")]
    );
    assert_eq!(
        loaded.windows[1].tabs[0].cwd,
        PathBuf::from("/home/testuser")
    );
    assert!(loaded.show_hidden);
    assert_eq!(loaded.bookmarks, vec![PathBuf::from("/home/testuser")]);
    assert!(!loaded.read_only && loaded.load_error.is_none());

    // The discarded session element is real user data: the original bytes
    // must stay recoverable under a .broken-* name.
    assert!(
        backup.exists(),
        "original must be preserved under .broken-*"
    );
    assert_eq!(fs::read_to_string(&backup).unwrap(), original.to_string());
    assert!(loaded
        .settings_reset_notice
        .as_deref()
        .is_some_and(|notice| notice.contains("broken")));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn detect_unknown_persisted_enum_registers_every_enum_field() {
    let default = persisted_default_json();
    assert!(
        !detect_unknown_persisted_enum(&default),
        "the defaults must not look like an unknown enum: {default}"
    );

    // A wrong JSON type is salvage's job, not an unknown enum name. It
    // must not flip the whole load to read-only and disable saving (BB08).
    let mut mistyped = default.clone();
    mistyped["view"] = serde_json::json!(5);
    mistyped["sort"]["key"] = serde_json::json!(42);
    assert!(
        !detect_unknown_persisted_enum(&mistyped),
        "mistyped enum values must be deferred to salvage: {mistyped}"
    );

    // BC05: the detector itself owns the site list. A probe planted at
    // every registered path must be caught; no inference from the default
    // value's JSON type can miss a nested or non-string enum this way.
    for site in ENUM_SITES {
        let mut raw = default.clone();
        (site.plant)(&mut raw);
        assert!(
            detect_unknown_persisted_enum(&raw),
            "enum site {} is not checked by the detector: {raw}",
            site.path
        );
    }

    // The old heuristic treated every other string default as an enum.
    // New free-form text (and terminal_command) must stay out of the list.
    let mut free_form = default;
    free_form["future_text_setting"] = serde_json::json!("hello world");
    free_form["terminal_command"] = serde_json::json!("__future_enum_value__");
    assert!(
        !detect_unknown_persisted_enum(&free_form),
        "free-form strings are not enum sites: {free_form}"
    );
    assert!(
        ENUM_SITES
            .iter()
            .all(|site| site.path != "terminal_command"),
        "terminal_command is free-form and must not be an enum site"
    );
}

#[test]
fn nested_sites_register_every_object_in_the_shipped_defaults() {
    // BC06: derive the expected sites from the *settings shape*, not from
    // NESTED_SITES itself. The registry-driven test above can only verify
    // sites that are already registered; a newly added nested struct would
    // silently lose its read-only guard. serde_json alone is enough to
    // walk the persisted shape — no reflection or custom derive needed.
    let default = persisted_default_json();
    let mut paths = Vec::new();
    nested_object_paths(&default, &mut Vec::new(), &mut paths);
    assert!(
        !paths.is_empty(),
        "shipped defaults must contain nested objects: {default}"
    );

    // `column_prefs.widths` is a dynamic column-key -> width map: its keys
    // are enum sites (`column_prefs.widths.<key>`), not nested struct keys.
    // It is the one object intentionally not registered as a NestedSite.
    const DYNAMIC_MAPS: &[&str] = &["column_prefs.widths."];

    for path in paths {
        assert!(
            NESTED_SITES.iter().any(|site| site.path == path)
                || DYNAMIC_MAPS.contains(&path.as_str()),
            "nested object {path} in the shipped defaults has no NESTED_SITES entry"
        );
    }
}

#[test]
fn detect_unknown_nested_keys_registers_every_nested_default_object() {
    let default = persisted_default_json();
    assert_eq!(
        detect_unknown_nested_keys(&default),
        None,
        "the defaults must not contain an unknown nested key: {default}"
    );

    // BC06: empty-by-default arrays need one representative element each
    // before a future key can be planted. The seeded shape must remain
    // clean, so the detector and its test agree on what "known" means.
    let mut seeded = default;
    for site in NESTED_SITES {
        (site.seed)(&mut seeded);
    }
    assert_eq!(
        detect_unknown_nested_keys(&seeded),
        None,
        "seeded representatives must use only known keys: {seeded}"
    );

    for site in NESTED_SITES {
        let mut raw = seeded.clone();
        (site.plant)(&mut raw, "__future_key__");
        let expected = format!(
            "{}__future_key__",
            site.path.replace("[]", "[0]").replace("<key>", "")
        );
        assert_eq!(
            detect_unknown_nested_keys(&raw),
            Some(expected.clone()),
            "nested object {} is not checked by the detector: {raw}",
            site.path
        );
    }
}
