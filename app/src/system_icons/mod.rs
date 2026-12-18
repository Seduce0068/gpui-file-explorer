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
use std::path::{Path, PathBuf};

mod default_app;
use default_app::DefaultAppResolver;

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
const APP_CONTEXTS: [&str; 4] = ["apps", "mimetypes", "places", "emblems"];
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
    /// Whether regular files resolve the icon of their XDG default handler
    /// (`mimeapps.list` -> `.desktop` `Icon=`) before falling back to MIME
    /// icons.
    prefer_default_app_icons: bool,
    /// Lazily-loaded XDG default-application resolver.
    default_app: DefaultAppResolver,
    /// Legacy pixmap directories checked when a `.desktop` `Icon=` name is not
    /// present in any freedesktop icon theme.
    pixmap_dirs: Vec<PathBuf>,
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
fn is_safe_theme_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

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
    if let Some(name) = explicit.filter(|name| is_safe_theme_name(name)) {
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
            push_unique_path(&mut roots, local_data.join("flatpak/exports/share/icons"));
        }
        push_unique_path(
            &mut roots,
            PathBuf::from("/var/lib/flatpak/exports/share/icons"),
        );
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
            prefer_default_app_icons: true,
            default_app: DefaultAppResolver::new(),
            pixmap_dirs: vec![
                PathBuf::from("/usr/share/pixmaps"),
                PathBuf::from("/usr/local/share/pixmaps"),
            ],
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
    /// Toggle whether regular files prefer the icon of their configured XDG
    /// default application before falling back to freedesktop MIME-type icons.
    pub fn set_prefer_default_app_icons(&mut self, prefer: bool) {
        self.prefer_default_app_icons = prefer;
    }

    pub fn icon_path_for_entry(&mut self, entry: &Entry, size: u32) -> Option<PathBuf> {
        // Delegate the state classification to `icons::kind_for_entry` so the
        // directory > symlink > extension priority has a single source of
        // truth (AK06). `icon_name_for_kind` derives its `is_dir` argument from
        // the resulting `FileKind`, preserving the previous output exactly.
        let kind = kind_for_entry(entry);
        if self.prefer_default_app_icons && !matches!(kind, FileKind::Folder | FileKind::Symlink) {
            let ext = extension_of(&entry.name_text);
            if let Some(app_icon) = self.default_app.icon_name_for_file(kind, ext) {
                if let Some(path) = self.icon_path_for_app_icon(&app_icon, size) {
                    return Some(path);
                }
            }
        }
        let name = icon_name_for_kind(kind, &entry.name_text);
        self.icon_path_for_name(name, size)
    }

    /// Resolve an application `Icon=` value from a `.desktop` file: absolute
    /// paths are returned directly if present, otherwise theme lookup searches
    /// `apps` first and falls back to `/usr/share/pixmaps`.
    pub fn icon_path_for_app_icon(&mut self, icon: &str, size: u32) -> Option<PathBuf> {
        let icon_path = Path::new(icon);
        if icon_path.is_absolute() {
            return icon_path.is_file().then(|| icon_path.to_path_buf());
        }
        if icon.is_empty() || icon.contains('/') || icon.contains('\\') || icon.contains("..") {
            return None;
        }
        let size = size.max(1);
        let key = (format!("app:{icon}"), size);
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }
        let theme_name = strip_icon_extension(icon);
        let mut found = self.search_themes(theme_name, size, &APP_CONTEXTS);
        if found.is_none() {
            found = self.search_pixmaps(icon);
        }
        self.insert_cache_entry(key, found.clone());
        found
    }

    fn search_pixmaps(&self, icon: &str) -> Option<PathBuf> {
        if icon.contains('/') || icon.contains('\\') || icon.contains("..") {
            return None;
        }
        for dir in &self.pixmap_dirs {
            let direct = dir.join(icon);
            if direct.is_file() {
                return Some(direct);
            }
            for ext in EXTENSIONS {
                let candidate = dir.join(format!("{icon}.{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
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

        let found = self.search_themes(name, size, &CONTEXTS);
        self.insert_cache_entry(key, found.clone());
        found
    }

    fn search_themes(&mut self, name: &str, size: u32, contexts: &[&str]) -> Option<PathBuf> {
        let variants = icon_name_variants(name);
        let size_dirs = size_dir_candidates(size);

        for root in &self.roots {
            for theme in &self.themes {
                let theme_dir = root.join(theme);
                if !cached_is_dir(&mut self.dir_exists_cache, theme_dir.clone()) {
                    continue;
                }
                for context in contexts {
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
                                    return Some(candidate);
                                }
                            }
                        }
                    }
                }
            }
        }
        None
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

/// Strip a trailing `.svg`, `.png`, or `.xpm` suffix from a relative `.desktop`
/// `Icon=` value (checking UTF-8 char boundaries) before querying icon themes.
fn strip_icon_extension(icon: &str) -> &str {
    for suffix in [".svg", ".png", ".xpm"] {
        if icon.len() > suffix.len() {
            let split = icon.len() - suffix.len();
            if icon.is_char_boundary(split) && icon[split..].eq_ignore_ascii_case(suffix) {
                return &icon[..split];
            }
        }
    }
    icon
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
mod tests;
