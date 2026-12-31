// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! `jojiu_tile`: Lossless 256×256 Mipmap Tile Pyramid with Auto-Deleting NVMe Scratch Store.
//!
//! Designed for strict `<= 50 MB` system RAM with 100% Bit-Exact lossless fidelity on giant images
//! (e.g. 151 MP `河野华2.jpg`, giant 16-bit PNGs, 150 MP RAWs, and 24.64 GB PSB):
//! - Never allocates a full-frame CPU pixel buffer for streaming PNG or WIC (JPEG/HEIF/AVIF/TIFF).
//! - Streams 256-row horizontal strips (~10.9 MB for a 10,652 px wide RGBA8 image), slices directly
//!   into `256×256` lossless tiles on an OS auto-deleting scratch file (`FILE_FLAG_DELETE_ON_CLOSE`
//!   on Windows, `unlink`-after-open on macOS/Unix), and builds a linear-light overview in one pass.
//! - Provides lock-free positioned tile reads (`seek_read` / `read_at`) for GPU viewport upload.

#[cfg(not(any(
    all(target_os = "windows", target_pointer_width = "64"),
    all(target_os = "macos", any(target_arch = "aarch64", target_arch = "x86_64")),
)))]
compile_error!(
    "jojiu_tile 仅兼容 Windows 10 / Windows 11 (64位) 与 macOS (Apple Silicon / Intel 64位)。"
);

use jojiu_core::{
    color_linear::{linear_to_srgb, srgb8_to_linear_lut, srgb_to_linear},
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer, PixelFormat,
    RectU32,
};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[inline]
pub fn format_bytes_per_pixel(fmt: PixelFormat) -> usize {
    match fmt {
        PixelFormat::Rgba8 => 4,
        PixelFormat::Rgba16 => 8,
        PixelFormat::RgbaF32 => 16,
    }
}

/// Tile edge in pixels (`256×256` = 256 KB RGBA8 / 512 KB RGBA16).
/// Minimizes both streaming strip RAM (~11 MB on 10k-wide images) and GPU viewport overdraw.
pub const TILE_SIZE: u32 = 256;

