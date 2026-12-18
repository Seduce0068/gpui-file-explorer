// SPDX-License-Identifier: AGPL-3.0-or-later
//! XDG default-application icon lookup (`mimeapps.list` → `.desktop` `Icon=`).
//!
//! Resolves the icon of the user's configured default handler for a file's
//! extension/MIME type without FFI, D-Bus, or external crates. Resolution is
//! lazy (zero startup I/O) and bounded in memory.

use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::icons::FileKind;

/// Maximum bytes read from a single `mimeapps.list` / `.desktop` file to guard
/// against malformed or unexpectedly large files.
const MAX_XDG_FILE_BYTES: u64 = 256 * 1024;

/// Maximum number of `(extension, FileKind)` -> `Option<String>` entries kept
/// in [`DefaultAppResolver`]'s cache.
const APP_ICON_CACHE_MAX_ENTRIES: usize = 512;

/// Extension → candidate MIME types (most specific first).
static EXTENSION_MIMES: &[(&str, &[&str])] = &[
    // Documents & Office
    ("pdf", &["application/pdf"]),
    ("epub", &["application/epub+zip"]),
    (
        "docx",
        &["application/vnd.openxmlformats-officedocument.wordprocessingml.document"],
    ),
    (
        "xlsx",
        &["application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"],
    ),
    (
        "pptx",
        &["application/vnd.openxmlformats-officedocument.presentationml.presentation"],
    ),
    ("doc", &["application/msword"]),
    ("xls", &["application/vnd.ms-excel"]),
    ("ppt", &["application/vnd.ms-powerpoint"]),
    ("odt", &["application/vnd.oasis.opendocument.text"]),
    ("ods", &["application/vnd.oasis.opendocument.spreadsheet"]),
    ("odp", &["application/vnd.oasis.opendocument.presentation"]),
    // Images
    ("png", &["image/png"]),
    ("jpg", &["image/jpeg"]),
    ("jpeg", &["image/jpeg"]),
    ("gif", &["image/gif"]),
    ("bmp", &["image/bmp"]),
    ("webp", &["image/webp"]),
    ("svg", &["image/svg+xml"]),
    ("ico", &["image/vnd.microsoft.icon", "image/x-icon"]),
    ("tif", &["image/tiff"]),
    ("tiff", &["image/tiff"]),
    ("avif", &["image/avif"]),
    // Audio
    ("mp3", &["audio/mpeg"]),
    ("flac", &["audio/flac"]),
    ("wav", &["audio/x-wav", "audio/wav"]),
    ("ogg", &["audio/ogg", "audio/x-vorbis+ogg"]),
    ("oga", &["audio/ogg"]),
    ("m4a", &["audio/mp4"]),
    ("aac", &["audio/aac", "audio/mp4"]),
    ("opus", &["audio/opus", "audio/ogg"]),
    // Video
    ("mp4", &["video/mp4"]),
    ("m4v", &["video/mp4"]),
    ("mkv", &["video/x-matroska"]),
    ("avi", &["video/x-msvideo"]),
    ("mov", &["video/quicktime"]),
    ("webm", &["video/webm"]),
    // Archives & Packages
    ("zip", &["application/zip"]),
    ("tar", &["application/x-tar"]),
    ("gz", &["application/gzip", "application/x-compressed-tar"]),
    ("tgz", &["application/x-compressed-tar", "application/gzip"]),
    ("xz", &["application/x-xz", "application/x-compressed-tar"]),
    ("txz", &["application/x-compressed-tar", "application/x-xz"]),
    ("bz2", &["application/x-bzip", "application/x-bzip2"]),
    ("tbz2", &["application/x-bzip-compressed-tar"]),
    ("7z", &["application/x-7z-compressed"]),
    ("rar", &["application/vnd.rar", "application/x-rar"]),
    ("zst", &["application/zstd"]),
    ("deb", &["application/vnd.debian.binary-package"]),
    ("rpm", &["application/x-rpm"]),
    ("iso", &["application/x-cd-image"]),
    // Web, Code & Text
    ("html", &["text/html"]),
    ("htm", &["text/html"]),
    ("css", &["text/css", "text/plain"]),
    (
        "js",
        &["application/javascript", "text/javascript", "text/plain"],
    ),
    (
        "mjs",
        &["application/javascript", "text/javascript", "text/plain"],
    ),
    (
        "cjs",
        &["application/javascript", "text/javascript", "text/plain"],
    ),
    ("ts", &["text/x-typescript", "text/plain"]),
    ("tsx", &["text/x-typescript", "text/plain"]),
    ("rs", &["text/rust", "text/x-rust", "text/plain"]),
    ("py", &["text/x-python", "text/plain"]),
    ("rb", &["application/x-ruby", "text/x-ruby", "text/plain"]),
    (
        "sh",
        &[
            "application/x-shellscript",
            "text/x-shellscript",
            "text/plain",
        ],
    ),
    ("bash", &["application/x-shellscript", "text/plain"]),
    ("zsh", &["application/x-shellscript", "text/plain"]),
    ("fish", &["application/x-shellscript", "text/plain"]),
    ("c", &["text/x-csrc", "text/plain"]),
    ("h", &["text/x-chdr", "text/plain"]),
    ("cpp", &["text/x-c++src", "text/plain"]),
    ("hpp", &["text/x-c++hdr", "text/plain"]),
    ("go", &["text/x-go", "text/plain"]),
    ("java", &["text/x-java", "text/plain"]),
    ("sql", &["application/sql", "text/x-sql", "text/plain"]),
    ("xml", &["application/xml", "text/xml", "text/plain"]),
    ("json", &["application/json", "text/plain"]),
    ("yaml", &["application/x-yaml", "text/yaml", "text/plain"]),
    ("yml", &["application/x-yaml", "text/yaml", "text/plain"]),
    ("toml", &["application/toml", "text/plain"]),
    ("csv", &["text/csv", "text/plain"]),
    ("md", &["text/markdown", "text/plain"]),
    ("markdown", &["text/markdown", "text/plain"]),
    ("txt", &["text/plain"]),
    ("log", &["text/x-log", "text/plain"]),
    ("diff", &["text/x-patch", "text/plain"]),
    ("patch", &["text/x-patch", "text/plain"]),
];

