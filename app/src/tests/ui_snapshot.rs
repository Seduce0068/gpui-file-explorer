// SPDX-License-Identifier: AGPL-3.0-or-later
//! Zero-dependency YAML semantic UI snapshot harness for `gpui-file-explorer`.
//!
//! Renders deterministic, human-readable YAML snapshots directly from the real
//! production layout, column-preference, directory-listing, icon-classification,
//! dual-pane, and status-bar helpers so UI regressions are caught by headless
//! `cargo test` in milliseconds without requiring a live GPUI window.

use std::fmt::Write as _;
use std::path::PathBuf;

use gfe_core::model::{human_size, Entry, SortOrder};

use crate::column_prefs::{column_key, visible_columns};
use crate::dual_pane::PaneSide;
use crate::icons::{kind_for_entry, FileKind};
use crate::layout::{
    effective_dialog_height, effective_dialog_width, grid_columns_for_viewport,
    resolved_sidebar_width,
};
use crate::list_ops::directory_view_entries;
use crate::settings::ColumnPrefs;
use crate::status_format::{
    format_multi_selection_summary, selection_status_text, visible_secondary_slots, SecondarySlot,
};

/// Active view presentation mode captured in a semantic UI snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SnapshotViewMode {
    List,
    Grid,
}

impl SnapshotViewMode {
    const fn as_str(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Grid => "grid",
        }
    }
}

/// Optional secondary pane state for dual-pane snapshots.
pub(super) struct SnapshotSecondaryPane {
    pub(super) active_side: PaneSide,
    pub(super) cwd: &'static str,
    pub(super) all_entries: Vec<Entry>,
}

/// Complete deterministic input state for rendering a semantic UI snapshot.
pub(super) struct ExplorerSnapshotInput {
    pub(super) viewport_width: f32,
    pub(super) viewport_height: f32,
    pub(super) sidebar_forced_open: bool,
    pub(super) dialog_requested_width: f32,
    pub(super) view_mode: SnapshotViewMode,
    pub(super) cwd: &'static str,
    pub(super) show_hidden: bool,
    pub(super) sort_order: SortOrder,
    pub(super) name_filter: Option<&'static str>,
    pub(super) column_prefs: ColumnPrefs,
    pub(super) all_entries: Vec<Entry>,
    pub(super) selected_names: Vec<&'static str>,
    pub(super) selection_implicit: bool,
    pub(super) status_text: &'static str,
    pub(super) secondary_pane: Option<SnapshotSecondaryPane>,
}

fn file_kind_tag(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Folder => "folder",
        FileKind::Symlink => "symlink",
        FileKind::Image => "image",
        FileKind::Code => "code",
        FileKind::Archive => "archive",
        FileKind::Pdf => "pdf",
        FileKind::Text => "text",
        FileKind::Audio => "audio",
        FileKind::Video => "video",
        FileKind::Unknown => "unknown",
    }
}

fn secondary_slot_name(slot: SecondarySlot) -> &'static str {
    match slot {
        SecondarySlot::HiddenCount => "hidden_count",
        SecondarySlot::UndoCount => "undo_count",
        SecondarySlot::Version => "version",
        SecondarySlot::Watch => "watch",
    }
}

