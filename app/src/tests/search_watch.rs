// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{braced_block_end, production_text, source_region};
// Explicit imports only: the crate-root `use gpui_kit::*` would shadow the
// built-in `#[test]` attribute if pulled in via `use crate::*`.
use crate::{
    clear_rescan_failure_after_successful_read, Explorer, SEARCH_GLOBAL_CAP, STATUS_RESCAN_FAILED,
};
use std::path::PathBuf;

// AA01(a): F5 success is a fresh read too. `reload` cannot be driven
// headlessly (it needs a live GPUI Context), so pin the call site in source
// and exercise the exact status transition with the shared helper above.
#[test]
fn f5_reload_success_clears_the_held_rescan_failure() {
    let source = include_str!("../loading.rs");
    let reload = source_region(
        source,
        "    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_load_error(",
    );
    let ok = reload
        .find("Ok(entries) => {")
        .expect("reload success branch missing");
    let err = reload[ok..]
        .find("Err(error) => {")
        .map(|offset| ok + offset)
        .expect("reload error branch missing");
    let ok_branch = &reload[ok..err];
    assert!(
        ok_branch.contains(concat!("clear_rescan_failure_", "after_successful_read")),
        "F5 success must clear the held failure; Ok branch was:\n{ok_branch}"
    );

    let mut status = format!("{STATUS_RESCAN_FAILED}: permission denied");
    assert!(clear_rescan_failure_after_successful_read(&mut status));
    assert_eq!(status, "");
}

// AA01(b): a successful reconcile with an unchanged fingerprint has
// changed=false AND clear_error=false, so it never enters the
// `should_apply_loaded_on_reconcile` branch. The clear must therefore sit
// after that branch, not inside it.
#[test]
fn no_change_reconcile_success_clears_the_held_rescan_failure() {
    use crate::should_apply_loaded_on_reconcile;

    let source = include_str!("../watch_reconcile.rs");
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    let guard = reconcile
        .find("if applied {")
        .expect("reconcile apply guard missing");
    let open = guard
        + reconcile[guard..]
            .find('{')
            .expect("reconcile apply guard body missing");
    let after_guard = &reconcile[braced_block_end(reconcile, open)..];
    assert!(
        after_guard.contains(concat!("clear_rescan_failure_", "after_successful_read")),
        "a no-change successful reconcile must clear outside the apply guard; tail was:\n{after_guard}"
    );

    // The exact flag combination that used to skip the clear.
    assert!(!should_apply_loaded_on_reconcile(false, false));
    let mut status = format!("{STATUS_RESCAN_FAILED}: read failed");
    assert!(clear_rescan_failure_after_successful_read(&mut status));
    assert_eq!(status, "");
}

// AS04: F5 in the Search view re-runs the query instead of reloading the
// directory. That success is a successful read too, so it must end the
// F6-36 hold before `apply_search_filter` builds the new result summary.
#[test]
fn search_completion_clears_the_held_rescan_failure() {
    let source = include_str!("../search_controller.rs");
    let run_search = source_region(
        source,
        "    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn apply_search_filter(",
    );
    let ok = run_search
        .find("if this.search.generation != generation {")
        .expect("run_search generation guard missing");
    let clear = run_search[ok..]
        .find(concat!("clear_rescan_failure_", "after_successful_read"))
        .expect("run_search success must clear the held failure");
    let filter = run_search[ok..]
        .find("this.apply_search_filter(cx);")
        .expect("run_search must apply the search filter");
    assert!(
        clear < filter,
        "the clear must precede apply_search_filter, whose guard would keep the failure"
    );

    let mut status = format!("{STATUS_RESCAN_FAILED}: permission denied");
    assert!(clear_rescan_failure_after_successful_read(&mut status));
    assert_eq!(status, "");
}

/// BF22: a superseded completion must not touch the *new* search's task,
/// cancel flag or running flag — that cleanup belongs at the start of the
/// newer run (and in `open_search`), never on the mismatch early return.
#[test]
fn stale_search_completion_does_not_clean_up_the_new_search() {
    let source = include_str!("../search_controller.rs");
    let stale = source_region(
        source,
        "if this.search.generation != generation {",
        "this.search.last_stats = stats;",
    );
    for marker in [
        "task = None",
        "task.take()",
        "running = false",
        "cancel.take()",
    ] {
        assert!(
            !stale.contains(marker),
            "the generation-mismatch early return must not clear the newer search's {marker}"
        );
    }
    let stale_lower = stale.to_lowercase();
    assert!(
        stale_lower.contains("drop the new") && stale_lower.contains("bf22"),
        "the early return must explain that cleanup would drop the new task"
    );
}

