// SPDX-License-Identifier: AGPL-3.0-or-later
//! Development-only `GPUI_FE_DEBUG_*` hooks and startup settings overrides.

#[cfg(any(debug_assertions, test))]
use std::path::{Path, PathBuf};

#[cfg(any(debug_assertions, test))]
use gfe_core::model::{SortKey, SortSpec};

#[cfg(any(debug_assertions, test))]
use crate::settings::Settings;

/// Development-only screenshot / deterministic smoke-test hooks.
///
/// Every field is driven by a `GPUI_FE_DEBUG_*` environment variable. Keeping
/// them in one struct lets `Explorer` expose a single field instead of twenty
/// unrelated flags.
#[derive(Default)]
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub(crate) struct DebugHooks {
    pub(crate) open_rename_once: bool,
    pub(crate) select_all_once: bool,
    pub(crate) open_trash_once: bool,
    pub(crate) restore_trash_once: bool,
    pub(crate) progress_once: bool,
    pub(crate) grid_once: bool,
    pub(crate) search_once: bool,
    pub(crate) properties_once: bool,
    pub(crate) help_once: bool,
    pub(crate) location_once: bool,
    pub(crate) preview_once: bool,
    pub(crate) undo_history_once: bool,
    pub(crate) undo: Option<String>,
    pub(crate) preview_report: bool,
    pub(crate) properties_size: bool,
    pub(crate) ephemeral: bool,
    pub(crate) tabs_once: bool,
    pub(crate) drop_path: Option<String>,
    pub(crate) drop_target: Option<String>,
}

impl DebugHooks {
    /// Read `GPUI_FE_DEBUG_*` hooks in debug builds only. Release builds
    /// never honour them so a leaked variable cannot touch real files.
    pub(crate) fn from_env() -> Self {
        #[cfg(not(debug_assertions))]
        {
            return Self::default();
        }
        #[cfg(debug_assertions)]
        {
            Self {
                open_rename_once: std::env::var_os("GPUI_FE_DEBUG_RENAME").is_some(),
                select_all_once: std::env::var_os("GPUI_FE_DEBUG_SELECT_ALL").is_some(),
                open_trash_once: std::env::var_os("GPUI_FE_DEBUG_TRASH").is_some(),
                restore_trash_once: std::env::var_os("GPUI_FE_DEBUG_TRASH_RESTORE").is_some(),
                progress_once: std::env::var_os("GPUI_FE_DEBUG_PROGRESS").is_some(),
                grid_once: std::env::var_os("GPUI_FE_DEBUG_GRID").is_some(),
                search_once: std::env::var_os("GPUI_FE_DEBUG_SEARCH").is_some(),
                properties_once: std::env::var_os("GPUI_FE_DEBUG_PROPERTIES").is_some(),
                help_once: std::env::var_os("GPUI_FE_DEBUG_HELP").is_some(),
                location_once: std::env::var_os("GPUI_FE_DEBUG_LOCATION").is_some(),
                preview_once: std::env::var_os("GPUI_FE_DEBUG_PREVIEW").is_some(),
                preview_report: std::env::var_os("GPUI_FE_DEBUG_PREVIEW_REPORT").is_some(),
                undo: std::env::var("GPUI_FE_DEBUG_UNDO").ok(),
                undo_history_once: std::env::var_os("GPUI_FE_DEBUG_UNDO_HISTORY").is_some(),
                properties_size: std::env::var_os("GPUI_FE_DEBUG_PROPERTIES_SIZE").is_some(),
                ephemeral: [
                    "GPUI_FE_DEBUG_TABS",
                    "GPUI_FE_DEBUG_RECENT",
                    "GPUI_FE_DEBUG_BOOKMARKS",
                    "GPUI_FE_DEBUG_SEARCH",
                    "GPUI_FE_DEBUG_SEARCH_SCOPE",
                    "GPUI_FE_DEBUG_SEARCH_NAME",
                    "GPUI_FE_DEBUG_GRID",
                    "GPUI_FE_DEBUG_PROPERTIES",
                    "GPUI_FE_DEBUG_PROPERTIES_SIZE",
                    "GPUI_FE_DEBUG_HELP",
                    "GPUI_FE_DEBUG_DROP_PATH",
                    "GPUI_FE_DEBUG_SORT",
                    "GPUI_FE_DEBUG_SEARCH_HISTORY",
                    "GPUI_FE_DEBUG_TAB_MOVE",
                    "GPUI_FE_DEBUG_LOCATION",
                    "GPUI_FE_DEBUG_PREVIEW",
                    "GPUI_FE_DEBUG_PREVIEW_REPORT",
                    "GPUI_FE_DEBUG_UNDO",
                    "GPUI_FE_DEBUG_UNDO_HISTORY",
                ]
                .iter()
                .any(|name| std::env::var_os(name).is_some()),
                tabs_once: std::env::var_os("GPUI_FE_DEBUG_TABS").is_some(),
                drop_path: std::env::var("GPUI_FE_DEBUG_DROP_PATH").ok(),
                drop_target: std::env::var("GPUI_FE_DEBUG_DROP_TARGET").ok(),
            }
        }
    }
}

