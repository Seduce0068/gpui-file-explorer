// SPDX-License-Identifier: AGPL-3.0-or-later
//! Read-only text preview for the selected file (Space / F3).
//!
//! Safety/conservatism:
//! - symlinks are refused (no reading through links),
//! - only regular files are previewed,
//! - at most `max_bytes` are read (larger files are truncated with a flag),
//! - files with a NUL byte in the bytes actually read are treated as binary
//!   and refused,
//! - invalid UTF-8 is replaced (lossy) instead of failing.
//!
//! GPUI-free so the logic can be unit tested headlessly.

use std::io::Read;
use std::path::Path;

use gpui_kit::ImageFormat;

use crate::strings::STATUS_SYMLINK_NO_PREVIEW;

/// Default maximum number of bytes read for a text preview.
pub const MAX_PREVIEW_BYTES: u64 = 256 * 1024;
/// Maximum image size loaded for an image preview (8 MiB).
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
/// Reject images whose declared pixel count exceeds this (DoS guard: note
/// limits are advisory in `image 0.25`, so check the header ourselves).
pub const MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;
/// Maximum thumbnail edge length (pixels). Larger images are downsampled on the
/// background thread before being cached and handed to GPUI.
pub const MAX_THUMBNAIL_EDGE_PX: u32 = 128;
/// Maximum number of frames accepted in an animated image preview (GIF/WebP/APNG).
pub const MAX_ANIMATED_FRAMES: u64 = 512;
/// Maximum number of frames accepted when decoding an animated image that cannot
/// be sliced to its first frame before thumbnail decoding (e.g. animated WebP).
pub const MAX_THUMBNAIL_ANIMATED_FRAMES: u64 = 120;
/// Maximum total decoded pixels across all frames for animated thumbnail decoding
/// (16M pixels = 64 MiB RGBA).
pub const MAX_THUMBNAIL_ANIMATED_PIXELS: u64 = 16 * 1024 * 1024;
/// Maximum SVG file size (bytes) accepted for automatic directory thumbnails.
pub const MAX_SVG_THUMBNAIL_BYTES: u64 = 512 * 1024;
/// Maximum declared SVG pixel area accepted for automatic directory thumbnails.
pub const MAX_THUMBNAIL_SVG_PIXELS: u64 = 16 * 1024 * 1024;

/// Width/height declared by an image header. Pure and I/O-free: callers run
/// this on the already-read leading bytes before GPUI starts a decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageDimensions {
    pub width: u32,
    pub height: u32,
}

fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn le_u24(bytes: &[u8], at: usize) -> Option<u32> {
    Some(
        u32::from(*bytes.get(at)?)
            | (u32::from(*bytes.get(at + 1)?) << 8)
            | (u32::from(*bytes.get(at + 2)?) << 16),
    )
}

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Read PNG IHDR width/height (big-endian u32 at bytes 16..24).
fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

/// GIF logical screen descriptor: two little-endian u16 after the 6-byte magic.
fn gif_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 10 || !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return None;
    }
    Some(ImageDimensions {
        width: u32::from(le_u16(bytes, 6)?),
        height: u32::from(le_u16(bytes, 8)?),
    })
}

