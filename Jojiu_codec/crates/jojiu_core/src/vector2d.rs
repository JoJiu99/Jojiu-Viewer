// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Platform-agnostic 2D hardware vector scene representation shared between
//! `jojiu_codec` (SVG / CDR / EPS exporter), `jojiu_ui`, and `jojiu_render`
//! (Windows Direct2D 1.1 GPU `ID2D1PathGeometry` + macOS CoreGraphics `CGPath`).
//!
//! Enables **DWG-grade 0-latency, 0-mosaic, 60–240 FPS** real-time zoom & pan up to 10000%
//! with zero background CPU raster ROI waiting!

use std::sync::Arc;

/// Single path segment in SVG root coordinate space `[0..scene.width, 0..scene.height]`.
#[derive(Debug, Clone, Copy)]
pub enum Vec2dSeg {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

#[derive(Debug, Clone, Copy)]
pub struct Vec2dGradStop {
    pub offset: f32,
    pub rgba: [f32; 4],
}

/// Spread mode for linear / radial gradients (`0 = Pad`, `1 = Reflect`, `2 = Repeat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vec2dSpread {
    Pad,
    Reflect,
    Repeat,
}

#[derive(Debug, Clone)]
pub enum Vec2dPaint {
    Solid([f32; 4]),
    LinearGradient {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        /// Affine 2D transform `[sx, ky, kx, sy, tx, ty]` mapping gradient space -> SVG root space.
        transform: [f32; 6],
        spread: Vec2dSpread,
        stops: Vec<Vec2dGradStop>,
    },
    RadialGradient {
        cx: f32,
        cy: f32,
        fx: f32,
        fy: f32,
        r: f32,
        /// Affine 2D transform `[sx, ky, kx, sy, tx, ty]` mapping gradient space -> SVG root space.
        transform: [f32; 6],
        spread: Vec2dSpread,
        stops: Vec<Vec2dGradStop>,
    },
}

#[derive(Debug, Clone)]
pub struct Vec2dStroke {
    pub paint: Vec2dPaint,
    pub width: f32,
    /// `0 = Butt`, `1 = Round`, `2 = Square`.
    pub line_cap: u8,
    /// `0 = Miter`, `1 = Round`, `2 = Bevel`.
    pub line_join: u8,
    pub miter_limit: f32,
    pub dash_array: Vec<f32>,
    pub dash_offset: f32,
}

#[derive(Debug, Clone)]
pub struct Vec2dPathOp {
    pub segs: Vec<Vec2dSeg>,
    /// Axis-aligned bounding box in SVG root space `[min_x, min_y, max_x, max_y]` (including stroke pad).
    pub bbox: [f32; 4],
    pub fill: Option<Vec2dPaint>,
    pub fill_even_odd: bool,
    pub stroke: Option<Vec2dStroke>,
    /// `true` => stroke drawn before fill (`paint-order: stroke`).
    pub stroke_first: bool,
}

#[derive(Debug, Clone)]
pub struct Vec2dImageOp {
    pub width: u32,
    pub height: u32,
    /// Straight RGBA8 pixels (`width * height * 4`).
    pub rgba: Arc<Vec<u8>>,
    /// Affine 2D transform `[sx, ky, kx, sy, tx, ty]` mapping image pixel space `[0..w, 0..h]` -> SVG root space.
    pub transform: [f32; 6],
    pub bbox: [f32; 4],
    pub opacity: f32,
}

#[derive(Debug, Clone)]
pub enum Vec2dOp {
    Path(Vec2dPathOp),
    Image(Vec2dImageOp),
    PushClip {
        segs: Vec<Vec2dSeg>,
        even_odd: bool,
        bbox: [f32; 4],
        /// Index of the matching `PopClip` op so viewport culling can skip entire off-screen clip subtrees in O(1).
        pop_index: usize,
    },
    PopClip,
    PushOpacity {
        alpha: f32,
        bbox: [f32; 4],
        pop_index: usize,
    },
    PopOpacity,
}

/// Complete compiled 2D vector scene ready for zero-latency hardware GPU rendering.
#[derive(Debug, Clone)]
pub struct GpuVector2dScene {
    pub width: f32,
    pub height: f32,
    pub ops: Vec<Vec2dOp>,
}