/// The subset of development env hooks that mutate freshly loaded settings.
/// Keeping them in their own value lets the mutations be exercised without a
/// GPUI context and without touching the process environment.
#[derive(Clone, Copy, Default)]
#[cfg(any(debug_assertions, test))]
pub(crate) struct DebugSettingsOverrides {
    pub(crate) sort_kind: bool,
    pub(crate) recent: bool,
    pub(crate) bookmarks: bool,
    pub(crate) search_history: bool,
}

/// Apply the startup debug overrides to `settings`.
///
/// All environment access lives in `Explorer::new` behind
/// `#[cfg(debug_assertions)]`; this function is pure with respect to the
/// environment. Passing the default (every flag false) models the release
/// path exactly: not a single settings field is touched.
#[cfg(any(debug_assertions, test))]
pub(crate) fn apply_debug_settings_overrides(
    settings: &mut Settings,
    start_dir: &Path,
    overrides: DebugSettingsOverrides,
) {
    if overrides.sort_kind {
        settings.sort = SortSpec {
            key: SortKey::Kind,
            dir: crate::model::SortDir::Asc,
            dirs_first: true,
        };
    }
    if overrides.recent {
        settings.record_recent(start_dir);
        if let Some(home) = dirs::home_dir() {
            settings.record_recent(&home);
        }
        settings.record_recent(&PathBuf::from("/"));
    }
    if overrides.bookmarks {
        settings.bookmarks.clear();
        settings.toggle_bookmark(start_dir);
        if let Some(home) = dirs::home_dir() {
            settings.toggle_bookmark(&home);
        }
        settings.toggle_bookmark(&PathBuf::from("/"));
    }
    if overrides.search_history {
        settings.recent_searches = vec!["TODO".to_string(), "rs".to_string(), "config".to_string()];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_settings_overrides_defaults_leave_settings_untouched() {
        // Release builds never reach the override path: `DebugHooks::from_env`
        // returns `DebugHooks::default()` and `Explorer::new` compiles the whole
        // block out. An all-false override set models that state exactly, so
        // the user's real settings must not change at all.
        let mut settings = Settings::default();
        let expected = settings.clone();
        apply_debug_settings_overrides(
            &mut settings,
            &PathBuf::from("/tmp/gpui-fe-no-debug"),
            DebugSettingsOverrides::default(),
        );
        assert_eq!(settings, expected);
    }

    #[test]
    fn debug_settings_overrides_apply_when_enabled() {
        // Guard against a vacuous regression test: with the hooks enabled the
        // very same function really does mutate the four settings fields.
        let start_dir = PathBuf::from("/tmp/gpui-fe-debug-start");
        let mut settings = Settings::default();
        apply_debug_settings_overrides(
            &mut settings,
            &start_dir,
            DebugSettingsOverrides {
                sort_kind: true,
                recent: true,
                bookmarks: true,
                search_history: true,
            },
        );
        assert_eq!(settings.sort.key, SortKey::Kind);
        assert!(settings.recent_dirs.contains(&start_dir));
        assert!(settings.bookmarks.contains(&start_dir));
        assert_eq!(
            settings.recent_searches,
            vec!["TODO".to_string(), "rs".to_string(), "config".to_string()]
        );
    }
}
