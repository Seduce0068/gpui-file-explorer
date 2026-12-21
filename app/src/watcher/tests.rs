// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests for `crate::watcher`.

// Explicit imports only: `use gpui_kit::*` in the crate root would shadow
// the built-in `#[test]` attribute.
use super::{normalize_events, DirWatcher, FsEvent};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

fn scratch(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("gpui-fe-watch-{tag}-{}", std::process::id()))
}

#[test]
fn watcher_reports_file_creation() {
    let dir = scratch("create");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let (tx, rx) = mpsc::channel::<Vec<FsEvent>>();
    let mut watcher = DirWatcher::new(move |events| {
        let _ = tx.send(events);
    });
    if !watcher.is_supported() {
        // No OS watcher on this host: creation events cannot be observed.
        // Match the other watcher tests and skip instead of failing on CI
        // hosts where inotify is unavailable or exhausted.
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    watcher.watch(std::slice::from_ref(&dir));
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&dir));

    fs::write(dir.join("hello.txt"), b"hi").unwrap();
    let events = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("watcher should report the new file");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, FsEvent::Created(_))),
        "creation should be normalized to FsEvent::Created: {events:?}"
    );

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn watcher_errors_become_rescan() {
    assert_eq!(normalize_events(&Err(vec![])), vec![FsEvent::Rescan]);
}

#[test]
fn failed_init_is_unsupported_and_keeps_the_reason() {
    // Both `DirWatcher::new` failure branches use these two helpers, so the
    // UI-visible failure contract can be verified without provoking a real
    // ENOSPC / EMFILE / permission failure from the OS watcher.
    let reason = DirWatcher::init_failure_reason("injected ENOSPC");
    assert_eq!(
        reason,
        "ファイル監視を初期化できませんでした: injected ENOSPC"
    );

    let mut watcher = DirWatcher::init_failed(reason.clone());
    assert!(!watcher.is_supported());
    assert_eq!(watcher.last_error(), Some(reason.as_str()));
    assert!(watcher.watched_paths().is_empty());

    // A failed watcher ignores watch requests and does not silently clear
    // the error that STATUS_WATCH_INIT_FAILED depends on.
    watcher.watch(&[PathBuf::from("unused")]);
    assert!(!watcher.is_supported());
    assert_eq!(watcher.last_error(), Some(reason.as_str()));
    assert!(watcher.watched_paths().is_empty());
}

