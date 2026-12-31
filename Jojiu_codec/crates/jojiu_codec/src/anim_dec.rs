//! Animated Image (GIF / WebP / APNG) & Multi-Page (ICO / Multi-IFD TIFF) Frame Engine.
//!
//! Enables frame-by-frame playback, stepping, single-frame PNG save, and full-sequence export
//! with zero extra crate dependencies.

use image::AnimationDecoder;
use jojiu_core::{CodecError, CodecResult, MediaFormat};
use std::io::Cursor;
use std::path::Path;

#[derive(Clone)]
pub struct AnimFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Delay in milliseconds (0 for static multi-page documents like ICO/TIFF).
    pub delay_ms: u32,
}

#[derive(Clone)]
pub struct AnimatedSequence {
    pub frames: Vec<AnimFrame>,
    pub is_multipage: bool,
    pub label: String,
}

impl AnimatedSequence {
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}

/// Maximum number of frames and total RGBA bytes decoded into RAM to prevent OOM on gigantic animations.
const MAX_ANIM_FRAMES: usize = 600;
const MAX_ANIM_BYTES: usize = 192 * 1024 * 1024;

/// Decode all frames of a GIF, animated WebP, APNG, AVIFS, FLC/FLI, MNG, Amiga ANIM,
/// HEICS/HEIFS sequence, or multi-size ICO using default memory budget.
/// Returns `Ok(None)` if the image is a single static frame (so normal pipeline handles it).
pub fn decode_animation_or_multipage(
    bytes: &[u8],
    format: MediaFormat,
) -> CodecResult<Option<AnimatedSequence>> {
    decode_animation_or_multipage_budgeted(bytes, format, None, MAX_ANIM_FRAMES, MAX_ANIM_BYTES)
}

