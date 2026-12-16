// SPDX-License-Identifier: AGPL-3.0-or-later
//! Preview navigation and keyboard workflow tests.

use super::{
    declared_dimensions, downsample_bgra_to_rgba, encode_rgba_png, preview_key_action,
    preview_parent, previewable_indices, sniff_image_format, step_preview_index,
    thumbnail_target_dimensions, ImageDimensions, ImageFormat, PreviewKeyAction,
};
use crate::model::Entry;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

fn entry(name: &str, is_dir: bool, is_symlink: bool) -> Entry {
    Entry {
        name: OsString::from(name),
        name_text: name.to_string(),
        sort_key: name.to_lowercase(),
        path: PathBuf::from(format!("/work/{name}")),
        is_dir,
        is_file: false,
        is_symlink,
        size: 1,
        modified: None,
    }
}

fn listing() -> Vec<Entry> {
    vec![
        entry("sub", true, false),
        entry("a.txt", false, false),
        entry("link.txt", false, true),
        entry("b.txt", false, false),
    ]
}

#[test]
fn previewable_indices_skip_folders_and_symlinks() {
    let entries = listing();
    assert_eq!(previewable_indices(&entries), vec![1, 3]);
    assert!(previewable_indices(&[]).is_empty());
    assert!(previewable_indices(&entries[..1]).is_empty());
}

#[test]
fn preview_navigation_wraps_and_skips_unpreviewable_rows() {
    let entries = listing();
    assert_eq!(step_preview_index(&entries, None, 1), Some(1));
    assert_eq!(step_preview_index(&entries, None, -1), Some(3));
    assert_eq!(step_preview_index(&entries, Some(1), 1), Some(3));
    assert_eq!(step_preview_index(&entries, Some(3), 1), Some(1));
    assert_eq!(step_preview_index(&entries, Some(3), -1), Some(1));
    assert_eq!(step_preview_index(&entries, Some(1), -1), Some(3));
    // Focusing a folder/symlink still lands on a usable neighbour.
    assert_eq!(step_preview_index(&entries, Some(0), 1), Some(1));
    assert_eq!(step_preview_index(&entries, Some(2), -1), Some(1));
    assert_eq!(step_preview_index(&entries, Some(2), 1), Some(3));
}

#[test]
fn preview_navigation_zero_delta_keeps_current_or_falls_forward() {
    let entries = listing();
    // A previewable current row comes back unchanged: with delta 0 the
    // wrapped position arithmetic is a no-op.
    assert_eq!(step_preview_index(&entries, Some(1), 0), Some(1));
    assert_eq!(step_preview_index(&entries, Some(3), 0), Some(3));
    // A non-previewable current row (folder/symlink/stale index) takes the
    // fallback branch. delta 0 is not < 0, so it lands on the first
    // previewable slot after the focused row, wrapping to the first one
    // when the focused row is at or past the last previewable slot.
    assert_eq!(step_preview_index(&entries, Some(0), 0), Some(1));
    assert_eq!(step_preview_index(&entries, Some(2), 0), Some(3));
    assert_eq!(step_preview_index(&entries, Some(9), 0), Some(1));
}

#[test]
fn preview_navigation_without_previewable_entries_is_noop() {
    let entries = vec![entry("dir", true, false), entry("link", false, true)];
    assert_eq!(step_preview_index(&entries, Some(0), 1), None);
    assert_eq!(step_preview_index(&[], None, -1), None);
}

#[test]
fn preview_navigation_forward_wraps_to_first_from_unpreviewable_tail() {
    // The only previewable row ends before the last entry (a trailing
    // symlink). Focusing that tail row and stepping forward must fall back
    // to the first previewable row (the delta >= 0 branch at the edge).
    let entries = vec![entry("a.txt", false, false), entry("link", false, true)];
    assert_eq!(step_preview_index(&entries, Some(1), 1), Some(0));
    // A stale index past the listing wraps the same way.
    assert_eq!(step_preview_index(&entries, Some(9), 1), Some(0));
}

#[test]
fn preview_new_tab_target_is_the_files_parent() {
    assert_eq!(
        preview_parent(Path::new("/work/docs/a.txt")),
        Some(Path::new("/work/docs"))
    );
    assert_eq!(preview_parent(Path::new("/a.txt")), Some(Path::new("/")));
    // A bare file name has no directory to open in a tab.
    assert_eq!(preview_parent(Path::new("a.txt")), None);
    assert_eq!(preview_parent(Path::new("/")), None);
}

