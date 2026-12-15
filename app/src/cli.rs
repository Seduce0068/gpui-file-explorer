// SPDX-License-Identifier: AGPL-3.0-or-later
//! CLI argument classification, help/version output, and tracing setup
//! extracted from `main.rs` (Issue #46).

use crate::settings::{Settings, TabSession};
use crate::strings::FUZZY_JUMP_LABEL;
use crate::tabs::Tabs;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tracing_subscriber::EnvFilter;

/// What the command line asks the process to do before starting GPUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CliAction {
    Run,
    Version,
    Help,
}

/// Pure CLI classification, kept separate from `std::env` and stdout for tests.
///
/// `--` terminates option parsing: only arguments before it can be flags, so a
/// file named `--help` passed after `--` is treated as a path, not a request to
/// print help.
pub(crate) fn classify_cli(args: &[String]) -> CliAction {
    let scan_end = args
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len());
    let scan = &args[..scan_end];
    if scan.iter().any(|arg| arg == "--version" || arg == "-V") {
        CliAction::Version
    } else if scan.iter().any(|arg| arg == "--help" || arg == "-h") {
        CliAction::Help
    } else {
        CliAction::Run
    }
}

/// Handle `--version` / `--help` before starting GPUI.
///
/// Returns `true` when the process should exit without opening a window.
pub(crate) fn handle_cli() -> bool {
    // args_os() avoids a panic on non-UTF-8 arguments (F6-06). Flag matching
    // is ASCII only, so lossy conversion is safe here; paths stay as OsString.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match classify_cli(&args) {
        CliAction::Version => {
            println!("gpui-file-explorer {}", env!("CARGO_PKG_VERSION"));
            true
        }
        CliAction::Help => {
            println!(
                "gpui-file-explorer {}\n\n\
                 使い方: gpui-file-explorer [オプション] [ディレクトリ]\n\n\
                 オプション:\n\
                   -V, --version   バージョンを表示して終了（ウィンドウは開きません）\n\
                   -h, --help      この使い方を表示して終了（ウィンドウは開きません）\n\
                   --              以降の引数をすべてパスとして扱う（`-` で始まる名前も可）\n\n\
                 引数なしの場合は前回のディレクトリ（無ければ $HOME）を開きます。\n\
                 主なキー: F2 名前変更 / Ctrl+C・Ctrl+X・Ctrl+V コピー・切り取り・貼り付け /\n\
                 Ctrl+P {} / F4 ターミナル / Alt+K キー設定 /\n\
                 Ctrl+H 隠しファイル / Ctrl+Shift+N 新規フォルダ / Alt+←→ 戻る・進む / Esc キャンセル\n\n\
                 ライセンス: AGPL-3.0-or-later\n\
                 ソース: https://github.com/Seduce0068/gpui-file-explorer",
                env!("CARGO_PKG_VERSION"),
                FUZZY_JUMP_LABEL
            );
            true
        }
        CliAction::Run => false,
    }
}

/// Resolve the initial directory from raw CLI args (pure, so `--` handling is
/// testable without touching `std::env`).
///
/// `--` is an end-of-options separator: the token itself is skipped and every
/// argument after it is a path, even one starting with `-` or equal to a flag.
/// Before the separator, leading-`-` arguments are ignored as flags.
pub(crate) fn startup_dir_from(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    let mut after_separator = false;
    args.into_iter().find_map(|arg| {
        if !after_separator {
            if arg.to_string_lossy() == "--" {
                after_separator = true;
                return None;
            }
            let path = PathBuf::from(&arg);
            if path.as_os_str().to_string_lossy().starts_with('-') {
                return None;
            }
            Some(path)
        } else {
            Some(PathBuf::from(arg))
        }
    })
}

/// First path argument, treated as the initial directory.
pub(crate) fn startup_dir() -> Option<PathBuf> {
    // Keep raw bytes: a path may contain non-UTF-8 bytes on Unix (F6-06).
    // Flag matching is ASCII only, so lossy conversion is safe here.
    startup_dir_from(std::env::args_os().skip(1))
}