/// Hardware-budget-aware animation & multi-page sequence decoder.
/// Low-RAM systems (<=2 GB) pass a tight `max_bytes` (e.g. 20 MB) to stay strictly under RAM limits.
pub fn decode_animation_or_multipage_budgeted(
    bytes: &[u8],
    format: MediaFormat,
    path: Option<&Path>,
    max_frames: usize,
    max_bytes: usize,
) -> CodecResult<Option<AnimatedSequence>> {
    let mf = max_frames.clamp(2, MAX_ANIM_FRAMES);
    let mb = max_bytes.clamp(4 * 1024 * 1024, MAX_ANIM_BYTES);

    // Pure-Rust zero-dependency retro & modern animations first (works offline without FFmpeg!)
    if crate::retro_anim_dec::is_flic_bytes(bytes) {
        if let Ok(seq) = crate::retro_anim_dec::decode_flic_sequence(bytes, mf, mb) {
            if seq.frames.len() > 1 {
                return Ok(Some(seq));
            }
        }
        if let Some(p) = path {
            return crate::video_dec::decode_sequence_frames_ffmpeg(p, mf, mb);
        }
        return Ok(None);
    }
    if crate::retro_anim_dec::is_mng_bytes(bytes) {
        if let Ok(seq) = crate::retro_anim_dec::decode_mng_sequence(bytes, mf, mb) {
            if seq.frames.len() > 1 {
                return Ok(Some(seq));
            }
        }
        return Ok(None);
    }
    if crate::retro_anim_dec::is_iff_anim_bytes(bytes) {
        if let Ok(seq) = crate::retro_anim_dec::decode_iff_anim_sequence(bytes, mf, mb) {
            if seq.frames.len() > 1 {
                return Ok(Some(seq));
            }
        }
        return Ok(None);
    }
    if crate::avif_dec::is_avif_or_avis_bytes(bytes) {
        return crate::avif_dec::decode_avif_animation(bytes, mf, mb);
    }

    match format {
        MediaFormat::Gif => decode_gif_frames(bytes, mf, mb),
        MediaFormat::WebP => decode_webp_frames(bytes, mf, mb),
        MediaFormat::Png | MediaFormat::Apng => decode_apng_frames(bytes, mf, mb),
        MediaFormat::Ico => decode_ico_pages(bytes),
        MediaFormat::LiveAnim | MediaFormat::HeifAvif => {
            if let Some(p) = path {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let is_heif_seq = matches!(ext.as_str(), "heics" | "heifs")
                    || (bytes.len() >= 12
                        && &bytes[4..8] == b"ftyp"
                        && matches!(&bytes[8..12], b"msf1" | b"heis" | b"hevs"));
                if is_heif_seq {
                    return crate::video_dec::decode_sequence_frames_ffmpeg(p, mf, mb);
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn decode_gif_frames(
    bytes: &[u8],
    max_frames: usize,
    max_bytes: usize,
) -> CodecResult<Option<AnimatedSequence>> {
    let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
        .map_err(|e| CodecError::DecodeFailed(format!("GIF 解码失败: {e}")))?;
    let mut frames = Vec::new();
    let mut total_bytes = 0usize;
    for frame_res in decoder.into_frames().take(max_frames) {
        let Ok(frame) = frame_res else {
            if !frames.is_empty() {
                break;
            }
            continue;
        };
        let (num, den) = frame.delay().numer_denom_ms();
        let raw_ms = if den > 0 { num / den } else { 100 };
        // Match browser & OS viewer GIF89a standard: 0ms or 10ms delays normalize to 100ms (10 FPS),
        // while >= 20ms (e.g. 20ms = 50 FPS, 30ms = 33 FPS) keeps exact authored timing!
        let delay_ms = if raw_ms < 20 { 100 } else { raw_ms };
        let buf = frame.into_buffer();
        let (w, h) = buf.dimensions();
        let raw = buf.into_raw();
        total_bytes = total_bytes.saturating_add(raw.len());
        frames.push(AnimFrame {
            width: w,
            height: h,
            rgba: raw,
            delay_ms,
        });
        if total_bytes >= max_bytes {
            break;
        }
    }
    if frames.len() <= 1 {
        return Ok(None);
    }
    Ok(Some(AnimatedSequence {
        frames,
        is_multipage: false,
        label: "GIF 动图".into(),
    }))
}

fn decode_webp_frames(
    bytes: &[u8],
    max_frames: usize,
    max_bytes: usize,
) -> CodecResult<Option<AnimatedSequence>> {
    let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))
        .map_err(|e| CodecError::DecodeFailed(format!("WebP 解码失败: {e}")))?;
    if !decoder.has_animation() {
        return Ok(None);
    }
    let mut frames = Vec::new();
    let mut total_bytes = 0usize;
    for frame_res in decoder.into_frames().take(max_frames) {
        let Ok(frame) = frame_res else {
            if !frames.is_empty() {
                break;
            }
            continue;
        };
        let (num, den) = frame.delay().numer_denom_ms();
        let raw_ms = if den > 0 { num / den } else { 66 };
        let delay_ms = if raw_ms == 0 { 66 } else { raw_ms.max(16) };
        let buf = frame.into_buffer();
        let (w, h) = buf.dimensions();
        let raw = buf.into_raw();
        total_bytes = total_bytes.saturating_add(raw.len());
        frames.push(AnimFrame {
            width: w,
            height: h,
            rgba: raw,
            delay_ms,
        });
        if total_bytes >= max_bytes {
            break;
        }
    }
    if frames.len() <= 1 {
        return Ok(None);
    }
    Ok(Some(AnimatedSequence {
        frames,
        is_multipage: false,
        label: "WebP 动图".into(),
    }))
}

fn decode_apng_frames(
    bytes: &[u8],
    max_frames: usize,
    max_bytes: usize,
) -> CodecResult<Option<AnimatedSequence>> {
    let decoder = image::codecs::png::PngDecoder::new(Cursor::new(bytes))
        .map_err(|e| CodecError::DecodeFailed(format!("PNG 解码失败: {e}")))?;
    if !decoder.is_apng().unwrap_or(false) {
        return Ok(None);
    }
    let apng = decoder
        .apng()
        .map_err(|e| CodecError::DecodeFailed(format!("APNG 解码失败: {e}")))?;
    let mut frames = Vec::new();
    let mut total_bytes = 0usize;
    for frame_res in apng.into_frames().take(max_frames) {
        let Ok(frame) = frame_res else {
            if !frames.is_empty() {
                break;
            }
            continue;
        };
        let (num, den) = frame.delay().numer_denom_ms();
        let raw_ms = if den > 0 { num / den } else { 66 };
        let delay_ms = if raw_ms == 0 { 66 } else { raw_ms.max(16) };
        let buf = frame.into_buffer();
        let (w, h) = buf.dimensions();
        let raw = buf.into_raw();
        total_bytes = total_bytes.saturating_add(raw.len());
        frames.push(AnimFrame {
            width: w,
            height: h,
            rgba: raw,
            delay_ms,
        });
        if total_bytes >= max_bytes {
            break;
        }
    }
    if frames.len() <= 1 {
        return Ok(None);
    }
    Ok(Some(AnimatedSequence {
        frames,
        is_multipage: false,
        label: "APNG 动图".into(),
    }))
}

/// Parse multi-resolution ICO directory entries and decode each embedded icon image.
fn decode_ico_pages(bytes: &[u8]) -> CodecResult<Option<AnimatedSequence>> {
    if bytes.len() < 6 {
        return Ok(None);
    }
    let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
    let ico_type = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if reserved != 0 || (ico_type != 1 && ico_type != 2) || count <= 1 {
        return Ok(None);
    }

    let mut frames = Vec::new();
    for i in 0..count.min(32) {
        let off = 6 + i * 16;
        if off + 16 > bytes.len() {
            break;
        }
        let img_size = u32::from_le_bytes([
            bytes[off + 8],
            bytes[off + 9],
            bytes[off + 10],
            bytes[off + 11],
        ]) as usize;
        let img_off = u32::from_le_bytes([
            bytes[off + 12],
            bytes[off + 13],
            bytes[off + 14],
            bytes[off + 15],
        ]) as usize;
        if img_off + img_size > bytes.len() || img_size < 16 {
            continue;
        }
        let slice = &bytes[img_off..img_off + img_size];
        // Build a synthetic 1-entry ICO wrapper so `image::codecs::ico` decodes both PNG and BMP DIB cleanly!
        let mut single_ico = Vec::with_capacity(22 + img_size);
        single_ico.extend_from_slice(&[0, 0, bytes[2], bytes[3], 1, 0]);
        single_ico.extend_from_slice(&bytes[off..off + 12]);
        single_ico.extend_from_slice(&22u32.to_le_bytes());
        single_ico.extend_from_slice(slice);

        if let Ok(img) = image::load_from_memory_with_format(&single_ico, image::ImageFormat::Ico) {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            frames.push(AnimFrame {
                width: w,
                height: h,
                rgba: rgba.into_raw(),
                delay_ms: 0,
            });
        }
    }

    if frames.len() <= 1 {
        return Ok(None);
    }
    Ok(Some(AnimatedSequence {
        frames,
        is_multipage: true,
        label: "多尺寸 ICO".into(),
    }))
}

/// Export a single RGBA frame as a PNG file.
pub fn save_rgba_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> CodecResult<()> {
    let img = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| CodecError::DecodeFailed("帧缓冲区尺寸不匹配".into()))?;
    img.save_with_format(path, image::ImageFormat::Png)
        .map_err(|e| CodecError::DecodeFailed(format!("保存 PNG 失败: {e}")))
}

/// Export all frames of an `AnimatedSequence` as numbered PNG files into `out_dir`.
pub fn export_sequence_pngs(
    seq: &AnimatedSequence,
    out_dir: &Path,
    stem: &str,
) -> CodecResult<usize> {
    std::fs::create_dir_all(out_dir).map_err(CodecError::Io)?;
    for (idx, frame) in seq.frames.iter().enumerate() {
        let filename = format!("{stem}_frame_{:04}.png", idx + 1);
        save_rgba_png(&out_dir.join(filename), frame.width, frame.height, &frame.rgba)?;
    }
    Ok(seq.frames.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_multiframe_gif_with_normalized_delays() {
        use image::codecs::gif::GifEncoder;
        use image::{Delay, Frame, RgbaImage};
        let mut gif_bytes = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut gif_bytes);
            let f0 = Frame::from_parts(
                RgbaImage::from_pixel(16, 16, image::Rgba([255, 0, 0, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(0, 1), // 0ms -> normalized to 100ms
            );
            let f1 = Frame::from_parts(
                RgbaImage::from_pixel(16, 16, image::Rgba([0, 255, 0, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(50, 1), // 50ms preserved
            );
            let f2 = Frame::from_parts(
                RgbaImage::from_pixel(16, 16, image::Rgba([0, 0, 255, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(80, 1),
            );
            enc.encode_frames([f0, f1, f2]).unwrap();
        }
        let seq = decode_animation_or_multipage(&gif_bytes, MediaFormat::Gif)
            .unwrap()
            .expect("must decode 3-frame animated GIF");
        assert!(!seq.is_multipage);
        assert_eq!(seq.frames.len(), 3);
        assert_eq!(seq.frames[0].delay_ms, 100);
        assert_eq!(seq.frames[1].delay_ms, 50);
        assert_eq!(seq.frames[2].delay_ms, 80);
    }
}
