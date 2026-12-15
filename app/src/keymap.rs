// SPDX-License-Identifier: AGPL-3.0-or-later
//! Keyboard action definitions, keystroke parsing, and user-overridable keymap
//! extracted from `main.rs` (Issue #46).

use crate::settings::{Settings, MAX_CHORD_BYTES, MAX_KEYMAP_OVERRIDES};
use serde::{Deserialize, Serialize};

// --------------------------------------------------------------- F6-51 keymap

/// Logical action produced by a keystroke. The keyboard dispatch is a table of
/// (keystroke -> action) pairs rather than a hardcoded `match`, so a binding can
/// be changed without touching the dispatch code (F6-51 / r5-future-14).
///
/// Dialog-ownership keys (`F1`, `Escape`) are deliberately handled *before* the
/// table in `on_key_down`: a bad rebind must never lock the user out of a
/// dialog, so those two keys stay literal and are not listed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum KeyAction {
    OpenPreview,
    StartRename,
    Reload,
    OpenSelected,
    GoParent,
    MoveUp,
    MoveDown,
    PageUp,
    PageDown,
    SelectFirst,
    SelectLast,
    TrashSelected,
    RestoreSelected,
    ToggleHidden,
    SelectAll,
    ToggleBookmark,
    OpenSearch,
    FocusSearchName,
    OpenProperties,
    OpenLocation,
    Undo,
    Redo,
    ToggleUndoHistory,
    NewTab,
    RestoreClosedTab,
    CloseTab,
    NextTab,
    PrevTab,
    MoveTabLeft,
    MoveTabRight,
    DetailsView,
    IconsView,
    NewFolder,
    Copy,
    Cut,
    Paste,
    Quit,
    GoBack,
    GoForward,
    /// Ctrl+P: open the fuzzy-jump overlay.
    FuzzyJump,
    /// F4: open a terminal in the selected directory (F6-50).
    OpenTerminal,
    /// Alt+T: edit the terminal-command setting used by F4.
    EditTerminalCommand,
    /// Alt+K: edit keybinding overrides from the keymap dialog.
    EditKeymap,
    /// Ctrl+,: open the full preferences overlay (theme, files, shortcuts, …).
    OpenSettings,
    /// Alt+Shift+T: cycle the persisted component theme (dark / light).
    ToggleTheme,
    /// Ctrl+Shift+L: jump to the first sidebar place (Home). Sidebar rows are
    /// click-only, so this is the minimal keyboard path into the sidebar
    /// (U-07); the other places stay mouse-only.
    FocusSidebar,
    /// Ctrl+B: hold the sidebar open even on a narrow viewport. Chosen because
    /// `b` is unused by the shipped table (unlike Ctrl+S/Ctrl+Alt+S territory),
    /// it is not a reserved dialog key, and it matches the editor convention of
    /// Ctrl+B toggling a sidebar.
    ToggleSidebar,
    /// Ctrl+Space: toggle the focused row in the non-contiguous selection,
    /// the keyboard equivalent of Ctrl+click (U-08).
    ToggleSelection,
    /// Ctrl+Shift+C: copy the focused row's path, reusing the context-menu
    /// handler. Reveal-in-manager and set-label stay context-menu-only.
    CopyPath,
    /// Shift+F10 / Menu (Apps): open the selected row's context menu without a
    /// mouse. Dispatches the same synthetic right-click the row's
    /// `ContextMenu` element already listens for (NW08).
    OpenContextMenu,
    /// No binding (either unmapped by default or unbound by the user).
    None,
}

/// One row of the keymap table. `shift: None` matches both shift states, which
/// preserves the pre-existing `Ctrl+H` / `Ctrl+R` / `Ctrl+Q` "either shift"
/// behaviour and the plain Shift+Arrow selection extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyBinding {
    // Owned so a chord read from settings can be stored directly. `KeyMap`
    // itself is still `Clone`; only the `Copy` derive had to go.
    pub(crate) key: String,
    pub(crate) ctrl: bool,
    pub(crate) alt: bool,
    pub(crate) shift: Option<bool>,
    pub(crate) action: KeyAction,
}

/// Parse a persisted chord like `ctrl+shift+p` into `(key, ctrl, shift, alt)`.
///
/// Modifiers may appear in any order and are case-insensitive; the key is the
/// last token and is lowercased to match GPUI's keystroke names. An omitted
/// `shift` stays `None` (it becomes a concrete `false` when applied through
/// `rebind`), while an explicit `shift+` yields `Some(true)`.
pub(crate) fn parse_chord(chord: &str) -> Option<(String, bool, Option<bool>, bool)> {
    // Persisted entries are `action=chord;` joined by ';'. A chord containing
    // ';' would round-trip as `action=ctrl+;;` and fail to parse on reload, so
    // reject it here as well as at the keymap-input boundary.
    if chord.contains(';') {
        return None;
    }
    let (mut ctrl, mut shift, mut alt) = (false, None, false);
    let mut key = None;
    for token in chord.split('+') {
        let token = token.trim();
        if token.is_empty() {
            return None;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" if key.is_none() => ctrl = true,
            "shift" if key.is_none() => shift = Some(true),
            "alt" if key.is_none() => alt = true,
            _ if key.is_none() => key = Some(token.to_ascii_lowercase()),
            _ => return None,
        }
    }
    Some((key?, ctrl, shift, alt))
}

/// Whether a chord mentions a dialog-ownership key. Delegates to
/// `settings::is_reserved_chord`: the loader drops such entries via
/// `settings::sane_keymap_entry`, so the dialog must reject the same input
/// instead of silently writing a useless override.
pub(crate) fn keymap_chord_reserved(chord: &str) -> bool {
    // Single source of truth shared with settings::is_reserved_chord.
    crate::settings::is_reserved_chord(chord)
}

/// One command accepted by the keymap dialog's single text input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum KeymapInput {
    /// `action_name chord`: add or replace a persisted override.
    Bind { action: String, chord: String },
    /// `unbind action_name`: drop the persisted override for that action.
    Unbind { action: String },
}

/// Parse one line typed into the keymap dialog: `action_name chord` or
/// `unbind action_name`.
///
/// A single text input is used instead of raw key capture: GPUI dispatches
/// `key_down` globally and a modal input cannot safely swallow arbitrary
/// keystrokes without stealing Escape / F1 from the dialog guards. The action
/// is validated through serde against `KeyAction`'s snake_case names and the
/// chord through `parse_chord`, so a bound pair is always applicable by
/// `KeyMap::from_settings`. The chord is lowercased for canonical storage.
/// The `unbind` form needs no chord because it removes an existing override,
/// restoring the default binding for that action.
pub(crate) fn parse_keymap_input(input: &str) -> Option<KeymapInput> {
    // ';' is the persisted entry separator, never part of a chord. Rejecting it
    // before tokenizing keeps every accepted input string round-trippable.
    if input.contains(';') {
        return None;
    }
    let mut fields = input.split_whitespace();
    let first = fields.next()?;
    let second = fields.next()?;
    if fields.next().is_some() {
        return None;
    }
    if first.len() > MAX_CHORD_BYTES || second.len() > MAX_CHORD_BYTES {
        return None;
    }
    // `none` is a serde name but not a bindable action (no table row has it).
    // Reserved actions are rejected as well: moving or unbinding OpenSettings
    // would evict the shipped Ctrl+, and make the static recovery hint false
    // (L01). The check covers both the bind and the unbind form.
    let parse_action = |name: &str| -> Option<String> {
        if crate::settings::is_reserved_action(name) {
            return None;
        }
        let value = serde_json::Value::String(name.to_string());
        let action = serde_json::from_value::<KeyAction>(value).ok()?;
        (action != KeyAction::None).then(|| name.to_string())
    };
    if first == "unbind" {
        return Some(KeymapInput::Unbind {
            action: parse_action(second)?,
        });
    }
    let action = parse_action(first)?;
    let chord = second;
    parse_chord(chord)?;
    if keymap_chord_reserved(chord) {
        return None;
    }
    // `parse_chord` tolerates repeated modifiers; the dialog is stricter so a
    // typo like `ctrl+ctrl+p` is reported instead of being persisted.
    let mut seen = std::collections::HashSet::new();
    for token in chord.split('+') {
        if matches!(
            token.trim().to_ascii_lowercase().as_str(),
            "ctrl" | "shift" | "alt"
        ) && !seen.insert(token.trim().to_ascii_lowercase())
        {
            return None;
        }
    }
    Some(KeymapInput::Bind {
        action,
        chord: chord.to_ascii_lowercase(),
    })
}

