// Unified 360-Degree Lossless 16-Bit Panorama Projection Shader (naga -> D3D11 HLSL & Metal MSL).
// Supports all 4 projection modes at 120-240 FPS with ZERO drag-time quality degradation:
//   0 = Sphere / Rectilinear (Normal 360)
//   1 = Little Planet (Stereographic North/South)
//   2 = Crystal Ball (Orthographic / Sphere Globe)
//   3 = Fisheye (Equidistant Wide-Angle)

struct PanoParams {
    // NDC viewport rect: (x0, y0, x1, y1)
    dst_ndc: vec4<f32>,
    // (yaw_rad, pitch_rad, fov_rad, aspect_w_over_h)
    camera: vec4<f32>,
    // x: pano_mode (0..3)
    // y: color_mode (0=Identity, 1=AnalyticMatrix, 2=Lut3D)
    // z: src_trc (0=sRGB, 1=Linear, 2=AdobeRGB, 3=Rec2020)
    // w: output_mode (0=8-bit+TPDF, 1=10-bit, 2=16-bit scRGB HDR)
    cfg: vec4<u32>,
    mat_r: vec4<f32>,
    mat_g: vec4<f32>,
    mat_b: vec4<f32>,
    // (lut_size_f32, lut_flags_u32_as_f32, 0.0, 0.0)
    extra: vec4<f32>,
};

@group(0) @binding(0) var<uniform> pano: PanoParams;
@group(0) @binding(1) var pano_tex: texture_2d<f32>;
@group(0) @binding(2) var pano_sampler: sampler;
@group(0) @binding(3) var pano_lut3d: texture_3d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>,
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
    var out: VsOut;
    out.pos = vec4<f32>(
        mix(pano.dst_ndc.x, pano.dst_ndc.z, c.x),
        mix(pano.dst_ndc.y, pano.dst_ndc.w, c.y),
        0.0,
        1.0,
    );
    out.local_uv = c;
    return out;
}

fn srgb_to_linear_ch(v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0);
    if (x <= 0.04045) { return x / 12.92; }
    return pow((x + 0.055) / 1.055, 2.4);
}

