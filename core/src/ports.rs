// SPDX-License-Identifier: AGPL-3.0-or-later
//! プラットフォーム境界のポート（トレイトとデータ型のみ）。
//!
//! GPUI も platform crate も依存しない。実装は各アダプタ側に置く:
//! - desktop: `app/src/ports_gpui.rs`
//! - Android: Jetpack Compose アプリ（JNI staticlib）
//! - PWA: Web フロントエンド（wasm コア + Web API）
//!
//! 同期メソッドのブロッキング契約は `trash_view.rs:46-47` を踏襲し、
//! バックグラウンド実行は呼び出し側（UI アダプタ）が担当する。

use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};

/// ポート呼び出しのエラー。std 由来の IO エラーを保持する。
#[derive(Debug)]
pub struct PortError {
    message: String,
    source: Option<io::Error>,
}

impl PortError {
    /// IO エラーを原因として持つエラーを構築する。
    pub fn io(message: impl Into<String>, source: io::Error) -> Self {
        Self {
            message: message.into(),
            source: Some(source),
        }
    }

    /// メッセージのみのエラーを構築する（未実装ポートの no-op など）。
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: None,
        }
    }

    /// エラー理由。
    pub fn message_text(&self) -> &str {
        &self.message
    }

    /// 原因となった IO エラー（あれば）。
    pub fn io_error(&self) -> Option<&io::Error> {
        self.source.as_ref()
    }

    /// 原因となった IO エラーの OS エラー番号（あれば）。
    ///
    /// `AppError::raw_os_error()` と同じ名前・意味に揃え、呼び出し側が
    /// errno で分岐するときに型ごとに別の accessor を覚えなくて済むようにする。
    pub fn raw_os_error(&self) -> Option<i32> {
        self.io_error().and_then(io::Error::raw_os_error)
    }
}

impl std::fmt::Display for PortError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PortError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_ref()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}

/// ゴミ箱の一行。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashEntry {
    /// プラットフォーム固有の ID（非 UTF-8 あり得るため OsString）。
    pub id: OsString,
    /// 表示名。
    pub name: String,
    /// 元の場所。
    pub original_path: PathBuf,
}

/// 復元結果。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RestoreReport {
    /// 復元できた件数。
    pub restored: usize,
    /// 見つからなかった ID の数。
    pub missing: usize,
}

/// ゴミ箱バックエンド。未対応プラットフォームは no-op を返す。
pub trait TrashBackend {
    /// ゴミ箱の一覧。
    fn list(&self) -> Result<Vec<TrashEntry>, PortError>;
    /// ID を指定して復元する。
    fn restore(&self, ids: &[OsString]) -> Result<RestoreReport, PortError>;
    /// 完全削除（P0 では UI に出さない）。
    fn delete(&self, path: &Path) -> Result<(), PortError>;
}

/// ボリューム情報。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeInfo {
    /// 表示名（ドライブ文字 / ラベル）。
    pub name: String,
    /// マウント元（`/proc/mounts` の source 等）。
    pub source: String,
    /// ルートパス。
    pub path: PathBuf,
}

/// ボリューム列挙。
pub trait VolumeSource {
    /// 利用可能なボリューム一覧。
    fn volumes(&self) -> Vec<VolumeInfo>;
}

/// 画像情報（content-based 判定の結果）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageInfo {
    /// 検出されたフォーマット名（例: "png", "jpeg"）。
    pub format: String,
    /// ピクセル幅（不明なら 0）。
    pub width: u32,
    /// ピクセル高さ（不明なら 0）。
    pub height: u32,
}

/// 画像デコーダ（サムネイル判定用）。
pub trait ImageDecoder {
    /// バイト列からフォーマットを判定する。
    fn decode(&self, bytes: &[u8]) -> Result<ImageInfo, PortError>;
}

