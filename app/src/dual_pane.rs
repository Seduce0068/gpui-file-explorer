// SPDX-License-Identifier: AGPL-3.0-or-later
//! Double Commander-style dual-pane (left / right split) mode.
//!
//! Architecture:
//! - The **active** pane always lives directly in `Explorer`'s primary fields
//!   (`cwd`, `all_entries`, `entries`, `selected`, `selection`, `history`,
//!   `scroll_handle`), so every existing keyboard shortcut, context menu,
//!   rename, preview, and undo flow works seamlessly on whichever pane is active.
//! - [`DualPaneState`] holds the **inactive (secondary)** pane's independent
//!   directory state plus [`PaneSide`] (`Left` or `Right`) so visual left/right
//!   ordering stays stable while switching focus (`Tab` or clicking the other
//!   pane).

use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Icon;
use gpui_kit::gpui::prelude::FluentBuilder;
use gpui_kit::gpui::{
    div, px, rgb, uniform_list, AnyElement, Context, Div, ExternalPaths, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement, StatefulInteractiveElement,
    Styled, Task, UniformListScrollHandle,
};

use gfe_core::model::{display_path, human_size, read_entries, Entry, Selection};

use crate::history::History;
use crate::icons::icon_for_entry;
use crate::list_ops::directory_view_entries;
use crate::strings::{STATUS_DROP_NO_DESTINATION, STATUS_OP_RUNNING};
use crate::transfer_ops::reject_drop_destination;
use crate::{Explorer, RowDragPaths, ViewSource};

/// Which visual side currently holds the active pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaneSide {
    Left,
    Right,
}

impl PaneSide {
    pub(crate) const fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Left => "左ペイン",
            Self::Right => "右ペイン",
        }
    }

    pub(crate) const fn transfer_arrow(self) -> &'static str {
        match self {
            Self::Left => "→",
            Self::Right => "←",
        }
    }
}

/// Independent state for the inactive (secondary) pane in dual-pane mode.
pub(crate) struct DualPaneState {
    pub(crate) active_side: PaneSide,
    pub(crate) cwd: PathBuf,
    pub(crate) all_entries: Vec<Entry>,
    pub(crate) entries: Vec<Entry>,
    pub(crate) selected: usize,
    pub(crate) selection: Selection,
    pub(crate) implicit_selection: bool,
    pub(crate) history: History,
    pub(crate) scroll_handle: UniformListScrollHandle,
    pub(crate) loading: bool,
    pub(crate) load_error: Option<String>,
    pub(crate) generation: u64,
    pub(crate) load_task: Option<Task<()>>,
}

impl DualPaneState {
    pub(crate) fn new(cwd: PathBuf, all_entries: Vec<Entry>, entries: Vec<Entry>) -> Self {
        Self {
            active_side: PaneSide::Left,
            cwd,
            all_entries,
            entries,
            selected: 0,
            selection: Selection::default(),
            implicit_selection: false,
            history: History::new(),
            scroll_handle: UniformListScrollHandle::new(),
            loading: false,
            load_error: None,
            generation: 0,
            load_task: None,
        }
    }
}

/// Returns true when a cross-pane move targets the same directory (no-op).
pub(crate) fn is_same_dir_cross_pane_move(cut: bool, source_dir: &Path, target_dir: &Path) -> bool {
    if !cut {
        return false;
    }
    match (
        std::fs::canonicalize(source_dir),
        std::fs::canonicalize(target_dir),
    ) {
        (Ok(source), Ok(target)) => source == target,
        _ => source_dir == target_dir,
    }
}

/// Seed the secondary pane from the active listing only in directory view;
/// Search results and trash rows must not briefly appear as directory rows.
pub(crate) fn dual_pane_seed_entries(
    directory_view: bool,
    all_entries: Vec<Entry>,
    entries: Vec<Entry>,
) -> (Vec<Entry>, Vec<Entry>) {
    if directory_view {
        (all_entries, entries)
    } else {
        (Vec::new(), Vec::new())
    }
}

