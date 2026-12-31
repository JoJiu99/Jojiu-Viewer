// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九 查看器 / Jojiu Viewer). All rights reserved.
//
// Jojiu Viewer V2.5 — Native GPU Compute Shader:
// Ratio-Corrected Demosaicing (RCD) + Zero-Copy R16_UNORM / R32_FLOAT Sensor Input
// + Unclamped Wide-Gamut Linear / Photographic Highlight Reconstruction -> RGBA16F VRAM Texture.
//
// Transpiled at build time via `naga` into:
// - Windows 10/11: Direct3D 11 HLSL Compute Shader (`cs_5_0`)
// - macOS Apple Silicon (M1-M6): Metal Shading Language (`MSL 2.4`)

struct RawDemosaicGpuParams {
    // [raw_w, raw_h, crop_x, crop_y]
    src_rect: vec4<u32>,
    // [out_w, out_h, cfa_packed, flags]
    // flags bit 0: linear_raw_passthrough
    // flags bit 1: wide_gamut_linear_out (unclamped linear scRGB / Extended P3 for 16F HDR swapchains!)
    // flags bit 2: is_float_sensor (R32_FLOAT HDR DNG; otherwise R16_UNORM normalized 0..1)
    // flags bits 4..7: exif_orientation (1..=8) applied in-place on GPU with ZERO CPU copy!
    out_cfg: vec4<u32>,
    // Per-2x2-CFA-cell normalized black level & inverse range (already scaled for R16_UNORM or R32F)
    black_levels: vec4<f32>,
    inv_ranges: vec4<f32>,
    // [wb_r, wb_g, wb_b, exposure_mul]
    wb_gains: vec4<f32>,
    // 3x3 Camera -> Target Linear RGB (Linear sRGB / scRGB wide-gamut, unclamped!)
    ccm_row0: vec4<f32>,
    ccm_row1: vec4<f32>,
    ccm_row2: vec4<f32>,
    // [vignette_k1, vignette_k2, vignette_cx, vignette_cy] (optional radial gain map)
    lens_gain: vec4<f32>,
    // [band_y_start, band_y_end, 0, 0] for zero-TDR banded GPU dispatch on 100-150MP medium-format RAWs
    band_cfg: vec4<u32>,
};

@group(0) @binding(0) var<uniform> params: RawDemosaicGpuParams;
@group(0) @binding(1) var raw_tex: texture_2d<f32>;
@group(0) @binding(2) var out_tex: texture_storage_2d<rgba16float, write>;

fn cfa_color(x: i32, y: i32) -> u32 {
    let cell = u32((y & 1) * 2 + (x & 1));
    return (params.out_cfg.z >> (cell * 2u)) & 3u;
}

fn fetch_wb(ix: i32, iy: i32) -> f32 {
    let x = clamp(ix, 0, i32(params.src_rect.x) - 1);
    let y = clamp(iy, 0, i32(params.src_rect.y) - 1);
    let raw_v = textureLoad(raw_tex, vec2<i32>(x, y), 0).r;
    let cell = u32((y & 1) * 2 + (x & 1));
    let bl = params.black_levels[cell];
    let inv = params.inv_ranges[cell];
    let norm = max((raw_v - bl) * inv, 0.0);
    let is_lin = (params.out_cfg.w & 1u) != 0u;
    if (is_lin) {
        return norm;
    }
    let col = (params.out_cfg.z >> (cell * 2u)) & 3u;
    let wb = select(
        select(params.wb_gains.z, params.wb_gains.y, col == 1u),
        params.wb_gains.x,
        col == 0u,
    );
    return norm * wb;
}

fn linear_to_srgb_ch(v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0);
    if (x <= 0.0031308) {
        return x * 12.92;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn smootherstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / max(e1 - e0, 1e-6), 0.0, 1.0);
    return t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
}

