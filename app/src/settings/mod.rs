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
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use gpui_kit::component::ThemeMode;
use gpui_kit::{bounds, point, px, size, Window, WindowBounds};

use crate::history::{retain_last_n, History, HistorySnapshot};
use crate::model::{SortDir, SortKey, SortSpec};
use crate::strings::{STATUS_SETTINGS_RESET_PREFIX, STATUS_SETTINGS_SAVE_CHANGED_ON_DISK};
use crate::tabs::Tab;
// Personalization types live in `model` (GPUI-free) but are re-exported here
// so the UI layer has a single import site for persisted settings state. The
// byte-limit constants are part of that UI-facing surface but unused inside
// this binary until the panels land (same pattern as the `model::error` re-export).
#[allow(unused_imports)]
pub use crate::model::{
    BookmarkLabel, SavedSearch, MAX_BOOKMARK_LABELS, MAX_BOOKMARK_LABEL_BYTES, MAX_SAVED_SEARCHES,
    MAX_SAVED_SEARCH_NAME_BYTES, MAX_SAVED_SEARCH_QUERY_BYTES,
};

use tracing::{error, warn};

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

/// Serialize the shipped defaults once. The three registry tests share this
/// structural view of persisted settings, so a field rename cannot leave them
/// quietly probing a stale shape (BC18/BC22).
#[cfg(test)]
fn persisted_default_json() -> serde_json::Value {
    serde_json::to_value(Settings::default()).expect("default settings serialize")
}

/// A present field is known when its string deserializes into `T`; an absent
/// field is fine because serde's field-level default applies. A non-string is
/// *not* an unknown enum name: it is a wrong JSON type that
/// [`salvage_settings`] drops on its own, so treating it as unknown here would
/// make the whole load read-only and permanently disable saving a file the
/// loader can otherwise repair (BB08). The column fields keep their own
/// stricter check, where a non-string key really is an unknown column.
fn is_known_enum<T>(field: Option<&serde_json::Value>) -> bool
where
    T: for<'de> Deserialize<'de>,
{
    field.is_none_or(|value| {
        !value.is_string() || serde_json::from_value::<T>(value.clone()).is_ok()
    })
}

/// A name no current enum recognizes. Registry tests plant this at every
/// [`ENUM_SITES`] entry instead of guessing which default strings are enums
/// (BC05).
const FUTURE_ENUM_NAME: &str = "__future_enum_value__";

fn plant_simple_enum(raw: &mut serde_json::Value, field: &str) {
    raw[field] = serde_json::json!(FUTURE_ENUM_NAME);
}

fn ensure_object_field<'a>(
    raw: &'a mut serde_json::Value,
    field: &str,
) -> &'a mut serde_json::Map<String, serde_json::Value> {
    if !raw.get(field).is_some_and(serde_json::Value::is_object) {
        raw[field] = serde_json::json!({});
    }
    raw[field].as_object_mut().expect("JSON object")
}

fn ensure_array_field(raw: &mut serde_json::Value, field: &str) {
    if !raw.get(field).is_some_and(serde_json::Value::is_array) {
        raw[field] = serde_json::json!([]);
    }
}

fn ensure_windows(raw: &mut serde_json::Value) -> &mut Vec<serde_json::Value> {
    ensure_array_field(raw, "windows");
    let windows = raw["windows"].as_array_mut().expect("windows array");
    if windows.is_empty() {
        windows.push(serde_json::json!({}));
    }
    windows
}

fn plant_window_mode(raw: &mut serde_json::Value) {
    ensure_windows(raw)[0]["bounds"]["mode"] = serde_json::json!(FUTURE_ENUM_NAME);
}

fn plant_column_visible(raw: &mut serde_json::Value) {
    let prefs = ensure_object_field(raw, "column_prefs");
    let visible = prefs
        .entry("visible".to_string())
        .or_insert_with(|| serde_json::json!([]));
    if !visible.is_array() {
        *visible = serde_json::json!([]);
    }
    visible
        .as_array_mut()
        .expect("visible array")
        .push(serde_json::json!(FUTURE_ENUM_NAME));
}

fn plant_column_widths(raw: &mut serde_json::Value) {
    let prefs = ensure_object_field(raw, "column_prefs");
    let widths = prefs
        .entry("widths".to_string())
        .or_insert_with(|| serde_json::json!({}));
    if !widths.is_object() {
        *widths = serde_json::json!({});
    }
    widths
        .as_object_mut()
        .expect("widths object")
        .insert(FUTURE_ENUM_NAME.to_string(), serde_json::json!(80));
}

/// One persisted enum site. `detect` uses the enum's own serde impl as the
/// source of truth for known names; `plant` writes the probe at the same path.
/// Detector and tests therefore scan one list, and `terminal_command` — the
/// one free-form string in the schema — is deliberately not a site (BC05).
struct EnumSite {
    #[cfg_attr(not(test), allow(dead_code))]
    path: &'static str,
    detect: fn(&serde_json::Value) -> bool,
    #[cfg_attr(not(test), allow(dead_code))]
    plant: fn(&mut serde_json::Value),
}

/// All persisted enum sites, including each element of `windows[].bounds`.
/// The column list and width map keep their stricter key check, so a
/// non-string column key really is reported as unknown here.
const ENUM_SITES: &[EnumSite] = &[
    EnumSite {
        path: "sort.key",
        detect: |raw| !is_known_enum::<SortKey>(raw.get("sort").and_then(|value| value.get("key"))),
        plant: |raw| raw["sort"]["key"] = serde_json::json!(FUTURE_ENUM_NAME),
    },
    EnumSite {
        path: "sort.dir",
        detect: |raw| !is_known_enum::<SortDir>(raw.get("sort").and_then(|value| value.get("dir"))),
        plant: |raw| raw["sort"]["dir"] = serde_json::json!(FUTURE_ENUM_NAME),
    },
    EnumSite {
        path: "view",
        detect: |raw| !is_known_enum::<ViewLayout>(raw.get("view")),
        plant: |raw| plant_simple_enum(raw, "view"),
    },
    EnumSite {
        path: "theme",
        // `theme` accepts "system" as well: `ThemeChoice` models that legacy
        // preference even though `ThemeMode` cannot.
        detect: |raw| !is_known_enum::<ThemeChoice>(raw.get("theme")),
        plant: |raw| plant_simple_enum(raw, "theme"),
    },
    EnumSite {
        path: "theme_choice",
        detect: |raw| !is_known_enum::<ThemeChoice>(raw.get("theme_choice")),
        plant: |raw| plant_simple_enum(raw, "theme_choice"),
    },
    EnumSite {
        path: "windows[].bounds.mode",
        detect: |raw| {
            raw.get("windows")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|windows| {
                    windows.iter().any(|window| {
                        window
                            .get("bounds")
                            .is_some_and(|bounds| !is_known_enum::<WindowMode>(bounds.get("mode")))
                    })
                })
        },
        plant: plant_window_mode,
    },
    EnumSite {
        path: "column_prefs.visible[]",
        detect: |raw| {
            raw.get("column_prefs")
                .and_then(|value| value.get("visible"))
                .and_then(serde_json::Value::as_array)
                .is_some_and(|visible| {
                    visible
                        .iter()
                        .any(|key| key.as_str().is_none_or(|key| !is_known_column_key(key)))
                })
        },
        plant: plant_column_visible,
    },
    EnumSite {
        path: "column_prefs.widths.<key>",
        detect: |raw| {
            raw.get("column_prefs")
                .and_then(|value| value.get("widths"))
                .and_then(serde_json::Value::as_object)
                .is_some_and(|widths| widths.keys().any(|key| !is_known_column_key(key)))
        },
        plant: plant_column_widths,
    },
];

