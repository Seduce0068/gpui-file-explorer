// SPDX-License-Identifier: AGPL-3.0-or-later
//! Recursive file-name search used by the explorer.
//!
//! The walker is deliberately conservative and dependency-free:
//!
//! - **Symlinked directories are never followed.** A symlink can appear in the
//!   results as a matching entry, but the walk does not descend into it, so a
//!   link loop cannot hang the search.
//! - Unreadable directories/files are skipped instead of failing the whole
//!   search.
//! - Results are capped (`max_results`) and the walk depth is limited
//!   (`max_depth`), keeping a search in a huge tree bounded.
//! - The caller passes a cancellation flag checked between directories and
//!   entries.
//!
//! This module is GPUI-free so it can be unit tested headlessly.

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::model::{entry_for_path, extension_of, is_hidden_name, Entry};

/// Kind filter applied to search results without re-running the search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchKind {
    #[default]
    All,
    Files,
    Dirs,
}

impl SearchKind {
    pub fn matches(self, entry: &Entry) -> bool {
        match self {
            SearchKind::All => true,
            SearchKind::Files => !entry.is_dir,
            SearchKind::Dirs => entry.is_dir,
        }
    }
}

/// Filter already-collected search results by kind, optional extension and
/// optional name substring. The extension is case-insensitive and may be given
/// with or without a leading dot (`rs`, `.rs`); an empty extension means "no
/// extension filter". The name filter is a case-insensitive substring match.
pub fn filter_results(
    entries: &[Entry],
    kind: SearchKind,
    extension: Option<&str>,
    name: Option<&str>,
) -> Vec<Entry> {
    let extension = extension
        .map(|value| value.trim().trim_start_matches('.').to_lowercase())
        .filter(|value| !value.is_empty());
    let name = name
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty());
    entries
        .iter()
        .filter(|entry| kind.matches(entry))
        .filter(|entry| match &extension {
            // Use the same rule as `kind_label`: a leading dot with no stem
            // (e.g. `.rs`) is not an extension. `extension_of` is lowercase.
            Some(extension) => extension_of(&entry.name_text) == *extension,
            None => true,
        })
        .filter(|entry| match &name {
            Some(name) => entry.name_text.to_lowercase().contains(name),
            None => true,
        })
        .cloned()
        .collect()
}

/// Limits and filtering options for [`search_by_name`].
///
/// Not `Copy` any more: [`Self::limit_reached`] is a shared `Arc` so several
/// root walks can fold their truncation status into one summary. Existing
/// callers that used `..Default::default()` are unaffected.
#[derive(Clone, Debug)]
pub struct SearchOptions {
    pub max_results: usize,
    pub max_depth: usize,
    pub include_hidden: bool,
    /// Number of leading matches to skip. Used when a multi-root search
    /// redistributes its unused per-root budget and re-walks a capped root
    /// past the results it already collected (`max_results` still applies to
    /// the *returned* matches).
    pub skip: usize,
    /// Set when a further *collectable* match is detected after `max_results`
    /// are already in hand. A caller reading this flag can tell a genuinely
    /// truncated result set from one that happened to contain exactly the cap.
    /// Defaults to `false` and is never set by existing tests that use
    /// `..Default::default()`.
    pub limit_reached: Arc<AtomicBool>,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            max_results: 2_000,
            max_depth: 24,
            include_hidden: false,
            skip: 0,
            limit_reached: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// A search hit with its optional content-match line number. Kept separate
/// from [`Entry`] so the filesystem model does not carry a view-only concern.
#[derive(Clone, Debug)]
pub struct SearchResult {
    pub entry: Entry,
    /// 1-based line number of the first content match (content search only).
    pub match_line: Option<u32>,
}

/// Normalize a user query for case-insensitive substring matching.
///
/// Surrounding whitespace is trimmed and the value is lowercased so that the
/// filesystem walker and the in-memory wasm search share exactly one rule.
/// Returns `None` for an empty or whitespace-only query, which must match no
/// entry instead of becoming a literal needle such as `"  "`.
pub fn normalized_query(query: &str) -> Option<String> {
    let needle = query.trim().to_lowercase();
    (!needle.is_empty()).then_some(needle)
}

/// Whether an entry name contains an already-normalized needle.
///
/// `needle` must come from [`normalized_query`]; callers must check that it is
/// `Some` before matching so an empty query never turns into a literal match.
pub fn name_matches(name: &str, needle: &str) -> bool {
    name.to_lowercase().contains(needle)
}

/// Search `root` recursively for entries whose file name contains `query`
/// (case-insensitive). Returns matching entries sorted by path.
pub fn search_by_name(
    root: &Path,
    query: &str,
    options: SearchOptions,
    cancel: &AtomicBool,
) -> Vec<SearchResult> {
    let Some(needle) = normalized_query(query) else {
        return Vec::new();
    };

    let mut matches: Vec<SearchResult> = Vec::new();
    let mut skipped = 0usize;
    // BD15: stop *this* walk only after a further collectable match has been
    // seen past the cap. The shared flag is an accumulator across roots, so it
    // must never be used as a walk guard: a capped first root must not starve a
    // later root of its still-unused global budget.
    let mut extra_match_found = false;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::SeqCst) || extra_match_found {
            break;
        }
        if depth > 0 {
            let Ok(meta) = std::fs::symlink_metadata(&dir) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
        }
        let Ok(reader) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = reader
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .collect();
        children.sort();

