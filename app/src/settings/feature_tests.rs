// SPDX-License-Identifier: AGPL-3.0-or-later
//! Window sessions, personalization, terminal command, keymap, and column prefs tests.

#[cfg(test)]
mod window_session_tests {
    use super::super::{
        Settings, TabSession, WindowBoundsState, WindowMode, WindowSession, MAX_HISTORY_ENTRIES,
        MAX_WINDOW_SESSIONS, MAX_WINDOW_SIZE_PX,
    };
    use crate::history::{History, HistorySnapshot};
    use crate::tabs::Tab;
    use std::path::PathBuf;

    fn p(value: &str) -> PathBuf {
        PathBuf::from(value)
    }

    fn frame() -> WindowBoundsState {
        WindowBoundsState {
            x: 80.0,
            y: 60.0,
            width: 1100.0,
            height: 700.0,
            mode: WindowMode::Windowed,
        }
    }

    #[test]
    fn window_bounds_roundtrip_and_reject_untrusted_values() {
        let saved = frame();
        let window_bounds = saved.as_window_bounds().expect("valid bounds");
        let gpu = window_bounds.get_bounds();
        assert_eq!(gpu.origin.x.as_f32(), 80.0);
        assert_eq!(gpu.origin.y.as_f32(), 60.0);
        assert_eq!(gpu.size.width.as_f32(), 1100.0);
        assert_eq!(gpu.size.height.as_f32(), 700.0);

        let mut bad = frame();
        bad.width = f32::NAN;
        assert!(bad.as_window_bounds().is_none());
        let mut bad = frame();
        bad.height = 10.0;
        assert!(bad.as_window_bounds().is_none());
        let mut bad = frame();
        bad.x = f32::INFINITY;
        assert!(bad.as_window_bounds().is_none());
        // AJ06: finite-but-out-of-range coordinates and oversized dimensions
        // must also be rejected (the cap branches of `is_valid`).
        let mut bad = frame();
        bad.x = 500_000.0;
        assert!(bad.as_window_bounds().is_none(), "x above the 100_000 cap");
        let mut bad = frame();
        bad.y = -500_000.0;
        assert!(bad.as_window_bounds().is_none(), "y below the -100_000 cap");
        let mut bad = frame();
        bad.width = MAX_WINDOW_SIZE_PX + 1.0;
        assert!(bad.as_window_bounds().is_none(), "width above the size cap");
        let mut bad = frame();
        bad.height = MAX_WINDOW_SIZE_PX + 1.0;
        assert!(
            bad.as_window_bounds().is_none(),
            "height above the size cap"
        );
    }

