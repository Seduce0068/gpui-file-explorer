// SPDX-License-Identifier: AGPL-3.0-or-later
//! Terminal launch, file-manager reveal, and context menu controllers for [`Explorer`].

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::layout::ROW_HEIGHT_PX;
use crate::settings::ViewLayout;
use crate::status_format::format_open_path_error;
use crate::strings::*;
use crate::terminal::*;
use crate::view_routing::context_menu_anchor;
use crate::{Explorer, ViewSource};
use gfe_core::model::{display_path, grid_row_count};

impl Explorer {
    // ---------------------------------------------------------------- terminal

    /// Launch the configured terminal emulator with `dir` as its working
    /// directory. A disabled command or a failed spawn is reported on the
    /// status bar instead of failing silently (F6-50).
    pub(super) fn open_terminal(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let Some(argv) = self.settings.terminal_command_argv() else {
            self.status = terminal_disabled_status();
            cx.notify();
            return;
        };
        let Some(mut command) = terminal_process(&argv, &dir) else {
            self.status = terminal_disabled_status();
            cx.notify();
            return;
        };
        match command.spawn() {
            Ok(mut child) => {
                // Reap in a detached thread: dropping `Child` on Unix leaves a
                // zombie until the app exits (finding 3 of the feature review).
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                self.status = terminal_started_status(&argv, &dir);
            }
            Err(error) => self.status = terminal_failed_status(&error, &dir),
        }
        cx.notify();
    }

    /// F4 entry point: use the focused row, or the current directory when the
    /// listing is empty. Trash rows have no filesystem directory to reuse.
    pub(super) fn open_terminal_for_selection(&mut self, cx: &mut Context<Self>) {
        if self.view == ViewSource::Trash {
            self.status = format!("{STATUS_TRASH_NO_TERMINAL_PREFIX}{STATUS_CANNOT_OPEN_SUFFIX}");
            cx.notify();
            return;
        }
        let dir = terminal_target_dir(self.selected_entry(), &self.cwd);
        self.open_terminal(dir, cx);
    }

    /// Ask the next render to return keyboard focus to the list. The dialog's
    /// input entity is gone after a successful rename, so focus would
    /// otherwise be lost; scheduling from `render` is the only place where a
    /// `Window` is available on the completion path.
    pub(super) fn restore_focus_next_frame(&mut self) {
        self.focus_list_on_next_render = true;
    }

    pub(super) fn reveal(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Err(error) = std::fs::symlink_metadata(&path) {
            self.status = format_open_path_error(&path, &error);
            if error.kind() == std::io::ErrorKind::NotFound {
                self.reload(cx);
            } else {
                cx.notify();
            }
            return;
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            if let Err(error) = std::fs::metadata(parent) {
                self.status = format_open_path_error(parent, &error);
                cx.notify();
                return;
            }
        }
        // Note: GPUI's `App::reveal_path` returns `()` (fire-and-forget);
        // pre-flight target and parent metadata errors above are caught and surfaced.
        cx.reveal_path(&path);
        self.status = format!("{STATUS_REVEALED_PREFIX}{}", display_path(&path));
        cx.notify();
    }

    // ------------------------------------------------------------- context menu

