//! Zero-copy `memmap2` file mapping and magic-byte + extension format detection.
//!
//! Covers all 9 format categories (239 registered extensions, synchronized with `README.md`):
//! 1. Standard raster & HDR images (JPEG, PNG, APNG, WebP, TIFF/BigTIFF, BMP, GIF, QOI, TGA, ICO, EXR, HDR, PSD/PSB)
//! 2. Camera RAW (all 47 extensions including `.3fr`, `.arw`, `.cr2`, `.cr3`, `.nef`, `.dng`, `.raf`, `.orf`, `.rw2`, `.srw`, `.iiq`, `.braw`, `.r3d`, `.x3f`, etc.)
//! 3. Video containers (covering H.26x, MPEG, VP/AV, SMPTE VC, AVS, ProRes, DNxHD, WMV, DivX, Xvid, FFV1, etc. via `ffmpeg`)
//! 4. Live / Animated Photos (`.gif`, `.apng`, `.mng`, `.webp`, `.avifs`, `.heics`, `.heifs`, `.jxl`, `.flc`, `.anim`, `.gifv`, Motion/Live Photo pairs)
//! 5. Panoramas (`.qtvr`, `.pano`, `.insp`, `.insv`, `.36p`, `.360`, `.p2vr`, `.krpano`)
//! 6. 2D Vector (`.svg`, `.svgz`, `.wmf`, `.emf`, `.odg`, `.vml`, `.mml`, `.tvg`, `.lottie`, `.cgm`, `.gle`, `.plt`, `.hpgl`, `.hvif`, `.ai`, `.cdr`, `.xps`, `.xar`, `.afdesign`, `.qcc`, `.gbr`, `.ger`)
//! 7. Graphic Design / Layered Docs (`.psd`, `.psb`, `.indd`, `.idml`, `.eps`, `.pdf`, `.ps`, `.xd`, `.xcf`, `.kra`, `.pdn`, `.ora`, `.sai`, `.clip`, `.cpt`, `.cd5`, `.mdp`, `.pld`, `.ufo`, `.upf`, `.afphoto`, `.sketch`, `.fig`, `.psp`, `.djvu`, `.pict`)
//! 8. 3D Vector & CAD (`.amf`, `.asy`, `.blend`, `.dae`, `.gltf`, `.glb`, `.obj`, `.ogex`, `.ply`, `.pov`, `.prc`, `.stl`, `.u3d`, `.wrl`, `.x3d`, `.xgl`, `.xvl`, `.hsf`, `.3df`, `.3ds`, `.dgn`, `.dwf`, `.dwg`, `.dxf`, `.edrw`, `.eprt`, `.easm`, `.igs`, `.iges`, `.jt`, `.step`, `.stp`, `.3dm`, `.3dxml`, `.flt`, `.ma`, `.mb`, `.skp`, `.xaml`)
//! 9. Astronomy & Science (`.fits`, `.fit`, `.fts`, `.xisf`, `.vic`, `.asdf`, `.h5`, `.hdf`, `.nc`)

use jojiu_core::{CodecResult, MediaFormat};
use memmap2::Mmap;
use std::fs::File;
use std::path::Path;

pub enum MappedMedia {
    Mmap { map: Mmap, len: usize },
    Heap(Vec<u8>),
}

impl Drop for MappedMedia {
    fn drop(&mut self) {
        if let Self::Mmap { len, .. } = self {
            jojiu_core::global_memory_budget().sub_mmap_bytes(*len);
        }
    }
}

impl MappedMedia {
    pub fn open<P: AsRef<Path>>(path: P) -> CodecResult<Self> {
        let p = path.as_ref();
        let file = File::open(p)?;
        let len = file.metadata()?.len();
        if len == 0 {
            return Ok(Self::Heap(Vec::new()));
        }
        // Small files (<64 KB) read directly to avoid OS mmap page-table overhead
        if len < 65536 {
            return Ok(Self::Heap(std::fs::read(p)?));
        }
        // O6: Track active mmap bytes in unified ledger and cap heap fallback to 32 MB.
        match unsafe { Mmap::map(&file) } {
            Ok(m) => {
                let mapped_len = m.len();
                jojiu_core::global_memory_budget().add_mmap_bytes(mapped_len);
                Ok(Self::Mmap {
                    map: m,
                    len: mapped_len,
                })
            }
            Err(_) if len <= 32 * 1024 * 1024 => Ok(Self::Heap(std::fs::read(p)?)),
            Err(e) => Err(jojiu_core::CodecError::DecodeFailed(format!(
                "大文件 ({:.1} MB) 内存映射失败，已中止整文件堆读入以防止内存峰值溢出: {e}",
                len as f64 / (1024.0 * 1024.0)
            ))),
        }
    }

