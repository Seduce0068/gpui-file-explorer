// SPDX-License-Identifier: AGPL-3.0-or-later
//! Zero-dependency GitHub Releases updater with SHA-256 verification and
//! atomic self-replacement.
//!
//! Uses `curl` with strict HTTPS / TLS 1.2 flags (including redirect
//! enforcement) and an explicit host/path allowlist so no extra HTTP crates
//! are pulled into the dependency graph.

use std::cmp::Ordering;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Whether self-update is supported on the current OS and CPU architecture.
#[allow(dead_code)]
pub const PLATFORM_SUPPORTED: bool = cfg!(all(target_os = "linux", target_arch = "x86_64"));
/// GitHub Releases API endpoint for this repository.
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/Seduce0068/gpui-file-explorer/releases/latest";
/// Allowed download URL prefix for release assets.
pub const ALLOWED_DOWNLOAD_PREFIX: &str =
    "https://github.com/Seduce0068/gpui-file-explorer/releases/download/";
/// Release asset name for the Linux x86_64 binary.
pub const LINUX_ASSET_NAME: &str = "gpui-file-explorer-linux-x86_64";
/// Release checksums manifest asset name.
pub const SHA256SUMS_ASSET_NAME: &str = "SHA256SUMS";
const MAX_META_BYTES: u64 = 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 128 * 1024 * 1024;

/// State/result of a release check or self-update attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    /// Current binary is already up to date.
    UpToDate {
        /// Latest reported version tag.
        latest: String,
    },
    /// A newer verified release is available for installation.
    Available {
        /// Latest version tag (e.g. `v0.2.0`).
        version: String,
        /// Verified HTTPS download URL for the binary asset.
        asset_url: String,
        /// Expected lowercase hex SHA-256 digest from `SHA256SUMS`.
        sha256: String,
    },
    /// Update installed atomically; restart to run the new version.
    Installed {
        /// Installed version tag.
        version: String,
    },
    /// Check or installation failed.
    Error(String),
}

/// Validates that a download URL belongs strictly to this repository's
/// GitHub Releases download prefix over HTTPS.
pub fn is_allowed_download_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix(ALLOWED_DOWNLOAD_PREFIX) else {
        return false;
    };
    if rest.is_empty()
        || rest.starts_with('/')
        || rest.ends_with('/')
        || rest.contains("//")
        || rest.contains("..")
        || rest.contains('\\')
        || rest.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '?' | '#' | '@' | '[' | ']' | '{' | '}')
        })
    {
        return false;
    }
    let lower = rest.to_ascii_lowercase();
    if lower.contains("%2e")
        || lower.contains("%2f")
        || lower.contains("%5c")
        || lower.contains("%00")
    {
        return false;
    }
    let mut segments = 0usize;
    for segment in rest.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return false;
        }
        segments += 1;
    }
    segments >= 2
}

