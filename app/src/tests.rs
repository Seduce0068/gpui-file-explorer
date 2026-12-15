// SPDX-License-Identifier: AGPL-3.0-or-later
//! Source-guard and integration tests previously inline in `main.rs`.

use crate::strings::{
    STATUS_KEYMAP_FORMAT_INVALID, STATUS_RENAME_EXISTS_PREFIX, STATUS_RENAME_NO_PARENT,
};
// Explicit imports only: the crate-root `use gpui_kit::*` would shadow the
// built-in `#[test]` attribute if pulled in via `use super::*`.
use super::{
    chord_for_action, clear_rescan_failure_after_successful_read, core_trash_items,
    focus_search_name_key_reaches_dispatch, fuzzy_candidates, fuzzy_score, keymap_chord_reserved,
    keymap_limit_status, labeled_display_name, parse_chord, rank_fuzzy, redo_exists_status,
    redo_missing_status, redo_trash_failed_status, redo_trash_should_record_undo,
    settings_restoring_preview_fields, settings_restoring_recent_search, settings_sort_next,
    settings_validation_status, settings_with_live_save_error, settings_write_status, status_color,
    tab_label, terminal_dir_for, trashed_ids_from_snapshot, undo_exists_status,
    undo_history_key_closes, Explorer, FuzzyCandidate, FuzzySource, KeyAction, KeyMap, UndoAction,
    ViewLayout, C_GREEN, C_RED, ERR_FOLDER_CREATE, KEYMAP_FORMAT_HINT, SEARCH_GLOBAL_CAP,
    STATUS_ERROR_PREFIX, STATUS_FOLDER_CREATING, STATUS_KEYMAP_INVALID_PREFIX, STATUS_REDO_FAILED,
    STATUS_RESCAN_FAILED, STATUS_TERMINAL_COMMAND_INVALID, STATUS_UNDO_FAILED,
};
use crate::model::{Entry, SavedSearch};
use crate::settings::{Settings, SettingsSaveError};
use crate::settings_status::settings_reset_status;
use crate::strings::{
    STATUS_SETTINGS_RESET_PREFIX, STATUS_UNDO_EXISTS_SUFFIX, STATUS_UNDO_MISSING_SUFFIX,
};
use crate::trash_view;
use std::ffi::OsString;
use std::path::PathBuf;

#[test]
fn alt_t_and_alt_k_dialogs_choose_the_read_only_footer() {
    // AT01 + AW03: 3 つのダイアログ（Alt+T / Alt+K / ブックマークラベル）が
    // ui_is_read_only()（read_only / ephemeral / load_error の統合判定）
    // から脚文を選ぶことを source-guard で固定する。ラベルは削除案内を
    // 併記するため、共通文言部分だけがセッションに応じて切り替わる。
    let source = include_str!("dialogs.rs");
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
    let source = include_str!("dialogs.rs");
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

// Z14: the successful read must actually clear the held RESCAN_FAILED
// notice (F6-36 "until the next successful read"), not merely let a later
// status overwrite it by accident.
/// Slice of `include_str!("main.rs")` spanning an item marker up to the
/// next item marker; keeps source assertions away from the test text.
///
/// Both markers must be present and distinct. The end marker is searched
/// *after* the whole start marker, so a marker that is a substring of
/// `start` cannot produce an empty region. A missing end marker is a bug in
/// the guard itself (the old `unwrap_or(source.len())` silently returned
/// the rest of the file and could let an assertion pass for the wrong
/// code), so it panics instead of being tolerated.
///
/// Global uniqueness of the marker strings is intentionally not asserted:
/// this test module embeds every marker as a string literal inside
/// `include_str!("main.rs")`, and several items also exist in more than one
/// impl block. The first in-code occurrence is the intended one.
fn source_region<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
    assert!(!start.is_empty(), "empty start source marker");
    assert!(!end.is_empty(), "empty end source marker");
    assert_ne!(start, end, "start and end source markers must differ");
    let from = source
        .find(start)
        .unwrap_or_else(|| panic!("missing source marker: {start}"));
    let after_start = from + start.len();
    let to = source[after_start..]
        .find(end)
        .map(|offset| after_start + offset)
        .unwrap_or_else(|| panic!("missing end source marker: {end} after {start}"));
    &source[from..to]
}

/// Verify a source marker is unique before it is passed to `source_region`.
/// A generic marker such as `if self.view == ViewSource::Search {` occurs in
/// several handlers; `source_region` takes the first hit, so a guard meant
/// for one route can silently inspect thousands of unrelated lines.
fn unique_source_marker(source: &str, marker: &str) {
    assert_eq!(
        source.matches(marker).count(),
        1,
        "source marker must be unique: {marker:?}"
    );
}

/// BA11: one authoritative production/test split. Everything from the
/// last `#[cfg(test)]` onward is test code, including the small helper
/// modules that precede `mod tests`. A silent fallback to the whole
/// source would let those literals inflate `.matches()` counts.
fn production_text(source: &str) -> &str {
    const SEPARATOR: &str = "#[cfg(test)]\nmod tests;";
    let mut parts = source.split(SEPARATOR);
    let production = parts
        .next()
        .unwrap_or_else(|| panic!("missing production portion"));
    assert!(parts.next().is_some(), "missing production/test separator");
    assert!(
        parts.next().is_none(),
        "expected exactly one production/test separator"
    );
    production
}

/// BE19: ガード oracle のマーカーが production_text 上で一意でなければ、
/// `source_region` は最初の一致を掴んで無関係な領域を検証してしまう。
/// `unique_source_marker` を従来の 1 箇所だけではなくガード経路へ段階導入
/// するための wrapper。全ガードはこれを通ること。
fn guard_region<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
    let production = production_text(source);
    unique_source_marker(production, start);
    unique_source_marker(production, end);
    source_region(source, start, end)
}

/// BL03: `guard_region` delegates to `source_region`, whose slice still
/// contains comments. A commented-out statement can therefore satisfy a
/// naive `contains` oracle while the real production code does not do the
/// thing the comment claims. Strip `//` line comments and `/* … */` block
/// comments before asserting, while leaving string / char literals intact.
#[derive(Clone, Copy, PartialEq)]
enum SliceState {
    Code,
    LineComment,
    BlockComment,
    StringLiteral,
    CharLiteral,
}

fn without_comments(region: &str) -> String {
    let mut out = String::with_capacity(region.len());
    let mut chars = region.chars().peekable();
    let mut state = SliceState::Code;
    while let Some(c) = chars.next() {
        match state {
            SliceState::Code => match c {
                '/' if chars.peek() == Some(&'/') => {
                    chars.next();
                    state = SliceState::LineComment;
                }
                '/' if chars.peek() == Some(&'*') => {
                    chars.next();
                    state = SliceState::BlockComment;
                }
                '"' => {
                    out.push(c);
                    state = SliceState::StringLiteral;
                }
                '\'' => {
                    out.push(c);
                    state = SliceState::CharLiteral;
                }
                _ => out.push(c),
            },
            SliceState::LineComment => {
                if c == '\n' {
                    out.push(c);
                    state = SliceState::Code;
                }
            }
            SliceState::BlockComment => {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    state = SliceState::Code;
                } else if c == '\n' {
                    out.push(c);
                }
            }
            SliceState::StringLiteral | SliceState::CharLiteral => {
                out.push(c);
                match c {
                    '\\' => {
                        if let Some(escaped) = chars.next() {
                            out.push(escaped);
                        }
                    }
                    '"' if state == SliceState::StringLiteral => state = SliceState::Code,
                    '\'' if state == SliceState::CharLiteral => state = SliceState::Code,
                    _ => {}
                }
            }
        }
    }
    out
}

#[test]
fn without_comments_removes_line_and_block_comments_only() {
    let input = concat!(
        "let live = 1; // carry_over = dead();\n",
        "/* carry_over = dead(); */\n",
        "let carry_over = alive();\n",
        "let literal = \"// not a comment\";\n"
    );
    let stripped = without_comments(input);
    assert!(
        !stripped.contains("dead();"),
        "both comment styles must be removed: {stripped}"
    );
    assert_eq!(
        stripped.matches("carry_over = alive();").count(),
        1,
        "real production code must survive: {stripped}"
    );
    assert!(
        stripped.contains("\"// not a comment\""),
        "comment markers inside literals must not be stripped: {stripped}"
    );
}

#[test]
fn weak_oracle_guard_markers_are_unique_in_production_text() {
    // BE19: ガード oracle が使うマーカーの一意性を一覧で固定する。
    // production_text はテスト内の同名リテラルを除外するため、ここでの
    // count()==1 は「本番コードにだけ存在する」ことを意味する。
    let actions_source = include_str!("actions_controller.rs");
    const MARKERS: &[&str] = &[
        "    pub(super) fn run_transfer(\n",
        "    /// Copy files/directories dropped from the OS into the current directory.",
        "    pub(super) fn drop_internal_into(\n",
        "    /// Copy OS-dropped paths into `destination`",
        "    pub(super) fn drop_external_into(\n",
    ];
    for marker in MARKERS {
        unique_source_marker(actions_source, marker);
    }
}

#[test]
fn source_region_rejects_a_missing_end_marker() {
    let source = "    fn first() {\n    }\n    fn second() {\n    }\n";
    assert_eq!(
        source_region(source, "    fn first() {", "    fn second() {"),
        "    fn first() {\n    }\n"
    );
    // 終端マーカーが無ければ、ファイル末尾まで黙って返すのではなく panic する。
    let result = std::panic::catch_unwind(|| {
        source_region(source, "    fn first() {", "    fn missing() {")
    });
    assert!(
        result.is_err(),
        "a missing end marker must not be tolerated"
    );
}

#[test]
fn source_region_rejects_identical_markers() {
    let result = std::panic::catch_unwind(|| source_region("abc", "a", "a"));
    assert!(result.is_err(), "start and end must be distinct markers");
}

#[test]
fn production_text_excludes_small_test_blocks_from_counts() {
    // BB12: small #[cfg(test)] helper modules precede `mod tests`. They
    // remain in the production slice today, so pin the fact that they do
    // not contain the literals the source-guard counts depend on.
    let separator = concat!("#[cfg(test)]", "\n", "mod tests;");
    let source = include_str!("main.rs");
    let production = production_text(source);
    assert!(!production.contains(separator));
    let before_main_tests = production;
    assert_eq!(
        before_main_tests
            .matches(concat!("self", ".rollback_settings("))
            .count()
            + include_str!("dialog_controllers.rs")
                .matches(concat!("self", ".rollback_settings("))
                .count()
            + include_str!("actions_controller.rs")
                .matches(concat!("self", ".rollback_settings("))
                .count()
            + include_str!("tabs_nav.rs")
                .matches(concat!("self", ".rollback_settings("))
                .count()
            + include_str!("settings_controller.rs")
                .matches(concat!("self", ".rollback_settings("))
                .count(),
        // BM09 adds one legitimate rollback call in `flush_column_widths`;
        // 2 calls moved to `dialog_controllers.rs`, 3 to `actions_controller.rs`,
        // 2 to `tabs_nav.rs`, and 1 to `settings_controller.rs` (#46).
        8,
        "small test blocks must not add rollback literals"
    );
    let missing = std::panic::catch_unwind(|| production_text("fn production() {}"));
    assert!(
        missing.is_err(),
        "a missing separator must not be tolerated"
    );
}

/// Byte index just past the brace closing the block opened at `open`.
fn braced_block_end(source: &str, open: usize) -> usize {
    assert_eq!(source.as_bytes()[open], b'{');
    let mut depth = 0usize;
    for (offset, ch) in source[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1).expect("unbalanced braces");
                if depth == 0 {
                    return open + offset + 1;
                }
            }
            _ => {}
        }
    }
    panic!("unterminated braced block");
}

// AA01(a): F5 success is a fresh read too. `reload` cannot be driven
// headlessly (it needs a live GPUI Context), so pin the call site in source
// and exercise the exact status transition with the shared helper above.
#[test]
fn f5_reload_success_clears_the_held_rescan_failure() {
    let source = include_str!("loading.rs");
    let reload = source_region(
        source,
        "    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_load_error(",
    );
    let ok = reload
        .find("Ok(entries) => {")
        .expect("reload success branch missing");
    let err = reload[ok..]
        .find("Err(error) => {")
        .map(|offset| ok + offset)
        .expect("reload error branch missing");
    let ok_branch = &reload[ok..err];
    assert!(
        ok_branch.contains(concat!("clear_rescan_failure_", "after_successful_read")),
        "F5 success must clear the held failure; Ok branch was:\n{ok_branch}"
    );

    let mut status = format!("{STATUS_RESCAN_FAILED}: permission denied");
    assert!(clear_rescan_failure_after_successful_read(&mut status));
    assert_eq!(status, "");
}

