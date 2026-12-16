// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`tests`) for `crate::model`.

// NOTE: explicit imports only — core has no GPUI glob import, but keeping
// the original test import style avoids churn when porting from app.
use super::{
    breadcrumb_segments, clamp_index, compare_names, create_unique_folder, display_path,
    entry_for_path, fingerprint, first_index, human_age, human_age_at, human_datetime, human_size,
    is_hidden_name, is_root_path, kind_label, last_index, parent_dir, read_entries,
    read_entries_with_failures, root_display_for_platform, root_path_for_platform, sort_entries,
    step_selection, unique_child_name, view_state_snapshot_keys, visible_entries, AppError, Entry,
    FsError, FsErrorKind, SavedSearch, SortDir, SortKey, SortOrder, SortSpec, ViewStateSnapshot,
};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn scratch_dir(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("gpui-fe-model-{tag}-{}", std::process::id()))
}

fn entry(name: &str, is_dir: bool, size: u64, modified_secs: u64) -> Entry {
    Entry {
        name: OsString::from(name),
        name_text: name.to_string(),
        sort_key: name.to_lowercase(),
        path: PathBuf::from("/tmp").join(name),
        is_dir,
        is_file: false,
        is_symlink: false,
        size,
        modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(modified_secs)),
    }
}

// AZ11/AZ12: the pure contract must name every transient key a full
// view-state snapshot needs, each exactly once.
#[test]
fn view_state_snapshot_keys_cover_tree_and_search_state() {
    use super::TREE_STATE_KEY_EXPANDED_DIRS;

    let keys = view_state_snapshot_keys();
    assert_eq!(keys.first(), Some(&TREE_STATE_KEY_EXPANDED_DIRS));
    for required in [
        "query",
        "scope",
        "mode",
        "kind",
        "extension_filter",
        "name_filter",
        "recent_searches",
        "saved_searches",
    ] {
        assert!(keys.contains(&required), "snapshot must carry {required}");
    }
    let mut unique = keys.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), keys.len(), "duplicate snapshot keys");
}

// AZ12: equality must be field-sensitive. A snapshot that forgets any one
// field must not compare equal, otherwise an era-switch undo could lose
// search history or filters while still reporting a matching snapshot.
#[test]
fn view_state_snapshot_equality_is_field_sensitive() {
    let base = ViewStateSnapshot {
        expanded_dirs: vec![PathBuf::from("/src")],
        search_query: "TODO".to_string(),
        search_scope: PathBuf::from("/src"),
        search_mode: "name".to_string(),
        search_kind: "file".to_string(),
        extension_filter: "rs".to_string(),
        name_filter: "main".to_string(),
        recent_searches: vec!["old".to_string()],
        saved_searches: vec![SavedSearch::new("keep", "q").expect("valid saved search")],
    };
    assert!(base.matches(&base.clone()));

    // Every field of `ViewStateSnapshot` is scanned here. Adding a field to
    // the struct without updating this list is a compile error (missing
    // field in the literals), so the audit cannot silently go stale.
    let variants = [
        (
            "expanded_dirs",
            ViewStateSnapshot {
                expanded_dirs: vec![],
                ..base.clone()
            },
        ),
        (
            "search_query",
            ViewStateSnapshot {
                search_query: "FIXME".to_string(),
                ..base.clone()
            },
        ),
        (
            "search_scope",
            ViewStateSnapshot {
                search_scope: PathBuf::from("/other"),
                ..base.clone()
            },
        ),
        (
            "search_mode",
            ViewStateSnapshot {
                search_mode: "content".to_string(),
                ..base.clone()
            },
        ),
        (
            "search_kind",
            ViewStateSnapshot {
                search_kind: "dir".to_string(),
                ..base.clone()
            },
        ),
        (
            "extension_filter",
            ViewStateSnapshot {
                extension_filter: "toml".to_string(),
                ..base.clone()
            },
        ),
        (
            "name_filter",
            ViewStateSnapshot {
                name_filter: "lib".to_string(),
                ..base.clone()
            },
        ),
        (
            "recent_searches",
            ViewStateSnapshot {
                recent_searches: vec![],
                ..base.clone()
            },
        ),
        (
            "saved_searches",
            ViewStateSnapshot {
                saved_searches: vec![],
                ..base.clone()
            },
        ),
    ];
    for (field, other) in variants {
        assert!(
            !base.matches(&other),
            "changing {field} must change the snapshot"
        );
        assert_ne!(base, other, "{field}");
    }
}