        for path in children {
            if cancel.load(Ordering::SeqCst) || extra_match_found {
                break;
            }
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let hidden = is_hidden_name(&name);
            if hidden && !options.include_hidden {
                continue;
            }
            let is_dir_without_following = std::fs::symlink_metadata(&path)
                .map(|metadata| metadata.is_dir())
                .unwrap_or(false);
            if name_matches(&name, &needle) {
                if let Some(entry) = entry_for_path(&path) {
                    if skipped < options.skip {
                        // A skip target is not a collectable match: it must not
                        // report truncation even when the cap is already full.
                        skipped += 1;
                    } else if matches.len() < options.max_results {
                        matches.push(SearchResult {
                            entry,
                            match_line: None,
                        });
                    } else {
                        options.limit_reached.store(true, Ordering::SeqCst);
                        extra_match_found = true;
                        break;
                    }
                }
            }
            if is_dir_without_following && depth < options.max_depth {
                stack.push((path, depth + 1));
            }
        }
    }

    matches.sort_by(|left, right| left.entry.path.cmp(&right.entry.path));
    matches
}

/// Search mode: match file names or file contents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMode {
    #[default]
    Name,
    Content,
}

/// Where to search from when a query is entered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchScope {
    /// Search only the current directory.
    #[default]
    Current,
    /// Search every open tab's directory.
    OpenTabs,
    /// Search every bookmarked directory.
    Bookmarks,
}

impl SearchScope {
    pub fn label(self) -> &'static str {
        match self {
            SearchScope::Current => "現在のフォルダ",
            SearchScope::OpenTabs => "開いているタブ",
            SearchScope::Bookmarks => "ブックマーク",
        }
    }
}

/// Resolved search roots for a scope, including whether the search fell back
/// to the current directory because no valid scoped roots were available.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRoots {
    pub roots: Vec<PathBuf>,
    pub fell_back_to_cwd: bool,
}

/// Collect unique existing directory roots for a scope.
pub fn search_roots(
    scope: SearchScope,
    cwd: &Path,
    tabs: &[PathBuf],
    bookmarks: &[PathBuf],
) -> SearchRoots {
    let candidates: Vec<PathBuf> = match scope {
        SearchScope::Current => vec![cwd.to_path_buf()],
        SearchScope::OpenTabs => tabs.to_vec(),
        SearchScope::Bookmarks => bookmarks.to_vec(),
    };
    // BH11: exact-path dedupe alone still lets a parent and one of its
    // children consume two shares of the global result budget although the
    // child's hits are already covered by the parent's walk. Canonicalize
    // best-effort, accept the outermost roots first (a stable sort keeps the
    // first spelling of an alias), and drop every key contained in one of them.
    let mut candidates: Vec<(PathBuf, PathBuf)> = candidates
        .into_iter()
        .filter(|path| path.is_dir())
        .map(|path| {
            let key = path.canonicalize().unwrap_or_else(|_| path.clone());
            (path, key)
        })
        .collect();
    candidates.sort_by_key(|(_, key)| key.as_os_str().len());

    let mut accepted: Vec<PathBuf> = Vec::new();
    let mut roots = Vec::with_capacity(candidates.len());
    for (path, key) in candidates {
        if accepted.iter().any(|root| key.starts_with(root)) {
            continue;
        }
        accepted.push(key);
        roots.push(path);
    }
    if roots.is_empty() {
        // Keep a safe fallback so a search still runs somewhere meaningful.
        SearchRoots {
            roots: vec![cwd.to_path_buf()],
            fell_back_to_cwd: scope != SearchScope::Current,
        }
    } else {
        SearchRoots {
            roots,
            fell_back_to_cwd: false,
        }
    }
}

