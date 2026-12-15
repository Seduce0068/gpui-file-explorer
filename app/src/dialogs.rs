// SPDX-License-Identifier: AGPL-3.0-or-later
//! Modal dialog overlays rendered on top of `Explorer`.
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::gpui::{
    self, div, px, rgb, ClickEvent, Context, Div, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, StatefulInteractiveElement, Styled,
};

use crate::keymap::help_overrides_line;
use crate::layout::effective_dialog_width;
use crate::modals::ModalKind;
use crate::model::{display_path, human_datetime, human_size, SortKey};
use crate::settings_status::settings_reset_status;
use crate::settings_ui::{render_settings_content, SettingsUiPalette};
use crate::strings::{
    DIALOG_FOOTER_HINT, EMPTY_SEARCH, FUZZY_JUMP_LABEL, FUZZY_JUMP_OVERLAY_FOOTER_HINT,
    HELP_SECTIONS, THEME_LABEL_DARK, THEME_LABEL_LIGHT, THEME_LABEL_SYSTEM,
};
use crate::Explorer;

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
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let state = self.settings_ui()?;
        // The effective (resolved) theme decides which palette the card uses.
        let palette = if self.settings.theme.is_dark() {
            SettingsUiPalette::dark()
        } else {
            SettingsUiPalette::light()
        };
        let theme_options = [
            ("dark", THEME_LABEL_DARK),
            ("light", THEME_LABEL_LIGHT),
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
            viewport_width,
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
}