// BP07: publishing active_roots at run start let the previous rows be
// badged with the *new* roots during an F5 re-search. Pin the atomic
// publication of roots + stats + entries on the successful completion.
#[test]
fn search_roots_and_stats_are_published_with_completed_results() {
    let source = include_str!("../search_controller.rs");
    let run_search = source_region(
        source,
        "    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn apply_search_filter(",
    );
    let held = run_search
        .find("let published_roots = roots.clone();")
        .expect("new roots must be held until completion");
    let completion = run_search
        .find("if this.search.generation != generation {")
        .expect("generation guard missing");
    let roots = run_search
        .find("this.search.active_roots = published_roots;")
        .expect("roots must be published at completion");
    let stats = run_search
        .find("this.search.last_stats = stats;")
        .expect("stats must be published at completion");
    let rows = run_search
        .find("this.all_entries = entries.into_iter()")
        .expect("results must be published at completion");
    assert!(
        held < completion,
        "roots must be held, not published at start"
    );
    assert!(completion < roots && roots < stats && stats < rows);
    assert!(
        !run_search[..completion].contains("self.search.last_stats = SearchRunStats::default();"),
        "last_stats must describe the visible rows while a new walk runs"
    );
    assert!(
        !run_search[..completion].contains("self.search.active_roots = roots.clone();"),
        "active_roots must not be replaced while old rows are visible"
    );
}

// BP15: both source-badge render sites must go through walked_search_roots
// so a capped / cancelled walk cannot badge a row with a root it never
// entered.
#[test]
fn source_badges_read_walked_roots_at_both_render_sites() {
    let list_view = include_str!("../list_view.rs");
    for (start, end) in [
        (
            "    pub(super) fn list_row(",
            "    pub(super) fn grid_cell(",
        ),
        ("    pub(super) fn grid_cell(", "\n}\n"),
    ] {
        let site = source_region(list_view, start, end);
        assert!(
            site.contains("walked_search_roots(&this.search.active_roots, this.search.last_stats)"),
            "{start} must derive badge roots from the walked-root guard"
        );
        assert!(
            site.contains("source_label_for(&entry, roots)"),
            "{start} must render the badge from the guarded roots"
        );
    }
}

#[test]
fn per_root_cap_is_fair_across_roots() {
    assert_eq!(Explorer::per_root_cap(2000, 0), 2000);
    assert_eq!(Explorer::per_root_cap(2000, 1), 2000);
    assert_eq!(Explorer::per_root_cap(2000, 2), 1000);
    assert_eq!(Explorer::per_root_cap(2000, 4), 500);
    assert_eq!(Explorer::per_root_cap(2000, 10), 200);
    assert_eq!(Explorer::per_root_cap(2000, 100), 20);
}

#[test]
fn capped_roots_get_the_unused_budget_back() {
    // BC08: 5 results in root A, 1000 (the per-root cap) in root B.
    // Only B is capped and can contribute more; A has nothing left.
    let plan = Explorer::plan_root_rescans(&[5, 1000], 1000, SEARCH_GLOBAL_CAP);
    assert_eq!(plan, vec![(1, 1000)]);

    // Only the capped root is revisited when another root still has spare
    // capacity; the non-capped root has nothing more to contribute.
    assert_eq!(
        Explorer::plan_root_rescans(&[1000, 10], 1000, SEARCH_GLOBAL_CAP),
        vec![(0, 1000)]
    );
    // With a larger budget both capped roots are re-walked at their own
    // result offset.
    assert_eq!(
        Explorer::plan_root_rescans(&[1000, 1000], 1000, 3_000),
        vec![(0, 1000), (1, 1000)]
    );
    // No budget left (or no root hit its cap): nothing to do.
    assert!(Explorer::plan_root_rescans(&[1000, 1000], 1000, 2000).is_empty());
    assert!(Explorer::plan_root_rescans(&[5, 7], 1000, SEARCH_GLOBAL_CAP).is_empty());
}

