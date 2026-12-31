use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const APP_VERSION_MAJOR: u16 = 2;
const APP_VERSION_MINOR: u16 = 0;
const APP_VERSION_PATCH: u16 = 0;
const APP_VERSION_BUILD: u16 = 0;

/// Windows 10/11 compatibility + PerMonitorV2 DPI-awareness application manifest.
/// CRITICAL: Including the Windows 10/11 `{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}` GUID
/// prevents Windows from lying "Windows 8" to `libmpv-2.dll`, unlocking genuine DXGI 1.6
/// `IDXGISwapChain3::SetColorSpace1(RGB_FULL_G2084_NONE_P2020)` HDR10 passthrough!
const WIN_APP_MANIFEST_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="2.0.0.0" processorArchitecture="*" name="JoJiu.JojiuViewer" type="win32"/>
  <description>Jojiu Viewer</description>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
      <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    if target_os == "windows" && target_env == "gnu" {
        if let (Ok(sys_root), Ok(out_dir)) = (env::var("SystemRoot"), env::var("OUT_DIR")) {
            let src = PathBuf::from(&sys_root).join("System32").join("shlwapi.dll");
            let dst = PathBuf::from(&out_dir).join("shlwapi.dll");
            if src.exists() {
                let _ = fs::copy(&src, &dst);
                println!("cargo:rustc-link-search=native={}", out_dir);
            }
        }
    }

    if target_os == "windows" {
        if let (Ok(manifest_dir), Ok(out_dir)) = (env::var("CARGO_MANIFEST_DIR"), env::var("OUT_DIR")) {
            let ico_path = Path::new(&manifest_dir)
                .parent()
                .unwrap_or_else(|| Path::new(&manifest_dir))
                .join("ico")
                .join("jojiuViewer.ico");
            println!("cargo:rerun-if-changed={}", ico_path.display());
            println!("cargo:rerun-if-changed=build.rs");

            let ico_bytes = if ico_path.exists() {
                fs::read(&ico_path).ok()
            } else {
                None
            };
            let ver_payload = build_vs_version_info();
            let manifest_payload = WIN_APP_MANIFEST_XML.as_bytes();

            if let Some(obj_bytes) = build_win_coff_rsrc(
                ico_bytes.as_deref(),
                &ver_payload,
                manifest_payload,
                &target_arch,
            ) {
                let obj_path = PathBuf::from(&out_dir).join("jojiu_win_resources.o");
                if fs::write(&obj_path, &obj_bytes).is_ok() {
                    println!("cargo:rustc-link-arg={}", obj_path.display());
                }
            } else {
                println!("cargo:warning=Failed to construct Windows PE resource object");
            }
        }
    }
}

struct IcoEntry<'a> {
    width: u8,
    height: u8,
    color_count: u8,
    reserved: u8,
    planes: u16,
    bit_count: u16,
    data: &'a [u8],
}

fn parse_ico<'a>(ico: &'a [u8]) -> Option<(Vec<IcoEntry<'a>>, Vec<u8>)> {
    if ico.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if reserved != 0 || ico_type != 1 || count == 0 || ico.len() < 6 + count * 16 {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let base = 6 + i * 16;
        let width = ico[base];
        let height = ico[base + 1];
        let color_count = ico[base + 2];
        let resv = ico[base + 3];
        let mut planes = u16::from_le_bytes([ico[base + 4], ico[base + 5]]);
        let mut bit_count = u16::from_le_bytes([ico[base + 6], ico[base + 7]]);
        let size = u32::from_le_bytes([ico[base + 8], ico[base + 9], ico[base + 10], ico[base + 11]]) as usize;
        let offset = u32::from_le_bytes([ico[base + 12], ico[base + 13], ico[base + 14], ico[base + 15]]) as usize;
        if offset.checked_add(size)? > ico.len() || size == 0 {
            return None;
        }
        if planes == 0 {
            planes = 1;
        }
        if bit_count == 0 {
            bit_count = 32;
        }
        entries.push(IcoEntry {
            width,
            height,
            color_count,
            reserved: resv,
            planes,
            bit_count,
            data: &ico[offset..offset + size],
        });
    }

    let mut grp_payload = Vec::with_capacity(6 + count * 14);
    grp_payload.extend_from_slice(&0u16.to_le_bytes());
    grp_payload.extend_from_slice(&1u16.to_le_bytes());
    grp_payload.extend_from_slice(&(count as u16).to_le_bytes());
    for (idx, e) in entries.iter().enumerate() {
        grp_payload.push(e.width);
        grp_payload.push(e.height);
        grp_payload.push(e.color_count);
        grp_payload.push(e.reserved);
        grp_payload.extend_from_slice(&e.planes.to_le_bytes());
        grp_payload.extend_from_slice(&e.bit_count.to_le_bytes());
        grp_payload.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
        grp_payload.extend_from_slice(&((idx + 1) as u16).to_le_bytes());
    }
    Some((entries, grp_payload))
}

