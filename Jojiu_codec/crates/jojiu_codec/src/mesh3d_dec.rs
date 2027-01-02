//! Original Zero-Dependency Pure-Rust 3D Mesh Parser & Studio Rasterizer.
//!
//! Natively decodes and renders 3D models for both full preview and filmstrip thumbnails:
//! - `.stl` (Binary STL and ASCII STL)
//! - `.obj` (Wavefront OBJ vertices + fan-triangulated faces)
//! - `.glb` (Binary glTF 2.0: JSON + BIN chunk POSITION & indices extraction)
//! - `.ply` (Stanford PLY ASCII)
//! - `.3mf` (3D Manufacturing Format: ZIP + XML multi-part components, transforms & colors)

use flate2::read::DeflateDecoder;
use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer,
};
use std::collections::HashMap;
use std::io::Read;

#[derive(Clone, Copy)]
struct Vec3(f32, f32, f32);

impl Vec3 {
    #[inline]
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
    #[inline]
    fn cross(self, o: Self) -> Self {
        Self(
            self.1 * o.2 - self.2 * o.1,
            self.2 * o.0 - self.0 * o.2,
            self.0 * o.1 - self.1 * o.0,
        )
    }
    #[inline]
    fn dot(self, o: Self) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    #[inline]
    fn normalize(self) -> Self {
        let len = (self.0 * self.0 + self.1 * self.1 + self.2 * self.2).sqrt();
        if len > 1e-7 {
            Self(self.0 / len, self.1 / len, self.2 / len)
        } else {
            Self(0.0, 1.0, 0.0)
        }
    }
}

struct Tri {
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
    color: Option<[u8; 3]>,
    uv0: [f32; 2],
    uv1: [f32; 2],
    uv2: [f32; 2],
    tex_idx: Option<u16>,
    double_sided: bool,
    unlit: bool,
}

impl Tri {
    #[inline]
    fn plain(v0: Vec3, v1: Vec3, v2: Vec3) -> Self {
        Self {
            v0,
            v1,
            v2,
            color: None,
            uv0: [-1.0, -1.0],
            uv1: [-1.0, -1.0],
            uv2: [-1.0, -1.0],
            tex_idx: None,
            double_sided: true,
            unlit: false,
        }
    }
}

/// Per-material GPU draw batch descriptor for multi-texture & per-material culling/unlit rendering.
#[derive(Clone, Copy, Debug)]
pub struct GpuMesh3dBatch {
    pub start_vertex: u32,
    pub vertex_count: u32,
    pub tex_idx: Option<usize>,
    pub double_sided: bool,
    pub unlit: bool,
}

/// Render options for interactive 3D viewport (wireframe, 18cm×18cm heatbed, two-tone color override).
#[derive(Clone, Copy, Debug, Default)]
pub struct Model3dRenderOpts {
    pub wireframe: bool,
    pub show_heatbed: bool,
    /// Two-tone color `(start_rgb, end_rgb)` (`色 → 色`).
    /// When `Some`, overrides ALL mesh surfaces (including `.3mf` embedded colors!).
    /// When `None`, restores embedded `.3mf` colors or default studio silver.
    pub color_override: Option<([u8; 3], [u8; 3])>,
}

fn parse_stl(data: &[u8]) -> Option<Vec<Tri>> {
    // Try Binary STL first: 80-byte header + 4-byte tri count + 50 bytes per tri
    if data.len() >= 84 {
        let count = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        if count > 0 && count <= 5_000_000 && 84 + count * 50 <= data.len() {
            let mut tris = Vec::with_capacity(count);
            for i in 0..count {
                let off = 84 + i * 50 + 12; // skip 12-byte normal
                let rf = |o: usize| -> f32 {
                    f32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]])
                };
                // STL is conventionally Z-up -> convert to renderer Y-up: (x, z, -y)
                let v = |o: usize| Vec3(rf(o), rf(o + 8), -rf(o + 4));
                tris.push(Tri::plain(v(off), v(off + 12), v(off + 24)));
            }
            return Some(tris);
        }
    }
    // ASCII STL fallback
    let text = std::str::from_utf8(data).ok()?;
    let mut verts = Vec::with_capacity(3);
    let mut tris = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("vertex ") {
            let mut it = rest.split_whitespace();
            if let (Some(x), Some(y), Some(z)) = (it.next(), it.next(), it.next()) {
                if let (Ok(x), Ok(y), Ok(z)) = (x.parse::<f32>(), y.parse::<f32>(), z.parse::<f32>()) {
                    verts.push(Vec3(x, z, -y));
                    if verts.len() == 3 {
                        tris.push(Tri::plain(verts[0], verts[1], verts[2]));
                        verts.clear();
                    }
                }
            }
        }
    }
    if tris.is_empty() { None } else { Some(tris) }
}

fn parse_obj(data: &[u8]) -> Option<Vec<Tri>> {
    let text = std::str::from_utf8(data).ok()?;
    let mut verts: Vec<Vec3> = Vec::new();
    let mut tris: Vec<Tri> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("v ") {
            let mut it = rest.split_whitespace();
            if let (Some(x), Some(y), Some(z)) = (it.next(), it.next(), it.next()) {
                if let (Ok(x), Ok(y), Ok(z)) = (x.parse(), y.parse(), z.parse()) {
                    verts.push(Vec3(x, y, z));
                }
            }
        } else if let Some(rest) = t.strip_prefix("f ") {
            let mut face: Vec<usize> = Vec::new();
            for tok in rest.split_whitespace() {
                let idx_str = tok.split('/').next().unwrap_or("");
                if let Ok(raw) = idx_str.parse::<isize>() {
                    let idx = if raw > 0 {
                        (raw - 1) as usize
                    } else if raw < 0 {
                        verts.len().saturating_sub((-raw) as usize)
                    } else {
                        continue;
                    };
                    if idx < verts.len() {
                        face.push(idx);
                    }
                }
            }
            for i in 1..face.len().saturating_sub(1) {
                tris.push(Tri::plain(verts[face[0]], verts[face[i]], verts[face[i + 1]]));
            }
        }
    }
    if tris.is_empty() { None } else { Some(tris) }
}

/// Minimal zero-dependency JSON value AST for spec-compliant glTF 2.0 `.glb` parsing.
#[allow(dead_code)]
#[derive(Debug, Clone)]
enum GlbJson {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<GlbJson>),
    Obj(Vec<(String, GlbJson)>),
}

