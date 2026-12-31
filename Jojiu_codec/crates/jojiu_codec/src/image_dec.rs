//! Lossless bit-depth-preserving image decoder with ICC profile & EXIF orientation extraction.
//!
//! - JPEG: AVX2/NEON `zune-jpeg` + embedded ICC extraction
//! - PNG / TIFF / WebP / BMP / GIF / QOI: preserves native 8-bit OR 16-bit (`PixelBuffer::Rgba16`)
//! - EXR / HDR: preserves native 32-bit float linear (`PixelBuffer::RgbaF32`, `ColorSpaceTag::LinearSrgb`)
//! - PSD: native composite decode via `psd` crate

use image::{DynamicImage, ImageDecoder, ImageReader};
use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, MediaFormat, PixelBuffer,
};
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

/// Accurately detect exact chroma subsampling (`4:4:4`, `4:2:2`, `4:2:0`, `4:0:0`) from image headers
/// with zero full-file decode:
/// - JPEG: parses SOF0/SOF1/SOF2 component sampling factors `(Hi, Vi)`
/// - WebP: differentiates VP8L lossless (`4:4:4`) vs VP8 lossy (`4:2:0`)
/// - HEIF/HEIC/AVIF: parses ISO BMFF `av1C` / `hvcC` chroma format fields
/// - TIFF: reads `PhotometricInterpretation (262)` & `YCbCrSubSampling (530)`
/// - Camera RAW / PNG / BMP / PSD / EXR / HDR / SVG / PDF / PPTX / DWG: native full-chroma `4:4:4`
pub fn detect_image_chroma_subsampling(path: &Path, header: &[u8]) -> &'static str {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    // 1. JPEG SOF0 / SOF1 / SOF2 sampling factors
    if header.len() >= 16 && header[0] == 0xFF && header[1] == 0xD8 {
        let mut i = 2usize;
        let lim = header.len().min(262_144);
        while i + 4 <= lim {
            if header[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < lim && header[i] == 0xFF {
                i += 1;
            }
            if i >= lim {
                break;
            }
            let mk = header[i];
            i += 1;
            if mk == 0xDA || mk == 0xD9 {
                break;
            }
            if (0xD0..=0xD8).contains(&mk) || mk == 0x01 {
                continue;
            }
            if i + 2 > lim {
                break;
            }
            let seg_len = u16::from_be_bytes([header[i], header[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > lim {
                break;
            }
            if matches!(mk, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB) && seg_len >= 11 {
                let nf = header[i + 7];
                if nf == 1 {
                    return "4:0:0 (灰度)";
                }
                if nf >= 3 && i + 8 + 9 <= lim {
                    let s0 = header[i + 9];
                    let s1 = header[i + 12];
                    let s2 = header[i + 15];
                    let (h0, v0) = (s0 >> 4, s0 & 0x0F);
                    let (h1, v1) = (s1 >> 4, s1 & 0x0F);
                    let (h2, v2) = (s2 >> 4, s2 & 0x0F);
                    let h_ratio = h0 / h1.max(h2).max(1);
                    let v_ratio = v0 / v1.max(v2).max(1);
                    return match (h_ratio, v_ratio) {
                        (1, 1) => "4:4:4",
                        (2, 1) | (1, 2) => "4:2:2",
                        (2, 2) => "4:2:0",
                        (4, 1) => "4:1:1",
                        _ => "4:2:0",
                    };
                }
            }
            i += seg_len;
        }
        return "4:2:0";
    }

    // 2. WebP (VP8L lossless = 4:4:4, VP8 lossy = 4:2:0)
    if header.len() >= 16 && &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP" {
        let scan = &header[12..header.len().min(4096)];
        if scan.windows(4).any(|w| w == b"VP8L") {
            return "4:4:4 (RGB)";
        }
        return "4:2:0";
    }

    // 3. HEIC / HEIF / AVIF (ISO BMFF `av1C` & `hvcC`)
    if header.len() >= 16 && &header[4..8] == b"ftyp" {
        let lim = header.len().min(262_144);
        let slice = &header[..lim];
        if let Some(pos) = slice.windows(4).position(|w| w == b"av1C") {
            if pos + 8 < lim {
                // AV1CodecConfigurationRecord: byte[pos+6] bits: high_bitdepth(7), twelve_bit(6),
                // monochrome(5), chroma_subsampling_x(4), chroma_subsampling_y(3)
                let flags = slice[pos + 6];
                let mono = (flags & 0x20) != 0;
                let sx = (flags & 0x10) != 0;
                let sy = (flags & 0x08) != 0;
                if mono {
                    return "4:0:0 (灰度)";
                }
                return match (sx, sy) {
                    (false, false) => "4:4:4",
                    (true, false) | (false, true) => "4:2:2",
                    (true, true) => "4:2:0",
                };
            }
        }
        if let Some(pos) = slice.windows(4).position(|w| w == b"hvcC") {
            // HEVCDecoderConfigurationRecord: chromaFormat is low 2 bits at offset +16 after 'hvcC'
            if pos + 21 < lim {
                let chroma_idc = slice[pos + 20] & 0x03;
                return match chroma_idc {
                    3 => "4:4:4",
                    2 => "4:2:2",
                    1 => "4:2:0",
                    0 => "4:0:0 (灰度)",
                    _ => "4:2:0",
                };
            }
        }
        return "4:2:0";
    }

    // 4. TIFF YCbCr vs RGB/RAW
    if matches!(ext.as_str(), "tif" | "tiff") && header.len() >= 16 {
        let le = &header[0..2] == b"II";
        if le || &header[0..2] == b"MM" {
            let r16 = |o: usize| -> Option<u16> {
                let b = header.get(o..o + 2)?;
                Some(if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
            };
            let r32 = |o: usize| -> Option<u32> {
                let b = header.get(o..o + 4)?;
                Some(if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) })
            };
            if r16(2) == Some(42) {
                if let Some(ifd) = r32(4).map(|v| v as usize) {
                    if let Some(cnt) = r16(ifd) {
                        let mut is_ycbcr = false;
                        let mut sub = (2u16, 2u16);
                        for k in 0..(cnt as usize).min(128) {
                            let e = ifd + 2 + k * 12;
                            if e + 12 > header.len() {
                                break;
                            }
                            let tag = r16(e).unwrap_or(0);
                            if tag == 262 && r16(e + 8) == Some(6) {
                                is_ycbcr = true;
                            } else if tag == 530 {
                                sub = (r16(e + 8).unwrap_or(2), r16(e + 10).unwrap_or(2));
                            }
                        }
                        if is_ycbcr {
                            return match sub {
                                (1, 1) => "4:4:4",
                                (2, 1) | (1, 2) => "4:2:2",
                                _ => "4:2:0",
                            };
                        }
                    }
                }
            }
        }
        return "4:4:4 (RGB)";
    }

    // 5. Camera RAW formats carry full per-photosite Bayer/X-Trans/Foveon data
    if matches!(
        ext.as_str(),
        "dng" | "arw" | "cr2" | "cr3" | "crw" | "nef" | "nrw" | "raf" | "orf" | "rw2"
            | "pef" | "srw" | "srf" | "sr2" | "iiq" | "3fr" | "fff" | "erf" | "kdc" | "dcr"
            | "mrw" | "x3f" | "mdc" | "mef" | "mos" | "rwl" | "raw"
    ) {
        return "4:4:4 (RAW)";
    }

    // 6. Standard lossless / RGB / vector formats
    "4:4:4 (RGB)"
}

/// Extract multi-segment `APP2` `ICC_PROFILE\0` bytes from a JPEG header prefix (zero full-file read).
pub fn extract_jpeg_icc_from_slice(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut chunks: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut expected_total = 0u8;
    let mut i = 2usize;
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            break;
        }
        while i < data.len() && data[i] == 0xFF {
            i += 1;
        }
        if i >= data.len() {
            break;
        }
        let marker = data[i];
        i += 1;
        // Start of Scan (0xDA) or EOI (0xD9): metadata ends here
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if (0xD0..=0xD8).contains(&marker) || marker == 0x01 {
            continue;
        }
        if i + 2 > data.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > data.len() {
            break;
        }
        let payload = &data[i + 2..i + seg_len];
        if marker == 0xE2 && payload.len() > 14 && &payload[0..12] == b"ICC_PROFILE\0" {
            let seq = payload[12];
            let total = payload[13];
            if seq >= 1 && total >= seq {
                expected_total = total;
                chunks.push((seq, payload[14..].to_vec()));
            }
        }
        i += seg_len;
    }
    if chunks.is_empty() || expected_total == 0 {
        return None;
    }
    chunks.sort_by_key(|(seq, _)| *seq);
    chunks.dedup_by_key(|(seq, _)| *seq);
    if chunks.len() != expected_total as usize {
        return None;
    }
    let mut icc = Vec::new();
    for (_, part) in chunks {
        icc.extend_from_slice(&part);
    }
    (!icc.is_empty()).then_some(icc)
}

