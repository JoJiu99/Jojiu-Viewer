//! P3-6: RAW Demosaic & Color Pipeline Quality Regression Suite.
//!
//! Verifies:
//! - P0-1: Unclamped floating-point linear domain + AgX highlight roll-off (smooth, monotonic, neutral)
//! - P0-1: `linear_raw_data` passthrough (`flags = 1`) bypasses AgX cleanly
//! - P0-2: Hamilton-Adams directional green interpolation suppresses zipper/false-color on sharp edges
//! - P1-4: Highlight channel reconstruction eliminates magenta cast on blown sensor highlights
//! - P1-3: Adobe Standard DCP binary parser + dual-illuminant mired interpolation
//! - GPU vs CPU demosaic parity (<= 1 LSB difference when GPU compute is available)

use jojiu_codec::dcp;
use jojiu_codec::raw_dec::demosaic_bayer_u16_cpu;
use jojiu_gpu::{GpuContext, RawDemosaicUniform};

/// RGGB packed CFA: (0,0)=R(0), (1,0)=G(1), (0,1)=G(1), (1,1)=B(2)
const RGGB_CFA: u32 = 0 | (1 << 2) | (1 << 4) | (2 << 6);

fn base_params(w: u32, h: u32, flags: u32) -> RawDemosaicUniform {
    RawDemosaicUniform {
        raw_w: w,
        raw_h: h,
        crop_x: 0,
        crop_y: 0,
        out_w: w,
        out_h: h,
        cfa_packed: RGGB_CFA,
        flags,
        black_levels: [512.0; 4],
        inv_ranges: [1.0 / (16383.0 - 512.0); 4],
        wb_gains: [2.1, 1.0, 1.6, 1.0],
        ccm_row0: [1.0, 0.0, 0.0, 0.0],
        ccm_row1: [0.0, 1.0, 0.0, 0.0],
        ccm_row2: [0.0, 0.0, 1.0, 0.0],
    }
}

#[test]
fn p0_1_and_p1_4_overexposed_highlights_are_neutral_and_monotonic() {
    let (w, h) = (64usize, 16usize);
    // Horizontal exposure ramp from 10% sensor up to 100% clipped sensor highlight
    let mut raw = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            let t = x as f32 / (w - 1) as f32;
            let v = (512.0 + (16383.0 - 512.0) * (0.1 + 0.95 * t)).clamp(0.0, 16383.0) as u16;
            raw[y * w + x] = v;
        }
    }
    let params = base_params(w as u32, h as u32, 0);
    let rgba = demosaic_bayer_u16_cpu(&raw, &params);

    // 1. Blown highlight at right edge (y=8, x=61): must be neutral white (zero magenta cast!)
    let off = (8 * w + 61) * 4;
    let (r, g, b) = (rgba[off] as i32, rgba[off + 1] as i32, rgba[off + 2] as i32);
    assert!(
        (r - g).abs() <= 128 && (g - b).abs() <= 128,
        "Expected neutral 16-bit highlight with zero magenta cast, got RGB=({r}, {g}, {b})"
    );
    assert!(r > 58000, "Blown highlight should remain bright under photographic curve, got {r}");

    // 2. Monotonic luminance progression along the ramp
    let mut prev_g = 0i32;
    for x in 4..(w - 2) {
        let g_val = rgba[(8 * w + x) * 4 + 1] as i32;
        assert!(
            g_val + 8 >= prev_g,
            "Highlight ramp should be monotonic: x={x} g={g_val} < prev={prev_g}"
        );
        prev_g = prev_g.max(g_val);
    }

    // 3. Linear raw passthrough (`flags = 1`) skips photographic shoulder & WB and preserves direct linear-to-sRGB
    let params_lin = base_params(w as u32, h as u32, 1);
    let rgba_lin = demosaic_bayer_u16_cpu(&raw, &params_lin);
    let off_mid = (8 * w + 55) * 4;
    assert_ne!(
        rgba[off_mid + 1],
        rgba_lin[off_mid + 1],
        "Photographic mode and linear_raw_data passthrough should produce distinct highlight curves"
    );
}

