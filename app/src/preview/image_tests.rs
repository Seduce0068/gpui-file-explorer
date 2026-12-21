// SPDX-License-Identifier: AGPL-3.0-or-later
//! Image header parsing, frame counting, and thumbnail decode tests.

use super::{
    bytes_exceed_limit, declared_dimensions, image_format_for_name, image_too_large_error,
    is_thumbnailable, open_refusing_symlink, pixels_exceed_limit, png_dimensions,
    read_image_preview, sniff_image_format, ImageDimensions, MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS,
};
use gpui_kit::ImageFormat;
use std::fs;
use std::path::PathBuf;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gpui-fe-image-preview-{tag}-{}-{}",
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
fn detects_formats_case_insensitively() {
    assert_eq!(image_format_for_name("a.PNG"), Some(ImageFormat::Png));
    assert_eq!(image_format_for_name("a.jpeg"), Some(ImageFormat::Jpeg));
    assert_eq!(image_format_for_name("a.JpG"), Some(ImageFormat::Jpeg));
    assert_eq!(image_format_for_name("a.svg"), Some(ImageFormat::Svg));
    assert_eq!(image_format_for_name("a.tif"), Some(ImageFormat::Tiff));
    assert_eq!(image_format_for_name("a.tiff"), Some(ImageFormat::Tiff));
    assert_eq!(image_format_for_name("a.webp"), Some(ImageFormat::Webp));
    assert_eq!(image_format_for_name("a.WEBP"), Some(ImageFormat::Webp));
    assert_eq!(image_format_for_name("a.gif"), Some(ImageFormat::Gif));
    assert_eq!(image_format_for_name("a.GIF"), Some(ImageFormat::Gif));
    assert_eq!(image_format_for_name("a.bmp"), Some(ImageFormat::Bmp));
    assert_eq!(image_format_for_name("a.BMP"), Some(ImageFormat::Bmp));
    assert_eq!(image_format_for_name("a.ico"), Some(ImageFormat::Ico));
    assert_eq!(image_format_for_name("a.ICO"), Some(ImageFormat::Ico));
    assert_eq!(image_format_for_name("a.pbm"), Some(ImageFormat::Pnm));
    assert_eq!(image_format_for_name("a.PPM"), Some(ImageFormat::Pnm));
    assert_eq!(image_format_for_name("a.pgm"), Some(ImageFormat::Pnm));
    assert_eq!(image_format_for_name("a.PNM"), Some(ImageFormat::Pnm));
    assert_eq!(image_format_for_name("a.txt"), None);
    assert_eq!(image_format_for_name("noextension"), None);
}

const PNG_HEADER: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// Minimal PNG whose IHDR declares a 1x1 canvas, so the fail-closed
/// raster-dimension guard in `read_image_preview` accepts it. The 8-byte
/// signature alone now (correctly) fails closed as dimension-less.
fn valid_png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = PNG_HEADER.to_vec();
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes
}

#[test]
fn thumbnail_decision_accepts_decodable_image_names_only() {
    // Every format listed by `image_format_for_name` is thumbnailable,
    // including hidden files and compound names (the last dot wins).
    for name in [
        "photo.png",
        "PHOTO.JPG",
        "photo.jpeg",
        "picture.webp",
        "anim.GIF",
        "vector.svg",
        "scan.tiff",
        "icon.ico",
        "img.pbm",
        ".hidden.png",
        "holiday.photo.PNG",
    ] {
        assert!(is_thumbnailable(name, false, true), "{name}");
    }
    // Non-images and image *kinds* the decoder cannot handle stay on the
    // ordinary icon path.
    for name in [
        "archive.zip",
        "notes.md",
        "noextension",
        "Makefile",
        "photo.heic",
        "photo.avif",
        "photo.psd",
        "photo.raw",
    ] {
        assert!(!is_thumbnailable(name, false, true), "{name}");
    }
}