#[test]
fn read_entries_lists_dirs_first_with_metadata() {
    let dir = scratch_dir("read");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("zeta_dir")).unwrap();
    fs::create_dir_all(dir.join("alpha_dir")).unwrap();
    fs::write(dir.join("beta.txt"), b"hello world").unwrap();
    fs::write(dir.join("Alpha.txt"), b"x").unwrap();

    let entries = read_entries(&dir).expect("directory should be readable");
    assert_eq!(entries.len(), 4);
    assert_eq!(entries.iter().filter(|entry| entry.is_dir).count(), 2);
    let beta = entries
        .iter()
        .find(|entry| entry.name_text == "beta.txt")
        .unwrap();
    assert_eq!(beta.size, 11);
    assert!(beta.modified.is_some());
    assert!(beta.path.ends_with("beta.txt"));
    assert!(!beta.is_symlink);

    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn read_entries_keeps_non_utf8_names_lossless() {
    use std::os::unix::ffi::OsStringExt;

    let dir = scratch_dir("non-utf8");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let raw = std::ffi::OsString::from_vec(vec![b'x', 0xff, b'.', b't', b'x', b't']);
    fs::write(dir.join(&raw), b"data").unwrap();

    let entries = read_entries(&dir).expect("directory should be readable");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, raw, "raw OS name must survive intact");
    // BO15: an exact comparison also pins the invalid byte's replacement
    // character; contains("x") would pass for any lossy rendering.
    assert_eq!(
        entries[0].name_text.as_str(),
        raw.to_string_lossy().as_ref(),
        "display form must be exactly to_string_lossy() of the raw name"
    );

    fs::remove_dir_all(&dir).unwrap();
}

// AZ06: a clean scan reports no failures; the richer outcome is what the
// reconcile timer uses to tell a partial read apart from a full success.
#[test]
fn read_entries_with_failures_reports_clean_scans() {
    let dir = scratch_dir("partial-read");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("ok.txt"), b"x").unwrap();

    let outcome = read_entries_with_failures(&dir).expect("directory should be readable");
    assert_eq!(outcome.entries.len(), 1);
    assert!(
        outcome.failed.is_empty(),
        "a clean scan must not claim partial failure: {:?}",
        outcome.failed
    );
    assert_eq!(read_entries(&dir).unwrap().len(), outcome.entries.len());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn read_entries_reports_errors() {
    let missing = scratch_dir("missing");
    let _ = fs::remove_dir_all(&missing);
    let error = read_entries(&missing).expect_err("missing dir must fail");
    assert_eq!(error.fs_kind(), Some(FsErrorKind::NotFound));
    assert_eq!(error.fs_path(), Some(missing.as_path()));
    assert!(
        std::error::Error::source(&error).is_some(),
        "the underlying io::Error must stay reachable through source()"
    );
    assert!(error.message_ja().contains("見つかりません"));
    assert!(error.to_string().contains("見つかりません"));
    assert!(
        error.message_ja().contains('('),
        "OS detail should be shown when available: {}",
        error.message_ja()
    );
}

#[test]
fn fs_error_maps_io_kinds() {
    use std::io::{Error, ErrorKind};
    let err = FsError::from_io(
        PathBuf::from("/tmp/x"),
        &Error::from(ErrorKind::PermissionDenied),
    );
    assert_eq!(err.fs_kind(), Some(FsErrorKind::PermissionDenied));
    assert_eq!(err.fs_os_message(), Some("permission denied"));

    let err = FsError::from_io(PathBuf::from("/tmp/x"), &Error::from(ErrorKind::NotFound));
    assert_eq!(err.fs_kind(), Some(FsErrorKind::NotFound));

    let err = FsError::from_io(PathBuf::from("/tmp/x"), &Error::other("custom"));
    assert_eq!(err.fs_kind(), Some(FsErrorKind::Unknown));

    let err = FsError::from_io(
        PathBuf::from("/tmp/x"),
        &Error::from(ErrorKind::NotADirectory),
    );
    assert_eq!(err.fs_kind(), Some(FsErrorKind::NotADirectory));
    assert!(err.message_ja().contains("ディレクトリではありません"));

    let err = FsError::from_io(
        PathBuf::from("/tmp/x"),
        &Error::from(ErrorKind::InvalidInput),
    );
    assert_eq!(err.fs_kind(), Some(FsErrorKind::Io));
    assert!(err.message_ja().contains("読み取れませんでした"));

    let denied = FsError::from_io(
        PathBuf::from("/tmp/x"),
        &Error::from(ErrorKind::PermissionDenied),
    );
    assert!(denied.message_ja().contains("アクセスが拒否されました"));
    let unknown = FsError::from_io(PathBuf::from("/tmp/x"), &Error::other("custom"));
    assert!(unknown.message_ja().contains("エラーが発生しました"));

    // No OS detail: the message stays short without an empty "()".
    let plain = AppError::Fs {
        kind: FsErrorKind::NotFound,
        path: PathBuf::from("/tmp/x"),
        os_message: None,
    };
    assert_eq!(plain.message_ja(), "/tmp/x: 見つかりません");
    let empty_detail = AppError::Fs {
        kind: FsErrorKind::NotFound,
        path: PathBuf::from("/tmp/x"),
        os_message: Some(String::new()),
    };
    assert_eq!(empty_detail.message_ja(), "/tmp/x: 見つかりません");
}

