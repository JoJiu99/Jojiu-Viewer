//! V2 Modular Decoder Registry & Cooperative Cancellation Pipeline.
//!
//! Replaces the monolithic `match fmt` waterfall with a clean, priority-ordered
//! `DecoderBackend` registry so adding, reordering, or upgrading a format decoder
//! never requires editing `JojiuEngine::load_frame`.

use crate::{
    avif_dec, cbz_dec, cdr_dec, dwg_dec, eps_dec, fits_dec, image_dec, mesh3d_dec, pptx_dec,
    preview_dec, psb_dec, raw_dec, retro_anim_dec, tiff_stream, vector_dec, video_dec,
};
use jojiu_core::{CodecError, CodecResult, FrameImage, MediaFormat, RectU32};
use jojiu_platform::decode_platform_native;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Context passed to every `DecoderBackend` during a single decode attempt.
pub struct DecodeRequest<'a> {
    pub path: &'a Path,
    pub bytes: &'a [u8],
    pub format: MediaFormat,
    pub ext_label: &'a str,
    pub max_edge: u32,
    pub want_thumb: bool,
    pub roi: Option<RectU32>,
    pub gpu: Option<&'a crate::GpuContext>,
    pub cancel: Option<&'a AtomicBool>,
}

impl<'a> DecodeRequest<'a> {
    #[inline]
    pub fn is_cancelled(&self) -> bool {
        self.cancel
            .map(|flag| flag.load(Ordering::Relaxed))
            .unwrap_or(false)
    }

    #[inline]
    pub fn target_edge(&self, default_full: u32) -> u32 {
        if self.max_edge > 0 {
            self.max_edge
        } else {
            default_full
        }
    }
}

/// Unified pluggable backend contract for all `Jojiu_codec` decoders.
pub trait DecoderBackend: Send + Sync {
    fn name(&self) -> &'static str;
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool;
    /// Lower numeric priority runs earlier for the same format.
    fn priority(&self, format: MediaFormat) -> i32;
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage>;
}

// ---------------------------------------------------------------------------
// Built-in V2 Backends
// ---------------------------------------------------------------------------

struct SvgBackend;
impl DecoderBackend for SvgBackend {
    fn name(&self) -> &'static str {
        "SvgResvg"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.format == MediaFormat::Svg
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        10
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let tree = vector_dec::parse_svg_cached(req.path, req.bytes)?;
        let edge = if req.want_thumb {
            req.target_edge(160).min(256)
        } else {
            req.target_edge(1600)
        };
        vector_dec::rasterize_svg(&tree, edge, req.roi)
    }
}

struct MarkdownThumbBackend;
impl DecoderBackend for MarkdownThumbBackend {
    fn name(&self) -> &'static str {
        "NativeMarkdownThumb"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.want_thumb && matches!(req.ext_label, "MD" | "MARKDOWN")
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        1
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let w = 160u32;
        let h = 120u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let mut fill_rect = |x0: u32, y0: u32, rw: u32, rh: u32, c: [u8; 4]| {
            let x1 = (x0 + rw).min(w);
            let y1 = (y0 + rh).min(h);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&c);
                }
            }
        };
        // Clean dark studio page card with blue Markdown accent bar & simulated heading/text lines
        fill_rect(0, 0, w, h, [24, 28, 36, 255]);
        fill_rect(14, 10, w - 28, h - 20, [36, 41, 52, 255]);
        fill_rect(14, 10, w - 28, 4, [66, 145, 245, 255]);
        // Parse first few non-empty lines to reflect real document density
        let text = String::from_utf8_lossy(req.bytes);
        let mut ly = 24u32;
        for line in text.lines().filter(|l| !l.trim().is_empty()).take(9) {
            if ly + 6 >= h - 14 {
                break;
            }
            let trim = line.trim();
            let is_heading = trim.starts_with('#');
            let is_details = trim.to_ascii_lowercase().contains("<details") || trim.to_ascii_lowercase().contains("<summary");
            let is_img = trim.contains("![") || trim.to_ascii_lowercase().contains("<img");
            let bar_w = ((trim.chars().count().min(48) as u32) * 2 + 18).min(w - 44);
            let col = if is_heading {
                [120, 185, 255, 255]
            } else if is_details {
                [240, 188, 92, 255]
            } else if is_img {
                [92, 206, 152, 255]
            } else {
                [148, 158, 176, 255]
            };
            let bh = if is_heading { 5 } else { 3 };
            fill_rect(22, ly, bar_w, bh, col);
            ly += bh + 5;
        }
        Ok(FrameImage {
            width: w,
            height: h,
            full_width: w,
            full_height: h,
            pixels: jojiu_core::PixelBuffer::Rgba8(rgba),
            color_space: jojiu_core::ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: jojiu_core::FrameMetrics {
                format_label: "Markdown 文档".into(),
                backend_label: "NativeMarkdownThumb".into(),
                source_bits: 8,
                ..Default::default()
            },
        })
    }
}

