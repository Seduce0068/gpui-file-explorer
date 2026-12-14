// SPDX-License-Identifier: AGPL-3.0-or-later
//! System (freedesktop) icon theme path resolution.
//!
//! The rest of the app uses the bundled Lucide set via `gpui-kit-assets`, which
//! renders monochrome alpha masks. Dolphin-like *full-colour* file icons come
//! from the installed freedesktop icon theme instead: this module only answers
//! the question "which file on disk is the icon for this entry?". The caller
//! passes the returned [`std::path::Path`] to `gpui_kit::img(&Path)` (a `&str`
//! would be treated as an asset name and would not load an arbitrary file).
//!
//! Resolution is deliberately dependency-light: no D-Bus, no `gio`, no
//! `IconTheme` binding. We search the standard theme directories directly and
//! cache the result (including misses) per `(icon name, target size)`.
//!
//! The platform-neutral [`OsIconProvider`] abstraction at the bottom of this
//! file only decides *which name* an entry maps to. It is FFI-free by design:
//! native OS icon extraction (Windows `SHGetFileInfo`) was approved under NF02
//! and now lives in the `gfe-win32` crate, but the trait returns a `&'static
//! str` asset name and cannot carry an HICON / image-list index. Wiring that
//! result into rendering would require changes to `main.rs` (out of scope for
//! this round), so every platform keeps the Breeze/freedesktop names or the
//! bundled gpui-kit (Lucide) names via [`BundledIconProvider`] for now.

// `main.rs` resolves icons via `icon_path_for_entry`. The optional
// `icon_path_for_name` / `roots` helpers are test-only, so the allow stays
// scoped to this file under `-D warnings`.
#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::env;
use std::path::PathBuf;

/// Maximum number of `(icon name, target size)` entries retained in
/// [`SystemIconResolver`]'s lookup cache to prevent unbounded growth in
/// long-running sessions.
const ICON_CACHE_MAX_ENTRIES: usize = 1024;

/// Maximum number of directory existence checks retained in
/// [`SystemIconResolver`]'s directory cache.
const DIR_EXISTS_CACHE_MAX_ENTRIES: usize = 2048;

use crate::icons::{kind_for_entry, FileKind};
use crate::model::Entry;

/// Contexts searched inside each theme, in priority order. `mimetypes` holds
/// `text-rust`/`inode-directory`, `places` holds folder variants, and `apps`
/// covers a few executable-specific icons.
const CONTEXTS: [&str; 4] = ["mimetypes", "places", "apps", "emblems"];
const EXTENSIONS: [&str; 2] = ["svg", "png"];

/// Common size directories used by freedesktop themes. Breeze uses plain
/// numbers (`16`, `22`, `24`, `32`, `64`), Adwaita/hicolor use `16x16` and
/// `scalable`. The list is only a preference ladder; existence is checked on
/// disk, so entries absent from a given theme are simply skipped.
const SIZE_LADDER: [u32; 10] = [256, 128, 96, 64, 48, 32, 24, 22, 16, 8];

/// Extension → candidate icon names (most preferred first). Only extensions
/// with a distinctive icon are listed; everything else falls back to the
/// generic icon for its [`FileKind`] (see [`icon_name_for_kind`]).
static EXTENSION_ICONS: &[(&str, &[&str])] = &[
    ("rs", &["text-rust", "text-x-rust"]),
    ("png", &["image-png"]),
    ("jpg", &["image-jpeg"]),
    ("jpeg", &["image-jpeg"]),
    ("gif", &["image-gif"]),
    ("bmp", &["image-bmp"]),
    ("webp", &["image-webp"]),
    ("svg", &["image-svg+xml", "image-x-generic"]),
    ("ico", &["image-x-icon", "image-x-generic"]),
    ("tif", &["image-tiff"]),
    ("tiff", &["image-tiff"]),
    ("pdf", &["application-pdf"]),
    ("zip", &["application-zip"]),
    ("tar", &["application-x-tar"]),
    (
        "gz",
        &["application-x-gzip", "application-x-compressed-tar"],
    ),
    ("tgz", &["application-x-compressed-tar"]),
    ("xz", &["application-x-xz", "application-x-compressed-tar"]),
    ("txz", &["application-x-compressed-tar"]),
    (
        "bz2",
        &["application-x-bzip", "application-x-compressed-tar"],
    ),
    ("tbz2", &["application-x-compressed-tar"]),
    ("7z", &["application-x-7z", "application-x-archive"]),
    ("rar", &["application-x-rar", "application-x-archive"]),
    ("zst", &["application-zstd", "application-x-archive"]),
    ("deb", &["application-x-deb"]),
    ("rpm", &["application-x-rpm"]),
    (
        "appimage",
        &["application-x-appimage", "application-x-executable"],
    ),
    ("jar", &["application-java", "application-zip"]),
    ("war", &["application-java", "application-zip"]),
    ("iso", &["application-x-iso", "application-x-cd-image"]),
    ("mp3", &["audio-mpeg"]),
    ("flac", &["audio-flac"]),
    ("wav", &["audio-x-wav", "audio-x-generic"]),
    ("ogg", &["audio-x-vorbis+ogg", "audio-x-generic"]),
    ("oga", &["audio-x-vorbis+ogg", "audio-x-generic"]),
    ("m4a", &["audio-mp4", "audio-x-generic"]),
    ("aac", &["audio-mp4", "audio-x-generic"]),
    ("mp4", &["video-mp4"]),
    ("m4v", &["video-mp4"]),
    ("mkv", &["video-x-matroska", "video-x-generic"]),
    ("avi", &["video-x-msvideo", "video-x-generic"]),
    ("mov", &["video-quicktime", "video-x-generic"]),
    ("webm", &["video-webm", "video-x-generic"]),
    ("txt", &["text-plain", "text-x-generic"]),
    ("md", &["text-x-markdown", "text-plain", "text-x-generic"]),
    ("markdown", &["text-x-markdown", "text-plain"]),
    ("log", &["text-x-log", "text-plain"]),
    ("csv", &["text-csv", "text-x-generic"]),
    ("diff", &["text-x-diff", "text-x-generic"]),
    ("patch", &["text-x-diff", "text-x-generic"]),
    ("html", &["text-html"]),
    ("htm", &["text-html"]),
    ("css", &["text-css"]),
    ("js", &["application-javascript", "text-x-script"]),
    ("mjs", &["application-javascript", "text-x-script"]),
    ("cjs", &["application-javascript", "text-x-script"]),
    ("ts", &["text-x-typescript", "text-x-generic"]),
    ("tsx", &["text-x-typescript", "text-x-generic"]),
    ("py", &["text-x-python", "text-x-script"]),
    ("rb", &["text-x-ruby", "text-x-script"]),
    ("sh", &["application-x-shellscript", "text-x-script"]),
    ("bash", &["application-x-shellscript", "text-x-script"]),
    ("zsh", &["application-x-shellscript", "text-x-script"]),
    ("fish", &["application-x-shellscript", "text-x-script"]),
    ("sql", &["text-x-sql", "text-x-generic"]),
    ("xml", &["text-xml", "text-x-generic"]),
    ("json", &["application-json", "text-x-generic"]),
    ("yaml", &["text-x-yaml", "text-x-generic"]),
    ("yml", &["text-x-yaml", "text-x-generic"]),
    ("toml", &["text-x-generic"]),
];

