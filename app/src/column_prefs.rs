// SPDX-License-Identifier: AGPL-3.0-or-later
//! List-column preference helpers, header-drag sizing math, and unit tests
//! extracted from `main.rs` (Issue #46).

use crate::model::{self, human_datetime, human_size, Entry, SortKey};
use crate::settings::{ColumnPrefs, COLUMN_MAX_WIDTH, COLUMN_MIN_WIDTH};
use crate::ViewSource;

/// Persisted string key of a list column. Matches `SortKey`'s serde names and
/// `settings::COLUMN_KEYS`.
pub(crate) fn column_key(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "name",
        SortKey::Kind => "kind",
        SortKey::Size => "size",
        SortKey::Modified => "modified",
    }
}

pub(crate) fn column_from_key(key: &str) -> Option<SortKey> {
    match key {
        "name" => Some(SortKey::Name),
        "kind" => Some(SortKey::Kind),
        "size" => Some(SortKey::Size),
        "modified" => Some(SortKey::Modified),
        _ => None,
    }
}

/// Visible columns in the stored display order. `Settings::validate` already
/// removes unknown keys and duplicates; ignoring both here keeps the helper
/// safe for callers that pass unvalidated in-memory prefs (duplicate header
/// cells would reuse the same GPUI element id).
pub(crate) fn visible_columns(prefs: &ColumnPrefs) -> Vec<SortKey> {
    let mut columns: Vec<SortKey> = Vec::with_capacity(prefs.visible.len().min(4));
    for key in &prefs.visible {
        if let Some(column) = column_from_key(key) {
            if !columns.contains(&column) {
                columns.push(column);
            }
        }
    }
    columns
}

/// Effective width of one column, falling back to `default` when no valid
/// override is stored. A `default` of `0.0` means "stretch" for the Name column
/// (the header uses `flex_1` instead of a fixed width in that case).
pub(crate) fn column_width(prefs: &ColumnPrefs, key: &str, default: f32) -> f32 {
    prefs
        .widths
        .get(key)
        .copied()
        .filter(|width| width.is_finite() && (COLUMN_MIN_WIDTH..=COLUMN_MAX_WIDTH).contains(width))
        .unwrap_or(default)
}

/// BN01: payload of a header-boundary drag. The width baseline is *not*
/// captured at paint time: the Name column is `flex_1` and its real width is
/// only known once the header has been laid out, so the first drag-move event
/// measures it instead.
#[derive(Clone, Debug)]
pub(crate) struct ColumnDrag {
    pub(crate) key: String,
}

/// BN01: baseline `(start_width, start_pointer_x)` for a header resize.
///
/// `measured_width` and `cell_origin_x` come from `DragMoveEvent.bounds` on the
/// first move, before any width change re-renders the cell. This is the actual
/// laid-out width, so a stretched Name column of 600 px starts at 600 rather
/// than the stale 240 px fallback. `grab_offset_x` is the pointer offset inside
/// the cell captured by `on_drag`; GPUI reports that offset in element space
/// while `DragMoveEvent::event.position` is in window space, so adding it to the
/// cell's window-space origin yields the comparable drag start coordinate.
///
/// Returns `None` when no plausible layout was measured (pre-layout frame), so
/// a bogus baseline can never shrink a column on the first move.
pub(crate) fn column_drag_baseline(
    measured_width: f32,
    cell_origin_x: f32,
    grab_offset_x: f32,
) -> Option<(f32, f32)> {
    if !measured_width.is_finite() || measured_width <= 0.0 || !cell_origin_x.is_finite() {
        return None;
    }
    Some((measured_width, cell_origin_x + grab_offset_x))
}

/// BM09: width after dragging a column boundary by `delta` pixels.
///
/// Both the range constants and the shared acceptance predicate come from the
/// existing settings code, so a dragged width can always be persisted (a
/// value rejected here would be dropped by `ColumnPrefs::validate` on load).
pub(crate) fn resize_column_width(start: f32, delta: f32) -> f32 {
    let raw = start + delta;
    let clamped = if raw.is_finite() {
        raw.clamp(COLUMN_MIN_WIDTH, COLUMN_MAX_WIDTH)
    } else {
        start
    };
    if crate::settings_ui::is_valid_column_width(clamped) {
        clamped
    } else if crate::settings_ui::is_valid_column_width(start) {
        start
    } else {
        COLUMN_MIN_WIDTH
    }
}

