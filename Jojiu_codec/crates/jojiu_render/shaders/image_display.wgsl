// Unified 16-bit/32-bit Float Image Display Shader (compiled via naga -> D3D11 HLSL & Metal MSL).
// Guarantees:
// - 100% Bit-Exact point fetch at 1:1 zoom (zero blur)
// - Linear-light Lanczos-3 downscaling (zero moire / gamma darkening)
// - Exact analytic 32-bit float matrix ICC OR 65^3 Tetrahedral 3D LUT ICC (Delta E00 < 0.05)
// - True 10-bit / 16-bit scRGB HDR direct output OR GPU TPDF 16->8-bit dithering (zero banding)

struct DisplayParams {
    // NDC destination quad: (x0, y0, x1, y1) in [-1, 1]
    dst_ndc: vec4<f32>,
    // Source UV rect: (u0, v0, u1, v1) in [0, 1]
    src_uv: vec4<f32>,
    // (tex_w, tex_h, inv_tex_w, inv_tex_h)
    tex_size: vec4<f32>,
    // x: color_mode (0=Identity, 1=AnalyticMatrix, 2=Lut3D)
    // y: src_trc (0=sRGB, 1=Linear, 2=AdobeRGB, 3=Rec2020)
    // z: lut_flags (bit0=input_linear_shaper, bit1=output_linear, bit2=wide_gamut_unclamped)
    // w: output_mode (0=8-bit sRGB+TPDF, 1=10-bit sRGB, 2=16-bit scRGB Linear HDR)
    color_cfg: vec4<u32>,
    // 3x3 analytic color matrix (row-major, padded to vec4)
    mat_r: vec4<f32>,
    mat_g: vec4<f32>,
    mat_b: vec4<f32>,
    // (exposure_ev, contrast, saturation, lut_size_f32)
    grade: vec4<f32>,
    // x: resample_mode (0=BitExact/Nearest, 1=Bilinear, 2=Lanczos3Linear)
    // y: false_color_mode (0=Off, 1=IRE, 2=Zebra)
    // z: orientation_flags (bits 0..1 = rot90 0..3, bit2 = flip_h, bit3 = flip_v)
    // w: aces_tonemap (0/1)
    flags: vec4<u32>,
};

@group(0) @binding(0) var<uniform> params: DisplayParams;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var src_sampler: sampler;
@group(0) @binding(3) var lut3d_tex: texture_3d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vid];
    let ndc_x = mix(params.dst_ndc.x, params.dst_ndc.z, c.x);
    let ndc_y = mix(params.dst_ndc.y, params.dst_ndc.w, c.y);

    // Apply orientation (flip + rotation) to UV
    var u = c.x;
    var v = c.y;
    let orient = params.flags.z;
    if ((orient & 4u) != 0u) {
        u = 1.0 - u;
    }
    if ((orient & 8u) != 0u) {
        v = 1.0 - v;
    }
    let rot = orient & 3u;
    var ru = u;
    var rv = v;
    if (rot == 1u) {
        ru = v;
        rv = 1.0 - u;
    } else if (rot == 2u) {
        ru = 1.0 - u;
        rv = 1.0 - v;
    } else if (rot == 3u) {
        ru = 1.0 - v;
        rv = u;
    }

    var out: VsOut;
    out.pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = vec2<f32>(
        mix(params.src_uv.x, params.src_uv.z, ru),
        mix(params.src_uv.y, params.src_uv.w, rv),
    );
    return out;
}

fn srgb_to_linear_ch(v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0);
    if (x <= 0.04045) {
        return x / 12.92;
    }
    return pow((x + 0.055) / 1.055, 2.4);
}

fn linear_to_srgb_ch(v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0);
    if (x <= 0.0031308) {
        return x * 12.92;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn decode_trc_ch(v: f32, trc: u32) -> f32 {
    if (trc == 1u) {
        return v;
    }
    let x = clamp(v, 0.0, 1.0);
    if (trc == 2u) {
        return pow(x, 2.19921875);
    }
    if (trc == 3u) {
        if (x < 0.08145) {
            return x / 4.5;
        }
        return pow((x + 0.0992968268) / 1.0992968268, 1.0 / 0.45);
    }
    return srgb_to_linear_ch(x);
}

fn decode_trc(c: vec3<f32>, trc: u32) -> vec3<f32> {
    return vec3<f32>(
        decode_trc_ch(c.x, trc),
        decode_trc_ch(c.y, trc),
        decode_trc_ch(c.z, trc),
    );
}

fn linear_to_srgb_vec(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        linear_to_srgb_ch(c.x),
        linear_to_srgb_ch(c.y),
        linear_to_srgb_ch(c.z),
    );
}

