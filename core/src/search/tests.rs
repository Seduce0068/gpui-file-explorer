// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`tests`) for `crate::search`.

use super::*;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gpui-fe-search-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn normalized_query_handles_empty_whitespace_and_case() {
    assert_eq!(normalized_query(""), None);
    assert_eq!(normalized_query("   "), None);
    assert_eq!(normalized_query(" \t\n\r "), None);
    assert_eq!(normalized_query("  Foo  ").as_deref(), Some("foo"));
    assert_eq!(normalized_query("README.md").as_deref(), Some("readme.md"));
    assert_eq!(
        normalized_query("  MIXED Case  ").as_deref(),
        Some("mixed case")
    );
}

#[test]
fn name_matches_is_case_insensitive() {
    assert!(name_matches("README.md", "readme"));
    assert!(name_matches("notes.txt", "TXT".to_lowercase().as_str()));
    assert!(!name_matches("notes.txt", "readme"));
    // An empty needle would match everything, so callers must filter the
    // query through `normalized_query` before reaching this helper.
    assert!(normalized_query("   ").is_none());
}

#[test]
fn search_by_name_uses_same_normalization_as_helper() {
    let dir = scratch("normalize");
    write(&dir.join("MixedCase.TXT"));
    let cancel = AtomicBool::new(false);
    // Leading/trailing whitespace is trimmed, case is folded.
    assert_eq!(
        names(&search_by_name(
            &dir,
            "  mixedcase  ",
            SearchOptions::default(),
            &cancel
        )),
        vec!["MixedCase.TXT"]
    );
    assert!(search_by_name(&dir, "\t  ", SearchOptions::default(), &cancel).is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn scope_labels_and_empty_query() {
    assert_eq!(SearchScope::Current.label(), "現在のフォルダ");
    assert_eq!(SearchScope::OpenTabs.label(), "開いているタブ");
    assert_eq!(SearchScope::Bookmarks.label(), "ブックマーク");

    let dir = scratch("empty-query");
    let cancel = AtomicBool::new(false);
    assert!(search_by_name(&dir, "", SearchOptions::default(), &cancel).is_empty());
    assert!(search_contents(&dir, "", ContentSearchOptions::default(), &cancel).is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn whitespace_only_query_is_not_a_literal_needle() {
    let dir = scratch("whitespace-query");
    // Both haystacks really contain two consecutive spaces: without
    // trimming, `"  "` would be a literal needle and match both files.
    write(&dir.join("name  with  gaps.txt"));
    fs::write(dir.join("content.txt"), b"value  with  double spaces\n").unwrap();
    let cancel = AtomicBool::new(false);

    // The fixtures are discoverable with a normal query (non-vacuous).
    assert_eq!(
        names(&search_by_name(
            &dir,
            "gaps",
            SearchOptions::default(),
            &cancel
        )),
        vec!["name  with  gaps.txt"]
    );
    assert_eq!(
        names(&search_contents(
            &dir,
            "double spaces",
            ContentSearchOptions::default(),
            &cancel
        )),
        vec!["content.txt"]
    );

    assert!(
        search_by_name(&dir, "  ", SearchOptions::default(), &cancel).is_empty(),
        "a whitespace-only name query must not match literal double spaces"
    );
    assert!(
        search_contents(&dir, "  ", ContentSearchOptions::default(), &cancel).is_empty(),
        "a whitespace-only content query must not match literal double spaces"
    );

    let _ = fs::remove_dir_all(&dir);
}

fn write(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, b"x").unwrap();
}

fn names(results: &[SearchResult]) -> Vec<String> {
    results
        .iter()
        .map(|result| result.entry.name_text.clone())
        .collect()
}

#[test]
fn finds_nested_matches_case_insensitively() {
    let dir = scratch("nested");
    write(&dir.join("Alpha.txt"));
    write(&dir.join("sub/beta.TXT"));
    write(&dir.join("sub/deeper/gamma.md"));

    let found = search_by_name(
        &dir,
        "txt",
        SearchOptions::default(),
        &AtomicBool::new(false),
    );
    assert_eq!(names(&found), vec!["Alpha.txt", "beta.TXT"]);
    assert!(found.iter().all(|result| !result.entry.is_dir));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hidden_entries_are_skipped_by_default() {
    let dir = scratch("hidden");
    write(&dir.join("visible.txt"));
    write(&dir.join(".hidden.txt"));
    write(&dir.join(".hiddendir/inside.txt"));

    let found = search_by_name(
        &dir,
        "txt",
        SearchOptions::default(),
        &AtomicBool::new(false),
    );
    assert_eq!(names(&found), vec!["visible.txt"]);

    let options = SearchOptions {
        include_hidden: true,
        ..Default::default()
    };
    let found = search_by_name(&dir, "txt", options, &AtomicBool::new(false));
    // BO16: compare the whole ordered list, not just its length, so a
    // missing/extra match or a changed sort order is detected.
    assert_eq!(
        names(&found),
        vec![".hidden.txt", "inside.txt", "visible.txt"]
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn does_not_follow_symlinked_directories() {
    let dir = scratch("symlink");
    // Fixture OUTSIDE the search root: the walk must never escape `root`.
    // This is a non-vacuous exclusion check on every platform.
    let outside = dir.join("outside");
    write(&outside.join("secret.txt"));
    let root = dir.join("root");
    fs::create_dir_all(&root).unwrap();
    // Positive control: the query really matches a visible in-root file,
    // so the exclusions below are meaningful rather than vacuous.
    write(&root.join("secret-own.txt"));
    // Hidden in-root match: excluded by the hidden filter everywhere.
    write(&root.join(".secret-hidden.txt"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link-to-outside")).unwrap();

    let found = search_by_name(
        &root,
        "secret",
        SearchOptions::default(),
        &AtomicBool::new(false),
    );
    // Verified on all platforms: only the visible in-root match is
    // returned. `outside/secret.txt` is out of scope and
    // `.secret-hidden.txt` is hidden. On Unix the symlink is not followed,
    // so `secret.txt` is absent even though the link lives in `root`.
    assert_eq!(names(&found), vec!["secret-own.txt"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn respects_max_results_and_depth() {
    let dir = scratch("limits");
    for index in 0..10 {
        write(&dir.join(format!("match-{index}.txt")));
    }
    let options = SearchOptions {
        max_results: 3,
        ..Default::default()
    };
    let found = search_by_name(&dir, "match", options, &AtomicBool::new(false));
    assert_eq!(found.len(), 3);

    let nested = scratch("depth");
    write(&nested.join("one.txt"));
    write(&nested.join("a/two.txt"));
    write(&nested.join("a/b/three.txt"));
    let options = SearchOptions {
        max_depth: 1,
        ..Default::default()
    };
    let found = search_by_name(&nested, "txt", options, &AtomicBool::new(false));
    assert_eq!(names(&found), vec!["two.txt", "one.txt"]);

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&nested);
}

#[test]
fn cancellation_returns_early() {
    let dir = scratch("cancel");
    write(&dir.join("a.txt"));
    let cancel = AtomicBool::new(true);
    let found = search_by_name(&dir, "txt", SearchOptions::default(), &cancel);
    assert!(found.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn skip_continues_after_an_already_collected_batch() {
    let dir = scratch("skip");
    for index in 0..5 {
        write(&dir.join(format!("match-{index}.txt")));
    }
    let cancel = AtomicBool::new(false);
    let first = search_by_name(
        &dir,
        "match",
        SearchOptions {
            max_results: 2,
            ..Default::default()
        },
        &cancel,
    );
    assert_eq!(names(&first), vec!["match-0.txt", "match-1.txt"]);
    let rest = search_by_name(
        &dir,
        "match",
        SearchOptions {
            max_results: 2,
            skip: 2,
            ..Default::default()
        },
        &cancel,
    );
    assert_eq!(names(&rest), vec!["match-2.txt", "match-3.txt"]);
    let _ = fs::remove_dir_all(&dir);
}

/// BD15: the cap notice distinguishes "exactly the cap" from "more
/// collectable matches existed", and a skip target is not collectable.
#[test]
fn limit_reached_flags_only_a_collectable_match_past_the_cap() {
    let cancel = AtomicBool::new(false);

    // Exactly three matches: full, but nothing was dropped.
    let exact = scratch("limit-flag-exact");
    for index in 0..3 {
        write(&exact.join(format!("match-{index}.txt")));
    }
    let exact_flag = Arc::new(AtomicBool::new(false));
    let found = search_by_name(
        &exact,
        "match",
        SearchOptions {
            max_results: 3,
            limit_reached: exact_flag.clone(),
            ..Default::default()
        },
        &cancel,
    );
    assert_eq!(found.len(), 3);
    assert!(
        !exact_flag.load(Ordering::SeqCst),
        "exactly at the cap must not report truncation"
    );

    // Four matches with a cap of three: the fourth is a real, collectable
    // match that the cap discards, so the flag must be raised.
    let over = scratch("limit-flag-over");
    for index in 0..4 {
        write(&over.join(format!("match-{index}.txt")));
    }
    let over_flag = Arc::new(AtomicBool::new(false));
    let found = search_by_name(
        &over,
        "match",
        SearchOptions {
            max_results: 3,
            limit_reached: over_flag.clone(),
            ..Default::default()
        },
        &cancel,
    );
    assert_eq!(found.len(), 3);
    assert!(
        over_flag.load(Ordering::SeqCst),
        "a fourth collectable match must report truncation"
    );

    // Only skip targets: nothing was collected and nothing was dropped.
    let skipped = scratch("limit-flag-skip");
    for index in 0..3 {
        write(&skipped.join(format!("match-{index}.txt")));
    }
    let skipped_flag = Arc::new(AtomicBool::new(false));
    let found = search_by_name(
        &skipped,
        "match",
        SearchOptions {
            max_results: 3,
            skip: 3,
            limit_reached: skipped_flag.clone(),
            ..Default::default()
        },
        &cancel,
    );
    assert!(found.is_empty());
    assert!(
        !skipped_flag.load(Ordering::SeqCst),
        "matches consumed by `skip` are not collectable and cannot truncate"
    );

    // skip > cap: five matches, four consumed by `skip`, one collected,
    // nothing left over. The skip targets must not report truncation.
    // (With skip=4/max=1 the no-drop boundary is five, not six: a sixth
    // match is already a collectable result past the cap.)
    let skipped_then_full = scratch("limit-flag-skip-then-full");
    for index in 0..5 {
        write(&skipped_then_full.join(format!("match-{index}.txt")));
    }
    let full_flag = Arc::new(AtomicBool::new(false));
    let found = search_by_name(
        &skipped_then_full,
        "match",
        SearchOptions {
            max_results: 1,
            skip: 4,
            limit_reached: full_flag.clone(),
            ..Default::default()
        },
        &cancel,
    );
    assert_eq!(found.len(), 1);
    assert!(
        !full_flag.load(Ordering::SeqCst),
        "skip targets do not count as dropped results even when skip > cap"
    );

    // One more collectable match past the cap must still report truncation.
    let skipped_then_over = scratch("limit-flag-skip-then-over");
    for index in 0..6 {
        write(&skipped_then_over.join(format!("match-{index}.txt")));
    }
    let over_after_skip_flag = Arc::new(AtomicBool::new(false));
    let found = search_by_name(
        &skipped_then_over,
        "match",
        SearchOptions {
            max_results: 1,
            skip: 4,
            limit_reached: over_after_skip_flag.clone(),
            ..Default::default()
        },
        &cancel,
    );
    assert_eq!(found.len(), 1);
    assert!(
        over_after_skip_flag.load(Ordering::SeqCst),
        "a collectable match past the cap must report truncation after skip"
    );

    for dir in [exact, over, skipped, skipped_then_full, skipped_then_over] {
        let _ = fs::remove_dir_all(&dir);
    }
}