struct PptxBackend;
impl DecoderBackend for PptxBackend {
    fn name(&self) -> &'static str {
        "NativeRustPptx"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.ext_label.eq_ignore_ascii_case("PPTX")
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        2
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        if req.want_thumb {
            pptx_dec::decode_pptx_thumbnail(req.path, req.target_edge(128))
        } else {
            let (frame, _) =
                pptx_dec::decode_pptx_slide_from_bytes(req.bytes, 0, req.target_edge(2048))?;
            Ok(frame)
        }
    }
}

struct CbzBackend;
impl DecoderBackend for CbzBackend {
    fn name(&self) -> &'static str {
        "NativeRustCbz"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.ext_label.eq_ignore_ascii_case("CBZ") || req.ext_label.eq_ignore_ascii_case("CBR")
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        2
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        if req.want_thumb {
            cbz_dec::decode_cbz_thumbnail(req.path, req.target_edge(160))
        } else {
            let (frame, _) = cbz_dec::decode_cbz_page(req.path, 0, 0)?;
            Ok(frame)
        }
    }
}

struct CdrBackend;
impl DecoderBackend for CdrBackend {
    fn name(&self) -> &'static str {
        "NativeRustCdrVector"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.ext_label.eq_ignore_ascii_case("CDR")
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        2
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let target = if req.want_thumb {
            req.target_edge(160).min(256)
        } else {
            req.target_edge(1600)
        };
        let (frame, _) =
            cdr_dec::decode_cdr_page(Some(req.path), req.bytes, 0, target, req.want_thumb)?;
        Ok(frame)
    }
}

struct EpsBackend;
impl DecoderBackend for EpsBackend {
    fn name(&self) -> &'static str {
        "NativeRustEpsVector"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.ext_label.eq_ignore_ascii_case("EPS") || req.ext_label.eq_ignore_ascii_case("PS")
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        2
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let target = if req.want_thumb {
            req.target_edge(160).min(256)
        } else {
            req.target_edge(1600)
        };
        eps_dec::decode_eps_with_path(Some(req.path), req.bytes, target, req.want_thumb)
    }
}

struct DwgBackend;
impl DecoderBackend for DwgBackend {
    fn name(&self) -> &'static str {
        "NativeRustDwg"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.ext_label.eq_ignore_ascii_case("DWG")
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        2
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let fname = req
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("drawing.dwg");
        let target = if req.want_thumb {
            req.target_edge(256).min(256)
        } else {
            req.target_edge(2560)
        };
        dwg_dec::decode_dwg_with_path(Some(req.path), req.bytes, fname, target)
    }
}

struct DxfBackend;
impl DecoderBackend for DxfBackend {
    fn name(&self) -> &'static str {
        "NativeRustDxfVector"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.ext_label.eq_ignore_ascii_case("DXF")
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        2
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let target = if req.want_thumb {
            req.target_edge(256).min(256)
        } else {
            req.target_edge(2048)
        };
        dwg_dec::decode_dxf_with_path(Some(req.path), req.bytes, target, req.roi)
    }
}

