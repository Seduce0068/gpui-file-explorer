// SPDX-License-Identifier: AGPL-3.0-or-later
//! Filesystem data model: directory scanning, filtering, sorting and
//! human-readable formatting.
//!
//! This module is intentionally free of GPUI types so it can be unit tested
//! headlessly (`cargo test`) and reused on any platform: the filesystem access
//! is plain `std::fs`, and only the UI layer depends on gpui.

// `error` is declared once in `lib.rs`; re-export here so existing
// `crate::model::AppError` and `crate::model::error::*` callers keep working.
pub use crate::error;
pub use crate::error::{AppError, BoxedCause, FsErrorKind};

/// Filesystem error type kept as an alias: existing callers still write
/// `FsError::from_io(..)` and match on `FsError` variants through [`AppError`].
pub type FsError = AppError;

use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use alphanumeric_sort::compare_str;
use serde::{Deserialize, Serialize};

use crate::strings::{
    AGE_DAYS_SUFFIX, AGE_FUTURE, AGE_HOURS_SUFFIX, AGE_JUST_NOW, AGE_MINUTES_SUFFIX,
    AGE_YEARS_SUFFIX, KIND_FOLDER, KIND_LINK, KIND_NONE, VALUE_UNKNOWN,
};

/// One entry of a directory listing.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Raw OS file name. Never lossy-converted, so non-UTF-8 names survive I/O.
    pub name: std::ffi::OsString,
    /// Display/sort form of `name` (`to_string_lossy`). Cached on construction.
    pub name_text: String,
    /// Precomputed lowercase form of `name_text` for case-insensitive sorting.
    pub sort_key: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_symlink: bool,
    /// Whether the path resolved (following symlinks) to a regular file when
    /// this entry was built. Cached at construction so renderers never stat:
    /// thumbnail loaders must refuse FIFOs/sockets/devices before any read,
    /// which would otherwise block forever on a pipe named `*.png`.
    pub is_file: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

impl Entry {
    /// Build an [`Entry`] from a `read_dir` item. Returns `None` for entries
    /// whose name cannot be represented (rare, platform dependent).
    fn from_dir_entry(item: std::fs::DirEntry) -> Option<Entry> {
        let path = item.path();
        let name = item.file_name();
        if name.is_empty() {
            return None;
        }
        let name_text = name.to_string_lossy().into_owned();
        let sort_key = name_text.to_lowercase();
        // `symlink_metadata` does not follow symlinks; only follow with
        // `metadata` when the entry is actually a symlink so symlinked
        // directories stay enterable while regular entries avoid a redundant
        // `stat` syscall and TOCTOU window.
        let symlink_metadata = std::fs::symlink_metadata(&path).ok();
        let is_symlink = symlink_metadata
            .as_ref()
            .is_some_and(|meta| meta.file_type().is_symlink());
        let metadata = if is_symlink {
            std::fs::metadata(&path).ok()
        } else {
            symlink_metadata
        };
        let is_dir = metadata.as_ref().map(|meta| meta.is_dir()).unwrap_or(false);
        let is_file = metadata.as_ref().is_some_and(|meta| meta.is_file());
        let size = metadata.as_ref().map(|meta| meta.len()).unwrap_or(0);
        let modified = metadata.and_then(|meta| meta.modified().ok());
        Some(Entry {
            name,
            name_text,
            sort_key,
            path,
            is_dir,
            is_symlink,
            is_file,
            size,
            modified,
        })
    }

    /// Whether this path resolves to a **regular** file, as cached in
    /// [`Entry::is_file`] at construction time.
    ///
    /// Kept as a method for callers that already phrased the check this way;
    /// it performs no filesystem access. The value follows symlinks and is
    /// `false` for FIFOs, Unix sockets and device nodes as well as
    /// directories, exactly like the `metadata.is_file()` it was built from.
    pub fn is_regular_file(&self) -> bool {
        self.is_file
    }
}

/// Outcome of a directory scan that distinguishes a clean read from one where
/// some entries could not be read. `failed` holds the parent directory for each
/// skipped item; a non-empty list means the listing is only a partial view.
#[derive(Clone, Debug, Default)]
pub struct ReadEntriesOutcome {
    pub entries: Vec<Entry>,
    pub failed: Vec<PathBuf>,
}