// AA01(b): a successful reconcile with an unchanged fingerprint has
// changed=false AND clear_error=false, so it never enters the
// `should_apply_loaded_on_reconcile` branch. The clear must therefore sit
// after that branch, not inside it.
#[test]
fn no_change_reconcile_success_clears_the_held_rescan_failure() {
    use super::should_apply_loaded_on_reconcile;

    let source = include_str!("watch_reconcile.rs");
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    let guard = reconcile
        .find("if applied {")
        .expect("reconcile apply guard missing");
    let open = guard
        + reconcile[guard..]
            .find('{')
            .expect("reconcile apply guard body missing");
    let after_guard = &reconcile[braced_block_end(reconcile, open)..];
    assert!(
        after_guard.contains(concat!("clear_rescan_failure_", "after_successful_read")),
        "a no-change successful reconcile must clear outside the apply guard; tail was:\n{after_guard}"
    );

    // The exact flag combination that used to skip the clear.
    assert!(!should_apply_loaded_on_reconcile(false, false));
    let mut status = format!("{STATUS_RESCAN_FAILED}: read failed");
    assert!(clear_rescan_failure_after_successful_read(&mut status));
    assert_eq!(status, "");
}

// AS04: F5 in the Search view re-runs the query instead of reloading the
// directory. That success is a successful read too, so it must end the
// F6-36 hold before `apply_search_filter` builds the new result summary.
#[test]
fn search_completion_clears_the_held_rescan_failure() {
    let source = include_str!("search_controller.rs");
    let run_search = source_region(
        source,
        "    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn apply_search_filter(",
    );
    let ok = run_search
        .find("if this.search.generation != generation {")
        .expect("run_search generation guard missing");
    let clear = run_search[ok..]
        .find(concat!("clear_rescan_failure_", "after_successful_read"))
        .expect("run_search success must clear the held failure");
    let filter = run_search[ok..]
        .find("this.apply_search_filter(cx);")
        .expect("run_search must apply the search filter");
    assert!(
        clear < filter,
        "the clear must precede apply_search_filter, whose guard would keep the failure"
    );

    let mut status = format!("{STATUS_RESCAN_FAILED}: permission denied");
    assert!(clear_rescan_failure_after_successful_read(&mut status));
    assert_eq!(status, "");
}

/// BF22: a superseded completion must not touch the *new* search's task,
/// cancel flag or running flag — that cleanup belongs at the start of the
/// newer run (and in `open_search`), never on the mismatch early return.
#[test]
fn stale_search_completion_does_not_clean_up_the_new_search() {
    let source = include_str!("search_controller.rs");
    let stale = source_region(
        source,
        "if this.search.generation != generation {",
        "this.search.last_stats = stats;",
    );
    for marker in [
        "task = None",
        "task.take()",
        "running = false",
        "cancel.take()",
    ] {
        assert!(
            !stale.contains(marker),
            "the generation-mismatch early return must not clear the newer search's {marker}"
        );
    }
    let stale_lower = stale.to_lowercase();
    assert!(
        stale_lower.contains("drop the new") && stale_lower.contains("bf22"),
        "the early return must explain that cleanup would drop the new task"
    );
}

// BP06: `set_load_error` replaces LoadState only; the Err branch must also
// overwrite the in-progress caption or "フォルダを作成中…" stays on the bar.
#[test]
fn new_folder_failure_replaces_the_creating_status() {
    let source = include_str!("actions_controller.rs");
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

// BP07: publishing active_roots at run start let the previous rows be
// badged with the *new* roots during an F5 re-search. Pin the atomic
// publication of roots + stats + entries on the successful completion.
#[test]
fn search_roots_and_stats_are_published_with_completed_results() {
    let source = include_str!("search_controller.rs");
    let run_search = source_region(
        source,
        "    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn apply_search_filter(",
    );
    let held = run_search
        .find("let published_roots = roots.clone();")
        .expect("new roots must be held until completion");
    let completion = run_search
        .find("if this.search.generation != generation {")
        .expect("generation guard missing");
    let roots = run_search
        .find("this.search.active_roots = published_roots;")
        .expect("roots must be published at completion");
    let stats = run_search
        .find("this.search.last_stats = stats;")
        .expect("stats must be published at completion");
    let rows = run_search
        .find("this.all_entries = entries.into_iter()")
        .expect("results must be published at completion");
    assert!(
        held < completion,
        "roots must be held, not published at start"
    );
    assert!(completion < roots && roots < stats && stats < rows);
    assert!(
        !run_search[..completion].contains("self.search.last_stats = SearchRunStats::default();"),
        "last_stats must describe the visible rows while a new walk runs"
    );
    assert!(
        !run_search[..completion].contains("self.search.active_roots = roots.clone();"),
        "active_roots must not be replaced while old rows are visible"
    );
}

// BP15: both source-badge render sites must go through walked_search_roots
// so a capped / cancelled walk cannot badge a row with a root it never
// entered.
#[test]
fn source_badges_read_walked_roots_at_both_render_sites() {
    let list_view = include_str!("list_view.rs");
    for (start, end) in [
        (
            "    pub(super) fn list_row(",
            "    pub(super) fn grid_cell(",
        ),
        ("    pub(super) fn grid_cell(", "\n}\n"),
    ] {
        let site = source_region(list_view, start, end);
        assert!(
            site.contains("walked_search_roots(&this.search.active_roots, this.search.last_stats)"),
            "{start} must derive badge roots from the walked-root guard"
        );
        assert!(
            site.contains("source_label_for(&entry, roots)"),
            "{start} must render the badge from the guarded roots"
        );
    }
}

#[test]
fn settings_validation_error_status_is_red() {
    // The settings Save path mirrors validation errors from the card footer
    // into `self.status`. AP01: those messages are now registered in
    // STATUS_ERROR_MARKERS, so they classify as concrete errors(red) even
    // without the prefix. Keep pinning the handler's prefix composition so
    // a future refactor cannot silently drop the explicit error signal.
    // Use the same helper the Save handler calls.
    // AC08: the settings-card invalid-keymap error must carry the same
    // canonical format hint as the Alt+K dialog. The Save handler needs a
    // live GPUI context, so pin its wiring in source and check that the
    // composed message still classifies as red when mirrored.
    let source = include_str!("settings_controller.rs");
    let handler = source_region(
        source,
        "    fn on_settings_action(",
        "
}
",
    );
    assert!(handler.contains("STATUS_KEYMAP_INVALID_PREFIX"));
    assert!(
        handler.contains("KEYMAP_FORMAT_HINT"),
        "settings-card invalid-keymap error must include the shared format hint"
    );
    let invalid_keymap = format!("{STATUS_KEYMAP_INVALID_PREFIX}ctrl+x（{KEYMAP_FORMAT_HINT}）");
    // BP03: the old `contains(KEYMAP_FORMAT_HINT)` just echoed the constant
    // used to build the string. Pin the entire composed message instead.
    assert_eq!(
        invalid_keymap,
        "無効なキーマップ指定: ctrl+x（形式: アクション名 コード または unbind アクション名（例: open_preview ctrl+shift+p）。設定カードでは 操作=キー も可（例: open_preview=ctrl+shift+p））"
    );

    let messages = [
        invalid_keymap,
        keymap_limit_status(),
        STATUS_TERMINAL_COMMAND_INVALID.to_string(),
    ];
    for message in messages {
        // AP01: 赤が STATUS_ERROR_PREFIX だけに依存しないことを固定する。
        assert_eq!(status_color(&message), C_RED, "unprefixed: {message}");
        let mirrored = settings_validation_status(&message);
        assert!(
            mirrored.starts_with(STATUS_ERROR_PREFIX),
            "handler composition lost the prefix: {mirrored}"
        );
        assert_eq!(mirrored, format!("{STATUS_ERROR_PREFIX}{message}"));
        assert_eq!(status_color(&mirrored), C_RED, "mirrored: {mirrored}");
    }
}

#[test]
fn dialog_validation_errors_are_mirrored_to_a_red_status() {
    // AJ03 / AM01: Alt+K / Alt+T と F2 のダイアログ内エラーも設定カードと
    // 同じく `settings_validation_status` を通してステータスバーへミラーする。
    // ヘルパーは GPUI Context を要するため、ここではソース配線を固定し、
    // 実際のミラー文言が赤に分類されることを確認する。
    let source = include_str!("dialog_controllers.rs");
    for (helper, param) in [
        ("fn set_keymap_error(", "error"),
        ("fn set_terminal_command_error(", "error"),
        ("fn set_rename_error(", "message"),
    ] {
        let body = source_region(source, helper, "\n    }\n");
        let mirror = format!("settings_validation_status({param})");
        assert!(
            body.contains(&mirror),
            "{helper} must mirror the dialog error into self.status"
        );
        let assignment = format!("self.status = {mirror}");
        assert!(
            body.contains(&assignment),
            "{helper} must assign the mirrored status"
        );
    }
    for message in [
        STATUS_KEYMAP_FORMAT_INVALID,
        STATUS_TERMINAL_COMMAND_INVALID,
        STATUS_RENAME_NO_PARENT,
        STATUS_RENAME_EXISTS_PREFIX,
    ] {
        let mirrored = settings_validation_status(message);
        assert_eq!(status_color(&mirrored), C_RED, "dialog error: {mirrored}");
    }
    // 動的な上限通知も同じ経路で赤になること。
    let limit = keymap_limit_status();
    assert_eq!(status_color(&settings_validation_status(&limit)), C_RED);
}

#[test]
fn all_theme_choices_share_one_application_path() {
    // AX08: Dark / Light / System の別ルートを無くし、3 選択子すべてが
    // settings.theme / palette / icon resolver / GPUI Theme を同じ順で更新する。
    let settings_source = include_str!("settings_controller.rs");
    let actions_source = include_str!("actions_controller.rs");
    let apply = source_region(
        actions_source,
        "    pub(super) fn apply_theme_mode(",
        "    /// Undo an in-memory settings preview",
    );
    for step in [
        "self.settings.theme = mode;",
        "self.palette = AppPalette::for_mode(mode);",
        "self.system_icon_resolver.set_prefer_dark(mode.is_dark());",
        "Theme::sync_system_appearance(None, cx);",
        "Theme::change(mode, None, cx);",
    ] {
        assert!(apply.contains(step), "apply_theme_mode lost {step:?}");
    }

    let choice = source_region(
        actions_source,
        "    pub(super) fn apply_theme_choice(",
        "    /// Undo an in-memory settings preview",
    );
    assert!(
        choice.contains("resolve_theme(choice, system)"),
        "the choice must be resolved against the observed appearance"
    );
    assert!(
        choice.contains("choice == ThemeChoice::System"),
        "only the System choice selects the sync path"
    );

    for (src, start, end, call) in [
        (
            actions_source,
            "    pub(super) fn toggle_theme(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn set_sort(",
            "self.apply_theme_choice(choice, cx);",
        ),
        (
            settings_source,
            "    fn on_settings_action(",
            "
}
",
            "self.apply_theme_choice(theme, cx);",
        ),
    ] {
        let body = source_region(src, start, end);
        assert!(body.contains(call), "{start} must use {call}");
        for duplicated in [
            "Theme::sync_system_appearance",
            "self.palette =",
            "set_prefer_dark",
        ] {
            assert!(
                !body.contains(duplicated),
                "{start} still duplicates {duplicated}"
            );
        }
    }
}

#[test]
fn rows_resolve_selection_lazily_and_thumbnails_use_verified_cache() {
    // #45: rendering a row must not clone the whole selection, stat the
    // entry, or hand the path to an unbounded loader.
    let list_view = include_str!("list_view.rs");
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
    let source = include_str!("actions_controller.rs");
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
            "                    start_generation,\n                    this.clipboard_generation,"
        ),
        "the guard must compare the start snapshot with the live generation"
    );
}