/// Header cell specification: `(column, width)` in render order. `None` width
/// means `flex_1`. Testing this spec proves the default prefs still produce
/// the exact historical cell sequence and widths.
pub(crate) fn header_columns(prefs: &ColumnPrefs) -> Vec<(SortKey, Option<f32>)> {
    visible_columns(prefs)
        .into_iter()
        .map(|key| {
            let builtin = default_column_width(key).unwrap_or(0.0);
            let width = column_width(prefs, column_key(key), builtin);
            (key, (width > 0.0).then_some(width))
        })
        .collect()
}

/// Built-in widths, matching the historical header exactly. `None` keeps the
/// Name column's `flex_1` behavior, so default prefs render byte-identically.
pub(crate) fn default_column_width(key: SortKey) -> Option<f32> {
    let width = crate::settings::default_column_width(column_key(key));
    (width > 0.0).then_some(width)
}

/// Text of every visible details column of one row, in the exact same order as
/// [`header_columns`] / [`visible_columns`]. `display_name` is the already
/// decorated name cell (search line suffix + bookmark label are applied by the
/// caller), so the name column keeps its existing content while the secondary
/// columns reuse the very same display helpers as the historical fixed layout.
/// Pure so header/row alignment can be regression-tested without a GPUI window
/// (NF01).
pub(crate) fn row_column_texts(
    entry: &Entry,
    view: ViewSource,
    display_name: &str,
    columns: &[SortKey],
) -> Vec<String> {
    columns
        .iter()
        .map(|key| match key {
            SortKey::Name => display_name.to_owned(),
            SortKey::Kind => {
                if view == ViewSource::Trash {
                    "—".to_string()
                } else {
                    model::kind_label(entry)
                }
            }
            SortKey::Size => {
                if entry.is_dir || view == ViewSource::Trash {
                    "-".to_string()
                } else {
                    human_size(entry.size)
                }
            }
            SortKey::Modified => human_datetime(entry.modified),
        })
        .collect()
}

#[cfg(test)]
mod column_prefs_helpers_tests {
    use super::{
        column_from_key, column_key, column_width, default_column_width, header_columns,
        row_column_texts, visible_columns, Entry, ViewSource,
    };
    use crate::model::{human_datetime, human_size, kind_label, SortKey};
    use crate::settings::{ColumnPrefs, COLUMN_MIN_WIDTH};
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::time::SystemTime;

    fn sample_row_entry() -> Entry {
        Entry {
            name: OsString::from("notes.txt"),
            name_text: "notes.txt".to_owned(),
            sort_key: "notes.txt".to_owned(),
            path: PathBuf::from("/tmp/notes.txt"),
            is_dir: false,
            is_file: false,
            is_symlink: false,
            size: 2048,
            modified: Some(SystemTime::UNIX_EPOCH),
        }
    }

    #[test]
    fn default_prefs_keep_the_historical_four_columns_and_widths() {
        let prefs = ColumnPrefs::default();
        assert_eq!(
            visible_columns(&prefs),
            vec![
                SortKey::Name,
                SortKey::Kind,
                SortKey::Size,
                SortKey::Modified
            ]
        );
        for key in [
            SortKey::Name,
            SortKey::Kind,
            SortKey::Size,
            SortKey::Modified,
        ] {
            let builtin = default_column_width(key).unwrap_or(0.0);
            assert_eq!(column_width(&prefs, column_key(key), builtin), builtin);
        }
        assert_eq!(default_column_width(SortKey::Name), None);
        assert_eq!(default_column_width(SortKey::Kind), Some(90.0));
        assert_eq!(default_column_width(SortKey::Size), Some(90.0));
        assert_eq!(default_column_width(SortKey::Modified), Some(150.0));
        // The exact cell sequence the old hard-coded header produced.
        assert_eq!(
            header_columns(&prefs),
            vec![
                (SortKey::Name, None),
                (SortKey::Kind, Some(90.0)),
                (SortKey::Size, Some(90.0)),
                (SortKey::Modified, Some(150.0)),
            ]
        );
    }

    #[test]
    fn visible_columns_follow_stored_order_and_skip_unknown_keys() {
        let prefs = ColumnPrefs {
            visible: vec![
                "size".into(),
                "future_key".into(),
                "name".into(),
                "modified".into(),
            ],
            widths: Default::default(),
        };
        assert_eq!(
            visible_columns(&prefs),
            vec![SortKey::Size, SortKey::Name, SortKey::Modified]
        );
        assert_eq!(column_from_key("kind"), Some(SortKey::Kind));
        assert_eq!(column_from_key("future_key"), None);

        // Duplicate ids would collide in GPUI's header cell element ids.
        let duplicated = ColumnPrefs {
            visible: vec!["size".into(), "size".into(), "name".into()],
            widths: Default::default(),
        };
        assert_eq!(
            visible_columns(&duplicated),
            vec![SortKey::Size, SortKey::Name]
        );
    }

