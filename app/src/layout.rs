// SPDX-License-Identifier: AGPL-3.0-or-later
//! Responsive layout metrics and viewport width calculations extracted from
//! `main.rs` (Issue #46).

use gfe_core::model::grid_columns;

/// Layout metrics shared by the list page-step and the icon grid. Keeping
/// them named avoids drift between the row height and the grid cell height.
pub(crate) const ROW_HEIGHT_PX: f64 = 28.0;
pub(crate) const LIST_CHROME_HEIGHT_PX: f64 = 140.0;
/// Single source of truth for the sidebar width: used both when rendering the
/// sidebar and when subtracting it from the viewport for the icon grid.
pub(crate) const SIDEBAR_WIDTH_PX: f32 = 190.0;
pub(crate) const GRID_CELL_WIDTH_PX: f32 = 108.0;
/// `grid_row` adds `.px_3()` (24px total horizontal padding) and `.gap_2()`
/// (8px between cells). The column calculation must budget for both or the
/// last column overflows the viewport (U-17).
pub(crate) const GRID_ROW_PADDING_PX: f32 = 24.0;
pub(crate) const GRID_GAP_PX: f32 = 8.0;

// --- Responsive layout thresholds -----------------------------------------
// Above `SIDEBAR_FULL_VIEWPORT_PX` nothing changes: the sidebar keeps its
// original 190px and dialogs keep their requested widths. Below
// `SIDEBAR_COLLAPSE_VIEWPORT_PX` the sidebar is removed entirely so a phone
// viewport can use the full width for the file list.
pub(crate) const SIDEBAR_FULL_VIEWPORT_PX: f32 = 900.0;
pub(crate) const SIDEBAR_COLLAPSE_VIEWPORT_PX: f32 = 520.0;
/// Horizontal breathing room kept on each side of a responsive dialog.
pub(crate) const DIALOG_VIEWPORT_MARGIN_PX: f32 = 32.0;
/// Floor that keeps a dialog usable even on a very narrow viewport.
pub(crate) const DIALOG_MIN_WIDTH_PX: f32 = 280.0;

/// Sidebar width for a given viewport width.
///
/// Pure and deterministic so it can be tested without a GPUI window. Wide
/// (>= 900px) viewports get the unchanged `SIDEBAR_WIDTH_PX`; narrow
/// (<= 520px) viewports collapse it to zero; the in-between range interpolates
/// linearly so resizing never snaps the layout.
pub(crate) fn effective_sidebar_width(viewport: f32) -> f32 {
    if viewport >= SIDEBAR_FULL_VIEWPORT_PX {
        SIDEBAR_WIDTH_PX
    } else if viewport <= SIDEBAR_COLLAPSE_VIEWPORT_PX {
        0.0
    } else {
        let span = SIDEBAR_FULL_VIEWPORT_PX - SIDEBAR_COLLAPSE_VIEWPORT_PX;
        SIDEBAR_WIDTH_PX * ((viewport - SIDEBAR_COLLAPSE_VIEWPORT_PX) / span)
    }
}

/// Sidebar width after applying the user's explicit toggle.
///
/// Pure so both the sidebar render and the icon-grid column calculation agree:
/// forcing the sidebar open uses the full `SIDEBAR_WIDTH_PX` even on a phone
/// viewport where [`effective_sidebar_width`] would collapse it to zero. The
/// toggle is an override, not a third width mode — without it behaviour is
/// unchanged at every viewport size.
pub(crate) fn resolved_sidebar_width(viewport: f32, forced_open: bool) -> f32 {
    if forced_open {
        SIDEBAR_WIDTH_PX
    } else {
        effective_sidebar_width(viewport)
    }
}

/// Dialog width for a requested size and viewport width.
///
/// `pub(crate)` so `settings_ui` can drive its card through the same clamp.
/// The result never exceeds `viewport - 32px` and never drops below 280px.
pub(crate) fn effective_dialog_width(requested: f32, viewport: f32) -> f32 {
    requested
        .min(viewport - DIALOG_VIEWPORT_MARGIN_PX)
        .max(DIALOG_MIN_WIDTH_PX)
}