/// Parsed XDG MIME association tables merged across the spec precedence ladder.
#[derive(Debug, Default)]
struct MimeAssociations {
    /// MIME type → ordered candidate `.desktop` IDs from `[Default Applications]`.
    defaults: HashMap<String, Vec<String>>,
    /// MIME type → ordered candidate `.desktop` IDs from `[Added Associations]`
    /// and `[MIME Cache]` (used only when `[Default Applications]` has no
    /// installed match).
    added: HashMap<String, Vec<String>>,
    /// MIME type → `.desktop` IDs explicitly removed by `[Removed Associations]`.
    removed: HashMap<String, HashSet<String>>,
}

/// Lazily-initialized XDG default-application icon resolver.
#[derive(Debug)]
pub(super) struct DefaultAppResolver {
    mimeapps_files: Vec<PathBuf>,
    app_dirs: Vec<PathBuf>,
    loaded: bool,
    associations: MimeAssociations,
    /// `(lowercase extension, kind_tag)` -> resolved `Icon=` value (name or path).
    icon_cache: HashMap<(String, u8), Option<String>>,
    icon_cache_order: VecDeque<(String, u8)>,
    /// `.desktop` ID -> parsed `Icon=` value (or `None` if missing / no `Icon=`).
    desktop_icon_cache: HashMap<String, Option<String>>,
}

