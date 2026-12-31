//! Windows 10 / Windows 11 (64-bit) Native Adapter.
//!
//! Rejects Windows versions older than Windows 10 at runtime via `ntdll!RtlGetVersion`.

use crate::{MonitorIccInfo, SupportedOs};
use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer,
};
use std::path::{Path, PathBuf};

/// Verify the host is Windows 10 or Windows 11 via `ntdll!RtlGetVersion`.
/// Rejects Windows 7 / 8 / 8.1 and any older Windows versions.
pub fn verify_windows_10_or_11() -> CodecResult<SupportedOs> {
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    #[repr(C)]
    struct OsVersionInfoW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
    }

    unsafe {
        let dll_w: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
        let hmod = LoadLibraryExW(dll_w.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return Err(CodecError::UnsupportedPlatform(
                "无法加载 ntdll.dll 验证 Windows 版本".into(),
            ));
        }
        let proc = GetProcAddress(hmod, b"RtlGetVersion\0".as_ptr()).ok_or_else(|| {
            CodecError::UnsupportedPlatform("无法定位 RtlGetVersion 验证 Windows 版本".into())
        })?;
        let rtl_get_version: extern "system" fn(*mut c_void) -> i32 = std::mem::transmute(proc);
        let mut info = std::mem::zeroed::<OsVersionInfoW>();
        info.dw_os_version_info_size = std::mem::size_of::<OsVersionInfoW>() as u32;
        if rtl_get_version(&mut info as *mut _ as *mut c_void) != 0 {
            return Err(CodecError::UnsupportedPlatform(
                "无法读取 Windows 系统版本号".into(),
            ));
        }

        if info.dw_major_version < 10 {
            return Err(CodecError::UnsupportedPlatform(format!(
                "当前系统为 Windows {}.{} (Build {})，Jojiu_codec 仅兼容 Windows 10 / Windows 11 及 macOS Apple Silicon (M芯片)",
                info.dw_major_version, info.dw_minor_version, info.dw_build_number
            )));
        }

        if info.dw_major_version > 10 || info.dw_build_number >= 22000 {
            Ok(SupportedOs::Windows11 {
                build: info.dw_build_number,
            })
        } else {
            Ok(SupportedOs::Windows10 {
                build: info.dw_build_number,
            })
        }
    }
}

/// Parse the human-readable ICC `desc` tag description (both ICC v2 `desc` and v4 `mluc`)
/// so the UI displays the exact friendly Windows Color Profile name alongside the real ICC bytes!
fn parse_icc_desc_name(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 132 {
        return None;
    }
    let tag_count = u32::from_be_bytes([bytes[128], bytes[129], bytes[130], bytes[131]]) as usize;
    let mut off = 132usize;
    for _ in 0..tag_count.min(256) {
        if off + 12 > bytes.len() {
            break;
        }
        let sig = &bytes[off..off + 4];
        let toff = u32::from_be_bytes([bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]]) as usize;
        let tlen = u32::from_be_bytes([bytes[off + 8], bytes[off + 9], bytes[off + 10], bytes[off + 11]]) as usize;
        off += 12;
        if sig == b"desc" && toff + tlen <= bytes.len() && tlen >= 16 {
            let chunk = &bytes[toff..toff + tlen];
            if &chunk[0..4] == b"desc" {
                let ascii_len = u32::from_be_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]) as usize;
                if ascii_len > 1 && 12 + ascii_len <= chunk.len() {
                    let s = String::from_utf8_lossy(&chunk[12..12 + ascii_len - 1])
                        .trim_end_matches('\0')
                        .trim()
                        .to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            } else if &chunk[0..4] == b"mluc" && chunk.len() >= 28 {
                let rec_cnt = u32::from_be_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]) as usize;
                if rec_cnt >= 1 {
                    let slen = u32::from_be_bytes([chunk[20], chunk[21], chunk[22], chunk[23]]) as usize;
                    let soff = u32::from_be_bytes([chunk[24], chunk[25], chunk[26], chunk[27]]) as usize;
                    if slen >= 2 && soff + slen <= chunk.len() {
                        let u16s: Vec<u16> = chunk[soff..soff + slen]
                            .chunks_exact(2)
                            .map(|c| u16::from_be_bytes([c[0], c[1]]))
                            .collect();
                        let s = String::from_utf16_lossy(&u16s)
                            .trim_end_matches('\0')
                            .trim()
                            .to_string();
                        if !s.is_empty() {
                            return Some(s);
                        }
                    }
                }
            }
        }
    }
    None
}

fn resolve_windows_color_profile_path(name_or_path: &str) -> Option<PathBuf> {
    let trimmed = name_or_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = PathBuf::from(trimmed);
    if p.is_file() {
        return Some(p);
    }
    let sys_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let col_dir = sys_root.join(r"System32\spool\drivers\color");
    let candidate = col_dir.join(trimmed);
    if candidate.is_file() && std::fs::metadata(&candidate).map(|m| m.len()).unwrap_or(0) > 64 {
        return Some(candidate);
    }
    // Windows 11 virtual / legacy alias `sRGB.icm` or `sRGB` -> `sRGB Color Space Profile.icm`
    if trimmed.eq_ignore_ascii_case("sRGB.icm") || trimmed.eq_ignore_ascii_case("sRGB") {
        let srgb_p = col_dir.join("sRGB Color Space Profile.icm");
        if srgb_p.is_file() {
            return Some(srgb_p);
        }
    }
    None
}