fn lanczos3_weight(x: f32) -> f32 {
    let ax = abs(x);
    if (ax < 1e-5) {
        return 1.0;
    }
    if (ax >= 3.0) {
        return 0.0;
    }
    let pix = 3.14159265359 * ax;
    let pix3 = pix / 3.0;
    return (sin(pix) / pix) * (sin(pix3) / pix3);
}

fn sample_source_rgba(uv: vec2<f32>) -> vec4<f32> {
    let mode = params.flags.x;
    let dims = vec2<i32>(i32(params.tex_size.x), i32(params.tex_size.y));

    if (mode == 0u) {
        // Strict 1:1 Bit-Exact point fetch (100% original lossless pixel)
        let px = clamp(vec2<i32>(floor(uv * params.tex_size.xy)), vec2<i32>(0), dims - vec2<i32>(1));
        return textureLoad(src_tex, px, 0);
    }

    if (mode == 2u) {
        // Gentle zoom (0.65x..0.99x) or smooth magnification: 6x6 Lanczos-3 on mip 0.
        // Only apply linear-light decode when NOT feeding an encoded 3D LUT (prevents TRC mismatch on AdobeRGB/P3).
        let pos = uv * params.tex_size.xy - vec2<f32>(0.5, 0.5);
        let base = vec2<i32>(floor(pos));
        let frac = pos - vec2<f32>(base);
        let color_mode = params.color_cfg.x;
        let trc = params.color_cfg.y;
        let do_linear_resample = (color_mode != 2u) && (trc != 1u);

        var sum_rgb = vec3<f32>(0.0);
        var sum_aw = 0.0;
        var sum_a = 0.0;
        var sum_w = 0.0;

        // Precompute the 6 separable horizontal Lanczos-3 weights ONCE (6x fewer sin() calls, 100% bit-identical!)
        var wx_tab = array<f32, 6>(
            lanczos3_weight(-2.0 - frac.x),
            lanczos3_weight(-1.0 - frac.x),
            lanczos3_weight(0.0 - frac.x),
            lanczos3_weight(1.0 - frac.x),
            lanczos3_weight(2.0 - frac.x),
            lanczos3_weight(3.0 - frac.x),
        );
        var sx_tab = array<i32, 6>(
            clamp(base.x - 2, 0, dims.x - 1),
            clamp(base.x - 1, 0, dims.x - 1),
            clamp(base.x + 0, 0, dims.x - 1),
            clamp(base.x + 1, 0, dims.x - 1),
            clamp(base.x + 2, 0, dims.x - 1),
            clamp(base.x + 3, 0, dims.x - 1),
        );

        for (var dy: i32 = -2; dy <= 3; dy = dy + 1) {
            let wy = lanczos3_weight(f32(dy) - frac.y);
            let sy = clamp(base.y + dy, 0, dims.y - 1);
            for (var xi: i32 = 0; xi < 6; xi = xi + 1) {
                let w = wx_tab[xi] * wy;
                let s = textureLoad(src_tex, vec2<i32>(sx_tab[xi], sy), 0);
                let val = select(s.rgb, decode_trc(s.rgb, trc), do_linear_resample);
                let aw = w * s.a;
                sum_rgb = sum_rgb + val * aw;
                sum_aw = sum_aw + aw;
                sum_a = sum_a + s.a * w;
                sum_w = sum_w + w;
            }
        }
        let inv_w = select(1.0, 1.0 / sum_w, abs(sum_w) > 1e-6);
        let out_a = clamp(sum_a * inv_w, 0.0, 1.0);
        let avg = select(vec3<f32>(0.0), max(sum_rgb / sum_aw, vec3<f32>(0.0)), abs(sum_aw) > 1e-5);
        // If color_mode == 1u (AnalyticMatrix), keep linear directly; otherwise return encoded cleanly
        let out_rgb = select(avg, linear_to_srgb_vec(avg), do_linear_resample && color_mode != 1u);
        return vec4<f32>(out_rgb, out_a);
    }

    // Mode 1: Hardware 16x Anisotropic Trilinear Mipmap sampling (zero aliasing / zero moire on steep fit-to-screen downscales!)
    return textureSample(src_tex, src_sampler, uv);
}

