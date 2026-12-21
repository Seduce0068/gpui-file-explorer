// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{source_region, unique_source_marker, without_comments};
use crate::model::Entry;
// Explicit imports only: the crate-root `use gpui_kit::*` would shadow the
// built-in `#[test]` attribute if pulled in via `use crate::*`.
use crate::{
    chord_for_action, focus_search_name_key_reaches_dispatch, fuzzy_candidates, fuzzy_score,
    keymap_chord_reserved, labeled_display_name, parse_chord, rank_fuzzy, status_color, tab_label,
    terminal_dir_for, FuzzyCandidate, FuzzySource, KeyAction, KeyMap, C_GREEN, C_RED,
    ERR_FOLDER_CREATE, STATUS_FOLDER_CREATING,
};
use std::path::PathBuf;

#[test]
fn alt_t_and_alt_k_dialogs_choose_the_read_only_footer() {
    // AT01 + AW03: 3 つのダイアログ（Alt+T / Alt+K / ブックマークラベル）が
    // ui_is_read_only()（read_only / ephemeral / load_error の統合判定）
    // から脚文を選ぶことを source-guard で固定する。ラベルは削除案内を
    // 併記するため、共通文言部分だけがセッションに応じて切り替わる。
    let source = include_str!("../dialogs.rs");
    for (start, end) in [
        (
            "    pub(super) fn terminal_command_dialog(",
            "    pub(super) fn keymap_dialog(",
        ),
        (
            "    pub(super) fn keymap_dialog(",
            "    pub(super) fn undo_history_dialog(",
        ),
        (
            "    pub(super) fn label_dialog(",
            "    pub(super) fn active_modal_overlay(",
        ),
    ] {
        let region = source_region(source, start, end);
        // rustfmt may wrap the call across lines; compare whitespace-free
        // text so the guard checks behaviour, not formatting.
        let compact: String = region.chars().filter(|ch| !ch.is_whitespace()).collect();
        assert!(
            compact.contains("dialog_footer_hint_for_session(self.settings.ui_is_read_only()"),
            "dialog footer must follow ui_is_read_only(): {region}"
        );
    }
}

// AZ08: the settings Shortcuts card carries the bulk-reset guidance, but
// F1 is blocked while Alt+K owns the keyboard. Guard the dialog footer so
// the same shared constant is rendered there too.
#[test]
fn keymap_dialog_footer_carries_the_shared_reset_guidance() {
    let source = include_str!("../dialogs.rs");
    let region = source_region(
        source,
        "    pub(super) fn keymap_dialog(",
        "    pub(super) fn undo_history_dialog(",
    );
    assert!(
        region.contains("KEYMAP_DIALOG_FOOTER_GUIDANCE"),
        "Alt+K footer must render the shared keymap-reset guidance: {region}"
    );
    assert_eq!(
        crate::strings::KEYMAP_DIALOG_FOOTER_GUIDANCE,
        crate::strings::KEYMAP_RESET_GUIDANCE,
        "the dialog constant must stay identical to the shared macro output"
    );
}

// BP06: `set_load_error` replaces LoadState only; the Err branch must also
// overwrite the in-progress caption or "フォルダを作成中…" stays on the bar.
#[test]
fn new_folder_failure_replaces_the_creating_status() {
    let source = include_str!("../actions_controller.rs");
    let new_folder = source_region(
        source,
        "    pub(super) fn new_folder(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn copy_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {",
    );
    let err = new_folder
        .find("Err(error) => {")
        .expect("new_folder Err branch missing");
    let branch = &new_folder[err..];
    assert!(
        branch.contains("this.status = format!(\"{ERR_FOLDER_CREATE}: {error}\");"),
        "Err branch must replace the creating caption:\n{branch}"
    );
    assert!(
        branch.contains("this.set_load_error(format!(\"{ERR_FOLDER_CREATE}: {error}\"));"),
        "Err branch must still publish the load error"
    );
    let failure = format!("{ERR_FOLDER_CREATE}: permission denied");
    assert_eq!(status_color(&failure), C_RED, "{failure}");
    assert_eq!(status_color(STATUS_FOLDER_CREATING), C_GREEN);
}

#[test]
fn rows_resolve_selection_lazily_and_thumbnails_use_verified_cache() {
    // #45: rendering a row must not clone the whole selection, stat the
    // entry, or hand the path to an unbounded loader.
    let list_view = include_str!("../list_view.rs");
    for (start, end) in [
        (
            "    pub(super) fn list_row(",
            "    pub(super) fn grid_cell(",
        ),
        ("    pub(super) fn grid_cell(", "\n}\n"),
    ] {
        let site = source_region(list_view, start, end);
        assert!(
            !site.contains("selection.paths().to_vec()"),
            "{start} must not clone the selection during rendering"
        );
        assert!(
            !site.contains("entry.is_file()"),
            "{start} must not stat during rendering"
        );
        assert!(
            !site.contains("gpui_kit::img(entry.path"),
            "{start} must not load thumbnails by path during rendering"
        );
        assert!(
            site.contains("thumbnail_image_for(&entry, cx)"),
            "{start} must take thumbnails from the verified cache"
        );
        assert!(
            site.contains("RowDragPaths"),
            "{start} must carry the lazy drag payload"
        );
    }
    let menu = source_region(
        list_view,
        "    pub(super) fn entry_menu(",
        "    pub(super) fn sort_header_cell(",
    );
    assert!(
        menu.contains("batch_paths_for_row(&path)"),
        "the row menu must resolve its batch at menu-build time"
    );
}