/// Query Windows 11's modern per-display WCS color profile (`ColorProfileGetDisplayDefault` in `mscms.dll`)
/// and classic WCS (`WcsGetDefaultColorProfile`), which reflect live changes made in
/// Windows 11 Settings (`系统 > 屏幕 > 颜色配置文件`) — unlike legacy GDI `GetICMProfileW`!
fn query_windows_wcs_monitor_profile() -> Option<PathBuf> {
    use std::ffi::c_void;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Luid {
        low: u32,
        high: i32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DisplayConfigPathSourceInfo {
        adapter_id: Luid,
        id: u32,
        mode_info_idx: u32,
        status_flags: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DisplayConfigRational {
        numerator: u32,
        denominator: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DisplayConfigPathTargetInfo {
        adapter_id: Luid,
        id: u32,
        mode_info_idx: u32,
        output_technology: u32,
        rotation: u32,
        scaling: u32,
        refresh_rate: DisplayConfigRational,
        scanline_ordering: u32,
        target_available: i32,
        status_flags: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DisplayConfigPathInfo {
        source_info: DisplayConfigPathSourceInfo,
        target_info: DisplayConfigPathTargetInfo,
        flags: u32,
    }
    #[repr(C)]
    struct DisplayDeviceW {
        cb: u32,
        device_name: [u16; 32],
        device_string: [u16; 128],
        state_flags: u32,
        device_id: [u16; 128],
        device_key: [u16; 128],
    }

    #[repr(C)]
    struct DisplayConfigAdvColorInfo {
        req_type: u32,
        size: u32,
        adapter_id: Luid,
        id: u32,
        value: u32, // bit 0 = supported, bit 1 = enabled (HDR active!)
        color_encoding: u32,
        bits_per_color_channel: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetDisplayConfigBufferSizes(flags: u32, num_paths: *mut u32, num_modes: *mut u32) -> i32;
        fn QueryDisplayConfig(
            flags: u32,
            num_paths: *mut u32,
            path_array: *mut DisplayConfigPathInfo,
            num_modes: *mut u32,
            mode_array: *mut u8,
            current_topology_id: *mut u32,
        ) -> i32;
        fn DisplayConfigGetDeviceInfo(request_packet: *mut c_void) -> i32;
        fn EnumDisplayDevicesW(
            lp_device: *const u16,
            i_dev_num: u32,
            lp_display_device: *mut DisplayDeviceW,
            dw_flags: u32,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(hmem: *mut c_void) -> *mut c_void;
    }

    unsafe {
        let dll_w: Vec<u16> = "mscms.dll\0".encode_utf16().collect();
        let hmod = LoadLibraryExW(dll_w.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return None;
        }

        // Priority 1: Windows 11 22H2+ `ColorProfileGetDisplayDefault` (exact API behind Windows 11 Settings dropdown!)
        if let Some(p_cp) = GetProcAddress(hmod, b"ColorProfileGetDisplayDefault\0".as_ptr()) {
            type ColorProfileGetDisplayDefaultFn = extern "system" fn(
                u32,         // WCS_PROFILE_MANAGEMENT_SCOPE (0=SYSTEM_WIDE, 1=CURRENT_USER)
                u64,         // targetAdapterID (LUID packed as u64: low | (high << 32))
                u32,         // sourceID
                u32,         // COLORPROFILETYPE (0=CPT_ICC)
                u32,         // COLORPROFILESUBTYPE
                *mut *mut u16,
            ) -> i32;
            let get_disp_def: ColorProfileGetDisplayDefaultFn = std::mem::transmute(p_cp);

            const QDC_ONLY_ACTIVE_PATHS: u32 = 2;
            let mut n_paths = 0u32;
            let mut n_modes = 0u32;
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n_paths, &mut n_modes) == 0
                && n_paths > 0
            {
                let mut paths = vec![std::mem::zeroed::<DisplayConfigPathInfo>(); n_paths as usize];
                let mut modes = vec![0u8; (n_modes as usize).max(1) * 64];
                if QueryDisplayConfig(
                    QDC_ONLY_ACTIVE_PATHS,
                    &mut n_paths,
                    paths.as_mut_ptr(),
                    &mut n_modes,
                    modes.as_mut_ptr(),
                    std::ptr::null_mut(),
                ) == 0
                {
                    for path_info in &paths {
                        let luid_u64 = (path_info.target_info.adapter_id.low as u64)
                            | ((path_info.target_info.adapter_id.high as u32 as u64) << 32);
                        // Check live Windows HDR Active status on this exact display path:
                        // If Windows HDR is ON -> query CPST_EXTENDED_DISPLAY_COLOR_MODE (8) first (HDR profile)!
                        // If Windows HDR is OFF -> query CPST_STANDARD_DISPLAY_COLOR_MODE (7) first (SDR profile)!
                        let mut adv = DisplayConfigAdvColorInfo {
                            req_type: 9, // DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO
                            size: std::mem::size_of::<DisplayConfigAdvColorInfo>() as u32,
                            adapter_id: path_info.target_info.adapter_id,
                            id: path_info.target_info.id,
                            value: 0,
                            color_encoding: 0,
                            bits_per_color_channel: 0,
                        };
                        let hdr_on = DisplayConfigGetDeviceInfo(&mut adv as *mut _ as *mut c_void) == 0
                            && (adv.value & 2) != 0;
                        let subtypes: [u32; 4] = if hdr_on { [8, 7, 4, 0] } else { [7, 4, 0, 8] };
                        for id_val in [path_info.source_info.id, path_info.target_info.id] {
                            for scope in [1u32, 0u32] {
                                for subtype in subtypes {
                                    let mut name_ptr: *mut u16 = std::ptr::null_mut();
                                    let hr = get_disp_def(scope, luid_u64, id_val, 0, subtype, &mut name_ptr);
                                    if hr >= 0 && !name_ptr.is_null() {
                                        let mut len = 0usize;
                                        while *name_ptr.add(len) != 0 && len < 512 {
                                            len += 1;
                                        }
                                        let s = String::from_utf16_lossy(std::slice::from_raw_parts(name_ptr, len));
                                        LocalFree(name_ptr as *mut c_void);
                                        if let Some(p) = resolve_windows_color_profile_path(&s) {
                                            return Some(p);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Priority 2: Windows 10/11 `WcsGetDefaultColorProfile` using primary monitor's exact DeviceKey / DeviceID
        if let Some(p_wcs) = GetProcAddress(hmod, b"WcsGetDefaultColorProfile\0".as_ptr()) {
            type WcsGetDefaultColorProfileFn = extern "system" fn(
                u32,        // scope (0=SYSTEM_WIDE, 1=CURRENT_USER)
                *const u16, // pDeviceName
                u32,        // cptColorProfileType (0=CPT_ICC)
                u32,        // cpstColorProfileSubType (0=CPST_NONE)
                u32,        // dwProfileID
                u32,        // cbProfileName (bytes)
                *mut u16,   // pProfileName
            ) -> i32;
            let wcs_get: WcsGetDefaultColorProfileFn = std::mem::transmute(p_wcs);

            let mut disp: DisplayDeviceW = std::mem::zeroed();
            disp.cb = std::mem::size_of::<DisplayDeviceW>() as u32;
            let mut primary_dev_name: Option<[u16; 32]> = None;
            for idx in 0..8u32 {
                if EnumDisplayDevicesW(std::ptr::null(), idx, &mut disp, 0) == 0 {
                    break;
                }
                // DISPLAY_DEVICE_PRIMARY_DEVICE = 0x4
                if (disp.state_flags & 0x4) != 0 || primary_dev_name.is_none() {
                    primary_dev_name = Some(disp.device_name);
                    if (disp.state_flags & 0x4) != 0 {
                        break;
                    }
                }
            }
            if let Some(dname) = primary_dev_name {
                let mut mon: DisplayDeviceW = std::mem::zeroed();
                mon.cb = std::mem::size_of::<DisplayDeviceW>() as u32;
                // EDD_GET_DEVICE_INTERFACE_NAME = 0x1 returns the exact monitor PnP device key WCS expects!
                let mut keys: Vec<Vec<u16>> = Vec::new();
                if EnumDisplayDevicesW(dname.as_ptr(), 0, &mut mon, 1) != 0 {
                    keys.push(mon.device_id.to_vec());
                    keys.push(mon.device_key.to_vec());
                }
                if EnumDisplayDevicesW(dname.as_ptr(), 0, &mut mon, 0) != 0 {
                    keys.push(mon.device_key.to_vec());
                    keys.push(mon.device_name.to_vec());
                }
                keys.push(dname.to_vec());

                let mut buf = vec![0u16; 512];
                for scope in [1u32, 0u32] {
                    for k in &keys {
                        if k.first().copied().unwrap_or(0) == 0 {
                            continue;
                        }
                        // Official `icm.h`: CPST_NONE = 4, CPST_PERCEPTUAL = 0
                        for subtype in [4u32, 0u32] {
                            buf.fill(0);
                            let ok = wcs_get(
                                scope,
                                k.as_ptr(),
                                0, // CPT_ICC
                                subtype,
                                0,
                                (buf.len() * 2) as u32,
                                buf.as_mut_ptr(),
                            );
                            if ok != 0 {
                                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                                let s = String::from_utf16_lossy(&buf[..end]);
                                if let Some(p) = resolve_windows_color_profile_path(&s) {
                                    return Some(p);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn detect_windows_monitor_icc() -> MonitorIccInfo {
    use windows_sys::Win32::Graphics::Gdi::{CreateDCW, DeleteDC, GetDC, ReleaseDC};
    use windows_sys::Win32::UI::ColorSystem::GetICMProfileW;

    // 1. Live Windows 11 WCS (`ColorProfileGetDisplayDefault` / `WcsGetDefaultColorProfile`)
    if let Some(path) = query_windows_wcs_monitor_profile() {
        if let Ok(bytes) = std::fs::read(&path) {
            let file_lbl = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Windows Display ICC".to_string());
            let name = parse_icc_desc_name(&bytes).unwrap_or(file_lbl);
            return MonitorIccInfo {
                name,
                path: Some(path),
                bytes: Some(bytes),
            };
        }
    }

    // 2. Fallback: fresh DISPLAY DC + legacy GDI `GetICMProfileW`
    unsafe {
        let drv_w: Vec<u16> = "DISPLAY\0".encode_utf16().collect();
        let fresh_dc = CreateDCW(
            drv_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
        );
        let (hdc, created) = if !fresh_dc.is_null() {
            (fresh_dc, true)
        } else {
            (GetDC(std::ptr::null_mut()), false)
        };
        if !hdc.is_null() {
            let mut buf = vec![0u16; 512];
            let mut len = buf.len() as u32;
            let ok = GetICMProfileW(hdc, &mut len, buf.as_mut_ptr());
            if created {
                DeleteDC(hdc);
            } else {
                ReleaseDC(std::ptr::null_mut(), hdc);
            }
            if ok != 0 {
                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
                if let Ok(bytes) = std::fs::read(&path) {
                    let file_lbl = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Windows Display ICC".to_string());
                    let name = parse_icc_desc_name(&bytes).unwrap_or(file_lbl);
                    return MonitorIccInfo {
                        name,
                        path: Some(path),
                        bytes: Some(bytes),
                    };
                }
            }
        }
    }

    MonitorIccInfo {
        name: "sRGB (系统默认)".to_string(),
        path: None,
        bytes: None,
    }
}

/// Ultra-fast Windows Explorer shell thumbnail extraction (`IShellItemImageFactory::GetImage`).
/// Extracts `.mp4`/`.mov`/`.avi`/`.wmv` thumbnails in ~1-3ms using ~0 MB RAM instead of launching
/// heavy 4K software decoders! Returns `Some((rgba8, w, h))` or `None` if Windows has no thumbnail.
pub fn extract_windows_shell_thumbnail(path: &Path, max_edge: u32) -> Option<(Vec<u8>, u32, u32)> {
    extract_windows_shell_thumbnail_ex(path, max_edge, false)
}

/// Cache-only Windows Explorer shell thumbnail probe (`SIIGBF_INCACHEONLY`):
/// returns in < 0.5 ms ONLY if Explorer's thumbcache already contains this file (0 full-file decode!).
pub fn extract_windows_shell_thumbnail_cached(path: &Path, max_edge: u32) -> Option<(Vec<u8>, u32, u32)> {
    extract_windows_shell_thumbnail_ex(path, max_edge, true)
}

fn extract_windows_shell_thumbnail_ex(
    path: &Path,
    max_edge: u32,
    cache_only: bool,
) -> Option<(Vec<u8>, u32, u32)> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        d1: u32,
        d2: u16,
        d3: u16,
        d4: [u8; 8],
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SizeI {
        cx: i32,
        cy: i32,
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHCreateItemFromParsingName(
            psz_path: *const u16,
            pbc: *mut c_void,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    // IID_IShellItemImageFactory = {BCC18B79-BA16-442F-80C4-8A59C30C463B}
    const IID_SHELL_ITEM_IMAGE_FACTORY: Guid = Guid {
        d1: 0xBCC1_8B79,
        d2: 0xBA16,
        d3: 0x442F,
        d4: [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B],
    };
    const SIIGBF_RESIZETOFIT: i32 = 0x00;
    const SIIGBF_THUMBNAILONLY: i32 = 0x08;
    const SIIGBF_INCACHEONLY: i32 = 0x10;

    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = abs.to_string_lossy();
    let clean = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let mut wide: Vec<u16> = std::ffi::OsStr::new(clean).encode_wide().collect();
    wide.push(0);

    unsafe {
        let hr_co = CoInitializeEx(std::ptr::null_mut(), 0x2); // COINIT_APARTMENTTHREADED
        let need_uninit = hr_co == 0 || hr_co == 1;

        let mut factory: *mut c_void = std::ptr::null_mut();
        let hr = SHCreateItemFromParsingName(
            wide.as_ptr(),
            std::ptr::null_mut(),
            &IID_SHELL_ITEM_IMAGE_FACTORY,
            &mut factory,
        );
        if hr < 0 || factory.is_null() {
            if need_uninit {
                CoUninitialize();
            }
            return None;
        }

        // COM vtable: [0]=QueryInterface, [1]=AddRef, [2]=Release, [3]=GetImage
        let vtbl = *(factory as *const *const *const c_void);
        let release_fn: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        let get_image_fn: extern "system" fn(*mut c_void, SizeI, i32, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl.add(3));

        let edge = max_edge.clamp(64, 512) as i32;
        let flags = SIIGBF_RESIZETOFIT
            | SIIGBF_THUMBNAILONLY
            | if cache_only { SIIGBF_INCACHEONLY } else { 0 };
        let mut hbmp: *mut c_void = std::ptr::null_mut();
        let hr_img = get_image_fn(
            factory,
            SizeI { cx: edge, cy: edge },
            flags,
            &mut hbmp,
        );
        release_fn(factory);
        if need_uninit {
            CoUninitialize();
        }
        if hr_img < 0 || hbmp.is_null() {
            return None;
        }

        let mut bm: BITMAP = std::mem::zeroed();
        let got_obj = GetObjectW(
            hbmp,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bm as *mut _ as *mut c_void,
        );
        if got_obj == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
            DeleteObject(hbmp);
            return None;
        }
        let w = bm.bmWidth as u32;
        let h = bm.bmHeight as u32;
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        let rows = if !hdc.is_null() {
            let r = GetDIBits(
                hdc,
                hbmp,
                0,
                h,
                buf.as_mut_ptr() as *mut c_void,
                &mut bi,
                DIB_RGB_COLORS,
            );
            DeleteDC(hdc);
            r
        } else {
            0
        };
        DeleteObject(hbmp);
        if rows <= 0 {
            return None;
        }
        // Convert BGRA -> opaque RGBA8
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }
        Some((buf, w, h))
    }
}

/// Windows 10/11 built-in GDI+ dynamic decoder (for WMF / EMF / fallback formats).
pub fn decode_windows_native(path: &Path, max_edge: u32) -> CodecResult<FrameImage> {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::sync::OnceLock;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    #[repr(C)]
    struct GdiplusStartupInput {
        version: u32,
        debug_event_callback: *const c_void,
        suppress_background_thread: i32,
        suppress_external_codecs: i32,
    }
    #[repr(C)]
    struct BitmapData {
        width: u32,
        height: u32,
        stride: i32,
        pixel_format: i32,
        scan0: *mut u8,
        reserved: usize,
    }
    #[repr(C)]
    struct RectI {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    }

    struct GdiPlusApi {
        load_image: extern "system" fn(*const u16, *mut *mut c_void) -> i32,
        dispose_image: extern "system" fn(*mut c_void) -> i32,
        get_width: extern "system" fn(*mut c_void, *mut u32) -> i32,
        get_height: extern "system" fn(*mut c_void, *mut u32) -> i32,
        create_bitmap: extern "system" fn(i32, i32, i32, i32, *mut u8, *mut *mut c_void) -> i32,
        get_graphics: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
        delete_graphics: extern "system" fn(*mut c_void) -> i32,
        clear_graphics: extern "system" fn(*mut c_void, u32) -> i32,
        set_interp: extern "system" fn(*mut c_void, i32) -> i32,
        draw_image: extern "system" fn(*mut c_void, *mut c_void, i32, i32, i32, i32) -> i32,
        lock_bits: extern "system" fn(*mut c_void, *const RectI, u32, i32, *mut BitmapData) -> i32,
        unlock_bits: extern "system" fn(*mut c_void, *mut BitmapData) -> i32,
    }

    static API: OnceLock<Option<GdiPlusApi>> = OnceLock::new();
    let Some(api) = API.get_or_init(|| unsafe {
        let dll_w: Vec<u16> = "gdiplus.dll\0".encode_utf16().collect();
        let hmod = LoadLibraryExW(dll_w.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if hmod.is_null() {
            return None;
        }
        let sym = |name: &[u8]| -> Option<*const c_void> {
            GetProcAddress(hmod, name.as_ptr()).map(|f| f as *const c_void)
        };
        let startup: extern "system" fn(*mut usize, *const GdiplusStartupInput, *mut c_void) -> i32 =
            std::mem::transmute(sym(b"GdiplusStartup\0")?);
        let mut token = 0usize;
        let input = GdiplusStartupInput {
            version: 1,
            debug_event_callback: std::ptr::null(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        if startup(&mut token, &input, std::ptr::null_mut()) != 0 {
            return None;
        }
        Some(GdiPlusApi {
            load_image: std::mem::transmute(sym(b"GdipLoadImageFromFile\0")?),
            dispose_image: std::mem::transmute(sym(b"GdipDisposeImage\0")?),
            get_width: std::mem::transmute(sym(b"GdipGetImageWidth\0")?),
            get_height: std::mem::transmute(sym(b"GdipGetImageHeight\0")?),
            create_bitmap: std::mem::transmute(sym(b"GdipCreateBitmapFromScan0\0")?),
            get_graphics: std::mem::transmute(sym(b"GdipGetImageGraphicsContext\0")?),
            delete_graphics: std::mem::transmute(sym(b"GdipDeleteGraphics\0")?),
            clear_graphics: std::mem::transmute(sym(b"GdipGraphicsClear\0")?),
            set_interp: std::mem::transmute(sym(b"GdipSetInterpolationMode\0")?),
            draw_image: std::mem::transmute(sym(b"GdipDrawImageRectI\0")?),
            lock_bits: std::mem::transmute(sym(b"GdipBitmapLockBits\0")?),
            unlock_bits: std::mem::transmute(sym(b"GdipBitmapUnlockBits\0")?),
        })
    }) else {
        return Err(CodecError::DecodeFailed("gdiplus.dll 不可用".into()));
    };

    const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut img: *mut c_void = std::ptr::null_mut();
        if (api.load_image)(wide.as_ptr(), &mut img) != 0 || img.is_null() {
            return Err(CodecError::UnsupportedFormat);
        }
        let mut w = 0u32;
        let mut h = 0u32;
        (api.get_width)(img, &mut w);
        (api.get_height)(img, &mut h);
        if w == 0 || h == 0 {
            (api.dispose_image)(img);
            return Err(CodecError::DecodeFailed("无效图像尺寸".into()));
        }

        let edge = max_edge.max(256);
        let (tw, th) = if w.max(h) > edge {
            let scale = edge as f32 / w.max(h) as f32;
            (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1))
        } else {
            (w, h)
        };

        let mut bmp: *mut c_void = std::ptr::null_mut();
        if (api.create_bitmap)(
            tw as i32,
            th as i32,
            0,
            PIXEL_FORMAT_32BPP_ARGB,
            std::ptr::null_mut(),
            &mut bmp,
        ) != 0
        {
            (api.dispose_image)(img);
            return Err(CodecError::DecodeFailed("创建 GDI+ 位图失败".into()));
        }

        let mut gfx: *mut c_void = std::ptr::null_mut();
        if (api.get_graphics)(bmp, &mut gfx) == 0 && !gfx.is_null() {
            (api.clear_graphics)(gfx, 0x0000_0000);
            (api.set_interp)(gfx, 7); // HighQualityBicubic
            let draw_status = (api.draw_image)(gfx, img, 0, 0, tw as i32, th as i32);
            (api.delete_graphics)(gfx);
            if draw_status != 0 {
                (api.dispose_image)(bmp);
                (api.dispose_image)(img);
                return Err(CodecError::DecodeFailed(format!(
                    "GDI+ 绘制失败 (状态码 {draw_status})"
                )));
            }
        } else {
            (api.dispose_image)(bmp);
            (api.dispose_image)(img);
            return Err(CodecError::DecodeFailed("无法创建 GDI+ 绘图上下文".into()));
        }

        let rect = RectI { x: 0, y: 0, w: tw as i32, h: th as i32 };
        let mut bd = std::mem::zeroed::<BitmapData>();
        let mut rgba = vec![0u8; (tw as usize) * (th as usize) * 4];
        if (api.lock_bits)(bmp, &rect, 1, PIXEL_FORMAT_32BPP_ARGB, &mut bd) == 0 && !bd.scan0.is_null() {
            let stride = bd.stride.unsigned_abs() as usize;
            for y in 0..th as usize {
                let src_row = std::slice::from_raw_parts(bd.scan0.add(y * stride), tw as usize * 4);
                let dst_row = &mut rgba[y * tw as usize * 4..(y + 1) * tw as usize * 4];
                for x in 0..tw as usize {
                    dst_row[x * 4] = src_row[x * 4 + 2];
                    dst_row[x * 4 + 1] = src_row[x * 4 + 1];
                    dst_row[x * 4 + 2] = src_row[x * 4];
                    dst_row[x * 4 + 3] = src_row[x * 4 + 3];
                }
            }
            (api.unlock_bits)(bmp, &mut bd);
        } else {
            (api.dispose_image)(bmp);
            (api.dispose_image)(img);
            return Err(CodecError::DecodeFailed("GDI+ 锁定像素失败".into()));
        }

        (api.dispose_image)(bmp);
        (api.dispose_image)(img);

        Ok(FrameImage {
            width: tw,
            height: th,
            full_width: w,
            full_height: h,
            pixels: PixelBuffer::Rgba8(rgba),
            color_space: ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: "Windows GDI+".into(),
                backend_label: "Win10/11 GDI+".into(),
                ..Default::default()
            },
        })
    }
}

/// Zero-copy Windows 10/11 WIC (`windowscodecs.dll`) in-memory JPEG/PNG decoder.
/// Uses `IWICStream::InitializeFromMemory` -> `IWICImagingFactory::CreateDecoderFromStream`
/// -> optional `IWICBitmapScaler` (when `max_edge > 0`) -> `IWICFormatConverter` (32bpp RGBA)
/// with zero temp files and zero third-party dependencies.
pub fn decode_windows_image_memory_scaled(
    bytes: &[u8],
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_WIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xCACAF262,
        data2: 0x9370,
        data3: 0x4615,
        data4: [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A],
    };
    const IID_IWIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xEC5EC8A9,
        data2: 0xC395,
        data3: 0x4314,
        data4: [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70],
    };
    const GUID_WIC_PIXEL_FORMAT_32BPP_RGBA: Guid = Guid {
        data1: 0xF5C7AD2D,
        data2: 0x6A8D,
        data3: 0x43DD,
        data4: [0xA7, 0xA8, 0xA2, 0x99, 0x35, 0x26, 0x1A, 0xE9],
    };

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    #[inline]
    unsafe fn vtbl(obj: *mut c_void) -> *const *const c_void {
        *(obj as *const *const *const c_void)
    }

    #[inline]
    unsafe fn com_release(obj: *mut c_void) {
        if !obj.is_null() {
            let release: extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtbl(obj).add(2));
            release(obj);
        }
    }

    if bytes.len() < 16 || bytes.len() > u32::MAX as usize {
        return None;
    }

    unsafe {
        // COINIT_MULTITHREADED = 0x0; ignore RPC_E_CHANGED_MODE if thread already STA
        let _ = CoInitializeEx(std::ptr::null_mut(), 0);

        let mut factory: *mut c_void = std::ptr::null_mut();
        // CLSCTX_INPROC_SERVER = 0x1
        let hr = CoCreateInstance(
            &CLSID_WIC_IMAGING_FACTORY,
            std::ptr::null_mut(),
            1,
            &IID_IWIC_IMAGING_FACTORY,
            &mut factory,
        );
        if hr < 0 || factory.is_null() {
            return None;
        }

        // IWICImagingFactory::CreateStream (vtable slot 14)
        let mut stream: *mut c_void = std::ptr::null_mut();
        let create_stream: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(factory).add(14));
        if create_stream(factory, &mut stream) < 0 || stream.is_null() {
            com_release(factory);
            return None;
        }

        // IWICStream::InitializeFromMemory (vtable slot 16)
        let init_mem: extern "system" fn(*mut c_void, *const u8, u32) -> i32 =
            std::mem::transmute(*vtbl(stream).add(16));
        if init_mem(stream, bytes.as_ptr(), bytes.len() as u32) < 0 {
            com_release(stream);
            com_release(factory);
            return None;
        }

        // IWICImagingFactory::CreateDecoderFromStream (vtable slot 4)
        let mut decoder: *mut c_void = std::ptr::null_mut();
        let create_dec: extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            u32,
            *mut *mut c_void,
        ) -> i32 = std::mem::transmute(*vtbl(factory).add(4));
        if create_dec(factory, stream, std::ptr::null(), 0, &mut decoder) < 0 || decoder.is_null() {
            com_release(stream);
            com_release(factory);
            return None;
        }

        // IWICBitmapDecoder::GetFrame (vtable slot 13)
        let mut frame: *mut c_void = std::ptr::null_mut();
        let get_frame: extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(decoder).add(13));
        if get_frame(decoder, 0, &mut frame) < 0 || frame.is_null() {
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }

        // IWICBitmapSource::GetSize (vtable slot 3)
        let mut w: u32 = 0;
        let mut h: u32 = 0;
        let get_size: extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32 =
            std::mem::transmute(*vtbl(frame).add(3));
        if get_size(frame, &mut w, &mut h) < 0 || w < 1 || h < 1 {
            com_release(frame);
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }

        // Only engage WIC scaler when downscaling by >= 2x (takes advantage of JPEG DCT 1/2/4/8
        // hardware downscale & avoids giant PNG allocations). For slight ratios (< 2x, e.g. 4288->3840),
        // decoding native via WIC + multi-core Rayon downscale in `pipeline.rs` is 5x-6x faster than
        // single-threaded WIC Fant resampling!
        let (out_w, out_h, source_for_conv, scaler_to_release) =
            if max_edge > 0 && w.max(h) >= max_edge.saturating_mul(2) {
                let scale = max_edge as f32 / w.max(h) as f32;
                let dw = ((w as f32 * scale).round() as u32).max(1);
                let dh = ((h as f32 * scale).round() as u32).max(1);
                // IWICImagingFactory::CreateBitmapScaler (vtable slot 11)
                let mut scaler: *mut c_void = std::ptr::null_mut();
                let create_scaler: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
                    std::mem::transmute(*vtbl(factory).add(11));
                if create_scaler(factory, &mut scaler) >= 0 && !scaler.is_null() {
                    // IWICBitmapScaler::Initialize (vtable slot 8)
                    let init_scaler: extern "system" fn(
                        *mut c_void,
                        *mut c_void,
                        u32,
                        u32,
                        u32,
                    ) -> i32 = std::mem::transmute(*vtbl(scaler).add(8));
                    // Use WIC Fant (3) high-quality area-averaging anti-aliased resampling
                    // instead of 2-tap Linear (1) so scaled overviews/thumbnails never alias or look soft.
                    let interp = 3;
                    if init_scaler(scaler, frame, dw, dh, interp) >= 0 {
                        (dw, dh, scaler, scaler)
                    } else {
                        com_release(scaler);
                        (w, h, frame, std::ptr::null_mut())
                    }
                } else {
                    (w, h, frame, std::ptr::null_mut())
                }
            } else {
                (w, h, frame, std::ptr::null_mut())
            };

        // IWICImagingFactory::CreateFormatConverter (vtable slot 10)
        let mut conv: *mut c_void = std::ptr::null_mut();
        let create_conv: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(factory).add(10));
        if create_conv(factory, &mut conv) < 0 || conv.is_null() {
            if !scaler_to_release.is_null() {
                com_release(scaler_to_release);
            }
            com_release(frame);
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }

        // IWICFormatConverter::Initialize (vtable slot 8)
        let init_conv: extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            u32,
            *mut c_void,
            f64,
            u32,
        ) -> i32 = std::mem::transmute(*vtbl(conv).add(8));
        if init_conv(
            conv,
            source_for_conv,
            &GUID_WIC_PIXEL_FORMAT_32BPP_RGBA,
            0, // WICBitmapDitherTypeNone
            std::ptr::null_mut(),
            0.0,
            0, // WICBitmapPaletteTypeCustom
        ) < 0
        {
            com_release(conv);
            if !scaler_to_release.is_null() {
                com_release(scaler_to_release);
            }
            com_release(frame);
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }

        let stride = out_w.checked_mul(4)?;
        let total_bytes = (stride as usize).checked_mul(out_h as usize)?;
        if total_bytes > u32::MAX as usize {
            com_release(conv);
            if !scaler_to_release.is_null() {
                com_release(scaler_to_release);
            }
            com_release(frame);
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }
        let mut rgba = vec![0u8; total_bytes];

        // IWICBitmapSource::CopyPixels (vtable slot 7)
        let copy_pixels: extern "system" fn(*mut c_void, *const c_void, u32, u32, *mut u8) -> i32 =
            std::mem::transmute(*vtbl(conv).add(7));
        let ok = copy_pixels(
            conv,
            std::ptr::null(),
            stride,
            total_bytes as u32,
            rgba.as_mut_ptr(),
        ) >= 0;

        com_release(conv);
        if !scaler_to_release.is_null() {
            com_release(scaler_to_release);
        }
        com_release(frame);
        com_release(decoder);
        com_release(stream);
        com_release(factory);

        if ok {
            Some((rgba, out_w, out_h, w, h))
        } else {
            None
        }
    }
}

/// Decode a 10/12/16-bit image (e.g. 10-bit HEIC/AVIF) from memory via Windows WIC into lossless
/// 16-bit RGBA16 (`GUID_WICPixelFormat64bppRGBA`), preserving full high-bit-depth precision.
pub fn decode_windows_image_memory_16bit_scaled(
    bytes: &[u8],
    max_edge: u32,
) -> Option<(Vec<u16>, u32, u32, u32, u32)> {
    use std::ffi::c_void;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_WIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xCACAF262,
        data2: 0x9370,
        data3: 0x4615,
        data4: [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A],
    };
    const IID_IWIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xEC5EC8A9,
        data2: 0xC395,
        data3: 0x4314,
        data4: [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70],
    };
    const GUID_WIC_PIXEL_FORMAT_64BPP_RGBA: Guid = Guid {
        data1: 0x6FDDC324,
        data2: 0x4E03,
        data3: 0x4BFE,
        data4: [0xB1, 0x85, 0x3D, 0x77, 0x76, 0x8D, 0xC9, 0x16],
    };

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    #[inline]
    unsafe fn vtbl(obj: *mut c_void) -> *const *const c_void {
        *(obj as *const *const *const c_void)
    }

    #[inline]
    unsafe fn com_release(obj: *mut c_void) {
        if !obj.is_null() {
            let release: extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtbl(obj).add(2));
            release(obj);
        }
    }

    if bytes.len() < 16 || bytes.len() > u32::MAX as usize {
        return None;
    }

    unsafe {
        let _ = CoInitializeEx(std::ptr::null_mut(), 0);
        let mut factory: *mut c_void = std::ptr::null_mut();
        if CoCreateInstance(
            &CLSID_WIC_IMAGING_FACTORY,
            std::ptr::null_mut(),
            1,
            &IID_IWIC_IMAGING_FACTORY,
            &mut factory,
        ) < 0
            || factory.is_null()
        {
            return None;
        }

        let mut stream: *mut c_void = std::ptr::null_mut();
        let create_stream: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(factory).add(14));
        if create_stream(factory, &mut stream) < 0 || stream.is_null() {
            com_release(factory);
            return None;
        }

        let init_mem: extern "system" fn(*mut c_void, *const u8, u32) -> i32 =
            std::mem::transmute(*vtbl(stream).add(16));
        if init_mem(stream, bytes.as_ptr(), bytes.len() as u32) < 0 {
            com_release(stream);
            com_release(factory);
            return None;
        }

        let mut decoder: *mut c_void = std::ptr::null_mut();
        let create_dec: extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            u32,
            *mut *mut c_void,
        ) -> i32 = std::mem::transmute(*vtbl(factory).add(4));
        if create_dec(factory, stream, std::ptr::null(), 0, &mut decoder) < 0 || decoder.is_null() {
            com_release(stream);
            com_release(factory);
            return None;
        }

        let mut frame: *mut c_void = std::ptr::null_mut();
        let get_frame: extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(decoder).add(13));
        if get_frame(decoder, 0, &mut frame) < 0 || frame.is_null() {
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }

        let mut w: u32 = 0;
        let mut h: u32 = 0;
        let get_size: extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32 =
            std::mem::transmute(*vtbl(frame).add(3));
        if get_size(frame, &mut w, &mut h) < 0 || w < 1 || h < 1 {
            com_release(frame);
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }

        let (out_w, out_h, source_for_conv, scaler_to_release) =
            if max_edge > 0 && w.max(h) >= max_edge.saturating_mul(2) {
                let scale = max_edge as f32 / w.max(h) as f32;
                let dw = ((w as f32 * scale).round() as u32).max(1);
                let dh = ((h as f32 * scale).round() as u32).max(1);
                let mut scaler: *mut c_void = std::ptr::null_mut();
                let create_scaler: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
                    std::mem::transmute(*vtbl(factory).add(11));
                if create_scaler(factory, &mut scaler) >= 0 && !scaler.is_null() {
                    let init_scaler: extern "system" fn(
                        *mut c_void,
                        *mut c_void,
                        u32,
                        u32,
                        u32,
                    ) -> i32 = std::mem::transmute(*vtbl(scaler).add(8));
                    if init_scaler(scaler, frame, dw, dh, 3) >= 0 {
                        (dw, dh, scaler, scaler)
                    } else {
                        com_release(scaler);
                        (w, h, frame, std::ptr::null_mut())
                    }
                } else {
                    (w, h, frame, std::ptr::null_mut())
                }
            } else {
                (w, h, frame, std::ptr::null_mut())
            };

        let mut conv: *mut c_void = std::ptr::null_mut();
        let create_conv: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(factory).add(10));
        if create_conv(factory, &mut conv) < 0 || conv.is_null() {
            if !scaler_to_release.is_null() {
                com_release(scaler_to_release);
            }
            com_release(frame);
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }

        let init_conv: extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            u32,
            *mut c_void,
            f64,
            u32,
        ) -> i32 = std::mem::transmute(*vtbl(conv).add(8));
        if init_conv(
            conv,
            source_for_conv,
            &GUID_WIC_PIXEL_FORMAT_64BPP_RGBA,
            0,
            std::ptr::null_mut(),
            0.0,
            0,
        ) < 0
        {
            com_release(conv);
            if !scaler_to_release.is_null() {
                com_release(scaler_to_release);
            }
            com_release(frame);
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }

        let stride = out_w.checked_mul(8)?;
        let total_bytes = (stride as usize).checked_mul(out_h as usize)?;
        if total_bytes > u32::MAX as usize {
            com_release(conv);
            if !scaler_to_release.is_null() {
                com_release(scaler_to_release);
            }
            com_release(frame);
            com_release(decoder);
            com_release(stream);
            com_release(factory);
            return None;
        }
        let mut rgba16 = vec![0u16; (out_w as usize) * (out_h as usize) * 4];

        let copy_pixels: extern "system" fn(*mut c_void, *const c_void, u32, u32, *mut u8) -> i32 =
            std::mem::transmute(*vtbl(conv).add(7));
        let ok = copy_pixels(
            conv,
            std::ptr::null(),
            stride,
            total_bytes as u32,
            rgba16.as_mut_ptr() as *mut u8,
        ) >= 0;

        com_release(conv);
        if !scaler_to_release.is_null() {
            com_release(scaler_to_release);
        }
        com_release(frame);
        com_release(decoder);
        com_release(stream);
        com_release(factory);

        if ok {
            Some((rgba16, out_w, out_h, w, h))
        } else {
            None
        }
    }
}

/// Decode a JPEG/PNG byte slice directly from memory via Windows WIC at native full resolution.
pub fn decode_windows_jpeg_memory(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let (rgba, w, h, _, _) = decode_windows_image_memory_scaled(bytes, 0)?;
    Some((rgba, w, h))
}

/// Render page `page_index` (0-based) of a PDF or PDF-compatible Adobe `.ai` file via Windows 10/11
/// built-in WinRT `Windows.Data.Pdf.PdfDocument`. Returns `(rgba8, width, height, total_pages)`.
pub fn decode_windows_pdf_page_index(
    path: &Path,
    page_index: u32,
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32)> {
    decode_windows_pdf_page_roi(path, page_index, max_edge, None)
}

/// Render a specific 0-based page (or normalized `[u0, v0, u1, v1]` vector ROI) of a PDF / `.ai` file
/// via WinRT `Windows.Data.Pdf.PdfDocument` + `PdfPageRenderOptions::SetSourceRect` for
/// **100% zero-mosaic infinite vector zoom** at ultra-low latency!
pub fn decode_windows_pdf_page_roi(
    path: &Path,
    page_index: u32,
    max_edge: u32,
    roi_norm: Option<[f32; 4]>,
) -> Option<(Vec<u8>, u32, u32, u32)> {
    use std::ffi::c_void;
    use windows::core::{GUID, HSTRING};
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Foundation::Rect as WinRect;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Storage::StorageFile;

    // Ensure COM/WinRT MTA is initialized on background worker threads!
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
    }
    unsafe {
        let _ = CoInitializeEx(std::ptr::null_mut(), 0); // COINIT_MULTITHREADED
    }

    // WinRT Windows.Graphics.Imaging.BitmapEncoder::BmpEncoderId ({69BE8BB4-D66D-47C8-865A-ED1589433782})
    const BMP_ENCODER_ID: GUID = GUID::from_values(
        0x69be_8bb4,
        0xd66d,
        0x47c8,
        [0x86, 0x5a, 0xed, 0x15, 0x89, 0x43, 0x37, 0x82],
    );

    // Allow concurrent fast draft PDF/AI thumbnail renders (<= 140px) across workers for 4x speed;
    // only serialize larger intermediate PDF renders to avoid memory spikes.
    static PDF_THUMB_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _thumb_guard = if max_edge > 140 && max_edge <= 256 && roi_norm.is_none() {
        PDF_THUMB_LOCK.lock().ok()
    } else {
        None
    };

    let (file_len, mtime_secs) = std::fs::metadata(path)
        .map(|m| {
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (m.len(), mt)
        })
        .unwrap_or((0, 0));
    let abs_path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let path_str = abs_path.to_string_lossy();
    let clean_path = path_str.strip_prefix(r"\\?\").unwrap_or(&path_str);

    // 4-file thread-local LRU cache of opened WinRT `PdfDocument` handles so zooming & panning
    // NEVER re-opens `StorageFile` or re-parses the PDF xref table (~5x-10x faster ROI: 10-25 ms)!
    thread_local! {
        static WIN_PDF_DOC_CACHE: std::cell::RefCell<std::collections::VecDeque<(String, u64, u64, PdfDocument)>> =
            const { std::cell::RefCell::new(std::collections::VecDeque::new()) };
    }
    let cached_doc = WIN_PDF_DOC_CACHE.with(|cell| {
        let cache = cell.borrow();
        cache
            .iter()
            .find(|(p, fl, mt, _)| p == clean_path && *fl == file_len && *mt == mtime_secs)
            .map(|(_, _, _, d)| d.clone())
    });
    let doc = match cached_doc {
        Some(d) => d,
        None => {
            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean_path))
                .ok()?
                .get()
                .ok()?;
            let loaded = PdfDocument::LoadFromFileAsync(&file).ok()?.get().ok()?;
            WIN_PDF_DOC_CACHE.with(|cell| {
                let mut cache = cell.borrow_mut();
                cache.retain(|(p, _, _, _)| p != clean_path);
                if cache.len() >= 4 {
                    cache.pop_front();
                }
                cache.push_back((clean_path.to_string(), file_len, mtime_secs, loaded.clone()));
            });
            loaded
        }
    };
    let page_count = doc.PageCount().ok()?;
    if page_count == 0 {
        return None;
    }
    let idx = page_index.min(page_count - 1);
    let page = doc.GetPage(idx).ok()?;
    let size = page.Size().ok()?;
    let pw = size.Width.max(1.0);
    let ph = size.Height.max(1.0);

    let opts = PdfPageRenderOptions::new().ok()?;
    let (dw, dh) = if let Some([u0, v0, u1, v1]) = roi_norm {
        let cu0 = u0.clamp(0.0, 0.99999);
        let cv0 = v0.clamp(0.0, 0.99999);
        let cu1 = u1.clamp(cu0 + 1e-5, 1.0);
        let cv1 = v1.clamp(cv0 + 1e-5, 1.0);
        let rw = (cu1 - cu0) * pw;
        let rh = (cv1 - cv0) * ph;
        let _ = opts.SetSourceRect(WinRect {
            X: cu0 * pw,
            Y: cv0 * ph,
            Width: rw,
            Height: rh,
        });
        let target = max_edge.clamp(512, 3072) as f32;
        let scale = target / rw.max(rh).max(1e-4);
        (
            (rw * scale).round().clamp(1.0, 3072.0) as u32,
            (rh * scale).round().clamp(1.0, 3072.0) as u32,
        )
    } else {
        let preview_cap = if file_len > 32 * 1024 * 1024 {
            2800
        } else {
            3840
        };
        let target = max_edge.clamp(64, preview_cap) as f32;
        let scale = target / pw.max(ph);
        (
            (pw * scale).round().max(1.0) as u32,
            (ph * scale).round().max(1.0) as u32,
        )
    };

    opts.SetDestinationWidth(dw).ok()?;
    opts.SetDestinationHeight(dh).ok()?;
    let _ = opts.SetBitmapEncoderId(BMP_ENCODER_ID);
    let _ = opts.SetIsIgnoringHighContrast(true);

    let stream = InMemoryRandomAccessStream::new().ok()?;
    page.RenderWithOptionsToStreamAsync(&stream, &opts)
        .ok()?
        .get()
        .ok()?;
    let stream_size = stream.Size().ok()? as u32;
    if stream_size < 54 {
        return None;
    }
    stream.Seek(0).ok()?;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(stream_size).ok()?.get().ok()?;
    let mut raw_bytes = vec![0u8; stream_size as usize];
    reader.ReadBytes(&mut raw_bytes).ok()?;

    // Fast-path: direct zero-decompression 32-bit BGRA BMP parse (< 2 ms)
    if raw_bytes.len() >= 54 && &raw_bytes[0..2] == b"BM" {
        let data_offset =
            u32::from_le_bytes([raw_bytes[10], raw_bytes[11], raw_bytes[12], raw_bytes[13]])
                as usize;
        let bmp_w =
            i32::from_le_bytes([raw_bytes[18], raw_bytes[19], raw_bytes[20], raw_bytes[21]]);
        let bmp_h =
            i32::from_le_bytes([raw_bytes[22], raw_bytes[23], raw_bytes[24], raw_bytes[25]]);
        let bpp = u16::from_le_bytes([raw_bytes[28], raw_bytes[29]]);
        let bw = bmp_w.unsigned_abs();
        let bh = bmp_h.unsigned_abs();
        let row_bytes = (bw as usize).saturating_mul(4);
        let needed = data_offset.saturating_add(row_bytes.saturating_mul(bh as usize));
        if bpp == 32 && bw > 0 && bh > 0 && needed <= raw_bytes.len() {
            let mut rgba = vec![0u8; row_bytes * bh as usize];
            let top_down = bmp_h < 0;
            for y in 0..bh as usize {
                let src_y = if top_down { y } else { bh as usize - 1 - y };
                let src = &raw_bytes[data_offset + src_y * row_bytes..data_offset + (src_y + 1) * row_bytes];
                let dst = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 255;
                }
            }
            return Some((rgba, bw, bh, page_count));
        }
    }

    // Fallback: WIC natively decodes BMP/PNG/JPEG -> RGBA8
    let (rgba, w, h) = decode_windows_jpeg_memory(&raw_bytes)?;
    Some((rgba, w, h, page_count))
}

/// Render page 1 of a PDF or PDF-compatible Adobe `.ai` file.
pub fn decode_windows_pdf_page(path: &Path, max_edge: u32) -> Option<(Vec<u8>, u32, u32)> {
    let (rgba, w, h, _) = decode_windows_pdf_page_index(path, 0, max_edge)?;
    Some((rgba, w, h))
}

/// File-based Windows WIC (`CreateDecoderFromFilename`) fast scaled overview decoder.
/// Avoids mapping or reading a 100+ MB compressed file into RAM and uses native JPEG DCT / Fant scaling.
/// Returns `Some((rgba8, out_w, out_h, orig_w, orig_h))`.
pub fn decode_windows_image_file_scaled(
    path: &Path,
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const CLSID_WIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xCACAF262,
        data2: 0x9370,
        data3: 0x4615,
        data4: [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A],
    };
    const IID_IWIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xEC5EC8A9,
        data2: 0xC395,
        data3: 0x4314,
        data4: [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70],
    };
    const GUID_WIC_PIXEL_FORMAT_32BPP_RGBA: Guid = Guid {
        data1: 0xF5C7AD2D,
        data2: 0x6A8D,
        data3: 0x43DD,
        data4: [0xA7, 0xA8, 0xA2, 0x99, 0x35, 0x26, 0x1A, 0xE9],
    };
    const GENERIC_READ: u32 = 0x8000_0000;

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    #[inline]
    unsafe fn vtbl(obj: *mut c_void) -> *const *const c_void {
        *(obj as *const *const *const c_void)
    }

    #[inline]
    unsafe fn com_release(obj: *mut c_void) {
        if !obj.is_null() {
            let release: extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtbl(obj).add(2));
            release(obj);
        }
    }

    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let _ = CoInitializeEx(std::ptr::null_mut(), 0);
        let mut factory: *mut c_void = std::ptr::null_mut();
        if CoCreateInstance(
            &CLSID_WIC_IMAGING_FACTORY,
            std::ptr::null_mut(),
            1,
            &IID_IWIC_IMAGING_FACTORY,
            &mut factory,
        ) < 0
            || factory.is_null()
        {
            return None;
        }

        // IWICImagingFactory::CreateDecoderFromFilename (vtable slot 3)
        let mut decoder: *mut c_void = std::ptr::null_mut();
        let create_dec: extern "system" fn(
            *mut c_void,
            *const u16,
            *const Guid,
            u32,
            u32,
            *mut *mut c_void,
        ) -> i32 = std::mem::transmute(*vtbl(factory).add(3));
        if create_dec(factory, wide.as_ptr(), std::ptr::null(), GENERIC_READ, 0, &mut decoder) < 0
            || decoder.is_null()
        {
            com_release(factory);
            return None;
        }

        let mut frame: *mut c_void = std::ptr::null_mut();
        let get_frame: extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(decoder).add(13));
        if get_frame(decoder, 0, &mut frame) < 0 || frame.is_null() {
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let mut w = 0u32;
        let mut h = 0u32;
        let get_size: extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32 =
            std::mem::transmute(*vtbl(frame).add(3));
        if get_size(frame, &mut w, &mut h) < 0 || w == 0 || h == 0 {
            com_release(frame);
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let (out_w, out_h, source, scaler) = if max_edge > 0 && w.max(h) > max_edge {
            let scale = max_edge as f32 / w.max(h) as f32;
            let dw = ((w as f32 * scale).round() as u32).max(1);
            let dh = ((h as f32 * scale).round() as u32).max(1);
            let mut sc: *mut c_void = std::ptr::null_mut();
            let create_scaler: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
                std::mem::transmute(*vtbl(factory).add(11));
            if create_scaler(factory, &mut sc) >= 0 && !sc.is_null() {
                // IWICBitmapScaler::Initialize (slot 8): Linear (1) for fast thumbnails (<=200px, 5-10x faster on 4K/8K PNGs!),
                // Fant (3) for high-quality viewport overviews!
                let interp_mode: u32 = if max_edge <= 200 { 1 } else { 3 };
                let init_scaler: extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32) -> i32 =
                    std::mem::transmute(*vtbl(sc).add(8));
                if init_scaler(sc, frame, dw, dh, interp_mode) >= 0 {
                    (dw, dh, sc, sc)
                } else {
                    com_release(sc);
                    (w, h, frame, std::ptr::null_mut())
                }
            } else {
                (w, h, frame, std::ptr::null_mut())
            }
        } else {
            (w, h, frame, std::ptr::null_mut())
        };

        let mut converter: *mut c_void = std::ptr::null_mut();
        let create_conv: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(factory).add(10));
        if create_conv(factory, &mut converter) < 0 || converter.is_null() {
            com_release(scaler);
            com_release(frame);
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let init_conv: extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            u32,
            *mut c_void,
            f64,
            u32,
        ) -> i32 = std::mem::transmute(*vtbl(converter).add(8));
        if init_conv(
            converter,
            source,
            &GUID_WIC_PIXEL_FORMAT_32BPP_RGBA,
            0,
            std::ptr::null_mut(),
            0.0,
            0,
        ) < 0
        {
            com_release(converter);
            com_release(scaler);
            com_release(frame);
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let stride = out_w.checked_mul(4)?;
        let buf_len = (stride as usize).checked_mul(out_h as usize)?;
        let mut rgba = vec![0u8; buf_len];
        let copy_pixels: extern "system" fn(*mut c_void, *const c_void, u32, u32, *mut u8) -> i32 =
            std::mem::transmute(*vtbl(converter).add(7));
        let hr = copy_pixels(
            converter,
            std::ptr::null(),
            stride,
            buf_len as u32,
            rgba.as_mut_ptr(),
        );
        com_release(converter);
        com_release(scaler);
        com_release(frame);
        com_release(decoder);
        com_release(factory);
        if hr < 0 {
            return None;
        }
        Some((rgba, out_w, out_h, w, h))
    }
}

