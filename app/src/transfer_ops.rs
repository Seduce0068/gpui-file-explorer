// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pure file-transfer, path-presence, progress-throttling, and clipboard helpers.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::model::human_size;
use gfe_core::ops::{OpError, OpStats};
use tracing::Level;

use crate::strings::{
    OP_DIRS_SUFFIX, OP_DONE_SUFFIX, OP_FILES_SUFFIX, OP_SKIPPED_SUFFIX, STATUS_CANCEL_HINT,
    STATUS_SKIPPED_PREFIX, STATUS_SKIPPED_SUFFIX, STATUS_TRANSFER_VERIFY_SUFFIX,
};

/// Throttle progress-bar updates so a fast copy does not flood the UI.
pub(crate) const PROGRESS_THROTTLE: Duration = Duration::from_millis(80);

/// Presence check that also sees dangling symlinks.
///
/// `Path::exists` follows the link target, so a broken symlink looks absent
/// even though the directory entry is still there. Undo and reveal must treat
/// such a link as present; the check mirrors `copy_entry` / `move_entry`.
pub(crate) fn path_present(path: &Path) -> bool {
    path.exists() || path.is_symlink()
}

/// `symlink_metadata` の結果を転送元の状態に分類する。
///
/// `NotFound` だけが「存在しない」の確認。`PermissionDenied` 等は読み取り不能
/// として扱い、転送側で本来の IO エラーを報告させる（消えたことにしない）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourcePresence {
    Present,
    Missing,
    Unreadable,
}

pub(crate) fn source_presence(metadata: &std::io::Result<std::fs::Metadata>) -> SourcePresence {
    match metadata {
        Ok(_) => SourcePresence::Present,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => SourcePresence::Missing,
        Err(_) => SourcePresence::Unreadable,
    }
}

/// パスを symlink 自身も含めて調べる（壊れた symlink は `Present`）。
pub(crate) fn classify_source_path(path: &Path) -> SourcePresence {
    source_presence(&std::fs::symlink_metadata(path))
}

