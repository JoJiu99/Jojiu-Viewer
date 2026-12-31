// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Clean-room pure-Rust 14-bit decoder for Nikon High Efficiency (HE / HE*) NEF RAW files.
//!
//! Decodes the ISO/IEC 21122-1 (JPEG XS) Bayer CFA codestream directly in memory into a
//! 14-bit `Vec<u16>` RGGB mosaic with zero intermediate DNG conversion and zero third-party
//! codec dependencies, feeding straight into `jojiu_codec`'s GPU Compute RCD (`R16_UNORM`)
//! and CPU Bayer demosaic pipelines.
//!
//! Patent Notice: This module is gated behind the opt-in `nikon-he-native` Cargo feature
//! (disabled by default in public prebuilt releases). The MIT / Apache-2.0 source license
//! covers code copyright only and does not grant any third-party patent rights relating to
//! ISO/IEC 21122 (JPEG XS) or intoPIX TicoRAW.

use rayon::prelude::*;
use std::fmt;

/// Decoded 14-bit Nikon HE / HE* Bayer RAW sensor frame ready for GPU/CPU demosaicing.
pub struct NikonHeRaw {
    pub make: String,
    pub model: String,
    pub raw_w: usize,
    pub raw_h: usize,
    pub crop_x: usize,
    pub crop_y: usize,
    pub crop_w: usize,
    pub crop_h: usize,
    pub bits_per_sample: u8,
    pub cfa_pattern: [u8; 4],
    pub black_levels: [f32; 4],
    pub white_level: f32,
    pub wb_coeffs: [f32; 3],
    pub orientation: u32,
    pub pixels: Vec<u16>,
}

#[derive(Debug)]
pub enum NikonHeError {
    Container(&'static str),
    Header(&'static str),
    Unsupported(&'static str),
    Entropy(&'static str),
}

impl fmt::Display for NikonHeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Container(m) => write!(f, "Nikon HE container error: {m}"),
            Self::Header(m) => write!(f, "Nikon HE header error: {m}"),
            Self::Unsupported(m) => write!(f, "Unsupported Nikon HE profile: {m}"),
            Self::Entropy(m) => write!(f, "Nikon HE bitstream entropy error: {m}"),
        }
    }
}

impl std::error::Error for NikonHeError {}

// ---------------------------------------------------------------------------
// 1. TIFF / NEF Container & Nikon MakerNote Parser
// ---------------------------------------------------------------------------

struct NefContainerMeta<'a> {
    make: String,
    model: String,
    orientation: u32,
    bits_per_sample: u8,
    cfa_pattern: [u8; 4],
    black_levels: Option<[f32; 4]>,
    wb_coeffs: Option<[f32; 3]>,
    crop: Option<(usize, usize, usize, usize)>,
    codestream: &'a [u8],
}

#[inline]
fn r_u16(buf: &[u8], off: usize, le: bool) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    Some(if le {
        u16::from_le_bytes([b[0], b[1]])
    } else {
        u16::from_be_bytes([b[0], b[1]])
    })
}

#[inline]
fn r_u32(buf: &[u8], off: usize, le: bool) -> Option<u32> {
    let b = buf.get(off..off + 4)?;
    Some(if le {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
    })
}