#[test]
fn sort_key_labels_are_japanese() {
    assert_eq!(SortKey::Name.label(), "名前");
    assert_eq!(SortKey::Kind.label(), "種類");
    assert_eq!(SortKey::Size.label(), "サイズ");
    assert_eq!(SortKey::Modified.label(), "更新日時");
}

#[test]
fn hidden_filter_drops_dotfiles_only() {
    assert!(is_hidden_name(".bashrc"));
    assert!(!is_hidden_name("bashrc"));
    let all = vec![
        entry(".hidden", false, 0, 0),
        entry("visible", false, 0, 0),
        entry(".dir", true, 0, 0),
    ];
    let shown = visible_entries(&all, false, SortOrder::default());
    assert_eq!(
        shown
            .iter()
            .map(|entry| entry.name_text.as_str())
            .collect::<Vec<_>>(),
        vec!["visible"]
    );
    let shown_all = visible_entries(&all, true, SortOrder::default());
    assert_eq!(shown_all.len(), 3);
    // Hidden directories stay first even when shown.
    assert!(shown_all[0].is_dir);
}

#[test]
fn sort_dirs_first_then_natural_name_order() {
    let mut entries = vec![
        entry("file10.txt", false, 0, 0),
        entry("file2.txt", false, 0, 0),
        entry("Zebra", true, 0, 0),
        entry("alpha", true, 0, 0),
    ];
    sort_entries(&mut entries, SortOrder::default());
    let names: Vec<&str> = entries
        .iter()
        .map(|entry| entry.name_text.as_str())
        .collect();
    assert_eq!(names, vec!["alpha", "Zebra", "file2.txt", "file10.txt"]);
    // Case-insensitive natural ordering: lowercase sorts before uppercase.
    assert_eq!(compare_names("alpha", "Zebra"), std::cmp::Ordering::Less);
    assert_eq!(compare_names("file2", "file10"), std::cmp::Ordering::Less);
}

#[test]
fn sort_by_size_and_modified_respects_direction() {
    let mut entries = vec![
        entry("small", false, 10, 100),
        entry("big", false, 1000, 50),
        entry("mid", false, 100, 500),
    ];
    let order = SortOrder {
        key: SortKey::Size,
        ascending: false,
    };
    sort_entries(&mut entries, order);
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.name_text.as_str())
            .collect::<Vec<_>>(),
        vec!["big", "mid", "small"]
    );

    let order = SortOrder {
        key: SortKey::Modified,
        ascending: true,
    };
    sort_entries(&mut entries, order);
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.name_text.as_str())
            .collect::<Vec<_>>(),
        vec!["big", "small", "mid"]
    );
}

#[test]
fn sort_by_kind_uses_extension_then_name() {
    let mut entries = vec![
        entry("b.txt", false, 0, 0),
        entry("a.rs", false, 0, 0),
        entry("noext", false, 0, 0),
        entry("zeta.txt", false, 0, 0),
        entry("docs", true, 0, 0),
    ];
    sort_entries(
        &mut entries,
        SortOrder {
            key: SortKey::Kind,
            ascending: true,
        },
    );
    let names: Vec<_> = entries
        .iter()
        .map(|entry| entry.name_text.clone())
        .collect();
    assert_eq!(names, vec!["docs", "noext", "a.rs", "b.txt", "zeta.txt"]);

    let mut entries = vec![entry("b.txt", false, 0, 0), entry("a.rs", false, 0, 0)];
    sort_entries(
        &mut entries,
        SortOrder {
            key: SortKey::Kind,
            ascending: false,
        },
    );
    let names: Vec<_> = entries
        .iter()
        .map(|entry| entry.name_text.clone())
        .collect();
    assert_eq!(names, vec!["b.txt", "a.rs"]);
}

