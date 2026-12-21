// SPDX-License-Identifier: AGPL-3.0-or-later
//! Image preview reading, thumbnail decoding, and PNG encoding helpers.

use std::io::Read;
use std::path::Path;

use gpui_kit::ImageFormat;

use super::{
    declared_dimensions, declared_frame_count, extract_gif_first_frame, pixels_exceed_limit,
    sniff_image_format, svg_declared_dimensions, total_pixels_exceed_limit, ImageBytes,
    MAX_ANIMATED_FRAMES, MAX_IMAGE_PIXELS, MAX_SVG_THUMBNAIL_BYTES, MAX_THUMBNAIL_ANIMATED_FRAMES,
    MAX_THUMBNAIL_ANIMATED_PIXELS, MAX_THUMBNAIL_EDGE_PX, MAX_THUMBNAIL_SVG_PIXELS,
    STATUS_SYMLINK_NO_PREVIEW,
};

/// Pure predicate for the byte-limit guard shared by the pre-read and
/// post-read checks in [`read_image_preview`]. Kept standalone so the
/// post-read branch can be tested directly without a pseudo-filesystem fixture.
pub(super) fn bytes_exceed_limit(len: u64, max_bytes: u64) -> bool {
    len > max_bytes
}

/// Open `path` for reading without following a symlink at the final
/// component (Unix `O_NOFOLLOW | O_NONBLOCK`), then verify the opened
/// descriptor itself with `fstat`.
///
/// The preceding `symlink_metadata` check in the readers is a TOCTOU race on
/// its own: a symlink swapped in between the check and the open would be
/// followed by a plain `File::open`. `O_NOFOLLOW` makes the open itself fail
/// for a link, and the error is reclassified against a fresh `lstat` so the
/// user still sees the symlink refusal instead of a raw `ELOOP`.
/// `O_NONBLOCK` keeps a FIFO swapped in after the `lstat` from blocking the
/// open forever: the open succeeds at once and the `fstat` below rejects
/// anything that is not a regular file, so a regular-file-to-FIFO swap
/// between the path check and the read is refused rather than read.
/// Non-Unix platforms have no `O_NOFOLLOW` in `std`; they keep the `lstat`
/// check plus the same `fstat` regular-file verification.
pub(super) fn open_refusing_symlink(path: &Path) -> Result<std::fs::File, String> {
    #[cfg(unix)]
    let opened = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
    };
    #[cfg(not(unix))]
    let opened = std::fs::File::open(path);
    let file = opened.map_err(|error| {
        if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) {
            STATUS_SYMLINK_NO_PREVIEW.to_string()
        } else {
            format!("開けません: {error}")
        }
    })?;
    // The fd pins the inode that was actually opened, so this `fstat`
    // cannot be raced by a later path swap the way a path-based stat can.
    let opened_metadata = file
        .metadata()
        .map_err(|error| format!("読めません: {error}"))?;
    if !opened_metadata.is_file() {
        return Err("ファイルではありません".to_string());
    }
    Ok(file)
}

/// Compose the user-visible error for an image over the byte limit.
///
/// Shared by the pre-read and post-read guards so both speak with one voice,
/// and kept pure so the wording can be asserted without a pseudo-filesystem
/// that lies about its reported size (the normal pre-read guard fires first).
pub(super) fn image_too_large_error(max_bytes: u64) -> String {
    format!(
        "画像が大きすぎます（上限 {}）",
        crate::model::human_size(max_bytes)
    )
}

