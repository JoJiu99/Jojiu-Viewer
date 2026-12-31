// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Pure-Rust Zero-C Built-in AVIF / Animated AVIFS (`rav1d` BSD-2-Clause + `zenavif-parse` MPL-2.0)
//! plus ISOBMFF VVC (`vvic` H.266) Annex-B bitstream extraction for Nokia `.heif` files.
//!
//! Works 100% offline on clean Windows 10/11 (including LTSC / Tiny11 / 2 GB VMs without
//! Microsoft Store AV1 Extensions or FFmpeg) AND macOS Universal (arm64 + x86_64).

use crate::anim_dec::{AnimFrame, AnimatedSequence};
use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer,
};
use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::include::dav1d::headers::{
    DAV1D_MC_BT2020_CL, DAV1D_MC_BT2020_NCL, DAV1D_MC_BT601, DAV1D_MC_BT709, DAV1D_MC_IDENTITY,
    DAV1D_PIXEL_LAYOUT_I400, DAV1D_PIXEL_LAYOUT_I420, DAV1D_PIXEL_LAYOUT_I422,
    DAV1D_PIXEL_LAYOUT_I444,
};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_get_picture,
    dav1d_open, dav1d_picture_unref, dav1d_send_data,
};
use std::io::Cursor;
use std::mem::MaybeUninit;
use std::ptr::{self, NonNull};
use std::sync::Arc;
use zenavif_parse::{AvifParser, ColorInformation, DecodeConfig, SeekableAnimationParser, Unstoppable};

struct Rav1dCtx {
    ctx: Option<Dav1dContext>,
}

impl Rav1dCtx {
    fn new(threads: usize) -> CodecResult<Self> {
        unsafe {
            let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
            dav1d_default_settings(NonNull::from(&mut settings).cast());
            let s = settings.assume_init_mut();
            s.n_threads = threads.clamp(1, 8) as _;
            s.max_frame_delay = 1;
            s.apply_grain = 1;
            let mut ctx = None;
            let rc = dav1d_open(Some(NonNull::from(&mut ctx)), Some(NonNull::from(s)));
            if rc.0 != 0 || ctx.is_none() {
                return Err(CodecError::DecodeFailed(format!("rav1d 初始化失败 ({})", rc.0)));
            }
            Ok(Self { ctx })
        }
    }

    fn decode_unit(&mut self, av1_data: &[u8]) -> CodecResult<DecodedAv1Plane> {
        let ctx = self
            .ctx
            .ok_or_else(|| CodecError::DecodeFailed("rav1d 上下文已关闭".into()))?;
        unsafe {
            let mut data = Dav1dData::default();
            let mut last_pic: Option<Dav1dPicture> = None;

            let send_res: CodecResult<()> = (|| {
                let buf = dav1d_data_create(Some(NonNull::from(&mut data)), av1_data.len());
                let Some(buf) = NonNull::new(buf) else {
                    return Err(CodecError::DecodeFailed("rav1d 数据分配失败".into()));
                };
                if !av1_data.is_empty() {
                    ptr::copy_nonoverlapping(av1_data.as_ptr(), buf.as_ptr(), av1_data.len());
                }
                loop {
                    let res = dav1d_send_data(Some(ctx), Some(NonNull::from(&mut data)));
                    if res.0 == 0 {
                        return Ok(());
                    }
                    let mut pending = Dav1dPicture::default();
                    let dr = dav1d_get_picture(Some(ctx), Some(NonNull::from(&mut pending)));
                    if dr.0 != 0 {
                        dav1d_picture_unref(Some(NonNull::from(&mut pending)));
                        return Err(CodecError::DecodeFailed(format!("rav1d 解码失败 ({})", res.0)));
                    }
                    if let Some(mut prev) = last_pic.replace(pending) {
                        dav1d_picture_unref(Some(NonNull::from(&mut prev)));
                    }
                }
            })();
            dav1d_data_unref(Some(NonNull::from(&mut data)));
            send_res?;

            loop {
                let mut pic = Dav1dPicture::default();
                let res = dav1d_get_picture(Some(ctx), Some(NonNull::from(&mut pic)));
                if res.0 != 0 {
                    dav1d_picture_unref(Some(NonNull::from(&mut pic)));
                    break;
                }
                if let Some(mut prev) = last_pic.replace(pic) {
                    dav1d_picture_unref(Some(NonNull::from(&mut prev)));
                }
            }

            let Some(mut pic) = last_pic else {
                return Err(CodecError::DecodeFailed("rav1d 未输出图像帧".into()));
            };
            let extracted = extract_dav1d_picture(&pic);
            dav1d_picture_unref(Some(NonNull::from(&mut pic)));
            extracted
        }
    }
}

