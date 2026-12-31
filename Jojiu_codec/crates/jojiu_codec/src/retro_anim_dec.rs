// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Pure-Rust Zero-Dependency Multi-Frame Animation & Panorama Project Decoders:
//! - Autodesk Animator / Animator Pro FLIC (`.fli` / `.flc`)
//! - Multiple-image Network Graphics (`.mng`, including PNG frames + JNG JPEG frames + global PLTE!)
//! - Amiga IFF ILBM / ANIM (`.anim` — planar ByteRun1 + ANIM Opt 3 & Opt 5 delta decompression!)
//! - Kolor Autopano (`.pano`) & krpano (`.xml`) native Panorama Project Preview Cards.

use crate::anim_dec::{AnimFrame, AnimatedSequence};
use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer,
};
use std::path::Path;

// =========================================================================
// 1. Autodesk FLIC (.fli / .flc) Pure-Rust Multi-Frame Decoder
// =========================================================================

pub fn is_flic_bytes(data: &[u8]) -> bool {
    if data.len() < 128 {
        return false;
    }
    let magic = u16::from_le_bytes([data[4], data[5]]);
    magic == 0xAF11 || magic == 0xAF12
}

pub fn decode_flic_sequence(
    data: &[u8],
    max_frames: usize,
    max_bytes: usize,
) -> CodecResult<AnimatedSequence> {
    if !is_flic_bytes(data) {
        return Err(CodecError::DecodeFailed("非有效 FLI/FLC 文件头".into()));
    }
    let magic = u16::from_le_bytes([data[4], data[5]]);
    let frame_count = u16::from_le_bytes([data[6], data[7]]) as usize;
    let width = u16::from_le_bytes([data[8], data[9]]) as usize;
    let height = u16::from_le_bytes([data[10], data[11]]) as usize;
    if width == 0 || height == 0 || width > 4096 || height > 4096 {
        return Err(CodecError::DecodeFailed("FLI/FLC 尺寸超出安全范围".into()));
    }
    let speed = u32::from_le_bytes([data[16], data[17], data[18], data[19]]);
    let delay_ms = if magic == 0xAF11 {
        // FLI speed is in 1/70th second jiffies
        ((speed.max(1) as f64) * (1000.0 / 70.0)).round() as u32
    } else {
        // FLC speed is directly in milliseconds
        speed.max(16)
    }
    .clamp(16, 2000);

    let mut pos = 128usize;
    if magic == 0xAF12 {
        let oframe1 = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        if oframe1 >= 128 && oframe1 < data.len() {
            pos = oframe1;
        }
    }

    let mut palette = [[0u8; 3]; 256];
    for i in 0..256 {
        palette[i] = [i as u8, i as u8, i as u8];
    }
    let mut canvas = vec![0u8; width * height];
    let mut frames = Vec::new();
    let mut total_bytes = 0usize;

    let target_frames = frame_count.max(1).min(max_frames);
    while pos + 16 <= data.len() && frames.len() < target_frames {
        let chunk_sz = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let chunk_type = u16::from_le_bytes([data[pos + 4], data[pos + 5]]);
        if chunk_sz < 6 || pos + chunk_sz > data.len() {
            break;
        }
        if chunk_type == 0xF1FA {
            let sub_chunks = u16::from_le_bytes([data[pos + 6], data[pos + 7]]) as usize;
            let mut sp = pos + 16;
            let end_frame = pos + chunk_sz;
            for _ in 0..sub_chunks {
                if sp + 6 > end_frame {
                    break;
                }
                let ssz = u32::from_le_bytes([data[sp], data[sp + 1], data[sp + 2], data[sp + 3]]) as usize;
                let stype = u16::from_le_bytes([data[sp + 4], data[sp + 5]]);
                if ssz < 6 || sp + ssz > end_frame {
                    break;
                }
                let payload = &data[sp + 6..sp + ssz];
                apply_flic_subchunk(stype, payload, width, height, &mut palette, &mut canvas);
                sp += ssz;
            }
            let mut rgba = vec![255u8; width * height * 4];
            for (i, &ci) in canvas.iter().enumerate() {
                let rgb = palette[ci as usize];
                let di = i * 4;
                rgba[di] = rgb[0];
                rgba[di + 1] = rgb[1];
                rgba[di + 2] = rgb[2];
            }
            total_bytes = total_bytes.saturating_add(rgba.len());
            frames.push(AnimFrame {
                width: width as u32,
                height: height as u32,
                rgba,
                delay_ms,
            });
            if total_bytes >= max_bytes {
                break;
            }
        }
        pos += chunk_sz;
    }

    if frames.is_empty() {
        return Err(CodecError::DecodeFailed("FLI/FLC 未包含有效图像帧".into()));
    }
    Ok(AnimatedSequence {
        frames,
        is_multipage: false,
        label: if magic == 0xAF11 { "FLI 动图".into() } else { "FLC 动图".into() },
    })
}