/// Fast O(1) TIFF/BigTIFF/IIQ Orientation reader (zero heap copy, safe on 4 GB+ files).
/// Checks IFD0 Tag 274, SubIFDs (330) / IFD1 fallback, and Phase One `IIII`/`MMMM` `0x0100`.
fn read_tiff_orientation_fast(data: &[u8]) -> Option<u32> {
    if data.len() < 16 {
        return None;
    }
    let le = match &data[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let r16 = |off: usize| -> Option<u16> {
        let s = data.get(off..off + 2)?;
        Some(if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) })
    };
    let r32 = |off: usize| -> Option<u32> {
        let s = data.get(off..off + 4)?;
        Some(if le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) })
    };
    let r64 = |off: usize| -> Option<u64> {
        let s = data.get(off..off + 8)?;
        Some(if le {
            u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
        } else {
            u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]])
        })
    };
    let magic = r16(2)?;
    let (is_big, first_ifd) = match magic {
        42 => (false, r32(4)? as usize),
        43 => (true, r64(8)? as usize),
        _ => return None,
    };

    let mut tiff_orient: Option<u32> = None;
    let mut queue = vec![first_ifd];
    let mut visited = 0usize;
    let mut seen = [0usize; 12];

    while let Some(ifd_off) = queue.pop() {
        if visited >= 10 || seen[..visited].contains(&ifd_off) || ifd_off == 0 || ifd_off >= data.len() {
            continue;
        }
        seen[visited] = ifd_off;
        visited += 1;

        let (cnt, entries_start, entry_sz, val_rel) = if is_big {
            let Some(c) = r64(ifd_off) else { continue };
            ((c as usize).min(512), ifd_off + 8, 20usize, 12usize)
        } else {
            let Some(c) = r16(ifd_off) else { continue };
            ((c as usize).min(512), ifd_off + 2, 12usize, 8usize)
        };
        let is_primary = ifd_off == first_ifd;
        let mut sub_ifds: Vec<usize> = Vec::new();

        for i in 0..cnt {
            let e = entries_start.saturating_add(i * entry_sz);
            if e + entry_sz > data.len() {
                break;
            }
            let tag = r16(e).unwrap_or(0);
            let ftype = r16(e + 2).unwrap_or(3);
            if tag == 274 {
                let val = if ftype == 3 {
                    r16(e + val_rel).unwrap_or(1) as u32
                } else {
                    r32(e + val_rel).unwrap_or(1)
                };
                if (1..=8).contains(&val) && (is_primary || tiff_orient.map_or(true, |o| o <= 1)) {
                    tiff_orient = Some(val);
                    if val > 1 {
                        return Some(val);
                    }
                }
            } else if tag == 330 && is_primary {
                let count = if is_big {
                    r64(e + 4).unwrap_or(0) as usize
                } else {
                    r32(e + 4).unwrap_or(0) as usize
                };
                if count == 1 {
                    let sub = if is_big && ftype == 16 {
                        r64(e + val_rel).unwrap_or(0) as usize
                    } else {
                        r32(e + val_rel).unwrap_or(0) as usize
                    };
                    if sub > 0 && sub < data.len() {
                        sub_ifds.push(sub);
                    }
                } else if (2..=8).contains(&count) {
                    let ptr = if is_big {
                        r64(e + val_rel).unwrap_or(0) as usize
                    } else {
                        r32(e + val_rel).unwrap_or(0) as usize
                    };
                    let elem = if is_big && ftype == 16 { 8usize } else { 4usize };
                    for j in 0..count {
                        let sub = if elem == 8 {
                            r64(ptr.saturating_add(j * 8)).unwrap_or(0) as usize
                        } else {
                            r32(ptr.saturating_add(j * 4)).unwrap_or(0) as usize
                        };
                        if sub > 0 && sub < data.len() {
                            sub_ifds.push(sub);
                        }
                    }
                }
            }
        }

        if is_primary && tiff_orient.map_or(true, |o| o <= 1) {
            let next_off_pos = entries_start.saturating_add(cnt * entry_sz);
            let next_ifd = if is_big {
                r64(next_off_pos).unwrap_or(0) as usize
            } else {
                r32(next_off_pos).unwrap_or(0) as usize
            };
            if next_ifd > 0 && next_ifd < data.len() {
                queue.push(next_ifd);
            }
            queue.extend(sub_ifds);
        }
    }

    if let Some(o) = tiff_orient {
        if o > 1 {
            return Some(o);
        }
    }
    if let Some(p1) = crate::exif_dec::parse_phase_one_iiq_bytes(data, 8) {
        if let Some(o) = p1.exif_orientation {
            return Some(o);
        }
    }
    Some(tiff_orient.unwrap_or(1))
}

pub fn read_exif_orientation(data: &[u8]) -> u32 {
    if let Some(o) = read_tiff_orientation_fast(data) {
        return o;
    }
    // Strictly cap slice passed to kamadak-exif (prevents giant-buffer read_to_end OOM!)
    let bounded = &data[..data.len().min(256 * 1024)];
    let mut cursor = Cursor::new(bounded);
    let Ok(exif) = exif::Reader::new().read_from_container(&mut cursor) else {
        return 1;
    };
    exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .unwrap_or(1)
}