#[test]
fn thumbnail_decision_covers_pnm_despite_the_icon_kind_gap() {
    // `icons::kind_for_name` still classifies these as `Unknown`, but both
    // this module's format allowlist and `gpui_kit::img` support them.
    // Pin the expectation here so aligning the icon mapping later cannot
    // silently take their thumbnails away.
    for name in ["img.pbm", "img.ppm", "img.pgm", "img.pnm"] {
        assert!(is_thumbnailable(name, false, true), "{name}");
        assert!(!is_thumbnailable(name, true, true), "{name}");
    }
}

#[test]
fn thumbnail_decision_refuses_symlinks() {
    // A symlink may point outside the listed directory; the preview
    // reader rejects links for the same reason.
    assert!(!is_thumbnailable("photo.png", true, true));
    assert!(is_thumbnailable("photo.png", false, true));
    assert!(!is_thumbnailable("notes.md", true, true));
}

#[test]
fn thumbnail_decision_refuses_non_regular_files() {
    // BC02: a FIFO/socket/device with an image extension and a zero
    // reported size passes the byte cap, but `gpui_kit::img` would block
    // forever on `fs::read`. The caller's metadata stat is the only guard.
    for name in ["photo.png", "anim.GIF", "vector.svg"] {
        assert!(!is_thumbnailable(name, false, false), "{name}");
    }
    assert!(is_thumbnailable("photo.png", false, true));
}

