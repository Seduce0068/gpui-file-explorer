// SPDX-License-Identifier: AGPL-3.0-or-later
//! GPUI file explorer prototype — Linux/Wayland first, cross-platform design.
//!
//! Stack: `gpui-kit` 0.9.1 (GPUI snapshot + GPUI Component + Lucide assets).
//! See `../README.md` for build/run instructions, key bindings and known
//! limitations, and `../PROGRESS.md` for the implementation log.

#![forbid(unsafe_code)]

mod actions_controller;
mod bars;
mod bookmark_ops;
mod cli;
mod column_prefs;
mod context_menu;
mod debug_hooks;
mod dialog_controllers;
mod dialogs;
mod dual_pane;
mod empty_state;
mod fuzzy;
mod history;
mod icons;
mod interaction;
mod keymap;
mod layout;
mod list_ops;
mod list_view;
mod load_state;
mod loading;
mod modal_accessors;
mod modals;
mod model;
mod mounts;
mod op_token;
mod ops;
mod palette;
mod places;
mod ports_gpui;
mod preview;
mod properties;
mod reconcile;
mod render_hooks;
mod search;
mod search_controller;
mod search_summary;
mod settings;
mod settings_controller;
mod settings_nav;
mod settings_status;
mod settings_ui;
mod shortcuts;
mod sidebar;
mod status_format;
mod strings;
mod system_icons;
mod tabs;
mod tabs_nav;
mod terminal;
mod thumbnails;
mod toolbar_buttons;
mod transfer_ops;
mod trash_ops;
mod trash_undo;
mod trash_view;
mod undo;
mod undo_controller;
mod updater;
mod view_routing;
mod watch_reconcile;
mod watcher;

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::InputState;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::*;

pub(crate) use crate::bookmark_ops::labeled_display_name;
use crate::debug_hooks::DebugHooks;
#[cfg(debug_assertions)]
use crate::debug_hooks::{apply_debug_settings_overrides, DebugSettingsOverrides};
use crate::dual_pane::{DualPaneState, PaneSide};
#[cfg(test)]
use crate::empty_state::empty_state_message;
use crate::history::History;
#[cfg(test)]
use crate::list_ops::directory_view_entries;
#[cfg(test)]
use crate::list_ops::{capped_open_paths, OPEN_SELECTED_CAP};
#[cfg(test)]
use crate::load_state::should_reload_after_load;
use crate::load_state::LoadState;
#[cfg(test)]
use crate::load_state::{
    listing_revision_is_current, reconcile_partial_failure_status, should_apply_loaded_on_reconcile,
};
use crate::mounts::MountPoint;
use crate::op_token::OpToken;
use crate::places::{build_places, Place};
use crate::search_summary::SearchRunStats;
#[cfg(test)]
use crate::search_summary::SEARCH_GLOBAL_CAP;
use crate::settings::{resolve_theme, Settings, ViewLayout, WindowBoundsState};
#[cfg(test)]
use crate::settings_nav::settings_sort_next;
#[cfg(test)]
use crate::settings_status::{
    keymap_limit_status, settings_validation_status, settings_write_status,
};
use crate::settings_status::{settings_read_only_status, startup_save_failure_status};
#[cfg(test)]
use crate::settings_status::{
    settings_restoring_preview_fields, settings_restoring_recent_search,
    settings_with_live_save_error,
};
use crate::status_format::join_status_notices;
pub(crate) use crate::status_format::{load_error_overlay_text, tab_label};
#[cfg(test)]
use crate::status_format::{redo_exists_status, redo_missing_status, undo_exists_status};
use crate::system_icons::SystemIconResolver;
use crate::tabs::Tabs;
pub(crate) use crate::transfer_ops::path_present;
use crate::transfer_ops::ClipboardSlot;
#[cfg(test)]
use crate::trash_ops::core_trash_items;
#[cfg(test)]
use crate::trash_ops::trashed_ids_from_snapshot;
#[cfg(test)]
use crate::trash_undo::{redo_trash_failed_status, redo_trash_should_record_undo};
#[cfg(test)]
use crate::undo::UndoAction;
use crate::undo::UndoStack;
#[cfg(test)]
use crate::view_routing::clear_rescan_failure_after_successful_read;
#[cfg(test)]
use crate::view_routing::{
    focus_search_name_key_reaches_dispatch, search_view_key_reaches_keymap, undo_history_key_closes,
};
#[cfg(test)]
use crate::view_routing::{search_view_action_allowed, search_view_key_allowed};
use crate::watcher::{DirWatcher, FsEvent};
use gfe_core::model::{display_path, grid_row_count, Entry, Selection};
use gfe_core::ops::CancelFlag;
use gfe_core::search::{SearchKind, SearchMode, SearchScope};