#[test]
fn both_drop_routes_go_through_the_shared_transferable_filter() {
    // BE06: 純粋テストだけでは drop_internal_into / drop_external_into から
    // 共有フィルタ呼び出しが消えても緑だった。両方の配線を固定する。
    let source = include_str!("actions_controller.rs");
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

// AA07: `record_trashed_paths` wraps a blocking trash listing, so exercise
// its pure snapshot-mapping half with raw (invalid UTF-8) bytes and pin the
// wrapper's delegation in source. Losing bytes here would silently break
// undo: ids are compared as OsString, not lossy Strings.
#[cfg(unix)]
#[test]
fn record_trashed_paths_preserves_non_utf8_bytes_and_order() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let id_a = OsString::from_vec(b"/trash/info/a-\xff.trashinfo".to_vec());
    let id_b = OsString::from_vec(b"/trash/info/b-\xfe.trashinfo".to_vec());
    let path_a = PathBuf::from(OsString::from_vec(b"/tmp/\xff-a.txt".to_vec()));
    let path_b = PathBuf::from(OsString::from_vec(b"/tmp/\xfe-b.txt".to_vec()));
    let items = vec![
        trash_view::TrashItem {
            id: id_a.clone(),
            name: OsString::from_vec(b"\xff-a.txt".to_vec()),
            original_parent: PathBuf::from("/tmp"),
            time_deleted: 100,
        },
        trash_view::TrashItem {
            id: id_b.clone(),
            name: OsString::from_vec(b"\xfe-b.txt".to_vec()),
            original_parent: PathBuf::from("/tmp"),
            time_deleted: 200,
        },
    ];

    // Request b before a: caller order (not snapshot order) is preserved,
    // and each returned id must be the exact original byte sequence.
    let recorded = trashed_ids_from_snapshot(&items, &[path_b.clone(), path_a.clone()]);
    assert_eq!(recorded.len(), 2);
    assert_eq!(
        recorded[0].0.as_os_str().as_bytes(),
        path_b.as_os_str().as_bytes()
    );
    assert_eq!(
        recorded[0].1.as_os_str().as_bytes(),
        id_b.as_os_str().as_bytes()
    );
    assert_eq!(
        recorded[1].0.as_os_str().as_bytes(),
        path_a.as_os_str().as_bytes()
    );
    assert_eq!(
        recorded[1].1.as_os_str().as_bytes(),
        id_a.as_os_str().as_bytes()
    );
    assert!(trashed_ids_from_snapshot(&items, &[PathBuf::from("/tmp/missing")]).is_empty());

    // The blocking wrapper must use the exact mapper exercised above.
    let source = include_str!("trash_ops.rs");
    let start = source
        .find("fn record_trashed_paths(trashed: &[PathBuf])")
        .expect("missing record_trashed_paths in trash_ops.rs");
    let end = source[start..]
        .find("pub(crate) fn core_trash_items(")
        .expect("missing core_trash_items in trash_ops.rs");
    let wrapper = &source[start..start + end];
    assert!(
        wrapper.contains(concat!("trashed_ids_from_", "snapshot")),
        "record_trashed_paths must route through the tested mapper: {wrapper}"
    );
}

// P02: there is no headless GPUI window to press F1 in, so verify the guard
// order in the compiled source (same technique as the rollback call-site
// test). The toggle must run after every modal that used to let help stack
// underneath it; needles are split so this test's own text cannot match.
#[test]
fn f1_help_toggle_runs_after_modal_guards() {
    let source = include_str!("shortcuts.rs");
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

#[test]
fn per_root_cap_is_fair_across_roots() {
    assert_eq!(Explorer::per_root_cap(2000, 0), 2000);
    assert_eq!(Explorer::per_root_cap(2000, 1), 2000);
    assert_eq!(Explorer::per_root_cap(2000, 2), 1000);
    assert_eq!(Explorer::per_root_cap(2000, 4), 500);
    assert_eq!(Explorer::per_root_cap(2000, 10), 200);
    assert_eq!(Explorer::per_root_cap(2000, 100), 20);
}

#[test]
fn capped_roots_get_the_unused_budget_back() {
    // BC08: 5 results in root A, 1000 (the per-root cap) in root B.
    // Only B is capped and can contribute more; A has nothing left.
    let plan = Explorer::plan_root_rescans(&[5, 1000], 1000, SEARCH_GLOBAL_CAP);
    assert_eq!(plan, vec![(1, 1000)]);

    // Only the capped root is revisited when another root still has spare
    // capacity; the non-capped root has nothing more to contribute.
    assert_eq!(
        Explorer::plan_root_rescans(&[1000, 10], 1000, SEARCH_GLOBAL_CAP),
        vec![(0, 1000)]
    );
    // With a larger budget both capped roots are re-walked at their own
    // result offset.
    assert_eq!(
        Explorer::plan_root_rescans(&[1000, 1000], 1000, 3_000),
        vec![(0, 1000), (1, 1000)]
    );
    // No budget left (or no root hit its cap): nothing to do.
    assert!(Explorer::plan_root_rescans(&[1000, 1000], 1000, 2000).is_empty());
    assert!(Explorer::plan_root_rescans(&[5, 7], 1000, SEARCH_GLOBAL_CAP).is_empty());
}

#[test]
fn rescan_counters_are_folded_into_search_summary() {
    // BD06: the first-pass counters alone under-report files that only
    // appear after a root's fair share was consumed. Pin the fold into
    // the summary so a future refactor cannot drop it silently.
    let source = include_str!("search_controller.rs");
    let needle = concat!("rescan_skipped_large", ".load(Ordering::SeqCst)");
    assert_eq!(source.matches(needle).count(), 1);
    let needle = concat!("rescan_non_utf8", ".load(Ordering::SeqCst)");
    assert_eq!(source.matches(needle).count(), 1);
    // BG04: 以前は `let merged = ...` で領域を切っていたため、
    // SearchRunStats への代入（fold の着地点）が検証されなかった。
    // 終端を `(merged, stats)` まで延ばして代入先も pin する。
    let region = source_region(
        source,
        concat!("let skipped_large", " = Arc::new(AtomicUsize::new(0));"),
        "(merged, stats)",
    );
    assert!(
        region.contains(concat!("let rescan_skipped_large", " = Arc::new")),
        "rescan counters must be allocated alongside the first-pass counters"
    );
    assert!(
        region.contains(concat!("rescan_non_utf8", ".clone()")),
        "re-scans must use their own non-UTF-8 counter"
    );
    // 空白を落として比較し、折り込み式が両カウンタの和であることを固定する。
    // リテラルを concat! で分割しているのは、上の `.load()` 出現回数
    // アサーションがこのテスト自身の文字列を数えないようにするため。
    let folded: String = region.split_whitespace().collect();
    assert!(
        folded.contains(concat!(
            "skipped_large_files:skipped_large.load(Ordering::SeqCst)",
            "+rescan_skipped_large",
            ".load(Ordering::SeqCst),"
        )),
        "the summary must add the re-scan oversized counter to the first-pass one"
    );
    assert!(
        folded.contains(concat!(
            "non_utf8_files:non_utf8.load(Ordering::SeqCst)",
            "+rescan_non_utf8",
            ".load(Ordering::SeqCst),"
        )),
        "the summary must add the re-scan non-UTF-8 counter to the first-pass one"
    );
}

// BH03: the app must hand one shared path set to *every* content walk.
// Without this oracle, deleting `counted_paths: Some(...)` from run_root
// compiles and all tests stay green while re-scans double-count files.
#[test]
fn content_search_walks_share_the_counted_path_set() {
    let source = include_str!("search_controller.rs");
    let region = source_region(
        source,
        "            let counted_paths = Arc::new(Mutex::new(CountedPaths::default()));",
        "            let mut batches: Vec<Vec<SearchResult>>",
    );
    let setup = region
        .find("let counted_paths")
        .expect("shared counted-path set must be allocated");
    let run_root = region
        .find("let run_root = |root: &PathBuf")
        .expect("run_root closure");
    let wiring = region
        .find(concat!("counted_paths", ": Some(counted_paths.clone()),"))
        .expect("run_root must pass the shared set into content searches");
    assert!(
        setup < run_root && run_root < wiring,
        "allocate the set before run_root and wire it inside run_root"
    );
    assert_eq!(region.matches("CountedPaths::default()").count(), 1);
    assert_eq!(
        region.matches(concat!("counted_paths", ": Some(")).count(),
        1
    );
}

// BH17: a fixture with `walked_roots` does not prove the walk increments
// the counter or that the status side consumes it. Pin both sites.
#[test]
fn walked_roots_is_counted_and_used_by_the_status_summary() {
    let source = include_str!("search_controller.rs");
    let walk = source_region(
        source,
        "            let mut walked_roots = 0usize;",
        "            (merged, stats)",
    );
    let increment = walk
        .find("walked_roots += 1;")
        .expect("each entered root must be counted");
    let first_walk = walk
        .find("run_root(root, per_root_cap, 0)")
        .expect("first-pass walk");
    let rescans = walk.find("plan_root_rescans(").expect("rescan planning");
    let store = walk.find("walked_roots,").expect("SearchRunStats field");
    assert!(increment < first_walk && first_walk < rescans && rescans < store);

    // The status side reads the count through the pure helper; pin the
    // helper body too so it cannot silently switch to `active_roots`.
    let helper = source_region(
        include_str!("search_summary.rs"),
        "fn walked_root_count(stats: SearchRunStats, active_roots: usize) -> usize {",
        "/// Build the incomplete-search part of the result summary.",
    );
    assert!(
        helper.contains("stats.walked_roots"),
        "the status helper must prefer the walked-root counter"
    );

    let status = source_region(
        source,
        "    pub(super) fn apply_search_filter(&mut self, cx: &mut Context<Self>) {",
        "    /// BF05: repair the search snapshot after a successful undo/redo.",
    );
    let folded: String = status.split_whitespace().collect();
    assert!(
        folded.contains(concat!(
            "walked_root_count(self.search.last_stats,",
            "self.search.active_roots.len())"
        )),
        "the completed-search label must use the walked-root helper"
    );
}

// BH17: 3 active roots but only 2 walked -> the label reports 2 箇所,
// never the longer active-root list. Also cover the no-stats fallback.
// BK15/BL07: every fingerprint assignment must use the unfiltered
// `all_entries` set, so changing a search filter cannot look like an
// on-disk change to the watcher / reload lost-update guard. Both the
// direct `&self` form and the `&this` form used inside GPUI async callbacks
// are covered, and the two expected counts are pinned so a new assignment
// cannot silently switch back to the filtered set.
#[test]
fn all_fingerprint_assignments_use_all_entries() {
    let source = include_str!("main.rs");
    let search_source = include_str!("search_controller.rs");
    let undo_source = include_str!("undo_controller.rs");
    let watch_source = include_str!("watch_reconcile.rs");
    let loading_source = include_str!("loading.rs");
    let production = production_text(source);
    for filtered in [
        concat!("fingerprint(&self.", "entries)"),
        concat!("fingerprint(&this.", "entries)"),
    ] {
        assert_eq!(
            production.matches(filtered).count()
                + search_source.matches(filtered).count()
                + undo_source.matches(filtered).count()
                + watch_source.matches(filtered).count()
                + loading_source.matches(filtered).count(),
            0,
            "no production code may fingerprint the filtered entry set: {filtered}"
        );
    }
    assert_eq!(
        production
            .matches(concat!("fingerprint(&self.", "all_entries)"))
            .count()
            + search_source
                .matches(concat!("fingerprint(&self.", "all_entries)"))
                .count()
            + undo_source
                .matches(concat!("fingerprint(&self.", "all_entries)"))
                .count()
            + watch_source
                .matches(concat!("fingerprint(&self.", "all_entries)"))
                .count()
            + loading_source
                .matches(concat!("fingerprint(&self.", "all_entries)"))
                .count(),
        4,
        "all four direct assignments must fingerprint the unfiltered set"
    );
    assert_eq!(
        production
            .matches(concat!("fingerprint(&this.", "all_entries)"))
            .count()
            + search_source
                .matches(concat!("fingerprint(&this.", "all_entries)"))
                .count()
            + undo_source
                .matches(concat!("fingerprint(&this.", "all_entries)"))
                .count()
            + watch_source
                .matches(concat!("fingerprint(&this.", "all_entries)"))
                .count()
            + loading_source
                .matches(concat!("fingerprint(&this.", "all_entries)"))
                .count(),
        3,
        "all three callback assignments must fingerprint the unfiltered set"
    );
    let filter = source_region(
        search_source,
        "    pub(super) fn apply_search_filter(&mut self, cx: &mut Context<Self>) {",
        "    /// BF05: repair the search snapshot after a successful undo/redo.",
    );
    assert!(
        filter.contains("fingerprint(&self.all_entries)"),
        "apply_search_filter must fingerprint the unfiltered entries"
    );
}

// AZ06: a partially failed reconcile must not be reported as a clean
// success; the shared suffix is appended with the skipped-entry count.
#[test]
fn reconcile_partial_failure_keeps_status_when_entries_were_skipped() {
    use super::reconcile_partial_failure_status;
    use crate::strings::{RELOAD_WORD, STATUS_PARTIAL_FAILURE_SUFFIX};
    use std::path::PathBuf;

    assert_eq!(reconcile_partial_failure_status(&[]), "");
    let one = reconcile_partial_failure_status(&[PathBuf::from("/tmp/a")]);
    assert!(one.starts_with(RELOAD_WORD), "{one}");
    assert!(one.contains(STATUS_PARTIAL_FAILURE_SUFFIX), "{one}");
    assert!(one.contains("1 件"), "{one}");
    let two = reconcile_partial_failure_status(&[PathBuf::from("/tmp/a"), PathBuf::from("/tmp/b")]);
    assert!(two.contains("2 件"), "{two}");
    assert_ne!(one, two, "the skipped count must be part of the status");

    let source = include_str!("watch_reconcile.rs");
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(",
        "    pub(super) fn spawn_watch_loop(",
    );
    assert!(
        reconcile.contains("reconcile_partial_failure_status(&failed)"),
        "the reconcile success branch must keep a partial-failure status"
    );
}

// AS02: a watch incremental rewrites `all_entries` without advancing
// `generation`, so the generation guard alone lets a stale reconcile
// snapshot erase the watcher's row. Pin both the capture and the re-check.
#[test]
fn reconcile_snapshot_requires_an_unchanged_listing_revision() {
    use super::listing_revision_is_current;

    assert!(listing_revision_is_current(4, 4));
    assert!(!listing_revision_is_current(5, 4));
    assert!(!listing_revision_is_current(4, 5));

    let source = include_str!("watch_reconcile.rs");
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    assert!(
        reconcile.contains("let listing_revision = self.listing_revision;"),
        "reconcile must capture the listing revision when it dispatches"
    );
    assert!(
        reconcile.contains("listing_revision_is_current(this.listing_revision, listing_revision)"),
        "reconcile must re-check the revision before applying its snapshot"
    );
    // Advancing `generation` on a watch incremental would break the AS17
    // deferred-reload flag, so the watch loop must not do it.
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        !watch.contains("this.generation = "),
        "watch incrementals must not advance generation"
    );
}

