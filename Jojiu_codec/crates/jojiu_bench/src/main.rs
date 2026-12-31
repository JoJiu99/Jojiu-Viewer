//! Standalone V2 Hardware-Tier, Lossless Bit-Depth & Full-Directory Professional Audit CLI.

use jojiu_codec::JojiuEngine;
use jojiu_core::{ColorGrade, FalseColorMode, MediaCategory};
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let t_boot = Instant::now();
    let engine = JojiuEngine::new();
    let boot_ms = t_boot.elapsed().as_secs_f64() * 1000.0;

    println!("=== Jojiu Viewer V2 内核专业审核体检 ===");
    println!("引擎冷启动 : {:.2} ms", boot_ms);
    println!("运行系统   : {}", engine.os.label());
    println!("硬件档位   : {}", engine.hardware.tier_label());
    println!("GPU 设备   : {} ({})", engine.hardware.gpu_name, engine.hardware.gpu_backend);
    println!("CPU 核心   : {}", engine.hardware.cpu_cores);
    println!("显示器校色 : {} (已校准: {})", engine.monitor_name(), engine.monitor_calibrated());
    println!("默认缓存   : {} MB | 浏览边长上限: {:?}", engine.hardware.default_cache_mb, engine.hardware.browse_max_edge);

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        println!("\n用法: jojiu_bench --audit <目录> [--limit N]  或  jojiu_bench <文件路径> [...]");
        return;
    }

    if args[0] == "--dump" {
        let src = PathBuf::from(args.get(1).expect("missing src"));
        let dst = PathBuf::from(args.get(2).expect("missing dst"));
        let full = args.get(3).map(|s| s == "--full").unwrap_or(false);
        let edge = if full { None } else { engine.hardware.browse_max_edge };
        let frame = engine.load_frame(&src, edge, None).expect("load_frame failed");
        let rgba = engine.render_viewer_rgba8(&frame, FalseColorMode::Off);
        jojiu_codec::anim_dec::save_rgba_png(&dst, frame.width, frame.height, &rgba)
            .expect("save png failed");
        println!(
            "Dumped {} -> {} ({}x{}, backend={})",
            src.display(),
            dst.display(),
            frame.width,
            frame.height,
            frame.metrics.backend_label
        );
        return;
    }

    if args[0] == "--raw-forensic" {
        let dir = PathBuf::from(args.get(1).expect("missing dir"));
        run_raw_forensic(&engine, &dir);
        return;
    }

    if args[0] == "--audit" {
        let dir = PathBuf::from(args.get(1).expect("missing dir"));
        let limit: usize = args
            .windows(2)
            .find(|w| w[0] == "--limit")
            .and_then(|w| w[1].parse().ok())
            .unwrap_or(50);
        run_dir_audit(&engine, &dir, limit);
        return;
    }

    for arg in args {
        let p = PathBuf::from(&arg);
        let t0 = Instant::now();
        match engine.load_frame(&p, None, None) {
            Ok(frame) => {
                let dec_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let t1 = Instant::now();
                let _disp = engine.render_display_rgba8(&frame, &ColorGrade::default());
                let col_ms = t1.elapsed().as_secs_f64() * 1000.0;
                println!(
                    "\n[OK] {}\n  尺寸: {}x{} (原图 {}x{}) | 位深: {} | 后端: {} | ICC: {}\n  解码: {:.2} ms | 线性色彩+ICC: {:.2} ms",
                    p.display(),
                    frame.width,
                    frame.height,
                    frame.full_width,
                    frame.full_height,
                    frame.pixels.bit_depth_label(),
                    frame.metrics.backend_label,
                    if frame.icc_profile.is_some() { "已携带内嵌ICC" } else { "默认sRGB/线性" },
                    dec_ms,
                    col_ms,
                );
            }
            Err(e) => println!("\n[ERR] {}: {e}", p.display()),
        }
    }
}