/// Read an image file for preview, at most `max_bytes`.
///
/// Safety: symlinks and non-files are refused, and the file size is checked
/// before reading so a huge image is never loaded into memory.
pub fn read_image_preview(
    path: &Path,
    expected: ImageFormat,
    max_bytes: u64,
) -> Result<ImageBytes, String> {
    let link_metadata =
        std::fs::symlink_metadata(path).map_err(|error| format!("読めません: {error}"))?;
    if link_metadata.file_type().is_symlink() {
        return Err(STATUS_SYMLINK_NO_PREVIEW.to_string());
    }
    if !link_metadata.is_file() {
        return Err("ファイルではありません".to_string());
    }
    if bytes_exceed_limit(link_metadata.len(), max_bytes) {
        return Err(image_too_large_error(max_bytes));
    }
    // `metadata.len()` can lie on pseudo filesystems; cap the actual read too.
    // The open refuses a symlink at the final component (O_NOFOLLOW on Unix),
    // closing the race between the lstat check above and the read.
    let file = open_refusing_symlink(path)?;
    // Re-verify the size limit on the opened descriptor (`fstat`), not the
    // path: a file swapped in after the `lstat` above is judged by the inode
    // that is actually about to be read.
    let opened_len = file
        .metadata()
        .map_err(|error| format!("読めません: {error}"))?
        .len();
    if bytes_exceed_limit(opened_len, max_bytes) {
        return Err(image_too_large_error(max_bytes));
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("読み取りに失敗しました: {error}"))?;
    if bytes_exceed_limit(bytes.len() as u64, max_bytes) {
        return Err(image_too_large_error(max_bytes));
    }
    match sniff_image_format(&bytes) {
        Some(format) => {
            if format == ImageFormat::Svg {
                if let Some(dims) = svg_declared_dimensions(&bytes) {
                    if pixels_exceed_limit(dims.width, dims.height) {
                        return Err(format!(
                            "画像のピクセル数が大きすぎます（{}x{}、上限 {MAX_IMAGE_PIXELS}）",
                            dims.width, dims.height
                        ));
                    }
                }
            } else {
                // BC11: the guard is format-agnostic. A 100000x100000 JPEG/
                // WebP/GIF header must be rejected just like the PNG bomb
                // case. Fail closed when a raster header declares no size:
                // a truncated header (`declared_dimensions` == None) must not
                // sail past the pixel cap into the decoder.
                match declared_dimensions(&bytes) {
                    Some(dims) => {
                        if pixels_exceed_limit(dims.width, dims.height) {
                            return Err(format!(
                                "画像のピクセル数が大きすぎます（{}x{}、上限 {MAX_IMAGE_PIXELS}）",
                                dims.width, dims.height
                            ));
                        }
                        let frames = declared_frame_count(format, &bytes);
                        if frames > MAX_ANIMATED_FRAMES {
                            return Err(format!(
                                "アニメーション画像のフレーム数が多すぎます（上限 {MAX_ANIMATED_FRAMES} フレーム）"
                            ));
                        }
                        if frames > 1
                            && total_pixels_exceed_limit(
                                dims.width,
                                dims.height,
                                frames,
                                MAX_IMAGE_PIXELS,
                            )
                        {
                            return Err(format!(
                                "アニメーション画像の総ピクセル数が大きすぎます（{}x{}×{frames}、上限 {MAX_IMAGE_PIXELS}）",
                                dims.width, dims.height
                            ));
                        }
                    }
                    None => {
                        return Err(
                            "画像の寸法情報を確認できません（画像ヘッダーが不正または途中です）"
                                .to_string(),
                        );
                    }
                }
            }
            // Trust the content over the extension when they disagree.
            Ok(ImageBytes { format, bytes })
        }
        None => Err(format!(
            "画像として読み取れません（拡張子は .{} ですが中身が一致しません）",
            expected.extension()
        )),
    }
}

/// Compute aspect-ratio-preserving thumbnail dimensions bounded by `max_edge`
/// on both axes. Smaller images are kept at their original size (no upscaling).
pub fn thumbnail_target_dimensions(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    if width == 0 || height == 0 || max_edge == 0 {
        return (0, 0);
    }
    if width <= max_edge && height <= max_edge {
        return (width, height);
    }
    let long = u64::from(width.max(height));
    let scale = |v: u32| -> u32 {
        let scaled = (u64::from(v) * u64::from(max_edge) + long / 2) / long;
        scaled.clamp(1, u64::from(max_edge)) as u32
    };
    if width >= height {
        (max_edge, scale(height))
    } else {
        (scale(width), max_edge)
    }
}

/// Downsample a GPUI BGRA8888 pixel buffer into an RGBA8888 buffer of size
/// `dst_w x dst_h` using area averaging (box filter).
pub fn downsample_bgra_to_rgba(
    bgra: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Option<Vec<u8>> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return None;
    }
    let src_w_usize = usize::try_from(src_w).ok()?;
    let src_h_usize = usize::try_from(src_h).ok()?;
    let dst_w_usize = usize::try_from(dst_w).ok()?;
    let dst_h_usize = usize::try_from(dst_h).ok()?;
    let expected_src_len = src_w_usize.checked_mul(src_h_usize)?.checked_mul(4)?;
    if bgra.len() < expected_src_len {
        return None;
    }
    let dst_len = dst_w_usize.checked_mul(dst_h_usize)?.checked_mul(4)?;
    let mut out = vec![0u8; dst_len];

    for dy in 0..dst_h_usize {
        let y0 = dy * src_h_usize / dst_h_usize;
        let y1 = ((dy + 1) * src_h_usize / dst_h_usize)
            .max(y0 + 1)
            .min(src_h_usize);
        for dx in 0..dst_w_usize {
            let x0 = dx * src_w_usize / dst_w_usize;
            let x1 = ((dx + 1) * src_w_usize / dst_w_usize)
                .max(x0 + 1)
                .min(src_w_usize);
            let mut sum_r = 0u64;
            let mut sum_g = 0u64;
            let mut sum_b = 0u64;
            let mut sum_a = 0u64;
            let mut count = 0u64;
            for sy in y0..y1 {
                let row = sy * src_w_usize;
                for sx in x0..x1 {
                    let idx = (row + sx) * 4;
                    sum_b += u64::from(bgra[idx]);
                    sum_g += u64::from(bgra[idx + 1]);
                    sum_r += u64::from(bgra[idx + 2]);
                    sum_a += u64::from(bgra[idx + 3]);
                    count += 1;
                }
            }
            let out_idx = (dy * dst_w_usize + dx) * 4;
            let half = count / 2;
            out[out_idx] = ((sum_r + half) / count) as u8;
            out[out_idx + 1] = ((sum_g + half) / count) as u8;
            out[out_idx + 2] = ((sum_b + half) / count) as u8;
            out[out_idx + 3] = ((sum_a + half) / count) as u8;
        }
    }
    Some(out)
}

