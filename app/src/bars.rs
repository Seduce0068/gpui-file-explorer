// SPDX-License-Identifier: AGPL-3.0-or-later
//! Chrome bars rendered around the `Explorer` main pane (location bar,
//! search / history / saved-search bars, and status bar).
//!
//! Extracted from `main.rs` (#46) as a child module so `impl Explorer` methods
//! keep direct access to `Explorer` state without widening field visibility.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::gpui::prelude::FluentBuilder;
use gpui_kit::gpui::{
    div, px, rgb, ClickEvent, Context, Div, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled,
};

use crate::modals::ActiveModal;
use crate::model::{display_path, human_datetime};
use crate::settings_status::saved_search_caption;
use crate::status_format::{
    format_selected, load_error_display_text, selection_status_text, version_label,
    visible_secondary_slots, SecondarySlot,
};
use crate::strings::*;
use crate::{trash_view, Explorer};
use crate::{SearchKind, SearchMode, SearchScope, ViewSource};

impl Explorer {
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
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .text_xs()
                    .cursor_pointer()
                    .when(active, |button| button.bg(rgb(p.surface)))
                    .text_color(if active { rgb(p.text) } else { rgb(p.subtext) })
                    .hover(|style| style.bg(rgb(p.surface)))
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
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .text_xs()
                    .cursor_pointer()
                    .when(active, |button| button.bg(rgb(p.surface)))
                    .text_color(if active { rgb(p.text) } else { rgb(p.subtext) })
                    .hover(|style| style.bg(rgb(p.surface)))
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
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .text_xs()
                    .cursor_pointer()
                    .when(active, |button| button.bg(rgb(p.surface)))
                    .text_color(if active { rgb(p.text) } else { rgb(p.subtext) })
                    .hover(|style| style.bg(rgb(p.surface)))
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
            .child(div().text_color(rgb(p.muted)).child(selection_status_text(
                self.selection.len(),
                selection_detail.as_deref(),
                self.implicit_selection,
            )));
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
                    div()
                        .text_color(rgb(p.subtext))
                        .child(format!("隠し {hidden_count} 件"))
                        .into_any_element()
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
                        .text_color(rgb(p.muted))
                        .cursor_pointer()
                        .hover(|style| style.text_color(rgb(p.text)))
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
}