/// Return `true` when any persisted enum field in `raw` holds a name this
/// build does not recognize.
///
/// This is a pure cross-check of the already-parsed JSON: the field
/// deserializers only substitute safe fallbacks, so they cannot say *which*
/// load they belonged to. A process-global signal would leak between
/// concurrent loads (one load's note could be consumed by another load's
/// take), so the decision is derived from each file's own bytes instead.
/// [`ENUM_SITES`] is the single list the loader and its registry tests scan.
fn detect_unknown_persisted_enum(raw: &serde_json::Value) -> bool {
    ENUM_SITES.iter().any(|site| (site.detect)(raw))
}

/// One nested persisted object family. `objects` extracts every instance —
/// including array elements — from a raw file, `known` is the key whitelist,
/// and the test hooks seed/plant at the same locations. Keeping all three in
/// one table means the detector and its registry test cover the same paths:
/// the old test only probed the two objects present in `Settings::default()`,
/// leaving windows, bounds, tabs, bookmark labels and saved searches
/// unverified (BC06).
/// A nested object paired with its concrete path prefix (array indices
/// resolved), so the read-only diagnostic still names the exact offender.
type NestedObjects<'a> = Vec<(&'a serde_json::Map<String, serde_json::Value>, String)>;

struct NestedSite {
    #[cfg_attr(not(test), allow(dead_code))]
    path: &'static str,
    known: &'static [&'static str],
    objects: for<'a> fn(&'a serde_json::Value) -> NestedObjects<'a>,
    #[cfg_attr(not(test), allow(dead_code))]
    seed: fn(&mut serde_json::Value),
    #[cfg_attr(not(test), allow(dead_code))]
    plant: fn(&mut serde_json::Value, &str),
}

fn seed_bounds(raw: &mut serde_json::Value) {
    let windows = ensure_windows(raw);
    if !windows[0]
        .get("bounds")
        .is_some_and(serde_json::Value::is_object)
    {
        windows[0]["bounds"] = serde_json::json!({});
    }
}

fn seed_tabs(raw: &mut serde_json::Value) {
    let windows = ensure_windows(raw);
    if !windows[0]
        .get("tabs")
        .is_some_and(serde_json::Value::is_array)
    {
        windows[0]["tabs"] = serde_json::json!([]);
    }
    let tabs = windows[0]["tabs"].as_array_mut().expect("tabs array");
    if tabs.is_empty() {
        tabs.push(serde_json::json!({}));
    }
}

fn seed_object_array(raw: &mut serde_json::Value, field: &str) {
    ensure_array_field(raw, field);
    let values = raw[field].as_array_mut().expect("array");
    if values.is_empty() {
        values.push(serde_json::json!({}));
    } else if !values[0].is_object() {
        values[0] = serde_json::json!({});
    }
}

fn plant_object(raw: &mut serde_json::Value, field: &str, key: &str) {
    raw[field][key] = serde_json::json!(1);
}

fn plant_array_object(raw: &mut serde_json::Value, field: &str, key: &str) {
    seed_object_array(raw, field);
    raw[field][0][key] = serde_json::json!(1);
}

const NESTED_SITES: &[NestedSite] = &[
    NestedSite {
        path: "sort.",
        known: &["key", "dir", "dirs_first"],
        objects: |raw| {
            raw.get("sort")
                .and_then(serde_json::Value::as_object)
                .into_iter()
                .map(|object| (object, "sort.".to_string()))
                .collect()
        },
        seed: |_| {},
        plant: |raw, key| plant_object(raw, "sort", key),
    },
    NestedSite {
        path: "column_prefs.",
        known: &["visible", "widths"],
        objects: |raw| {
            raw.get("column_prefs")
                .and_then(serde_json::Value::as_object)
                .into_iter()
                .map(|object| (object, "column_prefs.".to_string()))
                .collect()
        },
        seed: |_| {},
        plant: |raw, key| plant_object(raw, "column_prefs", key),
    },
    NestedSite {
        path: "windows[].",
        known: &["bounds", "tabs", "active_tab"],
        objects: |raw| {
            raw.get("windows")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flat_map(|windows| windows.iter().enumerate())
                .filter_map(|(index, window)| {
                    window
                        .as_object()
                        .map(|object| (object, format!("windows[{index}].")))
                })
                .collect()
        },
        seed: |raw| {
            ensure_windows(raw);
        },
        plant: |raw, key| ensure_windows(raw)[0][key] = serde_json::json!(1),
    },
    NestedSite {
        path: "windows[].bounds.",
        known: &["x", "y", "width", "height", "mode"],
        objects: |raw| {
            raw.get("windows")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flat_map(|windows| windows.iter().enumerate())
                .filter_map(|(index, window)| {
                    window
                        .get("bounds")
                        .and_then(serde_json::Value::as_object)
                        .map(|object| (object, format!("windows[{index}].bounds.")))
                })
                .collect()
        },
        seed: seed_bounds,
        plant: |raw, key| {
            seed_bounds(raw);
            raw["windows"][0]["bounds"][key] = serde_json::json!(1);
        },
    },
    NestedSite {
        path: "windows[].tabs[].",
        known: &["cwd", "back", "forward"],
        objects: |raw| {
            raw.get("windows")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flat_map(|windows| windows.iter().enumerate())
                .flat_map(|(window_index, window)| {
                    window
                        .get("tabs")
                        .and_then(serde_json::Value::as_array)
                        .into_iter()
                        .flat_map(|tabs| tabs.iter().enumerate())
                        .map(move |(tab_index, tab)| (window_index, tab_index, tab))
                })
                .filter_map(|(window_index, tab_index, tab)| {
                    tab.as_object().map(|object| {
                        (
                            object,
                            format!("windows[{window_index}].tabs[{tab_index}]."),
                        )
                    })
                })
                .collect()
        },
        seed: seed_tabs,
        plant: |raw, key| {
            seed_tabs(raw);
            raw["windows"][0]["tabs"][0][key] = serde_json::json!(1);
        },
    },
    NestedSite {
        path: "bookmark_labels[].",
        known: &["path", "label"],
        objects: |raw| {
            raw.get("bookmark_labels")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flat_map(|values| values.iter().enumerate())
                .filter_map(|(index, value)| {
                    value
                        .as_object()
                        .map(|object| (object, format!("bookmark_labels[{index}].")))
                })
                .collect()
        },
        seed: |raw| seed_object_array(raw, "bookmark_labels"),
        plant: |raw, key| plant_array_object(raw, "bookmark_labels", key),
    },
    NestedSite {
        path: "saved_searches[].",
        known: &["name", "query"],
        objects: |raw| {
            raw.get("saved_searches")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flat_map(|values| values.iter().enumerate())
                .filter_map(|(index, value)| {
                    value
                        .as_object()
                        .map(|object| (object, format!("saved_searches[{index}].")))
                })
                .collect()
        },
        seed: |raw| seed_object_array(raw, "saved_searches"),
        plant: |raw, key| plant_array_object(raw, "saved_searches", key),
    },
];

/// Find an unknown key *inside* a nested object. Top-level unknown keys are
/// preserved verbatim by [`Settings::extra_fields`], so they are deliberately
/// not treated as read-only here. Nested structs cannot carry a flattened
/// catch-all without widening their public `Copy` contracts, so a nested key
/// written by a newer build must make the load read-only to keep the original
/// file intact (AV21). [`NESTED_SITES`] is the single list of nested objects,
/// including every array-backed family.
fn detect_unknown_nested_keys(raw: &serde_json::Value) -> Option<String> {
    NESTED_SITES.iter().find_map(|site| {
        (site.objects)(raw)
            .into_iter()
            .find_map(|(object, prefix)| {
                object
                    .keys()
                    .find(|key| !site.known.contains(&key.as_str()))
                    .map(|key| format!("{prefix}{key}"))
            })
    })
}