/// Blocking directory read that also reports partially failed scans.
///
/// `read_dir` yields `io::Result<DirEntry>`; an `Err` (or an entry whose name
/// cannot be represented) used to be dropped silently, making a partial read
/// indistinguishable from a complete one. Callers such as the reconcile timer
/// use `failed` to keep a partial-failure status instead of claiming full
/// success (AZ06). Callers on the UI thread must run this on the background
/// executor (see `Explorer::reload`).
pub fn read_entries_with_failures(dir: &Path) -> Result<ReadEntriesOutcome, FsError> {
    let dir_reader =
        std::fs::read_dir(dir).map_err(|err| FsError::from_io(dir.to_path_buf(), &err))?;
    let mut outcome = ReadEntriesOutcome::default();
    for item in dir_reader {
        match item {
            Ok(item) => {
                if let Some(entry) = Entry::from_dir_entry(item) {
                    outcome.entries.push(entry);
                } else {
                    outcome.failed.push(dir.to_path_buf());
                }
            }
            Err(_) => outcome.failed.push(dir.to_path_buf()),
        }
    }
    Ok(outcome)
}

/// Blocking directory read. Callers on the UI thread must run this on the
/// background executor (see `Explorer::reload`). Kept as a thin wrapper so
/// existing callers are unaffected by the richer [`read_entries_with_failures`].
pub fn read_entries(dir: &Path) -> Result<Vec<Entry>, FsError> {
    Ok(read_entries_with_failures(dir)?.entries)
}

/// Build an [`Entry`] for a single path, used by watcher updates and search.
///
/// Symlinks are flagged from `symlink_metadata` while their target is followed
/// for size/time so symlinked directories remain enterable. If the target
/// cannot be resolved (dangling link), size/time stay unset — the same rule as
/// [`Entry::from_dir_entry`] — so both constructors produce an identical
/// fingerprint after watcher events.
pub fn entry_for_path(path: &Path) -> Option<Entry> {
    let name = path.file_name()?.to_os_string();
    if name.is_empty() {
        return None;
    }
    let name_text = name.to_string_lossy().into_owned();
    let sort_key = name_text.to_lowercase();
    let link_metadata = std::fs::symlink_metadata(path).ok()?;
    let is_symlink = link_metadata.file_type().is_symlink();
    let metadata = if is_symlink {
        std::fs::metadata(path).ok()
    } else {
        Some(link_metadata)
    };
    let is_dir = metadata.as_ref().is_some_and(|meta| meta.is_dir());
    let is_file = metadata.as_ref().is_some_and(|meta| meta.is_file());
    let size = metadata.as_ref().map(|meta| meta.len()).unwrap_or(0);
    let modified = metadata.and_then(|meta| meta.modified().ok());
    Some(Entry {
        name,
        name_text,
        sort_key,
        path: path.to_path_buf(),
        is_dir,
        is_symlink,
        is_file,
        size,
        modified,
    })
}

/// Multi-selection state, keyed by path so it survives reloads and re-sorting.
///
/// The list keeps a separate "focused" row index; this struct only tracks which
/// paths are selected and the anchor used for shift-range selection.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    /// Insertion/view order is preserved for anchor and range selection.
    paths: Vec<PathBuf>,
    /// Mirrors `paths` so the per-row `contains` check in rendering is O(1).
    path_set: std::collections::HashSet<PathBuf>,
    anchor: Option<PathBuf>,
}

