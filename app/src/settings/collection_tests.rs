// SPDX-License-Identifier: AGPL-3.0-or-later
//! Recent directories, bookmarks, tab sessions, and search history tests.

#[cfg(test)]
mod recent_tests {
    use super::super::{Settings, MAX_RECENT_DIRS};
    use std::path::PathBuf;

    fn p(value: &str) -> PathBuf {
        PathBuf::from(value)
    }

    #[test]
    fn record_recent_dedupes_and_orders() {
        let mut settings = Settings::default();
        settings.record_recent(&p("/a"));
        settings.record_recent(&p("/b"));
        settings.record_recent(&p("/a"));
        assert_eq!(settings.recent_dirs, vec![p("/a"), p("/b")]);
    }

    #[test]
    fn record_recent_is_bounded() {
        let mut settings = Settings::default();
        for index in 0..(MAX_RECENT_DIRS + 5) {
            settings.record_recent(&p(&format!("/dir-{index}")));
        }
        assert_eq!(settings.recent_dirs.len(), MAX_RECENT_DIRS);
        assert_eq!(
            settings.recent_dirs[0],
            p(&format!("/dir-{}", MAX_RECENT_DIRS + 4))
        );
    }

    #[test]
    fn record_recent_ignores_empty_path() {
        let mut settings = Settings::default();
        settings.record_recent(&p(""));
        assert!(settings.recent_dirs.is_empty());
    }
}

#[cfg(test)]
mod bookmark_tests {
    use super::super::{Settings, MAX_BOOKMARKS};
    use std::path::PathBuf;

    fn p(value: &str) -> PathBuf {
        PathBuf::from(value)
    }

    #[test]
    fn toggle_adds_and_removes() {
        let mut settings = Settings::default();
        assert!(settings.toggle_bookmark(&p("/a")));
        assert!(settings.is_bookmarked(&p("/a")));
        assert!(!settings.toggle_bookmark(&p("/a")));
        assert!(!settings.is_bookmarked(&p("/a")));
        assert!(settings.bookmarks.is_empty());
    }

    #[test]
    fn removing_bookmark_drops_its_label() {
        let mut settings = Settings::default();
        assert!(settings.toggle_bookmark(&p("/a")));
        assert!(settings.set_bookmark_label(&p("/a"), "home"));
        assert_eq!(settings.bookmark_label(&p("/a")), Some("home"));

        // Removing the bookmark also removes its label.
        assert!(!settings.toggle_bookmark(&p("/a")));
        assert!(settings.bookmark_labels.is_empty());
        assert!(settings.bookmark_label(&p("/a")).is_none());

        // Re-adding the same path starts clean: the old label is not revived.
        assert!(settings.toggle_bookmark(&p("/a")));
        assert!(settings.is_bookmarked(&p("/a")));
        assert!(settings.bookmark_label(&p("/a")).is_none());
    }

    #[test]
    fn removing_bookmark_keeps_unrelated_labels() {
        let mut settings = Settings::default();
        settings.toggle_bookmark(&p("/a"));
        settings.toggle_bookmark(&p("/b"));
        assert!(settings.set_bookmark_label(&p("/a"), "home"));
        assert!(settings.set_bookmark_label(&p("/b"), "workspace"));

        settings.toggle_bookmark(&p("/a"));

        assert_eq!(settings.bookmarks, vec![p("/b")]);
        assert_eq!(settings.bookmark_labels.len(), 1);
        assert!(settings.bookmark_label(&p("/a")).is_none());
        assert_eq!(settings.bookmark_label(&p("/b")), Some("workspace"));
    }

    #[test]
    fn toggle_keeps_insertion_order_and_dedupes() {
        let mut settings = Settings::default();
        settings.toggle_bookmark(&p("/b"));
        settings.toggle_bookmark(&p("/a"));
        settings.toggle_bookmark(&p("/b"));
        assert_eq!(settings.bookmarks, vec![p("/a")]);
        settings.toggle_bookmark(&p("/b"));
        assert_eq!(settings.bookmarks, vec![p("/a"), p("/b")]);
    }

    #[test]
    fn bookmarks_are_bounded() {
        let mut settings = Settings::default();
        for index in 0..(MAX_BOOKMARKS + 5) {
            settings.toggle_bookmark(&p(&format!("/dir-{index}")));
        }
        assert_eq!(settings.bookmarks.len(), MAX_BOOKMARKS);
        assert_eq!(settings.bookmarks[0], p("/dir-5"));
    }

