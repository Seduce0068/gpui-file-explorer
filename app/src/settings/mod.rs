// SPDX-License-Identifier: AGPL-3.0-or-later
//! Persistent user settings (`~/.config/gpui-file-explorer/settings.json`).
//!
//! Schema follows DESIGN.md §5.7 / §8.1:
//!
//! ```json
//! {
//!   "version": 1,
//!   "last_dir": "<home>/document",
//!   "sort": { "key": "name", "dir": "asc", "dirs_first": true },
//!   "show_hidden": false,
//!   "show_thumbnails": true,
//!   "view": "details",
//!   "theme": "dark",
//!   "theme_choice": "dark",
//!   "terminal_command": "konsole",
//!   "recent_dirs": ["/tmp"],
//!   "bookmarks": ["<home>"],
//!   "bookmark_labels": [{ "path": "<home>", "label": "home" }],
//!   "tabs": ["<home>", "/tmp"],
//!   "active_tab": 0,
//!   "recent_searches": ["TODO"],
//!   "saved_searches": [{ "name": "todos", "query": "TODO" }],
//!   "windows": [
//!     {
//!       "bounds": { "x": 80, "y": 60, "width": 1100, "height": 700, "mode": "windowed" },
//!       "tabs": [
//!         { "cwd": "<home>", "back": ["/tmp"], "forward": [] },
//!         { "cwd": "/tmp", "back": [], "forward": [] }
//!       ],
//!       "active_tab": 0
//!     }
//!   ]
//! }
//! ```
//!
//! ## Window scope
//!
//! Session state (frame bounds, tabs and each tab's back/forward history) is
//! **owned by a window**, not by the application: `windows[i]` is the session
//! of the i-th window in creation order. Only one window is opened today, so
//! `windows[0]` is the primary window and is the entry restored at launch. A
//! future second window must append its own entry instead of sharing the
//! primary one; closing a window updates only its own entry. The legacy
//! top-level `tabs` / `active_tab` fields remain as a path-only mirror for
//! older settings files.
//!
//! Untrusted on-disk input is validated in three layers: serde enforces field
//! types, [`Settings::migrate`] classifies the schema version (unknown newer
//! versions are loaded but never written back), and [`Settings::validate`]
//! enforces ranges/caps and drops unusable paths. [`Settings::save_to`] always
//! stamps the current [`SCHEMA_VERSION`] on what it writes.
//!
//! An unrecognized persisted enum string (e.g. `"view": "list"` from a newer
//! build) is likewise kept read-only: the field deserializers substitute the
//! default so loading never fails, but [`Settings::load_from`] cross-checks the
//! raw JSON with [`detect_unknown_persisted_enum`] and marks that load
//! read-only with a [`Settings::load_error`] reason. Saving is a no-op in that
//! state, so the original string is never overwritten by the fallback (which a
//! newer build may understand). The one deliberate exception is the theme:
//! `"system"` is a recognized preference even though `ThemeMode` cannot
//! represent it. It is persisted in [`ThemeChoice`] and resolved against the
//! observed system appearance by the UI ([`resolve_theme`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use gpui_kit::component::ThemeMode;

use crate::model::{SortDir, SortKey, SortSpec};
// Personalization types live in `model` (GPUI-free) but are re-exported here
// so the UI layer has a single import site for persisted settings state. The
// byte-limit constants are part of that UI-facing surface but unused inside
// this binary until the panels land (same pattern as the `model::error` re-export).
#[allow(unused_imports)]
pub use crate::model::{
    BookmarkLabel, SavedSearch, MAX_BOOKMARK_LABELS, MAX_BOOKMARK_LABEL_BYTES, MAX_SAVED_SEARCHES,
    MAX_SAVED_SEARCH_NAME_BYTES, MAX_SAVED_SEARCH_QUERY_BYTES,
};

use tracing::warn;

