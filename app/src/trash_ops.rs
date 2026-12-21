use std::ffi::OsString;
use std::path::PathBuf;

use gfe_core::model::display_path;
use gfe_core::ops::CancelFlag;
use gfe_core::trash_view::{
    missing_restore_ids, partition_restore_ids, partition_restore_outcome, RestoreByIdOutcome,
};

use crate::path_present;
use crate::strings::STATUS_TRASH_RESTORE_OCCUPIED;
use crate::trash_view;

/// Move `paths` to the system trash one by one, honouring Esc between items.
///
/// Blocking: call from the background executor only. Returns the successfully
/// trashed paths, the failures and whether cancellation was observed.
pub(crate) fn trash_batch(
    paths: Vec<PathBuf>,
    cancel: &CancelFlag,
) -> (Vec<PathBuf>, Vec<(PathBuf, String)>, bool) {
    let mut trashed = Vec::new();
    let mut failures = Vec::new();
    for path in paths {
        if cancel.is_cancelled() {
            return (trashed, failures, true);
        }
        match trash_view::delete(&path) {
            Ok(()) => trashed.push(path),
            Err(error) => failures.push((path, error.to_string())),
        }
    }
    (trashed, failures, cancel.is_cancelled())
}

/// Pure snapshot-mapping half of [`record_trashed_paths`].
///
/// Kept separate from the blocking trash listing so the byte-exact id mapping
/// used by undo bookkeeping can be tested with synthetic non-UTF-8 paths: the
/// real trash directory cannot be seeded deterministically in a unit test.
pub(crate) fn trashed_ids_from_snapshot(
    items: &[trash_view::TrashItem],
    trashed: &[PathBuf],
) -> Vec<(PathBuf, OsString)> {
    trash_view::record_ids(items, trashed)
}

/// Resolve the trash ids of freshly trashed paths from a previously read
/// listing. Blocking: call from the background executor only. An empty result
/// (including a failed listing) leaves the undo entry empty, as before (F6-15).
pub(crate) fn record_trashed_paths(trashed: &[PathBuf]) -> Vec<(PathBuf, OsString)> {
    trash_view::list()
        .map(|items| trashed_ids_from_snapshot(&items, trashed))
        .unwrap_or_default()
}

/// Convert the platform trash listing into the GPUI-free core contract.
/// Field-for-field and byte-exact: trash ids stay `OsString`, never lossy
/// `String`, so undo bookkeeping and the pure core helpers agree on identity.
pub(crate) fn core_trash_items(
    items: &[trash_view::TrashItem],
) -> Vec<gfe_core::trash_view::TrashItem> {
    items
        .iter()
        .map(|item| gfe_core::trash_view::TrashItem {
            id: item.id.clone(),
            name: item.name.clone(),
            original_parent: item.original_parent.clone(),
            time_deleted: item.time_deleted,
        })
        .collect()
}

/// AZ07: fold per-id destination-occupancy facts into an AY02 restore outcome.
///
/// An id still present in the trash whose original path is already occupied
/// must stay in the trash and be reported as a *failed* restore (kept in undo
/// for a retry after the user clears the collision) — never as `missing`,
/// which would claim the item left the trash, and never as restored, which
/// would let a later redo trash the foreign file at that path. Ids already
/// confirmed restored are left untouched. Pure: both inputs are supplied by
/// the caller, so the id-level split is testable without a trash directory.
pub(crate) fn restore_outcome_with_occupied_paths(
    mut outcome: RestoreByIdOutcome,
    occupied: &[(OsString, String)],
) -> RestoreByIdOutcome {
    for (id, reason) in occupied {
        outcome.missing_ids.retain(|missing| missing != id);
        if !outcome.restored_ids.iter().any(|restored| restored == id)
            && !outcome.failed.iter().any(|(failed, _)| failed == id)
        {
            outcome.failed.push((id.clone(), reason.clone()));
        }
    }
    outcome
}

