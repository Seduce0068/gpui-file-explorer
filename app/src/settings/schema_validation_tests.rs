// SPDX-License-Identifier: AGPL-3.0-or-later
//! Schema validation, unknown-key detection, and salvage tests.

use super::{
    schema_status, BookmarkLabel, SavedSearch, SchemaStatus, Settings, TabSession, ThemeChoice,
    ViewLayout, WindowSession, MAX_BOOKMARKS, MAX_BOOKMARK_LABELS, MAX_HISTORY_ENTRIES,
    MAX_PATH_BYTES, MAX_QUERY_BYTES, MAX_RECENT_DIRS, MAX_RECENT_SEARCHES, MAX_SAVED_SEARCHES,
    MAX_SETTINGS_BYTES, MAX_TABS, MAX_WINDOW_SESSIONS, SCHEMA_VERSION,
};
use crate::model::{SortDir, SortKey, SortSpec};
use gpui_kit::component::ThemeMode;
use std::fs;
use std::path::{Path, PathBuf};

fn scratch(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("gpui-fe-schema-{tag}-{}", std::process::id()))
}

fn setup(tag: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(tag);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    (dir, path)
}

fn backup_names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("broken"))
        .collect()
}

#[test]
fn schema_status_recognizes_supported_and_future_versions() {
    assert_eq!(schema_status(0), SchemaStatus::Supported);
    assert_eq!(schema_status(SCHEMA_VERSION), SchemaStatus::Supported);
    assert_eq!(
        schema_status(SCHEMA_VERSION + 1),
        SchemaStatus::Future(SCHEMA_VERSION + 1)
    );
}