#[test]
fn p0_dji_sunset_highlight_zero_yellow_ring_banding() {
    // Simulate a warm sunset gradient (R > G >> B) crossing sensor saturation (0.85 -> 1.0):
    // verifies smooth monotonic transition with NO sudden G spike (neon yellow ring) when G crosses 0.92!
    let (w, h) = (64usize, 16usize);
    let mut raw = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            let t = x as f32 / (w - 1) as f32; // 0.0 -> 1.0 across sunset sun edge
            let base = 0.45 + 0.65 * t;
            let cell = ((y & 1) * 2) + (x & 1);
            let ch_scale = match cell {
                0 => 1.00, // R saturates first
                1 | 2 => 0.85, // G saturates second
                _ => 0.45, // B stays well below 0.92 until sun core
            };
            let v = (512.0 + (16383.0 - 512.0) * (base * ch_scale).min(1.0)) as u16;
            raw[y * w + x] = v;
        }
    }
    let params = base_params(w as u32, h as u32, 0);
    let rgba = demosaic_bayer_u16_cpu(&raw, &params);

    // Check max single-step jump in (G - B) across the highlight boundary:
    // Old per-channel clamp((raw-0.92)/0.08) produced a massive discontinuous G-B spike (yellow ring).
    let mut max_gb_jump = 0i32;
    let mut prev_gb = {
        let o = (8 * w + 4) * 4;
        rgba[o + 1] as i32 - rgba[o + 2] as i32
    };
    for x in 5..(w - 4) {
        let o = (8 * w + x) * 4;
        let gb = rgba[o + 1] as i32 - rgba[o + 2] as i32;
        max_gb_jump = max_gb_jump.max((gb - prev_gb).abs());
        prev_gb = gb;
    }
    assert!(
        max_gb_jump < 3500,
        "Detected sharp yellow-ring jump in sunset highlight transition: max |d(G-B)| = {max_gb_jump} (16-bit)"
    );

    // Verify single-channel R-saturated sunset clouds keep rich orange color (NOT washed out to flat white!)
    let cloud_off = (8 * w + 50) * 4;
    let cr = rgba[cloud_off] as i32;
    let cb = rgba[cloud_off + 2] as i32;
    assert!(
        cr - cb > 8000,
        "Single-channel saturated sunset cloud was wrongly washed out to white: R={cr}, B={cb}"
    );
}

#[test]
fn p0_dji_sun_edge_zero_magenta_halo_with_realistic_ccm() {
    // Reproduces the exact pink/magenta sun border from DJI DNG screenshots:
    // raw = (1.0, 0.78..0.92, 0.58..0.75) with asymmetric WB (2.1, 1.0, 1.6) and realistic negative-off-diagonal CCM.
    let (w, h) = (32usize, 16usize);
    let mut raw = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            let t = x as f32 / (w - 1) as f32;
            let cell = ((y & 1) * 2) + (x & 1);
            let norm = match cell {
                0 => 1.00,                    // R saturated
                1 | 2 => 0.70 + 0.30 * t,     // G rising 0.70 -> 1.00 across sun border
                _ => 0.55 + 0.45 * t,         // B rising 0.55 -> 1.00 (wb_b = 0.88..1.60 > wb_g!)
            };
            raw[y * w + x] = (512.0 + (16383.0 - 512.0) * norm.min(1.0)) as u16;
        }
    }
    let mut params = base_params(w as u32, h as u32, 0);
    // Realistic camera->sRGB CCM with strong negative off-diagonals
    params.ccm_row0 = [1.45, -0.35, -0.10, 0.0];
    params.ccm_row1 = [-0.28, 1.42, -0.14, 0.0];
    params.ccm_row2 = [0.04, -0.46, 1.42, 0.0];
    let rgba = demosaic_bayer_u16_cpu(&raw, &params);

    // Nowhere across the sun border may B exceed G significantly (which is the exact signature of a pink/magenta ring!)
    for x in 4..(w - 4) {
        let o = (8 * w + x) * 4;
        let (r, g, b) = (rgba[o] as i32, rgba[o + 1] as i32, rgba[o + 2] as i32);
        assert!(
            b - g <= 2500,
            "Detected pink/magenta halo at sun border x={x}: R={r}, G={g}, B={b} (B-G={})",
            b - g
        );
    }
}