/// Maximum dialog height for a given viewport height.
///
/// Uses an explicit pixel cap (80% of viewport, leaving at least 56px margin
/// for backdrop padding and any footer notice) with a 320px usability floor
/// whenever `viewport_height - DIALOG_VIEWPORT_MARGIN_PX` can fit it, and caps
/// at `(viewport_height - DIALOG_VIEWPORT_MARGIN_PX).max(1.0)` on shorter
/// viewports so it never exceeds the available height. Taffy ignores
/// percentage `max_h` inside an auto-height flex wrapper, which would
/// otherwise let the card grow past the window and prevent inner scrolling.
pub(crate) fn effective_dialog_height(viewport_height: f32) -> f32 {
    if !viewport_height.is_finite() || viewport_height <= 0.0 {
        return 580.0;
    }
    let max_fitting = (viewport_height - DIALOG_VIEWPORT_MARGIN_PX).max(1.0);
    let floor = 320.0_f32.min(max_fitting);
    (viewport_height * 0.80)
        .min(viewport_height - 56.0)
        .max(floor)
        .min(max_fitting)
}

/// Icon-grid column count for a viewport, subtracting the effective sidebar
/// width first. Wide viewports therefore produce exactly the same count as the
/// previous `viewport - SIDEBAR_WIDTH_PX` calculation.
pub(crate) fn grid_columns_for_viewport(viewport: f32, sidebar_width: f32) -> usize {
    grid_columns_for_width(viewport - sidebar_width)
}

/// Icon-grid column count for the active pane in dual-pane mode. The active
/// pane owns half of the width left after the sidebar and the 1px divider.
pub(crate) fn dual_pane_grid_columns(viewport: f32, sidebar_width: f32) -> usize {
    grid_columns_for_width(((viewport - sidebar_width - 1.0) / 2.0).max(0.0))
}