#[test]
fn rescan_counters_are_folded_into_search_summary() {
    // BD06: the first-pass counters alone under-report files that only
    // appear after a root's fair share was consumed. Pin the fold into
    // the summary so a future refactor cannot drop it silently.
    let source = include_str!("../search_controller.rs");
    let needle = concat!("rescan_skipped_large", ".load(Ordering::SeqCst)");
    assert_eq!(source.matches(needle).count(), 1);
    let needle = concat!("rescan_non_utf8", ".load(Ordering::SeqCst)");
    assert_eq!(source.matches(needle).count(), 1);
    // BG04: 以前は `let merged = ...` で領域を切っていたため、
    // SearchRunStats への代入（fold の着地点）が検証されなかった。
    // 終端を `(merged, stats)` まで延ばして代入先も pin する。
    let region = source_region(
        source,
        concat!("let skipped_large", " = Arc::new(AtomicUsize::new(0));"),
        "(merged, stats)",
    );
    assert!(
        region.contains(concat!("let rescan_skipped_large", " = Arc::new")),
        "rescan counters must be allocated alongside the first-pass counters"
    );
    assert!(
        region.contains(concat!("rescan_non_utf8", ".clone()")),
        "re-scans must use their own non-UTF-8 counter"
    );
    // 空白を落として比較し、折り込み式が両カウンタの和であることを固定する。
    // リテラルを concat! で分割しているのは、上の `.load()` 出現回数
    // アサーションがこのテスト自身の文字列を数えないようにするため。
    let folded: String = region.split_whitespace().collect();
    assert!(
        folded.contains(concat!(
            "skipped_large_files:skipped_large.load(Ordering::SeqCst)",
            "+rescan_skipped_large",
            ".load(Ordering::SeqCst),"
        )),
        "the summary must add the re-scan oversized counter to the first-pass one"
    );
    assert!(
        folded.contains(concat!(
            "non_utf8_files:non_utf8.load(Ordering::SeqCst)",
            "+rescan_non_utf8",
            ".load(Ordering::SeqCst),"
        )),
        "the summary must add the re-scan non-UTF-8 counter to the first-pass one"
    );
}

// BH03: the app must hand one shared path set to *every* content walk.
// Without this oracle, deleting `counted_paths: Some(...)` from run_root
// compiles and all tests stay green while re-scans double-count files.
#[test]
fn content_search_walks_share_the_counted_path_set() {
    let source = include_str!("../search_controller.rs");
    let region = source_region(
        source,
        "            let counted_paths = Arc::new(Mutex::new(CountedPaths::default()));",
        "            let mut batches: Vec<Vec<SearchResult>>",
    );
    let setup = region
        .find("let counted_paths")
        .expect("shared counted-path set must be allocated");
    let run_root = region
        .find("let run_root = |root: &PathBuf")
        .expect("run_root closure");
    let wiring = region
        .find(concat!("counted_paths", ": Some(counted_paths.clone()),"))
        .expect("run_root must pass the shared set into content searches");
    assert!(
        setup < run_root && run_root < wiring,
        "allocate the set before run_root and wire it inside run_root"
    );
    assert_eq!(region.matches("CountedPaths::default()").count(), 1);
    assert_eq!(
        region.matches(concat!("counted_paths", ": Some(")).count(),
        1
    );
}