    #[test]
    fn evicting_a_bookmark_drops_its_label() {
        let mut settings = Settings::default();
        assert!(settings.toggle_bookmark(&p("/a")));
        assert!(settings.set_bookmark_label(&p("/a"), "home"));
        assert_eq!(settings.bookmark_label(&p("/a")), Some("home"));

        // Filling past the cap evicts the oldest entry (/a). Its label must go
        // with it, exactly as in the explicit-removal branch.
        for index in 0..MAX_BOOKMARKS {
            assert!(settings.toggle_bookmark(&p(&format!("/dir-{index}"))));
        }
        assert_eq!(settings.bookmarks.len(), MAX_BOOKMARKS);
        assert!(!settings.is_bookmarked(&p("/a")));
        assert!(settings.bookmark_label(&p("/a")).is_none());

        // Re-adding the evicted path must not revive the stale label.
        assert!(settings.toggle_bookmark(&p("/a")));
        assert!(settings.is_bookmarked(&p("/a")));
        assert!(settings.bookmark_label(&p("/a")).is_none());
    }

    #[test]
    fn empty_path_is_ignored() {
        let mut settings = Settings::default();
        assert!(!settings.toggle_bookmark(&p("")));
        assert!(settings.bookmarks.is_empty());
    }

    #[test]
    fn ensure_bookmark_for_label_creates_owner_only_when_missing() {
        let mut settings = Settings::default();
        let path = p("/work/project");

        // No bookmark yet: the helper adds one so the label has an owner.
        assert!(settings.ensure_bookmark_for_label(&path));
        assert!(settings.is_bookmarked(&path));

        // Already bookmarked: no duplicate bookmark is created.
        assert!(!settings.ensure_bookmark_for_label(&path));
        assert_eq!(settings.bookmarks.len(), 1);

        // An unusable path cannot be bookmarked; the helper is a no-op.
        assert!(!settings.ensure_bookmark_for_label(&p("")));
        assert_eq!(settings.bookmarks.len(), 1);
    }

    #[test]
    fn label_on_auto_bookmarked_path_survives_validate() {
        let mut settings = Settings::default();
        let path = p("/work/project");

        // The UI path: ensure a bookmark owner first, then set the label.
        assert!(settings.ensure_bookmark_for_label(&path));
        assert!(settings.set_bookmark_label(&path, "work"));
        assert_eq!(settings.bookmark_label(&path), Some("work"));

        // validate() (run on every load) keeps labels whose path is bookmarked.
        settings.validate();
        assert!(settings.is_bookmarked(&path));
        assert_eq!(settings.bookmark_label(&path), Some("work"));
    }

    #[test]
    fn validate_dedupes_before_truncating_so_later_paths_survive() {
        let mut settings = Settings {
            bookmarks: vec![p("/a"); MAX_BOOKMARKS],
            ..Settings::default()
        };
        settings.bookmarks.push(p("/b"));

        settings.validate();

        assert_eq!(settings.bookmarks, vec![p("/a"), p("/b")]);
    }
}

#[cfg(test)]
mod tab_settings_tests {
    use super::super::{Settings, TabSession, MAX_TABS};
    use std::path::PathBuf;

    #[test]
    fn tabs_default_to_empty() {
        let settings = Settings::default();
        assert!(settings.tabs.is_empty());
        assert_eq!(settings.active_tab, 0);
    }

    #[cfg(unix)]
    #[test]
    fn save_sanitization_reclamps_active_tab_after_dropping_non_utf8_tab() {
        use std::os::unix::ffi::OsStringExt;

        let bad = PathBuf::from(std::ffi::OsString::from_vec(vec![
            b'/', b't', b'm', b'p', b'/', 0xff,
        ]));
        let good = PathBuf::from("/tmp/good");
        let mut settings = Settings {
            tabs: vec![bad.clone(), good.clone()],
            active_tab: 1,
            windows: vec![super::super::WindowSession {
                tabs: vec![
                    super::super::TabSession {
                        cwd: bad.clone(),
                        back: Vec::new(),
                        forward: Vec::new(),
                    },
                    super::super::TabSession {
                        cwd: good.clone(),
                        back: Vec::new(),
                        forward: Vec::new(),
                    },
                ],
                active_tab: 1,
                ..super::super::WindowSession::default()
            }],
            ..Settings::default()
        };

        Settings::sanitize_paths_for_save(&mut settings);

        assert_eq!(settings.tabs, vec![good.clone()]);
        assert_eq!(
            settings.active_tab, 0,
            "index 1 points past the last surviving tab"
        );
        let window = settings.primary_window().expect("window");
        assert_eq!(window.tabs.len(), 1);
        assert_eq!(window.active_tab, 0);

        // The same clamp helper governs the load-time path.
        settings.active_tab = 99;
        settings.windows[0].active_tab = 99;
        settings.validate();
        assert_eq!(settings.active_tab, 0);
        assert_eq!(settings.windows[0].active_tab, 0);
    }