/// Reconcile a secondary pane's `selection`, `selected` cursor index, and
/// `implicit_selection` flag after its `entries` list is reloaded or re-sorted.
pub(crate) fn reconcile_secondary_selection(
    entries: &[Entry],
    selected: &mut usize,
    selection: &mut Selection,
    implicit_selection: &mut bool,
    previous_focus: Option<&Path>,
) {
    let paths: Vec<PathBuf> = entries.iter().map(|entry| entry.path.clone()).collect();
    selection.retain(&paths);
    let focused = previous_focus
        .and_then(|path| paths.iter().position(|candidate| candidate == path))
        .or_else(|| {
            selection
                .paths()
                .first()
                .and_then(|path| paths.iter().position(|candidate| candidate == path))
        })
        .unwrap_or(0);
    *selected = if entries.is_empty() {
        0
    } else {
        focused.min(entries.len() - 1)
    };
    if selection.is_empty() {
        if let Some(entry) = entries.get(*selected) {
            *implicit_selection = true;
            selection.select_single(entry.path.clone());
        } else {
            *implicit_selection = false;
        }
    }
}

/// Cancel any in-flight secondary load and bump its generation counter so a
/// superseded async read cannot overwrite the pane after a switch or swap.
pub(crate) fn invalidate_secondary_load(dp: &mut DualPaneState) {
    dp.generation = dp.generation.wrapping_add(1);
    dp.load_task = None;
    dp.loading = false;
    dp.load_error = None;
}

/// Clear stale listing and selection state before syncing the secondary pane
/// to a different directory so old entries are never shown under the new path.
pub(crate) fn reset_secondary_for_directory(dp: &mut DualPaneState, new_cwd: PathBuf) {
    dp.cwd = new_cwd;
    dp.all_entries.clear();
    dp.entries.clear();
    dp.selected = 0;
    dp.selection.clear();
    dp.implicit_selection = false;
    dp.load_error = None;
    dp.loading = true;
}

impl Explorer {
    /// Whether Double Commander-style dual-pane mode is currently enabled.
    pub(super) fn is_dual_pane(&self) -> bool {
        self.dual_pane.is_some()
    }

    /// Toggle between single-pane and left/right dual-pane mode.
    pub(super) fn toggle_dual_pane(&mut self, cx: &mut Context<Self>) {
        if self.dual_pane.is_some() {
            self.dual_pane = None;
            self.status = "1ペインモードに切り替えました".to_string();
            cx.notify();
            return;
        }
        let seed_dir = self.cwd.clone();
        let (seed_all, seed_entries) = dual_pane_seed_entries(
            self.view == ViewSource::Directory,
            self.all_entries.clone(),
            self.entries.clone(),
        );
        self.dual_pane = Some(DualPaneState::new(seed_dir, seed_all, seed_entries));
        self.status = "2ペインモードに切り替えました（Tab で左右切替）".to_string();
        self.reload_secondary_pane(cx);
        cx.notify();
    }

