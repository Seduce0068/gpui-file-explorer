// SPDX-License-Identifier: AGPL-3.0-or-later

use super::source_region;
use crate::strings::{STATUS_UNDO_EXISTS_SUFFIX, STATUS_UNDO_MISSING_SUFFIX};
use crate::trash_view;
// Explicit imports only: the crate-root `use gpui_kit::*` would shadow the
// built-in `#[test]` attribute if pulled in via `use crate::*`.
use crate::{
    core_trash_items, redo_exists_status, redo_missing_status, redo_trash_failed_status,
    redo_trash_should_record_undo, status_color, trashed_ids_from_snapshot, undo_exists_status,
    undo_history_key_closes, Explorer, KeyAction, KeyMap, UndoAction, C_RED, STATUS_REDO_FAILED,
    STATUS_UNDO_FAILED,
};
use std::ffi::OsString;
use std::path::PathBuf;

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
    let source = include_str!("../trash_ops.rs");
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
    let source = include_str!("../trash_ops.rs");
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
    let source = include_str!("../undo_controller.rs");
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

    let source = include_str!("../undo_controller.rs");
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

    let source = include_str!("../undo_controller.rs");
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
    let source = include_str!("../undo_controller.rs");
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
    let source = include_str!("../undo_controller.rs");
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
    let source = include_str!("../shortcuts.rs");
    let dialogs_source = include_str!("../dialogs.rs");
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
    let source = include_str!("../shortcuts.rs");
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

    let source = include_str!("../shortcuts.rs");
    let guard = source_region(
        source,
        "                ModalKind::UndoHistory => {",
        "                ModalKind::Preview => {",
    );
    assert!(
        guard.contains("undo_history_key_closes(action)"),
        "the dialog guard must dispatch through the pure close helper"
    );
    let routing_source = include_str!("../view_routing.rs");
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

    let source = include_str!("../undo_controller.rs");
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
    let source = include_str!("../undo_controller.rs");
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
    let source = include_str!("../undo_controller.rs");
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