    #[test]
    fn validate_keeps_tabs_with_the_same_cwd_and_their_history() {
        // The runtime allows several tabs on the same directory with
        // independent back/forward stacks; de-duplicating by cwd used to lose
        // a whole tab (and its history) on every restart.
        let mut settings = Settings {
            tabs: vec![PathBuf::from("/same"), PathBuf::from("/same")],
            active_tab: 1,
            windows: vec![super::super::WindowSession {
                tabs: vec![
                    TabSession {
                        cwd: PathBuf::from("/same"),
                        back: vec![PathBuf::from("/old-a")],
                        forward: Vec::new(),
                    },
                    TabSession {
                        cwd: PathBuf::from("/same"),
                        back: vec![PathBuf::from("/old-b")],
                        forward: vec![PathBuf::from("/next-b")],
                    },
                ],
                active_tab: 1,
                ..super::super::WindowSession::default()
            }],
            ..Settings::default()
        };

        settings.validate();

        assert_eq!(settings.tabs, vec![PathBuf::from("/same"); 2]);
        assert_eq!(settings.active_tab, 1);
        let window_tabs = &settings.primary_window().unwrap().tabs;
        assert_eq!(window_tabs.len(), 2);
        assert_eq!(window_tabs[0].back, vec![PathBuf::from("/old-a")]);
        assert_eq!(window_tabs[1].back, vec![PathBuf::from("/old-b")]);
        assert_eq!(window_tabs[1].forward, vec![PathBuf::from("/next-b")]);
        assert_eq!(settings.primary_window().unwrap().active_tab, 1);
    }

    #[test]
    fn validate_does_not_truncate_tabs_to_the_runtime_cap() {
        let many = MAX_TABS + 7;
        let mut settings = Settings {
            tabs: (0..many)
                .map(|i| PathBuf::from(format!("/tab-{i}")))
                .collect(),
            windows: vec![super::super::WindowSession {
                tabs: (0..many)
                    .map(|i| TabSession {
                        cwd: PathBuf::from(format!("/window-tab-{i}")),
                        back: Vec::new(),
                        forward: Vec::new(),
                    })
                    .collect(),
                ..super::super::WindowSession::default()
            }],
            ..Settings::default()
        };

        settings.validate();

        assert_eq!(settings.tabs.len(), many);
        assert_eq!(settings.primary_window().unwrap().tabs.len(), many);
    }

    #[test]
    fn tabs_roundtrip_through_json() {
        let settings = Settings {
            tabs: vec![PathBuf::from("/a"), PathBuf::from("/b")],
            active_tab: 1,
            ..Settings::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        assert!(text.contains("\"tabs\""));
        assert!(text.contains("\"active_tab\":1"));
        let loaded: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(loaded.tabs, settings.tabs);
        assert_eq!(loaded.active_tab, 1);
    }
}

#[cfg(test)]
mod search_history_tests {
    use super::super::{Settings, MAX_QUERY_BYTES, MAX_RECENT_SEARCHES};

    #[test]
    fn records_searches_newest_first_and_deduped() {
        let mut settings = Settings::default();
        settings.record_search("  TODO ");
        settings.record_search("rs");
        settings.record_search("TODO");
        assert_eq!(
            settings.recent_searches,
            vec!["TODO".to_string(), "rs".to_string()]
        );
    }

    #[test]
    fn search_history_is_bounded() {
        let mut settings = Settings::default();
        for index in 0..(MAX_RECENT_SEARCHES + 3) {
            settings.record_search(&format!("query-{index}"));
        }
        assert_eq!(settings.recent_searches.len(), MAX_RECENT_SEARCHES);
        assert_eq!(
            settings.recent_searches[0],
            format!("query-{}", MAX_RECENT_SEARCHES + 2)
        );
    }

    #[test]
    fn empty_search_is_ignored() {
        let mut settings = Settings::default();
        settings.record_search("   ");
        assert!(settings.recent_searches.is_empty());
    }

    #[test]
    fn invalid_search_is_not_recorded() {
        let mut settings = Settings::default();
        settings.record_search("keep");
        // Same rule as `validate()`/`sane_query`: over the byte cap or NUL.
        settings.record_search(&"x".repeat(MAX_QUERY_BYTES + 1));
        settings.record_search("bad\u{0}query");
        assert_eq!(settings.recent_searches, vec!["keep".to_string()]);
    }
}
