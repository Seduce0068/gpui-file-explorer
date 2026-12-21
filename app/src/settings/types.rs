// SPDX-License-Identifier: AGPL-3.0-or-later
//! Persisted view, window-session, save-error, fingerprint, and column-pref
//! types shared by the settings module and its persistence helpers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use gpui_kit::{bounds, point, px, size, Window, WindowBounds};

use crate::history::{retain_last_n, History, HistorySnapshot};
use crate::strings::STATUS_SETTINGS_SAVE_CHANGED_ON_DISK;
use crate::tabs::Tab;

use super::{sane_path, MAX_HISTORY_ENTRIES, MAX_WINDOW_SIZE_PX, MIN_WINDOW_SIZE_PX};

/// List view mode: the detailed list or the icon grid. Persisted in
/// `settings.json` as `"details"` / `"icons"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewLayout {
    #[default]
    Details,
    Icons,
}

/// Deserialize a persisted view layout, mapping unknown names (e.g. a future
/// `"list"`) to the default instead of backing up the entire settings file.
/// The loader detects genuinely unknown strings from the raw JSON and makes
/// that load read-only.
pub(super) fn deserialize_view_layout<'de, D>(deserializer: D) -> Result<ViewLayout, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    Ok(match value.as_str() {
        "details" => ViewLayout::Details,
        "icons" => ViewLayout::Icons,
        _ => ViewLayout::default(),
    })
}

/// Frame state of a window, persisted alongside its bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowMode {
    #[default]
    Windowed,
    Maximized,
    Fullscreen,
}

/// Unknown persisted mode falls back to Windowed so one bad enum value cannot
/// back up the whole settings file. As with the other enum deserializers, the
/// loader detects the unknown string from the raw JSON so the session stays
/// read-only and the original value survives on disk.
fn deserialize_window_mode<'de, D>(deserializer: D) -> Result<WindowMode, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    Ok(match value.as_str() {
        "windowed" => WindowMode::Windowed,
        "maximized" => WindowMode::Maximized,
        "fullscreen" => WindowMode::Fullscreen,
        _ => WindowMode::default(),
    })
}

/// Last known frame of one window, in GPUI screen pixels.
///
/// This is window-scoped state: it belongs to the `WindowSession` that owns
/// the window, never to the application as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowBoundsState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Persisted frame mode. An unknown string falls back to `Windowed` and
    /// keeps the load read-only so the original value survives on disk.
    #[serde(deserialize_with = "deserialize_window_mode")]
    pub mode: WindowMode,
}

impl WindowBoundsState {
    /// Read the current frame from a live window. `None` for an unusable frame
    /// (minimized/headless windows can report degenerate values).
    pub fn from_window(window: &Window) -> Option<Self> {
        let window_bounds = window.window_bounds();
        let frame = window_bounds.get_bounds();
        let mode = match window_bounds {
            WindowBounds::Windowed(_) => WindowMode::Windowed,
            WindowBounds::Maximized(_) => WindowMode::Maximized,
            WindowBounds::Fullscreen(_) => WindowMode::Fullscreen,
        };
        let state = Self {
            x: frame.origin.x.as_f32(),
            y: frame.origin.y.as_f32(),
            width: frame.size.width.as_f32(),
            height: frame.size.height.as_f32(),
            mode,
        };
        state.is_valid().then_some(state)
    }

    /// Reject NaN/infinite coordinates and degenerate sizes from an untrusted
    /// settings file before they reach GPUI's window creation path.
    pub fn is_valid(&self) -> bool {
        let finite = |value: f32| value.is_finite() && value.abs() <= 100_000.0;
        finite(self.x)
            && finite(self.y)
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width >= MIN_WINDOW_SIZE_PX
            && self.height >= MIN_WINDOW_SIZE_PX
            && self.width <= MAX_WINDOW_SIZE_PX
            && self.height <= MAX_WINDOW_SIZE_PX
    }

    /// Convert to GPUI's launch-time bounds, or `None` when the saved value is
    /// unusable (the caller then keeps the previous centered fallback).
    pub fn as_window_bounds(&self) -> Option<WindowBounds> {
        if !self.is_valid() {
            return None;
        }
        let frame = bounds(
            point(px(self.x), px(self.y)),
            size(px(self.width), px(self.height)),
        );
        Some(match self.mode {
            WindowMode::Windowed => WindowBounds::Windowed(frame),
            WindowMode::Maximized => WindowBounds::Maximized(frame),
            WindowMode::Fullscreen => WindowBounds::Fullscreen(frame),
        })
    }
}

/// Back/forward history of a single tab. `back` is oldest-first, `forward` is
/// next-first (the order `History::go_forward` returns entries).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabSession {
    pub cwd: PathBuf,
    #[serde(default)]
    pub back: Vec<PathBuf>,
    #[serde(default)]
    pub forward: Vec<PathBuf>,
}

