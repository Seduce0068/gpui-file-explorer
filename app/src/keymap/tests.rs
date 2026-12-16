// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests for `crate::keymap`.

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