/// Parsed semantic version with optional pre-release identifiers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemVer {
    /// Major version number.
    pub major: u64,
    /// Minor version number.
    pub minor: u64,
    /// Patch version number.
    pub patch: u64,
    /// Dot-separated pre-release identifiers (empty for stable releases).
    pub prerelease: Vec<String>,
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(
                || match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
                    (true, true) => Ordering::Equal,
                    (true, false) => Ordering::Greater,
                    (false, true) => Ordering::Less,
                    (false, false) => {
                        for (a, b) in self.prerelease.iter().zip(other.prerelease.iter()) {
                            let ord = match (a.parse::<u64>(), b.parse::<u64>()) {
                                (Ok(na), Ok(nb)) => na.cmp(&nb),
                                (Ok(_), Err(_)) => Ordering::Less,
                                (Err(_), Ok(_)) => Ordering::Greater,
                                (Err(_), Err(_)) => a.cmp(b),
                            };
                            if ord != Ordering::Equal {
                                return ord;
                            }
                        }
                        self.prerelease.len().cmp(&other.prerelease.len())
                    }
                },
            )
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Parses a `vX.Y.Z` or `X.Y.Z` semantic version (with optional pre-release
/// and build metadata). Rejects repeated `v` prefixes such as `vv1.2.3`.
pub fn parse_semver(version: &str) -> Option<SemVer> {
    let trimmed = version.trim();
    let without_v = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let without_build = without_v.split('+').next().unwrap_or(without_v);
    let (core, pre_raw) = match without_build.split_once('-') {
        Some((c, p)) if !p.is_empty() => (c, Some(p)),
        Some(_) => return None,
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let prerelease = match pre_raw {
        Some(raw) => {
            let ids: Vec<String> = raw.split('.').map(str::to_string).collect();
            if ids.iter().any(String::is_empty) {
                return None;
            }
            ids
        }
        None => Vec::new(),
    };
    Some(SemVer {
        major,
        minor,
        patch,
        prerelease,
    })
}

/// Returns `true` when `latest` is strictly newer than `current`.
#[cfg(test)]
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Extracts the expected lowercase hex SHA-256 digest for `asset_name` from a
/// standard `SHA256SUMS` file.
///
/// Malformed lines are skipped; only exact filename matches are accepted.
pub fn parse_sha256_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(digest) = parts.next() else {
            continue;
        };
        let Some(raw_token) = parts.next() else {
            continue;
        };
        let file_token = raw_token.strip_prefix('*').unwrap_or(raw_token);
        if file_token == asset_name && is_sha256_hex(digest) {
            return Some(digest.to_ascii_lowercase());
        }
    }
    None
}

/// Next step derived from release metadata alone (no network or disk I/O).
#[derive(Debug, PartialEq, Eq)]
enum ReleaseDecision {
    /// Latest release is not newer than the running version.
    UpToDate { latest: String },
    /// A newer release exists; its checksums manifest still has to be read.
    NeedsChecksum {
        version: String,
        asset_url: String,
        sums_url: String,
    },
}

/// Checks the latest GitHub Release and returns the resulting [`UpdateStatus`].
///
/// Why not wired: no menu/settings entry calls this yet, so it stays dead code
/// until the update UI lands. The decision rules live in [`decide_update`] and
/// [`available_update`] so they can be tested without network access.
#[allow(dead_code)]
pub fn check_for_update(current_version: &str) -> UpdateStatus {
    if !PLATFORM_SUPPORTED {
        return UpdateStatus::Error("自動更新は Linux x86_64 のみ対応しています".to_string());
    }
    let body = match fetch_https_text(RELEASES_API_URL, MAX_META_BYTES) {
        Ok(text) => text,
        Err(err) => return UpdateStatus::Error(err),
    };
    let parsed: serde_json::Value = match serde_json::from_str(&body) {
        Ok(value) => value,
        Err(err) => return UpdateStatus::Error(format!("リリース情報解析失敗: {err}")),
    };
    match decide_update(current_version, &parsed) {
        Ok(ReleaseDecision::UpToDate { latest }) => UpdateStatus::UpToDate { latest },
        Ok(ReleaseDecision::NeedsChecksum {
            version,
            asset_url,
            sums_url,
        }) => match fetch_https_text(&sums_url, MAX_META_BYTES) {
            Ok(sums_text) => available_update(&version, &asset_url, &sums_text),
            Err(err) => UpdateStatus::Error(format!("SHA256SUMS 取得失敗: {err}")),
        },
        Err(err) => UpdateStatus::Error(err),
    }
}

/// Decides whether a newer release must be installed from parsed release JSON.
///
/// Only assets whose download URL passes [`is_allowed_download_url`] are
/// considered, so a tampered manifest cannot redirect the updater.
fn decide_update(
    current_version: &str,
    release: &serde_json::Value,
) -> Result<ReleaseDecision, String> {
    let Some(tag) = release.get("tag_name").and_then(|v| v.as_str()) else {
        return Err("tag_name が見つかりません".to_string());
    };
    let Some(current_ver) = parse_semver(current_version) else {
        return Err(format!("現在バージョン形式が不正です: {current_version}"));
    };
    let Some(latest_ver) = parse_semver(tag) else {
        return Err(format!("最新タグ形式が不正です: {tag}"));
    };
    if latest_ver <= current_ver {
        return Ok(ReleaseDecision::UpToDate {
            latest: tag.to_string(),
        });
    }

    let Some(assets) = release.get("assets").and_then(|v| v.as_array()) else {
        return Err("リリースアセットが見つかりません".to_string());
    };

    let find_url = |name: &str| {
        assets.iter().find_map(|asset| {
            if asset.get("name").and_then(|v| v.as_str()) == Some(name) {
                asset
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .filter(|u| is_allowed_download_url(u))
                    .map(str::to_string)
            } else {
                None
            }
        })
    };

    let Some(asset_url) = find_url(LINUX_ASSET_NAME) else {
        return Err(format!("{LINUX_ASSET_NAME} がリリースにありません"));
    };
    let Some(sums_url) = find_url(SHA256SUMS_ASSET_NAME) else {
        return Err("SHA256SUMS がリリースにありません".to_string());
    };

    Ok(ReleaseDecision::NeedsChecksum {
        version: tag.to_string(),
        asset_url,
        sums_url,
    })
}