/// Merge per-root search results into one list, de-duplicated by path and
/// capped globally. Input batches are assumed to be sorted by path.
///
/// Kept as a thin wrapper for callers that do not care whether the cap was
/// actually hit; use [`merge_search_results_capped`] to learn that.
pub fn merge_search_results(
    batches: Vec<Vec<SearchResult>>,
    max_total: usize,
) -> Vec<SearchResult> {
    merge_search_results_capped(batches, max_total, &AtomicBool::new(false))
}

/// Same merge as [`merge_search_results`], but reports a truncated merge on
/// `limit_reached`. Duplicates are discarded before the cap check, so the flag
/// is set only when a *new* path would have been collected past `max_total`:
/// an overflow made purely of duplicates stays `false`, and a merge that lands
/// exactly on `max_total` with nothing left over stays `false` as well.
/// Callers can OR this with the per-root walk flag.
pub fn merge_search_results_capped(
    batches: Vec<Vec<SearchResult>>,
    max_total: usize,
    limit_reached: &AtomicBool,
) -> Vec<SearchResult> {
    let mut seen = HashSet::new();
    let mut merged = Vec::new();
    for batch in batches {
        for result in batch {
            // A duplicate is never collectable, even after the cap is full:
            // drop it before the cap check so it cannot report truncation.
            if !seen.insert(result.entry.path.clone()) {
                continue;
            }
            if merged.len() >= max_total {
                limit_reached.store(true, Ordering::SeqCst);
                break;
            }
            merged.push(result);
        }
    }
    merged.sort_by(|left, right| left.entry.path.cmp(&right.entry.path));
    merged
}

/// Limits for [`search_contents`].
#[derive(Clone, Debug)]
pub struct ContentSearchOptions {
    pub max_results: usize,
    pub max_depth: usize,
    pub include_hidden: bool,
    /// Files larger than this are skipped (no partial reads).
    pub max_file_size: u64,
    /// Number of leading matches to skip (see [`SearchOptions::skip`]).
    pub skip: usize,
    /// Files skipped because they exceed `max_file_size`. Shared with the
    /// caller so the search summary can explain an incomplete result set.
    pub skipped_large_files: Arc<AtomicUsize>,
    /// Files that could not be searched exactly because they are not valid
    /// UTF-8 (e.g. CP932). Shared with the caller for the same reason.
    pub non_utf8_files: Arc<AtomicUsize>,
    /// Set when a further collectable content match is detected after
    /// `max_results` are already in hand (see [`SearchOptions::limit_reached`]).
    pub limit_reached: Arc<AtomicBool>,
    /// BH03: paths already counted by an earlier walk of the same root. When a
    /// caller re-scans with a non-zero `skip`, sharing this set across the walks
    /// makes the oversized / non-UTF-8 totals describe *files*, not walk
    /// invocations. `None` keeps the legacy per-walk counting for standalone
    /// callers.
    pub counted_paths: Option<Arc<Mutex<CountedPaths>>>,
}

impl Default for ContentSearchOptions {
    fn default() -> Self {
        Self {
            max_results: 500,
            max_depth: 24,
            include_hidden: false,
            max_file_size: 1024 * 1024,
            skip: 0,
            skipped_large_files: Arc::new(AtomicUsize::new(0)),
            non_utf8_files: Arc::new(AtomicUsize::new(0)),
            limit_reached: Arc::new(AtomicBool::new(false)),
            counted_paths: None,
        }
    }
}

/// Path-level identity of the two incomplete-search counters (BH03).
///
/// A re-scan starts at the search root again and re-reads files that the first
/// walk already inspected. Without a shared set those files inflate
/// `skipped_large_files` / `non_utf8_files` a second time.
#[derive(Debug, Default)]
pub struct CountedPaths {
    large: HashSet<PathBuf>,
    non_utf8: HashSet<PathBuf>,
}

impl CountedPaths {
    fn note_large(&mut self, path: &Path) -> bool {
        self.large.insert(path.to_path_buf())
    }

    fn note_non_utf8(&mut self, path: &Path) -> bool {
        self.non_utf8.insert(path.to_path_buf())
    }
}

fn note_skipped_large(
    path: &Path,
    counter: &AtomicUsize,
    counted: Option<&Arc<Mutex<CountedPaths>>>,
) {
    let fresh = match counted {
        Some(shared) => shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .note_large(path),
        None => true,
    };
    if fresh {
        counter.fetch_add(1, Ordering::SeqCst);
    }
}