#[test]
fn preview_keys_keep_close_and_add_navigation_and_new_tab() {
    assert_eq!(preview_key_action("escape", false), PreviewKeyAction::Close);
    assert_eq!(preview_key_action("space", false), PreviewKeyAction::Close);
    assert_eq!(preview_key_action("f3", false), PreviewKeyAction::Close);
    assert_eq!(preview_key_action("down", false), PreviewKeyAction::Next);
    assert_eq!(preview_key_action("up", false), PreviewKeyAction::Prev);
    assert_eq!(
        preview_key_action("enter", true),
        PreviewKeyAction::OpenNewTab
    );
    // Unmodified Enter and modified arrows stay inert: the normal keymap
    // (Enter = open with the system app, Ctrl+arrows = history) is untouched.
    assert_eq!(preview_key_action("enter", false), PreviewKeyAction::None);
    assert_eq!(preview_key_action("down", true), PreviewKeyAction::None);
    assert_eq!(preview_key_action("f2", false), PreviewKeyAction::None);
}

#[test]
fn thumbnail_target_dimensions_preserves_aspect_and_caps_at_max_edge() {
    assert_eq!(thumbnail_target_dimensions(4000, 3000, 128), (128, 96));
    assert_eq!(thumbnail_target_dimensions(3000, 4000, 128), (96, 128));
    assert_eq!(thumbnail_target_dimensions(64, 48, 128), (64, 48));
    assert_eq!(thumbnail_target_dimensions(128, 128, 128), (128, 128));
    // Extreme aspect ratios never collapse to 0 px on the short edge.
    assert_eq!(thumbnail_target_dimensions(10_000, 1, 128), (128, 1));
    assert_eq!(thumbnail_target_dimensions(1, 10_000, 128), (1, 128));
    assert_eq!(thumbnail_target_dimensions(0, 100, 128), (0, 0));
}

#[test]
fn downsample_bgra_to_rgba_averages_and_swaps_channels() {
    // 2x2 BGRA image: left column pure red (B=0,G=0,R=255,A=255),
    // right column pure blue (B=255,G=0,R=0,A=255).
    let bgra = vec![
        0, 0, 255, 255, 255, 0, 0, 255, // row 0
        0, 0, 255, 255, 255, 0, 0, 255, // row 1
    ];
    let rgba = downsample_bgra_to_rgba(&bgra, 2, 2, 1, 1).expect("downsample 2x2->1x1");
    assert_eq!(rgba, vec![128, 0, 128, 255]);
    // Reject truncated buffers.
    assert!(downsample_bgra_to_rgba(&bgra[..4], 2, 2, 1, 1).is_none());
}

#[test]
fn encode_rgba_png_produces_valid_sniffable_png_with_declared_dimensions() {
    let rgba = [255u8, 128, 64, 255].repeat(32 * 24);
    let png = encode_rgba_png(&rgba, 32, 24).expect("encode 32x24 png");
    assert_eq!(sniff_image_format(&png), Some(ImageFormat::Png));
    assert_eq!(
        declared_dimensions(&png),
        Some(ImageDimensions {
            width: 32,
            height: 24,
        })
    );
    // Verify multi-block (>65535 raw bytes) 128x128 RGBA PNG succeeds too.
    let large_rgba = [10u8, 20, 30, 255].repeat(128 * 128);
    let large_png = encode_rgba_png(&large_rgba, 128, 128).expect("encode 128x128 png");
    assert_eq!(sniff_image_format(&large_png), Some(ImageFormat::Png));
    assert_eq!(
        declared_dimensions(&large_png),
        Some(ImageDimensions {
            width: 128,
            height: 128,
        })
    );
    assert!(large_png.len() < 70 * 1024);
}

