//! Independent MIT-licensed Adobe DNG Camera Profile (`.dcp`) Parser (P1-3).
//!
//! Parses standard TIFF/DNG IFD tags defined in the public Adobe DNG Specification:
//! - `50708` UniqueCameraModel
//! - `50721 / 50722` ColorMatrix1 / ColorMatrix2 (XYZ D50 -> Camera)
//! - `50778 / 50779` CalibrationIlluminant1 / CalibrationIlluminant2
//! - `50964 / 50965` ForwardMatrix1 / ForwardMatrix2 (WB-adapted Camera -> XYZ D50)
//! - `50937` ProfileHueSatMapDims (`[hue_divs, sat_divs, val_divs]`)
//! - `50938 / 50939` ProfileHueSatMapData1 / ProfileHueSatMapData2

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone)]
pub struct DcpProfile {
    pub unique_camera_model: String,
    pub illuminant1: u16,
    pub illuminant2: u16,
    pub color_matrix1: Option<[f32; 9]>,
    pub color_matrix2: Option<[f32; 9]>,
    pub forward_matrix1: Option<[f32; 9]>,
    pub forward_matrix2: Option<[f32; 9]>,
    pub hue_sat_dims: Option<[u32; 3]>,
    pub has_hue_sat_data: bool,
}

/// Standard EXIF/DNG LightSource tag -> correlated color temperature in Kelvin.
pub fn illuminant_to_kelvin(code: u16) -> f32 {
    match code {
        17 => 2856.0, // Standard Light A (Tungsten)
        18 => 4874.0, // Standard Light B
        19 => 6774.0, // Standard Light C
        20 => 5503.0, // D55
        21 => 6504.0, // D65
        22 => 7504.0, // D75
        23 => 5003.0, // D50
        1 => 5500.0,  // Daylight
        2 => 4200.0,  // Fluorescent
        3 => 2850.0,  // Tungsten
        4 => 5500.0,  // Flash
        9 => 5500.0,  // Fine weather
        10 => 6500.0, // Cloudy weather
        11 => 7500.0, // Shade
        _ => 6504.0,
    }
}

fn read_u16(data: &[u8], off: usize, le: bool) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(if le {
        u16::from_le_bytes([b[0], b[1]])
    } else {
        u16::from_be_bytes([b[0], b[1]])
    })
}

fn read_u32(data: &[u8], off: usize, le: bool) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(if le {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
    })
}

fn read_i32(data: &[u8], off: usize, le: bool) -> Option<i32> {
    let b = data.get(off..off + 4)?;
    Some(if le {
        i32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        i32::from_be_bytes([b[0], b[1], b[2], b[3]])
    })
}

fn read_srational_matrix9(data: &[u8], off: usize, count: usize, le: bool) -> Option<[f32; 9]> {
    if count < 9 {
        return None;
    }
    let mut m = [0.0f32; 9];
    for i in 0..9 {
        let num = read_i32(data, off + i * 8, le)? as f32;
        let den = read_i32(data, off + i * 8 + 4, le)? as f32;
        if den.abs() < 1e-12 {
            return None;
        }
        m[i] = num / den;
    }
    Some(m)
}

