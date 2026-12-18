// SPDX-License-Identifier: AGPL-3.0-or-later
//! Left navigation sidebar (places, bookmarks, mounts) and its drag-and-drop handlers.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::ContextMenuExt;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Icon;
use gpui_kit::gpui::prelude::FluentBuilder;
use gpui_kit::gpui::{
    div, px, rgb, Context, Div, ExternalPaths, FontWeight, InteractiveElement, MouseButton,
    ParentElement, Stateful, StatefulInteractiveElement, Styled,
};

use crate::bookmark_ops::labeled_display_name;
use crate::layout::resolved_sidebar_width;
use crate::status_format::tab_label;
use crate::strings::*;
use crate::{Explorer, RowDragPaths, ViewSource};

impl Explorer {
    /// Attach middle-click ("open in new tab") to a sidebar directory row.
    pub(super) fn sidebar_middle_click_handler(
        &self,
        row: Stateful<Div>,
        target: PathBuf,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        row.on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.new_tab_at(target.clone(), cx);
                cx.stop_propagation();
            }),
        )
    }

    /// BM08: make a sidebar location row a drop destination.
    ///
    /// Reuses the exact row-drop pipeline (`drop_internal_into` /
    /// `drop_external_into`), so OS drops are copies with rename-on-conflict,
    /// internal drags are filtered the same way, and drops are refused outside
    /// the directory view or while an operation is running. Trash rows are
    /// deliberately never passed here.
    pub(super) fn sidebar_drop_handlers(
        &self,
        row: Stateful<Div>,
        target: PathBuf,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let external = target.clone();
        row.on_drop::<ExternalPaths>(cx.listener(
            move |this, paths: &ExternalPaths, _window, cx| {
                this.drop_external_into(external.clone(), paths.paths().to_vec(), cx);
            },
        ))
        .on_drop::<RowDragPaths>(cx.listener(
            move |this, paths: &RowDragPaths, _window, cx| {
                let resolved = this.batch_paths_for_row(&paths.row_path);
                this.drop_internal_into(resolved, target.clone(), cx);
            },
        ))
    }

    pub(super) fn sidebar(
        &self,
        viewport_width: f32,
        forced_open: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = resolved_sidebar_width(viewport_width, forced_open);
        // Without the Ctrl+B override a phone-sized viewport collapses the
        // sidebar entirely instead of squeezing its rows into an unreadable
        // strip. The toggle deliberately uses the full 190px so the rows stay
        // legible; `FocusSidebar` alone only navigates to Home.
        if width <= 0.0 {
            return div().w(px(0.0)).h_full();
        }
        let p = self.palette;
        let sidebar = div()
            .w(px(width))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(p.mantle))
            .border_r_1()
            .border_color(rgb(p.surface))
            .py_2()
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("場所"),
            );
        // U-16: nine places plus bookmarks/recent/drives can exceed the window
        // height. Keep the header fixed and make only the list area scrollable;
        // `min_h_0` lets this flex child shrink so overflow can take effect.
        let mut scroll_area = div()
            .id("sidebar-scroll")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll();
        // Cached places only: no `dirs::*_dir()` / `is_dir()` I/O in render.
        for (index, place) in self.places.iter().enumerate() {
            let existing = place.exists;
            let is_trash = place.trash;
            let active = if is_trash {
                self.view == ViewSource::Trash
            } else {
                self.view == ViewSource::Directory
                    && place
                        .path
                        .as_ref()
                        .is_some_and(|target| target == &self.cwd)
            };
            let mut row = div()
                .id(20_000 + index as u64)
                .mx_2()
                .px_2()
                .h(px(30.0))
                .rounded_md()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(if existing { rgb(p.subtext) } else { rgb(p.dim) })
                .border_l_2()
                .border_color(if active { rgb(p.blue) } else { rgb(p.mantle) })
                .when(active, |row| {
                    row.bg(rgb(p.surface))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.text))
                })
                .when(!existing, |row| {
                    row.tooltip(move |window, cx| {
                        Tooltip::new(STATUS_PLACE_GONE_HINT).build(window, cx)
                    })
                })
                .child(Icon::new(place.icon))
                .child(place.label);
            if is_trash {
                row = row
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(p.surface)))
                    .on_click(cx.listener(|this, _event, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.enter_trash(cx);
                    }));
                scroll_area =
                    scroll_area.child(row.context_menu(Self::sidebar_trash_menu(cx.entity())));
            } else if let Some(target) = place.path.clone().filter(|_| existing) {
                let click_target = target.clone();
                row = row
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(p.surface)))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.navigate_to(click_target.clone(), cx);
                    }));
                row = self.sidebar_middle_click_handler(row, target.clone(), cx);
                // BM08: a file dropped on a location goes into that folder,
                // not into the currently displayed directory.
                row = self.sidebar_drop_handlers(row, target.clone(), cx);
                scroll_area = scroll_area
                    .child(row.context_menu(Self::sidebar_dir_menu(cx.entity(), target)));
            } else {
                scroll_area = scroll_area.child(row);
            }
        }
        if !self.bookmarks.is_empty() {
            scroll_area = scroll_area.child(
                div()
                    .mt_2()
                    .pt_2()
                    .pb_1()
                    .border_t_1()
                    .border_color(rgb(p.surface))
                    .px_3()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("ブックマーク"),
            );
            for (index, path) in self.bookmarks.iter().enumerate() {
                let active = self.view == ViewSource::Directory && path == &self.cwd;
                let label =
                    labeled_display_name(&tab_label(path), self.settings.bookmark_label(path));
                let target = path.clone();
                let row = div()
                    .id(32_000 + index as u64)
                    .mx_2()
                    .px_2()
                    .h(px(30.0))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(rgb(p.subtext))
                    .border_l_2()
                    .border_color(if active { rgb(p.blue) } else { rgb(p.mantle) })
                    .when(active, |row| {
                        row.bg(rgb(p.surface))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                    })
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(p.surface)))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.navigate_to(target.clone(), cx);
                    }))
                    .child(Icon::new(IconName::Star))
                    .child(div().min_w_0().truncate().child(label));
                let row = self.sidebar_middle_click_handler(row, path.clone(), cx);
                let row = self.sidebar_drop_handlers(row, path.clone(), cx);
                scroll_area = scroll_area
                    .child(row.context_menu(Self::sidebar_dir_menu(cx.entity(), path.clone())));
            }
        }
        let recent = &self.recent;
        if !recent.is_empty() {
            scroll_area = scroll_area.child(
                div()
                    .mt_2()
                    .pt_2()
                    .pb_1()
                    .border_t_1()
                    .border_color(rgb(p.surface))
                    .px_3()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("最近"),
            );
            for (index, path) in recent.iter().enumerate() {
                let active = self.view == ViewSource::Directory && path == &self.cwd;
                let label =
                    labeled_display_name(&tab_label(path), self.settings.bookmark_label(path));
                let target = path.clone();
                let row = div()
                    .id(31_000 + index as u64)
                    .mx_2()
                    .px_2()
                    .h(px(30.0))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(rgb(p.subtext))
                    .border_l_2()
                    .border_color(if active { rgb(p.blue) } else { rgb(p.mantle) })
                    .when(active, |row| {
                        row.bg(rgb(p.surface))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                    })
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(p.surface)))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.navigate_to(target.clone(), cx);
                    }))
                    .child(Icon::new(IconName::Clock))
                    .child(div().min_w_0().truncate().child(label));
                let row = self.sidebar_middle_click_handler(row, path.clone(), cx);
                let row = self.sidebar_drop_handlers(row, path.clone(), cx);
                scroll_area = scroll_area
                    .child(row.context_menu(Self::sidebar_dir_menu(cx.entity(), path.clone())));
            }
        }
        if !self.mounts.is_empty() {
            scroll_area = scroll_area.child(
                div()
                    .mt_2()
                    .pt_2()
                    .pb_1()
                    .border_t_1()
                    .border_color(rgb(p.surface))
                    .px_3()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(p.muted))
                    .child("ドライブ"),
            );
            for (index, mount) in self.mounts.iter().enumerate() {
                let active = self.view == ViewSource::Directory && mount.path == self.cwd;
                // Root mounts use the OS-specific label (`/` on POSIX, the
                // drive letter such as `C:` on Windows) instead of a
                // hardcoded POSIX string.
                let label = if crate::model::is_root_path(&mount.path) {
                    crate::model::root_display_for_platform(&mount.path)
                } else {
                    mount.path.display().to_string()
                };
                // Surface the previously unused device/fs fields on hover.
                let detail = format!(
                    "{} · {} · {}",
                    mount.path.display(),
                    mount.fs_type,
                    mount.source
                );
                let target = mount.path.clone();
                let row = div()
                    .id(30_000 + index as u64)
                    .mx_2()
                    .px_2()
                    .h(px(30.0))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(rgb(p.subtext))
                    .border_l_2()
                    .border_color(if active { rgb(p.blue) } else { rgb(p.mantle) })
                    .when(active, |row| {
                        row.bg(rgb(p.surface))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.text))
                    })
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(p.surface)))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.navigate_to(target.clone(), cx);
                    }))
                    .tooltip(move |window, cx| Tooltip::new(detail.clone()).build(window, cx))
                    .child(Icon::new(IconName::HardDrive))
                    .child(div().min_w_0().truncate().child(label));
                let row = self.sidebar_middle_click_handler(row, mount.path.clone(), cx);
                let row = self.sidebar_drop_handlers(row, mount.path.clone(), cx);
                scroll_area = scroll_area.child(
                    row.context_menu(Self::sidebar_dir_menu(cx.entity(), mount.path.clone())),
                );
            }
        }
        sidebar.child(scroll_area)
    }
}
