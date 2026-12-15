// SPDX-License-Identifier: AGPL-3.0-or-later
//! Modal dialog state structs and unified `ActiveModal` enum extracted from
//! `main.rs` (Issue #46).

use crate::fuzzy::FuzzyCandidate;
use crate::settings_ui::SettingsUiState;
use crate::{ops, OpToken};
use gfe_core::ops::CancelFlag;
use gpui_kit::component::input::InputState;
use gpui_kit::{App, Entity, Subscription, Task};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

/// Inline rename dialog state. Dropping it closes the dialog and drops the
/// input subscription.
pub(crate) struct RenameState {
    pub(crate) target: PathBuf,
    pub(crate) original: String,
    pub(crate) input: Entity<InputState>,
    /// Keeps the `InputEvent::Change` / `PressEnter` subscription alive while open.
    pub(crate) _subscription: Subscription,
    pub(crate) error: Option<String>,
    /// Op token claimed by `confirm_rename`, if this dialog submitted a rename
    /// that is still running. Esc only cancels an op this dialog actually owns.
    pub(crate) op: Option<OpToken>,
}

/// Inline bookmark-label editor (F6-49). Dropping it closes the dialog.
pub(crate) struct LabelState {
    pub(crate) path: PathBuf,
    pub(crate) input: Entity<InputState>,
    /// Keeps the `InputEvent::PressEnter` subscription alive while open.
    pub(crate) _subscription: Subscription,
}

/// Location bar (Ctrl+L): a path input with validation error.
pub(crate) struct LocationState {
    pub(crate) input: Entity<InputState>,
    /// Keeps the `InputEvent::Change` / `PressEnter` subscription alive while open.
    pub(crate) _subscription: Subscription,
    pub(crate) error: Option<String>,
}

/// Terminal-command settings dialog (Alt+T). Dropping it closes the dialog
/// and drops the input subscription.
pub(crate) struct TerminalCommandState {
    pub(crate) input: Entity<InputState>,
    /// Keeps the `InputEvent::Change` / `PressEnter` subscription alive while open.
    pub(crate) _subscription: Subscription,
    pub(crate) error: Option<String>,
}

/// Keymap settings dialog (Alt+K). Dropping it closes the dialog and drops
/// the input subscription.
pub(crate) struct KeymapEditorState {
    pub(crate) input: Entity<InputState>,
    /// Keeps the `InputEvent::Change` / `PressEnter` subscription alive while open.
    pub(crate) _subscription: Subscription,
    pub(crate) error: Option<String>,
}

/// Fuzzy jump overlay (Ctrl+P): a query input plus the ranked candidate list.
/// Dropping it closes the dialog and drops its input subscriptions.
pub(crate) struct FuzzyState {
    pub(crate) input: Entity<InputState>,
    /// Keeps `InputEvent::Change` / `PressEnter` subscriptions alive.
    pub(crate) _subscription: Subscription,
    pub(crate) candidates: Vec<FuzzyCandidate>,
    /// Indices into `candidates`, ranked for the current query.
    pub(crate) results: Vec<usize>,
    /// Cursor into `results` (not `candidates`), moved by Up / Down.
    pub(crate) selected: usize,
}

/// Read-only text preview (Space / F3).
pub(crate) struct PreviewState {
    /// File currently shown; the source of truth for next/prev navigation.
    pub(crate) path: PathBuf,
    /// Monotonic serial of this preview, used to ignore stale read results.
    pub(crate) serial: u64,
    pub(crate) title: String,
    pub(crate) loading: bool,
    pub(crate) text: Option<String>,
    /// The single `Arc<Image>` registered with GPUI's asset cache for this
    /// preview. Reused on every render; released on replace/close (BC04).
    pub(crate) image_asset: Option<Arc<gpui_kit::Image>>,
    pub(crate) error: Option<String>,
    pub(crate) truncated: bool,
    pub(crate) size: u64,
    pub(crate) task: Option<Task<()>>,
}

/// Release the GPUI image asset held by a preview before replacing it.
///
/// `Image::from_bytes` is an `Asset` source: once a render has registered it,
/// GPUI keeps the decoded `RenderImage` alive until `remove_asset` is called.
/// Every replacement path (new preview, new image, close) goes through here so
/// navigating a folder of images cannot grow the asset cache without bound.
pub(crate) fn release_preview_image_asset(state: &mut PreviewState, cx: &mut App) {
    if let Some(image) = state.image_asset.take() {
        image.remove_asset(cx);
    }
}

/// Discriminant for [`ActiveModal`], keeping key-handling, rendering, and
/// transition rules driven from a single source of truth (#46).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModalKind {
    Renaming,
    LabelEditor,
    TerminalCommandEditor,
    KeymapEditor,
    SettingsUi,
    Fuzzy,
    Help,
    Location,
    UndoHistory,
    Preview,
    Properties,
}