    /// Read ONLY the first `max_bytes` of a file into a compact heap buffer without creating
    /// a full-file OS memory mapping. Prevents Windows Virtual Memory Manager from read-ahead
    /// faulting 45–75 MB RAW files into RAM/NVMe bandwidth when only the header/embedded JPEG is needed!
    pub fn open_header<P: AsRef<Path>>(path: P, max_bytes: usize) -> CodecResult<Self> {
        use std::io::Read;
        let mut file = File::open(path.as_ref())?;
        let len = file.metadata()?.len() as usize;
        let to_read = len.min(max_bytes);
        if to_read == 0 {
            return Ok(Self::Heap(Vec::new()));
        }
        let mut buf = vec![0u8; to_read];
        let mut total = 0;
        while total < to_read {
            match file.read(&mut buf[total..]) {
                Ok(0) => break,
                Ok(n) => total += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
        buf.truncate(total);
        Ok(Self::Heap(buf))
    }

    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Mmap { map, .. } => map.as_ref(),
            Self::Heap(v) => v.as_slice(),
        }
    }
}

pub fn detect_format(path: &Path, data: &[u8]) -> MediaFormat {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    // Fast magic-byte checks first (safe against misnamed files)
    if data.len() >= 12 {
        if &data[0..3] == b"\xFF\xD8\xFF" {
            // Preserve Panorama / RAW / Motion Photo tagging when magic is JPEG
            return match ext.as_str() {
                "insp" => MediaFormat::Panorama,
                _ => MediaFormat::Jpeg,
            };
        }
        if &data[0..8] == b"\x89PNG\r\n\x1A\n" {
            return if ext == "apng" {
                MediaFormat::Apng
            } else {
                MediaFormat::Png
            };
        }
        if &data[0..8] == b"\x8AMNG\r\n\x1A\n" {
            return MediaFormat::LiveAnim;
        }
        if &data[0..4] == b"FORM" && &data[8..12] == b"ANIM" {
            return MediaFormat::LiveAnim;
        }
        if crate::retro_anim_dec::is_flic_bytes(data) {
            return MediaFormat::LiveAnim;
        }
        if crate::retro_anim_dec::is_qtvr_mov_bytes(data) {
            return MediaFormat::Panorama;
        }
        if &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
            return MediaFormat::WebP;
        }
        if &data[0..4] == b"RIFF" && &data[8..11] == b"CDR" {
            return MediaFormat::Vector2d;
        }
        if &data[0..4] == b"\xC5\xD0\xD3\xC6" {
            return MediaFormat::DesignArchive;
        }
        if &data[0..4] == b"8BPS" {
            return if ext == "psb" {
                MediaFormat::DesignArchive
            } else {
                MediaFormat::Psd
            };
        }
        if &data[0..4] == b"%PDF" {
            return if ext == "ai" {
                MediaFormat::Vector2d
            } else {
                MediaFormat::Pdf
            };
        }
        if &data[0..4] == b"\x76\x2F\x31\x01" {
            return MediaFormat::Exr;
        }
        if &data[0..4] == b"icns" {
            return MediaFormat::Ico;
        }
        if &data[0..4] == b"qoif" {
            return MediaFormat::Qoi;
        }
        if &data[0..6] == b"GIF87a" || &data[0..6] == b"GIF89a" {
            return MediaFormat::Gif;
        }
        if &data[0..2] == b"BM" {
            return MediaFormat::Bmp;
        }
        if &data[0..9] == b"SIMPLE  =" {
            return MediaFormat::Fits;
        }
        if &data[0..8] == b"XISF0100" {
            return MediaFormat::AstroScience;
        }
        if &data[0..9] == b"gimp xcf " {
            return MediaFormat::DesignArchive;
        }
        if &data[0..4] == b"glTF" {
            return MediaFormat::Cad3d;
        }
        if data.len() >= 7 && &data[0..7] == b"BLENDER" {
            return MediaFormat::Cad3d;
        }
        if data.len() >= 10 && &data[0..10] == b"%!PS-Adobe" {
            return MediaFormat::DesignArchive;
        }
        if &data[0..8] == b"\x89HDF\r\n\x1A\n" {
            return MediaFormat::AstroScience;
        }
        if &data[0..3] == b"CDF" {
            return MediaFormat::AstroScience;
        }
        // JPEG XL codestream or ISO BMFF container
        if &data[0..2] == b"\xFF\x0A" || &data[0..12] == b"\x00\x00\x00\x0CJXL \r\n\x87\n" {
            return MediaFormat::LiveAnim;
        }
        if &data[4..8] == b"ftyp" {
            let brand = &data[8..12];
            if matches!(brand, b"crx ") {
                return MediaFormat::Raw;
            }
            if matches!(brand, b"avis" | b"heis" | b"hevs" | b"msf1") {
                return MediaFormat::LiveAnim;
            }
            if matches!(brand, b"heic" | b"heix" | b"mif1" | b"avif") {
                if matches!(ext.as_str(), "avifs" | "heics" | "heifs") {
                    return MediaFormat::LiveAnim;
                }
                return MediaFormat::HeifAvif;
            }
            if matches!(ext.as_str(), "insv" | "360" | "36p" | "qtvr") {
                return MediaFormat::Panorama;
            }
            return MediaFormat::Video;
        }
    }

    match ext.as_str() {
        // === 1. Standard raster & HDR ===
        "jpg" | "jpeg" | "jfif" | "jpe" => MediaFormat::Jpeg,
        "png" => MediaFormat::Png,
        "apng" => MediaFormat::Apng,
        "webp" => MediaFormat::WebP,
        "tif" | "tiff" => {
            if is_tiff_camera_raw(data) {
                MediaFormat::Raw
            } else {
                MediaFormat::Tiff
            }
        }
        "bmp" | "dib" => MediaFormat::Bmp,
        "gif" => MediaFormat::Gif,
        "qoi" => MediaFormat::Qoi,
        "tga" | "pbm" | "pgm" | "ppm" | "pnm" | "jp2" | "pcx" | "sgi" => MediaFormat::Tga,
        "ico" | "cur" | "icns" => MediaFormat::Ico,
        "hdr" | "rgbe" | "pfm" => MediaFormat::Hdr,
        "exr" => MediaFormat::Exr,
        "psd" => MediaFormat::Psd,
        "heic" | "heif" | "avif" => MediaFormat::HeifAvif,

        // === 2. Camera RAW (all 47 spreadsheet entries, excluding .tif handled above and generic .data) ===
        "3fr" | "ari" | "arw" | "arq" | "bay" | "braw" | "cap" | "cri" | "crw" | "cr2" | "cr3"
        | "dcs" | "dcr" | "drf" | "k25" | "kdc" | "nef" | "nrw" | "erf" | "mef" | "mos" | "mrw"
        | "mdc" | "orf" | "pef" | "ptx" | "raf" | "rw2" | "raw" | "rwl" | "srw" | "x3f" | "r3d"
        | "gpr" | "iiq" | "eip" | "fff" | "dng" | "jxs" | "tco" | "pxn" | "rwz" | "srf" | "sr2"
        | "obm" => MediaFormat::Raw,

        // === 3. Video containers (covering all 66 spreadsheet codec standards via ffmpeg) ===
        "mp4" | "mkv" | "mov" | "webm" | "avi" | "m4v" | "wmv" | "flv" | "f4v" | "ts" | "mts"
        | "m2ts" | "mpg" | "mpeg" | "mpe" | "vob" | "ogv" | "rm" | "rmvb" | "divx" | "xvid"
        | "3gp" | "3g2" | "asf" | "mxf" | "bik" | "smk" | "dv" | "y4m" | "mpv" | "mj2" | "mjpg"
        | "h264" | "h265" | "hevc" | "vvc" | "h266" | "av1" | "vp8" | "vp9" | "avs" | "avs2"
        | "avs3" | "dnxhd" | "dnxhr" | "prores" => MediaFormat::Video,

        // === 4. Live / Animated Photos ===
        "mng" | "avifs" | "heics" | "heifs" | "jxl" | "flc" | "fli" | "anim" | "gifv" => {
            MediaFormat::LiveAnim
        }

        // === 5. Panoramas ===
        "qtvr" | "pano" | "insp" | "insv" | "36p" | "360" | "p2vr" | "krpano" => {
            MediaFormat::Panorama
        }
        "xml" if !data.is_empty() && crate::retro_anim_dec::is_pano_xml_project(path, data) => {
            MediaFormat::Panorama
        }

        // === 6. 2D Vector ===
        "svg" | "svgz" => MediaFormat::Svg,
        "wmf" | "emf" => MediaFormat::WmfEmf,
        "odg" | "vml" | "mml" | "tvg" | "lottie" | "cgm" | "gle" | "plt" | "hpgl" | "hvif"
        | "ai" | "cdr" | "xps" | "xar" | "afdesign" | "qcc" | "gbr" | "ger" => {
            MediaFormat::Vector2d
        }

        // === 7. Graphic Design & Layered Documents ===
        "pdf" => MediaFormat::Pdf,
        "pptx" | "cbz" | "cbr" | "md" | "markdown" => MediaFormat::DesignArchive,
        "psb" | "indd" | "idml" | "eps" | "ps" | "xd" | "xcf" | "kra" | "pdn" | "ora" | "sai"
        | "clip" | "cpt" | "cd5" | "mdp" | "pld" | "ufo" | "upf" | "afphoto" | "sketch" | "fig"
        | "psp" | "djvu" | "pict" | "pct" => MediaFormat::DesignArchive,

        // === 8. 3D Vector & CAD ===
        "3mf" | "amf" | "asy" | "blend" | "dae" | "fbx" | "gltf" | "glb" | "obj" | "ogex"
        | "ply" | "pov" | "prc" | "stl" | "u3d" | "wrl" | "x3d" | "xgl" | "xvl" | "hsf"
        | "3df" | "3ds" | "dgn" | "dwf" | "dwg" | "dxf" | "edrw" | "eprt" | "easm" | "igs"
        | "iges" | "jt" | "step" | "stp" | "3dm" | "3dxml" | "flt" | "ma" | "mb" | "skp"
        | "xaml" => MediaFormat::Cad3d,

        // === 9. Astronomy & Science ===
        "fits" | "fit" | "fts" => MediaFormat::Fits,
        "xisf" | "vic" | "asdf" | "h5" | "hdf" | "nc" => MediaFormat::AstroScience,

        _ => MediaFormat::Unknown,
    }
}

