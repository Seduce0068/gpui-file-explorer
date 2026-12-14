// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pure bookmark display, validation, and rejection-message helpers.

use std::path::Path;

use crate::model::display_path;

use crate::settings::Settings;
use crate::strings::{
    STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX, STATUS_BOOKMARK_LABEL_REASON_INVALID_LABEL,
    STATUS_BOOKMARK_LABEL_REASON_INVALID_PATH, STATUS_BOOKMARK_LABEL_REASON_LIMIT,
    STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX, STATUS_BOOKMARK_NOT_PERSISTABLE, STATUS_ERROR_PREFIX,
};

/// Row name with a bookmark label prefixed. The original name stays visible so
/// the underlying entry can still be recognised (F6-49).
pub(crate) fn labeled_display_name(base: &str, label: Option<&str>) -> String {
    match label {
        Some(label) if !label.trim().is_empty() => format!("[{}] {}", label.trim(), base),
        _ => base.to_owned(),
    }
}

/// Why would `set_bookmark_label` refuse this input? (U04)
///
/// Mirrors the same three checks as the `bookmark_label_is_settable` pre-flight
/// (the path rules of `Settings::sane_path`, `BookmarkLabel::new`, then the
/// `MAX_BOOKMARK_LABELS` cap which does not apply to an existing entry), in the
/// same order. Returning the exact reason instead of a bare `bool` lets the
/// rejection caption tell the user how to recover. Kept pure for regression
/// tests; the wording comes from `strings.rs`.
pub(crate) fn bookmark_label_rejection_reason(
    settings: &Settings,
    path: &Path,
    label: &str,
) -> Option<&'static str> {
    // `sane_path` is private to `settings.rs`; replicate its contract here so
    // this pre-flight agrees with the real setter on unsanitary paths (E09).
    let bytes = path.as_os_str().as_encoded_bytes();
    if bytes.is_empty()
        || bytes.len() > crate::settings::MAX_PATH_BYTES
        || bytes.contains(&0)
        || path.to_str().is_none()
    {
        return Some(STATUS_BOOKMARK_LABEL_REASON_INVALID_PATH);
    }
    if crate::model::BookmarkLabel::new(path, label).is_none() {
        return Some(STATUS_BOOKMARK_LABEL_REASON_INVALID_LABEL);
    }
    if settings.bookmark_label(path).is_none()
        && settings.bookmark_labels.len() >= crate::model::MAX_BOOKMARK_LABELS
    {
        return Some(STATUS_BOOKMARK_LABEL_REASON_LIMIT);
    }
    None
}

/// Pure pre-flight check for `commit_label_editor`: would `set_bookmark_label`
/// accept this label? Validating before `ensure_bookmark_for_label` keeps a
/// rejected label from leaving behind a bookmark with no label attached.
pub(crate) fn bookmark_label_is_settable(settings: &Settings, path: &Path, label: &str) -> bool {
    bookmark_label_rejection_reason(settings, path, label).is_none()
}

/// Rejection caption when a bookmark label cannot be set (R05 / U04). Kept pure
/// so the composed wording and its red colour classification can be regression
/// tested against the exact string the editor handler emits. `reason` is `None`
/// only when the setter refused for a cause the pre-flight cannot see.
pub(crate) fn bookmark_label_set_rejection(path: &Path, reason: Option<&'static str>) -> String {
    let base = format!(
        "{STATUS_BOOKMARK_LABEL_SET_FAILED_PREFIX}{}",
        display_path(path)
    );
    match reason {
        Some(reason) => format!("{base}{reason}"),
        None => base,
    }
}

/// Rejection caption when no bookmark label was set (U05). Both the label
/// editor and the row context menu emit this text; composing it with
/// `STATUS_ERROR_PREFIX` keeps the refusal red instead of letting the inline
/// literal fall through to success green. Kept pure so the exact handler copy
/// can be regression-tested.
pub(crate) fn bookmark_label_not_set_status(path: &Path) -> String {
    format!(
        "{STATUS_ERROR_PREFIX}{STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX}{}",
        display_path(path)
    )
}

/// Rejection caption when toggling a bookmark on an unpersistable path (T04).
///
/// Kept separate from the GPUI method so every unpersistable-path rejection
/// (empty / NUL / non-UTF-8 / oversized) is regression-testable without a
/// running window (T04).
pub(crate) fn bookmark_toggle_rejection(path: &Path) -> Option<String> {
    if Settings::can_persist_path(path) {
        None
    } else {
        Some(STATUS_BOOKMARK_NOT_PERSISTABLE.to_string())
    }
}
