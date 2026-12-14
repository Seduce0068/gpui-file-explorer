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
