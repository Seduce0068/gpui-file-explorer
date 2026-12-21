// SPDX-License-Identifier: AGPL-3.0-or-later
//! Core settings persistence, locking, and migration tests.

// Explicit imports only: the crate root glob re-exports GPUI's `test`
// proc-macro which would shadow the built-in `#[test]`.
use super::{
    detect_unknown_nested_keys, detect_unknown_persisted_enum, next_theme, next_theme_choice,
    persisted_default_json, resolve_theme, salvage_settings, DiskFingerprint, LoadFingerprint,
    SalvageResult, Settings, SettingsSaveError, ThemeChoice, ViewLayout, APP_DIR, ENUM_SITES,
    LEGACY_SCHEMA_VERSION, MAX_SETTINGS_BYTES, NESTED_SITES, SCHEMA_VERSION,
};
use crate::model::{SortDir, SortKey, SortSpec};
use gpui_kit::component::ThemeMode;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Poll `predicate` every 10ms until it holds or `deadline` elapses.
/// Avoids a single fixed sleep that can expire before a busy CI worker
/// schedules the heartbeat thread, while keeping the wait bounded.
fn poll_until(deadline: Duration, predicate: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if predicate() {
            return true;
        }
        if start.elapsed() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn scratch(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("gpui-fe-settings-{tag}-{}", std::process::id()))
}

/// Render a concrete JSON path in the dotted form used by `NESTED_SITES`.
/// Array indices are collapsed to `[]` so a seeded `windows[0].bounds`
/// matches the registry path `windows[].bounds.`.
fn nested_object_path(segments: &[String]) -> String {
    let mut path = String::new();
    for segment in segments {
        path.push_str(segment);
        path.push('.');
    }
    path
}

/// Recursively enumerate every object node, including objects inside
/// arrays. The root is skipped: top-level unknown keys are preserved by
/// `extra_fields` and are deliberately not nested sites (AV21).
fn nested_object_paths(
    value: &serde_json::Value,
    segments: &mut Vec<String>,
    paths: &mut Vec<String>,
) {
    match value {
        serde_json::Value::Object(map) => {
            if !segments.is_empty() {
                paths.push(nested_object_path(segments));
            }
            for (key, child) in map {
                segments.push(key.clone());
                nested_object_paths(child, segments, paths);
                segments.pop();
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                segments.push("[]".to_string());
                nested_object_paths(child, segments, paths);
                segments.pop();
            }
        }
        _ => {}
    }
}

mod part1;
mod part2;