/// Resolves the expected digest for the binary from the `SHA256SUMS` text.
fn available_update(version: &str, asset_url: &str, sums_text: &str) -> UpdateStatus {
    match parse_sha256_for_asset(sums_text, LINUX_ASSET_NAME) {
        Some(sha256) => UpdateStatus::Available {
            version: version.to_string(),
            asset_url: asset_url.to_string(),
            sha256,
        },
        None => UpdateStatus::Error("対象バイナリの SHA-256 が見つかりません".to_string()),
    }
}

/// Downloads, verifies SHA-256, and atomically replaces the current executable.
///
/// Why not wired: no menu/settings entry calls this yet, so it stays dead code
/// until the update UI lands. The verification/replacement step is split into
/// [`verify_and_replace`] so it can be exercised against a temporary directory.
#[allow(dead_code)]
pub fn install_update(version: &str, asset_url: &str, expected_sha256: &str) -> UpdateStatus {
    if !PLATFORM_SUPPORTED {
        return UpdateStatus::Error("自動更新は Linux x86_64 のみ対応しています".to_string());
    }
    if let Err(err) = validate_install_request(asset_url, expected_sha256) {
        return UpdateStatus::Error(err);
    }
    let exe_path = match std::env::current_exe() {
        Ok(path) => path,
        Err(err) => return UpdateStatus::Error(format!("実行パス取得失敗: {err}")),
    };
    let Some(install_dir) = exe_path.parent() else {
        return UpdateStatus::Error("設置先ディレクトリが不明です".to_string());
    };
    let temp_path = match create_exclusive_temp_path(install_dir, ".gpui-file-explorer.update") {
        Ok(path) => path,
        Err(err) => return UpdateStatus::Error(err),
    };

    if let Err(err) = download_https_file(asset_url, &temp_path, MAX_BINARY_BYTES) {
        let _ = fs::remove_file(&temp_path);
        return UpdateStatus::Error(err);
    }

    if let Err(err) = verify_and_replace(&temp_path, &exe_path, expected_sha256) {
        let _ = fs::remove_file(&temp_path);
        return UpdateStatus::Error(err);
    }
    // Best-effort durability: the binary is already replaced, so a parent
    // directory sync failure must not turn a completed update into an error.
    let _ = sync_parent_dir(install_dir);

    UpdateStatus::Installed {
        version: version.to_string(),
    }
}

/// Rejects untrusted download URLs and malformed digests before any I/O.
fn validate_install_request(asset_url: &str, expected_sha256: &str) -> Result<(), String> {
    if !is_allowed_download_url(asset_url) {
        return Err("許可されていないダウンロード URL です".to_string());
    }
    if !is_sha256_hex(expected_sha256) {
        return Err("SHA-256 形式が不正です".to_string());
    }
    Ok(())
}

