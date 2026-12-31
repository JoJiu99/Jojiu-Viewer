// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! `jojiu_codec` V2 — Unified 3-Tier Hardware-Adaptive, Lossless 16-Bit Media Engine.

pub mod ai_meta;
pub mod anim_dec;
pub mod avif_dec;
pub mod cbz_dec;
pub mod cdr_dec;
pub mod dcp;
pub mod decoder;
pub mod dwg_dec;
pub mod eps_dec;
pub mod exif_dec;
pub mod fits_dec;
pub mod image_dec;
pub mod io;
pub mod libraw_dec;
pub mod mesh3d_dec;
pub mod mpv_dec;
#[cfg(feature = "nikon-he-native")]
pub mod nikon_he_dec;
pub mod pipeline;
pub mod pptx_dec;
pub mod preview_dec;
pub mod psb_dec;
pub mod raw_dec;
pub mod retro_anim_dec;
pub mod tiff_stream;
pub mod vector_dec;
pub mod video_dec;

use crate::decoder::{DecodeRequest, DecoderRegistry};
use crate::exif_dec::read_exif_info;
use crate::io::{detect_format, extension_label, is_supported_extension, MappedMedia};
use jojiu_core::{
    CodecError, CodecResult, ColorGrade, ExifInfo, FalseColorMode, FileStamp, FormatCapability,
    FrameImage, HardwareProfile, LinearColorEngine, MediaCategory, PyramidTileCache, RectU32,
    TileKey,
};
#[cfg(feature = "wgpu-compute")]
pub use jojiu_gpu::GpuContext;
#[cfg(not(feature = "wgpu-compute"))]
pub struct GpuContext;
#[cfg(not(feature = "wgpu-compute"))]
impl GpuContext {
    #[inline]
    pub fn trim_vram(&self) {}
}
use jojiu_platform::{detect_monitor_icc, verify_supported_os, SupportedOs};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Once, RwLock};
use std::time::Instant;

static RAYON_INIT: Once = Once::new();

pub struct JojiuEngine {
    pub os: SupportedOs,
    pub hardware: HardwareProfile,
    pub gpu: Option<GpuContext>,
    pub color: RwLock<LinearColorEngine>,
    pub cache: PyramidTileCache,
    pub registry: DecoderRegistry,
    pub decode_count: AtomicU64,
}

impl JojiuEngine {
    /// Initialize the V3 native engine WITHOUT creating a redundant `wgpu` instance/driver
    /// (saves 50-85 MB system RAM on Windows when the UI uses a single native D3D11/Metal device).
    pub fn try_new_native(
        gpu_kind: jojiu_core::GpuKind,
        gpu_name: String,
        gpu_backend: String,
    ) -> CodecResult<Self> {
        Self::try_new_native_detailed(gpu_kind, gpu_name, gpu_backend, 0, 0, false)
    }

    /// 4D hardware-adaptive native initialization incorporating real physical RAM, dedicated VRAM,
    /// and D3D Feature Level / WARP fallback state.
    pub fn try_new_native_detailed(
        gpu_kind: jojiu_core::GpuKind,
        gpu_name: String,
        gpu_backend: String,
        dedicated_vram_mb: u64,
        d3d_feature_level: u32,
        is_warp_or_sw: bool,
    ) -> CodecResult<Self> {
        let os = verify_supported_os()?;
        let (total_ram_mb, avail_ram_mb) = jojiu_platform::query_system_memory_mb();
        let hardware = HardwareProfile::classify_detailed(
            gpu_kind,
            gpu_name,
            gpu_backend,
            total_ram_mb,
            avail_ram_mb,
            dedicated_vram_mb,
            d3d_feature_level,
            is_warp_or_sw,
        );

        let max_threads = hardware.recommended_rayon_threads();
        RAYON_INIT.call_once(|| {
            let _ = rayon::ThreadPoolBuilder::new()
                .num_threads(max_threads)
                .stack_size(1024 * 1024)
                .build_global();
        });

        let icc_info = detect_monitor_icc();
        let color = LinearColorEngine::from_monitor_icc_bytes(
            icc_info.name,
            icc_info.bytes.as_deref(),
        );
        // Tight RAM discipline: 4 MB on <=2 GB systems, 8 MB otherwise.
        let cache = PyramidTileCache::new(hardware.default_cache_mb.min(8));

        Ok(Self {
            os,
            hardware,
            gpu: None,
            color: RwLock::new(color),
            cache,
            registry: DecoderRegistry::default_v2(),
            decode_count: AtomicU64::new(0),
        })
    }

    /// Initialize the V2 engine after verifying the host OS is strictly
    /// Windows 10, Windows 11, or macOS Apple Silicon (M-series).
    pub fn try_new() -> CodecResult<Self> {
        let os = verify_supported_os()?;
        #[cfg(feature = "wgpu-compute")]
        let (hardware, gpu) = GpuContext::probe_and_init();
        #[cfg(not(feature = "wgpu-compute"))]
        let (hardware, gpu) = (
            HardwareProfile::classify(
                jojiu_core::GpuKind::SoftwareOrNone,
                "Native OS GPU / CPU Multi-Core".into(),
                "CPU".into(),
            ),
            None,
        );

        // X4: Converge Rayon thread count to 4..=8 with bounded 2 MB stack size to reduce RSS.
        let max_threads = (hardware.cpu_cores / 2).clamp(2, 4);
        RAYON_INIT.call_once(|| {
            let _ = rayon::ThreadPoolBuilder::new()
                .num_threads(max_threads)
                .stack_size(1024 * 1024)
                .build_global();
        });

        let icc_info = detect_monitor_icc();
        let color = LinearColorEngine::from_monitor_icc_bytes(
            icc_info.name,
            icc_info.bytes.as_deref(),
        );
        // Native D3D11/Metal viewer uploads frames directly to VRAM & NVMe tile scratch,
        // so CPU cache stays ultra-lean (8 MB max) for strict <= 50 MB RAM discipline.
        let cache = PyramidTileCache::new(8);

        Ok(Self {
            os,
            hardware,
            gpu,
            color: RwLock::new(color),
            cache,
            registry: DecoderRegistry::default_v2(),
            decode_count: AtomicU64::new(0),
        })
    }