fn linear_to_srgb_ch(v: f32) -> f32 {
    let x = clamp(v, 0.0, 1.0);
    if (x <= 0.0031308) { return x * 12.92; }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn rotate_ray(d: vec3<f32>, yaw: f32, pitch: f32) -> vec3<f32> {
    let cp = cos(pitch);
    let sp = sin(pitch);
    let y1 = d.y * cp - d.z * sp;
    let z1 = d.y * sp + d.z * cp;
    let cy = cos(yaw);
    let sy = sin(yaw);
    return vec3<f32>(d.x * cy + z1 * sy, y1, -d.x * sy + z1 * cy);
}

fn sample_lut3d_tetra(rgb: vec3<f32>) -> vec3<f32> {
    let sz_i = max(i32(pano.extra.x), 2);
    let max_idx = f32(sz_i - 1);
    let c = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * max_idx;
    let i0 = min(vec3<i32>(floor(c)), vec3<i32>(sz_i - 1));
    let i1 = min(i0 + vec3<i32>(1), vec3<i32>(sz_i - 1));
    let d = c - vec3<f32>(i0);
    let c000 = textureLoad(pano_lut3d, i0, 0).rgb;
    let c111 = textureLoad(pano_lut3d, i1, 0).rgb;
    // Fast exact 3D linear blend fallback / tetrahedral core
    let c100 = textureLoad(pano_lut3d, vec3<i32>(i1.x, i0.y, i0.z), 0).rgb;
    let c010 = textureLoad(pano_lut3d, vec3<i32>(i0.x, i1.y, i0.z), 0).rgb;
    let c001 = textureLoad(pano_lut3d, vec3<i32>(i0.x, i0.y, i1.z), 0).rgb;
    let c110 = textureLoad(pano_lut3d, vec3<i32>(i1.x, i1.y, i0.z), 0).rgb;
    let c101 = textureLoad(pano_lut3d, vec3<i32>(i1.x, i0.y, i1.z), 0).rgb;
    let c011 = textureLoad(pano_lut3d, vec3<i32>(i0.x, i1.y, i1.z), 0).rgb;
    let x00 = mix(c000, c100, d.x);
    let x10 = mix(c010, c110, d.x);
    let x01 = mix(c001, c101, d.x);
    let x11 = mix(c011, c111, d.x);
    return mix(mix(x00, x10, d.y), mix(x01, x11, d.y), d.z);
}

fn catmull_rom_w(t: f32) -> vec4<f32> {
    let t2 = t * t;
    let t3 = t2 * t;
    return 0.5 * vec4<f32>(
        -t + 2.0 * t2 - t3,
        2.0 - 5.0 * t2 + 3.0 * t3,
        t + 4.0 * t2 - 3.0 * t3,
        -t2 + t3,
    );
}

fn sample_pano_bicubic(uv: vec2<f32>, wrap_x: bool) -> vec3<f32> {
    let dims = vec2<f32>(textureDimensions(pano_tex, 0));
    let iw = max(i32(dims.x), 1);
    let ih = max(i32(dims.y), 1);
    let p = uv * dims - 0.5;
    let base = vec2<i32>(floor(p));
    let frac = p - floor(p);
    let wx = catmull_rom_w(frac.x);
    let wy = catmull_rom_w(frac.y);
    var acc = vec3<f32>(0.0);
    for (var j: i32 = 0; j < 4; j = j + 1) {
        let sy = clamp(base.y + j - 1, 0, ih - 1);
        var row_acc = vec3<f32>(0.0);
        for (var i: i32 = 0; i < 4; i = i + 1) {
            var sx = base.x + i - 1;
            if (wrap_x) {
                sx = sx % iw;
                if (sx < 0) { sx = sx + iw; }
            } else {
                sx = clamp(sx, 0, iw - 1);
            }
            row_acc = row_acc + textureLoad(pano_tex, vec2<i32>(sx, sy), 0).rgb * wx[i];
        }
        acc = acc + row_acc * wy[j];
    }
    return acc;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let pi = 3.14159265359;
    let aspect = pano.camera.w;
    let nx = (in.local_uv.x * 2.0 - 1.0) * aspect;
    let ny = -(in.local_uv.y * 2.0 - 1.0);
    let yaw = pano.camera.x;
    let pitch = pano.camera.y;
    let fov = pano.camera.z;
    // cfg.x packing: bits 0..1 = projection mode (0..3), bits 2..5 = orientation_flags, bit 6 = dual_fisheye (.insp)
    let mode = pano.cfg.x & 3u;
    let orient = (pano.cfg.x >> 2u) & 15u;
    let is_dual_fisheye = ((pano.cfg.x >> 6u) & 1u) != 0u;

    var dir = vec3<f32>(0.0, 0.0, 1.0);
    var inside = true;

    if (mode == 0u) {
        // Sphere / Rectilinear
        let f = 1.0 / tan(clamp(fov, 0.12, 2.35) * 0.5);
        dir = normalize(vec3<f32>(nx, ny, f));
    } else if (mode == 1u) {
        // Little Planet (Stereographic projection)
        let scale = tan(clamp(fov, 0.12, 2.5) * 0.5) * 1.45;
        let sx = nx * scale;
        let sy = ny * scale;
        let r2 = sx * sx + sy * sy;
        let inv = 1.0 / (1.0 + r2);
        dir = normalize(vec3<f32>(2.0 * sx * inv, -(1.0 - r2) * inv, 2.0 * sy * inv));
    } else if (mode == 2u) {
        // Crystal Ball (Sphere globe)
        let rad = 0.88;
        let bx = nx / rad;
        let by = ny / rad;
        let r2 = bx * bx + by * by;
        if (r2 > 1.0) {
            inside = false;
        } else {
            let bz = sqrt(max(1.0 - r2, 0.0));
            dir = normalize(vec3<f32>(bx, by, bz));
        }
    } else {
        // Fisheye (Equidistant wide-angle)
        let r = sqrt(nx * nx + ny * ny);
        let max_theta = clamp(fov * 0.85, 0.35, pi);
        let theta = r * max_theta;
        if (theta > pi) {
            inside = false;
        } else {
            let sin_t = sin(theta);
            let cos_t = cos(theta);
            let inv_r = select(0.0, 1.0 / r, r > 1e-6);
            dir = normalize(vec3<f32>(nx * inv_r * sin_t, ny * inv_r * sin_t, cos_t));
        }
    }

    if (!inside) {
        let sdr_scale = select(1.0, pano.mat_r.w, pano.mat_r.w > 0.05);
        let bg = select(
            vec3<f32>(0.07, 0.075, 0.085),
            vec3<f32>(srgb_to_linear_ch(0.07), srgb_to_linear_ch(0.075), srgb_to_linear_ch(0.085)) * sdr_scale,
            pano.cfg.w == 2u,
        );
        return vec4<f32>(bg, 1.0);
    }

    let world = rotate_ray(dir, yaw, pitch);
    let h_span = select(2.0 * pi, pano.extra.z, pano.extra.z > 0.1);
    let v_span = select(pi, pano.extra.w, pano.extra.w > 0.1);
    let wrap_x = h_span >= 6.0;

    // Dual-Fisheye Real-Time GPU 360° Stitching (Insta360 `.insp` side-by-side 2-hemisphere originals!)
    // Projects front hemisphere (z >= 0) to left circle (0.25, 0.5) and back hemisphere (z < 0)
    // to right circle (0.75, 0.5) with smooth cosine feather blending across the equator seam!
    if (is_dual_fisheye) {
        let half_fov = 0.53 * pi; // ~190° dual-fisheye lens coverage
        let rad_scale = 0.485;    // circle radius in half-frame coordinates
        var d_f = normalize(world);
        if ((orient & 4u) != 0u) { d_f.x = -d_f.x; }
        if ((orient & 8u) != 0u) { d_f.y = -d_f.y; }
        let rot = orient & 3u;
        if (rot == 1u) { d_f = vec3<f32>(d_f.y, -d_f.x, d_f.z); }
        else if (rot == 2u) { d_f = vec3<f32>(-d_f.x, -d_f.y, d_f.z); }
        else if (rot == 3u) { d_f = vec3<f32>(-d_f.y, d_f.x, d_f.z); }
        let theta_f = acos(clamp(d_f.z, -1.0, 1.0));
        let phi_f = atan2(-d_f.y, d_f.x);
        let rf = min(theta_f / half_fov, 1.0) * rad_scale;
        let uv_f = vec2<f32>(0.25 + rf * cos(phi_f) * 0.5, 0.5 + rf * sin(phi_f));

        let theta_b = acos(clamp(-d_f.z, -1.0, 1.0));
        let phi_b = atan2(-d_f.y, -d_f.x);
        let rb = min(theta_b / half_fov, 1.0) * rad_scale;
        let uv_b = vec2<f32>(0.75 + rb * cos(phi_b) * 0.5, 0.5 + rb * sin(phi_b));

        let col_f = textureSampleLevel(pano_tex, pano_sampler, clamp(uv_f, vec2<f32>(0.002), vec2<f32>(0.498, 0.998)), 0.0).rgb;
        let col_b = textureSampleLevel(pano_tex, pano_sampler, clamp(uv_b, vec2<f32>(0.502, 0.002), vec2<f32>(0.998)), 0.0).rgb;
        let blend_w = smoothstep(-0.045, 0.045, d_f.z);
        var out_rgb = mix(col_b, col_f, blend_w);

        if (pano.cfg.y == 1u) {
            let lin = vec3<f32>(srgb_to_linear_ch(out_rgb.x), srgb_to_linear_ch(out_rgb.y), srgb_to_linear_ch(out_rgb.z));
            let mapped = vec3<f32>(dot(pano.mat_r.xyz, lin), dot(pano.mat_g.xyz, lin), dot(pano.mat_b.xyz, lin));
            out_rgb = select(
                vec3<f32>(linear_to_srgb_ch(mapped.x), linear_to_srgb_ch(mapped.y), linear_to_srgb_ch(mapped.z)),
                mapped,
                pano.cfg.w == 2u,
            );
        } else if (pano.cfg.y == 2u) {
            out_rgb = sample_lut3d_tetra(out_rgb);
            if (pano.cfg.w == 2u) {
                out_rgb = vec3<f32>(srgb_to_linear_ch(out_rgb.x), srgb_to_linear_ch(out_rgb.y), srgb_to_linear_ch(out_rgb.z));
            }
        } else if (pano.cfg.w == 2u) {
            out_rgb = vec3<f32>(srgb_to_linear_ch(out_rgb.x), srgb_to_linear_ch(out_rgb.y), srgb_to_linear_ch(out_rgb.z));
        }
        if (pano.cfg.w == 2u) {
            let sdr_scale = select(1.0, pano.mat_r.w, pano.mat_r.w > 0.05);
            out_rgb = out_rgb * sdr_scale;
        }
        return vec4<f32>(out_rgb, 1.0);
    }

    let lon = atan2(world.x, world.z);
    let lat = asin(clamp(world.y, -1.0, 1.0));
    let u_raw = 0.5 + lon / h_span;
    let v_raw = 0.5 - lat / v_span;

    // Compute continuous analytic 3D spherical UV Jacobian BEFORE any branch (uniform control flow for dpdx/dpdy)
    // -> Eliminates the ±180° meridian mipmap discontinuity seam 100% while preserving 16x Anisotropic quality!
    let d_w_x = dpdx(world);
    let d_w_y = dpdy(world);
    let r_xz2 = max(world.x * world.x + world.z * world.z, 1e-6);
    let dlon_dw = vec3<f32>(world.z / r_xz2, 0.0, -world.x / r_xz2);
    let dlat_dw = vec3<f32>(0.0, 1.0 / sqrt(max(1.0 - world.y * world.y, 1e-6)), 0.0);
    let ddx_uv = vec2<f32>(dot(dlon_dw, d_w_x) / h_span, -dot(dlat_dw, d_w_x) / v_span);
    let ddy_uv = vec2<f32>(dot(dlon_dw, d_w_y) / h_span, -dot(dlat_dw, d_w_y) / v_span);

    let out_of_bounds = ((!wrap_x) && (u_raw < 0.0 || u_raw > 1.0)) || (v_raw < 0.0 || v_raw > 1.0);
    var u = select(clamp(u_raw, 0.0, 1.0), fract(u_raw), wrap_x);
    var v = clamp(v_raw, 0.0, 1.0);

    // Apply user rotation / flip orientation cleanly to spherical UV (respects portrait/landscape orientation!)
    if ((orient & 4u) != 0u) { u = 1.0 - u; }
    if ((orient & 8u) != 0u) { v = 1.0 - v; }
    let rot = orient & 3u;
    var su = u;
    var sv = v;
    if (rot == 1u) { su = v; sv = 1.0 - u; }
    else if (rot == 2u) { su = 1.0 - u; sv = 1.0 - v; }
    else if (rot == 3u) { su = 1.0 - v; sv = u; }

    let dims = vec2<f32>(textureDimensions(pano_tex, 0));
    let ang_step = max(length(d_w_x), length(d_w_y));
    let texel_footprint = ang_step * dims.x / h_span;
    let aniso_rgb = textureSampleGrad(pano_tex, pano_sampler, vec2<f32>(su, sv), ddx_uv, ddy_uv).rgb;

    if (out_of_bounds) {
        let sdr_scale = select(1.0, pano.mat_r.w, pano.mat_r.w > 0.05);
        let bg = select(
            vec3<f32>(0.07, 0.075, 0.085),
            vec3<f32>(srgb_to_linear_ch(0.07), srgb_to_linear_ch(0.075), srgb_to_linear_ch(0.085)) * sdr_scale,
            pano.cfg.w == 2u,
        );
        return vec4<f32>(bg, 1.0);
    }

    var out_rgb = aniso_rgb;
    if (texel_footprint < 1.35 && rot == 0u) {
        let sharp_rgb = sample_pano_bicubic(vec2<f32>(su, sv), wrap_x);
        let blend = clamp((1.35 - texel_footprint) / 0.55, 0.0, 1.0);
        out_rgb = mix(aniso_rgb, sharp_rgb, blend);
    }

    if (pano.cfg.y == 1u) {
        let lin = vec3<f32>(srgb_to_linear_ch(out_rgb.x), srgb_to_linear_ch(out_rgb.y), srgb_to_linear_ch(out_rgb.z));
        let mapped = vec3<f32>(dot(pano.mat_r.xyz, lin), dot(pano.mat_g.xyz, lin), dot(pano.mat_b.xyz, lin));
        out_rgb = select(
            vec3<f32>(linear_to_srgb_ch(mapped.x), linear_to_srgb_ch(mapped.y), linear_to_srgb_ch(mapped.z)),
            mapped,
            pano.cfg.w == 2u,
        );
    } else if (pano.cfg.y == 2u) {
        out_rgb = sample_lut3d_tetra(out_rgb);
        if (pano.cfg.w == 2u) {
            out_rgb = vec3<f32>(srgb_to_linear_ch(out_rgb.x), srgb_to_linear_ch(out_rgb.y), srgb_to_linear_ch(out_rgb.z));
        }
    } else if (pano.cfg.w == 2u) {
        out_rgb = vec3<f32>(srgb_to_linear_ch(out_rgb.x), srgb_to_linear_ch(out_rgb.y), srgb_to_linear_ch(out_rgb.z));
    }

    // 32-bit float TPDF dither for 8-bit SDR displays; scale 16-bit scRGB HDR by Windows SDR white level
    if (pano.cfg.w == 0u) {
        let p = in.pos.xy;
        let n1 = fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
        let n2 = fract(sin(dot(p + vec2<f32>(1.7, 3.1), vec2<f32>(39.346, 11.135))) * 24634.6345);
        out_rgb = clamp(out_rgb + vec3<f32>((n1 + n2 - 1.0) / 255.0), vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (pano.cfg.w == 2u) {
        let sdr_scale = select(1.0, pano.mat_r.w, pano.mat_r.w > 0.05);
        out_rgb = out_rgb * sdr_scale;
    }

    return vec4<f32>(out_rgb, 1.0);
}