fn apply_flic_subchunk(
    stype: u16,
    p: &[u8],
    w: usize,
    h: usize,
    pal: &mut [[u8; 3]; 256],
    canvas: &mut [u8],
) {
    match stype {
        // FLI_COLOR256 (4) & FLI_COLOR (11)
        4 | 11 => {
            if p.len() < 2 {
                return;
            }
            let packets = u16::from_le_bytes([p[0], p[1]]) as usize;
            let mut off = 2usize;
            let mut ci = 0usize;
            let scale6 = stype == 11;
            for _ in 0..packets {
                if off + 2 > p.len() {
                    break;
                }
                ci = (ci + p[off] as usize) & 0xFF;
                let mut count = p[off + 1] as usize;
                if count == 0 {
                    count = 256;
                }
                off += 2;
                for _ in 0..count {
                    if off + 3 > p.len() {
                        return;
                    }
                    let (mut r, mut g, mut b) = (p[off], p[off + 1], p[off + 2]);
                    if scale6 {
                        r = (r << 2) | (r >> 4);
                        g = (g << 2) | (g >> 4);
                        b = (b << 2) | (b >> 4);
                    }
                    pal[ci & 0xFF] = [r, g, b];
                    ci += 1;
                    off += 3;
                }
            }
        }
        // FLI_BLACK (13)
        13 => canvas.fill(0),
        // FLI_COPY (16)
        16 => {
            let n = canvas.len().min(p.len());
            canvas[..n].copy_from_slice(&p[..n]);
        }
        // FLI_BRUN (15) — Byte Run Length compression
        15 => {
            let mut off = 0usize;
            for y in 0..h {
                if off >= p.len() {
                    break;
                }
                let _pkt_cnt = p[off];
                off += 1;
                let mut x = 0usize;
                let row = y * w;
                while x < w && off < p.len() {
                    let count = p[off] as i8;
                    off += 1;
                    if count > 0 {
                        if off >= p.len() {
                            break;
                        }
                        let val = p[off];
                        off += 1;
                        let n = (count as usize).min(w - x);
                        canvas[row + x..row + x + n].fill(val);
                        x += n;
                    } else if count < 0 {
                        let n = (-(count as i32)) as usize;
                        if off + n > p.len() {
                            break;
                        }
                        let copy_n = n.min(w - x);
                        canvas[row + x..row + x + copy_n].copy_from_slice(&p[off..off + copy_n]);
                        off += n;
                        x += copy_n;
                    }
                }
            }
        }
        // FLI_LC (12) — Line Compressed delta
        12 => {
            if p.len() < 4 {
                return;
            }
            let first_y = u16::from_le_bytes([p[0], p[1]]) as usize;
            let num_lines = u16::from_le_bytes([p[2], p[3]]) as usize;
            let mut off = 4usize;
            for dy in 0..num_lines {
                let y = first_y + dy;
                if y >= h || off >= p.len() {
                    break;
                }
                let packets = p[off] as usize;
                off += 1;
                let mut x = 0usize;
                let row = y * w;
                for _ in 0..packets {
                    if off + 2 > p.len() {
                        break;
                    }
                    x += p[off] as usize;
                    let count = p[off + 1] as i8;
                    off += 2;
                    if count > 0 {
                        let n = count as usize;
                        if off + n > p.len() {
                            return;
                        }
                        if x < w {
                            let copy_n = n.min(w - x);
                            canvas[row + x..row + x + copy_n].copy_from_slice(&p[off..off + copy_n]);
                        }
                        off += n;
                        x += n;
                    } else if count < 0 {
                        if off >= p.len() {
                            return;
                        }
                        let n = (-(count as i32)) as usize;
                        let val = p[off];
                        off += 1;
                        if x < w {
                            let fill_n = n.min(w - x);
                            canvas[row + x..row + x + fill_n].fill(val);
                        }
                        x += n;
                    }
                }
            }
        }
        // FLI_SS2 (7) — Word-oriented Delta compression (FLC)
        7 => {
            if p.len() < 2 {
                return;
            }
            let num_lines = u16::from_le_bytes([p[0], p[1]]) as usize;
            let mut off = 2usize;
            let mut y = 0usize;
            for _ in 0..num_lines {
                let mut packets = 0usize;
                let mut last_byte: Option<u8> = None;
                loop {
                    if off + 2 > p.len() {
                        return;
                    }
                    let word = u16::from_le_bytes([p[off], p[off + 1]]);
                    off += 2;
                    match word >> 14 {
                        0 => {
                            packets = word as usize;
                            break;
                        }
                        2 => {
                            last_byte = Some((word & 0xFF) as u8);
                        }
                        3 => {
                            let skip = (-(word as i16)) as usize;
                            y += skip;
                        }
                        _ => break,
                    }
                }
                if y >= h {
                    break;
                }
                let row = y * w;
                if let Some(lb) = last_byte {
                    if w > 0 {
                        canvas[row + w - 1] = lb;
                    }
                }
                let mut x = 0usize;
                for _ in 0..packets {
                    if off + 2 > p.len() {
                        return;
                    }
                    x += p[off] as usize;
                    let count = p[off + 1] as i8;
                    off += 2;
                    if count > 0 {
                        let bytes = (count as usize) * 2;
                        if off + bytes > p.len() {
                            return;
                        }
                        if x < w {
                            let copy_n = bytes.min(w - x);
                            canvas[row + x..row + x + copy_n].copy_from_slice(&p[off..off + copy_n]);
                        }
                        off += bytes;
                        x += bytes;
                    } else if count < 0 {
                        if off + 2 > p.len() {
                            return;
                        }
                        let reps = (-(count as i32)) as usize;
                        let b0 = p[off];
                        let b1 = p[off + 1];
                        off += 2;
                        for _ in 0..reps {
                            if x < w {
                                canvas[row + x] = b0;
                            }
                            if x + 1 < w {
                                canvas[row + x + 1] = b1;
                            }
                            x += 2;
                        }
                    }
                }
                y += 1;
            }
        }
        _ => {}
    }
}

