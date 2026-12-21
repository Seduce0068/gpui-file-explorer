// SPDX-License-Identifier: AGPL-3.0-or-later
//! Core string constants, status wording, and source-guard tests.

use super::*;
use crate::model::compare_names;
use std::cmp::Ordering;

fn entry(name: &str, is_dir: bool, is_symlink: bool) -> crate::model::Entry {
    crate::model::Entry {
        name: name.into(),
        name_text: name.into(),
        sort_key: name.to_lowercase(),
        path: std::path::PathBuf::from(name),
        is_dir,
        is_file: false,
        is_symlink,
        size: 0,
        modified: None,
    }
}

/// Concatenated `strings` sources for the source-guard tests that used to
/// inspect `strings/mod.rs` alone before it was split into submodules.
fn strings_source() -> String {
    [
        include_str!("../mod.rs"),
        include_str!("../help.rs"),
        include_str!("../status.rs"),
    ]
    .concat()
}

mod part1;
mod part2;
mod part3;