impl Selection {
    fn set_paths(&mut self, paths: Vec<PathBuf>) {
        self.path_set = paths.iter().cloned().collect();
        self.paths = paths;
    }

    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.path_set.contains(path)
    }

    pub fn clear(&mut self) {
        self.paths.clear();
        self.path_set.clear();
        self.anchor = None;
    }

    /// Replace the selection with a single path (plain click / arrow key).
    pub fn select_single(&mut self, path: PathBuf) {
        self.paths = vec![path.clone()];
        self.path_set.clear();
        self.path_set.insert(path.clone());
        self.anchor = Some(path);
    }

    /// Ctrl+click: add or remove one path; the anchor follows the click.
    pub fn toggle(&mut self, path: PathBuf) {
        if self.path_set.remove(&path) {
            if let Some(position) = self.paths.iter().position(|selected| selected == &path) {
                self.paths.remove(position);
            }
            if self.anchor.as_deref() == Some(path.as_path()) {
                self.anchor = self.paths.last().cloned();
            }
        } else {
            self.path_set.insert(path.clone());
            self.paths.push(path);
            self.anchor = self.paths.last().cloned();
        }
    }

    /// Shift+click / Shift+arrow: select the inclusive range between the
    /// anchor and `target` in view order.
    pub fn select_range(&mut self, entries: &[PathBuf], target: &Path) {
        let Some(anchor) = self.anchor.clone() else {
            self.select_single(target.to_path_buf());
            return;
        };
        let Some(anchor_index) = entries.iter().position(|path| path == &anchor) else {
            self.select_single(target.to_path_buf());
            return;
        };
        let Some(target_index) = entries.iter().position(|path| path == target) else {
            return;
        };
        let (start, end) = if anchor_index <= target_index {
            (anchor_index, target_index)
        } else {
            (target_index, anchor_index)
        };
        self.set_paths(entries[start..=end].to_vec());
    }

    pub fn select_all(&mut self, entries: &[PathBuf]) {
        // An empty listing must leave no stale anchor behind: the invariant is
        // "empty selection => anchor None", otherwise the next select_range
        // would silently restore a range from an item the user cannot see.
        if entries.is_empty() {
            self.clear();
            return;
        }
        self.set_paths(entries.to_vec());
        if self.anchor.is_none() {
            self.anchor = entries.first().cloned();
        }
    }

    /// Drop paths that no longer exist in the current listing.
    ///
    /// Runs in O(entries + selected): the keep-set borrows the listing paths
    /// instead of probing the slice linearly for every selected path.
    pub fn retain(&mut self, entries: &[PathBuf]) {
        let keep: HashSet<&PathBuf> = entries.iter().collect();
        self.paths.retain(|path| keep.contains(path));
        self.path_set.retain(|path| keep.contains(path));
        if let Some(anchor) = &self.anchor {
            if !keep.contains(anchor) {
                self.anchor = self.paths.first().cloned();
            }
        }
        if self.paths.is_empty() {
            self.anchor = None;
        }
    }
}

/// Resolve a path typed into the location bar (Ctrl+L).
///
/// - empty/whitespace -> error,
/// - `~` and `~/...` expand to `home` (only when `home` is known),
/// - relative paths resolve against `cwd`,
/// - absolute paths are used as-is (no shell expansion or `~user` support).
pub fn resolve_location_input(
    cwd: &std::path::Path,
    input: &str,
    home: Option<&std::path::Path>,
) -> Result<PathBuf, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("パスが空です".to_string());
    }
    if input == "~" {
        return home
            .map(|home| home.to_path_buf())
            .ok_or_else(|| "ホームディレクトリが分かりません".to_string());
    }
    if let Some(rest) = input.strip_prefix("~/") {
        let Some(home) = home else {
            return Err("ホームディレクトリが分かりません".to_string());
        };
        return Ok(home.join(rest));
    }
    let path = PathBuf::from(input);
    if path.is_absolute() {
        Ok(path)
    } else {
        Ok(cwd.join(path))
    }
}

/// Render Unix permission bits (`mode & 0o777`) as `rwxr-xr-x`.
#[cfg(any(unix, test))]
pub fn permissions_string(mode: u32) -> String {
    let mut out = String::with_capacity(9);
    for shift in [6u32, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        out.push(if bits & 0o4 != 0 { 'r' } else { '-' });
        out.push(if bits & 0o2 != 0 { 'w' } else { '-' });
        out.push(if bits & 0o1 != 0 { 'x' } else { '-' });
    }
    out
}

/// Number of icon-grid columns that fit into `available_width` when each cell
/// needs at least `min_cell_width` pixels.
pub fn grid_columns(available_width: f32, min_cell_width: f32) -> usize {
    if min_cell_width <= 0.0 || !available_width.is_finite() {
        return 1;
    }
    ((available_width / min_cell_width).floor() as usize).max(1)
}

/// Number of rows needed to show `items` in a grid with `columns` per row.
pub fn grid_row_count(items: usize, columns: usize) -> usize {
    if columns == 0 {
        return 0;
    }
    items.div_ceil(columns)
}