/// Resolves system icon paths. Cheap to construct; it only records search
/// roots and the theme preference order. Filesystem lookups happen lazily in
/// [`Self::icon_path_for_entry`] / [`Self::icon_path_for_name`] and are cached.
#[derive(Debug)]
pub struct SystemIconResolver {
    /// `(icon name, target size) -> resolved path (or a cached miss)`.
    cache: HashMap<(String, u32), Option<PathBuf>>,
    /// Insertion order for bounded FIFO eviction of [`Self::cache`].
    cache_order: VecDeque<(String, u32)>,
    /// Maximum number of entries allowed in [`Self::cache`].
    cache_capacity: usize,
    /// Cached `Path::is_dir()` results for theme/context/size directories so
    /// repeated lookups avoid re-`stat`ing non-existent theme trees.
    dir_exists_cache: HashMap<PathBuf, bool>,
    /// Search roots in priority order: user overrides first, then system.
    roots: Vec<PathBuf>,
    /// Theme directory names in priority order (Breeze first on KDE, or
    /// Breeze-dark first once [`Self::set_prefer_dark`] is enabled).
    themes: Vec<String>,
    /// Whether the dark sibling of a theme outranks its light variant. Kept
    /// separately so [`Self::set_prefer_dark`] can skip cache invalidation when
    /// the effective theme did not actually change.
    prefer_dark: bool,
}

impl Default for SystemIconResolver {
    fn default() -> Self {
        Self::new()
    }
}

/// Choose the theme directory ladder from the desktop environment and an
/// optional explicit theme.
///
/// Pure so it can be tested without touching process environment variables;
/// [`SystemIconResolver::new`] is the only production caller. `None` and
/// `Some("")` both mean "unset", and an explicit theme that already appears in
/// the standard ladder is not duplicated.
fn theme_names_for(desktop: Option<&str>, explicit: Option<&str>) -> Vec<String> {
    let kde = desktop
        .unwrap_or_default()
        .split(':')
        .any(|part| part.eq_ignore_ascii_case("kde"));
    let fallback: &[&str] = if kde {
        &["breeze", "breeze-dark", "hicolor", "Adwaita"]
    } else {
        &["Adwaita", "hicolor", "breeze", "breeze-dark"]
    };

    let mut themes: Vec<String> = Vec::new();
    if let Some(name) = explicit.filter(|name| !name.is_empty()) {
        themes.push(name.to_string());
    }
    for name in fallback {
        if !themes.iter().any(|theme| theme.as_str() == *name) {
            themes.push((*name).to_string());
        }
    }
    themes
}

impl SystemIconResolver {
    /// Build a resolver using `XDG_CURRENT_DESKTOP` and the standard freedesktop
    /// data directories. No I/O other than reading environment variables.
    pub fn new() -> Self {
        let mut roots = Vec::new();
        if let Some(local_data) = dirs::data_local_dir() {
            push_unique_path(&mut roots, local_data.join("icons"));
        }
        push_unique_path(&mut roots, PathBuf::from("/usr/share/icons"));
        push_unique_path(&mut roots, PathBuf::from("/usr/local/share/icons"));

        // `new()` only reads the environment; the ordering logic itself lives
        // in the pure `theme_names_for` helper so tests can exercise it without
        // mutating the process environment.
        let desktop = env::var("XDG_CURRENT_DESKTOP").ok();
        let explicit = env::var("XDG_ICON_THEME").ok();
        let themes = theme_names_for(desktop.as_deref(), explicit.as_deref());

        Self {
            cache: HashMap::new(),
            cache_order: VecDeque::new(),
            cache_capacity: ICON_CACHE_MAX_ENTRIES,
            dir_exists_cache: HashMap::new(),
            roots,
            themes,
            prefer_dark: false,
        }
    }

    /// Prefer the dark sibling of a theme (`breeze-dark` before `breeze`) when
    /// the effective application theme is dark. Breeze-dark's
    /// `index.theme` inherits from `breeze`, so it still provides every icon
    /// the light theme has while returning the dark artwork.
    ///
    /// Reordering invalidates the lookup cache; calling this repeatedly with
    /// the same value is a no-op, so every theme-change notification can call
    /// it unconditionally.
    pub fn set_prefer_dark(&mut self, prefer_dark: bool) {
        if self.prefer_dark == prefer_dark {
            return;
        }
        self.prefer_dark = prefer_dark;
        reorder_breeze_themes(&mut self.themes, prefer_dark);
        self.cache.clear();
        self.cache_order.clear();
    }

    /// Resolve the system icon for a directory entry.
    ///
    /// Directories map to `inode-directory`, symlinks to `inode-symlink` (with
    /// a Breeze `emblem-symbolic-link` fallback); regular files first consult
    /// the extension table and then fall back to the icon for their
    /// [`FileKind`]. Returns `None` when no installed theme provides the icon.
    pub fn icon_path_for_entry(&mut self, entry: &Entry, size: u32) -> Option<PathBuf> {
        // Delegate the state classification to `icons::kind_for_entry` so the
        // directory > symlink > extension priority has a single source of
        // truth (AK06). `icon_name_for_kind` derives its `is_dir` argument from
        // the resulting `FileKind`, preserving the previous output exactly.
        let kind = kind_for_entry(entry);
        let name = icon_name_for_kind(kind, &entry.name_text);
        self.icon_path_for_name(name, size)
    }

    /// Resolve an icon by its freedesktop icon name, e.g. `"text-rust"` or
    /// `"inode-directory"`. Results (including misses) are cached by
    /// `(name, size)`, so repeated calls for a file list are cheap.
    pub fn icon_path_for_name(&mut self, name: &str, size: u32) -> Option<PathBuf> {
        let size = size.max(1);
        let key = (name.to_string(), size);
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }

        let variants = icon_name_variants(name);
        let size_dirs = size_dir_candidates(size);
        let mut found = None;

        'search: for root in &self.roots {
            for theme in &self.themes {
                let theme_dir = root.join(theme);
                if !cached_is_dir(&mut self.dir_exists_cache, theme_dir.clone()) {
                    continue;
                }
                for context in CONTEXTS {
                    let context_dir = theme_dir.join(context);
                    if !cached_is_dir(&mut self.dir_exists_cache, context_dir.clone()) {
                        continue;
                    }
                    for variant in &variants {
                        for size_dir in &size_dirs {
                            let dir = context_dir.join(size_dir);
                            if !cached_is_dir(&mut self.dir_exists_cache, dir.clone()) {
                                continue;
                            }
                            for extension in EXTENSIONS {
                                let candidate = dir.join(format!("{variant}.{extension}"));
                                if candidate.is_file() {
                                    found = Some(candidate);
                                    break 'search;
                                }
                            }
                        }
                    }
                }
            }
        }

        self.insert_cache_entry(key, found.clone());
        found
    }

    /// Insert an entry into the bounded icon lookup cache, evicting the oldest
    /// entry when the cache is at capacity.
    fn insert_cache_entry(&mut self, key: (String, u32), value: Option<PathBuf>) {
        if self.cache_capacity == 0 {
            return;
        }
        if let Some(slot) = self.cache.get_mut(&key) {
            *slot = value;
            return;
        }
        while self.cache.len() >= self.cache_capacity {
            if let Some(oldest) = self.cache_order.pop_front() {
                self.cache.remove(&oldest);
            } else {
                self.cache.clear();
                break;
            }
        }
        self.cache_order.push_back(key.clone());
        self.cache.insert(key, value);
    }

    /// Configured theme search roots in priority order (user overrides first,
    /// then `/usr/share/icons`). Useful for diagnostics and host detection.
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }
}