/// Directory name under the platform config dir.
pub const APP_DIR: &str = "gpui-file-explorer";
/// Current settings schema version. Written on every save.
pub const SCHEMA_VERSION: u32 = 1;
/// Oldest accepted schema version. A missing `version` field deserializes to
/// 0 and is treated as a legacy v1 file.
pub const LEGACY_SCHEMA_VERSION: u32 = 0;
/// Maximum number of remembered recent directories.
pub const MAX_RECENT_DIRS: usize = 10;
/// Maximum number of bookmarked directories.
pub const MAX_BOOKMARKS: usize = 50;
/// Maximum number of remembered search queries.
pub const MAX_RECENT_SEARCHES: usize = 10;
/// Runtime tab cap used by the UI. Settings loading deliberately does **not**
/// truncate to this value: silently dropping tabs (and their back/forward
/// history) on startup is data loss. The runtime applies this cap explicitly;
/// settings only log a warning when a loaded file exceeds it.
pub const MAX_TABS: usize = 32;
/// Maximum number of window sessions kept in settings. Each window owns one
/// entry; the primary window is always index 0.
pub const MAX_WINDOW_SESSIONS: usize = 8;
/// `History::max_back` is 200 and back + forward can never exceed it, so the
/// persisted stacks use the same budget.
pub const MAX_HISTORY_ENTRIES: usize = 200;
/// Bounds smaller than this are almost certainly a corrupt/stray value.
pub const MIN_WINDOW_SIZE_PX: f32 = 320.0;
/// Guard against absurd saved sizes (e.g. a corrupt file or 8K-tiled setups).
pub const MAX_WINDOW_SIZE_PX: f32 = 8192.0;
/// Refuse to parse a settings file larger than this (hardening against a
/// crafted file exhausting memory at startup). Oversized files are backed up
/// like corrupt ones.
///
/// Derived from the legal data volume, not an arbitrary guess: the runtime
/// keeps up to `MAX_WINDOW_SESSIONS` (8) windows × `MAX_TABS` (32) tabs × 200
/// history paths per tab (back + forward share one `MAX_HISTORY_ENTRIES`
/// budget) ≈ 51,200 paths, plus the legacy top-level lists and metadata. At a
/// realistic ~100 bytes per JSON-escaped path that is ~5 MiB, so 8 MiB leaves
/// headroom. Loading no longer truncates tabs, so this byte limit — not a tab
/// count — is the only bound on a legitimate session; a full but legitimate
/// file must never be backed up as if it were corrupt.
pub const MAX_SETTINGS_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum byte length of a single persisted path.
pub const MAX_PATH_BYTES: usize = 4096;
/// Maximum byte length of a persisted search query.
pub const MAX_QUERY_BYTES: usize = 1024;
/// Maximum byte length of the persisted terminal launch command. It is split
/// into argv by the UI, so this is a generous bound for a program + flags.
pub const MAX_TERMINAL_COMMAND_BYTES: usize = 1024;
/// Keymap override cap enforced when *adding* an override. Like the other list
/// caps, loading never truncates: a file with more valid overrides keeps them
/// all and only logs a warning (AV02/BB18). The shipped table has fewer than
/// 50 actions, so 64 leaves headroom for user bindings.
pub const MAX_KEYMAP_OVERRIDES: usize = 64;
/// Maximum byte length of one keymap action name or chord string (both sides
/// of a `(action, chord)` pair get the same bound).
pub const MAX_CHORD_BYTES: usize = 64;

/// Classification of a persisted schema version before normalization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SchemaStatus {
    /// Legacy (missing/zero) or current version: safe to load and save.
    Supported,
    /// A newer build wrote this file; unknown fields must survive, so the
    /// session is read-only even though the values are kept in memory.
    Future(u32),
}

fn schema_status(loaded_version: u32) -> SchemaStatus {
    if (LEGACY_SCHEMA_VERSION..=SCHEMA_VERSION).contains(&loaded_version) {
        SchemaStatus::Supported
    } else {
        SchemaStatus::Future(loaded_version)
    }
}

/// A persisted path is usable only if it is non-empty, bounded, free of an
/// embedded NUL (which would make every filesystem call fail) and valid UTF-8.
/// serde's `PathBuf` serializer cannot encode non-UTF-8 paths, so accepting one
/// here would make every subsequent `save_to` fail.
fn sane_path(path: &Path) -> bool {
    let bytes = path.as_os_str().as_encoded_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_PATH_BYTES
        && !bytes.contains(&0)
        && path.to_str().is_some()
}

fn sane_query(query: &str) -> bool {
    !query.is_empty() && query.len() <= MAX_QUERY_BYTES && !query.contains('\0')
}

/// Clamp an active-tab index after its tab list was filtered.
///
/// `validate()` applies this on load; `sanitize_paths_for_save()` applies the
/// same rule to the snapshot before writing. Without the second call, a
/// non-UTF-8 tab dropped only from the serialized copy could leave an index
/// that selects a different tab after restart (BE09).
fn clamp_active_tab(active: &mut usize, tab_count: usize) {
    *active = (*active).min(tab_count.saturating_sub(1));
}

/// Platform default terminal emulator command.
///
/// Linux targets Kubuntu/KDE, where `konsole` is available. Other platforms
/// have no universally installed emulator, so the action starts disabled
/// there until the user supplies a command.
///
/// This value is used by `Settings::default()` (which the Alt+T dialog uses to
/// prefill an empty editor) and by tests. It is deliberately **not** the serde
/// default for a missing `terminal_command` key: an absent/blank key loads as
/// the portable empty "unset" value, while a value the user explicitly wrote —
/// even if it happens to equal this platform default — is preserved verbatim.
fn default_terminal_command() -> String {
    if cfg!(target_os = "linux") {
        "konsole".to_string()
    } else {
        String::new()
    }
}

/// Persisted theme default. Older settings files predate the `theme` field, so
/// they get the app's historical dark appearance via this field-level default
/// (the container `#[serde(default)]` alone would pick `ThemeMode::Light`).
fn default_theme() -> ThemeMode {
    ThemeMode::Dark
}

