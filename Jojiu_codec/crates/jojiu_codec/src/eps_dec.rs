// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Pure-Rust Encapsulated PostScript (`.eps` / `.ps`) Vector Engine & Infinite Zoom Rasterizer.
//!
//! Works identically on Windows and macOS (including macOS 14/15+ where Apple removed `CGPSConverter`):
//! 1. Unwraps DOS Binary EPS (`C5 D0 D3 C6`) or ASCII PostScript (`%!PS-Adobe-...`).
//! 2. Parses `%%HiResBoundingBox` / `%%BoundingBox` (including `(atend)` trailer scan).
//! 3. Supports BOTH classic PostScript / Adobe Illustrator (`m/l/c/f/s/rg/k`) AND modern Adobe
//!    Illustrator AGM Core (`%%EndPageSetup`, `pgsv/pgrs/ct/np/mo/li/cv/cp/clp/eoclp/cmyk/rgb/gry`,
//!    `level3` `<linearGradient>`/`<radialGradient>` `shfill` shadings, and `Adobe_AGM_Image` `img`
//!    inline ASCII85 + RunLengthDecode / FlateDecode CMYK/RGB raster streams!).
//! 4. Caches `Arc<resvg::usvg::Tree>` per file for **10000% 0-mosaic floating-UV vector ROI zoom**.
//! 5. Gracefully falls back to DOS TIFF, EPSI (`%%BeginPreview`), or embedded JPEG/PNG if an exotic
//!    EPS contains zero parseable vector drawing operations.

use flate2::read::ZlibDecoder;
use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer,
};
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as FmtWrite;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

// ---------------------------------------------------------------------------
// 1. Cached Parsed EPS Vector Scene (4-file LRU for instant 0-mosaic ROI zoom)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct CachedEpsTree {
    path: PathBuf,
    file_len: u64,
    mtime_secs: u64,
    tree: Arc<crate::vector_dec::SvgTree>,
    bbox_pts: [f32; 4],
    op_count: usize,
}

static EPS_TREE_CACHE: OnceLock<Mutex<VecDeque<CachedEpsTree>>> = OnceLock::new();
static EPS_PARSE_LOCK: Mutex<()> = Mutex::new(());

fn eps_cache() -> &'static Mutex<VecDeque<CachedEpsTree>> {
    EPS_TREE_CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(4)))
}

/// Return the already-parsed `SvgTree` for a cached `.eps` / `.ps` file (for instant GPU Vector2D upload!).
pub fn get_cached_eps_tree(path: &Path) -> Option<Arc<crate::vector_dec::SvgTree>> {
    let (flen, mt) = file_sig(path);
    eps_cache().lock().ok().and_then(|guard| {
        guard
            .iter()
            .find(|c| c.path == path && c.file_len == flen && c.mtime_secs == mt)
            .map(|c| Arc::clone(&c.tree))
    })
}

fn file_sig(path: &Path) -> (u64, u64) {
    match std::fs::metadata(path) {
        Ok(m) => {
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (m.len(), mt)
        }
        Err(_) => (0, 0),
    }
}

/// Extract the PostScript section from DOS Binary EPS (`C5 D0 D3 C6`) or return raw ASCII bytes.
fn extract_ps_section(data: &[u8]) -> &[u8] {
    if data.len() >= 30 && &data[0..4] == b"\xC5\xD0\xD3\xC6" {
        let ps_off = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        let ps_len = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
        if ps_len > 0 && ps_off.checked_add(ps_len).map_or(false, |e| e <= data.len()) {
            return &data[ps_off..ps_off + ps_len];
        }
    }
    data
}

/// Parse `%%HiResBoundingBox:` or `%%BoundingBox:` (handles `(atend)` in trailer too).
fn parse_eps_bounding_box(ps: &[u8]) -> Option<[f64; 4]> {
    let parse_line = |bytes: &[u8], tag: &[u8]| -> Option<[f64; 4]> {
        let mut pos = 0usize;
        while pos + tag.len() < bytes.len() {
            if let Some(rel) = bytes[pos..].windows(tag.len()).position(|w| w == tag) {
                let start = pos + rel + tag.len();
                let end = bytes[start..]
                    .iter()
                    .position(|&b| b == b'\r' || b == b'\n')
                    .map(|p| start + p)
                    .unwrap_or(bytes.len());
                let s = String::from_utf8_lossy(&bytes[start..end]);
                let nums: Vec<f64> = s
                    .split_whitespace()
                    .filter_map(|t| t.parse::<f64>().ok())
                    .collect();
                if nums.len() >= 4 && nums[2] > nums[0] && nums[3] > nums[1] {
                    return Some([nums[0], nums[1], nums[2], nums[3]]);
                }
                pos = end;
            } else {
                break;
            }
        }
        None
    };

    let head = &ps[..ps.len().min(65536)];
    let tail_start = ps.len().saturating_sub(65536);
    let tail = &ps[tail_start..];
    parse_line(head, b"%%HiResBoundingBox:")
        .or_else(|| parse_line(tail, b"%%HiResBoundingBox:"))
        .or_else(|| parse_line(head, b"%%BoundingBox:"))
        .or_else(|| parse_line(tail, b"%%BoundingBox:"))
}

// ---------------------------------------------------------------------------
// 2. PostScript Tokenizer & Stack-Based Vector + AGM + Gradient Interpreter
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum PsVal {
    Num(f64),
    Bool(bool),
    Name(String),
    ExecName(String),
    Str(Vec<u8>),
    Array(Vec<PsVal>),
    Proc(Vec<PsVal>),
    Dict(HashMap<String, PsVal>),
    InlineImg(Vec<u8>),
    Mark,
    Null,
}