    #[test]
    fn column_width_uses_stored_override_and_rejects_bad_values() {
        let mut prefs = ColumnPrefs::default();
        prefs.widths.insert("name".into(), 240.0);
        prefs.widths.insert("size".into(), 60.0);
        prefs.widths.insert("kind".into(), f32::NAN);
        prefs.widths.insert("modified".into(), 600.1);
        assert_eq!(column_width(&prefs, "name", 0.0), 240.0);
        assert_eq!(column_width(&prefs, "size", 90.0), 60.0);
        assert_eq!(column_width(&prefs, "kind", 90.0), 90.0);
        assert_eq!(column_width(&prefs, "modified", 150.0), 150.0);
        assert_eq!(column_width(&prefs, "unrelated", 123.0), 123.0);

        // A below-minimum override must fall back just like NaN / above-max.
        prefs.widths.insert("kind".into(), COLUMN_MIN_WIDTH - 0.1);
        assert_eq!(column_width(&prefs, "kind", 90.0), 90.0);
    }

    #[test]
    fn row_column_texts_follow_visible_columns_order() {
        let prefs = ColumnPrefs {
            visible: vec!["modified".into(), "name".into(), "kind".into()],
            widths: Default::default(),
        };
        let columns = visible_columns(&prefs);
        let entry = sample_row_entry();
        let decorated_name = "[重要] notes.txt:42".to_owned();
        let texts = row_column_texts(&entry, ViewSource::Directory, &decorated_name, &columns);
        assert_eq!(
            columns,
            vec![SortKey::Modified, SortKey::Name, SortKey::Kind]
        );
        assert_eq!(texts.len(), columns.len());
        // The name cell's search/bookmark decoration is passed through as-is.
        assert_eq!(
            texts,
            vec![
                human_datetime(entry.modified),
                decorated_name,
                kind_label(&entry),
            ]
        );
    }

    #[test]
    fn default_prefs_row_cells_reproduce_the_historical_fixed_layout() {
        let prefs = ColumnPrefs::default();
        let cells = header_columns(&prefs);
        // The exact cell sequence/widths the old hard-coded row used.
        assert_eq!(
            cells,
            vec![
                (SortKey::Name, None),
                (SortKey::Kind, Some(90.0)),
                (SortKey::Size, Some(90.0)),
                (SortKey::Modified, Some(150.0)),
            ]
        );
        let entry = sample_row_entry();
        let columns: Vec<SortKey> = cells.iter().map(|(key, _)| *key).collect();
        let texts = row_column_texts(&entry, ViewSource::Directory, &entry.name_text, &columns);
        assert_eq!(
            texts,
            vec![
                "notes.txt".to_owned(),
                kind_label(&entry),
                human_size(entry.size),
                human_datetime(entry.modified),
            ]
        );
        // Trash / directory placeholders stay byte-identical as well.
        let trash = row_column_texts(&entry, ViewSource::Trash, &entry.name_text, &columns);
        assert_eq!(trash[1], "—");
        assert_eq!(trash[2], "-");
        let dir = Entry {
            is_dir: true,
            is_file: false,
            ..entry.clone()
        };
        let dir_texts = row_column_texts(&dir, ViewSource::Directory, &dir.name_text, &columns);
        assert_eq!(dir_texts[2], "-");
    }

    #[test]
    fn hidden_and_reordered_columns_update_header_and_row_together() {
        let mut prefs = ColumnPrefs {
            visible: vec!["modified".into(), "name".into()],
            widths: Default::default(),
        };
        prefs.widths.insert("modified".into(), 120.0);
        let cells = header_columns(&prefs);
        let columns: Vec<SortKey> = cells.iter().map(|(key, _)| *key).collect();
        let entry = sample_row_entry();
        let texts = row_column_texts(
            &entry,
            ViewSource::Directory,
            "[ラベル] notes.txt",
            &columns,
        );
        assert_eq!(
            cells,
            vec![(SortKey::Modified, Some(120.0)), (SortKey::Name, None)]
        );
        assert_eq!(columns, vec![SortKey::Modified, SortKey::Name]);
        assert_eq!(
            texts,
            vec![
                human_datetime(entry.modified),
                "[ラベル] notes.txt".to_owned(),
            ]
        );
        // Hidden columns contribute no header cell and no row cell; the row's
        // width spec is exactly the header's, including the 120 px override.
        assert_eq!(texts.len(), cells.len());
        assert!(!texts.iter().any(|text| text == &human_size(entry.size)));
    }
}