impl TabSession {
    /// Snapshot a tab's navigation history through `History`'s snapshot API.
    /// The returned stacks use the persisted order: `back` oldest-first,
    /// `forward` next-first.
    pub fn from_tab(tab: &Tab) -> Self {
        let snapshot = tab.history.snapshot();
        Self {
            cwd: tab.cwd.clone(),
            back: snapshot.back,
            forward: snapshot.forward,
        }
    }

    /// Rebuild a `History` with the same back/forward stacks.
    ///
    /// Paths that serde cannot persist are dropped and the combined budget is
    /// enforced here, at the settings boundary, so the stored representation
    /// stays identical to the one `validate()` accepts on load. The stacks are
    /// then installed directly through `History::restore` — no synthetic
    /// navigation is needed.
    pub fn to_history(&self) -> History {
        let mut forward: Vec<PathBuf> = self
            .forward
            .iter()
            .filter(|path| sane_path(path))
            .cloned()
            .collect();
        // `forward` is next-first, so plain `truncate` keeps the nearest
        // entries. `back` is oldest-first: `truncate` would drop the recent
        // tail, so keep the last n, exactly as `History::restore` does on load.
        forward.truncate(MAX_HISTORY_ENTRIES);
        let mut back: Vec<PathBuf> = self
            .back
            .iter()
            .filter(|path| sane_path(path))
            .cloned()
            .collect();
        retain_last_n(&mut back, MAX_HISTORY_ENTRIES.saturating_sub(forward.len()));

        let mut history = History::new();
        history.restore(HistorySnapshot { back, forward });
        history
    }
}

/// Session of one window: frame plus its tabs and per-tab navigation history.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowSession {
    #[serde(default)]
    pub bounds: Option<WindowBoundsState>,
    #[serde(default)]
    pub tabs: Vec<TabSession>,
    #[serde(default)]
    pub active_tab: usize,
}

/// Why a settings write failed, so callers can show an accurate recovery hint
/// instead of a generic "check permissions or disk space" message (U03).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSaveError {
    /// Serialized settings exceeded `MAX_SETTINGS_BYTES`.
    TooLarge,
    /// Another instance held the lock file (or the lock could not be acquired).
    Locked,
    /// Any other I/O failure, including an unavailable config directory.
    Io,
}

impl SettingsSaveError {
    /// Named refusal for "the file changed on disk since this snapshot was
    /// loaded" (BF04). It is an alias of the generic `Io` discriminant so the
    /// exhaustive status mapper in `main.rs` keeps compiling; the concrete,
    /// downcastable signal is [`ChangedOnDisk`] and
    /// [`Settings::changed_on_disk`].
    #[allow(non_upper_case_globals)]
    pub const ChangedOnDisk: Self = Self::Io;
}

/// Payload attached to the `std::io::Error` returned by [`Settings::save_to`]
/// when the on-disk file no longer matches the state this snapshot loaded
/// from. A dedicated error (rather than a bare `Io`) lets callers tell a
/// lost-update race from a permission or disk-space failure (BF04).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangedOnDisk;

impl std::fmt::Display for ChangedOnDisk {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(STATUS_SETTINGS_SAVE_CHANGED_ON_DISK)
    }
}

impl std::error::Error for ChangedOnDisk {}

/// A snapshot of the on-disk settings file: length, mtime and a content hash.
/// `std` only — FNV-1a over bytes the loader already read is enough to detect
/// any rewrite (including one with an unchanged length).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DiskFingerprint {
    pub(super) len: u64,
    pub(super) modified_ns: Option<u128>,
    pub(super) hash: u64,
}

#[derive(Clone, Debug, Default)]
struct FingerprintState {
    path: Option<PathBuf>,
    fingerprint: Option<DiskFingerprint>,
}

/// Remembers which file a [`Settings`] snapshot came from and what that file
/// looked like. `PartialEq` deliberately ignores this value: two snapshots
/// with the same preferences compare equal even when loaded from different
/// revisions. Path-scoping matters because `save_to` is also used with
/// injectable alternative paths in tests and tooling.
#[derive(Clone, Debug, Default)]
pub struct LoadFingerprint(std::cell::RefCell<FingerprintState>);

impl PartialEq for LoadFingerprint {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl LoadFingerprint {
    pub(super) fn capture(&self, path: &Path, fingerprint: Option<DiskFingerprint>) {
        *self.0.borrow_mut() = FingerprintState {
            path: Some(path.to_path_buf()),
            fingerprint,
        };
    }