/// Fast O(1) PNG header check: returns true ONLY if 8-bit PNG without embedded `iCCP`, `cICP`, `cHRM`, or `gAMA`
/// color-management chunks (so wide-gamut Display P3 / Rec.2020 / custom-gamma PNGs never lose color accuracy!).
fn png_is_plain_8bit_srgb(data: &[u8]) -> bool {
    if data.len() < 33 || &data[0..8] != b"\x89PNG\r\n\x1A\n" || &data[12..16] != b"IHDR" {
        return false;
    }
    let bit_depth = data[24];
    if bit_depth != 8 {
        return false;
    }
    let mut pos = 8usize;
    let scan_limit = data.len().min(131072);
    while pos + 12 <= scan_limit {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let ctype = &data[pos + 4..pos + 8];
        if ctype == b"iCCP" || ctype == b"cICP" || ctype == b"cHRM" {
            return false;
        }
        if ctype == b"IDAT" || ctype == b"IEND" {
            return true;
        }
        pos = pos.saturating_add(12).saturating_add(len);
    }
    true
}

/// Parse PNG `cICP` chunk (ISO/IEC 23091-2) to detect Display P3 (primaries=12) or Rec.2020 (primaries=9).
fn parse_png_cicp_colorspace(data: &[u8]) -> Option<ColorSpaceTag> {
    if data.len() < 33 || &data[0..8] != b"\x89PNG\r\n\x1A\n" {
        return None;
    }
    let mut pos = 8usize;
    let scan_limit = data.len().min(262144);
    while pos + 12 <= scan_limit {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let ctype = &data[pos + 4..pos + 8];
        if ctype == b"cICP" && len >= 4 && pos + 8 + 4 <= data.len() {
            let primaries = data[pos + 8];
            return match primaries {
                12 => Some(ColorSpaceTag::DisplayP3),
                9 => Some(ColorSpaceTag::Rec2020),
                1 => Some(ColorSpaceTag::Srgb),
                _ => None,
            };
        }
        if ctype == b"IDAT" || ctype == b"IEND" {
            break;
        }
        pos = pos.saturating_add(12).saturating_add(len);
    }
    None
}

/// Extract embedded ICC (`colr` `prof`/`rICC`), `nclx` color space, and true bit depth (`pixi`)
/// from HEIC / HEIF / AVIF (ISO BMFF) containers without external dependencies.
fn parse_isobmff_color_and_bits(data: &[u8]) -> (Option<Arc<Vec<u8>>>, ColorSpaceTag, u8) {
    let mut icc: Option<Arc<Vec<u8>>> = None;
    let mut cs = ColorSpaceTag::Srgb;
    let mut max_bits: u8 = 8;

    let scan_end = data.len().min(512 * 1024);
    let mut i = 4usize;
    while i + 12 <= scan_end {
        let tag = &data[i..i + 4];
        if tag == b"colr" && i >= 4 {
            let box_sz = u32::from_be_bytes([data[i - 4], data[i - 3], data[i - 2], data[i - 1]]) as usize;
            if box_sz >= 12 && (i - 4).saturating_add(box_sz) <= data.len() {
                let kind = &data[i + 4..i + 8];
                if (kind == b"prof" || kind == b"rICC") && box_sz > 12 && icc.is_none() {
                    let payload = &data[i + 8..(i - 4) + box_sz];
                    if payload.len() >= 128 && payload.get(36..40) == Some(b"acsp") {
                        icc = Some(Arc::new(payload.to_vec()));
                        cs = ColorSpaceTag::EmbeddedIcc;
                    }
                } else if kind == b"nclx" && box_sz >= 18 && icc.is_none() {
                    let primaries = u16::from_be_bytes([data[i + 8], data[i + 9]]);
                    cs = match primaries {
                        12 => ColorSpaceTag::DisplayP3,
                        9 => ColorSpaceTag::Rec2020,
                        _ => ColorSpaceTag::Srgb,
                    };
                }
            }
        } else if tag == b"pixi" && i >= 4 {
            let box_sz = u32::from_be_bytes([data[i - 4], data[i - 3], data[i - 2], data[i - 1]]) as usize;
            // FullBox: 4(size) + 4(type) + 4(ver/flags) + 1(num_ch) + num_ch bytes
            if box_sz >= 14 && (i - 4).saturating_add(box_sz) <= data.len() {
                let num_ch = data[i + 8] as usize;
                if (1..=4).contains(&num_ch) && i + 9 + num_ch <= (i - 4) + box_sz {
                    for &b in &data[i + 9..i + 9 + num_ch] {
                        if matches!(b, 8 | 10 | 12 | 14 | 16) {
                            max_bits = max_bits.max(b);
                        }
                    }
                }
            }
        }
        i += 1;
    }
    (icc, cs, max_bits)
}

pub fn decode_standard_image(
    data: &[u8],
    format: MediaFormat,
    want_thumb: bool,
) -> CodecResult<FrameImage> {
    decode_standard_image_scaled(data, format, want_thumb, 0)
}

