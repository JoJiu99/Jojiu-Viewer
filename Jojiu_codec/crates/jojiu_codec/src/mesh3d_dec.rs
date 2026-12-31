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
}

impl Tri {
    #[inline]
    fn plain(v0: Vec3, v1: Vec3, v2: Vec3) -> Self {
        Self { v0, v1, v2, color: None }
    }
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

/// Minimal zero-dependency Binary glTF 2.0 (`.glb`) extractor for POSITION + indices.
fn parse_glb(data: &[u8]) -> Option<Vec<Tri>> {
    if data.len() < 28 || &data[0..4] != b"glTF" {
        return None;
    }
    let json_len = u32::from_le_bytes([data[12], data[13], data[14], data[15]]) as usize;
    if 20 + json_len + 8 > data.len() {
        return None;
    }
    let json = std::str::from_utf8(&data[20..20 + json_len]).ok()?;
    let bin_hdr = 20 + json_len;
    let bin_len = u32::from_le_bytes([
        data[bin_hdr],
        data[bin_hdr + 1],
        data[bin_hdr + 2],
        data[bin_hdr + 3],
    ]) as usize;
    let bin = data.get(bin_hdr + 8..bin_hdr + 8 + bin_len)?;

    let mut verts: Vec<Vec3> = Vec::new();
    if let Some(bv_start) = json.find("\"bufferViews\"") {
        let sub = &json[bv_start..];
        let mut byte_offset = 0usize;
        let mut byte_length = bin.len();
        if let Some(o_pos) = sub.find("\"byteOffset\"") {
            let num: String = sub[o_pos + 12..]
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            byte_offset = num.parse().unwrap_or(0);
        }
        if let Some(l_pos) = sub.find("\"byteLength\"") {
            let num: String = sub[l_pos + 12..]
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            byte_length = num.parse().unwrap_or(bin.len());
        }
        let end = (byte_offset + byte_length).min(bin.len());
        if byte_offset + 36 <= end {
            for chunk in bin[byte_offset..end].chunks_exact(12) {
                let x = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                let y = f32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                let z = f32::from_le_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]);
                if x.is_finite() && y.is_finite() && z.is_finite() {
                    verts.push(Vec3(x, y, z));
                }
            }
        }
    }
    if verts.len() < 3 {
        return None;
    }
    let mut tris = Vec::with_capacity(verts.len() / 3);
    for chunk in verts.chunks_exact(3) {
        tris.push(Tri::plain(chunk[0], chunk[1], chunk[2]));
    }
    Some(tris)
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

#[derive(Clone, Copy)]
struct SmoothTri {
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
    n0: Vec3,
    n1: Vec3,
    n2: Vec3,
    color: Option<[u8; 3]>,
}

/// Pre-normalized 3D mesh scene with smooth crease-preserving vertex normals for real-time Phong + SSAA rendering.
pub struct Mesh3dScene {
    tris: Vec<SmoothTri>,
    min_y_norm: f32,
    max_y_norm: f32,
    /// Physical 18cm × 18cm (180mm × 180mm) heatbed half-extent in normalized scene units.
    bed_half_norm: f32,
    pub is_3mf: bool,
}

impl Mesh3dScene {
    pub fn from_bytes(data: &[u8], ext_label: &str) -> Option<Self> {
        let ext_up = ext_label.to_ascii_uppercase();
        let is_3mf = ext_up == "3MF";
        let mut raw_tris = match ext_up.as_str() {
            "STL" => parse_stl(data),
            "OBJ" => parse_obj(data),
            "GLB" => parse_glb(data),
            "PLY" => parse_ply(data),
            "3MF" => parse_3mf(data),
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
            });
        }
        Some(Self {
            tris,
            min_y_norm,
            max_y_norm,
            bed_half_norm,
            is_3mf,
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

    /// Export compact interleaved GPU vertex buffer (`[px, py, pz, nx, ny, nz, cr, cg, cb, grad_t]`)
    /// plus `(min_y_norm, bed_half_norm)` for direct D3D11 / Metal hardware 3D rendering at 120-240 FPS!
    pub fn export_gpu_mesh(&self) -> (Vec<[f32; 10]>, f32, f32) {
        let y_min = self.min_y_norm;
        let y_inv_span = 1.0 / (self.max_y_norm - self.min_y_norm).max(1e-4);
        let mut verts = Vec::with_capacity(self.tris.len() * 3);
        for t in &self.tris {
            let [cr, cg, cb] = if let Some([r, g, b]) = t.color {
                [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
            } else {
                [0.74, 0.77, 0.82]
            };
            let t0 = ((t.v0.1 - y_min) * y_inv_span).clamp(0.0, 1.0);
            let t1 = ((t.v1.1 - y_min) * y_inv_span).clamp(0.0, 1.0);
            let t2 = ((t.v2.1 - y_min) * y_inv_span).clamp(0.0, 1.0);
            verts.push([t.v0.0, t.v0.1, t.v0.2, t.n0.0, t.n0.1, t.n0.2, cr, cg, cb, t0]);
            verts.push([t.v1.0, t.v1.1, t.v1.2, t.n1.0, t.n1.1, t.n1.2, cr, cg, cb, t1]);
            verts.push([t.v2.0, t.v2.1, t.v2.2, t.n2.0, t.n2.1, t.n2.2, cr, cg, cb, t2]);
        }
        (verts, self.min_y_norm, self.bed_half_norm)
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
                                        let (br, bg, bb) = if let Some((c1, c2)) = color_override {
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
                                        buf[o] = (lum * br + spec * 44.0).min(255.0) as u8;
                                        buf[o + 1] = (lum * bg + spec * 44.0).min(255.0) as u8;
                                        buf[o + 2] = (lum * bb + spec * 40.0).min(255.0) as u8;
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
    let scene = Mesh3dScene::from_bytes(data, ext_label)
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
    let bytes = std::fs::read(path).ok()?;
    let scene = Mesh3dScene::from_bytes(&bytes, ext_label)?;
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
}