// Catppuccin Mocha values: kept as the dark defaults because pure unit tests
// (and a few self-free helpers) still reference these constants. Rendered views
// use `Explorer::palette`, which selects the Mocha or Latte set from the
// effective theme.

use layout::*;
use palette::*;
#[cfg(test)]
use terminal::terminal_dir_for;
use thumbnails::*;

const SELF_OP_SUPPRESS: Duration = Duration::from_millis(1500);
/// BN18: a column-width drag only updates memory; the settings file is written
/// once after the pointer has settled for this long (the drag has ended).
const COLUMN_WIDTH_SAVE_DEBOUNCE: Duration = Duration::from_millis(250);
/// Emit an event at a runtime-selected level. `tracing::event!` requires a
/// constant level (its callsite is a `static`), so dispatch to the level macros.
macro_rules! transfer_event {
    ($level:expr, $($fields:tt)*) => {
        if $level == Level::ERROR {
            tracing::error!($($fields)*)
        } else if $level == Level::WARN {
            tracing::warn!($($fields)*)
        } else if $level == Level::INFO {
            tracing::info!($($fields)*)
        } else {
            tracing::debug!($($fields)*)
        }
    };
}
pub(crate) use transfer_event;

#[cfg(test)]
use fuzzy::*;
use keymap::*;

/// Which listing the window currently shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewSource {
    Directory,
    Trash,
    Search,
}

/// Lightweight per-row drag payload (#45).
///
/// The previous payload was a cloned `Vec<PathBuf>` of the whole selection
/// built for every rendered row (O(visible x selected)). This payload stores
/// only the dragged row plus a weak handle back to the window, and resolves
/// the selection at drag/drop time through
/// [`Explorer::batch_paths_for_row`], so rendering stays O(1) per row.
struct RowDragPaths {
    row_path: PathBuf,
    entity: WeakEntity<Explorer>,
}

impl RowDragPaths {
    fn resolve(&self, cx: &mut App) -> Vec<PathBuf> {
        self.entity
            .update(cx, |this, _cx| this.batch_paths_for_row(&self.row_path))
            .unwrap_or_else(|_| vec![self.row_path.clone()])
    }
}

#[cfg(test)]
use crate::strings::{
    ERR_FOLDER_CREATE, KEYMAP_FORMAT_HINT, STATUS_FOLDER_CREATING, STATUS_KEYMAP_INVALID_PREFIX,
    STATUS_REDO_FAILED, STATUS_RESCAN_FAILED, STATUS_SETTINGS_SAVE_CHANGED_ON_DISK,
    STATUS_TERMINAL_COMMAND_INVALID, STATUS_UNDO_FAILED,
};
use crate::strings::{STATUS_ERROR_PREFIX, STATUS_INVALID_CLI_DIR};

use modals::*;

/// Boxed context-menu builder, used where the trash and directory views need
/// different menus for the same row.
type MenuBuilder = Box<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// Recursive search state, grouped so `Explorer` keeps a manageable field list.
#[derive(Default)]
struct SearchState {
    input: Option<Entity<InputState>>,
    subscription: Option<Subscription>,
    /// Name field of the saved-search bar (F6-49).
    save_name: Option<Entity<InputState>>,
    /// Keeps the save-name field's `PressEnter` subscription alive while open.
    /// It is bound to this input only, so Enter here saves the search while
    /// Enter in the query field still triggers `run_search` (G06).
    save_name_subscription: Option<Subscription>,
    ext: Option<Entity<InputState>>,
    ext_subscription: Option<Subscription>,
    name_filter: Option<Entity<InputState>>,
    name_filter_subscription: Option<Subscription>,
    kind: SearchKind,
    mode: SearchMode,
    scope: SearchScope,
    query: String,
    active_roots: Vec<PathBuf>,
    fell_back_to_cwd: bool,
    task: Option<Task<()>>,
    cancel: Option<Arc<AtomicBool>>,
    /// BB17: dedicated search-progress state. `LoadState` is the *directory*
    /// load state — reusing it here would make the search-bar hint track a
    /// directory reload, and calling `reload()` from `run_search` would disturb
    /// generation guards / error overlays. A plain flag has none of those side
    /// effects and is set/cleared exactly with the search task.
    running: bool,
    generation: u64,
    /// Stats from the last completed search, reused when a filter changes the
    /// visible row count without re-running the walk.
    last_stats: SearchRunStats,
}

use reconcile::*;