/// The user's persisted theme preference: follow the desktop (`System`) or
/// force one of the two concrete `ThemeMode`s.
///
/// `ThemeMode` (from gpui-component 0.9.1) only has `Light` and `Dark`, so the
/// preference needs its own type. The resolved appearance stays in
/// [`Settings::theme`] for backward compatibility; the UI derives it from this
/// choice with [`resolve_theme`] once it has observed the window appearance.
///
/// `Dark` is the default (rather than `System`) because pre-`theme_choice`
/// settings files carry their appearance in the `theme` key, historically
/// `"dark"`. A missing `theme_choice` key is reconciled from that legacy key
/// on load, so an old file that explicitly chose `"light"` keeps its choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    Light,
    #[default]
    Dark,
    WarmLight,
    Nord,
    HighContrastLight,
    HighContrastDark,
    System,
}

impl ThemeChoice {
    /// Persisted snake_case key shared by settings JSON and the settings UI.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::WarmLight => "warm_light",
            Self::Nord => "nord",
            Self::HighContrastLight => "high_contrast_light",
            Self::HighContrastDark => "high_contrast_dark",
            Self::System => "system",
        }
    }

    /// Parse a persisted snake_case theme key into a [`ThemeChoice`].
    pub fn parse_str(value: &str) -> Option<Self> {
        match value {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "warm_light" => Some(Self::WarmLight),
            "nord" => Some(Self::Nord),
            "high_contrast_light" => Some(Self::HighContrastLight),
            "high_contrast_dark" => Some(Self::HighContrastDark),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

/// Serde fallback for a missing `theme_choice` key. Kept as a named function
/// so the field-level `#[serde(default = ...)]` is explicit and testable.
fn default_theme_choice() -> ThemeChoice {
    ThemeChoice::Dark
}

/// Deserialize the persisted theme preference.
///
/// All three known names (`light` / `dark` / `system`) are accepted; only a
/// genuinely unknown string falls back to [`default_theme_choice`]. The loader
/// detects it from the raw JSON and keeps that load read-only so the original
/// value survives on disk.
fn deserialize_theme_choice<'de, D>(deserializer: D) -> Result<ThemeChoice, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    Ok(ThemeChoice::parse_str(value.as_str()).unwrap_or_else(default_theme_choice))
}

/// Deserialize the legacy resolved theme, falling back to [`default_theme`]
/// for any unknown name instead of rejecting the whole settings file.
///
/// `ThemeMode` comes from gpui-component and only has `light` / `dark`. A
/// value written by a newer build that is *not* a known theme choice (e.g.
/// `"sepia"`) must not cause [`Settings::back_up_unusable`] to discard every
/// other setting. This mirrors the `#[serde(other)]` fallback used for
/// locally-defined enums without touching the external crate. The loader
/// detects the unknown string from the raw JSON and keeps the load read-only,
/// so it is never rewritten.
///
/// `"system"` is a **known** legacy value: it maps to the dark placeholder
/// because `ThemeMode` has no system variant, and the actual preference is
/// carried by [`ThemeChoice::System`]. It must not make the load read-only.
fn deserialize_theme<'de, D>(deserializer: D) -> Result<ThemeMode, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    Ok(match value.as_str() {
        "dark" => ThemeMode::Dark,
        "light" => ThemeMode::Light,
        "system" => default_theme(),
        _ => default_theme(),
    })
}

/// Serde default for a missing `version` key. An unversioned file predates
/// schema stamping, so it must classify as [`LEGACY_SCHEMA_VERSION`] (0) rather
/// than the current [`SCHEMA_VERSION`]; otherwise a future v1→v2 migration
/// would be skipped for exactly the oldest settings files. The container-level
/// `#[serde(default)]` still supplies the other fields' defaults, and
/// `Settings::default()` explicitly carries `SCHEMA_VERSION`.
fn legacy_schema_version() -> u32 {
    LEGACY_SCHEMA_VERSION
}

/// Serde default for the NW09 thumbnail toggle. It is additive (added after
/// v1), so older files without the key keep the Explorer-class visual clarity
/// instead of silently switching back to generic file icons.
fn default_show_thumbnails() -> bool {
    true
}

fn default_use_default_app_icons() -> bool {
    true
}

/// Legacy two-state cycle on the *resolved* mode, retained for the historical
/// serialization test only. Production code cycles the persisted preference
/// with [`next_theme_choice`] and derives the effective mode with
/// [`resolve_theme`]; this function cannot express `System` because
/// gpui-component 0.9.1 `ThemeMode` has only `Light` and `Dark`.
#[cfg(test)]
pub fn next_theme(current: ThemeMode) -> ThemeMode {
    match current {
        ThemeMode::Dark => ThemeMode::Light,
        ThemeMode::Light => ThemeMode::Dark,
    }
}

/// Resolve the effective component theme for a persisted preference.
///
/// Pure: no GPUI/`App` access here. The caller passes the currently observed
/// system appearance (obtained from GPUI's window-appearance APIs), which is
/// used only for [`ThemeChoice::System`]. The two explicit choices ignore it.
///
/// Used by the settings overlay and startup/toggle appearance resolution in
/// `main.rs`. `system` must be the observed OS appearance
/// (`cx.window_appearance().into()`), never a previously persisted theme.
pub fn resolve_theme(choice: ThemeChoice, system: ThemeMode) -> ThemeMode {
    match choice {
        ThemeChoice::Light | ThemeChoice::WarmLight | ThemeChoice::HighContrastLight => {
            ThemeMode::Light
        }
        ThemeChoice::Dark | ThemeChoice::Nord | ThemeChoice::HighContrastDark => ThemeMode::Dark,
        ThemeChoice::System => system,
    }
}