// BH17: a fixture with `walked_roots` does not prove the walk increments
// the counter or that the status side consumes it. Pin both sites.
#[test]
fn walked_roots_is_counted_and_used_by_the_status_summary() {
    let source = include_str!("../search_controller.rs");
    let walk = source_region(
        source,
        "            let mut walked_roots = 0usize;",
        "            (merged, stats)",
    );
    let increment = walk
        .find("walked_roots += 1;")
        .expect("each entered root must be counted");
    let first_walk = walk
        .find("run_root(root, per_root_cap, 0)")
        .expect("first-pass walk");
    let rescans = walk.find("plan_root_rescans(").expect("rescan planning");
    let store = walk.find("walked_roots,").expect("SearchRunStats field");
    assert!(increment < first_walk && first_walk < rescans && rescans < store);

    // The status side reads the count through the pure helper; pin the
    // helper body too so it cannot silently switch to `active_roots`.
    let helper = source_region(
        include_str!("../search_summary.rs"),
        "fn walked_root_count(stats: SearchRunStats, active_roots: usize) -> usize {",
        "/// Build the incomplete-search part of the result summary.",
    );
    assert!(
        helper.contains("stats.walked_roots"),
        "the status helper must prefer the walked-root counter"
    );

    let status = source_region(
        source,
        "    pub(super) fn apply_search_filter(&mut self, cx: &mut Context<Self>) {",
        "    /// BF05: repair the search snapshot after a successful undo/redo.",
    );
    let folded: String = status.split_whitespace().collect();
    assert!(
        folded.contains(concat!(
            "walked_root_count(self.search.last_stats,",
            "self.search.active_roots.len())"
        )),
        "the completed-search label must use the walked-root helper"
    );
}

// BH17: 3 active roots but only 2 walked -> the label reports 2 箇所,
// never the longer active-root list. Also cover the no-stats fallback.
// BK15/BL07: every fingerprint assignment must use the unfiltered
// `all_entries` set, so changing a search filter cannot look like an
// on-disk change to the watcher / reload lost-update guard. Both the
// direct `&self` form and the `&this` form used inside GPUI async callbacks
// are covered, and the two expected counts are pinned so a new assignment
// cannot silently switch back to the filtered set.
#[test]
fn all_fingerprint_assignments_use_all_entries() {
    let source = include_str!("../main.rs");
    let search_source = include_str!("../search_controller.rs");
    let undo_source = include_str!("../undo_controller.rs");
    let watch_source = include_str!("../watch_reconcile.rs");
    let loading_source = include_str!("../loading.rs");
    let production = production_text(source);
    for filtered in [
        concat!("fingerprint(&self.", "entries)"),
        concat!("fingerprint(&this.", "entries)"),
    ] {
        assert_eq!(
            production.matches(filtered).count()
                + search_source.matches(filtered).count()
                + undo_source.matches(filtered).count()
                + watch_source.matches(filtered).count()
                + loading_source.matches(filtered).count(),
            0,
            "no production code may fingerprint the filtered entry set: {filtered}"
        );
    }
    assert_eq!(
        production
            .matches(concat!("fingerprint(&self.", "all_entries)"))
            .count()
            + search_source
                .matches(concat!("fingerprint(&self.", "all_entries)"))
                .count()
            + undo_source
                .matches(concat!("fingerprint(&self.", "all_entries)"))
                .count()
            + watch_source
                .matches(concat!("fingerprint(&self.", "all_entries)"))
                .count()
            + loading_source
                .matches(concat!("fingerprint(&self.", "all_entries)"))
                .count(),
        4,
        "all four direct assignments must fingerprint the unfiltered set"
    );
    assert_eq!(
        production
            .matches(concat!("fingerprint(&this.", "all_entries)"))
            .count()
            + search_source
                .matches(concat!("fingerprint(&this.", "all_entries)"))
                .count()
            + undo_source
                .matches(concat!("fingerprint(&this.", "all_entries)"))
                .count()
            + watch_source
                .matches(concat!("fingerprint(&this.", "all_entries)"))
                .count()
            + loading_source
                .matches(concat!("fingerprint(&this.", "all_entries)"))
                .count(),
        3,
        "all three callback assignments must fingerprint the unfiltered set"
    );
    let filter = source_region(
        search_source,
        "    pub(super) fn apply_search_filter(&mut self, cx: &mut Context<Self>) {",
        "    /// BF05: repair the search snapshot after a successful undo/redo.",
    );
    assert!(
        filter.contains("fingerprint(&self.all_entries)"),
        "apply_search_filter must fingerprint the unfiltered entries"
    );
}

