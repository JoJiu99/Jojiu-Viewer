//! Pure-Rust Astronomical FITS (`.fits`, `.fit`, `.fts`) image decoder.
//!
//! Supports standard 80-byte FITS header blocks (`SIMPLE = T`), `BITPIX` 8 / 16 / 32 / -32 / -64,
//! `BZERO` / `BSCALE` physical calibration, single-channel grayscale and 3-plane RGB (`NAXIS3 = 3`),
//! and robust percentile auto-stretch (2%..99.8%) so deep-sky exposures render crisply immediately.

use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer,
};

struct FitsHeader {
    bitpix: i32,
    #[allow(dead_code)]
    naxis: usize,
    width: usize,
    height: usize,
    planes: usize,
    bzero: f64,
    bscale: f64,
    data_offset: usize,
}

fn parse_header_value(card: &str) -> Option<&str> {
    if card.len() < 10 || &card[8..10] != "= " {
        return None;
    }
    let rest = &card[10..];
    // Strip inline comment outside single quotes
    let val = if let Some(slash) = rest.find('/') {
        &rest[..slash]
    } else {
        rest
    };
    Some(val.trim())
}

fn parse_fits_header(data: &[u8]) -> CodecResult<FitsHeader> {
    const BLOCK: usize = 2880;
    const CARD: usize = 80;
    if data.len() < BLOCK {
        return Err(CodecError::DecodeFailed("FITS 文件过小或头部不完整".into()));
    }

    let mut is_simple = false;
    let mut bitpix: i32 = 0;
    let mut naxis: usize = 0;
    let mut naxis1: usize = 0;
    let mut naxis2: usize = 0;
    let mut naxis3: usize = 1;
    let mut bzero: f64 = 0.0;
    let mut bscale: f64 = 1.0;

    let mut offset = 0usize;
    let mut found_end = false;
    while offset + BLOCK <= data.len() {
        for c in 0..(BLOCK / CARD) {
            let start = offset + c * CARD;
            let raw = &data[start..start + CARD];
            let card = String::from_utf8_lossy(raw);
            let key = card[..8].trim();
            match key {
                "SIMPLE" => {
                    if let Some(v) = parse_header_value(&card) {
                        is_simple = v == "T";
                    }
                }
                "BITPIX" => {
                    if let Some(v) = parse_header_value(&card) {
                        bitpix = v.parse::<i32>().unwrap_or(0);
                    }
                }
                "NAXIS" => {
                    if let Some(v) = parse_header_value(&card) {
                        naxis = v.parse::<usize>().unwrap_or(0);
                    }
                }
                "NAXIS1" => {
                    if let Some(v) = parse_header_value(&card) {
                        naxis1 = v.parse::<usize>().unwrap_or(0);
                    }
                }
                "NAXIS2" => {
                    if let Some(v) = parse_header_value(&card) {
                        naxis2 = v.parse::<usize>().unwrap_or(0);
                    }
                }
                "NAXIS3" => {
                    if let Some(v) = parse_header_value(&card) {
                        naxis3 = v.parse::<usize>().unwrap_or(1);
                    }
                }
                "BZERO" => {
                    if let Some(v) = parse_header_value(&card) {
                        bzero = v.parse::<f64>().unwrap_or(0.0);
                    }
                }
                "BSCALE" => {
                    if let Some(v) = parse_header_value(&card) {
                        bscale = v.parse::<f64>().unwrap_or(1.0);
                    }
                }
                "END" => {
                    found_end = true;
                    break;
                }
                _ => {}
            }
        }
        offset += BLOCK;
        if found_end {
            break;
        }
        // Guard against malformed headers exceeding 2 MB
        if offset > 2 * 1024 * 1024 {
            break;
        }
    }

    if !is_simple || !found_end {
        return Err(CodecError::DecodeFailed("不是有效的标准 FITS 图像头".into()));
    }
    if naxis < 2 || naxis1 == 0 || naxis2 == 0 {
        return Err(CodecError::DecodeFailed(
            "FITS 文件不包含 2D/3D 图像矩阵（可能为天文表格数据）".into(),
        ));
    }
    if !matches!(bitpix, 8 | 16 | 32 | -32 | -64) {
        return Err(CodecError::DecodeFailed(format!(
            "不支持的 FITS BITPIX 位深: {bitpix}"
        )));
    }
    let px_count = naxis1
        .checked_mul(naxis2)
        .ok_or_else(|| CodecError::DecodeFailed("FITS 尺寸溢出".into()))?;
    if px_count > 120_000_000 {
        return Err(CodecError::DecodeFailed(
            "FITS 图像像素超过 1.2 亿安全上限".into(),
        ));
    }

    Ok(FitsHeader {
        bitpix,
        naxis,
        width: naxis1,
        height: naxis2,
        planes: if naxis >= 3 && naxis3 >= 3 { 3 } else { 1 },
        bzero,
        bscale,
        data_offset: offset,
    })
}