/// Which column the list is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Name,
    Kind,
    Size,
    Modified,
}

impl SortKey {
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Name => "名前",
            SortKey::Kind => "種類",
            SortKey::Size => "サイズ",
            SortKey::Modified => "更新日時",
        }
    }
}

/// Deserialize a persisted sort key, mapping an unknown name (e.g. `"date"`)
/// to the default instead of rejecting the whole settings file.
///
/// A `#[serde(other)]` fallback variant would force a wildcard arm into every
/// exhaustive `SortKey` match (including the UI's header-id mapping in
/// `main.rs`), so the fallback is applied at the deserialization boundary
/// instead: the field becomes `SortKey::Name` and all sibling settings survive.
/// Detecting the unknown string and marking the load read-only is the app
/// loader's job (raw-JSON cross-check in `settings.rs`); core only falls back.
fn deserialize_sort_key<'de, D>(deserializer: D) -> Result<SortKey, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    Ok(match value.as_str() {
        "name" => SortKey::Name,
        "kind" => SortKey::Kind,
        "size" => SortKey::Size,
        "modified" => SortKey::Modified,
        _ => SortKey::default(),
    })
}

/// Sort configuration: key + direction. Directories always come first,
/// independent of the key/direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortOrder {
    pub key: SortKey,
    pub ascending: bool,
}

impl Default for SortOrder {
    fn default() -> Self {
        Self {
            key: SortKey::Name,
            ascending: true,
        }
    }
}

impl SortOrder {
    /// Clicking a column header: same key toggles the direction, a new key
    /// starts ascending for names and descending for size/date (the usual
    /// "biggest/newest first" expectation).
    pub fn toggled(self, key: SortKey) -> Self {
        if self.key == key {
            Self {
                key,
                ascending: !self.ascending,
            }
        } else {
            Self {
                key,
                ascending: matches!(key, SortKey::Name | SortKey::Kind),
            }
        }
    }
}

pub fn is_hidden_name(name: &str) -> bool {
    name.starts_with('.')
}

/// Lower-case extension of a file name (without the dot), or an empty string
/// when there is no extension.
pub(crate) fn extension_of(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.is_empty() => {
            extension.to_lowercase()
        }
        _ => String::new(),
    }
}

/// Human-readable kind label for the list's "種類" column.
pub fn kind_label(entry: &Entry) -> String {
    if entry.is_dir {
        return KIND_FOLDER.to_string();
    }
    if entry.is_symlink {
        return KIND_LINK.to_string();
    }
    let extension = extension_of(&entry.name_text);
    if extension.is_empty() {
        KIND_NONE.to_string()
    } else {
        extension
    }
}

/// Primary comparison key for `SortKey::Kind`: files sort by extension, and
/// directories all share the same key (their name is the tie-breaker).
fn kind_sort_key(entry: &Entry) -> String {
    if entry.is_dir {
        String::new()
    } else {
        extension_of(&entry.name_text)
    }
}

/// Filter hidden entries and sort, producing the list that is displayed.
pub fn visible_entries(all: &[Entry], show_hidden: bool, order: SortOrder) -> Vec<Entry> {
    let mut view: Vec<Entry> = all
        .iter()
        .filter(|entry| show_hidden || !is_hidden_name(&entry.name_text))
        .cloned()
        .collect();
    sort_entries(&mut view, order);
    view
}

/// Natural, case-insensitive name comparison ("file2" < "file10", "alpha" <
/// "Zebra"), with a case-sensitive pass as deterministic tie-breaker.
pub fn compare_names(a: &str, b: &str) -> std::cmp::Ordering {
    compare_str(a.to_lowercase(), b.to_lowercase()).then_with(|| compare_str(a, b))
}

/// Compare using a precomputed lowercase key, avoiding per-comparison allocation.
fn compare_precomputed(a: &Entry, b: &Entry) -> std::cmp::Ordering {
    compare_str(&a.sort_key, &b.sort_key).then_with(|| compare_str(&a.name_text, &b.name_text))
}