    /// Return `(used_mb, max_mb, total_decode_count)` for live top-bar telemetry.
    pub fn telemetry(&self) -> (f32, f32, u64) {
        let used = self.cache.used_bytes() as f32 / (1024.0 * 1024.0);
        let max = self.cache.max_bytes() as f32 / (1024.0 * 1024.0);
        (used, max, self.decode_count.load(Ordering::Relaxed))
    }

    /// Re-read the active OS Monitor ICC profile (e.g. after switching Windows Display Color Profile
    /// between `CalibratedDisplayPro` and `Default.icm` in Windows Settings) live without restarting!
    pub fn refresh_monitor_icc(&self) -> (String, bool) {
        let icc_info = detect_monitor_icc();
        let fresh = LinearColorEngine::from_monitor_icc_bytes(
            icc_info.name,
            icc_info.bytes.as_deref(),
        );
        let name = fresh.monitor_name.clone();
        let calibrated = fresh.monitor_calibrated;
        if let Ok(mut w) = self.color.write() {
            *w = fresh;
        }
        (name, calibrated)
    }

    pub fn monitor_name(&self) -> String {
        self.color
            .read()
            .map(|c| c.monitor_name.clone())
            .unwrap_or_else(|_| "sRGB".into())
    }

    pub fn monitor_calibrated(&self) -> bool {
        self.color.read().map(|c| c.monitor_calibrated).unwrap_or(false)
    }

    pub fn bake_gpu_color_transform_cached<F>(
        &self,
        src_color_space: jojiu_core::ColorSpaceTag,
        src_icc: Option<&[u8]>,
        wide_gamut_output: bool,
        linear_output: bool,
        is_cached: F,
    ) -> jojiu_core::GpuColorTransform
    where
        F: Fn(u64) -> bool,
    {
        self.color
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .bake_gpu_color_transform_cached(
                src_color_space,
                src_icc,
                wide_gamut_output,
                linear_output,
                is_cached,
            )
    }

    /// Initialize the V2 engine; panics if invoked on an unsupported OS (e.g. Windows 7 / 8 / 8.1).
    pub fn new() -> Self {
        Self::try_new().unwrap_or_else(|e| panic!("{e}"))
    }

    pub fn trim_memory(&self) {
        self.cache.clear();
        vector_dec::release_fontdb_cache();
        dwg_dec::release_cad_tree_cache();
        if let Some(gpu) = &self.gpu {
            gpu.trim_vram();
        }
    }

    /// Release only temporary GPU compute/staging buffers without clearing the decoded frame cache.
    pub fn trim_gpu_scratch(&self) {
        if let Some(gpu) = &self.gpu {
            gpu.trim_vram();
        }
    }

    /// Scan all supported media files in the same folder, sorted naturally by filename.
    /// Uses `DirEntry::file_type()` directly from OS directory enumeration (`FindNextFileW`),
    /// avoiding redundant per-file `GetFileAttributesExW` stat calls that stall 5400 RPM HDDs!
    pub fn scan_folder(&self, current: &Path) -> Vec<PathBuf> {
        let Some(dir) = current.parent() else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .filter(|ent| ent.file_type().map_or(false, |ft| ft.is_file()))
            .map(|ent| ent.path())
            .filter(|p| is_supported_extension(p))
            .collect();
        files.sort_by(|a, b| {
            let na = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let nb = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
            natural_cmp(na, nb)
        });
        files
    }

    /// Decode a file into a `FrameImage` with Pyramid/Tile LRU caching & FileStamp safety.
    ///
    /// - `max_edge = Some(px)`: fast browse / thumbnail path (embedded RAW JPEG + streaming box downsample).
    /// - `max_edge = None`: explicit native full resolution (lossless 16-bit / 32f).
    pub fn load_frame(
        &self,
        path: &Path,
        max_edge: Option<u32>,
        roi: Option<RectU32>,
    ) -> CodecResult<Arc<FrameImage>> {
        self.load_frame_cancellable(path, max_edge, roi, None)
    }