impl Drop for Rav1dCtx {
    fn drop(&mut self) {
        if self.ctx.is_some() {
            unsafe {
                dav1d_close(Some(NonNull::from(&mut self.ctx)));
            }
        }
    }
}

struct DecodedAv1Plane {
    width: u32,
    height: u32,
    bpc: u8,
    layout: u32,
    mtrx: u32,
    full_range: bool,
    y: Vec<u16>,
    u: Vec<u16>,
    v: Vec<u16>,
    cw: usize,
    ch: usize,
}

unsafe fn extract_dav1d_picture(pic: &Dav1dPicture) -> CodecResult<DecodedAv1Plane> {
    let w = pic.p.w as usize;
    let h = pic.p.h as usize;
    let bpc = pic.p.bpc as u8;
    let layout = pic.p.layout;
    if w == 0 || h == 0 || (bpc != 8 && bpc != 10 && bpc != 12) {
        return Err(CodecError::DecodeFailed(format!("AV1 帧参数无效: {w}x{h} {bpc}bpc")));
    }

    let (mtrx, full_range) = if let Some(sh) = pic.seq_hdr {
        let s = sh.as_ref();
        (s.mtrx, s.color_range != 0)
    } else {
        (DAV1D_MC_BT709, false)
    };

    let (ss_x, ss_y) = match layout {
        DAV1D_PIXEL_LAYOUT_I400 => (0usize, 0usize),
        DAV1D_PIXEL_LAYOUT_I420 => (1, 1),
        DAV1D_PIXEL_LAYOUT_I422 => (1, 0),
        DAV1D_PIXEL_LAYOUT_I444 => (0, 0),
        _ => return Err(CodecError::DecodeFailed("不支持的 AV1 像素布局".into())),
    };

    let copy_plane = |plane_idx: usize, pw: usize, ph: usize| -> CodecResult<Vec<u16>> {
        let Some(ptr_nonnull) = pic.data[plane_idx] else {
            return Err(CodecError::DecodeFailed("AV1 缺少像素平面".into()));
        };
        let stride_bytes = pic.stride[usize::from(plane_idx != 0)] as isize;
        let mut out = vec![0u16; pw * ph];
        if bpc <= 8 {
            let base = ptr_nonnull.as_ptr() as *const u8;
            for row in 0..ph {
                let src = std::slice::from_raw_parts(base.offset(row as isize * stride_bytes), pw);
                let dst = &mut out[row * pw..(row + 1) * pw];
                for x in 0..pw {
                    dst[x] = src[x] as u16;
                }
            }
        } else {
            let base = ptr_nonnull.as_ptr() as *const u8;
            for row in 0..ph {
                let src = std::slice::from_raw_parts(
                    base.offset(row as isize * stride_bytes) as *const u16,
                    pw,
                );
                out[row * pw..(row + 1) * pw].copy_from_slice(src);
            }
        }
        Ok(out)
    };

    let y = copy_plane(0, w, h)?;
    let (cw, ch, u, v) = if layout == DAV1D_PIXEL_LAYOUT_I400 {
        (0, 0, Vec::new(), Vec::new())
    } else {
        let cw = (w + ss_x) >> ss_x;
        let ch = (h + ss_y) >> ss_y;
        (cw, ch, copy_plane(1, cw, ch)?, copy_plane(2, cw, ch)?)
    };

    Ok(DecodedAv1Plane {
        width: w as u32,
        height: h as u32,
        bpc,
        layout,
        mtrx,
        full_range,
        y,
        u,
        v,
        cw,
        ch,
    })
}

#[inline]
fn yuv_matrix_kr_kb(mtrx: u32) -> (f32, f32) {
    match mtrx {
        DAV1D_MC_BT601 => (0.299, 0.114),
        DAV1D_MC_BT2020_NCL | DAV1D_MC_BT2020_CL => (0.2627, 0.0593),
        DAV1D_MC_BT709 => (0.2126, 0.0722),
        _ => (0.2126, 0.0722),
    }
}