/// ドロップ先を却下すべきかどうかの純粋判定。
///
/// 確認済みの NotFound、または確実にディレクトリでない場合だけ却下する。
/// 権限不足で stat できなかった場合は転送へ任せ、誤った「見つかりません」を
/// 表示しない（`Path::is_dir` は全エラーを false に折りたたんでいた）。
pub(crate) fn reject_drop_destination(metadata: std::io::Result<std::fs::Metadata>) -> bool {
    match metadata {
        Ok(metadata) => !metadata.is_dir(),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// クリップボードを破棄してよいのは、全ソースが確認済み NotFound のときだけ。
///
/// 読み取り不能なソースや「同じフォルダ」でスキップしたソースが残っている
/// 場合はスロットを保持し、後から再試行できるようにする。
pub(crate) fn clipboard_all_sources_missing(
    missing: usize,
    transferable: usize,
    same_dir: usize,
) -> bool {
    missing > 0 && transferable == 0 && same_dir == 0
}

/// One-line result message for a completed copy/move operation.
pub(crate) fn summarize_op(verb: &str, stats: &OpStats) -> String {
    let mut parts: Vec<String> = Vec::new();
    if stats.files > 0 {
        parts.push(format!("{} {OP_FILES_SUFFIX}", stats.files));
    }
    if stats.dirs > 0 {
        parts.push(format!("{} {OP_DIRS_SUFFIX}", stats.dirs));
    }
    if !stats.skipped.is_empty() {
        parts.push(format!("{} {OP_SKIPPED_SUFFIX}", stats.skipped.len()));
    }
    let mut message = format!("{verb}{OP_DONE_SUFFIX}");
    if !parts.is_empty() {
        message.push_str(&format!("（{}）", parts.join(" / ")));
    }
    if let Some(dest) = stats.created.first() {
        if let Some(name) = dest.file_name() {
            message.push_str(&format!(": {}", name.to_string_lossy()));
        }
    }
    message
}

/// Base log level for a finished transfer, derived from its outcome.
///
/// Cancellation is routine user behaviour (debug), a clean run is informational
/// and any recorded error is at least a failure. The caller downgrades `ERROR`
/// to `WARN` when some items were still transferred (partial failure).
pub(crate) fn transfer_log_level(first_error: &Option<OpError>, cancelled: bool) -> Level {
    if cancelled || matches!(first_error, Some(OpError::Cancelled)) {
        Level::DEBUG
    } else if first_error.is_none() {
        Level::INFO
    } else {
        Level::ERROR
    }
}

/// Whether a byte-progress sample should reach the UI (BB06).
///
/// `emitted_any` — not `last_bytes == 0` — decides whether this is the first
/// update. Using the byte count meant every `done == 0` sample (skipped or
/// instant moves) was treated as a first update and bypassed the ~80 ms
/// throttle. Zero samples are now throttled like every other repeat, while a
/// genuine first sample is always shown immediately.
pub(crate) fn should_forward_progress(
    emitted_any: bool,
    done: u64,
    last_bytes: u64,
    since_last: Duration,
) -> bool {
    if done < last_bytes || (done == last_bytes && done != 0) {
        return false;
    }
    !emitted_any || since_last >= PROGRESS_THROTTLE
}

/// Status text for a byte-progress update during a transfer (U08). Building it
/// here keeps the parenthesised cancel guidance on the shared
/// `STATUS_CANCEL_HINT` constant instead of a hand-copied inline literal.
pub(crate) fn transfer_progress_status(verb: &str, done: u64, total: u64) -> String {
    // BB07: BA01 verification runs *after* the last byte is reported and emits
    // no progress of its own, so a plain "100%" looks like a frozen operation.
    // Spell out that the bytes are done and the destination is being verified.
    let phase_hint = if total > 0 && done >= total {
        format!("（{verb}{STATUS_TRANSFER_VERIFY_SUFFIX}）")
    } else {
        String::new()
    };
    format!(
        "{verb}中… {} / {} {phase_hint}{STATUS_CANCEL_HINT}",
        human_size(done),
        human_size(total)
    )
}

/// Final-status suffix for sources filtered out *before* a transfer starts.
///
/// `run_transfer` replaces `status` immediately with its "…中…" message, so a
/// caller that pre-filters missing/special entries must hand its notice through
/// the transfer instead of assigning it to `status` beforehand.
///
/// T02: every caller hands `(reason, count)` pairs instead of a hand-written
/// sentence, so the wording lives only in `strings.rs`
/// (`STATUS_SKIPPED_PREFIX` / `STATUS_SKIPPED_SUFFIX`). This keeps the paste,
/// move and external-drop paths in sync instead of drifting into three
/// different inline spellings.
pub(crate) fn transfer_skip_notice(parts: &[(&str, usize)]) -> String {
    if parts.is_empty() {
        return String::new();
    }
    let body = parts
        .iter()
        .map(|(reason, count)| format!("{reason} {count}"))
        .collect::<Vec<_>>()
        .join(" / ");
    format!("{STATUS_SKIPPED_PREFIX}{body}{STATUS_SKIPPED_SUFFIX}")
}

/// Internal cut/copy clipboard: one slot holding the current selection.
///
/// The OS clipboard is deliberately not used for file cut/copy: its cut/copy
/// semantics are platform-specific and it would overwrite whatever the user
/// had copied. Paste resolves the source path at operation time.
#[derive(Clone, Debug)]
pub(crate) struct ClipboardSlot {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) cut: bool,
}

/// 完了時にカット用クリップボードを消すかどうかの純粋判定。
///
/// 操作開始後に Ctrl+C / Ctrl+X で新しいスロットが入った（世代が進んだ）
/// 場合は、そのスロットを触らずに残す。
pub(crate) fn should_clear_clipboard(
    start_generation: u64,
    current_generation: u64,
    cut: bool,
    fully_succeeded: bool,
) -> bool {
    cut && fully_succeeded && start_generation == current_generation
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strings::{
        STATUS_CANCEL_HINT, STATUS_SKIP_REASON_MISSING, STATUS_SKIP_REASON_SAME_DIRECTORY,
        STATUS_SKIP_REASON_SPECIAL, STATUS_TRANSFER_VERIFY_SUFFIX,
    };
    use crate::tests::f618_temp_dir;

    #[test]
    fn summarize_op_reports_files_dirs_and_skips() {
        let stats = OpStats {
            files: 3,
            dirs: 1,
            bytes: 42,
            skipped: vec![PathBuf::from("/tmp/skip")],
            created: vec![PathBuf::from("/tmp/dest")],
        };
        // BP02: five independent `contains` checks never fixed the " / "
        // separators, the part order or the ": dest" suffix. Pin the whole
        // message so a reordering or dropped delimiter fails the test.
        assert_eq!(
            summarize_op("コピー", &stats),
            "コピーしました（3 ファイル / 1 フォルダ / 1 件スキップ）: dest"
        );
    }

    #[test]
    fn transfer_log_level_reflects_outcome() {
        use tracing::Level;
        assert_eq!(transfer_log_level(&None, false), Level::INFO);
        assert_eq!(transfer_log_level(&None, true), Level::DEBUG);
        assert_eq!(
            transfer_log_level(&Some(OpError::Cancelled), false),
            Level::DEBUG
        );
        let failure = Some(OpError::InvalidTarget("理由".to_string()));
        assert_eq!(transfer_log_level(&failure, false), Level::ERROR);
        assert_eq!(transfer_log_level(&failure, true), Level::DEBUG);
    }

    #[test]
    fn transfer_skip_notice_preserves_drop_reasons() {
        // T02: paste / move / drop now share one wording template, so only the
        // reason label changes while the "N 件をスキップ" suffix stays common.
        assert_eq!(transfer_skip_notice(&[]), "");
        // Y02: 理由ラベルは strings.rs の定数経由で組み立てる。
        assert_eq!(
            transfer_skip_notice(&[(STATUS_SKIP_REASON_MISSING, 3)]),
            "（存在しない項目 3 件をスキップ）"
        );
        let notice = transfer_skip_notice(&[
            (STATUS_SKIP_REASON_MISSING, 2),
            (STATUS_SKIP_REASON_SPECIAL, 1),
        ]);
        assert_eq!(notice, "（存在しない項目 2 / 特殊ファイル 1 件をスキップ）");
        // Z03: 混在ケースで same_dir / same が消えないことを固定する。
        let three = transfer_skip_notice(&[
            (STATUS_SKIP_REASON_MISSING, 2),
            (STATUS_SKIP_REASON_SPECIAL, 1),
            (STATUS_SKIP_REASON_SAME_DIRECTORY, 3),
        ]);
        assert_eq!(
            three,
            "（存在しない項目 2 / 特殊ファイル 1 / 同じフォルダ 3 件をスキップ）"
        );
    }

    #[test]
    fn move_completion_clears_only_the_original_clipboard_slot() {
        assert!(should_clear_clipboard(7, 7, true, true));
        // Ctrl+C/X during the move installed a new slot (generation advanced).
        assert!(!should_clear_clipboard(7, 8, true, true));
        assert!(!should_clear_clipboard(7, 7, false, true));
        assert!(!should_clear_clipboard(7, 7, true, false));
        assert!(!should_clear_clipboard(7, 8, false, false));
        // BE05: 世代は wrapping_add で進むため u64::MAX → 0 の折り返しでも
        // 「開始時と同じなら消す / 進んだら残す」判定が維持されること。
        assert_eq!(u64::MAX.wrapping_add(1), 0);
        assert!(should_clear_clipboard(u64::MAX, u64::MAX, true, true));
        assert!(!should_clear_clipboard(
            u64::MAX,
            u64::MAX.wrapping_add(1),
            true,
            true
        ));
    }

    #[test]
    fn clipboard_is_cleared_only_when_every_source_is_confirmed_missing() {
        assert!(clipboard_all_sources_missing(2, 0, 0));
        // Unreadable sources stay transferable; a same-directory skip also
        // leaves a live source behind, so neither may discard the slot.
        assert!(!clipboard_all_sources_missing(2, 1, 0));
        assert!(!clipboard_all_sources_missing(2, 0, 1));
        assert!(!clipboard_all_sources_missing(0, 0, 0));
    }

    #[test]
    fn summarize_op_handles_empty_stats() {
        let message = summarize_op("移動", &OpStats::default());
        assert_eq!(message, "移動しました");
    }

    #[test]
    fn transfer_progress_status_shares_the_cancel_hint() {
        // U08: 転送進捗のキャンセル案内は STATUS_CANCEL_HINT を共有する。
        let status = transfer_progress_status("コピー", 1024, 2048);
        assert_eq!(status, "コピー中… 1.0 K / 2.0 K （Esc でキャンセル）");
        assert!(status.ends_with(STATUS_CANCEL_HINT), "{status}");
        assert_eq!(STATUS_CANCEL_HINT, "（Esc でキャンセル）");
    }

    #[test]
    fn transfer_progress_status_explains_the_verification_phase() {
        // BB07: reaching 100% means the byte copy finished; BA01 verification
        // follows without its own notification, so the label must say so.
        let status = transfer_progress_status("コピー", 2048, 2048);
        assert_eq!(
            status,
            format!("コピー中… 2.0 K / 2.0 K （コピー{STATUS_TRANSFER_VERIFY_SUFFIX}）{STATUS_CANCEL_HINT}")
        );
        assert!(status.contains(STATUS_TRANSFER_VERIFY_SUFFIX));
        assert!(status.ends_with(STATUS_CANCEL_HINT));
        // A total of zero (a pure rename / skipped item) is not "100% copied".
        let no_bytes = transfer_progress_status("移動", 0, 0);
        assert!(!no_bytes.contains(STATUS_TRANSFER_VERIFY_SUFFIX));
    }

    #[test]
    fn progress_pump_throttles_repeated_zero_samples() {
        // BB06: the first zero sample is the initial estimate and must show,
        // but later zeros are throttled just like non-zero byte counts.
        assert!(should_forward_progress(false, 0, 0, Duration::ZERO));
        assert!(!should_forward_progress(
            true,
            0,
            0,
            Duration::from_millis(10)
        ));
        assert!(should_forward_progress(true, 0, 0, PROGRESS_THROTTLE));
        // Real bytes are still throttled and never regress.
        assert!(!should_forward_progress(
            true,
            100,
            0,
            Duration::from_millis(10)
        ));
        assert!(should_forward_progress(true, 100, 0, PROGRESS_THROTTLE));
        assert!(!should_forward_progress(true, 100, 100, PROGRESS_THROTTLE));
        assert!(!should_forward_progress(true, 50, 100, PROGRESS_THROTTLE));
    }

    #[test]
    fn source_presence_only_treats_not_found_as_missing() {
        let missing: std::io::Result<std::fs::Metadata> =
            Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        let denied: std::io::Result<std::fs::Metadata> =
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        let other: std::io::Result<std::fs::Metadata> = Err(std::io::Error::other("broken"));
        assert_eq!(source_presence(&missing), SourcePresence::Missing);
        assert_eq!(source_presence(&denied), SourcePresence::Unreadable);
        assert_eq!(source_presence(&other), SourcePresence::Unreadable);

        let dir = f618_temp_dir("presence");
        assert_eq!(
            source_presence(&std::fs::metadata(&dir)),
            SourcePresence::Present
        );
        assert_eq!(
            classify_source_path(&dir.join("does-not-exist")),
            SourcePresence::Missing
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drop_destination_rejection_accepts_unreadable_paths() {
        let missing: std::io::Result<std::fs::Metadata> =
            Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        let denied: std::io::Result<std::fs::Metadata> =
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(reject_drop_destination(missing));
        assert!(!reject_drop_destination(denied));

        let dir = f618_temp_dir("drop-dest");
        let file = dir.join("file.txt");
        std::fs::write(&file, b"x").unwrap();
        assert!(!reject_drop_destination(std::fs::metadata(&dir)));
        assert!(reject_drop_destination(std::fs::metadata(&file)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn permission_denied_source_is_not_misclassified_as_missing() {
        use std::os::unix::fs::PermissionsExt;

        let dir = f618_temp_dir("eacces");
        let locked = dir.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        let hidden = locked.join("file.txt");
        std::fs::write(&hidden, b"x").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();

        let presence = classify_source_path(&hidden);
        let destination_rejected = reject_drop_destination(std::fs::metadata(&hidden));
        // Restore permissions before asserting so a failure does not leave an
        // undeletable temporary directory behind.
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();

        if presence == SourcePresence::Present {
            // A privileged test runner can stat through mode 000; the guard is
            // not observable there, so only verify the pure classification.
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        assert_eq!(presence, SourcePresence::Unreadable);
        assert!(
            !destination_rejected,
            "EACCES must not be reported as a missing drop destination"
        );
        assert!(!clipboard_all_sources_missing(0, 1, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn path_present_sees_broken_symlinks() {
        use super::path_present;

        let dir = f618_temp_dir("present");
        let missing = dir.join("missing");
        assert!(!missing.exists());
        assert!(!path_present(&missing));

        let file = dir.join("file.txt");
        std::fs::write(&file, b"x").unwrap();
        assert!(path_present(&file));

        let link = dir.join("broken-link");
        std::os::unix::fs::symlink(dir.join("no-such-target"), &link).unwrap();
        assert!(!link.exists(), "a dangling link fails Path::exists");
        assert!(
            path_present(&link),
            "the link entry itself still exists and must be undoable/revealable"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