// =========================================================================
// 2. MNG / JNG (.mng) Pure-Rust Multi-Frame Decoder (Zero FFmpeg!)
// =========================================================================

pub fn is_mng_bytes(data: &[u8]) -> bool {
    data.len() >= 16 && &data[0..8] == b"\x8AMNG\r\n\x1A\n"
}

fn crc32_png(chunk_type: &[u8; 4], payload: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in chunk_type.iter().chain(payload.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn push_png_chunk(dst: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    dst.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    dst.extend_from_slice(tag);
    dst.extend_from_slice(payload);
    dst.extend_from_slice(&crc32_png(tag, payload).to_be_bytes());
}

pub fn decode_mng_sequence(
    data: &[u8],
    max_frames: usize,
    max_bytes: usize,
) -> CodecResult<AnimatedSequence> {
    if !is_mng_bytes(data) {
        return Err(CodecError::DecodeFailed("非有效 MNG 文件头".into()));
    }
    let mut pos = 8usize;
    let mut ticks_per_sec = 10u32;
    let mut frame_delay_ticks = 1u32;
    let mut canvas_w = 0u32;
    let mut canvas_h = 0u32;
    let mut global_plte: Option<Vec<u8>> = None;
    let mut global_trns: Option<Vec<u8>> = None;
    let mut def_x = 0i32;
    let mut def_y = 0i32;

    let mut in_png = false;
    let mut png_buf: Vec<u8> = Vec::new();
    let mut png_has_plte = false;
    let mut in_jng = false;
    let mut jng_data: Vec<u8> = Vec::new();
    let mut jng_alpha_idat: Vec<u8> = Vec::new();
    let mut jng_dims = (0u32, 0u32, 0u8);

    let mut frames = Vec::new();
    let mut total_bytes = 0usize;
    let mut comp_canvas: Vec<u8> = Vec::new();

    while pos + 12 <= data.len() && frames.len() < max_frames {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let tag: [u8; 4] = [data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]];
        if pos + 12 + len > data.len() {
            break;
        }
        let payload = &data[pos + 8..pos + 8 + len];
        pos += 12 + len;

        match &tag {
            b"MHDR" if payload.len() >= 12 => {
                canvas_w = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                canvas_h = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                let tps = u32::from_be_bytes([payload[8], payload[9], payload[10], payload[11]]);
                if tps > 0 {
                    ticks_per_sec = tps;
                }
                if canvas_w > 0 && canvas_h > 0 && canvas_w <= 4096 && canvas_h <= 4096 {
                    comp_canvas = vec![0u8; (canvas_w as usize) * (canvas_h as usize) * 4];
                }
            }
            b"MEND" => break,
            b"PLTE" if !in_png => {
                global_plte = Some(payload.to_vec());
            }
            b"tRNS" if !in_png => {
                global_trns = Some(payload.to_vec());
            }
            b"DEFI" => {
                if payload.len() >= 12 {
                    def_x = i32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                    def_y = i32::from_be_bytes([payload[8], payload[9], payload[10], payload[11]]);
                } else {
                    def_x = 0;
                    def_y = 0;
                }
            }
            b"FRAM" => {
                // Skip optional null-terminated subframe name + framing mode
                if let Some(nul) = payload.iter().position(|&b| b == 0) {
                    let rest = &payload[nul + 1..];
                    if rest.len() >= 8 && rest[0] > 0 {
                        let d = u32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]);
                        if d > 0 {
                            frame_delay_ticks = d;
                        }
                    }
                }
            }
            b"IHDR" => {
                in_png = true;
                in_jng = false;
                png_has_plte = false;
                png_buf.clear();
                png_buf.extend_from_slice(b"\x89PNG\r\n\x1A\n");
                push_png_chunk(&mut png_buf, &tag, payload);
            }
            b"JHDR" if payload.len() >= 16 => {
                in_jng = true;
                in_png = false;
                jng_data.clear();
                jng_alpha_idat.clear();
                let jw = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
                let jh = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
                let alpha_depth = payload[12];
                jng_dims = (jw, jh, alpha_depth);
            }
            b"JDAT" if in_jng => {
                jng_data.extend_from_slice(payload);
            }
            b"IDAT" if in_jng => {
                jng_alpha_idat.extend_from_slice(payload);
            }
            b"PLTE" if in_png => {
                if payload.is_empty() {
                    if let Some(gp) = &global_plte {
                        push_png_chunk(&mut png_buf, b"PLTE", gp);
                        png_has_plte = true;
                    }
                } else {
                    push_png_chunk(&mut png_buf, &tag, payload);
                    png_has_plte = true;
                }
            }
            b"tRNS" if in_png => {
                if payload.is_empty() {
                    if let Some(gt) = &global_trns {
                        push_png_chunk(&mut png_buf, b"tRNS", gt);
                    }
                } else {
                    push_png_chunk(&mut png_buf, &tag, payload);
                }
            }
            b"IEND" => {
                let decoded_opt: Option<(u32, u32, Vec<u8>)> = if in_png {
                    in_png = false;
                    push_png_chunk(&mut png_buf, b"IEND", &[]);
                    image::load_from_memory_with_format(&png_buf, image::ImageFormat::Png)
                        .ok()
                        .map(|im| {
                            let rgba = im.to_rgba8();
                            (rgba.width(), rgba.height(), rgba.into_raw())
                        })
                } else if in_jng {
                    in_jng = false;
                    let mut res = image::load_from_memory_with_format(&jng_data, image::ImageFormat::Jpeg)
                        .ok()
                        .map(|im| {
                            let rgba = im.to_rgba8();
                            (rgba.width(), rgba.height(), rgba.into_raw())
                        });
                    if let (Some((jw, jh, ref mut rgba)), true) = (&mut res, !jng_alpha_idat.is_empty() && jng_dims.2 > 0) {
                        // Decode optional PNG grayscale alpha plane
                        let mut a_png = Vec::new();
                        a_png.extend_from_slice(b"\x89PNG\r\n\x1A\n");
                        let mut ihdr = [0u8; 13];
                        ihdr[0..4].copy_from_slice(&jw.to_be_bytes());
                        ihdr[4..8].copy_from_slice(&jh.to_be_bytes());
                        ihdr[8] = jng_dims.2.min(8);
                        ihdr[9] = 0; // Grayscale
                        push_png_chunk(&mut a_png, b"IHDR", &ihdr);
                        push_png_chunk(&mut a_png, b"IDAT", &jng_alpha_idat);
                        push_png_chunk(&mut a_png, b"IEND", &[]);
                        if let Ok(aim) = image::load_from_memory_with_format(&a_png, image::ImageFormat::Png) {
                            let gray = aim.to_luma8();
                            for (i, px) in rgba.chunks_exact_mut(4).enumerate() {
                                if let Some(&a) = gray.as_raw().get(i) {
                                    px[3] = a;
                                }
                            }
                        }
                    }
                    res
                } else {
                    None
                };

                if let Some((fw, fh, rgba)) = decoded_opt {
                    let (out_w, out_h, frame_rgba) = if canvas_w > 0 && canvas_h > 0 && !comp_canvas.is_empty() {
                        let cw = canvas_w as usize;
                        let ch = canvas_h as usize;
                        for y in 0..fh as usize {
                            let dy = def_y + y as i32;
                            if dy < 0 || dy >= ch as i32 {
                                continue;
                            }
                            for x in 0..fw as usize {
                                let dx = def_x + x as i32;
                                if dx < 0 || dx >= cw as i32 {
                                    continue;
                                }
                                let si = (y * fw as usize + x) * 4;
                                let di = (dy as usize * cw + dx as usize) * 4;
                                comp_canvas[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
                            }
                        }
                        (canvas_w, canvas_h, comp_canvas.clone())
                    } else {
                        (fw, fh, rgba)
                    };
                    let delay_ms = ((frame_delay_ticks as f64 * 1000.0) / ticks_per_sec.max(1) as f64)
                        .round()
                        .clamp(33.0, 2000.0) as u32;
                    total_bytes = total_bytes.saturating_add(frame_rgba.len());
                    frames.push(AnimFrame {
                        width: out_w,
                        height: out_h,
                        rgba: frame_rgba,
                        delay_ms,
                    });
                    if total_bytes >= max_bytes {
                        break;
                    }
                }
            }
            b"IDAT" if in_png => {
                // Inject inherited global PLTE right before first IDAT if indexed PNG omitted PLTE
                if !png_has_plte {
                    if let Some(gp) = &global_plte {
                        push_png_chunk(&mut png_buf, b"PLTE", gp);
                        png_has_plte = true;
                        if let Some(gt) = &global_trns {
                            push_png_chunk(&mut png_buf, b"tRNS", gt);
                        }
                    }
                }
                push_png_chunk(&mut png_buf, &tag, payload);
            }
            _ if in_png => {
                push_png_chunk(&mut png_buf, &tag, payload);
            }
            _ => {}
        }
    }

    if frames.is_empty() {
        return Err(CodecError::DecodeFailed("MNG 未解析出有效图像帧".into()));
    }
    Ok(AnimatedSequence {
        frames,
        is_multipage: false,
        label: "MNG 动图".into(),
    })
}