fn png_crc32(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in chunk_type.iter().chain(data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn png_adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &byte in data {
        s1 = (s1 + u32::from(byte)) % MOD_ADLER;
        s2 = (s2 + s1) % MOD_ADLER;
    }
    (s2 << 16) | s1
}

pub(super) fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    out.extend_from_slice(&png_crc32(chunk_type, data).to_be_bytes());
}

/// Encode an RGBA8888 buffer as a valid uncompressed (zlib stored-block) PNG.
///
/// Used on the background thread for small (<= 128x128) thumbnails so no extra
/// external encoder crate is needed in `Cargo.toml` / `Cargo.lock`.
pub fn encode_rgba_png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    if width == 0 || height == 0 {
        return None;
    }
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    let row_bytes = w.checked_mul(4)?;
    if rgba.len() != row_bytes.checked_mul(h)? {
        return None;
    }

    let raw_len = h.checked_mul(row_bytes + 1)?;
    let mut raw = Vec::with_capacity(raw_len);
    for y in 0..h {
        raw.push(0); // filter type 0 (None)
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }

    let block_count = raw.len().div_ceil(65_535).max(1);
    let mut zlib = Vec::with_capacity(2 + raw.len() + block_count * 5 + 4);
    zlib.extend_from_slice(&[0x78, 0x01]); // zlib header (deflate, no compression)
    let mut offset = 0usize;
    while offset < raw.len() {
        let end = (offset + 65_535).min(raw.len());
        let is_final = end == raw.len();
        let len = (end - offset) as u16;
        zlib.push(u8::from(is_final));
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..end]);
        offset = end;
    }
    zlib.extend_from_slice(&png_adler32(&raw).to_be_bytes());

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // color type: RGBA
    ihdr[10] = 0; // compression
    ihdr[11] = 0; // filter
    ihdr[12] = 0; // interlace

    let mut png = Vec::with_capacity(8 + 25 + 12 + zlib.len() + 12);
    png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &zlib);
    push_png_chunk(&mut png, b"IEND", &[]);
    Some(png)
}

/// Outcome of header-only thumbnail budget & dimension planning.
///
/// Pure and GPUI-free so every fast path, animated frame-budget guard, first-frame
/// GIF extraction, and SVG cap can be unit-tested headlessly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThumbnailDecodePlan {
    /// Image is already static and within `<= MAX_THUMBNAIL_EDGE_PX` on both
    /// axes (or a single-frame GIF extracted from an animated GIF within that
    /// bound): return directly with zero full decode and zero buffer clone.
    ReturnDirect(ImageBytes),
    /// Image must be decoded on the background thread (moving `bytes` without
    /// cloning), downsampled to `<= MAX_THUMBNAIL_EDGE_PX` if larger, and
    /// re-encoded as a compact static PNG.
    DecodeToStaticPng(ImageBytes),
}

