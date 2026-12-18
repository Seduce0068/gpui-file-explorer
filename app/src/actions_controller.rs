// SPDX-License-Identifier: AGPL-3.0-or-later
//! Action, settings-toggle, clipboard, transfer, and drag-and-drop controller
//! methods for `Explorer`.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use std::path::PathBuf;
use std::time::Instant;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::*;
use tracing::Level;

use gfe_core::model::{create_unique_folder, display_path, SortKey, SortSpec};
use gfe_core::ops::{ConflictPolicy, OpError, OpStats};

use crate::interaction::{internal_drop_paths, transferable_drop_paths};
use crate::keymap::KeyMap;
use crate::modals::ModalKind;
use crate::op_token::{clear_op_token, install_op_token, op_is_active, OpToken};
use crate::ops;
use crate::palette::AppPalette;
use crate::settings::{next_theme_choice, resolve_theme, Settings, ThemeChoice};
use crate::settings_status::{
    settings_restoring_preview_fields, settings_write_needs_rollback, settings_write_status,
    theme_choice_label,
};
use crate::strings::*;
use crate::transfer_event;
use crate::transfer_ops::{
    classify_source_path, clipboard_all_sources_missing, reject_drop_destination,
    should_clear_clipboard, should_forward_progress, source_presence, summarize_op,
    transfer_log_level, transfer_progress_status, transfer_skip_notice, ClipboardSlot,
    SourcePresence,
};
use crate::{Explorer, ViewSource, SELF_OP_SUPPRESS};

impl Explorer {
    // ------------------------------------------------------------------ actions