/// Walk RIFF chunks (skipping ALPH/ICC/animation extras) until a VP8/VP8L/
/// VP8X payload declares the canvas size. Chunk sizes are untrusted, so every
/// offset is bounds-checked and the loop is bounded.
fn webp_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 20 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let mut offset = 12usize;
    for _ in 0..8 {
        let header_end = offset.checked_add(8)?;
        let size = le_u32(bytes, offset + 4)? as usize;
        let data = header_end;
        let end = data.checked_add(size)?;
        if end > bytes.len() {
            return None;
        }
        match &bytes[offset..offset + 4] {
            b"VP8 " => {
                // 3-byte frame tag + 0x9d 0x01 0x2a sync, then 14-bit W/H.
                if size < 10
                    || bytes[data + 3] != 0x9d
                    || bytes[data + 4] != 0x01
                    || bytes[data + 5] != 0x2a
                {
                    return None;
                }
                return Some(ImageDimensions {
                    width: u32::from(le_u16(bytes, data + 6)? & 0x3fff),
                    height: u32::from(le_u16(bytes, data + 8)? & 0x3fff),
                });
            }
            b"VP8L" => {
                // 0x2f signature + 4 bytes: 14 bits (w-1), 14 bits (h-1).
                if size < 5 || bytes[data] != 0x2f {
                    return None;
                }
                let bits = le_u32(bytes, data + 1)?;
                return Some(ImageDimensions {
                    width: (bits & 0x3fff) + 1,
                    height: ((bits >> 14) & 0x3fff) + 1,
                });
            }
            b"VP8X" => {
                // flags(1) + reserved(3) + canvas_w-1 (24) + canvas_h-1 (24).
                if size < 10 {
                    return None;
                }
                return Some(ImageDimensions {
                    width: le_u24(bytes, data + 4)? + 1,
                    height: le_u24(bytes, data + 7)? + 1,
                });
            }
            _ => {}
        }
        // RIFF chunks are padded to an even byte boundary.
        offset = end.checked_add(size & 1)?;
    }
    None
}

/// JPEG: scan markers after SOI for the first SOF segment. Standalone markers
/// have no length; DHT/JPG/DAC share the 0xC0..0xCF range but are not frames.
fn jpeg_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut at = 2usize;
    for _ in 0..256 {
        while bytes.get(at) == Some(&0xff) {
            at += 1;
        }
        let marker = *bytes.get(at)?;
        at += 1;
        if marker == 0xd9 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        let len = usize::from(be_u16(bytes, at)?);
        if len < 2 {
            return None;
        }
        let is_sof = (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        if is_sof {
            if len < 7 {
                return None;
            }
            return Some(ImageDimensions {
                height: u32::from(be_u16(bytes, at + 3)?),
                width: u32::from(be_u16(bytes, at + 5)?),
            });
        }
        at = at.checked_add(len)?;
        if at > bytes.len() {
            return None;
        }
    }
    None
}

/// BMP: 40-byte BITMAPINFOHEADER uses signed i32 W/H; the 12-byte CORE header
/// uses u16. Negative heights (top-down DIBs) are reported as magnitudes.
fn bmp_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    // The CORE header is only 22 bytes in total; the longer variants are
    // bounds-checked by the individual field reads below.
    if !bytes.starts_with(b"BM") || bytes.len() < 18 {
        return None;
    }
    match le_u32(bytes, 14)? {
        size if size >= 40 => {
            let width = i32::from_le_bytes(bytes.get(18..22)?.try_into().ok()?);
            let height = i32::from_le_bytes(bytes.get(22..26)?.try_into().ok()?);
            Some(ImageDimensions {
                width: width.unsigned_abs(),
                height: height.unsigned_abs(),
            })
        }
        12 => Some(ImageDimensions {
            width: u32::from(le_u16(bytes, 18)?),
            height: u32::from(le_u16(bytes, 20)?),
        }),
        _ => None,
    }
}

