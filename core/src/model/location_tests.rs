// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`location_tests`) for `crate::model`.

use super::resolve_location_input;
use std::path::{Path, PathBuf};

fn cwd() -> PathBuf {
    PathBuf::from("/work/dir")
}

fn home() -> PathBuf {
    PathBuf::from("/home/user")
}

#[test]
fn empty_input_is_rejected() {
    assert!(resolve_location_input(&cwd(), "   ", Some(&home())).is_err());
}

#[test]
fn absolute_paths_are_used_as_is() {
    assert_eq!(
        resolve_location_input(&cwd(), "/tmp", Some(&home())).unwrap(),
        PathBuf::from("/tmp")
    );
}

#[test]
fn relative_paths_resolve_against_cwd() {
    assert_eq!(
        resolve_location_input(&cwd(), "sub/../x", Some(&home())).unwrap(),
        PathBuf::from("/work/dir/sub/../x")
    );
}

#[test]
fn tilde_expands_to_home() {
    assert_eq!(
        resolve_location_input(&cwd(), "~", Some(&home())).unwrap(),
        home()
    );
    assert_eq!(
        resolve_location_input(&cwd(), "~/docs", Some(&home())).unwrap(),
        Path::new("/home/user/docs")
    );
    assert!(resolve_location_input(&cwd(), "~/docs", None).is_err());
    assert!(resolve_location_input(&cwd(), "~", None).is_err());
}

#[test]
fn other_tilde_forms_are_literal() {
    assert_eq!(
        resolve_location_input(&cwd(), "~user", Some(&home())).unwrap(),
        PathBuf::from("/work/dir/~user")
    );
}
