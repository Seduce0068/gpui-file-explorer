// SPDX-License-Identifier: AGPL-3.0-or-later
// Explicit imports: the crate root glob would shadow the built-in `#[test]`.
use super::super::{
    default_column_width, ColumnPrefs, Settings, COLUMN_KEYS, COLUMN_MAX_WIDTH, COLUMN_MIN_WIDTH,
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
    let partial: Settings = serde_json::from_str(r#"{"version":1,"show_hidden":true}"#).unwrap();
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
