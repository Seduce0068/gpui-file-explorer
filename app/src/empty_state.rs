use crate::load_error_overlay_text;
use crate::strings::{
    EMPTY_DIRECTORY, EMPTY_FILTERED, EMPTY_SEARCH, EMPTY_TRASH, LOADING, LOAD_ERROR_HINT_DIRECTORY,
    LOAD_ERROR_HINT_SEARCH, LOAD_ERROR_HINT_TRASH,
};
use crate::ViewSource;

/// Message + optional hint shown in the middle of the list area when there is
/// nothing to render (or an error/loading state is active).
pub(crate) fn empty_state_message(
    view: ViewSource,
    loading: bool,
    error: Option<&str>,
    all_entries: usize,
    entries: usize,
) -> Option<(String, Option<String>)> {
    if let Some(error) = error {
        // U-20: an error overlay with no next action leaves the user stuck.
        // AC07: the recovery chord depends on the view — Ctrl+L is only useful
        // in the Directory view, while Trash/Search offer Esc instead.
        let hint = match view {
            ViewSource::Directory => LOAD_ERROR_HINT_DIRECTORY,
            ViewSource::Trash => LOAD_ERROR_HINT_TRASH,
            ViewSource::Search => LOAD_ERROR_HINT_SEARCH,
        };
        // U06: some load errors (notably the trash path) already carry
        // STATUS_ERROR_PREFIX at their source. Route through the shared
        // helper so the overlay never prints "エラー: エラー: …".
        return Some((load_error_overlay_text(error), Some(hint.to_string())));
    }
    if loading {
        return Some((LOADING.to_string(), None));
    }
    if all_entries == 0 {
        return Some(match view {
            ViewSource::Trash => (EMPTY_TRASH.0.to_string(), Some(EMPTY_TRASH.1.to_string())),
            ViewSource::Search => (EMPTY_SEARCH.0.to_string(), Some(EMPTY_SEARCH.1.to_string())),
            ViewSource::Directory => (
                EMPTY_DIRECTORY.0.to_string(),
                Some(EMPTY_DIRECTORY.1.to_string()),
            ),
        });
    }
    if entries == 0 {
        return Some(match view {
            ViewSource::Search => (
                EMPTY_FILTERED.0.to_string(),
                Some(EMPTY_FILTERED.1.to_string()),
            ),
            // V13: `toggle_hidden` rejects Ctrl+H in Trash, so the generic
            // hint would suggest a chord that cannot work here.
            ViewSource::Trash => (crate::strings::empty_hidden_only_trash(all_entries), None),
            ViewSource::Directory => (crate::strings::empty_hidden_only(all_entries), None),
        });
    }
    None
}