#[test]
fn safe_watcher_without_inner_reports_init_failure() {
    use notify_debouncer_full::notify::{RecursiveMode, Watcher};

    use super::SafeWatcher;

    let dir = scratch("safe-watcher");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // Simulate the debouncer having kept its thread alive while the real OS
    // watcher failed, without needing to force an actual kernel failure.
    let mut watcher = SafeWatcher {
        inner: None,
        init_error: Some("injected init failure".to_string()),
    };

    let err = watcher
        .watch(&dir, RecursiveMode::NonRecursive)
        .expect_err("fail-soft watcher must report the stored init error");
    assert!(
        err.to_string().contains("injected init failure"),
        "stored cause should be preserved: {err}"
    );
    assert!(watcher.unwatch(&dir).is_err());
    assert!(watcher.configure(Default::default()).is_err());

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn safe_watcher_without_init_error_uses_default_message() {
    use notify_debouncer_full::notify::{RecursiveMode, Watcher};

    use super::SafeWatcher;

    let dir = scratch("safe-watcher-default");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // `new` always stores a cause on failure, so a missing reason is only
    // reachable by direct construction; `init_failure` must still fall back
    // to a meaningful message on every delegating method.
    let mut watcher = SafeWatcher {
        inner: None,
        init_error: None,
    };

    let err = watcher
        .watch(&dir, RecursiveMode::NonRecursive)
        .expect_err("watch must fail without an inner watcher");
    assert!(
        err.to_string().contains("OS watcher initialization failed"),
        "default init failure message missing: {err}"
    );

    let err = watcher
        .unwatch(&dir)
        .expect_err("unwatch must fail without an inner watcher");
    assert!(
        err.to_string().contains("OS watcher initialization failed"),
        "default init failure message missing: {err}"
    );

    let err = watcher
        .configure(Default::default())
        .expect_err("configure must fail without an inner watcher");
    assert!(
        err.to_string().contains("OS watcher initialization failed"),
        "default init failure message missing: {err}"
    );

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn rename_both_with_single_path_falls_back_to_rescan() {
    use notify_debouncer_full::notify::event::{Event, EventKind, ModifyKind, RenameMode};
    use notify_debouncer_full::DebouncedEvent;
    use std::time::Instant;

    // `RenameMode::Both` needs two paths (from + to). With only one usable
    // path no rename pair can be formed, so the safe full-reload signal wins.
    let debounced = DebouncedEvent {
        event: Event {
            kind: EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            paths: vec![PathBuf::from("/tmp/only-one.txt")],
            attrs: Default::default(),
        },
        time: Instant::now(),
    };
    assert_eq!(
        normalize_events(&Ok(vec![debounced])),
        vec![FsEvent::Rescan]
    );
}

#[test]
fn rename_both_with_multiple_pairs_keeps_every_path() {
    use notify_debouncer_full::notify::event::{Event, EventKind, ModifyKind, RenameMode};
    use notify_debouncer_full::DebouncedEvent;
    use std::time::Instant;

    let debounced = |paths: Vec<PathBuf>| DebouncedEvent {
        event: Event {
            kind: EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            paths,
            attrs: Default::default(),
        },
        time: Instant::now(),
    };
    let path = |name: &str| PathBuf::from(format!("/tmp/{name}"));
    let renamed = |from: &str, to: &str| FsEvent::Renamed {
        from: Some(path(from)),
        to: Some(path(to)),
    };

    // AU17: four paths are two complete rename pairs; none may be dropped.
    assert_eq!(
        normalize_events(&Ok(vec![debounced(vec![
            path("a"),
            path("b"),
            path("c"),
            path("d"),
        ])])),
        vec![renamed("a", "b"), renamed("c", "d")]
    );

    // An odd trailing path cannot form a pair: it must trigger a Rescan
    // instead of silently disappearing after the first pair.
    assert_eq!(
        normalize_events(&Ok(vec![debounced(vec![path("a"), path("b"), path("c"),])])),
        vec![renamed("a", "b"), FsEvent::Rescan]
    );
}

#[test]
fn rename_from_and_to_with_multiple_paths_issue_one_rescan() {
    use notify_debouncer_full::notify::event::{Event, EventKind, ModifyKind, RenameMode};
    use notify_debouncer_full::DebouncedEvent;
    use std::time::Instant;

    let debounced = |mode: RenameMode, paths: Vec<PathBuf>| DebouncedEvent {
        event: Event {
            kind: EventKind::Modify(ModifyKind::Name(mode)),
            paths,
            attrs: Default::default(),
        },
        time: Instant::now(),
    };
    let path = |name: &str| PathBuf::from(format!("/tmp/{name}"));

    // AZ03: `paths.first()` used to drop paths[1..] without any Rescan.
    // Three and four unpaired endpoints must produce one Rescan each —
    // enough to reload everything, without duplicate reloads.
    for mode in [RenameMode::From, RenameMode::To] {
        for paths in [
            vec![path("a"), path("b"), path("c")],
            vec![path("a"), path("b"), path("c"), path("d")],
        ] {
            assert_eq!(
                normalize_events(&Ok(vec![debounced(mode, paths)])),
                vec![FsEvent::Rescan],
                "multiple unpaired rename endpoints must become a single Rescan"
            );
        }
        // The single-path form keeps its precise from/to event.
        let single = if mode == RenameMode::From {
            FsEvent::Renamed {
                from: Some(path("a")),
                to: None,
            }
        } else {
            FsEvent::Renamed {
                from: None,
                to: Some(path("a")),
            }
        };
        assert_eq!(
            normalize_events(&Ok(vec![debounced(mode, vec![path("a")])])),
            vec![single]
        );
    }
}

#[test]
fn normalizes_rename_events() {
    use notify_debouncer_full::notify::event::{Event, EventKind, ModifyKind, RenameMode};
    use notify_debouncer_full::DebouncedEvent;
    use std::time::Instant;

    let from = PathBuf::from("/tmp/from.txt");
    let to = PathBuf::from("/tmp/to.txt");
    let debounced = |kind: EventKind, paths: Vec<PathBuf>| DebouncedEvent {
        event: Event {
            kind,
            paths,
            attrs: Default::default(),
        },
        time: Instant::now(),
    };
    let rename = |mode| EventKind::Modify(ModifyKind::Name(mode));

    assert_eq!(
        normalize_events(&Ok(vec![debounced(
            rename(RenameMode::Both),
            vec![from.clone(), to.clone()]
        )])),
        vec![FsEvent::Renamed {
            from: Some(from.clone()),
            to: Some(to.clone()),
        }]
    );
    assert_eq!(
        normalize_events(&Ok(vec![debounced(
            rename(RenameMode::From),
            vec![from.clone()]
        )])),
        vec![FsEvent::Renamed {
            from: Some(from),
            to: None,
        }]
    );
    assert_eq!(
        normalize_events(&Ok(vec![debounced(
            rename(RenameMode::To),
            vec![to.clone()]
        )])),
        vec![FsEvent::Renamed {
            from: None,
            to: Some(to),
        }]
    );
}

#[test]
fn normalizes_remove_modify_and_access_events() {
    use notify_debouncer_full::notify::event::{
        AccessKind, DataChange, Event, EventKind, MetadataKind, ModifyKind, RemoveKind,
    };
    use notify_debouncer_full::DebouncedEvent;
    use std::time::Instant;

    let path = PathBuf::from("/tmp/changed.txt");
    let debounced = |kind| DebouncedEvent {
        event: Event {
            kind,
            paths: vec![path.clone()],
            attrs: Default::default(),
        },
        time: Instant::now(),
    };

    assert_eq!(
        normalize_events(&Ok(vec![debounced(EventKind::Remove(RemoveKind::Any))])),
        vec![FsEvent::Removed(vec![path.clone()])]
    );
    assert_eq!(
        normalize_events(&Ok(vec![debounced(EventKind::Modify(ModifyKind::Data(
            DataChange::Any
        )))])),
        vec![FsEvent::Modified(vec![path.clone()])]
    );
    assert_eq!(
        normalize_events(&Ok(vec![debounced(EventKind::Modify(
            ModifyKind::Metadata(MetadataKind::Any)
        ))])),
        vec![FsEvent::Modified(vec![path.clone()])]
    );
    assert!(
        normalize_events(&Ok(vec![debounced(EventKind::Access(AccessKind::Any))])).is_empty(),
        "access events must be ignored"
    );
    assert_eq!(
        normalize_events(&Ok(vec![debounced(EventKind::Modify(ModifyKind::Name(
            notify_debouncer_full::notify::event::RenameMode::Any
        )))])),
        vec![FsEvent::Rescan]
    );
    assert_eq!(
        normalize_events(&Ok(vec![debounced(EventKind::Any)])),
        vec![FsEvent::Rescan]
    );
}

#[test]
fn empty_paths_after_filtering_fall_back_to_rescan() {
    use notify_debouncer_full::notify::event::{
        CreateKind, DataChange, Event, EventKind, ModifyKind, RemoveKind, RenameMode,
    };
    use notify_debouncer_full::DebouncedEvent;
    use std::time::Instant;

    let debounced = |kind: EventKind, paths: Vec<PathBuf>| DebouncedEvent {
        event: Event {
            kind,
            paths,
            attrs: Default::default(),
        },
        time: Instant::now(),
    };

    // Both a genuinely empty path list and a list holding only an empty
    // PathBuf are filtered out before the kind is matched (L10).
    for paths in [Vec::new(), vec![PathBuf::new()]] {
        let cases = [
            ("create", EventKind::Create(CreateKind::Any)),
            ("remove", EventKind::Remove(RemoveKind::Any)),
            (
                "rename-both",
                EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            ),
            (
                "modify-data",
                EventKind::Modify(ModifyKind::Data(DataChange::Any)),
            ),
        ];
        for (label, kind) in cases {
            assert_eq!(
                normalize_events(&Ok(vec![debounced(kind, paths.clone())])),
                vec![FsEvent::Rescan],
                "{label} with no usable paths must normalize to Rescan"
            );
        }
    }
}

#[test]
fn rewatching_same_set_is_a_noop() {
    let dir = scratch("same");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut watcher = DirWatcher::new(|_| {});
    watcher.watch(std::slice::from_ref(&dir));
    watcher.watch(std::slice::from_ref(&dir));
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&dir));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn multiple_old_unwatch_failures_are_joined_and_cleared_by_rewatch() {
    // Test seam without touching production code: this child module can
    // reach `DirWatcher`'s private `debouncer`. Dropping the OS-level
    // watches behind the manager's back leaves `watched` stale on purpose,
    // so the next `watch()` drives the real `debouncer.unwatch()` failure
    // branch (inotify returns `WatchNotFound`) for BOTH old paths. No
    // test-only constructor or injected closure is required.
    let dir = scratch("unwatch-failures");
    let old_a = dir.join("a");
    let old_b = dir.join("b");
    let next = dir.join("next");
    let after = dir.join("after");
    for path in [&old_a, &old_b, &next, &after] {
        fs::create_dir_all(path).unwrap();
    }

    let mut watcher = DirWatcher::new(|_| {});
    if !watcher.is_supported() {
        // No OS watcher on this host: there is no underlying watch to
        // invalidate, so the failure-aggregation scenario cannot be set up.
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    watcher.watch(&[old_a.clone(), old_b.clone()]);
    assert!(watcher.last_error().is_none(), "seed watches must succeed");
    assert_eq!(watcher.watched_paths(), &[old_a.clone(), old_b.clone()]);

    {
        let debouncer = watcher.debouncer.as_mut().expect("supported watcher");
        debouncer.unwatch(&old_a).expect("seed watch a exists");
        debouncer.unwatch(&old_b).expect("seed watch b exists");
    }

    watcher.watch(std::slice::from_ref(&next));
    let error = watcher
        .last_error()
        .expect("stale watches must surface unwatch failures");
    assert!(
        error.contains(&old_a.display().to_string()),
        "first unwatch failure missing: {error}"
    );
    assert!(
        error.contains(&old_b.display().to_string()),
        "second unwatch failure missing: {error}"
    );
    assert!(
        error.contains("の監視解除に失敗"),
        "unwatch failures must be labelled: {error}"
    );
    assert!(
        error.contains(", "),
        "multiple failures must be joined: {error}"
    );
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&next));

    // The stale paths are no longer in `watched`, so a later rewatch only
    // performs healthy unwatch/watch calls and must clear `last_error`.
    watcher.watch(std::slice::from_ref(&after));
    assert!(
        watcher.last_error().is_none(),
        "successful rewatch must clear the aggregated error: {:?}",
        watcher.last_error()
    );
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&after));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn same_dirs_with_last_error_rewatches_and_clears_the_error() {
    // The `watched == dirs && last_error.is_none()` fast path must NOT
    // short-circuit once a previous attempt left an error behind. The
    // child test module can reach the private `debouncer` (Y09 seam) to
    // invalidate OS-level watches, producing a real `last_error` without
    // adding a test-only constructor to production code.
    let dir = scratch("same-dirs-retry");
    let old = dir.join("old");
    let next = dir.join("next");
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(&next).unwrap();

    let mut watcher = DirWatcher::new(|_| {});
    if !watcher.is_supported() {
        // No OS watcher: there is no underlying watch to invalidate.
        let _ = fs::remove_dir_all(&dir);
        return;
    }

    watcher.watch(std::slice::from_ref(&old));
    assert!(watcher.last_error().is_none(), "seed watch must succeed");

    // Drop the OS watch behind the manager's back, then change dirs: the
    // stale `unwatch(old)` fails and leaves `watched == [next]` together
    // with a non-empty `last_error`.
    {
        let debouncer = watcher.debouncer.as_mut().expect("supported watcher");
        debouncer.unwatch(&old).expect("seed watch exists");
    }
    watcher.watch(std::slice::from_ref(&next));
    let seeded = watcher
        .last_error()
        .expect("stale unwatch must seed last_error")
        .to_string();
    assert!(
        seeded.contains(&old.display().to_string()),
        "seeded error must name the stale dir: {seeded}"
    );
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&next));

    // Rewatch the SAME dirs. Invalidate the OS watch once more so the
    // retry's `unwatch` is observably re-run: the fresh error must name
    // `next` and drop the stale `old` message.
    {
        let debouncer = watcher.debouncer.as_mut().expect("supported watcher");
        debouncer.unwatch(&next).expect("seed watch next exists");
    }
    watcher.watch(std::slice::from_ref(&next));
    let retried = watcher
        .last_error()
        .expect("retry must re-run unwatch and report its failure")
        .to_string();
    assert!(
        retried.contains(&next.display().to_string()),
        "unwatch must re-run on the same dirs: {retried}"
    );
    assert!(
        !retried.contains(&old.display().to_string()),
        "the stale error must be replaced: {retried}"
    );
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&next));

    // A second same-dirs rewatch with healthy OS-level watches must clear
    // `last_error` instead of short-circuiting on the stale `watched`.
    watcher.watch(std::slice::from_ref(&next));
    assert!(
        watcher.last_error().is_none(),
        "same-dirs rewatch must clear last_error: {:?}",
        watcher.last_error()
    );
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&next));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_os_watch_is_reported_once_and_not_retained() {
    // AU18: a failed unwatch may leave the OS-level watch alive, but an
    // already-missing watch (WatchNotFound) is permanent and must be dropped
    // instead of being retried forever on every replacement.
    let dir = scratch("pending-unwatch");
    let old = dir.join("old");
    let next = dir.join("next");
    let after = dir.join("after");
    for path in [&old, &next, &after] {
        fs::create_dir_all(path).unwrap();
    }

    let mut watcher = DirWatcher::new(|_| {});
    if !watcher.is_supported() {
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    watcher.watch(std::slice::from_ref(&old));
    assert!(watcher.pending_unwatch.is_empty());

    // Invalidate the OS watch behind the manager's back so the next
    // replacement observably fails to unwatch `old`.
    {
        let debouncer = watcher.debouncer.as_mut().expect("supported watcher");
        debouncer.unwatch(&old).expect("seed watch exists");
    }
    watcher.watch(std::slice::from_ref(&next));
    assert!(
        watcher.pending_unwatch.is_empty(),
        "an already-missing OS watch must not stay pending forever"
    );
    assert!(watcher
        .last_error()
        .is_some_and(|error| error.contains(&old.display().to_string())));
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&next));

    // A missing OS watch is a permanent unwatch failure, so the next
    // replacement does not retry it or leave a sticky error behind.
    watcher.watch(std::slice::from_ref(&after));
    assert!(watcher.pending_unwatch.is_empty());
    assert!(
        watcher.last_error().is_none(),
        "a permanent not-found failure must not become sticky on retry: {:?}",
        watcher.last_error()
    );
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&after));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn permanent_unwatch_errors_and_retry_budget_stop_pending_churn() {
    use notify_debouncer_full::notify::Error as NotifyError;

    use super::{is_permanent_unwatch_error, should_retain_pending_unwatch, MAX_UNWATCH_RETRIES};

    let watch_not_found = NotifyError::watch_not_found();
    let path_not_found = NotifyError::path_not_found();
    let io_not_found = NotifyError::io(std::io::Error::from(std::io::ErrorKind::NotFound));
    for error in [&watch_not_found, &path_not_found, &io_not_found] {
        assert!(is_permanent_unwatch_error(error));
        assert!(
            !should_retain_pending_unwatch(error, 1),
            "permanent not-found errors must be dropped immediately"
        );
    }

    let transient = NotifyError::io(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    assert!(!is_permanent_unwatch_error(&transient));
    assert!(should_retain_pending_unwatch(&transient, 1));
    assert!(should_retain_pending_unwatch(
        &transient,
        MAX_UNWATCH_RETRIES - 1
    ));
    assert!(
        !should_retain_pending_unwatch(&transient, MAX_UNWATCH_RETRIES),
        "transient unwatch failures must stop retrying at the cap"
    );
}

#[test]
fn invalidate_rearms_a_lost_os_watch() {
    // AZ02: use the existing debouncer.unwatch seam to drop only the OS
    // watch while `DirWatcher` still records the path as watched. Without
    // invalidation the next `watch()` would short-circuit and no event
    // would ever arrive again.
    let dir = scratch("rearm-lost-watch");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let (tx, rx) = mpsc::channel::<Vec<FsEvent>>();
    let mut watcher = DirWatcher::new(move |events| {
        let _ = tx.send(events);
    });
    if !watcher.is_supported() {
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    watcher.watch(std::slice::from_ref(&dir));
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&dir));

    watcher
        .debouncer
        .as_mut()
        .expect("supported watcher")
        .unwatch(&dir)
        .expect("seed watch exists");

    watcher.invalidate();
    assert!(watcher.watched_paths().is_empty());
    assert!(watcher.last_error().is_none());

    watcher.watch(std::slice::from_ref(&dir));
    assert_eq!(watcher.watched_paths(), std::slice::from_ref(&dir));
    assert!(
        watcher.last_error().is_none(),
        "re-registration must succeed: {:?}",
        watcher.last_error()
    );

    fs::write(dir.join("after-rearm.txt"), b"ok").unwrap();
    let events = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("rearmed watch must deliver events");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, FsEvent::Created(_))),
        "expected a Created event after rearm: {events:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn removed_paths_collects_only_removals() {
    use super::removed_paths;
    let events = vec![
        FsEvent::Created(vec![PathBuf::from("/a")]),
        FsEvent::Removed(vec![PathBuf::from("/b"), PathBuf::from("/c")]),
        FsEvent::Modified(vec![PathBuf::from("/d")]),
        FsEvent::Removed(vec![PathBuf::from("/e")]),
        FsEvent::Rescan,
    ];
    assert_eq!(
        removed_paths(&events),
        vec![
            PathBuf::from("/b"),
            PathBuf::from("/c"),
            PathBuf::from("/e")
        ]
    );
    assert!(removed_paths(&[]).is_empty());
}
