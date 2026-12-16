// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`personalization_tests`) for `crate::model`.

use super::{
    BookmarkLabel, SavedSearch, MAX_BOOKMARK_LABEL_BYTES, MAX_SAVED_SEARCH_NAME_BYTES,
    MAX_SAVED_SEARCH_QUERY_BYTES,
};
use std::path::Path;

#[test]
fn saved_search_new_trims_and_rejects_invalid_text() {
    let search = SavedSearch::new("  TODO  ", "  name:rs  ").unwrap();
    assert_eq!(search.name, "TODO");
    assert_eq!(search.query, "name:rs");
    assert_eq!(search.name_key(), "todo");

    assert!(SavedSearch::new("   ", "q").is_none());
    assert!(SavedSearch::new("n", "  ").is_none());
    assert!(SavedSearch::new("bad\0name", "q").is_none());
    assert!(SavedSearch::new("n", "bad\0query").is_none());
    assert!(SavedSearch::new(&"n".repeat(MAX_SAVED_SEARCH_NAME_BYTES + 1), "q").is_none());
    assert!(SavedSearch::new("n", &"q".repeat(MAX_SAVED_SEARCH_QUERY_BYTES + 1)).is_none());
}

#[test]
fn saved_search_json_roundtrip_and_partial_defaults() {
    let search = SavedSearch::new("todos", "TODO").unwrap();
    let text = serde_json::to_string(&search).unwrap();
    assert!(text.contains("\"name\":\"todos\""));
    assert!(text.contains("\"query\":\"TODO\""));
    assert_eq!(serde_json::from_str::<SavedSearch>(&text).unwrap(), search);

    // A partial object is tolerated by serde but is not valid for storage;
    // Settings::validate drops such entries on load.
    let partial: SavedSearch = serde_json::from_str(r#"{"name":"todos"}"#).unwrap();
    assert!(partial.query.is_empty());
    assert!(!partial.is_valid());
}

#[test]
fn bookmark_label_new_trims_and_rejects_invalid_input() {
    let entry = BookmarkLabel::new(Path::new("/home/testuser"), " home ").unwrap();
    assert_eq!(entry.path, Path::new("/home/testuser"));
    assert_eq!(entry.label, "home");
    assert!(entry.is_valid());

    assert!(BookmarkLabel::new(Path::new(""), "home").is_none());
    assert!(BookmarkLabel::new(Path::new("/a"), "   ").is_none());
    assert!(BookmarkLabel::new(Path::new("/a"), "bad\0label").is_none());
    assert!(
        BookmarkLabel::new(Path::new("/a"), &"x".repeat(MAX_BOOKMARK_LABEL_BYTES + 1)).is_none()
    );
}

#[test]
fn bookmark_label_json_roundtrip_and_partial_defaults() {
    let entry = BookmarkLabel::new(Path::new("/home/testuser"), "home").unwrap();
    let text = serde_json::to_string(&entry).unwrap();
    assert!(text.contains("\"path\":\"/home/testuser\""));
    assert!(text.contains("\"label\":\"home\""));
    assert_eq!(serde_json::from_str::<BookmarkLabel>(&text).unwrap(), entry);

    let partial: BookmarkLabel = serde_json::from_str(r#"{"path":"/a"}"#).unwrap();
    assert!(!partial.is_valid());
}