    #[test]
    fn window_session_survives_save_and_load() {
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-window-session-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");
        let mut settings = Settings::default();
        let primary = settings.primary_window_mut();
        primary.bounds = Some(frame());
        primary.tabs = vec![TabSession {
            cwd: p("/tmp"),
            back: vec![p("/home")],
            forward: vec![],
        }];
        primary.active_tab = 0;
        settings.save_to(&path).unwrap();

        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.primary_window(), settings.primary_window());
        // The primary window is created on demand and stays index 0.
        assert_eq!(loaded.primary_window().unwrap().bounds, Some(frame()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tab_session_restores_back_and_forward_order() {
        let mut history = History::new();
        history.visit(p("/a"), p("/b"));
        history.visit(p("/b"), p("/c"));
        history.visit(p("/c"), p("/d"));
        history.go_back(p("/d")); // at /c: back [/a, /b], forward [/d]
        let tab = Tab {
            cwd: p("/c"),
            history,
        };
        let session = TabSession::from_tab(&tab);
        assert_eq!(session.cwd, p("/c"));
        assert_eq!(session.back, vec![p("/a"), p("/b")]);
        assert_eq!(session.forward, vec![p("/d")]);

        let restored = session.to_history();
        let mut walker = restored.clone();
        let mut back = Vec::new();
        while let Some(path) = walker.go_back(p("/current")) {
            back.push(path);
        }
        back.reverse();
        assert_eq!(back, vec![p("/a"), p("/b")]);
        let mut walker = restored;
        let mut forward = Vec::new();
        while let Some(path) = walker.go_forward(p("/current")) {
            forward.push(path);
        }
        assert_eq!(forward, vec![p("/d")]);
    }

    #[test]
    fn tab_session_restores_multiple_forward_entries() {
        let mut history = History::new();
        history.visit(p("/a"), p("/b"));
        history.visit(p("/b"), p("/c"));
        history.go_back(p("/c"));
        history.go_back(p("/b")); // at /a: back [], forward [/b, /c] (next /b)
        let session = TabSession::from_tab(&Tab {
            cwd: p("/a"),
            history,
        });
        assert!(session.back.is_empty());
        assert_eq!(session.forward, vec![p("/b"), p("/c")]);

        let restored = session.to_history();
        let mut walker = restored.clone();
        let mut back = Vec::new();
        while let Some(path) = walker.go_back(p("/current")) {
            back.push(path);
        }
        assert!(back.is_empty(), "padding entries must not leak into back");
        let mut walker = restored;
        let mut forward = Vec::new();
        while let Some(path) = walker.go_forward(p("/current")) {
            forward.push(path);
        }
        assert_eq!(forward, vec![p("/b"), p("/c")]);
    }

    #[test]
    fn tab_roundtrips_through_session_preserving_cwd_back_and_forward() {
        let mut history = History::new();
        history.visit(p("/a"), p("/b"));
        history.visit(p("/b"), p("/c"));
        history.visit(p("/c"), p("/d"));
        history.go_back(p("/d")); // at /c: back [/a, /b], forward [/d]
        let tab = Tab {
            cwd: p("/c"),
            history: history.clone(),
        };

        let session = TabSession::from_tab(&tab);
        assert_eq!(session.cwd, p("/c"));
        assert_eq!(session.back, vec![p("/a"), p("/b")]);
        assert_eq!(session.forward, vec![p("/d")]);

        let restored = Tab {
            cwd: session.cwd.clone(),
            history: session.to_history(),
        };
        assert_eq!(restored.cwd, tab.cwd);
        assert_eq!(
            restored.history, tab.history,
            "back/forward stacks must survive the roundtrip byte-for-byte"
        );
        assert_eq!(TabSession::from_tab(&restored), session);
    }

    #[test]
    fn tab_roundtrip_preserves_multiple_forward_entries_and_empty_stacks() {
        let mut history = History::new();
        history.visit(p("/a"), p("/b"));
        history.visit(p("/b"), p("/c"));
        history.go_back(p("/c"));
        history.go_back(p("/b")); // at /a: back [], forward [/b, /c]
        let tab = Tab {
            cwd: p("/a"),
            history: history.clone(),
        };
        let session = TabSession::from_tab(&tab);
        assert!(session.back.is_empty());
        assert_eq!(session.forward, vec![p("/b"), p("/c")]);
        let restored = Tab {
            cwd: session.cwd.clone(),
            history: session.to_history(),
        };
        assert_eq!(restored.cwd, tab.cwd);
        assert_eq!(restored.history, tab.history);

        // A fresh tab has no stacks to lose.
        let empty = Tab {
            cwd: p("/tmp"),
            history: History::new(),
        };
        let session = TabSession::from_tab(&empty);
        assert!(session.back.is_empty());
        assert!(session.forward.is_empty());
        let restored = Tab {
            cwd: session.cwd.clone(),
            history: session.to_history(),
        };
        assert_eq!(restored.cwd, empty.cwd);
        assert_eq!(restored.history, History::new());
    }

    #[test]
    fn tab_session_json_shape_is_unchanged() {
        let session = TabSession {
            cwd: p("/c"),
            back: vec![p("/a"), p("/b")],
            forward: vec![p("/d")],
        };
        assert_eq!(
            serde_json::to_value(&session).unwrap(),
            serde_json::json!({"cwd": "/c", "back": ["/a", "/b"], "forward": ["/d"]})
        );
    }

    #[test]
    fn window_sessions_are_kept_over_cap_and_history_is_capped() {
        let mut settings = Settings::default();
        for index in 0..(MAX_WINDOW_SESSIONS + 3) {
            settings.windows.push(WindowSession {
                bounds: Some(WindowBoundsState {
                    x: index as f32,
                    y: 0.0,
                    width: 900.0,
                    height: 600.0,
                    mode: WindowMode::Windowed,
                }),
                tabs: vec![],
                active_tab: 7,
            });
        }
        settings.validate();
        // AV02: an existing ninth session is preserved; only new windows are
        // bounded by MAX_WINDOW_SESSIONS at runtime.
        assert_eq!(settings.windows.len(), MAX_WINDOW_SESSIONS + 3);
        assert_eq!(settings.primary_window().unwrap().active_tab, 0);

        let mut settings = Settings::default();
        settings.primary_window_mut().tabs = vec![TabSession {
            cwd: p("/tmp"),
            back: (0..MAX_HISTORY_ENTRIES + 20)
                .map(|index| p(&format!("/back-{index}")))
                .collect(),
            forward: (0..10)
                .map(|index| p(&format!("/forward-{index}")))
                .collect(),
        }];
        settings.validate();
        let tab = &settings.primary_window().unwrap().tabs[0];
        assert_eq!(tab.forward.len(), 10);
        assert_eq!(tab.back.len(), MAX_HISTORY_ENTRIES - 10);
    }

    #[test]
    fn validate_keeps_the_recent_back_tail_when_over_cap() {
        // U01: `back` is oldest-first. Truncating the front used to keep the
        // stale paths and drop exactly the recent ones the user wants to
        // revisit, while `History::restore` keeps the recent tail.
        let total = MAX_HISTORY_ENTRIES + 20;
        let forward_len = 10;
        let mut settings = Settings::default();
        settings.primary_window_mut().tabs = vec![TabSession {
            cwd: p("/tmp"),
            back: (0..total).map(|i| p(&format!("/back-{i}"))).collect(),
            forward: (0..forward_len)
                .map(|i| p(&format!("/forward-{i}")))
                .collect(),
        }];
        settings.validate();

        let tab = &settings.primary_window().unwrap().tabs[0];
        let keep = MAX_HISTORY_ENTRIES - forward_len;
        let expected_back: Vec<_> = (total - keep..total)
            .map(|i| p(&format!("/back-{i}")))
            .collect();
        assert_eq!(tab.back, expected_back, "the oldest back entries must go");
        let expected_forward: Vec<_> = (0..forward_len)
            .map(|i| p(&format!("/forward-{i}")))
            .collect();
        assert_eq!(
            tab.forward, expected_forward,
            "next-first forward is unchanged"
        );
    }

    #[test]
    fn tab_session_to_history_keeps_recent_tail_and_matches_restore() {
        // U01: the settings boundary and `History::restore` must keep the same
        // back entries when a persisted session exceeds the combined budget.
        let total = MAX_HISTORY_ENTRIES + 20;
        let forward_len = 7;
        let session = TabSession {
            cwd: p("/tmp"),
            back: (0..total).map(|i| p(&format!("/back-{i}"))).collect(),
            forward: (0..forward_len)
                .map(|i| p(&format!("/forward-{i}")))
                .collect(),
        };
        let keep = MAX_HISTORY_ENTRIES - forward_len;
        let expected_back: Vec<_> = (total - keep..total)
            .map(|i| p(&format!("/back-{i}")))
            .collect();

        let history = session.to_history();
        assert_eq!(history.snapshot().back, expected_back);

        let mut restored = History::new();
        restored.restore(HistorySnapshot {
            back: session.back.clone(),
            forward: session.forward.clone(),
        });
        assert_eq!(history, restored, "settings and restore must agree");
        assert_eq!(restored.snapshot().back, expected_back);
    }
}

#[cfg(test)]
mod personalization_settings_tests {
    use super::super::{
        BookmarkLabel, SavedSearch, Settings, MAX_BOOKMARK_LABELS, MAX_BOOKMARK_LABEL_BYTES,
        MAX_SAVED_SEARCHES, MAX_SAVED_SEARCH_NAME_BYTES, MAX_SAVED_SEARCH_QUERY_BYTES,
        SCHEMA_VERSION,
    };
    use std::fs;
    use std::path::{Path, PathBuf};

    fn scratch(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("gpui-fe-personal-{tag}-{}", std::process::id()))
    }

    fn setup(tag: &str) -> (PathBuf, PathBuf) {
        let dir = scratch(tag);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        (dir.clone(), dir.join("settings.json"))
    }

    #[test]
    fn saved_search_upsert_is_case_insensitive_bounded_and_validated() {
        let mut settings = Settings::default();
        assert!(settings.save_search("  TODO ", "  name:rs  "));
        assert_eq!(settings.saved_searches[0].name, "TODO");
        assert_eq!(settings.saved_searches[0].query, "name:rs");
        // Same name in another case replaces in place, keeping the position
        // and adopting the newly submitted spelling.
        assert!(settings.save_search("todo", "ext:rs"));
        settings.save_search("other", "x");
        assert_eq!(settings.saved_searches.len(), 2);
        assert_eq!(settings.saved_searches[0].name, "todo");
        assert_eq!(settings.saved_searches[0].query, "ext:rs");

        // Blank / NUL-bearing values are rejected without touching the list.
        assert!(!settings.save_search("  ", "q"));
        assert!(!settings.save_search("n", "   "));
        assert!(!settings.save_search("bad\0name", "q"));

        for index in 0..MAX_SAVED_SEARCHES {
            settings.save_search(&format!("s-{index}"), "q");
        }
        assert_eq!(settings.saved_searches.len(), MAX_SAVED_SEARCHES);
        assert!(!settings.save_search("one-too-many", "q"));
        // Replacing an existing entry still works at the cap.
        assert!(settings.save_search("s-0", "updated"));
        assert_eq!(settings.saved_search("S-0").unwrap().query, "updated");
    }

    #[test]
    fn saved_search_lookup_remove_and_file_roundtrip() {
        let (dir, path) = setup("saved-search-roundtrip");
        let mut settings = Settings::default();
        // Use a custom command so this test also exercises an explicit value:
        // commands are no longer normalized to "unset" on save, so any value
        // the user chose must round-trip verbatim.
        assert!(settings.set_terminal_command("custom-terminal"));
        settings.save_search("Todos", "TODO");
        assert_eq!(settings.saved_search("todos").unwrap().query, "TODO");
        assert!(settings.saved_search("missing").is_none());

        settings.save_to(&path).unwrap();
        let mut loaded = Settings::load_from(&path);
        assert_eq!(loaded, settings);
        assert!(loaded.saved_search("  TODOS ").is_some());
        assert!(loaded.remove_search("todos"));
        assert!(!loaded.remove_search("todos"));
        assert!(loaded.saved_searches.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bookmark_label_set_clear_lookup_and_bounded() {
        let mut settings = Settings::default();
        assert!(!settings.set_bookmark_label(Path::new(""), "home"));
        assert!(!settings.set_bookmark_label(Path::new("/a"), "   "));
        assert!(settings.set_bookmark_label(Path::new("/a"), " home "));
        assert_eq!(settings.bookmark_label(Path::new("/a")), Some("home"));
        // Re-labelling replaces the existing entry instead of appending.
        assert!(settings.set_bookmark_label(Path::new("/a"), "workspace"));
        assert_eq!(settings.bookmark_labels.len(), 1);
        assert_eq!(settings.bookmark_label(Path::new("/a")), Some("workspace"));
        // A blank label clears it and a second removal is a no-op.
        assert!(settings.set_bookmark_label(Path::new("/a"), "  "));
        assert!(settings.bookmark_label(Path::new("/a")).is_none());
        assert!(!settings.remove_bookmark_label(Path::new("/a")));

        for index in 0..MAX_BOOKMARK_LABELS {
            settings.set_bookmark_label(Path::new(&format!("/b-{index}")), "label");
        }
        assert_eq!(settings.bookmark_labels.len(), MAX_BOOKMARK_LABELS);
        assert!(!settings.set_bookmark_label(Path::new("/one-too-many"), "label"));
        assert!(settings.set_bookmark_label(Path::new("/b-0"), "updated"));
        assert_eq!(settings.bookmark_label(Path::new("/b-0")), Some("updated"));
    }

    #[test]
    fn validate_drops_labels_without_a_bookmark() {
        let mut settings = Settings::default();
        settings.toggle_bookmark(Path::new("/keep"));
        assert!(settings.set_bookmark_label(Path::new("/keep"), "kept"));
        // The low-level setter allows a path that is not bookmarked; validate
        // must prune that orphan label.
        assert!(settings.set_bookmark_label(Path::new("/orphan"), "stale"));
        assert_eq!(settings.bookmark_labels.len(), 2);

        settings.validate();

        assert_eq!(settings.bookmark_labels.len(), 1);
        assert_eq!(settings.bookmark_label(Path::new("/keep")), Some("kept"));
        assert!(settings.bookmark_label(Path::new("/orphan")).is_none());
    }

    #[test]
    fn legacy_file_without_personalization_fields_loads_empty_and_saves_new_shape() {
        let (dir, path) = setup("legacy-personalization");
        fs::write(
            &path,
            br#"{"version":1,"show_hidden":true,"recent_searches":["TODO"]}"#,
        )
        .unwrap();
        let loaded = Settings::load_from(&path);
        assert!(!loaded.read_only);
        assert_eq!(loaded.version, SCHEMA_VERSION);
        assert!(loaded.saved_searches.is_empty());
        assert!(loaded.bookmark_labels.is_empty());
        assert_eq!(loaded.recent_searches, vec!["TODO".to_string()]);

        let saved = dir.join("saved.json");
        loaded.save_to(&saved).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&saved).unwrap()).unwrap();
        assert_eq!(value["saved_searches"].as_array().unwrap().len(), 0);
        assert_eq!(value["bookmark_labels"].as_array().unwrap().len(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn personalization_lists_are_validated_on_load() {
        let (dir, path) = setup("personalization-validation");
        let oversized_label = "x".repeat(MAX_BOOKMARK_LABEL_BYTES + 1);
        let json = serde_json::json!({
            "version": 1,
            "saved_searches": [
                { "name": "dup", "query": "keep" },
                { "name": "DUP", "query": "duplicate" },
                { "name": "", "query": "blank" },
                { "name": "bad\u{0}name", "query": "nul" }
            ],
            "bookmarks": ["/a", "/b"],
            "bookmark_labels": [
                { "path": "/a", "label": "first" },
                { "path": "/a", "label": "duplicate" },
                { "path": "", "label": "empty-path" },
                { "path": "/b", "label": oversized_label },
                { "path": "/orphan", "label": "stale" }
            ]
        });
        fs::write(&path, json.to_string()).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.saved_searches.len(), 1);
        assert_eq!(loaded.saved_searches[0].query, "keep");
        assert_eq!(loaded.bookmark_labels.len(), 1);
        assert_eq!(loaded.bookmark_label(Path::new("/a")), Some("first"));
        assert!(loaded.bookmark_label(Path::new("/orphan")).is_none());
        fs::remove_dir_all(&dir).unwrap();

        // Caps are enforced by validate() for values built in memory too.
        let mut settings = Settings::default();
        for index in 0..(MAX_SAVED_SEARCHES + 5) {
            settings
                .saved_searches
                .push(SavedSearch::new(&format!("s-{index}"), "q").unwrap());
        }
        for index in 0..(MAX_BOOKMARK_LABELS + 5) {
            let path = PathBuf::from(format!("/p-{index}"));
            settings.bookmarks.push(path.clone());
            settings
                .bookmark_labels
                .push(BookmarkLabel::new(&path, "label").unwrap());
        }
        settings.validate();
        // AV02: the runtime caps these lists when adding new entries; a
        // validation call must not silently discard existing ones.
        assert_eq!(settings.saved_searches.len(), MAX_SAVED_SEARCHES + 5);
        assert_eq!(settings.bookmark_labels.len(), MAX_BOOKMARK_LABELS + 5);
    }

    #[test]
    fn whitespace_padded_personalization_survives_load() {
        // These values exceed their cap as raw bytes but fit once trimmed.
        // `is_valid()` checks the raw length, so `validate()` must normalize
        // before calling it or a hand-edited settings.json loses the entry.
        let (dir, path) = setup("padded-personalization");
        let name = "n".repeat(MAX_SAVED_SEARCH_NAME_BYTES - 1);
        let query = "q".repeat(MAX_SAVED_SEARCH_QUERY_BYTES - 1);
        let label = "l".repeat(MAX_BOOKMARK_LABEL_BYTES - 1);
        let padded_name = format!("  {name}  ");
        let padded_query = format!("  {query}  ");
        let padded_label = format!("  {label}  ");
        assert!(padded_name.len() > MAX_SAVED_SEARCH_NAME_BYTES);
        assert!(padded_query.len() > MAX_SAVED_SEARCH_QUERY_BYTES);
        assert!(padded_label.len() > MAX_BOOKMARK_LABEL_BYTES);
        let json = serde_json::json!({
            "version": SCHEMA_VERSION,
            "saved_searches": [{ "name": padded_name, "query": padded_query }],
            "bookmarks": ["/a"],
            "bookmark_labels": [{ "path": "/a", "label": padded_label }]
        });
        fs::write(&path, json.to_string()).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.saved_searches.len(), 1);
        assert_eq!(loaded.saved_searches[0].name, name);
        assert_eq!(loaded.saved_searches[0].query, query);
        assert_eq!(loaded.bookmark_label(Path::new("/a")), Some(label.as_str()));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn partial_personalization_entries_are_dropped_on_load() {
        let (dir, path) = setup("partial-personalization");
        fs::write(
            &path,
            br#"{"version":1,"saved_searches":[{"name":"x"}],"bookmark_labels":[{"path":"/a"}]}"#,
        )
        .unwrap();
        let loaded = Settings::load_from(&path);
        assert!(loaded.saved_searches.is_empty());
        assert!(loaded.bookmark_labels.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn future_schema_with_personalization_stays_read_only() {
        let (dir, path) = setup("future-personalization");
        let original = br#"{"version":42,"saved_searches":[{"name":"x","query":"q"}],"bookmarks":["/a"],"bookmark_labels":[{"path":"/a","label":"l"}]}"#;
        fs::write(&path, original).unwrap();
        let loaded = Settings::load_from(&path);
        assert!(loaded.read_only);
        assert_eq!(loaded.saved_searches.len(), 1);
        assert_eq!(loaded.bookmark_labels.len(), 1);
        loaded.save_to(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod terminal_command_tests {
    use super::super::{
        default_terminal_command, sane_terminal_command, Settings, MAX_TERMINAL_COMMAND_BYTES,
        SCHEMA_VERSION,
    };
    use std::fs;
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("gpui-fe-terminal-{tag}-{}", std::process::id()))
    }

    fn setup(tag: &str) -> (PathBuf, PathBuf) {
        let dir = scratch(tag);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        (dir, path)
    }

    #[test]
    fn default_is_linux_specific_and_shared_with_serde() {
        let default = default_terminal_command();
        if cfg!(target_os = "linux") {
            assert_eq!(default, "konsole");
            assert!(sane_terminal_command(&default));
        } else {
            assert!(default.is_empty(), "unsupported platforms start disabled");
        }
        assert_eq!(Settings::default().terminal_command, default);
    }

    #[test]
    fn empty_command_disables_and_survives_a_roundtrip() {
        let (dir, path) = setup("disabled");
        let mut settings = Settings::default();
        assert!(settings.set_terminal_command("   "));
        assert!(settings.terminal_command.is_empty());
        assert!(settings.terminal_command_argv().is_none());

        settings.save_to(&path).unwrap();
        let loaded = Settings::load_from(&path);
        assert!(loaded.terminal_command.is_empty());
        assert!(loaded.terminal_command_argv().is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn command_roundtrips_and_splits_into_argv_without_a_shell() {
        let (dir, path) = setup("argv");
        let mut settings = Settings::default();
        assert!(settings.set_terminal_command("  konsole --title build  "));
        assert_eq!(settings.terminal_command, "konsole --title build");
        assert_eq!(
            settings.terminal_command_argv(),
            Some(vec![
                "konsole".to_string(),
                "--title".to_string(),
                "build".to_string(),
            ])
        );

        settings.save_to(&path).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.terminal_command, "konsole --title build");
        assert_eq!(
            loaded.terminal_command_argv(),
            settings.terminal_command_argv()
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn invalid_commands_are_refused_by_setter_and_disabled_on_load() {
        let mut settings = Settings::default();
        let oversized = "x".repeat(MAX_TERMINAL_COMMAND_BYTES + 1);
        assert!(!settings.set_terminal_command(&oversized));
        assert!(!settings.set_terminal_command("konsole\0--title x"));
        assert!(!settings.set_terminal_command("konsole\nsh"));
        assert_eq!(settings.terminal_command, default_terminal_command());

        let (dir, path) = setup("invalid-load");
        for raw in [
            "bad\0cmd".to_string(),
            oversized,
            "   ".to_string(),
            "konsole\ttab".to_string(),
        ] {
            let json = serde_json::json!({ "version": 1, "terminal_command": raw });
            fs::write(&path, json.to_string()).unwrap();
            let loaded = Settings::load_from(&path);
            assert!(loaded.terminal_command.is_empty(), "accepted {raw:?}");
            assert!(loaded.terminal_command_argv().is_none());
            assert!(!loaded.read_only, "a bad field must not back up the file");
            assert!(path.exists());
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legacy_file_without_the_field_uses_the_portable_unset_value() {
        let (dir, path) = setup("legacy");
        fs::write(&path, br#"{"version":1,"show_hidden":true,"view":"icons"}"#).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.version, SCHEMA_VERSION);
        // A missing key loads as the portable empty "unset" value: no
        // OS-specific command is invented in memory or carried into the next
        // saved file. The platform default still exists in
        // Settings::default() for the dialog's prefill.
        assert!(loaded.terminal_command.is_empty());
        assert!(loaded.terminal_command_argv().is_none());
        assert_eq!(
            Settings::default().terminal_command,
            default_terminal_command()
        );
        assert!(!loaded.read_only);
        assert!(loaded.show_hidden);

        // Saving materializes the field with the portable empty value. The
        // settings dialog still previews the platform default when it is empty.
        let saved = dir.join("saved.json");
        loaded.save_to(&saved).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&saved).unwrap()).unwrap();
        assert_eq!(value["terminal_command"].as_str(), Some(""));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn explicit_platform_default_is_preserved_and_survives_a_roundtrip() {
        let (dir, path) = setup("explicit-default");
        let default = default_terminal_command();

        // An explicitly configured value equal to the platform default is a
        // real user choice: it must survive both validate() and save_to().
        fs::write(
            &path,
            serde_json::json!({"version": 1, "terminal_command": default}).to_string(),
        )
        .unwrap();
        let loaded = Settings::load_from(&path);
        if cfg!(target_os = "linux") {
            assert_eq!(loaded.terminal_command, default);
            assert_eq!(loaded.terminal_command_argv(), Some(vec![default.clone()]));
        } else {
            // On unsupported platforms the default is empty by definition.
            assert!(loaded.terminal_command.is_empty());
        }
        assert!(!loaded.read_only);
        assert!(path.exists());

        let saved = dir.join("saved.json");
        loaded.save_to(&saved).unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&saved).unwrap()).unwrap();
        assert_eq!(value["terminal_command"].as_str(), Some(default.as_str()));
        let reloaded = Settings::load_from(&saved);
        assert_eq!(reloaded.terminal_command, default);

        // An in-memory unset value still persists as "" (no OS-specific
        // command is invented on the save path).
        let unset_saved = dir.join("unset.json");
        let mut unset = Settings::default();
        assert!(unset.set_terminal_command(""));
        unset.save_to(&unset_saved).unwrap();
        let unset_value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&unset_saved).unwrap()).unwrap();
        assert_eq!(unset_value["terminal_command"].as_str(), Some(""));

        let custom = "custom-terminal --title build";
        let mut custom_settings = Settings::default();
        assert!(custom_settings.set_terminal_command(custom));
        let custom_saved = dir.join("custom.json");
        custom_settings.save_to(&custom_saved).unwrap();
        let custom_value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&custom_saved).unwrap()).unwrap();
        assert_eq!(custom_value["terminal_command"].as_str(), Some(custom));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mistyped_command_is_discarded_without_backing_up_the_file() {
        let (dir, path) = setup("mistyped");
        fs::write(&path, br#"{"version":1,"terminal_command":42}"#).unwrap();
        let loaded = Settings::load_from(&path);
        assert!(loaded
            .settings_reset_notice
            .as_deref()
            .is_some_and(|n| n.contains("terminal_command")));
        assert!(!loaded.read_only && loaded.load_error.is_none());
        assert!(path.exists());
        assert!(fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .all(|entry| !entry.file_name().to_string_lossy().contains("broken")));
        let mut comparable = loaded;
        comparable.settings_reset_notice = None;
        // A discarded `terminal_command` reverts to the serde "unset" value
        // (empty), not `Settings::default()`'s platform prefill ("konsole").
        assert_eq!(comparable.terminal_command, "");
        assert_eq!(comparable.version, SCHEMA_VERSION);
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod keymap_settings_tests {
    use super::super::{
        canonical_chord_key, is_reserved_action, is_reserved_chord, sane_keymap_entry, Settings,
        MAX_CHORD_BYTES, MAX_KEYMAP_OVERRIDES,
    };
    use std::fs;
    use std::path::PathBuf;

    fn setup(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("gpui-fe-keymap-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        (dir.clone(), dir.join("settings.json"))
    }

    #[test]
    fn keymap_defaults_empty_and_roundtrips_through_settings_json() {
        let (dir, path) = setup("roundtrip");
        fs::write(&path, br#"{"version":1}"#).unwrap();
        let loaded = Settings::load_from(&path);
        assert!(
            loaded.keymap.is_empty(),
            "an old file has no keymap overrides"
        );

        let mut settings = Settings::default();
        settings
            .keymap
            .push(("open_preview".to_string(), "ctrl+shift+p".to_string()));
        settings.save_to(&path).unwrap();
        let reloaded = Settings::load_from(&path);
        assert_eq!(reloaded.keymap, settings.keymap);
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["keymap"][0][0].as_str(), Some("open_preview"));
        assert_eq!(value["keymap"][0][1].as_str(), Some("ctrl+shift+p"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keymap_validation_drops_invalid_and_duplicate_entries() {
        let mut settings = Settings::default();
        let overlong = "x".repeat(MAX_CHORD_BYTES + 1);
        settings.keymap = vec![
            (
                "  open_preview  ".to_string(),
                "  ctrl+shift+p  ".to_string(),
            ),
            (String::new(), "ctrl+p".to_string()),
            ("blank_chord".to_string(), "   ".to_string()),
            ("nul_action\0".to_string(), "ctrl+p".to_string()),
            ("nul_chord".to_string(), "ctrl+\0p".to_string()),
            (overlong.clone(), "ctrl+p".to_string()),
            ("overlong".to_string(), format!("ctrl+{overlong}")),
            ("escape_key".to_string(), "escape".to_string()),
            ("f1_key".to_string(), "CTRL+F1".to_string()),
            ("open_preview".to_string(), "ctrl+o".to_string()),
            ("unknown_action".to_string(), "ctrl+y".to_string()),
        ];
        settings.validate();
        assert_eq!(
            settings.keymap,
            vec![
                ("open_preview".to_string(), "ctrl+shift+p".to_string()),
                ("unknown_action".to_string(), "ctrl+y".to_string()),
            ]
        );
    }

    #[test]
    fn keymap_validation_keeps_first_entry_per_chord() {
        let mut settings = Settings {
            keymap: vec![
                ("a".to_string(), "ctrl+p".to_string()),
                ("b".to_string(), "ctrl+p".to_string()),
                ("c".to_string(), "ctrl+shift+p".to_string()),
            ],
            ..Settings::default()
        };
        settings.validate();
        assert_eq!(
            settings.keymap,
            vec![
                ("a".to_string(), "ctrl+p".to_string()),
                ("c".to_string(), "ctrl+shift+p".to_string()),
            ],
            "the first action bound to a chord must win"
        );

        // A rejected duplicate action must not reserve its chord: a later
        // action can still legitimately claim that chord.
        let mut settings = Settings {
            keymap: vec![
                ("a".to_string(), "ctrl+p".to_string()),
                ("a".to_string(), "ctrl+shift+p".to_string()),
                ("b".to_string(), "ctrl+shift+p".to_string()),
            ],
            ..Settings::default()
        };
        settings.validate();
        assert_eq!(
            settings.keymap,
            vec![
                ("a".to_string(), "ctrl+p".to_string()),
                ("b".to_string(), "ctrl+shift+p".to_string()),
            ],
            "the duplicate chord of a rejected action must stay available"
        );
    }

    #[test]
    fn keymap_validation_does_not_reserve_action_when_chord_is_duplicate() {
        let mut settings = Settings {
            keymap: vec![
                ("a".to_string(), "ctrl+p".to_string()),
                ("b".to_string(), "ctrl+p".to_string()),
                ("b".to_string(), "ctrl+o".to_string()),
            ],
            ..Settings::default()
        };
        settings.validate();
        assert_eq!(
            settings.keymap,
            vec![
                ("a".to_string(), "ctrl+p".to_string()),
                ("b".to_string(), "ctrl+o".to_string()),
            ],
            "a duplicate chord must not reserve its action for later entries"
        );
    }

    #[test]
    fn keymap_validation_deduplicates_equivalent_chord_spellings() {
        // M02: parse_chord は修飾子順と大小文字を無視するため、
        // "ctrl+shift+p" / "shift+ctrl+p" / "CTRL+SHIFT+P" は同じキー。
        let mut settings = Settings {
            keymap: vec![
                ("first".to_string(), "ctrl+shift+p".to_string()),
                ("second".to_string(), "shift+ctrl+p".to_string()),
                ("third".to_string(), "CTRL+SHIFT+P".to_string()),
                ("other".to_string(), "alt+shift+k".to_string()),
                ("other_canonical".to_string(), "shift+alt+K".to_string()),
            ],
            ..Settings::default()
        };
        settings.validate();
        assert_eq!(
            settings.keymap,
            vec![
                ("first".to_string(), "ctrl+shift+p".to_string()),
                ("other".to_string(), "alt+shift+k".to_string()),
            ],
            "equivalent chord spellings must collapse to the first entry"
        );
    }

    #[test]
    fn canonical_chord_key_ignores_alt_for_ctrl_bindings() {
        // T01: dispatch (`KeyMap::binding_matches`) treats Alt as a don't-care
        // for Ctrl chords, so the dedupe key must do the same.
        assert_eq!(
            canonical_chord_key("ctrl+alt+p"),
            canonical_chord_key("ctrl+p")
        );
        assert_eq!(
            canonical_chord_key("ctrl+shift+alt+p"),
            canonical_chord_key("ctrl+shift+p")
        );
        assert_eq!(
            canonical_chord_key("alt+ctrl+p"),
            canonical_chord_key("ctrl+p")
        );
        // An explicit shift still selects a different keystroke.
        assert_ne!(
            canonical_chord_key("ctrl+p"),
            canonical_chord_key("ctrl+shift+p")
        );
        // Without Ctrl, Alt remains significant (Alt+Left must stay working).
        assert_ne!(canonical_chord_key("alt+p"), canonical_chord_key("p"));
    }

    #[test]
    fn keymap_validation_collapses_ctrl_alt_variant_of_the_same_chord() {
        // T01 / S06: the load-time path must dedupe `ctrl+p` and `ctrl+alt+p`
        // into one persisted entry, just like the dialog's upsert path does.
        let mut settings = Settings {
            keymap: vec![
                ("fuzzy_jump".to_string(), "ctrl+p".to_string()),
                ("open_preview".to_string(), "ctrl+alt+p".to_string()),
                ("other".to_string(), "ctrl+shift+p".to_string()),
                ("shift_alt".to_string(), "CTRL+ALT+SHIFT+P".to_string()),
            ],
            ..Settings::default()
        };
        settings.validate();
        assert_eq!(
            settings.keymap,
            vec![
                ("fuzzy_jump".to_string(), "ctrl+p".to_string()),
                ("other".to_string(), "ctrl+shift+p".to_string()),
            ],
            "the Alt variant must collapse; explicit Shift stays distinct"
        );
    }

    #[test]
    fn keymap_validation_keeps_canonical_chord_key_fallbacks() {
        // N16: chords with a modifier after the key or with no key at all pass
        // the token sanity gate (no empty or repeated token) but fall back to
        // the trimmed lowercase string as their dedupe key. They must be kept
        // verbatim, and must not collapse into a normal chord such as ctrl+p.
        let mut settings = Settings {
            keymap: vec![
                ("normal".to_string(), "ctrl+p".to_string()),
                ("after_key".to_string(), "p+ctrl".to_string()),
                ("no_key".to_string(), "ctrl+alt".to_string()),
                ("upper".to_string(), " SHIFT+CTRL+Z ".to_string()),
                ("fallback_twice".to_string(), "p+ctrl".to_string()),
            ],
            ..Settings::default()
        };
        settings.validate();
        assert_eq!(
            settings.keymap,
            vec![
                ("normal".to_string(), "ctrl+p".to_string()),
                ("after_key".to_string(), "p+ctrl".to_string()),
                ("no_key".to_string(), "ctrl+alt".to_string()),
                ("upper".to_string(), "SHIFT+CTRL+Z".to_string()),
            ],
            "fallback keys stay verbatim; only an identical fallback dedupes"
        );
    }

    #[test]
    fn canonical_chord_key_falls_back_for_empty_tokens() {
        // N16: the empty-token fallback is unreachable through validate() —
        // sane_keymap_entry rejects such chords first — so cover it directly.
        for chord in ["", "ctrl+", "+p", "ctrl++p"] {
            assert_eq!(
                canonical_chord_key(chord),
                chord.trim().to_ascii_lowercase(),
                "fallback key must be retained: {chord:?}"
            );
        }
    }

    #[test]
    fn sane_keymap_entry_rejects_malformed_chord_tokens() {
        // M03: ダイアログが拒否するタイポを永続化しない。キー名そのものの
        // 検証は parse_chord に任せ、空トークンと重複トークンだけを弾く。
        for chord in [
            "ctrl+ctrl+p",
            "ctrl++p",
            "ctrl+p+p",
            "SHIFT+shift+p",
            "+ctrl+p",
        ] {
            assert!(
                sane_keymap_entry("some_action", chord).is_none(),
                "malformed chord must be rejected: {chord}"
            );
        }
        for chord in ["ctrl+p", "f4", "alt+shift+k", "ctrl + p"] {
            assert!(
                sane_keymap_entry("some_action", chord).is_some(),
                "valid chord must be kept: {chord}"
            );
        }

        let mut settings = Settings {
            keymap: vec![
                ("good".to_string(), "ctrl+p".to_string()),
                ("dup".to_string(), "ctrl+ctrl+p".to_string()),
                ("empty".to_string(), "ctrl++p".to_string()),
            ],
            ..Settings::default()
        };
        settings.validate();
        assert_eq!(
            settings.keymap,
            vec![("good".to_string(), "ctrl+p".to_string())]
        );
    }

    #[test]
    fn is_reserved_chord_matches_only_the_final_key_segment() {
        for chord in ["f1", "escape", "ctrl+f1", "alt+escape", ",", "ctrl+,"] {
            assert!(is_reserved_chord(chord), "reserved: {chord}");
        }
        // Case-insensitive, like the chord parser in main.rs.
        assert!(is_reserved_chord("CTRL+F1"));
        assert!(is_reserved_chord("Escape"));
        // L02: `parse_chord` trims each `+`-separated token, so whitespace
        // around the final key must not smuggle a reserved chord past validation.
        for chord in [
            "ctrl + ,",
            " ctrl + , ",
            "ctrl+ ,",
            "CTRL + F1",
            "alt + escape",
        ] {
            assert!(
                is_reserved_chord(chord),
                "reserved with whitespace: {chord}"
            );
        }
        // `f10` / `f12` contain the substring "f1" but are ordinary keys.
        for chord in ["f10", "ctrl+f12", "shift+f19", "ctrl+p", ""] {
            assert!(!is_reserved_chord(chord), "not reserved: {chord}");
        }
    }

    #[test]
    fn is_reserved_action_protects_the_settings_shortcut_hint() {
        for action in ["open_settings", " open_settings ", "OPEN_SETTINGS"] {
            assert!(is_reserved_action(action), "reserved: {action}");
        }
        for action in ["open_preview", "settings", "open_settings_extra", ""] {
            assert!(!is_reserved_action(action), "not reserved: {action}");
        }
    }

    #[test]
    fn sane_keymap_entry_allows_high_function_keys_and_rejects_reserved_keys() {
        for chord in ["f10", "ctrl+f12", "shift+f19"] {
            assert!(
                sane_keymap_entry("act", chord).is_some(),
                "{chord} should be accepted"
            );
        }
        // K01: Ctrl+, is the shipped OpenSettings shortcut; a persisted rebind
        // must not be able to evict it. L02: internal whitespace is normalised
        // by `parse_chord` before the live rebind, so reject it here too.
        for chord in [
            "f1",
            "ctrl+f1",
            "escape",
            "alt+escape",
            ",",
            "ctrl+,",
            "ctrl + ,",
            " ctrl + , ",
        ] {
            assert!(
                sane_keymap_entry("open_preview", chord).is_none(),
                "{chord} should be rejected"
            );
        }
        // L01: the action itself is reserved, so even an ordinary chord cannot
        // move Ctrl+, away from OpenSettings.
        for action in ["open_settings", " open_settings ", "OPEN_SETTINGS"] {
            assert!(
                sane_keymap_entry(action, "ctrl+o").is_none(),
                "{action} should be rejected"
            );
        }
    }

    #[test]
    fn keymap_validation_drops_reserved_action_overrides_from_settings_json() {
        let (dir, path) = setup("reserved-action");
        fs::write(
            &path,
            br#"{"version":1,"keymap":[["open_settings","ctrl+o"],["open_preview","ctrl + ,"],["quit","ctrl+q"]]}"#,
        )
        .unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(
            loaded.keymap,
            vec![("quit".to_string(), "ctrl+q".to_string())],
            "neither the reserved action nor the spaced reserved chord may persist"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keymap_validation_keeps_all_valid_overrides_over_cap() {
        // BB18: loading mirrors the tabs/recent_dirs rule — warn_over_cap,
        // never truncate. Dropping the tail here would silently destroy those
        // bindings on the next save (AV02); the runtime cap only blocks adding
        // new overrides.
        let over_cap = MAX_KEYMAP_OVERRIDES + 12;
        let mut settings = Settings {
            keymap: (0..over_cap)
                .map(|index| (format!("action-{index}"), format!("ctrl+{index}")))
                .collect(),
            ..Settings::default()
        };
        settings.validate();
        assert_eq!(settings.keymap.len(), over_cap);
        assert_eq!(settings.keymap[0].0, "action-0");
        assert_eq!(
            settings.keymap[over_cap - 1].0,
            format!("action-{}", over_cap - 1)
        );
    }
}

#[cfg(test)]
mod column_prefs_tests {
    // Explicit imports: the crate root glob would shadow the built-in `#[test]`.
    use super::super::{
        default_column_width, ColumnPrefs, Settings, COLUMN_KEYS, COLUMN_MAX_WIDTH,
        COLUMN_MIN_WIDTH,
    };
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("gpui-fe-column-prefs-{tag}-{}", std::process::id()))
    }

    #[test]
    fn column_prefs_default_to_all_four_columns_for_legacy_files() {
        // A file written before NW07 has no `column_prefs` key: the field-level
        // serde default must restore the historical header exactly.
        let empty: Settings = serde_json::from_str(r#"{}"#).unwrap();
        assert_eq!(empty.column_prefs.visible, COLUMN_KEYS);
        assert!(empty.column_prefs.widths.is_empty());
        let partial: Settings =
            serde_json::from_str(r#"{"version":1,"show_hidden":true}"#).unwrap();
        assert_eq!(partial.column_prefs.visible, COLUMN_KEYS);
        assert!(partial.column_prefs.widths.is_empty());
        assert_eq!(Settings::default().column_prefs, ColumnPrefs::default());

        // The same must hold through the real loader, including a writable
        // session (a fallback must not accidentally flip `read_only`).
        let path = scratch("missing.json");
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, r#"{"version":1,"show_hidden":false}"#).unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.column_prefs.visible, COLUMN_KEYS);
        assert!(loaded.column_prefs.widths.is_empty());
        assert!(!loaded.read_only);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn column_prefs_roundtrip_preserves_order_and_widths() {
        let path = scratch("roundtrip.json");
        let _ = std::fs::remove_file(&path);
        let mut settings = Settings::default();
        settings.column_prefs.visible = vec!["size".into(), "name".into(), "modified".into()];
        settings.column_prefs.widths.insert("size".into(), 180.0);
        settings.column_prefs.widths.insert("name".into(), 320.0);
        settings.save_to(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"column_prefs\""), "{text}");
        let loaded = Settings::load_from(&path);
        assert_eq!(
            loaded.column_prefs.visible,
            vec!["size", "name", "modified"]
        );
        assert_eq!(loaded.column_prefs.widths.get("size"), Some(&180.0));
        assert_eq!(loaded.column_prefs.widths.get("name"), Some(&320.0));
        assert!(!loaded.read_only);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn column_prefs_unknown_key_is_dropped_and_load_becomes_read_only() {
        // Follows the existing enum fallback pattern: a column introduced by a
        // newer build is not overwritten by this build on the next save.
        let path = scratch("unknown.json");
        let _ = std::fs::remove_file(&path);
        std::fs::write(
            &path,
            r#"{"version":1,"column_prefs":{"visible":["name","future_column","size"],"widths":{"kind":120.0,"future_column":90.0}}}"#,
        )
        .unwrap();
        let loaded = Settings::load_from(&path);
        assert_eq!(loaded.column_prefs.visible, vec!["name", "size"]);
        assert_eq!(loaded.column_prefs.widths.len(), 1);
        assert_eq!(loaded.column_prefs.widths.get("kind"), Some(&120.0));
        assert!(loaded.read_only);
        assert!(loaded.load_error.is_some());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn column_prefs_validation_dedupes_ranges_and_empty_visibility() {
        let mut prefs = ColumnPrefs {
            visible: vec!["kind".into(), "name".into(), "kind".into()],
            widths: HashMap::from([
                ("kind".to_string(), COLUMN_MIN_WIDTH),
                ("name".to_string(), COLUMN_MAX_WIDTH),
                ("size".to_string(), COLUMN_MIN_WIDTH - 1.0),
                ("modified".to_string(), f32::NAN),
            ]),
        };
        prefs.validate();
        assert_eq!(prefs.visible, vec!["kind", "name"]);
        assert_eq!(prefs.widths.get("kind"), Some(&COLUMN_MIN_WIDTH));
        assert_eq!(prefs.widths.get("name"), Some(&COLUMN_MAX_WIDTH));
        assert!(!prefs.widths.contains_key("size"));
        assert!(!prefs.widths.contains_key("modified"));

        // Never let a hand-edited file leave the header with zero columns.
        let mut empty = ColumnPrefs {
            visible: vec![],
            widths: HashMap::new(),
        };
        empty.validate();
        assert_eq!(empty.visible, COLUMN_KEYS);
    }

    #[test]
    fn default_column_width_covers_all_builtin_keys_and_unknown() {
        assert_eq!(default_column_width("name"), 0.0);
        assert_eq!(default_column_width("kind"), 90.0);
        assert_eq!(default_column_width("size"), 90.0);
        assert_eq!(default_column_width("modified"), 150.0);
        assert_eq!(default_column_width("unknown"), 0.0);
    }
}