/// ファイル選択 / reveal / OS 連携。
pub trait OpenRevealPrompt {
    /// ユーザーにファイルを選択させる（ブロッキング）。
    fn pick_paths(&self) -> Result<Vec<PathBuf>, PortError>;
    /// OS のファイルマネージャで場所を表示する。
    fn reveal(&self, path: &Path) -> Result<(), PortError>;
    /// OS の既定アプリで開く。
    fn open_with_system(&self, path: &Path) -> Result<(), PortError>;
}

/// 1 回の uri-list 読み取りで受け付けるファイル URI の上限。
pub const MAX_CLIPBOARD_FILE_URIS: usize = 256;

/// 1 行の `file://` URI に許可する最大バイト長（16 KiB）。
///
/// Linux の `PATH_MAX` (4096) を全バイト `%XX` エンコードしても収まる上限とし、
/// 異常に長いクリップボード行による過大アロケーションを防ぐ。
pub const MAX_CLIPBOARD_URI_BYTES: usize = 16 * 1024;

/// `text/uri-list` の各行を検証し、絶対ファイルパスへデコードする。
///
/// std のみの純粋関数。`file` scheme（大文字小文字不問、authority は空または
/// `localhost`）だけを受け付け、パーセントエスケープをデコードし、絶対パス
/// 以外・`..` 親ディレクトリ参照・不正エスケープ・NUL・改行（パーセント
/// エンコードされた `%0D`/`%0A` を含む）を含む行を捨てる。呼び出し順を保ち、
/// [`MAX_CLIPBOARD_FILE_URIS`] 件を超えた行は無視する。
pub fn parse_file_uri_list(uris: &[String]) -> Vec<PathBuf> {
    let mut paths = Vec::with_capacity(uris.len().min(MAX_CLIPBOARD_FILE_URIS));
    for uri in uris {
        if paths.len() >= MAX_CLIPBOARD_FILE_URIS {
            break;
        }
        if let Some(path) = parse_file_uri(uri) {
            paths.push(path);
        }
    }
    paths
}

/// 1 行の `file://` URI を検証してパスに変換する（不正なら `None`）。
fn parse_file_uri(uri: &str) -> Option<PathBuf> {
    let bytes = decode_file_uri_bytes(uri, cfg!(windows))?;
    let path = PathBuf::from(decoded_path_bytes(bytes)?);
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return None;
    }
    Some(path)
}

/// `file://` URI をデコードし、必要に応じて Windows ドライブ表現（RFC 8089）を正規化する。
fn decode_file_uri_bytes(uri: &str, windows_drive_syntax: bool) -> Option<Vec<u8>> {
    let line = uri.trim();
    if line.is_empty() || line.len() > MAX_CLIPBOARD_URI_BYTES || line.starts_with('#') {
        return None;
    }
    let rest = line
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("file://"))
        .map(|_| &line[7..])?;
    let (authority, raw_path) = rest.split_once('/').unwrap_or((rest, ""));
    if !(authority.is_empty() || authority.eq_ignore_ascii_case("localhost")) {
        return None;
    }
    if raw_path.is_empty() {
        return None;
    }
    // `split_once('/')` が落とした先頭の '/' を直接先頭に積んでデコードし、
    // 中間 String アロケーションを避ける。
    let bytes = percent_decode_path(raw_path.as_bytes())?;
    let bytes = normalize_decoded_uri_bytes(bytes, windows_drive_syntax);
    if bytes.is_empty() || bytes.iter().any(|&b| b == 0 || b == b'\r' || b == b'\n') {
        return None;
    }
    Some(bytes)
}

/// Windows の RFC 8089 `file:///C:/...` 形式から先頭の `/` を取り除く。
///
/// ドライブ相対パス（`/C:foo` のように `:` 直後に区切りがない形）は変換せず、
/// 後段の `Path::is_absolute()` で拒否させる。Unix ではパスを変更しない。
fn normalize_decoded_uri_bytes(mut bytes: Vec<u8>, windows_drive_syntax: bool) -> Vec<u8> {
    if windows_drive_syntax
        && bytes.len() >= 4
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && matches!(bytes[3], b'/' | b'\\')
    {
        bytes.remove(0);
    }
    bytes
}