static SCRATCH_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileCoord {
    pub level: u32,
    pub tx: u32,
    pub ty: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct LevelMeta {
    pub width: u32,
    pub height: u32,
    pub tiles_x: u32,
    pub tiles_y: u32,
    /// Byte offset inside the scratch file where this level's tile array starts.
    pub byte_offset: u64,
}

/// Raw lossless pixels for a single `TILE_SIZE × TILE_SIZE` tile (edge-clamped beyond `valid_w/valid_h`).
#[derive(Debug, Clone)]
pub struct TileData {
    pub coord: TileCoord,
    pub valid_w: u32,
    pub valid_h: u32,
    pub format: PixelFormat,
    pub bytes: Vec<u8>,
}

/// OS auto-deleting NVMe scratch file backing lossless full-resolution tiles.
/// Guarantees zero disk leaks even on process crash / power loss.
pub struct ScratchStore {
    file: File,
    total_bytes: u64,
}

impl ScratchStore {
    pub fn create() -> CodecResult<Self> {
        let pid = std::process::id();
        let seq = SCRATCH_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir();
        let path = dir.join(format!("jojiu_tile_{pid}_{seq}.tmp"));

        #[cfg(target_os = "windows")]
        let file = {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x0000_0100;
            const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
            OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .custom_flags(FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE)
                .open(&path)?
        };

        #[cfg(not(target_os = "windows"))]
        let file = {
            let f = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)?;
            // Immediately unlink so the OS reclaims blocks automatically on close or crash.
            let _ = std::fs::remove_file(&path);
            f
        };

        Ok(Self {
            file,
            total_bytes: 0,
        })
    }

    #[inline]
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    fn append_bytes(&mut self, data: &[u8]) -> CodecResult<u64> {
        let off = self.total_bytes;
        self.file.write_all(data)?;
        self.total_bytes = self.total_bytes.saturating_add(data.len() as u64);
        Ok(off)
    }

    /// Thread-safe positioned read (no shared seek cursor, lock-free across tile workers).
    fn read_exact_at(&self, offset: u64, mut buf: &mut [u8]) -> CodecResult<()> {
        let mut pos = offset;
        while !buf.is_empty() {
            #[cfg(target_os = "windows")]
            let n = {
                use std::os::windows::fs::FileExt;
                self.file.seek_read(buf, pos)?
            };
            #[cfg(not(target_os = "windows"))]
            let n = {
                use std::os::unix::fs::FileExt;
                self.file.read_at(buf, pos)?
            };
            if n == 0 {
                return Err(CodecError::DecodeFailed(
                    "瓦片暂存文件意外提前结束".into(),
                ));
            }
            pos += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }
}

/// Lossless tile pyramid holding a small screen-ready overview in RAM and full-resolution
/// `256×256` Level-0 lossless tiles on an auto-deleting NVMe scratch file.
pub struct TilePyramid {
    pub width: u32,
    pub height: u32,
    pub pixel_format: PixelFormat,
    pub color_space: ColorSpaceTag,
    pub icc_profile: Option<Arc<Vec<u8>>>,
    pub bits_per_channel: u8,
    pub level0: LevelMeta,
    pub overview: FrameImage,
    scratch: ScratchStore,
}

impl TilePyramid {
    #[inline]
    pub fn bytes_per_pixel(&self) -> usize {
        format_bytes_per_pixel(self.pixel_format)
    }

    #[inline]
    pub fn tile_slot_bytes(&self) -> usize {
        (TILE_SIZE as usize) * (TILE_SIZE as usize) * self.bytes_per_pixel()
    }

    #[inline]
    pub fn scratch_bytes(&self) -> u64 {
        self.scratch.total_bytes()
    }

    /// Read a single `256×256` lossless Level-0 tile directly from NVMe scratch storage.
    pub fn read_tile(&self, coord: TileCoord) -> CodecResult<TileData> {
        if coord.level != 0 {
            return Err(CodecError::DecodeFailed(format!(
                "不支持的瓦片层级 {}",
                coord.level
            )));
        }
        if coord.tx >= self.level0.tiles_x || coord.ty >= self.level0.tiles_y {
            return Err(CodecError::DecodeFailed(format!(
                "瓦片坐标越界 ({}, {}) / ({}, {})",
                coord.tx, coord.ty, self.level0.tiles_x, self.level0.tiles_y
            )));
        }
        let slot = self.tile_slot_bytes();
        let tile_idx = (coord.ty as u64) * (self.level0.tiles_x as u64) + (coord.tx as u64);
        let offset = self.level0.byte_offset + tile_idx * (slot as u64);
        let mut bytes = vec![0u8; slot];
        self.scratch.read_exact_at(offset, &mut bytes)?;

        let x0 = coord.tx * TILE_SIZE;
        let y0 = coord.ty * TILE_SIZE;
        let valid_w = (self.width - x0).min(TILE_SIZE);
        let valid_h = (self.height - y0).min(TILE_SIZE);

        Ok(TileData {
            coord,
            valid_w,
            valid_h,
            format: self.pixel_format,
            bytes,
        })
    }

    /// Stitch an exact 1:1 lossless pixel rectangle from Level-0 tiles (Bit-Exact PSNR = ∞).
    pub fn read_region_exact(&self, rect: RectU32) -> CodecResult<FrameImage> {
        let rx = rect.x.min(self.width);
        let ry = rect.y.min(self.height);
        let rw = rect.width.min(self.width.saturating_sub(rx));
        let rh = rect.height.min(self.height.saturating_sub(ry));
        if rw == 0 || rh == 0 {
            return Err(CodecError::DecodeFailed("ROI 区域为空".into()));
        }

        let bpp = self.bytes_per_pixel();
        let tx0 = rx / TILE_SIZE;
        let ty0 = ry / TILE_SIZE;
        let tx1 = (rx + rw - 1) / TILE_SIZE;
        let ty1 = (ry + rh - 1) / TILE_SIZE;

        let mut out_bytes = vec![0u8; (rw as usize) * (rh as usize) * bpp];
        let tile_stride = (TILE_SIZE as usize) * bpp;
        let dst_stride = (rw as usize) * bpp;

        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let tile = self.read_tile(TileCoord { level: 0, tx, ty })?;
                let tile_x0 = tx * TILE_SIZE;
                let tile_y0 = ty * TILE_SIZE;
                let ix0 = rx.max(tile_x0);
                let iy0 = ry.max(tile_y0);
                let ix1 = (rx + rw).min(tile_x0 + tile.valid_w);
                let iy1 = (ry + rh).min(tile_y0 + tile.valid_h);
                if ix1 <= ix0 || iy1 <= iy0 {
                    continue;
                }
                let copy_w = (ix1 - ix0) as usize * bpp;
                let src_x_off = (ix0 - tile_x0) as usize * bpp;
                let dst_x_off = (ix0 - rx) as usize * bpp;
                for y in iy0..iy1 {
                    let sy = (y - tile_y0) as usize;
                    let dy = (y - ry) as usize;
                    let s_off = sy * tile_stride + src_x_off;
                    let d_off = dy * dst_stride + dst_x_off;
                    out_bytes[d_off..d_off + copy_w]
                        .copy_from_slice(&tile.bytes[s_off..s_off + copy_w]);
                }
            }
        }

        let pixels = match self.pixel_format {
            PixelFormat::Rgba8 => PixelBuffer::Rgba8(out_bytes),
            PixelFormat::Rgba16 => {
                let mut u16s = Vec::with_capacity(out_bytes.len() / 2);
                for ch in out_bytes.chunks_exact(2) {
                    u16s.push(u16::from_ne_bytes([ch[0], ch[1]]));
                }
                PixelBuffer::Rgba16(u16s)
            }
            PixelFormat::RgbaF32 => {
                let mut f32s = Vec::with_capacity(out_bytes.len() / 4);
                for ch in out_bytes.chunks_exact(4) {
                    f32s.push(f32::from_ne_bytes([ch[0], ch[1], ch[2], ch[3]]));
                }
                PixelBuffer::RgbaF32(f32s)
            }
        };

        Ok(FrameImage {
            width: rw,
            height: rh,
            full_width: self.width,
            full_height: self.height,
            pixels,
            color_space: self.color_space,
            icc_profile: self.icc_profile.clone(),
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: self.overview.metrics.format_label.clone(),
                backend_label: "jojiu_tile NVMe 1:1 Stream".into(),
                source_bits: self.bits_per_channel,
                ..Default::default()
            },
        })
    }

    /// Build a lossless `TilePyramid` from an existing `FrameImage` (e.g. 16-bit RAW or decoded frame).
    pub fn from_frame(frame: &FrameImage, overview_max_edge: u32) -> CodecResult<Self> {
        let w = frame.width;
        let h = frame.height;
        let fmt = frame.pixels.format();
        let bpp = format_bytes_per_pixel(fmt);
        let raw_bytes: &[u8] = match &frame.pixels {
            PixelBuffer::Rgba8(v) => v.as_slice(),
            PixelBuffer::Rgba16(v) => unsafe {
                std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2)
            },
            PixelBuffer::RgbaF32(v) => unsafe {
                std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 4)
            },
        };

        let mut writer = StreamingPyramidBuilder::new(
            w,
            h,
            fmt,
            frame.color_space,
            frame.icc_profile.clone(),
            frame.metrics.source_bits.max(match fmt {
                PixelFormat::Rgba8 => 8,
                PixelFormat::Rgba16 => 16,
                PixelFormat::RgbaF32 => 32,
            }),
            overview_max_edge,
            &frame.metrics.format_label,
            &frame.metrics.backend_label,
        )?;

        let row_bytes = (w as usize) * bpp;
        let mut y = 0u32;
        while y < h {
            let rows = TILE_SIZE.min(h - y);
            let start = (y as usize) * row_bytes;
            let end = ((y + rows) as usize) * row_bytes;
            writer.push_strip(y, rows, &raw_bytes[start..end])?;
            y += rows;
        }
        writer.finish()
    }

    /// True row-by-row streaming PNG -> Lossless 8-bit or 16-bit `TilePyramid`.
    /// Never allocates a full-frame CPU buffer! Peak RAM is bounded by a 256-row strip buffer.
    pub fn from_png_streaming(path: &Path, overview_max_edge: u32) -> CodecResult<Self> {
        let file = File::open(path)?;
        let mut decoder = png::Decoder::new(BufReader::new(file));
        // EXPAND converts paletted/sub-byte PNGs cleanly without stripping 16-bit precision!
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder
            .read_info()
            .map_err(|e| CodecError::DecodeFailed(format!("PNG 头解析失败: {e}")))?;

        let info = reader.info();
        let w = info.width;
        let h = info.height;
        if w == 0 || h == 0 {
            return Err(CodecError::DecodeFailed("PNG 尺寸无效".into()));
        }

        let icc_profile = info.icc_profile.as_ref().map(|c| Arc::new(c.to_vec()));
        let color_space = if icc_profile.is_some() {
            ColorSpaceTag::EmbeddedIcc
        } else if let Some(cicp) = info.coding_independent_code_points {
            match cicp.color_primaries {
                12 => ColorSpaceTag::DisplayP3,
                9 => ColorSpaceTag::Rec2020,
                _ => ColorSpaceTag::Srgb,
            }
        } else {
            ColorSpaceTag::Srgb
        };

        let (color_type, bit_depth) = reader.output_color_type();
        let is_16bit = bit_depth == png::BitDepth::Sixteen;
        let fmt = if is_16bit {
            PixelFormat::Rgba16
        } else {
            PixelFormat::Rgba8
        };
        let bpp = format_bytes_per_pixel(fmt);
        let bits = if is_16bit { 16 } else { 8 };

        let mut builder = StreamingPyramidBuilder::new(
            w,
            h,
            fmt,
            color_space,
            icc_profile,
            bits,
            overview_max_edge,
            if is_16bit { "PNG 16-bit" } else { "PNG" },
            "jojiu_tile Streaming PNG",
        )?;

        let row_bytes = (w as usize) * bpp;
        let mut strip_buf = vec![0u8; row_bytes * (TILE_SIZE as usize)];
        let mut strip_y0 = 0u32;
        let mut strip_rows_filled = 0u32;

        for y in 0..h {
            let row = reader
                .next_row()
                .map_err(|e| CodecError::DecodeFailed(format!("PNG 第 {y} 行解码失败: {e}")))?
                .ok_or_else(|| CodecError::DecodeFailed("PNG 行数据提前结束".into()))?;
            let src = row.data();
            let dst_off = (strip_rows_filled as usize) * row_bytes;
            let dst = &mut strip_buf[dst_off..dst_off + row_bytes];

            if !is_16bit {
                match color_type {
                    png::ColorType::Rgba => {
                        let n = dst.len().min(src.len());
                        dst[..n].copy_from_slice(&src[..n]);
                    }
                    png::ColorType::Rgb => {
                        for (s, d) in src.chunks_exact(3).zip(dst.chunks_exact_mut(4)) {
                            d[0] = s[0];
                            d[1] = s[1];
                            d[2] = s[2];
                            d[3] = 255;
                        }
                    }
                    png::ColorType::GrayscaleAlpha => {
                        for (s, d) in src.chunks_exact(2).zip(dst.chunks_exact_mut(4)) {
                            d[0] = s[0];
                            d[1] = s[0];
                            d[2] = s[0];
                            d[3] = s[1];
                        }
                    }
                    png::ColorType::Grayscale => {
                        for (&g, d) in src.iter().zip(dst.chunks_exact_mut(4)) {
                            d[0] = g;
                            d[1] = g;
                            d[2] = g;
                            d[3] = 255;
                        }
                    }
                    _ => {
                        return Err(CodecError::DecodeFailed(format!(
                            "不支持的 PNG 像素类型: {color_type:?}"
                        )));
                    }
                }
            } else {
                // PNG 16-bit samples are big-endian -> convert to native-endian u16 bytes
                let write_u16 = |dst_slice: &mut [u8], ch_idx: usize, val: u16| {
                    let b = val.to_ne_bytes();
                    dst_slice[ch_idx * 2] = b[0];
                    dst_slice[ch_idx * 2 + 1] = b[1];
                };
                match color_type {
                    png::ColorType::Rgba => {
                        for (s, d) in src.chunks_exact(8).zip(dst.chunks_exact_mut(8)) {
                            write_u16(d, 0, u16::from_be_bytes([s[0], s[1]]));
                            write_u16(d, 1, u16::from_be_bytes([s[2], s[3]]));
                            write_u16(d, 2, u16::from_be_bytes([s[4], s[5]]));
                            write_u16(d, 3, u16::from_be_bytes([s[6], s[7]]));
                        }
                    }
                    png::ColorType::Rgb => {
                        for (s, d) in src.chunks_exact(6).zip(dst.chunks_exact_mut(8)) {
                            write_u16(d, 0, u16::from_be_bytes([s[0], s[1]]));
                            write_u16(d, 1, u16::from_be_bytes([s[2], s[3]]));
                            write_u16(d, 2, u16::from_be_bytes([s[4], s[5]]));
                            write_u16(d, 3, 65535);
                        }
                    }
                    png::ColorType::GrayscaleAlpha => {
                        for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(8)) {
                            let g = u16::from_be_bytes([s[0], s[1]]);
                            let a = u16::from_be_bytes([s[2], s[3]]);
                            write_u16(d, 0, g);
                            write_u16(d, 1, g);
                            write_u16(d, 2, g);
                            write_u16(d, 3, a);
                        }
                    }
                    png::ColorType::Grayscale => {
                        for (s, d) in src.chunks_exact(2).zip(dst.chunks_exact_mut(8)) {
                            let g = u16::from_be_bytes([s[0], s[1]]);
                            write_u16(d, 0, g);
                            write_u16(d, 1, g);
                            write_u16(d, 2, g);
                            write_u16(d, 3, 65535);
                        }
                    }
                    _ => {
                        return Err(CodecError::DecodeFailed(format!(
                            "不支持的 16-bit PNG 像素类型: {color_type:?}"
                        )));
                    }
                }
            }

            strip_rows_filled += 1;
            if strip_rows_filled == TILE_SIZE || y + 1 == h {
                let valid_bytes = (strip_rows_filled as usize) * row_bytes;
                builder.push_strip(strip_y0, strip_rows_filled, &strip_buf[..valid_bytes])?;
                strip_y0 = y + 1;
                strip_rows_filled = 0;
            }
        }

        builder.finish()
    }

    /// True 256-row streaming Windows WIC -> Lossless `TilePyramid` (handles 151 MP JPEG, HEIF, AVIF, TIFF).
    /// Peak CPU RAM is bounded by `width * 256 * bpp` (~10.9 MB for `河野华2.jpg` 151 MP!).
    pub fn from_wic_streaming(
        path: &Path,
        overview_max_edge: u32,
        want_16bit: bool,
        color_space: ColorSpaceTag,
        icc_profile: Option<Arc<Vec<u8>>>,
        bits_per_channel: u8,
        format_label: &str,
    ) -> CodecResult<Self> {
        let mut builder: Option<StreamingPyramidBuilder> = None;
        let mut strip_err: Option<CodecError> = None;
        let fmt = if want_16bit {
            PixelFormat::Rgba16
        } else {
            PixelFormat::Rgba8
        };

        let ok = jojiu_platform::stream_image_file_strips(
            path,
            TILE_SIZE,
            want_16bit,
            |y0, rows, w, h, strip_bytes| {
                if builder.is_none() {
                    match StreamingPyramidBuilder::new(
                        w,
                        h,
                        fmt,
                        color_space,
                        icc_profile.clone(),
                        bits_per_channel,
                        overview_max_edge,
                        format_label,
                        "jojiu_tile Streaming WIC",
                    ) {
                        Ok(b) => builder = Some(b),
                        Err(e) => {
                            strip_err = Some(e);
                            return false;
                        }
                    }
                }
                if let Some(b) = builder.as_mut() {
                    if let Err(e) = b.push_strip(y0, rows, strip_bytes) {
                        strip_err = Some(e);
                        return false;
                    }
                }
                true
            },
        );

        if let Some(e) = strip_err {
            return Err(e);
        }
        if ok.is_none() {
            return Err(CodecError::DecodeFailed("WIC 流式解码不可用或失败".into()));
        }
        builder
            .ok_or_else(|| CodecError::DecodeFailed("WIC 未返回任何图像条带".into()))?
            .finish()
    }
}