fn note_non_utf8(path: &Path, counter: &AtomicUsize, counted: Option<&Arc<Mutex<CountedPaths>>>) {
    let fresh = match counted {
        Some(shared) => shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .note_non_utf8(path),
        None => true,
    };
    if fresh {
        counter.fetch_add(1, Ordering::SeqCst);
    }
}

/// Identity of the inode inspected by `symlink_metadata`. A path swapped for
/// a symlink between that check and `File::open` resolves to a different inode
/// and must be discarded, never read (BA13). `std` only, Unix `MetadataExt`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

impl FileIdentity {
    fn of(metadata: &std::fs::Metadata) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Self {
                dev: metadata.dev(),
                ino: metadata.ino(),
            }
        }
        #[cfg(not(unix))]
        {
            let _ = metadata;
            Self {}
        }
    }
}

// Headless seam used by tests to simulate a swap between the metadata check
// and the open; `#[cfg(test)]` only, thread-local so parallel tests cannot
// influence each other.
#[cfg(test)]
thread_local! {
    static SWAP_OPEN_WITH: std::cell::RefCell<Option<PathBuf>> = const {
        std::cell::RefCell::new(None)
    };
}

fn open_content_file(path: &Path) -> std::io::Result<std::fs::File> {
    #[cfg(test)]
    if let Some(swap) = SWAP_OPEN_WITH.with(|cell| cell.borrow().clone()) {
        return std::fs::File::open(swap);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
    }
    #[cfg(not(unix))]
    {
        std::fs::File::open(path)
    }
}

/// Return the 1-based line number of the first line containing `needle`
/// (case-insensitive), or `None` when the file has no match or is binary.
///
/// The whole bounded read range is checked first: a NUL byte anywhere marks
/// the file as binary. Lines are split on `\n`, on `\r`, and on `\r\n` (a
/// single separator), so CR-only files get correct logical line numbers.
/// A line that is not valid UTF-8 also marks the file as binary — without
/// this check `from_utf8_lossy` would replace e.g. CP932 bytes with U+FFFD
/// and could create a false match. The one exception is the final segment
/// when the read stopped exactly at `max_bytes`: a multi-byte character may
/// have been cut by that boundary, so lossy decoding is allowed there only.
#[cfg(test)]
fn first_matching_line_in_file(
    path: &Path,
    needle: &str,
    max_bytes: u64,
    cancel: &AtomicBool,
) -> std::io::Result<Option<u32>> {
    // Standalone callers take their own identity right before opening.
    let identity = FileIdentity::of(&std::fs::symlink_metadata(path)?);
    let non_utf8 = AtomicUsize::new(0);
    first_matching_line_in_file_checked(path, needle, max_bytes, cancel, identity, &non_utf8, None)
}

/// Decode one logical line. Invalid UTF-8 is rejected unless the caller
/// allows lossy decoding (only true for a final segment cut by `max_bytes`).
fn line_text(line: &[u8], allow_lossy: bool) -> Option<Cow<'_, str>> {
    match std::str::from_utf8(line) {
        Ok(text) => Some(Cow::Borrowed(text)),
        Err(_) if allow_lossy => Some(String::from_utf8_lossy(line)),
        Err(_) => None,
    }
}

/// Same as [`first_matching_line_in_file`], but with the identity captured by
/// the walker's `symlink_metadata` check, so a post-check swap is detectable.
/// `non_utf8` is incremented once per file rejected for invalid UTF-8.
fn first_matching_line_in_file_checked(
    path: &Path,
    needle: &str,
    max_bytes: u64,
    cancel: &AtomicBool,
    expected: FileIdentity,
    non_utf8: &AtomicUsize,
    counted: Option<&Arc<Mutex<CountedPaths>>>,
) -> std::io::Result<Option<u32>> {
    use std::io::Read;

    if cancel.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let file = open_content_file(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // `File::metadata` is fstat on the *opened* descriptor, so this sees
        // the replacement even if the path was swapped after our check.
        let opened = file.metadata()?;
        if !opened.is_file() || opened.dev() != expected.dev || opened.ino() != expected.ino {
            return Ok(None);
        }
    }
    #[cfg(not(unix))]
    let _ = expected;

    // The read range is bounded by `max_bytes` (the caller's max_file_size),
    // so materializing it is cheap and lets us split on \r as well as \n.
    let mut bytes = Vec::new();
    // BD07: read one extra byte so a file whose exact size equals max_bytes is
    // not mistaken for a truncated read. Only an actual overrun permits lossy
    // decoding of the final segment.
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    let cut_at_limit = bytes.len() as u64 > max_bytes;
    if cut_at_limit {
        bytes.truncate(max_bytes as usize);
    }
    if bytes.contains(&0) {
        return Ok(None); // binary file
    }

    let mut first_match = None;
    let mut line_number = 0u32;
    let mut start = 0usize;
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        let byte = bytes[i];
        if byte != b'\n' && byte != b'\r' {
            i += 1;
            continue;
        }
        line_number += 1;
        let line = &bytes[start..i];
        // `\r\n` is one separator, not two.
        if byte == b'\r' && i + 1 < len && bytes[i + 1] == b'\n' {
            i += 1;
        }
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let Some(text) = line_text(line, false) else {
            note_non_utf8(path, non_utf8, counted);
            return Ok(None);
        };
        if first_match.is_none() && text.to_lowercase().contains(needle) {
            first_match = Some(line_number);
        }
        start = i + 1;
        i += 1;
    }
    if start < len {
        line_number += 1;
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let line = &bytes[start..len];
        let Some(text) = line_text(line, cut_at_limit) else {
            note_non_utf8(path, non_utf8, counted);
            return Ok(None);
        };
        if first_match.is_none() && text.to_lowercase().contains(needle) {
            first_match = Some(line_number);
        }
    }
    Ok(first_match)
}