fn av1_plane_to_rgba(
    color: &DecodedAv1Plane,
    alpha: Option<&DecodedAv1Plane>,
    nclx_override: Option<(u16, bool)>,
    premultiplied: bool,
    force_8bit: bool,
) -> PixelBuffer {
    let w = color.width as usize;
    let h = color.height as usize;
    let bpc = color.bpc;
    let max_val = ((1u32 << bpc) - 1) as f32;
    let shift = bpc.saturating_sub(8) as u32;

    let (mtrx, full_range) = if let Some((mc, fr)) = nclx_override {
        let m = if mc == 2 { color.mtrx } else { mc as u32 };
        (m, fr || color.full_range)
    } else {
        (color.mtrx, color.full_range)
    };

    let is_identity = mtrx == DAV1D_MC_IDENTITY && color.layout == DAV1D_PIXEL_LAYOUT_I444;
    let is_mono = color.layout == DAV1D_PIXEL_LAYOUT_I400;
    let (ss_x, ss_y) = match color.layout {
        DAV1D_PIXEL_LAYOUT_I420 => (1usize, 1usize),
        DAV1D_PIXEL_LAYOUT_I422 => (1, 0),
        _ => (0, 0),
    };

    let (kr, kb) = yuv_matrix_kr_kb(mtrx);
    let kg = 1.0 - kr - kb;
    let c_rv = 2.0 * (1.0 - kr);
    let c_bu = 2.0 * (1.0 - kb);
    let c_gu = -2.0 * kb * (1.0 - kb) / kg;
    let c_gv = -2.0 * kr * (1.0 - kr) / kg;

    let y_off = if full_range { 0.0 } else { (16u32 << shift) as f32 };
    let y_scale = if full_range {
        1.0 / max_val
    } else {
        1.0 / ((219u32 << shift) as f32)
    };
    let uv_mid = (128u32 << shift) as f32;
    let uv_scale = if full_range {
        1.0 / max_val
    } else {
        1.0 / ((224u32 << shift) as f32)
    };

    let a_info = alpha.map(|ap| {
        let a_shift = ap.bpc.saturating_sub(8) as u32;
        let a_max = ((1u32 << ap.bpc) - 1) as f32;
        let a_off = if ap.full_range { 0.0 } else { (16u32 << a_shift) as f32 };
        let a_sc = if ap.full_range {
            1.0 / a_max
        } else {
            1.0 / ((219u32 << a_shift) as f32)
        };
        (ap, a_off, a_sc)
    });

    use rayon::prelude::*;
    let cw = color.cw;
    let ch = color.ch;
    let sample_chroma = |plane: &[u16], x: usize, y: usize| -> f32 {
        if ss_x == 0 && ss_y == 0 {
            return plane[y * cw + x] as f32;
        }
        let fx = if ss_x == 1 { ((x as f32) - 0.5).max(0.0) * 0.5 } else { x as f32 };
        let fy = if ss_y == 1 { ((y as f32) - 0.5).max(0.0) * 0.5 } else { y as f32 };
        let x0 = (fx.floor() as usize).min(cw.saturating_sub(1));
        let y0 = (fy.floor() as usize).min(ch.saturating_sub(1));
        let x1 = (x0 + 1).min(cw.saturating_sub(1));
        let y1 = (y0 + 1).min(ch.saturating_sub(1));
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let p00 = plane[y0 * cw + x0] as f32;
        let p10 = plane[y0 * cw + x1] as f32;
        let p01 = plane[y1 * cw + x0] as f32;
        let p11 = plane[y1 * cw + x1] as f32;
        let top = p00 + (p10 - p00) * tx;
        let bot = p01 + (p11 - p01) * tx;
        top + (bot - top) * ty
    };

    let use_16 = bpc > 8 && !force_8bit;
    if use_16 {
        let mut out = vec![65535u16; w * h * 4];
        out.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
            for x in 0..w {
                let idx = y * w + x;
                let (mut r, mut g, mut b) = if is_mono {
                    let lv = ((color.y[idx] as f32 - y_off) * y_scale).clamp(0.0, 1.0);
                    (lv, lv, lv)
                } else if is_identity {
                    // AV1 Identity matrix stores G in plane 0, B in plane 1, R in plane 2
                    let gv = (color.y[idx] as f32 / max_val).clamp(0.0, 1.0);
                    let bv = (color.u[idx] as f32 / max_val).clamp(0.0, 1.0);
                    let rv = (color.v[idx] as f32 / max_val).clamp(0.0, 1.0);
                    (rv, gv, bv)
                } else {
                    let yv = (color.y[idx] as f32 - y_off) * y_scale;
                    let uv = (sample_chroma(&color.u, x, y) - uv_mid) * uv_scale;
                    let vv = (sample_chroma(&color.v, x, y) - uv_mid) * uv_scale;
                    (
                        (yv + c_rv * vv).clamp(0.0, 1.0),
                        (yv + c_gu * uv + c_gv * vv).clamp(0.0, 1.0),
                        (yv + c_bu * uv).clamp(0.0, 1.0),
                    )
                };
                let av = if let Some((ap, a_off, a_sc)) = a_info {
                    let ax = x.min(ap.width as usize - 1);
                    let ay = y.min(ap.height as usize - 1);
                    ((ap.y[ay * ap.width as usize + ax] as f32 - a_off) * a_sc).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                if premultiplied && av > 1e-4 && av < 1.0 {
                    r = (r / av).clamp(0.0, 1.0);
                    g = (g / av).clamp(0.0, 1.0);
                    b = (b / av).clamp(0.0, 1.0);
                }
                let di = x * 4;
                row[di] = (r * 65535.0 + 0.5) as u16;
                row[di + 1] = (g * 65535.0 + 0.5) as u16;
                row[di + 2] = (b * 65535.0 + 0.5) as u16;
                row[di + 3] = (av * 65535.0 + 0.5) as u16;
            }
        });
        PixelBuffer::Rgba16(out)
    } else {
        let mut out = vec![255u8; w * h * 4];
        out.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
            for x in 0..w {
                let idx = y * w + x;
                let (mut r, mut g, mut b) = if is_mono {
                    let lv = ((color.y[idx] as f32 - y_off) * y_scale).clamp(0.0, 1.0);
                    (lv, lv, lv)
                } else if is_identity {
                    let gv = (color.y[idx] as f32 / max_val).clamp(0.0, 1.0);
                    let bv = (color.u[idx] as f32 / max_val).clamp(0.0, 1.0);
                    let rv = (color.v[idx] as f32 / max_val).clamp(0.0, 1.0);
                    (rv, gv, bv)
                } else {
                    let yv = (color.y[idx] as f32 - y_off) * y_scale;
                    let uv = (sample_chroma(&color.u, x, y) - uv_mid) * uv_scale;
                    let vv = (sample_chroma(&color.v, x, y) - uv_mid) * uv_scale;
                    (
                        (yv + c_rv * vv).clamp(0.0, 1.0),
                        (yv + c_gu * uv + c_gv * vv).clamp(0.0, 1.0),
                        (yv + c_bu * uv).clamp(0.0, 1.0),
                    )
                };
                let av = if let Some((ap, a_off, a_sc)) = a_info {
                    let ax = x.min(ap.width as usize - 1);
                    let ay = y.min(ap.height as usize - 1);
                    ((ap.y[ay * ap.width as usize + ax] as f32 - a_off) * a_sc).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                if premultiplied && av > 1e-4 && av < 1.0 {
                    r = (r / av).clamp(0.0, 1.0);
                    g = (g / av).clamp(0.0, 1.0);
                    b = (b / av).clamp(0.0, 1.0);
                }
                let di = x * 4;
                row[di] = (r * 255.0 + 0.5) as u8;
                row[di + 1] = (g * 255.0 + 0.5) as u8;
                row[di + 2] = (b * 255.0 + 0.5) as u8;
                row[di + 3] = (av * 255.0 + 0.5) as u8;
            }
        });
        PixelBuffer::Rgba8(out)
    }
}