#[test]
fn run_transfer_snapshots_generation_before_task_and_calls_the_guard() {
    // BE05: 真偽表だけでは start_generation の捕捉位置と呼び出し配線が
    // 壊れても緑のままだった。本番 run_transfer を source-region で固定する。
    let source = include_str!("../actions_controller.rs");
    let body = source_region(
        source,
        "    pub(super) fn run_transfer(\n",
        "    /// Copy files/directories dropped from the OS into the current directory.",
    );
    let capture = "let start_generation = self.clipboard_generation;";
    let spawn = "cx.background_spawn(";
    let call = "should_clear_clipboard(\n";
    assert!(
        body.contains(capture),
        "run_transfer must snapshot the generation"
    );
    assert!(
        body.contains(spawn),
        "run_transfer must start a background task"
    );
    assert!(
        body.contains(call),
        "run_transfer must call should_clear_clipboard"
    );
    assert!(
        body.find(capture).expect("capture position") < body.find(spawn).expect("spawn position"),
        "start_generation must be captured before the operation's task starts"
    );
    assert!(
        body.find(capture).expect("capture position") < body.find(call).expect("call position"),
        "the guard must consume the snapshot taken before the task"
    );
    assert!(
        body.contains(
            "                        start_generation,\n                        this.clipboard_generation,"
        ),
        "the guard must compare the start snapshot with the live generation"
    );
}

#[test]
fn both_drop_routes_go_through_the_shared_transferable_filter() {
    // BE06: 純粋テストだけでは drop_internal_into / drop_external_into から
    // 共有フィルタ呼び出しが消えても緑だった。両方の配線を固定する。
    let source = include_str!("../actions_controller.rs");
    let internal = source_region(
        source,
        "    pub(super) fn drop_internal_into(\n",
        "    /// Copy OS-dropped paths into `destination`",
    );
    let external = source
        .split("    pub(super) fn drop_external_into(\n")
        .nth(1)
        .expect("actions_controller.rs must define drop_external_into");
    assert!(
        internal.contains("internal_drop_paths(&paths, &destination)"),
        "internal row drags must enter the shared filter"
    );
    assert!(
        external.contains("transferable_drop_paths(&paths, &destination)"),
        "OS drops must call the same filter (idempotent on internal output)"
    );
}

// P02: there is no headless GPUI window to press F1 in, so verify the guard
// order in the compiled source (same technique as the rollback call-site
// test). The toggle must run after every modal that used to let help stack
// underneath it; needles are split so this test's own text cannot match.
#[test]
fn f1_help_toggle_runs_after_modal_guards() {
    let source = include_str!("../shortcuts.rs");
    let toggle = source
        .find(concat!(
            "self",
            ".set_active_modal(Some(ActiveModal::Help), cx);"
        ))
        .expect("F1 help toggle missing");
    let modal_dispatch = source
        .find(concat!(
            "if let Some(modal_kind) = ",
            "self.active_modal_kind() {"
        ))
        .expect("unified ActiveModal dispatch missing");
    assert!(
        modal_dispatch < toggle,
        "ActiveModal dispatch must consume F1 before the help toggle opens help"
    );
    for arm in [
        "ModalKind::Fuzzy => {",
        "ModalKind::Help => {",
        "ModalKind::Location => {",
        "ModalKind::UndoHistory => {",
        "ModalKind::Preview => {",
        "ModalKind::Properties => {",
    ] {
        let pos = source.find(arm).expect("modal match arm missing");
        assert!(
            pos < toggle,
            "{arm} must consume F1 before the help toggle opens help"
        );
    }
}

#[test]
fn help_sections_are_well_formed() {
    use crate::strings::HELP_SECTIONS;
    assert!(HELP_SECTIONS.len() >= 4);
    let mut total = 0usize;
    for (section, shortcuts) in HELP_SECTIONS {
        assert!(!section.is_empty());
        assert!(!shortcuts.is_empty(), "empty section {section}");
        for (key, description) in *shortcuts {
            assert!(!key.is_empty());
            assert!(!description.is_empty());
            total += 1;
        }
    }
    assert!(
        total >= 20,
        "expected a useful number of shortcuts, got {total}"
    );
}

// AL01: the search bar and the status-bar messages must share the one
// in-progress label defined in strings.rs; re-spelling the Japanese text
// would silently drift the next time that label changes. The needle is
// assembled from fragments so this test's own source never matches.
#[test]
fn in_progress_label_is_not_inlined_in_main_source() {
    let source = include_str!("../main.rs");
    let search_source = include_str!("../search_controller.rs");
    let needle = concat!("検索", "中…");
    assert_eq!(
        source.matches(needle).count() + search_source.matches(needle).count(),
        0,
        "the in-progress label must come from crate::strings::SEARCH_IN_PROGRESS_LABEL"
    );

    let run_search = source_region(
        search_source,
        "    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn clear_search(&mut self) {",
    );
    assert_eq!(
        run_search.matches("{SEARCH_IN_PROGRESS_LABEL}").count(),
        3,
        "all three status-bar branches must interpolate the shared label"
    );
}

#[test]
fn bookmark_label_wiring_reaches_row_names() {
    use crate::settings::Settings;
    use std::path::Path;

    let mut settings = Settings::default();
    let path = Path::new("/work/project");
    assert_eq!(
        labeled_display_name("project", settings.bookmark_label(path)),
        "project"
    );
    assert!(settings.set_bookmark_label(path, " work "));
    assert_eq!(settings.bookmark_label(path), Some("work"));
    // Sidebar rows use the tab label as their base; list rows use the
    // entry/relative-search name. Both keep the original text visible.
    assert_eq!(
        labeled_display_name(&tab_label(path), settings.bookmark_label(path)),
        "[work] project"
    );
    assert_eq!(
        labeled_display_name("src/main.rs", settings.bookmark_label(path)),
        "[work] src/main.rs"
    );
    // A blank label clears the value, so rows fall back to their base name.
    assert!(settings.set_bookmark_label(path, "  "));
    assert!(settings.bookmark_label(path).is_none());
    assert_eq!(
        labeled_display_name("project", settings.bookmark_label(path)),
        "project"
    );
    assert!(settings.set_bookmark_label(path, "work"));
    assert!(settings.remove_bookmark_label(path));
    assert!(!settings.remove_bookmark_label(path));
}

// ------------------------------------------------------------------ F6-50
// The terminal launcher's pure pieces are GPUI-free: the target directory,
// the child-process argv/cwd contract and the status text are testable
// headlessly. Spawning is deliberately not faked here; the Command builder
// assertions below prove the path is never embedded in argv.

