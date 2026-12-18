// SPDX-License-Identifier: AGPL-3.0-or-later
//! Modal dialog overlays rendered on top of `Explorer`.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::gpui::{
    self, div, px, rgb, ClickEvent, Context, Div, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, StatefulInteractiveElement, Styled, StyledImage,
};

use crate::keymap::help_overrides_line;
use crate::layout::effective_dialog_width;
use crate::modals::ModalKind;
use crate::model::{display_path, human_datetime, human_size, SortKey};
use crate::settings_status::{dialog_footer_hint_for_session, settings_reset_status};
use crate::settings_ui::{render_settings_content, SettingsUiPalette};
use crate::strings::{
    DIALOG_FOOTER_DELETE_SUFFIX, DIALOG_FOOTER_HINT, EMPTY_SEARCH, FUZZY_JUMP_LABEL,
    FUZZY_JUMP_OVERLAY_FOOTER_HINT, HELP_SECTIONS, KEYMAP_DIALOG_FOOTER_GUIDANCE,
    KEYMAP_INPUT_HINT, LABEL_CANCEL, LOADING, PREVIEW_OVERLAY_FOOTER_HINT, STATUS_UNDO_EMPTY,
    STATUS_UNDO_HISTORY_HINT, TERMINAL_COMMAND_DESCRIPTION, THEME_LABEL_DARK,
    THEME_LABEL_HIGH_CONTRAST_DARK, THEME_LABEL_HIGH_CONTRAST_LIGHT, THEME_LABEL_LIGHT,
    THEME_LABEL_NORD, THEME_LABEL_SYSTEM, THEME_LABEL_WARM_LIGHT,
};
use crate::{preview, Explorer};