fn color_info_to_tag(
    color_info: Option<&ColorInformation>,
    nclx_info: Option<&ColorInformation>,
) -> (Option<Arc<Vec<u8>>>, ColorSpaceTag, Option<(u16, bool)>) {
    let mut icc = None;
    let mut cs = ColorSpaceTag::Srgb;
    let mut nclx_ov = None;

    if let Some(ColorInformation::Nclx {
        color_primaries,
        matrix_coefficients,
        full_range,
        ..
    }) = nclx_info.or(color_info)
    {
        nclx_ov = Some((*matrix_coefficients, *full_range));
        cs = match *color_primaries {
            12 => ColorSpaceTag::DisplayP3,
            9 => ColorSpaceTag::Rec2020,
            _ => ColorSpaceTag::Srgb,
        };
    }
    if let Some(ColorInformation::IccProfile(bytes)) = color_info {
        if !bytes.is_empty() {
            icc = Some(Arc::new(bytes.clone()));
            cs = ColorSpaceTag::EmbeddedIcc;
        }
    }
    (icc, cs, nclx_ov)
}

fn apply_avif_transform(
    frame: &mut FrameImage,
    rot_ccw_deg: u16,
    mirror_axis: Option<u8>,
) {
    // Convert ISOBMFF `irot` (CCW 0/90/180/270) to EXIF orientation (1/8/3/6)
    let exif_rot = match rot_ccw_deg % 360 {
        90 => 8,
        180 => 3,
        270 => 6,
        _ => 1,
    };
    if exif_rot != 1 {
        frame.exif_orientation = exif_rot;
        frame.apply_exif_orientation();
    }
    if let Some(axis) = mirror_axis {
        // ISOBMFF imir: 0 = vertical flip (top-bottom), 1 = horizontal flip (left-right)
        frame.exif_orientation = if axis == 0 { 4 } else { 2 };
        frame.apply_exif_orientation();
    }
}

