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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{status_color, C_RED};
    use crate::strings::STATUS_TERMINAL_START_PREFIX;
    use std::ffi::OsString;
    use std::path::PathBuf;

    #[test]
    fn terminal_target_dir_prefers_focused_row_then_cwd() {
        let cwd = PathBuf::from("/work/project");
        let base = Entry {
            name: OsString::from("item"),
            name_text: "item".to_string(),
            sort_key: "item".to_string(),
            path: PathBuf::from("/work/project/item"),
            is_dir: false,
            is_file: false,
            is_symlink: false,
            size: 0,
            modified: None,
        };
        assert_eq!(terminal_target_dir(None, &cwd), cwd);
        assert_eq!(
            terminal_target_dir(Some(&base), &cwd),
            PathBuf::from("/work/project")
        );
        let directory = Entry {
            is_dir: true,
            is_file: false,
            ..base
        };
        assert_eq!(
            terminal_target_dir(Some(&directory), &cwd),
            PathBuf::from("/work/project/item")
        );
    }

    #[test]
    fn terminal_process_passes_path_only_as_current_dir() {
        use std::ffi::OsStr;
        // A hostile-looking directory must never be spliced into argv.
        let dir = PathBuf::from("/work/project/x'; touch /tmp/pwned #");
        let argv = vec![
            "konsole".to_string(),
            "--title".to_string(),
            "build".to_string(),
        ];
        let command = terminal_process(&argv, &dir).expect("non-empty argv builds a Command");
        assert_eq!(command.get_program(), "konsole");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            vec![OsStr::new("--title"), OsStr::new("build")]
        );
        assert_eq!(command.get_current_dir(), Some(dir.as_path()));
        let args: String = command
            .get_args()
            .map(|arg| arg.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(!args.contains("touch"), "path leaked into argv: {args}");
        // Empty argv is rejected instead of panicking on argv[0].
        assert!(terminal_process(&[], &dir).is_none());
    }

    #[test]
    fn terminal_statuses_report_reason_and_target() {
        let argv = vec!["konsole".to_string(), "--title".to_string()];
        let dir = PathBuf::from("/work/project");
        let disabled = terminal_disabled_status();
        assert!(disabled.contains("未設定"), "{disabled}");
        assert!(disabled.contains("terminal_command"), "{disabled}");
        let started = terminal_started_status(&argv, &dir);
        assert!(started.contains("konsole --title"), "{started}");
        assert!(started.contains("/work/project"), "{started}");
        let error = std::io::Error::new(std::io::ErrorKind::NotFound, "no emulator");
        let failed = terminal_failed_status(&error, &dir);
        assert!(failed.contains("no emulator"), "{failed}");
        assert!(failed.contains("/work/project"), "{failed}");
        // R03: 文言は strings.rs の定数から組み立てられ、赤に分類される。
        assert_eq!(
            failed,
            format!(
                "{STATUS_TERMINAL_START_PREFIX}{STATUS_OP_FAILED_SUFFIX}: {error}（/work/project）"
            ),
            "{failed}"
        );
        assert_eq!(
            failed,
            format!("ターミナルを起動できません: {error}（/work/project）")
        );
        assert_eq!(status_color(&failed), C_RED, "{failed}");
    }

    #[test]
    fn normalize_terminal_command_trims_and_maps_blank_to_none() {
        assert_eq!(
            normalize_terminal_command("  konsole --title build  ").as_deref(),
            Some("konsole --title build")
        );
        assert_eq!(
            normalize_terminal_command("\t konsole \n").as_deref(),
            Some("konsole")
        );
        assert_eq!(normalize_terminal_command(""), None);
        assert_eq!(normalize_terminal_command("   \t\n "), None);
        // Non-ASCII commands survive trimming unchanged.
        assert_eq!(
            normalize_terminal_command("  端末 --x  ").as_deref(),
            Some("端末 --x")
        );
    }
}
