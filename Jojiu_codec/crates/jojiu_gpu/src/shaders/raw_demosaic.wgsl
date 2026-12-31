// Jojiu Viewer V2 — GPU Compute 16-bit RAW Bayer Demosaic & Photographic Color Science Shader
// - Hamilton-Adams directional adaptive green + gradient-weighted R/B interpolation (anti-zipper)
// - Unified scalar smoothstep highlight reconstruction (zero yellow/white ring banding on clipped suns)
// - Accurate photographic linear sRGB + C1-continuous hue-preserving highlight shoulder -> true 16-bit RGBA16!

struct RawDemosaicParams {
    raw_w: u32,
    raw_h: u32,
    crop_x: u32,
    crop_y: u32,
    out_w: u32,
    out_h: u32,
    cfa_packed: u32,
    flags: u32,
    black_levels: vec4<f32>,
    inv_ranges: vec4<f32>,
    wb_gains: vec4<f32>,
    ccm_row0: vec4<f32>,
    ccm_row1: vec4<f32>,
    ccm_row2: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: RawDemosaicParams;
@group(0) @binding(1) var<storage, read> raw_packed: array<u32>;
@group(0) @binding(2) var<storage, read_write> out_rgba: array<u32>;

fn cfa_color(x: i32, y: i32) -> u32 {
    let cell = u32((y & 1) * 2 + (x & 1));
    return (params.cfa_packed >> (cell * 2u)) & 3u;
}

// P0-1: Preserve >1.0 unclamped sensor highlights in floating-point linear space.
fn fetch_norm(ix: i32, iy: i32) -> f32 {
    let x = clamp(ix, 0, i32(params.raw_w) - 1);
    let y = clamp(iy, 0, i32(params.raw_h) - 1);
    let idx = u32(y) * params.raw_w + u32(x);
    let word = raw_packed[idx >> 1u];
    let shift = (idx & 1u) * 16u;
    let raw_v = f32((word >> shift) & 0xFFFFu);
    let cell = u32((y & 1) * 2 + (x & 1));
    let bl = params.black_levels[cell];
    let inv = params.inv_ranges[cell];
    return max((raw_v - bl) * inv, 0.0);
}

fn linear_to_srgb(v: f32) -> f32 {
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

fn filmic_ch(x: f32) -> f32 {
    if (x <= 0.72) {
        return x;
    }
    return 0.72 + 0.28 * tanh((x - 0.72) / 0.28);
}

fn photo_tonemap_to_srgb(lin_rgb: vec3<f32>) -> vec3<f32> {
    let lum = max(dot(lin_rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0);
    let mn = min(lin_rgb.x, min(lin_rgb.y, lin_rgb.z));
    var v = lin_rgb;
    if (mn < 0.0 && lum > 1e-6) {
        let k = lum / (lum - mn);
        v = mix(vec3<f32>(lum), lin_rgb, k);
    }
    v = max(v, vec3<f32>(0.0));
    let ch_mapped = vec3<f32>(filmic_ch(v.x), filmic_ch(v.y), filmic_ch(v.z));
    let mx = max(v.x, max(v.y, v.z));
    var mapped = ch_mapped;
    if (mx > 0.72) {
        let ratio_mapped = v * (filmic_ch(mx) / mx);
        mapped = mix(ch_mapped, ratio_mapped, 0.55);
    }
    let mn_v = min(v.x, min(v.y, v.z));
    if (mx > 1.65 && mn_v > 0.72) {
        let target_mx = filmic_ch(mx);
        let u_mx = clamp((mx - 1.65) / (mx + 1.5), 0.0, 1.0);
        let u_mn = clamp((mn_v - 0.72) / 0.55, 0.0, 1.0);
        let desat = (u_mx * u_mx * (3.0 - 2.0 * u_mx)) * (u_mn * u_mn * (3.0 - 2.0 * u_mn)) * 0.45;
        mapped = mix(mapped, vec3<f32>(target_mx), desat);
    }
    return vec3<f32>(
        linear_to_srgb(mapped.x),
        linear_to_srgb(mapped.y),
        linear_to_srgb(mapped.z),
    );
}

fn reconstruct_highlights(raw_rgb: vec3<f32>, wb_rgb: vec3<f32>) -> vec3<f32> {
    var out = wb_rgb;
    let raw_max = max(raw_rgb.x, max(raw_rgb.y, raw_rgb.z));
    let raw_min = min(raw_rgb.x, min(raw_rgb.y, raw_rgb.z));
    let raw_mid = raw_rgb.x + raw_rgb.y + raw_rgb.z - raw_max - raw_min;

    let sat_g = smootherstep(0.68, 0.96, raw_rgb.y);
    if (sat_g > 0.0) {
        let rb_min = min(out.x, out.z);
        let rb_max = max(out.x, out.z);
        let g_warm_floor = mix(rb_min, rb_max, select(0.15, 0.42, out.x >= out.z));
        let g_target = max(out.y, max(rb_min, g_warm_floor));
        out.y = mix(out.y, g_target, sat_g);
    }

    let t_mid = smootherstep(0.84, 0.992, raw_mid);
    if (t_mid > 0.0) {
        let peak = max(out.x, max(out.y, out.z));
        let lum_wb = dot(out, vec3<f32>(0.25, 0.55, 0.20));
        let neutral_val = mix(lum_wb, peak, 0.85);
        out = mix(out, vec3<f32>(neutral_val), t_mid * 0.92);
    }

    let t_all = smootherstep(0.88, 0.995, raw_min);
    if (t_all > 0.0) {
        let m = max(out.x, max(out.y, out.z));
        out = mix(out, vec3<f32>(m), t_all);
    }
    return out;
}

@compute @workgroup_size(16, 16, 1)
fn demosaic_bayer_hq(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.out_w || gid.y >= params.out_h) {
        return;
    }

    let x = i32(params.crop_x + gid.x);
    let y = i32(params.crop_y + gid.y);
    let c = cfa_color(x, y);

    let C = fetch_norm(x, y);
    let N1 = fetch_norm(x, y - 1);
    let S1 = fetch_norm(x, y + 1);
    let W1 = fetch_norm(x - 1, y);
    let E1 = fetch_norm(x + 1, y);

    let NW = fetch_norm(x - 1, y - 1);
    let NE = fetch_norm(x + 1, y - 1);
    let SW = fetch_norm(x - 1, y + 1);
    let SE = fetch_norm(x + 1, y + 1);

    let N2 = fetch_norm(x, y - 2);
    let S2 = fetch_norm(x, y + 2);
    let W2 = fetch_norm(x - 2, y);
    let E2 = fetch_norm(x + 2, y);

    var r: f32 = 0.0;
    var g: f32 = 0.0;
    var b: f32 = 0.0;

    if (c == 0u || c == 2u) {
        // P0-2: Hamilton-Adams directional weighted green reconstruction
        let gx = 0.5 * (W1 + E1) + 0.25 * (2.0 * C - W2 - E2);
        let gy = 0.5 * (N1 + S1) + 0.25 * (2.0 * C - N2 - S2);
        let dx = abs(W1 - E1) + abs(2.0 * C - W2 - E2);
        let dy = abs(N1 - S1) + abs(2.0 * C - N2 - S2);
        let dx2 = dx * dx;
        let dy2 = dy * dy;
        let g_est = (gx * dy2 + gy * dx2) / (dx2 + dy2 + 1e-6);
        let min_g = min(min(N1, S1), min(W1, E1));
        let max_g = max(max(N1, S1), max(W1, E1));
        g = clamp(g_est, min_g, max_g);

        // Edge-aware 4-corner opposite color (B at R, or R at B) guided by reconstructed green `g`:
        // Corners on the same side of an edge as `g` receive high inverse-squared-gradient weight.
        let d_nw = abs(W1 - g) + abs(N1 - g) + 1e-4;
        let d_ne = abs(E1 - g) + abs(N1 - g) + 1e-4;
        let d_sw = abs(W1 - g) + abs(S1 - g) + 1e-4;
        let d_se = abs(E1 - g) + abs(S1 - g) + 1e-4;
        let w_nw = 1.0 / (d_nw * d_nw);
        let w_ne = 1.0 / (d_ne * d_ne);
        let w_sw = 1.0 / (d_sw * d_sw);
        let w_se = 1.0 / (d_se * d_se);
        let opp_est = (NW * w_nw + NE * w_ne + SW * w_sw + SE * w_se) / (w_nw + w_ne + w_sw + w_se);
        let min_d = min(min(NW, NE), min(SW, SE));
        let max_d = max(max(NW, NE), max(SW, SE));
        let opp = clamp(opp_est, min_d, max_d);

        if (c == 0u) {
            r = C;
            b = opp;
        } else {
            b = C;
            r = opp;
        }
    } else {
        // P0-2: Edge-aware directional R/B at green site (weights each side by |C - G_neighbor2|^2)
        g = C;
        let dw = abs(C - W2) + 1e-4;
        let de = abs(C - E2) + 1e-4;
        let dw2 = dw * dw;
        let de2 = de * de;
        let horiz = clamp(
            ((W1 + 0.5 * (C - W2)) * de2 + (E1 + 0.5 * (C - E2)) * dw2) / (dw2 + de2),
            min(W1, E1),
            max(W1, E1),
        );
        let dn = abs(C - N2) + 1e-4;
        let ds = abs(C - S2) + 1e-4;
        let dn2 = dn * dn;
        let ds2 = ds * ds;
        let vert = clamp(
            ((N1 + 0.5 * (C - N2)) * ds2 + (S1 + 0.5 * (C - S2)) * dn2) / (dn2 + ds2),
            min(N1, S1),
            max(N1, S1),
        );
        let c_east = cfa_color(x + 1, y);
        if (c_east == 0u) {
            r = horiz;
            b = vert;
        } else {
            r = vert;
            b = horiz;
        }
    }

    let raw_rgb = max(vec3<f32>(r, g, b), vec3<f32>(0.0));
    let is_linear_raw = (params.flags & 1u) != 0u;

    var srgb_out: vec3<f32>;
    if (is_linear_raw) {
        // Pure raw sensor data passthrough: no highlight blending, no AgX tone mapping
        srgb_out = vec3<f32>(
            linear_to_srgb(raw_rgb.x),
            linear_to_srgb(raw_rgb.y),
            linear_to_srgb(raw_rgb.z),
        );
    } else {
        // Unclamped WB in floating-point linear space + P1-4 highlight channel reconstruction
        let wb_rgb = vec3<f32>(
            raw_rgb.x * params.wb_gains.x,
            raw_rgb.y * params.wb_gains.y,
            raw_rgb.z * params.wb_gains.z,
        ) * params.wb_gains.w;
        let cam = reconstruct_highlights(raw_rgb, wb_rgb);

        // Unclamped 3x3 Camera RGB -> Linear sRGB matrix (preserves >1.0 scene highlights!)
        var lin = max(vec3<f32>(
            dot(params.ccm_row0.xyz, cam),
            dot(params.ccm_row1.xyz, cam),
            dot(params.ccm_row2.xyz, cam),
        ), vec3<f32>(0.0));

        // Post-CCM anti-magenta highlight guard:
        // When sensor R is clipping (>0.85) and G is bright (>0.52), negative CCM off-diagonals
        // (e.g. -0.3*R on G) can push `lin.g` below `min(lin.r, lin.b)` creating a pink sun halo.
        // Smoothly recover `lin.g` toward `min(lin.r, lin.b)` — zero effect on orange clouds or midtone purples!
        let raw_max = max(raw_rgb.x, max(raw_rgb.y, raw_rgb.z));
        let lin_rb_min = min(lin.x, lin.z);
        if (raw_max > 0.85 && raw_rgb.y > 0.52 && lin.y < lin_rb_min) {
            let ur = clamp((raw_max - 0.85) / 0.15, 0.0, 1.0);
            let ug = clamp((raw_rgb.y - 0.52) / 0.20, 0.0, 1.0);
            let tr = ur * ur * (3.0 - 2.0 * ur);
            let tg = ug * ug * (3.0 - 2.0 * ug);
            lin.y = mix(lin.y, lin_rb_min, tr * tg);
        }

        // Accurate photographic sRGB + C1 highlight shoulder
        srgb_out = photo_tonemap_to_srgb(lin);
    }

    // Output full lossless 16-bit RGBA16 (2 x u32 per pixel = 8 bytes/px, zero 8-bit premature truncation!)
    let sr = u32(clamp(srgb_out.x * 65535.0 + 0.5, 0.0, 65535.0));
    let sg = u32(clamp(srgb_out.y * 65535.0 + 0.5, 0.0, 65535.0));
    let sb = u32(clamp(srgb_out.z * 65535.0 + 0.5, 0.0, 65535.0));

    let out_idx = (gid.y * params.out_w + gid.x) * 2u;
    out_rgba[out_idx] = sr | (sg << 16u);
    out_rgba[out_idx + 1u] = sb | (65535u << 16u);
}