/// Normalize a chord into one stable persisted spelling: modifiers in the
/// order used by `format_chord` (`ctrl`, `alt`, `shift`) and a lowercased key.
/// `parse_chord` already treats modifier order and case as irrelevant, so two
/// spellings of the same keystroke (e.g. `ctrl+shift+p` / `shift+ctrl+p`) must
/// compare equal when evicting overrides, just as `KeyMap::rebind` does at
/// runtime. Already-canonical forms such as `ctrl+shift+p` stay unchanged.
pub(crate) fn canonical_chord(chord: &str) -> String {
    let Some((key, ctrl, shift, alt)) = parse_chord(chord) else {
        return chord.trim().to_ascii_lowercase();
    };
    format_chord(&KeyBinding {
        key,
        ctrl,
        alt,
        shift,
        action: KeyAction::None,
    })
}

/// Whether two chord spellings claim the same keystroke under `KeyMap`
/// dispatch. `binding_matches` deliberately ignores `alt` for Ctrl bindings,
/// so `ctrl+p` and `ctrl+alt+p` must be treated as one chord when a persisted
/// override is inserted (S06). Otherwise both survive in settings while only
/// the later one survives in the live keymap after `from_settings` reloads
/// them — the file and the dispatcher then disagree about the owner.
///
/// An omitted shift resolves to `false`, matching `KeyMap::from_settings`, so
/// `ctrl+p` and `ctrl+shift+p` stay distinct just as they are at runtime.
pub(crate) fn chords_collide(a: &str, b: &str) -> bool {
    let (Some((key_a, ctrl_a, shift_a, alt_a)), Some((key_b, ctrl_b, shift_b, alt_b))) =
        (parse_chord(a), parse_chord(b))
    else {
        // An unparseable spelling has no modifier semantics; fall back to the
        // canonical form so deduplication stays deterministic.
        return canonical_chord(a) == canonical_chord(b);
    };
    let binding = KeyBinding {
        key: key_a,
        ctrl: ctrl_a,
        alt: alt_a,
        shift: Some(shift_a.unwrap_or(false)),
        action: KeyAction::None,
    };
    KeyMap::binding_matches(
        &binding,
        &key_b,
        ctrl_b,
        alt_b,
        Some(shift_b.unwrap_or(false)),
    )
}

/// Insert or replace one persisted override, deduplicated by action name.
/// Returns `false` only when the list is full for a new action; the parser has
/// already rejected invalid and reserved pairs before this is called. The
/// chord is stored canonically so eviction is independent of modifier order.
pub(crate) fn upsert_keymap_override(
    overrides: &mut Vec<(String, String)>,
    action: &str,
    chord: &str,
) -> bool {
    let chord = canonical_chord(chord);
    // AW01: the capacity guard must run BEFORE the collision `retain`. A full
    // list has no room for a new action even when its chord would evict an
    // existing entry; evicting first and only then returning `false` would
    // silently destroy that entry (the caller's early return skips rollback).
    // Rebinding an action already in the list is still allowed at capacity.
    let is_existing = overrides.iter().any(|(name, _)| name == action);
    if !is_existing && overrides.len() >= MAX_KEYMAP_OVERRIDES {
        return false;
    }
    // A chord can only belong to one action. Mirror `KeyMap::rebind`'s eviction
    // in the persisted list so the binding survives a restart unchanged. The
    // comparison is semantic, not textual: `binding_matches` ignores `alt` for
    // Ctrl chords, so `ctrl+p` and `ctrl+alt+p` are the same keystroke and must
    // not both be stored (S06). `canonical_chord` still normalizes modifier
    // order for the value we actually persist.
    overrides.retain(|(name, bound)| name == action || !chords_collide(bound, &chord));
    if let Some(entry) = overrides.iter_mut().find(|(name, _)| name == action) {
        entry.1 = chord;
        return true;
    }
    overrides.push((action.to_string(), chord));
    true
}

/// Remove every persisted override for `action`, leaving other entries intact.
/// Returns `true` when at least one entry was removed. Rebuilding the live
/// `KeyMap` afterwards restores the action's default binding.
pub(crate) fn remove_keymap_override(overrides: &mut Vec<(String, String)>, action: &str) -> bool {
    let before = overrides.len();
    overrides.retain(|(name, _)| name != action);
    before != overrides.len()
}

/// Personalized key map. The table is data, so a settings panel (or a test)
/// can rebind an action without editing `on_key_down` (F6-51).
#[derive(Clone, Debug)]
pub(crate) struct KeyMap {
    pub(crate) bindings: Vec<KeyBinding>,
}

impl KeyMap {
    /// Whether a binding claims a keystroke. `None` for `shift` means "any
    /// shift state", so both wildcard-default bindings and concrete rebinds
    /// are compared consistently.
    ///
    /// For Ctrl bindings `alt` is a don't-care: before the F6-51 keymap
    /// migration, `on_key_down` tested `modifiers.control` first and never
    /// inspected `alt`, so `Ctrl+Alt+H` fired the same action as `Ctrl+H`.
    /// Alt navigation (`ctrl == false`) still requires an exact `alt` match,
    /// keeping `Alt+Left` working and `Alt+<other key>` a no-op (Finding 5).
    pub(crate) fn binding_matches(
        binding: &KeyBinding,
        key: &str,
        ctrl: bool,
        alt: bool,
        shift: Option<bool>,
    ) -> bool {
        binding.key.as_str() == key
            && binding.ctrl == ctrl
            && (binding.ctrl || binding.alt == alt)
            && match (binding.shift, shift) {
                (Some(bound), Some(wanted)) => bound == wanted,
                _ => true,
            }
    }

