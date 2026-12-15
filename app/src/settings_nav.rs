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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_ui::SettingsTab;

    #[test]
    fn dialog_error_clears_on_input_change() {
        let mut error = Some("既に存在します".to_string());
        assert!(clear_dialog_error(&mut error));
        assert!(error.is_none());
        assert!(
            !clear_dialog_error(&mut error),
            "clearing an empty error needs no repaint"
        );
    }

    #[test]
    fn settings_tab_step_wraps_in_both_directions() {
        assert_eq!(
            settings_tab_step(SettingsTab::Appearance, 1),
            SettingsTab::Files
        );
        assert_eq!(
            settings_tab_step(SettingsTab::Personalize, 1),
            SettingsTab::Appearance
        );
        assert_eq!(
            settings_tab_step(SettingsTab::Appearance, -1),
            SettingsTab::Personalize
        );
        assert_eq!(
            settings_tab_step(SettingsTab::Files, -1),
            SettingsTab::Appearance
        );
        for tab in SettingsTab::ALL {
            assert_eq!(settings_tab_step(tab, SettingsTab::ALL.len() as isize), tab);
        }
    }

    #[test]
    fn settings_digit_key_maps_to_displayed_tabs_only() {
        for (index, tab) in SettingsTab::ALL.iter().enumerate() {
            let key = char::from_digit(index as u32 + 1, 10).unwrap().to_string();
            assert_eq!(settings_tab_from_digit_key(&key), Some(*tab));
        }
        assert_eq!(settings_tab_from_digit_key("0"), None);
        assert_eq!(settings_tab_from_digit_key("6"), None);
        assert_eq!(settings_tab_from_digit_key("a"), None);
        assert_eq!(settings_tab_from_digit_key(""), None);
        assert_eq!(settings_tab_from_digit_key("12"), None);
    }

    #[test]
    fn settings_sort_next_cycles_and_wraps() {
        // AX10: expectations come from the option list so a reordered radio set
        // cannot leave the shortcut helper silently out of step.
        let options = ["name", "kind", "size", "modified"];
        for (index, value) in options.iter().enumerate() {
            assert_eq!(
                settings_sort_next(value),
                options[(index + 1) % options.len()],
                "{value} must advance one step"
            );
        }
        assert_eq!(settings_sort_next(""), options[0]);
        assert_eq!(settings_sort_next("unknown"), options[0]);
    }

    #[test]
    fn settings_row_shortcut_requires_bare_modifiers() {
        assert!(settings_row_key_is_bare(&Modifiers::default()));
        for modified in [
            Modifiers {
                control: true,
                ..Modifiers::default()
            },
            Modifiers {
                alt: true,
                ..Modifiers::default()
            },
            Modifiers {
                shift: true,
                ..Modifiers::default()
            },
            Modifiers {
                platform: true,
                ..Modifiers::default()
            },
            Modifiers {
                function: true,
                ..Modifiers::default()
            },
            Modifiers {
                control: true,
                shift: true,
                ..Modifiers::default()
            },
            Modifiers {
                alt: true,
                platform: true,
                ..Modifiers::default()
            },
        ] {
            assert!(
                !settings_row_key_is_bare(&modified),
                "modified chord must not claim a settings row: {modified:?}"
            );
        }
    }
}