fn push_utf16_nul(buf: &mut Vec<u8>, s: &str) -> u16 {
    let mut words = 0u16;
    for u in s.encode_utf16() {
        buf.extend_from_slice(&u.to_le_bytes());
        words += 1;
    }
    buf.extend_from_slice(&0u16.to_le_bytes());
    words + 1
}

fn pad4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn build_version_string(key: &str, value: &str) -> Vec<u8> {
    let mut b = Vec::with_capacity(64);
    b.extend_from_slice(&0u16.to_le_bytes()); // wLength placeholder
    b.extend_from_slice(&0u16.to_le_bytes()); // wValueLength placeholder (in UTF-16 words)
    b.extend_from_slice(&1u16.to_le_bytes()); // wType = 1 (text)
    push_utf16_nul(&mut b, key);
    pad4(&mut b);
    let val_words = push_utf16_nul(&mut b, value);
    let len = b.len() as u16;
    b[0..2].copy_from_slice(&len.to_le_bytes());
    b[2..4].copy_from_slice(&val_words.to_le_bytes());
    b
}

/// Build standard Win32 UTF-16LE `VS_VERSIONINFO` (`RT_VERSION`) payload with complete
/// English Windows Explorer file details (FileDescription, FileVersion, ProductName,
/// ProductVersion, CompanyName, LegalCopyright, OriginalFilename, InternalName, Language).
fn build_vs_version_info() -> Vec<u8> {
    let ver_4 = format!(
        "{}.{}.{}.{}",
        APP_VERSION_MAJOR, APP_VERSION_MINOR, APP_VERSION_PATCH, APP_VERSION_BUILD
    );
    let ver_3 = format!("{}.{}.{}", APP_VERSION_MAJOR, APP_VERSION_MINOR, APP_VERSION_PATCH);

    // 1. StringTable ("040904b0" = English US, Unicode)
    let pairs: [(&str, &str); 8] = [
        ("CompanyName", "JoJiu"),
        ("FileDescription", "Jojiu Viewer - 玖九查看器"),
        ("FileVersion", &ver_4),
        ("InternalName", "jojiu_ui"),
        ("LegalCopyright", "Copyright © 2026 JoJiu (GPL-3.0-or-later)"),
        ("OriginalFilename", "Jojiu-Viewer-V2.0.0.exe"),
        ("ProductName", "Jojiu Viewer"),
        ("ProductVersion", &ver_3),
    ];

    let mut str_table = Vec::with_capacity(512);
    str_table.extend_from_slice(&0u16.to_le_bytes());
    str_table.extend_from_slice(&0u16.to_le_bytes());
    str_table.extend_from_slice(&1u16.to_le_bytes());
    push_utf16_nul(&mut str_table, "040904b0");
    pad4(&mut str_table);
    for (idx, (k, v)) in pairs.iter().enumerate() {
        let entry = build_version_string(k, v);
        str_table.extend_from_slice(&entry);
        if idx + 1 < pairs.len() {
            pad4(&mut str_table);
        }
    }
    let st_len = str_table.len() as u16;
    str_table[0..2].copy_from_slice(&st_len.to_le_bytes());

    // 2. StringFileInfo
    let mut sfi = Vec::with_capacity(str_table.len() + 40);
    sfi.extend_from_slice(&0u16.to_le_bytes());
    sfi.extend_from_slice(&0u16.to_le_bytes());
    sfi.extend_from_slice(&1u16.to_le_bytes());
    push_utf16_nul(&mut sfi, "StringFileInfo");
    pad4(&mut sfi);
    sfi.extend_from_slice(&str_table);
    let sfi_len = sfi.len() as u16;
    sfi[0..2].copy_from_slice(&sfi_len.to_le_bytes());

    // 3. Var ("Translation" = 0x0409 en-US, 0x04B0 Unicode)
    let mut var_blk = Vec::with_capacity(48);
    var_blk.extend_from_slice(&0u16.to_le_bytes());
    var_blk.extend_from_slice(&4u16.to_le_bytes()); // wValueLength = 4 bytes
    var_blk.extend_from_slice(&0u16.to_le_bytes()); // wType = 0 (binary)
    push_utf16_nul(&mut var_blk, "Translation");
    pad4(&mut var_blk);
    var_blk.extend_from_slice(&0x0409u16.to_le_bytes()); // LangID: English (United States)
    var_blk.extend_from_slice(&0x04B0u16.to_le_bytes()); // CodePage: Unicode UTF-16
    let var_len = var_blk.len() as u16;
    var_blk[0..2].copy_from_slice(&var_len.to_le_bytes());

    // 4. VarFileInfo
    let mut vfi = Vec::with_capacity(var_blk.len() + 36);
    vfi.extend_from_slice(&0u16.to_le_bytes());
    vfi.extend_from_slice(&0u16.to_le_bytes());
    vfi.extend_from_slice(&1u16.to_le_bytes());
    push_utf16_nul(&mut vfi, "VarFileInfo");
    pad4(&mut vfi);
    vfi.extend_from_slice(&var_blk);
    let vfi_len = vfi.len() as u16;
    vfi[0..2].copy_from_slice(&vfi_len.to_le_bytes());

    // 5. Root VS_VERSIONINFO + VS_FIXEDFILEINFO (52 bytes)
    let ver_ms: u32 = ((APP_VERSION_MAJOR as u32) << 16) | (APP_VERSION_MINOR as u32);
    let ver_ls: u32 = ((APP_VERSION_PATCH as u32) << 16) | (APP_VERSION_BUILD as u32);

    let mut root = Vec::with_capacity(sfi.len() + vfi.len() + 128);
    root.extend_from_slice(&0u16.to_le_bytes()); // wLength
    root.extend_from_slice(&52u16.to_le_bytes()); // wValueLength = sizeof(VS_FIXEDFILEINFO)
    root.extend_from_slice(&0u16.to_le_bytes()); // wType = 0 (binary)
    push_utf16_nul(&mut root, "VS_VERSION_INFO");
    pad4(&mut root);
    // VS_FIXEDFILEINFO (13 x u32 = 52 bytes)
    root.extend_from_slice(&0xFEEF_04BDu32.to_le_bytes()); // dwSignature
    root.extend_from_slice(&0x0001_0000u32.to_le_bytes()); // dwStrucVersion
    root.extend_from_slice(&ver_ms.to_le_bytes()); // dwFileVersionMS
    root.extend_from_slice(&ver_ls.to_le_bytes()); // dwFileVersionLS
    root.extend_from_slice(&ver_ms.to_le_bytes()); // dwProductVersionMS
    root.extend_from_slice(&ver_ls.to_le_bytes()); // dwProductVersionLS
    root.extend_from_slice(&0x0000_003Fu32.to_le_bytes()); // dwFileFlagsMask
    root.extend_from_slice(&0u32.to_le_bytes()); // dwFileFlags
    root.extend_from_slice(&0x0004_0004u32.to_le_bytes()); // dwFileOS = VOS_NT_WINDOWS32
    root.extend_from_slice(&0x0000_0001u32.to_le_bytes()); // dwFileType = VFT_APP
    root.extend_from_slice(&0u32.to_le_bytes()); // dwFileSubtype
    root.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateMS
    root.extend_from_slice(&0u32.to_le_bytes()); // dwFileDateLS
    pad4(&mut root);
    root.extend_from_slice(&sfi);
    pad4(&mut root);
    root.extend_from_slice(&vfi);

    let root_len = root.len() as u16;
    root[0..2].copy_from_slice(&root_len.to_le_bytes());
    root
}