/// Cached `Path::is_dir()` probe for icon theme, context, and size directories.
fn cached_is_dir(cache: &mut HashMap<PathBuf, bool>, dir: PathBuf) -> bool {
    if let Some(&exists) = cache.get(&dir) {
        return exists;
    }
    let exists = dir.is_dir();
    if cache.len() >= DIR_EXISTS_CACHE_MAX_ENTRIES {
        cache.clear();
    }
    cache.insert(dir, exists);
    exists
}

// ----------------------------------------------------------- OS icon providers
//
// A deliberately tiny strategy layer: providers only choose a *name*. Resolving
// that name to an on-disk path stays in `SystemIconResolver`, and rendering via
// `gpui_kit::img` stays in `main.rs`. Nothing here touches FFI or adds a
// dependency, so `#![forbid(unsafe_code)]` remains intact.

/// Platform-neutral strategy for naming a file/folder icon.
///
/// Object-safe on purpose: callers can hold a `&dyn OsIconProvider` without any
/// generic plumbing. `extension` is the text after the last `.` of the entry
/// name (empty when there is none); providers that care about extensions are
/// responsible for normalising its case. `is_dir` makes the folder decision
/// explicit so a caller does not have to rely on `kind` being up to date.
pub trait OsIconProvider {
    /// Primary icon name for this entry. Never panics, including for empty or
    /// non-ASCII extensions.
    fn icon_name_for(&self, kind: FileKind, extension: &str, is_dir: bool) -> &'static str;

    /// Whether this provider can supply distinct folder artwork (rather than a
    /// single bundled glyph for every kind).
    fn supports_folder_icons(&self) -> bool;
}

/// Freedesktop/Breeze-first provider: the app's current, default behaviour.
///
/// Mirrors the historical `icon_name_for_kind` mapping exactly: directories
/// win first, then symlinks, then the extension table, then the coarse kind.
#[derive(Clone, Copy, Debug, Default)]
pub struct FreedesktopIconProvider;

impl OsIconProvider for FreedesktopIconProvider {
    fn icon_name_for(&self, kind: FileKind, extension: &str, is_dir: bool) -> &'static str {
        if is_dir || kind == FileKind::Folder {
            return "inode-directory";
        }
        if kind == FileKind::Symlink {
            return "inode-symlink";
        }
        match extension_icon_names(extension) {
            Some(names) => names[0],
            None => generic_icon_for_kind(kind),
        }
    }

    fn supports_folder_icons(&self) -> bool {
        true
    }
}

/// Stub provider for platforms without a wired-up OS icon API (mobile targets,
/// and Windows until an ImageList-backed renderer exists). It reports the same
/// gpui-kit (Lucide) names already used as the monochrome fallback in
/// [`crate::icons::icon_for_kind`].
///
/// NOTE: `gfe-win32` can now obtain a shell image-list index / RAII-managed
/// HICON, but this trait only returns a bundled asset name, so this provider
/// still extracts no OS-native artwork and makes no FFI calls. That keeps it
/// safe under `#![forbid(unsafe_code)]` and the existing tests unchanged.
#[derive(Clone, Copy, Debug, Default)]
pub struct BundledIconProvider;

impl OsIconProvider for BundledIconProvider {
    fn icon_name_for(&self, kind: FileKind, _extension: &str, is_dir: bool) -> &'static str {
        if is_dir || kind == FileKind::Folder {
            "folder"
        } else {
            lucide_name_for_kind(kind)
        }
    }

    fn supports_folder_icons(&self) -> bool {
        false
    }
}

/// gpui-kit Lucide names (asset stems from `gpui-kit-assets`) matching
/// [`crate::icons::icon_for_kind`] one-for-one. Kept private to this module so
/// the FFI-free provider layer stays self-contained; a unit test cross-checks
/// every name against `IconName::path()`.
fn lucide_name_for_kind(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Folder => "folder",
        FileKind::Symlink => "file-symlink",
        FileKind::Image => "file-image",
        FileKind::Code => "file-code",
        FileKind::Archive => "file-archive",
        FileKind::Pdf => "file-type",
        FileKind::Text => "file-text",
        FileKind::Audio => "file-music",
        FileKind::Video => "file-video-camera",
        FileKind::Unknown => "file",
    }
}

/// Concrete provider selected for a target OS. Small enough to be `Copy`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IconProviderKind {
    /// Breeze/freedesktop theme lookup — the Linux-first default.
    Freedesktop,
    /// Bundled gpui-kit names — used where no OS icon API is available yet.
    Bundled,
}

impl IconProviderKind {
    /// Resolve the kind into a stateless provider instance.
    pub fn provider(self) -> &'static dyn OsIconProvider {
        match self {
            Self::Freedesktop => &FreedesktopIconProvider,
            Self::Bundled => &BundledIconProvider,
        }
    }
}

/// The provider [`icon_name_for_kind`] routes through: unchanged Linux
/// behaviour, so the existing freedesktop mapping stays byte-identical.
const DEFAULT_PROVIDER: IconProviderKind = IconProviderKind::Freedesktop;

/// Pure target-OS → provider selection (pass `std::env::consts::OS`).
///
/// * `linux` keeps Breeze/freedesktop resolution.
/// * `windows` still uses [`IconProviderKind::Bundled`]: NF02 approved the FFI
///   itself (`gfe-win32`), but this name-based trait has no way to carry the
///   returned HICON / image-list index, and changing the renderer is out of
///   scope for this round.
/// * `android` / `ios` and any unknown target use the bundled fallback too —
///   there is no OS-native file-icon API available in this FFI-free round.
pub fn choose_icon_provider(target_os: &str) -> IconProviderKind {
    match target_os {
        "linux" => IconProviderKind::Freedesktop,
        "windows" | "android" | "ios" => IconProviderKind::Bundled,
        _ => IconProviderKind::Bundled,
    }
}

/// Pure mapping from a coarse [`FileKind`] plus a file name to the primary
/// freedesktop icon name to try. Extension matches win; otherwise the kind's
/// generic icon is used. No filesystem access, directly unit-testable.
///
/// Delegates to the default ([`IconProviderKind::Freedesktop`]) provider so the
/// old call sites keep their exact output while new code can select a strategy
/// with [`choose_icon_provider`].
pub fn icon_name_for_kind(kind: FileKind, name: &str) -> &'static str {
    DEFAULT_PROVIDER
        .provider()
        .icon_name_for(kind, extension_of(name), kind == FileKind::Folder)
}

/// Suffix after the final `.`, without the dot; empty when there is none.
fn extension_of(name: &str) -> &str {
    name.rsplit_once('.')
        .map(|(_, extension)| extension)
        .unwrap_or("")
}

fn generic_icon_for_kind(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Image => "image-x-generic",
        FileKind::Code => "text-x-generic",
        FileKind::Archive => "application-x-archive",
        FileKind::Pdf => "application-pdf",
        FileKind::Text => "text-x-generic",
        FileKind::Audio => "audio-x-generic",
        FileKind::Video => "video-x-generic",
        FileKind::Unknown | FileKind::Folder | FileKind::Symlink => "text-x-generic",
    }
}

/// Return the extension-specific candidate names for an extension (without
/// its leading dot), if any. Case-insensitive, like the original name-based
/// helper this replaced.
fn extension_icon_names(extension: &str) -> Option<&'static [&'static str]> {
    let extension = extension.to_ascii_lowercase();
    EXTENSION_ICONS
        .iter()
        .find(|(ext, _)| *ext == extension.as_str())
        .map(|(_, names)| *names)
}