impl Explorer {
    /// Ctrl+P overlay: input, ranked list and source badges. Clicking a row
    /// confirms that exact path (not the current index), so a stale click
    /// cannot select a different result after the query changed.
    pub(super) fn fuzzy_dialog(&self, viewport_width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let fuzzy = self.fuzzy()?;
        let p = self.palette;
        let close = cx.listener(|this, _: &ClickEvent, _window, cx| this.close_fuzzy(cx));
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| this.close_fuzzy(cx)),
            );
        let mut list = div()
            .id("fuzzy-results")
            .flex()
            .flex_col()
            .gap_1()
            .max_h(px(380.0))
            .overflow_y_scroll();
        if fuzzy.results.is_empty() {
            list = list.child(
                div()
                    .px_2()
                    .py_1()
                    .text_sm()
                    .text_color(rgb(p.muted))
                    .child(format!(
                        "{}（タブ・ブックマーク・最近・階層・このフォルダを検索）",
                        EMPTY_SEARCH.0
                    )),
            );
        }
        for (rank, index) in fuzzy.results.iter().enumerate() {
            let Some(candidate) = fuzzy.candidates.get(*index) else {
                continue;
            };
            let path = candidate.path.clone();
            let click = cx.listener(move |this: &mut Self, _: &ClickEvent, _window, cx| {
                this.confirm_fuzzy_path(path.clone(), cx);
            });
            let selected = rank == fuzzy.selected;
            list = list.child(
                div()
                    .id(("fuzzy-result", rank))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(if selected {
                        rgb(p.overlay)
                    } else {
                        rgb(p.mantle)
                    })
                    .on_click(click)
                    .child(
                        div()
                            .w(px(96.0))
                            .text_xs()
                            .text_color(if selected {
                                rgb(p.yellow)
                            } else {
                                rgb(p.muted)
                            })
                            .child(candidate.source.label()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(rgb(p.text))
                            .child(candidate.label.clone()),
                    )
                    .child(
                        div()
                            .max_w(px(300.0))
                            .truncate()
                            .text_xs()
                            .text_color(rgb(p.subtext))
                            .child(display_path(&candidate.path)),
                    ),
            );
        }
        let body = div()
            .id("fuzzy-dialog")
            .occlude()
            .w(px(effective_dialog_width(760.0, viewport_width)))
            .bg(rgb(p.surface))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.overlay))
            .shadow_lg()
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(FUZZY_JUMP_LABEL),
            )
            .child(Input::new(&fuzzy.input).w_full())
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted))
                            .child(FUZZY_JUMP_OVERLAY_FOOTER_HINT),
                    )
                    .child(Button::new("fuzzy-close").label("閉じる").on_click(close)),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(body),
        )
    }

    /// F1 keyboard-help overlay (read-only).
    pub(super) fn help_dialog(&self, viewport_width: f32, cx: &mut Context<Self>) -> Option<Div> {
        if !self.is_help_open() {
            return None;
        }
        let p = self.palette;
        let close = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.close_modal_if(ModalKind::Help, cx);
            cx.notify();
        });
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    this.close_modal_if(ModalKind::Help, cx);
                    cx.notify();
                }),
            );
        let mut list = div()
            .id("help-list")
            .flex()
            .flex_col()
            .gap_3()
            .max_h(px(500.0))
            .overflow_y_scroll();
        for (section, shortcuts) in HELP_SECTIONS {
            list = list.child(div().text_xs().text_color(rgb(p.muted)).child(*section));
            for (key, description) in *shortcuts {
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .w(px(230.0))
                                .text_sm()
                                .text_color(rgb(p.text))
                                .child(*key),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
                                .text_color(rgb(p.subtext))
                                .child(*description),
                        ),
                );
            }
        }
        let overrides_line = help_overrides_line(&self.keymap);
        let mut body = div()
            .occlude()
            .w(px(effective_dialog_width(720.0, viewport_width)))
            .bg(rgb(p.surface))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.overlay))
            .shadow_lg()
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("キーボードショートカット"),
            );
        // Static HELP_SECTIONS cannot follow a user rebind. Surface the live
        // overrides above the table instead of rewriting every static row.
        if let Some(line) = overrides_line {
            body = body.child(div().text_sm().text_color(rgb(p.yellow)).child(line));
        }
        let body = body.child(list).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(p.muted))
                        .child(crate::strings::HELP_OVERLAY_FOOTER_HINT),
                )
                .child(Button::new("help-close").label("閉じる").on_click(close)),
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(body),
        )
    }

    /// Read-only properties dialog.
    pub(super) fn properties_dialog(
        &self,
        viewport_width: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let props = self.properties()?;
        let p = self.palette;
        let close = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.close_properties(cx);
        });
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    this.close_properties(cx);
                }),
            );
        let row = |label: &'static str, value: String| {
            div()
                .flex()
                .gap_3()
                .items_start()
                .child(
                    div()
                        .w(px(96.0))
                        .text_xs()
                        .text_color(rgb(p.muted))
                        .child(label),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(rgb(p.text))
                        .child(value),
                )
        };
        let mut form = div()
            .occlude()
            .w(px(effective_dialog_width(560.0, viewport_width)))
            .bg(rgb(p.surface))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.overlay))
            .shadow_lg()
            .p_5()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("プロパティ"),
            )
            .child(row("名前", props.name.clone()))
            .child(row("パス", display_path(&props.path)))
            .child(row("種類", props.kind.to_string()));
        if props.is_dir {
            let value = if props.size_loading {
                "計算中…".to_string()
            } else if let Some(stats) = props.dir_size {
                format!(
                    "{}（{} ファイル / {} フォルダ）",
                    human_size(stats.bytes),
                    stats.files,
                    stats.dirs
                )
            } else {
                "-".to_string()
            };
            let calculate = cx.listener(|this, _: &ClickEvent, _window, cx| {
                this.start_dir_size(cx);
            });
            form = form
                .child(row("サイズ", value))
                .child(div().flex().justify_end().child(if props.size_loading {
                    div()
                        .text_xs()
                        .text_color(rgb(p.muted))
                        .child("サイズを計算中…（Esc で中止）")
                        .into_any_element()
                } else {
                    Button::new("props-size")
                        .label("サイズを計算")
                        .on_click(calculate)
                        .into_any_element()
                }));
        } else if let Some(size) = props.size {
            form = form.child(row(
                "サイズ",
                format!("{}（{size} バイト）", human_size(size)),
            ));
        } else {
            form = form.child(row("サイズ", "-".to_string()));
        }
        form = form.child(row("更新日時", human_datetime(props.modified)));
        if let Some(permissions) = &props.permissions {
            form = form.child(row("パーミッション", permissions.clone()));
        }
        if let Some(target) = &props.symlink_target {
            form = form.child(row("リンク先", display_path(target)));
        }
        form = form.child(
            div()
                .flex()
                .justify_end()
                .child(Button::new("props-close").label("閉じる").on_click(close)),
        );
        form = form.child(
            div()
                .text_xs()
                .text_color(rgb(p.muted))
                .child(crate::strings::PROPERTIES_READ_ONLY_HINT),
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(form),
        )
    }

    /// Modal overlay for the rename dialog (backdrop + centered form).
    pub(super) fn rename_dialog(&self, viewport_width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let rename = self.renaming()?;
        let p = self.palette;
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.cancel_rename(window, cx);
                }),
            );
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.cancel_rename(window, cx);
        });
        let confirm = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.confirm_rename(cx);
        });

        let mut form = div()
            .occlude()
            .w(px(effective_dialog_width(480.0, viewport_width)))
            .bg(rgb(p.surface))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.overlay))
            .shadow_lg()
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("名前変更"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(p.subtext))
                    .truncate()
                    .child(display_path(&rename.target)),
            )
            .child(Input::new(&rename.input).w_full());
        if let Some(error) = &rename.error {
            form = form.child(div().text_sm().text_color(rgb(p.red)).child(error.clone()));
        }
        form = form.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("rename-cancel")
                        .label("キャンセル")
                        .on_click(cancel),
                )
                .child(
                    Button::new("rename-confirm")
                        .label("名前変更")
                        .on_click(confirm),
                ),
        );
        form = form.child(
            div()
                .text_xs()
                .text_color(rgb(p.muted))
                .child(DIALOG_FOOTER_HINT),
        );

        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(form),
        )
    }

    /// Full-screen dimming layer with the centered preferences card.
    pub(super) fn settings_dialog(
        &self,
        viewport_width: f32,
        viewport_height: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let state = self.settings_ui()?;
        // Derive directly from the active (or live-previewed) AppPalette.
        let palette = SettingsUiPalette::from_app_palette(&self.palette);
        let theme_options = [
            ("dark", THEME_LABEL_DARK),
            ("light", THEME_LABEL_LIGHT),
            ("warm_light", THEME_LABEL_WARM_LIGHT),
            ("nord", THEME_LABEL_NORD),
            ("high_contrast_light", THEME_LABEL_HIGH_CONTRAST_LIGHT),
            ("high_contrast_dark", THEME_LABEL_HIGH_CONTRAST_DARK),
            ("system", THEME_LABEL_SYSTEM),
        ];
        let view_options = [("details", "一覧"), ("icons", "アイコン")];
        let sort_options = [
            ("name", SortKey::Name.label()),
            ("kind", SortKey::Kind.label()),
            ("size", SortKey::Size.label()),
            ("modified", SortKey::Modified.label()),
        ];
        let content = render_settings_content::<Explorer>(
            &palette,
            state,
            &theme_options,
            &view_options,
            &sort_options,
            (viewport_width, viewport_height),
            cx,
        );
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    this.dismiss_settings_ui(cx);
                }),
            );
        // AW11: keep the backup notice visible below the card for as long as
        // the session holds it; the startup status bar line is transient.
        let mut card = div()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(content);
        if let Some(notice) = settings_reset_status(&self.settings) {
            let color = self.palette.status_color(&notice);
            card = card.child(
                div()
                    .max_w(px(640.0))
                    .text_xs()
                    .text_color(rgb(color))
                    .child(notice),
            );
        }
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(card),
        )
    }

    /// Modal overlay for the terminal-command settings dialog (Alt+T).
    pub(super) fn terminal_command_dialog(
        &self,
        viewport_width: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let editor = self.terminal_command_editor()?;
        let p = self.palette;
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.close_terminal_command_settings(window, cx);
                }),
            );
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.close_terminal_command_settings(window, cx);
        });
        let confirm = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.confirm_terminal_command(cx);
        });
        let mut form = div()
            .occlude()
            .w(px(effective_dialog_width(480.0, viewport_width)))
            .bg(rgb(p.surface))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.overlay))
            .shadow_lg()
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("ターミナル起動コマンド"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(p.subtext))
                    .child(TERMINAL_COMMAND_DESCRIPTION),
            )
            .child(Input::new(&editor.input).w_full());
        if let Some(error) = &editor.error {
            form = form.child(div().text_sm().text_color(rgb(p.red)).child(error.clone()));
        }
        form = form
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("terminal-command-cancel")
                            .label("キャンセル")
                            .on_click(cancel),
                    )
                    .child(
                        Button::new("terminal-command-confirm")
                            .label("設定")
                            .on_click(confirm),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(dialog_footer_hint_for_session(
                        self.settings.ui_is_read_only(),
                    )),
            );

        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(form),
        )
    }

    /// Modal overlay for the keymap settings dialog (Alt+K).
    pub(super) fn keymap_dialog(&self, viewport_width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let editor = self.keymap_editor()?;
        let p = self.palette;
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.close_keymap_settings(window, cx);
                }),
            );
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.close_keymap_settings(window, cx);
        });
        let confirm = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.confirm_keymap(cx);
        });
        let mut form = div()
            .occlude()
            .w(px(effective_dialog_width(480.0, viewport_width)))
            .bg(rgb(p.surface))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.overlay))
            .shadow_lg()
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("キーマップの設定"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(p.subtext))
                    .child(KEYMAP_INPUT_HINT),
            )
            .child(Input::new(&editor.input).w_full());
        if let Some(error) = &editor.error {
            form = form.child(div().text_sm().text_color(rgb(p.red)).child(error.clone()));
        }
        form = form
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("keymap-cancel")
                            .label("キャンセル")
                            .on_click(cancel),
                    )
                    .child(
                        Button::new("keymap-confirm")
                            .label("設定")
                            .on_click(confirm),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(dialog_footer_hint_for_session(
                        self.settings.ui_is_read_only(),
                    )),
            )
            // AZ08: the settings card already carries the bulk-reset notice;
            // F1 is blocked inside this dialog, so without this footer line
            // there is no in-app guidance left while Alt+K is open.
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(p.muted))
                    .child(KEYMAP_DIALOG_FOOTER_GUIDANCE),
            );

        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(form),
        )
    }

    /// Overlay listing what can still be undone/redone (read-only).
    pub(super) fn undo_history_dialog(
        &self,
        viewport_width: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !self.is_undo_history_open() {
            return None;
        }
        let p = self.palette;
        let close = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.close_modal_if(ModalKind::UndoHistory, cx);
            cx.notify();
        });
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    this.close_modal_if(ModalKind::UndoHistory, cx);
                    cx.notify();
                }),
            );
        let mut body = div()
            .id("undo-history")
            .occlude()
            .w(px(effective_dialog_width(720.0, viewport_width)))
            .bg(rgb(p.surface))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.overlay))
            .shadow_lg()
            .p_5()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("操作の履歴"),
            );
        let undo_actions = self.undo.undo_actions();
        let redo_actions = self.undo.redo_actions();
        if undo_actions.is_empty() && redo_actions.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(rgb(p.muted))
                    .child(format!("{STATUS_UNDO_EMPTY}{STATUS_UNDO_HISTORY_HINT}")),
            );
        }
        if !undo_actions.is_empty() {
            body = body.child(div().text_xs().text_color(rgb(p.muted)).child(format!(
                "元に戻せる操作（{} 件・新しい順）",
                undo_actions.len()
            )));
            for action in &undo_actions {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(120.0))
                                .text_sm()
                                .text_color(rgb(p.text))
                                .child(action.label()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(rgb(p.subtext))
                                .child(Self::undo_action_detail(action)),
                        ),
                );
            }
        }
        if !redo_actions.is_empty() {
            body = body.child(div().text_xs().text_color(rgb(p.muted)).child(format!(
                "やり直せる操作（{} 件・新しい順）",
                redo_actions.len()
            )));
            for action in &redo_actions {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(120.0))
                                .text_sm()
                                .text_color(rgb(p.text))
                                .child(action.label()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(rgb(p.subtext))
                                .child(Self::undo_action_detail(action)),
                        ),
                );
            }
        }
        // AW25: the history list stays read-only, but the overlay must expose a
        // direct undo action. Both the button and Ctrl+Z (handled in
        // `on_key_down`) share `undo_last`, so pointer and keyboard users get
        // the same state transition.
        let undo = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.close_modal_if(ModalKind::UndoHistory, cx);
            this.undo_last(cx);
        });
        // AX07: the overlay also lists redo entries, so give them the same
        // direct execution path. The button and the configured Redo chord in
        // `on_key_down` both call `redo_last`.
        let redo = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.close_modal_if(ModalKind::UndoHistory, cx);
            this.redo_last(cx);
        });
        body = body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("undo-history-undo")
                        .label(crate::strings::HISTORY_UNDO_BUTTON_LABEL)
                        .on_click(undo),
                )
                .child(
                    Button::new("undo-history-redo")
                        .label(crate::strings::HISTORY_REDO_BUTTON_LABEL)
                        .on_click(redo),
                )
                .child(
                    Button::new("undo-history-close")
                        .label("閉じる")
                        .on_click(close),
                ),
        );
        body = body.child(
            div()
                .text_xs()
                .text_color(rgb(p.muted))
                .child(crate::strings::HISTORY_DIALOG_FOOTER_HINT),
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(body),
        )
    }

    /// Read-only preview overlay with a scrollable text area.
    pub(super) fn preview_dialog(
        &self,
        viewport_width: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let preview = self.preview()?;
        let p = self.palette;
        let close = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.close_preview(cx);
        });
        let prev = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.move_preview(-1, cx);
        });
        let next = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.move_preview(1, cx);
        });
        let new_tab = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.preview_open_in_new_tab(cx);
        });
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    this.close_preview(cx);
                }),
            );
        let meta = if preview.loading {
            LOADING.to_string()
        } else if let Some(error) = &preview.error {
            error.clone()
        } else if preview.truncated {
            format!(
                "{}（先頭 {} のみ表示）",
                human_size(preview.size),
                human_size(preview::MAX_PREVIEW_BYTES)
            )
        } else {
            human_size(preview.size)
        };
        let body_text = preview.text.clone().unwrap_or_default();
        let mut panel = div()
            .id("preview-dialog")
            .occlude()
            .w(px(effective_dialog_width(820.0, viewport_width)))
            .max_h(px(620.0))
            .bg(rgb(p.surface))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.overlay))
            .shadow_lg()
            .p_5()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .truncate()
                            .child(preview.title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if preview.error.is_some() {
                                rgb(p.red)
                            } else {
                                rgb(p.muted)
                            })
                            .child(meta),
                    ),
            );
        if let Some(image) = &preview.image_asset {
            panel = panel.child(
                div()
                    .id("preview-image")
                    .max_h(px(480.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(p.base))
                    .rounded_md()
                    .p_3()
                    .child(
                        gpui_kit::img(image.clone())
                            .max_h(px(440.0))
                            .max_w(px(740.0))
                            // BC03: a truncated/ corrupt image passes the magic
                            // sniffer but fails GPUI's async decode. Without a
                            // fallback the element renders an empty box and
                            // `preview.error` stays None.
                            .with_fallback(move || {
                                div()
                                    .id("preview-image-fallback")
                                    .max_h(px(440.0))
                                    .max_w(px(740.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(rgb(p.base))
                                    .rounded_md()
                                    .p_3()
                                    .text_sm()
                                    .text_color(rgb(p.muted))
                                    .child(crate::strings::PREVIEW_IMAGE_FALLBACK_LABEL)
                                    .into_any_element()
                            }),
                    ),
            );
        } else if preview.text.is_some() {
            panel = panel.child(
                div()
                    .id("preview-text")
                    .max_h(px(480.0))
                    .overflow_y_scroll()
                    .bg(rgb(p.base))
                    .rounded_md()
                    .p_3()
                    .font_family("monospace")
                    .text_xs()
                    .text_color(rgb(p.text))
                    .child(body_text),
            );
        }
        let positions = preview::previewable_indices(&self.entries);
        let counter = positions
            .iter()
            .position(|&index| {
                self.entries.get(index).map(|entry| &entry.path) == Some(&preview.path)
            })
            .map(|position| format!("{} / {}", position + 1, positions.len()))
            .unwrap_or_default();
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(Button::new("preview-prev").label("前へ").on_click(prev))
                        .child(Button::new("preview-next").label("次へ").on_click(next))
                        .child(
                            Button::new("preview-new-tab")
                                .label("新タブで開く")
                                .on_click(new_tab),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_xs().text_color(rgb(p.muted)).child(counter))
                        .child(Button::new("preview-close").label("閉じる").on_click(close)),
                ),
        );
        panel = panel.child(
            div()
                .text_xs()
                .text_color(rgb(p.muted))
                .child(PREVIEW_OVERLAY_FOOTER_HINT),
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(panel),
        )
    }

    /// Modal overlay for the bookmark-label editor (F6-49).
    pub(super) fn label_dialog(&self, viewport_width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let editor = self.label_editor()?;
        let p = self.palette;
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(gpui::black().opacity(0.45))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    this.close_label_editor(cx);
                }),
            );
        let cancel = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.close_label_editor(cx);
        });
        let confirm = cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.commit_label_editor(cx);
        });
        let remove = {
            let path = editor.path.clone();
            cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.clear_bookmark_label(&path, cx);
                this.close_label_editor(cx);
            })
        };
        let form = div()
            .occlude()
            .w(px(effective_dialog_width(480.0, viewport_width)))
            .bg(rgb(p.surface))
            .rounded_lg()
            .border_1()
            .border_color(rgb(p.overlay))
            .shadow_lg()
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("ブックマークラベル"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(p.subtext))
                    .truncate()
                    .child(display_path(&editor.path)),
            )
            .child(Input::new(&editor.input).w_full())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("label-cancel")
                            .label(LABEL_CANCEL)
                            .on_click(cancel),
                    )
                    .child(Button::new("label-remove").label("削除").on_click(remove))
                    .child(Button::new("label-confirm").label("設定").on_click(confirm)),
            )
            .child(div().text_xs().text_color(rgb(p.muted)).child(format!(
                "{} / {}",
                dialog_footer_hint_for_session(self.settings.ui_is_read_only()),
                DIALOG_FOOTER_DELETE_SUFFIX
            )));
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(form),
        )
    }

    /// Render the single active modal overlay (#46). `ModalKind::Location`
    /// renders inline in the top bar slot (`location_bar`), so it yields `None` here.
    pub(super) fn active_modal_overlay(
        &self,
        viewport_width: f32,
        viewport_height: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        match self.active_modal_kind()? {
            ModalKind::Renaming => self.rename_dialog(viewport_width, cx),
            ModalKind::Properties => self.properties_dialog(viewport_width, cx),
            ModalKind::Help => self.help_dialog(viewport_width, cx),
            ModalKind::Preview => self.preview_dialog(viewport_width, cx),
            ModalKind::UndoHistory => self.undo_history_dialog(viewport_width, cx),
            ModalKind::LabelEditor => self.label_dialog(viewport_width, cx),
            ModalKind::Fuzzy => self.fuzzy_dialog(viewport_width, cx),
            ModalKind::TerminalCommandEditor => self.terminal_command_dialog(viewport_width, cx),
            ModalKind::KeymapEditor => self.keymap_dialog(viewport_width, cx),
            ModalKind::SettingsUi => self.settings_dialog(viewport_width, viewport_height, cx),
            ModalKind::Location => None,
        }
    }
}
