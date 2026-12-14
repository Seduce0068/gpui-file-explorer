use gpui_kit::Modifiers;

use crate::settings_ui::SettingsTab;

/// Pure: discard a dialog's stale validation error when its input changes.
/// Returns `true` only when an error was present, so callers notify once.
pub(crate) fn clear_dialog_error(error: &mut Option<String>) -> bool {
    error.take().is_some()
}

/// Step one settings page by `delta`, wrapping at both ends (G08). Kept pure
/// so the Ctrl+Tab / Ctrl+Shift+Tab cycle is regression-testable headlessly.
pub(crate) fn settings_tab_step(tab: SettingsTab, delta: isize) -> SettingsTab {
    let count = SettingsTab::ALL.len() as isize;
    let next = (tab.index() as isize + delta).rem_euclid(count) as usize;
    SettingsTab::from_index(next)
}

/// Pure: map an Alt+digit pressed inside the settings overlay straight to its
/// page (K07). `1`..`5` follow [`SettingsTab::ALL`]; every other key returns
/// `None`, so callers can try it unconditionally without swallowing typing.
pub(crate) fn settings_tab_from_digit_key(key: &str) -> Option<SettingsTab> {
    if key.len() != 1 {
        return None;
    }
    let digit = key.as_bytes()[0];
    if !(b'1'..=b'5').contains(&digit) {
        return None;
    }
    SettingsTab::ALL.get((digit - b'1') as usize).copied()
}

/// Pure: next value of the Files-tab sort radio set (K08). The order matches
/// the `sort_options` passed to `render_settings_content`; an unknown value
/// starts at the first entry so Alt+S always makes visible progress.
pub(crate) fn settings_sort_next(choice: &str) -> &'static str {
    const ORDER: [&str; 4] = ["name", "kind", "size", "modified"];
    match ORDER.iter().position(|value| *value == choice) {
        Some(index) => ORDER[(index + 1) % ORDER.len()],
        None => ORDER[0],
    }
}

/// Whether a keystroke is bare, so a settings row shortcut may claim it (N01).
/// `settings_row_shortcut` only sees the trimmed `key` string and documents
/// that modified chords are intentionally not recognised; the host must add
/// this guard or Ctrl+T / Alt+T / Shift+T / Fn+T would also change the theme and
/// clobber global shortcuts. All five `Modifiers` fields are checked, including
/// `function`. Kept pure so every modifier combination is regression-testable
/// without a GPUI window (the raw host event is not).
pub(crate) fn settings_row_key_is_bare(modifiers: &Modifiers) -> bool {
    !modifiers.control
        && !modifiers.alt
        && !modifiers.shift
        && !modifiers.platform
        && !modifiers.function
}
