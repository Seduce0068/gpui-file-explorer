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