/// Cycle the persisted theme preference: `Dark -> Light -> System -> Dark`.
///
/// Unlike [`next_theme`] this keeps `System` representable, so a UI toggle can
/// offer all three options described in DESIGN.md §8.2.
///
/// Used by `toggle_theme` in `main.rs` to cycle the persisted preference.
pub fn next_theme_choice(current: ThemeChoice) -> ThemeChoice {
    match current {
        ThemeChoice::Dark => ThemeChoice::Light,
        ThemeChoice::Light => ThemeChoice::WarmLight,
        ThemeChoice::WarmLight => ThemeChoice::Nord,
        ThemeChoice::Nord => ThemeChoice::HighContrastLight,
        ThemeChoice::HighContrastLight => ThemeChoice::HighContrastDark,
        ThemeChoice::HighContrastDark => ThemeChoice::System,
        ThemeChoice::System => ThemeChoice::Dark,
    }
}

/// A persisted terminal command is usable only if it is non-empty, bounded and
/// free of embedded control characters (NUL included). The UI splits it into
/// argv instead of passing it through a shell, so control bytes have no
/// legitimate use here.
fn sane_terminal_command(command: &str) -> bool {
    !command.trim().is_empty()
        && command.len() <= MAX_TERMINAL_COMMAND_BYTES
        && !command.chars().any(char::is_control)
}

/// Whether an action is reserved and therefore must keep its shipped chord.
///
/// `open_settings` owns Ctrl+, which both the F1 help and
/// `STATUS_SETTINGS_DISCARDED` advertise as the way back into preferences. A
/// persisted override (or a dialog command) that moves or unbinds the action
/// would evict Ctrl+, leaving those static hints pointing at a dead key (L01).
/// The check is case-insensitive and trims outer whitespace, matching the
/// tolerance of the chord helpers; `KeyMap::rebind` enforces the same rule on
/// the `KeyAction` enum side.
pub fn is_reserved_action(action: &str) -> bool {
    action.trim().eq_ignore_ascii_case("open_settings")
}

/// Whether a chord's key is one of the keys reserved for dialog ownership or
/// the settings shortcut.
///
/// Only the final `+`-separated segment is the key: `f10` / `f12` contain the
/// substring "f1" but are not the reserved F1 dialog key. Comparison is
/// case-insensitive and the segment is trimmed, so `ctrl + ,` is recognised
/// just like `ctrl+,` (L02): `parse_chord` ignores internal whitespace and
/// would otherwise normalise the chord to a reserved key only after validation.
/// `,` is reserved because Ctrl+, is the shipped OpenSettings shortcut (K01):
/// a rebind must not evict it and make the
/// "Ctrl+, で設定を開き直せます" recovery hint false. This is the single
/// definition shared by settings loading and the UI's keymap dialog.
pub fn is_reserved_chord(chord: &str) -> bool {
    let lowered = chord.to_ascii_lowercase();
    let key = lowered
        .rsplit('+')
        .next()
        .unwrap_or(lowered.as_str())
        .trim();
    key == "f1" || key == "escape" || key == ","
}

/// Cheap syntax gate for a persisted chord: split on `+`, reject empty tokens
/// and any repeated token (e.g. `ctrl+ctrl+p`, `ctrl++p`, `ctrl+p+p`). Full key
/// names stay the runtime parser's job; this only catches typos that would
/// otherwise be persisted even though the keymap dialog rejects them (M03).
fn chord_tokens_sane(chord: &str) -> bool {
    let mut seen = HashSet::new();
    for token in chord.split('+') {
        let token = token.trim().to_ascii_lowercase();
        if token.is_empty() || !seen.insert(token) {
            return false;
        }
    }
    true
}

