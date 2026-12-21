// SPDX-License-Identifier: AGPL-3.0-or-later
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