#[test]
fn kind_labels_cover_dirs_links_and_extensions() {
    let mut file = entry("photo.PNG", false, 0, 0);
    assert_eq!(kind_label(&file), "png");
    file.name = OsString::from("noext");
    file.name_text = "noext".to_string();
    assert_eq!(kind_label(&file), "—");
    file.is_symlink = true;
    assert_eq!(kind_label(&file), "リンク");
    let dir = entry("docs", true, 0, 0);
    assert_eq!(kind_label(&dir), "フォルダ");
}

#[test]
fn sort_toggle_direction_and_new_key_defaults() {
    let mut order = SortOrder::default();
    order = order.toggled(SortKey::Name);
    assert_eq!(order.key, SortKey::Name);
    assert!(!order.ascending, "clicking the active key flips direction");
    order = order.toggled(SortKey::Name);
    assert!(order.ascending);

    // Switching to a new key resets the direction from that key's default:
    // Name/Kind start ascending, Size/Modified start descending.
    order = order.toggled(SortKey::Kind);
    assert_eq!(order.key, SortKey::Kind);
    assert!(order.ascending, "a new Kind key must default to ascending");
    order = order.toggled(SortKey::Kind);
    assert!(
        !order.ascending,
        "the active Kind key must toggle to descending"
    );

    order = order.toggled(SortKey::Size);
    assert_eq!(order.key, SortKey::Size);
    assert!(
        !order.ascending,
        "a new Size key must default to descending"
    );
    order = order.toggled(SortKey::Size);
    assert!(order.ascending);

    order = order.toggled(SortKey::Modified);
    assert_eq!(order.key, SortKey::Modified);
    assert!(
        !order.ascending,
        "a new Modified key must default to descending"
    );
    order = order.toggled(SortKey::Modified);
    assert!(order.ascending);
}

#[test]
fn human_size_units() {
    assert_eq!(human_size(0), "0 B");
    assert_eq!(human_size(1023), "1023 B");
    assert_eq!(human_size(1024), "1.0 K");
    assert_eq!(human_size(1536), "1.5 K");
    assert_eq!(human_size(1024 * 1024), "1.0 M");
    assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0 G");
}

#[test]
fn human_size_tera_peta_and_max_unit_boundary() {
    // The T and P rungs of the ladder (L11).
    assert_eq!(human_size(1024_u64.pow(4)), "1.0 T");
    assert_eq!(human_size(1024_u64.pow(5)), "1.0 P");
    // P is the last unit: one rung beyond it stays at P instead of
    // inventing an E unit, and u64::MAX saturates the same way.
    assert_eq!(human_size(1024_u64.pow(6)), "1024.0 P");
    assert_eq!(human_size(u64::MAX), "16384.0 P");
}

#[test]
fn datetime_and_age_handle_missing_times() {
    assert_eq!(human_datetime(None), "-");
    assert_eq!(human_age(None), "-");

    // Exact shape check: YYYY-MM-DD HH:MM in local time (no timezone text).
    let formatted = human_datetime(Some(SystemTime::now()));
    let bytes = formatted.as_bytes();
    assert_eq!(
        bytes.len(),
        16,
        "expected YYYY-MM-DD HH:MM, got {formatted:?}"
    );
    for (index, &byte) in bytes.iter().enumerate() {
        match index {
            4 | 7 => assert_eq!(byte, b'-', "expected '-' at {index} in {formatted:?}"),
            10 => assert_eq!(byte, b' ', "expected space at {index} in {formatted:?}"),
            13 => assert_eq!(byte, b':', "expected ':' at {index} in {formatted:?}"),
            _ => assert!(
                byte.is_ascii_digit(),
                "expected digit at {index} in {formatted:?}"
            ),
        }
    }
    let year: u32 = formatted[0..4].parse().unwrap();
    let month: u32 = formatted[5..7].parse().unwrap();
    let day: u32 = formatted[8..10].parse().unwrap();
    let hour: u32 = formatted[11..13].parse().unwrap();
    let minute: u32 = formatted[14..16].parse().unwrap();
    assert!((1..=9999).contains(&year), "invalid year in {formatted:?}");
    assert!((1..=12).contains(&month), "invalid month in {formatted:?}");
    assert!((1..=31).contains(&day), "invalid day in {formatted:?}");
    assert!(hour < 24, "invalid hour in {formatted:?}");
    assert!(minute < 60, "invalid minute in {formatted:?}");

    assert_eq!(human_age_at(Some(now()), now()), "たった今");
}