#[test]
fn terminal_dir_for_uses_selected_dir_or_file_parent() {
    use std::path::Path;
    let cwd = Path::new("/work/project");
    assert_eq!(
        terminal_dir_for(Path::new("/work/project/docs"), true, cwd),
        PathBuf::from("/work/project/docs")
    );
    assert_eq!(
        terminal_dir_for(Path::new("/work/project/src/main.rs"), false, cwd),
        PathBuf::from("/work/project/src")
    );
    // A root path has no parent, so fall back to the listing's cwd.
    assert_eq!(
        terminal_dir_for(Path::new("/"), false, cwd),
        PathBuf::from("/work/project")
    );
}

#[test]
fn focus_search_name_early_route_rejects_alt_rebinds() {
    // BC17: this route bypasses the query-input focus guard, so it must
    // apply AB01's Alt exclusion itself. The shipped Ctrl+Shift+F chord
    // keeps working; an Alt rebind must not steal keystrokes in Search.
    let keymap = KeyMap::default_keymap();
    let default_chord = keymap.resolve("f", true, true, false);
    assert_eq!(default_chord, KeyAction::FocusSearchName);
    assert!(focus_search_name_key_reaches_dispatch(false, default_chord));
    assert!(!focus_search_name_key_reaches_dispatch(true, default_chord));

    let mut alt_keymap = keymap.clone();
    assert!(alt_keymap.rebind(KeyAction::FocusSearchName, "f", false, false, true));
    let rebound = alt_keymap.resolve("f", false, false, true);
    assert_eq!(rebound, KeyAction::FocusSearchName);
    assert!(
        !focus_search_name_key_reaches_dispatch(true, rebound),
        "an Alt-rebound FocusSearchName must not reach the early route"
    );
    assert!(!focus_search_name_key_reaches_dispatch(
        false,
        KeyAction::None
    ));
    assert!(!focus_search_name_key_reaches_dispatch(
        false,
        KeyAction::Reload
    ));

    let source = include_str!("../shortcuts.rs");
    // The generic Search-view marker appears in several handlers; the old
    // guard sliced from the first hit (~line 4216) and checked ~2200
    // unrelated lines. Pin the early route with its own multi-line marker.
    let start = concat!(
        "            // Ctrl+Shift+F (FocusSearchName) must reach the name filter even\n",
        "            // while a search text input owns the keyboard. Handle it before\n",
    );
    let end = "            // AE01: the query field still keeps every key while typing\n";
    unique_source_marker(source, start);
    unique_source_marker(source, end);
    let guard = source_region(source, start, end);
    assert!(
        guard.contains("focus_search_name_key_reaches_dispatch(")
            && guard.contains("modifiers.alt"),
        "the early route must consult the pure Alt guard"
    );
}

#[test]
fn escape_guards_are_layered_before_keymap_dispatch() {
    // AW10: the dialog/overlay guards in `on_key_down` are ordered so one
    // Escape closes only the topmost layer; keymap actions are dispatched
    // after every modal has had a chance to consume the key.
    let source = include_str!("../shortcuts.rs");
    let start = source
        .find("    pub(super) fn on_key_down(")
        .expect("on_key_down");
    let keys = &source[start..];
    let end = keys
        .find("        // Page step: how many 28px rows fit")
        .expect("keymap dispatch marker");
    let keys = &keys[..end];
    let position = |marker: &str| {
        // Each layered guard must be unambiguous inside `on_key_down`;
        // otherwise this ordering assertion could compare the wrong hit.
        assert_eq!(
            keys.matches(marker).count(),
            1,
            "layered guard marker must be unique: {marker}"
        );
        keys.find(marker)
            .unwrap_or_else(|| panic!("missing layered guard: {marker}"))
    };
    assert!(position("ModalKind::SettingsUi => {") < position("ModalKind::Fuzzy => {"));
    assert!(position("ModalKind::Fuzzy => {") < position("ModalKind::UndoHistory => {"));
    assert!(position("ModalKind::UndoHistory => {") < position("ModalKind::Preview => {"));
    assert!(position("ModalKind::Preview => {") < position("if key == \"f1\""));
    assert!(position("if key == \"f1\"") < position("if self.dir_name_filter_focused(window, cx)"));
    assert!(
        position("if self.dir_name_filter_focused(window, cx)")
            < position("if self.view == ViewSource::Search")
    );
}

// F6-51: the keymap table and the fuzzy ranking are GPUI-free, so the
// regression surface (including every pre-existing shortcut) is testable
// headlessly.

#[test]
fn shift_f10_and_menu_resolve_to_open_context_menu() {
    // NW08: the Windows-Explorer keyboard path must be bound by default.
    let keymap = KeyMap::default_keymap();
    assert_eq!(
        keymap.resolve("f10", false, true, false),
        KeyAction::OpenContextMenu
    );
    assert_eq!(
        keymap.resolve("menu", false, false, false),
        KeyAction::OpenContextMenu
    );
    // Unmodified F10 and the `apps` spelling gpui-pre does not emit stay
    // unbound; the feature is documented as Shift+F10 / Menu only.
    assert_eq!(keymap.resolve("f10", false, false, false), KeyAction::None);
    assert_eq!(keymap.resolve("apps", false, false, false), KeyAction::None);
    // `parse_chord` handles a shifted function key, and the chord is not a
    // reserved dialog/settings key.
    assert_eq!(
        parse_chord("shift+f10"),
        Some(("f10".to_string(), false, Some(true), false))
    );
    assert!(!keymap_chord_reserved("shift+f10"));
    assert_eq!(
        chord_for_action(&keymap, KeyAction::OpenContextMenu).as_deref(),
        Some("shift+f10")
    );
    // Search-result rows use the same keyboard path (the query input keeps
    // its own keys via the input-focus guard).
    assert!(crate::search_view_key_reaches_keymap(
        &keymap, "f10", false, true, false
    ));
    assert!(crate::search_view_key_reaches_keymap(
        &keymap, "menu", false, false, false
    ));
}