#[test]
fn sniffs_magic_numbers() {
    assert_eq!(sniff_image_format(&PNG_HEADER), Some(ImageFormat::Png));
    assert_eq!(
        sniff_image_format(&[0xff, 0xd8, 0xff, 0xe0]),
        Some(ImageFormat::Jpeg)
    );
    assert_eq!(sniff_image_format(b"GIF87a..."), Some(ImageFormat::Gif));
    assert_eq!(sniff_image_format(b"GIF89a..."), Some(ImageFormat::Gif));
    let mut webp = b"RIFF".to_vec();
    webp.extend_from_slice(&[0, 0, 0, 0]);
    webp.extend_from_slice(b"WEBP");
    assert_eq!(sniff_image_format(&webp), Some(ImageFormat::Webp));
    // A RIFF container is not automatically WebP: only the bytes at 8..12
    // decide that, so a WAVE container must not be guessed as an image.
    let mut wave = b"RIFF".to_vec();
    wave.extend_from_slice(&[0, 0, 0, 0]);
    wave.extend_from_slice(b"WAVEfmt ");
    assert!(wave.len() >= 12);
    assert_eq!(sniff_image_format(&wave), None);
    // An 11-byte buffer has no complete 8..12 form tag: the `len() >= 12`
    // guard must reject it instead of slicing out of bounds.
    let mut short_riff = b"RIFF".to_vec();
    short_riff.extend_from_slice(&[0, 0, 0, 0]);
    short_riff.extend_from_slice(b"WAV");
    assert_eq!(short_riff.len(), 11);
    assert_eq!(sniff_image_format(&short_riff), None);
    assert_eq!(sniff_image_format(b"BM....."), Some(ImageFormat::Bmp));
    assert_eq!(
        sniff_image_format(&[b'I', b'I', 0x2a, 0x00]),
        Some(ImageFormat::Tiff)
    );
    // Big-endian TIFF uses the "MM" byte-order mark with magic 0x2a00.
    assert_eq!(
        sniff_image_format(&[b'M', b'M', 0x00, 0x2a]),
        Some(ImageFormat::Tiff)
    );
    assert_eq!(
        sniff_image_format(&[0x00, 0x00, 0x01, 0x00]),
        Some(ImageFormat::Ico)
    );
    assert_eq!(
        sniff_image_format(
            b"P6
1 1
255
"
        ),
        Some(ImageFormat::Pnm)
    );
    assert_eq!(
        sniff_image_format(br#"<?xml version="1.0"?><svg xmlns="..."></svg>"#),
        Some(ImageFormat::Svg)
    );
    assert_eq!(sniff_image_format(b"hello world"), None);
    assert_eq!(sniff_image_format(b""), None);
}

#[test]
fn sniffs_pnm_magic_p1_through_p6_only() {
    // PNM's on-disk magic is P1..P6 (PBM/PGM/PPM in ASCII and raw forms);
    // P0 and P7 are not PNM magics and must not be guessed as any image.
    let cases: &[(&[u8], Option<ImageFormat>)] = &[
        (b"P1", Some(ImageFormat::Pnm)),
        (b"P2", Some(ImageFormat::Pnm)),
        (b"P3", Some(ImageFormat::Pnm)),
        (b"P4", Some(ImageFormat::Pnm)),
        (b"P5", Some(ImageFormat::Pnm)),
        (b"P6", Some(ImageFormat::Pnm)),
        (b"P0", None),
        (b"P7", None),
    ];
    for (magic, expected) in cases {
        assert_eq!(
            sniff_image_format(magic).as_ref(),
            expected.as_ref(),
            "magic {magic:?}"
        );
    }
}

#[test]
fn sniff_image_format_ignores_svg_past_the_first_kib() {
    // The sniffer only decodes the leading 1024 bytes. Keep the positive
    // control on one side of that boundary and the negative case exactly on
    // the other, with otherwise identical ASCII fixtures.
    let mut within = vec![b'a'; 1020];
    within.extend_from_slice(br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#);
    assert_eq!(sniff_image_format(&within), Some(ImageFormat::Svg));

    let mut beyond = vec![b'a'; 1024];
    beyond.extend_from_slice(br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#);
    assert_eq!(sniff_image_format(&beyond), None);
}

#[test]
fn sniff_image_format_rejects_svg_with_an_invalid_utf8_header() {
    // The SVG branch decodes only the leading KiB as UTF-8. Invalid bytes
    // there must make the sniffer fall through to None, not guess a format
    // from the remaining ASCII "<svg" text.
    let mut bytes = vec![0xff, 0xfe, 0x80];
    bytes.extend_from_slice(br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#);
    assert_eq!(sniff_image_format(&bytes), None);
}

#[test]
fn content_wins_over_a_wrong_extension() {
    let dir = scratch("mismatch");
    // A PNG that claims to be a .jpg.
    let path = dir.join("actually-png.jpg");
    fs::write(&path, valid_png(1, 1)).unwrap();
    let read = read_image_preview(&path, ImageFormat::Jpeg, MAX_IMAGE_BYTES).unwrap();
    assert_eq!(read.format, ImageFormat::Png);
    assert_eq!(read.bytes.len(), valid_png(1, 1).len());

    // A text file that claims to be an image.
    let fake = dir.join("not-an-image.png");
    fs::write(&fake, b"just text, no magic").unwrap();
    assert!(read_image_preview(&fake, ImageFormat::Png, MAX_IMAGE_BYTES).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reads_within_limit_and_rejects_oversized() {
    let dir = scratch("limit");
    let path = dir.join("a.png");
    fs::write(&path, valid_png(1, 1)).unwrap();
    assert_eq!(
        read_image_preview(&path, ImageFormat::Png, MAX_IMAGE_BYTES)
            .unwrap()
            .bytes
            .len(),
        valid_png(1, 1).len()
    );

    let big = dir.join("big.png");
    let mut bytes = PNG_HEADER.to_vec();
    bytes.extend(std::iter::repeat_n(0u8, 56));
    fs::write(&big, bytes).unwrap();
    assert!(read_image_preview(&big, ImageFormat::Png, 8).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reads_image_at_exact_limit() {
    let dir = scratch("exact-limit");
    let path = dir.join("exact.png");
    let png = valid_png(1, 1);
    let exact = png.len() as u64;
    fs::write(&path, &png).unwrap();
    let read = read_image_preview(&path, ImageFormat::Png, exact).unwrap();
    assert_eq!(read.bytes.len() as u64, exact);
    // One byte below the real size trips the *pre-read* guard here:
    // `metadata.len()` is already greater than `max_bytes`, so the file
    // is rejected before any bytes are read. The post-read guard uses
    // the same predicate and is covered directly by `bytes_exceed_limit`.
    let error = read_image_preview(&path, ImageFormat::Png, exact - 1).unwrap_err();
    assert!(error.contains("画像が大きすぎます"), "{error}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn raster_without_declared_dimensions_fails_closed() {
    // #45: a raster file whose header declares no dimensions (truncated
    // PNG signature only, truncated GIF header) must be refused instead
    // of reaching the decoder past the pixel cap.
    let dir = scratch("dimensionless");
    let png_path = dir.join("truncated.png");
    fs::write(&png_path, PNG_HEADER).unwrap();
    let error = read_image_preview(&png_path, ImageFormat::Png, MAX_IMAGE_BYTES).unwrap_err();
    assert!(error.contains("寸法情報を確認できません"), "{error}");

    let gif_path = dir.join("truncated.gif");
    fs::write(&gif_path, b"GIF89a").unwrap();
    let error = read_image_preview(&gif_path, ImageFormat::Gif, MAX_IMAGE_BYTES).unwrap_err();
    assert!(error.contains("寸法情報を確認できません"), "{error}");

    // SVG carries no raster dimension field and stays readable.
    let svg_path = dir.join("vector.svg");
    fs::write(
        &svg_path,
        br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"></svg>"#,
    )
    .unwrap();
    let read = read_image_preview(&svg_path, ImageFormat::Svg, MAX_IMAGE_BYTES).unwrap();
    assert_eq!(read.format, ImageFormat::Svg);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bytes_exceed_limit_covers_post_read_boundary() {
    // Directly tests the predicate used by the post-read guard, including
    // the exact-limit case that `reads_image_at_exact_limit` cannot reach.
    assert!(!bytes_exceed_limit(0, 0));
    assert!(bytes_exceed_limit(1, 0));
    assert!(!bytes_exceed_limit(7, 8));
    assert!(!bytes_exceed_limit(8, 8));
    assert!(bytes_exceed_limit(9, 8));
}

#[test]
fn image_too_large_error_uses_human_size_in_the_wording() {
    // The message composer is shared by the pre-read and post-read guards.
    // A real file cannot reach the post-read branch (metadata.len() would
    // trip first), so assert the exact user-visible wording directly,
    // including its `human_size` rendering.
    assert_eq!(
        image_too_large_error(MAX_IMAGE_BYTES),
        "画像が大きすぎます（上限 8.0 M）"
    );
    assert_eq!(
        image_too_large_error(1024),
        "画像が大きすぎます（上限 1.0 K）"
    );
    assert_eq!(image_too_large_error(0), "画像が大きすぎます（上限 0 B）");
}

#[test]
fn rejects_huge_declared_png_dimensions() {
    let dir = scratch("huge-dims");
    let path = dir.join("bomb.png");
    // Valid signature + IHDR chunk declaring 100000x100000 pixels.
    let mut bytes = PNG_HEADER.to_vec();
    bytes.extend_from_slice(&13u32.to_be_bytes()); // IHDR length
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&100_000u32.to_be_bytes());
    bytes.extend_from_slice(&100_000u32.to_be_bytes());
    fs::write(&path, &bytes).unwrap();
    let error = read_image_preview(&path, ImageFormat::Png, 1024).unwrap_err();
    assert!(error.contains("ピクセル数が大きすぎます"), "{error}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn png_dimensions_ignores_non_ihdr_chunks() {
    // A 24-byte PNG-shaped buffer whose 12..16 is not "IHDR": the guard
    // must return None instead of misreading a neighbouring chunk.
    let mut wrong_chunk = PNG_HEADER.to_vec();
    wrong_chunk.extend_from_slice(&13u32.to_be_bytes()); // chunk length
    wrong_chunk.extend_from_slice(b"IDAT"); // not IHDR
    wrong_chunk.extend_from_slice(&10u32.to_be_bytes()); // fake width
    wrong_chunk.extend_from_slice(&10u32.to_be_bytes()); // fake height
    assert_eq!(wrong_chunk.len(), 24);
    assert_eq!(png_dimensions(&wrong_chunk), None);

    // A too-short buffer is likewise refused without panicking.
    assert_eq!(png_dimensions(&wrong_chunk[..23]), None);
}

fn webp_chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(id);
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    if data.len() % 2 == 1 {
        bytes.push(0);
    }
    bytes
}

fn webp_header(chunk: Vec<u8>) -> Vec<u8> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(chunk.len() as u32 + 4).to_le_bytes());
    bytes.extend_from_slice(b"WEBP");
    bytes.extend_from_slice(&chunk);
    bytes
}

/// 40-byte BITMAPINFOHEADER: width/height are signed i32, so a top-down
/// DIB stores its height as a negative value whose magnitude is the size.
fn bmp_info_header(width: i32, height: i32) -> Vec<u8> {
    let mut bmp = b"BM".to_vec();
    bmp.extend_from_slice(&[0u8; 8]);
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&width.to_le_bytes());
    bmp.extend_from_slice(&height.to_le_bytes());
    bmp
}

/// `marker` is the SOF marker byte; callers pass the frame variants they
/// want the scanner to recognise (0xc0 baseline, 0xc2 progressive, ...).
fn jpeg_header(marker: u8, width: u16, height: u16) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xd8, 0xff, marker, 0x00, 0x11, 0x08];
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&[0x01, 0x01, 0x11, 0x00]);
    bytes
}

/// `value_type` is the TIFF field type: 3 (SHORT) stores the value inline
/// in the first two bytes of the value field, 4 (LONG) uses all four.
fn tiff_header_with_type(little: bool, value_type: u16, width: u32, height: u32) -> Vec<u8> {
    let mut bytes = if little {
        b"II*\0".to_vec()
    } else {
        b"MM\0*".to_vec()
    };
    let word = |value: u16| -> Vec<u8> {
        if little {
            value.to_le_bytes().to_vec()
        } else {
            value.to_be_bytes().to_vec()
        }
    };
    let dword = |value: u32| -> Vec<u8> {
        if little {
            value.to_le_bytes().to_vec()
        } else {
            value.to_be_bytes().to_vec()
        }
    };
    bytes.extend_from_slice(&dword(8)); // IFD offset
    bytes.extend_from_slice(&word(2)); // two entries: width, height
    for (tag, value) in [(0x0100u16, width), (0x0101u16, height)] {
        bytes.extend_from_slice(&word(tag));
        bytes.extend_from_slice(&word(value_type));
        bytes.extend_from_slice(&dword(1)); // count
        if value_type == 3 {
            // SHORT is left-aligned in the 4-byte inline value field.
            bytes.extend_from_slice(&word(value as u16));
            bytes.extend_from_slice(&[0, 0]);
        } else {
            bytes.extend_from_slice(&dword(value));
        }
    }
    bytes
}

fn tiff_header(little: bool, width: u32, height: u32) -> Vec<u8> {
    tiff_header_with_type(little, 4, width, height)
}

#[test]
fn declared_dimensions_cover_all_supported_raster_formats() {
    // PNG
    let mut png = PNG_HEADER.to_vec();
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&1000u32.to_be_bytes());
    png.extend_from_slice(&2000u32.to_be_bytes());
    assert_eq!(
        declared_dimensions(&png),
        Some(ImageDimensions {
            width: 1000,
            height: 2000
        })
    );

    // GIF87a / GIF89a
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&640u16.to_le_bytes());
    gif.extend_from_slice(&480u16.to_le_bytes());
    assert_eq!(
        declared_dimensions(&gif),
        Some(ImageDimensions {
            width: 640,
            height: 480
        })
    );

    // WebP: VP8 (lossy), VP8L (lossless), VP8X (extended), and an ALPH
    // chunk before VP8 (alpha channel in extended files).
    let mut vp8 = vec![0u8; 3];
    vp8.extend_from_slice(&[0x9d, 0x01, 0x2a]);
    vp8.extend_from_slice(&640u16.to_le_bytes());
    vp8.extend_from_slice(&480u16.to_le_bytes());
    assert_eq!(
        declared_dimensions(&webp_header(webp_chunk(b"VP8 ", &vp8))),
        Some(ImageDimensions {
            width: 640,
            height: 480
        })
    );
    let mut vp8l = vec![0x2f];
    let bits = (639u32) | (479u32 << 14);
    vp8l.extend_from_slice(&bits.to_le_bytes());
    assert_eq!(
        declared_dimensions(&webp_header(webp_chunk(b"VP8L", &vp8l))),
        Some(ImageDimensions {
            width: 640,
            height: 480
        })
    );
    let mut vp8x = vec![0u8; 4];
    vp8x.extend_from_slice(&639u32.to_le_bytes()[..3]);
    vp8x.extend_from_slice(&479u32.to_le_bytes()[..3]);
    assert_eq!(
        declared_dimensions(&webp_header(webp_chunk(b"VP8X", &vp8x))),
        Some(ImageDimensions {
            width: 640,
            height: 480
        })
    );
    let mut with_alpha = webp_chunk(b"ALPH", &[0u8; 3]);
    with_alpha.extend_from_slice(&webp_chunk(b"VP8 ", &vp8));
    assert_eq!(
        declared_dimensions(&webp_header(with_alpha)),
        Some(ImageDimensions {
            width: 640,
            height: 480
        })
    );

    // JPEG SOF0: width/height are big-endian u16 after the precision byte.
    assert_eq!(
        declared_dimensions(&jpeg_header(0xc0, 640, 480)),
        Some(ImageDimensions {
            width: 640,
            height: 480
        })
    );

    // BMP both DIB header variants.
    for (dib_size, header) in [
        (40u32, bmp_info_header(640, 480)),
        (12u32, {
            let mut bmp = b"BM".to_vec();
            bmp.extend_from_slice(&[0u8; 8]);
            bmp.extend_from_slice(&0u32.to_le_bytes());
            bmp.extend_from_slice(&12u32.to_le_bytes());
            bmp.extend_from_slice(&640u16.to_le_bytes());
            bmp.extend_from_slice(&480u16.to_le_bytes());
            bmp
        }),
    ] {
        let dims = declared_dimensions(&header).unwrap_or_else(|| panic!("BMP {dib_size}"));
        assert_eq!(
            dims,
            ImageDimensions {
                width: 640,
                height: 480
            }
        );
    }

    // TIFF: both byte orders.
    for little in [true, false] {
        assert_eq!(
            declared_dimensions(&tiff_header(little, 640, 480)),
            Some(ImageDimensions {
                width: 640,
                height: 480
            })
        );
    }

    // ICO: a zero byte means 256.
    let mut ico = vec![0, 0, 1, 0, 1, 0, 0, 0];
    ico.extend_from_slice(&[0u8; 16]);
    assert_eq!(
        declared_dimensions(&ico),
        Some(ImageDimensions {
            width: 256,
            height: 256
        })
    );

    // PNM: ASCII tokens with a comment.
    assert_eq!(
        declared_dimensions(b"P6\n# generated\n640 480\n255\n"),
        Some(ImageDimensions {
            width: 640,
            height: 480
        })
    );

    // SVG has no fixed-size header: it is intentionally not guarded here.
    assert_eq!(declared_dimensions(br#"<svg width="1" height="1"/>"#), None);
}

#[test]
fn declared_dimensions_reads_top_down_bmp_negative_height() {
    // A top-down DIB stores height as a negative i32. A regression from
    // `unsigned_abs()` to `as u32` turns -480 into 4294966816, which would
    // both report a bogus size and trip the pixel guard on a normal image.
    assert_eq!(
        declared_dimensions(&bmp_info_header(640, -480)),
        Some(ImageDimensions {
            width: 640,
            height: 480
        })
    );
    // The negative magnitude must stay inside the shared pixel budget:
    // this is the exact file `read_image_preview` would accept.
    assert!(!pixels_exceed_limit(640, 480));
}

#[test]
fn declared_dimensions_reads_every_jpeg_sof_marker() {
    // Every SOF frame variant carries the same big-endian H/W fields.
    // The old helper only emitted SOF0, leaving progressive (0xc2) and
    // lossless (0xc3/0xc5/...) JPEGs untested.
    for marker in [
        0xc0u8, 0xc1, 0xc2, 0xc3, 0xc5, 0xc6, 0xc7, 0xc9, 0xca, 0xcb, 0xcd, 0xce, 0xcf,
    ] {
        assert_eq!(
            declared_dimensions(&jpeg_header(marker, 640, 480)),
            Some(ImageDimensions {
                width: 640,
                height: 480
            }),
            "SOF marker 0x{marker:02x} must be read"
        );
    }
    // DHT / JPG / DAC share the SOF marker range but are not frames, so
    // they must not be mistaken for a dimension-carrying segment.
    for marker in [0xc4u8, 0xc8, 0xcc] {
        assert_eq!(
            declared_dimensions(&jpeg_header(marker, 640, 480)),
            None,
            "0x{marker:02x} is not a SOF marker"
        );
    }
}

#[test]
fn declared_dimensions_skips_more_than_64_jpeg_markers_before_sof() {
    let mut bytes = vec![0xff, 0xd8];
    for _ in 0..200 {
        // Standalone-length APP1 segment (length 4 = 2 length bytes + 2 payload).
        bytes.extend_from_slice(&[0xff, 0xe1, 0x00, 0x04, 0x00, 0x00]);
    }
    bytes.extend_from_slice(&jpeg_header(0xc0, 640, 480)[2..]);
    assert_eq!(
        declared_dimensions(&bytes),
        Some(ImageDimensions {
            width: 640,
            height: 480
        }),
        "SOF after 200 markers must still be found (old limit was 64)"
    );
}

#[test]
fn declared_dimensions_reads_tiff_short_and_long_tag_types() {
    for little in [true, false] {
        // Type 3 (SHORT): the value is left-aligned in the 4-byte field.
        assert_eq!(
            declared_dimensions(&tiff_header_with_type(little, 3, 640, 480)),
            Some(ImageDimensions {
                width: 640,
                height: 480
            }),
            "SHORT TIFF (little={little})"
        );
        // Type 4 (LONG) stays the reference case.
        assert_eq!(
            declared_dimensions(&tiff_header_with_type(little, 4, 640, 480)),
            Some(ImageDimensions {
                width: 640,
                height: 480
            }),
            "LONG TIFF (little={little})"
        );
        // An unsupported type has no inline width/height to read.
        assert_eq!(
            declared_dimensions(&tiff_header_with_type(little, 5, 640, 480)),
            None,
            "RATIONAL TIFF (little={little}) must be refused"
        );
    }
}

#[test]
fn declared_dimensions_refuse_truncated_and_lying_headers() {
    assert_eq!(declared_dimensions(&PNG_HEADER), None);
    assert_eq!(declared_dimensions(b"GIF89a\x80\x02"), None);
    assert_eq!(declared_dimensions(&jpeg_header(0xc0, 1, 1)[..10]), None);
    // A RIFF container that is not WebP must not be parsed as one.
    let mut wave = b"RIFF".to_vec();
    wave.extend_from_slice(&4u32.to_le_bytes());
    wave.extend_from_slice(b"WAVE");
    wave.extend_from_slice(&webp_chunk(b"VP8 ", &[0u8; 10]));
    assert_eq!(declared_dimensions(&wave), None);
}

#[test]
fn huge_declared_dimensions_are_rejected_for_every_format() {
    // BC11: changing the extension (or the actual format) must not bypass
    // the 64M-pixel cap. Build valid-signature headers that only declare
    // an oversized canvas; the sniffer and the guard must both fire.
    let mut png = PNG_HEADER.to_vec();
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&100_000u32.to_be_bytes());
    png.extend_from_slice(&100_000u32.to_be_bytes());

    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&30_000u16.to_le_bytes());
    gif.extend_from_slice(&30_000u16.to_le_bytes());

    let mut vp8 = vec![0u8; 3];
    vp8.extend_from_slice(&[0x9d, 0x01, 0x2a]);
    vp8.extend_from_slice(&10_000u16.to_le_bytes());
    vp8.extend_from_slice(&10_000u16.to_le_bytes());
    let webp = webp_header(webp_chunk(b"VP8 ", &vp8));

    let mut bmp = b"BM".to_vec();
    bmp.extend_from_slice(&[0u8; 8]);
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&100_000u32.to_le_bytes());
    bmp.extend_from_slice(&100_000u32.to_le_bytes());

    for (name, bytes) in [
        ("png.png", png),
        ("gif.gif", gif),
        ("webp.webp", webp),
        ("jpeg.jpg", jpeg_header(0xc0, 30_000, 30_000)),
        ("bmp.bmp", bmp),
        ("tiff.tiff", tiff_header(true, 100_000, 100_000)),
        ("pnm.pnm", b"P6\n100000 100000\n255\n".to_vec()),
    ] {
        let dir = scratch("huge-all-formats");
        let path = dir.join(name);
        fs::write(&path, &bytes).unwrap();
        let error =
            read_image_preview(&path, image_format_for_name(name).unwrap(), MAX_IMAGE_BYTES)
                .unwrap_err();
        assert!(
            error.contains("ピクセル数が大きすぎます"),
            "{name}: {error}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn pixels_exceed_limit_uses_the_shared_exact_boundary() {
    assert_eq!(MAX_IMAGE_PIXELS, 8192 * 8192);
    assert!(!pixels_exceed_limit(8192, 8192));
    assert!(pixels_exceed_limit(8192, 8193));
    assert!(pixels_exceed_limit(u32::MAX, u32::MAX));
    assert!(!pixels_exceed_limit(0, u32::MAX));
}

#[test]
fn refuses_symlinks_and_missing_files() {
    let dir = scratch("types");
    let file = dir.join("real.png");
    fs::write(&file, valid_png(1, 1)).unwrap();
    #[cfg(unix)]
    {
        let link = dir.join("link.png");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(read_image_preview(&link, ImageFormat::Png, MAX_IMAGE_BYTES).is_err());
    }
    assert!(read_image_preview(&dir.join("nope.png"), ImageFormat::Png, MAX_IMAGE_BYTES).is_err());
    let error = read_image_preview(&dir, ImageFormat::Png, MAX_IMAGE_BYTES).unwrap_err();
    assert_eq!(error, "ファイルではありません");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn open_refusing_symlink_verifies_the_opened_file() {
    let dir = scratch("open-refusing");
    let file = dir.join("real.png");
    fs::write(&file, valid_png(1, 1)).unwrap();
    let opened = open_refusing_symlink(&file).unwrap();
    assert!(opened.metadata().unwrap().is_file());
    drop(opened);
    // Directories open successfully on Unix but `fstat` refuses them.
    assert_eq!(
        open_refusing_symlink(&dir).unwrap_err(),
        "ファイルではありません"
    );
    assert!(open_refusing_symlink(&dir.join("nope.png")).is_err());
    #[cfg(unix)]
    {
        let link = dir.join("link.png");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert_eq!(
            open_refusing_symlink(&link).unwrap_err(),
            crate::strings::STATUS_SYMLINK_NO_PREVIEW
        );
        // A FIFO must be refused by the opened-descriptor check instead
        // of blocking the open: this test completing at all proves
        // `O_NONBLOCK` + `fstat` rejected it without waiting for a writer.
        let fifo = dir.join("pipe.png");
        let created = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|status| status.success());
        if created {
            assert_eq!(
                open_refusing_symlink(&fifo).unwrap_err(),
                "ファイルではありません"
            );
            assert_eq!(
                read_image_preview(&fifo, ImageFormat::Png, MAX_IMAGE_BYTES).unwrap_err(),
                "ファイルではありません"
            );
        }
    }
    let _ = fs::remove_dir_all(&dir);
}
