//! Lossless multi-bit-depth pixel buffers and ICC color metadata.
//!
//! Unlike V1 (which crushed every image into 8-bit `Vec<u8>`), V2 preserves native
//! 16-bit integer and 32-bit float HDR precision all the way to the display transform.

use rayon::prelude::*;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaFormat {
    Jpeg,
    Png,
    Apng,
    WebP,
    Tiff,
    Raw,
    Exr,
    Hdr,
    Bmp,
    Gif,
    Qoi,
    Tga,
    Ico,
    Psd,
    Svg,
    Pdf,
    WmfEmf,
    HeifAvif,
    Fits,
    AstroScience,
    LiveAnim,
    Panorama,
    Vector2d,
    DesignArchive,
    Cad3d,
    Video,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaCategory {
    Image,
    Raw,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormatCapability {
    /// Full native raster/16-bit/float decoding inside `Jojiu_codec`.
    NativeLossless,
    /// Streaming video or multi-frame container decoded via `ffmpeg`.
    StreamedVideo,
    /// Container format where embedded PNG/JPEG preview extraction is used.
    EmbeddedPreview,
    /// Relies on OS-native codec (Windows GDI+ / macOS ImageIO) as primary decoder.
    PlatformFallback,
    /// Proprietary/3D/CAD/scientific format requiring external specialized software if no preview exists.
    ExternalRequired,
}

impl FormatCapability {
    pub fn display_label(self) -> &'static str {
        match self {
            Self::NativeLossless => "原生解码",
            Self::StreamedVideo => "流式视频",
            Self::EmbeddedPreview => "内嵌预览",
            Self::PlatformFallback => "系统解码",
            Self::ExternalRequired => "专有格式 (需外部引擎)",
        }
    }
}

impl MediaFormat {
    pub fn category(self) -> MediaCategory {
        match self {
            Self::Raw => MediaCategory::Raw,
            Self::Video => MediaCategory::Video,
            _ => MediaCategory::Image,
        }
    }

    pub fn capability_hint(self) -> FormatCapability {
        match self {
            Self::Jpeg
            | Self::Png
            | Self::Apng
            | Self::WebP
            | Self::Tiff
            | Self::Raw
            | Self::Exr
            | Self::Hdr
            | Self::Bmp
            | Self::Gif
            | Self::Qoi
            | Self::Tga
            | Self::Ico
            | Self::Psd
            | Self::Svg
            | Self::Fits => FormatCapability::NativeLossless,
            Self::Video | Self::LiveAnim | Self::Panorama => FormatCapability::StreamedVideo,
            Self::WmfEmf | Self::HeifAvif => FormatCapability::PlatformFallback,
            Self::Pdf | Self::DesignArchive => FormatCapability::EmbeddedPreview,
            Self::Vector2d | Self::Cad3d | Self::AstroScience | Self::Unknown => {
                FormatCapability::ExternalRequired
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FalseColorMode {
    Off,
    IreLuma,
    MaxChannel,
    RgbAverage,
    Zebra95,
    ClippingOnly,
}

#[derive(Debug, Clone, Default)]
pub struct ExifInfo {
    pub camera_make: String,
    pub camera_model: String,
    pub lens_model: String,
    pub lens_spec: String,
    pub body_serial: String,
    pub focal_length: String,
    pub focal_length_35mm: String,
    pub f_number: String,
    pub max_aperture: String,
    pub exposure_time: String,
    pub exposure_bias: String,
    pub iso: String,
    pub aperture_shutter: String,
    pub iso_ev: String,
    pub metering_mode: String,
    pub white_balance: String,
    pub metering_wb: String,
    pub flash: String,
    pub exposure_program: String,
    pub exposure_mode: String,
    pub scene_capture_type: String,
    pub contrast: String,
    pub saturation: String,
    pub sharpness: String,
    pub orientation: String,
    pub software: String,
    pub capture_time: String,
    pub digitized_time: String,
    pub modified_time: String,
    pub source_color_space: String,
    pub file_size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// Standard 8-bit sRGB/gamma-encoded RGBA (4 bytes/px).
    Rgba8,
    /// Lossless 16-bit per channel RGBA (8 bytes/px) for 14-bit RAW, 16-bit PNG/TIFF.
    Rgba16,
    /// Linear 32-bit floating-point RGBA (16 bytes/px) for EXR/HDR and linear-light grading.
    RgbaF32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorSpaceTag {
    Srgb,
    LinearSrgb,
    DisplayP3,
    AdobeRgb,
    Rec2020,
    EmbeddedIcc,
}

impl ColorSpaceTag {
    pub fn display_label(self) -> &'static str {
        match self {
            Self::Srgb => "sRGB IEC61966-2.1 (默认)",
            Self::LinearSrgb => "Linear sRGB (HDR)",
            Self::DisplayP3 => "Display P3",
            Self::AdobeRgb => "Adobe RGB (1998)",
            Self::Rec2020 => "Rec.2020",
            Self::EmbeddedIcc => "内嵌 ICC 配置",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RectU32 {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub enum PixelBuffer {
    Rgba8(Vec<u8>),
    Rgba16(Vec<u16>),
    RgbaF32(Vec<f32>),
}

impl PixelBuffer {
    pub fn format(&self) -> PixelFormat {
        match self {
            Self::Rgba8(_) => PixelFormat::Rgba8,
            Self::Rgba16(_) => PixelFormat::Rgba16,
            Self::RgbaF32(_) => PixelFormat::RgbaF32,
        }
    }

    pub fn byte_len(&self) -> usize {
        match self {
            Self::Rgba8(v) => v.len(),
            Self::Rgba16(v) => v.len() * 2,
            Self::RgbaF32(v) => v.len() * 4,
        }
    }

    pub fn bit_depth_label(&self) -> &'static str {
        match self {
            Self::Rgba8(_) => "8-bit",
            Self::Rgba16(_) => "16-bit 无损",
            Self::RgbaF32(_) => "32-bit 浮点 HDR",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FrameMetrics {
    pub format_label: String,
    pub backend_label: String,
    pub decode_us: u64,
    pub color_us: u64,
    pub total_us: u64,
    pub cache_hit: bool,
    pub page_count: u32,
    pub source_bits: u8,
}

/// Unified lossless decoded frame carrying its "Color ID Card" (ICC profile + ColorSpaceTag).
#[derive(Debug, Clone)]
pub struct FrameImage {
    pub width: u32,
    pub height: u32,
    pub full_width: u32,
    pub full_height: u32,
    pub pixels: PixelBuffer,
    pub color_space: ColorSpaceTag,
    pub icc_profile: Option<Arc<Vec<u8>>>,
    pub exif_orientation: u32,
    pub metrics: FrameMetrics,
}

impl FrameImage {
    pub fn byte_size(&self) -> usize {
        self.pixels.byte_len() + self.icc_profile.as_ref().map_or(0, |b| b.len())
    }

    /// Apply EXIF orientation (1..=8) in-place so portrait / rotated images & thumbnails
    /// always display upright, then resets `exif_orientation` to 1.
    pub fn apply_exif_orientation(&mut self) {
        let orient = self.exif_orientation;
        if orient <= 1 || orient > 8 || self.width == 0 || self.height == 0 {
            self.exif_orientation = 1;
            return;
        }
        let sw = self.width as usize;
        let sh = self.height as usize;
        let swaps_dims = matches!(orient, 5 | 6 | 7 | 8);
        let (dw, dh) = if swaps_dims { (sh, sw) } else { (sw, sh) };

        fn transform_buf<T: Copy + Default + Send + Sync>(
            src: &[T],
            sw: usize,
            sh: usize,
            dw: usize,
            dh: usize,
            orient: u32,
        ) -> Vec<T> {
            let mut dst = vec![T::default(); dw * dh * 4];
            let write_row = |dy: usize, dst_row: &mut [T]| {
                for dx in 0..dw {
                    let (sx, sy) = match orient {
                        2 => (sw - 1 - dx, dy),          // Flip H
                        3 => (sw - 1 - dx, sh - 1 - dy), // Rotate 180
                        4 => (dx, sh - 1 - dy),          // Flip V
                        5 => (dy, dx),                   // Transpose
                        6 => (dy, sh - 1 - dx),          // Rotate 90 CW
                        7 => (sw - 1 - dy, sh - 1 - dx), // Transverse
                        8 => (sw - 1 - dy, dx),          // Rotate 270 CW
                        _ => (dx, dy),
                    };
                    let si = (sy * sw + sx) * 4;
                    let di = dx * 4;
                    if si + 3 < src.len() {
                        dst_row[di..di + 4].copy_from_slice(&src[si..si + 4]);
                    }
                }
            };
            if dw * dh >= 65_536 {
                dst.par_chunks_exact_mut(dw * 4)
                    .enumerate()
                    .for_each(|(dy, row)| write_row(dy, row));
            } else {
                for (dy, row) in dst.chunks_exact_mut(dw * 4).enumerate() {
                    write_row(dy, row);
                }
            }
            dst
        }

        self.pixels = match &self.pixels {
            PixelBuffer::Rgba8(v) => PixelBuffer::Rgba8(transform_buf(v, sw, sh, dw, dh, orient)),
            PixelBuffer::Rgba16(v) => PixelBuffer::Rgba16(transform_buf(v, sw, sh, dw, dh, orient)),
            PixelBuffer::RgbaF32(v) => {
                PixelBuffer::RgbaF32(transform_buf(v, sw, sh, dw, dh, orient))
            }
        };

        self.width = dw as u32;
        self.height = dh as u32;
        if swaps_dims {
            std::mem::swap(&mut self.full_width, &mut self.full_height);
        }
        self.exif_orientation = 1;
    }
}

/// Shared GPU/CPU Bayer RAW demosaic uniform parameters (POD layout for shaders & CPU kernel).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RawDemosaicUniform {
    pub raw_w: u32,
    pub raw_h: u32,
    pub crop_x: u32,
    pub crop_y: u32,
    pub out_w: u32,
    pub out_h: u32,
    pub cfa_packed: u32,
    /// Bit 0 = linear_raw_data passthrough (skip highlight recovery & AgX tone mapping).
    pub flags: u32,
    pub black_levels: [f32; 4],
    pub inv_ranges: [f32; 4],
    pub wb_gains: [f32; 4],
    pub ccm_row0: [f32; 4],
    pub ccm_row1: [f32; 4],
    pub ccm_row2: [f32; 4],
}
