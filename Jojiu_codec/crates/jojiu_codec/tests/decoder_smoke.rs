use jojiu_codec::{natural_cmp, JojiuEngine};
use jojiu_core::{CodecError, PixelBuffer};
use std::cmp::Ordering;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn workspace_root() -> PathBuf {
    // CARGO_MANIFEST_DIR is .../Jojiu_codec/crates/jojiu_codec
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn engine_initializes_cleanly() {
    let engine = JojiuEngine::try_new().expect("JojiuEngine::try_new should succeed on supported OS");
    let (used_mb, max_mb, count) = engine.telemetry();
    assert!(used_mb >= 0.0);
    assert!(max_mb > 0.0);
    assert_eq!(count, 0);
}

#[test]
fn decode_photo_samples_strict() {
    let engine = JojiuEngine::try_new().expect("engine init");
    let root = workspace_root().join("sc test").join("01_photo");
    let samples = [
        "sample.png",
        "sample.jpg",
        "sample.webp",
        "sample.gif",
        "sample.bmp",
        "sample.tif",
        "sample.avif",
        "sample.pbm",
        "sample.pgm",
        "sample.ppm",
        "sample.pcx",
        "sample.sgi",
        "sample.jp2",
    ];
    for name in samples {
        let p = root.join(name);
        assert!(p.exists(), "required photo sample missing: {:?}", p);
        let frame = engine
            .load_frame(&p, Some(1024), None)
            .unwrap_or_else(|e| panic!("failed to decode {}: {}", name, e));
        assert!(frame.width > 0 && frame.height > 0, "{} has empty dimensions", name);
        let (tw, th, rgba) = engine
            .load_thumbnail_rgba8(&p, 128)
            .unwrap_or_else(|e| panic!("failed thumbnail {}: {}", name, e));
        assert!(tw > 0 && th > 0 && rgba.len() == (tw * th * 4) as usize);
    }
}

#[test]
fn decode_design_vector_3d_and_bit_depth_strict() {
    let engine = JojiuEngine::try_new().expect("engine init");
    let sc = workspace_root().join("sc test");
    let samples = [
        sc.join("04_design_hdr_astro").join("sample.exr"),
        sc.join("04_design_hdr_astro").join("sample.hdr"),
        sc.join("04_design_hdr_astro").join("sample.pfm"),
        sc.join("04_design_hdr_astro").join("sample.fits"),
        sc.join("04_design_hdr_astro").join("sample.psd"),
        sc.join("05_vector_doc").join("sample.svg"),
        sc.join("06_3d_mesh").join("sample.glb"),
        sc.join("06_3d_mesh").join("sample.obj"),
        sc.join("06_3d_mesh").join("sample.stl"),
    ];
    for p in samples {
        assert!(p.exists(), "required sample missing: {:?}", p);
        let frame = engine
            .load_frame(&p, Some(1024), None)
            .unwrap_or_else(|e| panic!("failed to decode {:?}: {}", p, e));
        assert!(frame.width > 0 && frame.height > 0, "{:?} has empty dimensions", p);
    }

    // D-01 regression guard: EXR must report 32-bit Float, FITS BITPIX 16 must report 16-bit
    let exr = engine
        .load_frame(&sc.join("04_design_hdr_astro").join("sample.exr"), None, None)
        .expect("EXR decode");
    assert_eq!(exr.metrics.source_bits, 32, "EXR source_bits must be 32");
    assert!(matches!(exr.pixels, PixelBuffer::RgbaF32(_)));

    let fits = engine
        .load_frame(&sc.join("04_design_hdr_astro").join("sample.fits"), None, None)
        .expect("FITS decode");
    assert_eq!(fits.metrics.source_bits, 16, "FITS BITPIX 16 source_bits must be 16");
}

#[test]
fn markdown_error_message_and_natural_sort() {
    // D-05: .md must not be misclassified as designer layered source document
    let engine = JojiuEngine::try_new().expect("engine init");
    let tmp = std::env::temp_dir().join("jojiu_d05_md_test.md");
    std::fs::write(&tmp, "# Hello\n| A | B |\n|---|---|\n| 1 | 2 |\n").unwrap();
    let err = engine.load_frame(&tmp, Some(1024), None).unwrap_err();
    let msg = err.to_string();
    let _ = std::fs::remove_file(&tmp);
    assert!(msg.contains("Markdown"), "unexpected .md error: {msg}");
    assert!(!msg.contains("设计师分层源文档"), "legacy misclassified .md error: {msg}");

    // D-06: natural_cmp puts file2 before file10
    assert_eq!(natural_cmp("file2.jpg", "file10.jpg"), Ordering::Less);
    assert_eq!(natural_cmp("IMG_009.png", "IMG_10.png"), Ordering::Less);
    assert_eq!(natural_cmp("a.jpg", "A.jpg"), Ordering::Greater);
}

#[test]
fn cancellation_and_cache_trim_work() {
    let engine = JojiuEngine::try_new().expect("engine init");
    let sample = workspace_root().join("sc test").join("01_photo").join("sample.png");
    assert!(sample.exists(), "sample.png must exist");

    let cancel = AtomicBool::new(true);
    let res = engine.load_frame_cancellable(&sample, Some(512), None, Some(&cancel));
    assert!(matches!(res, Err(CodecError::Cancelled)));

    let f1 = engine.load_frame(&sample, Some(512), None).expect("decode ok");
    let f2 = engine.load_frame(&sample, Some(512), None).expect("cache hit ok");
    assert_eq!(f1.width, f2.width);
    assert_eq!(f1.height, f2.height);

    engine.trim_memory();
    let (used_after, _, _) = engine.telemetry();
    assert_eq!(used_after, 0.0);
}

#[test]
#[ignore = "local real multi_format_samples diagnostic audit"]
fn audit_real_multi_format_samples() {
    use std::time::Instant;
    let root = PathBuf::from(r"C:\Users\95409\Desktop\photo test\multi_format_samples");
    assert!(root.exists(), "samples root not found");
    let engine = JojiuEngine::try_new().expect("engine init");
    let mut files = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.is_file() && p.file_name().and_then(|s| s.to_str()) != Some("README.txt") {
                    files.push(p);
                }
            }
        }
    }
    files.sort();
    let mut ok_n = 0;
    let mut fail_n = 0;
    for p in &files {
        let rel = p.strip_prefix(&root).unwrap_or(p);
        let t0 = Instant::now();
        let res = engine.load_frame(p, None, None);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let bytes = std::fs::read(p).unwrap_or_default();
        let fmt = jojiu_codec::io::detect_format(p, &bytes);
        let anim_n = jojiu_codec::anim_dec::decode_animation_or_multipage_budgeted(
            &bytes,
            fmt,
            Some(p),
            120,
            64 * 1024 * 1024,
        )
        .ok()
        .flatten()
        .map(|s| s.frames.len())
        .unwrap_or(0);
        match res {
            Ok(f) => {
                ok_n += 1;
                println!(
                    "[OK]   {:52} | {:4}x{:<4} | {:6.1}ms | anim={:3} | {} ({})",
                    rel.display(),
                    f.width,
                    f.height,
                    ms,
                    anim_n,
                    f.metrics.backend_label,
                    f.metrics.format_label
                );
            }
            Err(e) => {
                fail_n += 1;
                println!(
                    "[FAIL] {:52} | {:6.1}ms | anim={:3} | fmt={:?} | {}",
                    rel.display(),
                    ms,
                    anim_n,
                    fmt,
                    e
                );
            }
        }
    }
    println!("\nSUMMARY: OK={ok_n}, FAIL={fail_n}, TOTAL={}", files.len());
}