/// Whether `digest` is exactly 64 ASCII hex characters.
fn is_sha256_hex(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Case-insensitive digest comparison; manifests may use uppercase hex.
fn digests_match(expected: &str, actual: &str) -> bool {
    actual.eq_ignore_ascii_case(expected)
}

/// Verifies `downloaded` and atomically renames it over `target`.
///
/// On error `target` is left untouched and `downloaded` stays in place for the
/// caller to remove.
fn verify_and_replace(
    downloaded: &Path,
    target: &Path,
    expected_sha256: &str,
) -> Result<(), String> {
    let actual_sha = compute_sha256(downloaded)?;
    if !digests_match(expected_sha256, &actual_sha) {
        return Err("SHA-256 検証に失敗しました（更新中止）".to_string());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(downloaded, fs::Permissions::from_mode(0o755))
            .map_err(|err| format!("実行権限付与失敗: {err}"))?;
    }

    File::open(downloaded)
        .and_then(|f| f.sync_all())
        .map_err(|err| format!("同期失敗: {err}"))?;

    fs::rename(downloaded, target).map_err(|err| format!("バイナリ置換失敗: {err}"))
}

fn create_exclusive_temp_path(dir: &Path, prefix: &str) -> Result<PathBuf, String> {
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for attempt in 0..8u32 {
        let candidate = dir.join(format!("{prefix}.{pid}.{nanos}.{attempt}.tmp"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("一時ファイル作成失敗: {err}")),
        }
    }
    Err("一時ファイルの作成に失敗しました".to_string())
}

fn sync_parent_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

fn strip_ansi_and_control(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            match chars.peek().copied() {
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '\x07' {
                            break;
                        }
                        if c == '\x1b' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) => {
                    chars.next();
                }
                None => {}
            }
            continue;
        }
        if !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

fn truncate_stderr(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let line = text.lines().next().unwrap_or("");
    let cleaned = strip_ansi_and_control(line);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        let clipped: String = trimmed.chars().take(120).collect();
        format!(": {clipped}")
    }
}

fn build_fetch_curl_args(url: &str, max_bytes: u64) -> Vec<String> {
    vec![
        "-fsSL".to_string(),
        "--globoff".to_string(),
        "--proto".to_string(),
        "=https".to_string(),
        "--proto-redir".to_string(),
        "=https".to_string(),
        "--tlsv1.2".to_string(),
        "--max-time".to_string(),
        "15".to_string(),
        "--max-filesize".to_string(),
        max_bytes.to_string(),
        "-H".to_string(),
        "Accept: application/vnd.github+json".to_string(),
        "-H".to_string(),
        "User-Agent: gpui-file-explorer-updater".to_string(),
        "--".to_string(),
        url.to_string(),
    ]
}

fn build_download_curl_args(url: &str, dest_str: &str, max_bytes: u64) -> Vec<String> {
    vec![
        "-fsSL".to_string(),
        "--globoff".to_string(),
        "--proto".to_string(),
        "=https".to_string(),
        "--proto-redir".to_string(),
        "=https".to_string(),
        "--tlsv1.2".to_string(),
        "--max-time".to_string(),
        "120".to_string(),
        "--max-filesize".to_string(),
        max_bytes.to_string(),
        "-o".to_string(),
        dest_str.to_string(),
        "--".to_string(),
        url.to_string(),
    ]
}

fn fetch_https_text(url: &str, max_bytes: u64) -> Result<String, String> {
    let output = Command::new("curl")
        .args(build_fetch_curl_args(url, max_bytes))
        .output()
        .map_err(|err| format!("curl 実行失敗: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "HTTPS 取得失敗 (status {}){}",
            output.status,
            truncate_stderr(&output.stderr)
        ));
    }
    if output.stdout.len() as u64 > max_bytes {
        return Err("レスポンスサイズが上限を超えています".to_string());
    }
    String::from_utf8(output.stdout).map_err(|err| format!("UTF-8 変換失敗: {err}"))
}

fn download_https_file(url: &str, dest: &Path, max_bytes: u64) -> Result<(), String> {
    let dest_str = dest
        .to_str()
        .ok_or_else(|| "一時ファイルパスが不正です".to_string())?;
    let output = Command::new("curl")
        .args(build_download_curl_args(url, dest_str, max_bytes))
        .output()
        .map_err(|err| format!("ダウンロード起動失敗: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "ダウンロード失敗 (status {}){}",
            output.status,
            truncate_stderr(&output.stderr)
        ));
    }
    let meta = fs::symlink_metadata(dest).map_err(|err| format!("ダウンロード検証失敗: {err}"))?;
    if !meta.file_type().is_file() || meta.len() == 0 || meta.len() > max_bytes {
        return Err("ダウンロードファイルサイズが不正です".to_string());
    }
    Ok(())
}