/// Parse an Adobe DCP binary buffer according to the public DNG Camera Profile TIFF IFD spec.
pub fn parse_dcp(data: &[u8]) -> Option<DcpProfile> {
    if data.len() < 16 {
        return None;
    }
    let le = match &data[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let magic = read_u16(data, 2, le)?;
    // DNG Camera Profile magic is 0x4352 ("CR"); standard TIFF is 42.
    if magic != 0x4352 && magic != 42 {
        return None;
    }
    let ifd_off = read_u32(data, 4, le)? as usize;
    let num_entries = read_u16(data, ifd_off, le)? as usize;

    let mut prof = DcpProfile {
        unique_camera_model: String::new(),
        illuminant1: 21, // D65 default
        illuminant2: 21,
        color_matrix1: None,
        color_matrix2: None,
        forward_matrix1: None,
        forward_matrix2: None,
        hue_sat_dims: None,
        has_hue_sat_data: false,
    };

    for i in 0..num_entries {
        let eoff = ifd_off + 2 + i * 12;
        if eoff + 12 > data.len() {
            break;
        }
        let tag = read_u16(data, eoff, le)?;
        let typ = read_u16(data, eoff + 2, le)?;
        let count = read_u32(data, eoff + 4, le)? as usize;
        let val_or_off = read_u32(data, eoff + 8, le)? as usize;

        match tag {
            50708 if typ == 2 && count > 0 => {
                // UniqueCameraModel (ASCII)
                let slice = if count <= 4 {
                    data.get(eoff + 8..eoff + 8 + count)
                } else {
                    data.get(val_or_off..val_or_off + count)
                };
                if let Some(s) = slice {
                    let trimmed = s.split(|&b| b == 0).next().unwrap_or(s);
                    prof.unique_camera_model = String::from_utf8_lossy(trimmed).trim().to_string();
                }
            }
            50778 if typ == 3 => {
                prof.illuminant1 = read_u16(data, eoff + 8, le).unwrap_or(21);
            }
            50779 if typ == 3 => {
                prof.illuminant2 = read_u16(data, eoff + 8, le).unwrap_or(21);
            }
            50721 if typ == 10 => {
                prof.color_matrix1 = read_srational_matrix9(data, val_or_off, count, le);
            }
            50722 if typ == 10 => {
                prof.color_matrix2 = read_srational_matrix9(data, val_or_off, count, le);
            }
            50964 if typ == 10 => {
                prof.forward_matrix1 = read_srational_matrix9(data, val_or_off, count, le);
            }
            50965 if typ == 10 => {
                prof.forward_matrix2 = read_srational_matrix9(data, val_or_off, count, le);
            }
            50937 if typ == 4 && count >= 3 => {
                if let (Some(h), Some(s), Some(v)) = (
                    read_u32(data, val_or_off, le),
                    read_u32(data, val_or_off + 4, le),
                    read_u32(data, val_or_off + 8, le),
                ) {
                    prof.hue_sat_dims = Some([h, s, v]);
                }
            }
            50938 | 50939 if typ == 11 && count > 0 => {
                prof.has_hue_sat_data = true;
            }
            _ => {}
        }
    }

    if prof.color_matrix1.is_none() && prof.forward_matrix1.is_none() {
        return None;
    }
    Some(prof)
}

fn invert_3x3(m: [f32; 9]) -> Option<[f32; 9]> {
    let [a, b, c, d, e, f, g, h, i] = m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if !det.is_finite() || det.abs() < 1e-8 {
        return None;
    }
    let inv = 1.0 / det;
    Some([
        (e * i - f * h) * inv,
        (c * h - b * i) * inv,
        (b * f - c * e) * inv,
        (f * g - d * i) * inv,
        (a * i - c * g) * inv,
        (c * d - a * f) * inv,
        (d * h - e * g) * inv,
        (b * g - a * h) * inv,
        (a * e - b * d) * inv,
    ])
}

fn mul_3x3(a: [f32; 9], b: [f32; 9]) -> [f32; 9] {
    let mut out = [0.0f32; 9];
    for r in 0..3 {
        for c in 0..3 {
            out[r * 3 + c] = a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
        }
    }
    out
}

fn lerp_3x3(a: [f32; 9], b: [f32; 9], t: f32) -> [f32; 9] {
    let mut out = [0.0f32; 9];
    for i in 0..9 {
        out[i] = a[i] + (b[i] - a[i]) * t;
    }
    out
}

impl DcpProfile {
    /// Compute row-normalized 3x3 Camera-RGB -> Linear-sRGB matrix by interpolating
    /// between `illuminant1` and `illuminant2` in mired space using the camera WB gains.
    pub fn cam_to_srgb_matrix(&self, wb_r: f32, wb_b: f32) -> Option<[[f32; 4]; 3]> {
        // Estimate interpolation factor `alpha` in [0, 1] from camera WB ratio.
        // Rough warm/cool heuristic: higher wb_b/wb_r -> warmer tungsten (StdA ~2856K),
        // lower wb_b/wb_r -> cooler daylight (D65 ~6504K).
        let alpha = if self.illuminant1 != self.illuminant2
            && (self.forward_matrix2.is_some() || self.color_matrix2.is_some())
        {
            let k1 = illuminant_to_kelvin(self.illuminant1);
            let k2 = illuminant_to_kelvin(self.illuminant2);
            let est_k = (5200.0 * (wb_r / wb_b.max(0.1)).powf(0.85)).clamp(2500.0, 9000.0);
            let m1 = 1e6 / k1;
            let m2 = 1e6 / k2;
            let me = 1e6 / est_k;
            if (m2 - m1).abs() > 1.0 {
                ((me - m1) / (m2 - m1)).clamp(0.0, 1.0)
            } else {
                0.5
            }
        } else {
            0.0
        };

        // Standard Linear sRGB -> XYZ D50 (Bradford D65 -> D50 adapted)
        const SRGB_TO_XYZ_D50: [f32; 9] = [
            0.4360747, 0.3850649, 0.1430804,
            0.2225045, 0.7168786, 0.0606169,
            0.0139322, 0.0971045, 0.7141733,
        ];
        // Bradford D50 -> D65 chromatic adaptation multiplied by D65 XYZ -> Linear sRGB
        const XYZ_D50_TO_SRGB: [f32; 9] = [
            3.1338561, -1.6168667, -0.4906146,
            -0.9787684, 1.9161415, 0.0334540,
            0.0719453, -0.2289914, 1.4052427,
        ];

        // Adobe Standard DCPs intentionally twist ForwardMatrix to pair with a 3D ProfileHueSatMap LUT.
        // Without evaluating ProfileHueSatMap, using a twisted ForwardMatrix shifts orange/red heavily
        // toward magenta (e.g. Panasonic GH3/GM1/GX7/GX8). When HueSatMap is present, use the un-twisted
        // colorimetric ColorMatrix1/2 with proper column-preserving normalization (dcraw/DNG standard)!
        let use_forward = !self.has_hue_sat_data && self.forward_matrix1.is_some();
        let mat = if use_forward {
            let fm1 = self.forward_matrix1?;
            let fm = if let Some(fm2) = self.forward_matrix2 {
                lerp_3x3(fm1, fm2, alpha)
            } else {
                fm1
            };
            let raw_mat = mul_3x3(XYZ_D50_TO_SRGB, fm);
            let mut norm_mat = raw_mat;
            for r in 0..3 {
                let row_sum = raw_mat[r * 3] + raw_mat[r * 3 + 1] + raw_mat[r * 3 + 2];
                if row_sum.abs() > 1e-4 {
                    norm_mat[r * 3] /= row_sum;
                    norm_mat[r * 3 + 1] /= row_sum;
                    norm_mat[r * 3 + 2] /= row_sum;
                }
            }
            norm_mat
        } else if let Some(cm1) = self.color_matrix1 {
            let cm = if let Some(cm2) = self.color_matrix2 {
                lerp_3x3(cm1, cm2, alpha)
            } else {
                cm1
            };
            let mut rgb_to_cam = mul_3x3(cm, SRGB_TO_XYZ_D50);
            for r in 0..3 {
                let row_sum = rgb_to_cam[r * 3] + rgb_to_cam[r * 3 + 1] + rgb_to_cam[r * 3 + 2];
                if row_sum.abs() > 1e-5 {
                    rgb_to_cam[r * 3] /= row_sum;
                    rgb_to_cam[r * 3 + 1] /= row_sum;
                    rgb_to_cam[r * 3 + 2] /= row_sum;
                }
            }
            invert_3x3(rgb_to_cam)?
        } else {
            return None;
        };

        let mut out = [[0.0f32; 4]; 3];
        for r in 0..3 {
            out[r][0] = mat[r * 3];
            out[r][1] = mat[r * 3 + 1];
            out[r][2] = mat[r * 3 + 2];
        }
        Some(out)
    }
}

fn dcp_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(pd) = std::env::var_os("ProgramData") {
            let base = PathBuf::from(pd).join(r"Adobe\CameraRaw\CameraProfiles\Adobe Standard");
            dirs.push(base);
        }
        if let Some(ad) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(ad).join(r"Adobe\CameraRaw\CameraProfiles"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from(
            "/Library/Application Support/Adobe/CameraRaw/CameraProfiles/Adobe Standard",
        ));
    }
    dirs
}