/// Stable natural sort: directories first, then the chosen key with a natural
/// alphanumeric name comparison as tie-breaker.
pub fn sort_entries(entries: &mut Vec<Entry>, order: SortOrder) {
    let (mut dirs, mut files): (Vec<Entry>, Vec<Entry>) = std::mem::take(entries)
        .into_iter()
        .partition(|entry| entry.is_dir);

    // Use the precomputed lowercase key so sorting never allocates.
    let cmp = |a: &Entry, b: &Entry| {
        let primary = match order.key {
            SortKey::Name => compare_precomputed(a, b),
            SortKey::Kind => kind_sort_key(a).cmp(&kind_sort_key(b)),
            SortKey::Size => a.size.cmp(&b.size),
            // `None` (unreadable timestamp) sorts before any timestamp.
            SortKey::Modified => a.modified.cmp(&b.modified),
        };
        primary.then_with(|| compare_precomputed(a, b))
    };

    dirs.sort_by(cmp);
    files.sort_by(cmp);
    if !order.ascending {
        dirs.reverse();
        files.reverse();
    }
    dirs.extend(files);
    *entries = dirs;
}

/// Sort direction as persisted in the settings file (`asc` / `desc`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDir {
    #[default]
    Asc,
    Desc,
}

/// Unknown persisted direction falls back to Asc at the deserialize boundary
/// so one bad enum value cannot back up the whole settings file. As with the
/// sort key, the read-only decision is made by the app loader from the raw
/// JSON; core carries no signal state.
fn deserialize_sort_dir<'de, D>(deserializer: D) -> Result<SortDir, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    Ok(match value.as_str() {
        "asc" => SortDir::Asc,
        "desc" => SortDir::Desc,
        _ => SortDir::default(),
    })
}

impl SortDir {
    pub fn is_ascending(self) -> bool {
        matches!(self, SortDir::Asc)
    }
}

impl From<bool> for SortDir {
    fn from(ascending: bool) -> Self {
        if ascending {
            SortDir::Asc
        } else {
            SortDir::Desc
        }
    }
}

/// Persisted sort configuration (DESIGN.md §5.2 / §8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct SortSpec {
    #[serde(deserialize_with = "deserialize_sort_key")]
    pub key: SortKey,
    #[serde(deserialize_with = "deserialize_sort_dir")]
    pub dir: SortDir,
    /// Directories always sort before files in P0 (kept in the schema for
    /// future "mix files and folders" options).
    pub dirs_first: bool,
}

impl Default for SortSpec {
    fn default() -> Self {
        Self {
            key: SortKey::Name,
            dir: SortDir::Asc,
            dirs_first: true,
        }
    }
}

impl SortSpec {
    pub fn order(self) -> SortOrder {
        SortOrder {
            key: self.key,
            ascending: self.dir.is_ascending(),
        }
    }

    pub fn from_order(order: SortOrder) -> Self {
        Self {
            key: order.key,
            dir: SortDir::from(order.ascending),
            dirs_first: true,
        }
    }
}

// --- Personalization data model (F6-38) -----------------------------------
//
// These types are deliberately GPUI-free and live in `model` so they can be
// unit tested headlessly. `settings.rs` owns their persistence, caps and
// duplicate pruning; the UI layer wires them through `Settings` methods.

/// Maximum number of named searches persisted in settings.
pub const MAX_SAVED_SEARCHES: usize = 50;
/// Maximum byte length of a saved search's display name.
pub const MAX_SAVED_SEARCH_NAME_BYTES: usize = 128;
/// Maximum byte length of a saved search query (matches `settings::MAX_QUERY_BYTES`).
pub const MAX_SAVED_SEARCH_QUERY_BYTES: usize = 1024;
/// Maximum byte length of a bookmark label.
pub const MAX_BOOKMARK_LABEL_BYTES: usize = 128;
/// Maximum number of labeled bookmarks (tracks `settings::MAX_BOOKMARKS`).
pub const MAX_BOOKMARK_LABELS: usize = 50;

/// Shared text rule for persisted personalization values: non-empty after
/// trimming, bounded on the raw byte length, and free of embedded NUL.
fn sane_personal_text(value: &str, max_bytes: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max_bytes && !value.contains('\0')
}

/// A named, reusable search query (F6-38 personalization).
///
/// Persisted as `saved_searches: [{ "name": ..., "query": ... }]`. Values are
/// normalized (trimmed) on construction; entries that are blank, oversized or
/// contain NUL are dropped by `Settings::validate` after deserialization.
/// Names are compared case-insensitively for lookup and duplicate detection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct SavedSearch {
    /// User-facing name, unique (case-insensitively) within the settings list.
    pub name: String,
    /// Search expression replayed by the UI; the query language is unchanged.
    pub query: String,
}