impl GlbJson {
    fn as_f64(&self) -> Option<f64> {
        match self {
            GlbJson::Num(v) if v.is_finite() => Some(*v),
            _ => None,
        }
    }
    fn as_usize(&self) -> Option<usize> {
        self.as_f64().and_then(|v| if v >= 0.0 { Some(v as usize) } else { None })
    }
    #[allow(dead_code)]
    fn as_str(&self) -> Option<&str> {
        match self {
            GlbJson::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[GlbJson]> {
        match self {
            GlbJson::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }
    fn get(&self, key: &str) -> Option<&GlbJson> {
        match self {
            GlbJson::Obj(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

struct GlbJsonParser<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> GlbJsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.b.len()
            && matches!(self.b[self.pos], b' ' | b'\t' | b'\r' | b'\n' | 0)
        {
            self.pos += 1;
        }
    }

    fn parse_val(&mut self, depth: usize) -> Option<GlbJson> {
        if depth > 64 {
            return None;
        }
        self.skip_ws();
        let ch = *self.b.get(self.pos)?;
        match ch {
            b'{' => {
                self.pos += 1;
                let mut entries = Vec::new();
                self.skip_ws();
                if self.b.get(self.pos) == Some(&b'}') {
                    self.pos += 1;
                    return Some(GlbJson::Obj(entries));
                }
                loop {
                    self.skip_ws();
                    let key = self.parse_str()?;
                    self.skip_ws();
                    if self.b.get(self.pos) != Some(&b':') {
                        return None;
                    }
                    self.pos += 1;
                    let val = self.parse_val(depth + 1)?;
                    entries.push((key, val));
                    self.skip_ws();
                    match self.b.get(self.pos)? {
                        b',' => self.pos += 1,
                        b'}' => {
                            self.pos += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
                Some(GlbJson::Obj(entries))
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                self.skip_ws();
                if self.b.get(self.pos) == Some(&b']') {
                    self.pos += 1;
                    return Some(GlbJson::Arr(items));
                }
                loop {
                    let val = self.parse_val(depth + 1)?;
                    items.push(val);
                    self.skip_ws();
                    match self.b.get(self.pos)? {
                        b',' => self.pos += 1,
                        b']' => {
                            self.pos += 1;
                            break;
                        }
                        _ => return None,
                    }
                }
                Some(GlbJson::Arr(items))
            }
            b'"' => Some(GlbJson::Str(self.parse_str()?)),
            b't' if self.b.get(self.pos..self.pos + 4) == Some(b"true") => {
                self.pos += 4;
                Some(GlbJson::Bool(true))
            }
            b'f' if self.b.get(self.pos..self.pos + 5) == Some(b"false") => {
                self.pos += 5;
                Some(GlbJson::Bool(false))
            }
            b'n' if self.b.get(self.pos..self.pos + 4) == Some(b"null") => {
                self.pos += 4;
                Some(GlbJson::Null)
            }
            b'-' | b'0'..=b'9' => {
                let start = self.pos;
                while self.pos < self.b.len()
                    && matches!(self.b[self.pos], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    self.pos += 1;
                }
                let s = std::str::from_utf8(&self.b[start..self.pos]).ok()?;
                Some(GlbJson::Num(s.parse::<f64>().ok()?))
            }
            _ => None,
        }
    }

    fn parse_str(&mut self) -> Option<String> {
        if self.b.get(self.pos) != Some(&b'"') {
            return None;
        }
        self.pos += 1;
        let mut raw = Vec::new();
        while self.pos < self.b.len() {
            let ch = self.b[self.pos];
            self.pos += 1;
            match ch {
                b'"' => return Some(String::from_utf8_lossy(&raw).into_owned()),
                b'\\' => {
                    let esc = *self.b.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' => raw.push(b'"'),
                        b'\\' => raw.push(b'\\'),
                        b'/' => raw.push(b'/'),
                        b'n' => raw.push(b'\n'),
                        b'r' => raw.push(b'\r'),
                        b't' => raw.push(b'\t'),
                        b'u' => {
                            if self.pos + 4 <= self.b.len() {
                                if let Ok(hex) = std::str::from_utf8(&self.b[self.pos..self.pos + 4]) {
                                    if let Ok(cp) = u32::from_str_radix(hex, 16) {
                                        if let Some(c) = char::from_u32(cp) {
                                            let mut buf = [0u8; 4];
                                            raw.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                                        }
                                    }
                                }
                                self.pos += 4;
                            }
                        }
                        other => raw.push(other),
                    }
                }
                other => raw.push(other),
            }
        }
        None
    }
}

#[derive(Clone, Copy)]
struct GlbMat4([f32; 16]); // column-major per glTF 2.0 spec

impl GlbMat4 {
    fn identity() -> Self {
        Self([
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ])
    }

    fn mul(self, rhs: Self) -> Self {
        let mut out = [0.0f32; 16];
        for col in 0..4 {
            for row in 0..4 {
                out[col * 4 + row] = self.0[row] * rhs.0[col * 4]
                    + self.0[4 + row] * rhs.0[col * 4 + 1]
                    + self.0[8 + row] * rhs.0[col * 4 + 2]
                    + self.0[12 + row] * rhs.0[col * 4 + 3];
            }
        }
        Self(out)
    }

    fn from_trs(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> Self {
        let qlen = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        let [x, y, z, w] = if qlen > 1e-6 {
            [q[0] / qlen, q[1] / qlen, q[2] / qlen, q[3] / qlen]
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
        let xx = x * x;
        let yy = y * y;
        let zz = z * z;
        let xy = x * y;
        let xz = x * z;
        let yz = y * z;
        let wx = w * x;
        let wy = w * y;
        let wz = w * z;
        Self([
            (1.0 - 2.0 * (yy + zz)) * s[0],
            (2.0 * (xy + wz)) * s[0],
            (2.0 * (xz - wy)) * s[0],
            0.0,
            (2.0 * (xy - wz)) * s[1],
            (1.0 - 2.0 * (xx + zz)) * s[1],
            (2.0 * (yz + wx)) * s[1],
            0.0,
            (2.0 * (xz + wy)) * s[2],
            (2.0 * (yz - wx)) * s[2],
            (1.0 - 2.0 * (xx + yy)) * s[2],
            0.0,
            t[0],
            t[1],
            t[2],
            1.0,
        ])
    }

    fn from_euler_xyz_deg(t: [f32; 3], deg: [f32; 3], s: [f32; 3]) -> Self {
        let (rx, ry, rz) = (deg[0].to_radians(), deg[1].to_radians(), deg[2].to_radians());
        let (sx, cx) = rx.sin_cos();
        let (sy, cy) = ry.sin_cos();
        let (sz, cz) = rz.sin_cos();
        // R = Rz * Ry * Rx (standard FBX Euler XYZ)
        let r00 = cy * cz;
        let r01 = cz * sx * sy - cx * sz;
        let r02 = cx * cz * sy + sx * sz;
        let r10 = cy * sz;
        let r11 = cx * cz + sx * sy * sz;
        let r12 = cx * sy * sz - cz * sx;
        let r20 = -sy;
        let r21 = cy * sx;
        let r22 = cx * cy;
        Self([
            r00 * s[0], r10 * s[0], r20 * s[0], 0.0,
            r01 * s[1], r11 * s[1], r21 * s[1], 0.0,
            r02 * s[2], r12 * s[2], r22 * s[2], 0.0,
            t[0], t[1], t[2], 1.0,
        ])
    }

    fn det3(self) -> f32 {
        let m = self.0;
        m[0] * (m[5] * m[10] - m[9] * m[6])
            - m[4] * (m[1] * m[10] - m[9] * m[2])
            + m[8] * (m[1] * m[6] - m[5] * m[2])
    }

    fn transform_point(self, v: Vec3) -> Vec3 {
        let m = self.0;
        Vec3(
            m[0] * v.0 + m[4] * v.1 + m[8] * v.2 + m[12],
            m[1] * v.0 + m[5] * v.1 + m[9] * v.2 + m[13],
            m[2] * v.0 + m[6] * v.1 + m[10] * v.2 + m[14],
        )
    }
}

fn glb_node_local_mat(node: &GlbJson) -> GlbMat4 {
    if let Some(arr) = node.get("matrix").and_then(|v| v.as_arr()) {
        if arr.len() == 16 {
            let mut m = [0.0f32; 16];
            for (i, v) in arr.iter().enumerate() {
                m[i] = v.as_f64().unwrap_or(0.0) as f32;
            }
            return GlbMat4(m);
        }
    }
    let mut t = [0.0f32; 3];
    if let Some(arr) = node.get("translation").and_then(|v| v.as_arr()) {
        for i in 0..3.min(arr.len()) {
            t[i] = arr[i].as_f64().unwrap_or(0.0) as f32;
        }
    }
    let mut q = [0.0f32, 0.0, 0.0, 1.0];
    if let Some(arr) = node.get("rotation").and_then(|v| v.as_arr()) {
        if arr.len() == 4 {
            for i in 0..4 {
                q[i] = arr[i].as_f64().unwrap_or(q[i] as f64) as f32;
            }
        }
    }
    let mut s = [1.0f32; 3];
    if let Some(arr) = node.get("scale").and_then(|v| v.as_arr()) {
        for i in 0..3.min(arr.len()) {
            s[i] = arr[i].as_f64().unwrap_or(1.0) as f32;
        }
    }
    GlbMat4::from_trs(t, q, s)
}

/// Spec-compliant pure-Rust Binary glTF 2.0 (`.glb`) parser:
/// resolves JSON & BIN chunks, `accessors`, `bufferViews` (with `byteStride`),
/// `UNSIGNED_BYTE`/`UNSIGNED_SHORT`/`UNSIGNED_INT` indices, `materials.baseColorFactor` + `baseColorTexture` (`TEXCOORD_0`),
/// TRIANGLES/TRIANGLE_STRIP/TRIANGLE_FAN modes, and full `nodes` scene-graph transforms.
fn parse_glb(data: &[u8]) -> Option<(Vec<Tri>, Vec<(u32, u32, Vec<u8>)>)> {
    if data.len() < 20 || &data[0..4] != b"glTF" {
        return None;
    }
    // Walk GLB chunks safely (0x4E4F534A = JSON, 0x004E4942 = BIN)
    let mut pos = 12usize;
    let mut json_slice: Option<&[u8]> = None;
    let mut bin_slice: Option<&[u8]> = None;
    while pos + 8 <= data.len() {
        let chunk_len = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let chunk_type = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]);
        let payload_start = pos + 8;
        let payload_end = payload_start.checked_add(chunk_len)?.min(data.len());
        match chunk_type {
            0x4E4F_534A => json_slice = Some(&data[payload_start..payload_end]),
            0x004E_4942 => bin_slice = Some(&data[payload_start..payload_end]),
            _ => {}
        }
        pos = payload_end;
    }
    let json_bytes = json_slice?;
    let bin = bin_slice?;
    let mut parser = GlbJsonParser { b: json_bytes, pos: 0 };
    let root = parser.parse_val(0)?;

    let buffer_views = root.get("bufferViews")?.as_arr()?;
    let accessors = root.get("accessors")?.as_arr()?;
    let meshes = root.get("meshes")?.as_arr()?;
    let materials = root.get("materials").and_then(|m| m.as_arr()).unwrap_or(&[]);
    let textures = root.get("textures").and_then(|t| t.as_arr()).unwrap_or(&[]);
    let images = root.get("images").and_then(|i| i.as_arr()).unwrap_or(&[]);

    // Decode ALL embedded PBR / Toon textures (PNG/JPEG/WebP inside GLB BIN chunk) once per image index,
    // caching `(slot, avg_luma, rgb_range, bright_ratio)` to avoid re-scanning pixels per primitive.
    let mut img_to_slot: HashMap<usize, (u16, f32, u8, f32)> = HashMap::new();
    let mut decoded_textures: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    let mut get_tex_slot = |tex_idx: usize| -> Option<(u16, f32, u8, f32)> {
        let tex_obj = textures.get(tex_idx)?;
        let img_idx = tex_obj
            .get("source")
            .and_then(|v| v.as_usize())
            .or_else(|| {
                tex_obj
                    .get("extensions")
                    .and_then(|e| e.get("EXT_texture_webp"))
                    .and_then(|w| w.get("source"))
                    .and_then(|v| v.as_usize())
            })?;
        if let Some(&cached) = img_to_slot.get(&img_idx) {
            return Some(cached);
        }
        if decoded_textures.len() >= 64 {
            return None;
        }
        let img_obj = images.get(img_idx)?;
        let bv_idx = img_obj.get("bufferView")?.as_usize()?;
        let bv = buffer_views.get(bv_idx)?;
        let off = bv.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let len = bv.get("byteLength")?.as_usize()?;
        let bytes = bin.get(off..off.checked_add(len)?)?;
        if let Ok(dyn_img) = image::load_from_memory(bytes) {
            let rgba = dyn_img.to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            let raw = rgba.into_raw();
            let (wu, hu) = (w as usize, h as usize);
            let mut luma_sum = 0.0f64;
            let mut min_c = 255u8;
            let mut max_c = 0u8;
            let mut bright_cnt = 0usize;
            let mut total = 0usize;
            if wu > 0 && hu > 0 && raw.len() >= wu * hu * 4 {
                let sx = (wu / 16).max(1);
                let sy = (hu / 16).max(1);
                let mut y = 0usize;
                while y < hu {
                    let mut x = 0usize;
                    while x < wu {
                        let o = (y * wu + x) * 4;
                        let (r, g, b) = (raw[o], raw[o + 1], raw[o + 2]);
                        min_c = min_c.min(r).min(g).min(b);
                        max_c = max_c.max(r).max(g).max(b);
                        if r.max(g).max(b) > 64 {
                            bright_cnt += 1;
                        }
                        luma_sum += (0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64) / 255.0;
                        total += 1;
                        x += sx;
                    }
                    y += sy;
                }
            }
            let stats = if total == 0 {
                (0.0f32, 0u8, 0.0f32)
            } else {
                (
                    (luma_sum / total as f64) as f32,
                    max_c.saturating_sub(min_c),
                    bright_cnt as f32 / total as f32,
                )
            };
            let slot = decoded_textures.len() as u16;
            decoded_textures.push((w, h, raw));
            let entry = (slot, stats.0, stats.1, stats.2);
            img_to_slot.insert(img_idx, entry);
            return Some(entry);
        }
        None
    };

    let read_colors = |acc_idx: usize| -> Option<Vec<[f32; 3]>> {
        let acc = accessors.get(acc_idx)?;
        let acc_type = acc.get("type").and_then(|v| v.as_str()).unwrap_or("VEC3");
        let num_c = if acc_type == "VEC4" { 4usize } else if acc_type == "VEC3" { 3usize } else { return None };
        let comp_type = acc.get("componentType")?.as_usize()?;
        let comp_sz = match comp_type {
            5126 => 4usize,
            5123 => 2usize,
            5121 => 1usize,
            _ => return None,
        };
        let bv_idx = acc.get("bufferView")?.as_usize()?;
        let count = acc.get("count")?.as_usize()?.min(2_000_000);
        let acc_off = acc.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let bv = buffer_views.get(bv_idx)?;
        let bv_off = bv.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let bv_len = bv.get("byteLength")?.as_usize()?;
        let min_stride = comp_sz * num_c;
        let stride = bv.get("byteStride").and_then(|v| v.as_usize()).unwrap_or(min_stride).max(min_stride);
        let base = bv_off.checked_add(acc_off)?;
        let limit = bv_off.checked_add(bv_len)?.min(bin.len());
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let off = base.checked_add(i.checked_mul(stride)?)?;
            if off + min_stride > limit {
                break;
            }
            let rc = |c: usize| -> f32 {
                let o = off + c * comp_sz;
                match comp_type {
                    5126 => f32::from_le_bytes([bin[o], bin[o + 1], bin[o + 2], bin[o + 3]]),
                    5123 => u16::from_le_bytes([bin[o], bin[o + 1]]) as f32 / 65535.0,
                    5121 => bin[o] as f32 / 255.0,
                    _ => 1.0,
                }
            };
            out.push([rc(0).clamp(0.0, 1.0), rc(1).clamp(0.0, 1.0), rc(2).clamp(0.0, 1.0)]);
        }
        Some(out)
    };

    let read_uvs = |acc_idx: usize| -> Option<Vec<[f32; 2]>> {
        let acc = accessors.get(acc_idx)?;
        let comp_type = acc.get("componentType")?.as_usize()?;
        let comp_sz = match comp_type {
            5126 => 4usize,
            5123 => 2usize,
            5121 => 1usize,
            _ => return None,
        };
        let bv_idx = acc.get("bufferView")?.as_usize()?;
        let count = acc.get("count")?.as_usize()?.min(2_000_000);
        let acc_off = acc.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let bv = buffer_views.get(bv_idx)?;
        let bv_off = bv.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let bv_len = bv.get("byteLength")?.as_usize()?;
        let min_stride = comp_sz * 2;
        let stride = bv
            .get("byteStride")
            .and_then(|v| v.as_usize())
            .unwrap_or(min_stride)
            .max(min_stride);
        let base = bv_off.checked_add(acc_off)?;
        let limit = bv_off.checked_add(bv_len)?.min(bin.len());
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let off = base.checked_add(i.checked_mul(stride)?)?;
            if off + min_stride > limit {
                break;
            }
            let (u, v) = match comp_type {
                5126 => (
                    f32::from_le_bytes([bin[off], bin[off + 1], bin[off + 2], bin[off + 3]]),
                    f32::from_le_bytes([bin[off + 4], bin[off + 5], bin[off + 6], bin[off + 7]]),
                ),
                5123 => (
                    u16::from_le_bytes([bin[off], bin[off + 1]]) as f32 / 65535.0,
                    u16::from_le_bytes([bin[off + 2], bin[off + 3]]) as f32 / 65535.0,
                ),
                5121 => (bin[off] as f32 / 255.0, bin[off + 1] as f32 / 255.0),
                _ => (0.0, 0.0),
            };
            out.push([if u.is_finite() { u } else { 0.0 }, if v.is_finite() { v } else { 0.0 }]);
        }
        Some(out)
    };

    let read_positions = |acc_idx: usize| -> Option<Vec<Vec3>> {
        let acc = accessors.get(acc_idx)?;
        let comp_type = acc.get("componentType")?.as_usize()?;
        let comp_sz = match comp_type {
            5126 => 4usize,        // FLOAT
            5122 | 5123 => 2usize, // SHORT / UNSIGNED_SHORT (KHR_mesh_quantization)
            5120 | 5121 => 1usize, // BYTE / UNSIGNED_BYTE (KHR_mesh_quantization)
            _ => return None,
        };
        let norm = matches!(acc.get("normalized"), Some(GlbJson::Bool(true)));
        let bv_idx = acc.get("bufferView")?.as_usize()?;
        let count = acc.get("count")?.as_usize()?.min(2_000_000);
        let acc_off = acc.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let bv = buffer_views.get(bv_idx)?;
        let bv_off = bv.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let bv_len = bv.get("byteLength")?.as_usize()?;
        let min_stride = comp_sz * 3;
        let stride = bv
            .get("byteStride")
            .and_then(|v| v.as_usize())
            .unwrap_or(min_stride)
            .max(min_stride);
        let base = bv_off.checked_add(acc_off)?;
        let limit = bv_off.checked_add(bv_len)?.min(bin.len());
        let mut out = Vec::with_capacity(count);
        let read_c = |off: usize| -> f32 {
            match comp_type {
                5126 => f32::from_le_bytes([bin[off], bin[off + 1], bin[off + 2], bin[off + 3]]),
                5122 => {
                    let v = i16::from_le_bytes([bin[off], bin[off + 1]]) as f32;
                    if norm { (v / 32767.0).max(-1.0) } else { v }
                }
                5123 => {
                    let v = u16::from_le_bytes([bin[off], bin[off + 1]]) as f32;
                    if norm { v / 65535.0 } else { v }
                }
                5120 => {
                    let v = (bin[off] as i8) as f32;
                    if norm { (v / 127.0).max(-1.0) } else { v }
                }
                5121 => {
                    let v = bin[off] as f32;
                    if norm { v / 255.0 } else { v }
                }
                _ => 0.0,
            }
        };
        for i in 0..count {
            let off = base.checked_add(i.checked_mul(stride)?)?;
            if off + min_stride > limit {
                break;
            }
            let x = read_c(off);
            let y = read_c(off + comp_sz);
            let z = read_c(off + comp_sz * 2);
            if x.is_finite() && y.is_finite() && z.is_finite() {
                out.push(Vec3(x, y, z));
            } else {
                out.push(Vec3(0.0, 0.0, 0.0));
            }
        }
        Some(out)
    };

    let read_indices = |acc_idx: usize| -> Option<Vec<usize>> {
        let acc = accessors.get(acc_idx)?;
        let comp_type = acc.get("componentType")?.as_usize()?;
        let elem_sz = match comp_type {
            5121 => 1usize, // UNSIGNED_BYTE
            5123 => 2usize, // UNSIGNED_SHORT
            5125 => 4usize, // UNSIGNED_INT
            _ => return None,
        };
        let bv_idx = acc.get("bufferView")?.as_usize()?;
        let count = acc.get("count")?.as_usize()?.min(6_000_000);
        let acc_off = acc.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let bv = buffer_views.get(bv_idx)?;
        let bv_off = bv.get("byteOffset").and_then(|v| v.as_usize()).unwrap_or(0);
        let bv_len = bv.get("byteLength")?.as_usize()?;
        let stride = bv.get("byteStride").and_then(|v| v.as_usize()).unwrap_or(elem_sz).max(elem_sz);
        let base = bv_off.checked_add(acc_off)?;
        let limit = bv_off.checked_add(bv_len)?.min(bin.len());
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let off = base.checked_add(i.checked_mul(stride)?)?;
            if off + elem_sz > limit {
                break;
            }
            let idx = match comp_type {
                5121 => bin[off] as usize,
                5123 => u16::from_le_bytes([bin[off], bin[off + 1]]) as usize,
                5125 => u32::from_le_bytes([bin[off], bin[off + 1], bin[off + 2], bin[off + 3]]) as usize,
                _ => 0,
            };
            out.push(idx);
        }
        Some(out)
    };

    let mut mesh_instances: Vec<(usize, GlbMat4)> = Vec::new();
    if let Some(nodes) = root.get("nodes").and_then(|n| n.as_arr()) {
        // Collect all node names so we can skip redundant `*_lod` meshes when the primary mesh exists
        let mut node_names_lower: std::collections::HashSet<String> = std::collections::HashSet::new();
        for n in nodes {
            if let Some(nm) = n.get("name").and_then(|v| v.as_str()) {
                node_names_lower.insert(nm.to_ascii_lowercase());
            }
        }
        // Find root nodes (from default scene or nodes that have no parent)
        let mut root_nodes: Vec<usize> = Vec::new();
        if let Some(scenes) = root.get("scenes").and_then(|s| s.as_arr()) {
            let scene_idx = root.get("scene").and_then(|v| v.as_usize()).unwrap_or(0);
            if let Some(sc) = scenes.get(scene_idx).or_else(|| scenes.first()) {
                if let Some(ns) = sc.get("nodes").and_then(|v| v.as_arr()) {
                    for n in ns {
                        if let Some(idx) = n.as_usize() {
                            root_nodes.push(idx);
                        }
                    }
                }
            }
        }
        if root_nodes.is_empty() {
            let mut is_child = vec![false; nodes.len()];
            for n in nodes {
                if let Some(ch) = n.get("children").and_then(|v| v.as_arr()) {
                    for c in ch {
                        if let Some(ci) = c.as_usize() {
                            if ci < is_child.len() {
                                is_child[ci] = true;
                            }
                        }
                    }
                }
            }
            for (i, &c) in is_child.iter().enumerate() {
                if !c {
                    root_nodes.push(i);
                }
            }
        }
        let mut stack: Vec<(usize, GlbMat4, usize)> =
            root_nodes.into_iter().map(|i| (i, GlbMat4::identity(), 0)).collect();
        while let Some((nidx, parent_mat, depth)) = stack.pop() {
            if depth > 64 {
                continue;
            }
            let Some(node) = nodes.get(nidx) else { continue };
            let world = parent_mat.mul(glb_node_local_mat(node));
            if let Some(midx) = node.get("mesh").and_then(|v| v.as_usize()) {
                let nm_low = node.get("name").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
                let skip_lod = nm_low
                    .strip_suffix("_lod")
                    .map_or(false, |base| node_names_lower.contains(base))
                    || (nm_low.starts_with("face") && nm_low.ends_with("_sp") && node_names_lower.contains("face"));
                if !skip_lod {
                    // glTF 2.0 §3.7.3.1: Skinned meshes ignore the mesh node's own & ancestor transforms
                    // because bind-pose `POSITION` vertices are already in model space (applying armature
                    // root +90° X rotation without inverseBindMatrices tips characters face-down!).
                    let eff_mat = if node.get("skin").is_some() {
                        GlbMat4::identity()
                    } else {
                        world
                    };
                    mesh_instances.push((midx, eff_mat));
                }
            }
            if let Some(ch) = node.get("children").and_then(|v| v.as_arr()) {
                for c in ch {
                    if let Some(ci) = c.as_usize() {
                        stack.push((ci, world, depth + 1));
                    }
                }
            }
        }
    }
    if mesh_instances.is_empty() {
        for i in 0..meshes.len() {
            mesh_instances.push((i, GlbMat4::identity()));
        }
    }

    const MAX_TRIS: usize = 1_500_000;
    let mut tris: Vec<Tri> = Vec::new();
    for (mesh_idx, world_mat) in mesh_instances {
        if tris.len() >= MAX_TRIS {
            break;
        }
        let Some(mesh) = meshes.get(mesh_idx) else { continue };
        let Some(prims) = mesh.get("primitives").and_then(|p| p.as_arr()) else { continue };
        for prim in prims {
            if tris.len() >= MAX_TRIS {
                break;
            }
            let mode = prim.get("mode").and_then(|v| v.as_usize()).unwrap_or(4);
            if !matches!(mode, 4 | 5 | 6) {
                continue;
            }
            let Some(pos_acc) = prim
                .get("attributes")
                .and_then(|a| a.get("POSITION"))
                .and_then(|v| v.as_usize())
            else {
                continue;
            };
            let Some(positions) = read_positions(pos_acc) else { continue };
            if positions.len() < 3 {
                continue;
            }
            let lin_to_srgb_u8 = |v: f64| -> u8 {
                let x = v.clamp(0.0, 1.0) as f32;
                let s = if x <= 0.0031308 {
                    12.92 * x
                } else {
                    1.055 * x.powf(1.0 / 2.4) - 0.055
                };
                (s.clamp(0.0, 1.0) * 255.0).round() as u8
            };
            let mat_obj = prim
                .get("material")
                .and_then(|v| v.as_usize())
                .and_then(|mi| materials.get(mi));
            let pbr_obj = mat_obj.and_then(|m| m.get("pbrMetallicRoughness"));
            let spec_gloss = mat_obj
                .and_then(|m| m.get("extensions"))
                .and_then(|e| e.get("KHR_materials_pbrSpecularGlossiness"));
            let is_ext_unlit = mat_obj
                .and_then(|m| m.get("extensions"))
                .and_then(|e| e.get("KHR_materials_unlit"))
                .is_some();
            // glTF 2.0 spec: `doubleSided` defaults to `false`! Respecting this is critical for
            // Blender/Anime inverted-hull toon outline meshes so the outer black shell is back-face culled!
            let double_sided = mat_obj
                .and_then(|m| m.get("doubleSided"))
                .map(|v| matches!(v, GlbJson::Bool(true)))
                .unwrap_or(false);

            let read_rgb3 = |arr: &GlbJson| -> Option<[f32; 3]> {
                let c = arr.as_arr()?;
                if c.len() >= 3 {
                    Some([
                        c[0].as_f64()?.clamp(0.0, 1.0) as f32,
                        c[1].as_f64()?.clamp(0.0, 1.0) as f32,
                        c[2].as_f64()?.clamp(0.0, 1.0) as f32,
                    ])
                } else {
                    None
                }
            };
            // Skip completely transparent invisible helper/collider primitives (`alpha < 0.03`)
            let base_alpha = pbr_obj
                .and_then(|p| p.get("baseColorFactor"))
                .and_then(|c| c.as_arr())
                .and_then(|c| c.get(3))
                .and_then(|v| v.as_f64())
                .unwrap_or(1.0);
            if base_alpha < 0.03 {
                continue;
            }

            let base_factor_opt = pbr_obj
                .and_then(|p| p.get("baseColorFactor"))
                .and_then(read_rgb3)
                .or_else(|| spec_gloss.and_then(|s| s.get("diffuseFactor")).and_then(read_rgb3));
            let emissive_factor_opt = mat_obj.and_then(|m| m.get("emissiveFactor")).and_then(read_rgb3);

            let tex_img_is_spec_like = |tex_info: Option<&GlbJson>| -> bool {
                let Some(tidx) = tex_info.and_then(|t| t.get("index")).and_then(|v| v.as_usize()) else {
                    return false;
                };
                let Some(iidx) = textures
                    .get(tidx)
                    .and_then(|t| t.get("source"))
                    .and_then(|v| v.as_usize())
                else {
                    return false;
                };
                let nm = images
                    .get(iidx)
                    .and_then(|im| im.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                nm.ends_with("_spec")
                    || nm.ends_with("_specular")
                    || nm.ends_with("_light")
                    || nm.ends_with("_roughness")
                    || nm.ends_with("_metallic")
            };

            // Pick best color texture per glTF 2.0 PBR spec:
            // `C = baseColorFactor * baseColorTex * BRDF + emissiveFactor * emissiveTex`.
            // When `baseColorFactor == [0,0,0]` and `emissiveFactor > 0` with `emissiveTexture`,
            // the baseColor term is mathematically zero and `emissiveTexture` carries the real art!
            let base_tex_info = pbr_obj
                .and_then(|p| p.get("baseColorTexture"))
                .or_else(|| spec_gloss.and_then(|s| s.get("diffuseTexture")));
            let emissive_tex_info = mat_obj.and_then(|m| m.get("emissiveTexture"));

            let bf_max = base_factor_opt.map_or(1.0, |bf| bf[0].max(bf[1]).max(bf[2]));
            let ef_bright = emissive_factor_opt.map_or(false, |ef| ef[0].max(ef[1]).max(ef[2]) > 0.05);
            let prefer_emissive =
                (bf_max < 0.04 && (ef_bright || emissive_tex_info.is_some()) && emissive_tex_info.is_some())
                    || (base_tex_info.is_none() && emissive_tex_info.is_some());

            let (chosen_tex_info, tex_slot, factor_f32, unlit) = if prefer_emissive {
                let em_info = emissive_tex_info
                    .and_then(|t| t.get("index"))
                    .and_then(|v| v.as_usize())
                    .and_then(&mut get_tex_slot);
                let em_usable = em_info.map_or(false, |(_s, avg_luma, _range, bright_ratio)| {
                    let spec_like = tex_img_is_spec_like(emissive_tex_info);
                    avg_luma >= 0.12 || (!spec_like && bright_ratio >= 0.05)
                });
                if em_usable {
                    let ef = emissive_factor_opt.unwrap_or([1.0, 1.0, 1.0]);
                    let ef_max = ef[0].max(ef[1]).max(ef[2]);
                    (
                        emissive_tex_info,
                        em_info.map(|(s, _, _, _)| s),
                        if ef_max > 0.01 { ef } else { [1.0, 1.0, 1.0] },
                        true,
                    )
                } else {
                    // Emissive map is absent or a near-black `_Spec` mask; check if `baseColorTexture`
                    // actually contains real color variation (not a solid-white `[255..255]` alpha carrier).
                    let base_info = base_tex_info
                        .and_then(|t| t.get("index"))
                        .and_then(|v| v.as_usize())
                        .and_then(&mut get_tex_slot);
                    let base_has_color = base_info.map_or(false, |(_s, _luma, range, _br)| range >= 20);
                    if base_has_color {
                        (base_tex_info, base_info.map(|(s, _, _, _)| s), [1.0, 1.0, 1.0], true)
                    } else {
                        // Both diffuse & emissive color maps are missing from the GLB (broken Toon export):
                        // render crisp 3-point-lit studio clay instead of flat white or pitch black.
                        (None, None, [0.22, 0.24, 0.27], false)
                    }
                }
            } else {
                let base_slot = base_tex_info
                    .and_then(|t| t.get("index"))
                    .and_then(|v| v.as_usize())
                    .and_then(&mut get_tex_slot)
                    .map(|(s, _, _, _)| s);
                let (fac, is_unlit) = if let Some(bf) = base_factor_opt {
                    if bf_max < 0.04 && ef_bright {
                        if let Some(ef) = emissive_factor_opt {
                            (ef, true)
                        } else {
                            ([1.0, 1.0, 1.0], true)
                        }
                    } else {
                        (bf, is_ext_unlit)
                    }
                } else if let Some(ef) = emissive_factor_opt {
                    if base_slot.is_none() && ef[0].max(ef[1]).max(ef[2]) > 0.04 {
                        (ef, true)
                    } else {
                        ([1.0, 1.0, 1.0], is_ext_unlit)
                    }
                } else {
                    ([1.0, 1.0, 1.0], is_ext_unlit)
                };
                (base_tex_info, base_slot, fac, is_unlit)
            };

            let uv_set_idx = chosen_tex_info
                .and_then(|t| t.get("texCoord"))
                .and_then(|v| v.as_usize())
                .unwrap_or(0);
            let uvs_opt = if tex_slot.is_some() {
                let uv_attr = if uv_set_idx == 1 { "TEXCOORD_1" } else { "TEXCOORD_0" };
                prim.get("attributes")
                    .and_then(|a| a.get(uv_attr).or_else(|| a.get("TEXCOORD_0")))
                    .and_then(|v| v.as_usize())
                    .and_then(&read_uvs)
            } else {
                None
            };
            let vcolors_opt = prim
                .get("attributes")
                .and_then(|a| a.get("COLOR_0"))
                .and_then(|v| v.as_usize())
                .and_then(&read_colors);

            let base_color: Option<[u8; 3]> = Some([
                lin_to_srgb_u8(factor_f32[0] as f64),
                lin_to_srgb_u8(factor_f32[1] as f64),
                lin_to_srgb_u8(factor_f32[2] as f64),
            ]);

            let indices_opt = prim
                .get("indices")
                .and_then(|v| v.as_usize())
                .and_then(&read_indices);

            let flip_winding = world_mat.det3() < 0.0;
            let push_tri = |tris: &mut Vec<Tri>, i0: usize, i1: usize, i2: usize| {
                if let (Some(&p0), Some(&p1), Some(&p2)) =
                    (positions.get(i0), positions.get(i1), positions.get(i2))
                {
                    let v0 = world_mat.transform_point(p0);
                    let v1 = world_mat.transform_point(p1);
                    let v2 = world_mat.transform_point(p2);
                    let (mut uv0, mut uv1, mut uv2) = ([-1.0f32, -1.0], [-1.0, -1.0], [-1.0, -1.0]);
                    let mut tri_tex = None;
                    if let (Some(slot), Some(uvs)) = (tex_slot, &uvs_opt) {
                        if let (Some(&a0), Some(&a1), Some(&a2)) = (uvs.get(i0), uvs.get(i1), uvs.get(i2)) {
                            uv0 = a0;
                            uv1 = a1;
                            uv2 = a2;
                            tri_tex = Some(slot);
                        }
                    }
                    // Only apply `COLOR_0` when untextured (in anime/game glTF models, `COLOR_0` stores
                    // outline thickness / shadow ramp masks, NOT diffuse albedo!)
                    let tri_col = if tri_tex.is_none() {
                        if let Some(vcs) = &vcolors_opt {
                            if let (Some(&c0), Some(&c1), Some(&c2)) = (vcs.get(i0), vcs.get(i1), vcs.get(i2)) {
                                let avg = [
                                    (c0[0] + c1[0] + c2[0]) / 3.0 * factor_f32[0],
                                    (c0[1] + c1[1] + c2[1]) / 3.0 * factor_f32[1],
                                    (c0[2] + c1[2] + c2[2]) / 3.0 * factor_f32[2],
                                ];
                                Some([
                                    lin_to_srgb_u8(avg[0] as f64),
                                    lin_to_srgb_u8(avg[1] as f64),
                                    lin_to_srgb_u8(avg[2] as f64),
                                ])
                            } else {
                                base_color
                            }
                        } else {
                            base_color
                        }
                    } else {
                        base_color
                    };
                    if flip_winding {
                        tris.push(Tri {
                            v0, v1: v2, v2: v1,
                            color: tri_col,
                            uv0, uv1: uv2, uv2: uv1,
                            tex_idx: tri_tex,
                            double_sided,
                            unlit,
                        });
                    } else {
                        tris.push(Tri {
                            v0, v1, v2,
                            color: tri_col,
                            uv0, uv1, uv2,
                            tex_idx: tri_tex,
                            double_sided,
                            unlit,
                        });
                    }
                }
            };

            let idx_len = indices_opt.as_ref().map_or(positions.len(), |v| v.len());
            let get_idx = |k: usize| -> usize {
                indices_opt.as_ref().map_or(k, |v| v[k])
            };
            match mode {
                4 => {
                    // TRIANGLES
                    let mut k = 0;
                    while k + 2 < idx_len && tris.len() < MAX_TRIS {
                        push_tri(&mut tris, get_idx(k), get_idx(k + 1), get_idx(k + 2));
                        k += 3;
                    }
                }
                5 => {
                    // TRIANGLE_STRIP
                    for k in 0..idx_len.saturating_sub(2) {
                        if tris.len() >= MAX_TRIS {
                            break;
                        }
                        if k % 2 == 0 {
                            push_tri(&mut tris, get_idx(k), get_idx(k + 1), get_idx(k + 2));
                        } else {
                            push_tri(&mut tris, get_idx(k + 1), get_idx(k), get_idx(k + 2));
                        }
                    }
                }
                6 => {
                    // TRIANGLE_FAN
                    for k in 1..idx_len.saturating_sub(1) {
                        if tris.len() >= MAX_TRIS {
                            break;
                        }
                        push_tri(&mut tris, get_idx(0), get_idx(k), get_idx(k + 1));
                    }
                }
                _ => {}
            }
        }
    }

    if tris.is_empty() {
        None
    } else {
        Some((tris, decoded_textures))
    }
}

/// Pure-Rust Kaydara FBX (`.fbx`) Binary (v7100–v7700, 32-bit/64-bit offsets, zlib arrays,
/// embedded `Video` textures + external `RelativeFilename`/`FileName` textures, `LayerElementUV`,
/// `LayerElementMaterial`, `PreRotation`, `UpAxis`) & ASCII mesh parser.
fn parse_fbx_with_dir(data: &[u8], base_dir: Option<&std::path::Path>) -> Option<(Vec<Tri>, Vec<(u32, u32, Vec<u8>)>)> {
    if data.len() >= 27 && data.starts_with(b"Kaydara FBX Binary  \x00") {
        parse_fbx_binary(data, base_dir)
    } else {
        parse_fbx_ascii(data).map(|t| (t, Vec::new()))
    }
}

fn read_fbx_array_bytes<'a>(
    data: &'a [u8],
    pos: &mut usize,
    elem_size: usize,
) -> Option<Vec<u8>> {
    if *pos + 12 > data.len() {
        return None;
    }
    let arr_len = u32::from_le_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]]) as usize;
    let encoding = u32::from_le_bytes([data[*pos + 4], data[*pos + 5], data[*pos + 6], data[*pos + 7]]);
    let comp_len = u32::from_le_bytes([data[*pos + 8], data[*pos + 9], data[*pos + 10], data[*pos + 11]]) as usize;
    *pos += 12;
    let end = pos.checked_add(comp_len)?;
    if end > data.len() {
        return None;
    }
    let raw_slice = &data[*pos..end];
    *pos = end;
    let expected = arr_len.checked_mul(elem_size)?;
    if expected > 128 * 1024 * 1024 {
        return None;
    }
    if encoding == 0 {
        Some(raw_slice.to_vec())
    } else if encoding == 1 {
        use std::io::Read;
        let dec = flate2::read::ZlibDecoder::new(raw_slice);
        let mut out = Vec::with_capacity(expected.min(16 * 1024 * 1024));
        dec.take((expected as u64).min(128 * 1024 * 1024))
            .read_to_end(&mut out)
            .ok()?;
        Some(out)
    } else {
        None
    }
}

fn fbx_emit_mesh(verts: &[Vec3], poly_indices: &[i32], tris: &mut Vec<Tri>) {
    const MAX_TRIS: usize = 1_500_000;
    let mut poly: Vec<usize> = Vec::with_capacity(8);
    for &raw_idx in poly_indices {
        if tris.len() >= MAX_TRIS {
            break;
        }
        let is_end = raw_idx < 0;
        let idx = if is_end { (!raw_idx) as usize } else { raw_idx as usize };
        if idx < verts.len() {
            poly.push(idx);
        }
        if is_end {
            if poly.len() >= 3 {
                let v0 = verts[poly[0]];
                for k in 1..poly.len() - 1 {
                    if tris.len() >= MAX_TRIS {
                        break;
                    }
                    tris.push(Tri::plain(v0, verts[poly[k]], verts[poly[k + 1]]));
                }
            }
            poly.clear();
        }
    }
}

fn parse_fbx_binary(data: &[u8], base_dir: Option<&std::path::Path>) -> Option<(Vec<Tri>, Vec<(u32, u32, Vec<u8>)>)> {
    if data.len() < 27 {
        return None;
    }
    let version = u32::from_le_bytes([data[23], data[24], data[25], data[26]]);
    let is_64 = version >= 7500;

    fn read_fbx_prop_i64(data: &[u8], pos: &mut usize, limit: usize) -> Option<i64> {
        if *pos >= limit {
            return None;
        }
        let tc = data[*pos];
        *pos += 1;
        match tc {
            b'L' if *pos + 8 <= limit => {
                let v = i64::from_le_bytes(data[*pos..*pos + 8].try_into().unwrap());
                *pos += 8;
                Some(v)
            }
            b'I' if *pos + 4 <= limit => {
                let v = i32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap()) as i64;
                *pos += 4;
                Some(v)
            }
            _ => None,
        }
    }