struct PdfBackend;
impl DecoderBackend for PdfBackend {
    fn name(&self) -> &'static str {
        "NativeOsPdf"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.format == MediaFormat::Pdf
            || (req.format == MediaFormat::Vector2d && req.ext_label.eq_ignore_ascii_case("AI"))
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        5
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let is_ai = req.ext_label.eq_ignore_ascii_case("AI");
        let target = if req.want_thumb {
            req.target_edge(256).min(256)
        } else {
            req.target_edge(1800)
        };
        let (rgba, w, h, page_count) =
            jojiu_platform::decode_pdf_page_index(req.path, 0, target).ok_or_else(|| {
                CodecError::DecodeFailed(if is_ai {
                    "AI 原生 PDF 兼容流渲染失败".into()
                } else {
                    "PDF 原生渲染失败".into()
                })
            })?;
        Ok(FrameImage {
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
                page_count,
                ..Default::default()
            },
        })
    }
}

struct FitsBackend;
impl DecoderBackend for FitsBackend {
    fn name(&self) -> &'static str {
        "PureRustFits"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.format == MediaFormat::Fits
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        10
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        fits_dec::decode_fits(req.bytes)
    }
}

struct PsbBackend;
impl DecoderBackend for PsbBackend {
    fn name(&self) -> &'static str {
        "NativeRustPsb"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        (req.format == MediaFormat::DesignArchive && req.ext_label.eq_ignore_ascii_case("PSB"))
            || req.format == MediaFormat::Psd
    }
    fn priority(&self, format: MediaFormat) -> i32 {
        match format {
            MediaFormat::DesignArchive => 5, // primary native decoder for PSB
            MediaFormat::Psd => 15,          // fallback for PSD if `psd` crate fails
            _ => 90,
        }
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        psb_dec::decode_psb_composite_roi(req.bytes, req.max_edge, req.roi)
    }
}

struct Mesh3dBackend;
impl DecoderBackend for Mesh3dBackend {
    fn name(&self) -> &'static str {
        "NativeRust3d"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        req.format == MediaFormat::Cad3d
            && matches!(
                req.ext_label.to_ascii_uppercase().as_str(),
                "STL" | "OBJ" | "GLB" | "FBX" | "BLEND" | "PLY" | "3MF"
            )
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        5
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        mesh3d_dec::decode_mesh3d_with_dir(req.bytes, req.ext_label, req.path.parent(), req.target_edge(1600))
    }
}

struct RetroAnimAndPanoBackend;
impl DecoderBackend for RetroAnimAndPanoBackend {
    fn name(&self) -> &'static str {
        "PureRustRetroAnimAndPano"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        retro_anim_dec::is_flic_bytes(req.bytes)
            || retro_anim_dec::is_mng_bytes(req.bytes)
            || retro_anim_dec::is_iff_anim_bytes(req.bytes)
            || retro_anim_dec::is_pano_xml_project(req.path, req.bytes)
            || retro_anim_dec::is_qtvr_mov_bytes(req.bytes)
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        3
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        if retro_anim_dec::is_qtvr_mov_bytes(req.bytes) {
            return video_dec::decode_qtvr_panorama(req.path, req.target_edge(8192));
        }
        if retro_anim_dec::is_pano_xml_project(req.path, req.bytes) {
            return retro_anim_dec::decode_pano_xml_project(req.path, req.bytes);
        }
        let seq = if retro_anim_dec::is_flic_bytes(req.bytes) {
            retro_anim_dec::decode_flic_sequence(req.bytes, 1, 32 * 1024 * 1024)?
        } else if retro_anim_dec::is_mng_bytes(req.bytes) {
            retro_anim_dec::decode_mng_sequence(req.bytes, 1, 32 * 1024 * 1024)?
        } else {
            retro_anim_dec::decode_iff_anim_sequence(req.bytes, 1, 32 * 1024 * 1024)?
        };
        let f0 = seq
            .frames
            .into_iter()
            .next()
            .ok_or_else(|| CodecError::DecodeFailed("动图未包含有效首帧".into()))?;
        Ok(FrameImage {
            width: f0.width,
            height: f0.height,
            full_width: f0.width,
            full_height: f0.height,
            pixels: jojiu_core::PixelBuffer::Rgba8(f0.rgba),
            color_space: jojiu_core::ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: jojiu_core::FrameMetrics {
                format_label: seq.label,
                backend_label: "Pure Rust Retro Anim".into(),
                source_bits: 8,
                ..Default::default()
            },
        })
    }
}

