// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Cross-platform render primitives, swapchain capability descriptors, and unified events
//! shared between Windows (Win32/D3D11/Direct2D/DirectWrite) and macOS (AppKit/Metal/CoreText).

use bytemuck::{Pod, Zeroable};
use std::path::PathBuf;

/// Physical output capability negotiated directly with the host OS display driver (DXGI 1.6 / Metal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwapchainCapability {
    /// Standard 8-bit SDR display with 32-bit float internal pipeline + GPU TPDF 16->8-bit dither.
    BitDepth8Dithered,
    /// True 10-bit SDR hardware output (`DXGI_FORMAT_R10G10B10A2_UNORM`, 1024 levels/channel).
    True10BitSdr,
    /// True 16-bit floating-point wide-gamut / HDR output (`DXGI_FORMAT_R16G16B16A16_FLOAT` scRGB).
    True16BitScRgbHdr,
    /// macOS Apple Silicon 16-bit float Extended Display P3 / EDR (`MTLPixelFormatRGBA16Float`).
    MacOs16BitEdrDisplayP3,
}

impl SwapchainCapability {
    pub fn output_mode_u32(self) -> u32 {
        match self {
            Self::BitDepth8Dithered => 0,
            Self::True10BitSdr => 1,
            Self::True16BitScRgbHdr | Self::MacOs16BitEdrDisplayP3 => 2,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::BitDepth8Dithered => "8-bit 屏 + GPU 32-bit 浮点 TPDF 抖动",
            Self::True10BitSdr => "真 10-bit (R10G10B10A2) 硬件直出",
            Self::True16BitScRgbHdr => "真 16-bit 浮点 HDR (scRGB) 广色域直出",
            Self::MacOs16BitEdrDisplayP3 => "真 16-bit EDR / Display P3 (Metal)",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::BitDepth8Dithered => "8-bit Display + GPU 32-bit Float TPDF Dither",
            Self::True10BitSdr => "True 10-bit (R10G10B10A2) Hardware Direct",
            Self::True16BitScRgbHdr => "True 16-bit Float HDR (scRGB) Direct",
            Self::MacOs16BitEdrDisplayP3 => "True 16-bit EDR / Display P3 (Metal)",
        }
    }
}

/// Real-time hardware & memory telemetry exposed to the Inspector and acceptance tests.
#[derive(Debug, Clone)]
pub struct RenderTelemetry {
    pub gpu_name: String,
    pub backend_name: String,
    pub swapchain: SwapchainCapability,
    pub monitor_bits_per_color: u32,
    pub private_working_set_mb: f64,
    pub private_bytes_mb: f64,
}

/// GPU constant buffer matching `DisplayParams` in `shaders/image_display.wgsl` (16-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct DisplayParamsUniform {
    pub dst_ndc: [f32; 4],
    pub src_uv: [f32; 4],
    pub tex_size: [f32; 4],
    pub color_cfg: [u32; 4],
    pub mat_r: [f32; 4],
    pub mat_g: [f32; 4],
    pub mat_b: [f32; 4],
    pub grade: [f32; 4],
    pub flags: [u32; 4],
}

/// GPU constant buffer matching `PanoParams` in `shaders/pano_project.wgsl` (16-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct PanoParamsUniform {
    pub dst_ndc: [f32; 4],
    pub camera: [f32; 4],
    pub cfg: [u32; 4],
    pub mat_r: [f32; 4],
    pub mat_g: [f32; 4],
    pub mat_b: [f32; 4],
    pub extra: [f32; 4],
}

/// GPU constant buffer matching `RawDemosaicGpuParams` in `shaders/raw_demosaic_rcd.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct RawDemosaicGpuUniform {
    pub src_rect: [u32; 4],
    pub out_cfg: [u32; 4],
    pub black_levels: [f32; 4],
    pub inv_ranges: [f32; 4],
    pub wb_gains: [f32; 4],
    pub ccm_row0: [f32; 4],
    pub ccm_row1: [f32; 4],
    pub ccm_row2: [f32; 4],
    pub lens_gain: [f32; 4],
    pub band_cfg: [u32; 4],
}