// AZ06: a partially failed reconcile must not be reported as a clean
// success; the shared suffix is appended with the skipped-entry count.
#[test]
fn reconcile_partial_failure_keeps_status_when_entries_were_skipped() {
    use crate::reconcile_partial_failure_status;
    use crate::strings::{RELOAD_WORD, STATUS_PARTIAL_FAILURE_SUFFIX};
    use std::path::PathBuf;

    assert_eq!(reconcile_partial_failure_status(&[]), "");
    let one = reconcile_partial_failure_status(&[PathBuf::from("/tmp/a")]);
    assert!(one.starts_with(RELOAD_WORD), "{one}");
    assert!(one.contains(STATUS_PARTIAL_FAILURE_SUFFIX), "{one}");
    assert!(one.contains("1 件"), "{one}");
    let two = reconcile_partial_failure_status(&[PathBuf::from("/tmp/a"), PathBuf::from("/tmp/b")]);
    assert!(two.contains("2 件"), "{two}");
    assert_ne!(one, two, "the skipped count must be part of the status");

    let source = include_str!("../watch_reconcile.rs");
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(",
        "    pub(super) fn spawn_watch_loop(",
    );
    assert!(
        reconcile.contains("reconcile_partial_failure_status(&failed)"),
        "the reconcile success branch must keep a partial-failure status"
    );
}

// AS02: a watch incremental rewrites `all_entries` without advancing
// `generation`, so the generation guard alone lets a stale reconcile
// snapshot erase the watcher's row. Pin both the capture and the re-check.
#[test]
fn reconcile_snapshot_requires_an_unchanged_listing_revision() {
    use crate::listing_revision_is_current;

    assert!(listing_revision_is_current(4, 4));
    assert!(!listing_revision_is_current(5, 4));
    assert!(!listing_revision_is_current(4, 5));

    let source = include_str!("../watch_reconcile.rs");
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    assert!(
        reconcile.contains("let listing_revision = self.listing_revision;"),
        "reconcile must capture the listing revision when it dispatches"
    );
    assert!(
        reconcile.contains("listing_revision_is_current(this.listing_revision, listing_revision)"),
        "reconcile must re-check the revision before applying its snapshot"
    );
    // Advancing `generation` on a watch incremental would break the AS17
    // deferred-reload flag, so the watch loop must not do it.
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        !watch.contains("this.generation = "),
        "watch incrementals must not advance generation"
    );
}

// AS17: a deferred reload belongs to the generation that was loading when
// the watch event landed; a later load must not consume a stale flag.
#[test]
fn deferred_reload_is_consumed_only_by_its_own_generation() {
    use crate::should_reload_after_load;

    assert!(should_reload_after_load(Some(7), 7));
    assert!(!should_reload_after_load(None, 7));
    assert!(!should_reload_after_load(Some(6), 7));
    assert!(!should_reload_after_load(Some(8), 7));

    let source = include_str!("../loading.rs");
    let reload = source_region(
        source,
        "    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_load_error(",
    );
    assert!(
        reload.contains("self.needs_reload_after_load = None;"),
        "bumping generation in reload must drop a stale deferred flag"
    );
    let set_error = source_region(
        source,
        "    pub(super) fn set_load_error(",
        "    pub(super) fn reload_trash(",
    );
    assert!(
        set_error.contains("self.needs_reload_after_load = None;"),
        "error_state_with_fresh_generation also advances generation"
    );
}

// AS03: the error branch writes a status, but it is still a directory
// reconcile result. Without the success branch's view guard, Ctrl+F during
// the read lets RESCAN_FAILED overwrite the Search view's status.
#[test]
fn reconcile_error_branch_uses_the_same_view_guard() {
    let source = include_str!("../watch_reconcile.rs");
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    let err = reconcile
        .find("Err(error) => {")
        .expect("reconcile error branch missing");
    let open = err
        + reconcile[err..]
            .find('{')
            .expect("reconcile error branch body missing");
    let err_branch = &reconcile[err..braced_block_end(reconcile, open)];
    assert!(
        err_branch.contains("should_apply_reconcile"),
        "error branch must check the view before writing RESCAN_FAILED"
    );
    assert!(
        err_branch.contains("reconcile_token_matches(&this.reconcile_in_flight")
            && err_branch.contains("this.reconcile_in_flight = None;"),
        "the in-flight token must still be released on the error path"
    );
}