impl SavedSearch {
    /// Build a normalized entry, or `None` for blank/oversized/NUL text.
    pub fn new(name: &str, query: &str) -> Option<Self> {
        let search = Self {
            name: name.trim().to_owned(),
            query: query.trim().to_owned(),
        };
        search.is_valid().then_some(search)
    }

    /// Whether both fields are usable for persistence.
    pub fn is_valid(&self) -> bool {
        sane_personal_text(&self.name, MAX_SAVED_SEARCH_NAME_BYTES)
            && sane_personal_text(&self.query, MAX_SAVED_SEARCH_QUERY_BYTES)
    }

    /// Case-insensitive key used for duplicate detection and lookup.
    pub fn name_key(&self) -> String {
        // Trim here, not just on insert: settings.json can be hand-edited and
        // must still resolve the same saved search by name.
        self.name.trim().to_lowercase()
    }
}

/// A user label attached to a bookmarked path (F6-38 personalization).
///
/// Persisted as `bookmark_labels: [{ "path": ..., "label": ... }]`. This type
/// owns label validation only; the full path rule (non-empty, bounded,
/// NUL-free) is applied by `Settings::validate` with the same `sane_path`
/// check used for `bookmarks`, keeping this module independent of settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct BookmarkLabel {
    /// Bookmark path the label belongs to; unique within the settings list.
    pub path: PathBuf,
    /// Short user-facing description of the bookmark.
    pub label: String,
}

impl BookmarkLabel {
    /// Build a normalized entry, rejecting an empty path or an unusable label.
    pub fn new(path: &Path, label: &str) -> Option<Self> {
        if path.as_os_str().is_empty() {
            return None;
        }
        let entry = Self {
            path: path.to_path_buf(),
            label: label.trim().to_owned(),
        };
        entry.is_valid().then_some(entry)
    }

    /// Whether the label is usable for persistence (path checked by settings).
    pub fn is_valid(&self) -> bool {
        sane_personal_text(&self.label, MAX_BOOKMARK_LABEL_BYTES)
    }
}

/// Clamp a selection index into `0..len` (0 for an empty list).
pub fn clamp_index(index: usize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        index.min(len - 1)
    }
}

/// Move the selection by `delta` rows, clamped to the list bounds.
pub fn step_selection(selected: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let last = len - 1;
    let stepped = if delta >= 0 {
        selected.saturating_add(delta as usize)
    } else {
        selected.saturating_sub(delta.unsigned_abs())
    };
    stepped.min(last)
}

pub fn first_index(_len: usize) -> usize {
    0
}

pub fn last_index(len: usize) -> usize {
    len.saturating_sub(1)
}

/// Cheap content fingerprint used by the 10s reconciliation timer to detect
/// changes the OS watcher missed (or that happened while watching was broken).
///
/// `modified` is hashed with sub-second precision and `is_symlink` is hashed
/// too, so a same-second/same-size rewrite or a file→symlink swap is visible
/// to the fallback scan. Pre-epoch timestamps still hash as `None`. The OS
/// watcher remains the primary detector; this is a backstop, not a content hash.
pub fn fingerprint(entries: &[Entry]) -> u64 {
    let mut hasher = DefaultHasher::new();
    entries.len().hash(&mut hasher);
    for entry in entries {
        entry.name.hash(&mut hasher);
        entry.is_dir.hash(&mut hasher);
        entry.is_symlink.hash(&mut hasher);
        entry.is_file.hash(&mut hasher);
        entry.size.hash(&mut hasher);
        entry.modified.and_then(unix_time_parts).hash(&mut hasher);
    }
    hasher.finish()
}

fn unix_time_parts(time: SystemTime) -> Option<(i64, u32)> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => Some((duration.as_secs() as i64, duration.subsec_nanos())),
        Err(_) => None,
    }
}