/// TIFF: follow the byte-order-mark and read tags 0x0100/0x0101 from the first
/// IFD. Both SHORT and LONG values fit inline in the 4-byte value field.
fn tiff_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    let little = match bytes.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let pair = bytes.get(at..at + 2)?;
        Some(if little {
            u16::from_le_bytes(pair.try_into().ok()?)
        } else {
            u16::from_be_bytes(pair.try_into().ok()?)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let quad = bytes.get(at..at + 4)?;
        Some(if little {
            u32::from_le_bytes(quad.try_into().ok()?)
        } else {
            u32::from_be_bytes(quad.try_into().ok()?)
        })
    };
    let ifd = u32_at(4)? as usize;
    let count = usize::from(u16_at(ifd)?);
    if count == 0 || count > 512 {
        return None;
    }
    let mut width = None;
    let mut height = None;
    for index in 0..count {
        let at = ifd.checked_add(2)?.checked_add(index.checked_mul(12)?)?;
        if at.checked_add(12)? > bytes.len() {
            return None;
        }
        match u16_at(at)? {
            0x0100 => {
                width = Some(match u16_at(at + 2)? {
                    3 => u32::from(u16_at(at + 8)?),
                    4 => u32_at(at + 8)?,
                    _ => return None,
                })
            }
            0x0101 => {
                height = Some(match u16_at(at + 2)? {
                    3 => u32::from(u16_at(at + 8)?),
                    4 => u32_at(at + 8)?,
                    _ => return None,
                })
            }
            _ => {}
        }
    }
    Some(ImageDimensions {
        width: width?,
        height: height?,
    })
}

/// ICO: the first 16-byte directory entry stores W/H in bytes (0 means 256).
fn ico_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if !bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) || bytes.len() < 24 {
        return None;
    }
    if le_u16(bytes, 4)? == 0 {
        return None;
    }
    let width = if bytes[6] == 0 {
        256
    } else {
        u32::from(bytes[6])
    };
    let height = if bytes[7] == 0 {
        256
    } else {
        u32::from(bytes[7])
    };
    Some(ImageDimensions { width, height })
}

/// PNM: ASCII width/height tokens after the P1..P6 magic, skipping comments.
fn pnm_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    if bytes.len() < 2 || bytes[0] != b'P' || !(b'1'..=b'6').contains(&bytes[1]) {
        return None;
    }
    let mut at = 2usize;
    let mut tokens = [0u32; 2];
    for token in &mut tokens {
        loop {
            while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            if bytes.get(at) == Some(&b'#') {
                while at < bytes.len() && !matches!(bytes[at], b'\n' | b'\r') {
                    at += 1;
                }
                continue;
            }
            break;
        }
        let start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if start == at {
            return None;
        }
        *token = std::str::from_utf8(bytes.get(start..at)?)
            .ok()?
            .parse()
            .ok()?;
    }
    Some(ImageDimensions {
        width: tokens[0],
        height: tokens[1],
    })
}

/// Declared raster dimensions, or `None` when the header is truncated or uses
/// a format without a fixed-size dimension field.
///
/// SVG is intentionally excluded: its size is expressed as CSS lengths or a
/// `viewBox` in arbitrary text, and GPUI's vector rasterizer applies its own
/// limits; parsing it here would require a full XML parser and a new
/// dependency. All raster formats supported by [`image_format_for_name`] are
/// covered, so the 64M-pixel guard can no longer be bypassed by changing the
/// file extension.
pub fn declared_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    match sniff_image_format(bytes)? {
        ImageFormat::Png => {
            png_dimensions(bytes).map(|(width, height)| ImageDimensions { width, height })
        }
        ImageFormat::Jpeg => jpeg_dimensions(bytes),
        ImageFormat::Webp => webp_dimensions(bytes),
        ImageFormat::Gif => gif_dimensions(bytes),
        ImageFormat::Bmp => bmp_dimensions(bytes),
        ImageFormat::Tiff => tiff_dimensions(bytes),
        ImageFormat::Ico => ico_dimensions(bytes),
        ImageFormat::Pnm => pnm_dimensions(bytes),
        ImageFormat::Svg => None,
    }
}

/// Common pixel-budget predicate for every declared raster size.
pub fn pixels_exceed_limit(width: u32, height: u32) -> bool {
    u64::from(width).saturating_mul(u64::from(height)) > MAX_IMAGE_PIXELS
}

/// Total decoded pixel-budget predicate across `frames` frames.
pub fn total_pixels_exceed_limit(width: u32, height: u32, frames: u64, max_pixels: u64) -> bool {
    u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(frames.max(1))
        > max_pixels
}