/// Canonicalize a persisted chord only for duplicate detection in [`Settings::validate`].
/// Modifiers are emitted in the same order as `main.rs::format_chord`
/// (`ctrl`, `alt`, `shift`) and the key is lowercased, so `ctrl+shift+p` and
/// `shift+ctrl+p` share one dedupe key. Unparseable chords fall back to the
/// trimmed lowercase string. Kept local because `main.rs` depends on this
/// module, not the other way around (M02).
///
/// T01: `KeyMap::binding_matches` treats `alt` as a don't-care for Ctrl
/// bindings, so `ctrl+p` and `ctrl+alt+p` are the same keystroke at dispatch
/// time. Drop `alt` whenever `ctrl` is set to mirror that semantics: otherwise
/// `validate()` keeps both spellings while `KeyMap::from_settings` silently
/// evicts the earlier one, leaving the file and the dispatcher in disagreement
/// (S06 load-time path). An omitted `shift` already resolves to `false` here,
/// matching `from_settings`, so `ctrl+shift+p` stays a distinct chord.
fn canonical_chord_key(chord: &str) -> String {
    let lowered = chord.trim().to_ascii_lowercase();
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    let mut key = None;
    for token in lowered.split('+') {
        let token = token.trim();
        if token.is_empty() {
            return lowered;
        }
        match token {
            "ctrl" if key.is_none() => ctrl = true,
            "alt" if key.is_none() => alt = true,
            "shift" if key.is_none() => shift = true,
            _ if key.is_none() => key = Some(token),
            _ => return lowered,
        }
    }
    let Some(key) = key else {
        return lowered;
    };
    // T01: Ctrl bindings ignore Alt at dispatch (`binding_matches`), so the
    // Alt variant is not a distinct chord. Fold it into the Ctrl key here to
    // keep persisted dedupe identical to runtime eviction.
    if ctrl {
        alt = false;
    }
    let mut canonical = String::new();
    if ctrl {
        canonical.push_str("ctrl+");
    }
    if alt {
        canonical.push_str("alt+");
    }
    if shift {
        canonical.push_str("shift+");
    }
    canonical.push_str(key);
    canonical
}

/// Normalize one persisted `(action_name, chord)` pair. Both sides are trimmed
/// and bounded, and entries that would take away a way out of a dialog or the
/// Ctrl+, settings shortcut are rejected: a chord mentioning a reserved key
/// (`escape`, `f1` or `,`, see [`is_reserved_chord`]) or a reserved action
/// (`open_settings`, see [`is_reserved_action`]). Unknown action names are
/// deliberately kept: `KeyMap::from_settings` ignores names that are not in
/// the shipped table.
fn sane_keymap_entry(action: &str, chord: &str) -> Option<(String, String)> {
    let action = action.trim();
    let chord = chord.trim();
    let sane = |value: &str| {
        !value.is_empty() && value.len() <= MAX_CHORD_BYTES && !value.chars().any(char::is_control)
    };
    if !sane(action)
        || !sane(chord)
        || !chord_tokens_sane(chord)
        || is_reserved_action(action)
        || is_reserved_chord(chord)
    {
        return None;
    }
    Some((action.to_string(), chord.to_string()))
}

fn dedupe_paths(paths: &mut Vec<PathBuf>) {
    let mut seen = HashSet::with_capacity(paths.len());
    paths.retain(|path| seen.insert(path.clone()));
}

fn dedupe_strings(values: &mut Vec<String>) {
    let mut seen = HashSet::with_capacity(values.len());
    values.retain(|value| seen.insert(value.clone()));
}