#[test]
fn oversized_settings_file_is_backed_up_and_defaults_are_used() {
    let (dir, path) = setup("oversized");
    let padding = "x".repeat(MAX_SETTINGS_BYTES as usize + 1);
    fs::write(
        &path,
        format!(r#"{{"version":1,"show_hidden":true,"padding":"{padding}"}}"#),
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    assert!(loaded.settings_reset_notice.is_some());
    assert!(!loaded.read_only && loaded.load_error.is_none());
    let mut comparable = loaded;
    comparable.settings_reset_notice = None;
    assert_eq!(comparable, Settings::default());
    assert!(!path.exists(), "oversized file must be moved aside");
    assert_eq!(backup_names(&dir).len(), 1);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn large_but_legal_settings_roundtrip_without_backup() {
    let (dir, path) = setup("large-legal");
    // Maximum legal volume: 8 windows x 32 tabs x 200 history paths per
    // tab. With ~90-byte paths this is ~5 MB once JSON-escaped: bigger
    // than the old 256 KiB limit, but still below MAX_SETTINGS_BYTES.
    let suffix = "x".repeat(60);
    let windows: Vec<_> = (0..MAX_WINDOW_SESSIONS)
        .map(|w| {
            let tabs: Vec<_> = (0..MAX_TABS)
                .map(|t| {
                    let back: Vec<_> = (0..MAX_HISTORY_ENTRIES)
                        .map(|h| format!("/tmp/gpui-fe-large/w{w}/t{t}/h{h}/{suffix}"))
                        .collect();
                    serde_json::json!({
                        "cwd": format!("/tmp/gpui-fe-large/w{w}/t{t}/{suffix}"),
                        "back": back,
                        "forward": [],
                    })
                })
                .collect();
            serde_json::json!({"tabs": tabs, "active_tab": 0})
        })
        .collect();
    let raw = serde_json::json!({"version": SCHEMA_VERSION, "windows": windows}).to_string();
    assert!(raw.len() > 256 * 1024, "file is only {} bytes", raw.len());
    assert!((raw.len() as u64) < MAX_SETTINGS_BYTES);
    fs::write(&path, &raw).unwrap();

    let loaded = Settings::load_from(&path);
    assert!(!loaded.read_only, "legal data must not be read-only");
    assert!(loaded.load_error.is_none());
    assert!(
        backup_names(&dir).is_empty(),
        "a legal full-size file must never be backed up"
    );
    assert_eq!(loaded.windows.len(), MAX_WINDOW_SESSIONS);
    for window in &loaded.windows {
        assert_eq!(window.tabs.len(), MAX_TABS);
        for tab in &window.tabs {
            assert_eq!(tab.back.len(), MAX_HISTORY_ENTRIES);
        }
    }

    let saved = dir.join("saved.json");
    loaded.save_to(&saved).unwrap();
    let reloaded = Settings::load_from(&saved);
    assert!(!reloaded.read_only);
    assert_eq!(reloaded, loaded, "a legal full-size file must round-trip");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn invalid_utf8_settings_file_is_backed_up() {
    let (dir, path) = setup("invalid-utf8");
    fs::write(&path, [b'{', b'"', 0xff, b'"', b':', b'1', b'}']).unwrap();
    let loaded = Settings::load_from(&path);
    assert!(loaded.settings_reset_notice.is_some());
    assert!(!loaded.read_only && loaded.load_error.is_none());
    let mut comparable = loaded;
    comparable.settings_reset_notice = None;
    assert_eq!(comparable, Settings::default());
    assert!(!path.exists(), "corrupt file must be moved aside");
    assert_eq!(backup_names(&dir).len(), 1);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn over_cap_persisted_arrays_are_kept_on_load() {
    let (dir, path) = setup("array-caps");
    let json = serde_json::json!({
        "version": 1,
        "recent_dirs": (0..MAX_RECENT_DIRS + 5)
            .map(|index| format!("/recent-{index}"))
            .collect::<Vec<_>>(),
        "bookmarks": (0..MAX_BOOKMARKS + 5)
            .map(|index| format!("/bookmark-{index}"))
            .collect::<Vec<_>>(),
        "recent_searches": (0..MAX_RECENT_SEARCHES + 5)
            .map(|index| format!("query-{index}"))
            .collect::<Vec<_>>(),
        "tabs": (0..MAX_TABS + 5)
            .map(|index| format!("/tab-{index}"))
            .collect::<Vec<_>>(),
    });
    fs::write(&path, json.to_string()).unwrap();
    let loaded = Settings::load_from(&path);
    // AV02: every list follows the tabs rule — a load-time cap would be
    // written back by the startup save and silently destroy the tail.
    assert_eq!(loaded.recent_dirs.len(), MAX_RECENT_DIRS + 5);
    assert_eq!(loaded.bookmarks.len(), MAX_BOOKMARKS + 5);
    assert_eq!(loaded.recent_searches.len(), MAX_RECENT_SEARCHES + 5);
    assert_eq!(loaded.tabs.len(), MAX_TABS + 5);
    assert_eq!(loaded.active_tab, 0);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn over_cap_lists_and_windows_survive_a_save_load_roundtrip() {
    // AV02 regression: nine windows and one entry past every list cap must
    // come back unchanged — the old load-time truncate lost them on the
    // very first startup save.
    let (dir, path) = setup("over-cap-roundtrip");
    let raw = serde_json::json!({
        "version": SCHEMA_VERSION,
        "recent_dirs": (0..MAX_RECENT_DIRS + 1)
            .map(|index| format!("/recent-{index}"))
            .collect::<Vec<_>>(),
        "bookmarks": (0..MAX_BOOKMARKS + 1)
            .map(|index| format!("/bookmark-{index}"))
            .collect::<Vec<_>>(),
        "recent_searches": (0..MAX_RECENT_SEARCHES + 1)
            .map(|index| format!("query-{index}"))
            .collect::<Vec<_>>(),
        "windows": (0..MAX_WINDOW_SESSIONS + 1)
            .map(|index| {
                serde_json::json!({
                    "bounds": { "x": 80.0, "y": 60.0, "width": 900.0,
                                "height": 600.0, "mode": "windowed" },
                    "tabs": [{ "cwd": format!("/win-{index}"), "back": [], "forward": [] }],
                    "active_tab": 0,
                })
            })
            .collect::<Vec<_>>(),
    })
    .to_string();
    fs::write(&path, &raw).unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded.windows.len(), MAX_WINDOW_SESSIONS + 1);
    assert_eq!(loaded.recent_dirs.len(), MAX_RECENT_DIRS + 1);
    assert_eq!(loaded.bookmarks.len(), MAX_BOOKMARKS + 1);
    assert_eq!(loaded.recent_searches.len(), MAX_RECENT_SEARCHES + 1);

    let saved = dir.join("saved.json");
    loaded.save_to(&saved).unwrap();
    let reloaded = Settings::load_from(&saved);
    assert_eq!(
        reloaded, loaded,
        "round-trip must not drop over-cap entries"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dedupe_precedes_truncation_for_every_bounded_list() {
    let mut settings = Settings {
        recent_dirs: vec![PathBuf::from("/a"); MAX_RECENT_DIRS],
        recent_searches: vec!["dup".to_string(); MAX_RECENT_SEARCHES],
        saved_searches: vec![SavedSearch::new("dup", "q").unwrap(); MAX_SAVED_SEARCHES],
        bookmarks: vec![PathBuf::from("/l"), PathBuf::from("/m")],
        bookmark_labels: vec![
            BookmarkLabel::new(Path::new("/l"), "dup").unwrap();
            MAX_BOOKMARK_LABELS
        ],
        ..Settings::default()
    };
    settings.recent_dirs.push(PathBuf::from("/b"));
    settings.recent_searches.push("unique".to_string());
    settings
        .saved_searches
        .push(SavedSearch::new("unique", "q").unwrap());
    settings
        .bookmark_labels
        .push(BookmarkLabel::new(Path::new("/m"), "unique").unwrap());

    settings.validate();

    assert_eq!(
        settings.recent_dirs,
        vec![PathBuf::from("/a"), PathBuf::from("/b")]
    );
    assert_eq!(
        settings.recent_searches,
        vec!["dup".to_string(), "unique".to_string()]
    );
    assert_eq!(settings.saved_searches.len(), 2);
    assert_eq!(settings.saved_searches[1].name, "unique");
    assert_eq!(settings.bookmark_labels.len(), 2);
    assert_eq!(settings.bookmark_label(Path::new("/m")), Some("unique"));
}

#[test]
fn active_tab_is_clamped_to_restored_tabs() {
    let (dir, path) = setup("active-tab");
    fs::write(
        &path,
        br#"{"version":1,"tabs":["/a","/b"],"active_tab":999}"#,
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded.tabs.len(), 2);
    assert_eq!(loaded.active_tab, 1);

    fs::write(&path, br#"{"version":1,"tabs":[],"active_tab":7}"#).unwrap();
    let loaded = Settings::load_from(&path);
    assert!(loaded.tabs.is_empty());
    assert_eq!(loaded.active_tab, 0);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn mistyped_field_discards_only_that_field_and_keeps_the_rest() {
    // AV03: one wrong-typed field used to back up the entire file, taking
    // bookmarks and every other preference with it. Now only the broken
    // field falls back and the rest survives in memory and on disk.
    for (tag, text, bad_key, expect_hidden) in [
        (
            "version-string",
            r#"{"version":"1","show_hidden":true,"bookmarks":["/home/testuser"]}"#,
            "version",
            true,
        ),
        (
            "version-float",
            r#"{"version":1.5,"show_hidden":true,"bookmarks":["/home/testuser"]}"#,
            "version",
            true,
        ),
        (
            "bool-string",
            r#"{"version":1,"show_hidden":"yes","bookmarks":["/home/testuser"]}"#,
            "show_hidden",
            false,
        ),
        (
            "negative-tab",
            r#"{"version":1,"active_tab":-1,"show_hidden":true,"bookmarks":["/home/testuser"]}"#,
            "active_tab",
            true,
        ),
    ] {
        let (dir, path) = setup(tag);
        fs::write(&path, text).unwrap();
        let loaded = Settings::load_from(&path);
        assert!(path.exists(), "{text} must not be backed up");
        assert!(
            backup_names(&dir).is_empty(),
            "{text} must not be backed up"
        );
        assert!(!loaded.read_only && loaded.load_error.is_none(), "{text}");
        assert!(
            loaded
                .settings_reset_notice
                .as_deref()
                .is_some_and(|notice| notice.contains(bad_key)),
            "{text}: notice must name the discarded field"
        );
        assert_eq!(loaded.version, SCHEMA_VERSION);
        assert_eq!(
            loaded.show_hidden, expect_hidden,
            "{text}: the other bool must survive"
        );
        assert_eq!(
            loaded.bookmarks,
            vec![PathBuf::from("/home/testuser")],
            "{text}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn mistyped_enum_values_stay_writable_and_keep_other_fields() {
    // BB08: a wrong JSON type is discarded by `salvage_settings`, not an
    // unknown enum name. Flagging these loads read-only would permanently
    // disable Save on a file the loader can otherwise repair.
    for (tag, text, dropped) in [
        (
            "view-number",
            r#"{"version":1,"view":5,"show_hidden":true,"bookmarks":["/home/testuser"],"theme":"light"}"#,
            "view",
        ),
        (
            "sort-key-number",
            r#"{"version":1,"sort":{"key":42,"dir":"desc","dirs_first":false},"show_hidden":true,"bookmarks":["/home/testuser"],"theme":"light"}"#,
            "sort",
        ),
    ] {
        let (dir, path) = setup(tag);
        fs::write(&path, text).unwrap();
        let loaded = Settings::load_from(&path);
        assert!(
            path.exists() && backup_names(&dir).is_empty(),
            "{text} must not be backed up"
        );
        assert!(!loaded.read_only && loaded.load_error.is_none(), "{text}");
        assert!(
            loaded
                .settings_reset_notice
                .as_deref()
                .is_some_and(|notice| notice.contains(dropped)),
            "{text}: notice must name the discarded field"
        );
        assert!(loaded.show_hidden, "{text}: unrelated bool must survive");
        assert_eq!(
            loaded.bookmarks,
            vec![PathBuf::from("/home/testuser")],
            "{text}"
        );
        assert_eq!(
            loaded.theme,
            ThemeMode::Light,
            "{text}: valid enum must survive"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn future_version_is_kept_read_only_and_never_rewritten() {
    let (dir, path) = setup("future-version");
    let original = br#"{"version":42,"view":"icons","show_hidden":true}"#;
    fs::write(&path, original).unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded.version, SCHEMA_VERSION);
    assert_eq!(loaded.view, ViewLayout::Icons);
    assert!(loaded.read_only);
    assert!(loaded
        .load_error
        .as_deref()
        .is_some_and(|reason| reason.contains("v42")));
    loaded.save_to(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn legacy_file_without_version_is_accepted_and_upgraded_on_save() {
    let (dir, path) = setup("legacy");
    fs::write(
        &path,
        br#"{"sort":{"key":"modified","dir":"desc","dirs_first":true},"show_hidden":true,"view":"icons"}"#,
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded.version, SCHEMA_VERSION);
    assert!(loaded.show_hidden);
    assert_eq!(loaded.view, ViewLayout::Icons);
    assert!(!loaded.read_only);

    let saved = dir.join("saved.json");
    loaded.save_to(&saved).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&saved).unwrap()).unwrap();
    assert_eq!(value["version"].as_u64(), Some(SCHEMA_VERSION as u64));
    assert_eq!(value["show_hidden"].as_bool(), Some(true));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_always_stamps_current_schema_version() {
    let (dir, path) = setup("stamp-version");
    let settings = Settings {
        version: SCHEMA_VERSION + 9,
        ..Settings::default()
    };
    settings.save_to(&path).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(value["version"].as_u64(), Some(SCHEMA_VERSION as u64));
    let reloaded = Settings::load_from(&path);
    assert!(!reloaded.read_only);
    assert_eq!(reloaded.version, SCHEMA_VERSION);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unusable_paths_and_queries_are_dropped_on_load() {
    let (dir, path) = setup("unusable-values");
    let long_path = "p".repeat(MAX_PATH_BYTES + 1);
    let long_query = "q".repeat(MAX_QUERY_BYTES + 1);
    let json = serde_json::json!({
        "version": 1,
        "last_dir": "",
        "recent_dirs": ["/ok", "", "bad\u{0}path", long_path],
        "bookmarks": ["/dup", "/dup", "/second"],
        "recent_searches": ["  ping  ", "", long_query, "dup", "dup"],
    });
    fs::write(&path, json.to_string()).unwrap();
    let loaded = Settings::load_from(&path);
    assert!(loaded.last_dir.is_none());
    assert_eq!(loaded.recent_dirs, vec![PathBuf::from("/ok")]);
    assert_eq!(
        loaded.bookmarks,
        vec![PathBuf::from("/dup"), PathBuf::from("/second")]
    );
    assert_eq!(
        loaded.recent_searches,
        vec!["ping".to_string(), "dup".to_string()]
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn non_utf8_paths_are_rejected_and_dropped_before_save() {
    use std::os::unix::ffi::OsStringExt;

    use super::sane_path;

    // A path whose bytes are not valid UTF-8 cannot be serialized by serde;
    // one such entry would break every later settings save.
    let bad = PathBuf::from(std::ffi::OsString::from_vec(vec![
        b'/', b't', b'm', b'p', b'/', 0xff,
    ]));
    assert!(!sane_path(&bad), "non-UTF-8 paths must be refused");
    assert!(
        !Settings::can_persist_path(&bad),
        "the public guard must agree with sane_path"
    );
    assert!(Settings::can_persist_path(Path::new("/tmp/valid")));
    let mut via_setters = Settings::default();
    via_setters.record_recent(&bad);
    assert!(via_setters.recent_dirs.is_empty());
    assert!(!via_setters.toggle_bookmark(&bad));
    assert!(via_setters.bookmarks.is_empty());

    let (dir, path) = setup("non-utf8-path");
    let mut settings = Settings {
        recent_dirs: vec![bad.clone(), PathBuf::from("/ok")],
        bookmarks: vec![bad.clone()],
        ..Settings::default()
    };
    settings.validate();
    assert!(!settings.recent_dirs.contains(&bad));
    assert!(!settings.bookmarks.contains(&bad));
    assert_eq!(settings.recent_dirs, vec![PathBuf::from("/ok")]);
    settings
        .save_to(&path)
        .expect("save must succeed once bad paths are dropped");
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn save_sanitizes_non_utf8_tab_paths_without_mutating_memory() {
    use std::os::unix::ffi::OsStringExt;

    use super::sane_path;

    // `TabSession::from_tab()` copies a live tab's cwd unchecked, so a
    // directory opened through the OS dialog can put this path in memory.
    let bad = PathBuf::from(std::ffi::OsString::from_vec(vec![
        b'/', b't', b'm', b'p', b'/', 0xff,
    ]));
    assert!(!sane_path(&bad));
    let good = PathBuf::from("/tmp/valid");

    let (dir, path) = setup("non-utf8-tab-cwd");
    let settings = Settings {
        last_dir: Some(bad.clone()),
        recent_dirs: vec![bad.clone(), good.clone()],
        bookmarks: vec![bad.clone(), good.clone()],
        bookmark_labels: vec![BookmarkLabel {
            path: bad.clone(),
            label: "bad".to_string(),
        }],
        tabs: vec![bad.clone()],
        windows: vec![WindowSession {
            tabs: vec![
                TabSession {
                    cwd: bad.clone(),
                    back: vec![bad.clone()],
                    forward: vec![bad.clone()],
                },
                TabSession {
                    cwd: good.clone(),
                    back: vec![bad.clone(), good.clone()],
                    forward: vec![bad.clone(), good.clone()],
                },
            ],
            ..WindowSession::default()
        }],
        ..Settings::default()
    };

    // Serde cannot encode 0xff: before save-time sanitization this failed
    // for every later save, including ones unrelated to the bad tab.
    settings.save_to(&path).expect("save must succeed");

    // Only the serialized snapshot is sanitized; in-memory state survives.
    assert_eq!(settings.last_dir.as_deref(), Some(bad.as_path()));
    assert!(settings.recent_dirs.contains(&bad));
    assert!(settings.bookmarks.contains(&bad));
    assert_eq!(settings.bookmark_labels[0].path, bad);
    assert_eq!(settings.tabs, vec![bad.clone()]);
    assert_eq!(settings.windows[0].tabs[0].cwd, bad);

    let loaded = Settings::load_from(&path);
    assert!(loaded.last_dir.is_none());
    assert_eq!(loaded.recent_dirs, vec![good.clone()]);
    assert_eq!(loaded.bookmarks, vec![good.clone()]);
    assert!(loaded.bookmark_labels.is_empty());
    assert!(loaded.tabs.is_empty());
    let tabs = &loaded.windows[0].tabs;
    assert_eq!(tabs.len(), 1, "the tab with a bad cwd must be dropped");
    assert_eq!(tabs[0].cwd, good);
    assert_eq!(tabs[0].back, vec![good.clone()]);
    assert_eq!(tabs[0].forward, vec![good.clone()]);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unknown_view_value_falls_back_and_keeps_the_file_read_only() {
    let (dir, path) = setup("unknown-view");
    fs::write(
        &path,
        serde_json::json!({
            "version": 1,
            "view": "list",
            "show_hidden": true,
            "theme": "light",
            "terminal_command": "konsole --title build",
            "bookmarks": ["/home/testuser"],
            "tabs": ["/a", "/a"],
        })
        .to_string(),
    )
    .unwrap();

    let loaded = Settings::load_from(&path);
    assert!(
        loaded.read_only,
        "an unknown enum must make the session read-only so the original survives"
    );
    assert!(loaded
        .load_error
        .is_some_and(|reason| reason.contains("設定")));
    assert!(path.exists(), "the original settings file must survive");
    assert_eq!(loaded.view, ViewLayout::Details);
    assert!(loaded.show_hidden);
    assert_eq!(loaded.theme, ThemeMode::Light);
    assert_eq!(loaded.terminal_command, "konsole --title build");
    assert_eq!(loaded.bookmarks, vec![PathBuf::from("/home/testuser")]);
    assert_eq!(loaded.tabs, vec![PathBuf::from("/a"); 2]);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unknown_window_mode_falls_back_and_keeps_the_file_read_only() {
    let (dir, path) = setup("unknown-window-mode");
    fs::write(
        &path,
        serde_json::json!({
            "version": 1,
            "view": "icons",
            "show_hidden": true,
            "windows": [{
                "tabs": [],
                "active_tab": 0,
                "bounds": {
                    "x": 0.0, "y": 0.0, "width": 800.0,
                    "height": 600.0, "mode": "minimized"
                }
            }]
        })
        .to_string(),
    )
    .unwrap();

    let loaded = Settings::load_from(&path);
    assert!(
        loaded.read_only,
        "unknown mode must keep the load read-only"
    );
    assert!(loaded.load_error.is_some());
    assert!(path.exists());
    assert_eq!(loaded.view, ViewLayout::Icons);
    assert!(loaded.show_hidden);
    assert_eq!(
        loaded
            .primary_window()
            .unwrap()
            .bounds
            .as_ref()
            .unwrap()
            .mode,
        super::WindowMode::Windowed
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unknown_sort_key_falls_back_and_keeps_the_file_read_only() {
    let (dir, path) = setup("unknown-sort-key");
    fs::write(
        &path,
        serde_json::json!({
            "version": 1,
            "sort": { "key": "date", "dir": "desc", "dirs_first": false },
            "show_hidden": true,
            "view": "icons",
            "bookmarks": ["/home/testuser"],
        })
        .to_string(),
    )
    .unwrap();

    let loaded = Settings::load_from(&path);
    assert!(
        loaded.read_only,
        "unknown sort key must keep the load read-only"
    );
    assert!(loaded.load_error.is_some());
    assert!(path.exists());
    assert_eq!(loaded.sort.key, SortKey::Name);
    // Sibling fields of the same struct, and unrelated settings, survive.
    assert_eq!(loaded.sort.dir, SortDir::Desc);
    assert!(!loaded.sort.dirs_first);
    assert_eq!(
        loaded.sort,
        SortSpec {
            key: SortKey::Name,
            dir: SortDir::Desc,
            dirs_first: false,
        }
    );
    assert!(loaded.show_hidden);
    assert_eq!(loaded.view, ViewLayout::Icons);
    assert_eq!(loaded.bookmarks, vec![PathBuf::from("/home/testuser")]);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn system_theme_is_accepted_without_read_only() {
    let (dir, path) = setup("system-theme");
    fs::write(
        &path,
        serde_json::json!({
            "version": 1,
            "theme": "system",
            "show_hidden": true,
            "view": "icons",
            "sort": { "key": "size", "dir": "asc", "dirs_first": true },
            "bookmarks": ["/home/testuser"],
        })
        .to_string(),
    )
    .unwrap();

    let loaded = Settings::load_from(&path);
    assert!(!loaded.read_only, "\"system\" is a valid theme choice");
    assert!(loaded.load_error.is_none());
    assert!(path.exists());
    assert_eq!(loaded.theme_choice, ThemeChoice::System);
    // ThemeMode cannot express "system"; the UI resolves the effective
    // mode with resolve_theme() from the observed window appearance.
    assert_eq!(loaded.theme, ThemeMode::Dark);
    assert!(loaded.show_hidden);
    assert_eq!(loaded.view, ViewLayout::Icons);
    assert_eq!(loaded.sort.key, SortKey::Size);
    assert_eq!(loaded.bookmarks, vec![PathBuf::from("/home/testuser")]);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unknown_theme_string_falls_back_and_keeps_the_file_read_only() {
    let (dir, path) = setup("unknown-theme-string");
    fs::write(
        &path,
        serde_json::json!({
            "version": 1,
            "theme": "sepia",
            "show_hidden": true,
            "view": "icons",
        })
        .to_string(),
    )
    .unwrap();

    let loaded = Settings::load_from(&path);
    assert!(
        loaded.read_only,
        "a genuinely unknown theme must keep the load read-only"
    );
    assert!(loaded.load_error.is_some());
    assert!(path.exists());
    assert_eq!(loaded.theme, ThemeMode::Dark);
    assert_eq!(loaded.theme_choice, ThemeChoice::Dark);
    assert!(loaded.show_hidden);
    assert_eq!(loaded.view, ViewLayout::Icons);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unknown_theme_choice_string_falls_back_and_keeps_the_file_read_only() {
    let (dir, path) = setup("unknown-theme-choice");
    fs::write(
        &path,
        serde_json::json!({
            "version": 1,
            "theme_choice": "highcontrast",
            "show_hidden": true,
            "view": "icons",
        })
        .to_string(),
    )
    .unwrap();

    let loaded = Settings::load_from(&path);
    assert!(
        loaded.read_only,
        "an unknown preference must keep the load read-only"
    );
    assert!(loaded.load_error.is_some());
    assert_eq!(loaded.theme_choice, ThemeChoice::Dark);
    assert!(loaded.show_hidden);
    assert_eq!(loaded.view, ViewLayout::Icons);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn unknown_enum_roundtrip_never_overwrites_the_original_file() {
    let (dir, path) = setup("unknown-enum-roundtrip");
    let original = serde_json::json!({
        "version": 1,
        "view": "list",
        "theme": "system",
        "sort": { "key": "date", "dir": "sideways", "dirs_first": true },
        "show_hidden": true,
        "windows": [{
            "bounds": {
                "x": 0.0, "y": 0.0, "width": 800.0, "height": 600.0,
                "mode": "minimized"
            },
            "tabs": [],
            "active_tab": 0
        }]
    })
    .to_string();
    fs::write(&path, &original).unwrap();

    let loaded = Settings::load_from(&path);
    assert!(
        loaded.read_only,
        "unknown enums must keep the load read-only"
    );
    assert!(loaded.load_error.is_some());
    // Fallbacks apply in memory so the app can still start.
    assert_eq!(loaded.view, ViewLayout::Details);
    assert_eq!(loaded.theme, ThemeMode::Dark);
    assert_eq!(
        loaded.theme_choice,
        ThemeChoice::System,
        "\"system\" is known, but the other unknown enums still force read-only"
    );
    assert_eq!(loaded.sort.key, SortKey::Name);
    assert_eq!(loaded.sort.dir, SortDir::Asc);
    assert_eq!(
        loaded
            .primary_window()
            .unwrap()
            .bounds
            .as_ref()
            .unwrap()
            .mode,
        super::WindowMode::Windowed
    );

    // save() is a no-op in read-only mode: the exact original bytes,
    // including every unknown enum string, must survive untouched.
    loaded.save_to(&path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);

    // Reloading still sees the unknown values instead of the fallbacks
    // having been persisted over them.
    let reloaded = Settings::load_from(&path);
    assert!(reloaded.read_only);
    assert!(reloaded.load_error.is_some());
    assert_eq!(reloaded.view, ViewLayout::Details);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn parallel_loads_keep_read_only_scoped_to_each_file() {
    // R2-SIGNAL regression: the old process-global AtomicBool let one
    // load's note be consumed by another load's take, so a clean file
    // could become read-only (or an unknown one lose the flag). Every
    // thread writes its own file and must observe only its own input.
    use std::sync::{Arc, Barrier, Mutex};

    const LOADERS: usize = 32;
    for round in 0..4 {
        let barrier = Arc::new(Barrier::new(LOADERS));
        let mismatches: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for index in 0..LOADERS {
                let barrier = Arc::clone(&barrier);
                let mismatches = Arc::clone(&mismatches);
                scope.spawn(move || {
                    let expect_unknown = index % 2 == 0;
                    let (dir, path) = setup(&format!("parallel-{round}-{index}"));
                    let mut doc = serde_json::json!({
                        "version": 1,
                        "view": "details",
                        "theme": "dark",
                        "sort": { "key": "name", "dir": "asc", "dirs_first": true },
                        "show_hidden": true,
                        "bookmarks": ["/home/testuser"],
                    });
                    if expect_unknown {
                        doc["view"] = serde_json::json!("list");
                        doc["sort"]["key"] = serde_json::json!("date");
                    }
                    fs::write(&path, doc.to_string()).unwrap();
                    barrier.wait();
                    let loaded = Settings::load_from(&path);
                    if loaded.read_only != expect_unknown {
                        mismatches.lock().unwrap().push(format!(
                            "round {round} loader {index}: expected read_only={expect_unknown}, got {}",
                            loaded.read_only
                        ));
                    }
                    fs::remove_dir_all(&dir).unwrap();
                });
            }
        });
        let mismatches = mismatches.lock().unwrap();
        assert!(
            mismatches.is_empty(),
            "read_only leaked across concurrent loads: {mismatches:?}"
        );
    }
}