/// Skip a GIF sub-block chain starting at `at`, returning the index immediately
/// after the terminating `0x00` byte.
fn gif_skip_sub_blocks(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let len = usize::from(*bytes.get(at)?);
        at += 1;
        if len == 0 {
            return Some(at);
        }
        at = at.checked_add(len)?;
        if at > bytes.len() {
            return None;
        }
    }
}

/// Walk GIF blocks to count image descriptors (`0x2C`), stopping early once
/// `MAX_ANIMATED_FRAMES + 1` frames are seen. Header-only or single-frame GIFs
/// return `1`.
pub fn gif_frame_count(bytes: &[u8]) -> u64 {
    if bytes.len() < 13 || !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return 1;
    }
    let mut at = 13usize;
    let packed = bytes[10];
    if packed & 0x80 != 0 {
        let gct_len = 3usize << ((packed & 0x07) + 1);
        at = match at.checked_add(gct_len) {
            Some(next) if next <= bytes.len() => next,
            _ => return 1,
        };
    }
    let mut frames = 0u64;
    let cap = MAX_ANIMATED_FRAMES.saturating_add(1);
    while at < bytes.len() && frames < cap {
        match bytes[at] {
            0x3b => break, // Trailer
            0x21 => {
                // Extension introducer: 1-byte label + sub-blocks
                let Some(next) = at
                    .checked_add(2)
                    .and_then(|p| gif_skip_sub_blocks(bytes, p))
                else {
                    break;
                };
                at = next;
            }
            0x2c => {
                // Image Descriptor: 1 introducer + 9 header bytes
                frames += 1;
                let Some(local_packed) = bytes.get(at + 9).copied() else {
                    break;
                };
                let mut pos = match at.checked_add(10) {
                    Some(p) if p <= bytes.len() => p,
                    _ => break,
                };
                if local_packed & 0x80 != 0 {
                    let lct_len = 3usize << ((local_packed & 0x07) + 1);
                    pos = match pos.checked_add(lct_len) {
                        Some(p) if p <= bytes.len() => p,
                        _ => break,
                    };
                }
                // 1 byte LZW minimum code size + image data sub-blocks
                let Some(next) = pos
                    .checked_add(1)
                    .and_then(|p| gif_skip_sub_blocks(bytes, p))
                else {
                    break;
                };
                at = next;
            }
            _ => break,
        }
    }
    frames.max(1)
}

/// Slice a multi-frame GIF down to a spec-valid single-frame GIF containing
/// only its first image descriptor (plus global header/color table/preceding
/// extensions) followed by the `0x3B` GIF trailer.
///
/// Used for thumbnails so GPUI's GIF decoder never decodes or allocates frames
/// beyond frame 0.
pub fn extract_gif_first_frame(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 13 || !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return None;
    }
    let mut at = 13usize;
    let packed = bytes[10];
    if packed & 0x80 != 0 {
        let gct_len = 3usize << ((packed & 0x07) + 1);
        at = at.checked_add(gct_len)?;
        if at > bytes.len() {
            return None;
        }
    }
    while at < bytes.len() {
        match bytes[at] {
            0x3b => return None,
            0x21 => {
                at = gif_skip_sub_blocks(bytes, at.checked_add(2)?)?;
            }
            0x2c => {
                let local_packed = *bytes.get(at + 9)?;
                let mut pos = at.checked_add(10)?;
                if pos > bytes.len() {
                    return None;
                }
                if local_packed & 0x80 != 0 {
                    let lct_len = 3usize << ((local_packed & 0x07) + 1);
                    pos = pos.checked_add(lct_len)?;
                    if pos > bytes.len() {
                        return None;
                    }
                }
                let frame_end = gif_skip_sub_blocks(bytes, pos.checked_add(1)?)?;
                let mut out = Vec::with_capacity(frame_end + 1);
                out.extend_from_slice(&bytes[..frame_end]);
                out.push(0x3b);
                return Some(out);
            }
            _ => return None,
        }
    }
    None
}

