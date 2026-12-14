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

/// Icon-grid column count for a viewport, subtracting the effective sidebar
/// width first. Wide viewports therefore produce exactly the same count as the
/// previous `viewport - SIDEBAR_WIDTH_PX` calculation.
pub(crate) fn grid_columns_for_viewport(viewport: f32, sidebar_width: f32) -> usize {
    grid_columns_for_width(viewport - sidebar_width)
}

/// Icon-grid column count for the width left after the sidebar, folding the
/// row padding and inter-cell gaps into `grid_columns`.
pub(crate) fn grid_columns_for_width(content_width: f32) -> usize {
    grid_columns(
        content_width - GRID_ROW_PADDING_PX - GRID_GAP_PX,
        GRID_CELL_WIDTH_PX + GRID_GAP_PX,
    )
}
