// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! `jojiu_render`: 100% Pure-Rust Dual-Platform Native GPU & UI Renderer.
//!
//! - **Windows 10/11 (x64)**: Win32 + Single D3D11 Device + DXGI 1.6 Flip Model (auto 10-bit / 16-bit
//!   scRGB HDR / 8-bit+TPDF) + Direct2D 1.1 + DirectWrite (zero `.ttf` loaded into RAM).
//! - **macOS Apple Silicon (M1–M6 aarch64)**: AppKit + Metal (`CAMetalLayer` RGBA16Float EDR / Display P3)
//!   + CoreText (zero `.ttf` loaded into RAM).
//! - **Unified Shaders**: Single WGSL source transpiled at build time via `naga` into native HLSL (SM 5.0)
//!   and Metal MSL 2.4 — zero `wgpu` runtime overhead!

#[cfg(not(any(
    all(target_os = "windows", target_pointer_width = "64"),
    all(target_os = "macos", any(target_arch = "aarch64", target_arch = "x86_64")),
)))]
compile_error!(
    "jojiu_render 仅兼容 Windows 10 / Windows 11 (64位) 与 macOS (Apple Silicon / Intel 64位)。"
);

pub mod types;

#[cfg(all(target_os = "windows", target_pointer_width = "64"))]
pub mod win_d3d11;

#[cfg(target_os = "macos")]
pub mod mac_metal;

pub use types::*;

/// Compile-time `naga`-generated HLSL & MSL shader sources (zero runtime WGSL parser overhead).
pub mod shaders {
    pub const IMAGE_DISPLAY_HLSL: &str = include_str!(concat!(env!("OUT_DIR"), "/image_display.hlsl"));
    pub const IMAGE_DISPLAY_MSL: &str = include_str!(concat!(env!("OUT_DIR"), "/image_display.msl"));
    pub const PANO_PROJECT_HLSL: &str = include_str!(concat!(env!("OUT_DIR"), "/pano_project.hlsl"));
    pub const PANO_PROJECT_MSL: &str = include_str!(concat!(env!("OUT_DIR"), "/pano_project.msl"));
    pub const RAW_DEMOSAIC_HLSL: &str = include_str!(concat!(env!("OUT_DIR"), "/raw_demosaic_rcd.hlsl"));
    pub const RAW_DEMOSAIC_MSL: &str = include_str!(concat!(env!("OUT_DIR"), "/raw_demosaic_rcd.msl"));
    pub const MIPMAP_LANCZOS_HLSL: &str = include_str!(concat!(env!("OUT_DIR"), "/mipmap_lanczos.hlsl"));
    pub const MIPMAP_LANCZOS_MSL: &str = include_str!(concat!(env!("OUT_DIR"), "/mipmap_lanczos.msl"));
}

/// Query exact current process system memory in MiB: `(private_working_set_mb, private_bytes_mb)`.
pub fn process_memory_mb() -> (f64, f64) {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_d3d11::query_process_memory_mb()
    }
    #[cfg(target_os = "macos")]
    {
        mac_metal::query_process_memory_mb()
    }
}

/// Trim unused OS working set pages after large transient operations.
pub fn trim_process_working_set() {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_d3d11::trim_working_set();
    }
    #[cfg(target_os = "macos")]
    {
        mac_metal::trim_working_set();
    }
}

/// Open a verified HTTPS URL in the host OS default web browser.
pub fn open_url_in_browser(url: &str) {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_d3d11::open_url_in_browser(url);
    }
    #[cfg(target_os = "macos")]
    {
        mac_metal::open_url_in_browser(url);
    }
}

/// Copy UTF-8 text to the host OS clipboard (Win32 `CF_UNICODETEXT` / macOS `pbcopy`).
pub fn copy_text_to_clipboard(text: &str) -> bool {
    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    {
        win_d3d11::copy_text_to_clipboard(text)
    }
    #[cfg(target_os = "macos")]
    {
        mac_metal::copy_text_to_clipboard(text)
    }
}
