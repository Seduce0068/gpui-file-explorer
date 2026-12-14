// SPDX-License-Identifier: AGPL-3.0-or-later
//! Theme color palette (`AppPalette`) and WCAG contrast helpers extracted from
//! `main.rs` (Issue #46).

use crate::icons::FileKind;
use crate::status_color;
use gpui_kit::component::ThemeMode;

pub(crate) const C_BASE: u32 = 0x1e1e2e;
pub(crate) const C_MANTLE: u32 = 0x181825;
pub(crate) const C_SURFACE: u32 = 0x313244;
pub(crate) const C_OVERLAY: u32 = 0x3b3d50;
pub(crate) const C_TEXT: u32 = 0xcdd6f4;
pub(crate) const C_SUBTEXT: u32 = 0xbac2de;
pub(crate) const C_MUTED: u32 = 0xb0b8d4;
pub(crate) const C_DIM: u32 = 0xa6aecb;
pub(crate) const C_BLUE: u32 = 0x94bbfb;
pub(crate) const C_GREEN: u32 = 0xa6e3a1;
pub(crate) const C_YELLOW: u32 = 0xf9e2af;
pub(crate) const C_RED: u32 = 0xf69cb5;
pub(crate) const C_MAUVE: u32 = 0xcba6f7;
pub(crate) const C_TEAL: u32 = 0x94e2d5;
pub(crate) const C_LAVENDER: u32 = 0xb4befe;

/// Every hand-drawn color in the explorer, for the active light/dark theme.
///
/// GPUI Component themes its own widgets, but the file explorer paints its
/// list, sidebar, toolbar and dialogs directly. Keeping both Catppuccin
/// flavors in one `Copy` value lets a theme change refresh every surface with
/// a single field assignment (see [`Explorer::apply_theme_mode`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AppPalette {
    pub(crate) base: u32,
    pub(crate) mantle: u32,
    pub(crate) surface: u32,
    pub(crate) overlay: u32,
    pub(crate) text: u32,
    pub(crate) subtext: u32,
    pub(crate) muted: u32,
    pub(crate) dim: u32,
    pub(crate) blue: u32,
    pub(crate) green: u32,
    pub(crate) yellow: u32,
    pub(crate) red: u32,
    pub(crate) mauve: u32,
    pub(crate) teal: u32,
    pub(crate) lavender: u32,
    /// Keyboard-focus row tint (a darker/lighter step off `base`).
    pub(crate) focus: u32,
}

impl AppPalette {
    /// Catppuccin Mocha (the historical application palette).
    pub(crate) const fn dark() -> Self {
        Self {
            base: C_BASE,
            mantle: C_MANTLE,
            surface: C_SURFACE,
            overlay: C_OVERLAY,
            text: C_TEXT,
            subtext: C_SUBTEXT,
            muted: C_MUTED,
            dim: C_DIM,
            blue: C_BLUE,
            green: C_GREEN,
            yellow: C_YELLOW,
            red: C_RED,
            mauve: C_MAUVE,
            teal: C_TEAL,
            lavender: C_LAVENDER,
            focus: 0x252537,
        }
    }

    /// Catppuccin Latte tuned so every text and status color meets WCAG 2.1 AA
    /// (>= 4.5:1 contrast) against `base`, `mantle`, `surface`, and `overlay` (#46).
    pub(crate) const fn light() -> Self {
        Self {
            base: 0xeff1f5,
            mantle: 0xe6e9ef,
            surface: 0xd8dce6,
            overlay: 0xc7cbd6,
            text: 0x2c2f42,
            subtext: 0x3c3f55,
            muted: 0x454860,
            dim: 0x4c4f69,
            blue: 0x1244ad,
            green: 0x1b5712,
            yellow: 0x704304,
            red: 0x9b0b2a,
            mauve: 0x6221b5,
            teal: 0x0a565b,
            lavender: 0x3444b8,
            focus: 0xdad9e9,
        }
    }

    pub(crate) fn for_mode(mode: ThemeMode) -> Self {
        if mode.is_dark() {
            Self::dark()
        } else {
            Self::light()
        }
    }

    /// Re-map the pure `status_color` classifier's Mocha constants onto the
    /// active palette so warnings/errors stay legible on the light background.
    pub(crate) fn status_color(&self, status: &str) -> u32 {
        match status_color(status) {
            C_YELLOW => self.yellow,
            C_RED => self.red,
            _ => self.green,
        }
    }

    /// Icon tint for a file kind, from the active palette. The standalone
    /// `kind_color` stays Mocha-based for its pure unit tests; this method is
    /// what the rendered rows and cells use.
    pub(crate) fn kind_color(&self, kind: FileKind) -> u32 {
        match kind {
            FileKind::Folder => self.blue,
            FileKind::Symlink => self.muted,
            FileKind::Image => self.green,
            FileKind::Code => self.lavender,
            FileKind::Archive => self.yellow,
            FileKind::Pdf => self.red,
            FileKind::Text => self.subtext,
            FileKind::Audio => self.mauve,
            FileKind::Video => self.teal,
            FileKind::Unknown => self.muted,
        }
    }
}

/// WCAG 2.1 relative luminance for a `0xRRGGBB` sRGB color.
#[cfg(test)]
pub(crate) fn wcag_relative_luminance(rgb: u32) -> f64 {
    pub(crate) fn channel(byte: u32) -> f64 {
        let v = f64::from(byte & 0xff) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(rgb >> 16) + 0.7152 * channel(rgb >> 8) + 0.0722 * channel(rgb)
}

/// WCAG 2.1 contrast ratio between two `0xRRGGBB` sRGB colors.
#[cfg(test)]
pub(crate) fn wcag_contrast_ratio(fg: u32, bg: u32) -> f64 {
    let l1 = wcag_relative_luminance(fg);
    let l2 = wcag_relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}