    fn read_fbx_prop_f64(data: &[u8], pos: &mut usize, limit: usize) -> Option<f64> {
        if *pos >= limit {
            return None;
        }
        let tc = data[*pos];
        *pos += 1;
        match tc {
            b'D' if *pos + 8 <= limit => {
                let v = f64::from_le_bytes(data[*pos..*pos + 8].try_into().unwrap());
                *pos += 8;
                Some(v)
            }
            b'F' if *pos + 4 <= limit => {
                let v = f32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap()) as f64;
                *pos += 4;
                Some(v)
            }
            _ => None,
        }
    }

    fn read_fbx_prop_str<'a>(data: &'a [u8], pos: &mut usize, limit: usize) -> Option<&'a str> {
        if *pos + 5 > limit || data[*pos] != b'S' {
            return None;
        }
        let slen = u32::from_le_bytes(data[*pos + 1..*pos + 5].try_into().unwrap()) as usize;
        *pos += 5;
        let end = pos.checked_add(slen)?;
        if end > limit {
            return None;
        }
        let s = std::str::from_utf8(&data[*pos..end]).ok()?;
        *pos = end;
        Some(s)
    }

    fn read_fbx_prop_raw<'a>(data: &'a [u8], pos: &mut usize, limit: usize) -> Option<&'a [u8]> {
        if *pos + 5 > limit || data[*pos] != b'R' {
            return None;
        }
        let rlen = u32::from_le_bytes(data[*pos + 1..*pos + 5].try_into().unwrap()) as usize;
        *pos += 5;
        let end = pos.checked_add(rlen)?;
        if end > limit {
            return None;
        }
        let s = &data[*pos..end];
        *pos = end;
        Some(s)
    }

    fn read_fbx_f64_or_f32_array(data: &[u8], prop_start: usize, prop_end: usize) -> Vec<f32> {
        let mut out = Vec::new();
        if prop_start >= prop_end {
            return out;
        }
        let mut p = prop_start;
        let tc = data[p];
        p += 1;
        if tc == b'd' {
            if let Some(raw) = read_fbx_array_bytes(data, &mut p, 8) {
                out.reserve(raw.len() / 8);
                for chunk in raw.chunks_exact(8) {
                    let v = f64::from_le_bytes(chunk.try_into().unwrap()) as f32;
                    out.push(if v.is_finite() { v } else { 0.0 });
                }
            }
        } else if tc == b'f' {
            if let Some(raw) = read_fbx_array_bytes(data, &mut p, 4) {
                out.reserve(raw.len() / 4);
                for chunk in raw.chunks_exact(4) {
                    let v = f32::from_le_bytes(chunk.try_into().unwrap());
                    out.push(if v.is_finite() { v } else { 0.0 });
                }
            }
        } else if tc == b'D' || tc == b'F' {
            let mut p2 = prop_start;
            while p2 < prop_end {
                if let Some(v) = read_fbx_prop_f64(data, &mut p2, prop_end) {
                    out.push(if v.is_finite() { v as f32 } else { 0.0 });
                } else {
                    break;
                }
            }
        }
        out
    }

    fn read_fbx_i32_array(data: &[u8], prop_start: usize, prop_end: usize) -> Vec<i32> {
        let mut out = Vec::new();
        if prop_start >= prop_end {
            return out;
        }
        let mut p = prop_start;
        let tc = data[p];
        p += 1;
        if tc == b'i' {
            if let Some(raw) = read_fbx_array_bytes(data, &mut p, 4) {
                out.reserve(raw.len() / 4);
                for chunk in raw.chunks_exact(4) {
                    out.push(i32::from_le_bytes(chunk.try_into().unwrap()));
                }
            }
        } else if tc == b'I' {
            let mut p2 = prop_start;
            while p2 + 5 <= prop_end && data[p2] == b'I' {
                out.push(i32::from_le_bytes(data[p2 + 1..p2 + 5].try_into().unwrap()));
                p2 += 5;
            }
        }
        out
    }

    struct FbxModelTrs {
        name: String,
        t: [f32; 3],
        pre_r: [f32; 3],
        r: [f32; 3],
        s: [f32; 3],
        gt: [f32; 3],
        gr: [f32; 3],
        gs: [f32; 3],
    }
    impl Default for FbxModelTrs {
        fn default() -> Self {
            Self {
                name: String::new(),
                t: [0.0; 3],
                pre_r: [0.0; 3],
                r: [0.0; 3],
                s: [1.0; 3],
                gt: [0.0; 3],
                gr: [0.0; 3],
                gs: [1.0; 3],
            }
        }
    }

    #[derive(Default)]
    struct FbxGeomData {
        id: i64,
        verts: Vec<Vec3>,
        indices: Vec<i32>,
        uvs: Vec<[f32; 2]>,
        uv_indices: Vec<i32>,
        uv_by_vert: bool,
        mat_indices: Vec<i32>,
        mat_all_same: bool,
    }

    #[derive(Default)]
    struct FbxMatData {
        diffuse: Option<[u8; 3]>,
        emissive: Option<[u8; 3]>,
    }

    struct FbxSceneData {
        geoms: Vec<FbxGeomData>,
        models: HashMap<i64, FbxModelTrs>,
        materials: HashMap<i64, FbxMatData>,
        textures: HashMap<i64, u16>, // texture_id -> decoded_textures slot (filled after Video pass)
        videos: HashMap<i64, u16>,   // video_id -> decoded_textures slot
        decoded_textures: Vec<(u32, u32, Vec<u8>)>,
        oo_links: Vec<(i64, i64)>,   // (child_id, parent_id)
        op_links: Vec<(i64, i64)>,   // (child_id, parent_id)
        up_axis: i32,                // 1 = Y-up, 2 = Z-up
    }

    enum FbxCtx<'a> {
        None,
        Global,
        Model(&'a mut FbxModelTrs),
        Material(&'a mut FbxMatData),
        Texture(i64),
        Video(i64),
        UvLayer(&'a mut FbxGeomData),
        MatLayer(&'a mut FbxGeomData),
    }

    fn try_load_fbx_external_tex(
        base_dir: Option<&std::path::Path>,
        raw_path: &str,
        scene: &mut FbxSceneData,
        target_id: i64,
        is_tex: bool,
    ) {
        let Some(dir) = base_dir else { return };
        if scene.decoded_textures.len() >= 64 {
            return;
        }
        if is_tex && scene.textures.contains_key(&target_id) {
            return;
        }
        if !is_tex && scene.videos.contains_key(&target_id) {
            return;
        }
        let cleaned = raw_path.replace('\\', "/");
        let fname = cleaned.rsplit('/').next().unwrap_or(&cleaned);
        if fname.is_empty() {
            return;
        }
        let candidates = [
            dir.join(&cleaned),
            dir.join(fname),
            dir.join("textures").join(fname),
            dir.join("Textures").join(fname),
            dir.join("tex").join(fname),
        ];
        for cand in candidates {
            if cand.is_file() {
                if let Ok(bytes) = std::fs::read(&cand) {
                    if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                        let rgba = dyn_img.to_rgba8();
                        let slot = scene.decoded_textures.len() as u16;
                        scene.decoded_textures.push((rgba.width(), rgba.height(), rgba.into_raw()));
                        if is_tex {
                            scene.textures.insert(target_id, slot);
                        } else {
                            scene.videos.insert(target_id, slot);
                        }
                        return;
                    }
                }
            }
        }
    }

    fn walk_nodes(
        data: &[u8],
        start: usize,
        limit: usize,
        is_64: bool,
        depth: usize,
        base_dir: Option<&std::path::Path>,
        scene: &mut FbxSceneData,
        cur_geom: Option<&mut FbxGeomData>,
        mut ctx: FbxCtx<'_>,
    ) {
        if depth > 16 {
            return;
        }
        let hdr_size = if is_64 { 25 } else { 13 };
        let mut pos = start;
        let mut cur_geom = cur_geom;
        while pos + hdr_size <= limit {
            let (end_offset, num_props, prop_list_len, name_len) = if is_64 {
                let eo = u64::from_le_bytes(data[pos..pos + 8].try_into().unwrap()) as usize;
                let np = u64::from_le_bytes(data[pos + 8..pos + 16].try_into().unwrap()) as usize;
                let pl = u64::from_le_bytes(data[pos + 16..pos + 24].try_into().unwrap()) as usize;
                let nl = data[pos + 24] as usize;
                (eo, np, pl, nl)
            } else {
                let eo = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
                let np = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
                let pl = u32::from_le_bytes(data[pos + 8..pos + 12].try_into().unwrap()) as usize;
                let nl = data[pos + 12] as usize;
                (eo, np, pl, nl)
            };
            if end_offset == 0 || end_offset <= pos || end_offset > data.len() {
                break;
            }
            let name_start = pos + hdr_size;
            let name_end = name_start + name_len;
            if name_end > end_offset {
                break;
            }
            let name = std::str::from_utf8(&data[name_start..name_end]).unwrap_or("");
            let prop_start = name_end;
            let prop_end = prop_start.saturating_add(prop_list_len).min(end_offset);

            if name == "Vertices" && num_props >= 1 && prop_start < prop_end {
                if let Some(g) = cur_geom.as_deref_mut() {
                    let vals = read_fbx_f64_or_f32_array(data, prop_start, prop_end);
                    for chunk in vals.chunks_exact(3) {
                        g.verts.push(Vec3(chunk[0], chunk[1], chunk[2]));
                    }
                }
            } else if name == "PolygonVertexIndex" && num_props >= 1 && prop_start < prop_end {
                if let Some(g) = cur_geom.as_deref_mut() {
                    g.indices.extend(read_fbx_i32_array(data, prop_start, prop_end));
                }
            } else if name == "UV" && num_props >= 1 && prop_start < prop_end {
                if let FbxCtx::UvLayer(ref mut g) = ctx {
                    if g.uvs.is_empty() {
                        let vals = read_fbx_f64_or_f32_array(data, prop_start, prop_end);
                        for chunk in vals.chunks_exact(2) {
                            // FBX UV origin is bottom-left; flip V to top-left for D3D11/RGBA8 textures
                            g.uvs.push([chunk[0], 1.0 - chunk[1]]);
                        }
                    }
                }
            } else if name == "UVIndex" && num_props >= 1 && prop_start < prop_end {
                if let FbxCtx::UvLayer(ref mut g) = ctx {
                    if g.uv_indices.is_empty() {
                        g.uv_indices = read_fbx_i32_array(data, prop_start, prop_end);
                    }
                }
            } else if name == "Materials" && num_props >= 1 && prop_start < prop_end {
                if let FbxCtx::MatLayer(ref mut g) = ctx {
                    if g.mat_indices.is_empty() {
                        g.mat_indices = read_fbx_i32_array(data, prop_start, prop_end);
                    }
                }
            } else if name == "MappingInformationType" && num_props >= 1 && prop_start < prop_end {
                let mut p = prop_start;
                if let Some(mt) = read_fbx_prop_str(data, &mut p, prop_end) {
                    match ctx {
                        FbxCtx::UvLayer(ref mut g) => {
                            if mt == "ByVertice" || mt == "ByVertex" {
                                g.uv_by_vert = true;
                            }
                        }
                        FbxCtx::MatLayer(ref mut g) => {
                            if mt == "AllSame" {
                                g.mat_all_same = true;
                            }
                        }
                        _ => {}
                    }
                }
            } else if name == "Content" && num_props >= 1 && prop_start < prop_end {
                if let FbxCtx::Video(vid) = ctx {
                    if scene.decoded_textures.len() < 64 && !scene.videos.contains_key(&vid) {
                        let mut p = prop_start;
                        if let Some(raw_img) = read_fbx_prop_raw(data, &mut p, prop_end) {
                            if let Ok(dyn_img) = image::load_from_memory(raw_img) {
                                let rgba = dyn_img.to_rgba8();
                                let slot = scene.decoded_textures.len() as u16;
                                scene.decoded_textures.push((rgba.width(), rgba.height(), rgba.into_raw()));
                                scene.videos.insert(vid, slot);
                            }
                        }
                    }
                }
            } else if (name == "RelativeFilename" || name == "FileName") && num_props >= 1 && prop_start < prop_end {
                let mut p = prop_start;
                if let Some(fpath) = read_fbx_prop_str(data, &mut p, prop_end) {
                    match ctx {
                        FbxCtx::Texture(tid) => try_load_fbx_external_tex(base_dir, fpath, scene, tid, true),
                        FbxCtx::Video(vid) => try_load_fbx_external_tex(base_dir, fpath, scene, vid, false),
                        _ => {}
                    }
                }
            } else if name == "P" && num_props >= 5 {
                let mut p = prop_start;
                if let Some(pname) = read_fbx_prop_str(data, &mut p, prop_end) {
                    let _ = read_fbx_prop_str(data, &mut p, prop_end);
                    let _ = read_fbx_prop_str(data, &mut p, prop_end);
                    let _ = read_fbx_prop_str(data, &mut p, prop_end);
                    match ctx {
                        FbxCtx::Global => {
                            if pname == "UpAxis" {
                                if let Some(ax) = read_fbx_prop_i64(data, &mut p, prop_end) {
                                    scene.up_axis = ax as i32;
                                }
                            }
                        }
                        FbxCtx::Model(ref mut trs) => {
                            if matches!(
                                pname,
                                "Lcl Translation"
                                    | "Lcl Rotation"
                                    | "Lcl Scaling"
                                    | "PreRotation"
                                    | "GeometricTranslation"
                                    | "GeometricRotation"
                                    | "GeometricScaling"
                            ) {
                                if let (Some(x), Some(y), Some(z)) = (
                                    read_fbx_prop_f64(data, &mut p, prop_end),
                                    read_fbx_prop_f64(data, &mut p, prop_end),
                                    read_fbx_prop_f64(data, &mut p, prop_end),
                                ) {
                                    let arr = [x as f32, y as f32, z as f32];
                                    match pname {
                                        "Lcl Translation" => trs.t = arr,
                                        "PreRotation" => trs.pre_r = arr,
                                        "Lcl Rotation" => trs.r = arr,
                                        "Lcl Scaling" => trs.s = arr,
                                        "GeometricTranslation" => trs.gt = arr,
                                        "GeometricRotation" => trs.gr = arr,
                                        "GeometricScaling" => trs.gs = arr,
                                        _ => {}
                                    }
                                }
                            }
                        }
                        FbxCtx::Material(ref mut mat) => {
                            if pname == "DiffuseColor" || pname == "Diffuse" || pname == "EmissiveColor" {
                                if let (Some(r), Some(g), Some(b)) = (
                                    read_fbx_prop_f64(data, &mut p, prop_end),
                                    read_fbx_prop_f64(data, &mut p, prop_end),
                                    read_fbx_prop_f64(data, &mut p, prop_end),
                                ) {
                                    let rgb = [
                                        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
                                        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
                                        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
                                    ];
                                    if pname == "EmissiveColor" {
                                        mat.emissive = Some(rgb);
                                    } else {
                                        mat.diffuse = Some(rgb);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            } else if name == "C" && num_props >= 3 {
                let mut p = prop_start;
                if let Some(kind) = read_fbx_prop_str(data, &mut p, prop_end) {
                    if let (Some(child), Some(parent)) = (
                        read_fbx_prop_i64(data, &mut p, prop_end),
                        read_fbx_prop_i64(data, &mut p, prop_end),
                    ) {
                        if kind == "OO" {
                            scene.oo_links.push((child, parent));
                        } else if kind == "OP" {
                            scene.op_links.push((child, parent));
                        }
                    }
                }
            } else if name == "GlobalSettings" && prop_end + hdr_size < end_offset {
                walk_nodes(data, prop_end, end_offset, is_64, depth + 1, base_dir, scene, None, FbxCtx::Global);
            } else if name == "Geometry" && prop_end + hdr_size < end_offset {
                let mut p = prop_start;
                let gid = read_fbx_prop_i64(data, &mut p, prop_end).unwrap_or(0);
                let mut g = FbxGeomData { id: gid, ..Default::default() };
                walk_nodes(data, prop_end, end_offset, is_64, depth + 1, base_dir, scene, Some(&mut g), FbxCtx::None);
                if !g.verts.is_empty() && !g.indices.is_empty() {
                    scene.geoms.push(g);
                }
            } else if name == "LayerElementUV" && prop_end + hdr_size < end_offset {
                if let Some(g) = cur_geom.as_deref_mut() {
                    walk_nodes(data, prop_end, end_offset, is_64, depth + 1, base_dir, scene, None, FbxCtx::UvLayer(g));
                }
            } else if name == "LayerElementMaterial" && prop_end + hdr_size < end_offset {
                if let Some(g) = cur_geom.as_deref_mut() {
                    walk_nodes(data, prop_end, end_offset, is_64, depth + 1, base_dir, scene, None, FbxCtx::MatLayer(g));
                }
            } else if name == "Model" && prop_end + hdr_size < end_offset {
                let mut p = prop_start;
                let mid = read_fbx_prop_i64(data, &mut p, prop_end).unwrap_or(0);
                let mname_raw = read_fbx_prop_str(data, &mut p, prop_end).unwrap_or("");
                let mname = mname_raw.split('\0').next().unwrap_or(mname_raw).to_string();
                let mut trs = FbxModelTrs { name: mname, ..Default::default() };
                let mut g = FbxGeomData { id: mid, ..Default::default() };
                walk_nodes(
                    data,
                    prop_end,
                    end_offset,
                    is_64,
                    depth + 1,
                    base_dir,
                    scene,
                    Some(&mut g),
                    FbxCtx::Model(&mut trs),
                );
                if mid != 0 {
                    scene.models.insert(mid, trs);
                }
                if !g.verts.is_empty() && !g.indices.is_empty() {
                    scene.geoms.push(g);
                }
            } else if name == "Material" && prop_end + hdr_size < end_offset {
                let mut p = prop_start;
                let mat_id = read_fbx_prop_i64(data, &mut p, prop_end).unwrap_or(0);
                let mut mat = FbxMatData::default();
                walk_nodes(data, prop_end, end_offset, is_64, depth + 1, base_dir, scene, None, FbxCtx::Material(&mut mat));
                if mat_id != 0 {
                    scene.materials.insert(mat_id, mat);
                }
            } else if name == "Texture" && prop_end + hdr_size < end_offset {
                let mut p = prop_start;
                let tid = read_fbx_prop_i64(data, &mut p, prop_end).unwrap_or(0);
                walk_nodes(data, prop_end, end_offset, is_64, depth + 1, base_dir, scene, None, FbxCtx::Texture(tid));
            } else if name == "Video" && prop_end + hdr_size < end_offset {
                let mut p = prop_start;
                let vid = read_fbx_prop_i64(data, &mut p, prop_end).unwrap_or(0);
                walk_nodes(data, prop_end, end_offset, is_64, depth + 1, base_dir, scene, None, FbxCtx::Video(vid));
            } else if prop_end + hdr_size < end_offset {
                // Propagate context for nested `Properties70` inside GlobalSettings/Model/Material
                let sub_ctx = match ctx {
                    FbxCtx::Global => FbxCtx::Global,
                    FbxCtx::Model(ref mut trs) => FbxCtx::Model(*trs),
                    FbxCtx::Material(ref mut m) => FbxCtx::Material(*m),
                    FbxCtx::Texture(t) => FbxCtx::Texture(t),
                    FbxCtx::Video(v) => FbxCtx::Video(v),
                    FbxCtx::UvLayer(ref mut g) => FbxCtx::UvLayer(*g),
                    FbxCtx::MatLayer(ref mut g) => FbxCtx::MatLayer(*g),
                    FbxCtx::None => FbxCtx::None,
                };
                walk_nodes(
                    data,
                    prop_end,
                    end_offset,
                    is_64,
                    depth + 1,
                    base_dir,
                    scene,
                    cur_geom.as_deref_mut(),
                    sub_ctx,
                );
            }

            pos = end_offset;
        }
    }

    let mut scene = FbxSceneData {
        geoms: Vec::new(),
        models: HashMap::new(),
        materials: HashMap::new(),
        textures: HashMap::new(),
        videos: HashMap::new(),
        decoded_textures: Vec::new(),
        oo_links: Vec::new(),
        op_links: Vec::new(),
        up_axis: 1,
    };
    let mut root_g = FbxGeomData::default();
    walk_nodes(data, 27, data.len(), is_64, 0, base_dir, &mut scene, Some(&mut root_g), FbxCtx::None);
    if !root_g.verts.is_empty() && !root_g.indices.is_empty() {
        scene.geoms.push(root_g);
    }

    // Resolve Video -> Texture -> Material -> Model <- Geometry connections
    for &(child, parent) in &scene.oo_links {
        if let Some(&slot) = scene.videos.get(&child) {
            scene.textures.entry(parent).or_insert(slot);
        }
    }
    let mut mat_to_tex: HashMap<i64, u16> = HashMap::new();
    for &(child, parent) in scene.op_links.iter().chain(scene.oo_links.iter()) {
        if let Some(&slot) = scene.textures.get(&child) {
            if scene.materials.contains_key(&parent) {
                mat_to_tex.entry(parent).or_insert(slot);
            }
        } else if let Some(&slot) = scene.videos.get(&child) {
            if scene.materials.contains_key(&parent) {
                mat_to_tex.entry(parent).or_insert(slot);
            }
        }
    }
    let mut model_mats: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut model_parent: HashMap<i64, i64> = HashMap::new();
    let mut geom_to_models: HashMap<i64, Vec<i64>> = HashMap::new();
    for &(child, parent) in &scene.oo_links {
        if scene.materials.contains_key(&child) && scene.models.contains_key(&parent) {
            model_mats.entry(parent).or_default().push(child);
        } else if scene.models.contains_key(&child) && scene.models.contains_key(&parent) {
            model_parent.insert(child, parent);
        } else if scene.models.contains_key(&parent) {
            geom_to_models.entry(child).or_default().push(parent);
        }
    }

    let eval_world = |mut mid: i64| -> (GlbMat4, GlbMat4) {
        let geom_mat = scene.models.get(&mid).map_or(GlbMat4::identity(), |trs| {
            GlbMat4::from_euler_xyz_deg(trs.gt, trs.gr, trs.gs)
        });
        let mut chain = Vec::new();
        let mut depth = 0;
        while let Some(trs) = scene.models.get(&mid) {
            let m_t = GlbMat4::from_euler_xyz_deg(trs.t, trs.pre_r, [1.0, 1.0, 1.0]);
            let m_rs = GlbMat4::from_euler_xyz_deg([0.0, 0.0, 0.0], trs.r, trs.s);
            chain.push(m_t.mul(m_rs));
            depth += 1;
            if depth > 32 {
                break;
            }
            match model_parent.get(&mid) {
                Some(&p) if p != mid => mid = p,
                _ => break,
            }
        }
        let mut world = GlbMat4::identity();
        for m in chain.into_iter().rev() {
            world = world.mul(m);
        }
        (world, geom_mat)
    };

    const MAX_TRIS: usize = 1_500_000;
    let z_up = scene.up_axis == 2;
    let model_names_lower: std::collections::HashSet<String> = scene
        .models
        .values()
        .map(|m| m.name.to_ascii_lowercase())
        .collect();
    let mut tris = Vec::new();
    for g in &scene.geoms {
        let model_ids: Vec<Option<i64>> = if let Some(mids) = geom_to_models.get(&g.id) {
            mids.iter().map(|&m| Some(m)).collect()
        } else if scene.models.contains_key(&g.id) {
            vec![Some(g.id)]
        } else {
            vec![None]
        };
        for mid_opt in model_ids {
            if let Some(mid) = mid_opt {
                if let Some(trs) = scene.models.get(&mid) {
                    let nm_low = trs.name.to_ascii_lowercase();
                    let skip_lod = nm_low
                        .strip_suffix("_lod")
                        .map_or(false, |base| model_names_lower.contains(base))
                        || (nm_low.starts_with("face") && nm_low.ends_with("_sp") && model_names_lower.contains("face"));
                    if skip_lod {
                        continue;
                    }
                }
            }
            let world = match mid_opt {
                Some(mid) => {
                    let (w, gm) = eval_world(mid);
                    w.mul(gm)
                }
                None => GlbMat4::identity(),
            };
            let flip = world.det3() < 0.0;
            let xformed: Vec<Vec3> = g
                .verts
                .iter()
                .map(|&v| {
                    let p = world.transform_point(v);
                    if z_up { Vec3(p.0, p.2, -p.1) } else { p }
                })
                .collect();
            let mats_for_model = mid_opt.and_then(|m| model_mats.get(&m));

            let mut poly_v: Vec<(usize, [f32; 2])> = Vec::with_capacity(8);
            let mut poly_idx = 0usize;
            for (pv_i, &raw_idx) in g.indices.iter().enumerate() {
                if tris.len() >= MAX_TRIS {
                    break;
                }
                let is_end = raw_idx < 0;
                let v_idx = if is_end { (!raw_idx) as usize } else { raw_idx as usize };
                if v_idx < xformed.len() {
                    let uv = if !g.uvs.is_empty() {
                        let lookup = if g.uv_by_vert { v_idx } else { pv_i };
                        let uv_i = if !g.uv_indices.is_empty() {
                            g.uv_indices.get(lookup).copied().unwrap_or(-1)
                        } else {
                            lookup as i32
                        };
                        if uv_i >= 0 {
                            g.uvs.get(uv_i as usize).copied().unwrap_or([-1.0, -1.0])
                        } else {
                            [-1.0, -1.0]
                        }
                    } else {
                        [-1.0, -1.0]
                    };
                    poly_v.push((v_idx, uv));
                }
                if is_end {
                    if poly_v.len() >= 3 {
                        let mat_slot = if g.mat_all_same {
                            g.mat_indices.first().copied().unwrap_or(0)
                        } else {
                            g.mat_indices.get(poly_idx).copied().unwrap_or(0)
                        };
                        let mat_id = mats_for_model
                            .and_then(|ms| ms.get(mat_slot.max(0) as usize).or_else(|| ms.first()))
                            .copied();
                        let tex_idx = mat_id
                            .and_then(|id| mat_to_tex.get(&id).copied())
                            .or_else(|| {
                                // Fallback: if FBX has exactly 1 embedded texture and valid UVs, bind it!
                                if scene.decoded_textures.len() == 1 && !g.uvs.is_empty() {
                                    Some(0)
                                } else {
                                    None
                                }
                            });
                        let mat_color = mat_id.and_then(|id| scene.materials.get(&id)).and_then(|m| {
                            if tex_idx.is_some() {
                                Some([255, 255, 255])
                            } else {
                                m.diffuse.or(m.emissive)
                            }
                        });
                        let (i0, uv0) = poly_v[0];
                        for k in 1..poly_v.len() - 1 {
                            if tris.len() >= MAX_TRIS {
                                break;
                            }
                            let (i1, uv1) = poly_v[k];
                            let (i2, uv2) = poly_v[k + 1];
                            let valid_uv = tex_idx.is_some() && uv0[0] >= -0.001 && uv1[0] >= -0.001 && uv2[0] >= -0.001;
                            let t_tex = if valid_uv { tex_idx } else { None };
                            if flip {
                                tris.push(Tri {
                                    v0: xformed[i0], v1: xformed[i2], v2: xformed[i1],
                                    color: mat_color,
                                    uv0, uv1: uv2, uv2: uv1,
                                    tex_idx: t_tex,
                                    double_sided: true,
                                    unlit: false,
                                });
                            } else {
                                tris.push(Tri {
                                    v0: xformed[i0], v1: xformed[i1], v2: xformed[i2],
                                    color: mat_color,
                                    uv0, uv1, uv2,
                                    tex_idx: t_tex,
                                    double_sided: true,
                                    unlit: false,
                                });
                            }
                        }
                    }
                    poly_v.clear();
                    poly_idx += 1;
                }
            }
        }
    }
    if tris.is_empty() {
        None
    } else {
        Some((tris, scene.decoded_textures))
    }
}

fn parse_fbx_ascii(data: &[u8]) -> Option<Vec<Tri>> {
    let text = std::str::from_utf8(data).ok()?;
    if !text.contains("Vertices:") || !text.contains("PolygonVertexIndex:") {
        return None;
    }
    let mut tris = Vec::new();
    let mut cur_verts: Vec<Vec3> = Vec::new();
    let mut mode = 0u8; // 1 = vertices, 2 = poly indices
    let mut nums_f: Vec<f32> = Vec::new();
    let mut nums_i: Vec<i32> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let mut rest = t;
        if t.starts_with("Vertices:") {
            cur_verts.clear();
            nums_f.clear();
            mode = 1;
            if let Some(ai) = t.find("a:") {
                rest = &t[ai + 2..];
            } else {
                continue;
            }
        } else if t.starts_with("PolygonVertexIndex:") {
            nums_i.clear();
            mode = 2;
            if let Some(ai) = t.find("a:") {
                rest = &t[ai + 2..];
            } else {
                continue;
            }
        }
        if mode != 0 {
            let closes = rest.contains('}');
            let payload = rest
                .strip_prefix("a:")
                .unwrap_or(rest)
                .trim_end_matches('}')
                .trim();
            for tok in payload.split(',') {
                let s = tok.trim();
                if s.is_empty() {
                    continue;
                }
                if mode == 1 {
                    if let Ok(v) = s.parse::<f32>() {
                        if v.is_finite() {
                            nums_f.push(v);
                        }
                    }
                } else if mode == 2 {
                    if let Ok(v) = s.parse::<i32>() {
                        nums_i.push(v);
                    }
                }
            }
            if closes {
                if mode == 1 {
                    for chunk in nums_f.chunks_exact(3) {
                        cur_verts.push(Vec3(chunk[0], chunk[1], chunk[2]));
                    }
                    nums_f.clear();
                } else if mode == 2 {
                    fbx_emit_mesh(&cur_verts, &nums_i, &mut tris);
                    nums_i.clear();
                }
                mode = 0;
            }
        }
    }
    if tris.is_empty() {
        None
    } else {
        Some(tris)
    }
}

/// Parse Stanford PLY (ASCII) mesh vertices and faces natively.
fn parse_ply(data: &[u8]) -> Option<Vec<Tri>> {
    let text = std::str::from_utf8(data).ok()?;
    let mut lines = text.lines();
    if lines.next()?.trim() != "ply" {
        return None;
    }
    let mut is_ascii = false;
    let mut vert_count = 0usize;
    let mut face_count = 0usize;
    for line in lines.by_ref() {
        let t = line.trim();
        if t.starts_with("format ascii") {
            is_ascii = true;
        } else if let Some(rest) = t.strip_prefix("element vertex ") {
            vert_count = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = t.strip_prefix("element face ") {
            face_count = rest.trim().parse().unwrap_or(0);
        } else if t == "end_header" {
            break;
        }
    }
    if !is_ascii || vert_count < 3 || vert_count > 2_000_000 {
        return None;
    }
    let mut verts = Vec::with_capacity(vert_count);
    for _ in 0..vert_count {
        let line = lines.next()?;
        let mut it = line.split_whitespace();
        let x: f32 = it.next()?.parse().ok()?;
        let y: f32 = it.next()?.parse().ok()?;
        let z: f32 = it.next()?.parse().ok()?;
        verts.push(Vec3(x, y, z));
    }
    let mut tris = Vec::with_capacity(face_count.min(4_000_000));
    for _ in 0..face_count {
        let Some(line) = lines.next() else { break };
        let mut it = line.split_whitespace();
        let n: usize = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let mut idxs = Vec::with_capacity(n);
        for _ in 0..n {
            if let Some(i) = it.next().and_then(|s| s.parse::<usize>().ok()) {
                if i < verts.len() {
                    idxs.push(i);
                }
            }
        }
        for i in 1..idxs.len().saturating_sub(1) {
            tris.push(Tri::plain(verts[idxs[0]], verts[idxs[i]], verts[idxs[i + 1]]));
        }
    }
    if tris.is_empty() { None } else { Some(tris) }
}

// ============================================================================
// Pure-Rust 3MF (3D Manufacturing Format) ZIP + XML Multi-Part Parser
// ============================================================================

fn normalize_zip_path(p: &str) -> String {
    p.trim_start_matches('/')
        .replace('\\', "/")
        .to_ascii_lowercase()
}

/// Extract all `.model` XML files from a `.3mf` ZIP archive using Central Directory + `flate2`.
fn extract_3mf_model_entries(data: &[u8]) -> HashMap<String, String> {
    let mut entries = HashMap::new();
    if data.len() < 22 {
        return entries;
    }
    let r16 = |o: usize| -> Option<u16> {
        let b = data.get(o..o + 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    };
    let r32 = |o: usize| -> Option<u32> {
        let b = data.get(o..o + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };

    // Locate End of Central Directory (PK\x05\x06) scanning backwards from EOF
    let min_eocd = data.len().saturating_sub(65557);
    let mut eocd_pos = None;
    let mut pos = data.len().saturating_sub(22);
    loop {
        if data.get(pos..pos + 4) == Some(b"PK\x05\x06") {
            eocd_pos = Some(pos);
            break;
        }
        if pos <= min_eocd {
            break;
        }
        pos -= 1;
    }

    let mut parsed_cd = false;
    if let Some(ep) = eocd_pos {
        if let (Some(cd_count), Some(cd_size), Some(cd_off)) =
            (r16(ep + 10), r32(ep + 12), r32(ep + 16))
        {
            let mut cur = cd_off as usize;
            let cd_end = (cur + cd_size as usize).min(data.len());
            for _ in 0..cd_count {
                if cur + 46 > cd_end || data.get(cur..cur + 4) != Some(b"PK\x01\x02") {
                    break;
                }
                let method = r16(cur + 10).unwrap_or(0);
                let comp_sz = r32(cur + 20).unwrap_or(0) as usize;
                let uncomp_sz = r32(cur + 24).unwrap_or(0) as usize;
                let name_len = r16(cur + 28).unwrap_or(0) as usize;
                let extra_len = r16(cur + 30).unwrap_or(0) as usize;
                let comment_len = r16(cur + 32).unwrap_or(0) as usize;
                let local_off = r32(cur + 42).unwrap_or(0) as usize;
                let name_bytes = data.get(cur + 46..cur + 46 + name_len).unwrap_or(&[]);
                let name = String::from_utf8_lossy(name_bytes);
                let norm = normalize_zip_path(&name);
                cur = cur.saturating_add(46 + name_len + extra_len + comment_len);

                if !norm.ends_with(".model") || uncomp_sz > 128 * 1024 * 1024 {
                    continue;
                }
                if local_off + 30 > data.len() || data.get(local_off..local_off + 4) != Some(b"PK\x03\x04") {
                    continue;
                }
                let l_name_len = r16(local_off + 26).unwrap_or(0) as usize;
                let l_extra_len = r16(local_off + 28).unwrap_or(0) as usize;
                let payload_start = local_off + 30 + l_name_len + l_extra_len;
                let Some(comp_slice) = data.get(payload_start..payload_start.saturating_add(comp_sz)) else {
                    continue;
                };
                if let Some(xml) = decompress_zip_entry(method, comp_slice, uncomp_sz) {
                    entries.insert(norm, xml);
                    parsed_cd = true;
                }
            }
        }
    }

    // Fallback: sequential local file header scan if EOCD missing
    if !parsed_cd {
        let mut cur = 0usize;
        while cur + 30 <= data.len() {
            if data.get(cur..cur + 4) != Some(b"PK\x03\x04") {
                break;
            }
            let method = r16(cur + 8).unwrap_or(0);
            let comp_sz = r32(cur + 18).unwrap_or(0) as usize;
            let uncomp_sz = r32(cur + 22).unwrap_or(0) as usize;
            let name_len = r16(cur + 26).unwrap_or(0) as usize;
            let extra_len = r16(cur + 28).unwrap_or(0) as usize;
            let name_bytes = data.get(cur + 30..cur + 30 + name_len).unwrap_or(&[]);
            let norm = normalize_zip_path(&String::from_utf8_lossy(name_bytes));
            let payload_start = cur + 30 + name_len + extra_len;
            if comp_sz == 0 || payload_start + comp_sz > data.len() {
                break;
            }
            if norm.ends_with(".model") && uncomp_sz <= 128 * 1024 * 1024 {
                if let Some(xml) =
                    decompress_zip_entry(method, &data[payload_start..payload_start + comp_sz], uncomp_sz)
                {
                    entries.insert(norm, xml);
                }
            }
            cur = payload_start + comp_sz;
        }
    }

    entries
}

fn decompress_zip_entry(method: u16, comp: &[u8], uncomp_hint: usize) -> Option<String> {
    let raw = match method {
        0 => comp.to_vec(),
        8 => {
            let mut dec = DeflateDecoder::new(comp);
            let mut out = Vec::with_capacity(uncomp_hint.min(32 * 1024 * 1024));
            dec.read_to_end(&mut out).ok()?;
            out
        }
        _ => return None,
    };
    String::from_utf8(raw).ok()
}

/// Read an XML attribute value (supports double or single quotes, namespace-insensitive match).
fn xml_attr<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let bytes = attrs.as_bytes();
    let mut i = 0usize;
    let n = bytes.len();
    while i < n {
        while i < n && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= n {
            break;
        }
        let name_start = i;
        while i < n && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'/' {
            i += 1;
        }
        let raw_name = &attrs[name_start..i];
        let local_name = raw_name.rsplit(':').next().unwrap_or(raw_name);
        while i < n && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= n || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < n && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= n {
            break;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            continue;
        }
        i += 1;
        let val_start = i;
        while i < n && bytes[i] != quote {
            i += 1;
        }
        let val = &attrs[val_start..i];
        if i < n {
            i += 1;
        }
        if local_name.eq_ignore_ascii_case(key) || raw_name.eq_ignore_ascii_case(key) {
            return Some(val);
        }
    }
    None
}

fn parse_hex_color(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() < 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some([r, g, b])
}

#[derive(Clone, Copy)]
struct Mat3mf([f32; 12]);

impl Mat3mf {
    const IDENTITY: Self = Self([
        1.0, 0.0, 0.0,
        0.0, 1.0, 0.0,
        0.0, 0.0, 1.0,
        0.0, 0.0, 0.0,
    ]);

    fn parse(s: &str) -> Self {
        let mut vals = [0.0f32; 12];
        let mut cnt = 0usize;
        for tok in s.split_whitespace() {
            if cnt < 12 {
                if let Ok(v) = tok.parse::<f32>() {
                    if v.is_finite() {
                        vals[cnt] = v;
                        cnt += 1;
                    }
                }
            }
        }
        if cnt == 12 {
            Self(vals)
        } else {
            Self::IDENTITY
        }
    }

    #[inline]
    fn apply(self, v: Vec3) -> Vec3 {
        let m = self.0;
        Vec3(
            v.0 * m[0] + v.1 * m[3] + v.2 * m[6] + m[9],
            v.0 * m[1] + v.1 * m[4] + v.2 * m[7] + m[10],
            v.0 * m[2] + v.1 * m[5] + v.2 * m[8] + m[11],
        )
    }

    /// Row-vector composition: `self` applied first, then `outer` (`p * self * outer`).
    fn mul(self, outer: Self) -> Self {
        let a = self.0;
        let b = outer.0;
        let mut r = [0.0f32; 12];
        for row in 0..3 {
            for col in 0..3 {
                r[row * 3 + col] = a[row * 3] * b[col]
                    + a[row * 3 + 1] * b[3 + col]
                    + a[row * 3 + 2] * b[6 + col];
            }
        }
        for col in 0..3 {
            r[9 + col] = a[9] * b[col] + a[10] * b[3 + col] + a[11] * b[6 + col] + b[9 + col];
        }
        Self(r)
    }

    #[inline]
    fn det(self) -> f32 {
        let m = self.0;
        m[0] * (m[4] * m[8] - m[5] * m[7])
            - m[1] * (m[3] * m[8] - m[5] * m[6])
            + m[2] * (m[3] * m[7] - m[4] * m[6])
    }
}

struct Model3mfTri {
    v1: usize,
    v2: usize,
    v3: usize,
    color: Option<[u8; 3]>,
}

struct Model3mfComp {
    object_id: u32,
    ext_path: Option<String>,
    transform: Mat3mf,
}

struct Model3mfObject {
    verts: Vec<Vec3>,
    tris: Vec<Model3mfTri>,
    components: Vec<Model3mfComp>,
    default_color: Option<[u8; 3]>,
}

struct Parsed3mfModel {
    unit_to_mm: f32,
    objects: HashMap<u32, Model3mfObject>,
    build_items: Vec<(u32, Mat3mf)>,
}

fn parse_3mf_model_xml(xml: &str) -> Parsed3mfModel {
    let mut unit_to_mm = 1.0f32;
    let mut palettes: HashMap<u32, Vec<[u8; 3]>> = HashMap::new();
    let mut objects: HashMap<u32, Model3mfObject> = HashMap::new();
    let mut build_items: Vec<(u32, Mat3mf)> = Vec::new();

    let mut cur_palette_id: Option<u32> = None;
    let mut cur_obj_id: Option<u32> = None;
    let mut cur_obj_pid: Option<u32> = None;
    let mut cur_obj_pindex: Option<usize> = None;
    let mut cur_verts: Vec<Vec3> = Vec::new();
    let mut cur_tris: Vec<Model3mfTri> = Vec::new();
    let mut cur_comps: Vec<Model3mfComp> = Vec::new();

    let bytes = xml.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;

    while i < n {
        let Some(rel_lt) = xml[i..].find('<') else { break };
        i += rel_lt + 1;
        if i >= n {
            break;
        }
        if bytes[i] == b'?' || bytes[i] == b'!' {
            if let Some(gt) = xml[i..].find('>') {
                i += gt + 1;
                continue;
            }
            break;
        }
        let Some(rel_gt) = xml[i..].find('>') else { break };
        let tag_body = &xml[i..i + rel_gt];
        i += rel_gt + 1;

        let trimmed = tag_body.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(close_raw) = trimmed.strip_prefix('/') {
            let local = close_raw
                .split_whitespace()
                .next()
                .unwrap_or("")
                .rsplit(':')
                .next()
                .unwrap_or("");
            if local.eq_ignore_ascii_case("basematerials") || local.eq_ignore_ascii_case("colorgroup") {
                cur_palette_id = None;
            } else if local.eq_ignore_ascii_case("object") {
                if let Some(oid) = cur_obj_id.take() {
                    let default_color = cur_obj_pid
                        .and_then(|pid| palettes.get(&pid))
                        .and_then(|pal| pal.get(cur_obj_pindex.unwrap_or(0)).copied());
                    objects.insert(
                        oid,
                        Model3mfObject {
                            verts: std::mem::take(&mut cur_verts),
                            tris: std::mem::take(&mut cur_tris),
                            components: std::mem::take(&mut cur_comps),
                            default_color,
                        },
                    );
                }
                cur_obj_pid = None;
                cur_obj_pindex = None;
            }
            continue;
        }

        let self_closing = trimmed.ends_with('/');
        let clean = if self_closing {
            trimmed[..trimmed.len() - 1].trim_end()
        } else {
            trimmed
        };
        let mut split_idx = clean.len();
        for (idx, b) in clean.bytes().enumerate() {
            if b.is_ascii_whitespace() {
                split_idx = idx;
                break;
            }
        }
        let raw_tag = &clean[..split_idx];
        let local_tag = raw_tag.rsplit(':').next().unwrap_or(raw_tag);
        let attrs = &clean[split_idx..];

        if local_tag.eq_ignore_ascii_case("model") {
            if let Some(u) = xml_attr(attrs, "unit") {
                unit_to_mm = match u.to_ascii_lowercase().as_str() {
                    "micron" => 0.001,
                    "millimeter" => 1.0,
                    "centimeter" => 10.0,
                    "inch" => 25.4,
                    "foot" => 304.8,
                    "meter" => 1000.0,
                    _ => 1.0,
                };
            }
        } else if local_tag.eq_ignore_ascii_case("basematerials") || local_tag.eq_ignore_ascii_case("colorgroup") {
            if let Some(id) = xml_attr(attrs, "id").and_then(|s| s.parse::<u32>().ok()) {
                palettes.entry(id).or_default();
                if !self_closing {
                    cur_palette_id = Some(id);
                }
            }
        } else if local_tag.eq_ignore_ascii_case("base") || local_tag.eq_ignore_ascii_case("color") {
            if let Some(pid) = cur_palette_id {
                let c = xml_attr(attrs, "displaycolor")
                    .or_else(|| xml_attr(attrs, "color"))
                    .and_then(parse_hex_color)
                    .unwrap_or([216, 224, 236]);
                if let Some(pal) = palettes.get_mut(&pid) {
                    pal.push(c);
                }
            }
        } else if local_tag.eq_ignore_ascii_case("object") {
            if let Some(id) = xml_attr(attrs, "id").and_then(|s| s.parse::<u32>().ok()) {
                cur_obj_id = Some(id);
                cur_obj_pid = xml_attr(attrs, "pid").and_then(|s| s.parse::<u32>().ok());
                cur_obj_pindex = xml_attr(attrs, "pindex").and_then(|s| s.parse::<usize>().ok());
                cur_verts.clear();
                cur_tris.clear();
                cur_comps.clear();
            }
        } else if local_tag.eq_ignore_ascii_case("vertex") {
            if cur_obj_id.is_some() {
                if let (Some(x), Some(y), Some(z)) = (
                    xml_attr(attrs, "x").and_then(|s| s.parse::<f32>().ok()),
                    xml_attr(attrs, "y").and_then(|s| s.parse::<f32>().ok()),
                    xml_attr(attrs, "z").and_then(|s| s.parse::<f32>().ok()),
                ) {
                    if x.is_finite() && y.is_finite() && z.is_finite() {
                        cur_verts.push(Vec3(x, y, z));
                    }
                }
            }
        } else if local_tag.eq_ignore_ascii_case("triangle") {
            if cur_obj_id.is_some() && cur_tris.len() < 4_000_000 {
                if let (Some(v1), Some(v2), Some(v3)) = (
                    xml_attr(attrs, "v1").and_then(|s| s.parse::<usize>().ok()),
                    xml_attr(attrs, "v2").and_then(|s| s.parse::<usize>().ok()),
                    xml_attr(attrs, "v3").and_then(|s| s.parse::<usize>().ok()),
                ) {
                    let pid = xml_attr(attrs, "pid")
                        .and_then(|s| s.parse::<u32>().ok())
                        .or(cur_obj_pid);
                    let p1 = xml_attr(attrs, "p1")
                        .and_then(|s| s.parse::<usize>().ok())
                        .or(cur_obj_pindex);
                    let color = pid
                        .and_then(|p| palettes.get(&p))
                        .and_then(|pal| p1.and_then(|idx| pal.get(idx).copied()));
                    cur_tris.push(Model3mfTri { v1, v2, v3, color });
                }
            }
        } else if local_tag.eq_ignore_ascii_case("component") {
            if cur_obj_id.is_some() {
                if let Some(oid) = xml_attr(attrs, "objectid").and_then(|s| s.parse::<u32>().ok()) {
                    let ext_path = xml_attr(attrs, "path").map(normalize_zip_path);
                    let xf = xml_attr(attrs, "transform")
                        .map(Mat3mf::parse)
                        .unwrap_or(Mat3mf::IDENTITY);
                    cur_comps.push(Model3mfComp {
                        object_id: oid,
                        ext_path,
                        transform: xf,
                    });
                }
            }
        } else if local_tag.eq_ignore_ascii_case("item") {
            if let Some(oid) = xml_attr(attrs, "objectid").and_then(|s| s.parse::<u32>().ok()) {
                let xf = xml_attr(attrs, "transform")
                    .map(Mat3mf::parse)
                    .unwrap_or(Mat3mf::IDENTITY);
                build_items.push((oid, xf));
            }
        }
    }

    Parsed3mfModel {
        unit_to_mm,
        objects,
        build_items,
    }
}

fn emit_3mf_object_recursive(
    models: &HashMap<String, Parsed3mfModel>,
    model_key: &str,
    object_id: u32,
    xf: Mat3mf,
    unit_scale: f32,
    depth: u8,
    out: &mut Vec<Tri>,
) {
    if depth > 12 || out.len() >= 4_000_000 {
        return;
    }
    let Some(model) = models.get(model_key) else {
        return;
    };
    let Some(obj) = model.objects.get(&object_id) else {
        return;
    };
    let scale = unit_scale;
    if !obj.tris.is_empty() && !obj.verts.is_empty() {
        let vlen = obj.verts.len();
        let mirrored = xf.det() < 0.0;
        for t in &obj.tris {
            if t.v1 < vlen && t.v2 < vlen && t.v3 < vlen {
                let p0 = xf.apply(obj.verts[t.v1]);
                let p1 = xf.apply(obj.verts[t.v2]);
                let p2 = xf.apply(obj.verts[t.v3]);
                // 3MF is Z-up -> convert to renderer Y-up: (x, z, -y) in millimeters.
                // Preserve outward CCW winding when a component transform has negative determinant (mirroring).
                let v0 = Vec3(p0.0 * scale, p0.2 * scale, -p0.1 * scale);
                let v1 = Vec3(p1.0 * scale, p1.2 * scale, -p1.1 * scale);
                let v2 = Vec3(p2.0 * scale, p2.2 * scale, -p2.1 * scale);
                let (v1, v2) = if mirrored { (v2, v1) } else { (v1, v2) };
                out.push(Tri {
                    v0,
                    v1,
                    v2,
                    color: t.color.or(obj.default_color),
                    uv0: [-1.0, -1.0],
                    uv1: [-1.0, -1.0],
                    uv2: [-1.0, -1.0],
                    tex_idx: None,
                    double_sided: true,
                    unlit: false,
                });
            }
        }
    }
    for comp in &obj.components {
        let target_key = comp.ext_path.as_deref().unwrap_or(model_key);
        let child_xf = comp.transform.mul(xf);
        let child_scale = models
            .get(target_key)
            .map_or(scale, |m| m.unit_to_mm);
        emit_3mf_object_recursive(
            models,
            target_key,
            comp.object_id,
            child_xf,
            child_scale,
            depth + 1,
            out,
        );
    }
}

fn parse_3mf(data: &[u8]) -> Option<Vec<Tri>> {
    let xml_entries = extract_3mf_model_entries(data);
    if xml_entries.is_empty() {
        return None;
    }
    let mut parsed: HashMap<String, Parsed3mfModel> = HashMap::with_capacity(xml_entries.len());
    for (k, xml) in &xml_entries {
        parsed.insert(k.clone(), parse_3mf_model_xml(xml));
    }

    // Choose primary root `.model` file deterministically (prefer `3d/3dmodel.model`, else sorted first with `<build>`)
    let mut sorted_keys: Vec<String> = parsed.keys().cloned().collect();
    sorted_keys.sort();
    let root_key = if parsed.contains_key("3d/3dmodel.model") {
        "3d/3dmodel.model".to_string()
    } else if let Some(k) = sorted_keys.iter().find(|k| !parsed[*k].build_items.is_empty()) {
        k.clone()
    } else {
        sorted_keys.first()?.clone()
    };

    let mut tris = Vec::new();
    if let Some(root) = parsed.get(&root_key) {
        let unit = root.unit_to_mm;
        if !root.build_items.is_empty() {
            for &(oid, xf) in &root.build_items {
                emit_3mf_object_recursive(&parsed, &root_key, oid, xf, unit, 0, &mut tris);
            }
        } else {
            let mut ids: Vec<u32> = root.objects.keys().copied().collect();
            ids.sort_unstable();
            for oid in ids {
                emit_3mf_object_recursive(
                    &parsed,
                    &root_key,
                    oid,
                    Mat3mf::IDENTITY,
                    unit,
                    0,
                    &mut tris,
                );
            }
        }
    }

    // Fallback: if build referenced missing IDs, collect all mesh objects deterministically across all `.model` parts
    if tris.is_empty() {
        for k in &sorted_keys {
            let m = &parsed[k];
            let mut ids: Vec<u32> = m.objects.keys().copied().collect();
            ids.sort_unstable();
            for oid in ids {
                if !m.objects[&oid].tris.is_empty() {
                    emit_3mf_object_recursive(
                        &parsed,
                        k,
                        oid,
                        Mat3mf::IDENTITY,
                        m.unit_to_mm,
                        0,
                        &mut tris,
                    );
                }
            }
        }
    }

    if tris.is_empty() { None } else { Some(tris) }
}

/// Native Pure-Rust Blender `.blend` (v2.6–v5.0, Uncompressed / Gzip / Zstd) SDNA 3D Mesh & Packed Texture Parser.
/// Parses the self-describing `DNA1` schema at the end of the `.blend` stream so it works across
/// classic `MVert`/`MPoly`/`MLoop` (Blender 2.6–3.x) AND modern `CustomData` (`position`/`.corner_vert`/
/// `face_offset_indices` in Blender 4.0–5.0), plus `Object.obmat`, `Material.r/g/b`, and `Image -> PackedFile` textures!
fn parse_blend(data: &[u8]) -> Option<(Vec<Tri>, Vec<(u32, u32, Vec<u8>)>)> {
    use std::io::Read;

    // 1. Decompress Multi-Frame Seekable Zstd (Blender 3.0–5.0!), Gzip, or raw BLENDER stream
    let max_decomp: usize = 256 * 1024 * 1024;
    let owned_buf: Vec<u8>;
    let raw: &[u8] = if data.len() >= 12 && data.starts_with(b"BLENDER") {
        data
    } else if data.len() >= 4 && data[0..4] == [0x28, 0xB5, 0x2F, 0xFD] {
        // Blender writes Seekable Multi-Frame Zstd (multiple concatenated 6 MB frames + trailing
        // skippable seek-table frame `0x184D2A5E`). Loop across ALL frames until `DNA1` / EOF!
        let mut out = Vec::with_capacity((data.len().saturating_mul(4)).min(32 * 1024 * 1024));
        let mut tmp = [0u8; 65536];
        let mut fpos = 0usize;
        while fpos + 4 <= data.len() && out.len() < max_decomp {
            let magic = u32::from_le_bytes([data[fpos], data[fpos + 1], data[fpos + 2], data[fpos + 3]]);
            if (magic & 0xFFFF_FFF0) == 0x184D_2A50 {
                // Zstd Skippable Frame (e.g. Blender seek table)
                if fpos + 8 > data.len() {
                    break;
                }
                let skip_len = u32::from_le_bytes([data[fpos + 4], data[fpos + 5], data[fpos + 6], data[fpos + 7]]) as usize;
                let Some(next) = fpos.checked_add(8).and_then(|v| v.checked_add(skip_len)) else { break };
                fpos = next;
                continue;
            }
            if magic != 0xFD2F_B528 {
                break;
            }
            let mut cur = std::io::Cursor::new(&data[fpos..]);
            let Ok(mut dec) = ruzstd::StreamingDecoder::new(&mut cur) else { break };
            loop {
                match dec.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(n) => {
                        let take = n.min(max_decomp.saturating_sub(out.len()));
                        out.extend_from_slice(&tmp[..take]);
                        if out.len() >= max_decomp {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let consumed = cur.position() as usize;
            if consumed == 0 {
                break;
            }
            fpos += consumed;
        }
        owned_buf = out;
        &owned_buf
    } else if data.len() >= 2 && data[0] == 0x1F && data[1] == 0x8B {
        let mut dec = flate2::read::GzDecoder::new(std::io::Cursor::new(data));
        let mut out = Vec::with_capacity((data.len().saturating_mul(4)).min(16 * 1024 * 1024));
        let mut tmp = [0u8; 65536];
        loop {
            match dec.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => {
                    let take = n.min(max_decomp.saturating_sub(out.len()));
                    out.extend_from_slice(&tmp[..take]);
                    if out.len() >= max_decomp {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        owned_buf = out;
        &owned_buf
    } else {
        return None;
    };

    if raw.len() < 32 || !raw.starts_with(b"BLENDER") {
        return None;
    }

    // 2. Parse classic (12-byte) vs Blender 5.0 large-header (`BLENDER17-01v0500`)
    let (hdr_len, ptr_size, big_endian, large_bhead) = if raw[7].is_ascii_digit() && raw[8].is_ascii_digit() {
        let hl = ((raw[7] - b'0') as usize) * 10 + ((raw[8] - b'0') as usize);
        if hl < 12 || hl > 64 || hl > raw.len() {
            return None;
        }
        let be = raw.get(12).copied() == Some(b'V');
        (hl, 8usize, be, true)
    } else {
        let ps = if raw[7] == b'-' { 8usize } else if raw[7] == b'_' { 4usize } else { return None };
        let be = raw[8] == b'V';
        (12usize, ps, be, false)
    };

    let ru16 = |b: &[u8]| -> u16 {
        if big_endian { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) }
    };
    let ru32 = |b: &[u8]| -> u32 {
        if big_endian { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }
    };
    let ri32 = |b: &[u8]| -> i32 { ru32(b) as i32 };
    let ru64 = |b: &[u8]| -> u64 {
        if big_endian {
            u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
        } else {
            u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
        }
    };
    let rf32 = |b: &[u8]| -> f32 { f32::from_bits(ru32(b)) };
    let rptr = |b: &[u8]| -> u64 {
        if ptr_size == 8 { ru64(b) } else { ru32(b) as u64 }
    };

    #[derive(Clone, Copy)]
    struct BlendBlock {
        old_ptr: u64,
        start: usize,
        len: usize,
    }

    let bhead_sz = if large_bhead { 32 } else if ptr_size == 8 { 24 } else { 20 };
    let mut blocks_by_ptr: HashMap<u64, BlendBlock> = HashMap::new();
    // Blender 5.0 writes stack-allocated `AttributeArray` `DATA` blocks right after each `ID` block
    // reusing the SAME stack `old_ptr` across different Meshes/Materials/Images!
    // Scope every `DATA` block to its owning top-level `ID` block first, falling back to `blocks_by_ptr`.
    let mut local_data_by_owner: HashMap<(u64, u64), BlendBlock> = HashMap::new();
    let mut mesh_blocks: Vec<BlendBlock> = Vec::new();
    let mut obj_blocks: Vec<BlendBlock> = Vec::new();
    let mut img_blocks: Vec<BlendBlock> = Vec::new();
    let mut dna_range: Option<(usize, usize)> = None;
    let mut cur_owner_id: u64 = 0;

    let mut pos = hdr_len;
    while pos + bhead_sz <= raw.len() {
        let code = [raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]];
        let (len, old_ptr) = if large_bhead {
            let op = ru64(&raw[pos + 8..pos + 16]);
            let blen = ru64(&raw[pos + 16..pos + 24]) as usize;
            (blen, op)
        } else if ptr_size == 8 {
            let blen = ru32(&raw[pos + 4..pos + 8]) as usize;
            let op = ru64(&raw[pos + 8..pos + 16]);
            (blen, op)
        } else {
            let blen = ru32(&raw[pos + 4..pos + 8]) as usize;
            let op = ru32(&raw[pos + 8..pos + 12]) as u64;
            (blen, op)
        };
        let d_start = pos + bhead_sz;
        let Some(d_end) = d_start.checked_add(len) else { break };
        if d_end > raw.len() {
            break;
        }
        if &code == b"ENDB" {
            break;
        }
        let blk = BlendBlock { old_ptr, start: d_start, len };
        if &code == b"DATA" {
            if old_ptr != 0 {
                if cur_owner_id != 0 {
                    local_data_by_owner.insert((cur_owner_id, old_ptr), blk);
                }
                blocks_by_ptr.insert(old_ptr, blk);
            }
        } else {
            cur_owner_id = old_ptr;
            if old_ptr != 0 {
                blocks_by_ptr.insert(old_ptr, blk);
            }
        }
        if &code == b"DNA1" {
            dna_range = Some((d_start, d_end));
        } else if code[0] == b'M' && code[1] == b'E' && code[2] == 0 && code[3] == 0 {
            mesh_blocks.push(blk);
        } else if code[0] == b'O' && code[1] == b'B' && code[2] == 0 && code[3] == 0 {
            obj_blocks.push(blk);
        } else if code[0] == b'I' && code[1] == b'M' && code[2] == 0 && code[3] == 0 {
            img_blocks.push(blk);
        }
        pos = d_end;
    }

    if mesh_blocks.is_empty() {
        return None;
    }
    let (dna_s, dna_e) = dna_range?;
    let dna = &raw[dna_s..dna_e];
    if dna.len() < 16 || &dna[0..4] != b"SDNA" {
        return None;
    }

    // 3. Parse self-describing SDNA (`NAME`, `TYPE`, `TLEN`, `STRC`)
    let mut dp = 4usize;
    let align4 = |p: &mut usize| {
        let r = *p & 3;
        if r != 0 {
            *p += 4 - r;
        }
    };
    if dna.get(dp..dp + 4) != Some(b"NAME") {
        return None;
    }
    dp += 4;
    if dp + 4 > dna.len() {
        return None;
    }
    let name_cnt = ru32(&dna[dp..dp + 4]) as usize;
    dp += 4;
    let mut names: Vec<&str> = Vec::with_capacity(name_cnt.min(65536));
    for _ in 0..name_cnt {
        let s0 = dp;
        while dp < dna.len() && dna[dp] != 0 {
            dp += 1;
        }
        names.push(std::str::from_utf8(&dna[s0..dp]).unwrap_or(""));
        if dp < dna.len() {
            dp += 1;
        }
    }
    align4(&mut dp);
    if dna.get(dp..dp + 4) != Some(b"TYPE") {
        return None;
    }
    dp += 4;
    if dp + 4 > dna.len() {
        return None;
    }
    let type_cnt = ru32(&dna[dp..dp + 4]) as usize;
    dp += 4;
    let mut types: Vec<&str> = Vec::with_capacity(type_cnt.min(65536));
    for _ in 0..type_cnt {
        let s0 = dp;
        while dp < dna.len() && dna[dp] != 0 {
            dp += 1;
        }
        types.push(std::str::from_utf8(&dna[s0..dp]).unwrap_or(""));
        if dp < dna.len() {
            dp += 1;
        }
    }
    align4(&mut dp);
    if dna.get(dp..dp + 4) != Some(b"TLEN") {
        return None;
    }
    dp += 4;
    if dp + type_cnt * 2 > dna.len() {
        return None;
    }
    let mut tlens: Vec<usize> = Vec::with_capacity(type_cnt);
    for _ in 0..type_cnt {
        tlens.push(ru16(&dna[dp..dp + 2]) as usize);
        dp += 2;
    }
    align4(&mut dp);
    if dna.get(dp..dp + 4) != Some(b"STRC") {
        return None;
    }
    dp += 4;
    if dp + 4 > dna.len() {
        return None;
    }
    let strc_cnt = ru32(&dna[dp..dp + 4]) as usize;
    dp += 4;

    struct DnaField {
        base_name: String,
        offset: usize,
        size: usize,
    }
    struct DnaStruct {
        size: usize,
        fields: Vec<DnaField>,
    }

    let parse_name_meta = |raw_name: &str| -> (String, bool, usize) {
        let is_ptr = raw_name.starts_with('*') || raw_name.starts_with("(*");
        let mut mul = 1usize;
        let mut rest = raw_name;
        while let Some(lb) = rest.find('[') {
            if let Some(rb) = rest[lb + 1..].find(']') {
                if let Ok(n) = rest[lb + 1..lb + 1 + rb].parse::<usize>() {
                    mul = mul.saturating_mul(n.max(1));
                }
                rest = &rest[lb + 1 + rb + 1..];
            } else {
                break;
            }
        }
        let clean = raw_name
            .trim_start_matches('*')
            .trim_start_matches("(*")
            .split('[')
            .next()
            .unwrap_or("")
            .split(')')
            .next()
            .unwrap_or("")
            .to_string();
        (clean, is_ptr, mul)
    };

    let mut structs_by_name: HashMap<String, DnaStruct> = HashMap::new();
    for _ in 0..strc_cnt {
        if dp + 4 > dna.len() {
            break;
        }
        let s_type_idx = ru16(&dna[dp..dp + 2]) as usize;
        let f_cnt = ru16(&dna[dp + 2..dp + 4]) as usize;
        dp += 4;
        let s_name = types.get(s_type_idx).copied().unwrap_or("").to_string();
        let s_size = tlens.get(s_type_idx).copied().unwrap_or(0);
        let mut fields = Vec::with_capacity(f_cnt);
        let mut off = 0usize;
        for _ in 0..f_cnt {
            if dp + 4 > dna.len() {
                break;
            }
            let f_type_idx = ru16(&dna[dp..dp + 2]) as usize;
            let f_name_idx = ru16(&dna[dp + 2..dp + 4]) as usize;
            dp += 4;
            let raw_fname = names.get(f_name_idx).copied().unwrap_or("");
            let (base_name, is_ptr, arr_mul) = parse_name_meta(raw_fname);
            let elem_sz = if is_ptr { ptr_size } else { tlens.get(f_type_idx).copied().unwrap_or(0) };
            let f_sz = elem_sz.saturating_mul(arr_mul);
            fields.push(DnaField { base_name, offset: off, size: f_sz });
            off = off.saturating_add(f_sz);
        }
        structs_by_name.insert(s_name, DnaStruct { size: s_size, fields });
    }

    let field_off = |sname: &str, fname: &str| -> Option<(usize, usize)> {
        let st = structs_by_name.get(sname)?;
        st.fields.iter().find(|f| f.base_name == fname).map(|f| (f.offset, f.size))
    };
    let struct_sz = |sname: &str| -> usize {
        structs_by_name.get(sname).map_or(0, |s| s.size)
    };

    let read_id_name = |blk: BlendBlock| -> String {
        if let Some((no, nsz)) = field_off("ID", "name") {
            if blk.len >= no + 2 {
                let sl = &raw[blk.start + no..blk.start + (no + nsz.min(128)).min(blk.len)];
                let nul = sl.iter().position(|&b| b == 0).unwrap_or(sl.len());
                let full = std::str::from_utf8(&sl[..nul]).unwrap_or("");
                return full.get(2..).unwrap_or(full).to_string();
            }
        }
        String::new()
    };

    let get_blk = |owner_id: u64, ptr: u64| -> Option<&BlendBlock> {
        if ptr == 0 {
            return None;
        }
        local_data_by_owner
            .get(&(owner_id, ptr))
            .or_else(|| blocks_by_ptr.get(&ptr))
    };

    // 4. Decode packed Image textures (`IM` -> `packedfile` OR Blender 3+/5+ `packedfiles` -> `ImagePackedFile.packedfile` -> `PackedFile.data`)
    let mut decoded_textures: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    let mut img_ptr_to_slot: HashMap<u64, (u16, String)> = HashMap::new();
    let im_pf_off = field_off("Image", "packedfile").map(|x| x.0);
    let im_pfs_off = field_off("Image", "packedfiles").map(|x| x.0);
    let ipf_pf_off = field_off("ImagePackedFile", "packedfile").map(|x| x.0);
    let pf_sz_off = field_off("PackedFile", "size").map(|x| x.0);
    let pf_data_off = field_off("PackedFile", "data").map(|x| x.0);
    let lb_first_off = field_off("ListBase", "first").map(|x| x.0).unwrap_or(0);
    if let (Some(pf_sz), Some(pf_dt)) = (pf_sz_off, pf_data_off) {
        let mut try_decode_pf = |ib: BlendBlock, pf_ptr: u64| -> bool {
            if pf_ptr == 0 || decoded_textures.len() >= 48 {
                return false;
            }
            let Some(pf_blk) = get_blk(ib.old_ptr, pf_ptr) else { return false };
            if pf_blk.len < pf_sz + 4 || pf_blk.len < pf_dt + ptr_size {
                return false;
            }
            let data_ptr = rptr(&raw[pf_blk.start + pf_dt..pf_blk.start + pf_dt + ptr_size]);
            let declared_sz = ri32(&raw[pf_blk.start + pf_sz..pf_blk.start + pf_sz + 4]).max(0) as usize;
            let Some(img_blk) = get_blk(ib.old_ptr, data_ptr) else { return false };
            let use_len = if declared_sz > 0 { declared_sz.min(img_blk.len) } else { img_blk.len };
            let bytes = &raw[img_blk.start..img_blk.start + use_len];
            if let Ok(dyn_img) = image::load_from_memory(bytes) {
                let rgba = dyn_img.to_rgba8();
                if rgba.width() >= 16 && rgba.height() >= 16 {
                    let slot = decoded_textures.len() as u16;
                    let nm = read_id_name(ib);
                    decoded_textures.push((rgba.width(), rgba.height(), rgba.into_raw()));
                    img_ptr_to_slot.insert(ib.old_ptr, (slot, nm));
                    return true;
                }
            }
            false
        };
        for ib in &img_blocks {
            let mut decoded = false;
            if let Some(im_pf) = im_pf_off {
                if ib.len >= im_pf + ptr_size {
                    let pf_ptr = rptr(&raw[ib.start + im_pf..ib.start + im_pf + ptr_size]);
                    decoded = try_decode_pf(*ib, pf_ptr);
                }
            }
            if !decoded {
                if let (Some(im_pfs), Some(ipf_pf)) = (im_pfs_off, ipf_pf_off) {
                    if ib.len >= im_pfs + lb_first_off + ptr_size {
                        let ipf_ptr = rptr(&raw[ib.start + im_pfs + lb_first_off..ib.start + im_pfs + lb_first_off + ptr_size]);
                        if let Some(ipf_blk) = get_blk(ib.old_ptr, ipf_ptr) {
                            if ipf_blk.len >= ipf_pf + ptr_size {
                                let pf_ptr = rptr(&raw[ipf_blk.start + ipf_pf..ipf_blk.start + ipf_pf + ptr_size]);
                                let _ = try_decode_pf(*ib, pf_ptr);
                            }
                        }
                    }
                }
            }
        }
    }

    // Resolve `Material.nodetree -> bNodeTree.nodes.first -> bNode.next -> bNode.id -> Image` per-material packed texture!
    let mat_nt_off = field_off("Material", "nodetree").map(|x| x.0);
    let nt_nodes_off = field_off("bNodeTree", "nodes").map(|x| x.0);
    let bn_next_off = field_off("bNode", "next").map(|x| x.0).unwrap_or(0);
    let bn_id_off = field_off("bNode", "id").map(|x| x.0);
    let resolve_mat_tex = |mat_blk: BlendBlock| -> Option<u16> {
        let (nt_o, nts_o, id_o) = (mat_nt_off?, nt_nodes_off?, bn_id_off?);
        if mat_blk.len < nt_o + ptr_size {
            return None;
        }
        let nt_ptr = rptr(&raw[mat_blk.start + nt_o..mat_blk.start + nt_o + ptr_size]);
        let nt_blk = get_blk(mat_blk.old_ptr, nt_ptr)?;
        if nt_blk.len < nts_o + lb_first_off + ptr_size {
            return None;
        }
        let mut node_ptr = rptr(&raw[nt_blk.start + nts_o + lb_first_off..nt_blk.start + nts_o + lb_first_off + ptr_size]);
        let mut best: Option<(i32, u16)> = None;
        let mut steps = 0usize;
        while node_ptr != 0 && steps < 256 {
            steps += 1;
            let Some(nb) = get_blk(mat_blk.old_ptr, node_ptr) else { break };
            if nb.len >= id_o + ptr_size {
                let id_ptr = rptr(&raw[nb.start + id_o..nb.start + id_o + ptr_size]);
                if let Some((slot, nm)) = img_ptr_to_slot.get(&id_ptr) {
                    let low = nm.to_ascii_lowercase();
                    let score = if low.contains("diffuse") || low.contains("albedo") || low.contains("basecolor") || low.contains("base_color") {
                        100
                    } else if low.contains("spec") || low.contains("normal") || low.contains("rough") || low.contains("metal") || low.contains("mask") || low.contains("bump") || low.contains("ilm") {
                        -20
                    } else {
                        50
                    };
                    if best.map_or(true, |(bs, _)| score > bs) {
                        best = Some((score, *slot));
                    }
                }
            }
            if nb.len >= bn_next_off + ptr_size {
                node_ptr = rptr(&raw[nb.start + bn_next_off..nb.start + bn_next_off + ptr_size]);
            } else {
                break;
            }
        }
        best.map(|(_, s)| s)
    };

    // Helper to read Blender 5.0+ `Mesh.attribute_storage` (`AttributeStorage.dna_attributes` -> `Attribute` -> `AttributeArray.data`)
    let as_attrs_off = field_off("AttributeStorage", "dna_attributes").map(|x| x.0);
    let as_num_off = field_off("AttributeStorage", "dna_attributes_num").map(|x| x.0);
    let attr_sz = struct_sz("Attribute");
    let attr_name_off = field_off("Attribute", "name").map(|x| x.0);
    let attr_dtype_off = field_off("Attribute", "data_type").map(|x| x.0);
    let attr_stype_off = field_off("Attribute", "storage_type").map(|x| x.0);
    let attr_data_off = field_off("Attribute", "data").map(|x| x.0);
    let aa_data_off = field_off("AttributeArray", "data").map(|x| x.0);

    let find_attr_storage_block = |owner_id: u64, mesh_slice: &[u8], want_name: Option<&str>, want_dtype: Option<i16>| -> Option<BlendBlock> {
        let (as_off, _) = field_off("Mesh", "attribute_storage")?;
        let ptr_off = as_off + as_attrs_off?;
        let num_off = as_off + as_num_off?;
        if mesh_slice.len() < ptr_off + ptr_size || mesh_slice.len() < num_off + 4 || attr_sz == 0 {
            return None;
        }
        let num = ri32(&mesh_slice[num_off..num_off + 4]).clamp(0, 512) as usize;
        let arr_ptr = rptr(&mesh_slice[ptr_off..ptr_off + ptr_size]);
        let arr_blk = get_blk(owner_id, arr_ptr)?;
        let (no, dto, sto, doff, aado) = (attr_name_off?, attr_dtype_off?, attr_stype_off?, attr_data_off?, aa_data_off?);
        for ai in 0..num {
            let base = arr_blk.start + ai * attr_sz;
            if base + attr_sz > arr_blk.start + arr_blk.len {
                break;
            }
            let stype = raw[base + sto] as i8;
            if stype != 0 {
                continue; // 0 = AttributeArray
            }
            let dtype = ru16(&raw[base + dto..base + dto + 2]) as i16;
            if let Some(wd) = want_dtype {
                if dtype != wd {
                    continue;
                }
            }
            if let Some(wn) = want_name {
                let nptr = rptr(&raw[base + no..base + no + ptr_size]);
                let Some(nblk) = get_blk(owner_id, nptr) else { continue };
                let ns = &raw[nblk.start..nblk.start + nblk.len.min(128)];
                let nul = ns.iter().position(|&b| b == 0).unwrap_or(ns.len());
                let aname = std::str::from_utf8(&ns[..nul]).unwrap_or("");
                if aname != wn {
                    continue;
                }
            }
            let aa_ptr = rptr(&raw[base + doff..base + doff + ptr_size]);
            let Some(aa_blk) = get_blk(owner_id, aa_ptr) else { continue };
            if aa_blk.len >= aado + ptr_size {
                let data_ptr = rptr(&raw[aa_blk.start + aado..aa_blk.start + aado + ptr_size]);
                if let Some(&dblk) = get_blk(owner_id, data_ptr) {
                    return Some(dblk);
                }
            }
        }
        None
    };

    // Helper to read `CustomData` layers (matches by exact name first so Blender 3.x / 4.x / 5.0 enum shifts never break!)
    let cd_totlayer_off = field_off("CustomData", "totlayer").map(|x| x.0);
    let cd_layers_off = field_off("CustomData", "layers").map(|x| x.0);
    let cdl_sz = struct_sz("CustomDataLayer");
    let cdl_type_off = field_off("CustomDataLayer", "type").map(|x| x.0);
    let cdl_name_off = field_off("CustomDataLayer", "name");
    let cdl_data_off = field_off("CustomDataLayer", "data").map(|x| x.0);

    let find_cd_layer_block = |owner_id: u64, mesh_slice: &[u8], cd_field: &str, want_name: Option<&str>, want_type: Option<i32>| -> Option<BlendBlock> {
        let (cd_off, _) = field_off("Mesh", cd_field)?;
        let tot_off = cd_off + cd_totlayer_off?;
        let lay_off = cd_off + cd_layers_off?;
        if mesh_slice.len() < tot_off + 4 || mesh_slice.len() < lay_off + ptr_size || cdl_sz == 0 {
            return None;
        }
        let tot = ri32(&mesh_slice[tot_off..tot_off + 4]).clamp(0, 512) as usize;
        let layers_ptr = rptr(&mesh_slice[lay_off..lay_off + ptr_size]);
        let layers_blk = get_blk(owner_id, layers_ptr)?;
        let lt_off = cdl_type_off?;
        let ld_off = cdl_data_off?;
        let (ln_off, ln_sz) = cdl_name_off?;
        for li in 0..tot {
            let base = layers_blk.start + li * cdl_sz;
            if base + cdl_sz > layers_blk.start + layers_blk.len {
                break;
            }
            let ltype = ri32(&raw[base + lt_off..base + lt_off + 4]);
            if let Some(wt) = want_type {
                if ltype != wt {
                    continue;
                }
            }
            if let Some(wn) = want_name {
                let nb = &raw[base + ln_off..base + ln_off + ln_sz.min(128)];
                let nul = nb.iter().position(|&b| b == 0).unwrap_or(nb.len());
                let lname = std::str::from_utf8(&nb[..nul]).unwrap_or("");
                if lname != wn {
                    continue;
                }
            }
            let dptr = rptr(&raw[base + ld_off..base + ld_off + ptr_size]);
            if let Some(&dblk) = get_blk(owner_id, dptr) {
                return Some(dblk);
            }
        }
        None
    };

    // 5. Parse all `Mesh` (`ME`) blocks into local-space triangle lists
    struct ParsedBlendMesh {
        tris: Vec<Tri>,
    }
    let mut parsed_meshes: HashMap<u64, ParsedBlendMesh> = HashMap::new();

    let mvert_sz = struct_sz("MVert");
    let mvert_co_off = field_off("MVert", "co").map(|x| x.0);
    let mpoly_sz = struct_sz("MPoly");
    let mpoly_ls_off = field_off("MPoly", "loopstart").map(|x| x.0);
    let mpoly_tl_off = field_off("MPoly", "totloop").map(|x| x.0);
    let mpoly_mat_off = field_off("MPoly", "mat_nr").map(|x| x.0);
    let mloop_sz = struct_sz("MLoop");
    let mloop_v_off = field_off("MLoop", "v").map(|x| x.0);
    let mloopuv_sz = struct_sz("MLoopUV");
    let mloopuv_uv_off = field_off("MLoopUV", "uv").map(|x| x.0);
    let mface_sz = struct_sz("MFace");
    let mface_v1 = field_off("MFace", "v1").map(|x| x.0);
    let mface_v2 = field_off("MFace", "v2").map(|x| x.0);
    let mface_v3 = field_off("MFace", "v3").map(|x| x.0);
    let mface_v4 = field_off("MFace", "v4").map(|x| x.0);
    let mat_r_off = field_off("Material", "r").map(|x| x.0);
    let mat_g_off = field_off("Material", "g").map(|x| x.0);
    let mat_b_off = field_off("Material", "b").map(|x| x.0);

    const MAX_TRIS: usize = 1_500_000;
    let default_tex_slot = if decoded_textures.len() == 1 { Some(0u16) } else { None };

    for mb in &mesh_blocks {
        let ms = &raw[mb.start..mb.start + mb.len];
        let read_i32_field = |fname: &str| -> Option<i32> {
            let (off, _) = field_off("Mesh", fname)?;
            if ms.len() >= off + 4 { Some(ri32(&ms[off..off + 4])) } else { None }
        };
        let read_i16_field = |fname: &str| -> Option<i16> {
            let (off, _) = field_off("Mesh", fname)?;
            if ms.len() >= off + 2 { Some(ru16(&ms[off..off + 2]) as i16) } else { None }
        };
        let read_ptr_field = |fname: &str| -> Option<u64> {
            let (off, _) = field_off("Mesh", fname)?;
            if ms.len() >= off + ptr_size { Some(rptr(&ms[off..off + ptr_size])) } else { None }
        };

        let totvert = read_i32_field("totvert")
            .or_else(|| read_i32_field("verts_num"))
            .unwrap_or(0)
            .clamp(0, 2_000_000) as usize;
        if totvert < 3 {
            continue;
        }

        // Read vertices: Blender 5.0 `attribute_storage["position"]`, then Blender 4.x `vdata["position"]`, then classic `mvert`!
        let mut verts: Vec<Vec3> = Vec::with_capacity(totvert);
        let pos_blk = find_attr_storage_block(mb.old_ptr, ms, Some("position"), None)
            .or_else(|| find_cd_layer_block(mb.old_ptr, ms, "vdata", Some("position"), None))
            .or_else(|| find_cd_layer_block(mb.old_ptr, ms, "vdata", None, Some(48)));
        if let Some(pb) = pos_blk {
            let cnt = totvert.min(pb.len / 12);
            for i in 0..cnt {
                let o = pb.start + i * 12;
                let x = rf32(&raw[o..o + 4]);
                let y = rf32(&raw[o + 4..o + 8]);
                let z = rf32(&raw[o + 8..o + 12]);
                verts.push(if x.is_finite() && y.is_finite() && z.is_finite() {
                    Vec3(x, y, z)
                } else {
                    Vec3(0.0, 0.0, 0.0)
                });
            }
        } else if let (Some(mv_ptr), Some(co_off)) = (read_ptr_field("mvert"), mvert_co_off) {
            if mvert_sz >= co_off + 12 {
                if let Some(mv_blk) = get_blk(mb.old_ptr, mv_ptr) {
                    let cnt = totvert.min(mv_blk.len / mvert_sz);
                    for i in 0..cnt {
                        let o = mv_blk.start + i * mvert_sz + co_off;
                        let x = rf32(&raw[o..o + 4]);
                        let y = rf32(&raw[o + 4..o + 8]);
                        let z = rf32(&raw[o + 8..o + 12]);
                        verts.push(if x.is_finite() && y.is_finite() && z.is_finite() {
                            Vec3(x, y, z)
                        } else {
                            Vec3(0.0, 0.0, 0.0)
                        });
                    }
                }
            }
        }
        if verts.len() < 3 {
            continue;
        }

        // Read material slot colors & packed node-tree Diffuse textures (`Mesh.mat` -> array of `totcol` Material ptrs)
        let mut mat_colors: Vec<Option<[u8; 3]>> = Vec::new();
        let mut mat_texs: Vec<Option<u16>> = Vec::new();
        let totcol = read_i16_field("totcol").unwrap_or(0).clamp(0, 64) as usize;
        if totcol > 0 {
            if let Some(mat_arr_ptr) = read_ptr_field("mat") {
                if let Some(arr_blk) = get_blk(mb.old_ptr, mat_arr_ptr) {
                    for mi in 0..totcol {
                        let o = arr_blk.start + mi * ptr_size;
                        if o + ptr_size > arr_blk.start + arr_blk.len {
                            break;
                        }
                        let mptr = rptr(&raw[o..o + ptr_size]);
                        let (col, tex) = if let Some(&mat_blk) = blocks_by_ptr.get(&mptr) {
                            let c = if let (Some(ro), Some(go), Some(bo)) = (mat_r_off, mat_g_off, mat_b_off) {
                                if mat_blk.len >= ro.max(go).max(bo) + 4 {
                                    let r = rf32(&raw[mat_blk.start + ro..mat_blk.start + ro + 4]);
                                    let g = rf32(&raw[mat_blk.start + go..mat_blk.start + go + 4]);
                                    let b = rf32(&raw[mat_blk.start + bo..mat_blk.start + bo + 4]);
                                    let to_u8 = |v: f32| -> u8 {
                                        let x = v.clamp(0.0, 1.0);
                                        let s = if x <= 0.0031308 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
                                        (s.clamp(0.0, 1.0) * 255.0).round() as u8
                                    };
                                    Some([to_u8(r), to_u8(g), to_u8(b)])
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            (c, resolve_mat_tex(mat_blk))
                        } else {
                            (None, None)
                        };
                        mat_colors.push(col);
                        mat_texs.push(tex);
                    }
                }
            }
        }

        // Read optional per-loop UV map (Blender 5.0 `attribute_storage` `UVMap`/FLOAT2, Blender 4.x `CD_PROP_FLOAT2=49`, Blender 3.x `CD_MLOOPUV=16`)
        let totloop = read_i32_field("totloop")
            .or_else(|| read_i32_field("corners_num"))
            .unwrap_or(0)
            .clamp(0, 6_000_000) as usize;
        let mut loop_uvs: Vec<[f32; 2]> = Vec::new();
        let active_uv_name: Option<String> = read_ptr_field("default_uv_map_attribute")
            .or_else(|| read_ptr_field("active_uv_map_attribute"))
            .and_then(|p| get_blk(mb.old_ptr, p))
            .map(|nb| {
                let ns = &raw[nb.start..nb.start + nb.len.min(128)];
                let nul = ns.iter().position(|&b| b == 0).unwrap_or(ns.len());
                std::str::from_utf8(&ns[..nul]).unwrap_or("").to_string()
            })
            .filter(|s| !s.is_empty());
        let uv_float2_blk = active_uv_name
            .as_deref()
            .and_then(|nm| find_attr_storage_block(mb.old_ptr, ms, Some(nm), None))
            .or_else(|| find_attr_storage_block(mb.old_ptr, ms, Some("UVMap"), None))
            .or_else(|| find_attr_storage_block(mb.old_ptr, ms, None, Some(10)))
            .or_else(|| find_cd_layer_block(mb.old_ptr, ms, "ldata", None, Some(49)))
            .or_else(|| find_cd_layer_block(mb.old_ptr, ms, "ldata", Some("UVMap"), None));
        if let Some(uv_blk) = uv_float2_blk {
            if uv_blk.len >= totloop.min(3) * 8 {
                let cnt = totloop.min(uv_blk.len / 8);
                loop_uvs.reserve(cnt);
                for i in 0..cnt {
                    let o = uv_blk.start + i * 8;
                    let u = rf32(&raw[o..o + 4]);
                    let v = rf32(&raw[o + 4..o + 8]);
                    loop_uvs.push([u, 1.0 - v]);
                }
            }
        } else if let (Some(uv_blk), Some(uvo)) = (find_cd_layer_block(mb.old_ptr, ms, "ldata", None, Some(16)), mloopuv_uv_off) {
            if mloopuv_sz >= uvo + 8 {
                let cnt = totloop.min(uv_blk.len / mloopuv_sz);
                loop_uvs.reserve(cnt);
                for i in 0..cnt {
                    let o = uv_blk.start + i * mloopuv_sz + uvo;
                    let u = rf32(&raw[o..o + 4]);
                    let v = rf32(&raw[o + 4..o + 8]);
                    loop_uvs.push([u, 1.0 - v]);
                }
            }
        }

        // Read optional Blender 4.0+/5.0 per-face `material_index`
        let poly_mat_indices: Vec<i32> = find_attr_storage_block(mb.old_ptr, ms, Some("material_index"), None)
            .or_else(|| find_cd_layer_block(mb.old_ptr, ms, "pdata", Some("material_index"), None))
            .map(|b| {
                let cnt = b.len / 4;
                let mut v = Vec::with_capacity(cnt);
                for i in 0..cnt {
                    v.push(ri32(&raw[b.start + i * 4..b.start + i * 4 + 4]));
                }
                v
            })
            .unwrap_or_default();

        // Read faces:
        // Path A (Blender 4.0–5.0): `poly_offset_indices` / `face_offset_indices` + `.corner_vert`
        let mut local_tris: Vec<Tri> = Vec::new();
        let totpoly = read_i32_field("totpoly")
            .or_else(|| read_i32_field("faces_num"))
            .unwrap_or(0)
            .clamp(0, 2_000_000) as usize;

        let mut extracted_faces = false;
        if totpoly > 0 {
            if let (Some(fo_ptr), Some(cv_blk)) = (
                read_ptr_field("poly_offset_indices").or_else(|| read_ptr_field("face_offset_indices")),
                find_attr_storage_block(mb.old_ptr, ms, Some(".corner_vert"), None)
                    .or_else(|| find_cd_layer_block(mb.old_ptr, ms, "ldata", Some(".corner_vert"), None)),
            ) {
                if let Some(fo_blk) = get_blk(mb.old_ptr, fo_ptr) {
                    let fo_cnt = fo_blk.len / 4;
                    let cv_cnt = cv_blk.len / 4;
                    if fo_cnt >= 2 && cv_cnt >= 3 {
                        let fcount = totpoly.min(fo_cnt - 1);
                        for fi in 0..fcount {
                            if local_tris.len() >= MAX_TRIS {
                                break;
                            }
                            let l0 = ri32(&raw[fo_blk.start + fi * 4..fo_blk.start + fi * 4 + 4]).max(0) as usize;
                            let l1 = ri32(&raw[fo_blk.start + (fi + 1) * 4..fo_blk.start + (fi + 1) * 4 + 4]).max(0) as usize;
                            if l1 <= l0 + 2 || l1 > cv_cnt {
                                continue;
                            }
                            let m_nr = poly_mat_indices.get(fi).copied().unwrap_or(0).max(0) as usize;
                            let col = mat_colors.get(m_nr).and_then(|&c| c);
                            let t_slot = mat_texs.get(m_nr).and_then(|&t| t).or(default_tex_slot);
                            let v0_idx = ri32(&raw[cv_blk.start + l0 * 4..cv_blk.start + l0 * 4 + 4]) as usize;
                            if v0_idx >= verts.len() {
                                continue;
                            }
                            let uv0 = loop_uvs.get(l0).copied().unwrap_or([-1.0, -1.0]);
                            for k in 1..(l1 - l0 - 1) {
                                let vi1 = ri32(&raw[cv_blk.start + (l0 + k) * 4..cv_blk.start + (l0 + k) * 4 + 4]) as usize;
                                let vi2 = ri32(&raw[cv_blk.start + (l0 + k + 1) * 4..cv_blk.start + (l0 + k + 1) * 4 + 4]) as usize;
                                if vi1 < verts.len() && vi2 < verts.len() {
                                    let uv1 = loop_uvs.get(l0 + k).copied().unwrap_or([-1.0, -1.0]);
                                    let uv2 = loop_uvs.get(l0 + k + 1).copied().unwrap_or([-1.0, -1.0]);
                                    let has_uv = t_slot.is_some() && uv0[0] >= -0.001 && uv1[0] >= -0.001 && uv2[0] >= -0.001;
                                    local_tris.push(Tri {
                                        v0: verts[v0_idx],
                                        v1: verts[vi1],
                                        v2: verts[vi2],
                                        color: if has_uv { Some([255, 255, 255]) } else { col },
                                        uv0,
                                        uv1,
                                        uv2,
                                        tex_idx: if has_uv { t_slot } else { None },
                                        double_sided: true,
                                        unlit: has_uv,
                                    });
                                }
                            }
                        }
                        extracted_faces = !local_tris.is_empty();
                    }
                }
            }
        }

        // Path B (Blender 2.6–3.x): `mpoly` + `mloop` (or `ldata[".corner_vert"]`)
        if !extracted_faces && totpoly > 0 {
            if let (Some(mp_ptr), Some(ls_o), Some(tl_o)) = (read_ptr_field("mpoly"), mpoly_ls_off, mpoly_tl_off) {
                if let Some(mp_blk) = get_blk(mb.old_ptr, mp_ptr) {
                    let ml_blk_opt = read_ptr_field("mloop").and_then(|p| get_blk(mb.old_ptr, p).copied());
                    let cv_blk_opt = find_cd_layer_block(mb.old_ptr, ms, "ldata", Some(".corner_vert"), None);
                    if mpoly_sz >= ls_o.max(tl_o) + 4 && (ml_blk_opt.is_some() || cv_blk_opt.is_some()) {
                        let fcount = totpoly.min(mp_blk.len / mpoly_sz);
                        for fi in 0..fcount {
                            if local_tris.len() >= MAX_TRIS {
                                break;
                            }
                            let po = mp_blk.start + fi * mpoly_sz;
                            let l0 = ri32(&raw[po + ls_o..po + ls_o + 4]).max(0) as usize;
                            let tl = ri32(&raw[po + tl_o..po + tl_o + 4]).clamp(0, 64) as usize;
                            if tl < 3 {
                                continue;
                            }
                            let m_nr = mpoly_mat_off
                                .map(|mo| ru16(&raw[po + mo..po + mo + 2]) as i16)
                                .unwrap_or(0)
                                .max(0) as usize;
                            let col = mat_colors.get(m_nr).and_then(|&c| c);
                            let t_slot = mat_texs.get(m_nr).and_then(|&t| t).or(default_tex_slot);
                            let get_loop_v = |li: usize| -> Option<usize> {
                                if let (Some(ml_blk), Some(vo)) = (ml_blk_opt, mloop_v_off) {
                                    let o = ml_blk.start + li * mloop_sz + vo;
                                    if mloop_sz > 0 && o + 4 <= ml_blk.start + ml_blk.len {
                                        return Some(ri32(&raw[o..o + 4]) as usize);
                                    }
                                }
                                if let Some(cv_blk) = cv_blk_opt {
                                    let o = cv_blk.start + li * 4;
                                    if o + 4 <= cv_blk.start + cv_blk.len {
                                        return Some(ri32(&raw[o..o + 4]) as usize);
                                    }
                                }
                                None
                            };
                            let Some(v0_idx) = get_loop_v(l0) else { continue };
                            if v0_idx >= verts.len() {
                                continue;
                            }
                            let uv0 = loop_uvs.get(l0).copied().unwrap_or([-1.0, -1.0]);
                            for k in 1..tl - 1 {
                                if let (Some(vi1), Some(vi2)) = (get_loop_v(l0 + k), get_loop_v(l0 + k + 1)) {
                                    if vi1 < verts.len() && vi2 < verts.len() {
                                        let uv1 = loop_uvs.get(l0 + k).copied().unwrap_or([-1.0, -1.0]);
                                        let uv2 = loop_uvs.get(l0 + k + 1).copied().unwrap_or([-1.0, -1.0]);
                                        let has_uv = t_slot.is_some() && uv0[0] >= -0.001 && uv1[0] >= -0.001 && uv2[0] >= -0.001;
                                        local_tris.push(Tri {
                                            v0: verts[v0_idx],
                                            v1: verts[vi1],
                                            v2: verts[vi2],
                                            color: if has_uv { Some([255, 255, 255]) } else { col },
                                            uv0,
                                            uv1,
                                            uv2,
                                            tex_idx: if has_uv { t_slot } else { None },
                                            double_sided: true,
                                            unlit: false,
                                        });
                                    }
                                }
                            }
                        }
                        extracted_faces = !local_tris.is_empty();
                    }
                }
            }
        }

        // Path C (Legacy Blender 2.5 `mface`)
        if !extracted_faces {
            let totface = read_i32_field("totface").unwrap_or(0).clamp(0, 2_000_000) as usize;
            if totface > 0 {
                if let (Some(mf_ptr), Some(o1), Some(o2), Some(o3), Some(o4)) =
                    (read_ptr_field("mface"), mface_v1, mface_v2, mface_v3, mface_v4)
                {
                    if let Some(mf_blk) = blocks_by_ptr.get(&mf_ptr) {
                        if mface_sz >= o4 + 4 {
                            let fcount = totface.min(mf_blk.len / mface_sz);
                            for fi in 0..fcount {
                                let o = mf_blk.start + fi * mface_sz;
                                let v1 = ru32(&raw[o + o1..o + o1 + 4]) as usize;
                                let v2 = ru32(&raw[o + o2..o + o2 + 4]) as usize;
                                let v3 = ru32(&raw[o + o3..o + o3 + 4]) as usize;
                                let v4 = ru32(&raw[o + o4..o + o4 + 4]) as usize;
                                if v1 < verts.len() && v2 < verts.len() && v3 < verts.len() {
                                    local_tris.push(Tri::plain(verts[v1], verts[v2], verts[v3]));
                                    if v4 != 0 && v4 < verts.len() {
                                        local_tris.push(Tri::plain(verts[v1], verts[v3], verts[v4]));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if !local_tris.is_empty() {
            parsed_meshes.insert(mb.old_ptr, ParsedBlendMesh { tris: local_tris });
        }
    }

    if parsed_meshes.is_empty() {
        return None;
    }

    // 6. Instantiate meshes via `Object` (`OB`) `obmat[4][4]` OR Blender 5.0 `loc/rot/quat/size` + `parent`!
    let ob_data_off = field_off("Object", "data").map(|x| x.0);
    let ob_mat_off = field_off("Object", "obmat").map(|x| x.0);
    let ob_loc_off = field_off("Object", "loc").map(|x| x.0);
    let ob_rot_off = field_off("Object", "rot").map(|x| x.0);
    let ob_quat_off = field_off("Object", "quat").map(|x| x.0);
    let ob_rotmode_off = field_off("Object", "rotmode").map(|x| x.0);
    let ob_size_off = field_off("Object", "size").map(|x| x.0);
    let ob_parent_off = field_off("Object", "parent").map(|x| x.0);
    let ob_parinv_off = field_off("Object", "parentinv").map(|x| x.0);
    let ob_names_lower: std::collections::HashSet<String> = obj_blocks
        .iter()
        .map(|ob| read_id_name(*ob).to_ascii_lowercase())
        .collect();
    let eval_ob_local = |ob: BlendBlock| -> GlbMat4 {
        let mut t = [0.0f32; 3];
        let mut s = [1.0f32; 3];
        if let Some(lo) = ob_loc_off {
            if ob.len >= lo + 12 {
                t = [rf32(&raw[ob.start + lo..ob.start + lo + 4]), rf32(&raw[ob.start + lo + 4..ob.start + lo + 8]), rf32(&raw[ob.start + lo + 8..ob.start + lo + 12])];
            }
        }
        if let Some(so) = ob_size_off {
            if ob.len >= so + 12 {
                s = [rf32(&raw[ob.start + so..ob.start + so + 4]), rf32(&raw[ob.start + so + 4..ob.start + so + 8]), rf32(&raw[ob.start + so + 8..ob.start + so + 12])];
            }
        }
        let rotmode = ob_rotmode_off
            .filter(|&o| ob.len >= o + 2)
            .map(|o| ru16(&raw[ob.start + o..ob.start + o + 2]) as i16)
            .unwrap_or(1);
        if rotmode == 0 {
            if let Some(qo) = ob_quat_off {
                if ob.len >= qo + 16 {
                    // Blender quat order is [w, x, y, z]; GlbMat4::from_trs expects [x, y, z, w]
                    let qw = rf32(&raw[ob.start + qo..ob.start + qo + 4]);
                    let qx = rf32(&raw[ob.start + qo + 4..ob.start + qo + 8]);
                    let qy = rf32(&raw[ob.start + qo + 8..ob.start + qo + 12]);
                    let qz = rf32(&raw[ob.start + qo + 12..ob.start + qo + 16]);
                    return GlbMat4::from_trs(t, [qx, qy, qz, qw], s);
                }
            }
        }
        let mut rdeg = [0.0f32; 3];
        if let Some(ro) = ob_rot_off {
            if ob.len >= ro + 12 {
                rdeg = [
                    rf32(&raw[ob.start + ro..ob.start + ro + 4]).to_degrees(),
                    rf32(&raw[ob.start + ro + 4..ob.start + ro + 8]).to_degrees(),
                    rf32(&raw[ob.start + ro + 8..ob.start + ro + 12]).to_degrees(),
                ];
            }
        }
        GlbMat4::from_euler_xyz_deg(t, rdeg, s)
    };
    let eval_ob_world = |start_ob: BlendBlock| -> GlbMat4 {
        if let Some(moff) = ob_mat_off {
            if start_ob.len >= moff + 64 {
                let mut m = [0.0f32; 16];
                for i in 0..16 {
                    m[i] = rf32(&raw[start_ob.start + moff + i * 4..start_ob.start + moff + i * 4 + 4]);
                }
                let gm = GlbMat4(m);
                if gm.det3().abs() > 1e-8 {
                    return gm;
                }
            }
        }
        let mut chain: Vec<GlbMat4> = Vec::new();
        let mut cur = start_ob;
        for _ in 0..16 {
            let local = eval_ob_local(cur);
            chain.push(local);
            let Some(po) = ob_parent_off else { break };
            if cur.len < po + ptr_size {
                break;
            }
            let pptr = rptr(&raw[cur.start + po..cur.start + po + ptr_size]);
            if pptr == 0 {
                break;
            }
            if let Some(pio) = ob_parinv_off {
                if cur.len >= pio + 64 {
                    let mut pi = [0.0f32; 16];
                    for i in 0..16 {
                        pi[i] = rf32(&raw[cur.start + pio + i * 4..cur.start + pio + i * 4 + 4]);
                    }
                    let pm = GlbMat4(pi);
                    if pm.det3().abs() > 1e-8 {
                        chain.push(pm);
                    }
                }
            }
            match blocks_by_ptr.get(&pptr) {
                Some(&pblk) => cur = pblk,
                None => break,
            }
        }
        let mut world = GlbMat4::identity();
        for m in chain.into_iter().rev() {
            world = world.mul(m);
        }
        world
    };

    let mut final_tris: Vec<Tri> = Vec::new();
    let mut used_meshes: HashMap<u64, bool> = HashMap::new();

    if let Some(doff) = ob_data_off {
        for ob in &obj_blocks {
            if ob.len < doff + ptr_size {
                continue;
            }
            let ob_nm = read_id_name(*ob).to_ascii_lowercase();
            let skip_lod = ob_nm
                .strip_suffix("_lod")
                .map_or(false, |base| ob_names_lower.contains(base))
                || (ob_nm.starts_with("face") && ob_nm.ends_with("_sp") && ob_names_lower.contains("face"));
            if skip_lod {
                continue;
            }
            let dptr = rptr(&raw[ob.start + doff..ob.start + doff + ptr_size]);
            let Some(pm) = parsed_meshes.get(&dptr) else { continue };
            let gm = eval_ob_world(*ob);
            let mat = if gm.det3().abs() > 1e-8 { gm } else { GlbMat4::identity() };
            let flip = mat.det3() < 0.0;
            used_meshes.insert(dptr, true);
            for t in &pm.tris {
                if final_tris.len() >= MAX_TRIS {
                    break;
                }
                let xf = |v: Vec3| -> Vec3 {
                    let p = mat.transform_point(v);
                    Vec3(p.0, p.2, -p.1) // Blender Z-up -> Y-up
                };
                let (v0, v1, v2) = (xf(t.v0), xf(t.v1), xf(t.v2));
                if flip {
                    final_tris.push(Tri {
                        v0, v1: v2, v2: v1,
                        color: t.color,
                        uv0: t.uv0, uv1: t.uv2, uv2: t.uv1,
                        tex_idx: t.tex_idx,
                        double_sided: t.double_sided,
                        unlit: t.unlit,
                    });
                } else {
                    final_tris.push(Tri {
                        v0, v1, v2,
                        color: t.color,
                        uv0: t.uv0, uv1: t.uv1, uv2: t.uv2,
                        tex_idx: t.tex_idx,
                        double_sided: t.double_sided,
                        unlit: t.unlit,
                    });
                }
            }
        }
    }

    // Fallback: emit any unreferenced meshes directly
    if final_tris.is_empty() {
        for (_, pm) in parsed_meshes {
            for t in pm.tris {
                if final_tris.len() >= MAX_TRIS {
                    break;
                }
                final_tris.push(Tri {
                    v0: Vec3(t.v0.0, t.v0.2, -t.v0.1),
                    v1: Vec3(t.v1.0, t.v1.2, -t.v1.1),
                    v2: Vec3(t.v2.0, t.v2.2, -t.v2.1),
                    color: t.color,
                    uv0: t.uv0,
                    uv1: t.uv1,
                    uv2: t.uv2,
                    tex_idx: t.tex_idx,
                    double_sided: t.double_sided,
                    unlit: t.unlit,
                });
            }
        }
    }

    if final_tris.is_empty() {
        None
    } else {
        Some((final_tris, decoded_textures))
    }
}

#[derive(Clone, Copy)]
struct SmoothTri {
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
    n0: Vec3,
    n1: Vec3,
    n2: Vec3,
    color: Option<[u8; 3]>,
    uv0: [f32; 2],
    uv1: [f32; 2],
    uv2: [f32; 2],
    tex_idx: Option<u16>,
    double_sided: bool,
    unlit: bool,
}

/// Pre-normalized 3D mesh scene with smooth crease-preserving vertex normals for real-time Phong + SSAA rendering.
pub struct Mesh3dScene {
    tris: Vec<SmoothTri>,
    min_y_norm: f32,
    max_y_norm: f32,
    /// Physical 18cm × 18cm (180mm × 180mm) heatbed half-extent in normalized scene units.
    bed_half_norm: f32,
    pub is_3mf: bool,
    pub textures: Vec<(u32, u32, Vec<u8>)>,
}

impl Mesh3dScene {
    pub fn from_bytes(data: &[u8], ext_label: &str) -> Option<Self> {
        Self::from_bytes_with_dir(data, ext_label, None)
    }

    pub fn from_path(path: &std::path::Path, ext_label: &str) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        Self::from_bytes_with_dir(&data, ext_label, path.parent())
    }

    pub fn from_bytes_with_dir(data: &[u8], ext_label: &str, base_dir: Option<&std::path::Path>) -> Option<Self> {
        let ext_up = ext_label.to_ascii_uppercase();
        let is_3mf = ext_up == "3MF";
        let (mut raw_tris, textures) = match ext_up.as_str() {
            "STL" => parse_stl(data).map(|t| (t, Vec::new())),
            "OBJ" => parse_obj(data).map(|t| (t, Vec::new())),
            "GLB" => parse_glb(data),
            "FBX" => parse_fbx_with_dir(data, base_dir),
            "BLEND" => parse_blend(data),
            "PLY" => parse_ply(data).map(|t| (t, Vec::new())),
            "3MF" => parse_3mf(data).map(|t| (t, Vec::new())),
            _ => None,
        }?;
        if raw_tris.is_empty() {
            return None;
        }
        // Pre-normalize vertices to unit cube centered at origin
        let (mut min_x, mut min_y, mut min_z) = (f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let (mut max_x, mut max_y, mut max_z) = (f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        for t in &raw_tris {
            for v in [t.v0, t.v1, t.v2] {
                min_x = min_x.min(v.0);
                min_y = min_y.min(v.1);
                min_z = min_z.min(v.2);
                max_x = max_x.max(v.0);
                max_y = max_y.max(v.1);
                max_z = max_z.max(v.2);
            }
        }
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        let cz = (min_z + max_z) * 0.5;
        let extent = (max_x - min_x).max(max_y - min_y).max(max_z - min_z).max(1e-5);
        let inv_scale = 1.45 / extent;
        for t in &mut raw_tris {
            t.v0 = Vec3((t.v0.0 - cx) * inv_scale, (t.v0.1 - cy) * inv_scale, (t.v0.2 - cz) * inv_scale);
            t.v1 = Vec3((t.v1.0 - cx) * inv_scale, (t.v1.1 - cy) * inv_scale, (t.v1.2 - cz) * inv_scale);
            t.v2 = Vec3((t.v2.0 - cx) * inv_scale, (t.v2.1 - cy) * inv_scale, (t.v2.2 - cz) * inv_scale);
        }
        let min_y_norm = (min_y - cy) * inv_scale;
        let max_y_norm = (max_y - cy) * inv_scale;
        // True 180mm × 180mm (18cm × 18cm) heatbed half-size = 90mm in scene units,
        // clamped cleanly so the 18×18 grid is always nicely visible around the model.
        let bed_half_norm = if (is_3mf || ext_up == "STL") && extent >= 4.0 && extent <= 400.0 {
            (90.0 * inv_scale).clamp(0.75, 1.95)
        } else {
            1.15
        };

        // True CAD Crease-Angle Splitting + Corner-Angle Weighted Vertex Normals (Blender / Bambu Studio standard):
        // Unlike global per-vertex averaging (which bends flat top plates by 30-48° toward 90° holes & 45° chamfers,
        // causing diagonal pillow shading and grazing-angle black patches!), we accumulate ONLY incident faces
        // within the 32° crease threshold (`cos(32°) = 0.848`), weighted by exact interior corner angle!
        let qkey = |v: Vec3| -> (i32, i32, i32) {
            (
                (v.0 * 50000.0).round() as i32,
                (v.1 * 50000.0).round() as i32,
                (v.2 * 50000.0).round() as i32,
            )
        };
        let corner_angle = |a: Vec3, b: Vec3, c: Vec3| -> f32 {
            let e1 = b.sub(a).normalize();
            let e2 = c.sub(a).normalize();
            e1.dot(e2).clamp(-1.0, 1.0).acos().max(1e-4)
        };

        let mut face_normals: Vec<Vec3> = Vec::with_capacity(raw_tris.len());
        let mut valid_tris: Vec<Tri> = Vec::with_capacity(raw_tris.len());
        let mut v_adj: HashMap<(i32, i32, i32), Vec<(u32, f32)>> = HashMap::with_capacity(raw_tris.len());

        for t in raw_tris {
            let fn_raw = t.v1.sub(t.v0).cross(t.v2.sub(t.v0));
            let len2 = fn_raw.0 * fn_raw.0 + fn_raw.1 * fn_raw.1 + fn_raw.2 * fn_raw.2;
            if len2 < 1e-18 || !len2.is_finite() {
                continue;
            }
            let inv_len = 1.0 / len2.sqrt();
            let fn_norm = Vec3(fn_raw.0 * inv_len, fn_raw.1 * inv_len, fn_raw.2 * inv_len);
            let idx = valid_tris.len() as u32;
            let a0 = corner_angle(t.v0, t.v1, t.v2);
            let a1 = corner_angle(t.v1, t.v2, t.v0);
            let a2 = corner_angle(t.v2, t.v0, t.v1);
            v_adj.entry(qkey(t.v0)).or_default().push((idx, a0));
            v_adj.entry(qkey(t.v1)).or_default().push((idx, a1));
            v_adj.entry(qkey(t.v2)).or_default().push((idx, a2));
            face_normals.push(fn_norm);
            valid_tris.push(t);
        }
        if valid_tris.is_empty() {
            return None;
        }

        const COS_CREASE: f32 = 0.766; // 40° golden CAD crease threshold (45° chamfers & 90° holes stay 100% razor-flat; 10-12+ sided fillets & cylinders stay silky smooth!)
        let mut tris = Vec::with_capacity(valid_tris.len());
        for (i, t) in valid_tris.into_iter().enumerate() {
            let fn_i = face_normals[i];
            let resolve = |v: Vec3| -> Vec3 {
                let Some(neighbors) = v_adj.get(&qkey(v)) else {
                    return fn_i;
                };
                let (mut sx, mut sy, mut sz) = (0.0f32, 0.0f32, 0.0f32);
                for &(j, ang) in neighbors {
                    let fn_j = face_normals[j as usize];
                    if fn_j.dot(fn_i) >= COS_CREASE {
                        sx += fn_j.0 * ang;
                        sy += fn_j.1 * ang;
                        sz += fn_j.2 * ang;
                    }
                }
                let len2 = sx * sx + sy * sy + sz * sz;
                if len2 > 1e-12 {
                    let inv = 1.0 / len2.sqrt();
                    Vec3(sx * inv, sy * inv, sz * inv)
                } else {
                    fn_i
                }
            };
            tris.push(SmoothTri {
                v0: t.v0,
                v1: t.v1,
                v2: t.v2,
                n0: resolve(t.v0),
                n1: resolve(t.v1),
                n2: resolve(t.v2),
                color: t.color,
                uv0: t.uv0,
                uv1: t.uv1,
                uv2: t.uv2,
                tex_idx: t.tex_idx,
                double_sided: t.double_sided,
                unlit: t.unlit,
            });
        }
        Some(Self {
            tris,
            min_y_norm,
            max_y_norm,
            bed_half_norm,
            is_3mf,
            textures,
        })
    }

    pub fn tri_count(&self) -> usize {
        self.tris.len()
    }

    /// Multi-core Rayon tiled Phong-shaded Z-buffer rasterizer with 2x2 SSAA anti-aliasing.
    pub fn render_orbit(
        &self,
        width: u32,
        height: u32,
        yaw: f32,
        pitch: f32,
        zoom: f32,
        pan_x: f32,
        pan_y: f32,
        ssaa_2x: bool,
    ) -> Vec<u8> {
        self.render_orbit_with_opts(
            width,
            height,
            yaw,
            pitch,
            zoom,
            pan_x,
            pan_y,
            ssaa_2x,
            Model3dRenderOpts::default(),
        )
    }

    /// Extended 3D renderer with optional crisp wireframe overlay mode.
    pub fn render_orbit_ex(
        &self,
        width: u32,
        height: u32,
        yaw: f32,
        pitch: f32,
        zoom: f32,
        pan_x: f32,
        pan_y: f32,
        ssaa_2x: bool,
        wireframe: bool,
    ) -> Vec<u8> {
        self.render_orbit_with_opts(
            width,
            height,
            yaw,
            pitch,
            zoom,
            pan_x,
            pan_y,
            ssaa_2x,
            Model3dRenderOpts {
                wireframe,
                show_heatbed: false,
                color_override: None,
            },
        )
    }

    /// Export compact interleaved GPU vertex buffer (`[px, py, pz, nx, ny, nz, cr, cg, cb, grad_t, u, v]`)
    /// grouped into per-material `GpuMesh3dBatch` draw ranges + `(min_y_norm, bed_half_norm, textures)`
    /// for direct D3D11 / Metal hardware 3D rendering!
    pub fn export_gpu_mesh(
        &self,
    ) -> (Vec<[f32; 12]>, Vec<GpuMesh3dBatch>, f32, f32, Vec<(u32, u32, Vec<u8>)>) {
        let y_min = self.min_y_norm;
        let y_inv_span = 1.0 / (self.max_y_norm - self.min_y_norm).max(1e-4);

        // Group triangles by `(tex_idx, double_sided, unlit)` so D3D11 draws each material in 1 batch!
        let mut order: Vec<usize> = (0..self.tris.len()).collect();
        order.sort_by_key(|&i| {
            let t = &self.tris[i];
            (t.tex_idx, t.double_sided, t.unlit)
        });

        let mut verts = Vec::with_capacity(self.tris.len() * 3);
        let mut batches: Vec<GpuMesh3dBatch> = Vec::new();
        let mut cur_key: Option<(Option<u16>, bool, bool)> = None;

        for idx in order {
            let t = &self.tris[idx];
            let key = (t.tex_idx, t.double_sided, t.unlit);
            if cur_key != Some(key) {
                batches.push(GpuMesh3dBatch {
                    start_vertex: verts.len() as u32,
                    vertex_count: 0,
                    tex_idx: t.tex_idx.map(|u| u as usize),
                    double_sided: t.double_sided,
                    unlit: t.unlit,
                });
                cur_key = Some(key);
            }
            let [cr, cg, cb] = if let Some([r, g, b]) = t.color {
                [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
            } else {
                [0.74, 0.77, 0.82]
            };
            let t0 = ((t.v0.1 - y_min) * y_inv_span).clamp(0.0, 1.0);
            let t1 = ((t.v1.1 - y_min) * y_inv_span).clamp(0.0, 1.0);
            let t2 = ((t.v2.1 - y_min) * y_inv_span).clamp(0.0, 1.0);
            verts.push([t.v0.0, t.v0.1, t.v0.2, t.n0.0, t.n0.1, t.n0.2, cr, cg, cb, t0, t.uv0[0], t.uv0[1]]);
            verts.push([t.v1.0, t.v1.1, t.v1.2, t.n1.0, t.n1.1, t.n1.2, cr, cg, cb, t1, t.uv1[0], t.uv1[1]]);
            verts.push([t.v2.0, t.v2.1, t.v2.2, t.n2.0, t.n2.1, t.n2.2, cr, cg, cb, t2, t.uv2[0], t.uv2[1]]);
            if let Some(b) = batches.last_mut() {
                b.vertex_count += 3;
            }
        }
        (verts, batches, self.min_y_norm, self.bed_half_norm, self.textures.clone())
    }

    /// Full studio 3D renderer supporting arbitrary 3×3 quaternion rotation matrix (unlimited 360° orbit!),
    /// 18cm×18cm heatbed plate, wireframe, and two-tone (`色 → 色`) color override.
    #[allow(clippy::too_many_arguments)]
    pub fn render_orbit_with_opts(
        &self,
        width: u32,
        height: u32,
        yaw: f32,
        pitch: f32,
        zoom: f32,
        pan_x: f32,
        pan_y: f32,
        ssaa_2x: bool,
        opts: Model3dRenderOpts,
    ) -> Vec<u8> {
        let (sy, cy_r) = yaw.sin_cos();
        let (sp, cp_r) = pitch.sin_cos();
        let rot_mat = [
            [cy_r, 0.0, sy],
            [sy * sp, cp_r, -cy_r * sp],
            [-sy * cp_r, sp, cy_r * cp_r],
        ];
        self.render_orbit_with_mat3(width, height, rot_mat, zoom, pan_x, pan_y, ssaa_2x, opts)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_orbit_with_mat3(
        &self,
        width: u32,
        height: u32,
        rot_mat: [[f32; 3]; 3],
        zoom: f32,
        pan_x: f32,
        pan_y: f32,
        ssaa_2x: bool,
        opts: Model3dRenderOpts,
    ) -> Vec<u8> {
        use rayon::prelude::*;

        let out_w = width.clamp(64, 2048) as usize;
        let out_h = height.clamp(64, 2048) as usize;
        let ss = if ssaa_2x { 2usize } else { 1usize };
        let w = out_w * ss;
        let h = out_h * ss;

        let half_w = w as f32 * 0.5 + pan_x * ss as f32;
        let half_h = h as f32 * 0.5 + pan_y * ss as f32;
        let base_scale = (w.min(h) as f32) * 0.5 * zoom.clamp(0.2, 12.0);

        let rot = |v: Vec3| -> Vec3 {
            Vec3(
                rot_mat[0][0] * v.0 + rot_mat[0][1] * v.1 + rot_mat[0][2] * v.2,
                rot_mat[1][0] * v.0 + rot_mat[1][1] * v.1 + rot_mat[1][2] * v.2,
                rot_mat[2][0] * v.0 + rot_mat[2][1] * v.1 + rot_mat[2][2] * v.2,
            )
        };
        let proj = |v: Vec3| -> (f32, f32, f32, f32) {
            let r = rot(v);
            let denom = (3.2 - r.2).max(0.35);
            let persp = 2.6 / denom;
            (
                half_w + r.0 * persp * base_scale,
                half_h - r.1 * persp * base_scale,
                r.2,
                1.0 / denom,
            )
        };

        let y_min = self.min_y_norm;
        let y_inv_span = 1.0 / (self.max_y_norm - self.min_y_norm).max(1e-4);

        struct ProjTri {
            x0: f32, y0: f32, z0: f32,
            x1: f32, y1: f32, z1: f32,
            x2: f32, y2: f32, z2: f32,
            n0: Vec3, n1: Vec3, n2: Vec3,
            t0: f32, t1: f32, t2: f32,
            uv0: [f32; 2], uv1: [f32; 2], uv2: [f32; 2],
            tex_idx: Option<u16>,
            unlit: bool,
            emb_color: Option<[u8; 3]>,
            inv_area: f32,
            min_x: usize, max_x: usize,
            min_y: usize, max_y: usize,
        }

        let proj_tris: Vec<ProjTri> = self
            .tris
            .par_iter()
            .filter_map(|t| {
                let (x0, y0, z0, _) = proj(t.v0);
                let (x1, y1, z1, _) = proj(t.v1);
                let (x2, y2, z2, _) = proj(t.v2);
                let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
                if area.abs() < 1e-4 {
                    return None;
                }
                // Back-face culling for single-sided materials (`!t.double_sided`):
                // In Y-down screen space, front-facing CCW triangles have `area < 0.0`,
                // so `area > 0.0` is a back-face (critical for anime inverted-hull outlines!).
                if !t.double_sided && area > 0.0 {
                    return None;
                }
                let min_xf = x0.min(x1).min(x2).floor();
                let max_xf = x0.max(x1).max(x2).ceil();
                let min_yf = y0.min(y1).min(y2).floor();
                let max_yf = y0.max(y1).max(y2).ceil();
                if max_xf < 0.0 || min_xf >= w as f32 || max_yf < 0.0 || min_yf >= h as f32 {
                    return None;
                }
                Some(ProjTri {
                    x0, y0, z0,
                    x1, y1, z1,
                    x2, y2, z2,
                    n0: rot(t.n0).normalize(),
                    n1: rot(t.n1).normalize(),
                    n2: rot(t.n2).normalize(),
                    t0: ((t.v0.1 - y_min) * y_inv_span).clamp(0.0, 1.0),
                    t1: ((t.v1.1 - y_min) * y_inv_span).clamp(0.0, 1.0),
                    t2: ((t.v2.1 - y_min) * y_inv_span).clamp(0.0, 1.0),
                    uv0: t.uv0,
                    uv1: t.uv1,
                    uv2: t.uv2,
                    tex_idx: t.tex_idx,
                    unlit: t.unlit,
                    emb_color: t.color,
                    inv_area: 1.0 / area,
                    min_x: min_xf.max(0.0) as usize,
                    max_x: (max_xf as usize).min(w - 1),
                    min_y: min_yf.max(0.0) as usize,
                    max_y: (max_yf as usize).min(h - 1),
                })
            })
            .collect();

        // Optional 18cm × 18cm (18×18 grid) 3D Heatbed plate rasterized into the exact same Z-buffer
        struct BedTri {
            x0: f32, y0: f32, z0: f32, inv_w0: f32, u0: f32, v0: f32,
            x1: f32, y1: f32, z1: f32, inv_w1: f32, u1: f32, v1: f32,
            x2: f32, y2: f32, z2: f32, inv_w2: f32, u2: f32, v2: f32,
            inv_area: f32,
            min_x: usize, max_x: usize,
            min_y: usize, max_y: usize,
        }
        let mut bed_tris: Vec<BedTri> = Vec::new();
        if opts.show_heatbed {
            let bh = self.bed_half_norm;
            let by = self.min_y_norm - 0.008;
            // Subdivide 18cm×18cm plate into a 4×4 quad mesh for crisp perspective near-plane stability
            let sub = 4usize;
            for iz in 0..sub {
                let vz0 = iz as f32 / sub as f32;
                let vz1 = (iz + 1) as f32 / sub as f32;
                let wz0 = -bh + vz0 * 2.0 * bh;
                let wz1 = -bh + vz1 * 2.0 * bh;
                for ix in 0..sub {
                    let ux0 = ix as f32 / sub as f32;
                    let ux1 = (ix + 1) as f32 / sub as f32;
                    let wx0 = -bh + ux0 * 2.0 * bh;
                    let wx1 = -bh + ux1 * 2.0 * bh;
                    let q = [
                        (Vec3(wx0, by, wz0), ux0 * 18.0, vz0 * 18.0),
                        (Vec3(wx1, by, wz0), ux1 * 18.0, vz0 * 18.0),
                        (Vec3(wx1, by, wz1), ux1 * 18.0, vz1 * 18.0),
                        (Vec3(wx0, by, wz1), ux0 * 18.0, vz1 * 18.0),
                    ];
                    for &(a, b, c) in &[(0usize, 1usize, 2usize), (0, 2, 3)] {
                        let (x0, y0, z0, iw0) = proj(q[a].0);
                        let (x1, y1, z1, iw1) = proj(q[b].0);
                        let (x2, y2, z2, iw2) = proj(q[c].0);
                        if z0 > 2.85 || z1 > 2.85 || z2 > 2.85 {
                            continue;
                        }
                        let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
                        if area.abs() < 1e-4 {
                            continue;
                        }
                        let min_xf = x0.min(x1).min(x2).floor();
                        let max_xf = x0.max(x1).max(x2).ceil();
                        let min_yf = y0.min(y1).min(y2).floor();
                        let max_yf = y0.max(y1).max(y2).ceil();
                        if max_xf < 0.0 || min_xf >= w as f32 || max_yf < 0.0 || min_yf >= h as f32 {
                            continue;
                        }
                        bed_tris.push(BedTri {
                            x0, y0, z0, inv_w0: iw0, u0: q[a].1 * iw0, v0: q[a].2 * iw0,
                            x1, y1, z1, inv_w1: iw1, u1: q[b].1 * iw1, v1: q[b].2 * iw1,
                            x2, y2, z2, inv_w2: iw2, u2: q[c].1 * iw2, v2: q[c].2 * iw2,
                            inv_area: 1.0 / area,
                            min_x: min_xf.max(0.0) as usize,
                            max_x: (max_xf as usize).min(w - 1),
                            min_y: min_yf.max(0.0) as usize,
                            max_y: (max_yf as usize).min(h - 1),
                        });
                    }
                }
            }
        }

        let key_light = Vec3(0.52, 0.74, 0.65).normalize();
        let fill_light = Vec3(-0.68, 0.22, 0.48).normalize();
        let rim_light = Vec3(0.10, 0.60, -0.78).normalize();
        let half_vec = Vec3(0.52, 0.74, 1.65).normalize();
        let wireframe = opts.wireframe;
        let color_override = opts.color_override;

        // Parallel horizontal band rasterization (each band renders its own rows + 2x2 SSAA directly!)
        let band_out_h = 32usize;
        let mut out = vec![0u8; out_w * out_h * 4];
        out.par_chunks_mut(band_out_h * out_w * 4)
            .enumerate()
            .for_each(|(band_idx, out_band)| {
                let oy0 = band_idx * band_out_h;
                let cur_out_h = out_band.len() / (out_w * 4);
                let sy0 = oy0 * ss;
                let bh_px = cur_out_h * ss;
                let sy1 = sy0 + bh_px - 1;

                let mut buf = vec![0u8; w * bh_px * 4];
                for ly in 0..bh_px {
                    let ny = (sy0 + ly) as f32 / h as f32;
                    let bg = (42.0 - ny * 14.0) as u8;
                    let row = &mut buf[ly * w * 4..(ly + 1) * w * 4];
                    for px in row.chunks_exact_mut(4) {
                        px[0] = bg;
                        px[1] = bg;
                        px[2] = bg.saturating_add(4);
                        px[3] = 255;
                    }
                }
                let mut zbuf = vec![f32::NEG_INFINITY; w * bh_px];

                // 1. Rasterize 18cm×18cm PEI textured heatbed plate into Z-buffer
                for bt in &bed_tris {
                    if bt.max_y < sy0 || bt.min_y > sy1 {
                        continue;
                    }
                    let y_start = bt.min_y.max(sy0);
                    let y_end = bt.max_y.min(sy1);
                    for py in y_start..=y_end {
                        let fy = py as f32 + 0.5;
                        let ly = py - sy0;
                        let row_off = ly * w;
                        for px in bt.min_x..=bt.max_x {
                            let fx = px as f32 + 0.5;
                            let w0 = ((bt.x1 - fx) * (bt.y2 - fy) - (bt.y1 - fy) * (bt.x2 - fx)) * bt.inv_area;
                            let w1 = ((bt.x2 - fx) * (bt.y0 - fy) - (bt.y2 - fy) * (bt.x0 - fx)) * bt.inv_area;
                            let w2 = 1.0 - w0 - w1;
                            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                                let z = w0 * bt.z0 + w1 * bt.z1 + w2 * bt.z2;
                                let idx = row_off + px;
                                if z > zbuf[idx] {
                                    let inv_w = (w0 * bt.inv_w0 + w1 * bt.inv_w1 + w2 * bt.inv_w2).max(1e-6);
                                    let u = (w0 * bt.u0 + w1 * bt.u1 + w2 * bt.u2) / inv_w; // 0..18 cm
                                    let v = (w0 * bt.v0 + w1 * bt.v1 + w2 * bt.v2) / inv_w; // 0..18 cm
                                    zbuf[idx] = z;

                                    let o = idx * 4;
                                    // Border frame (outer 0.18cm edge) + front indicator strip at v > 17.65
                                    let on_border = u < 0.16 || u > 17.84 || v < 0.16 || v > 17.84;
                                    let on_front_bar = v > 17.55 && u > 5.5 && u < 12.5;
                                    let du = (u - u.round()).abs();
                                    let dv = (v - v.round()).abs();
                                    let near_center_x = (u - 9.0).abs() < 0.06;
                                    let near_center_z = (v - 9.0).abs() < 0.06;
                                    let major_u = ((u - 9.0).abs() % 5.0).min(5.0 - ((u - 9.0).abs() % 5.0)) < 0.055;
                                    let major_v = ((v - 9.0).abs() % 5.0).min(5.0 - ((v - 9.0).abs() % 5.0)) < 0.055;
                                    let minor_grid = du < 0.042 || dv < 0.042;

                                    let (r, g, b) = if on_front_bar {
                                        (58u8, 148u8, 246u8)
                                    } else if on_border {
                                        (96, 134, 184)
                                    } else if near_center_x {
                                        (176, 86, 86) // subtle X-centerline
                                    } else if near_center_z {
                                        (76, 142, 198) // subtle Z-centerline
                                    } else if major_u || major_v {
                                        (76, 86, 102)
                                    } else if minor_grid {
                                        (56, 63, 74)
                                    } else {
                                        // Subtle PEI micro-grain slate
                                        let grain = (((u * 23.0) as i32 ^ (v * 23.0) as i32) & 3) as u8;
                                        (34 + grain, 38 + grain, 46 + grain)
                                    };
                                    buf[o] = r;
                                    buf[o + 1] = g;
                                    buf[o + 2] = b;
                                    buf[o + 3] = 255;
                                }
                            }
                        }
                    }
                }

                // 2. Rasterize 3D model triangles with per-pixel Phong shading & color override
                for t in &proj_tris {
                    if t.max_y < sy0 || t.min_y > sy1 {
                        continue;
                    }
                    let y_start = t.min_y.max(sy0);
                    let y_end = t.max_y.min(sy1);
                    for py in y_start..=y_end {
                        let fy = py as f32 + 0.5;
                        let ly = py - sy0;
                        let row_off = ly * w;
                        for px in t.min_x..=t.max_x {
                            let fx = px as f32 + 0.5;
                            let w0 = ((t.x1 - fx) * (t.y2 - fy) - (t.y1 - fy) * (t.x2 - fx)) * t.inv_area;
                            let w1 = ((t.x2 - fx) * (t.y0 - fy) - (t.y2 - fy) * (t.x0 - fx)) * t.inv_area;
                            let w2 = 1.0 - w0 - w1;
                            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                                let z = w0 * t.z0 + w1 * t.z1 + w2 * t.z2;
                                let idx = row_off + px;
                                if z > zbuf[idx] {
                                    zbuf[idx] = z;
                                    let n = Vec3(
                                        w0 * t.n0.0 + w1 * t.n1.0 + w2 * t.n2.0,
                                        w0 * t.n0.1 + w1 * t.n1.1 + w2 * t.n2.1,
                                        w0 * t.n0.2 + w1 * t.n1.2 + w2 * t.n2.2,
                                    )
                                    .normalize();
                                    let ndl1 = n.dot(key_light).abs();
                                    let ndl2 = n.dot(fill_light).abs() * 0.34;
                                    let rim = n.dot(rim_light).abs().powf(2.0) * 0.16;
                                    let spec = n.dot(half_vec).abs().powf(28.0) * 0.24;
                                    let lum = (0.18 + ndl1 * 0.68 + ndl2 + rim).clamp(0.0, 1.15);
                                    let o = idx * 4;
                                    let is_edge = wireframe && (w0 < 0.045 || w1 < 0.045 || w2 < 0.045);
                                    if is_edge {
                                        buf[o] = 96;
                                        buf[o + 1] = 188;
                                        buf[o + 2] = 255;
                                        buf[o + 3] = 255;
                                    } else {
                                        let (mut br, mut bg, mut bb) = if let Some((c1, c2)) = color_override {
                                            let gt = (w0 * t.t0 + w1 * t.t1 + w2 * t.t2).clamp(0.0, 1.0);
                                            // Top -> Bottom (`c1` -> `c2`) smooth dual-tone silk PLA gradient
                                            let r = c2[0] as f32 + (c1[0] as f32 - c2[0] as f32) * gt;
                                            let g = c2[1] as f32 + (c1[1] as f32 - c2[1] as f32) * gt;
                                            let b = c2[2] as f32 + (c1[2] as f32 - c2[2] as f32) * gt;
                                            (r, g, b)
                                        } else if let Some(ec) = t.emb_color {
                                            (ec[0] as f32, ec[1] as f32, ec[2] as f32)
                                        } else {
                                            (216.0, 224.0, 236.0)
                                        };
                                        if color_override.is_none() {
                                            if let Some(ti) = t.tex_idx {
                                                if let Some((tw, th, trgba)) = self.textures.get(ti as usize) {
                                                    let u = (w0 * t.uv0[0] + w1 * t.uv1[0] + w2 * t.uv2[0]).rem_euclid(1.0);
                                                    let v = (w0 * t.uv0[1] + w1 * t.uv1[1] + w2 * t.uv2[1]).rem_euclid(1.0);
                                                    let tx = ((u * (*tw as f32)) as u32).min(tw.saturating_sub(1));
                                                    let ty = ((v * (*th as f32)) as u32).min(th.saturating_sub(1));
                                                    let tidx = ((ty * tw + tx) * 4) as usize;
                                                    if tidx + 2 < trgba.len() {
                                                        br = (trgba[tidx] as f32) * (br / 255.0);
                                                        bg = (trgba[tidx + 1] as f32) * (bg / 255.0);
                                                        bb = (trgba[tidx + 2] as f32) * (bb / 255.0);
                                                    }
                                                }
                                            }
                                        }
                                        if t.unlit && color_override.is_none() {
                                            buf[o] = br.clamp(0.0, 255.0) as u8;
                                            buf[o + 1] = bg.clamp(0.0, 255.0) as u8;
                                            buf[o + 2] = bb.clamp(0.0, 255.0) as u8;
                                        } else {
                                            buf[o] = (lum * br + spec * 44.0).min(255.0) as u8;
                                            buf[o + 1] = (lum * bg + spec * 44.0).min(255.0) as u8;
                                            buf[o + 2] = (lum * bb + spec * 40.0).min(255.0) as u8;
                                        }
                                        buf[o + 3] = 255;
                                    }
                                }
                            }
                        }
                    }
                }

                if ss == 1 {
                    out_band.copy_from_slice(&buf);
                } else {
                    for y in 0..cur_out_h {
                        let r0 = y * 2;
                        let r1 = r0 + 1;
                        for x in 0..out_w {
                            let c0 = x * 2;
                            let c1 = c0 + 1;
                            let i00 = (r0 * w + c0) * 4;
                            let i10 = (r0 * w + c1) * 4;
                            let i01 = (r1 * w + c0) * 4;
                            let i11 = (r1 * w + c1) * 4;
                            let oi = (y * out_w + x) * 4;
                            out_band[oi] = ((buf[i00] as u16 + buf[i10] as u16 + buf[i01] as u16 + buf[i11] as u16 + 2) >> 2) as u8;
                            out_band[oi + 1] = ((buf[i00 + 1] as u16 + buf[i10 + 1] as u16 + buf[i01 + 1] as u16 + buf[i11 + 1] as u16 + 2) >> 2) as u8;
                            out_band[oi + 2] = ((buf[i00 + 2] as u16 + buf[i10 + 2] as u16 + buf[i01 + 2] as u16 + buf[i11 + 2] as u16 + 2) >> 2) as u8;
                            out_band[oi + 3] = 255;
                        }
                    }
                }
            });

        out
    }
}

pub fn decode_mesh3d(data: &[u8], ext_label: &str, max_edge: u32) -> CodecResult<FrameImage> {
    decode_mesh3d_with_dir(data, ext_label, None, max_edge)
}

pub fn decode_mesh3d_with_dir(
    data: &[u8],
    ext_label: &str,
    base_dir: Option<&std::path::Path>,
    max_edge: u32,
) -> CodecResult<FrameImage> {
    let scene = Mesh3dScene::from_bytes_with_dir(data, ext_label, base_dir)
        .ok_or_else(|| CodecError::DecodeFailed(format!("无法解析 3D 模型 ({ext_label})")))?;
    let size = max_edge.clamp(96, 1280);
    let rgba = scene.render_orbit(size, size, 0.62, 0.42, 1.0, 0.0, 0.0, size >= 384);

    Ok(FrameImage {
        width: size,
        height: size,
        full_width: size,
        full_height: size,
        pixels: PixelBuffer::Rgba8(rgba),
        color_space: ColorSpaceTag::Srgb,
        icc_profile: None,
        exif_orientation: 1,
        metrics: FrameMetrics {
            format_label: ext_label.to_ascii_uppercase(),
            backend_label: "Native Rust 3D".into(),
            ..Default::default()
        },
    })
}

/// Pre-bake a lightweight low-resolution 360-degree spinning thumbnail sequence for 3D filmstrip cards!
/// Uses `ss = 1` (no supersampling) at e.g. `96×96` so 16 frames render in ~5 ms total (< 0.6 MB RAM).
pub fn render_mesh3d_spin_frames(
    path: &std::path::Path,
    ext_label: &str,
    size: u32,
    frame_count: usize,
) -> Option<(u32, u32, Vec<Vec<u8>>)> {
    render_mesh3d_spin_frames_with_color(path, ext_label, size, frame_count, None)
}

/// Same as `render_mesh3d_spin_frames` with optional custom color override (`色 → 色`).
/// Uses 2x2 SSAA (`ssaa_2x = true`) so dense high-poly `.3mf` meshes NEVER flicker or strobe while spinning!
pub fn render_mesh3d_spin_frames_with_color(
    path: &std::path::Path,
    ext_label: &str,
    size: u32,
    frame_count: usize,
    color_override: Option<([u8; 3], [u8; 3])>,
) -> Option<(u32, u32, Vec<Vec<u8>>)> {
    let scene = Mesh3dScene::from_path(path, ext_label)?;
    let dim = size.clamp(64, 128);
    let n = frame_count.clamp(8, 24);
    let opts = Model3dRenderOpts {
        wireframe: false,
        show_heatbed: false,
        color_override,
    };
    let mut frames = Vec::with_capacity(n);
    for i in 0..n {
        let yaw = 0.62 + (i as f32 / n as f32) * std::f32::consts::TAU;
        let rgba = scene.render_orbit_with_opts(dim, dim, yaw, 0.42, 1.0, 0.0, 0.0, true, opts);
        frames.push(rgba);
    }
    Some((dim, dim, frames))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimal_3mf_xml_with_color_and_transform() {
        let xml = r##"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <resources>
    <basematerials id="1">
      <base name="PLA Red" displaycolor="#E53935"/>
    </basematerials>
    <object id="2" type="model" pid="1" pindex="0">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/>
          <vertex x="20" y="0" z="0"/>
          <vertex x="0" y="20" z="0"/>
          <vertex x="0" y="0" z="20"/>
        </vertices>
        <triangles>
          <triangle v1="0" v2="1" v3="2"/>
          <triangle v1="0" v2="1" v3="3"/>
          <triangle v1="1" v2="2" v3="3"/>
          <triangle v1="2" v2="0" v3="3"/>
        </triangles>
      </mesh>
    </object>
  </resources>
  <build>
    <item objectid="2" transform="1 0 0 0 1 0 0 0 1 10 10 0"/>
  </build>
</model>"##;
        let parsed = parse_3mf_model_xml(xml);
        assert_eq!(parsed.objects.len(), 1);
        assert_eq!(parsed.build_items.len(), 1);
        let obj = &parsed.objects[&2];
        assert_eq!(obj.verts.len(), 4);
        assert_eq!(obj.tris.len(), 4);
        assert_eq!(obj.default_color, Some([0xE5, 0x39, 0x35]));
    }

    #[test]
    #[ignore = "real-sample diagnostic on local 16601 models"]
    fn diag_real_16601_models() {
        let dir = std::path::Path::new(r"D:\相册\photo test\test\Toon_Models\16601");
        for (fname, ext) in [
            ("16601_toon.glb", "GLB"),
            ("16601_toon_1.fbx", "FBX"),
            ("16601_toon.blend", "BLEND"),
            ("16601_animated_toon.blend", "BLEND"),
        ] {
            let p = dir.join(fname);
            let Ok(bytes) = std::fs::read(&p) else {
                eprintln!("{fname}: MISSING");
                continue;
            };
            match Mesh3dScene::from_bytes(&bytes, ext) {
                Some(sc) => {
                    let tex_tris = sc.tris.iter().filter(|t| t.tex_idx.is_some()).count();
                    let unlit_tris = sc.tris.iter().filter(|t| t.unlit).count();
                    let (mut minx, mut maxx) = (f32::INFINITY, f32::NEG_INFINITY);
                    let (mut miny, mut maxy) = (f32::INFINITY, f32::NEG_INFINITY);
                    let (mut minz, mut maxz) = (f32::INFINITY, f32::NEG_INFINITY);
                    for t in &sc.tris {
                        for v in [t.v0, t.v1, t.v2] {
                            minx = minx.min(v.0); maxx = maxx.max(v.0);
                            miny = miny.min(v.1); maxy = maxy.max(v.1);
                            minz = minz.min(v.2); maxz = maxz.max(v.2);
                        }
                    }
                    eprintln!(
                        "{fname}: OK tris={} tex_tris={} unlit_tris={} textures={} bbox=({:.2}x{:.2}x{:.2})",
                        sc.tris.len(),
                        tex_tris,
                        unlit_tris,
                        sc.textures.len(),
                        maxx - minx,
                        maxy - miny,
                        maxz - minz
                    );
                }
                None => {
                    eprintln!("{fname}: PARSE_NONE (bytes={})", bytes.len());
                    if ext == "BLEND" {
                        use std::io::Read;
                        let mut out = Vec::new();
                        let mut tmp = [0u8; 65536];
                        let mut fpos = 0usize;
                        let mut frames = 0usize;
                        let mut skips = 0usize;
                        while fpos + 4 <= bytes.len() && out.len() < 256 * 1024 * 1024 {
                            let magic = u32::from_le_bytes([bytes[fpos], bytes[fpos + 1], bytes[fpos + 2], bytes[fpos + 3]]);
                            if (magic & 0xFFFF_FFF0) == 0x184D_2A50 {
                                skips += 1;
                                if fpos + 8 > bytes.len() { break; }
                                let sl = u32::from_le_bytes([bytes[fpos + 4], bytes[fpos + 5], bytes[fpos + 6], bytes[fpos + 7]]) as usize;
                                fpos = fpos.saturating_add(8 + sl);
                                continue;
                            }
                            if magic != 0xFD2F_B528 {
                                eprintln!("  stopped at fpos={fpos}/{} magic={magic:#010X}", bytes.len());
                                break;
                            }
                            frames += 1;
                            let mut cur = std::io::Cursor::new(&bytes[fpos..]);
                            match ruzstd::StreamingDecoder::new(&mut cur) {
                                Ok(mut dec) => {
                                    loop {
                                        match dec.read(&mut tmp) {
                                            Ok(0) => break,
                                            Ok(n) => out.extend_from_slice(&tmp[..n]),
                                            Err(e) => { eprintln!("  frame {frames} read err: {e}"); break; }
                                        }
                                    }
                                    let c = cur.position() as usize;
                                    eprintln!("  frame {frames}: consumed={c} out_len={}", out.len());
                                    if c == 0 { break; }
                                    fpos += c;
                                }
                                Err(e) => { eprintln!("  frame {frames} init err: {e}"); break; }
                            }
                        }
                        let hdr_s = String::from_utf8_lossy(&out[..out.len().min(24)]);
                        let has_dna = out.windows(4).any(|w| w == b"DNA1");
                        let has_me = out.windows(4).any(|w| w == b"ME\0\0");
                        eprintln!("  BLEND DIAG: frames={frames} skips={skips} decomp={} hdr={hdr_s:?} has_dna={has_dna} has_me={has_me}", out.len());
                        if let Some(d0) = out.windows(4).position(|w| w == b"SDNA") {
                            let dna = &out[d0..];
                            let ru16 = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
                            let ru32 = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                            let mut dp = 8usize;
                            let nc = ru32(&dna[dp..dp+4]) as usize; dp += 4;
                            let mut names = Vec::with_capacity(nc);
                            for _ in 0..nc { let s=dp; while dp<dna.len() && dna[dp]!=0 {dp+=1;} names.push(std::str::from_utf8(&dna[s..dp]).unwrap_or("")); dp+=1; }
                            dp = (dp + 3) & !3; dp += 4;
                            let tc = ru32(&dna[dp..dp+4]) as usize; dp += 4;
                            let mut types = Vec::with_capacity(tc);
                            for _ in 0..tc { let s=dp; while dp<dna.len() && dna[dp]!=0 {dp+=1;} types.push(std::str::from_utf8(&dna[s..dp]).unwrap_or("")); dp+=1; }
                            dp = (dp + 3) & !3; dp += 4 + tc * 2;
                            dp = (dp + 3) & !3; dp += 4;
                            let sc = ru32(&dna[dp..dp+4]) as usize; dp += 4;
                            for _ in 0..sc {
                                let st = types[ru16(&dna[dp..dp+2]) as usize];
                                let fc = ru16(&dna[dp+2..dp+4]) as usize; dp += 4;
                                let mut flds = Vec::new();
                                for _ in 0..fc {
                                    let ft = types[ru16(&dna[dp..dp+2]) as usize];
                                    let fnm = names[ru16(&dna[dp+2..dp+4]) as usize];
                                    dp += 4;
                                    flds.push(format!("{ft}:{fnm}"));
                                }
                                if matches!(st, "Mesh" | "AttributeStorage" | "Attribute" | "AttributeArray" | "Object" | "Image" | "PackedFile" | "Material") {
                                    eprintln!("  SDNA {st}: {}", flds.join(", "));
                                }
                            }
                        }
                        // Also verify first 5 BHeads at offset 17
                        let mut bp = 17usize;
                        for bi in 0..5 {
                            if bp + 32 > out.len() { break; }
                            let c = String::from_utf8_lossy(&out[bp..bp+4]);
                            let sd = i32::from_le_bytes(out[bp+4..bp+8].try_into().unwrap());
                            let op = u64::from_le_bytes(out[bp+8..bp+16].try_into().unwrap());
                            let ln = i64::from_le_bytes(out[bp+16..bp+24].try_into().unwrap());
                            let nr = i64::from_le_bytes(out[bp+24..bp+32].try_into().unwrap());
                            eprintln!("  BHead[{bi}]@{bp}: code={c:?} sdna={sd} old={op:#X} len={ln} nr={nr}");
                            if ln < 0 || bp + 32 + ln as usize > out.len() { break; }
                            bp += 32 + ln as usize;
                        }
                    }
                }
            }
        }
    }
}