/// Zero-expansion single-channel raw Bayer sensor buffer ready for direct PCIe upload (`R16_UNORM` or `R32_FLOAT`).
/// Cuts CPU RAM & PCIe upload bandwidth by **75%** compared to CPU `RGBA16` demosaicing!
#[derive(Debug, Clone)]
pub enum RawSensorPixels {
    U16(Vec<u16>),
    F32(Vec<f32>),
}

/// Complete payload for zero-copy native D3D11/Metal Compute Shader RCD RAW demosaicing.
#[derive(Debug, Clone)]
pub struct RawSensorGpuPayload {
    pub raw_w: u32,
    pub raw_h: u32,
    pub out_w: u32,
    pub out_h: u32,
    pub exif_orientation: u32,
    pub sensor_bits: u8,
    pub wide_gamut_linear: bool,
    pub uniform: RawDemosaicGpuUniform,
    pub pixels: RawSensorPixels,
}

/// Platform-agnostic rectangle in logical (DIP) coordinates (origin top-left).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    #[inline]
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    #[inline]
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    #[inline]
    pub fn inset(self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - dx * 2.0).max(0.0),
            h: (self.h - dy * 2.0).max(0.0),
        }
    }
}

/// RGBA color in `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ColorF {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorF {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_u8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Platform-agnostic 2D vector + native-text UI draw command emitted by `jojiu_ui`.
/// Executed directly by Windows Direct2D/DirectWrite or macOS Metal/CoreText.
#[derive(Debug, Clone)]
pub enum UiDrawCmd {
    FillRect {
        rect: RectF,
        color: ColorF,
        radius: f32,
    },
    StrokeRect {
        rect: RectF,
        color: ColorF,
        radius: f32,
        stroke_width: f32,
    },
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: ColorF,
        stroke_width: f32,
    },
    Circle {
        cx: f32,
        cy: f32,
        radius: f32,
        fill: Option<ColorF>,
        stroke: Option<(ColorF, f32)>,
    },
    FillPolygon {
        points: Vec<(f32, f32)>,
        color: ColorF,
    },
    /// Crisp vector SVG path (`M/m/L/l/H/h/V/v/C/c/S/s/Q/q/T/t/Z/z`, e.g. Google Material Icons 24×24).
    SvgPath {
        rect: RectF,
        color: ColorF,
        viewbox: f32,
        path: &'static str,
    },
    Text {
        rect: RectF,
        text: String,
        font_size: f32,
        color: ColorF,
        bold: bool,
        align: TextAlign,
    },
    /// Draw a small cached thumbnail bitmap (filmstrip / navigator minimap) by opaque handle ID.
    ThumbBitmap {
        rect: RectF,
        thumb_id: u64,
        radius: f32,
    },
    PushClip(RectF),
    PopClip,
}

/// Unified key codes across Win32 & macOS AppKit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Left,
    Right,
    Up,
    Down,
    Escape,
    Space,
    Enter,
    Home,
    End,
    PageUp,
    PageDown,
    Plus,
    Minus,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Period,
    KeyF,
    KeyG,
    KeyI,
    KeyM,
    KeyO,
    KeyP,
    KeyR,
    KeyB,
    KeyW,
    KeyQ,
    KeyZ,
    KeyC,
    KeyH,
    KeyV,
    KeyT,
    Delete,
    Backspace,
    F1,
    F11,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorIcon {
    Default,
    ResizeNS,
    ResizeEW,
    Hand,
}

/// Unified window & input events forwarded from Win32 / AppKit into `jojiu_ui`.
#[derive(Debug, Clone)]
pub enum PlatformEvent {
    Resize { width: u32, height: u32, dpi_scale: f32 },
    MouseMove { x: f32, y: f32 },
    MouseDown { button: MouseButton, x: f32, y: f32, double_click: bool, ctrl: bool, shift: bool },
    MouseUp { button: MouseButton, x: f32, y: f32 },
    MouseWheel { delta_y: f32, x: f32, y: f32, ctrl: bool },
    KeyDown { key: KeyCode, ctrl: bool, shift: bool, alt: bool },
    DropFiles(Vec<PathBuf>),
    DisplayChanged,
    CloseRequested,
}