/// Exclusive modal state for `Explorer` (#46).
///
/// Replaces the 11 independent `Option<...>` / `bool` modal fields so at most
/// one modal can be open at any time, opening a new modal always closes and
/// cleans up any previous one, and `on_key_down` / `render` dispatch from a
/// single `match`.
pub(crate) enum ActiveModal {
    Renaming(Box<RenameState>),
    LabelEditor(Box<LabelState>),
    TerminalCommandEditor(Box<TerminalCommandState>),
    KeymapEditor(Box<KeymapEditorState>),
    SettingsUi(Box<SettingsUiState>),
    Fuzzy(Box<FuzzyState>),
    Help,
    Location(Box<LocationState>),
    UndoHistory,
    Preview(Box<PreviewState>),
    Properties(Box<PropsState>),
}

impl ActiveModal {
    pub(crate) fn kind(&self) -> ModalKind {
        match self {
            Self::Renaming(_) => ModalKind::Renaming,
            Self::LabelEditor(_) => ModalKind::LabelEditor,
            Self::TerminalCommandEditor(_) => ModalKind::TerminalCommandEditor,
            Self::KeymapEditor(_) => ModalKind::KeymapEditor,
            Self::SettingsUi(_) => ModalKind::SettingsUi,
            Self::Fuzzy(_) => ModalKind::Fuzzy,
            Self::Help => ModalKind::Help,
            Self::Location(_) => ModalKind::Location,
            Self::UndoHistory => ModalKind::UndoHistory,
            Self::Preview(_) => ModalKind::Preview,
            Self::Properties(_) => ModalKind::Properties,
        }
    }
}

/// Pure modal transition rule used for unit-testing exclusive modal behavior
/// without a GPUI window (#46).
#[cfg(test)]
pub(crate) fn modal_transition_open(
    current: &mut Option<ModalKind>,
    next: ModalKind,
) -> Option<ModalKind> {
    current.replace(next)
}

#[cfg(test)]
pub(crate) fn modal_transition_toggle(current: &mut Option<ModalKind>, target: ModalKind) -> bool {
    if *current == Some(target) {
        *current = None;
        false
    } else {
        *current = Some(target);
        true
    }
}

#[cfg(test)]
pub(crate) fn modal_transition_close_if(
    current: &mut Option<ModalKind>,
    target: ModalKind,
) -> bool {
    if *current == Some(target) {
        *current = None;
        true
    } else {
        false
    }
}

/// Snapshot of a file/directory for the read-only properties dialog.
pub(crate) struct PropsState {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) kind: &'static str,
    pub(crate) is_dir: bool,
    pub(crate) size: Option<u64>,
    pub(crate) modified: Option<SystemTime>,
    pub(crate) permissions: Option<String>,
    pub(crate) symlink_target: Option<PathBuf>,
    /// Directory size calculation (read-only, background, cancelable).
    pub(crate) size_loading: bool,
    pub(crate) dir_size: Option<ops::DirStats>,
    pub(crate) size_task: Option<Task<()>>,
    pub(crate) size_cancel: Option<Arc<CancelFlag>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_modal_transitions_are_mutually_exclusive() {
        let mut active: Option<ModalKind> = None;
        assert_eq!(modal_transition_open(&mut active, ModalKind::Help), None);
        assert_eq!(active, Some(ModalKind::Help));

        // Opening another modal replaces (closes) the previous one exclusively.
        assert_eq!(
            modal_transition_open(&mut active, ModalKind::SettingsUi),
            Some(ModalKind::Help)
        );
        assert_eq!(active, Some(ModalKind::SettingsUi));

        // Closing a non-matching modal leaves the current modal intact.
        assert!(!modal_transition_close_if(&mut active, ModalKind::Help));
        assert_eq!(active, Some(ModalKind::SettingsUi));

        // Closing the matching modal clears it.
        assert!(modal_transition_close_if(
            &mut active,
            ModalKind::SettingsUi
        ));
        assert_eq!(active, None);

        // Toggle opens when absent or different, and closes when matching.
        assert!(modal_transition_toggle(&mut active, ModalKind::UndoHistory));
        assert_eq!(active, Some(ModalKind::UndoHistory));
        assert!(!modal_transition_toggle(
            &mut active,
            ModalKind::UndoHistory
        ));
        assert_eq!(active, None);
        assert!(modal_transition_toggle(&mut active, ModalKind::Help));
        assert!(modal_transition_toggle(&mut active, ModalKind::UndoHistory));
        assert_eq!(active, Some(ModalKind::UndoHistory));
    }
}
