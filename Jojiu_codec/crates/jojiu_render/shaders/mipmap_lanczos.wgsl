// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九 查看器 / Jojiu Viewer). All rights reserved.
//
// Jojiu Viewer V2.5 — Linear-Light GPU Compute 4x4 Lanczos-2 Mipmap Pyramid Builder.
// Replaces blurry non-linear hardware 2x2 box-filter `GenerateMips` so steep fit-to-screen
// downscaling of 24MP–150MP RAW/JPG/PNG/TIFF stays razor-sharp with zero moire & zero gamma darkening!

struct MipmapParams {
    // [src_w, src_h, dst_w, dst_h]
    dims: vec4<u32>,
    // x: decode_srgb (1 = sRGB-encoded input/output, 0 = already linear-light)
    flags: vec4<u32>,
};

@group(0) @binding(0) var<uniform> params: MipmapParams;
@group(0) @binding(1) var src_mip: texture_2d<f32>;
@group(0) @binding(2) var dst_mip: texture_storage_2d<rgba16float, write>;

fn srgb_to_lin_ch(v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0);
    if (x <= 0.04045) {
        return x / 12.92;
    }
    return pow((x + 0.055) / 1.055, 2.4);
}

fn lin_to_srgb_ch(v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0);
    if (x <= 0.0031308) {
        return x * 12.92;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn lanczos2_w(x: f32) -> f32 {
    let ax = abs(x);
    if (ax < 1e-5) {
        return 1.0;
    }
    if (ax >= 2.0) {
        return 0.0;
    }
    let pix = 3.14159265359 * ax;
    let pix2 = pix * 0.5;
    return (sin(pix) / pix) * (sin(pix2) / pix2);
}

@compute @workgroup_size(16, 16, 1)
fn mipmap_lanczos_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_w = params.dims.z;
    let dst_h = params.dims.w;
    if (gid.x >= dst_w || gid.y >= dst_h) {
        return;
    }

    let src_w = i32(params.dims.x);
    let src_h = i32(params.dims.y);
    let scale_x = f32(params.dims.x) / f32(dst_w);
    let scale_y = f32(params.dims.y) / f32(dst_h);
    let cx = (f32(gid.x) + 0.5) * scale_x - 0.5;
    let cy = (f32(gid.y) + 0.5) * scale_y - 0.5;
    let ix = i32(floor(cx));
    let iy = i32(floor(cy));
    let is_srgb = params.flags.x != 0u;

    var sum_rgb = vec3<f32>(0.0);
    var sum_aw = 0.0;
    var sum_a = 0.0;
    var sum_w = 0.0;

    // 6x6 support in source space (= full Lanczos-2 radius 2.0 in dst space for 2x decimation)
    for (var dy: i32 = -2; dy <= 3; dy = dy + 1) {
        let sy = clamp(iy + dy, 0, src_h - 1);
        let wy = lanczos2_w((f32(iy + dy) - cy) / scale_y);
        if (abs(wy) < 1e-6) {
            continue;
        }
        for (var dx: i32 = -2; dx <= 3; dx = dx + 1) {
            let sx = clamp(ix + dx, 0, src_w - 1);
            let wx = lanczos2_w((f32(ix + dx) - cx) / scale_x);
            let w = wx * wy;
            let s = textureLoad(src_mip, vec2<i32>(sx, sy), 0);
            var rgb = s.rgb;
            if (is_srgb) {
                rgb = vec3<f32>(srgb_to_lin_ch(rgb.x), srgb_to_lin_ch(rgb.y), srgb_to_lin_ch(rgb.z));
            }
            let aw = w * s.a;
            sum_rgb = sum_rgb + rgb * aw;
            sum_aw = sum_aw + aw;
            sum_a = sum_a + s.a * w;
            sum_w = sum_w + w;
        }
    }

    let inv_w = select(1.0, 1.0 / sum_w, abs(sum_w) > 1e-6);
    let out_a = clamp(sum_a * inv_w, 0.0, 1.0);
    var out_rgb = select(vec3<f32>(0.0), sum_rgb / sum_aw, abs(sum_aw) > 1e-5);
    if (is_srgb) {
        out_rgb = vec3<f32>(
            lin_to_srgb_ch(out_rgb.x),
            lin_to_srgb_ch(out_rgb.y),
            lin_to_srgb_ch(out_rgb.z),
        );
    } else {
        out_rgb = max(out_rgb, vec3<f32>(0.0));
    }
    textureStore(dst_mip, vec2<i32>(i32(gid.x), i32(gid.y)), vec4<f32>(out_rgb, out_a));
}
