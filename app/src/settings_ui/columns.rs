// SPDX-License-Identifier: AGPL-3.0-or-later
//! Column preference editing and keyboard-focus order helpers.

#![allow(dead_code)]

use super::{
    matches_query, SettingsTab, SettingsUiAction, FILES_COLUMN_KEYWORDS, SHORTCUTS_KEYMAP_KEYWORDS,
    TERMINAL_COMMAND_KEYWORDS,
};
use crate::settings::{
    is_known_column_key, ColumnPrefs, COLUMN_KEYS, COLUMN_MAX_WIDTH, COLUMN_MIN_WIDTH,
};

// ---------------------------------------------------------------------------
// NW07: column preference editing (pure helpers)
// ---------------------------------------------------------------------------

/// Display label of a persisted column key, matching the list header.
pub fn column_label(key: &str) -> &'static str {
    match key {
        "name" => "名前",
        "kind" => "種類",
        "size" => "サイズ",
        "modified" => "更新日時",
        _ => "不明",
    }
}

/// Stable element ids for one column row: `(switch, move-up, move-down)`.
/// Returning `'static` strings keeps the GPUI widget ids unique without
/// relying on dynamic `String` ids.
pub(super) fn column_ids(key: &str) -> (&'static str, &'static str, &'static str) {
    match key {
        "name" => (
            "settings-column-name",
            "settings-column-name-up",
            "settings-column-name-down",
        ),
        "kind" => (
            "settings-column-kind",
            "settings-column-kind-up",
            "settings-column-kind-down",
        ),
        "size" => (
            "settings-column-size",
            "settings-column-size-up",
            "settings-column-size-down",
        ),
        "modified" => (
            "settings-column-modified",
            "settings-column-modified-up",
            "settings-column-modified-down",
        ),
        _ => (
            "settings-column-unknown",
            "settings-column-unknown-up",
            "settings-column-unknown-down",
        ),
    }
}

/// Return the visibility list after showing/hiding `key`, or `None` when the
/// request is a no-op (unknown key, already in the requested state, or hiding
/// the last remaining column). Keeping at least one column avoids an empty
/// header with no sort affordance.
pub fn column_visibility(visible: &[String], key: &str, show: bool) -> Option<Vec<String>> {
    if !is_known_column_key(key) {
        return None;
    }
    let mut next = visible.to_vec();
    let position = next.iter().position(|entry| entry == key);
    match (show, position) {
        (true, None) => {
            next.push(key.to_string());
            Some(next)
        }
        (false, Some(index)) if next.len() > 1 => {
            next.remove(index);
            Some(next)
        }
        _ => None,
    }
}

/// Return the visibility list after moving `key` by `delta` positions
/// (`-1` = left/up, `+1` = right/down), or `None` when the move is impossible.
pub fn column_reordered(visible: &[String], key: &str, delta: isize) -> Option<Vec<String>> {
    let from = visible.iter().position(|entry| entry == key)?;
    let to = if delta < 0 {
        from.checked_sub(delta.unsigned_abs())?
    } else {
        from.checked_add(delta as usize)?
    };
    if to == from || to >= visible.len() {
        return None;
    }
    let mut next = visible.to_vec();
    next.remove(from);
    next.insert(to, key.to_string());
    Some(next)
}

/// Acceptance predicate for a persisted column width (AQ05). This mirrors the
/// filter in `main.rs::column_width` and the check in
/// `settings.rs::ColumnPrefs::validate`: only finite values inside the supported
/// pixel range are usable; NaN, infinities and out-of-range values fall back to
/// the built-in default instead of being rendered verbatim.
pub(crate) fn is_valid_column_width(width: f32) -> bool {
    width.is_finite() && (COLUMN_MIN_WIDTH..=COLUMN_MAX_WIDTH).contains(&width)
}

/// Compact width caption shown next to a column row: the effective px width,
/// or 自動 for the Name column's stretch cell when no override is stored.
/// Invalid stored overrides are ignored just like the header renderer does.
pub fn column_width_label(prefs: &ColumnPrefs, key: &str) -> String {
    let width = prefs
        .widths
        .get(key)
        .copied()
        .filter(|width| is_valid_column_width(*width))
        .unwrap_or_else(|| crate::settings::default_column_width(key));
    if width <= 0.0 {
        "自動".to_string()
    } else {
        format!("{width:.0}px")
    }
}

