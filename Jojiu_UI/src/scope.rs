// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Broadcast-grade 512x256 DaVinci Phosphor Waveform & Commercial-Grade 640x280
//! Lightroom/Capture One Catmull-Rom Additive RGB Histogram (100% Pure-Rust RGBA8 output).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeChannel {
    Rgb,
    Red,
    Green,
    Blue,
    Luma,
}

const WAVE_COLS: usize = 1024;
const WAVE_ROWS: usize = 384;
const HIST_W: usize = 768;
const HIST_H: usize = 320;

#[derive(Clone)]
pub struct ScopeData {
    pub r: [f32; 256],
    pub g: [f32; 256],
    pub b: [f32; 256],
    pub luma: [f32; 256],
    pub shadow_clip: bool,
    pub highlight_clip: bool,
    pub shadow_clip_pct: f32,
    pub highlight_clip_pct: f32,
    pub waveform_ready: bool,
    pub wave_rgba: Vec<u8>,
    pub wave_r_rgba: Vec<u8>,
    pub wave_g_rgba: Vec<u8>,
    pub wave_b_rgba: Vec<u8>,
    pub wave_luma_rgba: Vec<u8>,
}

impl Default for ScopeData {
    fn default() -> Self {
        Self {
            r: [0.0; 256],
            g: [0.0; 256],
            b: [0.0; 256],
            luma: [0.0; 256],
            shadow_clip: false,
            highlight_clip: false,
            shadow_clip_pct: 0.0,
            highlight_clip_pct: 0.0,
            waveform_ready: false,
            wave_rgba: Vec::new(),
            wave_r_rgba: Vec::new(),
            wave_g_rgba: Vec::new(),
            wave_b_rgba: Vec::new(),
            wave_luma_rgba: Vec::new(),
        }
    }
}

/// Commercial-grade perceptual smoothing: Gaussian kernel + soft-percentile normalization
/// so midtone detail stays rich and never gets crushed by a single black/white spike.
fn smooth_and_normalize(raw: &[u32; 256], scale_ref: f32) -> [f32; 256] {
    let mut a = [0.0f32; 256];
    let inv = 1.0_f32 / scale_ref.max(1.0_f32);
    for i in 0..256 {
        let lin = (raw[i] as f32 * inv).min(1.0_f32);
        // Commercial-grade Lightroom / Capture One perceptual tone curve (preserves crisp peak detail)
        a[i] = lin.powf(0.82_f32);
    }
    let mut b = [0.0f32; 256];
    b[0] = a[0] * 0.72 + a[1] * 0.28;
    b[1] = a[0] * 0.22 + a[1] * 0.56 + a[2] * 0.22;
    for i in 2..254 {
        b[i] = a[i - 2] * 0.05
            + a[i - 1] * 0.22
            + a[i] * 0.46
            + a[i + 1] * 0.22
            + a[i + 2] * 0.05;
    }
    b[254] = a[253] * 0.22 + a[254] * 0.56 + a[255] * 0.22;
    b[255] = a[254] * 0.28 + a[255] * 0.72;
    b
}

/// Catmull-Rom cubic spline evaluation for silky-smooth sub-bin histogram curves.
#[inline]
fn catmull_rom(arr: &[f32; 256], fx: f32) -> f32 {
    let i1 = (fx.floor() as isize).clamp(0, 255);
    let t = (fx - i1 as f32).clamp(0.0, 1.0);
    let p0 = arr[(i1 - 1).clamp(0, 255) as usize];
    let p1 = arr[i1 as usize];
    let p2 = arr[(i1 + 1).clamp(0, 255) as usize];
    let p3 = arr[(i1 + 2).clamp(0, 255) as usize];
    let t2 = t * t;
    let t3 = t2 * t;
    let val = 0.5
        * ((2.0 * p1)
            + (-p0 + p2) * t
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
            + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
    val.clamp(0.0, 1.0)
}

/// Draw crisp anti-aliased clipping warning triangle (`▲`) in top-left / top-right corner.
#[allow(dead_code)]
fn draw_clip_triangle(buf: &mut [u8], w: usize, h: usize, cx: f32, cy: f32, r: f32, lit: bool, col: [f32; 3]) {
    let x0 = ((cx - r - 2.0).max(0.0)) as usize;
    let x1 = ((cx + r + 2.0).min((w - 1) as f32)) as usize;
    let y0 = ((cy - r - 2.0).max(0.0)) as usize;
    let y1 = ((cy + r + 2.0).min((h - 1) as f32)) as usize;
    let a_max = if lit { 0.95 } else { 0.28 };
    let (cr, cg, cb) = if lit { (col[0], col[1], col[2]) } else { (155.0, 158.0, 166.0) };

    for y in y0..=y1 {
        let dy = (y as f32 - (cy - r)) / (2.0 * r);
        if !(0.0..=1.0).contains(&dy) {
            continue;
        }
        let half_w = dy * r;
        for x in x0..=x1 {
            let dx = (x as f32 - cx).abs();
            let cov = (half_w - dx + 0.6).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = cov * a_max;
                let o = (y * w + x) * 4;
                buf[o] = (buf[o] as f32 * (1.0 - a) + cr * a) as u8;
                buf[o + 1] = (buf[o + 1] as f32 * (1.0 - a) + cg * a) as u8;
                buf[o + 2] = (buf[o + 2] as f32 * (1.0 - a) + cb * a) as u8;
            }
        }
    }
}