#[inline]
fn read_sample_be(buf: &[u8], bitpix: i32, idx: usize) -> Option<f64> {
    match bitpix {
        8 => buf.get(idx).map(|&b| b as f64),
        16 => {
            let o = idx * 2;
            if o + 2 <= buf.len() {
                Some(i16::from_be_bytes([buf[o], buf[o + 1]]) as f64)
            } else {
                None
            }
        }
        32 => {
            let o = idx * 4;
            if o + 4 <= buf.len() {
                Some(i32::from_be_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]) as f64)
            } else {
                None
            }
        }
        -32 => {
            let o = idx * 4;
            if o + 4 <= buf.len() {
                Some(f32::from_be_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]) as f64)
            } else {
                None
            }
        }
        -64 => {
            let o = idx * 8;
            if o + 8 <= buf.len() {
                Some(f64::from_be_bytes([
                    buf[o],
                    buf[o + 1],
                    buf[o + 2],
                    buf[o + 3],
                    buf[o + 4],
                    buf[o + 5],
                    buf[o + 6],
                    buf[o + 7],
                ]))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn robust_percentile_bounds(vals: &[f64]) -> (f64, f64) {
    let total = vals.len();
    if total == 0 {
        return (0.0, 1.0);
    }
    let step = (total / 16384).max(1);
    let mut sample: Vec<f64> = vals
        .iter()
        .step_by(step)
        .copied()
        .filter(|v| v.is_finite())
        .collect();
    if sample.is_empty() {
        return (0.0, 1.0);
    }
    sample.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let lo_idx = (sample.len() as f64 * 0.015) as usize;
    let hi_idx = ((sample.len() as f64 * 0.998) as usize).min(sample.len() - 1);
    let lo = sample[lo_idx];
    let hi = sample[hi_idx];
    if (hi - lo).abs() < 1e-12 {
        (lo, lo + 1.0)
    } else {
        (lo, hi)
    }
}

#[inline]
fn stretch_to_u8(v: f64, lo: f64, inv_span: f64) -> u8 {
    if !v.is_finite() {
        return 0;
    }
    let t = ((v - lo) * inv_span).clamp(0.0, 1.0);
    // Mild asinh midtone lift so faint nebulae are visible while preserving bright stars
    let stretched = (t * 8.0).asinh() / (8.0f64).asinh();
    (stretched.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Decode a FITS image from zero-copy mapped bytes into an upright RGBA8 `FrameImage`.
pub fn decode_fits(data: &[u8]) -> CodecResult<FrameImage> {
    let hdr = parse_fits_header(data)?;
    let pixel_bytes = &data[hdr.data_offset..];
    let w = hdr.width;
    let h = hdr.height;
    let plane_len = w * h;
    let total_samples = plane_len * hdr.planes;

    let mut calibrated = Vec::with_capacity(total_samples);
    for i in 0..total_samples {
        let raw = read_sample_be(pixel_bytes, hdr.bitpix, i).unwrap_or(0.0);
        calibrated.push(raw * hdr.bscale + hdr.bzero);
    }

    let mut rgba = vec![0u8; plane_len * 4];
    if hdr.planes == 3 {
        let r_plane = &calibrated[0..plane_len];
        let g_plane = &calibrated[plane_len..plane_len * 2];
        let b_plane = &calibrated[plane_len * 2..plane_len * 3];
        let (r_lo, r_hi) = robust_percentile_bounds(r_plane);
        let (g_lo, g_hi) = robust_percentile_bounds(g_plane);
        let (b_lo, b_hi) = robust_percentile_bounds(b_plane);
        let r_inv = 1.0 / (r_hi - r_lo);
        let g_inv = 1.0 / (g_hi - g_lo);
        let b_inv = 1.0 / (b_hi - b_lo);

        for y in 0..h {
            // FITS origin is bottom-left; flip vertically for standard top-left display
            let sy = h - 1 - y;
            for x in 0..w {
                let si = sy * w + x;
                let di = (y * w + x) * 4;
                rgba[di] = stretch_to_u8(r_plane[si], r_lo, r_inv);
                rgba[di + 1] = stretch_to_u8(g_plane[si], g_lo, g_inv);
                rgba[di + 2] = stretch_to_u8(b_plane[si], b_lo, b_inv);
                rgba[di + 3] = 255;
            }
        }
    } else {
        let (lo, hi) = robust_percentile_bounds(&calibrated);
        let inv = 1.0 / (hi - lo);
        for y in 0..h {
            let sy = h - 1 - y;
            for x in 0..w {
                let si = sy * w + x;
                let di = (y * w + x) * 4;
                let g = stretch_to_u8(calibrated[si], lo, inv);
                rgba[di] = g;
                rgba[di + 1] = g;
                rgba[di + 2] = g;
                rgba[di + 3] = 255;
            }
        }
    }

    Ok(FrameImage {
        width: w as u32,
        height: h as u32,
        full_width: w as u32,
        full_height: h as u32,
        pixels: PixelBuffer::Rgba8(rgba),
        color_space: ColorSpaceTag::Srgb,
        icc_profile: None,
        exif_orientation: 1,
        metrics: FrameMetrics {
            format_label: format!("FITS (BITPIX {})", hdr.bitpix),
            backend_label: "Pure-Rust FITS 天文解码".into(),
            source_bits: hdr.bitpix.unsigned_abs().min(255) as u8,
            ..Default::default()
        },
    })
}