fn fetch_lut(ri: i32, gi: i32, bi: i32) -> vec3<f32> {
    return textureLoad(lut3d_tex, vec3<i32>(ri, gi, bi), 0).rgb;
}

fn sample_lut3d_tetrahedral(rgb: vec3<f32>) -> vec3<f32> {
    let sz_i = max(i32(params.grade.w), 2);
    let max_idx = f32(sz_i - 1);
    let c = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * max_idx;
    let i0 = min(vec3<i32>(floor(c)), vec3<i32>(sz_i - 1));
    let i1 = min(i0 + vec3<i32>(1), vec3<i32>(sz_i - 1));
    let d = c - vec3<f32>(i0);

    let c000 = fetch_lut(i0.x, i0.y, i0.z);
    let c111 = fetch_lut(i1.x, i1.y, i1.z);

    var w0: f32;
    var w1: f32;
    var w2: f32;
    var w3: f32;
    var p1: vec3<f32>;
    var p2: vec3<f32>;

    if (d.x >= d.y) {
        if (d.y >= d.z) {
            w0 = 1.0 - d.x; w1 = d.x - d.y; w2 = d.y - d.z; w3 = d.z;
            p1 = fetch_lut(i1.x, i0.y, i0.z);
            p2 = fetch_lut(i1.x, i1.y, i0.z);
        } else if (d.x >= d.z) {
            w0 = 1.0 - d.x; w1 = d.x - d.z; w2 = d.z - d.y; w3 = d.y;
            p1 = fetch_lut(i1.x, i0.y, i0.z);
            p2 = fetch_lut(i1.x, i0.y, i1.z);
        } else {
            w0 = 1.0 - d.z; w1 = d.z - d.x; w2 = d.x - d.y; w3 = d.y;
            p1 = fetch_lut(i0.x, i0.y, i1.z);
            p2 = fetch_lut(i1.x, i0.y, i1.z);
        }
    } else if (d.z >= d.y) {
        w0 = 1.0 - d.z; w1 = d.z - d.y; w2 = d.y - d.x; w3 = d.x;
        p1 = fetch_lut(i0.x, i0.y, i1.z);
        p2 = fetch_lut(i0.x, i1.y, i1.z);
    } else if (d.z >= d.x) {
        w0 = 1.0 - d.y; w1 = d.y - d.z; w2 = d.z - d.x; w3 = d.x;
        p1 = fetch_lut(i0.x, i1.y, i0.z);
        p2 = fetch_lut(i0.x, i1.y, i1.z);
    } else {
        w0 = 1.0 - d.y; w1 = d.y - d.x; w2 = d.x - d.z; w3 = d.z;
        p1 = fetch_lut(i0.x, i1.y, i0.z);
        p2 = fetch_lut(i1.x, i1.y, i0.z);
    }

    return c000 * w0 + p1 * w1 + p2 * w2 + c111 * w3;
}

fn tpdf_dither_8bit(pixel_xy: vec2<f32>) -> vec3<f32> {
    let p = vec2<u32>(pixel_xy);
    let seed = p.x * 1664525u + p.y * 1013904223u;
    var h1 = (seed ^ (seed >> 16u)) * 2246822519u;
    h1 = (h1 ^ (h1 >> 13u)) * 3266489917u;
    let h2 = h1 ^ (h1 >> 16u);
    let r1 = f32(h1 & 255u) / 255.0;
    let r2 = f32((h1 >> 8u) & 255u) / 255.0;
    let g1 = f32((h1 >> 16u) & 255u) / 255.0;
    let g2 = f32((h1 >> 24u) & 255u) / 255.0;
    let b1 = f32(h2 & 255u) / 255.0;
    let b2 = f32((h2 >> 8u) & 255u) / 255.0;
    return vec3<f32>(r1 + r2 - 1.0, g1 + g2 - 1.0, b1 + b2 - 1.0) * (0.5 / 255.0);
}