#[test]
fn fuzzy_score_is_case_insensitive_subsequence_with_ranking() {
    assert_eq!(fuzzy_score("main.rs", ""), Some(0));
    assert!(fuzzy_score("README.md", "readme").is_some());
    assert!(fuzzy_score("src/main.rs", "mn").is_some());
    assert_eq!(fuzzy_score("main.rs", "zz"), None);
    // An exact substring outranks a scattered subsequence of the same
    // candidate, and word-boundary matches are accepted.
    let exact = fuzzy_score("main.rs", "main").unwrap();
    let loose = fuzzy_score("main.rs", "mns").unwrap();
    assert!(exact > loose, "exact={exact} loose={loose}");
    assert!(fuzzy_score("src/main.rs", "mr").is_some());
    // AJ08: the position penalty is capped at 40 — a match at position 40
    // and one far past it must score the same (relative comparison avoids
    // pinning the exact heuristic constants).
    let prefix = "x".repeat(40);
    let at_cap = fuzzy_score(&format!("{prefix}a"), "a").unwrap();
    let past_cap = fuzzy_score(&format!("{}a", "x".repeat(80)), "a").unwrap();
    assert_eq!(at_cap, past_cap, "position penalty must cap at 40");
}

#[test]
fn fuzzy_candidates_dedupe_by_path_and_keep_source_priority() {
    let cwd = PathBuf::from("/work/project");
    let tabs = vec![cwd.clone(), PathBuf::from("/other/tab")];
    let bookmarks = vec![cwd.clone(), PathBuf::from("/home/user")];
    let recent = vec![PathBuf::from("/tmp/recent")];
    let entry = Entry {
        name: std::ffi::OsString::from("main.rs"),
        name_text: "main.rs".to_string(),
        sort_key: "main.rs".to_string(),
        path: PathBuf::from("/work/project/main.rs"),
        is_dir: false,
        is_file: false,
        is_symlink: false,
        size: 1,
        modified: None,
    };
    let labels = vec![(PathBuf::from("/home/user"), "home".to_string())];
    let candidates = fuzzy_candidates(
        &cwd,
        &tabs,
        &bookmarks,
        &recent,
        std::slice::from_ref(&entry),
        &labels,
    );

    // The current directory appears as a tab, bookmark and ancestor, but
    // only the highest-priority source survives.
    let count = candidates.iter().filter(|c| c.path == cwd).count();
    assert_eq!(count, 1, "duplicate paths must be collapsed");
    assert_eq!(
        candidates.iter().find(|c| c.path == cwd).unwrap().source,
        FuzzySource::Tab
    );
    let home = candidates
        .iter()
        .find(|c| c.path.as_path() == std::path::Path::new("/home/user"))
        .unwrap();
    assert_eq!(home.source, FuzzySource::Bookmark);
    assert_eq!(home.label, "[home] user");
    assert!(candidates
        .iter()
        .any(|c| c.path == entry.path && c.source == FuzzySource::Entry));
    assert!(candidates.iter().any(|c| {
        c.source == FuzzySource::Ancestor && c.path.as_path() == std::path::Path::new("/work")
    }));
}

#[test]
fn rank_fuzzy_prefers_better_matches_and_bounds_results() {
    let candidates = vec![
        FuzzyCandidate {
            path: PathBuf::from("/a/notes.txt"),
            label: "notes.txt".to_string(),
            source: FuzzySource::Entry,
        },
        FuzzyCandidate {
            path: PathBuf::from("/b/notes.txt"),
            label: "notes.txt".to_string(),
            source: FuzzySource::Bookmark,
        },
        FuzzyCandidate {
            path: PathBuf::from("/c/main.rs"),
            label: "main.rs".to_string(),
            source: FuzzySource::Tab,
        },
        FuzzyCandidate {
            path: PathBuf::from("/d/zzz"),
            label: "zzz".to_string(),
            source: FuzzySource::Recent,
        },
    ];
    let ranked = rank_fuzzy(&candidates, "notes", 10);
    assert_eq!(ranked.len(), 2, "non-matching candidates are dropped");
    assert_eq!(ranked[0], 1, "Bookmark beats Entry on an equal score");
    assert_eq!(ranked[1], 0);
    assert!(!ranked.contains(&3));

    // Empty queries keep source priority (Tab first) and respect the cap.
    let all = rank_fuzzy(&candidates, "", 2);
    assert_eq!(all, vec![2, 1]);
    assert!(rank_fuzzy(&candidates, "", 0).is_empty());
}

// --- BE11 / BE12: shared mouse-interaction helpers ----------------------

#[test]
fn grid_name_tooltip_keeps_the_shared_source_guard() {
    // BE11 source guard: the grid cell must reuse `name_tooltip_text` with
    // the same Search → full-path rule as the list row. A literal tooltip
    // on the cell without that guard would show the wrong text in Search.
    let list_view = include_str!("../list_view.rs");
    let grid = source_region(list_view, "    pub(super) fn grid_cell(", "\n}\n");
    assert!(
        grid.contains("name_tooltip_text"),
        "grid cell must reuse the shared tooltip text"
    );
    assert!(
        grid.contains("ViewSource::Search"),
        "the Search source guard must stay in the grid renderer"
    );
    assert!(
        grid.contains(".tooltip("),
        "the truncated grid name must expose a tooltip"
    );
}

// ------------------------------------------------------------- R2-UX items

#[test]
fn bm01_empty_area_menu_is_separate_and_row_menu_keeps_priority() {
    use crate::strings::{EMPTY_AREA_MENU_NEW_FOLDER, EMPTY_AREA_MENU_RELOAD};
    assert_eq!(EMPTY_AREA_MENU_NEW_FOLDER, "新規フォルダ");
    assert!(EMPTY_AREA_MENU_RELOAD.contains("F5"));

    let source = include_str!("../main.rs");
    let list = source_region(
        source,
        "        let mut list_area = div()",
        "        let body = div()",
    );
    assert!(
        list.contains("MouseButton::Right"),
        "the list background needs its own right-click handler"
    );
    assert!(
        list.contains(".context_menu(Self::empty_area_menu(entity, self.view))"),
        "the background menu must be a distinct, dedicated menu"
    );
    let list_view = include_str!("../list_view.rs");
    let row = source_region(
        list_view,
        "    pub(super) fn list_row(",
        "    pub(super) fn grid_cell(",
    );
    assert!(
        row.contains(".on_mouse_down(MouseButton::Right, right_click)"),
        "row right-click selection logic must stay intact"
    );
    assert!(
        row.contains(".context_menu(context_menu)"),
        "the nested row menu is installed first and stops propagation"
    );
}

