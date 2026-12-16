// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`scope_tests`) for `crate::search`.

use super::*;
use std::fs;
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gpui-fe-scope-{tag}-{}-{}",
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
fn search_roots_dedupes_and_filters_missing() {
    let dir = scratch("roots");
    let a = dir.join("a");
    let b = dir.join("b");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    let missing = dir.join("missing");
    let resolved = search_roots(
        SearchScope::OpenTabs,
        &dir,
        &[a.clone(), b.clone(), a.clone(), missing],
        &[],
    );
    assert_eq!(resolved.roots, vec![a, b]);
    assert!(!resolved.fell_back_to_cwd);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn search_roots_dedupes_alternative_spellings_of_one_directory() {
    let dir = scratch("roots-alias");
    let real = dir.join("real");
    fs::create_dir_all(&real).unwrap();
    let dot_alias = real.join(".");
    #[cfg(unix)]
    let symlink_alias = dir.join("link-to-real");

    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, &symlink_alias).unwrap();

    // Positive controls: both aliases really are directories and the
    // symlink is a distinct path, so the dedupe below is non-vacuous.
    assert!(dot_alias.is_dir());
    #[cfg(unix)]
    {
        assert!(symlink_alias.is_dir());
        assert_ne!(symlink_alias, real);
    }

    let mut candidates = vec![real.clone(), dot_alias];
    #[cfg(unix)]
    candidates.push(symlink_alias);

    let resolved = search_roots(SearchScope::OpenTabs, &dir, &candidates, &[]);
    assert_eq!(
        resolved.roots.len(),
        1,
        "canonicalize must collapse dir, dir/. and the symlink: {:?}",
        resolved.roots
    );
    // The first spelling wins; all candidates map to the same real path.
    assert_eq!(resolved.roots, vec![real]);
    assert!(!resolved.fell_back_to_cwd);

    // The canonicalize-failure fallback key (`unwrap_or_else(|_| path.clone())`)
    // is intentionally not forced here: `search_roots` first requires
    // `path.is_dir()`, and every deterministic way to make `canonicalize`
    // fail (missing path, dangling link, ELOOP, invalid bytes) also makes
    // `is_dir()` fail. Reaching it needs a filesystem race or a production
    // test seam, so it is reported as deferred instead of refactored.
    let _ = fs::remove_dir_all(&dir);
}