// AU05: Search forbids reconcile/reload, so dropping a Created/Modified
// batch without a stale notice leaves no recovery path at all.
#[test]
fn search_watch_marks_stale_for_any_non_removed_event() {
    use crate::search_view_watch_needs_stale;
    use crate::watcher::FsEvent;

    let gone = PathBuf::from("/tmp/gone.txt");
    assert!(!search_view_watch_needs_stale(&[]));
    assert!(!search_view_watch_needs_stale(&[FsEvent::Removed(vec![
        gone.clone()
    ])]));
    assert!(search_view_watch_needs_stale(&[FsEvent::Created(vec![
        gone.clone()
    ])]));
    assert!(search_view_watch_needs_stale(&[FsEvent::Modified(vec![
        gone.clone()
    ])]));
    assert!(search_view_watch_needs_stale(&[FsEvent::Rescan]));
    assert!(search_view_watch_needs_stale(&[FsEvent::Renamed {
        from: None,
        to: Some(gone.clone()),
    }]));
    assert!(search_view_watch_needs_stale(&[
        FsEvent::Removed(vec![gone]),
        FsEvent::Created(vec![PathBuf::from("/tmp/new.txt")]),
    ]));

    let source = include_str!("../watch_reconcile.rs");
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        watch.contains("search_view_watch_needs_stale(&batch)"),
        "the Search branch must use the pure predicate"
    );
    assert!(
        watch.contains("reconcile_aware_status(&this.status, summary)"),
        "the stale notice must keep the held RESCAN_FAILED guard"
    );
}

// AZ01: a deleted directory must invalidate cached results below it, not
// only results whose path matches the Removed event exactly.
#[test]
fn removed_path_covers_result_exact_ancestor_and_unrelated() {
    use crate::removed_path_covers_result;
    use std::path::Path;

    let cases = [
        // label, removed, result, expected
        ("exact", "/tmp/sub/a.txt", "/tmp/sub/a.txt", true),
        ("ancestor", "/tmp/sub", "/tmp/sub/a.txt", true),
        ("unrelated sibling", "/tmp/sub", "/tmp/other/a.txt", false),
        ("component prefix", "/tmp/sub", "/tmp/sub2/a.txt", false),
        (
            "child cannot cover parent",
            "/tmp/sub/a.txt",
            "/tmp/sub",
            false,
        ),
    ];
    for (label, removed, result, expected) in cases {
        assert_eq!(
            removed_path_covers_result(Path::new(removed), Path::new(result)),
            expected,
            "{label}: removed={removed} result={result}"
        );
    }

    let source = include_str!("../watch_reconcile.rs");
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        watch.contains("removed_path_covers_result(path, &entry.path)"),
        "the Search branch must prune descendant results via the pure helper"
    );
}

// AZ02: only a Removed event naming a watched root may invalidate the
// watcher; unrelated removals and other event kinds must not re-arm it.
#[test]
fn removed_hits_watched_matches_only_watched_roots() {
    use crate::removed_hits_watched;
    use crate::watcher::FsEvent;

    let cwd = PathBuf::from("/tmp/work");
    let parent = PathBuf::from("/tmp");
    let watched = vec![cwd.clone(), parent.clone()];
    assert!(removed_hits_watched(
        &[FsEvent::Removed(vec![cwd.clone()])],
        &watched
    ));
    assert!(removed_hits_watched(
        &[FsEvent::Removed(vec![parent.clone()])],
        &watched
    ));
    assert!(!removed_hits_watched(&[], &watched));
    assert!(!removed_hits_watched(
        &[FsEvent::Removed(vec![PathBuf::from("/tmp/other")])],
        &watched
    ));
    assert!(!removed_hits_watched(
        &[FsEvent::Modified(vec![cwd.clone()])],
        &watched
    ));

    let source = include_str!("../watch_reconcile.rs");
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        watch.contains("this.rearm_watcher_after_removed_root(&batch, cx)"),
        "the watch loop must re-arm on a removed watched root"
    );
}