struct VvcHeifBackend;
impl DecoderBackend for VvcHeifBackend {
    fn name(&self) -> &'static str {
        "VvcHeifAnnexB"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        matches!(req.format, MediaFormat::HeifAvif | MediaFormat::LiveAnim)
            && req.bytes.len() >= 32
            && &req.bytes[4..8] == b"ftyp"
            && req.bytes[8..req.bytes.len().min(96)].windows(4).any(|w| w == b"vvic")
    }
    fn priority(&self, _format: MediaFormat) -> i32 {
        15
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let annexb = avif_dec::extract_vvic_annexb(req.bytes)
            .ok_or_else(|| CodecError::DecodeFailed("无法提取 H.266/VVC Annex-B 码流".into()))?;
        video_dec::decode_vvc_annexb_frame(&annexb, req.target_edge(2560))
    }
}

struct StandardImageBackend;
impl DecoderBackend for StandardImageBackend {
    fn name(&self) -> &'static str {
        "StandardImage"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        // Never allow full-RAM `image` crate fallback on huge TIFFs (>200MB) or huge PSDs (>256MB)
        if req.format == MediaFormat::Tiff && req.bytes.len() > 200 * 1024 * 1024 {
            return false;
        }
        if req.format == MediaFormat::Psd && req.bytes.len() > 256 * 1024 * 1024 {
            return false;
        }
        matches!(
            req.format,
            MediaFormat::Jpeg
                | MediaFormat::Png
                | MediaFormat::Apng
                | MediaFormat::WebP
                | MediaFormat::Tiff
                | MediaFormat::Exr
                | MediaFormat::Hdr
                | MediaFormat::Bmp
                | MediaFormat::Gif
                | MediaFormat::Qoi
                | MediaFormat::Tga
                | MediaFormat::Ico
                | MediaFormat::Psd
                | MediaFormat::HeifAvif
                | MediaFormat::LiveAnim
                | MediaFormat::Panorama
        )
    }
    fn priority(&self, format: MediaFormat) -> i32 {
        match format {
            MediaFormat::HeifAvif => 5,
            _ => 10,
        }
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        // Ultra-fast EXIF thumbnail extraction for giant JPEGs (> 2 MB) in filmstrip thumbnail mode
        if req.want_thumb && req.format == MediaFormat::Jpeg && req.bytes.len() > 2 * 1024 * 1024 {
            if let Some(thumb) = raw_dec::decode_jpeg_exif_thumbnail(req.bytes) {
                return Ok(thumb);
            }
        }
        image_dec::decode_standard_image_scaled(req.bytes, req.format, req.want_thumb, req.max_edge)
    }
}

struct RawBackend;
impl DecoderBackend for RawBackend {
    fn name(&self) -> &'static str {
        "RawEngine"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        if req.format == MediaFormat::Tiff {
            // Never let rawler stall 20s trying to demosaic giant non-RAW Photoshop/panorama TIFFs
            return req.bytes.len() <= 150 * 1024 * 1024;
        }
        req.format == MediaFormat::Raw
    }
    fn priority(&self, format: MediaFormat) -> i32 {
        match format {
            MediaFormat::Raw => 10,
            MediaFormat::Tiff => 40, // cross-fallback for TIFF-based RAW/DNG
            _ => 90,
        }
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let fast_preview = req.max_edge > 0;
        raw_dec::decode_raw_file(req.path, req.bytes, fast_preview, req.want_thumb, req.gpu)
    }
}

