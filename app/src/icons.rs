// SPDX-License-Identifier: AGPL-3.0-or-later
//! Extension → icon mapping.
//!
//! The prototype does not extract OS-native file icons; it maps file kinds to
//! the bundled Lucide icon set shipped by `gpui-kit-assets`, which keeps the
//! design portable across Linux/Windows/macOS.
//!
//! Full-colour, Dolphin-like icons from the installed freedesktop theme are a
//! separate concern: [`crate::system_icons`] resolves them to on-disk paths,
//! which `main.rs` renders with `gpui_kit::img(&Path)`. The Lucide mapping
//! below stays intact as the monochrome fallback when no system icon exists.

use gpui_kit::assets::IconName;

use crate::model::Entry;

/// Coarse file classification used for icons and (in the future) previews.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Folder,
    Symlink,
    Image,
    Code,
    Archive,
    Pdf,
    Text,
    Audio,
    Video,
    Unknown,
}

/// Classify a directory entry. Directories always win; symlinks that are not
/// directories get the symlink glyph.
pub fn kind_for_entry(entry: &Entry) -> FileKind {
    if entry.is_dir {
        FileKind::Folder
    } else if entry.is_symlink {
        FileKind::Symlink
    } else {
        kind_for_name(&entry.name_text)
    }
}

/// Classify a file name by its extension (case insensitive).
pub fn kind_for_name(name: &str) -> FileKind {
    let Some((_, extension)) = name.rsplit_once('.') else {
        return FileKind::Unknown;
    };
    let extension = extension.to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif" | "tiff"
        | "avif" | "heic" | "heif" | "raw" | "psd" | "xcf" | "pbm" | "ppm" | "pgm" | "pnm" => {
            FileKind::Image
        }
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "rb" | "go" | "java" | "kt"
        | "kts" | "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" | "cs" | "swift" | "php" | "sh"
        | "bash" | "zsh" | "fish" | "lua" | "pl" | "r" | "scala" | "clj" | "ex" | "exs" | "erl"
        | "hs" | "ml" | "nim" | "zig" | "vue" | "svelte" | "html" | "htm" | "css" | "scss"
        | "sass" | "less" | "sql" | "toml" | "yaml" | "yml" | "json" | "json5" | "xml" | "ini"
        | "conf" | "cfg" | "cmake" | "mk" | "gradle" | "dockerfile" | "nix" | "proto"
        | "graphql" | "gql" | "sol" | "asm" | "v" | "sv" | "vhd" => FileKind::Code,
        "zip" | "tar" | "gz" | "tgz" | "xz" | "txz" | "bz2" | "tbz2" | "7z" | "rar" | "zst"
        | "lz4" | "lzma" | "deb" | "rpm" | "appimage" | "jar" | "war" | "iso" | "dmg" => {
            FileKind::Archive
        }
        "pdf" => FileKind::Pdf,
        "txt" | "md" | "markdown" | "rst" | "log" | "csv" | "tsv" | "tex" | "rtf" | "org"
        | "adoc" | "nfo" | "diff" | "patch" | "license" | "readme" => FileKind::Text,
        "mp3" | "flac" | "wav" | "ogg" | "oga" | "opus" | "m4a" | "aac" | "wma" | "aiff"
        | "mid" | "midi" | "mod" | "amr" => FileKind::Audio,
        "mp4" | "m4v" | "mkv" | "avi" | "mov" | "webm" | "flv" | "wmv" | "mpg" | "mpeg" | "ogv"
        | "3gp" | "m2ts" => FileKind::Video,
        // Executables and everything else get the generic file glyph.
        _ => FileKind::Unknown,
    }
}

