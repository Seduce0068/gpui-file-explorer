// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::{
    BookmarkLabel, SavedSearch, Settings, MAX_BOOKMARK_LABELS, MAX_BOOKMARK_LABEL_BYTES,
    MAX_SAVED_SEARCHES, MAX_SAVED_SEARCH_NAME_BYTES, MAX_SAVED_SEARCH_QUERY_BYTES, SCHEMA_VERSION,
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