struct Explorer {
    settings: Settings,
    /// Hand-drawn colors for the effective (resolved) theme.
    palette: AppPalette,
    /// R2/BJ05: a refused `save_settings` re-reads the disk settings, which may
    /// carry a different resolved `theme`. `save_settings` has no GPUI
    /// `Context`, so the palette / icon resolver / component theme cannot be
    /// refreshed there. The next render consumes this flag through
    /// [`Explorer::apply_pending_theme_resync`] instead of rendering with a
    /// palette that disagrees with `settings.theme`.
    theme_resync_pending: bool,
    /// Keeps the OS appearance observer alive; it only has an effect while
    /// `settings.theme_choice == ThemeChoice::System`.
    appearance_subscription: Option<Subscription>,
    /// Keeps the window activation observer alive so background reconciliation
    /// backs off / pauses while unfocused and resumes on focus.
    activation_subscription: Option<Subscription>,
    /// Whether this window is currently active/focused.
    window_active: bool,
    cwd: PathBuf,
    /// Every entry read from the current directory.
    all_entries: Vec<Entry>,
    /// Filtered + sorted view rendered by `uniform_list`.
    entries: Vec<Entry>,
    /// Cached resolver for full-colour freedesktop system icons (list/grid).
    system_icon_resolver: SystemIconResolver,
    /// Focused row index (keyboard cursor / single-selection shortcut).
    selected: usize,
    /// Multi-selection keyed by path so it survives reloads and re-sorting.
    selection: Selection,
    /// True when the single selected path was auto-selected by a load/reload
    /// (keyboard ops need a target) rather than picked by the user. Only the
    /// status-bar label changes: the path stays a real selection for actions.
    implicit_selection: bool,
    /// Current listing source (real directory or the system trash).
    view: ViewSource,
    /// Trash items backing the virtual listing (empty in directory view).
    trash_items: Vec<trash_view::TrashItem>,
    /// Recursive search state (active only while `view == Search`).
    search: SearchState,
    /// BM10: toolbar input for the directory-view incremental name filter.
    dir_name_filter: Option<Entity<InputState>>,
    dir_name_filter_subscription: Option<Subscription>,
    /// Pending debounce timer for `dir_name_filter` edits; replacing it cancels
    /// the previous timer.
    dir_name_filter_debounce_task: Option<Task<()>>,
    /// Mirror of the input text: `rebuild_view` has no GPUI context, so the
    /// filter is applied from this plain value.
    dir_name_filter_text: String,
    /// Content-search line numbers keyed by path (display concern, not Entry).
    search_lines: std::collections::HashMap<PathBuf, u32>,
    history: History,
    focus_handle: FocusHandle,
    scroll_handle: UniformListScrollHandle,
    /// Current icon-grid column count, refreshed each render. Used to map an
    /// entry index to its list row when scrolling (F6-10).
    grid_column_count: usize,
    load: LoadState,
    status: String,
    /// Monotonic id of the latest load request; stale results are dropped.
    generation: u64,
    /// Monotonic id of the latest `all_entries` mutation. Watch incrementals
    /// edit the listing without advancing `generation` (a bump there would
    /// defeat the deferred-reload flag), so a reconcile read must verify this
    /// revision as well before applying its snapshot (AS02).
    listing_revision: u64,
    /// Fingerprint of `all_entries`, used by the 10s reconciliation timer.
    fingerprint: u64,
    /// Path to select once the next load finishes (new folder, etc.).
    pending_select: Option<PathBuf>,
    /// Path to select and immediately rename once the next load finishes
    /// (Ctrl+Shift+N creates a folder already primed for typing its name).
    pending_rename: Option<PathBuf>,
    /// Monotonic serial for previews; stale background reads are discarded.
    preview_serial: u64,
    /// Monotonic serial for the properties metadata read. Bumped on every
    /// open **and** close: a snapshot (or an error) from a superseded read is
    /// discarded before it can resurrect the dialog or trigger a late reload.
    props_serial: u64,
    /// Foreground waiter of the properties metadata read. Replaced on reopen
    /// and dropped on close, cancelling the previous read.
    props_read_task: Option<Task<()>>,
    /// Identity of the 10s reconciliation `read_entries` currently in flight:
    /// `(generation, cwd)`. Prevents the timer from starting an overlapping
    /// read (generation only guards stale applies, not concurrent reads).
    /// A token is cleared on completion only when it still matches, so a read
    /// that outlives `reload` / `set_cwd` cannot block later ticks (AU08).
    reconcile_in_flight: Option<(u64, PathBuf)>,
    /// State machine for background reconcile backoff, pause/resume, and
    /// task-generation ownership.
    reconcile_loop_state: ReconcileLoopState,
    /// Active background reconcile loop task; dropped/replaced on resume so a
    /// long inactive backoff timer cancels immediately on focus.
    reconcile_loop_task: Option<Task<()>>,
    /// Foreground waiter of the latest load. Dropping it cancels the wait.
    load_task: Option<Task<()>>,
    /// A watcher event landed while the load of this generation was in flight.
    /// Its incremental edit cannot be applied to `all_entries` (the in-flight
    /// read may predate it and would be overwritten by `apply_loaded`), so that
    /// exact load re-issues a fresh reload once it completes (finding 2).
    /// Cleared whenever `generation` advances: a newer read already sees the
    /// edit, so a flag from a superseded load must never be consumed (AS17).
    needs_reload_after_load: Option<u64>,
    /// A watch batch was dropped while a self-initiated operation suppressed
    /// monitoring. The next reconcile must re-apply its listing once even when
    /// the fingerprint is unchanged (AU09).
    needs_reapply_after_suppressed_watch: bool,
    watcher: DirWatcher,
    /// Self-triggered FS operations suppress the watcher for a short window.
    suppress_until: Option<Instant>,
    /// Cached sidebar places (resolved once; see [`Place`]).
    places: Vec<Place>,
    /// Visible mount points (Linux: /proc/mounts). Refreshed on reload only.
    mounts: Vec<MountPoint>,
    /// Open tabs (always at least one); the active tab mirrors `cwd`/`history`.
    tabs: Tabs,
    /// Latest frame of this window, refreshed in `render` and persisted with
    /// the window-scoped session. Session state is per window, never global.
    window_bounds: Option<WindowBoundsState>,
    /// Existing recent directories (pruned on reload; never probed in render).
    recent: Vec<PathBuf>,
    /// Existing bookmarked directories (pruned on reload; never probed in render).
    bookmarks: Vec<PathBuf>,
    /// BM18: next index used by the Ctrl+Shift+L sidebar-location cycle.
    sidebar_focus_index: usize,
    /// BN01: pointer offset inside the header cell when the drag began, and the
    /// measured `(width, window_x)` baseline captured on the first move. Both
    /// live on the entity because a width change re-renders the header mid-drag.
    column_drag_grab_offset_x: Option<f32>,
    column_drag_baseline: Option<(f32, f32)>,
    /// BN18: pending debounced settings write for a column-width drag. Dropping
    /// the task on the next move cancels the previous timer, so one drag writes
    /// the settings file once, after the pointer settles.
    column_width_save_task: Option<Task<()>>,
    /// Internal cut/copy clipboard (may hold multiple selected paths).
    clipboard: Option<ClipboardSlot>,
    /// Bumped on every clipboard replacement; an in-flight move may only clear
    /// a slot that is still the one it started with.
    clipboard_generation: u64,
    /// Running paste operation; dropping the task cancels it.
    op_task: Option<Task<()>>,
    /// Cancellation flag of the running operation (Esc cancels).
    op_cancel: Option<Arc<CancelFlag>>,
    /// Monotonic id of the running operation; stale completions are ignored.
    op_token: u64,
    /// Byte progress of the running copy/move: (done, total). `None` when idle.
    op_progress: Option<(u64, u64)>,
    /// Exclusive active modal dialog/overlay (#46). `None` when no modal is open.
    active_modal: Option<ActiveModal>,
    /// Personalized key map (F6-51). Defaults to the shipped bindings.
    keymap: KeyMap,
    /// Bounded undo/redo stack for reversible operations (rename, trash).
    undo: UndoStack,
    /// Whether the sidebar is explicitly held open (Ctrl+B). Lets a narrow
    /// viewport show the full 190px sidebar instead of the collapsed zero-width
    /// one; purely a UI toggle, never persisted.
    sidebar_forced_open: bool,
    /// Set after a successful rename; the next render refocuses the list.
    focus_list_on_next_render: bool,
    /// Development-only hooks (screenshot / deterministic smoke tests).
    debug: DebugHooks,
    /// Verified thumbnail images keyed by file version (#45). Bytes enter
    /// only via `preview::read_image_preview` on the background executor.
    thumbnail_cache: std::collections::HashMap<ThumbnailKey, Arc<gpui_kit::Image>>,
    /// Least-to-most-recently-used order of `thumbnail_cache` keys, kept in
    /// sync with it so eviction drops only the oldest entry.
    thumbnail_cache_order: std::collections::VecDeque<ThumbnailKey>,
    /// Thumbnail loads currently in flight (deduplicates spawns per key).
    thumbnail_pending: std::collections::HashSet<ThumbnailKey>,
    /// File versions whose verified load already failed; the row keeps the
    /// generic icon until the file version (size/mtime) changes.
    thumbnail_failed: std::collections::HashSet<ThumbnailKey>,
    /// Oldest-to-newest order of `thumbnail_failed` keys for bounded eviction.
    thumbnail_failed_order: std::collections::VecDeque<ThumbnailKey>,
    /// Bumped whenever the caches are cleared (directory move, thumbnails
    /// turned off); loads started before the bump are discarded on arrival.
    thumbnail_generation: u64,
    /// Number of thumbnail background decode/downsample jobs currently running
    /// (capped by [`MAX_CONCURRENT_THUMBNAIL_LOADS`]).
    thumbnail_inflight: Arc<std::sync::atomic::AtomicUsize>,
    /// Debounced notification task coalescing rapid thumbnail completions into
    /// a single `cx.notify()` redraw.
    thumbnail_notify_task: Option<Task<()>>,
    /// Double Commander-style secondary pane state (`None` in single-pane mode).
    dual_pane: Option<DualPaneState>,
}