// AU08: a bool guard survives reload/navigation and blocks later ticks,
// while its late completion can clear a newer read's guard.
#[test]
fn reconcile_guard_is_bound_to_generation_and_cwd() {
    use std::path::Path;

    use crate::reconcile_token_matches;

    let token = Some((7u64, PathBuf::from("/one")));
    assert!(reconcile_token_matches(&token, 7, Path::new("/one")));
    // Reload bumps the generation; navigation changes the directory.
    assert!(!reconcile_token_matches(&token, 8, Path::new("/one")));
    assert!(!reconcile_token_matches(&token, 7, Path::new("/two")));
    assert!(!reconcile_token_matches(&None, 7, Path::new("/one")));
    // A wrapped generation must not accidentally match an old token.
    assert!(!reconcile_token_matches(
        &Some((0, PathBuf::from("/one"))),
        u64::MAX,
        Path::new("/one")
    ));

    let loading_source = include_str!("../loading.rs");
    let reload = source_region(
        loading_source,
        "    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_load_error(",
    );
    assert!(
        reload.contains("self.reconcile_in_flight = None;"),
        "reload must invalidate the superseded token"
    );
    let tabs_nav_source = include_str!("../tabs_nav.rs");
    let set_cwd = source_region(
        tabs_nav_source,
        "    pub(super) fn set_cwd(&mut self, path: PathBuf, cx: &mut Context<Self>) {",
        "    pub(super) fn navigate_to(",
    );
    assert!(
        set_cwd.contains("self.reconcile_in_flight = None;"),
        "navigation must invalidate the previous directory's token"
    );
    let watch_source = include_str!("../watch_reconcile.rs");
    let reconcile = source_region(
        watch_source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    assert!(
        reconcile.contains("let token = (generation, self.cwd.clone());"),
        "reconcile must capture the (generation, cwd) token"
    );
    assert_eq!(
        reconcile
            .matches("reconcile_token_matches(&this.reconcile_in_flight, token.0, &token.1)")
            .count(),
        2,
        "both success and error completions must verify the token"
    );
}

// AU09: a watch batch dropped during a self-operation must be recovered
// by exactly one unconditional re-read on the next reconcile.
#[test]
fn suppressed_watch_batch_forces_exactly_one_reapply() {
    use crate::should_force_reapply_after_suppressed_watch;

    assert!(should_force_reapply_after_suppressed_watch(
        true, false, false
    ));
    assert!(!should_force_reapply_after_suppressed_watch(
        false, false, false
    ));
    // A fingerprint change or error overlay already forces an apply, so
    // the deferred flag is not needed in those cases.
    assert!(!should_force_reapply_after_suppressed_watch(
        true, true, false
    ));
    assert!(!should_force_reapply_after_suppressed_watch(
        true, false, true
    ));

    let source = include_str!("../watch_reconcile.rs");
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        watch.contains("this.needs_reapply_after_suppressed_watch = true;"),
        "a dropped batch must set the deferred flag"
    );
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    assert!(
        reconcile.contains("this.needs_reapply_after_suppressed_watch = false;"),
        "reconcile must consume the flag once"
    );
    assert!(
        reconcile.contains("} else if forced || (clear_error && !listing_current) {"),
        "a suppressed batch must force a fresh reload without a fingerprint change"
    );
}

// AU20: wrapping must not make an old revision/flag look current again.
#[test]
fn listing_revision_and_deferred_flag_handle_u64_wraparound() {
    use crate::{listing_revision_is_current, should_reload_after_load};

    assert!(listing_revision_is_current(0, 0));
    assert!(listing_revision_is_current(u64::MAX, u64::MAX));
    assert!(!listing_revision_is_current(0, u64::MAX));
    assert!(!listing_revision_is_current(u64::MAX, 0));
    assert!(should_reload_after_load(Some(0), 0));
    assert!(should_reload_after_load(Some(u64::MAX), u64::MAX));
    assert!(!should_reload_after_load(Some(0), u64::MAX));
    assert!(!should_reload_after_load(Some(u64::MAX), 0));
    assert!(!should_reload_after_load(None, 0));

    let source = include_str!("../loading.rs");
    let bump = source_region(
        source,
        "    pub(super) fn bump_listing_revision(&mut self) {",
        "    pub(super) fn apply_loaded(",
    );
    assert!(
        bump.contains("wrapping_add(1)"),
        "the revision counter must wrap explicitly"
    );
}