struct TiffStreamBackend;
impl DecoderBackend for TiffStreamBackend {
    fn name(&self) -> &'static str {
        "TiffStreamMmap"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        matches!(req.format, MediaFormat::Tiff | MediaFormat::Raw)
    }
    fn priority(&self, format: MediaFormat) -> i32 {
        match format {
            MediaFormat::Tiff => 5, // fast zero-copy mmap strip/tile/LZW reader for giant TIFFs
            MediaFormat::Raw => 25,
            _ => 90,
        }
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        // When an explicit viewport ROI is requested (e.g. zooming into a 3.92 GB gigapixel TIFF),
        // honor `req.max_edge` directly so 1:1 lossless native pixels stream straight from mmap!
        // For full-frame overview of giant TIFFs (>25MB), decode a crisp 3200px anti-aliased overview
        // (up from 1600px) so stars & fine details look sharp even before zooming in!
        let target_edge = if req.roi.is_some() {
            req.target_edge(2048)
        } else if req.bytes.len() > 25 * 1024 * 1024 {
            req.target_edge(3200).min(3200)
        } else {
            req.target_edge(3840)
        };
        tiff_stream::decode_uncompressed_tiff_stream(
            req.bytes,
            target_edge,
            req.roi,
            req.cancel,
        )
    }
}

struct VideoBackend;
impl DecoderBackend for VideoBackend {
    fn name(&self) -> &'static str {
        "FfmpegVideo"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        matches!(
            req.format,
            MediaFormat::Video
                | MediaFormat::LiveAnim
                | MediaFormat::Panorama
                | MediaFormat::Raw
        )
    }
    fn priority(&self, format: MediaFormat) -> i32 {
        match format {
            MediaFormat::Video => 10,
            MediaFormat::LiveAnim | MediaFormat::Panorama => 20,
            MediaFormat::Raw => 50,
            _ => 90,
        }
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        let target = req.target_edge(1280);
        // Fast-path for filmstrip thumbnails on video containers:
        // Uses Windows Explorer `IShellItemImageFactory` (~1-3ms, ~0 MB RAM — prevents 1.9 GB RAM blowups!).
        // Covers MP4/MOV/MKV/AVI/WMV/WEBM/M4V/TS/M2TS/MPG/FLV/3GP; uncached or raw `.hevc` falls through
        // cleanly to our persistent single-instance tone-mapped `libmpv` extractor (~5-8× faster!).
        if req.want_thumb {
            let ext = req.ext_label.to_ascii_lowercase();
            if matches!(
                ext.as_str(),
                "mp4" | "m4v" | "mov" | "mkv" | "avi" | "wmv" | "webm"
                    | "ts" | "mts" | "m2ts" | "mpg" | "mpeg" | "flv" | "3gp" | "asf"
            ) {
                if let Some((rgba, w, h)) = jojiu_platform::extract_shell_thumbnail(req.path, target) {
                    return Ok(FrameImage {
                        width: w,
                        height: h,
                        full_width: w,
                        full_height: h,
                        pixels: jojiu_core::PixelBuffer::Rgba8(rgba),
                        color_space: jojiu_core::ColorSpaceTag::Srgb,
                        icc_profile: None,
                        exif_orientation: 1,
                        metrics: jojiu_core::FrameMetrics {
                            format_label: "Video Thumb".into(),
                            backend_label: "WinShell Thumbnail".into(),
                            source_bits: 8,
                            ..Default::default()
                        },
                    });
                }
            }
        }
        // Primary: bundled `libmpv-2.dll` native thumbnail/frame extractor (serialized max-1 + HDR→SDR tone-map!)
        if crate::mpv_dec::is_libmpv_available() {
            if let Ok(frame) = crate::mpv_dec::MpvPlayer::extract_frame_rgba(req.path, target) {
                return Ok(frame);
            }
        }
        video_dec::decode_video_frame(req.path, 0.0, target)
    }
}

