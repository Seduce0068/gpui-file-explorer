use gpui_kit::{point, px, Bounds, Pixels, Point};

use crate::keymap::{KeyAction, KeyMap};
use crate::strings::{STATUS_CANCELLED, STATUS_CHANGED, STATUS_RESCAN_FAILED, STATUS_SEARCH_STALE};
use crate::ViewSource;

/// Status shown after a search-filter refresh (kind/extension/name/sort).
///
/// The watcher may have flagged the snapshot as stale
/// ([`STATUS_SEARCH_STALE`]); a mere filter tweak must not bury that
/// "再検索が必要です" notice under a plain result count. When the summary is
/// already that same sentinel (the Rescan/Renamed watch branch composes it),
/// keep it as-is instead of duplicating the warning.
///
/// AR01: the same applies to a held [`STATUS_RESCAN_FAILED`]. A filter tweak
/// only recomputes the existing snapshot — it is not a successful read — so
/// it must not replace the failure notice before
/// [`clear_rescan_failure_after_successful_read`] gets to clear it.
pub(crate) fn search_filter_status(current: &str, summary: String) -> String {
    if current.starts_with(STATUS_RESCAN_FAILED) {
        return current.to_string();
    }
    if current.starts_with(STATUS_SEARCH_STALE) && !summary.starts_with(STATUS_SEARCH_STALE) {
        format!("{STATUS_SEARCH_STALE}・{summary}")
    } else {
        summary
    }
}

/// Status left behind when the Search view closes (BB17).
///
/// Esc on an in-flight search now reports the same completion notice as a
/// cancelled transfer, so search cancellation is not silently swallowed. An
/// idle search bar stays silent: closing it must not bury an earlier message.
/// Kept pure so both branches are unit-testable without a GPUI `Context`.
pub(crate) fn search_close_status(was_running: bool) -> String {
    if was_running {
        STATUS_CANCELLED.to_string()
    } else {
        String::new()
    }
}

/// Status for directory watch events that would report `STATUS_CHANGED` (Z02).
///
/// F5 (`Reload`) reaches the keymap even in the Search view, where `reload()`
/// intentionally does nothing to preserve the search listing. In that view we
/// re-run the current query instead, so the advertised recovery key works
/// (AC10). Every other view uses the normal directory reload.
pub(crate) fn reload_reruns_search(view: ViewSource) -> bool {
    matches!(view, ViewSource::Search)
}

/// Whether the "Forward" action is meaningful in the current view.
///
/// Back and Up deliberately leave the trash, but Forward has no target there:
/// advertising it as enabled while `go_forward` merely called `exit_trash`
/// misled users (BE15). One pure predicate drives both the toolbar state and
/// the key/action handler so they cannot drift apart.
pub(crate) fn forward_enabled(view: ViewSource, can_go_forward: bool) -> bool {
    view != ViewSource::Trash && can_go_forward
}

/// A failed reconciliation sets `STATUS_RESCAN_FAILED` with its F5 recovery
/// hint and must stay visible until the next *successful* read (strings.rs
/// F6-36). The watch sites all route their "changed" notice through this helper
/// so a bare watch event cannot bury the failure under a green status.
/// `STATUS_SEARCH_STALE` is the Search-view form of the same watch notice (it
/// starts with `STATUS_CHANGED`), so it must be guarded too: otherwise the
/// Rescan/Renamed branch in the Search watch loop would overwrite a held
/// failure (AC01).
/// Any other `next` status (a success path, or a different failure) passes
/// through unchanged, so the guard does not pin the status permanently.
pub(crate) fn reconcile_aware_status(current: &str, next: &str) -> String {
    if current.starts_with(STATUS_RESCAN_FAILED)
        && (next == STATUS_CHANGED || next == STATUS_SEARCH_STALE)
    {
        current.to_string()
    } else {
        next.to_string()
    }
}

/// The successful half of the F6-36 "keep RESCAN_FAILED until the next
/// successful read" contract: once a fresh read lands, clear the stale failure
/// notice so the bar is not stuck red forever (Z14). Other statuses are left
/// untouched.
pub(crate) fn clear_rescan_failure_status(current: &str) -> Option<String> {
    current.starts_with(STATUS_RESCAN_FAILED).then(String::new)
}

/// End the F6-36 RESCAN_FAILED hold after a successful directory read.
///
/// Both fresh-read paths go through here — the F5 `reload` success branch and
/// the 10s `reconcile` success branch (including the no-fingerprint-change
/// case) — so the two cannot drift apart. Only a held failure notice is
/// replaced; every other status passes through untouched. Returns whether a
/// notice was actually cleared, which lets callers/tests observe the change.
pub(crate) fn clear_rescan_failure_after_successful_read(status: &mut String) -> bool {
    if let Some(cleared) = clear_rescan_failure_status(status) {
        *status = cleared;
        true
    } else {
        false
    }
}

/// Keys forwarded to the normal keymap while the search view is open and no
/// search text input owns focus. Text editing keys stay with the query field;
/// once focus moves to the result list, navigation, copy, F4 (terminal) and
/// Ctrl+Q (quit) reach the existing handlers. Alt variants keep their prior
/// (blocked) behaviour. Ctrl+C / Ctrl+Q are unshifted only: Ctrl+Shift+C maps
/// to `CopyPath` (not an allowed Search action), so the hardcoded OR must not
/// forward it regardless of shift (AC02).
pub(crate) fn search_view_key_allowed(key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
    if alt {
        return false;
    }
    matches!(
        key,
        "up" | "down" | "pageup" | "pagedown" | "home" | "end" | "enter" | "f4"
    ) || (ctrl && !shift && matches!(key, "c" | "q"))
}