/// 先頭に `/` を補いつつパーセントエスケープをバイト列へデコードする（不正な列は拒否）。
fn percent_decode_path(input: &[u8]) -> Option<Vec<u8>> {
    let mut decoded = Vec::with_capacity(input.len().saturating_add(1));
    decoded.push(b'/');
    let mut index = 0;
    while index < input.len() {
        match input[index] {
            b'%' => {
                let high = *input.get(index.checked_add(1)?)?;
                let low = *input.get(index.checked_add(2)?)?;
                decoded.push((hex_value(high)? << 4) | hex_value(low)?);
                index = index.checked_add(3)?;
            }
            b'\r' | b'\n' => return None,
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    Some(decoded)
}

/// 16 進数 1 文字を対応する値へ変換する。
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(unix)]
fn decoded_path_bytes(bytes: Vec<u8>) -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt;
    Some(OsString::from_vec(bytes))
}

#[cfg(not(unix))]
fn decoded_path_bytes(bytes: Vec<u8>) -> Option<OsString> {
    String::from_utf8(bytes).ok().map(OsString::from)
}

/// OS クリップボードのファイル一覧（uri-list）。
///
/// 実装は [`parse_file_uri_list`] と同じ検証を適用し、**検証済みファイル URI
/// のみ**を返す契約とする（`file` scheme・絶対パス・
/// [`MAX_CLIPBOARD_FILE_URIS`] 件まで）。生の uri-list や他 scheme の行を
/// そのまま返してはならない。
pub trait Clipboard {
    /// 検証済みファイル URI を読み取る（最大 [`MAX_CLIPBOARD_FILE_URIS`] 件）。
    fn read_uri_list(&self) -> Result<Vec<String>, PortError>;
    /// uri-list を書き込む。
    fn write_uri_list(&self, uris: &[String]) -> Result<(), PortError>;
}

/// 監視ハンドル（close で解除）。
pub trait WatchHandle {
    /// 監視を停止する。
    fn close(&mut self);
}

/// ディレクトリ監視。
pub trait WatchSource {
    /// パスの監視を開始する。
    fn watch(&self, path: &Path) -> Result<Box<dyn WatchHandle>, PortError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopTrash;

    impl TrashBackend for NoopTrash {
        fn list(&self) -> Result<Vec<TrashEntry>, PortError> {
            Ok(Vec::new())
        }
        fn restore(&self, _ids: &[OsString]) -> Result<RestoreReport, PortError> {
            Ok(RestoreReport::default())
        }
        fn delete(&self, _path: &Path) -> Result<(), PortError> {
            Err(PortError::message("permanent delete is not available"))
        }
    }

    #[test]
    fn noop_trash_backend_is_usable_without_a_platform() {
        let backend = NoopTrash;
        assert!(backend.list().unwrap().is_empty());
        assert_eq!(backend.restore(&[]).unwrap(), RestoreReport::default());
        assert!(backend.delete(Path::new("/tmp/x")).is_err());
    }

    #[test]
    fn port_error_keeps_message_and_io_source() {
        let err = PortError::io("read failed", io::Error::other("boom"));
        assert_eq!(err.message_text(), "read failed");
        assert!(err.io_error().is_some());
        let plain = PortError::message("unavailable");
        assert!(plain.io_error().is_none());
    }

