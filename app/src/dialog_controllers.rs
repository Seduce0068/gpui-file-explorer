// SPDX-License-Identifier: AGPL-3.0-or-later
//! Modal and overlay controller methods for `Explorer`: terminal command
//! settings, keymap settings, preview/thumbnails, location bar, fuzzy jump,
//! properties, and inline rename.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use gfe_core::model::{display_path, resolve_location_input, Entry};
use gfe_core::ops::CancelFlag;

use crate::fuzzy::*;
use crate::keymap::*;
use crate::modals::*;
use crate::ops;
use crate::preview;
use crate::properties::{
    read_properties_snapshot, should_apply_properties_read, PropertiesErrorReaction,
};
use crate::settings::Settings;
use crate::settings_nav::clear_dialog_error;
use crate::settings_status::{
    keymap_bind_caption, keymap_limit_status, keymap_unbind_caption,
    settings_editor_write_failure_reason, settings_validation_status,
    settings_write_needs_rollback, settings_write_status,
};
use crate::strings::*;
use crate::terminal::*;
use crate::thumbnails::*;
use crate::undo::UndoAction;
use crate::{Explorer, ViewSource, SELF_OP_SUPPRESS};

/// Whether `destination` already exists as a distinct entry, including a
/// dangling symlink that `Path::exists()` would miss.
fn rename_destination_conflicts(target: &Path, destination: &Path) -> bool {
    let same_file = matches!(
        (
            std::fs::canonicalize(target),
            std::fs::canonicalize(destination)
        ),
        (Ok(a), Ok(b)) if a == b
    );
    std::fs::symlink_metadata(destination).is_ok() && !same_file
}

impl Explorer {
    // ------------------------------------------------ terminal command settings