// AS17: a deferred reload belongs to the generation that was loading when
// the watch event landed; a later load must not consume a stale flag.
#[test]
fn deferred_reload_is_consumed_only_by_its_own_generation() {
    use super::should_reload_after_load;

    assert!(should_reload_after_load(Some(7), 7));
    assert!(!should_reload_after_load(None, 7));
    assert!(!should_reload_after_load(Some(6), 7));
    assert!(!should_reload_after_load(Some(8), 7));

    let source = include_str!("loading.rs");
    let reload = source_region(
        source,
        "    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_load_error(",
    );
    assert!(
        reload.contains("self.needs_reload_after_load = None;"),
        "bumping generation in reload must drop a stale deferred flag"
    );
    let set_error = source_region(
        source,
        "    pub(super) fn set_load_error(",
        "    pub(super) fn reload_trash(",
    );
    assert!(
        set_error.contains("self.needs_reload_after_load = None;"),
        "error_state_with_fresh_generation also advances generation"
    );
}

// AS03: the error branch writes a status, but it is still a directory
// reconcile result. Without the success branch's view guard, Ctrl+F during
// the read lets RESCAN_FAILED overwrite the Search view's status.
#[test]
fn reconcile_error_branch_uses_the_same_view_guard() {
    let source = include_str!("watch_reconcile.rs");
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    let err = reconcile
        .find("Err(error) => {")
        .expect("reconcile error branch missing");
    let open = err
        + reconcile[err..]
            .find('{')
            .expect("reconcile error branch body missing");
    let err_branch = &reconcile[err..braced_block_end(reconcile, open)];
    assert!(
        err_branch.contains("should_apply_reconcile"),
        "error branch must check the view before writing RESCAN_FAILED"
    );
    assert!(
        err_branch.contains("reconcile_token_matches(&this.reconcile_in_flight")
            && err_branch.contains("this.reconcile_in_flight = None;"),
        "the in-flight token must still be released on the error path"
    );
}

// AU05: Search forbids reconcile/reload, so dropping a Created/Modified
// batch without a stale notice leaves no recovery path at all.
#[test]
fn search_watch_marks_stale_for_any_non_removed_event() {
    use super::search_view_watch_needs_stale;
    use crate::watcher::FsEvent;

    let gone = PathBuf::from("/tmp/gone.txt");
    assert!(!search_view_watch_needs_stale(&[]));
    assert!(!search_view_watch_needs_stale(&[FsEvent::Removed(vec![
        gone.clone()
    ])]));
    assert!(search_view_watch_needs_stale(&[FsEvent::Created(vec![
        gone.clone()
    ])]));
    assert!(search_view_watch_needs_stale(&[FsEvent::Modified(vec![
        gone.clone()
    ])]));
    assert!(search_view_watch_needs_stale(&[FsEvent::Rescan]));
    assert!(search_view_watch_needs_stale(&[FsEvent::Renamed {
        from: None,
        to: Some(gone.clone()),
    }]));
    assert!(search_view_watch_needs_stale(&[
        FsEvent::Removed(vec![gone]),
        FsEvent::Created(vec![PathBuf::from("/tmp/new.txt")]),
    ]));

    let source = include_str!("watch_reconcile.rs");
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        watch.contains("search_view_watch_needs_stale(&batch)"),
        "the Search branch must use the pure predicate"
    );
    assert!(
        watch.contains("reconcile_aware_status(&this.status, summary)"),
        "the stale notice must keep the held RESCAN_FAILED guard"
    );
}

// AZ01: a deleted directory must invalidate cached results below it, not
// only results whose path matches the Removed event exactly.
#[test]
fn removed_path_covers_result_exact_ancestor_and_unrelated() {
    use super::removed_path_covers_result;
    use std::path::Path;

    let cases = [
        // label, removed, result, expected
        ("exact", "/tmp/sub/a.txt", "/tmp/sub/a.txt", true),
        ("ancestor", "/tmp/sub", "/tmp/sub/a.txt", true),
        ("unrelated sibling", "/tmp/sub", "/tmp/other/a.txt", false),
        ("component prefix", "/tmp/sub", "/tmp/sub2/a.txt", false),
        (
            "child cannot cover parent",
            "/tmp/sub/a.txt",
            "/tmp/sub",
            false,
        ),
    ];
    for (label, removed, result, expected) in cases {
        assert_eq!(
            removed_path_covers_result(Path::new(removed), Path::new(result)),
            expected,
            "{label}: removed={removed} result={result}"
        );
    }

    let source = include_str!("watch_reconcile.rs");
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        watch.contains("removed_path_covers_result(path, &entry.path)"),
        "the Search branch must prune descendant results via the pure helper"
    );
}

// AZ02: only a Removed event naming a watched root may invalidate the
// watcher; unrelated removals and other event kinds must not re-arm it.
#[test]
fn removed_hits_watched_matches_only_watched_roots() {
    use super::removed_hits_watched;
    use crate::watcher::FsEvent;

    let cwd = PathBuf::from("/tmp/work");
    let parent = PathBuf::from("/tmp");
    let watched = vec![cwd.clone(), parent.clone()];
    assert!(removed_hits_watched(
        &[FsEvent::Removed(vec![cwd.clone()])],
        &watched
    ));
    assert!(removed_hits_watched(
        &[FsEvent::Removed(vec![parent.clone()])],
        &watched
    ));
    assert!(!removed_hits_watched(&[], &watched));
    assert!(!removed_hits_watched(
        &[FsEvent::Removed(vec![PathBuf::from("/tmp/other")])],
        &watched
    ));
    assert!(!removed_hits_watched(
        &[FsEvent::Modified(vec![cwd.clone()])],
        &watched
    ));

    let source = include_str!("watch_reconcile.rs");
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        watch.contains("this.rearm_watcher_after_removed_root(&batch, cx)"),
        "the watch loop must re-arm on a removed watched root"
    );
}