/// Fast header check: returns true if `data` is an ISO BMFF AVIF/AVIFS container (`avif` or `avis` brand).
pub fn is_avif_or_avis_bytes(data: &[u8]) -> bool {
    if data.len() < 16 || &data[4..8] != b"ftyp" {
        return false;
    }
    let ftyp_len = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let end = ftyp_len.min(data.len()).min(128);
    if end < 12 {
        return false;
    }
    let major = &data[8..12];
    if major == b"avif" || major == b"avis" {
        return true;
    }
    let mut off = 16usize;
    while off + 4 <= end {
        let b = &data[off..off + 4];
        if b == b"avif" || b == b"avis" {
            return true;
        }
        off += 4;
    }
    false
}

/// Pure-Rust AVIF still-image decoder (handles single item, grid-tiled AVIF, alpha, 8/10/12-bit, ICC & nclx).
/// Falls back to decoding Frame 0 of an AVIFS animation track when no standalone primary still item exists.
pub fn decode_avif_still(data: &[u8], want_thumb: bool) -> CodecResult<FrameImage> {
    let parser = match AvifParser::from_bytes(data) {
        Ok(p) => p,
        Err(first_err) => {
            if let Ok(Some(mut seq)) = decode_avif_animation(data, 1, 32 * 1024 * 1024) {
                if let Some(f0) = seq.frames.drain(..1).next() {
                    return Ok(FrameImage {
                        width: f0.width,
                        height: f0.height,
                        full_width: f0.width,
                        full_height: f0.height,
                        pixels: PixelBuffer::Rgba8(f0.rgba),
                        color_space: ColorSpaceTag::Srgb,
                        icc_profile: None,
                        exif_orientation: 1,
                        metrics: FrameMetrics {
                            format_label: "AVIFS".into(),
                            backend_label: "Pure Rust rav1d AVIFS".into(),
                            source_bits: 8,
                            ..Default::default()
                        },
                    });
                }
            }
            return Err(CodecError::DecodeFailed(format!("AVIF 容器解析失败: {first_err}")));
        }
    };
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 4))
        .unwrap_or(2);
    let mut dec = Rav1dCtx::new(threads)?;
    let (icc, cs, nclx_ov) = color_info_to_tag(parser.color_info(), parser.nclx_color_info());
    let premul = parser.premultiplied_alpha();

    let mut frame = if let Some(grid) = parser.grid_config() {
        let rows = grid.rows as usize;
        let cols = grid.columns as usize;
        let tile_count = parser.grid_tile_count();
        if rows == 0 || cols == 0 || tile_count == 0 {
            return Err(CodecError::DecodeFailed("AVIF Grid 参数无效".into()));
        }
        let first_data = parser
            .tile_data(0)
            .map_err(|e| CodecError::DecodeFailed(format!("读取 AVIF Grid 瓦片失败: {e}")))?;
        let first_color = dec.decode_unit(&first_data)?;
        let tw = first_color.width as usize;
        let th = first_color.height as usize;
        let bpc = first_color.bpc;
        let out_w = if grid.output_width > 0 {
            grid.output_width as usize
        } else {
            cols * tw
        };
        let out_h = if grid.output_height > 0 {
            grid.output_height as usize
        } else {
            rows * th
        };
        let use_16 = bpc > 8 && !want_thumb;
        let mut buf8 = if !use_16 { vec![255u8; out_w * out_h * 4] } else { Vec::new() };
        let mut buf16 = if use_16 { vec![65535u16; out_w * out_h * 4] } else { Vec::new() };

        let mut blit_tile = |idx: usize, tile_c: &DecodedAv1Plane, tile_a: Option<&DecodedAv1Plane>| {
            let r = idx / cols;
            let c = idx % cols;
            let ox = c * tw;
            let oy = r * th;
            let pix = av1_plane_to_rgba(tile_c, tile_a, nclx_ov, premul, !use_16);
            let cw = (tile_c.width as usize).min(out_w.saturating_sub(ox));
            let ch = (tile_c.height as usize).min(out_h.saturating_sub(oy));
            let src_w = tile_c.width as usize;
            match pix {
                PixelBuffer::Rgba8(v) => {
                    for y in 0..ch {
                        let s0 = y * src_w * 4;
                        let d0 = ((oy + y) * out_w + ox) * 4;
                        buf8[d0..d0 + cw * 4].copy_from_slice(&v[s0..s0 + cw * 4]);
                    }
                }
                PixelBuffer::Rgba16(v) => {
                    for y in 0..ch {
                        let s0 = y * src_w * 4;
                        let d0 = ((oy + y) * out_w + ox) * 4;
                        buf16[d0..d0 + cw * 4].copy_from_slice(&v[s0..s0 + cw * 4]);
                    }
                }
                _ => {}
            }
        };

        blit_tile(0, &first_color, None);

        for ti in 1..tile_count.min(rows * cols) {
            if let Ok(td) = parser.tile_data(ti) {
                if let Ok(tc) = dec.decode_unit(&td) {
                    blit_tile(ti, &tc, None);
                }
            }
        }

        // Apply optional full-frame auxiliary alpha plane if present on a tiled grid AVIF
        if let Some(Ok(ab)) = parser.alpha_data() {
            if let Ok(ap) = dec.decode_unit(&ab) {
                let aw = ap.width as usize;
                let ah = ap.height as usize;
                let shift = (ap.bpc.saturating_sub(8)) as u32;
                let max_v = ((1u32 << ap.bpc) - 1).max(1) as f32;
                for y in 0..out_h.min(ah) {
                    for x in 0..out_w.min(aw) {
                        let ai = y * aw + x;
                        let di = (y * out_w + x) * 4;
                        if use_16 {
                            let a16 = ((ap.y[ai] as f32 / max_v).clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
                            buf16[di + 3] = a16;
                        } else {
                            buf8[di + 3] = (ap.y[ai] >> shift).min(255) as u8;
                        }
                    }
                }
            }
        }

        let pixels = if use_16 {
            PixelBuffer::Rgba16(buf16)
        } else {
            PixelBuffer::Rgba8(buf8)
        };
        FrameImage {
            width: out_w as u32,
            height: out_h as u32,
            full_width: out_w as u32,
            full_height: out_h as u32,
            pixels,
            color_space: cs,
            icc_profile: icc,
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: if bpc > 8 {
                    format!("AVIF ({bpc}-bit)")
                } else {
                    "AVIF".into()
                },
                backend_label: "Pure Rust rav1d AVIF".into(),
                source_bits: bpc,
                ..Default::default()
            },
        }
    } else {
        let primary = parser
            .primary_data()
            .map_err(|e| CodecError::DecodeFailed(format!("读取 AVIF 主图像失败: {e}")))?;
        let color = dec.decode_unit(&primary)?;
        let alpha = parser
            .alpha_data()
            .and_then(|r| r.ok())
            .and_then(|ab| dec.decode_unit(&ab).ok());
        let bpc = color.bpc;
        let w = color.width;
        let h = color.height;
        let pixels = av1_plane_to_rgba(&color, alpha.as_ref(), nclx_ov, premul, want_thumb);
        FrameImage {
            width: w,
            height: h,
            full_width: w,
            full_height: h,
            pixels,
            color_space: cs,
            icc_profile: icc,
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: if bpc > 8 {
                    format!("AVIF ({bpc}-bit)")
                } else {
                    "AVIF".into()
                },
                backend_label: "Pure Rust rav1d AVIF".into(),
                source_bits: bpc,
                ..Default::default()
            },
        }
    };

    let rot = parser.rotation().map(|r| r.angle).unwrap_or(0);
    let mir = parser.mirror().map(|m| m.axis);
    apply_avif_transform(&mut frame, rot, mir);
    Ok(frame)
}