/// Icon-grid column count for the width left after the sidebar, folding the
/// row padding and inter-cell gaps into `grid_columns`.
pub(crate) fn grid_columns_for_width(content_width: f32) -> usize {
    grid_columns(
        content_width - GRID_ROW_PADDING_PX - GRID_GAP_PX,
        GRID_CELL_WIDTH_PX + GRID_GAP_PX,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_width_is_shared_by_rendering_and_grid_layout() {
        // The sidebar is rendered with `px(SIDEBAR_WIDTH_PX)` and the icon grid
        // is laid out in `viewport - SIDEBAR_WIDTH_PX`. Lock the shared value so
        // the two sites cannot drift apart again (regression: 214 vs 190).
        assert_eq!(SIDEBAR_WIDTH_PX, 190.0);
        let viewport_width = 1000.0f32;
        let content_width = viewport_width - SIDEBAR_WIDTH_PX;
        assert_eq!(content_width, 810.0);
        assert_eq!(grid_columns_for_width(content_width), 6);
    }

    #[test]
    fn effective_sidebar_width_is_unchanged_on_wide_viewports() {
        // NW04: >= 900px must stay byte-identical to the old fixed sidebar.
        for viewport in [900.0, 1000.0, 1280.0, 1920.0] {
            assert_eq!(
                effective_sidebar_width(viewport),
                SIDEBAR_WIDTH_PX,
                "viewport {viewport} must keep the full sidebar"
            );
        }
    }

    #[test]
    fn effective_sidebar_width_collapses_on_narrow_viewports() {
        // NW04: phone-sized viewports hide the sidebar entirely.
        for viewport in [0.0, 320.0, 390.0, 519.0, 520.0] {
            assert_eq!(
                effective_sidebar_width(viewport),
                0.0,
                "viewport {viewport} must collapse the sidebar"
            );
        }
    }

    #[test]
    fn effective_sidebar_width_interpolates_on_medium_viewports() {
        // The 520..900 range ramps smoothly from 0 to 190 without snapping.
        assert!((effective_sidebar_width(800.0) - 140.0).abs() < 0.001);
        assert!((effective_sidebar_width(710.0) - 95.0).abs() < 0.001);
        let mut previous = 0.0;
        for viewport in [520.0, 600.0, 700.0, 800.0, 900.0] {
            let width = effective_sidebar_width(viewport);
            assert!(
                width >= previous,
                "sidebar width must not shrink as viewport grows"
            );
            previous = width;
        }
        assert_eq!(previous, SIDEBAR_WIDTH_PX);
    }

    #[test]
    fn resolved_sidebar_width_forces_full_width_only_when_toggled() {
        // AK01: the Ctrl+B override must not change any existing width.
        for viewport in [320.0, 390.0, 519.0, 520.0, 700.0, 900.0, 1280.0] {
            assert_eq!(
                resolved_sidebar_width(viewport, false),
                effective_sidebar_width(viewport),
                "viewport {viewport} without the toggle must be unchanged"
            );
        }
        // Narrow viewports are the regression: collapsed by default, full 190px
        // when forced open so sidebar rows stay legible.
        assert_eq!(resolved_sidebar_width(390.0, false), 0.0);
        assert_eq!(resolved_sidebar_width(390.0, true), SIDEBAR_WIDTH_PX);
        assert_eq!(resolved_sidebar_width(390.0, true), 190.0);
        // Wide viewports are already full width, with or without the toggle.
        assert_eq!(resolved_sidebar_width(1280.0, false), SIDEBAR_WIDTH_PX);
        assert_eq!(resolved_sidebar_width(1280.0, true), SIDEBAR_WIDTH_PX);
        // A medium viewport also snaps to the full width when forced open.
        assert_eq!(resolved_sidebar_width(710.0, true), SIDEBAR_WIDTH_PX);
    }

    #[test]
    fn resolved_sidebar_width_keeps_grid_and_sidebar_in_agreement() {
        // The same resolved value feeds both the sidebar render and the icon
        // grid; on a forced-open phone viewport the grid must lose the sidebar
        // width instead of drawing behind it.
        let viewport = 390.0;
        assert_eq!(effective_sidebar_width(viewport), 0.0);
        assert_eq!(resolved_sidebar_width(viewport, true), SIDEBAR_WIDTH_PX);
        assert_eq!(
            grid_columns_for_viewport(viewport, resolved_sidebar_width(viewport, true)),
            grid_columns_for_width(viewport - SIDEBAR_WIDTH_PX)
        );
    }

    #[test]
    fn effective_dialog_height_stays_within_viewport_and_above_minimum() {
        assert_eq!(effective_dialog_height(0.0), 580.0);
        assert_eq!(effective_dialog_height(-100.0), 580.0);
        assert_eq!(effective_dialog_height(f32::NAN), 580.0);
        assert_eq!(effective_dialog_height(20.0), 1.0);
        for viewport in [100.0, 191.0, 300.0, 360.0, 480.0, 720.0, 900.0, 1080.0] {
            let h = effective_dialog_height(viewport);
            assert!(
                h <= viewport - DIALOG_VIEWPORT_MARGIN_PX,
                "height {h} overflows @ {viewport}"
            );
            if viewport >= 320.0 + DIALOG_VIEWPORT_MARGIN_PX {
                assert!(h >= 320.0, "height {h} below floor @ {viewport}");
            }
        }
    }

    #[test]
    fn effective_dialog_width_stays_within_viewport_and_above_minimum() {
        // NW04: every dialog width must fit its viewport with margin and never
        // fall below the 280px usability floor.
        for viewport in [390.0, 800.0, 1280.0] {
            for requested in [480.0, 560.0, 720.0, 760.0, 820.0] {
                let width = effective_dialog_width(requested, viewport);
                assert!(
                    width <= viewport,
                    "requested {requested} @ {viewport} overflows"
                );
                assert!(
                    width >= 280.0,
                    "requested {requested} @ {viewport} is too small"
                );
            }
        }
        // Wide viewports keep the requested width exactly (old behaviour).
        assert_eq!(effective_dialog_width(820.0, 1280.0), 820.0);
        // Narrow viewports clamp to viewport - 32px and respect the floor.
        assert_eq!(effective_dialog_width(820.0, 390.0), 358.0);
        assert_eq!(effective_dialog_width(480.0, 300.0), 280.0);
    }

    #[test]
    fn grid_columns_for_viewport_subtracts_the_effective_sidebar() {
        // Wide: identical to the previous `viewport - SIDEBAR_WIDTH_PX` path.
        for viewport in [900.0, 1280.0] {
            let sidebar = effective_sidebar_width(viewport);
            assert_eq!(
                grid_columns_for_viewport(viewport, sidebar),
                grid_columns_for_width(viewport - SIDEBAR_WIDTH_PX)
            );
        }
        // Medium: the interpolated sidebar is the one actually subtracted.
        assert_eq!(
            grid_columns_for_viewport(800.0, effective_sidebar_width(800.0)),
            grid_columns_for_width(800.0 - 140.0)
        );
        // Narrow: with the sidebar collapsed the full viewport feeds the grid.
        assert_eq!(
            grid_columns_for_viewport(390.0, effective_sidebar_width(390.0)),
            grid_columns_for_width(390.0)
        );
        assert!(
            grid_columns_for_viewport(1280.0, effective_sidebar_width(1280.0))
                >= grid_columns_for_viewport(390.0, effective_sidebar_width(390.0))
        );
    }

    #[test]
    fn dual_pane_grid_columns_use_half_of_the_post_sidebar_width() {
        let viewport = 1280.0;
        let sidebar = SIDEBAR_WIDTH_PX;
        let expected_content = (viewport - sidebar - 1.0) / 2.0;
        assert_eq!(expected_content, 544.5);
        assert_eq!(
            dual_pane_grid_columns(viewport, sidebar),
            grid_columns_for_width(expected_content)
        );
        assert_eq!(dual_pane_grid_columns(viewport, sidebar), 4);
        assert!(
            dual_pane_grid_columns(viewport, sidebar)
                < grid_columns_for_viewport(viewport, sidebar)
        );
        // Narrow viewports with the sidebar collapsed still split the content.
        assert_eq!(
            dual_pane_grid_columns(390.0, 0.0),
            grid_columns_for_width((390.0 - 1.0) / 2.0)
        );
        // Degenerate widths clamp the half-width to zero before column rounding.
        assert_eq!(
            dual_pane_grid_columns(0.0, SIDEBAR_WIDTH_PX),
            grid_columns_for_width(0.0)
        );
        assert_eq!(dual_pane_grid_columns(0.0, SIDEBAR_WIDTH_PX), 1);
    }

    #[test]
    fn grid_columns_budget_padding_and_gaps_within_viewport() {
        // U-17: each `grid_row` costs `.px_3()` (24px horizontal) plus
        // `.gap_2()` (8px × (n-1)) on top of the 108px cells. The computed
        // column count must fit the entire row inside the content area.
        for viewport_width in [800.0, 1000.0, 1100.0, 1280.0, 1920.0] {
            let content_width = viewport_width - SIDEBAR_WIDTH_PX;
            let columns = grid_columns_for_width(content_width);
            let required = GRID_ROW_PADDING_PX
                + columns as f32 * GRID_CELL_WIDTH_PX
                + columns.saturating_sub(1) as f32 * GRID_GAP_PX;
            assert!(
                required <= content_width,
                "viewport {viewport_width}: {columns} columns need {required}px > {content_width}px"
            );
        }
        // Default 1100x728 window: plain division gave 8 columns (944px needed
        // for 910px of content); the padded calculation must drop to 7.
        let content_width = 1100.0 - SIDEBAR_WIDTH_PX;
        assert_eq!(grid_columns_for_width(content_width), 7);
        assert_eq!(
            GRID_ROW_PADDING_PX + 7.0 * GRID_CELL_WIDTH_PX + 6.0 * GRID_GAP_PX,
            828.0
        );
    }
}