// =========================================================================
// 3. Amiga IFF ILBM / ANIM (.anim) Pure-Rust Multi-Frame Decoder
// =========================================================================

pub fn is_iff_anim_bytes(data: &[u8]) -> bool {
    data.len() >= 16 && &data[0..4] == b"FORM" && (&data[8..12] == b"ANIM" || &data[8..12] == b"ILBM")
}

fn unpack_byterun1(src: &[u8], dst: &mut [u8]) {
    let mut sp = 0usize;
    let mut dp = 0usize;
    while sp < src.len() && dp < dst.len() {
        let n = src[sp] as i8;
        sp += 1;
        if n >= 0 {
            let cnt = (n as usize) + 1;
            let take = cnt.min(src.len() - sp).min(dst.len() - dp);
            dst[dp..dp + take].copy_from_slice(&src[sp..sp + take]);
            sp += cnt.min(src.len() - sp);
            dp += take;
        } else if n != -128 {
            if sp >= src.len() {
                break;
            }
            let val = src[sp];
            sp += 1;
            let cnt = (-(n as i32) as usize) + 1;
            let take = cnt.min(dst.len() - dp);
            dst[dp..dp + take].fill(val);
            dp += take;
        }
    }
}

fn planar_to_rgba(
    planes: &[u8],
    w: usize,
    h: usize,
    nplanes: usize,
    pal: &[[u8; 3]; 256],
) -> Vec<u8> {
    let row_bytes = ((w + 15) / 16) * 2;
    let plane_stride = row_bytes * nplanes;
    let mut rgba = vec![255u8; w * h * 4];
    for y in 0..h {
        let row_off = y * plane_stride;
        for x in 0..w {
            let byte_i = x >> 3;
            let bit = 7 - (x & 7);
            let mut idx = 0u32;
            for p in 0..nplanes.min(8) {
                let off = row_off + p * row_bytes + byte_i;
                if off < planes.len() && ((planes[off] >> bit) & 1) != 0 {
                    idx |= 1 << p;
                }
            }
            let rgb = pal[(idx as usize) & 0xFF];
            let di = (y * w + x) * 4;
            rgba[di] = rgb[0];
            rgba[di + 1] = rgb[1];
            rgba[di + 2] = rgb[2];
        }
    }
    rgba
}