#[test]
fn bm06_error_overlay_uses_design_wording_and_offers_parent() {
    use crate::{empty_state_message, load_error_overlay_text, ViewSource};
    assert_eq!(
        load_error_overlay_text("見つかりません: /tmp/x"),
        "エラー: 削除されました: /tmp/x"
    );
    assert_eq!(
        load_error_overlay_text("アクセスが拒否されました: /tmp/x"),
        "エラー: アクセスできません: /tmp/x"
    );
    let (title, hint) = empty_state_message(
        ViewSource::Directory,
        false,
        Some("アクセスが拒否されました: /tmp/x"),
        0,
        0,
    )
    .unwrap();
    assert!(title.contains("アクセスできません"));
    assert!(hint.unwrap().contains("Ctrl+L"));

    let source = include_str!("../render_hooks.rs");
    let overlay = source_region(
        source,
        "    pub(super) fn overlay(&self, cx: &mut Context<Self>) -> Option<Div> {",
        "    pub(super) fn grid_row(",
    );
    assert!(overlay.contains("overlay-go-parent"));
    assert!(overlay.contains("this.go_parent(cx)"));
}

#[test]
fn bm07_open_selected_opens_capped_multi_selection() {
    use crate::{capped_open_paths, OPEN_SELECTED_CAP};
    let paths: Vec<PathBuf> = (0..25)
        .map(|index| PathBuf::from(format!("/tmp/{index}")))
        .collect();
    let (kept, dropped) = capped_open_paths(&paths, OPEN_SELECTED_CAP);
    assert_eq!(kept.len(), OPEN_SELECTED_CAP);
    assert_eq!(dropped, 5);
    assert_eq!(capped_open_paths(&paths[..3], OPEN_SELECTED_CAP).1, 0);

    let source = include_str!("../tabs_nav.rs");
    let function = source_region(
        source,
        "    pub(super) fn open_selected(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn open_index(",
    );
    assert!(function.contains("self.action_paths()"));
    assert!(function.contains("for path in paths"));
    assert!(function.contains("self.open_path(path, cx)"));
    assert!(!function.contains("self.open_index(self.selected"));
}

#[test]
fn bm08_sidebar_locations_accept_drops_except_trash() {
    let source = include_str!("../sidebar.rs");
    let sidebar = source_region(source, "    pub(super) fn sidebar(", "\n}\n");
    assert_eq!(
        sidebar.matches("self.sidebar_drop_handlers(").count(),
        4,
        "place, bookmark, recent and mount rows must each be a drop target"
    );
    let trash = source_region(
        sidebar,
        "            if is_trash {",
        "            } else if let Some(target)",
    );
    assert!(
        !trash.contains("sidebar_drop_handlers"),
        "Trash is a view, not a directory drop destination"
    );
    let helper = source_region(
        source,
        "    pub(super) fn sidebar_drop_handlers(",
        "    pub(super) fn sidebar(",
    );
    assert!(helper.contains("on_drop::<ExternalPaths>"));
    assert!(helper.contains("on_drop::<RowDragPaths>"));
    assert!(helper.contains("drop_external_into("));
    assert!(helper.contains("drop_internal_into("));
}

#[test]
fn bm09_column_drag_clamps_and_persists() {
    use crate::resize_column_width;
    use crate::settings::{COLUMN_MAX_WIDTH, COLUMN_MIN_WIDTH};
    assert_eq!(resize_column_width(100.0, 20.0), 120.0);
    assert_eq!(resize_column_width(100.0, -20.0), 80.0);
    assert_eq!(resize_column_width(100.0, -1_000.0), COLUMN_MIN_WIDTH);
    assert_eq!(resize_column_width(100.0, 1_000.0), COLUMN_MAX_WIDTH);
    assert_eq!(resize_column_width(100.0, f32::NAN), 100.0);

    let tabs_nav = include_str!("../tabs_nav.rs");
    let list_view = include_str!("../list_view.rs");
    let header = source_region(
        list_view,
        "    pub(super) fn sort_header_cell(",
        "    pub(super) fn sort_header(",
    );
    assert!(header.contains(".on_drag("));
    assert!(header.contains(".on_drag_move("));
    assert!(header.contains("set_column_width("));
    assert!(
        header.contains("this.column_drag_baseline"),
        "the measured drag baseline must survive the re-render caused by the first width change"
    );
    let save = source_region(
        tabs_nav,
        "    pub(super) fn set_column_width(",
        "    /// Switch between the details list",
    );
    assert!(save.contains("column_prefs"));
    assert!(save.contains("save_settings()"));
    assert!(save.contains("settings_write_needs_rollback("));
}

#[test]
fn bn01_column_drag_baseline_uses_laid_out_width() {
    use crate::{column_drag_baseline, resize_column_width};
    // The Name column is `flex_1`: a 600 px layout must start at 600, so a
    // -10 px drag lands on 590 instead of the old 240 -> 230 collapse.
    let (width, start_x) = column_drag_baseline(600.0, 140.0, 593.0).unwrap();
    assert_eq!(width, 600.0);
    assert_eq!(start_x, 733.0);
    assert_eq!(resize_column_width(width, 723.0 - start_x), 590.0);
    // Below the 600 px cap the same drag grows from the measured width.
    let (width, start_x) = column_drag_baseline(500.0, 140.0, 493.0).unwrap();
    assert_eq!(resize_column_width(width, 643.0 - start_x), 510.0);
    // Fixed columns also take their measured width, not the spec fallback.
    let (width, start_x) = column_drag_baseline(180.0, 740.0, 177.0).unwrap();
    assert_eq!((width, start_x), (180.0, 917.0));
    assert_eq!(resize_column_width(width, 907.0 - start_x), 170.0);
    assert!(column_drag_baseline(f32::NAN, 140.0, 0.0).is_none());
    assert!(column_drag_baseline(0.0, 140.0, 0.0).is_none());

    let list_view = include_str!("../list_view.rs");
    let header = source_region(
        list_view,
        "    pub(super) fn sort_header_cell(",
        "    pub(super) fn sort_header(",
    );
    assert!(header.contains("column_drag_baseline("));
    assert!(
        !header.contains("240.0"),
        "the fixed 240 px drag fallback must be gone"
    );
    assert!(
        header.contains("event.bounds.size.width.as_f32()"),
        "the baseline must come from the measured layout"
    );
}