impl DefaultAppResolver {
    /// Build a resolver configured from standard XDG environment variables.
    /// Does not perform any filesystem I/O until the first lookup.
    pub(super) fn new() -> Self {
        let desktops = parse_xdg_desktops(&env::var("XDG_CURRENT_DESKTOP").unwrap_or_default());

        let config_home = dirs::config_dir();
        let data_home = dirs::data_local_dir();
        let data_dirs = xdg_data_dirs(data_home.as_deref());

        let mut mimeapps_files = Vec::new();
        // 1. $XDG_CONFIG_HOME/<desktop>-mimeapps.list, then mimeapps.list
        if let Some(ref cfg) = config_home {
            for desktop in &desktops {
                push_unique(
                    &mut mimeapps_files,
                    cfg.join(format!("{desktop}-mimeapps.list")),
                );
            }
            push_unique(&mut mimeapps_files, cfg.join("mimeapps.list"));
        }
        // 2. /etc/xdg/<desktop>-mimeapps.list, then mimeapps.list
        for desktop in &desktops {
            push_unique(
                &mut mimeapps_files,
                PathBuf::from(format!("/etc/xdg/{desktop}-mimeapps.list")),
            );
        }
        push_unique(&mut mimeapps_files, PathBuf::from("/etc/xdg/mimeapps.list"));

        // 3. $XDG_DATA_HOME/applications/...
        if let Some(ref data) = data_home {
            let apps = data.join("applications");
            for desktop in &desktops {
                push_unique(
                    &mut mimeapps_files,
                    apps.join(format!("{desktop}-mimeapps.list")),
                );
            }
            push_unique(&mut mimeapps_files, apps.join("mimeapps.list"));
            push_unique(&mut mimeapps_files, apps.join("mimeinfo.cache"));
        }

        // 4. $XDG_DATA_DIRS/applications/... (including Flatpak exports)
        for dir in &data_dirs {
            let apps = dir.join("applications");
            for desktop in &desktops {
                push_unique(
                    &mut mimeapps_files,
                    apps.join(format!("{desktop}-mimeapps.list")),
                );
            }
            push_unique(&mut mimeapps_files, apps.join("mimeapps.list"));
            push_unique(&mut mimeapps_files, apps.join("defaults.list"));
            push_unique(&mut mimeapps_files, apps.join("mimeinfo.cache"));
        }

        let mut app_dirs = Vec::new();
        if let Some(ref data) = data_home {
            push_unique(&mut app_dirs, data.join("applications"));
        }
        for dir in data_dirs {
            push_unique(&mut app_dirs, dir.join("applications"));
        }

        Self::from_paths(mimeapps_files, app_dirs)
    }

    /// Deterministic constructor for tests using explicit paths.
    pub(super) fn from_paths(mimeapps_files: Vec<PathBuf>, app_dirs: Vec<PathBuf>) -> Self {
        Self {
            mimeapps_files,
            app_dirs,
            loaded: false,
            associations: MimeAssociations::default(),
            icon_cache: HashMap::new(),
            icon_cache_order: VecDeque::new(),
            desktop_icon_cache: HashMap::new(),
        }
    }

    /// Return the `Icon=` value (theme icon name or absolute path) of the
    /// default application for a regular file, if one is configured and found.
    pub(super) fn icon_name_for_file(&mut self, kind: FileKind, extension: &str) -> Option<String> {
        if matches!(kind, FileKind::Folder | FileKind::Symlink) {
            return None;
        }
        let ext_lower = extension.to_ascii_lowercase();
        let cache_key = (ext_lower.clone(), kind_tag(kind));
        if let Some(cached) = self.icon_cache.get(&cache_key) {
            return cached.clone();
        }

        self.ensure_loaded();

        let mimes = mime_candidates(&ext_lower, kind);
        let mut resolved = None;
        'outer: for mime in mimes {
            let candidates = self.desktop_candidates_for_mime(mime);
            for desktop_id in candidates {
                if let Some(icon) = self.icon_for_desktop_id(&desktop_id) {
                    resolved = Some(icon);
                    break 'outer;
                }
            }
        }

