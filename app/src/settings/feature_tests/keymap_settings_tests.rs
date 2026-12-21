// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::{
    canonical_chord_key, is_reserved_action, is_reserved_chord, sane_keymap_entry, Settings,
    MAX_CHORD_BYTES, MAX_KEYMAP_OVERRIDES,
};
use std::fs;
use std::path::PathBuf;

fn setup(tag: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("gpui-fe-keymap-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    (dir.clone(), dir.join("settings.json"))
}

#[test]
fn keymap_defaults_empty_and_roundtrips_through_settings_json() {
    let (dir, path) = setup("roundtrip");
    fs::write(&path, br#"{"version":1}"#).unwrap();
    let loaded = Settings::load_from(&path);
    assert!(
        loaded.keymap.is_empty(),
        "an old file has no keymap overrides"
    );

    let mut settings = Settings::default();
    settings
        .keymap
        .push(("open_preview".to_string(), "ctrl+shift+p".to_string()));
    settings.save_to(&path).unwrap();
    let reloaded = Settings::load_from(&path);
    assert_eq!(reloaded.keymap, settings.keymap);
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(value["keymap"][0][0].as_str(), Some("open_preview"));
    assert_eq!(value["keymap"][0][1].as_str(), Some("ctrl+shift+p"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn keymap_validation_drops_invalid_and_duplicate_entries() {
    let mut settings = Settings::default();
    let overlong = "x".repeat(MAX_CHORD_BYTES + 1);
    settings.keymap = vec![
        (
            "  open_preview  ".to_string(),
            "  ctrl+shift+p  ".to_string(),
        ),
        (String::new(), "ctrl+p".to_string()),
        ("blank_chord".to_string(), "   ".to_string()),
        ("nul_action\0".to_string(), "ctrl+p".to_string()),
        ("nul_chord".to_string(), "ctrl+\0p".to_string()),
        (overlong.clone(), "ctrl+p".to_string()),
        ("overlong".to_string(), format!("ctrl+{overlong}")),
        ("escape_key".to_string(), "escape".to_string()),
        ("f1_key".to_string(), "CTRL+F1".to_string()),
        ("open_preview".to_string(), "ctrl+o".to_string()),
        ("unknown_action".to_string(), "ctrl+y".to_string()),
    ];
    settings.validate();
    assert_eq!(
        settings.keymap,
        vec![
            ("open_preview".to_string(), "ctrl+shift+p".to_string()),
            ("unknown_action".to_string(), "ctrl+y".to_string()),
        ]
    );
}

#[test]
fn keymap_validation_keeps_first_entry_per_chord() {
    let mut settings = Settings {
        keymap: vec![
            ("a".to_string(), "ctrl+p".to_string()),
            ("b".to_string(), "ctrl+p".to_string()),
            ("c".to_string(), "ctrl+shift+p".to_string()),
        ],
        ..Settings::default()
    };
    settings.validate();
    assert_eq!(
        settings.keymap,
        vec![
            ("a".to_string(), "ctrl+p".to_string()),
            ("c".to_string(), "ctrl+shift+p".to_string()),
        ],
        "the first action bound to a chord must win"
    );

    // A rejected duplicate action must not reserve its chord: a later
    // action can still legitimately claim that chord.
    let mut settings = Settings {
        keymap: vec![
            ("a".to_string(), "ctrl+p".to_string()),
            ("a".to_string(), "ctrl+shift+p".to_string()),
            ("b".to_string(), "ctrl+shift+p".to_string()),
        ],
        ..Settings::default()
    };
    settings.validate();
    assert_eq!(
        settings.keymap,
        vec![
            ("a".to_string(), "ctrl+p".to_string()),
            ("b".to_string(), "ctrl+shift+p".to_string()),
        ],
        "the duplicate chord of a rejected action must stay available"
    );
}

#[test]
fn keymap_validation_does_not_reserve_action_when_chord_is_duplicate() {
    let mut settings = Settings {
        keymap: vec![
            ("a".to_string(), "ctrl+p".to_string()),
            ("b".to_string(), "ctrl+p".to_string()),
            ("b".to_string(), "ctrl+o".to_string()),
        ],
        ..Settings::default()
    };
    settings.validate();
    assert_eq!(
        settings.keymap,
        vec![
            ("a".to_string(), "ctrl+p".to_string()),
            ("b".to_string(), "ctrl+o".to_string()),
        ],
        "a duplicate chord must not reserve its action for later entries"
    );
}

#[test]
fn keymap_validation_deduplicates_equivalent_chord_spellings() {
    // M02: parse_chord は修飾子順と大小文字を無視するため、
    // "ctrl+shift+p" / "shift+ctrl+p" / "CTRL+SHIFT+P" は同じキー。
    let mut settings = Settings {
        keymap: vec![
            ("first".to_string(), "ctrl+shift+p".to_string()),
            ("second".to_string(), "shift+ctrl+p".to_string()),
            ("third".to_string(), "CTRL+SHIFT+P".to_string()),
            ("other".to_string(), "alt+shift+k".to_string()),
            ("other_canonical".to_string(), "shift+alt+K".to_string()),
        ],
        ..Settings::default()
    };
    settings.validate();
    assert_eq!(
        settings.keymap,
        vec![
            ("first".to_string(), "ctrl+shift+p".to_string()),
            ("other".to_string(), "alt+shift+k".to_string()),
        ],
        "equivalent chord spellings must collapse to the first entry"
    );
}

#[test]
fn canonical_chord_key_ignores_alt_for_ctrl_bindings() {
    // T01: dispatch (`KeyMap::binding_matches`) treats Alt as a don't-care
    // for Ctrl chords, so the dedupe key must do the same.
    assert_eq!(
        canonical_chord_key("ctrl+alt+p"),
        canonical_chord_key("ctrl+p")
    );
    assert_eq!(
        canonical_chord_key("ctrl+shift+alt+p"),
        canonical_chord_key("ctrl+shift+p")
    );
    assert_eq!(
        canonical_chord_key("alt+ctrl+p"),
        canonical_chord_key("ctrl+p")
    );
    // An explicit shift still selects a different keystroke.
    assert_ne!(
        canonical_chord_key("ctrl+p"),
        canonical_chord_key("ctrl+shift+p")
    );
    // Without Ctrl, Alt remains significant (Alt+Left must stay working).
    assert_ne!(canonical_chord_key("alt+p"), canonical_chord_key("p"));
}

#[test]
fn keymap_validation_collapses_ctrl_alt_variant_of_the_same_chord() {
    // T01 / S06: the load-time path must dedupe `ctrl+p` and `ctrl+alt+p`
    // into one persisted entry, just like the dialog's upsert path does.
    let mut settings = Settings {
        keymap: vec![
            ("fuzzy_jump".to_string(), "ctrl+p".to_string()),
            ("open_preview".to_string(), "ctrl+alt+p".to_string()),
            ("other".to_string(), "ctrl+shift+p".to_string()),
            ("shift_alt".to_string(), "CTRL+ALT+SHIFT+P".to_string()),
        ],
        ..Settings::default()
    };
    settings.validate();
    assert_eq!(
        settings.keymap,
        vec![
            ("fuzzy_jump".to_string(), "ctrl+p".to_string()),
            ("other".to_string(), "ctrl+shift+p".to_string()),
        ],
        "the Alt variant must collapse; explicit Shift stays distinct"
    );
}

#[test]
fn keymap_validation_keeps_canonical_chord_key_fallbacks() {
    // N16: chords with a modifier after the key or with no key at all pass
    // the token sanity gate (no empty or repeated token) but fall back to
    // the trimmed lowercase string as their dedupe key. They must be kept
    // verbatim, and must not collapse into a normal chord such as ctrl+p.
    let mut settings = Settings {
        keymap: vec![
            ("normal".to_string(), "ctrl+p".to_string()),
            ("after_key".to_string(), "p+ctrl".to_string()),
            ("no_key".to_string(), "ctrl+alt".to_string()),
            ("upper".to_string(), " SHIFT+CTRL+Z ".to_string()),
            ("fallback_twice".to_string(), "p+ctrl".to_string()),
        ],
        ..Settings::default()
    };
    settings.validate();
    assert_eq!(
        settings.keymap,
        vec![
            ("normal".to_string(), "ctrl+p".to_string()),
            ("after_key".to_string(), "p+ctrl".to_string()),
            ("no_key".to_string(), "ctrl+alt".to_string()),
            ("upper".to_string(), "SHIFT+CTRL+Z".to_string()),
        ],
        "fallback keys stay verbatim; only an identical fallback dedupes"
    );
}

#[test]
fn canonical_chord_key_falls_back_for_empty_tokens() {
    // N16: the empty-token fallback is unreachable through validate() —
    // sane_keymap_entry rejects such chords first — so cover it directly.
    for chord in ["", "ctrl+", "+p", "ctrl++p"] {
        assert_eq!(
            canonical_chord_key(chord),
            chord.trim().to_ascii_lowercase(),
            "fallback key must be retained: {chord:?}"
        );
    }
}

#[test]
fn sane_keymap_entry_rejects_malformed_chord_tokens() {
    // M03: ダイアログが拒否するタイポを永続化しない。キー名そのものの
    // 検証は parse_chord に任せ、空トークンと重複トークンだけを弾く。
    for chord in [
        "ctrl+ctrl+p",
        "ctrl++p",
        "ctrl+p+p",
        "SHIFT+shift+p",
        "+ctrl+p",
    ] {
        assert!(
            sane_keymap_entry("some_action", chord).is_none(),
            "malformed chord must be rejected: {chord}"
        );
    }
    for chord in ["ctrl+p", "f4", "alt+shift+k", "ctrl + p"] {
        assert!(
            sane_keymap_entry("some_action", chord).is_some(),
            "valid chord must be kept: {chord}"
        );
    }

    let mut settings = Settings {
        keymap: vec![
            ("good".to_string(), "ctrl+p".to_string()),
            ("dup".to_string(), "ctrl+ctrl+p".to_string()),
            ("empty".to_string(), "ctrl++p".to_string()),
        ],
        ..Settings::default()
    };
    settings.validate();
    assert_eq!(
        settings.keymap,
        vec![("good".to_string(), "ctrl+p".to_string())]
    );
}

#[test]
fn is_reserved_chord_matches_only_the_final_key_segment() {
    for chord in ["f1", "escape", "ctrl+f1", "alt+escape", ",", "ctrl+,"] {
        assert!(is_reserved_chord(chord), "reserved: {chord}");
    }
    // Case-insensitive, like the chord parser in main.rs.
    assert!(is_reserved_chord("CTRL+F1"));
    assert!(is_reserved_chord("Escape"));
    // L02: `parse_chord` trims each `+`-separated token, so whitespace
    // around the final key must not smuggle a reserved chord past validation.
    for chord in [
        "ctrl + ,",
        " ctrl + , ",
        "ctrl+ ,",
        "CTRL + F1",
        "alt + escape",
    ] {
        assert!(
            is_reserved_chord(chord),
            "reserved with whitespace: {chord}"
        );
    }
    // `f10` / `f12` contain the substring "f1" but are ordinary keys.
    for chord in ["f10", "ctrl+f12", "shift+f19", "ctrl+p", ""] {
        assert!(!is_reserved_chord(chord), "not reserved: {chord}");
    }
}

#[test]
fn is_reserved_action_protects_the_settings_shortcut_hint() {
    for action in ["open_settings", " open_settings ", "OPEN_SETTINGS"] {
        assert!(is_reserved_action(action), "reserved: {action}");
    }
    for action in ["open_preview", "settings", "open_settings_extra", ""] {
        assert!(!is_reserved_action(action), "not reserved: {action}");
    }
}

#[test]
fn sane_keymap_entry_allows_high_function_keys_and_rejects_reserved_keys() {
    for chord in ["f10", "ctrl+f12", "shift+f19"] {
        assert!(
            sane_keymap_entry("act", chord).is_some(),
            "{chord} should be accepted"
        );
    }
    // K01: Ctrl+, is the shipped OpenSettings shortcut; a persisted rebind
    // must not be able to evict it. L02: internal whitespace is normalised
    // by `parse_chord` before the live rebind, so reject it here too.
    for chord in [
        "f1",
        "ctrl+f1",
        "escape",
        "alt+escape",
        ",",
        "ctrl+,",
        "ctrl + ,",
        " ctrl + , ",
    ] {
        assert!(
            sane_keymap_entry("open_preview", chord).is_none(),
            "{chord} should be rejected"
        );
    }
    // L01: the action itself is reserved, so even an ordinary chord cannot
    // move Ctrl+, away from OpenSettings.
    for action in ["open_settings", " open_settings ", "OPEN_SETTINGS"] {
        assert!(
            sane_keymap_entry(action, "ctrl+o").is_none(),
            "{action} should be rejected"
        );
    }
}

#[test]
fn keymap_validation_drops_reserved_action_overrides_from_settings_json() {
    let (dir, path) = setup("reserved-action");
    fs::write(
            &path,
            br#"{"version":1,"keymap":[["open_settings","ctrl+o"],["open_preview","ctrl + ,"],["quit","ctrl+q"]]}"#,
        )
        .unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(
        loaded.keymap,
        vec![("quit".to_string(), "ctrl+q".to_string())],
        "neither the reserved action nor the spaced reserved chord may persist"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn keymap_validation_keeps_all_valid_overrides_over_cap() {
    // BB18: loading mirrors the tabs/recent_dirs rule — warn_over_cap,
    // never truncate. Dropping the tail here would silently destroy those
    // bindings on the next save (AV02); the runtime cap only blocks adding
    // new overrides.
    let over_cap = MAX_KEYMAP_OVERRIDES + 12;
    let mut settings = Settings {
        keymap: (0..over_cap)
            .map(|index| (format!("action-{index}"), format!("ctrl+{index}")))
            .collect(),
        ..Settings::default()
    };
    settings.validate();
    assert_eq!(settings.keymap.len(), over_cap);
    assert_eq!(settings.keymap[0].0, "action-0");
    assert_eq!(
        settings.keymap[over_cap - 1].0,
        format!("action-{}", over_cap - 1)
    );
}
