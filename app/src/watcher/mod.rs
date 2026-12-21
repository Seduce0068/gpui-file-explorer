// SPDX-License-Identifier: AGPL-3.0-or-later
//! Directory watching: `notify` + `notify-debouncer-full` on a background
//! thread, watching the current directory and its parent non-recursively.
//!
//! The debouncer callback runs on its own thread, so it may only signal a
//! channel; the UI entity is updated by a GPUI foreground task (`Explorer`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use notify_debouncer_full::notify::event::{EventKind, ModifyKind, RenameMode};
use notify_debouncer_full::notify::{
    Config, Error, ErrorKind as NotifyErrorKind, EventHandler, RecommendedWatcher, RecursiveMode,
    Result as NotifyResult, Watcher, WatcherKind,
};
use notify_debouncer_full::{new_debouncer_opt, DebounceEventResult, Debouncer, RecommendedCache};
use tracing::error;

type FileEventWatcher = Debouncer<SafeWatcher, RecommendedCache>;

/// Normalized filesystem event, independent of `notify`'s event types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsEvent {
    Created(Vec<PathBuf>),
    Removed(Vec<PathBuf>),
    Modified(Vec<PathBuf>),
    Renamed {
        from: Option<PathBuf>,
        to: Option<PathBuf>,
    },
    Rescan,
}

/// Collect every path reported as removed in a batch of events. Used by the
/// search view to drop vanished results without a full re-search.
pub fn removed_paths(events: &[FsEvent]) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    for event in events {
        if let FsEvent::Removed(paths) = event {
            removed.extend(paths.iter().cloned());
        }
    }
    removed
}