    /// The default table reproduces every shortcut that existed before F6-51
    /// and adds Ctrl+P for fuzzy jump. Binding order is significant: the first
    /// match wins.
    pub(crate) fn default_keymap() -> Self {
        // Import the variants explicitly: a glob would import `KeyAction::None`
        // and shadow `Option::None` used in the wildcard-shift bindings below.
        use KeyAction::{
            CloseTab, Copy, Cut, DetailsView, EditKeymap, EditTerminalCommand, FocusSearchName,
            FuzzyJump, GoBack, GoForward, GoParent, IconsView, MoveDown, MoveTabLeft, MoveTabRight,
            MoveUp, NewFolder, NewTab, NextTab, OpenContextMenu, OpenLocation, OpenPreview,
            OpenProperties, OpenSearch, OpenSelected, OpenSettings, OpenTerminal, PageDown, PageUp,
            Paste, PrevTab, Quit, Redo, Reload, RestoreClosedTab, RestoreSelected, SelectAll,
            SelectFirst, SelectLast, StartRename, ToggleBookmark, ToggleHidden, ToggleSidebar,
            ToggleTheme, ToggleUndoHistory, TrashSelected, Undo,
        };
        let binding = |key: &str, ctrl, alt, shift, action| KeyBinding {
            key: key.to_string(),
            ctrl,
            alt,
            shift,
            action,
        };
        Self {
            bindings: vec![
                // Plain keys.
                binding("up", false, false, None, MoveUp),
                binding("down", false, false, None, MoveDown),
                binding("pageup", false, false, None, PageUp),
                binding("pagedown", false, false, None, PageDown),
                binding("home", false, false, None, SelectFirst),
                binding("end", false, false, None, SelectLast),
                binding("enter", false, false, None, OpenSelected),
                binding("backspace", false, false, None, GoParent),
                binding("f5", false, false, None, Reload),
                binding("space", false, false, None, OpenPreview),
                binding("f3", false, false, None, OpenPreview),
                // F4 follows the KDE/Dolphin convention of opening a terminal
                // in the current folder. It was unused, so no F6-51 binding
                // (notably Ctrl+P fuzzy jump) changes (F6-50).
                binding("f4", false, false, None, OpenTerminal),
                binding("f2", false, false, None, StartRename),
                // NW08: Windows-Explorer-style keyboard access to the row
                // context menu. gpui-pre names the Menu/Apps key `menu` on both
                // Linux (xkb keysym "Menu") and Windows (VK_APPS). `shift` is
                // explicit so unmodified F10 stays unbound and Shift+F10 keeps
                // its own chord; only this action opens the menu.
                binding("f10", false, false, Some(true), OpenContextMenu),
                binding("menu", false, false, Some(false), OpenContextMenu),
                binding("delete", false, false, None, TrashSelected),
                binding("r", false, false, None, RestoreSelected),
                // Ctrl keys.
                binding("h", true, false, None, ToggleHidden),
                binding("a", true, false, Some(false), SelectAll),
                binding("d", true, false, Some(false), ToggleBookmark),
                binding("f", true, false, Some(false), OpenSearch),
                binding("f", true, false, Some(true), FocusSearchName),
                binding("i", true, false, Some(false), OpenProperties),
                binding("l", true, false, Some(false), OpenLocation),
                // U-07: Ctrl+Shift+L jumps to the first sidebar place (Home).
                // OpenLocation above is shift=Some(false), so the shifted
                // chord cannot collide under `binding_matches`.
                binding("l", true, false, Some(true), KeyAction::FocusSidebar),
                // Ctrl+B toggles the sidebar open on narrow viewports. `b` was
                // unused in the shipped table; `shift: Some(false)` leaves
                // Ctrl+Shift+B unbound for a future action.
                binding("b", true, false, Some(false), ToggleSidebar),
                binding("z", true, false, Some(false), Undo),
                binding("z", true, false, Some(true), Redo),
                binding("u", true, false, Some(true), ToggleUndoHistory),
                binding("t", true, false, Some(false), NewTab),
                binding("t", true, false, Some(true), RestoreClosedTab),
                binding("w", true, false, Some(false), CloseTab),
                binding("tab", true, false, Some(false), NextTab),
                binding("tab", true, false, Some(true), PrevTab),
                binding("pageup", true, false, Some(true), MoveTabLeft),
                binding("pagedown", true, false, Some(true), MoveTabRight),
                binding("1", true, false, Some(false), DetailsView),
                binding("2", true, false, Some(false), IconsView),
                binding("r", true, false, None, Reload),
                binding("n", true, false, Some(true), NewFolder),
                binding("c", true, false, Some(false), Copy),
                // Ctrl+Shift+C copies the focused row's path via the
                // context-menu handler; plain Ctrl+C above is shift=Some(false).
                binding("c", true, false, Some(true), KeyAction::CopyPath),
                // Ctrl+Space toggles the focused row in the non-contiguous
                // selection (U-08); plain Space (OpenPreview) is ctrl=false.
                binding(
                    "space",
                    true,
                    false,
                    Some(false),
                    KeyAction::ToggleSelection,
                ),
                binding("x", true, false, Some(false), Cut),
                binding("v", true, false, Some(false), Paste),
                binding("enter", true, false, Some(false), RestoreSelected),
                binding("q", true, false, None, Quit),
                binding("p", true, false, Some(false), FuzzyJump),
                // Ctrl+, opens the preferences overlay. `,` is unused by any
                // other binding; `shift: Some(false)` keeps Ctrl+< unbound.
                // `binding_matches` ignores `alt` for Ctrl bindings, so this
                // deliberately has no Ctrl+Alt counterpart.
                binding(",", true, false, Some(false), OpenSettings),
                // Alt keys.
                binding("left", false, true, None, GoBack),
                binding("right", false, true, None, GoForward),
                binding("up", false, true, None, GoParent),
                // Alt+Shift+T cycles the theme. It must precede the Alt+T
                // binding below: that binding has `shift: None` (matches both
                // shift states) and the table is first-match-wins, so plain
                // Alt+T still reaches EditTerminalCommand unchanged.
                binding("t", false, true, Some(true), ToggleTheme),
                // Alt+T opens the terminal-command dialog. Ctrl+Alt+T is NOT
                // usable here: `binding_matches` ignores `alt` for Ctrl
                // bindings, so it would resolve to Ctrl+T (NewTab) instead.
                binding("t", false, true, None, EditTerminalCommand),
                // Alt+K opens the keymap dialog. A Ctrl+Alt+K variant would be
                // unsafe here: `binding_matches` ignores `alt` for Ctrl, so a
                // user-added Ctrl+K override would also fire it. Plain Alt+K
                // has no Ctrl counterpart in the default table (F6 finding 6).
                binding("k", false, true, None, EditKeymap),
            ],
        }
    }

    /// Rebuild the table from the persisted keymap overrides. Every valid
    /// entry is applied through `rebind`, so eviction and precedence are the
    /// same as for a live rebind. Malformed chords and action names that are
    /// not in the table are ignored; already-validated settings keep a list
    /// small enough that this is cheap at startup.
    pub(crate) fn from_settings(settings: &Settings) -> Self {
        let mut keymap = Self::default_keymap();
        for (action_name, chord) in &settings.keymap {
            let Some((key, ctrl, shift, alt)) = parse_chord(chord) else {
                continue;
            };
            // Deserialize through serde so the persisted spelling cannot drift
            // from the enum's `snake_case` names (e.g. `fuzzy_jump`).
            let name = serde_json::Value::String(action_name.trim().to_string());
            let Ok(action) = serde_json::from_value::<KeyAction>(name) else {
                continue;
            };
            // A chord without `shift+` means "no shift", matching how the
            // settings format spells out every modifier it wants.
            keymap.rebind(action, &key, ctrl, shift.unwrap_or(false), alt);
        }
        keymap
    }

    /// Pure lookup used by `on_key_down`. Unknown keys intentionally resolve to
    /// `None` so the old "unbound key is a no-op" behaviour is preserved.
    pub(crate) fn resolve(&self, key: &str, ctrl: bool, shift: bool, alt: bool) -> KeyAction {
        let found = self
            .bindings
            .iter()
            .find(|binding| Self::binding_matches(binding, key, ctrl, alt, Some(shift)));
        found.map_or(KeyAction::None, |binding| binding.action)
    }