    pub(super) fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        if self.view == ViewSource::Trash {
            // Trash pseudo-entries have no hidden flag: toggling here would
            // pollute the persisted directory preference without any effect.
            self.status = STATUS_TRASH_NO_HIDDEN.to_string();
            cx.notify();
            return;
        }
        // Snapshot before previewing the hidden flag: a failed write leaves
        // disk at the old setting, so the in-memory value must be rolled back
        // (D13) before any view refresh can observe the preview.
        let snapshot = self.settings.clone();
        self.settings.show_hidden = !self.settings.show_hidden;
        let saved = self.save_settings();
        if settings_write_needs_rollback(saved) {
            self.rollback_settings(snapshot, cx);
        } else {
            let keep = self.selected_entry().map(|entry| entry.path.clone());
            if self.view == ViewSource::Search {
                // The current hits were collected under the old hidden setting;
                // a filter-only refresh cannot add/remove hidden hits. Re-run
                // the query with the new setting (`run_search` reads it again).
                // `rebuild_view` would replace search results with the directory
                // listing and drop kind/extension/name filters (finding 3).
                self.run_search(cx);
            } else {
                self.rebuild_view(keep);
            }
        }
        self.status = settings_write_status(
            &self.settings,
            saved,
            true,
            if self.settings.show_hidden {
                "隠しファイルを表示しています".to_string()
            } else {
                "隠しファイルを非表示にしました".to_string()
            },
        );
        cx.notify();
    }

    /// Apply an already-resolved mode to the component theme, the legacy
    /// `settings.theme` field and the hand-drawn palette in one place. Every
    /// theme entry point (startup, toggle, OS appearance change) goes through
    /// here so none of the three can drift out of sync.
    ///
    /// `follow_system` selects how GPUI Component is told about the mode: a
    /// `System` preference must keep following the OS appearance instead of
    /// being pinned with `Theme::change`, but it still performs the exact same
    /// `settings.theme` / palette / icon-resolver updates as Dark and Light.
    pub(super) fn apply_theme_mode(
        &mut self,
        mode: ThemeMode,
        follow_system: bool,
        cx: &mut Context<Self>,
    ) {
        // Any explicit application (toggle, OS change, settings dialog, or a
        // post-rollback restore) makes a pending reload-resync redundant.
        self.theme_resync_pending = false;
        self.settings.theme = mode;
        self.palette = AppPalette::for_choice(self.settings.theme_choice, mode);
        // A dark app theme must resolve Breeze icons from breeze-dark first;
        // this also drops cached paths resolved under the previous mode.
        self.system_icon_resolver.set_prefer_dark(mode.is_dark());
        if follow_system {
            // `None` makes gpui-component read the same window appearance we
            // resolved above (documented in `Theme::sync_system_appearance`).
            Theme::sync_system_appearance(None, cx);
        } else {
            Theme::change(mode, None, cx);
        }
        cx.notify();
    }

    /// R2/BJ05: finish the derived-theme update a refused `save_settings`
    /// deferred. That method has no GPUI `Context`, so it can only record the
    /// mismatch; the next render re-applies the reloaded mode through the same
    /// `apply_theme_mode` entry point every other theme change uses. This keeps
    /// `settings.theme`, the palette, the icon resolver and GPUI Component in
    /// sync even on the write paths that have no caller-side rollback.
    ///
    /// BL01: `settings.theme` is only the mode observed when the file was
    /// reloaded. A `System` preference must be resolved against the *current*
    /// `cx.window_appearance()` instead, because GPUI adopts that appearance via
    /// `sync_system_appearance`. Passing the reloaded value through unchanged
    /// would leave the hand-drawn palette light while GPUI renders dark (or the
    /// reverse).
    pub(super) fn apply_pending_theme_resync(&mut self, cx: &mut Context<Self>) {
        if !self.theme_resync_pending {
            return;
        }
        self.theme_resync_pending = false;
        let follow_system = self.settings.theme_choice == ThemeChoice::System;
        let mode = if follow_system {
            resolve_theme(ThemeChoice::System, cx.window_appearance().into())
        } else {
            self.settings.theme
        };
        self.apply_theme_mode(mode, follow_system, cx);
    }

    /// Single entry point for a persisted theme *choice*. Resolving the choice
    /// against the appearance GPUI observes and applying the result are shared
    /// by Alt+Shift+T and the settings dialog, so all three choices update
    /// `settings.theme`, the palette, the icon resolver and the GPUI theme in
    /// the same order.
    pub(super) fn apply_theme_choice(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        let system: ThemeMode = cx.window_appearance().into();
        let resolved = resolve_theme(choice, system);
        self.settings.theme_choice = choice;
        self.apply_theme_mode(resolved, choice == ThemeChoice::System, cx);
    }

    /// Temporarily preview a theme choice in the live UI without mutating
    /// `self.settings.theme_choice` (reverted on Settings Cancel).
    pub(super) fn preview_theme_choice(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        let system: ThemeMode = cx.window_appearance().into();
        let resolved = resolve_theme(choice, system);
        self.palette = AppPalette::for_choice(choice, resolved);
        self.system_icon_resolver
            .set_prefer_dark(resolved.is_dark());
        if choice == ThemeChoice::System {
            Theme::sync_system_appearance(None, cx);
        } else {
            Theme::change(resolved, None, cx);
        }
        cx.notify();
    }

    /// Undo an in-memory settings preview after a failed disk write (D13).
    /// Only the previewed fields (`theme`, `theme_choice`, `view`,
    /// `show_hidden`, `show_thumbnails`, `sort`, `column_prefs`, `keymap` and
    /// `terminal_command`) come back from `snapshot`; the disk-synced fields
    /// and the live-only fingerprint / failure Cells stay at the values the
    /// refused-save re-read installed (BI02/BH13, R2/BJ06/BJ07). The derived
    /// palette / icon resolver / GPUI theme are restored through the same
    /// `apply_theme_mode` entry point every theme change uses.
    pub(super) fn rollback_settings(&mut self, snapshot: Settings, cx: &mut Context<Self>) {
        let previous_mode = snapshot.theme;
        let was_system = snapshot.theme_choice == ThemeChoice::System;
        // AW02: `save_with_reason()` records the concrete failure (TooLarge /
        // Locked) in the LIVE settings, and a stale snapshot also flips its
        // `changed_on_disk` Cell. Restoring the pre-preview snapshot would
        // replace both Cells with stale values and degrade the status to the
        // generic message. The shared helper carries those Cells — plus the
        // pre-reload `load_fingerprint` — across the restore (R2/BG01/BJ06).
        // BJ07: it also keeps every non-preview field from `live`, so the disk
        // re-read is not undone by the stale snapshot.
        let restored = settings_restoring_preview_fields(&snapshot, &self.settings);
        self.settings = restored;
        self.keymap = KeyMap::from_settings(&self.settings);
        self.system_icon_resolver
            .set_prefer_default_app_icons(self.settings.use_default_app_icons);
        // The preview may have pinned the component theme with `Theme::change`;
        // restoring a System preference must keep following the OS. The flag
        // lets the same entry point handle that without a second sync block,
        // and clears any pending reload-resync (R2/BJ05).
        self.apply_theme_mode(previous_mode, was_system, cx);
    }

    /// Re-resolve the preference when the OS switches between light and dark.
    /// The observer is always installed (see `open_window`) but this is a
    /// no-op unless the persisted choice is `System`.
    pub(super) fn on_system_appearance_changed(&mut self, cx: &mut Context<Self>) {
        if self.settings.theme_choice != ThemeChoice::System {
            return;
        }
        let system: ThemeMode = cx.window_appearance().into();
        let resolved = resolve_theme(self.settings.theme_choice, system);
        if self.settings.theme == resolved {
            return;
        }
        // The choice is System here, so keep the component theme in sync too.
        self.apply_theme_mode(resolved, true, cx);
    }

    /// Cycle the persisted preference (Alt+Shift+T): Dark → Light → System →
    /// Dark. `Settings::theme` keeps the *resolved* mode for compatibility;
    /// `theme_choice` is what the next toggle starts from.
    pub(super) fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        // Snapshot before previewing: if the write fails, disk still holds the
        // old preference and the live UI must be put back to match it (D13).
        let snapshot = self.settings.clone();
        let choice = next_theme_choice(self.settings.theme_choice);
        self.apply_theme_choice(choice, cx);
        let saved = self.save_settings();
        if settings_write_needs_rollback(saved) {
            self.rollback_settings(snapshot, cx);
        }
        self.status = settings_write_status(
            &self.settings,
            saved,
            true,
            format!(
                "{STATUS_THEME_CHANGED_PREFIX}{}",
                theme_choice_label(choice)
            ),
        );
        cx.notify();
    }

    pub(super) fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {
        if self.view == ViewSource::Trash {
            // The trash list has its own pseudo-entry order: rewriting the
            // directory sort spec from its header would not sort anything.
            self.status = STATUS_TRASH_NO_SORT.to_string();
            cx.notify();
            return;
        }
        // Snapshot before previewing the sort: a failed write leaves disk at
        // the old spec, so both `settings.sort` and the visible order must be
        // put back to match it (D13/F05).
        let snapshot = self.settings.clone();
        let order = self.settings.sort.order().toggled(key);
        self.settings.sort = SortSpec::from_order(order);
        let saved = self.save_settings();
        if settings_write_needs_rollback(saved) {
            self.rollback_settings(snapshot, cx);
        } else {
            let keep = self.selected_entry().map(|entry| entry.path.clone());
            if self.view == ViewSource::Search {
                // Keep the search filters intact; a directory `rebuild_view` here
                // would discard them and `reload()` cannot restore them in Search
                // (finding 3).
                self.apply_search_filter(cx);
            } else {
                self.rebuild_view(keep);
            }
        }
        // `set_sort` has no success caption: keep the current status on a real
        // write, but make a skipped write visible instead of leaving an earlier
        // success status on the bar (F04/J01).
        let success = self.status.clone();
        self.status = settings_write_status(&self.settings, saved, true, success);
        cx.notify();
    }

    /// Create `新しいフォルダ` (or ` (2)`, ` (3)`, ...) off the UI thread.
    /// Name-collision probing and `create_dir` are both blocking I/O, so they
    /// run on the background executor; the UI only updates afterwards.
    pub(super) fn new_folder(&mut self, cx: &mut Context<Self>) {
        // BN02: the toolbar button is disabled outside Directory, but the row
        // and empty-area context menus (and the keyboard action) reach here
        // too. Keep one Directory guard at the action so a stale menu in
        // Trash/Search can never create a folder under the previous cwd.
        if self.view != ViewSource::Directory {
            // BN02: a keyboard-triggered NewFolder outside Directory used to be
            // silently ignored. Reuse the canonical directory-only refusal so
            // the status bar explains why nothing happened.
            self.status = STATUS_NEW_FOLDER_ONLY_DIRECTORY.to_string();
            cx.notify();
            return;
        }
        let dir = self.cwd.clone();
        let expected_dir = dir.clone();
        self.status = STATUS_FOLDER_CREATING.to_string();
        cx.notify();
        let task = cx.background_spawn(async move { create_unique_folder(&dir) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(path) => {
                        this.suppress_for(SELF_OP_SUPPRESS);
                        let name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_default();
                        if this.cwd == expected_dir {
                            this.status = format!("{STATUS_FOLDER_CREATED}: {name}");
                            this.pending_select = Some(path.clone());
                            // F6-34: creation and naming become one gesture.
                            // The next render starts the inline rename once
                            // the new folder is present in the loaded listing.
                            this.pending_rename = Some(path);
                            this.reload(cx);
                        } else {
                            this.status = format!(
                                "{STATUS_FOLDER_CREATED}: {}{STATUS_FOLDER_CREATED_ELSEWHERE_HINT}",
                                display_path(&path)
                            );
                        }
                    }
                    Err(error) => {
                        // BP06: `set_load_error` only replaces `LoadState`; the
                        // "フォルダを作成中…" caption would otherwise stay on the
                        // status bar forever after a failed create.
                        this.status = format!("{ERR_FOLDER_CREATE}: {error}");
                        this.set_load_error(format!("{ERR_FOLDER_CREATE}: {error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn copy_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(display_path(&path)));
        self.status = format!("{STATUS_PATH_COPIED}: {}", display_path(&path));
        cx.notify();
    }

    /// Replace the internal clipboard, advancing its generation so a running
    /// move cannot mistake this new slot for the one it started with.
    pub(super) fn replace_clipboard(&mut self, slot: Option<ClipboardSlot>) {
        self.clipboard = slot;
        self.clipboard_generation = self.clipboard_generation.wrapping_add(1);
    }

    /// Remember the selected entries for a later paste (Ctrl+C).
    pub(super) fn copy_selected(&mut self, cx: &mut Context<Self>) {
        let paths = self.action_paths();
        if paths.is_empty() {
            self.status = STATUS_NO_SELECTION.to_string();
            cx.notify();
            return;
        }
        let count = paths.len();
        let status = if count == 1 {
            format!(
                "コピーしました: {}（Ctrl+V で貼り付け）",
                display_path(&paths[0])
            )
        } else {
            format!("{count} 件をコピーしました（Ctrl+V で貼り付け）")
        };
        self.replace_clipboard(Some(ClipboardSlot { paths, cut: false }));
        self.status = status;
        cx.notify();
    }

    /// Remember the selected entries as move sources (Ctrl+X).
    pub(super) fn cut_selected(&mut self, cx: &mut Context<Self>) {
        let paths = self.action_paths();
        if paths.is_empty() {
            self.status = STATUS_NO_SELECTION.to_string();
            cx.notify();
            return;
        }
        let count = paths.len();
        let status = if count == 1 {
            format!(
                "切り取りました: {}（Ctrl+V で移動）",
                display_path(&paths[0])
            )
        } else {
            format!("{count} 件を切り取りました（Ctrl+V で移動）")
        };
        self.replace_clipboard(Some(ClipboardSlot { paths, cut: true }));
        self.status = status;
        cx.notify();
    }

    /// Claim the shared operation sentinel for a new background operation.
    ///
    /// All long-running actions go through here, so a trash confirmation, an
    /// undo or a rename can no longer bypass the exclusive guard used by paste
    /// and drop. `None` means another operation still owns the sentinel.
    pub(super) fn begin_op(&mut self, cx: &mut Context<Self>) -> Option<OpToken> {
        if self.op_task.is_some() {
            self.status = STATUS_OP_RUNNING.to_string();
            cx.notify();
            return None;
        }
        Some(install_op_token(&mut self.op_token, &mut self.op_cancel))
    }

    /// Whether `token` still identifies an active operation owning the sentinel.
    pub(super) fn is_current_op(&self, token: &OpToken) -> bool {
        op_is_active(self.op_token, &self.op_cancel, token)
    }

    /// Clear the sentinel only if `token` still owns it; a stale completion
    /// must not clear a newer operation's flag or drop its task handle.
    /// Returns `true` when the caller may apply its result.
    pub(super) fn finish_op(&mut self, token: &OpToken, had_progress: bool) -> bool {
        if !clear_op_token(self.op_token, &mut self.op_cancel, token) {
            return false;
        }
        self.op_task = None;
        if had_progress {
            self.op_progress = None;
        }
        true
    }

    /// Cancel the running operation, if any (Esc). Shared by every action on
    /// the `op_task` / `op_cancel` pipeline, not just paste.
    pub(super) fn cancel_op(&mut self, cx: &mut Context<Self>) {
        let Some(cancel) = &self.op_cancel else {
            return;
        };
        cancel.cancel();
        // AW09: cancelling a running operation must not leave the keymap or
        // preferences overlay open on top of it. Their inputs own Escape while
        // visible, so close them here as part of the same cancel transition.
        let had_dialog = self.close_modal_if(ModalKind::KeymapEditor, cx)
            || self.close_modal_if(ModalKind::SettingsUi, cx);
        if had_dialog {
            self.focus_list_on_next_render = true;
        }
        self.status = STATUS_CANCELLING.to_string();
        cx.notify();
    }

    /// Paste the internal clipboard into the current directory.
    ///
    /// Safety: the destination conflict policy is always
    /// [`ConflictPolicy::Rename`], so an existing file is never overwritten.
    /// The blocking copy/move runs on the background executor; the UI thread
    /// only applies the result. `Esc` cancels cooperatively.
    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(slot) = self.clipboard.clone() else {
            self.status = STATUS_NO_CLIPBOARD.to_string();
            cx.notify();
            return;
        };
        if self.op_task.is_some() {
            self.status = STATUS_OP_RUNNING.to_string();
            cx.notify();
            return;
        }

        let cwd = self.cwd.clone();
        let cut = slot.cut;

        // Drop missing sources and same-directory cut sources; keep the rest.
        let mut missing: Vec<PathBuf> = Vec::new();
        let mut same_dir = 0usize;
        let mut paths: Vec<PathBuf> = Vec::new();
        for path in slot.paths {
            // Only a confirmed NotFound is "missing"; an unreadable source
            // stays in `paths` so the transfer reports the real IO error.
            if classify_source_path(&path) == SourcePresence::Missing {
                missing.push(path);
                continue;
            }
            if cut && path.parent() == Some(cwd.as_path()) {
                same_dir += 1;
                continue;
            }
            paths.push(path);
        }
        if clipboard_all_sources_missing(missing.len(), paths.len(), same_dir) {
            self.replace_clipboard(None);
            self.status = format!("{}{STATUS_MISSING_COUNT_SUFFIX}", missing.len());
            self.reload(cx);
            return;
        }
        if paths.is_empty() {
            self.status = if same_dir > 0 {
                STATUS_SAME_DIRECTORY_NO_MOVE.to_string()
            } else {
                STATUS_NO_CLIPBOARD.to_string()
            };
            cx.notify();
            return;
        }

        // Z03: 混在ケースでは同フォルダのスキップも最終通知に残す。
        // 全件が同フォルダのときは上の専用 STATUS が返るため、ここに来る
        // `same_dir` は必ず「転送する項目がある」場合の一部である。
        let mut parts: Vec<(&str, usize)> = Vec::new();
        if !missing.is_empty() {
            parts.push((STATUS_SKIP_REASON_MISSING, missing.len()));
        }
        if same_dir > 0 {
            parts.push((STATUS_SKIP_REASON_SAME_DIRECTORY, same_dir));
        }
        let skip_notice = transfer_skip_notice(&parts);
        self.run_transfer(cwd.clone(), paths, cut, true, skip_notice, cx);
    }

    /// Copy (`cut == false`) or move (`cut == true`) `paths` into `destination`
    /// on the background executor.
    ///
    /// `skip_notice` is a pre-formatted final-status suffix (see
    /// [`transfer_skip_notice`]) for entries the caller filtered out before the
    /// transfer. It must be passed here: `status` is replaced by the progress
    /// message immediately below, so setting it at the call site would lose it.
    ///
    /// Safety: destinations always use [`ConflictPolicy::Rename`], so an
    /// existing file is never overwritten; `Esc` cancels cooperatively.
    pub(super) fn run_transfer(
        &mut self,
        destination: PathBuf,
        paths: Vec<PathBuf>,
        cut: bool,
        from_clipboard: bool,
        skip_notice: String,
        cx: &mut Context<Self>,
    ) {
        let Some(token) = self.begin_op(cx) else {
            return;
        };
        // BD01: snapshot the clipboard slot identity before the background
        // task starts. A Ctrl+C/X during the operation installs a new slot; the
        // completion must not discard it.
        let start_generation = self.clipboard_generation;
        let verb = if cut { "移動" } else { "コピー" };
        let target_prefix = if destination == self.cwd {
            String::new()
        } else {
            format!("「{}」へ ", display_path(&destination))
        };
        self.status = format!("{verb}{STATUS_OP_IN_PROGRESS_SUFFIX}");
        cx.notify();

        // Byte progress from the background copy/move is forwarded through a
        // channel and throttled to ~80 ms so the UI is not flooded with
        // notifications. The pump stops when the operation drops its sender.
        let (progress_tx, progress_rx) = async_channel::unbounded::<(u64, u64)>();
        let progress_verb = verb;
        let progress_token = token.clone();
        let task_cancel = token.cancel.clone();
        cx.spawn(async move |this, cx| {
            let mut last_report = Instant::now();
            let mut last_bytes = 0u64;
            // BB06: track whether *any* sample was forwarded. `done == 0` is no
            // longer mistaken for "first update" on every repeat, so a burst of
            // zero-byte move notifications is throttled like real progress.
            let mut emitted_any = false;
            while let Ok((done, total)) = progress_rx.recv().await {
                if !should_forward_progress(emitted_any, done, last_bytes, last_report.elapsed()) {
                    continue;
                }
                emitted_any = true;
                last_report = Instant::now();
                last_bytes = done;
                let _ = this.update(cx, |this, cx| {
                    // Ignore progress that arrives after this operation settled
                    // or lost the sentinel to a newer one (the final status
                    // message must not be overwritten).
                    if !this.is_current_op(&progress_token) {
                        return;
                    }
                    this.op_progress = Some((done, total));
                    this.status = transfer_progress_status(progress_verb, done, total);
                    cx.notify();
                });
            }
        })
        .detach();

        let destination_for_task = destination.clone();
        let destination_for_ui = destination.clone();
        let progress_tx_for_task = progress_tx.clone();
        let background = cx.background_spawn(async move {
            // BB16: pass the operation's cancellation flag so the size estimate
            // of a huge tree can be interrupted with Esc instead of pinning the
            // background executor until the walk finishes.
            let total_bytes = ops::total_bytes(&paths, &task_cancel);
            let _ = progress_tx_for_task.try_send((0, total_bytes));
            let mut total = OpStats::default();
            let mut first_error: Option<OpError> = None;
            let mut first_created: Option<PathBuf> = None;
            let mut offset = 0u64;
            for path in paths {
                if task_cancel.is_cancelled() {
                    first_error = Some(OpError::Cancelled);
                    break;
                }
                let base = offset;
                let tx = progress_tx_for_task.clone();
                let mut progress = move |bytes: u64| {
                    let _ = tx.try_send((base + bytes, total_bytes));
                };
                let result = if cut {
                    ops::move_entry(
                        &path,
                        &destination_for_task,
                        ConflictPolicy::Rename,
                        &task_cancel,
                        &mut progress,
                    )
                } else {
                    ops::copy_entry(
                        &path,
                        &destination_for_task,
                        ConflictPolicy::Rename,
                        &task_cancel,
                        &mut progress,
                    )
                };
                match result {
                    Ok(stats) => {
                        offset += stats.bytes;
                        total.files += stats.files;
                        total.dirs += stats.dirs;
                        total.bytes += stats.bytes;
                        total.skipped.extend(stats.skipped);
                        if first_created.is_none() {
                            first_created = stats.created.first().cloned();
                        }
                    }
                    Err(error) => {
                        let cancelled = matches!(error, OpError::Cancelled);
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                        if cancelled {
                            break;
                        }
                    }
                }
            }
            (total, first_error, first_created)
        });
        let task = cx.spawn(async move |this, cx| {
            let (stats, first_error, first_created) = background.await;
            let _ = this.update(cx, |this, cx| {
                if !this.finish_op(&token, true) {
                    return;
                }
                let cancelled = matches!(first_error, Some(OpError::Cancelled));
                let succeeded = stats.files + stats.dirs > 0;
                let level = transfer_log_level(&first_error, cancelled);
                // An error after at least one item was transferred is only a
                // partial failure; a total failure stays at error level.
                let level = if level == Level::ERROR && succeeded {
                    Level::WARN
                } else {
                    level
                };
                let outcome = if cancelled {
                    "cancelled"
                } else if first_error.is_none() {
                    "success"
                } else if succeeded {
                    "partial_failure"
                } else {
                    "failure"
                };
                // AV10: use the Japanese message that also surfaces the OS
                // reason held in a cause-carrying OpError, so the transfer log
                // does not silently drop errno detail that Fs errors show.
                let error_text = first_error
                    .as_ref()
                    .map(OpError::message_ja)
                    .unwrap_or_default();
                transfer_event!(
                    level,
                    op = verb,
                    outcome,
                    success = !cancelled && first_error.is_none(),
                    files = stats.files,
                    dirs = stats.dirs,
                    bytes = stats.bytes,
                    skipped = stats.skipped.len(),
                    error = %error_text,
                    "file operation finished"
                );
                // A cut/move clipboard may only be dropped when every source
                // was moved. `first_error` is consumed by the match below, so
                // snapshot that fact first (see the clipboard handling below).
                let fully_succeeded = first_error.is_none() && stats.skipped.is_empty();
                let status = match first_error {
                    Some(OpError::Cancelled) => STATUS_CANCELLED.to_string(),
                    Some(error) if succeeded => {
                        format!("{verb}{STATUS_PARTIAL_FAILURE_SUFFIX}{error}）")
                    }
                    Some(error) => format!("{verb}{STATUS_OP_FAILED_SUFFIX}: {error}"),
                    None => summarize_op(verb, &stats),
                };
                let status = format!("{status}{skip_notice}");
                this.suppress_for(SELF_OP_SUPPRESS);
                if from_clipboard
                    && should_clear_clipboard(
                        start_generation,
                        this.clipboard_generation,
                        cut,
                        fully_succeeded,
                    )
                {
                    // Only a fully completed move makes every source stale, and
                    // only when the user has not installed a new slot in the
                    // meantime. On cancel or partial failure some sources still
                    // exist; keep the slot so the user can retry. Reporting the
                    // exact remaining paths would need per-item results from
                    // the background task; the conservative full-success rule
                    // is the minimal safe choice.
                    this.replace_clipboard(None);
                }
                if let Some(dest) = first_created {
                    if destination_for_ui == this.cwd
                        && dest.parent() == Some(destination_for_ui.as_path())
                    {
                        this.pending_select = Some(dest);
                    }
                }
                this.status = format!("{target_prefix}{status}");
                this.reload(cx);
                if this.is_dual_pane() {
                    this.reload_secondary_pane(cx);
                }
                cx.notify();
            });
        });
        self.op_task = Some(task);
        cx.notify();
    }

    /// Copy files/directories dropped from the OS into the current directory.
    pub(super) fn drop_external(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.drop_external_into(self.cwd.clone(), paths, cx);
    }

    /// Copy paths dragged from another row (possibly a whole multi-selection)
    /// into `destination`. Internal drops reuse the OS-drop pipeline: always a
    /// copy with `Rename` conflicts, and Esc cancels the running transfer via
    /// the shared operation sentinel.
    pub(super) fn drop_internal_into(
        &mut self,
        paths: Vec<PathBuf>,
        destination: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let paths = internal_drop_paths(&paths, &destination);
        self.drop_external_into(destination, paths, cx);
    }

    /// Copy OS-dropped paths into `destination` (current directory, or the
    /// folder row they were dropped on).
    ///
    /// Safety: a drop is always a **copy** (never a move) and uses the same
    /// `ConflictPolicy::Rename` pipeline as paste, so nothing is overwritten.
    /// Drops are ignored in the trash/search views and while another
    /// operation is running; the destination must be an existing directory.
    pub(super) fn drop_external_into(
        &mut self,
        destination: PathBuf,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.view != ViewSource::Directory {
            self.status = STATUS_DROP_ONLY_DIRECTORY.to_string();
            cx.notify();
            return;
        }
        if self.op_task.is_some() {
            self.status = STATUS_OP_RUNNING.to_string();
            cx.notify();
            return;
        }
        if reject_drop_destination(std::fs::metadata(&destination)) {
            self.status = STATUS_DROP_NO_DESTINATION.to_string();
            cx.notify();
            return;
        }
        // BD08: OS drops must obey the same multi-selection rule as internal
        // drags (self / duplicate / ancestor-descendant removal). Calling the
        // common filter again after `drop_internal_into` is idempotent.
        let paths = transferable_drop_paths(&paths, &destination);
        let mut existing: Vec<PathBuf> = Vec::new();
        let mut missing = 0usize;
        let mut same = 0usize;
        let mut special = 0usize;
        for path in paths {
            // `symlink_metadata` sees broken links too and never follows them.
            // An EACCES stat failure is not "missing": keep the path so the
            // transfer surfaces the real error instead of losing the drop.
            let metadata = std::fs::symlink_metadata(&path);
            if source_presence(&metadata) == SourcePresence::Missing {
                missing += 1;
                continue;
            }
            if let Ok(link_metadata) = metadata {
                let file_type = link_metadata.file_type();
                if !file_type.is_symlink() && !file_type.is_file() && !file_type.is_dir() {
                    // Devices, sockets and FIFOs cannot be copied safely; skip
                    // them here instead of failing the whole transfer in
                    // `copy_recursive`.
                    special += 1;
                    continue;
                }
            }
            if path == destination {
                same += 1;
                continue;
            }
            existing.push(path);
        }
        if existing.is_empty() {
            self.status = if same > 0 {
                STATUS_DROP_SAME_DIRECTORY.to_string()
            } else if missing > 0 {
                STATUS_DROP_NOT_FOUND.to_string()
            } else if special > 0 {
                STATUS_SPECIAL_FILE_NO_COPY.to_string()
            } else {
                STATUS_DROP_EMPTY.to_string()
            };
            cx.notify();
            return;
        }
        let mut notices: Vec<(&str, usize)> = Vec::new();
        if missing > 0 {
            notices.push((STATUS_SKIP_REASON_MISSING, missing));
        }
        if special > 0 {
            notices.push((STATUS_SKIP_REASON_SPECIAL, special));
        }
        // Z03: 混在ドロップでは同フォルダのスキップも理由として残す。
        if same > 0 {
            notices.push((STATUS_SKIP_REASON_SAME_DIRECTORY, same));
        }
        // Pass the notices to `run_transfer`: assigning `status` here would be
        // overwritten by its immediate "コピー中…" update, and the skip reasons
        // would never reach the final status.
        let skip_notice = transfer_skip_notice(&notices);
        self.run_transfer(destination, existing, false, false, skip_notice, cx);
    }
}