/// Canonicalize a CLI-supplied directory and detect paths that cannot be used.
///
/// Returns the canonical path on success, or the original argument on failure
/// (missing path, regular file, unreadable path). Callers use the error variant
/// to emit a diagnostic instead of silently falling back to saved tabs/home.
pub(crate) fn validate_cli_dir(path: PathBuf) -> Result<PathBuf, PathBuf> {
    let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    if canonical.is_dir() {
        Ok(canonical)
    } else {
        Err(path)
    }
}

/// Restore the persisted tab set and choose the directory to open first.
///
/// Kept separate from `Explorer::new` so the precedence (saved tabs → CLI
/// argument → last directory → home → `/`) can be tested headlessly. The
/// existence checks are intentionally done by the caller before this point
/// for the CLI path (see `Explorer::new`), while persisted paths are filtered
/// here.
pub(crate) fn restore_session(
    saved: &[PathBuf],
    active: usize,
    last_dir: Option<&std::path::Path>,
    cli_dir: Option<PathBuf>,
    home: Option<PathBuf>,
) -> (Vec<PathBuf>, PathBuf, usize) {
    let cli_dir = cli_dir
        .map(|path| std::fs::canonicalize(&path).unwrap_or(path))
        .filter(|path| path.is_dir());

    // Capture the saved active tab's *path* as a fallback for an out-of-range
    // index. Missing-directory tabs are kept in `tabs`, so the saved numeric
    // index stays stable and is preferred when it still points into the list
    // (finding 1); the path only helps when the index genuinely went stale.
    let active_path = saved.get(active).cloned();

    // Keep every saved tab, including directories that are temporarily
    // unmounted (finding 4). Dropping them here lets `persist_tabs` write the
    // shrunken list and lose them permanently. Activating such a tab goes
    // through the existing `reload()` path, which surfaces the read error, and
    // the tab becomes usable again once its directory is mounted back. This is
    // the smaller of the two safe options: retaining the tabs only in settings
    // while hiding them from the tab bar would need extra merge logic in
    // `persist_tabs` to survive later tab switches.
    let mut tabs = saved.to_vec();

    // Prefer the saved numeric index: tabs are no longer dropped when their
    // directory is temporarily missing, so `active` remains stable even with
    // duplicate cwds (`position()` would always pick the first tab). Fall back
    // to the path only when the index is out of range (finding 1).
    let resolve_active = |list: &[PathBuf]| -> usize {
        if active < list.len() {
            return active;
        }
        active_path
            .as_ref()
            .and_then(|path| list.iter().position(|candidate| candidate == path))
            .unwrap_or_else(|| active.min(list.len().saturating_sub(1)))
    };

    // An explicit CLI argument (`.desktop %f`, shell invocation) must win over
    // persisted tabs; otherwise passing a folder to the app silently opens a
    // different location (third cross-review F6-12).
    if let Some(cli) = cli_dir {
        let position = tabs.iter().position(|path| path == &cli);
        let index = match position {
            Some(index) => index,
            None => {
                tabs.push(cli.clone());
                tabs.len() - 1
            }
        };
        return (tabs, cli, index);
    }
    if !tabs.is_empty() {
        let index = resolve_active(&tabs);
        let start = tabs[index].clone();
        return (tabs, start, index);
    }
    let start = last_dir
        .filter(|path| path.is_dir())
        .map(PathBuf::from)
        .or(home)
        .unwrap_or_else(|| PathBuf::from("/"));
    (tabs, start, 0)
}