#[test]
fn bn02_and_bn06_context_menus_share_the_action_guards() {
    let actions_source = include_str!("../actions_controller.rs");
    let new_folder = source_region(
        actions_source,
        "    pub(super) fn new_folder(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn copy_path(",
    );
    assert!(
        new_folder.contains("self.view != ViewSource::Directory"),
        "new_folder itself must enforce the toolbar's Directory guard"
    );
    assert!(
        new_folder.contains("self.status = STATUS_NEW_FOLDER_ONLY_DIRECTORY.to_string()"),
        "the Directory guard must explain the refusal, not silently ignore it"
    );
    let list_view = include_str!("../list_view.rs");
    let row_menu = source_region(
        list_view,
        "    pub(super) fn entry_menu(",
        "    pub(super) fn sort_header_cell(",
    );
    let empty_menu = source_region(
        include_str!("../context_menu.rs"),
        "    pub(super) fn empty_area_menu(",
        "    /// Context menu for trash rows",
    );
    for menu in [row_menu, empty_menu] {
        assert!(
            menu.contains("view == ViewSource::Directory"),
            "both context menus must gate 新規フォルダ on Directory"
        );
        assert!(
            menu.contains("this.new_folder(cx)"),
            "both menus must reach the guarded new_folder action"
        );
    }
    assert!(
        empty_menu.contains("this.reload_for_view(cx)"),
        "the empty-area reload item must share F5's path"
    );
    assert!(!empty_menu.contains("this.reload(cx)"));
    let reload = source_region(
        include_str!("../loading.rs"),
        "    pub(super) fn reload_for_view(&mut self, cx: &mut Context<Self>) {",
        "    /// Kick off an asynchronous directory read",
    );
    assert!(reload.contains("reload_reruns_search(self.view)"));
    assert!(reload.contains("self.run_search(cx)"));
    assert!(reload.contains("self.reload(cx)"));
    assert!(
        reload.contains("self.search.query.is_empty() && !self.search.running"),
        "BO07: F5 with an empty query must keep STATUS_SEARCH_PROMPT"
    );
    let key_action = source_region(
        include_str!("../shortcuts.rs"),
        "            Reload =>",
        "            OpenPreview =>",
    );
    assert!(key_action.contains("Reload => self.reload_for_view(cx)"));
}

#[test]
fn bn18_column_width_save_is_debounced_until_the_drag_settles() {
    let source = include_str!("../main.rs");
    let tabs_nav = include_str!("../tabs_nav.rs");
    let apply = source_region(
        tabs_nav,
        "    pub(super) fn set_column_width(",
        "    /// BN18: restart the debounce timer",
    );
    assert!(apply.contains("schedule_column_width_save(cx)"));
    assert!(
        !apply.contains("save_settings()"),
        "no synchronous settings write per drag move"
    );
    let schedule = source_region(
        tabs_nav,
        "    pub(super) fn schedule_column_width_save(",
        "    /// BN18: the single settings write",
    );
    assert!(schedule.contains("COLUMN_WIDTH_SAVE_DEBOUNCE"));
    assert!(schedule.contains("column_width_save_task"));
    let flush = source_region(
        tabs_nav,
        "    pub(super) fn flush_column_widths(",
        "    /// Switch between the details list",
    );
    assert_eq!(flush.matches("save_settings()").count(), 1);
    assert!(flush.contains("settings_write_needs_rollback("));
    // BO08: the entity is gone before the debounce timer can fire on
    // window close, so the close hook must cancel it and flush in place.
    let close = source_region(
        source,
        "window.on_window_should_close(",
        "            focus_handle.focus(",
    );
    assert!(
        close.contains("this.column_width_save_task.take()"),
        "close must drop the pending debounce task"
    );
    assert!(
        close.contains("this.flush_column_widths(cx)"),
        "close must persist column widths before the entity disappears"
    );
}

#[test]
fn sidebar_and_breadcrumb_wire_middle_click_new_tab_and_active_accent() {
    let sidebar_src = include_str!("../sidebar.rs");
    let sidebar_fn = source_region(sidebar_src, "    pub(super) fn sidebar(", "\n}\n");
    assert_eq!(
        sidebar_fn
            .matches("self.sidebar_middle_click_handler(")
            .count(),
        4,
        "place, bookmark, recent, and mount rows must each open in a new tab on middle-click"
    );
    assert_eq!(
        sidebar_fn.matches("rgb(p.blue)").count(),
        4,
        "all 4 sidebar sections must highlight the active item with the accent bar"
    );
    assert_eq!(
        sidebar_fn.matches(".border_l_2()").count(),
        4,
        "all 4 sidebar sections must keep a fixed 2px left border for zero-shift active accents"
    );
    assert_eq!(
        sidebar_fn.matches(".border_t_1()").count(),
        3,
        "Bookmarks, Recent, and Drives headers must each render a top divider"
    );
    assert_eq!(
        sidebar_fn.matches(".pt_2()").count(),
        3,
        "section divider headers must preserve 8px top padding"
    );
    assert_eq!(
        sidebar_fn.matches(".pb_1()").count(),
        3,
        "section divider headers must use pb_1 without py_1 overriding pt_2"
    );
    let trash_branch = source_region(sidebar_fn, "if is_trash {", "} else if let Some(target)");
    assert!(
        !trash_branch.contains("sidebar_middle_click_handler"),
        "Trash row must not wire middle-click new-tab handler"
    );
    let mid_helper = source_region(
        sidebar_src,
        "    pub(super) fn sidebar_middle_click_handler(",
        "    /// BM08: make a sidebar location row",
    );
    assert!(mid_helper.contains("MouseButton::Middle"));
    assert!(mid_helper.contains("this.new_tab_at(target.clone(), cx)"));

    let bars_src = concat!(
        include_str!("../bars.rs"),
        "\n",
        include_str!("../bars/menu.rs")
    );
    let breadcrumb_region = source_region(
        bars_src,
        "        let mut breadcrumb = div()",
        "        let back = icon_button(",
    );
    assert!(
        breadcrumb_region.contains("MouseButton::Middle")
            && breadcrumb_region.contains("this.new_tab_at(mid_path.clone(), cx)"),
        "breadcrumb segments must open in a new tab on middle-click"
    );
    assert!(
        breadcrumb_region.contains("Tooltip::new(full_path.clone())"),
        "breadcrumb segments must expose full path tooltip on hover"
    );
}