/// Outcome of [`salvage_settings`]. `dropped` names whole top-level fields that
/// had to fall back to their serde default. `nested_dropped` names concrete
/// user-data *elements* (a window, a tab, a history path, a bookmark label, a
/// saved search, ...) that were unusable and therefore removed.
///
/// The distinction matters for durability: a mistyped scalar preference can be
/// repaired in place, but silently losing a session element must leave the
/// untouched original available under a `.broken-*` name (BF03).
struct SalvageResult {
    kept: serde_json::Map<String, serde_json::Value>,
    dropped: Vec<String>,
    nested_dropped: Vec<String>,
}

/// Keep `value` when it deserializes into `T`; otherwise the field falls back.
fn salvage_scalar<T>(value: &serde_json::Value) -> Option<serde_json::Value>
where
    T: serde::de::DeserializeOwned,
{
    serde_json::from_value::<T>(value.clone())
        .ok()
        .map(|_| value.clone())
}

/// Salvage an array field **element by element** instead of dropping the whole
/// field when a single entry has the wrong type (BF03). Valid siblings stay;
/// the concrete paths of removed entries are reported for the backup notice.
fn salvage_element_array<T>(
    value: &serde_json::Value,
    field: &str,
    nested_dropped: &mut Vec<String>,
) -> Option<serde_json::Value>
where
    T: serde::de::DeserializeOwned,
{
    let elements = value.as_array()?;
    let mut kept = Vec::with_capacity(elements.len());
    for (index, element) in elements.iter().enumerate() {
        if serde_json::from_value::<T>(element.clone()).is_ok() {
            kept.push(element.clone());
        } else {
            nested_dropped.push(format!("{field}[{index}]"));
        }
    }
    Some(serde_json::Value::Array(kept))
}

/// Repair one tab. `cwd` is required by [`TabSession`], so a broken one makes
/// the tab unsalvageable; the optional history stacks can be filtered per path
/// while the tab (and its other stack) survives.
fn salvage_tab(
    value: &serde_json::Value,
    path: &str,
    nested_dropped: &mut Vec<String>,
) -> Option<serde_json::Value> {
    let object = value.as_object()?;
    if !object
        .get("cwd")
        .is_some_and(|cwd| serde_json::from_value::<PathBuf>(cwd.clone()).is_ok())
    {
        return None;
    }
    let mut repaired = object.clone();
    for key in ["back", "forward"] {
        let Some(history) = repaired.get(key) else {
            continue;
        };
        match history.as_array() {
            Some(entries) => {
                let mut kept = Vec::with_capacity(entries.len());
                for (index, entry) in entries.iter().enumerate() {
                    if serde_json::from_value::<PathBuf>(entry.clone()).is_ok() {
                        kept.push(entry.clone());
                    } else {
                        nested_dropped.push(format!("{path}.{key}[{index}]"));
                    }
                }
                repaired.insert(key.to_string(), serde_json::Value::Array(kept));
            }
            None => {
                repaired.remove(key);
                nested_dropped.push(format!("{path}.{key}"));
            }
        }
    }
    serde_json::from_value::<TabSession>(serde_json::Value::Object(repaired.clone())).ok()?;
    Some(serde_json::Value::Object(repaired))
}

/// Repair one window. `bounds` is optional and all-or-nothing (every field in
/// [`WindowBoundsState`] is required), `tabs` and `active_tab` have serde
/// defaults, so a single bad child never costs the whole window session.
fn salvage_window(
    value: &serde_json::Value,
    index: usize,
    nested_dropped: &mut Vec<String>,
) -> Option<serde_json::Value> {
    let object = value.as_object()?;
    let path = format!("windows[{index}]");
    let mut repaired = object.clone();
    if let Some(bounds) = repaired.get("bounds") {
        // `bounds` is optional: a literal `null` is a legitimate "no saved
        // geometry" value, not a damaged field. Only reject a non-null value
        // that cannot deserialize into `WindowBoundsState` (R2/BG07).
        if !bounds.is_null() && serde_json::from_value::<WindowBoundsState>(bounds.clone()).is_err()
        {
            repaired.remove("bounds");
            nested_dropped.push(format!("{path}.bounds"));
        }
    }
    if let Some(tabs) = repaired.get("tabs").cloned() {
        match salvage_tabs(&tabs, &path, nested_dropped) {
            Some(clean) => {
                repaired.insert("tabs".to_string(), clean);
            }
            None => {
                repaired.remove("tabs");
                nested_dropped.push(format!("{path}.tabs"));
            }
        }
    }
    if let Some(active) = repaired.get("active_tab") {
        if serde_json::from_value::<usize>(active.clone()).is_err() {
            repaired.remove("active_tab");
            nested_dropped.push(format!("{path}.active_tab"));
        }
    }
    serde_json::from_value::<WindowSession>(serde_json::Value::Object(repaired.clone())).ok()?;
    Some(serde_json::Value::Object(repaired))
}

fn salvage_tabs(
    value: &serde_json::Value,
    window_path: &str,
    nested_dropped: &mut Vec<String>,
) -> Option<serde_json::Value> {
    let tabs = value.as_array()?;
    let mut kept = Vec::with_capacity(tabs.len());
    for (index, tab) in tabs.iter().enumerate() {
        let path = format!("{window_path}.tabs[{index}]");
        match salvage_tab(tab, &path, nested_dropped) {
            Some(clean) => kept.push(clean),
            None => nested_dropped.push(path),
        }
    }
    Some(serde_json::Value::Array(kept))
}

fn salvage_windows(
    value: &serde_json::Value,
    nested_dropped: &mut Vec<String>,
) -> Option<serde_json::Value> {
    let windows = value.as_array()?;
    let mut kept = Vec::with_capacity(windows.len());
    for (index, window) in windows.iter().enumerate() {
        match salvage_window(window, index, nested_dropped) {
            Some(clean) => kept.push(clean),
            None => nested_dropped.push(format!("windows[{index}]")),
        }
    }
    Some(serde_json::Value::Array(kept))
}