/// Loading never truncates a persisted list to its runtime cap: startup saves
/// the loaded settings, so a shortened list would silently destroy the tail
/// (AV02). Mirror the `tabs` rule instead — log the excess and keep every
/// usable entry; the runtime cap is enforced when new entries are added.
fn warn_over_cap(field: &str, count: usize, limit: usize) {
    if count > limit {
        warn!(
            field,
            count, limit, "settings exceed the runtime cap; keeping all entries on load"
        );
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Persisted schema version. A missing key means a legacy pre-versioning
    /// file and deserializes to [`LEGACY_SCHEMA_VERSION`] (0), so `migrate()`
    /// can still apply older migrations once `SCHEMA_VERSION` is bumped.
    #[serde(default = "legacy_schema_version")]
    pub version: u32,
    /// Last successfully listed directory. Ignored if it no longer exists.
    pub last_dir: Option<PathBuf>,
    pub sort: SortSpec,
    pub show_hidden: bool,
    /// NW09: render image files as real thumbnails in the list/grid instead of
    /// a generic icon. Added after v1: older files get `true` through the
    /// field-level serde default. Serde rejects non-boolean values, so there is
    /// nothing further for [`Settings::validate`] to clamp (asserted by tests).
    #[serde(default = "default_show_thumbnails")]
    pub show_thumbnails: bool,
    /// Resolve regular-file icons from the configured XDG default opening
    /// application (`mimeapps.list` -> `.desktop` `Icon=`) before falling back
    /// to MIME-type icons.
    #[serde(default = "default_use_default_app_icons")]
    pub use_default_app_icons: bool,
    /// NW07: visibility, order and widths of the details-view header columns.
    /// Added after v1: older files get the historical four-column layout via
    /// the field-level serde default.
    #[serde(default)]
    pub column_prefs: ColumnPrefs,
    /// Unknown values deserialize to [`ViewLayout::default`] so a single bad
    /// string cannot cost the whole settings file. The load is then read-only
    /// (see the module docs), so saving cannot replace the original string.
    #[serde(deserialize_with = "deserialize_view_layout")]
    pub view: ViewLayout,
    /// Legacy resolved component theme, kept for backward compatibility and
    /// as the value handed to `Theme::change` by older callers. Added after
    /// v1: older files get `Dark` through the field-level serde default above.
    /// `light` / `dark` are represented directly; `"system"` is accepted as a
    /// valid legacy spelling and maps to the dark placeholder because
    /// `ThemeMode` has no system variant (the preference lives in
    /// `theme_choice`). Only a genuinely unknown name falls back to `Dark` and
    /// keeps the load read-only so the original name is not rewritten on save.
    #[serde(default = "default_theme", deserialize_with = "deserialize_theme")]
    pub theme: ThemeMode,
    /// Persisted theme preference. Added after the `theme` field: older files
    /// have no `theme_choice` key, so they get `Dark` here and the loader
    /// reconciles this value from the legacy `theme` key (including `system`).
    /// An explicit `theme_choice` key always wins over the legacy one.
    #[serde(
        default = "default_theme_choice",
        deserialize_with = "deserialize_theme_choice"
    )]
    pub theme_choice: ThemeChoice,
    /// Terminal emulator command launched with the selected directory as its
    /// working directory. Empty (or whitespace-only after validation) disables
    /// the action. Added after v1: a missing key loads as the portable empty
    /// "unset" value, while an explicit value is preserved exactly as written
    /// — including when it equals the current platform default.
    #[serde(default)]
    pub terminal_command: String,
    /// User keymap overrides as `(action_name, chord)` pairs, e.g.
    /// `("open_preview", "ctrl+shift+p")`. A chord is a `+`-joined list of
    /// `ctrl` / `shift` / `alt` modifiers (any order) with the key last.
    /// Added after v1: older files get an empty list via the serde default.
    #[serde(default)]
    pub keymap: Vec<(String, String)>,
    /// Recently visited directories, most recent first (bounded).
    pub recent_dirs: Vec<PathBuf>,
    /// Bookmarked directories, in insertion order (bounded).
    pub bookmarks: Vec<PathBuf>,
    /// Labels attached to bookmarked paths, in insertion order (bounded,
    /// unique by path; added in F6-38, optional in older schema files).
    #[serde(default)]
    pub bookmark_labels: Vec<BookmarkLabel>,
    /// Directories of the tabs that were open at exit.
    pub tabs: Vec<PathBuf>,
    /// Index of the active tab in `tabs` (clamped when restoring).
    pub active_tab: usize,
    /// Window-scoped sessions. Index 0 is the primary window; each additional
    /// window owns its own entry (never shared). See the module docs.
    #[serde(default)]
    pub windows: Vec<WindowSession>,
    /// Recently used search queries, most recent first (bounded).
    pub recent_searches: Vec<String>,
    /// Named reusable searches, in insertion order (bounded, unique by name;
    /// added in F6-38, optional in older schema files).
    #[serde(default)]
    pub saved_searches: Vec<SavedSearch>,
    /// Keys written by a newer build that this build does not understand.
    /// Serde would otherwise drop them on the next save; flattening keeps the
    /// raw JSON so an older build never destroys a newer build's settings
    /// (AV21/AV25). Not surfaced in the UI.
    #[serde(flatten)]
    pub extra_fields: HashMap<String, serde_json::Value>,
    /// Set when a corrupt settings file could not be backed up, the schema is
    /// newer than this build, or an enum value is unrecognized. Prevents a
    /// subsequent `save()` from overwriting the retained original (with
    /// defaults, a downgraded schema, or a substituted enum fallback).
    /// Not persisted.
    #[serde(skip)]
    pub read_only: bool,
    /// Human-readable reason for `read_only` or an unavailable config location,
    /// shown in the status bar.
    #[serde(skip)]
    pub load_error: Option<String>,
    /// Non-fatal load notice shown once at startup (e.g. a corrupt file was
    /// moved aside and defaults were loaded, or one mistyped field was
    /// discarded while the rest was salvaged). Deliberately separate from
    /// `load_error`: writing must stay enabled after a successful backup.
    #[serde(skip)]
    pub settings_reset_notice: Option<String>,
    /// When set (debug hooks active), never write to disk. Not persisted.
    #[serde(skip)]
    pub ephemeral: bool,
    /// Reason for the most recent failed `save_with_reason()` call, kept in a
    /// `Cell` so `save(&self)` can record it without a mutable borrow. Used by
    /// the UI to show an accurate recovery hint (U03). Not persisted.
    #[serde(skip)]
    pub last_save_error: std::cell::Cell<Option<SettingsSaveError>>,
    /// On-disk state this snapshot was loaded from (or last wrote). Guards
    /// against a stale snapshot overwriting another instance's changes (BF04).
    /// Not persisted and excluded from `PartialEq`.
    #[serde(skip)]
    pub load_fingerprint: LoadFingerprint,
    /// Set for the duration of a save attempt that was refused because the
    /// file changed on disk; `save_with_reason` clears it on each attempt.
    #[serde(skip)]
    pub changed_on_disk: std::cell::Cell<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            last_save_error: std::cell::Cell::new(None),
            load_fingerprint: LoadFingerprint::default(),
            changed_on_disk: std::cell::Cell::new(false),
            last_dir: None,
            sort: SortSpec::default(),
            show_hidden: false,
            show_thumbnails: default_show_thumbnails(),
            use_default_app_icons: default_use_default_app_icons(),
            column_prefs: ColumnPrefs::default(),
            view: ViewLayout::Details,
            theme: default_theme(),
            theme_choice: default_theme_choice(),
            terminal_command: default_terminal_command(),
            keymap: Vec::new(),
            recent_dirs: Vec::new(),
            bookmarks: Vec::new(),
            bookmark_labels: Vec::new(),
            tabs: Vec::new(),
            active_tab: 0,
            windows: Vec::new(),
            recent_searches: Vec::new(),
            saved_searches: Vec::new(),
            extra_fields: HashMap::new(),
            read_only: false,
            load_error: None,
            settings_reset_notice: None,
            ephemeral: false,
        }
    }
}

