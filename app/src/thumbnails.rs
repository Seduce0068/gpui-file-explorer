// SPDX-License-Identifier: AGPL-3.0-or-later
//! Thumbnail cache keying, bounded LRU eviction, concurrency slot accounting,
//! and eligibility pre-filtering extracted from `main.rs` (Issue #46).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gfe_core::model::Entry;

use crate::preview;
use crate::ViewSource;

/// Key identifying the exact file version a cached thumbnail was decoded
/// from, taken from the cached `Entry` fields so a rewrite (size/mtime change)
/// misses the cache and reloads instead of serving stale bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ThumbnailKey {
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
    pub(crate) modified: Option<SystemTime>,
}

pub(crate) fn thumbnail_key(entry: &Entry) -> ThumbnailKey {
    ThumbnailKey {
        path: entry.path.clone(),
        size: entry.size,
        modified: entry.modified,
    }
}

/// Upper bound on verified thumbnail images kept in memory. Reaching it
/// evicts only the least-recently-used entries (with asset release) instead
/// of growing unbounded; draining the whole cache would make a directory
/// with more images than the bound reload every thumbnail on each render.
/// Maximum number of concurrent background thumbnail decode/downsample tasks.
pub(crate) const MAX_CONCURRENT_THUMBNAIL_LOADS: usize = 4;
/// Debounce interval coalescing thumbnail completion redraws while scrolling.
pub(crate) const THUMBNAIL_NOTIFY_DEBOUNCE: Duration = Duration::from_millis(40);

/// Atomically acquire a thumbnail worker slot up to `max`.
pub(crate) fn try_acquire_thumbnail_slot(counter: &AtomicUsize, max: usize) -> bool {
    let mut current = counter.load(Ordering::Acquire);
    while current < max {
        match counter.compare_exchange_weak(
            current,
            current + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return true,
            Err(observed) => current = observed,
        }
    }
    false
}

/// RAII guard releasing a thumbnail worker slot even on cancellation or panic.
pub(crate) struct ThumbnailSlotGuard(pub(crate) Arc<AtomicUsize>);

impl Drop for ThumbnailSlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Decision made when a background thumbnail task finishes and releases its
/// concurrency slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThumbnailCompletionAction {
    /// Generation matches: remove from pending, commit result, and notify.
    ApplyAndNotify,
    /// Generation changed (e.g. directory switched) while thumbnails remain
    /// enabled: discard stale result without touching the new generation's
    /// cache/pending sets, but still schedule a debounced notify so rows
    /// skipped while slots were full can acquire the newly freed slot.
    DiscardAndNotify,
    /// Generation changed and thumbnails are turned off: discard silently.
    DiscardSilent,
}

pub(crate) fn thumbnail_completion_action(
    task_generation: u64,
    current_generation: u64,
    show_thumbnails: bool,
) -> ThumbnailCompletionAction {
    if task_generation == current_generation {
        ThumbnailCompletionAction::ApplyAndNotify
    } else if show_thumbnails {
        ThumbnailCompletionAction::DiscardAndNotify
    } else {
        ThumbnailCompletionAction::DiscardSilent
    }
}

pub(crate) const MAX_THUMBNAIL_CACHE_ENTRIES: usize = 128;
/// Upper bound on remembered failed thumbnail loads, evicting the oldest
/// remembered failure first so the set cannot grow without bound either.
pub(crate) const MAX_THUMBNAIL_FAILED_ENTRIES: usize = 256;

/// Move `key` to the most-recently-used end of `order`.
pub(crate) fn thumbnail_order_touch(order: &mut VecDeque<ThumbnailKey>, key: &ThumbnailKey) {
    if let Some(position) = order.iter().position(|candidate| candidate == key) {
        order.remove(position);
    }
    order.push_back(key.clone());
}

/// Insert into a thumbnail cache bounded to `max_entries`, evicting the
/// least-recently-used entries beyond the bound. Returns every displaced
/// value (evicted entries plus a replaced value for the same key) so the
/// caller can release their GPUI assets.
pub(crate) fn thumbnail_cache_insert_bounded<V>(
    cache: &mut HashMap<ThumbnailKey, V>,
    order: &mut VecDeque<ThumbnailKey>,
    key: ThumbnailKey,
    value: V,
    max_entries: usize,
) -> Vec<V> {
    let mut displaced = Vec::new();
    if let Some(replaced) = cache.insert(key.clone(), value) {
        displaced.push(replaced);
    }
    thumbnail_order_touch(order, &key);
    while cache.len() > max_entries {
        let Some(oldest) = order.pop_front() else {
            break;
        };
        if let Some(evicted) = cache.remove(&oldest) {
            displaced.push(evicted);
        }
    }
    displaced
}

