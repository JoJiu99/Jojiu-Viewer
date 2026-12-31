// ============================================================================
// Jojiu Viewer V2 — Physical Linear-Light GPU Compute Pipeline (WGSL)
// 1. linear_bicubic_grade : Adaptive Area/Box downscale (when scale > 1.25x) OR
//                           Catmull-Rom Bicubic (when upscaling / near 1:1)
//                           in true linear light (sRGB EOTF -> filter -> OETF).
// 2. nv12_linear_to_rgba8 : Reserved BT.709 NV12 pass-through slot.
// ============================================================================

struct LinearGradeParams {
    exposure_gain: f32,
    contrast: f32,
    saturation: f32,
    aces_tonemap: u32,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
};

@group(0) @binding(0) var<uniform> params: LinearGradeParams;
@group(0) @binding(1) var<storage, read> src_pixels: array<u32>;
@group(0) @binding(2) var<storage, read_write> dst_pixels: array<u32>;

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

fn unpack_linear_rgba(packed: u32) -> vec4<f32> {
    let r = f32(packed & 0xFFu) / 255.0;
    let g = f32((packed >> 8u) & 0xFFu) / 255.0;
    let b = f32((packed >> 16u) & 0xFFu) / 255.0;
    let a = f32((packed >> 24u) & 0xFFu) / 255.0;
    return vec4<f32>(srgb_to_linear_ch(r), srgb_to_linear_ch(g), srgb_to_linear_ch(b), a);
}

fn ign_dither(xy: vec2<u32>) -> f32 {
    let f = vec2<f32>(f32(xy.x), f32(xy.y));
    let n = fract(52.9829189 * fract(dot(f, vec2<f32>(0.06711056, 0.00583715))));
    return (n - 0.5) * 0.75;
}

fn pack_srgb_rgba(lin: vec4<f32>, xy: vec2<u32>) -> u32 {
    let d = ign_dither(xy);
    let r = u32(clamp(linear_to_srgb_ch(lin.x) * 255.0 + 0.5 + d, 0.0, 255.0));
    let g = u32(clamp(linear_to_srgb_ch(lin.y) * 255.0 + 0.5 + d, 0.0, 255.0));
    let b = u32(clamp(linear_to_srgb_ch(lin.z) * 255.0 + 0.5 + d, 0.0, 255.0));
    let a = u32(clamp(lin.w * 255.0 + 0.5, 0.0, 255.0));
    return r | (g << 8u) | (b << 16u) | (a << 24u);
}

fn catmull_rom(t: f32) -> f32 {
    let a = abs(t);
    if (a < 1.0) {
        return (1.5 * a - 2.5) * a * a + 1.0;
    }
    if (a < 2.0) {
        return ((-0.5 * a + 2.5) * a - 4.0) * a + 2.0;
    }
    return 0.0;
}

fn sample_linear_clamped(x: i32, y: i32) -> vec4<f32> {
    let cx = u32(clamp(x, 0, i32(params.src_w) - 1));
    let cy = u32(clamp(y, 0, i32(params.src_h) - 1));
    return unpack_linear_rgba(src_pixels[cy * params.src_w + cx]);
}

@compute @workgroup_size(16, 16, 1)
fn linear_bicubic_grade(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.dst_w || gid.y >= params.dst_h) {
        return;
    }

    let scale_x = f32(params.src_w) / f32(params.dst_w);
    let scale_y = f32(params.src_h) / f32(params.dst_h);
    var c = vec4<f32>(0.0);

    if (scale_x > 1.25 || scale_y > 1.25) {
        // Exact full-footprint linear-light area average (ZERO pixel skipping / aliasing!)
        let x0 = f32(gid.x) * scale_x;
        let x1 = f32(gid.x + 1u) * scale_x;
        let y0 = f32(gid.y) * scale_y;
        let y1 = f32(gid.y + 1u) * scale_y;

        let ix0 = i32(floor(x0));
        let ix1 = min(i32(ceil(x1)), i32(params.src_w));
        let iy0 = i32(floor(y0));
        let iy1 = min(i32(ceil(y1)), i32(params.src_h));

        var acc = vec4<f32>(0.0);
        var wsum = 0.0;
        for (var sy: i32 = iy0; sy < iy1; sy = sy + 1) {
            let wy = min(y1, f32(sy + 1)) - max(y0, f32(sy));
            if (wy <= 0.0) { continue; }
            for (var sx: i32 = ix0; sx < ix1; sx = sx + 1) {
                let wx = min(x1, f32(sx + 1)) - max(x0, f32(sx));
                if (wx <= 0.0) { continue; }
                let w = wx * wy;
                acc = acc + sample_linear_clamped(sx, sy) * w;
                wsum = wsum + w;
            }
        }
        c = max(acc / max(wsum, 1e-5), vec4<f32>(0.0));
    } else {
        // Crisp 4x4 Catmull-Rom bicubic for 1:1 / near-native / upscaling
        let fx = (f32(gid.x) + 0.5) * scale_x - 0.5;
        let fy = (f32(gid.y) + 0.5) * scale_y - 0.5;
        let ix = i32(floor(fx));
        let iy = i32(floor(fy));
        let dx = fx - f32(ix);
        let dy = fy - f32(iy);

        var acc = vec4<f32>(0.0);
        var wsum = 0.0;
        for (var j: i32 = -1; j <= 2; j = j + 1) {
            let wy = catmull_rom(f32(j) - dy);
            for (var i: i32 = -1; i <= 2; i = i + 1) {
                let w = catmull_rom(f32(i) - dx) * wy;
                acc = acc + sample_linear_clamped(ix + i, iy + j) * w;
                wsum = wsum + w;
            }
        }
        c = max(acc / max(wsum, 1e-5), vec4<f32>(0.0));
    }

    // Physical linear-light color grading
    var rgb = c.xyz;
    if (abs(params.exposure_gain - 1.0) > 1e-4) {
        rgb = rgb * params.exposure_gain;
    }
    if (abs(params.contrast - 1.0) > 1e-4) {
        rgb = max((rgb - vec3<f32>(0.18)) * params.contrast + vec3<f32>(0.18), vec3<f32>(0.0));
    }
    if (abs(params.saturation - 1.0) > 1e-4) {
        let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
        rgb = max(vec3<f32>(luma) + (rgb - vec3<f32>(luma)) * params.saturation, vec3<f32>(0.0));
    }
    if (params.aces_tonemap != 0u) {
        let x = max(rgb, vec3<f32>(0.0));
        rgb = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    dst_pixels[gid.y * params.dst_w + gid.x] = pack_srgb_rgba(vec4<f32>(rgb, clamp(c.w, 0.0, 1.0)), gid.xy);
}

@compute @workgroup_size(16, 16, 1)
fn nv12_linear_to_rgba8(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.dst_w || gid.y >= params.dst_h) {
        return;
    }
    dst_pixels[gid.y * params.dst_w + gid.x] = src_pixels[gid.y * params.src_w + gid.x];
}
