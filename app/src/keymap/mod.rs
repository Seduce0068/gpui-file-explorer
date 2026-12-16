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
mod tests;