    /// Give `action` a new keystroke, evicting any other binding that would
    /// claim the same keystroke. Returns `false` for an action that is not in
    /// the table, for a reserved dialog key, or for a reserved action: moving
    /// OpenSettings would evict the shipped Ctrl+, that the F1 help and
    /// `STATUS_SETTINGS_DISCARDED` advertise (L01). `from_settings` applies
    /// saved overrides through this method; a future settings panel can do the
    /// same.
    pub(crate) fn rebind(
        &mut self,
        action: KeyAction,
        key: &str,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> bool {
        if action == KeyAction::OpenSettings
            || crate::settings::is_reserved_chord(key)
            || !self.bindings.iter().any(|b| b.action == action)
        {
            return false;
        }
        // Drop the action's old binding as well: a rebind moves the action,
        // it does not add a second keystroke for it.
        self.bindings.retain(|binding| binding.action != action);
        self.bindings
            .retain(|binding| !Self::binding_matches(binding, key, ctrl, alt, Some(shift)));
        self.bindings.push(KeyBinding {
            key: key.to_string(),
            ctrl,
            alt,
            shift: Some(shift),
            action,
        });
        true
    }

    /// Restore one action to its shipped keystroke (used by a "reset" button).
    /// See `rebind` for why this is allowed to be unused in the binary today.
    #[allow(dead_code)]
    pub(crate) fn reset(&mut self, action: KeyAction) {
        let defaults = Self::default_keymap();
        if let Some(default) = defaults.bindings.iter().find(|b| b.action == action) {
            let default = default.clone();
            self.bindings.retain(|b| b.action != action);
            self.bindings.retain(|b| {
                !Self::binding_matches(b, &default.key, default.ctrl, default.alt, default.shift)
            });
            self.bindings.push(default);
        }
    }
}

/// Render a binding in the chord spelling accepted by the keymap dialog
/// (e.g. `ctrl+shift+p`, `f4`, `alt+k`). Pure so the help overlay and tests
/// share one representation of a live binding.
pub(crate) fn format_chord(binding: &KeyBinding) -> String {
    let mut parts: Vec<&str> = Vec::with_capacity(4);
    if binding.ctrl {
        parts.push("ctrl");
    }
    if binding.alt {
        parts.push("alt");
    }
    if binding.shift == Some(true) {
        parts.push("shift");
    }
    parts.push(binding.key.as_str());
    parts.join("+")
}

/// Snake-case name of an action. Reuses the serde names the Alt+K dialog
/// accepts, so the help notice cannot drift from the input syntax.
pub(crate) fn keymap_action_name(action: KeyAction) -> String {
    serde_json::to_value(action)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Reverse lookup: the chord currently bound to `action`, if the action is
/// still present in the table. This is the pure helper used by the F1 help
/// override notice and by its regression test.
pub(crate) fn chord_for_action(keymap: &KeyMap, action: KeyAction) -> Option<String> {
    keymap
        .bindings
        .iter()
        .find(|binding| binding.action == action)
        .map(format_chord)
}

/// `(action, chord)` pairs for bindings that are not exactly a shipped
/// default. `HELP_SECTIONS` is static, so this supplemental list is what keeps
/// F1 help truthful after an Alt+K rebind.
pub(crate) fn active_keymap_overrides(keymap: &KeyMap) -> Vec<(String, String)> {
    let defaults = KeyMap::default_keymap();
    let mut overrides: Vec<(String, String)> = keymap
        .bindings
        .iter()
        .filter(|binding| !defaults.bindings.contains(*binding))
        .filter_map(|binding| {
            chord_for_action(keymap, binding.action)
                .map(|chord| (keymap_action_name(binding.action), chord))
        })
        .collect();
    // P07: compare *default chords*, not merely actions. A rebind moves the
    // action to a new key and can leave one of its shipped chords unclaimed
    // (e.g. rebind `open_terminal` to space: F4 is now unassigned although the
    // action itself is still bound at space). A chord counts as claimed when a
    // current binding matches its key/modifiers, using the same wildcard
    // semantics as key dispatch. Report each lost chord explicitly so F1 help
    // stays truthful about what users can actually press.
    for default in &defaults.bindings {
        let claimed = keymap.bindings.iter().any(|binding| {
            // R01: the chord must still be held by the SAME action. A rebind
            // can move another action onto this key (e.g. open_terminal onto
            // space, evicting open_preview's space binding): the chord is then
            // still claimed, but no longer by its default action, so the
            // displaced default must be reported as unassigned.
            binding.action == default.action
                && KeyMap::binding_matches(
                    binding,
                    &default.key,
                    default.ctrl,
                    default.alt,
                    default.shift,
                )
        });
        if !claimed {
            let chord = format_chord(default);
            overrides.push((
                keymap_action_name(default.action),
                format!("{chord} → 未割り当て"),
            ));
        }
    }
    overrides.sort();
    overrides.dedup();
    overrides
}

/// One-line F1 notice listing live overrides. `None` for the shipped default
/// keymap, so the ordinary help overlay is unchanged in that case.
pub(crate) fn help_overrides_line(keymap: &KeyMap) -> Option<String> {
    let overrides = active_keymap_overrides(keymap);
    if overrides.is_empty() {
        return None;
    }
    let entries = overrides
        .iter()
        .map(|(action, chord)| format!("{action} → {chord}"))
        .collect::<Vec<_>>()
        .join(" / ");
    Some(format!("現在のキー設定（上書き）: {entries}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Settings, MAX_KEYMAP_OVERRIDES};

    #[test]
    fn help_reports_evicted_default_bindings_as_unassigned() {
        // Direct-state regression: a keymap that drops the shipped single f4
        // binding for open_terminal must make F1 help stop claiming F4 works
        // (P07). The chord, not just the action, is now reported.
        let mut keymap = KeyMap::default_keymap();
        keymap
            .bindings
            .retain(|b| b.action != KeyAction::OpenTerminal);
        let overrides = active_keymap_overrides(&keymap);
        assert!(
            overrides.contains(&("open_terminal".to_string(), "f4 → 未割り当て".to_string())),
            "evicted default chord must be reported: {overrides:?}"
        );
        let line = help_overrides_line(&keymap).expect("override notice");
        assert!(line.contains("open_terminal → f4 → 未割り当て"), "{line}");
    }

    #[test]
    fn help_reports_unassigned_default_chord_after_real_rebind() {
        // P07/R01: a real `rebind` moves the action, leaving its old chord
        // unclaimed while the action stays bound elsewhere. Rebinding
        // open_terminal to space also evicts open_preview's default space
        // binding, so space is still claimed -- but by a different action.
        // R01 requires the SAME action to hold a default chord for it to count
        // as claimed, so open_preview's displaced space must be reported as
        // unassigned even though open_terminal now owns space.
        let mut keymap = KeyMap::default_keymap();
        assert!(keymap.rebind(KeyAction::OpenTerminal, "space", false, false, false));
        let overrides = active_keymap_overrides(&keymap);
        assert!(
            overrides.contains(&("open_terminal".to_string(), "space".to_string())),
            "live rebind must still be reported: {overrides:?}"
        );
        assert!(
            overrides.contains(&("open_terminal".to_string(), "f4 → 未割り当て".to_string())),
            "f4 must be reported as unassigned: {overrides:?}"
        );
        assert!(
            overrides.contains(&("open_preview".to_string(), "space → 未割り当て".to_string())),
            "open_preview's space default is displaced by open_terminal: {overrides:?}"
        );
        assert!(
            !overrides
                .iter()
                .any(|(_, chord)| chord == "f3 → 未割り当て"),
            "open_preview keeps its f3 default: {overrides:?}"
        );
        let line = help_overrides_line(&keymap).expect("override notice");
        assert!(line.contains("open_terminal → f4 → 未割り当て"), "{line}");
        assert!(line.contains("open_preview → space → 未割り当て"), "{line}");
    }

    #[test]
    fn help_reports_every_unassigned_default_chord_for_one_action() {
        // P07: open_preview ships two default chords (space / f3). Rebinding it
        // must report both; sort/dedup must not collapse them into one line.
        let mut keymap = KeyMap::default_keymap();
        assert!(keymap.rebind(KeyAction::OpenPreview, "f9", false, false, false));
        let overrides = active_keymap_overrides(&keymap);
        for chord in ["f3", "space"] {
            assert!(
                overrides.contains(&("open_preview".to_string(), format!("{chord} → 未割り当て"))),
                "{chord} must be reported: {overrides:?}"
            );
        }
        let line = help_overrides_line(&keymap).expect("override notice");
        assert!(line.contains("open_preview → f3 → 未割り当て"), "{line}");
        assert!(line.contains("open_preview → space → 未割り当て"), "{line}");
    }

    #[test]
    fn help_lists_active_overrides() {
        let default = KeyMap::default_keymap();
        assert!(active_keymap_overrides(&default).is_empty());
        assert!(help_overrides_line(&default).is_none());
        assert_eq!(keymap_action_name(KeyAction::OpenPreview), "open_preview");
        assert_eq!(
            chord_for_action(&default, KeyAction::OpenTerminal).as_deref(),
            Some("f4")
        );

        let mut keymap = KeyMap::default_keymap();
        assert!(keymap.rebind(KeyAction::OpenPreview, "p", true, true, false));
        // P07: the live override stays, and both shipped open_preview chords
        // (f3 / space) are now unassigned. Sorted by (action, chord).
        assert_eq!(
            active_keymap_overrides(&keymap),
            vec![
                ("open_preview".to_string(), "ctrl+shift+p".to_string()),
                ("open_preview".to_string(), "f3 → 未割り当て".to_string()),
                ("open_preview".to_string(), "space → 未割り当て".to_string()),
            ]
        );
        assert_eq!(
            chord_for_action(&keymap, KeyAction::OpenPreview).as_deref(),
            Some("ctrl+shift+p")
        );
        // Static HELP_SECTIONS still says "space / F3"; the supplemental
        // notice must carry the live binding after the Alt+K rebind.
        let line = help_overrides_line(&keymap).expect("override notice");
        assert!(line.contains("open_preview → ctrl+shift+p"), "{line}");

        assert!(keymap.rebind(KeyAction::OpenTerminal, "k", true, false, false));
        let line = help_overrides_line(&keymap).expect("override notice");
        assert!(line.contains("open_terminal → ctrl+k"), "{line}");
        let terminal_binding = keymap
            .bindings
            .iter()
            .find(|binding| binding.action == KeyAction::OpenTerminal)
            .expect("terminal binding");
        assert_eq!(format_chord(terminal_binding), "ctrl+k");
    }

    #[test]
    fn f4_terminal_binding_leaves_f6_51_bindings_intact() {
        let keymap = KeyMap::default_keymap();
        assert_eq!(
            keymap.resolve("f4", false, false, false),
            KeyAction::OpenTerminal
        );
        assert_eq!(keymap.resolve("f4", true, false, false), KeyAction::None);
        // The shortcuts shipped by F6-51 keep their exact keystrokes.
        assert_eq!(
            keymap.resolve("p", true, false, false),
            KeyAction::FuzzyJump
        );
        assert_eq!(keymap.resolve("p", true, true, false), KeyAction::None);
        assert_eq!(
            keymap.resolve("f3", false, false, false),
            KeyAction::OpenPreview
        );
        assert_eq!(keymap.resolve("f5", false, false, false), KeyAction::Reload);
    }

    #[test]
    fn ctrl_alt_shortcuts_still_match_ctrl_bindings() {
        // Finding 5: before the keymap migration `on_key_down` checked
        // `modifiers.control` first and ignored `alt`, so Ctrl+Alt+H fired
        // the same action as Ctrl+H. Test the pure matcher directly.
        let ctrl_h = KeyBinding {
            key: "h".to_string(),
            ctrl: true,
            alt: false,
            shift: None,
            action: KeyAction::ToggleHidden,
        };
        assert!(KeyMap::binding_matches(&ctrl_h, "h", true, false, None));
        assert!(KeyMap::binding_matches(&ctrl_h, "h", true, true, None));
        assert!(!KeyMap::binding_matches(&ctrl_h, "h", false, false, None));

        // Alt navigation has `ctrl == false`, so its `alt` stays significant.
        let alt_left = KeyBinding {
            key: "left".to_string(),
            ctrl: false,
            alt: true,
            shift: None,
            action: KeyAction::GoBack,
        };
        assert!(KeyMap::binding_matches(
            &alt_left, "left", false, true, None
        ));
        assert!(!KeyMap::binding_matches(
            &alt_left, "left", false, false, None
        ));
        assert!(!KeyMap::binding_matches(
            &alt_left, "left", true, true, None
        ));

        // The default table resolves Ctrl+Alt shortcuts to their Ctrl action,
        // while Alt alone on a plain key remains a no-op as before.
        let keymap = KeyMap::default_keymap();
        assert_eq!(
            keymap.resolve("h", true, false, true),
            KeyAction::ToggleHidden
        );
        assert_eq!(keymap.resolve("q", true, true, true), KeyAction::Quit);
        assert_eq!(keymap.resolve("h", false, false, true), KeyAction::None);
    }

    #[test]
    fn default_keymap_preserves_every_existing_shortcut() {
        let keymap = KeyMap::default_keymap();
        use KeyAction::*;

        // Dialog-ownership keys stay outside the table so no rebind can take
        // away the ability to close a dialog or cancel an operation.
        assert_eq!(
            keymap.resolve("escape", false, false, false),
            KeyAction::None
        );
        assert_eq!(keymap.resolve("f1", false, false, false), KeyAction::None);

        // Plain keys: Space / F3 / Esc / F1 / F2 / F5 are the regression
        // critical ones named in F6-51.
        assert_eq!(keymap.resolve("space", false, false, false), OpenPreview);
        assert_eq!(keymap.resolve("f3", false, false, false), OpenPreview);
        assert_eq!(keymap.resolve("f2", false, false, false), StartRename);
        assert_eq!(keymap.resolve("f5", false, false, false), Reload);
        assert_eq!(keymap.resolve("enter", false, false, false), OpenSelected);
        assert_eq!(keymap.resolve("backspace", false, false, false), GoParent);
        assert_eq!(keymap.resolve("delete", false, false, false), TrashSelected);
        assert_eq!(keymap.resolve("r", false, false, false), RestoreSelected);
        assert_eq!(keymap.resolve("up", false, true, false), MoveUp);
        assert_eq!(keymap.resolve("pageup", false, false, false), PageUp);
        assert_eq!(keymap.resolve("home", false, false, false), SelectFirst);
        assert_eq!(keymap.resolve("end", false, false, false), SelectLast);

        // Ctrl keys, including every shift-sensitive pair and the wildcards.
        assert_eq!(keymap.resolve("h", true, false, false), ToggleHidden);
        assert_eq!(keymap.resolve("h", true, true, false), ToggleHidden);
        assert_eq!(keymap.resolve("a", true, false, false), SelectAll);
        assert_eq!(keymap.resolve("d", true, false, false), ToggleBookmark);
        assert_eq!(keymap.resolve("f", true, false, false), OpenSearch);
        assert_eq!(keymap.resolve("f", true, true, false), FocusSearchName);
        assert_eq!(keymap.resolve("i", true, false, false), OpenProperties);
        assert_eq!(keymap.resolve("l", true, false, false), OpenLocation);
        assert_eq!(keymap.resolve("z", true, false, false), Undo);
        assert_eq!(keymap.resolve("z", true, true, false), Redo);
        assert_eq!(keymap.resolve("u", true, true, false), ToggleUndoHistory);
        assert_eq!(keymap.resolve("t", true, false, false), NewTab);
        assert_eq!(keymap.resolve("t", true, true, false), RestoreClosedTab);
        assert_eq!(keymap.resolve("w", true, false, false), CloseTab);
        assert_eq!(keymap.resolve("tab", true, false, false), NextTab);
        assert_eq!(keymap.resolve("tab", true, true, false), PrevTab);
        assert_eq!(keymap.resolve("pageup", true, true, false), MoveTabLeft);
        assert_eq!(keymap.resolve("pagedown", true, true, false), MoveTabRight);
        assert_eq!(keymap.resolve("1", true, false, false), DetailsView);
        assert_eq!(keymap.resolve("2", true, false, false), IconsView);
        assert_eq!(keymap.resolve("r", true, false, false), Reload);
        assert_eq!(keymap.resolve("n", true, true, false), NewFolder);
        assert_eq!(keymap.resolve("c", true, false, false), Copy);
        assert_eq!(keymap.resolve("x", true, false, false), Cut);
        assert_eq!(keymap.resolve("v", true, false, false), Paste);
        assert_eq!(keymap.resolve("enter", true, false, false), RestoreSelected);
        assert_eq!(keymap.resolve("q", true, true, false), Quit);

        // Alt navigation.
        assert_eq!(keymap.resolve("left", false, false, true), GoBack);
        assert_eq!(keymap.resolve("right", false, false, true), GoForward);
        assert_eq!(keymap.resolve("up", false, false, true), GoParent);

        // The new binding and unknown keys.
        assert_eq!(keymap.resolve("p", true, false, false), FuzzyJump);
        assert_eq!(keymap.resolve("p", true, true, false), KeyAction::None);
        assert_eq!(keymap.resolve("x", false, false, false), KeyAction::None);
    }

    #[test]
    fn ctrl_comma_resolves_to_open_settings() {
        // `STATUS_SETTINGS_DISCARDED` tells the user to reopen settings with
        // Ctrl+,; the shipped keymap must actually bind that chord (J06).
        let keymap = KeyMap::default_keymap();
        assert_eq!(
            keymap.resolve(",", true, false, false),
            KeyAction::OpenSettings
        );
        // The hint promises the unshifted chord, and a bare comma stays a
        // no-op so ordinary text input is not hijacked.
        assert_eq!(keymap.resolve(",", true, true, false), KeyAction::None);
        assert_eq!(keymap.resolve(",", false, false, false), KeyAction::None);
    }

    #[test]
    fn context_menu_binding_leaves_reserved_and_other_keys_untouched() {
        // F1 / Escape stay literal dialog keys and Ctrl+, keeps OpenSettings.
        let keymap = KeyMap::default_keymap();
        assert_eq!(keymap.resolve("f1", false, false, false), KeyAction::None);
        assert_eq!(
            keymap.resolve("escape", false, false, false),
            KeyAction::None
        );
        assert_eq!(
            keymap.resolve(",", true, false, false),
            KeyAction::OpenSettings
        );
        // The new action is rebindable and moving it evicts only its own chords.
        let mut keymap = keymap;
        assert!(keymap.rebind(KeyAction::OpenContextMenu, "m", false, false, false));
        assert_eq!(
            keymap.resolve("m", false, false, false),
            KeyAction::OpenContextMenu
        );
        assert_eq!(keymap.resolve("f10", false, true, false), KeyAction::None);
        assert_eq!(keymap.resolve("menu", false, false, false), KeyAction::None);
        assert_eq!(
            keymap.resolve(",", true, false, false),
            KeyAction::OpenSettings
        );
    }

    #[test]
    fn rebind_and_from_settings_cannot_move_open_settings() {
        // L01: a live rebind must not evict the shipped Ctrl+, binding that the
        // static F1 help and STATUS_SETTINGS_DISCARDED recovery hint advertise.
        let mut keymap = KeyMap::default_keymap();
        assert!(!keymap.rebind(KeyAction::OpenSettings, "o", true, false, false));
        assert!(!keymap.rebind(KeyAction::OpenSettings, "o", true, true, false));
        assert_eq!(
            keymap
                .bindings
                .iter()
                .filter(|b| b.action == KeyAction::OpenSettings)
                .count(),
            1
        );
        assert_eq!(
            keymap.resolve(",", true, false, false),
            KeyAction::OpenSettings
        );
        assert_eq!(keymap.resolve("o", true, false, false), KeyAction::None);

        // Defense in depth: a persisted override injected without going through
        // Settings::validate is ignored by from_settings for the same reason.
        let settings = Settings {
            keymap: vec![("open_settings".to_string(), "ctrl+o".to_string())],
            ..Settings::default()
        };
        let restored = KeyMap::from_settings(&settings);
        assert_eq!(
            restored.resolve(",", true, false, false),
            KeyAction::OpenSettings
        );
        assert_eq!(restored.resolve("o", true, false, false), KeyAction::None);
    }

    #[test]
    fn default_keymap_has_no_ambiguous_duplicate_keystrokes() {
        let keymap = KeyMap::default_keymap();
        let mut seen = std::collections::HashSet::new();
        for binding in &keymap.bindings {
            let spec = (
                binding.key.as_str(),
                binding.ctrl,
                binding.alt,
                binding.shift,
            );
            assert!(
                seen.insert(spec),
                "duplicate keystroke in default keymap: {spec:?}"
            );
        }
    }

    #[test]
    fn keyboard_accessibility_actions_resolve_without_collisions() {
        let keymap = KeyMap::default_keymap();

        // U-07 / U-08 / context-menu copy-path keyboard paths.
        assert_eq!(
            keymap.resolve("l", true, true, false),
            KeyAction::FocusSidebar
        );
        // AK01: Ctrl+B is the free chord chosen for the narrow-viewport sidebar
        // toggle; it must not shadow any pre-existing shortcut.
        assert_eq!(
            keymap.resolve("b", true, false, false),
            KeyAction::ToggleSidebar
        );
        assert_eq!(
            keymap.resolve("b", true, true, false),
            KeyAction::None,
            "Ctrl+Shift+B stays unbound"
        );
        assert_eq!(
            keymap.resolve("space", true, false, false),
            KeyAction::ToggleSelection
        );
        assert_eq!(keymap.resolve("c", true, true, false), KeyAction::CopyPath);

        // The original shifted-off bindings keep their meaning.
        assert_eq!(
            keymap.resolve("l", true, false, false),
            KeyAction::OpenLocation
        );
        assert_eq!(
            keymap.resolve("space", false, false, false),
            KeyAction::OpenPreview
        );
        assert_eq!(keymap.resolve("c", true, false, false), KeyAction::Copy);

        // Ctrl bindings treat alt as a don't-care, so the new chords also
        // resolve with alt held; they must not steal a plain-Ctrl shortcut.
        assert_eq!(keymap.resolve("c", true, true, true), KeyAction::CopyPath);
        assert_eq!(keymap.resolve("c", true, false, true), KeyAction::Copy);
    }

    #[test]
    fn keymap_rebind_is_personal_and_reversible() {
        let mut keymap = KeyMap::default_keymap();
        assert!(keymap.rebind(KeyAction::FuzzyJump, "p", true, true, false));
        assert_eq!(keymap.resolve("p", true, true, false), KeyAction::FuzzyJump);
        assert_eq!(keymap.resolve("p", true, false, false), KeyAction::None);

        // Rebinding onto an occupied keystroke evicts the old owner so a
        // keystroke never resolves to two actions.
        assert!(keymap.rebind(KeyAction::FuzzyJump, "l", true, false, false));
        assert_eq!(
            keymap.resolve("l", true, false, false),
            KeyAction::FuzzyJump
        );
        assert_eq!(keymap.resolve("p", true, true, false), KeyAction::None);

        // Reserved dialog keys, the Ctrl+, settings shortcut (K01) and unmapped
        // actions are rejected. A rebind must not evict OpenSettings: the
        // STATUS_SETTINGS_DISCARDED recovery hint depends on it.
        assert!(!keymap.rebind(KeyAction::FuzzyJump, "escape", false, false, false));
        assert!(!keymap.rebind(KeyAction::FuzzyJump, ",", true, false, false));
        assert_eq!(
            keymap.resolve(",", true, false, false),
            KeyAction::OpenSettings,
            "Ctrl+, must survive a rejected rebind"
        );
        assert!(!keymap.rebind(KeyAction::None, "p", true, false, false));

        keymap.reset(KeyAction::FuzzyJump);
        assert_eq!(
            keymap.resolve("p", true, false, false),
            KeyAction::FuzzyJump
        );
        // A displaced binding stays unbound until that action is reset too.
        assert_eq!(keymap.resolve("l", true, false, false), KeyAction::None);
        keymap.reset(KeyAction::OpenLocation);
        assert_eq!(
            keymap.resolve("l", true, false, false),
            KeyAction::OpenLocation
        );
    }

    #[test]
    fn parse_chord_accepts_modifiers_in_any_order_and_rejects_garbage() {
        assert_eq!(
            parse_chord("ctrl+shift+p"),
            Some(("p".to_string(), true, Some(true), false))
        );
        assert_eq!(
            parse_chord("SHIFT+ALT+ctrl+PageUp"),
            Some(("pageup".to_string(), true, Some(true), true))
        );
        assert_eq!(
            parse_chord("f4"),
            Some(("f4".to_string(), false, None, false))
        );
        assert_eq!(
            parse_chord(" alt + t "),
            Some(("t".to_string(), false, None, true))
        );
        // L02: internal whitespace is trimmed per token, so the parser sees the
        // same key as the reserved-chord validator must.
        assert_eq!(
            parse_chord("ctrl + shift + p"),
            Some(("p".to_string(), true, Some(true), false))
        );
        assert_eq!(
            parse_chord(" ctrl + , "),
            Some((",".to_string(), true, None, false))
        );
        assert!(keymap_chord_reserved("ctrl + ,"));
        // A missing key, an empty token, or a modifier after the key is invalid.
        for bad in ["", "ctrl+", "+ctrl+p", "ctrl++p", "p+ctrl", "ctrl+shift+"] {
            assert_eq!(parse_chord(bad), None, "accepted {bad:?}");
        }
    }

    #[test]
    fn semicolon_is_rejected_so_keymap_entries_round_trip() {
        // Overrides are persisted as `action=chord;` and split on ';' when
        // loaded. A chord containing ';' would be written as `action=ctrl+;;`
        // and could never be parsed back, so both layers must reject it.
        for chord in [";", "ctrl+;", ";+p", "ctrl+;+p"] {
            assert_eq!(parse_chord(chord), None, "accepted chord {chord:?}");
            let input = format!("open_preview {chord}");
            assert_eq!(
                parse_keymap_input(&input),
                None,
                "accepted keymap input {input:?}"
            );
        }
        // A stray separator anywhere else in the command is invalid too.
        assert_eq!(parse_keymap_input("unbind open_preview;"), None);
        // Normal chords remain accepted.
        assert_eq!(
            parse_chord("ctrl+p"),
            Some(("p".to_string(), true, None, false))
        );
        assert!(parse_keymap_input("open_preview ctrl+p").is_some());
    }

    #[test]
    fn keymap_from_settings_applies_overrides_through_rebind() {
        let mut settings = Settings::default();
        settings.keymap.extend([
            ("open_preview".to_string(), "ctrl+shift+p".to_string()),
            ("fuzzy_jump".to_string(), "ctrl+shift+z".to_string()),
        ]);
        let keymap = KeyMap::from_settings(&settings);

        // A `snake_case` action name selects the matching enum variant, and a
        // modifier prefix in any order produces the expected keystroke.
        assert_eq!(
            keymap.resolve("p", true, true, false),
            KeyAction::OpenPreview
        );
        assert_eq!(keymap.resolve("z", true, true, false), KeyAction::FuzzyJump);
        // `rebind` moves the action: all of its old chords are released and an
        // existing owner of the new chord (Ctrl+Shift+Z / Redo) is evicted.
        assert_eq!(
            keymap.resolve("space", false, false, false),
            KeyAction::None
        );
        assert_eq!(keymap.resolve("f3", false, false, false), KeyAction::None);
        assert_eq!(keymap.resolve("p", true, false, false), KeyAction::None);
        assert_eq!(keymap.resolve("z", true, false, false), KeyAction::Undo);
        // Unrelated shortcuts stay untouched.
        assert_eq!(
            keymap.resolve("h", true, false, false),
            KeyAction::ToggleHidden
        );
    }

    #[test]
    fn keymap_from_settings_ignores_unknown_actions_and_bad_chords() {
        let mut settings = Settings::default();
        settings.keymap.extend([
            ("not_an_action".to_string(), "ctrl+z".to_string()),
            ("open_preview".to_string(), "ctrl+".to_string()),
            ("reload".to_string(), "escape".to_string()),
            ("quit".to_string(), "f1".to_string()),
        ]);
        let keymap = KeyMap::from_settings(&settings);
        assert_eq!(keymap.resolve("z", true, false, false), KeyAction::Undo);
        assert_eq!(
            keymap.resolve("space", false, false, false),
            KeyAction::OpenPreview
        );
        assert_eq!(keymap.resolve("f5", false, false, false), KeyAction::Reload);
        assert_eq!(keymap.resolve("q", true, false, false), KeyAction::Quit);
    }

    #[test]
    fn parse_keymap_input_accepts_action_and_chord() {
        let bound = |action: &str, chord: &str| {
            Some(KeymapInput::Bind {
                action: action.to_string(),
                chord: chord.to_string(),
            })
        };
        assert_eq!(
            parse_keymap_input("open_preview ctrl+shift+p"),
            bound("open_preview", "ctrl+shift+p")
        );
        // Modifier order is irrelevant and the stored chord is canonical.
        assert_eq!(
            parse_keymap_input("  fuzzy_jump   SHIFT+ALT+ctrl+PageUp  "),
            bound("fuzzy_jump", "shift+alt+ctrl+pageup")
        );
        assert_eq!(
            parse_keymap_input("open_terminal f4"),
            bound("open_terminal", "f4")
        );
    }

    #[test]
    fn parse_keymap_input_accepts_unbind_action() {
        let unbound = |action: &str| {
            Some(KeymapInput::Unbind {
                action: action.to_string(),
            })
        };
        assert_eq!(
            parse_keymap_input("unbind open_preview"),
            unbound("open_preview")
        );
        assert_eq!(
            parse_keymap_input("  unbind   fuzzy_jump \n"),
            unbound("fuzzy_jump")
        );
        // `none` is a serde name, not a bindable action: it must not become an
        // unbind target, and a chord is never accepted for the unbind form.
        assert_eq!(parse_keymap_input("unbind none"), None);
        assert_eq!(parse_keymap_input("unbind unknown_action"), None);
        assert_eq!(parse_keymap_input("unbind open_preview ctrl+p"), None);
        assert_eq!(parse_keymap_input("unbind"), None);
    }

    #[test]
    fn remove_keymap_override_drops_only_the_named_action() {
        let mut overrides = vec![
            ("open_preview".to_string(), "space".to_string()),
            ("reload".to_string(), "f5".to_string()),
            ("open_preview".to_string(), "ctrl+p".to_string()),
        ];
        assert!(remove_keymap_override(&mut overrides, "open_preview"));
        assert_eq!(overrides, vec![("reload".to_string(), "f5".to_string())]);
        // A second attempt is a no-op and reports that nothing was removed.
        assert!(!remove_keymap_override(&mut overrides, "open_preview"));
        assert!(!remove_keymap_override(&mut overrides, "quit"));
        assert_eq!(overrides.len(), 1);

        // Removing an override restores the default through `from_settings`.
        let settings = Settings {
            keymap: overrides,
            ..Settings::default()
        };
        let keymap = KeyMap::from_settings(&settings);
        assert_eq!(keymap.resolve("f5", false, false, false), KeyAction::Reload);
    }

    #[test]
    fn parse_keymap_input_rejects_unknown_and_unbindable_actions() {
        for input in [
            "not_an_action ctrl+p",
            "OPEN_PREVIEW ctrl+p",
            "none ctrl+p",
            "edit_keymap",
        ] {
            assert_eq!(parse_keymap_input(input), None, "accepted {input:?}");
        }
        // `edit_keymap` is a real serde name, so it parses when a chord follows.
        assert!(parse_keymap_input("edit_keymap ctrl+k").is_some());
    }

    #[test]
    fn parse_keymap_input_rejects_invalid_chords() {
        for input in [
            "open_preview ctrl+",
            "open_preview +p",
            "open_preview p+ctrl",
            "open_preview ctrl+ctrl+p",
        ] {
            assert_eq!(parse_keymap_input(input), None, "accepted {input:?}");
        }
    }

    #[test]
    fn parse_keymap_input_rejects_reserved_keys() {
        // K01: Ctrl+, backs the STATUS_SETTINGS_DISCARDED recovery hint, so a
        // keymap override must not be able to claim it.
        for chord in ["escape", "f1", "ctrl+f1", "shift+ESCAPE", ",", "ctrl+,"] {
            assert!(keymap_chord_reserved(chord), "not reserved: {chord}");
            let input = format!("open_preview {chord}");
            assert_eq!(parse_keymap_input(&input), None, "accepted {input:?}");
        }
    }

    #[test]
    fn parse_keymap_input_rejects_reserved_open_settings_action() {
        // L01: the keymap dialog (and the Settings overlay, which shares this
        // parser) must not be able to move or unbind Ctrl+,. Both forms are
        // rejected before any persisted override is touched.
        for input in [
            "open_settings ctrl+o",
            "open_settings shift+ctrl+o",
            "unbind open_settings",
            "  unbind   open_settings \n",
        ] {
            assert_eq!(parse_keymap_input(input), None, "accepted {input:?}");
        }
        // Other actions still parse, and the reservation is action-specific.
        assert!(parse_keymap_input("open_preview ctrl+o").is_some());
        assert!(parse_keymap_input("unbind open_preview").is_some());
    }

    #[test]
    fn keymap_chord_reserved_matches_only_the_last_segment() {
        // `f10` / `f12` merely contain the substring "f1" and must remain
        // bindable, matching `settings::sane_keymap_entry`.
        for chord in ["f10", "ctrl+f10", "f11", "f12", "ctrl+f12"] {
            assert!(!keymap_chord_reserved(chord), "rejected {chord}");
            let input = format!("open_preview {chord}");
            assert!(parse_keymap_input(&input).is_some(), "rejected {input:?}");
        }
        for chord in ["f1", "ctrl+f1", "escape", "alt+escape"] {
            assert!(keymap_chord_reserved(chord), "not reserved: {chord}");
        }
    }

    #[test]
    fn parse_keymap_input_whitespace_rules() {
        assert_eq!(
            parse_keymap_input("\t open_preview \t ctrl+shift+p \n"),
            Some(KeymapInput::Bind {
                action: "open_preview".to_string(),
                chord: "ctrl+shift+p".to_string(),
            })
        );
        // Exactly two whitespace-separated fields are required: no missing
        // chord, no extra action words, no empty input.
        for input in [
            "",
            "   ",
            "open_preview",
            "open preview ctrl+p",
            "open_preview ctrl+p extra",
        ] {
            assert_eq!(parse_keymap_input(input), None, "accepted {input:?}");
        }
    }

    #[test]
    fn upsert_keymap_override_evicts_other_action_on_same_chord() {
        let mut overrides = vec![
            ("open_preview".to_string(), "alt+p".to_string()),
            ("other".to_string(), "f5".to_string()),
        ];
        assert!(upsert_keymap_override(
            &mut overrides,
            "open_terminal",
            "alt+p"
        ));
        assert!(
            overrides.contains(&("open_terminal".to_string(), "alt+p".to_string())),
            "the new binding must be present"
        );
        assert!(
            !overrides.contains(&("open_preview".to_string(), "alt+p".to_string())),
            "the previous owner of the chord must be evicted"
        );
        assert_eq!(overrides.len(), 2, "unrelated bindings are preserved");
    }

    #[test]
    fn upsert_keymap_override_dedupes_ctrl_chord_alt_variant() {
        // S06: 文字列の正規化だけでは `ctrl+p` と `ctrl+alt+p` は別扱いになるが、
        // `binding_matches` は Ctrl バインドの `alt` を無視するのでdispatch 上は
        // 同じキー。保存済みオーバーライドも同じ規則で排除しなければ、ファイルに
        // 2 件残るのに再読み込み後は後勝ちの 1 件しか効かない。
        assert!(chords_collide("ctrl+p", "ctrl+alt+p"));
        assert!(chords_collide("ctrl+alt+p", "ctrl+p"));
        // shift は runtime と同じく区別する（from_settings は省略時 false）。
        assert!(!chords_collide("ctrl+p", "ctrl+shift+p"));
        assert!(chords_collide("shift+ctrl+p", "ctrl+shift+p"));

        let mut overrides = vec![("fuzzy_jump".to_string(), "ctrl+p".to_string())];
        assert!(upsert_keymap_override(
            &mut overrides,
            "open_preview",
            "ctrl+alt+p"
        ));
        assert_eq!(
            overrides,
            vec![("open_preview".to_string(), "ctrl+alt+p".to_string())],
            "the alt variant must evict the plain Ctrl binding"
        );

        // 残った 1 件から組み立てた live keymap も同じ解決結果になる。
        let settings = Settings {
            keymap: overrides.clone(),
            ..Settings::default()
        };
        let keymap = KeyMap::from_settings(&settings);
        for alt in [false, true] {
            assert_eq!(
                keymap.resolve("p", true, false, alt),
                KeyAction::OpenPreview,
                "alt={alt} must resolve to the sole persisted owner"
            );
        }

        // 逆の挿入順でも 1 件だけ生存し、保存される綴りは後勝ちのものになる。
        let mut reversed = vec![("fuzzy_jump".to_string(), "ctrl+alt+p".to_string())];
        assert!(upsert_keymap_override(
            &mut reversed,
            "open_preview",
            "ctrl+p"
        ));
        assert_eq!(
            reversed,
            vec![("open_preview".to_string(), "ctrl+p".to_string())]
        );
    }

    #[test]
    fn validated_settings_load_one_owner_for_ctrl_alt_variant() {
        // T01 / S06 load-time path: `Settings::validate` must collapse the two
        // spellings before `KeyMap::from_settings` sees them. Otherwise the
        // file claims two owners while `rebind`'s `binding_matches` eviction
        // keeps only the later one at runtime.
        let mut settings = Settings {
            keymap: vec![
                ("fuzzy_jump".to_string(), "ctrl+p".to_string()),
                ("open_preview".to_string(), "ctrl+alt+p".to_string()),
            ],
            ..Settings::default()
        };
        settings.validate();
        assert_eq!(
            settings.keymap,
            vec![("fuzzy_jump".to_string(), "ctrl+p".to_string())],
            "the Alt variant must be dropped while loading settings"
        );
        let keymap = KeyMap::from_settings(&settings);
        for alt in [false, true] {
            assert_eq!(
                keymap.resolve("p", true, false, alt),
                KeyAction::FuzzyJump,
                "alt={alt}: the surviving entry must own both spellings"
            );
        }
    }

    #[test]
    fn chords_collide_falls_back_to_the_canonical_form_for_bad_spellings() {
        // T11: an unparseable spelling has no modifier semantics, so the
        // fallback compares canonical (trimmed, lowercased) forms. Keep the
        // comparison symmetric and make sure a valid chord never collides
        // with an unrelated fallback.
        assert!(chords_collide(" CTRL+ ", "ctrl+"));
        assert!(chords_collide("ctrl+", " CTRL+ "));
        assert!(!chords_collide("ctrl+p", "p+ctrl"));
        assert!(!chords_collide("p+ctrl", "ctrl+p"));
    }

    #[test]
    fn canonical_chord_normalizes_modifier_order_and_upsert_evicts_across_spellings() {
        // Already-canonical persisted spellings must stay byte-identical.
        assert_eq!(canonical_chord("ctrl+shift+p"), "ctrl+shift+p");
        assert_eq!(canonical_chord("ctrl+p"), "ctrl+p");
        assert_eq!(canonical_chord("alt+k"), "alt+k");
        assert_eq!(canonical_chord("f4"), "f4");
        // Modifier order and case are irrelevant, key is lowercased.
        assert_eq!(canonical_chord("shift+ctrl+p"), "ctrl+shift+p");
        assert_eq!(
            canonical_chord("SHIFT+Ctrl+P"),
            canonical_chord("ctrl+shift+p")
        );

        // A non-canonical spelling of the same chord evicts the stored entry.
        let mut overrides = vec![("other".to_string(), "shift+ctrl+p".to_string())];
        assert!(upsert_keymap_override(
            &mut overrides,
            "open_preview",
            "ctrl+shift+p"
        ));
        assert_eq!(
            overrides,
            vec![("open_preview".to_string(), "ctrl+shift+p".to_string())],
            "the previous owner of the same chord must be evicted"
        );

        // Conversely, a newly added non-canonical spelling replaces a
        // canonical entry and is itself stored canonically.
        let mut overrides = vec![("open_preview".to_string(), "ctrl+shift+p".to_string())];
        assert!(upsert_keymap_override(
            &mut overrides,
            "other",
            "shift+ctrl+p"
        ));
        assert_eq!(
            overrides,
            vec![("other".to_string(), "ctrl+shift+p".to_string())]
        );
    }

    #[test]
    fn unparseable_chords_use_the_trimmed_lowercased_fallback() {
        // `parse_chord` は空トークン（末尾の `+`）とキー後の修飾子を拒否する。
        // その場合 `canonical_chord` は trim + 小文字化した入力を正規形とする。
        assert_eq!(canonical_chord("ctrl+"), "ctrl+");
        assert_eq!(canonical_chord(" p+ctrl "), "p+ctrl");

        // 両方が unparseable なら正規形の一致で衝突と判定される。
        assert!(chords_collide("ctrl+", "ctrl+"));
        // 片方だけ unparseable なら、もう片方の正規形と一致しない限り衝突しない。
        assert!(!chords_collide("ctrl+", "ctrl+p"));
    }

    // N06: the Alt+K success notice, the persisted override and the F1 help
    // line must all show the same canonical chord, whatever spelling was typed.
    #[test]
    fn upsert_keymap_override_dedupes_by_action_and_caps_count() {
        let mut overrides = vec![
            ("open_preview".to_string(), "space".to_string()),
            ("reload".to_string(), "f5".to_string()),
        ];
        assert!(upsert_keymap_override(
            &mut overrides,
            "open_preview",
            "ctrl+shift+p"
        ));
        assert_eq!(
            overrides,
            vec![
                ("open_preview".to_string(), "ctrl+shift+p".to_string()),
                ("reload".to_string(), "f5".to_string()),
            ]
        );

        // A full list accepts replacement of an existing action but no new one.
        let mut full: Vec<(String, String)> = (0..MAX_KEYMAP_OVERRIDES)
            .map(|index| (format!("action-{index}"), "f4".to_string()))
            .collect();
        assert!(!upsert_keymap_override(&mut full, "open_preview", "ctrl+p"));
        assert!(upsert_keymap_override(&mut full, "action-0", "ctrl+p"));
        assert_eq!(full.len(), MAX_KEYMAP_OVERRIDES);
        assert_eq!(full[0].1, "ctrl+p");
    }

    #[test]
    fn upsert_keymap_override_at_cap_with_colliding_chord_keeps_vec_unchanged() {
        // AW01: a rejected bind must not mutate the persisted overrides. The
        // capacity check runs before chord eviction, so the collision that
        // would otherwise free a slot cannot destroy the incumbent entry.
        let mut full: Vec<(String, String)> = (0..MAX_KEYMAP_OVERRIDES)
            .map(|index| (format!("action-{index}"), format!("chord-{index}")))
            .collect();
        full[0].1 = "ctrl+p".to_string();
        let before = full.clone();
        assert!(!upsert_keymap_override(
            &mut full,
            "open_preview",
            "ctrl+alt+p"
        ));
        assert_eq!(full, before, "a full list must be byte-for-byte unchanged");
        assert_eq!(full.len(), MAX_KEYMAP_OVERRIDES);

        // A bind for an action already stored still succeeds at capacity.
        assert!(upsert_keymap_override(&mut full, "action-0", "ctrl+alt+p"));
        assert_eq!(full.len(), MAX_KEYMAP_OVERRIDES);
        assert_eq!(full[0].1, "ctrl+alt+p");
    }

    #[test]
    fn edit_keymap_shortcut_does_not_collide_with_ctrl_k() {
        let mut keymap = KeyMap::default_keymap();
        assert_eq!(keymap.resolve("k", false, false, false), KeyAction::None);
        assert_eq!(
            keymap.resolve("k", false, false, true),
            KeyAction::EditKeymap
        );
        assert_eq!(keymap.resolve("k", true, false, false), KeyAction::None);

        // Even after a user adds Ctrl+K, Alt+K stays distinct: `Ctrl` bindings
        // ignore `alt`, so Ctrl+Alt+K would follow Ctrl+K instead.
        assert!(keymap.rebind(KeyAction::Reload, "k", true, false, false));
        assert_eq!(keymap.resolve("k", true, false, false), KeyAction::Reload);
        assert_eq!(
            keymap.resolve("k", false, false, true),
            KeyAction::EditKeymap
        );
        assert_eq!(keymap.resolve("k", true, false, true), KeyAction::Reload);
    }

    #[test]
    fn alt_t_terminal_command_shortcut_does_not_collide_with_ctrl_t() {
        let keymap = KeyMap::default_keymap();
        // Alt+T is the chosen shortcut for the terminal-command dialog.
        assert_eq!(
            keymap.resolve("t", false, false, true),
            KeyAction::EditTerminalCommand
        );
        // Plain "t" stays a no-op as before.
        assert_eq!(keymap.resolve("t", false, false, false), KeyAction::None);
        // Existing Ctrl+T / Ctrl+Shift+T are unchanged. Ctrl+Alt+T still
        // resolves to NewTab because `binding_matches` ignores `alt` for Ctrl
        // bindings -- the reason Alt+T was chosen instead.
        assert_eq!(keymap.resolve("t", true, false, false), KeyAction::NewTab);
        assert_eq!(
            keymap.resolve("t", true, true, false),
            KeyAction::RestoreClosedTab
        );
        assert_eq!(keymap.resolve("t", true, false, true), KeyAction::NewTab);
    }

    #[test]
    fn alt_shift_t_toggles_theme_without_stealing_alt_t() {
        let keymap = KeyMap::default_keymap();
        // Alt+Shift+T is the new theme cycle; it precedes the Alt+T wildcard
        // binding so plain Alt+T (and the Ctrl variants) still work.
        assert_eq!(
            keymap.resolve("t", false, true, true),
            KeyAction::ToggleTheme
        );
        assert_eq!(
            keymap.resolve("t", false, false, true),
            KeyAction::EditTerminalCommand
        );
        assert_eq!(keymap.resolve("t", true, false, false), KeyAction::NewTab);
        assert_eq!(
            keymap.resolve("t", true, true, false),
            KeyAction::RestoreClosedTab
        );
        // Ctrl+Alt+T remains NewTab: `binding_matches` ignores alt for Ctrl.
        assert_eq!(keymap.resolve("t", true, false, true), KeyAction::NewTab);
    }
}