fn run_dir_audit(engine: &JojiuEngine, dir: &PathBuf, limit: usize) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("read_dir failed")
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| p.is_file())
        .collect();
    files.sort_by(|a, b| {
        let an = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let bn = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
        jojiu_codec::natural_cmp(an, bn)
    });
    println!("\n>>> 审核目录: {} (共 {} 个文件，抽测上限 {})", dir.display(), files.len(), limit);

    let mut ok_browse = 0usize;
    let mut fail_browse = 0usize;
    let mut ok_thumb = 0usize;
    let mut fail_thumb = 0usize;
    let mut hit_times_ms: Vec<f64> = Vec::new();
    let mut raw_fast_ms: Vec<f64> = Vec::new();
    let mut raw_full_ms: Vec<f64> = Vec::new();

    for p in files.iter().take(limit) {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let size_mb = std::fs::metadata(p).map(|m| m.len() as f64 / (1024.0 * 1024.0)).unwrap_or(0.0);
        let cat = engine.classify_path(p);

        // 1. Thumbnail (128px)
        let tt = Instant::now();
        let thumb_res = engine.load_frame(p, Some(128), None);
        let thumb_ms = tt.elapsed().as_secs_f64() * 1000.0;
        let thumb_str = match thumb_res {
            Ok(f) => {
                ok_thumb += 1;
                format!("OK {}x{} ({:.1}ms, {})", f.width, f.height, thumb_ms, f.metrics.backend_label)
            }
            Err(e) => {
                fail_thumb += 1;
                format!("ERR ({:.1}ms): {e}", thumb_ms)
            }
        };

        // 2. Browse preview (cold decode)
        let tb = Instant::now();
        let browse_res = engine.load_frame(p, engine.hardware.browse_max_edge, None);
        let browse_ms = tb.elapsed().as_secs_f64() * 1000.0;
        let browse_str = match &browse_res {
            Ok(f) => {
                ok_browse += 1;
                if cat == MediaCategory::Raw {
                    raw_fast_ms.push(browse_ms);
                }
                let tr = Instant::now();
                let _rgba = engine.render_viewer_rgba8(f, FalseColorMode::Off);
                let render_ms = tr.elapsed().as_secs_f64() * 1000.0;
                format!(
                    "OK {}x{} (原{}x{}) cold={:.1}ms render={:.1}ms [{}]",
                    f.width, f.height, f.full_width, f.full_height, browse_ms, render_ms, f.metrics.backend_label
                )
            }
            Err(e) => {
                fail_browse += 1;
                format!("ERR ({:.1}ms): {e}", browse_ms)
            }
        };

        // 3. Cache-hit switch latency (simulating prev/next image flip)
        let th = Instant::now();
        let hit_res = engine.load_frame(p, engine.hardware.browse_max_edge, None);
        let hit_ms = th.elapsed().as_secs_f64() * 1000.0;
        if hit_res.is_ok() {
            hit_times_ms.push(hit_ms);
        }

        // 4. For RAW/DNG, also test RAW Restore ON (full 16-bit develop, max_edge = None)
        let mut raw_str = String::new();
        if cat == MediaCategory::Raw {
            let tr = Instant::now();
            match engine.load_frame(p, None, None) {
                Ok(f) => {
                    let ms = tr.elapsed().as_secs_f64() * 1000.0;
                    raw_full_ms.push(ms);
                    raw_str = format!(" | RAW开={}x{} ({:.1}ms, {})", f.width, f.height, ms, f.pixels.bit_depth_label());
                }
                Err(e) => {
                    let ms = tr.elapsed().as_secs_f64() * 1000.0;
                    raw_str = format!(" | RAW开=ERR ({:.1}ms): {e}", ms);
                }
            }
        }

        println!(
            "- {:<34} {:>7.1}MB | 缩略图: {} | 预览: {} | 缓存切图: {:.3}ms{}",
            name, size_mb, thumb_str, browse_str, hit_ms, raw_str
        );
    }

    let (used_mb, max_mb, dec_cnt) = engine.telemetry();
    let avg_hit = if hit_times_ms.is_empty() { 0.0 } else { hit_times_ms.iter().sum::<f64>() / hit_times_ms.len() as f64 };
    let max_hit = hit_times_ms.iter().copied().fold(0.0_f64, f64::max);
    println!("\n--- 审核汇总 ---");
    println!("缩略图: 成功 {} / 失败 {} | 预览图: 成功 {} / 失败 {}", ok_thumb, fail_thumb, ok_browse, fail_browse);
    println!("缓存命中切图耗时: 平均 {:.3} ms | 最大 {:.3} ms", avg_hit, max_hit);
    if !raw_fast_ms.is_empty() {
        let avg_rf = raw_fast_ms.iter().sum::<f64>() / raw_fast_ms.len() as f64;
        println!("RAW还原:关 (预览) 平均: {:.1} ms", avg_rf);
    }
    if !raw_full_ms.is_empty() {
        let avg_ro = raw_full_ms.iter().sum::<f64>() / raw_full_ms.len() as f64;
        let max_ro = raw_full_ms.iter().copied().fold(0.0_f64, f64::max);
        println!("RAW还原:开 (16bit) 平均: {:.1} ms | 最大: {:.1} ms", avg_ro, max_ro);
    }
    println!("缓存占用: {:.1} / {:.0} MB | 累计解码次数: {}", used_mb, max_mb, dec_cnt);
}