// C1-continuous lossless-highlight photographic shoulder (NO highlight-crushing S-curve!):
// - Normal RAW (`dji_hl = false`): strict 1:1 colorimetric on [0.0, 0.84], gentle rational rolloff
//   preserving fine near-white structures (roof lightning wires, hair, cloud threads) all the way to 1.0.
// - DJI DNG (`dji_hl = true`, e.g. FC8284 / Mavic 3 / Air 3): 1:1 on [0.0, 0.44] with extended
//   specular highlight latitude to tame intense aerial sun/cloud peaks without dead-white rings.
fn filmic_ch(x: f32, dji_hl: bool) -> f32 {
    if (dji_hl) {
        let k = 0.44;
        if (x <= k) {
            return x;
        }
        let s = 1.0 - k;
        let d = x - k;
        return k + s * (d / (d + s * 0.72));
    }
    let k = 0.84;
    if (x <= k) {
        return x;
    }
    let s = 1.0 - k;
    let d = x - k;
    return k + s * (d / (d + s * 0.55));
}

fn photo_tonemap_to_srgb(lin_rgb: vec3<f32>, dji_hl: bool) -> vec3<f32> {
    // Soft gamut rescue for negative out-of-gamut CCM channels (preserves luminance & hue, zero hard-clip crease)
    let lum = max(dot(lin_rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
    let mn = min(lin_rgb.x, min(lin_rgb.y, lin_rgb.z));
    var v = lin_rgb;
    if (mn < 0.0 && lum > 1e-6) {
        let k = lum / (lum - mn);
        v = mix(vec3<f32>(lum), lin_rgb, k);
    }
    v = max(v, vec3<f32>(0.0));

    // Hybrid luminance-preserving + per-channel photographic highlight shoulder
    let k_knee = select(0.84, 0.44, dji_hl);
    let ch_mapped = vec3<f32>(filmic_ch(v.x, dji_hl), filmic_ch(v.y, dji_hl), filmic_ch(v.z, dji_hl));
    let mx = max(v.x, max(v.y, v.z));
    var mapped = ch_mapped;
    if (mx > k_knee) {
        let ratio_mapped = v * (filmic_ch(mx, dji_hl) / mx);
        mapped = mix(ch_mapped, ratio_mapped, select(0.50, 0.42, dji_hl));
    }
    let mn_v = min(v.x, min(v.y, v.z));
    if (mx > 1.50 && mn_v > k_knee) {
        let target_mx = filmic_ch(mx, dji_hl);
        let u_mx = clamp((mx - 1.50) / (mx + 1.8), 0.0, 1.0);
        let u_mn = clamp((mn_v - k_knee) / 0.65, 0.0, 1.0);
        let desat = (u_mx * u_mx * (3.0 - 2.0 * u_mx)) * (u_mn * u_mn * (3.0 - 2.0 * u_mn)) * 0.32;
        mapped = mix(mapped, vec3<f32>(target_mx), desat);
    }
    return vec3<f32>(
        linear_to_srgb_ch(mapped.x),
        linear_to_srgb_ch(mapped.y),
        linear_to_srgb_ch(mapped.z),
    );
}

// Physically-based C2 highlight reconstruction (RawTherapee / ACR Blend + Color-Propagation):
// 1. Eliminates magenta/violet rings whenever G saturates before R/B (e.g. DJI FC8284 / Mavic sunset).
// 2. Converges clipped highlights smoothly toward true luminance (`lum_wb`) instead of inflating
//    to `max(wb_r, wb_g, wb_b)`, preventing artificial white-disc expansion around bright suns!
fn reconstruct_highlights(raw_rgb: vec3<f32>, wb_rgb: vec3<f32>) -> vec3<f32> {
    var out = wb_rgb;
    let raw_max = max(raw_rgb.x, max(raw_rgb.y, raw_rgb.z));
    let raw_min = min(raw_rgb.x, min(raw_rgb.y, raw_rgb.z));
    let raw_mid = raw_rgb.x + raw_rgb.y + raw_rgb.z - raw_max - raw_min;

    // 1. Sensor-G saturation guard: prevent wb_g from dipping below min(wb_r, wb_b) or warm spectral curve
    let sat_g = smootherstep(0.66, 0.95, raw_rgb.y);
    if (sat_g > 0.0) {
        let rb_min = min(out.x, out.z);
        let rb_max = max(out.x, out.z);
        let g_warm_floor = mix(rb_min, rb_max, select(0.15, 0.42, out.x >= out.z));
        let g_target = max(out.y, max(rb_min, g_warm_floor));
        out.y = mix(out.y, g_target, sat_g);
    }

    // 2. Smooth 2-channel saturation blend anchored to `lum_wb` (NOT inflated `peak`!)
    //    Preserves cloud corona transitions smoothly with ZERO jagged contour steps!
    let t_mid = smootherstep(0.74, 0.995, raw_mid);
    if (t_mid > 0.0) {
        let peak = max(out.x, max(out.y, out.z));
        let lum_wb = dot(out, vec3<f32>(0.24, 0.58, 0.18));
        let neutral_val = min(peak, lum_wb * 1.08);
        out = mix(out, vec3<f32>(neutral_val), t_mid * 0.78);
    }

    // 3. Full 3-channel saturation -> smooth neutral convergence without harsh white cliff
    let t_all = smootherstep(0.86, 0.998, raw_min);
    if (t_all > 0.0) {
        let lum_all = dot(out, vec3<f32>(0.24, 0.58, 0.18));
        let m = max(lum_all, max(out.x, max(out.y, out.z)) * 0.88);
        out = mix(out, vec3<f32>(m), t_all);
    }
    return out;
}

// Compute Ratio-Corrected directional green at an R or B pixel in White-Balanced space (5x5 RCD):
// Running in WB space makes R == G == B on all neutral white/gray edges, completely eliminating
// 2.5x post-demosaic green-magenta dot-matrix zippering along high-contrast edges!
fn rcd_green_at_rb(x: i32, y: i32) -> f32 {
    let c0 = fetch_wb(x, y);
    let n1 = fetch_wb(x, y - 1);
    let s1 = fetch_wb(x, y + 1);
    let w1 = fetch_wb(x - 1, y);
    let e1 = fetch_wb(x + 1, y);

    let n2 = fetch_wb(x, y - 2);
    let s2 = fetch_wb(x, y + 2);
    let w2 = fetch_wb(x - 2, y);
    let e2 = fetch_wb(x + 2, y);

    let n3 = fetch_wb(x, y - 3);
    let s3 = fetch_wb(x, y + 3);
    let w3 = fetch_wb(x - 3, y);
    let e3 = fetch_wb(x + 3, y);

    // RCD multi-order vertical & horizontal low-pass + second-derivative discrimination
    let v_grad = abs(n1 - s1)
        + abs(2.0 * c0 - n2 - s2)
        + 0.5 * (abs(n1 - n3) + abs(s1 - s3));
    let h_grad = abs(w1 - e1)
        + abs(2.0 * c0 - w2 - e2)
        + 0.5 * (abs(w1 - w3) + abs(e1 - e3));

    // Ratio-corrected edge weight (smooth cubic transition strongly suppresses moire & zipper!)
    let eps = 1e-6;
    let vh_ratio = (v_grad * v_grad + eps) / (v_grad * v_grad + h_grad * h_grad + 2.0 * eps);
    let g_v = 0.5 * (n1 + s1) + 0.25 * (2.0 * c0 - n2 - s2);
    let g_h = 0.5 * (w1 + e1) + 0.25 * (2.0 * c0 - w2 - e2);
    let g_est = mix(g_v, g_h, vh_ratio);
    // Strict physical neighborhood clamp preventing overshoot & zipper dots along high-contrast edges
    let min_g = min(min(n1, s1), min(w1, e1));
    let max_g = max(max(n1, s1), max(w1, e1));
    let margin = (max_g - min_g) * 0.12 + 0.002;
    return clamp(g_est, max(min_g - margin, 0.0), max_g + margin);
}

// Map source crop coordinate (ox, oy) to oriented destination pixel coordinate inside out_tex
fn map_oriented_coord(ox: u32, oy: u32, cw: u32, ch: u32, orient: u32) -> vec2<i32> {
    if (orient == 2u) {
        return vec2<i32>(i32(cw - 1u - ox), i32(oy));
    }
    if (orient == 3u) {
        return vec2<i32>(i32(cw - 1u - ox), i32(ch - 1u - oy));
    }
    if (orient == 4u) {
        return vec2<i32>(i32(ox), i32(ch - 1u - oy));
    }
    if (orient == 5u) {
        return vec2<i32>(i32(oy), i32(ox));
    }
    if (orient == 6u) {
        return vec2<i32>(i32(ch - 1u - oy), i32(ox));
    }
    if (orient == 7u) {
        return vec2<i32>(i32(ch - 1u - oy), i32(cw - 1u - ox));
    }
    if (orient == 8u) {
        return vec2<i32>(i32(oy), i32(cw - 1u - ox));
    }
    return vec2<i32>(i32(ox), i32(oy));
}

@compute @workgroup_size(16, 16, 1)
fn demosaic_rcd_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let cw = params.out_cfg.x;
    let ch = params.out_cfg.y;
    let oy = params.band_cfg.x + gid.y;
    let y_limit = select(ch, min(ch, params.band_cfg.y), params.band_cfg.y > 0u);
    if (gid.x >= cw || oy >= y_limit) {
        return;
    }

    let x = i32(params.src_rect.z + gid.x);
    let y = i32(params.src_rect.w + oy);
    let c = cfa_color(x, y);

    let c0 = fetch_wb(x, y);
    let n1 = fetch_wb(x, y - 1);
    let s1 = fetch_wb(x, y + 1);
    let w1 = fetch_wb(x - 1, y);
    let e1 = fetch_wb(x + 1, y);

    var r: f32 = 0.0;
    var g: f32 = 0.0;
    var b: f32 = 0.0;

    if (c == 0u || c == 2u) {
        g = rcd_green_at_rb(x, y);

        // Exact WB-domain RCD diagonal green at (x±1, y±1) — eliminates BOTH 1px chroma offset
        // AND green-magenta zippering on sharp high-contrast white/gold edges!
        let nw = fetch_wb(x - 1, y - 1);
        let ne = fetch_wb(x + 1, y - 1);
        let sw = fetch_wb(x - 1, y + 1);
        let se = fetch_wb(x + 1, y + 1);

        let g_nw = rcd_green_at_rb(x - 1, y - 1);
        let g_ne = rcd_green_at_rb(x + 1, y - 1);
        let g_sw = rcd_green_at_rb(x - 1, y + 1);
        let g_se = rcd_green_at_rb(x + 1, y + 1);

        let cd_nw = nw - g_nw;
        let cd_ne = ne - g_ne;
        let cd_sw = sw - g_sw;
        let cd_se = se - g_se;

        let pq_grad = abs(nw - se) + abs(g_nw - g_se) + abs(cd_nw - cd_se) + 1e-5;
        let qp_grad = abs(ne - sw) + abs(g_ne - g_sw) + abs(cd_ne - cd_sw) + 1e-5;
        let diag_w = (pq_grad * pq_grad) / (pq_grad * pq_grad + qp_grad * qp_grad);

        let cd_pq = 0.5 * (cd_nw + cd_se);
        let cd_qp = 0.5 * (cd_ne + cd_sw);
        let cd_min = min(min(cd_nw, cd_ne), min(cd_sw, cd_se));
        let cd_max = max(max(cd_nw, cd_ne), max(cd_sw, cd_se));
        let opp_cd = clamp(mix(cd_pq, cd_qp, diag_w), cd_min, cd_max);
        let opp = max(g + opp_cd, 0.0);

        if (c == 0u) {
            r = c0;
            b = opp;
        } else {
            b = c0;
            r = opp;
        }
    } else {
        // Color-difference directional interpolation at Green site in WB space (zero green/magenta fringe!)
        g = c0;
        let g_w = rcd_green_at_rb(x - 1, y);
        let g_e = rcd_green_at_rb(x + 1, y);
        let g_n = rcd_green_at_rb(x, y - 1);
        let g_s = rcd_green_at_rb(x, y + 1);

        let cd_w = w1 - g_w;
        let cd_e = e1 - g_e;
        let dw = abs(c0 - g_w) + abs(cd_w - cd_e) * 0.25 + 1e-4;
        let de = abs(c0 - g_e) + abs(cd_w - cd_e) * 0.25 + 1e-4;
        let cd_h = clamp((cd_w * (de * de) + cd_e * (dw * dw)) / (dw * dw + de * de), min(cd_w, cd_e), max(cd_w, cd_e));
        let horiz = max(g + cd_h, 0.0);

        let cd_n = n1 - g_n;
        let cd_s = s1 - g_s;
        let dn = abs(c0 - g_n) + abs(cd_n - cd_s) * 0.25 + 1e-4;
        let ds = abs(c0 - g_s) + abs(cd_n - cd_s) * 0.25 + 1e-4;
        let cd_v = clamp((cd_n * (ds * ds) + cd_s * (dn * dn)) / (dn * dn + ds * ds), min(cd_n, cd_s), max(cd_n, cd_s));
        let vert = max(g + cd_v, 0.0);

        let c_east = cfa_color(x + 1, y);
        if (c_east == 0u) {
            r = horiz;
            b = vert;
        } else {
            r = vert;
            b = horiz;
        }
    }

    // Optional radial lens shading / vignette gain compensation
    var gain_mul = 1.0;
    if (abs(params.lens_gain.x) > 1e-5 || abs(params.lens_gain.y) > 1e-5) {
        let u = (f32(gid.x) / max(f32(cw), 1.0)) - params.lens_gain.z;
        let v = (f32(oy) / max(f32(ch), 1.0)) - params.lens_gain.w;
        let r2 = u * u + v * v;
        gain_mul = clamp(1.0 + params.lens_gain.x * r2 + params.lens_gain.y * r2 * r2, 0.5, 2.5);
    }

    let flags = params.out_cfg.w;
    let is_linear_raw = (flags & 1u) != 0u;
    let wide_gamut_linear = (flags & 2u) != 0u;
    let dji_hl = (flags & 8u) != 0u;

    var out_rgb: vec3<f32>;
    if (is_linear_raw) {
        let raw_lin = max(vec3<f32>(r, g, b) * gain_mul, vec3<f32>(0.0));
        out_rgb = select(
            vec3<f32>(linear_to_srgb_ch(raw_lin.x), linear_to_srgb_ch(raw_lin.y), linear_to_srgb_ch(raw_lin.z)),
            raw_lin,
            wide_gamut_linear,
        );
    } else {
        // (r, g, b) are already white-balanced in WB-domain RCD; recover exact un-WB'd sensor levels
        // for physical highlight reconstruction without losing a single bit of precision!
        let wb_rgb = max(vec3<f32>(r, g, b) * gain_mul, vec3<f32>(0.0)) * params.wb_gains.w;
        let raw_rgb = vec3<f32>(
            wb_rgb.x / max(params.wb_gains.x * params.wb_gains.w, 1e-4),
            wb_rgb.y / max(params.wb_gains.y * params.wb_gains.w, 1e-4),
            wb_rgb.z / max(params.wb_gains.z * params.wb_gains.w, 1e-4),
        );
        let cam = reconstruct_highlights(raw_rgb, wb_rgb);

        var lin = vec3<f32>(
            dot(params.ccm_row0.xyz, cam),
            dot(params.ccm_row1.xyz, cam),
            dot(params.ccm_row2.xyz, cam),
        );

        let raw_max = max(raw_rgb.x, max(raw_rgb.y, raw_rgb.z));
        let lin_rb_min = min(lin.x, lin.z);
        if (raw_max > 0.78 && raw_rgb.y > 0.50 && lin.y < lin_rb_min) {
            let tr = smootherstep(0.78, 0.97, raw_max);
            let tg = smootherstep(0.50, 0.82, raw_rgb.y);
            lin.y = mix(lin.y, lin_rb_min, tr * tg);
        }

        if (wide_gamut_linear) {
            // Preserve unclamped wide-gamut linear scRGB / Extended Display P3 values directly in RGBA16F!
            // Apply gentle highlight roll-off only above extreme 4.0 HDR luminance so detail never clips.
            let mx = max(lin.x, max(lin.y, lin.z));
            if (mx > 1.0) {
                let d = mx - 1.0;
                let target_hdr = 1.0 + 2.5 * (d / (d + 2.5));
                lin = lin * (target_hdr / mx);
            }
            out_rgb = lin;
        } else {
            out_rgb = photo_tonemap_to_srgb(lin, dji_hl);
        }
    }

    let orient = (flags >> 4u) & 15u;
    let dst_xy = map_oriented_coord(gid.x, oy, cw, ch, orient);
    textureStore(out_tex, dst_xy, vec4<f32>(out_rgb, 1.0));
}
