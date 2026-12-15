// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pure directory-listing, middle-click tab target, and open-cap helpers.

use std::path::{Path, PathBuf};

use gfe_core::model::{visible_entries, Entry, SortOrder};
use gfe_core::search::{filter_results, SearchKind};

/// Target of a middle click on a row: a directory row opens that directory in
/// the new tab; a file row (or any non-directory entry) keeps the current
/// directory. Pure so the rule can be tested without a GPUI window.
pub(crate) fn middle_click_tab_dir(entry: &Entry, cwd: &Path) -> PathBuf {
    if entry.is_dir {
        entry.path.clone()
    } else {
        cwd.to_path_buf()
    }
}

/// BM07: 同時に既定アプリへ渡す項目数の上限。検索の `SEARCH_GLOBAL_CAP` と同じ
/// 「上限を超えた件数を通知する」パターンを使い、誤操作で数十件のアプリが
/// 起動しないようにする。
pub(crate) const OPEN_SELECTED_CAP: usize = 20;

/// `OPEN_SELECTED_CAP` 適用の純粋ヘルパー。除外件数も返して通知に使う。
pub(crate) fn capped_open_paths(paths: &[PathBuf], cap: usize) -> (Vec<PathBuf>, usize) {
    let keep = paths.len().min(cap);
    (paths[..keep].to_vec(), paths.len() - keep)
}

/// BM10: directory listing after the incremental name filter.
///
/// `filter_results` supplies the same case-insensitive substring rule as the
/// search bar; `visible_entries` then applies the hidden-file rule and the
/// shared comparator. Callers keep fingerprinting the **unfiltered**
/// `all_entries`, so a filter change is never mistaken for an on-disk change.
pub(crate) fn directory_view_entries(
    all: &[Entry],
    show_hidden: bool,
    order: SortOrder,
    name_filter: Option<&str>,
) -> Vec<Entry> {
    let filtered = filter_results(all, SearchKind::All, None, name_filter);
    visible_entries(&filtered, show_hidden, order)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    #[test]
    fn middle_click_tab_dir_uses_directory_row_or_cwd() {
        let cwd = PathBuf::from("/work/project");
        let file = Entry {
            name: OsString::from("item"),
            name_text: "item".to_string(),
            sort_key: "item".to_string(),
            path: PathBuf::from("/work/project/item"),
            is_dir: false,
            is_file: false,
            is_symlink: false,
            size: 0,
            modified: None,
        };
        // A file row keeps the listing's directory (not the file's parent).
        assert_eq!(middle_click_tab_dir(&file, &cwd), cwd);
        let directory = Entry {
            is_dir: true,
            is_file: false,
            ..file
        };
        assert_eq!(
            middle_click_tab_dir(&directory, &cwd),
            PathBuf::from("/work/project/item")
        );
    }
}
