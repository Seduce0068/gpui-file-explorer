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