fn apply_anim_dlta_op5(dlta: &[u8], planes: &mut [u8], w: usize, h: usize, nplanes: usize) {
    let row_bytes = ((w + 15) / 16) * 2;
    let line_stride = row_bytes * nplanes;
    for p in 0..nplanes.min(8) {
        if p * 4 + 4 > dlta.len() {
            break;
        }
        let mut off = u32::from_be_bytes([dlta[p * 4], dlta[p * 4 + 1], dlta[p * 4 + 2], dlta[p * 4 + 3]]) as usize;
        if off == 0 || off >= dlta.len() {
            continue;
        }
        for col in 0..row_bytes {
            if off >= dlta.len() {
                break;
            }
            let op_count = dlta[off] as usize;
            off += 1;
            let mut y = 0usize;
            for _ in 0..op_count {
                if off >= dlta.len() {
                    break;
                }
                let op = dlta[off];
                off += 1;
                if op == 0 {
                    if off + 2 > dlta.len() {
                        break;
                    }
                    let cnt = dlta[off] as usize;
                    let val = dlta[off + 1];
                    off += 2;
                    for _ in 0..cnt {
                        if y < h {
                            let idx = y * line_stride + p * row_bytes + col;
                            if idx < planes.len() {
                                planes[idx] = val;
                            }
                        }
                        y += 1;
                    }
                } else if (op & 0x80) != 0 {
                    let cnt = (op & 0x7F) as usize;
                    for _ in 0..cnt {
                        if off >= dlta.len() {
                            break;
                        }
                        let val = dlta[off];
                        off += 1;
                        if y < h {
                            let idx = y * line_stride + p * row_bytes + col;
                            if idx < planes.len() {
                                planes[idx] = val;
                            }
                        }
                        y += 1;
                    }
                } else {
                    y += op as usize;
                }
            }
        }
    }
}

fn apply_anim_dlta_op3(dlta: &[u8], planes: &mut [u8], w: usize, h: usize, nplanes: usize) {
    let row_bytes = ((w + 15) / 16) * 2;
    let line_stride = row_bytes * nplanes;
    for p in 0..nplanes.min(8) {
        if p * 4 + 4 > dlta.len() {
            break;
        }
        let mut off = u32::from_be_bytes([dlta[p * 4], dlta[p * 4 + 1], dlta[p * 4 + 2], dlta[p * 4 + 3]]) as usize;
        if off == 0 || off >= dlta.len() {
            continue;
        }
        let mut dst_word = 0usize;
        let max_words = (row_bytes / 2) * h;
        while off + 2 <= dlta.len() {
            let op = i16::from_be_bytes([dlta[off], dlta[off + 1]]);
            off += 2;
            if op == -1 {
                break;
            }
            if op >= 0 {
                dst_word = dst_word.saturating_add(op as usize);
                if off + 2 > dlta.len() {
                    break;
                }
                if dst_word < max_words {
                    let y = dst_word / (row_bytes / 2).max(1);
                    let col = (dst_word % (row_bytes / 2).max(1)) * 2;
                    let idx = y * line_stride + p * row_bytes + col;
                    if idx + 1 < planes.len() {
                        planes[idx] = dlta[off];
                        planes[idx + 1] = dlta[off + 1];
                    }
                }
                off += 2;
                dst_word += 1;
            } else {
                let skip = (-(op as i32) - 2) as usize;
                dst_word = dst_word.saturating_add(skip);
                if off + 2 > dlta.len() {
                    break;
                }
                let cnt = u16::from_be_bytes([dlta[off], dlta[off + 1]]) as usize;
                off += 2;
                for _ in 0..cnt {
                    if off + 2 > dlta.len() {
                        break;
                    }
                    if dst_word < max_words {
                        let y = dst_word / (row_bytes / 2).max(1);
                        let col = (dst_word % (row_bytes / 2).max(1)) * 2;
                        let idx = y * line_stride + p * row_bytes + col;
                        if idx + 1 < planes.len() {
                            planes[idx] = dlta[off];
                            planes[idx + 1] = dlta[off + 1];
                        }
                    }
                    off += 2;
                    dst_word += 1;
                }
            }
        }
    }
}