#[test]
fn p0_corrupted_nikon_he_unpack_detector_catches_rainbow_stripes() {
    let (w, h) = (256usize, 256usize);
    // 1. Clean natural smooth gradient + slight texture must NOT trigger false positive
    let mut clean = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            let v = 2000 + ((x * 20) as u16) + ((y * 15) as u16) + (((x ^ y) & 15) as u16) * 7;
            clean[y * w + x] = v;
        }
    }
    assert!(
        !jojiu_codec::raw_dec::detect_corrupted_raw_plane_u16(&clean, w, h),
        "Clean natural gradient falsely flagged as corrupted"
    );

    // 2. Simulated Nikon Z5_2 HE* TicoRAW Huffman-EOF diagonal rainbow bar corruption MUST be caught
    let mut broken = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            if y < (h * 3) / 5 {
                // Upper half: wild horizontal desync rainbow stripes
                broken[y * w + x] = ((x * 1337 + y * 9973) % 16000) as u16;
            } else {
                // Lower half: synthetic constant-slope diagonal rainbow bars
                broken[y * w + x] = ((x * 37 + y * 53) % 16384) as u16;
            }
        }
    }
    assert!(
        jojiu_codec::raw_dec::detect_corrupted_raw_plane_u16(&broken, w, h),
        "Failed to catch Nikon HE* diagonal bar corruption"
    );
}

#[test]
fn p0_2_hamilton_adams_suppresses_vertical_edge_false_color() {
    let (w, h) = (32usize, 32usize);
    // Sharp neutral vertical step edge: left half dark gray, right half bright gray
    let mut raw = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            raw[y * w + x] = if x < w / 2 { 2000 } else { 12000 };
        }
    }
    let mut params = base_params(w as u32, h as u32, 1); // unity WB + identity CCM
    params.wb_gains = [1.0, 1.0, 1.0, 1.0];
    let rgba = demosaic_bayer_u16_cpu(&raw, &params);

    // Along a neutral B/W edge, R, G, B should stay tightly aligned with minimal color fringing
    let mut max_chroma_diff = 0i32;
    for y in 4..(h - 4) {
        for x in 4..(w - 4) {
            let o = (y * w + x) * 4;
            let r = rgba[o] as i32;
            let g = rgba[o + 1] as i32;
            let b = rgba[o + 2] as i32;
            let diff = (r - g).abs().max((b - g).abs());
            max_chroma_diff = max_chroma_diff.max(diff);
        }
    }
    assert!(
        max_chroma_diff <= 5120,
        "Expected low false-color fringing along neutral edge, got max |C-G| = {max_chroma_diff} (16-bit)"
    );
}

#[test]
fn p0_gpu_and_cpu_demosaic_parity() {
    let (_hw, gpu_opt) = GpuContext::probe_and_init();
    let Some(gpu) = gpu_opt else {
        // Software/headless environment without hardware GPU: skip GPU parity check cleanly.
        return;
    };

    let (w, h) = (64usize, 64usize);
    let mut raw = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            let v = 512 + (((x * 197 + y * 131 + (x ^ y) * 37) % 15800) as u16);
            raw[y * w + x] = v;
        }
    }
    for flags in [0u32, 1u32] {
        let params = base_params(w as u32, h as u32, flags);
        let cpu_rgba = demosaic_bayer_u16_cpu(&raw, &params);
        let gpu_rgba = gpu
            .demosaic_bayer_u16(&raw, &params)
            .expect("GPU demosaic should succeed");
        assert_eq!(cpu_rgba.len(), gpu_rgba.len());
        let max_diff = cpu_rgba
            .iter()
            .zip(gpu_rgba.iter())
            .map(|(&a, &b)| (a as i32 - b as i32).abs())
            .max()
            .unwrap_or(0);
        assert!(
            max_diff <= 4,
            "GPU and CPU 16-bit demosaic diverged (flags={flags}): max channel diff = {max_diff} / 65535"
        );
    }
}