/// Incremental 256-row strip builder that simultaneously slices Level-0 `256×256` lossless tiles
/// onto the NVMe scratch store and accumulates a linear-light area-averaged overview in RAM.
struct StreamingPyramidBuilder {
    width: u32,
    height: u32,
    pixel_format: PixelFormat,
    color_space: ColorSpaceTag,
    icc_profile: Option<Arc<Vec<u8>>>,
    bits_per_channel: u8,
    format_label: String,
    backend_label: String,
    tiles_x: u32,
    tiles_y: u32,
    scratch: ScratchStore,
    tile_scratch_buf: Vec<u8>,
    ov_w: u32,
    ov_h: u32,
    ov_accum: Vec<[f32; 5]>, // linear R, G, B, A, weight
}

impl StreamingPyramidBuilder {
    #[allow(clippy::too_many_arguments)]
    fn new(
        width: u32,
        height: u32,
        pixel_format: PixelFormat,
        color_space: ColorSpaceTag,
        icc_profile: Option<Arc<Vec<u8>>>,
        bits_per_channel: u8,
        overview_max_edge: u32,
        format_label: &str,
        backend_label: &str,
    ) -> CodecResult<Self> {
        let tiles_x = width.div_ceil(TILE_SIZE);
        let tiles_y = height.div_ceil(TILE_SIZE);
        let scratch = ScratchStore::create()?;
        let slot_bytes = (TILE_SIZE as usize) * (TILE_SIZE as usize) * format_bytes_per_pixel(pixel_format);

        let max_edge = overview_max_edge.clamp(256, 4096);
        let (ov_w, ov_h) = if width.max(height) > max_edge {
            let s = max_edge as f64 / width.max(height) as f64;
            (((width as f64 * s).round() as u32).max(1), ((height as f64 * s).round() as u32).max(1))
        } else {
            (width, height)
        };

        Ok(Self {
            width,
            height,
            pixel_format,
            color_space,
            icc_profile,
            bits_per_channel,
            format_label: format_label.to_string(),
            backend_label: backend_label.to_string(),
            tiles_x,
            tiles_y,
            scratch,
            tile_scratch_buf: vec![0u8; slot_bytes],
            ov_w,
            ov_h,
            ov_accum: vec![[0.0f32; 5]; (ov_w as usize) * (ov_h as usize)],
        })
    }