#[test]
fn list_grid_focus_zero_shift_dir_new_tab_menu_and_hidden_counter() {
    let list_view = include_str!("../list_view.rs");
    let entry_menu = without_comments(source_region(
        list_view,
        "    pub(super) fn entry_menu(",
        "    pub(super) fn sort_header_cell(",
    ));
    assert!(
        entry_menu.contains("this.can_open_tab()")
            && !entry_menu.contains("this.tabs.can_open_tab()"),
        "entry_menu must check Explorer::can_open_tab() (Directory view + tab capacity)"
    );
    let dir_new_tab_branch = source_region(
        &entry_menu,
        "if is_dir {\n                let new_tab_weak",
        "menu = menu\n                .item(\n                    PopupMenuItem::new(\"ファイルマネージャで表示\")",
    );
    assert!(
        dir_new_tab_branch.contains("PopupMenuItem::new(\"新しいタブで開く\")")
            && dir_new_tab_branch.contains(".disabled(!can_open_tab)")
            && dir_new_tab_branch.contains("this.new_tab_at(target, cx)"),
        "folder-only if is_dir branch must expose 新しいタブで開く wired to new_tab_at"
    );

    let sort_cell = without_comments(source_region(
        list_view,
        "    pub(super) fn sort_header_cell(",
        "    pub(super) fn sort_header(",
    ));
    assert!(
        sort_cell.contains(".when(active, |cell| cell.font_weight(FontWeight::SEMIBOLD))"),
        "active sort header column must use semibold weight"
    );

    let list_row = without_comments(source_region(
        list_view,
        "    pub(super) fn list_row(",
        "    pub(super) fn grid_cell(",
    ));
    let grid_cell = without_comments(source_region(
        list_view,
        "    pub(super) fn grid_cell(",
        "\n}\n",
    ));
    for (name, body) in [("list_row", list_row), ("grid_cell", grid_cell)] {
        assert!(
            body.contains(".border_l_2()"),
            "{name} must reserve a fixed 2px left border"
        );
        assert!(
            !body.contains(".when(focused, |row| row.border_l_2()")
                && !body.contains(".when(focused, |cell| cell.border_l_2()"),
            "{name} must not toggle border_l_2 conditionally on focus (causes 2px horizontal shift)"
        );
    }

    let bars = concat!(
        include_str!("../bars.rs"),
        "\n",
        include_str!("../bars/menu.rs")
    );
    let status_bar = without_comments(source_region(
        bars,
        "    pub(super) fn status_bar(",
        "    pub(super) fn tab_bar(",
    ));
    let hidden_slot = source_region(
        &status_bar,
        "&& hidden_count > 0\n                    && !self.settings.show_hidden",
        "if !visible_slots.contains(&SecondarySlot::UndoCount)",
    );
    let trash_hidden = source_region(
        hidden_slot,
        "if self.view == ViewSource::Trash {",
        "} else {",
    );
    assert!(
        !trash_hidden.contains("hidden-counter") && !trash_hidden.contains("toggle_hidden"),
        "Trash hidden counter must remain non-clickable"
    );
    let dir_hidden = source_region(
        hidden_slot,
        "} else {\n                        div()\n                            .id(\"hidden-counter\")",
        "                } else {",
    );
    assert!(
        dir_hidden.contains(".aria_label(")
            && dir_hidden.contains("Tooltip::new(")
            && dir_hidden.contains("this.focus_handle.focus(window, cx)")
            && dir_hidden.contains("this.toggle_hidden(cx)"),
        "Directory hidden counter must expose aria_label, tooltip, focus restoration, and toggle_hidden"
    );

    let tab_bar = without_comments(source_region(
        bars,
        "    pub(super) fn tab_bar(",
        "    pub(super) fn toolbar(",
    ));
    assert!(
        tab_bar.contains("Tooltip::new(TAB_MENU_NEW_TAB)"),
        "tab-new button must reuse TAB_MENU_NEW_TAB for its shortcut tooltip"
    );
}

#[test]
fn search_pills_active_tab_and_undo_counter_polish() {
    let bars = concat!(
        include_str!("../bars.rs"),
        "\n",
        include_str!("../bars/menu.rs")
    );
    let search_bar = without_comments(source_region(
        bars,
        "    pub(super) fn search_bar(",
        "    pub(super) fn search_history_bar(",
    ));
    assert_eq!(
        search_bar.matches(".border_1()").count(),
        3,
        "search mode, scope, and kind pills must reserve a fixed 1px border"
    );
    assert_eq!(
        search_bar.matches("FontWeight::SEMIBOLD").count(),
        3,
        "active search mode, scope, and kind pills must use semibold weight"
    );
    assert_eq!(
        search_bar.matches(".aria_label(").count(),
        3,
        "search mode, scope, and kind pills must expose aria_label"
    );

    let status_bar = without_comments(source_region(
        bars,
        "    pub(super) fn status_bar(",
        "    pub(super) fn tab_bar(",
    ));
    let undo_slot = source_region(
        &status_bar,
        ".id(\"undo-counter\")",
        "ActiveModal::UndoHistory",
    );
    assert!(
        undo_slot.contains(".aria_label(") && undo_slot.contains("Tooltip::new("),
        "undo-counter must expose aria_label and tooltip matching hidden-counter"
    );

    let tab_bar = without_comments(source_region(
        bars,
        "    pub(super) fn tab_bar(",
        "    pub(super) fn toolbar(",
    ));
    assert!(
        tab_bar.contains(".font_weight(FontWeight::SEMIBOLD)"),
        "active tab must use semibold weight for visual hierarchy consistency"
    );
}

