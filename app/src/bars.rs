// SPDX-License-Identifier: AGPL-3.0-or-later
//! Chrome bars rendered around the `Explorer` main pane (tab bar, toolbar,
//! location bar, search / history / saved-search bars, and status bar).
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::prelude::FluentBuilder;
use gpui_kit::gpui::{
    div, px, rgb, AppContext, ClickEvent, Context, Div, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, StatefulInteractiveElement, Styled, Window,
};

use crate::modals::ActiveModal;
use crate::model::{breadcrumb_segments, display_path, human_datetime, parent_dir};
use crate::settings::ViewLayout;
use crate::settings_status::saved_search_caption;
use crate::status_format::{
    format_multi_selection_summary, format_selected, format_selection_status,
    load_error_display_text, tab_label, version_label, visible_secondary_slots, SecondarySlot,
};
use crate::strings::*;
use crate::toolbar_buttons::{icon_button, icon_button_active, toolbar_separator};
use crate::view_routing::forward_enabled;
use crate::{trash_view, Explorer, SearchKind, SearchMode, SearchScope, ViewSource};

impl Explorer {
    /// Standard desktop menu bar (ファイル / 編集 / 表示 / 移動 / ヘルプ).
    pub(super) fn menu_bar(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let entity = cx.entity();

        let file_weak = entity.downgrade();
        let file_btn = Button::new("menu-file")
            .ghost()
            .xsmall()
            .label("ファイル")
            .dropdown_menu(move |menu, _window, menu_cx| {
                let (in_dir, can_open_tab, has_sel, selected_path) = file_weak
                    .update(menu_cx, |this, _cx| {
                        (
                            this.view == ViewSource::Directory,
                            this.tabs.can_open_tab(),
                            this.selected_entry().is_some(),
                            this.selected_entry().map(|e| e.path.clone()),
                        )
                    })
                    .unwrap_or((false, false, false, None));
                let w_tab = file_weak.clone();
                let w_dir = file_weak.clone();
                let w_ren = file_weak.clone();
                let w_del = file_weak.clone();
                let w_prop = file_weak.clone();
                let w_term = file_weak.clone();
                let w_cfg = file_weak.clone();
                menu.item(
                    PopupMenuItem::new("新しいタブ (Ctrl+T)")
                        .icon(Icon::new(IconName::Plus))
                        .disabled(!in_dir || !can_open_tab)
                        .on_click(move |_, _window, cx| {
                            let _ = w_tab.update(cx, |this, cx| this.new_tab(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("新規フォルダ (Ctrl+Shift+N)")
                        .icon(Icon::new(IconName::FolderPlus))
                        .disabled(!in_dir)
                        .on_click(move |_, _window, cx| {
                            let _ = w_dir.update(cx, |this, cx| this.new_folder(cx));
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("名前変更 (F2)")
                        .icon(Icon::new(IconName::SquarePen))
                        .disabled(!in_dir || !has_sel)
                        .on_click(move |_, window, cx| {
                            let _ = w_ren.update(cx, |this, cx| this.start_rename(window, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("ゴミ箱へ移動 (Delete)")
                        .icon(Icon::new(IconName::Trash))
                        .disabled(!in_dir || !has_sel)
                        .on_click(move |_, window, cx| {
                            let _ = w_del.update(cx, |this, cx| this.trash_selected(window, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("プロパティ (Ctrl+I)")
                        .icon(Icon::new(IconName::Info))
                        .disabled(!in_dir || selected_path.is_none())
                        .on_click(move |_, _window, cx| {
                            if let Some(path) = selected_path.clone() {
                                let _ =
                                    w_prop.update(cx, |this, cx| this.open_properties(path, cx));
                            }
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("ターミナルで開く (F4)")
                        .icon(Icon::new(IconName::SquareTerminal))
                        .disabled(!in_dir)
                        .on_click(move |_, _window, cx| {
                            let _ =
                                w_term.update(cx, |this, cx| this.open_terminal_for_selection(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("設定 (Ctrl+,)")
                        .icon(Icon::new(IconName::Settings))
                        .on_click(move |_, window, cx| {
                            let _ = w_cfg.update(cx, |this, cx| this.open_settings_ui(window, cx));
                        }),
                )
            });

        let edit_weak = entity.downgrade();
        let edit_btn = Button::new("menu-edit")
            .ghost()
            .xsmall()
            .label("編集")
            .dropdown_menu(move |menu, _window, menu_cx| {
                let (in_dir, in_trash, has_sel, can_paste, can_undo, can_redo) = edit_weak
                    .update(menu_cx, |this, _cx| {
                        (
                            this.view == ViewSource::Directory,
                            this.view == ViewSource::Trash,
                            this.selected_entry().is_some(),
                            this.clipboard.is_some(),
                            this.undo.can_undo(),
                            this.undo.can_redo(),
                        )
                    })
                    .unwrap_or((false, false, false, false, false, false));
                let w_copy = edit_weak.clone();
                let w_cut = edit_weak.clone();
                let w_paste = edit_weak.clone();
                let w_cpath = edit_weak.clone();
                let w_all = edit_weak.clone();
                let w_undo = edit_weak.clone();
                let w_redo = edit_weak.clone();
                menu.item(
                    PopupMenuItem::new("コピー (Ctrl+C)")
                        .icon(Icon::new(IconName::Copy))
                        .disabled(in_trash || !has_sel)
                        .on_click(move |_, _window, cx| {
                            let _ = w_copy.update(cx, |this, cx| this.copy_selected(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("切り取り (Ctrl+X)")
                        .icon(Icon::new(IconName::Scissors))
                        .disabled(!in_dir || !has_sel)
                        .on_click(move |_, _window, cx| {
                            let _ = w_cut.update(cx, |this, cx| this.cut_selected(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("貼り付け (Ctrl+V)")
                        .icon(Icon::new(IconName::ClipboardPaste))
                        .disabled(!in_dir || !can_paste)
                        .on_click(move |_, _window, cx| {
                            let _ = w_paste.update(cx, |this, cx| this.paste(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("パスをコピー (Ctrl+Shift+C)")
                        .icon(Icon::new(IconName::Copy))
                        .disabled(in_trash)
                        .on_click(move |_, _window, cx| {
                            let _ = w_cpath.update(cx, |this, cx| this.copy_path_for_selection(cx));
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("すべて選択 (Ctrl+A)")
                        .icon(Icon::new(IconName::Check))
                        .on_click(move |_, _window, cx| {
                            let _ = w_all.update(cx, |this, cx| this.select_all(cx));
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("元に戻す (Ctrl+Z)")
                        .icon(Icon::new(IconName::Undo2))
                        .disabled(!can_undo)
                        .on_click(move |_, _window, cx| {
                            let _ = w_undo.update(cx, |this, cx| this.undo_last(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("やり直す (Ctrl+Shift+Z)")
                        .icon(Icon::new(IconName::Redo2))
                        .disabled(!can_redo)
                        .on_click(move |_, _window, cx| {
                            let _ = w_redo.update(cx, |this, cx| this.redo_last(cx));
                        }),
                )
            });

        let view_weak = entity.downgrade();
        let view_btn = Button::new("menu-view")
            .ghost()
            .xsmall()
            .label("表示")
            .dropdown_menu(move |menu, _window, menu_cx| {
                let (layout, show_hidden, in_dir, preview_open, dual_pane, has_sel) = view_weak
                    .update(menu_cx, |this, _cx| {
                        (
                            this.settings.view,
                            this.settings.show_hidden,
                            this.view == ViewSource::Directory,
                            this.preview().is_some(),
                            this.is_dual_pane(),
                            this.selected_entry().is_some(),
                        )
                    })
                    .unwrap_or((ViewLayout::Details, false, true, false, false, false));
                let w_det = view_weak.clone();
                let w_grid = view_weak.clone();
                let w_dual = view_weak.clone();
                let w_switch = view_weak.clone();
                let w_dp_copy = view_weak.clone();
                let w_dp_move = view_weak.clone();
                let w_dp_sync = view_weak.clone();
                let w_dp_swap = view_weak.clone();
                let w_hid = view_weak.clone();
                let w_prev = view_weak.clone();
                let w_sb = view_weak.clone();
                let w_rel = view_weak.clone();
                menu.item(
                    PopupMenuItem::new("詳細リスト")
                        .icon(Icon::new(IconName::List))
                        .checked(layout == ViewLayout::Details)
                        .on_click(move |_, _window, cx| {
                            let _ =
                                w_det.update(cx, |this, cx| this.set_view(ViewLayout::Details, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("アイコングリッド")
                        .icon(Icon::new(IconName::LayoutGrid))
                        .checked(layout == ViewLayout::Icons)
                        .on_click(move |_, _window, cx| {
                            let _ =
                                w_grid.update(cx, |this, cx| this.set_view(ViewLayout::Icons, cx));
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("左右2ペインモード")
                        .icon(Icon::new(IconName::PanelLeft))
                        .checked(dual_pane)
                        .on_click(move |_, _window, cx| {
                            let _ = w_dual.update(cx, |this, cx| this.toggle_dual_pane(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("反対ペインへ切替 (Tab)")
                        .disabled(!dual_pane || !in_dir)
                        .on_click(move |_, _window, cx| {
                            let _ = w_switch.update(cx, |this, cx| this.switch_active_pane(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("反対ペインへコピー")
                        .icon(Icon::new(IconName::Copy))
                        .disabled(!dual_pane || !in_dir || !has_sel)
                        .on_click(move |_, _window, cx| {
                            let _ = w_dp_copy
                                .update(cx, |this, cx| this.transfer_to_opposite_pane(false, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("反対ペインへ移動")
                        .icon(Icon::new(IconName::Scissors))
                        .disabled(!dual_pane || !in_dir || !has_sel)
                        .on_click(move |_, _window, cx| {
                            let _ = w_dp_move
                                .update(cx, |this, cx| this.transfer_to_opposite_pane(true, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("左右ペインを同期 (=)")
                        .disabled(!dual_pane || !in_dir)
                        .on_click(move |_, _window, cx| {
                            let _ = w_dp_sync
                                .update(cx, |this, cx| this.sync_opposite_pane_to_active(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("左右ペインを入れ替え (⇄)")
                        .disabled(!dual_pane || !in_dir)
                        .on_click(move |_, _window, cx| {
                            let _ = w_dp_swap.update(cx, |this, cx| this.swap_panes(cx));
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("隠しファイルを表示 (Ctrl+H)")
                        .checked(show_hidden)
                        .disabled(!in_dir)
                        .on_click(move |_, _window, cx| {
                            let _ = w_hid.update(cx, |this, cx| this.toggle_hidden(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("クイックプレビュー (Space)")
                        .icon(Icon::new(IconName::FileText))
                        .checked(preview_open)
                        .disabled(!in_dir && !preview_open)
                        .on_click(move |_, _window, cx| {
                            let _ = w_prev.update(cx, |this, cx| {
                                if this.preview().is_some() {
                                    this.close_preview(cx);
                                } else {
                                    this.open_preview_selected(cx);
                                }
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new("サイドバー切替 (Ctrl+B)")
                        .icon(Icon::new(IconName::PanelLeft))
                        .on_click(move |_, _window, cx| {
                            let _ = w_sb.update(cx, |this, cx| {
                                this.sidebar_forced_open = !this.sidebar_forced_open;
                                cx.notify();
                            });
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("再読み込み (F5)")
                        .icon(Icon::new(IconName::RefreshCw))
                        .on_click(move |_, _window, cx| {
                            let _ = w_rel.update(cx, |this, cx| this.reload_for_view(cx));
                        }),
                )
            });

        let go_weak = entity.downgrade();
        let go_btn = Button::new("menu-go")
            .ghost()
            .xsmall()
            .label("移動")
            .dropdown_menu(move |menu, _window, menu_cx| {
                let (in_dir, can_back, can_fwd, can_up) = go_weak
                    .update(menu_cx, |this, _cx| {
                        (
                            this.view == ViewSource::Directory,
                            this.history.can_go_back() || this.view == ViewSource::Trash,
                            forward_enabled(this.view, this.history.can_go_forward()),
                            this.view == ViewSource::Trash || parent_dir(&this.cwd).is_some(),
                        )
                    })
                    .unwrap_or((false, false, false, false));
                let w_back = go_weak.clone();
                let w_fwd = go_weak.clone();
                let w_up = go_weak.clone();
                let w_home = go_weak.clone();
                let w_loc = go_weak.clone();
                let w_fuz = go_weak.clone();
                let w_tr = go_weak.clone();
                menu.item(
                    PopupMenuItem::new("戻る (Alt+←)")
                        .icon(Icon::new(IconName::ArrowLeft))
                        .disabled(!can_back)
                        .on_click(move |_, _window, cx| {
                            let _ = w_back.update(cx, |this, cx| this.go_back(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("進む (Alt+→)")
                        .icon(Icon::new(IconName::ArrowRight))
                        .disabled(!can_fwd)
                        .on_click(move |_, _window, cx| {
                            let _ = w_fwd.update(cx, |this, cx| this.go_forward(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("上のフォルダ (Alt+↑)")
                        .icon(Icon::new(IconName::ArrowUp))
                        .disabled(!can_up)
                        .on_click(move |_, _window, cx| {
                            let _ = w_up.update(cx, |this, cx| this.go_parent(cx));
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("ホーム")
                        .icon(Icon::new(IconName::House))
                        .on_click(move |_, _window, cx| {
                            if let Some(home) = dirs::home_dir() {
                                let _ = w_home.update(cx, |this, cx| this.navigate_to(home, cx));
                            }
                        }),
                )
                .item(
                    PopupMenuItem::new("パスを入力 (Ctrl+L)")
                        .icon(Icon::new(IconName::FolderOpen))
                        .disabled(!in_dir)
                        .on_click(move |_, window, cx| {
                            let _ = w_loc.update(cx, |this, cx| this.open_location(window, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("クイック移動 (Ctrl+P)")
                        .icon(Icon::new(IconName::Search))
                        .disabled(!in_dir)
                        .on_click(move |_, window, cx| {
                            let _ = w_fuz.update(cx, |this, cx| this.open_fuzzy_jump(window, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("ゴミ箱")
                        .icon(Icon::new(IconName::Trash))
                        .on_click(move |_, _window, cx| {
                            let _ = w_tr.update(cx, |this, cx| this.enter_trash(cx));
                        }),
                )
            });

        let help_weak = entity.downgrade();
        let help_btn = Button::new("menu-help")
            .ghost()
            .xsmall()
            .label("ヘルプ")
            .dropdown_menu(move |menu, _window, _menu_cx| {
                let w_help = help_weak.clone();
                menu.item(
                    PopupMenuItem::new("キーボードショートカット (F1)")
                        .icon(Icon::new(IconName::CircleQuestionMark))
                        .on_click(move |_, _window, cx| {
                            let _ = w_help.update(cx, |this, cx| {
                                this.set_active_modal(Some(ActiveModal::Help), cx);
                                cx.notify();
                            });
                        }),
                )
            });

        div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .py_0p5()
            .bg(rgb(p.mantle))
            .border_b_1()
            .border_color(rgb(p.surface))
            .child(file_btn)
            .child(edit_btn)
            .child(view_btn)
            .child(go_btn)
            .child(help_btn)
    }

    /// Path input bar shown while Ctrl+L is open.
    pub(super) fn location_bar(&self) -> Option<Div> {
        let location = self.location()?;
        let p = self.palette;
        let mut bar = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .bg(rgb(p.mantle))
            .border_b_1()
            .border_color(rgb(p.surface))
            .child(div().text_sm().text_color(rgb(p.subtext)).child("パス:"))
            .child(div().flex_1().child(Input::new(&location.input)))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(crate::strings::LOCATION_BAR_HINT),
            );
        if let Some(error) = &location.error {
            bar = bar.child(div().text_xs().text_color(rgb(p.red)).child(error.clone()));
        }
        Some(bar)
    }

    pub(super) fn search_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let input = self.search.input.as_ref()?;
        let p = self.palette;
        // BB17: search progress uses its own flag. `load.is_loading()` is the
        // directory load state; using it here made the hint depend on an
        // unrelated directory reload and invited reusing `LoadState` for search.
        let hint = if self.search.running {
            crate::strings::SEARCH_IN_PROGRESS_LABEL
        } else {
            crate::strings::SEARCH_BAR_HINT
        };
        let mut modes = div().flex().items_center().gap_1();
        for (mode, label) in [(SearchMode::Name, "名前"), (SearchMode::Content, "内容")] {
            let active = self.search.mode == mode;
            modes = modes.child(
                div()
                    .id(("search-mode", mode as u64))
                    .aria_label(format!("検索モード: {label}"))
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .border_1()
                    .border_color(if active { rgb(p.blue) } else { rgb(p.mantle) })
                    .text_xs()
                    .cursor_pointer()
                    .when(active, |button| {
                        button.bg(rgb(p.surface)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .text_color(if active { rgb(p.text) } else { rgb(p.subtext) })
                    .hover(|style| {
                        style.bg(rgb(p.surface)).border_color(if active {
                            rgb(p.blue)
                        } else {
                            rgb(p.surface)
                        })
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        if this.search.mode == mode {
                            return;
                        }
                        this.search.mode = mode;
                        if mode == SearchMode::Content {
                            this.search.kind = SearchKind::All;
                        }
                        this.run_search(cx);
                    })),
            );
        }
        let mut scopes = div().flex().items_center().gap_1();
        for scope in [
            SearchScope::Current,
            SearchScope::OpenTabs,
            SearchScope::Bookmarks,
        ] {
            let active = self.search.scope == scope;
            scopes = scopes.child(
                div()
                    .id(("search-scope", scope as u64))
                    .aria_label(format!("検索範囲: {}", scope.label()))
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .border_1()
                    .border_color(if active { rgb(p.blue) } else { rgb(p.mantle) })
                    .text_xs()
                    .cursor_pointer()
                    .when(active, |button| {
                        button.bg(rgb(p.surface)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .text_color(if active { rgb(p.text) } else { rgb(p.subtext) })
                    .hover(|style| {
                        style.bg(rgb(p.surface)).border_color(if active {
                            rgb(p.blue)
                        } else {
                            rgb(p.surface)
                        })
                    })
                    .child(scope.label())
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        if this.search.scope == scope {
                            return;
                        }
                        this.search.scope = scope;
                        this.run_search(cx);
                    })),
            );
        }
        let mut kinds = div().flex().items_center().gap_1();
        for (kind, label) in [
            (SearchKind::All, "すべて"),
            (SearchKind::Files, "ファイル"),
            (SearchKind::Dirs, "フォルダ"),
        ] {
            let active = self.search.kind == kind;
            kinds = kinds.child(
                div()
                    .id(("search-kind", kind as u64))
                    .aria_label(format!("対象種別: {label}"))
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .border_1()
                    .border_color(if active { rgb(p.blue) } else { rgb(p.mantle) })
                    .text_xs()
                    .cursor_pointer()
                    .when(active, |button| {
                        button.bg(rgb(p.surface)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .text_color(if active { rgb(p.text) } else { rgb(p.subtext) })
                    .hover(|style| {
                        style.bg(rgb(p.surface)).border_color(if active {
                            rgb(p.blue)
                        } else {
                            rgb(p.surface)
                        })
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.search.kind = kind;
                        this.apply_search_filter(cx);
                    })),
            );
        }
        let extension_input = self.search.ext.as_ref().map(|ext| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().text_xs().text_color(rgb(p.muted)).child("拡張子:"))
                .child(div().w(px(110.0)).child(Input::new(ext)))
        });
        let name_input = self.search.name_filter.as_ref().map(|input| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().text_xs().text_color(rgb(p.muted)).child("名前:"))
                .child(div().w(px(110.0)).child(Input::new(input)))
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .bg(rgb(p.mantle))
                .border_b_1()
                .border_color(rgb(p.surface))
                .child(div().text_sm().text_color(rgb(p.subtext)).child("検索:"))
                .child(div().flex_1().child(Input::new(input)))
                .child(modes)
                .child(scopes)
                .children((self.search.mode == SearchMode::Name).then_some(kinds))
                .children(extension_input)
                .children(name_input)
                .child(div().text_xs().text_color(rgb(p.muted)).child(hint)),
        )
    }

    /// Chips with recent search queries, shown while the query field is empty.
    pub(super) fn search_history_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let input = self.search.input.as_ref()?;
        if !input.read(cx).value().is_empty() || self.settings.recent_searches.is_empty() {
            return None;
        }
        let p = self.palette;
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .bg(rgb(p.mantle))
            .border_b_1()
            .border_color(rgb(p.surface))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child("最近の検索:"),
            );
        for query in self.settings.recent_searches.iter().take(8) {
            let value = query.clone();
            row = row.child(
                div()
                    .id(format!("search-history-{value}"))
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .bg(rgb(p.base))
                    .text_xs()
                    .text_color(rgb(p.subtext))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(p.surface)).text_color(rgb(p.text)))
                    .child(value.clone())
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        if let Some(input) = this.search.input.clone() {
                            input.update(cx, |state, cx| {
                                state.set_value(value.clone(), window, cx);
                            });
                        }
                        this.run_search(cx);
                        // BF09: the click leaves focus on the chip; return it
                        // to the result list so keyboard navigation resumes.
                        this.restore_focus_next_frame();
                    })),
            );
        }
        Some(row)
    }

    /// Bar for saving, recalling and deleting named searches. Shown together
    /// with the search bar; chips mirror `settings.saved_searches` (F6-49).
    pub(super) fn saved_search_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        // Both fields live only while the search bar is open.
        self.search.input.as_ref()?;
        let name_input = self.search.save_name.as_ref()?;
        let p = self.palette;
        let mut row = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .bg(rgb(p.mantle))
            .border_b_1()
            .border_color(rgb(p.surface))
            .child(div().text_xs().text_color(rgb(p.muted)).child("保存検索:"))
            .child(div().w(px(110.0)).child(Input::new(name_input)))
            .child(
                Button::new("save-search")
                    .label("保存")
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.save_current_search(cx);
                    })),
            );
        for (index, search) in self.settings.saved_searches.iter().enumerate() {
            let name = search.name.clone();
            let recall_name = name.clone();
            let delete_name = name.clone();
            let caption = saved_search_caption(&search.name, &search.query);
            row = row
                .child(
                    div()
                        .id(("saved-search-recall", index))
                        .px_2()
                        .py_0p5()
                        .rounded_md()
                        .bg(rgb(p.base))
                        .text_xs()
                        .text_color(rgb(p.subtext))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(p.surface)).text_color(rgb(p.text)))
                        .child(caption)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.recall_saved_search(&recall_name, window, cx);
                        })),
                )
                .child(
                    div()
                        .id(("saved-search-delete", index))
                        .aria_label(format!("{name} を削除"))
                        .px_1()
                        .py_0p5()
                        .rounded_md()
                        .text_xs()
                        .text_color(rgb(p.muted))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(p.surface)).text_color(rgb(p.red)))
                        .child("×")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.delete_saved_search(&delete_name, cx);
                        })),
                );
        }
        Some(row)
    }

    pub(super) fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let hidden_count = self.all_entries.len().saturating_sub(self.entries.len());
        // U-10: a long primary status eats the bar; the pure helper drops the
        // lowest-priority secondary slots first (STATUS_PRIORITY tail: 監視状態).
        let visible_slots = visible_secondary_slots(&self.status);
        // U-11: `selected` is the keyboard cursor, not a selection. Build the
        // detail text only when an entry is actually selected.
        let selection_detail = if self.selection.len() == 1 {
            self.selected_entry().and_then(|entry| {
                if self.entries.is_empty() {
                    return None;
                }
                if self.view == ViewSource::Trash {
                    let parent =
                        trash_view::original_parent_for_path(&self.trash_items, &entry.path);
                    Some(match parent {
                        Some(parent) => format!(
                            "{}（削除: {} / 復元先: {}）",
                            entry.name_text,
                            human_datetime(entry.modified),
                            parent
                        ),
                        None => format!(
                            "{}（削除: {}）",
                            entry.name_text,
                            human_datetime(entry.modified)
                        ),
                    })
                } else {
                    Some(format_selected(entry))
                }
            })
        } else {
            None
        };
        let multi_selection_summary = if self.selection.len() >= 2 && self.view != ViewSource::Trash
        {
            format_multi_selection_summary(
                self.entries
                    .iter()
                    .filter(|entry| self.selection.contains(&entry.path)),
            )
        } else {
            None
        };
        let left = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .max_w(px(520.0))
                    .truncate()
                    .text_color(rgb(p.subtext))
                    .child(if self.view == ViewSource::Trash {
                        "ゴミ箱".to_string()
                    } else {
                        display_path(&self.cwd)
                    }),
            )
            .child(div().text_color(rgb(p.dim)).child("|"))
            .child(format!("{} 件", self.entries.len()))
            .child(
                div()
                    .text_color(rgb(p.muted))
                    .child(format_selection_status(
                        self.selection.len(),
                        selection_detail.as_deref(),
                        multi_selection_summary.as_deref(),
                        self.implicit_selection,
                    )),
            );
        let right = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .truncate()
            .child(if let Some(error) = self.load.error_message() {
                div()
                    .text_color(rgb(p.red))
                    .child(load_error_display_text(error))
                    .into_any_element()
            } else if self.load.is_loading() {
                div()
                    .text_color(rgb(p.yellow))
                    .child(LOADING)
                    .into_any_element()
            } else if !self.status.is_empty() {
                // U-05: GPUI 0.3.12 には live region / `aria_live` に相当する API が
                // 無い（`StatefulInteractiveElement` に無く、`AriaProperties` にも
                // live フィールドが無い。AccessKit の `Live` は公開されていない）。
                // そのためスクリーンリーダーへの自動読み上げは実装できず、ここでは
                // 色分け（U-01）と省略（U-10）のみ行う（既知の制限事項）。
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(self.palette.status_color(&self.status)))
                    .child(self.status.clone())
                    .into_any_element()
            } else {
                div().into_any_element()
            })
            .child(if let Some((done, total)) = self.op_progress {
                let fraction = if total == 0 {
                    0.0
                } else {
                    (done as f64 / total as f64).clamp(0.0, 1.0)
                };
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .w(px(120.0))
                            .h(px(5.0))
                            .rounded_full()
                            .bg(rgb(p.surface))
                            .flex()
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(p.blue))
                                    .w(px(120.0 * fraction as f32)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .child(format!("{:.0}%", fraction * 100.0)),
                    )
                    .into_any_element()
            } else {
                div().into_any_element()
            })
            .child(
                if visible_slots.contains(&SecondarySlot::HiddenCount)
                    && self.view == ViewSource::Search
                    && hidden_count > 0
                {
                    // Search results were narrowed by the kind/extension filter.
                    div()
                        .text_color(rgb(p.subtext))
                        .child(format!("除外 {hidden_count} 件"))
                        .into_any_element()
                } else if visible_slots.contains(&SecondarySlot::HiddenCount)
                    && hidden_count > 0
                    && !self.settings.show_hidden
                {
                    if self.view == ViewSource::Trash {
                        div()
                            .text_color(rgb(p.subtext))
                            .child(format!("隠し {hidden_count} 件"))
                            .into_any_element()
                    } else {
                        div()
                            .id("hidden-counter")
                            .aria_label(format!("隠し {hidden_count} 件を表示"))
                            .text_color(rgb(p.subtext))
                            .cursor_pointer()
                            .hover(|style| style.text_color(rgb(p.text)))
                            .tooltip(|window, cx| {
                                Tooltip::new("クリックまたは Ctrl+H で隠しファイルを表示")
                                    .build(window, cx)
                            })
                            .child(format!("隠し {hidden_count} 件"))
                            .on_click(cx.listener(|this, _event: &ClickEvent, window, cx| {
                                this.focus_handle.focus(window, cx);
                                this.toggle_hidden(cx);
                            }))
                            .into_any_element()
                    }
                } else {
                    div().into_any_element()
                },
            )
            .child(
                if !visible_slots.contains(&SecondarySlot::UndoCount)
                    || self.undo.undo_len() + self.undo.redo_len() == 0
                {
                    div().into_any_element()
                } else {
                    div()
                        .id("undo-counter")
                        .aria_label(format!(
                            "操作の履歴を開く（元に戻す {} / やり直す {}）",
                            self.undo.undo_len(),
                            self.undo.redo_len()
                        ))
                        .text_color(rgb(p.muted))
                        .cursor_pointer()
                        .hover(|style| style.text_color(rgb(p.text)))
                        .tooltip(|window, cx| {
                            Tooltip::new("クリックで操作の履歴を表示").build(window, cx)
                        })
                        .child(format!(
                            "元に戻す {} / やり直す {}",
                            self.undo.undo_len(),
                            self.undo.redo_len()
                        ))
                        .on_click(cx.listener(|this, _event: &ClickEvent, _window, cx| {
                            this.set_active_modal(Some(ActiveModal::UndoHistory), cx);
                            cx.notify();
                        }))
                        .into_any_element()
                },
            )
            .child(if !visible_slots.contains(&SecondarySlot::Watch) {
                div().into_any_element()
            } else if self.view == ViewSource::Trash {
                // AB08: route the Trash watch-slot caption through strings.rs.
                div()
                    .text_color(rgb(p.muted))
                    .child(STATUS_TRASH_NO_AUTO_REFRESH)
                    .into_any_element()
            } else if self.watcher.is_supported() {
                if let Some(reason) = self.watcher.last_error() {
                    div()
                        .text_color(rgb(p.yellow))
                        .child(format!(
                            "{STATUS_WATCH_PREFIX}{STATUS_WATCH_PARTIAL}{reason}"
                        ))
                        .into_any_element()
                } else {
                    div()
                        .text_color(rgb(p.subtext))
                        .child(format!(
                            "{STATUS_WATCH_PREFIX}{}{STATUS_WATCH_COUNT_SUFFIX}",
                            self.watcher.watched_paths().len()
                        ))
                        .into_any_element()
                }
            } else {
                let reason = self
                    .watcher
                    .last_error()
                    .unwrap_or(STATUS_WATCH_INIT_FAILED);
                div()
                    .text_color(rgb(p.yellow))
                    .child(format!(
                        "{STATUS_WATCH_PREFIX}{STATUS_WATCH_DISABLED}{reason}"
                    ))
                    .into_any_element()
            })
            // Right edge: build version (DESIGN.md status-bar requirement).
            // Hidden before the watch slot when the primary status is long.
            .child(if visible_slots.contains(&SecondarySlot::Version) {
                div()
                    .text_color(rgb(p.subtext))
                    .child(version_label())
                    .into_any_element()
            } else {
                div().into_any_element()
            });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_3()
            .h(px(26.0))
            .bg(rgb(p.mantle))
            .border_t_1()
            .border_color(rgb(p.surface))
            .text_xs()
            .text_color(rgb(p.muted))
            .child(left)
            .child(right)
    }

    /// Horizontal tab bar (directory view only).
    pub(super) fn tab_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.view != ViewSource::Directory {
            return None;
        }
        let p = self.palette;
        let mut bar = div()
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .py_1()
            .bg(rgb(p.base))
            .border_b_1()
            .border_color(rgb(p.surface))
            .overflow_hidden();
        for (index, tab) in self.tabs.tabs().iter().enumerate() {
            let active = index == self.tabs.active_index();
            let label = tab_label(&tab.cwd);
            let close_aria = format!("{label} タブを閉じる");
            // U-18: the label keeps only the last component, so same-named
            // directories are ambiguous without the full path on hover.
            let full_path = tab.cwd.display().to_string();
            let mut item = div()
                .id(("tab", index))
                .flex()
                .items_center()
                .gap_1()
                .px_2()
                .py_0p5()
                .rounded_md()
                .border_b_2()
                .border_color(if active { rgb(p.blue) } else { rgb(p.base) })
                .text_sm()
                .cursor_pointer()
                .when(active, |item| {
                    item.bg(rgb(p.surface)).font_weight(FontWeight::SEMIBOLD)
                })
                .text_color(if active { rgb(p.text) } else { rgb(p.subtext) })
                .hover(|style| style.bg(rgb(p.surface)))
                .tooltip(move |window, cx| Tooltip::new(full_path.clone()).build(window, cx))
                .on_click(cx.listener(move |this, _event, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.switch_tab(index, cx);
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _event, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.close_tab_at(index, cx);
                    }),
                )
                .child(div().max_w(px(160.0)).truncate().child(label));
            if active {
                item = item.child(
                    div()
                        .id("tab-close")
                        .aria_label(close_aria)
                        .px_1()
                        .rounded_md()
                        .hover(|style| style.bg(rgb(p.overlay)))
                        .child("×")
                        .on_click(cx.listener(|this, _event, window, cx| {
                            this.focus_handle.focus(window, cx);
                            this.close_tab(cx);
                        })),
                );
            }
            bar = bar.child(item.context_menu(Self::tab_menu(cx.entity(), index)));
        }
        bar = bar.child(
            div()
                .id("tab-new")
                .aria_label("新しいタブ")
                .px_2()
                .py_0p5()
                .rounded_md()
                .text_sm()
                .text_color(rgb(p.subtext))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(p.surface)))
                .tooltip(|window, cx| Tooltip::new(TAB_MENU_NEW_TAB).build(window, cx))
                .child("+")
                .on_click(cx.listener(|this, _event, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.new_tab(cx);
                })),
        );
        Some(bar)
    }

    pub(super) fn toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        // BM10: create the filter input on first render, exactly like the
        // search bar inputs, so re-renders never replace its entity.
        if self.dir_name_filter.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx));
            let subscription = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
                let immediate = match event {
                    InputEvent::Change => false,
                    InputEvent::PressEnter { .. } => true,
                    _ => return,
                };
                let next = input.read(cx).value().to_string();
                this.handle_dir_name_filter_input(next, immediate, cx);
            });
            self.dir_name_filter = Some(input);
            self.dir_name_filter_subscription = Some(subscription);
        }
        let mut breadcrumb = div()
            .flex()
            .items_center()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap_1()
            .mx_2()
            .px_1p5()
            .py_0p5()
            .rounded_md()
            .bg(rgb(p.base))
            .border_1()
            .border_color(rgb(p.surface));
        if self.view == ViewSource::Trash {
            breadcrumb = breadcrumb.child(
                div()
                    .px_1()
                    .py_0p5()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("ゴミ箱"),
            );
        }
        let segments = if self.view == ViewSource::Trash {
            Vec::new()
        } else {
            breadcrumb_segments(&self.cwd)
        };
        let last = segments.len().saturating_sub(1);
        for (index, (label, path)) in segments.into_iter().enumerate() {
            if index > 0 {
                breadcrumb = breadcrumb.child(
                    div()
                        .id(("breadcrumb-sep", index))
                        .aria_label("階層の区切り")
                        .text_xs()
                        .text_color(rgb(p.dim))
                        .child("›"),
                );
            }
            let is_last = index == last;
            let mid_path = path.clone();
            let full_path = display_path(&path);
            breadcrumb = breadcrumb.child(
                div()
                    .id(10_000 + index as u64)
                    .aria_label(format!("{label} へ移動"))
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .text_sm()
                    .truncate()
                    .text_color(if is_last { rgb(p.text) } else { rgb(p.subtext) })
                    .when(is_last, |cell| cell.font_weight(FontWeight::SEMIBOLD))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(p.surface)))
                    .tooltip(move |window, cx| Tooltip::new(full_path.clone()).build(window, cx))
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        this.focus_handle.focus(window, cx);
                        this.navigate_to(path.clone(), cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _event, window, cx| {
                            this.focus_handle.focus(window, cx);
                            this.new_tab_at(mid_path.clone(), cx);
                            cx.stop_propagation();
                        }),
                    )
                    .child(label),
            );
        }

        let back = icon_button(
            &p,
            "nav-back",
            "戻る",
            IconName::ArrowLeft,
            self.history.can_go_back() || self.view == ViewSource::Trash,
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.go_back(cx);
            }),
        );
        let forward = icon_button(
            &p,
            "nav-forward",
            "進む",
            IconName::ArrowRight,
            forward_enabled(self.view, self.history.can_go_forward()),
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.go_forward(cx);
            }),
        );
        let up = icon_button(
            &p,
            "nav-up",
            PARENT_FOLDER_LABEL,
            IconName::ArrowUp,
            self.view == ViewSource::Trash || parent_dir(&self.cwd).is_some(),
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.go_parent(cx);
            }),
        );
        let refresh = icon_button(
            &p,
            "refresh",
            RELOAD_WORD,
            IconName::RefreshCw,
            true,
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.reload(cx);
            }),
        );
        let undo_button = icon_button(
            &p,
            "undo",
            "元に戻す",
            IconName::Undo2,
            self.undo.can_undo(),
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.undo_last(cx);
            }),
        );
        let redo_button = icon_button(
            &p,
            "redo",
            "やり直す",
            IconName::Redo2,
            self.undo.can_redo(),
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.redo_last(cx);
            }),
        );
        let view_details = icon_button_active(
            &p,
            "view-details",
            "詳細リスト",
            IconName::List,
            true,
            self.settings.view == ViewLayout::Details,
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.set_view(ViewLayout::Details, cx);
            }),
        );
        let view_grid = icon_button_active(
            &p,
            "view-grid",
            "アイコングリッド",
            IconName::LayoutGrid,
            true,
            self.settings.view == ViewLayout::Icons,
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.set_view(ViewLayout::Icons, cx);
            }),
        );
        let toggle_dual_pane = icon_button_active(
            &p,
            "toggle-dual-pane",
            "左右2ペインモード (Tabで切替)",
            IconName::PanelLeft,
            true,
            self.is_dual_pane(),
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.toggle_dual_pane(cx);
            }),
        );
        let new_folder = icon_button(
            &p,
            "new-folder",
            "新規フォルダ",
            IconName::FolderPlus,
            self.view == ViewSource::Directory,
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.new_folder(cx);
            }),
        );
        let copy_current_path = icon_button(
            &p,
            "copy-current-path",
            "現在のパスをコピー",
            IconName::Copy,
            self.view != ViewSource::Trash,
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.copy_path(this.cwd.clone(), cx);
            }),
        );
        let preview_open = self.preview().is_some();
        let selected_previewable = self
            .selected_entry()
            .is_some_and(|entry| !entry.is_dir && !entry.is_symlink);
        let preview_enabled =
            preview_open || (self.view == ViewSource::Directory && selected_previewable);
        let quick_preview = icon_button_active(
            &p,
            "quick-preview",
            "クイックプレビュー (Space)",
            IconName::FileText,
            preview_enabled,
            preview_open,
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                if this.preview().is_some() {
                    this.close_preview(cx);
                } else {
                    this.open_preview_selected(cx);
                }
            }),
        );
        let open_terminal = icon_button(
            &p,
            "open-terminal",
            "ターミナルを開く (F4)",
            IconName::Terminal,
            self.view != ViewSource::Trash,
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.open_terminal_for_selection(cx);
            }),
        );
        let hidden_icon = if self.settings.show_hidden {
            IconName::EyeOff
        } else {
            IconName::Eye
        };
        let toggle_hidden = icon_button_active(
            &p,
            "toggle-hidden",
            "隠しファイル切替",
            hidden_icon,
            true,
            self.settings.show_hidden,
            cx.listener(|this, _event, window, cx| {
                this.focus_handle.focus(window, cx);
                this.toggle_hidden(cx);
            }),
        );
        let settings = icon_button(
            &p,
            "open-settings",
            TOOLBAR_SETTINGS_TOOLTIP,
            IconName::Settings,
            true,
            cx.listener(|this, _event, window, cx| {
                this.open_settings_ui(window, cx);
            }),
        );
        let help = icon_button(
            &p,
            "help",
            "ヘルプ (F1)",
            IconName::CircleQuestionMark,
            true,
            cx.listener(|this, _event, _window, cx| {
                this.set_active_modal(Some(ActiveModal::Help), cx);
                cx.notify();
            }),
        );

        let name_filter = if self.view == ViewSource::Directory {
            self.dir_name_filter
                .as_ref()
                .map(|input| div().w(px(150.0)).child(Input::new(input)))
        } else {
            None
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .py_1()
            .bg(rgb(p.mantle))
            .border_b_1()
            .border_color(rgb(p.surface))
            .child(back)
            .child(forward)
            .child(up)
            .child(refresh)
            .child(toolbar_separator(&p))
            .child(undo_button)
            .child(redo_button)
            .child(toolbar_separator(&p))
            .child(view_details)
            .child(view_grid)
            .child(toggle_dual_pane)
            .child(breadcrumb)
            .child(copy_current_path)
            .children(name_filter)
            .child(toolbar_separator(&p))
            .child(new_folder)
            .child(quick_preview)
            .child(toggle_hidden)
            .child(open_terminal)
            .child(toolbar_separator(&p))
            .child(settings)
            .child(help)
    }
}