// ---------------------------------------------------------------------------
// Focus order (I05)
// ---------------------------------------------------------------------------

/// Individual keyboard-focusable control within a Files-tab column row (#46).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsColumnControl {
    /// Visibility toggle switch for the column.
    Toggle,
    /// Move column earlier (`↑`) button.
    MoveUp,
    /// Move column later (`↓`) button.
    MoveDown,
}

impl SettingsColumnControl {
    pub(super) const fn slot(self) -> usize {
        match self {
            Self::Toggle => 0,
            Self::MoveUp => 1,
            Self::MoveDown => 2,
        }
    }
}

/// Visual order of column rows in the Files tab: visible columns first in
/// stored order, followed by hidden columns in canonical [`COLUMN_KEYS`] order.
pub(super) fn ordered_column_keys(prefs: &ColumnPrefs) -> Vec<String> {
    let mut ordered = prefs.visible.clone();
    for key in COLUMN_KEYS {
        let key = key.to_string();
        if !ordered.contains(&key) {
            ordered.push(key);
        }
    }
    ordered
}

/// Resolve the [`SettingsUiAction`] triggered when activating a focused column
/// control via `Enter` or `Space`. Disabled `MoveUp` / `MoveDown` controls
/// return `None`.
pub fn settings_column_control_action(
    key_index: usize,
    control: SettingsColumnControl,
    prefs: &ColumnPrefs,
) -> Option<SettingsUiAction> {
    let key = *COLUMN_KEYS.get(key_index)?;
    let position = prefs.visible.iter().position(|k| k == key);
    let visible_len = prefs.visible.len();
    match control {
        SettingsColumnControl::Toggle => Some(SettingsUiAction::SetColumnVisible {
            key: key.to_string(),
            visible: position.is_none(),
        }),
        SettingsColumnControl::MoveUp => {
            if position.is_some_and(|index| index > 0) {
                Some(SettingsUiAction::MoveColumn {
                    key: key.to_string(),
                    delta: -1,
                })
            } else {
                None
            }
        }
        SettingsColumnControl::MoveDown => {
            if position.is_some_and(|index| index + 1 < visible_len) {
                Some(SettingsUiAction::MoveColumn {
                    key: key.to_string(),
                    delta: 1,
                })
            } else {
                None
            }
        }
    }
}

/// Choose a valid fallback control on the same column row when keyboard focus
/// rests on a column control that just became disabled (for example, `MoveUp`
/// after reaching the first visible slot, `MoveDown` after reaching the last
/// visible slot, or either move button after hiding a column).
///
/// Returns `None` if the focused control is still enabled (so focus should stay
/// put) or if `key_index` is out of range.
pub fn settings_column_focus_fallback(
    key_index: usize,
    control: SettingsColumnControl,
    prefs: &ColumnPrefs,
) -> Option<SettingsColumnControl> {
    COLUMN_KEYS.get(key_index)?;
    if settings_column_control_action(key_index, control, prefs).is_some() {
        return None;
    }
    let candidates = match control {
        SettingsColumnControl::MoveUp => [
            SettingsColumnControl::MoveDown,
            SettingsColumnControl::Toggle,
        ],
        SettingsColumnControl::MoveDown => {
            [SettingsColumnControl::MoveUp, SettingsColumnControl::Toggle]
        }
        SettingsColumnControl::Toggle => return None,
    };
    candidates
        .into_iter()
        .find(|&candidate| settings_column_control_action(key_index, candidate, prefs).is_some())
}