    /// Reload the inactive (secondary) pane asynchronously without disturbing
    /// the active pane's load state or watcher.
    pub(super) fn reload_secondary_pane(&mut self, cx: &mut Context<Self>) {
        let (dir, gen) = match self.dual_pane.as_mut() {
            Some(dp) => {
                dp.generation = dp.generation.wrapping_add(1);
                dp.loading = true;
                dp.load_error = None;
                (dp.cwd.clone(), dp.generation)
            }
            None => return,
        };
        let background = cx
            .background_executor()
            .spawn(async move { read_entries(&dir) });
        let task = cx.spawn(async move |this, cx| {
            let result = background.await;
            let _ = this.update(cx, |this, cx| {
                let show_hidden = this.settings.show_hidden;
                let order = this.settings.sort.order();
                let Some(dp) = this.dual_pane.as_mut() else {
                    return;
                };
                if dp.generation != gen {
                    return;
                }
                dp.loading = false;
                match result {
                    Ok(all) => {
                        let previous_focus = dp.entries.get(dp.selected).map(|e| e.path.clone());
                        let visible = directory_view_entries(&all, show_hidden, order, None);
                        dp.all_entries = all;
                        dp.entries = visible;
                        reconcile_secondary_selection(
                            &dp.entries,
                            &mut dp.selected,
                            &mut dp.selection,
                            &mut dp.implicit_selection,
                            previous_focus.as_deref(),
                        );
                        dp.load_error = None;
                    }
                    Err(err) => {
                        dp.all_entries.clear();
                        dp.entries.clear();
                        dp.selected = 0;
                        dp.selection.clear();
                        dp.implicit_selection = false;
                        dp.load_error = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        });
        if let Some(dp) = self.dual_pane.as_mut() {
            dp.load_task = Some(task);
        }
    }

    /// Re-apply the current hidden-file and sort preferences to the secondary
    /// pane's cached entries without touching disk.
    pub(super) fn refresh_secondary_pane_view(&mut self) {
        let show_hidden = self.settings.show_hidden;
        let order = self.settings.sort.order();
        let same_dir_entries = (self.view == ViewSource::Directory)
            .then(|| self.dual_pane.as_ref().is_some_and(|dp| dp.cwd == self.cwd))
            .filter(|same| *same)
            .map(|_| self.all_entries.clone());
        let Some(dp) = self.dual_pane.as_mut() else {
            return;
        };
        if let Some(fresh) = same_dir_entries {
            dp.all_entries = fresh;
            dp.load_error = None;
            dp.loading = false;
        }
        let previous_focus = dp.entries.get(dp.selected).map(|e| e.path.clone());
        dp.entries = directory_view_entries(&dp.all_entries, show_hidden, order, None);
        reconcile_secondary_selection(
            &dp.entries,
            &mut dp.selected,
            &mut dp.selection,
            &mut dp.implicit_selection,
            previous_focus.as_deref(),
        );
    }

    /// Switch focus between the left and right panes (`Tab` or clicking the
    /// inactive pane).
    pub(super) fn switch_active_pane(&mut self, cx: &mut Context<Self>) {
        if self.view != ViewSource::Directory {
            self.status = "フォルダ表示でのみ左右ペインを切り替えできます".to_string();
            cx.notify();
            return;
        }
        let Some(dp) = self.dual_pane.as_mut() else {
            return;
        };
        invalidate_secondary_load(dp);
        std::mem::swap(&mut self.cwd, &mut dp.cwd);
        std::mem::swap(&mut self.all_entries, &mut dp.all_entries);
        std::mem::swap(&mut self.entries, &mut dp.entries);
        std::mem::swap(&mut self.selected, &mut dp.selected);
        std::mem::swap(&mut self.selection, &mut dp.selection);
        std::mem::swap(&mut self.implicit_selection, &mut dp.implicit_selection);
        std::mem::swap(&mut self.history, &mut dp.history);
        std::mem::swap(&mut self.scroll_handle, &mut dp.scroll_handle);
        self.pending_select = None;
        self.pending_rename = None;
        dp.active_side = dp.active_side.opposite();
        let active_label = dp.active_side.label();

        self.tabs.sync(self.cwd.clone(), self.history.clone());
        self.status = format!(
            "{active_label}をアクティブにしました: {}",
            display_path(&self.cwd)
        );
        self.reload(cx);
        cx.notify();
    }

    /// Activate the secondary pane and optionally select or open a clicked row.
    pub(super) fn focus_secondary_pane_at(
        &mut self,
        index: Option<usize>,
        open_dir: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.is_dual_pane() || self.view != ViewSource::Directory {
            if self.is_dual_pane() {
                self.status = "フォルダ表示でのみ左右ペインを切り替えできます".to_string();
                cx.notify();
            }
            return;
        }
        self.switch_active_pane(cx);
        if let Some(idx) = index {
            if let Some(entry) = self.entries.get(idx).cloned() {
                self.selected = idx;
                self.selection.select_single(entry.path.clone());
                self.implicit_selection = false;
                if open_dir && entry.is_dir {
                    self.navigate_to(entry.path, cx);
                } else {
                    cx.notify();
                }
            }
        }
    }

    /// Open the active pane's current directory in the opposite pane.
    pub(super) fn sync_opposite_pane_to_active(&mut self, cx: &mut Context<Self>) {
        if self.view != ViewSource::Directory {
            self.status = "フォルダ表示でのみ反対ペインを同期できます".to_string();
            cx.notify();
            return;
        }
        let target = self.cwd.clone();
        let Some(dp) = self.dual_pane.as_mut() else {
            return;
        };
        reset_secondary_for_directory(dp, target);
        self.status = format!("反対ペインを同期しました: {}", display_path(&self.cwd));
        self.reload_secondary_pane(cx);
        cx.notify();
    }

    /// Swap the left and right pane directories while keeping the active side.
    pub(super) fn swap_panes(&mut self, cx: &mut Context<Self>) {
        if self.view != ViewSource::Directory {
            self.status = "フォルダ表示でのみ左右ペインを入れ替えできます".to_string();
            cx.notify();
            return;
        }
        let Some(dp) = self.dual_pane.as_mut() else {
            return;
        };
        invalidate_secondary_load(dp);
        std::mem::swap(&mut self.cwd, &mut dp.cwd);
        std::mem::swap(&mut self.all_entries, &mut dp.all_entries);
        std::mem::swap(&mut self.entries, &mut dp.entries);
        std::mem::swap(&mut self.selected, &mut dp.selected);
        std::mem::swap(&mut self.selection, &mut dp.selection);
        std::mem::swap(&mut self.implicit_selection, &mut dp.implicit_selection);
        std::mem::swap(&mut self.history, &mut dp.history);
        std::mem::swap(&mut self.scroll_handle, &mut dp.scroll_handle);
        self.pending_select = None;
        self.pending_rename = None;
        self.tabs.sync(self.cwd.clone(), self.history.clone());
        self.status = "左右ペインを入れ替えました".to_string();
        self.reload(cx);
        self.reload_secondary_pane(cx);
        cx.notify();
    }

    /// Copy (`cut == false`) or move (`cut == true`) the active pane's selected
    /// entries directly into the opposite pane's directory.
    pub(super) fn transfer_to_opposite_pane(&mut self, cut: bool, cx: &mut Context<Self>) {
        if self.view != ViewSource::Directory {
            self.status = "フォルダ表示でのみ反対ペインへの転送を実行できます".to_string();
            cx.notify();
            return;
        }
        if self.op_task.is_some() {
            self.status = STATUS_OP_RUNNING.to_string();
            cx.notify();
            return;
        }
        let Some(target_dir) = self.dual_pane.as_ref().map(|dp| dp.cwd.clone()) else {
            return;
        };
        if is_same_dir_cross_pane_move(cut, &self.cwd, &target_dir) {
            self.status = "左右のペインが同じフォルダのため移動をスキップしました".to_string();
            cx.notify();
            return;
        }
        if reject_drop_destination(std::fs::metadata(&target_dir)) {
            self.status = STATUS_DROP_NO_DESTINATION.to_string();
            cx.notify();
            return;
        }
        let paths = self.action_paths();
        if paths.is_empty() {
            self.status = "転送対象が選択されていません".to_string();
            cx.notify();
            return;
        }
        self.run_transfer(target_dir, paths, cut, false, String::new(), cx);
    }

    /// Compact header bar shown above each pane in dual-pane mode.
    pub(super) fn render_pane_header(
        &self,
        side: PaneSide,
        is_active: bool,
        path: &Path,
        count: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.palette;
        let arrow = side.transfer_arrow();
        let has_sel = self.view == ViewSource::Directory && self.selected_entry().is_some();

        let badge = div()
            .px_2()
            .py(px(1.0))
            .rounded_sm()
            .text_xs()
            .font_weight(if is_active {
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
            })
            .bg(rgb(if is_active { p.blue } else { p.surface }))
            .text_color(rgb(if is_active { p.base } else { p.subtext }))
            .child(side.label());

        let path_label = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_xs()
            .text_color(rgb(if is_active { p.text } else { p.subtext }))
            .child(display_path(path));

        let count_label = div()
            .flex_shrink_0()
            .text_xs()
            .text_color(rgb(p.muted))
            .child(format!("{count} 件"));

        let mut bar = div()
            .id(if is_active {
                "dual-pane-header-active"
            } else {
                "dual-pane-header-inactive"
            })
            .w_full()
            .h(px(28.0))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .bg(rgb(if is_active { p.mantle } else { p.base }))
            .border_b_1()
            .border_color(rgb(if is_active { p.blue } else { p.surface }))
            .when(!is_active, |el| {
                el.cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.switch_active_pane(cx);
                    }))
            })
            .child(badge)
            .child(path_label)
            .child(count_label);

        if is_active {
            let copy_btn = div()
                .id("dual-pane-copy")
                .px_2()
                .py(px(1.0))
                .rounded_sm()
                .text_xs()
                .bg(rgb(p.surface))
                .text_color(rgb(if has_sel { p.text } else { p.muted }))
                .when(has_sel, |el| {
                    el.cursor_pointer()
                        .hover(move |s| s.bg(rgb(p.overlay)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.focus_handle.focus(window, cx);
                            this.transfer_to_opposite_pane(false, cx);
                        }))
                })
                .tooltip(|window, cx| {
                    Tooltip::new("選択項目を反対ペインへコピー").build(window, cx)
                })
                .child(format!("コピー{arrow}"));

            let move_btn = div()
                .id("dual-pane-move")
                .px_2()
                .py(px(1.0))
                .rounded_sm()
                .text_xs()
                .bg(rgb(p.surface))
                .text_color(rgb(if has_sel { p.text } else { p.muted }))
                .when(has_sel, |el| {
                    el.cursor_pointer()
                        .hover(move |s| s.bg(rgb(p.overlay)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.focus_handle.focus(window, cx);
                            this.transfer_to_opposite_pane(true, cx);
                        }))
                })
                .tooltip(|window, cx| Tooltip::new("選択項目を反対ペインへ移動").build(window, cx))
                .child(format!("移動{arrow}"));

            let sync_btn = div()
                .id("dual-pane-sync")
                .px_1()
                .py(px(1.0))
                .rounded_sm()
                .text_xs()
                .bg(rgb(p.surface))
                .text_color(rgb(p.text))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(p.overlay)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.sync_opposite_pane_to_active(cx);
                }))
                .tooltip(|window, cx| {
                    Tooltip::new("反対ペインを同じフォルダに同期").build(window, cx)
                })
                .child("=");

            let swap_btn = div()
                .id("dual-pane-swap")
                .px_1()
                .py(px(1.0))
                .rounded_sm()
                .text_xs()
                .bg(rgb(p.surface))
                .text_color(rgb(p.text))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(p.overlay)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.swap_panes(cx);
                }))
                .tooltip(|window, cx| Tooltip::new("左右のペインを入れ替え").build(window, cx))
                .child("⇄");

            bar = bar
                .child(copy_btn)
                .child(move_btn)
                .child(sync_btn)
                .child(swap_btn);
        }

        div().w_full().child(bar)
    }

    /// Render the inactive (secondary) pane with its own scrollable file list
    /// and drag-drop target.
    pub(super) fn render_secondary_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let Some(dp) = self.dual_pane.as_ref() else {
            return div().into_any_element();
        };
        let side = dp.active_side.opposite();
        let entry_count = dp.entries.len();
        let header = self.render_pane_header(side, false, &dp.cwd, entry_count, cx);
        let secondary_cwd = dp.cwd.clone();
        let secondary_cwd_ext = dp.cwd.clone();

        let body: AnyElement = if dp.loading && entry_count == 0 {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(rgb(p.muted))
                .child("読み込み中…")
                .into_any_element()
        } else if let Some(err) = &dp.load_error {
            div()
                .flex_1()
                .p_4()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(rgb(p.red))
                .child(format!("読み込みエラー: {err}"))
                .into_any_element()
        } else if entry_count == 0 {
            div()
                .id("dual-pane-secondary-empty")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(rgb(p.muted))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.switch_active_pane(cx);
                }))
                .child("フォルダは空です（クリックして切り替え）")
                .into_any_element()
        } else {
            let list = uniform_list(
                "dual-pane-secondary-list",
                entry_count,
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    let p = this.palette;
                    let Some(dp) = this.dual_pane.as_ref() else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|ix| {
                            let entry = dp.entries.get(ix)?;
                            let is_sel = ix == dp.selected;
                            let icon = if entry.is_dir {
                                IconName::Folder
                            } else if entry.is_symlink {
                                IconName::Link2
                            } else {
                                icon_for_entry(entry)
                            };
                            let icon_color = if entry.is_dir { p.blue } else { p.subtext };
                            let size_text = if entry.is_dir {
                                "—".to_string()
                            } else {
                                human_size(entry.size)
                            };
                            Some(
                                div()
                                    .id(("dual-pane-row", ix))
                                    .w_full()
                                    .h(px(28.0))
                                    .px_3()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .cursor_pointer()
                                    .bg(rgb(if is_sel { p.surface } else { p.base }))
                                    .hover(move |s| s.bg(rgb(p.surface)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(
                                            move |this,
                                                  event: &gpui_kit::gpui::MouseDownEvent,
                                                  window,
                                                  cx| {
                                                this.focus_handle.focus(window, cx);
                                                this.focus_secondary_pane_at(
                                                    Some(ix),
                                                    event.click_count >= 2,
                                                    cx,
                                                );
                                            },
                                        ),
                                    )
                                    .child(
                                        Icon::new(icon).size(px(14.0)).text_color(rgb(icon_color)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .text_color(rgb(p.subtext))
                                            .child(entry.name_text.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(rgb(p.muted))
                                            .child(size_text),
                                    ),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&dp.scroll_handle)
            .size_full();
            div().flex_1().min_h_0().child(list).into_any_element()
        };

        div()
            .id("dual-pane-secondary")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(p.base))
            .border_t_2()
            .border_color(rgb(p.surface))
            .on_drop::<ExternalPaths>(cx.listener(
                move |this, paths: &ExternalPaths, _window, cx| {
                    this.drop_external_into(secondary_cwd_ext.clone(), paths.paths().to_vec(), cx);
                },
            ))
            .on_drop::<RowDragPaths>(cx.listener(move |this, paths: &RowDragPaths, _window, cx| {
                let resolved = this.batch_paths_for_row(&paths.row_path);
                this.drop_internal_into(resolved, secondary_cwd.clone(), cx);
            }))
            .child(header)
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn test_file_entry(path: &str, size: u64) -> Entry {
        let path_buf = PathBuf::from(path);
        let name_str = path_buf
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        Entry {
            name: OsString::from(&name_str),
            name_text: name_str.clone(),
            sort_key: name_str.to_lowercase(),
            path: path_buf,
            is_dir: false,
            is_file: true,
            is_symlink: false,
            size,
            modified: None,
        }
    }

    #[test]
    fn pane_side_opposite_label_and_arrow_are_symmetric() {
        assert_eq!(PaneSide::Left.opposite(), PaneSide::Right);
        assert_eq!(PaneSide::Right.opposite(), PaneSide::Left);
        assert_eq!(PaneSide::Left.label(), "左ペイン");
        assert_eq!(PaneSide::Right.label(), "右ペイン");
        assert_eq!(PaneSide::Left.transfer_arrow(), "→");
        assert_eq!(PaneSide::Right.transfer_arrow(), "←");
    }

    #[test]
    fn same_dir_cross_pane_move_blocks_only_identical_moves() {
        let a = Path::new("/tmp/a");
        let b = Path::new("/tmp/b");
        assert!(is_same_dir_cross_pane_move(true, a, a));
        assert!(!is_same_dir_cross_pane_move(false, a, a));
        assert!(!is_same_dir_cross_pane_move(true, a, b));
        assert!(!is_same_dir_cross_pane_move(false, a, b));
    }

    #[cfg(unix)]
    #[test]
    fn same_dir_cross_pane_move_resolves_aliases_and_falls_back_lexically() {
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-dual-same-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let real = dir.join("real");
        let alias = dir.join("alias");
        std::fs::create_dir_all(&real).unwrap();
        std::os::unix::fs::symlink(&real, &alias).unwrap();

        assert!(is_same_dir_cross_pane_move(true, &real, &alias));
        assert!(!is_same_dir_cross_pane_move(false, &real, &alias));

        // Both canonicalize calls fail for vanished paths: use lexical comparison.
        let missing_a = dir.join("missing-a");
        let missing_b = dir.join("missing-b");
        assert!(is_same_dir_cross_pane_move(true, &missing_a, &missing_a));
        assert!(!is_same_dir_cross_pane_move(true, &missing_a, &missing_b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dual_pane_seed_entries_drops_non_directory_rows() {
        let entry = test_file_entry("/tmp/result.txt", 10);
        let (all, visible) = dual_pane_seed_entries(true, vec![entry.clone()], vec![entry.clone()]);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].path, entry.path);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].path, entry.path);

        let (all, visible) = dual_pane_seed_entries(false, vec![entry.clone()], vec![entry]);
        assert!(all.is_empty());
        assert!(visible.is_empty());

        let source = include_str!("dual_pane.rs");
        let toggle = &source[source
            .find("pub(super) fn toggle_dual_pane(")
            .expect("missing toggle_dual_pane")..];
        assert!(
            toggle.contains("dual_pane_seed_entries(")
                && toggle.contains("self.view == ViewSource::Directory"),
            "toggle_dual_pane must gate the seed on directory view"
        );
    }

    #[test]
    fn dual_pane_state_starts_on_left_with_clean_defaults() {
        let state = DualPaneState::new(PathBuf::from("/tmp"), Vec::new(), Vec::new());
        assert_eq!(state.active_side, PaneSide::Left);
        assert_eq!(state.cwd, PathBuf::from("/tmp"));
        assert!(!state.loading);
        assert!(state.load_error.is_none());
        assert_eq!(state.generation, 0);
        assert!(!state.implicit_selection);
    }

    #[test]
    fn invalidate_secondary_load_bumps_generation_and_clears_loading_state() {
        let mut state = DualPaneState::new(PathBuf::from("/tmp/a"), Vec::new(), Vec::new());
        state.generation = 4;
        state.loading = true;
        state.load_error = Some("stale".to_string());
        invalidate_secondary_load(&mut state);
        assert_eq!(state.generation, 5);
        assert!(!state.loading);
        assert!(state.load_error.is_none());
        assert!(state.load_task.is_none());
    }

    #[test]
    fn reset_secondary_for_directory_clears_stale_entries_and_selection() {
        let entry = test_file_entry("/tmp/a/old.txt", 10);
        let mut state = DualPaneState::new(
            PathBuf::from("/tmp/a"),
            vec![entry.clone()],
            vec![entry.clone()],
        );
        state.selected = 0;
        state.selection.select_single(entry.path.clone());
        state.load_error = Some("err".to_string());
        reset_secondary_for_directory(&mut state, PathBuf::from("/tmp/b"));
        assert_eq!(state.cwd, PathBuf::from("/tmp/b"));
        assert!(state.all_entries.is_empty());
        assert!(state.entries.is_empty());
        assert!(state.selection.is_empty());
        assert!(state.load_error.is_none());
        assert!(state.loading);
    }

    #[test]
    fn reconcile_secondary_selection_remaps_cursor_by_path_after_reorder() {
        let a = test_file_entry("/tmp/a.txt", 1);
        let b = test_file_entry("/tmp/b.txt", 2);
        let mut selected = 0;
        let mut selection = Selection::default();
        selection.select_single(b.path.clone());
        let mut implicit = false;
        // Reordered so b.txt is now at index 1
        reconcile_secondary_selection(
            &[a, b.clone()],
            &mut selected,
            &mut selection,
            &mut implicit,
            Some(&b.path),
        );
        assert_eq!(selected, 1);
        assert!(selection.contains(&b.path));
        assert!(!implicit);
    }
}