pub fn decode_iff_anim_sequence(
    data: &[u8],
    max_frames: usize,
    max_bytes: usize,
) -> CodecResult<AnimatedSequence> {
    if !is_iff_anim_bytes(data) {
        return Err(CodecError::DecodeFailed("非有效 Amiga IFF ANIM 文件".into()));
    }
    let mut w = 0usize;
    let mut h = 0usize;
    let mut nplanes = 0usize;
    let mut pal = [[0u8; 3]; 256];
    for i in 0..256 {
        pal[i] = [i as u8, i as u8, i as u8];
    }

    // Amiga ANIM uses double-buffering (deltas apply to frame N-2!)
    let mut buf_a: Vec<u8> = Vec::new();
    let mut buf_b: Vec<u8> = Vec::new();
    let mut use_a = true;
    let mut frames = Vec::new();
    let mut total_bytes = 0usize;

    let mut pos = 12usize;
    while pos + 8 <= data.len() && frames.len() < max_frames {
        let tag = &data[pos..pos + 4];
        let sz = u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(sz).min(data.len());
        let next_pos = payload_end + (sz & 1);
        pos = next_pos;

        if tag != b"FORM" || payload_end < payload_start + 4 || &data[payload_start..payload_start + 4] != b"ILBM" {
            continue;
        }
        let mut ip = payload_start + 4;
        let mut compression = 0u8;
        let mut anim_op = 5u8;
        let mut reltime = 5u32;
        let mut body_slice: Option<&[u8]> = None;
        let mut dlta_slice: Option<&[u8]> = None;

        while ip + 8 <= payload_end {
            let itag = &data[ip..ip + 4];
            let isz = u32::from_be_bytes([data[ip + 4], data[ip + 5], data[ip + 6], data[ip + 7]]) as usize;
            let is0 = ip + 8;
            let is1 = is0.saturating_add(isz).min(payload_end);
            ip = is1 + (isz & 1);
            let sub = &data[is0..is1];

            match itag {
                b"BMHD" if sub.len() >= 11 => {
                    w = u16::from_be_bytes([sub[0], sub[1]]) as usize;
                    h = u16::from_be_bytes([sub[2], sub[3]]) as usize;
                    nplanes = sub[8] as usize;
                    compression = sub[10];
                    if w == 0 || h == 0 || w > 4096 || h > 4096 || nplanes == 0 || nplanes > 8 {
                        return Err(CodecError::DecodeFailed("IFF ANIM 尺寸/位深超出范围".into()));
                    }
                    let row_bytes = ((w + 15) / 16) * 2;
                    let total = row_bytes * nplanes * h;
                    if buf_a.len() != total {
                        buf_a = vec![0u8; total];
                        buf_b = vec![0u8; total];
                    }
                }
                b"CMAP" => {
                    for (ci, rgb) in sub.chunks_exact(3).take(256).enumerate() {
                        pal[ci] = [rgb[0], rgb[1], rgb[2]];
                    }
                }
                b"ANHD" if sub.len() >= 18 => {
                    anim_op = sub[0];
                    reltime = u32::from_be_bytes([sub[14], sub[15], sub[16], sub[17]]);
                }
                b"BODY" => body_slice = Some(sub),
                b"DLTA" => dlta_slice = Some(sub),
                _ => {}
            }
        }

        if w == 0 || h == 0 || nplanes == 0 {
            continue;
        }
        let target_buf = if use_a { &mut buf_a } else { &mut buf_b };
        let mut updated = false;
        if let Some(body) = body_slice {
            if compression == 1 {
                unpack_byterun1(body, target_buf);
            } else {
                let n = target_buf.len().min(body.len());
                target_buf[..n].copy_from_slice(&body[..n]);
            }
            // Frame 0 initializes BOTH double-buffers!
            if frames.is_empty() {
                if use_a {
                    buf_b.copy_from_slice(&buf_a);
                } else {
                    buf_a.copy_from_slice(&buf_b);
                }
            }
            updated = true;
        } else if let Some(dlta) = dlta_slice {
            match anim_op {
                5 => {
                    apply_anim_dlta_op5(dlta, target_buf, w, h, nplanes);
                    updated = true;
                }
                3 => {
                    apply_anim_dlta_op3(dlta, target_buf, w, h, nplanes);
                    updated = true;
                }
                _ => {}
            }
        }

        if updated {
            let cur_planes = if use_a { &buf_a } else { &buf_b };
            let rgba = planar_to_rgba(cur_planes, w, h, nplanes, &pal);
            let delay_ms = ((reltime.max(1) as f64) * (1000.0 / 60.0))
                .round()
                .clamp(33.0, 1000.0) as u32;
            total_bytes = total_bytes.saturating_add(rgba.len());
            frames.push(AnimFrame {
                width: w as u32,
                height: h as u32,
                rgba,
                delay_ms,
            });
            use_a = !use_a;
            if total_bytes >= max_bytes {
                break;
            }
        }
    }

    if frames.is_empty() {
        return Err(CodecError::DecodeFailed("IFF ANIM 未包含可解码帧".into()));
    }
    Ok(AnimatedSequence {
        frames,
        is_multipage: false,
        label: "IFF ANIM 动图".into(),
    })
}