/// Stream an image file sequentially in horizontal strips of `strip_rows` height via Windows WIC
/// (`CreateDecoderFromFilename` -> `IWICFormatConverter` -> `CopyPixels(WICRect)`).
///
/// Memory footprint is strictly bounded by `width * strip_rows * bpp` (e.g. ~10.9 MB for a
/// 10652×14204 151MP JPEG with `strip_rows = 256`), never allocating a full-frame CPU buffer!
/// Calls `on_strip(y0, rows, width, height, strip_bytes)` for each strip.
pub fn stream_windows_image_file_strips<F>(
    path: &Path,
    strip_rows: u32,
    want_16bit: bool,
    mut on_strip: F,
) -> Option<(u32, u32)>
where
    F: FnMut(u32, u32, u32, u32, &[u8]) -> bool,
{
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct WicRect {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    const CLSID_WIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xCACAF262,
        data2: 0x9370,
        data3: 0x4615,
        data4: [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A],
    };
    const IID_IWIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xEC5EC8A9,
        data2: 0xC395,
        data3: 0x4314,
        data4: [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70],
    };
    const GUID_WIC_PIXEL_FORMAT_32BPP_RGBA: Guid = Guid {
        data1: 0xF5C7AD2D,
        data2: 0x6A8D,
        data3: 0x43DD,
        data4: [0xA7, 0xA8, 0xA2, 0x99, 0x35, 0x26, 0x1A, 0xE9],
    };
    const GUID_WIC_PIXEL_FORMAT_64BPP_RGBA: Guid = Guid {
        data1: 0x6FDDC324,
        data2: 0x4E03,
        data3: 0x4BFE,
        data4: [0xB1, 0x85, 0x3D, 0x77, 0x76, 0x8D, 0xC9, 0x16],
    };
    const GENERIC_READ: u32 = 0x8000_0000;

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    #[inline]
    unsafe fn vtbl(obj: *mut c_void) -> *const *const c_void {
        *(obj as *const *const *const c_void)
    }

    #[inline]
    unsafe fn com_release(obj: *mut c_void) {
        if !obj.is_null() {
            let release: extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtbl(obj).add(2));
            release(obj);
        }
    }

    let strip_h = strip_rows.max(16);
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let _ = CoInitializeEx(std::ptr::null_mut(), 0);
        let mut factory: *mut c_void = std::ptr::null_mut();
        if CoCreateInstance(
            &CLSID_WIC_IMAGING_FACTORY,
            std::ptr::null_mut(),
            1,
            &IID_IWIC_IMAGING_FACTORY,
            &mut factory,
        ) < 0
            || factory.is_null()
        {
            return None;
        }

        let mut decoder: *mut c_void = std::ptr::null_mut();
        let create_dec: extern "system" fn(
            *mut c_void,
            *const u16,
            *const Guid,
            u32,
            u32,
            *mut *mut c_void,
        ) -> i32 = std::mem::transmute(*vtbl(factory).add(3));
        // WICDecodeMetadataCacheOnDemand = 0 (strictly avoids upfront full decode)
        if create_dec(factory, wide.as_ptr(), std::ptr::null(), GENERIC_READ, 0, &mut decoder) < 0
            || decoder.is_null()
        {
            com_release(factory);
            return None;
        }

        let mut frame: *mut c_void = std::ptr::null_mut();
        let get_frame: extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(decoder).add(13));
        if get_frame(decoder, 0, &mut frame) < 0 || frame.is_null() {
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let mut w = 0u32;
        let mut h = 0u32;
        let get_size: extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32 =
            std::mem::transmute(*vtbl(frame).add(3));
        if get_size(frame, &mut w, &mut h) < 0 || w == 0 || h == 0 {
            com_release(frame);
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let mut converter: *mut c_void = std::ptr::null_mut();
        let create_conv: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(factory).add(10));
        if create_conv(factory, &mut converter) < 0 || converter.is_null() {
            com_release(frame);
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let dst_fmt = if want_16bit {
            &GUID_WIC_PIXEL_FORMAT_64BPP_RGBA
        } else {
            &GUID_WIC_PIXEL_FORMAT_32BPP_RGBA
        };
        let init_conv: extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            u32,
            *mut c_void,
            f64,
            u32,
        ) -> i32 = std::mem::transmute(*vtbl(converter).add(8));
        if init_conv(converter, frame, dst_fmt, 0, std::ptr::null_mut(), 0.0, 0) < 0 {
            com_release(converter);
            com_release(frame);
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let bpp = if want_16bit { 8u32 } else { 4u32 };
        let stride = w.checked_mul(bpp)?;
        let max_rows = strip_h.min(h);
        let buf_len = (stride as usize).checked_mul(max_rows as usize)?;
        let mut strip_buf = vec![0u8; buf_len];

        let copy_pixels: extern "system" fn(
            *mut c_void,
            *const WicRect,
            u32,
            u32,
            *mut u8,
        ) -> i32 = std::mem::transmute(*vtbl(converter).add(7));

        let mut y = 0u32;
        let mut ok = true;
        while y < h {
            let rows = strip_h.min(h - y);
            let rect = WicRect {
                x: 0,
                y: y as i32,
                width: w as i32,
                height: rows as i32,
            };
            let bytes_needed = (stride as usize) * (rows as usize);
            if copy_pixels(
                converter,
                &rect,
                stride,
                bytes_needed as u32,
                strip_buf.as_mut_ptr(),
            ) < 0
            {
                ok = false;
                break;
            }
            if !on_strip(y, rows, w, h, &strip_buf[..bytes_needed]) {
                ok = false;
                break;
            }
            y += rows;
        }

        com_release(converter);
        com_release(frame);
        com_release(decoder);
        com_release(factory);

        if ok {
            Some((w, h))
        } else {
            None
        }
    }
}