impl Settings {
    /// Platform config path, e.g. `~/.config/gpui-file-explorer/settings.json`
    /// on Linux.
    pub fn config_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join(APP_DIR).join("settings.json"))
    }

    /// Session of the primary window (index 0), if any window has been saved.
    pub fn primary_window(&self) -> Option<&WindowSession> {
        self.windows.first()
    }

    /// Mutable session of the primary window; creates the entry on first use.
    /// Other windows must append their own entry instead of using this method.
    pub fn primary_window_mut(&mut self) -> &mut WindowSession {
        if self.windows.is_empty() {
            self.windows.push(WindowSession::default());
        }
        &mut self.windows[0]
    }

    /// Remember `path` as the most recent directory (de-duplicated, bounded).
    pub fn record_recent(&mut self, path: &std::path::Path) {
        // Only persist paths serde can serialize: a non-UTF-8 path would make
        // every later save() fail.
        if !sane_path(path) {
            return;
        }
        self.recent_dirs.retain(|existing| existing != path);
        self.recent_dirs.insert(0, path.to_path_buf());
        self.recent_dirs.truncate(MAX_RECENT_DIRS);
    }

    /// Whether `path` can be written to the settings file at all.
    ///
    /// Public form of [`sane_path`]: callers that mutate bookmark/session state
    /// must consult this *before* changing anything, otherwise a path serde
    /// cannot serialise (e.g. non-UTF-8) would enter memory and break every
    /// later `save_to`.
    pub fn can_persist_path(path: &Path) -> bool {
        sane_path(path)
    }

    /// Whether `path` is bookmarked.
    pub fn is_bookmarked(&self, path: &std::path::Path) -> bool {
        self.bookmarks.iter().any(|bookmark| bookmark == path)
    }

    /// Add or remove `path` from the bookmarks. Returns `true` when it was
    /// added, `false` when it was removed (or the path was empty).
    pub fn toggle_bookmark(&mut self, path: &std::path::Path) -> bool {
        if !sane_path(path) {
            return false;
        }
        if let Some(index) = self.bookmarks.iter().position(|bookmark| bookmark == path) {
            self.bookmarks.remove(index);
            // Drop the label together with its bookmark. Otherwise re-adding
            // the same path would silently revive the stale label.
            self.remove_bookmark_label(path);
            return false;
        }
        self.bookmarks.push(path.to_path_buf());
        if self.bookmarks.len() > MAX_BOOKMARKS {
            // Eviction is a removal just like the explicit branch above: drop
            // the evicted path's label too, otherwise re-adding that path would
            // silently revive the stale label.
            let evicted = self.bookmarks.remove(0);
            self.remove_bookmark_label(&evicted);
        }
        true
    }

    /// Remember a search query (trimmed, de-duplicated, bounded).
    pub fn record_search(&mut self, query: &str) {
        let query = query.trim();
        // Share the load-time rule: a query that `validate()` would drop must
        // never enter the persisted history in the first place. `sane_query`
        // also covers the empty case after trimming.
        if !sane_query(query) {
            return;
        }
        self.recent_searches.retain(|existing| existing != query);
        self.recent_searches.insert(0, query.to_string());
        self.recent_searches.truncate(MAX_RECENT_SEARCHES);
    }
}

/// F6-38 personalization API, wired into the `main.rs` UI: the saved-search bar
/// calls `save_search` / `saved_search` / `remove_search`, and bookmark labels
/// call `set_bookmark_label` / `bookmark_label` / `remove_bookmark_label`.
impl Settings {
    /// Save a named search. A name that already exists (case-insensitively) is
    /// replaced in place; a new name is refused at `MAX_SAVED_SEARCHES`.
    /// Returns `true` when the entry was stored.
    pub fn save_search(&mut self, name: &str, query: &str) -> bool {
        let Some(search) = SavedSearch::new(name, query) else {
            return false;
        };
        if let Some(index) = self
            .saved_searches
            .iter()
            .position(|existing| existing.name_key() == search.name_key())
        {
            self.saved_searches[index] = search;
            return true;
        }
        if self.saved_searches.len() >= MAX_SAVED_SEARCHES {
            return false;
        }
        self.saved_searches.push(search);
        true
    }

    /// Look up a saved search by name (case-insensitive).
    pub fn saved_search(&self, name: &str) -> Option<&SavedSearch> {
        let key = name.trim().to_lowercase();
        self.saved_searches
            .iter()
            .find(|existing| existing.name_key() == key)
    }