        self.insert_icon_cache(cache_key, resolved.clone());
        resolved
    }

    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        for path in &self.mimeapps_files {
            if let Some(content) = read_bounded_utf8(path) {
                parse_mimeapps_into(&content, &mut self.associations);
            }
        }
    }

    fn desktop_candidates_for_mime(&self, mime: &str) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(list) = self.associations.defaults.get(mime) {
            for id in list {
                if !out.iter().any(|existing| existing == id) {
                    out.push(id.clone());
                }
            }
        }
        let removed = self.associations.removed.get(mime);
        if let Some(list) = self.associations.added.get(mime) {
            for id in list {
                if removed.is_some_and(|set| set.contains(id)) {
                    continue;
                }
                if !out.iter().any(|existing| existing == id) {
                    out.push(id.clone());
                }
            }
        }
        out
    }

    fn icon_for_desktop_id(&mut self, desktop_id: &str) -> Option<String> {
        if let Some(cached) = self.desktop_icon_cache.get(desktop_id) {
            return cached.clone();
        }
        let icon = self
            .find_desktop_file(desktop_id)
            .and_then(|path| read_bounded_utf8(&path))
            .and_then(|content| parse_desktop_icon(&content));
        if self.desktop_icon_cache.len() < APP_ICON_CACHE_MAX_ENTRIES {
            self.desktop_icon_cache
                .insert(desktop_id.to_string(), icon.clone());
        }
        icon
    }

    fn find_desktop_file(&self, desktop_id: &str) -> Option<PathBuf> {
        if !is_safe_desktop_id(desktop_id) {
            return None;
        }
        for dir in &self.app_dirs {
            let direct = dir.join(desktop_id);
            if direct.is_file() {
                return Some(direct);
            }
            // Desktop Entry Spec: vendor prefix `-` may map to subdirectories
            // (e.g., `org-app.desktop` -> `org/app.desktop`).
            if let Some((prefix, rest)) = desktop_id.split_once('-') {
                if is_safe_path_segment(prefix) && is_safe_desktop_id(rest) {
                    let nested = dir.join(prefix).join(rest);
                    if nested.is_file() {
                        return Some(nested);
                    }
                }
            }
        }
        None
    }

    fn insert_icon_cache(&mut self, key: (String, u8), value: Option<String>) {
        if let Some(slot) = self.icon_cache.get_mut(&key) {
            *slot = value;
            return;
        }
        while self.icon_cache.len() >= APP_ICON_CACHE_MAX_ENTRIES {
            if let Some(oldest) = self.icon_cache_order.pop_front() {
                self.icon_cache.remove(&oldest);
            } else {
                self.icon_cache.clear();
                break;
            }
        }
        self.icon_cache_order.push_back(key.clone());
        self.icon_cache.insert(key, value);
    }
}

/// Candidate MIME types for a lowercased extension and [`FileKind`].
pub(super) fn mime_candidates(ext_lower: &str, kind: FileKind) -> Vec<&'static str> {
    let mut out = Vec::new();
    if !ext_lower.is_empty() {
        if let Some((_, mimes)) = EXTENSION_MIMES.iter().find(|(ext, _)| *ext == ext_lower) {
            out.extend_from_slice(mimes);
        }
    }
    let fallback = match kind {
        FileKind::Pdf => Some("application/pdf"),
        FileKind::Text | FileKind::Code => Some("text/plain"),
        _ => None,
    };
    if let Some(mime) = fallback {
        if !out.contains(&mime) {
            out.push(mime);
        }
    }
    out
}

