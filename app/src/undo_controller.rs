// SPDX-License-Identifier: AGPL-3.0-or-later
//! Undo/redo and trash/restore controller methods for `Explorer`.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use std::path::PathBuf;

use gpui_kit::prelude::*;
use gpui_kit::*;
use tracing::Level;

use gfe_core::model::{display_path, fingerprint};
use gfe_core::trash_view::redo_trash_targets;

use crate::ops;
use crate::status_format::{
    format_trash_all_failed_message, redo_exists_status, redo_missing_status, undo_exists_status,
    undo_missing_status,
};
use crate::strings::*;
use crate::transfer_event;
use crate::transfer_ops::path_present;
use crate::trash_ops::{core_trash_items, record_trashed_paths, restore_trash_ids, trash_batch};
use crate::trash_undo::{
    redo_trash_failed_status, redo_trash_should_record_undo, split_undo_trash_items,
    trash_redo_cancelled_status, trash_undo_outcome_status, TrashRedoPlan,
};
use crate::trash_view;
use crate::undo::UndoAction;
use crate::{Explorer, ViewSource, SELF_OP_SUPPRESS};

/// Build the trash confirmation prompt, falling back to the displayed path when
/// an entry has no `file_name()` component instead of indexing an empty list.
pub(crate) fn trash_confirm_prompt(paths: &[PathBuf]) -> (String, String) {
    let count = paths.len();
    let names: Vec<String> = paths
        .iter()
        .filter_map(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .collect();
    if count == 1 {
        let name = names.first().cloned().unwrap_or_else(|| {
            paths
                .first()
                .map(|path| display_path(path))
                .unwrap_or_default()
        });
        (
            format!("「{name}」をゴミ箱へ移動しますか？"),
            "システムのゴミ箱へ移動します（あとで元に戻せます）。".to_string(),
        )
    } else {
        let preview = if names.is_empty() {
            paths
                .iter()
                .take(3)
                .map(|path| display_path(path))
                .collect::<Vec<_>>()
                .join("、")
        } else {
            names.iter().take(3).cloned().collect::<Vec<_>>().join("、")
        };
        (
            format!("{count} 件をゴミ箱へ移動しますか？"),
            format!("{preview} ほか。システムのゴミ箱へ移動します（あとで元に戻せます）。"),
        )
    }
}

impl Explorer {
    // ------------------------------------------------------------------ undo

    /// One-line description of an undoable action.
    pub(super) fn undo_action_detail(action: &UndoAction) -> String {
        match action {
            UndoAction::Rename { from, to } => format!(
                "{} → {}",
                from.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| display_path(from)),
                to.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| display_path(to)),
            ),
            UndoAction::Trash { items } => {
                if items.len() == 1 {
                    display_path(&items[0].0)
                } else {
                    format!("{} 件", items.len())
                }
            }
        }
    }

    /// Development hook: exercise a reversible operation and its undo.
    pub(super) fn run_debug_undo(&mut self, mode: &str, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.iter().find(|entry| !entry.is_dir).cloned() else {
            eprintln!("undo-report: no file to operate on");
            return;
        };
        match mode {
            "trash" => {
                let path = entry.path.clone();
                let report_path = path.clone();
                // Both the deletion and the listing are blocking trash I/O.
                let background = cx.background_spawn(async move {
                    match trash_view::delete(&path) {
                        Ok(()) => Ok(record_trashed_paths(std::slice::from_ref(&path))),
                        Err(error) => Err(error),
                    }
                });
                cx.spawn(async move |this, cx| match background.await {
                    Ok(recorded) => {
                        eprintln!(
                            "undo-report: trashed {} recorded={}",
                            report_path.display(),
                            recorded.len()
                        );
                        if recorded.is_empty() {
                            return;
                        }
                        let _ = this.update(cx, |this, cx| {
                            this.undo.push(UndoAction::Trash { items: recorded });
                            this.undo_last(cx);
                        });
                    }
                    Err(error) => eprintln!("undo-report: trash failed: {error}"),
                })
                .detach();
            }
            _ => {
                let from = entry.path.clone();
                let name = format!("{}.renamed-by-debug", entry.name_text);
                match ops::rename_entry(&from, &name) {
                    Ok(to) => {
                        eprintln!(
                            "undo-report: renamed {} -> {}",
                            from.display(),
                            to.display()
                        );
                        self.undo.push(UndoAction::Rename {
                            from: from.clone(),
                            to: to.clone(),
                        });
                        self.undo_last(cx);
                    }
                    Err(error) => eprintln!("undo-report: rename failed: {error}"),
                }
            }
        }
    }

    /// Undo the most recent reversible operation (Ctrl+Z).
    ///
    /// Only rename and trash are undoable; copy/move are not, because undoing
    /// them would delete data the user may have already changed.
    pub(super) fn undo_last(&mut self, cx: &mut Context<Self>) {
        if self.op_task.is_some() {
            self.status = STATUS_OP_RUNNING.to_string();
            cx.notify();
            return;
        }
        // BF05: remember where the operation started so its completion can
        // repair the Search snapshot instead of calling a no-op `reload()`.
        let view_at_start = self.view;
        let Some(action) = self.undo.pop_undo() else {
            self.status = STATUS_UNDO_EMPTY.to_string();
            cx.notify();
            return;
        };
        let label = action.label();
        let affected = action.len();
        let retry = action.clone();
        match action {
            UndoAction::Rename { from, to } => {
                let target = from.clone();
                let current = to.clone();
                let Some(name) = from.file_name().map(|name| name.to_os_string()) else {
                    self.status = format!("{STATUS_UNDO_FAILED}: {}", display_path(&from));
                    self.undo.push_undo(retry.clone());
                    cx.notify();
                    return;
                };
                if !path_present(&current) {
                    self.status = undo_missing_status(&current);
                    // Keep the action so a later retry or other undo is possible.
                    self.undo.push_undo(retry.clone());
                    cx.notify();
                    return;
                }
                if path_present(&target) {
                    self.status = undo_exists_status(&target);
                    self.undo.push_undo(retry.clone());
                    cx.notify();
                    return;
                }
                let Some(token) = self.begin_op(cx) else {
                    self.undo.push_undo(retry.clone());
                    return;
                };
                self.status = format!("{label}を元に戻しています…{STATUS_CANCEL_HINT}");
                cx.notify();
                let rename_source = current.clone();
                let cancel = token.cancel.clone();
                let background = cx.background_spawn(async move {
                    if cancel.is_cancelled() {
                        None
                    } else {
                        Some(ops::rename_entry_os(&rename_source, &name))
                    }
                });
                // BF05: keep the old path for the Search-snapshot patch below.
                let removed_path = current.clone();
                let action_for_redo = UndoAction::Rename { from, to: current };
                let task = cx.spawn(async move |this, cx| {
                    let result = background.await;
                    let _ = this.update(cx, |this, cx| {
                        if !this.finish_op(&token, false) {
                            return;
                        }
                        match result {
                            Some(Ok(restored)) => {
                                this.suppress_for(SELF_OP_SUPPRESS);
                                this.undo.push_redo(action_for_redo);
                                eprintln!(
                                    "undo-report: rename undone, restored={}",
                                    restored.display()
                                );
                                this.status = format!(
                                    "{label}を元に戻しました（{affected} 件）: {}",
                                    display_path(&restored)
                                );
                                this.pending_select = Some(restored.clone());
                                // BF05: `reload()` is a no-op in Search; patch
                                // its cached result set instead of leaving a
                                // pre-undo snapshot on screen.
                                this.refresh_search_after_undo_redo(
                                    cx,
                                    view_at_start,
                                    &[removed_path],
                                    &[restored],
                                );
                            }
                            None => {
                                this.undo.push_undo(action_for_redo);
                                this.status = STATUS_CANCELLED.to_string();
                            }
                            Some(Err(error)) => {
                                this.undo.push_undo(action_for_redo);
                                this.status = format!("{STATUS_UNDO_FAILED}: {error}");
                            }
                        }
                        cx.notify();
                    });
                });
                self.op_task = Some(task);
            }
            UndoAction::Trash { items } => {
                let Some(token) = self.begin_op(cx) else {
                    self.undo.push_undo(retry);
                    return;
                };
                self.status = format!("{label}を元に戻しています…{STATUS_CANCEL_HINT}");
                cx.notify();
                let cancel = token.cancel.clone();
                let restore_items = items.clone();
                let background = cx.background_spawn(async move {
                    if cancel.is_cancelled() {
                        None
                    } else {
                        Some(restore_trash_ids(&restore_items))
                    }
                });
                let task = cx.spawn(async move |this, cx| {
                    let result = background.await;
                    let _ = this.update(cx, |this, cx| {
                        if !this.finish_op(&token, false) {
                            return;
                        }
                        match result {
                            Some(outcome) => {
                                this.suppress_for(SELF_OP_SUPPRESS);
                                // AY02: split by id, never by an all-or-nothing
                                // Result. An empty action can never restore
                                // anything and would be pushed back on every
                                // attempt, so neither side is recorded when it
                                // has no ids.
                                let (restored, pending) = split_undo_trash_items(&items, &outcome);
                                // BF05: capture paths before `restored` moves
                                // into the redo entry; the Search snapshot
                                // patch needs them after the bookkeeping.
                                let restored_paths: Vec<PathBuf> =
                                    restored.iter().map(|(path, _)| path.clone()).collect();
                                if !restored.is_empty() {
                                    this.undo.push_redo(UndoAction::Trash { items: restored });
                                }
                                if !pending.is_empty() {
                                    this.undo.push_undo(UndoAction::Trash { items: pending });
                                }
                                eprintln!(
                                    "undo-report: trash undone, restored={} missing={} failed={}",
                                    outcome.restored_ids.len(),
                                    outcome.missing_ids.len(),
                                    outcome.failed.len()
                                );
                                this.status = trash_undo_outcome_status(label, &outcome);
                                this.refresh_search_after_undo_redo(
                                    cx,
                                    view_at_start,
                                    &[],
                                    &restored_paths,
                                );
                            }
                            None => {
                                this.undo.push_undo(retry);
                                this.status = STATUS_CANCELLED.to_string();
                            }
                        }
                        cx.notify();
                    });
                });
                self.op_task = Some(task);
            }
        }
        cx.notify();
    }

    /// Redo the most recently undone operation (Ctrl+Shift+Z).
    pub(super) fn redo_last(&mut self, cx: &mut Context<Self>) {
        if self.op_task.is_some() {
            self.status = STATUS_OP_RUNNING.to_string();
            cx.notify();
            return;
        }
        // BF05: see `undo_last` — the completion needs the starting view to
        // decide between patching the Search listing and flagging it stale.
        let view_at_start = self.view;
        let Some(action) = self.undo.pop_redo() else {
            // AI09: Undo の空通知と同じ「記録対象」の補足を共有する。
            self.status = format!("{STATUS_REDO_EMPTY}{STATUS_UNDO_HISTORY_HINT}");
            cx.notify();
            return;
        };
        let label = action.label();
        let retry = action.clone();
        match action {
            UndoAction::Rename { from, to } => {
                // Redo performs the rename again: from -> to.
                let current = from.clone();
                let Some(name) = to.file_name().map(|name| name.to_os_string()) else {
                    self.status = format!("{STATUS_REDO_FAILED}: {}", display_path(&to));
                    self.undo.push_redo(retry);
                    cx.notify();
                    return;
                };
                let action_for_undo = UndoAction::Rename {
                    from: from.clone(),
                    to: to.clone(),
                };
                // AX06: mirror the rename undo pre-flight. Redo also needs the
                // source to exist and the destination to be free; without this
                // check the background rename would fail for an OS reason the
                // user could have prevented. Keep the action redoable on either
                // refusal so a later retry is still possible.
                if !path_present(&current) {
                    self.status = redo_missing_status(&current);
                    self.undo.push_redo(retry);
                    cx.notify();
                    return;
                }
                if path_present(&to) {
                    self.status = redo_exists_status(&to);
                    self.undo.push_redo(retry);
                    cx.notify();
                    return;
                }
                let Some(token) = self.begin_op(cx) else {
                    self.undo.push_redo(retry);
                    return;
                };
                self.status = format!("{label}をやり直しています…{STATUS_CANCEL_HINT}");
                cx.notify();
                let cancel = token.cancel.clone();
                // BF05: keep the old path for the Search-snapshot patch below.
                let removed_path = current.clone();
                let background = cx.background_spawn(async move {
                    if cancel.is_cancelled() {
                        None
                    } else {
                        Some(ops::rename_entry_os(&current, &name))
                    }
                });
                let task = cx.spawn(async move |this, cx| {
                    let result = background.await;
                    let _ = this.update(cx, |this, cx| {
                        if !this.finish_op(&token, false) {
                            return;
                        }
                        match result {
                            Some(Ok(redone)) => {
                                this.suppress_for(SELF_OP_SUPPRESS);
                                this.undo.push_undo(action_for_undo);
                                tracing::info!(
                                    op = "redo",
                                    action = "rename",
                                    path = %display_path(&redone),
                                    "undo/redo operation"
                                );
                                this.status =
                                    format!("{label}をやり直しました: {}", display_path(&redone));
                                this.pending_select = Some(redone.clone());
                                // BF05: patch the Search snapshot rather than
                                // relying on a no-op `reload()` in that view.
                                this.refresh_search_after_undo_redo(
                                    cx,
                                    view_at_start,
                                    &[removed_path],
                                    &[redone],
                                );
                            }
                            None => {
                                this.undo.push_redo(action_for_undo);
                                this.status = STATUS_CANCELLED.to_string();
                            }
                            Some(Err(error)) => {
                                this.undo.push_redo(action_for_undo);
                                this.status = format!("{STATUS_REDO_FAILED}: {error}");
                            }
                        }
                        cx.notify();
                    });
                });
                self.op_task = Some(task);
            }
            UndoAction::Trash { items } => {
                let action_for_undo = UndoAction::Trash {
                    items: items.clone(),
                };
                let Some(token) = self.begin_op(cx) else {
                    self.undo.push_redo(retry);
                    return;
                };
                self.status = format!("{label}をやり直しています…{STATUS_CANCEL_HINT}");
                cx.notify();
                let cancel = token.cancel.clone();
                let plan_cancel = cancel.clone();
                // AY04: resolve redo targets by recorded id against a fresh
                // trash listing on the background executor. An id still in the
                // trash was never restored, so its original path may now hold
                // a foreign file; a bare `path.exists()` cannot tell the two
                // apart. A failed listing is treated conservatively as no
                // target instead of trashing unverified paths.
                let background = cx.background_spawn(async move {
                    if plan_cancel.is_cancelled() {
                        return TrashRedoPlan::Cancelled;
                    }
                    let listing = match trash_view::list() {
                        Ok(listing) => listing,
                        Err(_) => return TrashRedoPlan::NoTarget,
                    };
                    let core_items = core_trash_items(&listing);
                    let paths: Vec<PathBuf> = redo_trash_targets(&items, &core_items)
                        .into_iter()
                        .filter(|path| path_present(path))
                        .collect();
                    if paths.is_empty() {
                        TrashRedoPlan::NoTarget
                    } else {
                        TrashRedoPlan::Ready(paths)
                    }
                });
                let task = cx.spawn(async move |this, cx| {
                    let paths = match background.await {
                        TrashRedoPlan::NoTarget => {
                            let _ = this.update(cx, |this, cx| {
                                if !this.finish_op(&token, false) {
                                    return;
                                }
                                this.undo.push_redo(action_for_undo);
                                this.status = STATUS_REDO_NO_TARGET.to_string();
                                cx.notify();
                            });
                            return;
                        }
                        TrashRedoPlan::Cancelled => {
                            let _ = this.update(cx, |this, cx| {
                                if !this.finish_op(&token, false) {
                                    return;
                                }
                                this.undo.push_redo(action_for_undo);
                                this.status = STATUS_CANCELLED.to_string();
                                cx.notify();
                            });
                            return;
                        }
                        TrashRedoPlan::Ready(paths) => paths,
                    };
                    // Keep the partial result even when cancelled: items already
                    // moved to the trash must still be recorded so they can be
                    // undone, exactly like the normal (non-redo) trash path.
                    let background = cx.background_spawn(async move { trash_batch(paths, &cancel) });
                    let (trashed, failures, cancelled) = background.await;
                    // Resolve the newly created trash ids on the background
                    // executor; the UI thread only consumes the final mapping.
                    let recorded = if trashed.is_empty() {
                        Vec::new()
                    } else {
                        let paths = trashed.clone();
                        cx.background_spawn(async move { record_trashed_paths(&paths) }).await
                    };
                    let _ = this.update(cx, |this, cx| {
                        if !this.finish_op(&token, false) {
                            return;
                        }
                        let failed = trashed.is_empty();
                        if cancelled && failed {
                            // Pure cancellation: nothing was moved, so keep the
                            // redo entry and report only the cancellation.
                            this.undo.push_redo(action_for_undo);
                            this.status = STATUS_CANCELLED.to_string();
                            tracing::debug!(
                                op = "redo",
                                action = "trash",
                                outcome = "cancelled",
                                success = false,
                                "undo/redo operation finished"
                            );
                            cx.notify();
                            return;
                        }
                        let partial = !failed && !failures.is_empty();
                        let level = if cancelled {
                            Level::DEBUG
                        } else if failed {
                            Level::ERROR
                        } else if partial {
                            Level::WARN
                        } else {
                            Level::INFO
                        };
                        transfer_event!(
                            level,
                            op = "redo",
                            action = "trash",
                            outcome = if failed {
                                "failure"
                            } else if cancelled {
                                "cancelled"
                            } else if partial {
                                "partial_failure"
                            } else {
                                "success"
                            },
                            success = !failed && failures.is_empty() && !cancelled,
                            items = trashed.len(),
                            failures = failures.len(),
                            "undo/redo operation finished"
                        );
                        if failed {
                            this.undo.push_redo(action_for_undo);
                            this.status = redo_trash_failed_status(&failures);
                        } else {
                            this.suppress_for(SELF_OP_SUPPRESS);
                            // F6-15: keep the operation in the history, but an
                            // empty listing has no ids to restore. An undo
                            // entry with no items would be pushed back on every
                            // attempt (restored=0), so the redo queue is kept
                            // until the operation can be recorded properly.
                            if redo_trash_should_record_undo(&recorded) {
                                this.undo.push_undo(UndoAction::Trash { items: recorded });
                            } else {
                                this.undo.push_redo(action_for_undo);
                            }
                            this.status = if cancelled {
                                trash_redo_cancelled_status(trashed.len())
                            } else if failures.is_empty() {
                                format!("{label}をやり直しました（{} 件）", trashed.len())
                            } else {
                                let (path, reason) = &failures[0];
                                let name = path
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| display_path(path));
                                format!(
                                    "{label}をやり直しました（{} 件、{}{STATUS_TRASH_PARTIAL_FAILED}「{}」: {}）",
                                    trashed.len(),
                                    failures.len(),
                                    name,
                                    reason
                                )
                            };
                            // BF05: the Search view needs its cached result
                            // set patched; `reload()` returns early there.
                            this.refresh_search_after_undo_redo(
                                cx,
                                view_at_start,
                                &trashed,
                                &[],
                            );
                        }
                        cx.notify();
                    });
                });
                self.op_task = Some(task);
            }
        }
        cx.notify();
    }

    pub(super) fn trash_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.action_paths();
        if paths.is_empty() {
            self.status = STATUS_NO_SELECTION.to_string();
            cx.notify();
            return;
        }
        self.trash_paths(paths, window, cx);
    }

    /// Ask for confirmation, then move the given paths to the system trash on
    /// the background executor.
    ///
    /// Safety: confirmation is always shown (with the item count), sources are
    /// re-checked before deletion, and permanent deletion is never performed.
    pub(super) fn trash_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.op_task.is_some() {
            self.status = STATUS_OP_RUNNING.to_string();
            cx.notify();
            return;
        }
        // The modal prompt and the background move are asynchronous. Remember
        // which listing owned these paths so a completion that lands after the
        // user switched views cannot rewrite the new listing (finding 3).
        let view_at_start = self.view;
        let mut existing: Vec<PathBuf> = Vec::new();
        for path in paths {
            if path.exists() || path.is_symlink() {
                existing.push(path);
            }
        }
        if existing.is_empty() {
            self.status = STATUS_TARGET_MISSING.to_string();
            self.reload(cx);
            return;
        }
        let (message, detail) = trash_confirm_prompt(&existing);
        let receiver = window.prompt(
            PromptLevel::Warning,
            &message,
            Some(&detail),
            &[LABEL_CANCEL, "ゴミ箱へ移動"],
            cx,
        );
        let background = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let answer = receiver.await.unwrap_or(0);
            if answer != 1 {
                return;
            }
            // Re-check after the modal prompt: another operation may have
            // claimed the sentinel while the user was answering.
            let Some(token) = this.update(cx, |this, cx| this.begin_op(cx)).ok().flatten() else {
                return;
            };
            let targets = existing;
            let cancel = token.cancel.clone();
            let this_for_task = this.clone();
            let task = cx.spawn(async move |cx| {
                let (trashed, failures, cancelled) = background
                    .spawn(async move { trash_batch(targets, &cancel) })
                    .await;
                // Resolve trash ids off the UI thread while the listing is
                // still fresh; the update closure only uses the final mapping.
                let recorded = if trashed.is_empty() {
                    Vec::new()
                } else {
                    let paths = trashed.clone();
                    cx.background_spawn(async move { record_trashed_paths(&paths) })
                        .await
                };
                let _ = this_for_task.update(cx, |this, cx| {
                    if !this.finish_op(&token, false) {
                        return;
                    }
                    // The modal prompt and the background move are async. Do not
                    // rewrite a listing that was not active when the paths were
                    // captured (finding 3): a switch to Search must not be
                    // clobbered by directory entries from this completion.
                    let view_unchanged = this.view == view_at_start;
                    if trashed.is_empty() && !cancelled {
                        let message = format_trash_all_failed_message(&failures);
                        if view_unchanged && this.view != ViewSource::Search {
                            this.set_load_error(message);
                        } else {
                            this.status = message;
                        }
                    } else {
                        if !trashed.is_empty() {
                            this.suppress_for(SELF_OP_SUPPRESS);
                        }
                        let mut message = if cancelled {
                            if trashed.is_empty() {
                                STATUS_CANCELLED.to_string()
                            } else {
                                format!(
                                    "{STATUS_CANCELLED}（{} 件をゴミ箱へ移動済み）",
                                    trashed.len()
                                )
                            }
                        } else if trashed.len() == 1 {
                            format!(
                                "「{}」をゴミ箱へ移動しました",
                                trashed[0]
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_default()
                            )
                        } else {
                            format!("{} 件をゴミ箱へ移動しました", trashed.len())
                        };
                        if let Some((path, reason)) = failures.first() {
                            let name = path
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| display_path(path));
                            message.push_str(&format!(
                                "（{}{STATUS_TRASH_PARTIAL_FAILED}「{}」: {}）",
                                failures.len(),
                                name,
                                reason
                            ));
                        }
                        this.status = message;
                        if !recorded.is_empty() {
                            this.undo.push(UndoAction::Trash { items: recorded });
                        }
                        if view_unchanged {
                            this.all_entries
                                .retain(|entry| !trashed.contains(&entry.path));
                            this.bump_listing_revision();
                            this.fingerprint = fingerprint(&this.all_entries);
                            if this.view == ViewSource::Search {
                                // Preserve kind/extension/name filters: the
                                // generic rebuild would drop them, and
                                // `reload()` is a no-op in Search so it could
                                // never repair the listing (finding 3).
                                this.apply_search_filter(cx);
                            } else {
                                this.rebuild_view(None);
                            }
                            this.reload(cx);
                        } else if this.view == ViewSource::Search {
                            // The user switched to Search while the op ran.
                            // The watch was suppressed for our own change and
                            // `reload()` is a no-op in Search, so the snapshot
                            // cannot be repaired here: flag it stale instead
                            // of silently skipping the listing update.
                            this.status = STATUS_SEARCH_STALE.to_string();
                        }
                    }
                    cx.notify();
                });
            });
            let _ = this.update(cx, |this, cx| {
                this.op_task = Some(task);
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------------------- trash

    pub(super) fn restore_selected(&mut self, cx: &mut Context<Self>) {
        let paths = self.action_paths();
        self.restore_paths(paths, cx);
    }

    /// Restore trash items to their original locations (background executor).
    ///
    /// Restoring is non-destructive; collisions are reported by the `trash`
    /// crate and leave the affected items in the trash.
    pub(super) fn restore_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.view != ViewSource::Trash {
            return;
        }
        let items = trash_view::items_for_paths(&self.trash_items, &paths);
        if items.is_empty() {
            self.status = STATUS_RESTORE_EMPTY.to_string();
            cx.notify();
            return;
        }
        let count = items.len();
        let Some(token) = self.begin_op(cx) else {
            return;
        };
        self.status = format!("{count} 件を復元{STATUS_OP_IN_PROGRESS_SUFFIX}");
        cx.notify();
        let cancel = token.cancel.clone();
        let background = cx.background_spawn(async move {
            if cancel.is_cancelled() {
                None
            } else {
                Some(trash_view::restore(items))
            }
        });
        let task = cx.spawn(async move |this, cx| {
            let result = background.await;
            let _ = this.update(cx, |this, cx| {
                if !this.finish_op(&token, false) {
                    return;
                }
                this.status = match result {
                    None => STATUS_CANCELLED.to_string(),
                    Some(Ok(())) => {
                        this.suppress_for(SELF_OP_SUPPRESS);
                        format!("{count} 件を元の場所へ復元しました")
                    }
                    Some(Err(error)) => format!("{STATUS_RESTORE_FAILED}: {error}"),
                };
                this.reload(cx);
                cx.notify();
            });
        });
        self.op_task = Some(task);
    }
}
