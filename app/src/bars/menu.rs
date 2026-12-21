// SPDX-License-Identifier: AGPL-3.0-or-later
//! Menu bar rendering for the explorer chrome.

use super::*;

impl Explorer {
    /// Standard desktop menu bar (ファイル / 編集 / 表示 / 移動 / ヘルプ).
    pub(crate) fn menu_bar(&self, cx: &mut Context<Self>) -> Div {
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
                    PopupMenuItem::new("左右ペインを同期")
                        .disabled(!dual_pane || !in_dir)
                        .on_click(move |_, _window, cx| {
                            let _ = w_dp_sync
                                .update(cx, |this, cx| this.sync_opposite_pane_to_active(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("左右ペインを入れ替え")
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
}
