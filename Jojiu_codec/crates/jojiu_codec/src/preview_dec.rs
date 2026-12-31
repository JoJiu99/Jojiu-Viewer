//! Embedded raster preview extractor (PNG / JPEG) for design documents, archives,
//! CAD/3D files, panoramas, and brand Motion/Live Photos.
//!
//! Uses zero extra external dependencies: scans mapped bytes for valid embedded JPEG
//! (`FF D8 FF` ... `FF D9`) and PNG (`\x89PNG\r\n\x1A\n` ... `IEND` + CRC) payloads,
//! decodes the highest-resolution valid preview found, and returns a display-ready `FrameImage`.

use crate::raw_dec::extract_embedded_jpeg_preview;
use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer,
};

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1A\n";
const PNG_IEND: &[u8; 8] = b"\x00\x00\x00\x00IEND";

/// Collect embedded PNG payloads inside arbitrary binary/archive streams (bounded 8 MB scan).
fn find_largest_embedded_png(data: &[u8]) -> Option<&[u8]> {
    if data.len() < 64 {
        return None;
    }
    let scan_limit = data.len().min(8 * 1024 * 1024);
    let mut best: Option<&[u8]> = None;
    let mut i = 0usize;

    while i + 32 < scan_limit {
        if &data[i..i + 8] == PNG_MAGIC {
            // Walk PNG chunks cleanly instead of naive byte scanning
            let mut pos = i + 8;
            let mut valid_end = None;
            while pos + 12 <= data.len() && pos - i <= 32 * 1024 * 1024 {
                let len = u32::from_be_bytes([
                    data[pos],
                    data[pos + 1],
                    data[pos + 2],
                    data[pos + 3],
                ]) as usize;
                let chunk_type = &data[pos + 4..pos + 8];
                let next_pos = match pos.checked_add(12).and_then(|v| v.checked_add(len)) {
                    Some(v) if v <= data.len() => v,
                    _ => break,
                };
                if chunk_type == b"IEND" && len == 0 {
                    valid_end = Some(next_pos);
                    break;
                }
                // Sanity-check ASCII chunk type bytes
                if !chunk_type.iter().all(|b| b.is_ascii_alphabetic()) {
                    break;
                }
                pos = next_pos;
            }
            if let Some(end) = valid_end {
                let slice = &data[i..end];
                if slice.len() >= 1024 && best.map_or(true, |b| slice.len() > b.len()) {
                    best = Some(slice);
                }
                i = end;
                continue;
            }
            // Fallback check for IEND marker
            if let Some(rel) = data[i + 8..scan_limit]
                .windows(8)
                .position(|w| w == PNG_IEND)
            {
                let end = i + 8 + rel + 12;
                if end <= data.len() {
                    let slice = &data[i..end];
                    if slice.len() >= 1024 && best.map_or(true, |b| slice.len() > b.len()) {
                        best = Some(slice);
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    best
}

/// Extract embedded Windows BMP/DIB preview (e.g. CorelDRAW `.cdr` RIFF `DISP` chunk or ZIP thumbnail.bmp).
fn find_embedded_bmp(data: &[u8]) -> Option<Vec<u8>> {
    let scan_limit = data.len().min(4 * 1024 * 1024);
    // 1. Direct "BM" header inside ZIP/container (uncompressed stored entries or RIFF)
    let mut i = 0usize;
    while i + 54 < scan_limit {
        if &data[i..i + 2] == b"BM" {
            let file_sz = u32::from_le_bytes([data[i + 2], data[i + 3], data[i + 4], data[i + 5]]) as usize;
            let dib_sz = u32::from_le_bytes([data[i + 14], data[i + 15], data[i + 16], data[i + 17]]);
            if file_sz >= 512 && file_sz <= 16 * 1024 * 1024 && i + file_sz <= data.len()
                && matches!(dib_sz, 40 | 52 | 56 | 108 | 124)
            {
                return Some(data[i..i + file_sz].to_vec());
            }
        }
        // 2. Classic CorelDRAW RIFF `CDR*` `DISP` chunk (CF_DIB = 8 followed by BITMAPINFOHEADER)
        if &data[i..i + 4] == b"DISP" && i + 52 < data.len() {
            let chunk_sz = u32::from_le_bytes([data[i + 4], data[i + 5], data[i + 6], data[i + 7]]) as usize;
            let cf_type = u32::from_le_bytes([data[i + 8], data[i + 9], data[i + 10], data[i + 11]]);
            if cf_type == 8 && chunk_sz > 44 && chunk_sz <= 12 * 1024 * 1024 && i + 8 + chunk_sz <= data.len() {
                let dib = &data[i + 12..i + 8 + chunk_sz];
                let dib_hdr_sz = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]);
                let bpp = u16::from_le_bytes([dib[14], dib[15]]);
                if dib_hdr_sz >= 40 && matches!(bpp, 8 | 24 | 32) {
                    let palette_bytes = if bpp == 8 { 256 * 4 } else { 0 };
                    let off_bits = 14 + dib_hdr_sz + palette_bytes;
                    let total_sz = 14 + dib.len() as u32;
                    let mut bmp = Vec::with_capacity(total_sz as usize);
                    bmp.extend_from_slice(b"BM");
                    bmp.extend_from_slice(&total_sz.to_le_bytes());
                    bmp.extend_from_slice(&[0u8; 4]);
                    bmp.extend_from_slice(&off_bits.to_le_bytes());
                    bmp.extend_from_slice(dib);
                    return Some(bmp);
                }
            }
        }
        i += 1;
    }
    None
}

/// Extract DOS Binary EPS (`C5 D0 D3 C6`) embedded TIFF preview.
fn find_dos_eps_tiff(data: &[u8]) -> Option<&[u8]> {
    if data.len() >= 30 && &data[0..4] == b"\xC5\xD0\xD3\xC6" {
        let tiff_off = u32::from_le_bytes([data[20], data[21], data[22], data[23]]) as usize;
        let tiff_len = u32::from_le_bytes([data[24], data[25], data[26], data[27]]) as usize;
        if tiff_len >= 64 && tiff_off.checked_add(tiff_len).map_or(false, |e| e <= data.len()) {
            return Some(&data[tiff_off..tiff_off + tiff_len]);
        }
    }
    None
}

/// Extract the best embedded PNG, JPEG, BMP/DIB (CorelDRAW `.cdr`), or TIFF (DOS `.eps`) preview.
pub fn extract_embedded_preview(data: &[u8], label: &str, want_thumb: bool) -> CodecResult<FrameImage> {
    // 0. DOS Binary EPS embedded TIFF preview
    if let Some(tiff_bytes) = find_dos_eps_tiff(data) {
        if let Ok(img) = image::load_from_memory_with_format(tiff_bytes, image::ImageFormat::Tiff) {
            let w = img.width();
            let h = img.height();
            if w >= 32 && h >= 32 {
                return Ok(FrameImage {
                    width: w,
                    height: h,
                    full_width: w,
                    full_height: h,
                    pixels: PixelBuffer::Rgba8(img.to_rgba8().into_raw()),
                    color_space: ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: FrameMetrics {
                        format_label: format!("{label} (EPS 矢量预览)"),
                        backend_label: "Native EPS Preview".into(),
                        ..Default::default()
                    },
                });
            }
        }
    }

    // 1. Try embedded PNG first (lossless previews in .cdr ZIP, .ora, .kra, .idml, .odg, .sketch, .3dxml, etc.)
    if let Some(png_bytes) = find_largest_embedded_png(data) {
        if let Ok(img) = image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png) {
            let w = img.width();
            let h = img.height();
            if w >= 48 && h >= 48 {
                return Ok(FrameImage {
                    width: w,
                    height: h,
                    full_width: w,
                    full_height: h,
                    pixels: PixelBuffer::Rgba8(img.to_rgba8().into_raw()),
                    color_space: ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: FrameMetrics {
                        format_label: format!("{label} (内嵌无损 PNG 预览)"),
                        backend_label: "Preview Extractor".into(),
                        ..Default::default()
                    },
                });
            }
        }
    }

    // 2. Try embedded JPEG (camera previews, Motion Photo, PSD/EPS/AI/CDR/INDD/PDF/XCF/QTVR thumbnails)
    if let Some(jpg_bytes) = extract_embedded_jpeg_preview(data, want_thumb) {
        if let Ok(img) = image::load_from_memory_with_format(jpg_bytes, image::ImageFormat::Jpeg) {
            let w = img.width();
            let h = img.height();
            if w >= 48 && h >= 48 {
                return Ok(FrameImage {
                    width: w,
                    height: h,
                    full_width: w,
                    full_height: h,
                    pixels: PixelBuffer::Rgba8(img.to_rgba8().into_raw()),
                    color_space: ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: FrameMetrics {
                        format_label: format!("{label} (内嵌 JPEG 预览)"),
                        backend_label: "Preview Extractor".into(),
                        ..Default::default()
                    },
                });
            }
        }
    }

    // 3. Try embedded BMP / CorelDRAW RIFF `DISP` DIB preview
    if let Some(bmp_bytes) = find_embedded_bmp(data) {
        if let Ok(img) = image::load_from_memory_with_format(&bmp_bytes, image::ImageFormat::Bmp) {
            let w = img.width();
            let h = img.height();
            if w >= 32 && h >= 32 {
                return Ok(FrameImage {
                    width: w,
                    height: h,
                    full_width: w,
                    full_height: h,
                    pixels: PixelBuffer::Rgba8(img.to_rgba8().into_raw()),
                    color_space: ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: FrameMetrics {
                        format_label: format!("{label} (CorelDRAW / BMP 原生预览)"),
                        backend_label: "Native CDR/BMP Extractor".into(),
                        ..Default::default()
                    },
                });
            }
        }
    }

    Err(CodecError::DecodeFailed(format!(
        "{label} 未包含可直接显示的内嵌预览图"
    )))
}