/// Restore tabs **with their back/forward history** from the primary window's
/// session. `restore_session` still decides which directories open (CLI > saved
/// tabs > last dir > home); this only reattaches the per-tab history that used
/// to be lost on restart. Tabs with no matching session get a fresh history.
pub(crate) fn restore_tab_sessions(
    settings: &Settings,
    saved_tabs: &[PathBuf],
    active: usize,
    fallback: &Path,
) -> Tabs {
    let sessions: &[TabSession] = settings
        .primary_window()
        .map(|window| window.tabs.as_slice())
        .unwrap_or(&[]);

    // Match on the persisted cwd string, not a canonicalized path: distinct
    // symlink tabs legitimately normalize to the same target but own separate
    // histories (finding 2). A per-path queue lets duplicate-cwd tabs consume
    // their sessions in order instead of every tab receiving the first match.
    let mut by_path: std::collections::HashMap<
        &std::path::Path,
        std::collections::VecDeque<&TabSession>,
    > = std::collections::HashMap::new();
    for session in sessions {
        by_path
            .entry(session.cwd.as_path())
            .or_default()
            .push_back(session);
    }

    let mut tabs = Tabs::from_paths(saved_tabs.to_vec(), active)
        .unwrap_or_else(|| Tabs::new(fallback.to_path_buf()));
    for index in 0..tabs.len() {
        let cwd = tabs.tabs()[index].cwd.clone();
        let history = by_path
            .get_mut(cwd.as_path())
            .and_then(|queue| queue.pop_front())
            .map(TabSession::to_history)
            .unwrap_or_default();
        // `Tabs` can set a history only on the active tab: visit each index
        // in turn, then restore the index chosen by `restore_session`.
        tabs.activate(index);
        tabs.sync(cwd, history);
    }
    tabs.activate(active.min(tabs.len() - 1));
    tabs
}