    /// Shift+F10 / Menu: open the selected row's context menu without a mouse.
    ///
    /// GPUI Component's `ContextMenu` element keeps its open state private and
    /// only exposes right-click / long-press triggers; there is no public
    /// "open menu" method to call. Re-dispatching a right mouse-down on the
    /// selected row therefore reuses the *exact* menu, focus handling and
    /// dismiss behaviour of a real right-click, with no duplicated builder.
    /// The event is deferred by one frame so it is matched against the
    /// hitboxes of an already painted frame instead of re-entering key
    /// handling. The anchor is derived from the list viewport and scroll
    /// offset (see [`context_menu_anchor`]); when the list has not been laid
    /// out yet the viewport centre is used as a sensible default.
    pub(super) fn open_context_menu_for_selection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.entries.is_empty() || self.selected >= self.entries.len() {
            return;
        }
        let grid = self.settings.view == ViewLayout::Icons;
        let columns = self.grid_column_count.max(1);
        let row = if grid {
            self.selected / columns
        } else {
            self.selected
        };
        let item_count = if grid {
            grid_row_count(self.entries.len(), columns)
        } else {
            self.entries.len()
        };
        let anchor = {
            let handle = self.scroll_handle.0.borrow();
            let row_height = handle
                .last_item_size
                .map(|size| size.contents.height.to_f64() / item_count.max(1) as f64)
                .unwrap_or(ROW_HEIGHT_PX);
            context_menu_anchor(
                handle.base_handle.bounds(),
                handle.base_handle.offset().y,
                row_height,
                row,
                grid.then(|| (self.selected % columns, columns)),
            )
        };
        window.defer(cx, move |window, cx| {
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Right,
                    position: anchor,
                    modifiers: Default::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
        });
    }

    /// Context menu for a tab in the tab bar (right-click on any tab).
    ///
    /// Queries live tab count, cap, and closed-tab availability when opened so
    /// disabled states always reflect current state.
    pub(super) fn tab_menu(
        entity: Entity<Self>,
        index: usize,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let weak = entity.downgrade();
        move |menu, _window, menu_cx| {
            let (tab_count, can_open, has_closed) = weak
                .update(menu_cx, |this, _cx| {
                    (
                        this.tabs.len(),
                        this.tabs.can_open_tab(),
                        this.tabs.has_closed_tabs(),
                    )
                })
                .unwrap_or((1, false, false));

            let can_close = tab_count > 1 && index < tab_count;
            let can_close_left = index > 0 && index < tab_count;
            let can_close_right = index + 1 < tab_count;

            let new_weak = weak.clone();
            let dup_weak = weak.clone();
            let restore_weak = weak.clone();
            let copy_weak = weak.clone();
            let term_weak = weak.clone();
            let close_weak = weak.clone();
            let close_others_weak = weak.clone();
            let close_left_weak = weak.clone();
            let close_right_weak = weak.clone();

            menu.item(
                PopupMenuItem::new(TAB_MENU_NEW_TAB)
                    .icon(Icon::new(IconName::Plus))
                    .disabled(!can_open)
                    .on_click(move |_, _window, cx| {
                        let _ = new_weak.update(cx, |this, cx| this.new_tab(cx));
                    }),
            )
            .item(
                PopupMenuItem::new(TAB_MENU_DUPLICATE)
                    .icon(Icon::new(IconName::CopyPlus))
                    .disabled(!can_open || index >= tab_count)
                    .on_click(move |_, _window, cx| {
                        let _ = dup_weak.update(cx, |this, cx| this.duplicate_tab_at(index, cx));
                    }),
            )
            .item(
                PopupMenuItem::new(TAB_MENU_RESTORE_CLOSED)
                    .icon(Icon::new(IconName::RotateCcw))
                    .disabled(!has_closed || !can_open)
                    .on_click(move |_, _window, cx| {
                        let _ = restore_weak.update(cx, |this, cx| this.restore_closed_tab(cx));
                    }),
            )
            .separator()
            .item(
                PopupMenuItem::new(TAB_MENU_COPY_PATH)
                    .icon(Icon::new(IconName::Copy))
                    .disabled(index >= tab_count)
                    .on_click(move |_, _window, cx| {
                        let _ = copy_weak.update(cx, |this, cx| this.copy_tab_path(index, cx));
                    }),
            )
            .item(
                PopupMenuItem::new(TAB_MENU_OPEN_TERMINAL)
                    .icon(Icon::new(IconName::Terminal))
                    .disabled(index >= tab_count)
                    .on_click(move |_, _window, cx| {
                        let _ =
                            term_weak.update(cx, |this, cx| this.open_tab_in_terminal(index, cx));
                    }),
            )
            .separator()
            .item(
                PopupMenuItem::new(TAB_MENU_CLOSE)
                    .icon(Icon::new(IconName::X))
                    .disabled(!can_close)
                    .on_click(move |_, _window, cx| {
                        let _ = close_weak.update(cx, |this, cx| this.close_tab_at(index, cx));
                    }),
            )
            .item(
                PopupMenuItem::new(TAB_MENU_CLOSE_OTHERS)
                    .icon(Icon::new(IconName::CircleX))
                    .disabled(!can_close)
                    .on_click(move |_, _window, cx| {
                        let _ = close_others_weak
                            .update(cx, |this, cx| this.close_other_tabs(index, cx));
                    }),
            )
            .item(
                PopupMenuItem::new(TAB_MENU_CLOSE_LEFT)
                    .icon(Icon::new(IconName::ArrowLeftToLine))
                    .disabled(!can_close_left)
                    .on_click(move |_, _window, cx| {
                        let _ = close_left_weak
                            .update(cx, |this, cx| this.close_tabs_to_left(index, cx));
                    }),
            )
            .item(
                PopupMenuItem::new(TAB_MENU_CLOSE_RIGHT)
                    .icon(Icon::new(IconName::ArrowRightToLine))
                    .disabled(!can_close_right)
                    .on_click(move |_, _window, cx| {
                        let _ = close_right_weak
                            .update(cx, |this, cx| this.close_tabs_to_right(index, cx));
                    }),
            )
        }
    }

    /// BM01 / DESIGN §3.2 / AC-12: context menu for the empty list background.
    ///
    /// Deliberately smaller than [`Self::entry_menu`]: there is no row target,
    /// so only the directory-wide actions (new folder / reload) are offered.
    /// The new-folder item follows the toolbar's Directory-view guard (BN02),
    /// and reload shares F5's path (BN06).
    /// Rows install their own `ContextMenu` inside this element; GPUI dispatches
    /// the innermost trigger first and it stops propagation, so a right-click
    /// on a row still shows the row menu (regression-tested below).
    pub(super) fn empty_area_menu(
        entity: Entity<Self>,
        view: ViewSource,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let weak = entity.downgrade();
        let new_folder_weak = weak.clone();
        let reload_weak = weak;
        move |menu, _window, _menu_cx| {
            let mut menu = menu;
            // BN02: Trash/Search have no cwd to create into. Match the toolbar
            // (and the row menu) by hiding the item outside Directory.
            if view == ViewSource::Directory {
                let new_folder_weak = new_folder_weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(EMPTY_AREA_MENU_NEW_FOLDER)
                        .icon(Icon::new(IconName::FolderPlus))
                        .on_click(move |_, _window, cx| {
                            let _ = new_folder_weak.update(cx, |this, cx| this.new_folder(cx));
                        }),
                );
            }
            // BN06: share F5's reload path so the item re-runs a search instead
            // of being a no-op in the Search view.
            let reload_weak = reload_weak.clone();
            menu.item(
                PopupMenuItem::new(EMPTY_AREA_MENU_RELOAD)
                    .icon(Icon::new(IconName::RefreshCw))
                    .on_click(move |_, _window, cx| {
                        let _ = reload_weak.update(cx, |this, cx| this.reload_for_view(cx));
                    }),
            )
        }
    }

    /// Context menu for trash rows: restore only (no permanent deletion).
    pub(super) fn trash_entry_menu(
        entity: Entity<Self>,
        path: PathBuf,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let weak = entity.downgrade();
        // #45: resolve the batch when the menu is built (see `entry_menu`).
        move |menu, _window, menu_cx| {
            let batch_paths = weak
                .update(menu_cx, |this, _cx| this.batch_paths_for_row(&path))
                .unwrap_or_else(|_| vec![path.clone()]);
            let count = batch_paths.len();
            let suffix = if count > 1 {
                format!("（{count} 件）")
            } else {
                String::new()
            };
            let restore_weak = weak.clone();
            let targets = batch_paths.clone();
            menu.item(
                PopupMenuItem::new(format!("元の場所へ復元{suffix}"))
                    .icon(Icon::new(IconName::ArchiveRestore))
                    .on_click(move |_, _window, cx| {
                        let targets = targets.clone();
                        let _ = restore_weak.update(cx, |this, cx| {
                            this.restore_paths(targets, cx);
                        });
                    }),
            )
        }
    }
    /// Right-click context menu for directory rows in the left sidebar
    /// (places, bookmarks, recent folders, and mounted drives).
    pub(super) fn sidebar_dir_menu(
        entity: Entity<Self>,
        path: PathBuf,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let weak = entity.downgrade();
        move |menu, _window, menu_cx| {
            let (can_open_tab, is_bookmarked) = weak
                .update(menu_cx, |this, _cx| {
                    (
                        this.view == ViewSource::Directory && this.tabs.can_open_tab(),
                        this.bookmarks.iter().any(|b| b == &path),
                    )
                })
                .unwrap_or((false, false));

            let open_weak = weak.clone();
            let open_path = path.clone();
            let tab_weak = weak.clone();
            let tab_path = path.clone();
            let copy_weak = weak.clone();
            let copy_path = path.clone();
            let term_weak = weak.clone();
            let term_path = path.clone();
            let bm_weak = weak.clone();
            let bm_path = path.clone();

            let bookmark_label = if is_bookmarked {
                "ブックマークから削除"
            } else {
                "ブックマークに追加"
            };

            menu.item(
                PopupMenuItem::new("開く")
                    .icon(Icon::new(IconName::FolderOpen))
                    .on_click(move |_, _window, cx| {
                        let target = open_path.clone();
                        let _ = open_weak.update(cx, |this, cx| this.navigate_to(target, cx));
                    }),
            )
            .item(
                PopupMenuItem::new("新しいタブで開く")
                    .icon(Icon::new(IconName::Plus))
                    .disabled(!can_open_tab)
                    .on_click(move |_, _window, cx| {
                        let target = tab_path.clone();
                        let _ = tab_weak.update(cx, |this, cx| this.new_tab_at(target, cx));
                    }),
            )
            .separator()
            .item(
                PopupMenuItem::new("パスをコピー")
                    .icon(Icon::new(IconName::Copy))
                    .on_click(move |_, _window, cx| {
                        let target = copy_path.clone();
                        let _ = copy_weak.update(cx, |this, cx| this.copy_path(target, cx));
                    }),
            )
            .item(
                PopupMenuItem::new("ターミナルで開く")
                    .icon(Icon::new(IconName::SquareTerminal))
                    .on_click(move |_, _window, cx| {
                        let target = term_path.clone();
                        let _ = term_weak.update(cx, |this, cx| this.open_terminal(target, cx));
                    }),
            )
            .separator()
            .item(
                PopupMenuItem::new(bookmark_label)
                    .icon(Icon::new(IconName::Star))
                    .on_click(move |_, _window, cx| {
                        let target = bm_path.clone();
                        let _ = bm_weak.update(cx, |this, cx| {
                            this.toggle_bookmark_path(&target, cx);
                        });
                    }),
            )
        }
    }

    /// Right-click context menu for the Trash row in the left sidebar.
    pub(super) fn sidebar_trash_menu(
        entity: Entity<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let weak = entity.downgrade();
        move |menu, _window, _menu_cx| {
            let open_weak = weak.clone();
            menu.item(
                PopupMenuItem::new("ゴミ箱を開く")
                    .icon(Icon::new(IconName::Trash))
                    .on_click(move |_, _window, cx| {
                        let _ = open_weak.update(cx, |this, cx| this.enter_trash(cx));
                    }),
            )
        }
    }
}