/// Blocking (call from the background executor): restore each recorded id on
/// its own and return a per-item outcome.
///
/// For more than one id, `trash_view::restore_by_id` would hand the whole
/// resolved set to one `restore_all`; a `RestoreCollision` after a few successes
/// then becomes a single `Err`, so the UI treats every id as missing and
/// re-queues ids that were already restored. Restoring one item per call keeps
/// each result separate, and the pure core fold classifies restored / missing /
/// failed ids (AY02) without any filesystem access in the test path. A single
/// id uses the id-addressed wrapper (no partial success is possible) but still
/// passes through the same destination-occupancy guard and pure fold (AZ07).
pub(crate) fn restore_trash_ids(entries: &[(PathBuf, OsString)]) -> RestoreByIdOutcome {
    // AZ07: resolve the trash listing once so both the single-id and multi-id
    // branches share the same id-level occupancy facts and pure outcome fold.
    let items = match trash_view::list() {
        Ok(items) => items,
        Err(error) => {
            // Without a listing no id can be confirmed. Keep the whole entry
            // in undo for a later retry and report the listing failure with
            // its reason instead of misclassifying the ids as missing.
            return restore_listing_error_outcome(entries, &error);
        }
    };
    let core_items = core_trash_items(&items);
    let ids: Vec<OsString> = entries.iter().map(|(_, id)| id.clone()).collect();
    let (to_restore, _) = partition_restore_ids(&core_items, &ids);
    let missing = missing_restore_ids(&core_items, &ids);
    // AZ07: one id is already an id-level operation — `restore_by_id` resolves
    // exactly that id, so there is no partial success to swallow. Keep the
    // adapter's id-addressed path exercised for this case, but apply the same
    // occupancy guard and pure fold as the multi-id branch below.
    if let [entry] = entries {
        let id = entry.1.clone();
        let mut single_occupied = Vec::new();
        if let Some(item) = items
            .iter()
            .find(|item| item.id.as_os_str() == id.as_os_str())
        {
            let original = item.original_path();
            if path_present(&original) {
                single_occupied.push((
                    id.clone(),
                    format!(
                        "{STATUS_TRASH_RESTORE_OCCUPIED}: {}",
                        display_path(&original)
                    ),
                ));
            }
        }
        if !single_occupied.is_empty() {
            return restore_outcome_with_occupied_paths(
                partition_restore_outcome(&missing, &[]),
                &single_occupied,
            );
        }
        return match trash_view::restore_by_id(std::slice::from_ref(entry)) {
            Ok((restored, missing_in_trash)) => restore_outcome_with_occupied_paths(
                RestoreByIdOutcome {
                    restored_ids: if restored > 0 {
                        vec![id.clone()]
                    } else {
                        vec![]
                    },
                    missing_ids: if missing_in_trash > 0 {
                        vec![id]
                    } else {
                        vec![]
                    },
                    failed: Vec::new(),
                },
                &[],
            ),
            Err(reason) => RestoreByIdOutcome {
                failed: vec![(id, reason)],
                ..RestoreByIdOutcome::default()
            },
        };
    }
    let mut occupied: Vec<(OsString, String)> = Vec::new();
    let mut attempts: Vec<(OsString, Result<(), String>)> = Vec::new();
    for item in &to_restore {
        let id = item.id.clone();
        let original = item.original_path();
        // AZ07: never restore over a file that now sits at the original path.
        // It may be a foreign file; skipping this id keeps it in the trash and
        // the pure fold below records a collision failure instead of a bogus
        // "missing" or a successful restore of somebody else's data.
        if path_present(&original) {
            occupied.push((
                id,
                format!(
                    "{STATUS_TRASH_RESTORE_OCCUPIED}: {}",
                    display_path(&original)
                ),
            ));
            continue;
        }
        let result = match items
            .iter()
            .find(|candidate| candidate.id.as_os_str() == id.as_os_str())
        {
            Some(platform_item) => trash_view::restore(vec![platform_item.clone()]),
            None => Err(format!(
                "ゴミ箱一覧から id を再解決できませんでした: {}",
                id.to_string_lossy()
            )),
        };
        attempts.push((id, result));
    }
    restore_outcome_with_occupied_paths(partition_restore_outcome(&missing, &attempts), &occupied)
}