// Fixed reference clock: the pure `human_age_at` must not consult
// `SystemTime::now()`, so these assertions are deterministic.
fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(86_400 * 365 * 2)
}

#[test]
fn human_age_covers_all_relative_units() {
    let now = now();
    let future = now + Duration::from_secs(3600);
    assert_eq!(human_age_at(Some(future), now), "未来");
    assert_eq!(
        human_age_at(Some(now - Duration::from_secs(120)), now),
        "2分前"
    );
    assert_eq!(
        human_age_at(Some(now - Duration::from_secs(7200)), now),
        "2時間前"
    );
    assert_eq!(
        human_age_at(Some(now - Duration::from_secs(172_800)), now),
        "2日前"
    );
    assert_eq!(
        human_age_at(Some(now - Duration::from_secs(86_400 * 730)), now),
        "2年前"
    );

    // Boundary pairs: the unit changes exactly at each threshold, so a
    // regression from `<` to `<=` (or an off-by-one divisor) is caught.
    let boundary = |secs| human_age_at(Some(now - Duration::from_secs(secs)), now);
    assert_eq!(boundary(59), "たった今");
    assert_eq!(boundary(60), "1分前");
    assert_eq!(boundary(3599), "59分前");
    assert_eq!(boundary(3600), "1時間前");
    assert_eq!(boundary(86_399), "23時間前");
    assert_eq!(boundary(86_400), "1日前");
    assert_eq!(boundary(86_400 * 364), "364日前");
    assert_eq!(boundary(86_400 * 365), "1年前");
}

#[test]
fn human_age_at_locks_long_boundaries_and_japanese_wording() {
    // AW19: 365d switches days -> years; the wording is fixed Japanese
    // (no locale-dependent formatting) and the pure clock is pinned.
    let now = now();
    let at = |secs| human_age_at(Some(now - Duration::from_secs(secs)), now);
    assert_eq!(human_age_at(None, now), "-");
    assert_eq!(
        human_age_at(Some(now + Duration::from_nanos(1)), now),
        "未来"
    );
    assert_eq!(at(59), "たった今");
    assert_eq!(at(60), "1分前");
    assert_eq!(at(3_599), "59分前");
    assert_eq!(at(3_600), "1時間前");
    assert_eq!(at(86_400), "1日前");
    assert_eq!(at(86_400 * 364), "364日前");
    assert_eq!(at(86_400 * 365), "1年前");
    assert_eq!(at(86_400 * 365 + 1), "1年前");
    assert_eq!(at(86_400 * 730), "2年前");
    // There is no month unit in this ladder: 30d stays days, 365d years.
    assert_eq!(at(86_400 * 30), "30日前");
}

#[test]
fn fingerprint_changes_with_content() {
    let base = vec![entry("a", false, 1, 10), entry("b", true, 0, 20)];
    let same = vec![entry("a", false, 1, 10), entry("b", true, 0, 20)];
    assert_eq!(fingerprint(&base), fingerprint(&same));
    let mut changed = same.clone();
    changed[0].size = 99;
    assert_ne!(fingerprint(&base), fingerprint(&changed));
    // A different `modified` alone must change the fingerprint: name,
    // is_dir and size are identical, only the timestamp is one second later.
    let mut newer_modified = same.clone();
    newer_modified[0].modified = Some(base[0].modified.unwrap() + Duration::from_secs(1));
    assert_ne!(fingerprint(&base), fingerprint(&newer_modified));
    let mut renamed = same.clone();
    renamed[1].name = OsString::from("c");
    renamed[1].name_text = "c".to_string();
    assert_ne!(fingerprint(&base), fingerprint(&renamed));

    let mut pre_epoch = same.clone();
    pre_epoch[0].modified = Some(UNIX_EPOCH - Duration::from_secs(1));
    // Pre-epoch timestamps hash as None, so an otherwise identical entry
    // set with `modified: None` must produce the same fingerprint.
    let mut same_entries_with_modified_none = same.clone();
    same_entries_with_modified_none[0].modified = None;
    assert_eq!(
        fingerprint(&pre_epoch),
        fingerprint(&same_entries_with_modified_none)
    );
}