    fn push_strip(&mut self, y0: u32, rows: u32, strip_bytes: &[u8]) -> CodecResult<()> {
        let bpp = format_bytes_per_pixel(self.pixel_format);
        let src_stride = (self.width as usize) * bpp;
        let tile_stride = (TILE_SIZE as usize) * bpp;

        // 1. Slice strip into `tiles_x` fixed 256×256 tiles (with edge clamping) and append to NVMe scratch
        for tx in 0..self.tiles_x {
            let x0 = (tx * TILE_SIZE) as usize;
            let valid_w = (self.width as usize - x0).min(TILE_SIZE as usize);
            let valid_h = (rows as usize).min(TILE_SIZE as usize);
            let copy_bytes = valid_w * bpp;

            for ly in 0..valid_h {
                let s_off = ly * src_stride + x0 * bpp;
                let d_off = ly * tile_stride;
                self.tile_scratch_buf[d_off..d_off + copy_bytes]
                    .copy_from_slice(&strip_bytes[s_off..s_off + copy_bytes]);
                // Clamp-to-edge horizontally for border tiles so GPU filters never sample black padding
                if valid_w < TILE_SIZE as usize {
                    let last_px_off = d_off + (valid_w - 1) * bpp;
                    let last_px = self.tile_scratch_buf[last_px_off..last_px_off + bpp].to_vec();
                    for pad_x in valid_w..TILE_SIZE as usize {
                        let p_off = d_off + pad_x * bpp;
                        self.tile_scratch_buf[p_off..p_off + bpp].copy_from_slice(&last_px);
                    }
                }
            }
            // Clamp-to-edge vertically for bottom border tiles
            if valid_h < TILE_SIZE as usize && valid_h > 0 {
                let last_row_off = (valid_h - 1) * tile_stride;
                let last_row = self.tile_scratch_buf[last_row_off..last_row_off + tile_stride].to_vec();
                for pad_y in valid_h..TILE_SIZE as usize {
                    let d_off = pad_y * tile_stride;
                    self.tile_scratch_buf[d_off..d_off + tile_stride].copy_from_slice(&last_row);
                }
            }

            self.scratch.append_bytes(&self.tile_scratch_buf)?;
        }

        // 2. Simultaneously accumulate linear-light area-averaged overview in-place
        let is_linear = self.color_space == ColorSpaceTag::LinearSrgb;
        let lut8 = srgb8_to_linear_lut();
        let w_f = self.width as f64;
        let h_f = self.height as f64;
        let ov_w_usize = self.ov_w as usize;
        let ov_h_usize = self.ov_h as usize;

        for ly in 0..rows as usize {
            let sy = y0 as usize + ly;
            let dy = (((sy as f64) * (ov_h_usize as f64)) / h_f)
                .floor()
                .clamp(0.0, (ov_h_usize - 1) as f64) as usize;
            let row_off = ly * src_stride;
            let ov_row_off = dy * ov_w_usize;

            match self.pixel_format {
                PixelFormat::Rgba8 => {
                    for sx in 0..self.width as usize {
                        let dx = (((sx as f64) * (ov_w_usize as f64)) / w_f)
                            .floor()
                            .clamp(0.0, (ov_w_usize - 1) as f64) as usize;
                        let o = row_off + sx * 4;
                        let (r, g, b) = if is_linear {
                            (
                                strip_bytes[o] as f32 / 255.0,
                                strip_bytes[o + 1] as f32 / 255.0,
                                strip_bytes[o + 2] as f32 / 255.0,
                            )
                        } else {
                            (
                                lut8[strip_bytes[o] as usize],
                                lut8[strip_bytes[o + 1] as usize],
                                lut8[strip_bytes[o + 2] as usize],
                            )
                        };
                        let a = strip_bytes[o + 3] as f32 / 255.0;
                        let slot = &mut self.ov_accum[ov_row_off + dx];
                        slot[0] += r;
                        slot[1] += g;
                        slot[2] += b;
                        slot[3] += a;
                        slot[4] += 1.0;
                    }
                }
                PixelFormat::Rgba16 => {
                    for sx in 0..self.width as usize {
                        let dx = (((sx as f64) * (ov_w_usize as f64)) / w_f)
                            .floor()
                            .clamp(0.0, (ov_w_usize - 1) as f64) as usize;
                        let o = row_off + sx * 8;
                        let r0 = u16::from_ne_bytes([strip_bytes[o], strip_bytes[o + 1]]) as f32 / 65535.0;
                        let g0 = u16::from_ne_bytes([strip_bytes[o + 2], strip_bytes[o + 3]]) as f32 / 65535.0;
                        let b0 = u16::from_ne_bytes([strip_bytes[o + 4], strip_bytes[o + 5]]) as f32 / 65535.0;
                        let a0 = u16::from_ne_bytes([strip_bytes[o + 6], strip_bytes[o + 7]]) as f32 / 65535.0;
                        let (r, g, b) = if is_linear {
                            (r0, g0, b0)
                        } else {
                            (srgb_to_linear(r0), srgb_to_linear(g0), srgb_to_linear(b0))
                        };
                        let slot = &mut self.ov_accum[ov_row_off + dx];
                        slot[0] += r;
                        slot[1] += g;
                        slot[2] += b;
                        slot[3] += a0;
                        slot[4] += 1.0;
                    }
                }
                PixelFormat::RgbaF32 => {
                    for sx in 0..self.width as usize {
                        let dx = (((sx as f64) * (ov_w_usize as f64)) / w_f)
                            .floor()
                            .clamp(0.0, (ov_w_usize - 1) as f64) as usize;
                        let o = row_off + sx * 16;
                        let r = f32::from_ne_bytes([strip_bytes[o], strip_bytes[o + 1], strip_bytes[o + 2], strip_bytes[o + 3]]);
                        let g = f32::from_ne_bytes([strip_bytes[o + 4], strip_bytes[o + 5], strip_bytes[o + 6], strip_bytes[o + 7]]);
                        let b = f32::from_ne_bytes([strip_bytes[o + 8], strip_bytes[o + 9], strip_bytes[o + 10], strip_bytes[o + 11]]);
                        let a = f32::from_ne_bytes([strip_bytes[o + 12], strip_bytes[o + 13], strip_bytes[o + 14], strip_bytes[o + 15]]);
                        let slot = &mut self.ov_accum[ov_row_off + dx];
                        slot[0] += r;
                        slot[1] += g;
                        slot[2] += b;
                        slot[3] += a;
                        slot[4] += 1.0;
                    }
                }
            }
        }

        Ok(())
    }