/// Lucide icon for a file kind.
pub fn icon_for_kind(kind: FileKind) -> IconName {
    match kind {
        FileKind::Folder => IconName::Folder,
        FileKind::Symlink => IconName::FileSymlink,
        FileKind::Image => IconName::FileImage,
        FileKind::Code => IconName::FileCode,
        FileKind::Archive => IconName::FileArchive,
        FileKind::Pdf => IconName::FileType,
        FileKind::Text => IconName::FileText,
        FileKind::Audio => IconName::FileMusic,
        FileKind::Video => IconName::FileVideoCamera,
        FileKind::Unknown => IconName::File,
    }
}

/// Lucide icon for an entry (directories, symlinks, then extension mapping).
pub fn icon_for_entry(entry: &Entry) -> IconName {
    if entry.is_dir {
        IconName::Folder
    } else if entry.is_symlink {
        IconName::FileSymlink
    } else {
        icon_for_kind(kind_for_name(&entry.name_text))
    }
}

/// Primary freedesktop icon name that [`crate::system_icons`] will try first
/// for this entry (e.g. `text-rust`, `inode-directory`). Useful as a hint or
/// for diagnostics; the caller resolves it to a path with
/// `SystemIconResolver::icon_path_for_entry`, then renders via
/// `gpui_kit::img(&Path)`. `icon_for_entry` remains the Lucide fallback.
///
/// This is an opt-in UI helper: in a binary crate an unused `pub` function is
/// still flagged as dead code, so the attribute keeps the module lint-clean
/// until the UI chooses to display the hint.
#[allow(dead_code)]
pub fn system_icon_hint(entry: &Entry) -> String {
    crate::system_icons::icon_name_for_kind(kind_for_entry(entry), &entry.name_text).to_string()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    // Explicit imports only: `use gpui_kit::*` in the crate root would shadow
    // the built-in `#[test]` attribute.
    use super::{
        icon_for_entry, icon_for_kind, kind_for_entry, kind_for_name, system_icon_hint, FileKind,
    };
    use crate::model::Entry;
    use gpui_kit::assets::IconName;
    use std::path::PathBuf;
    use std::time::SystemTime;

    fn entry(name: &str, is_dir: bool, is_symlink: bool) -> Entry {
        Entry {
            name: OsString::from(name),
            name_text: name.to_string(),
            sort_key: name.to_lowercase(),
            path: PathBuf::from("/tmp").join(name),
            is_dir,
            is_file: false,
            is_symlink,
            size: 0,
            modified: Some(SystemTime::UNIX_EPOCH),
        }
    }

    #[test]
    fn directories_are_folders() {
        assert_eq!(
            kind_for_entry(&entry("Photos", true, false)),
            FileKind::Folder
        );
        assert_eq!(
            kind_for_entry(&entry("link-to-dir", true, true)),
            FileKind::Folder
        );
    }

    #[test]
    fn known_extensions_map_to_kinds() {
        assert_eq!(kind_for_name("photo.JPG"), FileKind::Image);
        assert_eq!(kind_for_name("main.rs"), FileKind::Code);
        assert_eq!(kind_for_name("archive.tar.gz"), FileKind::Archive);
        assert_eq!(kind_for_name("paper.pdf"), FileKind::Pdf);
        assert_eq!(kind_for_name("notes.md"), FileKind::Text);
        assert_eq!(kind_for_name("song.flac"), FileKind::Audio);
        assert_eq!(kind_for_name("clip.mkv"), FileKind::Video);
        assert_eq!(kind_for_name("weird.xyz"), FileKind::Unknown);
        assert_eq!(kind_for_name("Makefile"), FileKind::Unknown);
        assert_eq!(kind_for_name("no-dot"), FileKind::Unknown);
    }

    #[test]
    fn portable_anymap_extensions_map_to_image_kind() {
        // NF04: `.pbm` / `.ppm` / `.pgm` / `.pnm` are decodable by
        // `preview::image_format_for_name` and `gpui_kit::img`, so the icon
        // classifier must agree with the preview allowlist. Matching stays
        // case-insensitive, like every other extension here.
        for name in [
            "img.pbm", "img.ppm", "img.pgm", "img.pnm", "IMG.PBM", "IMG.PPM", "IMG.PGM", "IMG.PNM",
        ] {
            assert_eq!(kind_for_name(name), FileKind::Image, "{name}");
            assert_eq!(
                format!("{:?}", icon_for_kind(kind_for_name(name))),
                format!("{:?}", IconName::FileImage),
                "{name}"
            );
        }
    }

    #[test]
    fn non_directory_symlinks_are_symlinks() {
        let link = entry("link.rs", false, true);
        assert_eq!(kind_for_entry(&link), FileKind::Symlink);
        // The kind-based icon must match the entry-based icon instead of
        // falling back to the extension mapping (.rs would be FileCode).
        assert_eq!(
            format!("{:?}", icon_for_kind(FileKind::Symlink)),
            format!("{:?}", IconName::FileSymlink)
        );
        assert_eq!(
            format!("{:?}", icon_for_kind(kind_for_entry(&link))),
            format!("{:?}", icon_for_entry(&link))
        );
    }

    #[test]
    fn dotfiles_keep_their_extension_mapping() {
        // ".bashrc" has no extension after the leading dot: the whole name is
        // the "extension" part of rsplit_once? No: rsplit_once('.') on
        // ".bashrc" gives ("", "bashrc") -> treated as unknown extension.
        assert_eq!(kind_for_name(".bashrc"), FileKind::Unknown);
        assert_eq!(kind_for_name(".hidden.png"), FileKind::Image);
    }

    #[test]
    fn system_icon_hint_delegates_to_system_icons() {
        assert_eq!(
            system_icon_hint(&entry("dir", true, false)),
            "inode-directory"
        );
        assert_eq!(
            system_icon_hint(&entry("link", false, true)),
            "inode-symlink"
        );
        assert_eq!(
            system_icon_hint(&entry("main.rs", false, false)),
            "text-rust"
        );
        assert_eq!(
            system_icon_hint(&entry("paper.pdf", false, false)),
            "application-pdf"
        );
        assert_eq!(
            system_icon_hint(&entry("no-extension", false, false)),
            "text-x-generic"
        );
    }

    #[test]
    fn icons_cover_all_file_kinds_and_entry_states() {
        // Compare Debug strings (as in `non_directory_symlinks_are_symlinks`)
        // so the test does not depend on IconName's PartialEq impl while still
        // failing if a kind maps to the wrong icon.
        let expected: [(FileKind, IconName); 10] = [
            (FileKind::Folder, IconName::Folder),
            (FileKind::Symlink, IconName::FileSymlink),
            (FileKind::Image, IconName::FileImage),
            (FileKind::Code, IconName::FileCode),
            (FileKind::Archive, IconName::FileArchive),
            (FileKind::Pdf, IconName::FileType),
            (FileKind::Text, IconName::FileText),
            (FileKind::Audio, IconName::FileMusic),
            (FileKind::Video, IconName::FileVideoCamera),
            (FileKind::Unknown, IconName::File),
        ];
        let mut seen = std::collections::HashSet::new();
        for (kind, expected_icon) in expected {
            let actual = format!("{:?}", icon_for_kind(kind));
            assert_eq!(actual, format!("{:?}", expected_icon), "icon for {kind:?}");
            assert!(
                seen.insert(actual.clone()),
                "{kind:?} shares an icon with another kind"
            );
        }

        // Entry states must resolve to the expected icons as well.
        assert_eq!(
            format!("{:?}", icon_for_entry(&entry("dir", true, false))),
            format!("{:?}", IconName::Folder)
        );
        assert_eq!(
            format!("{:?}", icon_for_entry(&entry("link", false, true))),
            format!("{:?}", IconName::FileSymlink)
        );
        assert_eq!(
            format!("{:?}", icon_for_entry(&entry("main.rs", false, false))),
            format!("{:?}", IconName::FileCode)
        );
    }
}