fn parse_sha256sum_output(stdout: &str) -> Result<String, String> {
    let raw_token = stdout
        .split_whitespace()
        .next()
        .ok_or_else(|| "sha256sum 出力が空です".to_string())?;
    let digest = raw_token.strip_prefix('\\').unwrap_or(raw_token);
    if !is_sha256_hex(digest) {
        return Err("sha256sum 出力形式が不正です".to_string());
    }
    Ok(digest.to_ascii_lowercase())
}

fn compute_sha256(path: &Path) -> Result<String, String> {
    let path_str = path
        .to_str()
        .ok_or_else(|| "検証ファイルパスが不正です".to_string())?;
    let output = Command::new("sha256sum")
        .arg("--")
        .arg(path_str)
        .output()
        .map_err(|err| format!("sha256sum 実行失敗: {err}"))?;
    if !output.status.success() {
        return Err(format!("sha256sum 失敗 (status {})", output.status));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_sha256sum_output(&stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_v_prefix_and_prerelease() {
        assert!(parse_semver("vv1.2.3").is_none());
        assert!(parse_semver("1.2.3-").is_none());
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.2.0-rc.1", "v0.2.0"));
        assert!(is_newer_version("0.2.0-rc.1", "v0.2.0-rc.2"));
        assert!(is_newer_version("0.2.0-alpha.2", "v0.2.0-alpha.10"));
        assert!(!is_newer_version("0.2.0", "v0.2.0-rc.1"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.1.0", "invalid"));
    }

    #[test]
    fn download_url_allowlist_blocks_untrusted_hosts_and_traversal() {
        assert!(is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/gpui-file-explorer-linux-x86_64"
        ));
        assert!(!is_allowed_download_url(
            "http://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/a"
        ));
        assert!(!is_allowed_download_url(
            "https://evil.example/gpui-file-explorer-linux-x86_64"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/../other"
        ));
        assert!(!is_allowed_download_url(ALLOWED_DOWNLOAD_PREFIX));
        assert!(!is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/%2e%2e/other"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/a%2Fb"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/bin?token=1"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/bin#frag"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/bin[1-2]"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/bin{a,b}"
        ));
        assert!(!is_allowed_download_url(
            "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/bin name"
        ));
    }

    #[test]
    fn curl_args_disable_globbing_and_terminate_options_before_url() {
        let url = "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/bin";
        let fetch = build_fetch_curl_args(url, MAX_META_BYTES);
        assert!(fetch.iter().any(|arg| arg == "--globoff"));
        assert_eq!(fetch[fetch.len() - 2], "--");
        assert_eq!(fetch[fetch.len() - 1], url);

        let dl = build_download_curl_args(url, "/tmp/out.tmp", MAX_BINARY_BYTES);
        assert!(dl.iter().any(|arg| arg == "--globoff"));
        assert_eq!(dl[dl.len() - 2], "--");
        assert_eq!(dl[dl.len() - 1], url);
    }

    #[test]
    fn truncate_stderr_strips_ansi_escape_and_control_characters() {
        let raw = b"\x1b[31mcurl: (22) failed\x1b[0m\x07\x1b]0;evil-title\x07\r\nsecond line";
        assert_eq!(truncate_stderr(raw), ": curl: (22) failed");
        assert_eq!(truncate_stderr(b"\x1b[2J\x07\r"), "");
    }

    #[test]
    fn parse_sha256sum_output_handles_escaped_prefix_and_rejects_invalid() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let upper = digest.to_ascii_uppercase();
        assert_eq!(
            parse_sha256sum_output(&format!("{upper}  /tmp/bin\n")).as_deref(),
            Ok(digest)
        );
        assert_eq!(
            parse_sha256sum_output(&format!("\\{upper}  /tmp/dir\\\\bin\n")).as_deref(),
            Ok(digest)
        );
        assert!(parse_sha256sum_output("").is_err());
        assert!(parse_sha256sum_output("not-a-digest  /tmp/bin\n").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn create_exclusive_temp_path_restricts_permissions_to_owner() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-updater-perm-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let path = create_exclusive_temp_path(&dir, ".update-test").unwrap();
        let mode = fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_sha256sums_skips_malformed_lines_and_requires_exact_name() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let upper = digest.to_ascii_uppercase();
        let sums = format!(
            "# checksums\nonly_one_token\n{upper}  subdir/gpui-file-explorer-linux-x86_64\n{upper}  gpui-file-explorer-linux-x86_64\n"
        );
        assert_eq!(
            parse_sha256_for_asset(&sums, LINUX_ASSET_NAME).as_deref(),
            Some(digest)
        );
        assert_eq!(parse_sha256_for_asset(&sums, "missing"), None);
    }

    const ASSET_URL: &str = "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/gpui-file-explorer-linux-x86_64";
    const SUMS_URL: &str =
        "https://github.com/Seduce0068/gpui-file-explorer/releases/download/v0.2.0/SHA256SUMS";

    fn release_json(tag: &str, asset_url: &str, sums_url: &str) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag,
            "assets": [
                { "name": LINUX_ASSET_NAME, "browser_download_url": asset_url },
                { "name": SHA256SUMS_ASSET_NAME, "browser_download_url": sums_url },
            ],
        })
    }

    #[test]
    fn decide_update_rejects_malformed_release_metadata() {
        let missing_tag = serde_json::json!({ "assets": [] });
        assert_eq!(
            decide_update("0.1.0", &missing_tag).unwrap_err(),
            "tag_name が見つかりません"
        );

        let bad_tag = release_json("not-a-version", ASSET_URL, SUMS_URL);
        assert!(decide_update("0.1.0", &bad_tag)
            .unwrap_err()
            .contains("最新タグ形式が不正"));

        let bad_current = release_json("v0.2.0", ASSET_URL, SUMS_URL);
        assert!(decide_update("oops", &bad_current)
            .unwrap_err()
            .contains("現在バージョン形式が不正"));

        let no_assets = serde_json::json!({ "tag_name": "v0.2.0" });
        assert_eq!(
            decide_update("0.1.0", &no_assets).unwrap_err(),
            "リリースアセットが見つかりません"
        );
    }

    #[test]
    fn decide_update_reports_up_to_date_for_same_or_older_release() {
        let same = release_json("v0.1.0", ASSET_URL, SUMS_URL);
        assert_eq!(
            decide_update("0.1.0", &same),
            Ok(ReleaseDecision::UpToDate {
                latest: "v0.1.0".to_string()
            })
        );

        let older = release_json("v0.1.0", ASSET_URL, SUMS_URL);
        assert!(matches!(
            decide_update("0.2.0", &older),
            Ok(ReleaseDecision::UpToDate { .. })
        ));
    }

    #[test]
    fn decide_update_requires_allowed_assets_and_checksums_manifest() {
        let release = release_json("v0.2.0", ASSET_URL, SUMS_URL);
        assert_eq!(
            decide_update("0.1.0", &release),
            Ok(ReleaseDecision::NeedsChecksum {
                version: "v0.2.0".to_string(),
                asset_url: ASSET_URL.to_string(),
                sums_url: SUMS_URL.to_string(),
            })
        );

        let untrusted = release_json(
            "v0.2.0",
            "https://evil.example/gpui-file-explorer-linux-x86_64",
            SUMS_URL,
        );
        assert_eq!(
            decide_update("0.1.0", &untrusted).unwrap_err(),
            format!("{LINUX_ASSET_NAME} がリリースにありません")
        );

        let no_sums = serde_json::json!({
            "tag_name": "v0.2.0",
            "assets": [{ "name": LINUX_ASSET_NAME, "browser_download_url": ASSET_URL }],
        });
        assert_eq!(
            decide_update("0.1.0", &no_sums).unwrap_err(),
            "SHA256SUMS がリリースにありません"
        );
    }

    #[test]
    fn available_update_requires_matching_checksum() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let sums = format!("{digest}  {LINUX_ASSET_NAME}\n");
        assert_eq!(
            available_update("v0.2.0", ASSET_URL, &sums),
            UpdateStatus::Available {
                version: "v0.2.0".to_string(),
                asset_url: ASSET_URL.to_string(),
                sha256: digest.to_string(),
            }
        );
        assert_eq!(
            available_update("v0.2.0", ASSET_URL, "no entries\n"),
            UpdateStatus::Error("対象バイナリの SHA-256 が見つかりません".to_string())
        );
    }

    #[test]
    fn validate_install_request_rejects_untrusted_url_and_malformed_digest() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(validate_install_request(ASSET_URL, digest).is_ok());
        assert_eq!(
            validate_install_request("https://evil.example/bin", digest).unwrap_err(),
            "許可されていないダウンロード URL です"
        );
        assert_eq!(
            validate_install_request(ASSET_URL, "abc").unwrap_err(),
            "SHA-256 形式が不正です"
        );
        assert_eq!(
            validate_install_request(ASSET_URL, &"z".repeat(64)).unwrap_err(),
            "SHA-256 形式が不正です"
        );
    }

    #[test]
    fn digests_match_ignores_hex_case_but_not_content() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(digests_match(digest, &digest.to_ascii_uppercase()));
        assert!(!digests_match(digest, &"0".repeat(64)));
    }

    #[cfg(target_os = "linux")]
    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-updater-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn verify_and_replace_installs_verified_binary() {
        let dir = temp_test_dir("replace-ok");
        let downloaded = dir.join("downloaded.tmp");
        let target = dir.join("binary");
        fs::write(&downloaded, b"new-binary").unwrap();
        fs::write(&target, b"old-binary").unwrap();
        let expected = compute_sha256(&downloaded).unwrap();

        verify_and_replace(&downloaded, &target, &expected).unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"new-binary");
        assert!(!downloaded.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn verify_and_replace_keeps_target_on_digest_mismatch() {
        let dir = temp_test_dir("replace-bad-digest");
        let downloaded = dir.join("downloaded.tmp");
        let target = dir.join("binary");
        fs::write(&downloaded, b"tampered").unwrap();
        fs::write(&target, b"old-binary").unwrap();

        let err = verify_and_replace(&downloaded, &target, &"0".repeat(64)).unwrap_err();

        assert!(err.contains("SHA-256 検証に失敗"));
        assert_eq!(fs::read(&target).unwrap(), b"old-binary");
        assert!(
            downloaded.exists(),
            "caller owns cleanup of the rejected download"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_syncs_parent_dir_best_effort_after_replace() {
        let dir = std::env::temp_dir().join(format!(
            "gpui-fe-updater-sync-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(sync_parent_dir(&dir).is_ok());
        #[cfg(unix)]
        assert!(sync_parent_dir(&dir.join("missing")).is_err());
        let _ = fs::remove_dir_all(&dir);

        let source = include_str!("updater.rs");
        let install_at = source
            .find("pub fn install_update")
            .expect("missing install_update in updater.rs");
        let replace_at = source[install_at..]
            .find("verify_and_replace(&temp_path, &exe_path")
            .map(|i| install_at + i)
            .expect("missing verified replacement in install_update");
        let sync_at = source[install_at..]
            .find("sync_parent_dir(install_dir)")
            .map(|i| install_at + i)
            .expect("missing parent dir sync in updater.rs");
        assert!(
            replace_at < sync_at,
            "parent dir sync must follow the replacement"
        );
        let line_start = source[..sync_at].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let line_end = source[sync_at..]
            .find('\n')
            .map(|i| sync_at + i)
            .unwrap_or(source.len());
        assert!(
            source[line_start..line_end].contains("let _ ="),
            "parent dir sync failure must be ignored (best-effort)"
        );

        let verify_at = source
            .find("fn verify_and_replace")
            .expect("missing verify_and_replace in updater.rs");
        let digest_at = source[verify_at..]
            .find("digests_match(expected_sha256")
            .map(|i| verify_at + i)
            .expect("missing digest verification in verify_and_replace");
        let rename_at = source[verify_at..]
            .find("fs::rename(")
            .map(|i| verify_at + i)
            .expect("missing binary rename in verify_and_replace");
        assert!(
            digest_at < rename_at,
            "the binary must be renamed only after its digest is verified"
        );
    }
}
