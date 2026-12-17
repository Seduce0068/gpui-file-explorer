// SPDX-License-Identifier: AGPL-3.0-or-later
//! Modal state accessors and bookmark label editor controllers for [`Explorer`].

use std::path::{Path, PathBuf};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::bookmark_ops::{
    bookmark_label_is_settable, bookmark_label_not_set_status, bookmark_label_rejection_reason,
    bookmark_label_set_rejection,
};
use crate::modals::{
    ActiveModal, FuzzyState, KeymapEditorState, LabelState, LocationState, ModalKind, PreviewState,
    PropsState, RenameState, TerminalCommandState,
};
use crate::properties::should_invalidate_props_read;
use crate::release_preview_image_asset;
use crate::settings_status::settings_write_status;
use crate::settings_ui::SettingsUiState;
use crate::Explorer;
use gfe_core::model::display_path;

impl Explorer {
    // --------------------------------------------------------- modal accessors

    pub(super) fn has_active_modal(&self) -> bool {
        self.active_modal.is_some()
    }

    pub(super) fn active_modal_kind(&self) -> Option<ModalKind> {
        self.active_modal.as_ref().map(ActiveModal::kind)
    }

    /// Replace the active modal exclusively, releasing any GPU image assets or
    /// background scan tasks owned by the outgoing modal (#46).
    ///
    /// Whenever the transition does not install a Properties modal, any
    /// in-flight properties metadata read is invalidated (`props_serial` bumped
    /// and `props_read_task` dropped) so a late completion cannot resurrect
    /// Properties and clobber the active modal.
    pub(super) fn set_active_modal(&mut self, next: Option<ActiveModal>, cx: &mut Context<Self>) {
        if should_invalidate_props_read(next.as_ref().map(ActiveModal::kind)) {
            self.props_serial = self.props_serial.wrapping_add(1);
            self.props_read_task = None;
        }
        if let Some(previous) = self.active_modal.take() {
            match previous {
                ActiveModal::Preview(mut prev) => {
                    release_preview_image_asset(&mut prev, cx);
                }
                ActiveModal::Properties(mut props) => {
                    if let Some(cancel) = props.size_cancel.take() {
                        cancel.cancel();
                    }
                    props.size_task = None;
                }
                ActiveModal::SettingsUi(prev) => {
                    // Revert any unsaved live-preview changes (theme / default-app
                    // icons) on every exit path (Cancel, Escape during in-flight op,
                    // or replacement by another modal). On Save, `self.settings` is
                    // already updated before closing the modal, so this is a no-op.
                    let persisted = self.settings.theme_choice;
                    if prev.theme_choice != persisted.as_str() {
                        self.apply_theme_choice(persisted, cx);
                    }
                    self.system_icon_resolver
                        .set_prefer_default_app_icons(self.settings.use_default_app_icons);
                }
                _ => {}
            }
        }
        self.active_modal = next;
    }

    pub(super) fn close_modal_if(&mut self, kind: ModalKind, cx: &mut Context<Self>) -> bool {
        if self.active_modal_kind() == Some(kind) {
            self.set_active_modal(None, cx);
            true
        } else {
            false
        }
    }

