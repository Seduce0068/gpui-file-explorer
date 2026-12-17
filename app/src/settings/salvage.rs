// SPDX-License-Identifier: AGPL-3.0-or-later
//! Schema validation, unknown-key/enum detection, and partial-salvage helpers.

#[cfg(test)]
use super::Settings;
use super::{
    is_known_column_key, BookmarkLabel, ColumnPrefs, SavedSearch, SortDir, SortKey, SortSpec,
    TabSession, ThemeChoice, ViewLayout, WindowBoundsState, WindowMode, WindowSession,
};
use serde::Deserialize;
use std::path::PathBuf;

/// Serialize the shipped defaults once. The three registry tests share this
/// structural view of persisted settings, so a field rename cannot leave them
/// quietly probing a stale shape (BC18/BC22).
#[cfg(test)]
pub(super) fn persisted_default_json() -> serde_json::Value {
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
pub(super) const FUTURE_ENUM_NAME: &str = "__future_enum_value__";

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
pub(super) struct EnumSite {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) path: &'static str,
    detect: fn(&serde_json::Value) -> bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) plant: fn(&mut serde_json::Value),
}

/// All persisted enum sites, including each element of `windows[].bounds`.
/// The column list and width map keep their stricter key check, so a
/// non-string column key really is reported as unknown here.
pub(super) const ENUM_SITES: &[EnumSite] = &[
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
pub(super) fn detect_unknown_persisted_enum(raw: &serde_json::Value) -> bool {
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

pub(super) struct NestedSite {
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) path: &'static str,
    known: &'static [&'static str],
    objects: for<'a> fn(&'a serde_json::Value) -> NestedObjects<'a>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) seed: fn(&mut serde_json::Value),
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) plant: fn(&mut serde_json::Value, &str),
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

pub(super) const NESTED_SITES: &[NestedSite] = &[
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
pub(super) fn detect_unknown_nested_keys(raw: &serde_json::Value) -> Option<String> {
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
pub(super) struct SalvageResult {
    pub(super) kept: serde_json::Map<String, serde_json::Value>,
    pub(super) dropped: Vec<String>,
    pub(super) nested_dropped: Vec<String>,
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
pub(super) fn salvage_settings(raw: &serde_json::Value) -> SalvageResult {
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
            "show_hidden" | "show_thumbnails" | "use_default_app_icons" => {
                salvage_scalar::<bool>(value)
            }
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
