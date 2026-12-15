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

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::*;
    use crate::palette::{status_color, C_RED};
    use crate::strings::{
        STATUS_BOOKMARK_LABEL_REASON_INVALID_LABEL, STATUS_BOOKMARK_LABEL_REASON_INVALID_PATH,
        STATUS_BOOKMARK_LABEL_REASON_LIMIT, STATUS_BOOKMARK_NOT_PERSISTABLE,
    };

    #[test]
    fn bookmark_toggle_rejects_non_utf8_directory() {
        use std::os::unix::ffi::OsStringExt;

        // A cwd reached through the OS dialog can contain invalid UTF-8; the
        // Ctrl+D guard must refuse it before `toggle_bookmark` and its assert.
        let bad = PathBuf::from(OsString::from_vec(vec![b'/', b't', b'm', b'p', b'/', 0xff]));
        assert_eq!(
            bookmark_toggle_rejection(&bad),
            Some(STATUS_BOOKMARK_NOT_PERSISTABLE.to_string())
        );
        assert_eq!(
            bookmark_toggle_rejection(&PathBuf::from("/tmp/valid")),
            None
        );
    }

    #[test]
    fn bookmark_toggle_rejects_empty_nul_and_oversized_paths() {
        // `can_persist_path` is `sane_path`: non-empty, byte-bounded, NUL-free
        // and UTF-8. Every violation must be rejected before the toggle touches
        // bookmarks, not just the non-UTF-8 case (G14).
        let rejected = Some(STATUS_BOOKMARK_NOT_PERSISTABLE.to_string());
        // T04: the reason must stay generic — it is shown for all four
        // violations, not only for non-UTF-8 paths.
        let reason = rejected.as_ref().expect("a rejection reason");
        assert!(!reason.contains("非UTF-8"), "{reason}");
        assert!(reason.contains("保存できない形式"), "{reason}");
        assert_eq!(bookmark_toggle_rejection(&PathBuf::new()), rejected);
        assert_eq!(
            bookmark_toggle_rejection(&PathBuf::from("tmp\0dir")),
            rejected
        );
        assert_eq!(
            bookmark_toggle_rejection(&PathBuf::from(
                "x".repeat(crate::settings::MAX_PATH_BYTES + 1)
            )),
            rejected
        );
        assert_eq!(
            bookmark_toggle_rejection(&PathBuf::from("/tmp/valid")),
            None
        );
    }

    #[test]
    fn bookmark_label_is_settable_matches_setter_contract() {
        use crate::model::{BookmarkLabel, MAX_BOOKMARK_LABELS, MAX_BOOKMARK_LABEL_BYTES};
        use std::path::Path;

        let mut settings = Settings::default();
        let path = Path::new("/work/project");
        assert!(bookmark_label_is_settable(&settings, path, " work "));
        assert!(!bookmark_label_is_settable(&settings, path, ""));
        assert!(!bookmark_label_is_settable(&settings, path, "   "));
        let too_long = "x".repeat(MAX_BOOKMARK_LABEL_BYTES + 1);
        assert!(!bookmark_label_is_settable(&settings, path, &too_long));
        assert!(!bookmark_label_is_settable(&settings, path, "a\0b"));
        assert!(!bookmark_label_is_settable(
            &settings,
            Path::new(""),
            "work"
        ));

        // `sane_path` rejects these paths even though `BookmarkLabel::new`
        // accepts them. Pair every pre-flight assertion with the real setter
        // so the two contracts cannot drift apart again (E09).
        let mut setter = Settings::default();
        let nul_path = PathBuf::from("/work/pro\0ject");
        assert!(!bookmark_label_is_settable(&settings, &nul_path, "work"));
        assert!(!setter.set_bookmark_label(&nul_path, "work"));
        let too_long_path = PathBuf::from(format!(
            "/{}",
            "x".repeat(crate::settings::MAX_PATH_BYTES + 1)
        ));
        assert!(!bookmark_label_is_settable(
            &settings,
            &too_long_path,
            "work"
        ));
        assert!(!setter.set_bookmark_label(&too_long_path, "work"));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let non_utf8 = PathBuf::from(OsString::from_vec(vec![b'/', 0xff]));
            assert!(!bookmark_label_is_settable(&settings, &non_utf8, "work"));
            assert!(!setter.set_bookmark_label(&non_utf8, "work"));
        }

        // Fill to the cap: a brand-new entry is refused, while the existing
        // entry for `path` is still replaced in place by the real setter.
        assert!(settings.set_bookmark_label(path, "seed"));
        for index in 0..MAX_BOOKMARK_LABELS - 1 {
            settings.bookmark_labels.push(BookmarkLabel {
                path: PathBuf::from(format!("/other/{index}")),
                label: format!("label {index}"),
            });
        }
        assert_eq!(settings.bookmark_labels.len(), MAX_BOOKMARK_LABELS);
        assert!(bookmark_label_is_settable(&settings, path, "new"));
        assert!(settings.set_bookmark_label(path, "new"));
        let fresh = Path::new("/fresh");
        assert!(!bookmark_label_is_settable(&settings, fresh, "work"));
        assert!(!settings.set_bookmark_label(fresh, "work"));
    }

    #[test]
    fn bookmark_label_is_settable_accepts_exact_byte_limits() {
        // Both guards reject only lengths *greater* than the cap, so a value
        // sitting exactly on each limit must be accepted by the pre-flight and
        // by the real setter (E09: keep the two contracts in lockstep).
        let mut settings = Settings::default();

        // One '/' plus (MAX_PATH_BYTES - 1) ASCII bytes hits the path cap.
        let path_cap = crate::settings::MAX_PATH_BYTES;
        let boundary_path = PathBuf::from(format!("/{}", "x".repeat(path_cap - 1)));
        assert_eq!(
            boundary_path.as_os_str().as_encoded_bytes().len(),
            path_cap,
            "test fixture must sit exactly on the path byte limit"
        );

        let label_cap = crate::model::MAX_BOOKMARK_LABEL_BYTES;
        let boundary_label = "L".repeat(label_cap);
        assert_eq!(
            boundary_label.len(),
            label_cap,
            "test fixture must sit exactly on the label byte limit"
        );

        assert!(bookmark_label_is_settable(
            &settings,
            &boundary_path,
            &boundary_label
        ));
        assert!(settings.set_bookmark_label(&boundary_path, &boundary_label));
        assert_eq!(
            settings.bookmark_label(&boundary_path),
            Some(boundary_label.as_str())
        );
    }

    #[test]
    fn bookmark_label_helper_ignores_blank_values() {
        assert_eq!(labeled_display_name("item", None), "item");
        assert_eq!(labeled_display_name("item", Some("  ")), "item");
        assert_eq!(labeled_display_name("item", Some(" home ")), "[home] item");
    }

    #[test]
    fn bookmark_label_rejection_keeps_wording_and_is_red() {
        // R05: ラベル設定拒否は strings.rs の接頭辞から組み立てられ、赤に分類される。
        let rejection = bookmark_label_set_rejection(std::path::Path::new("/tmp/target"), None);
        assert_eq!(rejection, "ラベルを設定できませんでした: /tmp/target");
        assert_eq!(status_color(&rejection), C_RED, "{rejection}");
    }

    #[test]
    fn bookmark_label_not_set_rejection_keeps_wording_and_is_red() {
        // U05 / X03: 未設定拒否は strings.rs の共通接頭辞から組み立てられ、
        // 緑に落ちない。期待値も同じ定数を使い、文言の乖離を検出できるようにする。
        let status = bookmark_label_not_set_status(std::path::Path::new("/tmp/target"));
        assert_eq!(
            status,
            format!("{STATUS_ERROR_PREFIX}{STATUS_BOOKMARK_LABEL_NOT_SET_PREFIX}/tmp/target")
        );
        assert!(status.contains(STATUS_ERROR_PREFIX), "{status}");
        assert_eq!(status_color(&status), C_RED, "{status}");
    }

    #[test]
    fn bookmark_label_rejection_reports_recoverable_reason() {
        // U04: 拒否理由を添えて、ユーザーが対処できるようにする。
        use crate::model::{BookmarkLabel, MAX_BOOKMARK_LABELS, MAX_BOOKMARK_LABEL_BYTES};

        let settings = Settings::default();
        let path = std::path::Path::new("/tmp/target");
        assert_eq!(
            bookmark_label_rejection_reason(&settings, path, "work"),
            None
        );
        assert_eq!(
            bookmark_label_set_rejection(path, None),
            "ラベルを設定できませんでした: /tmp/target"
        );
        assert_eq!(
            bookmark_label_rejection_reason(&settings, std::path::Path::new(""), "work"),
            Some(STATUS_BOOKMARK_LABEL_REASON_INVALID_PATH)
        );
        let too_long = "x".repeat(MAX_BOOKMARK_LABEL_BYTES + 1);
        assert_eq!(
            bookmark_label_rejection_reason(&settings, path, &too_long),
            Some(STATUS_BOOKMARK_LABEL_REASON_INVALID_LABEL)
        );

        // 上限超過の新規ラベルだけが LIMIT。既存ラベルの置換は許可されたまま。
        let mut full = Settings::default();
        assert!(full.set_bookmark_label(path, "seed"));
        for index in 0..MAX_BOOKMARK_LABELS - 1 {
            full.bookmark_labels.push(BookmarkLabel {
                path: PathBuf::from(format!("/other/{index}")),
                label: format!("label {index}"),
            });
        }
        assert_eq!(
            bookmark_label_rejection_reason(&full, std::path::Path::new("/fresh"), "work"),
            Some(STATUS_BOOKMARK_LABEL_REASON_LIMIT)
        );
        assert_eq!(bookmark_label_rejection_reason(&full, path, "new"), None);
        let rejection =
            bookmark_label_set_rejection(path, Some(STATUS_BOOKMARK_LABEL_REASON_LIMIT));
        assert_eq!(
            rejection,
            "ラベルを設定できませんでした: /tmp/target（ラベルの保存件数が上限に達しました。不要なラベルを削除してから再試行してください）"
        );
        assert_eq!(status_color(&rejection), C_RED, "{rejection}");
    }
}