    pub(super) fn renaming(&self) -> Option<&RenameState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::Renaming(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn renaming_mut(&mut self) -> Option<&mut RenameState> {
        match self.active_modal.as_mut() {
            Some(ActiveModal::Renaming(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn label_editor(&self) -> Option<&LabelState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::LabelEditor(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn terminal_command_editor(&self) -> Option<&TerminalCommandState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::TerminalCommandEditor(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn terminal_command_editor_mut(&mut self) -> Option<&mut TerminalCommandState> {
        match self.active_modal.as_mut() {
            Some(ActiveModal::TerminalCommandEditor(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn keymap_editor(&self) -> Option<&KeymapEditorState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::KeymapEditor(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn keymap_editor_mut(&mut self) -> Option<&mut KeymapEditorState> {
        match self.active_modal.as_mut() {
            Some(ActiveModal::KeymapEditor(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn settings_ui(&self) -> Option<&SettingsUiState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::SettingsUi(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn settings_ui_mut(&mut self) -> Option<&mut SettingsUiState> {
        match self.active_modal.as_mut() {
            Some(ActiveModal::SettingsUi(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn fuzzy(&self) -> Option<&FuzzyState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::Fuzzy(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn fuzzy_mut(&mut self) -> Option<&mut FuzzyState> {
        match self.active_modal.as_mut() {
            Some(ActiveModal::Fuzzy(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn is_help_open(&self) -> bool {
        self.active_modal_kind() == Some(ModalKind::Help)
    }

    pub(super) fn location(&self) -> Option<&LocationState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::Location(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn location_mut(&mut self) -> Option<&mut LocationState> {
        match self.active_modal.as_mut() {
            Some(ActiveModal::Location(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn is_undo_history_open(&self) -> bool {
        self.active_modal_kind() == Some(ModalKind::UndoHistory)
    }

    pub(super) fn preview(&self) -> Option<&PreviewState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::Preview(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn preview_mut(&mut self) -> Option<&mut PreviewState> {
        match self.active_modal.as_mut() {
            Some(ActiveModal::Preview(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn properties(&self) -> Option<&PropsState> {
        match self.active_modal.as_ref() {
            Some(ActiveModal::Properties(state)) => Some(state),
            _ => None,
        }
    }

    pub(super) fn properties_mut(&mut self) -> Option<&mut PropsState> {
        match self.active_modal.as_mut() {
            Some(ActiveModal::Properties(state)) => Some(state),
            _ => None,
        }
    }

    /// Open the inline label editor for a directory row (F6-49).
    pub(super) fn open_label_editor(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.label_editor().is_some() {
            return;
        }
        let existing = self
            .settings
            .bookmark_label(&path)
            .unwrap_or("")
            .to_string();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(existing));
        let subscription = cx.subscribe(&input, |this, _input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.commit_label_editor(cx);
            }
        });
        let focus = input.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
        self.set_active_modal(
            Some(ActiveModal::LabelEditor(Box::new(LabelState {
                path,
                input,
                _subscription: subscription,
            }))),
            cx,
        );
        cx.notify();
    }

    /// Apply the typed label. A blank value removes the label, matching
    /// `Settings::set_bookmark_label`'s own contract (F6-49).
    pub(super) fn commit_label_editor(&mut self, cx: &mut Context<Self>) {
        let (path, value) = {
            let Some(editor) = self.label_editor() else {
                return;
            };
            (
                editor.path.clone(),
                editor.input.read(cx).value().to_string(),
            )
        };
        let label = value.trim().to_string();
        // A label needs a bookmark owner, otherwise validate() drops it on the
        // next load and the label silently disappears after a restart. The
        // "ラベルを設定…" menu entry is available for any directory, so
        // auto-bookmark a path that is not bookmarked yet. Clearing a label
        // never creates a bookmark.
        //
        // Validate first: an oversized/NUL label or a full label list would
        // otherwise leave a fresh bookmark behind with no label attached.
        let auto_bookmarked =
            if label.is_empty() || !bookmark_label_is_settable(&self.settings, &path, &label) {
                false
            } else {
                self.settings.ensure_bookmark_for_label(&path)
            };
        let changed = if label.is_empty() {
            self.settings.remove_bookmark_label(&path)
        } else {
            self.settings.set_bookmark_label(&path, &label)
        };
        // No label change means no `save()` call: keep the specific "not set" /
        // "could not set" caption instead of letting a read-only session mask it
        // with the generic read-only notice (I02).
        let attempted = changed || auto_bookmarked;
        let saved = if attempted {
            self.save_settings()
        } else {
            true
        };
        if auto_bookmarked {
            self.refresh_bookmarks();
        }
        self.close_label_editor(cx);
        self.status = settings_write_status(
            &self.settings,
            saved,
            attempted,
            if label.is_empty() {
                if changed {
                    format!("ラベルを削除しました: {}", display_path(&path))
                } else {
                    bookmark_label_not_set_status(&path)
                }
            } else if changed {
                format!("ラベルを設定しました: {label}（{}）", display_path(&path))
            } else {
                bookmark_label_set_rejection(
                    &path,
                    bookmark_label_rejection_reason(&self.settings, &path, &label),
                )
            },
        );
        cx.notify();
    }

    /// Remove a label directly from the row context menu (F6-49).
    pub(super) fn clear_bookmark_label(&mut self, path: &Path, cx: &mut Context<Self>) {
        let removed = self.settings.remove_bookmark_label(path);
        // An unchanged label never reaches `save()`; report the caller's own
        // "not set" caption verbatim (I02).
        let saved = if removed { self.save_settings() } else { true };
        self.status = settings_write_status(
            &self.settings,
            saved,
            removed,
            if removed {
                format!("ラベルを削除しました: {}", display_path(path))
            } else {
                bookmark_label_not_set_status(path)
            },
        );
        cx.notify();
    }

    pub(super) fn close_label_editor(&mut self, cx: &mut Context<Self>) {
        if self.close_modal_if(ModalKind::LabelEditor, cx) {
            // Dropping the editor also drops its focused input; hand focus back
            // to the list on the next render (commit / Esc / Cancel / delete
            // all funnel through here).
            self.restore_focus_next_frame();
            cx.notify();
        }
    }
}