    /// Remove a saved search by name (case-insensitive).
    /// Returns `true` when an entry was removed.
    pub fn remove_search(&mut self, name: &str) -> bool {
        let key = name.trim().to_lowercase();
        if key.is_empty() {
            return false;
        }
        if let Some(index) = self
            .saved_searches
            .iter()
            .position(|existing| existing.name_key() == key)
        {
            self.saved_searches.remove(index);
            return true;
        }
        false
    }

    /// Ensure `path` has a bookmark so a label attached to it survives the
    /// `validate()` pass on load (which drops orphan labels). Returns `true`
    /// when a bookmark was added. This is the side-effect-free counterpart to
    /// the low-level `set_bookmark_label`: the UI calls it before assigning a
    /// label to a directory that is not bookmarked yet.
    pub fn ensure_bookmark_for_label(&mut self, path: &Path) -> bool {
        if self.is_bookmarked(path) {
            false
        } else {
            self.toggle_bookmark(path)
        }
    }

    /// Set the label of a path. A blank label clears it; an empty path,
    /// oversized label or a new entry past `MAX_BOOKMARK_LABELS` is refused.
    /// Returns `true` when the list changed.
    ///
    /// This low-level setter deliberately does not require `path` to be
    /// bookmarked (the UI layer owns that invariant). An orphan label works in
    /// memory, but `validate()` — which runs on every load — drops labels whose
    /// path is not bookmarked. Bookmark a path first when its label must
    /// survive a save/reload cycle; [`Self::ensure_bookmark_for_label`] is the
    /// UI-facing helper for that.
    pub fn set_bookmark_label(&mut self, path: &Path, label: &str) -> bool {
        if !sane_path(path) {
            return false;
        }
        if label.trim().is_empty() {
            return self.remove_bookmark_label(path);
        }
        let Some(entry) = BookmarkLabel::new(path, label) else {
            return false;
        };
        if let Some(index) = self
            .bookmark_labels
            .iter()
            .position(|existing| existing.path == entry.path)
        {
            self.bookmark_labels[index] = entry;
            return true;
        }
        if self.bookmark_labels.len() >= MAX_BOOKMARK_LABELS {
            return false;
        }
        self.bookmark_labels.push(entry);
        true
    }

    /// Label attached to `path`, if any.
    pub fn bookmark_label(&self, path: &Path) -> Option<&str> {
        self.bookmark_labels
            .iter()
            .find(|entry| entry.path == path)
            .map(|entry| entry.label.as_str())
    }

    /// Remove the label of `path`. Returns `true` when one was removed.
    pub fn remove_bookmark_label(&mut self, path: &Path) -> bool {
        if let Some(index) = self
            .bookmark_labels
            .iter()
            .position(|entry| entry.path == path)
        {
            self.bookmark_labels.remove(index);
            return true;
        }
        false
    }
}

/// Terminal-command helpers consumed by the launcher UI (F6-50) and the
/// Alt+T settings dialog. They live next to the persistence code so on-disk
/// validation and runtime use share one definition of a "usable command".
impl Settings {
    /// Validate and store a terminal command. Blank input is accepted as
    /// "disabled"; oversized or control-byte-bearing input is refused without
    /// changing the stored value. Returns `true` when the value was stored.
    pub fn set_terminal_command(&mut self, command: &str) -> bool {
        let command = command.trim();
        if !command.is_empty() && !sane_terminal_command(command) {
            return false;
        }
        self.terminal_command = command.to_string();
        true
    }

    /// Split the configured command into argv tokens without invoking a shell.
    /// `None` when the action is disabled or the persisted value is unusable.
    /// The caller passes the target directory via `Command::current_dir`, so a
    /// user-controlled path never becomes part of the command string.
    pub fn terminal_command_argv(&self) -> Option<Vec<String>> {
        if !sane_terminal_command(&self.terminal_command) {
            return None;
        }
        let argv: Vec<String> = self
            .terminal_command
            .split_whitespace()
            .map(str::to_string)
            .collect();
        (!argv.is_empty()).then_some(argv)
    }
}

mod types;
pub use types::{
    default_column_width, is_known_column_key, ChangedOnDisk, ColumnPrefs, LoadFingerprint,
    SettingsSaveError, TabSession, ViewLayout, WindowBoundsState, WindowMode, WindowSession,
    COLUMN_KEYS, COLUMN_MAX_WIDTH, COLUMN_MIN_WIDTH,
};
use types::{deserialize_view_layout, DiskFingerprint};

mod persistence;
mod salvage;

#[cfg(test)]
use persistence::LockHeartbeat;
use salvage::{
    detect_unknown_nested_keys, detect_unknown_persisted_enum, salvage_settings, SalvageResult,
};
#[cfg(test)]
use salvage::{persisted_default_json, ENUM_SITES, NESTED_SITES};

#[cfg(test)]
mod collection_tests;
#[cfg(test)]
mod feature_tests;
#[cfg(test)]
mod schema_validation_tests;
#[cfg(test)]
mod tests;
