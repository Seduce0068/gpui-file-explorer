// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fuzzy-jump candidate model, scoring, and ranking extracted from `main.rs`
//! (Issue #46).

use crate::model::{parent_dir, Entry};
use crate::{labeled_display_name, tab_label};
use std::path::{Path, PathBuf};

// ------------------------------------------------------------- F6-51 fuzzy jump

/// Where a fuzzy-jump candidate came from. The order also acts as the ranking
/// tie-break priority (earlier variants win an equal score).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FuzzySource {
    Tab,
    Bookmark,
    Recent,
    Ancestor,
    Entry,
}

impl FuzzySource {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Tab => "タブ",
            Self::Bookmark => "ブックマーク",
            Self::Recent => "最近",
            Self::Ancestor => "階層",
            Self::Entry => "ファイル",
        }
    }
}

/// A path offered by the Ctrl+P overlay, together with its display name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FuzzyCandidate {
    pub(crate) path: PathBuf,
    pub(crate) label: String,
    pub(crate) source: FuzzySource,
}

pub(crate) const FUZZY_MAX_RESULTS: usize = 12;
pub(crate) const FUZZY_MAX_ANCESTORS: usize = 8;

/// Case-insensitive subsequence score. `None` means the query is not a
/// subsequence at all; higher scores mean tighter, earlier matches. An exact
/// substring always outranks a scattered subsequence. GPUI-free by design so
/// the ranking can be regression-tested headlessly (F6-51).
pub(crate) fn fuzzy_score(candidate: &str, query: &str) -> Option<i32> {
    let query = query.trim();
    if query.is_empty() {
        return Some(0);
    }
    let haystack = candidate.to_lowercase();
    let needle = query.to_lowercase();
    if let Some(position) = haystack.find(&needle) {
        return Some(100 + needle.chars().count() as i32 * 4 - (position.min(40) / 4) as i32);
    }
    let chars: Vec<char> = haystack.chars().collect();
    let needle_chars: Vec<char> = needle.chars().collect();
    let mut matched = 0usize;
    let mut last: Option<usize> = None;
    let mut score = 0i32;
    for (index, ch) in chars.iter().enumerate() {
        if matched == needle_chars.len() {
            break;
        }
        if *ch != needle_chars[matched] {
            continue;
        }
        score += 10;
        if last == Some(index.saturating_sub(1)) {
            score += 8; // consecutive characters
        }
        if index == 0 || !chars[index - 1].is_alphanumeric() {
            score += 6; // start of a word or an extension
        }
        score -= (index.min(40) / 4) as i32; // earlier matches are better
        last = Some(index);
        matched += 1;
    }
    if matched == needle_chars.len() {
        Some(score)
    } else {
        None
    }
}

/// Build the candidate list from already-cached state only: tabs, bookmarks,
/// recent directories, ancestors of the current directory and the visible
/// entries. No filesystem I/O, so this is a pure, testable projection. The
/// first occurrence of a path wins, giving the priority order its meaning.
pub(crate) fn fuzzy_candidates(
    cwd: &Path,
    tabs: &[PathBuf],
    bookmarks: &[PathBuf],
    recent: &[PathBuf],
    entries: &[Entry],
    labels: &[(PathBuf, String)],
) -> Vec<FuzzyCandidate> {
    let label_for = |path: &Path| -> Option<&str> {
        labels
            .iter()
            .find(|(candidate, _)| candidate == path)
            .map(|(_, label)| label.as_str())
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut push = |path: PathBuf, source: FuzzySource| {
        if path.as_os_str().is_empty() || !seen.insert(path.clone()) {
            return;
        }
        let base = tab_label(&path);
        let label = labeled_display_name(&base, label_for(&path));
        out.push(FuzzyCandidate {
            path,
            label,
            source,
        });
    };
    for path in tabs {
        push(path.clone(), FuzzySource::Tab);
    }
    for path in bookmarks {
        push(path.clone(), FuzzySource::Bookmark);
    }
    for path in recent {
        push(path.clone(), FuzzySource::Recent);
    }
    let mut ancestor = Some(cwd.to_path_buf());
    for _ in 0..FUZZY_MAX_ANCESTORS {
        let Some(path) = ancestor else { break };
        if path.as_os_str().is_empty() {
            break;
        }
        let next = parent_dir(&path);
        let stop = next.as_ref().is_none_or(|parent| parent == &path);
        push(path, FuzzySource::Ancestor);
        if stop {
            break;
        }
        ancestor = next;
    }
    for entry in entries {
        push(entry.path.clone(), FuzzySource::Entry);
    }
    out
}

/// Indices of the best `limit` candidates for `query`. Empty queries keep the
/// source priority order (tabs first) so the overlay is useful even before the
/// user types anything. Ties are broken by source, then insertion order.
pub(crate) fn rank_fuzzy(candidates: &[FuzzyCandidate], query: &str, limit: usize) -> Vec<usize> {
    let mut scored: Vec<(i32, FuzzySource, usize)> = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let label = fuzzy_score(&candidate.label, query);
        let path = fuzzy_score(&candidate.path.to_string_lossy(), query);
        let score = match (label, path) {
            (Some(a), Some(b)) => a.max(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => continue,
        };
        scored.push((score, candidate.source, index));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, _, index)| index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_source_label_covers_every_variant() {
        // Q10: all five `FuzzySource` arms are asserted in one table so a new
        // variant without a label (or a changed label) fails this test.
        let cases = [
            (FuzzySource::Tab, "タブ"),
            (FuzzySource::Bookmark, "ブックマーク"),
            (FuzzySource::Recent, "最近"),
            (FuzzySource::Ancestor, "階層"),
            (FuzzySource::Entry, "ファイル"),
        ];
        for (source, expected) in cases {
            assert_eq!(source.label(), expected, "{source:?}");
        }
    }
}