/// Pure-Rust animated `.avifs` / `.avif` sequence decoder using `SeekableAnimationParser` + `rav1d`.
pub fn decode_avif_animation(
    data: &[u8],
    max_frames: usize,
    max_bytes: usize,
) -> CodecResult<Option<AnimatedSequence>> {
    let Ok(mut anim) = SeekableAnimationParser::new(
        Cursor::new(data),
        &DecodeConfig::default(),
        &Unstoppable,
    ) else {
        return Ok(None);
    };
    let info = anim.animation_info();
    if info.frame_count <= 1 {
        return Ok(None);
    }

    let (_, _, nclx_ov) = color_info_to_tag(anim.animation_color_info(), anim.animation_nclx_color_info());
    let premul = anim.animation_premultiplied_alpha();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 4))
        .unwrap_or(2);
    let mut color_dec = Rav1dCtx::new(threads)?;
    let mut alpha_dec = if info.has_alpha {
        Some(Rav1dCtx::new(1)?)
    } else {
        None
    };

    let mut frames = Vec::with_capacity(info.frame_count.min(max_frames));
    let mut total_bytes = 0usize;
    for i in 0..info.frame_count.min(max_frames) {
        let Ok(sample) = anim.read_frame(i) else {
            break;
        };
        let Ok(color_plane) = color_dec.decode_unit(&sample.data) else {
            continue;
        };
        let alpha_plane = sample.alpha_data.as_deref().and_then(|ab| {
            alpha_dec.as_mut().and_then(|ad| ad.decode_unit(ab).ok())
        });
        let w = color_plane.width;
        let h = color_plane.height;
        if let PixelBuffer::Rgba8(rgba) =
            av1_plane_to_rgba(&color_plane, alpha_plane.as_ref(), nclx_ov, premul, true)
        {
            total_bytes = total_bytes.saturating_add(rgba.len());
            let delay_ms = (sample.duration_ms.max(16)).min(5000);
            frames.push(AnimFrame {
                width: w,
                height: h,
                rgba,
                delay_ms,
            });
            if total_bytes >= max_bytes {
                break;
            }
        }
    }

    if frames.len() <= 1 {
        return Ok(None);
    }
    Ok(Some(AnimatedSequence {
        frames,
        is_multipage: false,
        label: "AVIFS 动图".into(),
    }))
}