/// Count `ANMF` animation frame chunks in a RIFF/WebP container, stopping early
/// once `MAX_ANIMATED_FRAMES + 1` frames are seen. Static WebPs return `1`.
pub fn webp_frame_count(bytes: &[u8]) -> u64 {
    if bytes.len() < 20 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return 1;
    }
    let mut offset = 12usize;
    let mut frames = 0u64;
    let cap = MAX_ANIMATED_FRAMES.saturating_add(1);
    let mut chunks_scanned = 0usize;
    while offset.saturating_add(8) <= bytes.len() && frames < cap && chunks_scanned < 4096 {
        chunks_scanned += 1;
        let Some(size_u32) = le_u32(bytes, offset + 4) else {
            break;
        };
        let size = size_u32 as usize;
        let Some(end) = offset.checked_add(8).and_then(|d| d.checked_add(size)) else {
            break;
        };
        if end > bytes.len() {
            break;
        }
        if &bytes[offset..offset + 4] == b"ANMF" {
            frames += 1;
        }
        let Some(next) = end.checked_add(size & 1) else {
            break;
        };
        offset = next;
    }
    frames.max(1)
}

/// Read the APNG `acTL` chunk's `num_frames` field if present before `IDAT`.
/// Static PNGs return `1`.
pub fn apng_frame_count(bytes: &[u8]) -> u64 {
    if !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return 1;
    }
    let mut offset = 8usize;
    let mut chunks_scanned = 0usize;
    while offset.saturating_add(12) <= bytes.len() && chunks_scanned < 128 {
        chunks_scanned += 1;
        let len = u32::from_be_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]) as usize;
        let chunk_type = &bytes[offset + 4..offset + 8];
        let Some(data_end) = offset.checked_add(8).and_then(|d| d.checked_add(len)) else {
            break;
        };
        let Some(next) = data_end.checked_add(4) else {
            break;
        };
        if next > bytes.len() {
            break;
        }
        if chunk_type == b"acTL" && len >= 8 {
            let num_frames = u32::from_be_bytes([
                bytes[offset + 8],
                bytes[offset + 9],
                bytes[offset + 10],
                bytes[offset + 11],
            ]);
            return u64::from(num_frames).max(1);
        }
        if chunk_type == b"IDAT" || chunk_type == b"IEND" {
            break;
        }
        offset = next;
    }
    1
}

/// Declared frame count for formats that support animation (GIF, WebP, APNG).
/// Static formats always return `1`.
pub fn declared_frame_count(format: ImageFormat, bytes: &[u8]) -> u64 {
    match format {
        ImageFormat::Gif => gif_frame_count(bytes),
        ImageFormat::Webp => webp_frame_count(bytes),
        ImageFormat::Png => apng_frame_count(bytes),
        _ => 1,
    }
}

/// Parse an SVG length attribute (e.g. `"128"`, `"128px"`, `"10in"`, `"200pt"`)
/// into CSS pixels at 96 DPI. Percentage lengths return `None` so the caller
/// falls back to `viewBox`.
fn parse_svg_length_px(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.ends_with('%') {
        return None;
    }
    let split = trimmed
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '+' | '-' | 'e' | 'E')))
        .unwrap_or(trimmed.len());
    let value: f64 = trimmed[..split].parse().ok()?;
    if !value.is_finite() || value <= 0.0 {
        return None;
    }
    let unit = trimmed[split..].trim().to_ascii_lowercase();
    let scale = match unit.as_str() {
        "" | "px" => 1.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        _ => return None,
    };
    let px = (value * scale).ceil();
    if !px.is_finite() || px <= 0.0 {
        return None;
    }
    Some(px.min(f64::from(u32::MAX)) as u32)
}