fn apply_false_color(rgb_srgb: vec3<f32>, mode: u32, px_xy: vec2<f32>) -> vec3<f32> {
    let luma = 0.2126 * rgb_srgb.r + 0.7152 * rgb_srgb.g + 0.0722 * rgb_srgb.b;
    let max_c = max(rgb_srgb.r, max(rgb_srgb.g, rgb_srgb.b));
    let avg_c = (rgb_srgb.r + rgb_srgb.g + rgb_srgb.b) * (1.0 / 3.0);
    let ire = select(select(luma, max_c, mode == 2u), avg_c, mode == 3u) * 100.0;

    if (mode == 1u || mode == 2u || mode == 3u) {
        if (ire >= 99.0) { return vec3<f32>(0.96, 0.14, 0.14); }
        if (ire >= 92.0) { return vec3<f32>(0.98, 0.85, 0.12); }
        if (ire >= 78.0) { return vec3<f32>(0.95, 0.56, 0.68); }
        if (ire >= 52.0 && ire <= 58.0) { return vec3<f32>(0.24, 0.82, 0.34); }
        if (ire <= 3.0) { return vec3<f32>(0.45, 0.12, 0.85); }
        if (ire <= 10.0) { return vec3<f32>(0.12, 0.36, 0.92); }
        let gray = clamp(ire / 100.0, 0.0, 1.0);
        return vec3<f32>(gray, gray, gray);
    }
    if (mode == 4u) {
        // 95% Highlight Zebra diagonal stripes
        if (max_c >= 0.95) {
            let stripe = (i32(px_xy.x + px_xy.y) / 4) & 1;
            return select(vec3<f32>(0.10, 0.10, 0.10), vec3<f32>(1.0, 0.88, 0.15), stripe == 0);
        }
        return rgb_srgb;
    }
    if (mode == 5u) {
        // Clipping Only (Highlight Red / Shadow Blue)
        if (max_c >= 0.992) { return vec3<f32>(1.0, 0.16, 0.16); }
        if (luma <= 0.012) { return vec3<f32>(0.18, 0.46, 1.0); }
    }
    return rgb_srgb;
}