struct PreviewBackend;
impl DecoderBackend for PreviewBackend {
    fn name(&self) -> &'static str {
        "EmbeddedPreview"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        if req.format == MediaFormat::Tiff && req.bytes.len() > 200 * 1024 * 1024 {
            return false;
        }
        matches!(
            req.format,
            MediaFormat::DesignArchive
                | MediaFormat::Vector2d
                | MediaFormat::Cad3d
                | MediaFormat::AstroScience
                | MediaFormat::Pdf
                | MediaFormat::Fits
                | MediaFormat::Raw
                | MediaFormat::Tiff
                | MediaFormat::LiveAnim
                | MediaFormat::Panorama
                | MediaFormat::WmfEmf
                | MediaFormat::HeifAvif
        )
    }
    fn priority(&self, format: MediaFormat) -> i32 {
        match format {
            MediaFormat::Pdf
            | MediaFormat::DesignArchive
            | MediaFormat::Vector2d
            | MediaFormat::Cad3d
            | MediaFormat::AstroScience => 10,
            MediaFormat::Tiff => 15,
            MediaFormat::Fits | MediaFormat::Raw | MediaFormat::LiveAnim | MediaFormat::Panorama => {
                35
            }
            _ => 60,
        }
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        preview_dec::extract_embedded_preview(req.bytes, req.ext_label, req.want_thumb)
    }
}

struct PlatformNativeBackend;
impl DecoderBackend for PlatformNativeBackend {
    fn name(&self) -> &'static str {
        "PlatformNative"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        // macOS `decode_macos_native` is currently a stub (PDF/JPEG use dedicated native paths),
        // so gate generic PlatformNativeBackend to Windows to avoid wasted stub calls on macOS (R-11).
        if !cfg!(windows) {
            return false;
        }
        if req.bytes.len() > 200 * 1024 * 1024 {
            return false;
        }
        if req.format == MediaFormat::Pdf {
            return false;
        }
        req.format != MediaFormat::Unknown && req.format != MediaFormat::Video
    }
    fn priority(&self, format: MediaFormat) -> i32 {
        match format {
            MediaFormat::WmfEmf | MediaFormat::HeifAvif => 10,
            MediaFormat::Pdf => 20,
            MediaFormat::DesignArchive
            | MediaFormat::Vector2d
            | MediaFormat::Cad3d
            | MediaFormat::AstroScience => 30,
            _ => 70,
        }
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        decode_platform_native(req.path, req.target_edge(2560))
    }
}

struct FfmpegStillBackend;
impl DecoderBackend for FfmpegStillBackend {
    fn name(&self) -> &'static str {
        "FfmpegStill"
    }
    fn can_handle(&self, req: &DecodeRequest<'_>) -> bool {
        if req.bytes.len() > 512 * 1024 * 1024 {
            return false;
        }
        matches!(
            req.format,
            MediaFormat::Tiff
                | MediaFormat::Fits
                | MediaFormat::WmfEmf
                | MediaFormat::HeifAvif
                | MediaFormat::Tga
                | MediaFormat::Hdr
                | MediaFormat::DesignArchive
                | MediaFormat::Vector2d
                | MediaFormat::Cad3d
                | MediaFormat::AstroScience
        )
    }
    fn priority(&self, format: MediaFormat) -> i32 {
        match format {
            MediaFormat::Tiff => 30,
            _ => 80,
        }
    }
    fn decode(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        video_dec::decode_still_via_ffmpeg(req.path, req.target_edge(2560))
    }
}

// ---------------------------------------------------------------------------
// Registry Dispatcher
// ---------------------------------------------------------------------------

pub struct DecoderRegistry {
    backends: Vec<Box<dyn DecoderBackend>>,
}

impl DecoderRegistry {
    pub fn default_v2() -> Self {
        Self {
            backends: vec![
                Box::new(MarkdownThumbBackend),
                Box::new(RetroAnimAndPanoBackend),
                Box::new(SvgBackend),
                Box::new(PptxBackend),
                Box::new(CbzBackend),
                Box::new(CdrBackend),
                Box::new(EpsBackend),
                Box::new(DwgBackend),
                Box::new(DxfBackend),
                Box::new(PdfBackend),
                Box::new(PsbBackend),
                Box::new(Mesh3dBackend),
                Box::new(FitsBackend),
                Box::new(StandardImageBackend),
                Box::new(VvcHeifBackend),
                Box::new(TiffStreamBackend),
                Box::new(RawBackend),
                Box::new(VideoBackend),
                Box::new(PreviewBackend),
                Box::new(PlatformNativeBackend),
                Box::new(FfmpegStillBackend),
            ],
        }
    }