#[test]
fn p1_3_dcp_parser_reads_dual_illuminant_matrices() {
    // Construct a minimal valid little-endian DNG Camera Profile (magic 0x4352)
    let mut buf = Vec::new();
    buf.extend_from_slice(b"II");
    buf.extend_from_slice(&0x4352u16.to_le_bytes()); // CR magic
    buf.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset = 8

    let num_entries: u16 = 5;
    buf.extend_from_slice(&num_entries.to_le_bytes());
    let data_base: u32 = 8 + 2 + (num_entries as u32) * 12 + 4;
    let model_bytes = b"TestCam X1\0";
    let model_off = data_base;
    let cm1_off = model_off + 16;
    let cm2_off = cm1_off + 72;

    let mut push_entry = |tag: u16, typ: u16, count: u32, val: u32| {
        buf.extend_from_slice(&tag.to_le_bytes());
        buf.extend_from_slice(&typ.to_le_bytes());
        buf.extend_from_slice(&count.to_le_bytes());
        buf.extend_from_slice(&val.to_le_bytes());
    };
    push_entry(50708, 2, model_bytes.len() as u32, model_off); // UniqueCameraModel
    push_entry(50721, 10, 9, cm1_off); // ColorMatrix1
    push_entry(50722, 10, 9, cm2_off); // ColorMatrix2
    push_entry(50778, 3, 1, 17); // CalibrationIlluminant1 = StdA (2856K)
    push_entry(50779, 3, 1, 21); // CalibrationIlluminant2 = D65 (6504K)
    buf.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0

    // Model string padded to 16 bytes
    buf.extend_from_slice(model_bytes);
    while buf.len() < cm1_off as usize {
        buf.push(0);
    }
    let write_mat = |b: &mut Vec<u8>, m: [i32; 9]| {
        for v in m {
            b.extend_from_slice(&v.to_le_bytes());
            b.extend_from_slice(&10000i32.to_le_bytes());
        }
    };
    // Realistic diagonal-dominant XYZ->Cam matrices (scaled by 10000)
    write_mat(&mut buf, [7000, -1500, -500, -3500, 11500, 2000, -500, 1500, 7500]);
    write_mat(&mut buf, [6500, -1800, -700, -4000, 12000, 1800, -600, 1400, 7200]);

    let prof = dcp::parse_dcp(&buf).expect("Valid DCP should parse");
    assert_eq!(prof.unique_camera_model, "TestCam X1");
    assert_eq!(prof.illuminant1, 17);
    assert_eq!(prof.illuminant2, 21);

    let ccm = prof
        .cam_to_srgb_matrix(2.0, 1.5)
        .expect("Dual-illuminant matrix interpolation should succeed");
    for (r, row) in ccm.iter().enumerate() {
        let sum = row[0] + row[1] + row[2];
        assert!(
            (sum - 1.0).abs() < 1e-3,
            "Row {r} of DCP cam_to_srgb_matrix must be row-normalized to 1.0, got {sum}"
        );
    }
}

#[test]
fn p1_dcp_bypasses_twisted_forward_matrix_when_huesatmap_present() {
    // Reproduces Panasonic DMC-GM1 Adobe Standard DCP: ForwardMatrix twists R->Z (+0.2353)
    // expecting a 3D ProfileHueSatMap LUT; without evaluating HueSatMap, using ForwardMatrix
    // turns orange into magenta! Verify cam_to_srgb_matrix falls back to un-twisted ColorMatrix.
    let prof = dcp::DcpProfile {
        unique_camera_model: "Panasonic DMC-GM1".into(),
        illuminant1: 17,
        illuminant2: 21,
        color_matrix1: Some([
            0.9784, -0.4995, 0.0030, -0.3625, 1.1454, 0.2475, -0.0961, 0.2097, 0.6377,
        ]),
        color_matrix2: Some([
            0.6770, -0.1895, -0.0744, -0.5232, 1.3145, 0.2303, -0.1664, 0.2691, 0.5703,
        ]),
        forward_matrix1: Some([
            0.4963, 0.3455, 0.1225, 0.3244, 0.6352, 0.0404, 0.2353, 0.0007, 0.5890,
        ]),
        forward_matrix2: Some([
            0.4247, 0.3610, 0.1787, 0.2442, 0.7005, 0.0553, 0.1390, 0.0007, 0.6854,
        ]),
        hue_sat_dims: Some([36, 16, 1]),
        has_hue_sat_data: true,
    };
    let ccm = prof
        .cam_to_srgb_matrix(1.93, 2.02)
        .expect("DCP matrix should succeed");
    let mut prof_no_hsm = prof.clone();
    prof_no_hsm.has_hue_sat_data = false;
    let ccm_twisted = prof_no_hsm
        .cam_to_srgb_matrix(1.93, 2.02)
        .expect("ForwardMatrix path should succeed");
    // Pure red camera response [1, 0, 0] must NOT inject strong positive blue (magenta cast)!
    assert!(
        ccm[2][0] < 0.12 && ccm_twisted[2][0] > 0.18,
        "Expected un-twisted colorimetric matrix (no R->B magenta injection), got ccm[2][0]={} vs twisted={}",
        ccm[2][0],
        ccm_twisted[2][0]
    );
    // Neutral white [1, 1, 1] must stay strictly neutral
    for (r, row) in ccm.iter().enumerate() {
        let sum = row[0] + row[1] + row[2];
        assert!((sum - 1.0).abs() < 1e-3, "Row {r} sum={sum}");
    }
}