/// Inspect image headers without performing a full decode, enforce thumbnail
/// memory budgets for animated images and SVGs, and decide whether full
/// decoding is needed.
pub fn plan_thumbnail_decode(image: ImageBytes) -> Result<ThumbnailDecodePlan, String> {
    if image.format == ImageFormat::Svg {
        if bytes_exceed_limit(image.bytes.len() as u64, MAX_SVG_THUMBNAIL_BYTES) {
            return Err(image_too_large_error(MAX_SVG_THUMBNAIL_BYTES));
        }
        if let Some(dims) = svg_declared_dimensions(&image.bytes) {
            if total_pixels_exceed_limit(dims.width, dims.height, 1, MAX_THUMBNAIL_SVG_PIXELS) {
                return Err(format!(
                    "SVG サムネイルのピクセル数が大きすぎます（{}x{}、上限 {MAX_THUMBNAIL_SVG_PIXELS}）",
                    dims.width, dims.height
                ));
            }
            if dims.width > 0
                && dims.height > 0
                && dims.width <= MAX_THUMBNAIL_EDGE_PX
                && dims.height <= MAX_THUMBNAIL_EDGE_PX
            {
                return Ok(ThumbnailDecodePlan::ReturnDirect(image));
            }
        }
        return Ok(ThumbnailDecodePlan::DecodeToStaticPng(image));
    }

    let dims = declared_dimensions(&image.bytes).ok_or_else(|| {
        "画像の寸法情報を確認できません（画像ヘッダーが不正または途中です）".to_string()
    })?;
    if dims.width == 0 || dims.height == 0 {
        return Err("サムネイルの寸法が不正です".to_string());
    }
    let within_edge = dims.width <= MAX_THUMBNAIL_EDGE_PX && dims.height <= MAX_THUMBNAIL_EDGE_PX;
    let frames = declared_frame_count(image.format, &image.bytes);

    if image.format == ImageFormat::Gif && frames > 1 {
        if let Some(first_frame) = extract_gif_first_frame(&image.bytes) {
            let static_gif = ImageBytes {
                format: ImageFormat::Gif,
                bytes: first_frame,
            };
            return Ok(if within_edge {
                ThumbnailDecodePlan::ReturnDirect(static_gif)
            } else {
                ThumbnailDecodePlan::DecodeToStaticPng(static_gif)
            });
        }
    }

    if frames == 1 && within_edge {
        return Ok(ThumbnailDecodePlan::ReturnDirect(image));
    }

    if frames > 1 {
        if frames > MAX_THUMBNAIL_ANIMATED_FRAMES {
            return Err(format!(
                "アニメーションサムネイルのフレーム数が多すぎます（上限 {MAX_THUMBNAIL_ANIMATED_FRAMES} フレーム）"
            ));
        }
        if total_pixels_exceed_limit(
            dims.width,
            dims.height,
            frames,
            MAX_THUMBNAIL_ANIMATED_PIXELS,
        ) {
            return Err(format!(
                "アニメーションサムネイルの総ピクセル数が大きすぎます（{}x{}×{frames}、上限 {MAX_THUMBNAIL_ANIMATED_PIXELS}）",
                dims.width, dims.height
            ));
        }
    }

    Ok(ThumbnailDecodePlan::DecodeToStaticPng(image))
}

/// Read an image file on a background thread and downsample it to at most
/// [`MAX_THUMBNAIL_EDGE_PX`] on its longer edge before caching/handing to GPUI.
///
/// Preserves every safety check of [`read_image_preview`] (`O_NOFOLLOW`, byte
/// cap, content sniffing, declared-dimension & animated total-pixel caps),
/// performs header-only dimension checks before any full decode or buffer clone,
/// and guarantees animated/oversized images become compact static thumbnails.
pub fn read_thumbnail_image(
    path: &Path,
    expected: ImageFormat,
    max_bytes: u64,
    svg_renderer: gpui_kit::SvgRenderer,
) -> Result<ImageBytes, String> {
    let image = read_image_preview(path, expected, max_bytes)?;
    let to_decode = match plan_thumbnail_decode(image)? {
        ThumbnailDecodePlan::ReturnDirect(direct) => return Ok(direct),
        ThumbnailDecodePlan::DecodeToStaticPng(img) => img,
    };
    let decoded = gpui_kit::Image::from_bytes(to_decode.format, to_decode.bytes)
        .to_image_data(svg_renderer)
        .map_err(|error| format!("サムネイルのデコードに失敗しました: {error}"))?;
    let size = decoded.size(0);
    let src_w = u32::try_from(size.width.0).unwrap_or(0);
    let src_h = u32::try_from(size.height.0).unwrap_or(0);
    if src_w == 0 || src_h == 0 {
        return Err("サムネイルの寸法が不正です".to_string());
    }
    let (dst_w, dst_h) = thumbnail_target_dimensions(src_w, src_h, MAX_THUMBNAIL_EDGE_PX);
    let bgra = decoded
        .as_bytes(0)
        .ok_or_else(|| "サムネイルのピクセルデータを取得できませんでした".to_string())?;
    let rgba = downsample_bgra_to_rgba(bgra, src_w, src_h, dst_w, dst_h)
        .ok_or_else(|| "サムネイルの縮小に失敗しました".to_string())?;
    let png = encode_rgba_png(&rgba, dst_w, dst_h)
        .ok_or_else(|| "サムネイル PNG の生成に失敗しました".to_string())?;
    Ok(ImageBytes {
        format: ImageFormat::Png,
        bytes: png,
    })
}
