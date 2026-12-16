// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`filter_tests`) for `crate::search`.

use super::{filter_results, SearchKind};
use crate::model::Entry;
use std::ffi::OsString;
use std::path::PathBuf;

fn entry(name: &str, is_dir: bool) -> Entry {
    Entry {
        name: OsString::from(name),
        name_text: name.to_string(),
        sort_key: name.to_lowercase(),
        path: PathBuf::from(format!("/root/{name}")),
        is_dir,
        is_file: false,
        is_symlink: false,
        size: 0,
        modified: None,
    }
}

fn names(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| entry.name_text.clone())
        .collect()
}

#[test]
fn filters_by_kind() {
    let entries = vec![
        entry("a.txt", false),
        entry("docs", true),
        entry("b.rs", false),
    ];
    assert_eq!(
        names(&filter_results(&entries, SearchKind::All, None, None)).len(),
        3
    );
    assert_eq!(
        names(&filter_results(&entries, SearchKind::Files, None, None)),
        vec!["a.txt", "b.rs"]
    );
    assert_eq!(
        names(&filter_results(&entries, SearchKind::Dirs, None, None)),
        vec!["docs"]
    );
}

#[test]
fn dotfile_without_stem_does_not_match_extension_filter() {
    use crate::model::kind_label;

    let entries = vec![entry(".rs", false), entry("real.rs", false)];
    // A leading dot with no stem is not an extension in the model either.
    assert_eq!(kind_label(&entries[0]), "—");
    assert_eq!(
        names(&filter_results(&entries, SearchKind::All, Some("rs"), None)),
        vec!["real.rs"]
    );
    // Case-insensitivity is preserved.
    assert_eq!(
        names(&filter_results(
            &entries,
            SearchKind::All,
            Some(".RS"),
            None
        )),
        vec!["real.rs"]
    );
}

#[test]
fn filters_by_extension_case_insensitively() {
    let entries = vec![
        entry("a.TXT", false),
        entry("b.rs", false),
        entry("c.rs.bak", false),
    ];
    assert_eq!(
        names(&filter_results(
            &entries,
            SearchKind::All,
            Some("txt"),
            None
        )),
        vec!["a.TXT"]
    );
    assert_eq!(
        names(&filter_results(
            &entries,
            SearchKind::All,
            Some(".RS"),
            None
        )),
        vec!["b.rs"]
    );
    assert_eq!(
        names(&filter_results(&entries, SearchKind::All, Some(""), None)).len(),
        3
    );
}

#[test]
fn filters_by_name_substring_case_insensitively() {
    let entries = vec![
        entry("report-2026.txt", false),
        entry("REPORT-draft.txt", false),
        entry("notes.md", false),
    ];
    assert_eq!(
        names(&filter_results(
            &entries,
            SearchKind::All,
            None,
            Some("report")
        )),
        vec!["report-2026.txt", "REPORT-draft.txt"]
    );
    // Empty and whitespace-only filters are ignored.
    assert_eq!(
        names(&filter_results(&entries, SearchKind::All, None, Some("  "))).len(),
        3
    );
    // Name and extension filters combine.
    assert_eq!(
        names(&filter_results(
            &entries,
            SearchKind::All,
            Some("md"),
            Some("note")
        )),
        vec!["notes.md"]
    );
}

#[test]
fn combines_kind_and_extension() {
    let entries = vec![entry("dir.rs", true), entry("file.rs", false)];
    assert_eq!(
        names(&filter_results(
            &entries,
            SearchKind::Files,
            Some("rs"),
            None
        )),
        vec!["file.rs"]
    );
    assert!(filter_results(&entries, SearchKind::Dirs, Some("txt"), None).is_empty());
}