    /// Dispatch a decode request across all eligible backends in priority order,
    /// honoring cooperative cancellation between every fallback stage.
    pub fn dispatch(&self, req: &DecodeRequest<'_>) -> CodecResult<FrameImage> {
        if req.format == MediaFormat::Unknown {
            return Err(CodecError::UnsupportedFormat);
        }
        if req.is_cancelled() {
            return Err(CodecError::Cancelled);
        }

        let mut candidates: Vec<&dyn DecoderBackend> = self
            .backends
            .iter()
            .filter(|b| b.can_handle(req))
            .map(|b| b.as_ref())
            .collect();
        candidates.sort_by_key(|b| b.priority(req.format));

        let mut last_err: Option<CodecError> = None;
        for backend in candidates {
            if req.is_cancelled() {
                return Err(CodecError::Cancelled);
            }
            match backend.decode(req) {
                Ok(frame) => return Ok(frame),
                Err(CodecError::Cancelled) => return Err(CodecError::Cancelled),
                Err(err) => last_err = Some(err),
            }
        }

        Err(Self::format_failure_message(req, last_err))
    }

    fn format_failure_message(req: &DecodeRequest<'_>, last_err: Option<CodecError>) -> CodecError {
        let ext = req.ext_label;
        let msg = match req.format {
            MediaFormat::Fits => {
                format!("{ext} 天文图像解码失败（可能为非图像表格数据或损坏文件）")
            }
            MediaFormat::Raw => format!(
                "{ext} RAW 暂无法解码（专有编码如 BRAW/R3D 需厂商 SDK 或 FFmpeg 支持）"
            ),
            MediaFormat::Pdf => "PDF 暂未启用内置光栅化引擎（仅提取内嵌预览图）".into(),
            MediaFormat::LiveAnim => {
                format!("{ext} 动态图暂无法直接解码（请确认系统已安装 FFmpeg 或对应解码扩展）")
            }
            MediaFormat::Panorama => {
                format!("{ext} 全景格式未包含可直接预览的图像/视频流")
            }
            MediaFormat::Cad3d => {
                format!("已识别 {ext}（3D/CAD 专有几何模型），文件内未包含可提取预览图，需专业软件渲染")
            }
            MediaFormat::Vector2d => {
                format!("已识别 {ext}（2D 矢量/绘图仪格式），文件内未包含可提取预览图，需专业软件渲染")
            }
            MediaFormat::AstroScience => {
                format!("已识别 {ext}（天文/科学数据容器），文件内未包含可提取预览图，需专业软件查看")
            }
            MediaFormat::DesignArchive => {
                if matches!(ext.to_ascii_lowercase().as_str(), "md" | "markdown") {
                    format!("已识别 {ext}（Markdown 文本文档），由 GUI 原生阅读器直接排版渲染，不经过位图解码内核")
                } else {
                    format!("已识别 {ext}（设计师分层源文档），文件内未包含可提取预览图，需对应设计软件打开")
                }
            }
            MediaFormat::Tga | MediaFormat::Hdr => {
                let ext_low = ext.to_ascii_lowercase();
                if matches!(ext_low.as_str(), "jp2" | "pcx" | "sgi" | "pfm") {
                    format!("{ext} 暂无法解码（请确认文件完整且系统 PATH 中已安装 FFmpeg 解码器）")
                } else {
                    format!("{ext} 图片文件已损坏或数据不完整，无法解码")
                }
            }
            MediaFormat::Jpeg
            | MediaFormat::Png
            | MediaFormat::Apng
            | MediaFormat::WebP
            | MediaFormat::Tiff
            | MediaFormat::Bmp
            | MediaFormat::Gif
            | MediaFormat::Qoi
            | MediaFormat::Ico
            | MediaFormat::Exr
            | MediaFormat::Psd => format!("{ext} 图片文件已损坏或数据不完整，无法解码"),
            _ => {
                return last_err.unwrap_or_else(|| {
                    CodecError::DecodeFailed(format!("{ext} 解码失败"))
                });
            }
        };
        CodecError::DecodeFailed(msg)
    }
}

impl Default for DecoderRegistry {
    fn default() -> Self {
        Self::default_v2()
    }
}