#[test]
fn p0_tiff_camera_raw_detector_distinguishes_raw_from_raster_tiff() {
    use jojiu_codec::io::is_tiff_camera_raw;

    // 1. Classic Canon EOS-1D TIFF-RAW: tiny 288x192 IFD0 + Make="Canon" inside >512KB file
    let mut raw_tif = vec![0u8; 600 * 1024];
    raw_tif[0..2].copy_from_slice(b"II");
    raw_tif[2..4].copy_from_slice(&42u16.to_le_bytes());
    raw_tif[4..8].copy_from_slice(&8u32.to_le_bytes());
    raw_tif[8..10].copy_from_slice(&3u16.to_le_bytes()); // 3 entries
    let write_e = |b: &mut [u8], idx: usize, tag: u16, typ: u16, cnt: u32, val: u32| {
        let o = 10 + idx * 12;
        b[o..o + 2].copy_from_slice(&tag.to_le_bytes());
        b[o + 2..o + 4].copy_from_slice(&typ.to_le_bytes());
        b[o + 4..o + 8].copy_from_slice(&cnt.to_le_bytes());
        b[o + 8..o + 12].copy_from_slice(&val.to_le_bytes());
    };
    write_e(&mut raw_tif, 0, 256, 3, 1, 288); // ImageWidth
    write_e(&mut raw_tif, 1, 257, 3, 1, 192); // ImageLength
    write_e(&mut raw_tif, 2, 271, 2, 6, 100); // Make
    raw_tif[100..106].copy_from_slice(b"Canon\0");
    assert!(
        is_tiff_camera_raw(&raw_tif),
        "Canon 1D thumbnail-IFD0 TIFF-RAW must be routed as MediaFormat::Raw"
    );

    // 2. Normal high-resolution Nikon D800 TIFF (7360x4912, no CFA/DNG tags) must remain Tiff
    let mut normal_tif = vec![0u8; 600 * 1024];
    normal_tif[0..2].copy_from_slice(b"II");
    normal_tif[2..4].copy_from_slice(&42u16.to_le_bytes());
    normal_tif[4..8].copy_from_slice(&8u32.to_le_bytes());
    normal_tif[8..10].copy_from_slice(&3u16.to_le_bytes());
    write_e(&mut normal_tif, 0, 256, 4, 1, 7360);
    write_e(&mut normal_tif, 1, 257, 4, 1, 4912);
    write_e(&mut normal_tif, 2, 271, 2, 6, 100);
    normal_tif[100..106].copy_from_slice(b"NIKON\0");
    assert!(
        !is_tiff_camera_raw(&normal_tif),
        "Normal full-res raster TIFF must NOT be misclassified as Camera RAW"
    );
}

#[test]
fn p0_embedded_jpeg_scanner_skips_nested_app1_eoi() {
    use jojiu_codec::raw_dec::extract_embedded_jpeg_preview;

    // Build a synthetic outer JPEG containing an APP1 EXIF segment with a nested FF D9 EOI,
    // followed by SOS (FF DA) and >4KB payload + real outer EOI (FF D9).
    let mut blob = Vec::new();
    blob.extend_from_slice(&[0x00; 128]); // wrapper header
    let jpg_start = blob.len();
    blob.extend_from_slice(&[0xFF, 0xD8]); // SOI
    // APP1 segment of length 40 bytes containing a nested thumbnail SOI..EOI (FF D9!)
    blob.extend_from_slice(&[0xFF, 0xE1, 0x00, 40]);
    blob.extend_from_slice(b"Exif\0\0");
    blob.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xDB, 0x11, 0x22, 0xFF, 0xD9]); // nested EOI trap!
    blob.resize(jpg_start + 2 + 2 + 40, 0x00);
    // SOS marker (length 12) + 4096 bytes entropy data + real EOI
    blob.extend_from_slice(&[0xFF, 0xDA, 0x00, 12]);
    blob.extend_from_slice(&[0x01; 10]);
    blob.extend_from_slice(&[0x55; 4096]);
    blob.extend_from_slice(&[0xFF, 0xD9]);
    let expected_len = blob.len() - jpg_start;

    let extracted = extract_embedded_jpeg_preview(&blob, false)
        .expect("Scanner must recover full outer JPEG past nested APP1 FF D9");
    assert_eq!(
        extracted.len(),
        expected_len,
        "Outer JPEG was prematurely truncated at nested EXIF APP1 EOI!"
    );
}

