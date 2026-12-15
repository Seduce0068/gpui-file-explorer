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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{KeyAction, KeyMap};
    use crate::palette::{status_color, C_GREEN, C_RED};
    use crate::strings::{SEARCH_IN_PROGRESS_LABEL, STATUS_RESCAN_FAILED, STATUS_SEARCH_STALE};

    #[test]
    fn successful_reconcile_clears_the_held_rescan_failure() {
        let failed = format!("{STATUS_RESCAN_FAILED}: permission denied");
        assert_eq!(
            clear_rescan_failure_status(&failed),
            Some(String::new()),
            "a fresh successful read clears the stale failure"
        );
        assert_eq!(
            clear_rescan_failure_status(STATUS_CHANGED),
            None,
            "unrelated statuses must be left untouched"
        );
        assert_eq!(clear_rescan_failure_status(""), None);
    }

    #[test]
    fn search_view_key_routing_is_limited_to_navigation_and_copy() {
        use super::{search_view_key_allowed, search_view_key_reaches_keymap};

        for key in ["up", "down", "pageup", "pagedown", "home", "end", "enter"] {
            assert!(
                search_view_key_allowed(key, false, false, false),
                "blocked {key}"
            );
            assert!(
                !search_view_key_allowed(key, false, false, true),
                "Alt+{key} must keep its old behaviour"
            );
        }
        assert!(search_view_key_allowed("c", true, false, false));
        // F4 (terminal) and Ctrl+Q (quit) are global actions: they must reach
        // normal dispatch while browsing results, but stay blocked in the input.
        // The input-focus guard lives in `on_key_down`, not in this pure helper.
        assert!(search_view_key_allowed("f4", false, false, false));
        assert!(!search_view_key_allowed("f4", false, false, true));
        assert!(search_view_key_allowed("q", true, false, false));
        assert!(!search_view_key_allowed("q", false, false, false));
        assert!(!search_view_key_allowed("q", true, true, false));
        for (key, ctrl) in [
            ("c", false),
            ("a", true),
            ("escape", false),
            ("f2", false),
            ("delete", false),
        ] {
            assert!(
                !search_view_key_allowed(key, ctrl, false, false),
                "unexpectedly forwarded {key} (ctrl={ctrl})"
            );
        }

        // AC02: the hardcoded Ctrl+C / Ctrl+Q shortcuts must be unshifted.
        // Ctrl+Shift+C resolves to `CopyPath`, which is not an allowed Search
        // action, so the old shift-blind hardcoded OR leaked it to the keymap.
        assert!(!search_view_key_allowed("c", true, true, false));
        assert!(search_view_key_allowed("c", true, false, false));
        assert!(!search_view_key_allowed("q", true, true, false));
        let default = KeyMap::default_keymap();
        assert_eq!(default.resolve("c", true, true, false), KeyAction::CopyPath);
        assert!(!search_view_key_reaches_keymap(
            &default, "c", true, true, false
        ));
        // Contrast: plain Ctrl+C still reaches normal dispatch.
        assert!(search_view_key_reaches_keymap(
            &default, "c", true, false, false
        ));
        // Ctrl+Shift+Q resolves to Quit (its binding is shift-agnostic), which
        // is allowed in Search just like in the normal view; only the
        // hardcoded shortcut is now shift-sensitive.
        assert_eq!(default.resolve("q", true, true, false), KeyAction::Quit);
    }

    #[test]
    fn search_view_key_reaches_keymap_honours_allowed_action_rebinds() {
        use super::{search_view_key_allowed, search_view_key_reaches_keymap};

        let default = KeyMap::default_keymap();
        // The shipped keystrokes still work.
        assert!(search_view_key_reaches_keymap(
            &default, "up", false, false, false
        ));
        assert!(search_view_key_reaches_keymap(
            &default, "c", true, false, false
        ));
        // A destructive action is never forwarded, even if bound to a new key.
        assert!(!search_view_key_reaches_keymap(
            &default, "delete", false, false, false
        ));

        // Rebinding an allowed action to an otherwise unlisted key must make
        // that key reach normal dispatch in the Search view (finding 4).
        let mut rebound = KeyMap::default_keymap();
        assert!(rebound.rebind(KeyAction::Copy, "y", true, false, false));
        assert!(!search_view_key_allowed("y", true, false, false));
        assert!(search_view_key_reaches_keymap(
            &rebound, "y", true, false, false
        ));
        // The action's old keystroke is gone, but the hardcoded allowlist still
        // forwards it (harmless no-op), matching the pre-rebind behaviour.
        assert!(search_view_key_reaches_keymap(
            &rebound, "c", true, false, false
        ));

        // Rebinding a disallowed action stays blocked.
        let mut rebound = KeyMap::default_keymap();
        assert!(rebound.rebind(KeyAction::TrashSelected, "y", true, false, false));
        assert!(!search_view_key_reaches_keymap(
            &rebound, "y", true, false, false
        ));
    }

    #[test]
    fn search_view_every_allowed_action_reaches_keymap_when_rebound() {
        use super::{
            search_view_action_allowed, search_view_key_allowed, search_view_key_reaches_keymap,
        };

        // Unlisted single-letter chords. `rebind` refuses OpenSettings, so that
        // allowed action is verified via its shipped Ctrl+, below. AC03 adds
        // Reload (F5) to the set; its default chord is checked separately.
        let cases: &[(KeyAction, &str)] = &[
            (KeyAction::MoveUp, "y"),
            (KeyAction::MoveDown, "u"),
            (KeyAction::PageUp, "i"),
            (KeyAction::PageDown, "o"),
            (KeyAction::SelectFirst, "p"),
            (KeyAction::SelectLast, "n"),
            (KeyAction::OpenSelected, "m"),
            (KeyAction::OpenTerminal, "j"),
            (KeyAction::Copy, "k"),
            (KeyAction::Quit, "l"),
            (KeyAction::Reload, "b"),
            // BF10: history actions are reachable while browsing results too.
            (KeyAction::Undo, "h"),
            (KeyAction::Redo, "g"),
            (KeyAction::ToggleUndoHistory, "t"),
        ];
        assert_eq!(cases.len() + 1, 15, "all allowed actions must be covered");
        for &(action, key) in cases {
            assert!(
                search_view_action_allowed(action),
                "test table must only contain allowed actions: {action:?}"
            );
            let mut keymap = KeyMap::default_keymap();
            assert!(
                keymap.rebind(action, key, false, false, false),
                "rebind {action:?} to {key} failed"
            );
            assert!(
                !search_view_key_allowed(key, false, false, false),
                "{key} must be unlisted so only the action path can forward it"
            );
            assert_eq!(keymap.resolve(key, false, false, false), action);
            assert!(
                search_view_key_reaches_keymap(&keymap, key, false, false, false),
                "rebinding {action:?} to {key} must reach normal dispatch"
            );
        }

        // OpenSettings is deliberately not rebindable; its shipped chord must
        // still reach normal dispatch (L04).
        assert!(search_view_action_allowed(KeyAction::OpenSettings));
        let mut settings_keymap = KeyMap::default_keymap();
        assert!(!settings_keymap.rebind(KeyAction::OpenSettings, "y", false, false, false));
        assert!(search_view_key_reaches_keymap(
            &settings_keymap,
            ",",
            true,
            false,
            false
        ));

        // Contrast: a destructive action stays blocked even when rebound to
        // the same unlisted key.
        let mut rejected = KeyMap::default_keymap();
        assert!(rejected.rebind(KeyAction::TrashSelected, "y", false, false, false));
        assert!(!search_view_action_allowed(KeyAction::TrashSelected));
        assert!(!search_view_key_reaches_keymap(
            &rejected, "y", false, false, false
        ));

        // AB01: an Alt chord stays blocked even when an allowed action is
        // rebound to it. The keymap side alone would return `Copy` for the
        // ctrl+alt chord, so `reaches_keymap` must reject Alt before consulting
        // the keymap (matching the "Alt variants keep their prior blocked
        // behaviour" contract).
        let mut alt_rebound = KeyMap::default_keymap();
        assert!(alt_rebound.rebind(KeyAction::Copy, "y", true, false, true));
        assert_eq!(alt_rebound.resolve("y", true, false, true), KeyAction::Copy);
        assert!(!search_view_key_reaches_keymap(
            &alt_rebound,
            "y",
            true,
            false,
            true
        ));
    }

    #[test]
    fn search_view_advertised_f5_reload_key_reaches_keymap() {
        use super::{
            search_view_action_allowed, search_view_key_allowed, search_view_key_reaches_keymap,
        };

        let default = KeyMap::default_keymap();
        assert!(search_view_action_allowed(KeyAction::Reload));
        assert!(!search_view_key_allowed("f5", false, false, false));
        assert_eq!(
            default.resolve("f5", false, false, false),
            KeyAction::Reload
        );
        assert!(search_view_key_reaches_keymap(
            &default, "f5", false, false, false
        ));
        // AC10: reaching the keymap must have an effect — Search re-runs the
        // query instead of calling reload(), which early-returns in that view.
        assert!(reload_reruns_search(ViewSource::Search));
        assert!(!reload_reruns_search(ViewSource::Directory));
        assert!(!reload_reruns_search(ViewSource::Trash));
    }

    #[test]
    fn search_close_reports_cancellation_only_when_running() {
        // BB17: cancelling an in-flight search shares the transfer pipeline's
        // completion notice; closing an idle bar must stay silent so it cannot
        // bury an earlier status message.
        assert_eq!(search_close_status(true), STATUS_CANCELLED);
        assert_eq!(search_close_status(false), "");
    }

    #[test]
    fn search_view_forwards_ctrl_comma_to_open_settings() {
        use super::{search_view_key_allowed, search_view_key_reaches_keymap};

        // L04: while browsing results, Ctrl+, must reach the normal keymap so
        // the preferences overlay can be opened without leaving the Search view.
        let keymap = KeyMap::default_keymap();
        assert!(!search_view_key_allowed(",", true, false, false));
        assert_eq!(
            keymap.resolve(",", true, false, false),
            KeyAction::OpenSettings
        );
        assert!(search_view_key_reaches_keymap(
            &keymap, ",", true, false, false
        ));
        // Unshifted comma and Ctrl+Shift+, stay harmless no-ops, as in the
        // normal view.
        assert!(!search_view_key_reaches_keymap(
            &keymap, ",", false, false, false
        ));
        assert!(!search_view_key_reaches_keymap(
            &keymap, ",", true, true, false
        ));
    }

    #[test]
    fn search_filter_status_keeps_freshness_warning() {
        let summary = "検索: 「rs」 3 件".to_string();

        // A freshness warning must survive a filter tweak and stay first.
        // AE08: build on the shared constant so its F5 recovery hint cannot
        // drift from the assertion.
        let stale = search_filter_status(STATUS_SEARCH_STALE, summary.clone());
        assert!(stale.starts_with(STATUS_SEARCH_STALE));
        assert!(stale.contains("3 件"));
        // Repeated tweaks must not duplicate the warning.
        let twice = search_filter_status(&stale, summary.clone());
        assert_eq!(twice.matches(STATUS_SEARCH_STALE).count(), 1);
        assert_eq!(twice.matches("F5 で再検索").count(), 1);

        // Ordinary statuses still get replaced by the fresh result count.
        // AL01: build the in-progress status from the shared label.
        assert_eq!(
            search_filter_status(
                &format!("{SEARCH_IN_PROGRESS_LABEL}「rs」"),
                summary.clone()
            ),
            summary
        );
    }

    #[test]
    fn search_filter_status_keeps_rescan_failure() {
        // AR01: `apply_search_filter` now composes the rescan-failure guard
        // with `search_filter_status` in the same order as the watch sites.
        // A filter tweak (kind/extension/name/sort) is not a successful read
        // and must not bury a held RESCAN_FAILED under the result count.
        let failed = format!("{STATUS_RESCAN_FAILED}: permission denied");
        let summary = "検索: 「rs」 3 件".to_string();
        let composed = |current: &str| {
            search_filter_status(current, reconcile_aware_status(current, &summary))
        };
        assert_eq!(composed(&failed), failed);
        assert_eq!(composed(STATUS_RESCAN_FAILED), STATUS_RESCAN_FAILED);

        // Ordinary statuses still get replaced by the fresh result count.
        assert_eq!(
            composed(&format!("{SEARCH_IN_PROGRESS_LABEL}「rs」")),
            summary
        );
        // A stale warning still prefixes the summary when no failure is held.
        let stale = composed(STATUS_SEARCH_STALE);
        assert!(stale.starts_with(STATUS_SEARCH_STALE));
        assert!(stale.contains("3 件"));
    }

    #[test]
    fn search_view_removed_status_keeps_rescan_failure_and_stale_warning() {
        // AB02: the Search-view removed-entry watch site must compose
        // `reconcile_aware_status` with `search_filter_status` in that order:
        // the reconciled status becomes the summary, so a held RESCAN_FAILED
        // survives and a SEARCH_STALE warning still prefixes the summary (the
        // same expression the production watch site now uses).
        let compose = |current: &str| {
            let reconciled = reconcile_aware_status(current, STATUS_CHANGED);
            search_filter_status(current, reconciled)
        };

        assert_eq!(compose(STATUS_RESCAN_FAILED), STATUS_RESCAN_FAILED);

        let stale = compose(STATUS_SEARCH_STALE);
        assert!(stale.starts_with(STATUS_SEARCH_STALE));
        assert!(stale.contains(STATUS_CHANGED));
        assert_eq!(stale.matches(STATUS_SEARCH_STALE).count(), 1);

        assert_eq!(
            compose(&format!("{SEARCH_IN_PROGRESS_LABEL}「rs」")),
            STATUS_CHANGED
        );

        // AC01: the Rescan/Renamed branch uses the same composition with the
        // Search-view stale notice as `next`. A held RESCAN_FAILED must survive
        // it too (the old code assigned STATUS_SEARCH_STALE directly), and a
        // repeated stale notice must not be duplicated.
        let compose_rescan = |current: &str| {
            let reconciled = reconcile_aware_status(current, STATUS_SEARCH_STALE);
            search_filter_status(current, reconciled)
        };

        let failed_with_reason = format!("{STATUS_RESCAN_FAILED}: permission denied");
        assert_eq!(compose_rescan(&failed_with_reason), failed_with_reason);
        assert_eq!(compose_rescan(STATUS_RESCAN_FAILED), STATUS_RESCAN_FAILED);
        assert_eq!(compose_rescan(STATUS_SEARCH_STALE), STATUS_SEARCH_STALE);
        assert_eq!(
            compose_rescan(&format!("{SEARCH_IN_PROGRESS_LABEL}「rs」")),
            STATUS_SEARCH_STALE
        );
    }

    #[test]
    fn rescan_failed_survives_watch_changed_until_success() {
        // Z02: 再スキャン失敗は次回の成功読み込みまで保持する（strings.rs F6-36）。
        let failed = format!("{STATUS_RESCAN_FAILED}: permission denied");
        assert_eq!(status_color(&failed), C_RED);
        assert!(failed.contains("（F5 で再読込）"), "F5 導線が残ること");

        // 監視イベントの "変更を検出しました" は失敗を上書きしない。
        let after_watch = reconcile_aware_status(&failed, STATUS_CHANGED);
        assert_eq!(after_watch, failed, "watch event must not bury the failure");
        assert_eq!(status_color(&after_watch), C_RED);

        // AC01: the Search-view form of the same watch notice
        // (STATUS_SEARCH_STALE) must be guarded identically; otherwise the
        // Search rescan/rename branch buries the held failure.
        assert_eq!(reconcile_aware_status(&failed, STATUS_SEARCH_STALE), failed);

        // 成功側の通知は同じヘルパーを素通りし、赤を解除できる（固定されない）。
        let success = "再読込しました";
        let cleared = reconcile_aware_status(&after_watch, success);
        assert_eq!(cleared, success);
        assert_eq!(status_color(&cleared), C_GREEN);

        // 失敗中でなければ "変更を検出しました" は従来どおり green。
        let ordinary = reconcile_aware_status("3 件をコピーしました", STATUS_CHANGED);
        assert_eq!(ordinary, STATUS_CHANGED);
        assert_eq!(status_color(&ordinary), C_GREEN);
    }

    // AA01: the shared helper mutates the real status string, not just returns
    // a flag, and leaves every non-failure notice untouched.
    #[test]
    fn successful_read_helper_clears_only_held_rescan_failure() {
        let mut failed = format!("{STATUS_RESCAN_FAILED}: permission denied");
        assert!(clear_rescan_failure_after_successful_read(&mut failed));
        assert_eq!(failed, "", "F6-36 hold ends at the next successful read");
        assert!(!clear_rescan_failure_after_successful_read(&mut failed));

        let mut ordinary = STATUS_CHANGED.to_string();
        assert!(!clear_rescan_failure_after_successful_read(&mut ordinary));
        assert_eq!(ordinary, STATUS_CHANGED);

        let mut empty = String::new();
        assert!(!clear_rescan_failure_after_successful_read(&mut empty));
        assert_eq!(empty, "");
    }

    // AA04: every action in `search_view_action_allowed` must keep working
    // while browsing results after a rebind to a key the hardcoded allowlist
    // does not know. The earlier test only covered Copy (and OpenSettings via
    // its default chord), leaving nine actions untested.
    // AC03: `STATUS_RESCAN_FAILED` advertises "F5 で再読込" and the status is
    // visible while browsing Search results, so the advertised key must be
    // reachable in that view. F5 is not in the hardcoded key allowlist; it
    // reaches normal dispatch through the allowed `Reload` action instead.
    #[test]
    fn forward_is_disabled_in_trash_even_with_history() {
        use super::{forward_enabled, ViewSource};

        // BE15: Trash keeps Back/Up as exit routes, but Forward must stay off
        // even when the directory history has a forward entry.
        assert!(forward_enabled(ViewSource::Directory, true));
        assert!(!forward_enabled(ViewSource::Directory, false));
        assert!(!forward_enabled(ViewSource::Trash, true));
        assert!(!forward_enabled(ViewSource::Trash, false));
        assert!(forward_enabled(ViewSource::Search, true));
        assert!(!forward_enabled(ViewSource::Search, false));
    }

    // AE01: the previous input-focus guard swallowed every key while the query
    // field owned focus, so F5 never reached `Reload` → `run_search` even
    // though STATUS_RESCAN_FAILED / LOAD_ERROR_HINT_SEARCH advertise it. The
    // pure helper is exercised with input_focused = true to lock the fix.
    #[test]
    fn search_input_focused_forwards_reload_but_keeps_other_keys() {
        use super::search_view_key_reaches_dispatch;

        let dispatch =
            |keymap: &KeyMap, key: &str, ctrl: bool, shift: bool, input_focused: bool| {
                let action = keymap.resolve(key, ctrl, shift, false);
                let reaches =
                    super::search_view_key_reaches_keymap(keymap, key, ctrl, shift, false);
                search_view_key_reaches_dispatch(input_focused, action, reaches)
            };

        let default = KeyMap::default_keymap();
        // Both shipped Reload chords pass the input-focus guard.
        assert_eq!(
            default.resolve("f5", false, false, false),
            KeyAction::Reload
        );
        assert_eq!(default.resolve("r", true, false, false), KeyAction::Reload);
        assert!(
            dispatch(&default, "f5", false, false, true),
            "F5 must re-run the query while typing"
        );
        assert!(
            dispatch(&default, "r", true, false, true),
            "Ctrl+R must re-run the query while typing"
        );

        // A rebind of Reload keeps working while typing.
        let mut rebound = KeyMap::default_keymap();
        assert!(rebound.rebind(KeyAction::Reload, "b", false, false, false));
        assert!(
            dispatch(&rebound, "b", false, false, true),
            "rebound Reload must pass the input-focus guard too"
        );

        // The documented contract still holds for every other key: the input
        // keeps F4 / Ctrl+Q (and navigation / Ctrl+,) while typing, even though
        // those actions are allowed when a result row owns focus.
        assert!(
            !dispatch(&default, "f4", false, false, true),
            "F4 stays in input"
        );
        assert!(
            !dispatch(&default, "q", true, false, true),
            "Ctrl+Q stays in input"
        );
        assert!(
            !dispatch(&default, "up", false, false, true),
            "arrows stay in input"
        );
        assert!(
            !dispatch(&default, ",", true, false, true),
            "Ctrl+, stays in input"
        );
        assert!(!dispatch(&default, "escape", false, false, true));

        // Without input focus the allowlist still forwards them all.
        assert!(dispatch(&default, "f4", false, false, false));
        assert!(dispatch(&default, "q", true, false, false));
        assert!(dispatch(&default, "up", false, false, false));
    }

    #[test]
    fn context_menu_anchor_tracks_selected_row_and_clamps_to_viewport() {
        use gpui_kit::{point, px, size, Bounds};

        let viewport = Bounds {
            origin: point(px(200.0), px(100.0)),
            size: size(px(800.0), px(600.0)),
        };

        // Details view: centre of row 3 at 28px per row, no scrolling.
        assert_eq!(
            context_menu_anchor(viewport, px(0.0), 28.0, 3, None),
            point(px(600.0), px(198.0))
        );
        // A scrolled list subtracts the scroll-top from the row position.
        assert_eq!(
            context_menu_anchor(viewport, px(-50.0), 28.0, 3, None),
            point(px(600.0), px(148.0))
        );
        // An out-of-view row is clamped into the painted viewport.
        assert_eq!(
            context_menu_anchor(viewport, px(0.0), 28.0, 1000, None),
            point(px(600.0), px(700.0))
        );
        // Grid view: the selected column's slot, not the gap between cells.
        let grid = context_menu_anchor(viewport, px(0.0), 112.0, 1, Some((2, 4)));
        assert_eq!(grid, point(px(700.0), px(268.0)));
        // AN06: an invalid column spec (zero columns or index >= count) must
        // take the viewport-centre fallback instead of dividing by zero or
        // landing outside the painted cells.
        let centre_x = viewport.center().x;
        for invalid in [Some((0, 0)), Some((4, 4))] {
            let anchored = context_menu_anchor(viewport, px(0.0), 28.0, 3, invalid);
            assert_eq!(anchored.x, centre_x, "invalid column spec {invalid:?}");
            assert_eq!(anchored.y, px(198.0), "invalid column spec {invalid:?}");
        }
    }
}