#[test]
fn toolbar_wires_grouping_copy_path_quick_preview_terminal_and_active_toggle() {
    let bars = concat!(
        include_str!("../bars.rs"),
        "\n",
        include_str!("../bars/menu.rs")
    );
    let toolbar = without_comments(source_region(
        bars,
        "    pub(super) fn toolbar(",
        "    }\n}\n",
    ));
    for expected in [
        r#""copy-current-path""#,
        r#""quick-preview""#,
        r#""open-terminal""#,
        "this.copy_path(this.cwd.clone(), cx)",
        "this.open_preview_selected(cx)",
        "this.close_preview(cx)",
        "this.open_terminal_for_selection(cx)",
        "toolbar_separator(&p)",
    ] {
        assert!(toolbar.contains(expected), "toolbar must wire {expected}");
    }
    assert!(
        toolbar.contains("let toggle_hidden = icon_button_active("),
        "toggle-hidden must use icon_button_active so active state shows clearly"
    );
    assert!(
        toolbar.matches("toolbar_separator(&p)").count() >= 4,
        "toolbar must visually separate navigation, history, view/location, actions, and settings"
    );
}

#[test]
fn status_bar_wires_multi_selection_summary_outside_trash() {
    let bars = concat!(
        include_str!("../bars.rs"),
        "\n",
        include_str!("../bars/menu.rs")
    );
    let status_bar = without_comments(source_region(
        bars,
        "    pub(super) fn status_bar(",
        "    /// Horizontal tab bar",
    ));
    for expected in [
        "self.selection.len() >= 2 && self.view != ViewSource::Trash",
        "format_multi_selection_summary(",
        "format_selection_status(",
    ] {
        assert!(
            status_bar.contains(expected),
            "status_bar must wire {expected}"
        );
    }
}

#[test]
fn sidebar_context_menu_menubar_tab_order_and_settings_tabs_are_wired() {
    let sidebar = super::without_comments(include_str!("../sidebar.rs"));
    assert!(
        sidebar.matches("Self::sidebar_dir_menu(").count() >= 4,
        "all 4 sidebar directory sections (places, bookmarks, recent, mounts) must wire sidebar_dir_menu"
    );
    assert!(
        sidebar.contains("Self::sidebar_trash_menu("),
        "sidebar Trash row must wire sidebar_trash_menu"
    );

    let main_src = super::without_comments(include_str!("../main.rs"));
    let menu_pos = main_src
        .find(".child(self.menu_bar(cx))")
        .expect("main.rs must render menu_bar");
    let tab_pos = main_src
        .find(".children(tab_bar)")
        .expect("main.rs must render tab_bar");
    let toolbar_pos = main_src
        .find(".child(self.toolbar(window, cx))")
        .expect("main.rs must render toolbar");
    assert!(
        menu_pos < tab_pos && tab_pos < toolbar_pos,
        "top chrome order must be menu_bar -> tab_bar -> toolbar (tabs above path)"
    );

    let bars = super::without_comments(concat!(
        include_str!("../bars.rs"),
        "\n",
        include_str!("../bars/menu.rs")
    ));
    for label in [
        r#""ファイル""#,
        r#""編集""#,
        r#""表示""#,
        r#""移動""#,
        r#""ヘルプ""#,
    ] {
        assert!(bars.contains(label), "menu_bar must include {label} menu");
    }

    let settings_render = super::without_comments(include_str!("../settings_ui/render.rs"));
    assert!(
        !settings_render.contains("TabBar::new"),
        "settings_ui must use native GPUI segmented tabs instead of gpui-component TabBar"
    );
    assert!(
        settings_render.contains(r#"("settings-tab", idx)"#),
        "settings_ui must wire native clickable settings-tab items"
    );
}

#[test]
fn dual_pane_wiring_covers_toolbar_menubar_tab_switch_and_transfer_reload() {
    let bars = concat!(
        include_str!("../bars.rs"),
        "\n",
        include_str!("../bars/menu.rs")
    );
    assert!(
        bars.contains("\"toggle-dual-pane\""),
        "toolbar must expose the dual-pane toggle button"
    );
    assert!(
        bars.contains("\"左右2ペインモード\""),
        "menu bar View menu must expose dual-pane mode toggle"
    );
    assert!(
        bars.contains("transfer_to_opposite_pane(false, cx)")
            && bars.contains("transfer_to_opposite_pane(true, cx)"),
        "menu bar View menu must expose cross-pane copy and move"
    );

    let shortcuts = include_str!("../shortcuts.rs");
    let escape_pos = shortcuts
        .find("// Escape is intentionally literal here:")
        .expect("main directory escape cancel guard missing");
    let tab_pos = shortcuts
        .find("self.switch_active_pane(cx);")
        .expect("bare Tab dual-pane switch missing");
    assert!(
        escape_pos < tab_pos,
        "bare Tab pane switch must run after modal, filter-input, and main escape guards"
    );
    let loading = include_str!("../loading.rs");
    let rebuild = source_region(
        loading,
        "    pub(super) fn rebuild_view(&mut self, keep: Option<PathBuf>) {",
        "    pub(super) fn watched_dirs(&self) -> Vec<PathBuf> {",
    );
    assert!(
        rebuild.contains("self.refresh_secondary_pane_view();"),
        "rebuild_view must call refresh_secondary_pane_view to sync hidden/sort changes"
    );
    let dp_src = include_str!("../dual_pane.rs");
    let focus_fn = source_region(
        dp_src,
        "    pub(super) fn focus_secondary_pane_at(",
        "    /// Open the active pane's current directory in the opposite pane.",
    );
    let guard_pos = focus_fn
        .find("self.view != ViewSource::Directory")
        .expect("focus_secondary_pane_at must guard non-Directory view");
    let switch_pos = focus_fn
        .find("self.switch_active_pane(cx);")
        .expect("focus_secondary_pane_at must call switch_active_pane");
    assert!(
        guard_pos < switch_pos,
        "non-Directory guard must return before switching or selecting"
    );

    let actions = include_str!("../actions_controller.rs");
    assert!(
        actions.contains("this.reload_secondary_pane(cx);"),
        "transfer completion must refresh the secondary pane in dual-pane mode"
    );

    let main_src = include_str!("../main.rs");
    assert!(
        main_src.contains("self.render_secondary_pane(cx)")
            && main_src.contains("PaneSide::Left => (active_pane, secondary_pane)"),
        "Explorer::render must render left/right split panes ordered by active_side"
    );
}
