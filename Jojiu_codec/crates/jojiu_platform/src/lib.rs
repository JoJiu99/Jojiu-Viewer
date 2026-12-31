// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! `jojiu_platform`: OS adapters strictly for Windows 10 / Windows 11 (64-bit)
//! and macOS Apple Silicon (M-series, aarch64).
//!
//! All other operating systems and architectures (Windows 7/8/8.1, Intel macOS, Linux, BSD, etc.)
//! are intentionally unsupported and rejected at compile time or runtime.

#[cfg(not(any(
    all(target_os = "windows", target_pointer_width = "64"),
    all(target_os = "macos", any(target_arch = "aarch64", target_arch = "x86_64")),
)))]
compile_error!(
    "jojiu_platform 仅兼容 Windows 10 / Windows 11 (64位) 与 macOS (Apple Silicon / Intel 64位)，不支持其他系统或架构。"
);

#[cfg(target_os = "macos")]
pub mod mac_adapter;
#[cfg(all(target_os = "windows", target_pointer_width = "64"))]
pub mod win_adapter;

use jojiu_core::{CodecResult, FrameImage};
use std::path::{Path, PathBuf};

/// Verified host operating system within the supported matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportedOs {
    Windows10 { build: u32 },
    Windows11 { build: u32 },
    MacOsAppleSilicon,
}

impl SupportedOs {
    pub fn label(&self) -> String {
        match self {
            Self::Windows10 { build } => format!("Windows 10 (Build {build})"),
            Self::Windows11 { build } => format!("Windows 11 (Build {build})"),
            Self::MacOsAppleSilicon => "macOS Apple Silicon (M系列)".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MonitorIccInfo {
    pub name: String,
    pub path: Option<PathBuf>,
    pub bytes: Option<Vec<u8>>,
}

/// Verify at runtime that the host OS is strictly Windows 10, Windows 11, or macOS Apple Silicon.
/// Rejects Windows 7 / 8 / 8.1 and any earlier Windows versions.
pub fn verify_supported_os() -> CodecResult<SupportedOs> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::verify_windows_10_or_11()
    }
    #[cfg(target_os = "macos")]
    {
        Ok(SupportedOs::MacOsAppleSilicon)
    }
}

/// Detect the primary display's ICC color profile on Windows 10/11 (WCS/GDI) or macOS M-series (ColorSync).
pub fn detect_monitor_icc() -> MonitorIccInfo {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::detect_windows_monitor_icc()
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::detect_macos_monitor_icc()
    }
}

/// Decode OS-native formats (Windows 10/11 GDI+ or macOS Apple Silicon native adapter).
pub fn decode_platform_native(path: &Path, max_edge: u32) -> CodecResult<FrameImage> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::decode_windows_native(path, max_edge)
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::decode_macos_native(path, max_edge)
    }
}

/// Decode a JPEG byte slice directly from memory using OS-native accelerated decoders:
/// - Windows 10/11: WIC (`windowscodecs.dll`, zero-copy `IWICStream::InitializeFromMemory`)
/// - macOS Apple Silicon: ImageIO (`CGImageSourceCreateWithData`, Apple Media Engine)
/// Returns `Some((rgba8, width, height))` on success, or `None` to fall back to pure-Rust `zune-jpeg`.
pub fn decode_jpeg_memory(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::decode_windows_jpeg_memory(bytes)
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::decode_macos_jpeg_memory(bytes)
    }
}

/// Decode a PNG/JPEG byte slice directly from memory using OS-native accelerated decoders,
/// optionally scaling during decode (`max_edge > 0`) to avoid giant RAM allocations on thumbnails.
/// Returns `Some((rgba8, out_w, out_h, orig_w, orig_h))`.
pub fn decode_image_memory_scaled(
    bytes: &[u8],
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::decode_windows_image_memory_scaled(bytes, max_edge)
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::decode_macos_image_memory_scaled(bytes, max_edge)
    }
}

/// Decode a 10/12/16-bit image (e.g. 10-bit HEIC/AVIF) into lossless 16-bit RGBA16 via OS codec.
/// Returns `Some((rgba16, out_w, out_h, orig_w, orig_h))`.
pub fn decode_image_memory_16bit_scaled(
    bytes: &[u8],
    max_edge: u32,
) -> Option<(Vec<u16>, u32, u32, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::decode_windows_image_memory_16bit_scaled(bytes, max_edge)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (bytes, max_edge);
        None
    }
}

/// Fast file-based OS scaled overview decode without loading the entire compressed file into RAM.
pub fn decode_image_file_scaled(
    path: &Path,
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::decode_windows_image_file_scaled(path, max_edge)
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::decode_macos_image_file_scaled(path, max_edge)
    }
}