fn yaml_quote(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Renders an [`ExplorerSnapshotInput`] into canonical YAML by invoking the
/// production layout, listing, icon, and status helpers directly.
pub(super) fn render_semantic_snapshot(input: &ExplorerSnapshotInput) -> String {
    let sidebar_width = resolved_sidebar_width(input.viewport_width, input.sidebar_forced_open);
    let grid_cols = grid_columns_for_viewport(input.viewport_width, sidebar_width);
    let dialog_width = effective_dialog_width(input.dialog_requested_width, input.viewport_width);
    let dialog_height = effective_dialog_height(input.viewport_height);
    let columns = visible_columns(&input.column_prefs);

    let visible = directory_view_entries(
        &input.all_entries,
        input.show_hidden,
        input.sort_order,
        input.name_filter,
    );
    let selected_entries: Vec<&Entry> = visible
        .iter()
        .filter(|entry| input.selected_names.contains(&entry.name_text.as_str()))
        .collect();
    let selection_detail = if selected_entries.len() == 1 {
        Some(selected_entries[0].name_text.as_str())
    } else {
        None
    };
    let selection_text = selection_status_text(
        selected_entries.len(),
        selection_detail,
        input.selection_implicit,
    );
    let multi_summary = format_multi_selection_summary(selected_entries.iter().copied());
    let secondary_slots = visible_secondary_slots(input.status_text);

    let mut out = String::new();
    let _ = writeln!(out, "viewport:");
    let _ = writeln!(out, "  width_px: {:.0}", input.viewport_width);
    let _ = writeln!(out, "  height_px: {:.0}", input.viewport_height);
    let _ = writeln!(out, "layout:");
    let _ = writeln!(out, "  view_mode: {}", input.view_mode.as_str());
    let _ = writeln!(out, "  sidebar_forced_open: {}", input.sidebar_forced_open);
    let _ = writeln!(out, "  sidebar_width_px: {:.0}", sidebar_width);
    let _ = writeln!(out, "  sidebar_visible: {}", sidebar_width > 0.0);
    let _ = writeln!(out, "  grid_columns: {grid_cols}");
    let _ = writeln!(out, "  dialog_width_px: {:.0}", dialog_width);
    let _ = writeln!(out, "  dialog_height_px: {:.0}", dialog_height);
    let _ = writeln!(out, "  visible_columns:");
    for col in &columns {
        let _ = writeln!(out, "    - {}", column_key(*col));
    }

    let _ = writeln!(out, "primary_pane:");
    let _ = writeln!(out, "  cwd: {}", yaml_quote(input.cwd));
    let _ = writeln!(out, "  show_hidden: {}", input.show_hidden);
    let _ = writeln!(
        out,
        "  sort: {}:{}",
        column_key(input.sort_order.key),
        if input.sort_order.ascending {
            "asc"
        } else {
            "desc"
        }
    );
    let _ = writeln!(
        out,
        "  name_filter: {}",
        input
            .name_filter
            .map(yaml_quote)
            .unwrap_or_else(|| "null".to_string())
    );
    let _ = writeln!(out, "  total_entries: {}", input.all_entries.len());
    let _ = writeln!(out, "  visible_entries: {}", visible.len());
    let _ = writeln!(out, "  rows:");
    for entry in &visible {
        let kind = file_kind_tag(kind_for_entry(entry));
        let selected = input.selected_names.contains(&entry.name_text.as_str());
        let size = if entry.is_dir {
            "-".to_string()
        } else {
            human_size(entry.size)
        };
        let _ = writeln!(
            out,
            "    - {{ name: {}, kind: {}, size: {}, selected: {} }}",
            yaml_quote(&entry.name_text),
            kind,
            yaml_quote(&size),
            selected
        );
    }

    match &input.secondary_pane {
        Some(secondary) => {
            let sec_visible = directory_view_entries(
                &secondary.all_entries,
                input.show_hidden,
                input.sort_order,
                None,
            );
            let _ = writeln!(out, "dual_pane:");
            let _ = writeln!(out, "  enabled: true");
            let _ = writeln!(
                out,
                "  active_side: {}",
                yaml_quote(secondary.active_side.label())
            );
            let _ = writeln!(
                out,
                "  transfer_arrow: {}",
                yaml_quote(secondary.active_side.transfer_arrow())
            );
            let _ = writeln!(out, "  inactive_cwd: {}", yaml_quote(secondary.cwd));
            let _ = writeln!(out, "  inactive_visible_entries: {}", sec_visible.len());
        }
        None => {
            let _ = writeln!(out, "dual_pane:");
            let _ = writeln!(out, "  enabled: false");
        }
    }

    let _ = writeln!(out, "status_bar:");
    let _ = writeln!(out, "  status_text: {}", yaml_quote(input.status_text));
    let _ = writeln!(out, "  selection_text: {}", yaml_quote(&selection_text));
    let _ = writeln!(
        out,
        "  multi_selection_summary: {}",
        multi_summary
            .as_deref()
            .map(yaml_quote)
            .unwrap_or_else(|| "null".to_string())
    );
    let _ = writeln!(out, "  visible_secondary_slots:");
    for slot in secondary_slots {
        let _ = writeln!(out, "    - {}", secondary_slot_name(*slot));
    }

    out
}

/// Compares `actual` against `app/tests/snapshots/<name>.snap.yaml`.
///
/// When `UPDATE_SNAPSHOTS=1` is set in the environment, writes `actual` to the
/// snapshot file instead of failing.
pub(super) fn assert_semantic_snapshot(name: &str, actual: &str) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    let path = dir.join(format!("{name}.snap.yaml"));

    if std::env::var("UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        std::fs::create_dir_all(&dir).expect("create snapshot directory");
        std::fs::write(&path, actual).expect("write snapshot file");
        return;
    }

    let expected = std::fs::read_to_string(&path).unwrap_or_else(|err| {
        panic!(
            "missing snapshot {} ({err}); run with UPDATE_SNAPSHOTS=1 to generate",
            path.display()
        )
    });

    if expected != actual {
        let mut diff = String::new();
        let exp_lines: Vec<&str> = expected.lines().collect();
        let act_lines: Vec<&str> = actual.lines().collect();
        let max_len = exp_lines.len().max(act_lines.len());
        for idx in 0..max_len {
            let e = exp_lines.get(idx).copied();
            let a = act_lines.get(idx).copied();
            if e != a {
                let line_no = idx + 1;
                if let Some(e) = e {
                    let _ = writeln!(diff, "-{line_no:03}: {e}");
                }
                if let Some(a) = a {
                    let _ = writeln!(diff, "+{line_no:03}: {a}");
                }
            }
        }
        panic!(
            "semantic UI snapshot mismatch for `{name}` ({}):\n{diff}\nRun with UPDATE_SNAPSHOTS=1 if this change is intentional.",
            path.display()
        );
    }
}
