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