/// Query real physical RAM `(total_mb, avail_mb)` via `GlobalMemoryStatusEx` (< 0.05 ms).
pub fn query_windows_memory_mb() -> (u64, u64) {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }
    unsafe {
        let mut st: MemoryStatusEx = std::mem::zeroed();
        st.dw_length = std::mem::size_of::<MemoryStatusEx>() as u32;
        if GlobalMemoryStatusEx(&mut st) != 0 {
            (
                st.ull_total_phys / (1024 * 1024),
                st.ull_avail_phys / (1024 * 1024),
            )
        } else {
            (0, 0)
        }
    }
}

/// Detect whether `path`'s underlying drive has rotational seek penalty (HDD / USB / Network / Optical).
/// Cached per drive letter `A..Z` so repeat lookups take < 50 ns; requires ZERO admin rights.
pub fn is_windows_path_on_hdd(path: &Path) -> bool {
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};

    static DRIVE_CACHE: OnceLock<Mutex<[Option<bool>; 26]>> = OnceLock::new();

    let s = path.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    // Network UNC path (`\\server\share`) always behaves as high-latency non-local storage
    if stripped.starts_with(r"\\") {
        return true;
    }
    let bytes = stripped.as_bytes();
    let drive_letter = if bytes.len() >= 2 && bytes[1] == b':' {
        bytes[0].to_ascii_uppercase()
    } else if let Ok(cwd) = std::env::current_dir() {
        let cs = cwd.to_string_lossy();
        let cb = cs.as_bytes();
        if cb.len() >= 2 && cb[1] == b':' {
            cb[0].to_ascii_uppercase()
        } else {
            return false;
        }
    } else {
        return false;
    };

    if !(b'A'..=b'Z').contains(&drive_letter) {
        return false;
    }
    let idx = (drive_letter - b'A') as usize;
    let cache = DRIVE_CACHE.get_or_init(|| Mutex::new([None; 26]));
    if let Ok(g) = cache.lock() {
        if let Some(cached) = g[idx] {
            return cached;
        }
    }

    #[repr(C)]
    struct StoragePropertyQuery {
        property_id: u32,
        query_type: u32,
        additional_parameters: [u8; 4],
    }
    #[repr(C)]
    struct DeviceSeekPenaltyDescriptor {
        version: u32,
        size: u32,
        incurs_seek_penalty: u8,
        _pad: [u8; 3],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(lp_root_path_name: *const u16) -> u32;
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: isize,
        ) -> isize;
        fn DeviceIoControl(
            h_device: isize,
            dw_io_control_code: u32,
            lp_in_buffer: *const c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    let is_hdd = unsafe {
        let root_w: [u16; 4] = [drive_letter as u16, b':' as u16, b'\\' as u16, 0];
        let dtype = GetDriveTypeW(root_w.as_ptr());
        // DRIVE_REMOVABLE (2), DRIVE_REMOTE (4), DRIVE_CDROM (5) -> treat as seek-sensitive
        if matches!(dtype, 2 | 4 | 5) {
            true
        } else if dtype == 6 {
            // DRIVE_RAMDISK
            false
        } else {
            let vol_w: [u16; 7] = [
                b'\\' as u16,
                b'\\' as u16,
                b'.' as u16,
                b'\\' as u16,
                drive_letter as u16,
                b':' as u16,
                0,
            ];
            let h = CreateFileW(
                vol_w.as_ptr(),
                0, // metadata-only query (zero admin rights required!)
                3, // FILE_SHARE_READ | FILE_SHARE_WRITE
                std::ptr::null_mut(),
                3, // OPEN_EXISTING
                0,
                0,
            );
            if h == -1isize || h == 0 {
                false
            } else {
                const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
                let query = StoragePropertyQuery {
                    property_id: 7, // StorageDeviceSeekPenaltyProperty
                    query_type: 0,  // PropertyStandardQuery
                    additional_parameters: [0; 4],
                };
                let mut desc = DeviceSeekPenaltyDescriptor {
                    version: 0,
                    size: 0,
                    incurs_seek_penalty: 0,
                    _pad: [0; 3],
                };
                let mut returned = 0u32;
                let ok = DeviceIoControl(
                    h,
                    IOCTL_STORAGE_QUERY_PROPERTY,
                    &query as *const _ as *const c_void,
                    std::mem::size_of::<StoragePropertyQuery>() as u32,
                    &mut desc as *mut _ as *mut c_void,
                    std::mem::size_of::<DeviceSeekPenaltyDescriptor>() as u32,
                    &mut returned,
                    std::ptr::null_mut(),
                );
                CloseHandle(h);
                ok != 0 && returned >= 9 && desc.incurs_seek_penalty != 0
            }
        }
    };

    if let Ok(mut g) = cache.lock() {
        g[idx] = Some(is_hdd);
    }
    is_hdd
}