/// BH11: a child root is already covered by its parent's walk. Keeping both
/// would spend two shares of the global result budget on the same files.
#[test]
fn search_roots_drops_roots_contained_in_another_root() {
    let dir = scratch("roots-nested");
    let parent = dir.join("parent");
    let child = parent.join("child");
    let sibling = dir.join("sibling");
    fs::create_dir_all(&child).unwrap();
    fs::create_dir_all(&sibling).unwrap();

    // The child is listed first on purpose: containment must win over
    // candidate order.
    let resolved = search_roots(
        SearchScope::OpenTabs,
        &dir,
        &[child, parent.clone(), sibling.clone()],
        &[],
    );
    assert_eq!(resolved.roots, vec![parent, sibling]);
    assert!(!resolved.fell_back_to_cwd);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn search_roots_falls_back_to_cwd_when_empty() {
    let dir = scratch("fallback");
    let resolved = search_roots(SearchScope::Bookmarks, &dir, &[], &[]);
    assert_eq!(resolved.roots, vec![dir.clone()]);
    assert!(resolved.fell_back_to_cwd);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn search_roots_current_scope_is_not_marked_as_fallback() {
    let dir = scratch("current");
    let resolved = search_roots(SearchScope::Current, &dir, &[], &[]);
    assert_eq!(resolved.roots, vec![dir.clone()]);
    assert!(!resolved.fell_back_to_cwd);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn search_roots_current_scope_keeps_a_missing_cwd_without_a_fallback() {
    // A non-existent cwd is filtered out like any other candidate, but the
    // Current scope must still search the path the user is standing in and
    // must not report it as a fallback to elsewhere.
    let dir = scratch("current-missing");
    let missing = dir.join("gone");
    let resolved = search_roots(SearchScope::Current, &missing, &[], &[]);
    assert_eq!(resolved.roots, vec![missing]);
    assert!(!resolved.fell_back_to_cwd);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn merge_search_results_dedupes_by_path_and_caps() {
    let p1 = PathBuf::from("/tmp/a");
    let p2 = PathBuf::from("/tmp/b");
    let e = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_os_string();
        SearchResult {
            match_line: None,
            entry: Entry {
                name_text: name.to_string_lossy().into_owned(),
                sort_key: name.to_string_lossy().to_lowercase(),
                name,
                path: path.clone(),
                is_dir: false,
                is_file: false,
                is_symlink: false,
                size: 0,
                modified: None,
            },
        }
    };
    let merged = merge_search_results(vec![vec![e(&p1), e(&p2)], vec![e(&p1)]], 10);
    let paths: Vec<_> = merged
        .iter()
        .map(|result| result.entry.path.clone())
        .collect();
    assert_eq!(paths, vec![p1.clone(), p2.clone()]);
    let capped = merge_search_results(vec![vec![e(&p1), e(&p2)]], 1);
    assert_eq!(capped.len(), 1);
}

#[test]
fn merge_search_results_sorts_by_path_when_cap_is_hit() {
    let p1 = PathBuf::from("/tmp/a");
    let p2 = PathBuf::from("/tmp/z");
    let e = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_os_string();
        SearchResult {
            match_line: None,
            entry: Entry {
                name_text: name.to_string_lossy().into_owned(),
                sort_key: name.to_string_lossy().to_lowercase(),
                name,
                path: path.clone(),
                is_dir: false,
                is_file: false,
                is_symlink: false,
                size: 0,
                modified: None,
            },
        }
    };
    // Unordered batch reaching the cap: the final sort must still run.
    let capped = merge_search_results(vec![vec![e(&p2), e(&p1)]], 2);
    let paths: Vec<_> = capped
        .iter()
        .map(|result| result.entry.path.clone())
        .collect();
    assert_eq!(paths, vec![p1, p2]);
}

/// BD15/BC: a merge that actually dropped a result reports it, while an
/// exact-fit merge stays quiet. The wrapper must keep the old behaviour.
#[test]
fn merge_search_results_capped_reports_a_truncated_merge() {
    use super::merge_search_results_capped;
    use std::sync::atomic::Ordering;

    let p1 = PathBuf::from("/tmp/a");
    let p2 = PathBuf::from("/tmp/b");
    let e = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_os_string();
        SearchResult {
            match_line: None,
            entry: Entry {
                name_text: name.to_string_lossy().into_owned(),
                sort_key: name.to_string_lossy().to_lowercase(),
                name,
                path: path.clone(),
                is_dir: false,
                is_file: false,
                is_symlink: false,
                size: 0,
                modified: None,
            },
        }
    };

    let exact_flag = AtomicBool::new(false);
    let exact = merge_search_results_capped(vec![vec![e(&p1)]], 1, &exact_flag);
    assert_eq!(exact.len(), 1);
    assert!(!exact_flag.load(Ordering::SeqCst));

    let over_flag = AtomicBool::new(false);
    let over = merge_search_results_capped(vec![vec![e(&p1), e(&p2)]], 1, &over_flag);
    assert_eq!(over.len(), 1);
    assert!(
        over_flag.load(Ordering::SeqCst),
        "the merge dropped a result, so the flag must be set before its break"
    );

    // BG03/BG11: de-duplicate *before* testing the cap. A batch whose only
    // overflow is a repeat of an already-collected path drops nothing.
    let dup_flag = AtomicBool::new(false);
    let dup = merge_search_results_capped(vec![vec![e(&p1)], vec![e(&p1)]], 1, &dup_flag);
    assert_eq!(dup.len(), 1);
    assert!(
        !dup_flag.load(Ordering::SeqCst),
        "an overflow consisting only of duplicates must not report truncation"
    );

    // The same overflow followed by a genuinely new path must still report
    // it, so the fix cannot simply stop flagging capped batches.
    let dup_then_new_flag = AtomicBool::new(false);
    let dup_then_new = merge_search_results_capped(
        vec![vec![e(&p1)], vec![e(&p1), e(&p2)]],
        1,
        &dup_then_new_flag,
    );
    assert_eq!(dup_then_new.len(), 1);
    assert!(
        dup_then_new_flag.load(Ordering::SeqCst),
        "a new path past the cap must report truncation even after duplicates"
    );
}
