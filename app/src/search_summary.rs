// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pure search-walk statistics and summary-notice helpers.

use std::path::PathBuf;

use crate::strings::{
    SEARCH_SUMMARY_LIMIT_PREFIX, SEARCH_SUMMARY_LIMIT_SUFFIX, SEARCH_SUMMARY_NON_UTF8_PREFIX,
    SEARCH_SUMMARY_NON_UTF8_SUFFIX, SEARCH_SUMMARY_SKIPPED_LARGE_PREFIX,
    SEARCH_SUMMARY_SKIPPED_LARGE_SUFFIX,
};

/// Global result cap shared by every search root (the per-root fair share and
/// the summary's 「上限 … 件に達しました」 notice both derive from this).
pub(crate) const SEARCH_GLOBAL_CAP: usize = 2_000;

/// Incomplete-search counters collected by the background walk and shown in
/// the result summary (BC09 / BC10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SearchRunStats {
    /// The merged result set reached `SEARCH_GLOBAL_CAP`.
    pub(crate) limit_reached: bool,
    /// Files skipped because they exceeded 1 MiB.
    pub(crate) skipped_large_files: usize,
    /// Files that could not be searched exactly because they are not UTF-8.
    pub(crate) non_utf8_files: usize,
    /// Roots the walk actually entered. The cap or cancellation can leave the
    /// remaining roots untouched, so the summary must not show all roots (BH17).
    pub(crate) walked_roots: usize,
}

/// Number of roots a completed search reports in its scope label (BH17).
/// A capped or cancelled walk leaves the tail of `active_roots` untouched, so
/// the walked count wins whenever the walk actually entered a root; the active
/// list is only the fallback for sessions that recorded no walk stats. Pure so
/// the "3 active roots, 2 walked" case is directly unit-testable.
pub(crate) fn walked_root_count(stats: SearchRunStats, active_roots: usize) -> usize {
    if stats.walked_roots > 0 {
        stats.walked_roots
    } else {
        active_roots
    }
}

/// Only the prefix of `active_roots` the walk actually entered is eligible as
/// a result origin; a capped/cancelled walk leaves the tail untouched (BH17).
pub(crate) fn walked_search_roots(roots: &[PathBuf], stats: SearchRunStats) -> &[PathBuf] {
    &roots[..walked_root_count(stats, roots.len()).min(roots.len())]
}

/// Build the incomplete-search part of the result summary. Kept as a pure
/// function so the exact wording is unit-testable without a GPUI context.
pub(crate) fn search_summary_notices(stats: SearchRunStats) -> String {
    let mut notices = String::new();
    if stats.limit_reached {
        notices.push_str(&format!(
            "{SEARCH_SUMMARY_LIMIT_PREFIX}{SEARCH_GLOBAL_CAP}{SEARCH_SUMMARY_LIMIT_SUFFIX}"
        ));
    }
    if stats.skipped_large_files > 0 {
        notices.push_str(&format!(
            "{SEARCH_SUMMARY_SKIPPED_LARGE_PREFIX}{}{SEARCH_SUMMARY_SKIPPED_LARGE_SUFFIX}",
            stats.skipped_large_files
        ));
    }
    if stats.non_utf8_files > 0 {
        notices.push_str(&format!(
            "{SEARCH_SUMMARY_NON_UTF8_PREFIX}{}{SEARCH_SUMMARY_NON_UTF8_SUFFIX}",
            stats.non_utf8_files
        ));
    }
    notices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_summary_reports_incomplete_walks() {
        assert_eq!(search_summary_notices(SearchRunStats::default()), "");
        let all = search_summary_notices(SearchRunStats {
            limit_reached: true,
            skipped_large_files: 3,
            non_utf8_files: 2,
            walked_roots: 2,
        });
        assert_eq!(
            all,
            "（上限 2000 件に達しました）（1MiB 超の 3 ファイルを除外）（非 UTF-8 のため 2 件を正確に検索できませんでした）"
        );
        assert!(search_summary_notices(SearchRunStats {
            limit_reached: false,
            skipped_large_files: 1,
            non_utf8_files: 0,
            walked_roots: 1,
        })
        .contains("1MiB 超の 1 ファイルを除外"));
        assert!(search_summary_notices(SearchRunStats {
            limit_reached: false,
            skipped_large_files: 0,
            non_utf8_files: 1,
            walked_roots: 1,
        })
        .contains("非 UTF-8 のため 1 件を正確に検索できませんでした"));
    }

    #[test]
    fn search_scope_label_counts_walked_roots_not_active_roots() {
        use gfe_core::search::SearchScope;

        let stats = SearchRunStats {
            walked_roots: 2,
            ..SearchRunStats::default()
        };
        assert_eq!(walked_root_count(stats, 3), 2);
        let label = format!(
            "・{}（{} 箇所）",
            SearchScope::OpenTabs.label(),
            walked_root_count(stats, 3)
        );
        assert_eq!(label, "・開いているタブ（2 箇所）");
        assert_eq!(walked_root_count(SearchRunStats::default(), 3), 3);
        assert_eq!(walked_root_count(SearchRunStats::default(), 0), 0);
    }
}
