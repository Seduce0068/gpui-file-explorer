// SPDX-License-Identifier: AGPL-3.0-or-later
//! GPUI view rendering for the settings preferences overlay.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::settings::COLUMN_KEYS;

use super::catalog::{
    APPEARANCE_ICONS_DESCRIPTION, APPEARANCE_ICONS_KEYWORDS, APPEARANCE_THEME_DESCRIPTION,
    APPEARANCE_THEME_KEYWORDS, APPEARANCE_VIEW_DESCRIPTION, APPEARANCE_VIEW_KEYWORDS,
    FILES_COLUMN_DESCRIPTION, FILES_COLUMN_KEYWORDS, FILES_HIDDEN_DESCRIPTION,
    FILES_HIDDEN_KEYWORDS, FILES_SORT_DESCRIPTION, FILES_SORT_KEYWORDS,
    FILES_THUMBNAILS_DESCRIPTION, FILES_THUMBNAILS_KEYWORDS, PERSONALIZE_INFO_KEYWORDS,
    PERSONALIZE_PALETTE_CHANGE_HINT, PERSONALIZE_PALETTE_KEYWORDS, SETTINGS_KEYMAP_INPUT_HINT,
    SHORTCUTS_DEFAULTS_KEYWORDS, SHORTCUTS_DEFAULT_LINES, SHORTCUTS_KEYMAP_KEYWORDS,
    TERMINAL_COMMAND_KEYWORDS, TERMINAL_COMMAND_SETTINGS_HINT,
};
use super::{
    cancel_label, column_ids, column_label, column_width_label, footer_status_text, matches_query,
    no_match_hint, ordered_column_keys, save_label, selected_index, settings_footer_f1_note,
    settings_footer_legend, tabs_matching_query, SettingsTab, SettingsUiAction, SettingsUiHost,
    SettingsUiPalette, SettingsUiState,
};

// ---------------------------------------------------------------------------
// Small building blocks
// ---------------------------------------------------------------------------

fn section_title(palette: &SettingsUiPalette, title: &str) -> impl IntoElement {
    div()
        .w_full()
        .pb_1()
        .text_sm()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(palette.accent))
        .child(title.to_string())
}

fn divider(palette: &SettingsUiPalette) -> impl IntoElement {
    div().w_full().h(px(1.0)).bg(rgb(palette.overlay)).my_2()
}

/// A label + description on the left and the control on the right, matching
/// the layout of KDE/GNOME preferences dialogs.
fn setting_row(
    palette: &SettingsUiPalette,
    label: &str,
    description: &str,
    control: impl IntoElement,
) -> impl IntoElement {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .py_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .w_full()
                        .text_sm()
                        .text_color(rgb(palette.text))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(rgb(palette.subtext))
                        .child(description.to_string()),
                ),
        )
        .child(control)
}

/// One static line of read-only information (used by Personalize / Shortcuts).
fn info_line(palette: &SettingsUiPalette, text: &str) -> impl IntoElement {
    div()
        .w_full()
        .py_1()
        .text_xs()
        .text_color(rgb(palette.subtext))
        .child(text.to_string())
}

/// Read-only version line shown on the Personalize info page (Q08).
///
/// Pure so the wording can be regression-tested without a GPUI window. The
/// `バージョン` keyword in `PERSONALIZE_INFO_KEYWORDS` advertises this row, so
/// the rendered text must actually contain it — otherwise a search for that
/// word highlights a section with nothing matching on screen.
pub(super) fn personalize_version_info_line() -> String {
    format!(
        "バージョン: gpui-file-explorer v{}",
        env!("CARGO_PKG_VERSION")
    )
}

/// Read-only license line shown on the Personalize info page (S10).
///
/// F1 help is swallowed while the settings dialog owns the keyboard, so the
/// license row that otherwise exists only in `strings::HELP_SECTIONS` is
/// repeated here. Pure like [`personalize_version_info_line`] so a sync test
/// can prove the two copies cannot drift.
pub(super) fn personalize_license_info_line() -> String {
    "ライセンス: AGPL-3.0-or-later".to_string()
}

/// Read-only source line shown on the Personalize info page (S10).
///
/// Uses the same URL as the F1 help entry in `strings::HELP_SECTIONS`; the sync
/// test compares them verbatim (like Q08 for the version row).
pub(super) fn personalize_source_info_line() -> String {
    "ソース: https://github.com/Seduce0068/gpui-file-explorer".to_string()
}