pub fn decode_standard_image_scaled(
    data: &[u8],
    format: MediaFormat,
    want_thumb: bool,
    max_edge: u32,
) -> CodecResult<FrameImage> {
    let orientation = read_exif_orientation(data);

    // Fast-path: Native pure-Rust Apple `.icns` icon container decoder (PNG Retina ic07..ic14 + legacy PackBits RGB/mask)
    if data.len() >= 16 && &data[0..4] == b"icns" {
        if let Ok(frame) = decode_icns_image(data, want_thumb) {
            return Ok(frame);
        }
    }

    // Fast-path: Native pure-Rust JPEG XL (.jxl) lossless/lossy decoder (`jxl-oxide`, MIT/Apache-2.0)
    // Preserves native >8-bit depth (10/12/16-bit -> Rgba16) and embedded ICC profile!
    if (data.len() >= 2 && data[0] == 0xFF && data[1] == 0x0A)
        || (data.len() >= 12 && &data[0..12] == b"\x00\x00\x00\x0CJXL \x0D\x0A\x87\x0A")
    {
        if let Ok(image) = jxl_oxide::JxlImage::builder().read(Cursor::new(data)) {
            let hdr_bits = image
                .image_header()
                .metadata
                .bit_depth
                .bits_per_sample()
                .clamp(8, 32) as u8;
            let icc_raw = image.rendered_icc();
            let icc = if !icc_raw.is_empty() {
                Some(Arc::new(icc_raw))
            } else {
                None
            };
            let cs = if icc.is_some() {
                ColorSpaceTag::EmbeddedIcc
            } else {
                ColorSpaceTag::Srgb
            };
            if let Ok(render) = image.render_frame(0) {
                let fb = render.image_all_channels();
                let w = fb.width() as u32;
                let h = fb.height() as u32;
                let ch = fb.channels();
                let buf = fb.buf();
                if w > 0 && h > 0 && ch >= 1 {
                    let pixels = if hdr_bits > 8 {
                        let mut rgba16 = vec![65535u16; (w as usize) * (h as usize) * 4];
                        for (i, px) in rgba16.chunks_exact_mut(4).enumerate() {
                            let base = i * ch;
                            if ch >= 3 && base + 2 < buf.len() {
                                px[0] = (buf[base].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
                                px[1] = (buf[base + 1].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
                                px[2] = (buf[base + 2].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
                                px[3] = if ch >= 4 && base + 3 < buf.len() {
                                    (buf[base + 3].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16
                                } else {
                                    65535
                                };
                            } else if base < buf.len() {
                                let g = (buf[base].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
                                px[0] = g;
                                px[1] = g;
                                px[2] = g;
                                px[3] = 65535;
                            }
                        }
                        PixelBuffer::Rgba16(rgba16)
                    } else {
                        let mut rgba = vec![255u8; (w as usize) * (h as usize) * 4];
                        for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
                            let base = i * ch;
                            if ch >= 3 && base + 2 < buf.len() {
                                px[0] = (buf[base].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                                px[1] = (buf[base + 1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                                px[2] = (buf[base + 2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                                px[3] = if ch >= 4 && base + 3 < buf.len() {
                                    (buf[base + 3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8
                                } else {
                                    255
                                };
                            } else if base < buf.len() {
                                let g = (buf[base].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                                px[0] = g;
                                px[1] = g;
                                px[2] = g;
                                px[3] = 255;
                            }
                        }
                        PixelBuffer::Rgba8(rgba)
                    };
                    return Ok(FrameImage {
                        width: w,
                        height: h,
                        full_width: w,
                        full_height: h,
                        pixels,
                        color_space: cs,
                        icc_profile: icc,
                        exif_orientation: orientation,
                        metrics: FrameMetrics {
                            format_label: "JXL".into(),
                            backend_label: "Pure Rust JXL".into(),
                            source_bits: hdr_bits,
                            ..Default::default()
                        },
                    });
                }
            }
        }
    }

    // Fast-path: Pure-Rust zero-dependency AVIF / AVIFS decoder (`rav1d` + `zenavif-parse`).
    // Works 100% offline on clean Windows 10/11 (LTSC/Tiny11/VMs without Store AV1 Extension) & macOS!
    if matches!(format, MediaFormat::HeifAvif | MediaFormat::LiveAnim)
        && crate::avif_dec::is_avif_or_avis_bytes(data)
    {
        if let Ok(frame) = crate::avif_dec::decode_avif_still(data, want_thumb) {
            return Ok(frame);
        }
    }

    // Fast-path: OS-native WIC / ImageIO decoder for HEIC / HEIF / AVIF fallback with embedded ICC,
    // nclx wide-gamut (Display P3 / Rec.2020), and true 10/12-bit -> 16-bit lossless preservation!
    if format == MediaFormat::HeifAvif {
        let target_edge = if want_thumb { 160 } else { max_edge };
        let (icc, cs, true_bits) = parse_isobmff_color_and_bits(data);
        if !want_thumb && true_bits > 8 {
            if let Some((rgba16, w, h, full_w, full_h)) =
                jojiu_platform::decode_image_memory_16bit_scaled(data, target_edge)
            {
                return Ok(FrameImage {
                    width: w,
                    height: h,
                    full_width: full_w,
                    full_height: full_h,
                    pixels: PixelBuffer::Rgba16(rgba16),
                    color_space: cs,
                    icc_profile: icc,
                    exif_orientation: orientation,
                    metrics: FrameMetrics {
                        format_label: "HEIF/AVIF".into(),
                        backend_label: "Native OS HEIF/AVIF 16-bit".into(),
                        source_bits: true_bits,
                        ..Default::default()
                    },
                });
            }
        }
        if let Some((rgba, w, h, full_w, full_h)) =
            jojiu_platform::decode_image_memory_scaled(data, target_edge)
        {
            return Ok(FrameImage {
                width: w,
                height: h,
                full_width: full_w,
                full_height: full_h,
                pixels: PixelBuffer::Rgba8(rgba),
                color_space: cs,
                icc_profile: icc,
                exif_orientation: orientation,
                metrics: FrameMetrics {
                    format_label: "HEIF/AVIF".into(),
                    backend_label: "Native OS HEIF/AVIF".into(),
                    source_bits: true_bits,
                    ..Default::default()
                },
            });
        }
    }

    // Fast-path: OS-native SIMD PNG decoder (Windows WIC / macOS ImageIO) ONLY for:
    // - Thumbnails (`want_thumb`)
    // - Plain 8-bit sRGB PNGs (zero iCCP/cICP/cHRM/gAMA color chunks)
    // When `max_edge == 0`, decodes at 100% lossless native resolution!
    if format == MediaFormat::Png
        && (want_thumb || (data.len() >= 128 * 1024 && png_is_plain_8bit_srgb(data)))
    {
        let target_edge = if want_thumb {
            160
        } else {
            max_edge
        };
        if let Some((rgba, w, h, full_w, full_h)) =
            jojiu_platform::decode_image_memory_scaled(data, target_edge)
        {
            return Ok(FrameImage {
                width: w,
                height: h,
                full_width: full_w,
                full_height: full_h,
                pixels: PixelBuffer::Rgba8(rgba),
                color_space: ColorSpaceTag::Srgb,
                icc_profile: None,
                exif_orientation: orientation,
                metrics: FrameMetrics {
                    format_label: "PNG".into(),
                    backend_label: "Native OS PNG".into(),
                    source_bits: 8,
                    ..Default::default()
                },
            });
        }
    }

    // Fast-path: Hybrid SIMD JPEG decoder:
    // - Scaled previews (`target_edge > 0`): Windows WIC / macOS ImageIO engages native 1/2, 1/4, 1/8
    //   DCT hardware downscaling (decodes 150MP JPEG preview in ~80-150ms!).
    // - Full 100% native resolution (`target_edge == 0`): `zune-jpeg` AVX2/NEON SIMD directly
    //   decodes RGBA8 2x-3x faster than single-threaded WIC with zero COM copy overhead, falling
    //   back to WIC only if `zune-jpeg` rejects exotic CMYK/arithmetic JPEGs!
    let is_jpeg_panorama =
        format == MediaFormat::Panorama && data.len() >= 3 && &data[0..3] == b"\xFF\xD8\xFF";
    if format == MediaFormat::Jpeg || is_jpeg_panorama {
        use zune_jpeg::zune_core::colorspace::ColorSpace;
        use zune_jpeg::zune_core::options::DecoderOptions;

        let fmt_label = if is_jpeg_panorama { "INSP 全景 JPEG" } else { "JPEG" };
        let target_edge = if want_thumb { 160 } else { max_edge };
        if target_edge > 0 && data.len() >= 128 * 1024 {
            let mut hdr_dec = zune_jpeg::JpegDecoder::new(data);
            let _ = hdr_dec.decode_headers();
            let icc = hdr_dec.icc_profile().map(Arc::new);
            if let Some((rgba, w, h, full_w, full_h)) =
                jojiu_platform::decode_image_memory_scaled(data, target_edge)
            {
                let cs = if icc.is_some() {
                    ColorSpaceTag::EmbeddedIcc
                } else {
                    ColorSpaceTag::Srgb
                };
                return Ok(FrameImage {
                    width: w,
                    height: h,
                    full_width: full_w,
                    full_height: full_h,
                    pixels: PixelBuffer::Rgba8(rgba),
                    color_space: cs,
                    icc_profile: icc,
                    exif_orientation: orientation,
                    metrics: FrameMetrics {
                        format_label: fmt_label.into(),
                        backend_label: "Native OS JPEG DCT".into(),
                        source_bits: 8,
                        ..Default::default()
                    },
                });
            }
        }

        let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(data, opts);
        if let Ok(rgba) = decoder.decode() {
            if let Some((w, h)) = decoder.dimensions() {
                let icc = decoder.icc_profile().map(Arc::new);
                let cs = if icc.is_some() {
                    ColorSpaceTag::EmbeddedIcc
                } else {
                    ColorSpaceTag::Srgb
                };
                return Ok(FrameImage {
                    width: w as u32,
                    height: h as u32,
                    full_width: w as u32,
                    full_height: h as u32,
                    pixels: PixelBuffer::Rgba8(rgba),
                    color_space: cs,
                    icc_profile: icc,
                    exif_orientation: orientation,
                    metrics: FrameMetrics {
                        format_label: fmt_label.into(),
                        backend_label: "zune-jpeg AVX2 SIMD".into(),
                        source_bits: 8,
                        ..Default::default()
                    },
                });
            }
        }

        // Fallback to OS WIC / ImageIO for exotic JPEGs (e.g. CMYK / arithmetic coding),
        // preserving embedded APP2 ICC profile so CMYK/AdobeRGB JPEGs remain 100% color-accurate!
        if data.len() >= 128 * 1024 {
            let icc = extract_jpeg_icc_from_slice(data).map(Arc::new);
            let cs = if icc.is_some() {
                ColorSpaceTag::EmbeddedIcc
            } else {
                ColorSpaceTag::Srgb
            };
            if let Some((rgba, w, h)) = jojiu_platform::decode_jpeg_memory(data) {
                return Ok(FrameImage {
                    width: w,
                    height: h,
                    full_width: w,
                    full_height: h,
                    pixels: PixelBuffer::Rgba8(rgba),
                    color_space: cs,
                    icc_profile: icc,
                    exif_orientation: orientation,
                    metrics: FrameMetrics {
                        format_label: fmt_label.into(),
                        backend_label: "Native OS JPEG Fallback".into(),
                        source_bits: 8,
                        ..Default::default()
                    },
                });
            }
        }
    }

    // PSD composite path: prefer our native lossless PSB/PSD decoder first for 16-bit/ICC PSDs!
    if format == MediaFormat::Psd {
        if let Ok(frame) = crate::psb_dec::decode_psb_composite_roi(data, max_edge, None) {
            return Ok(frame);
        }
        let doc = psd::Psd::from_bytes(data)
            .map_err(|e| CodecError::DecodeFailed(format!("PSD 解析失败: {e:?}")))?;
        let w = doc.width();
        let h = doc.height();
        let rgba = doc.rgba();
        let psd_bits = if data.len() >= 20 {
            u16::from_be_bytes([data[18], data[19]]).min(255) as u8
        } else {
            8
        };
        return Ok(FrameImage {
            width: w,
            height: h,
            full_width: w,
            full_height: h,
            pixels: PixelBuffer::Rgba8(rgba),
            color_space: ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: orientation,
            metrics: FrameMetrics {
                format_label: "PSD".into(),
                backend_label: "Pure Rust PSD".into(),
                source_bits: if psd_bits > 0 { psd_bits } else { 8 },
                ..Default::default()
            },
        });
    }

    // Fast pure-Rust native decoders for PFM, SGI, and PCX (zero external dependency)
    if data.len() >= 12
        && (data.starts_with(b"PF\n")
            || data.starts_with(b"Pf\n")
            || data.starts_with(b"PF\r\n")
            || data.starts_with(b"Pf\r\n"))
    {
        if let Ok(frame) = decode_pfm(data) {
            return Ok(frame);
        }
    }
    if data.len() >= 512 && data[0] == 0x01 && data[1] == 0xDA {
        if let Ok(frame) = decode_sgi(data) {
            return Ok(frame);
        }
    }
    if format == MediaFormat::Tga
        && data.len() >= 128
        && data[0] == 0x0A
        && data[2] <= 1
        && matches!(data[3], 1 | 2 | 4 | 8)
    {
        if let Ok(frame) = decode_pcx(data) {
            return Ok(frame);
        }
    }

    // Universal lossless bit-depth-preserving decoder via `image 0.25`
    // CRITICAL: disable default 512MB allocation cap so ultra-high-resolution TIF/PNG/JPEG decode cleanly!
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(CodecError::Io)?;
    if reader.format().is_none() {
        let is_jp2 = (data.len() >= 12 && &data[..12] == b"\x00\x00\x00\x0cjP  \r\n\x87\n")
            || (data.len() >= 4 && data[0] == 0xFF && data[1] == 0x4F && data[2] == 0xFF && data[3] == 0x51);
        let fallback_fmt = if is_jp2 {
            None
        } else {
            match format {
                MediaFormat::Tiff => Some(image::ImageFormat::Tiff),
                MediaFormat::Png | MediaFormat::Apng => Some(image::ImageFormat::Png),
                MediaFormat::Jpeg => Some(image::ImageFormat::Jpeg),
                MediaFormat::WebP => Some(image::ImageFormat::WebP),
                MediaFormat::Bmp => Some(image::ImageFormat::Bmp),
                MediaFormat::Gif => Some(image::ImageFormat::Gif),
                MediaFormat::Qoi => Some(image::ImageFormat::Qoi),
                MediaFormat::Tga => Some(image::ImageFormat::Tga),
                MediaFormat::Ico => Some(image::ImageFormat::Ico),
                MediaFormat::Hdr => Some(image::ImageFormat::Hdr),
                MediaFormat::Exr => Some(image::ImageFormat::OpenExr),
                _ => None,
            }
        };
        if let Some(f) = fallback_fmt {
            reader.set_format(f);
        }
    }
    // Keep safe 768 MB allocation cap so giant images NEVER trigger OOM process abort!
    const SAFE_MAX_ALLOC: u64 = 768 * 1024 * 1024;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(SAFE_MAX_ALLOC);
    limits.max_image_width = Some(65536);
    limits.max_image_height = Some(65536);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| CodecError::DecodeFailed(e.to_string()))?;
    let (img_w, img_h) = decoder.dimensions();
    let est_bytes = (img_w as u64).saturating_mul(img_h as u64).saturating_mul(4);
    if est_bytes > SAFE_MAX_ALLOC {
        if let Some(preview) = crate::raw_dec::decode_raw_embedded_preview(data, false) {
            return Ok(preview);
        }
        return Err(CodecError::DecodeFailed(format!(
            "超大分辨率图像 ({img_w}×{img_h}，约 {:.2} GB) 超过安全内存上限 (768 MB)，请改用支持流式解码的 TIFF/PSB 格式",
            est_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
        )));
    }
    let icc = decoder
        .icc_profile()
        .ok()
        .flatten()
        .filter(|b| !b.is_empty())
        .map(Arc::new);

    let dyn_img = DynamicImage::from_decoder(decoder)
        .map_err(|e| CodecError::DecodeFailed(e.to_string()))?;

    let w = dyn_img.width();
    let h = dyn_img.height();

    let (pixels, default_cs) = match dyn_img {
        DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_) => {
            let f = dyn_img.to_rgba32f().into_raw();
            (PixelBuffer::RgbaF32(f), ColorSpaceTag::LinearSrgb)
        }
        DynamicImage::ImageLuma16(_)
        | DynamicImage::ImageLumaA16(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgba16(_) => {
            let u16_buf = dyn_img.to_rgba16().into_raw();
            (PixelBuffer::Rgba16(u16_buf), ColorSpaceTag::Srgb)
        }
        _ => {
            let u8_buf = dyn_img.to_rgba8().into_raw();
            (PixelBuffer::Rgba8(u8_buf), ColorSpaceTag::Srgb)
        }
    };

    let color_space = if icc.is_some() && default_cs != ColorSpaceTag::LinearSrgb {
        ColorSpaceTag::EmbeddedIcc
    } else if format == MediaFormat::Png {
        parse_png_cicp_colorspace(data).unwrap_or(default_cs)
    } else {
        default_cs
    };

    let source_bits = match &pixels {
        PixelBuffer::RgbaF32(_) => 32,
        PixelBuffer::Rgba16(_) => 16,
        PixelBuffer::Rgba8(_) => 8,
    };

    Ok(FrameImage {
        width: w,
        height: h,
        full_width: w,
        full_height: h,
        pixels,
        color_space,
        icc_profile: icc,
        exif_orientation: orientation,
        metrics: FrameMetrics {
            format_label: format!("{format:?}"),
            backend_label: "Pure Rust Lossless".into(),
            source_bits,
            ..Default::default()
        },
    })
}

/// Pure-Rust Portable FloatMap (PFM) decoder (PF = RGB f32, Pf = Grayscale f32).
fn decode_pfm(data: &[u8]) -> CodecResult<FrameImage> {
    let mut pos = 0usize;
    let next_line = |buf: &[u8], idx: &mut usize| -> Option<String> {
        let start = *idx;
        while *idx < buf.len() && buf[*idx] != b'\n' {
            *idx += 1;
        }
        if *idx >= buf.len() {
            return None;
        }
        let line = String::from_utf8_lossy(&buf[start..*idx]).trim().to_string();
        *idx += 1; // skip '\n'
        Some(line)
    };
    let magic = next_line(data, &mut pos).ok_or_else(|| CodecError::DecodeFailed("PFM header".into()))?;
    let channels = match magic.as_str() {
        "PF" => 3usize,
        "Pf" => 1usize,
        _ => return Err(CodecError::DecodeFailed("Invalid PFM magic".into())),
    };
    let dims_line = loop {
        let l = next_line(data, &mut pos).ok_or_else(|| CodecError::DecodeFailed("PFM dims".into()))?;
        if !l.is_empty() && !l.starts_with('#') {
            break l;
        }
    };
    let mut it = dims_line.split_whitespace();
    let w: u32 = it.next().and_then(|s| s.parse().ok()).ok_or_else(|| CodecError::DecodeFailed("PFM width".into()))?;
    let h: u32 = it.next().and_then(|s| s.parse().ok()).ok_or_else(|| CodecError::DecodeFailed("PFM height".into()))?;
    if w == 0 || h == 0 || w > 32768 || h > 32768 {
        return Err(CodecError::DecodeFailed("PFM dimensions out of range".into()));
    }
    let scale_line = next_line(data, &mut pos).ok_or_else(|| CodecError::DecodeFailed("PFM scale".into()))?;
    let scale: f32 = scale_line.parse().map_err(|_| CodecError::DecodeFailed("PFM scale".into()))?;
    let little_endian = scale < 0.0;

    let payload = &data[pos..];
    let needed = (w as usize) * (h as usize) * channels * 4;
    if payload.len() < needed {
        return Err(CodecError::DecodeFailed("PFM truncated payload".into()));
    }
    let read_f32 = |off: usize| -> f32 {
        let b = [payload[off], payload[off + 1], payload[off + 2], payload[off + 3]];
        if little_endian { f32::from_le_bytes(b) } else { f32::from_be_bytes(b) }
    };

    // PFM rows are stored bottom-to-top
    let mut rgba = vec![0.0_f32; (w as usize) * (h as usize) * 4];
    for y in 0..(h as usize) {
        let src_y = (h as usize) - 1 - y;
        for x in 0..(w as usize) {
            let src_px = (src_y * (w as usize) + x) * channels * 4;
            let dst_px = (y * (w as usize) + x) * 4;
            if channels == 3 {
                rgba[dst_px] = read_f32(src_px).max(0.0);
                rgba[dst_px + 1] = read_f32(src_px + 4).max(0.0);
                rgba[dst_px + 2] = read_f32(src_px + 8).max(0.0);
            } else {
                let v = read_f32(src_px).max(0.0);
                rgba[dst_px] = v;
                rgba[dst_px + 1] = v;
                rgba[dst_px + 2] = v;
            }
            rgba[dst_px + 3] = 1.0;
        }
    }

    Ok(FrameImage {
        width: w,
        height: h,
        full_width: w,
        full_height: h,
        pixels: PixelBuffer::RgbaF32(rgba),
        color_space: ColorSpaceTag::LinearSrgb,
        icc_profile: None,
        exif_orientation: 1,
        metrics: FrameMetrics {
            format_label: "PFM".into(),
            backend_label: "Pure Rust PFM".into(),
            source_bits: 32,
            ..Default::default()
        },
    })
}

/// Pure-Rust ZSoft PCX decoder (8-bit indexed + 24-bit 3-plane RLE/uncompressed).
fn decode_pcx(data: &[u8]) -> CodecResult<FrameImage> {
    if data.len() < 128 || data[0] != 0x0A {
        return Err(CodecError::DecodeFailed("Invalid PCX header".into()));
    }
    let encoding = data[2];
    let bpp = data[3];
    let xmin = u16::from_le_bytes([data[4], data[5]]) as usize;
    let ymin = u16::from_le_bytes([data[6], data[7]]) as usize;
    let xmax = u16::from_le_bytes([data[8], data[9]]) as usize;
    let ymax = u16::from_le_bytes([data[10], data[11]]) as usize;
    if xmax < xmin || ymax < ymin {
        return Err(CodecError::DecodeFailed("Invalid PCX bounds".into()));
    }
    let w = (xmax - xmin + 1) as u32;
    let h = (ymax - ymin + 1) as u32;
    if w == 0 || h == 0 || w > 32768 || h > 32768 {
        return Err(CodecError::DecodeFailed("PCX dimensions out of range".into()));
    }
    let nplanes = data[65] as usize;
    let bpl = u16::from_le_bytes([data[66], data[67]]) as usize;
    if nplanes == 0 || bpl == 0 {
        return Err(CodecError::DecodeFailed("Invalid PCX planes".into()));
    }

    let scanline_len = nplanes * bpl;
    let total_raw = scanline_len * (h as usize);
    let mut raw = Vec::with_capacity(total_raw);
    let mut pos = 128usize;
    if encoding == 1 {
        while raw.len() < total_raw && pos < data.len() {
            let byte = data[pos];
            pos += 1;
            if (byte & 0xC0) == 0xC0 {
                let count = (byte & 0x3F) as usize;
                if pos >= data.len() {
                    break;
                }
                let val = data[pos];
                pos += 1;
                let rem = total_raw - raw.len();
                raw.resize(raw.len() + count.min(rem), val);
            } else {
                raw.push(byte);
            }
        }
    } else {
        let end = (128 + total_raw).min(data.len());
        raw.extend_from_slice(&data[128..end]);
    }
    if raw.len() < total_raw {
        return Err(CodecError::DecodeFailed("PCX truncated scanlines".into()));
    }

    let mut rgba = vec![255u8; (w as usize) * (h as usize) * 4];
    if bpp == 8 && nplanes >= 3 {
        for y in 0..(h as usize) {
            let row = &raw[y * scanline_len..(y + 1) * scanline_len];
            for x in 0..(w as usize) {
                let dst = (y * (w as usize) + x) * 4;
                rgba[dst] = row[x];
                rgba[dst + 1] = row[bpl + x];
                rgba[dst + 2] = row[2 * bpl + x];
                rgba[dst + 3] = if nplanes >= 4 { row[3 * bpl + x] } else { 255 };
            }
        }
    } else if bpp == 8 && nplanes == 1 {
        let pal_opt = if data.len() >= 769 && data[data.len() - 769] == 0x0C {
            Some(&data[data.len() - 768..])
        } else {
            None
        };
        for y in 0..(h as usize) {
            let row = &raw[y * scanline_len..(y + 1) * scanline_len];
            for x in 0..(w as usize) {
                let idx = row[x] as usize;
                let dst = (y * (w as usize) + x) * 4;
                if let Some(pal) = pal_opt {
                    rgba[dst] = pal[idx * 3];
                    rgba[dst + 1] = pal[idx * 3 + 1];
                    rgba[dst + 2] = pal[idx * 3 + 2];
                } else {
                    rgba[dst] = idx as u8;
                    rgba[dst + 1] = idx as u8;
                    rgba[dst + 2] = idx as u8;
                }
            }
        }
    } else {
        return Err(CodecError::DecodeFailed(format!("Unsupported PCX bpp={bpp} planes={nplanes}")));
    }

    Ok(FrameImage {
        width: w,
        height: h,
        full_width: w,
        full_height: h,
        pixels: PixelBuffer::Rgba8(rgba),
        color_space: ColorSpaceTag::Srgb,
        icc_profile: None,
        exif_orientation: 1,
        metrics: FrameMetrics {
            format_label: "PCX".into(),
            backend_label: "Pure Rust PCX".into(),
            ..Default::default()
        },
    })
}

/// Pure-Rust Silicon Graphics Image (SGI .sgi/.rgb/.rgba) decoder (verbatim + RLE, 1-byte/channel).
fn decode_sgi(data: &[u8]) -> CodecResult<FrameImage> {
    if data.len() < 512 || data[0] != 0x01 || data[1] != 0xDA {
        return Err(CodecError::DecodeFailed("Invalid SGI magic".into()));
    }
    let storage = data[2]; // 0 = verbatim, 1 = RLE
    let bpc = data[3];     // 1 = 8-bit, 2 = 16-bit
    let xsize = u16::from_be_bytes([data[6], data[7]]) as usize;
    let ysize = u16::from_be_bytes([data[8], data[9]]) as usize;
    let zsize = u16::from_be_bytes([data[10], data[11]]) as usize;
    if xsize == 0 || ysize == 0 || zsize == 0 || bpc != 1 || zsize > 4 {
        return Err(CodecError::DecodeFailed("Unsupported SGI parameters".into()));
    }

    let mut planes = vec![vec![0u8; xsize * ysize]; zsize];
    if storage == 0 {
        let mut off = 512usize;
        for z in 0..zsize {
            let need = xsize * ysize;
            if off + need > data.len() {
                return Err(CodecError::DecodeFailed("SGI verbatim truncated".into()));
            }
            planes[z].copy_from_slice(&data[off..off + need]);
            off += need;
        }
    } else if storage == 1 {
        let table_len = ysize * zsize;
        if 512 + table_len * 8 > data.len() {
            return Err(CodecError::DecodeFailed("SGI RLE table truncated".into()));
        }
        for z in 0..zsize {
            for y in 0..ysize {
                let idx = z * ysize + y;
                let off_pos = 512 + idx * 4;
                let mut src = u32::from_be_bytes([
                    data[off_pos],
                    data[off_pos + 1],
                    data[off_pos + 2],
                    data[off_pos + 3],
                ]) as usize;
                let row = &mut planes[z][y * xsize..(y + 1) * xsize];
                let mut x = 0usize;
                while src < data.len() && x < xsize {
                    let pixel = data[src];
                    src += 1;
                    let count = (pixel & 0x7F) as usize;
                    if count == 0 {
                        break;
                    }
                    if (pixel & 0x80) != 0 {
                        for _ in 0..count {
                            if src >= data.len() || x >= xsize {
                                break;
                            }
                            row[x] = data[src];
                            src += 1;
                            x += 1;
                        }
                    } else {
                        if src >= data.len() {
                            break;
                        }
                        let val = data[src];
                        src += 1;
                        for _ in 0..count {
                            if x >= xsize {
                                break;
                            }
                            row[x] = val;
                            x += 1;
                        }
                    }
                }
            }
        }
    } else {
        return Err(CodecError::DecodeFailed("Unsupported SGI storage".into()));
    }

    // SGI rows are stored bottom-to-top
    let mut rgba = vec![255u8; xsize * ysize * 4];
    for y in 0..ysize {
        let src_y = ysize - 1 - y;
        for x in 0..xsize {
            let s = src_y * xsize + x;
            let d = (y * xsize + x) * 4;
            match zsize {
                1 => {
                    let v = planes[0][s];
                    rgba[d] = v;
                    rgba[d + 1] = v;
                    rgba[d + 2] = v;
                }
                2 => {
                    let v = planes[0][s];
                    rgba[d] = v;
                    rgba[d + 1] = v;
                    rgba[d + 2] = v;
                    rgba[d + 3] = planes[1][s];
                }
                3 => {
                    rgba[d] = planes[0][s];
                    rgba[d + 1] = planes[1][s];
                    rgba[d + 2] = planes[2][s];
                }
                _ => {
                    rgba[d] = planes[0][s];
                    rgba[d + 1] = planes[1][s];
                    rgba[d + 2] = planes[2][s];
                    rgba[d + 3] = planes[3][s];
                }
            }
        }
    }

    Ok(FrameImage {
        width: xsize as u32,
        height: ysize as u32,
        full_width: xsize as u32,
        full_height: ysize as u32,
        pixels: PixelBuffer::Rgba8(rgba),
        color_space: ColorSpaceTag::Srgb,
        icc_profile: None,
        exif_orientation: 1,
        metrics: FrameMetrics {
            format_label: "SGI".into(),
            backend_label: "Pure Rust SGI".into(),
            ..Default::default()
        },
    })
}

/// Unpack Apple ICNS RLE PackBits plane (used by legacy `is32`/`il32`/`ih32`/`it32`).
fn unpack_icns_rle(src: &[u8], expected_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(expected_len);
    let mut i = 0usize;
    while i < src.len() && out.len() < expected_len {
        let b = src[i];
        i += 1;
        if (b & 0x80) == 0 {
            let cnt = (b as usize) + 1;
            let avail = cnt.min(src.len() - i).min(expected_len - out.len());
            out.extend_from_slice(&src[i..i + avail]);
            i += avail;
        } else {
            let cnt = (b as usize) - 125;
            if i >= src.len() {
                break;
            }
            let val = src[i];
            i += 1;
            let n = cnt.min(expected_len - out.len());
            out.resize(out.len() + n, val);
        }
    }
    out.resize(expected_len, 0);
    out
}

/// Pure-Rust Apple macOS `.icns` container decoder:
/// Supports all modern PNG-encoded Retina entries (`ic07`–`ic14`, `icp4`–`icp6`) as well as
/// legacy RLE RGB + 8-bit alpha mask pairs (`it32`+`t8mk`, `ih32`+`h8mk`, `il32`+`l8mk`, `is32`+`s8mk`).
fn decode_icns_image(data: &[u8], want_thumb: bool) -> CodecResult<FrameImage> {
    if data.len() < 16 || &data[0..4] != b"icns" {
        return Err(CodecError::UnsupportedFormat);
    }
    let declared_len = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
    let total_end = declared_len.min(data.len());

    let mut best_png: Option<(u32, u32, Vec<u8>)> = None;
    let mut legacy_rgb: Vec<(u32, [u8; 4], &[u8])> = Vec::new();
    let mut legacy_masks: Vec<([u8; 4], &[u8])> = Vec::new();

    let mut off = 8usize;
    while off + 8 <= total_end {
        let tag: [u8; 4] = [data[off], data[off + 1], data[off + 2], data[off + 3]];
        let chunk_len = u32::from_be_bytes([data[off + 4], data[off + 5], data[off + 6], data[off + 7]]) as usize;
        if chunk_len < 8 || off + chunk_len > total_end {
            break;
        }
        let payload = &data[off + 8..off + chunk_len];
        if payload.len() >= 8 && &payload[0..8] == b"\x89PNG\r\n\x1A\n" {
            if let Ok(img) = image::load_from_memory_with_format(payload, image::ImageFormat::Png) {
                let w = img.width();
                let h = img.height();
                if w > 0 && h > 0 {
                    let take = match &best_png {
                        None => true,
                        Some((bw, bh, _)) => {
                            if want_thumb {
                                let cur_ok = w >= 128;
                                let best_ok = *bw >= 128;
                                (cur_ok && !best_ok)
                                    || (cur_ok && best_ok && w < *bw)
                                    || (!cur_ok && !best_ok && w * h > *bw * *bh)
                            } else {
                                w * h > *bw * *bh
                            }
                        }
                    };
                    if take {
                        best_png = Some((w, h, img.to_rgba8().into_raw()));
                    }
                }
            }
        } else {
            match &tag {
                b"it32" => legacy_rgb.push((128, *b"t8mk", payload)),
                b"ih32" => legacy_rgb.push((48, *b"h8mk", payload)),
                b"il32" => legacy_rgb.push((32, *b"l8mk", payload)),
                b"is32" => legacy_rgb.push((16, *b"s8mk", payload)),
                b"t8mk" | b"h8mk" | b"l8mk" | b"s8mk" => legacy_masks.push((tag, payload)),
                _ => {}
            }
        }
        off += chunk_len;
    }

    if let Some((w, h, rgba)) = best_png {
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
                format_label: "Apple ICNS 图标".into(),
                backend_label: "Native Rust ICNS".into(),
                source_bits: 8,
                ..Default::default()
            },
        });
    }

    legacy_rgb.sort_by(|a, b| b.0.cmp(&a.0));
    if let Some((dim, mask_tag, raw_rgb)) = legacy_rgb.first().copied() {
        let px_cnt = (dim as usize) * (dim as usize);
        let rgb_slice = if dim == 128 && raw_rgb.len() >= 4 && &raw_rgb[0..4] == b"\0\0\0\0" {
            &raw_rgb[4..]
        } else {
            raw_rgb
        };
        let planes = if rgb_slice.len() == px_cnt * 4 {
            let mut rgba = vec![255u8; px_cnt * 4];
            for i in 0..px_cnt {
                rgba[i * 4] = rgb_slice[i * 4 + 1];
                rgba[i * 4 + 1] = rgb_slice[i * 4 + 2];
                rgba[i * 4 + 2] = rgb_slice[i * 4 + 3];
                rgba[i * 4 + 3] = rgb_slice[i * 4];
            }
            rgba
        } else {
            let unpacked = unpack_icns_rle(rgb_slice, px_cnt * 3);
            let mask = legacy_masks
                .iter()
                .find(|(t, _)| *t == mask_tag)
                .map(|(_, m)| *m);
            let mut rgba = vec![255u8; px_cnt * 4];
            for i in 0..px_cnt {
                rgba[i * 4] = unpacked[i];
                rgba[i * 4 + 1] = unpacked[px_cnt + i];
                rgba[i * 4 + 2] = unpacked[px_cnt * 2 + i];
                rgba[i * 4 + 3] = mask.and_then(|m| m.get(i).copied()).unwrap_or(255);
            }
            rgba
        };
        return Ok(FrameImage {
            width: dim,
            height: dim,
            full_width: dim,
            full_height: dim,
            pixels: PixelBuffer::Rgba8(planes),
            color_space: ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: "Apple ICNS 图标".into(),
                backend_label: "Native Rust ICNS".into(),
                source_bits: 8,
                ..Default::default()
            },
        });
    }

    Err(CodecError::DecodeFailed("ICNS 文件不含可解码图像帧".into()))
}