pub fn is_supported_extension(path: &Path) -> bool {
    if detect_format(path, &[]) != MediaFormat::Unknown {
        return true;
    }
    // Support krpano / Autopano `.xml` tour manifests without polluting normal folders with arbitrary XMLs
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xml"))
    {
        if let Ok(mut f) = File::open(path) {
            use std::io::Read;
            let mut head = [0u8; 512];
            if let Ok(n) = f.read(&mut head) {
                return crate::retro_anim_dec::is_pano_xml_project(path, &head[..n]);
            }
        }
    }
    false
}

/// Detect whether a `.tif`/`.tiff` container is actually a TIFF-wrapped Camera RAW
/// (e.g., Canon EOS-1D/1Ds/D2000/DCS1, Kodak DCS460/DCS560, DNG/CFA-tagged TIFFs)
/// rather than a normal raster/Photoshop TIFF.
///
/// Strictly avoids false positives on normal camera TIFFs (e.g. Nikon D800 TIFFs) and
/// giant gigapixel Photoshop TIFFs by checking CFA/DNG tags or thumbnail-IFD0 + camera-Make/SubIFD signatures.
pub fn is_tiff_camera_raw(data: &[u8]) -> bool {
    if data.len() < 16 {
        return false;
    }
    let le = match &data[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return false,
    };
    let r_u16 = |off: usize| -> Option<u16> {
        let s = data.get(off..off + 2)?;
        Some(if le {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            u16::from_be_bytes([s[0], s[1]])
        })
    };
    let r_u32 = |off: usize| -> Option<u32> {
        let s = data.get(off..off + 4)?;
        Some(if le {
            u32::from_le_bytes([s[0], s[1], s[2], s[3]])
        } else {
            u32::from_be_bytes([s[0], s[1], s[2], s[3]])
        })
    };
    if r_u16(2) != Some(42) {
        return false;
    }
    let Some(ifd0) = r_u32(4).map(|v| v as usize) else {
        return false;
    };
    let Some(count) = r_u16(ifd0).map(|v| (v as usize).min(256)) else {
        return false;
    };

    let mut width = 0u32;
    let mut height = 0u32;
    let mut subfile = 0u32;
    let mut has_subifds = false;
    let mut subifd_offsets = Vec::new();
    let mut make_is_camera = false;

    for i in 0..count {
        let e = ifd0 + 2 + i * 12;
        if e + 12 > data.len() {
            break;
        }
        let tag = r_u16(e).unwrap_or(0);
        let typ = r_u16(e + 2).unwrap_or(0);
        let cnt = r_u32(e + 4).unwrap_or(0) as usize;
        let val_u32 = r_u32(e + 8).unwrap_or(0);
        let val_u16 = r_u16(e + 8).unwrap_or(0) as u32;
        let scalar = if typ == 3 && cnt == 1 { val_u16 } else { val_u32 };

        match tag {
            // DNGVersion (50706), CFARepeatPatternDim (33421), CFAPattern (33422)
            50706 | 33421 | 33422 => return true,
            // PhotometricInterpretation: 32803 = CFA, 34892 = LinearRaw
            262 if matches!(scalar, 32803 | 34892) => return true,
            254 => subfile = scalar,
            256 => width = scalar,
            257 => height = scalar,
            271 if typ == 2 && cnt > 0 => {
                let slice = if cnt <= 4 {
                    data.get(e + 8..e + 8 + cnt)
                } else {
                    let off = val_u32 as usize;
                    data.get(off..off.saturating_add(cnt.min(64)))
                };
                if let Some(s) = slice {
                    let low = String::from_utf8_lossy(s).to_ascii_lowercase();
                    if low.contains("canon")
                        || low.contains("kodak")
                        || low.contains("leaf")
                        || low.contains("hasselblad")
                        || low.contains("phase one")
                        || low.contains("leica")
                        || low.contains("pentax")
                        || low.contains("olympus")
                        || low.contains("fujifilm")
                    {
                        make_is_camera = true;
                    }
                }
            }
            330 => {
                has_subifds = true;
                if cnt == 1 {
                    subifd_offsets.push(val_u32 as usize);
                } else {
                    let base = val_u32 as usize;
                    for j in 0..cnt.min(4) {
                        if let Some(off) = r_u32(base + j * 4) {
                            subifd_offsets.push(off as usize);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // Check immediate SubIFDs for CFA / LinearRaw / Kodak-Canon single-channel sensor strips
    for sub_off in subifd_offsets {
        if let Some(scount) = r_u16(sub_off).map(|v| (v as usize).min(128)) {
            for i in 0..scount {
                let e = sub_off + 2 + i * 12;
                if e + 12 > data.len() {
                    break;
                }
                let tag = r_u16(e).unwrap_or(0);
                let typ = r_u16(e + 2).unwrap_or(0);
                let cnt = r_u32(e + 4).unwrap_or(0) as usize;
                let scalar = if typ == 3 && cnt == 1 {
                    r_u16(e + 8).unwrap_or(0) as u32
                } else {
                    r_u32(e + 8).unwrap_or(0)
                };
                if matches!(tag, 50706 | 33421 | 33422)
                    || (tag == 262 && matches!(scalar, 32803 | 34892))
                {
                    return true;
                }
            }
        }
    }

    // Classic Canon 1D/1Ds/D2000/DCS1 & Kodak DCS460/DCS560 TIFF-RAWs store a tiny IFD0 thumbnail
    // (104x156..288x192) inside a multi-megabyte file alongside hidden RAW IFDs/SubIFDs.
    if width > 0 && height > 0 && width <= 512 && height <= 512 && data.len() >= 512 * 1024 {
        if (subfile == 1 && has_subifds) || make_is_camera {
            return true;
        }
    }

    false
}

/// Human-readable uppercase extension label for honest status / error messages.
pub fn extension_label(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "未知格式".into())
}
