// SPDX-License-Identifier: AGPL-3.0-or-later
//! Theme-aware toolbar icon button builders and tint helpers.

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::palette::AppPalette;

/// Icon tint for a toolbar button from the active palette.
///
/// The toolbar buttons set an explicit `text_color`, which overrides any
/// color inherited from the gpui-component theme. They must therefore be
/// tinted from [`AppPalette`] directly: the old hardcoded Mocha constants
/// left light-theme icons at ~1.2:1 against the light toolbar (C03).
/// Pure so the theme mapping can be unit-tested without a GPU window.
pub(crate) fn icon_button_text_color(palette: &AppPalette, enabled: bool) -> u32 {
    if enabled {
        palette.text
    } else {
        palette.dim
    }
}

/// Border color for toggleable toolbar buttons. Keeping a 1px border in both
/// states avoids layout shift when toggling while making active tools clear
/// across dark, light, and high-contrast themes.
pub(crate) fn icon_button_active_border_color(palette: &AppPalette, active: bool) -> u32 {
    if active {
        palette.blue
    } else {
        palette.mantle
    }
}

/// Subtle vertical divider separating logical toolbar command groups
/// (navigation, history, view, location, actions).
pub(crate) fn toolbar_separator(palette: &AppPalette) -> Div {
    div()
        .w(px(1.0))
        .h(px(16.0))
        .mx_0p5()
        .bg(rgb(palette.surface))
}

/// Toolbar button that shows a persistent active state (e.g. the current
/// list/grid layout). Colors come from the active `palette`; the explicit
/// `text_color`/`hover` overrides win over any inherited component theme.
pub(crate) fn icon_button_active(
    palette: &AppPalette,
    id: &'static str,
    label: &'static str,
    icon: IconName,
    enabled: bool,
    active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let text = icon_button_text_color(palette, enabled);
    let surface = palette.surface;
    let border = icon_button_active_border_color(palette, active);
    div()
        .id(id)
        .aria_label(label)
        .flex()
        .items_center()
        .justify_center()
        .w(px(28.0))
        .h(px(28.0))
        .rounded_md()
        .border_1()
        .border_color(rgb(border))
        .when(active, |button| button.bg(rgb(surface)))
        .text_color(rgb(text))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(|style| style.bg(rgb(surface)))
                .on_click(on_click)
        })
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .child(Icon::new(icon))
}

/// Toolbar button: Lucide icon inside a hoverable square, tinted from the
/// active `palette` (see [`icon_button_active`] for the rationale).
pub(crate) fn icon_button(
    palette: &AppPalette,
    id: &'static str,
    label: &'static str,
    icon: IconName,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let text = icon_button_text_color(palette, enabled);
    let surface = palette.surface;
    div()
        .id(id)
        .aria_label(label)
        .flex()
        .items_center()
        .justify_center()
        .w(px(28.0))
        .h(px(28.0))
        .rounded_md()
        .text_color(rgb(text))
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(|style| style.bg(rgb(surface)))
                .on_click(on_click)
        })
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .child(Icon::new(icon))
}

#[cfg(test)]
mod tests {
    use super::{icon_button_text_color, AppPalette};
    use crate::palette::{C_DIM, C_TEXT};

    #[test]
    fn toolbar_icon_tint_comes_from_the_active_palette() {
        // C03: the toolbar buttons used to hardcode Mocha `C_TEXT`/`C_DIM`,
        // so in the light theme the icons stayed dark-on-light and were
        // nearly invisible. The tint must follow the active palette.
        let dark = AppPalette::dark();
        let light = AppPalette::light();

        assert_eq!(icon_button_text_color(&dark, true), C_TEXT);
        assert_eq!(icon_button_text_color(&dark, false), C_DIM);
        assert_eq!(icon_button_text_color(&light, true), light.text);
        assert_eq!(icon_button_text_color(&light, false), light.dim);

        // The enabled light tint must differ from the old hardcoded Mocha one.
        assert_ne!(light.text, C_TEXT);
        assert_ne!(
            icon_button_text_color(&light, true),
            icon_button_text_color(&dark, true)
        );
    }

    #[test]
    fn toolbar_active_border_uses_accent_when_active_and_mantle_when_idle() {
        for palette in [
            AppPalette::dark(),
            AppPalette::light(),
            AppPalette::high_contrast_dark(),
            AppPalette::high_contrast_light(),
        ] {
            assert_eq!(
                super::icon_button_active_border_color(&palette, true),
                palette.blue
            );
            assert_eq!(
                super::icon_button_active_border_color(&palette, false),
                palette.mantle
            );
            assert_ne!(
                super::icon_button_active_border_color(&palette, true),
                super::icon_button_active_border_color(&palette, false)
            );
        }
    }
}