// AZ05: as_secs() rounding and the omitted is_symlink flag let same-second
// rewrites and file→symlink swaps slip past the reconciliation backstop.
#[test]
fn fingerprint_detects_subsecond_and_symlink_changes() {
    let base = vec![entry("a", false, 10, 10)];
    assert_eq!(fingerprint(&base), fingerprint(&base.clone()));

    // Same second, same size, 500 ms later: must differ.
    let mut subsecond = base.clone();
    subsecond[0].modified = Some(base[0].modified.unwrap() + Duration::from_millis(500));
    assert_ne!(
        fingerprint(&base),
        fingerprint(&subsecond),
        "sub-second modification must change the fingerprint"
    );

    // Identical metadata except the symlink flag: must differ.
    let mut symlink = base.clone();
    symlink[0].is_symlink = true;
    assert_ne!(
        fingerprint(&base),
        fingerprint(&symlink),
        "is_symlink must be part of the fingerprint"
    );

    // Both time parts are absent for pre-epoch timestamps, so an otherwise
    // identical entry with modified: None must still match.
    let mut pre_epoch = base.clone();
    pre_epoch[0].modified = Some(UNIX_EPOCH - Duration::from_millis(1));
    let mut none = base.clone();
    none[0].modified = None;
    assert_eq!(fingerprint(&pre_epoch), fingerprint(&none));
}

