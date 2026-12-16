// SPDX-License-Identifier: AGPL-3.0-or-later
//! Text preview and size-limit tests.

use super::{read_preview, MAX_PREVIEW_BYTES};
use std::fs;
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gpui-fe-preview-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn thumbnail_and_image_byte_limits_match_core() {
    // core 側の 8 MiB 上限と app 側の画像プレビュー上限は同じ値でなければならない。
    assert_eq!(
        gfe_core::wasm_view::MAX_THUMBNAIL_BYTES,
        crate::preview::MAX_IMAGE_BYTES
    );
}

#[test]
fn reads_utf8_text() {
    let dir = scratch("text");
    let path = dir.join("a.txt");
    fs::write(&path, b"hello\nworld\n").unwrap();
    let preview = read_preview(&path, MAX_PREVIEW_BYTES).unwrap();
    assert_eq!(preview.text, "hello\nworld\n");
    assert!(!preview.truncated);
    assert_eq!(preview.size, 12);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn truncates_large_files() {
    let dir = scratch("large");
    let path = dir.join("big.txt");
    fs::write(&path, vec![b'a'; 100]).unwrap();
    let preview = read_preview(&path, 10).unwrap();
    assert_eq!(preview.text.len(), 10);
    assert!(preview.truncated);
    assert_eq!(preview.size, 100);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn truncation_uses_the_bytes_actually_read_at_the_boundary() {
    // BC12: `metadata.len()` is no longer the truncation oracle. Exactly
    // `max_bytes` is complete; one more byte truncates the displayed text
    // to the limit while retaining the full size for the status line.
    let dir = scratch("boundary");
    let exact = dir.join("exact.txt");
    fs::write(&exact, vec![b'a'; 32]).unwrap();
    let preview = read_preview(&exact, 32).unwrap();
    assert_eq!(preview.text.len(), 32);
    assert!(!preview.truncated);
    assert_eq!(preview.size, 32);

    let over = dir.join("over.txt");
    fs::write(&over, vec![b'b'; 33]).unwrap();
    let preview = read_preview(&over, 32).unwrap();
    assert_eq!(preview.text.len(), 32);
    assert!(preview.truncated);
    assert_eq!(preview.size, 33);

    // A NUL in the extra byte is never displayed (it is dropped before the
    // binary check), so an otherwise-text file stays previewable.
    let mut with_nul = vec![b'c'; 32];
    with_nul.push(0);
    let nul_path = dir.join("nul.txt");
    fs::write(&nul_path, with_nul).unwrap();
    assert!(read_preview(&nul_path, 32).is_ok());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refuses_binary_files() {
    let dir = scratch("binary");
    let path = dir.join("bin");
    fs::write(&path, b"abc\0def").unwrap();
    assert!(read_preview(&path, MAX_PREVIEW_BYTES).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refuses_binary_with_nul_after_first_8kib() {
    let dir = scratch("binary-late");
    let path = dir.join("late.bin");
    let mut bytes = vec![b'a'; 8 * 1024];
    bytes.extend_from_slice(b"\0tail");
    fs::write(&path, bytes).unwrap();
    assert!(read_preview(&path, MAX_PREVIEW_BYTES).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refuses_directories_and_symlinks() {
    let dir = scratch("types");
    let sub = dir.join("sub");
    fs::create_dir_all(&sub).unwrap();
    assert!(read_preview(&sub, MAX_PREVIEW_BYTES).is_err());

    #[cfg(unix)]
    {
        let file = dir.join("real.txt");
        fs::write(&file, b"x").unwrap();
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(read_preview(&link, MAX_PREVIEW_BYTES).is_err());
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_file_is_an_error() {
    let dir = scratch("missing");
    assert!(read_preview(&dir.join("nope.txt"), MAX_PREVIEW_BYTES).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