// AU20: every `all_entries` write site must stay next to a revision bump,
// otherwise a reconcile dispatched earlier can overwrite it.
#[test]
fn all_entries_mutations_stay_pinned_to_listing_revision_bumps() {
    let loading_source = include_str!("../loading.rs");
    let search_source = include_str!("../search_controller.rs");
    let undo_source = include_str!("../undo_controller.rs");
    let watch_source = include_str!("../watch_reconcile.rs");
    let cases: &[(&str, &str, &str, &[&str])] = &[
        (
            loading_source,
            "    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn set_load_error(",
            &["this.all_entries.clear();"],
        ),
        (
            loading_source,
            "    pub(super) fn reload_trash(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn enter_trash(&mut self, cx: &mut Context<Self>) {",
            &[
                "this.all_entries.clear();",
                "self.all_entries = entries.clone();",
            ],
        ),
        (
            loading_source,
            "    pub(super) fn apply_loaded(&mut self, entries: Vec<Entry>, generation: u64) -> bool {",
            "    pub(super) fn rebuild_view(",
            &["self.all_entries = entries;"],
        ),
        (
            watch_source,
            "    pub(super) fn spawn_watch_loop(",
            "    pub(super) fn spawn_reconcile_loop(",
            &[
                ".retain(|entry| !covered.contains(&entry.path));",
                ".retain(|entry| !diff.removed.contains(&entry.path));",
                "this.all_entries.push(entry);",
            ],
        ),
        (
            undo_source,
            "    pub(super) fn trash_paths(",
            "    // ------------------------------------------------------------------- trash",
            &[".retain(|entry| !trashed.contains(&entry.path));"],
        ),
        (
            search_source,
            "    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn apply_search_filter(",
            &["this.all_entries = entries.into_iter().map(|result| result.entry).collect();"],
        ),
        // BG18: the undo/redo Search patch also rewrites `all_entries`.
        (
            search_source,
            "    pub(super) fn refresh_search_after_undo_redo(",
            "    pub(super) fn clear_search(",
            &[
                ".retain(|entry| !removed.contains(&entry.path));",
                "self.all_entries.push(entry);",
            ],
        ),
    ];
    for (src, start, end, writes) in cases {
        let region = source_region(src, start, end);
        assert!(
            region.contains("bump_listing_revision()"),
            "{start} mutates all_entries without bumping the listing revision"
        );
        for write in *writes {
            assert!(
                region.contains(write),
                "{start} lost its mutation site {write:?}"
            );
        }
    }
}

// F6-09: the shared operation sentinel must survive overlapping
// completion handlers and must be observable by every action, not only
// paste/copy (trash, undo, redo, restore and rename share it now).

// F6-18: the properties metadata read now runs on the background executor.
// These tests exercise the exact snapshot function that got moved, so the
// dialog keeps showing the same values after the offload.

#[test]
fn bm10_directory_name_filter_reuses_filter_and_sort() {
    use crate::directory_view_entries;
    use gfe_core::model::SortSpec;
    let entry = |name: &str| crate::Entry {
        name: name.into(),
        name_text: name.to_string(),
        sort_key: name.to_lowercase(),
        path: PathBuf::from(format!("/tmp/{name}")),
        is_dir: false,
        is_file: false,
        is_symlink: false,
        size: 1,
        modified: None,
    };
    let all = vec![entry("alpha.txt"), entry("beta.md"), entry(".hidden-alpha")];
    let order = SortSpec::default().order();
    let names = |entries: Vec<crate::Entry>| {
        entries
            .iter()
            .map(|entry| entry.name_text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(directory_view_entries(&all, true, order, Some("ALP"))),
        vec![".hidden-alpha".to_string(), "alpha.txt".to_string()]
    );
    assert_eq!(
        names(directory_view_entries(&all, true, order, None)),
        vec![
            ".hidden-alpha".to_string(),
            "alpha.txt".to_string(),
            "beta.md".to_string()
        ]
    );
    assert_eq!(
        names(directory_view_entries(&all, false, order, Some("alpha"))),
        vec!["alpha.txt".to_string()]
    );

    let source = include_str!("../loading.rs");
    let rebuild = source_region(
        source,
        "    pub(super) fn rebuild_view(",
        "    pub(super) fn watched_dirs(",
    );
    assert!(rebuild.contains("directory_view_entries("));
    assert!(rebuild.contains("dir_name_filter_text"));
    let filter = source_region(
        include_str!("../list_ops.rs"),
        "fn directory_view_entries(",
        "#[cfg(test)]",
    );
    assert!(filter.contains("filter_results("));
    assert!(filter.contains("visible_entries("));
}