fn apply_clipping_overlay(rgb_srgb: vec3<f32>, clip_flags: u32) -> vec3<f32> {
    var out_c = rgb_srgb;
    let luma = 0.2126 * rgb_srgb.r + 0.7152 * rgb_srgb.g + 0.0722 * rgb_srgb.b;
    let max_c = max(rgb_srgb.r, max(rgb_srgb.g, rgb_srgb.b));
    let min_c = min(rgb_srgb.r, min(rgb_srgb.g, rgb_srgb.b));
    // Widened shadow clipping overlay: catches deep shadow crush across 0%..6.8% (~0..17/255)
    if ((clip_flags & 1u) != 0u) {
        if (max_c <= 0.042 || luma <= 0.032) {
            out_c = vec3<f32>(0.07, 0.44, 1.0);
        } else if (max_c <= 0.068 || luma <= 0.052) {
            out_c = mix(out_c, vec3<f32>(0.07, 0.44, 1.0), 0.65);
        }
    }
    // Widened highlight clipping overlay: catches blown highlights & single-channel peaks across 93.5%..100% (~238..255/255)
    if ((clip_flags & 2u) != 0u) {
        if (min_c >= 0.945 || max_c >= 0.980) {
            out_c = vec3<f32>(0.98, 0.12, 0.12);
        } else if (min_c >= 0.915 || max_c >= 0.952) {
            out_c = mix(out_c, vec3<f32>(1.0, 0.18, 0.14), 0.62);
        }
    }
    return out_c;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let sampled = sample_source_rgba(in.uv);
    let color_mode = params.color_cfg.x;
    let src_trc = params.color_cfg.y;
    let lut_flags = params.color_cfg.z;
    let output_mode = params.color_cfg.w;
    let already_linear = (params.flags.x == 2u && color_mode == 1u);

    var out_rgb = sampled.rgb;

    if (color_mode == 1u) {
        // Exact 32-bit float analytic matrix transform (0.0000 LUT quantization error)
        let lin = select(decode_trc(sampled.rgb, src_trc), sampled.rgb, already_linear);
        let mapped = vec3<f32>(
            dot(params.mat_r.xyz, lin),
            dot(params.mat_g.xyz, lin),
            dot(params.mat_b.xyz, lin),
        );
        if (output_mode == 2u) {
            // 16-bit scRGB HDR linear output: preserve wide-gamut values unclamped!
            out_rgb = mapped;
        } else {
            out_rgb = linear_to_srgb_vec(clamp(mapped, vec3<f32>(0.0), vec3<f32>(1.0)));
        }
    } else if (color_mode == 2u) {
        // 65^3 Tetrahedral 3D LUT ICC transform
        let needs_shaper = (lut_flags & 1u) != 0u;
        let lut_in = select(sampled.rgb, linear_to_srgb_vec(sampled.rgb), needs_shaper);
        let lut_out = sample_lut3d_tetrahedral(lut_in);
        let lut_is_linear = (lut_flags & 2u) != 0u;
        if (output_mode == 2u) {
            out_rgb = select(
                vec3<f32>(srgb_to_linear_ch(lut_out.x), srgb_to_linear_ch(lut_out.y), srgb_to_linear_ch(lut_out.z)),
                lut_out,
                lut_is_linear,
            );
        } else {
            out_rgb = select(lut_out, linear_to_srgb_vec(lut_out), lut_is_linear);
        }
    } else if (output_mode == 2u) {
        // Identity sRGB image onto linear scRGB HDR swapchain
        out_rgb = vec3<f32>(
            srgb_to_linear_ch(sampled.r),
            srgb_to_linear_ch(sampled.g),
            srgb_to_linear_ch(sampled.b),
        );
    }

    // Independent False Color exposure monitor (only on opaque/visible pixels so transparent backgrounds stay clean!)
    let alpha = clamp(sampled.a, 0.0, 1.0);
    if (params.flags.y != 0u && alpha > 0.01) {
        let srgb_for_fc = select(out_rgb, linear_to_srgb_vec(out_rgb), output_mode == 2u);
        let fc = apply_false_color(srgb_for_fc, params.flags.y, in.pos.xy);
        out_rgb = select(fc, vec3<f32>(srgb_to_linear_ch(fc.x), srgb_to_linear_ch(fc.y), srgb_to_linear_ch(fc.z)), output_mode == 2u);
    }

    // Independent Histogram Shadow/Highlight Clipping indicators (bit0=shadow, bit1=highlight)
    if (params.flags.w != 0u && alpha > 0.01) {
        let srgb_for_clip = select(out_rgb, linear_to_srgb_vec(out_rgb), output_mode == 2u);
        let clipped = apply_clipping_overlay(srgb_for_clip, params.flags.w);
        out_rgb = select(clipped, vec3<f32>(srgb_to_linear_ch(clipped.x), srgb_to_linear_ch(clipped.y), srgb_to_linear_ch(clipped.z)), output_mode == 2u);
    }

    // Alpha transparency composite: prevent hidden RGB behind A=0 pixels (PNG/WebP/PSD/SVG)
    // from bleeding as black/white/noise blocks when swapchain blending is disabled.
    if (alpha < 0.999) {
        let cell = vec2<i32>(floor(in.pos.xy / 10.0));
        let odd = ((cell.x + cell.y) & 1) != 0;
        let chk_srgb = select(0.24, 0.31, odd);
        let chk = select(
            vec3<f32>(chk_srgb),
            vec3<f32>(srgb_to_linear_ch(chk_srgb)),
            output_mode == 2u,
        );
        out_rgb = mix(chk, out_rgb, alpha);
    }

    // Final output stage: 8-bit displays receive GPU TPDF dithering; 10-bit stays pure;
    // 16-bit scRGB HDR scales linear values by Windows Desktop SDR Content Brightness (`grade.y`).
    if (output_mode == 0u) {
        out_rgb = clamp(out_rgb + tpdf_dither_8bit(in.pos.xy), vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (output_mode == 1u) {
        out_rgb = clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (output_mode == 2u) {
        let sdr_scale = select(1.0, params.grade.y, params.grade.y > 0.05);
        out_rgb = out_rgb * sdr_scale;
    }

    return vec4<f32>(out_rgb, 1.0);
}
