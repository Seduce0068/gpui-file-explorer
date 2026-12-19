// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`content_tests`) for `crate::search`.

use super::{search_contents, ContentSearchOptions, CountedPaths, SWAP_OPEN_WITH};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gpui-fe-content-{tag}-{}-{}",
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

fn write(path: &PathBuf, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn finds_content_with_line_numbers() {
    let dir = scratch("lines");
    write(&dir.join("a.txt"), b"alpha\nbeta TARGET\ngamma\n");
    write(&dir.join("sub/b.txt"), b"nothing here\n");
    write(&dir.join("sub/c.txt"), b"TARGET first line\n");

    let found = search_contents(
        &dir,
        "target",
        ContentSearchOptions::default(),
        &AtomicBool::new(false),
    );
    let names: Vec<_> = found
        .iter()
        .map(|entry| entry.entry.name_text.clone())
        .collect();
    assert_eq!(names, vec!["a.txt", "c.txt"]);
    assert_eq!(found[0].match_line, Some(2));
    assert_eq!(found[1].match_line, Some(1));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn content_search_respects_max_depth() {
    let dir = scratch("content-depth");
    // Depth 0 (the root) and depth 1 (one directory down) are in scope; a
    // file deeper than that must be skipped even when its content matches.
    write(&dir.join("root.txt"), b"TARGET root\n");
    write(&dir.join("one/level.txt"), b"TARGET level one\n");
    write(&dir.join("one/two/deep.txt"), b"TARGET level two\n");

    let options = ContentSearchOptions {
        max_depth: 1,
        ..Default::default()
    };
    let found = search_contents(&dir, "target", options, &AtomicBool::new(false));
    let names: Vec<_> = found
        .iter()
        .map(|entry| entry.entry.name_text.clone())
        .collect();
    // Non-vacuous: the excluded deep file really holds the needle, so its
    // absence below is caused by the depth cap, not by the fixture data.
    assert_eq!(names, vec!["level.txt", "root.txt"]);
    assert!(!names.iter().any(|name| name == "deep.txt"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn skips_binary_and_oversized_files() {
    let dir = scratch("binary");
    write(&dir.join("binary.bin"), b"TARGET\0\0\0");
    write(&dir.join("big.txt"), b"TARGET but too big");
    write(&dir.join("ok.txt"), b"TARGET ok");

    let options = ContentSearchOptions {
        max_file_size: 10,
        ..Default::default()
    };
    let found = search_contents(&dir, "target", options, &AtomicBool::new(false));
    let names: Vec<_> = found
        .iter()
        .map(|entry| entry.entry.name_text.clone())
        .collect();
    assert_eq!(names, vec!["ok.txt"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn skips_binary_with_nul_after_first_8kib() {
    let dir = scratch("binary-late");
    let mut bytes = vec![b'a'; 8 * 1024];
    bytes.extend_from_slice(b"\nTARGET\0tail");
    write(&dir.join("late.bin"), &bytes);

    let found = search_contents(
        &dir,
        "target",
        ContentSearchOptions::default(),
        &AtomicBool::new(false),
    );
    assert!(found.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nul_after_first_match_discards_result() {
    let dir = scratch("binary-after-match");
    write(
        &dir.join("late-nul.txt"),
        b"TARGET on the first line\nplain second line\nthird\0line\n",
    );
    write(&dir.join("clean.txt"), b"TARGET clean\n");

    let found = search_contents(
        &dir,
        "target",
        ContentSearchOptions::default(),
        &AtomicBool::new(false),
    );
    let names: Vec<_> = found
        .iter()
        .map(|entry| entry.entry.name_text.clone())
        .collect();
    assert_eq!(names, vec!["clean.txt"]);
    assert_eq!(found[0].match_line, Some(1));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn skips_symlinks_and_hidden_entries() {
    let dir = scratch("symlink");
    let root = dir.join("root");
    fs::create_dir_all(&root).unwrap();
    // Fixture OUTSIDE the search root: content search must stay in `root`
    // on every platform (non-vacuous root-confinement control).
    let outside = dir.join("outside");
    write(&outside.join("secret.txt"), b"TARGET outside");
    // Positive control: a visible in-root file with matching content.
    write(&root.join("real.txt"), b"TARGET real");
    // Hidden in-root matches: excluded by default, included on request.
    write(&root.join(".hidden.txt"), b"TARGET hidden");
    write(&root.join(".hidden-dir/inside.txt"), b"TARGET hidden dir");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link-to-outside")).unwrap();

    let found = search_contents(
        &root,
        "target",
        ContentSearchOptions::default(),
        &AtomicBool::new(false),
    );
    let names: Vec<_> = found
        .iter()
        .map(|entry| entry.entry.name_text.clone())
        .collect();
    // Verified everywhere: the visible in-root file is found while hidden
    // entries and the out-of-root file are excluded. On Unix the symlink
    // is skipped, so "secret.txt" never appears even though the link is
    // present in `root`.
    assert_eq!(names, vec!["real.txt"]);

    let options = ContentSearchOptions {
        include_hidden: true,
        ..Default::default()
    };
    let found = search_contents(&root, "target", options, &AtomicBool::new(false));
    let mut names: Vec<_> = found
        .iter()
        .map(|entry| entry.entry.name_text.clone())
        .collect();
    names.sort();
    // Hidden entries now appear; root confinement still holds (no
    // "secret.txt") on all platforms, and the symlink is skipped on Unix.
    assert_eq!(names, vec![".hidden.txt", "inside.txt", "real.txt"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn respects_max_results() {
    let dir = scratch("limit");
    for index in 0..5 {
        write(&dir.join(format!("f{index}.txt")), b"TARGET");
    }
    let options = ContentSearchOptions {
        max_results: 2,
        ..Default::default()
    };
    let found = search_contents(&dir, "target", options, &AtomicBool::new(false));
    assert_eq!(found.len(), 2);
    let _ = fs::remove_dir_all(&dir);
}

/// BD15: content search uses the same "collectable match past the cap"
/// rule as the name walk, including the skip target exclusion.
#[test]
fn content_limit_reached_flags_only_a_dropped_match() {
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    let cancel = AtomicBool::new(false);

    let exact = scratch("content-limit-exact");
    for index in 0..2 {
        write(&exact.join(format!("f{index}.txt")), b"TARGET");
    }
    let exact_flag = Arc::new(AtomicBool::new(false));
    let found = search_contents(
        &exact,
        "target",
        ContentSearchOptions {
            max_results: 2,
            limit_reached: exact_flag.clone(),
            ..Default::default()
        },
        &cancel,
    );
    assert_eq!(found.len(), 2);
    assert!(!exact_flag.load(Ordering::SeqCst));

    let over = scratch("content-limit-over");
    for index in 0..3 {
        write(&over.join(format!("f{index}.txt")), b"TARGET");
    }
    let over_flag = Arc::new(AtomicBool::new(false));
    let found = search_contents(
        &over,
        "target",
        ContentSearchOptions {
            max_results: 2,
            limit_reached: over_flag.clone(),
            ..Default::default()
        },
        &cancel,
    );
    assert_eq!(found.len(), 2);
    assert!(over_flag.load(Ordering::SeqCst));

    let skipped = scratch("content-limit-skip");
    for index in 0..2 {
        write(&skipped.join(format!("f{index}.txt")), b"TARGET");
    }
    let skipped_flag = Arc::new(AtomicBool::new(false));
    let found = search_contents(
        &skipped,
        "target",
        ContentSearchOptions {
            max_results: 2,
            skip: 2,
            limit_reached: skipped_flag.clone(),
            ..Default::default()
        },
        &cancel,
    );
    assert!(found.is_empty());
    assert!(!skipped_flag.load(Ordering::SeqCst));

    for dir in [exact, over, skipped] {
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn cancellation_returns_early() {
    let dir = scratch("cancel");
    write(&dir.join("a.txt"), b"TARGET");
    let cancel = AtomicBool::new(true);
    let found = search_contents(&dir, "target", ContentSearchOptions::default(), &cancel);
    assert!(found.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn already_cancelled_line_loop_returns_none_before_reading_a_match() {
    use super::first_matching_line_in_file;

    let dir = scratch("cancel-line-loop");
    let file = dir.join("match.txt");
    write(&file, b"TARGET on the very first line\nplain second line\n");

    // Positive control: the fixture really has a match on line 1, so the
    // cancelled result below is caused by the flag, not by the file data.
    let live = AtomicBool::new(false);
    assert_eq!(
        first_matching_line_in_file(&file, "target", 1024, &live).unwrap(),
        Some(1)
    );

    // `search_contents` checks cancellation in its outer loops, so a
    // pre-cancelled flag there never reaches the per-line check inside
    // `first_matching_line_in_file`. Calling it directly covers that branch.
    let cancelled = AtomicBool::new(true);
    assert_eq!(
        first_matching_line_in_file(&file, "target", 1024, &cancelled).unwrap(),
        None
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_file_swapped_after_the_metadata_check_is_not_read() {
    let dir = scratch("swap-after-metadata");
    let root = dir.join("root");
    fs::create_dir(&root).unwrap();
    write(&root.join("harmless.txt"), b"nothing to see here\n");
    // Outside the search root, containing the needle. If the walker were
    // to read this after checking `harmless.txt`, it would escape root.
    let outside = dir.join("outside.txt");
    write(&outside, b"TARGET secret outside the root\n");

    // No swap: the ordinary file is searched normally.
    let options = ContentSearchOptions::default();
    let normal = search_contents(&root, "target", options.clone(), &AtomicBool::new(false));
    assert!(normal.is_empty(), "fixture must not match without the swap");

    // Simulate the path being replaced between symlink_metadata and open.
    SWAP_OPEN_WITH.with(|cell| *cell.borrow_mut() = Some(outside.clone()));
    let swapped = search_contents(&root, "target", options.clone(), &AtomicBool::new(false));
    SWAP_OPEN_WITH.with(|cell| *cell.borrow_mut() = None);
    assert!(
        swapped.is_empty(),
        "the opened file's dev/ino differs from the checked path: {swapped:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalid_utf8_without_nul_is_not_a_match() {
    use super::first_matching_line_in_file;

    let dir = scratch("invalid-utf8");
    // A false match under `from_utf8_lossy`: TARGET followed by CP932-ish
    // bytes that become U+FFFD but still leave "target" intact.
    let invalid = dir.join("invalid.txt");
    write(&invalid, b"plain first\nTARGET\xff\xfe\n");
    // Control: a clean line really does match.
    let clean = dir.join("clean.txt");
    write(&clean, b"TARGET clean\n");

    let live = AtomicBool::new(false);
    assert_eq!(
        first_matching_line_in_file(&invalid, "target", 1024, &live).unwrap(),
        None,
        "invalid UTF-8 must be treated as binary"
    );
    assert_eq!(
        first_matching_line_in_file(&clean, "target", 1024, &live).unwrap(),
        Some(1),
        "clean control line must still match"
    );

    let found = search_contents(
        &dir,
        "target",
        ContentSearchOptions::default(),
        &AtomicBool::new(false),
    );
    let names: Vec<_> = found
        .iter()
        .map(|result| result.entry.name_text.clone())
        .collect();
    assert_eq!(names, vec!["clean.txt"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn exact_max_bytes_size_is_not_a_truncated_read() {
    use super::first_matching_line_in_file;

    let dir = scratch("exact-max-bytes");
    let file = dir.join("exact.txt");
    // Exactly max_bytes (8) with an invalid byte in the final line. A
    // naive `bytes.len() == max_bytes` truncation check would allow lossy
    // decoding and report a false match; an exact-size file is complete.
    write(&file, b"TARGET\xff\xff");
    assert_eq!(file.metadata().unwrap().len(), 8);

    let live = AtomicBool::new(false);
    assert_eq!(
        first_matching_line_in_file(&file, "target", 8, &live).unwrap(),
        None,
        "an exact-size file with invalid UTF-8 must not match"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalid_utf8_line_discards_an_earlier_match_and_is_counted() {
    use super::first_matching_line_in_file;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    let dir = scratch("invalid-utf8-discard");
    // A genuine match on line 1 must NOT survive a non-UTF-8 byte on line 2:
    // the whole file is undecodable, so reporting line 1 would search it
    // only partially. The old fixture put TARGET *on* the invalid line and
    // therefore pinned neither the discard nor the caller's counter.
    let invalid = dir.join("invalid.txt");
    write(&invalid, b"TARGET valid first line\nplain \xff\xfe\n");
    // Control: a clean file still matches and must not inflate the counter.
    let clean = dir.join("clean.txt");
    write(&clean, b"TARGET clean\n");

    let live = AtomicBool::new(false);
    assert_eq!(
        first_matching_line_in_file(&invalid, "target", 1024, &live).unwrap(),
        None,
        "an invalid UTF-8 line must discard the preceding valid match"
    );
    assert_eq!(
        first_matching_line_in_file(&clean, "target", 1024, &live).unwrap(),
        Some(1),
        "clean control line must still match"
    );

    let non_utf8 = Arc::new(AtomicUsize::new(0));
    let options = ContentSearchOptions {
        non_utf8_files: Arc::clone(&non_utf8),
        ..ContentSearchOptions::default()
    };
    let found = search_contents(&dir, "target", options, &AtomicBool::new(false));
    let names: Vec<_> = found
        .iter()
        .map(|result| result.entry.name_text.clone())
        .collect();
    assert_eq!(names, vec!["clean.txt"]);
    assert_eq!(
        non_utf8.load(Ordering::SeqCst),
        1,
        "exactly one file must be counted as not valid UTF-8"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// BH03: a re-scan of the same root must not inflate the incomplete-search
/// totals with files the first walk already counted. Only files that the
/// first walk never reached may add to the shared totals.
#[test]
fn rescan_counts_each_skipped_file_only_once() {
    let dir = scratch("rescan-stats");
    // Oversized (> 16 bytes), invalid UTF-8, and plain matches. Sorted
    // order is a-large, b-large, c-bad, d-bad, e.txt, f.txt, g-large,
    // h-bad; the first walk stops at f.txt after finding its second match.
    write(&dir.join("a-large.txt"), b"TARGET 12345678901234567890");
    write(&dir.join("b-large.txt"), b"TARGET 12345678901234567890");
    write(&dir.join("c-bad.txt"), b"TARGET \xff\n");
    write(&dir.join("d-bad.txt"), b"TARGET \xff\n");
    write(&dir.join("e.txt"), b"TARGET\n");
    write(&dir.join("f.txt"), b"TARGET\n");
    write(&dir.join("g-large.txt"), b"TARGET 12345678901234567890");
    write(&dir.join("h-bad.txt"), b"TARGET \xff\n");

    let counted = Arc::new(Mutex::new(CountedPaths::default()));
    let first_large = Arc::new(AtomicUsize::new(0));
    let first_non_utf8 = Arc::new(AtomicUsize::new(0));
    let first = search_contents(
        &dir,
        "target",
        ContentSearchOptions {
            max_file_size: 16,
            max_results: 1,
            skipped_large_files: first_large.clone(),
            non_utf8_files: first_non_utf8.clone(),
            counted_paths: Some(counted.clone()),
            ..Default::default()
        },
        &AtomicBool::new(false),
    );
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].entry.name_text, "e.txt");

    let rescan_large = Arc::new(AtomicUsize::new(0));
    let rescan_non_utf8 = Arc::new(AtomicUsize::new(0));
    let rescan = search_contents(
        &dir,
        "target",
        ContentSearchOptions {
            max_file_size: 16,
            max_results: 1,
            skip: 1,
            skipped_large_files: rescan_large.clone(),
            non_utf8_files: rescan_non_utf8.clone(),
            counted_paths: Some(counted),
            ..Default::default()
        },
        &AtomicBool::new(false),
    );
    assert_eq!(rescan.len(), 1);
    assert_eq!(rescan[0].entry.name_text, "f.txt");

    // Three oversized and three non-UTF-8 files exist; the fold must add
    // up to the real file count, not to the number of walk invocations.
    assert_eq!(
        first_large.load(Ordering::SeqCst) + rescan_large.load(Ordering::SeqCst),
        3
    );
    assert_eq!(
        first_non_utf8.load(Ordering::SeqCst) + rescan_non_utf8.load(Ordering::SeqCst),
        3
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn take_boundary_splitting_multibyte_is_not_treated_as_binary() {
    use super::first_matching_line_in_file;

    let dir = scratch("utf8-boundary");
    let file = dir.join("cut.txt");
    // "TARGET あ" — the 3-byte あ starts at offset 7, so a read capped at
    // 8 bytes cuts it in the middle. That final segment must be decoded
    // lossily instead of being rejected as invalid UTF-8.
    write(&file, "TARGET あ".as_bytes());
    assert_eq!(
        first_matching_line_in_file(&file, "target", 8, &AtomicBool::new(false)).unwrap(),
        Some(1)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cr_only_line_endings_get_logical_line_numbers() {
    let dir = scratch("cr-lines");
    write(&dir.join("cr.txt"), b"alpha\rTARGET here\rmiddle\r");
    let found = search_contents(
        &dir,
        "target",
        ContentSearchOptions::default(),
        &AtomicBool::new(false),
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].match_line, Some(2));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn crlf_counts_as_one_separator() {
    let dir = scratch("crlf-lines");
    write(&dir.join("crlf.txt"), b"alpha\r\nTARGET here\r\nlast\r\n");
    let found = search_contents(
        &dir,
        "target",
        ContentSearchOptions::default(),
        &AtomicBool::new(false),
    );
    assert_eq!(found.len(), 1);
    // If \r\n were counted twice the match would be reported on line 3.
    assert_eq!(found[0].match_line, Some(2));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mixed_lf_and_crlf_line_endings() {
    let dir = scratch("mixed-lines");
    write(&dir.join("mixed.txt"), b"first\nsecond\rTARGET\r\nfourth\n");
    let found = search_contents(
        &dir,
        "target",
        ContentSearchOptions::default(),
        &AtomicBool::new(false),
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].match_line, Some(3));
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn open_content_file_refuses_symlink_without_following() {
    let dir = scratch("open-nofollow");
    let real = dir.join("real.txt");
    write(&real, b"TARGET\n");
    let link = dir.join("link.txt");
    std::os::unix::fs::symlink(&real, &link).unwrap();

    assert!(super::open_content_file(&real).is_ok());
    assert!(super::open_content_file(&link).is_err());

    let _ = fs::remove_dir_all(&dir);
}