/// Convert a debouncer result into UI-facing events. Errors and unknown kinds
/// become `Rescan` so the caller can safely fall back to a full reload.
pub fn normalize_events(result: &DebounceEventResult) -> Vec<FsEvent> {
    let Ok(events) = result else {
        return vec![FsEvent::Rescan];
    };
    let mut out = Vec::new();
    for debounced in events {
        let event = &debounced.event;
        let paths: Vec<PathBuf> = event
            .paths
            .iter()
            .filter(|path| !path.as_os_str().is_empty())
            .cloned()
            .collect();
        match event.kind {
            EventKind::Create(_) if !paths.is_empty() => out.push(FsEvent::Created(paths)),
            EventKind::Remove(_) if !paths.is_empty() => out.push(FsEvent::Removed(paths)),
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
                // The debouncer may coalesce several rename pairs into one
                // event. Pair every two paths instead of silently dropping
                // `paths[2..]`; an odd trailing path cannot form a pair, so it
                // falls back to a full reload rather than being lost.
                if paths.is_empty() {
                    out.push(FsEvent::Rescan);
                }
                for pair in paths.chunks(2) {
                    if pair.len() == 2 {
                        out.push(FsEvent::Renamed {
                            from: Some(pair[0].clone()),
                            to: Some(pair[1].clone()),
                        });
                    } else {
                        out.push(FsEvent::Rescan);
                    }
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                // A lone source path is still a useful `Renamed { from, to: None }`.
                // A batch of unpaired sources cannot be matched to destinations,
                // so emit exactly one Rescan instead of dropping paths[1..] or
                // spamming one reload per path (AZ03).
                if paths.len() == 1 {
                    out.push(FsEvent::Renamed {
                        from: paths.first().cloned(),
                        to: None,
                    });
                } else {
                    out.push(FsEvent::Rescan);
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
                if paths.len() == 1 {
                    out.push(FsEvent::Renamed {
                        from: None,
                        to: paths.first().cloned(),
                    });
                } else {
                    out.push(FsEvent::Rescan);
                }
            }
            EventKind::Modify(ModifyKind::Name(_)) => out.push(FsEvent::Rescan),
            EventKind::Modify(_) if !paths.is_empty() => out.push(FsEvent::Modified(paths)),
            EventKind::Access(_) => {}
            _ => out.push(FsEvent::Rescan),
        }
    }
    out
}

/// Debounce window for change events.
pub const DEBOUNCE: Duration = Duration::from_millis(400);

/// Maximum retry attempts for a failed `unwatch` before dropping it.
pub(crate) const MAX_UNWATCH_RETRIES: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingUnwatch {
    path: PathBuf,
    attempts: u8,
}

fn is_permanent_unwatch_error(error: &Error) -> bool {
    match &error.kind {
        NotifyErrorKind::PathNotFound | NotifyErrorKind::WatchNotFound => true,
        NotifyErrorKind::Io(io) => io.kind() == std::io::ErrorKind::NotFound,
        _ => false,
    }
}

fn should_retain_pending_unwatch(error: &Error, attempts: u8) -> bool {
    !is_permanent_unwatch_error(error) && attempts < MAX_UNWATCH_RETRIES
}

/// Fail-soft adapter around the platform watcher.
///
/// `new_debouncer_opt` spawns its worker thread *before* calling `T::new(...)?`.
/// When the OS watcher fails to initialize (ENOSPC / EMFILE / permission), that
/// `?` returns early and the orphaned thread loops forever on a stop flag no
/// surviving guard can set (upstream notify-debouncer-full 0.7.0 bug). Returning
/// `Ok` even on failure keeps the debouncer guard alive, so the existing `Drop`
/// stops the thread normally.
struct SafeWatcher {
    inner: Option<RecommendedWatcher>,
    init_error: Option<String>,
}

impl SafeWatcher {
    /// Rebuild a `notify::Error` from the stored cause. `notify::Error` is not
    /// `Clone`, so the failure message is kept as a `String`.
    fn init_failure(&self) -> Error {
        Error::generic(
            self.init_error
                .as_deref()
                .unwrap_or("OS watcher initialization failed"),
        )
    }
}

impl Watcher for SafeWatcher {
    fn new<F: EventHandler>(handler: F, config: Config) -> NotifyResult<Self> {
        match RecommendedWatcher::new(handler, config) {
            Ok(inner) => Ok(Self {
                inner: Some(inner),
                init_error: None,
            }),
            Err(error) => {
                let reason = error.to_string();
                error!(%reason, "OS watcher initialization failed inside debouncer");
                // Never propagate the error: the debouncer thread already exists
                // at this point, and returning `Err` would leak it forever.
                Ok(Self {
                    inner: None,
                    init_error: Some(reason),
                })
            }
        }
    }

    fn watch(&mut self, path: &Path, recursive_mode: RecursiveMode) -> NotifyResult<()> {
        match &mut self.inner {
            Some(inner) => inner.watch(path, recursive_mode),
            None => Err(self.init_failure()),
        }
    }

    fn unwatch(&mut self, path: &Path) -> NotifyResult<()> {
        match &mut self.inner {
            Some(inner) => inner.unwatch(path),
            None => Err(self.init_failure()),
        }
    }

    fn configure(&mut self, option: Config) -> NotifyResult<bool> {
        match &mut self.inner {
            Some(inner) => inner.configure(option),
            None => Err(self.init_failure()),
        }
    }

    fn kind() -> WatcherKind {
        RecommendedWatcher::kind()
    }
}

/// Owns the OS watcher for the directories currently displayed.
pub struct DirWatcher {
    debouncer: Option<FileEventWatcher>,
    watched: Vec<PathBuf>,
    /// Paths whose `unwatch` failed during the previous replacement. Without
    /// retaining them, the OS-level watch stays alive and keeps firing events
    /// while the manager has already forgotten the path (AU18).
    pending_unwatch: Vec<PendingUnwatch>,
    last_error: Option<String>,
}

impl DirWatcher {
    /// Format the user-visible reason for a failed watcher initialization.
    ///
    /// Pure and shared by both failure branches in [`Self::new`]; the status
    /// bar maps `last_error` to `STATUS_WATCH_INIT_FAILED` and shows the reason.
    fn init_failure_reason(error: impl std::fmt::Display) -> String {
        format!("ファイル監視を初期化できませんでした: {error}")
    }

    /// Build the state left behind by a failed initialization.
    ///
    /// Kept as a small constructor so the contract the UI depends on
    /// (`is_supported() == false` with an actionable `last_error`) is testable
    /// without forcing a kernel-level watcher failure (ENOSPC / EMFILE / EACCES).
    fn init_failed(reason: String) -> Self {
        Self {
            debouncer: None,
            watched: Vec::new(),
            pending_unwatch: Vec::new(),
            last_error: Some(reason),
        }
    }

    /// Create the debounced watcher. `on_change` is called (from the watcher
    /// thread) with normalized events after every debounced batch.
    pub fn new(on_change: impl Fn(Vec<FsEvent>) + Send + 'static) -> Self {
        // The debouncer spawns its worker thread before constructing the OS
        // watcher. Fail here, while no thread exists yet, for the common case
        // of an unavailable watcher; `SafeWatcher` covers the TOCTOU remainder.
        if let Err(error) = RecommendedWatcher::new(|_| {}, Config::default()) {
            let reason = Self::init_failure_reason(&error);
            error!(%reason, "watcher initialization failed");
            return Self::init_failed(reason);
        }

        match new_debouncer_opt::<_, SafeWatcher, _>(
            DEBOUNCE,
            None,
            move |result: DebounceEventResult| {
                on_change(normalize_events(&result));
            },
            RecommendedCache::new(),
            Config::default(),
        ) {
            Ok(debouncer) => Self {
                debouncer: Some(debouncer),
                watched: Vec::new(),
                pending_unwatch: Vec::new(),
                last_error: None,
            },
            Err(error) => {
                // Preserve the underlying cause (ENOSPC / EMFILE / permission)
                // instead of a fixed string so the status bar is actionable
                // (second cross-review H-5).
                let reason = Self::init_failure_reason(&error);
                error!(%reason, "watcher initialization failed");
                Self::init_failed(reason)
            }
        }
    }

    pub fn is_supported(&self) -> bool {
        self.debouncer.is_some()
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Watched root paths (for the status bar / debugging).
    pub fn watched_paths(&self) -> &[PathBuf] {
        &self.watched
    }

    /// Forget the tracked watches after the OS dropped them behind our back.
    ///
    /// A `Removed` event for a watched root can mean the kernel watch itself
    /// vanished (directory deleted / unmounted) while `watched` still lists
    /// the path; the next `watch()` would then short-circuit and never re-arm
    /// it. Clearing both sets forces a full re-registration (AZ02).
    pub fn invalidate(&mut self) {
        self.watched.clear();
        self.pending_unwatch.clear();
    }

    /// Replace the watched set. Non-recursive watches of the listed
    /// directories; unwatchable paths are skipped (permissions, vanished dirs).
    pub fn watch(&mut self, dirs: &[PathBuf]) {
        // Retry when a previous attempt failed (permission denied, directory
        // temporarily missing, ...): a plain "already watched" check would make
        // that state sticky for the lifetime of the app.
        if self.watched == dirs && self.last_error.is_none() && self.pending_unwatch.is_empty() {
            return;
        }
        let Some(debouncer) = &mut self.debouncer else {
            return;
        };
        let mut errors = Vec::new();
        // Failed unwatches must be retried on the next replacement: dropping
        // them here leaves a live OS watch the manager no longer knows about,
        // whose events can trigger spurious reloads (AU18). `pending_unwatch`
        // keeps transient failures with an attempt count, while permanent
        // not-found errors and the retry cap stop unbounded churn.
        let mut to_unwatch: Vec<(PathBuf, Option<u8>)> = Vec::new();
        for path in std::mem::take(&mut self.watched) {
            to_unwatch.push((path, None));
        }
        for pending in std::mem::take(&mut self.pending_unwatch) {
            if !to_unwatch.iter().any(|(other, _)| other == &pending.path) {
                to_unwatch.push((pending.path, Some(pending.attempts)));
            }
        }
        let mut pending = Vec::new();
        for (old, prior_attempts) in to_unwatch {
            if let Err(err) = debouncer.unwatch(&old) {
                let attempts = prior_attempts.unwrap_or(0).saturating_add(1);
                if should_retain_pending_unwatch(&err, attempts) {
                    pending.push(PendingUnwatch {
                        path: old.clone(),
                        attempts,
                    });
                }
                if prior_attempts.is_none() {
                    // A stale watch may still fire; report it instead of
                    // silently dropping the failure (cross-review Low finding).
                    errors.push(format!("{} の監視解除に失敗: {err}", old.display()));
                }
            }
        }
        for dir in dirs {
            match debouncer.watch(dir, RecursiveMode::NonRecursive) {
                Ok(()) => {
                    // Re-watching a pending path means its watch is healthy
                    // again and tracked in `watched`; no retry is needed.
                    pending.retain(|entry| entry.path.as_path() != dir.as_path());
                    self.watched.push(dir.clone());
                }
                Err(err) => errors.push(format!("{}: {err}", dir.display())),
            }
        }
        self.pending_unwatch = pending;
        self.last_error = if errors.is_empty() {
            None
        } else {
            Some(errors.join(", "))
        };
    }
}

impl Drop for DirWatcher {
    fn drop(&mut self) {
        // Dropping the debouncer sets its stop flag (notify-debouncer-full
        // `impl Drop`) and the watcher thread exits on its own; `stop(self)`
        // cannot be used from `&mut self` here without consuming the field.
    }
}

#[cfg(test)]
mod tests;