/// Build a complete PE/COFF `.rsrc` object embedding:
/// - Type 3  (`RT_ICON`, IDs 1..=N) [if `.ico` present]
/// - Type 14 (`RT_GROUP_ICON`, ID 1) [if `.ico` present]
/// - Type 16 (`RT_VERSION`, ID 1) — Full English Windows Explorer details
/// - Type 24 (`RT_MANIFEST`, ID 1) — Windows 10/11 compatibility + PerMonitorV2 DPI awareness
/// Requires zero external resource compilers (`windres`/`rc.exe`).
fn build_win_coff_rsrc(
    ico: Option<&[u8]>,
    ver_payload: &[u8],
    manifest_payload: &[u8],
    target_arch: &str,
) -> Option<Vec<u8>> {
    let parsed_ico = ico.and_then(parse_ico);

    // Build list of resource groups in strictly ascending numeric Type ID order:
    // Each group: (type_id, Vec<(res_id, payload_slice)>)
    let mut groups: Vec<(u32, Vec<(u32, &[u8])>)> = Vec::with_capacity(4);
    if let Some((ref entries, ref grp_payload)) = parsed_ico {
        let icon_items: Vec<(u32, &[u8])> = entries
            .iter()
            .enumerate()
            .map(|(i, e)| ((i + 1) as u32, e.data))
            .collect();
        groups.push((3, icon_items)); // RT_ICON
        groups.push((14, vec![(1, grp_payload.as_slice())])); // RT_GROUP_ICON
    }
    groups.push((16, vec![(1, ver_payload)])); // RT_VERSION
    groups.push((24, vec![(1, manifest_payload)])); // RT_MANIFEST

    let num_types = groups.len();
    let total_leaves: usize = groups.iter().map(|(_, items)| items.len()).sum();

    // Compute exact section offsets
    let off_root = 0u32;
    let mut cur = off_root + 16 + (num_types as u32) * 8;
    let mut off_name_dirs = Vec::with_capacity(num_types);
    for (_, items) in &groups {
        off_name_dirs.push(cur);
        cur += 16 + (items.len() as u32) * 8;
    }
    let off_lang_base = cur;
    let off_data_entry_base = off_lang_base + (total_leaves as u32) * 24;
    let off_payload_base = off_data_entry_base + (total_leaves as u32) * 16;

    let mut rsrc = Vec::with_capacity(off_payload_base as usize + 16384);

    let push_dir_header = |buf: &mut Vec<u8>, num_id_entries: u16| {
        buf.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
        buf.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
        buf.extend_from_slice(&0u16.to_le_bytes()); // MajorVersion
        buf.extend_from_slice(&0u16.to_le_bytes()); // MinorVersion
        buf.extend_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
        buf.extend_from_slice(&num_id_entries.to_le_bytes());
    };
    let push_dir_entry = |buf: &mut Vec<u8>, id: u32, offset: u32, is_subdir: bool| {
        buf.extend_from_slice(&id.to_le_bytes());
        let val = if is_subdir { offset | 0x8000_0000 } else { offset };
        buf.extend_from_slice(&val.to_le_bytes());
    };

    // 1. Root directory (ascending Type IDs: 3, 14, 16, 24)
    push_dir_header(&mut rsrc, num_types as u16);
    for (g_idx, (type_id, _)) in groups.iter().enumerate() {
        push_dir_entry(&mut rsrc, *type_id, off_name_dirs[g_idx], true);
    }

    // 2. Name directories (one per resource type)
    let mut leaf_cursor = 0u32;
    for (_, items) in &groups {
        push_dir_header(&mut rsrc, items.len() as u16);
        for (res_id, _) in items {
            push_dir_entry(&mut rsrc, *res_id, off_lang_base + leaf_cursor * 24, true);
            leaf_cursor += 1;
        }
    }

    // 3. Language directories (0x0409 English US)
    for i in 0..total_leaves {
        push_dir_header(&mut rsrc, 1);
        push_dir_entry(&mut rsrc, 0x0409, off_data_entry_base + (i as u32) * 16, false);
    }

    // 4. Data entries + relocation table
    let mut reloc_offsets = Vec::with_capacity(total_leaves);
    let mut cur_payload_off = off_payload_base;
    for (_, items) in &groups {
        for (_, data) in items {
            reloc_offsets.push(rsrc.len() as u32);
            rsrc.extend_from_slice(&cur_payload_off.to_le_bytes()); // OffsetToData (ADDR32NB)
            rsrc.extend_from_slice(&(data.len() as u32).to_le_bytes()); // Size
            rsrc.extend_from_slice(&0u32.to_le_bytes()); // CodePage
            rsrc.extend_from_slice(&0u32.to_le_bytes()); // Reserved
            let padded = (data.len() as u32 + 3) & !3;
            cur_payload_off += padded;
        }
    }

    debug_assert_eq!(rsrc.len() as u32, off_payload_base);

    // 5. Payloads (4-byte aligned)
    for (_, items) in &groups {
        for (_, data) in items {
            rsrc.extend_from_slice(data);
            pad4(&mut rsrc);
        }
    }

    // Wrap `.rsrc` into a minimal COFF object file
    let (machine, reloc_type): (u16, u16) = match target_arch {
        "x86_64" => (0x8664, 3),   // IMAGE_FILE_MACHINE_AMD64, IMAGE_REL_AMD64_ADDR32NB
        "aarch64" => (0xAA64, 2),  // IMAGE_FILE_MACHINE_ARM64, IMAGE_REL_ARM64_ADDR32NB
        "x86" => (0x014C, 7),      // IMAGE_FILE_MACHINE_I386, IMAGE_REL_I386_DIR32NB
        _ => (0x8664, 3),
    };

    let raw_data_ptr = 20u32 + 40u32;
    let reloc_ptr = raw_data_ptr + rsrc.len() as u32;
    let sym_ptr = reloc_ptr + (reloc_offsets.len() as u32) * 10;

    let mut obj = Vec::with_capacity(sym_ptr as usize + 18 + 4);
    // IMAGE_FILE_HEADER (20 bytes)
    obj.extend_from_slice(&machine.to_le_bytes());
    obj.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    obj.extend_from_slice(&sym_ptr.to_le_bytes()); // PointerToSymbolTable
    obj.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    obj.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    obj.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // IMAGE_SECTION_HEADER (40 bytes)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    obj.extend_from_slice(&(rsrc.len() as u32).to_le_bytes()); // SizeOfRawData
    obj.extend_from_slice(&raw_data_ptr.to_le_bytes()); // PointerToRawData
    obj.extend_from_slice(&reloc_ptr.to_le_bytes()); // PointerToRelocations
    obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    obj.extend_from_slice(&(reloc_offsets.len() as u16).to_le_bytes()); // NumberOfRelocations
    obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
    obj.extend_from_slice(&0x4000_0040u32.to_le_bytes()); // CNT_INITIALIZED_DATA | MEM_READ

    // Section raw data
    obj.extend_from_slice(&rsrc);

    // Relocations (10 bytes each)
    for off in &reloc_offsets {
        obj.extend_from_slice(&off.to_le_bytes()); // VirtualAddress
        obj.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex = 0 (`.rsrc`)
        obj.extend_from_slice(&reloc_type.to_le_bytes()); // Type = ADDR32NB
    }

    // Symbol table: 1 symbol for `.rsrc` (18 bytes)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // Value
    obj.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber (1-based)
    obj.extend_from_slice(&0u16.to_le_bytes()); // Type
    obj.push(3u8); // IMAGE_SYM_CLASS_STATIC
    obj.push(0u8); // NumberOfAuxSymbols

    // String table (4-byte length = 4, empty)
    obj.extend_from_slice(&4u32.to_le_bytes());

    Some(obj)
}