/// Extract an attribute's quoted value from an `<svg ...>` opening tag.
fn extract_svg_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    let name_bytes = name.as_bytes();
    let mut i = 0usize;
    while i + name_bytes.len() < bytes.len() {
        if bytes[i..].len() > name_bytes.len()
            && bytes[i..i + name_bytes.len()].eq_ignore_ascii_case(name_bytes)
        {
            let prev_ok = i == 0
                || bytes[i - 1].is_ascii_whitespace()
                || matches!(bytes[i - 1], b'<' | b'"' | b'\'');
            if prev_ok {
                let mut j = i + name_bytes.len();
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if bytes.get(j) == Some(&b'=') {
                    j += 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if let Some(&quote) = bytes.get(j) {
                        if quote == b'"' || quote == b'\'' {
                            let start = j + 1;
                            if let Some(rel_end) = bytes[start..].iter().position(|&b| b == quote) {
                                return tag.get(start..start + rel_end);
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Header-only parser for declared SVG dimensions from the `<svg ...>` root
/// element (`width`/`height` attributes or `viewBox` fallback) within the first
/// 8 KiB. Returns `None` when no concrete dimensions are declared.
pub fn svg_declared_dimensions(bytes: &[u8]) -> Option<ImageDimensions> {
    let head = &bytes[..bytes.len().min(8192)];
    let text = std::str::from_utf8(head).ok()?;
    let lower = text.to_ascii_lowercase();
    let start = lower.find("<svg")?;
    let rest = text.get(start..)?;
    let end = rest.find('>')?;
    let tag = &rest[..=end];

    let attr_w = extract_svg_attr(tag, "width").and_then(parse_svg_length_px);
    let attr_h = extract_svg_attr(tag, "height").and_then(parse_svg_length_px);
    if let (Some(width), Some(height)) = (attr_w, attr_h) {
        return Some(ImageDimensions { width, height });
    }
    if let Some(vb) = extract_svg_attr(tag, "viewBox") {
        let mut nums = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|part| !part.is_empty());
        let _min_x: f64 = nums.next()?.parse().ok()?;
        let _min_y: f64 = nums.next()?.parse().ok()?;
        let vb_w: f64 = nums.next()?.parse().ok()?;
        let vb_h: f64 = nums.next()?.parse().ok()?;
        if vb_w.is_finite() && vb_h.is_finite() && vb_w > 0.0 && vb_h > 0.0 {
            let width = attr_w.unwrap_or_else(|| vb_w.ceil().min(f64::from(u32::MAX)) as u32);
            let height = attr_h.unwrap_or_else(|| vb_h.ceil().min(f64::from(u32::MAX)) as u32);
            return Some(ImageDimensions { width, height });
        }
    }
    None
}

/// Image format guessed from a file name extension.
pub fn image_format_for_name(name: &str) -> Option<ImageFormat> {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension)?;
    match extension.to_ascii_lowercase().as_str() {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "webp" => Some(ImageFormat::Webp),
        "gif" => Some(ImageFormat::Gif),
        "svg" => Some(ImageFormat::Svg),
        "bmp" => Some(ImageFormat::Bmp),
        "tif" | "tiff" => Some(ImageFormat::Tiff),
        "ico" => Some(ImageFormat::Ico),
        "pbm" | "ppm" | "pgm" | "pnm" => Some(ImageFormat::Pnm),
        _ => None,
    }
}

/// Pure, I/O-free decision for NW09 list/grid thumbnails: may this entry be
/// given a thumbnail load instead of a generic file icon?
///
/// The allowlist is [`image_format_for_name`], i.e. the same extensions the
/// existing decoder handles; `.heic` / `.psd` are image *kinds* according to
/// `icons::kind_for_name` but are not decodable here. The reverse gap is real
/// too: `kind_for_name` classifies `.pbm` / `.ppm` / `.pgm` / `.pnm` as
/// `Unknown` even though this module and `gpui_kit::img` support them, so it is
/// deliberately not used as a gate here (follow-up: align the icon mapping).
/// Symlinks are refused just like in [`read_image_preview`], so a thumbnail
/// never reads through a link. `entry_is_file` is the regular-file flag cached
/// on the entry at construction (built from a metadata stat that rejects
/// FIFOs/sockets/devices); it must come from that cached value, never a fresh
/// stat in the renderer. This helper is only the cheap pre-filter: the bytes
/// actually rendered are loaded through [`read_image_preview`] (byte cap,
/// `O_NOFOLLOW` open, sniffed format, declared-dimension pixel cap with
/// fail-closed raster headers) and cached by the caller, never through an
/// unbounded path read. The caller also checks the entry size against
/// [`MAX_IMAGE_BYTES`] before using this helper's result.
pub fn is_thumbnailable(name: &str, entry_is_symlink: bool, entry_is_file: bool) -> bool {
    !entry_is_symlink && entry_is_file && image_format_for_name(name).is_some()
}

/// An image ready to render: the format that matches the **content**, plus the
/// bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageBytes {
    pub format: ImageFormat,
    pub bytes: Vec<u8>,
}

/// Detect an image format from the file's leading bytes (magic numbers).
///
/// This is deliberately content-based: a file whose extension lies about its
/// contents is still classified correctly, so the renderer never receives
/// bytes in the wrong format (which would fail asynchronously in GPUI and leave
/// the preview stuck on "loading").
pub fn sniff_image_format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some(ImageFormat::Png);
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(ImageFormat::Gif);
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        return Some(ImageFormat::Webp);
    }
    if bytes.starts_with(b"BM") {
        return Some(ImageFormat::Bmp);
    }
    if bytes.starts_with(&[b'I', b'I', 0x2a, 0x00]) || bytes.starts_with(&[b'M', b'M', 0x00, 0x2a])
    {
        return Some(ImageFormat::Tiff);
    }
    if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        return Some(ImageFormat::Ico);
    }
    if bytes.len() >= 2 && bytes[0] == b'P' && matches!(bytes[1], b'1'..=b'6') {
        return Some(ImageFormat::Pnm);
    }
    // SVG is text; look for the root element in the first KiB (it may follow an
    // XML declaration or comments).
    let head = &bytes[..bytes.len().min(1024)];
    if let Ok(text) = std::str::from_utf8(head) {
        if text.contains("<svg") {
            return Some(ImageFormat::Svg);
        }
    }
    None
}

/// Pure predicate for the byte-limit guard shared by the pre-read and
/// post-read checks in [`read_image_preview`]. Kept standalone so the
/// post-read branch can be tested directly without a pseudo-filesystem fixture.
fn bytes_exceed_limit(len: u64, max_bytes: u64) -> bool {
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
fn open_refusing_symlink(path: &Path) -> Result<std::fs::File, String> {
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
fn image_too_large_error(max_bytes: u64) -> String {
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

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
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

/// Result of reading a text preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub text: String,
    /// True when the file is larger than the read limit.
    pub truncated: bool,
    /// Full size of the file in bytes.
    pub size: u64,
}

/// Read a text preview of `path`, reading at most `max_bytes`.
pub fn read_preview(path: &Path, max_bytes: u64) -> Result<Preview, String> {
    let link_metadata =
        std::fs::symlink_metadata(path).map_err(|error| format!("読めません: {error}"))?;
    if link_metadata.file_type().is_symlink() {
        return Err(STATUS_SYMLINK_NO_PREVIEW.to_string());
    }
    if !link_metadata.is_file() {
        return Err("ファイルではありません".to_string());
    }
    let file = open_refusing_symlink(path)?;
    let mut bytes = Vec::new();
    // BC12: read one byte past the limit and decide `truncated` from the
    // bytes actually returned. `metadata.len()` lies on pseudo filesystems
    // and may change between the stat and the read (TOCTOU).
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("読み取りに失敗しました: {error}"))?;
    let truncated = bytes_exceed_limit(bytes.len() as u64, max_bytes);
    if truncated {
        let keep = usize::try_from(max_bytes).unwrap_or(usize::MAX);
        bytes.truncate(keep);
    }
    if bytes.contains(&0) {
        return Err("バイナリファイルはプレビューできません".to_string());
    }
    // Prefer the measured lower bound when the reported size is wrong.
    let size = link_metadata.len().max(bytes.len() as u64);
    Ok(Preview {
        text: String::from_utf8_lossy(&bytes).into_owned(),
        truncated,
        size,
    })
}

// ---------------------------------------------------------------------------
// F6-34 workflow helpers (GPUI-free so the routing can be unit tested).
// ---------------------------------------------------------------------------

/// Whether a visible listing entry can be shown in the read-only preview.
/// Folders and symlinks are refused, matching `open_preview_selected`.
pub fn is_previewable(entry: &crate::model::Entry) -> bool {
    !entry.is_dir && !entry.is_symlink
}

/// Visible-listing indices of the entries that can be previewed.
pub fn previewable_indices(entries: &[crate::model::Entry]) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| is_previewable(entry))
        .map(|(index, _)| index)
        .collect()
}