/// Build the alternative names to try for a given primary icon name.
fn icon_name_variants(name: &str) -> Vec<String> {
    let mut variants = vec![name.to_string()];
    let mut push = |candidate: &str| {
        if !variants.iter().any(|v| v == candidate) {
            variants.push(candidate.to_string());
        }
    };

    match name {
        "text-rust" => push("text-x-rust"),
        "text-x-rust" => push("text-rust"),
        // Breeze has no `inode-symlink`; its link emblem is the closest match.
        "inode-symlink" => push("emblem-symbolic-link"),
        _ => {}
    }

    // Freedesktop historically prefixes many names with `-x-`; try that form
    // as a last-resort variant within the same theme.
    if let Some(rest) = name.strip_prefix("text-") {
        if !rest.starts_with("x-") {
            push(&format!("text-x-{rest}"));
        }
    }
    if let Some(rest) = name.strip_prefix("image-") {
        if !rest.starts_with("x-") {
            push(&format!("image-x-{rest}"));
        }
    }
    variants
}

/// Ordered list of size directory names to try for a requested pixel size:
/// exact forms first, then the closest larger sizes, then smaller ones, then
/// theme-provided `scalable` vectors. Both Breeze (`16`, `16@2x`) and
/// hicolor/Adwaita (`16x16`, `scalable`) conventions are covered.
fn size_dir_candidates(size: u32) -> Vec<String> {
    let size = size.max(1);
    let mut dirs = Vec::new();

    dirs.push(format!("{size}"));
    dirs.push(format!("{size}x{size}"));
    dirs.push(format!("{size}@2x"));
    dirs.push(format!("{size}@3x"));
    dirs.push(format!("{size}x{size}@2"));

    let mut larger: Vec<u32> = SIZE_LADDER
        .iter()
        .copied()
        .filter(|candidate| *candidate > size)
        .collect();
    larger.sort_unstable();
    for candidate in larger {
        dirs.push(format!("{candidate}"));
        dirs.push(format!("{candidate}x{candidate}"));
    }

    let mut smaller: Vec<u32> = SIZE_LADDER
        .iter()
        .copied()
        .filter(|candidate| *candidate < size)
        .collect();
    smaller.sort_unstable_by(|a, b| b.cmp(a));
    for candidate in smaller {
        dirs.push(format!("{candidate}"));
        dirs.push(format!("{candidate}x{candidate}"));
    }

    dirs.push("scalable".to_string());
    dirs
}

fn push_unique_path(paths: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !paths.iter().any(|path| path == &candidate) {
        paths.push(candidate);
    }
}