// AU08: a bool guard survives reload/navigation and blocks later ticks,
// while its late completion can clear a newer read's guard.
#[test]
fn reconcile_guard_is_bound_to_generation_and_cwd() {
    use std::path::Path;

    use super::reconcile_token_matches;

    let token = Some((7u64, PathBuf::from("/one")));
    assert!(reconcile_token_matches(&token, 7, Path::new("/one")));
    // Reload bumps the generation; navigation changes the directory.
    assert!(!reconcile_token_matches(&token, 8, Path::new("/one")));
    assert!(!reconcile_token_matches(&token, 7, Path::new("/two")));
    assert!(!reconcile_token_matches(&None, 7, Path::new("/one")));
    // A wrapped generation must not accidentally match an old token.
    assert!(!reconcile_token_matches(
        &Some((0, PathBuf::from("/one"))),
        u64::MAX,
        Path::new("/one")
    ));

    let loading_source = include_str!("loading.rs");
    let reload = source_region(
        loading_source,
        "    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_load_error(",
    );
    assert!(
        reload.contains("self.reconcile_in_flight = None;"),
        "reload must invalidate the superseded token"
    );
    let tabs_nav_source = include_str!("tabs_nav.rs");
    let set_cwd = source_region(
        tabs_nav_source,
        "    pub(super) fn set_cwd(&mut self, path: PathBuf, cx: &mut Context<Self>) {",
        "    pub(super) fn navigate_to(",
    );
    assert!(
        set_cwd.contains("self.reconcile_in_flight = None;"),
        "navigation must invalidate the previous directory's token"
    );
    let watch_source = include_str!("watch_reconcile.rs");
    let reconcile = source_region(
        watch_source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    assert!(
        reconcile.contains("let token = (generation, self.cwd.clone());"),
        "reconcile must capture the (generation, cwd) token"
    );
    assert_eq!(
        reconcile
            .matches("reconcile_token_matches(&this.reconcile_in_flight, token.0, &token.1)")
            .count(),
        2,
        "both success and error completions must verify the token"
    );
}

// AU09: a watch batch dropped during a self-operation must be recovered
// by exactly one unconditional re-read on the next reconcile.
#[test]
fn suppressed_watch_batch_forces_exactly_one_reapply() {
    use super::should_force_reapply_after_suppressed_watch;

    assert!(should_force_reapply_after_suppressed_watch(
        true, false, false
    ));
    assert!(!should_force_reapply_after_suppressed_watch(
        false, false, false
    ));
    // A fingerprint change or error overlay already forces an apply, so
    // the deferred flag is not needed in those cases.
    assert!(!should_force_reapply_after_suppressed_watch(
        true, true, false
    ));
    assert!(!should_force_reapply_after_suppressed_watch(
        true, false, true
    ));

    let source = include_str!("watch_reconcile.rs");
    let watch = source_region(
        source,
        "    pub(super) fn spawn_watch_loop(",
        "    pub(super) fn spawn_reconcile_loop(",
    );
    assert!(
        watch.contains("this.needs_reapply_after_suppressed_watch = true;"),
        "a dropped batch must set the deferred flag"
    );
    let reconcile = source_region(
        source,
        "    pub(super) fn reconcile(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn spawn_watch_loop(",
    );
    assert!(
        reconcile.contains("this.needs_reapply_after_suppressed_watch = false;"),
        "reconcile must consume the flag once"
    );
    assert!(
        reconcile.contains("} else if forced || (clear_error && !listing_current) {"),
        "a suppressed batch must force a fresh reload without a fingerprint change"
    );
}

// AU20: wrapping must not make an old revision/flag look current again.
#[test]
fn listing_revision_and_deferred_flag_handle_u64_wraparound() {
    use super::{listing_revision_is_current, should_reload_after_load};

    assert!(listing_revision_is_current(0, 0));
    assert!(listing_revision_is_current(u64::MAX, u64::MAX));
    assert!(!listing_revision_is_current(0, u64::MAX));
    assert!(!listing_revision_is_current(u64::MAX, 0));
    assert!(should_reload_after_load(Some(0), 0));
    assert!(should_reload_after_load(Some(u64::MAX), u64::MAX));
    assert!(!should_reload_after_load(Some(0), u64::MAX));
    assert!(!should_reload_after_load(Some(u64::MAX), 0));
    assert!(!should_reload_after_load(None, 0));

    let source = include_str!("loading.rs");
    let bump = source_region(
        source,
        "    pub(super) fn bump_listing_revision(&mut self) {",
        "    pub(super) fn apply_loaded(",
    );
    assert!(
        bump.contains("wrapping_add(1)"),
        "the revision counter must wrap explicitly"
    );
}

// AU20: every `all_entries` write site must stay next to a revision bump,
// otherwise a reconcile dispatched earlier can overwrite it.
#[test]
fn all_entries_mutations_stay_pinned_to_listing_revision_bumps() {
    let loading_source = include_str!("loading.rs");
    let search_source = include_str!("search_controller.rs");
    let undo_source = include_str!("undo_controller.rs");
    let watch_source = include_str!("watch_reconcile.rs");
    let cases: &[(&str, &str, &str, &[&str])] = &[
        (
            loading_source,
            "    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn set_load_error(",
            &["this.all_entries.clear();"],
        ),
        (
            loading_source,
            "    pub(super) fn reload_trash(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn enter_trash(&mut self, cx: &mut Context<Self>) {",
            &[
                "this.all_entries.clear();",
                "self.all_entries = entries.clone();",
            ],
        ),
        (
            loading_source,
            "    pub(super) fn apply_loaded(&mut self, entries: Vec<Entry>, generation: u64) -> bool {",
            "    pub(super) fn rebuild_view(",
            &["self.all_entries = entries;"],
        ),
        (
            watch_source,
            "    pub(super) fn spawn_watch_loop(",
            "    pub(super) fn spawn_reconcile_loop(",
            &[
                ".retain(|entry| !covered.contains(&entry.path));",
                ".retain(|entry| !diff.removed.contains(&entry.path));",
                "this.all_entries.push(entry);",
            ],
        ),
        (
            undo_source,
            "    pub(super) fn trash_paths(",
            "    // ------------------------------------------------------------------- trash",
            &[".retain(|entry| !trashed.contains(&entry.path));"],
        ),
        (
            search_source,
            "    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn apply_search_filter(",
            &["this.all_entries = entries.into_iter().map(|result| result.entry).collect();"],
        ),
        // BG18: the undo/redo Search patch also rewrites `all_entries`.
        (
            search_source,
            "    pub(super) fn refresh_search_after_undo_redo(",
            "    pub(super) fn clear_search(",
            &[
                ".retain(|entry| !removed.contains(&entry.path));",
                "self.all_entries.push(entry);",
            ],
        ),
    ];
    for (src, start, end, writes) in cases {
        let region = source_region(src, start, end);
        assert!(
            region.contains("bump_listing_revision()"),
            "{start} mutates all_entries without bumping the listing revision"
        );
        for write in *writes {
            assert!(
                region.contains(write),
                "{start} lost its mutation site {write:?}"
            );
        }
    }
}

// F6-09: the shared operation sentinel must survive overlapping
// completion handlers and must be observable by every action, not only
// paste/copy (trash, undo, redo, restore and rename share it now).

// F6-18: the properties metadata read now runs on the background executor.
// These tests exercise the exact snapshot function that got moved, so the
// dialog keeps showing the same values after the offload.

pub(crate) fn f618_temp_dir(tag: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "gpui-fe-f6-18-{tag}-{}-{stamp}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// AL01: the search bar and the status-bar messages must share the one
// in-progress label defined in strings.rs; re-spelling the Japanese text
// would silently drift the next time that label changes. The needle is
// assembled from fragments so this test's own source never matches.
#[test]
fn in_progress_label_is_not_inlined_in_main_source() {
    let source = include_str!("main.rs");
    let search_source = include_str!("search_controller.rs");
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

// AX09 + AX19: the failed-write branch keeps the form open and returns;
// `settings_ui = None` only runs on the successful path, where Search is
// re-run only if the list-affecting settings actually changed.
#[test]
fn settings_save_failure_keeps_the_form_open() {
    let source = include_str!("settings_controller.rs");
    let save = source_region(
        source,
        "            SettingsUiAction::Save => {",
        "
}
",
    );
    let failure = save
        .find("if settings_write_needs_rollback(saved) {")
        .expect("rollback guard missing");
    let open = failure
        + save[failure..]
            .find('{')
            .expect("rollback guard body missing");
    let body_end = braced_block_end(save, open);
    let failed_body = &save[open..body_end];
    assert!(
        failed_body.contains("state.error = Some(reason.clone());"),
        "the dialog must show the write-failure reason"
    );
    assert!(
        failed_body.contains("return;"),
        "a failed Save must not close"
    );
    assert!(
        !failed_body.contains("self.close_modal_if(ModalKind::SettingsUi, cx)"),
        "a failed Save must leave the form open for a retry"
    );

    let success_tail = &save[body_end..];
    assert!(success_tail.contains("self.close_modal_if(ModalKind::SettingsUi, cx);"));
    assert!(
        success_tail.contains("settings_change_affects_list(&snapshot, &self.settings)"),
        "Search must only re-run when the list can actually change"
    );
    assert!(success_tail.contains("self.run_search(cx);"));
}

// AZ04: the dialog failure reason is pure, so the concrete save cause wins
// over the generic notice without needing a GPUI context.
// AZ04: a pure helper cannot prove that the two editor dialogs actually use
// it. Guard the close/keep decision in the source so a failed write can no
// longer silently discard the typed command or keymap entry.
#[test]
fn settings_editor_dialogs_keep_open_on_write_failure() {
    let source = include_str!("dialog_controllers.rs");
    for (start, end, set_error, close) in [
        (
            "    pub(super) fn confirm_terminal_command(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn set_terminal_command_error(",
            "self.set_terminal_command_error(&reason, cx);",
            "self.close_modal_if(ModalKind::TerminalCommandEditor, cx);",
        ),
        (
            "    pub(super) fn confirm_keymap(&mut self, cx: &mut Context<Self>) {",
            "    pub(super) fn set_keymap_error(",
            "self.set_keymap_error(&reason, cx);",
            "self.close_modal_if(ModalKind::KeymapEditor, cx);",
        ),
    ] {
        let body = source_region(source, start, end);
        let guard = "if settings_write_needs_rollback(saved) {";
        let at = body
            .find(guard)
            .unwrap_or_else(|| panic!("missing write guard in {start}"));
        let open = at + guard.len() - 1;
        let block_end = braced_block_end(body, open);
        let failure = &body[open..block_end];
        assert!(
            failure.contains(concat!("self", ".rollback_settings(snapshot, cx);")),
            "{start}: the failed preview must still roll back"
        );
        assert!(
            failure.contains(set_error),
            "{start}: the failure reason must reach the dialog"
        );
        assert!(
            failure.contains("return;"),
            "{start}: a failed write must keep the dialog open"
        );
        let after = &body[block_end..];
        assert!(
            after.contains(close),
            "{start}: a successful write must close the dialog"
        );
        assert!(
            !failure.contains(close),
            "{start}: a failed write must not close the dialog"
        );
    }
}

// F04: `save()` reports success without writing for read-only / ephemeral
// sessions. Every write path must then show the read-only notice instead of
// its success caption, just as the settings overlay already did.
// V06: when a real write failed, `settings_write_status` must prefer the
// concrete reason recorded by `save_with_reason` over the caller's success
// caption and over the generic failure notice.
// W08: 読み取り専用の理由が settings.load_error に残っているのに表示が
// 「設定を読み取り専用で開きました」だけだと、なぜ書けないのか分からない。
// 起動時（V01）と同じ書式で理由と回復導線を併記する。
// I02: callers that never invoked `save()` have nothing to skip. Their own
// rejection caption must survive even in a read-only / ephemeral session,
// otherwise the concrete reason ("ラベルは設定されていません", the max-search
// cap, …) is lost behind the generic read-only notice.
// K02: an unbind that removes no override changes nothing, so it must not
// reach `save()`. Its own "nothing to unbind" caption has to survive even
// in a read-only session instead of becoming STATUS_SETTINGS_READ_ONLY.
// AX10: the pure `next_*` helpers and `next_theme_choice` must all follow
// the value lists actually rendered by the settings card. The source guard
// fails if the UI arrays are reordered without updating the helpers.
#[test]
fn settings_next_helpers_match_the_rendered_option_order() {
    let source = include_str!("dialogs.rs");
    let card = source_region(
        source,
        "        let theme_options = [",
        "        let content = render_settings_content::<Explorer>(",
    );

    let theme = ["dark", "light", "system"];
    let view = ["details", "icons"];
    let sort = ["name", "kind", "size", "modified"];
    for options in [theme.as_slice(), view.as_slice(), sort.as_slice()] {
        let mut previous = None;
        for value in options {
            let at = card
                .find(&format!("\"{value}\""))
                .unwrap_or_else(|| panic!("rendered options lost {value:?}"));
            assert!(
                previous.is_none_or(|before| at > before),
                "option {value:?} is out of order"
            );
            previous = Some(at);
        }
    }

    for (index, value) in theme.iter().enumerate() {
        assert_eq!(
            crate::settings_ui::settings_theme_next(value),
            theme[(index + 1) % theme.len()]
        );
    }
    for (index, value) in view.iter().enumerate() {
        assert_eq!(
            crate::settings_ui::settings_view_next(value),
            view[(index + 1) % view.len()]
        );
    }
    for (index, value) in sort.iter().enumerate() {
        assert_eq!(settings_sort_next(value), sort[(index + 1) % sort.len()]);
    }
    // The enum helper and the UI string helper must agree on the same step.
    for choice in [
        crate::settings::ThemeChoice::Dark,
        crate::settings::ThemeChoice::Light,
        crate::settings::ThemeChoice::System,
    ] {
        let serialized = serde_json::to_string(&choice).unwrap();
        let current = serialized.trim_matches('"');
        let next = serde_json::to_string(&crate::settings::next_theme_choice(choice)).unwrap();
        assert_eq!(
            crate::settings_ui::settings_theme_next(current),
            next.trim_matches('"')
        );
    }
}

// D13: every preview-then-write path must discard its in-memory changes
// exactly when the disk write fails; a successful (or skipped) write keeps
// the preview for the current session.
// AW11: the backup notice must remain inspectable after the startup status
// line has been replaced by a later user action.
#[test]
fn settings_reset_notice_is_exposed_to_the_settings_dialog() {
    assert_eq!(settings_reset_status(&Settings::default()), None);
    let empty = Settings {
        settings_reset_notice: Some(String::new()),
        ..Settings::default()
    };
    assert_eq!(settings_reset_status(&empty), None);
    let notice = format!("{STATUS_SETTINGS_RESET_PREFIX}: /tmp/settings.bak");
    let backed_up = Settings {
        settings_reset_notice: Some(notice.clone()),
        ..Settings::default()
    };
    assert_eq!(
        settings_reset_status(&backed_up).as_deref(),
        Some(notice.as_str())
    );
    let source = include_str!("dialogs.rs");
    assert_eq!(
        source
            .matches(concat!("settings_reset_status(&self", ".settings)"))
            .count(),
        1,
        "the settings dialog must render the persistent backup notice"
    );
}

// AW02: the rollback must not replace the failure reason recorded by the
// failed save. Exercise the same helper the rollback path calls, then feed
// the restored settings through the status function used by every caller.
#[test]
fn rollback_settings_carries_the_live_save_error_cell() {
    let source = include_str!("main.rs");
    // Build the needle from fragments so this test's own source does not
    // contribute a second match (same convention as the guards below).
    let guard = concat!(
        "settings_restoring_preview_fields(",
        "&snapshot, &self.settings)"
    );
    // BH13/R2-BJ07: `rollback_settings` carries the live Cells (and the
    // live fingerprint) through `settings_restoring_preview_fields`, which
    // restores only previewed fields. `save_settings` now re-reads the disk
    // snapshot instead of cloning the already-previewed live value.
    let guards = production_text(source).matches(guard).count()
        + include_str!("actions_controller.rs").matches(guard).count();
    assert!(
        guards >= 1,
        "rollback_settings must preserve the failure reason: {guards}"
    );
    let save_settings_body = source_region(
        include_str!("tabs_nav.rs"),
        "    pub(super) fn save_settings(&mut self) -> bool {",
        "    /// Load a tab's directory/history",
    );
    let disk_restore = concat!(
        "settings_reconciled_after_save(",
        "Settings::load(), &self.settings)"
    );
    assert!(
        save_settings_body.contains(disk_restore),
        "save_settings must restore the re-read disk snapshot on failure"
    );
    assert!(
        save_settings_body.contains("self.keymap = KeyMap::from_settings"),
        "the restored keymap must match the restored settings"
    );

    // R2/BG01: a stale snapshot flips `changed_on_disk` on the LIVE value.
    // The rollback must carry that Cell too, otherwise the specific notice
    // degrades to the generic save-failure message on all seven paths.
    let snapshot = Settings::default();
    let live = Settings {
        view: ViewLayout::Icons,
        ..Settings::default()
    };
    live.changed_on_disk.set(true);
    let restored = settings_with_live_save_error(snapshot, &live);
    assert!(restored.changed_on_disk.get());
    assert_eq!(
        restored.view,
        ViewLayout::Details,
        "snapshot fields must still win"
    );
    let status = settings_write_status(&restored, false, true, "成功".to_string());
    assert_eq!(
        status,
        super::STATUS_SETTINGS_SAVE_CHANGED_ON_DISK,
        "one rollback path must keep the ChangedOnDisk notice: {status}"
    );
}

// R2/BJ06/BJ07: the refused-save re-read must not become a new lost-update
// baseline, and the seven rollback paths must not revive the stale
// pre-preview snapshot (which would undo the disk sync from BI02/BH13).
#[test]
fn refused_save_reconcile_and_rollback_keep_live_only_state() {
    let source = include_str!("main.rs");

    // The shared helper must carry the live fingerprint, not the fresh one
    // a re-read `Settings::load()` supplies — otherwise a later save passes
    // the conflict check and silently overwrites another instance (BJ06).
    // BK05/BL03: `guard_region` returns the raw source slice, comments
    // included, so a commented-out carry-over line used to satisfy this
    // oracle. Strip `//` and `/* */` comments before the `contains` check so
    // it only reports real production code.
    let settings_status_source = include_str!("settings_status.rs");
    let helper_start = settings_status_source
        .find("fn settings_with_live_save_error(")
        .expect("missing settings_with_live_save_error in settings_status.rs");
    let helper_end = settings_status_source[helper_start..]
        .find("/// BH13: restore the in-memory settings")
        .expect("missing BH13 marker in settings_status.rs");
    let helper = without_comments(&settings_status_source[helper_start..helper_start + helper_end]);
    let carry_over = concat!(
        "snapshot.load_fingerprint = ",
        "live.load_fingerprint.clone();"
    );
    assert!(
        helper.contains(carry_over),
        "the live fingerprint must survive reconcile and rollback"
    );

    // The rollback region restores only previewed fields and never writes
    // the snapshot's fingerprint back over the reloaded one (BJ07).
    let actions_source = include_str!("actions_controller.rs");
    let rollback = source_region(
        actions_source,
        "    pub(super) fn rollback_settings(&mut self, snapshot: Settings, cx: &mut Context<Self>) {",
        "    /// Re-resolve the preference when the OS switches",
    );
    assert!(
        rollback.contains("settings_restoring_preview_fields(&snapshot, &self.settings)"),
        "rollback must restore only the previewed fields"
    );
    assert!(
        !rollback.contains("settings_with_live_save_error(snapshot"),
        "rollback must not restore the whole stale snapshot"
    );
    assert!(
        !rollback.contains("load_fingerprint ="),
        "rollback must never overwrite the reloaded fingerprint"
    );

    // BK01: the search-completion path must restore only `recent_searches`.
    // A whole-snapshot restore there would rewind the BH13/BJ07 disk sync
    // performed by the refused `save_settings`. Detect every production
    // whole-snapshot restore, not just this single call site.
    let search_source = include_str!("search_controller.rs");
    let run_search = source_region(
        search_source,
        "    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn apply_search_filter(",
    );
    let recent_restore = concat!(
        "settings_restoring_recent_search(",
        "&snapshot, &this.settings)"
    );
    assert!(
        run_search.contains(recent_restore),
        "search completion must restore only recent_searches"
    );
    let whole_snapshot = concat!("settings_with_live_save_error(", "snapshot,");
    assert_eq!(
        production_text(source).matches(whole_snapshot).count()
            + search_source.matches(whole_snapshot).count(),
        0,
        "no production path may restore the whole pre-preview snapshot"
    );

    // Pure behavior: disk-synced fields come from `live`, preview fields
    // from `snapshot`, failure Cells from `live`.
    let search = |name: &str| SavedSearch::new(name, "name:rs").expect("valid saved search");
    let live = Settings {
        bookmarks: vec![PathBuf::from("/disk/bookmark")],
        saved_searches: vec![search("disk-search")],
        last_dir: Some(PathBuf::from("/disk/last")),
        show_hidden: false,
        view: ViewLayout::Details,
        ..Settings::default()
    };
    let snapshot = Settings {
        bookmarks: vec![PathBuf::from("/stale/bookmark")],
        saved_searches: vec![search("stale-search")],
        last_dir: Some(PathBuf::from("/stale/last")),
        show_hidden: true,
        view: ViewLayout::Icons,
        ..live.clone()
    };
    live.changed_on_disk.set(true);
    live.last_save_error.set(Some(SettingsSaveError::Io));

    let restored = settings_restoring_preview_fields(&snapshot, &live);
    assert_eq!(
        restored.bookmarks, live.bookmarks,
        "the disk-synced bookmarks must survive rollback"
    );
    assert_eq!(restored.saved_searches, live.saved_searches);
    assert_eq!(restored.last_dir, live.last_dir);
    assert_eq!(
        restored.show_hidden, snapshot.show_hidden,
        "the previewed flag must revert"
    );
    assert_eq!(
        restored.view, snapshot.view,
        "the previewed view must revert"
    );
    assert!(restored.changed_on_disk.get());
    assert_eq!(restored.last_save_error.get(), Some(SettingsSaveError::Io));

    // BK01 pure behavior: only `recent_searches` comes from the snapshot;
    // the disk-synced fields and the live-only Cells stay from `live`.
    let live = Settings {
        bookmarks: vec![PathBuf::from("/disk/bookmark")],
        recent_searches: vec!["disk-query".to_string()],
        ..Settings::default()
    };
    let snapshot = Settings {
        bookmarks: vec![PathBuf::from("/stale/bookmark")],
        recent_searches: vec!["pre-search-query".to_string()],
        ..live.clone()
    };
    live.changed_on_disk.set(true);
    live.last_save_error.set(Some(SettingsSaveError::Io));
    let restored = settings_restoring_recent_search(&snapshot, &live);
    assert_eq!(restored.recent_searches, snapshot.recent_searches);
    assert_eq!(
        restored.bookmarks, live.bookmarks,
        "a search rollback must not rewind disk-synced bookmarks"
    );
    assert!(restored.changed_on_disk.get());
    assert_eq!(restored.last_save_error.get(), Some(SettingsSaveError::Io));
}

// R2/BJ05: a refused save re-reads the disk settings without a GPUI
// `Context`, so the derived theme state must be re-applied on the next
// render. Both halves of that hand-off are pinned here.
#[test]
fn refused_save_defers_theme_resync_to_render() {
    let source = include_str!("main.rs");
    let tabs_nav_source = include_str!("tabs_nav.rs");
    unique_source_marker(
        tabs_nav_source,
        "    pub(super) fn save_settings(&mut self) -> bool {",
    );
    unique_source_marker(tabs_nav_source, "    /// Load a tab's directory/history");
    let save_settings_body = source_region(
        tabs_nav_source,
        "    pub(super) fn save_settings(&mut self) -> bool {",
        "    /// Load a tab's directory/history",
    );
    assert!(
        save_settings_body.contains("self.theme_resync_pending = true;"),
        "a reloaded theme must request a derived-state resync"
    );
    // BK13/BK06: the literal alone is a weak oracle — it stays true even if
    // the decision regresses to palette-only. Require the call through the
    // pure helper that also compares the live/reloaded `theme_choice`.
    assert!(
        save_settings_body
            .contains("settings_theme_resync_needed(&live_palette, live_choice, &self.settings)"),
        "save_settings must decide the resync through the pure theme helper"
    );
    let render = guard_region(
        source,
        "    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {",
        "        let tab_bar = self.tab_bar(cx);",
    );
    assert!(
        render.contains("self.apply_pending_theme_resync(cx);"),
        "render must consume the pending theme resync"
    );
    let apply = source_region(
        include_str!("actions_controller.rs"),
        "    pub(super) fn apply_pending_theme_resync(",
        "    /// Single entry point for a persisted theme",
    );
    // BL01: a reloaded `System` theme is only a stale snapshot. The resync
    // must re-resolve it against the live window appearance before handing
    // it to the shared application path, or the palette drifts from GPUI's
    // `sync_system_appearance` result. The negative check runs on
    // comment-stripped text so a doc comment cannot satisfy it.
    let apply_code = without_comments(apply);
    assert!(
        apply_code.contains("resolve_theme(ThemeChoice::System, cx.window_appearance().into())"),
        "the resync must re-resolve System against the live window appearance"
    );
    assert!(
        !apply_code.contains("self.apply_theme_mode(self.settings.theme,"),
        "the resync must not pass the reloaded theme through unchanged"
    );
    assert!(
        apply_code.contains("self.apply_theme_mode(mode, follow_system, cx);"),
        "the resync must reuse the single theme application path"
    );
}

// BK06/BK13/BL14: any flip between System and an explicit choice at the
// same resolved mode must still request a resync: the palette cannot see
// that GPUI switched between pinned `Theme::change` and
// `Theme::sync_system_appearance`. Both the Dark and Light sides are
// covered, and Light <-> Dark is explicitly pinned as *not* a resync — the
// helper compares against System only, not against the whole choice.
// BH13: the bookmark / saved-search / navigation previews have no caller-
// side snapshot, so the refused-write path must restore the values that
// are actually on disk. Assert the fields themselves — a late
// `self.settings.clone()` snapshot restores the preview and fails here.
#[test]
fn cancelling_an_operation_closes_the_keymap_and_settings_dialogs() {
    // AW09: Escape that cancels a running op must not leave either modal
    // dialog open (their "is_open" state is the Option taken here).
    let source = include_str!("actions_controller.rs");
    let body = source_region(
        source,
        "    pub(super) fn cancel_op(",
        "    /// Paste the internal clipboard",
    );
    for close in [
        "self.close_modal_if(ModalKind::KeymapEditor, cx)",
        "self.close_modal_if(ModalKind::SettingsUi, cx)",
    ] {
        assert!(body.contains(close), "cancel_op must run {close}: {body}");
    }
    assert!(
        body.contains("self.focus_list_on_next_render = true;"),
        "closing a dialog must restore list focus: {body}"
    );
}

// H06: the pure decision helper above cannot prove that a call site exists.
// Check the source itself so a newly added or regressed write path cannot
// silently omit rollback (the `main.rs` include is compiled into the test).
// The seven preview-then-write paths are: settings overlay Save, terminal
// command dialog, keymap dialog, toggle_theme, set_sort, toggle_hidden and
// set_view. Build the needle from fragments so this test's own source does
// not contribute a match.
#[test]
fn rollback_is_called_by_all_seven_preview_then_write_paths() {
    let source = include_str!("main.rs");
    let dialog_controllers_source = include_str!("dialog_controllers.rs");
    let actions_source = include_str!("actions_controller.rs");
    let tabs_nav_source = include_str!("tabs_nav.rs");
    let settings_source = include_str!("settings_controller.rs");
    let needle = concat!("self", ".rollback_settings(");
    let rollback_call = concat!("self", ".rollback_settings(snapshot, cx);");
    // Count only production sites: a test may quote the call as a literal
    // (e.g. to assert a failure branch still rolls back), which would
    // otherwise inflate the count without adding a write path.
    let production = production_text(source);
    let call_sites = production.matches(needle).count()
        + dialog_controllers_source.matches(needle).count()
        + actions_source.matches(needle).count()
        + tabs_nav_source.matches(needle).count()
        + settings_source.matches(needle).count();
    // BA17: the exact count is a maintenance trap (a legitimate helper
    // extraction changes it). The per-region structural checks below are
    // the real contract; keep only a floor here.
    assert!(
        call_sites >= 7,
        "each preview-then-write path must call rollback_settings"
    );
    // AX12: a bare call count cannot tell a guarded failure branch from an
    // unconditional call, nor detect a success branch that no longer
    // refreshes the view or publishes a status. Inspect each region.
    let guard = "if settings_write_needs_rollback(saved)";
    let check = |src: &str, start: &str, end: &str, success: &str, refresh: Option<&str>| {
        let region = source_region(src, start, end);
        let write = region
            .find("self.save_settings()")
            .unwrap_or_else(|| panic!("missing save in {start}"));
        let guard_at = region
            .find(guard)
            .unwrap_or_else(|| panic!("missing write guard in {start}"));
        let rollback = region
            .find(needle)
            .unwrap_or_else(|| panic!("missing rollback in {start}"));
        assert!(
            write < guard_at && guard_at < rollback,
            "{start}: save -> guarded rollback order"
        );
        let open = guard_at + guard.len();
        let brace = region[open..]
            .find('{')
            .map(|offset| open + offset)
            .expect("guard opening brace");
        let block_end = braced_block_end(region, brace);
        let failure_branch = &region[brace..block_end];
        assert!(
            failure_branch.contains(rollback_call),
            "{start}: failure branch must roll back: {failure_branch}"
        );
        let success_branch = &region[block_end..];
        assert!(
            success_branch.contains(success),
            "{start}: success branch must run {success}"
        );
        if let Some(refresh) = refresh {
            assert!(
                success_branch.contains(refresh),
                "{start}: success branch must refresh {refresh}"
            );
        }
    };
    check(
        tabs_nav_source,
        "    pub(super) fn set_view(&mut self, mode: ViewLayout, cx: &mut Context<Self>) {",
        "    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {",
        "self.status = set_view_status(",
        None,
    );
    check(
        dialog_controllers_source,
        "    pub(super) fn confirm_terminal_command(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_terminal_command_error(",
        "self.status = settings_write_status(",
        None,
    );
    check(
        dialog_controllers_source,
        "    pub(super) fn confirm_keymap(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_keymap_error(",
        "self.status = settings_write_status(",
        None,
    );
    check(
        actions_source,
        "    pub(super) fn toggle_hidden(&mut self, cx: &mut Context<Self>) {",
        "    /// Apply an already-resolved mode to the component theme, the legacy",
        "self.status = settings_write_status(",
        Some("self.rebuild_view(keep)"),
    );
    check(
        actions_source,
        "    pub(super) fn toggle_theme(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {",
        "self.status = settings_write_status(",
        None,
    );
    check(
        actions_source,
        "    pub(super) fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {",
        "    pub(super) fn new_folder(&mut self, cx: &mut Context<Self>) {",
        "self.status = settings_write_status(",
        Some("self.apply_search_filter(cx)"),
    );
    check(
        settings_source,
        "                // Persist before refreshing the list: on failure the rollback",
        "
}
",
        "self.status = settings_write_status(&self.settings, saved, true, success);",
        None,
    );
}

// H05/H14/H15: set_view used to ignore the write result entirely, so a
// read-only / ephemeral session showed no notice at all. Exercise the pure
// helper the handler now uses for both skipped and failed writes.
// F6-49: the personalization wiring uses these pure helpers plus the real
// Settings API from the panels, so the whole path is covered headlessly.

// AZ07: a pure helper cannot prove the blocking path actually uses it.
// Guard the wiring so a single-id shortcut cannot reintroduce the
// all-or-nothing restore that swallowed per-id results.
#[test]
fn trash_restore_uses_per_id_occupancy_fold() {
    let source = include_str!("trash_ops.rs");
    let r_start = source
        .find("fn restore_trash_ids(")
        .expect("missing restore_trash_ids in trash_ops.rs");
    let region = &source[r_start..];
    assert!(
        region.contains("STATUS_TRASH_RESTORE_OCCUPIED"),
        "the occupancy reason must be shared with strings.rs"
    );
    let s_start = region
        .find("if let [entry] = entries {")
        .expect("missing single-id branch");
    let s_end = region[s_start..]
        .find("let mut occupied:")
        .expect("missing multi-id occupied vec");
    let single = &region[s_start..s_start + s_end];
    assert!(
        single.contains("trash_view::restore_by_id("),
        "the single-id branch keeps the id-addressed adapter exercised"
    );
    let multi = &region[s_start + s_end..];
    assert!(
        !multi.contains("trash_view::restore_by_id("),
        "a batch must not fold a partial restore into one Err"
    );
    assert!(multi.contains("path_present(&original)"));
    assert!(multi.contains("restore_outcome_with_occupied_paths("));
    assert!(multi.contains("partition_restore_outcome(&missing, &attempts)"));
}

#[test]
fn trash_undo_wiring_splits_actions_and_drops_the_all_or_nothing_restore() {
    let source = include_str!("undo_controller.rs");
    let undo = source_region(
        source,
        "    pub(super) fn undo_last(&mut self, cx: &mut Context<Self>) {",
        "    /// Redo the most recently undone operation (Ctrl+Shift+Z).",
    );
    for marker in [
        "split_undo_trash_items(&items, &outcome)",
        "push_redo(UndoAction::Trash { items: restored })",
        "push_undo(UndoAction::Trash { items: pending })",
        "trash_undo_outcome_status(label, &outcome)",
    ] {
        assert!(undo.contains(marker), "trash undo must use {marker}");
    }
    assert!(
        !undo.contains("trash_view::restore_by_id(&items)"),
        "undo must not fold a partial restore into one Err"
    );
}

#[test]
fn redo_trash_requires_recorded_id_confirmation_from_trash_listing() {
    use gfe_core::trash_view::redo_trash_targets;

    let recorded = vec![
        (
            PathBuf::from("/tmp/restored.txt"),
            OsString::from("id-restored"),
        ),
        (
            PathBuf::from("/tmp/still-trashed.txt"),
            OsString::from("id-kept"),
        ),
    ];
    let in_trash = gfe_core::trash_view::TrashItem {
        id: OsString::from("id-kept"),
        name: OsString::from("still-trashed.txt"),
        original_parent: PathBuf::from("/tmp"),
        time_deleted: 100,
    };
    assert_eq!(
        redo_trash_targets(&recorded, std::slice::from_ref(&in_trash)),
        vec![PathBuf::from("/tmp/restored.txt")],
        "an id still in the trash was never restored; its path may be foreign"
    );

    // The platform listing converts field-for-field, keeping ids exact.
    let platform = trash_view::TrashItem {
        id: OsString::from("id-kept"),
        name: OsString::from("still-trashed.txt"),
        original_parent: PathBuf::from("/tmp"),
        time_deleted: 100,
    };
    assert_eq!(core_trash_items(&[platform])[0].id, in_trash.id);

    let source = include_str!("undo_controller.rs");
    let redo = source_region(
        source,
        "    pub(super) fn redo_last(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn trash_selected(",
    );
    for marker in [
        "redo_trash_targets(&items, &core_items)",
        "STATUS_REDO_NO_TARGET",
    ] {
        assert!(redo.contains(marker), "trash redo must use {marker}");
    }
    assert!(
        !redo.contains("filter(|path| path.exists() || path.is_symlink())"),
        "redo must not rely on path existence alone"
    );
}

#[test]
fn redo_trash_empty_recording_stays_in_the_redo_queue() {
    // AX01: ゴミ箱一覧の失敗で recorded が空になると、空の undo を記録した
    // 場合に undo しても restored=0 でスタックへ戻り続ける。空のときは
    // undo へ移さず redo キューへ残す判定を固定する。
    assert!(!redo_trash_should_record_undo(&[]));
    let recorded = vec![(PathBuf::from("/tmp/a.txt"), OsString::from("id-a"))];
    assert!(redo_trash_should_record_undo(&recorded));

    use crate::undo::UndoAction;
    let stuck = UndoAction::Trash { items: Vec::new() };
    assert_eq!(stuck.len(), 0, "an empty trash undo can never restore");
    let real = UndoAction::Trash {
        items: recorded.clone(),
    };
    assert_eq!(real.len(), 1);

    let source = include_str!("undo_controller.rs");
    let redo = source_region(
        source,
        "    pub(super) fn redo_last(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn trash_selected(",
    );
    assert!(
        redo.contains("redo_trash_should_record_undo(&recorded)"),
        "redo completion must guard the recorded ids before push_undo"
    );
    let normal = source_region(
        source,
        "    pub(super) fn trash_paths(",
        "    // ------------------------------------------------------------------- trash",
    );
    assert!(
        normal.contains("if !recorded.is_empty()"),
        "the normal trash path keeps the same empty-recording guard"
    );
}

#[test]
fn redo_trash_failed_status_keeps_the_os_reason() {
    // AX05: 全件失敗分岐も他3経路と同じく {STATUS_REDO_FAILED}: {reason} を
    // 返し、OS 理由を落とさない。
    assert_eq!(
        redo_trash_failed_status(&[]),
        STATUS_REDO_FAILED.to_string()
    );
    let failures = vec![(PathBuf::from("/tmp/a.txt"), "permission denied".to_string())];
    let status = redo_trash_failed_status(&failures);
    assert_eq!(status, format!("{STATUS_REDO_FAILED}: permission denied"));
    assert_eq!(status_color(&status), C_RED, "{status}");
    let source = include_str!("undo_controller.rs");
    let redo = source_region(
        source,
        "    pub(super) fn redo_last(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn trash_selected(",
    );
    assert!(
        redo.contains("this.status = redo_trash_failed_status(&failures);"),
        "the all-failed redo branch must use the reason-preserving helper"
    );
}

#[test]
fn redo_rename_preflight_refuses_missing_and_occupied_targets() {
    // AX06: undo と同じく redo も、元が無い／先が既に存在する場合は
    // 実行前に拒否し、redo エントリをキューへ戻す。
    let missing = redo_missing_status(std::path::Path::new("/tmp/current"));
    assert_eq!(
        missing,
        format!("{STATUS_REDO_FAILED}: /tmp/current{STATUS_UNDO_MISSING_SUFFIX}")
    );
    assert_eq!(status_color(&missing), C_RED, "{missing}");
    let exists = redo_exists_status(std::path::Path::new("/tmp/target"));
    assert_eq!(
        exists,
        format!("{STATUS_REDO_FAILED}: /tmp/target{STATUS_UNDO_EXISTS_SUFFIX}")
    );
    assert_eq!(status_color(&exists), C_RED, "{exists}");
    let source = include_str!("undo_controller.rs");
    let redo = source_region(
        source,
        "    pub(super) fn redo_last(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn trash_selected(",
    );
    for marker in [
        "if !path_present(&current)",
        "redo_missing_status(&current)",
        "if path_present(&to)",
        "redo_exists_status(&to)",
    ] {
        assert!(redo.contains(marker), "rename redo must check {marker}");
    }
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
fn undo_action_detail_covers_all_four_branches() {
    // U09: Rename（file_name あり／なし）と Trash（単件／複数件）を網羅する。
    let rename = UndoAction::Rename {
        from: PathBuf::from("/tmp/old/old.txt"),
        to: PathBuf::from("/tmp/new/new.txt"),
    };
    assert_eq!(Explorer::undo_action_detail(&rename), "old.txt → new.txt");

    // file_name() が無い側は display_path() にフォールバックする。
    let rename_from_root = UndoAction::Rename {
        from: PathBuf::from("/"),
        to: PathBuf::from("/tmp/new.txt"),
    };
    assert_eq!(
        Explorer::undo_action_detail(&rename_from_root),
        "/ → new.txt"
    );

    let rename_to_root = UndoAction::Rename {
        from: PathBuf::from("/tmp/old.txt"),
        to: PathBuf::from("/"),
    };
    assert_eq!(Explorer::undo_action_detail(&rename_to_root), "old.txt → /");

    let trash_single = UndoAction::Trash {
        items: vec![(PathBuf::from("/tmp/a.txt"), OsString::from("id-a"))],
    };
    assert_eq!(Explorer::undo_action_detail(&trash_single), "/tmp/a.txt");

    let trash_multiple = UndoAction::Trash {
        items: vec![
            (PathBuf::from("/tmp/a.txt"), OsString::from("id-a")),
            (PathBuf::from("/tmp/b.txt"), OsString::from("id-b")),
        ],
    };
    assert_eq!(Explorer::undo_action_detail(&trash_multiple), "2 件");
}

#[test]
fn undo_history_dialog_exposes_keyboard_and_pointer_undo() {
    // AW25: rows stay read-only, but undo must be reachable from the dialog
    // both through a button and through the configured Undo chord.
    assert_eq!(crate::strings::HISTORY_UNDO_BUTTON_LABEL, "元に戻す");
    let source = include_str!("shortcuts.rs");
    let dialogs_source = include_str!("dialogs.rs");
    let dialog = source_region(
        dialogs_source,
        "    pub(super) fn undo_history_dialog(",
        "    pub(super) fn preview_dialog(",
    );
    assert!(
        dialog.contains("Button::new(\"undo-history-undo\")"),
        "history dialog must expose a dedicated undo button"
    );
    assert!(
        dialog.contains("crate::strings::HISTORY_UNDO_BUTTON_LABEL"),
        "undo button must use the shared wording"
    );
    assert!(
        dialog.contains(".on_click(undo)") && dialog.contains("this.undo_last(cx)"),
        "undo button must be wired to the undo application"
    );
    // AX07: redo entries are listed, so they need a symmetric execution
    // path through both the button and the configured Redo chord.
    assert_eq!(crate::strings::HISTORY_REDO_BUTTON_LABEL, "やり直す");
    assert!(
        dialog.contains("Button::new(\"undo-history-redo\")")
            && dialog.contains("crate::strings::HISTORY_REDO_BUTTON_LABEL")
            && dialog.contains(".on_click(redo)")
            && dialog.contains("this.redo_last(cx)"),
        "history dialog must expose a wired redo button"
    );
    let keys = source_region(
        source,
        "                ModalKind::UndoHistory => {",
        "                ModalKind::Preview => {",
    );
    assert!(
        keys.contains("KeyAction::Undo") && keys.contains("self.undo_last(cx)"),
        "Ctrl+Z inside the dialog must undo and dismiss it"
    );
    assert!(
        keys.contains("KeyAction::Redo") && keys.contains("self.redo_last(cx)"),
        "Ctrl+Shift+Z inside the dialog must redo and dismiss it"
    );
}

#[test]
fn undo_history_escape_cancels_the_running_operation_first() {
    // AX18: 二段階 Esc（Search と同じ）。操作実行中は先にキャンセルし、
    // 次の Esc で履歴オーバーレイを閉じる。
    let source = include_str!("shortcuts.rs");
    let keys = source_region(
        source,
        "                ModalKind::UndoHistory => {",
        "                ModalKind::Preview => {",
    );
    let escape = keys.find("if key == \"escape\"").expect("escape guard");
    let cancel = keys.find("self.cancel_op(cx)").expect("op cancel");
    let close = keys
        .find("self.close_modal_if(ModalKind::UndoHistory, cx);")
        .expect("overlay dismiss");
    assert!(cancel < close, "cancel must be checked before dismissal");
    assert!(
        keys[escape..cancel].contains("self.op_cancel.is_some()"),
        "first Escape must only cancel when an operation is running"
    );
}

#[test]
fn undo_history_toggle_chord_closes_the_dialog() {
    // BC07: the footer promises Ctrl+Shift+U / Esc as dismiss keys, but
    // the toggle action used to fall through `_ => {}` inside the modal
    // guard, making the advertised chord unreachable while open.
    let keymap = KeyMap::default_keymap();
    let toggle = keymap.resolve("u", true, true, false);
    assert_eq!(toggle, KeyAction::ToggleUndoHistory);
    assert!(
        undo_history_key_closes(toggle),
        "Ctrl+Shift+U must dismiss the dialog"
    );
    assert!(undo_history_key_closes(KeyAction::Undo));
    assert!(undo_history_key_closes(KeyAction::Redo));
    for inert in [
        KeyAction::None,
        KeyAction::ToggleHidden,
        KeyAction::Reload,
        KeyAction::FocusSearchName,
    ] {
        assert!(!undo_history_key_closes(inert), "{inert:?} must not close");
    }

    let source = include_str!("shortcuts.rs");
    let guard = source_region(
        source,
        "                ModalKind::UndoHistory => {",
        "                ModalKind::Preview => {",
    );
    assert!(
        guard.contains("undo_history_key_closes(action)"),
        "the dialog guard must dispatch through the pure close helper"
    );
    let routing_source = include_str!("view_routing.rs");
    let h_start = routing_source
        .find("fn undo_history_key_closes(action: KeyAction) -> bool {")
        .expect("missing undo_history_key_closes in view_routing.rs");
    let h_end = routing_source[h_start..]
        .find("/// Search-view early route for")
        .expect("missing helper end marker in view_routing.rs");
    let helper = &routing_source[h_start..h_start + h_end];
    assert!(
        helper.contains("KeyAction::ToggleUndoHistory"),
        "the toggle action itself must be registered as a close action"
    );
    assert!(
        crate::strings::HISTORY_DIALOG_FOOTER_HINT.contains("Ctrl+Shift+U"),
        "the advertised dismiss chord must match the keymap"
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

    let source = include_str!("shortcuts.rs");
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
fn undo_last_pops_and_records_redo_without_reapplying() {
    // AW05: `undo_last` must consume the newest entry and move it to redo on
    // success; a failed/cancelled attempt pushes it back onto undo instead.
    use crate::undo::{UndoStack, MAX_UNDO};
    let mut stack = UndoStack::new();
    for index in 0..(MAX_UNDO + 2) {
        stack.push(UndoAction::Rename {
            from: PathBuf::from(format!("/old-{index}")),
            to: PathBuf::from(format!("/new-{index}")),
        });
    }
    assert_eq!(stack.undo_len(), MAX_UNDO, "undo must respect its cap");
    let newest = stack.pop_undo().expect("latest undo entry");
    assert_eq!(
        newest,
        UndoAction::Rename {
            from: PathBuf::from(format!("/old-{}", MAX_UNDO + 1)),
            to: PathBuf::from(format!("/new-{}", MAX_UNDO + 1)),
        }
    );
    stack.push_redo(newest.clone());
    assert_eq!(stack.undo_len(), MAX_UNDO - 1);
    assert_eq!(stack.redo_len(), 1);
    stack.push_redo(newest.clone());
    assert_eq!(stack.redo_len(), 2);
    assert_eq!(stack.pop_redo(), Some(newest));

    let source = include_str!("undo_controller.rs");
    let undo = source_region(
        source,
        "    pub(super) fn undo_last(&mut self, cx: &mut Context<Self>) {",
        "    /// Redo the most recently undone operation (Ctrl+Shift+Z).",
    );
    assert!(
        undo.contains("self.undo.pop_undo()"),
        "undo must pop the newest entry before applying it"
    );
    assert!(
        undo.contains("this.undo.push_redo("),
        "a successful undo must record a redo entry"
    );
    assert!(
        undo.contains("this.undo.push_undo("),
        "a failed undo must put the entry back"
    );
}

#[test]
fn undo_guards_inflight_op_before_mutating_the_stack() {
    // AW06: while an operation is running, Ctrl+Z must report the busy
    // status instead of popping/applying another undo entry.
    let source = include_str!("undo_controller.rs");
    let undo = source_region(
        source,
        "    pub(super) fn undo_last(&mut self, cx: &mut Context<Self>) {",
        "    /// Redo the most recently undone operation (Ctrl+Shift+Z).",
    );
    let guard = undo
        .find("if self.op_task.is_some()")
        .expect("in-flight op guard");
    let pop = undo.find("self.undo.pop_undo()").expect("undo stack pop");
    assert!(
        guard < pop,
        "a running operation must block a second undo before stack mutation"
    );
}

#[test]
fn escape_guards_are_layered_before_keymap_dispatch() {
    // AW10: the dialog/overlay guards in `on_key_down` are ordered so one
    // Escape closes only the topmost layer; keymap actions are dispatched
    // after every modal has had a chance to consume the key.
    let source = include_str!("shortcuts.rs");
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
    assert!(super::search_view_key_reaches_keymap(
        &keymap, "f10", false, true, false
    ));
    assert!(super::search_view_key_reaches_keymap(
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
    let list_view = include_str!("list_view.rs");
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

    let source = include_str!("main.rs");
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
    let list_view = include_str!("list_view.rs");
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
    use super::{empty_state_message, load_error_overlay_text, ViewSource};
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

    let source = include_str!("render_hooks.rs");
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
    use super::{capped_open_paths, OPEN_SELECTED_CAP};
    let paths: Vec<PathBuf> = (0..25)
        .map(|index| PathBuf::from(format!("/tmp/{index}")))
        .collect();
    let (kept, dropped) = capped_open_paths(&paths, OPEN_SELECTED_CAP);
    assert_eq!(kept.len(), OPEN_SELECTED_CAP);
    assert_eq!(dropped, 5);
    assert_eq!(capped_open_paths(&paths[..3], OPEN_SELECTED_CAP).1, 0);

    let source = include_str!("tabs_nav.rs");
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
    let source = include_str!("sidebar.rs");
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
    use super::resize_column_width;
    use crate::settings::{COLUMN_MAX_WIDTH, COLUMN_MIN_WIDTH};
    assert_eq!(resize_column_width(100.0, 20.0), 120.0);
    assert_eq!(resize_column_width(100.0, -20.0), 80.0);
    assert_eq!(resize_column_width(100.0, -1_000.0), COLUMN_MIN_WIDTH);
    assert_eq!(resize_column_width(100.0, 1_000.0), COLUMN_MAX_WIDTH);
    assert_eq!(resize_column_width(100.0, f32::NAN), 100.0);

    let tabs_nav = include_str!("tabs_nav.rs");
    let list_view = include_str!("list_view.rs");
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
    use super::{column_drag_baseline, resize_column_width};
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

    let list_view = include_str!("list_view.rs");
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
    let actions_source = include_str!("actions_controller.rs");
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
    let list_view = include_str!("list_view.rs");
    let row_menu = source_region(
        list_view,
        "    pub(super) fn entry_menu(",
        "    pub(super) fn sort_header_cell(",
    );
    let empty_menu = source_region(
        include_str!("context_menu.rs"),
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
        include_str!("loading.rs"),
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
        include_str!("shortcuts.rs"),
        "            Reload =>",
        "            OpenPreview =>",
    );
    assert!(key_action.contains("Reload => self.reload_for_view(cx)"));
}

#[test]
fn bn18_column_width_save_is_debounced_until_the_drag_settles() {
    let source = include_str!("main.rs");
    let tabs_nav = include_str!("tabs_nav.rs");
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
fn bm10_directory_name_filter_reuses_filter_and_sort() {
    use super::directory_view_entries;
    use gfe_core::model::SortSpec;
    let entry = |name: &str| super::Entry {
        name: name.into(),
        name_text: name.to_string(),
        sort_key: name.to_lowercase(),
        path: PathBuf::from(format!("/tmp/{name}")),
        is_dir: false,
        is_file: false,
        is_symlink: false,
        size: 1,
        modified: None,
    };
    let all = vec![entry("alpha.txt"), entry("beta.md"), entry(".hidden-alpha")];
    let order = SortSpec::default().order();
    let names = |entries: Vec<super::Entry>| {
        entries
            .iter()
            .map(|entry| entry.name_text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(directory_view_entries(&all, true, order, Some("ALP"))),
        vec![".hidden-alpha".to_string(), "alpha.txt".to_string()]
    );
    assert_eq!(
        names(directory_view_entries(&all, true, order, None)),
        vec![
            ".hidden-alpha".to_string(),
            "alpha.txt".to_string(),
            "beta.md".to_string()
        ]
    );
    assert_eq!(
        names(directory_view_entries(&all, false, order, Some("alpha"))),
        vec!["alpha.txt".to_string()]
    );

    let source = include_str!("loading.rs");
    let rebuild = source_region(
        source,
        "    pub(super) fn rebuild_view(",
        "    pub(super) fn watched_dirs(",
    );
    assert!(rebuild.contains("directory_view_entries("));
    assert!(rebuild.contains("dir_name_filter_text"));
    let filter = source_region(
        include_str!("list_ops.rs"),
        "fn directory_view_entries(",
        "#[cfg(test)]",
    );
    assert!(filter.contains("filter_results("));
    assert!(filter.contains("visible_entries("));
}

#[test]
fn undo_exists_status_keeps_wording_and_is_red() {
    // AT03: EXISTS の場合も MISSING と同じく共有定数経由で組み立てられ、
    // 赤に分類される。インライン format! に戻っていないことを固定する。
    assert!(STATUS_UNDO_EXISTS_SUFFIX.contains("既に存在します"));
    let status = undo_exists_status(std::path::Path::new("/tmp/target"));
    assert_eq!(
        status,
        format!("{STATUS_UNDO_FAILED}: /tmp/target{STATUS_UNDO_EXISTS_SUFFIX}")
    );
    assert!(status.contains(STATUS_UNDO_FAILED), "{status}");
    assert_eq!(status_color(&status), C_RED, "{status}");
    let source = include_str!("undo_controller.rs");
    let undo = source_region(
        source,
        "    pub(super) fn undo_last(&mut self, cx: &mut Context<Self>) {",
        "    pub(super) fn redo_last(&mut self, cx: &mut Context<Self>) {",
    );
    assert!(
        undo.contains("undo_exists_status(&target)"),
        "rename undo must call the shared EXISTS helper"
    );
}