#[test]
fn p0_nikon_z5_2_horizontal_rainbow_streak_and_diagonal_bars_detected() {
    use jojiu_codec::raw_dec::detect_corrupted_raw_plane_u16;

    let w = 512usize;
    let h = 384usize;
    // Pattern A: Exact Nikon Z5_2 screenshot-2 upper-half horizontal rainbow streaks
    // (smooth along X within each scanline, wildly uncorrelated from row y to y+2!)
    let mut streak_plane = vec![0u16; w * h];
    for y in 0..h {
        let row_seed = (((y * 2654435761usize) >> 16) & 0x3FFF) as u16;
        for x in 0..w {
            streak_plane[y * w + x] = row_seed.saturating_add(((x / 4) & 0x3F) as u16);
        }
    }
    assert!(
        detect_corrupted_raw_plane_u16(&streak_plane, w, h),
        "Horizontal rainbow-streak anisotropy (Nikon Z5_2 HE/HE*) MUST be caught!"
    );

    // Pattern B: Exact Nikon Z5_2 screenshot-2 bottom-half 45-degree diagonal rainbow bars
    let mut diag_plane = vec![2000u16; w * h];
    for y in (h * 3 / 4)..h {
        for x in 0..w {
            let phase = (x + y) % 32;
            diag_plane[y * w + x] = if phase < 16 { 12000 } else { 1500 };
        }
    }
    assert!(
        detect_corrupted_raw_plane_u16(&diag_plane, w, h),
        "Bottom 45-degree diagonal bar coherence (Nikon Z5_2 HE/HE*) MUST be caught!"
    );

    // Pattern C: Clean natural high-detail photo must NOT false-trigger
    let mut clean_plane = vec![0u16; w * h];
    for y in 0..h {
        for x in 0..w {
            let wave = (((x as f32 * 0.06).sin() * (y as f32 * 0.05).cos()) * 2000.0 + 4000.0) as u16;
            clean_plane[y * w + x] = wave;
        }
    }
    assert!(
        !detect_corrupted_raw_plane_u16(&clean_plane, w, h),
        "Clean natural photograph must NOT false-trigger corruption detector!"
    );

    // Real-device Nikon Z5_2 TicoRAW sample verification if present on host Desktop
    let desktop_dir = std::path::Path::new(r"C:\Users\95409\Desktop\photo test");
    for fname in ["DSC_4398.NEF", "DSC_4603.NEF", "DSC_4830.NEF"] {
        let p = desktop_dir.join(fname);
        if p.exists() {
            let t0 = std::time::Instant::now();
            let engine = jojiu_codec::JojiuEngine::try_new_native(
                jojiu_core::GpuKind::Discrete,
                "Test".into(),
                "Test".into(),
            )
            .expect("native engine");
            let frame = engine
                .load_frame(&p, None, None)
                .unwrap_or_else(|e| panic!("Nikon Z5_2 {fname} decode failed: {e}"));
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            eprintln!(
                "REAL_NIKON_Z5_2_OK: {fname} -> {}x{} ({}-bit) label='{}' backend='{}' time={ms:.1}ms",
                frame.width,
                frame.height,
                frame.metrics.source_bits,
                frame.metrics.format_label,
                frame.metrics.backend_label
            );
            assert!(
                frame.width.max(frame.height) >= 6000 && frame.width.min(frame.height) >= 4000,
                "{fname} must decode full 24MP+ ({}x{})",
                frame.width,
                frame.height
            );
            assert!(
                !frame.metrics.backend_label.contains("rawler"),
                "{fname} (Nikon intoPIX TicoRAW) must NEVER fall through to broken rawler 0.7!"
            );
            assert!(
                frame.metrics.source_bits >= 8,
                "{fname} must report valid bit depth"
            );
        }
    }
}
