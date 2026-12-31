// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! `jojiu_core`: Core foundation for Jojiu Viewer V2.
//!
//! Supported platforms ONLY:
//! - Windows 10 / Windows 11 (64-bit)
//! - macOS Apple Silicon (M-series, aarch64)
//!
//! Responsibilities:
//! - 3-tier hardware profiling (`HardwareProfile`, `HardwareTier`)
//! - Lossless multi-bit-depth pixel buffers (`Rgba8`, `Rgba16`, `RgbaF32`) with ICC/color-space metadata
//! - Physical linear-light color grading & `moxcms` ICC display color management
//! - Unified Lanczos-3 linear-light resampler
//! - Pyramid + Tile LRU cache with `FileStamp` concurrency guard

#[cfg(not(any(
    all(target_os = "windows", target_pointer_width = "64"),
    all(target_os = "macos", any(target_arch = "aarch64", target_arch = "x86_64")),
)))]
compile_error!(
    "jojiu_core 仅兼容 Windows 10 / Windows 11 (64位) 与 macOS (Apple Silicon / Intel 64位)，不支持其他系统或架构。"
);

pub mod color_linear;
pub mod error;
pub mod hardware;
pub mod lut3d;
pub mod pixel;
pub mod resample;
pub mod tile_cache;
pub mod vector2d;

pub use color_linear::{ColorGrade, LinearColorEngine};
pub use error::{CodecError, CodecResult};
pub use hardware::{GpuKind, HardwareProfile, HardwareTier};
pub use lut3d::{
    bake_lut3d_from_transform_16, bake_lut3d_from_transform_16_keyed, eval_gpu_color_transform,
    sample_lut3d_tetrahedral, GpuColorTransform, TransferFunction, LUT3D_SIZE,
};
pub use pixel::{
    ColorSpaceTag, ExifInfo, FalseColorMode, FormatCapability, FrameImage, FrameMetrics,
    MediaCategory, MediaFormat, PixelBuffer, PixelFormat, RawDemosaicUniform, RectU32,
};
pub use resample::{fast_downsample_box, resize_lanczos3_linear};
pub use tile_cache::{
    global_memory_budget, FileStamp, MemoryBudget, MemoryBudgetSnapshot, PyramidTileCache, TileKey,
};
pub use vector2d::{
    GpuVector2dScene, Vec2dGradStop, Vec2dImageOp, Vec2dOp, Vec2dPaint, Vec2dPathOp, Vec2dSeg,
    Vec2dSpread, Vec2dStroke,
};
