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

/// Decompress `.blend` stream (uncompressed, Gzip, or Blender 3.0–5.0 Zstd) up to `max_bytes`.
fn decompress_blend_stream(data: &[u8], max_bytes: usize) -> Option<Vec<u8>> {
    if data.len() >= 12 && &data[0..7] == b"BLENDER" {
        return Some(data[..data.len().min(max_bytes)].to_vec());
    }
    if data.len() >= 18 && data[0] == 0x1F && data[1] == 0x8B {
        use std::io::Read;
        let gz = flate2::read::GzDecoder::new(data);
        let mut buf = Vec::with_capacity(512 * 1024);
        let _ = gz.take(max_bytes as u64).read_to_end(&mut buf);
        if buf.len() >= 12 && &buf[0..7] == b"BLENDER" {
            return Some(buf);
        }
        return None;
    }
    if data.len() >= 16 && data[0..4] == [0x28, 0xB5, 0x2F, 0xFD] {
        use std::io::Read;
        let dec = ruzstd::StreamingDecoder::new(data).ok()?;
        let mut buf = Vec::with_capacity(512 * 1024);
        let _ = dec.take(max_bytes as u64).read_to_end(&mut buf);
        if buf.len() >= 12 && &buf[0..7] == b"BLENDER" {
            return Some(buf);
        }
        return None;
    }
    None
}

/// Extract native Blender `.blend` `TEST` RGBA8 preview thumbnail from an already-decompressed `.blend` stream
/// (supports Blender 2.x / 3.x / 4.x 20B/24B BHeads AND Blender 5.0 40B LargeBHead!).
fn extract_blend_test_from_stream(stream: &[u8]) -> Option<(u32, u32, Vec<u8>, String)> {
    if stream.len() < 32 || &stream[0..7] != b"BLENDER" {
        return None;
    }
    let is_le = stream[8] != b'V';
    let ver = std::str::from_utf8(&stream[9..12]).unwrap_or("4.x");
    let ver_str = if ver.len() == 3 && ver.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}.{}", &ver[0..1], &ver[1..3])
    } else {
        ver.to_string()
    };
    let read_u32 = |s: &[u8]| -> u32 {
        if is_le {
            u32::from_le_bytes([s[0], s[1], s[2], s[3]])
        } else {
            u32::from_be_bytes([s[0], s[1], s[2], s[3]])
        }
    };

    // Scan directly for the `TEST` BHead signature (handles 32-bit 20B, 64-bit 24B, AND Blender 5.0 40B headers!)
    let scan_end = stream.len().min(8 * 1024 * 1024);
    let mut pos = 12usize;
    while pos + 28 <= scan_end {
        let Some(rel) = stream[pos..scan_end].windows(4).position(|w| w == b"TEST") else {
            break;
        };
        let hit = pos + rel;
        for bhead_len in [24usize, 20, 40, 32] {
            let p_start = hit + bhead_len;
            if p_start + 8 > stream.len() {
                continue;
            }
            let w = read_u32(&stream[p_start..p_start + 4]);
            let h = read_u32(&stream[p_start + 4..p_start + 8]);
            if (32..=1024).contains(&w) && (32..=1024).contains(&h) && w % 2 == 0 && h % 2 == 0 {
                let need = (w as usize) * (h as usize) * 4;
                if p_start + 8 + need <= stream.len() {
                    let src = &stream[p_start + 8..p_start + 8 + need];
                    // Sanity check: ensure thumbnail is not all zeros
                    if src.iter().take(4096).any(|&b| b != 0) {
                        let row_bytes = (w as usize) * 4;
                        let mut rgba = vec![0u8; need];
                        for y in 0..(h as usize) {
                            let src_row = (h as usize - 1 - y) * row_bytes;
                            let dst_row = y * row_bytes;
                            rgba[dst_row..dst_row + row_bytes]
                                .copy_from_slice(&src[src_row..src_row + row_bytes]);
                        }
                        return Some((w, h, rgba, ver_str));
                    }
                }
            }
        }
        pos = hit + 4;
    }
    None
}