fn collect_files_recursive(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|x| x.path())).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                collect_files_recursive(&p, out);
            } else if p.is_file() {
                out.push(p);
            }
        }
    }
}

struct ImgStats {
    w: u32,
    h: u32,
    mean_rgb: [f64; 3],
    mean_luma: f64,
    corner_max_luma: f64,
    center_luma: f64,
    vh_ratio_bot: f64,
    bot_magenta_excess: f64,
    top_magenta_excess: f64,
    row_stripe_score: f64,
}

fn analyze_rgba8(w: u32, h: u32, rgba: &[u8]) -> ImgStats {
    let sw = w as usize;
    let sh = h as usize;
    if sw < 16 || sh < 16 || rgba.len() < sw * sh * 4 {
        return ImgStats {
            w, h, mean_rgb: [0.0; 3], mean_luma: 0.0, corner_max_luma: 0.0,
            center_luma: 0.0, vh_ratio_bot: 0.0, bot_magenta_excess: 0.0,
            top_magenta_excess: 0.0, row_stripe_score: 0.0,
        };
    }
    let px = |x: usize, y: usize| -> [f64; 3] {
        let o = (y * sw + x) * 4;
        [rgba[o] as f64 / 255.0, rgba[o + 1] as f64 / 255.0, rgba[o + 2] as f64 / 255.0]
    };
    let mut sum = [0.0f64; 3];
    let mut cnt = 0u64;
    let step_x = (sw / 128).max(1);
    let step_y = (sh / 128).max(1);
    for y in (0..sh).step_by(step_y) {
        for x in (0..sw).step_by(step_x) {
            let p = px(x, y);
            sum[0] += p[0]; sum[1] += p[1]; sum[2] += p[2];
            cnt += 1;
        }
    }
    let mean_rgb = [sum[0] / cnt.max(1) as f64, sum[1] / cnt.max(1) as f64, sum[2] / cnt.max(1) as f64];
    let mean_luma = 0.2126 * mean_rgb[0] + 0.7152 * mean_rgb[1] + 0.0722 * mean_rgb[2];

    // 4-corner luma (for SuperCCD 45-deg diamond black-triangle detection)
    let cw = (sw / 14).max(2);
    let ch = (sh / 14).max(2);
    let box_luma = |x0: usize, y0: usize, bw: usize, bh: usize| -> f64 {
        let mut s = 0.0;
        let mut n = 0u64;
        for y in y0..(y0 + bh).min(sh) {
            for x in x0..(x0 + bw).min(sw) {
                let p = px(x, y);
                s += 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
                n += 1;
            }
        }
        s / n.max(1) as f64
    };
    let c_tl = box_luma(0, 0, cw, ch);
    let c_tr = box_luma(sw - cw, 0, cw, ch);
    let c_bl = box_luma(0, sh - ch, cw, ch);
    let c_br = box_luma(sw - cw, sh - ch, cw, ch);
    let corner_max_luma = c_tl.max(c_tr).max(c_bl).max(c_br);
    let center_luma = box_luma(sw / 3, sh / 3, sw / 3, sh / 3);

    // Bottom 60% vertical vs horizontal gradient & magenta stripe detector (catches Panasonic LX3 RW2, Nikon HE, etc.)
    let mut sum_v = 0.0f64;
    let mut sum_h = 0.0f64;
    let mut g_cnt = 0u64;
    let mut bot_mag = 0.0f64;
    let mut bot_n = 0u64;
    let mut top_mag = 0.0f64;
    let mut top_n = 0u64;
    let mut high_stripe_rows = 0u64;
    let mut tot_rows = 0u64;
    let y_split = (sh * 4) / 10;
    for y in (1..sh - 1).step_by((sh / 160).max(1)) {
        let mut rv = 0.0;
        let mut rh = 0.0;
        let mut rn = 0u64;
        for x in (1..sw - 1).step_by((sw / 128).max(1)) {
            let p = px(x, y);
            let py = px(x, y + 1);
            let px1 = px(x + 1, y);
            let dv = (p[0] - py[0]).abs() + (p[1] - py[1]).abs() + (p[2] - py[2]).abs();
            let dh = (p[0] - px1[0]).abs() + (p[1] - px1[1]).abs() + (p[2] - px1[2]).abs();
            rv += dv;
            rh += dh;
            rn += 1;
            let mag = ((p[0] + p[2]) * 0.5 - p[1]).max(0.0);
            if y >= y_split {
                sum_v += dv;
                sum_h += dh;
                g_cnt += 1;
                bot_mag += mag;
                bot_n += 1;
            } else if y < sh / 4 {
                top_mag += mag;
                top_n += 1;
            }
        }
        tot_rows += 1;
        if rn > 0 && (rv / rn as f64) > 0.16 && (rv / rn as f64) > (rh / rn as f64) * 2.4 {
            high_stripe_rows += 1;
        }
    }
    let vh_ratio_bot = if g_cnt > 0 { (sum_v / g_cnt as f64) / (sum_h / g_cnt as f64).max(0.005) } else { 0.0 };
    let bot_magenta_excess = bot_mag / bot_n.max(1) as f64;
    let top_magenta_excess = top_mag / top_n.max(1) as f64;
    let row_stripe_score = high_stripe_rows as f64 / tot_rows.max(1) as f64;

    ImgStats {
        w, h, mean_rgb, mean_luma, corner_max_luma, center_luma,
        vh_ratio_bot, bot_magenta_excess, top_magenta_excess, row_stripe_score,
    }
}