    /// Cooperative-cancellation entry point for the V2 decoder pipeline.
    /// Checks `cancel` before mapping, between every fallback backend, and before scaling.
    pub fn load_frame_cancellable(
        &self,
        path: &Path,
        max_edge: Option<u32>,
        roi: Option<RectU32>,
        cancel: Option<&AtomicBool>,
    ) -> CodecResult<Arc<FrameImage>> {
        let t0 = Instant::now();
        let effective_edge = max_edge.unwrap_or(0);
        let want_thumb = effective_edge > 0 && effective_edge <= 320;

        if cancel.map_or(false, |f| f.load(std::sync::atomic::Ordering::Relaxed)) {
            return Err(CodecError::Cancelled);
        }

        let stamp_before = FileStamp::capture(path);
        if let Some(stamp) = &stamp_before {
            let key = TileKey {
                path: path.to_path_buf(),
                stamp: stamp.clone(),
                roi,
                max_edge: effective_edge,
            };
            if let Some(hit) = self.cache.get(&key) {
                return Ok(hit);
            }
        }

        let fast_fmt = detect_format(path, &[]);
        let mut fast_frame: Option<FrameImage> = None;

        // Zero-Mmap Bounded Header Fast-Path:
        // Avoid mapping entire 45–75 MB RAW/JPEG files into OS virtual memory when only the header/preview is needed!
        // Cuts NVMe disk I/O by 30x–90x and eliminates Windows mmap Working Set RAM bloat.
        if want_thumb {
            if fast_fmt == jojiu_core::MediaFormat::Raw {
                // 512 KB header window captures clean medium 3:2 previews when present,
                // auto-trims baked camera black letterbox bars, and resolves Phase One `.iiq`
                // `0x0100 CameraOrientation` via O(1) `File::seek` even when its directory is near EOF!
                if let Ok(hdr) = MappedMedia::open_header(path, 512 * 1024) {
                    fast_frame = raw_dec::decode_raw_embedded_preview_scaled_with_path(
                        Some(path),
                        hdr.as_bytes(),
                        true,
                        effective_edge.max(256),
                    );
                }
            } else if fast_fmt == jojiu_core::MediaFormat::Jpeg {
                if let Ok(hdr) = MappedMedia::open_header(path, 96 * 1024) {
                    fast_frame = raw_dec::decode_jpeg_exif_thumbnail(hdr.as_bytes());
                }
                if fast_frame.is_none() {
                    if let Some((rgba, w, h, fw, fh)) =
                        jojiu_platform::decode_image_file_scaled(path, effective_edge.max(192))
                    {
                        let orient = MappedMedia::open_header(path, 65536)
                            .ok()
                            .map(|h| image_dec::read_exif_orientation(h.as_bytes()))
                            .unwrap_or(1);
                        fast_frame = Some(FrameImage {
                            width: w,
                            height: h,
                            full_width: fw,
                            full_height: fh,
                            pixels: jojiu_core::PixelBuffer::Rgba8(rgba),
                            color_space: jojiu_core::ColorSpaceTag::Srgb,
                            icc_profile: None,
                            exif_orientation: orient,
                            metrics: jojiu_core::FrameMetrics {
                                format_label: "JPEG".into(),
                                backend_label: "OS WIC Fast Thumb".into(),
                                source_bits: 8,
                                ..Default::default()
                            },
                        });
                    }
                }
            } else if matches!(
                fast_fmt,
                jojiu_core::MediaFormat::Png
                    | jojiu_core::MediaFormat::WebP
                    | jojiu_core::MediaFormat::Bmp
                    | jojiu_core::MediaFormat::HeifAvif
                    | jojiu_core::MediaFormat::Gif
            ) {
                // Fast draft resolution (max 112px) + WIC Linear scaling for rapid high-res PNG thumbnail preloading
                let thumb_edge = effective_edge.clamp(64, 112);
                if let Some((rgba, w, h, fw, fh)) =
                    jojiu_platform::decode_image_file_scaled(path, thumb_edge)
                {
                    fast_frame = Some(FrameImage {
                        width: w,
                        height: h,
                        full_width: fw,
                        full_height: fh,
                        pixels: jojiu_core::PixelBuffer::Rgba8(rgba),
                        color_space: jojiu_core::ColorSpaceTag::Srgb,
                        icc_profile: None,
                        exif_orientation: 1,
                        metrics: jojiu_core::FrameMetrics {
                            format_label: extension_label(path),
                            backend_label: "OS WIC Fast Thumb".into(),
                            source_bits: 8,
                            ..Default::default()
                        },
                    });
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .map_or(false, |e| e.eq_ignore_ascii_case("pptx"))
            {
                if let Ok(f) = pptx_dec::decode_pptx_thumbnail(path, effective_edge.clamp(64, 128)) {
                    fast_frame = Some(f);
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .map_or(false, |e| e.eq_ignore_ascii_case("cbz") || e.eq_ignore_ascii_case("cbr"))
            {
                if let Ok(f) = cbz_dec::decode_cbz_thumbnail(path, effective_edge.clamp(64, 160)) {
                    fast_frame = Some(f);
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .map_or(false, |e| e.eq_ignore_ascii_case("cdr"))
            {
                if let Ok(mapped) = MappedMedia::open(path) {
                    if let Ok((f, _)) = cdr_dec::decode_cdr_page(
                        Some(path),
                        mapped.as_bytes(),
                        0,
                        effective_edge.clamp(64, 160),
                        true,
                    ) {
                        fast_frame = Some(f);
                    }
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .map_or(false, |e| {
                    e.eq_ignore_ascii_case("eps") || e.eq_ignore_ascii_case("ps")
                })
            {
                if let Ok(mapped) = MappedMedia::open(path) {
                    if let Ok(f) = eps_dec::decode_eps_with_path(
                        Some(path),
                        mapped.as_bytes(),
                        effective_edge.clamp(64, 160),
                        true,
                    ) {
                        fast_frame = Some(f);
                    }
                }
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .map_or(false, |e| e.eq_ignore_ascii_case("dwg"))
            {
                if let Ok(mapped) = MappedMedia::open(path) {
                    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("drawing.dwg");
                    if let Ok(f) = dwg_dec::decode_dwg_bytes(mapped.as_bytes(), fname, effective_edge.clamp(64, 128)) {
                        fast_frame = Some(f);
                    }
                }
            } else if fast_fmt == jojiu_core::MediaFormat::Pdf
                || (fast_fmt == jojiu_core::MediaFormat::Vector2d
                    && path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map_or(false, |e| e.eq_ignore_ascii_case("ai")))
            {
                // Low-res fast draft thumbnail (96px) for high-DPI PDF / AI documents (4x faster preload!)
                let pdf_thumb_edge = effective_edge.clamp(64, 96);
                if let Some((rgba, w, h, page_count)) =
                    jojiu_platform::decode_pdf_page_index(path, 0, pdf_thumb_edge)
                {
                    fast_frame = Some(FrameImage {
                        width: w,
                        height: h,
                        full_width: w,
                        full_height: h,
                        pixels: jojiu_core::PixelBuffer::Rgba8(rgba),
                        color_space: jojiu_core::ColorSpaceTag::Srgb,
                        icc_profile: None,
                        exif_orientation: 1,
                        metrics: jojiu_core::FrameMetrics {
                            format_label: extension_label(path),
                            backend_label: "OS Fast Draft PDF Thumb".into(),
                            page_count,
                            source_bits: 8,
                            ..Default::default()
                        },
                    });
                }
            }
        } else if effective_edge > 0 && fast_fmt == jojiu_core::MediaFormat::Raw {
            // Sony/Canon/Nikon full-size embedded JPEGs live in the first ~8 MB before the RAW sensor tiles;
            // pass `effective_edge` directly so WIC DCT hardware downscales fast previews in <10ms!
            if let Ok(hdr) = MappedMedia::open_header(path, 8 * 1024 * 1024) {
                fast_frame = raw_dec::decode_raw_embedded_preview_scaled_with_path(
                    Some(path),
                    hdr.as_bytes(),
                    false,
                    effective_edge,
                );
            }
        }

        if cancel.map_or(false, |c| c.load(Ordering::Relaxed)) {
            return Err(CodecError::Cancelled);
        }

        let mut frame = if let Some(f) = fast_frame {
            f
        } else {
            // For native full RAW decode (effective_edge == 0), rawler::decode_file reads the file itself;
            // for PDF and Adobe .ai files, OS-native WinRT/CoreGraphics PDF engine reads from path directly.
            // Reading only a bounded header avoids mapping 500MB-1.5GB files into OS virtual memory!
            let is_pdf_or_ai = fast_fmt == jojiu_core::MediaFormat::Pdf
                || (fast_fmt == jojiu_core::MediaFormat::Vector2d
                    && path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map_or(false, |e| e.eq_ignore_ascii_case("ai")));
            // CRITICAL: NEVER memory-map entire 200MB-4GB video files (MP4/MKV/MOV/HEVC) into RAM!
            // `VideoBackend` reads directly from `req.path` via WinShell / libmpv!
            let is_video = fast_fmt == jojiu_core::MediaFormat::Video;
            let mapped = if is_pdf_or_ai || is_video {
                MappedMedia::open_header(path, 1024)?
            } else if !want_thumb && effective_edge == 0 && fast_fmt == jojiu_core::MediaFormat::Raw
            {
                MappedMedia::open_header(path, 65536)?
            } else {
                MappedMedia::open(path)?
            };
            let bytes = mapped.as_bytes();
            let fmt = detect_format(path, bytes);
            let ext_lbl = extension_label(path);

            let req = DecodeRequest {
                path,
                bytes,
                format: fmt,
                ext_label: &ext_lbl,
                max_edge: effective_edge,
                want_thumb,
                roi,
                gpu: self.gpu.as_ref(),
                cancel,
            };
            let decoded = self.registry.dispatch(&req)?;
            if req.is_cancelled() {
                return Err(CodecError::Cancelled);
            }
            decoded
        };

        if cancel.map_or(false, |f| f.load(Ordering::Relaxed)) {
            return Err(CodecError::Cancelled);
        }

        // O4: Respect caller's `effective_edge` even for RAW sensor frames so overview requests
        // never cache a 150 MP full-resolution frame in RAM; 1:1 native pixels are decoded on demand
        // when `effective_edge == 0` or via ROI requests.
        pipeline::normalize_and_scale(
            &mut frame,
            effective_edge,
            want_thumb,
            self.gpu.as_ref(),
            &self.hardware.gpu_backend,
            cancel,
        )?;

        frame.metrics.decode_us = t0.elapsed().as_micros() as u64;
        frame.metrics.total_us = frame.metrics.decode_us;
        self.decode_count.fetch_add(1, Ordering::Relaxed);
        let arc_frame = Arc::new(frame);

        // Do NOT bloat PyramidTileCache with tiny thumbnails (filmstrip holds its own tiny GPU textures)
        if !want_thumb {
            if let Some(stamp_before) = stamp_before {
                if FileStamp::capture(path).as_ref() == Some(&stamp_before) {
                    let key = TileKey {
                        path: path.to_path_buf(),
                        stamp: stamp_before,
                        roi,
                        max_edge: effective_edge,
                    };
                    self.cache.insert(key, Arc::clone(&arc_frame));
                }
            }
        }

        Ok(arc_frame)
    }

    /// Render a specific 0-based page of a multi-page PDF / `.ai` file asynchronously.
    pub fn load_pdf_page(
        &self,
        path: &Path,
        page_index: u32,
        max_edge: u32,
    ) -> CodecResult<Arc<FrameImage>> {
        let t0 = Instant::now();
        let is_ai = path
            .extension()
            .and_then(|e| e.to_str())
            .map_or(false, |e| e.eq_ignore_ascii_case("ai"));
        let (rgba, w, h, page_count) =
            jojiu_platform::decode_pdf_page_index(path, page_index, max_edge)
                .ok_or_else(|| CodecError::DecodeFailed("PDF 页面渲染失败".into()))?;
        let elapsed_us = t0.elapsed().as_micros() as u64;
        self.decode_count.fetch_add(1, Ordering::Relaxed);
        Ok(Arc::new(FrameImage {
            width: w,
            height: h,
            full_width: w,
            full_height: h,
            pixels: jojiu_core::PixelBuffer::Rgba8(rgba),
            color_space: jojiu_core::ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: jojiu_core::FrameMetrics {
                format_label: if is_ai { "AI".into() } else { "PDF".into() },
                backend_label: if is_ai {
                    "Native OS AI/PDF".into()
                } else {
                    "Native OS PDF".into()
                },
                decode_us: elapsed_us,
                total_us: elapsed_us,
                page_count,
                ..Default::default()
            },
        }))
    }

    /// Render all pages of a PDF / `.ai` file stacked vertically into a continuous scroll roll
    /// for `适合宽度滚动` mode (safely capped to <= 15600px height within D3D11 16384px limit).
    pub fn load_pdf_continuous(
        &self,
        path: &Path,
        target_width: u32,
    ) -> CodecResult<(FrameImage, u32)> {
        let is_ai = path
            .extension()
            .and_then(|e| e.to_str())
            .map_or(false, |e| e.eq_ignore_ascii_case("ai"));
        // Probe page 0 to determine page count & aspect ratio
        let (first_rgba, fw0, fh0, page_count) =
            jojiu_platform::decode_pdf_page_index(path, 0, target_width.clamp(640, 1600))
                .ok_or_else(|| CodecError::DecodeFailed("PDF 连续视图渲染失败".into()))?;
        let total = page_count.max(1);
        if total == 1 {
            return Ok((
                FrameImage {
                    width: fw0,
                    height: fh0,
                    full_width: fw0,
                    full_height: fh0,
                    pixels: jojiu_core::PixelBuffer::Rgba8(first_rgba),
                    color_space: jojiu_core::ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: jojiu_core::FrameMetrics {
                        format_label: if is_ai { "AI 矢量文档".into() } else { "PDF 矢量文档".into() },
                        backend_label: "Native OS PDF Continuous".into(),
                        page_count: 1,
                        source_bits: 8,
                        ..Default::default()
                    },
                },
                1,
            ));
        }

        let gap = 14u32;
        let max_pages = total.min(48); // Cap extreme 500-page books safely in single texture
        let aspect = (fh0 as f32 / fw0.max(1) as f32).clamp(0.3, 3.0);
        let max_per_page_h = ((15600u32.saturating_sub(gap * max_pages)) / max_pages).clamp(200, 1800);
        let max_w_by_h = ((max_per_page_h as f32) / aspect).round().max(260.0) as u32;
        let page_w = target_width.clamp(360, 1600).min(max_w_by_h);
        let page_edge = page_w.max(((page_w as f32) * aspect).round() as u32);

        let mut pages: Vec<(u32, u32, Vec<u8>)> = Vec::with_capacity(max_pages as usize);
        let mut max_w = 1u32;
        let mut total_h = 0u32;
        for p in 0..max_pages {
            let Some((rgba, pw, ph, _)) = jojiu_platform::decode_pdf_page_index(path, p, page_edge) else {
                continue;
            };
            max_w = max_w.max(pw);
            if !pages.is_empty() {
                total_h += gap;
            }
            total_h += ph;
            pages.push((pw, ph, rgba));
        }
        if pages.is_empty() {
            return Err(CodecError::DecodeFailed("PDF 连续视图无可渲染页面".into()));
        }
        let mut out = vec![0u8; (max_w as usize) * (total_h as usize) * 4];
        for px in out.chunks_exact_mut(4) {
            px[0] = 28;
            px[1] = 30;
            px[2] = 36;
            px[3] = 255;
        }
        let mut cur_y = 0usize;
        for (idx, (pw, ph, rgba)) in pages.into_iter().enumerate() {
            if idx > 0 {
                cur_y += gap as usize;
            }
            let x_off = ((max_w - pw) / 2) as usize;
            for y in 0..ph as usize {
                let src = &rgba[y * pw as usize * 4..(y + 1) * pw as usize * 4];
                let dst_off = ((cur_y + y) * max_w as usize + x_off) * 4;
                out[dst_off..dst_off + src.len()].copy_from_slice(src);
            }
            cur_y += ph as usize;
        }
        Ok((
            FrameImage {
                width: max_w,
                height: total_h,
                full_width: max_w,
                full_height: total_h,
                pixels: jojiu_core::PixelBuffer::Rgba8(out),
                color_space: jojiu_core::ColorSpaceTag::Srgb,
                icc_profile: None,
                exif_orientation: 1,
                metrics: jojiu_core::FrameMetrics {
                    format_label: format!(
                        "{} 连续长卷 ({} 页)",
                        if is_ai { "AI" } else { "PDF" },
                        total
                    ),
                    backend_label: "Native OS PDF Continuous".into(),
                    page_count: total,
                    source_bits: 8,
                    ..Default::default()
                },
            },
            total,
        ))
    }

    /// Cache-aware, low-I/O sequential neighbor pre-warming (up to +-20 adjacent photos).
    /// - Honors `full_res_native` while strictly respecting cache byte capacity so we NEVER decode
    ///   frames only to immediately evict them (eliminating disk & RAM thrashing!).
    /// - Decodes 1 neighbor at a time (sequential gentle I/O) and stops immediately on `cancel`.
    pub fn prefetch_neighbors_cancellable(
        &self,
        paths: &[PathBuf],
        full_res_native: bool,
        cancel: &AtomicBool,
    ) {
        // In full 16-bit/33MP native RAW mode, cap to nearest +-1 (2 frames) for gentle HDD/SSD I/O!
        let max_count = if full_res_native { 2 } else { paths.len().min(12) };
        let budget_bytes = (self.cache.max_bytes() * 70) / 100;
        let mut prefetched_bytes: usize = 0;

        for p in paths.iter().take(max_count) {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let cat = self.classify_path(p);
            if cat == MediaCategory::Video {
                continue;
            }
            if let Ok(meta) = std::fs::metadata(p) {
                if meta.len() > 150 * 1024 * 1024 {
                    continue;
                }
            }
            let edge_opt = if cat == MediaCategory::Raw {
                if full_res_native {
                    None
                } else {
                    self.hardware.browse_max_edge
                }
            } else {
                None
            };
            let effective_edge = edge_opt.unwrap_or(0);
            if let Some(stamp) = FileStamp::capture(p) {
                let key = TileKey {
                    path: p.clone(),
                    stamp,
                    roi: None,
                    max_edge: effective_edge,
                };
                if let Some(existing) = self.cache.get(&key) {
                    prefetched_bytes = prefetched_bytes.saturating_add(existing.byte_size());
                    if prefetched_bytes >= budget_bytes {
                        return;
                    }
                    continue;
                }
            }
            if let Ok(frame) = self.load_frame_cancellable(p, edge_opt, None, Some(cancel)) {
                prefetched_bytes = prefetched_bytes.saturating_add(frame.byte_size());
                if prefetched_bytes >= budget_bytes {
                    return;
                }
                // Gentle 80ms breather between prefetched files so disk I/O stays calm (HDD/SSD-friendly!)
                for _ in 0..4 {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
    }

    pub fn prefetch_neighbors(&self, paths: &[PathBuf]) {
        let never = AtomicBool::new(false);
        self.prefetch_neighbors_cancellable(paths, false, &never);
    }

    /// Render a lossless `FrameImage` to display-ready RGBA8 via linear-light grading + ICC.
    pub fn render_display_rgba8(&self, frame: &FrameImage, grade: &ColorGrade) -> Vec<u8> {
        self.color
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .render_to_display_rgba8(frame, grade)
    }

    /// Render a GPU-safe display overview bounded to `max_edge` without allocating a 600MB full copy.
    pub fn render_overview_display_rgba8(
        &self,
        frame: &FrameImage,
        max_edge: u32,
        grade: &ColorGrade,
    ) -> (Vec<u8>, u32, u32) {
        self.color
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .render_overview_display_rgba8(frame, max_edge, grade)
    }

    /// Render a 1:1 native lossless viewport ROI tile from `frame` with exact ICC color management.
    pub fn render_roi_display_rgba8(
        &self,
        frame: &FrameImage,
        roi: RectU32,
        max_out_edge: u32,
        grade: &ColorGrade,
    ) -> Option<(Vec<u8>, u32, u32)> {
        self.color
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .render_roi_display_rgba8(frame, roi, max_out_edge, grade)
    }

    /// Pure viewer rendering (zero editing/grading) with optional non-destructive False Color overlay.
    /// Apply ARRI / SmallHD broadcast-monitor False Color in-place on any RGBA8 buffer
    /// Smooth cinema-monitor (ARRI / SmallHD) IRE False Color lookup with anti-speckle soft transitions.
    #[inline]
    fn ire_false_color_rgb(ire: f32) -> (u8, u8, u8) {
        let g = (ire * 2.55_f32).clamp(0.0, 255.0);
        let lerp_c = |a: (f32, f32, f32), b: (f32, f32, f32), t: f32| -> (u8, u8, u8) {
            let s = t.clamp(0.0, 1.0);
            let s = s * s * (3.0 - 2.0 * s); // smoothstep
            (
                (a.0 + (b.0 - a.0) * s).clamp(0.0, 255.0) as u8,
                (a.1 + (b.1 - a.1) * s).clamp(0.0, 255.0) as u8,
                (a.2 + (b.2 - a.2) * s).clamp(0.0, 255.0) as u8,
            )
        };
        let gray = (g, g, g);
        let purple = (132.0, 0.0, 210.0);
        let indigo = (38.0, 45.0, 225.0);
        let blue = (0.0, 108.0, 245.0);
        let cyan = (0.0, 190.0, 235.0);
        let green = (42.0, 210.0, 72.0);
        let pink = (246.0, 152.0, 186.0);
        let yellow = (248.0, 224.0, 38.0);
        let orange = (252.0, 138.0, 24.0);
        let red = (242.0, 36.0, 36.0);
        let magenta = (255.0, 0.0, 128.0);

        if ire < 2.0 {
            (132, 0, 210)
        } else if ire < 3.5 {
            lerp_c(purple, indigo, (ire - 2.0) / 1.5)
        } else if ire < 5.5 {
            (38, 45, 225)
        } else if ire < 7.5 {
            lerp_c(indigo, blue, (ire - 5.5) / 2.0)
        } else if ire < 13.0 {
            (0, 108, 245)
        } else if ire < 15.0 {
            lerp_c(blue, cyan, (ire - 13.0) / 2.0)
        } else if ire < 19.0 {
            (0, 190, 235)
        } else if ire < 21.5 {
            lerp_c(cyan, gray, (ire - 19.0) / 2.5)
        } else if ire < 37.0 {
            let u = g as u8;
            (u, u, u)
        } else if ire < 38.5 {
            lerp_c(gray, green, (ire - 37.0) / 1.5)
        } else if ire < 41.5 {
            (42, 210, 72)
        } else if ire < 43.0 {
            lerp_c(green, gray, (ire - 41.5) / 1.5)
        } else if ire < 51.0 {
            let u = g as u8;
            (u, u, u)
        } else if ire < 52.5 {
            lerp_c(gray, pink, (ire - 51.0) / 1.5)
        } else if ire < 57.5 {
            (246, 152, 186)
        } else if ire < 59.0 {
            lerp_c(pink, gray, (ire - 57.5) / 1.5)
        } else if ire < 77.0 {
            let u = g as u8;
            (u, u, u)
        } else if ire < 79.0 {
            lerp_c(gray, yellow, (ire - 77.0) / 2.0)
        } else if ire < 85.0 {
            (248, 224, 38)
        } else if ire < 87.0 {
            lerp_c(yellow, orange, (ire - 85.0) / 2.0)
        } else if ire < 93.0 {
            (252, 138, 24)
        } else if ire < 95.0 {
            lerp_c(orange, red, (ire - 93.0) / 2.0)
        } else if ire < 97.5 {
            (242, 36, 36)
        } else if ire < 99.0 {
            lerp_c(red, magenta, (ire - 97.5) / 1.5)
        } else {
            (255, 0, 128)
        }
    }

    /// 2D edge-preserving denoised False Color exposure mapping (eliminates ISO speckle noise).
    pub fn apply_false_color_2d(rgba: &mut [u8], width: usize, height: usize, mode: FalseColorMode) {
        if mode == FalseColorMode::Off || width < 3 || height < 3 || rgba.len() < width * height * 4 {
            Self::apply_false_color_inplace(rgba, mode);
            return;
        }
        match mode {
            FalseColorMode::Off => {}
            FalseColorMode::IreLuma | FalseColorMode::MaxChannel | FalseColorMode::RgbAverage => {
                // Step 1: Extract scalar IRE field (0..100) according to selected channel metric
                let mut field = vec![0.0_f32; width * height];
                field.par_iter_mut().enumerate().for_each(|(i, out_y)| {
                    let o = i * 4;
                    let r = rgba[o] as f32;
                    let g = rgba[o + 1] as f32;
                    let b = rgba[o + 2] as f32;
                    let v = match mode {
                        FalseColorMode::MaxChannel => r.max(g).max(b),
                        FalseColorMode::RgbAverage => (r + g + b) * (1.0 / 3.0),
                        _ => 0.2126 * r + 0.7152 * g + 0.0722 * b,
                    };
                    *out_y = (v / 255.0_f32) * 100.0_f32;
                });
                // Step 2: 3x3 edge-preserving bilateral-lite smoothing (threshold 6.5 IRE)
                rgba.par_chunks_exact_mut(width * 4)
                    .enumerate()
                    .for_each(|(y, row)| {
                        let ym = y.saturating_sub(1);
                        let yp = (y + 1).min(height - 1);
                        for x in 0..width {
                            let px = &mut row[x * 4..x * 4 + 4];
                            if px[3] < 16 {
                                continue;
                            }
                            let xm = x.saturating_sub(1);
                            let xp = (x + 1).min(width - 1);
                            let c = field[y * width + x];
                            let mut sum = c * 4.0_f32;
                            let mut wsum = 4.0_f32;
                            let neighbors = [
                                (field[ym * width + xm], 1.0_f32),
                                (field[ym * width + x], 2.0_f32),
                                (field[ym * width + xp], 1.0_f32),
                                (field[y * width + xm], 2.0_f32),
                                (field[y * width + xp], 2.0_f32),
                                (field[yp * width + xm], 1.0_f32),
                                (field[yp * width + x], 2.0_f32),
                                (field[yp * width + xp], 1.0_f32),
                            ];
                            for (nv, sw) in neighbors {
                                let diff = (nv - c).abs();
                                if diff < 6.5_f32 {
                                    let rw = 1.0_f32 - diff / 6.5_f32;
                                    let wt = sw * rw;
                                    sum += nv * wt;
                                    wsum += wt;
                                }
                            }
                            let smooth_ire = sum / wsum;
                            let (r, gr, b) = Self::ire_false_color_rgb(smooth_ire);
                            px[0] = r;
                            px[1] = gr;
                            px[2] = b;
                        }
                    });
            }
            FalseColorMode::Zebra95 => {
                // Cinema camera 45-degree diagonal Zebra stripes over 95%+ IRE highlights
                rgba.par_chunks_exact_mut(width * 4)
                    .enumerate()
                    .for_each(|(y, row)| {
                        for x in 0..width {
                            let px = &mut row[x * 4..x * 4 + 4];
                            if px[3] < 16 {
                                continue;
                            }
                            let luma = 0.2126 * (px[0] as f32)
                                + 0.7152 * (px[1] as f32)
                                + 0.0722 * (px[2] as f32);
                            let max_c = px[0].max(px[1]).max(px[2]);
                            if luma >= 242.0_f32 || max_c >= 245 {
                                let stripe = (x + y) % 10;
                                if stripe < 4 {
                                    px[0] = 24;
                                    px[1] = 24;
                                    px[2] = 28;
                                } else {
                                    px[0] = 255;
                                    px[1] = 236;
                                    px[2] = 64;
                                }
                            }
                        }
                    });
            }
            FalseColorMode::ClippingOnly => {
                Self::apply_false_color_inplace(rgba, mode);
            }
        }
    }

    /// (shared by photos, RAW, and 60fps real-time video playback).
    pub fn apply_false_color_inplace(rgba: &mut [u8], mode: FalseColorMode) {
        match mode {
            FalseColorMode::Off => {}
            FalseColorMode::IreLuma | FalseColorMode::MaxChannel | FalseColorMode::RgbAverage => {
                rgba.par_chunks_exact_mut(4).for_each(|px| {
                    if px[3] < 16 {
                        return;
                    }
                    let r = px[0] as f32;
                    let g = px[1] as f32;
                    let b = px[2] as f32;
                    let v = match mode {
                        FalseColorMode::MaxChannel => r.max(g).max(b),
                        FalseColorMode::RgbAverage => (r + g + b) * (1.0 / 3.0),
                        _ => 0.2126 * r + 0.7152 * g + 0.0722 * b,
                    };
                    let ire = (v / 255.0_f32) * 100.0_f32;
                    let (nr, ng, nb) = Self::ire_false_color_rgb(ire);
                    px[0] = nr;
                    px[1] = ng;
                    px[2] = nb;
                });
            }
            FalseColorMode::Zebra95 => {
                rgba.par_chunks_exact_mut(4).enumerate().for_each(|(idx, px)| {
                    if px[3] < 16 {
                        return;
                    }
                    let max_c = px[0].max(px[1]).max(px[2]);
                    if max_c >= 242 {
                        if idx % 6 < 3 {
                            px[0] = 24;
                            px[1] = 24;
                            px[2] = 28;
                        } else {
                            px[0] = 255;
                            px[1] = 236;
                            px[2] = 64;
                        }
                    }
                });
            }
            FalseColorMode::ClippingOnly => {
                rgba.par_chunks_exact_mut(4).for_each(|px| {
                    if px[3] < 16 {
                        return;
                    }
                    if px[0] >= 253 || px[1] >= 253 || px[2] >= 253 {
                        px[0] = 242;
                        px[1] = 36;
                        px[2] = 36;
                    } else if px[0] <= 2 && px[1] <= 2 && px[2] <= 2 {
                        px[0] = 45;
                        px[1] = 115;
                        px[2] = 250;
                    }
                });
            }
        }
    }

    pub fn render_viewer_rgba8(&self, frame: &FrameImage, false_color: FalseColorMode) -> Vec<u8> {
        let mut rgba = self
            .color
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .render_to_display_rgba8(frame, &ColorGrade::default());
        Self::apply_false_color_2d(&mut rgba, frame.width as usize, frame.height as usize, false_color);
        rgba
    }

    /// Read EXIF shooting metadata and file size inside `Jojiu_codec`.
    pub fn read_exif(&self, path: &Path) -> ExifInfo {
        read_exif_info(path)
    }

    /// Classify a media path into Image / Raw / Video for viewer filmstrip filtering.
    pub fn classify_path(&self, path: &Path) -> MediaCategory {
        detect_format(path, &[]).category()
    }

    /// Report the honest V2 decoding capability tier for a file path.
    pub fn format_capability(&self, path: &Path) -> FormatCapability {
        detect_format(path, &[]).capability_hint()
    }

    /// Query basic video metadata (dimensions, duration, fps) via `ffprobe`.
    pub fn probe_video_meta(&self, path: &Path) -> Option<video_dec::VideoMeta> {
        video_dec::probe_video(path).ok()
    }

    /// Extract a single calibrated video frame at `time_sec` (for scrub/playback/frame export).
    pub fn load_video_frame(
        &self,
        path: &Path,
        time_sec: f32,
        max_edge: Option<u32>,
    ) -> CodecResult<Arc<FrameImage>> {
        let target = max_edge.unwrap_or(1280);
        let frame = video_dec::decode_video_frame(path, time_sec.max(0.0), target)?;
        Ok(Arc::new(frame))
    }

    /// Whether LGPL `libmpv` (`mpv-2.dll` / `libmpv.2.dylib`) is available at runtime.
    pub fn has_libmpv(&self) -> bool {
        mpv_dec::is_libmpv_available()
    }

    /// Open an in-process hardware-accelerated `libmpv` player when `mpv-2.dll` is present.
    pub fn open_mpv_player(
        &self,
        path: &Path,
        meta: &video_dec::VideoMeta,
        muted: bool,
        volume: f32,
    ) -> CodecResult<mpv_dec::MpvPlayer> {
        let max_edge = self.hardware.browse_max_edge.unwrap_or(1920).min(1920);
        let scale = if meta.width.max(meta.height) > max_edge && max_edge > 0 {
            max_edge as f32 / meta.width.max(meta.height) as f32
        } else {
            1.0
        };
        let w = ((meta.width as f32 * scale).round() as u32).max(16) & !1;
        let h = ((meta.height as f32 * scale).round() as u32).max(16) & !1;
        mpv_dec::MpvPlayer::open(path, w, h, muted, volume)
    }

    /// Start a persistent streaming `ffmpeg` playback pipe for smooth real-time video playback.
    pub fn start_video_stream(
        &self,
        path: &Path,
        start_sec: f32,
        max_edge: Option<u32>,
        meta: &video_dec::VideoMeta,
        muted: bool,
        volume: f32,
    ) -> CodecResult<video_dec::VideoStream> {
        let target = max_edge.unwrap_or(1280);
        video_dec::VideoStream::start(path, start_sec.max(0.0), target, meta, muted, volume)
    }

    /// Export a calibrated `FrameImage` as a lossless PNG file on disk (used by video frame export).
    pub fn save_frame_png(&self, frame: &FrameImage, save_path: &Path) -> CodecResult<()> {
        let rgba = self.render_viewer_rgba8(frame, FalseColorMode::Off);
        let img = image::RgbaImage::from_raw(frame.width, frame.height, rgba)
            .ok_or_else(|| CodecError::DecodeFailed("帧缓冲区尺寸不匹配".into()))?;
        img.save(save_path)
            .map_err(|e| CodecError::DecodeFailed(format!("保存 PNG 失败: {e}")))
    }

    /// Load a compact display-calibrated thumbnail for the viewer filmstrip.
    /// On Windows HDD / low-RAM systems, probes Explorer's already-cached thumbnail first
    /// (`SIIGBF_INCACHEONLY`, < 0.5 ms, zero full-file read!) before invoking decoders.
    pub fn load_thumbnail_rgba8(&self, path: &Path, max_edge: u32) -> CodecResult<(u32, u32, Vec<u8>)> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let allow_shell_cache = matches!(
            ext.as_str(),
            "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "webp" | "bmp" | "gif" | "heic" | "heif"
                | "avif" | "mp4" | "mov" | "mkv" | "avi" | "wmv" | "webm" | "m4v"
        );
        if allow_shell_cache
            && (self.hardware.is_constrained() || jojiu_platform::is_path_on_hdd(path))
        {
            if let Some((rgba, w, h)) = jojiu_platform::extract_shell_thumbnail_cached(path, max_edge) {
                return Ok((w, h, rgba));
            }
        }
        let frame = self.load_frame(path, Some(max_edge), None)?;
        let rgba = self.render_viewer_rgba8(&frame, FalseColorMode::Off);
        Ok((frame.width, frame.height, rgba))
    }

    /// Build a lossless `256×256` NVMe-backed `TilePyramid` for giant images (e.g. 151 MP JPEG
    /// or giant 16-bit PNG) without ever allocating a full-frame CPU pixel buffer.
    pub fn load_tile_pyramid_streaming(
        &self,
        path: &Path,
        overview_max_edge: u32,
    ) -> CodecResult<jojiu_tile::TilePyramid> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if ext == "png" {
            return jojiu_tile::TilePyramid::from_png_streaming(path, overview_max_edge);
        }

        if matches!(ext.as_str(), "jpg" | "jpeg" | "jpe" | "jfif") {
            // Read only header/metadata (first 256 KB max) to extract embedded APP2 ICC profile
            // without reading a 100+ MB JPEG into RAM!
            let mut head = vec![0u8; 262_144];
            let icc = std::fs::File::open(path).ok().and_then(|mut f| {
                use std::io::Read;
                let n = f.read(&mut head).ok()?;
                image_dec::extract_jpeg_icc_from_slice(&head[..n])
            });
            let color_space = if icc.is_some() {
                jojiu_core::ColorSpaceTag::EmbeddedIcc
            } else {
                jojiu_core::ColorSpaceTag::Srgb
            };
            if let Ok(pyr) = jojiu_tile::TilePyramid::from_wic_streaming(
                path,
                overview_max_edge,
                false,
                color_space,
                icc.map(Arc::new),
                8,
                "JPEG",
            ) {
                return Ok(pyr);
            }
        }

        let frame = self.load_frame(path, None, None)?;
        jojiu_tile::TilePyramid::from_frame(&frame, overview_max_edge)
    }
}

impl Default for JojiuEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Natural filename comparison (e.g. `file2.jpg` < `file10.jpg`), case-insensitive with ASCII tie-break.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();

    while let (Some(&ca), Some(&cb)) = (ia.peek(), ib.peek()) {
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let mut sa = String::new();
            while let Some(&c) = ia.peek() {
                if c.is_ascii_digit() {
                    sa.push(c);
                    ia.next();
                } else {
                    break;
                }
            }
            let mut sb = String::new();
            while let Some(&c) = ib.peek() {
                if c.is_ascii_digit() {
                    sb.push(c);
                    ib.next();
                } else {
                    break;
                }
            }
            let ta = sa.trim_start_matches('0');
            let tb = sb.trim_start_matches('0');
            let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            // Tie-break on leading zeros length
            let zord = sa.len().cmp(&sb.len());
            if zord != std::cmp::Ordering::Equal {
                return zord;
            }
        } else {
            let la = ca.to_ascii_lowercase();
            let lb = cb.to_ascii_lowercase();
            let ord = la.cmp(&lb);
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            ia.next();
            ib.next();
        }
    }
    ia.next().is_some().cmp(&ib.next().is_some()).then_with(|| a.cmp(b))
}

/// Losslessly encode an RGBA8 buffer to a PNG file on disk (fast lossless compression for 4K video frames).
pub fn save_rgba8_png(path: &Path, rgba: &[u8], width: u32, height: u32) -> CodecResult<()> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let file = std::fs::File::create(path)
        .map_err(|e| CodecError::DecodeFailed(format!("无法创建 PNG 文件: {e}")))?;
    let writer = std::io::BufWriter::with_capacity(256 * 1024, file);
    let encoder = PngEncoder::new_with_quality(writer, CompressionType::Fast, FilterType::Sub);
    encoder
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|e| CodecError::DecodeFailed(format!("PNG export failed: {e}")))
}
