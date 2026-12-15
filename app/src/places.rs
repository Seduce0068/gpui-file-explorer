//! Sidebar place definitions and destination-cycling helpers.

use std::path::PathBuf;

use gpui_kit::assets::IconName;

use crate::mounts::MountPoint;

/// One sidebar "place".
///
/// Paths are resolved **once** (at startup) and their existence re-checked only
/// on reload: `dirs::desktop_dir()` and friends read `user-dirs.dirs` from disk
/// on every call, so calling them from `render()` would be synchronous I/O per
/// frame (and violate the UI-thread I/O rule).
pub(crate) struct Place {
    pub(crate) label: &'static str,
    pub(crate) icon: IconName,
    pub(crate) path: Option<PathBuf>,
    pub(crate) exists: bool,
    /// Special entry: opens the system trash view instead of a directory.
    pub(crate) trash: bool,
}

/// BM18: keyboard-cycleable sidebar destinations in display order.
///
/// Places (excluding Trash, which is a view rather than a path), bookmarks,
/// recent directories and mounts, with duplicate paths collapsed so a cycle
/// never visits the same row twice in a row. Pure for regression testing.
pub(crate) fn sidebar_destinations(
    places: &[Place],
    bookmarks: &[PathBuf],
    recent: &[PathBuf],
    mounts: &[MountPoint],
) -> Vec<PathBuf> {
    let mut destinations: Vec<PathBuf> = Vec::new();
    let mut push = |path: &PathBuf| {
        if !destinations.contains(path) {
            destinations.push(path.clone());
        }
    };
    for place in places {
        if !place.trash && place.exists {
            if let Some(path) = &place.path {
                push(path);
            }
        }
    }
    for path in bookmarks.iter().chain(recent.iter()) {
        push(path);
    }
    for mount in mounts {
        push(&mount.path);
    }
    destinations
}

pub(crate) fn build_places() -> Vec<Place> {
    let entries: Vec<(&'static str, IconName, Option<PathBuf>)> = vec![
        ("ホーム", IconName::House, dirs::home_dir()),
        ("デスクトップ", IconName::Monitor, dirs::desktop_dir()),
        ("ドキュメント", IconName::FileText, dirs::document_dir()),
        ("ダウンロード", IconName::Download, dirs::download_dir()),
        ("ピクチャ", IconName::Image, dirs::picture_dir()),
        ("ミュージック", IconName::Music, dirs::audio_dir()),
        ("ビデオ", IconName::Video, dirs::video_dir()),
        (
            "ルート",
            IconName::HardDrive,
            Some(crate::model::root_path_for_platform()),
        ),
    ];
    let mut places: Vec<Place> = entries
        .into_iter()
        .map(|(label, icon, path)| {
            let exists = path.as_ref().is_some_and(|target| target.is_dir());
            Place {
                label,
                icon,
                path,
                exists,
                trash: false,
            }
        })
        .collect();
    places.push(Place {
        label: "ゴミ箱",
        icon: IconName::Trash,
        path: None,
        exists: true,
        trash: true,
    });
    places
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{KeyAction, KeyMap};
    use std::path::PathBuf;

    #[test]
    fn build_places_always_includes_trash_last() {
        let places = build_places();
        assert!(places.len() >= 2);
        let trash = places.last().unwrap();
        assert_eq!(trash.label, "ゴミ箱");
        assert!(trash.trash);
        assert!(trash.path.is_none());
        assert!(trash.exists);
        // Root is always present and its directory existence is checked.
        assert!(places
            .iter()
            .any(|place| place.label == "ルート" && place.exists));
    }

    #[test]
    fn build_places_root_uses_the_platform_root() {
        let places = build_places();
        let root = places
            .iter()
            .find(|place| place.label == "ルート")
            .expect("the ルート place is always present");
        let expected = crate::model::root_path_for_platform();
        assert_eq!(root.path.as_deref(), Some(expected.as_path()));
        assert!(crate::model::is_root_path(
            root.path.as_deref().expect("root path")
        ));
    }

    #[test]
    fn bm18_sidebar_cycle_covers_locations_and_deduplicates() {
        use super::{sidebar_destinations, Place};
        let place = |path: &str, trash: bool| Place {
            label: "場所",
            icon: super::IconName::House,
            path: Some(PathBuf::from(path)),
            exists: true,
            trash,
        };
        let destinations = sidebar_destinations(
            &[
                place("/home/user", false),
                place("/home/user/documents", false),
                place("trash-id", true),
            ],
            &[PathBuf::from("/home/user/bookmark")],
            &[
                PathBuf::from("/home/user/documents"),
                PathBuf::from("/tmp/recent"),
            ],
            &[super::MountPoint {
                source: "/dev/sda1".to_string(),
                path: PathBuf::from("/mnt/data"),
                fs_type: "ext4".to_string(),
            }],
        );
        assert_eq!(
            destinations,
            vec![
                PathBuf::from("/home/user"),
                PathBuf::from("/home/user/documents"),
                PathBuf::from("/home/user/bookmark"),
                PathBuf::from("/tmp/recent"),
                PathBuf::from("/mnt/data"),
            ]
        );
        assert!(sidebar_destinations(&[], &[], &[], &[]).is_empty());
        assert_eq!(
            KeyMap::default_keymap().resolve("l", true, true, false),
            KeyAction::FocusSidebar
        );
    }
}