fn build_gif_frames(width: u16, height: u16, frame_count: usize) -> Vec<u8> {
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&width.to_le_bytes());
    gif.extend_from_slice(&height.to_le_bytes());
    gif.extend_from_slice(&[0x00, 0x00, 0x00]); // no GCT
    for _ in 0..frame_count {
        gif.push(0x2c); // Image Descriptor
        gif.extend_from_slice(&0u16.to_le_bytes());
        gif.extend_from_slice(&0u16.to_le_bytes());
        gif.extend_from_slice(&width.to_le_bytes());
        gif.extend_from_slice(&height.to_le_bytes());
        gif.push(0x00); // no LCT
        gif.push(0x02); // LZW min code size
        gif.push(0x02); // 2-byte sub-block
        gif.extend_from_slice(&[0x4c, 0x01]);
        gif.push(0x00); // sub-block terminator
    }
    gif.push(0x3b); // Trailer
    gif
}

fn build_animated_webp(width: u32, height: u32, frame_count: usize) -> Vec<u8> {
    let mut body = Vec::new();
    // VP8X chunk (flags=0x02 animation, canvas w-1, h-1)
    let mut vp8x = vec![0x02, 0, 0, 0];
    let w = width - 1;
    let h = height - 1;
    vp8x.extend_from_slice(&[
        (w & 0xff) as u8,
        ((w >> 8) & 0xff) as u8,
        ((w >> 16) & 0xff) as u8,
        (h & 0xff) as u8,
        ((h >> 8) & 0xff) as u8,
        ((h >> 16) & 0xff) as u8,
    ]);
    body.extend_from_slice(b"VP8X");
    body.extend_from_slice(&(vp8x.len() as u32).to_le_bytes());
    body.extend_from_slice(&vp8x);
    for _ in 0..frame_count {
        let anmf = [0u8; 16];
        body.extend_from_slice(b"ANMF");
        body.extend_from_slice(&(anmf.len() as u32).to_le_bytes());
        body.extend_from_slice(&anmf);
    }
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((4 + body.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(&body);
    out
}

fn build_apng_header(width: u32, height: u32, num_frames: u32) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 6;
    super::push_png_chunk(&mut out, b"IHDR", &ihdr);
    let mut actl = [0u8; 8];
    actl[0..4].copy_from_slice(&num_frames.to_be_bytes());
    super::push_png_chunk(&mut out, b"acTL", &actl);
    super::push_png_chunk(&mut out, b"IEND", &[]);
    out
}

#[test]
fn plan_thumbnail_decode_returns_small_static_raster_directly_without_decode() {
    let rgba = [255u8, 0, 0, 255].repeat(64 * 64);
    let png = encode_rgba_png(&rgba, 64, 64).expect("encode 64x64 png");
    let plan = super::plan_thumbnail_decode(super::ImageBytes {
        format: ImageFormat::Png,
        bytes: png.clone(),
    })
    .expect("64x64 static png should succeed");
    assert_eq!(
        plan,
        super::ThumbnailDecodePlan::ReturnDirect(super::ImageBytes {
            format: ImageFormat::Png,
            bytes: png,
        })
    );
}

#[test]
fn plan_thumbnail_decode_marks_oversized_raster_for_downsampling() {
    let rgba = [0u8, 255, 0, 255].repeat(200 * 100);
    let png = encode_rgba_png(&rgba, 200, 100).expect("encode 200x100 png");
    let plan = super::plan_thumbnail_decode(super::ImageBytes {
        format: ImageFormat::Png,
        bytes: png,
    })
    .expect("200x100 static png should plan downsample");
    assert!(matches!(
        plan,
        super::ThumbnailDecodePlan::DecodeToStaticPng(_)
    ));
}

#[test]
fn gif_first_frame_extraction_slices_multi_frame_gif_to_single_frame() {
    let multi = build_gif_frames(64, 64, 25);
    assert_eq!(super::gif_frame_count(&multi), 25);

    let plan = super::plan_thumbnail_decode(super::ImageBytes {
        format: ImageFormat::Gif,
        bytes: multi.clone(),
    })
    .expect("64x64 multi-frame gif should slice to single frame");
    match plan {
        super::ThumbnailDecodePlan::ReturnDirect(single) => {
            assert_eq!(single.format, ImageFormat::Gif);
            assert_eq!(super::gif_frame_count(&single.bytes), 1);
            assert!(single.bytes.len() < multi.len());
        }
        other => panic!("expected ReturnDirect single-frame gif, got {other:?}"),
    }

    // Larger multi-frame GIF also slices to 1 frame before decoding.
    let large_multi = build_gif_frames(256, 256, 25);
    let large_plan = super::plan_thumbnail_decode(super::ImageBytes {
        format: ImageFormat::Gif,
        bytes: large_multi,
    })
    .expect("256x256 multi-frame gif should slice to single frame before decode");
    match large_plan {
        super::ThumbnailDecodePlan::DecodeToStaticPng(single) => {
            assert_eq!(super::gif_frame_count(&single.bytes), 1);
        }
        other => panic!("expected DecodeToStaticPng single-frame gif, got {other:?}"),
    }
}

#[test]
fn animated_webp_and_apng_enforce_frame_and_total_pixel_budgets() {
    // 1000x1000 x 20 frames = 20M pixels (> MAX_THUMBNAIL_ANIMATED_PIXELS 16M).
    let heavy_webp = build_animated_webp(1000, 1000, 20);
    assert_eq!(super::webp_frame_count(&heavy_webp), 20);
    let err = super::plan_thumbnail_decode(super::ImageBytes {
        format: ImageFormat::Webp,
        bytes: heavy_webp,
    })
    .unwrap_err();
    assert!(err.contains("総ピクセル数が大きすぎます"), "{err}");

    // Exceeding MAX_THUMBNAIL_ANIMATED_FRAMES (120) on small canvas is rejected too.
    let many_frames_webp = build_animated_webp(64, 64, 150);
    let err = super::plan_thumbnail_decode(super::ImageBytes {
        format: ImageFormat::Webp,
        bytes: many_frames_webp,
    })
    .unwrap_err();
    assert!(err.contains("フレーム数が多すぎます"), "{err}");

    // Moderate animated WebP (64x64 x 10 frames) is decoded to a static PNG.
    let small_webp = build_animated_webp(64, 64, 10);
    assert!(matches!(
        super::plan_thumbnail_decode(super::ImageBytes {
            format: ImageFormat::Webp,
            bytes: small_webp,
        })
        .expect("small animated webp should plan static PNG"),
        super::ThumbnailDecodePlan::DecodeToStaticPng(_)
    ));

    // APNG frame count is parsed from acTL and bounded.
    let heavy_apng = build_apng_header(1000, 1000, 20);
    assert_eq!(super::apng_frame_count(&heavy_apng), 20);
    let err = super::plan_thumbnail_decode(super::ImageBytes {
        format: ImageFormat::Png,
        bytes: heavy_apng,
    })
    .unwrap_err();
    assert!(err.contains("総ピクセル数が大きすぎます"), "{err}");
}

#[test]
fn svg_dimensions_and_thumbnail_caps_prevent_unbounded_rasterization() {
    assert_eq!(
        super::svg_declared_dimensions(
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48"></svg>"#
        ),
        Some(ImageDimensions {
            width: 64,
            height: 48,
        })
    );
    assert_eq!(
        super::svg_declared_dimensions(
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 128"></svg>"#
        ),
        Some(ImageDimensions {
            width: 256,
            height: 128,
        })
    );
    // Small SVG returns directly without rasterizing.
    let small_svg =
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"></svg>"#.to_vec();
    assert!(matches!(
        super::plan_thumbnail_decode(super::ImageBytes {
            format: ImageFormat::Svg,
            bytes: small_svg,
        })
        .expect("small svg should return directly"),
        super::ThumbnailDecodePlan::ReturnDirect(_)
    ));

    // Huge SVG canvas is rejected before rasterization.
    let bomb_svg =
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="50000" height="50000"></svg>"#.to_vec();
    let err = super::plan_thumbnail_decode(super::ImageBytes {
        format: ImageFormat::Svg,
        bytes: bomb_svg,
    })
    .unwrap_err();
    assert!(err.contains("ピクセル数が大きすぎます"), "{err}");

    // Oversized SVG payload (> MAX_SVG_THUMBNAIL_BYTES) is rejected.
    let mut huge_bytes =
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">"#.to_vec();
    huge_bytes.resize(super::MAX_SVG_THUMBNAIL_BYTES as usize + 16, b' ');
    let err = super::plan_thumbnail_decode(super::ImageBytes {
        format: ImageFormat::Svg,
        bytes: huge_bytes,
    })
    .unwrap_err();
    assert!(err.contains("大きすぎます"), "{err}");
}