/// Step through previewable entries, wrapping at either end.
///
/// `current` is an index into the *visible* listing (the same slice the list
/// renders). `None` means no previewable entry is focused yet: a positive
/// `delta` starts at the first one and a negative one at the last. Folders and
/// symlinks are skipped so consecutive previewing never gets stuck.
pub fn step_preview_index(
    entries: &[crate::model::Entry],
    current: Option<usize>,
    delta: isize,
) -> Option<usize> {
    let positions = previewable_indices(entries);
    if positions.is_empty() {
        return None;
    }
    let len = positions.len() as isize;
    let next: usize =
        match current.and_then(|index| positions.iter().position(|&slot| slot == index)) {
            Some(position) => ((position as isize + delta).rem_euclid(len)) as usize,
            None => {
                // The focused row is not itself previewable (a folder/symlink, or
                // a stale index after a re-sort). Pick the nearest usable row in
                // the requested direction, wrapping at the edge.
                let index = current.unwrap_or(0);
                let candidate = if delta < 0 {
                    positions.iter().rposition(|&slot| slot < index)
                } else {
                    positions.iter().position(|&slot| slot > index)
                };
                candidate.unwrap_or_else(|| if delta < 0 { positions.len() - 1 } else { 0 })
            }
        };
    positions.get(next).copied()
}

/// Directory to use when opening a previewed file in a new tab.
///
/// Tabs own directories (not files), so the file's parent is opened and the
/// file itself is selected there. Paths without a parent (a bare file name or
/// a filesystem root) have no usable tab target.
pub fn preview_parent(path: &Path) -> Option<&Path> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
}

/// A key press while the preview overlay owns the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewKeyAction {
    Close,
    Next,
    Prev,
    OpenNewTab,
    None,
}

/// Map a keystroke to a preview action without touching the normal keymap.
/// Escape/Space/F3 keep their existing close behaviour; Up/Down and
/// Ctrl+Enter are new and were previously swallowed while previewing.
pub fn preview_key_action(key: &str, control: bool) -> PreviewKeyAction {
    match (key, control) {
        ("escape" | "space" | "f3", _) => PreviewKeyAction::Close,
        ("down", false) => PreviewKeyAction::Next,
        ("up", false) => PreviewKeyAction::Prev,
        ("enter", true) => PreviewKeyAction::OpenNewTab,
        _ => PreviewKeyAction::None,
    }
}

#[cfg(test)]
mod image_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod workflow_tests;