/// Rebuild a settings object from a file where one field has the wrong JSON
/// type. Serde rejects the whole struct on a single mismatch (e.g. a string
/// `version`) and the old loader backed the file up, losing every unrelated
/// bookmark and preference (AV03). Each known field is type-checked on its own
/// and array-backed session data is checked per element; only the unusable
/// parts fall back to their serde default. Unknown keys are kept so
/// [`Settings::extra_fields`] can carry them to the next save.
fn salvage_settings(raw: &serde_json::Value) -> SalvageResult {
    let mut kept = serde_json::Map::new();
    let mut dropped = Vec::new();
    let mut nested_dropped = Vec::new();
    let Some(object) = raw.as_object() else {
        return SalvageResult {
            kept,
            dropped,
            nested_dropped,
        };
    };
    for (key, value) in object {
        let salvaged = match key.as_str() {
            "version" => salvage_scalar::<u32>(value),
            "last_dir" => salvage_scalar::<Option<PathBuf>>(value),
            "sort" => salvage_scalar::<SortSpec>(value),
            "show_hidden" | "show_thumbnails" => salvage_scalar::<bool>(value),
            "column_prefs" => salvage_scalar::<ColumnPrefs>(value),
            // Enum deserializers always accept a string and substitute a
            // fallback; the raw cross-check makes that load read-only.
            "view" | "theme" | "theme_choice" => value.is_string().then(|| value.clone()),
            "terminal_command" => salvage_scalar::<String>(value),
            "keymap" => salvage_element_array::<(String, String)>(value, key, &mut nested_dropped),
            "recent_dirs" | "bookmarks" | "tabs" => {
                salvage_element_array::<PathBuf>(value, key, &mut nested_dropped)
            }
            "bookmark_labels" => {
                salvage_element_array::<BookmarkLabel>(value, key, &mut nested_dropped)
            }
            "recent_searches" => salvage_element_array::<String>(value, key, &mut nested_dropped),
            "saved_searches" => {
                salvage_element_array::<SavedSearch>(value, key, &mut nested_dropped)
            }
            "active_tab" => salvage_scalar::<usize>(value),
            "windows" => salvage_windows(value, &mut nested_dropped),
            // A key this build does not know is not a type error: keep it so
            // a later save does not erase it.
            _ => Some(value.clone()),
        };
        match salvaged {
            Some(clean) => {
                kept.insert(key.clone(), clean);
            }
            None => dropped.push(key.clone()),
        }
    }
    SalvageResult {
        kept,
        dropped,
        nested_dropped,
    }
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
    System,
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
    Ok(match value.as_str() {
        "light" => ThemeChoice::Light,
        "dark" => ThemeChoice::Dark,
        "system" => ThemeChoice::System,
        _ => default_theme_choice(),
    })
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
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark => ThemeMode::Dark,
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
        ThemeChoice::Light => ThemeChoice::System,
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
fn deserialize_view_layout<'de, D>(deserializer: D) -> Result<ViewLayout, D::Error>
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
struct DiskFingerprint {
    len: u64,
    modified_ns: Option<u128>,
    hash: u64,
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
    fn capture(&self, path: &Path, fingerprint: Option<DiskFingerprint>) {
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
    fn capture_after_save(&self, path: &Path, fingerprint: Option<DiskFingerprint>) {
        if let Some(fingerprint) = fingerprint {
            self.capture(path, Some(fingerprint));
        }
    }

    /// Whether writing `path` would overwrite a file that changed since this
    /// snapshot was loaded. No baseline (fresh install, backup already taken,
    /// or a different injectable path) means no conflict to report.
    fn conflicts_with(&self, path: &Path, current: Option<DiskFingerprint>) -> bool {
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

/// Refreshes a save lock's mtime for as long as the critical section runs.
///
/// A save can take longer than the 60 s stale threshold (large sessions, slow
/// disks). Without a heartbeat another instance would see an old mtime and
/// reclaim a lock that is still in use. The channel makes shutdown immediate:
/// a fixed-interval sleep would otherwise delay every save by up to one tick.
struct LockHeartbeat {
    stop: std::sync::mpsc::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Set when the lock no longer carries our token, so the save can abandon
    /// its critical section before committing (BF07).
    token_lost: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl LockHeartbeat {
    fn start(lock: PathBuf, token: String) -> Self {
        Self::with_interval(lock, token, std::time::Duration::from_secs(5))
    }

    /// `interval` is injectable so tests can observe a refresh without waiting
    /// for the production tick.
    fn with_interval(lock: PathBuf, token: String, interval: std::time::Duration) -> Self {
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let token_lost = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lost = std::sync::Arc::clone(&token_lost);
        let thread = std::thread::spawn(move || {
            while stopped.recv_timeout(interval).is_err() {
                // Only touch a lock that still carries our unique token; after
                // a crash-reclaim and re-acquire the path belongs to someone
                // else and must be left untouched. Report the loss to the
                // saving thread so it can fence itself before the rename.
                if std::fs::read_to_string(&lock).ok().as_deref() != Some(token.as_str()) {
                    lost.store(true, std::sync::atomic::Ordering::SeqCst);
                    continue;
                }
                if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&lock) {
                    let _ = file.set_modified(std::time::SystemTime::now());
                }
            }
        });
        Self {
            stop,
            thread: Some(thread),
            token_lost,
        }
    }

    fn token_lost(&self) -> bool {
        self.token_lost.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn stop(mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Settings {
    /// Unique backup path for a corrupt settings file (nanoseconds + PID).
    fn backup_path_for(path: &Path) -> PathBuf {
        path.with_extension(format!(
            "json.broken-{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0),
            std::process::id()
        ))
    }

    /// Move an unusable settings file aside and return defaults. If the rename
    /// fails, stay read-only so a later `save()` cannot overwrite the original
    /// that had to be retained.
    ///
    /// A *successful* backup must stay writable (there is no original left at
    /// `path` to protect), but the user has to be told where the old file went:
    /// without a notice the startup `save()` silently replaces it with defaults
    /// and bookmarks/history look lost (AV01). `load_error` cannot carry this
    /// message because `ui_is_read_only()` would then disable every write.
    fn back_up_unusable(path: &Path, backup: &Path) -> Self {
        if let Err(reason) = Self::preserve_original(path, backup) {
            error!(%reason, "corrupt settings backup failed");
            return Self {
                read_only: true,
                load_error: Some(reason),
                ..Self::default()
            };
        }
        let notice = format!("{STATUS_SETTINGS_RESET_PREFIX}: {}", backup.display());
        warn!(%notice, "corrupt settings backed up; starting from defaults");
        Self {
            settings_reset_notice: Some(notice),
            ..Self::default()
        }
    }

    /// Move the original file aside before a repaired copy can be written over
    /// it. Used both for wholly unusable files and for salvage that discarded
    /// concrete session elements (BF03): those entries are gone from memory,
    /// so the untouched bytes must remain recoverable under `.broken-*`.
    /// Returns a user-facing reason when the rename failed.
    fn preserve_original(path: &Path, backup: &Path) -> Result<(), String> {
        std::fs::rename(path, backup).map_err(|error| {
            format!(
                "壊れた設定の退避に失敗しました（{}: {error}）。元ファイルは保持されます",
                backup.display()
            )
        })
    }

    /// Load settings, falling back to defaults for a missing/corrupt file.
    pub fn load() -> Self {
        let path = Self::config_path();
        Self::load_from_optional_path(path.as_deref())
    }

    /// `load()` with an injectable config path so the "no config directory"
    /// branch is testable without unsetting HOME. A missing config dir is not
    /// the same as a fresh install: nothing could be read and nothing can be
    /// written, so report why instead of silently handing out defaults.
    fn load_from_optional_path(path: Option<&Path>) -> Self {
        match path {
            Some(path) => Self::load_from(path),
            None => {
                let reason = "設定ディレクトリを特定できないため、設定を読み込めませんでした。書き込みは行いません";
                error!(%reason, "settings config directory unavailable");
                Self {
                    load_error: Some(reason.to_string()),
                    ..Self::default()
                }
            }
        }
    }

    pub fn load_from(path: &Path) -> Self {
        Self::load_from_with_backup(path, Self::backup_path_for(path))
    }

    /// `load_from` with an injectable backup path so the failure branch can be
    /// tested deterministically.
    fn load_from_with_backup(path: &Path, backup: PathBuf) -> Self {
        // Never size-check via `metadata` here: a file can grow or shrink
        // between that check and the read, so a legal file could be backed up
        // as corrupt (or an oversized one could slip through). `read_to_string`
        // allocates the whole file before a post-hoc check, so read through
        // `take` instead: at most MAX_SETTINGS_BYTES + 1 bytes can be
        // allocated, and the byte count below is authoritative.
        let read_failed = |error: std::io::Error| -> Self {
            let reason = format!(
                "設定ファイルを読み込めませんでした（{}: {error}）。書き込みは行いません",
                path.display()
            );
            error!(%reason, "settings read failed");
            Self {
                read_only: true,
                load_error: Some(reason),
                ..Self::default()
            }
        };
        let mut bytes = Vec::new();
        let mut loaded_meta = None;
        let read = std::fs::File::open(path).and_then(|file| {
            // Capture mtime from the very handle we read, before the bytes are
            // consumed; the save-time conflict check compares it (BF04).
            loaded_meta = file.metadata().ok();
            use std::io::Read;
            file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)
        });
        if let Err(error) = read {
            // A fresh install has no settings file yet; defaults are fine.
            if error.kind() == std::io::ErrorKind::NotFound {
                return Self::default();
            }
            // EACCES, EISDIR and other read failures must not be overwritten by
            // a later save() with defaults (third cross-review F6-04).
            return read_failed(error);
        }
        // Metadata can be stale/racy, so enforce the limit on the bytes actually
        // read as well. The extra byte above only serves as an oversize sentinel
        // and is never parsed.
        if bytes.len() as u64 > MAX_SETTINGS_BYTES {
            warn!(
                size = bytes.len(),
                limit = MAX_SETTINGS_BYTES,
                "oversized settings file"
            );
            return Self::back_up_unusable(path, &backup);
        }
        let loaded_fingerprint = loaded_meta
            .as_ref()
            .map(|meta| Self::disk_fingerprint(meta, &bytes));
        // Invalid UTF-8 is corruption, not a transient read error: preserve the
        // original under a backup name and start from defaults.
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => {
                warn!(path = %path.display(), "settings file is not valid UTF-8");
                return Self::back_up_unusable(path, &backup);
            }
        };
        // Unknown enum names / nested keys are derived from this file's own
        // JSON: a shared signal would leak between concurrent loads. Parse the
        // raw Value once and reuse it for the legacy `theme_choice`
        // reconciliation and the field-level salvage below.
        let raw = serde_json::from_str::<serde_json::Value>(&text);
        let unknown_enum = raw.as_ref().is_ok_and(detect_unknown_persisted_enum);
        let unknown_key = raw.as_ref().ok().and_then(detect_unknown_nested_keys);
        let mut settings = match serde_json::from_str::<Settings>(&text) {
            Ok(settings) => settings,
            Err(_) => {
                // A single mistyped field used to back up the whole file and
                // lose every unrelated setting (AV03). Try field-level
                // salvage before falling back to that destructive path.
                let Ok(value) = raw.as_ref() else {
                    return Self::back_up_unusable(path, &backup);
                };
                let SalvageResult {
                    kept,
                    dropped,
                    nested_dropped,
                } = salvage_settings(value);
                let mut settings =
                    match serde_json::from_value::<Settings>(serde_json::Value::Object(kept)) {
                        Ok(settings) => settings,
                        Err(_) => return Self::back_up_unusable(path, &backup),
                    };
                let mut notices = Vec::new();
                // BF03: a discarded window/tab/history/label/search is real user
                // data. Keep every valid sibling in memory, but preserve the
                // untouched original before a later save can overwrite it.
                if !nested_dropped.is_empty() {
                    match Self::preserve_original(path, &backup) {
                        Ok(()) => notices.push(format!(
                            "設定の一部セッション情報を破棄しました（{}）。元ファイルを {} に退避しました",
                            nested_dropped.join(", "),
                            backup.display()
                        )),
                        Err(reason) => {
                            // The original is still at `path`; a later save must
                            // not replace it with the thinned-out session.
                            error!(%reason, "salvaged settings backup failed");
                            settings.read_only = true;
                            settings.load_error = Some(reason);
                        }
                    }
                }
                if !dropped.is_empty() {
                    notices.push(format!(
                        "設定の一部フィールドを既定値に戻しました（{}）",
                        dropped.join(", ")
                    ));
                }
                if !notices.is_empty() {
                    let notice = notices.join(" ");
                    warn!(%notice, "salvaged mistyped settings fields");
                    settings.settings_reset_notice = Some(notice);
                }
                settings
            }
        };
        // Backward compatibility: files written before `theme_choice` existed
        // store the preference only in `theme`. Mirror that legacy key into the
        // new field when the new key is absent, so an old file that explicitly
        // chose "light" (or a newer build's "system") keeps its preference.
        // An explicit `theme_choice` key always wins over the legacy one.
        // This is done after deserialization because a field deserializer
        // cannot see its sibling fields.
        if let Ok(raw) = &raw {
            if raw.get("theme_choice").is_none() {
                if let Some(legacy) = raw.get("theme").and_then(serde_json::Value::as_str) {
                    settings.theme_choice = match legacy {
                        "light" => ThemeChoice::Light,
                        "dark" => ThemeChoice::Dark,
                        "system" => ThemeChoice::System,
                        // A genuinely unknown string was detected above; keep
                        // its safe fallback choice.
                        _ => settings.theme_choice,
                    };
                }
            }
        }
        let loaded_version = settings.version;
        settings.migrate(loaded_version);
        settings.validate();
        if (unknown_enum || unknown_key.is_some()) && !settings.read_only {
            // An unknown enum was replaced by a fallback in memory, or a
            // nested key from a newer build cannot be represented here.
            // Writing would permanently destroy the original value, so reuse
            // the existing read-only mechanism: save() becomes a no-op and
            // the status bar names the cause via `load_error` (AV07/AV21).
            let detail = unknown_key.unwrap_or_else(|| "列挙値".to_string());
            let reason = format!(
                "設定にこのバージョンでは解釈できない値が含まれています（{detail}）。元の値を保持するため書き込みは行いません"
            );
            warn!(%reason, "unknown persisted value; settings are read-only");
            settings.read_only = true;
            settings.load_error = Some(reason);
        }
        // BF04: remember what we actually read so a later save can detect a
        // concurrent rewrite. When salvage moved the original to `.broken-*`
        // there is no file at `path` to compare against, so leave no baseline.
        if path.exists() {
            settings.load_fingerprint.capture(path, loaded_fingerprint);
        }
        settings
    }

    /// Convert a deserialized settings file to the current schema.
    ///
    /// `SCHEMA_VERSION` is 1 today. The F6-38 fields (`saved_searches` and
    /// `bookmark_labels`) and the later `keymap` field are additive and carry
    /// `#[serde(default)]`, so a v1 file written before they existed loads with
    /// those lists empty; no version bump or data conversion is required.
    /// When version 2 is introduced, add a real transformation step here for
    /// versions below it before the common `version` normalization below. A
    /// missing `version`
    /// field deserializes to 0 and is treated as a legacy v1 file for backward
    /// compatibility.
    /// Anything above `SCHEMA_VERSION` is refused for writing: a newer build
    /// may have added fields serde ignores, and writing it back as v1 would
    /// silently drop those settings (second cross-review H-6).
    fn migrate(&mut self, loaded_version: u32) {
        match schema_status(loaded_version) {
            SchemaStatus::Supported => {}
            SchemaStatus::Future(future) => {
                let reason =
                    format!("設定スキーマ v{future} は未対応のため、書き込まずに読み込みました");
                warn!(%reason, "unsupported settings schema");
                self.read_only = true;
                self.load_error = Some(reason);
            }
        }
        self.version = SCHEMA_VERSION;
    }

    /// Enforce value ranges and caps on settings that came from disk: drop
    /// unusable paths, de-duplicate and bound every list, clamp `active_tab`
    /// and drop a `last_dir` that no longer exists.
    pub fn validate(&mut self) {
        // Keep the legacy resolved field consistent with the persisted
        // preference for the two modes gpui-component can represent, so a
        // file that only carries `theme_choice` still loads with a usable
        // `theme`. `System` has no `ThemeMode` variant: the UI resolves it
        // against the observed appearance via `resolve_theme` at runtime.
        match self.theme_choice {
            ThemeChoice::Light => self.theme = ThemeMode::Light,
            ThemeChoice::Dark => self.theme = ThemeMode::Dark,
            ThemeChoice::System => {}
        }

        // `show_thumbnails` is a plain bool: serde rejects a wrong-typed value
        // at load time and a bool has no out-of-range state, so validation
        // deliberately preserves the user's choice as-is.

        // Column preferences get the same harden-on-load treatment as the
        // other persisted lists: unknown keys make the session read-only (so a
        // newer build's column name survives), duplicates collapse and invalid
        // widths fall back to the built-in defaults.
        self.column_prefs.validate();

        if let Some(dir) = &self.last_dir {
            if !sane_path(dir) || !dir.is_dir() {
                self.last_dir = None;
            }
        }

        // De-duplicate before truncating: with MAX copies of one path followed
        // by a unique path, truncating first would discard the unique entry.
        self.recent_dirs.retain(|path| sane_path(path));
        dedupe_paths(&mut self.recent_dirs);
        warn_over_cap("recent_dirs", self.recent_dirs.len(), MAX_RECENT_DIRS);

        self.bookmarks.retain(|path| sane_path(path));
        dedupe_paths(&mut self.bookmarks);
        warn_over_cap("bookmarks", self.bookmarks.len(), MAX_BOOKMARKS);

        // Normalize persisted personalization text *before* validating it.
        // `is_valid()` (via `sane_personal_text`) checks the raw byte length, so
        // a hand-edited value padded with whitespace could exceed the cap raw
        // while being perfectly valid once trimmed. Trimming here keeps such an
        // entry instead of silently dropping it on load. `recent_searches` gets
        // the same treatment just below.
        for search in &mut self.saved_searches {
            search.name = search.name.trim().to_owned();
            search.query = search.query.trim().to_owned();
        }
        for entry in &mut self.bookmark_labels {
            entry.label = entry.label.trim().to_owned();
        }

        // Personalization lists get the same harden-on-load treatment: drop
        // unusable entries, collapse duplicates (case-insensitive name for
        // searches, exact path for labels), then enforce the cap.
        // A label belongs to a bookmark: dropping labels whose path is no
        // longer bookmarked prevents a stale label from being revived if the
        // path is bookmarked again later (mirrors `toggle_bookmark`). This runs
        // before the cap so orphan entries cannot crowd out live labels.
        self.bookmark_labels
            .retain(|entry| self.bookmarks.contains(&entry.path));
        self.bookmark_labels
            .retain(|entry| sane_path(&entry.path) && entry.is_valid());
        let mut seen_labels = HashSet::with_capacity(self.bookmark_labels.len());
        self.bookmark_labels
            .retain(|entry| seen_labels.insert(entry.path.clone()));
        warn_over_cap(
            "bookmark_labels",
            self.bookmark_labels.len(),
            MAX_BOOKMARK_LABELS,
        );

        // Keep every path as-is. The runtime allows several tabs with the same
        // cwd, each with its own back/forward history, so de-duplicating by
        // path here would silently destroy a tab on the next restart. Nor do
        // we truncate to MAX_TABS on load: the runtime cap is applied by the
        // UI, and load-time truncation would lose tab history without telling
        // the user.
        self.tabs.retain(|path| sane_path(path));
        if self.tabs.len() > MAX_TABS {
            warn!(
                count = self.tabs.len(),
                limit = MAX_TABS,
                "settings contain more tabs than the runtime cap; keeping all of them"
            );
        }
        clamp_active_tab(&mut self.active_tab, self.tabs.len());

        // Window-scoped sessions get the same hardening as the legacy fields.
        // A bogus frame is dropped (the caller falls back to a centered window)
        // instead of reaching GPUI's window creation path.
        // A ninth window session is real user data, not junk: truncating here
        // would erase it on the very first save after launch (AV02). Keep it
        // and warn, exactly as the top-level `tabs` list does.
        warn_over_cap("windows", self.windows.len(), MAX_WINDOW_SESSIONS);
        for session in &mut self.windows {
            if session.bounds.is_none_or(|bounds| !bounds.is_valid()) {
                session.bounds = None;
            }
            // Same rule as the legacy top-level tabs: repeated cwds are legal
            // (distinct histories) and no tab is dropped just for exceeding
            // MAX_TABS. Only unusable paths are filtered.
            session.tabs.retain(|tab| sane_path(&tab.cwd));
            if session.tabs.len() > MAX_TABS {
                warn!(
                    count = session.tabs.len(),
                    limit = MAX_TABS,
                    "window session contains more tabs than the runtime cap; keeping all of them"
                );
            }
            for tab in &mut session.tabs {
                tab.back.retain(|path| sane_path(path));
                tab.forward.retain(|path| sane_path(path));
                tab.forward.truncate(MAX_HISTORY_ENTRIES);
                // `back` is oldest-first: keep the recent tail, as `restore` does.
                retain_last_n(&mut tab.back, MAX_HISTORY_ENTRIES - tab.forward.len());
            }
            clamp_active_tab(&mut session.active_tab, session.tabs.len());
        }

        self.recent_searches = std::mem::take(&mut self.recent_searches)
            .into_iter()
            .map(|query| query.trim().to_string())
            .filter(|query| sane_query(query))
            .collect();
        dedupe_strings(&mut self.recent_searches);
        warn_over_cap(
            "recent_searches",
            self.recent_searches.len(),
            MAX_RECENT_SEARCHES,
        );

        self.saved_searches.retain(|search| search.is_valid());
        let mut seen_names = HashSet::with_capacity(self.saved_searches.len());
        self.saved_searches
            .retain(|search| seen_names.insert(search.name_key()));
        warn_over_cap(
            "saved_searches",
            self.saved_searches.len(),
            MAX_SAVED_SEARCHES,
        );

        // Terminal command: normalize outer whitespace, then disable the
        // action when the value is blank or unsafe to pass through argv. An
        // unusable value becomes empty rather than backing up the whole file,
        // matching how the other field-level values are hardened on load.
        // Explicit values are never normalized to "unset": a user who chose
        // exactly the platform default still expects the launcher to work
        // after a restart. Only an absent/blank key loads as unset.
        self.terminal_command = self.terminal_command.trim().to_string();
        if !sane_terminal_command(&self.terminal_command) {
            self.terminal_command.clear();
        }

        // Keymap overrides get the same harden-on-load treatment: trim both
        // sides, drop unusable/reserved entries and keep only the first
        // override per action AND per chord (compared canonically,
        // so equivalent modifier spellings — including ctrl+key vs
        // ctrl+alt+key, which dispatch treats identically (T01) — collapse).
        // Two actions bound to the same chord would make key resolution depend
        // on iteration order, so a later entry with a duplicate chord is
        // dropped. Unknown action names are kept; the application ignores them
        // when building the map. Like every other persisted list, loading does
        // not truncate to the cap (AV02/BB18): excess valid overrides are
        // kept and only logged, so a later save cannot destroy the tail.
        let mut keymap = Vec::new();
        let mut seen_actions = HashSet::new();
        let mut seen_chords = HashSet::new();
        for (action, chord) in std::mem::take(&mut self.keymap) {
            let Some((action, chord)) = sane_keymap_entry(&action, &chord) else {
                continue;
            };
            // Dedupe by canonical spelling: `parse_chord` treats modifier order
            // and case as irrelevant, so `ctrl+shift+p` and `shift+ctrl+p` are
            // the same keystroke (M02). `canonical_chord_key` also folds the
            // Alt variant of a Ctrl chord into the plain Ctrl key, matching
            // `KeyMap::binding_matches` (T01 / S06 load-time path). Reserve the
            // chord first: a duplicate chord must not reserve the action,
            // otherwise a later (valid) rebind of that action to a different
            // chord would be dropped.
            let chord_key = canonical_chord_key(&chord);
            if !seen_chords.insert(chord_key.clone()) {
                continue;
            }
            if seen_actions.insert(action.clone()) {
                keymap.push((action, chord));
            } else {
                // The chord was reserved speculatively but the action is
                // already bound, so release it for a later entry.
                seen_chords.remove(&chord_key);
            }
        }
        self.keymap = keymap;
        warn_over_cap("keymap", self.keymap.len(), MAX_KEYMAP_OVERRIDES);

        // A validated settings value always carries the current version.
        self.version = SCHEMA_VERSION;
    }

    /// Whether a save is a no-op because this session cannot persist settings:
    /// a read-only config (corrupt / future-schema file) or an ephemeral debug
    /// session. `save()` reports success in that case, so callers that show a
    /// status message must consult this to avoid claiming settings were saved
    /// (F04). In-memory edits still apply for the current session.
    pub fn write_was_skipped(&self) -> bool {
        self.read_only || self.ephemeral
    }

    /// Whether the settings UI must present itself as read-only (disable Save,
    /// show the footer). This is broader than [`Self::write_was_skipped`]: a
    /// load that failed before any path was determined (e.g. no config dir)
    /// sets `load_error` while leaving `read_only` false, so `save()` reports a
    /// real failure instead of a skip. The user still needs the read-only UI.
    /// The status-bar skip semantics of `write_was_skipped` are unchanged.
    pub fn ui_is_read_only(&self) -> bool {
        self.read_only || self.ephemeral || self.load_error.is_some()
    }

    /// Persist settings to the platform config path. Returns `false` when no
    /// config directory can be determined or a real write failed. Read-only /
    /// ephemeral sessions still count as success: nothing was expected to be
    /// saved, and `save_to()` keeps handling those cases itself. Failure is
    /// reported on stderr (journald on Linux) but never breaks the UI.
    #[allow(dead_code)] // Kept as the simple compatibility API; production uses `save_with_reason`.
    pub fn save(&self) -> bool {
        self.save_with_reason().is_ok()
    }

    /// Save and report WHY it failed, so the UI can show an accurate notice
    /// (U03). `Ok(())` also covers read-only / ephemeral sessions where no
    /// file is written by design.
    pub fn save_with_reason(&self) -> Result<(), SettingsSaveError> {
        let path = Self::config_path();
        self.save_to_optional_path_with_reason(path.as_deref())
    }

    fn save_to_optional_path_with_reason(
        &self,
        path: Option<&Path>,
    ) -> Result<(), SettingsSaveError> {
        let result = (|| {
            let Some(path) = path else {
                if self.write_was_skipped() {
                    return Ok(());
                }
                error!("設定ディレクトリを特定できないため、設定を保存できません");
                return Err(SettingsSaveError::Io);
            };
            self.save_to(path).map_err(|error| {
                // A lost-update refusal carries a dedicated payload so the UI
                // can distinguish it from a generic I/O failure (BF04).
                if error
                    .get_ref()
                    .is_some_and(|source| source.is::<ChangedOnDisk>())
                {
                    return SettingsSaveError::ChangedOnDisk;
                }
                match error.kind() {
                    std::io::ErrorKind::InvalidData => SettingsSaveError::TooLarge,
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::AlreadyExists => {
                        SettingsSaveError::Locked
                    }
                    _ => SettingsSaveError::Io,
                }
            })
        })();
        self.last_save_error.set(result.as_ref().err().copied());
        result
    }

    /// `save()` with an injectable path so the "no config directory" branch is
    /// testable without unsetting HOME.
    #[allow(dead_code)] // Test-only compatibility shim for the injectable-path save tests.
    fn save_to_optional_path(&self, path: Option<&Path>) -> bool {
        self.save_to_optional_path_with_reason(path).is_ok()
    }

    /// Per-acquisition identity written into the lock file. The PID makes the
    /// owner attributable; the timestamp nonce distinguishes two acquisitions
    /// by the same process so a stale reclaim can never be mistaken for ours.
    fn lock_token() -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        format!("{}:{}", std::process::id(), nanos)
    }

    /// A lock is stale only when its mtime is provably older than the
    /// threshold. A live save keeps its mtime fresh through [`LockHeartbeat`],
    /// so a long critical section is no longer mistaken for a crashed owner.
    /// Unreadable metadata (e.g. a broken symlink) is never treated as stale.
    fn lock_is_stale(lock: &Path) -> bool {
        std::fs::metadata(lock)
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.elapsed().ok())
            .map(|age| age > std::time::Duration::from_secs(60))
            .unwrap_or(false)
    }

    /// Serialize concurrent saves from multiple app instances. A lock file
    /// created with O_EXCL is atomic on every supported platform; a stale lock
    /// older than 60 s is reclaimed so a crashed process cannot block saves
    /// forever. Reclamation renames the lock to a unique name instead of
    /// removing it, so only one contender can consume it; release verifies the
    /// token before deleting, so it can never remove another instance's lock.
    fn acquire_save_lock(path: &Path) -> std::io::Result<(PathBuf, String)> {
        use std::io::ErrorKind;
        let lock = path.with_extension("json.lock");
        let token = Self::lock_token();
        let reclaim_tag = format!("{}-{}", std::process::id(), token);
        for attempt in 0..50 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock)
            {
                Ok(mut file) => {
                    // Record ownership before entering the critical section.
                    // If writing fails, drop our own reservation immediately
                    // rather than leaving an empty lock that blocks all saves.
                    let written = file.write_all(token.as_bytes());
                    if let Err(error) = written.and_then(|()| file.sync_all()) {
                        drop(file);
                        let _ = std::fs::remove_file(&lock);
                        return Err(error);
                    }
                    return Ok((lock, token));
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    if Self::lock_is_stale(&lock) {
                        // rename() is atomic: exactly one contender can move a
                        // given stale lock aside. This closes the
                        // metadata -> remove_file -> create_new TOCTOU where a
                        // fresh lock could be deleted between check and remove.
                        let reclaimed = lock
                            .with_extension(format!("json.lock.reclaimed-{reclaim_tag}-{attempt}"));
                        if std::fs::rename(&lock, &reclaimed).is_ok() {
                            // The stale lock is already consumed; dropping the
                            // renamed copy is only cleanup, never ownership.
                            let _ = std::fs::remove_file(&reclaimed);
                            continue;
                        }
                        // Another contender renamed it first; re-check.
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(error) => return Err(error),
            }
        }
        Err(std::io::Error::new(
            ErrorKind::WouldBlock,
            "settings save lock timeout",
        ))
    }

    /// Release a lock only if it still carries our token. After a stale
    /// reclaim another instance may own the path; removing it unconditionally
    /// would silently break that instance's mutual exclusion.
    fn release_save_lock(lock: &Path, token: &str) -> std::io::Result<()> {
        use std::io::ErrorKind;
        if std::fs::read_to_string(lock).ok().as_deref() != Some(token) {
            return Err(std::io::Error::new(
                ErrorKind::PermissionDenied,
                "settings save lock no longer belongs to this save",
            ));
        }
        std::fs::remove_file(lock)
    }

    /// Hash the bytes the loader already read and pair them with the file's
    /// mtime/length. Any one of the three changing means a rewrite happened.
    fn disk_fingerprint(meta: &std::fs::Metadata, bytes: &[u8]) -> DiskFingerprint {
        let modified_ns = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos());
        let mut hash: u64 = 0xcbf29ce484222325;
        for byte in bytes {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        DiskFingerprint {
            len: bytes.len() as u64,
            modified_ns,
            hash,
        }
    }

    /// Re-read the settings file while holding the save lock. Returns `None`
    /// when it is missing or unreadable; a missing file differs from any
    /// non-empty baseline and is therefore treated as a conflict (BF04).
    fn current_fingerprint(path: &Path) -> Option<DiskFingerprint> {
        use std::io::Read;
        let file = std::fs::File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_SETTINGS_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(Self::disk_fingerprint(&meta, &bytes))
    }

    /// Whether the lock still belongs to this save at commit time (BF07).
    /// Both the raw token and the heartbeat's loss signal are checked: a stale
    /// lock may have been reclaimed and re-acquired after our write started.
    fn lock_ownership_intact(lock: &Path, token: &str, heartbeat: &LockHeartbeat) -> bool {
        std::fs::read_to_string(lock).ok().as_deref() == Some(token) && !heartbeat.token_lost()
    }

    /// Whether the last `save_with_reason()` was refused because the file had
    /// changed since this snapshot was loaded. The UI status mapper shows
    /// [`STATUS_SETTINGS_SAVE_CHANGED_ON_DISK`] from the same Cell, and the
    /// quit-time failure log reads this accessor, so the flag is live state
    /// consumed outside this module. Recovery is a restart, not an F5 reload
    /// (BH05): a refused save leaves the other instance's values on disk.
    pub fn changed_on_disk(&self) -> bool {
        self.changed_on_disk.get()
    }

    /// Drop paths serde cannot serialize from a *copy* of the settings before
    /// writing. `sane_path()` already guards the setters and `validate()` on
    /// load, but live paths can enter unchecked: `TabSession::from_tab()`
    /// copies `tab.cwd` verbatim and `main.rs` stores the current directory
    /// directly. A single non-UTF-8 path would make every later `save_to()`
    /// fail, so filter it at the last point before serialization.
    ///
    /// This mirrors only the path filtering of `validate()`: no existence
    /// checks, de-duplication, truncation, migration or `read_only` changes,
    /// and it is applied to the snapshot so in-memory state is untouched.
    /// The active-tab indices are re-clamped through the same helper as
    /// `validate()` so dropping a tab cannot persist an index that activates
    /// a different tab on restart (BE09).
    fn sanitize_paths_for_save(settings: &mut Settings) {
        if settings
            .last_dir
            .as_deref()
            .is_some_and(|dir| !sane_path(dir))
        {
            settings.last_dir = None;
        }
        settings.recent_dirs.retain(|path| sane_path(path));
        settings.bookmarks.retain(|path| sane_path(path));
        settings
            .bookmark_labels
            .retain(|entry| sane_path(&entry.path));
        settings.tabs.retain(|path| sane_path(path));
        clamp_active_tab(&mut settings.active_tab, settings.tabs.len());
        for window in &mut settings.windows {
            window.tabs.retain(|tab| sane_path(&tab.cwd));
            for tab in &mut window.tabs {
                tab.back.retain(|path| sane_path(path));
                tab.forward.retain(|path| sane_path(path));
            }
            clamp_active_tab(&mut window.active_tab, window.tabs.len());
        }
    }

    /// Atomic write (tmp file + rename) so a crash never leaves a truncated
    /// settings file behind. The tmp file is flushed with `sync_all()` before
    /// the rename, and the parent directory is fsynced afterwards so the rename
    /// itself is durable on crash (BF16). A directory fsync failure is logged
    /// as a warning rather than failing an otherwise complete write.
    ///
    /// While holding the save lock the file is re-read: if it changed since
    /// this snapshot was loaded, the write is refused with a [`ChangedOnDisk`]
    /// signal instead of clobbering another instance's newer settings (BF04).
    /// Before the rename the lock token is checked again so a reclaimed lock
    /// cannot be overwritten by its fenced former owner (BF07).
    ///
    /// Read-only / ephemeral sessions are a successful no-op. If serialization
    /// would exceed [`MAX_SETTINGS_BYTES`], this returns an error without
    /// creating any file: a file over the cap would be backed up as corrupt on
    /// the next load, turning an oversized-but-valid session into total loss.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if self.ephemeral {
            return Ok(());
        }
        if self.read_only {
            if let Some(reason) = &self.load_error {
                warn!(%reason, "settings are read-only; not saved");
            }
            return Ok(());
        }
        self.changed_on_disk.set(false);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let (lock, token) = Self::acquire_save_lock(path)?;
        // Keep the lock fresh for the whole critical section so another
        // instance never mistakes a slow save for an abandoned lock.
        let heartbeat = LockHeartbeat::start(lock.clone(), token.clone());
        let result = (|| -> std::io::Result<()> {
            // BF04: re-read under the lock. A→B saves from the same loaded
            // snapshot would otherwise let B silently erase A's changes.
            if self
                .load_fingerprint
                .conflicts_with(path, Self::current_fingerprint(path))
            {
                self.changed_on_disk.set(true);
                warn!(path = %path.display(), "settings changed on disk since load; refusing to overwrite");
                return Err(std::io::Error::other(ChangedOnDisk));
            }
            // Stamp the current schema version on the persisted copy even if
            // the in-memory struct was built with a stale/absent version.
            let mut snapshot = self.clone();
            snapshot.version = SCHEMA_VERSION;
            // Persist the command exactly as the user chose it. Previously an
            // explicit `konsole` on Linux was rewritten to "" here, silently
            // disabling terminal launch after the next restart. An unset field
            // is already empty in memory (the missing-key serde default), so
            // nothing platform-specific is invented or carried to another OS.
            Self::sanitize_paths_for_save(&mut snapshot);
            let text = serde_json::to_string_pretty(&snapshot).map_err(std::io::Error::other)?;
            // `load_from` refuses files above this limit (and backs them up),
            // so writing one here would destroy the user's whole session on
            // the next start. Fail the save instead; never create the file and
            // let the caller surface STATUS_SETTINGS_SAVE_FAILED.
            if text.len() as u64 > MAX_SETTINGS_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "serialized settings are {} bytes, over the {MAX_SETTINGS_BYTES}-byte limit",
                        text.len()
                    ),
                ));
            }
            // O_EXCL reservation: a predictable tmp name with `create(true)`
            // follows a pre-planted symlink (CWE-59). `create_new(true)`
            // refuses an existing path, including symlinks. Nanos + PID keep
            // stale temp files from earlier runs from blocking normal saves.
            let tmp = path.with_extension(format!(
                "json.tmp-{}-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_nanos())
                    .unwrap_or(0),
                std::process::id()
            ));
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            // Settings contain bookmarks / recent paths; keep them private.
            // A failed chmod is no longer silently swallowed: on filesystems
            // that refuse it the file may be world-readable, which the user
            // must be able to see in the log. A warning (rather than a hard
            // error) keeps saves working on mounts without permission support.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Err(error) = file.set_permissions(std::fs::Permissions::from_mode(0o600)) {
                    warn!(path = %tmp.display(), %error, "failed to restrict settings file permissions to 0600");
                }
            }
            let written = (|| -> std::io::Result<()> {
                file.write_all(text.as_bytes())?;
                file.sync_all()
            })();
            drop(file);
            // BF07: a stale lock may have been reclaimed while we wrote the
            // tmp file. Fence the former owner immediately before the rename:
            // the lock must still carry our unique token and the heartbeat
            // must not have noticed a foreign owner.
            let commit = written.and_then(|()| {
                if !Self::lock_ownership_intact(&lock, &token, &heartbeat) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "settings save lock was lost before commit",
                    ));
                }
                std::fs::rename(&tmp, path)
            });
            // A failed write, a lost lock AND a failed rename share the same
            // cleanup branch: a leftover tmp file would block later saves
            // because the reservation uses `create_new(true)`.
            if let Err(error) = commit {
                let _ = std::fs::remove_file(&tmp);
                return Err(error);
            }
            // BF16: fsync the parent directory so the rename itself survives a
            // crash. Failure is reported but does not invalidate the write.
            if let Some(parent) = path.parent() {
                match std::fs::File::open(parent) {
                    Ok(dir) => {
                        if let Err(error) = dir.sync_all() {
                            warn!(path = %parent.display(), %error, "failed to fsync settings directory after save");
                        }
                    }
                    Err(error) => {
                        warn!(path = %parent.display(), %error, "failed to open settings directory for fsync");
                    }
                }
            }
            // BF04: our own write becomes the baseline for later saves.
            // BL04: a failed re-read must NOT replace that baseline with `None`;
            // that would turn every later `conflicts_with` into `false` and
            // silently disable the lost-update guard. Keeping the previous
            // baseline makes writes conflict until the view is restarted.
            let new_fingerprint = std::fs::File::open(path).ok().and_then(|saved| {
                let meta = saved.metadata().ok()?;
                Some(Self::disk_fingerprint(&meta, text.as_bytes()))
            });
            self.load_fingerprint
                .capture_after_save(path, new_fingerprint);
            Ok(())
        })();
        heartbeat.stop();
        if let Err(error) = Self::release_save_lock(&lock, &token) {
            // Without this log a failed release looks like a 60-second stale
            // lock on every later save, with no clue why it was not removed.
            warn!(path = %lock.display(), %error, "failed to release settings save lock");
        }
        result
    }
}

#[cfg(test)]
mod collection_tests;
#[cfg(test)]
mod feature_tests;
#[cfg(test)]
mod schema_validation_tests;
#[cfg(test)]
mod tests;