/// Read-only application line shown on the Personalize info page (X14).
///
/// `情報` / `about` in [`PERSONALIZE_INFO_KEYWORDS`] previously pointed at a
/// page with no visible match (M09). The keywords now appear verbatim here.
pub(super) fn personalize_app_info_line() -> &'static str {
    "gpui-file-explorer — GPUI 製のファイルマネージャー（情報 / about）"
}

/// Every read-only line rendered on the Personalize info page, in order.
///
/// Pure so both the renderer and the keyword-visibility test use the exact same
/// strings (X14). Duplicating the literals in the test would let the page drift
/// silently and reintroduce the M09 failure.
///
/// AJ09: a read-only session must not promise that settings will be written to
/// `settings.json`; the canonical note from `strings.rs` replaces that line.
pub(super) fn personalize_info_lines(read_only: bool) -> Vec<String> {
    let (save_line, palette_line) = if read_only {
        (
            crate::strings::settings_read_only_save_note!().to_string(),
            crate::strings::settings_read_only_palette_note!().to_string(),
        )
    } else {
        (
            "設定は ~/.config/gpui-file-explorer/settings.json に保存されます。".to_string(),
            "配色はテーマ設定に連動し、変更は保存時に反映されます。".to_string(),
        )
    };
    vec![
        personalize_app_info_line().to_string(),
        personalize_version_info_line(),
        personalize_license_info_line(),
        personalize_source_info_line(),
        save_line,
        palette_line,
    ]
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// Render the centered settings card **content** only. The host wraps it in
/// the dimming backdrop and centers it in the window.
///
/// `theme_options`, `view_options` and `sort_options` are `(value, label)`
/// pairs; the host owns the concrete lists so it can localize them and map
/// values back to its own enums.
///
/// `viewport_width` comes from the host's `Window`; the card width is clamped
/// through `crate::effective_dialog_width` so narrow viewports never overflow.
pub fn render_settings_content<V: SettingsUiHost>(
    palette: &SettingsUiPalette,
    state: &SettingsUiState,
    theme_options: &[(&str, &str)],
    view_options: &[(&str, &str)],
    sort_options: &[(&str, &str)],
    viewport: (f32, f32),
    cx: &mut Context<V>,
) -> impl IntoElement {
    let (viewport_width, viewport_height) = viewport;
    let card_width = crate::effective_dialog_width(760.0, viewport_width);
    let card_max_height = crate::layout::effective_dialog_height(viewport_height);
    let query_value = state.search_input.read(cx).value();
    let query = query_value.trim();

    let save_click = cx.listener(|this: &mut V, _: &ClickEvent, _window, cx| {
        this.on_settings_action(SettingsUiAction::Save, cx);
    });
    let reset_click = cx.listener(|this: &mut V, _: &ClickEvent, _window, cx| {
        this.on_settings_action(SettingsUiAction::ResetDefaults, cx);
    });
    let cancel_click = cx.listener(|this: &mut V, _: &ClickEvent, _window, cx| {
        this.on_settings_action(SettingsUiAction::Cancel, cx);
    });

    // Clone the option values into owned strings: `cx.listener` callbacks must
    // be 'static and cannot borrow the option slices.
    let theme_values: Vec<String> = theme_options
        .iter()
        .map(|(value, _)| (*value).to_string())
        .collect();
    let view_values: Vec<String> = view_options
        .iter()
        .map(|(value, _)| (*value).to_string())
        .collect();
    let sort_values: Vec<String> = sort_options
        .iter()
        .map(|(value, _)| (*value).to_string())
        .collect();

    let theme_radios = RadioGroup::new("settings-theme-group")
        .selected_index(Some(selected_index(theme_options, &state.theme_choice)))
        .w(px(260.0))
        .children(theme_options.iter().map(|(_, label)| (*label).to_string()))
        .on_click(
            cx.listener(move |this: &mut V, index: &usize, _window, cx| {
                if let Some(value) = theme_values.get(*index) {
                    this.on_settings_action(SettingsUiAction::SetTheme(value.clone()), cx);
                }
            }),
        );
    let view_radios = RadioGroup::new("settings-view-group")
        .selected_index(Some(selected_index(view_options, &state.view_choice)))
        .w(px(260.0))
        .children(view_options.iter().map(|(_, label)| (*label).to_string()))
        .on_click(
            cx.listener(move |this: &mut V, index: &usize, _window, cx| {
                if let Some(value) = view_values.get(*index) {
                    this.on_settings_action(SettingsUiAction::SetView(value.clone()), cx);
                }
            }),
        );
    let sort_radios = RadioGroup::new("settings-sort-group")
        .selected_index(Some(selected_index(sort_options, &state.sort_choice)))
        .w(px(260.0))
        .children(sort_options.iter().map(|(_, label)| (*label).to_string()))
        .on_click(
            cx.listener(move |this: &mut V, index: &usize, _window, cx| {
                if let Some(value) = sort_values.get(*index) {
                    this.on_settings_action(SettingsUiAction::SetSort(value.clone()), cx);
                }
            }),
        );
    let hidden_switch = Switch::new("settings-show-hidden")
        .checked(state.show_hidden)
        .on_click(cx.listener(|this: &mut V, checked: &bool, _window, cx| {
            this.on_settings_action(SettingsUiAction::ToggleHidden(*checked), cx);
        }));
    let thumbnails_switch = Switch::new("settings-show-thumbnails")
        .checked(state.show_thumbnails)
        .on_click(cx.listener(|this: &mut V, checked: &bool, _window, cx| {
            this.on_settings_action(SettingsUiAction::ToggleThumbnails(*checked), cx);
        }));
    let default_app_icons_switch = Switch::new("settings-default-app-icons")
        .checked(state.use_default_app_icons)
        .on_click(cx.listener(|this: &mut V, checked: &bool, _window, cx| {
            this.on_settings_action(SettingsUiAction::ToggleDefaultAppIcons(*checked), cx);
        }));

    let show_appearance_theme = matches_query(query, APPEARANCE_THEME_KEYWORDS);
    let show_appearance_view = matches_query(query, APPEARANCE_VIEW_KEYWORDS);
    let show_appearance_icons = matches_query(query, APPEARANCE_ICONS_KEYWORDS);
    let show_files_hidden = matches_query(query, FILES_HIDDEN_KEYWORDS);
    let show_files_thumbnails = matches_query(query, FILES_THUMBNAILS_KEYWORDS);
    let show_files_sort = matches_query(query, FILES_SORT_KEYWORDS);
    let show_files_columns = matches_query(query, FILES_COLUMN_KEYWORDS);
    let show_shortcuts_keymap = matches_query(query, SHORTCUTS_KEYMAP_KEYWORDS);
    let show_shortcuts_defaults = matches_query(query, SHORTCUTS_DEFAULTS_KEYWORDS);
    let show_terminal_command = matches_query(query, TERMINAL_COMMAND_KEYWORDS);
    let show_personalize_palette = matches_query(query, PERSONALIZE_PALETTE_KEYWORDS);
    let show_personalize_info = matches_query(query, PERSONALIZE_INFO_KEYWORDS);

    // With a non-empty query, a tab with no matching rows would otherwise
    // render as a blank column. Work out which tabs do match so we can point
    // the user at them instead.
    let matching_tabs = tabs_matching_query(query);
    let current_tab_has_matches = matching_tabs.contains(&state.tab);

    let body = match state.tab {
        SettingsTab::Appearance => {
            let mut column = div().w_full().min_w_0().flex().flex_col().gap_2();
            if show_appearance_theme {
                let swatches = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(palette.overlay))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(palette.subtext))
                            .child("現在のプレビュー配色（キャンセルで元に戻ります）"),
                    )
                    .child(
                        div().flex().items_center().gap_1().children(
                            [
                                palette.surface,
                                palette.text,
                                palette.accent,
                                palette.green,
                                palette.red,
                            ]
                            .into_iter()
                            .map(|color| {
                                div()
                                    .size(px(14.0))
                                    .rounded_full()
                                    .bg(rgb(color))
                                    .border_1()
                                    .border_color(rgb(palette.text))
                            }),
                        ),
                    );
                column = column
                    .child(section_title(palette, "テーマ"))
                    .child(setting_row(
                        palette,
                        "配色",
                        APPEARANCE_THEME_DESCRIPTION,
                        theme_radios,
                    ))
                    .child(swatches);
            }
            if show_appearance_view {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "表示レイアウト"))
                    .child(setting_row(
                        palette,
                        "既定のビュー",
                        APPEARANCE_VIEW_DESCRIPTION,
                        view_radios,
                    ));
            }
            if show_appearance_icons {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "ファイルアイコン"))
                    .child(setting_row(
                        palette,
                        "標準で開くアプリのアイコンを表示",
                        APPEARANCE_ICONS_DESCRIPTION,
                        default_app_icons_switch,
                    ));
            }
            column
        }
        SettingsTab::Files => {
            let mut column = div().w_full().min_w_0().flex().flex_col().gap_2();
            if show_files_hidden {
                column = column
                    .child(section_title(palette, "ファイルの表示"))
                    .child(setting_row(
                        palette,
                        "隠しファイルを表示",
                        FILES_HIDDEN_DESCRIPTION,
                        hidden_switch,
                    ));
            }
            if show_files_thumbnails {
                // Both rows share the ファイルの表示 section; repeat its title
                // only when the hidden-files row was filtered out.
                if !show_files_hidden {
                    column = column.child(section_title(palette, "ファイルの表示"));
                }
                column = column.child(setting_row(
                    palette,
                    "一覧に画像サムネイルを表示",
                    FILES_THUMBNAILS_DESCRIPTION,
                    thumbnails_switch,
                ));
            }
            if show_files_sort {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "並び替え"))
                    .child(setting_row(
                        palette,
                        "既定の並び順",
                        FILES_SORT_DESCRIPTION,
                        sort_radios,
                    ));
            }
            if show_files_columns {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "一覧の列"))
                    .child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(rgb(palette.subtext))
                            .child(FILES_COLUMN_DESCRIPTION),
                    );
                // Visible columns first in the stored order, then hidden ones in
                // canonical order so every column can be re-enabled.
                let ordered = ordered_column_keys(&state.column_prefs);
                let visible_len = state.column_prefs.visible.len();
                for (row_idx, key) in ordered.into_iter().enumerate() {
                    let position = state.column_prefs.visible.iter().position(|k| *k == key);
                    let key_index = COLUMN_KEYS.iter().position(|candidate| *candidate == key);
                    let handles = key_index.and_then(|idx| state.column_focus.get(idx));
                    let ids = column_ids(&key);
                    let label = column_label(&key);
                    let switch_key = key.clone();
                    let switch =
                        Switch::new(ids.0)
                            .checked(position.is_some())
                            .on_click(cx.listener(
                                move |this: &mut V, checked: &bool, _window, cx| {
                                    this.on_settings_action(
                                        SettingsUiAction::SetColumnVisible {
                                            key: switch_key.clone(),
                                            visible: *checked,
                                        },
                                        cx,
                                    );
                                },
                            ));
                    let accent = palette.accent;
                    let mut switch_wrap = div()
                        .id(("settings-column-switch-wrap", row_idx))
                        .role(gpui::Role::Switch)
                        .aria_label(format!("{label} 列を表示"))
                        .aria_toggled(if position.is_some() {
                            gpui::Toggled::True
                        } else {
                            gpui::Toggled::False
                        })
                        .rounded_sm()
                        .p(px(1.0))
                        .border_1()
                        .border_color(gpui_kit::rgba(0x0000_0000))
                        .focus(move |style| style.border_color(rgb(accent)))
                        .child(switch);
                    if let Some(handles) = handles {
                        switch_wrap = switch_wrap.track_focus(&handles[0]);
                    }
                    let up_key = key.clone();
                    let mut up = Button::new(ids.1)
                        .label("↑")
                        .disabled(position.is_none_or(|index| index == 0))
                        .on_click(
                            cx.listener(move |this: &mut V, _: &ClickEvent, _window, cx| {
                                this.on_settings_action(
                                    SettingsUiAction::MoveColumn {
                                        key: up_key.clone(),
                                        delta: -1,
                                    },
                                    cx,
                                );
                            }),
                        );
                    if let Some(handles) = handles {
                        up = up.track_focus(&handles[1]);
                    }
                    let down_key = key.clone();
                    let mut down = Button::new(ids.2)
                        .label("↓")
                        .disabled(position.is_none_or(|index| index + 1 == visible_len))
                        .on_click(
                            cx.listener(move |this: &mut V, _: &ClickEvent, _window, cx| {
                                this.on_settings_action(
                                    SettingsUiAction::MoveColumn {
                                        key: down_key.clone(),
                                        delta: 1,
                                    },
                                    cx,
                                );
                            }),
                        );
                    if let Some(handles) = handles {
                        down = down.track_focus(&handles[2]);
                    }
                    let width = column_width_label(&state.column_prefs, &key);
                    column = column.child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_1()
                            .child(switch_wrap)
                            .child(
                                div()
                                    .w(px(72.0))
                                    .text_xs()
                                    .text_color(rgb(palette.text))
                                    .child(label),
                            )
                            .child(up)
                            .child(down)
                            .child(div().flex_1())
                            .child(div().text_xs().text_color(rgb(palette.muted)).child(width)),
                    );
                }
            }
            column
        }
        SettingsTab::Shortcuts => {
            let mut column = div().w_full().flex().flex_col().gap_2();
            if show_shortcuts_keymap {
                column = column
                    .child(section_title(palette, "キーボードショートカット"))
                    .child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(rgb(palette.subtext))
                            .child(SETTINGS_KEYMAP_INPUT_HINT),
                    )
                    .child(Input::new(&state.keymap_input).w_full());
            }
            if show_shortcuts_defaults {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "主な既定のショートカット"));
                for line in SHORTCUTS_DEFAULT_LINES {
                    column = column.child(info_line(palette, line));
                }
            }
            column
        }
        SettingsTab::Terminal => {
            let mut column = div().w_full().min_w_0().flex().flex_col().gap_2();
            if show_terminal_command {
                column = column
                    .child(section_title(palette, "ターミナル"))
                    .child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(rgb(palette.subtext))
                            .child(TERMINAL_COMMAND_SETTINGS_HINT),
                    )
                    .child(Input::new(&state.terminal_input).w_full());
            }
            // K13: the "changes apply on Save" hint lives only in the shared
            // footer below. Rendering it here as well showed it twice on this
            // tab whenever the form was clean.
            column
        }
        SettingsTab::Personalize => {
            let mut column = div().w_full().min_w_0().flex().flex_col().gap_2();
            if show_personalize_palette {
                column = column
                    .child(section_title(palette, "カラーパレット"))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_3()
                            .py_2()
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded_md()
                                    .bg(rgb(palette.accent)),
                            )
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded_md()
                                    .bg(rgb(palette.green)),
                            )
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded_md()
                                    .bg(rgb(palette.red)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(palette.subtext))
                                    .child("アクセント / 成功 / エラー"),
                            ),
                    )
                    // AB13: the swatches are display-only; point at the row
                    // that actually changes the accent colors.
                    .child(info_line(palette, PERSONALIZE_PALETTE_CHANGE_HINT));
            }
            if show_personalize_info {
                column = column
                    .child(divider(palette))
                    .child(section_title(palette, "このアプリについて"));
                for line in personalize_info_lines(state.read_only) {
                    column = column.child(info_line(palette, &line));
                }
            }
            column
        }
    };

    // Replace the blank column with a hint that names the tabs holding matches.
    let body = if !query.is_empty() && !current_tab_has_matches {
        div()
            .w_full()
            .py_6()
            .flex()
            .items_center()
            .justify_center()
            .text_sm()
            .text_color(rgb(palette.subtext))
            .child(no_match_hint(&matching_tabs))
    } else {
        body
    };

    let header = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xl()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(palette.text))
                        .child("設定"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(palette.subtext))
                        .child("ファイルマネージャーの環境設定"),
                ),
        )
        .child(
            div()
                .w(px(240.0))
                .min_w_0()
                // AR01: gpui-kit 0.9.1 の組み込み × クリアボタン。入力がある
                // ときだけ右端に出て、InputState::clean で検索欄だけを空にする。
                // 検索は設定ではないので `state.dirty` は一切書き換えない。
                .child(Input::new(&state.search_input).w_full().cleanable(true)),
        );

    let mut tab_bar = div()
        .id("settings-tab-bar")
        .role(gpui::Role::TabList)
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap_1()
        .p_1()
        .rounded_md()
        .bg(rgb(palette.overlay))
        .border_1()
        .border_color(rgb(palette.overlay));
    for (idx, tab) in SettingsTab::ALL.iter().copied().enumerate() {
        let active = state.tab == tab;
        tab_bar = tab_bar.child(
            div()
                .id(("settings-tab", idx))
                .role(gpui::Role::Tab)
                .aria_selected(active)
                .aria_position_in_set(idx + 1)
                .aria_size_of_set(SettingsTab::ALL.len())
                .aria_label(format!("設定タブ: {}", tab.label()))
                .flex_1()
                .px_2()
                .py_1()
                .rounded_sm()
                .border_1()
                .border_color(if active {
                    rgb(palette.accent)
                } else {
                    rgb(palette.overlay)
                })
                .bg(if active {
                    rgb(palette.surface)
                } else {
                    rgb(palette.overlay)
                })
                .text_xs()
                .text_center()
                .text_color(if active {
                    rgb(palette.text)
                } else {
                    rgb(palette.subtext)
                })
                .when(active, |el| el.font_weight(gpui::FontWeight::SEMIBOLD))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(palette.surface)))
                .child(tab.label())
                .on_click(
                    cx.listener(move |this: &mut V, _: &ClickEvent, _window, cx| {
                        this.on_settings_action(SettingsUiAction::Tab(tab), cx);
                    }),
                ),
        );
    }

    let actions = div()
        .w_full()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(rgb(if state.dirty && !state.read_only {
                    palette.red
                } else {
                    palette.muted
                }))
                .child(footer_status_text(state.dirty, state.read_only)),
        )
        .child(
            Button::new("settings-reset")
                .label("表示を既定に戻す")
                .disabled(state.read_only)
                .track_focus(&state.reset_focus)
                .on_click(reset_click),
        )
        .child(
            Button::new("settings-cancel")
                .label(cancel_label(state.dirty, state.read_only))
                .track_focus(&state.cancel_focus)
                .on_click(cancel_click),
        )
        .child(
            Button::new("settings-save")
                .label(save_label(state.read_only))
                .primary()
                .disabled(state.read_only)
                .track_focus(&state.save_focus)
                .on_click(save_click),
        );

    // Validation / save errors live in one shared footer above the buttons so
    // they remain visible on every tab (E01). Rendering them here instead of in
    // a single tab also avoids a duplicate display on Terminal.
    let mut footer = div().w_full().flex_shrink_0().flex().flex_col().gap_2();
    if let Some(error) = &state.error {
        footer = footer.child(
            div()
                .w_full()
                .text_xs()
                .text_color(rgb(palette.red))
                .child(error.clone()),
        );
    }
    // P10: F1 is intentionally swallowed while the dialog owns the keyboard,
    // so the footer always carries its own compact key legend (no search
    // filter or unsaved-state dependency). AG08: the note above the legend
    // explains why F1 is absent instead of leaving a silent omission.
    let footer = footer
        .child(
            div()
                .w_full()
                .text_xs()
                .text_color(rgb(palette.muted))
                .child(settings_footer_f1_note()),
        )
        .child(
            div()
                .w_full()
                .text_xs()
                .text_color(rgb(palette.muted))
                .child(settings_footer_legend(state.read_only)),
        )
        .child(actions);

    div()
        .w(px(card_width))
        .max_h(px(card_max_height))
        .bg(rgb(palette.surface))
        .rounded_lg()
        .border_1()
        .border_color(rgb(palette.overlay))
        .shadow_lg()
        .p_5()
        .flex()
        .flex_col()
        .gap_4()
        .child(header)
        .child(tab_bar)
        .child(divider(palette))
        // AV03: only the body scrolls. With the id/overflow on the outer card,
        // the header, tab bar and footer scrolled out of view on a long
        // Shortcuts list. `min_h_0` lets this flex child shrink to the card's
        // max height so the overflow stays inside the scroll container; the
        // fixed siblings keep their content size.
        .child(
            div()
                // Key scroll state by active tab so switching tabs resets the
                // body scroll offset to the top instead of carrying over the
                // previous tab's scroll position.
                .id(("settings-card-scroll", state.tab.index()))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                // AW12: long chords in the Shortcuts list are wider than the
                // card; keep the vertical scroll and allow horizontal panning
                // so no line is clipped at the right edge.
                .overflow_x_scroll()
                .child(body),
        )
        .child(divider(palette))
        .child(footer)
}