impl ScopeData {
    /// Ultra-fast (< 0.8 ms) histogram-only computation (zero 2.5 MB waveform allocation/blurring!).
    /// Waveform buffers are computed lazily ONLY when `waveform_mode` is actually active.
    #[allow(dead_code)]
    pub fn compute(rgba8: &[u8], width: u32, height: u32) -> Self {
        Self::compute_ex(rgba8, width, height, false)
    }

    /// High-density direct `FrameImage` sampling (up to 1024×512 = 524k real pixels, zero full copy!)
    /// so non-RAW waveforms never suffer coarse 360px thumbnail horizontal stretching.
    #[allow(dead_code)]
    pub fn compute_from_frame(frame: &jojiu_core::FrameImage, with_waveform: bool) -> Self {
        let w = frame.width.max(1);
        let h = frame.height.max(1);
        let max_edge = 1024u32;
        let scale = (max_edge as f32 / w.max(h) as f32).min(1.0);
        let sw = ((w as f32 * scale).round() as u32).max(1);
        let sh = ((h as f32 * scale).round() as u32).max(1);
        let mut buf = vec![255u8; (sw * sh * 4) as usize];
        for dy in 0..sh {
            let sy = ((dy as f32 / sh as f32) * h as f32).min((h - 1) as f32) as u32;
            for dx in 0..sw {
                let sx = ((dx as f32 / sw as f32) * w as f32).min((w - 1) as f32) as u32;
                let si = ((sy * w + sx) * 4) as usize;
                let di = ((dy * sw + dx) * 4) as usize;
                match &frame.pixels {
                    jojiu_core::PixelBuffer::Rgba8(v) => {
                        if si + 3 < v.len() {
                            buf[di..di + 4].copy_from_slice(&v[si..si + 4]);
                        }
                    }
                    jojiu_core::PixelBuffer::Rgba16(v) => {
                        if si + 3 < v.len() {
                            buf[di] = (v[si] >> 8) as u8;
                            buf[di + 1] = (v[si + 1] >> 8) as u8;
                            buf[di + 2] = (v[si + 2] >> 8) as u8;
                        }
                    }
                    jojiu_core::PixelBuffer::RgbaF32(v) => {
                        if si + 3 < v.len() {
                            buf[di] = (v[si].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                            buf[di + 1] = (v[si + 1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                            buf[di + 2] = (v[si + 2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                        }
                    }
                }
            }
        }
        Self::compute_ex(&buf, sw, sh, with_waveform)
    }

    pub fn compute_ex(rgba8: &[u8], width: u32, height: u32, with_waveform: bool) -> Self {
        let mut s = Self::default();
        if width == 0 || height == 0 || rgba8.len() < 4 {
            return s;
        }
        let mut raw_r = [0u32; 256];
        let mut raw_g = [0u32; 256];
        let mut raw_b = [0u32; 256];
        let mut raw_l = [0u32; 256];

        let w = width as usize;
        let h = height as usize;
        let step_x = (w / 768).max(1);
        let step_y = (h / 512).max(1);
        let mut total_samples = 0u32;

        let mut y = 0;
        while y < h {
            let row_base = y * w;
            let mut x = 0;
            while x < w {
                let idx = (row_base + x) * 4;
                if idx + 3 < rgba8.len() {
                    if rgba8[idx + 3] < 16 {
                        x += step_x;
                        continue;
                    }
                    let rv = rgba8[idx];
                    let gv = rgba8[idx + 1];
                    let bv = rgba8[idx + 2];
                    let lv = ((rv as u32 * 54 + gv as u32 * 183 + bv as u32 * 19) >> 8) as u8;
                    raw_r[rv as usize] += 1;
                    raw_g[gv as usize] += 1;
                    raw_b[bv as usize] += 1;
                    raw_l[lv as usize] += 1;
                    total_samples += 1;
                }
                x += step_x;
            }
            y += step_y;
        }

        // Broad, practical photography shadow/highlight clipping detection (0..=10 shadow, 244..=255 highlight)
        let clip_thresh = (total_samples / 600).max(2);
        let sh_cnt: u32 = (0..=10usize).map(|b| (raw_r[b] + raw_g[b] + raw_b[b]) / 3).sum();
        let hi_cnt: u32 = (244..=255usize).map(|b| (raw_r[b] + raw_g[b] + raw_b[b]) / 3).sum();
        s.shadow_clip = total_samples > 0 && sh_cnt >= clip_thresh;
        s.highlight_clip = total_samples > 0 && hi_cnt >= clip_thresh;
        let denom = total_samples.max(1) as f32;
        s.shadow_clip_pct = (sh_cnt as f32 / denom) * 100.0;
        s.highlight_clip_pct = (hi_cnt as f32 / denom) * 100.0;

        let mut peaks: Vec<u32> = Vec::with_capacity(248);
        for i in 4..252 {
            peaks.push(raw_r[i].max(raw_g[i]).max(raw_b[i]));
        }
        peaks.sort_unstable();
        let ref_rgb = peaks.get((peaks.len() * 98) / 100).copied().unwrap_or(1).max(1) as f32 * 1.12;

        let mut lpeaks: Vec<u32> = raw_l[4..252].to_vec();
        lpeaks.sort_unstable();
        let ref_luma = lpeaks.get((lpeaks.len() * 98) / 100).copied().unwrap_or(1).max(1) as f32 * 1.12;

        s.r = smooth_and_normalize(&raw_r, ref_rgb);
        s.g = smooth_and_normalize(&raw_g, ref_rgb);
        s.b = smooth_and_normalize(&raw_b, ref_rgb);
        s.luma = smooth_and_normalize(&raw_l, ref_luma);

        if with_waveform {
            s.ensure_waveform(rgba8, width, height);
        }
        s
    }

    /// Lazily build the 512x256 DaVinci phosphor waveform buffers only when waveform view is active.
    pub fn ensure_waveform(&mut self, rgba8: &[u8], width: u32, height: u32) {
        if self.waveform_ready || width == 0 || height == 0 || rgba8.len() < 4 {
            return;
        }
        let w = width as usize;
        let h = height as usize;
        let step_x = (w / 1536).max(1);
        let step_y = (h / 640).max(1);
        let cells = WAVE_COLS * WAVE_ROWS;
        let mut acc_r = vec![0.0_f32; cells];
        let mut acc_g = vec![0.0_f32; cells];
        let mut acc_b = vec![0.0_f32; cells];
        let mut acc_l = vec![0.0_f32; cells];

        let max_row_f = (WAVE_ROWS - 1) as f32;
        let add_subpixel = |acc: &mut [f32], col: usize, val_u8: u8| {
            let rf = (val_u8 as f32 / 255.0_f32) * max_row_f;
            let r0 = (rf.floor() as usize).min(WAVE_ROWS - 1);
            let r1 = (r0 + 1).min(WAVE_ROWS - 1);
            let frac = rf - r0 as f32;
            let base = col * WAVE_ROWS;
            acc[base + r0] += 1.0_f32 - frac;
            acc[base + r1] += frac;
        };

        let mut y = 0;
        while y < h {
            let row_base = y * w;
            // Sample every single one of the 512 waveform columns seamlessly even when source width < 512!
            if w < WAVE_COLS {
                for col in 0..WAVE_COLS {
                    let fx = (col as f32 / (WAVE_COLS - 1) as f32) * (w.saturating_sub(1)) as f32;
                    let x0 = (fx.floor() as usize).min(w - 1);
                    let x1 = (x0 + 1).min(w - 1);
                    let t = fx - x0 as f32;
                    let i0 = (row_base + x0) * 4;
                    let i1 = (row_base + x1) * 4;
                    if i1 + 2 < rgba8.len() {
                        let rv = (rgba8[i0] as f32 * (1.0 - t) + rgba8[i1] as f32 * t) as u8;
                        let gv = (rgba8[i0 + 1] as f32 * (1.0 - t) + rgba8[i1 + 1] as f32 * t) as u8;
                        let bv = (rgba8[i0 + 2] as f32 * (1.0 - t) + rgba8[i1 + 2] as f32 * t) as u8;
                        let lv = ((rv as u32 * 54 + gv as u32 * 183 + bv as u32 * 19) >> 8) as u8;
                        add_subpixel(&mut acc_r, col, rv);
                        add_subpixel(&mut acc_g, col, gv);
                        add_subpixel(&mut acc_b, col, bv);
                        add_subpixel(&mut acc_l, col, lv);
                    }
                }
            } else {
                let mut x = 0;
                while x < w {
                    let idx = (row_base + x) * 4;
                    if idx + 2 < rgba8.len() {
                        let rv = rgba8[idx];
                        let gv = rgba8[idx + 1];
                        let bv = rgba8[idx + 2];
                        let lv = ((rv as u32 * 54 + gv as u32 * 183 + bv as u32 * 19) >> 8) as u8;
                        let col = (x * WAVE_COLS / w).min(WAVE_COLS - 1);
                        add_subpixel(&mut acc_r, col, rv);
                        add_subpixel(&mut acc_g, col, gv);
                        add_subpixel(&mut acc_b, col, bv);
                        add_subpixel(&mut acc_l, col, lv);
                    }
                    x += step_x;
                }
            }
            y += step_y;
        }

        // Razor-sharp vertical-only micro-AA (ZERO horizontal smear -> crisp Tektronix/DaVinci filaments!)
        let blur_field = |src: &[f32]| -> Vec<f32> {
            let mut dst = vec![0.0_f32; cells];
            for col in 0..WAVE_COLS {
                let base = col * WAVE_ROWS;
                for r in 0..WAVE_ROWS {
                    let r_m1 = r.saturating_sub(1);
                    let r_p1 = (r + 1).min(WAVE_ROWS - 1);
                    dst[base + r] = src[base + r_m1] * 0.14
                        + src[base + r] * 0.72
                        + src[base + r_p1] * 0.14;
                }
            }
            dst
        };

        let br = blur_field(&acc_r);
        let bg = blur_field(&acc_g);
        let bb = blur_field(&acc_b);
        let bl = blur_field(&acc_l);

        // Exact resolution-independent normalization: when `w < WAVE_COLS`, each column samples
        // exactly `col_rows` vertical rows (so 128×72 video & 320×213 photo match 100% in density & glow!).
        let col_rows = ((h + step_y - 1) / step_y).max(1) as f32;
        let samples_per_col = if w < WAVE_COLS {
            col_rows
        } else {
            col_rows * (((w + step_x - 1) / step_x).max(1) as f32 / WAVE_COLS as f32)
        };
        let norm_div = (samples_per_col * 0.024).max(0.22);

        // High-precision DaVinci Resolve / Tektronix broadcast phosphor trace response:
        // Preserves single-pixel fine detail filaments while rendering rich density gradients!
        let map_phosphor = |v: f32| -> f32 {
            let x = (v / norm_div).max(0.0);
            if x < 0.004 {
                return 0.0;
            }
            let soft = ((x - 0.004) / 0.016).clamp(0.0, 1.0);
            let tone = ((1.0 + x * 12.0).ln() / (1.0 + 12.0_f32).ln()).powf(0.76);
            (tone * soft).clamp(0.0, 1.0)
        };

        let len = WAVE_COLS * WAVE_ROWS * 4;
        self.wave_rgba.resize(len, 10);
        self.wave_r_rgba.resize(len, 10);
        self.wave_g_rgba.resize(len, 10);
        self.wave_b_rgba.resize(len, 10);
        self.wave_luma_rgba.resize(len, 10);

        for row in 0..WAVE_ROWS {
            let y_out = WAVE_ROWS - 1 - row;
            // Subtle broadcast IRE graticule lines at 25%, 50%, 75%
            let is_graticule = row == WAVE_ROWS / 4 || row == WAVE_ROWS / 2 || row == (WAVE_ROWS * 3) / 4;
            let grat_add = if is_graticule { 14.0_f32 } else { 0.0_f32 };
            for col in 0..WAVE_COLS {
                let c_idx = col * WAVE_ROWS + row;
                let tr = map_phosphor(br[c_idx]);
                let tg = map_phosphor(bg[c_idx]);
                let tb = map_phosphor(bb[c_idx]);
                let tl = map_phosphor(bl[c_idx]);

                let idx = (y_out * WAVE_COLS + col) * 4;
                let bg_r = 10.0_f32 + grat_add;
                let bg_g = 11.0_f32 + grat_add;
                let bg_b = 14.0_f32 + grat_add * 1.2;

                // Additive broadcast RGB phosphor overlay (R+G=amber, G+B=cyan, R+G+B=crisp silver-white core)
                let core = (tr.min(tg).min(tb)) * 42.0;
                self.wave_rgba[idx] = (bg_r + tr * 238.0 + core).clamp(0.0, 255.0) as u8;
                self.wave_rgba[idx + 1] = (bg_g + tg * 238.0 + core).clamp(0.0, 255.0) as u8;
                self.wave_rgba[idx + 2] = (bg_b + tb * 244.0 + core).clamp(0.0, 255.0) as u8;
                self.wave_rgba[idx + 3] = 255;

                self.wave_r_rgba[idx] = (bg_r + tr * 245.0).clamp(0.0, 255.0) as u8;
                self.wave_r_rgba[idx + 1] = (bg_g + tr * tr * 124.0).clamp(0.0, 255.0) as u8;
                self.wave_r_rgba[idx + 2] = (bg_b + tr * tr * 92.0).clamp(0.0, 255.0) as u8;
                self.wave_r_rgba[idx + 3] = 255;

                self.wave_g_rgba[idx] = (bg_r + tg * tg * 88.0).clamp(0.0, 255.0) as u8;
                self.wave_g_rgba[idx + 1] = (bg_g + tg * 245.0).clamp(0.0, 255.0) as u8;
                self.wave_g_rgba[idx + 2] = (bg_b + tg * tg * 136.0).clamp(0.0, 255.0) as u8;
                self.wave_g_rgba[idx + 3] = 255;

                self.wave_b_rgba[idx] = (bg_r + tb * tb * 102.0).clamp(0.0, 255.0) as u8;
                self.wave_b_rgba[idx + 1] = (bg_g + tb * 176.0).clamp(0.0, 255.0) as u8;
                self.wave_b_rgba[idx + 2] = (bg_b + tb * 245.0).clamp(0.0, 255.0) as u8;
                self.wave_b_rgba[idx + 3] = 255;

                // Subtle broadcast cyan-silver luma phosphor (Tektronix/DaVinci aesthetic)
                self.wave_luma_rgba[idx] = (bg_r + tl * 230.0).clamp(0.0, 255.0) as u8;
                self.wave_luma_rgba[idx + 1] = (bg_g + tl * 238.0).clamp(0.0, 255.0) as u8;
                self.wave_luma_rgba[idx + 2] = (bg_b + tl * 245.0).clamp(0.0, 255.0) as u8;
                self.wave_luma_rgba[idx + 3] = 255;
            }
        }
        self.waveform_ready = true;
    }

    pub fn render_rgba8(&self, channel: ScopeChannel, waveform_mode: bool) -> (u32, u32, Vec<u8>) {
        if waveform_mode {
            let src = match channel {
                ScopeChannel::Rgb => &self.wave_rgba,
                ScopeChannel::Red => &self.wave_r_rgba,
                ScopeChannel::Green => &self.wave_g_rgba,
                ScopeChannel::Blue => &self.wave_b_rgba,
                ScopeChannel::Luma => &self.wave_luma_rgba,
            };
            let mut out = if src.len() == WAVE_COLS * WAVE_ROWS * 4 {
                src.clone()
            } else {
                vec![12u8; WAVE_COLS * WAVE_ROWS * 4]
            };
            // Broadcast 10-step IRE graticule (stronger at 25/50/75 IRE, delicate hairlines at 10/20/30/40/60/70/80/90)
            for ire in (10usize..=90).step_by(10) {
                let y = WAVE_ROWS - 1 - (ire * (WAVE_ROWS - 1) / 100);
                let major = ire == 50;
                for x in 0..WAVE_COLS {
                    if major || (x / 4) % 2 == 0 {
                        let o = (y * WAVE_COLS + x) * 4;
                        let boost = if major { 30u8 } else { 16u8 };
                        out[o] = out[o].saturating_add(boost);
                        out[o + 1] = out[o + 1].saturating_add(boost + 4);
                        out[o + 2] = out[o + 2].saturating_add(boost + 8);
                    }
                }
            }
            for &ire in &[25usize, 75] {
                let y = WAVE_ROWS - 1 - (ire * (WAVE_ROWS - 1) / 100);
                for x in 0..WAVE_COLS {
                    if (x / 6) % 2 == 0 {
                        let o = (y * WAVE_COLS + x) * 4;
                        out[o] = out[o].saturating_add(24);
                        out[o + 1] = out[o + 1].saturating_add(28);
                        out[o + 2] = out[o + 2].saturating_add(34);
                    }
                }
            }
            // Subtle 4-column broadcast horizontal reference lines
            for c in 1..4 {
                let gx = c * WAVE_COLS / 4;
                for y in (0..WAVE_ROWS).step_by(3) {
                    let o = (y * WAVE_COLS + gx) * 4;
                    out[o] = out[o].saturating_add(16);
                    out[o + 1] = out[o + 1].saturating_add(18);
                    out[o + 2] = out[o + 2].saturating_add(22);
                }
            }
            return (WAVE_COLS as u32, WAVE_ROWS as u32, out);
        }

        // Commercial-grade 768x320 Catmull-Rom anti-aliased Lightroom / Capture One studio histogram
        let mut buf = vec![0u8; HIST_W * HIST_H * 4];
        for y in 0..HIST_H {
            let ny = y as f32 / HIST_H as f32;
            let bg_r = (26.0 + ny * 6.0) as u8;
            let bg_g = (27.0 + ny * 6.0) as u8;
            let bg_b = (31.0 + ny * 7.0) as u8;
            for x in 0..HIST_W {
                let o = (y * HIST_W + x) * 4;
                buf[o] = bg_r;
                buf[o + 1] = bg_g;
                buf[o + 2] = bg_b;
                buf[o + 3] = 255;
            }
        }
        // Refined 5-zone tonal vertical hairlines + subtle horizontal reference grid
        for z in 1..5 {
            let gx = z * HIST_W / 5;
            for y in 0..HIST_H {
                let o = (y * HIST_W + gx) * 4;
                buf[o] = 44;
                buf[o + 1] = 46;
                buf[o + 2] = 52;
            }
        }
        for q in 1..4 {
            let gy = q * HIST_H / 4;
            for x in (0..HIST_W).step_by(4) {
                let o = (gy * HIST_W + x) * 4;
                buf[o] = 38;
                buf[o + 1] = 40;
                buf[o + 2] = 46;
            }
        }

        let max_h = (HIST_H - 20) as f32;
        let pad_bottom = 2.0_f32;
        for x in 0..HIST_W {
            let fx = (x as f32 / (HIST_W - 1) as f32) * 255.0;
            let hr = catmull_rom(&self.r, fx) * max_h;
            let hg = catmull_rom(&self.g, fx) * max_h;
            let hb = catmull_rom(&self.b, fx) * max_h;
            let hl = catmull_rom(&self.luma, fx) * max_h;

            for y in 0..HIST_H {
                let row = (HIST_H - 1 - y) as f32 - pad_bottom;
                if row < 0.0 {
                    continue;
                }
                let o = (y * HIST_W + x) * 4;
                let cov = |h: f32| -> f32 { (h - row).clamp(0.0, 1.0) };
                let v_grad = (0.58 + 0.42 * (row / max_h).clamp(0.0, 1.0)).clamp(0.55, 1.0);
                let base_r = buf[o] as f32;
                let base_g = buf[o + 1] as f32;
                let base_b = buf[o + 2] as f32;

                match channel {
                    ScopeChannel::Rgb => {
                        // Pure R / G / B channels ONLY — do NOT draw grayscale Luma inside RGB tab!
                        let cr = cov(hr);
                        let cg = cov(hg);
                        let cb = cov(hb);
                        if cr > 0.0 || cg > 0.0 || cb > 0.0 {
                            let r_c = cr * 232.0;
                            let g_c = cg * 226.0;
                            let b_c = cb * 246.0;
                            let alpha = (cr.max(cg).max(cb) * 0.80 * v_grad).min(0.88);
                            buf[o] = (base_r * (1.0 - alpha) + r_c.min(242.0) * alpha).min(255.0) as u8;
                            buf[o + 1] = (base_g * (1.0 - alpha) + g_c.min(242.0) * alpha).min(255.0) as u8;
                            buf[o + 2] = (base_b * (1.0 - alpha) + b_c.min(248.0) * alpha).min(255.0) as u8;
                        }
                        let stroke_c = |h: f32| -> f32 {
                            if h < 1.2 { 0.0 } else { (1.0 - ((row - h).abs() / 1.35)).clamp(0.0, 1.0) }
                        };
                        let sr = stroke_c(hr);
                        let sg = stroke_c(hg);
                        let sb = stroke_c(hb);
                        if sr > 0.0 {
                            buf[o] = (buf[o] as f32 * (1.0 - sr) + 255.0 * sr) as u8;
                            buf[o + 1] = (buf[o + 1] as f32 * (1.0 - sr * 0.45) + 96.0 * sr * 0.45) as u8;
                            buf[o + 2] = (buf[o + 2] as f32 * (1.0 - sr * 0.45) + 96.0 * sr * 0.45) as u8;
                        }
                        if sg > 0.0 {
                            buf[o] = (buf[o] as f32 * (1.0 - sg * 0.45) + 86.0 * sg * 0.45) as u8;
                            buf[o + 1] = (buf[o + 1] as f32 * (1.0 - sg) + 246.0 * sg) as u8;
                            buf[o + 2] = (buf[o + 2] as f32 * (1.0 - sg * 0.45) + 128.0 * sg * 0.45) as u8;
                        }
                        if sb > 0.0 {
                            buf[o] = (buf[o] as f32 * (1.0 - sb * 0.45) + 104.0 * sb * 0.45) as u8;
                            buf[o + 1] = (buf[o + 1] as f32 * (1.0 - sb * 0.65) + 178.0 * sb * 0.65) as u8;
                            buf[o + 2] = (buf[o + 2] as f32 * (1.0 - sb) + 255.0 * sb) as u8;
                        }
                    }
                    ScopeChannel::Red | ScopeChannel::Green | ScopeChannel::Blue | ScopeChannel::Luma => {
                        let (h_val, fill_c, top_c) = match channel {
                            ScopeChannel::Red => (hr, [224.0, 64.0, 68.0], [255.0, 122.0, 122.0]),
                            ScopeChannel::Green => (hg, [58.0, 206.0, 108.0], [128.0, 250.0, 160.0]),
                            ScopeChannel::Blue => (hb, [70.0, 148.0, 244.0], [140.0, 198.0, 255.0]),
                            _ => (hl, [212.0, 216.0, 224.0], [248.0, 250.0, 255.0]),
                        };
                        let a = cov(h_val) * 0.80 * v_grad;
                        if a > 0.0 {
                            buf[o] = (base_r * (1.0 - a) + fill_c[0] * a) as u8;
                            buf[o + 1] = (base_g * (1.0 - a) + fill_c[1] * a) as u8;
                            buf[o + 2] = (base_b * (1.0 - a) + fill_c[2] * a) as u8;
                        }
                        let st = if h_val < 1.2 { 0.0 } else { (1.0 - ((row - h_val).abs() / 1.35)).clamp(0.0, 1.0) };
                        if st > 0.0 {
                            buf[o] = (buf[o] as f32 * (1.0 - st) + top_c[0] * st) as u8;
                            buf[o + 1] = (buf[o + 1] as f32 * (1.0 - st) + top_c[1] * st) as u8;
                            buf[o + 2] = (buf[o + 2] as f32 * (1.0 - st) + top_c[2] * st) as u8;
                        }
                    }
                }
            }
        }

        // Clipping indicator triangles are rendered as crisp interactive vector polygons in `app.rs`
        // so hover & pinned states respond at 144 FPS with zero bitmap regeneration!
        (HIST_W as u32, HIST_H as u32, buf)
    }
}