// =========================================================================
// 4. Panorama XML Project Card (`.pano` Kolor Autopano & `krpano` `.xml`)
// =========================================================================

/// Fast zero-copy detector for Apple QuickTime VR (`.mov` / `.qtvr`) cylindrical panorama movies.
/// Scans head & tail `moov` atoms (up to 256 KB each) for the `qtvr` + `pano` handler signatures.
pub fn is_qtvr_mov_bytes(data: &[u8]) -> bool {
    if data.len() < 64 {
        return false;
    }
    let head = &data[..data.len().min(262_144)];
    let tail = if data.len() > 262_144 {
        &data[data.len() - 262_144..]
    } else {
        &[]
    };
    let has_tag = |tag: &[u8; 4]| {
        head.windows(4).any(|w| w == tag) || tail.windows(4).any(|w| w == tag)
    };
    has_tag(b"qtvr") && has_tag(b"pano")
}

/// Fast <= 384 KB head+tail probe for Apple QuickTime VR (`.mov`) files on disk
/// so UI routing never misclassifies QTVR cylindrical panoramas as regular movies.
pub fn is_qtvr_mov_file(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(meta) = f.metadata() else {
        return false;
    };
    let len = meta.len();
    if len < 64 {
        return false;
    }
    let head_len = (len as usize).min(131_072);
    let mut head = vec![0u8; head_len];
    let n1 = f.read(&mut head).unwrap_or(0);
    let h = &head[..n1];
    let mut has_qtvr = h.windows(4).any(|w| w == b"qtvr");
    let mut has_pano = h.windows(4).any(|w| w == b"pano");
    if has_qtvr && has_pano {
        return true;
    }
    if len > head_len as u64 {
        let tail_len = (len.saturating_sub(head_len as u64) as usize).min(262_144);
        if f.seek(SeekFrom::End(-(tail_len as i64))).is_ok() {
            let mut tail = vec![0u8; tail_len];
            let n2 = f.read(&mut tail).unwrap_or(0);
            let t = &tail[..n2];
            has_qtvr = has_qtvr || t.windows(4).any(|w| w == b"qtvr");
            has_pano = has_pano || t.windows(4).any(|w| w == b"pano");
        }
    }
    has_qtvr && has_pano
}

pub fn is_pano_xml_project(path: &Path, data: &[u8]) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "pano" || ext == "krpano" || ext == "p2vr" {
        return true;
    }
    if ext == "xml" {
        let head = &data[..data.len().min(2048)];
        let s = String::from_utf8_lossy(head);
        return s.contains("<krpano") || s.contains("<pano");
    }
    false
}