/// Recursively search file **contents** for `query` (case-insensitive).
///
/// Safety/conservatism:
/// - symlinks are skipped entirely (no reading through links),
/// - files larger than `max_file_size` are skipped,
/// - files containing a NUL byte anywhere in the read range are binary, as are
///   files whose text is not valid UTF-8 (both are counted for the summary),
/// - hidden entries follow `include_hidden`, unreadable entries are skipped,
/// - reads are bounded by `max_file_size`, split on LF/CR/CRLF, and the whole
///   read range is checked for NUL before the first match is reported,
/// - results and depth are capped; cancellation is checked per entry and line.
pub fn search_contents(
    root: &Path,
    query: &str,
    options: ContentSearchOptions,
    cancel: &AtomicBool,
) -> Vec<SearchResult> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }

    let mut matches: Vec<SearchResult> = Vec::new();
    let mut skipped = 0usize;
    // BD15: as in the name walk, keep probing after the cap until one more
    // collectable match is seen. The shared flag is only an accumulator, never
    // a walk guard (a later root may still have unused global budget).
    let mut extra_match_found = false;
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];

    while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::SeqCst) || extra_match_found {
            break;
        }
        if depth > 0 {
            let Ok(meta) = std::fs::symlink_metadata(&dir) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_dir() {
                continue;
            }
        }
        let Ok(reader) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = reader
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .collect();
        children.sort();

        for path in children {
            if cancel.load(Ordering::SeqCst) || extra_match_found {
                break;
            }
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            if is_hidden_name(&name) && !options.include_hidden {
                continue;
            }
            let Ok(link_metadata) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            let is_symlink = link_metadata.file_type().is_symlink();
            if is_symlink {
                // Never read through symlinks in content search.
                continue;
            }
            if link_metadata.is_dir() {
                if depth < options.max_depth {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !link_metadata.is_file() {
                continue;
            }
            if link_metadata.len() > options.max_file_size {
                // BH03: a re-scan shares the set with the first pass, so a file
                // already reported there is not reported a second time.
                note_skipped_large(
                    &path,
                    &options.skipped_large_files,
                    options.counted_paths.as_ref(),
                );
                continue;
            }
            // Reuse the identity from the symlink_metadata check above: if the
            // path is replaced before the open, the reader discards it instead
            // of reading outside the search root (BA13).
            let identity = FileIdentity::of(&link_metadata);
            if let Ok(Some(line)) = first_matching_line_in_file_checked(
                &path,
                &needle,
                options.max_file_size,
                cancel,
                identity,
                &options.non_utf8_files,
                options.counted_paths.as_ref(),
            ) {
                if let Some(entry) = entry_for_path(&path) {
                    if skipped < options.skip {
                        skipped += 1;
                    } else if matches.len() < options.max_results {
                        matches.push(SearchResult {
                            entry,
                            match_line: Some(line),
                        });
                    } else {
                        options.limit_reached.store(true, Ordering::SeqCst);
                        extra_match_found = true;
                        break;
                    }
                }
            }
        }
    }

    matches.sort_by(|left, right| left.entry.path.cmp(&right.entry.path));
    matches
}

#[cfg(test)]
mod content_tests;
#[cfg(test)]
mod filter_tests;
#[cfg(test)]
mod scope_tests;
#[cfg(test)]
mod tests;