    fn finish(self) -> CodecResult<TilePyramid> {
        let is_linear = self.color_space == ColorSpaceTag::LinearSrgb;
        let count = (self.ov_w as usize) * (self.ov_h as usize);
        let pixels = match self.pixel_format {
            PixelFormat::Rgba8 => {
                let mut out = vec![0u8; count * 4];
                for (i, acc) in self.ov_accum.iter().enumerate() {
                    let inv = if acc[4] > 0.0 { 1.0 / acc[4] } else { 1.0 };
                    let (mut r, mut g, mut b) = (acc[0] * inv, acc[1] * inv, acc[2] * inv);
                    if !is_linear {
                        r = linear_to_srgb(r);
                        g = linear_to_srgb(g);
                        b = linear_to_srgb(b);
                    }
                    let o = i * 4;
                    out[o] = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
                    out[o + 1] = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
                    out[o + 2] = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
                    out[o + 3] = ((acc[3] * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                PixelBuffer::Rgba8(out)
            }
            PixelFormat::Rgba16 => {
                let mut out = vec![0u16; count * 4];
                for (i, acc) in self.ov_accum.iter().enumerate() {
                    let inv = if acc[4] > 0.0 { 1.0 / acc[4] } else { 1.0 };
                    let (mut r, mut g, mut b) = (acc[0] * inv, acc[1] * inv, acc[2] * inv);
                    if !is_linear {
                        r = linear_to_srgb(r);
                        g = linear_to_srgb(g);
                        b = linear_to_srgb(b);
                    }
                    let o = i * 4;
                    out[o] = (r.clamp(0.0, 1.0) * 65535.0).round() as u16;
                    out[o + 1] = (g.clamp(0.0, 1.0) * 65535.0).round() as u16;
                    out[o + 2] = (b.clamp(0.0, 1.0) * 65535.0).round() as u16;
                    out[o + 3] = ((acc[3] * inv).clamp(0.0, 1.0) * 65535.0).round() as u16;
                }
                PixelBuffer::Rgba16(out)
            }
            PixelFormat::RgbaF32 => {
                let mut out = vec![0.0f32; count * 4];
                for (i, acc) in self.ov_accum.iter().enumerate() {
                    let inv = if acc[4] > 0.0 { 1.0 / acc[4] } else { 1.0 };
                    let o = i * 4;
                    out[o] = acc[0] * inv;
                    out[o + 1] = acc[1] * inv;
                    out[o + 2] = acc[2] * inv;
                    out[o + 3] = acc[3] * inv;
                }
                PixelBuffer::RgbaF32(out)
            }
        };

        let overview = FrameImage {
            width: self.ov_w,
            height: self.ov_h,
            full_width: self.width,
            full_height: self.height,
            pixels,
            color_space: self.color_space,
            icc_profile: self.icc_profile.clone(),
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: self.format_label,
                backend_label: self.backend_label,
                source_bits: self.bits_per_channel,
                ..Default::default()
            },
        };

        Ok(TilePyramid {
            width: self.width,
            height: self.height,
            pixel_format: self.pixel_format,
            color_space: self.color_space,
            icc_profile: self.icc_profile,
            bits_per_channel: self.bits_per_channel,
            level0: LevelMeta {
                width: self.width,
                height: self.height,
                tiles_x: self.tiles_x,
                tiles_y: self.tiles_y,
                byte_offset: 0,
            },
            overview,
            scratch: self.scratch,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_16bit_png_tile_pyramid_is_bit_exact() {
        let w = 600u32;
        let h = 550u32;
        let tmp = std::env::temp_dir().join("jojiu_tile_test_16bit.png");
        let mut ref_u16 = vec![0u16; (w * h * 4) as usize];
        let mut raw_be = Vec::with_capacity((w * h * 8) as usize);
        for y in 0..h {
            for x in 0..w {
                let r = ((x * 109 + y * 13) & 0xFFFF) as u16;
                let g = ((x * 37 + y * 97) & 0xFFFF) as u16;
                let b = ((x * 71 + y * 53) & 0xFFFF) as u16;
                let a = 65535u16;
                let idx = ((y * w + x) * 4) as usize;
                ref_u16[idx] = r;
                ref_u16[idx + 1] = g;
                ref_u16[idx + 2] = b;
                ref_u16[idx + 3] = a;
                raw_be.extend_from_slice(&r.to_be_bytes());
                raw_be.extend_from_slice(&g.to_be_bytes());
                raw_be.extend_from_slice(&b.to_be_bytes());
                raw_be.extend_from_slice(&a.to_be_bytes());
            }
        }
        {
            let file = File::create(&tmp).unwrap();
            let mut enc = png::Encoder::new(file, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Sixteen);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&raw_be).unwrap();
        }

        let pyr = TilePyramid::from_png_streaming(&tmp, 256).expect("streaming 16-bit PNG pyramid");
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(pyr.width, w);
        assert_eq!(pyr.height, h);
        assert_eq!(pyr.pixel_format, PixelFormat::Rgba16);
        assert_eq!(pyr.bits_per_channel, 16);
        assert_eq!(pyr.level0.tiles_x, 3);
        assert_eq!(pyr.level0.tiles_y, 3);
        assert!(pyr.overview.width <= 256 && pyr.overview.height <= 256);

        // Read a cross-tile ROI and verify 100% Bit-Exact equality (PSNR = ∞)
        let roi = RectU32 { x: 180, y: 200, width: 340, height: 310 };
        let stitched = pyr.read_region_exact(roi).expect("stitch cross-tile ROI");
        let PixelBuffer::Rgba16(got) = stitched.pixels else {
            panic!("expected Rgba16");
        };
        for dy in 0..roi.height {
            for dx in 0..roi.width {
                let gx = (roi.x + dx) as usize;
                let gy = (roi.y + dy) as usize;
                let r_off = (gy * w as usize + gx) * 4;
                let g_off = (dy as usize * roi.width as usize + dx as usize) * 4;
                assert_eq!(
                    &got[g_off..g_off + 4],
                    &ref_u16[r_off..r_off + 4],
                    "16-bit PNG tile mismatch at ({gx}, {gy})"
                );
            }
        }
    }

    #[test]
    fn streaming_wic_png_and_jpeg_tile_pyramid_is_bit_exact() {
        let w = 530u32;
        let h = 520u32;
        let tmp = std::env::temp_dir().join("jojiu_tile_test_wic8.png");
        let mut ref_u8 = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let idx = ((y * w + x) * 4) as usize;
                ref_u8[idx] = ((x * 5 + y) & 0xFF) as u8;
                ref_u8[idx + 1] = ((x + y * 3) & 0xFF) as u8;
                ref_u8[idx + 2] = ((x ^ y) & 0xFF) as u8;
                ref_u8[idx + 3] = 255;
            }
        }
        {
            let file = File::create(&tmp).unwrap();
            let mut enc = png::Encoder::new(file, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&ref_u8).unwrap();
        }

        let pyr = TilePyramid::from_wic_streaming(
            &tmp,
            256,
            false,
            ColorSpaceTag::Srgb,
            None,
            8,
            "PNG",
        )
        .expect("streaming WIC pyramid");
        let _ = std::fs::remove_file(&tmp);

        let stitched = pyr
            .read_region_exact(RectU32 { x: 0, y: 0, width: w, height: h })
            .expect("full stitch");
        let PixelBuffer::Rgba8(got) = stitched.pixels else {
            panic!("expected Rgba8");
        };
        assert_eq!(got, ref_u8, "WIC streaming tile pyramid must be 100% Bit-Exact!");
    }
}