/// Install a compact structured-log subscriber. `RUST_LOG` selects the level
/// (defaults to `info`); failures are ignored so logging never blocks startup.
pub(crate) fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Normalize Windows verbatim paths (`\\?\C:\...`) for cross-platform
    /// comparisons in tests. No-op on Unix.
    fn canonical_for_compare(path: &std::path::Path) -> std::path::PathBuf {
        let text = path.to_string_lossy();
        let stripped = text.strip_prefix(r"\\?\").unwrap_or(&text);
        std::path::PathBuf::from(stripped)
    }

    #[test]
    fn cli_classification_prefers_version_then_help() {
        let args = |values: &[&str]| values.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(classify_cli(&args(&[])), CliAction::Run);
        assert_eq!(classify_cli(&args(&["/tmp/dir"])), CliAction::Run);
        assert_eq!(classify_cli(&args(&["-h"])), CliAction::Help);
        assert_eq!(classify_cli(&args(&["--help"])), CliAction::Help);
        assert_eq!(classify_cli(&args(&["-V"])), CliAction::Version);
        assert_eq!(classify_cli(&args(&["--version"])), CliAction::Version);
        assert_eq!(
            classify_cli(&args(&["--help", "--version"])),
            CliAction::Version
        );
    }

    #[test]
    fn cli_double_dash_terminates_option_scanning() {
        let args = |values: &[&str]| values.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let os_args = |values: &[&str]| values.iter().map(OsString::from).collect::<Vec<_>>();

        // Anything after `--` is a path, never a flag: `-- --help` is Run.
        assert_eq!(classify_cli(&args(&["--", "--help"])), CliAction::Run);
        assert_eq!(classify_cli(&args(&["--", "--version"])), CliAction::Run);
        assert_eq!(classify_cli(&args(&["--", "-h", "-V"])), CliAction::Run);
        // Flags before `--` still classify normally (precedence unchanged).
        assert_eq!(classify_cli(&args(&["--help", "--"])), CliAction::Help);
        assert_eq!(
            classify_cli(&args(&["--version", "--"])),
            CliAction::Version
        );

        // `--` itself is skipped and a following `-dir` is accepted as a path.
        assert_eq!(
            startup_dir_from(os_args(&["--", "-dir"])),
            Some(PathBuf::from("-dir"))
        );
        // A flag-like token after `--` is a path too.
        assert_eq!(
            startup_dir_from(os_args(&["--", "--help"])),
            Some(PathBuf::from("--help"))
        );
        // Before `--`, a leading `-` argument is still ignored as a flag.
        assert_eq!(
            startup_dir_from(os_args(&["--flag", "normal-dir"])),
            Some(PathBuf::from("normal-dir"))
        );
        // With no `--`, the first non-flag argument still wins.
        assert_eq!(
            startup_dir_from(os_args(&["-h", "/tmp/dir"])),
            Some(PathBuf::from("/tmp/dir"))
        );
        assert_eq!(startup_dir_from(os_args(&["-h", "-V"])), None);
    }

    #[test]
    fn invalid_cli_dir_is_reported_instead_of_silently_ignored() {
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-cli-dir-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a-file.txt");
        std::fs::write(&file, b"x").unwrap();
        let missing = dir.join("missing");

        // A real directory is accepted; a file and a missing path are rejected
        // with the original argument so the caller can print it in a warning.
        assert!(validate_cli_dir(dir.clone()).is_ok());
        assert_eq!(validate_cli_dir(file.clone()), Err(file));
        assert_eq!(validate_cli_dir(missing.clone()), Err(missing));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_session_prefers_saved_tabs_then_cli_then_last_then_home() {
        use super::restore_session;
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-session-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let saved = vec![dir.join("gone"), dir.clone()];
        let (tabs, start, index) = restore_session(&saved, 99, None, None, None);
        assert_eq!(
            tabs, saved,
            "temporarily missing tabs are kept so persist_tabs cannot drop them (finding 4)"
        );
        assert_eq!(
            start, dir,
            "out-of-range active index is clamped to the last tab"
        );
        assert_eq!(index, 1);

        let (_, start, _) = restore_session(&[], 0, None, Some(dir.clone()), None);
        // On Windows canonicalize() adds a `\\?\` verbatim prefix; compare via
        // file_name-based identity rather than raw path bytes.
        assert_eq!(
            canonical_for_compare(&start),
            canonical_for_compare(&dir),
            "CLI argument wins when no tabs are saved"
        );

        // F6-12: an explicit CLI argument must beat persisted tabs.
        let cli = dir.join("cli-target");
        std::fs::create_dir_all(&cli).unwrap();
        let (tabs, start, index) =
            restore_session(std::slice::from_ref(&dir), 0, None, Some(cli.clone()), None);
        assert_eq!(canonical_for_compare(&start), canonical_for_compare(&cli));
        assert_eq!(index, tabs.len() - 1, "CLI tab must be active");
        assert!(tabs
            .iter()
            .any(|p| canonical_for_compare(p) == canonical_for_compare(&cli)));

        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let (_, start, _) = restore_session(&[], 0, Some(&home), None, Some(dir.clone()));
        assert_eq!(start, home, "last_dir wins over home");

        let (_, start, _) = restore_session(&[], 0, None, None, Some(dir.clone()));
        assert_eq!(start, dir, "home is the final fallback");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_session_resolves_active_by_path_when_earlier_tab_vanishes() {
        use super::restore_session;
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-active-path-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let missing = dir.join("A-missing");
        let b = dir.join("B");
        let c = dir.join("C");
        std::fs::create_dir_all(&b).unwrap();
        std::fs::create_dir_all(&c).unwrap();

        // saved = [A(missing), B, C], active = 1 (B). A numeric clamp applied
        // after A vanished would open C (index 1 of the shrunken list); the
        // path-based resolution must keep B active instead (finding 1).
        let saved = vec![missing, b.clone(), c];
        let (tabs, start, index) = restore_session(&saved, 1, None, None, None);
        assert_eq!(tabs, saved, "all saved tabs are retained (finding 4)");
        assert_eq!(index, 1, "active index must still point at B");
        assert_eq!(start, b, "B must be the tab opened after restore");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_tab_sessions_reattaches_history_and_keeps_active_index() {
        use super::restore_tab_sessions;
        use crate::settings::{Settings, TabSession};

        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-tab-session-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut settings = Settings::default();
        settings.primary_window_mut().tabs = vec![
            TabSession {
                cwd: dir.clone(),
                back: vec![PathBuf::from("/alpha-parent")],
                forward: vec![],
            },
            TabSession {
                cwd: PathBuf::from("/beta"),
                back: vec![PathBuf::from("/beta-parent")],
                forward: vec![],
            },
        ];
        let saved_tabs = vec![dir.clone(), PathBuf::from("/beta")];
        let tabs = restore_tab_sessions(&settings, &saved_tabs, 1, &dir);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1, "saved active tab must be restored");
        let mut first = tabs.tabs()[0].history.clone();
        assert_eq!(
            first.go_back(PathBuf::from("/probe")),
            Some(PathBuf::from("/alpha-parent")),
            "per-tab back history must survive restart"
        );
        let mut second = tabs.tabs()[1].history.clone();
        assert_eq!(
            second.go_back(PathBuf::from("/probe")),
            Some(PathBuf::from("/beta-parent"))
        );

        // A tab added by a CLI argument has no saved history and stays empty.
        let tabs = restore_tab_sessions(
            &settings,
            &[dir.clone(), PathBuf::from("/cli-only")],
            1,
            &dir,
        );
        assert!(!tabs.tabs()[1].history.can_go_back());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_tab_sessions_keeps_distinct_histories_for_duplicate_cwd() {
        use super::restore_tab_sessions;
        use crate::settings::{Settings, TabSession};

        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-dup-cwd-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // Two tabs share the exact same cwd but own different histories. A
        // single `find()` would hand both tabs session[0]'s history; matching
        // by the saved cwd string through a per-path queue fixes that
        // (finding 2). The queue also preserves order for duplicate paths.
        let mut settings = Settings::default();
        settings.primary_window_mut().tabs = vec![
            TabSession {
                cwd: dir.clone(),
                back: vec![PathBuf::from("/first-parent")],
                forward: vec![PathBuf::from("/first-forward")],
            },
            TabSession {
                cwd: dir.clone(),
                back: vec![PathBuf::from("/second-parent")],
                forward: vec![PathBuf::from("/second-forward")],
            },
        ];
        let saved_tabs = vec![dir.clone(), dir.clone()];
        let tabs = restore_tab_sessions(&settings, &saved_tabs, 1, &dir);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);

        // `go_back` pushes `current` onto the forward stack, so assert the
        // forward entry on a fresh clone of the restored history.
        let mut first = tabs.tabs()[0].history.clone();
        assert_eq!(
            first.go_back(PathBuf::from("/probe")),
            Some(PathBuf::from("/first-parent"))
        );
        let mut first_forward = tabs.tabs()[0].history.clone();
        assert_eq!(
            first_forward.go_forward(PathBuf::from("/probe")),
            Some(PathBuf::from("/first-forward"))
        );
        let mut second = tabs.tabs()[1].history.clone();
        assert_eq!(
            second.go_back(PathBuf::from("/probe")),
            Some(PathBuf::from("/second-parent"))
        );
        let mut second_forward = tabs.tabs()[1].history.clone();
        assert_eq!(
            second_forward.go_forward(PathBuf::from("/probe")),
            Some(PathBuf::from("/second-forward"))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_session_keeps_numeric_active_with_duplicate_cwd_and_history() {
        use super::{restore_session, restore_tab_sessions};
        use crate::settings::{Settings, TabSession};

        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-active-dup-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let a = dir.join("a");
        std::fs::create_dir_all(&a).unwrap();

        // Both saved tabs have the same cwd but distinct histories; the saved
        // active tab is the *second* one. A path-based `position()` resolves to
        // the first tab and would silently activate the wrong history.
        let mut settings = Settings::default();
        settings.primary_window_mut().tabs = vec![
            TabSession {
                cwd: a.clone(),
                back: vec![PathBuf::from("/first-parent")],
                forward: vec![PathBuf::from("/first-forward")],
            },
            TabSession {
                cwd: a.clone(),
                back: vec![PathBuf::from("/second-parent")],
                forward: vec![PathBuf::from("/second-forward")],
            },
        ];
        let saved_tabs = vec![a.clone(), a.clone()];

        let (tabs, start, active) = restore_session(&saved_tabs, 1, None, None, None);
        assert_eq!(tabs, saved_tabs, "duplicate-cwd tabs are preserved");
        assert_eq!(start, a);
        assert_eq!(active, 1, "numeric active index must win over first match");

        let tabs = restore_tab_sessions(&settings, &tabs, active, &start);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active_index(), 1);
        let mut active_history = tabs.tabs()[tabs.active_index()].history.clone();
        assert_eq!(
            active_history.go_back(PathBuf::from("/probe")),
            Some(PathBuf::from("/second-parent")),
            "the restored active tab must own the second tab's history"
        );
        let mut active_forward = tabs.tabs()[tabs.active_index()].history.clone();
        assert_eq!(
            active_forward.go_forward(PathBuf::from("/probe")),
            Some(PathBuf::from("/second-forward"))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
