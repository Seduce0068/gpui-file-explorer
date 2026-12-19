// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`selection_tests`) for `crate::model`.

use super::{step_selection, Selection};
use std::path::{Path, PathBuf};

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[test]
fn single_and_toggle_selection() {
    let mut selection = Selection::default();
    selection.select_single(PathBuf::from("/a"));
    assert_eq!(selection.len(), 1);
    assert!(selection.contains(Path::new("/a")));

    selection.toggle(PathBuf::from("/b"));
    assert_eq!(selection.len(), 2);
    assert!(selection.contains(Path::new("/b")));

    selection.toggle(PathBuf::from("/a"));
    assert_eq!(selection.len(), 1);
    assert!(!selection.contains(Path::new("/a")));
    assert!(selection.contains(Path::new("/b")));
}

#[test]
fn range_selection_uses_anchor() {
    let entries = paths(&["/a", "/b", "/c", "/d"]);
    let mut selection = Selection::default();
    selection.select_single(PathBuf::from("/b"));
    selection.select_range(&entries, Path::new("/d"));
    assert_eq!(
        selection.paths(),
        &paths(&["/b", "/c", "/d"])[..],
        "range must include both endpoints"
    );

    selection.select_range(&entries, Path::new("/a"));
    assert_eq!(selection.paths(), &paths(&["/a", "/b"])[..]);
}

#[test]
fn range_selection_without_usable_anchor_falls_back_to_single() {
    let entries = paths(&["/a", "/b"]);
    let mut selection = Selection::default();
    // No anchor yet: selecting a range behaves like a single selection.
    selection.select_range(&entries, Path::new("/b"));
    assert_eq!(selection.paths(), &paths(&["/b"])[..]);

    // An anchor outside the visible entries also falls back.
    let mut outside = Selection::default();
    outside.select_single(PathBuf::from("/gone"));
    outside.select_range(&entries, Path::new("/a"));
    assert_eq!(outside.paths(), &paths(&["/a"])[..]);

    // An unknown target leaves the existing selection untouched.
    outside.select_range(&entries, Path::new("/missing"));
    assert_eq!(outside.paths(), &paths(&["/a"])[..]);
}

#[test]
fn select_all_and_retain() {
    let entries = paths(&["/a", "/b", "/c"]);
    let mut selection = Selection::default();
    selection.select_all(&entries);
    assert_eq!(selection.len(), 3);

    let remaining = paths(&["/b", "/c", "/d"]);
    selection.retain(&remaining);
    assert_eq!(selection.paths(), &paths(&["/b", "/c"])[..]);

    selection.retain(&[]);
    assert!(selection.is_empty());
}

#[test]
fn select_all_empty_clears_stale_anchor() {
    let entries = paths(&["/a", "/b", "/c"]);
    let mut selection = Selection::default();
    selection.select_single(PathBuf::from("/b"));
    assert!(selection.contains(Path::new("/b")));

    // Selecting all of an empty listing empties the selection and must
    // drop the anchor left by the earlier single selection.
    selection.select_all(&[]);
    assert!(selection.is_empty());

    // A stale "/b" anchor would turn this into the range "/b"..="/c".
    // Without an anchor, select_range behaves like a single selection.
    selection.select_range(&entries, Path::new("/c"));
    assert_eq!(selection.paths(), &paths(&["/c"])[..]);
}

#[test]
fn hash_index_stays_in_sync_with_ordered_paths() {
    let entries = paths(&["/a", "/b", "/c", "/d"]);
    let mut selection = Selection::default();

    let assert_in_sync = |selection: &Selection| {
        for path in selection.paths() {
            assert!(selection.contains(path), "missing index entry for {path:?}");
        }
        for path in &entries {
            assert_eq!(
                selection.contains(path),
                selection.paths().contains(path),
                "index disagrees with ordered paths for {path:?}"
            );
        }
    };

    selection.select_all(&entries);
    assert_in_sync(&selection);
    selection.toggle(PathBuf::from("/b"));
    assert_in_sync(&selection);
    selection.select_single(PathBuf::from("/c"));
    assert_in_sync(&selection);
    selection.select_range(&entries, Path::new("/a"));
    assert_in_sync(&selection);
    selection.retain(&paths(&["/a", "/c"]));
    assert_in_sync(&selection);
    selection.clear();
    assert_in_sync(&selection);
}

#[test]
fn step_selection_saturates_extreme_indices_and_deltas_without_overflow() {
    assert_eq!(step_selection(0, 0, isize::MAX), 0);
    assert_eq!(step_selection(0, 0, isize::MIN), 0);
    assert_eq!(step_selection(usize::MAX, 5, 1), 4);
    assert_eq!(step_selection(usize::MAX, 5, isize::MAX), 4);
    assert_eq!(step_selection(2, 5, isize::MAX), 4);
    assert_eq!(step_selection(2, 5, isize::MIN), 0);
    assert_eq!(step_selection(10, 5, -1), 4);
}