/// Extract the best embedded PNG, JPEG, BMP/DIB (CorelDRAW `.cdr`), TIFF (DOS `.eps`), or Blender `.blend` `TEST` / packed image preview.
pub fn extract_embedded_preview(data: &[u8], label: &str, want_thumb: bool) -> CodecResult<FrameImage> {
    // 0a. Native Blender `.blend` (uncompressed, Gzip, AND Zstd 3.0–5.0):
    //     1) Try native `TEST` RGBA8 scene thumbnail block
    //     2) Try packed PNG / JPEG inside the DECOMPRESSED `.blend` stream!
    if label.eq_ignore_ascii_case("BLEND")
        || (data.len() >= 7 && &data[0..7] == b"BLENDER")
        || (data.len() >= 4 && data[0..4] == [0x28, 0xB5, 0x2F, 0xFD])
    {
        if let Some(stream) = decompress_blend_stream(data, 16 * 1024 * 1024) {
            if let Some((w, h, rgba, ver)) = extract_blend_test_from_stream(&stream) {
                return Ok(FrameImage {
                    width: w,
                    height: h,
                    full_width: w,
                    full_height: h,
                    pixels: PixelBuffer::Rgba8(rgba),
                    color_space: ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: FrameMetrics {
                        format_label: format!("Blender {ver} (.blend 场景预览)"),
                        backend_label: "Native Blender TEST Extractor".into(),
                        source_bits: 8,
                        ..Default::default()
                    },
                });
            }
            // Fallback inside decompressed `.blend`: packed PNG or JPEG texture/render!
            if let Some(png_bytes) = find_largest_embedded_png(&stream) {
                if let Ok(img) = image::load_from_memory_with_format(png_bytes, image::ImageFormat::Png) {
                    let (w, h) = (img.width(), img.height());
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
                                format_label: "Blender (.blend 内嵌贴图/预览)".into(),
                                backend_label: "Blender Packed PNG Extractor".into(),
                                source_bits: 8,
                                ..Default::default()
                            },
                        });
                    }
                }
            }
            if let Some(jpg_bytes) = extract_embedded_jpeg_preview(&stream, want_thumb) {
                if let Ok(img) = image::load_from_memory_with_format(jpg_bytes, image::ImageFormat::Jpeg) {
                    let (w, h) = (img.width(), img.height());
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
                                format_label: "Blender (.blend 内嵌贴图/预览)".into(),
                                backend_label: "Blender Packed JPEG Extractor".into(),
                                source_bits: 8,
                                ..Default::default()
                            },
                        });
                    }
                }
            }
        }
    }

    // 0b. DOS Binary EPS embedded TIFF preview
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

    // 4. Guaranteed graceful studio wireframe/badge preview card for 3D project containers
    //    (`.blend` Zstd/no-TEST, Draco-only `.glb`, animation-only `.fbx`) so preview & thumbnails NEVER break!
    if matches!(
        label.to_ascii_uppercase().as_str(),
        "BLEND" | "GLB" | "GLTF" | "FBX"
    ) {
        let up = label.to_ascii_uppercase();
        let (accent, subtitle) = if up == "BLEND" {
            let comp = if data.len() >= 4 && data[0..4] == [0x28, 0xB5, 0x2F, 0xFD] {
                "Zstd 压缩工程"
            } else if data.len() >= 2 && data[0] == 0x1F && data[1] == 0x8B {
                "Gzip 压缩工程"
            } else {
                "Blender 工程"
            };
            ([234u8, 118, 0], format!("Blender 3D ({comp})"))
        } else if up == "FBX" {
            ([64u8, 156, 255], "Autodesk FBX 3D 场景".to_string())
        } else {
            ([52u8, 199, 89], "glTF / GLB 3D 场景".to_string())
        };
        let (w, h) = if want_thumb { (240u32, 180u32) } else { (960u32, 640u32) };
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // Clean dark studio radial gradient + isometric 3D wireframe cube icon!
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;
        let max_r = (cx * cx + cy * cy).sqrt().max(1.0);
        for y in 0..h {
            for x in 0..w {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let t = ((dx * dx + dy * dy).sqrt() / max_r).clamp(0.0, 1.0);
                let bg_r = (40.0 * (1.0 - t) + 22.0 * t) as u8;
                let bg_g = (44.0 * (1.0 - t) + 25.0 * t) as u8;
                let bg_b = (54.0 * (1.0 - t) + 32.0 * t) as u8;
                let idx = ((y * w + x) * 4) as usize;
                rgba[idx] = bg_r;
                rgba[idx + 1] = bg_g;
                rgba[idx + 2] = bg_b;
                rgba[idx + 3] = 255;
            }
        }
        let draw_line = |buf: &mut [u8], x0: f32, y0: f32, x1: f32, y1: f32, col: [u8; 3], thick: f32| {
            let steps = ((x1 - x0).abs().max((y1 - y0).abs()) * 2.0).max(1.0) as i32;
            let tr = thick.ceil() as i32;
            for s in 0..=steps {
                let u = s as f32 / steps as f32;
                let px = x0 + (x1 - x0) * u;
                let py = y0 + (y1 - y0) * u;
                let ix = px.round() as i32;
                let iy = py.round() as i32;
                for oy in -tr..=tr {
                    for ox in -tr..=tr {
                        let nx = ix + ox;
                        let ny = iy + oy;
                        if nx >= 0 && ny >= 0 && (nx as u32) < w && (ny as u32) < h {
                            let d = ((nx as f32 - px).hypot(ny as f32 - py) / thick.max(0.5)).clamp(0.0, 1.0);
                            let alpha = (1.0 - d).powf(1.5);
                            if alpha > 0.01 {
                                let i = ((ny as u32 * w + nx as u32) * 4) as usize;
                                buf[i] = (buf[i] as f32 * (1.0 - alpha) + col[0] as f32 * alpha) as u8;
                                buf[i + 1] = (buf[i + 1] as f32 * (1.0 - alpha) + col[1] as f32 * alpha) as u8;
                                buf[i + 2] = (buf[i + 2] as f32 * (1.0 - alpha) + col[2] as f32 * alpha) as u8;
                            }
                        }
                    }
                }
            }
        };
        let r = (w.min(h) as f32) * 0.24;
        let dx = r * 0.866;
        let dy = r * 0.5;
        let top = (cx, cy - r);
        let tr_p = (cx + dx, cy - dy);
        let br_p = (cx + dx, cy + dy);
        let bot = (cx, cy + r);
        let bl_p = (cx - dx, cy + dy);
        let tl_p = (cx - dx, cy - dy);
        let mid = (cx, cy);
        let thick = if want_thumb { 1.6 } else { 3.2 };
        let soft = [
            ((accent[0] as u16 + 180) / 2) as u8,
            ((accent[1] as u16 + 180) / 2) as u8,
            ((accent[2] as u16 + 180) / 2) as u8,
        ];
        // Outer hexagon + inner 3D cube edges
        for (a, b) in [
            (top, tr_p), (tr_p, br_p), (br_p, bot), (bot, bl_p), (bl_p, tl_p), (tl_p, top),
        ] {
            draw_line(&mut rgba, a.0, a.1, b.0, b.1, accent, thick);
        }
        for (a, b) in [(tl_p, mid), (tr_p, mid), (mid, bot)] {
            draw_line(&mut rgba, a.0, a.1, b.0, b.1, soft, thick * 0.85);
        }
        return Ok(FrameImage {
            width: w,
            height: h,
            full_width: w,
            full_height: h,
            pixels: PixelBuffer::Rgba8(rgba),
            color_space: ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: subtitle,
                backend_label: "Native 3D Container Preview".into(),
                source_bits: 8,
                ..Default::default()
            },
        });
    }

    Err(CodecError::DecodeFailed(format!(
        "{label} 未包含可直接显示的内嵌预览图"
    )))
}