#[inline]
fn r_be16(buf: &[u8], off: usize) -> Option<u16> {
    let b = buf.get(off..off + 2)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn read_tiff_ascii(buf: &[u8], base: usize, entry_off: usize, count: usize, le: bool) -> String {
    if count == 0 || count > 256 {
        return String::new();
    }
    let slice = if count <= 4 {
        buf.get(entry_off + 8..entry_off + 8 + count)
    } else {
        r_u32(buf, entry_off + 8, le)
            .and_then(|o| buf.get(base.saturating_add(o as usize)..base.saturating_add(o as usize + count)))
    };
    let Some(bytes) = slice else {
        return String::new();
    };
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

fn read_tiff_scalar_u32(buf: &[u8], entry_off: usize, typ: u16, le: bool) -> Option<u32> {
    match typ {
        1 | 6 | 7 => buf.get(entry_off + 8).map(|&v| v as u32),
        3 | 8 => r_u16(buf, entry_off + 8, le).map(|v| v as u32),
        4 | 9 => r_u32(buf, entry_off + 8, le),
        _ => r_u32(buf, entry_off + 8, le),
    }
}

fn parse_nef_container(data: &[u8]) -> Result<NefContainerMeta<'_>, NikonHeError> {
    if data.len() < 16 {
        return Err(NikonHeError::Container("file too short"));
    }
    let le = match &data[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return Err(NikonHeError::Container("invalid TIFF byte order")),
    };
    if r_u16(data, 2, le) != Some(42) {
        return Err(NikonHeError::Container("invalid TIFF magic"));
    }
    let ifd0_off = r_u32(data, 4, le).ok_or(NikonHeError::Container("missing IFD0 offset"))? as usize;

    let mut make = String::from("NIKON CORPORATION");
    let mut model = String::new();
    let mut orientation = 1u32;
    let mut sub_ifds: Vec<usize> = Vec::new();
    let mut exif_ifd_off: Option<usize> = None;

    // Walk IFD0
    if let Some(cnt) = r_u16(data, ifd0_off, le) {
        for i in 0..(cnt as usize).min(256) {
            let e = ifd0_off + 2 + i * 12;
            if e + 12 > data.len() {
                break;
            }
            let tag = r_u16(data, e, le).unwrap_or(0);
            let typ = r_u16(data, e + 2, le).unwrap_or(0);
            let count = r_u32(data, e + 4, le).unwrap_or(0) as usize;
            match tag {
                0x010F => {
                    let s = read_tiff_ascii(data, 0, e, count, le);
                    if !s.is_empty() {
                        make = s;
                    }
                }
                0x0110 => model = read_tiff_ascii(data, 0, e, count, le),
                0x0112 => {
                    if let Some(v) = read_tiff_scalar_u32(data, e, typ, le) {
                        if (1..=8).contains(&v) {
                            orientation = v;
                        }
                    }
                }
                0x014A => {
                    if count == 1 {
                        if let Some(o) = r_u32(data, e + 8, le) {
                            sub_ifds.push(o as usize);
                        }
                    } else if count <= 16 {
                        if let Some(arr_off) = r_u32(data, e + 8, le) {
                            for k in 0..count {
                                if let Some(o) = r_u32(data, arr_off as usize + k * 4, le) {
                                    sub_ifds.push(o as usize);
                                }
                            }
                        }
                    }
                }
                0x8769 => {
                    exif_ifd_off = r_u32(data, e + 8, le).map(|v| v as usize);
                }
                _ => {}
            }
        }
    }

    // Locate the widest CFA SubIFD (NewSubfileType == 0, Photometric == 32803),
    // following both SubIFDs (0x014A) and NextIFD chains across all Nikon Z-series NEF layouts.
    let mut best_raw: Option<(usize, usize, u8, [u8; 4], usize, usize)> = None;
    let mut queue = sub_ifds;
    queue.push(ifd0_off);
    let mut visited = Vec::with_capacity(16);
    while let Some(ifd_off) = queue.pop() {
        if ifd_off == 0 || ifd_off + 2 > data.len() || visited.len() >= 32 || visited.contains(&ifd_off) {
            continue;
        }
        visited.push(ifd_off);
        let Some(cnt) = r_u16(data, ifd_off, le) else { continue };
        let mut subfile_type = u32::MAX;
        let mut photo = 0u32;
        let mut w = 0usize;
        let mut h = 0usize;
        let mut bps = 14u8;
        let mut strip_off = 0usize;
        let mut strip_len = 0usize;
        let mut cfa = [0u8, 1, 1, 2];

        for i in 0..(cnt as usize).min(256) {
            let e = ifd_off + 2 + i * 12;
            if e + 12 > data.len() {
                break;
            }
            let tag = r_u16(data, e, le).unwrap_or(0);
            let typ = r_u16(data, e + 2, le).unwrap_or(0);
            let count = r_u32(data, e + 4, le).unwrap_or(0) as usize;
            match tag {
                0x00FE => subfile_type = read_tiff_scalar_u32(data, e, typ, le).unwrap_or(u32::MAX),
                0x0100 => w = read_tiff_scalar_u32(data, e, typ, le).unwrap_or(0) as usize,
                0x0101 => h = read_tiff_scalar_u32(data, e, typ, le).unwrap_or(0) as usize,
                0x0102 => bps = read_tiff_scalar_u32(data, e, typ, le).unwrap_or(14) as u8,
                0x0106 => photo = read_tiff_scalar_u32(data, e, typ, le).unwrap_or(0),
                0x0111 | 0x0144 if count == 1 => {
                    let v = read_tiff_scalar_u32(data, e, typ, le).unwrap_or(0) as usize;
                    if v > 0 {
                        strip_off = v;
                    }
                }
                0x0117 | 0x0145 if count == 1 => {
                    let v = read_tiff_scalar_u32(data, e, typ, le).unwrap_or(0) as usize;
                    if v > 0 {
                        strip_len = v;
                    }
                }
                0x014A => {
                    if count == 1 {
                        if let Some(o) = r_u32(data, e + 8, le) {
                            queue.push(o as usize);
                        }
                    } else if count <= 16 {
                        if let Some(arr_off) = r_u32(data, e + 8, le) {
                            for k in 0..count {
                                if let Some(o) = r_u32(data, arr_off as usize + k * 4, le) {
                                    queue.push(o as usize);
                                }
                            }
                        }
                    }
                }
                0x828E if count == 4 => {
                    if let Some(b) = data.get(e + 8..e + 12) {
                        cfa.copy_from_slice(b);
                    }
                }
                _ => {}
            }
        }
        let next_ptr_off = ifd_off + 2 + (cnt as usize).min(256) * 12;
        if let Some(next_ifd) = r_u32(data, next_ptr_off, le) {
            if next_ifd > 0 {
                queue.push(next_ifd as usize);
            }
        }

        if (subfile_type == 0 || subfile_type == u32::MAX)
            && photo == 32803
            && w >= 16
            && h >= 4
            && strip_len > 64
        {
            if let Some(s) = data.get(strip_off..strip_off.saturating_add(strip_len)) {
                // Locate JPEG-XS SOC+PIH signature (`FF 10 FF 50`) either directly at offset 0
                // or after an optional intoPIX TicoRAW header box (`CONTACT_INTOPIX_...`).
                let scan = s.len().min(256);
                if let Some(rel) = s[..scan].windows(4).position(|win| win == [0xFF, 0x10, 0xFF, 0x50]) {
                    let adj_off = strip_off + rel;
                    let adj_len = strip_len - rel;
                    if best_raw.map_or(true, |b| w > b.0) {
                        best_raw = Some((w, h, bps, cfa, adj_off, adj_len));
                    }
                }
            }
        }
    }

    let (raw_w, raw_h, bits_per_sample, cfa_pattern, strip_off, strip_len) =
        best_raw.ok_or(NikonHeError::Container("no Nikon HE/HE* CFA codestream SubIFD found"))?;
    let codestream = data
        .get(strip_off..strip_off + strip_len)
        .ok_or(NikonHeError::Container("codestream strip out of bounds"))?;

    // Parse Nikon Type-3 MakerNote (black levels, WB multipliers, crop area)
    let mut black_levels = None;
    let mut wb_coeffs = None;
    let mut crop = None;

    let mut mn_off_opt: Option<usize> = None;
    if let Some(exif_off) = exif_ifd_off {
        if let Some(ecnt) = r_u16(data, exif_off, le) {
            for i in 0..(ecnt as usize).min(256) {
                let e = exif_off + 2 + i * 12;
                if e + 12 > data.len() {
                    break;
                }
                if r_u16(data, e, le) == Some(0x927C) {
                    let cand = r_u32(data, e + 8, le).unwrap_or(0) as usize;
                    if data.get(cand..cand + 6) == Some(b"Nikon\0") && cand + 18 <= data.len() {
                        mn_off_opt = Some(cand);
                    }
                    break;
                }
            }
        }
    }
    if mn_off_opt.is_none() {
        let scan_len = data.len().min(512 * 1024);
        if let Some(pos) = data[..scan_len].windows(7).position(|w| w == b"Nikon\0\x02") {
            if pos + 18 <= data.len() {
                mn_off_opt = Some(pos);
            }
        }
    }

    if let Some(mn_off) = mn_off_opt {
        let base = mn_off + 10;
        let mn_le = match data.get(base..base + 2) {
            Some(b"II") => true,
            Some(b"MM") => false,
            _ => le,
        };
        if let Some(rel_ifd) = r_u32(data, base + 4, mn_le) {
            let mn_ifd = base.saturating_add(rel_ifd as usize);
            if let Some(mcnt) = r_u16(data, mn_ifd, mn_le) {
                for m in 0..(mcnt as usize).min(256) {
                    let me = mn_ifd + 2 + m * 12;
                    if me + 12 > data.len() {
                        break;
                    }
                    let mtag = r_u16(data, me, mn_le).unwrap_or(0);
                    let mcnt_val = r_u32(data, me + 4, mn_le).unwrap_or(0) as usize;
                    let mval_off = r_u32(data, me + 8, mn_le).unwrap_or(0) as usize;
                    let abs_off = base.saturating_add(mval_off);
                    match mtag {
                        // WB_RBLevels: 4 rationals (R, B, G0, G1)
                        0x000C if mcnt_val >= 2 => {
                            let r_n = r_u32(data, abs_off, mn_le).unwrap_or(0) as f32;
                            let r_d = r_u32(data, abs_off + 4, mn_le).unwrap_or(1) as f32;
                            let b_n = r_u32(data, abs_off + 8, mn_le).unwrap_or(0) as f32;
                            let b_d = r_u32(data, abs_off + 12, mn_le).unwrap_or(1) as f32;
                            let mut g = 1.0f32;
                            if mcnt_val >= 3 {
                                let g_n = r_u32(data, abs_off + 16, mn_le).unwrap_or(0) as f32;
                                let g_d = r_u32(data, abs_off + 20, mn_le).unwrap_or(1) as f32;
                                if g_d > 0.0 && g_n > 0.0 {
                                    g = g_n / g_d;
                                }
                            }
                            if r_d > 0.0 && b_d > 0.0 && r_n > 0.0 && b_n > 0.0 {
                                wb_coeffs = Some([
                                    ((r_n / r_d) / g).clamp(0.25, 5.0),
                                    1.0,
                                    ((b_n / b_d) / g).clamp(0.25, 5.0),
                                ]);
                            }
                        }
                        // BlackLevel: 4 u16 values
                        0x003D if mcnt_val >= 4 => {
                            if let (Some(b0), Some(b1), Some(b2), Some(b3)) = (
                                r_u16(data, abs_off, mn_le),
                                r_u16(data, abs_off + 2, mn_le),
                                r_u16(data, abs_off + 4, mn_le),
                                r_u16(data, abs_off + 6, mn_le),
                            ) {
                                black_levels = Some([b0 as f32, b1 as f32, b2 as f32, b3 as f32]);
                            }
                        }
                        // CropArea: 4 u16 values (x, y, w, h)
                        0x0045 if mcnt_val >= 4 => {
                            if let (Some(cx), Some(cy), Some(cw), Some(ch)) = (
                                r_u16(data, abs_off, mn_le),
                                r_u16(data, abs_off + 2, mn_le),
                                r_u16(data, abs_off + 4, mn_le),
                                r_u16(data, abs_off + 6, mn_le),
                            ) {
                                let (cx, cy, cw, ch) = (cx as usize, cy as usize, cw as usize, ch as usize);
                                if cw >= 16 && ch >= 16 && cx + cw <= raw_w && cy + ch <= raw_h {
                                    crop = Some((cx, cy, cw, ch));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    Ok(NefContainerMeta {
        make,
        model,
        orientation,
        bits_per_sample,
        cfa_pattern,
        black_levels,
        wb_coeffs,
        crop,
        codestream,
    })
}

// ---------------------------------------------------------------------------
// 2. JPEG XS Bayer Codestream Header, Band Geometry & Schedule
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct CompSpec {
    nlx: u8,
    nly: u8,
}

struct CodestreamHeader {
    wf: usize,
    hf: usize,
    hsl: usize,
    ss: usize,
    bw: u8,
    fq: u8,
    br: u8,
    qpih: u8,
    rm: u8,
    comps: [CompSpec; 4],
    wgt_raw: Vec<(u8, u8)>,
    curve_b: i64,
    curve_a: i64,
    curve_c: i64,
    first_slh_offset: usize,
}

#[derive(Clone, Copy)]
struct BandGeom {
    x_offset: usize,
    width: usize,
    gcli_groups: usize,
    sig_groups: usize,
    gain: u8,
    priority: u8,
}

struct PacketBandRef {
    band_idx: usize,
    row_in_precinct: usize, // 0 or 1
}

struct PacketSpec {
    comp: usize,
    bands: Vec<PacketBandRef>,
}

fn parse_codestream_header(stream: &[u8]) -> Result<CodestreamHeader, NikonHeError> {
    if stream.len() < 64 || r_be16(stream, 0) != Some(0xFF10) {
        return Err(NikonHeError::Header("missing SOC (0xFF10) marker"));
    }

    let mut pos = 2usize;
    let mut pih_seen = false;
    let mut cdt_seen = false;
    let mut wgt_seen = false;

    let mut wf = 0usize;
    let mut hf = 0usize;
    let mut hsl = 0usize;
    let mut ss = 0usize;
    let mut bw = 0u8;
    let mut fq = 0u8;
    let mut br = 0u8;
    let mut qpih = 0u8;
    let mut rm = 0u8;
    let mut pih_nlx = 0u8;
    let mut pih_nly = 0u8;
    let mut curve_b = 0i64;
    let mut curve_a = 0i64;
    let mut curve_c = 0i64;
    let mut comps = [CompSpec { nlx: 0, nly: 0 }; 4];
    let mut wgt_raw: Vec<(u8, u8)> = Vec::new();

    while pos + 4 <= stream.len() {
        let mk = r_be16(stream, pos).ok_or(NikonHeError::Header("unexpected EOF in markers"))?;
        if mk == 0xFF20 {
            break;
        }
        let mlen = r_be16(stream, pos + 2).ok_or(NikonHeError::Header("truncated marker length"))? as usize;
        if mlen < 2 || pos + 2 + mlen > stream.len() {
            return Err(NikonHeError::Header("invalid marker length"));
        }
        let payload = &stream[pos + 4..pos + 2 + mlen];
        pos += 2 + mlen;

        match mk {
            0xFF50 => {
                // CAP marker: skip vendor signature payload
            }
            0xFF12 => {
                // PIH: 24 standard bytes + >= 12 vendor curve bytes
                if payload.len() < 36 {
                    return Err(NikonHeError::Unsupported("PIH payload missing transfer-curve extension"));
                }
                wf = r_be16(payload, 8).unwrap_or(0) as usize;
                hf = r_be16(payload, 10).unwrap_or(0) as usize;
                let cw = r_be16(payload, 12).unwrap_or(0);
                hsl = r_be16(payload, 14).unwrap_or(0) as usize;
                let nc = payload[16];
                let ng = payload[17];
                ss = payload[18] as usize;
                bw = payload[19];
                fq = payload[20] >> 4;
                br = payload[20] & 0x0F;
                let ppoc = (payload[21] >> 4) & 0x07;
                let cpih = payload[21] & 0x0F;
                pih_nlx = payload[22] >> 4;
                pih_nly = payload[22] & 0x0F;
                qpih = (payload[23] >> 4) & 0x03;
                let fs = (payload[23] >> 2) & 0x03;
                rm = payload[23] & 0x03;

                if nc != 4
                    || cpih != 0
                    || ppoc != 1
                    || cw != 0
                    || ng != 4
                    || ss == 0
                    || fq > 8
                    || bw > 20
                    || !(1..=8).contains(&br)
                    || fs != 1
                    || qpih > 1
                    || rm > 1
                    || hsl == 0
                    || wf < 16
                    || hf < 4
                    || (wf & 1) != 0
                    || (hf & 3) != 0
                {
                    return Err(NikonHeError::Unsupported("PIH parameters outside supported Nikon HE profile"));
                }

                let t = &payload[24..];
                curve_b = (((t[3] & 0x0F) as i64) << 8) | (t[4] as i64);
                curve_a = (((t[7] & 0x03) as i64) << 16) | ((t[8] as i64) << 8) | (t[9] as i64);
                curve_c = ((t[10] as i64) << 8) | (t[11] as i64);
                pih_seen = true;
            }
            0xFF13 => {
                // CDT: 4 entries, either 3 bytes each (vendor per-comp NLx/NLy) or 2 bytes each
                let stride = if payload.len() == 12 {
                    3
                } else if payload.len() == 8 {
                    2
                } else {
                    return Err(NikonHeError::Unsupported("CDT must carry 4 components"));
                };
                for c in 0..4 {
                    let sxy = payload[c * stride + 1];
                    if (sxy >> 4) != 1 || (sxy & 0x0F) != 1 {
                        return Err(NikonHeError::Unsupported("non-1x1 component subsampling"));
                    }
                    let (nlx, nly) = if stride == 3 {
                        let d = payload[c * 3 + 2];
                        (d >> 4, d & 0x0F)
                    } else {
                        (pih_nlx, pih_nly)
                    };
                    if nly > 1 || (nly == 0 && nlx != 0) || nlx > 8 {
                        return Err(NikonHeError::Unsupported("unsupported per-component DWT depth"));
                    }
                    comps[c] = CompSpec { nlx, nly };
                }
                cdt_seen = true;
            }
            0xFF14 => {
                if payload.len() % 2 != 0 || payload.is_empty() {
                    return Err(NikonHeError::Header("invalid WGT payload length"));
                }
                wgt_raw.clear();
                for pair in payload.chunks_exact(2) {
                    wgt_raw.push((pair[0], pair[1]));
                }
                wgt_seen = true;
            }
            _ => {
                // Skip optional / unknown marker segments
            }
        }
    }

    if !pih_seen || !cdt_seen || !wgt_seen {
        return Err(NikonHeError::Header("missing mandatory PIH/CDT/WGT header markers"));
    }
    if stream.len() < (wf * hf) / 16 {
        return Err(NikonHeError::Header("codestream length implausibly short for frame dimensions"));
    }

    Ok(CodestreamHeader {
        wf,
        hf,
        hsl,
        ss,
        bw,
        fq,
        br,
        qpih,
        rm,
        comps,
        wgt_raw,
        curve_b,
        curve_a,
        curve_c,
        first_slh_offset: pos,
    })
}

fn build_bands_and_packets(
    hdr: &CodestreamHeader,
) -> Result<(Vec<BandGeom>, Vec<PacketSpec>), NikonHeError> {
    let plane_w = hdr.wf / 2;
    let mut bands: Vec<BandGeom> = Vec::with_capacity(32);
    let mut comp_low_ranges: [(usize, usize); 4] = [(0, 0); 4];
    let mut comp_high_ranges: [(usize, usize); 4] = [(0, 0); 4];

    for c in 0..4 {
        let cs = hdr.comps[c];
        let start = bands.len();
        if cs.nly == 0 {
            let gcli_groups = plane_w.div_ceil(4);
            bands.push(BandGeom {
                x_offset: 0,
                width: plane_w,
                gcli_groups,
                sig_groups: gcli_groups.div_ceil(hdr.ss),
                gain: 0,
                priority: 0,
            });
            comp_low_ranges[c] = (start, start + 1);
            comp_high_ranges[c] = (start, start + 1);
        } else {
            // Horizontal low/high cascade across `nlx` levels
            let nlx = cs.nlx as usize;
            let mut high_widths = [0usize; 8];
            let mut cur_w = plane_w;
            for lvl in 0..nlx {
                let h_w = cur_w / 2;
                high_widths[lvl] = h_w;
                cur_w -= h_w;
            }
            let mut x_off = 0usize;
            // b0 = LL
            let ll_w = cur_w;
            let ll_g = ll_w.div_ceil(4);
            bands.push(BandGeom {
                x_offset: x_off,
                width: ll_w,
                gcli_groups: ll_g,
                sig_groups: ll_g.div_ceil(hdr.ss),
                gain: 0,
                priority: 0,
            });
            x_off += ll_w;
            // b1..=b_{nlx} = H_{nlx} .. H_1
            for lvl in (0..nlx).rev() {
                let bw_i = high_widths[lvl];
                let bg = bw_i.div_ceil(4);
                bands.push(BandGeom {
                    x_offset: x_off,
                    width: bw_i,
                    gcli_groups: bg,
                    sig_groups: bg.div_ceil(hdr.ss),
                    gain: 0,
                    priority: 0,
                });
                x_off += bw_i;
            }
            let low_end = bands.len();
            comp_low_ranges[c] = (start, low_end);

            // Vertical high row: LH1 (ceil(W/2)) + HH1 (floor(W/2))
            let hh_w = plane_w / 2;
            let lh_w = plane_w - hh_w;
            let lh_g = lh_w.div_ceil(4);
            let hh_g = hh_w.div_ceil(4);
            bands.push(BandGeom {
                x_offset: 0,
                width: lh_w,
                gcli_groups: lh_g,
                sig_groups: lh_g.div_ceil(hdr.ss),
                gain: 0,
                priority: 0,
            });
            bands.push(BandGeom {
                x_offset: lh_w,
                width: hh_w,
                gcli_groups: hh_g,
                sig_groups: hh_g.div_ceil(hdr.ss),
                gain: 0,
                priority: 0,
            });
            comp_high_ranges[c] = (low_end, bands.len());
        }
    }

    if bands.len() != hdr.wgt_raw.len() {
        return Err(NikonHeError::Header("WGT entry count does not match band count"));
    }

    // Build Ppoc = 1 packet schedule: half 0 across c=0..4, then half 1 across c=0..4
    let mut packets: Vec<PacketSpec> = Vec::with_capacity(8);
    for half in 0..2 {
        for c in 0..4 {
            let (s, e) = if half == 0 {
                comp_low_ranges[c]
            } else {
                comp_high_ranges[c]
            };
            let mut refs = Vec::with_capacity(e - s);
            for b in s..e {
                refs.push(PacketBandRef {
                    band_idx: b,
                    row_in_precinct: half,
                });
            }
            packets.push(PacketSpec { comp: c, bands: refs });
        }
    }

    // Assign WGT (gain, priority) in order of first band appearance in packets
    let mut assigned = vec![false; bands.len()];
    let mut w_cursor = 0usize;
    for pkt in &packets {
        for r in &pkt.bands {
            if !assigned[r.band_idx] {
                let (g, p) = hdr.wgt_raw[w_cursor];
                bands[r.band_idx].gain = g;
                bands[r.band_idx].priority = p;
                assigned[r.band_idx] = true;
                w_cursor += 1;
            }
        }
    }
    if w_cursor != bands.len() {
        return Err(NikonHeError::Header("incomplete WGT assignment"));
    }

    Ok((bands, packets))
}

// ---------------------------------------------------------------------------
// 3. Slice Framing & MSB-First BitReader
// ---------------------------------------------------------------------------

struct SliceSpan<'a> {
    precincts: Vec<&'a [u8]>,
}

fn frame_slices<'a>(
    stream: &'a [u8],
    hdr: &CodestreamHeader,
    num_bands: usize,
) -> Result<Vec<SliceSpan<'a>>, NikonHeError> {
    let plane_h = hdr.hf / 2;
    let precinct_rows = plane_h / 2;
    let num_slices = precinct_rows.div_ceil(hdr.hsl);
    let ph_len = 5 + (2 * num_bands).div_ceil(8);

    let mut pos = hdr.first_slh_offset;
    let mut slices = Vec::with_capacity(num_slices);

    for s_idx in 0..num_slices {
        if pos + 6 > stream.len() {
            return Err(NikonHeError::Header("truncated SLH marker"));
        }
        if r_be16(stream, pos) != Some(0xFF20) || r_be16(stream, pos + 2) != Some(4) {
            return Err(NikonHeError::Header("expected SLH (0xFF20 len=4)"));
        }
        if r_be16(stream, pos + 4) != Some(s_idx as u16) {
            return Err(NikonHeError::Header("unexpected SLH slice index"));
        }
        pos += 6;

        let p_count = hdr.hsl.min(precinct_rows - s_idx * hdr.hsl);
        let mut precincts = Vec::with_capacity(p_count);
        for _ in 0..p_count {
            if pos + ph_len > stream.len() {
                return Err(NikonHeError::Header("truncated precinct header"));
            }
            let lprc = ((stream[pos] as usize) << 16)
                | ((stream[pos + 1] as usize) << 8)
                | (stream[pos + 2] as usize);
            let total = ph_len + lprc;
            if pos + total > stream.len() {
                return Err(NikonHeError::Header("precinct payload exceeds codestream"));
            }
            precincts.push(&stream[pos..pos + total]);
            pos += total;
        }
        slices.push(SliceSpan { precincts });
    }

    // Skip optional zero padding before EOC (0xFF11)
    while pos < stream.len() && stream[pos] == 0 {
        pos += 1;
    }
    if r_be16(stream, pos) != Some(0xFF11) {
        return Err(NikonHeError::Header("missing EOC (0xFF11) after final slice"));
    }

    Ok(slices)
}

struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
    bit_len: usize,
}

impl<'a> BitReader<'a> {
    #[inline]
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            bit_pos: 0,
            bit_len: data.len() * 8,
        }
    }

    #[inline]
    fn read_bit(&mut self) -> Result<u32, NikonHeError> {
        if self.bit_pos >= self.bit_len {
            return Err(NikonHeError::Entropy("bitstream underrun"));
        }
        let byte = self.data[self.bit_pos >> 3];
        let shift = 7 - (self.bit_pos & 7);
        self.bit_pos += 1;
        Ok(((byte >> shift) & 1) as u32)
    }

    #[inline]
    fn read_bits(&mut self, n: usize) -> Result<u32, NikonHeError> {
        if n == 0 {
            return Ok(0);
        }
        if self.bit_pos + n > self.bit_len {
            return Err(NikonHeError::Entropy("bitstream underrun"));
        }
        let mut acc = 0u32;
        let mut rem = n;
        while rem > 0 {
            let byte_idx = self.bit_pos >> 3;
            let bit_off = self.bit_pos & 7;
            let avail = 8 - bit_off;
            let take = rem.min(avail);
            let mask = ((1u16 << take) - 1) as u8;
            let bits = (self.data[byte_idx] >> (avail - take)) & mask;
            acc = (acc << take) | (bits as u32);
            self.bit_pos += take;
            rem -= take;
        }
        Ok(acc)
    }

    #[inline]
    fn read_unary(&mut self) -> Result<u32, NikonHeError> {
        let mut count = 0u32;
        loop {
            let b = self.read_bit()?;
            if b == 0 {
                return Ok(count);
            }
            count += 1;
            if count > 64 {
                return Err(NikonHeError::Entropy("unary run exceeded 64"));
            }
        }
    }

    #[inline]
    fn skip_bits(&mut self, n: usize) -> Result<(), NikonHeError> {
        if self.bit_pos + n > self.bit_len {
            return Err(NikonHeError::Entropy("sign skip underrun"));
        }
        self.bit_pos += n;
        Ok(())
    }

    #[inline]
    fn align_byte(&mut self) {
        self.bit_pos = (self.bit_pos + 7) & !7;
    }

    #[inline]
    fn byte_pos(&self) -> usize {
        self.bit_pos >> 3
    }
}

// ---------------------------------------------------------------------------
// 4. Slice Entropy Decoding (Parallel across slices via Rayon)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn decode_slice_entropy(
    slice: &SliceSpan<'_>,
    hdr: &CodestreamHeader,
    bands: &[BandGeom],
    packets: &[PacketSpec],
    plane_w: usize,
    c0_out: &mut [i32],
    c1_out: &mut [i32],
    c2_out: &mut [i32],
    c3_out: &mut [i32],
) -> Result<(), NikonHeError> {
    let num_bands = bands.len();
    let ph_len = 5 + (2 * num_bands).div_ceil(8);
    let max_groups = bands.iter().map(|b| b.gcli_groups).max().unwrap_or(0);
    let max_sig_groups = bands.iter().map(|b| b.sig_groups).max().unwrap_or(0);

    // Per-slice vertical prediction state (resets cleanly at every slice boundary)
    let mut prev_gcli: Vec<Vec<u8>> = bands.iter().map(|b| vec![0u8; b.gcli_groups]).collect();
    let mut prev_gtli: Vec<u8> = vec![0u8; num_bands];
    let mut has_prev: Vec<bool> = vec![false; num_bands];

    // Reusable scratch buffers (zero heap churn inside inner precinct loop)
    let mut modes = vec![0u8; num_bands];
    let mut gtlis = vec![0u8; num_bands];
    let mut sig_buf: Vec<Vec<u8>> = vec![Vec::with_capacity(max_sig_groups); 8];
    let mut gcli_buf: Vec<Vec<u8>> = vec![Vec::with_capacity(max_groups); 8];
    let mut mag_buf: Vec<Vec<u32>> = vec![Vec::with_capacity(plane_w); 8];
    let mut disc_nz = [0usize; 8];

    for (p_local, prc) in slice.precincts.iter().enumerate() {
        let q = prc[3];
        let r = prc[4];

        // Extract 2-bit coding modes D[p, b] in component-major band order
        let mut mr = BitReader::new(&prc[5..ph_len]);
        for b in 0..num_bands {
            modes[b] = mr.read_bits(2)? as u8;
            let pump = if bands[b].priority < r { 1u8 } else { 0u8 };
            let sub = bands[b].gain.saturating_add(pump);
            gtlis[b] = if q < sub { 0 } else { (q - sub).min(15) };
        }

        let mut pos = ph_len;

        for pkt in packets {
            if pos + 7 > prc.len() {
                return Err(NikonHeError::Entropy("truncated 7-byte packet header"));
            }
            let h0 = prc[pos] as u64;
            let h1 = prc[pos + 1] as u64;
            let h2 = prc[pos + 2] as u64;
            let h3 = prc[pos + 3] as u64;
            let h4 = prc[pos + 4] as u64;
            let h5 = prc[pos + 5] as u64;
            let h6 = prc[pos + 6] as u64;
            let hdr56 = (h0 << 48) | (h1 << 40) | (h2 << 32) | (h3 << 24) | (h4 << 16) | (h5 << 8) | h6;
            pos += 7;

            let dr = ((hdr56 >> 55) & 1) as u8;
            let ldat = ((hdr56 >> 35) & 0xFFFFF) as usize;
            let lcnt = ((hdr56 >> 15) & 0xFFFFF) as usize;
            let lsgn = (hdr56 & 0x7FFF) as usize;

            let n_pb = pkt.bands.len();

            // 1. Significance sub-packet (only when dr == 0)
            if dr == 0 {
                let mut sr = BitReader::new(&prc[pos..]);
                let mut any_sig = false;
                for (bi, bref) in pkt.bands.iter().enumerate() {
                    let b = bref.band_idx;
                    sig_buf[bi].clear();
                    if (modes[b] & 2) != 0 {
                        any_sig = true;
                        let n_sg = bands[b].sig_groups;
                        sig_buf[bi].reserve(n_sg);
                        for _ in 0..n_sg {
                            sig_buf[bi].push(sr.read_bit()? as u8);
                        }
                    }
                }
                if any_sig {
                    sr.align_byte();
                    pos += sr.byte_pos();
                }
            } else {
                for bi in 0..n_pb {
                    sig_buf[bi].clear();
                }
            }

            if pos + lcnt + ldat + lsgn > prc.len() {
                return Err(NikonHeError::Entropy("packet sub-packets exceed precinct size"));
            }
            let gcli_slice = &prc[pos..pos + lcnt];
            pos += lcnt;
            let data_slice = &prc[pos..pos + ldat];
            pos += ldat;
            let sign_slice = &prc[pos..pos + lsgn];
            pos += lsgn;

            // 2. GCLI sub-packet
            let mut gr = BitReader::new(gcli_slice);
            for (bi, bref) in pkt.bands.iter().enumerate() {
                let b = bref.band_idx;
                let bg = &bands[b];
                let gtli = gtlis[b] as i32;
                let n_g = bg.gcli_groups;
                gcli_buf[bi].clear();
                gcli_buf[bi].reserve(n_g);

                if dr == 1 {
                    for _ in 0..n_g {
                        let v = gr.read_bits(hdr.br as usize)? as u8;
                        if v > hdr.bw {
                            return Err(NikonHeError::Entropy("raw GCLI exceeds Bw"));
                        }
                        gcli_buf[bi].push(v);
                    }
                } else {
                    let has_sig = (modes[b] & 2) != 0;
                    let use_vpred = (modes[b] & 1) != 0 && has_prev[b];
                    let gtli_top = if use_vpred { prev_gtli[b] as i32 } else { gtli };
                    let t_val = gtli_top.max(gtli);

                    for gi in 0..n_g {
                        let insig = has_sig && sig_buf[bi][gi / hdr.ss] != 0;
                        let gcli_val = if !use_vpred {
                            if insig {
                                gtli
                            } else {
                                gtli + gr.read_unary()? as i32
                            }
                        } else {
                            let m_top = (prev_gcli[b][gi] as i32).max(t_val);
                            if !insig {
                                let x = gr.read_unary()? as i32;
                                let thr = (m_top - gtli).max(0);
                                let delta = if x > 2 * thr {
                                    x - thr
                                } else if (x & 1) != 0 {
                                    -((x + 1) >> 1)
                                } else {
                                    x >> 1
                                };
                                m_top + delta
                            } else if hdr.rm == 1 {
                                gtli
                            } else {
                                m_top
                            }
                        };
                        if gcli_val < 0 || gcli_val > hdr.bw as i32 {
                            return Err(NikonHeError::Entropy("decoded GCLI out of range"));
                        }
                        gcli_buf[bi].push(gcli_val as u8);
                    }
                }

                // Update vertical reference line for next line/precinct in this slice
                prev_gcli[b].copy_from_slice(&gcli_buf[bi]);
                prev_gtli[b] = gtlis[b];
                has_prev[b] = true;
            }

            // 3. Data sub-packet
            let mut dr_bits = BitReader::new(data_slice);
            for (bi, bref) in pkt.bands.iter().enumerate() {
                let b = bref.band_idx;
                let bg = &bands[b];
                let gtli = gtlis[b];
                let w = bg.width;
                mag_buf[bi].clear();
                mag_buf[bi].resize(w, 0u32);
                let mut discarded = 0usize;

                for gi in 0..bg.gcli_groups {
                    let gcli = gcli_buf[bi][gi];
                    if gcli <= gtli {
                        continue;
                    }
                    let n_planes = (gcli - gtli) as usize;
                    if n_planes > 15 {
                        return Err(NikonHeError::Entropy("bit-plane count exceeds 15"));
                    }
                    let mut m0 = 0u32;
                    let mut m1 = 0u32;
                    let mut m2 = 0u32;
                    let mut m3 = 0u32;
                    for _ in 0..n_planes {
                        let nib = dr_bits.read_bits(4)?;
                        m0 = (m0 << 1) | ((nib >> 3) & 1);
                        m1 = (m1 << 1) | ((nib >> 2) & 1);
                        m2 = (m2 << 1) | ((nib >> 1) & 1);
                        m3 = (m3 << 1) | (nib & 1);
                    }
                    let base_x = gi * 4;
                    let mags = [m0, m1, m2, m3];
                    for k in 0..4 {
                        let x = base_x + k;
                        let mv = mags[k];
                        if x < w {
                            mag_buf[bi][x] = mv << gtli;
                        } else if mv != 0 {
                            discarded += 1;
                        }
                    }
                }
                disc_nz[bi] = discarded;
            }

            // 4. Sign sub-packet + dequantization + Fq shift placement
            let mut sgn = BitReader::new(sign_slice);
            let plane_slice: &mut [i32] = match pkt.comp {
                0 => c0_out,
                1 => c1_out,
                2 => c2_out,
                _ => c3_out,
            };

            for (bi, bref) in pkt.bands.iter().enumerate() {
                let b = bref.band_idx;
                let bg = &bands[b];
                let gtli = gtlis[b];
                let row_y = p_local * 2 + bref.row_in_precinct;
                let dst = &mut plane_slice[row_y * plane_w + bg.x_offset..row_y * plane_w + bg.x_offset + bg.width];
                let mags = &mag_buf[bi];
                let gclis = &gcli_buf[bi];

                for x in 0..bg.width {
                    let mut v = mags[x];
                    if v == 0 {
                        dst[x] = 0;
                        continue;
                    }
                    let is_neg = sgn.read_bit()? != 0;
                    if gtli > 0 {
                        if hdr.qpih == 1 {
                            // Uniform dequantization
                            let gcli = gclis[x >> 2];
                            let s = (gcli - gtli + 1) as u32;
                            let mut acc = 0u32;
                            let mut cur = v;
                            while cur > 0 {
                                acc = acc.wrapping_add(cur);
                                cur >>= s;
                            }
                            v = acc;
                        } else {
                            // Deadzone midpoint
                            v |= 1u32 << (gtli - 1);
                        }
                    }
                    let shifted = (v as i32).wrapping_shl(hdr.fq as u32);
                    dst[x] = if is_neg { shifted.wrapping_neg() } else { shifted };
                }
                if disc_nz[bi] > 0 {
                    sgn.skip_bits(disc_nz[bi])?;
                }
            }
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// 5. Inverse 2D Reversible LeGall 5/3 Wavelet Synthesis
// ---------------------------------------------------------------------------

#[inline]
fn inv_dwt_53_1d(low: &[i32], high: &[i32], out: &mut [i32]) {
    let n = out.len();
    let n_low = low.len();
    let n_high = high.len();
    debug_assert_eq!(n_low + n_high, n);
    if n_high == 0 {
        out.copy_from_slice(low);
        return;
    }

    // Even samples
    for k in 0..n_low {
        let h_prev = if k == 0 { high[0] } else { high[k - 1] };
        let h_curr = if k < n_high { high[k] } else { high[n_high - 1] };
        let u = h_prev.wrapping_add(h_curr).wrapping_add(2) >> 2;
        out[2 * k] = low[k].wrapping_sub(u);
    }
    // Odd samples
    for k in 0..n_high {
        let e_l = out[2 * k];
        let e_r = if 2 * k + 2 < n { out[2 * k + 2] } else { e_l };
        let p = e_l.wrapping_add(e_r) >> 1;
        out[2 * k + 1] = high[k].wrapping_add(p);
    }
}

fn inverse_dwt_plane(plane: &mut [i32], w: usize, h: usize, nlx: u8, nly: u8) {
    if nly == 0 {
        return;
    }
    let nlx = nlx as usize;

    // Precompute horizontal cascade sizes from coarsest to finest
    let mut stage_widths = [0usize; 9];
    let mut cur = w;
    for lvl in (0..=nlx).rev() {
        stage_widths[lvl] = cur;
        cur -= cur / 2;
    }

    // 1. Horizontal synthesis (parallel across all rows)
    plane.par_chunks_exact_mut(w).enumerate().for_each(|(y, row)| {
        let mut scratch = vec![0i32; w];
        if (y & 1) == 0 {
            // Even row: cascade nlx levels [L_nlx | H_nlx | ... | H_1]
            let mut cur_low_len = stage_widths[0];
            for lvl in 1..=nlx {
                let target_len = stage_widths[lvl];
                let high_len = target_len - cur_low_len;
                let (low, rest) = row.split_at(cur_low_len);
                let high = &rest[..high_len];
                inv_dwt_53_1d(low, high, &mut scratch[..target_len]);
                row[..target_len].copy_from_slice(&scratch[..target_len]);
                cur_low_len = target_len;
            }
        } else {
            // Odd row: 1 horizontal level [LH1 | HH1]
            let hh_w = w / 2;
            let lh_w = w - hh_w;
            let (low, high) = row.split_at(lh_w);
            inv_dwt_53_1d(low, high, &mut scratch[..w]);
            row.copy_from_slice(&scratch[..w]);
        }
    });

    // 2. Vertical synthesis (1 level across entire frame height; no slice reset!)
    let precinct_rows = h / 2;
    // Pass 1: update even rows 2p using unchanged odd rows (2p - 1, 2p + 1)
    let odd_snapshot: Vec<i32> = (0..precinct_rows)
        .flat_map(|p| plane[(2 * p + 1) * w..(2 * p + 2) * w].iter().copied())
        .collect();

    plane.par_chunks_exact_mut(w * 2).enumerate().for_each(|(p, pair_rows)| {
        let even_row = &mut pair_rows[..w];
        let h_prev = &odd_snapshot[p.saturating_sub(1) * w..(p.saturating_sub(1) + 1) * w];
        let h_curr = &odd_snapshot[p * w..(p + 1) * w];
        for x in 0..w {
            let u = h_prev[x].wrapping_add(h_curr[x]).wrapping_add(2) >> 2;
            even_row[x] = even_row[x].wrapping_sub(u);
        }
    });

    // Pass 2: update odd rows 2p + 1 using finalized even rows (2p, 2p + 2)
    let even_snapshot: Vec<i32> = (0..precinct_rows)
        .flat_map(|p| plane[(2 * p) * w..(2 * p + 1) * w].iter().copied())
        .collect();

    plane.par_chunks_exact_mut(w * 2).enumerate().for_each(|(p, pair_rows)| {
        let odd_row = &mut pair_rows[w..2 * w];
        let e_top = &even_snapshot[p * w..(p + 1) * w];
        let next_p = (p + 1).min(precinct_rows - 1);
        let e_bot = &even_snapshot[next_p * w..(next_p + 1) * w];
        for x in 0..w {
            let pred = e_top[x].wrapping_add(e_bot[x]) >> 1;
            odd_row[x] = odd_row[x].wrapping_add(pred);
        }
    });
}

// ---------------------------------------------------------------------------
// 6. Inverse Star-Tetrix Multi-Component Lifting Transform
// ---------------------------------------------------------------------------

fn inverse_star_tetrix(
    y_plane: &mut [i32],
    r_plane: &mut [i32],
    d_plane: &mut [i32],
    b_plane: &mut [i32],
    w: usize,
    h: usize,
) {
    // Step 1: Y[y][x] -= (D[y-1][x] + D[y-1][x+1] + D[y][x] + D[y][x+1]) >> 3
    y_plane.par_chunks_exact_mut(w).enumerate().for_each(|(y, y_row)| {
        let ym1 = y.saturating_sub(1);
        let d_top = &d_plane[ym1 * w..(ym1 + 1) * w];
        let d_cur = &d_plane[y * w..(y + 1) * w];
        for x in 0..w {
            let xp1 = (x + 1).min(w - 1);
            let sum = d_top[x]
                .wrapping_add(d_top[xp1])
                .wrapping_add(d_cur[x])
                .wrapping_add(d_cur[xp1]);
            y_row[x] = y_row[x].wrapping_sub(sum >> 3);
        }
    });

    // Step 2: D[y][x] += (Y[y][x-1] + Y[y][x] + Y[y+1][x-1] + Y[y+1][x]) >> 2
    d_plane.par_chunks_exact_mut(w).enumerate().for_each(|(y, d_row)| {
        let yp1 = (y + 1).min(h - 1);
        let y_cur = &y_plane[y * w..(y + 1) * w];
        let y_bot = &y_plane[yp1 * w..(yp1 + 1) * w];
        for x in 0..w {
            let xm1 = x.saturating_sub(1);
            let sum = y_cur[xm1]
                .wrapping_add(y_cur[x])
                .wrapping_add(y_bot[xm1])
                .wrapping_add(y_bot[x]);
            d_row[x] = d_row[x].wrapping_add(sum >> 2);
        }
    });

    // Step 3a: Y[y][x] -= (R[y][x] + R[y][x+1] + B[y-1][x] + B[y][x]) >> 3
    y_plane.par_chunks_exact_mut(w).enumerate().for_each(|(y, y_row)| {
        let ym1 = y.saturating_sub(1);
        let r_cur = &r_plane[y * w..(y + 1) * w];
        let b_top = &b_plane[ym1 * w..(ym1 + 1) * w];
        let b_cur = &b_plane[y * w..(y + 1) * w];
        for x in 0..w {
            let xp1 = (x + 1).min(w - 1);
            let sum = r_cur[x]
                .wrapping_add(r_cur[xp1])
                .wrapping_add(b_top[x])
                .wrapping_add(b_cur[x]);
            y_row[x] = y_row[x].wrapping_sub(sum >> 3);
        }
    });

    // Step 3b: D[y][x] -= (B[y][x-1] + B[y][x] + R[y][x] + R[y+1][x]) >> 3
    d_plane.par_chunks_exact_mut(w).enumerate().for_each(|(y, d_row)| {
        let yp1 = (y + 1).min(h - 1);
        let b_cur = &b_plane[y * w..(y + 1) * w];
        let r_cur = &r_plane[y * w..(y + 1) * w];
        let r_bot = &r_plane[yp1 * w..(yp1 + 1) * w];
        for x in 0..w {
            let xm1 = x.saturating_sub(1);
            let sum = b_cur[xm1]
                .wrapping_add(b_cur[x])
                .wrapping_add(r_cur[x])
                .wrapping_add(r_bot[x]);
            d_row[x] = d_row[x].wrapping_sub(sum >> 3);
        }
    });

    // Step 4a: R[y][x] += (Y[y][x-1] + Y[y][x] + D[y-1][x] + D[y][x]) >> 2
    r_plane.par_chunks_exact_mut(w).enumerate().for_each(|(y, r_row)| {
        let ym1 = y.saturating_sub(1);
        let y_cur = &y_plane[y * w..(y + 1) * w];
        let d_top = &d_plane[ym1 * w..(ym1 + 1) * w];
        let d_cur = &d_plane[y * w..(y + 1) * w];
        for x in 0..w {
            let xm1 = x.saturating_sub(1);
            let sum = y_cur[xm1]
                .wrapping_add(y_cur[x])
                .wrapping_add(d_top[x])
                .wrapping_add(d_cur[x]);
            r_row[x] = r_row[x].wrapping_add(sum >> 2);
        }
    });

    // Step 4b: B[y][x] += (D[y][x] + D[y][x+1] + Y[y][x] + Y[y+1][x]) >> 2
    b_plane.par_chunks_exact_mut(w).enumerate().for_each(|(y, b_row)| {
        let yp1 = (y + 1).min(h - 1);
        let d_cur = &d_plane[y * w..(y + 1) * w];
        let y_cur = &y_plane[y * w..(y + 1) * w];
        let y_bot = &y_plane[yp1 * w..(yp1 + 1) * w];
        for x in 0..w {
            let xp1 = (x + 1).min(w - 1);
            let sum = d_cur[x]
                .wrapping_add(d_cur[xp1])
                .wrapping_add(y_cur[x])
                .wrapping_add(y_bot[x]);
            b_row[x] = b_row[x].wrapping_add(sum >> 2);
        }
    });
}

// ---------------------------------------------------------------------------
// 7. Quadratic 14-bit Transfer Curve LUT & RGGB Mosaic Assembly
// ---------------------------------------------------------------------------

#[inline]
fn eval_transfer_curve(v: i32, b: i64, a: i64, c: i64) -> u16 {
    let i = ((v as i64) + 32768).clamp(0, 65535);
    let d = i - c;
    let q = if d < 0 {
        -(d * d)
    } else {
        let scaled = (d * a + 32768) >> 16;
        scaled * scaled
    };
    (b + ((q + 163_840) >> 18)).clamp(0, 16383) as u16
}

fn build_transfer_lut(b: i64, a: i64, c: i64) -> Vec<u16> {
    let mut lut = vec![0u16; 65536];
    for i in 0..65536i32 {
        lut[i as usize] = eval_transfer_curve(i - 32768, b, a, c);
    }
    lut
}

// ---------------------------------------------------------------------------
// 8. Public Entrypoint & Nikon Z-Series Color Matrix Lookup
// ---------------------------------------------------------------------------

/// Decode a Nikon High Efficiency (`HE` / `HE*`) `.NEF` byte buffer directly into 14-bit RGGB
/// sensor pixels without any intermediate DNG conversion.
pub fn decode_nikon_he_nef(data: &[u8]) -> Result<NikonHeRaw, NikonHeError> {
    let meta = parse_nef_container(data)?;
    let hdr = parse_codestream_header(meta.codestream)?;
    let (bands, packets) = build_bands_and_packets(&hdr)?;
    let slices = frame_slices(meta.codestream, &hdr, bands.len())?;

    let plane_w = hdr.wf / 2;
    let plane_h = hdr.hf / 2;
    let plane_len = plane_w * plane_h;
    let slice_elems = hdr.hsl * 2 * plane_w;

    let mut c0 = vec![0i32; plane_len];
    let mut c1 = vec![0i32; plane_len];
    let mut c2 = vec![0i32; plane_len];
    let mut c3 = vec![0i32; plane_len];

    // Parallel entropy decoding across all independent slices
    c0.par_chunks_mut(slice_elems)
        .zip(c1.par_chunks_mut(slice_elems))
        .zip(c2.par_chunks_mut(slice_elems))
        .zip(c3.par_chunks_mut(slice_elems))
        .zip(slices.par_iter())
        .try_for_each(|((((s0, s1), s2), s3), sl)| {
            decode_slice_entropy(sl, &hdr, &bands, &packets, plane_w, s0, s1, s2, s3)
        })?;

    // Inverse 2D 5/3 wavelet synthesis on decomposed components (0, 1, 3)
    let comps = hdr.comps;
    rayon::scope(|s| {
        s.spawn(|_| inverse_dwt_plane(&mut c0, plane_w, plane_h, comps[0].nlx, comps[0].nly));
        s.spawn(|_| inverse_dwt_plane(&mut c1, plane_w, plane_h, comps[1].nlx, comps[1].nly));
        s.spawn(|_| inverse_dwt_plane(&mut c2, plane_w, plane_h, comps[2].nlx, comps[2].nly));
        s.spawn(|_| inverse_dwt_plane(&mut c3, plane_w, plane_h, comps[3].nlx, comps[3].nly));
    });

    // Inverse Star-Tetrix multi-component lifting transform
    inverse_star_tetrix(&mut c0, &mut c1, &mut c2, &mut c3, plane_w, plane_h);

    // 14-bit transfer curve LUT + parallel RGGB mosaic assembly
    let lut = build_transfer_lut(hdr.curve_b, hdr.curve_a, hdr.curve_c);
    let wf = hdr.wf;
    let hf = hdr.hf;
    let mut mosaic = vec![0u16; wf * hf];

    mosaic.par_chunks_exact_mut(wf * 2).enumerate().for_each(|(y, pair_rows)| {
        let (row0, row1) = pair_rows.split_at_mut(wf);
        let y_row = &c0[y * plane_w..(y + 1) * plane_w];
        let r_row = &c1[y * plane_w..(y + 1) * plane_w];
        let d_row = &c2[y * plane_w..(y + 1) * plane_w];
        let b_row = &c3[y * plane_w..(y + 1) * plane_w];
        for x in 0..plane_w {
            let x2 = x * 2;
            row0[x2] = lut[(r_row[x].wrapping_add(32768)).clamp(0, 65535) as usize];
            row0[x2 + 1] = lut[(y_row[x].wrapping_add(32768)).clamp(0, 65535) as usize];
            row1[x2] = lut[(d_row[x].wrapping_add(32768)).clamp(0, 65535) as usize];
            row1[x2 + 1] = lut[(b_row[x].wrapping_add(32768)).clamp(0, 65535) as usize];
        }
    });

    let black_levels = meta
        .black_levels
        .unwrap_or([hdr.curve_b as f32; 4]);
    let wb_coeffs = meta.wb_coeffs.unwrap_or([1.8, 1.0, 1.4]);
    let (crop_x, crop_y, crop_w, crop_h) = meta.crop.unwrap_or((0, 0, wf, hf));

    // White level: Nikon 14-bit EXPEED-7 bodies saturate cleanly around 15892..16383
    let white_level = nikon_he_white_level(&meta.model);

    Ok(NikonHeRaw {
        make: meta.make,
        model: meta.model,
        raw_w: wf,
        raw_h: hf,
        crop_x,
        crop_y,
        crop_w,
        crop_h,
        bits_per_sample: meta.bits_per_sample.max(14),
        cfa_pattern: meta.cfa_pattern,
        black_levels,
        white_level,
        wb_coeffs,
        orientation: meta.orientation,
        pixels: mosaic,
    })
}

/// D65 CIE XYZ -> Camera RGB 3x3 matrix for Nikon EXPEED-7 HE/HE*-capable bodies.
pub fn nikon_he_xyz_to_cam_d65(model: &str) -> [f32; 9] {
    let m = model.to_ascii_uppercase();
    if m.contains("Z 9") || m.contains("Z9") || m.contains("Z 8") || m.contains("Z8") {
        // Nikon Z9 / Z8 45.7MP Stacked BSI CMOS (D65)
        [
            0.8589, -0.2738, -0.0566,
            -0.4648, 1.2512, 0.2392,
            -0.0894, 0.1656, 0.6805,
        ]
    } else if m.contains("Z6_3") || m.contains("Z 6_3") || m.contains("Z6 III") {
        // Nikon Z6 III 24.5MP Partially-Stacked BSI CMOS (D65)
        [
            0.8210, -0.2534, -0.0575,
            -0.4832, 1.2683, 0.2396,
            -0.0972, 0.1816, 0.6654,
        ]
    } else if m.contains("Z50_2") || m.contains("Z50 II") {
        // Nikon Z50 II 20.9MP DX CMOS (D65)
        [
            0.8611, -0.2648, -0.0722,
            -0.4519, 1.2421, 0.2356,
            -0.0853, 0.1726, 0.6598,
        ]
    } else {
        // Nikon Z5 II (Z5_2) / Zf / Z6 II 24.5MP BSI CMOS (D65)
        [
            0.8404, -0.2647, -0.0609,
            -0.4783, 1.2671, 0.2353,
            -0.0931, 0.1774, 0.6742,
        ]
    }
}

fn nikon_he_white_level(model: &str) -> f32 {
    let m = model.to_ascii_uppercase();
    if m.contains("Z 9") || m.contains("Z9") || m.contains("Z 8") || m.contains("Z8") {
        15892.0
    } else if m.contains("Z6_3")
        || m.contains("Z 6_3")
        || m.contains("Z6 III")
        || m.contains("Z5_2")
        || m.contains("Z 5_2")
        || m.contains("Z5 II")
        || m.contains("Z50_2")
        || m.contains("Z 50_2")
        || m.contains("Z50 II")
        || m.contains("Z F")
        || m.contains("ZF")
    {
        15892.0
    } else {
        16383.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_curve_matches_reference_vectors() {
        let lut = build_transfer_lut(1008, 84429, 16255);
        let cases: &[(i32, u16)] = &[
            (-32768, 0),
            (-20000, 962),
            (-16513, 1008),
            (-16000, 1010),
            (-10000, 1277),
            (0, 2734),
            (10000, 5458),
            (20000, 9449),
            (26000, 12451),
            (30000, 14705),
            (32767, 16383),
        ];
        for &(v, expected) in cases {
            let got = lut[(v + 32768) as usize];
            assert_eq!(got, expected, "mismatch at v={v}: got {got}, expected {expected}");
        }
    }

    #[test]
    fn star_tetrix_flat_field_invariant() {
        let (w, h) = (16, 12);
        let mut y = vec![12345i32; w * h];
        let mut r = vec![0i32; w * h];
        let mut d = vec![0i32; w * h];
        let mut b = vec![0i32; w * h];
        inverse_star_tetrix(&mut y, &mut r, &mut d, &mut b, w, h);
        assert!(y.iter().all(|&v| v == 12345));
        assert!(r.iter().all(|&v| v == 12345));
        assert!(d.iter().all(|&v| v == 12345));
        assert!(b.iter().all(|&v| v == 12345));
    }

    #[test]
    fn verify_real_nikon_he_nef_if_provided() {
        let Ok(nef_path_str) = std::env::var("JOJIU_TEST_NIKON_HE_NEF") else {
            return;
        };
        let nef_path = std::path::Path::new(&nef_path_str);
        let bytes = std::fs::read(nef_path).expect("failed to read test NEF");
        let t0 = std::time::Instant::now();
        let raw = decode_nikon_he_nef(&bytes).expect("decode_nikon_he_nef failed");
        let dt_raw = t0.elapsed();

        let mut min_v = u16::MAX;
        let mut max_v = 0u16;
        let mut sum = 0u64;
        for &p in &raw.pixels {
            if p < min_v { min_v = p; }
            if p > max_v { max_v = p; }
            sum += p as u64;
        }
        let mean = sum as f64 / raw.pixels.len() as f64;
        let corrupted = crate::raw_dec::detect_corrupted_raw_plane_u16(&raw.pixels, raw.raw_w, raw.raw_h);
        println!(
            "DECODED {} {} | raw={}x{} crop=({},{} {}x{}) bits={} bl={:?} wl={} wb={:?} orient={} | min={} max={} mean={:.1} corrupted={} | time={:.1}ms",
            raw.make, raw.model, raw.raw_w, raw.raw_h,
            raw.crop_x, raw.crop_y, raw.crop_w, raw.crop_h,
            raw.bits_per_sample, raw.black_levels, raw.white_level, raw.wb_coeffs, raw.orientation,
            min_v, max_v, mean, corrupted, dt_raw.as_secs_f64() * 1000.0
        );
        assert!(!corrupted, "decoded 14-bit Bayer plane flagged as corrupted!");
        assert!(max_v > 2000 && max_v <= 16383, "unexpected 14-bit range: max={max_v}");

        // Also test full GPU-transfer extraction and CPU 16-bit demosaic end-to-end
        let t1 = std::time::Instant::now();
        let gpu_xfer = crate::raw_dec::extract_raw_sensor_for_gpu(nef_path, &bytes, false)
            .expect("extract_raw_sensor_for_gpu returned None");
        let dt_gpu = t1.elapsed();
        println!(
            "GPU_XFER out={}x{} bits={} nav={}x{} time={:.1}ms",
            gpu_xfer.out_w, gpu_xfer.out_h, gpu_xfer.sensor_bits,
            gpu_xfer.nav_rgba.0, gpu_xfer.nav_rgba.1, dt_gpu.as_secs_f64() * 1000.0
        );
        assert_eq!(gpu_xfer.sensor_bits, 14);
        assert!(gpu_xfer.pixels_u16.is_some());

        if let Ok(out_png) = std::env::var("JOJIU_TEST_NIKON_HE_OUT_PNG") {
            let (nw, nh, rgba) = gpu_xfer.nav_rgba;
            let img = image::RgbaImage::from_raw(nw, nh, rgba).expect("nav_rgba size mismatch");
            img.save(&out_png).expect("failed to save verification PNG");
            println!("SAVED verification preview to {out_png}");
        }
    }
}