impl PsVal {
    fn as_f64(&self) -> Option<f64> {
        match self {
            PsVal::Num(v) => Some(*v),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            PsVal::Bool(b) => Some(*b),
            PsVal::Num(v) => Some(*v != 0.0),
            _ => None,
        }
    }
    fn as_name(&self) -> Option<&str> {
        match self {
            PsVal::Name(s) | PsVal::ExecName(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

fn is_ps_delim(b: u8) -> bool {
    matches!(
        b,
        b' ' | b'\t'
            | b'\r'
            | b'\n'
            | 0x0C
            | 0x00
            | b'('
            | b')'
            | b'<'
            | b'>'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'/'
            | b'%'
    )
}

fn decode_ascii85(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() * 4 / 5);
    let mut group = [0u32; 5];
    let mut n = 0usize;
    let mut i = 0usize;
    while i < src.len() {
        let b = src[i];
        i += 1;
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'~' {
            break;
        }
        if b == b'z' && n == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        if (b'!'..=b'u').contains(&b) {
            group[n] = (b - b'!') as u32;
            n += 1;
            if n == 5 {
                let mut val: u64 = 0;
                for &g in &group {
                    val = val * 85 + g as u64;
                }
                out.extend_from_slice(&(val as u32).to_be_bytes());
                n = 0;
            }
        }
    }
    if n >= 2 {
        for g in group.iter_mut().skip(n) {
            *g = 84;
        }
        let mut val: u64 = 0;
        for &g in &group {
            val = val * 85 + g as u64;
        }
        let bytes = (val as u32).to_be_bytes();
        out.extend_from_slice(&bytes[..(n - 1)]);
    }
    out
}

fn decode_hex_bytes(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len() / 2);
    let mut hi: Option<u8> = None;
    for &b in src {
        let nibble = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => continue,
        };
        if let Some(h) = hi.take() {
            out.push((h << 4) | nibble);
        } else {
            hi = Some(nibble);
        }
    }
    if let Some(h) = hi {
        out.push(h << 4);
    }
    out
}

fn decode_rle_bytes(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < src.len() && out.len() < 32 * 1024 * 1024 {
        let b = src[i];
        i += 1;
        if b == 128 {
            break;
        } else if b < 128 {
            let cnt = b as usize + 1;
            let end = (i + cnt).min(src.len());
            out.extend_from_slice(&src[i..end]);
            i = end;
        } else {
            let cnt = 257 - b as usize;
            if i < src.len() {
                let v = src[i];
                i += 1;
                out.resize(out.len() + cnt, v);
            }
        }
    }
    out
}

fn base64_encode(data: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[((n >> 18) & 63) as usize] as char);
        out.push(TBL[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TBL[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TBL[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn parse_ps_number(tok: &str) -> Option<f64> {
    if let Some((rad_s, num_s)) = tok.split_once('#') {
        if let Ok(rad) = rad_s.parse::<u32>() {
            if (2..=36).contains(&rad) {
                if let Ok(v) = i64::from_str_radix(num_s, rad) {
                    return Some(v as f64);
                }
            }
        }
    }
    tok.parse::<f64>().ok().filter(|v| v.is_finite())
}

struct PsTokenizer<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> PsTokenizer<'a> {
    fn new(src: &'a [u8]) -> Self {
        Self { src, pos: 0 }
    }

    fn skip_ws_and_comments(&mut self) {
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0C | 0x00) {
                self.pos += 1;
            } else if b == b'%' {
                if self.src[self.pos..].starts_with(b"%%BeginPreview:") {
                    if let Some(rel) = self.src[self.pos..]
                        .windows(12)
                        .position(|w| w == b"%%EndPreview")
                    {
                        self.pos += rel + 12;
                    }
                } else if self.src[self.pos..].starts_with(b"%AI9_PrivateDataBegin") {
                    if let Some(rel) = self.src[self.pos..]
                        .windows(19)
                        .position(|w| w == b"%AI9_PrivateDataEnd")
                    {
                        self.pos += rel + 19;
                    }
                }
                while self.pos < self.src.len()
                    && self.src[self.pos] != b'\r'
                    && self.src[self.pos] != b'\n'
                {
                    self.pos += 1;
                }
            } else if self.src[self.pos..].starts_with(b"<?xpacket") {
                if let Some(rel) = self.src[self.pos..]
                    .windows(14)
                    .position(|w| w == b"<?xpacket end=")
                {
                    self.pos += rel + 14;
                    if let Some(end_q) = self.src[self.pos..].windows(2).position(|w| w == b"?>") {
                        self.pos += end_q + 2;
                    }
                    continue;
                }
                break;
            } else {
                break;
            }
        }
    }

    fn read_ps_string(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut depth = 1usize;
        self.pos += 1;
        while self.pos < self.src.len() && depth > 0 {
            let b = self.src[self.pos];
            self.pos += 1;
            if b == b'\\' && self.pos < self.src.len() {
                let esc = self.src[self.pos];
                self.pos += 1;
                match esc {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => out.push(0x08),
                    b'f' => out.push(0x0C),
                    b'\r' => {
                        if self.pos < self.src.len() && self.src[self.pos] == b'\n' {
                            self.pos += 1;
                        }
                    }
                    b'\n' => {}
                    b'0'..=b'7' => {
                        let mut val = (esc - b'0') as u16;
                        for _ in 0..2 {
                            if self.pos < self.src.len()
                                && (b'0'..=b'7').contains(&self.src[self.pos])
                            {
                                val = val * 8 + (self.src[self.pos] - b'0') as u16;
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                        out.push((val & 0xFF) as u8);
                    }
                    other => out.push(other),
                }
            } else if b == b'(' {
                depth += 1;
                out.push(b);
            } else if b == b')' {
                depth -= 1;
                if depth > 0 {
                    out.push(b);
                }
            } else {
                out.push(b);
            }
        }
        out
    }

    fn next_token(&mut self, depth: usize) -> Option<PsVal> {
        self.skip_ws_and_comments();
        if self.pos >= self.src.len() {
            return None;
        }
        let b = self.src[self.pos];
        match b {
            b'(' => Some(PsVal::Str(self.read_ps_string())),
            b'<' => {
                if self.pos + 1 < self.src.len() && self.src[self.pos + 1] == b'<' {
                    self.pos += 2;
                    Some(PsVal::ExecName("<<".into()))
                } else if self.pos + 1 < self.src.len() && self.src[self.pos + 1] == b'~' {
                    self.pos += 2;
                    let start = self.pos;
                    while self.pos + 1 < self.src.len()
                        && !(self.src[self.pos] == b'~' && self.src[self.pos + 1] == b'>')
                    {
                        self.pos += 1;
                    }
                    let slice = &self.src[start..self.pos];
                    if self.pos + 1 < self.src.len() {
                        self.pos += 2;
                    }
                    Some(PsVal::Str(decode_ascii85(slice)))
                } else {
                    self.pos += 1;
                    let start = self.pos;
                    while self.pos < self.src.len() && self.src[self.pos] != b'>' {
                        self.pos += 1;
                    }
                    let slice = &self.src[start..self.pos];
                    if self.pos < self.src.len() {
                        self.pos += 1;
                    }
                    Some(PsVal::Str(decode_hex_bytes(slice)))
                }
            }
            b'>' => {
                if self.pos + 1 < self.src.len() && self.src[self.pos + 1] == b'>' {
                    self.pos += 2;
                    Some(PsVal::ExecName(">>".into()))
                } else {
                    self.pos += 1;
                    Some(PsVal::ExecName(">".into()))
                }
            }
            b'[' => {
                self.pos += 1;
                Some(PsVal::ExecName("[".into()))
            }
            b']' => {
                self.pos += 1;
                Some(PsVal::ExecName("]".into()))
            }
            b'{' => {
                self.pos += 1;
                let mut body = Vec::new();
                if depth < 24 {
                    while let Some(t) = self.next_token(depth + 1) {
                        if matches!(&t, PsVal::ExecName(s) if s == "}") {
                            break;
                        }
                        body.push(t);
                    }
                }
                Some(PsVal::Proc(body))
            }
            b'}' => {
                self.pos += 1;
                Some(PsVal::ExecName("}".into()))
            }
            b'/' => {
                self.pos += 1;
                let immediate = self.pos < self.src.len() && self.src[self.pos] == b'/';
                if immediate {
                    self.pos += 1;
                }
                let start = self.pos;
                while self.pos < self.src.len() && !is_ps_delim(self.src[self.pos]) {
                    self.pos += 1;
                }
                let name = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
                Some(PsVal::Name(name))
            }
            _ => {
                let start = self.pos;
                while self.pos < self.src.len() && !is_ps_delim(self.src[self.pos]) {
                    self.pos += 1;
                }
                let tok = String::from_utf8_lossy(&self.src[start..self.pos]);
                // Adobe AGM `img` / `im` is immediately followed by an inline ASCII85 stream ending in `~>`!
                if depth == 0 && (tok == "img" || tok == "im") {
                    while self.pos < self.src.len()
                        && matches!(self.src[self.pos], b' ' | b'\t' | b'\r' | b'\n')
                    {
                        self.pos += 1;
                    }
                    if let Some(rel) = self.src[self.pos..].windows(2).position(|w| w == b"~>") {
                        let a85 = &self.src[self.pos..self.pos + rel];
                        self.pos += rel + 2;
                        return Some(PsVal::InlineImg(decode_ascii85(a85)));
                    }
                }
                if tok == "true" {
                    Some(PsVal::Bool(true))
                } else if tok == "false" {
                    Some(PsVal::Bool(false))
                } else if tok == "null" {
                    Some(PsVal::Null)
                } else if let Some(n) = parse_ps_number(&tok) {
                    Some(PsVal::Num(n))
                } else {
                    Some(PsVal::ExecName(tok.into_owned()))
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Mat2D {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Mat2D {
    fn identity() -> Self {
        Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 }
    }
    fn pre_mul(self, m: Mat2D) -> Self {
        Self {
            a: m.a * self.a + m.b * self.c,
            b: m.a * self.b + m.b * self.d,
            c: m.c * self.a + m.d * self.c,
            d: m.c * self.b + m.d * self.d,
            e: m.e * self.a + m.f * self.c + self.e,
            f: m.e * self.b + m.f * self.d + self.f,
        }
    }
    fn transform_pt(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.a + y * self.c + self.e, x * self.b + y * self.d + self.f)
    }
    fn transform_vec(&self, dx: f64, dy: f64) -> (f64, f64) {
        (dx * self.a + dy * self.c, dx * self.b + dy * self.d)
    }
    fn avg_scale(&self) -> f64 {
        let sx = (self.a * self.a + self.b * self.b).sqrt();
        let sy = (self.c * self.c + self.d * self.d).sqrt();
        ((sx + sy) * 0.5).max(1e-4)
    }
}

fn cmyk_to_rgb(c: f64, m: f64, y: f64, k: f64) -> [u8; 3] {
    let c = c.clamp(0.0, 1.0);
    let m = m.clamp(0.0, 1.0);
    let y = y.clamp(0.0, 1.0);
    let k = k.clamp(0.0, 1.0);
    let r = (1.0 - c) * (1.0 - k);
    let g = (1.0 - m) * (1.0 - k);
    let b = (1.0 - y) * (1.0 - k);
    [
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn hsb_to_rgb(h: f64, s: f64, v: f64) -> [u8; 3] {
    let h = ((h % 1.0) + 1.0) % 1.0 * 6.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let i = h.floor() as i32;
    let f = h - i as f64;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [
        (r * 255.0).round().clamp(0.0, 255.0) as u8,
        (g * 255.0).round().clamp(0.0, 255.0) as u8,
        (b * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn rgb_hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// Evaluate a PostScript Level-3 Shading Function (`FunctionType` 0, 2, or 3) at `t in [0, 1]`.
fn eval_ps_function(func: &HashMap<String, PsVal>, t: f64) -> Option<Vec<f64>> {
    let ftype = func.get("FunctionType").and_then(|v| v.as_f64()).unwrap_or(0.0) as i32;
    let t = t.clamp(0.0, 1.0);
    match ftype {
        0 => {
            let PsVal::Str(data) = func.get("DataSource")? else {
                return None;
            };
            let n = match func.get("Size") {
                Some(PsVal::Array(a)) => a.first().and_then(|v| v.as_f64()).unwrap_or(1.0) as usize,
                _ => return None,
            };
            if n == 0 || data.is_empty() {
                return None;
            }
            let comps = (data.len() / n).clamp(1, 4);
            let idx_f = t * (n.saturating_sub(1)) as f64;
            let i0 = (idx_f.floor() as usize).min(n - 1);
            let i1 = (i0 + 1).min(n - 1);
            let frac = idx_f - i0 as f64;
            let mut out = Vec::with_capacity(comps);
            for c in 0..comps {
                let v0 = data.get(i0 * comps + c).copied().unwrap_or(0) as f64 / 255.0;
                let v1 = data.get(i1 * comps + c).copied().unwrap_or(0) as f64 / 255.0;
                out.push(v0 + (v1 - v0) * frac);
            }
            Some(out)
        }
        2 => {
            let exp = func.get("N").and_then(|v| v.as_f64()).unwrap_or(1.0);
            let c0: Vec<f64> = match func.get("C0") {
                Some(PsVal::Array(a)) => a.iter().filter_map(|v| v.as_f64()).collect(),
                _ => vec![0.0],
            };
            let c1: Vec<f64> = match func.get("C1") {
                Some(PsVal::Array(a)) => a.iter().filter_map(|v| v.as_f64()).collect(),
                _ => vec![1.0],
            };
            let p = t.powf(exp);
            let len = c0.len().max(c1.len());
            let mut out = Vec::with_capacity(len);
            for i in 0..len {
                let a = c0.get(i).copied().unwrap_or(0.0);
                let b = c1.get(i).copied().unwrap_or(1.0);
                out.push(a + (b - a) * p);
            }
            Some(out)
        }
        3 => {
            let PsVal::Array(funcs) = func.get("Functions")? else {
                return None;
            };
            if funcs.is_empty() {
                return None;
            }
            let bounds: Vec<f64> = match func.get("Bounds") {
                Some(PsVal::Array(a)) => a.iter().filter_map(|v| v.as_f64()).collect(),
                _ => Vec::new(),
            };
            let encode: Vec<f64> = match func.get("Encode") {
                Some(PsVal::Array(a)) => a.iter().filter_map(|v| v.as_f64()).collect(),
                _ => Vec::new(),
            };
            let mut seg = 0usize;
            let mut d0 = 0.0;
            let mut d1 = 1.0;
            for (i, &b) in bounds.iter().enumerate() {
                if t <= b {
                    d1 = b;
                    break;
                }
                d0 = b;
                seg = i + 1;
            }
            if seg >= funcs.len() {
                seg = funcs.len() - 1;
            }
            let local_t = if (d1 - d0).abs() > 1e-9 {
                ((t - d0) / (d1 - d0)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let e0 = encode.get(seg * 2).copied().unwrap_or(0.0);
            let e1 = encode.get(seg * 2 + 1).copied().unwrap_or(1.0);
            let mapped = e0 + (e1 - e0) * local_t;
            if let PsVal::Dict(sub) = &funcs[seg] {
                eval_ps_function(sub, mapped)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn color_vec_to_rgb(vals: &[f64]) -> [u8; 3] {
    match vals.len() {
        4 => cmyk_to_rgb(vals[0], vals[1], vals[2], vals[3]),
        3 => [
            (vals[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (vals[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (vals[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        ],
        1 => {
            let v = (vals[0].clamp(0.0, 1.0) * 255.0).round() as u8;
            [v, v, v]
        }
        _ => [0, 0, 0],
    }
}

#[derive(Clone)]
struct GState {
    ctm: Mat2D,
    fill_rgb: [u8; 3],
    stroke_rgb: [u8; 3],
    line_width: f64,
    line_cap: u8,
    line_join: u8,
    miter_limit: f64,
    dash_array: Vec<f64>,
    dash_offset: f64,
    font_name: String,
    font_size: f64,
    clip_id: Option<u32>,
    clip_bbox_svg: Option<[f64; 4]>,
}

impl Default for GState {
    fn default() -> Self {
        Self {
            ctm: Mat2D::identity(),
            fill_rgb: [0, 0, 0],
            stroke_rgb: [0, 0, 0],
            line_width: 1.0,
            line_cap: 0,
            line_join: 0,
            miter_limit: 10.0,
            dash_array: Vec::new(),
            dash_offset: 0.0,
            font_name: "sans-serif".into(),
            font_size: 12.0,
            clip_id: None,
            clip_bbox_svg: None,
        }
    }
}

#[derive(Clone)]
enum PathSeg {
    Move(f64, f64),
    Line(f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

struct PsInterpreter {
    stack: Vec<PsVal>,
    dicts: Vec<HashMap<String, PsVal>>,
    resources: HashMap<(String, String), PsVal>,
    gstack: Vec<GState>,
    gs: GState,
    path: Vec<PathSeg>,
    cur_pt: Option<(f64, f64)>,
    subpath_start: Option<(f64, f64)>,
    compound_depth: u32,
    compound_path: Vec<PathSeg>,
    active_img_filters: Vec<String>,
    defs_svg: String,
    body_svg: String,
    clip_counter: u32,
    grad_counter: u32,
    draw_ops: usize,
    steps: usize,
    max_steps: usize,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    has_bounds: bool,
    exit_loop: bool,
}

impl PsInterpreter {
    fn new() -> Self {
        let mut user_dict = HashMap::new();
        user_dict.insert("DeviceRGB".into(), PsVal::Name("DeviceRGB".into()));
        user_dict.insert("DeviceCMYK".into(), PsVal::Name("DeviceCMYK".into()));
        user_dict.insert("DeviceGray".into(), PsVal::Name("DeviceGray".into()));
        Self {
            stack: Vec::with_capacity(256),
            dicts: vec![user_dict],
            resources: HashMap::new(),
            gstack: Vec::with_capacity(32),
            gs: GState::default(),
            path: Vec::new(),
            cur_pt: None,
            subpath_start: None,
            compound_depth: 0,
            compound_path: Vec::new(),
            active_img_filters: Vec::new(),
            defs_svg: String::new(),
            body_svg: String::new(),
            clip_counter: 0,
            grad_counter: 0,
            draw_ops: 0,
            steps: 0,
            max_steps: 2_500_000,
            min_x: f64::INFINITY,
            min_y: f64::INFINITY,
            max_x: f64::NEG_INFINITY,
            max_y: f64::NEG_INFINITY,
            has_bounds: false,
            exit_loop: false,
        }
    }

    fn note_pt(&mut self, x: f64, y: f64) {
        if x.is_finite() && y.is_finite() {
            self.min_x = self.min_x.min(x);
            self.min_y = self.min_y.min(y);
            self.max_x = self.max_x.max(x);
            self.max_y = self.max_y.max(y);
            self.has_bounds = true;
        }
    }

    fn pop(&mut self) -> Option<PsVal> {
        self.stack.pop()
    }
    fn pop_f64(&mut self) -> Option<f64> {
        self.stack.pop().and_then(|v| v.as_f64())
    }
    fn lookup(&self, name: &str) -> Option<PsVal> {
        for d in self.dicts.iter().rev() {
            if let Some(v) = d.get(name) {
                return Some(v.clone());
            }
        }
        None
    }
    fn define(&mut self, name: String, val: PsVal) {
        if let Some(d) = self.dicts.last_mut() {
            d.insert(name, val);
        }
    }

    fn build_path_d(segs: &[PathSeg]) -> (String, [f64; 4]) {
        let mut d = String::with_capacity(segs.len() * 18);
        let (mut x0, mut y0, mut x1, mut y1) =
            (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut bump = |x: f64, sy: f64| {
            x0 = x0.min(x);
            y0 = y0.min(sy);
            x1 = x1.max(x);
            y1 = y1.max(sy);
        };
        for s in segs {
            match *s {
                PathSeg::Move(x, y) => {
                    bump(x, -y);
                    let _ = write!(d, "M{:.3} {:.3} ", x, -y);
                }
                PathSeg::Line(x, y) => {
                    bump(x, -y);
                    let _ = write!(d, "L{:.3} {:.3} ", x, -y);
                }
                PathSeg::Cubic(ax, ay, bx, by, cx, cy) => {
                    bump(ax, -ay);
                    bump(bx, -by);
                    bump(cx, -cy);
                    let _ = write!(
                        d,
                        "C{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} ",
                        ax, -ay, bx, -by, cx, -cy
                    );
                }
                PathSeg::Close => {
                    d.push_str("Z ");
                }
            }
        }
        (d, [x0, y0, x1, y1])
    }

    fn emit_path(&mut self, do_fill: bool, eo_fill: bool, do_stroke: bool) {
        if self.compound_depth > 0 {
            self.compound_path.append(&mut self.path);
            self.cur_pt = None;
            self.subpath_start = None;
            return;
        }
        if self.path.is_empty() {
            return;
        }
        let (d, _) = Self::build_path_d(&self.path);
        self.path.clear();
        self.cur_pt = None;
        self.subpath_start = None;
        if d.is_empty() {
            return;
        }
        self.emit_svg_path_str(&d, do_fill, eo_fill, do_stroke);
    }

    fn emit_svg_path_str(&mut self, d: &str, do_fill: bool, eo_fill: bool, do_stroke: bool) {
        let fill_attr = if do_fill {
            rgb_hex(self.gs.fill_rgb)
        } else {
            "none".into()
        };
        let fill_rule = if do_fill && eo_fill {
            " fill-rule=\"evenodd\""
        } else {
            ""
        };
        let clip_attr = self
            .gs
            .clip_id
            .map(|id| format!(" clip-path=\"url(#c{id})\""))
            .unwrap_or_default();

        if do_stroke {
            let sw = (self.gs.line_width * self.gs.ctm.avg_scale()).max(0.25);
            let cap = match self.gs.line_cap {
                1 => "round",
                2 => "square",
                _ => "butt",
            };
            let join = match self.gs.line_join {
                1 => "round",
                2 => "bevel",
                _ => "miter",
            };
            let mut dash = String::new();
            if !self.gs.dash_array.is_empty() {
                let sc = self.gs.ctm.avg_scale();
                let parts: Vec<String> = self
                    .gs
                    .dash_array
                    .iter()
                    .map(|v| format!("{:.2}", (*v * sc).max(0.1)))
                    .collect();
                let _ = write!(
                    dash,
                    " stroke-dasharray=\"{}\" stroke-dashoffset=\"{:.2}\"",
                    parts.join(","),
                    self.gs.dash_offset * sc
                );
            }
            let _ = writeln!(
                self.body_svg,
                "<path d=\"{d}\" fill=\"{fill_attr}\"{fill_rule} stroke=\"{}\" stroke-width=\"{sw:.3}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\" stroke-miterlimit=\"{:.2}\"{dash}{clip_attr}/>",
                rgb_hex(self.gs.stroke_rgb),
                self.gs.miter_limit.clamp(1.0, 40.0),
            );
        } else {
            let _ = writeln!(
                self.body_svg,
                "<path d=\"{d}\" fill=\"{fill_attr}\"{fill_rule} stroke=\"none\"{clip_attr}/>"
            );
        }
        self.draw_ops += 1;
    }

    fn emit_clip(&mut self, eo: bool, clear_path: bool) {
        if self.path.is_empty() {
            return;
        }
        let (d, bb) = Self::build_path_d(&self.path);
        if clear_path {
            self.path.clear();
            self.cur_pt = None;
            self.subpath_start = None;
        }
        if d.is_empty() {
            return;
        }
        self.clip_counter += 1;
        let id = self.clip_counter;
        let rule = if eo { " clip-rule=\"evenodd\"" } else { "" };
        // Flatten clip paths when child clip is contained inside parent (or skip redundant outer artboard clips)
        // so `resvg` NEVER allocates 25+ stacked 2560x2560 masks (cuts RAM from 400 MB -> ~35 MB & speeds zoom 6x!).
        let use_parent = match self.gs.clip_bbox_svg {
            Some(pb) if bb[0].is_finite() => {
                let contained = bb[0] >= pb[0] - 1.0
                    && bb[1] >= pb[1] - 1.0
                    && bb[2] <= pb[2] + 1.0
                    && bb[3] <= pb[3] + 1.0;
                !contained
            }
            _ => false,
        };
        let parent = if use_parent {
            self.gs
                .clip_id
                .map(|p| format!(" clip-path=\"url(#c{p})\""))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let _ = writeln!(
            self.defs_svg,
            "<clipPath id=\"c{id}\"{parent}><path d=\"{d}\"{rule}/></clipPath>"
        );
        self.gs.clip_id = Some(id);
        if bb[0].is_finite() && bb[2] > bb[0] && bb[3] > bb[1] {
            self.gs.clip_bbox_svg = Some(bb);
        }
    }

    fn emit_shfill(&mut self, dict: &HashMap<String, PsVal>) {
        let stype = dict.get("ShadingType").and_then(|v| v.as_f64()).unwrap_or(0.0) as i32;
        let Some(PsVal::Array(coords_val)) = dict.get("Coords") else {
            return;
        };
        let coords: Vec<f64> = coords_val.iter().filter_map(|v| v.as_f64()).collect();
        let Some(PsVal::Dict(func)) = dict.get("Function") else {
            return;
        };

        let mut stops_svg = String::new();
        const STEPS: usize = 12;
        for i in 0..=STEPS {
            let t = i as f64 / STEPS as f64;
            if let Some(col) = eval_ps_function(func, t) {
                let hex = rgb_hex(color_vec_to_rgb(&col));
                let _ = write!(
                    stops_svg,
                    "<stop offset=\"{:.1}%\" stop-color=\"{hex}\"/>",
                    t * 100.0
                );
            }
        }
        if stops_svg.is_empty() {
            return;
        }

        self.grad_counter += 1;
        let gid = self.grad_counter;
        let m = self.gs.ctm;
        // Convert PostScript CTM to SVG Y-down matrix: `(x', -y') = (a*x + c*y + e, -(b*x + d*y + f))`
        let mat_attr = format!(
            "matrix({:.5} {:.5} {:.5} {:.5} {:.3} {:.3})",
            m.a, -m.b, m.c, -m.d, m.e, -m.f
        );

        match stype {
            2 if coords.len() >= 4 => {
                let _ = writeln!(
                    self.defs_svg,
                    "<linearGradient id=\"g{gid}\" gradientUnits=\"userSpaceOnUse\" x1=\"{:.3}\" y1=\"{:.3}\" x2=\"{:.3}\" y2=\"{:.3}\" gradientTransform=\"{mat_attr}\">{stops_svg}</linearGradient>",
                    coords[0], coords[1], coords[2], coords[3]
                );
            }
            3 if coords.len() >= 6 => {
                let _ = writeln!(
                    self.defs_svg,
                    "<radialGradient id=\"g{gid}\" gradientUnits=\"userSpaceOnUse\" fx=\"{:.3}\" fy=\"{:.3}\" cx=\"{:.3}\" cy=\"{:.3}\" r=\"{:.3}\" gradientTransform=\"{mat_attr}\">{stops_svg}</radialGradient>",
                    coords[0],
                    coords[1],
                    coords[3],
                    coords[4],
                    coords[5].abs().max(0.001)
                );
            }
            _ => return,
        }

        // Fill the clipped area (or large bounding rect clipped by active clipPath!)
        let [rx0, ry0, rx1, ry1] = self.gs.clip_bbox_svg.unwrap_or([-10000.0, -10000.0, 10000.0, 10000.0]);
        let clip_attr = self
            .gs
            .clip_id
            .map(|id| format!(" clip-path=\"url(#c{id})\""))
            .unwrap_or_default();
        let _ = writeln!(
            self.body_svg,
            "<rect x=\"{rx0:.2}\" y=\"{ry0:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"url(#g{gid})\"{clip_attr}/>",
            (rx1 - rx0).max(1.0),
            (ry1 - ry0).max(1.0),
        );
        self.draw_ops += 1;
    }

    fn emit_agm_inline_image(&mut self, raw_a85_decoded: Vec<u8>) {
        // Pop the Adobe_AGM_Image dictionary (`<< /W .. /H .. /DS [..] >>`) left on stack!
        let mut img_dict = None;
        for _ in 0..4 {
            match self.stack.pop() {
                Some(PsVal::Dict(d)) => {
                    img_dict = Some(d);
                    break;
                }
                None => break,
                _ => {}
            }
        }
        let Some(dict) = img_dict else { return };
        let w = dict.get("W").and_then(|v| v.as_f64()).unwrap_or(0.0) as u32;
        let h = dict.get("H").and_then(|v| v.as_f64()).unwrap_or(0.0) as u32;
        if w == 0 || h == 0 || w > 8192 || h > 8192 {
            return;
        }
        let ds_count = match dict.get("DS") {
            Some(PsVal::Array(a)) => a.len().clamp(1, 4),
            _ => 3,
        };
        let mut bytes = raw_a85_decoded;
        if self.active_img_filters.iter().any(|f| f == "RunLengthDecode") {
            bytes = decode_rle_bytes(&bytes);
        } else if self.active_img_filters.iter().any(|f| f == "FlateDecode") {
            let mut dec = ZlibDecoder::new(bytes.as_slice());
            let mut out = Vec::new();
            if dec.by_ref().take(32 * 1024 * 1024).read_to_end(&mut out).is_ok() {
                bytes = out;
            }
        }
        self.active_img_filters.clear();

        // Convert planar or interleaved CMYK / RGB / Gray to RGBA8 PNG
        let row_plane = w as usize;
        let need_planar = row_plane * ds_count * h as usize;
        if bytes.len() < need_planar {
            return;
        }
        let mut rgba = vec![255u8; w as usize * h as usize * 4];
        for y in 0..h as usize {
            let row_base = y * row_plane * ds_count;
            for x in 0..w as usize {
                let rgb = match ds_count {
                    4 => {
                        let c = bytes[row_base + x] as f64 / 255.0;
                        let m = bytes[row_base + row_plane + x] as f64 / 255.0;
                        let yy = bytes[row_base + row_plane * 2 + x] as f64 / 255.0;
                        let k = bytes[row_base + row_plane * 3 + x] as f64 / 255.0;
                        cmyk_to_rgb(c, m, yy, k)
                    }
                    3 => [
                        bytes[row_base + x],
                        bytes[row_base + row_plane + x],
                        bytes[row_base + row_plane * 2 + x],
                    ],
                    _ => {
                        let g = bytes[row_base + x];
                        [g, g, g]
                    }
                };
                let dst = (y * w as usize + x) * 4;
                rgba[dst] = rgb[0];
                rgba[dst + 1] = rgb[1];
                rgba[dst + 2] = rgb[2];
                rgba[dst + 3] = 255;
            }
        }
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        use image::ImageEncoder;
        let mut png_bytes = Vec::with_capacity(w as usize * h as usize);
        let enc = PngEncoder::new_with_quality(&mut png_bytes, CompressionType::Fast, FilterType::NoFilter);
        if enc
            .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
            .is_err()
        {
            return;
        }
        let b64 = base64_encode(&png_bytes);
        // PostScript unit-square image `[0..1, 0..1]` mapped by CTM into SVG Y-down space!
        let p0 = self.gs.ctm.transform_pt(0.0, 0.0);
        let p1 = self.gs.ctm.transform_pt(1.0, 1.0);
        let sx = p0.0.min(p1.0);
        let sy = (-p0.1).min(-p1.1);
        let sw = (p1.0 - p0.0).abs().max(1.0);
        let sh = (p1.1 - p0.1).abs().max(1.0);
        let clip_attr = self
            .gs
            .clip_id
            .map(|id| format!(" clip-path=\"url(#c{id})\""))
            .unwrap_or_default();
        let _ = writeln!(
            self.body_svg,
            "<image x=\"{sx:.3}\" y=\"{sy:.3}\" width=\"{sw:.3}\" height=\"{sh:.3}\" preserveAspectRatio=\"none\" href=\"data:image/png;base64,{b64}\"{clip_attr}/>"
        );
        self.draw_ops += 1;
    }

    fn add_arc(&mut self, cx: f64, cy: f64, r: f64, a1_deg: f64, a2_deg: f64, ccw: bool) {
        let mut start = a1_deg.to_radians();
        let mut end = a2_deg.to_radians();
        if ccw {
            while end < start {
                end += std::f64::consts::TAU;
            }
        } else {
            while end > start {
                end -= std::f64::consts::TAU;
            }
        }
        let total = end - start;
        let segs = ((total.abs() / std::f64::consts::FRAC_PI_2).ceil() as usize).clamp(1, 32);
        let step = total / segs as f64;
        let sx = cx + r * start.cos();
        let sy = cy + r * start.sin();
        let (tx, ty) = self.gs.ctm.transform_pt(sx, sy);
        self.note_pt(tx, ty);
        if self.cur_pt.is_none() {
            self.path.push(PathSeg::Move(tx, ty));
            self.subpath_start = Some((tx, ty));
        } else {
            self.path.push(PathSeg::Line(tx, ty));
        }
        for _ in 0..segs {
            let next = start + step;
            let k = (4.0 / 3.0) * (step / 4.0).tan();
            let (c1, s1) = (start.cos(), start.sin());
            let (c2, s2) = (next.cos(), next.sin());
            let p1 = (cx + r * (c1 - k * s1), cy + r * (s1 + k * c1));
            let p2 = (cx + r * (c2 + k * s2), cy + r * (s2 - k * c2));
            let p3 = (cx + r * c2, cy + r * s2);
            let t1 = self.gs.ctm.transform_pt(p1.0, p1.1);
            let t2 = self.gs.ctm.transform_pt(p2.0, p2.1);
            let t3 = self.gs.ctm.transform_pt(p3.0, p3.1);
            self.note_pt(t1.0, t1.1);
            self.note_pt(t2.0, t2.1);
            self.note_pt(t3.0, t3.1);
            self.path.push(PathSeg::Cubic(t1.0, t1.1, t2.0, t2.1, t3.0, t3.1));
            self.cur_pt = Some(t3);
            start = next;
        }
    }

    fn emit_text(&mut self, text_bytes: &[u8]) {
        let Some((px, py)) = self.cur_pt else {
            return;
        };
        let raw = String::from_utf8_lossy(text_bytes);
        let text = raw.trim_end_matches('\0');
        if text.is_empty() {
            return;
        }
        let fsize = (self.gs.font_size * self.gs.ctm.avg_scale()).clamp(2.0, 600.0);
        let mut esc = String::with_capacity(text.len());
        for ch in text.chars() {
            match ch {
                '&' => esc.push_str("&amp;"),
                '<' => esc.push_str("&lt;"),
                '>' => esc.push_str("&gt;"),
                '"' => esc.push_str("&quot;"),
                c if c.is_control() => {}
                c => esc.push(c),
            }
        }
        if esc.is_empty() {
            return;
        }
        let clip_attr = self
            .gs
            .clip_id
            .map(|id| format!(" clip-path=\"url(#c{id})\""))
            .unwrap_or_default();
        self.note_pt(px, py);
        self.note_pt(px + fsize * text.chars().count() as f64 * 0.55, py + fsize);
        let _ = writeln!(
            self.body_svg,
            "<text x=\"{px:.3}\" y=\"{:.3}\" font-family=\"sans-serif\" font-size=\"{fsize:.2}\" fill=\"{}\"{clip_attr}>{esc}</text>",
            -py,
            rgb_hex(self.gs.fill_rgb),
        );
        self.cur_pt = Some((px + fsize * text.chars().count() as f64 * 0.52, py));
        self.draw_ops += 1;
    }

    fn exec_tokens(&mut self, tokens: &[PsVal], depth: usize) {
        if depth > 32 {
            return;
        }
        for tok in tokens {
            if self.steps >= self.max_steps || self.exit_loop {
                break;
            }
            self.steps += 1;
            match tok {
                PsVal::ExecName(name) => self.exec_op(name, depth),
                PsVal::InlineImg(bytes) => self.emit_agm_inline_image(bytes.clone()),
                other => self.stack.push(other.clone()),
            }
        }
    }

    fn exec_val(&mut self, val: PsVal, depth: usize) {
        match val {
            PsVal::Proc(body) => self.exec_tokens(&body, depth + 1),
            PsVal::ExecName(n) => self.exec_op(&n, depth + 1),
            PsVal::InlineImg(bytes) => self.emit_agm_inline_image(bytes),
            other => self.stack.push(other),
        }
    }

    fn exec_op(&mut self, name: &str, depth: usize) {
        if !matches!(
            name,
            "def" | "bind" | "pop" | "dup" | "exch" | "if" | "ifelse" | "for" | "repeat"
                | "begin" | "end" | "[" | "]" | "<<" | ">>" | "gsave" | "grestore"
                | "pgsv" | "pgrs" | "mo" | "li" | "cv" | "cp" | "np" | "clp" | "eoclp"
                | "ct" | "cmyk" | "rgb" | "gry" | "f" | "eof" | "s" | "shfill"
                | "level3" | "add_res" | "get_res" | "clonedict"
        ) {
            if let Some(val) = self.lookup(name) {
                match val {
                    PsVal::Proc(body) => {
                        self.exec_tokens(&body, depth + 1);
                        return;
                    }
                    other => {
                        self.stack.push(other);
                        return;
                    }
                }
            }
        }

        match name {
            // --- Adobe AGM Core Helpers ---
            "level3" => self.stack.push(PsVal::Bool(true)),
            "level2" => self.stack.push(PsVal::Bool(true)),
            "add_res" => {
                // Adobe AGM: key val category add_res
                if let (Some(cat), Some(val), Some(key)) = (self.pop(), self.pop(), self.pop()) {
                    let cs = cat.as_name().unwrap_or("").to_string();
                    let ks = key.as_name().unwrap_or("").to_string();
                    self.resources.insert((cs, ks), val);
                }
            }
            "get_res" => {
                if let (Some(cat), Some(key)) = (self.pop(), self.pop()) {
                    let cs = cat.as_name().unwrap_or("").to_string();
                    let ks = key.as_name().unwrap_or("").to_string();
                    let v = self.resources.get(&(cs, ks)).cloned().unwrap_or(PsVal::Null);
                    self.stack.push(v);
                }
            }
            "clonedict" | "snap_to_device" | "cvx" | "cf" | "setcolorspace" | "ddf" => {
                if name == "setcolorspace" {
                    let _ = self.pop();
                } else if name == "ddf" {
                    let _ = self.pop();
                    let _ = self.pop();
                }
            }
            "fl" | "filter" => {
                if let Some(fname) = self.pop() {
                    if let Some(nm) = fname.as_name() {
                        if matches!(nm, "RunLengthDecode" | "FlateDecode" | "ASCII85Decode") {
                            self.active_img_filters.push(nm.to_string());
                        }
                    }
                }
            }
            "op" | "sop" | "sad" => {
                let _ = self.pop();
            }
            "shfill" => {
                if let Some(PsVal::Dict(d)) = self.pop() {
                    self.emit_shfill(&d);
                }
            }

            // --- Stack & Array / Dict ---
            "pop" => {
                self.stack.pop();
            }
            "dup" => {
                if let Some(v) = self.stack.last().cloned() {
                    self.stack.push(v);
                }
            }
            "exch" => {
                let n = self.stack.len();
                if n >= 2 {
                    self.stack.swap(n - 1, n - 2);
                }
            }
            "index" => {
                if let Some(i) = self.pop_f64() {
                    let idx = i.max(0.0) as usize;
                    if idx < self.stack.len() {
                        let v = self.stack[self.stack.len() - 1 - idx].clone();
                        self.stack.push(v);
                    }
                }
            }
            "roll" => {
                if let (Some(j), Some(n)) = (self.pop_f64(), self.pop_f64()) {
                    let n = n.max(0.0) as usize;
                    if n > 0 && n <= self.stack.len() {
                        let start = self.stack.len() - n;
                        let shift = ((j as isize).rem_euclid(n as isize)) as usize;
                        self.stack[start..].rotate_right(shift);
                    }
                }
            }
            "copy" => {
                if let Some(v) = self.pop() {
                    if let Some(n) = v.as_f64() {
                        let n = n.max(0.0) as usize;
                        if n <= self.stack.len() {
                            let start = self.stack.len() - n;
                            let slice = self.stack[start..].to_vec();
                            self.stack.extend(slice);
                        }
                    }
                }
            }
            "clear" => self.stack.clear(),
            "count" => self.stack.push(PsVal::Num(self.stack.len() as f64)),
            "[" | "mark" | "<<" => self.stack.push(PsVal::Mark),
            "]" => {
                let mut arr = Vec::new();
                while let Some(v) = self.stack.pop() {
                    if matches!(v, PsVal::Mark) {
                        break;
                    }
                    arr.push(v);
                }
                arr.reverse();
                self.stack.push(PsVal::Array(arr));
            }
            ">>" => {
                let mut pairs = Vec::new();
                while let Some(v) = self.stack.pop() {
                    if matches!(v, PsVal::Mark) {
                        break;
                    }
                    pairs.push(v);
                }
                pairs.reverse();
                let mut map = HashMap::new();
                for chunk in pairs.chunks_exact(2) {
                    if let Some(k) = chunk[0].as_name() {
                        map.insert(k.to_string(), chunk[1].clone());
                    }
                }
                self.stack.push(PsVal::Dict(map));
            }
            "cleartomark" => {
                while let Some(v) = self.stack.pop() {
                    if matches!(v, PsVal::Mark) {
                        break;
                    }
                }
            }
            "counttomark" => {
                let mut cnt = 0usize;
                for v in self.stack.iter().rev() {
                    if matches!(v, PsVal::Mark) {
                        break;
                    }
                    cnt += 1;
                }
                self.stack.push(PsVal::Num(cnt as f64));
            }
            "dict" => {
                let _ = self.pop();
                self.stack.push(PsVal::Dict(HashMap::new()));
            }
            "begin" => {
                if let Some(PsVal::Dict(d)) = self.pop() {
                    if self.dicts.len() < 32 {
                        self.dicts.push(d);
                    }
                } else if self.dicts.len() < 32 {
                    self.dicts.push(HashMap::new());
                }
            }
            "end" => {
                if self.dicts.len() > 1 {
                    self.dicts.pop();
                }
            }
            "def" => {
                if let (Some(val), Some(key)) = (self.pop(), self.pop()) {
                    if let Some(k) = key.as_name() {
                        self.define(k.to_string(), val);
                    }
                }
            }
            "bind" => {}
            "load" => {
                if let Some(k) = self.pop() {
                    if let Some(nm) = k.as_name() {
                        let found = self
                            .lookup(nm)
                            .unwrap_or_else(|| PsVal::ExecName(nm.to_string()));
                        self.stack.push(found);
                    }
                }
            }
            "exec" => {
                if let Some(v) = self.pop() {
                    self.exec_val(v, depth + 1);
                }
            }
            "if" => {
                if let (Some(proc_v), Some(cond)) = (self.pop(), self.pop()) {
                    if cond.as_bool().unwrap_or(false) {
                        self.exec_val(proc_v, depth + 1);
                    }
                }
            }
            "ifelse" => {
                if let (Some(f_proc), Some(t_proc), Some(cond)) =
                    (self.pop(), self.pop(), self.pop())
                {
                    if cond.as_bool().unwrap_or(false) {
                        self.exec_val(t_proc, depth + 1);
                    } else {
                        self.exec_val(f_proc, depth + 1);
                    }
                }
            }
            "repeat" => {
                if let (Some(proc_v), Some(cnt)) = (self.pop(), self.pop_f64()) {
                    let n = (cnt.max(0.0) as usize).min(20_000);
                    for _ in 0..n {
                        if self.steps >= self.max_steps || self.exit_loop {
                            break;
                        }
                        self.exec_val(proc_v.clone(), depth + 1);
                    }
                    self.exit_loop = false;
                }
            }
            "for" => {
                if let (Some(proc_v), Some(limit), Some(inc), Some(init)) =
                    (self.pop(), self.pop_f64(), self.pop_f64(), self.pop_f64())
                {
                    if inc != 0.0 {
                        let mut cur = init;
                        let mut iters = 0usize;
                        while iters < 20_000 && self.steps < self.max_steps && !self.exit_loop {
                            if (inc > 0.0 && cur > limit + 1e-9)
                                || (inc < 0.0 && cur < limit - 1e-9)
                            {
                                break;
                            }
                            self.stack.push(PsVal::Num(cur));
                            self.exec_val(proc_v.clone(), depth + 1);
                            cur += inc;
                            iters += 1;
                        }
                        self.exit_loop = false;
                    }
                }
            }
            "exit" => self.exit_loop = true,

            // --- Math & Logic ---
            "add" => {
                if let (Some(b), Some(a)) = (self.pop_f64(), self.pop_f64()) {
                    self.stack.push(PsVal::Num(a + b));
                }
            }
            "sub" => {
                if let (Some(b), Some(a)) = (self.pop_f64(), self.pop_f64()) {
                    self.stack.push(PsVal::Num(a - b));
                }
            }
            "mul" => {
                if let (Some(b), Some(a)) = (self.pop_f64(), self.pop_f64()) {
                    self.stack.push(PsVal::Num(a * b));
                }
            }
            "div" => {
                if let (Some(b), Some(a)) = (self.pop_f64(), self.pop_f64()) {
                    self.stack.push(PsVal::Num(if b.abs() > 1e-12 { a / b } else { 0.0 }));
                }
            }
            "neg" => {
                if let Some(a) = self.pop_f64() {
                    self.stack.push(PsVal::Num(-a));
                }
            }
            "abs" => {
                if let Some(a) = self.pop_f64() {
                    self.stack.push(PsVal::Num(a.abs()));
                }
            }
            "sqrt" => {
                if let Some(a) = self.pop_f64() {
                    self.stack.push(PsVal::Num(a.max(0.0).sqrt()));
                }
            }
            "sin" => {
                if let Some(a) = self.pop_f64() {
                    self.stack.push(PsVal::Num(a.to_radians().sin()));
                }
            }
            "cos" => {
                if let Some(a) = self.pop_f64() {
                    self.stack.push(PsVal::Num(a.to_radians().cos()));
                }
            }
            "and" => {
                if let (Some(b), Some(a)) = (self.pop(), self.pop()) {
                    self.stack.push(PsVal::Bool(
                        a.as_bool().unwrap_or(false) && b.as_bool().unwrap_or(false),
                    ));
                }
            }
            "or" => {
                if let (Some(b), Some(a)) = (self.pop(), self.pop()) {
                    self.stack.push(PsVal::Bool(
                        a.as_bool().unwrap_or(false) || b.as_bool().unwrap_or(false),
                    ));
                }
            }
            "not" => {
                if let Some(a) = self.pop() {
                    self.stack.push(PsVal::Bool(!a.as_bool().unwrap_or(false)));
                }
            }

            // --- Graphics State & CTM ---
            "gsave" | "q" | "pgsv" => {
                if self.gstack.len() < 64 {
                    self.gstack.push(self.gs.clone());
                }
            }
            "grestore" | "Q" | "pgrs" => {
                if let Some(prev) = self.gstack.pop() {
                    self.gs = prev;
                }
            }
            "translate" => {
                if let (Some(ty), Some(tx)) = (self.pop_f64(), self.pop_f64()) {
                    let m = Mat2D { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: tx, f: ty };
                    self.gs.ctm = self.gs.ctm.pre_mul(m);
                }
            }
            "scale" => {
                if let (Some(sy), Some(sx)) = (self.pop_f64(), self.pop_f64()) {
                    let m = Mat2D { a: sx, b: 0.0, c: 0.0, d: sy, e: 0.0, f: 0.0 };
                    self.gs.ctm = self.gs.ctm.pre_mul(m);
                }
            }
            "rotate" => {
                if let Some(deg) = self.pop_f64() {
                    let r = deg.to_radians();
                    let (s, c) = (r.sin(), r.cos());
                    let m = Mat2D { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 };
                    self.gs.ctm = self.gs.ctm.pre_mul(m);
                }
            }
            "concat" | "ct" => {
                if let Some(PsVal::Array(arr)) = self.pop() {
                    if arr.len() >= 6 {
                        let m = Mat2D {
                            a: arr[0].as_f64().unwrap_or(1.0),
                            b: arr[1].as_f64().unwrap_or(0.0),
                            c: arr[2].as_f64().unwrap_or(0.0),
                            d: arr[3].as_f64().unwrap_or(1.0),
                            e: arr[4].as_f64().unwrap_or(0.0),
                            f: arr[5].as_f64().unwrap_or(0.0),
                        };
                        self.gs.ctm = self.gs.ctm.pre_mul(m);
                    }
                }
            }
            "cm" => {
                if let (Some(f), Some(e), Some(d), Some(c), Some(b), Some(a)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    let m = Mat2D { a, b, c, d, e, f };
                    self.gs.ctm = self.gs.ctm.pre_mul(m);
                }
            }

            // --- Color Operators (PostScript + Adobe AGM + Illustrator) ---
            "setgray" | "gry" => {
                if let Some(g) = self.pop_f64() {
                    let v = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                    self.gs.fill_rgb = [v, v, v];
                    self.gs.stroke_rgb = [v, v, v];
                }
            }
            "g" => {
                if let Some(g) = self.pop_f64() {
                    let v = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                    self.gs.fill_rgb = [v, v, v];
                }
            }
            "G" => {
                if let Some(g) = self.pop_f64() {
                    let v = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                    self.gs.stroke_rgb = [v, v, v];
                }
            }
            "setrgbcolor" | "rgb" => {
                if let (Some(b), Some(g), Some(r)) =
                    (self.pop_f64(), self.pop_f64(), self.pop_f64())
                {
                    let c = [
                        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
                    ];
                    self.gs.fill_rgb = c;
                    self.gs.stroke_rgb = c;
                }
            }
            "rg" | "xa" => {
                if let (Some(b), Some(g), Some(r)) =
                    (self.pop_f64(), self.pop_f64(), self.pop_f64())
                {
                    self.gs.fill_rgb = [
                        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
                    ];
                }
            }
            "RG" | "XA" => {
                if let (Some(b), Some(g), Some(r)) =
                    (self.pop_f64(), self.pop_f64(), self.pop_f64())
                {
                    self.gs.stroke_rgb = [
                        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
                        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
                    ];
                }
            }
            "setcmykcolor" | "cmyk" => {
                if let (Some(k), Some(y), Some(m), Some(c)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    let rgb = cmyk_to_rgb(c, m, y, k);
                    self.gs.fill_rgb = rgb;
                    self.gs.stroke_rgb = rgb;
                }
            }
            "k" => {
                if let (Some(k), Some(y), Some(m), Some(c)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    self.gs.fill_rgb = cmyk_to_rgb(c, m, y, k);
                }
            }
            "K" => {
                if let (Some(k), Some(y), Some(m), Some(c)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    self.gs.stroke_rgb = cmyk_to_rgb(c, m, y, k);
                }
            }
            "sethsbcolor" => {
                if let (Some(v), Some(s), Some(h)) =
                    (self.pop_f64(), self.pop_f64(), self.pop_f64())
                {
                    let rgb = hsb_to_rgb(h, s, v);
                    self.gs.fill_rgb = rgb;
                    self.gs.stroke_rgb = rgb;
                }
            }

            // --- Stroke Attributes ---
            "setlinewidth" | "w" | "lw" => {
                if let Some(w) = self.pop_f64() {
                    self.gs.line_width = w.max(0.0);
                }
            }
            "setlinecap" | "J" | "lc" => {
                if let Some(c) = self.pop_f64() {
                    self.gs.line_cap = (c as u8).min(2);
                }
            }
            "setlinejoin" | "j" | "lj" => {
                if let Some(j) = self.pop_f64() {
                    self.gs.line_join = (j as u8).min(2);
                }
            }
            "setmiterlimit" | "M" | "ml" => {
                if let Some(m) = self.pop_f64() {
                    self.gs.miter_limit = m.max(1.0);
                }
            }
            "setdash" | "d" | "dsh" => {
                let offset = self.pop_f64().unwrap_or(0.0);
                if let Some(PsVal::Array(arr)) = self.pop() {
                    self.gs.dash_array = arr.iter().filter_map(|v| v.as_f64()).collect();
                    self.gs.dash_offset = offset;
                }
            }

            // --- Path Construction ---
            "newpath" | "np" | "n" | "N" => {
                self.path.clear();
                self.cur_pt = None;
                self.subpath_start = None;
            }
            "moveto" | "mo" | "m" => {
                if let (Some(y), Some(x)) = (self.pop_f64(), self.pop_f64()) {
                    let (tx, ty) = self.gs.ctm.transform_pt(x, y);
                    self.note_pt(tx, ty);
                    self.path.push(PathSeg::Move(tx, ty));
                    self.cur_pt = Some((tx, ty));
                    self.subpath_start = Some((tx, ty));
                }
            }
            "rmoveto" | "rmo" => {
                if let (Some(dy), Some(dx)) = (self.pop_f64(), self.pop_f64()) {
                    let (cx, cy) = self.cur_pt.unwrap_or((0.0, 0.0));
                    let (tdx, tdy) = self.gs.ctm.transform_vec(dx, dy);
                    let (tx, ty) = (cx + tdx, cy + tdy);
                    self.note_pt(tx, ty);
                    self.path.push(PathSeg::Move(tx, ty));
                    self.cur_pt = Some((tx, ty));
                    self.subpath_start = Some((tx, ty));
                }
            }
            "lineto" | "li" | "l" | "L" => {
                if let (Some(y), Some(x)) = (self.pop_f64(), self.pop_f64()) {
                    let (tx, ty) = self.gs.ctm.transform_pt(x, y);
                    self.note_pt(tx, ty);
                    if self.cur_pt.is_none() {
                        self.path.push(PathSeg::Move(tx, ty));
                        self.subpath_start = Some((tx, ty));
                    } else {
                        self.path.push(PathSeg::Line(tx, ty));
                    }
                    self.cur_pt = Some((tx, ty));
                }
            }
            "rlineto" | "rli" => {
                if let (Some(dy), Some(dx)) = (self.pop_f64(), self.pop_f64()) {
                    let (cx, cy) = self.cur_pt.unwrap_or((0.0, 0.0));
                    let (tdx, tdy) = self.gs.ctm.transform_vec(dx, dy);
                    let (tx, ty) = (cx + tdx, cy + tdy);
                    self.note_pt(tx, ty);
                    self.path.push(PathSeg::Line(tx, ty));
                    self.cur_pt = Some((tx, ty));
                }
            }
            "curveto" | "cv" | "c" | "C" => {
                if let (Some(y3), Some(x3), Some(y2), Some(x2), Some(y1), Some(x1)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    let t1 = self.gs.ctm.transform_pt(x1, y1);
                    let t2 = self.gs.ctm.transform_pt(x2, y2);
                    let t3 = self.gs.ctm.transform_pt(x3, y3);
                    self.note_pt(t1.0, t1.1);
                    self.note_pt(t2.0, t2.1);
                    self.note_pt(t3.0, t3.1);
                    self.path.push(PathSeg::Cubic(t1.0, t1.1, t2.0, t2.1, t3.0, t3.1));
                    self.cur_pt = Some(t3);
                }
            }
            "rcurveto" => {
                if let (Some(dy3), Some(dx3), Some(dy2), Some(dx2), Some(dy1), Some(dx1)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    let (cx, cy) = self.cur_pt.unwrap_or((0.0, 0.0));
                    let d1 = self.gs.ctm.transform_vec(dx1, dy1);
                    let d2 = self.gs.ctm.transform_vec(dx2, dy2);
                    let d3 = self.gs.ctm.transform_vec(dx3, dy3);
                    let t1 = (cx + d1.0, cy + d1.1);
                    let t2 = (cx + d2.0, cy + d2.1);
                    let t3 = (cx + d3.0, cy + d3.1);
                    self.note_pt(t1.0, t1.1);
                    self.note_pt(t2.0, t2.1);
                    self.note_pt(t3.0, t3.1);
                    self.path.push(PathSeg::Cubic(t1.0, t1.1, t2.0, t2.1, t3.0, t3.1));
                    self.cur_pt = Some(t3);
                }
            }
            "v" | "V" => {
                if let (Some(y3), Some(x3), Some(y2), Some(x2)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    let t1 = self.cur_pt.unwrap_or((0.0, 0.0));
                    let t2 = self.gs.ctm.transform_pt(x2, y2);
                    let t3 = self.gs.ctm.transform_pt(x3, y3);
                    self.note_pt(t2.0, t2.1);
                    self.note_pt(t3.0, t3.1);
                    self.path.push(PathSeg::Cubic(t1.0, t1.1, t2.0, t2.1, t3.0, t3.1));
                    self.cur_pt = Some(t3);
                }
            }
            "y" | "Y" => {
                if let (Some(y3), Some(x3), Some(y1), Some(x1)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    let t1 = self.gs.ctm.transform_pt(x1, y1);
                    let t3 = self.gs.ctm.transform_pt(x3, y3);
                    self.note_pt(t1.0, t1.1);
                    self.note_pt(t3.0, t3.1);
                    self.path.push(PathSeg::Cubic(t1.0, t1.1, t3.0, t3.1, t3.0, t3.1));
                    self.cur_pt = Some(t3);
                }
            }
            "arc" => {
                if let (Some(a2), Some(a1), Some(r), Some(cy), Some(cx)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    self.add_arc(cx, cy, r, a1, a2, true);
                }
            }
            "arcn" => {
                if let (Some(a2), Some(a1), Some(r), Some(cy), Some(cx)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    self.add_arc(cx, cy, r, a1, a2, false);
                }
            }
            "closepath" | "cp" | "h" => {
                self.path.push(PathSeg::Close);
                self.cur_pt = self.subpath_start;
            }
            "re" => {
                if let (Some(h), Some(w), Some(y), Some(x)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    let p0 = self.gs.ctm.transform_pt(x, y);
                    let p1 = self.gs.ctm.transform_pt(x + w, y);
                    let p2 = self.gs.ctm.transform_pt(x + w, y + h);
                    let p3 = self.gs.ctm.transform_pt(x, y + h);
                    for p in [p0, p1, p2, p3] {
                        self.note_pt(p.0, p.1);
                    }
                    self.path.push(PathSeg::Move(p0.0, p0.1));
                    self.path.push(PathSeg::Line(p1.0, p1.1));
                    self.path.push(PathSeg::Line(p2.0, p2.1));
                    self.path.push(PathSeg::Line(p3.0, p3.1));
                    self.path.push(PathSeg::Close);
                    self.cur_pt = Some(p0);
                    self.subpath_start = Some(p0);
                }
            }
            "rectfill" | "rectstroke" | "rectclip" => {
                if let (Some(h), Some(w), Some(y), Some(x)) = (
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                    self.pop_f64(),
                ) {
                    let saved = std::mem::take(&mut self.path);
                    let p0 = self.gs.ctm.transform_pt(x, y);
                    let p1 = self.gs.ctm.transform_pt(x + w, y);
                    let p2 = self.gs.ctm.transform_pt(x + w, y + h);
                    let p3 = self.gs.ctm.transform_pt(x, y + h);
                    for p in [p0, p1, p2, p3] {
                        self.note_pt(p.0, p.1);
                    }
                    self.path.push(PathSeg::Move(p0.0, p0.1));
                    self.path.push(PathSeg::Line(p1.0, p1.1));
                    self.path.push(PathSeg::Line(p2.0, p2.1));
                    self.path.push(PathSeg::Line(p3.0, p3.1));
                    self.path.push(PathSeg::Close);
                    match name {
                        "rectfill" => self.emit_path(true, false, false),
                        "rectstroke" => self.emit_path(false, false, true),
                        _ => self.emit_clip(false, true),
                    }
                    self.path = saved;
                }
            }

            // --- Painting & Clipping ---
            "fill" | "f" | "F" => {
                self.emit_path(true, false, false);
            }
            "eofill" | "eof" | "f*" => self.emit_path(true, true, false),
            "stroke" | "s" | "S" => {
                self.emit_path(false, false, true);
            }
            "b" | "B" => {
                if name == "b" {
                    self.path.push(PathSeg::Close);
                }
                self.emit_path(true, false, true);
            }
            "b*" | "B*" => {
                if name == "b*" {
                    self.path.push(PathSeg::Close);
                }
                self.emit_path(true, true, true);
            }
            "*u" => self.compound_depth += 1,
            "*U" => {
                if self.compound_depth > 0 {
                    self.compound_depth -= 1;
                    if self.compound_depth == 0 && !self.compound_path.is_empty() {
                        let (d, _) = Self::build_path_d(&self.compound_path);
                        self.compound_path.clear();
                        self.emit_svg_path_str(&d, true, true, false);
                    }
                }
            }
            // AGM `clp` / `eoclp` clips AND clears current path (`clip newpath`)!
            "clp" => self.emit_clip(false, true),
            "eoclp" => self.emit_clip(true, true),
            "clip" | "W" => self.emit_clip(false, false),
            "eoclip" | "W*" => self.emit_clip(true, false),
            "initclip" => {
                self.gs.clip_id = None;
                self.gs.clip_bbox_svg = None;
            }

            // --- Fonts & Text ---
            "findfont" => {
                if let Some(v) = self.pop() {
                    let nm = v.as_name().unwrap_or("sans-serif").to_string();
                    self.stack.push(PsVal::Name(nm));
                }
            }
            "scalefont" => {
                if let (Some(sz), Some(font)) = (self.pop_f64(), self.pop()) {
                    let nm = font.as_name().unwrap_or("sans-serif").to_string();
                    self.stack.push(PsVal::Array(vec![PsVal::Name(nm), PsVal::Num(sz)]));
                }
            }
            "setfont" => {
                if let Some(v) = self.pop() {
                    match v {
                        PsVal::Array(arr) => {
                            if let Some(nm) = arr.first().and_then(|x| x.as_name()) {
                                self.gs.font_name = nm.to_string();
                            }
                            if let Some(sz) = arr.get(1).and_then(|x| x.as_f64()) {
                                self.gs.font_size = sz.abs().max(1.0);
                            }
                        }
                        PsVal::Name(nm) => self.gs.font_name = nm,
                        _ => {}
                    }
                }
            }
            "selectfont" => {
                if let (Some(sz), Some(font)) = (self.pop_f64(), self.pop()) {
                    self.gs.font_name = font.as_name().unwrap_or("sans-serif").to_string();
                    self.gs.font_size = sz.abs().max(1.0);
                }
            }
            "show" | "Tj" => {
                if let Some(PsVal::Str(s)) = self.pop() {
                    self.emit_text(&s);
                }
            }
            "ashow" => {
                let s = self.pop();
                let _ = (self.pop(), self.pop());
                if let Some(PsVal::Str(bytes)) = s {
                    self.emit_text(&bytes);
                }
            }
            "TJ" => {
                if let Some(PsVal::Array(arr)) = self.pop() {
                    let mut combined = Vec::new();
                    for item in arr {
                        if let PsVal::Str(s) = item {
                            combined.extend_from_slice(&s);
                        }
                    }
                    self.emit_text(&combined);
                }
            }
            _ => {}
        }
    }
}

/// Convert PostScript stream to an SVG document string + bounding box `(x0, y0, x1, y1)` + draw op count.
fn postscript_to_svg(ps: &[u8]) -> Option<(String, [f32; 4], usize)> {
    let header_bbox = parse_eps_bounding_box(ps);

    // Adobe AGM Core EPS files have 180+ KB of PostScript prolog + XMP XML before `%%EndPageSetup`;
    // jump straight to `%%EndPageSetup`..`%%Trailer` when AGM prolog is present!
    let is_agm = ps[..ps.len().min(65536)]
        .windows(14)
        .any(|w| w == b"Adobe_AGM_Core");
    let exec_slice = if is_agm {
        let start = ps
            .windows(14)
            .position(|w| w == b"%%EndPageSetup")
            .map(|p| p + 14)
            .unwrap_or(0);
        let end = ps[start..]
            .windows(9)
            .position(|w| w == b"%%Trailer")
            .map(|p| start + p)
            .unwrap_or(ps.len());
        &ps[start..end]
    } else {
        ps
    };

    let mut tok = PsTokenizer::new(exec_slice);
    let mut tokens = Vec::with_capacity(8192);
    while tokens.len() < 800_000 {
        match tok.next_token(0) {
            Some(t) => {
                // Fast-skip dead Level-2 fallback blocks `level3 not { <giant fallback> } if` in Illustrator AGM EPS!
                if matches!(&t, PsVal::ExecName(s) if s == "not")
                    && matches!(tokens.last(), Some(PsVal::ExecName(s)) if s == "level3")
                {
                    let saved = tok.pos;
                    tok.skip_ws_and_comments();
                    if tok.pos < tok.src.len() && tok.src[tok.pos] == b'{' {
                        tok.pos += 1;
                        let mut depth = 1usize;
                        while tok.pos < tok.src.len() && depth > 0 {
                            match tok.src[tok.pos] {
                                b'{' => { depth += 1; tok.pos += 1; }
                                b'}' => { depth -= 1; tok.pos += 1; }
                                b'(' => { let _ = tok.read_ps_string(); }
                                b'%' => {
                                    while tok.pos < tok.src.len()
                                        && tok.src[tok.pos] != b'\r'
                                        && tok.src[tok.pos] != b'\n'
                                    {
                                        tok.pos += 1;
                                    }
                                }
                                _ => tok.pos += 1,
                            }
                        }
                        tok.skip_ws_and_comments();
                        if tok.src[tok.pos..].starts_with(b"if")
                            && tok
                                .src
                                .get(tok.pos + 2)
                                .map_or(true, |&b| is_ps_delim(b))
                        {
                            tok.pos += 2;
                            tokens.pop(); // drop `level3`
                            continue;
                        }
                    }
                    tok.pos = saved;
                }
                tokens.push(t);
            }
            None => break,
        }
    }
    let mut interp = PsInterpreter::new();
    interp.exec_tokens(&tokens, 0);
    if interp.draw_ops == 0 {
        return None;
    }

    let [bx0, by0, bx1, by1] = if let Some(bb) = header_bbox {
        bb
    } else if interp.has_bounds && interp.max_x > interp.min_x && interp.max_y > interp.min_y {
        let pad = ((interp.max_x - interp.min_x).max(interp.max_y - interp.min_y) * 0.02).max(2.0);
        [
            interp.min_x - pad,
            interp.min_y - pad,
            interp.max_x + pad,
            interp.max_y + pad,
        ]
    } else {
        return None;
    };

    let vw = (bx1 - bx0).max(1.0);
    let vh = (by1 - by0).max(1.0);
    let vx = bx0;
    let vy = -by1;

    let mut svg = String::with_capacity(interp.defs_svg.len() + interp.body_svg.len() + 512);
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{vx:.3} {vy:.3} {vw:.3} {vh:.3}\" width=\"{vw:.3}\" height=\"{vh:.3}\">"
    );
    if !interp.defs_svg.is_empty() {
        svg.push_str("<defs>\n");
        svg.push_str(&interp.defs_svg);
        svg.push_str("</defs>\n");
    }
    let _ = writeln!(
        svg,
        "<rect x=\"{vx:.3}\" y=\"{vy:.3}\" width=\"{vw:.3}\" height=\"{vh:.3}\" fill=\"#FFFFFF\"/>"
    );
    svg.push_str(&interp.body_svg);
    svg.push_str("</svg>\n");

    Some((
        svg,
        [bx0 as f32, by0 as f32, bx1 as f32, by1 as f32],
        interp.draw_ops,
    ))
}

// ---------------------------------------------------------------------------
// 3. EPSI (`%%BeginPreview: W H depth lines`) Fallback
// ---------------------------------------------------------------------------

fn decode_epsi_preview(ps: &[u8]) -> Option<FrameImage> {
    let tag = b"%%BeginPreview:";
    let pos = ps.windows(tag.len()).position(|w| w == tag)?;
    let line_end = ps[pos..]
        .iter()
        .position(|&b| b == b'\r' || b == b'\n')
        .map(|p| pos + p)?;
    let header = String::from_utf8_lossy(&ps[pos + tag.len()..line_end]);
    let nums: Vec<u32> = header
        .split_whitespace()
        .filter_map(|t| t.parse::<u32>().ok())
        .collect();
    if nums.len() < 3 {
        return None;
    }
    let (w, h, depth) = (nums[0], nums[1], nums[2]);
    if w == 0 || h == 0 || w > 4096 || h > 4096 || !matches!(depth, 1 | 2 | 4 | 8) {
        return None;
    }
    let rest = &ps[line_end..];
    let end_pos = rest
        .windows(12)
        .position(|w| w == b"%%EndPreview")
        .unwrap_or(rest.len().min(2 * 1024 * 1024));
    let raw_hex = decode_hex_bytes(&rest[..end_pos]);
    let row_bytes = ((w as usize * depth as usize) + 7) / 8;
    if raw_hex.len() < row_bytes * h as usize {
        return None;
    }
    let mut rgba = vec![255u8; w as usize * h as usize * 4];
    for y in 0..h as usize {
        let row = &raw_hex[y * row_bytes..(y + 1) * row_bytes];
        for x in 0..w as usize {
            let lum = match depth {
                1 => {
                    let bit = (row[x / 8] >> (7 - (x % 8))) & 1;
                    if bit != 0 { 0u8 } else { 255u8 }
                }
                2 => {
                    let shift = 6 - (x % 4) * 2;
                    let v = (row[x / 4] >> shift) & 3;
                    (v * 85) as u8
                }
                4 => {
                    let shift = 4 - (x % 2) * 4;
                    let v = (row[x / 2] >> shift) & 0xF;
                    (v * 17) as u8
                }
                _ => row[x],
            };
            let idx = (y * w as usize + x) * 4;
            rgba[idx] = lum;
            rgba[idx + 1] = lum;
            rgba[idx + 2] = lum;
            rgba[idx + 3] = 255;
        }
    }
    Some(FrameImage {
        width: w,
        height: h,
        full_width: w,
        full_height: h,
        pixels: PixelBuffer::Rgba8(rgba),
        color_space: ColorSpaceTag::Srgb,
        icc_profile: None,
        exif_orientation: 1,
        metrics: FrameMetrics {
            format_label: "EPS (EPSI 预览)".into(),
            backend_label: "Native EPSI Preview".into(),
            source_bits: 8,
            ..Default::default()
        },
    })
}

// ---------------------------------------------------------------------------
// 4. Public Entry Points (Load, Thumbnail & Infinite 0-Mosaic Vector ROI Zoom)
// ---------------------------------------------------------------------------

fn get_or_parse_eps_tree(
    path: Option<&Path>,
    data: &[u8],
) -> Option<(Arc<crate::vector_dec::SvgTree>, [f32; 4], usize)> {
    if let Some(p) = path {
        let (flen, mt) = file_sig(p);
        if let Ok(guard) = eps_cache().lock() {
            if let Some(hit) = guard
                .iter()
                .find(|c| c.path == p && c.file_len == flen && c.mtime_secs == mt)
            {
                return Some((Arc::clone(&hit.tree), hit.bbox_pts, hit.op_count));
            }
        }
    }

    // Deduplicate concurrent parses (main + prefetch + thumb) on the same EPS file so CPU/RAM never spikes 3x!
    let _parse_guard = EPS_PARSE_LOCK.lock().ok();
    if let Some(p) = path {
        let (flen, mt) = file_sig(p);
        if let Ok(guard) = eps_cache().lock() {
            if let Some(hit) = guard
                .iter()
                .find(|c| c.path == p && c.file_len == flen && c.mtime_secs == mt)
            {
                return Some((Arc::clone(&hit.tree), hit.bbox_pts, hit.op_count));
            }
        }
    }

    let ps = extract_ps_section(data);
    let (svg, bbox, ops) = postscript_to_svg(ps)?;
    let tree = crate::vector_dec::parse_svg(svg.as_bytes()).ok()?;

    if let Some(p) = path {
        let (flen, mt) = file_sig(p);
        if let Ok(mut guard) = eps_cache().lock() {
            guard.retain(|c| c.path != p);
            if guard.len() >= 4 {
                guard.pop_front();
            }
            guard.push_back(CachedEpsTree {
                path: p.to_path_buf(),
                file_len: flen,
                mtime_secs: mt,
                tree: Arc::clone(&tree),
                bbox_pts: bbox,
                op_count: ops,
            });
        }
    }
    Some((tree, bbox, ops))
}

/// Decode `.eps` / `.ps` via native PostScript/AGM vector engine -> `resvg` (with graceful preview fallbacks).
pub fn decode_eps_with_path(
    path: Option<&Path>,
    data: &[u8],
    max_edge: u32,
    want_thumb: bool,
) -> CodecResult<FrameImage> {
    // Filmstrip thumbnails: if already cached in `EPS_TREE_CACHE`, rasterize tiny thumb in <10ms;
    // otherwise prefer instant embedded DOS Binary TIFF/JPEG preview (<5ms) so opening a folder
    // with multiple EPS files NEVER stalls CPU cores for 5–10s!
    if want_thumb {
        if let Some(p) = path {
            if let Some(tree) = get_cached_eps_tree(p) {
                let edge = max_edge.clamp(64, 256);
                if let Ok(mut frame) = crate::vector_dec::rasterize_svg(&tree, edge, None) {
                    frame.metrics.format_label = "EPS 矢量图".into();
                    frame.metrics.backend_label = "Native EPS Vector + resvg".into();
                    frame.metrics.source_bits = 8;
                    return Ok(frame);
                }
            }
        }
        if let Ok(frame) = crate::preview_dec::extract_embedded_preview(data, "EPS", true) {
            return Ok(frame);
        }
        let ps = extract_ps_section(data);
        if let Some(frame) = decode_epsi_preview(ps) {
            return Ok(frame);
        }
    }

    if let Some((tree, _bbox, ops)) = get_or_parse_eps_tree(path, data) {
        let edge = if want_thumb {
            max_edge.clamp(64, 256)
        } else {
            max_edge.clamp(512, 1024)
        };
        let mut frame = crate::vector_dec::rasterize_svg(&tree, edge, None)?;
        frame.metrics.format_label = format!("EPS 矢量图 ({ops} 图元)");
        frame.metrics.backend_label = "Native EPS Vector + resvg".into();
        frame.metrics.source_bits = 8;
        return Ok(frame);
    }

    if let Ok(frame) = crate::preview_dec::extract_embedded_preview(data, "EPS", want_thumb) {
        return Ok(frame);
    }

    let ps = extract_ps_section(data);
    if let Some(frame) = decode_epsi_preview(ps) {
        return Ok(frame);
    }

    Err(CodecError::DecodeFailed(
        "EPS 文件未包含可解析的 PostScript 矢量指令或内嵌预览图".into(),
    ))
}

/// Floating-point exact infinite vector ROI rasterizer for `.eps` / `.ps` (up to 10000% zoom!).
pub fn rasterize_eps_roi(
    path: &Path,
    roi_norm: [f32; 4],
    out_w: u32,
    out_h: u32,
) -> Option<FrameImage> {
    let (flen, mt) = file_sig(path);
    let tree_opt = eps_cache().lock().ok().and_then(|guard| {
        guard
            .iter()
            .find(|c| c.path == path && c.file_len == flen && c.mtime_secs == mt)
            .map(|c| Arc::clone(&c.tree))
    });
    let tree = match tree_opt {
        Some(t) => t,
        None => {
            let bytes = std::fs::read(path).ok()?;
            get_or_parse_eps_tree(Some(path), &bytes)?.0
        }
    };
    let mut frame = crate::vector_dec::rasterize_svg_norm(&tree, roi_norm, out_w, out_h).ok()?;
    frame.metrics.format_label = "EPS 矢量无损 ROI".into();
    frame.metrics.backend_label = "Native EPS Vector + resvg".into();
    Some(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_ascii_eps_vectors_and_zoomed_roi() {
        let eps = br#"%!PS-Adobe-3.0 EPSF-3.0
%%BoundingBox: 0 0 200 100
%%EndComments
0.1 0.4 0.9 setrgbcolor
10 10 180 80 rectfill
0 0 0 setrgbcolor
2 setlinewidth
newpath
20 20 moveto
180 80 lineto
stroke
0 0.8 0.2 0 setcmykcolor
100 50 25 0 360 arc
fill
showpage
%%EOF
"#;
        let tmp = std::env::temp_dir().join("jojiu_test_vector.eps");
        std::fs::write(&tmp, eps).unwrap();

        let frame = decode_eps_with_path(Some(&tmp), eps, 800, false).unwrap();
        assert_eq!(frame.width, 800);
        assert_eq!(frame.height, 400);
        assert!(frame.metrics.backend_label.contains("Vector"));

        let roi = rasterize_eps_roi(&tmp, [0.25, 0.25, 0.75, 0.75], 512, 256).unwrap();
        assert_eq!((roi.width, roi.height), (512, 256));
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn renders_adobe_illustrator_shorthand_eps() {
        let eps = br#"%!PS-Adobe-3.0 EPSF-3.0
%%HiResBoundingBox: 0 0 120.5 120.5
1 0 0 rg
10 10 m
110 10 l
110 110 l
10 110 l
f
0 0 1 RG
3 w
20 20 m
60 100 100 20 100 100 c
S
%%EOF
"#;
        let frame = decode_eps_with_path(None, eps, 512, false).unwrap();
        assert_eq!(frame.width, 512);
        assert!(frame.metrics.backend_label.contains("Vector"));
    }

    #[test]
    fn real_eps_and_cdr_export_gpu_vector2d_fast() {
        let eps_p = Path::new(r"C:\Users\95409\.gemini\antigravity\brain\d06afbd1-125a-4dbf-bb88-5fb9600fbcb9\.user_uploaded\media_1798632912409_5c32b185.eps");
        if eps_p.exists() {
            let bytes = std::fs::read(eps_p).unwrap();
            let t0 = std::time::Instant::now();
            let thumb = decode_eps_with_path(Some(eps_p), &bytes, 160, true).unwrap();
            let thumb_ms = t0.elapsed().as_millis();
            let t1 = std::time::Instant::now();
            let frame = decode_eps_with_path(Some(eps_p), &bytes, 1440, false).unwrap();
            let full_ms = t1.elapsed().as_millis();
            let t2 = std::time::Instant::now();
            let scene = crate::vector_dec::export_gpu_vector2d_for_path(eps_p, 0);
            let export_ms = t2.elapsed().as_millis();
            eprintln!(
                "[EPS BENCH] thumb={}x{} in {}ms | full={}x{} ({}) in {}ms | gpu_vec2d_ops={:?} in {}ms",
                thumb.width, thumb.height, thumb_ms,
                frame.width, frame.height, frame.metrics.format_label, full_ms,
                scene.as_ref().map(|s| s.ops.len()), export_ms
            );
            assert!(scene.is_some(), "Real Illustrator AGM EPS must compile to GPU Vector2D scene!");
        }
        let cdr_p = Path::new(r"C:\Users\95409\.gemini\antigravity\brain\d06afbd1-125a-4dbf-bb88-5fb9600fbcb9\.user_uploaded\media_1798632900559_6a96545c.cdr");
        if cdr_p.exists() {
            let bytes = std::fs::read(cdr_p).unwrap();
            let t0 = std::time::Instant::now();
            let (frame, pages) = crate::cdr_dec::decode_cdr_page(Some(cdr_p), &bytes, 0, 1440, false).unwrap();
            let full_ms = t0.elapsed().as_millis();
            let scene = crate::vector_dec::export_gpu_vector2d_for_path(cdr_p, 0);
            eprintln!(
                "[CDR BENCH] full={}x{} pages={} ({}) in {}ms | gpu_vec2d_ops={:?}",
                frame.width, frame.height, pages, frame.metrics.format_label, full_ms,
                scene.as_ref().map(|s| s.ops.len())
            );
            assert!(scene.is_some(), "Real CorelDRAW CDR must compile to GPU Vector2D scene!");
        }
    }
}