/// Extract raw Annex-B H.266/VVC bitstream from Nokia/ISO BMFF `vvic` `.heif` containers
/// (`vvcC` VPS/SPS/PPS parameter sets + primary item `iloc` extents -> `00 00 00 01` Annex-B NALUs)
/// so `ffmpeg -f vvc` can decode VVC `.heif` images cleanly!
pub fn extract_vvic_annexb(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 32 || &data[4..8] != b"ftyp" {
        return None;
    }
    let ftyp_len = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
    if ftyp_len < 16 || ftyp_len > data.len() {
        return None;
    }
    if !data[8..ftyp_len].windows(4).any(|w| w == b"vvic") {
        return None;
    }

    fn find_box<'a>(mut buf: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
        while buf.len() >= 8 {
            let sz = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
            let (hdr_len, box_len) = if sz == 1 && buf.len() >= 16 {
                let sz64 = u64::from_be_bytes(buf[8..16].try_into().ok()?) as usize;
                (16, sz64)
            } else if sz == 0 {
                (8, buf.len())
            } else {
                (8, sz)
            };
            if box_len < hdr_len || box_len > buf.len() {
                break;
            }
            if &buf[4..8] == tag {
                return Some(&buf[hdr_len..box_len]);
            }
            buf = &buf[box_len..];
        }
        None
    }

    let meta = find_box(data, b"meta")?;
    if meta.len() < 12 {
        return None;
    }
    let meta_body = &meta[4..]; // FullBox version + flags

    // 1. Primary item ID (`pitm`)
    let primary_id: u32 = if let Some(pitm) = find_box(meta_body, b"pitm") {
        if pitm.len() >= 6 && pitm[0] == 0 {
            u16::from_be_bytes([pitm[4], pitm[5]]) as u32
        } else if pitm.len() >= 8 {
            u32::from_be_bytes([pitm[4], pitm[5], pitm[6], pitm[7]])
        } else {
            1
        }
    } else {
        1
    };

    // 2. Parse `vvcC` inside `iprp` -> `ipco` to extract VPS/SPS/PPS NALUs + lengthSizeMinusOne
    let mut out = Vec::new();
    let mut nalu_len_bytes = 4usize;
    if let Some(iprp) = find_box(meta_body, b"iprp") {
        if let Some(ipco) = find_box(iprp, b"ipco") {
            let mut cur = ipco;
            while cur.len() >= 8 {
                let sz = u32::from_be_bytes([cur[0], cur[1], cur[2], cur[3]]) as usize;
                if sz < 8 || sz > cur.len() {
                    break;
                }
                if &cur[4..8] == b"vvcC" && sz > 12 {
                    let v = &cur[8..sz];
                    // ISO/IEC 14496-15 VvcDecoderConfigurationRecord (FullBox: 4-byte version/flags)
                    let p = if v.len() >= 10 { &v[4..] } else { v };
                    if p.len() >= 2 {
                        let b0 = p[0];
                        nalu_len_bytes = (((b0 >> 1) & 0x03) + 1) as usize;
                        // Robustly scan `vvcC` payload for parameter set arrays (NAL types 14=VPS, 15=SPS, 16=PPS, 13=DCI, 17=APS)
                        // Format: num_of_arrays (1B), then each array: [completeness|nalu_type (1B), num_nalus (2B BE if type!=13/14? or 2B), then len(2B BE)+bytes]
                        let mut found = false;
                        for start in (1..p.len().saturating_sub(4)).rev() {
                            let num_arrays = p[start] as usize;
                            if num_arrays == 0 || num_arrays > 8 {
                                continue;
                            }
                            let mut pos = start + 1;
                            let mut tmp = Vec::new();
                            let mut valid = true;
                            for _ in 0..num_arrays {
                                if pos >= p.len() {
                                    valid = false;
                                    break;
                                }
                                let nalu_type = p[pos] & 0x1F;
                                pos += 1;
                                if !matches!(nalu_type, 12..=19 | 23 | 24) {
                                    valid = false;
                                    break;
                                }
                                let num_nalus = if matches!(nalu_type, 13 | 12) {
                                    1usize
                                } else {
                                    if pos + 2 > p.len() {
                                        valid = false;
                                        break;
                                    }
                                    let n = u16::from_be_bytes([p[pos], p[pos + 1]]) as usize;
                                    pos += 2;
                                    n
                                };
                                if num_nalus == 0 || num_nalus > 16 {
                                    valid = false;
                                    break;
                                }
                                for _ in 0..num_nalus {
                                    if pos + 2 > p.len() {
                                        valid = false;
                                        break;
                                    }
                                    let nlen = u16::from_be_bytes([p[pos], p[pos + 1]]) as usize;
                                    pos += 2;
                                    if nlen < 2 || pos + nlen > p.len() {
                                        valid = false;
                                        break;
                                    }
                                    tmp.extend_from_slice(&[0, 0, 0, 1]);
                                    tmp.extend_from_slice(&p[pos..pos + nlen]);
                                    pos += nlen;
                                }
                                if !valid {
                                    break;
                                }
                            }
                            if valid && pos == p.len() && !tmp.is_empty() {
                                out.extend_from_slice(&tmp);
                                found = true;
                                break;
                            }
                        }
                        let _ = found;
                    }
                    break;
                }
                cur = &cur[sz..];
            }
        }
    }

    // 3. Parse `iloc` to find primary item extents in `mdat`
    let iloc = find_box(meta_body, b"iloc")?;
    if iloc.len() < 8 {
        return None;
    }
    let version = iloc[0];
    let offset_size = (iloc[4] >> 4) as usize;
    let length_size = (iloc[4] & 0x0F) as usize;
    let base_offset_size = (iloc[5] >> 4) as usize;
    let index_size = if version == 1 || version == 2 {
        (iloc[5] & 0x0F) as usize
    } else {
        0
    };
    let (item_count, mut pos) = if version < 2 {
        (u16::from_be_bytes([iloc[6], iloc[7]]) as usize, 8usize)
    } else {
        if iloc.len() < 10 {
            return None;
        }
        (u32::from_be_bytes([iloc[6], iloc[7], iloc[8], iloc[9]]) as usize, 10usize)
    };

    let read_uint = |b: &[u8], off: &mut usize, sz: usize| -> Option<u64> {
        if sz == 0 {
            return Some(0);
        }
        if *off + sz > b.len() {
            return None;
        }
        let mut val = 0u64;
        for i in 0..sz {
            val = (val << 8) | (b[*off + i] as u64);
        }
        *off += sz;
        Some(val)
    };

    let mut item_payload = Vec::new();
    for _ in 0..item_count {
        let item_id = if version < 2 {
            read_uint(iloc, &mut pos, 2)? as u32
        } else {
            read_uint(iloc, &mut pos, 4)? as u32
        };
        let construction_method = if version == 1 || version == 2 {
            (read_uint(iloc, &mut pos, 2)? & 0x0F) as u8
        } else {
            0
        };
        let _data_ref_idx = read_uint(iloc, &mut pos, 2)?;
        let base_offset = read_uint(iloc, &mut pos, base_offset_size)?;
        let extent_count = read_uint(iloc, &mut pos, 2)? as usize;
        for _ in 0..extent_count {
            let _idx = read_uint(iloc, &mut pos, index_size)?;
            let ext_off = read_uint(iloc, &mut pos, offset_size)?;
            let ext_len = read_uint(iloc, &mut pos, length_size)?;
            if item_id == primary_id && construction_method == 0 && ext_len > 0 {
                let start = base_offset.saturating_add(ext_off) as usize;
                let end = start.saturating_add(ext_len as usize);
                if end <= data.len() {
                    item_payload.extend_from_slice(&data[start..end]);
                }
            }
        }
        if item_id == primary_id && !item_payload.is_empty() {
            break;
        }
    }

    if item_payload.is_empty() {
        return None;
    }

    // Convert length-prefixed VVC NALUs to Annex-B start codes (`00 00 00 01`)
    let mut p = 0usize;
    while p + nalu_len_bytes <= item_payload.len() {
        let mut nlen = 0usize;
        for i in 0..nalu_len_bytes {
            nlen = (nlen << 8) | (item_payload[p + i] as usize);
        }
        p += nalu_len_bytes;
        if nlen == 0 || p + nlen > item_payload.len() {
            break;
        }
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(&item_payload[p..p + nlen]);
        p += nlen;
    }

    if out.len() > 8 {
        Some(out)
    } else {
        None
    }
}
