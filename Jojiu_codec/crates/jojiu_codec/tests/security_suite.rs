//! Dedicated Security Test Suite (Quality Gate: Security Coverage >= 90%).
//!
//! Covers all 4 required security categories:
//! 1. Malformed / fuzz / forged-extension inputs (zero panic, structured errors)
//! 2. DLL search-order hijacking hardening (D-07)
//! 3. Path traversal & strict read-only guarantees
//! 4. Subprocess argument injection safety (ffmpeg/ffprobe)

use jojiu_codec::JojiuEngine;
use std::path::{Path, PathBuf};

fn make_temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("jojiu_sec_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp security test dir");
    dir
}

#[test]
fn sec_01_malformed_and_truncated_headers_never_panic() {
    let engine = JojiuEngine::try_new().expect("engine init");
    let dir = make_temp_dir("malformed");

    let cases: &[(&str, &[u8])] = &[
        ("empty.png", b""),
        ("corrupt.png", b"\x89PNG\r\n\x1a\nINVALID_PAYLOAD"),
        ("truncated.jpg", b"\xFF\xD8\xFF\xE0\x00\x10JFIF"),
        ("bad_tiff.tif", b"II\x2A\x00\xFF\xFF\xFF\x7F"),
        ("bad_bigtiff.tif", b"II\x2B\x00\x08\x00\x00\x00\xFF\xFF\xFF\xFF\xFF\xFF\xFF\x7F"),
        ("bad_exr.exr", b"\x76\x2F\x31\x01\x02\x00\x00\x00corrupt"),
        ("bad_fits.fits", b"SIMPLE  =                    T / fake header without END"),
        ("bad_psd.psd", b"8BPS\x00\x01\x00\x00\x00\x00\x00\x00\x00\x03\xFF\xFF\xFF\xFF"),
        ("bad_svg.svg", b"<svg><script>alert(1)</script><rect width='NaN'/>"),
    ];

    for (name, bytes) in cases {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        let res = engine.load_frame(&p, Some(512), None);
        assert!(res.is_err(), "malformed input {name} must fail cleanly");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sec_02_forged_extensions_return_structured_errors() {
    let engine = JojiuEngine::try_new().expect("engine init");
    let dir = make_temp_dir("forged");

    let forged_exts = [
        "cr2", "arw", "nef", "dng", "rw2", "psd", "psb", "exr", "hdr", "fits", "jxl", "heic",
        "indd", "wmf", "emf", "fbx", "xisf",
    ];
    for ext in forged_exts {
        let p = dir.join(format!("forged.{ext}"));
        std::fs::write(&p, b"NOT_A_REAL_MEDIA_FILE_PAYLOAD_1234567890").unwrap();
        let err = engine
            .load_frame(&p, Some(512), None)
            .expect_err(&format!("forged .{ext} must return Err"));
        assert!(!err.to_string().is_empty(), "forged .{ext} error must be non-empty");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sec_03_deterministic_fuzz_bytes_zero_panic() {
    let engine = JojiuEngine::try_new().expect("engine init");
    let dir = make_temp_dir("fuzz");
    let mut seed: u64 = 0x5EED_C0DE_2026_1223;
    let exts = ["png", "jpg", "tif", "exr", "fits", "psd", "svg", "pfm"];

    for (i, ext) in exts.iter().enumerate() {
        let mut buf = vec![0u8; 256 + i * 37];
        for b in &mut buf {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *b = (seed >> 56) as u8;
        }
        let p = dir.join(format!("fuzz_{i}.{ext}"));
        std::fs::write(&p, &buf).unwrap();
        let _ = engine.load_frame(&p, Some(256), None);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sec_04_dll_loading_hardened_against_hijacking() {
    // Workspace-wide DLL search-order hardening verification (R-03 / D-07):
    // No crate may call bare LoadLibraryA; all system & plugin DLLs must use LoadLibraryExW.
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .expect("workspace root");
    let targets = [
        manifest_dir.join("src").join("mpv_dec.rs"),
        workspace_root.join("Jojiu_codec/crates/jojiu_platform/src/win_adapter.rs"),
        workspace_root.join("Jojiu_codec/crates/jojiu_render/src/win_d3d11.rs"),
    ];
    for path in &targets {
        let content = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {:?}: {}", path, e));
        assert!(
            !content.contains("LoadLibraryA("),
            "{:?} must not call bare LoadLibraryA (DLL search order hijacking risk)",
            path
        );
        assert!(
            content.contains("LoadLibraryExW"),
            "{:?} must use LoadLibraryExW with restricted search flags",
            path
        );
    }
    let mpv_content = std::fs::read_to_string(&targets[0]).expect("read mpv_dec.rs");
    assert!(
        mpv_content.contains("SetDefaultDllDirectories"),
        "mpv_dec.rs must call SetDefaultDllDirectories"
    );
}

#[test]
fn sec_05_path_traversal_and_special_paths_rejected() {
    let engine = JojiuEngine::try_new().expect("engine init");
    let bad_paths = [
        PathBuf::from("../../../etc/passwd"),
        PathBuf::from("..\\..\\..\\Windows\\System32\\config\\SAM"),
        PathBuf::from("nonexistent_dir/../../secret.png"),
        PathBuf::from("nul\0byte.png"),
    ];
    for p in &bad_paths {
        assert!(engine.load_frame(p, Some(512), None).is_err());
    }
}

#[test]
fn sec_06_read_only_guarantee_never_mutates_source_file() {
    let engine = JojiuEngine::try_new().expect("engine init");
    let dir = make_temp_dir("readonly");
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("sc test")
        .join("01_photo")
        .join("sample.png");
    let dst = dir.join("readonly_sample.png");
    std::fs::copy(&src, &dst).expect("copy sample.png");

    let before_bytes = std::fs::read(&dst).unwrap();
    let frame = engine.load_frame(&dst, Some(512), None).expect("decode ok");
    assert!(frame.width > 0);
    let after_bytes = std::fs::read(&dst).unwrap();
    assert_eq!(before_bytes, after_bytes, "engine must never mutate source media");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sec_07_subprocess_shell_metacharacters_in_filename_are_safe() {
    let engine = JojiuEngine::try_new().expect("engine init");
    let dir = make_temp_dir("shell_inject");
    let marker = dir.join("pwned.txt");

    // Filenames containing shell metacharacters must never execute shell commands
    let tricky_names = [
        "clip & echo pwned.mp4",
        "clip;echo pwned.mkv",
        "clip$(echo pwned).mov",
    ];
    for name in tricky_names {
        let p = dir.join(name);
        if std::fs::write(&p, b"not a real video").is_ok() {
            let _ = engine.load_frame(&p, Some(256), None);
        }
    }
    assert!(!marker.exists(), "shell injection marker must never be created");
    let _ = std::fs::remove_dir_all(&dir);
}
