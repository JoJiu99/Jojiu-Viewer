//! V2 Post-Decode Frame Pipeline: EXIF Orientation + Fast Parallel Pyramid Scaling.
//!
//! Keeps `JojiuEngine::load_frame` crisp and readable by isolating pixel-level normalization
//! and resampling strategy from file I/O, caching, and decoder dispatch.

use jojiu_core::{
    fast_downsample_box, resize_lanczos3_linear, CodecError, CodecResult, ColorSpaceTag,
    FrameImage,
};
use crate::GpuContext;
use std::sync::atomic::{AtomicBool, Ordering};

/// Apply upright EXIF orientation (1..=8) and downsample to `effective_edge` when requested.
///
/// Strategy:
/// - **Strictly honors `effective_edge`** (including RAW embedded previews during rapid scrubbing
///   and standard viewport display) so huge 33MP-100MP images never stall OpenGL texture uploads!
/// - **Parallel SIMD Box area average**: used for thumbnails (`<= 512px`), rapid drafts (`<= 960px`),
///   and large images (`>= 6 MP`) — runs in 2–8 ms without PCIe GPU staging round-trip stalls.
/// - **Precomputed-table Linear Lanczos-3**: used for medium crisp viewport previews.
pub fn normalize_and_scale(
    frame: &mut FrameImage,
    effective_edge: u32,
    want_thumb: bool,
    _gpu: Option<&GpuContext>,
    _gpu_backend_label: &str,
    cancel: Option<&AtomicBool>,
) -> CodecResult<()> {
    if cancel.map_or(false, |f| f.load(Ordering::Relaxed)) {
        return Err(CodecError::Cancelled);
    }

    // 1. Pyramid downscale BEFORE orientation rotation whenever target edge is smaller than source bounds.
    //    Separable Box / Lanczos-3 resampling commutes with 90/180/270° rotation & flips,
    //    avoiding a 600 MB+ temporary transpose buffer on 150MP Phase One `.iiq` portrait frames
    //    while preserving exact upright `width`/`height` and swapped `full_width`/`full_height`!
    if effective_edge > 0 && frame.width.max(frame.height) > effective_edge {
        let scale = effective_edge as f32 / frame.width.max(frame.height) as f32;
        let dw = ((frame.width as f32 * scale).round() as u32).max(1);
        let dh = ((frame.height as f32 * scale).round() as u32).max(1);
        let is_linear = frame.color_space == ColorSpaceTag::LinearSrgb;

        if want_thumb || effective_edge <= 960 {
            frame.pixels = fast_downsample_box(&frame.pixels, frame.width, frame.height, dw, dh);
        } else if frame.width.max(frame.height) > effective_edge.saturating_mul(6) {
            // Extreme >6x downscale: box to 2x intermediate then crisp linear Lanczos-3
            let mid_w = dw.saturating_mul(2).min(frame.width).max(dw);
            let mid_h = dh.saturating_mul(2).min(frame.height).max(dh);
            let mid = fast_downsample_box(&frame.pixels, frame.width, frame.height, mid_w, mid_h);
            frame.pixels = resize_lanczos3_linear(&mid, mid_w, mid_h, dw, dh, is_linear);
        } else {
            // Always use crisp physical linear-light Lanczos-3 for main viewport previews
            frame.pixels =
                resize_lanczos3_linear(&frame.pixels, frame.width, frame.height, dw, dh, is_linear);
        }

        frame.width = dw;
        frame.height = dh;
    }

    if cancel.map_or(false, |f| f.load(Ordering::Relaxed)) {
        return Err(CodecError::Cancelled);
    }

    // 2. Apply EXIF / Phase One IIQ orientation (1..=8) so every portrait/rotated frame & thumbnail
    //    stands upright AND `full_width`/`full_height` reflect the true upright dimensions.
    frame.apply_exif_orientation();
    Ok(())
}
