// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`grid_tests`) for `crate::model`.

use super::{grid_columns, grid_row_count};

#[test]
fn columns_are_at_least_one() {
    assert_eq!(grid_columns(0.0, 100.0), 1);
    assert_eq!(grid_columns(50.0, 100.0), 1);
    assert_eq!(grid_columns(1000.0, 100.0), 10);
    assert_eq!(grid_columns(-5.0, 100.0), 1);
    assert_eq!(grid_columns(1000.0, 0.0), 1);
    // Non-finite widths must not produce a bogus (or panicking) column count.
    assert_eq!(grid_columns(f32::NAN, 100.0), 1);
    assert_eq!(grid_columns(f32::INFINITY, 100.0), 1);
    assert_eq!(grid_columns(f32::NEG_INFINITY, 100.0), 1);
}

#[test]
fn row_count_rounds_up() {
    assert_eq!(grid_row_count(0, 4), 0);
    assert_eq!(grid_row_count(1, 4), 1);
    assert_eq!(grid_row_count(4, 4), 1);
    assert_eq!(grid_row_count(5, 4), 2);
    assert_eq!(grid_row_count(8, 4), 2);
    assert_eq!(grid_row_count(5, 0), 0);
}