fn find_dcp_in_dir(dir: &Path, make: &str, model: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let model_l = model.trim().to_ascii_lowercase();
    let full_l = if model_l.starts_with(&make.trim().to_ascii_lowercase()) {
        model_l.clone()
    } else {
        format!("{} {}", make.trim().to_ascii_lowercase(), model_l)
    };
    if model_l.is_empty() {
        return None;
    }
    let matches_name = |stem: &str, target: &str| -> bool {
        if stem == target {
            return true;
        }
        if let Some(rest) = stem.strip_prefix(target) {
            return rest.starts_with(' ') || rest.starts_with('-') || rest.starts_with('_');
        }
        false
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()).map_or(false, |e| e.eq_ignore_ascii_case("dcp")) {
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            if matches_name(&stem, &full_l) || matches_name(&stem, &model_l) {
                return Some(p);
            }
        }
    }
    None
}

static DCP_CACHE: OnceLock<Mutex<HashMap<String, Option<Arc<DcpProfile>>>>> = OnceLock::new();

/// Look up and cache the Adobe Standard DCP for `(make, model)` if installed on this machine.
pub fn find_camera_dcp(make: &str, model: &str) -> Option<Arc<DcpProfile>> {
    let key = format!("{}|{}", make.trim().to_ascii_lowercase(), model.trim().to_ascii_lowercase());
    if key == "|" {
        return None;
    }
    let cache = DCP_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }
    let mut loaded: Option<Arc<DcpProfile>> = None;
    for dir in dcp_search_dirs() {
        if let Some(path) = find_dcp_in_dir(&dir, make, model) {
            if let Ok(bytes) = std::fs::read(&path) {
                if let Some(prof) = parse_dcp(&bytes) {
                    loaded = Some(Arc::new(prof));
                    break;
                }
            }
        }
    }
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 32 {
            guard.clear();
        }
        guard.insert(key, loaded.clone());
    }
    loaded
}