/// Keyboard-focusable controls of the settings card, in visual order.
///
/// gpui-component 0.9.1 has per-widget focus handles (including
/// `Button::track_focus`) but no generic `TabIndex` traversal across the
/// mixed controls used here, so the card owns an explicit order instead of
/// relying on the window's global tab stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsFocusTarget {
    /// Header search box (always rendered).
    Search,
    /// Files-tab column editor control (`COLUMN_KEYS` index + control kind).
    Column {
        /// Index into [`COLUMN_KEYS`].
        key_index: usize,
        /// Which control on that column row receives focus.
        control: SettingsColumnControl,
    },
    /// Shortcuts-tab keymap editor (visible only when its row matches).
    Keymap,
    /// Terminal-tab command editor (visible only when its row matches).
    Terminal,
    /// Footer reset-display-defaults button (omitted in read-only mode).
    Reset,
    /// Footer discard button (always rendered).
    Cancel,
    /// Footer save button (always rendered).
    Save,
}

/// Focusable controls currently rendered, in tab order, using default column
/// preferences. See [`settings_focus_order_with_columns`] for custom column
/// state.
pub fn settings_focus_order(
    tab: SettingsTab,
    query: &str,
    read_only: bool,
) -> Vec<SettingsFocusTarget> {
    settings_focus_order_with_columns(tab, query, read_only, &ColumnPrefs::default())
}

/// Focusable controls currently rendered, in tab order.
///
/// Pure so the cycle can be tested without a GPUI window. The active tab's
/// text editor and enabled column controls are included only when their rows
/// survive the header search filter; an empty query matches every row,
/// mirroring [`matches_query`]. Disabled column move buttons (`↑` on the first
/// visible column, `↓` on the last visible column, and both on hidden columns)
/// are omitted so keyboard users never Tab onto a dead control.
///
/// AR02: in a read-only session the Save button is disabled, so it is left out
/// of the cycle entirely — keyboard users must not Tab onto a dead control.
pub fn settings_focus_order_with_columns(
    tab: SettingsTab,
    query: &str,
    read_only: bool,
    column_prefs: &ColumnPrefs,
) -> Vec<SettingsFocusTarget> {
    let mut order = vec![SettingsFocusTarget::Search];
    let query = query.trim();
    match tab {
        SettingsTab::Files if matches_query(query, FILES_COLUMN_KEYWORDS) => {
            let visible_len = column_prefs.visible.len();
            for key in ordered_column_keys(column_prefs) {
                let Some(key_index) = COLUMN_KEYS.iter().position(|candidate| *candidate == key)
                else {
                    continue;
                };
                let position = column_prefs.visible.iter().position(|k| *k == key);
                order.push(SettingsFocusTarget::Column {
                    key_index,
                    control: SettingsColumnControl::Toggle,
                });
                if position.is_some_and(|index| index > 0) {
                    order.push(SettingsFocusTarget::Column {
                        key_index,
                        control: SettingsColumnControl::MoveUp,
                    });
                }
                if position.is_some_and(|index| index + 1 < visible_len) {
                    order.push(SettingsFocusTarget::Column {
                        key_index,
                        control: SettingsColumnControl::MoveDown,
                    });
                }
            }
        }
        SettingsTab::Shortcuts if matches_query(query, SHORTCUTS_KEYMAP_KEYWORDS) => {
            order.push(SettingsFocusTarget::Keymap);
        }
        SettingsTab::Terminal if matches_query(query, TERMINAL_COMMAND_KEYWORDS) => {
            order.push(SettingsFocusTarget::Terminal);
        }
        _ => {}
    }
    if !read_only {
        order.push(SettingsFocusTarget::Reset);
    }
    order.push(SettingsFocusTarget::Cancel);
    if !read_only {
        order.push(SettingsFocusTarget::Save);
    }
    order
}

/// Next target after `current` in `order`, wrapping at both ends.
///
/// An unknown (or `None`) current target starts at the first entry, or the
/// last one when going backwards, so Tab always moves focus somewhere useful.
pub fn next_settings_focus(
    order: &[SettingsFocusTarget],
    current: Option<SettingsFocusTarget>,
    backwards: bool,
) -> Option<SettingsFocusTarget> {
    if order.is_empty() {
        return None;
    }
    let len = order.len();
    let index = current.and_then(|target| order.iter().position(|item| *item == target));
    let next = match index {
        Some(index) if backwards => (index + len - 1) % len,
        Some(index) => (index + 1) % len,
        None if backwards => len - 1,
        None => 0,
    };
    order.get(next).copied()
}
