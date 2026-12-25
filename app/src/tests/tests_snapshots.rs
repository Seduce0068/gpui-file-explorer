// SPDX-License-Identifier: AGPL-3.0-or-later
//! Semantic UI snapshot tests covering responsive layout, dual-pane state,
//! directory filtering/sorting, file-kind icons, and status-bar slot priority.

use std::ffi::OsString;
use std::path::PathBuf;

use gfe_core::model::{Entry, SortKey, SortOrder};

use super::ui_snapshot::{
    assert_semantic_snapshot, render_semantic_snapshot, ExplorerSnapshotInput,
    SnapshotSecondaryPane, SnapshotViewMode,
};
use crate::dual_pane::PaneSide;
use crate::settings::ColumnPrefs;

fn sample_entry(dir: &str, name: &str, is_dir: bool, is_symlink: bool, size: u64) -> Entry {
    Entry {
        name: OsString::from(name),
        name_text: name.to_string(),
        sort_key: name.to_ascii_lowercase(),
        path: PathBuf::from(dir).join(name),
        is_dir,
        is_symlink,
        is_file: !is_dir && !is_symlink,
        size,
        modified: None,
    }
}

fn sample_workspace_entries() -> Vec<Entry> {
    vec![
        sample_entry("/work/project", ".gitignore", false, false, 128),
        sample_entry("/work/project", "docs", true, false, 0),
        sample_entry("/work/project", "src", true, false, 0),
        sample_entry("/work/project", "main.rs", false, false, 4096),
        sample_entry("/work/project", "banner.png", false, false, 512 * 1024),
        sample_entry(
            "/work/project",
            "release.tar.gz",
            false,
            false,
            2 * 1024 * 1024,
        ),
        sample_entry("/work/project", "notes.md", false, false, 1536),
        sample_entry("/work/project", "latest-link", false, true, 0),
    ]
}

#[test]
fn semantic_snapshot_wide_dual_pane_list() {
    let input = ExplorerSnapshotInput {
        viewport_width: 1280.0,
        viewport_height: 800.0,
        sidebar_forced_open: false,
        dialog_requested_width: 820.0,
        view_mode: SnapshotViewMode::List,
        cwd: "/work/project",
        show_hidden: false,
        sort_order: SortOrder {
            key: SortKey::Name,
            ascending: true,
        },
        name_filter: None,
        column_prefs: ColumnPrefs::default(),
        all_entries: sample_workspace_entries(),
        selected_names: vec!["main.rs", "banner.png"],
        selection_implicit: false,
        status_text: "準備完了",
        secondary_pane: Some(SnapshotSecondaryPane {
            active_side: PaneSide::Left,
            cwd: "/work/archive",
            all_entries: vec![
                sample_entry("/work/archive", "backup.zip", false, false, 1024 * 1024),
                sample_entry("/work/archive", "README.txt", false, false, 640),
            ],
        }),
    };

    let yaml = render_semantic_snapshot(&input);
    assert_semantic_snapshot("wide_dual_pane_list", &yaml);
}

#[test]
fn semantic_snapshot_narrow_single_pane_filtered_grid() {
    let input = ExplorerSnapshotInput {
        viewport_width: 390.0,
        viewport_height: 844.0,
        sidebar_forced_open: false,
        dialog_requested_width: 820.0,
        view_mode: SnapshotViewMode::Grid,
        cwd: "/work/project",
        show_hidden: true,
        sort_order: SortOrder {
            key: SortKey::Size,
            ascending: false,
        },
        name_filter: Some("rs"),
        column_prefs: ColumnPrefs::default(),
        all_entries: sample_workspace_entries(),
        selected_names: vec!["main.rs"],
        selection_implicit: true,
        status_text: "ネットワーク共有先の再読み込みが遅延しているため一部の更新が待機中です — 再試行ボタンで最新状態を取得できます",
        secondary_pane: None,
    };

    let yaml = render_semantic_snapshot(&input);
    assert_semantic_snapshot("narrow_single_pane_filtered_grid", &yaml);
}

#[test]
fn semantic_snapshot_detects_sidebar_toggle_and_hidden_filter_regressions() {
    let mut input = ExplorerSnapshotInput {
        viewport_width: 390.0,
        viewport_height: 844.0,
        sidebar_forced_open: false,
        dialog_requested_width: 560.0,
        view_mode: SnapshotViewMode::Grid,
        cwd: "/work/project",
        show_hidden: false,
        sort_order: SortOrder::default(),
        name_filter: None,
        column_prefs: ColumnPrefs::default(),
        all_entries: sample_workspace_entries(),
        selected_names: vec![],
        selection_implicit: false,
        status_text: "準備完了",
        secondary_pane: None,
    };

    let collapsed = render_semantic_snapshot(&input);
    assert!(collapsed.contains("sidebar_width_px: 0\n"));
    assert!(collapsed.contains("sidebar_visible: false\n"));
    assert!(!collapsed.contains(".gitignore"));

    input.sidebar_forced_open = true;
    input.show_hidden = true;
    let expanded = render_semantic_snapshot(&input);
    assert!(expanded.contains("sidebar_width_px: 190\n"));
    assert!(expanded.contains("sidebar_visible: true\n"));
    assert!(expanded.contains(".gitignore"));
    assert_ne!(collapsed, expanded);
}