/// Swap the `breeze` / `breeze-dark` positions so the requested variant is
/// searched first. Swapping (instead of moving to the front) preserves any
/// explicit `XDG_ICON_THEME` entry and the rest of the fallback ladder.
fn reorder_breeze_themes(themes: &mut [String], prefer_dark: bool) {
    let (Some(light), Some(dark)) = (
        themes.iter().position(|theme| theme == "breeze"),
        themes.iter().position(|theme| theme == "breeze-dark"),
    ) else {
        return;
    };
    if (dark < light) != prefer_dark {
        themes.swap(light, dark);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        choose_icon_provider, extension_of, generic_icon_for_kind, icon_name_for_kind,
        icon_name_variants, push_unique_path, size_dir_candidates, theme_names_for,
        BundledIconProvider, FreedesktopIconProvider, IconProviderKind, OsIconProvider,
        SystemIconResolver,
    };
    use crate::icons::{icon_for_kind, kind_for_name, FileKind};
    use crate::model::Entry;
    use std::path::{Path, PathBuf};

    /// Unique, self-cleaning fixture directory under `std::env::temp_dir()`.
    ///
    /// The tag distinguishes tests and the process id keeps parallel cargo
    /// invocations from clobbering each other, so no `tempfile` dependency is
    /// needed. `Drop` removes the tree even when an assertion fails.
    struct TempIconTree {
        root: PathBuf,
    }

    impl TempIconTree {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "gpui-file-explorer-icons-{tag}-{}",
                std::process::id()
            ));
            // Discard leftovers from a previously crashed run.
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("create fixture root");
            Self { root }
        }

        fn root(&self) -> &Path {
            &self.root
        }

        /// Create `<root>/<theme>/<context>/<size>/<name>.<ext>`. The resolver
        /// only calls `is_file()`, so the bytes are intentionally a stub.
        fn put(&self, theme: &str, context: &str, size: &str, name: &str, ext: &str) -> PathBuf {
            let dir = self.root.join(theme).join(context).join(size);
            std::fs::create_dir_all(&dir).expect("create fixture icon dir");
            let file = dir.join(format!("{name}.{ext}"));
            std::fs::write(&file, b"<svg/>").expect("write fixture icon");
            file
        }
    }

    impl Drop for TempIconTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// Host-independent resolver: only the fixture tree is searched, so no
    /// installed icon theme can change the outcome.
    fn fixture_resolver(tree: &TempIconTree, themes: &[&str]) -> SystemIconResolver {
        SystemIconResolver {
            cache: std::collections::HashMap::new(),
            cache_order: std::collections::VecDeque::new(),
            cache_capacity: super::ICON_CACHE_MAX_ENTRIES,
            dir_exists_cache: std::collections::HashMap::new(),
            roots: vec![tree.root().to_path_buf()],
            themes: themes.iter().map(|theme| theme.to_string()).collect(),
            prefer_dark: false,
        }
    }

    fn fixture_entry(name: &str, is_dir: bool, is_symlink: bool) -> Entry {
        Entry {
            name: name.into(),
            name_text: name.to_string(),
            sort_key: name.to_lowercase(),
            path: PathBuf::from(name),
            is_dir,
            is_file: false,
            is_symlink,
            size: 0,
            modified: None,
        }
    }

    #[test]
    fn theme_names_for_kde_desktop_list_selects_breeze_first() {
        // XDG_CURRENT_DESKTOP is a colon-separated list and matching is
        // case-insensitive; KDE need not be the first entry.
        assert_eq!(
            theme_names_for(Some("ubuntu:GNOME:KDE"), None),
            ["breeze", "breeze-dark", "hicolor", "Adwaita"]
        );
        assert_eq!(
            theme_names_for(Some("KDE"), None),
            ["breeze", "breeze-dark", "hicolor", "Adwaita"]
        );
    }

    #[test]
    fn theme_names_for_non_kde_desktop_starts_with_adwaita() {
        assert_eq!(
            theme_names_for(Some("GNOME"), None),
            ["Adwaita", "hicolor", "breeze", "breeze-dark"]
        );
    }

    #[test]
    fn theme_names_for_explicit_theme_is_first_without_duplicates() {
        assert_eq!(
            theme_names_for(Some("KDE"), Some("custom-theme")),
            [
                "custom-theme",
                "breeze",
                "breeze-dark",
                "hicolor",
                "Adwaita"
            ]
        );
        // An explicit name already in the ladder stays first (explicit wins)
        // and must not appear a second time.
        assert_eq!(
            theme_names_for(None, Some("hicolor")),
            ["hicolor", "Adwaita", "breeze", "breeze-dark"]
        );
    }

    #[test]
    fn theme_names_for_empty_inputs_use_the_non_kde_ladder() {
        // `new()` maps a missing XDG_* variable to `None` via `env::var().ok()`;
        // an explicitly empty value maps to `Some("")`. Both must behave alike.
        for (desktop, explicit) in [(None, None), (Some(""), Some(""))] {
            assert_eq!(
                theme_names_for(desktop, explicit),
                ["Adwaita", "hicolor", "breeze", "breeze-dark"]
            );
        }
    }

    #[test]
    fn icon_name_for_kind_maps_known_extensions() {
        assert_eq!(icon_name_for_kind(FileKind::Code, "main.rs"), "text-rust");
        assert_eq!(
            icon_name_for_kind(FileKind::Pdf, "paper.pdf"),
            "application-pdf"
        );
        assert_eq!(
            icon_name_for_kind(FileKind::Image, "photo.PNG"),
            "image-png"
        );
        assert_eq!(
            icon_name_for_kind(FileKind::Archive, "bundle.zip"),
            "application-zip"
        );
        assert_eq!(icon_name_for_kind(FileKind::Video, "clip.mp4"), "video-mp4");
    }

    #[test]
    fn icon_name_for_kind_prefers_directory_and_symlink_states() {
        assert_eq!(
            icon_name_for_kind(FileKind::Folder, "anything.rs"),
            "inode-directory"
        );
        assert_eq!(
            icon_name_for_kind(FileKind::Symlink, "anything.rs"),
            "inode-symlink"
        );
    }

    #[test]
    fn icon_name_for_kind_falls_back_to_kind_generic() {
        // No table entry for `.xyz`: fall back to the coarse classification.
        assert_eq!(
            icon_name_for_kind(FileKind::Image, "picture.xyz"),
            "image-x-generic"
        );
        assert_eq!(
            icon_name_for_kind(FileKind::Code, "module.xyz"),
            "text-x-generic"
        );
        assert_eq!(
            icon_name_for_kind(FileKind::Unknown, "no-extension"),
            "text-x-generic"
        );
        // The helper is independent of `kind_for_name` but accepts its result.
        let kind = kind_for_name("archive.weird-ext");
        assert_eq!(kind, FileKind::Unknown);
        assert_eq!(
            icon_name_for_kind(kind, "archive.weird-ext"),
            "text-x-generic"
        );
    }

    #[test]
    fn icon_name_for_kind_treats_pnm_names_as_images() {
        // NF04: the system-icon helper takes `kind_for_name`'s result. Once
        // PNM extensions are Image kinds they must fall through to the image
        // generic icon instead of the old text-x-generic (Unknown) fallback.
        for name in ["img.pbm", "img.ppm", "img.pgm", "img.pnm"] {
            let kind = kind_for_name(name);
            assert_eq!(kind, FileKind::Image, "{name}");
            assert_eq!(icon_name_for_kind(kind, name), "image-x-generic", "{name}");
        }
    }

    #[test]
    fn generic_icon_for_kind_covers_every_file_kind() {
        // Table-driven oracle for every FileKind variant (L08): a missing or
        // regressed branch would surface as a wrong icon name here.
        let cases = [
            (FileKind::Image, "image-x-generic"),
            (FileKind::Code, "text-x-generic"),
            (FileKind::Archive, "application-x-archive"),
            (FileKind::Pdf, "application-pdf"),
            (FileKind::Text, "text-x-generic"),
            (FileKind::Audio, "audio-x-generic"),
            (FileKind::Video, "video-x-generic"),
            (FileKind::Unknown, "text-x-generic"),
            (FileKind::Folder, "text-x-generic"),
            (FileKind::Symlink, "text-x-generic"),
        ];
        assert_eq!(cases.len(), 10, "all FileKind variants must be listed");
        for (kind, expected) in cases {
            assert_eq!(
                generic_icon_for_kind(kind),
                expected,
                "unexpected generic icon for {kind:?}"
            );
        }
    }

    #[test]
    fn name_variants_cover_rust_and_symlink() {
        let rust = icon_name_variants("text-rust");
        assert_eq!(rust.first().map(String::as_str), Some("text-rust"));
        assert!(rust.iter().any(|v| v == "text-x-rust"));

        let link = icon_name_variants("inode-symlink");
        assert!(link.iter().any(|v| v == "emblem-symbolic-link"));

        let zip = icon_name_variants("application-zip");
        assert_eq!(zip.first().map(String::as_str), Some("application-zip"));
    }

    #[test]
    fn name_variants_cover_reverse_rust_alias() {
        let variants = icon_name_variants("text-x-rust");
        assert_eq!(variants.first().map(String::as_str), Some("text-x-rust"));
        assert!(
            variants.iter().any(|v| v == "text-rust"),
            "the x-prefixed Rust name must fall back to text-rust: {variants:?}"
        );
    }

    #[test]
    fn name_variants_do_not_double_prefix_text_x() {
        let variants = icon_name_variants("text-x-rust");
        assert!(
            !variants.iter().any(|v| v == "text-x-x-rust"),
            "an already x-prefixed name must not gain a second x-: {variants:?}"
        );
        // The reverse Rust alias is deliberately special-cased, so the vector
        // is [primary, alias] rather than the primary alone.
        assert_eq!(
            variants,
            vec!["text-x-rust".to_string(), "text-rust".to_string()]
        );
    }

    #[test]
    fn name_variants_add_image_x_prefix_without_duplicates() {
        let variants = icon_name_variants("image-png");
        assert_eq!(variants.first().map(String::as_str), Some("image-png"));
        assert_eq!(
            variants
                .iter()
                .filter(|v| v.as_str() == "image-x-png")
                .count(),
            1,
            "image-png must gain exactly one image-x-png fallback: {variants:?}"
        );

        // An already x-prefixed name must not gain a second (or doubled) x-.
        let already_prefixed = icon_name_variants("image-x-png");
        assert_eq!(already_prefixed, vec!["image-x-png".to_string()]);
        assert!(
            !already_prefixed.iter().any(|v| v == "image-x-x-png"),
            "x-prefixed name must not be prefixed again: {already_prefixed:?}"
        );
    }

    #[test]
    fn size_candidates_prefer_exact_then_larger_then_smaller() {
        let dirs = size_dir_candidates(32);
        assert_eq!(dirs.first().map(String::as_str), Some("32"));
        assert!(dirs.iter().any(|d| d == "32x32"));
        let larger_pos = dirs.iter().position(|d| d == "48").unwrap();
        let smaller_pos = dirs.iter().position(|d| d == "24").unwrap();
        assert!(larger_pos < smaller_pos, "larger sizes must be tried first");
        assert_eq!(dirs.last().map(String::as_str), Some("scalable"));
    }

    #[test]
    fn zero_and_one_sizes_produce_identical_size_dirs() {
        // Both arguments go through `size.max(1)`, so they must expand to the
        // exact same preference ladder.
        assert_eq!(size_dir_candidates(0), size_dir_candidates(1));
    }

    #[test]
    fn set_prefer_dark_reorders_themes_and_invalidates_cache() {
        let mut resolver = SystemIconResolver::new();
        // Fixed ladder: the host's XDG_* values must not affect this test.
        resolver.themes = vec![
            "breeze".to_string(),
            "breeze-dark".to_string(),
            "hicolor".to_string(),
        ];
        let light_order = resolver.themes.clone();

        resolver.cache.insert(("icon".to_string(), 16), None);
        resolver.set_prefer_dark(true);
        assert_eq!(
            resolver.themes,
            vec!["breeze-dark", "breeze", "hicolor"],
            "the dark theme must be searched before the light one"
        );
        assert!(
            resolver.cache.is_empty(),
            "cached paths must be invalidated"
        );

        // A repeated call with the same value must leave a fresh cache alone.
        resolver.cache.insert(("icon".to_string(), 16), None);
        resolver.set_prefer_dark(true);
        assert_eq!(resolver.cache.len(), 1, "unchanged preference is a no-op");

        resolver.set_prefer_dark(false);
        assert_eq!(resolver.themes, light_order, "light order must be restored");
        assert!(resolver.cache.is_empty());

        // An explicit theme and unrelated fallbacks keep their positions.
        resolver.themes = vec![
            "custom".to_string(),
            "hicolor".to_string(),
            "breeze".to_string(),
            "breeze-dark".to_string(),
        ];
        resolver.set_prefer_dark(true);
        assert_eq!(
            resolver.themes,
            vec!["custom", "hicolor", "breeze-dark", "breeze"]
        );
    }

    #[test]
    fn set_prefer_dark_same_value_false_is_a_no_op() {
        let mut resolver = SystemIconResolver::new();
        resolver.themes = vec![
            "breeze".to_string(),
            "breeze-dark".to_string(),
            "hicolor".to_string(),
        ];
        let original = resolver.themes.clone();
        resolver.cache.insert(("icon".to_string(), 16), None);

        // A fresh resolver starts at false. Repeating false must hit the
        // early return: no reorder, no flag change, no cache invalidation.
        assert!(!resolver.prefer_dark);
        resolver.set_prefer_dark(false);
        assert_eq!(resolver.themes, original, "theme order must not change");
        assert!(!resolver.prefer_dark);
        assert_eq!(resolver.cache.len(), 1, "cache must survive a no-op");
    }

    #[test]
    fn set_prefer_dark_without_breeze_themes_is_safe() {
        let mut resolver = SystemIconResolver::new();
        resolver.themes = vec![
            "Adwaita".to_string(),
            "hicolor".to_string(),
            "custom".to_string(),
        ];
        let original = resolver.themes.clone();
        resolver.cache.insert(("icon".to_string(), 16), None);

        // `reorder_breeze_themes` returns early when either sibling is absent.
        // The flag and cache still update, but the ladder must not move or
        // panic (the old code indexed into the vector unconditionally).
        resolver.set_prefer_dark(true);
        assert_eq!(resolver.themes, original, "theme order must be untouched");
        assert!(resolver.prefer_dark);
        assert!(
            resolver.cache.is_empty(),
            "a real preference change still clears the cache"
        );
    }

    #[test]
    fn set_prefer_dark_with_only_one_breeze_sibling_is_safe() {
        // The `let (Some(light), Some(dark))` pattern in `reorder_breeze_themes`
        // bails out when either sibling is missing: no swap and no panic. The
        // flag and cache still change on a real preference toggle.
        for (tag, names) in [
            ("light-only", ["breeze", "hicolor"]),
            ("dark-only", ["breeze-dark", "hicolor"]),
        ] {
            let mut resolver = SystemIconResolver::new();
            resolver.themes = names.iter().map(|name| name.to_string()).collect();
            let original = resolver.themes.clone();
            resolver.cache.insert(("icon".to_string(), 16), None);

            resolver.set_prefer_dark(true);
            assert_eq!(
                resolver.themes, original,
                "{tag}: theme order must be untouched"
            );
            assert!(resolver.prefer_dark, "{tag}: flag must be updated");
            assert!(resolver.cache.is_empty(), "{tag}: cache must be cleared");
        }
    }

    #[test]
    fn set_prefer_dark_already_dark_order_is_not_swapped_twice() {
        let mut resolver = SystemIconResolver::new();
        resolver.themes = vec![
            "breeze-dark".to_string(),
            "breeze".to_string(),
            "hicolor".to_string(),
        ];
        let dark_order = resolver.themes.clone();

        // Dark already outranks light: the swap branch must be skipped, so a
        // repeated "prefer dark" call cannot flip the ladder back to light.
        resolver.set_prefer_dark(true);
        assert_eq!(resolver.themes, dark_order, "no double swap");
        assert!(resolver.prefer_dark);

        // Flipping to light swaps exactly once; re-enabling dark restores the
        // original order without an additional swap.
        resolver.set_prefer_dark(false);
        assert_eq!(resolver.themes, vec!["breeze", "breeze-dark", "hicolor"]);
        resolver.set_prefer_dark(true);
        assert_eq!(resolver.themes, dark_order, "order must be restored");
    }

    #[test]
    fn entry_icon_uses_directory_then_symlink_then_extension_priority() {
        // AK06: `icon_path_for_entry` used to duplicate the classification
        // owned by `icons::kind_for_entry`. It now delegates, so a change to
        // that shared priority must be visible through this test.
        let tree = TempIconTree::new("entry-priority");
        for name in ["inode-directory", "inode-symlink", "text-rust"] {
            tree.put("hicolor", "mimetypes", "16", name, "svg");
        }
        let mut resolver = fixture_resolver(&tree, &["hicolor"]);

        let cases = [
            (fixture_entry("link.rs", true, true), "inode-directory.svg"),
            (fixture_entry("link.rs", false, true), "inode-symlink.svg"),
            (fixture_entry("main.rs", false, false), "text-rust.svg"),
        ];
        for (entry, expected) in cases {
            let path = resolver
                .icon_path_for_entry(&entry, 16)
                .unwrap_or_else(|| panic!("no icon resolved for {entry:?}"));
            assert_eq!(
                path.file_name().and_then(|name| name.to_str()),
                Some(expected),
                "unexpected icon for is_dir={} is_symlink={} name={}",
                entry.is_dir,
                entry.is_symlink,
                entry.name_text
            );
        }
    }

    #[test]
    fn fixture_resolution_prefers_the_first_search_root() {
        let first = TempIconTree::new("root-first-a");
        let second = TempIconTree::new("root-first-b");
        let first_icon = first.put("hicolor", "mimetypes", "16", "text-rust", "svg");
        second.put("hicolor", "mimetypes", "16", "text-rust", "svg");

        let mut resolver = SystemIconResolver {
            cache: std::collections::HashMap::new(),
            cache_order: std::collections::VecDeque::new(),
            cache_capacity: super::ICON_CACHE_MAX_ENTRIES,
            dir_exists_cache: std::collections::HashMap::new(),
            roots: vec![first.root().to_path_buf(), second.root().to_path_buf()],
            themes: vec!["hicolor".to_string()],
            prefer_dark: false,
        };
        assert_eq!(
            resolver.icon_path_for_name("text-rust", 16),
            Some(first_icon)
        );
    }

    #[test]
    fn fixture_resolution_prefers_mimetypes_context_over_places() {
        let tree = TempIconTree::new("context-order");
        // CONTEXTS is the outer loop: a 32px icon in `mimetypes` must beat an
        // exact 16px icon in the later `places` context.
        let expected = tree.put("hicolor", "mimetypes", "32", "inode-directory", "svg");
        tree.put("hicolor", "places", "16", "inode-directory", "svg");

        let mut resolver = fixture_resolver(&tree, &["hicolor"]);
        assert_eq!(
            resolver.icon_path_for_name("inode-directory", 16),
            Some(expected)
        );
    }

    #[test]
    fn fixture_resolution_prefers_exact_size_over_scalable() {
        let tree = TempIconTree::new("exact-over-scalable");
        let expected = tree.put("hicolor", "mimetypes", "16", "text-rust", "svg");
        tree.put("hicolor", "mimetypes", "scalable", "text-rust", "svg");

        let mut resolver = fixture_resolver(&tree, &["hicolor"]);
        assert_eq!(resolver.icon_path_for_name("text-rust", 16), Some(expected));
    }

    #[test]
    fn fixture_resolution_prefers_svg_over_png() {
        let tree = TempIconTree::new("svg-over-png");
        let expected = tree.put("hicolor", "mimetypes", "16", "text-rust", "svg");
        tree.put("hicolor", "mimetypes", "16", "text-rust", "png");

        let mut resolver = fixture_resolver(&tree, &["hicolor"]);
        assert_eq!(resolver.icon_path_for_name("text-rust", 16), Some(expected));
    }

    #[test]
    fn fixture_resolution_caches_a_miss_even_after_the_file_appears() {
        let tree = TempIconTree::new("cached-miss");
        let mut resolver = fixture_resolver(&tree, &["hicolor"]);

        assert_eq!(resolver.icon_path_for_name("text-rust", 16), None);
        assert_eq!(resolver.cache.len(), 1, "the miss must be cached");

        // A later filesystem change must not be observed through the cache.
        tree.put("hicolor", "mimetypes", "16", "text-rust", "svg");
        assert_eq!(
            resolver.icon_path_for_name("text-rust", 16),
            None,
            "the cached miss must be returned without another lookup"
        );
        assert_eq!(resolver.cache.len(), 1);
    }

    #[test]
    fn resolver_caches_misses_by_name_and_size() {
        let mut resolver = SystemIconResolver::new();
        let missing = "definitely-not-a-real-icon-name-gpui-test";
        assert!(resolver.icon_path_for_name(missing, 16).is_none());
        assert_eq!(resolver.cache.len(), 1);
        assert!(resolver.icon_path_for_name(missing, 16).is_none());
        assert_eq!(resolver.cache.len(), 1, "repeat lookup must hit the cache");
        assert!(resolver.icon_path_for_name(missing, 24).is_none());
        assert_eq!(resolver.cache.len(), 2, "size is part of the cache key");
    }

    #[test]
    fn zero_size_shares_cache_key_with_one() {
        let mut resolver = SystemIconResolver::new();
        let name = "text-rust";
        let sentinel = PathBuf::from("/nonexistent-sentinel/icon.svg");
        // `icon_path_for_name` normalizes the size with `max(1)` before
        // building the `(name, size)` key, so 0 and 1 must be interchangeable.
        resolver
            .cache
            .insert((name.to_string(), 1), Some(sentinel.clone()));
        assert_eq!(resolver.icon_path_for_name(name, 0), Some(sentinel.clone()));
        assert_eq!(resolver.icon_path_for_name(name, 1), Some(sentinel));
        assert_eq!(
            resolver.cache.len(),
            1,
            "sizes 0 and 1 must resolve to the same cache key"
        );
    }

    #[test]
    fn inode_directory_resolves_on_this_host() {
        let mut resolver = SystemIconResolver::new();
        if resolver.roots().is_empty() {
            eprintln!("skip: no icon theme roots on this host");
            return;
        }
        let Some(path) = resolver.icon_path_for_name("inode-directory", 16) else {
            // A machine with no freedesktop icon theme installed is valid;
            // skip rather than fail the suite there.
            eprintln!("skip: inode-directory icon not found in any theme");
            return;
        };
        assert!(
            path.is_file(),
            "resolved icon must exist: {}",
            path.display()
        );
        assert!(
            path.to_string_lossy().contains("inode-directory"),
            "unexpected icon path: {}",
            path.display()
        );
    }

    #[test]
    fn common_file_types_resolve_on_this_host() {
        let mut resolver = SystemIconResolver::new();
        if resolver.roots().is_empty() {
            eprintln!("skip: no icon theme roots on this host");
            return;
        }
        if resolver.icon_path_for_name("inode-directory", 16).is_none() {
            eprintln!("skip: no usable icon theme on this host");
            return;
        }
        for name in [
            "text-rust",
            "application-pdf",
            "image-png",
            "application-zip",
        ] {
            let path = resolver.icon_path_for_name(name, 16);
            assert!(
                path.as_ref().is_some_and(|p| p.is_file()),
                "expected {name} to resolve, got {path:?}"
            );
        }
    }

    #[test]
    fn push_unique_path_skips_duplicates() {
        let mut paths = Vec::new();
        let candidate = PathBuf::from("/usr/share/icons");
        push_unique_path(&mut paths, candidate.clone());
        push_unique_path(&mut paths, candidate.clone());
        assert_eq!(
            paths,
            vec![candidate.clone()],
            "the same path must be pushed only once"
        );

        push_unique_path(&mut paths, PathBuf::from("/usr/local/share/icons"));
        assert_eq!(paths.len(), 2, "a distinct path must still be appended");
    }

    // --- NW06: platform-neutral OS icon provider --------------------------

    #[test]
    fn choose_icon_provider_selects_expected_kind() {
        // Pure selection table: Linux keeps Breeze; every target without an
        // available (FFI-free) native icon API falls back to bundled names.
        let cases = [
            ("linux", IconProviderKind::Freedesktop),
            ("windows", IconProviderKind::Bundled),
            ("android", IconProviderKind::Bundled),
            ("ios", IconProviderKind::Bundled),
            ("macos", IconProviderKind::Bundled),
            ("", IconProviderKind::Bundled),
            ("linux-gnu", IconProviderKind::Bundled),
        ];
        for (target, expected) in cases {
            assert_eq!(
                choose_icon_provider(target),
                expected,
                "unexpected provider for target_os={target:?}"
            );
        }
    }

    #[test]
    fn freedesktop_provider_matches_legacy_mapping() {
        // Independent oracle: a literal table of the pre-abstraction output.
        // `icon_name_for_kind` now routes through the default provider, so both
        // paths must agree for every representative kind/extension.
        let provider = FreedesktopIconProvider;
        let cases = [
            (FileKind::Folder, "anything.rs", "inode-directory"),
            (FileKind::Symlink, "link.rs", "inode-symlink"),
            (FileKind::Code, "main.rs", "text-rust"),
            (FileKind::Code, "main.RS", "text-rust"),
            (FileKind::Pdf, "paper.pdf", "application-pdf"),
            (FileKind::Image, "photo.PNG", "image-png"),
            (FileKind::Archive, "bundle.zip", "application-zip"),
            (FileKind::Video, "clip.mp4", "video-mp4"),
            (FileKind::Text, "notes.md", "text-x-markdown"),
            (FileKind::Image, "picture.xyz", "image-x-generic"),
            (FileKind::Code, "module.xyz", "text-x-generic"),
            (FileKind::Image, "img.pnm", "image-x-generic"),
            (FileKind::Unknown, "no-extension", "text-x-generic"),
            (FileKind::Unknown, ".bashrc", "text-x-generic"),
        ];
        for (kind, name, expected) in cases {
            let is_dir = kind == FileKind::Folder;
            assert_eq!(
                provider.icon_name_for(kind, extension_of(name), is_dir),
                expected,
                "provider mismatch for {kind:?} / {name}"
            );
            assert_eq!(
                icon_name_for_kind(kind, name),
                expected,
                "legacy helper must route through the default provider ({kind:?} / {name})"
            );
        }
        assert!(provider.supports_folder_icons());
    }

    #[test]
    fn extension_of_matches_the_legacy_last_dot_rule() {
        assert_eq!(extension_of("main.rs"), "rs");
        assert_eq!(extension_of("archive.tar.gz"), "gz");
        assert_eq!(extension_of("photo.PNG"), "PNG");
        assert_eq!(extension_of("no-extension"), "");
        assert_eq!(extension_of(".bashrc"), "bashrc");
        assert_eq!(extension_of(""), "");
    }

    #[test]
    fn providers_treat_is_dir_as_authoritative() {
        // A stale `kind` must not lose to an explicit directory flag.
        let freedesktop = FreedesktopIconProvider;
        let bundled = BundledIconProvider;
        assert_eq!(
            freedesktop.icon_name_for(FileKind::Code, "rs", true),
            "inode-directory"
        );
        assert_eq!(bundled.icon_name_for(FileKind::Code, "rs", true), "folder");
    }

    #[test]
    fn bundled_provider_never_panics_for_any_kind_or_extension() {
        // The stub must be total: every kind, empty/odd extensions, both
        // directory states, and a non-ASCII extension all return a name.
        let provider = BundledIconProvider;
        let kinds = [
            FileKind::Folder,
            FileKind::Symlink,
            FileKind::Image,
            FileKind::Code,
            FileKind::Archive,
            FileKind::Pdf,
            FileKind::Text,
            FileKind::Audio,
            FileKind::Video,
            FileKind::Unknown,
        ];
        let extensions = ["", "rs", "PNG", "tar.gz", "日本語", "no-dot-at-all"];
        for kind in kinds {
            for extension in extensions {
                for is_dir in [false, true] {
                    let name = provider.icon_name_for(kind, extension, is_dir);
                    assert!(
                        !name.is_empty(),
                        "empty bundled name for {kind:?} / {extension:?} / is_dir={is_dir}"
                    );
                }
            }
        }
        assert!(!provider.supports_folder_icons());
    }

    #[test]
    fn bundled_names_match_gpui_kit_icon_paths() {
        // "Same gpui-kit names" is verified against the asset paths emitted by
        // `gpui-kit-assets` for the exact `IconName`s in `icon_for_kind`.
        let cases = [
            (FileKind::Folder, "folder"),
            (FileKind::Symlink, "file-symlink"),
            (FileKind::Image, "file-image"),
            (FileKind::Code, "file-code"),
            (FileKind::Archive, "file-archive"),
            (FileKind::Pdf, "file-type"),
            (FileKind::Text, "file-text"),
            (FileKind::Audio, "file-music"),
            (FileKind::Video, "file-video-camera"),
            (FileKind::Unknown, "file"),
        ];
        assert_eq!(cases.len(), 10, "all FileKind variants must be listed");
        for (kind, name) in cases {
            assert_eq!(
                BundledIconProvider.icon_name_for(kind, "", false),
                name,
                "bundled name for {kind:?}"
            );
            let shared_path = icon_for_kind(kind).path();
            let path: &str = shared_path.as_ref();
            assert_eq!(
                path,
                format!("icons/{name}.svg"),
                "name must match the gpui-kit icon for {kind:?}"
            );
        }
    }

    #[test]
    fn provider_kind_resolves_to_stateless_providers() {
        // Object-safe dispatch through `&dyn OsIconProvider` keeps the door
        // open for an NF02-approved native provider later.
        let freedesktop = IconProviderKind::Freedesktop.provider();
        assert_eq!(
            freedesktop.icon_name_for(FileKind::Code, "rs", false),
            "text-rust"
        );
        assert!(freedesktop.supports_folder_icons());

        let bundled = IconProviderKind::Bundled.provider();
        assert_eq!(
            bundled.icon_name_for(FileKind::Code, "rs", false),
            "file-code"
        );
        assert!(!bundled.supports_folder_icons());
    }

    #[test]
    fn icon_cache_enforces_bounded_capacity_with_fifo_eviction() {
        let tree = TempIconTree::new("bounded-cache");
        let icon_a = tree.put("hicolor", "mimetypes", "16", "icon-a", "svg");
        let icon_b = tree.put("hicolor", "mimetypes", "16", "icon-b", "svg");
        let icon_c = tree.put("hicolor", "mimetypes", "16", "icon-c", "svg");

        let mut resolver = fixture_resolver(&tree, &["hicolor"]);
        resolver.cache_capacity = 2;

        assert_eq!(
            resolver.icon_path_for_name("icon-a", 16),
            Some(icon_a.clone())
        );
        assert_eq!(
            resolver.icon_path_for_name("icon-b", 16),
            Some(icon_b.clone())
        );
        assert_eq!(resolver.cache.len(), 2);
        assert_eq!(resolver.cache_order.len(), 2);

        // Inserting a third distinct entry evicts the oldest ("icon-a").
        assert_eq!(
            resolver.icon_path_for_name("icon-c", 16),
            Some(icon_c.clone())
        );
        assert_eq!(resolver.cache.len(), 2);
        assert_eq!(resolver.cache_order.len(), 2);
        assert!(!resolver.cache.contains_key(&("icon-a".to_string(), 16)));
        assert!(resolver.cache.contains_key(&("icon-b".to_string(), 16)));
        assert!(resolver.cache.contains_key(&("icon-c".to_string(), 16)));

        // Removing icon-a on disk proves it was truly evicted and re-probed.
        std::fs::remove_file(&icon_a).expect("remove evicted icon");
        assert_eq!(resolver.icon_path_for_name("icon-a", 16), None);
        assert_eq!(resolver.cache.len(), 2);
        // Removing icon-c on disk while it is still cached still returns the cached hit.
        std::fs::remove_file(&icon_c).expect("remove cached icon");
        assert_eq!(resolver.icon_path_for_name("icon-c", 16), Some(icon_c));
    }

    #[test]
    fn theme_directory_existence_is_cached_across_lookups() {
        let tree = TempIconTree::new("dir-exists-cache");
        let mut resolver = fixture_resolver(&tree, &["missing-theme", "hicolor"]);
        let fallback_icon = tree.put("hicolor", "mimetypes", "16", "text-plain", "svg");

        // First lookup probes `missing-theme` (absent) and caches `false`.
        assert_eq!(
            resolver.icon_path_for_name("text-plain", 16),
            Some(fallback_icon)
        );
        let missing_theme_dir = tree.root().join("missing-theme");
        assert_eq!(
            resolver.dir_exists_cache.get(&missing_theme_dir),
            Some(&false)
        );
        assert_eq!(
            resolver.dir_exists_cache.get(&tree.root().join("hicolor")),
            Some(&true)
        );

        // Even if `missing-theme` appears later on disk, a lookup for a new icon
        // reuses the cached directory-existence miss instead of re-statting it.
        tree.put("missing-theme", "mimetypes", "16", "text-rust", "svg");
        let hicolor_rust = tree.put("hicolor", "mimetypes", "16", "text-rust", "svg");
        assert_eq!(
            resolver.icon_path_for_name("text-rust", 16),
            Some(hicolor_rust)
        );
    }

    #[test]
    fn set_prefer_dark_clears_lookup_cache_and_eviction_queue() {
        let tree = TempIconTree::new("dark-clears-queue");
        let light = tree.put("breeze", "mimetypes", "16", "text-rust", "svg");
        let dark = tree.put("breeze-dark", "mimetypes", "16", "text-rust", "svg");

        let mut resolver = fixture_resolver(&tree, &["breeze", "breeze-dark"]);
        resolver.cache_capacity = 4;
        assert_eq!(resolver.icon_path_for_name("text-rust", 16), Some(light));
        assert_eq!(resolver.cache.len(), 1);
        assert_eq!(resolver.cache_order.len(), 1);

        resolver.set_prefer_dark(true);
        assert!(resolver.cache.is_empty());
        assert!(resolver.cache_order.is_empty());
        assert_eq!(resolver.cache_capacity, 4);
        assert_eq!(resolver.icon_path_for_name("text-rust", 16), Some(dark));
    }
}