// ---------------------------------------------------------------------------
// NW07: list column preferences (pure helpers)
// ---------------------------------------------------------------------------

use column_prefs::*;

impl Explorer {
    fn new(cx: &mut Context<Self>) -> Self {
        let debug = DebugHooks::from_env();
        let mut settings = Settings::load();
        // Resolve the persisted preference once, using the appearance GPUI
        // observes for this window. `theme` stays the resolved mode so older
        // readers of the legacy field see the effective value.
        let effective_theme = resolve_theme(settings.theme_choice, cx.window_appearance().into());
        settings.theme = effective_theme;
        let palette = AppPalette::for_choice(settings.theme_choice, effective_theme);
        // Any active debug hook must never write to the real settings file.
        // In release `debug` is `DebugHooks::default()`, so this remains false
        // and normal persistence behaviour is preserved.
        settings.ephemeral = debug.ephemeral;
        // Session restoration is not a debug hook and must run in every build.
        // Validate the CLI directory first so a missing path or a file argument
        // produces a diagnostic instead of being silently dropped by
        // `restore_session`'s `is_dir` filter.
        let (cli_dir, rejected_cli_dir) = match startup_dir() {
            Some(path) => match validate_cli_dir(path) {
                Ok(canonical) => (Some(canonical), None),
                Err(rejected) => (None, Some(rejected)),
            },
            None => (None, None),
        };
        if let Some(path) = &rejected_cli_dir {
            eprintln!(
                "gpui-file-explorer: {STATUS_INVALID_CLI_DIR}: {}",
                path.display()
            );
        }
        let (saved_tabs, start_dir, restored_active) = restore_session(
            &settings.tabs,
            settings.active_tab,
            settings.last_dir.as_deref(),
            cli_dir,
            dirs::home_dir(),
        );
        // The env-driven startup overrides are development-only. In release
        // the entire block is compiled out, so a leaked GPUI_FE_DEBUG_* value
        // can never clear bookmarks, seed recents or overwrite search history
        // in the user's real settings.json (F6-03).
        #[cfg(debug_assertions)]
        {
            apply_debug_settings_overrides(
                &mut settings,
                &start_dir,
                DebugSettingsOverrides {
                    sort_kind: std::env::var("GPUI_FE_DEBUG_SORT")
                        .is_ok_and(|value| value == "kind"),
                    recent: std::env::var_os("GPUI_FE_DEBUG_RECENT").is_some(),
                    bookmarks: std::env::var_os("GPUI_FE_DEBUG_BOOKMARKS").is_some(),
                    search_history: std::env::var_os("GPUI_FE_DEBUG_SEARCH_HISTORY").is_some(),
                },
            );
        }

        let (watch_tx, watch_rx) = async_channel::unbounded::<Vec<FsEvent>>();
        let watcher = DirWatcher::new(move |events| {
            let _ = watch_tx.try_send(events);
        });

        let places = build_places();
        let tabs = restore_tab_sessions(&settings, &saved_tabs, restored_active, &start_dir);
        let history = tabs.active().history.clone();
        // Seed from the saved frame so an early save (before the first render
        // observes the real window) cannot overwrite it with nothing.
        let restored_bounds = settings.primary_window().and_then(|window| window.bounds);
        // Apply persisted overrides before `settings` moves into `Self`.
        let keymap = KeyMap::from_settings(&settings);
        // Seed the icon theme order from the resolved startup mode so the first
        // render already uses breeze-dark on a dark theme.
        let mut system_icon_resolver = SystemIconResolver::new();
        system_icon_resolver.set_prefer_dark(effective_theme.is_dark());
        system_icon_resolver.set_prefer_default_app_icons(settings.use_default_app_icons);
        let mut this = Self {
            settings,
            palette,
            theme_resync_pending: false,
            // The window-level subscription is installed in `open_window`,
            // where a `&mut Window` is available (`Context` alone has none).
            appearance_subscription: None,
            activation_subscription: None,
            window_active: true,
            cwd: start_dir,
            all_entries: Vec::new(),
            entries: Vec::new(),
            system_icon_resolver,
            selected: 0,
            selection: Selection::default(),
            implicit_selection: true,
            view: ViewSource::Directory,
            trash_items: Vec::new(),
            search: SearchState::default(),
            dir_name_filter: None,
            dir_name_filter_subscription: None,
            dir_name_filter_debounce_task: None,
            dir_name_filter_text: String::new(),
            search_lines: std::collections::HashMap::new(),
            history,
            focus_handle: cx.focus_handle(),
            scroll_handle: UniformListScrollHandle::new(),
            grid_column_count: 1,
            load: LoadState::Loading { generation: 0 },
            status: String::new(),
            generation: 0,
            listing_revision: 0,
            fingerprint: 0,
            pending_select: None,
            pending_rename: None,
            preview_serial: 0,
            props_serial: 0,
            props_read_task: None,
            reconcile_in_flight: None,
            reconcile_loop_state: ReconcileLoopState::default(),
            reconcile_loop_task: None,
            load_task: None,
            needs_reload_after_load: None,
            needs_reapply_after_suppressed_watch: false,
            watcher,
            suppress_until: None,
            places,
            // Populated asynchronously by `refresh_mounts` via the initial
            // `reload` below; reading /proc/mounts here would block the UI.
            mounts: Vec::new(),
            tabs,
            window_bounds: restored_bounds,
            recent: Vec::new(),
            bookmarks: Vec::new(),
            sidebar_focus_index: 0,
            column_drag_grab_offset_x: None,
            column_drag_baseline: None,
            column_width_save_task: None,
            clipboard: None,
            clipboard_generation: 0,
            op_task: None,
            op_cancel: None,
            op_token: 0,
            op_progress: None,
            active_modal: None,
            keymap,
            undo: UndoStack::new(),
            sidebar_forced_open: false,
            focus_list_on_next_render: false,
            debug,
            thumbnail_cache: std::collections::HashMap::new(),
            thumbnail_cache_order: std::collections::VecDeque::new(),
            thumbnail_pending: std::collections::HashSet::new(),
            thumbnail_failed: std::collections::HashSet::new(),
            thumbnail_failed_order: std::collections::VecDeque::new(),
            thumbnail_generation: 0,
            thumbnail_inflight: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            thumbnail_notify_task: None,
            dual_pane: None,
        };

        // Remember the directory we actually started in (also proves the
        // settings file round-trips on the very first launch).
        this.settings.last_dir = Some(this.cwd.clone());
        // A first run has no persisted tabs, so nothing has populated 「最近」
        // yet. Seed it with the directory we actually started in.
        if this.settings.tabs.is_empty() {
            this.settings.record_recent(&this.cwd);
        }
        // U-22: collect every startup notice instead of assigning `this.status`
        // three times (the last assignment used to swallow the earlier ones).
        let mut startup_notices: Vec<String> = Vec::new();
        if !this.save_settings() {
            // V01: `save_settings` records why the write failed; show that
            // reason instead of a generic "check the file" notice.
            startup_notices.push(startup_save_failure_status(&this.settings));
        }
        if this.settings.load_error.is_some() {
            // W08: 起動時と書き込み時で同じ理由・復帰導線付きの通知を使う。
            startup_notices.push(settings_read_only_status(&this.settings));
        }
        if let Some(notice) = this.settings.settings_reset_notice.clone() {
            // AV01: 退避先を明示する。読み取り専用ではないので
            // `settings_read_only_status` とは別の通知として並べる。
            startup_notices.push(notice);
        }
        if let Some(rejected) = rejected_cli_dir {
            startup_notices.push(format!(
                "{STATUS_ERROR_PREFIX}{STATUS_INVALID_CLI_DIR}: {}",
                display_path(&rejected)
            ));
        }
        this.status = join_status_notices(&startup_notices);

        this.spawn_watch_loop(watch_rx, cx);
        this.spawn_reconcile_loop(cx);
        this.reload(cx);
        this
    }
}

