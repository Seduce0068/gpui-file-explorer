// SPDX-License-Identifier: AGPL-3.0-or-later
use super::super::{
    default_terminal_command, sane_terminal_command, Settings, MAX_TERMINAL_COMMAND_BYTES,
    SCHEMA_VERSION,
};
use std::fs;
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("gpui-fe-terminal-{tag}-{}", std::process::id()))
}

fn setup(tag: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(tag);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    (dir, path)
}

#[test]
fn default_is_linux_specific_and_shared_with_serde() {
    let default = default_terminal_command();
    if cfg!(target_os = "linux") {
        assert_eq!(default, "konsole");
        assert!(sane_terminal_command(&default));
    } else {
        assert!(default.is_empty(), "unsupported platforms start disabled");
    }
    assert_eq!(Settings::default().terminal_command, default);
}

#[test]
fn empty_command_disables_and_survives_a_roundtrip() {
    let (dir, path) = setup("disabled");
    let mut settings = Settings::default();
    assert!(settings.set_terminal_command("   "));
    assert!(settings.terminal_command.is_empty());
    assert!(settings.terminal_command_argv().is_none());

    settings.save_to(&path).unwrap();
    let loaded = Settings::load_from(&path);
    assert!(loaded.terminal_command.is_empty());
    assert!(loaded.terminal_command_argv().is_none());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn command_roundtrips_and_splits_into_argv_without_a_shell() {
    let (dir, path) = setup("argv");
    let mut settings = Settings::default();
    assert!(settings.set_terminal_command("  konsole --title build  "));
    assert_eq!(settings.terminal_command, "konsole --title build");
    assert_eq!(
        settings.terminal_command_argv(),
        Some(vec![
            "konsole".to_string(),
            "--title".to_string(),
            "build".to_string(),
        ])
    );

    settings.save_to(&path).unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded.terminal_command, "konsole --title build");
    assert_eq!(
        loaded.terminal_command_argv(),
        settings.terminal_command_argv()
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn invalid_commands_are_refused_by_setter_and_disabled_on_load() {
    let mut settings = Settings::default();
    let oversized = "x".repeat(MAX_TERMINAL_COMMAND_BYTES + 1);
    assert!(!settings.set_terminal_command(&oversized));
    assert!(!settings.set_terminal_command("konsole\0--title x"));
    assert!(!settings.set_terminal_command("konsole\nsh"));
    assert_eq!(settings.terminal_command, default_terminal_command());

    let (dir, path) = setup("invalid-load");
    for raw in [
        "bad\0cmd".to_string(),
        oversized,
        "   ".to_string(),
        "konsole\ttab".to_string(),
    ] {
        let json = serde_json::json!({ "version": 1, "terminal_command": raw });
        fs::write(&path, json.to_string()).unwrap();
        let loaded = Settings::load_from(&path);
        assert!(loaded.terminal_command.is_empty(), "accepted {raw:?}");
        assert!(loaded.terminal_command_argv().is_none());
        assert!(!loaded.read_only, "a bad field must not back up the file");
        assert!(path.exists());
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn legacy_file_without_the_field_uses_the_portable_unset_value() {
    let (dir, path) = setup("legacy");
    fs::write(&path, br#"{"version":1,"show_hidden":true,"view":"icons"}"#).unwrap();
    let loaded = Settings::load_from(&path);
    assert_eq!(loaded.version, SCHEMA_VERSION);
    // A missing key loads as the portable empty "unset" value: no
    // OS-specific command is invented in memory or carried into the next
    // saved file. The platform default still exists in
    // Settings::default() for the dialog's prefill.
    assert!(loaded.terminal_command.is_empty());
    assert!(loaded.terminal_command_argv().is_none());
    assert_eq!(
        Settings::default().terminal_command,
        default_terminal_command()
    );
    assert!(!loaded.read_only);
    assert!(loaded.show_hidden);

    // Saving materializes the field with the portable empty value. The
    // settings dialog still previews the platform default when it is empty.
    let saved = dir.join("saved.json");
    loaded.save_to(&saved).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&saved).unwrap()).unwrap();
    assert_eq!(value["terminal_command"].as_str(), Some(""));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn explicit_platform_default_is_preserved_and_survives_a_roundtrip() {
    let (dir, path) = setup("explicit-default");
    let default = default_terminal_command();

    // An explicitly configured value equal to the platform default is a
    // real user choice: it must survive both validate() and save_to().
    fs::write(
        &path,
        serde_json::json!({"version": 1, "terminal_command": default}).to_string(),
    )
    .unwrap();
    let loaded = Settings::load_from(&path);
    if cfg!(target_os = "linux") {
        assert_eq!(loaded.terminal_command, default);
        assert_eq!(loaded.terminal_command_argv(), Some(vec![default.clone()]));
    } else {
        // On unsupported platforms the default is empty by definition.
        assert!(loaded.terminal_command.is_empty());
    }
    assert!(!loaded.read_only);
    assert!(path.exists());

    let saved = dir.join("saved.json");
    loaded.save_to(&saved).unwrap();
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&saved).unwrap()).unwrap();
    assert_eq!(value["terminal_command"].as_str(), Some(default.as_str()));
    let reloaded = Settings::load_from(&saved);
    assert_eq!(reloaded.terminal_command, default);

    // An in-memory unset value still persists as "" (no OS-specific
    // command is invented on the save path).
    let unset_saved = dir.join("unset.json");
    let mut unset = Settings::default();
    assert!(unset.set_terminal_command(""));
    unset.save_to(&unset_saved).unwrap();
    let unset_value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&unset_saved).unwrap()).unwrap();
    assert_eq!(unset_value["terminal_command"].as_str(), Some(""));

    let custom = "custom-terminal --title build";
    let mut custom_settings = Settings::default();
    assert!(custom_settings.set_terminal_command(custom));
    let custom_saved = dir.join("custom.json");
    custom_settings.save_to(&custom_saved).unwrap();
    let custom_value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&custom_saved).unwrap()).unwrap();
    assert_eq!(custom_value["terminal_command"].as_str(), Some(custom));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn mistyped_command_is_discarded_without_backing_up_the_file() {
    let (dir, path) = setup("mistyped");
    fs::write(&path, br#"{"version":1,"terminal_command":42}"#).unwrap();
    let loaded = Settings::load_from(&path);
    assert!(loaded
        .settings_reset_notice
        .as_deref()
        .is_some_and(|n| n.contains("terminal_command")));
    assert!(!loaded.read_only && loaded.load_error.is_none());
    assert!(path.exists());
    assert!(fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .all(|entry| !entry.file_name().to_string_lossy().contains("broken")));
    let mut comparable = loaded;
    comparable.settings_reset_notice = None;
    // A discarded `terminal_command` reverts to the serde "unset" value
    // (empty), not `Settings::default()`'s platform prefill ("konsole").
    assert_eq!(comparable.terminal_command, "");
    assert_eq!(comparable.version, SCHEMA_VERSION);
    fs::remove_dir_all(&dir).unwrap();
}