    /// BL04: record the baseline produced by our *own* successful save.
    /// A failed post-write re-read yields `None`; capturing that would erase the
    /// previous baseline and make `conflicts_with` always return false — i.e.
    /// permanently disable the lost-update guard. Keep the stale baseline
    /// instead, so writes keep conflicting until a fresh load establishes a new
    /// one (the same restart recovery a refused save already uses, R2/BJ06).
    pub(super) fn capture_after_save(&self, path: &Path, fingerprint: Option<DiskFingerprint>) {
        if let Some(fingerprint) = fingerprint {
            self.capture(path, Some(fingerprint));
        }
    }

    /// Whether writing `path` would overwrite a file that changed since this
    /// snapshot was loaded. No baseline (fresh install, backup already taken,
    /// or a different injectable path) means no conflict to report.
    pub(super) fn conflicts_with(&self, path: &Path, current: Option<DiskFingerprint>) -> bool {
        let state = self.0.borrow();
        matches!(
            (state.path.as_deref(), state.fingerprint),
            (Some(loaded_from), Some(base)) if loaded_from == path && current != Some(base)
        )
    }
}

/// Canonical persisted keys of the four details-view columns, in the order
/// they are rendered by default. The strings match `SortKey`'s serde names so
/// the settings UI and the header can share one vocabulary.
pub const COLUMN_KEYS: [&str; 4] = ["name", "kind", "size", "modified"];
/// Smallest usable width (px) of a persisted list column.
pub const COLUMN_MIN_WIDTH: f32 = 60.0;
/// Largest usable width (px) of a persisted list column.
pub const COLUMN_MAX_WIDTH: f32 = 600.0;

/// Whether `key` names one of the built-in list columns.
pub fn is_known_column_key(key: &str) -> bool {
    COLUMN_KEYS.contains(&key)
}

/// Built-in width (px) of a column key. `0.0` means "stretch": the Name column
/// historically uses `flex_1` in the header instead of a fixed cell width.
pub fn default_column_width(key: &str) -> f32 {
    match key {
        "name" => 0.0,
        "kind" | "size" => 90.0,
        "modified" => 150.0,
        _ => 0.0,
    }
}

/// Deserialize the visible-column list. Unknown keys are detected by the
/// loader from the raw JSON, so a newer build's column name makes the load
/// read-only instead of being silently dropped and then overwritten on the
/// next save. `validate()` still removes them in memory.
fn deserialize_column_visible<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Vec::<String>::deserialize(deserializer)
}

/// Same fallback rule as [`deserialize_column_visible`], for width keys.
fn deserialize_column_widths<'de, D>(deserializer: D) -> Result<HashMap<String, f32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    HashMap::<String, f32>::deserialize(deserializer)
}

/// Persisted visibility, order and width of the details-view columns.
///
/// Added after v1: a legacy settings file without a `column_prefs` key gets
/// [`ColumnPrefs::default`] through the field-level `#[serde(default)]`, so the
/// header renders exactly as before. `visible` stores keys in display order;
/// `widths` holds only explicit overrides (missing keys keep the built-in
/// width, so a future change of the built-in value still takes effect).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnPrefs {
    /// Visible column keys in display order. Defaults to all four keys.
    #[serde(default, deserialize_with = "deserialize_column_visible")]
    pub visible: Vec<String>,
    /// Per-column width overrides in px, keyed by [`COLUMN_KEYS`]. Empty by
    /// default; invalid/unknown entries are dropped by [`ColumnPrefs::validate`].
    #[serde(default, deserialize_with = "deserialize_column_widths")]
    pub widths: HashMap<String, f32>,
}

impl Default for ColumnPrefs {
    fn default() -> Self {
        Self {
            visible: COLUMN_KEYS.iter().map(|key| (*key).to_string()).collect(),
            widths: HashMap::new(),
        }
    }
}

impl ColumnPrefs {
    /// Harden a deserialized value: drop unknown keys (already reported during
    /// parsing by the field deserializers, which keeps the load read-only),
    /// collapse duplicates without reordering the survivors, and drop
    /// out-of-range or non-finite widths. An empty visibility list falls back
    /// to the default order so the header can never disappear entirely.
    pub fn validate(&mut self) {
        let mut seen = HashSet::with_capacity(self.visible.len());
        let mut visible = Vec::with_capacity(self.visible.len().min(COLUMN_KEYS.len()));
        for key in std::mem::take(&mut self.visible) {
            if !is_known_column_key(&key) {
                continue;
            }
            if seen.insert(key.clone()) {
                visible.push(key);
            }
        }
        self.visible = if visible.is_empty() {
            COLUMN_KEYS.iter().map(|key| (*key).to_string()).collect()
        } else {
            visible
        };

        let mut widths = HashMap::new();
        for (key, width) in std::mem::take(&mut self.widths) {
            if !is_known_column_key(&key) {
                continue;
            }
            if width.is_finite() && (COLUMN_MIN_WIDTH..=COLUMN_MAX_WIDTH).contains(&width) {
                widths.insert(key, width);
            }
        }
        self.widths = widths;
    }
}