impl Render for Explorer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Cache the current frame cheaply (no disk I/O in render). It is
        // written to settings by the normal save points and the close hook.
        if let Some(bounds) = WindowBoundsState::from_window(window) {
            self.window_bounds = Some(bounds);
        }
        // R2/BJ05: refresh derived theme state deferred by a refused save
        // before anything below reads the palette / icon resolver.
        self.apply_pending_theme_resync(cx);
        self.apply_startup_hooks(window, cx);
        self.apply_pending_rename(window, cx);
        self.apply_focus_restore(window, cx);
        let tab_bar = self.tab_bar(cx);
        let search_bar = self.search_bar(cx);
        let search_history_bar = self.search_history_bar(cx);
        let saved_search_bar = self.saved_search_bar(cx);
        let location_bar = self.location_bar();
        self.apply_overlay_hooks(window, cx);
        let viewport_size = window.viewport_size();
        let viewport_width = viewport_size.width.to_f64() as f32;
        let viewport_height = viewport_size.height.to_f64() as f32;
        let active_modal_overlay = self.active_modal_overlay(viewport_width, viewport_height, cx);

        let grid_mode = self.settings.view == ViewLayout::Icons;
        // Column headers only make sense in the details list.
        let header = if grid_mode {
            None
        } else {
            Some(self.sort_header(cx))
        };
        // Keep the icon grid's available width in sync with the sidebar the
        // render below actually draws (Ctrl+B can force it open on a narrow
        // viewport). Without this the grid would overflow behind the sidebar.
        let sidebar_width = resolved_sidebar_width(viewport_width, self.sidebar_forced_open);
        let grid_viewport_width = if self.is_dual_pane() {
            sidebar_width + ((viewport_width - sidebar_width - 1.0) / 2.0).max(0.0)
        } else {
            viewport_width
        };
        let columns = grid_columns_for_viewport(grid_viewport_width, sidebar_width);
        self.grid_column_count = columns;
        let item_count = if grid_mode {
            grid_row_count(self.entries.len(), columns)
        } else {
            self.entries.len()
        };
        let list = uniform_list(
            "explorer-list",
            item_count,
            cx.processor(
                move |this: &mut Self, range: std::ops::Range<usize>, _window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    for index in range {
                        let row = if grid_mode {
                            Self::grid_row(this, index, columns, cx)
                        } else {
                            Self::list_row(this, index, cx)
                        };
                        if let Some(row) = row {
                            rows.push(row);
                        }
                    }
                    rows
                },
            ),
        )
        .h_full()
        .track_scroll(&self.scroll_handle);

        let p = self.palette;
        let entity = cx.entity();
        let mut list_area = div()
            .id("explorer-list-area")
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(p.base))
            .child(list)
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                this.drop_external(paths.paths().to_vec(), cx);
            }))
            // A row drag released over empty list space (or a file row) falls
            // back to the current directory, matching the OS-drop behaviour.
            .on_drop::<RowDragPaths>(cx.listener(|this, paths: &RowDragPaths, _window, cx| {
                let resolved = this.batch_paths_for_row(&paths.row_path);
                let cwd = this.cwd.clone();
                this.drop_internal_into(resolved, cwd, cx);
            }))
            // BM01: right-clicking the background (no row under the pointer)
            // opens the dedicated new-folder / reload menu. A row is a nested
            // ContextMenu trigger, so its own menu wins and stops propagation.
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _event, window, cx| {
                    this.focus_handle.focus(window, cx);
                }),
            )
            .context_menu(Self::empty_area_menu(entity, self.view));
        if let Some(overlay) = self.overlay(cx) {
            list_area = list_area.child(overlay);
        }

        let panes = if let Some(active_side) = self.dual_pane.as_ref().map(|dp| dp.active_side) {
            let active_pane = div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .border_t_2()
                .border_color(rgb(p.blue))
                .child(self.render_pane_header(
                    active_side,
                    true,
                    &self.cwd,
                    self.entries.len(),
                    cx,
                ))
                .children(header)
                .child(list_area);
            let secondary_pane = self.render_secondary_pane(cx);
            let divider = div().w(px(1.0)).h_full().bg(rgb(p.surface));
            let active_pane = active_pane.into_any_element();
            let (left_pane, right_pane) = match active_side {
                PaneSide::Left => (active_pane, secondary_pane),
                PaneSide::Right => (secondary_pane, active_pane),
            };
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .child(left_pane)
                .child(divider)
                .child(right_pane)
        } else {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .children(header)
                .child(list_area)
        };

        let body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(self.sidebar(viewport_width, self.sidebar_forced_open, cx))
            .child(panes);

        div()
            .id("explorer-root")
            .role(gpui::Role::Application)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.base))
            .text_color(rgb(p.text))
            .child(self.menu_bar(cx))
            .children(tab_bar)
            .child(self.toolbar(window, cx))
            .children(search_bar)
            .children(search_history_bar)
            .children(saved_search_bar)
            .children(location_bar)
            .child(body)
            .child(self.status_bar(cx))
            .children(active_modal_overlay)
    }
}