/// Zero-disk-scratch Windows WIC lossless ROI decoder:
/// Reads ONLY the requested `roi` region from disk (with optional Fant downscale when
/// `roi.width.max(roi.height) > max_edge`), writing 0 bytes to `%TEMP%`!
pub fn decode_windows_image_file_roi(
    path: &Path,
    roi: jojiu_core::RectU32,
    max_edge: u32,
) -> Option<(Vec<u8>, u32, u32, u32, u32)> {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }
    #[repr(C)]
    struct WicRect {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    const CLSID_WIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xCACAF262,
        data2: 0x9370,
        data3: 0x4615,
        data4: [0xA1, 0x3B, 0x9F, 0x55, 0x39, 0xDA, 0x4C, 0x0A],
    };
    const IID_IWIC_IMAGING_FACTORY: Guid = Guid {
        data1: 0xEC5EC8A9,
        data2: 0xC395,
        data3: 0x4314,
        data4: [0x9C, 0x77, 0x54, 0xD7, 0xA9, 0x35, 0xFF, 0x70],
    };
    const GUID_WIC_PIXEL_FORMAT_32BPP_RGBA: Guid = Guid {
        data1: 0xF5C7AD2D,
        data2: 0x6A8D,
        data3: 0x43DD,
        data4: [0xA7, 0xA8, 0xA2, 0x99, 0x35, 0x26, 0x1A, 0xE9],
    };
    const GENERIC_READ: u32 = 0x8000_0000;

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
        fn CoCreateInstance(
            rclsid: *const Guid,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
    }

    #[inline]
    unsafe fn vtbl(obj: *mut c_void) -> *const *const c_void {
        *(obj as *const *const *const c_void)
    }
    #[inline]
    unsafe fn com_release(obj: *mut c_void) {
        if !obj.is_null() {
            let release: extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtbl(obj).add(2));
            release(obj);
        }
    }

    if roi.width == 0 || roi.height == 0 {
        return None;
    }

    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let _ = CoInitializeEx(std::ptr::null_mut(), 0);
        let mut factory: *mut c_void = std::ptr::null_mut();
        if CoCreateInstance(
            &CLSID_WIC_IMAGING_FACTORY,
            std::ptr::null_mut(),
            1,
            &IID_IWIC_IMAGING_FACTORY,
            &mut factory,
        ) < 0
            || factory.is_null()
        {
            return None;
        }

        let mut decoder: *mut c_void = std::ptr::null_mut();
        let create_dec: extern "system" fn(
            *mut c_void,
            *const u16,
            *const Guid,
            u32,
            u32,
            *mut *mut c_void,
        ) -> i32 = std::mem::transmute(*vtbl(factory).add(3));
        if create_dec(factory, wide.as_ptr(), std::ptr::null(), GENERIC_READ, 0, &mut decoder) < 0
            || decoder.is_null()
        {
            com_release(factory);
            return None;
        }

        let mut frame: *mut c_void = std::ptr::null_mut();
        let get_frame: extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(decoder).add(13));
        if get_frame(decoder, 0, &mut frame) < 0 || frame.is_null() {
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let mut orig_w = 0u32;
        let mut orig_h = 0u32;
        let get_size: extern "system" fn(*mut c_void, *mut u32, *mut u32) -> i32 =
            std::mem::transmute(*vtbl(frame).add(3));
        if get_size(frame, &mut orig_w, &mut orig_h) < 0 || orig_w == 0 || orig_h == 0 {
            com_release(frame);
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let rx0 = roi.x.min(orig_w.saturating_sub(1));
        let ry0 = roi.y.min(orig_h.saturating_sub(1));
        let rw = roi.width.min(orig_w.saturating_sub(rx0)).max(1);
        let rh = roi.height.min(orig_h.saturating_sub(ry0)).max(1);

        // Scale the source before clipping ONLY when the requested ROI itself exceeds `max_edge`
        let (source, scaler, copy_rect, out_w, out_h) = if max_edge > 0 && rw.max(rh) > max_edge {
            let scale = max_edge as f64 / rw.max(rh) as f64;
            let sw = ((orig_w as f64 * scale).round() as u32).max(1);
            let sh = ((orig_h as f64 * scale).round() as u32).max(1);
            let cx0 = ((rx0 as f64 * scale).floor() as u32).min(sw.saturating_sub(1));
            let cy0 = ((ry0 as f64 * scale).floor() as u32).min(sh.saturating_sub(1));
            let cw = ((rw as f64 * scale).round() as u32)
                .min(sw.saturating_sub(cx0))
                .max(1);
            let ch = ((rh as f64 * scale).round() as u32)
                .min(sh.saturating_sub(cy0))
                .max(1);
            let mut sc: *mut c_void = std::ptr::null_mut();
            let create_scaler: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
                std::mem::transmute(*vtbl(factory).add(11));
            if create_scaler(factory, &mut sc) >= 0 && !sc.is_null() {
                let init_scaler: extern "system" fn(*mut c_void, *mut c_void, u32, u32, u32) -> i32 =
                    std::mem::transmute(*vtbl(sc).add(8));
                if init_scaler(sc, frame, sw, sh, 3) >= 0 {
                    (
                        sc,
                        sc,
                        WicRect { x: cx0 as i32, y: cy0 as i32, width: cw as i32, height: ch as i32 },
                        cw,
                        ch,
                    )
                } else {
                    com_release(sc);
                    (
                        frame,
                        std::ptr::null_mut(),
                        WicRect { x: rx0 as i32, y: ry0 as i32, width: rw as i32, height: rh as i32 },
                        rw,
                        rh,
                    )
                }
            } else {
                (
                    frame,
                    std::ptr::null_mut(),
                    WicRect { x: rx0 as i32, y: ry0 as i32, width: rw as i32, height: rh as i32 },
                    rw,
                    rh,
                )
            }
        } else {
            (
                frame,
                std::ptr::null_mut(),
                WicRect { x: rx0 as i32, y: ry0 as i32, width: rw as i32, height: rh as i32 },
                rw,
                rh,
            )
        };

        let mut converter: *mut c_void = std::ptr::null_mut();
        let create_conv: extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl(factory).add(10));
        if create_conv(factory, &mut converter) < 0 || converter.is_null() {
            com_release(scaler);
            com_release(frame);
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let init_conv: extern "system" fn(
            *mut c_void,
            *mut c_void,
            *const Guid,
            u32,
            *mut c_void,
            f64,
            u32,
        ) -> i32 = std::mem::transmute(*vtbl(converter).add(8));
        if init_conv(
            converter,
            source,
            &GUID_WIC_PIXEL_FORMAT_32BPP_RGBA,
            0,
            std::ptr::null_mut(),
            0.0,
            0,
        ) < 0
        {
            com_release(converter);
            com_release(scaler);
            com_release(frame);
            com_release(decoder);
            com_release(factory);
            return None;
        }

        let stride = out_w.checked_mul(4)?;
        let buf_len = (stride as usize).checked_mul(out_h as usize)?;
        let mut rgba = vec![0u8; buf_len];
        let copy_pixels: extern "system" fn(
            *mut c_void,
            *const WicRect,
            u32,
            u32,
            *mut u8,
        ) -> i32 = std::mem::transmute(*vtbl(converter).add(7));
        let ok = copy_pixels(
            converter,
            &copy_rect,
            stride,
            buf_len as u32,
            rgba.as_mut_ptr(),
        ) >= 0;

        com_release(converter);
        com_release(scaler);
        com_release(frame);
        com_release(decoder);
        com_release(factory);

        if ok {
            Some((rgba, out_w, out_h, orig_w, orig_h))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires interactive Windows WinRT file access"]
    fn diag_windows_pdf_page() {
        let minimal_pdf = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj\n3 0 obj<</Type/Page/MediaBox[0 0 200 200]/Parent 2 0 R>>endobj\nxref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000115 00000 n \ntrailer<</Size 4/Root 1 0 R>>\nstartxref\n190\n%%EOF\n";
        let p = std::env::temp_dir().join("jojiu_diag_test.pdf");
        std::fs::write(&p, minimal_pdf).unwrap();
        let res = std::thread::spawn(move || {
            use std::ffi::c_void;
            use windows::core::{GUID, HSTRING};
            use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
            use windows::Storage::StorageFile;
            use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};

            #[link(name = "ole32")]
            extern "system" {
                fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
            }
            let hr = unsafe { CoInitializeEx(std::ptr::null_mut(), 0) };
            println!("CoInitializeEx hr={hr:#x}");

            let abs_path = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            let path_str = abs_path.to_string_lossy();
            let clean_path = path_str.strip_prefix(r"\\?\").unwrap_or(&path_str);
            println!("clean_path={clean_path}");

            let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(clean_path))
                .and_then(|op| op.get());
            println!("GetFileFromPathAsync={:?}", file.as_ref().err());
            let file = file.unwrap();

            let doc = PdfDocument::LoadFromFileAsync(&file).and_then(|op| op.get());
            println!("LoadFromFileAsync={:?}", doc.as_ref().err());
            let doc = doc.unwrap();
            println!("PageCount={:?}", doc.PageCount());

            let page = doc.GetPage(0).unwrap();
            let opts = PdfPageRenderOptions::new().unwrap();
            opts.SetDestinationWidth(200).unwrap();
            opts.SetDestinationHeight(200).unwrap();
            const BMP_ENCODER_ID: GUID = GUID::from_values(
                0x69be_8bb4,
                0xd66d,
                0x47c8,
                [0x86, 0x5a, 0xed, 0x15, 0x89, 0x43, 0x37, 0x82],
            );
            println!("SetBitmapEncoderId={:?}", opts.SetBitmapEncoderId(BMP_ENCODER_ID));
            let stream = InMemoryRandomAccessStream::new().unwrap();
            let r = page.RenderWithOptionsToStreamAsync(&stream, &opts).and_then(|op| op.get());
            println!("RenderWithOptionsToStreamAsync={:?}", r);
            let sz = stream.Size().unwrap();
            println!("stream_size={sz}");
            stream.Seek(0).unwrap();
            let reader = DataReader::CreateDataReader(&stream).unwrap();
            reader.LoadAsync(sz as u32).unwrap().get().unwrap();
            let mut buf = vec![0u8; sz as usize];
            reader.ReadBytes(&mut buf).unwrap();
            println!("magic={:?}", &buf[..buf.len().min(16)]);
            let decoded = decode_windows_pdf_page(&p, 200);
            println!("decode_windows_pdf_page={:?}", decoded.as_ref().map(|(_, w, h)| (*w, *h)));
            decoded.is_some()
        })
        .join()
        .unwrap();
        assert!(res);
    }

    #[test]
    fn test_detect_windows_monitor_icc_live() {
        for f in ["Default.icm", "CalibratedDisplayProfile-0.icc", "CalibratedDisplayProfile-3.icc", "sRGB Color Space Profile.icm"] {
            let p = PathBuf::from(r"C:\Windows\System32\spool\drivers\color").join(f);
            if let Ok(b) = std::fs::read(&p) {
                println!("ICC FILE {f} => desc={:?}", parse_icc_desc_name(&b));
            }
        }
        let info = detect_windows_monitor_icc();
        println!(
            "LIVE WIN11 ICC => name={:?} path={:?} bytes={}",
            info.name,
            info.path,
            info.bytes.as_ref().map_or(0, |b| b.len())
        );
        assert!(!info.name.is_empty());
    }
}