/// `1023 B`, `1.5 K`, `12.3 M`, ... (binary units, 1 K = 1024 B).
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "K", "M", "G", "T", "P"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Format a modification time in local time as `YYYY-MM-DD HH:MM`.
pub fn human_datetime(time: Option<SystemTime>) -> String {
    let Some(time) = time else {
        return VALUE_UNKNOWN.to_string();
    };
    let datetime: chrono::DateTime<chrono::Local> = time.into();
    datetime.format("%Y-%m-%d %H:%M").to_string()
}

/// Relative age (`3分前`, `2時間前`, ...) used in the status bar.
///
/// Pure variant: both the reference time and `now` are arguments, so callers
/// (and tests) can pin the clock and avoid time-dependent flakiness.
pub fn human_age_at(time: Option<SystemTime>, now: SystemTime) -> String {
    let Some(time) = time else {
        return VALUE_UNKNOWN.to_string();
    };
    let Ok(elapsed) = now.duration_since(time) else {
        return AGE_FUTURE.to_string();
    };
    let secs = elapsed.as_secs();
    if secs < 60 {
        AGE_JUST_NOW.to_string()
    } else if secs < 3600 {
        format!("{}{}", secs / 60, AGE_MINUTES_SUFFIX)
    } else if secs < 86_400 {
        format!("{}{}", secs / 3600, AGE_HOURS_SUFFIX)
    } else if secs < 86_400 * 365 {
        format!("{}{}", secs / 86_400, AGE_DAYS_SUFFIX)
    } else {
        format!("{}{}", secs / (86_400 * 365), AGE_YEARS_SUFFIX)
    }
}

/// Relative age against the current wall clock. Thin wrapper around
/// [`human_age_at`] so production code keeps a zero-argument call site.
pub fn human_age(time: Option<SystemTime>) -> String {
    human_age_at(time, SystemTime::now())
}

/// Path shown in the status bar / used for the window title.
pub fn display_path(path: &Path) -> String {
    path.display().to_string()
}

/// Unique folder name following the `新しいフォルダ (2)` convention.
pub fn unique_child_name(dir: &Path, base: &str) -> String {
    let mut candidate = base.to_string();
    let mut counter = 2u32;
    loop {
        let path = dir.join(&candidate);
        // Mirror `ops::unique_path`: `exists()` follows the link and reports
        // false for a dangling symlink, but the name is still occupied and
        // `create_dir` would fail with EEXIST on it forever. Skip it too.
        if !path.exists() && !path.is_symlink() {
            return candidate;
        }
        candidate = format!("{base} ({counter})");
        counter += 1;
        if counter > 10_000 {
            return candidate;
        }
    }
}

/// Create a uniquely named folder inside `dir`.
///
/// Blocking: call this on the background executor, never on the UI thread.
/// Retries with the next name when a concurrent creator wins the race
/// (`create_dir` returns `AlreadyExists`).
pub fn create_unique_folder(dir: &Path) -> Result<PathBuf, String> {
    for _ in 0..100 {
        let name = unique_child_name(dir, "新しいフォルダ");
        let path = dir.join(&name);
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    Err(format!(
        "{}: 一意なフォルダ名を作成できません",
        dir.display()
    ))
}

/// Pure: filesystem root path for the current OS.
///
/// POSIX keeps the historical `/`. Windows uses `C:\`, the conventional system
/// drive that exists on every installation. No filesystem access is performed,
/// so the result is deterministic and unit-testable on every host.
pub fn root_path_for_platform() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        PathBuf::from(r"C:\")
    }
    #[cfg(not(target_os = "windows"))]
    {
        PathBuf::from("/")
    }
}

/// Pure: user-facing label for an OS filesystem root.
///
/// POSIX always returns `"/"`. Windows returns the drive prefix (`"C:"`) when
/// `path` carries one, otherwise `"この PC"` — the Explorer-style label for the
/// virtual root (e.g. a UNC root or a bare `\`).
pub fn root_display_for_platform(path: &Path) -> String {
    #[cfg(target_os = "windows")]
    {
        use std::path::{Component, Prefix};
        let drive = path.components().find_map(|component| match component {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(letter) => Some(format!("{}:", char::from(letter))),
                _ => None,
            },
            _ => None,
        });
        drive.unwrap_or_else(|| "この PC".to_string())
    }
    #[cfg(not(target_os = "windows"))]
    {
        // The POSIX label does not depend on the path.
        let _ = path;
        "/".to_string()
    }
}

