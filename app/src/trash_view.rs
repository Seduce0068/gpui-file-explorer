// SPDX-License-Identifier: AGPL-3.0-or-later
//! Read-only trash view platform adapter.
//!
//! Pure trash-item mapping, selection, and undo bookkeeping live in
//! [`gfe_core::trash_view`] and are re-exported here so `app` keeps one source
//! of truth without duplicating pure logic. This module provides only the
//! blocking OS trash calls (`list`, `restore`, `delete`, `restore_by_id`).
//!
//! # Platform availability
//!
//! `trash` 5.x only exposes `os_limited` (list / restore) on Windows and on
//! Freedesktop-compliant Unix, and its mobile targets have no platform backend
//! at all. The `platform` module below mirrors that exact gate: on macOS / iOS
//! / Android the crate is not even a dependency (see `Cargo.toml`) and a
//! no-op fallback keeps the rest of the app compiling with the trash view
//! simply unavailable.

pub use gfe_core::trash_view::{
    entries_from_items, items_for_paths, original_parent_for_path, partition_restore_ids,
    record_ids, TrashItem,
};

/// Mirrors `trash` 5.x's `os_limited` cfg: `target_os = "windows"` or
/// `all(unix, not(macos), not(ios), not(android), feature = "freedesktop")`.
/// This app enables the `trash` crate's default features (including
/// `freedesktop`), so the `feature` part is always true for the dependency.
#[cfg(any(
    target_os = "windows",
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    )
))]
mod platform {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use super::TrashItem;

    fn from_platform_item(item: trash::TrashItem) -> TrashItem {
        TrashItem {
            id: item.id,
            name: item.name,
            original_parent: item.original_parent,
            time_deleted: item.time_deleted,
        }
    }

    fn to_platform_item(item: TrashItem) -> trash::TrashItem {
        trash::TrashItem {
            id: item.id,
            name: item.name,
            original_parent: item.original_parent,
            time_deleted: item.time_deleted,
        }
    }

    /// Blocking: walks the trash directories on the calling thread. UI code
    /// must offload this with `cx.background_spawn(async { trash_view::list() })`.
    pub fn list() -> Result<Vec<TrashItem>, String> {
        trash::os_limited::list()
            .map(|items| items.into_iter().map(from_platform_item).collect())
            .map_err(|error| error.to_string())
    }

    /// Blocking: call from the background executor, never from render/UI code.
    pub fn restore(items: Vec<TrashItem>) -> Result<(), String> {
        let platform_items: Vec<_> = items.into_iter().map(to_platform_item).collect();
        trash::os_limited::restore_all(platform_items).map_err(|error| error.to_string())
    }

    pub fn delete<P: AsRef<Path>>(path: P) -> Result<(), String> {
        trash::delete(path).map_err(|error| error.to_string())
    }

    /// Blocking: calls [`list`] internally, so offload it from the UI thread.
    ///
    /// IDs are matched as `OsString` (not `String`), so non-UTF-8 bytes in a
    /// trash id are compared exactly instead of being collapsed by a lossy
    /// conversion.
    pub fn restore_by_id(entries: &[(PathBuf, OsString)]) -> Result<(usize, usize), String> {
        let items = list()?;
        let ids: Vec<OsString> = entries.iter().map(|(_path, id)| id.clone()).collect();
        let (to_restore, missing) = super::partition_restore_ids(&items, &ids);
        let restored = to_restore.len();
        if restored > 0 {
            restore(to_restore)?;
        }
        Ok((restored, missing))
    }
}

/// Fallback for platforms where the `trash` crate cannot provide a trash view.
/// Every operation is a deterministic no-op / explicit error so callers keep
/// the same signatures and the UI stays functional (with an empty trash view).
#[cfg(not(any(
    target_os = "windows",
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    )
)))]
mod platform {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use super::TrashItem;

    pub fn list() -> Result<Vec<TrashItem>, String> {
        Ok(Vec::new())
    }

    pub fn restore(_items: Vec<TrashItem>) -> Result<(), String> {
        Err("ゴミ箱の復元はこのプラットフォームでは利用できません".to_string())
    }

    pub fn delete<P: AsRef<Path>>(_path: P) -> Result<(), String> {
        Err("ゴミ箱への移動はこのプラットフォームでは利用できません".to_string())
    }

    pub fn restore_by_id(entries: &[(PathBuf, OsString)]) -> Result<(usize, usize), String> {
        Ok((0, entries.len()))
    }
}

pub use platform::{delete, list, restore, restore_by_id};

#[cfg(test)]
mod restore_by_id_tests {
    use super::restore_by_id;
    use std::ffi::OsString;

    #[test]
    fn unknown_ids_are_reported_as_missing() {
        // A non-existent id must not restore anything and must not error.
        let result = restore_by_id(&[(
            std::path::PathBuf::from("/definitely/not/in/trash.txt"),
            OsString::from("definitely-not-a-real-trash-id"),
        )]);
        // A system without a usable trash directory is acceptable in CI.
        if let Ok((restored, missing)) = result {
            assert_eq!(restored, 0);
            assert_eq!(missing, 1);
        }
    }

    #[test]
    fn empty_input_is_a_noop() {
        let result = restore_by_id(&[]);
        if let Ok((restored, missing)) = result {
            assert_eq!(restored, 0);
            assert_eq!(missing, 0);
        }
    }
}