/// Render a crisp visual panorama project preview card (or load referenced panorama image if present locally!)
/// for Kolor Autopano `.pano` and krpano `.xml` virtual tour configuration files.
pub fn decode_pano_xml_project(path: &Path, data: &[u8]) -> CodecResult<FrameImage> {
    let text = String::from_utf8_lossy(data);
    let is_krpano = text.contains("<krpano");
    let is_autopano = text.contains("<pano");
    if !is_krpano && !is_autopano {
        return Err(CodecError::DecodeFailed("非有效全景项目文件".into()));
    }

    // 1. Check if a referenced local preview/stitched image exists beside this XML/PANO file
    if let Some(dir) = path.parent() {
        for needle in ["url=\"", "filename=\""] {
            let mut rest = text.as_ref();
            while let Some(i) = rest.find(needle) {
                rest = &rest[i + needle.len()..];
                if let Some(end) = rest.find('"') {
                    let candidate_str = &rest[..end];
                    let lower = candidate_str.to_ascii_lowercase();
                    let safe_local = !candidate_str.is_empty()
                        && !candidate_str.starts_with("http")
                        && !candidate_str.starts_with("//")
                        && !candidate_str.starts_with("\\\\")
                        && !candidate_str.contains(':')
                        && !candidate_str.contains('%');
                    if safe_local
                        && (lower.ends_with(".jpg")
                            || lower.ends_with(".jpeg")
                            || lower.ends_with(".png")
                            || lower.ends_with(".webp"))
                    {
                        let cand = dir.join(candidate_str);
                        if cand.is_file() {
                            if let Ok(bytes) = std::fs::read(&cand) {
                                if let Ok(img) = image::load_from_memory(&bytes) {
                                    let rgba = img.to_rgba8();
                                    let (w, h) = rgba.dimensions();
                                    return Ok(FrameImage {
                                        width: w,
                                        height: h,
                                        full_width: w,
                                        full_height: h,
                                        pixels: PixelBuffer::Rgba8(rgba.into_raw()),
                                        color_space: ColorSpaceTag::Srgb,
                                        icc_profile: None,
                                        exif_orientation: 1,
                                        metrics: FrameMetrics {
                                            format_label: if is_krpano {
                                                "krpano 全景工程".into()
                                            } else {
                                                "Autopano 全景工程".into()
                                            },
                                            backend_label: "Native Pano Project".into(),
                                            source_bits: 8,
                                            ..Default::default()
                                        },
                                    });
                                }
                            }
                        }
                    }
                    rest = &rest[end + 1..];
                } else {
                    break;
                }
            }
        }
    }

    // 2. Render a clean, dark-studio SVG vector diagram card of the panorama project layout via `resvg`!
    let attr = |key: &str| -> String {
        let pat = format!("{key}=\"");
        if let Some(i) = text.find(&pat) {
            let r = &text[i + pat.len()..];
            if let Some(e) = r.find('"') {
                return r[..e].to_string();
            }
        }
        String::new()
    };

    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Panorama Project");

    let (title, badge, summary_lines) = if is_autopano {
        let app = attr("application");
        let cols = attr("nCols");
        let rows = attr("nRows");
        let img_cnt = text.matches("<image>").count();
        let match_cnt = text.matches("<match ").count();
        (
            "Autopano Panorama Stitch Project (.pano)",
            if app.is_empty() { "Autopano XML".to_string() } else { app },
            vec![
                format!("File: {fname}"),
                format!(
                    "Target Canvas: {} x {} px",
                    if cols.is_empty() { "-" } else { &cols },
                    if rows.is_empty() { "-" } else { &rows }
                ),
                format!("Source Shots: {img_cnt} images  |  Control Point Matches: {match_cnt}"),
                "Note: .pano is an XML stitching recipe referencing external source JPG/RAW files.".into(),
            ],
        )
    } else {
        let ver = attr("version");
        let title_attr = attr("title");
        let scene_cnt = text.matches("<scene ").count();
        let layer_cnt = text.matches("<layer ").count();
        let hotspot_cnt = text.matches("<hotspot ").count();
        (
            "krpano Virtual Tour Configuration (.xml)",
            if ver.is_empty() { "krpano XML".to_string() } else { format!("krpano v{ver}") },
            vec![
                format!("File: {fname}  {}", if title_attr.is_empty() { String::new() } else { format!("({title_attr})") }),
                format!("Scenes: {scene_cnt}  |  UI Layers: {layer_cnt}  |  Hotspots: {hotspot_cnt}"),
                "Note: krpano .xml is a tour manifest referencing external panorama tiles/scenes.".into(),
            ],
        )
    };

    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };

    let mut svg = String::with_capacity(2048);
    svg.push_str(r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="640" viewBox="0 0 1280 640">"##);
    svg.push_str(r##"<defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#141821"/><stop offset="100%" stop-color="#1D2432"/></linearGradient></defs>"##);
    svg.push_str(r##"<rect width="1280" height="640" fill="url(#bg)"/>"##);
    // Stylized equirectangular 360° spherical wireframe grid illustration
    svg.push_str(r##"<g stroke="#3B82F6" stroke-opacity="0.22" fill="none" stroke-width="1.5">"##);
    svg.push_str(r##"<rect x="80" y="70" width="1120" height="500" rx="18" stroke="#60A5FA" stroke-opacity="0.35"/>"##);
    for gx in [240, 400, 560, 720, 880, 1040] {
        svg.push_str(&format!(r##"<line x1="{gx}" y1="70" x2="{gx}" y2="570"/>"##));
    }
    for gy in [170, 270, 370, 470] {
        svg.push_str(&format!(r##"<line x1="80" y1="{gy}" x2="1200" y2="{gy}"/>"##));
    }
    svg.push_str(r##"<ellipse cx="640" cy="320" rx="460" ry="210" stroke="#38BDF8" stroke-opacity="0.32" stroke-width="2"/>"##);
    svg.push_str(r##"<ellipse cx="640" cy="320" rx="220" ry="210" stroke="#38BDF8" stroke-opacity="0.24"/>"##);
    svg.push_str(r##"</g>"##);
    // Info card overlay
    svg.push_str(r##"<rect x="140" y="150" width="1000" height="340" rx="16" fill="#0F131B" fill-opacity="0.88" stroke="#334155" stroke-width="1.5"/>"##);
    svg.push_str(&format!(
        r##"<rect x="180" y="185" width="210" height="32" rx="8" fill="#2563EB"/><text x="285" y="206" text-anchor="middle" fill="#FFFFFF" font-family="sans-serif" font-size="14" font-weight="bold">{}</text>"##,
        esc(&badge)
    ));
    svg.push_str(&format!(
        r##"<text x="180" y="262" fill="#F8FAFC" font-family="sans-serif" font-size="28" font-weight="bold">{}</text>"##,
        esc(title)
    ));
    for (idx, line) in summary_lines.iter().enumerate() {
        let y = 315 + idx * 38;
        let fill = if idx + 1 == summary_lines.len() { "#94A3B8" } else { "#E2E8F0" };
        svg.push_str(&format!(
            r##"<text x="180" y="{y}" fill="{fill}" font-family="sans-serif" font-size="18">{}</text>"##,
            esc(line)
        ));
    }
    svg.push_str("</svg>");

    let tree = crate::vector_dec::parse_svg(svg.as_bytes())?;
    let mut frame = crate::vector_dec::rasterize_svg(&tree, 1280, None)?;
    frame.metrics.format_label = if is_krpano {
        "krpano 全景配置".into()
    } else {
        "Autopano 全景工程".into()
    };
    frame.metrics.backend_label = "Native Pano Project Card".into();
    Ok(frame)
}