#[test]
fn semantic_snapshot_uses_dual_pane_columns_and_final_selection_label() {
    let input = ExplorerSnapshotInput {
        viewport_width: 1280.0,
        viewport_height: 800.0,
        sidebar_forced_open: false,
        dialog_requested_width: 820.0,
        view_mode: SnapshotViewMode::List,
        cwd: "/work/project",
        show_hidden: false,
        sort_order: SortOrder {
            key: SortKey::Name,
            ascending: true,
        },
        name_filter: None,
        column_prefs: ColumnPrefs::default(),
        all_entries: sample_workspace_entries(),
        selected_names: vec!["main.rs", "banner.png"],
        selection_implicit: false,
        status_text: "準備完了",
        secondary_pane: Some(SnapshotSecondaryPane {
            active_side: PaneSide::Left,
            cwd: "/work/archive",
            all_entries: vec![],
        }),
    };

    let yaml = render_semantic_snapshot(&input);
    assert!(yaml.contains("  grid_columns: 4\n"));
    assert!(yaml.contains("  selection_text: \"2 件選択（合計 516.0 K）\"\n"));
    assert!(yaml.contains("  multi_selection_summary: \"合計 516.0 K\"\n"));
}

#[test]
fn semantic_snapshot_single_selection_omits_multi_summary_like_status_bar() {
    let input = ExplorerSnapshotInput {
        viewport_width: 390.0,
        viewport_height: 844.0,
        sidebar_forced_open: false,
        dialog_requested_width: 820.0,
        view_mode: SnapshotViewMode::Grid,
        cwd: "/work/project",
        show_hidden: true,
        sort_order: SortOrder::default(),
        name_filter: None,
        column_prefs: ColumnPrefs::default(),
        all_entries: sample_workspace_entries(),
        selected_names: vec!["main.rs"],
        selection_implicit: true,
        status_text: "準備完了",
        secondary_pane: None,
    };

    let yaml = render_semantic_snapshot(&input);
    assert!(yaml.contains("  selection_text: \"カーソル: main.rs\"\n"));
    assert!(yaml.contains("  multi_selection_summary: null\n"));
}

#[test]
fn yaml_quote_escapes_control_characters() {
    use super::ui_snapshot::yaml_quote;

    assert_eq!(yaml_quote("plain"), "\"plain\"");
    assert_eq!(yaml_quote("日本語"), "\"日本語\"");
    assert_eq!(yaml_quote("a\nb\rc\td"), "\"a\\nb\\rc\\td\"");
    assert_eq!(
        yaml_quote("\\\"\0\u{08}\u{0c}\u{0b}\u{1b}"),
        "\"\\\\\\\"\\0\\b\\f\\v\\e\""
    );
    assert_eq!(yaml_quote("\u{7f}\u{85}"), "\"\\x7F\\x85\"");
}

#[test]
fn snapshot_names_must_be_a_single_component() {
    use super::ui_snapshot::validate_snapshot_name;

    assert!(validate_snapshot_name("wide_dual_pane_list").is_ok());
    for invalid in [
        "",
        ".",
        "..",
        "../escape",
        "nested/name",
        "/absolute",
        "back\\slash",
    ] {
        assert!(
            validate_snapshot_name(invalid).is_err(),
            "expected `{invalid}` to be rejected"
        );
    }
}

#[test]
fn snapshot_update_is_refused_in_ci() {
    use super::ui_snapshot::snapshot_update_mode;
    use std::ffi::OsStr;

    assert_eq!(snapshot_update_mode(None, false), Ok(false));
    assert_eq!(snapshot_update_mode(Some(OsStr::new("0")), true), Ok(false));
    assert_eq!(snapshot_update_mode(Some(OsStr::new("1")), false), Ok(true));
    let err = snapshot_update_mode(Some(OsStr::new("1")), true).expect_err("CI must refuse");
    assert!(err.contains("CI"));
}

#[test]
fn atomic_snapshot_write_replaces_file_without_leaving_temp_files() {
    use super::ui_snapshot::write_snapshot_atomic;

    let base = std::env::temp_dir().join(format!("gfe-snapshot-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let path = base.join("sample.snap.yaml");
    write_snapshot_atomic(&path, "first\n").expect("initial write");
    assert_eq!(
        std::fs::read_to_string(&path).expect("read initial"),
        "first\n"
    );
    write_snapshot_atomic(&path, "second\n").expect("replace write");
    assert_eq!(
        std::fs::read_to_string(&path).expect("read replaced"),
        "second\n"
    );
    let entries: Vec<_> = std::fs::read_dir(&base)
        .expect("read snapshot dir")
        .collect();
    assert_eq!(
        entries.len(),
        1,
        "temporary snapshot file must not remain: {entries:?}"
    );
    let _ = std::fs::remove_dir_all(&base);
}
