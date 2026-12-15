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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status_format::trash_load_error_status;
    use crate::strings::STATUS_ERROR_PREFIX;
    use crate::ViewSource;

    #[test]
    fn empty_state_covers_all_views() {
        use empty_state_message;
        use ViewSource;

        let (title, hint) = empty_state_message(ViewSource::Directory, false, None, 0, 0).unwrap();
        assert_eq!(title, "このフォルダは空です");
        assert!(hint.unwrap().contains("ドロップ"));

        let (title, hint) = empty_state_message(ViewSource::Search, false, None, 0, 0).unwrap();
        assert_eq!(title, "一致する項目がありません");
        assert!(hint.unwrap().contains("検索語"));

        let (title, hint) = empty_state_message(ViewSource::Search, false, None, 5, 0).unwrap();
        assert_eq!(title, "絞り込みで全て除外されました");
        assert!(hint.unwrap().contains("拡張子"));

        let (title, hint) = empty_state_message(ViewSource::Trash, false, None, 0, 0).unwrap();
        assert_eq!(title, "ゴミ箱は空です");
        assert!(hint.unwrap().contains("完全削除"));

        let (title, _) = empty_state_message(ViewSource::Directory, false, None, 5, 0).unwrap();
        assert!(title.contains("隠しファイル 5 件"));

        // V13: Trash rejects Ctrl+H, so it must not suggest the chord
        // unconditionally; the recovery route is to leave Trash first.
        let (title, _) = empty_state_message(ViewSource::Trash, false, None, 5, 0).unwrap();
        assert_eq!(
            title,
            "隠しファイル 5 件が非表示です（ゴミ箱を出て Ctrl+H で表示）"
        );
        assert!(title.contains("ゴミ箱を出て Ctrl+H"));
        assert!(!title.contains("（Ctrl+H で表示）"));

        let (title, _) = empty_state_message(ViewSource::Directory, true, None, 0, 0).unwrap();
        assert_eq!(title, "読み込み中…");

        // AC07: the load-error recovery hint is view-specific. Ctrl+L only
        // applies to the Directory view; Trash advertises the working exit
        // chords (Alt+← / Backspace) and Search advertises Esc.
        let (title, hint) =
            empty_state_message(ViewSource::Directory, false, Some("読めません"), 0, 0).unwrap();
        assert_eq!(title, "エラー: 読めません");
        assert_eq!(
            hint.as_deref(),
            Some(crate::strings::LOAD_ERROR_HINT_DIRECTORY)
        );
        assert!(hint.unwrap().contains("Ctrl+L"));

        let (_, hint) =
            empty_state_message(ViewSource::Trash, false, Some("読めません"), 0, 0).unwrap();
        assert_eq!(hint.as_deref(), Some(crate::strings::LOAD_ERROR_HINT_TRASH));
        let trash_hint = hint.unwrap();
        assert!(trash_hint.contains("F5"));
        // AD02: Esc does not leave Trash, so the hint must advertise the
        // actual exit chords instead of promising a key that only cancels ops.
        assert!(trash_hint.contains("Alt+←"), "{trash_hint}");
        assert!(trash_hint.contains("Backspace"), "{trash_hint}");
        assert!(!trash_hint.contains("Esc"), "{trash_hint}");
        assert!(!trash_hint.contains("Ctrl+L"));

        let (_, hint) =
            empty_state_message(ViewSource::Search, false, Some("読めません"), 0, 0).unwrap();
        assert_eq!(
            hint.as_deref(),
            Some(crate::strings::LOAD_ERROR_HINT_SEARCH)
        );
        let search_hint = hint.unwrap();
        assert!(search_hint.contains("F5"));
        assert!(search_hint.contains("Esc"));
        assert!(!search_hint.contains("Ctrl+L"));

        assert!(empty_state_message(ViewSource::Directory, false, None, 3, 2).is_none());
    }

    #[test]
    fn empty_state_error_overlay_prefixed_exactly_once() {
        use super::{empty_state_message, ViewSource};

        // AD01: `reload_trash` stores a status that already carries
        // STATUS_ERROR_PREFIX, so the overlay must not add a second one.
        let error = trash_load_error_status("permission denied");
        let (title, hint) =
            empty_state_message(ViewSource::Trash, false, Some(&error), 0, 0).unwrap();

        assert_eq!(title, error);
        assert_eq!(
            title.matches(STATUS_ERROR_PREFIX).count(),
            1,
            "overlay must show the error prefix exactly once: {title}"
        );
        let doubled = format!("{STATUS_ERROR_PREFIX}{STATUS_ERROR_PREFIX}");
        assert!(!title.contains(&doubled), "doubled prefix in: {title}");
        assert_eq!(hint.as_deref(), Some(crate::strings::LOAD_ERROR_HINT_TRASH));

        // A plain (unprefixed) error still gets exactly one prefix.
        let (plain_title, _) =
            empty_state_message(ViewSource::Trash, false, Some("読めません"), 0, 0).unwrap();
        assert_eq!(plain_title, format!("{STATUS_ERROR_PREFIX}読めません"));
        assert_eq!(plain_title.matches(STATUS_ERROR_PREFIX).count(), 1);
    }
}