/// Parse one `mimeapps.list` / `defaults.list` / `mimeinfo.cache` file into
/// `associations`, preserving earlier (higher-precedence) entries first.
fn parse_mimeapps_into(content: &str, associations: &mut MimeAssociations) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        Other,
        Default,
        Added,
        Removed,
    }

    let mut section = Section::Other;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = match line {
                "[Default Applications]" => Section::Default,
                "[Added Associations]" | "[MIME Cache]" => Section::Added,
                "[Removed Associations]" => Section::Removed,
                _ => Section::Other,
            };
            continue;
        }
        if section == Section::Other {
            continue;
        }
        let Some((mime, values)) = line.split_once('=') else {
            continue;
        };
        let mime = mime.trim();
        if mime.is_empty() || !mime.contains('/') {
            continue;
        }
        for raw_id in values.split(';') {
            let id = raw_id.trim();
            if !is_safe_desktop_id(id) {
                continue;
            }
            match section {
                Section::Default => {
                    let list = associations.defaults.entry(mime.to_string()).or_default();
                    if !list.iter().any(|existing| existing == id) {
                        list.push(id.to_string());
                    }
                }
                Section::Added => {
                    let list = associations.added.entry(mime.to_string()).or_default();
                    if !list.iter().any(|existing| existing == id) {
                        list.push(id.to_string());
                    }
                }
                Section::Removed => {
                    associations
                        .removed
                        .entry(mime.to_string())
                        .or_default()
                        .insert(id.to_string());
                }
                Section::Other => {}
            }
        }
    }
}

/// Extract `Icon=` from the `[Desktop Entry]` section of a `.desktop` file.
/// Returns `None` if `Hidden=true` or if `Icon=` is absent/empty.
pub(super) fn parse_desktop_icon(content: &str) -> Option<String> {
    let mut in_desktop_entry = false;
    let mut icon: Option<String> = None;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if in_desktop_entry {
                break;
            }
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if key == "Hidden" && value.eq_ignore_ascii_case("true") {
            return None;
        }
        if key == "Icon" && !value.is_empty() && !value.contains('\0') {
            icon = Some(value.to_string());
        }
    }
    icon
}

fn is_safe_desktop_id(id: &str) -> bool {
    !id.is_empty()
        && id.ends_with(".desktop")
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && !id.contains('\0')
}

fn is_safe_path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains('/')
        && !segment.contains('\\')
        && !segment.contains('\0')
}

pub(super) fn parse_xdg_desktops(raw: &str) -> Vec<String> {
    raw.split(':')
        .map(|part| part.trim().to_ascii_lowercase())
        .filter(|part| is_safe_path_segment(part))
        .collect()
}

fn read_bounded_utf8(path: &Path) -> Option<String> {
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .ok()?
    };
    #[cfg(not(unix))]
    let file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut buf = Vec::new();
    file.take(MAX_XDG_FILE_BYTES).read_to_end(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn xdg_data_dirs(data_home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = data_home {
        push_unique(&mut dirs, home.join("flatpak/exports/share"));
    }
    push_unique(&mut dirs, PathBuf::from("/var/lib/flatpak/exports/share"));
    match env::var("XDG_DATA_DIRS") {
        Ok(val) if !val.is_empty() => {
            for part in val.split(':').filter(|part| !part.is_empty()) {
                push_unique(&mut dirs, PathBuf::from(part));
            }
        }
        _ => {
            push_unique(&mut dirs, PathBuf::from("/usr/local/share"));
            push_unique(&mut dirs, PathBuf::from("/usr/share"));
        }
    }
    dirs
}

fn push_unique(paths: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !paths.iter().any(|existing| existing == &candidate) {
        paths.push(candidate);
    }
}

fn kind_tag(kind: FileKind) -> u8 {
    match kind {
        FileKind::Folder => 0,
        FileKind::Symlink => 1,
        FileKind::Image => 2,
        FileKind::Code => 3,
        FileKind::Archive => 4,
        FileKind::Pdf => 5,
        FileKind::Text => 6,
        FileKind::Audio => 7,
        FileKind::Video => 8,
        FileKind::Unknown => 9,
    }
}