/// Classify every requested id as failed with the trash-listing error detail,
/// preserving the undo entry for retry without claiming it vanished.
pub(crate) fn restore_listing_error_outcome(
    entries: &[(PathBuf, OsString)],
    error: &str,
) -> RestoreByIdOutcome {
    let reason = format!("ゴミ箱一覧の取得に失敗しました: {error}");
    RestoreByIdOutcome {
        restored_ids: Vec::new(),
        missing_ids: Vec::new(),
        failed: entries
            .iter()
            .map(|(_, id)| (id.clone(), reason.clone()))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op_token::install_op_token;
    use crate::trash_undo::split_undo_trash_items;
    use std::ffi::OsString;
    use std::path::PathBuf;

    #[test]
    fn cancelled_trash_batch_does_not_delete_files() {
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-f6-09-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("keep.txt");
        std::fs::write(&file, b"keep").unwrap();

        let mut id = 0;
        let mut cancel = None;
        let token = install_op_token(&mut id, &mut cancel);
        token.cancel();

        let (trashed, failures, cancelled) = trash_batch(vec![file.clone()], &token.cancel);
        assert!(cancelled);
        assert!(trashed.is_empty());
        assert!(failures.is_empty());
        assert!(file.exists(), "Esc must stop before the first deletion");

        let _ = std::fs::remove_dir_all(&dir);
    }

    // AZ07: an occupied original path is an id-level collision, not a missing
    // trash item and never a successful restore of a foreign file.
    #[test]
    fn restore_outcome_with_occupied_paths_keeps_the_id_in_undo() {
        let id_a = OsString::from("id-a");
        let id_b = OsString::from("id-b");
        let occupied = vec![(id_b.clone(), STATUS_TRASH_RESTORE_OCCUPIED.to_string())];
        let outcome = restore_outcome_with_occupied_paths(
            gfe_core::trash_view::RestoreByIdOutcome {
                restored_ids: vec![id_a.clone()],
                missing_ids: vec![id_b.clone()],
                failed: Vec::new(),
            },
            &occupied,
        );
        assert_eq!(outcome.restored_ids, vec![id_a]);
        assert!(
            outcome.missing_ids.is_empty(),
            "an occupied id must not be reported as 行方不明"
        );
        assert_eq!(outcome.failed, occupied);

        let recorded = vec![
            (PathBuf::from("/tmp/a.txt"), OsString::from("id-a")),
            (PathBuf::from("/tmp/b.txt"), id_b.clone()),
        ];
        let (redo, undo) = split_undo_trash_items(&recorded, &outcome);
        assert_eq!(redo, vec![recorded[0].clone()]);
        assert_eq!(undo, vec![recorded[1].clone()]);

        // Re-applying the same facts must not duplicate the failure entry.
        let again = restore_outcome_with_occupied_paths(outcome.clone(), &occupied);
        assert_eq!(again, outcome);
    }

    #[test]
    fn listing_error_reports_failed_ids_with_detail_not_missing() {
        let entries = vec![
            (PathBuf::from("/tmp/a.txt"), OsString::from("id-a")),
            (PathBuf::from("/tmp/b.txt"), OsString::from("id-b")),
        ];
        let outcome = restore_listing_error_outcome(&entries, "permission denied");
        assert!(outcome.restored_ids.is_empty());
        assert!(
            outcome.missing_ids.is_empty(),
            "listing failure must not claim items vanished"
        );
        assert_eq!(outcome.failed.len(), 2);
        assert_eq!(outcome.failed[0].0, OsString::from("id-a"));
        assert_eq!(outcome.failed[1].0, OsString::from("id-b"));
        for (_, reason) in &outcome.failed {
            assert!(reason.contains("ゴミ箱一覧の取得に失敗しました"));
            assert!(reason.contains("permission denied"));
        }
        assert_eq!(
            outcome.remaining_ids(),
            vec![OsString::from("id-a"), OsString::from("id-b")]
        );
    }
}