use cli::*;

/// A saved frame is reused only when its origin still lands on a display.
/// This preserves the previous Linux/Wayland behaviour (a visible window)
/// after a monitor was unplugged or settings came from another machine.
fn bounds_visible(bounds: &Bounds<Pixels>, cx: &App) -> bool {
    let origin = point(bounds.origin.x, bounds.origin.y);
    cx.displays()
        .iter()
        .any(|display| display.visible_bounds().contains(&origin))
}

fn main() {
    if handle_cli() {
        return;
    }
    // Structured logs carry a level and timestamp; RUST_LOG controls verbosity
    // (e.g. RUST_LOG=debug). Initialization is best-effort and never blocks UI.
    init_logging();
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    app.run(|cx: &mut App| {
        gpui_kit::init(cx);
        // Load once at startup: the persisted *choice* is resolved against the
        // appearance GPUI observes right now, and the resolved mode styles
        // context menus / prompts. The same snapshot seeds the window frame.
        let mut settings = Settings::load();
        let system_appearance: ThemeMode = cx.window_appearance().into();
        let effective_theme = resolve_theme(settings.theme_choice, system_appearance);
        settings.theme = effective_theme;
        Theme::change(effective_theme, None, cx);

        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        // Restore the saved frame of the primary window. The centered fallback
        // remains for a fresh install, unusable saved values and off-screen
        // origins (e.g. after a monitor change).
        let window_bounds = settings
            .primary_window()
            .and_then(|session| session.bounds)
            .and_then(|saved| saved.as_window_bounds())
            .filter(|candidate| bounds_visible(&candidate.get_bounds(), cx));
        let bounds = window_bounds
            .unwrap_or_else(|| WindowBounds::centered(None, size(px(1100.0), px(700.0)), cx));
        let options = WindowOptions {
            window_bounds: Some(bounds),
            titlebar: Some(TitlebarOptions {
                title: Some("GPUI File Explorer".into()),
                ..Default::default()
            }),
            focus: true,
            show: true,
            app_id: Some("gpui-file-explorer".to_string()),
            ..Default::default()
        };

        let open_task = gpui_kit::open_window(options, cx, |window, cx| {
            let view = cx.new(Explorer::new);
            // `Explorer::new` only receives a `Context`, which has no window,
            // so the OS appearance observer is installed here (window level).
            // It is inert unless the persisted choice is `System`; keeping the
            // Subscription on the Explorer ties its lifetime to the view.
            let appearance_view = view.downgrade();
            let subscription = window.observe_window_appearance(move |_window, cx| {
                let _ = appearance_view.update(cx, |this, cx| {
                    this.on_system_appearance_changed(cx);
                });
            });
            view.update(cx, |this, cx| {
                this.appearance_subscription = Some(subscription);
                this.window_active = window.is_window_active();
                this.activation_subscription =
                    Some(cx.observe_window_activation(window, |this, window, cx| {
                        this.on_window_activation_changed(window.is_window_active(), cx);
                    }));
            });
            let focus_handle = view.read(cx).focus_handle.clone();
            let explorer = view.downgrade();
            // The final frame must be captured here: `on_window_closed` runs
            // after the window is gone and can no longer read its bounds.
            window.on_window_should_close(cx, move |window, cx| {
                // Frame capture is optional (finding 3): a headless or already
                // hidden window can report no bounds, but its tabs/history must
                // still be saved. Only the bounds update is conditional.
                if let Some(bounds) = WindowBoundsState::from_window(window) {
                    let _ = explorer.update(cx, |this, cx| {
                        this.window_bounds = Some(bounds);
                        cx.notify();
                    });
                }
                let _ = explorer.update(cx, |this, cx| {
                    this.persist_tabs();
                    // BO08: the 250 ms width-save debounce is dropped when the
                    // entity goes away. Cancel the pending timer and flush its
                    // in-memory widths synchronously before the window closes.
                    this.column_width_save_task.take();
                    if !this.flush_column_widths(cx) {
                        // No status bar survives the close; mirror the Ctrl+Q
                        // path and surface the failure in the log (Bug L01).
                        // V10: include why the write failed.
                        tracing::error!(
                            reason = ?this.settings.last_save_error.get(),
                            changed_on_disk = this.settings.changed_on_disk(),
                            "failed to save settings before closing window"
                        );
                    }
                });
                true
            });
            focus_handle.focus(window, cx);
            view
        });
        // gpui-kit 0.13 made `open_window` asynchronous. Keep the previous
        // failure behaviour (log, then quit) in the spawned task; dropping
        // the task would cancel the window request.
        cx.spawn(async move |cx| {
            if let Err(error) = open_task.await {
                // A missing display / compositor is a normal failure on
                // headless hosts; report it instead of panicking.
                tracing::error!(%error, "failed to open window");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();

        cx.activate(true);
    });
}

#[cfg(test)]
mod tests;