fn frame_to_rgba8_downsampled(engine: &JojiuEngine, frame: &jojiu_core::FrameImage) -> (u32, u32, Vec<u8>) {
    let mut f = frame.clone();
    f.apply_exif_orientation();
    let rgba = engine.render_viewer_rgba8(&f, FalseColorMode::Off);
    (f.width, f.height, rgba)
}

fn run_raw_forensic(engine: &JojiuEngine, dir: &PathBuf) {
    let mut files = Vec::new();
    collect_files_recursive(dir, &mut files);
    println!("=== RAW 全量实机取证扫描: {} (共 {} 个文件) ===", dir.display(), files.len());
    println!("LibRaw 动态库可用: {}", jojiu_codec::libraw_dec::is_available());

    let mut total_tested = 0usize;
    let mut clean_cnt = 0usize;
    let mut issues: Vec<String> = Vec::new();
    let mut category_counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();

    for p in &files {
        let cat = engine.classify_path(p);
        if cat != MediaCategory::Raw {
            continue;
        }
        total_tested += 1;
        let rel = p.strip_prefix(dir).unwrap_or(p).display().to_string();
        let bytes = match std::fs::read(p) {
            Ok(b) => b,
            Err(e) => {
                issues.push(format!("[READ_ERR] {rel}: {e}"));
                *category_counts.entry("READ_ERR".into()).or_default() += 1;
                continue;
            }
        };
        let hdr_len = bytes.len().min(64 * 1024);
        let hdr = &bytes[..hdr_len];

        // 1. Embedded JPEG reference & thumbnail
        let ref_frame = jojiu_codec::raw_dec::decode_raw_embedded_preview_scaled_with_path(Some(p), &bytes, false, 0);
        let ref_stats = ref_frame.as_ref().map(|f| {
            let (rw, rh, rgba) = frame_to_rgba8_downsampled(engine, f);
            analyze_rgba8(rw, rh, &rgba)
        });
        let thumb_frame = jojiu_codec::raw_dec::decode_raw_embedded_preview_scaled_with_path(Some(p), &bytes, true, 160);
        let thumb_dims = thumb_frame.as_ref().map(|f| {
            let mut fc = f.clone();
            fc.apply_exif_orientation();
            (fc.width, fc.height)
        });

        // 2. Exact Jojiu_UI RAW Restore ON path: GPU RCD transfer first -> fallback to decode_raw_file(fast_preview=false)
        let t0 = Instant::now();
        let mut path_tag = String::new();
        let raw_stats_res: Result<ImgStats, String> = if let Some(gpu_tx) =
            jojiu_codec::raw_dec::extract_raw_sensor_for_gpu(p, hdr, false)
        {
            path_tag = format!("GPU_RCD({}b,{}x{})", gpu_tx.sensor_bits, gpu_tx.oriented_w, gpu_tx.oriented_h);
            let (nw, nh, nrgba) = gpu_tx.nav_rgba;
            Ok(analyze_rgba8(nw, nh, &nrgba))
        } else {
            match jojiu_codec::raw_dec::decode_raw_file(p, &bytes, false, false, None) {
                Ok(f) => {
                    path_tag = format!("CPU_OR_LR({},{},{}x{})", f.metrics.backend_label, f.metrics.format_label, f.width, f.height);
                    let (rw, rh, rgba) = frame_to_rgba8_downsampled(engine, &f);
                    Ok(analyze_rgba8(rw, rh, &rgba))
                }
                Err(e) => Err(format!("{e}")),
            }
        };
        let ms = t0.elapsed().as_secs_f64() * 1000.0;

        let mut flags: Vec<String> = Vec::new();
        match raw_stats_res {
            Err(e) => {
                flags.push(format!("DECODE_FAIL({e})"));
                *category_counts.entry("DECODE_FAIL".into()).or_default() += 1;
            }
            Ok(st) => {
                if path_tag.contains("回退") || path_tag.contains("预览") {
                    flags.push("FALLBACK_EMBEDDED".into());
                    *category_counts.entry("FALLBACK_EMBEDDED".into()).or_default() += 1;
                }
                // Check SuperCCD unrotated 45° diamond (4 black corners + bright center)
                if st.corner_max_luma < 0.03 && st.center_luma > 0.14 {
                    // Verify reference JPEG does NOT also have 4 black corners (e.g. fisheye lens)
                    let ref_black_corners = ref_stats.as_ref().map_or(false, |rs| rs.corner_max_luma < 0.05);
                    if !ref_black_corners {
                        flags.push(format!("SUPERCCD_45DEG_BLACK_CORNERS(corner={:.3},center={:.3})", st.corner_max_luma, st.center_luma));
                        *category_counts.entry("SUPERCCD_45DEG".into()).or_default() += 1;
                    }
                }
                // Check horizontal stripe / magenta corruption (e.g. Panasonic LX3 RW2, Nikon HE, etc.)
                if (st.row_stripe_score > 0.18 && st.vh_ratio_bot > 2.2)
                    || (st.bot_magenta_excess > 0.18 && st.bot_magenta_excess > st.top_magenta_excess + 0.12)
                {
                    let ref_also = ref_stats.as_ref().map_or(false, |rs| rs.row_stripe_score > 0.18 && rs.bot_magenta_excess > 0.18);
                    if !ref_also {
                        flags.push(format!(
                            "STRIPE_OR_MAGENTA_CORRUPT(rows={:.2},vh={:.2},bmag={:.2},tmag={:.2})",
                            st.row_stripe_score, st.vh_ratio_bot, st.bot_magenta_excess, st.top_magenta_excess
                        ));
                        *category_counts.entry("STRIPE_CORRUPT".into()).or_default() += 1;
                    }
                }
                // Check extreme color cast / broken CFA (e.g. Canon G1 CYGM solid orange/red)
                let sum_c = (st.mean_rgb[0] + st.mean_rgb[1] + st.mean_rgb[2]).max(1e-5);
                let nr = [st.mean_rgb[0] / sum_c, st.mean_rgb[1] / sum_c, st.mean_rgb[2] / sum_c];
                if let Some(ref rs) = ref_stats {
                    let rsum = (rs.mean_rgb[0] + rs.mean_rgb[1] + rs.mean_rgb[2]).max(1e-5);
                    let rnr = [rs.mean_rgb[0] / rsum, rs.mean_rgb[1] / rsum, rs.mean_rgb[2] / rsum];
                    let chroma_diff = (nr[0] - rnr[0]).abs() + (nr[1] - rnr[1]).abs() + (nr[2] - rnr[2]).abs();
                    if chroma_diff > 0.22 && st.mean_luma > 0.04 {
                        flags.push(format!(
                            "COLOR_CAST(rawRGB=[{:.2},{:.2},{:.2}] vs ref=[{:.2},{:.2},{:.2}], d={:.2})",
                            st.mean_rgb[0], st.mean_rgb[1], st.mean_rgb[2],
                            rs.mean_rgb[0], rs.mean_rgb[1], rs.mean_rgb[2], chroma_diff
                        ));
                        *category_counts.entry("COLOR_CAST".into()).or_default() += 1;
                    }
                    // Exposure dark / blown out vs reference
                    if (st.mean_luma < 0.035 && rs.mean_luma > 0.12) || (st.mean_luma > 0.94 && rs.mean_luma < 0.78) {
                        flags.push(format!("EXPOSURE_BAD(rawY={:.3} vs refY={:.3})", st.mean_luma, rs.mean_luma));
                        *category_counts.entry("EXPOSURE_BAD".into()).or_default() += 1;
                    }
                    // Aspect / Orientation mismatch vs reference
                    let raw_ar = st.w as f64 / st.h.max(1) as f64;
                    let ref_ar = rs.w as f64 / rs.h.max(1) as f64;
                    let ar_ratio = (raw_ar / ref_ar).max(ref_ar / raw_ar);
                    if ar_ratio > 1.28 {
                        flags.push(format!("ASPECT_MISMATCH(raw={}x{} vs ref={}x{})", st.w, st.h, rs.w, rs.h));
                        *category_counts.entry("ASPECT_MISMATCH".into()).or_default() += 1;
                    }
                } else {
                    // No embedded ref: flag extreme single-channel dominance or pitch-black/white
                    let max_n = nr[0].max(nr[1]).max(nr[2]);
                    let min_n = nr[0].min(nr[1]).min(nr[2]);
                    if max_n > 0.56 && min_n < 0.16 && st.mean_luma > 0.05 {
                        flags.push(format!("NO_REF_COLOR_CAST(rawRGB=[{:.2},{:.2},{:.2}])", st.mean_rgb[0], st.mean_rgb[1], st.mean_rgb[2]));
                        *category_counts.entry("COLOR_CAST".into()).or_default() += 1;
                    }
                    if st.mean_luma < 0.02 || st.mean_luma > 0.97 {
                        flags.push(format!("NO_REF_EXPOSURE_BAD(rawY={:.3})", st.mean_luma));
                        *category_counts.entry("EXPOSURE_BAD".into()).or_default() += 1;
                    }
                }
                // Check Thumbnail orientation mismatch vs RAW On
                if let Some((tw, th)) = thumb_dims {
                    let raw_ar = st.w as f64 / st.h.max(1) as f64;
                    let th_ar = tw as f64 / th.max(1) as f64;
                    let ar_ratio = (raw_ar / th_ar).max(th_ar / raw_ar);
                    if ar_ratio > 1.38 {
                        flags.push(format!("THUMB_ORIENT_MISMATCH(raw={}x{} vs thumb={}x{})", st.w, st.h, tw, th));
                        *category_counts.entry("THUMB_ORIENT_MISMATCH".into()).or_default() += 1;
                    }
                }
            }
        }

        if flags.is_empty() {
            clean_cnt += 1;
        } else {
            let line = format!("! {rel} | {path_tag} | {ms:.0}ms | {}", flags.join(" ; "));
            println!("{line}");
            issues.push(line);
        }
    }

    println!("\n=== RAW 取证汇总 ===");
    println!("总扫描 RAW 数: {} | 正常无异常: {} | 检出异常文件数: {}", total_tested, clean_cnt, issues.len());
    for (k, v) in &category_counts {
        println!("  - {}: {}", k, v);
    }
}