    #[test]
    fn port_error_source_is_the_held_io_error_or_none() {
        // AR20: `io_error()` is the port accessor; `Error::source()` is the
        // standard error-chain contract used by callers that only see a
        // `dyn Error`. Both must agree on Some/None.
        use std::error::Error;

        let caused = PortError::io("copy failed", io::Error::other("disk full"));
        assert_eq!(
            caused.source().map(ToString::to_string),
            Some("disk full".to_string())
        );
        assert_eq!(
            caused.source().map(ToString::to_string),
            caused.io_error().map(ToString::to_string)
        );

        let plain = PortError::message("not available");
        assert!(plain.source().is_none());
        assert!(plain.io_error().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn port_error_exposes_raw_os_error() {
        // AV04: ports kept errno behind io_error(); match AppError's one-call
        // accessor so both sides of the boundary can branch on the same code.
        let code = 2; // ENOENT
        let caused = PortError::io("read failed", io::Error::from_raw_os_error(code));
        assert_eq!(caused.raw_os_error(), Some(code));
        let plain = PortError::message("unavailable");
        assert_eq!(plain.raw_os_error(), None);
        // A non-OS io::Error has no errno to expose.
        let text_only = PortError::io("read failed", io::Error::other("boom"));
        assert_eq!(text_only.raw_os_error(), None);
    }

    #[test]
    fn parse_file_uri_list_accepts_only_valid_absolute_file_uris() {
        // BE03: 有効行と不正行を交互に置く。全ての有効行が先頭にあると、
        // 最初の不正行で打ち切る（continue → break）実装でも緑になってしまう。
        // 不正行の後にも有効行が続くことで、最後まで走査することが検証できる。
        let uri_root = if cfg!(windows) { "C:/tmp" } else { "tmp" };
        let path_root = if cfg!(windows) { "C:/tmp" } else { "/tmp" };
        let uris: Vec<String> = vec![
            format!("file:///{uri_root}/a.txt"),              // valid 1
            format!("http://example.com/{uri_root}/a.txt"),   // invalid: foreign scheme
            format!("FILE://localhost/{uri_root}/b%20c.txt"), // valid 2
            format!("file://remote-host/{uri_root}/a.txt"),   // invalid: foreign authority
            format!("file:///{uri_root}/%E3%81%82.txt"),      // valid 3
            format!("file:///{uri_root}/%ZZ.txt"),            // invalid: bad escape
            format!("file:///{uri_root}/d.txt"),              // valid 4
            format!("file:///{uri_root}/%00.txt"),            // invalid: NUL
            format!("{path_root}/a.txt"),                     // invalid: no scheme
            format!("file:///{uri_root}/e.txt"),              // valid 5
            format!("file:///{uri_root}/a\r\nfile:///{uri_root}/b.txt"), // invalid: embedded newline
            "file://localhost/".to_string(),                             // invalid: empty path
            format!("file:///{uri_root}/f.txt"),                         // valid 6
            String::new(),                                               // invalid: blank line
            "# comment".to_string(),                                     // invalid: comment
            format!("file:///{uri_root}/g.txt"), // valid 7 (after invalid rows)
        ];
        let expected = vec![
            PathBuf::from(format!("{path_root}/a.txt")),
            PathBuf::from(format!("{path_root}/b c.txt")),
            PathBuf::from(format!("{path_root}/あ.txt")),
            PathBuf::from(format!("{path_root}/d.txt")),
            PathBuf::from(format!("{path_root}/e.txt")),
            PathBuf::from(format!("{path_root}/f.txt")),
            PathBuf::from(format!("{path_root}/g.txt")),
        ];
        let parsed = parse_file_uri_list(&uris);
        // 件数と順序を明示的に固定する（長さだけ見ると並び替えを取りこぼす）。
        assert_eq!(parsed.len(), 7, "exactly seven valid URIs must survive");
        assert_eq!(parsed, expected);
    }

    #[test]
    fn parse_file_uri_list_rejects_percent_encoded_newlines_and_parent_traversal() {
        let uri_root = if cfg!(windows) { "C:/tmp" } else { "tmp" };
        let path_root = if cfg!(windows) { "C:/tmp" } else { "/tmp" };
        let uris: Vec<String> = vec![
            format!("file:///{uri_root}/a%0Ab.txt"), // invalid: %0A (LF)
            format!("file:///{uri_root}/a%0db.txt"), // invalid: %0D (CR)
            format!("file:///{uri_root}/../etc/passwd"), // invalid: parent traversal
            format!("file:///{uri_root}/%2e%2e/secret"), // invalid: encoded parent traversal
            format!("file:///{uri_root}/sub/.."),    // invalid: trailing parent traversal
            format!("file:///{uri_root}/a..b.txt"),  // valid: literal dots inside filename
        ];
        let parsed = parse_file_uri_list(&uris);
        assert_eq!(parsed, vec![PathBuf::from(format!("{path_root}/a..b.txt"))]);
    }

    #[test]
    fn parse_file_uri_list_caps_the_number_of_entries() {
        let uri_root = if cfg!(windows) { "C:/tmp" } else { "tmp" };
        let path_root = if cfg!(windows) { "C:/tmp" } else { "/tmp" };
        let uris: Vec<String> = (0..MAX_CLIPBOARD_FILE_URIS + 16)
            .map(|index| format!("file:///{uri_root}/{index}"))
            .collect();
        let parsed = parse_file_uri_list(&uris);
        assert_eq!(parsed.len(), MAX_CLIPBOARD_FILE_URIS);
        assert_eq!(parsed[0], PathBuf::from(format!("{path_root}/0")));
        assert_eq!(
            parsed[MAX_CLIPBOARD_FILE_URIS - 1],
            PathBuf::from(format!("{path_root}/{}", MAX_CLIPBOARD_FILE_URIS - 1))
        );
    }

    #[test]
    fn decode_file_uri_bytes_normalizes_windows_drive_uris_only_for_windows() {
        assert_eq!(
            decode_file_uri_bytes("file:///C:/Users/alice/report.txt", true),
            Some(b"C:/Users/alice/report.txt".to_vec())
        );
        assert_eq!(
            decode_file_uri_bytes("FILE://localhost/D:/dir/b%20c.txt", true),
            Some(b"D:/dir/b c.txt".to_vec())
        );
        assert_eq!(
            decode_file_uri_bytes("file:///C%3A/dir/c.txt", true),
            Some(b"C:/dir/c.txt".to_vec())
        );
        assert_eq!(
            decode_file_uri_bytes("file:///c:/", true),
            Some(b"c:/".to_vec())
        );
        assert_eq!(
            decode_file_uri_bytes("file:///C:%5Cdir%5Cfile.txt", true),
            Some(b"C:\\dir\\file.txt".to_vec())
        );
        // Drive-relative URIs without a separator after ':' must not be stripped.
        assert_eq!(
            decode_file_uri_bytes("file:///C:relative.txt", true),
            Some(b"/C:relative.txt".to_vec())
        );
        // Unix keeps the leading '/' intact even if a directory is literally named "C:".
        assert_eq!(
            decode_file_uri_bytes("file:///C:/Users/alice/report.txt", false),
            Some(b"/C:/Users/alice/report.txt".to_vec())
        );
    }

    #[cfg(unix)]
    #[test]
    fn parse_file_uri_list_preserves_non_utf8_percent_encoded_bytes() {
        use std::os::unix::ffi::OsStrExt;

        let uris = vec![String::from("file:///tmp/%FF.bin")];
        let parsed = parse_file_uri_list(&uris);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].as_os_str().as_bytes(), b"/tmp/\xFF.bin");
    }

    #[test]
    fn parse_file_uri_list_rejects_oversized_uri_entries() {
        let uri_root = if cfg!(windows) { "C:/tmp" } else { "tmp" };
        let path_root = if cfg!(windows) { "C:/tmp" } else { "/tmp" };
        let prefix = format!("file:///{uri_root}/");
        let at_limit = format!(
            "{prefix}{}",
            "a".repeat(MAX_CLIPBOARD_URI_BYTES - prefix.len())
        );
        assert_eq!(at_limit.len(), MAX_CLIPBOARD_URI_BYTES);
        let over_limit = format!("{at_limit}b");
        assert_eq!(over_limit.len(), MAX_CLIPBOARD_URI_BYTES + 1);
        let valid_after = format!("file:///{uri_root}/ok.txt");

        let parsed = parse_file_uri_list(&[over_limit, at_limit, valid_after]);
        assert_eq!(parsed.len(), 2);
        assert_eq!(
            parsed[0],
            PathBuf::from(format!(
                "{path_root}/{}",
                "a".repeat(MAX_CLIPBOARD_URI_BYTES - prefix.len())
            ))
        );
        assert_eq!(parsed[1], PathBuf::from(format!("{path_root}/ok.txt")));
    }
}
