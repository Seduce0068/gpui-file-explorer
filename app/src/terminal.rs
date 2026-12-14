// SPDX-License-Identifier: AGPL-3.0-or-later
//! Terminal launch directory resolution, child-process construction, and
//! status message helpers extracted from `main.rs` (Issue #46).

use std::path::{Path, PathBuf};
use std::process::Command;

use gfe_core::model::{display_path, Entry};

use crate::strings::{
    STATUS_CANNOT_OPEN_SUFFIX, STATUS_OP_FAILED_SUFFIX, STATUS_TERMINAL_DISABLED_HINT,
    STATUS_TERMINAL_START_PREFIX,
};

/// Directory in which "open terminal here" starts the child process.
///
/// A selected directory is used as-is; a selected file uses its parent so the
/// shell opens where the file lives. `fallback` is the listing's current
/// directory when nothing is selected (or the path has no parent).
pub(crate) fn terminal_dir_for(path: &Path, is_dir: bool, fallback: &Path) -> PathBuf {
    if is_dir {
        return path.to_path_buf();
    }
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| fallback.to_path_buf())
}

/// Resolve the terminal working directory from the focused row, falling back
/// to the current directory when the listing is empty.
pub(crate) fn terminal_target_dir(entry: Option<&Entry>, cwd: &Path) -> PathBuf {
    match entry {
        Some(entry) => terminal_dir_for(&entry.path, entry.is_dir, cwd),
        None => cwd.to_path_buf(),
    }
}

/// Build the child process from an already-split argv. The target path never
/// enters the command line: it is passed only via `Command::current_dir`, so a
/// user-controlled path cannot be interpreted as a shell fragment (F6-50).
pub(crate) fn terminal_process(argv: &[String], dir: &Path) -> Option<Command> {
    let (program, args) = argv.split_first()?;
    let mut command = Command::new(program);
    command.args(args).current_dir(dir);
    Some(command)
}

/// Normalize the text typed in the terminal-command settings dialog: trim
/// surrounding whitespace, and map a blank command to `None` (the "disabled"
/// state persisted as an empty string). Pure so the rule is unit-testable
/// without constructing a GPUI input entity.
pub(crate) fn normalize_terminal_command(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Status shown when the configured terminal command is missing or unusable.
/// The reason / recovery hint lives in `strings.rs` so its wording is shared
/// with the colour-classification and wording tests (S07).
pub(crate) fn terminal_disabled_status() -> String {
    format!("ターミナルを{STATUS_CANNOT_OPEN_SUFFIX}{STATUS_TERMINAL_DISABLED_HINT}")
}

/// Status shown after a successful launch (command plus target directory).
pub(crate) fn terminal_started_status(argv: &[String], dir: &Path) -> String {
    format!(
        "ターミナルを起動しました: {}（{}）",
        argv.join(" "),
        display_path(dir)
    )
}

/// Status shown when the spawn itself failed, including the OS error so the
/// user can tell a missing emulator from a missing directory.
pub(crate) fn terminal_failed_status(error: &std::io::Error, dir: &Path) -> String {
    format!(
        "{STATUS_TERMINAL_START_PREFIX}{STATUS_OP_FAILED_SUFFIX}: {error}（{}）",
        display_path(dir)
    )
}