#[cfg(unix)]
#[test]
fn dangling_symlink_is_identical_from_both_constructors() {
    let dir = scratch_dir("dangling-symlink");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let link = dir.join("dangling");
    std::os::unix::fs::symlink(dir.join("no-such-target"), &link).unwrap();

    let dir_entry = fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .find(|item| item.file_name() == std::ffi::OsStr::new("dangling"))
        .expect("dangling symlink should appear in read_dir");
    let from_dir = Entry::from_dir_entry(dir_entry).expect("entry from read_dir");
    let from_path = entry_for_path(&link).expect("entry from path");

    assert!(from_dir.is_symlink);
    assert!(from_path.is_symlink);
    assert_eq!(from_dir.is_dir, from_path.is_dir);
    assert_eq!(from_dir.size, from_path.size);
    assert_eq!(from_dir.modified, from_path.modified);
    assert_eq!(
        from_dir.size, 0,
        "unresolvable target must not report link length"
    );
    assert_eq!(from_dir.modified, None);

    // A watcher rebuild via `entry_for_path` must not change the fingerprint.
    assert_eq!(
        fingerprint(std::slice::from_ref(&from_dir)),
        fingerprint(std::slice::from_ref(&from_path))
    );

    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn is_file_is_false_for_unix_socket_and_true_for_regular_file() {
    // BC02: a socket named `picture.png` has metadata.len() == 0, so the
    // 8 MiB thumbnail guard alone would let gpui_kit::img call fs::read on
    // it and hang the executor. The safe API must report it as not a file.
    let dir = scratch_dir("socket-is-not-file");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let socket_path = dir.join("picture.png");
    let listener = std::os::unix::net::UnixListener::bind(&socket_path).unwrap();

    let socket_entry = entry_for_path(&socket_path).expect("socket entry");
    assert!(!socket_entry.is_file, "socket must not be a regular file");
    assert_eq!(socket_entry.size, 0);
    assert!(!socket_entry.is_file);

    let regular_path = dir.join("regular.png");
    fs::write(&regular_path, b"png").unwrap();
    let regular_entry = entry_for_path(&regular_path).expect("regular entry");
    assert!(regular_entry.is_file);

    // A directory is not a file either (follows the same metadata rule).
    assert!(!entry_for_path(&dir).expect("dir entry").is_file);

    drop(listener);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn parent_dir_handles_root_and_relative_paths() {
    assert_eq!(parent_dir(Path::new("/")), None);
    assert_eq!(parent_dir(Path::new("/a")), Some(PathBuf::from("/")));
    assert_eq!(parent_dir(Path::new("/a/b")), Some(PathBuf::from("/a")));
    assert_eq!(parent_dir(Path::new("a")), Some(PathBuf::from("")));
}

#[test]
#[cfg(not(target_os = "windows"))]
fn breadcrumb_segments_build_accumulated_paths() {
    let segments = breadcrumb_segments(Path::new("/home/testuser"));
    assert_eq!(segments.len(), 3);
    assert_eq!(segments[0], ("/".to_string(), PathBuf::from("/")));
    assert_eq!(segments[1], ("home".to_string(), PathBuf::from("/home")));
    assert_eq!(
        segments[2],
        ("testuser".to_string(), PathBuf::from("/home/testuser"))
    );

    // CurDir / ParentDir produce no label, but remain in the accumulated
    // path so each breadcrumb still points at the original location.
    let relative = breadcrumb_segments(Path::new("./a/../b"));
    assert_eq!(
        relative,
        vec![
            ("a".to_string(), PathBuf::from("./a")),
            ("b".to_string(), PathBuf::from("./a/../b")),
        ]
    );
}

#[test]
fn root_helpers_use_the_platform_appropriate_root() {
    let root = root_path_for_platform();
    assert!(is_root_path(&root), "the platform root must be recognized");

    #[cfg(target_os = "windows")]
    {
        assert_eq!(root, PathBuf::from(r"C:\"));
        assert_eq!(root_display_for_platform(&root), "C:");
        assert_eq!(root_display_for_platform(Path::new(r"D:\")), "D:");
        // A root without a drive prefix falls back to the Explorer label.
        assert_eq!(root_display_for_platform(Path::new("\\")), "この PC");
    }
    #[cfg(not(target_os = "windows"))]
    {
        assert_eq!(root, PathBuf::from("/"));
        assert_eq!(root_display_for_platform(&root), "/");
        assert_eq!(root_display_for_platform(Path::new("/home")), "/");
    }
}

#[test]
fn is_root_path_rejects_children_and_unrooted_paths() {
    let root = root_path_for_platform();
    assert!(is_root_path(&root));
    assert!(!is_root_path(Path::new("")));
    assert!(!is_root_path(&root.join("child")));
}

#[test]
fn breadcrumb_root_segment_uses_platform_root_label() {
    let root = root_path_for_platform();
    let destination = root.join("home").join("testuser");
    let segments = breadcrumb_segments(&destination);
    assert_eq!(segments[0].0, root_display_for_platform(&root));
    assert_eq!(segments[0].1, root);
    assert_eq!(segments.last().unwrap().1, destination);
}

#[test]
fn unique_child_name_avoids_existing_entries() {
    let dir = scratch_dir("unique");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    assert_eq!(unique_child_name(&dir, "新しいフォルダ"), "新しいフォルダ");
    fs::create_dir(dir.join("新しいフォルダ")).unwrap();
    assert_eq!(
        unique_child_name(&dir, "新しいフォルダ"),
        "新しいフォルダ (2)"
    );
    fs::create_dir(dir.join("新しいフォルダ (2)")).unwrap();
    assert_eq!(
        unique_child_name(&dir, "新しいフォルダ"),
        "新しいフォルダ (3)"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn display_path_is_lossless_for_utf8() {
    assert_eq!(display_path(Path::new("/tmp/日本語")), "/tmp/日本語");
}
#[test]
fn selection_clamping_handles_empty_and_bounds() {
    assert_eq!(clamp_index(0, 0), 0);
    assert_eq!(clamp_index(5, 0), 0);
    assert_eq!(clamp_index(0, 3), 0);
    assert_eq!(clamp_index(2, 3), 2);
    assert_eq!(clamp_index(9, 3), 2);
}

#[test]
fn selection_steps_are_clamped() {
    assert_eq!(step_selection(0, 0, 1), 0);
    assert_eq!(step_selection(0, 3, 1), 1);
    assert_eq!(step_selection(2, 3, 1), 2);
    assert_eq!(step_selection(0, 3, -1), 0);
    assert_eq!(step_selection(2, 3, -5), 0);
    assert_eq!(step_selection(1, 3, 99), 2);
    assert_eq!(first_index(0), 0);
    assert_eq!(last_index(0), 0);
    assert_eq!(first_index(10), 0);
    assert_eq!(last_index(10), 9);
}

#[test]
fn sort_spec_roundtrips_with_sort_order() {
    let spec = SortSpec::default();
    assert_eq!(spec.order(), SortOrder::default());
    assert_eq!(
        spec.order(),
        SortOrder {
            key: SortKey::Name,
            ascending: true
        }
    );

    let descending_size = SortOrder {
        key: SortKey::Size,
        ascending: false,
    };
    let spec = SortSpec::from_order(descending_size);
    assert_eq!(spec.dir, SortDir::Desc);
    assert!(spec.dirs_first);
    assert_eq!(spec.order(), descending_size);

    // The persisted JSON shape matches DESIGN.md §8.1.
    let json = serde_json::to_string(&SpecWrapper { sort: spec }).unwrap();
    assert!(json.contains(r#""key":"size""#), "json was {json}");
    assert!(json.contains(r#""dir":"desc""#), "json was {json}");
    assert!(json.contains(r#""dirs_first":true"#), "json was {json}");
}

#[derive(serde::Serialize)]
struct SpecWrapper {
    sort: SortSpec,
}

#[test]
fn sort_spec_deserializes_missing_fields_with_defaults() {
    let spec: SortSpec = serde_json::from_str("{}").unwrap();
    assert_eq!(spec, SortSpec::default());
    let spec: SortSpec = serde_json::from_str(r#"{"key": "modified"}"#).unwrap();
    assert_eq!(spec.key, SortKey::Modified);
    assert_eq!(spec.dir, SortDir::Asc);
    assert!(spec.dirs_first);
}

#[test]
fn unknown_sort_dir_falls_back_without_losing_siblings() {
    let spec: SortSpec =
        serde_json::from_str(r#"{"key":"size","dir":"ascending","dirs_first":false}"#).unwrap();
    assert_eq!(spec.key, SortKey::Size);
    assert_eq!(spec.dir, SortDir::Asc);
    assert!(!spec.dirs_first);

    let valid: SortSpec =
        serde_json::from_str(r#"{"key":"kind","dir":"desc","dirs_first":true}"#).unwrap();
    assert_eq!(valid.dir, SortDir::Desc);
}

#[test]
fn create_unique_folder_retries_and_creates_directory() {
    let dir = scratch_dir("create-folder");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let first = create_unique_folder(&dir).expect("first folder");
    let second = create_unique_folder(&dir).expect("second folder");
    assert_ne!(first, second);
    assert!(first.is_dir());
    assert!(second.is_dir());
    assert_eq!(
        first.file_name().unwrap().to_string_lossy(),
        "新しいフォルダ"
    );
    assert_eq!(
        second.file_name().unwrap().to_string_lossy(),
        "新しいフォルダ (2)"
    );

    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn create_unique_folder_skips_dangling_symlink_name() {
    let dir = scratch_dir("dangling-folder");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let link = dir.join("新しいフォルダ");
    std::os::unix::fs::symlink(dir.join("no-such-target"), &link).unwrap();

    assert!(!link.exists(), "the symlink is dangling");
    assert!(link.is_symlink());
    assert_eq!(
        unique_child_name(&dir, "新しいフォルダ"),
        "新しいフォルダ (2)"
    );

    let created = create_unique_folder(&dir).expect("must pick a free name");
    assert_eq!(
        created.file_name().unwrap().to_string_lossy(),
        "新しいフォルダ (2)"
    );
    assert!(created.is_dir());
    assert!(link.is_symlink(), "the dangling symlink must be untouched");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn create_unique_folder_reports_missing_parent() {
    let dir = scratch_dir("create-missing-parent");
    let _ = fs::remove_dir_all(&dir);
    let missing = dir.join("no-such-parent");
    let error = create_unique_folder(&missing).expect_err("missing parent must fail");
    assert!(error.contains("no-such-parent"), "unexpected: {error}");
}

#[test]
fn create_unique_folder_exhausts_retries_when_no_name_is_free() {
    let dir = scratch_dir("create-folder-exhaust");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // `unique_child_name` keeps returning the next *free* name until its
    // `counter > 10_000` guard, so filling only 100 names would let the very
    // first retry create "新しいフォルダ (101)" and succeed. Occupy the whole
    // guarded range: the guard then returns the already-taken
    // "新しいフォルダ (10000)" on every attempt, so all 100 retries hit
    // `AlreadyExists` and the exhaustion branch is reached.
    fs::create_dir(dir.join("新しいフォルダ")).unwrap();
    for n in 2..=10_000u32 {
        fs::create_dir(dir.join(format!("新しいフォルダ ({n})"))).unwrap();
    }

    let error = create_unique_folder(&dir).expect_err("no free name must remain");
    assert!(
        error.contains("一意なフォルダ名を作成できません"),
        "unexpected exhaustion message: {error}"
    );
    assert!(
        error.contains(&dir.display().to_string()),
        "error should name the directory: {error}"
    );

    fs::remove_dir_all(&dir).unwrap();
}