/// Remember a failed thumbnail load, bounded to `max_entries` with the
/// oldest remembered failure evicted first.
pub(crate) fn thumbnail_failed_insert_bounded(
    failed: &mut HashSet<ThumbnailKey>,
    order: &mut VecDeque<ThumbnailKey>,
    key: ThumbnailKey,
    max_entries: usize,
) {
    failed.insert(key.clone());
    thumbnail_order_touch(order, &key);
    while failed.len() > max_entries {
        let Some(oldest) = order.pop_front() else {
            break;
        };
        failed.remove(&oldest);
    }
}

/// Whether an entry may render a thumbnail in the list or grid.
///
/// Pure and shared by both row renderers so the 8 MiB read guard and the
/// symlink refusal from `preview.rs` cannot drift between them. Eligibility
/// is only the cheap pre-filter: the rendered bytes come from the verified
/// thumbnail cache (`Explorer::thumbnail_image_for`), which loads through
/// `preview::read_image_preview`, never an unbounded path read. Trash ids are
/// not real image paths at all. `entry.is_file` is the regular-file flag
/// cached on the entry at construction, so rendering performs no stat: a
/// FIFO/socket named `*.png` (size 0) was already classified at scan time.
pub(crate) fn thumbnail_eligible(show_thumbnails: bool, view: ViewSource, entry: &Entry) -> bool {
    show_thumbnails
        && view != ViewSource::Trash
        && !entry.is_dir
        && entry.size <= preview::MAX_IMAGE_BYTES
        && preview::is_thumbnailable(&entry.name_text, entry.is_symlink, entry.is_file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Entry;
    use std::ffi::OsString;
    use std::path::PathBuf;

    #[test]
    fn thumbnail_eligible_applies_every_guard_consistently() {
        // AK05: one table drives both row renderers through the shared helper.
        use super::ViewSource;

        // BC02/#45: `is_file` is cached on the entry at construction, so the
        // helper passes the flag the scan would have recorded for each path
        // (true for the real regular file, false for the socket).
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-thumbnail-guard-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("photo.png");
        std::fs::write(&real, b"png").unwrap();
        let entry = |name: &str,
                     path: PathBuf,
                     is_dir: bool,
                     is_symlink: bool,
                     is_file: bool,
                     size: u64| Entry {
            name: OsString::from(name),
            name_text: name.to_string(),
            sort_key: name.to_lowercase(),
            path,
            is_dir,
            is_file,
            is_symlink,
            size,
            modified: None,
        };
        let normal = entry("photo.png", real.clone(), false, false, true, 1024);
        let directory = entry("photo.png", dir.clone(), true, false, false, 1024);
        let oversize = entry(
            "photo.png",
            real.clone(),
            false,
            false,
            true,
            crate::preview::MAX_IMAGE_BYTES + 1,
        );
        let symlink = entry("photo.png", real.clone(), false, true, true, 1024);
        let unknown_ext = entry("notes.txt", real.clone(), false, false, true, 1024);

        let cases = [
            ("settings off", false, ViewSource::Directory, &normal, false),
            ("trash view", true, ViewSource::Trash, &normal, false),
            ("directory", true, ViewSource::Directory, &directory, false),
            ("oversize", true, ViewSource::Directory, &oversize, false),
            ("symlink", true, ViewSource::Directory, &symlink, false),
            (
                "non-image name",
                true,
                ViewSource::Directory,
                &unknown_ext,
                false,
            ),
            ("normal image", true, ViewSource::Directory, &normal, true),
            ("search view image", true, ViewSource::Search, &normal, true),
        ];
        for (label, show_thumbnails, view, item, expected) in cases {
            assert_eq!(
                thumbnail_eligible(show_thumbnails, view, item),
                expected,
                "case: {label}"
            );
        }
        // Exactly at the limit is still eligible; the guard is `<=`.
        let at_limit = entry(
            "photo.png",
            real.clone(),
            false,
            false,
            true,
            crate::preview::MAX_IMAGE_BYTES,
        );
        assert!(thumbnail_eligible(true, ViewSource::Directory, &at_limit));

        #[cfg(unix)]
        {
            // BC02: a zero-byte socket with an image extension must not pass.
            let socket_path = dir.join("socket.png");
            let listener = std::os::unix::net::UnixListener::bind(&socket_path).unwrap();
            let socket_entry = entry("socket.png", socket_path, false, false, false, 0);
            assert!(!thumbnail_eligible(
                true,
                ViewSource::Directory,
                &socket_entry
            ));
            drop(listener);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn thumbnail_key_tracks_the_cached_file_version() {
        use super::thumbnail_key;
        let make = |size: u64| Entry {
            name: OsString::from("photo.png"),
            name_text: "photo.png".to_owned(),
            sort_key: "photo.png".to_owned(),
            path: PathBuf::from("/tmp/photo.png"),
            is_dir: false,
            is_file: true,
            is_symlink: false,
            size,
            modified: Some(SystemTime::UNIX_EPOCH),
        };
        let mut a = make(1024);
        let b = make(1024);
        assert_eq!(thumbnail_key(&a), thumbnail_key(&b));
        a.size += 1;
        assert_ne!(thumbnail_key(&a), thumbnail_key(&b));
    }

    #[test]
    fn thumbnail_cache_evicts_only_the_least_recently_used_entry() {
        use super::{
            thumbnail_cache_insert_bounded, thumbnail_failed_insert_bounded, thumbnail_order_touch,
            ThumbnailKey, MAX_THUMBNAIL_FAILED_ENTRIES,
        };
        let key = |name: &str| ThumbnailKey {
            path: PathBuf::from(format!("/tmp/{name}.png")),
            size: 1,
            modified: None,
        };
        let mut cache: std::collections::HashMap<ThumbnailKey, u32> =
            std::collections::HashMap::new();
        let mut order: std::collections::VecDeque<ThumbnailKey> = std::collections::VecDeque::new();
        assert!(thumbnail_cache_insert_bounded(&mut cache, &mut order, key("a"), 1, 2).is_empty());
        assert!(thumbnail_cache_insert_bounded(&mut cache, &mut order, key("b"), 2, 2).is_empty());
        // A hit promotes `a`, so inserting `c` evicts only `b` (no full drain).
        thumbnail_order_touch(&mut order, &key("a"));
        let displaced = thumbnail_cache_insert_bounded(&mut cache, &mut order, key("c"), 3, 2);
        assert_eq!(displaced, vec![2]);
        assert_eq!(cache.len(), 2);
        assert!(cache.contains_key(&key("a")) && cache.contains_key(&key("c")));
        assert!(!cache.contains_key(&key("b")));
        // Replacing a key reports the superseded value for asset release.
        let displaced = thumbnail_cache_insert_bounded(&mut cache, &mut order, key("a"), 10, 2);
        assert_eq!(displaced, vec![1]);

        let mut failed: std::collections::HashSet<ThumbnailKey> = std::collections::HashSet::new();
        let mut failed_order: std::collections::VecDeque<ThumbnailKey> =
            std::collections::VecDeque::new();
        for index in 0..MAX_THUMBNAIL_FAILED_ENTRIES + 1 {
            thumbnail_failed_insert_bounded(
                &mut failed,
                &mut failed_order,
                ThumbnailKey {
                    path: PathBuf::from(format!("/tmp/f{index}.png")),
                    size: 1,
                    modified: None,
                },
                MAX_THUMBNAIL_FAILED_ENTRIES,
            );
        }
        assert_eq!(failed.len(), MAX_THUMBNAIL_FAILED_ENTRIES);
        assert!(!failed.contains(&ThumbnailKey {
            path: PathBuf::from("/tmp/f0.png"),
            size: 1,
            modified: None,
        }));
    }

    #[test]
    fn thumbnail_slot_cap_limits_concurrent_loads_and_releases_on_drop() {
        let inflight = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut guards = Vec::new();
        for _ in 0..MAX_CONCURRENT_THUMBNAIL_LOADS {
            assert!(try_acquire_thumbnail_slot(
                &inflight,
                MAX_CONCURRENT_THUMBNAIL_LOADS
            ));
            guards.push(ThumbnailSlotGuard(inflight.clone()));
        }
        // Further loads are rejected while all slots are busy.
        assert!(!try_acquire_thumbnail_slot(
            &inflight,
            MAX_CONCURRENT_THUMBNAIL_LOADS
        ));
        assert_eq!(
            inflight.load(std::sync::atomic::Ordering::Acquire),
            MAX_CONCURRENT_THUMBNAIL_LOADS
        );
        // Dropping one guard frees one slot.
        guards.pop();
        assert_eq!(
            inflight.load(std::sync::atomic::Ordering::Acquire),
            MAX_CONCURRENT_THUMBNAIL_LOADS - 1
        );
        assert!(try_acquire_thumbnail_slot(
            &inflight,
            MAX_CONCURRENT_THUMBNAIL_LOADS
        ));
        guards.push(ThumbnailSlotGuard(inflight.clone()));
        drop(guards);
        assert_eq!(inflight.load(std::sync::atomic::Ordering::Acquire), 0);
    }

    #[test]
    fn thumbnail_completion_action_notifies_on_generation_mismatch_when_enabled() {
        use super::{thumbnail_completion_action, ThumbnailCompletionAction};
        assert_eq!(
            thumbnail_completion_action(5, 5, true),
            ThumbnailCompletionAction::ApplyAndNotify
        );
        // After a directory switch (generation bumped) with thumbnails still
        // enabled, releasing a worker slot must still schedule a redraw so
        // waiting new-directory rows can acquire the freed slot.
        assert_eq!(
            thumbnail_completion_action(5, 6, true),
            ThumbnailCompletionAction::DiscardAndNotify
        );
        // When thumbnails were disabled, stale tasks discard silently.
        assert_eq!(
            thumbnail_completion_action(5, 6, false),
            ThumbnailCompletionAction::DiscardSilent
        );
    }
}