    /// Alt+T: open the terminal-command settings dialog, prefilled with the
    /// persisted command (or the platform default when none is configured).
    pub(super) fn open_terminal_command_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.terminal_command_editor().is_some() {
            return;
        }
        let current = self.settings.terminal_command.trim();
        let value = if current.is_empty() {
            Settings::default().terminal_command
        } else {
            current.to_string()
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let subscription =
            cx.subscribe(&input, |this, _input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    if let Some(editor) = this.terminal_command_editor_mut() {
                        if clear_dialog_error(&mut editor.error) {
                            cx.notify();
                        }
                    }
                }
                InputEvent::PressEnter { .. } => this.confirm_terminal_command(cx),
                _ => {}
            });
        let focus = input.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
        self.set_active_modal(
            Some(ActiveModal::TerminalCommandEditor(Box::new(
                TerminalCommandState {
                    input,
                    _subscription: subscription,
                    error: None,
                },
            ))),
            cx,
        );
        cx.notify();
    }

    pub(super) fn close_terminal_command_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_modal_if(ModalKind::TerminalCommandEditor, cx) {
            self.focus_handle.focus(window, cx);
            self.focus_list_on_next_render = true;
            cx.notify();
        }
    }

    /// Enter in the dialog: persist the normalized command, save settings,
    /// close the dialog and return focus to the list. Invalid input (oversized
    /// or containing control characters) keeps the dialog open with an error.
    pub(super) fn confirm_terminal_command(&mut self, cx: &mut Context<Self>) {
        let raw = {
            let Some(editor) = self.terminal_command_editor() else {
                return;
            };
            editor.input.read(cx).value().to_string()
        };
        let command = normalize_terminal_command(&raw).unwrap_or_default();
        // Snapshot before previewing the command: a failed write leaves disk at
        // the old value, so rollback restores the persisted command (D13).
        let snapshot = self.settings.clone();
        if !self.settings.set_terminal_command(&command) {
            self.set_terminal_command_error(STATUS_TERMINAL_COMMAND_INVALID, cx);
            return;
        }
        let saved = self.save_settings();
        if settings_write_needs_rollback(saved) {
            self.rollback_settings(snapshot, cx);
            // AZ04: keep the dialog open and show why the write failed. The
            // rolled-back settings no longer hold the typed command, so a bare
            // status-bar notice with a closed dialog would silently discard it.
            let reason = settings_editor_write_failure_reason(&self.settings, saved);
            self.set_terminal_command_error(&reason, cx);
            return;
        }
        self.close_modal_if(ModalKind::TerminalCommandEditor, cx);
        self.focus_list_on_next_render = true;
        self.status = settings_write_status(
            &self.settings,
            saved,
            true,
            if command.is_empty() {
                STATUS_TERMINAL_COMMAND_DISABLED.to_string()
            } else {
                format!("ターミナル起動コマンドを設定しました: {command}")
            },
        );
        cx.notify();
    }

    pub(super) fn set_terminal_command_error(&mut self, error: &str, cx: &mut Context<Self>) {
        if let Some(editor) = self.terminal_command_editor_mut() {
            editor.error = Some(error.to_string());
        }
        // AJ03: ダイアローグ内のエラーだけに留めず、設定カードと同じ
        // エラー接頭辞付きでステータスバーにもミラーする。これにより
        // status_color の赤分類が両経路で一貫して適用される。
        self.status = settings_validation_status(error);
        cx.notify();
    }

    // ------------------------------------------------------------ keymap settings

    /// Alt+K: open the keymap dialog, prefilled with an action name. The chord
    /// is typed after a space (`open_preview ctrl+shift+p`); raw key capture is
    /// deliberately avoided because GPUI's `key_down` is global and a modal
    /// input cannot claim arbitrary chords without stealing Escape / F1.
    pub(super) fn open_keymap_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.keymap_editor().is_some() {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).default_value("open_preview "));
        let subscription =
            cx.subscribe(&input, |this, _input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    if let Some(editor) = this.keymap_editor_mut() {
                        if clear_dialog_error(&mut editor.error) {
                            cx.notify();
                        }
                    }
                }
                InputEvent::PressEnter { .. } => this.confirm_keymap(cx),
                _ => {}
            });
        let focus = input.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
        self.set_active_modal(
            Some(ActiveModal::KeymapEditor(Box::new(KeymapEditorState {
                input,
                _subscription: subscription,
                error: None,
            }))),
            cx,
        );
        cx.notify();
    }

    pub(super) fn close_keymap_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_modal_if(ModalKind::KeymapEditor, cx) {
            self.focus_handle.focus(window, cx);
            self.focus_list_on_next_render = true;
            cx.notify();
        }
    }

    /// Enter in the dialog: parse `action chord` (bind) or `unbind action`
    /// (remove), apply it to the persisted overrides, save settings and rebuild
    /// the live table immediately. Invalid input keeps the dialog open with an
    /// error; Esc closes it.
    pub(super) fn confirm_keymap(&mut self, cx: &mut Context<Self>) {
        let raw = {
            let Some(editor) = self.keymap_editor() else {
                return;
            };
            editor.input.read(cx).value().to_string()
        };
        let Some(command) = parse_keymap_input(&raw) else {
            self.set_keymap_error(STATUS_KEYMAP_FORMAT_INVALID, cx);
            return;
        };
        // Snapshot before previewing the keymap change: a failed write leaves
        // disk at the old value, so rollback must restore both settings.keymap
        // and the derived live table (D13).
        let snapshot = self.settings.clone();
        // `attempted` records whether anything reached `save()`. Bind always
        // changes the overrides; unbind only does so when an override was really
        // removed (K02). Mirrors the `clear_bookmark_label` no-op pattern.
        let (status, attempted) = match command {
            KeymapInput::Bind { action, chord } => {
                if !upsert_keymap_override(&mut self.settings.keymap, &action, &chord) {
                    self.set_keymap_error(&keymap_limit_status(), cx);
                    return;
                }
                (keymap_bind_caption(&action, &chord), true)
            }
            KeymapInput::Unbind { action } => {
                let removed = remove_keymap_override(&mut self.settings.keymap, &action);
                (keymap_unbind_caption(removed, &action), removed)
            }
        };
        // Rebuild the live table so the change works without a restart, exactly
        // as a binding read from settings.json at startup would. Unbinding a
        // persisted override restores that action's default binding.
        self.keymap = KeyMap::from_settings(&self.settings);
        // A no-op unbind never reaches `save()`, so there is nothing to skip:
        // its own "解除する設定はありません" caption must survive instead of being
        // masked by STATUS_SETTINGS_READ_ONLY in a read-only session (K02).
        let saved = if attempted {
            self.save_settings()
        } else {
            true
        };
        if settings_write_needs_rollback(saved) {
            self.rollback_settings(snapshot, cx);
            // AZ04: same retry path as the terminal-command dialog and the
            // settings card: the concrete reason lives in `editor.error` while
            // the dialog stays open, instead of being lost on close.
            let reason = settings_editor_write_failure_reason(&self.settings, saved);
            self.set_keymap_error(&reason, cx);
            return;
        }
        self.close_modal_if(ModalKind::KeymapEditor, cx);
        self.focus_list_on_next_render = true;
        self.status = settings_write_status(&self.settings, saved, attempted, status);
        cx.notify();
    }

    pub(super) fn set_keymap_error(&mut self, error: &str, cx: &mut Context<Self>) {
        if let Some(editor) = self.keymap_editor_mut() {
            editor.error = Some(error.to_string());
        }
        // AJ03: 設定カードの検証エラーと同じく、ステータスバーにもミラーする。
        // ダイアログを閉じた後も理由が残り、赤 classified で表示される。
        self.status = settings_validation_status(error);
        cx.notify();
    }

    // ----------------------------------------------------------------- preview

    pub(super) fn open_preview_selected(&mut self, cx: &mut Context<Self>) {
        if self.view != ViewSource::Directory {
            self.status = STATUS_PREVIEW_ONLY_DIRECTORY.to_string();
            cx.notify();
            return;
        }
        let Some(entry) = self.entries.get(self.selected) else {
            return;
        };
        if entry.is_dir {
            self.status = STATUS_FOLDER_NO_PREVIEW.to_string();
            cx.notify();
            return;
        }
        if entry.is_symlink {
            self.status = STATUS_SYMLINK_NO_PREVIEW.to_string();
            cx.notify();
            return;
        }
        let path = entry.path.clone();
        let title = entry.name_text.clone();
        self.open_preview(path, title, cx);
    }

    /// Release every verified thumbnail (with asset eviction) and forget
    /// remembered failures. Called when the directory changes and when
    /// thumbnails are turned off; the generation bump makes loads still in
    /// flight for the old listing discard their result instead of
    /// repopulating a cache that was just cleared.
    pub(super) fn clear_thumbnail_caches(&mut self, cx: &mut Context<Self>) {
        self.thumbnail_generation = self.thumbnail_generation.wrapping_add(1);
        self.thumbnail_pending.clear();
        self.thumbnail_failed.clear();
        self.thumbnail_failed_order.clear();
        self.thumbnail_cache_order.clear();
        self.thumbnail_notify_task = None;
        for (_, cached) in self.thumbnail_cache.drain() {
            cached.remove_asset(cx);
        }
    }

    /// Coalesce thumbnail completion redraws into a single debounced `cx.notify()`
    /// so rapid scrolling does not trigger a redraw storm on every individual image.
    pub(super) fn schedule_thumbnail_notify(&mut self, cx: &mut Context<Self>) {
        if self.thumbnail_notify_task.is_some() {
            return;
        }
        let timer = cx.background_executor().timer(THUMBNAIL_NOTIFY_DEBOUNCE);
        let task = cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| {
                this.thumbnail_notify_task = None;
                cx.notify();
            });
        });
        self.thumbnail_notify_task = Some(task);
    }

    /// Verified, downsampled thumbnail for `entry` (#45), or `None` while
    /// loading/failed/throttled (the row then renders its generic icon fallback).
    ///
    /// First sight of a file version acquires one slot (capped at
    /// [`MAX_CONCURRENT_THUMBNAIL_LOADS`]) and spawns one background load
    /// through `preview::read_thumbnail_image` — enforcing the byte cap,
    /// `O_NOFOLLOW`, content sniffing, declared-dimension pixel cap, and
    /// background downsampling to `<= 128x128` px — then caches the compact
    /// image by [`ThumbnailKey`]. When all slots are busy during fast scrolling,
    /// off-screen rows are skipped until a slot frees and the debounced notify
    /// re-renders only the currently visible rows.
    pub(super) fn thumbnail_image_for(
        &mut self,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> Option<Arc<gpui_kit::Image>> {
        let key = thumbnail_key(entry);
        if let Some(image) = self.thumbnail_cache.get(&key) {
            let image = image.clone();
            thumbnail_order_touch(&mut self.thumbnail_cache_order, &key);
            return Some(image);
        }
        if self.thumbnail_pending.contains(&key) || self.thumbnail_failed.contains(&key) {
            return None;
        }
        let format = preview::image_format_for_name(&entry.name_text)?;
        if !try_acquire_thumbnail_slot(&self.thumbnail_inflight, MAX_CONCURRENT_THUMBNAIL_LOADS) {
            return None;
        }
        let slot_guard = ThumbnailSlotGuard(self.thumbnail_inflight.clone());
        let path = entry.path.clone();
        let generation = self.thumbnail_generation;
        let svg_renderer = cx.svg_renderer();
        self.thumbnail_pending.insert(key.clone());
        let background = cx.background_spawn(async move {
            let _slot = slot_guard;
            preview::read_thumbnail_image(&path, format, preview::MAX_IMAGE_BYTES, svg_renderer)
        });
        cx.spawn(async move |this, cx| {
            let result = background.await;
            let _ = this.update(cx, |this, cx| {
                match thumbnail_completion_action(
                    generation,
                    this.thumbnail_generation,
                    this.settings.show_thumbnails,
                ) {
                    ThumbnailCompletionAction::DiscardSilent => return,
                    ThumbnailCompletionAction::DiscardAndNotify => {
                        this.schedule_thumbnail_notify(cx);
                        return;
                    }
                    ThumbnailCompletionAction::ApplyAndNotify => {}
                }
                this.thumbnail_pending.remove(&key);
                match result {
                    Ok(image) => {
                        let displaced = thumbnail_cache_insert_bounded(
                            &mut this.thumbnail_cache,
                            &mut this.thumbnail_cache_order,
                            key,
                            Arc::new(gpui_kit::Image::from_bytes(image.format, image.bytes)),
                            MAX_THUMBNAIL_CACHE_ENTRIES,
                        );
                        for cached in displaced {
                            cached.remove_asset(cx);
                        }
                    }
                    Err(_) => {
                        thumbnail_failed_insert_bounded(
                            &mut this.thumbnail_failed,
                            &mut this.thumbnail_failed_order,
                            key,
                            MAX_THUMBNAIL_FAILED_ENTRIES,
                        );
                    }
                }
                this.schedule_thumbnail_notify(cx);
            });
        })
        .detach();
        None
    }

    /// Read a text or image preview on the background executor (bounded,
    /// read-only). Known image extensions load as an image, everything else
    /// as text.
    pub(super) fn open_preview(&mut self, path: PathBuf, title: String, cx: &mut Context<Self>) {
        let image_format = preview::image_format_for_name(&title);
        let serial = self.preview_serial.wrapping_add(1);
        self.preview_serial = serial;
        let expected_path = path.clone();
        // The previous preview's decoded image (or any other active modal) is
        // evicted and cleaned up by `set_active_modal` (BC04/#46).
        self.set_active_modal(
            Some(ActiveModal::Preview(Box::new(PreviewState {
                path: path.clone(),
                serial,
                title,
                loading: true,
                text: None,
                image_asset: None,
                error: None,
                truncated: false,
                size: 0,
                task: None,
            }))),
            cx,
        );
        cx.notify();
        let background = cx.background_spawn(async move {
            match image_format {
                Some(format) => {
                    preview::read_image_preview(&path, format, preview::MAX_IMAGE_BYTES)
                        .map(|image| (Some(image), None))
                }
                None => {
                    let read = preview::read_preview(&path, preview::MAX_PREVIEW_BYTES)?;
                    Ok((None, Some(read)))
                }
            }
        });
        let task = cx.spawn(async move |this, cx| {
            let result = background.await;
            let _ = this.update(cx, |this, cx| {
                let preview_report = this.debug.preview_report;
                let Some(preview) = this.preview_mut() else {
                    return;
                };
                // Consecutive navigation replaces the overlay quickly. A read
                // from an older file must never paint over the newer one.
                if preview.serial != serial || preview.path != expected_path {
                    return;
                }
                preview.loading = false;
                preview.task = None;
                if preview_report {
                    match &result {
                        Ok((Some(image), _)) => eprintln!(
                            "preview-report: ok kind=image format={:?} bytes={}",
                            image.format,
                            image.bytes.len()
                        ),
                        Ok((None, Some(read))) => eprintln!(
                            "preview-report: ok kind=text bytes={} truncated={} chars={}",
                            read.size,
                            read.truncated,
                            read.text.chars().count()
                        ),
                        Ok((None, None)) => {
                            eprintln!("preview-report: ok kind=unknown")
                        }
                        Err(error) => eprintln!("preview-report: error {error}"),
                    }
                }
                match result {
                    Ok((image, text)) => {
                        // Create the asset exactly once and keep it in the
                        // PreviewState so subsequent renders reuse the same
                        // decoded image instead of allocating a new source.
                        let new_asset = image.as_ref().map(|image| {
                            Arc::new(gpui_kit::Image::from_bytes(
                                image.format,
                                image.bytes.clone(),
                            ))
                        });
                        if let Some(image) = &image {
                            preview.size = image.bytes.len() as u64;
                        }
                        if let Some(old) = preview.image_asset.take() {
                            old.remove_asset(cx);
                        }
                        preview.image_asset = new_asset;
                        if let Some(read) = text {
                            preview.truncated = read.truncated;
                            preview.size = read.size;
                            preview.text = Some(read.text);
                        }
                    }
                    Err(error) => preview.error = Some(error),
                }
                cx.notify();
            });
        });
        if let Some(preview) = self.preview_mut() {
            preview.task = Some(task);
        }
    }

    pub(super) fn close_preview(&mut self, cx: &mut Context<Self>) {
        self.close_modal_if(ModalKind::Preview, cx);
        self.focus_list_on_next_render = true;
        cx.notify();
    }

    /// Move to the next/previous previewable file (F6-34). Folders and symlinks
    /// are skipped; the list selection follows so closing the overlay leaves
    /// the cursor on the file that was last shown.
    pub(super) fn move_preview(&mut self, delta: isize, cx: &mut Context<Self>) {
        let current = self.preview().and_then(|preview| {
            self.entries
                .iter()
                .position(|entry| entry.path == preview.path)
        });
        let Some(index) = preview::step_preview_index(&self.entries, current, delta) else {
            return;
        };
        let entry = &self.entries[index];
        let path = entry.path.clone();
        let title = entry.name_text.clone();
        self.select_single_index(index, cx);
        self.open_preview(path, title, cx);
    }

    /// Open the previewed file in a new tab (F6-34): tabs hold directories, so
    /// the file's parent becomes the new tab and the file is selected there.
    pub(super) fn preview_open_in_new_tab(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.preview().map(|preview| preview.path.clone()) else {
            return;
        };
        let Some(parent) = preview::preview_parent(&path).map(Path::to_path_buf) else {
            self.status = format!("{STATUS_FILE_NO_NEW_TAB_PREFIX}{STATUS_CANNOT_OPEN_SUFFIX}");
            cx.notify();
            return;
        };
        if !parent.is_dir() {
            self.status = format!("{STATUS_PATH_GONE}: {}", display_path(&parent));
            cx.notify();
            return;
        }
        if !self.try_new_tab(cx) {
            return;
        }
        self.sync_active_tab();
        self.tabs.new_tab(parent.clone());
        let tab = self.tabs.active().clone();
        self.close_preview(cx);
        let saved = self.load_tab(tab, cx);
        // `load_tab` clears pending selection; set it afterwards so the file
        // that was previewed is focused in the freshly opened tab.
        self.pending_select = Some(path);
        self.status = settings_write_status(
            &self.settings,
            saved,
            true,
            format!("新しいタブで開きました: {}", display_path(&parent)),
        );
        cx.notify();
    }

    // ---------------------------------------------------------------- location

    /// Open the Ctrl+L location bar with the current path prefilled.
    pub(super) fn open_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != ViewSource::Directory {
            self.status = STATUS_LOCATION_ONLY_DIRECTORY.to_string();
            cx.notify();
            return;
        }
        if let Some(location) = self.location() {
            let focus = location.input.read(cx).focus_handle(cx).clone();
            focus.focus(window, cx);
            return;
        }
        let value = display_path(&self.cwd);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let subscription =
            cx.subscribe(&input, |this, _input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    if let Some(location) = this.location_mut() {
                        if clear_dialog_error(&mut location.error) {
                            cx.notify();
                        }
                    }
                }
                InputEvent::PressEnter { .. } => this.confirm_location(cx),
                _ => {}
            });
        let focus = input.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
        self.set_active_modal(
            Some(ActiveModal::Location(Box::new(LocationState {
                input,
                _subscription: subscription,
                error: None,
            }))),
            cx,
        );
        cx.notify();
    }

    pub(super) fn close_location(&mut self, cx: &mut Context<Self>) {
        self.close_modal_if(ModalKind::Location, cx);
        self.focus_list_on_next_render = true;
        cx.notify();
    }

    pub(super) fn confirm_location(&mut self, cx: &mut Context<Self>) {
        let Some(location) = self.location() else {
            return;
        };
        let value = location.input.read(cx).value().to_string();
        let home = dirs::home_dir();
        let resolved = match resolve_location_input(&self.cwd, &value, home.as_deref()) {
            Ok(path) => path,
            Err(error) => {
                self.set_location_error(error, cx);
                return;
            }
        };
        if !resolved.is_dir() {
            self.set_location_error(
                format!("{STATUS_NOT_DIRECTORY}: {}", display_path(&resolved)),
                cx,
            );
            return;
        }
        self.close_modal_if(ModalKind::Location, cx);
        self.focus_list_on_next_render = true;
        self.navigate_to(resolved, cx);
    }

    pub(super) fn set_location_error(&mut self, error: String, cx: &mut Context<Self>) {
        if let Some(location) = self.location_mut() {
            location.error = Some(error);
        }
        cx.notify();
    }

    // -------------------------------------------------------------- fuzzy jump

    /// Ctrl+P: build the candidate list from cached state and open the overlay.
    /// No filesystem walk happens here; only confirming a candidate navigates.
    pub(super) fn open_fuzzy_jump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != ViewSource::Directory {
            self.status = STATUS_FUZZY_JUMP_ONLY_DIRECTORY.to_string();
            cx.notify();
            return;
        }
        if self.fuzzy().is_some() {
            return;
        }
        let candidates = self.build_fuzzy_candidates();
        let results = rank_fuzzy(&candidates, "", FUZZY_MAX_RESULTS);
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("ファイル名／フォルダ名で{FUZZY_JUMP_LABEL}…"))
        });
        let subscription =
            cx.subscribe(&input, |this, input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let query = input.read(cx).value().to_string();
                    this.apply_fuzzy_query(&query, cx);
                }
                InputEvent::PressEnter { .. } => this.confirm_fuzzy(cx),
                _ => {}
            });
        let focus = input.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
        self.set_active_modal(
            Some(ActiveModal::Fuzzy(Box::new(FuzzyState {
                input,
                _subscription: subscription,
                candidates,
                results,
                selected: 0,
            }))),
            cx,
        );
        cx.notify();
    }

    /// Projection of the cached tabs / bookmarks / recent / ancestors /
    /// entries into ranked-overlay candidates. Pure except for reading the
    /// already-in-memory `Explorer` fields (F6-51).
    pub(super) fn build_fuzzy_candidates(&self) -> Vec<FuzzyCandidate> {
        let labels: Vec<(PathBuf, String)> = self
            .bookmarks
            .iter()
            .filter_map(|path| {
                self.settings
                    .bookmark_label(path)
                    .map(|label| (path.clone(), label.to_string()))
            })
            .collect();
        let tabs: Vec<PathBuf> = self.tabs.tabs().iter().map(|tab| tab.cwd.clone()).collect();
        fuzzy_candidates(
            &self.cwd,
            &tabs,
            &self.bookmarks,
            &self.recent,
            &self.entries,
            &labels,
        )
    }

    pub(super) fn close_fuzzy(&mut self, cx: &mut Context<Self>) {
        self.close_modal_if(ModalKind::Fuzzy, cx);
        self.focus_list_on_next_render = true;
        cx.notify();
    }

    pub(super) fn apply_fuzzy_query(&mut self, query: &str, cx: &mut Context<Self>) {
        if let Some(fuzzy) = self.fuzzy_mut() {
            fuzzy.results = rank_fuzzy(&fuzzy.candidates, query, FUZZY_MAX_RESULTS);
            fuzzy.selected = 0;
        }
        cx.notify();
    }

    pub(super) fn move_fuzzy_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(fuzzy) = self.fuzzy_mut() {
            if fuzzy.results.is_empty() {
                return;
            }
            let len = fuzzy.results.len() as isize;
            fuzzy.selected = ((fuzzy.selected as isize + delta).rem_euclid(len)) as usize;
        }
        cx.notify();
    }

    /// Enter: confirm the highlighted candidate. The path is cloned first so
    /// the `self.fuzzy` borrow ends before navigation mutates `self`.
    pub(super) fn confirm_fuzzy(&mut self, cx: &mut Context<Self>) {
        let path = {
            let Some(fuzzy) = self.fuzzy() else {
                return;
            };
            let Some(index) = fuzzy.results.get(fuzzy.selected) else {
                return;
            };
            let Some(candidate) = fuzzy.candidates.get(*index) else {
                return;
            };
            candidate.path.clone()
        };
        self.confirm_fuzzy_path(path, cx);
    }

    /// Navigate to a chosen candidate. Files reveal themselves by selecting
    /// the row in their parent directory (the same mechanism as "new folder"),
    /// so no external application is launched from a jump.
    pub(super) fn confirm_fuzzy_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.close_modal_if(ModalKind::Fuzzy, cx);
        self.focus_list_on_next_render = true;
        if path.is_dir() {
            self.navigate_to(path.clone(), cx);
            self.status = format!("{FUZZY_JUMP_LABEL}: {}", display_path(&path));
        } else if let Some(parent) = path.parent() {
            let parent = parent.to_path_buf();
            if parent.is_dir() {
                self.navigate_to(parent, cx);
                // `set_cwd` clears the pending selection, so set it afterwards.
                self.pending_select = Some(path.clone());
                self.status = format!("{FUZZY_JUMP_LABEL}: {}", display_path(&path));
            } else {
                self.status = format!("{STATUS_PATH_GONE}: {}", display_path(&path));
            }
        } else {
            self.status = format!("{STATUS_PATH_GONE}: {}", display_path(&path));
        }
        cx.notify();
    }

    // -------------------------------------------------------------------- help

    // -------------------------------------------------------------- properties

    /// Open the read-only properties dialog for `path`.
    ///
    /// The blocking metadata reads run on the background executor; only the
    /// finished snapshot is applied here (never from render).
    pub(super) fn open_properties(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.open_properties_impl(path, cx, false);
    }

    /// Debug-hook variant: kick off the recursive size scan as soon as the
    /// metadata snapshot lands, preserving the old synchronous hand-off to
    /// `start_dir_size` without blocking the UI thread.
    pub(super) fn open_properties_with_size(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.open_properties_impl(path, cx, true);
    }

    pub(super) fn open_properties_impl(
        &mut self,
        path: PathBuf,
        cx: &mut Context<Self>,
        start_size: bool,
    ) {
        // Every open and close bumps the serial. A metadata read from a
        // superseded open must not resurrect the dialog, overwrite a newer
        // snapshot, or fire a late status/reload from its error path.
        let serial = self.props_serial.wrapping_add(1);
        self.props_serial = serial;
        // Dropping the previous waiter cancels its pending read as well.
        self.props_read_task = None;

        let read_path = path.clone();
        let background = cx.background_spawn(async move { read_properties_snapshot(&read_path) });
        let task = cx.spawn(async move |this, cx| {
            let result = background.await;
            let _ = this.update(cx, |this, cx| {
                if !should_apply_properties_read(this.props_serial, serial) {
                    return;
                }
                let snapshot = match result {
                    Ok(snapshot) => snapshot,
                    Err(error) => {
                        let reaction = PropertiesErrorReaction::for_error(&error);
                        let (status, reload) = reaction.apply(&path, &error);
                        this.status = status;
                        // A permission failure or any other io error must not
                        // discard the visible listing (only a gone path does).
                        if reload {
                            this.reload(cx);
                        }
                        return;
                    }
                };
                let kind = if snapshot.is_symlink {
                    "シンボリックリンク"
                } else if snapshot.is_dir {
                    "フォルダ"
                } else {
                    "ファイル"
                };
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| display_path(&path));
                // Reopening (possibly for a different path) or replacing any
                // other modal cancels prior tasks via `set_active_modal`.
                this.set_active_modal(
                    Some(ActiveModal::Properties(Box::new(PropsState {
                        name,
                        path,
                        kind,
                        is_dir: snapshot.is_dir,
                        size: snapshot.size,
                        modified: snapshot.modified,
                        permissions: snapshot.permissions,
                        symlink_target: snapshot.symlink_target,
                        size_loading: false,
                        dir_size: None,
                        size_task: None,
                        size_cancel: None,
                    }))),
                    cx,
                );
                if start_size {
                    this.start_dir_size(cx);
                }
                cx.notify();
            });
        });
        // Keep the waiter alive until the read lands; a later open replaces it
        // and a close drops it, cancelling any superseded read.
        self.props_read_task = Some(task);
    }

    pub(super) fn open_selected_properties(&mut self, cx: &mut Context<Self>) {
        if self.view != ViewSource::Directory {
            self.status = STATUS_PROPERTIES_ONLY_DIRECTORY.to_string();
            cx.notify();
            return;
        }
        let Some(entry) = self.entries.get(self.selected) else {
            return;
        };
        self.open_properties(entry.path.clone(), cx);
    }

    pub(super) fn close_properties(&mut self, cx: &mut Context<Self>) {
        // Invalidate any in-flight metadata read first: its late completion
        // must not resurrect the dialog or trigger a status/reload after close.
        self.props_serial = self.props_serial.wrapping_add(1);
        self.props_read_task = None;
        self.close_modal_if(ModalKind::Properties, cx);
        cx.notify();
    }

    /// Calculate a directory's recursive size on the background executor.
    /// Read-only; symlinks are not followed; closing the dialog cancels it.
    pub(super) fn start_dir_size(&mut self, cx: &mut Context<Self>) {
        let Some(props) = self.properties() else {
            return;
        };
        if !props.is_dir || props.size_loading {
            return;
        }
        let path = props.path.clone();
        let check_path = path.clone();
        let cancel = Arc::new(CancelFlag::new());
        let scan_cancel = cancel.clone();
        if let Some(props) = self.properties_mut() {
            props.size_loading = true;
            props.dir_size = None;
            props.size_cancel = Some(cancel.clone());
        }
        cx.notify();
        let background = cx.background_spawn(async move { ops::dir_stats(&path, &cancel) });
        let task = cx.spawn(async move |this, cx| {
            let stats = background.await;
            let _ = this.update(cx, |this, cx| {
                let Some(props) = this.properties_mut() else {
                    return;
                };
                // Only the scan still represented by the current state may
                // write back. If the dialog was closed/reopened for another
                // file (or a fresh scan replaced this one), these stats are
                // stale and must not clobber the current snapshot/task.
                let current = props.path == check_path
                    && props
                        .size_cancel
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, &scan_cancel));
                if !current {
                    return;
                }
                props.size_loading = false;
                props.size_task = None;
                props.size_cancel = None;
                props.dir_size = Some(stats);
                cx.notify();
            });
        });
        if let Some(props) = self.properties_mut() {
            props.size_task = Some(task);
        }
    }

    // ------------------------------------------------------------------ rename

    /// Open the inline rename dialog for the selected entry (F2 / menu).
    pub(super) fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming().is_some() {
            return;
        }
        // A manual F2 (or a debug hook) satisfies any queued post-creation
        // rename too; never fire a second dialog on a later render.
        self.pending_rename = None;
        let Some(entry) = self.entries.get(self.selected) else {
            return;
        };
        let target = entry.path.clone();
        let original = entry.name_text.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(original.clone()));
        let subscription =
            cx.subscribe(&input, |this, _input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    if let Some(rename) = this.renaming_mut() {
                        if clear_dialog_error(&mut rename.error) {
                            cx.notify();
                        }
                    }
                }
                InputEvent::PressEnter { .. } => this.confirm_rename(cx),
                _ => {}
            });
        let focus = input.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
        self.set_active_modal(
            Some(ActiveModal::Renaming(Box::new(RenameState {
                target,
                original,
                input,
                _subscription: subscription,
                error: None,
                op: None,
            }))),
            cx,
        );
        cx.notify();
    }

    /// Validate the typed name and rename on the background executor.
    ///
    /// Safety: the new name is validated, an existing destination is rejected
    /// before spawning, and the engine refuses to overwrite. On error the
    /// dialog stays open and the original file is untouched.
    pub(super) fn confirm_rename(&mut self, cx: &mut Context<Self>) {
        if self.op_task.is_some() {
            self.status = STATUS_OP_RUNNING.to_string();
            cx.notify();
            return;
        }
        let Some(rename) = self.renaming() else {
            return;
        };
        let value = rename.input.read(cx).value().to_string();
        let target = rename.target.clone();
        let original = rename.original.clone();
        if value == original {
            self.close_rename(cx);
            return;
        }
        if let Err(error) = ops::validate_file_name(&value) {
            self.set_rename_error(&error.to_string(), cx);
            return;
        }
        let Some(parent) = target.parent().map(|parent| parent.to_path_buf()) else {
            self.set_rename_error(STATUS_RENAME_NO_PARENT, cx);
            return;
        };
        let destination = parent.join(&value);
        if rename_destination_conflicts(&target, &destination) {
            self.set_rename_error(
                &format!("{STATUS_RENAME_EXISTS_PREFIX}{}", destination.display()),
                cx,
            );
            return;
        }

        let Some(token) = self.begin_op(cx) else {
            return;
        };
        // Record ownership so Esc on this dialog cancels only this op, never
        // an unrelated transfer that happened to be running when F2 was hit.
        if let Some(rename) = self.renaming_mut() {
            rename.op = Some(token.clone());
        }
        self.status = format!("名前を変更しています…{STATUS_CANCEL_HINT}");
        cx.notify();
        let rename_source = target.clone();
        let cancel = token.cancel.clone();
        let background = cx.background_spawn(async move {
            if cancel.is_cancelled() {
                None
            } else {
                Some(ops::rename_entry(&rename_source, &value))
            }
        });
        let rename_original = target;
        let task = cx.spawn(async move |this, cx| {
            let result = background.await;
            let _ = this.update(cx, |this, cx| {
                if !this.finish_op(&token, false) {
                    return;
                }
                match result {
                    Some(Ok(new_path)) => {
                        this.suppress_for(SELF_OP_SUPPRESS);
                        tracing::info!(
                            op = "rename",
                            path = %display_path(&new_path),
                            "file operation completed"
                        );
                        this.undo.push(UndoAction::Rename {
                            from: rename_original,
                            to: new_path.clone(),
                        });
                        this.status = format!(
                            "{STATUS_RENAME_SAVED_PREFIX}{} → {}",
                            original,
                            new_path
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        );
                        this.pending_select = Some(new_path);
                        this.close_rename(cx);
                        this.reload(cx);
                        this.restore_focus_next_frame();
                    }
                    None => {
                        this.status = STATUS_CANCELLED.to_string();
                        this.close_rename(cx);
                    }
                    Some(Err(error)) => {
                        this.set_rename_error(&format!("{STATUS_RENAME_FAILED}: {error}"), cx);
                        // AM01: ステータスのミラーは set_rename_error に一本化する。
                    }
                }
                cx.notify();
            });
        });
        self.op_task = Some(task);
    }

    pub(super) fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Esc must also stop a rename that was already submitted and is now
        // running in the background, not merely close the dialog. Only cancel
        // when this dialog still owns the active op token: Esc on a dialog
        // that never submitted (or whose rename already settled) must not
        // abort an unrelated transfer.
        let owns_op = self
            .renaming()
            .and_then(|rename| rename.op.as_ref())
            .is_some_and(|token| self.is_current_op(token));
        if owns_op {
            self.cancel_op(cx);
        }
        if self.close_modal_if(ModalKind::Renaming, cx) {
            self.focus_handle.focus(window, cx);
            cx.notify();
        }
    }

    pub(super) fn close_rename(&mut self, cx: &mut Context<Self>) {
        if self.close_modal_if(ModalKind::Renaming, cx) {
            // The dialog's input is dropped here; schedule focus restoration
            // so the unchanged-name and cancelled paths don't leave focus on
            // a destroyed input (the success path schedules it as well).
            self.restore_focus_next_frame();
            cx.notify();
        }
    }

    pub(super) fn set_rename_error(&mut self, message: &str, cx: &mut Context<Self>) {
        if let Some(rename) = self.renaming_mut() {
            rename.error = Some(message.to_string());
        }
        // AM01: 同期的な入力検証エラーも設定カードと同じくステータスバーへ
        // ミラーする。ミラーしないとダイアログが赤いまま前回の成功 green が
        // 残り、表示が矛盾する（非同期失敗は既に STATUS_RENAME_FAILED を
        // 設定していたが、同期側が欠けていた）。
        self.status = settings_validation_status(message);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::rename_destination_conflicts;
    use std::fs;
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-dialog-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rename_destination_conflict_detects_broken_symlink_and_same_file() {
        let dir = scratch("rename-conflict");
        let target = dir.join("a.txt");
        fs::write(&target, b"a").unwrap();

        let free = dir.join("free.txt");
        assert!(!rename_destination_conflicts(&target, &free));
        assert!(!rename_destination_conflicts(&target, &target));

        #[cfg(unix)]
        {
            let broken = dir.join("broken.txt");
            std::os::unix::fs::symlink(dir.join("missing-target"), &broken).unwrap();
            assert!(
                !broken.exists(),
                "dangling symlink must not report exists()"
            );
            assert!(
                rename_destination_conflicts(&target, &broken),
                "a dangling symlink destination must be rejected as occupied"
            );
        }

        fs::write(&free, b"free").unwrap();
        assert!(rename_destination_conflicts(&target, &free));
        let _ = fs::remove_dir_all(&dir);
    }
}