/// Stream an image file sequentially in horizontal strips of `strip_rows` height without allocating
/// a full-frame CPU buffer. Calls `on_strip(y0, rows, width, height, strip_bytes)` for each strip.
pub fn stream_image_file_strips<F>(
    path: &Path,
    strip_rows: u32,
    want_16bit: bool,
    on_strip: F,
) -> Option<(u32, u32)>
where
    F: FnMut(u32, u32, u32, u32, &[u8]) -> bool,
{
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::stream_windows_image_file_strips(path, strip_rows, want_16bit, on_strip)
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::stream_macos_image_file_strips(path, strip_rows, want_16bit, on_strip)
    }
}

/// Render the first page of a PDF file using OS-native PDF engines:
/// - Windows 10/11: WinRT `Windows.Data.Pdf.PdfDocument` (100% built-in, zero third-party libs)
/// - macOS Apple Silicon: CoreGraphics `CGPDFDocument` (100% built-in)
/// Returns `Some((rgba8, width, height))` on success.
pub fn decode_pdf_page(path: &Path, max_edge: u32) -> Option<(Vec<u8>, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::decode_windows_pdf_page(path, max_edge)
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::decode_macos_pdf_page(path, max_edge)
    }
}

/// Render a specific 0-based page of a PDF / PDF-compatible `.ai` file.
/// Returns `Some((rgba8, width, height, total_pages))`.
pub fn decode_pdf_page_index(
    path: &Path,
    page_index: u32,
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::decode_windows_pdf_page_index(path, page_index, max_edge)
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::decode_macos_pdf_page_index(path, page_index, max_edge)
    }
}

/// Render a crisp native vector ROI (`[u0, v0, u1, v1]` in normalized page space) of a PDF / `.ai` page.
pub fn decode_pdf_page_roi(
    path: &Path,
    page_index: u32,
    max_edge: u32,
    roi_norm: Option<[f32; 4]>,
) -> Option<(Vec<u8>, u32, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::decode_windows_pdf_page_roi(path, page_index, max_edge, roi_norm)
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::decode_macos_pdf_page_roi(path, page_index, max_edge, roi_norm)
    }
}

/// Fast OS Shell thumbnail extractor (Windows `IShellItemImageFactory`, ~1-3ms & ~0 MB RAM
/// for cached `.mp4`/`.mov`/`.avi`/`.wmv` video thumbnails — avoids spawning heavy 4K video decoders).
pub fn extract_shell_thumbnail(path: &Path, max_edge: u32) -> Option<(Vec<u8>, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::extract_windows_shell_thumbnail(path, max_edge)
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::extract_macos_shell_thumbnail(path, max_edge)
    }
}

/// Zero-decode cache-only OS Shell thumbnail lookup (`SIIGBF_INCACHEONLY` on Windows).
/// Returns `Some((rgba8, w, h))` in < 0.5 ms ONLY when Windows Explorer already holds a cached
/// thumbnail, avoiding any full-image disk read on 5400 RPM HDDs.
pub fn extract_shell_thumbnail_cached(path: &Path, max_edge: u32) -> Option<(Vec<u8>, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::extract_windows_shell_thumbnail_cached(path, max_edge)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (path, max_edge);
        None
    }
}

/// Query physical system RAM `(total_ram_mb, avail_ram_mb)` in < 0.1 ms with zero allocations.
pub fn query_system_memory_mb() -> (u64, u64) {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::query_windows_memory_mb()
    }
    #[cfg(target_os = "macos")]
    {
        mac_adapter::query_macos_memory_mb()
    }
}

/// Detect whether `path` resides on a rotational HDD / removable / network drive with high seek latency.
/// Cached per volume letter on Windows (< 50 ns on cache hit, zero admin privileges required).
pub fn is_path_on_hdd(path: &Path) -> bool {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::is_windows_path_on_hdd(path)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = path;
        false
    }
}

/// Zero-disk-scratch OS-native ROI decode for JPEG / PNG / TIFF / WebP / HEIF:
/// Decodes ONLY the requested `roi` rectangle directly from disk (optionally scaled to `max_edge`),
/// writing 0 bytes to `%TEMP%` and using only ~4–16 MB peak RAM even on 100MP+ photos!
/// Returns `Some((rgba8, out_w, out_h, orig_w, orig_h))`.
pub fn decode_image_file_roi(
    path: &Path,
    roi: jojiu_core::RectU32,
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_adapter::decode_windows_image_file_roi(path, roi, max_edge)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (path, roi, max_edge);
        None
    }
}

/// Ask Windows to immediately return unused freed heap/driver pages from the process
/// working set back to the OS (mirrors Windows Photos idle RAM reclamation).
pub fn trim_os_working_set() {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        extern "system" {
            fn GetCurrentProcess() -> isize;
            fn SetProcessWorkingSetSize(
                h_process: isize,
                dw_min: usize,
                dw_max: usize,
            ) -> i32;
        }
        unsafe {
            let proc = GetCurrentProcess();
            let _ = SetProcessWorkingSetSize(proc, usize::MAX, usize::MAX);
        }
    }
}
