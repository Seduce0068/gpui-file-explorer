// SPDX-License-Identifier: AGPL-3.0-or-later
//! Main-pane entry list, grid cell, sort header, and entry context menu renderers.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Icon;
use gpui_kit::gpui::prelude::FluentBuilder;
use gpui_kit::gpui::{
    div, px, rgb, AnyElement, AppContext, ClickEvent, Context, Div, DragMoveEvent, Empty, Entity,
    ExternalDragPayload, ExternalPaths, FileDragPaths, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, Stateful, StatefulInteractiveElement, Styled,
    StyledImage, Window,
};

use crate::bookmark_ops::labeled_display_name;
use crate::column_prefs::{column_drag_baseline, column_key, header_columns, row_column_texts};
use crate::icons::{icon_for_entry, kind_for_entry};
use crate::interaction::{drag_out_enabled, is_activation_click, selection_modifiers_for_click};
use crate::modals::ActiveModal;
use crate::model::SortKey;
use crate::search_summary::walked_search_roots;
use crate::status_format::{display_name_for, source_label_for};
use crate::terminal::terminal_dir_for;
use crate::thumbnails::thumbnail_eligible;
use crate::{trash_view, ColumnDrag, Explorer, MenuBuilder, RowDragPaths, ViewSource};

impl Explorer {
    /// Build the per-row context menu.
    ///
    /// The row **path** is captured when the menu is opened and every action is
    /// resolved by path on click, so a watcher refresh that re-sorts the list
    /// while the menu is open cannot make the action hit a different entry.
    pub(super) fn entry_menu(
        entity: Entity<Self>,
        path: PathBuf,
        is_dir: bool,
        view: ViewSource,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let weak = entity.downgrade();
        // #45: the batch is resolved when the menu is built, not when the row
        // rendered, so rows carry no selection-sized clone.
        move |menu, _window, menu_cx| {
            let (batch_paths, can_open_tab) = weak
                .update(menu_cx, |this, _cx| {
                    (this.batch_paths_for_row(&path), this.tabs.can_open_tab())
                })
                .unwrap_or_else(|_| (vec![path.clone()], false));
            let batch_count = batch_paths.len();
            let batch_suffix = if batch_count > 1 {
                format!("（{batch_count} 件）")
            } else {
                String::new()
            };
            let open_weak = weak.clone();
            let reveal_weak = weak.clone();
            let terminal_weak = weak.clone();
            let copy_weak = weak.clone();
            let props_weak = weak.clone();
            let copy_sel_weak = weak.clone();
            let cut_sel_weak = weak.clone();
            let paste_weak = weak.clone();
            let rename_weak = weak.clone();
            let trash_weak = weak.clone();
            let new_folder_weak = weak.clone();
            let undo_weak = weak.clone();
            let history_weak = weak.clone();

            let open_path = path.clone();
            let reveal_path = path.clone();
            let terminal_path = path.clone();
            let copy_path = path.clone();
            let props_path = path.clone();
            let trash_paths = batch_paths.clone();
            let open_label = if is_dir {
                "開く"
            } else {
                "既定のアプリで開く"
            };

            let mut menu = menu.item(
                PopupMenuItem::new(open_label)
                    .icon(Icon::new(IconName::ExternalLink))
                    .on_click(move |_, _window, cx| {
                        let target = open_path.clone();
                        let _ = open_weak.update(cx, |this, cx| this.open_path(target, cx));
                    }),
            );
            if is_dir {
                let new_tab_weak = weak.clone();
                let new_tab_path = path.clone();
                menu = menu.item(
                    PopupMenuItem::new("新しいタブで開く")
                        .icon(Icon::new(IconName::Plus))
                        .disabled(!can_open_tab)
                        .on_click(move |_, _window, cx| {
                            let target = new_tab_path.clone();
                            let _ = new_tab_weak.update(cx, |this, cx| this.new_tab_at(target, cx));
                        }),
                );
            }
            menu = menu
                .item(
                    PopupMenuItem::new("ファイルマネージャで表示")
                        .icon(Icon::new(IconName::FolderOpen))
                        .on_click(move |_, _window, cx| {
                            let target = reveal_path.clone();
                            let _ = reveal_weak.update(cx, |this, cx| this.reveal(target, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("ターミナルで開く")
                        .icon(Icon::new(IconName::Terminal))
                        .on_click(move |_, _window, cx| {
                            let target = terminal_path.clone();
                            let _ = terminal_weak.update(cx, |this, cx| {
                                // The clicked row is resolved by path, so a
                                // re-sort while the menu is open cannot retarget.
                                let dir = terminal_dir_for(&target, is_dir, &this.cwd);
                                this.open_terminal(dir, cx);
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new("パスをコピー")
                        .icon(Icon::new(IconName::Copy))
                        .on_click(move |_, _window, cx| {
                            let target = copy_path.clone();
                            let _ = copy_weak.update(cx, |this, cx| this.copy_path(target, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("操作の履歴")
                        .icon(Icon::new(IconName::Clock))
                        .on_click(move |_, _window, cx| {
                            let _ = history_weak.update(cx, |this, cx| {
                                this.set_active_modal(Some(ActiveModal::UndoHistory), cx);
                                cx.notify();
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new("元に戻す")
                        .icon(Icon::new(IconName::Undo2))
                        .on_click(move |_, _window, cx| {
                            let _ = undo_weak.update(cx, |this, cx| this.undo_last(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("プロパティ")
                        .icon(Icon::new(IconName::Info))
                        .on_click(move |_, _window, cx| {
                            let target = props_path.clone();
                            let _ =
                                props_weak.update(cx, |this, cx| this.open_properties(target, cx));
                        }),
                )
                .item(
                    PopupMenuItem::new(format!("コピー{batch_suffix}"))
                        .icon(Icon::new(IconName::ClipboardCopy))
                        .on_click(move |_, _window, cx| {
                            let _ = copy_sel_weak.update(cx, |this, cx| this.copy_selected(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new(format!("切り取り{batch_suffix}"))
                        .icon(Icon::new(IconName::ClipboardMinus))
                        .on_click(move |_, _window, cx| {
                            let _ = cut_sel_weak.update(cx, |this, cx| this.cut_selected(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("貼り付け")
                        .icon(Icon::new(IconName::ClipboardPaste))
                        .on_click(move |_, _window, cx| {
                            let _ = paste_weak.update(cx, |this, cx| this.paste(cx));
                        }),
                )
                .item(
                    PopupMenuItem::new("名前変更")
                        .icon(Icon::new(IconName::Pencil))
                        .on_click(move |_, _window, cx| {
                            let _ = rename_weak.update_in(cx, |this, window, cx| {
                                this.start_rename(window, cx);
                            });
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new(format!("ゴミ箱へ移動{batch_suffix}"))
                        .icon(Icon::new(IconName::Trash))
                        .on_click(move |_, _window, cx| {
                            let targets = trash_paths.clone();
                            let _ = trash_weak.update_in(cx, |this, window, cx| {
                                this.trash_paths(targets, window, cx);
                            });
                        }),
                )
                .separator();
            // BN02: keep the row menu and the empty-area menu consistent: the
            // "新規フォルダ" item is only offered in the Directory view (the
            // same condition as the toolbar button). `new_folder` also guards
            // internally for any caller that bypasses both menus.
            if view == ViewSource::Directory {
                menu = menu.item(
                    PopupMenuItem::new("新規フォルダ")
                        .icon(Icon::new(IconName::FolderPlus))
                        .on_click(move |_, _window, cx| {
                            let _ = new_folder_weak.update(cx, |this, cx| this.new_folder(cx));
                        }),
                );
            }
            if is_dir {
                // Personalization entries (F6-49): bookmarks and their labels
                // are resolved by path at click time, just like the actions
                // above, so a re-sort while the menu is open cannot retarget.
                let bookmark_weak = weak.clone();
                let label_weak = weak.clone();
                let clear_label_weak = weak.clone();
                let bookmark_path = path.clone();
                let label_path = path.clone();
                let clear_label_path = path.clone();
                menu = menu
                    .separator()
                    .item(
                        PopupMenuItem::new("ブックマークを追加/解除")
                            .icon(Icon::new(IconName::Star))
                            .on_click(move |_, _window, cx| {
                                let target = bookmark_path.clone();
                                let _ = bookmark_weak
                                    .update(cx, |this, cx| this.toggle_bookmark_path(&target, cx));
                            }),
                    )
                    .item(
                        PopupMenuItem::new("ラベルを設定…")
                            .icon(Icon::new(IconName::Pencil))
                            .on_click(move |_, _window, cx| {
                                let target = label_path.clone();
                                let _ = label_weak.update_in(cx, |this, window, cx| {
                                    this.open_label_editor(target, window, cx);
                                });
                            }),
                    )
                    .item(
                        PopupMenuItem::new("ラベルを削除")
                            .icon(Icon::new(IconName::Trash))
                            .on_click(move |_, _window, cx| {
                                let target = clear_label_path.clone();
                                let _ = clear_label_weak.update(cx, |this, cx| {
                                    this.clear_bookmark_label(&target, cx);
                                });
                            }),
                    );
            }
            menu
        }
    }

    pub(super) fn sort_header_cell(
        &self,
        key: SortKey,
        width: Option<f32>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = match key {
            SortKey::Name => 30_001u64,
            SortKey::Kind => 30_004,
            SortKey::Size => 30_002,
            SortKey::Modified => 30_003,
        };
        let active = self.settings.sort.key == key;
        let arrow = if active {
            if self.settings.sort.dir.is_ascending() {
                "▲"
            } else {
                "▼"
            }
        } else {
            " "
        };
        // In the trash the timestamp is the deletion time, not the mtime.
        // Compute the displayed label first so the aria label stays in sync.
        let label = if key == SortKey::Modified && self.view == ViewSource::Trash {
            "削除日時"
        } else {
            key.label()
        };
        let p = self.palette;
        let base = div()
            .id(id)
            .aria_label(format!("{} で並び替え", label))
            .relative()
            .h_full()
            .flex()
            .items_center()
            .px_2()
            .cursor_pointer()
            .text_color(if active { rgb(p.text) } else { rgb(p.muted) })
            .when(active, |cell| cell.font_weight(FontWeight::SEMIBOLD))
            .hover(|style| style.text_color(rgb(p.text)));
        let drag_key = column_key(key).to_string();
        let base = match width {
            Some(width) => base.w(px(width)).text_right(),
            None => base.flex_1(),
        };
        // BN01: the drag is bound to the whole cell so `DragMoveEvent.bounds`
        // reports the *laid-out* column (including the stretched Name column).
        // A 6 px visual grip still marks the boundary; binding to the cell also
        // keeps the pointer offset in the same coordinate space as those bounds.
        // Baselines live on the entity because the first move re-renders the
        // header, and GPUI reports drag-start offsets in element space while
        // move events carry window coordinates.
        let drag_weak = cx.entity().downgrade();
        base.on_click(cx.listener(move |this, _event, window, cx| {
            this.focus_handle.focus(window, cx);
            this.set_sort(key, cx);
        }))
        .on_drag(
            ColumnDrag { key: drag_key },
            move |_drag, offset, _window, cx| {
                let _ = drag_weak.update(cx, |this, _| {
                    this.column_drag_grab_offset_x = Some(offset.x.as_f32());
                    this.column_drag_baseline = None;
                });
                cx.new(|_| Empty)
            },
        )
        .on_drag_move(cx.listener(
            move |this, event: &DragMoveEvent<ColumnDrag>, _window, cx| {
                let Some(drag) = event.dragged_item().downcast_ref::<ColumnDrag>() else {
                    return;
                };
                if this.column_drag_baseline.is_none() {
                    this.column_drag_baseline = column_drag_baseline(
                        event.bounds.size.width.as_f32(),
                        event.bounds.origin.x.as_f32(),
                        this.column_drag_grab_offset_x.unwrap_or(0.0),
                    );
                }
                let Some((start_width, start_x)) = this.column_drag_baseline else {
                    return;
                };
                let delta = event.event.position.x.as_f32() - start_x;
                this.set_column_width(&drag.key, start_width + delta, cx);
            },
        ))
        .child(format!("{arrow} {label}"))
        .child(
            div()
                .id(id.wrapping_add(1_000))
                .absolute()
                .top_0()
                .right_0()
                .h_full()
                .w(px(6.0))
                .cursor_col_resize()
                .hover(|style| style.bg(rgb(p.blue))),
        )
    }

    pub(super) fn sort_header(&self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let prefs = &self.settings.column_prefs;
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(26.0))
            .bg(rgb(p.mantle))
            .border_b_1()
            .border_color(rgb(p.surface))
            .text_xs()
            .text_color(rgb(p.muted))
            .child(div().w(px(18.0)));
        // Default prefs yield exactly the historical four cells and widths;
        // list rows consume this same spec (NF01), so visibility, order and
        // width changes stay aligned between header and rows.
        for (key, width) in header_columns(prefs) {
            header = header.child(self.sort_header_cell(key, width, cx));
        }
        header
    }

    pub(super) fn list_row(
        this: &mut Self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let entry = this.entries.get(index).cloned()?;
        // Trash rows are virtual (path = trash id), so recover the restore
        // destination from the listing snapshot for a per-row tooltip.
        let trash_parent = if this.view == ViewSource::Trash {
            trash_view::original_parent_for_path(&this.trash_items, &entry.path)
        } else {
            None
        };
        let display_name =
            display_name_for(&entry, this.view, &this.cwd, &this.search.active_roots);
        let display_name = match this.search_lines.get(&entry.path) {
            Some(line) if this.view == ViewSource::Search => format!("{display_name}:{line}"),
            _ => display_name,
        };
        // R2-UX: show which walked root produced this result. With two roots
        // holding the same file name the relative path already differs; the
        // badge makes the origin explicit without changing sorting or actions.
        let source_label = if this.view == ViewSource::Search {
            let roots = walked_search_roots(&this.search.active_roots, this.search.last_stats);
            source_label_for(&entry, roots)
        } else {
            None
        };
        // F6-49: bookmark labels prefix the row name; the real name stays
        // visible so the underlying entry can still be identified.
        let bookmark_label = this.settings.bookmark_label(&entry.path).map(str::to_owned);
        let display_name = labeled_display_name(&display_name, bookmark_label.as_deref());
        let selected = this.selection.contains(&entry.path);
        let focused = this.selected == index;
        let is_dir = entry.is_dir;
        let p = this.palette;
        // `drag_over` closures borrow their color by reference; capture plain
        // `u32` copies so they do not outlive the palette local.
        let drag_blue = p.blue;
        let (icon, icon_color) = if this.view == ViewSource::Trash {
            (IconName::Trash, p.muted)
        } else {
            (
                icon_for_entry(&entry),
                if entry.is_symlink {
                    p.muted
                } else {
                    p.kind_color(kind_for_entry(&entry))
                },
            )
        };
        // Resolve the full-colour system icon up front, before any render
        // closure captures `this`. Trash rows keep the Lucide Trash icon.
        let system_icon_path = if this.view == ViewSource::Trash {
            None
        } else {
            this.system_icon_resolver.icon_path_for_entry(&entry, 16)
        };
        // NW09: the previous icon element becomes the thumbnail's fallback,
        // so a missing/corrupt image still renders exactly as before.
        let icon_fallback = {
            let system_icon_path = system_icon_path.clone();
            move || -> AnyElement {
                match system_icon_path.as_deref() {
                    Some(path) => gpui_kit::img(path)
                        .size(px(18.0))
                        .with_fallback({
                            let icon = icon;
                            let icon_color = icon_color;
                            move || {
                                Icon::new(icon)
                                    .text_color(rgb(icon_color))
                                    .into_any_element()
                            }
                        })
                        .into_any_element(),
                    None => Icon::new(icon)
                        .text_color(rgb(icon_color))
                        .into_any_element(),
                }
            }
        };
        // The size guard matters: the verified load enforces preview.rs's
        // 8 MiB cap before any bytes are read. Trash ids are not real image
        // paths and are excluded explicitly.
        let show_thumbnail = thumbnail_eligible(this.settings.show_thumbnails, this.view, &entry);
        // #45: verified bytes from the thumbnail cache (spawns a background
        // load on first sight); never an unbounded path read in the renderer.
        let thumbnail_image = if show_thumbnail {
            this.thumbnail_image_for(&entry, cx)
        } else {
            None
        };

        let click = cx.listener(move |this, event: &ClickEvent, window, cx| {
            this.focus_handle.focus(window, cx);
            let modifiers = event.modifiers();
            // The activation click (exactly 2) must not rewrite the selection
            // with its own modifiers; other clicks keep the existing behaviour.
            if let Some((control, shift)) = selection_modifiers_for_click(
                event.click_count(),
                modifiers.control,
                modifiers.shift,
            ) {
                this.select_with_modifiers(index, control, shift, cx);
            }
            if is_activation_click(event.click_count()) {
                if this.view == ViewSource::Trash {
                    this.restore_selected(cx);
                } else {
                    this.open_index(index, cx);
                }
            }
        });
        let right_click = cx.listener(move |this, _event: &MouseDownEvent, window, cx| {
            this.focus_handle.focus(window, cx);
            // Right-clicking inside an existing multi-selection keeps it, so
            // batch actions (copy/trash) can be applied to the whole selection.
            let already_selected = this
                .entries
                .get(index)
                .is_some_and(|entry| this.selection.contains(&entry.path));
            if already_selected {
                this.selected = index;
                cx.notify();
            } else {
                this.select_single_index(index, cx);
            }
        });
        let middle_click = cx.listener(move |this, _event: &MouseDownEvent, window, cx| {
            this.focus_handle.focus(window, cx);
            Self::open_row_in_new_tab(this, index, cx);
        });
        let entity = cx.entity();
        // #45: no selection clone per row. The drag payload and the context
        // menu resolve the batch lazily at drag/menu time from `row_path`.
        let drag_payload = RowDragPaths {
            row_path: entry.path.clone(),
            entity: entity.downgrade(),
        };
        let drag_out = drag_out_enabled(this.view);
        let drop_target = if drag_out && is_dir && !entry.is_symlink {
            Some(entry.path.clone())
        } else {
            None
        };
        let context_menu: MenuBuilder = if this.view == ViewSource::Trash {
            Box::new(Self::trash_entry_menu(entity, entry.path.clone()))
        } else {
            Box::new(Self::entry_menu(
                entity,
                entry.path.clone(),
                is_dir,
                this.view,
            ))
        };
        // U-09: the truncated name cell needs a tooltip carrying the full
        // value: the full path in Search, the full name in every other view.
        let name_tooltip_text = if this.view == ViewSource::Search {
            entry.path.display().to_string()
        } else {
            entry.name_text.clone()
        };
        // NF01: rows use the very same column spec as the header, so hiding,
        // reordering or resizing a column keeps both sides aligned.
        let columns = header_columns(&this.settings.column_prefs);
        let column_keys: Vec<SortKey> = columns.iter().map(|(key, _)| *key).collect();
        let column_texts = row_column_texts(&entry, this.view, &display_name, &column_keys);

        let mut row = div()
            .id(index)
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(28.0))
            .text_sm()
            .bg(if selected {
                rgb(p.overlay)
            } else if focused {
                rgb(p.focus)
            } else {
                rgb(p.base)
            })
            // U-02/U-03: the keyboard cursor gets a distinct high-contrast
            // left border. Always reserve the 2px border so moving focus
            // never shifts row content horizontally.
            .border_l_2()
            .border_color(if focused {
                rgb(p.blue)
            } else if selected {
                rgb(p.overlay)
            } else {
                rgb(p.base)
            })
            .cursor_pointer()
            .hover(|style| {
                style
                    .bg(if selected {
                        rgb(p.overlay)
                    } else {
                        rgb(p.focus)
                    })
                    .border_color(if focused {
                        rgb(p.blue)
                    } else if selected {
                        rgb(p.overlay)
                    } else {
                        rgb(p.focus)
                    })
            })
            .on_click(click)
            .on_mouse_down(MouseButton::Right, right_click)
            .on_mouse_down(MouseButton::Middle, middle_click)
            .when(drag_out, |row| {
                row.on_drag(drag_payload, |_paths, _, _, cx| cx.new(|_| Empty))
                    .external_drag_payload(|payload: &RowDragPaths, _window, cx| {
                        let resolved = payload.resolve(cx);
                        Some(ExternalDragPayload::Files(FileDragPaths::new(
                            resolved.iter().map(|path| (path.clone(), path.is_dir())),
                        )))
                    })
            })
            .when_some(drop_target, |row, target| {
                let external_target = target.clone();
                row.on_drop::<ExternalPaths>(cx.listener(
                    move |this, paths: &ExternalPaths, _window, cx| {
                        this.drop_external_into(
                            external_target.clone(),
                            paths.paths().to_vec(),
                            cx,
                        );
                    },
                ))
                // Accept rows dragged from this window too. `RowDragPaths`
                // is the value `on_drag` puts on the internal drag; the
                // multi-selection is resolved at drop time (F6-33, #45).
                .on_drop::<RowDragPaths>(cx.listener(
                    move |this, paths: &RowDragPaths, _window, cx| {
                        let resolved = this.batch_paths_for_row(&paths.row_path);
                        this.drop_internal_into(resolved, target.clone(), cx);
                    },
                ))
                // Visualise a valid destination while either kind of drag
                // hovers it, so the drop target is obvious before release.
                .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(rgb(drag_blue)))
                .drag_over::<RowDragPaths>(move |style, _, _, _| style.bg(rgb(drag_blue)))
            })
            // `.context_menu` wraps the element in `ContextMenu`, which no
            // longer exposes `tooltip`, so attach the tooltip first.
            .when_some(trash_parent, |row, parent| {
                row.tooltip(move |window, cx| {
                    let text = format!("復元先: {}", parent.clone());
                    Tooltip::new(text).build(window, cx)
                })
            })
            .context_menu(context_menu)
            .child(
                div()
                    .w(px(18.0))
                    .flex()
                    .justify_center()
                    .child(match thumbnail_image {
                        Some(image) => gpui_kit::img(image)
                            .size(px(18.0))
                            .with_fallback(icon_fallback)
                            .into_any_element(),
                        None => icon_fallback(),
                    }),
            );
        for ((key, width), text) in columns.into_iter().zip(column_texts) {
            let cell: AnyElement = if key == SortKey::Name {
                // `tooltip` needs an interactive (Stateful) element, hence
                // the explicit id on the truncated name cell.
                let base = div().id(("row-name", index)).truncate();
                let base = match width {
                    Some(width) => base.w(px(width)),
                    None => base.flex_1(),
                };
                let tooltip_text = name_tooltip_text.clone();
                let base = base.tooltip(move |window, cx| {
                    Tooltip::new(tooltip_text.clone()).build(window, cx)
                });
                match source_label.clone() {
                    Some(label) => base
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().truncate().child(text))
                                .child(div().text_xs().text_color(rgb(p.muted)).child(label)),
                        )
                        .into_any_element(),
                    None => base.child(text).into_any_element(),
                }
            } else {
                let base = div().text_xs().truncate().text_color(rgb(p.muted));
                let base = match width {
                    Some(width) => base.w(px(width)),
                    None => base.flex_1(),
                };
                // Keep the historical per-column alignment: only Size and
                // Modified are right-aligned; Kind stays left-aligned.
                let base = match key {
                    SortKey::Size | SortKey::Modified => base.text_right(),
                    _ => base,
                };
                base.child(text).into_any_element()
            };
            row = row.child(cell);
        }
        Some(row.into_any_element())
    }

    pub(super) fn grid_cell(
        this: &mut Self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let entry = this.entries.get(index).cloned()?;
        // U-09: same guard as the list row — the full path in Search, the full
        // name in every other view — so the truncated cell can be inspected.
        let name_tooltip_text = if this.view == ViewSource::Search {
            entry.path.display().to_string()
        } else {
            entry.name_text.clone()
        };
        let display_name =
            display_name_for(&entry, this.view, &this.cwd, &this.search.active_roots);
        let display_name = match this.search_lines.get(&entry.path) {
            Some(line) if this.view == ViewSource::Search => format!("{display_name}:{line}"),
            _ => display_name,
        };
        // R2-UX: same walked-root badge as the list row, on a second line of
        // the grid label so duplicate names across roots stay distinguishable.
        let source_label = if this.view == ViewSource::Search {
            let roots = walked_search_roots(&this.search.active_roots, this.search.last_stats);
            source_label_for(&entry, roots)
        } else {
            None
        };
        // F6-49: bookmark labels prefix the row name; the real name stays
        // visible so the underlying entry can still be identified.
        let bookmark_label = this.settings.bookmark_label(&entry.path).map(str::to_owned);
        let display_name = labeled_display_name(&display_name, bookmark_label.as_deref());
        let selected = this.selection.contains(&entry.path);
        let focused = this.selected == index;
        let is_dir = entry.is_dir;
        let p = this.palette;
        // `drag_over` closures borrow their color by reference; capture plain
        // `u32` copies so they do not outlive the palette local.
        let drag_blue = p.blue;
        let (icon, icon_color) = if this.view == ViewSource::Trash {
            (IconName::Trash, p.muted)
        } else {
            (
                icon_for_entry(&entry),
                if entry.is_symlink {
                    p.muted
                } else {
                    p.kind_color(kind_for_entry(&entry))
                },
            )
        };
        // Resolve the full-colour system icon up front, before any render
        // closure captures `this`. Trash rows keep the Lucide Trash icon.
        let system_icon_path = if this.view == ViewSource::Trash {
            None
        } else {
            this.system_icon_resolver.icon_path_for_entry(&entry, 48)
        };
        // NW09: same decision as the list row, with the old icon element kept
        // as the thumbnail fallback (and as the element for non-image files).
        let icon_fallback = {
            let system_icon_path = system_icon_path.clone();
            move || -> AnyElement {
                match system_icon_path.as_deref() {
                    Some(path) => gpui_kit::img(path)
                        .size(px(48.0))
                        .with_fallback({
                            let icon = icon;
                            let icon_color = icon_color;
                            move || {
                                div()
                                    .text_2xl()
                                    .child(Icon::new(icon).text_color(rgb(icon_color)))
                                    .into_any_element()
                            }
                        })
                        .into_any_element(),
                    None => div()
                        .text_2xl()
                        .child(Icon::new(icon).text_color(rgb(icon_color)))
                        .into_any_element(),
                }
            }
        };
        let show_thumbnail = thumbnail_eligible(this.settings.show_thumbnails, this.view, &entry);
        // #45: verified bytes from the thumbnail cache (spawns a background
        // load on first sight); never an unbounded path read in the renderer.
        let thumbnail_image = if show_thumbnail {
            this.thumbnail_image_for(&entry, cx)
        } else {
            None
        };

        let click = cx.listener(move |this, event: &ClickEvent, window, cx| {
            this.focus_handle.focus(window, cx);
            let modifiers = event.modifiers();
            // The activation click (exactly 2) must not rewrite the selection
            // with its own modifiers; other clicks keep the existing behaviour.
            if let Some((control, shift)) = selection_modifiers_for_click(
                event.click_count(),
                modifiers.control,
                modifiers.shift,
            ) {
                this.select_with_modifiers(index, control, shift, cx);
            }
            if is_activation_click(event.click_count()) {
                if this.view == ViewSource::Trash {
                    this.restore_selected(cx);
                } else {
                    this.open_index(index, cx);
                }
            }
        });
        let right_click = cx.listener(move |this, _event: &MouseDownEvent, window, cx| {
            this.focus_handle.focus(window, cx);
            let already_selected = this
                .entries
                .get(index)
                .is_some_and(|entry| this.selection.contains(&entry.path));
            if already_selected {
                this.selected = index;
                cx.notify();
            } else {
                this.select_single_index(index, cx);
            }
        });
        let middle_click = cx.listener(move |this, _event: &MouseDownEvent, window, cx| {
            this.focus_handle.focus(window, cx);
            Self::open_row_in_new_tab(this, index, cx);
        });
        let entity = cx.entity();
        // #45: no selection clone per row. The drag payload and the context
        // menu resolve the batch lazily at drag/menu time from `row_path`.
        let drag_payload = RowDragPaths {
            row_path: entry.path.clone(),
            entity: entity.downgrade(),
        };
        let drag_out = drag_out_enabled(this.view);
        let drop_target = if drag_out && is_dir && !entry.is_symlink {
            Some(entry.path.clone())
        } else {
            None
        };
        let context_menu: MenuBuilder = if this.view == ViewSource::Trash {
            Box::new(Self::trash_entry_menu(entity, entry.path.clone()))
        } else {
            Box::new(Self::entry_menu(
                entity,
                entry.path.clone(),
                is_dir,
                this.view,
            ))
        };
        Some(
            div()
                .id(("grid-cell", index))
                .w(px(108.0))
                .h(px(104.0))
                .rounded_md()
                .px_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_1()
                .bg(if selected {
                    rgb(p.overlay)
                } else if focused {
                    rgb(p.focus)
                } else {
                    rgb(p.base)
                })
                // U-02/U-03: same zero-shift focus indicator as the list row
                // (independent of `selected` so it is visible inside a multi-selection).
                .border_l_2()
                .border_color(if focused {
                    rgb(p.blue)
                } else if selected {
                    rgb(p.overlay)
                } else {
                    rgb(p.base)
                })
                .cursor_pointer()
                .hover(|style| {
                    style
                        .bg(if selected {
                            rgb(p.overlay)
                        } else {
                            rgb(p.focus)
                        })
                        .border_color(if focused {
                            rgb(p.blue)
                        } else if selected {
                            rgb(p.overlay)
                        } else {
                            rgb(p.focus)
                        })
                })
                .on_click(click)
                .on_mouse_down(MouseButton::Right, right_click)
                .on_mouse_down(MouseButton::Middle, middle_click)
                .when(drag_out, |cell| {
                    cell.on_drag(drag_payload, |_paths, _, _, cx| cx.new(|_| Empty))
                        .external_drag_payload(|payload: &RowDragPaths, _window, cx| {
                            let resolved = payload.resolve(cx);
                            Some(ExternalDragPayload::Files(FileDragPaths::new(
                                resolved.iter().map(|path| (path.clone(), path.is_dir())),
                            )))
                        })
                })
                .when_some(drop_target, |cell, target| {
                    let external_target = target.clone();
                    cell.on_drop::<ExternalPaths>(cx.listener(
                        move |this, paths: &ExternalPaths, _window, cx| {
                            this.drop_external_into(
                                external_target.clone(),
                                paths.paths().to_vec(),
                                cx,
                            );
                        },
                    ))
                    .on_drop::<RowDragPaths>(cx.listener(
                        move |this, paths: &RowDragPaths, _window, cx| {
                            let resolved = this.batch_paths_for_row(&paths.row_path);
                            this.drop_internal_into(resolved, target.clone(), cx);
                        },
                    ))
                    .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(rgb(drag_blue)))
                    .drag_over::<RowDragPaths>(move |style, _, _, _| style.bg(rgb(drag_blue)))
                })
                .context_menu(context_menu)
                .child(match thumbnail_image {
                    Some(image) => gpui_kit::img(image)
                        .size(px(48.0))
                        .with_fallback(icon_fallback)
                        .into_any_element(),
                    None => icon_fallback(),
                })
                .child({
                    // `tooltip` needs an interactive (Stateful) element, hence
                    // the explicit id on the truncated grid name cell.
                    let base = div()
                        .id(("grid-name", index))
                        .w_full()
                        .text_xs()
                        .text_center()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1();
                    let tooltip_text = name_tooltip_text.clone();
                    base.tooltip(move |window, cx| {
                        Tooltip::new(tooltip_text.clone()).build(window, cx)
                    })
                    .child(div().w_full().truncate().child(display_name))
                    .when_some(source_label, |cell, label| {
                        cell.child(
                            div()
                                .w_full()
                                .text_xs()
                                .text_color(rgb(p.muted))
                                .truncate()
                                .child(label),
                        )
                    })
                })
                .into_any_element(),
        )
    }
}