/// Pure: whether `path` denotes a filesystem root on the current OS.
///
/// `has_root()` excludes empty / drive-relative paths; `parent().is_none()`
/// excludes children such as `/home` or `C:\Windows`.
pub fn is_root_path(path: &Path) -> bool {
    path.has_root() && path.parent().is_none()
}

/// Breadcrumb segments: `("/", "/"), ("home", "/home"), ("testuser", "/home/testuser")`.
/// The root segment label is OS-specific via [`root_display_for_platform`].
pub fn breadcrumb_segments(path: &Path) -> Vec<(String, PathBuf)> {
    use std::path::Component;
    let mut segments = Vec::new();
    let mut accumulated = PathBuf::new();
    for component in path.components() {
        accumulated.push(component.as_os_str());
        match component {
            Component::RootDir => {
                segments.push((root_display_for_platform(&accumulated), accumulated.clone()))
            }
            Component::Normal(name) => {
                segments.push((name.to_string_lossy().to_string(), accumulated.clone()))
            }
            _ => {}
        }
    }
    segments
}

/// `dir` itself for files/lists, but for the list header we need the count.
pub fn parent_dir(path: &Path) -> Option<PathBuf> {
    path.parent().map(Path::to_path_buf)
}

// ---------------------------------------------------------------------------
// AZ11 / AZ12: transient view-state snapshot contract
// ---------------------------------------------------------------------------

/// AZ11: key for directory disclosure state in a full view-state snapshot.
///
/// There is no persisted `expanded_dirs` field today and `UndoAction` records
/// only file operations, so an undo mixed with a view/era switch has nowhere
/// to restore which folders were open. Keep the key as a pure contract so a
/// later snapshot implementation cannot silently omit it.
pub const TREE_STATE_KEY_EXPANDED_DIRS: &str = "expanded_dirs";

/// AZ12: search-state keys a full view-state snapshot must preserve.
///
/// `query`/`scope` alone lose recent/saved searches and the filter state when
/// an era switch is undone. These are pure key names: the UI owns the values,
/// core owns the contract that every capture must cover.
pub const SEARCH_STATE_KEYS: &[&str] = &[
    "query",
    "scope",
    "mode",
    "kind",
    "extension_filter",
    "name_filter",
    "recent_searches",
    "saved_searches",
];

/// Every transient key a complete view-state snapshot must cover (AZ11+AZ12).
pub fn view_state_snapshot_keys() -> Vec<&'static str> {
    let mut keys = Vec::with_capacity(SEARCH_STATE_KEYS.len() + 1);
    keys.push(TREE_STATE_KEY_EXPANDED_DIRS);
    keys.extend_from_slice(SEARCH_STATE_KEYS);
    keys
}

/// Pure snapshot of the transient UI state an undo/redo of a view/era switch
/// must restore (AZ11/AZ12). Derived `PartialEq` is the equality contract: a
/// capture that drops any field below is *not* equal to the state it replaced,
/// which is exactly the regression the tests pin. GPUI-free on purpose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewStateSnapshot {
    /// Expanded directory paths, in tree order (AZ11).
    pub expanded_dirs: Vec<PathBuf>,
    /// Search query text (AZ12).
    pub search_query: String,
    /// Directory the search was rooted at.
    pub search_scope: PathBuf,
    /// Name vs content search mode.
    pub search_mode: String,
    /// File-kind filter.
    pub search_kind: String,
    /// Extension filter text.
    pub extension_filter: String,
    /// Name filter text.
    pub name_filter: String,
    /// Recently used queries shown as chips.
    pub recent_searches: Vec<String>,
    /// Named saved searches (reuses the persisted core contract).
    pub saved_searches: Vec<SavedSearch>,
}

impl ViewStateSnapshot {
    /// Whether `other` carries exactly the same transient state (AZ12).
    /// Delegates to derived `PartialEq` so a newly added field is compared
    /// automatically instead of being skipped by a hand-written comparison.
    pub fn matches(&self, other: &Self) -> bool {
        self == other
    }
}

#[cfg(test)]
mod grid_tests;
#[cfg(test)]
mod location_tests;
#[cfg(test)]
mod permission_tests;
#[cfg(test)]
mod personalization_tests;
#[cfg(test)]
mod selection_tests;
#[cfg(test)]
mod tests;