/// The actions the Search-view allowlist above is meant to reach. Checking the
/// resolved action (not just the shipped keystroke) means a rebind of one of
/// them still fires while browsing results (finding 4). OpenSettings belongs
/// here too: Ctrl+, must open preferences even while browsing results (L04).
/// Destructive actions such as trash/restore stay blocked because they are not
/// in this set. Reload (F5) belongs here so the "F5 で再読込" recovery hint on
/// `STATUS_RESCAN_FAILED` is advertised by a key that is actually reachable
/// while browsing results; `reload` keeps the search query untouched (AC03).
/// BF10: Undo/Redo/ToggleUndoHistory are history actions, not destructive
/// filesystem actions, so browsing results must be able to reach them. The
/// text-input focus guard still eats those chords while typing, so they only
/// fire when the result list (or root) owns focus.
pub(crate) fn search_view_action_allowed(action: KeyAction) -> bool {
    matches!(
        action,
        KeyAction::MoveUp
            | KeyAction::MoveDown
            | KeyAction::PageUp
            | KeyAction::PageDown
            | KeyAction::SelectFirst
            | KeyAction::SelectLast
            | KeyAction::OpenSelected
            | KeyAction::OpenTerminal
            | KeyAction::OpenSettings
            | KeyAction::OpenContextMenu
            | KeyAction::Copy
            | KeyAction::Quit
            | KeyAction::Reload
            | KeyAction::Undo
            | KeyAction::Redo
            | KeyAction::ToggleUndoHistory
    )
}

/// Whether a keystroke reaches the normal keymap while browsing Search
/// results. Keeps the original hardcoded keys and additionally honours any
/// keymap rebind of an allowed action.
pub(crate) fn search_view_key_reaches_keymap(
    keymap: &KeyMap,
    key: &str,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> bool {
    // AB01: the keymap-rebind path must not resurrect Alt chords that the
    // allowlist deliberately rejects. Reject Alt before consulting the keymap;
    // otherwise rebinding an allowed action (e.g. Copy) to ctrl+alt+y makes the
    // keymap side return that action and Alt keys leak through in Search view.
    if alt {
        return false;
    }
    search_view_key_allowed(key, ctrl, shift, alt)
        || search_view_action_allowed(keymap.resolve(key, ctrl, shift, alt))
}

/// Final Search-view routing decision, including the text-input focus guard
/// (AE01). `action` is the keystroke's resolved keymap action and
/// `reaches_keymap` is [`search_view_key_reaches_keymap`] for the same
/// keystroke; keeping the whole decision in a pure helper makes the input-
/// focused branch directly testable without a GPUI `Window`.
///
/// While a query text field owns focus every key stays with the input —
/// F4 / Ctrl+Q included, per the documented contract — except `Reload`:
/// F5 (and its Ctrl+R alias, or any rebind) must still re-run the current
/// query, because that is the recovery key advertised by
/// `STATUS_RESCAN_FAILED` and `LOAD_ERROR_HINT_SEARCH` (AC10). Checking the
/// resolved action rather than a hardcoded F5 keeps rebinds working.
pub(crate) fn search_view_key_reaches_dispatch(
    input_focused: bool,
    action: KeyAction,
    reaches_keymap: bool,
) -> bool {
    reaches_keymap && (!input_focused || matches!(action, KeyAction::Reload))
}

/// Actions that dismiss the undo-history dialog through the keymap route.
/// Escape is handled literally before this helper is reached; the toggle
/// chord that opened the dialog must also close it, while Undo/Redo keep
/// their execute-and-dismiss behaviour (BC07). `KeyAction::None` is not a
/// close action, so ordinary typing inside the dialog stays inert.
pub(crate) fn undo_history_key_closes(action: KeyAction) -> bool {
    matches!(
        action,
        KeyAction::Undo | KeyAction::Redo | KeyAction::ToggleUndoHistory
    )
}

/// Search-view early route for `FocusSearchName`, which must reach the name
/// filter even while the query input owns focus. AB01 rejects every Alt chord
/// before consulting the keymap; this bypass used to skip that check, so an
/// Alt rebind of FocusSearchName stole keys from the query field (BC17).
pub(crate) fn focus_search_name_key_reaches_dispatch(alt: bool, action: KeyAction) -> bool {
    !alt && action == KeyAction::FocusSearchName
}

/// Pick the point at which a keyboard-opened context menu is anchored.
///
/// `UniformListScrollHandle` does not publish per-item bounds, so the selected
/// row's centre is derived from the list viewport, the current scroll offset
/// and the measured row height (`contents.height / item_count`) instead. The
/// result is clamped into the viewport so the synthetic right-click always
/// lands inside a painted row. In grid mode `column` carries
/// `(column index, column count)` so the point lands on the selected cell
/// rather than the gap between two cells. Pure so it is unit-testable without
/// a GPUI window (NW08).
pub(crate) fn context_menu_anchor(
    viewport: Bounds<Pixels>,
    scroll_y: Pixels,
    row_height: f64,
    row: usize,
    column: Option<(usize, usize)>,
) -> Point<Pixels> {
    let top = viewport.top().to_f64();
    let bottom = viewport.bottom().to_f64();
    let y = (top + scroll_y.to_f64() + row_height * (row as f64 + 0.5)).clamp(top, bottom);
    let x = match column {
        Some((index, count)) if count > 0 && index < count => {
            // The viewport width includes padding and gaps; dividing by the
            // column count keeps the point well inside the selected cell.
            viewport.origin.x.to_f64()
                + (viewport.size.width.to_f64() / count as f64) * (index as f64 + 0.5)
        }
        _ => viewport.center().x.to_f64(),
    };
    point(px(x as f32), px(y as f32))
}
