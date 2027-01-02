// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Shared 100% Pure-Rust Cross-Platform Viewer Core & UI State Engine (`Jojiu_UI`).
//!
//! Runs identically on:
//! - Windows 10/11 (Win32 + Single D3D11 + DXGI 1.6 10-bit/HDR + Direct2D + DirectWrite)
//! - macOS Apple Silicon M1–M6 (AppKit + Metal 16-bit EDR / Display P3 + CoreText)
//!
//! Zero `eframe`, zero `egui`, zero OpenGL, zero `wgpu` runtime, zero `.ttf` fonts in RAM.

use crate::about_oss::{
    build_oss_plain_text, emit_about_modal, emit_oss_modal, ModalAction, APP_COPYRIGHT,
    APP_VERSION,
};
use crate::dialogs::{
    emit_assoc_guide_modal, emit_image_info_modal, emit_shortcuts_modal,
    format_image_info_plain_text, load_prefs, load_ratings, save_prefs, save_ratings,
    set_image_file_associations, DialogAction, ViewerPrefs,
};
use crate::i18n::AppLang;
use crate::markdown_view::{MarkdownAction, MarkdownExternalEffect, MarkdownViewCtrl};
use crate::modes::{
    emit_context_menu, emit_pdf_nav_pill, emit_scrollbar, reveal_path_in_os, ContextAction,
    ContextMenuKind, ContextMenuState, DocViewMode, Model3dAction, Model3dCtrl, PdfNavAction,
    ScrollTarget, ScrollbarDrag, VideoAction, VideoCtrl, ZoomAnim,
};
use crate::scope::{ScopeChannel, ScopeData};
use crate::theme::{space, CanvasBgPreset, UiAppearance, ViewerPalette};
use jojiu_codec::ai_meta::{extract_ai_metadata, AiGenMetadata};
use jojiu_codec::JojiuEngine;
use jojiu_core::{
    ColorSpaceTag, ExifInfo, FalseColorMode, FrameImage, GpuColorTransform, MediaCategory,
    PixelBuffer, RectU32,
};
use jojiu_render::{
    copy_text_to_clipboard, open_url_in_browser, trim_process_working_set, ColorF, CursorIcon,
    KeyCode, MouseButton, PlatformEvent, RawDemosaicGpuUniform, RawSensorGpuPayload,
    RawSensorPixels, RectF, RenderTelemetry, TextAlign, UiDrawCmd,
};
use jojiu_tile::{TileCoord, TileData, TilePyramid, TILE_SIZE};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const THUMB_ID_SCOPE: u64 = 1;
pub const THUMB_ID_NAV: u64 = 2;
pub const THUMB_ID_STRIP_BASE: u64 = 1000;
const MAX_CACHED_STRIP_THUMBS: usize = 64;
#[cfg(target_os = "macos")]
const MAX_CACHED_GPU_TILES: usize = 224;
#[cfg(not(target_os = "macos"))]
const MAX_CACHED_GPU_TILES: usize = 384;

#[derive(Clone, PartialEq, Eq)]
struct StreamTileViewport {
    gen: u64,
    path: PathBuf,
    full_w: u32,
    full_h: u32,
    target_level: u8,
    vis_tx0: u32,
    vis_tx1: u32,
    vis_ty0: u32,
    vis_ty1: u32,
    max_tx: u32,
    max_ty: u32,
    dragging: bool,
    pan_dir_x: i8,
    pan_dir_y: i8,
}

struct StreamTileShared {
    demand: Option<StreamTileViewport>,
    active_work: Option<(u64, u8, u32, u32, u32)>,
    active_cancel: Arc<AtomicBool>,
    cached: HashSet<TileCoord>,
    cached_gen: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterCat {
    All,
    Photo,
    Raw,
    Video,
    Doc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanoCoverage {
    Deg180,
    Deg270,
    Deg360,
    Deg720,
}

impl PanoCoverage {
    pub fn h_span_rad(self) -> f32 {
        match self {
            Self::Deg180 => std::f32::consts::PI,
            Self::Deg270 => 1.5 * std::f32::consts::PI,
            Self::Deg360 | Self::Deg720 => std::f32::consts::TAU,
        }
    }

    pub fn v_span_rad(self) -> f32 {
        match self {
            Self::Deg180 | Self::Deg270 => std::f32::consts::PI * 0.72,
            Self::Deg360 | Self::Deg720 => std::f32::consts::PI,
        }
    }

    pub fn menu_label(self, lang: AppLang) -> &'static str {
        match self {
            Self::Deg180 => lang.pick([
                "180° 半球", "180° 半球", "180° Hemi", "180° 半球", "180° 반구", "180° Hemi", "180° Hémi", "180° Hemi", "180° Полусф.", "180° Hemi",
                "180° Emisf.", "180° Bán cầu", "180° نصف", "180° ครึ่ง", "180° Hemi", "180° Yarım", "180° Półk.", "180° Hemi", "180° Півсф.", "180° अर्ध",
            ]),
            Self::Deg270 => lang.pick([
                "270° 广角", "270° 廣角", "270° Wide", "270° 広角", "270° 광각", "270° Weit", "270° Large", "270° Ancho", "270° Широк.", "270° Amplo",
                "270° Ampio", "270° Rộng", "270° واسع", "270° กว้าง", "270° Lebar", "270° Geniş", "270° Szer.", "270° Breed", "270° Широк.", "270° वाइड",
            ]),
            Self::Deg360 => lang.pick([
                "360° 环景", "360° 環景", "360° Ring", "360° 全周", "360° 환형", "360° Ring", "360° 360°", "360° Anillo", "360° Круг", "360° 360°",
                "360° 360°", "360° Vòng", "360° دائري", "360° รอบทิศ", "360° Cincin", "360° Halka", "360° Pierśc.", "360° Ring", "360° Коло", "360° रिंग",
            ]),
            Self::Deg720 => lang.pick([
                "720° 全景球", "720° 全景球", "720° Sphere", "720° 全天球", "720° 구형", "720° Kugel", "720° Sphère", "720° Esfera", "720° Сфера", "720° Esfera",
                "720° Sfera", "720° Toàn cầu", "720° كروي", "720° ทรงกลม", "720° Bola", "720° Küre", "720° Sfera", "720° Bol", "720° Сфера", "720° गोला",
            ]),
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Deg180 => "180°",
            Self::Deg270 => "270°",
            Self::Deg360 => "360°",
            Self::Deg720 => "720°",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanoMode {
    Off,
    Sphere,
    LittlePlanet,
    CrystalBall,
    Fisheye,
}

impl PanoMode {
    pub fn shader_mode(self) -> u32 {
        match self {
            Self::Off | Self::Sphere => 0,
            Self::LittlePlanet => 1,
            Self::CrystalBall => 2,
            Self::Fisheye => 3,
        }
    }

    pub fn label(self, lang: AppLang) -> &'static str {
        match self {
            Self::Off => lang.t("pano_off"),
            Self::Sphere => lang.t("pano_sphere"),
            Self::LittlePlanet => lang.t("pano_planet"),
            Self::CrystalBall => lang.t("pano_crystal"),
            Self::Fisheye => lang.t("pano_fisheye"),
        }
    }
}

/// Lazy zero-pixel filmstrip entry (importing 10,000 files takes < 15 ms & < 2 MB RAM).
#[derive(Debug, Clone)]
pub struct MediaEntry {
    pub path: PathBuf,
    pub name: String,
    pub ext_upper: String,
    pub category: MediaCategory,
    pub is_raw: bool,
    pub rating: u8,
}

impl MediaEntry {
    pub fn from_path(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let ext_upper = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_uppercase();
        let is_pure_raw = matches!(
            ext_upper.as_str(),
            "DNG" | "ARW" | "CR2" | "CR3" | "CRW" | "NEF" | "NRW" | "RAF" | "ORF" | "RW2"
                | "PEF" | "SRW" | "SRF" | "SR2" | "IIQ" | "3FR" | "FFF" | "ERF" | "KDC" | "DCR"
                | "MRW" | "X3F" | "MDC" | "MEF" | "MOS" | "RWL" | "RAW"
        );
        // Restore `RAW还原:开/关` toggle for TIF/TIFF (camera TIFF-RAWs & 16-bit lossless vs fast preview)
        let is_raw = is_pure_raw || matches!(ext_upper.as_str(), "TIF" | "TIFF");
        let category = if is_pure_raw {
            MediaCategory::Raw
        } else if VideoCtrl::is_video_ext(&ext_upper.to_ascii_lowercase()) {
            MediaCategory::Video
        } else {
            MediaCategory::Image
        };
        Self {
            path,
            name,
            ext_upper,
            category,
            is_raw,
            rating: 0,
        }
    }

    #[inline]
    pub fn is_doc_or_3d(&self) -> bool {
        matches!(
            self.ext_upper.as_str(),
            "PDF" | "AI" | "PPTX" | "CBZ" | "CBR" | "CDR" | "EPS" | "PS" | "DWG" | "DXF"
                | "MD" | "MARKDOWN" | "OBJ" | "STL" | "GLB" | "GLTF" | "FBX" | "BLEND"
                | "PLY" | "3MF"
        )
    }
}

/// Metadata retained after uploading the frame to GPU VRAM & immediately dropping the CPU pixel buffer.
#[derive(Debug, Clone)]
pub struct ActiveImageMeta {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub tex_width: u32,
    #[allow(dead_code)]
    pub tex_height: u32,
    pub file_bytes: u64,
    pub decode_ms: f32,
    pub format_label: String,
    #[allow(dead_code)]
    pub backend_label: String,
    pub source_bits: u8,
    pub chroma_label: String,
    #[allow(dead_code)]
    pub color_space: ColorSpaceTag,
    pub icc_label: String,
    pub is_raw_file: bool,
    pub is_psb_stream: bool,
    pub is_svg_vector: bool,
    pub is_pdf_doc: bool,
    pub pdf_page: u32,
    pub pdf_total_pages: u32,
    pub exif: ExifInfo,
    pub ai_meta: Option<AiGenMetadata>,
    pub comic_info: Option<jojiu_codec::cbz_dec::ComicInfo>,
}

/// Commands emitted by `ViewerApp` for the native GPU backend (D3D11 or Metal) to execute.
pub enum GpuUploadOp {
    /// Upload primary image texture directly into VRAM (native 8b / 16b / 32F), then drop CPU buffer!
    UploadMainFrame {
        frame: FrameImage,
        color_tx: GpuColorTransform,
    },
    /// Zero-copy GPU Compute RCD RAW demosaic (`R16_UNORM` / `R32_FLOAT` -> `RGBA16_FLOAT` + Mips directly in VRAM!).
    UploadRawSensorGpu {
        payload: RawSensorGpuPayload,
        color_tx: GpuColorTransform,
    },
    /// In-place single-mip streaming video frame update (0 texture realloc, 0 mipmap compute, 0 heap churn!).
    UpdateVideoFrame {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// Zero-clone in-place animated GIF / WebP / APNG frame update preserving ICC display color management!
    UpdateAnimFrame {
        width: u32,
        height: u32,
        rgba: Arc<Vec<u8>>,
    },
    /// Silently pre-upload a prefetched image into a GPU VRAM slide cache slot (0 resident CPU pixel RAM!).
    UploadPrefetchFrame {
        slot_id: u64,
        frame: FrameImage,
    },
    /// Silently pre-demosaic a prefetched RAW directly into a GPU VRAM slide cache slot via GPU Compute RCD!
    UploadPrefetchRawGpu {
        slot_id: u64,
        payload: RawSensorGpuPayload,
    },
    /// Zero-copy park the outgoing active `main_tex` into a VRAM slide cache slot (< 0.01 ms!) so pressing `←` is instant!
    ParkMainToCache {
        slot_id: u64,
    },
    /// Instant (< 0.5 ms!) VRAM handle swap: promote cached `slot_id` to active `main_tex` (optionally parking old `main_tex`).
    PromotePrefetchToMain {
        slot_id: u64,
        park_slot_id: Option<u64>,
        color_tx: GpuColorTransform,
    },
    /// Evict a single VRAM slide cache slot when LRU capacity is reached.
    EvictCacheSlot(u64),
    /// Clear all VRAM slide cache slots.
    ClearPrefetch,
    /// Clear active GPU frame (e.g. `Ctrl+W` close current file).
    ClearMainFrame,
    /// Upload a lossless 256×256 Level-0 tile into the GPU tile LRU cache.
    UploadTile(TileData),
    /// Upload a 1:1 lossless PSB/BigTIFF OR floating-point exact SVG/PDF vector ROI patch directly to VRAM!
    UploadPsbRoi {
        roi: RectU32,
        norm_rect: Option<[f32; 4]>,
        frame: FrameImage,
    },
    /// Clear active viewport ROI overlay when zoomed out or switching images.
    ClearPsbRoi,
    /// Upload a small RGBA8 Direct2D/Metal UI thumbnail (scope / navigator / filmstrip).
    UploadThumb {
        id: u64,
        w: u32,
        h: u32,
        rgba: Vec<u8>,
    },
    /// Evict an off-screen filmstrip thumbnail.
    EvictThumb(u64),
    /// Clear all active GPU Level-0 tiles when switching images.
    ClearTileCache,
    /// Upload a single virtualized PDF/AI/PPTX page into the continuous-scroll page cache.
    UploadDocPage {
        page: u32,
        frame: FrameImage,
    },
    /// Evict an off-screen virtualized PDF/AI/PPTX page texture from GPU VRAM.
    EvictDocPage(u32),
    /// Clear all virtualized PDF/AI/PPTX page textures when switching files or leaving continuous mode.
    ClearDocPages,
    /// Upload interleaved 3D mesh vertices + multi-material batches & textures + 18cm×18cm heatbed to discrete GPU VRAM!
    UploadMesh3dGpu {
        verts: Vec<[f32; 12]>,
        batches: Vec<(u32, u32, Option<usize>, bool, bool)>,
        min_y: f32,
        bed_half: f32,
        textures: Vec<(u32, u32, Vec<u8>)>,
    },
    /// Clear active GPU 3D mesh vertex buffer when leaving 3D mode.
    ClearMesh3dGpu,
    /// Upload `.dwg` / `.dxf` CAD lines, fills & texts ONCE to discrete GPU VRAM for 0ms pan/zoom @ 240 FPS!
    UploadCadGpu {
        line_verts: Vec<[f32; 6]>,
        fill_verts: Vec<[f32; 6]>,
        texts: Vec<(f32, f32, f32, f32, u32, u8, f32, String)>,
    },
    /// Clear discrete GPU 2D CAD vertex buffers when switching away from DWG/DXF.
    ClearCadGpu,
    /// Upload compiled SVG / CDR / EPS 2D vector scene ONCE to hardware Direct2D 1.1 / CoreGraphics for 0ms 60-240 FPS zoom & drag!
    UploadVector2dGpu(jojiu_core::GpuVector2dScene),
    /// Clear hardware 2D vector scene when switching away from SVG/CDR/EPS.
    ClearVector2dGpu,
    /// Update window titlebar text.
    SetWindowTitle(String),
    /// Sync OS native titlebar chrome color & dark/light attribute.
    SyncChromeTheme { rgb: (u8, u8, u8), is_dark: bool },
    /// Re-query live OS display HDR white-level & color management state.
    RefreshDisplayColorState,
    /// Apply logical UI scale (`1.0 / 1.25 / 1.5 / 2.0`) to Direct2D/DirectWrite DPI.
    SetUiScale(f32),
    /// Switch DirectWrite native OS font family & BCP-47 locale for all 20 languages.
    SetUiLocale { font_family: &'static str, locale: &'static str },
    /// Trim OS process working set AFTER preceding GPU evictions complete, then immediately refresh RAM readout.
    TrimWorkingSet,
}

enum DecodeRequestMsg {
    Load {
        gen: u64,
        path: PathBuf,
        raw_sensor_mode: bool,
        wide_gamut_hdr: bool,
        rapid_preview: bool,
        force_full_res: bool,
        pdf_page: u32,
        doc_continuous: bool,
    },
}

enum FolderScanMsg {
    /// Emitted immediately (< 5 ms) when opening a folder so the first photo starts decoding before scan completes!
    FirstFile {
        scan_gen: u64,
        path: PathBuf,
    },
    /// Full naturally-sorted file list ready to merge silently without interrupting active image decoding.
    Complete {
        scan_gen: u64,
        root_dir: Option<PathBuf>,
        files: Vec<PathBuf>,
    },
}

type WakeCallbackSlot = Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>;

#[inline]
fn fire_wake(slot: &WakeCallbackSlot) {
    if let Ok(g) = slot.lock() {
        if let Some(cb) = g.as_ref() {
            cb();
        }
    }
}

/// Main-First I/O Gate: pauses background thumbnail/prefetch/anim disk I/O while the foreground photo
/// is actively decoding on HDD or constrained (<= 4 GB RAM / <= 2-core) hardware so 100% of disk seek
/// bandwidth belongs to the user's current photo!
#[inline]
fn wait_fg_io_gate(
    gate: &(Mutex<bool>, Condvar),
    hdd_flag: &AtomicBool,
    constrained: bool,
) {
    if !constrained && !hdd_flag.load(Ordering::Relaxed) {
        return;
    }
    let (lock, cv) = gate;
    if let Ok(mut busy) = lock.lock() {
        let deadline = Instant::now() + Duration::from_secs(4);
        while *busy {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                break;
            }
            let Ok((g, timeout)) = cv.wait_timeout(busy, rem) else {
                break;
            };
            busy = g;
            if timeout.timed_out() {
                break;
            }
        }
    }
}

#[inline]
fn set_fg_io_gate(gate: &(Mutex<bool>, Condvar), busy_val: bool) {
    let (lock, cv) = gate;
    if let Ok(mut busy) = lock.lock() {
        *busy = busy_val;
        if !busy_val {
            cv.notify_all();
        }
    }
}

struct FgGateGuard<'a> {
    gate: &'a (Mutex<bool>, Condvar),
}

impl<'a> Drop for FgGateGuard<'a> {
    fn drop(&mut self) {
        set_fg_io_gate(self.gate, false);
    }
}

enum DecodeResultMsg {
    /// Fast first-frame overview for giant JPG/PNG or Stage-1 instant RAW preview (< 25 ms!).
    OverviewReady {
        gen: u64,
        meta: ActiveImageMeta,
        frame: FrameImage,
        color_tx: GpuColorTransform,
        scope: ScopeData,
        nav_rgba: (u32, u32, Vec<u8>),
        refining_label: Option<String>,
    },
    /// Full native frame ready (normal image, non-Bayer RAW, or PSB/TIFF overview).
    FrameReady {
        gen: u64,
        meta: ActiveImageMeta,
        frame: FrameImage,
        color_tx: GpuColorTransform,
        scope: ScopeData,
        nav_rgba: (u32, u32, Vec<u8>),
    },
    /// Zero-copy single-channel Bayer RAW (`R16_UNORM` / `R32_FLOAT`) ready for GPU Compute RCD!
    RawSensorReady {
        gen: u64,
        meta: ActiveImageMeta,
        payload: RawSensorGpuPayload,
        color_tx: GpuColorTransform,
        scope: ScopeData,
        nav_rgba: (u32, u32, Vec<u8>),
    },
    /// NVMe-backed 256×256 lossless tile pyramid finished streaming in background (~11 MB peak).
    TilePyramidReady {
        gen: u64,
        pyramid: Arc<TilePyramid>,
    },
    Error {
        gen: u64,
        message: String,
    },
}

struct PrefetchReadyItem {
    path: PathBuf,
    raw_sensor_mode: bool,
    meta: ActiveImageMeta,
    color_tx: GpuColorTransform,
    scope: ScopeData,
    nav_rgba: (u32, u32, Vec<u8>),
}

enum PrefetchWorkerRes {
    Frame {
        item: PrefetchReadyItem,
        frame: FrameImage,
    },
    RawGpu {
        item: PrefetchReadyItem,
        payload: RawSensorGpuPayload,
    },
}

#[derive(Debug, Clone)]
enum HitAction {
    NoOp,
    OpenFile,
    QuitApp,
    ToggleZoomMenu,
    SetZoomRel(f32),
    ToggleToolbarCollapse,
    ToggleStatusBar,
    ToggleColorMgmtCollapse,
    RefreshColorPipeline,
    ToggleNavCollapse,
    ToggleInspSection(u8),
    ToggleSettingsLangDrop,
    ToggleImageAssoc,
    ToggleAssocCategory(crate::dialogs::AssocCategory),
    OpenAssocGuide,
    ToggleShowTopRam,
    ToggleShowTopSlideshow,
    ToggleRawSensor,
    TogglePanoMenu,
    SetPanoMode(PanoMode),
    SetPanoCoverage(PanoCoverage),
    SetPanoAutoDir(i8, i8),
    FocusPanoSpeedInput,
    NudgePanoSpeed(f32),
    ResetPanoView,
    TogglePanoHudCollapse,
    RotateCcw,
    RotateCw,
    FlipH,
    FlipV,
    SetCanvasBg(CanvasBgPreset),
    SetAppearance(UiAppearance),
    ToggleHighContrast,
    SetLang(AppLang),
    ToggleFilmstrip,
    ToggleSlideshow,
    FocusSlideshowInput,
    ToggleInspector,
    ToggleSingleKeyShortcuts,
    ToggleThumb3dAutoRotate,
    ToggleGlobalFade,
    SetUiScale(f32),
    ToggleAppMenu,
    OpenImageInfo,
    OpenShortcuts,
    OpenAbout,
    OpenOssNotices,
    SetScopeChannel(ScopeChannel, bool),
    ToggleClipShadow,
    ToggleClipHighlight,
    ToggleFalseColorBadge,
    ToggleFalseColorMenu,
    SetFalseColor(FalseColorMode),
    ClearCache,
    SetFilter(FilterCat),
    ToggleDroppedOnly,
    ToggleIncludeSubfolders,
    UndoRemove,
    SelectEntry(usize),
    SetRating(u8),
    StepPrev,
    StepNext,
    Modal(ModalAction),
    Dialog(DialogAction),
    Context(ContextAction),
    Model3d(Model3dAction),
    Video(VideoAction),
    PdfNav(PdfNavAction),
    Markdown(MarkdownAction),
}

enum VideoExportMsg {
    Started,
    Finished(Result<(PathBuf, u32, u32), String>),
    Cancelled,
}

/// Complete 100% Pure-Rust Cross-Platform Viewer State Machine & UI Layout Engine.
pub struct ViewerApp {
    pub engine: Arc<JojiuEngine>,
    pub win_w: f32,
    pub win_h: f32,
    pub dpi_scale: f32,
    pub ui_scale: f32,
    pub quit_requested: bool,

    // UI Preferences (persisted in `%APPDATA%\JojiuViewer\prefs.txt`)
    pub appearance: UiAppearance,
    pub canvas_bg: CanvasBgPreset,
    pub high_contrast: bool,
    pub lang: AppLang,
    pub show_filmstrip: bool,
    pub filmstrip_height: f32,
    pub show_inspector: bool,
    pub inspector_width_pref: f32,
    pub color_mgmt_collapsed: bool,
    pub insp_show_scope: bool,
    pub insp_show_fc: bool,
    pub insp_show_cm: bool,
    pub insp_show_params: bool,
    pub insp_show_footer: bool,
    pub show_status_bar: bool,
    pub toolbar_collapsed: bool,
    pub toolbar_toggle_alpha: f32,
    pub nav_tab_alpha: f32,
    pub status_tab_alpha: f32,
    pub settings_alpha: f32,
    pub inspector_alpha: f32,
    pub filmstrip_alpha: f32,
    pub status_bar_alpha: f32,
    pub zoom_menu_alpha: f32,
    pub pano_menu_alpha: f32,
    pub fc_menu_alpha: f32,
    pub settings_lang_open: bool,
    pub settings_lang_alpha: f32,
    pub doc_view_menu_alpha: f32,
    pub context_menu_alpha: f32,
    last_context_menu: Option<ContextMenuState>,
    pub settings_offset_x: f32,
    pub settings_offset_y: f32,
    dragging_settings: bool,
    settings_drag_rect: Option<RectF>,
    pub zoom_input_active: bool,
    pub zoom_input_text: String,
    pub zoom_input_fresh: bool,
    zoom_pill_rect: Option<RectF>,
    pub slideshow_input_active: bool,
    pub slideshow_input_text: String,
    pub slideshow_input_fresh: bool,
    slideshow_input_rect: Option<RectF>,
    input_caret_epoch: Instant,
    input_caret_last_on: bool,
    pub image_assoc_enabled: bool,
    pub assoc_images: bool,
    pub assoc_raw: bool,
    pub assoc_video: bool,
    pub assoc_docs_3d: bool,
    pub show_top_ram: bool,
    pub show_top_slideshow: bool,
    pub single_key_shortcuts: bool,
    pub dropped_only: bool,
    pub include_subfolders: bool,
    current_root_dir: Option<PathBuf>,
    pub thumb_3d_auto_rotate: bool,
    pub global_fade_enabled: bool,
    pub canvas_fade_alpha: f32,
    slideshow_fade_phase: u8,

    // Popups & Modals
    pub show_zoom_menu: bool,
    pub show_pano_menu: bool,
    pub show_theme_menu: bool,
    pub show_lang_menu: bool,
    pub show_fc_menu: bool,
    pub show_app_menu: bool,
    pub show_image_info: bool,
    pub show_shortcuts: bool,
    pub show_assoc_guide: bool,
    pub show_about: bool,
    pub show_oss_notices: bool,
    pub lang_scroll_y: f32,
    pub lang_max_scroll: f32,
    pub image_info_scroll_y: f32,
    pub image_info_max_scroll: f32,
    pub oss_scroll_y: f32,
    pub oss_max_scroll: f32,
    pub about_desc_scroll_y: f32,
    pub about_desc_max_scroll: f32,
    pub inspector_scroll_y: f32,
    pub inspector_max_scroll: f32,
    pub toast: Option<(String, Instant)>,

    // Lazy zero-pixel media list + persisted star ratings + undo stack
    pub entries: Vec<MediaEntry>,
    pub dropped_paths: HashSet<PathBuf>,
    pub removed_undo: Vec<(usize, MediaEntry)>,
    pub last_removed_at: Option<Instant>,
    pub ratings: HashMap<PathBuf, u8>,
    pub filtered_indices: Vec<usize>,
    pub filter_cat: FilterCat,
    pub selected_entry: Option<usize>,
    pub selected_entries: HashSet<usize>,
    pub selection_anchor: Option<usize>,
    pub filmstrip_scroll_x: f32,
    dragging_strip_scroll: bool,
    strip_scroll_grab_dx: f32,
    strip_scroll_track: Option<(RectF, f32, f32, f32)>,

    // Active image & viewport state
    pub active_meta: Option<ActiveImageMeta>,
    pub active_pyramid: Option<Arc<TilePyramid>>,
    pub raw_sensor_mode: bool,
    pub loading_label: Option<String>,
    loading_started_at: Option<Instant>,
    pub error_banner: Option<String>,

    // Zoom / Pan / Orientation + 60FPS smooth damped animator (LR Fit=100% relative zoom + double-click memory)
    pub zoom_fit: bool,
    pub zoom: f32,
    pub dblclick_rel_zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pan_dir_x: i8,
    pan_dir_y: i8,
    pub zoom_anim: Option<ZoomAnim>,
    pub rot90: u8,
    pub flip_h: bool,
    pub flip_v: bool,

    // Panorama 360 state (full-bleed lossless GPU raycast + 60FPS smooth FOV + slow auto-rotate + full fade-out HUD)
    pub pano_mode: PanoMode,
    pub pano_coverage: PanoCoverage,
    pub pano_yaw: f32,
    pub pano_pitch: f32,
    pub pano_fov_deg: f32,
    pub pano_fov_target: f32,
    pub pano_auto_dir: (i8, i8),
    pub pano_auto_speed: f32,
    pub pano_speed_text: String,
    pub pano_speed_focused: bool,
    pub pano_hud_collapsed: bool,
    pub pano_hud_alpha: f32,

    // Interactive Modes: 3D Mesh / Video Transport / PDF Multi-page / Right-Click Menu / Scrollbars
    pub model3d: Model3dCtrl,
    pub video: VideoCtrl,
    pub markdown: MarkdownViewCtrl,
    video_export_rx: Option<std::sync::mpsc::Receiver<VideoExportMsg>>,
    pub video_hwnd: Option<isize>,
    pub video_show_filmstrip: bool,
    pub video_freeze_tex: bool,
    last_video_nav_at: Instant,
    pub slideshow_active: bool,
    pub slideshow_interval_sec: f32,
    playback_last_step: Instant,
    pub pdf_page: u32,
    pub pdf_total_pages: u32,
    pub doc_view_mode: DocViewMode,
    pub doc_scroll_y: f32,
    pub doc_width_zoom: f32,
    pub show_doc_view_menu: bool,
    reading_saved_panels: Option<(bool, bool, bool, bool)>,
    pub context_menu: Option<ContextMenuState>,
    dragging_scrollbar: Option<ScrollbarDrag>,
    dragging_strip_resize: bool,
    dragging_insp_resize: bool,
    strip_resize_grip: Option<RectF>,
    insp_resize_grip: Option<RectF>,
    scroll_tracks: Vec<(ScrollTarget, RectF, f32)>,
    strip_card_rects: Vec<(RectF, usize)>,
    dragging_3d_pan: bool,

    // Ultra-low-latency (< 15 ms) rapid scrubbing & bidirectional prefetch state
    last_step_at: Instant,
    last_step_dir: isize,
    rapid_scrub_deadline: Option<Instant>,
    rapid_pending_full: bool,
    thumb_rgba_cache: HashMap<usize, (u32, u32, Vec<u8>)>,

    // Persisted window placement (x, y, w, h, maximized)
    pub win_placement: (Option<i32>, Option<i32>, i32, i32, bool),

    // Scope, Decoupled Shadow/Highlight Clipping, & False Color
    pub scope: ScopeData,
    pub scope_channel: ScopeChannel,
    pub scope_waveform: bool,
    last_scope_rgba: Option<(u32, u32, Vec<u8>)>,
    pub false_color: FalseColorMode,
    pub clip_shadow_pinned: bool,
    pub clip_highlight_pinned: bool,
    pub clip_shadow_hover: bool,
    pub clip_highlight_hover: bool,
    clip_shadow_rect: Option<RectF>,
    clip_highlight_rect: Option<RectF>,

    // Smooth Fade-in/out Floating Overlay Alphas & Zero-Lag Hover Tracking
    pub arrow_left_alpha: f32,
    pub arrow_right_alpha: f32,
    pub help_btn_alpha: f32,
    last_fade_tick: Instant,
    last_hover_sig: u64,

    // Pointer / Drag state
    mouse_x: f32,
    mouse_y: f32,
    dragging_canvas: bool,
    dragging_nav: bool,
    nav_grab_dx: f32,
    nav_grab_dy: f32,
    last_drag_x: f32,
    last_drag_y: f32,

    // Active hit-test regions from the last UI pass
    hit_regions: Vec<(RectF, HitAction)>,
    nav_box_rect: Option<RectF>,
    nav_img_rect: Option<RectF>,
    pub nav_collapsed: bool,
    pub nav_alpha: f32,

    // Background workers & channels
    gen_counter: Arc<AtomicU64>,
    fg_decoding: Arc<AtomicBool>,
    fg_io_gate: Arc<(Mutex<bool>, Condvar)>,
    hdd_flag: Arc<AtomicBool>,
    pub current_on_hdd: bool,
    wake_cb: WakeCallbackSlot,
    folder_scan_gen: Arc<AtomicU64>,
    folder_scan_tx: mpsc::Sender<FolderScanMsg>,
    folder_scan_rx: mpsc::Receiver<FolderScanMsg>,
    last_motion_at: Instant,
    motion_settle_pending: bool,
    cached_lut_keys: Arc<Mutex<HashSet<u64>>>,
    decode_queue: Arc<(Mutex<Option<DecodeRequestMsg>>, Condvar)>,
    decode_rx: mpsc::Receiver<DecodeResultMsg>,
    doc_page_queue: Arc<(Mutex<VecDeque<(u64, PathBuf, u32, u32)>>, Condvar)>,
    doc_page_res_rx: mpsc::Receiver<(u64, u32, FrameImage)>,
    doc_loaded_pages: VecDeque<u32>,
    doc_loaded_set: HashSet<u32>,
    doc_inflight_pages: HashSet<u32>,
    prefetch_tx: mpsc::Sender<(u64, PathBuf, bool, bool)>,
    prefetch_rx: mpsc::Receiver<(u64, PrefetchWorkerRes)>,
    slide_cache: HashMap<(PathBuf, bool), (u64, PrefetchReadyItem)>,
    slide_cache_lru: VecDeque<(PathBuf, bool)>,
    next_cache_slot_id: u64,
    active_color_tx: GpuColorTransform,
    prefetch_requested_for: Option<(PathBuf, bool)>,
    prefetch_suppressed_after_trim: bool,
    last_fg_settled_at: Instant,
    tile_req_tx: mpsc::Sender<(u64, Arc<TilePyramid>, TileCoord)>,
    stream_tile_state: Arc<(Mutex<StreamTileShared>, Condvar)>,
    stream_tile_busy: Arc<AtomicBool>,
    tile_res_rx: mpsc::Receiver<(u64, TileData)>,
    psb_roi_tx: mpsc::Sender<(u64, PathBuf, RectU32, u32, u8, [f32; 4], u32, u32, Arc<AtomicBool>)>,
    psb_roi_rx: mpsc::Receiver<(u64, RectU32, Option<[f32; 4]>, FrameImage)>,
    psb_roi_inflight: Arc<AtomicBool>,
    psb_roi_cancel: Arc<AtomicBool>,
    last_psb_roi: Option<RectU32>,
    last_psb_roi_is_draft: bool,
    /// `(roi_norm, out_w, out_h, is_draft)` for exact 1:1 physical-pixel density vector ROI caching.
    last_vector_roi_meta: Option<([f32; 4], u32, u32, bool)>,
    last_psb_req_at: Instant,
    thumb_queue: Arc<(Mutex<VecDeque<(usize, PathBuf)>>, Condvar)>,
    video_thumb_queue: Arc<(Mutex<VecDeque<(usize, PathBuf)>>, Condvar)>,
    thumb_res_rx: mpsc::Receiver<(usize, u32, u32, Vec<u8>, Option<Vec<Vec<u8>>>)>,

    // Bounded thumb & tile tracking
    loaded_thumbs: VecDeque<usize>,
    loaded_thumb_set: HashSet<usize>,
    thumb_dims: HashMap<usize, (u32, u32)>,
    thumb_3d_spin: HashMap<usize, (u32, u32, Vec<Vec<u8>>)>,
    thumb_3d_colors: Arc<Mutex<HashMap<PathBuf, ([u8; 3], [u8; 3])>>>,
    thumb_3d_anim_tick: Instant,
    thumb_3d_anim_step: usize,
    inflight_thumbs: HashSet<usize>,
    pub gpu_tile_lru: VecDeque<TileCoord>,
    pub gpu_tile_set: HashSet<TileCoord>,
    inflight_tiles: HashSet<TileCoord>,

    // Pending GPU operations drained by the platform loop each frame
    pub pending_gpu_ops: Vec<GpuUploadOp>,
    pub dirty: bool,
    wide_gamut_hdr: bool,
    last_status_tick: Instant,
    last_reported_ram_mb: f32,
    auto_pano_armed: bool,
    auto_pano_active: bool,
    open_dialog_rx: Option<mpsc::Receiver<Option<PathBuf>>>,

    // Native detached top-level Win32 floating modal state (allows dragging 5 modals ANYWHERE on screen!)
    pub use_detached_modals: bool,
    pub use_gpu_mesh3d: bool,
    pub use_gpu_cad: bool,
    pub active_gpu_cad: bool,
    pub active_gpu_vector2d: bool,
    // Animated image (GIF / animated WebP / APNG) smooth infinite loop playback state
    pub anim_frames: Vec<(u32, u32, Arc<Vec<u8>>, u32)>,
    anim_idx: usize,
    anim_playing: bool,
    anim_last_tick: Instant,
    anim_req_tx: mpsc::Sender<(u64, PathBuf)>,
    anim_res_rx: mpsc::Receiver<(u64, PathBuf, String, Vec<(u32, u32, Arc<Vec<u8>>, u32)>)>,
    modal_hit_regions: Vec<(RectF, HitAction)>,
    modal_scroll_tracks: Vec<(ScrollTarget, RectF, f32)>,
    modal_mouse_x: f32,
    modal_mouse_y: f32,
    dragging_modal_scrollbar: Option<(ScrollTarget, RectF, f32)>,
}

impl ViewerApp {
    pub fn new(engine: Arc<JojiuEngine>, win_w: f32, win_h: f32, dpi_scale: f32, wide_gamut_hdr: bool) -> Self {
        // NOTE: Do NOT pre-load 24 MB `msyh.ttc` fontdb at cold start!
        // SVG/PPTX lazily loads the lightweight 2-font database only when a vector/slide file is opened,
        // saving ~24 MB RAM & ~300 ms HDD seek latency on 2 GB minimum-spec PCs!

        let gen_counter = Arc::new(AtomicU64::new(1));
        let fg_decoding = Arc::new(AtomicBool::new(false));
        let fg_io_gate = Arc::new((Mutex::new(false), Condvar::new()));
        let hdd_flag = Arc::new(AtomicBool::new(false));
        let wake_cb: WakeCallbackSlot = Arc::new(Mutex::new(None));
        let folder_scan_gen = Arc::new(AtomicU64::new(1));
        let (folder_scan_tx, folder_scan_rx) = mpsc::channel::<FolderScanMsg>();
        let cached_lut_keys: Arc<Mutex<HashSet<u64>>> = Arc::new(Mutex::new(HashSet::new()));
        let decode_queue = Arc::new((Mutex::new(None::<DecodeRequestMsg>), Condvar::new()));
        let (decode_res_tx, decode_rx) = mpsc::channel::<DecodeResultMsg>();

        // 1. Hardware-Adaptive Latest-Wins Cancellable Foreground Decoder Pool (1..=3 threads):
        //    1 thread on 2 GB / 2-core minimum-spec PCs (zero context-switch thrashing!),
        //    2–3 threads on multi-core PCs so fast switches never wait behind a heavy RAW/PDF!
        let fg_workers = engine.hardware.fg_decoder_workers();
        for wid in 0..fg_workers {
            let eng = Arc::clone(&engine);
            let gen_ref = Arc::clone(&gen_counter);
            let fg_flag = Arc::clone(&fg_decoding);
            let io_gate = Arc::clone(&fg_io_gate);
            let hdd_ref = Arc::clone(&hdd_flag);
            let wake_ref = Arc::clone(&wake_cb);
            let lut_keys = Arc::clone(&cached_lut_keys);
            let q_arc = Arc::clone(&decode_queue);
            let res_tx = decode_res_tx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("jojiu-fg-dec-{wid}"))
                .spawn(move || {
                    loop {
                        let req = {
                            let (lock, cv) = &*q_arc;
                            let mut guard = match lock.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            while guard.is_none() {
                                guard = match cv.wait(guard) {
                                    Ok(g) => g,
                                    Err(_) => return,
                                };
                            }
                            guard.take()
                        };
                        let Some(DecodeRequestMsg::Load {
                            gen,
                            path,
                            raw_sensor_mode,
                            wide_gamut_hdr,
                            rapid_preview,
                            force_full_res,
                            pdf_page,
                            doc_continuous,
                        }) = req
                        else {
                            continue;
                        };
                        if gen_ref.load(Ordering::Acquire) != gen {
                            continue;
                        }
                        fg_flag.store(true, Ordering::Release);
                        set_fg_io_gate(&io_gate, true);
                        let _gate_guard = FgGateGuard { gate: &io_gate };
                        let sent = AtomicBool::new(false);
                        let is_hdd = hdd_ref.load(Ordering::Relaxed);
                        let panic_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            run_decode_job(
                                &eng,
                                &gen_ref,
                                &lut_keys,
                                &io_gate,
                                &wake_ref,
                                is_hdd,
                                gen,
                                &path,
                                raw_sensor_mode,
                                wide_gamut_hdr,
                                rapid_preview,
                                force_full_res,
                                pdf_page,
                                doc_continuous,
                                &res_tx,
                                &sent,
                            );
                        }));
                        if gen_ref.load(Ordering::Acquire) == gen {
                            if panic_res.is_err() || !sent.load(Ordering::Acquire) {
                                let _ = res_tx.send(DecodeResultMsg::Error {
                                    gen,
                                    message: "图像解码未返回有效帧（已自动恢复）".into(),
                                });
                            }
                            fg_flag.store(false, Ordering::Release);
                            fire_wake(&wake_ref);
                        }
                    }
                });
        }

        // 1a2. Hardware-Adaptive Virtualized Continuous-Scroll Page Decoder Pool for PDF / AI / PPTX:
        let doc_page_queue = Arc::new((Mutex::new(VecDeque::<(u64, PathBuf, u32, u32)>::new()), Condvar::new()));
        let (doc_page_res_tx, doc_page_res_rx) = mpsc::channel::<(u64, u32, FrameImage)>();
        let doc_workers = if engine.hardware.is_constrained() { 1 } else { 2 };
        for wid in 0..doc_workers {
            let gen_ref = Arc::clone(&gen_counter);
            let wake_ref = Arc::clone(&wake_cb);
            let q_arc = Arc::clone(&doc_page_queue);
            let res_tx = doc_page_res_tx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("jojiu-doc-page-{wid}"))
                .spawn(move || {
                    loop {
                        let job = {
                            let (lock, cv) = &*q_arc;
                            let mut guard = match lock.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            while guard.is_empty() {
                                guard = match cv.wait(guard) {
                                    Ok(g) => g,
                                    Err(_) => return,
                                };
                            }
                            guard.pop_front()
                        };
                        let Some((gen, path, page_idx, target_edge)) = job else { continue };
                        if gen_ref.load(Ordering::Acquire) != gen {
                            continue;
                        }
                        let ext = path
                            .extension()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        let frame_opt = if ext == "pptx" {
                            jojiu_codec::pptx_dec::decode_pptx_slide(&path, page_idx, target_edge)
                                .ok()
                                .map(|(f, _)| f)
                        } else if ext == "cbz" || ext == "cbr" {
                            jojiu_codec::cbz_dec::decode_cbz_page(&path, page_idx, target_edge)
                                .ok()
                                .map(|(f, _)| f)
                        } else if ext == "cdr" {
                            jojiu_codec::cdr_dec::decode_cdr_page_from_path(&path, page_idx, target_edge)
                                .ok()
                                .map(|(f, _)| f)
                        } else {
                            jojiu_platform::decode_pdf_page_index(&path, page_idx, target_edge).map(
                                |(rgba, w, h, page_count)| FrameImage {
                                    width: w,
                                    height: h,
                                    full_width: w,
                                    full_height: h,
                                    pixels: PixelBuffer::Rgba8(rgba),
                                    color_space: ColorSpaceTag::Srgb,
                                    icc_profile: None,
                                    exif_orientation: 1,
                                    metrics: jojiu_core::FrameMetrics {
                                        format_label: "PDF".into(),
                                        backend_label: "Native OS Vector PDF".into(),
                                        page_count,
                                        source_bits: 8,
                                        ..Default::default()
                                    },
                                },
                            )
                        };
                        if let Some(frame) = frame_opt {
                            if gen_ref.load(Ordering::Acquire) == gen {
                                let _ = res_tx.send((gen, page_idx, frame));
                                fire_wake(&wake_ref);
                            }
                        }
                    }
                });
        }

        // 1b. Single-Slot Background `N+1` Silent Prefetcher (yields completely to Main-First I/O Gate!)
        let (prefetch_tx, prefetch_req_rx) = mpsc::channel::<(u64, PathBuf, bool, bool)>();
        let (prefetch_res_tx, prefetch_rx) = mpsc::channel::<(u64, PrefetchWorkerRes)>();
        {
            let eng = Arc::clone(&engine);
            let gen_ref = Arc::clone(&gen_counter);
            let fg_flag = Arc::clone(&fg_decoding);
            let io_gate = Arc::clone(&fg_io_gate);
            let hdd_ref = Arc::clone(&hdd_flag);
            let wake_ref = Arc::clone(&wake_cb);
            let lut_keys = Arc::clone(&cached_lut_keys);
            let _ = std::thread::Builder::new()
                .name("jojiu-n1-prefetch".into())
                .spawn(move || {
                    while let Ok(mut req) = prefetch_req_rx.recv() {
                        while let Ok(newer) = prefetch_req_rx.try_recv() {
                            req = newer;
                        }
                        let (gen, path, raw_sensor_mode, wide_gamut_hdr) = req;
                        let is_hdd = hdd_ref.load(Ordering::Relaxed);
                        if !eng.hardware.allow_n1_prefetch(is_hdd) {
                            continue;
                        }
                        wait_fg_io_gate(&io_gate, &hdd_ref, eng.hardware.is_constrained());
                        // Yield completely if foreground is busy or user already stepped!
                        if fg_flag.load(Ordering::Acquire) || gen_ref.load(Ordering::Acquire) != gen {
                            continue;
                        }
                        if let Some(res) = run_prefetch_job(
                            &eng,
                            &gen_ref,
                            &lut_keys,
                            gen,
                            &path,
                            raw_sensor_mode,
                            wide_gamut_hdr,
                        ) {
                            if !fg_flag.load(Ordering::Acquire) && gen_ref.load(Ordering::Acquire) == gen {
                                let _ = prefetch_res_tx.send((gen, res));
                                fire_wake(&wake_ref);
                            }
                        }
                    }
                });
        }

        // 2. Background NVMe Lossless 256×256 Tile Reader Worker
        let (tile_req_tx, tile_req_rx) = mpsc::channel::<(u64, Arc<TilePyramid>, TileCoord)>();
        let (tile_res_tx, tile_res_rx) = mpsc::channel::<(u64, TileData)>();
        {
            let gen_ref = Arc::clone(&gen_counter);
            let res_tx = tile_res_tx.clone();
            let _ = std::thread::Builder::new()
                .name("jojiu-tile-loader".into())
                .spawn(move || {
                    while let Ok((gen, pyr, coord)) = tile_req_rx.recv() {
                        if gen_ref.load(Ordering::Acquire) != gen {
                            continue;
                        }
                        if let Ok(tile) = pyr.read_tile(coord) {
                            if gen_ref.load(Ordering::Acquire) == gen {
                                let _ = res_tx.send((gen, tile));
                            }
                        }
                    }
                });
        }

        // 2a. Background World-Locked Multi-Level Giant TIFF / PSB 256×256 Tile-Band Worker:
        // Uses a 1-slot Latest-Viewport Demand mailbox (ZERO FIFO backlog, ZERO inflight_tiles leaks!):
        //   Priority 1: Coarse-level instant full-screen fill (~80–160 ms, zero blurry holes!)
        //   Priority 2: Full-res visible row band (ALL visible columns + ±2 neighbors in ONE LZW pass!)
        //   Priority 3: Idle silent 2×-viewport pre-warm around the screen for 0ms drag!
        let stream_tile_state = Arc::new((
            Mutex::new(StreamTileShared {
                demand: None,
                active_work: None,
                active_cancel: Arc::new(AtomicBool::new(false)),
                cached: HashSet::new(),
                cached_gen: 0,
            }),
            Condvar::new(),
        ));
        let stream_tile_busy = Arc::new(AtomicBool::new(false));
        {
            let eng = Arc::clone(&engine);
            let gen_ref = Arc::clone(&gen_counter);
            let res_tx = tile_res_tx.clone();
            let st_arc = Arc::clone(&stream_tile_state);
            let busy_flag = Arc::clone(&stream_tile_busy);
            let _ = std::thread::Builder::new()
                .name("jojiu-stream-tile".into())
                .spawn(move || {
                    loop {
                        let (vp, job_level, job_ty, tx_list, cancel) = {
                            let (lock, cv) = &*st_arc;
                            let mut guard = match lock.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            loop {
                                let cur_gen = gen_ref.load(Ordering::Acquire);
                                let next_job = guard.demand.as_ref().and_then(|vp| {
                                    if vp.gen != cur_gen {
                                        return None;
                                    }
                                    // Priority 1: Coarse instant full-screen fill (target_level + 1) when >0 visible
                                    // coarse cells have neither coarse nor full-res tiles cached yet!
                                    if vp.target_level <= 2 {
                                        let clvl = (vp.target_level + 1).min(4);
                                        let c_step = 1u32 << clvl;
                                        let c_tile_src = TILE_SIZE.saturating_mul(c_step);
                                        let c_max_tx = vp.full_w.saturating_sub(1) / c_tile_src;
                                        let c_max_ty = vp.full_h.saturating_sub(1) / c_tile_src;
                                        let c_tx0 = (vp.vis_tx0 / 2).min(c_max_tx);
                                        let c_tx1 = (vp.vis_tx1 / 2).min(c_max_tx);
                                        let c_ty0 = (vp.vis_ty0 / 2).min(c_max_ty);
                                        let c_ty1 = (vp.vis_ty1 / 2).min(c_max_ty);
                                        let c_center_ty = (c_ty0 + c_ty1) / 2;
                                        let mut cty_list: Vec<u32> = (c_ty0..=c_ty1).collect();
                                        cty_list.sort_by_key(|&ty| ty.abs_diff(c_center_ty));
                                        for cty in cty_list {
                                            let mut has_uncovered = false;
                                            for ctx in c_tx0..=c_tx1 {
                                                let cc = TileCoord { level: clvl as u32, tx: ctx, ty: cty };
                                                if guard.cached.contains(&cc) {
                                                    continue;
                                                }
                                                let child_ok = (0..2u32).all(|dy| {
                                                    (0..2u32).all(|dx| {
                                                        let tx = ctx * 2 + dx;
                                                        let ty = cty * 2 + dy;
                                                        tx > vp.max_tx
                                                            || ty > vp.max_ty
                                                            || guard.cached.contains(&TileCoord {
                                                                level: vp.target_level as u32,
                                                                tx,
                                                                ty,
                                                            })
                                                    })
                                                });
                                                if !child_ok {
                                                    has_uncovered = true;
                                                    break;
                                                }
                                            }
                                            if has_uncovered {
                                                let (pad_l, pad_r) = if vp.pan_dir_x < 0 {
                                                    (4u32, 1u32)
                                                } else if vp.pan_dir_x > 0 {
                                                    (1u32, 4u32)
                                                } else {
                                                    (3u32, 3u32)
                                                };
                                                let pad0 = c_tx0.saturating_sub(pad_l);
                                                let pad1 = (c_tx1 + pad_r).min(c_max_tx);
                                                let cols: Vec<u32> = (pad0..=pad1)
                                                    .filter(|&ctx| {
                                                        !guard.cached.contains(&TileCoord {
                                                            level: clvl as u32,
                                                            tx: ctx,
                                                            ty: cty,
                                                        })
                                                    })
                                                    .collect();
                                                if !cols.is_empty() {
                                                    return Some((vp.clone(), clvl, cty, cols));
                                                }
                                            }
                                        }
                                    }

                                    // Priority 2: Full-res visible row band with velocity-aware directional lookahead!
                                    // Moving viewport LEFT (`pan_dir_x < 0`): 6 FREE left cols, 0 wasted right cols!
                                    // Moving viewport RIGHT (`pan_dir_x > 0`): 5 ahead right cols in ONE LZW pass!
                                    let center_ty = (vp.vis_ty0 + vp.vis_ty1) / 2;
                                    let mut ty_list: Vec<u32> = (vp.vis_ty0..=vp.vis_ty1).collect();
                                    ty_list.sort_by_key(|&ty| ty.abs_diff(center_ty));
                                    let (p2_l, p2_r) = if vp.pan_dir_x < 0 {
                                        (6u32, 0u32)
                                    } else if vp.pan_dir_x > 0 {
                                        (1u32, 5u32)
                                    } else {
                                        (3u32, 2u32)
                                    };
                                    for ty in ty_list {
                                        let any_vis_missing = (vp.vis_tx0..=vp.vis_tx1).any(|tx| {
                                            !guard.cached.contains(&TileCoord {
                                                level: vp.target_level as u32,
                                                tx,
                                                ty,
                                            })
                                        });
                                        if any_vis_missing {
                                            let pad0 = vp.vis_tx0.saturating_sub(p2_l);
                                            let pad1 = (vp.vis_tx1 + p2_r).min(vp.max_tx);
                                            let cols: Vec<u32> = (pad0..=pad1)
                                                .filter(|&tx| {
                                                    !guard.cached.contains(&TileCoord {
                                                        level: vp.target_level as u32,
                                                        tx,
                                                        ty,
                                                    })
                                                })
                                                .collect();
                                            if !cols.is_empty() {
                                                return Some((vp.clone(), vp.target_level, ty, cols));
                                            }
                                        }
                                    }

                                    // Priority 3: Idle silent 4-direction 2-ring + wide-coarse pre-warm (~4× viewport!)
                                    if !vp.dragging {
                                        let rings: [(u32, u32); 2] = [(5, 1), (9, 2)];
                                        for (rx_pad, ry_pad) in rings {
                                            let ring_ty0 = vp.vis_ty0.saturating_sub(ry_pad);
                                            let ring_ty1 = (vp.vis_ty1 + ry_pad).min(vp.max_ty);
                                            let ring_tx0 = vp.vis_tx0.saturating_sub(rx_pad);
                                            let ring_tx1 = (vp.vis_tx1 + rx_pad).min(vp.max_tx);
                                            let mut rty_list: Vec<u32> = (ring_ty0..=ring_ty1).collect();
                                            rty_list.sort_by_key(|&ty| {
                                                let base = ty.abs_diff(center_ty) * 2;
                                                let dir_bonus = if (vp.pan_dir_y > 0 && ty > center_ty)
                                                    || (vp.pan_dir_y < 0 && ty < center_ty)
                                                {
                                                    0
                                                } else {
                                                    1
                                                };
                                                base + dir_bonus
                                            });
                                            for ty in rty_list {
                                                let cols: Vec<u32> = (ring_tx0..=ring_tx1)
                                                    .filter(|&tx| {
                                                        !guard.cached.contains(&TileCoord {
                                                            level: vp.target_level as u32,
                                                            tx,
                                                            ty,
                                                        })
                                                    })
                                                    .collect();
                                                if !cols.is_empty() {
                                                    return Some((vp.clone(), vp.target_level, ty, cols));
                                                }
                                            }
                                        }
                                        // Wide coarse cushion (±14 coarse cols = ±28 target cols!) so even a 5-screen
                                        // violent flick lands on crisp anti-aliased tiles immediately!
                                        if vp.target_level <= 2 {
                                            let clvl = (vp.target_level + 1).min(4);
                                            let c_step = 1u32 << clvl;
                                            let c_tile_src = TILE_SIZE.saturating_mul(c_step);
                                            let c_max_tx = vp.full_w.saturating_sub(1) / c_tile_src;
                                            let c_max_ty = vp.full_h.saturating_sub(1) / c_tile_src;
                                            let c_tx0 = (vp.vis_tx0 / 2).saturating_sub(14);
                                            let c_tx1 = ((vp.vis_tx1 / 2) + 14).min(c_max_tx);
                                            let c_ty0 = (vp.vis_ty0 / 2).saturating_sub(2);
                                            let c_ty1 = ((vp.vis_ty1 / 2) + 2).min(c_max_ty);
                                            let c_center_ty = ((vp.vis_ty0 + vp.vis_ty1) / 4).min(c_max_ty);
                                            let mut cty_list: Vec<u32> = (c_ty0..=c_ty1).collect();
                                            cty_list.sort_by_key(|&ty| ty.abs_diff(c_center_ty));
                                            for cty in cty_list {
                                                let cols: Vec<u32> = (c_tx0..=c_tx1)
                                                    .filter(|&ctx| {
                                                        !guard.cached.contains(&TileCoord {
                                                            level: clvl as u32,
                                                            tx: ctx,
                                                            ty: cty,
                                                        })
                                                    })
                                                    .collect();
                                                if !cols.is_empty() {
                                                    return Some((vp.clone(), clvl, cty, cols));
                                                }
                                            }
                                        }
                                    }
                                    None
                                });

                                if let Some((vp, lvl, ty, cols)) = next_job {
                                    let min_tx = *cols.first().unwrap_or(&0);
                                    let max_tx = *cols.last().unwrap_or(&0);
                                    let cancel = Arc::new(AtomicBool::new(false));
                                    guard.active_cancel = Arc::clone(&cancel);
                                    guard.active_work = Some((vp.gen, lvl, ty, min_tx, max_tx));
                                    busy_flag.store(true, Ordering::Release);
                                    break (vp, lvl, ty, cols, cancel);
                                }
                                guard.active_work = None;
                                busy_flag.store(false, Ordering::Release);
                                guard = match cv.wait(guard) {
                                    Ok(g) => g,
                                    Err(_) => return,
                                };
                            }
                        };

                        let gen = vp.gen;
                        let path = vp.path;
                        let is_tiff = path
                            .extension()
                            .and_then(|s| s.to_str())
                            .map_or(false, |e| {
                                e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff")
                            });
                        let mut produced: Vec<TileCoord> = Vec::with_capacity(tx_list.len());
                        if is_tiff {
                            if let Ok(slices) = jojiu_codec::tiff_stream::decode_tiff_tile_band_fast(
                                &path,
                                job_level,
                                job_ty,
                                &tx_list,
                                TILE_SIZE,
                                Some(&cancel),
                            ) {
                                if gen_ref.load(Ordering::Acquire) == gen
                                    && !cancel.load(Ordering::Acquire)
                                {
                                    for s in slices {
                                        let coord = TileCoord {
                                            level: job_level as u32,
                                            tx: s.tx,
                                            ty: job_ty,
                                        };
                                        produced.push(coord);
                                        let td = TileData {
                                            coord,
                                            valid_w: s.valid_w,
                                            valid_h: s.valid_h,
                                            format: jojiu_core::PixelFormat::Rgba8,
                                            bytes: s.rgba8_padded,
                                        };
                                        let _ = res_tx.send((gen, td));
                                    }
                                }
                            }
                        } else {
                            let step = 1u32 << job_level.min(6);
                            let tile_src = TILE_SIZE.saturating_mul(step);
                            let y0 = job_ty.saturating_mul(tile_src);
                            if y0 < vp.full_h {
                                let rh = (vp.full_h - y0).min(tile_src).max(1);
                                let tpx = TILE_SIZE as usize;
                                for tx in tx_list {
                                    if gen_ref.load(Ordering::Acquire) != gen
                                        || cancel.load(Ordering::Acquire)
                                    {
                                        break;
                                    }
                                    let x0 = tx.saturating_mul(tile_src);
                                    if x0 >= vp.full_w {
                                        continue;
                                    }
                                    let rw = (vp.full_w - x0).min(tile_src).max(1);
                                    let roi = RectU32 {
                                        x: x0,
                                        y: y0,
                                        width: rw,
                                        height: rh,
                                    };
                                    if let Ok(frame_arc) = eng.load_frame_cancellable(
                                        &path,
                                        Some(TILE_SIZE),
                                        Some(roi),
                                        Some(&cancel),
                                    ) {
                                        if gen_ref.load(Ordering::Acquire) != gen
                                            || cancel.load(Ordering::Acquire)
                                        {
                                            break;
                                        }
                                        let rgba: Vec<u8> = match &frame_arc.pixels {
                                            PixelBuffer::Rgba8(v) => v.clone(),
                                            PixelBuffer::Rgba16(v) => v.iter().map(|&c| (c >> 8) as u8).collect(),
                                            PixelBuffer::RgbaF32(v) => v
                                                .iter()
                                                .map(|&c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
                                                .collect(),
                                        };
                                        let vw = frame_arc.width.min(TILE_SIZE).max(1) as usize;
                                        let vh = frame_arc.height.min(TILE_SIZE).max(1) as usize;
                                        let mut padded = vec![0u8; tpx * tpx * 4];
                                        for y in 0..vh {
                                            let s0 = y * (frame_arc.width as usize) * 4;
                                            let d0 = y * tpx * 4;
                                            let len = vw * 4;
                                            if s0 + len <= rgba.len() {
                                                padded[d0..d0 + len]
                                                    .copy_from_slice(&rgba[s0..s0 + len]);
                                            }
                                            if vw < tpx && vw > 0 {
                                                let lp = [
                                                    padded[d0 + (vw - 1) * 4],
                                                    padded[d0 + (vw - 1) * 4 + 1],
                                                    padded[d0 + (vw - 1) * 4 + 2],
                                                    padded[d0 + (vw - 1) * 4 + 3],
                                                ];
                                                for x in vw..tpx {
                                                    padded[d0 + x * 4..d0 + x * 4 + 4]
                                                        .copy_from_slice(&lp);
                                                }
                                            }
                                        }
                                        if vh < tpx && vh > 0 {
                                            let last = padded[(vh - 1) * tpx * 4..vh * tpx * 4].to_vec();
                                            for y in vh..tpx {
                                                padded[y * tpx * 4..(y + 1) * tpx * 4]
                                                    .copy_from_slice(&last);
                                            }
                                        }
                                        let coord = TileCoord {
                                            level: job_level as u32,
                                            tx,
                                            ty: job_ty,
                                        };
                                        produced.push(coord);
                                        let td = TileData {
                                            coord,
                                            valid_w: vw as u32,
                                            valid_h: vh as u32,
                                            format: jojiu_core::PixelFormat::Rgba8,
                                            bytes: padded,
                                        };
                                        let _ = res_tx.send((gen, td));
                                    }
                                }
                            }
                        }

                        if let Ok(mut guard) = st_arc.0.lock() {
                            if guard.cached_gen == gen {
                                for c in produced {
                                    guard.cached.insert(c);
                                }
                            }
                            guard.active_work = None;
                        }
                    }
                });
        }

        // 2b. Background Giant PSB/BigTIFF + 0-Jaggies Floating-Point SVG & Infinite-Zoom PDF/AI Vector ROI Worker
        // kind: 0 = PSB/BigTIFF raster ROI (2-stage progressive + cooperative cancel!), 1 = PDF/AI vector ROI, 2 = SVG exact vector ROI
        let (psb_roi_tx, psb_roi_req_rx) =
            mpsc::channel::<(u64, PathBuf, RectU32, u32, u8, [f32; 4], u32, u32, Arc<AtomicBool>)>();
        let (psb_roi_res_tx, psb_roi_rx) = mpsc::channel::<(u64, RectU32, Option<[f32; 4]>, FrameImage)>();
        let psb_roi_inflight = Arc::new(AtomicBool::new(false));
        let psb_roi_cancel = Arc::new(AtomicBool::new(false));
        {
            let eng = Arc::clone(&engine);
            let gen_ref = Arc::clone(&gen_counter);
            let roi_busy = Arc::clone(&psb_roi_inflight);
            let wake_ref = Arc::clone(&wake_cb);
            let _ = std::thread::Builder::new()
                .name("jojiu-roi-worker".into())
                .spawn(move || {
                    while let Ok(mut req) = psb_roi_req_rx.recv() {
                        roi_busy.store(true, Ordering::Release);
                        while let Ok(newer) = psb_roi_req_rx.try_recv() {
                            req.8.store(true, Ordering::Release);
                            req = newer;
                        }
                        let (gen, path, roi, pdf_page, kind, roi_norm, out_w, out_h, req_cancel) = req;
                        if gen_ref.load(Ordering::Acquire) != gen || req_cancel.load(Ordering::Acquire) {
                            roi_busy.store(false, Ordering::Release);
                            continue;
                        }
                        if kind == 4 {
                            // Zero-Disk Lossless Raster ROI (`IWICBitmapSource::CopyPixels(&WicRect)`):
                            // Decodes ONLY the zoomed-in viewport rectangle at 100% original lossless pixels
                            // with ZERO `%TEMP%` disk writes and ~6–16 MB peak RAM (safe on 2 GB + HDD)!
                            let edge = out_w.max(out_h).clamp(1024, 2560);
                            if let Some((rgba, w, h, fw, fh)) =
                                jojiu_platform::decode_image_file_roi(&path, roi, edge)
                            {
                                if gen_ref.load(Ordering::Acquire) == gen && !req_cancel.load(Ordering::Acquire) {
                                    let f = FrameImage {
                                        width: w,
                                        height: h,
                                        full_width: fw,
                                        full_height: fh,
                                        pixels: PixelBuffer::Rgba8(rgba),
                                        color_space: ColorSpaceTag::Srgb,
                                        icc_profile: None,
                                        exif_orientation: 1,
                                        metrics: jojiu_core::FrameMetrics {
                                            format_label: "零落盘无损视口 ROI".into(),
                                            backend_label: "Native WIC Zero-Disk ROI".into(),
                                            source_bits: 8,
                                            ..Default::default()
                                        },
                                    };
                                    let _ = psb_roi_res_tx.send((gen, roi, None, f));
                                    fire_wake(&wake_ref);
                                }
                            }
                        } else if kind == 1 {
                            let edge = out_w.max(out_h).clamp(1024, 2560);
                            if let Some((rgba, w, h, page_count)) =
                                jojiu_platform::decode_pdf_page_roi(&path, pdf_page, edge, Some(roi_norm))
                            {
                                if gen_ref.load(Ordering::Acquire) == gen && !req_cancel.load(Ordering::Acquire) {
                                    let f = FrameImage {
                                        width: w,
                                        height: h,
                                        full_width: w,
                                        full_height: h,
                                        pixels: PixelBuffer::Rgba8(rgba),
                                        color_space: ColorSpaceTag::Srgb,
                                        icc_profile: None,
                                        exif_orientation: 1,
                                        metrics: jojiu_core::FrameMetrics {
                                            format_label: "PDF/AI 矢量无损 ROI".into(),
                                            backend_label: "Native OS Vector ROI".into(),
                                            page_count,
                                            source_bits: 8,
                                            ..Default::default()
                                        },
                                    };
                                    let _ = psb_roi_res_tx.send((gen, roi, Some(roi_norm), f));
                                }
                            }
                        } else if kind == 2 {
                            let ext_l = path
                                .extension()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            if ext_l == "dwg" || ext_l == "dxf" {
                                if let Some(f) = jojiu_codec::dwg_dec::rasterize_cad_roi(
                                    &path, roi_norm, out_w, out_h,
                                ) {
                                    if gen_ref.load(Ordering::Acquire) == gen && !req_cancel.load(Ordering::Acquire) {
                                        let _ = psb_roi_res_tx.send((gen, roi, Some(roi_norm), f));
                                    }
                                }
                            } else if ext_l == "cdr" {
                                if let Some(f) = jojiu_codec::cdr_dec::rasterize_cdr_roi(
                                    &path, pdf_page, roi_norm, out_w, out_h,
                                ) {
                                    if gen_ref.load(Ordering::Acquire) == gen && !req_cancel.load(Ordering::Acquire) {
                                        let _ = psb_roi_res_tx.send((gen, roi, Some(roi_norm), f));
                                    }
                                }
                            } else if ext_l == "eps" || ext_l == "ps" {
                                if let Some(f) = jojiu_codec::eps_dec::rasterize_eps_roi(
                                    &path, roi_norm, out_w, out_h,
                                ) {
                                    if gen_ref.load(Ordering::Acquire) == gen && !req_cancel.load(Ordering::Acquire) {
                                        let _ = psb_roi_res_tx.send((gen, roi, Some(roi_norm), f));
                                    }
                                }
                            } else if let Some(f) = jojiu_codec::vector_dec::rasterize_svg_roi_cached(
                                &path, roi_norm, out_w, out_h,
                            ) {
                                if gen_ref.load(Ordering::Acquire) == gen && !req_cancel.load(Ordering::Acquire) {
                                    let _ = psb_roi_res_tx.send((gen, roi, Some(roi_norm), f));
                                }
                            }
                        } else if kind == 3 {
                            // Live-drag / live-zoom ultra-fast 512px draft ROI ONLY (0% overscan, ~40–120 ms!)
                            let draft_edge = out_w.max(out_h).clamp(320, 560);
                            let is_tiff = path
                                .extension()
                                .and_then(|s| s.to_str())
                                .map_or(false, |e| {
                                    e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff")
                                });
                            if is_tiff {
                                if let Ok(draft_frame) = jojiu_codec::tiff_stream::decode_tiff_file_roi_fast(
                                    &path,
                                    draft_edge,
                                    Some(roi),
                                    Some(&req_cancel),
                                ) {
                                    if gen_ref.load(Ordering::Acquire) == gen
                                        && !req_cancel.load(Ordering::Acquire)
                                    {
                                        let _ = psb_roi_res_tx.send((gen, roi, None, draft_frame));
                                    }
                                }
                            } else if let Ok(frame_arc) = eng.load_frame_cancellable(
                                &path,
                                Some(draft_edge),
                                Some(roi),
                                Some(&req_cancel),
                            ) {
                                if gen_ref.load(Ordering::Acquire) == gen
                                    && !req_cancel.load(Ordering::Acquire)
                                {
                                    let f = Arc::try_unwrap(frame_arc).unwrap_or_else(|a| (*a).clone());
                                    let _ = psb_roi_res_tx.send((gen, roi, None, f));
                                }
                            }
                        } else {
                            let full_edge = out_w.max(out_h).clamp(1024, 2048);
                            let is_tiff = path
                                .extension()
                                .and_then(|s| s.to_str())
                                .map_or(false, |e| {
                                    e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff")
                                });
                            let mut handled_fast = false;
                            if is_tiff {
                                // Stage 1: Instant Fast Draft (512px) when zoomed out over a wide ROI
                                // so blurry pixels clear in ~50–120 ms before full-res completes!
                                let need_draft = roi.width.max(roi.height) > 1024;
                                if need_draft {
                                    match jojiu_codec::tiff_stream::decode_tiff_file_roi_fast(
                                        &path,
                                        512,
                                        Some(roi),
                                        Some(&req_cancel),
                                    ) {
                                        Ok(draft_frame) => {
                                            handled_fast = true;
                                            if gen_ref.load(Ordering::Acquire) == gen
                                                && !req_cancel.load(Ordering::Acquire)
                                            {
                                                let _ = psb_roi_res_tx.send((gen, roi, None, draft_frame));
                                            }
                                        }
                                        Err(jojiu_core::CodecError::Cancelled) => {
                                            handled_fast = true;
                                        }
                                        Err(_) => {}
                                    }
                                }
                                // Stage 2: Crisp native ROI (reuses Stage 1 cached strips & warm mmap!)
                                if gen_ref.load(Ordering::Acquire) == gen
                                    && !req_cancel.load(Ordering::Acquire)
                                {
                                    match jojiu_codec::tiff_stream::decode_tiff_file_roi_fast(
                                        &path,
                                        full_edge,
                                        Some(roi),
                                        Some(&req_cancel),
                                    ) {
                                        Ok(full_frame) => {
                                            handled_fast = true;
                                            if gen_ref.load(Ordering::Acquire) == gen
                                                && !req_cancel.load(Ordering::Acquire)
                                            {
                                                let _ = psb_roi_res_tx.send((gen, roi, None, full_frame));
                                            }
                                        }
                                        Err(jojiu_core::CodecError::Cancelled) => {
                                            handled_fast = true;
                                        }
                                        Err(_) => {}
                                    }
                                }
                            }
                            if !handled_fast
                                && gen_ref.load(Ordering::Acquire) == gen
                                && !req_cancel.load(Ordering::Acquire)
                            {
                                if let Ok(frame_arc) = eng.load_frame_cancellable(
                                    &path,
                                    Some(full_edge),
                                    Some(roi),
                                    Some(&req_cancel),
                                ) {
                                    if gen_ref.load(Ordering::Acquire) == gen
                                        && !req_cancel.load(Ordering::Acquire)
                                    {
                                        let f = Arc::try_unwrap(frame_arc).unwrap_or_else(|a| (*a).clone());
                                        let _ = psb_roi_res_tx.send((gen, roi, None, f));
                                    }
                                }
                            }
                        }
                        roi_busy.store(false, Ordering::Release);
                        fire_wake(&wake_ref);
                    }
                });
        }

        // 3. Hardware-Adaptive Decoupled Filmstrip Thumbnail Pools (strict Main-First I/O Gate!):
        //    - On HDD / <= 2 GB RAM / <= 2-core: strictly 1 sequential image worker (ZERO HDD seek thrashing!)
        //    - On SSD multi-core: up to 2–4 concurrent workers for instant filmstrip population!
        let thumb_queue = Arc::new((Mutex::new(VecDeque::<(usize, PathBuf)>::new()), Condvar::new()));
        let video_thumb_queue = Arc::new((Mutex::new(VecDeque::<(usize, PathBuf)>::new()), Condvar::new()));
        let thumb_3d_colors: Arc<Mutex<HashMap<PathBuf, ([u8; 3], [u8; 3])>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let (thumb_res_tx, thumb_res_rx) =
            mpsc::channel::<(usize, u32, u32, Vec<u8>, Option<Vec<Vec<u8>>>)>();
        let max_thumb_workers = engine.hardware.thumb_worker_count(false);
        for wid in 0..max_thumb_workers {
            let eng = Arc::clone(&engine);
            let q_arc = Arc::clone(&thumb_queue);
            let col_arc = Arc::clone(&thumb_3d_colors);
            let io_gate = Arc::clone(&fg_io_gate);
            let hdd_ref = Arc::clone(&hdd_flag);
            let wake_ref = Arc::clone(&wake_cb);
            let res_tx = thumb_res_tx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("jojiu-thumb-w{wid}"))
                .spawn(move || {
                    loop {
                        // On HDD, strictly only worker #0 reads sequentially so HDD seek heads never thrash!
                        let job = {
                            let (lock, cv) = &*q_arc;
                            let mut guard = match lock.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            loop {
                                if wid > 0 && hdd_ref.load(Ordering::Relaxed) {
                                    let Ok((g, _)) = cv.wait_timeout(guard, Duration::from_millis(250)) else {
                                        return;
                                    };
                                    guard = g;
                                    continue;
                                }
                                if !guard.is_empty() {
                                    break guard.pop_front();
                                }
                                guard = match cv.wait(guard) {
                                    Ok(g) => g,
                                    Err(_) => return,
                                };
                            }
                        };
                        let Some((idx, path)) = job else { continue };
                        let is_hdd = hdd_ref.load(Ordering::Relaxed);
                        wait_fg_io_gate(&io_gate, &hdd_ref, eng.hardware.is_constrained());
                        let ext_low = path
                            .extension()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if Model3dCtrl::is_supported_ext(&ext_low) {
                            let custom_col = col_arc.lock().ok().and_then(|g| g.get(&path).copied());
                            // Constrained / HDD PCs render 1 crisp static frame instead of 24-frame turntable!
                            let n_frames = if eng.hardware.allow_3d_spin_thumbs(is_hdd) { 24 } else { 1 };
                            let edge = if n_frames == 1 { 180 } else { 128 };
                            if let Some((w, h, frames)) =
                                jojiu_codec::mesh3d_dec::render_mesh3d_spin_frames_with_color(
                                    &path,
                                    &ext_low.to_ascii_uppercase(),
                                    edge,
                                    n_frames,
                                    custom_col,
                                )
                            {
                                if let Some(first) = frames.first().cloned() {
                                    let spin_opt = if frames.len() > 1 { Some(frames) } else { None };
                                    let _ = res_tx.send((idx, w, h, first, spin_opt));
                                    fire_wake(&wake_ref);
                                    continue;
                                }
                            }
                        }
                        if let Ok((w, h, rgba)) = eng.load_thumbnail_rgba8(&path, 240) {
                            let _ = res_tx.send((idx, w, h, rgba, None));
                            fire_wake(&wake_ref);
                        }
                    }
                });
        }
        // Dedicated video-only thumbnail worker (respects Main-First I/O Gate & safe working-set policy!)
        {
            let eng = Arc::clone(&engine);
            let vq_arc = Arc::clone(&video_thumb_queue);
            let io_gate = Arc::clone(&fg_io_gate);
            let hdd_ref = Arc::clone(&hdd_flag);
            let wake_ref = Arc::clone(&wake_cb);
            let res_tx = thumb_res_tx.clone();
            let _ = std::thread::Builder::new()
                .name("jojiu-thumb-video".into())
                .spawn(move || {
                    let mut count = 0u32;
                    loop {
                        let job = {
                            let (lock, cv) = &*vq_arc;
                            let mut guard = match lock.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            while guard.is_empty() {
                                guard = match cv.wait(guard) {
                                    Ok(g) => g,
                                    Err(_) => return,
                                };
                            }
                            guard.pop_front()
                        };
                        let Some((idx, path)) = job else { continue };
                        let is_hdd = hdd_ref.load(Ordering::Relaxed);
                        wait_fg_io_gate(&io_gate, &hdd_ref, eng.hardware.is_constrained());
                        if let Ok((w, h, rgba)) = eng.load_thumbnail_rgba8(&path, 200) {
                            let _ = res_tx.send((idx, w, h, rgba, None));
                            fire_wake(&wake_ref);
                            count = count.wrapping_add(1);
                            if count % 6 == 0 && eng.hardware.allow_auto_working_set_trim(is_hdd) {
                                jojiu_platform::trim_os_working_set();
                            }
                        }
                    }
                });
        }

        let (anim_req_tx, anim_req_rx) = mpsc::channel::<(u64, PathBuf)>();
        let (anim_res_tx, anim_res_rx) =
            mpsc::channel::<(u64, PathBuf, String, Vec<(u32, u32, Arc<Vec<u8>>, u32)>)>();
        {
            let gen_ref = Arc::clone(&gen_counter);
            let io_gate = Arc::clone(&fg_io_gate);
            let hdd_ref = Arc::clone(&hdd_flag);
            let wake_ref = Arc::clone(&wake_cb);
            let is_constrained = engine.hardware.is_constrained();
            let ultra_low_ram = engine.hardware.ultra_low_ram;
            let low_ram_mode = engine.hardware.low_ram_mode;
            let _ = std::thread::Builder::new()
                .name("jojiu-anim".into())
                .spawn(move || {
                    while let Ok(mut job) = anim_req_rx.recv() {
                        // Drain queued requests so rapid scrubbing only decodes the latest animation
                        while let Ok(newer) = anim_req_rx.try_recv() {
                            job = newer;
                        }
                        let (gen, path) = job;
                        wait_fg_io_gate(&io_gate, &hdd_ref, is_constrained);
                        if gen_ref.load(Ordering::Acquire) != gen {
                            continue;
                        }
                        // Skip huge files (> 64 MB) to keep RAM bounded
                        let file_len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                        if file_len < 16 || file_len > 64 * 1024 * 1024 {
                            continue;
                        }
                        // Fast-path skip static PNGs without reading the whole file (check `acTL` in first 64 KB)
                        let ext_l = path
                            .extension()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if ext_l == "png" {
                            use std::io::Read;
                            let mut head = vec![0u8; (file_len as usize).min(65536)];
                            let has_actl = std::fs::File::open(&path)
                                .and_then(|mut f| f.read(&mut head))
                                .map(|n| head[..n].windows(4).any(|w| w == b"acTL"))
                                .unwrap_or(false);
                            if !has_actl {
                                continue;
                            }
                        }
                        let Ok(bytes) = std::fs::read(&path) else {
                            continue;
                        };
                        if gen_ref.load(Ordering::Acquire) != gen {
                            continue;
                        }
                        let fmt = jojiu_codec::io::detect_format(&path, &bytes);
                        let anim_budget = if ultra_low_ram {
                            20 * 1024 * 1024
                        } else if low_ram_mode {
                            64 * 1024 * 1024
                        } else {
                            192 * 1024 * 1024
                        };
                        let anim_max_frames = if ultra_low_ram { 120 } else { 600 };
                        if let Ok(Some(seq)) =
                            jojiu_codec::anim_dec::decode_animation_or_multipage_budgeted(
                                &bytes,
                                fmt,
                                Some(&path),
                                anim_max_frames,
                                anim_budget,
                            )
                        {
                            if !seq.is_multipage
                                && seq.frames.len() > 1
                                && gen_ref.load(Ordering::Acquire) == gen
                            {
                                let frames: Vec<(u32, u32, Arc<Vec<u8>>, u32)> = seq
                                    .frames
                                    .into_iter()
                                    .map(|f| (f.width, f.height, Arc::new(f.rgba), f.delay_ms))
                                    .collect();
                                let _ = anim_res_tx.send((gen, path, seq.label, frames));
                                fire_wake(&wake_ref);
                            }
                        }
                    }
                });
        }

        let prefs = load_prefs();
        let ratings = load_ratings();
        // Ultra-compact 800×600 display adaptation: auto-collapse right Inspector when viewport < 960 DIP
        // so minimum-spec Win10/Tiny11 800×600 monitors keep >85% canvas area for the photo!
        let init_show_inspector = if win_w < 960.0 { false } else { prefs.show_inspector };

        let mut init_model3d = Model3dCtrl::default();
        init_model3d.show_heatbed = prefs.model3d_show_heatbed;
        init_model3d.wireframe = prefs.model3d_wireframe;
        let mut init_video = VideoCtrl::default();
        init_video.volume = prefs.video_volume.clamp(0.0, 1.0);
        init_video.muted = prefs.video_muted;
        let init_scope_channel = match prefs.scope_channel {
            1 => ScopeChannel::Red,
            2 => ScopeChannel::Green,
            3 => ScopeChannel::Blue,
            4 => ScopeChannel::Luma,
            _ => ScopeChannel::Rgb,
        };
        let init_false_color = match prefs.false_color {
            1 => FalseColorMode::IreLuma,
            2 => FalseColorMode::MaxChannel,
            3 => FalseColorMode::RgbAverage,
            4 => FalseColorMode::Zebra95,
            5 => FalseColorMode::ClippingOnly,
            _ => FalseColorMode::Off,
        };
        let init_doc_view_mode = if prefs.doc_view_mode == 1 {
            DocViewMode::ContinuousScroll
        } else {
            DocViewMode::SinglePage
        };
        let init_pano_coverage = match prefs.pano_coverage {
            0 => PanoCoverage::Deg180,
            1 => PanoCoverage::Deg270,
            3 => PanoCoverage::Deg720,
            _ => PanoCoverage::Deg360,
        };

        Self {
            engine,
            win_w,
            win_h,
            dpi_scale,
            ui_scale: prefs.ui_scale,
            quit_requested: false,
            appearance: prefs.appearance,
            canvas_bg: prefs.canvas_bg,
            high_contrast: prefs.high_contrast,
            lang: prefs.lang,
            show_filmstrip: prefs.show_filmstrip,
            filmstrip_height: prefs.filmstrip_height.clamp(58.0, 260.0),
            show_inspector: init_show_inspector,
            inspector_width_pref: prefs.inspector_width_pref.clamp(256.0, 420.0),
            color_mgmt_collapsed: prefs.color_mgmt_collapsed,
            insp_show_scope: prefs.insp_show_scope,
            insp_show_fc: prefs.insp_show_fc,
            insp_show_cm: prefs.insp_show_cm,
            insp_show_params: prefs.insp_show_params,
            insp_show_footer: prefs.insp_show_footer,
            show_status_bar: prefs.show_status_bar,
            toolbar_collapsed: prefs.toolbar_collapsed,
            toolbar_toggle_alpha: 0.0,
            nav_tab_alpha: 0.0,
            status_tab_alpha: 0.0,
            settings_alpha: 0.0,
            inspector_alpha: if init_show_inspector { 1.0 } else { 0.0 },
            filmstrip_alpha: if prefs.show_filmstrip { 1.0 } else { 0.0 },
            status_bar_alpha: if prefs.show_status_bar { 1.0 } else { 0.0 },
            zoom_menu_alpha: 0.0,
            pano_menu_alpha: 0.0,
            fc_menu_alpha: 0.0,
            settings_lang_open: false,
            settings_lang_alpha: 0.0,
            doc_view_menu_alpha: 0.0,
            context_menu_alpha: 0.0,
            last_context_menu: None,
            settings_offset_x: 0.0,
            settings_offset_y: 0.0,
            dragging_settings: false,
            settings_drag_rect: None,
            zoom_input_active: false,
            zoom_input_text: String::new(),
            zoom_input_fresh: false,
            zoom_pill_rect: None,
            slideshow_input_active: false,
            slideshow_input_text: String::new(),
            slideshow_input_fresh: false,
            slideshow_input_rect: None,
            input_caret_epoch: Instant::now(),
            input_caret_last_on: true,
            image_assoc_enabled: prefs.image_assoc_enabled,
            assoc_images: prefs.assoc_images,
            assoc_raw: prefs.assoc_raw,
            assoc_video: prefs.assoc_video,
            assoc_docs_3d: prefs.assoc_docs_3d,
            show_top_ram: prefs.show_top_ram,
            show_top_slideshow: prefs.show_top_slideshow,
            single_key_shortcuts: prefs.single_key_shortcuts,
            dropped_only: prefs.dropped_only,
            include_subfolders: prefs.include_subfolders,
            current_root_dir: None,
            thumb_3d_auto_rotate: prefs.thumb_3d_auto_rotate,
            global_fade_enabled: prefs.global_fade_enabled,
            canvas_fade_alpha: 1.0,
            slideshow_fade_phase: 0,
            show_zoom_menu: false,
            show_pano_menu: false,
            show_theme_menu: false,
            show_lang_menu: false,
            show_fc_menu: false,
            show_app_menu: false,
            show_image_info: false,
            show_shortcuts: false,
            show_assoc_guide: false,
            show_about: false,
            show_oss_notices: false,
            lang_scroll_y: 0.0,
            lang_max_scroll: 0.0,
            image_info_scroll_y: 0.0,
            image_info_max_scroll: 0.0,
            oss_scroll_y: 0.0,
            oss_max_scroll: 0.0,
            about_desc_scroll_y: 0.0,
            about_desc_max_scroll: 0.0,
            inspector_scroll_y: 0.0,
            inspector_max_scroll: 0.0,
            toast: None,
            entries: Vec::new(),
            dropped_paths: HashSet::new(),
            removed_undo: Vec::new(),
            last_removed_at: None,
            ratings,
            filtered_indices: Vec::new(),
            filter_cat: FilterCat::All,
            selected_entry: None,
            selected_entries: HashSet::new(),
            selection_anchor: None,
            filmstrip_scroll_x: 0.0,
            dragging_strip_scroll: false,
            strip_scroll_grab_dx: 0.0,
            strip_scroll_track: None,
            active_meta: None,
            active_pyramid: None,
            raw_sensor_mode: prefs.raw_sensor_mode,
            loading_label: None,
            loading_started_at: None,
            error_banner: None,
            zoom_fit: true,
            zoom: 1.0,
            dblclick_rel_zoom: prefs.dblclick_rel_zoom.clamp(1.25, 100.0),
            pan_x: 0.0,
            pan_y: 0.0,
            pan_dir_x: 0,
            pan_dir_y: 0,
            zoom_anim: None,
            rot90: 0,
            flip_h: false,
            flip_v: false,
            pano_mode: PanoMode::Off,
            pano_coverage: init_pano_coverage,
            pano_yaw: 0.0,
            pano_pitch: 0.0,
            pano_fov_deg: 78.0,
            pano_fov_target: 78.0,
            pano_auto_dir: (0, 0),
            pano_auto_speed: 0.08,
            pano_speed_text: "0.08".into(),
            pano_speed_focused: false,
            pano_hud_collapsed: false,
            pano_hud_alpha: 1.0,
            model3d: init_model3d,
            video: init_video,
            markdown: MarkdownViewCtrl::default(),
            video_export_rx: None,
            video_hwnd: None,
            video_show_filmstrip: false,
            video_freeze_tex: false,
            last_video_nav_at: Instant::now() - Duration::from_secs(10),
            slideshow_active: false,
            slideshow_interval_sec: prefs.slideshow_interval_sec.clamp(0.0, 10.0),
            playback_last_step: Instant::now(),
            pdf_page: 0,
            pdf_total_pages: 0,
            doc_view_mode: init_doc_view_mode,
            doc_scroll_y: 0.0,
            doc_width_zoom: 1.0,
            show_doc_view_menu: false,
            reading_saved_panels: None,
            context_menu: None,
            dragging_scrollbar: None,
            dragging_strip_resize: false,
            dragging_insp_resize: false,
            strip_resize_grip: None,
            insp_resize_grip: None,
            scroll_tracks: Vec::with_capacity(8),
            strip_card_rects: Vec::with_capacity(24),
            dragging_3d_pan: false,
            last_step_at: Instant::now() - Duration::from_secs(10),
            last_step_dir: 1,
            rapid_scrub_deadline: None,
            rapid_pending_full: false,
            thumb_rgba_cache: HashMap::new(),
            win_placement: (prefs.win_x, prefs.win_y, prefs.win_w, prefs.win_h, prefs.win_maximized),
            scope: ScopeData::default(),
            scope_channel: init_scope_channel,
            scope_waveform: prefs.scope_waveform,
            last_scope_rgba: None,
            false_color: init_false_color,
            clip_shadow_pinned: prefs.clip_shadow,
            clip_highlight_pinned: prefs.clip_highlight,
            clip_shadow_hover: false,
            clip_highlight_hover: false,
            clip_shadow_rect: None,
            clip_highlight_rect: None,
            arrow_left_alpha: 0.0,
            arrow_right_alpha: 0.0,
            help_btn_alpha: 0.0,
            last_fade_tick: Instant::now(),
            last_hover_sig: 0,
            mouse_x: 0.0,
            mouse_y: 0.0,
            dragging_canvas: false,
            dragging_nav: false,
            nav_grab_dx: 0.0,
            nav_grab_dy: 0.0,
            last_drag_x: 0.0,
            last_drag_y: 0.0,
            hit_regions: Vec::with_capacity(128),
            nav_box_rect: None,
            nav_img_rect: None,
            nav_collapsed: prefs.nav_collapsed,
            nav_alpha: if prefs.nav_collapsed { 0.0 } else { 1.0 },
            gen_counter,
            fg_decoding,
            fg_io_gate,
            hdd_flag,
            current_on_hdd: false,
            wake_cb,
            folder_scan_gen,
            folder_scan_tx,
            folder_scan_rx,
            last_motion_at: Instant::now() - Duration::from_secs(1),
            motion_settle_pending: false,
            cached_lut_keys,
            decode_queue,
            decode_rx,
            doc_page_queue,
            doc_page_res_rx,
            doc_loaded_pages: VecDeque::new(),
            doc_loaded_set: HashSet::new(),
            doc_inflight_pages: HashSet::new(),
            prefetch_tx,
            prefetch_rx,
            slide_cache: HashMap::new(),
            slide_cache_lru: VecDeque::new(),
            next_cache_slot_id: 1,
            active_color_tx: GpuColorTransform::Identity,
            prefetch_requested_for: None,
            prefetch_suppressed_after_trim: false,
            last_fg_settled_at: Instant::now(),
            tile_req_tx,
            stream_tile_state,
            stream_tile_busy,
            tile_res_rx,
            psb_roi_tx,
            psb_roi_rx,
            psb_roi_inflight,
            psb_roi_cancel,
            last_psb_roi: None,
            last_psb_roi_is_draft: false,
            last_vector_roi_meta: None,
            last_psb_req_at: Instant::now() - Duration::from_secs(1),
            thumb_queue,
            video_thumb_queue,
            thumb_res_rx,
            loaded_thumbs: VecDeque::new(),
            loaded_thumb_set: HashSet::new(),
            thumb_dims: HashMap::new(),
            thumb_3d_spin: HashMap::new(),
            thumb_3d_colors,
            thumb_3d_anim_tick: Instant::now(),
            thumb_3d_anim_step: 0,
            inflight_thumbs: HashSet::new(),
            gpu_tile_lru: VecDeque::new(),
            gpu_tile_set: HashSet::new(),
            inflight_tiles: HashSet::new(),
            pending_gpu_ops: {
                let mut ops = Vec::new();
                // Embed compact 128x128 PNG App Icon Logo (`ico/about_logo_128.png`) & Donate QRs cross-platform for the About modal!
                for (tid, bytes) in [
                    (crate::about_oss::THUMB_ID_APP_LOGO, include_bytes!("../../ico/about_logo_128.png").as_slice()),
                    (crate::about_oss::THUMB_ID_DONATE_QR1, include_bytes!("../../ico/wx.png").as_slice()),
                    (crate::about_oss::THUMB_ID_DONATE_QR2, include_bytes!("../../ico/zfb.png").as_slice()),
                ] {
                    if let Ok(frame) = jojiu_codec::image_dec::decode_standard_image_scaled(
                        bytes,
                        jojiu_core::MediaFormat::Png,
                        false,
                        256,
                    ) {
                        if let PixelBuffer::Rgba8(rgba) = frame.pixels {
                            ops.push(GpuUploadOp::UploadThumb {
                                id: tid,
                                w: frame.width,
                                h: frame.height,
                                rgba,
                            });
                        }
                    }
                }
                ops
            },
            dirty: true,
            wide_gamut_hdr,
            last_status_tick: Instant::now(),
            last_reported_ram_mb: -1.0,
            auto_pano_armed: false,
            auto_pano_active: false,
            open_dialog_rx: None,
            use_detached_modals: false,
            use_gpu_mesh3d: false,
            use_gpu_cad: true,
            active_gpu_cad: false,
            active_gpu_vector2d: false,
            anim_frames: Vec::new(),
            anim_idx: 0,
            anim_playing: false,
            anim_last_tick: Instant::now(),
            anim_req_tx,
            anim_res_rx,
            modal_hit_regions: Vec::new(),
            modal_scroll_tracks: Vec::new(),
            modal_mouse_x: -1.0,
            modal_mouse_y: -1.0,
            dragging_modal_scrollbar: None,
        }
    }

    /// Resolve the current calibrated studio palette (`UiAppearance` + `CanvasBgPreset` + `high_contrast`).
    pub fn palette(&self) -> ViewerPalette {
        ViewerPalette::resolve(self.appearance, self.canvas_bg, self.high_contrast)
    }

    pub fn set_client_physical_size(&mut self, width: u32, height: u32, dpi_scale: f32) {
        self.dpi_scale = dpi_scale.max(0.5);
        let eff = (self.dpi_scale * self.ui_scale).max(0.5);
        self.win_w = (width as f32 / eff).max(320.0);
        self.win_h = (height as f32 / eff).max(240.0);
        self.dirty = true;
    }

    pub fn persist_prefs(&self) {
        let scope_channel = match self.scope_channel {
            ScopeChannel::Rgb => 0,
            ScopeChannel::Red => 1,
            ScopeChannel::Green => 2,
            ScopeChannel::Blue => 3,
            ScopeChannel::Luma => 4,
        };
        let false_color = match self.false_color {
            FalseColorMode::Off => 0,
            FalseColorMode::IreLuma => 1,
            FalseColorMode::MaxChannel => 2,
            FalseColorMode::RgbAverage => 3,
            FalseColorMode::Zebra95 => 4,
            FalseColorMode::ClippingOnly => 5,
        };
        let doc_view_mode = if self.doc_view_mode == DocViewMode::ContinuousScroll {
            1
        } else {
            0
        };
        let pano_coverage = match self.pano_coverage {
            PanoCoverage::Deg180 => 0,
            PanoCoverage::Deg270 => 1,
            PanoCoverage::Deg360 => 2,
            PanoCoverage::Deg720 => 3,
        };
        save_prefs(&ViewerPrefs {
            lang: self.lang,
            appearance: self.appearance,
            canvas_bg: self.canvas_bg,
            high_contrast: self.high_contrast,
            ui_scale: self.ui_scale,
            show_inspector: self.show_inspector,
            inspector_width_pref: self.inspector_width_pref,
            color_mgmt_collapsed: self.color_mgmt_collapsed,
            insp_show_scope: self.insp_show_scope,
            insp_show_fc: self.insp_show_fc,
            insp_show_cm: self.insp_show_cm,
            insp_show_params: self.insp_show_params,
            insp_show_footer: self.insp_show_footer,
            show_filmstrip: self.show_filmstrip,
            show_status_bar: self.show_status_bar,
            toolbar_collapsed: self.toolbar_collapsed,
            nav_collapsed: self.nav_collapsed,
            filmstrip_height: self.filmstrip_height,
            dblclick_rel_zoom: self.dblclick_rel_zoom,
            image_assoc_enabled: self.assoc_images || self.assoc_raw || self.assoc_video || self.assoc_docs_3d,
            assoc_images: self.assoc_images,
            assoc_raw: self.assoc_raw,
            assoc_video: self.assoc_video,
            assoc_docs_3d: self.assoc_docs_3d,
            show_top_ram: self.show_top_ram,
            show_top_slideshow: self.show_top_slideshow,
            single_key_shortcuts: self.single_key_shortcuts,
            dropped_only: self.dropped_only,
            include_subfolders: self.include_subfolders,
            raw_sensor_mode: self.raw_sensor_mode,
            scope_channel,
            scope_waveform: self.scope_waveform,
            clip_shadow: self.clip_shadow_pinned,
            clip_highlight: self.clip_highlight_pinned,
            false_color,
            doc_view_mode,
            pano_coverage,
            video_volume: self.video.volume,
            video_muted: self.video.muted,
            model3d_show_heatbed: self.model3d.show_heatbed,
            model3d_wireframe: self.model3d.wireframe,
            thumb_3d_auto_rotate: self.thumb_3d_auto_rotate,
            global_fade_enabled: self.global_fade_enabled,
            slideshow_interval_sec: self.slideshow_interval_sec.clamp(0.0, 10.0),
            win_x: self.win_placement.0,
            win_y: self.win_placement.1,
            win_w: self.win_placement.2,
            win_h: self.win_placement.3,
            win_maximized: self.win_placement.4,
        });
    }

    /// Top toolbar logical height (`46px` when expanded, `0px` when collapsed via top-center pill).
    pub fn toolbar_height(&self) -> f32 {
        if self.toolbar_collapsed { 0.0 } else { 46.0 }
    }

    /// Bottom status bar logical height (`26px` when expanded, `0px` when hidden via bottom-left micro triangle).
    pub fn status_bar_height(&self) -> f32 {
        if self.show_status_bar { 26.0 } else { 0.0 }
    }

    /// Adaptive & user-resizable Inspector width (draggable `256..420px`, capped to <= 38% of window width).
    pub fn inspector_width(&self) -> f32 {
        let max_w = (self.win_w * 0.38).clamp(256.0, 420.0);
        self.inspector_width_pref.clamp(256.0, max_w)
    }

    /// Desired native OS cursor icon based on active drag/hover resize grips.
    pub fn desired_cursor(&self) -> CursorIcon {
        if self.dragging_strip_resize
            || self.strip_resize_grip.map_or(false, |r| r.contains(self.mouse_x, self.mouse_y))
        {
            return CursorIcon::ResizeNS;
        }
        if self.dragging_insp_resize
            || self.insp_resize_grip.map_or(false, |r| r.contains(self.mouse_x, self.mouse_y))
        {
            return CursorIcon::ResizeEW;
        }
        CursorIcon::Default
    }

    /// Lightroom-style adaptive Filmstrip height (smoothly draggable 58..260px, capped <= 36% of window).
    pub fn effective_filmstrip_height(&self) -> f32 {
        let max_h = (self.win_h * 0.36).clamp(58.0, 260.0);
        self.filmstrip_height.clamp(58.0, max_h)
    }

    /// Whether the bottom filmstrip panel should be visible (shown even when empty on startup!).
    pub fn is_filmstrip_visible(&self) -> bool {
        self.show_filmstrip
            && self.pano_mode == PanoMode::Off
            && (self.video.player.is_none() || self.video_show_filmstrip)
    }

    /// Bitmask passed to `image_display.wgsl` (`bit0 = shadow clip, bit1 = highlight clip`),
    /// completely decoupled from False Color (`伪色`).
    pub fn active_clip_flags(&self) -> u32 {
        let mut f = 0u32;
        if self.clip_shadow_pinned || self.clip_shadow_hover {
            f |= 1;
        }
        if self.clip_highlight_pinned || self.clip_highlight_hover {
            f |= 2;
        }
        f
    }

    /// Lightroom-style dynamic filmstrip card dimensions:
    /// Shrinks smoothly down to sleek 26px ultra-compact cards and scales smoothly up to 214px large cards!
    pub fn filmstrip_card_metrics(&self) -> (f32, f32, f32) {
        let strip_h = self.effective_filmstrip_height();
        let compact = strip_h < 82.0;
        let top_hdr = if compact { 23.0 } else { 28.0 };
        let lane = if compact { 9.0 } else { 14.0 };
        let card_h = (strip_h - top_hdr - lane - 2.0).clamp(24.0, 214.0);
        let card_w = (card_h * 1.28).clamp(38.0, 268.0);
        let card_step = card_w + space::TIGHT;
        (card_w, card_h, card_step)
    }

    /// Called immediately after `GpuUploadOp::RefreshDisplayColorState` re-probes live Windows OS
    /// Monitor ICC (`Default.icm` <-> `CalibratedDisplayPro`) and Windows OS HDR On/Off swapchain state.
    pub fn on_display_color_refreshed(
        &mut self,
        new_cap: jojiu_render::SwapchainCapability,
        swapchain_changed: bool,
        icc_name: &str,
        display_max_nits: f32,
        monitor_bits: u32,
    ) {
        let new_hdr = matches!(
            new_cap,
            jojiu_render::SwapchainCapability::True16BitScRgbHdr
                | jojiu_render::SwapchainCapability::MacOs16BitEdrDisplayP3
        );
        self.wide_gamut_hdr = new_hdr;
        self.video.system_hdr_display = new_hdr;
        self.video.display_max_nits = display_max_nits;
        self.video.monitor_bits = monitor_bits;
        if let Ok(mut keys) = self.cached_lut_keys.lock() {
            keys.clear();
        }
        // If Windows HDR toggled ON <-> OFF live, D2D thumb bitmaps were flushed (f16 scRGB <-> u8 sRGB);
        // re-upload app logo, scope, navigator, and re-queue visible filmstrip thumbnails cleanly!
        if swapchain_changed {
            for (tid, bytes) in [
                (crate::about_oss::THUMB_ID_APP_LOGO, include_bytes!("../../ico/about_logo_128.png").as_slice()),
                (crate::about_oss::THUMB_ID_DONATE_QR1, include_bytes!("../../ico/wx.png").as_slice()),
                (crate::about_oss::THUMB_ID_DONATE_QR2, include_bytes!("../../ico/zfb.png").as_slice()),
            ] {
                if let Ok(frame) = jojiu_codec::image_dec::decode_standard_image_scaled(
                    bytes,
                    jojiu_core::MediaFormat::Png,
                    false,
                    256,
                ) {
                    if let PixelBuffer::Rgba8(rgba) = frame.pixels {
                        self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                            id: tid,
                            w: frame.width,
                            h: frame.height,
                            rgba,
                        });
                    }
                }
            }
            if let Some((nw, nh, ref nrgba)) = self.last_scope_rgba {
                self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                    id: THUMB_ID_NAV,
                    w: nw,
                    h: nh,
                    rgba: nrgba.clone(),
                });
            }
            for (tid, mw, mh, mrgba) in self.markdown.collect_gpu_uploads() {
                self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                    id: tid,
                    w: mw,
                    h: mh,
                    rgba: mrgba,
                });
            }
            let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
            self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                id: THUMB_ID_SCOPE,
                w: sw,
                h: sh,
                rgba: srgba,
            });
            self.loaded_thumbs.clear();
            self.loaded_thumb_set.clear();
            self.inflight_thumbs.clear();
        }
        // Update live video or image color transform immediately with the newly detected OS ICC & HDR state!
        if self.video.player.is_some() {
            if self.video.source_is_hdr && new_hdr {
                self.video.hdr_mode = true;
            } else if !new_hdr {
                self.video.hdr_mode = false;
            }
            if self.video.embedded_gpu {
                self.capture_video_freeze_frame();
                self.video.reopen_embedded_full();
            } else if let Some(mpv) = self.video.player.as_ref() {
                mpv.apply_color_pipeline(
                    self.video.hdr_mode,
                    new_hdr,
                    self.video.source_is_hdr,
                    self.video.display_max_nits,
                    self.video.monitor_bits,
                );
            }
        } else if let Some(sel) = self.selected_entry {
            if let Some(entry) = self.entries.get(sel) {
                if self.model3d.scene.is_none() {
                    let gen = self.gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
                    self.submit_decode(DecodeRequestMsg::Load {
                        gen,
                        path: entry.path.clone(),
                        raw_sensor_mode: self.raw_sensor_mode && entry.is_raw,
                        wide_gamut_hdr: self.wide_gamut_hdr,
                        rapid_preview: false,
                        force_full_res: false,
                        pdf_page: self.pdf_page,
                        doc_continuous: self.doc_view_mode == DocViewMode::ContinuousScroll,
                    });
                }
            }
        }
        let mode_lbl = if new_hdr { "HDR" } else { "SDR" };
        let msg = if self.lang.is_zh() {
            format!("已同步系统色彩：{icc_name} · Windows {mode_lbl}")
        } else {
            format!("OS Color Synced: {icc_name} · {mode_lbl}")
        };
        self.show_toast(msg);
        self.dirty = true;
    }

    /// Return a consumed video RGBA buffer back to `libmpv` worker pool (eliminates 8MB/frame heap churn!).
    pub fn recycle_video_buffer(&mut self, buf: Vec<u8>) {
        if let Some(mpv) = &self.video.player {
            mpv.recycle_buffer(buf);
        }
    }

    /// Compute canvas-aspect-matched 3D viewport dimensions (constant aspect ratio during idle, drag & spin!).
    pub fn model3d_render_dims(&self) -> (u32, u32) {
        let c = self.canvas_rect();
        let eff = self.effective_scale();
        let raw_w = (c.w * eff).max(320.0);
        let raw_h = (c.h * eff).max(240.0);
        let scale = (1600.0 / raw_w).min(1080.0 / raw_h).min(1.0);
        (
            (raw_w * scale).round().clamp(320.0, 1600.0) as u32,
            (raw_h * scale).round().clamp(240.0, 1080.0) as u32,
        )
    }

    pub fn effective_scale(&self) -> f32 {
        (self.dpi_scale * self.ui_scale).max(0.5)
    }

    /// True while smooth 60FPS animations, fade transitions, pano FOV/auto-rotate, video playback, or 3D spin are active.
    pub fn needs_animation_tick(&self) -> bool {
        self.needs_high_rate_tick() || (!self.anim_frames.is_empty() && self.anim_playing)
    }

    /// True when 60 FPS continuous ticking is required (excluding paced multi-frame GIF/WebP/APNG/AVIFS playback).
    fn needs_high_rate_tick(&self) -> bool {
        let in_mid = |a: f32| a > 0.005 && a < 0.995;
        let fade_moving = in_mid(self.arrow_left_alpha)
            || in_mid(self.arrow_right_alpha)
            || in_mid(self.help_btn_alpha)
            || in_mid(self.toolbar_toggle_alpha)
            || in_mid(self.nav_tab_alpha)
            || in_mid(self.status_tab_alpha)
            || in_mid(self.model3d.cube_tab_alpha)
            || in_mid(self.settings_alpha)
            || in_mid(self.inspector_alpha)
            || in_mid(self.filmstrip_alpha)
            || in_mid(self.status_bar_alpha)
            || in_mid(self.zoom_menu_alpha)
            || in_mid(self.pano_menu_alpha)
            || in_mid(self.fc_menu_alpha)
            || in_mid(self.settings_lang_alpha)
            || in_mid(self.doc_view_menu_alpha)
            || in_mid(self.context_menu_alpha)
            || in_mid(self.video.speed_menu_alpha)
            || self.toast.is_some()
            || in_mid(self.nav_alpha)
            || in_mid(self.model3d.style_panel_alpha)
            || in_mid(self.model3d.cube_alpha)
            || in_mid(self.canvas_fade_alpha)
            || (self.pano_mode != PanoMode::Off && in_mid(self.pano_hud_alpha));
        let pano_active_motion = self.pano_mode != PanoMode::Off
            && ((self.pano_fov_target - self.pano_fov_deg).abs() > 0.03
                || self.pano_auto_dir != (0, 0));
        if self.slideshow_active {
            return true;
        }
        let video_active = self.video.player.is_some()
            && (self.video.playing || !self.video.first_frame_ready || self.video.zoom_anim_active());
        self.zoom_anim.is_some()
            || fade_moving
            || pano_active_motion
            || self.psb_roi_inflight.load(Ordering::Acquire)
            || self.stream_tile_busy.load(Ordering::Acquire)
            || self.video_export_rx.is_some()
            || video_active
            || (self.model3d.scene.is_some() && (self.model3d.auto_rotate || self.model3d.dirty || self.model3d.dragging_cube))
            || (self.thumb_3d_auto_rotate && !self.thumb_3d_spin.is_empty() && self.is_filmstrip_visible())
            || self.rapid_scrub_deadline.is_some()
            || self.motion_settle_pending
            || self.dragging_canvas
            || self.dragging_nav
            || self.dragging_settings
            || self.dragging_scrollbar.is_some()
            || self.dragging_strip_resize
            || self.dragging_insp_resize
            || self.dragging_strip_scroll
            || self.video.dragging_seek
            || self.video.dragging_vol
    }

    /// When only paced multi-frame animation (GIF/WebP/APNG/AVIFS/FLC/FLI/MNG/ANIM/HEICS) is active,
    /// returns the exact remaining milliseconds until the next frame so the event loop sleeps at ~0% CPU
    /// instead of spinning at 333 Hz!
    pub fn anim_only_wait_ms(&self) -> Option<u32> {
        if self.needs_high_rate_tick() {
            return None;
        }
        let mut best: Option<u32> = None;
        if !self.anim_frames.is_empty() && self.anim_playing {
            let idx = self.anim_idx % self.anim_frames.len();
            let delay_ms = self.anim_frames[idx].3.max(16) as u64;
            let elapsed = self.anim_last_tick.elapsed().as_millis() as u64;
            let rem = delay_ms.saturating_sub(elapsed).clamp(4, 2000) as u32;
            best = Some(rem);
        }
        if self.zoom_input_active || self.slideshow_input_active {
            best = Some(best.map_or(265, |b| b.min(265)));
        }
        best
    }

    /// Upload the current Navigator minimap texture (`THUMB_ID_NAV`).
    fn sync_nav_thumb(&mut self) {
        if let Some((w, h, rgba)) = &self.last_scope_rgba {
            self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                id: THUMB_ID_NAV,
                w: *w,
                h: *h,
                rgba: rgba.clone(),
            });
        }
    }

    /// True while the user is actively dragging, panning, or smooth-zooming the canvas
    /// (plus a brief 65 ms settle window). During motion, GPU uses 1-tap hardware bilinear
    /// for silky 60 FPS on weak iGPUs; 65 ms after motion stops, one automatic settle frame
    /// renders with 100% bit-exact linear-light Lanczos-3!
    #[inline]
    pub fn is_canvas_in_motion(&self) -> bool {
        self.dragging_canvas
            || self.dragging_nav
            || self.zoom_anim.is_some()
            || self.last_motion_at.elapsed() < Duration::from_millis(65)
    }

    /// Whether automatic OS working-set trimming (`SetProcessWorkingSetSize(-1,-1)`) is safe
    /// on this host (STRICTLY disabled on <= 4 GB RAM or HDD to prevent catastrophic page-fault stalls!).
    #[inline]
    pub fn allow_auto_working_set_trim(&self) -> bool {
        self.engine.hardware.allow_auto_working_set_trim(self.current_on_hdd)
    }

    /// Install a platform event-loop wakeup callback (e.g. Win32 `PostMessageW(WM_APP_WAKE)`)
    /// so the main loop can sleep at 0.0% CPU when idle and wake in < 0.1 ms when any worker completes!
    pub fn set_wake_callback(&self, cb: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut g) = self.wake_cb.lock() {
            *g = Some(cb);
        }
    }

    pub fn start_smooth_zoom(
        &mut self,
        target_zoom: f32,
        target_pan_x: f32,
        target_pan_y: f32,
        target_fit: bool,
        duration_ms: f32,
    ) {
        let cur_z = self.current_zoom();
        self.zoom = cur_z;
        self.zoom_fit = false;
        self.zoom_anim = Some(ZoomAnim {
            start_zoom: cur_z,
            target_zoom,
            start_pan_x: self.pan_x,
            target_pan_x,
            start_pan_y: self.pan_y,
            target_pan_y,
            target_fit,
            started_at: Instant::now(),
            duration_ms,
        });
        self.last_motion_at = Instant::now();
        self.motion_settle_pending = true;
        self.dirty = true;
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        self.dirty = true;
    }

    fn close_all_popups(&mut self) {
        self.show_zoom_menu = false;
        self.show_pano_menu = false;
        self.show_theme_menu = false;
        self.show_lang_menu = false;
        self.show_fc_menu = false;
        self.show_app_menu = false;
        self.settings_lang_open = false;
        self.show_doc_view_menu = false;
        self.video.speed_menu_open = false;
        self.video.custom_speed_editing = false;
        self.context_menu = None;
    }

    fn submit_decode(&mut self, msg: DecodeRequestMsg) {
        self.loading_started_at = Some(Instant::now());
        self.fg_decoding.store(true, Ordering::Release);
        set_fg_io_gate(&self.fg_io_gate, true);
        let (lock, cv) = &*self.decode_queue;
        if let Ok(mut guard) = lock.lock() {
            *guard = Some(msg);
            cv.notify_one();
        }
    }

    pub fn set_video_hwnd(&mut self, hwnd: isize) {
        self.video_hwnd = if hwnd != 0 { Some(hwnd) } else { None };
    }

    pub fn has_any_overlay_open(&self) -> bool {
        let base = self.show_zoom_menu
            || self.show_pano_menu
            || self.show_theme_menu
            || self.show_lang_menu
            || self.show_doc_view_menu
            || self.context_menu.is_some();
        if self.use_detached_modals {
            base
        } else {
            base || self.show_app_menu
                || self.show_image_info
                || self.show_shortcuts
                || self.show_assoc_guide
                || self.show_about
                || self.show_oss_notices
        }
    }

    /// Active detached modal spec `(kind_id, width_dip, height_dip)` for the 5 draggable floating windows:
    /// 1=Settings, 2=ImageInfo, 3=Shortcuts, 4=About, 5=OssNotices.
    pub fn detached_modal_spec(&self) -> Option<(u8, f32, f32)> {
        if !self.use_detached_modals {
            return None;
        }
        if self.show_oss_notices {
            Some((5, 840.0, 640.0))
        } else if self.show_assoc_guide {
            Some((6, 680.0, 560.0))
        } else if self.show_about {
            Some((4, 620.0, 670.0))
        } else if self.show_shortcuts {
            Some((3, 588.0, 514.0))
        } else if self.show_image_info {
            Some((2, 760.0, 600.0))
        } else if self.show_app_menu {
            Some((1, 660.0, 474.0))
        } else {
            None
        }
    }

    /// Emit `UiDrawCmd` stream for the active detached floating modal window in local `(0..mw, 0..mh)` DIPs.
    pub fn emit_detached_modal_ui(&mut self) -> Option<(u8, f32, f32, Vec<UiDrawCmd>)> {
        let (kind, mw, mh) = self.detached_modal_spec()?;
        let pal = self.palette();
        let mut cmds = Vec::with_capacity(256);
        self.modal_hit_regions.clear();
        self.modal_scroll_tracks.clear();

        match kind {
            1 => {
                let saved_mx = self.mouse_x;
                let saved_my = self.mouse_y;
                let saved_w = self.win_w;
                let saved_h = self.win_h;
                let saved_alpha = self.settings_alpha;
                let saved_hits = std::mem::take(&mut self.hit_regions);
                self.mouse_x = self.modal_mouse_x;
                self.mouse_y = self.modal_mouse_y;
                self.win_w = mw;
                self.win_h = mh;
                self.settings_alpha = 1.0;
                self.emit_settings_modal(pal, true, &mut cmds);
                self.modal_hit_regions = std::mem::replace(&mut self.hit_regions, saved_hits);
                self.mouse_x = saved_mx;
                self.mouse_y = saved_my;
                self.win_w = saved_w;
                self.win_h = saved_h;
                self.settings_alpha = saved_alpha;
            }
            2 => {
                let mut dhits = Vec::new();
                self.image_info_max_scroll = emit_image_info_modal(
                    mw,
                    mh,
                    self.image_info_scroll_y,
                    true,
                    self.active_meta.as_ref(),
                    self.raw_sensor_mode,
                    pal,
                    self.lang,
                    &mut cmds,
                    &mut dhits,
                );
                for (r, a) in dhits {
                    self.modal_hit_regions.push((r, HitAction::Dialog(a)));
                }
                if self.image_info_max_scroll > 1.0 {
                    let track = RectF::new(mw - 23.0, 56.0, 10.0, (mh - 114.0).max(20.0));
                    self.modal_scroll_tracks.push((ScrollTarget::ImageInfo, track, self.image_info_max_scroll));
                }
            }
            3 => {
                let mut dhits = Vec::new();
                emit_shortcuts_modal(mw, mh, true, pal, self.lang, &mut cmds, &mut dhits);
                for (r, a) in dhits {
                    self.modal_hit_regions.push((r, HitAction::Dialog(a)));
                }
            }
            4 => {
                let mut mhits = Vec::new();
                let (max_s, sb_opt) = emit_about_modal(
                    mw,
                    mh,
                    self.about_desc_scroll_y,
                    true,
                    pal,
                    self.lang,
                    &mut cmds,
                    &mut mhits,
                );
                self.about_desc_max_scroll = max_s;
                for (r, a) in mhits {
                    self.modal_hit_regions.push((r, HitAction::Modal(a)));
                }
                if let Some(track) = sb_opt {
                    self.modal_scroll_tracks.push((ScrollTarget::AboutDesc, track, max_s));
                }
            }
            5 => {
                let mut mhits = Vec::new();
                self.oss_max_scroll = emit_oss_modal(
                    mw,
                    mh,
                    self.oss_scroll_y,
                    true,
                    pal,
                    self.lang,
                    &mut cmds,
                    &mut mhits,
                );
                for (r, a) in mhits {
                    self.modal_hit_regions.push((r, HitAction::Modal(a)));
                }
                if self.oss_max_scroll > 1.0 {
                    let track = RectF::new(mw - 24.0, 60.0, 10.0, (mh - 122.0).max(20.0));
                    self.modal_scroll_tracks.push((ScrollTarget::OssNotices, track, self.oss_max_scroll));
                }
            }
            6 => {
                let mut dhits = Vec::new();
                emit_assoc_guide_modal(mw, mh, true, pal, self.lang, &mut cmds, &mut dhits);
                for (r, a) in dhits {
                    self.modal_hit_regions.push((r, HitAction::Dialog(a)));
                }
            }
            _ => {}
        }
        Some((kind, mw, mh, cmds))
    }

    /// Handle mouse/wheel/keyboard events originating inside the detached floating modal Win32 window.
    pub fn handle_detached_modal_event(&mut self, ev: PlatformEvent) {
        match ev {
            PlatformEvent::MouseMove { x, y } => {
                self.modal_mouse_x = x;
                self.modal_mouse_y = y;
                if let Some((target, track, max_s)) = self.dragging_modal_scrollbar {
                    let frac = ((y - track.y) / track.h.max(1.0)).clamp(0.0, 1.0);
                    let pos = frac * max_s;
                    match target {
                        ScrollTarget::OssNotices => self.oss_scroll_y = pos,
                        ScrollTarget::ImageInfo => self.image_info_scroll_y = pos,
                        ScrollTarget::Inspector => self.inspector_scroll_y = pos,
                        ScrollTarget::MarkdownDoc => self.markdown.scroll_y = pos,
                        ScrollTarget::AboutDesc => self.about_desc_scroll_y = pos,
                    }
                }
                self.dirty = true;
            }
            PlatformEvent::MouseDown { button: MouseButton::Left, x, y, .. } => {
                self.modal_mouse_x = x;
                self.modal_mouse_y = y;
                for &(target, track, max_s) in &self.modal_scroll_tracks {
                    let hit = RectF::new(track.x - 4.0, track.y, track.w + 8.0, track.h);
                    if hit.contains(x, y) {
                        self.dragging_modal_scrollbar = Some((target, track, max_s));
                        let frac = ((y - track.y) / track.h.max(1.0)).clamp(0.0, 1.0);
                        match target {
                            ScrollTarget::OssNotices => self.oss_scroll_y = frac * max_s,
                            ScrollTarget::ImageInfo => self.image_info_scroll_y = frac * max_s,
                            ScrollTarget::Inspector => self.inspector_scroll_y = frac * max_s,
                            ScrollTarget::MarkdownDoc => self.markdown.scroll_y = frac * max_s,
                            ScrollTarget::AboutDesc => self.about_desc_scroll_y = frac * max_s,
                        }
                        self.dirty = true;
                        return;
                    }
                }
                for (rect, action) in self.modal_hit_regions.iter().rev().cloned().collect::<Vec<_>>() {
                    if rect.contains(x, y) {
                        self.execute_action(action);
                        self.dirty = true;
                        return;
                    }
                }
            }
            PlatformEvent::MouseUp { button: MouseButton::Left, .. } => {
                self.dragging_modal_scrollbar = None;
                self.dirty = true;
            }
            PlatformEvent::MouseWheel { delta_y, .. } => {
                let step = -delta_y * 44.0;
                if self.show_oss_notices {
                    self.oss_scroll_y = (self.oss_scroll_y + step).clamp(0.0, self.oss_max_scroll);
                } else if self.show_image_info {
                    self.image_info_scroll_y = (self.image_info_scroll_y + step).clamp(0.0, self.image_info_max_scroll);
                } else if self.show_about {
                    self.about_desc_scroll_y = (self.about_desc_scroll_y + step).clamp(0.0, self.about_desc_max_scroll);
                }
                self.dirty = true;
            }
            PlatformEvent::KeyDown { key: KeyCode::Escape, .. } => {
                if self.show_oss_notices {
                    self.show_oss_notices = false;
                } else if self.show_assoc_guide {
                    self.show_assoc_guide = false;
                } else if self.show_about {
                    self.show_about = false;
                } else if self.show_shortcuts {
                    self.show_shortcuts = false;
                } else if self.show_image_info {
                    self.show_image_info = false;
                } else if self.show_app_menu {
                    self.show_app_menu = false;
                    self.settings_lang_open = false;
                }
                self.dirty = true;
            }
            _ => {}
        }
    }

    /// Capture the live `video_hwnd` frame into `main_tex` so right-click menus, dropdowns,
    /// and HDR/SDR swapchain switches NEVER show a blank gray or white preview area!
    fn capture_video_freeze_frame(&mut self) {
        if self.video.player.is_some() && self.video.embedded_gpu && self.video.first_frame_ready {
            if let Some((fw, fh, rgba)) = self.video.grab_freeze_rgba() {
                self.pending_gpu_ops.push(GpuUploadOp::UpdateVideoFrame {
                    width: fw,
                    height: fh,
                    rgba,
                });
                self.video_freeze_tex = true;
            }
        }
    }

    /// Physical viewport rect for the embedded zero-copy GPU video child window (`wid`).
    /// Returns `None` whenever no embedded video is active, first frame isn't ready yet
    /// (preventing uninitialized white boxes!), or any Direct2D popup/context menu overlaps the canvas.
    pub fn video_viewport_rect(&self) -> Option<RectF> {
        if self.video.player.is_some()
            && self.video.embedded_gpu
            && self.video.first_frame_ready
            && self.pano_mode == PanoMode::Off
            && !self.has_any_overlay_open()
        {
            Some(self.canvas_rect())
        } else {
            None
        }
    }

    pub fn is_doc_virtual_scroll(&self) -> bool {
        self.doc_view_mode == DocViewMode::ContinuousScroll
            && self.active_meta.as_ref().map_or(false, |m| m.is_pdf_doc)
    }

    fn doc_virtual_metrics(&self) -> Option<(RectF, u32, f32, f32, f32, f32)> {
        let m = self.active_meta.as_ref()?;
        if !m.is_pdf_doc {
            return None;
        }
        let c = self.canvas_rect();
        let total = self.pdf_total_pages.max(m.pdf_total_pages).max(1);
        let aspect = (m.height.max(1) as f32 / m.width.max(1) as f32).clamp(0.2, 4.0);
        let page_w = ((c.w - 32.0).max(160.0) * 0.94 * self.doc_width_zoom).clamp(160.0, (c.w * 4.0).max(640.0));
        let page_h = (page_w * aspect).max(80.0);
        let gap = 16.0_f32;
        let step = page_h + gap;
        let total_h = total as f32 * step + gap;
        let max_scroll = (total_h - c.h).max(0.0);
        Some((c, total, page_w, page_h, step, max_scroll))
    }

    /// Visible page rectangles `(page_index, screen_rect_dip)` for Virtualized Continuous Scroll!
    /// Exact aspect ratio on every page, zero 16384px D3D11 texture limit, instant <60ms startup!
    pub fn visible_doc_page_rects(&self) -> Vec<(u32, RectF)> {
        let mut out = Vec::new();
        if !self.is_doc_virtual_scroll() {
            return out;
        }
        let Some((c, total, page_w, page_h, step, max_scroll)) = self.doc_virtual_metrics() else {
            return out;
        };
        let scroll = self.doc_scroll_y.clamp(0.0, max_scroll);
        let gap = 16.0_f32;
        let first = (((scroll - gap - 60.0).max(0.0)) / step).floor() as u32;
        let last = (((scroll + c.h + 60.0) / step).ceil() as u32).min(total.saturating_sub(1));
        let px = c.x + (c.w - page_w) * 0.5 + self.pan_x;
        for p in first..=last {
            let py = c.y + gap + p as f32 * step - scroll;
            out.push((p, RectF::new(px, py, page_w, page_h)));
        }
        out
    }

    fn clear_virtual_doc_pages(&mut self) {
        self.doc_loaded_pages.clear();
        self.doc_loaded_set.clear();
        self.doc_inflight_pages.clear();
        if let Ok(mut q) = self.doc_page_queue.0.lock() {
            q.clear();
        }
        self.pending_gpu_ops.push(GpuUploadOp::ClearDocPages);
    }

    fn jump_virtual_doc_to_page(&mut self, page: u32) {
        let Some((_, total, _, _, step, max_scroll)) = self.doc_virtual_metrics() else {
            return;
        };
        let target = page.min(total.saturating_sub(1));
        self.pdf_page = target;
        self.doc_scroll_y = (target as f32 * step).clamp(0.0, max_scroll);
        self.schedule_visible_doc_pages();
        self.dirty = true;
    }

    fn schedule_visible_doc_pages(&mut self) {
        if !self.is_doc_virtual_scroll() {
            return;
        }
        let Some(path) = self.active_meta.as_ref().map(|m| m.path.clone()) else {
            return;
        };
        let Some((c, total, page_w, _, step, max_scroll)) = self.doc_virtual_metrics() else {
            return;
        };
        let scroll = self.doc_scroll_y.clamp(0.0, max_scroll);
        let first = ((scroll / step).floor() as u32).saturating_sub(1);
        let last = (((scroll + c.h) / step).ceil() as u32 + 1).min(total.saturating_sub(1));
        let eff = self.effective_scale();
        let target_edge = ((page_w * eff).round() as u32).clamp(960, 2048);
        let gen = self.gen_counter.load(Ordering::Acquire);
        let (lock, cv) = &*self.doc_page_queue;
        if let Ok(mut q) = lock.lock() {
            let mut pushed = false;
            for p in first..=last {
                if !self.doc_loaded_set.contains(&p) && !self.doc_inflight_pages.contains(&p) {
                    self.doc_inflight_pages.insert(p);
                    q.push_back((gen, path.clone(), p, target_edge));
                    pushed = true;
                }
            }
            if pushed {
                cv.notify_all();
            }
        }
    }

    fn apply_doc_view_mode(&mut self, mode: DocViewMode) {
        let prev = self.doc_view_mode;
        self.show_doc_view_menu = false;
        if mode == DocViewMode::ReadingMode && prev != DocViewMode::ReadingMode {
            self.reading_saved_panels = Some((
                self.toolbar_collapsed,
                self.show_inspector,
                self.show_filmstrip,
                self.show_status_bar,
            ));
            self.toolbar_collapsed = true;
            self.show_inspector = false;
            self.show_filmstrip = false;
            self.show_status_bar = false;
        } else if mode != DocViewMode::ReadingMode && prev == DocViewMode::ReadingMode {
            if let Some((tb, insp, strip, status)) = self.reading_saved_panels.take() {
                self.toolbar_collapsed = tb;
                self.show_inspector = insp;
                self.show_filmstrip = strip;
                self.show_status_bar = status;
            }
        }
        self.doc_view_mode = mode;
        if mode == DocViewMode::ContinuousScroll {
            self.doc_width_zoom = 1.0;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
            self.zoom_fit = false;
            self.zoom_anim = None;
            let target_p = self.pdf_page;
            self.jump_virtual_doc_to_page(target_p);
            self.schedule_visible_doc_pages();
        } else {
            if prev == DocViewMode::ContinuousScroll {
                self.clear_virtual_doc_pages();
                if let Some(sel) = self.selected_entry {
                    let target_p = self.pdf_page;
                    self.select_entry_ex(sel, false, target_p);
                    return;
                }
            }
            self.zoom_fit = true;
            self.zoom_anim = None;
            self.pan_x = 0.0;
            self.pan_y = 0.0;
        }
        self.dirty = true;
    }

    fn fit_doc_width_top(&mut self) {
        let target_p = self.pdf_page;
        self.doc_width_zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.pan_dir_x = 0;
        self.pan_dir_y = 0;
        self.zoom_fit = false;
        self.zoom_anim = None;
        self.jump_virtual_doc_to_page(target_p);
    }

    fn scroll_continuous_doc(&mut self, dy_dip: f32) {
        let Some((c, total, _, _, step, max_scroll)) = self.doc_virtual_metrics() else {
            return;
        };
        // dy_dip > 0 means scroll UP (towards page 0); dy_dip < 0 means scroll DOWN (towards next pages)
        self.doc_scroll_y = (self.doc_scroll_y - dy_dip).clamp(0.0, max_scroll);
        let center_y = self.doc_scroll_y + c.h * 0.45;
        self.pdf_page = ((center_y / step).floor() as u32).min(total.saturating_sub(1));
        self.schedule_visible_doc_pages();
        self.dirty = true;
    }

    /// Logical layout rect for the main image canvas (full-bleed minus visible bars).
    pub fn canvas_rect(&self) -> RectF {
        let top_h = self.toolbar_height();
        let status_h = self.status_bar_height();
        let video_h = if self.video.player.is_some() && self.pano_mode == PanoMode::Off {
            60.0
        } else {
            0.0
        };
        let strip_h = if self.is_filmstrip_visible() {
            self.effective_filmstrip_height()
        } else {
            0.0
        };
        let insp_w = if self.show_inspector && self.pano_mode == PanoMode::Off && self.win_w >= 640.0 {
            self.inspector_width()
        } else {
            0.0
        };
        RectF::new(
            0.0,
            top_h,
            (self.win_w - insp_w).max(64.0),
            (self.win_h - top_h - strip_h - video_h - status_h).max(64.0),
        )
    }

    pub fn effective_image_dims(&self) -> (f32, f32) {
        let Some(m) = &self.active_meta else {
            return (1.0, 1.0);
        };
        if self.rot90 % 2 == 1 {
            (m.height.max(1) as f32, m.width.max(1) as f32)
        } else {
            (m.width.max(1) as f32, m.height.max(1) as f32)
        }
    }

    /// Physical pixel ratio for Fit-to-Canvas (defines the `100%` baseline on image load!).
    pub fn fit_zoom(&self) -> f32 {
        let c = self.canvas_rect();
        let eff = self.effective_scale();
        let (iw, ih) = self.effective_image_dims();
        (((c.w * eff) / iw).min((c.h * eff) / ih)).clamp(0.01, 32.0)
    }

    pub fn current_zoom(&self) -> f32 {
        if self.zoom_fit {
            self.fit_zoom()
        } else {
            self.zoom
        }
    }

    /// Relative zoom ratio where Fit-to-Window = `1.0` (`100%`), `< 1.0` shrinks (`6%..66%`), `> 1.0` enlarges (`200%..10000%`).
    pub fn rel_zoom(&self) -> f32 {
        if self.zoom_fit {
            1.0
        } else {
            (self.zoom / self.fit_zoom().max(1e-5)).clamp(0.04, 100.0)
        }
    }

    /// Zoom readout strictly anchored on Fit = `100%` (`6%..100%..1600%`).
    pub fn lr_zoom_label(&self, _zh: bool) -> String {
        if self.video.player.is_some() {
            format!("{}% ▾", (self.video.zoom_scale * 100.0).round().max(1.0) as u32)
        } else {
            format!("{}% ▾", (self.rel_zoom() * 100.0).round().max(1.0) as u32)
        }
    }

    /// Compute exact logical destination rectangle for the active image inside `canvas_rect()`.
    /// 100% zoom (`z == 1.0`) maps strictly 1:1 to physical display pixels regardless of OS DPI scale!
    pub fn image_dest_rect(&self) -> RectF {
        let c = self.canvas_rect();
        let eff = self.effective_scale();
        let (iw, ih) = self.effective_image_dims();
        let z = self.current_zoom();
        let dw = (iw * z) / eff;
        let dh = (ih * z) / eff;
        let cx = c.x + c.w * 0.5 + self.pan_x;
        let cy = c.y + c.h * 0.5 + self.pan_y;
        RectF::new(cx - dw * 0.5, cy - dh * 0.5, dw, dh)
    }

    pub fn orientation_flags(&self) -> u32 {
        let mut f = (self.rot90 as u32) & 3;
        if self.flip_h {
            f |= 4;
        }
        if self.flip_v {
            f |= 8;
        }
        f
    }

    /// True when the active media is an Insta360 `.insp` side-by-side dual-fisheye 360° image.
    pub fn is_active_dual_fisheye(&self) -> bool {
        let Some(meta) = &self.active_meta else {
            return false;
        };
        let is_insp = meta
            .path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("insp"));
        if !is_insp {
            return false;
        }
        let aspect = meta.width as f32 / meta.height.max(1) as f32;
        (1.75..=2.25).contains(&aspect)
    }

    /// Packed `PanoParams.cfg.x`:
    /// - bits `0..1`: projection mode (`0=Sphere`, `1=LittlePlanet`, `2=CrystalBall`, `3=Fisheye`)
    /// - bits `2..5`: user orientation flags (`rot90`, `flip_h`, `flip_v`)
    /// - bit `6`: real-time GPU dual-fisheye 360° stitcher (`.insp`)
    pub fn pano_shader_flags(&self) -> u32 {
        let mut v = (self.pano_mode.shader_mode() & 3) | ((self.orientation_flags() & 15) << 2);
        if self.is_active_dual_fisheye() {
            v |= 64;
        }
        v
    }

    /// Auto-adapt spherical `(h_span, v_span)` to portrait, landscape, wide cylindrical QTVR,
    /// and standard 2:1 equirectangular panoramas while honoring user rotation (`rot90`)!
    pub fn effective_pano_spans(&self) -> (f32, f32) {
        use std::f32::consts::{PI, TAU};
        if self.is_active_dual_fisheye() {
            return (TAU, PI);
        }
        let (iw, ih) = self.effective_image_dims();
        let aspect = (iw / ih.max(1.0)).clamp(0.15, 20.0);
        let base_h = self.pano_coverage.h_span_rad();
        let base_v = self.pano_coverage.v_span_rad();

        // 1. Portrait / vertical panorama (height > width): preserve upright vertical span without horizontal stretch
        if aspect < 0.92 {
            let v_span = PI.min(base_v.max(PI * 0.85));
            let h_span = (v_span * aspect).clamp(0.45, TAU);
            return (h_span, v_span);
        }
        // 2. Wide cylindrical panorama (e.g. Apple QTVR or phone horizontal sweep, aspect > 2.35):
        //    keep full horizontal coverage and compute true undistorted vertical FOV span!
        if aspect > 2.35 {
            let h_span = base_h;
            let v_span = (h_span / aspect).clamp(0.28, PI);
            return (h_span, v_span);
        }
        // 3. Standard 2:1 equirectangular (1.80..=2.35)
        if aspect >= 1.80 {
            return (base_h, base_v);
        }
        // 4. Partial landscape photo / wide-angle panorama (0.92..1.80)
        let h_span = base_h.min(PI * 1.25);
        let v_span = (h_span / aspect).clamp(0.45, PI);
        (h_span, v_span)
    }

    /// Automatically enter 360° Sphere panorama mode once when opening dedicated panorama containers
    /// (`.insp` dual-fisheye, Apple QTVR cylindrical `.mov`/`.qtvr`, `.360`, `.36p`).
    fn maybe_auto_enter_pano(&mut self) {
        if !self.auto_pano_armed {
            return;
        }
        self.auto_pano_armed = false;
        let Some(meta) = &self.active_meta else {
            return;
        };
        let ext = meta
            .path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_qtvr = meta.format_label.contains("QTVR") || ext == "qtvr";
        let is_dedicated = self.is_active_dual_fisheye()
            || is_qtvr
            || matches!(ext.as_str(), "360" | "36p");
        if is_dedicated && self.pano_mode == PanoMode::Off {
            self.pano_mode = PanoMode::Sphere;
            self.auto_pano_active = true;
            self.pano_yaw = 0.0;
            self.pano_pitch = 0.0;
            self.pano_fov_deg = 78.0;
            self.pano_fov_target = 78.0;
            self.pano_hud_alpha = 1.0;
            self.pano_hud_collapsed = false;
            self.pano_coverage = PanoCoverage::Deg360;
        }
    }

    /// Event-driven RAM display refresh: only wakes a repaint every >= 4 s when process RAM
    /// actually changed by >= 1.0 MB, guaranteeing strict 0.0% idle CPU while sitting still!
    pub fn maybe_refresh_ram_readout(&mut self, cur_ram_mb: f32) -> bool {
        if self.last_status_tick.elapsed() < Duration::from_secs(4) {
            return false;
        }
        self.last_status_tick = Instant::now();
        if (cur_ram_mb - self.last_reported_ram_mb).abs() >= 1.0 {
            self.last_reported_ram_mb = cur_ram_mb;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// Immediate RAM readout refresh right after an explicit user-triggered `清理` memory trim.
    pub fn force_refresh_ram_readout(&mut self, cur_ram_mb: f32) {
        self.last_status_tick = Instant::now();
        self.last_reported_ram_mb = cur_ram_mb;
        self.dirty = true;
    }

    /// Insert an item into the bounded bidirectional GPU VRAM slide cache and evict oldest slots.
    fn insert_slide_cache_entry(&mut self, item: PrefetchReadyItem) -> u64 {
        let cap = self.engine.hardware.slide_cache_slots(self.current_on_hdd).max(1);
        let key = (item.path.clone(), item.raw_sensor_mode);
        if let Some((old_id, _)) = self.slide_cache.remove(&key) {
            self.slide_cache_lru.retain(|k| k != &key);
            self.pending_gpu_ops.push(GpuUploadOp::EvictCacheSlot(old_id));
        }
        while self.slide_cache_lru.len() >= cap {
            if let Some(old_k) = self.slide_cache_lru.pop_front() {
                if let Some((old_id, _)) = self.slide_cache.remove(&old_k) {
                    self.pending_gpu_ops.push(GpuUploadOp::EvictCacheSlot(old_id));
                }
            }
        }
        let slot_id = self.next_cache_slot_id;
        self.next_cache_slot_id = self.next_cache_slot_id.wrapping_add(1).max(1);
        self.slide_cache.insert(key.clone(), (slot_id, item));
        self.slide_cache_lru.push_back(key);
        slot_id
    }

    /// Park the outgoing crisp active image into the GPU slide cache (zero copy, zero decode!)
    /// so stepping back (`←`) or switching back & forth swaps VRAM handles in < 0.5 ms!
    fn park_active_into_slide_cache(&mut self, next_path: &Path) -> Option<u64> {
        let cap = self.engine.hardware.slide_cache_slots(self.current_on_hdd);
        if cap == 0 || self.loading_label.is_some() {
            return None;
        }
        let meta = self.active_meta.as_ref()?.clone();
        if meta.path == next_path
            || meta.is_psb_stream
            || meta.is_pdf_doc
            || self.active_pyramid.is_some()
            || self.video.player.is_some()
            || self.model3d.scene.is_some()
            || self.markdown.active
            || meta.tex_width <= 256
            || meta.tex_height <= 256
            || meta.backend_label == "Instant Swap"
            || meta.backend_label == "Rapid Scrub"
            || (meta.tex_width as u64).saturating_mul(meta.tex_height as u64) > 36_000_000
        {
            return None;
        }
        let nav_rgba = self.last_scope_rgba.clone().unwrap_or_else(|| (1, 1, vec![0, 0, 0, 255]));
        let item = PrefetchReadyItem {
            path: meta.path.clone(),
            raw_sensor_mode: self.raw_sensor_mode && meta.is_raw_file,
            meta,
            color_tx: self.active_color_tx.clone(),
            scope: self.scope.clone(),
            nav_rgba,
        };
        Some(self.insert_slide_cache_entry(item))
    }

    fn clear_slide_cache(&mut self) {
        self.slide_cache.clear();
        self.slide_cache_lru.clear();
        self.prefetch_requested_for = None;
        self.pending_gpu_ops.push(GpuUploadOp::ClearPrefetch);
    }

    /// Open a single file or folder: populates the lazy zero-pixel mapping table in < 15 ms!
    pub fn open_path(&mut self, path: PathBuf) {
        self.open_paths(vec![path]);
    }

    /// Open a single file or folder with 0 ms UI-thread blocking:
    /// - Single file: begins decoding IMMEDIATELY at 0 ms, while sibling folder enumeration runs
    ///   asynchronously on a background thread (zero redundant per-file `stat` syscalls!).
    /// - Folder: streams the very first supported file in < 5 ms to start decoding immediately while
    ///   the rest of the directory completes silently in the background!
    pub fn open_paths(&mut self, paths: Vec<PathBuf>) {
        let Some(first) = paths.first().cloned() else {
            return;
        };
        let is_hdd = jojiu_platform::is_path_on_hdd(&first);
        self.current_on_hdd = is_hdd;
        self.hdd_flag.store(is_hdd, Ordering::Relaxed);

        let is_dir_first = first.is_dir();
        for p in &paths {
            if !is_dir_first || p.is_file() {
                self.dropped_paths.insert(p.clone());
            }
        }
        let root_dir = if is_dir_first {
            Some(first.clone())
        } else {
            first.parent().map(|p| p.to_path_buf())
        };
        self.current_root_dir = root_dir.clone();

        // Clear old thumbnails & queues cleanly
        for idx in self.loaded_thumbs.drain(..) {
            self.pending_gpu_ops.push(GpuUploadOp::EvictThumb(THUMB_ID_STRIP_BASE + idx as u64));
        }
        self.loaded_thumb_set.clear();
        self.thumb_dims.clear();
        self.thumb_rgba_cache.clear();
        self.thumb_3d_spin.clear();
        self.inflight_thumbs.clear();
        self.prefetch_suppressed_after_trim = false;
        self.clear_slide_cache();
        if let Ok(mut q) = self.thumb_queue.0.lock() {
            q.clear();
        }
        if let Ok(mut vq) = self.video_thumb_queue.0.lock() {
            vq.clear();
        }
        self.filter_cat = FilterCat::All;

        let scan_gen = self.folder_scan_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let scan_gen_ref = Arc::clone(&self.folder_scan_gen);
        let scan_tx = self.folder_scan_tx.clone();
        let wake_ref = Arc::clone(&self.wake_cb);
        let include_sub = self.include_subfolders;
        let extra_paths = paths.clone();

        if is_dir_first {
            self.entries.clear();
            self.filtered_indices.clear();
            self.selected_entry = None;
            self.loading_label = Some(self.lang.loading_text().into());
            self.loading_started_at = Some(Instant::now());
            let dir_to_scan = first.clone();
            let _ = std::thread::Builder::new()
                .name("jojiu-dir-scan".into())
                .spawn(move || {
                    let mut emitted_first = false;
                    let files = collect_supported_files_streaming(
                        &dir_to_scan,
                        include_sub,
                        20_000,
                        || scan_gen_ref.load(Ordering::Acquire) != scan_gen,
                        |p| {
                            if !emitted_first {
                                emitted_first = true;
                                let _ = scan_tx.send(FolderScanMsg::FirstFile {
                                    scan_gen,
                                    path: p.to_path_buf(),
                                });
                                fire_wake(&wake_ref);
                            }
                        },
                    );
                    if scan_gen_ref.load(Ordering::Acquire) == scan_gen {
                        let _ = scan_tx.send(FolderScanMsg::Complete {
                            scan_gen,
                            root_dir: Some(dir_to_scan),
                            files,
                        });
                        fire_wake(&wake_ref);
                    }
                });
        } else {
            // MILLISECOND 0: insert target file(s) immediately and start decoding BEFORE scanning directory!
            self.entries = paths
                .iter()
                .cloned()
                .map(|p| {
                    let mut e = MediaEntry::from_path(p);
                    e.rating = self.ratings.get(&e.path).copied().unwrap_or(0);
                    e
                })
                .collect();
            self.rebuild_filtered_indices();
            if !self.entries.is_empty() {
                self.select_entry(0);
            }
            if let Some(dir_to_scan) = root_dir.clone() {
                let io_gate = Arc::clone(&self.fg_io_gate);
                let hdd_ref = Arc::clone(&self.hdd_flag);
                let constrained = self.engine.hardware.is_constrained();
                let _ = std::thread::Builder::new()
                    .name("jojiu-dir-scan".into())
                    .spawn(move || {
                        // On HDD, let the target photo grab the read head first before scanning sibling entries!
                        if hdd_ref.load(Ordering::Relaxed) || constrained {
                            wait_fg_io_gate(&io_gate, &hdd_ref, constrained);
                        }
                        if scan_gen_ref.load(Ordering::Acquire) != scan_gen {
                            return;
                        }
                        let mut files = collect_supported_files_streaming(
                            &dir_to_scan,
                            include_sub,
                            20_000,
                            || scan_gen_ref.load(Ordering::Acquire) != scan_gen,
                            |_| {},
                        );
                        for p in &extra_paths {
                            if !files.contains(p) {
                                files.push(p.clone());
                            }
                        }
                        if scan_gen_ref.load(Ordering::Acquire) == scan_gen {
                            let _ = scan_tx.send(FolderScanMsg::Complete {
                                scan_gen,
                                root_dir: Some(dir_to_scan),
                                files,
                            });
                            fire_wake(&wake_ref);
                        }
                    });
            }
        }
        self.dirty = true;
    }

    pub fn close_current_file(&mut self) {
        self.gen_counter.fetch_add(1, Ordering::AcqRel);
        self.fg_decoding.store(false, Ordering::Release);
        set_fg_io_gate(&self.fg_io_gate, false);
        self.video.stop();
        self.video_freeze_tex = false;
        self.model3d.clear();
        for tid in self.markdown.clear() {
            self.pending_gpu_ops.push(GpuUploadOp::EvictThumb(tid));
        }
        self.pending_gpu_ops.push(GpuUploadOp::ClearMesh3dGpu);
        self.active_gpu_cad = false;
        self.pending_gpu_ops.push(GpuUploadOp::ClearCadGpu);
        self.active_gpu_vector2d = false;
        self.pending_gpu_ops.push(GpuUploadOp::ClearVector2dGpu);
        self.anim_frames.clear();
        self.anim_idx = 0;
        self.anim_playing = false;
        self.clear_virtual_doc_pages();
        self.pdf_page = 0;
        self.pdf_total_pages = 0;
        self.doc_scroll_y = 0.0;
        self.zoom_anim = None;
        self.rapid_scrub_deadline = None;
        self.rapid_pending_full = false;
        self.active_meta = None;
        self.active_pyramid = None;
        self.last_psb_roi = None;
        self.last_psb_roi_is_draft = false;
        self.last_vector_roi_meta = None;
        self.loading_label = None;
        self.loading_started_at = None;
        self.error_banner = None;
        self.scope = ScopeData::default();
        self.last_scope_rgba = None;
        self.pano_mode = PanoMode::Off;
        self.gpu_tile_lru.clear();
        self.gpu_tile_set.clear();
        self.inflight_tiles.clear();
        self.pending_gpu_ops.push(GpuUploadOp::EvictThumb(THUMB_ID_SCOPE));
        self.pending_gpu_ops.push(GpuUploadOp::EvictThumb(THUMB_ID_NAV));
        self.pending_gpu_ops.push(GpuUploadOp::ClearMainFrame);
        self.pending_gpu_ops.push(GpuUploadOp::SetWindowTitle(format!(
            "{} {}",
            self.lang.app_title(),
            APP_VERSION
        )));
        self.dirty = true;
    }

    pub fn clear_all_entries(&mut self) {
        self.entries.clear();
        self.filtered_indices.clear();
        self.dropped_paths.clear();
        self.selected_entry = None;
        for old_idx in self.loaded_thumbs.drain(..) {
            self.pending_gpu_ops
                .push(GpuUploadOp::EvictThumb(THUMB_ID_STRIP_BASE + old_idx as u64));
        }
        self.loaded_thumb_set.clear();
        self.thumb_dims.clear();
        self.thumb_rgba_cache.clear();
        self.thumb_3d_spin.clear();
        self.inflight_thumbs.clear();
        self.prefetch_suppressed_after_trim = false;
        self.clear_slide_cache();
        self.close_current_file();
    }

    pub fn remove_entry(&mut self, idx: usize) {
        if idx >= self.entries.len() {
            return;
        }
        let removed = self.entries.remove(idx);
        self.removed_undo.push((idx, removed));
        self.last_removed_at = Some(Instant::now());

        // Reset thumbnail index mapping cleanly
        for old_idx in self.loaded_thumbs.drain(..) {
            self.pending_gpu_ops
                .push(GpuUploadOp::EvictThumb(THUMB_ID_STRIP_BASE + old_idx as u64));
        }
        self.loaded_thumb_set.clear();
        self.thumb_dims.clear();
        self.thumb_rgba_cache.clear();
        self.thumb_3d_spin.clear();
        self.inflight_thumbs.clear();
        self.prefetch_suppressed_after_trim = false;
        self.clear_slide_cache();

        self.rebuild_filtered_indices();
        if self.entries.is_empty() {
            self.selected_entry = None;
            self.close_current_file();
        } else {
            let next = idx.min(self.entries.len() - 1);
            self.select_entry(next);
        }
        self.show_toast(if self.lang.is_zh() {
            "已从列表移除（Ctrl+Z 撤销）"
        } else {
            "Removed from list (Ctrl+Z to undo)"
        });
    }

    pub fn undo_remove(&mut self) {
        let Some((pos, entry)) = self.removed_undo.pop() else {
            return;
        };
        let insert_at = pos.min(self.entries.len());
        self.entries.insert(insert_at, entry);
        for old_idx in self.loaded_thumbs.drain(..) {
            self.pending_gpu_ops
                .push(GpuUploadOp::EvictThumb(THUMB_ID_STRIP_BASE + old_idx as u64));
        }
        self.loaded_thumb_set.clear();
        self.thumb_dims.clear();
        self.thumb_rgba_cache.clear();
        self.thumb_3d_spin.clear();
        self.inflight_thumbs.clear();
        self.prefetch_suppressed_after_trim = false;
        self.clear_slide_cache();
        self.rebuild_filtered_indices();
        self.select_entry(insert_at);
        self.show_toast(if self.lang.is_zh() { "已撤销移除" } else { "Undo remove restored" });
    }

    fn rebuild_filtered_indices(&mut self) {
        self.filtered_indices = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if self.dropped_only && !self.dropped_paths.is_empty() && !self.dropped_paths.contains(&e.path) {
                    return false;
                }
                match self.filter_cat {
                    FilterCat::All => true,
                    FilterCat::Photo => e.category == MediaCategory::Image && !e.is_doc_or_3d(),
                    FilterCat::Raw => e.category == MediaCategory::Raw,
                    FilterCat::Video => e.category == MediaCategory::Video,
                    FilterCat::Doc => e.is_doc_or_3d(),
                }
            })
            .map(|(i, _)| i)
            .collect();
    }

    pub fn select_entry(&mut self, entry_idx: usize) {
        self.select_entry_ex(entry_idx, false, 0);
    }

    pub fn select_entry_ex(&mut self, entry_idx: usize, force_full_res: bool, pdf_page: u32) {
        let Some(entry) = self.entries.get(entry_idx).cloned() else {
            return;
        };
        let now = Instant::now();
        let since_prev_step = now.duration_since(self.last_step_at);
        let rapid_scrub = !force_full_res && pdf_page == 0 && since_prev_step < Duration::from_millis(220);
        self.last_step_at = now;
        self.prefetch_suppressed_after_trim = false;

        self.selected_entry = Some(entry_idx);
        if !self.selected_entries.contains(&entry_idx) {
            self.selected_entries.clear();
            self.selected_entries.insert(entry_idx);
            self.selection_anchor = Some(entry_idx);
        }
        self.zoom_fit = true;
        self.zoom_anim = None;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.pan_dir_x = 0;
        self.pan_dir_y = 0;
        self.rot90 = 0;
        self.flip_h = false;
        self.flip_v = false;
        if !force_full_res {
            self.pano_yaw = 0.0;
            self.pano_pitch = 0.0;
            self.pano_auto_dir = (0, 0);
            if self.auto_pano_active {
                self.pano_mode = PanoMode::Off;
                self.auto_pano_active = false;
            }
            self.auto_pano_armed = true;
        }
        self.error_banner = None;
        self.context_menu = None;
        let next_ext_low = self.entries[entry_idx].ext_upper.to_ascii_lowercase();
        let next_is_qtvr = next_ext_low == "mov"
            && jojiu_codec::retro_anim_dec::is_qtvr_mov_file(&self.entries[entry_idx].path);
        let next_is_video = !next_is_qtvr && VideoCtrl::is_video_ext(&next_ext_low);
        self.video.stop();
        // Preserve user's manual filmstrip expand/collapse state when switching between videos!
        if !next_is_video {
            self.video_show_filmstrip = false;
            self.video_freeze_tex = false;
        }
        self.last_video_nav_at = Instant::now() - Duration::from_secs(10);
        self.model3d.clear();
        for tid in self.markdown.clear() {
            self.pending_gpu_ops.push(GpuUploadOp::EvictThumb(tid));
        }
        self.pending_gpu_ops.push(GpuUploadOp::ClearMesh3dGpu);
        self.active_gpu_cad = false;
        self.pending_gpu_ops.push(GpuUploadOp::ClearCadGpu);
        self.active_gpu_vector2d = false;
        self.pending_gpu_ops.push(GpuUploadOp::ClearVector2dGpu);
        self.anim_frames.clear();
        self.anim_idx = 0;
        self.anim_playing = false;
        self.clear_virtual_doc_pages();
        self.pdf_page = pdf_page;
        if pdf_page == 0 {
            self.pdf_total_pages = 0;
            self.doc_scroll_y = 0.0;
        }
        self.loading_label = Some(self.lang.loading_text().into());
        self.loading_started_at = Some(Instant::now());

        // Auto-center selected thumbnail horizontally in the filmstrip (clamped smoothly at start/end with ZERO right-edge clipping!)
        if let Some(fpos) = self.filtered_indices.iter().position(|&i| i == entry_idx) {
            let (card_w, _, card_step) = self.filmstrip_card_metrics();
            let visible_w = (self.win_w - space::SECTION * 2.0).max(120.0);
            let total_w = if self.filtered_indices.is_empty() {
                0.0
            } else {
                (self.filtered_indices.len() - 1) as f32 * card_step + card_w
            };
            let max_sx = (total_w - visible_w).max(0.0);
            let center_target = fpos as f32 * card_step + card_w * 0.5 - visible_w * 0.5;
            self.filmstrip_scroll_x = center_target.clamp(0.0, max_sx);
        }

        // Drop previous tile pyramid & giant TIFF file/strip cache immediately so RAM frees up right away!
        self.psb_roi_cancel.store(true, Ordering::Release);
        if let Ok(mut g) = self.stream_tile_state.0.lock() {
            g.demand = None;
            g.active_cancel.store(true, Ordering::Release);
            g.cached.clear();
            g.cached_gen = 0;
        }
        jojiu_codec::tiff_stream::clear_giant_tiff_cache();
        self.active_pyramid = None;
        self.last_psb_roi = None;
        self.last_psb_roi_is_draft = false;
        self.last_vector_roi_meta = None;
        self.gpu_tile_lru.clear();
        self.gpu_tile_set.clear();
        self.inflight_tiles.clear();
        // Global Fade-In on new file switch (instant snap when global fade is disabled or rapid scrubbing!)
        if self.global_fade_enabled && !rapid_scrub && pdf_page == 0 && !force_full_res {
            self.canvas_fade_alpha = 0.0;
        } else {
            self.canvas_fade_alpha = 1.0;
        }
        self.slideshow_fade_phase = 0;
        self.pending_gpu_ops.push(GpuUploadOp::ClearTileCache);
        self.pending_gpu_ops.push(GpuUploadOp::ClearPsbRoi);
        self.pending_gpu_ops.push(GpuUploadOp::SetWindowTitle(format!(
            "{} {} — {}",
            self.lang.app_title(),
            APP_VERSION,
            entry.name
        )));

        let ext_lower = entry.ext_upper.to_ascii_lowercase();

        // Native Interactive Markdown Document Reader (supports images, clickable <details>/<summary>, tables & links!)
        if MarkdownViewCtrl::is_markdown_ext(&ext_lower) {
            self.rapid_scrub_deadline = None;
            self.rapid_pending_full = false;
            self.gen_counter.fetch_add(1, Ordering::AcqRel);
            self.fg_decoding.store(false, Ordering::Release);
            self.pending_gpu_ops.push(GpuUploadOp::ClearMainFrame);
            match self.markdown.open(&entry.path, &self.engine) {
                Ok((evict_ids, uploads)) => {
                    for tid in evict_ids {
                        self.pending_gpu_ops.push(GpuUploadOp::EvictThumb(tid));
                    }
                    for (tid, w, h, rgba) in uploads {
                        self.pending_gpu_ops.push(GpuUploadOp::UploadThumb { id: tid, w, h, rgba });
                    }
                    let file_bytes = self.markdown.raw_bytes_len;
                    self.active_meta = Some(ActiveImageMeta {
                        path: entry.path.clone(),
                        width: 1200,
                        height: (self.markdown.line_count as u32).saturating_mul(22).max(600),
                        tex_width: 1200,
                        tex_height: 800,
                        file_bytes,
                        decode_ms: 2.0,
                        format_label: "Markdown 文档".into(),
                        backend_label: "Pure Rust Native MD".into(),
                        source_bits: 8,
                        chroma_label: "UTF-8 矢量排版".into(),
                        color_space: ColorSpaceTag::Srgb,
                        icc_label: "sRGB".into(),
                        is_raw_file: false,
                        is_psb_stream: false,
                        is_svg_vector: false,
                        is_pdf_doc: false,
                        pdf_page: 0,
                        pdf_total_pages: 0,
                        exif: ExifInfo::default(),
                        ai_meta: None,
                        comic_info: None,
                    });
                    self.loading_label = None;
                    self.loading_started_at = None;
                    self.dirty = true;
                    return;
                }
                Err(msg) => {
                    self.error_banner = Some(msg);
                    self.loading_label = None;
                    self.loading_started_at = None;
                    self.dirty = true;
                    return;
                }
            }
        }

        // Interactive Video Mode (libmpv zero-copy D3D11VA->D3D11 GPU decode + full transport bar!)
        // Apple QTVR cylindrical `.mov` panoramas bypass the video player to stitch into 360° panoramas!
        if next_is_video {
            self.rapid_scrub_deadline = None;
            self.rapid_pending_full = false;
            self.gen_counter.fetch_add(1, Ordering::AcqRel);
            self.fg_decoding.store(false, Ordering::Release);
            self.video.system_hdr_display = self.wide_gamut_hdr;
            if self.video.open(&entry.path, self.video_hwnd) {
                // Clear stale image/DWG main_tex immediately so it NEVER bleeds behind the video viewport!
                self.pending_gpu_ops.push(GpuUploadOp::ClearMainFrame);
                let file_bytes = std::fs::metadata(&entry.path).map(|m| m.len()).unwrap_or(0);
                self.active_meta = Some(ActiveImageMeta {
                    path: entry.path.clone(),
                    width: 1920,
                    height: 1080,
                    tex_width: 1920,
                    tex_height: 1080,
                    file_bytes,
                    decode_ms: 8.0,
                    format_label: format!("{} 视频", entry.ext_upper),
                    backend_label: if self.video.embedded_gpu {
                        "libmpv Zero-Copy D3D11VA".into()
                    } else {
                        "libmpv HWDec".into()
                    },
                    source_bits: 8,
                    chroma_label: "4:2:0 (探测中)".into(),
                    color_space: ColorSpaceTag::Srgb,
                    icc_label: "Rec.709 / sRGB".into(),
                    is_raw_file: false,
                    is_psb_stream: false,
                    is_svg_vector: false,
                    is_pdf_doc: false,
                    pdf_page: 0,
                    pdf_total_pages: 0,
                    exif: ExifInfo::default(),
                    ai_meta: None,
                    comic_info: None,
                });
                self.loading_label = None;
                self.loading_started_at = None;
                self.dirty = true;
                return;
            }
        }

        // Interactive 3D Model Viewer Mode (Orbit / Pan / Zoom / Wireframe / Auto-Rotate!)
        if Model3dCtrl::is_supported_ext(&ext_lower) {
            self.rapid_scrub_deadline = None;
            self.rapid_pending_full = false;
            self.gen_counter.fetch_add(1, Ordering::AcqRel);
            if self.model3d.load(&entry.path, &entry.ext_upper) {
                let file_bytes = std::fs::metadata(&entry.path).map(|m| m.len()).unwrap_or(0);
                let (rw, rh) = self.model3d_render_dims();
                let tri_cnt = self.model3d.scene.as_ref().map_or(0, |s| s.tri_count());

                // Upload full mesh ONCE to discrete GPU VRAM (RTX / Radeon / Arc D3D11 hardware 3D!)
                if self.use_gpu_mesh3d {
                    if let Some(scene) = self.model3d.scene.as_ref() {
                        let (verts, raw_batches, min_y, bed_half, textures) = scene.export_gpu_mesh();
                        let batches = raw_batches
                            .into_iter()
                            .map(|b| (b.start_vertex, b.vertex_count, b.tex_idx, b.double_sided, b.unlit))
                            .collect();
                        self.pending_gpu_ops.push(GpuUploadOp::UploadMesh3dGpu {
                            verts,
                            batches,
                            min_y,
                            bed_half,
                            textures,
                        });
                    }
                    // Render ONE tiny fast 220px snapshot purely for Histogram/Waveform scope!
                    if let Some(scope_f) = self.model3d.render_frame(220, 220, false) {
                        let nav = make_nav_thumb_rgba8(&scope_f, 220);
                        self.last_scope_rgba = Some(nav.clone());
                        self.scope = compute_scope_from_rgba(&nav.2, nav.0, nav.1);
                        if self.scope_waveform {
                            self.scope.ensure_waveform(&nav.2, nav.0, nav.1);
                        }
                        let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
                        self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                            id: THUMB_ID_SCOPE,
                            w: sw,
                            h: sh,
                            rgba: srgba,
                        });
                    }
                    self.active_meta = Some(ActiveImageMeta {
                        path: entry.path.clone(),
                        width: rw,
                        height: rh,
                        tex_width: rw,
                        tex_height: rh,
                        file_bytes,
                        decode_ms: 4.0,
                        format_label: format!("3D {} ({} tris)", entry.ext_upper, tri_cnt),
                        backend_label: "D3D11 Hardware GPU 3D".into(),
                        source_bits: 8,
                        chroma_label: "4:4:4 (RGB)".into(),
                        color_space: ColorSpaceTag::Srgb,
                        icc_label: "sRGB Studio".into(),
                        is_raw_file: false,
                        is_psb_stream: false,
                        is_svg_vector: false,
                        is_pdf_doc: false,
                        pdf_page: 0,
                        pdf_total_pages: 0,
                        exif: ExifInfo::default(),
                        ai_meta: None,
                        comic_info: None,
                    });
                    self.loading_label = None;
                    self.pending_gpu_ops.push(GpuUploadOp::ClearMainFrame);
                    self.dirty = true;
                    return;
                }

                if let Some(frame) = self.model3d.render_frame(rw, rh, true) {
                    let nav = make_nav_thumb_rgba8(&frame, 320);
                    self.last_scope_rgba = Some(nav.clone());
                    self.scope = compute_scope_from_rgba(&nav.2, nav.0, nav.1);
                    if self.scope_waveform {
                        self.scope.ensure_waveform(&nav.2, nav.0, nav.1);
                    }
                    let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
                    self.active_meta = Some(ActiveImageMeta {
                        path: entry.path.clone(),
                        width: frame.width,
                        height: frame.height,
                        tex_width: frame.width,
                        tex_height: frame.height,
                        file_bytes,
                        decode_ms: 12.0,
                        format_label: format!("3D {} ({} tris)", entry.ext_upper, tri_cnt),
                        backend_label: "Native Rust 3D Phong 2xSSAA".into(),
                        source_bits: 8,
                        chroma_label: "4:4:4 (RGB)".into(),
                        color_space: ColorSpaceTag::Srgb,
                        icc_label: "sRGB Studio".into(),
                        is_raw_file: false,
                        is_psb_stream: false,
                        is_svg_vector: false,
                        is_pdf_doc: false,
                        pdf_page: 0,
                        pdf_total_pages: 0,
                        exif: ExifInfo::default(),
                        ai_meta: None,
                        comic_info: None,
                    });
                    self.loading_label = None;
                    self.pending_gpu_ops.push(GpuUploadOp::UploadMainFrame {
                        frame,
                        color_tx: GpuColorTransform::Identity,
                    });
                    self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                        id: THUMB_ID_NAV,
                        w: nav.0,
                        h: nav.1,
                        rgba: nav.2,
                    });
                    self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                        id: THUMB_ID_SCOPE,
                        w: sw,
                        h: sh,
                        rgba: srgba,
                    });
                    self.dirty = true;
                    return;
                }
            }
        }

        let want_raw = self.raw_sensor_mode && entry.is_raw;
        self.prefetch_requested_for = None;

        // Instant (< 0.5 ms!) bidirectional VRAM handle swap if this exact file + mode is already in slide_cache!
        if !force_full_res && pdf_page == 0 {
            let cache_key = (entry.path.clone(), want_raw);
            if let Some((slot_id, pref)) = self.slide_cache.remove(&cache_key) {
                self.slide_cache_lru.retain(|k| k != &cache_key);
                let park_slot_id = self.park_active_into_slide_cache(&entry.path);
                self.gen_counter.fetch_add(1, Ordering::AcqRel);
                self.fg_decoding.store(false, Ordering::Release);
                self.rapid_scrub_deadline = None;
                self.rapid_pending_full = false;
                self.pdf_page = pref.meta.pdf_page;
                self.pdf_total_pages = pref.meta.pdf_total_pages;
                let pref_path = pref.meta.path.clone();
                let pref_page = pref.meta.pdf_page;
                self.active_color_tx = pref.color_tx.clone();
                self.last_scope_rgba = Some(pref.nav_rgba.clone());
                self.active_meta = Some(pref.meta);
                self.maybe_auto_enter_pano();
                self.try_activate_gpu_cad(&pref_path);
                self.try_activate_gpu_vector2d(&pref_path, pref_page);
                self.try_start_animation(&pref_path);
                self.loading_label = None;
                self.loading_started_at = None;
                self.error_banner = None;
                self.scope = pref.scope;
                self.last_fg_settled_at = Instant::now();
                let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
                self.pending_gpu_ops.push(GpuUploadOp::PromotePrefetchToMain {
                    slot_id,
                    park_slot_id,
                    color_tx: pref.color_tx,
                });
                self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                    id: THUMB_ID_SCOPE,
                    w: sw,
                    h: sh,
                    rgba: srgba,
                });
                self.sync_nav_thumb();
                self.dirty = true;
                return;
            }
        }

        // Park outgoing crisp image into slide_cache BEFORE decoding new image so pressing `←` is < 0.5 ms!
        if !force_full_res && pdf_page == 0 {
            if let Some(park_id) = self.park_active_into_slide_cache(&entry.path) {
                self.pending_gpu_ops.push(GpuUploadOp::ParkMainToCache { slot_id: park_id });
            }
        }

        // ALWAYS swap the preview canvas immediately when a filmstrip thumbnail proxy is cached
        // (whether slow or fast Left/Right arrow navigation), so the preview NEVER stays stuck on the previous image!
        if !force_full_res && pdf_page == 0 {
            if let Some((tw, th, trgba)) = self.thumb_rgba_cache.get(&entry_idx) {
                let proxy_frame = FrameImage {
                    width: *tw,
                    height: *th,
                    full_width: *tw,
                    full_height: *th,
                    pixels: PixelBuffer::Rgba8(trgba.clone()),
                    color_space: ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: jojiu_core::FrameMetrics {
                        format_label: "极速预览".into(),
                        backend_label: "Instant Canvas Swap".into(),
                        source_bits: 8,
                        ..Default::default()
                    },
                };
                self.active_meta = Some(ActiveImageMeta {
                    path: entry.path.clone(),
                    width: *tw,
                    height: *th,
                    tex_width: *tw,
                    tex_height: *th,
                    file_bytes: 0,
                    decode_ms: 0.5,
                    format_label: if rapid_scrub { "高速连切预览".into() } else { "瞬切加载中...".into() },
                    backend_label: "Instant Swap".into(),
                    source_bits: 8,
                    chroma_label: "...".into(),
                    color_space: ColorSpaceTag::Srgb,
                    icc_label: "sRGB".into(),
                    is_raw_file: entry.is_raw,
                    is_psb_stream: false,
                    is_svg_vector: false,
                    is_pdf_doc: false,
                    pdf_page: 0,
                    pdf_total_pages: 0,
                    exif: ExifInfo::default(),
                    ai_meta: None,
                    comic_info: None,
                });
                self.pending_gpu_ops.push(GpuUploadOp::UploadMainFrame {
                    frame: proxy_frame,
                    color_tx: GpuColorTransform::Identity,
                });
            }
        }

        if rapid_scrub {
            self.rapid_scrub_deadline = Some(now + Duration::from_millis(45));
            self.rapid_pending_full = true;
        } else {
            self.rapid_scrub_deadline = None;
            self.rapid_pending_full = false;
        }

        let gen = self.gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
        self.submit_decode(DecodeRequestMsg::Load {
            gen,
            path: entry.path,
            raw_sensor_mode: want_raw,
            wide_gamut_hdr: self.wide_gamut_hdr,
            rapid_preview: rapid_scrub,
            force_full_res,
            pdf_page,
            doc_continuous: self.doc_view_mode == DocViewMode::ContinuousScroll,
        });
        self.dirty = true;
    }

    pub fn step_file(&mut self, delta: isize) {
        if self.filtered_indices.is_empty() {
            return;
        }
        self.last_step_dir = if delta < 0 { -1 } else { 1 };
        let cur_fpos = self
            .selected_entry
            .and_then(|sel| self.filtered_indices.iter().position(|&i| i == sel))
            .unwrap_or(0);
        let len = self.filtered_indices.len() as isize;
        let next_fpos = (cur_fpos as isize + delta).rem_euclid(len) as usize;
        let next_entry = self.filtered_indices[next_fpos];
        self.select_entry(next_entry);
    }

    /// Activate zero-latency hardware/spatial-indexed vector CAD rendering whenever the active file is `.dwg` / `.dxf`.
    /// Must run on BOTH fresh decodes (`FrameReady`) AND prefetch hits (`PromotePrefetchToMain`) so DWG never drops to slow CPU ROI!
    fn try_activate_gpu_cad(&mut self, path: &Path) {
        self.active_gpu_cad = false;
        let is_cad = (self.use_gpu_mesh3d || self.use_gpu_cad)
            && path.extension().and_then(|s| s.to_str()).map_or(false, |e| {
                e.eq_ignore_ascii_case("dwg") || e.eq_ignore_ascii_case("dxf")
            });
        if is_cad {
            if let Some(cad_gpu) = jojiu_codec::dwg_dec::export_gpu_cad(path) {
                let texts = cad_gpu
                    .texts
                    .iter()
                    .map(|t| {
                        (
                            t.u,
                            t.v,
                            t.h_norm,
                            t.angle_deg,
                            t.color,
                            t.anchor,
                            t.v_offset_em,
                            t.text.clone(),
                        )
                    })
                    .collect();
                self.pending_gpu_ops.push(GpuUploadOp::UploadCadGpu {
                    line_verts: cad_gpu.line_verts.clone(),
                    fill_verts: cad_gpu.fill_verts.clone(),
                    texts,
                });
                self.active_gpu_cad = true;
                return;
            }
        }
        self.pending_gpu_ops.push(GpuUploadOp::ClearCadGpu);
    }

    /// Activate DWG-grade zero-latency hardware 2D vector rendering (Direct2D 1.1 GPU on Windows /
    /// CoreGraphics frustum-culled CGPath on macOS) for `.svg`, `.svgz`, `.cdr`, `.eps`, `.ps`.
    /// Must run on BOTH fresh decodes (`FrameReady`) AND prefetch hits (`PromotePrefetchToMain`)!
    fn try_activate_gpu_vector2d(&mut self, path: &Path, page_index: u32) {
        self.active_gpu_vector2d = false;
        let is_vec2d = self
            .active_meta
            .as_ref()
            .map_or(false, |m| m.is_svg_vector)
            && path.extension().and_then(|s| s.to_str()).map_or(false, |e| {
                e.eq_ignore_ascii_case("svg")
                    || e.eq_ignore_ascii_case("svgz")
                    || e.eq_ignore_ascii_case("cdr")
                    || e.eq_ignore_ascii_case("eps")
                    || e.eq_ignore_ascii_case("ps")
            });
        if is_vec2d {
            if let Some(scene) = jojiu_codec::vector_dec::export_gpu_vector2d_for_path(path, page_index) {
                self.pending_gpu_ops.push(GpuUploadOp::UploadVector2dGpu(scene));
                self.active_gpu_vector2d = true;
                return;
            }
        }
        self.pending_gpu_ops.push(GpuUploadOp::ClearVector2dGpu);
    }

    /// Asynchronously load all animation frames for `.gif`, animated `.webp`, `.apng`, `.avifs`,
    /// `.heics`/`.heifs`, `.flc`/`.fli`, `.mng`, and Amiga `.anim` on BOTH fresh decodes (`FrameReady`)
    /// AND prefetch hits (`PromotePrefetchToMain`).
    fn try_start_animation(&mut self, path: &Path) {
        self.anim_frames.clear();
        self.anim_idx = 0;
        self.anim_playing = false;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let fmt_is_anim = self.active_meta.as_ref().map_or(false, |m| {
            let fl = m.format_label.to_ascii_uppercase();
            fl.contains("GIF")
                || fl.contains("APNG")
                || fl.contains("WEBP")
                || fl.contains("AVIF")
                || fl.contains("FLC")
                || fl.contains("FLI")
                || fl.contains("MNG")
                || fl.contains("ANIM")
        });
        if matches!(
            ext.as_str(),
            "gif"
                | "webp"
                | "apng"
                | "png"
                | "gifv"
                | "mng"
                | "avifs"
                | "avif"
                | "heics"
                | "heifs"
                | "flc"
                | "fli"
                | "anim"
        ) || fmt_is_anim
        {
            let gen = self.gen_counter.load(Ordering::Acquire);
            let _ = self.anim_req_tx.send((gen, path.to_path_buf()));
        }
    }

    /// Update `active_meta` while preserving exact relative zoom & screen-space pan whenever
    /// the SAME file changes resolution (e.g. `960×540` embedded preview <-> `8064×4536` RAW)!
    fn apply_active_meta(&mut self, meta: ActiveImageMeta) {
        let same_file = self.active_meta.as_ref().map_or(false, |old| old.path == meta.path);
        let old_dims = self.active_meta.as_ref().map(|old| (old.width, old.height));
        let new_dims = (meta.width, meta.height);
        if same_file && old_dims != Some(new_dims) && !self.zoom_fit {
            let old_fit = self.fit_zoom().max(1e-5);
            let old_rel = self.zoom / old_fit;
            let old_anim_rel = self.zoom_anim.map(|a| (a.start_zoom / old_fit, a.target_zoom / old_fit));
            self.active_meta = Some(meta);
            let new_fit = self.fit_zoom().max(1e-5);
            self.zoom = (old_rel * new_fit).clamp(0.01, 64.0);
            if let (Some(anim), Some((sr, tr))) = (self.zoom_anim.as_mut(), old_anim_rel) {
                anim.start_zoom = (sr * new_fit).clamp(0.01, 64.0);
                anim.target_zoom = (tr * new_fit).clamp(0.01, 64.0);
            }
        } else {
            self.active_meta = Some(meta);
        }
    }

    /// Poll background worker completions, 60FPS smooth zoom animations, video frames, 3D orbit & rapid-scrub recovery.
    pub fn poll_background(&mut self) -> bool {
        let mut changed = false;

        // Slideshow with configurable 0–10s interval and smooth global fade-out -> fade-in transition!
        if self.slideshow_active && self.filtered_indices.len() > 1 {
            let interval = self.slideshow_interval_sec.clamp(0.0, 10.0) as f64;
            let elapsed = self.playback_last_step.elapsed().as_secs_f64();
            if self.global_fade_enabled && interval >= 0.45 {
                let fade_out_sec = 0.24_f64.min(interval * 0.35);
                if self.slideshow_fade_phase == 0 && elapsed >= (interval - fade_out_sec).max(0.08) {
                    self.slideshow_fade_phase = 1;
                    changed = true;
                }
                if self.slideshow_fade_phase == 1 && (self.canvas_fade_alpha <= 0.02 || elapsed >= interval) {
                    self.step_file(1);
                    self.slideshow_fade_phase = 0;
                    self.playback_last_step = Instant::now();
                    self.canvas_fade_alpha = 0.0;
                    changed = true;
                }
            } else if elapsed >= interval.max(0.06) {
                self.step_file(1);
                self.slideshow_fade_phase = 0;
                self.playback_last_step = Instant::now();
                self.canvas_fade_alpha = 1.0;
                changed = true;
            }
        } else if self.slideshow_fade_phase != 0 {
            self.slideshow_fade_phase = 0;
        }

        // 0-pre. Poll async non-blocking video single-frame PNG exporter
        while let Ok((gen, path, label, frames)) = self.anim_res_rx.try_recv() {
            let cur_gen = self.gen_counter.load(Ordering::Acquire);
            if gen == cur_gen
                && !frames.is_empty()
                && self.active_meta.as_ref().map_or(false, |m| m.path == path)
            {
                let count = frames.len();
                if let Some(meta) = self.active_meta.as_mut() {
                    meta.format_label = format!("{label} ({count} 帧)");
                }
                self.anim_frames = frames;
                self.anim_idx = 0;
                self.anim_playing = true;
                self.anim_last_tick = Instant::now();
                changed = true;
            }
        }
        // Advance animated GIF / WebP / APNG loop smoothly at exact per-frame authored delay!
        if !self.anim_frames.is_empty() && self.anim_playing {
            let delay_ms = self.anim_frames[self.anim_idx].3.max(16) as u64;
            let elapsed_ms = self.anim_last_tick.elapsed().as_millis() as u64;
            if elapsed_ms >= delay_ms {
                self.anim_idx = (self.anim_idx + 1) % self.anim_frames.len();
                let overshoot = (elapsed_ms - delay_ms).min(delay_ms);
                self.anim_last_tick = Instant::now() - Duration::from_millis(overshoot);
                let (w, h, ref rgba, _) = self.anim_frames[self.anim_idx];
                self.pending_gpu_ops.push(GpuUploadOp::UpdateAnimFrame {
                    width: w,
                    height: h,
                    rgba: Arc::clone(rgba),
                });
                changed = true;
            }
        }
        if self.video_export_rx.is_some() {
            let mut msgs = Vec::new();
            let mut disconnected = false;
            if let Some(rx) = self.video_export_rx.as_ref() {
                loop {
                    match rx.try_recv() {
                        Ok(m) => msgs.push(m),
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
            }
            let mut clear_rx = disconnected;
            for msg in msgs {
                match msg {
                    VideoExportMsg::Started => {
                        self.show_toast(if self.lang.is_zh() {
                            "正在后台导出当前视频单帧 PNG..."
                        } else {
                            "Exporting lossless PNG frame in background..."
                        });
                        changed = true;
                    }
                    VideoExportMsg::Finished(Ok((_p, w, h))) => {
                        self.show_toast(if self.lang.is_zh() {
                            format!("✓ 已导出当前视频无损原画 PNG ({w}×{h})")
                        } else {
                            format!("✓ Exported lossless PNG frame ({w}×{h})")
                        });
                        clear_rx = true;
                        changed = true;
                    }
                    VideoExportMsg::Finished(Err(err)) => {
                        self.show_toast(if self.lang.is_zh() {
                            format!("⚠ 导出单帧 PNG 失败: {err}")
                        } else {
                            format!("⚠ Failed to export PNG frame: {err}")
                        });
                        clear_rx = true;
                        changed = true;
                    }
                    VideoExportMsg::Cancelled => {
                        clear_rx = true;
                    }
                }
            }
            if clear_rx {
                self.video_export_rx = None;
            }
        }

        // 0a. Advance 60FPS damped zoom/pan animation
        if let Some(anim) = self.zoom_anim {
            let (z, px, py, done) = anim.eval();
            self.zoom = z;
            self.pan_x = px;
            self.pan_y = py;
            if done {
                self.zoom_fit = anim.target_fit;
                self.zoom_anim = None;
            }
            changed = true;
        }

        // 0a2. Advance silky 60FPS fade-in/out animations + Panorama 60FPS smooth FOV & slow auto-rotate!
        let dt_sec = self.last_fade_tick.elapsed().as_secs_f32().clamp(0.001, 0.06);
        self.last_fade_tick = Instant::now();
        if self.pano_mode != PanoMode::Off {
            let fov_diff = self.pano_fov_target - self.pano_fov_deg;
            if fov_diff.abs() > 0.02 {
                let k = 1.0 - (-18.0 * dt_sec).exp();
                self.pano_fov_deg += fov_diff * k;
                changed = true;
            } else if fov_diff.abs() > 0.0001 {
                self.pano_fov_deg = self.pano_fov_target;
                changed = true;
            }
            if self.pano_auto_dir != (0, 0) && !self.dragging_canvas {
                let spd = self.pano_auto_speed.clamp(0.01, 2.5);
                self.pano_yaw += self.pano_auto_dir.0 as f32 * spd * dt_sec;
                self.pano_pitch = (self.pano_pitch + self.pano_auto_dir.1 as f32 * spd * 0.7 * dt_sec).clamp(-1.48, 1.48);
                changed = true;
            }
        }
        let canvas = self.canvas_rect();
        let modal_open = self.show_about
            || self.show_oss_notices
            || self.show_image_info
            || self.show_shortcuts
            || self.show_assoc_guide
            || self.show_app_menu;
        let in_canvas = canvas.contains(self.mouse_x, self.mouse_y) && !modal_open;
        // Strictly disjoint, compact hot zones so NO floating overlay can ever interfere or misclick:
        // - Bottom-left corner (52×28): Status-bar restore micro-triangle ONLY
        // - Above bottom-left (56×50): Compact 22×22 `?` Shortcuts circle ONLY
        // - Top-left corner (52×38): Collapsed Navigator / 3D-Cube micro-triangle ONLY
        // - Mid-left / Mid-right (64px wide, mid_y ± 76px): Prev / Next image arrows ONLY
        let in_sb_corner = !modal_open
            && !self.show_status_bar
            && self.mouse_x <= 52.0
            && self.mouse_y >= self.win_h - 28.0;
        let in_help_zone = in_canvas
            && !in_sb_corner
            && self.mouse_x < canvas.x + 56.0
            && self.mouse_y >= canvas.bottom() - 74.0
            && self.mouse_y < canvas.bottom() - 24.0;
        let in_top_left_corner = in_canvas
            && self.mouse_x <= canvas.x + 52.0
            && self.mouse_y <= canvas.y + 38.0;
        let arrow_mid_y = canvas.y + canvas.h * 0.5;
        let in_arrow_vband = (self.mouse_y - arrow_mid_y).abs() <= 76.0
            && self.mouse_y > canvas.y + 64.0
            && self.mouse_y < canvas.bottom() - 84.0;
        let want_left = if self.entries.len() > 1
            && self.pano_mode == PanoMode::Off
            && in_canvas
            && !in_help_zone
            && !in_top_left_corner
            && !in_sb_corner
            && in_arrow_vband
            && self.mouse_x < canvas.x + 64.0
        {
            1.0
        } else {
            0.0
        };
        let in_3d_top_right = self.model3d.scene.is_some()
            && (self.mouse_y < canvas.y + 84.0
                || self.model3d.style_panel_open
                || self.model3d.style_panel_alpha > 0.05);
        let want_right = if self.entries.len() > 1
            && self.pano_mode == PanoMode::Off
            && in_canvas
            && !in_3d_top_right
            && in_arrow_vband
            && self.mouse_x > canvas.right() - 64.0
        {
            1.0
        } else {
            0.0
        };
        let want_help = if self.pano_mode == PanoMode::Off && in_help_zone {
            1.0
        } else {
            0.0
        };
        let want_tb_toggle = if !modal_open
            && (self.mouse_x - self.win_w * 0.5).abs() <= 56.0
            && self.mouse_y <= 24.0
        {
            1.0
        } else {
            0.0
        };
        let want_nav_tab = if self.nav_collapsed && self.nav_alpha <= 0.12 && in_top_left_corner {
            1.0
        } else {
            0.0
        };
        let want_cube_tab = if self.model3d.scene.is_some()
            && self.model3d.cube_collapsed
            && self.model3d.cube_alpha <= 0.12
            && in_top_left_corner
        {
            1.0
        } else {
            0.0
        };
        let want_status_tab = if in_sb_corner { 1.0 } else { 0.0 };
        let want_pano_hud = if self.pano_mode != PanoMode::Off {
            let near_bottom = in_canvas && self.mouse_y > canvas.bottom() - 150.0;
            if near_bottom || self.show_pano_menu || self.pano_speed_focused {
                1.0
            } else {
                0.0
            }
        } else {
            0.0
        };
        let global_fade = self.global_fade_enabled;
        let step_alpha = |cur: &mut f32, target: f32, dt: f32| -> bool {
            if !global_fade {
                if (*cur - target).abs() > 0.0001 {
                    *cur = target;
                    return true;
                }
                return false;
            }
            let speed = if target > *cur { 9.0 } else { 6.2 };
            let next = if target > *cur {
                (*cur + dt * speed).min(target)
            } else {
                (*cur - dt * speed).max(target)
            };
            if (next - *cur).abs() > 0.001 {
                *cur = next;
                true
            } else {
                false
            }
        };
        // Global Canvas / Slideshow Fade-In & Fade-Out (obeys `global_fade_enabled`!)
        let want_canvas_fade = if self.slideshow_active && self.slideshow_fade_phase == 1 && global_fade {
            0.0
        } else {
            1.0
        };
        if !global_fade {
            if (self.canvas_fade_alpha - 1.0).abs() > 0.0001 {
                self.canvas_fade_alpha = 1.0;
                changed = true;
            }
        } else {
            let speed = if want_canvas_fade > self.canvas_fade_alpha { 5.2 } else { 4.6 };
            let next = if want_canvas_fade > self.canvas_fade_alpha {
                (self.canvas_fade_alpha + dt_sec * speed).min(want_canvas_fade)
            } else {
                (self.canvas_fade_alpha - dt_sec * speed).max(want_canvas_fade)
            };
            if (next - self.canvas_fade_alpha).abs() > 0.001 {
                self.canvas_fade_alpha = next;
                changed = true;
            }
        }
        if step_alpha(&mut self.arrow_left_alpha, want_left, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.arrow_right_alpha, want_right, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.help_btn_alpha, want_help, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.toolbar_toggle_alpha, want_tb_toggle, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.nav_tab_alpha, want_nav_tab, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.status_tab_alpha, want_status_tab, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.model3d.cube_tab_alpha, want_cube_tab, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.pano_hud_alpha, want_pano_hud, dt_sec) {
            changed = true;
        }
        // Silky 60FPS fade-in/out for ALL expandable panels, popups & Settings modal!
        if step_alpha(&mut self.settings_alpha, if self.show_app_menu { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.inspector_alpha, if self.show_inspector && self.pano_mode == PanoMode::Off { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        let want_strip = if self.is_filmstrip_visible() { 1.0 } else { 0.0 };
        if step_alpha(&mut self.filmstrip_alpha, want_strip, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.status_bar_alpha, if self.show_status_bar { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.nav_alpha, if self.nav_collapsed { 0.0 } else { 1.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.model3d.style_panel_alpha, if self.model3d.style_panel_open { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.model3d.cube_alpha, if self.model3d.cube_collapsed { 0.0 } else { 1.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.zoom_menu_alpha, if self.show_zoom_menu && !self.toolbar_collapsed { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.pano_menu_alpha, if self.show_pano_menu && !self.toolbar_collapsed { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.fc_menu_alpha, if self.show_fc_menu { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.settings_lang_alpha, if self.show_app_menu && self.settings_lang_open { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.doc_view_menu_alpha, if self.show_doc_view_menu { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if step_alpha(&mut self.video.speed_menu_alpha, if self.video.speed_menu_open { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if let Some(m) = self.context_menu.clone() {
            self.last_context_menu = Some(m);
        }
        if step_alpha(&mut self.context_menu_alpha, if self.context_menu.is_some() { 1.0 } else { 0.0 }, dt_sec) {
            changed = true;
        }
        if self.context_menu.is_none() && self.context_menu_alpha <= 0.01 {
            self.last_context_menu = None;
        }

        // 0b. Rapid-scrub stop detector: <= 45 ms after user stops holding arrow keys / rapid clicking,
        //     automatically restore 100% lossless full original resolution!
        if let Some(deadline) = self.rapid_scrub_deadline {
            if Instant::now() >= deadline && self.rapid_pending_full {
                self.rapid_scrub_deadline = None;
                self.rapid_pending_full = false;
                if let Some(sel) = self.selected_entry {
                    if let Some(entry) = self.entries.get(sel).cloned() {
                        let want_raw = self.raw_sensor_mode && entry.is_raw;
                        let gen = self.gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
                        self.submit_decode(DecodeRequestMsg::Load {
                            gen,
                            path: entry.path,
                            raw_sensor_mode: want_raw,
                            wide_gamut_hdr: self.wide_gamut_hdr,
                            rapid_preview: false,
                            force_full_res: self.pano_mode != PanoMode::Off,
                            pdf_page: self.pdf_page,
                            doc_continuous: self.doc_view_mode == DocViewMode::ContinuousScroll,
                        });
                        changed = true;
                    }
                }
            }
        }

        // 0b2. Watchdog safety guard: never allow "正在解码..." badge to remain stuck if worker already settled!
        if self.loading_label.is_some()
            && !self.fg_decoding.load(Ordering::Acquire)
            && !self.rapid_pending_full
            && self
                .loading_started_at
                .map_or(true, |t| t.elapsed() >= Duration::from_millis(250))
        {
            self.loading_label = None;
            self.loading_started_at = None;
            changed = true;
        }

        // 0c. Advance live libmpv Video playback (60 FPS smooth playhead + zoom/pan easing + live scopes!)
        if self.video.player.is_some() {
            self.video.system_hdr_display = self.wide_gamut_hdr;
            let prev_t = self.video.time_sec;
            let prev_dur = self.video.duration_sec;
            let prev_ready = self.video.first_frame_ready;
            let prev_hdr_lbl = self.video.hdr_transfer_label.clone();
            if self.video.tick_zoom_pan(dt_sec) {
                changed = true;
            }
            let frame_opt = self.video.poll_frame();
            if !prev_ready && self.video.first_frame_ready {
                self.video_freeze_tex = false;
                changed = true;
            }
            if let Some(m) = &mut self.active_meta {
                if self.video.video_dims.0 >= 16 && self.video.video_dims.1 >= 16 {
                    if m.width != self.video.video_dims.0 || m.height != self.video.video_dims.1 {
                        m.width = self.video.video_dims.0;
                        m.height = self.video.video_dims.1;
                        m.tex_width = self.video.video_dims.0;
                        m.tex_height = self.video.video_dims.1;
                        changed = true;
                    }
                }
                if !self.video.chroma_label.is_empty() && m.chroma_label != self.video.chroma_label {
                    m.chroma_label = self.video.chroma_label.clone();
                    m.source_bits = self.video.source_bits;
                    changed = true;
                }
                if !self.video.hdr_transfer_label.is_empty() && prev_hdr_lbl != self.video.hdr_transfer_label {
                    m.icc_label = format!("{} · {}", self.video.hdr_transfer_label, self.video.hdr_primaries_label);
                    changed = true;
                }
            }
            if (self.video.time_sec - prev_t).abs() > 0.0005 || (self.video.duration_sec - prev_dur).abs() > 0.01 {
                changed = true;
            }
            if let Some(frame) = frame_opt {
                let fw = frame.width;
                let fh = frame.height;
                if let Some(m) = &mut self.active_meta {
                    if self.video.video_dims.0 >= 16 && self.video.video_dims.1 >= 16 {
                        m.width = self.video.video_dims.0;
                        m.height = self.video.video_dims.1;
                    } else {
                        m.width = fw;
                        m.height = fh;
                    }
                    m.tex_width = fw;
                    m.tex_height = fh;
                }
                if self.show_inspector
                    && self.insp_show_scope
                    && self.last_video_nav_at.elapsed() >= Duration::from_millis(450)
                {
                    self.last_video_nav_at = Instant::now();
                    let nav = make_nav_thumb_rgba8(&frame, 240);
                    self.last_scope_rgba = Some(nav.clone());
                    self.scope = compute_scope_from_rgba(&nav.2, nav.0, nav.1);
                    if self.scope_waveform {
                        self.scope.ensure_waveform(&nav.2, nav.0, nav.1);
                    }
                    let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
                    self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                        id: THUMB_ID_NAV,
                        w: nav.0,
                        h: nav.1,
                        rgba: nav.2,
                    });
                    self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                        id: THUMB_ID_SCOPE,
                        w: sw,
                        h: sh,
                        rgba: srgba,
                    });
                }
                if let PixelBuffer::Rgba8(rgba) = frame.pixels {
                    self.pending_gpu_ops.push(GpuUploadOp::UpdateVideoFrame {
                        width: fw,
                        height: fh,
                        rgba,
                    });
                }
                changed = true;
            } else if self.video.embedded_gpu {
                // Live throttled (~6.7 Hz, 0 Hz when hidden!) Histogram & DaVinci Waveform for GPU embedded video!
                let scope_vis = self.show_inspector && self.insp_show_scope;
                if let Some((sw_f, sh_f, rgba_f)) = self.video.poll_live_scope_rgba(scope_vis) {
                    self.last_scope_rgba = Some((sw_f, sh_f, rgba_f.clone()));
                    self.scope = compute_scope_from_rgba(&rgba_f, sw_f, sh_f);
                    if self.scope_waveform {
                        self.scope.ensure_waveform(&rgba_f, sw_f, sh_f);
                    }
                    let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
                    self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                        id: THUMB_ID_SCOPE,
                        w: sw,
                        h: sh,
                        rgba: srgba,
                    });
                    changed = true;
                }
            }
        }

        // 0d. Advance interactive 3D orbit / auto-spin renderer:
        // On Windows D3D11 (`use_gpu_mesh3d`), ZERO CPU rasterization — renders directly on discrete GPU @ 120-240 FPS!
        if self.model3d.scene.is_some() {
            if self.model3d.auto_rotate {
                let dt = self.model3d.last_tick.elapsed().as_secs_f32().min(0.05);
                self.model3d.last_tick = Instant::now();
                self.model3d.spin_auto_rotate(dt);
            }
            if self.model3d.dirty {
                if self.use_gpu_mesh3d {
                    self.model3d.dirty = false;
                    changed = true;
                } else {
                    let interactive = self.dragging_canvas
                        || self.dragging_3d_pan
                        || self.model3d.dragging_cube
                        || self.model3d.auto_rotate;
                    let (base_w, base_h) = self.model3d_render_dims();
                    let (rw, rh, use_ssaa) = if interactive {
                        let s = (680.0 / base_w.max(1) as f32).min(460.0 / base_h.max(1) as f32).min(1.0);
                        (
                            ((base_w as f32 * s).round() as u32).max(240),
                            ((base_h as f32 * s).round() as u32).max(180),
                            false,
                        )
                    } else {
                        let s = (1280.0 / base_w.max(1) as f32).min(860.0 / base_h.max(1) as f32).min(1.0);
                        (
                            ((base_w as f32 * s).round() as u32).max(320),
                            ((base_h as f32 * s).round() as u32).max(240),
                            true,
                        )
                    };
                    if let Some(frame) = self.model3d.render_frame(rw, rh, use_ssaa) {
                        if let Some(m) = &mut self.active_meta {
                            m.width = frame.width;
                            m.height = frame.height;
                            m.tex_width = frame.width;
                            m.tex_height = frame.height;
                        }
                        self.pending_gpu_ops.push(GpuUploadOp::UploadMainFrame {
                            frame,
                            color_tx: GpuColorTransform::Identity,
                        });
                        changed = true;
                    }
                }
            }
        }

        let cur_scan_gen = self.folder_scan_gen.load(Ordering::Acquire);
        while let Ok(smsg) = self.folder_scan_rx.try_recv() {
            match smsg {
                FolderScanMsg::FirstFile { scan_gen, path } => {
                    if scan_gen != cur_scan_gen || !self.entries.is_empty() {
                        continue;
                    }
                    let mut e = MediaEntry::from_path(path);
                    e.rating = self.ratings.get(&e.path).copied().unwrap_or(0);
                    self.entries.push(e);
                    self.rebuild_filtered_indices();
                    self.select_entry(0);
                    changed = true;
                }
                FolderScanMsg::Complete { scan_gen, root_dir, files } => {
                    if scan_gen != cur_scan_gen {
                        continue;
                    }
                    let active_path = self
                        .selected_entry
                        .and_then(|i| self.entries.get(i))
                        .map(|e| e.path.clone())
                        .or_else(|| self.active_meta.as_ref().map(|m| m.path.clone()));
                    if files.is_empty() && self.entries.is_empty() {
                        self.loading_label = None;
                        self.loading_started_at = None;
                        changed = true;
                        continue;
                    }
                    if !files.is_empty() {
                        // Clear index-keyed thumb maps cleanly since entry indices shift after full natural sort
                        for idx in self.loaded_thumbs.drain(..) {
                            self.pending_gpu_ops
                                .push(GpuUploadOp::EvictThumb(THUMB_ID_STRIP_BASE + idx as u64));
                        }
                        self.loaded_thumb_set.clear();
                        self.thumb_dims.clear();
                        self.thumb_rgba_cache.clear();
                        self.thumb_3d_spin.clear();
                        self.inflight_thumbs.clear();
                        if let Ok(mut q) = self.thumb_queue.0.lock() {
                            q.clear();
                        }
                        if let Ok(mut vq) = self.video_thumb_queue.0.lock() {
                            vq.clear();
                        }
                        self.current_root_dir = root_dir;
                        self.entries = files
                            .into_iter()
                            .map(|p| {
                                let mut e = MediaEntry::from_path(p);
                                e.rating = self.ratings.get(&e.path).copied().unwrap_or(0);
                                e
                            })
                            .collect();
                        self.rebuild_filtered_indices();
                        if let Some(ap) = active_path {
                            if let Some(new_pos) = self.entries.iter().position(|e| e.path == ap) {
                                // Seamlessly remap selection WITHOUT re-decoding or flashing the active photo!
                                self.selected_entry = Some(new_pos);
                                self.selected_entries.clear();
                                self.selected_entries.insert(new_pos);
                                self.selection_anchor = Some(new_pos);
                                if let Some(fpos) = self.filtered_indices.iter().position(|&i| i == new_pos) {
                                    let (card_w, _, card_step) = self.filmstrip_card_metrics();
                                    let visible_w = (self.win_w - space::SECTION * 2.0).max(120.0);
                                    let total_w = (self.filtered_indices.len().saturating_sub(1)) as f32 * card_step + card_w;
                                    let max_sx = (total_w - visible_w).max(0.0);
                                    let center_target = fpos as f32 * card_step + card_w * 0.5 - visible_w * 0.5;
                                    self.filmstrip_scroll_x = center_target.clamp(0.0, max_sx);
                                }
                            } else if !self.entries.is_empty() {
                                self.select_entry(0);
                            }
                        } else if !self.entries.is_empty() {
                            self.select_entry(0);
                        }
                        changed = true;
                    }
                }
            }
        }

        // Non-blocking native Open File dialog completion (keeps Win32 message loop 100% responsive on 512 MB VMs!)
        if let Some(rx) = &self.open_dialog_rx {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    self.open_dialog_rx = None;
                    self.open_path(path);
                    changed = true;
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.open_dialog_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if self.zoom_input_active || self.slideshow_input_active {
            let caret_on = (self.input_caret_epoch.elapsed().as_millis() / 530) % 2 == 0;
            if caret_on != self.input_caret_last_on {
                self.input_caret_last_on = caret_on;
                changed = true;
            }
        }

        // One-shot crisp settle frame 65 ms after dragging/zooming stops (restores 100% exact Lanczos-3!)
        if self.motion_settle_pending && !self.is_canvas_in_motion() {
            self.motion_settle_pending = false;
            changed = true;
        }

        let cur_gen = self.gen_counter.load(Ordering::Acquire);

        while let Ok(msg) = self.decode_rx.try_recv() {
            match msg {
                DecodeResultMsg::OverviewReady {
                    gen,
                    meta,
                    frame,
                    color_tx,
                    scope,
                    nav_rgba,
                    refining_label,
                } => {
                    if gen != cur_gen {
                        continue;
                    }
                    self.record_lut_key(&color_tx);
                    self.active_color_tx = color_tx.clone();
                    self.apply_active_meta(meta);
                    self.maybe_auto_enter_pano();
                    self.loading_label = refining_label;
                    self.error_banner = None;
                    self.last_scope_rgba = Some(nav_rgba.clone());
                    self.scope = scope;
                    if self.scope_waveform {
                        self.scope.ensure_waveform(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
                    }
                    if self.loading_label.is_none() {
                        self.loading_started_at = None;
                        self.last_fg_settled_at = Instant::now();
                    }
                    let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
                    self.pending_gpu_ops.push(GpuUploadOp::UploadMainFrame { frame, color_tx });
                    self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                        id: THUMB_ID_SCOPE,
                        w: sw,
                        h: sh,
                        rgba: srgba,
                    });
                    self.sync_nav_thumb();
                    self.engine.cache.clear();
                    if self.allow_auto_working_set_trim() {
                        trim_process_working_set();
                    }
                    changed = true;
                }
                DecodeResultMsg::FrameReady {
                    gen,
                    meta,
                    frame,
                    color_tx,
                    scope,
                    nav_rgba,
                } => {
                    if gen != cur_gen {
                        continue;
                    }
                    self.record_lut_key(&color_tx);
                    self.active_color_tx = color_tx.clone();
                    self.pdf_page = meta.pdf_page;
                    self.pdf_total_pages = meta.pdf_total_pages;
                    let is_doc_ready = meta.is_pdf_doc;
                    let ready_page = meta.pdf_page;
                    let ready_path = meta.path.clone();
                    let is_same_psb_upgrade = self
                        .active_meta
                        .as_ref()
                        .map_or(false, |old| old.path == ready_path && old.is_psb_stream);
                    self.apply_active_meta(meta);
                    self.maybe_auto_enter_pano();
                    self.try_activate_gpu_cad(&ready_path);
                    self.try_activate_gpu_vector2d(&ready_path, ready_page);
                    self.try_start_animation(&ready_path);
                    if is_same_psb_upgrade {
                        self.last_psb_roi = None;
                        self.last_psb_roi_is_draft = false;
                        self.gpu_tile_lru.clear();
                        self.gpu_tile_set.clear();
                        self.inflight_tiles.clear();
                        if let Ok(mut g) = self.stream_tile_state.0.lock() {
                            g.cached.clear();
                            g.demand = None;
                            g.active_cancel.store(true, Ordering::Release);
                        }
                    }
                    self.loading_label = None;
                    self.loading_started_at = None;
                    self.error_banner = None;
                    self.last_scope_rgba = Some(nav_rgba.clone());
                    self.scope = scope;
                    if self.scope_waveform {
                        self.scope.ensure_waveform(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
                    }
                    self.last_fg_settled_at = Instant::now();
                    let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
                    if is_doc_ready && self.doc_view_mode == DocViewMode::ContinuousScroll {
                        self.doc_loaded_set.insert(ready_page);
                        self.doc_loaded_pages.push_back(ready_page);
                        self.pending_gpu_ops.push(GpuUploadOp::UploadDocPage {
                            page: ready_page,
                            frame: frame.clone(),
                        });
                    }
                    self.pending_gpu_ops.push(GpuUploadOp::UploadMainFrame { frame, color_tx });
                    if is_doc_ready && self.doc_view_mode == DocViewMode::ContinuousScroll {
                        self.fit_doc_width_top();
                    }
                    self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                        id: THUMB_ID_SCOPE,
                        w: sw,
                        h: sh,
                        rgba: srgba,
                    });
                    self.sync_nav_thumb();
                    self.engine.cache.clear();
                    if self.allow_auto_working_set_trim() {
                        trim_process_working_set();
                    }
                    changed = true;
                }
                DecodeResultMsg::RawSensorReady {
                    gen,
                    meta,
                    payload,
                    color_tx,
                    scope,
                    nav_rgba,
                } => {
                    if gen != cur_gen {
                        continue;
                    }
                    self.record_lut_key(&color_tx);
                    self.active_color_tx = color_tx.clone();
                    self.pdf_page = meta.pdf_page;
                    self.pdf_total_pages = meta.pdf_total_pages;
                    let is_doc_ready = meta.is_pdf_doc;
                    self.apply_active_meta(meta);
                    if is_doc_ready && self.doc_view_mode == DocViewMode::ContinuousScroll {
                        self.fit_doc_width_top();
                    }
                    self.loading_label = None;
                    self.loading_started_at = None;
                    self.error_banner = None;
                    self.last_scope_rgba = Some(nav_rgba.clone());
                    self.scope = scope;
                    if self.scope_waveform {
                        self.scope.ensure_waveform(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
                    }
                    self.last_fg_settled_at = Instant::now();
                    let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
                    self.pending_gpu_ops
                        .push(GpuUploadOp::UploadRawSensorGpu { payload, color_tx });
                    self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                        id: THUMB_ID_SCOPE,
                        w: sw,
                        h: sh,
                        rgba: srgba,
                    });
                    self.sync_nav_thumb();
                    self.engine.cache.clear();
                    if self.allow_auto_working_set_trim() {
                        trim_process_working_set();
                    }
                    changed = true;
                }
                DecodeResultMsg::TilePyramidReady { gen, pyramid } => {
                    if gen != cur_gen {
                        continue;
                    }
                    self.active_pyramid = Some(pyramid);
                    self.last_fg_settled_at = Instant::now();
                    if self.allow_auto_working_set_trim() {
                        trim_process_working_set();
                    }
                    changed = true;
                }
                DecodeResultMsg::Error { gen, message } => {
                    if gen != cur_gen {
                        continue;
                    }
                    self.loading_label = None;
                    self.loading_started_at = None;
                    self.error_banner = Some(message);
                    self.last_fg_settled_at = Instant::now();
                    changed = true;
                }
            }
        }

        // Drain virtualized PDF/AI/PPTX continuous-scroll page results (max 8 pages cached in VRAM!)
        while let Ok((gen, page_idx, frame)) = self.doc_page_res_rx.try_recv() {
            if gen != cur_gen {
                continue;
            }
            self.doc_inflight_pages.remove(&page_idx);
            if !self.doc_loaded_set.contains(&page_idx) {
                while self.doc_loaded_pages.len() >= 8 {
                    if let Some(old_p) = self.doc_loaded_pages.pop_front() {
                        self.doc_loaded_set.remove(&old_p);
                        self.pending_gpu_ops.push(GpuUploadOp::EvictDocPage(old_p));
                    }
                }
                self.doc_loaded_set.insert(page_idx);
                self.doc_loaded_pages.push_back(page_idx);
            }
            self.pending_gpu_ops
                .push(GpuUploadOp::UploadDocPage { page: page_idx, frame });
            changed = true;
        }

        // Drain bidirectional VRAM slide cache prefetch results (drop stale jobs immediately to keep RAM lean!)
        while let Ok((gen, res)) = self.prefetch_rx.try_recv() {
            if gen != cur_gen {
                continue;
            }
            self.prefetch_requested_for = None;
            if self.prefetch_suppressed_after_trim
                || self.engine.hardware.slide_cache_slots(self.current_on_hdd) == 0
            {
                continue;
            }
            match res {
                PrefetchWorkerRes::Frame { item, frame } => {
                    self.record_lut_key(&item.color_tx);
                    let slot_id = self.insert_slide_cache_entry(item);
                    self.pending_gpu_ops
                        .push(GpuUploadOp::UploadPrefetchFrame { slot_id, frame });
                }
                PrefetchWorkerRes::RawGpu { item, payload } => {
                    self.record_lut_key(&item.color_tx);
                    let slot_id = self.insert_slide_cache_entry(item);
                    self.pending_gpu_ops
                        .push(GpuUploadOp::UploadPrefetchRawGpu { slot_id, payload });
                }
            }
            self.engine.cache.clear();
            if self.allow_auto_working_set_trim() {
                trim_process_working_set();
            }
        }

        let mut evicted_tiles: Vec<TileCoord> = Vec::new();
        while let Ok((gen, tile)) = self.tile_res_rx.try_recv() {
            if gen != cur_gen {
                continue;
            }
            self.inflight_tiles.remove(&tile.coord);
            if !self.gpu_tile_set.contains(&tile.coord) {
                while self.gpu_tile_lru.len() >= MAX_CACHED_GPU_TILES {
                    if let Some(old) = self.gpu_tile_lru.pop_front() {
                        self.gpu_tile_set.remove(&old);
                        evicted_tiles.push(old);
                    }
                }
                self.gpu_tile_lru.push_back(tile.coord);
                self.gpu_tile_set.insert(tile.coord);
                self.pending_gpu_ops.push(GpuUploadOp::UploadTile(tile));
                changed = true;
            }
        }
        if !evicted_tiles.is_empty() {
            if let Ok(mut g) = self.stream_tile_state.0.lock() {
                for old in evicted_tiles {
                    g.cached.remove(&old);
                }
            }
        }

        let mut thumb_received = false;
        while let Ok((idx, w, h, rgba, spin_opt)) = self.thumb_res_rx.try_recv() {
            self.inflight_thumbs.remove(&idx);
            thumb_received = true;
            if let Some(spin_frames) = spin_opt {
                if !spin_frames.is_empty() {
                    // Cap resident 3D spin caches to 16 models (~9 MB total)
                    if self.thumb_3d_spin.len() >= 16 {
                        if let Some(&evict_k) = self.thumb_3d_spin.keys().next() {
                            self.thumb_3d_spin.remove(&evict_k);
                        }
                    }
                    self.thumb_3d_spin.insert(idx, (w, h, spin_frames));
                }
            }
            let max_strip_thumbs = if self.engine.hardware.ultra_low_ram {
                16
            } else if self.engine.hardware.low_ram_mode {
                32
            } else {
                MAX_CACHED_STRIP_THUMBS
            };
            let is_refresh = self.loaded_thumb_set.contains(&idx);
            if !is_refresh {
                while self.loaded_thumbs.len() >= max_strip_thumbs {
                    if let Some(old) = self.loaded_thumbs.pop_front() {
                        self.loaded_thumb_set.remove(&old);
                        self.thumb_dims.remove(&old);
                        self.thumb_rgba_cache.remove(&old);
                        self.thumb_3d_spin.remove(&old);
                        self.pending_gpu_ops
                            .push(GpuUploadOp::EvictThumb(THUMB_ID_STRIP_BASE + old as u64));
                    }
                }
                self.loaded_thumbs.push_back(idx);
                self.loaded_thumb_set.insert(idx);
            }
            self.thumb_dims.insert(idx, (w.max(1), h.max(1)));
            let max_thumb_cache = self.engine.hardware.max_thumb_rgba_cache();
            if !self.thumb_rgba_cache.contains_key(&idx) && self.thumb_rgba_cache.len() >= max_thumb_cache {
                if let Some(&evict_k) = self.thumb_rgba_cache.keys().next() {
                    self.thumb_rgba_cache.remove(&evict_k);
                }
            }
            self.thumb_rgba_cache.insert(idx, (w, h, rgba.clone()));
            self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                id: THUMB_ID_STRIP_BASE + idx as u64,
                w,
                h,
                rgba,
            });
            changed = true;
        }
        // Advance low-res 3D model spinning thumbnails (~11 FPS, ONLY when auto-rotate is ON & strip visible!)
        if self.thumb_3d_auto_rotate
            && self.is_filmstrip_visible()
            && !self.thumb_3d_spin.is_empty()
            && !self.filtered_indices.is_empty()
            && self.thumb_3d_anim_tick.elapsed() >= Duration::from_millis(90)
        {
            self.thumb_3d_anim_tick = Instant::now();
            self.thumb_3d_anim_step = self.thumb_3d_anim_step.wrapping_add(1);
            let (_, _, card_step) = self.filmstrip_card_metrics();
            let vis_w = (self.win_w - space::SECTION * 2.0).max(60.0);
            let first = (self.filmstrip_scroll_x / card_step).floor().max(0.0) as usize;
            let vis_n = ((vis_w / card_step).ceil() as usize + 2).min(42);
            let end = (first + vis_n).min(self.filtered_indices.len());
            for fpos in first..end {
                let entry_idx = self.filtered_indices[fpos];
                if let Some((tw, th, frames)) = self.thumb_3d_spin.get(&entry_idx) {
                    if !frames.is_empty() {
                        let f = &frames[self.thumb_3d_anim_step % frames.len()];
                        self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                            id: THUMB_ID_STRIP_BASE + entry_idx as u64,
                            w: *tw,
                            h: *th,
                            rgba: f.clone(),
                        });
                        changed = true;
                    }
                }
            }
        }
        if thumb_received {
            // Do NOT call `trim_process_working_set()` per thumbnail — that caused Windows page-fault storms!
            // Idle working-set trimming runs cleanly in `main.rs` after 350 ms of inactivity.
            changed = true;
        }

        while let Ok((gen, roi, norm_rect, frame)) = self.psb_roi_rx.try_recv() {
            if gen != cur_gen {
                continue;
            }
            self.pending_gpu_ops.push(GpuUploadOp::UploadPsbRoi { roi, norm_rect, frame });
            self.engine.cache.clear();
            changed = true;
        }

        // Request visible Level-0 lossless tiles whenever zoomed in on a giant TilePyramid!
        self.request_visible_tiles();
        // Request 1:1 lossless mmap ROI for PSB / BigTIFF OR crisp vector ROI for SVG!
        self.request_psb_roi_if_needed();
        // Request visible filmstrip thumbnails (only the ~12-16 cards on screen!)
        self.request_visible_filmstrip_thumbs();
        // Silently pre-warm next file (N+1) into single VRAM prefetch slot once foreground is settled!
        self.maybe_schedule_next_prefetch();

        // Auto-expire toast after 3s (RAM display refreshes ONLY on >= 1 MB change via `maybe_refresh_ram_readout`
        // so sitting completely idle executes ZERO repaints -> strict 0.0% CPU!)
        if let Some((_, at)) = &self.toast {
            if at.elapsed() >= Duration::from_secs(3) {
                self.toast = None;
                changed = true;
            }
        }

        if changed {
            self.dirty = true;
        }
        changed
    }

    #[inline]
    fn stream_tile_level_for_zoom(z: f32) -> u8 {
        if z >= 0.80 {
            0
        } else if z >= 0.40 {
            1
        } else if z >= 0.20 {
            2
        } else if z >= 0.10 {
            3
        } else {
            4
        }
    }

    /// Compute which world-locked `256×256` GPU tiles intersect the current viewport when zoomed in.
    /// Supports both NVMe `TilePyramid` (Level-0 PNG/JPG) AND multi-level world-locked Giant TIFF/PSB tiles
    /// (coarser cached levels drawn underneath -> exact target level on top, ZERO flicker / ZERO mosaic!).
    pub fn visible_level0_tiles(&self) -> Vec<(TileCoord, RectF, [f32; 4])> {
        let Some(meta) = &self.active_meta else {
            return Vec::new();
        };
        if self.pano_mode != PanoMode::Off || self.rot90 != 0 || self.flip_h || self.flip_v {
            return Vec::new();
        }
        let z = self.current_zoom();
        let eff = self.effective_scale();
        let px_per_dip = z / eff;
        let ov_scale = meta.tex_width as f32 / meta.width.max(1) as f32;
        if z <= ov_scale * 1.05 {
            return Vec::new();
        }

        let canvas = self.canvas_rect();
        let img_rect = self.image_dest_rect();

        if let Some(pyr) = &self.active_pyramid {
            let vis_x0 = ((canvas.x - img_rect.x) / px_per_dip).floor().max(0.0) as u32;
            let vis_y0 = ((canvas.y - img_rect.y) / px_per_dip).floor().max(0.0) as u32;
            let vis_x1 = ((canvas.right() - img_rect.x) / px_per_dip).ceil().min(pyr.width as f32) as u32;
            let vis_y1 = ((canvas.bottom() - img_rect.y) / px_per_dip).ceil().min(pyr.height as f32) as u32;
            if vis_x1 <= vis_x0 || vis_y1 <= vis_y0 {
                return Vec::new();
            }
            let tx0 = (vis_x0 / TILE_SIZE).min(pyr.level0.tiles_x.saturating_sub(1));
            let ty0 = (vis_y0 / TILE_SIZE).min(pyr.level0.tiles_y.saturating_sub(1));
            let tx1 = ((vis_x1.saturating_sub(1)) / TILE_SIZE).min(pyr.level0.tiles_x.saturating_sub(1));
            let ty1 = ((vis_y1.saturating_sub(1)) / TILE_SIZE).min(pyr.level0.tiles_y.saturating_sub(1));

            let mut out = Vec::new();
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    let x0 = tx * TILE_SIZE;
                    let y0 = ty * TILE_SIZE;
                    let vw = (pyr.width - x0).min(TILE_SIZE);
                    let vh = (pyr.height - y0).min(TILE_SIZE);
                    let dst = RectF::new(
                        img_rect.x + x0 as f32 * px_per_dip,
                        img_rect.y + y0 as f32 * px_per_dip,
                        vw as f32 * px_per_dip,
                        vh as f32 * px_per_dip,
                    );
                    let uv = [0.0, 0.0, vw as f32 / TILE_SIZE as f32, vh as f32 / TILE_SIZE as f32];
                    out.push((TileCoord { level: 0, tx, ty }, dst, uv));
                }
            }
            return out;
        }

        if !meta.is_psb_stream || self.gpu_tile_set.is_empty() {
            return Vec::new();
        }
        let vis_x0 = ((canvas.x - img_rect.x) / px_per_dip).floor().max(0.0) as u32;
        let vis_y0 = ((canvas.y - img_rect.y) / px_per_dip).floor().max(0.0) as u32;
        let vis_x1 = ((canvas.right() - img_rect.x) / px_per_dip).ceil().min(meta.width as f32) as u32;
        let vis_y1 = ((canvas.bottom() - img_rect.y) / px_per_dip).ceil().min(meta.height as f32) as u32;
        if vis_x1 <= vis_x0 || vis_y1 <= vis_y0 {
            return Vec::new();
        }

        let target_level = Self::stream_tile_level_for_zoom(z);
        let mut out = Vec::new();
        // Draw coarser cached mip levels first (4 -> target_level + 1), then exact target_level on top!
        for lvl in (target_level..=4).rev() {
            let step = 1u32 << lvl;
            let tile_src = TILE_SIZE.saturating_mul(step);
            let max_tx = meta.width.saturating_sub(1) / tile_src;
            let max_ty = meta.height.saturating_sub(1) / tile_src;
            let tx0 = (vis_x0 / tile_src).min(max_tx);
            let ty0 = (vis_y0 / tile_src).min(max_ty);
            let tx1 = (vis_x1.saturating_sub(1) / tile_src).min(max_tx);
            let ty1 = (vis_y1.saturating_sub(1) / tile_src).min(max_ty);
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    let coord = TileCoord { level: lvl as u32, tx, ty };
                    if !self.gpu_tile_set.contains(&coord) {
                        continue;
                    }
                    let x0 = tx * tile_src;
                    let y0 = ty * tile_src;
                    let src_w = meta.width.saturating_sub(x0).min(tile_src);
                    let src_h = meta.height.saturating_sub(y0).min(tile_src);
                    let vw = ((src_w + step - 1) / step).min(TILE_SIZE).max(1);
                    let vh = ((src_h + step - 1) / step).min(TILE_SIZE).max(1);
                    let dst = RectF::new(
                        img_rect.x + x0 as f32 * px_per_dip,
                        img_rect.y + y0 as f32 * px_per_dip,
                        src_w as f32 * px_per_dip,
                        src_h as f32 * px_per_dip,
                    );
                    let uv = [0.0, 0.0, vw as f32 / TILE_SIZE as f32, vh as f32 / TILE_SIZE as f32];
                    out.push((coord, dst, uv));
                }
            }
        }
        out
    }

    fn record_lut_key(&self, tx: &GpuColorTransform) {
        if let GpuColorTransform::Lut3D { cache_key, .. } = tx {
            if *cache_key != 0 {
                if let Ok(mut guard) = self.cached_lut_keys.lock() {
                    guard.insert(*cache_key);
                }
            }
        }
    }

    fn maybe_schedule_next_prefetch(&mut self) {
        if !self.engine.hardware.allow_n1_prefetch(self.current_on_hdd)
            || self.prefetch_suppressed_after_trim
            || self.fg_decoding.load(Ordering::Acquire)
            || self.loading_label.is_some()
            || self.filtered_indices.len() <= 1
            || self.prefetch_requested_for.is_some()
            || self.last_fg_settled_at.elapsed() < Duration::from_millis(25)
        {
            return;
        }
        let Some(cur_sel) = self.selected_entry else {
            return;
        };
        let Some(fpos) = self.filtered_indices.iter().position(|&i| i == cur_sel) else {
            return;
        };
        let len = self.filtered_indices.len() as isize;
        let max_neighbors = self
            .engine
            .hardware
            .slide_cache_slots(self.current_on_hdd)
            .min(2);
        if max_neighbors == 0 {
            return;
        }
        let dir = if self.last_step_dir >= 0 { 1isize } else { -1isize };
        let offsets: [isize; 2] = [dir, -dir];

        for &off in offsets.iter().take(max_neighbors) {
            let cand_fpos = (fpos as isize + off).rem_euclid(len) as usize;
            let cand_idx = self.filtered_indices[cand_fpos];
            if cand_idx == cur_sel {
                continue;
            }
            let Some(entry) = self.entries.get(cand_idx) else {
                continue;
            };
            // Allow QTVR `.mov` panoramas in prefetch; skip regular video files
            let ext_l = entry.ext_upper.to_ascii_lowercase();
            let is_non_qtvr_vid = entry.category == MediaCategory::Video
                && !(ext_l == "mov" && jojiu_codec::retro_anim_dec::is_qtvr_mov_file(&entry.path));
            if is_non_qtvr_vid {
                continue;
            }
            let want_raw = self.raw_sensor_mode && entry.is_raw;
            let key = (entry.path.clone(), want_raw);
            if self.slide_cache.contains_key(&key) {
                continue;
            }
            self.prefetch_requested_for = Some(key);
            let gen = self.gen_counter.load(Ordering::Acquire);
            let _ = self
                .prefetch_tx
                .send((gen, entry.path.clone(), want_raw, self.wide_gamut_hdr));
            return;
        }
    }

    fn request_psb_roi_if_needed(&mut self) {
        if self.is_doc_virtual_scroll() {
            return;
        }
        let Some(meta) = &self.active_meta else {
            return;
        };
        let is_pdf_roi_eligible = meta.is_pdf_doc
            && !meta.is_svg_vector
            && self.doc_view_mode != DocViewMode::ContinuousScroll
            && meta
                .path
                .extension()
                .and_then(|s| s.to_str())
                .map_or(false, |e| e.eq_ignore_ascii_case("pdf") || e.eq_ignore_ascii_case("ai"));
        // When `.dwg` / `.dxf` is running on the discrete GPU (`CAD2D_HW_HLSL`), ZERO CPU ROI rasterization needed!
        if self.active_gpu_cad {
            return;
        }
        // When `.svg` / `.cdr` / `.eps` is running on hardware Direct2D 1.1 / CoreGraphics Vector2D
        // (and no pixel-shader false-color / clipping scope is active), ZERO CPU ROI rasterization needed!
        if self.active_gpu_vector2d
            && self.false_color == FalseColorMode::Off
            && self.active_clip_flags() == 0
        {
            return;
        }
        // Zero-Disk Lossless Raster ROI eligibility:
        // Any JPEG / PNG / WebP / HEIF opened via fast viewport overview (`tex_width < width` with NO disk TilePyramid)
        // seamlessly decodes ONLY the zoomed-in visible rectangle at 100% original lossless pixels via WIC `CopyPixels`!
        let is_raster_roi_eligible = cfg!(target_os = "windows")
            && self.active_pyramid.is_none()
            && !meta.is_psb_stream
            && !meta.is_svg_vector
            && !meta.is_pdf_doc
            && !meta.is_raw_file
            && meta.tex_width > 0
            && meta.tex_width < meta.width;
        // Giant TIFF / PSB uses the world-locked multi-level GPU tile engine (`request_visible_tiles`);
        // `request_psb_roi_if_needed` serves floating-point exact PDF/AI, fallback vector ROI, AND zero-disk raster ROI!
        if (!meta.is_svg_vector && !is_pdf_roi_eligible && !is_raster_roi_eligible)
            || self.pano_mode != PanoMode::Off
        {
            return;
        }
        let is_vector = meta.is_svg_vector || is_pdf_roi_eligible;
        let interactive_nav = self.dragging_canvas || self.dragging_nav || self.zoom_anim.is_some();
        let z = self.current_zoom();
        let eff = self.effective_scale();
        let px_per_dip = z / eff;
        let ov_scale = meta.tex_width as f32 / meta.width.max(1) as f32;
        let trigger_scale = if is_vector {
            self.fit_zoom() * 1.02
        } else {
            ov_scale * 1.15
        };
        if z <= trigger_scale {
            if self.last_psb_roi.is_some() || self.last_vector_roi_meta.is_some() {
                self.last_psb_roi = None;
                self.last_psb_roi_is_draft = false;
                self.last_vector_roi_meta = None;
                self.pending_gpu_ops.push(GpuUploadOp::ClearPsbRoi);
            }
            return;
        }
        let debounce_ms = if interactive_nav { 45 } else { 0 };
        if debounce_ms > 0 && self.last_psb_req_at.elapsed() < Duration::from_millis(debounce_ms) {
            return;
        }
        let canvas = self.canvas_rect();
        let img_rect = self.image_dest_rect();
        let vis_l = canvas.x.max(img_rect.x);
        let vis_t = canvas.y.max(img_rect.y);
        let vis_r = canvas.right().min(img_rect.right());
        let vis_b = canvas.bottom().min(img_rect.bottom());
        if vis_r <= vis_l + 1.0 || vis_b <= vis_t + 1.0 {
            return;
        }

        if is_vector {
            let u0 = ((vis_l - img_rect.x) / img_rect.w.max(1.0)).clamp(0.0, 0.99999);
            let v0 = ((vis_t - img_rect.y) / img_rect.h.max(1.0)).clamp(0.0, 0.99999);
            let u1 = ((vis_r - img_rect.x) / img_rect.w.max(1.0)).clamp(u0 + 1e-5, 1.0);
            let v1 = ((vis_b - img_rect.y) / img_rect.h.max(1.0)).clamp(v0 + 1e-5, 1.0);
            let vis_du = (u1 - u0).max(1e-5);
            let vis_dv = (v1 - v0).max(1e-5);
            let vis_phys_w = ((vis_r - vis_l) * eff).max(1.0);
            let vis_phys_h = ((vis_b - vis_t) * eff).max(1.0);
            let need_dens_x = vis_phys_w / vis_du;
            let need_dens_y = vis_phys_h / vis_dv;

            // Preemptive edge-refill + exact physical-pixel-density cache check:
            // When dragging/panning approaches within 14% of the 2.4x preloaded border (while still 100% crisp!),
            // proactively dispatch the next centered 2.4x ROI BEFORE any blurry pixel can ever appear!
            if let Some((prev, pw, ph, prev_is_draft)) = self.last_vector_roi_meta {
                let need_settle_upgrade = prev_is_draft && !interactive_nav;
                if !need_settle_upgrade {
                    let prev_du = (prev[2] - prev[0]).max(1e-5);
                    let prev_dv = (prev[3] - prev[1]).max(1e-5);
                    let margin_u = if interactive_nav { prev_du * 0.14 } else { 0.0 };
                    let margin_v = if interactive_nav { prev_dv * 0.14 } else { 0.0 };
                    let ok_l = prev[0] <= 1e-5 || u0 >= prev[0] + margin_u;
                    let ok_t = prev[1] <= 1e-5 || v0 >= prev[1] + margin_v;
                    let ok_r = prev[2] >= 1.0 - 1e-5 || u1 <= prev[2] - margin_u;
                    let ok_b = prev[3] >= 1.0 - 1e-5 || v1 <= prev[3] - margin_v;
                    let inside = ok_l && ok_t && ok_r && ok_b;
                    let prev_dens_x = pw as f32 / prev_du;
                    let prev_dens_y = ph as f32 / prev_dv;
                    let min_dens = if interactive_nav { 0.62 } else { 0.80 };
                    let density_ok = prev_dens_x >= need_dens_x * min_dens
                        && prev_dens_y >= need_dens_y * min_dens
                        && prev_dens_x <= need_dens_x * 2.3
                        && prev_dens_y <= need_dens_y * 2.3;
                    if inside && density_ok {
                        return;
                    }
                }
            }

            // Wide 2.4x viewport overscan (pad = 0.70 settled / 0.55 interactive) with directional pan lead!
            // Cached WinRT `PdfDocument` / macOS `CGPDFDocument` renders this in ~15-30 ms so dragging
            // in ANY direction reveals already-preloaded razor-sharp pixels with ZERO blurry split seams!
            let pad: f32 = if interactive_nav { 0.55 } else { 0.70 };
            let lead_x: f32 = if interactive_nav { (self.pan_dir_x as f32).clamp(-1.0, 1.0) * 0.25 } else { 0.0 };
            let lead_y: f32 = if interactive_nav { (self.pan_dir_y as f32).clamp(-1.0, 1.0) * 0.25 } else { 0.0 };
            let pad_l = (pad - lead_x).max(0.25);
            let pad_r = (pad + lead_x).max(0.25);
            let pad_t = (pad - lead_y).max(0.25);
            let pad_b = (pad + lead_y).max(0.25);
            let pu0 = (u0 - vis_du * pad_l).clamp(0.0, 0.99999);
            let pv0 = (v0 - vis_dv * pad_t).clamp(0.0, 0.99999);
            let pu1 = (u1 + vis_du * pad_r).clamp(pu0 + 1e-5, 1.0);
            let pv1 = (v1 + vis_dv * pad_b).clamp(pv0 + 1e-5, 1.0);
            let roi_norm = [pu0, pv0, pu1, pv1];

            let scale_x = (pu1 - pu0) / vis_du;
            let scale_y = (pv1 - pv0) / vis_dv;
            let cap = if interactive_nav { 2048.0 } else { 3072.0 };
            let raw_w = (vis_phys_w * scale_x).max(128.0);
            let raw_h = (vis_phys_h * scale_y).max(128.0);
            let down = (cap / raw_w.max(raw_h)).min(1.0);
            let out_w = (raw_w * down).round().clamp(128.0, cap) as u32;
            let out_h = (raw_h * down).round().clamp(128.0, cap) as u32;
            let dummy_roi = RectU32 { x: 0, y: 0, width: out_w, height: out_h };
            self.last_vector_roi_meta = Some((roi_norm, out_w, out_h, interactive_nav));
            self.last_psb_roi_is_draft = interactive_nav;
            self.last_psb_req_at = Instant::now();
            self.psb_roi_cancel.store(true, Ordering::Release);
            let req_cancel = Arc::new(AtomicBool::new(false));
            self.psb_roi_cancel = Arc::clone(&req_cancel);
            self.psb_roi_inflight.store(true, Ordering::Release);
            let gen = self.gen_counter.load(Ordering::Acquire);
            let kind = if is_pdf_roi_eligible { 1u8 } else { 2u8 };
            let _ = self.psb_roi_tx.send((
                gen,
                meta.path.clone(),
                dummy_roi,
                self.pdf_page,
                kind,
                roi_norm,
                out_w,
                out_h,
                req_cancel,
            ));
            return;
        }

        let vx0 = ((canvas.x - img_rect.x) / px_per_dip).floor().max(0.0) as u32;
        let vy0 = ((canvas.y - img_rect.y) / px_per_dip).floor().max(0.0) as u32;
        let vx1 = ((canvas.right() - img_rect.x) / px_per_dip).ceil().min(meta.width as f32) as u32;
        let vy1 = ((canvas.bottom() - img_rect.y) / px_per_dip).ceil().min(meta.height as f32) as u32;
        if vx1 <= vx0 || vy1 <= vy0 {
            return;
        }
        // Instant 0ms Panning Cache Check for Gigapixel TIFF / PSB:
        // If current visible pixel viewport is completely inside our cached ROI (at matching zoom density),
        // skip re-decoding — EXCEPT when settled after an interactive draft so crisp full-res always loads!
        if let Some(prev) = self.last_psb_roi {
            let vw = (vx1 - vx0).max(1) as f32;
            let vh = (vy1 - vy0).max(1) as f32;
            let inside = vx0 >= prev.x
                && vy0 >= prev.y
                && vx1 <= prev.x.saturating_add(prev.width)
                && vy1 <= prev.y.saturating_add(prev.height);
            let zoom_ok = (prev.width as f32 / vw) <= 2.4 && (prev.height as f32 / vh) <= 2.4;
            let quality_ok = interactive_nav || !self.last_psb_roi_is_draft;
            if inside && zoom_ok && quality_ok {
                return;
            }
        }
        // During active drag/zoom, let an in-flight fast draft finish for up to 260 ms instead of
        // cancelling it on every mouse-move pixel so the user sees continuous crisp live updates!
        if interactive_nav
            && self.psb_roi_inflight.load(Ordering::Acquire)
            && self.last_psb_req_at.elapsed() < Duration::from_millis(260)
        {
            return;
        }

        let vis_w = vx1 - vx0;
        let vis_h = vy1 - vy0;
        let is_wide_scroll = meta.width > meta.height.saturating_mul(4) || meta.width > 16384;
        // Live drag/zoom uses 0% overscan + 512px draft (5x–8x fewer strips -> ~50–120 ms!).
        // Settled crisp ROI uses tight horizontal overscan and ZERO vertical overscan on wide scrolls
        // so ZERO unneeded LZW strips are ever decompressed!
        let (pad_l, pad_r, pad_y) = if interactive_nav {
            (0, 0, 0)
        } else if is_wide_scroll {
            (
                ((vis_w as f32) * 0.25).round() as u32,
                ((vis_w as f32) * 0.15).round() as u32,
                0,
            )
        } else {
            (
                ((vis_w as f32) * 0.25).round() as u32,
                ((vis_w as f32) * 0.25).round() as u32,
                ((vis_h as f32) * 0.25).round() as u32,
            )
        };
        let x0 = vx0.saturating_sub(pad_l);
        let y0 = vy0.saturating_sub(pad_y);
        let x1 = vx1.saturating_add(pad_r).min(meta.width);
        let y1 = vy1.saturating_add(pad_y).min(meta.height);
        let roi = RectU32 {
            x: x0,
            y: y0,
            width: (x1 - x0).max(1),
            height: (y1 - y0).max(1),
        };
        if self.last_psb_roi == Some(roi) && (interactive_nav || !self.last_psb_roi_is_draft) {
            return;
        }
        let vis_scr_w = ((vis_r - vis_l) * eff).max(128.0);
        let vis_scr_h = ((vis_b - vis_t) * eff).max(128.0);
        let sx_ratio = roi.width as f32 / vis_w.max(1) as f32;
        let sy_ratio = roi.height as f32 / vis_h.max(1) as f32;
        let (target_w, target_h, req_kind) = if is_raster_roi_eligible {
            (
                (vis_scr_w * sx_ratio).round().clamp(1024.0, 2560.0) as u32,
                (vis_scr_h * sy_ratio).round().clamp(1024.0, 2560.0) as u32,
                4u8,
            )
        } else if interactive_nav {
            (512u32, 512u32, 3u8)
        } else {
            (
                (vis_scr_w * sx_ratio).round().clamp(1024.0, 2048.0) as u32,
                (vis_scr_h * sy_ratio).round().clamp(1024.0, 2048.0) as u32,
                0u8,
            )
        };

        let roi_norm = [
            x0 as f32 / meta.width.max(1) as f32,
            y0 as f32 / meta.height.max(1) as f32,
            x1 as f32 / meta.width.max(1) as f32,
            y1 as f32 / meta.height.max(1) as f32,
        ];
        self.psb_roi_cancel.store(true, Ordering::Release);
        let req_cancel = Arc::new(AtomicBool::new(false));
        self.psb_roi_cancel = Arc::clone(&req_cancel);
        self.last_psb_roi = Some(roi);
        self.last_psb_roi_is_draft = interactive_nav;
        self.last_psb_req_at = Instant::now();
        let gen = self.gen_counter.load(Ordering::Acquire);
        let _ = self.psb_roi_tx.send((
            gen,
            meta.path.clone(),
            roi,
            self.pdf_page,
            req_kind,
            roi_norm,
            target_w,
            target_h,
            req_cancel,
        ));
    }

    fn request_visible_tiles(&mut self) {
        if let Some(pyr) = self.active_pyramid.clone() {
            let cur_gen = self.gen_counter.load(Ordering::Acquire);
            for (coord, _, _) in self.visible_level0_tiles() {
                if !self.gpu_tile_set.contains(&coord) && !self.inflight_tiles.contains(&coord) {
                    self.inflight_tiles.insert(coord);
                    let _ = self.tile_req_tx.send((cur_gen, Arc::clone(&pyr), coord));
                }
            }
            return;
        }

        // World-locked multi-level 256×256 tile streaming for Giant TIFF & PSB (ZERO flicker / ZERO mosaic!)
        let Some(meta) = self.active_meta.as_ref() else {
            return;
        };
        if !meta.is_psb_stream
            || self.pano_mode != PanoMode::Off
            || self.rot90 != 0
            || self.flip_h
            || self.flip_v
        {
            return;
        }
        let z = self.current_zoom();
        let eff = self.effective_scale();
        let px_per_dip = z / eff;
        let ov_scale = meta.tex_width as f32 / meta.width.max(1) as f32;
        if z <= ov_scale * 1.05 {
            return;
        }
        let canvas = self.canvas_rect();
        let img_rect = self.image_dest_rect();
        let vis_x0 = ((canvas.x - img_rect.x) / px_per_dip).floor().max(0.0) as u32;
        let vis_y0 = ((canvas.y - img_rect.y) / px_per_dip).floor().max(0.0) as u32;
        let vis_x1 = ((canvas.right() - img_rect.x) / px_per_dip).ceil().min(meta.width as f32) as u32;
        let vis_y1 = ((canvas.bottom() - img_rect.y) / px_per_dip).ceil().min(meta.height as f32) as u32;
        if vis_x1 <= vis_x0 || vis_y1 <= vis_y0 {
            return;
        }

        let target_level = Self::stream_tile_level_for_zoom(z);
        let step = 1u32 << target_level;
        let tile_src = TILE_SIZE.saturating_mul(step);
        let max_tx = meta.width.saturating_sub(1) / tile_src;
        let max_ty = meta.height.saturating_sub(1) / tile_src;
        let vis_tx0 = (vis_x0 / tile_src).min(max_tx);
        let vis_ty0 = (vis_y0 / tile_src).min(max_ty);
        let vis_tx1 = (vis_x1.saturating_sub(1) / tile_src).min(max_tx);
        let vis_ty1 = (vis_y1.saturating_sub(1) / tile_src).min(max_ty);

        let cur_gen = self.gen_counter.load(Ordering::Acquire);
        let vp = StreamTileViewport {
            gen: cur_gen,
            path: meta.path.clone(),
            full_w: meta.width,
            full_h: meta.height,
            target_level,
            vis_tx0,
            vis_tx1,
            vis_ty0,
            vis_ty1,
            max_tx,
            max_ty,
            dragging: self.dragging_canvas || self.dragging_nav || self.zoom_anim.is_some(),
            pan_dir_x: self.pan_dir_x,
            pan_dir_y: self.pan_dir_y,
        };

        let (lock, cv) = &*self.stream_tile_state;
        if let Ok(mut g) = lock.lock() {
            if g.cached_gen != cur_gen {
                g.cached.clear();
                g.cached_gen = cur_gen;
            }
            // Cancel stale off-screen or wrong-level work in < 2 ms when user zooms or flicks away!
            if let Some((agen, alvl, aty, atx0, atx1)) = g.active_work {
                let coarse = (target_level + 1).min(4);
                let wrong_gen = agen != cur_gen;
                let wrong_lvl = alvl != target_level && alvl != coarse;
                let off_screen = if alvl == target_level {
                    aty < vis_ty0.saturating_sub(1)
                        || aty > vis_ty1 + 1
                        || atx1 < vis_tx0.saturating_sub(2)
                        || atx0 > vis_tx1 + 2
                } else {
                    false
                };
                if wrong_gen || wrong_lvl || off_screen {
                    g.active_cancel.store(true, Ordering::Release);
                }
            }
            if g.demand.as_ref() != Some(&vp) {
                g.demand = Some(vp);
                cv.notify_one();
            }
        }
    }

    fn request_visible_filmstrip_thumbs(&mut self) {
        if self.filtered_indices.is_empty() {
            return;
        }
        // Main-First I/O Gate: on HDD or constrained (<= 4 GB RAM / <= 2-core) hardware,
        // NEVER flood disk/CPU with filmstrip thumbnail jobs while the active photo is still decoding!
        if (self.current_on_hdd || self.engine.hardware.is_constrained())
            && (self.fg_decoding.load(Ordering::Acquire)
                || self.loading_label.is_some()
                || self.last_fg_settled_at.elapsed() < Duration::from_millis(120))
        {
            return;
        }
        // When filmstrip is collapsed: STRICTLY ZERO background thumbnail I/O on HDD or low-RAM/constrained PCs!
        // On fast SSD + ample-RAM PCs only, pre-warm a small ±4 window so rapid arrow keys stay responsive.
        if !self.is_filmstrip_visible() {
            if self.current_on_hdd || self.engine.hardware.is_constrained() || self.prefetch_suppressed_after_trim {
                return;
            }
            let Some(cur_sel) = self.selected_entry else {
                return;
            };
            let Some(fpos) = self.filtered_indices.iter().position(|&i| i == cur_sel) else {
                return;
            };
            let start = fpos.saturating_sub(4);
            let end = (fpos + 5).min(self.filtered_indices.len());
            let (lock, cv) = &*self.thumb_queue;
            let mut queued = false;
            if let Ok(mut q) = lock.lock() {
                for p in start..end {
                    let entry_idx = self.filtered_indices[p];
                    if !self.loaded_thumb_set.contains(&entry_idx) && !self.inflight_thumbs.contains(&entry_idx) {
                        if let Some(e) = self.entries.get(entry_idx) {
                            let ext_low = e.path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                            if !VideoCtrl::is_video_ext(&ext_low) {
                                self.inflight_thumbs.insert(entry_idx);
                                q.push_back((entry_idx, e.path.clone()));
                                queued = true;
                            }
                        }
                    }
                }
            }
            if queued {
                cv.notify_all();
            }
            return;
        }
        let (_, _, card_step) = self.filmstrip_card_metrics();
        let first = (self.filmstrip_scroll_x / card_step).floor().max(0.0) as usize;
        let visible_count = ((self.win_w / card_step).ceil() as usize + 2).min(28);
        let vis_end = (first + visible_count).min(self.filtered_indices.len());
        let (look_before, look_after) = self.engine.hardware.thumb_lookahead(self.current_on_hdd);
        let pre_start = first.saturating_sub(look_before);
        let pre_end = (vis_end + look_after).min(self.filtered_indices.len());

        let (lock, cv) = &*self.thumb_queue;
        let (vlock, vcv) = &*self.video_thumb_queue;
        let mut queued_img = false;
        let mut queued_vid = false;
        let mut img_guard = lock.lock().ok();
        let mut vid_guard = vlock.lock().ok();
        // 1. Visible cards go straight to FRONT of their lane's priority queue (reverse order so leftmost pops first!)
        for fpos in (first..vis_end).rev() {
            let entry_idx = self.filtered_indices[fpos];
            if !self.loaded_thumb_set.contains(&entry_idx) && !self.inflight_thumbs.contains(&entry_idx) {
                if let Some(e) = self.entries.get(entry_idx) {
                    let ext_low = e.path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                    if VideoCtrl::is_video_ext(&ext_low) {
                        if let Some(vq) = vid_guard.as_mut() {
                            self.inflight_thumbs.insert(entry_idx);
                            vq.push_front((entry_idx, e.path.clone()));
                            queued_vid = true;
                        }
                    } else if let Some(q) = img_guard.as_mut() {
                        self.inflight_thumbs.insert(entry_idx);
                        q.push_front((entry_idx, e.path.clone()));
                        queued_img = true;
                    }
                }
            }
        }
        // 2. Adjacent lookahead cards queue at BACK (suppressed right after user clicks `清理` until
        // the user scrolls the filmstrip or switches files, preventing an immediate disk reload RAM spike!)
        if !self.prefetch_suppressed_after_trim {
            for fpos in (pre_start..first).chain(vis_end..pre_end) {
                let entry_idx = self.filtered_indices[fpos];
                if !self.loaded_thumb_set.contains(&entry_idx) && !self.inflight_thumbs.contains(&entry_idx) {
                    if let Some(e) = self.entries.get(entry_idx) {
                        let ext_low = e.path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                        if VideoCtrl::is_video_ext(&ext_low) {
                            let dist = if fpos < first { first - fpos } else { fpos - vis_end };
                            if dist <= 8 {
                                if let Some(vq) = vid_guard.as_mut() {
                                    self.inflight_thumbs.insert(entry_idx);
                                    vq.push_back((entry_idx, e.path.clone()));
                                    queued_vid = true;
                                }
                            }
                        } else if let Some(q) = img_guard.as_mut() {
                            self.inflight_thumbs.insert(entry_idx);
                            q.push_back((entry_idx, e.path.clone()));
                            queued_img = true;
                        }
                    }
                }
            }
        }
        drop(img_guard);
        drop(vid_guard);
        if queued_img {
            cv.notify_all();
        }
        if queued_vid {
            vcv.notify_all();
        }
    }

    /// Process unified input event from Win32 or macOS AppKit.
    pub fn handle_event(&mut self, ev: PlatformEvent) {
        match ev {
            PlatformEvent::Resize { width, height, dpi_scale } => {
                self.set_client_physical_size(width, height, dpi_scale);
            }
            PlatformEvent::DropFiles(files) => {
                if !files.is_empty() {
                    self.open_paths(files);
                }
            }
            PlatformEvent::MouseMove { x, y } => {
                let dx = x - self.mouse_x;
                let dy = y - self.mouse_y;
                self.mouse_x = x;
                self.mouse_y = y;

                if self.dragging_settings {
                    self.settings_offset_x = (self.settings_offset_x + dx).clamp(-(self.win_w * 0.45), self.win_w * 0.45);
                    self.settings_offset_y = (self.settings_offset_y + dy).clamp(-(self.win_h * 0.45), self.win_h * 0.45);
                    self.dirty = true;
                } else if self.dragging_strip_resize {
                    // Filmstrip ALWAYS sits directly above the status bar (the 60px video transport bar
                    // floats ABOVE the filmstrip, so NEVER subtract `video_h` from `bottom_anchor`!).
                    let bottom_anchor = self.win_h - self.status_bar_height();
                    let max_h = (self.win_h * 0.36).clamp(58.0, 260.0);
                    // Lightroom-style Anchor-Locked Filmstrip Scaling:
                    // Keep the selected card (or center card) locked at its exact horizontal screen position
                    // so thumbnails grow & shrink smoothly in-place with ZERO horizontal jumping!
                    let (old_w, _, old_step) = self.filmstrip_card_metrics();
                    let vis_w = (self.win_w - space::SECTION * 2.0).max(60.0);
                    let (anchor_fpos, anchor_screen_cx) = if let Some(sel) = self.selected_entry {
                        if let Some(fp) = self.filtered_indices.iter().position(|&i| i == sel) {
                            let card_cx = fp as f32 * old_step + old_w * 0.5 - self.filmstrip_scroll_x;
                            if card_cx >= 0.0 && card_cx <= vis_w {
                                (fp as f32, card_cx)
                            } else {
                                ((self.filmstrip_scroll_x + vis_w * 0.5 - old_w * 0.5) / old_step.max(1.0), vis_w * 0.5)
                            }
                        } else {
                            ((self.filmstrip_scroll_x + vis_w * 0.5 - old_w * 0.5) / old_step.max(1.0), vis_w * 0.5)
                        }
                    } else {
                        ((self.filmstrip_scroll_x + vis_w * 0.5 - old_w * 0.5) / old_step.max(1.0), vis_w * 0.5)
                    };
                    self.filmstrip_height = (bottom_anchor - y).clamp(58.0, max_h);
                    let (new_w, _, new_step) = self.filmstrip_card_metrics();
                    let total_w = if self.filtered_indices.is_empty() {
                        0.0
                    } else {
                        (self.filtered_indices.len() - 1) as f32 * new_step + new_w
                    };
                    let max_sx = (total_w - vis_w).max(0.0);
                    self.filmstrip_scroll_x =
                        (anchor_fpos * new_step + new_w * 0.5 - anchor_screen_cx).clamp(0.0, max_sx);
                    self.dirty = true;
                } else if self.dragging_insp_resize {
                    let max_w = (self.win_w * 0.38).clamp(256.0, 420.0);
                    self.inspector_width_pref = (self.win_w - x).clamp(256.0, max_w);
                    self.dirty = true;
                } else if self.dragging_strip_scroll {
                    if let Some((tr, _thumb_x, thumb_w, max_sx)) = self.strip_scroll_track {
                        let usable = (tr.w - thumb_w).max(1.0);
                        let frac = ((x - self.strip_scroll_grab_dx - tr.x) / usable).clamp(0.0, 1.0);
                        self.filmstrip_scroll_x = frac * max_sx;
                        self.prefetch_suppressed_after_trim = false;
                        self.dirty = true;
                    }
                } else if let Some(sb) = self.dragging_scrollbar {
                    let frac = ((y - sb.track.y) / sb.track.h.max(1.0)).clamp(0.0, 1.0);
                    let pos = frac * sb.max_scroll;
                    match sb.target {
                        ScrollTarget::OssNotices => self.oss_scroll_y = pos,
                        ScrollTarget::ImageInfo => self.image_info_scroll_y = pos,
                        ScrollTarget::Inspector => self.inspector_scroll_y = pos,
                        ScrollTarget::MarkdownDoc => self.markdown.scroll_y = pos,
                        ScrollTarget::AboutDesc => self.about_desc_scroll_y = pos,
                    }
                    self.dirty = true;
                } else if self.video.dragging_seek {
                    if let Some(tr) = self.video.seek_track {
                        let ratio = ((x - tr.x) / tr.w.max(1.0)).clamp(0.0, 1.0);
                        self.video.apply_action(VideoAction::SeekRatio(ratio));
                        self.dirty = true;
                    }
                } else if self.video.dragging_vol {
                    if let Some(tr) = self.video.vol_track {
                        let ratio = ((x - tr.x) / tr.w.max(1.0)).clamp(0.0, 1.0);
                        self.video.apply_action(VideoAction::VolumeRatio(ratio));
                        self.dirty = true;
                    }
                } else if self.model3d.dragging_cube && self.model3d.scene.is_some() {
                    if dx.abs() > 0.5 || dy.abs() > 0.5 {
                        self.model3d.cube_drag_moved = true;
                    }
                    // Dragging the inner XYZ Orientation Cube freely orbits 360° in ANY direction (zero limits!)
                    self.model3d.orbit_drag(dx * 1.4, dy * 1.4);
                    self.dirty = true;
                } else if self.dragging_nav {
                    self.update_pan_from_nav(x, y);
                    self.last_motion_at = Instant::now();
                    self.motion_settle_pending = true;
                    self.dirty = true;
                } else if self.dragging_3d_pan && self.model3d.scene.is_some() {
                    self.model3d.pan_x += dx;
                    self.model3d.pan_y += dy;
                    self.model3d.dirty = true;
                    self.dirty = true;
                } else if self.dragging_canvas {
                    if self.model3d.scene.is_some() {
                        // True 360° unlimited quaternion free-orbit in ANY direction (zero pitch stop!)
                        self.model3d.orbit_drag(dx, dy);
                    } else if self.video.player.is_some() && self.pano_mode == PanoMode::Off {
                        // Smooth 1:1 GPU hand-pan across zoomed video preview!
                        let c = self.canvas_rect();
                        self.video.pan_by_drag(dx, dy, c.w, c.h);
                    } else if self.pano_mode != PanoMode::Off {
                        // Natural spherical grab-drag: dragging right pulls view right, dragging down pulls sky down!
                        let fov_scale = (self.pano_fov_deg / 75.0).clamp(0.2, 2.0);
                        self.pano_yaw -= dx * 0.0055 * fov_scale;
                        self.pano_pitch = (self.pano_pitch - dy * 0.0055 * fov_scale).clamp(-1.52, 1.52);
                    } else {
                        self.zoom_anim = None;
                        self.pan_x += dx;
                        self.pan_y += dy;
                        self.last_motion_at = Instant::now();
                        self.motion_settle_pending = true;
                        // Image panning right (`dx > 0`) shifts the visible viewport LEFT (`vis_x` decreases -> `-1`)
                        if dx.abs() > 1.0 {
                            self.pan_dir_x = if dx > 0.0 { -1 } else { 1 };
                        }
                        if dy.abs() > 1.0 {
                            self.pan_dir_y = if dy > 0.0 { -1 } else { 1 };
                        }
                    }
                    self.last_drag_x = x;
                    self.last_drag_y = y;
                    self.dirty = true;
                } else {
                    // Instant zero-lag hover detection for ALL buttons, menus, clip triangles & fade hot-zones!
                    let prev_sh = self.clip_shadow_hover;
                    let prev_hi = self.clip_highlight_hover;
                    self.clip_shadow_hover = self
                        .clip_shadow_rect
                        .map_or(false, |r| r.contains(x, y));
                    self.clip_highlight_hover = self
                        .clip_highlight_rect
                        .map_or(false, |r| r.contains(x, y));

                    let mut sig = 0u64;
                    for (idx, (r, _)) in self.hit_regions.iter().enumerate() {
                        if r.contains(x, y) {
                            sig = (idx as u64 + 1) << 8;
                        }
                    }
                    if self.strip_resize_grip.map_or(false, |r| r.contains(x, y)) {
                        sig |= 1 << 0;
                    }
                    if self.insp_resize_grip.map_or(false, |r| r.contains(x, y)) {
                        sig |= 1 << 5;
                    }
                    if (x - self.win_w * 0.5).abs() < 76.0 && y <= 32.0 {
                        sig |= 1 << 6;
                    }
                    let c = self.canvas_rect();
                    if c.contains(x, y) {
                        if x < c.x + 112.0 && y < c.bottom() - 100.0 {
                            sig |= 1 << 1;
                        }
                        if x > c.right() - 112.0 {
                            sig |= 1 << 2;
                        }
                        if x < c.x + 96.0 && y >= c.bottom() - 96.0 {
                            sig |= 1 << 3;
                        }
                        if self.pano_mode != PanoMode::Off && y > c.bottom() - 150.0 {
                            sig |= 1 << 4;
                        }
                    }
                    if sig != self.last_hover_sig
                        || self.clip_shadow_hover != prev_sh
                        || self.clip_highlight_hover != prev_hi
                    {
                        self.last_hover_sig = sig;
                        self.dirty = true;
                    }
                }
            }
            PlatformEvent::MouseDown { button, x, y, double_click, ctrl, shift } => {
                self.mouse_x = x;
                self.mouse_y = y;

                // Middle mouse drags 3D pan cleanly
                if button == MouseButton::Middle && self.model3d.scene.is_some() && self.canvas_rect().contains(x, y) {
                    self.dragging_3d_pan = true;
                    return;
                }

                // Native Right-Click Context Menu on Filmstrip Thumbnail OR Main Preview Canvas!
                if button == MouseButton::Right {
                    self.close_all_popups();
                    if self.show_about || self.show_oss_notices || self.show_image_info || self.show_shortcuts {
                        return;
                    }
                    for &(card_r, idx) in self.strip_card_rects.iter().rev() {
                        if card_r.contains(x, y) {
                            if let Some(entry) = self.entries.get(idx) {
                                let ep = entry.path.clone();
                                self.capture_video_freeze_frame();
                                self.context_menu = Some(ContextMenuState {
                                    x,
                                    y,
                                    kind: ContextMenuKind::Filmstrip {
                                        entry_idx: idx,
                                        path: ep,
                                    },
                                });
                                self.dirty = true;
                                return;
                            }
                        }
                    }
                    if self.canvas_rect().contains(x, y) {
                        if let Some(meta) = &self.active_meta {
                            let p = meta.path.clone();
                            self.capture_video_freeze_frame();
                            self.context_menu = Some(ContextMenuState {
                                x,
                                y,
                                kind: ContextMenuKind::Canvas { path: p },
                            });
                            self.dirty = true;
                        }
                    }
                    return;
                }

                if button != MouseButton::Left {
                    return;
                }

                // 0-pre. Double-clicking top toolbar Zoom pill opens inline editable zoom input (6%..10000%)!
                //        Double-clicking Video Speed button resets playback speed to default 1.0x!
                if double_click {
                    if let Some(sr) = self.video.speed_btn_rect {
                        if self.video.player.is_some() && sr.contains(x, y) {
                            self.video.reset_speed();
                            self.show_toast(if self.lang.is_zh() {
                                "播放倍速已重置: 1.0x"
                            } else {
                                "Playback speed reset: 1.0x"
                            });
                            self.dirty = true;
                            return;
                        }
                    }
                    if let Some(zr) = self.zoom_pill_rect {
                        if zr.contains(x, y) && !self.toolbar_collapsed {
                            self.show_zoom_menu = false;
                            self.zoom_input_active = true;
                            self.zoom_input_fresh = true;
                            self.input_caret_epoch = Instant::now();
                            self.input_caret_last_on = true;
                            self.zoom_input_text = format!("{}", (self.rel_zoom() * 100.0).round().max(1.0) as u32);
                            self.dirty = true;
                            return;
                        }
                    }
                }
                if self.zoom_input_active {
                    if self.zoom_pill_rect.map_or(true, |r| !r.contains(x, y)) {
                        self.zoom_input_active = false;
                        self.zoom_input_fresh = false;
                        if let Ok(pct) = self.zoom_input_text.parse::<f32>() {
                            if pct >= 1.0 {
                                let rel = (pct / 100.0).clamp(0.06, 100.0);
                                self.execute_action(HitAction::SetZoomRel(rel));
                            }
                        }
                        self.dirty = true;
                    }
                }
                if self.slideshow_input_active {
                    if self.slideshow_input_rect.map_or(true, |r| !r.contains(x, y)) {
                        self.slideshow_input_active = false;
                        self.slideshow_input_fresh = false;
                        if let Ok(sec) = self.slideshow_input_text.parse::<f32>() {
                            self.slideshow_interval_sec = sec.clamp(0.0, 10.0);
                            self.persist_prefs();
                        }
                        self.dirty = true;
                    }
                }
                // 0-pre2. Dragging Settings Modal header bar smoothly moves the modal anywhere in the window!
                if self.show_app_menu {
                    if let Some(hdr) = self.settings_drag_rect {
                        if hdr.contains(x, y) {
                            self.dragging_settings = true;
                            self.dirty = true;
                            return;
                        }
                    }
                }

                // 0. Filmstrip top-edge vertical resize grip & Inspector left-edge horizontal resize grip!
                if let Some(grip) = self.strip_resize_grip {
                    if grip.contains(x, y) {
                        self.dragging_strip_resize = true;
                        self.dirty = true;
                        return;
                    }
                }
                if let Some(grip) = self.insp_resize_grip {
                    if grip.contains(x, y) {
                        self.dragging_insp_resize = true;
                        self.dirty = true;
                        return;
                    }
                }
                // 0a. Thin Filmstrip horizontal scrollbar 1:1 OS-native thumb grab & track click!
                if let Some((tr, thumb_x, thumb_w, max_sx)) = self.strip_scroll_track {
                    let hit = RectF::new(tr.x, tr.y - 6.0, tr.w, tr.h + 12.0);
                    if hit.contains(x, y) && max_sx > 1.0 {
                        if x >= thumb_x && x <= thumb_x + thumb_w {
                            self.strip_scroll_grab_dx = x - thumb_x;
                        } else {
                            self.strip_scroll_grab_dx = thumb_w * 0.5;
                            let usable = (tr.w - thumb_w).max(1.0);
                            let frac = ((x - self.strip_scroll_grab_dx - tr.x) / usable).clamp(0.0, 1.0);
                            self.filmstrip_scroll_x = frac * max_sx;
                        }
                        self.dragging_strip_scroll = true;
                        self.prefetch_suppressed_after_trim = false;
                        self.dirty = true;
                        return;
                    }
                }

                // 0. Interactive Scrollbar track click / drag (OSS Notices, Image Info, Inspector)
                for &(target, track, max_s) in self.scroll_tracks.iter().rev() {
                    let hit = RectF::new(track.x - 4.0, track.y, track.w + 8.0, track.h);
                    if hit.contains(x, y) && max_s > 1.0 {
                        let frac = ((y - track.y) / track.h.max(1.0)).clamp(0.0, 1.0);
                        let pos = frac * max_s;
                        match target {
                            ScrollTarget::OssNotices => self.oss_scroll_y = pos,
                            ScrollTarget::ImageInfo => self.image_info_scroll_y = pos,
                            ScrollTarget::Inspector => self.inspector_scroll_y = pos,
                            ScrollTarget::MarkdownDoc => self.markdown.scroll_y = pos,
                            ScrollTarget::AboutDesc => self.about_desc_scroll_y = pos,
                        }
                        self.dragging_scrollbar = Some(ScrollbarDrag {
                            target,
                            track,
                            max_scroll: max_s,
                        });
                        self.dirty = true;
                        return;
                    }
                }

                // 0b. Video seek / volume slider continuous drag
                if let Some(sr) = self.video.seek_track {
                    if self.video.player.is_some() && sr.contains(x, y) {
                        self.video.dragging_seek = true;
                        let ratio = ((x - sr.x) / sr.w.max(1.0)).clamp(0.0, 1.0);
                        self.video.apply_action(VideoAction::SeekRatio(ratio));
                        self.dirty = true;
                        return;
                    }
                }
                if let Some(vr) = self.video.vol_track {
                    if self.video.player.is_some() && vr.contains(x, y) {
                        self.video.dragging_vol = true;
                        let ratio = ((x - vr.x) / vr.w.max(1.0)).clamp(0.0, 1.0);
                        self.video.apply_action(VideoAction::VolumeRatio(ratio));
                        self.dirty = true;
                        return;
                    }
                }

                // 0. Grab floating XYZ Orientation Cube for smooth dragging inside preview canvas
                if self.model3d.scene.is_some()
                    && !self.model3d.cube_collapsed
                    && self.model3d.cube_box_rect.map_or(false, |r| r.contains(x, y))
                    && !self.model3d.cube_toggle_rect.map_or(false, |r| r.contains(x, y))
                {
                    self.model3d.dragging_cube = true;
                    self.model3d.cube_drag_moved = false;
                    self.dirty = true;
                    return;
                }

                // 1. Hit-test UI controls & modals in reverse Z-order (topmost first!)
                self.pano_speed_focused = false;
                for (rect, action) in self.hit_regions.iter().rev().cloned().collect::<Vec<_>>() {
                    if rect.contains(x, y) {
                        // Ctrl+Click / Shift+Click multi-select inside Filmstrip!
                        if let HitAction::SelectEntry(idx) = action {
                            if ctrl {
                                if self.selected_entries.contains(&idx) && self.selected_entries.len() > 1 {
                                    self.selected_entries.remove(&idx);
                                } else {
                                    self.selected_entries.insert(idx);
                                }
                                self.selection_anchor = Some(idx);
                                self.dirty = true;
                                return;
                            } else if shift {
                                let anchor = self.selection_anchor.or(self.selected_entry).unwrap_or(idx);
                                if let (Some(p0), Some(p1)) = (
                                    self.filtered_indices.iter().position(|&i| i == anchor),
                                    self.filtered_indices.iter().position(|&i| i == idx),
                                ) {
                                    let (lo, hi) = if p0 <= p1 { (p0, p1) } else { (p1, p0) };
                                    self.selected_entries.clear();
                                    for fpos in lo..=hi {
                                        self.selected_entries.insert(self.filtered_indices[fpos]);
                                    }
                                    self.dirty = true;
                                    return;
                                }
                            } else {
                                self.selected_entries.clear();
                                self.selected_entries.insert(idx);
                                self.selection_anchor = Some(idx);
                            }
                        }
                        self.execute_action(action);
                        self.dirty = true;
                        return;
                    }
                }

                // Clicking outside open dropdowns / context menu closes them cleanly
                if self.show_zoom_menu
                    || self.show_pano_menu
                    || self.show_theme_menu
                    || self.show_lang_menu
                    || self.show_fc_menu
                    || self.show_app_menu
                    || self.video.speed_menu_open
                    || self.context_menu.is_some()
                {
                    self.close_all_popups();
                    self.dirty = true;
                    return;
                }
                if self.show_about || self.show_oss_notices || self.show_image_info || self.show_shortcuts {
                    return;
                }

                // 2. Smooth Navigator Minimap drag (preserve grab offset for zero jump!)
                if let Some(nav_img) = self.nav_img_rect {
                    if nav_img.contains(x, y) {
                        self.dragging_nav = true;
                        self.zoom_anim = None;
                        if let Some(nb) = self.nav_box_rect {
                            if nb.contains(x, y) {
                                self.nav_grab_dx = x - (nb.x + nb.w * 0.5);
                                self.nav_grab_dy = y - (nb.y + nb.h * 0.5);
                            } else {
                                self.nav_grab_dx = 0.0;
                                self.nav_grab_dy = 0.0;
                                self.update_pan_from_nav(x, y);
                            }
                        }
                        self.dirty = true;
                        return;
                    }
                }

                // 3. Canvas double-click smoothly glides Fit (100%) <-> target zoom anchored at cursor (x, y)!
                //    Works seamlessly for Photos, RAWs, CAD, AND live GPU Videos!
                let canvas = self.canvas_rect();
                if canvas.contains(x, y) {
                    if double_click && self.video.player.is_some() && self.pano_mode == PanoMode::Off {
                        let nx = (x - (canvas.x + canvas.w * 0.5)) / canvas.w.max(1.0);
                        let ny = (y - (canvas.y + canvas.h * 0.5)) / canvas.h.max(1.0);
                        self.video.toggle_dblclick_zoom(nx, ny);
                        self.dirty = true;
                    } else if double_click && self.pano_mode == PanoMode::Off && self.model3d.scene.is_none() {
                        let fz = self.fit_zoom();
                        if self.zoom_fit || self.rel_zoom() <= 1.02 {
                            let target_z = (fz * self.dblclick_rel_zoom).clamp(0.05, 64.0);
                            let base_z = self.current_zoom();
                            let rel_x = x - (canvas.x + canvas.w * 0.5 + self.pan_x);
                            let rel_y = y - (canvas.y + canvas.h * 0.5 + self.pan_y);
                            let ratio = target_z / base_z.max(1e-5);
                            let new_px = self.pan_x - rel_x * (ratio - 1.0);
                            let new_py = self.pan_y - rel_y * (ratio - 1.0);
                            self.start_smooth_zoom(target_z, new_px, new_py, false, 165.0);
                        } else {
                            self.start_smooth_zoom(fz, 0.0, 0.0, true, 165.0);
                        }
                        self.dirty = true;
                    } else if self.markdown.active {
                        // Interactive Markdown canvas does not drag-pan like raster images
                    } else {
                        self.dragging_canvas = true;
                        self.last_drag_x = x;
                        self.last_drag_y = y;
                    }
                }
            }
            PlatformEvent::MouseUp { button: MouseButton::Left, x, y } => {
                if self.model3d.dragging_cube {
                    let moved = self.model3d.cube_drag_moved;
                    self.model3d.dragging_cube = false;
                    self.model3d.cube_drag_moved = false;
                    if !moved {
                        for (rect, action) in self.hit_regions.iter().rev().cloned().collect::<Vec<_>>() {
                            if rect.contains(x, y) {
                                if let HitAction::Model3d(act) = action {
                                    self.model3d.apply_action(act);
                                    break;
                                }
                            }
                        }
                    } else if !self.use_gpu_mesh3d {
                        self.model3d.dirty = true;
                    }
                    self.dirty = true;
                }
                let was_3d = self.dragging_canvas && self.model3d.scene.is_some();
                let was_pan = self.dragging_canvas || self.dragging_nav;
                let was_resize = self.dragging_strip_resize || self.dragging_insp_resize;
                self.dragging_canvas = false;
                self.dragging_nav = false;
                self.dragging_settings = false;
                self.dragging_scrollbar = None;
                self.dragging_strip_resize = false;
                self.dragging_insp_resize = false;
                self.dragging_strip_scroll = false;
                self.video.dragging_seek = false;
                self.video.dragging_vol = false;
                if was_pan {
                    self.last_psb_req_at = Instant::now() - Duration::from_secs(1);
                    self.request_psb_roi_if_needed();
                }
                if was_resize {
                    self.persist_prefs();
                    self.dirty = true;
                }
                if was_3d {
                    self.model3d.dirty = true;
                    self.dirty = true;
                }
            }
            PlatformEvent::MouseUp { button: MouseButton::Middle, .. } => {
                if self.dragging_3d_pan {
                    self.dragging_3d_pan = false;
                    self.model3d.dirty = true;
                    self.dirty = true;
                }
            }
            PlatformEvent::MouseWheel { delta_y, x, y, .. } => {
                if self.show_image_info {
                    self.image_info_scroll_y = (self.image_info_scroll_y - delta_y * 42.0)
                        .clamp(0.0, self.image_info_max_scroll);
                    self.dirty = true;
                    return;
                }
                if self.show_oss_notices {
                    self.oss_scroll_y = (self.oss_scroll_y - delta_y * 48.0).clamp(0.0, self.oss_max_scroll);
                    self.dirty = true;
                    return;
                }
                if self.show_about {
                    self.about_desc_scroll_y = (self.about_desc_scroll_y - delta_y * 36.0)
                        .clamp(0.0, self.about_desc_max_scroll);
                    self.dirty = true;
                    return;
                }
                if self.show_shortcuts || self.show_assoc_guide {
                    return;
                }
                if self.show_lang_menu {
                    self.lang_scroll_y = (self.lang_scroll_y - delta_y * 36.0).clamp(0.0, self.lang_max_scroll);
                    self.dirty = true;
                    return;
                }
                // Mouse wheel over top-bar Slideshow duration input box smoothly nudges 0.0–10.0s (±0.5s)!
                if let Some(sr) = self.slideshow_input_rect {
                    if sr.contains(x, y) && !self.toolbar_collapsed {
                        let step = if delta_y > 0.0 { 0.5 } else { -0.5 };
                        self.slideshow_interval_sec =
                            ((self.slideshow_interval_sec + step) * 2.0).round() * 0.5;
                        self.slideshow_interval_sec = self.slideshow_interval_sec.clamp(0.0, 10.0);
                        self.persist_prefs();
                        self.dirty = true;
                        return;
                    }
                }
                // Vertical scroll inside right Inspector panel
                let insp_x = self.win_w - self.inspector_width();
                let status_h = self.status_bar_height();
                let video_h = if self.video.player.is_some() { 60.0 } else { 0.0 };
                let strip_h = if self.is_filmstrip_visible() { self.effective_filmstrip_height() } else { 0.0 };
                // Bottom-to-top layout: StatusBar -> Filmstrip -> Video Transport Bar!
                let strip_bot = self.win_h - status_h;
                let strip_top = strip_bot - strip_h;
                let insp_bot = strip_top - video_h;
                if self.show_inspector && self.pano_mode == PanoMode::Off && x >= insp_x && y >= self.toolbar_height() && y < insp_bot {
                    self.inspector_scroll_y = (self.inspector_scroll_y - delta_y * 36.0)
                        .clamp(0.0, self.inspector_max_scroll);
                    self.dirty = true;
                    return;
                }
                // Horizontal scroll over filmstrip (works identically in Photo, RAW, 3D, CAD, and Video modes!)
                if self.is_filmstrip_visible() && !self.entries.is_empty() && y >= strip_top && y < strip_bot {
                    let (_, _, card_step) = self.filmstrip_card_metrics();
                    let max_sx = (self.filtered_indices.len() as f32 * card_step - self.win_w + 24.0).max(0.0);
                    self.filmstrip_scroll_x = (self.filmstrip_scroll_x - delta_y * (card_step * 1.4)).clamp(0.0, max_sx);
                    self.prefetch_suppressed_after_trim = false;
                    self.dirty = true;
                    return;
                }
                if self.canvas_rect().contains(x, y) {
                    if self.markdown.active {
                        self.markdown.scroll_by(-delta_y * 78.0);
                        self.dirty = true;
                        return;
                    }
                    let is_doc_cur = self.active_meta.as_ref().map_or(false, |m| m.is_pdf_doc);
                    if self.model3d.scene.is_some() {
                        // Cursor-anchored 3D zoom matching the exact photo zoom feel!
                        let c = self.canvas_rect();
                        let old_z = self.model3d.zoom;
                        let factor = if delta_y > 0.0 { 1.15 } else { 1.0 / 1.15 };
                        let new_z = (old_z * factor).clamp(0.20, 12.0);
                        let rel_x = x - (c.x + c.w * 0.5 + self.model3d.pan_x);
                        let rel_y = y - (c.y + c.h * 0.5 + self.model3d.pan_y);
                        let ratio = new_z / old_z.max(1e-5);
                        self.model3d.pan_x -= rel_x * (ratio - 1.0);
                        self.model3d.pan_y -= rel_y * (ratio - 1.0);
                        self.model3d.zoom = new_z;
                        self.model3d.dirty = true;
                    } else if self.video.player.is_some() && self.pano_mode == PanoMode::Off {
                        // Silky 60FPS cursor-anchored GPU video zoom!
                        let c = self.canvas_rect();
                        let nx = (x - (c.x + c.w * 0.5)) / c.w.max(1.0);
                        let ny = (y - (c.y + c.h * 0.5)) / c.h.max(1.0);
                        self.video.zoom_by_wheel(delta_y, nx, ny);
                    } else if self.pano_mode != PanoMode::Off {
                        // 60FPS silky damped panorama FOV zoom!
                        self.pano_fov_target = (self.pano_fov_target - delta_y * 5.0).clamp(12.0, 125.0);
                    } else if is_doc_cur && self.doc_view_mode == DocViewMode::ContinuousScroll {
                        // 适合宽度滚动: mouse wheel smoothly scrolls vertically across all pages!
                        self.scroll_continuous_doc(delta_y * 110.0);
                    } else if is_doc_cur
                        && matches!(self.doc_view_mode, DocViewMode::SinglePage | DocViewMode::ReadingMode)
                        && self.zoom_fit
                        && self.pdf_total_pages > 1
                    {
                        // 适合一个整页 / 阅读模式: mouse wheel up/down flips pages directly!
                        if let Some(sel) = self.selected_entry {
                            if delta_y < 0.0 && self.pdf_page + 1 < self.pdf_total_pages {
                                let target = self.pdf_page + 1;
                                self.select_entry_ex(sel, false, target);
                            } else if delta_y > 0.0 && self.pdf_page > 0 {
                                let target = self.pdf_page - 1;
                                self.select_entry_ex(sel, false, target);
                            }
                        }
                    } else {
                        // 60FPS silky cursor-anchored smooth damped LR zoom (wheel UP zooms in, wheel DOWN zooms out!)
                        let (base_z, base_px, base_py) = if let Some(a) = self.zoom_anim {
                            (a.target_zoom, a.target_pan_x, a.target_pan_y)
                        } else {
                            (self.current_zoom(), self.pan_x, self.pan_y)
                        };
                        let fz = self.fit_zoom();
                        let factor = if delta_y > 0.0 { 1.18 } else { 1.0 / 1.18 };
                        let new_z = (base_z * factor).clamp((fz * 0.06).max(0.01), (fz * 100.0).max(100.0));
                        let c = self.canvas_rect();
                        let rel_x = x - (c.x + c.w * 0.5 + base_px);
                        let rel_y = y - (c.y + c.h * 0.5 + base_py);
                        let ratio = new_z / base_z.max(1e-5);
                        let new_px = base_px - rel_x * (ratio - 1.0);
                        let new_py = base_py - rel_y * (ratio - 1.0);
                        self.start_smooth_zoom(new_z, new_px, new_py, false, 85.0);
                    }
                    self.dirty = true;
                }
            }
            PlatformEvent::KeyDown { key, ctrl, shift, alt } => {
                // Direct numeric text entry when Video Custom Playback Speed box is focused (`0.25x..8.0x`)!
                if self.video.custom_speed_editing {
                    let ch_opt = match key {
                        KeyCode::Digit0 => Some('0'),
                        KeyCode::Digit1 => Some('1'),
                        KeyCode::Digit2 => Some('2'),
                        KeyCode::Digit3 => Some('3'),
                        KeyCode::Digit4 => Some('4'),
                        KeyCode::Digit5 => Some('5'),
                        KeyCode::Digit6 => Some('6'),
                        KeyCode::Digit7 => Some('7'),
                        KeyCode::Digit8 => Some('8'),
                        KeyCode::Digit9 => Some('9'),
                        KeyCode::Period => if !self.video.custom_speed_text.contains('.') { Some('.') } else { None },
                        _ => None,
                    };
                    if let Some(ch) = ch_opt {
                        if self.video.custom_speed_text.len() < 5 {
                            self.video.custom_speed_text.push(ch);
                        }
                        self.dirty = true;
                        return;
                    }
                    match key {
                        KeyCode::Backspace => {
                            self.video.custom_speed_text.pop();
                            self.dirty = true;
                            return;
                        }
                        KeyCode::Enter => {
                            if let Ok(val) = self.video.custom_speed_text.parse::<f32>() {
                                if val >= 0.1 {
                                    self.video.apply_action(VideoAction::SetSpeed(val));
                                }
                            }
                            self.video.custom_speed_editing = false;
                            self.dirty = true;
                            return;
                        }
                        KeyCode::Escape => {
                            self.video.custom_speed_editing = false;
                            self.dirty = true;
                            return;
                        }
                        _ => {}
                    }
                }
                // Direct numeric text entry for top-bar Slideshow duration input box (0–10s)!
                if self.slideshow_input_active {
                    let ch_opt = match key {
                        KeyCode::Digit0 => Some('0'),
                        KeyCode::Digit1 => Some('1'),
                        KeyCode::Digit2 => Some('2'),
                        KeyCode::Digit3 => Some('3'),
                        KeyCode::Digit4 => Some('4'),
                        KeyCode::Digit5 => Some('5'),
                        KeyCode::Digit6 => Some('6'),
                        KeyCode::Digit7 => Some('7'),
                        KeyCode::Digit8 => Some('8'),
                        KeyCode::Digit9 => Some('9'),
                        KeyCode::Period => {
                            if !self.slideshow_input_text.contains('.') {
                                Some('.')
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some(ch) = ch_opt {
                        if self.slideshow_input_fresh {
                            self.slideshow_input_text.clear();
                            self.slideshow_input_fresh = false;
                        }
                        if self.slideshow_input_text.len() < 4 {
                            self.slideshow_input_text.push(ch);
                        }
                        self.input_caret_epoch = Instant::now();
                        self.input_caret_last_on = true;
                        self.dirty = true;
                        return;
                    }
                    match key {
                        KeyCode::Backspace => {
                            if self.slideshow_input_fresh {
                                self.slideshow_input_text.clear();
                                self.slideshow_input_fresh = false;
                            } else {
                                self.slideshow_input_text.pop();
                            }
                            self.input_caret_epoch = Instant::now();
                            self.input_caret_last_on = true;
                            self.dirty = true;
                            return;
                        }
                        KeyCode::Enter => {
                            self.slideshow_input_active = false;
                            self.slideshow_input_fresh = false;
                            if let Ok(sec) = self.slideshow_input_text.parse::<f32>() {
                                self.slideshow_interval_sec = sec.clamp(0.0, 10.0);
                                self.persist_prefs();
                            }
                            self.dirty = true;
                            return;
                        }
                        KeyCode::Escape => {
                            self.slideshow_input_active = false;
                            self.slideshow_input_fresh = false;
                            self.dirty = true;
                            return;
                        }
                        _ => {}
                    }
                }
                // Direct numeric text entry when top toolbar Zoom pill is in inline edit mode (6%..10000%)!
                if self.zoom_input_active {
                    let digit_ch = match key {
                        KeyCode::Digit0 => Some('0'),
                        KeyCode::Digit1 => Some('1'),
                        KeyCode::Digit2 => Some('2'),
                        KeyCode::Digit3 => Some('3'),
                        KeyCode::Digit4 => Some('4'),
                        KeyCode::Digit5 => Some('5'),
                        KeyCode::Digit6 => Some('6'),
                        KeyCode::Digit7 => Some('7'),
                        KeyCode::Digit8 => Some('8'),
                        KeyCode::Digit9 => Some('9'),
                        _ => None,
                    };
                    if let Some(ch) = digit_ch {
                        if self.zoom_input_fresh {
                            self.zoom_input_text.clear();
                            self.zoom_input_fresh = false;
                        }
                        if self.zoom_input_text.len() < 5 {
                            self.zoom_input_text.push(ch);
                        }
                        self.input_caret_epoch = Instant::now();
                        self.input_caret_last_on = true;
                        self.dirty = true;
                        return;
                    }
                    match key {
                        KeyCode::Backspace => {
                            if self.zoom_input_fresh {
                                self.zoom_input_text.clear();
                                self.zoom_input_fresh = false;
                            } else {
                                self.zoom_input_text.pop();
                            }
                            self.input_caret_epoch = Instant::now();
                            self.input_caret_last_on = true;
                            self.dirty = true;
                            return;
                        }
                        KeyCode::Enter => {
                            self.zoom_input_active = false;
                            self.zoom_input_fresh = false;
                            if let Ok(pct) = self.zoom_input_text.parse::<f32>() {
                                let rel = (pct / 100.0).clamp(0.06, 100.0);
                                self.execute_action(HitAction::SetZoomRel(rel));
                            }
                            self.dirty = true;
                            return;
                        }
                        KeyCode::Escape => {
                            self.zoom_input_active = false;
                            self.zoom_input_fresh = false;
                            self.dirty = true;
                            return;
                        }
                        _ => {}
                    }
                }
                // Direct numeric text entry when Panorama Auto-Rotate Speed input box is focused!
                if self.pano_mode != PanoMode::Off && self.pano_speed_focused {
                    let digit_ch = match key {
                        KeyCode::Digit0 => Some('0'),
                        KeyCode::Digit1 => Some('1'),
                        KeyCode::Digit2 => Some('2'),
                        KeyCode::Digit3 => Some('3'),
                        KeyCode::Digit4 => Some('4'),
                        KeyCode::Digit5 => Some('5'),
                        KeyCode::Digit6 => Some('6'),
                        KeyCode::Digit7 => Some('7'),
                        KeyCode::Digit8 => Some('8'),
                        KeyCode::Digit9 => Some('9'),
                        KeyCode::Period => Some('.'),
                        _ => None,
                    };
                    if let Some(ch) = digit_ch {
                        if self.pano_speed_text.len() < 5 && (ch != '.' || !self.pano_speed_text.contains('.')) {
                            self.pano_speed_text.push(ch);
                            if let Ok(v) = self.pano_speed_text.parse::<f32>() {
                                self.pano_auto_speed = v.clamp(0.01, 2.5);
                            }
                        }
                        self.dirty = true;
                        return;
                    }
                    match key {
                        KeyCode::Backspace => {
                            self.pano_speed_text.pop();
                            if let Ok(v) = self.pano_speed_text.parse::<f32>() {
                                self.pano_auto_speed = v.clamp(0.01, 2.5);
                            }
                            self.dirty = true;
                            return;
                        }
                        KeyCode::Enter | KeyCode::Escape => {
                            self.pano_speed_focused = false;
                            if let Ok(v) = self.pano_speed_text.parse::<f32>() {
                                self.pano_auto_speed = v.clamp(0.01, 2.5);
                            }
                            self.pano_speed_text = format!("{:.2}", self.pano_auto_speed);
                            self.dirty = true;
                            return;
                        }
                        _ => {}
                    }
                }
                match key {
                    KeyCode::Escape => {
                        if self.show_about
                            || self.show_oss_notices
                            || self.show_image_info
                            || self.show_shortcuts
                            || self.show_assoc_guide
                            || self.show_app_menu
                            || self.show_zoom_menu
                            || self.show_pano_menu
                            || self.show_theme_menu
                            || self.show_lang_menu
                            || self.show_fc_menu
                            || self.show_doc_view_menu
                        {
                            self.show_about = false;
                            self.show_oss_notices = false;
                            self.show_image_info = false;
                            self.show_shortcuts = false;
                            self.show_assoc_guide = false;
                            self.close_all_popups();
                        } else if self.doc_view_mode == DocViewMode::ReadingMode {
                            self.apply_doc_view_mode(DocViewMode::SinglePage);
                        } else if self.pano_mode != PanoMode::Off {
                            self.pano_mode = PanoMode::Off;
                        }
                    }
                    KeyCode::KeyH if ctrl && self.active_meta.as_ref().map_or(false, |m| m.is_pdf_doc) => {
                        let next = if self.doc_view_mode == DocViewMode::ReadingMode {
                            DocViewMode::SinglePage
                        } else {
                            DocViewMode::ReadingMode
                        };
                        self.apply_doc_view_mode(next);
                    }
                    KeyCode::KeyI if self.show_doc_view_menu => {
                        self.apply_doc_view_mode(DocViewMode::ContinuousScroll);
                    }
                    KeyCode::KeyO if self.show_doc_view_menu => {
                        self.apply_doc_view_mode(DocViewMode::SinglePage);
                    }
                    KeyCode::Up if self.markdown.active => {
                        self.markdown.scroll_by(-90.0);
                    }
                    KeyCode::Down if self.markdown.active => {
                        self.markdown.scroll_by(90.0);
                    }
                    KeyCode::PageUp if self.markdown.active => {
                        let step = (self.markdown.last_canvas_h * 0.85).max(240.0);
                        self.markdown.scroll_by(-step);
                    }
                    KeyCode::PageDown if self.markdown.active => {
                        let step = (self.markdown.last_canvas_h * 0.85).max(240.0);
                        self.markdown.scroll_by(step);
                    }
                    KeyCode::Up if self.active_meta.as_ref().map_or(false, |m| m.is_pdf_doc) => {
                        if self.doc_view_mode == DocViewMode::ContinuousScroll {
                            self.scroll_continuous_doc(140.0);
                        } else if self.pdf_page > 0 {
                            if let Some(sel) = self.selected_entry {
                                let target = self.pdf_page - 1;
                                self.select_entry_ex(sel, false, target);
                            }
                        }
                    }
                    KeyCode::Down if self.active_meta.as_ref().map_or(false, |m| m.is_pdf_doc) => {
                        if self.doc_view_mode == DocViewMode::ContinuousScroll {
                            self.scroll_continuous_doc(-140.0);
                        } else if self.pdf_page + 1 < self.pdf_total_pages {
                            if let Some(sel) = self.selected_entry {
                                let target = self.pdf_page + 1;
                                self.select_entry_ex(sel, false, target);
                            }
                        }
                    }
                    KeyCode::F1 => {
                        self.close_all_popups();
                        self.show_shortcuts = !self.show_shortcuts;
                    }
                    KeyCode::KeyO if ctrl => self.trigger_open_dialog(),
                    KeyCode::KeyW if ctrl => self.close_current_file(),
                    KeyCode::KeyQ if ctrl && alt => self.quit_requested = true,
                    KeyCode::KeyZ if ctrl => self.undo_remove(),
                    KeyCode::Left => {
                        if self.video.player.is_some() {
                            self.video.apply_action(VideoAction::StepBack);
                        } else {
                            self.step_file(-1);
                        }
                    }
                    KeyCode::Right => {
                        if self.video.player.is_some() {
                            self.video.apply_action(VideoAction::StepForward);
                        } else {
                            self.step_file(1);
                        }
                    }
                    KeyCode::Space if self.video.player.is_some() => {
                        self.video.apply_action(VideoAction::TogglePlay);
                    }
                    KeyCode::Space if !self.anim_frames.is_empty() => {
                        self.anim_playing = !self.anim_playing;
                        self.anim_last_tick = Instant::now();
                        self.show_toast(if self.anim_playing {
                            "动图继续播放"
                        } else {
                            "动图已暂停 (按 Space 继续)"
                        });
                    }
                    KeyCode::KeyM if self.video.player.is_some() => {
                        self.video.apply_action(VideoAction::ToggleMute);
                    }
                    KeyCode::PageUp if self.pdf_total_pages > 1 && self.pdf_page > 0 => {
                        if let Some(sel) = self.selected_entry {
                            let target = self.pdf_page - 1;
                            self.select_entry_ex(sel, false, target);
                        }
                    }
                    KeyCode::PageDown if self.pdf_total_pages > 1 && self.pdf_page + 1 < self.pdf_total_pages => {
                        if let Some(sel) = self.selected_entry {
                            let target = self.pdf_page + 1;
                            self.select_entry_ex(sel, false, target);
                        }
                    }
                    KeyCode::Home if !self.filtered_indices.is_empty() => {
                        let first = self.filtered_indices[0];
                        self.select_entry(first);
                    }
                    KeyCode::End if !self.filtered_indices.is_empty() => {
                        let last = *self.filtered_indices.last().unwrap();
                        self.select_entry(last);
                    }
                    KeyCode::Delete => {
                        if let Some(sel) = self.selected_entry {
                            self.remove_entry(sel);
                        }
                    }
                    KeyCode::Plus => {
                        if self.video.player.is_some() {
                            let target = (self.video.zoom_target * 1.25).clamp(0.25, 16.0);
                            self.video.set_zoom_target(target);
                        } else {
                            let z = self.current_zoom();
                            self.start_smooth_zoom((z * 1.25).min(64.0), self.pan_x, self.pan_y, false, 110.0);
                        }
                    }
                    KeyCode::Minus => {
                        if self.video.player.is_some() {
                            let target = (self.video.zoom_target / 1.25).clamp(0.25, 16.0);
                            self.video.set_zoom_target(target);
                        } else {
                            let z = self.current_zoom();
                            self.start_smooth_zoom((z / 1.25).max(0.05), self.pan_x, self.pan_y, false, 110.0);
                        }
                    }
                    KeyCode::KeyF if self.single_key_shortcuts || ctrl => {
                        if self.video.player.is_some() {
                            self.video.reset_zoom_pan();
                        } else {
                            let fz = self.fit_zoom();
                            self.start_smooth_zoom(fz, 0.0, 0.0, true, 160.0);
                        }
                    }
                    KeyCode::KeyZ if !ctrl && self.single_key_shortcuts && self.pano_mode == PanoMode::Off => {
                        if self.video.player.is_some() {
                            self.video.toggle_dblclick_zoom(0.0, 0.0);
                        } else {
                            let fz = self.fit_zoom();
                            if self.zoom_fit || self.rel_zoom() <= 1.02 {
                                self.start_smooth_zoom((fz * self.dblclick_rel_zoom).clamp(0.05, 64.0), 0.0, 0.0, false, 160.0);
                            } else {
                                self.start_smooth_zoom(fz, 0.0, 0.0, true, 160.0);
                            }
                        }
                    }
                    KeyCode::Digit0 if ctrl => {
                        if self.video.player.is_some() {
                            self.video.reset_zoom_pan();
                        } else {
                            let fz = self.fit_zoom();
                            self.start_smooth_zoom(fz, 0.0, 0.0, true, 160.0);
                        }
                    }
                    KeyCode::Digit1 if ctrl => {
                        if self.video.player.is_some() {
                            self.video.reset_zoom_pan();
                        } else {
                            self.start_smooth_zoom(1.0, 0.0, 0.0, false, 160.0);
                        }
                    }
                    // Main row & Numpad 0–5 star rating: 0 clears star rating, 1–5 sets star rating!
                    KeyCode::Digit0 if !ctrl && self.single_key_shortcuts => self.apply_rating(0),
                    KeyCode::Digit1 if !ctrl && self.single_key_shortcuts => self.apply_rating(1),
                    KeyCode::Digit2 if !ctrl && self.single_key_shortcuts => self.apply_rating(2),
                    KeyCode::Digit3 if !ctrl && self.single_key_shortcuts => self.apply_rating(3),
                    KeyCode::Digit4 if !ctrl && self.single_key_shortcuts => self.apply_rating(4),
                    KeyCode::Digit5 if !ctrl && self.single_key_shortcuts => self.apply_rating(5),
                    KeyCode::KeyR if self.single_key_shortcuts => {
                        if shift {
                            self.rot90 = (self.rot90 + 3) % 4;
                        } else {
                            self.rot90 = (self.rot90 + 1) % 4;
                        }
                        if self.video.player.is_some() {
                            self.video.set_transform((self.rot90 as u16) * 90, self.flip_h, self.flip_v);
                        }
                    }
                    KeyCode::KeyH if self.single_key_shortcuts => {
                        self.flip_h = !self.flip_h;
                        if self.video.player.is_some() {
                            self.video.set_transform((self.rot90 as u16) * 90, self.flip_h, self.flip_v);
                        }
                    }
                    KeyCode::KeyV if self.single_key_shortcuts => {
                        self.flip_v = !self.flip_v;
                        if self.video.player.is_some() {
                            self.video.set_transform((self.rot90 as u16) * 90, self.flip_h, self.flip_v);
                        }
                    }
                    KeyCode::KeyP if self.single_key_shortcuts => {
                        self.pano_mode = if self.pano_mode == PanoMode::Off {
                            PanoMode::Sphere
                        } else {
                            PanoMode::Off
                        };
                    }
                    KeyCode::KeyI if self.single_key_shortcuts => {
                        self.show_inspector = !self.show_inspector;
                        self.persist_prefs();
                    }
                    KeyCode::KeyB if self.single_key_shortcuts => {
                        self.show_filmstrip = !self.show_filmstrip;
                        self.persist_prefs();
                    }
                    _ => {}
                }
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn update_pan_from_nav(&mut self, mx: f32, my: f32) {
        let Some(nav_img) = self.nav_img_rect else {
            return;
        };
        let (iw, ih) = self.effective_image_dims();
        let z = self.current_zoom();
        let nx = ((mx - self.nav_grab_dx - nav_img.x) / nav_img.w.max(1.0)).clamp(0.0, 1.0);
        let ny = ((my - self.nav_grab_dy - nav_img.y) / nav_img.h.max(1.0)).clamp(0.0, 1.0);
        let eff = self.effective_scale();
        self.pan_x = (0.5 - nx) * iw * (z / eff);
        self.pan_y = (0.5 - ny) * ih * (z / eff);
    }

    fn trigger_open_dialog(&mut self) {
        let title = if self.lang.is_zh() {
            "打开图片或 RAW 文件"
        } else {
            "Open Image or RAW File"
        };
        #[cfg(target_os = "macos")]
        {
            if let Some(path) = rfd::FileDialog::new().set_title(title).pick_file() {
                self.open_path(path);
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            if self.open_dialog_rx.is_some() {
                return;
            }
            let (tx, rx) = mpsc::channel::<Option<PathBuf>>();
            self.open_dialog_rx = Some(rx);
            let wake_ref = Arc::clone(&self.wake_cb);
            let title_s = title.to_string();
            let _ = std::thread::Builder::new()
                .name("jojiu-open-dialog".into())
                .spawn(move || {
                    let picked = rfd::FileDialog::new().set_title(&title_s).pick_file();
                    let _ = tx.send(picked);
                    fire_wake(&wake_ref);
                });
        }
    }

    /// Toggle RAW Sensor Restoration (`RAW还原:开/关`) WITHOUT resetting current zoom level or pan position!
    fn toggle_raw_sensor(&mut self) {
        self.raw_sensor_mode = !self.raw_sensor_mode;
        self.persist_prefs();
        if let Some(idx) = self.selected_entry {
            if let Some(entry) = self.entries.get(idx).cloned() {
                if entry.is_raw {
                    let want_raw = self.raw_sensor_mode;
                    self.clear_slide_cache();
                    self.loading_label = Some(
                        if self.lang.is_zh() {
                            if want_raw { "RAW 还原中..." } else { "切换嵌入图..." }
                        } else {
                            "Reloading RAW..."
                        }
                        .into(),
                    );
                    let gen = self.gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
                    self.submit_decode(DecodeRequestMsg::Load {
                        gen,
                        path: entry.path,
                        raw_sensor_mode: want_raw,
                        wide_gamut_hdr: self.wide_gamut_hdr,
                        rapid_preview: false,
                        force_full_res: self.pano_mode != PanoMode::Off,
                        pdf_page: self.pdf_page,
                        doc_continuous: self.doc_view_mode == DocViewMode::ContinuousScroll,
                    });
                    self.dirty = true;
                }
            }
        }
    }

    fn apply_rating(&mut self, stars: u8) {
        if let Some(sel) = self.selected_entry {
            if let Some(e) = self.entries.get_mut(sel) {
                let next = if stars == 0 || e.rating == stars { 0 } else { stars.min(5) };
                e.rating = next;
                if next == 0 {
                    self.ratings.remove(&e.path);
                } else {
                    self.ratings.insert(e.path.clone(), next);
                }
                save_ratings(&self.ratings);
            }
        }
    }

    fn execute_action(&mut self, action: HitAction) {
        match action {
            HitAction::OpenFile => {
                self.close_all_popups();
                self.trigger_open_dialog();
            }
            HitAction::QuitApp => {
                self.quit_requested = true;
            }
            HitAction::ToggleZoomMenu => {
                let next = !self.show_zoom_menu;
                self.close_all_popups();
                if next {
                    self.capture_video_freeze_frame();
                }
                self.show_zoom_menu = next;
            }
            HitAction::SetZoomRel(rel) => {
                if self.video.player.is_some() {
                    if (rel - 1.0).abs() < 0.005 {
                        self.video.reset_zoom_pan();
                    } else {
                        self.video.set_zoom_target(rel);
                    }
                    self.show_zoom_menu = false;
                } else {
                    let fz = self.fit_zoom();
                    if (rel - 1.0).abs() < 0.005 {
                        self.start_smooth_zoom(fz, 0.0, 0.0, true, 160.0);
                    } else {
                        if rel > 1.05 {
                            self.dblclick_rel_zoom = rel.clamp(1.25, 100.0);
                            self.persist_prefs();
                        }
                        let target_z = (fz * rel).clamp(0.01, (fz * 100.0).max(100.0));
                        self.start_smooth_zoom(target_z, 0.0, 0.0, false, 160.0);
                    }
                    self.show_zoom_menu = false;
                }
            }
            HitAction::ToggleToolbarCollapse => {
                self.toolbar_collapsed = !self.toolbar_collapsed;
                self.close_all_popups();
                self.persist_prefs();
            }
            HitAction::ToggleStatusBar => {
                self.show_status_bar = !self.show_status_bar;
                self.persist_prefs();
            }
            HitAction::ToggleColorMgmtCollapse => {
                self.color_mgmt_collapsed = !self.color_mgmt_collapsed;
                self.persist_prefs();
            }
            HitAction::RefreshColorPipeline => {
                // Defer actual OS ICC reload + DXGI HDR swapchain probe to main loop (`RefreshDisplayColorState`),
                // which then invokes `self.on_display_color_refreshed(...)` with the exact live OS state!
                self.pending_gpu_ops.push(GpuUploadOp::RefreshDisplayColorState);
            }
            HitAction::ToggleNavCollapse => {
                self.nav_collapsed = !self.nav_collapsed;
                self.persist_prefs();
            }
            HitAction::ToggleInspSection(sec) => {
                match sec {
                    0 => self.insp_show_scope = !self.insp_show_scope,
                    1 => self.insp_show_fc = !self.insp_show_fc,
                    2 => self.insp_show_cm = !self.insp_show_cm,
                    3 => self.insp_show_params = !self.insp_show_params,
                    _ => self.insp_show_footer = !self.insp_show_footer,
                }
                self.persist_prefs();
            }
            HitAction::ToggleSettingsLangDrop => {
                self.settings_lang_open = !self.settings_lang_open;
            }
            HitAction::ToggleAssocCategory(cat) => {
                use crate::dialogs::{set_category_file_associations, AssocCategory};
                let cur = match cat {
                    AssocCategory::Images => self.assoc_images,
                    AssocCategory::Raw => self.assoc_raw,
                    AssocCategory::Video => self.assoc_video,
                    AssocCategory::Docs3d => self.assoc_docs_3d,
                };
                let target = !cur;
                let cat_lbl = match (cat, self.lang.is_zh()) {
                    (AssocCategory::Images, true) => "常规图片",
                    (AssocCategory::Raw, true) => "相机 RAW",
                    (AssocCategory::Video, true) => "视频媒体",
                    (AssocCategory::Docs3d, true) => "文档/矢量/3D",
                    (AssocCategory::Images, false) => "Images",
                    (AssocCategory::Raw, false) => "Camera RAW",
                    (AssocCategory::Video, false) => "Video",
                    (AssocCategory::Docs3d, false) => "Docs/Vector/3D",
                };
                match set_category_file_associations(cat, target) {
                    Ok((cnt, opened_settings)) => {
                        match cat {
                            AssocCategory::Images => self.assoc_images = target,
                            AssocCategory::Raw => self.assoc_raw = target,
                            AssocCategory::Video => self.assoc_video = target,
                            AssocCategory::Docs3d => self.assoc_docs_3d = target,
                        }
                        self.image_assoc_enabled =
                            self.assoc_images || self.assoc_raw || self.assoc_video || self.assoc_docs_3d;
                        self.persist_prefs();
                        self.show_toast(if self.lang.is_zh() {
                            if target {
                                if opened_settings {
                                    format!("✓ 已关联「{cat_lbl}」({cnt} 种，请在系统设置页点设为默认值)")
                                } else {
                                    format!("✓ 已关联「{cat_lbl}」({cnt} 种格式)")
                                }
                            } else {
                                format!("✓ 已取消「{cat_lbl}」关联并还原系统默认")
                            }
                        } else if target {
                            format!("✓ Associated {cat_lbl} ({cnt} formats)")
                        } else {
                            format!("✓ Restored OS defaults for {cat_lbl}")
                        });
                    }
                    Err(e) => self.show_toast(e),
                }
            }
            HitAction::ToggleShowTopRam => {
                self.show_top_ram = !self.show_top_ram;
                self.persist_prefs();
                self.dirty = true;
            }
            HitAction::ToggleShowTopSlideshow => {
                self.show_top_slideshow = !self.show_top_slideshow;
                self.persist_prefs();
                self.dirty = true;
            }
            HitAction::ToggleImageAssoc => {
                let all_on = self.assoc_images && self.assoc_raw && self.assoc_video && self.assoc_docs_3d;
                let target = !all_on;
                match set_image_file_associations(target) {
                    Ok((cnt, opened_settings)) => {
                        self.image_assoc_enabled = target;
                        self.assoc_images = target;
                        self.assoc_raw = target;
                        self.assoc_video = target;
                        self.assoc_docs_3d = target;
                        self.persist_prefs();
                        self.show_toast(if self.lang.is_zh() {
                            if target {
                                if opened_settings {
                                    format!("✓ 已全局关联 {cnt} 种格式（请在已打开的设置页点「设为默认值」）")
                                } else {
                                    format!("✓ 已全局关联 {cnt} 种格式")
                                }
                            } else {
                                format!("✓ 已取消全部关联并还原 {cnt} 种系统默认")
                            }
                        } else if target {
                            format!("✓ Associated all {cnt} formats")
                        } else {
                            format!("✓ Restored OS defaults for all {cnt} formats")
                        });
                    }
                    Err(e) => {
                        self.show_toast(format!("⚠ {e}"));
                    }
                }
            }
            HitAction::ToggleRawSensor => self.toggle_raw_sensor(),
            HitAction::TogglePanoMenu => {
                let next = !self.show_pano_menu;
                self.close_all_popups();
                if next {
                    self.capture_video_freeze_frame();
                }
                self.show_pano_menu = next;
            }
            HitAction::SetPanoMode(m) => {
                let entering = self.pano_mode == PanoMode::Off && m != PanoMode::Off;
                self.pano_mode = m;
                self.auto_pano_active = false;
                self.show_pano_menu = false;
                if m == PanoMode::Off {
                    self.pano_auto_dir = (0, 0);
                    self.pano_speed_focused = false;
                }
                if entering {
                    self.pano_hud_alpha = 1.0;
                    self.pano_hud_collapsed = false;
                    self.pano_fov_target = self.pano_fov_deg;
                }
                if entering && !self.engine.hardware.low_ram_mode {
                    if let Some(meta) = &self.active_meta {
                        if meta.tex_width < meta.width && meta.width.max(meta.height) <= 8192 {
                            if let Some(sel) = self.selected_entry {
                                let gen = self.gen_counter.fetch_add(1, Ordering::AcqRel) + 1;
                                let want_raw = self.raw_sensor_mode && meta.is_raw_file;
                                self.submit_decode(DecodeRequestMsg::Load {
                                    gen,
                                    path: self.entries[sel].path.clone(),
                                    raw_sensor_mode: want_raw,
                                    wide_gamut_hdr: self.wide_gamut_hdr,
                                    rapid_preview: false,
                                    force_full_res: true,
                                    pdf_page: self.pdf_page,
                                    doc_continuous: self.doc_view_mode == DocViewMode::ContinuousScroll,
                                });
                            }
                        }
                    }
                }
            }
            HitAction::SetPanoCoverage(cov) => {
                self.pano_coverage = cov;
                self.show_pano_menu = false;
                self.persist_prefs();
                if self.pano_mode == PanoMode::Off {
                    self.execute_action(HitAction::SetPanoMode(PanoMode::Sphere));
                }
            }
            HitAction::SetPanoAutoDir(dx, dy) => {
                if self.pano_auto_dir == (dx, dy) {
                    self.pano_auto_dir = (0, 0);
                } else {
                    self.pano_auto_dir = (dx, dy);
                }
            }
            HitAction::FocusPanoSpeedInput => {
                self.pano_speed_focused = true;
            }
            HitAction::NudgePanoSpeed(delta) => {
                self.pano_auto_speed = (self.pano_auto_speed + delta).clamp(0.01, 2.5);
                self.pano_speed_text = format!("{:.2}", self.pano_auto_speed);
            }
            HitAction::ResetPanoView => {
                self.pano_yaw = 0.0;
                self.pano_pitch = 0.0;
                self.pano_fov_deg = 78.0;
                self.pano_fov_target = 78.0;
                self.pano_auto_dir = (0, 0);
            }
            HitAction::TogglePanoHudCollapse => {
                self.pano_hud_collapsed = !self.pano_hud_collapsed;
                self.pano_hud_alpha = 1.0;
            }
            HitAction::RotateCcw => {
                self.rot90 = (self.rot90 + 3) % 4;
                if self.video.player.is_some() {
                    self.video.set_transform((self.rot90 as u16) * 90, self.flip_h, self.flip_v);
                }
                self.sync_nav_thumb();
            }
            HitAction::RotateCw => {
                self.rot90 = (self.rot90 + 1) % 4;
                if self.video.player.is_some() {
                    self.video.set_transform((self.rot90 as u16) * 90, self.flip_h, self.flip_v);
                }
                self.sync_nav_thumb();
            }
            HitAction::FlipH => {
                self.flip_h = !self.flip_h;
                if self.video.player.is_some() {
                    self.video.set_transform((self.rot90 as u16) * 90, self.flip_h, self.flip_v);
                }
                self.sync_nav_thumb();
            }
            HitAction::FlipV => {
                self.flip_v = !self.flip_v;
                if self.video.player.is_some() {
                    self.video.set_transform((self.rot90 as u16) * 90, self.flip_h, self.flip_v);
                }
                self.sync_nav_thumb();
            }
            HitAction::SetCanvasBg(preset) => {
                self.canvas_bg = preset;
                self.persist_prefs();
            }
            HitAction::SetAppearance(ap) => {
                self.appearance = ap;
                let pal = self.palette();
                self.pending_gpu_ops.push(GpuUploadOp::SyncChromeTheme {
                    rgb: pal.bg_chrome_rgb,
                    is_dark: pal.is_dark,
                });
                self.persist_prefs();
            }
            HitAction::ToggleHighContrast => {
                self.high_contrast = !self.high_contrast;
                let pal = self.palette();
                self.pending_gpu_ops.push(GpuUploadOp::SyncChromeTheme {
                    rgb: pal.bg_chrome_rgb,
                    is_dark: pal.is_dark,
                });
                self.persist_prefs();
            }
            HitAction::SetLang(l) => {
                self.lang = l;
                self.show_lang_menu = false;
                self.settings_lang_open = false;
                let (font_family, locale) = self.lang.win_font_and_locale();
                self.pending_gpu_ops.push(GpuUploadOp::SetUiLocale { font_family, locale });
                let title = if let Some(name) = self.selected_entry.and_then(|i| self.entries.get(i)).map(|e| e.name.as_str()) {
                    format!("{} {} — {}", self.lang.app_title(), APP_VERSION, name)
                } else {
                    format!("{} {}", self.lang.app_title(), APP_VERSION)
                };
                self.pending_gpu_ops.push(GpuUploadOp::SetWindowTitle(title));
                self.persist_prefs();
            }
            HitAction::ToggleFilmstrip => {
                self.show_filmstrip = !self.show_filmstrip;
                self.persist_prefs();
            }
            HitAction::ToggleSlideshow => {
                self.slideshow_active = !self.slideshow_active;
                self.slideshow_fade_phase = 0;
                if self.slideshow_active {
                    self.playback_last_step = Instant::now();
                } else {
                    self.canvas_fade_alpha = 1.0;
                }
                self.dirty = true;
            }
            HitAction::FocusSlideshowInput => {
                self.zoom_input_active = false;
                self.slideshow_input_active = true;
                self.slideshow_input_fresh = true;
                self.input_caret_epoch = Instant::now();
                self.input_caret_last_on = true;
                let s = self.slideshow_interval_sec.clamp(0.0, 10.0);
                self.slideshow_input_text = if (s - s.round()).abs() < 0.05 {
                    format!("{}", s.round() as u32)
                } else {
                    format!("{s:.1}")
                };
                self.dirty = true;
            }
            HitAction::ToggleGlobalFade => {
                self.global_fade_enabled = !self.global_fade_enabled;
                if !self.global_fade_enabled {
                    self.canvas_fade_alpha = 1.0;
                    self.slideshow_fade_phase = 0;
                }
                self.persist_prefs();
                self.dirty = true;
            }
            HitAction::ToggleInspector => {
                self.show_inspector = !self.show_inspector;
                self.persist_prefs();
            }
            HitAction::ToggleSingleKeyShortcuts => {
                self.single_key_shortcuts = !self.single_key_shortcuts;
                self.persist_prefs();
            }
            HitAction::ToggleThumb3dAutoRotate => {
                self.thumb_3d_auto_rotate = !self.thumb_3d_auto_rotate;
                if !self.thumb_3d_auto_rotate {
                    // Reset displayed 3D filmstrip cards cleanly back to default angle (frame 0)
                    for (&entry_idx, (tw, th, frames)) in &self.thumb_3d_spin {
                        if let Some(first) = frames.first() {
                            self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                                id: THUMB_ID_STRIP_BASE + entry_idx as u64,
                                w: *tw,
                                h: *th,
                                rgba: first.clone(),
                            });
                        }
                    }
                }
                self.persist_prefs();
            }
            HitAction::SetUiScale(s) => {
                self.ui_scale = s.clamp(1.0, 2.0);
                self.pending_gpu_ops.push(GpuUploadOp::SetUiScale(self.ui_scale));
                self.persist_prefs();
            }
            HitAction::ToggleAppMenu => {
                let next = !self.show_app_menu;
                self.close_all_popups();
                self.show_app_menu = next;
            }
            HitAction::OpenImageInfo => {
                self.close_all_popups();
                self.show_image_info = true;
                self.image_info_scroll_y = 0.0;
                self.show_shortcuts = false;
                self.show_about = false;
                self.show_oss_notices = false;
            }
            HitAction::OpenAssocGuide => {
                self.show_assoc_guide = true;
                self.show_shortcuts = false;
                self.show_image_info = false;
                self.show_about = false;
                self.show_oss_notices = false;
            }
            HitAction::OpenShortcuts => {
                self.close_all_popups();
                self.show_shortcuts = true;
                self.show_image_info = false;
                self.show_about = false;
                self.show_oss_notices = false;
            }
            HitAction::OpenAbout => {
                self.close_all_popups();
                self.show_about = true;
                self.about_desc_scroll_y = 0.0;
                self.show_oss_notices = false;
                self.show_image_info = false;
                self.show_shortcuts = false;
            }
            HitAction::OpenOssNotices => {
                self.close_all_popups();
                self.show_about = false;
                self.show_image_info = false;
                self.show_shortcuts = false;
                self.show_oss_notices = true;
                self.oss_scroll_y = 0.0;
            }
            HitAction::SetScopeChannel(ch, wf) => {
                if wf {
                    // Pure independent Waveform <-> Histogram toggle!
                    self.scope_waveform = !self.scope_waveform;
                } else {
                    // Switching RGB / R / G / B / Luma NEVER exits Waveform mode!
                    self.scope_channel = ch;
                }
                if self.scope_waveform && !self.scope.waveform_ready {
                    if let Some((w, h, rgba)) = &self.last_scope_rgba {
                        self.scope.ensure_waveform(rgba, *w, *h);
                    }
                }
                let (sw, sh, srgba) = self.scope.render_rgba8(self.scope_channel, self.scope_waveform);
                self.pending_gpu_ops.push(GpuUploadOp::UploadThumb {
                    id: THUMB_ID_SCOPE,
                    w: sw,
                    h: sh,
                    rgba: srgba,
                });
                self.persist_prefs();
            }
            HitAction::ToggleClipShadow => {
                self.clip_shadow_pinned = !self.clip_shadow_pinned;
                self.sync_nav_thumb();
                self.persist_prefs();
            }
            HitAction::NoOp => {}
            HitAction::ToggleClipHighlight => {
                self.clip_highlight_pinned = !self.clip_highlight_pinned;
                self.sync_nav_thumb();
                self.persist_prefs();
            }
            HitAction::Context(act) => {
                self.context_menu = None;
                match act {
                    ContextAction::RevealInFolder(p) => reveal_path_in_os(&p),
                    ContextAction::CopyFilePath(p) => {
                        if copy_text_to_clipboard(&p.display().to_string()) {
                            self.show_toast(if self.lang.is_zh() { "✓ 文件路径已复制" } else { "✓ File path copied" });
                        }
                    }
                    ContextAction::ZoomFit => {
                        if self.video.player.is_some() {
                            self.video.reset_zoom_pan();
                        } else {
                            let fz = self.fit_zoom();
                            self.start_smooth_zoom(fz, 0.0, 0.0, true, 160.0);
                        }
                    }
                    ContextAction::Zoom100 => {
                        if self.video.player.is_some() {
                            self.video.reset_zoom_pan();
                        } else {
                            self.start_smooth_zoom(1.0, 0.0, 0.0, false, 160.0);
                        }
                    }
                    ContextAction::RotateCw => {
                        self.rot90 = (self.rot90 + 1) % 4;
                        if self.video.player.is_some() {
                            self.video.set_transform((self.rot90 as u16) * 90, self.flip_h, self.flip_v);
                        }
                        self.sync_nav_thumb();
                    }
                    ContextAction::OpenImageInfo => self.execute_action(HitAction::OpenImageInfo),
                    ContextAction::RemoveEntry(idx) => self.remove_entry(idx),
                    ContextAction::RemoveCurrent => {
                        if let Some(sel) = self.selected_entry {
                            self.remove_entry(sel);
                        } else {
                            self.close_current_file();
                        }
                    }
                    ContextAction::ClearAll => self.clear_all_entries(),
                }
            }
            HitAction::Model3d(act) => {
                let prev_col = self.model3d.current_color();
                self.model3d.apply_action(act);
                let next_col = self.model3d.current_color();
                if next_col != prev_col {
                    if let Some(p) = self.model3d.path.clone() {
                        if let Ok(mut g) = self.thumb_3d_colors.lock() {
                            if let Some(c) = next_col {
                                g.insert(p.clone(), c);
                            } else {
                                g.remove(&p);
                            }
                        }
                        if let Some(idx) = self.selected_entry {
                            self.inflight_thumbs.remove(&idx);
                            let (lock, cv) = &*self.thumb_queue;
                            if let Ok(mut q) = lock.lock() {
                                self.inflight_thumbs.insert(idx);
                                q.push_front((idx, p));
                            }
                            cv.notify_all();
                        }
                    }
                }
            }
            HitAction::Video(act) => {
                if matches!(act, VideoAction::ToggleHdr | VideoAction::ToggleHwDec) {
                    self.capture_video_freeze_frame();
                }
                match act {
                    VideoAction::ReturnToFilmstrip => {
                        self.video_show_filmstrip = !self.video_show_filmstrip;
                    }
                    VideoAction::ExportFrame => {
                        if self.video_export_rx.is_some() {
                            self.show_toast(if self.lang.is_zh() {
                                "正在导出上一帧 PNG，请稍候..."
                            } else {
                                "Frame PNG export already in progress..."
                            });
                            return;
                        }
                        if let Some(mpv) = &self.video.player {
                            let stem = self
                                .video
                                .path
                                .as_ref()
                                .and_then(|p| p.file_stem())
                                .and_then(|s| s.to_str())
                                .unwrap_or("frame")
                                .to_string();
                            let default_name = format!("{stem}_frame.png");
                            let vpath_opt = self.video.path.clone();
                            let cur_t = self.video.time_sec as f64;
                            let (vw, vh) = self.video.video_dims;
                            let rot_deg = self.video.rot_deg;
                            let flip_h = self.video.flip_h;
                            let flip_v = self.video.flip_v;
                            let is_embedded = mpv.is_embedded_gpu();
                            let sw_snapshot = if !is_embedded {
                                mpv.snapshot_rgba().map(|rgba| (mpv.width, mpv.height, rgba))
                            } else {
                                None
                            };

                            let (tx, rx) = std::sync::mpsc::channel::<VideoExportMsg>();
                            self.video_export_rx = Some(rx);

                            // Run BOTH the OS save dialog and isolated headless PNG export on a dedicated
                            // background thread so the Win32 UI loop NEVER deadlocks with embedded libmpv
                            // or freezes ("未响应") while decoding/compressing 4K/8K frames!
                            std::thread::Builder::new()
                                .name("jojiu-frame-export".into())
                                .spawn(move || {
                                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                                        let Some(mut save_path) = rfd::FileDialog::new()
                                            .set_file_name(&default_name)
                                            .add_filter("PNG Image (*.png)", &["png"])
                                            .save_file()
                                        else {
                                            let _ = tx.send(VideoExportMsg::Cancelled);
                                            return;
                                        };
                                        // Always default to `.png` if user omitted or stripped the extension
                                        if save_path
                                            .extension()
                                            .and_then(|e| e.to_str())
                                            .map(|e| !e.eq_ignore_ascii_case("png"))
                                            .unwrap_or(true)
                                        {
                                            save_path.set_extension("png");
                                        }
                                        let _ = tx.send(VideoExportMsg::Started);

                                        if let Some((w, h, rgba)) = sw_snapshot {
                                            match jojiu_codec::save_rgba8_png(&save_path, &rgba, w, h) {
                                                Ok(()) => {
                                                    let _ = tx.send(VideoExportMsg::Finished(Ok((save_path, w, h))));
                                                }
                                                Err(e) => {
                                                    let _ = tx.send(VideoExportMsg::Finished(Err(e.to_string())));
                                                }
                                            }
                                        } else if let Some(vpath) = vpath_opt {
                                            match jojiu_codec::mpv_dec::MpvPlayer::export_frame_reliable_ex(
                                                &vpath,
                                                cur_t,
                                                vw,
                                                vh,
                                                rot_deg,
                                                flip_h,
                                                flip_v,
                                                &save_path,
                                            ) {
                                                Ok((ow, oh)) => {
                                                    let _ = tx.send(VideoExportMsg::Finished(Ok((save_path, ow, oh))));
                                                }
                                                Err(e) => {
                                                    let _ = tx.send(VideoExportMsg::Finished(Err(e.to_string())));
                                                }
                                            }
                                        } else {
                                            let _ = tx.send(VideoExportMsg::Finished(Err("未找到视频源路径".into())));
                                        }
                                    }));
                                    if res.is_err() {
                                        // Panic safely contained — never crash the host viewer!
                                    }
                                })
                                .ok();
                        }
                    }
                    other => self.video.apply_action(other),
                }
            }
            HitAction::Markdown(act) => {
                if let Some(effect) = self.markdown.apply_action(act) {
                    match effect {
                        MarkdownExternalEffect::OpenUrl(url) => open_url_in_browser(&url),
                        MarkdownExternalEffect::OpenLocalFile(path) => self.open_path(path),
                    }
                }
            }
            HitAction::PdfNav(act) => {
                match act {
                    PdfNavAction::PrevPage if self.pdf_page > 0 => {
                        let target = self.pdf_page - 1;
                        if self.doc_view_mode == DocViewMode::ContinuousScroll {
                            self.jump_virtual_doc_to_page(target);
                        } else if let Some(sel) = self.selected_entry {
                            self.select_entry_ex(sel, false, target);
                        }
                    }
                    PdfNavAction::NextPage if self.pdf_page + 1 < self.pdf_total_pages => {
                        let target = self.pdf_page + 1;
                        if self.doc_view_mode == DocViewMode::ContinuousScroll {
                            self.jump_virtual_doc_to_page(target);
                        } else if let Some(sel) = self.selected_entry {
                            self.select_entry_ex(sel, false, target);
                        }
                    }
                    PdfNavAction::ToggleViewMenu => {
                        let next = !self.show_doc_view_menu;
                        self.close_all_popups();
                        self.show_doc_view_menu = next;
                    }
                    PdfNavAction::SetViewMode(mode) => {
                        self.apply_doc_view_mode(mode);
                    }
                    _ => {}
                }
            }
            HitAction::ToggleFalseColorBadge => {
                self.false_color = if self.false_color == FalseColorMode::Off {
                    FalseColorMode::IreLuma
                } else {
                    FalseColorMode::Off
                };
                let fc_u32 = match self.false_color {
                    FalseColorMode::Off | FalseColorMode::ClippingOnly => 0,
                    FalseColorMode::IreLuma => 1,
                    FalseColorMode::MaxChannel => 2,
                    FalseColorMode::RgbAverage => 3,
                    FalseColorMode::Zebra95 => 4,
                };
                self.video.set_false_color_mode(fc_u32);
                self.sync_nav_thumb();
            }
            HitAction::ToggleFalseColorMenu => {
                let next = !self.show_fc_menu;
                self.close_all_popups();
                self.show_fc_menu = next;
            }
            HitAction::SetFalseColor(m) => {
                self.false_color = m;
                self.show_fc_menu = false;
                let fc_u32 = match m {
                    FalseColorMode::Off | FalseColorMode::ClippingOnly => 0,
                    FalseColorMode::IreLuma => 1,
                    FalseColorMode::MaxChannel => 2,
                    FalseColorMode::RgbAverage => 3,
                    FalseColorMode::Zebra95 => 4,
                };
                self.video.set_false_color_mode(fc_u32);
                self.sync_nav_thumb();
                self.persist_prefs();
            }
            HitAction::ClearCache => {
                // Free background caches & off-screen resources WITHOUT evicting the currently
                // visible filmstrip thumbnails or active image tiles, and suppress immediate neighbor
                // re-prefetch until the user switches files (preventing an immediate reload RAM spike!).
                self.prefetch_suppressed_after_trim = true;
                self.engine.trim_memory();
                self.clear_slide_cache();
                if !self.is_doc_virtual_scroll() {
                    self.pending_gpu_ops.push(GpuUploadOp::ClearDocPages);
                }
                // Keep EXACTLY the visible filmstrip range (`first..vis_end`) matching `enqueue_visible_thumbs`
                // so zero visible cards blink and zero off-screen lookahead cards re-decode from disk!
                let mut keep_set: HashSet<usize> = HashSet::new();
                if let Some(cur) = self.selected_entry {
                    keep_set.insert(cur);
                }
                if self.is_filmstrip_visible() && !self.filtered_indices.is_empty() {
                    let (_, _, card_step) = self.filmstrip_card_metrics();
                    let first = (self.filmstrip_scroll_x / card_step).floor().max(0.0) as usize;
                    let visible_count = ((self.win_w / card_step).ceil() as usize + 2).min(28);
                    let vis_end = (first + visible_count).min(self.filtered_indices.len());
                    for &eidx in &self.filtered_indices[first..vis_end] {
                        keep_set.insert(eidx);
                    }
                }
                if let Ok(mut q) = self.thumb_queue.0.lock() {
                    q.retain(|(idx, _)| keep_set.contains(idx));
                }
                if let Ok(mut vq) = self.video_thumb_queue.0.lock() {
                    vq.retain(|(idx, _)| keep_set.contains(idx));
                }
                self.inflight_thumbs.retain(|idx| keep_set.contains(idx));
                let mut retained = VecDeque::new();
                for idx in self.loaded_thumbs.drain(..) {
                    if keep_set.contains(&idx) {
                        retained.push_back(idx);
                    } else {
                        self.loaded_thumb_set.remove(&idx);
                        self.thumb_dims.remove(&idx);
                        self.pending_gpu_ops
                            .push(GpuUploadOp::EvictThumb(THUMB_ID_STRIP_BASE + idx as u64));
                    }
                }
                self.loaded_thumbs = retained;
                self.thumb_rgba_cache.retain(|idx, _| keep_set.contains(idx));
                self.thumb_3d_spin.retain(|idx, _| keep_set.contains(idx));
                jojiu_codec::tiff_stream::clear_giant_tiff_cache();
                // Trim OS working set AFTER GPU ops (`ClearPrefetch`/`EvictThumb`/`ClearDocPages`) execute!
                self.pending_gpu_ops.push(GpuUploadOp::TrimWorkingSet);
                self.show_toast(if self.lang.is_zh() { "✓ 缓存与工作集内存已清理" } else { "✓ Cache & memory trimmed" });
            }
            HitAction::SetFilter(cat) => {
                self.filter_cat = cat;
                self.filmstrip_scroll_x = 0.0;
                self.rebuild_filtered_indices();
            }
            HitAction::ToggleDroppedOnly => {
                self.dropped_only = !self.dropped_only;
                self.filmstrip_scroll_x = 0.0;
                self.rebuild_filtered_indices();
                self.persist_prefs();
            }
            HitAction::ToggleIncludeSubfolders => {
                self.include_subfolders = !self.include_subfolders;
                self.persist_prefs();
                let cur_path = self
                    .selected_entry
                    .and_then(|i| self.entries.get(i))
                    .map(|e| e.path.clone());
                let root = self
                    .current_root_dir
                    .clone()
                    .or_else(|| cur_path.as_deref().and_then(|p| p.parent()).map(|p| p.to_path_buf()));
                if let Some(root_dir) = root {
                    self.current_root_dir = Some(root_dir.clone());
                    let list = collect_supported_files(&root_dir, self.include_subfolders, 20_000);
                    for idx in self.loaded_thumbs.drain(..) {
                        self.pending_gpu_ops
                            .push(GpuUploadOp::EvictThumb(THUMB_ID_STRIP_BASE + idx as u64));
                    }
                    self.loaded_thumb_set.clear();
                    self.thumb_dims.clear();
                    self.thumb_rgba_cache.clear();
                    self.thumb_3d_spin.clear();
                    self.inflight_thumbs.clear();
                    self.entries = list
                        .into_iter()
                        .map(|p| {
                            let mut e = MediaEntry::from_path(p);
                            e.rating = self.ratings.get(&e.path).copied().unwrap_or(0);
                            e
                        })
                        .collect();
                    let count = self.entries.len();
                    self.filmstrip_scroll_x = 0.0;
                    self.rebuild_filtered_indices();
                    if let Some(cp) = cur_path {
                        if let Some(pos) = self.entries.iter().position(|e| e.path == cp) {
                            self.selected_entry = Some(pos);
                            self.selected_entries.clear();
                            self.selected_entries.insert(pos);
                        }
                    } else if !self.entries.is_empty() {
                        self.select_entry(0);
                    }
                    self.show_toast(if self.lang.is_zh() {
                        if self.include_subfolders {
                            format!("已包含全部子目录：共 {count} 个文件")
                        } else {
                            format!("仅当前目录：共 {count} 个文件")
                        }
                    } else if self.include_subfolders {
                        format!("Subfolders Included: {count} files")
                    } else {
                        format!("Current Folder Only: {count} files")
                    });
                }
            }
            HitAction::UndoRemove => self.undo_remove(),
            HitAction::SelectEntry(idx) => self.select_entry(idx),
            HitAction::SetRating(stars) => self.apply_rating(stars),
            HitAction::StepPrev => self.step_file(-1),
            HitAction::StepNext => self.step_file(1),
            HitAction::Modal(m) => match m {
                ModalAction::Close => {
                    self.show_about = false;
                    self.show_oss_notices = false;
                }
                ModalAction::OpenOssNotices => {
                    self.show_about = false;
                    self.show_oss_notices = true;
                    self.oss_scroll_y = 0.0;
                }
                ModalAction::OpenUrl(url) => open_url_in_browser(url),
                ModalAction::CopyOssText => {
                    let txt = build_oss_plain_text(self.lang.is_zh());
                    if copy_text_to_clipboard(&txt) {
                        self.show_toast(if self.lang.is_zh() {
                            "✓ 开源软件声明已复制到剪贴板"
                        } else {
                            "✓ Open-source notices copied"
                        });
                    }
                }
            },
            HitAction::Dialog(d) => match d {
                DialogAction::Close => {
                    self.show_image_info = false;
                    self.show_shortcuts = false;
                    self.show_assoc_guide = false;
                }
                DialogAction::CopyImageInfo => {
                    let txt = format_image_info_plain_text(
                        self.active_meta.as_ref(),
                        self.raw_sensor_mode,
                        self.lang,
                    );
                    if copy_text_to_clipboard(&txt) {
                        self.show_toast(format!("✓ {}", self.lang.t("btn_copy")));
                    }
                }
                DialogAction::SaveImageInfo => {
                    let txt = format_image_info_plain_text(
                        self.active_meta.as_ref(),
                        self.raw_sensor_mode,
                        self.lang,
                    );
                    let default_name = self
                        .active_meta
                        .as_ref()
                        .and_then(|m| m.path.file_stem())
                        .and_then(|s| s.to_str())
                        .map(|s| format!("{s}_info.txt"))
                        .unwrap_or_else(|| "image_info.txt".into());
                    if let Some(save_path) = rfd::FileDialog::new()
                        .set_file_name(&default_name)
                        .add_filter("Text", &["txt"])
                        .save_file()
                    {
                        if std::fs::write(&save_path, txt).is_ok() {
                            self.show_toast(if self.lang.is_zh() {
                                "✓ 已保存完整图像信息 (.txt)"
                            } else {
                                "✓ Saved image info (.txt)"
                            });
                        }
                    }
                }
            },
        }
    }

    /// Emit the complete platform-agnostic 2D vector + native-text UI command stream.
    pub fn build_ui_draw_cmds(&mut self, tel: &RenderTelemetry) -> Vec<UiDrawCmd> {
        self.hit_regions.clear();
        self.scroll_tracks.clear();
        self.strip_card_rects.clear();
        self.nav_box_rect = None;
        self.nav_img_rect = None;
        self.strip_resize_grip = None;
        self.insp_resize_grip = None;
        self.strip_scroll_track = None;
        self.clip_shadow_rect = None;
        self.clip_highlight_rect = None;
        self.zoom_pill_rect = None;
        self.slideshow_input_rect = None;
        self.settings_drag_rect = None;
        self.video.seek_track = None;
        self.video.vol_track = None;

        let mut cmds = Vec::with_capacity(320);
        let pal = self.palette();
        let zh = self.lang.is_zh();

        // 0. Global Canvas Fade-In / Fade-Out Veil (covers all media & slideshow transitions cleanly!)
        if self.global_fade_enabled && self.canvas_fade_alpha < 0.995 {
            let veil_a = (1.0 - self.canvas_fade_alpha).clamp(0.0, 1.0);
            cmds.push(UiDrawCmd::FillRect {
                rect: self.canvas_rect(),
                color: ColorF::rgba(pal.bg_canvas[0], pal.bg_canvas[1], pal.bg_canvas[2], veil_a),
                radius: 0.0,
            });
        }

        // 1. Empty welcome prompt if no image loaded yet (clean minimal card — zero redundant RAM/bit-depth line!)
        if self.active_meta.is_none() && self.loading_label.is_none() {
            let c = self.canvas_rect();
            let card = RectF::new(c.x + c.w * 0.5 - 216.0, c.y + c.h * 0.5 - 50.0, 432.0, 100.0);
            cmds.push(UiDrawCmd::FillRect { rect: card, color: pal.bg_panel, radius: 12.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: card, color: pal.border_strong, radius: 12.0, stroke_width: 1.0 });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(card.x + space::OUTER, card.y + 18.0, card.w - space::OUTER * 2.0, 26.0),
                text: self.lang.t("empty_hint").into(),
                font_size: 13.0,
                color: pal.text_primary,
                bold: true,
                align: TextAlign::Center,
            });
            let open_btn = RectF::new(card.x + card.w * 0.5 - 74.0, card.y + 54.0, 148.0, 30.0);
            cmds.push(UiDrawCmd::FillRect { rect: open_btn, color: pal.accent, radius: 6.0 });
            cmds.push(UiDrawCmd::Text {
                rect: open_btn,
                text: format!("{} (Ctrl+O)", self.lang.open_file()),
                font_size: 12.0,
                color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
                bold: true,
                align: TextAlign::Center,
            });
            self.hit_regions.push((open_btn, HitAction::OpenFile));
        }

        // 1b. Native Interactive Markdown Reader Canvas (renders below floating popups/menus so modals stay on top!)
        if self.markdown.active {
            let c = self.canvas_rect();
            let (md_hits, md_sb) =
                self.markdown.emit_canvas(&mut cmds, c, &pal, zh, self.mouse_x, self.mouse_y);
            for (r, act) in md_hits {
                self.hit_regions.push((r, HitAction::Markdown(act)));
            }
            if let Some(sb) = md_sb {
                self.scroll_tracks.push(sb);
            }
        }

        // 2. Top-left smooth Navigator Minimap (with top-left collapse/expand micro-triangle & fade-in/out!)
        if self.active_meta.is_some()
            && self.pano_mode == PanoMode::Off
            && !self.is_doc_virtual_scroll()
            && self.model3d.scene.is_none()
            && !self.markdown.active
        {
            let rel_z = self.rel_zoom();
            if !self.zoom_fit && rel_z > 1.02 {
                let c = self.canvas_rect();
                if self.nav_collapsed && self.nav_alpha <= 0.12 {
                    if self.nav_tab_alpha > 0.02 {
                        let ta = self.nav_tab_alpha.clamp(0.0, 1.0);
                        let sta = |col: ColorF| ColorF::rgba(col.r, col.g, col.b, col.a * ta);
                        let tab_w = 24.0_f32;
                        let tab_h = 14.0_f32;
                        let tab_r = RectF::new(c.x + 2.0, c.y + 2.0, tab_w, tab_h);
                        let hov = tab_r.contains(self.mouse_x, self.mouse_y);
                        cmds.push(UiDrawCmd::FillRect {
                            rect: tab_r,
                            color: sta(if hov { pal.accent } else { ColorF::from_u8(24, 28, 36, 215) }),
                            radius: 4.0,
                        });
                        cmds.push(UiDrawCmd::StrokeRect {
                            rect: tab_r,
                            color: sta(if hov { ColorF::rgba(1.0, 1.0, 1.0, 0.85) } else { pal.border_strong }),
                            radius: 4.0,
                            stroke_width: 0.9,
                        });
                        let col = sta(ColorF::rgba(1.0, 1.0, 1.0, 0.95));
                        crate::material_icons::emit_icon(&mut cmds, tab_r, 12.0, col, crate::material_icons::EXPAND_MORE);
                        self.hit_regions.push((tab_r, HitAction::ToggleNavCollapse));
                    }
                } else if self.nav_alpha > 0.02 {
                    let a = self.nav_alpha.clamp(0.0, 1.0);
                    let sa = |col: ColorF| ColorF::rgba(col.r, col.g, col.b, col.a * a);
                    let nav_w = 192.0;
                    let nav_h = 148.0;
                    let nav = RectF::new(c.x + 12.0, c.y + 12.0, nav_w, nav_h);
                    cmds.push(UiDrawCmd::FillRect { rect: nav, color: sa(pal.bg_panel), radius: 8.0 });
                    cmds.push(UiDrawCmd::StrokeRect { rect: nav, color: sa(pal.border_strong), radius: 8.0, stroke_width: 1.0 });

                    let tog_r = RectF::new(nav.x + 6.0, nav.y + 5.0, 16.0, 15.0);
                    let thov = tog_r.contains(self.mouse_x, self.mouse_y);
                    cmds.push(UiDrawCmd::FillRect {
                        rect: tog_r,
                        color: sa(if thov { pal.accent } else { pal.bg_capsule }),
                        radius: 4.0,
                    });
                    let tcol = sa(if thov { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary });
                    crate::material_icons::emit_icon(&mut cmds, tog_r, 13.0, tcol, crate::material_icons::EXPAND_LESS);
                    if !self.nav_collapsed {
                        self.hit_regions.push((tog_r, HitAction::ToggleNavCollapse));
                    }

                    cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(tog_r.right() + 4.0, nav.y + 4.0, 82.0, 18.0),
                        text: self.lang.t("nav_title").into(),
                        font_size: 11.0,
                        color: sa(pal.text_secondary),
                        bold: false,
                        align: TextAlign::Left,
                    });
                    cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(nav.right() - 74.0, nav.y + 4.0, 64.0, 18.0),
                        text: format!("{}%", (rel_z * 100.0).round() as u32),
                        font_size: 11.0,
                        color: sa(pal.badge_blue),
                        bold: true,
                        align: TextAlign::Right,
                    });

                    let inner = RectF::new(nav.x + 8.0, nav.y + 24.0, nav.w - 16.0, nav.h - 32.0);
                    let (iw, ih) = self.effective_image_dims();
                    let s = (inner.w / iw).min(inner.h / ih);
                    let tw = iw * s;
                    let th = ih * s;
                    let img_box = RectF::new(
                        inner.x + (inner.w - tw) * 0.5,
                        inner.y + (inner.h - th) * 0.5,
                        tw,
                        th,
                    );
                    if a > 0.35 {
                        cmds.push(UiDrawCmd::ThumbBitmap { rect: img_box, thumb_id: THUMB_ID_NAV, radius: 3.0 });
                    }

                    let dst = self.image_dest_rect();
                    let u0 = ((c.x - dst.x) / dst.w).clamp(0.0, 1.0);
                    let v0 = ((c.y - dst.y) / dst.h).clamp(0.0, 1.0);
                    let u1 = ((c.right() - dst.x) / dst.w).clamp(0.0, 1.0);
                    let v1 = ((c.bottom() - dst.y) / dst.h).clamp(0.0, 1.0);
                    let vp_box = RectF::new(
                        img_box.x + u0 * img_box.w,
                        img_box.y + v0 * img_box.h,
                        ((u1 - u0) * img_box.w).max(8.0),
                        ((v1 - v0) * img_box.h).max(8.0),
                    );
                    cmds.push(UiDrawCmd::FillRect { rect: vp_box, color: sa(pal.accent_soft), radius: 2.0 });
                    cmds.push(UiDrawCmd::StrokeRect { rect: vp_box, color: sa(pal.accent), radius: 2.0, stroke_width: 1.5 });
                    if !self.nav_collapsed {
                        self.nav_img_rect = Some(img_box);
                        self.nav_box_rect = Some(vp_box);
                    }
                }
            }
        }

        // 3. Full-bleed Panorama Floating HUD (full fade-out when collapsed + 4 lenses + 4 angles + Auto-Rotate!)
        if self.pano_mode != PanoMode::Off {
            let c = self.canvas_rect();
            let a = self.pano_hud_alpha.clamp(0.0, 1.0);
            let scale_a = |col: ColorF, alpha: f32| ColorF::rgba(col.r, col.g, col.b, col.a * alpha);

            if self.pano_hud_collapsed {
                // Completely disappears when mouse leaves bottom zone (alpha == 0.0 -> zero occlusion!), reappears smoothly on hover!
                if a > 0.02 {
                    let pill_w = 138.0;
                    let pill_h = 28.0;
                    let pill = RectF::new(c.x + (c.w - pill_w) * 0.5, c.bottom() - pill_h - 14.0, pill_w, pill_h);
                    cmds.push(UiDrawCmd::FillRect {
                        rect: pill,
                        color: scale_a(ColorF::from_u8(24, 26, 32, 228), a),
                        radius: 14.0,
                    });
                    cmds.push(UiDrawCmd::StrokeRect {
                        rect: pill,
                        color: scale_a(pal.border_strong, a),
                        radius: 14.0,
                        stroke_width: 1.0,
                    });
                    cmds.push(UiDrawCmd::Text {
                        rect: pill,
                        text: if zh { "▲ 展开全景面板" } else { "▲ Show Pano HUD" }.into(),
                        font_size: 11.0,
                        color: scale_a(pal.text_primary, a),
                        bold: false,
                        align: TextAlign::Center,
                    });
                    self.hit_regions.push((pill, HitAction::TogglePanoHudCollapse));
                }
            } else if a > 0.02 {
                let modes = [PanoMode::Sphere, PanoMode::LittlePlanet, PanoMode::CrystalBall, PanoMode::Fisheye];
                let covs = [PanoCoverage::Deg180, PanoCoverage::Deg270, PanoCoverage::Deg360, PanoCoverage::Deg720];
                let hud_w = 516.0_f32.min(c.w - 24.0);
                let hud_h = 104.0;
                let hud = RectF::new(c.x + (c.w - hud_w) * 0.5, c.bottom() - hud_h - 16.0, hud_w, hud_h);
                cmds.push(UiDrawCmd::FillRect {
                    rect: hud,
                    color: scale_a(ColorF::from_u8(22, 24, 30, 236), a),
                    radius: 12.0,
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: hud,
                    color: scale_a(pal.border_strong, a),
                    radius: 12.0,
                    stroke_width: 1.0,
                });

                // Row 1: 4 Projection Lenses + Hide/Collapse button
                let mut bx = hud.x + 8.0;
                let row1_y = hud.y + 7.0;
                let lens_w = ((hud.w - 86.0 - 24.0) / 4.0).max(70.0);
                for m in modes {
                    let r = RectF::new(bx, row1_y, lens_w, 26.0);
                    let active = self.pano_mode == m;
                    let hov = r.contains(self.mouse_x, self.mouse_y);
                    cmds.push(UiDrawCmd::FillRect {
                        rect: r,
                        color: scale_a(if active { pal.accent } else if hov { pal.bg_card_hover } else { pal.bg_card }, a),
                        radius: 6.0,
                    });
                    cmds.push(UiDrawCmd::Text {
                        rect: r,
                        text: m.label(self.lang).into(),
                        font_size: 11.5,
                        color: scale_a(if active { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }, a),
                        bold: active,
                        align: TextAlign::Center,
                    });
                    self.hit_regions.push((r, HitAction::SetPanoMode(m)));
                    bx += lens_w + 5.0;
                }
                let hide_r = RectF::new(hud.right() - 74.0, row1_y, 66.0, 26.0);
                cmds.push(UiDrawCmd::FillRect {
                    rect: hide_r,
                    color: scale_a(if hide_r.contains(self.mouse_x, self.mouse_y) { pal.bg_card_hover } else { pal.bg_capsule }, a),
                    radius: 6.0,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: hide_r,
                    text: format!("▾ {}", self.lang.t("pano_collapse")),
                    font_size: 11.0,
                    color: scale_a(pal.text_secondary, a),
                    bold: false,
                    align: TextAlign::Center,
                });
                self.hit_regions.push((hide_r, HitAction::TogglePanoHudCollapse));

                // Row 2: 4 Angle Coverages + FOV + Reset + Exit
                let row2_y = hud.y + 39.0;
                let mut ax = hud.x + 8.0;
                for cov in covs {
                    let r = RectF::new(ax, row2_y, 56.0, 26.0);
                    let active = self.pano_coverage == cov;
                    let hov = r.contains(self.mouse_x, self.mouse_y);
                    cmds.push(UiDrawCmd::FillRect {
                        rect: r,
                        color: scale_a(if active { ColorF::from_u8(36, 134, 198, 255) } else if hov { pal.bg_card_hover } else { pal.bg_card }, a),
                        radius: 6.0,
                    });
                    cmds.push(UiDrawCmd::Text {
                        rect: r,
                        text: cov.short_label().into(),
                        font_size: 11.5,
                        color: scale_a(if active { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }, a),
                        bold: active,
                        align: TextAlign::Center,
                    });
                    self.hit_regions.push((r, HitAction::SetPanoCoverage(cov)));
                    ax += 61.0;
                }
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(ax + 4.0, row2_y, 78.0, 26.0),
                    text: format!("FOV {:.0}°", self.pano_fov_deg),
                    font_size: 11.0,
                    color: scale_a(pal.text_muted, a),
                    bold: false,
                    align: TextAlign::Center,
                });
                let exit_r = RectF::new(hud.right() - 82.0, row2_y, 74.0, 26.0);
                let reset_r = RectF::new(exit_r.x - 66.0, row2_y, 60.0, 26.0);
                cmds.push(UiDrawCmd::FillRect {
                    rect: reset_r,
                    color: scale_a(if reset_r.contains(self.mouse_x, self.mouse_y) { pal.bg_card_hover } else { pal.bg_capsule }, a),
                    radius: 6.0,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: reset_r,
                    text: self.lang.t("m3d_reset").into(),
                    font_size: 11.0,
                    color: scale_a(pal.text_primary, a),
                    bold: false,
                    align: TextAlign::Center,
                });
                self.hit_regions.push((reset_r, HitAction::ResetPanoView));

                cmds.push(UiDrawCmd::FillRect {
                    rect: exit_r,
                    color: scale_a(ColorF::from_u8(186, 48, 52, 238), a),
                    radius: 6.0,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: exit_r,
                    text: self.lang.t("pano_exit").into(),
                    font_size: 11.5,
                    color: scale_a(ColorF::rgba(1.0, 1.0, 1.0, 1.0), a),
                    bold: true,
                    align: TextAlign::Center,
                });
                self.hit_regions.push((exit_r, HitAction::SetPanoMode(PanoMode::Off)));

                // Row 3: Auto-Rotate Controls (Left / Right / Up / Down + Editable Ultra-Slow Speed Input!)
                let row3_y = hud.y + 71.0;
                let mut rx_auto = hud.x + 8.0;
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(rx_auto, row3_y, 62.0, 25.0),
                    text: self.lang.t("k_3d_spin").into(),
                    font_size: 11.0,
                    color: scale_a(pal.text_muted, a),
                    bold: false,
                    align: TextAlign::Left,
                });
                rx_auto += 64.0;
                for (lbl, dx, dy) in [("←", -1i8, 0i8), ("→", 1i8, 0i8), ("↑", 0i8, 1i8), ("↓", 0i8, -1i8)] {
                    let r = RectF::new(rx_auto, row3_y, 46.0, 25.0);
                    let active = self.pano_auto_dir == (dx, dy);
                    let hov = r.contains(self.mouse_x, self.mouse_y);
                    cmds.push(UiDrawCmd::FillRect {
                        rect: r,
                        color: scale_a(if active { pal.accent } else if hov { pal.bg_card_hover } else { pal.bg_card }, a),
                        radius: 6.0,
                    });
                    cmds.push(UiDrawCmd::Text {
                        rect: r,
                        text: lbl.into(),
                        font_size: 12.0,
                        color: scale_a(if active { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }, a),
                        bold: active,
                        align: TextAlign::Center,
                    });
                    self.hit_regions.push((r, HitAction::SetPanoAutoDir(dx, dy)));
                    rx_auto += 50.0;
                }

                // Editable Speed Input Box (default silky-slow 0.08 rad/s) + `-` / `+` fine buttons
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(rx_auto + 8.0, row3_y, 34.0, 25.0),
                    text: self.lang.t("pano_speed").into(),
                    font_size: 11.0,
                    color: scale_a(pal.text_muted, a),
                    bold: false,
                    align: TextAlign::Right,
                });
                let minus_r = RectF::new(rx_auto + 46.0, row3_y + 1.0, 22.0, 23.0);
                let input_r = RectF::new(minus_r.right() + 4.0, row3_y + 1.0, 56.0, 23.0);
                let plus_r = RectF::new(input_r.right() + 4.0, row3_y + 1.0, 22.0, 23.0);
                for (r, txt, act) in [
                    (minus_r, "−", HitAction::NudgePanoSpeed(-0.02)),
                    (plus_r, "+", HitAction::NudgePanoSpeed(0.02)),
                ] {
                    cmds.push(UiDrawCmd::FillRect {
                        rect: r,
                        color: scale_a(if r.contains(self.mouse_x, self.mouse_y) { pal.bg_card_hover } else { pal.bg_capsule }, a),
                        radius: 5.0,
                    });
                    cmds.push(UiDrawCmd::Text {
                        rect: r,
                        text: txt.into(),
                        font_size: 12.0,
                        color: scale_a(pal.text_primary, a),
                        bold: true,
                        align: TextAlign::Center,
                    });
                    self.hit_regions.push((r, act));
                }
                cmds.push(UiDrawCmd::FillRect {
                    rect: input_r,
                    color: scale_a(ColorF::from_u8(14, 16, 20, 245), a),
                    radius: 5.0,
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: input_r,
                    color: scale_a(if self.pano_speed_focused { pal.accent } else { pal.border_strong }, a),
                    radius: 5.0,
                    stroke_width: if self.pano_speed_focused { 1.4 } else { 1.0 },
                });
                cmds.push(UiDrawCmd::Text {
                    rect: input_r,
                    text: if self.pano_speed_focused {
                        format!("{}|", self.pano_speed_text)
                    } else {
                        self.pano_speed_text.clone()
                    },
                    font_size: 11.0,
                    color: scale_a(pal.badge_blue, a),
                    bold: true,
                    align: TextAlign::Center,
                });
                self.hit_regions.push((input_r, HitAction::FocusPanoSpeedInput));
            }
        }

        // 3b. Sleek 30px Fade-In/Out Canvas Prev/Next Arrows (100% parallel-aligned pixel-centered vector < / >!)
        if self.entries.len() > 1 && self.pano_mode == PanoMode::Off {
            let c = self.canvas_rect();
            let mid_y = (c.y + c.h * 0.5).round();
            let left_r = RectF::new(c.x + 12.0, mid_y - 15.0, 30.0, 30.0);
            let right_r = RectF::new(c.right() - 42.0, mid_y - 15.0, 30.0, 30.0);
            let scale_a = |col: ColorF, alpha: f32| ColorF::rgba(col.r, col.g, col.b, col.a * alpha);
            if self.arrow_left_alpha > 0.02 {
                let a = self.arrow_left_alpha;
                let hover = left_r.contains(self.mouse_x, self.mouse_y);
                let lcx = left_r.x + 15.0;
                cmds.push(UiDrawCmd::Circle {
                    cx: lcx,
                    cy: mid_y,
                    radius: 15.0,
                    fill: Some(scale_a(if hover { pal.accent } else { ColorF::from_u8(22, 25, 32, 198) }, a)),
                    stroke: Some((scale_a(if hover { ColorF::rgba(1.0, 1.0, 1.0, 0.88) } else { pal.border_strong }, a), 1.0)),
                });
                let col = scale_a(ColorF::rgba(1.0, 1.0, 1.0, 1.0), a);
                crate::material_icons::emit_icon(&mut cmds, left_r, 20.0, col, crate::material_icons::CHEVRON_LEFT);
                self.hit_regions.push((left_r, HitAction::StepPrev));
            }
            if self.arrow_right_alpha > 0.02 {
                let a = self.arrow_right_alpha;
                let hover = right_r.contains(self.mouse_x, self.mouse_y);
                let rcx = right_r.x + 15.0;
                cmds.push(UiDrawCmd::Circle {
                    cx: rcx,
                    cy: mid_y,
                    radius: 15.0,
                    fill: Some(scale_a(if hover { pal.accent } else { ColorF::from_u8(22, 25, 32, 198) }, a)),
                    stroke: Some((scale_a(if hover { ColorF::rgba(1.0, 1.0, 1.0, 0.88) } else { pal.border_strong }, a), 1.0)),
                });
                let col = scale_a(ColorF::rgba(1.0, 1.0, 1.0, 1.0), a);
                crate::material_icons::emit_icon(&mut cmds, right_r, 20.0, col, crate::material_icons::CHEVRON_RIGHT);
                self.hit_regions.push((right_r, HitAction::StepNext));
            }
        }
        if let Some(lbl) = &self.loading_label {
            let c = self.canvas_rect();
            let badge = RectF::new(c.right() - 112.0, c.y + 12.0, 98.0, 28.0);
            cmds.push(UiDrawCmd::FillRect { rect: badge, color: ColorF::from_u8(24, 28, 36, 215), radius: 8.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: badge, color: pal.border_strong, radius: 8.0, stroke_width: 1.0 });
            cmds.push(UiDrawCmd::Text {
                rect: badge,
                text: lbl.clone(),
                font_size: 11.5,
                color: pal.badge_amber,
                bold: false,
                align: TextAlign::Center,
            });
        }

        // 3c. Canvas BOTTOM-LEFT `?` Shortcuts Guide floating circle button (compact 22px, lifted above corner tab!)
        if self.pano_mode == PanoMode::Off && self.help_btn_alpha > 0.02 {
            let c = self.canvas_rect();
            let a = self.help_btn_alpha;
            let scale_a = |col: ColorF, alpha: f32| ColorF::rgba(col.r, col.g, col.b, col.a * alpha);
            let q_r = RectF::new(c.x + 12.0, c.bottom() - 52.0, 22.0, 22.0);
            let hover = q_r.contains(self.mouse_x, self.mouse_y);
            cmds.push(UiDrawCmd::Circle {
                cx: q_r.x + 11.0,
                cy: q_r.y + 11.0,
                radius: 11.0,
                fill: Some(scale_a(if hover { pal.accent } else { ColorF::from_u8(26, 29, 36, 210) }, a)),
                stroke: Some((scale_a(if hover { ColorF::rgba(1.0, 1.0, 1.0, 0.9) } else { pal.border_strong }, a), 1.0)),
            });
            cmds.push(UiDrawCmd::Text {
                rect: q_r,
                text: "?".into(),
                font_size: 11.5,
                color: scale_a(ColorF::rgba(1.0, 1.0, 1.0, 1.0), a),
                bold: true,
                align: TextAlign::Center,
            });
            self.hit_regions.push((q_r, HitAction::OpenShortcuts));
        }

        // 4. Top Toolbar (collapsible via top-center fade pill + level vector rotate/flip + Gear Settings button!)
        let mut zoom_btn_x = 48.0;
        let mut pano_btn_x = 120.0;
        if !self.toolbar_collapsed {
            let tb = RectF::new(0.0, 0.0, self.win_w, 46.0);
            cmds.push(UiDrawCmd::FillRect { rect: tb, color: pal.bg_toolbar, radius: 0.0 });
            cmds.push(UiDrawCmd::Line { x0: 0.0, y0: 46.0, x1: self.win_w, y1: 46.0, color: pal.border_subtle, stroke_width: 1.0 });

            let btn_y = 10.0;
            let btn_h = 26.0;
            let zoom_label = if self.is_doc_virtual_scroll() {
                format!("{}% ▾", (self.doc_width_zoom * 100.0).round() as u32)
            } else {
                self.lr_zoom_label(zh)
            };
            // Strictly show RAW toggle ONLY for camera RAW/DNG/IIQ/NEF/ARW/etc. formats!
            let is_raw_cur = self.active_meta.as_ref().map_or(false, |m| m.is_raw_file)
                && self.video.player.is_none()
                && self.model3d.scene.is_none();

            let raw_w = if is_raw_cur { 92.0 } else { 0.0 };
            let pano_w = 92.0;
            // Exact visible-edge accounting: 4px inner pad on left & right, 4px tight gap between peer items!
            let cap1_w = space::TIGHT
                + 30.0
                + space::TIGHT
                + 70.0
                + if is_raw_cur { space::TIGHT + raw_w } else { 0.0 }
                + space::TIGHT
                + pano_w
                + space::TIGHT;
            let cap1 = RectF::new(space::SECTION, 6.0, cap1_w, 34.0);
            cmds.push(UiDrawCmd::FillRect { rect: cap1, color: pal.bg_card, radius: 17.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: cap1, color: pal.border_strong, radius: 17.0, stroke_width: 1.0 });

            // Symmetrical Capsule 2: 4px left pad + [32] + 4 + [32] + 6 + | + 6 + [32] + 4 + [32] + 4px right pad = 156px!
            let cap2_x = cap1.right() + space::ITEM;
            let cap2 = RectF::new(cap2_x, 6.0, 156.0, 34.0);
            cmds.push(UiDrawCmd::FillRect { rect: cap2, color: pal.bg_card, radius: 17.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: cap2, color: pal.border_strong, radius: 17.0, stroke_width: 1.0 });

            let open_r = RectF::new(cap1.x + space::TIGHT, btn_y, 30.0, btn_h);
            if open_r.contains(self.mouse_x, self.mouse_y) {
                cmds.push(UiDrawCmd::FillRect { rect: open_r, color: pal.bg_card_hover, radius: 13.0 });
            }
            draw_folder_icon(&mut cmds, open_r, pal.text_primary);
            self.hit_regions.push((open_r, HitAction::OpenFile));

            let mut tx = open_r.right() + space::TIGHT;
            zoom_btn_x = tx;
            let zoom_r = RectF::new(tx, btn_y, 70.0, btn_h);
            self.zoom_pill_rect = Some(zoom_r);
            if self.zoom_input_active {
                cmds.push(UiDrawCmd::FillRect { rect: zoom_r, color: pal.bg_panel, radius: 13.0 });
                cmds.push(UiDrawCmd::StrokeRect { rect: zoom_r, color: pal.accent, radius: 13.0, stroke_width: 1.5 });
                let edit_display = format!("{}%", self.zoom_input_text);
                let char_w = 6.6_f32;
                let text_w = (edit_display.len() as f32 * char_w).min(zoom_r.w - 10.0);
                let digits_w = (self.zoom_input_text.len() as f32 * char_w).min(zoom_r.w - 16.0);
                let text_left = zoom_r.x + (zoom_r.w - text_w) * 0.5;
                if self.zoom_input_fresh && digits_w > 1.0 {
                    cmds.push(UiDrawCmd::FillRect {
                        rect: RectF::new(text_left - 1.5, zoom_r.y + 4.5, digits_w + 3.0, zoom_r.h - 9.0),
                        color: pal.accent_soft,
                        radius: 3.0,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    rect: zoom_r,
                    text: edit_display,
                    font_size: 11.5,
                    color: pal.badge_blue,
                    bold: true,
                    align: TextAlign::Center,
                });
                let caret_on = (self.input_caret_epoch.elapsed().as_millis() / 530) % 2 == 0;
                if caret_on {
                    let cx = (text_left + digits_w + 1.0).clamp(zoom_r.x + 6.0, zoom_r.right() - 8.0);
                    cmds.push(UiDrawCmd::Line {
                        x0: cx,
                        y0: zoom_r.y + 5.5,
                        x1: cx,
                        y1: zoom_r.bottom() - 5.5,
                        color: pal.accent,
                        stroke_width: 1.6,
                    });
                }
                self.hit_regions.push((zoom_r, HitAction::NoOp));
                tx += 70.0 + space::TIGHT;
            }
            let mut add_pill_item = |x: &mut f32, w: f32, label: String, active: bool, action: HitAction| {
                let r = RectF::new(*x, btn_y, w, btn_h);
                let hover = r.contains(self.mouse_x, self.mouse_y);
                if active || hover {
                    cmds.push(UiDrawCmd::FillRect {
                        rect: r,
                        color: if active { pal.accent } else { pal.bg_card_hover },
                        radius: 13.0,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    rect: r,
                    text: label,
                    font_size: 12.0,
                    color: if active { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary },
                    bold: active,
                    align: TextAlign::Center,
                });
                self.hit_regions.push((r, action));
                *x += w + space::TIGHT;
            };

            if !self.zoom_input_active {
                add_pill_item(&mut tx, 70.0, zoom_label, self.show_zoom_menu, HitAction::ToggleZoomMenu);
            }
            if is_raw_cur {
                let raw_lbl = if self.raw_sensor_mode {
                    self.lang.t("raw_on")
                } else {
                    self.lang.t("raw_off")
                };
                add_pill_item(&mut tx, raw_w, raw_lbl.into(), self.raw_sensor_mode, HitAction::ToggleRawSensor);
            }
            pano_btn_x = tx;
            let pano_lbl = if self.pano_mode == PanoMode::Off {
                format!("{} ▾", self.lang.t("pano_off"))
            } else {
                format!("{} ▾", self.pano_coverage.menu_label(self.lang))
            };
            add_pill_item(
                &mut tx,
                pano_w,
                pano_lbl,
                self.pano_mode != PanoMode::Off || self.show_pano_menu,
                HitAction::TogglePanoMenu,
            );

            // Capsule 2: 100% Horizontally Level & Symmetrical Vector Rotate/Flip Icons + Center Vertical Divider!
            let icon_slots: [(f32, u8, bool, HitAction); 4] = [
                (cap2_x + space::TIGHT, 0, false, HitAction::RotateCcw),
                (cap2_x + space::TIGHT + 36.0, 1, false, HitAction::RotateCw),
                (cap2_x + 84.0, 2, self.flip_h, HitAction::FlipH),
                (cap2_x + 120.0, 3, self.flip_v, HitAction::FlipV),
            ];
            for (bx, kind, active, action) in icon_slots {
                let r = RectF::new(bx, btn_y, 32.0, btn_h);
                let hover = r.contains(self.mouse_x, self.mouse_y);
                if active || hover {
                    cmds.push(UiDrawCmd::FillRect {
                        rect: r,
                        color: if active { pal.accent } else { pal.bg_card_hover },
                        radius: 13.0,
                    });
                }
                let col = if active { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary };
                match kind {
                    0 => draw_rotate_icon(&mut cmds, r, false, col),
                    1 => draw_rotate_icon(&mut cmds, r, true, col),
                    2 => draw_flip_icon(&mut cmds, r, true, col),
                    _ => draw_flip_icon(&mut cmds, r, false, col),
                }
                self.hit_regions.push((r, action));
            }
            let div_x = cap2_x + 78.0;
            cmds.push(UiDrawCmd::Line {
                x0: div_x,
                y0: cap2.y + 8.0,
                x1: div_x,
                y1: cap2.bottom() - 8.0,
                color: pal.border_strong,
                stroke_width: 1.2,
            });

            // Right-aligned circular buttons: [Filmstrip] [Inspector] [Gear Settings Modal]
            // (Language & Theme pickers moved cleanly inside the centered Gear Settings Modal!)
            let mut rx = self.win_w - 12.0;

            // 1. Gear Settings button (opens centered adaptive settings modal!)
            rx -= 28.0;
            let gear_r = RectF::new(rx, btn_y - 1.0, 28.0, 28.0);
            cmds.push(UiDrawCmd::Circle {
                cx: gear_r.x + 14.0,
                cy: gear_r.y + 14.0,
                radius: 14.0,
                fill: Some(if self.show_app_menu {
                    pal.accent
                } else if gear_r.contains(self.mouse_x, self.mouse_y) {
                    pal.bg_card_hover
                } else {
                    pal.bg_capsule
                }),
                stroke: Some((if self.show_app_menu { pal.accent } else { pal.border_strong }, 1.0)),
            });
            draw_gear_icon(
                &mut cmds,
                gear_r,
                if self.show_app_menu { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary },
            );
            self.hit_regions.push((gear_r, HitAction::ToggleAppMenu));
            rx -= space::ITEM_SM;

            // 2. Inspector icon-only circular toggle button (clean 28x28 matching Gear icon — zero "I" letter!)
            rx -= 28.0;
            let insp_btn_r = RectF::new(rx, btn_y - 1.0, 28.0, 28.0);
            cmds.push(UiDrawCmd::Circle {
                cx: insp_btn_r.x + 14.0,
                cy: insp_btn_r.y + 14.0,
                radius: 14.0,
                fill: Some(if self.show_inspector {
                    pal.accent
                } else if insp_btn_r.contains(self.mouse_x, self.mouse_y) {
                    pal.bg_card_hover
                } else {
                    pal.bg_capsule
                }),
                stroke: Some((if self.show_inspector { pal.accent } else { pal.border_strong }, 1.0)),
            });
            let insp_col = if self.show_inspector { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary };
            draw_inspector_icon(&mut cmds, insp_btn_r, insp_col);
            self.hit_regions.push((insp_btn_r, HitAction::ToggleInspector));
            rx -= space::ITEM_SM;

            // 3. Filmstrip icon-only circular toggle button (clean 28x28 matching Gear icon — zero "B" letter!)
            rx -= 28.0;
            let strip_btn_r = RectF::new(rx, btn_y - 1.0, 28.0, 28.0);
            cmds.push(UiDrawCmd::Circle {
                cx: strip_btn_r.x + 14.0,
                cy: strip_btn_r.y + 14.0,
                radius: 14.0,
                fill: Some(if self.show_filmstrip {
                    pal.accent
                } else if strip_btn_r.contains(self.mouse_x, self.mouse_y) {
                    pal.bg_card_hover
                } else {
                    pal.bg_capsule
                }),
                stroke: Some((if self.show_filmstrip { pal.accent } else { pal.border_strong }, 1.0)),
            });
            let strip_col = if self.show_filmstrip { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary };
            draw_filmstrip_icon(&mut cmds, strip_btn_r, strip_col);
            self.hit_regions.push((strip_btn_r, HitAction::ToggleFilmstrip));
            rx -= space::ITEM_SM;

            // 3b. Slideshow Playback + Editable Duration Box (0–10s, supports typing + mouse wheel!)
            let slide_cap_w = 104.0;
            if self.show_top_slideshow && rx - slide_cap_w > cap2.right() + 12.0 {
                rx -= slide_cap_w;
                let slide_cap = RectF::new(rx, btn_y - 1.0, slide_cap_w, 28.0);
                cmds.push(UiDrawCmd::FillRect {
                    rect: slide_cap,
                    color: if self.slideshow_active { pal.accent } else { pal.bg_card },
                    radius: 14.0,
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: slide_cap,
                    color: if self.slideshow_active || self.slideshow_input_active {
                        pal.accent
                    } else {
                        pal.border_strong
                    },
                    radius: 14.0,
                    stroke_width: 1.0,
                });
                let slide_play_r = RectF::new(slide_cap.x + 2.0, slide_cap.y + 2.0, 56.0, 24.0);
                let slide_sec_r = RectF::new(slide_cap.x + 59.0, slide_cap.y + 2.0, 42.0, 24.0);
                self.slideshow_input_rect = Some(slide_sec_r);
                let slide_col = if self.slideshow_active {
                    ColorF::rgba(1.0, 1.0, 1.0, 1.0)
                } else {
                    pal.text_primary
                };
                let play_txt = if self.slideshow_active {
                    if zh { "■ 幻灯" } else { "■ Stop" }
                } else if zh {
                    "▶ 幻灯"
                } else {
                    "▶ Slide"
                };
                cmds.push(UiDrawCmd::Text {
                    rect: slide_play_r,
                    text: play_txt.into(),
                    font_size: 10.5,
                    color: slide_col,
                    bold: self.slideshow_active,
                    align: TextAlign::Center,
                });
                cmds.push(UiDrawCmd::FillRect {
                    rect: slide_sec_r,
                    color: if self.slideshow_input_active {
                        pal.bg_panel
                    } else if self.slideshow_active {
                        ColorF::rgba(0.0, 0.0, 0.0, 0.24)
                    } else if slide_sec_r.contains(self.mouse_x, self.mouse_y) {
                        pal.bg_card_hover
                    } else {
                        pal.bg_capsule
                    },
                    radius: 12.0,
                });
                if self.slideshow_input_active {
                    cmds.push(UiDrawCmd::StrokeRect {
                        rect: slide_sec_r,
                        color: pal.accent,
                        radius: 12.0,
                        stroke_width: 1.4,
                    });
                }
                let sec_txt = if self.slideshow_input_active {
                    format!("{}s", self.slideshow_input_text)
                } else {
                    let s = self.slideshow_interval_sec.clamp(0.0, 10.0);
                    if (s - s.round()).abs() < 0.05 {
                        format!("{}s", s.round() as u32)
                    } else {
                        format!("{s:.1}s")
                    }
                };
                if self.slideshow_input_active {
                    let char_w = 5.8_f32;
                    let total_w = (sec_txt.len() as f32 * char_w).min(slide_sec_r.w - 8.0);
                    let digits_w = (self.slideshow_input_text.len() as f32 * char_w).min(slide_sec_r.w - 14.0);
                    let text_left = slide_sec_r.x + (slide_sec_r.w - total_w) * 0.5;
                    if self.slideshow_input_fresh && digits_w > 1.0 {
                        cmds.push(UiDrawCmd::FillRect {
                            rect: RectF::new(text_left - 1.5, slide_sec_r.y + 4.0, digits_w + 3.0, slide_sec_r.h - 8.0),
                            color: pal.accent_soft,
                            radius: 3.0,
                        });
                    }
                    cmds.push(UiDrawCmd::Text {
                        rect: slide_sec_r,
                        text: sec_txt,
                        font_size: 10.2,
                        color: pal.text_primary,
                        bold: true,
                        align: TextAlign::Center,
                    });
                    let caret_on = (self.input_caret_epoch.elapsed().as_millis() / 530) % 2 == 0;
                    if caret_on {
                        let cx = (text_left + digits_w + 1.0).clamp(slide_sec_r.x + 5.0, slide_sec_r.right() - 6.0);
                        cmds.push(UiDrawCmd::Line {
                            x0: cx,
                            y0: slide_sec_r.y + 4.5,
                            x1: cx,
                            y1: slide_sec_r.bottom() - 4.5,
                            color: pal.accent,
                            stroke_width: 1.5,
                        });
                    }
                } else {
                    cmds.push(UiDrawCmd::Text {
                        rect: slide_sec_r,
                        text: sec_txt,
                        font_size: 10.2,
                        color: slide_col,
                        bold: true,
                        align: TextAlign::Center,
                    });
                }
                self.hit_regions.push((slide_play_r, HitAction::ToggleSlideshow));
                self.hit_regions.push((slide_sec_r, HitAction::FocusSlideshowInput));
                rx -= space::ITEM_SM;
            }

            // 4. Right-aligned Top-Bar Live RAM + One-Click Trim Cache Capsule (moved cleanly out of Inspector!)
            let ram_pill_w = 132.0;
            if self.show_top_ram && rx - ram_pill_w > cap2.right() + 12.0 {
                rx -= ram_pill_w;
                let ram_cap = RectF::new(rx, btn_y - 1.0, ram_pill_w, 28.0);
                cmds.push(UiDrawCmd::FillRect { rect: ram_cap, color: pal.bg_card, radius: 14.0 });
                cmds.push(UiDrawCmd::StrokeRect { rect: ram_cap, color: pal.border_strong, radius: 14.0, stroke_width: 1.0 });
                let ram_col = if tel.private_working_set_mb <= 50.0 { pal.badge_green } else { pal.badge_amber };
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(ram_cap.x + 8.0, ram_cap.y, 74.0, 28.0),
                    text: format!("RAM {:.1}M", tel.private_working_set_mb),
                    font_size: 10.5,
                    color: ram_col,
                    bold: true,
                    align: TextAlign::Left,
                });
                let trim_r = RectF::new(ram_cap.right() - 46.0, ram_cap.y + 3.0, 42.0, 22.0);
                let thov = trim_r.contains(self.mouse_x, self.mouse_y);
                cmds.push(UiDrawCmd::FillRect {
                    rect: trim_r,
                    color: if thov { pal.accent } else { pal.bg_capsule },
                    radius: 11.0,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: trim_r,
                    text: self.lang.t("trim_short").into(),
                    font_size: 10.2,
                    color: if thov { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary },
                    bold: false,
                    align: TextAlign::Center,
                });
                self.hit_regions.push((trim_r, HitAction::ClearCache));
            }
        }

        // 4b. Ultra-Minimal 26×10px Top-Center Flush Toolbar Collapse/Expand Micro-Tab!
        if self.toolbar_toggle_alpha > 0.02 {
            let a = self.toolbar_toggle_alpha;
            let scale_a = |col: ColorF, alpha: f32| ColorF::rgba(col.r, col.g, col.b, col.a * alpha);
            let pill_w = 26.0;
            let pill_h = 10.0;
            let pill = RectF::new((self.win_w - pill_w) * 0.5, 0.0, pill_w, pill_h);
            let hov = pill.contains(self.mouse_x, self.mouse_y);
            cmds.push(UiDrawCmd::FillRect {
                rect: pill,
                color: scale_a(if hov { pal.accent } else { ColorF::from_u8(28, 32, 40, 210) }, a),
                radius: 4.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: pill,
                color: scale_a(if hov { ColorF::rgba(1.0, 1.0, 1.0, 0.85) } else { pal.border_strong }, a),
                radius: 4.0,
                stroke_width: 0.8,
            });
            let cx = pill.x + pill.w * 0.5;
            let cy = pill.y + pill.h * 0.5;
            let col = scale_a(ColorF::rgba(1.0, 1.0, 1.0, 0.95), a);
            if self.toolbar_collapsed {
                cmds.push(UiDrawCmd::Line { x0: cx - 3.5, y0: cy - 1.5, x1: cx, y1: cy + 2.0, color: col, stroke_width: 1.3 });
                cmds.push(UiDrawCmd::Line { x0: cx, y0: cy + 2.0, x1: cx + 3.5, y1: cy - 1.5, color: col, stroke_width: 1.3 });
            } else {
                cmds.push(UiDrawCmd::Line { x0: cx - 3.5, y0: cy + 1.5, x1: cx, y1: cy - 2.0, color: col, stroke_width: 1.3 });
                cmds.push(UiDrawCmd::Line { x0: cx, y0: cy - 2.0, x1: cx + 3.5, y1: cy + 1.5, color: col, stroke_width: 1.3 });
            }
            self.hit_regions.push((RectF::new(pill.x - 4.0, 0.0, pill.w + 8.0, 16.0), HitAction::ToggleToolbarCollapse));
        }

        // 5. Right Inspector Panel (smooth fade-in/out + user-configurable sections + format-aware parameters!)
        let mut fc_dropdown_anchor: Option<RectF> = None;
        let insp_w = self.inspector_width();
        if self.inspector_alpha > 0.02 && self.pano_mode == PanoMode::Off && self.win_w >= 640.0 {
            let top_h = self.toolbar_height();
            let status_h = self.status_bar_height();
            let video_h = if self.video.player.is_some() { 60.0 } else { 0.0 };
            let strip_h = if self.is_filmstrip_visible() {
                self.effective_filmstrip_height()
            } else {
                0.0
            };
            let insp = RectF::new(
                self.win_w - insp_w,
                top_h,
                insp_w,
                (self.win_h - top_h - strip_h - video_h - status_h).max(80.0),
            );
            let insp_grip = RectF::new(insp.x - 4.0, insp.y, 8.0, insp.h);
            let insp_grip_active = self.dragging_insp_resize || insp_grip.contains(self.mouse_x, self.mouse_y);
            self.insp_resize_grip = Some(insp_grip);

            cmds.push(UiDrawCmd::FillRect { rect: insp, color: pal.bg_panel, radius: 0.0 });
            cmds.push(UiDrawCmd::Line {
                x0: insp.x,
                y0: insp.y,
                x1: insp.x,
                y1: insp.bottom(),
                color: if insp_grip_active { pal.accent } else { pal.border_subtle },
                stroke_width: if insp_grip_active { 2.0 } else { 1.0 },
            });
            cmds.push(UiDrawCmd::PushClip(insp));

            // Compact studio Inspector spacing (8px outer pad, 6px inter-card gap!)
            let pad = 8.0_f32;
            let insp_gap = 6.0_f32;
            let card_x = insp.x + pad;
            let card_w = insp.w - pad * 2.0;
            let start_iy = insp.y + pad - self.inspector_scroll_y;
            let mut iy = start_iy;

            // Card 1: Commercial-Grade Catmull-Rom Histogram / 1024x384 DaVinci Phosphor Waveform
            if self.insp_show_scope {
            let scope_r = RectF::new(card_x, iy, card_w, 126.0);
            cmds.push(UiDrawCmd::FillRect { rect: scope_r, color: pal.bg_card, radius: 4.0 });
            if self.active_meta.is_some() {
                cmds.push(UiDrawCmd::ThumbBitmap { rect: scope_r, thumb_id: THUMB_ID_SCOPE, radius: 4.0 });
            } else {
                // Clean empty dark tonal grid with ZERO color curves when no file is loaded!
                let grid_col = ColorF::from_u8(62, 66, 74, 110);
                for z in 1..5 {
                    let gx = scope_r.x + scope_r.w * (z as f32 / 5.0);
                    cmds.push(UiDrawCmd::Line {
                        x0: gx,
                        y0: scope_r.y + 4.0,
                        x1: gx,
                        y1: scope_r.bottom() - 4.0,
                        color: grid_col,
                        stroke_width: 1.0,
                    });
                }
                for q in 1..4 {
                    let gy = scope_r.y + scope_r.h * (q as f32 / 4.0);
                    cmds.push(UiDrawCmd::Line {
                        x0: scope_r.x + 4.0,
                        y0: gy,
                        x1: scope_r.right() - 4.0,
                        y1: gy,
                        color: ColorF::from_u8(54, 58, 66, 85),
                        stroke_width: 1.0,
                    });
                }
            }
            cmds.push(UiDrawCmd::StrokeRect { rect: scope_r, color: pal.border_strong, radius: 4.0, stroke_width: 1.0 });

            // Top-Left Shadow Clipping Triangle (hover = live preview, click = pin ON/OFF)
            let sh_hit = RectF::new(scope_r.x + 2.0, scope_r.y + 2.0, 22.0, 22.0);
            let hi_hit = RectF::new(scope_r.right() - 24.0, scope_r.y + 2.0, 22.0, 22.0);
            self.clip_shadow_rect = Some(sh_hit);
            self.clip_highlight_rect = Some(hi_hit);

            let sh_active = self.clip_shadow_pinned || self.clip_shadow_hover;
            let hi_active = self.clip_highlight_pinned || self.clip_highlight_hover;
            if sh_active {
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: RectF::new(sh_hit.x + 2.0, sh_hit.y + 2.0, 16.0, 16.0),
                    color: ColorF::from_u8(96, 178, 255, if self.clip_shadow_pinned { 245 } else { 150 }),
                    radius: 3.0,
                    stroke_width: 1.0,
                });
            }
            if hi_active {
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: RectF::new(hi_hit.x + 4.0, hi_hit.y + 2.0, 16.0, 16.0),
                    color: ColorF::from_u8(255, 98, 86, if self.clip_highlight_pinned { 245 } else { 150 }),
                    radius: 3.0,
                    stroke_width: 1.0,
                });
            }
            let sh_cx = sh_hit.x + 10.0;
            let sh_cy = sh_hit.y + 10.0;
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![(sh_cx, sh_cy - 4.5), (sh_cx + 5.0, sh_cy + 4.0), (sh_cx - 5.0, sh_cy + 4.0)],
                color: if sh_active {
                    ColorF::from_u8(72, 162, 255, 255)
                } else if self.scope.shadow_clip {
                    ColorF::from_u8(120, 188, 255, 230)
                } else {
                    ColorF::from_u8(140, 146, 158, 125)
                },
            });
            let hi_cx = hi_hit.x + 12.0;
            let hi_cy = hi_hit.y + 10.0;
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![(hi_cx, hi_cy - 4.5), (hi_cx + 5.0, hi_cy + 4.0), (hi_cx - 5.0, hi_cy + 4.0)],
                color: if hi_active {
                    ColorF::from_u8(255, 82, 72, 255)
                } else if self.scope.highlight_clip {
                    ColorF::from_u8(255, 118, 102, 230)
                } else {
                    ColorF::from_u8(140, 146, 158, 125)
                },
            });
            self.hit_regions.push((sh_hit, HitAction::ToggleClipShadow));
            self.hit_regions.push((hi_hit, HitAction::ToggleClipHighlight));
            iy += 126.0 + space::TIGHT;

            let zones: [&str; 5] = if self.scope_waveform {
                ["0%", "25%", "50%", "75%", "100%"]
            } else {
                [
                    self.lang.t("zone_blacks"),
                    self.lang.t("zone_shadows"),
                    self.lang.t("zone_exp"),
                    self.lang.t("zone_highs"),
                    self.lang.t("zone_whites"),
                ]
            };
            let zw = card_w / 5.0;
            for (zi, zlbl) in zones.iter().enumerate() {
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(card_x + zi as f32 * zw, iy, zw, 14.0),
                    text: (*zlbl).into(),
                    font_size: 10.0,
                    color: pal.text_muted,
                    bold: false,
                    align: TextAlign::Center,
                });
            }
            iy += 14.0 + space::TIGHT;

            // Unified 6-button segmented capsule bar (2px micro inset inside 28px bar!)
            let seg_outer = RectF::new(card_x, iy, card_w, 28.0);
            cmds.push(UiDrawCmd::FillRect { rect: seg_outer, color: pal.bg_card, radius: 15.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: seg_outer, color: pal.border_strong, radius: 15.0, stroke_width: 1.0 });
            let seg_inner = seg_outer.inset(2.0, 2.0);
            let seg_items: [(&str, f32, bool, ColorF, ScopeChannel, bool); 6] = [
                ("RGB", 1.28, self.scope_channel == ScopeChannel::Rgb, pal.accent, ScopeChannel::Rgb, false),
                ("R", 0.78, self.scope_channel == ScopeChannel::Red, ColorF::from_u8(186, 44, 44, 255), ScopeChannel::Red, false),
                ("G", 0.78, self.scope_channel == ScopeChannel::Green, ColorF::from_u8(30, 138, 64, 255), ScopeChannel::Green, false),
                ("B", 0.78, self.scope_channel == ScopeChannel::Blue, pal.accent, ScopeChannel::Blue, false),
                (self.lang.t("luma_btn"), 1.24, self.scope_channel == ScopeChannel::Luma, ColorF::from_u8(96, 102, 114, 255), ScopeChannel::Luma, false),
                (self.lang.t("wave_btn"), 1.24, self.scope_waveform, ColorF::from_u8(22, 132, 118, 255), ScopeChannel::Rgb, true),
            ];
            let total_w_weight: f32 = seg_items.iter().map(|it| it.1).sum();
            let mut cur_x = seg_inner.x;
            for (i, (lbl, weight, active, active_col, ch, wf)) in seg_items.into_iter().enumerate() {
                let w_px = if i == 5 {
                    (seg_inner.right() - cur_x).max(20.0)
                } else {
                    seg_inner.w * (weight / total_w_weight)
                };
                let cell = RectF::new(cur_x, seg_inner.y, w_px, seg_inner.h);
                cur_x += w_px;
                if active {
                    cmds.push(UiDrawCmd::FillRect { rect: cell, color: active_col, radius: 12.0 });
                    cmds.push(UiDrawCmd::StrokeRect { rect: cell, color: ColorF::from_u8(255, 255, 255, 190), radius: 12.0, stroke_width: 1.0 });
                } else if cell.contains(self.mouse_x, self.mouse_y) {
                    cmds.push(UiDrawCmd::FillRect { rect: cell, color: pal.bg_card_hover, radius: 12.0 });
                }
                cmds.push(UiDrawCmd::Text {
                    rect: cell,
                    text: lbl.into(),
                    font_size: 11.0,
                    color: if active { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_secondary },
                    bold: active,
                    align: TextAlign::Center,
                });
                self.hit_regions.push((cell, HitAction::SetScopeChannel(ch, wf)));
            }
            iy += 26.0 + insp_gap;
            }

            // Card 2: False Color Exposure Monitoring Card (compact 6px gap)
            if self.insp_show_fc {
            let fc_card = RectF::new(card_x, iy, card_w, 60.0);
            cmds.push(UiDrawCmd::FillRect { rect: fc_card, color: pal.bg_card, radius: 6.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: fc_card, color: pal.border_subtle, radius: 6.0, stroke_width: 1.0 });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(fc_card.x + 8.0, fc_card.y + 6.0, 160.0, 20.0),
                text: self.lang.t("sec_fc").into(),
                font_size: 12.2,
                color: pal.text_primary,
                bold: false,
                align: TextAlign::Left,
            });
            let fc_on = self.false_color != FalseColorMode::Off;
            // Pill toggle switch identical to `仅看本次导入`!
            let fc_tog = RectF::new(fc_card.right() - 38.0, fc_card.y + 8.5, 30.0, 15.0);
            cmds.push(UiDrawCmd::FillRect {
                rect: fc_tog,
                color: if fc_on { pal.accent } else { pal.bg_capsule },
                radius: 7.5,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: fc_tog,
                color: if fc_on { pal.accent } else { pal.border_strong },
                radius: 7.5,
                stroke_width: 0.9,
            });
            let fkx = if fc_on { fc_tog.right() - 7.5 } else { fc_tog.x + 7.5 };
            cmds.push(UiDrawCmd::Circle {
                cx: fkx,
                cy: fc_tog.y + 7.5,
                radius: 5.5,
                fill: Some(ColorF::rgba(1.0, 1.0, 1.0, 1.0)),
                stroke: None,
            });
            self.hit_regions.push((
                RectF::new(fc_tog.x - 4.0, fc_tog.y - 3.0, fc_tog.w + 8.0, fc_tog.h + 6.0),
                HitAction::ToggleFalseColorBadge,
            ));

            let fc_r = RectF::new(fc_card.x + 8.0, fc_card.y + 31.0, fc_card.w - 16.0, 23.0);
            cmds.push(UiDrawCmd::FillRect {
                rect: fc_r,
                color: if fc_r.contains(self.mouse_x, self.mouse_y) { pal.bg_card_hover } else { pal.bg_capsule },
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect { rect: fc_r, color: pal.border_strong, radius: 5.0, stroke_width: 1.0 });
            cmds.push(UiDrawCmd::Text {
                rect: fc_r.inset(8.0, 0.0),
                text: false_color_label(self.false_color, self.lang).into(),
                font_size: 11.5,
                color: pal.text_primary,
                bold: false,
                align: TextAlign::Left,
            });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(fc_r.right() - 20.0, fc_r.y, 16.0, fc_r.h),
                text: "▾".into(),
                font_size: 11.0,
                color: pal.text_secondary,
                bold: false,
                align: TextAlign::Center,
            });
            self.hit_regions.push((fc_r, HitAction::ToggleFalseColorMenu));
            fc_dropdown_anchor = Some(fc_r);
            iy += fc_card.h + insp_gap;
            }

            // Helper for crisp right-aligned inspector rows inside studio cards (compact 18.5px stride)
            let kv_row = |cmds: &mut Vec<UiDrawCmd>, x_left: f32, w_inner: f32, y_pos: &mut f32, k: &str, v: String, val_color: ColorF| {
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(x_left, *y_pos, 102.0, 18.0),
                    text: k.into(),
                    font_size: 11.0,
                    color: pal.text_muted,
                    bold: false,
                    align: TextAlign::Left,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(x_left + 100.0, *y_pos, (w_inner - 100.0).max(40.0), 18.0),
                    text: v,
                    font_size: 11.1,
                    color: val_color,
                    bold: false,
                    align: TextAlign::Right,
                });
                *y_pos += 18.5;
            };

            // Card 3: Collapsible Color Management Card (clickable header triangle ▾ / ▸!)
            if self.insp_show_cm {
            let cm_rows = if self.color_mgmt_collapsed { 0 } else { 7 };
            let cm_card_h = if self.color_mgmt_collapsed { 30.0 } else { 30.0 + cm_rows as f32 * 18.5 + 6.0 };
            let cm_card = RectF::new(card_x, iy, card_w, cm_card_h);
            cmds.push(UiDrawCmd::FillRect { rect: cm_card, color: pal.bg_card, radius: 6.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: cm_card, color: pal.border_subtle, radius: 6.0, stroke_width: 1.0 });
            let mut cy = cm_card.y + 5.0;
            let ref_w = 42.0_f32;
            let ref_btn = RectF::new(cm_card.right() - ref_w - 6.0, cm_card.y + 4.0, ref_w, 22.0);
            let cm_hdr = RectF::new(cm_card.x + 4.0, cm_card.y + 3.0, (ref_btn.x - cm_card.x - 8.0).max(80.0), 24.0);
            if cm_hdr.contains(self.mouse_x, self.mouse_y) {
                cmds.push(UiDrawCmd::FillRect { rect: cm_hdr, color: pal.bg_card_hover, radius: 4.0 });
            }
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(cm_card.x + 8.0, cy, 130.0, 20.0),
                text: format!(
                    "{} {}",
                    if self.color_mgmt_collapsed { "▸" } else { "▾" },
                    self.lang.t("sec_cm")
                ),
                font_size: 12.5,
                color: pal.text_primary,
                bold: false,
                align: TextAlign::Left,
            });
            // Shifted left cleanly to make room for the dedicated right-hand `[刷新]` button!
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new((ref_btn.x - 76.0).max(cm_card.x + 116.0), cy, 70.0, 20.0),
                text: if self.engine.monitor_calibrated() {
                    self.lang.calibrated()
                } else {
                    self.lang.t("cm_default_icc")
                }
                .into(),
                font_size: 11.0,
                color: if self.engine.monitor_calibrated() { pal.badge_green } else { pal.text_secondary },
                bold: false,
                align: TextAlign::Right,
            });
            self.hit_regions.push((cm_hdr, HitAction::ToggleColorMgmtCollapse));

            let ref_hov = ref_btn.contains(self.mouse_x, self.mouse_y);
            cmds.push(UiDrawCmd::FillRect {
                rect: ref_btn,
                color: if ref_hov { pal.accent } else { pal.bg_capsule },
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: ref_btn,
                color: if ref_hov { pal.accent } else { pal.border_strong },
                radius: 5.0,
                stroke_width: 0.9,
            });
            let ref_fg = if ref_hov { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary };
            let ref_ico_r = RectF::new(ref_btn.x + 2.0, ref_btn.y, 13.0, ref_btn.h);
            crate::material_icons::emit_icon(&mut cmds, ref_ico_r, 11.0, ref_fg, crate::material_icons::REFRESH);
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(ref_btn.x + 12.0, ref_btn.y, (ref_btn.w - 13.0).max(18.0), ref_btn.h),
                text: if self.lang.is_zh() { "刷新" } else { "Sync" }.into(),
                font_size: 10.2,
                color: ref_fg,
                bold: false,
                align: TextAlign::Center,
            });
            self.hit_regions.push((ref_btn, HitAction::RefreshColorPipeline));
            cy += 25.0;

            if !self.color_mgmt_collapsed {
            let src_cs = if self.video.player.is_some() {
                if self.video.hdr_mode {
                    if !self.video.hdr_transfer_label.is_empty() {
                        format!("{} · {}", self.video.hdr_transfer_label, self.video.hdr_primaries_label)
                    } else {
                        "HDR (BT.2020 / PQ)".into()
                    }
                } else if self.video.source_is_hdr {
                    if self.lang.is_zh() { "HDR → SDR 映射 (Rec.709)".into() } else { "HDR → SDR (Rec.709)".into() }
                } else {
                    "SDR (Rec.709)".into()
                }
            } else {
                self.active_meta
                    .as_ref()
                    .map(|m| self.lang.localize_meta(&m.icc_label))
                    .unwrap_or_else(|| "-".into())
            };
            let bits_val = self.active_meta.as_ref().map(|m| m.source_bits).unwrap_or(8);
            let out_short = match tel.swapchain {
                jojiu_render::SwapchainCapability::True16BitScRgbHdr => self.lang.t("out_hdr16"),
                jojiu_render::SwapchainCapability::True10BitSdr => self.lang.t("out_10bit"),
                jojiu_render::SwapchainCapability::MacOs16BitEdrDisplayP3 => self.lang.t("out_edr"),
                jojiu_render::SwapchainCapability::BitDepth8Dithered => self.lang.t("out_8dither"),
            };
            let cx = cm_card.x + 8.0;
            let cw_in = cm_card.w - 16.0;
            kv_row(&mut cmds, cx, cw_in, &mut cy, self.lang.source_space(), src_cs, pal.text_primary);
            kv_row(&mut cmds, cx, cw_in, &mut cy, self.lang.display_icc(), self.engine.monitor_name(), pal.text_primary);
            kv_row(&mut cmds, cx, cw_in, &mut cy, self.lang.cmm_engine(), "moxcms 16-bit Float".into(), pal.text_primary);
            kv_row(&mut cmds, cx, cw_in, &mut cy, self.lang.t("cm_bit_pipe"), format!("{bits_val}-bit → {}", self.lang.t("cm_float_lin")), pal.badge_blue);
            kv_row(&mut cmds, cx, cw_in, &mut cy, self.lang.t("cm_output"), out_short.into(), pal.badge_green);
            kv_row(&mut cmds, cx, cw_in, &mut cy, self.lang.t("cm_intent"), "Relative + BPC".into(), pal.text_primary);
            let gpu_engine_label = if cfg!(target_os = "macos") {
                "Metal / CoreGraphics + 65³ 3D LUT"
            } else {
                "D3D11 + 65³ 3D LUT"
            };
            kv_row(&mut cmds, cx, cw_in, &mut cy, self.lang.t("cm_gpu"), gpu_engine_label.into(), pal.badge_green);
            }
            iy += cm_card.h + insp_gap;
            }

            // Card 4: Format-Aware Media / EXIF Parameters Card (Video / 3D / Vector-PDF / Photo-RAW!)
            if self.insp_show_params {
            let is_video_cur = self.video.player.is_some();
            let is_3d_cur = self.model3d.scene.is_some();
            let is_doc_cur = self.active_meta.as_ref().map_or(false, |m| m.is_svg_vector || m.is_pdf_doc);
            let comic_info_cur = self.active_meta.as_ref().and_then(|m| m.comic_info.as_ref());
            let has_ai = self.active_meta.as_ref().and_then(|m| m.ai_meta.as_ref()).is_some();
            let comic_extra_rows = comic_info_cur.map_or(0usize, |ci| {
                let mut n = 0usize;
                if !ci.title.is_empty() { n += 1; }
                if !ci.formatted_series().is_empty() { n += 1; }
                if !ci.primary_creators().is_empty() { n += 1; }
                if !ci.publisher.is_empty() { n += 1; }
                if !ci.release_date().is_empty() { n += 1; }
                if !ci.genre.is_empty() { n += 1; }
                if !ci.tags.is_empty() { n += 1; }
                if !ci.age_rating.is_empty() || !ci.language_iso.is_empty() || !ci.manga.is_empty() { n += 1; }
                if !ci.summary.is_empty() { n += 1; }
                n
            });
            let param_rows_n = if is_video_cur {
                11
            } else if is_3d_cur {
                7
            } else if is_doc_cur {
                7 + comic_extra_rows
            } else {
                21 + if has_ai { 1 } else { 0 }
            };
            let exif_card_h = 30.0 + param_rows_n as f32 * 18.5 + 10.0;
            let exif_card = RectF::new(card_x, iy, card_w, exif_card_h);
            cmds.push(UiDrawCmd::FillRect { rect: exif_card, color: pal.bg_card, radius: 6.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: exif_card, color: pal.border_subtle, radius: 6.0, stroke_width: 1.0 });
            cmds.push(UiDrawCmd::PushClip(exif_card));
            let mut ey = exif_card.y + 8.0;
            let card_title = if is_video_cur {
                self.lang.t("video_params")
            } else if is_3d_cur {
                self.lang.t("model3d_params")
            } else if comic_info_cur.is_some() {
                if self.lang.is_zh() { "漫画信息 (ComicInfo)" } else { "Comic Info (ComicInfo)" }
            } else if is_doc_cur {
                self.lang.t("doc_params")
            } else {
                self.lang.t("exif_params")
            };
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(exif_card.x + 8.0, ey, 175.0, 20.0),
                text: card_title.into(),
                font_size: 12.5,
                color: pal.text_primary,
                bold: false,
                align: TextAlign::Left,
            });
            let detail_btn = RectF::new(exif_card.right() - 80.0, ey - 1.0, 72.0, 22.0);
            cmds.push(UiDrawCmd::FillRect {
                rect: detail_btn,
                color: if detail_btn.contains(self.mouse_x, self.mouse_y) { pal.bg_card_hover } else { pal.bg_capsule },
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect { rect: detail_btn, color: pal.border_strong, radius: 5.0, stroke_width: 1.0 });
            let det_lbl = self.lang.t("full_details").replace(" ↗", "").replace("↗", "");
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(detail_btn.x + 4.0, detail_btn.y, detail_btn.w - 18.0, detail_btn.h),
                text: det_lbl,
                font_size: 11.0,
                color: pal.text_primary,
                bold: false,
                align: TextAlign::Center,
            });
            crate::material_icons::emit_icon(
                &mut cmds,
                RectF::new(detail_btn.right() - 16.0, detail_btn.y, 14.0, detail_btn.h),
                11.5,
                pal.text_secondary,
                crate::material_icons::OPEN_IN_NEW,
            );
            self.hit_regions.push((detail_btn, HitAction::OpenImageInfo));
            ey += 24.0;

            let ex = exif_card.x + 8.0;
            let ew_in = exif_card.w - 16.0;
            let gold = pal.badge_amber;
            let lang = self.lang;
            let vo = |s: &str| -> String {
                if s.is_empty() { "-".into() } else { lang.localize_meta(s) }
            };

            let (fmt_s, bits_s, chroma_s, res_ratio_s, size_time_s, exif_ref) = if let Some(m) = &self.active_meta {
                (
                    lang.localize_meta(&m.format_label),
                    format!("{}-bit", m.source_bits),
                    if m.chroma_label.is_empty() { "-".into() } else { m.chroma_label.clone() },
                    format!("{} × {} · {}", m.width, m.height, format_aspect_ratio(m.width, m.height)),
                    format!("{} · {:.0}ms", format_size(m.file_bytes), m.decode_ms),
                    Some(&m.exif),
                )
            } else {
                ("-".into(), "-".into(), "-".into(), "-".into(), "-".into(), None)
            };

            if is_video_cur {
                let dur = self.video.duration_sec.max(0.0);
                let fps = self.video.fps.max(1.0);
                let mins = (dur as u64) / 60;
                let secs = (dur as u64) % 60;
                let frames = ((dur.fract() * fps).floor() as u64).min(fps as u64);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_fmt"), fmt_s, gold);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_dec"), if self.video.hwdec { if self.video.embedded_gpu { "GPU 零拷贝 (D3D11VA)".into() } else { "libmpv HWDec (D3D11VA)".into() } } else { "libmpv Software".into() }, pal.badge_green);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_res"), res_ratio_s, gold);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_fps"), format!("{fps:.2} fps"), pal.badge_blue);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_dur"), format!("{mins:02}:{secs:02}:{frames:02}"), gold);
                let dr_str = if self.video.hdr_mode {
                    if self.video.source_is_hdr && !self.video.hdr_transfer_label.is_empty() {
                        if self.video.system_hdr_display {
                            format!("{} · {}", self.video.hdr_transfer_label, if lang.is_zh() { "HDR直通" } else { "HDR Passthrough" })
                        } else {
                            format!("{} · {}", self.video.hdr_transfer_label, if lang.is_zh() { "HDR映射" } else { "HDR Mapped" })
                        }
                    } else if lang.is_zh() {
                        "HDR 输出模式".into()
                    } else {
                        "HDR Output".into()
                    }
                } else if self.video.source_is_hdr {
                    if lang.is_zh() {
                        "SDR 输出 (HDR→Rec.709)".into()
                    } else {
                        "SDR Output (HDR→Rec.709)".into()
                    }
                } else {
                    "SDR (Rec.709)".into()
                };
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_dr"), dr_str, if self.video.hdr_mode { gold } else { pal.badge_blue });
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_bits"), bits_s, pal.badge_blue);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_chroma"), chroma_s, pal.badge_green);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_size"), size_time_s, gold);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_state"), if self.video.playing { lang.t("v_playing") } else { lang.t("v_paused") }.into(), pal.text_secondary);
            } else if is_3d_cur {
                let tris = self.model3d.scene.as_ref().map_or(0, |s| s.tri_count());
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_format"), fmt_s, gold);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_3d_tris"), format!("{tris}"), pal.badge_blue);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_3d_rend"), if self.use_gpu_mesh3d { "D3D11 Hardware GPU 3D".into() } else { "Pure Rust 2×SSAA Phong".into() }, pal.badge_green);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_3d_vp"), res_ratio_s, gold);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_3d_wire"), if self.model3d.wireframe { lang.t("status_on") } else { lang.t("status_off") }.into(), pal.text_secondary);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_3d_spin"), if self.model3d.auto_rotate { lang.t("status_on") } else { lang.t("status_off") }.into(), pal.text_secondary);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_size"), size_time_s, gold);
            } else if is_doc_cur {
                let is_svg = self.active_meta.as_ref().map_or(false, |m| m.is_svg_vector);
                let ext_cur = self.active_meta.as_ref().and_then(|m| {
                    m.path.extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase())
                }).unwrap_or_default();
                let is_cad = ext_cur == "dwg" || ext_cur == "dxf";
                let is_pptx = ext_cur == "pptx";
                let is_cbz = ext_cur == "cbz" || ext_cur == "cbr";
                let is_cdr = ext_cur == "cdr";
                let is_eps = ext_cur == "eps" || ext_cur == "ps";
                let doc_eng = if self.active_gpu_cad {
                    if cfg!(target_os = "macos") {
                        "CoreGraphics Hardware CAD"
                    } else {
                        "D3D11 Hardware GPU CAD"
                    }
                } else if self.active_gpu_vector2d {
                    if cfg!(target_os = "macos") {
                        "CoreGraphics GPU Vector (0ms)"
                    } else {
                        "Direct2D 1.1 GPU Vector (0ms)"
                    }
                } else if is_cad {
                    "Native CAD Precision"
                } else if is_cdr && is_svg {
                    "Native CorelDRAW Vector + resvg"
                } else if is_eps && is_svg {
                    "Native PostScript Vector + resvg"
                } else if is_cbz {
                    if ext_cur == "cbr" {
                        "Native Streaming CBR Comic"
                    } else {
                        "Native Streaming CBZ Comic"
                    }
                } else if is_svg {
                    "resvg Exact Floating-UV"
                } else if is_pptx {
                    "Native OOXML + resvg"
                } else {
                    "Native PDF Vector"
                };
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_format"), fmt_s, gold);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_doc_eng"), doc_eng.into(), pal.badge_green);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_doc_pages"), if self.pdf_total_pages > 0 { format!("{} / {}", self.pdf_page + 1, self.pdf_total_pages) } else { "1 / 1".into() }, pal.badge_blue);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_doc_canvas"), res_ratio_s, gold);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_doc_zoom"), if is_cbz { "100% Native Pixel Lossless".into() } else { "100% 0-Mosaic (10000%)".into() }, pal.badge_green);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.source_space(), "sRGB IEC61966-2.1".into(), pal.text_primary);
                kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_v_size"), size_time_s, gold);
                if let Some(ci) = comic_info_cur {
                    let zh = lang.is_zh();
                    if !ci.title.is_empty() {
                        kv_row(&mut cmds, ex, ew_in, &mut ey, if zh { "漫画标题" } else { "Title" }, ci.title.clone(), pal.text_primary);
                    }
                    let series_s = ci.formatted_series();
                    if !series_s.is_empty() {
                        kv_row(&mut cmds, ex, ew_in, &mut ey, if zh { "所属系列" } else { "Series" }, series_s, gold);
                    }
                    let creators_s = ci.primary_creators();
                    if !creators_s.is_empty() {
                        kv_row(&mut cmds, ex, ew_in, &mut ey, if zh { "作者/画师" } else { "Creator" }, creators_s, pal.text_primary);
                    }
                    if !ci.publisher.is_empty() {
                        kv_row(&mut cmds, ex, ew_in, &mut ey, if zh { "出版社" } else { "Publisher" }, ci.publisher.clone(), pal.text_secondary);
                    }
                    let date_s = ci.release_date();
                    if !date_s.is_empty() {
                        kv_row(&mut cmds, ex, ew_in, &mut ey, if zh { "发行日期" } else { "Date" }, date_s, pal.text_secondary);
                    }
                    if !ci.genre.is_empty() {
                        kv_row(&mut cmds, ex, ew_in, &mut ey, if zh { "漫画类型" } else { "Genre" }, ci.genre.join(", "), pal.badge_green);
                    }
                    if !ci.tags.is_empty() {
                        kv_row(&mut cmds, ex, ew_in, &mut ey, if zh { "标签" } else { "Tags" }, ci.tags.join(" · "), pal.badge_blue);
                    }
                    if !ci.age_rating.is_empty() || !ci.language_iso.is_empty() || !ci.manga.is_empty() {
                        let mut parts = Vec::new();
                        if !ci.age_rating.is_empty() { parts.push(ci.age_rating.clone()); }
                        if !ci.language_iso.is_empty() { parts.push(ci.language_iso.to_uppercase()); }
                        if ci.is_rtl_manga() {
                            parts.push(if zh { "右→左日漫" } else { "RTL Manga" }.into());
                        } else if !ci.manga.is_empty() {
                            parts.push(ci.manga.clone());
                        }
                        kv_row(&mut cmds, ex, ew_in, &mut ey, if zh { "分级/方向" } else { "Meta" }, parts.join(" · "), pal.text_secondary);
                    }
                    if !ci.summary.is_empty() {
                        let one_line = ci.summary.replace(['\r', '\n'], " ");
                        kv_row(&mut cmds, ex, ew_in, &mut ey, if zh { "内容简介" } else { "Summary" }, one_line, pal.text_secondary);
                    }
                }
            } else {
            let empty_exif = ExifInfo::default();
            let e = exif_ref.unwrap_or(&empty_exif);

            // Rationalized Studio EXIF Ordering (100% 20-language keys & localized values!):
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_format"), fmt_s, gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_bits"), bits_s, pal.badge_blue);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_chroma"), chroma_s, pal.badge_green);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_res_ratio"), res_ratio_s, gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_size_time"), size_time_s, gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_make"), vo(&e.camera_make), gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_camera"), vo(&e.camera_model), gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_lens"), vo(&e.lens_model), gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_lens_spec"), vo(&e.lens_spec), pal.text_secondary);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_focal"), format!("{} · {}", vo(&e.focal_length), vo(&e.focal_length_35mm)), gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_aperture"), format!("{} · {}", vo(&e.f_number), vo(&e.max_aperture)), gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_shutter"), format!("{} · {}", vo(&e.exposure_time), vo(&e.exposure_bias)), gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_iso"), vo(&e.iso), gold);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_program"), format!("{} · {}", vo(&e.exposure_program), vo(&e.exposure_mode)), pal.text_secondary);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_meter"), vo(&e.metering_wb), pal.text_secondary);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_flash"), vo(&e.flash), pal.text_secondary);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_scene"), format!("{} · {}", vo(&e.scene_capture_type), vo(&e.orientation)), pal.text_secondary);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_con_sat"), format!("{} / {} / {}", vo(&e.contrast), vo(&e.saturation), vo(&e.sharpness)), pal.text_secondary);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_date"), vo(&e.capture_time), pal.text_secondary);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_software"), vo(&e.software), pal.text_secondary);
            kv_row(&mut cmds, ex, ew_in, &mut ey, lang.t("k_serial"), vo(&e.body_serial), pal.text_secondary);
            if let Some(ai) = self.active_meta.as_ref().and_then(|m| m.ai_meta.as_ref()) {
                kv_row(
                    &mut cmds,
                    ex,
                    ew_in,
                    &mut ey,
                    lang.t("k_ai_meta"),
                    format!("{} (↗)", if ai.generator.is_empty() { "Detected" } else { &ai.generator }),
                    pal.badge_green,
                );
            }
            }
            cmds.push(UiDrawCmd::PopClip);
            iy += exif_card.h + insp_gap;
            }

            // Centered Version & Copyright Footer (configurable in Settings!)
            if self.insp_show_footer {
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(card_x, iy, card_w, 16.0),
                text: format!("{} {}", self.lang.app_title(), APP_VERSION),
                font_size: 10.5,
                color: pal.text_muted,
                bold: false,
                align: TextAlign::Center,
            });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(card_x, iy + 16.0, card_w, 16.0),
                text: APP_COPYRIGHT.into(),
                font_size: 10.0,
                color: pal.text_muted,
                bold: false,
                align: TextAlign::Center,
            });
            iy += 36.0;
            }

            // Include top & bottom `pad` plus safety margin so the bottom copyright footer is NEVER clipped!
            let content_h = (iy - start_iy) + pad * 2.0 + 8.0;
            self.inspector_max_scroll = (content_h - insp.h).max(0.0);
            self.inspector_scroll_y = self.inspector_scroll_y.clamp(0.0, self.inspector_max_scroll);
            if self.inspector_max_scroll > 1.0 {
                let track = RectF::new(insp.right() - 7.0, insp.y + 4.0, 5.0, (insp.h - 8.0).max(20.0));
                emit_scrollbar(
                    &mut cmds,
                    track,
                    self.inspector_scroll_y,
                    self.inspector_max_scroll,
                    insp.h,
                    track.contains(self.mouse_x, self.mouse_y),
                );
                self.scroll_tracks.push((ScrollTarget::Inspector, track, self.inspector_max_scroll));
            }
            cmds.push(UiDrawCmd::PopClip);
        }

        // 5b. Interactive 3D Floating Controls HUD & Multi-Page PDF/AI Floating Navigation Pill
        if self.pano_mode == PanoMode::Off {
            let canvas = self.canvas_rect();
            if self.model3d.scene.is_some() {
                for (r, act) in self.model3d.emit_hud(canvas, self.mouse_x, self.mouse_y, pal, self.lang, &mut cmds) {
                    self.hit_regions.push((r, HitAction::Model3d(act)));
                }
            } else if self.pdf_total_pages >= 1 {
                for (r, act) in emit_pdf_nav_pill(
                    canvas,
                    self.pdf_page,
                    self.pdf_total_pages,
                    self.doc_view_mode,
                    self.show_doc_view_menu,
                    self.doc_view_menu_alpha,
                    self.mouse_x,
                    self.mouse_y,
                    pal,
                    self.lang,
                    &mut cmds,
                ) {
                    self.hit_regions.push((r, HitAction::PdfNav(act)));
                }
            }
        }

        // 5c. Premiere Pro (PR)-Style Video Transport & Ruler Timeline Bar (60px tall, sits cleanly above/without filmstrip)
        let status_h_cur = self.status_bar_height();
        let video_h_cur = if self.video.player.is_some() && self.pano_mode == PanoMode::Off { 60.0 } else { 0.0 };
        if video_h_cur > 0.0 {
            let strip_h_below = if self.is_filmstrip_visible() { self.effective_filmstrip_height() } else { 0.0 };
            let vbar = RectF::new(0.0, self.win_h - status_h_cur - strip_h_below - video_h_cur, self.win_w, video_h_cur);
            let canvas_right = self.canvas_rect().right();
            for (r, act) in self.video.emit_bar(vbar, canvas_right, self.mouse_x, self.mouse_y, pal, self.lang, self.video_show_filmstrip, &mut cmds) {
                self.hit_regions.push((r, HitAction::Video(act)));
            }
        }

        // 6. Bottom Filmstrip (smooth fade-in/out + compact 17px filter pills + 1:1 mouse-tracking thin scrollbar!)
        if self.filmstrip_alpha > 0.02 && self.pano_mode == PanoMode::Off && (self.video.player.is_none() || self.video_show_filmstrip) {
            let strip_h = self.effective_filmstrip_height();
            let strip = RectF::new(0.0, self.win_h - status_h_cur - strip_h, self.win_w, strip_h);
            cmds.push(UiDrawCmd::FillRect { rect: strip, color: pal.bg_panel, radius: 0.0 });
            let grip_hit = RectF::new(0.0, strip.y - 5.0, self.win_w, 11.0);
            let grip_active = self.dragging_strip_resize || grip_hit.contains(self.mouse_x, self.mouse_y);
            self.strip_resize_grip = Some(grip_hit);
            cmds.push(UiDrawCmd::Line {
                x0: 0.0,
                y0: strip.y,
                x1: self.win_w,
                y1: strip.y,
                color: if grip_active { pal.accent } else { pal.border_subtle },
                stroke_width: if grip_active { 2.0 } else { 1.0 },
            });
            cmds.push(UiDrawCmd::FillRect {
                rect: RectF::new(self.win_w * 0.5 - 24.0, strip.y + 2.0, 48.0, 2.5),
                color: if grip_active { pal.accent } else { pal.border_strong },
                radius: 1.25,
            });

            // Compact 17px tall filter pills (mutually exclusive: 图片 + RAW + 视频 + 文档/3D == 全部!)
            let total_all = self.entries.len();
            let total_img = self.entries.iter().filter(|e| e.category == MediaCategory::Image && !e.is_doc_or_3d()).count();
            let total_raw = self.entries.iter().filter(|e| e.category == MediaCategory::Raw).count();
            let total_vid = self.entries.iter().filter(|e| e.category == MediaCategory::Video).count();
            let total_doc = self.entries.iter().filter(|e| e.is_doc_or_3d()).count();
            let filters = [
                (FilterCat::All, format!("{} {}", self.lang.t("filter_all"), total_all), 50.0),
                (FilterCat::Photo, format!("{} {}", self.lang.t("filter_photo"), total_img), 50.0),
                (FilterCat::Raw, format!("RAW {}", total_raw), 52.0),
                (FilterCat::Video, format!("{} {}", self.lang.t("filter_video"), total_vid), 52.0),
                (FilterCat::Doc, format!("{} {}", self.lang.t("filter_doc"), total_doc), 62.0),
            ];
            let mut fx = space::SECTION;
            for (cat, lbl, pw) in filters {
                let r = RectF::new(fx, strip.y + space::ITEM_SM, pw, 17.0);
                let active = self.filter_cat == cat;
                cmds.push(UiDrawCmd::FillRect { rect: r, color: if active { pal.accent } else { pal.bg_capsule }, radius: 8.5 });
                cmds.push(UiDrawCmd::StrokeRect { rect: r, color: if active { pal.accent } else { pal.border_strong }, radius: 8.5, stroke_width: 0.9 });
                cmds.push(UiDrawCmd::Text {
                    rect: r,
                    text: lbl,
                    font_size: 10.0,
                    color: if active { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_secondary },
                    bold: active,
                    align: TextAlign::Center,
                });
                self.hit_regions.push((r, HitAction::SetFilter(cat)));
                fx += pw + space::TIGHT;
            }

            // Right-aligned compact filmstrip switches (short, crystal-clear names: `3D自转` · `含子目录` · `仅本次`):
            let mut right_cursor = self.win_w - space::SECTION;
            let mut emit_strip_switch = |label: &str, lbl_w: f32, active: bool, act: HitAction| {
                let tog_r = RectF::new(right_cursor - 30.0, strip.y + space::ITEM_SM + 1.0, 30.0, 15.0);
                cmds.push(UiDrawCmd::FillRect {
                    rect: tog_r,
                    color: if active { pal.accent } else { pal.bg_capsule },
                    radius: 7.5,
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: tog_r,
                    color: if active { pal.accent } else { pal.border_strong },
                    radius: 7.5,
                    stroke_width: 0.9,
                });
                let kx = if active { tog_r.right() - 7.5 } else { tog_r.x + 7.5 };
                cmds.push(UiDrawCmd::Circle {
                    cx: kx,
                    cy: tog_r.y + 7.5,
                    radius: 5.5,
                    fill: Some(ColorF::rgba(1.0, 1.0, 1.0, 1.0)),
                    stroke: None,
                });
                let lbl_r = RectF::new(tog_r.x - space::TIGHT - lbl_w, strip.y + space::ITEM_SM - 1.0, lbl_w, 19.0);
                cmds.push(UiDrawCmd::Text {
                    rect: lbl_r,
                    text: label.into(),
                    font_size: 10.5,
                    color: if active { pal.text_primary } else { pal.text_secondary },
                    bold: false,
                    align: TextAlign::Right,
                });
                self.hit_regions.push((tog_r, act.clone()));
                self.hit_regions.push((lbl_r, act));
                right_cursor = lbl_r.x - 10.0;
            };

            // 1. Far-right: `仅本次` (`Session`)
            emit_strip_switch(
                if zh { "仅本次" } else { "Session" },
                if zh { 40.0 } else { 46.0 },
                self.dropped_only,
                HitAction::ToggleDroppedOnly,
            );

            // 2. Middle: `含子目录` (`Subdirs`) — recursively loads all supported files under root folder!
            emit_strip_switch(
                if zh { "含子目录" } else { "Subdirs" },
                if zh { 48.0 } else { 46.0 },
                self.include_subfolders,
                HitAction::ToggleIncludeSubfolders,
            );

            // 3. Left of Subdirs (3D files only): `3D自转` (`3D Spin`)
            if self.model3d.scene.is_some() {
                emit_strip_switch(
                    if zh { "3D自转" } else { "3D Spin" },
                    if zh { 42.0 } else { 46.0 },
                    self.thumb_3d_auto_rotate,
                    HitAction::ToggleThumb3dAutoRotate,
                );
            }

            let left_edge_x = right_cursor;

            if !self.removed_undo.is_empty()
                && self.last_removed_at.map_or(true, |t| t.elapsed().as_secs() < 20)
            {
                let undo_r = RectF::new(left_edge_x - space::ITEM - 56.0, strip.y + space::ITEM_SM, 56.0, 17.0);
                cmds.push(UiDrawCmd::FillRect { rect: undo_r, color: pal.bg_capsule, radius: 8.5 });
                cmds.push(UiDrawCmd::StrokeRect { rect: undo_r, color: pal.border_strong, radius: 8.5, stroke_width: 0.9 });
                cmds.push(UiDrawCmd::Text {
                    rect: undo_r,
                    text: format!("↶ {}", self.lang.undo()),
                    font_size: 10.0,
                    color: pal.text_primary,
                    bold: false,
                    align: TextAlign::Center,
                });
                self.hit_regions.push((undo_r, HitAction::UndoRemove));
            }

            let (card_w, card_h, card_step) = self.filmstrip_card_metrics();
            let compact_strip = strip_h < 82.0;
            let cards_top = strip.y + if compact_strip { 23.0 } else { space::ITEM_SM + 17.0 + 5.0 };
            let scrollbar_lane = if compact_strip { 9.0_f32 } else { 14.0_f32 };
            let cards_clip = RectF::new(
                space::SECTION,
                cards_top,
                (self.win_w - space::SECTION * 2.0).max(60.0),
                (strip.bottom() - scrollbar_lane - cards_top).max(24.0),
            );
            cmds.push(UiDrawCmd::PushClip(cards_clip));
            if self.filtered_indices.is_empty() {
                // Clean empty-state filmstrip well on cold startup
                let empty_well = RectF::new(cards_clip.x + 2.0, cards_clip.y + 2.0, cards_clip.w - 4.0, (cards_clip.h - 6.0).max(36.0));
                cmds.push(UiDrawCmd::FillRect { rect: empty_well, color: pal.bg_thumb_well, radius: 6.0 });
                cmds.push(UiDrawCmd::StrokeRect { rect: empty_well, color: pal.border_subtle, radius: 6.0, stroke_width: 1.0 });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(
                        empty_well.x + 12.0,
                        empty_well.y + (empty_well.h - 22.0) * 0.5,
                        (empty_well.w - 24.0).max(40.0),
                        22.0,
                    ),
                    text: self.lang.t("strip_empty").into(),
                    font_size: 11.5,
                    color: pal.text_muted,
                    bold: false,
                    align: TextAlign::Center,
                });
            } else {
                let total_strip_w_exact = (self.filtered_indices.len() - 1) as f32 * card_step + card_w;
                let max_sx_clamp = (total_strip_w_exact - cards_clip.w).max(0.0);
                self.filmstrip_scroll_x = self.filmstrip_scroll_x.clamp(0.0, max_sx_clamp);
                let first = (self.filmstrip_scroll_x / card_step).floor().max(0.0) as usize;
                let visible_count = ((cards_clip.w / card_step).ceil() as usize + 2).min(42);
                let end = (first + visible_count).min(self.filtered_indices.len());
                for fpos in first..end {
                    let entry_idx = self.filtered_indices[fpos];
                    let entry = &self.entries[entry_idx];
                    let cx = cards_clip.x + fpos as f32 * card_step - self.filmstrip_scroll_x;
                    let card = RectF::new(cx, cards_clip.y + 1.0, card_w, card_h);
                    let primary_sel = self.selected_entry == Some(entry_idx);
                    let multi_sel = self.selected_entries.contains(&entry_idx);
                    let selected = primary_sel || multi_sel;
                    let hovered = card.contains(self.mouse_x, self.mouse_y);
                    cmds.push(UiDrawCmd::FillRect {
                        rect: card,
                        color: if primary_sel {
                            pal.accent
                        } else if multi_sel {
                            ColorF::from_u8(48, 108, 194, 235)
                        } else if hovered {
                            pal.bg_card_hover
                        } else {
                            pal.bg_card
                        },
                        radius: 5.0,
                    });

                    let show_card_hdr = card_h >= 44.0;
                    let slot = if show_card_hdr {
                        RectF::new(card.x + 2.0, card.y + 16.0, card.w - 4.0, (card.h - 18.0).max(16.0))
                    } else {
                        // Lightroom ultra-compact mode: hide top header bar so 100% of height shows crisp photo!
                        RectF::new(card.x + 2.0, card.y + 2.0, card.w - 4.0, (card.h - 4.0).max(16.0))
                    };
                    cmds.push(UiDrawCmd::FillRect { rect: slot, color: pal.bg_thumb_well, radius: 3.0 });
                    if self.loaded_thumb_set.contains(&entry_idx) {
                        let (tw, th) = self.thumb_dims.get(&entry_idx).copied().unwrap_or((16, 9));
                        let s = (slot.w / tw.max(1) as f32).min(slot.h / th.max(1) as f32);
                        let dw = (tw as f32 * s).max(1.0);
                        let dh = (th as f32 * s).max(1.0);
                        let fit_rect = RectF::new(
                            slot.x + (slot.w - dw) * 0.5,
                            slot.y + (slot.h - dh) * 0.5,
                            dw,
                            dh,
                        );
                        cmds.push(UiDrawCmd::ThumbBitmap {
                            rect: fit_rect,
                            thumb_id: THUMB_ID_STRIP_BASE + entry_idx as u64,
                            radius: 2.0,
                        });
                    }
                    if show_card_hdr {
                        cmds.push(UiDrawCmd::Text {
                            rect: RectF::new(card.x + 4.0, card.y + 1.0, (card.w * 0.45).max(30.0), 15.0),
                            text: if selected { format!("✓ {}", entry_idx + 1) } else { format!("{}", entry_idx + 1) },
                            font_size: 10.0,
                            color: if selected { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_muted },
                            bold: selected,
                            align: TextAlign::Left,
                        });
                        cmds.push(UiDrawCmd::Text {
                            rect: RectF::new(card.right() - 40.0, card.y + 1.0, 36.0, 15.0),
                            text: entry.ext_upper.clone(),
                            font_size: 10.0,
                            color: if selected { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_secondary },
                            bold: false,
                            align: TextAlign::Right,
                        });
                    }
                    cmds.push(UiDrawCmd::StrokeRect {
                        rect: card,
                        color: if primary_sel {
                            ColorF::rgba(1.0, 1.0, 1.0, 0.94)
                        } else if multi_sel {
                            ColorF::from_u8(120, 190, 255, 240)
                        } else {
                            pal.border_subtle
                        },
                        radius: 5.0,
                        stroke_width: if selected { 1.6 } else { 1.0 },
                    });
                    self.hit_regions.push((card, HitAction::SelectEntry(entry_idx)));
                    self.strip_card_rects.push((card, entry_idx));
                }
            }
            cmds.push(UiDrawCmd::PopClip);

            // Thin 4px non-obstructing horizontal scrollbar with 1:1 mouse thumb tracking!
            let total_strip_w = if self.filtered_indices.is_empty() {
                0.0
            } else {
                (self.filtered_indices.len() - 1) as f32 * card_step + card_w
            };
            let max_sx = (total_strip_w - cards_clip.w).max(0.0);
            if max_sx > 1.0 {
                // Strictly centered inside the dedicated bottom lane below `cards_clip` (ZERO overlap!)
                let track_h = if compact_strip { 3.0 } else { 4.0 };
                let track = RectF::new(
                    space::SECTION,
                    strip.bottom() - (scrollbar_lane + track_h) * 0.5,
                    (self.win_w - space::SECTION * 2.0).max(60.0),
                    track_h,
                );
                let hov = self.dragging_strip_scroll
                    || RectF::new(track.x, track.y - 6.0, track.w, track.h + 12.0).contains(self.mouse_x, self.mouse_y);
                cmds.push(UiDrawCmd::FillRect {
                    rect: track,
                    color: ColorF::from_u8(255, 255, 255, if hov { 42 } else { 22 }),
                    radius: 2.0,
                });
                let ratio = (cards_clip.w / total_strip_w.max(1.0)).clamp(0.06, 0.94);
                let thumb_w = (track.w * ratio).clamp(36.0, (track.w - 16.0).max(36.0));
                let frac = (self.filmstrip_scroll_x / max_sx).clamp(0.0, 1.0);
                let thumb_x = track.x + frac * (track.w - thumb_w);
                cmds.push(UiDrawCmd::FillRect {
                    rect: RectF::new(thumb_x, track.y, thumb_w, track.h),
                    color: if hov { pal.accent } else { ColorF::from_u8(172, 182, 200, 185) },
                    radius: 2.0,
                });
                self.strip_scroll_track = Some((track, thumb_x, thumb_w, max_sx));
            }
        }

        // 7. Bottom Status Bar + Bottom-Left Micro Triangle (▾/▴) Hide/Show Toggle!
        // Outer edges aligned strictly to `space::SECTION` (12px) on both left & right!
        if self.status_bar_alpha > 0.02 {
            let sb = RectF::new(0.0, self.win_h - 26.0, self.win_w, 26.0);
            cmds.push(UiDrawCmd::FillRect { rect: sb, color: pal.bg_toolbar, radius: 0.0 });
            cmds.push(UiDrawCmd::Line { x0: 0.0, y0: sb.y, x1: self.win_w, y1: sb.y, color: pal.border_subtle, stroke_width: 1.0 });

            // Bottom-left micro triangle button: visible triangle left edge aligns cleanly with `space::SECTION` (12px)
            let sb_btn = RectF::new(space::SECTION - 4.0, sb.y + 4.0, 16.0, 18.0);
            let sb_hov = sb_btn.contains(self.mouse_x, self.mouse_y);
            if sb_hov {
                cmds.push(UiDrawCmd::FillRect { rect: sb_btn, color: pal.bg_card_hover, radius: 4.0 });
            }
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![(sb_btn.x + 4.0, sb_btn.y + 7.0), (sb_btn.x + 11.0, sb_btn.y + 7.0), (sb_btn.x + 7.5, sb_btn.y + 11.5)],
                color: if sb_hov { pal.accent } else { pal.text_muted },
            });
            self.hit_regions.push((sb_btn, HitAction::ToggleStatusBar));

            // Right: localized Rating label + 5-Star Rating bar ending strictly at `win_w - space::SECTION` (12px)
            let star_w = 18.0;
            let star_step = 19.0;
            let stars_total_w = star_step * 4.0 + star_w; // 94px
            let stars_x = self.win_w - space::SECTION - stars_total_w;
            let rating_lbl_w = 54.0;
            let rating_lbl_x = stars_x - space::ITEM_SM - rating_lbl_w;

            let status_text = if let Some(err) = &self.error_banner {
                format!("⚠ {err}")
            } else if let Some(lbl) = &self.loading_label {
                format!("⏳ {lbl}")
            } else if let Some(m) = &self.active_meta {
                let idx_str = self
                    .selected_entry
                    .map(|i| format!("{}/{}", i + 1, self.entries.len()))
                    .unwrap_or_else(|| "1/1".into());
                let name = m.path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let mp = (m.width as f64 * m.height as f64) / 1_000_000.0;
                let cam_part = if !m.exif.camera_model.is_empty() && m.exif.camera_model != "-" {
                    format!(" · {}", m.exif.camera_model)
                } else {
                    String::new()
                };
                let chroma_part = if !m.chroma_label.is_empty() && m.chroma_label != "-" {
                    format!(" · {}", m.chroma_label)
                } else {
                    String::new()
                };
                format!(
                    "{idx_str}  {name} · {} · {}-bit{chroma_part} · {}×{} ({:.1} MP) · {} · {:.0}ms · {}{cam_part} · RAM {:.1} MB",
                    self.lang.localize_meta(&m.format_label),
                    m.source_bits,
                    m.width,
                    m.height,
                    mp,
                    format_size(m.file_bytes),
                    m.decode_ms,
                    self.lang.localize_meta(&m.icc_label),
                    tel.private_working_set_mb
                )
            } else {
                format!(
                    "{} {} · {} · RAM {:.1} MB",
                    self.lang.app_title(),
                    APP_VERSION,
                    tel.gpu_name,
                    tel.private_working_set_mb
                )
            };
            let status_x = sb_btn.right() + space::TIGHT;
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(status_x, sb.y + 3.0, (rating_lbl_x - space::SECTION - status_x).max(120.0), 20.0),
                text: status_text,
                font_size: 11.0,
                color: if self.error_banner.is_some() { pal.badge_amber } else { pal.text_secondary },
                bold: false,
                align: TextAlign::Left,
            });

            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(rating_lbl_x, sb.y + 3.0, rating_lbl_w, 20.0),
                text: self.lang.t("rating").into(),
                font_size: 11.0,
                color: pal.text_muted,
                bold: false,
                align: TextAlign::Right,
            });
            let cur_rating = self.selected_entry.and_then(|i| self.entries.get(i)).map_or(0, |e| e.rating);
            for star in 1..=5u8 {
                let r = RectF::new(stars_x + (star - 1) as f32 * star_step, sb.y + 2.0, star_w, 22.0);
                crate::material_icons::emit_icon(
                    &mut cmds,
                    r,
                    14.5,
                    if star <= cur_rating { pal.badge_amber } else { pal.text_muted },
                    if star <= cur_rating { crate::material_icons::STAR } else { crate::material_icons::STAR_BORDER },
                );
                self.hit_regions.push((r, HitAction::SetRating(star)));
            }
        } else if self.status_tab_alpha > 0.02 {
            // Bottom-left corner micro triangle tab appears ONLY when mouse enters the corner hot-zone!
            let ta = self.status_tab_alpha.clamp(0.0, 1.0);
            let sta = |col: ColorF| ColorF::rgba(col.r, col.g, col.b, col.a * ta);
            let sb_tab = RectF::new(space::SECTION - 2.0, self.win_h - 12.0, 20.0, 12.0);
            let hov = sb_tab.contains(self.mouse_x, self.mouse_y);
            cmds.push(UiDrawCmd::FillRect {
                rect: sb_tab,
                color: sta(if hov { pal.accent } else { ColorF::from_u8(28, 32, 40, 205) }),
                radius: 3.0,
            });
            cmds.push(UiDrawCmd::FillPolygon {
                points: vec![(sb_tab.x + 10.0, sb_tab.y + 3.0), (sb_tab.x + 14.5, sb_tab.y + 8.5), (sb_tab.x + 5.5, sb_tab.y + 8.5)],
                color: sta(ColorF::rgba(1.0, 1.0, 1.0, if hov { 1.0 } else { 0.85 })),
            });
            self.hit_regions.push((RectF::new(0.0, self.win_h - 18.0, 34.0, 18.0), HitAction::ToggleStatusBar));
        }

        // 8. Narrowed Smooth Fade-In/Out Dropdown Popups (LR Fit=100% 6%..10000% Zoom + 96px Panorama + False Color!)
        if self.zoom_menu_alpha > 0.02 && !self.toolbar_collapsed {
            let a = self.zoom_menu_alpha;
            let scale_a = |col: ColorF| ColorF::rgba(col.r, col.g, col.b, col.a * a);
            let zoom_presets: &[Option<(&str, f32)>] = &[
                Some(("6%", 0.06)),
                Some(("12%", 0.12)),
                Some(("25%", 0.25)),
                Some(("33%", 0.33)),
                Some(("50%", 0.50)),
                Some(("66%", 0.66)),
                None,
                Some(("100%", 1.00)),
                None,
                Some(("200%", 2.00)),
                Some(("400%", 4.00)),
                Some(("800%", 8.00)),
                Some(("1600%", 16.00)),
                Some(("3200%", 32.00)),
                Some(("6400%", 64.00)),
                Some(("10000%", 100.00)),
            ];
            let mw = 76.0;
            let row_h = 22.0;
            let sep_h = 8.0;
            let total_h: f32 = 8.0 + zoom_presets.iter().map(|it| if it.is_some() { row_h } else { sep_h }).sum::<f32>();
            let menu = RectF::new(zoom_btn_x, 44.0, mw, total_h);
            cmds.push(UiDrawCmd::FillRect { rect: menu, color: scale_a(pal.bg_panel), radius: 8.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: menu, color: scale_a(pal.border_strong), radius: 8.0, stroke_width: 1.0 });
            let cur_rel = self.rel_zoom();
            let mut zy = menu.y + 4.0;
            for item in zoom_presets {
                match item {
                    Some((lbl, ratio)) => {
                        let r = RectF::new(menu.x + 4.0, zy, mw - 8.0, row_h);
                        let is_cur = (cur_rel - *ratio).abs() < (*ratio * 0.04).max(0.02);
                        let hov = r.contains(self.mouse_x, self.mouse_y);
                        if is_cur || hov {
                            cmds.push(UiDrawCmd::FillRect {
                                rect: r,
                                color: scale_a(if is_cur { pal.accent } else { pal.bg_card_hover }),
                                radius: 5.0,
                            });
                        }
                        cmds.push(UiDrawCmd::Text {
                            rect: r,
                            text: (*lbl).into(),
                            font_size: 11.5,
                            color: scale_a(if is_cur { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }),
                            bold: is_cur || (*ratio - 1.0).abs() < 0.01,
                            align: TextAlign::Center,
                        });
                        if self.show_zoom_menu {
                            self.hit_regions.push((r, HitAction::SetZoomRel(*ratio)));
                        }
                        zy += row_h;
                    }
                    None => {
                        cmds.push(UiDrawCmd::Line {
                            x0: menu.x + 8.0,
                            y0: zy + 3.5,
                            x1: menu.right() - 8.0,
                            y1: zy + 3.5,
                            color: scale_a(pal.border_strong),
                            stroke_width: 1.0,
                        });
                        zy += sep_h;
                    }
                }
            }
        }
        if self.pano_menu_alpha > 0.02 && !self.toolbar_collapsed {
            let items: &[(&str, HitAction)] = &[
                (self.lang.t("pano_off"), HitAction::SetPanoMode(PanoMode::Off)),
                (PanoCoverage::Deg180.menu_label(self.lang), HitAction::SetPanoCoverage(PanoCoverage::Deg180)),
                (PanoCoverage::Deg270.menu_label(self.lang), HitAction::SetPanoCoverage(PanoCoverage::Deg270)),
                (PanoCoverage::Deg360.menu_label(self.lang), HitAction::SetPanoCoverage(PanoCoverage::Deg360)),
                (PanoCoverage::Deg720.menu_label(self.lang), HitAction::SetPanoCoverage(PanoCoverage::Deg720)),
            ];
            self.emit_dropdown(pano_btn_x, 44.0, 102.0, self.pano_menu_alpha, items, pal, &mut cmds);
        }
        if self.fc_menu_alpha > 0.02 {
            if let Some(anc) = fc_dropdown_anchor {
                let items: Vec<(&str, HitAction)> = [
                    FalseColorMode::Off,
                    FalseColorMode::IreLuma,
                    FalseColorMode::MaxChannel,
                    FalseColorMode::RgbAverage,
                    FalseColorMode::Zebra95,
                ]
                .into_iter()
                .map(|m| (false_color_label(m, self.lang), HitAction::SetFalseColor(m)))
                .collect();
                self.emit_dropdown(anc.x, anc.bottom() + 2.0, anc.w, self.fc_menu_alpha, &items, pal, &mut cmds);
            }
        }
        // Draggable Fade-In/Out Settings Modal & Other Modals (rendered in-canvas only when NOT using detached Win32 popup!)
        if !self.use_detached_modals {
            if self.settings_alpha > 0.02 {
                self.emit_settings_modal(pal, false, &mut cmds);
            }

            // 9. Modals (Image Info 2-Col / F1 Shortcuts / About / OSS Notices + interactive scrollbar tracks)
            if self.show_image_info {
                let mut dhits = Vec::new();
                self.image_info_max_scroll = emit_image_info_modal(
                    self.win_w,
                    self.win_h,
                    self.image_info_scroll_y,
                    false,
                    self.active_meta.as_ref(),
                    self.raw_sensor_mode,
                    pal,
                    self.lang,
                    &mut cmds,
                    &mut dhits,
                );
                for (r, a) in dhits {
                    self.hit_regions.push((r, HitAction::Dialog(a)));
                }
                if self.image_info_max_scroll > 1.0 {
                    let mw = 740.0_f32.min(self.win_w - 48.0);
                    let mh = 590.0_f32.min(self.win_h - 48.0);
                    let mx = (self.win_w - mw) * 0.5;
                    let my = (self.win_h - mh) * 0.5;
                    let track = RectF::new(mx + mw - 23.0, my + 56.0, 8.0, (mh - 114.0).max(20.0));
                    self.scroll_tracks.push((ScrollTarget::ImageInfo, track, self.image_info_max_scroll));
                }
            } else if self.show_shortcuts {
                let mut dhits = Vec::new();
                emit_shortcuts_modal(self.win_w, self.win_h, false, pal, self.lang, &mut cmds, &mut dhits);
                for (r, a) in dhits {
                    self.hit_regions.push((r, HitAction::Dialog(a)));
                }
            } else if self.show_assoc_guide {
                let mut dhits = Vec::new();
                emit_assoc_guide_modal(self.win_w, self.win_h, false, pal, self.lang, &mut cmds, &mut dhits);
                for (r, a) in dhits {
                    self.hit_regions.push((r, HitAction::Dialog(a)));
                }
            } else if self.show_about {
                let mut mhits = Vec::new();
                let (max_s, sb_opt) = emit_about_modal(
                    self.win_w,
                    self.win_h,
                    self.about_desc_scroll_y,
                    false,
                    pal,
                    self.lang,
                    &mut cmds,
                    &mut mhits,
                );
                self.about_desc_max_scroll = max_s;
                for (r, a) in mhits {
                    self.hit_regions.push((r, HitAction::Modal(a)));
                }
                if let Some(track) = sb_opt {
                    self.scroll_tracks.push((ScrollTarget::AboutDesc, track, max_s));
                }
            } else if self.show_oss_notices {
                let mut mhits = Vec::new();
                self.oss_max_scroll =
                    emit_oss_modal(self.win_w, self.win_h, self.oss_scroll_y, false, pal, self.lang, &mut cmds, &mut mhits);
                for (r, a) in mhits {
                    self.hit_regions.push((r, HitAction::Modal(a)));
                }
                if self.oss_max_scroll > 1.0 {
                    let mw = 840.0_f32.min(self.win_w - 48.0);
                    let mh = (self.win_h - 64.0).clamp(400.0, 680.0);
                    let mx = (self.win_w - mw) * 0.5;
                    let my = (self.win_h - mh) * 0.5;
                    let track = RectF::new(mx + mw - 24.0, my + 60.0, 8.0, (mh - 122.0).max(20.0));
                    self.scroll_tracks.push((ScrollTarget::OssNotices, track, self.oss_max_scroll));
                }
            }
        }

        // 9b. Native Right-Click Context Menu Overlay with smooth fade-in/out (topmost Z-layer!)
        if self.context_menu_alpha > 0.02 {
            if let Some(menu) = self.context_menu.as_ref().or(self.last_context_menu.as_ref()) {
                for (r, act) in emit_context_menu(
                    menu,
                    self.win_w,
                    self.win_h,
                    self.mouse_x,
                    self.mouse_y,
                    self.context_menu_alpha,
                    pal,
                    self.lang,
                    &mut cmds,
                ) {
                    if self.context_menu.is_some() {
                        self.hit_regions.push((r, HitAction::Context(act)));
                    }
                }
            }
        }

        // 10. Floating top-center Toast notification (obeys global fade in/out toggle!)
        if let Some((msg, t0)) = &self.toast {
            let el = t0.elapsed().as_secs_f32();
            let ta = if !self.global_fade_enabled {
                1.0
            } else if el < 0.15 {
                (el / 0.15).clamp(0.0, 1.0)
            } else if el > 2.70 {
                ((3.0 - el) / 0.30).clamp(0.0, 1.0)
            } else {
                1.0
            };
            if ta > 0.01 {
                let sta = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * ta);
                let tw = 280.0_f32.min(self.win_w - 40.0);
                let tr = RectF::new((self.win_w - tw) * 0.5, 54.0, tw, 30.0);
                cmds.push(UiDrawCmd::FillRect { rect: tr, color: sta(ColorF::from_u8(24, 30, 38, 232)), radius: 15.0 });
                cmds.push(UiDrawCmd::StrokeRect { rect: tr, color: sta(pal.badge_green), radius: 15.0, stroke_width: 1.0 });
                cmds.push(UiDrawCmd::Text {
                    rect: tr,
                    text: msg.clone(),
                    font_size: 12.0,
                    color: sta(pal.badge_green),
                    bold: true,
                    align: TextAlign::Center,
                });
            }
        }

        cmds
    }

    fn emit_settings_modal(
        &mut self,
        pal: ViewerPalette,
        detached: bool,
        cmds: &mut Vec<UiDrawCmd>,
    ) {
        // Strict Spatial Hierarchy (Outer -> Inner):
        // Modal outer edges & col gap = OUTER (16px) > Group gaps = SECTION (12px) >
        // Card inner pad = CARD_PAD (10px) > Sibling rows/cols = ITEM_SM (6px) >
        // Label-to-control proximity = TIGHT (4px) > Segmented bevel = MICRO (2px).
        let a = if detached { 1.0 } else { self.settings_alpha.clamp(0.0, 1.0) };
        let sa = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * a);
        let hdr_h = 44.0;
        let content_h = 398.0; // Exact audited flush height of both columns!
        let (mx, my, mw, mh, rad) = if detached {
            (0.0, 0.0, self.win_w, self.win_h, 0.0)
        } else {
            let mw = (self.win_w - 48.0).clamp(540.0, 660.0);
            let mh = (hdr_h + space::OUTER * 2.0 + content_h).min((self.win_h - 32.0).max(420.0));
            let base_x = ((self.win_w - mw) * 0.5).max(space::SECTION);
            let base_y = ((self.win_h - mh) * 0.5).max(space::SECTION);
            let mx = (base_x + self.settings_offset_x).clamp(space::ITEM, (self.win_w - mw - space::ITEM).max(space::ITEM));
            let my = (base_y + self.settings_offset_y).clamp(space::ITEM, (self.win_h - mh - space::ITEM).max(space::ITEM));
            (mx, my, mw, mh, 12.0)
        };
        let card = RectF::new(mx, my, mw, mh);

        if !detached {
            // Full-window backdrop (clicking outside closes the draggable settings modal)
            let backdrop = RectF::new(0.0, 0.0, self.win_w, self.win_h);
            cmds.push(UiDrawCmd::FillRect {
                rect: backdrop,
                color: ColorF::rgba(0.0, 0.0, 0.0, 0.48 * a),
                radius: 0.0,
            });
            if self.show_app_menu {
                self.hit_regions.push((backdrop, HitAction::ToggleAppMenu));
            }
        }

        // Modal card surface (absorbs blank clicks inside card)
        cmds.push(UiDrawCmd::FillRect { rect: card, color: sa(pal.bg_panel), radius: rad });
        cmds.push(UiDrawCmd::StrokeRect { rect: card, color: sa(pal.border_strong), radius: rad, stroke_width: 1.2 });
        if self.show_app_menu {
            self.hit_regions.push((card, HitAction::NoOp));
        }

        // Draggable Header Bar: exact `space::OUTER` (16px) left/right visible edges!
        self.settings_drag_rect = Some(RectF::new(mx, my, mw - space::OUTER - 32.0, hdr_h));
        let gear_r = RectF::new(mx + space::OUTER - 2.0, my + (hdr_h - 24.0) * 0.5, 24.0, 24.0);
        draw_gear_icon(cmds, gear_r, sa(pal.accent));
        let close_r = RectF::new(mx + mw - space::OUTER - 26.0, my + (hdr_h - 26.0) * 0.5, 26.0, 26.0);
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(gear_r.right() + space::ITEM_SM, my + (hdr_h - 26.0) * 0.5, (close_r.x - gear_r.right() - space::ITEM_SM * 2.0).max(120.0), 26.0),
            text: self.lang.t("settings_title").into(),
            font_size: 14.0,
            color: sa(pal.text_primary),
            bold: true,
            align: TextAlign::Left,
        });
        let close_hov = close_r.contains(self.mouse_x, self.mouse_y);
        cmds.push(UiDrawCmd::FillRect {
            rect: close_r,
            color: sa(if close_hov { ColorF::from_u8(205, 58, 58, 220) } else { pal.bg_capsule }),
            radius: 13.0,
        });
        crate::material_icons::emit_icon(
            cmds,
            close_r,
            15.0,
            sa(if close_hov { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }),
            crate::material_icons::CLOSE,
        );
        if self.show_app_menu {
            self.hit_regions.push((close_r, HitAction::ToggleAppMenu));
        }
        cmds.push(UiDrawCmd::Line {
            x0: mx + space::OUTER,
            y0: my + hdr_h,
            x1: mx + mw - space::OUTER,
            y1: my + hdr_h,
            color: sa(pal.border_subtle),
            stroke_width: 1.0,
        });

        let body = RectF::new(
            mx + space::OUTER,
            my + hdr_h + space::OUTER,
            mw - space::OUTER * 2.0,
            mh - hdr_h - space::OUTER * 2.0,
        );
        let col_gap = space::OUTER;
        let left_w = ((body.w - col_gap) * 0.50).floor();
        let right_x = body.x + left_w + col_gap;
        let right_w = body.w - left_w - col_gap;

        cmds.push(UiDrawCmd::Line {
            x0: body.x + left_w + col_gap * 0.5,
            y0: body.y,
            x1: body.x + left_w + col_gap * 0.5,
            y1: body.bottom(),
            color: sa(pal.border_subtle),
            stroke_width: 1.0,
        });

        // ── LEFT COLUMN (388px exact): Canvas BG (74) + 12 + Appearance (74) + 12 + Layout/Scale (106) + 12 + Info/Quit (98) ──
        let mut ly = body.y;
        let lx = body.x;
        let m_x = self.mouse_x;
        let m_y = self.mouse_y;
        let interactive = self.show_app_menu;

        // Group 1: Canvas Background (16 + 4 + 24 + 6 + 24 = 74px)
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(lx, ly, left_w, 16.0),
            text: self.lang.t("canvas_bg").into(),
            font_size: 11.0,
            color: sa(pal.text_muted),
            bold: true,
            align: TextAlign::Left,
        });
        ly += 16.0 + space::TIGHT;
        let sw_gap = space::ITEM_SM;
        let sw_w = (left_w - sw_gap * 2.0) / 3.0;
        let sw_h = 24.0;
        for (idx, preset) in CanvasBgPreset::ALL.into_iter().enumerate() {
            let col = (idx % 3) as f32;
            let row = (idx / 3) as f32;
            let rr = RectF::new(lx + col * (sw_w + sw_gap), ly + row * (sw_h + sw_gap), sw_w, sw_h);
            let active = self.canvas_bg == preset;
            cmds.push(UiDrawCmd::FillRect {
                rect: rr,
                color: sa(if active { pal.accent } else if rr.contains(m_x, m_y) { pal.bg_card_hover } else { pal.bg_card }),
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: rr,
                color: sa(if active { pal.accent } else { pal.border_subtle }),
                radius: 5.0,
                stroke_width: 1.0,
            });
            cmds.push(UiDrawCmd::Circle {
                cx: rr.x + 11.0,
                cy: rr.y + rr.h * 0.5,
                radius: 5.5,
                fill: Some(sa(preset.swatch_color())),
                stroke: Some((sa(if active { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.border_strong }), 1.0)),
            });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(rr.x + 20.0, rr.y, rr.w - 23.0, rr.h),
                text: preset.label(self.lang).into(),
                font_size: 10.5,
                color: sa(if active { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }),
                bold: active,
                align: TextAlign::Left,
            });
            if interactive {
                self.hit_regions.push((rr, HitAction::SetCanvasBg(preset)));
            }
        }
        ly += sw_h * 2.0 + sw_gap + space::SECTION;

        // Group 2: UI Appearance (16 + 4 + 26 + 6 + 22 = 74px)
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(lx, ly, left_w, 16.0),
            text: self.lang.t("ui_appearance").into(),
            font_size: 11.0,
            color: sa(pal.text_muted),
            bold: true,
            align: TextAlign::Left,
        });
        ly += 16.0 + space::TIGHT;
        let seg_r = RectF::new(lx, ly, left_w, 26.0);
        cmds.push(UiDrawCmd::FillRect { rect: seg_r, color: sa(pal.bg_card), radius: 6.0 });
        cmds.push(UiDrawCmd::StrokeRect { rect: seg_r, color: sa(pal.border_strong), radius: 6.0, stroke_width: 1.0 });
        let seg_in = seg_r.inset(space::MICRO, space::MICRO);
        let seg_w = seg_in.w / 3.0;
        for (idx, m) in UiAppearance::ALL.into_iter().enumerate() {
            let lbl = match m {
                UiAppearance::System => self.lang.t("theme_sys"),
                UiAppearance::Dark => self.lang.t("theme_dark"),
                UiAppearance::Light => self.lang.t("theme_light"),
            };
            let cell = RectF::new(seg_in.x + idx as f32 * seg_w, seg_in.y, seg_w, seg_in.h);
            let act = self.appearance == m;
            if act || cell.contains(m_x, m_y) {
                cmds.push(UiDrawCmd::FillRect {
                    rect: cell,
                    color: sa(if act { pal.accent } else { pal.bg_card_hover }),
                    radius: 4.0,
                });
            }
            cmds.push(UiDrawCmd::Text {
                rect: cell,
                text: lbl.into(),
                font_size: 11.0,
                color: sa(if act { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }),
                bold: act,
                align: TextAlign::Center,
            });
            if interactive {
                self.hit_regions.push((cell, HitAction::SetAppearance(m)));
            }
        }
        ly += seg_r.h + space::ITEM_SM;

        let draw_pill = |cmds: &mut Vec<UiDrawCmd>, row: RectF, on: bool| {
            let tog = RectF::new(row.right() - 34.0, row.y + (row.h - 15.0) * 0.5, 30.0, 15.0);
            cmds.push(UiDrawCmd::FillRect {
                rect: tog,
                color: sa(if on { pal.accent } else { pal.bg_capsule }),
                radius: 7.5,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: tog,
                color: sa(if on { pal.accent } else { pal.border_strong }),
                radius: 7.5,
                stroke_width: 0.9,
            });
            let kx = if on { tog.right() - 7.5 } else { tog.x + 7.5 };
            cmds.push(UiDrawCmd::Circle {
                cx: kx,
                cy: tog.y + 7.5,
                radius: 5.5,
                fill: Some(sa(ColorF::rgba(1.0, 1.0, 1.0, 1.0))),
                stroke: None,
            });
        };

        let hc_r = RectF::new(lx, ly, left_w, 22.0);
        if hc_r.contains(m_x, m_y) {
            cmds.push(UiDrawCmd::FillRect { rect: hc_r, color: sa(pal.bg_card_hover), radius: 5.0 });
        }
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(hc_r.x + space::TIGHT, hc_r.y, (hc_r.w - 42.0).max(60.0), hc_r.h),
            text: self.lang.t("high_contrast").into(),
            font_size: 11.5,
            color: sa(pal.text_primary),
            bold: false,
            align: TextAlign::Left,
        });
        draw_pill(cmds, hc_r, self.high_contrast);
        if interactive {
            self.hit_regions.push((hc_r, HitAction::ToggleHighContrast));
        }
        ly += hc_r.h + space::SECTION;

        // Group 3: Panel Layout & Scale (16 + 4 + 26 + 6 + 22 + 6 + 26 = 106px)
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(lx, ly, left_w, 16.0),
            text: self.lang.t("layout_scale").into(),
            font_size: 11.0,
            color: sa(pal.text_muted),
            bold: true,
            align: TextAlign::Left,
        });
        ly += 16.0 + space::TIGHT;
        let half_w = (left_w - space::ITEM_SM) * 0.5;
        let layout_btns = [
            (
                RectF::new(lx, ly, half_w, 26.0),
                format!("{} {}", if self.show_inspector { "✓" } else { " " }, self.lang.t("inspector_key")),
                self.show_inspector,
                HitAction::ToggleInspector,
            ),
            (
                RectF::new(lx + half_w + space::ITEM_SM, ly, half_w, 26.0),
                format!("{} {}", if self.show_filmstrip { "✓" } else { " " }, self.lang.t("filmstrip_key")),
                self.show_filmstrip,
                HitAction::ToggleFilmstrip,
            ),
        ];
        for (br, lbl, act, hit) in layout_btns {
            cmds.push(UiDrawCmd::FillRect {
                rect: br,
                color: sa(if act { pal.accent } else if br.contains(m_x, m_y) { pal.bg_card_hover } else { pal.bg_card }),
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect { rect: br, color: sa(if act { pal.accent } else { pal.border_subtle }), radius: 5.0, stroke_width: 1.0 });
            cmds.push(UiDrawCmd::Text {
                rect: br,
                text: lbl,
                font_size: 11.0,
                color: sa(if act { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }),
                bold: act,
                align: TextAlign::Center,
            });
            if interactive {
                self.hit_regions.push((br, hit));
            }
        }
        ly += 26.0 + space::ITEM_SM;

        let sk_r = RectF::new(lx, ly, left_w, 22.0);
        if sk_r.contains(m_x, m_y) {
            cmds.push(UiDrawCmd::FillRect { rect: sk_r, color: sa(pal.bg_card_hover), radius: 5.0 });
        }
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(sk_r.x + space::TIGHT, sk_r.y, (sk_r.w - 42.0).max(60.0), sk_r.h),
            text: self.lang.t("single_key").into(),
            font_size: 11.5,
            color: sa(pal.text_primary),
            bold: false,
            align: TextAlign::Left,
        });
        draw_pill(cmds, sk_r, self.single_key_shortcuts);
        if interactive {
            self.hit_regions.push((sk_r, HitAction::ToggleSingleKeyShortcuts));
        }
        ly += sk_r.h + space::ITEM_SM;

        let sc_row = RectF::new(lx, ly, left_w, 26.0);
        cmds.push(UiDrawCmd::FillRect { rect: sc_row, color: sa(pal.bg_card), radius: 5.0 });
        cmds.push(UiDrawCmd::StrokeRect { rect: sc_row, color: sa(pal.border_strong), radius: 5.0, stroke_width: 1.0 });
        let sc_in = sc_row.inset(space::MICRO, space::MICRO);
        let sc_w = sc_in.w / 4.0;
        for (idx, (lbl, val)) in [("100%", 1.0f32), ("125%", 1.25), ("150%", 1.5), ("200%", 2.0)].into_iter().enumerate() {
            let cell = RectF::new(sc_in.x + idx as f32 * sc_w, sc_in.y, sc_w, sc_in.h);
            let act = (self.ui_scale - val).abs() < 0.05;
            if act || cell.contains(m_x, m_y) {
                cmds.push(UiDrawCmd::FillRect { rect: cell, color: sa(if act { pal.accent } else { pal.bg_card_hover }), radius: 4.0 });
            }
            cmds.push(UiDrawCmd::Text {
                rect: cell,
                text: lbl.into(),
                font_size: 10.5,
                color: sa(if act { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }),
                bold: act,
                align: TextAlign::Center,
            });
            if interactive {
                self.hit_regions.push((cell, HitAction::SetUiScale(val)));
            }
        }
        ly += sc_row.h + space::SECTION;

        // Group 4: Info Modals 2x2 (26 + 6 + 26 = 58px) + SECTION (12px) + Quit (28px) = 98px (flush with body.bottom()!)
        let info_btns: [(&str, HitAction); 4] = [
            (self.lang.t("sec_params"), HitAction::OpenImageInfo),
            (self.lang.shortcuts_guide(), HitAction::OpenShortcuts),
            (self.lang.about_app(), HitAction::OpenAbout),
            (self.lang.oss_notices(), HitAction::OpenOssNotices),
        ];
        for (idx, (lbl, hit)) in info_btns.into_iter().enumerate() {
            let col = (idx % 2) as f32;
            let row = (idx / 2) as f32;
            let br = RectF::new(lx + col * (half_w + space::ITEM_SM), ly + row * (26.0 + space::ITEM_SM), half_w, 26.0);
            cmds.push(UiDrawCmd::FillRect {
                rect: br,
                color: sa(if br.contains(m_x, m_y) { pal.bg_card_hover } else { pal.bg_card }),
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect { rect: br, color: sa(pal.border_subtle), radius: 5.0, stroke_width: 1.0 });
            cmds.push(UiDrawCmd::Text {
                rect: br.inset(space::TIGHT, 0.0),
                text: lbl.into(),
                font_size: 10.8,
                color: sa(pal.text_primary),
                bold: false,
                align: TextAlign::Center,
            });
            if interactive {
                self.hit_regions.push((br, hit));
            }
        }

        let quit_r = RectF::new(lx, body.bottom() - 28.0, left_w, 28.0);
        let qhov = quit_r.contains(m_x, m_y);
        cmds.push(UiDrawCmd::FillRect {
            rect: quit_r,
            color: sa(if qhov { ColorF::from_u8(190, 52, 52, 230) } else { ColorF::from_u8(140, 42, 42, 115) }),
            radius: 6.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: quit_r,
            color: sa(ColorF::from_u8(215, 78, 78, 185)),
            radius: 6.0,
            stroke_width: 1.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: quit_r,
            text: self.lang.t("quit_hotkey").into(),
            font_size: 11.2,
            color: sa(ColorF::rgba(1.0, 1.0, 1.0, 0.96)),
            bold: true,
            align: TextAlign::Center,
        });
        if interactive {
            self.hit_regions.push((quit_r, HitAction::QuitApp));
        }

        // ── RIGHT COLUMN (388px exact, flush with Left Column!): Language (50) + 12 + Assoc (92) + 12 + Inspector Sections (222) ──
        let mut ry = body.y;

        // 1. Collapsible 20-Language Selector (16 + 4 + 30 = 50px)
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(right_x, ry, right_w, 16.0),
            text: self.lang.t("lang_section").into(),
            font_size: 11.0,
            color: sa(pal.text_muted),
            bold: true,
            align: TextAlign::Left,
        });
        ry += 16.0 + space::TIGHT;
        let lang_drop_r = RectF::new(right_x, ry, right_w, 30.0);
        cmds.push(UiDrawCmd::FillRect {
            rect: lang_drop_r,
            color: sa(if self.settings_lang_open || lang_drop_r.contains(m_x, m_y) { pal.bg_card_hover } else { pal.bg_card }),
            radius: 6.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: lang_drop_r,
            color: sa(if self.settings_lang_open { pal.accent } else { pal.border_strong }),
            radius: 6.0,
            stroke_width: 1.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(lang_drop_r.x + space::CARD_PAD, lang_drop_r.y, lang_drop_r.w - 64.0, lang_drop_r.h),
            text: self.lang.display_name().into(),
            font_size: 12.0,
            color: sa(pal.text_primary),
            bold: true,
            align: TextAlign::Left,
        });
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(lang_drop_r.right() - 52.0, lang_drop_r.y, 26.0, lang_drop_r.h),
            text: self.lang.code_badge().into(),
            font_size: 10.0,
            color: sa(pal.badge_blue),
            bold: true,
            align: TextAlign::Right,
        });
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(lang_drop_r.right() - space::CARD_PAD - 14.0, lang_drop_r.y, 14.0, lang_drop_r.h),
            text: if self.settings_lang_open { "▴" } else { "▾" }.into(),
            font_size: 11.0,
            color: sa(pal.text_secondary),
            bold: false,
            align: TextAlign::Center,
        });
        if interactive {
            self.hit_regions.push((lang_drop_r, HitAction::ToggleSettingsLangDrop));
        }
        ry += lang_drop_r.h + space::SECTION;

        // 2. Category System File Association Card (6 UI boxes in clean 3×2 grid: Global + Note + 4 Categories!)
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(right_x, ry, right_w, 16.0),
            text: self.lang.t("assoc_section").into(),
            font_size: 11.0,
            color: sa(pal.text_muted),
            bold: true,
            align: TextAlign::Left,
        });
        ry += 16.0 + space::TIGHT;
        let all_assoc = self.assoc_images && self.assoc_raw && self.assoc_video && self.assoc_docs_3d;
        let any_assoc = self.assoc_images || self.assoc_raw || self.assoc_video || self.assoc_docs_3d;
        let assoc_card = RectF::new(right_x, ry, right_w, space::CARD_PAD * 2.0 + 76.0);
        cmds.push(UiDrawCmd::FillRect { rect: assoc_card, color: sa(pal.bg_card), radius: 8.0 });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: assoc_card,
            color: sa(if any_assoc { pal.badge_green } else { pal.border_subtle }),
            radius: 8.0,
            stroke_width: 1.0,
        });
        {
            use crate::dialogs::AssocCategory;
            let zh = self.lang.is_zh();
            let gap = 5.0;
            let cell_w = ((assoc_card.w - space::CARD_PAD * 2.0 - gap) * 0.5).max(80.0);
            let cell_h = 22.0;
            let row_step = cell_h + 5.0;

            // Box 1 (Row 0, Col 0): Global Master Switch (`全局关联`)
            let r_all = RectF::new(assoc_card.x + space::CARD_PAD, assoc_card.y + space::CARD_PAD, cell_w, cell_h);
            cmds.push(UiDrawCmd::FillRect {
                rect: r_all,
                color: sa(if all_assoc {
                    pal.accent
                } else if r_all.contains(m_x, m_y) {
                    pal.bg_card_hover
                } else {
                    pal.bg_capsule
                }),
                radius: 6.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: r_all,
                color: sa(if all_assoc { pal.accent } else { pal.border_strong }),
                radius: 6.0,
                stroke_width: 0.9,
            });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(r_all.x + 8.0, r_all.y, (r_all.w - 42.0).max(40.0), r_all.h),
                text: (if zh { "全局关联" } else { "All Formats" }).into(),
                font_size: 10.6,
                color: sa(if all_assoc { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }),
                bold: true,
                align: TextAlign::Left,
            });
            draw_pill(cmds, r_all, all_assoc);
            if interactive {
                self.hit_regions.push((r_all, HitAction::ToggleImageAssoc));
            }

            // Box 2 (Row 0, Col 1): Clickable Format Association Guide button (`ⓘ 关联与格式说明`)
            let r_note = RectF::new(r_all.right() + gap, r_all.y, cell_w, cell_h);
            let note_hov = r_note.contains(m_x, m_y);
            let guide_blue = if pal.bg_panel.r < 0.5 {
                ColorF::from_u8(122, 190, 255, 255)
            } else {
                pal.accent
            };
            cmds.push(UiDrawCmd::FillRect {
                rect: r_note,
                color: sa(if note_hov { pal.bg_card_hover } else { pal.bg_capsule }),
                radius: 6.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: r_note,
                color: sa(if note_hov { guide_blue } else { pal.border_strong }),
                radius: 6.0,
                stroke_width: 0.9,
            });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(r_note.x + 4.0, r_note.y, (r_note.w - 8.0).max(40.0), r_note.h),
                text: (if zh { "ⓘ 关联与格式说明" } else { "ⓘ Format Guide" }).into(),
                font_size: 10.2,
                color: sa(if note_hov { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { guide_blue }),
                bold: true,
                align: TextAlign::Center,
            });
            if interactive {
                self.hit_regions.push((r_note, HitAction::OpenAssocGuide));
            }

            // Boxes 3–6 (Rows 1–2): 4 Independent Category Toggles
            let cats: [(&str, bool, AssocCategory); 4] = [
                (if zh { "常规图片" } else { "Images" }, self.assoc_images, AssocCategory::Images),
                (if zh { "相机 RAW" } else { "RAW" }, self.assoc_raw, AssocCategory::Raw),
                (if zh { "视频媒体" } else { "Video" }, self.assoc_video, AssocCategory::Video),
                (if zh { "文档/3D" } else { "Docs/3D" }, self.assoc_docs_3d, AssocCategory::Docs3d),
            ];
            for (ci, (lbl, on, cat)) in cats.into_iter().enumerate() {
                let col = (ci % 2) as f32;
                let row = (ci / 2 + 1) as f32;
                let cr = RectF::new(
                    assoc_card.x + space::CARD_PAD + col * (cell_w + gap),
                    assoc_card.y + space::CARD_PAD + row * row_step,
                    cell_w,
                    cell_h,
                );
                cmds.push(UiDrawCmd::FillRect {
                    rect: cr,
                    color: sa(if on {
                        ColorF::from_u8(36, 118, 68, 210)
                    } else if cr.contains(m_x, m_y) {
                        pal.bg_card_hover
                    } else {
                        pal.bg_capsule
                    }),
                    radius: 6.0,
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: cr,
                    color: sa(if on { pal.badge_green } else { pal.border_strong }),
                    radius: 6.0,
                    stroke_width: 0.9,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(cr.x + 8.0, cr.y, (cr.w - 42.0).max(40.0), cr.h),
                    text: lbl.into(),
                    font_size: 10.6,
                    color: sa(if on { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }),
                    bold: on,
                    align: TextAlign::Left,
                });
                draw_pill(cmds, cr, on);
                if interactive {
                    self.hit_regions.push((cr, HitAction::ToggleAssocCategory(cat)));
                }
            }
        }
        ry += assoc_card.h + space::SECTION;

        // 3. Feature Toggles Card (`功能显示开/关`, incl. RAM / Slideshow / 3D Auto-Rotate / Global Fade!)
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(right_x, ry, right_w, 16.0),
            text: if self.lang.is_zh() { "功能显示开/关" } else { "Feature Toggles" }.into(),
            font_size: 11.0,
            color: sa(pal.text_muted),
            bold: true,
            align: TextAlign::Left,
        });
        ry += 16.0 + space::TIGHT;
        let sec_card_h = (body.bottom() - ry).max(198.0);
        let sec_card = RectF::new(right_x, ry, right_w, sec_card_h);
        cmds.push(UiDrawCmd::FillRect { rect: sec_card, color: sa(pal.bg_card), radius: 8.0 });
        cmds.push(UiDrawCmd::StrokeRect { rect: sec_card, color: sa(pal.border_subtle), radius: 8.0, stroke_width: 1.0 });
        let sec_items: [(&str, bool, HitAction); 9] = [
            (self.lang.t("sec_scope"), self.insp_show_scope, HitAction::ToggleInspSection(0)),
            (self.lang.t("sec_fc"), self.insp_show_fc, HitAction::ToggleInspSection(1)),
            (self.lang.t("sec_cm"), self.insp_show_cm, HitAction::ToggleInspSection(2)),
            (self.lang.t("sec_params"), self.insp_show_params, HitAction::ToggleInspSection(3)),
            (self.lang.t("sec_footer"), self.insp_show_footer, HitAction::ToggleInspSection(4)),
            (
                if self.lang.is_zh() { "顶部栏显示内存占用 (RAM)" } else { "Top-Bar RAM Monitor" },
                self.show_top_ram,
                HitAction::ToggleShowTopRam,
            ),
            (
                if self.lang.is_zh() { "顶部栏显示幻灯片控件" } else { "Top-Bar Slideshow Control" },
                self.show_top_slideshow,
                HitAction::ToggleShowTopSlideshow,
            ),
            (
                if self.lang.is_zh() { "3D 模型缩略图自转" } else { "3D Thumbnail Auto-Rotate" },
                self.thumb_3d_auto_rotate,
                HitAction::ToggleThumb3dAutoRotate,
            ),
            (
                if self.lang.is_zh() { "软件淡入淡出效果" } else { "Global Fade In / Out" },
                self.global_fade_enabled,
                HitAction::ToggleGlobalFade,
            ),
        ];
        let sec_inner_h = (sec_card.h - space::CARD_PAD * 2.0).max(182.0);
        let sec_row_gap = 2.0_f32;
        let sec_row_h = ((sec_inner_h - sec_row_gap * 8.0) / 9.0).max(18.0);
        for (idx, (lbl, on, act)) in sec_items.into_iter().enumerate() {
            let rr = RectF::new(
                sec_card.x + space::CARD_PAD,
                sec_card.y + space::CARD_PAD + idx as f32 * (sec_row_h + sec_row_gap),
                sec_card.w - space::CARD_PAD * 2.0,
                sec_row_h,
            );
            if rr.contains(m_x, m_y) {
                cmds.push(UiDrawCmd::FillRect { rect: rr, color: sa(pal.bg_card_hover), radius: 5.0 });
            }
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(rr.x + space::ITEM_SM, rr.y, (rr.w - 44.0).max(80.0), rr.h),
                text: lbl.into(),
                font_size: 11.2,
                color: sa(if on { pal.text_primary } else { pal.text_muted }),
                bold: false,
                align: TextAlign::Left,
            });
            draw_pill(cmds, rr, on);
            if interactive {
                self.hit_regions.push((rr, act));
            }
        }

        // Collapsible Floating 20-Language Popover (exact `space::ITEM` (8px) pad on all 4 edges, `space::TIGHT` (4px) cell gap!)
        if self.settings_lang_alpha > 0.02 {
            let la = (self.settings_lang_alpha * a).clamp(0.0, 1.0);
            let sla = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * la);
            let pop_pad = space::ITEM;
            let cell_gap = space::TIGHT;
            let cell_h = 22.0;
            let pop_w = right_w.max(276.0);
            let pop_h = 10.0 * cell_h + 9.0 * cell_gap + pop_pad * 2.0;
            let pop_r = RectF::new(lang_drop_r.x, lang_drop_r.bottom() + space::TIGHT, pop_w, pop_h);
            cmds.push(UiDrawCmd::FillRect { rect: pop_r, color: sla(pal.bg_panel), radius: 8.0 });
            cmds.push(UiDrawCmd::StrokeRect { rect: pop_r, color: sla(pal.accent), radius: 8.0, stroke_width: 1.2 });
            if interactive && self.settings_lang_open {
                self.hit_regions.push((pop_r, HitAction::NoOp));
            }
            let cell_w = (pop_w - pop_pad * 2.0 - cell_gap) * 0.5;
            for (i, lang) in AppLang::ALL.into_iter().enumerate() {
                let col = (i % 2) as f32;
                let row = (i / 2) as f32;
                let rr = RectF::new(
                    pop_r.x + pop_pad + col * (cell_w + cell_gap),
                    pop_r.y + pop_pad + row * (cell_h + cell_gap),
                    cell_w,
                    cell_h,
                );
                let act = self.lang == lang;
                cmds.push(UiDrawCmd::FillRect {
                    rect: rr,
                    color: sla(if act { pal.accent } else if rr.contains(m_x, m_y) { pal.bg_card_hover } else { pal.bg_card }),
                    radius: 4.0,
                });
                let name = lang.display_name();
                let fsz = if name.chars().count() > 13 { 10.0 } else { 11.0 };
                let ty = rr.y + (rr.h - 17.0) * 0.5;
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(rr.x + space::ITEM_SM, ty, (rr.w - 30.0).max(28.0), 17.0),
                    text: name.into(),
                    font_size: fsz,
                    color: sla(if act { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary }),
                    bold: act,
                    align: TextAlign::Left,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(rr.right() - 25.0, ty, 19.0, 17.0),
                    text: lang.code_badge().into(),
                    font_size: 9.2,
                    color: sla(if act { ColorF::rgba(1.0, 1.0, 1.0, 0.85) } else { pal.text_muted }),
                    bold: false,
                    align: TextAlign::Right,
                });
                if interactive && self.settings_lang_open {
                    self.hit_regions.push((rr, HitAction::SetLang(lang)));
                }
            }
        }
    }

    fn emit_dropdown(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        alpha: f32,
        items: &[(&str, HitAction)],
        pal: ViewerPalette,
        cmds: &mut Vec<UiDrawCmd>,
    ) {
        let a = alpha.clamp(0.0, 1.0);
        let sa = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * a);
        let row_h = 26.0;
        let menu = RectF::new(x, y, w, items.len() as f32 * row_h + 8.0);
        cmds.push(UiDrawCmd::FillRect { rect: menu, color: sa(pal.bg_panel), radius: 8.0 });
        cmds.push(UiDrawCmd::StrokeRect { rect: menu, color: sa(pal.border_strong), radius: 8.0, stroke_width: 1.0 });
        for (i, (lbl, act)) in items.iter().enumerate() {
            let r = RectF::new(x + 4.0, y + 4.0 + i as f32 * row_h, w - 8.0, row_h);
            if r.contains(self.mouse_x, self.mouse_y) {
                cmds.push(UiDrawCmd::FillRect { rect: r, color: sa(pal.bg_card_hover), radius: 5.0 });
            }
            cmds.push(UiDrawCmd::Text {
                rect: r.inset(6.0, 0.0),
                text: (*lbl).into(),
                font_size: 11.5,
                color: sa(pal.text_primary),
                bold: false,
                align: TextAlign::Left,
            });
            if a > 0.25 {
                self.hit_regions.push((r, act.clone()));
            }
        }
    }
}

pub fn format_size(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_aspect_ratio(w: u32, h: u32) -> String {
    if w == 0 || h == 0 {
        return "-".into();
    }
    let ratio = w as f64 / h as f64;
    let common: [(f64, &str); 10] = [
        (1.0, "1:1"),
        (1.5, "3:2"),
        (2.0 / 3.0, "2:3"),
        (4.0 / 3.0, "4:3"),
        (0.75, "3:4"),
        (16.0 / 9.0, "16:9"),
        (9.0 / 16.0, "9:16"),
        (16.0 / 10.0, "16:10"),
        (21.0 / 9.0, "21:9"),
        (2.0, "2:1"),
    ];
    for (r, lbl) in common {
        if (ratio - r).abs() < 0.035 {
            return format!("{lbl} ({ratio:.2})");
        }
    }
    format!("{ratio:.2}:1")
}

fn false_color_label(mode: FalseColorMode, lang: AppLang) -> &'static str {
    match mode {
        FalseColorMode::Off => lang.t("fc_off"),
        FalseColorMode::IreLuma => lang.t("fc_arri"),
        FalseColorMode::MaxChannel => lang.t("fc_red"),
        FalseColorMode::RgbAverage => lang.t("fc_sony"),
        FalseColorMode::Zebra95 => lang.t("fc_zebra95"),
        FalseColorMode::ClippingOnly => lang.t("fc_clipping"),
    }
}

/// Fast iterative folder scanner with zero redundant per-file `stat` syscalls
/// (`DirEntry::file_type()` reads directly from Windows `FindNextFileW` enumeration buffer!)
/// plus instant streaming callback on the first supported file and cooperative cancellation.
fn collect_supported_files_streaming<C, F>(
    root: &Path,
    recursive: bool,
    max_files: usize,
    is_cancelled: C,
    mut on_found: F,
) -> Vec<PathBuf>
where
    C: Fn() -> bool,
    F: FnMut(&Path),
{
    let mut out = Vec::new();
    let mut stack = VecDeque::new();
    stack.push_back(root.to_path_buf());
    while let Some(dir) = stack.pop_front() {
        if is_cancelled() {
            return Vec::new();
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            if is_cancelled() {
                return Vec::new();
            }
            let p = entry.path();
            if let Ok(ft) = entry.file_type() {
                if ft.is_dir() && recursive {
                    let name = entry.file_name();
                    let ns = name.to_string_lossy();
                    if !ns.starts_with('.')
                        && !ns.starts_with('$')
                        && !ns.eq_ignore_ascii_case("System Volume Information")
                        && !ns.eq_ignore_ascii_case("node_modules")
                    {
                        stack.push_back(p);
                    }
                } else if ft.is_file() && jojiu_codec::io::is_supported_extension(&p) {
                    on_found(&p);
                    out.push(p);
                    if out.len() >= max_files {
                        break;
                    }
                }
            }
        }
        if out.len() >= max_files {
            break;
        }
    }
    if is_cancelled() {
        return Vec::new();
    }
    out.sort_by(|a, b| {
        let pa = a.parent().and_then(|s| s.to_str()).unwrap_or("");
        let pb = b.parent().and_then(|s| s.to_str()).unwrap_or("");
        match jojiu_codec::natural_cmp(pa, pb) {
            std::cmp::Ordering::Equal => {
                let na = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
                let nb = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
                jojiu_codec::natural_cmp(na, nb)
            }
            ord => ord,
        }
    });
    out
}

fn collect_supported_files(root: &Path, recursive: bool, max_files: usize) -> Vec<PathBuf> {
    collect_supported_files_streaming(root, recursive, max_files, || false, |_| {})
}

/// Official Google Material Icons (`folder_open`, Apache-2.0).
fn draw_folder_icon(cmds: &mut Vec<UiDrawCmd>, r: RectF, col: ColorF) {
    crate::material_icons::emit_icon(cmds, r, 17.0, col, crate::material_icons::FOLDER_OPEN);
}

/// Official Google Material Icons (`dock_to_bottom`, Apache-2.0).
fn draw_filmstrip_icon(cmds: &mut Vec<UiDrawCmd>, r: RectF, col: ColorF) {
    crate::material_icons::emit_icon(cmds, r, 16.5, col, crate::material_icons::DOCK_BOTTOM);
}

/// Official Google Material Icons (`dock_to_right`, Apache-2.0).
fn draw_inspector_icon(cmds: &mut Vec<UiDrawCmd>, r: RectF, col: ColorF) {
    crate::material_icons::emit_icon(cmds, r, 16.5, col, crate::material_icons::DOCK_RIGHT);
}

/// Official Google Material Icons (`rotate_left` / `rotate_right`, Apache-2.0).
fn draw_rotate_icon(cmds: &mut Vec<UiDrawCmd>, r: RectF, cw: bool, col: ColorF) {
    crate::material_icons::emit_icon(
        cmds,
        r,
        16.5,
        col,
        if cw { crate::material_icons::ROTATE_RIGHT } else { crate::material_icons::ROTATE_LEFT },
    );
}

/// Official Google Material Icons (`flip` horizontal / vertical, Apache-2.0).
fn draw_flip_icon(cmds: &mut Vec<UiDrawCmd>, r: RectF, horizontal: bool, col: ColorF) {
    crate::material_icons::emit_icon(
        cmds,
        r,
        16.0,
        col,
        if horizontal { crate::material_icons::FLIP_H } else { crate::material_icons::FLIP_V },
    );
}

/// Official Google Material Icons (`settings`, Apache-2.0).
fn draw_gear_icon(cmds: &mut Vec<UiDrawCmd>, r: RectF, col: ColorF) {
    crate::material_icons::emit_icon(cmds, r, 16.5, col, crate::material_icons::SETTINGS);
}

fn read_ai_meta_lightweight(path: &Path, ext: &str) -> Option<AiGenMetadata> {
    if !matches!(ext, "png" | "jpg" | "jpeg" | "webp") {
        return None;
    }
    let mut f = std::fs::File::open(path).ok()?;
    use std::io::Read;
    let mut buf = vec![0u8; 262_144];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    extract_ai_metadata(&buf)
}

fn make_nav_thumb_rgba8(frame: &FrameImage, max_edge: u32) -> (u32, u32, Vec<u8>) {
    let w = frame.width.max(1);
    let h = frame.height.max(1);
    let scale = (max_edge as f32 / w.max(h) as f32).min(1.0);
    let tw = ((w as f32 * scale).round() as u32).max(1);
    let th = ((h as f32 * scale).round() as u32).max(1);
    let mut out = vec![0u8; (tw * th * 4) as usize];
    for dy in 0..th {
        let sy = ((dy as f32 / th as f32) * h as f32).min((h - 1) as f32) as u32;
        for dx in 0..tw {
            let sx = ((dx as f32 / tw as f32) * w as f32).min((w - 1) as f32) as u32;
            let si = ((sy * w + sx) * 4) as usize;
            let di = ((dy * tw + dx) * 4) as usize;
            match &frame.pixels {
                PixelBuffer::Rgba8(v) => {
                    out[di..di + 4].copy_from_slice(&v[si..si + 4]);
                }
                PixelBuffer::Rgba16(v) => {
                    out[di] = (v[si] >> 8) as u8;
                    out[di + 1] = (v[si + 1] >> 8) as u8;
                    out[di + 2] = (v[si + 2] >> 8) as u8;
                    out[di + 3] = (v[si + 3] >> 8) as u8;
                }
                PixelBuffer::RgbaF32(v) => {
                    out[di] = (v[si].clamp(0.0, 1.0) * 255.0) as u8;
                    out[di + 1] = (v[si + 1].clamp(0.0, 1.0) * 255.0) as u8;
                    out[di + 2] = (v[si + 2].clamp(0.0, 1.0) * 255.0) as u8;
                    out[di + 3] = (v[si + 3].clamp(0.0, 1.0) * 255.0) as u8;
                }
            }
        }
    }
    (tw, th, out)
}

fn compute_scope_from_rgba(rgba: &[u8], w: u32, h: u32) -> ScopeData {
    ScopeData::compute_ex(rgba, w, h, true)
}

/// Ultra-fast (< 0.1 ms) header-only chroma subsampling detection (`4:4:4` / `4:2:2` / `4:2:0`)
/// for JPEG, WebP, HEIF/AVIF, TIFF, Camera RAW, PNG, SVG, PDF, PPTX, DWG/DXF.
fn detect_chroma_for_path(path: &Path) -> String {
    use std::io::Read;
    let mut head = [0u8; 65536];
    let n = std::fs::File::open(path)
        .ok()
        .and_then(|mut f| f.read(&mut head).ok())
        .unwrap_or(0);
    jojiu_codec::image_dec::detect_image_chroma_subsampling(path, &head[..n]).to_string()
}

/// Fast O(1) PNG IHDR header peek: returns `true` ONLY when uncompressed pixel footprint exceeds 96 MB
/// (truly gigantic > 4900×4900 PNGs), so normal 2K–4K PNGs open instantly without blocking on NVMe tile writes!
fn png_decoded_bytes_over_24mb(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut hdr = [0u8; 33];
    if f.read_exact(&mut hdr).is_err() {
        return false;
    }
    if &hdr[0..8] != b"\x89PNG\r\n\x1A\n" || &hdr[12..16] != b"IHDR" {
        return false;
    }
    let w = u32::from_be_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]) as u64;
    let h = u32::from_be_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]) as u64;
    let bit_depth = hdr[24];
    let bpp: u64 = if bit_depth > 8 { 8 } else { 4 };
    w.saturating_mul(h).saturating_mul(bpp) > 96 * 1024 * 1024
}

fn transfer_to_gpu_payload(t: jojiu_codec::raw_dec::RawGpuSensorTransfer) -> (RawSensorGpuPayload, (u32, u32, Vec<u8>), u32, u32) {
    let mut flags = (t.exif_orientation & 15) << 4;
    if t.wide_gamut_linear {
        flags |= 2;
    }
    if t.is_float {
        flags |= 4;
    }
    if t.dji_highlight_rolloff {
        flags |= 8;
    }
    let uniform = RawDemosaicGpuUniform {
        src_rect: [t.raw_w, t.raw_h, t.crop_x, t.crop_y],
        out_cfg: [t.out_w, t.out_h, t.cfa_packed, flags],
        black_levels: t.black_levels,
        inv_ranges: t.inv_ranges,
        wb_gains: t.wb_gains,
        ccm_row0: t.ccm_row0,
        ccm_row1: t.ccm_row1,
        ccm_row2: t.ccm_row2,
        lens_gain: [0.0; 4],
        band_cfg: [0; 4],
    };
    let pixels = if let Some(u) = t.pixels_u16 {
        RawSensorPixels::U16(u)
    } else {
        RawSensorPixels::F32(t.pixels_f32.unwrap_or_default())
    };
    let payload = RawSensorGpuPayload {
        raw_w: t.raw_w,
        raw_h: t.raw_h,
        out_w: t.out_w,
        out_h: t.out_h,
        exif_orientation: t.exif_orientation,
        sensor_bits: t.sensor_bits,
        wide_gamut_linear: t.wide_gamut_linear,
        uniform,
        pixels,
    };
    (payload, t.nav_rgba, t.oriented_w, t.oriented_h)
}

fn bake_cached_color_tx(
    engine: &JojiuEngine,
    lut_keys: &Mutex<HashSet<u64>>,
    cs: ColorSpaceTag,
    icc: Option<&[u8]>,
    wide_gamut_hdr: bool,
) -> GpuColorTransform {
    engine.bake_gpu_color_transform_cached(
        cs,
        icc,
        wide_gamut_hdr,
        wide_gamut_hdr,
        |k| lut_keys.lock().map_or(false, |s| s.contains(&k)),
    )
}

/// Core background decode orchestrator:
/// - Giant JPG (> 8 MB) & High-Pixel PNG (decoded > 24 MB): fast overview + 256-row streaming lossless `TilePyramid`.
/// - Bayer RAW & 32F HDR DNG (`raw_sensor_mode = true`): Stage-1 instant (< 25 ms) preview -> Stage-2 zero-copy
///   single-channel `R16_UNORM`/`R32_FLOAT` GPU Compute RCD demosaic (`75%` less PCIe & `0` CPU RGBA16 alloc!).
/// - Giant PSB / BigTIFF / SVG: fast overview + 1:1 viewport ROI / live vector re-rasterization on zoom.
/// Single-Open Unified File Header: opens the file handle ONCE (eliminating 5–6 redundant
/// `CreateFileW` / HDD seeks / Windows Defender scans per photo!) to extract file size,
/// chroma subsampling, PNG dimensions/bit-depth, JPEG ICC/orientation, and AI prompt metadata.
struct OpenedMediaHeader {
    file_bytes: u64,
    head: Vec<u8>,
}

impl OpenedMediaHeader {
    fn read_once(path: &Path) -> Self {
        use std::io::Read;
        let Ok(mut f) = std::fs::File::open(path) else {
            return Self { file_bytes: 0, head: Vec::new() };
        };
        let file_bytes = f.metadata().map(|m| m.len()).unwrap_or(0);
        let to_read = (file_bytes as usize).min(262_144);
        let mut head = vec![0u8; to_read];
        let mut got = 0usize;
        while got < to_read {
            match f.read(&mut head[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        head.truncate(got);
        Self { file_bytes, head }
    }

    fn png_uncompressed_bytes(&self) -> Option<(u32, u32, u8, u64)> {
        if self.head.len() < 25
            || &self.head[0..8] != b"\x89PNG\r\n\x1A\n"
            || &self.head[12..16] != b"IHDR"
        {
            return None;
        }
        let w = u32::from_be_bytes([self.head[16], self.head[17], self.head[18], self.head[19]]);
        let h = u32::from_be_bytes([self.head[20], self.head[21], self.head[22], self.head[23]]);
        let bit_depth = self.head[24];
        let bpp: u64 = if bit_depth > 8 { 8 } else { 4 };
        Some((w, h, bit_depth, (w as u64).saturating_mul(h as u64).saturating_mul(bpp)))
    }
}

#[allow(clippy::too_many_arguments)]
fn run_decode_job(
    engine: &JojiuEngine,
    gen_ref: &AtomicU64,
    lut_keys: &Mutex<HashSet<u64>>,
    io_gate: &(Mutex<bool>, Condvar),
    wake_ref: &WakeCallbackSlot,
    is_hdd: bool,
    gen: u64,
    path: &Path,
    raw_sensor_mode: bool,
    wide_gamut_hdr: bool,
    rapid_preview: bool,
    force_full_res: bool,
    pdf_page: u32,
    doc_continuous: bool,
    tx: &mpsc::Sender<DecodeResultMsg>,
    sent: &AtomicBool,
) {
    let t0 = Instant::now();
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let opened = OpenedMediaHeader::read_once(path);
    let file_bytes = opened.file_bytes;
    let chroma_label =
        jojiu_codec::image_dec::detect_image_chroma_subsampling(path, &opened.head).to_string();
    let is_raw = matches!(
        ext.as_str(),
        "dng" | "arw" | "cr2" | "cr3" | "crw" | "nef" | "nrw" | "raf" | "orf" | "rw2"
            | "pef" | "srw" | "srf" | "sr2" | "iiq" | "3fr" | "fff" | "erf" | "kdc" | "dcr"
            | "mrw" | "x3f" | "mdc" | "mef" | "mos" | "rwl" | "raw" | "tif" | "tiff"
    );
    let is_pdf_or_ai = matches!(ext.as_str(), "pdf" | "ai");
    let is_pptx = ext == "pptx";
    let is_cbz = ext == "cbz" || ext == "cbr";
    let is_cdr = ext == "cdr";
    let is_eps = matches!(ext.as_str(), "eps" | "ps");
    let is_doc_multi = is_pdf_or_ai || is_pptx || is_cbz || is_cdr;
    let is_jpg_ext = matches!(ext.as_str(), "jpg" | "jpeg" | "jpe" | "jfif" | "insp");
    let jpeg_orient = if is_jpg_ext {
        jojiu_codec::image_dec::read_exif_orientation(&opened.head)
    } else {
        1
    };
    let png_info = if ext == "png" { opened.png_uncompressed_bytes() } else { None };
    let ultra_low_ram = engine.hardware.ultra_low_ram;
    let low_ram_mode = engine.hardware.low_ram_mode;
    // On <= 2.75 GB RAM (Win10/Tiny11 2 GB), ANY JPEG > 2 MB (upright) or 8-bit PNG > 24 MB uncompressed
    // routes straight to Zero-Disk Viewport Overview + On-Zoom Lossless WIC ROI (< 12 MB RAM, 0 bytes `%TEMP%`)!
    let is_giant_jpg = !force_full_res
        && is_jpg_ext
        && (file_bytes > 8 * 1024 * 1024
            || (cfg!(target_os = "windows") && ultra_low_ram && jpeg_orient == 1 && file_bytes > 2 * 1024 * 1024));
    let is_giant_png = !force_full_res
        && ext == "png"
        && (file_bytes > 24 * 1024 * 1024
            || png_info.map_or(false, |(_, _, _, bytes)| {
                bytes > if ultra_low_ram { 24 * 1024 * 1024 } else { 96 * 1024 * 1024 }
            }));
    let is_giant_tiff = !force_full_res && matches!(ext.as_str(), "tif" | "tiff") && file_bytes > 16 * 1024 * 1024;
    let is_svg = matches!(ext.as_str(), "svg" | "svgz");
    let is_cad_vector = matches!(ext.as_str(), "dwg" | "dxf");

    // ULTRA-FAST PREVIEW PATH:
    // - On HDD or low-RAM PCs: STRICTLY SINGLE-PASS on normal clicks (NEVER read the same file twice from HDD!);
    //   only emit fast 1280px preview during rapid arrow-key scrubbing (`rapid_preview`).
    // - On SSD + ample-RAM PCs: also emit 5-15ms embedded preview first when developing heavy RAW (`is_raw && raw_sensor_mode`).
    let want_fast_stage = !is_doc_multi
        && !is_svg
        && !is_cad_vector
        && !is_eps
        && (rapid_preview
            || (!force_full_res && !is_hdd && !ultra_low_ram && !low_ram_mode && is_raw && raw_sensor_mode));
    if want_fast_stage {
        let fast_frame = if is_raw {
            jojiu_codec::io::MappedMedia::open_header(path, 2 * 1024 * 1024)
                .ok()
                .and_then(|hdr| {
                    jojiu_codec::raw_dec::decode_raw_embedded_preview_scaled_with_path(
                        Some(path),
                        hdr.as_bytes(),
                        false,
                        1280,
                    )
                })
        } else {
            jojiu_platform::decode_image_file_scaled(path, 1280).map(|(rgba, ow, oh, fw, fh)| {
                FrameImage {
                    width: ow,
                    height: oh,
                    full_width: fw,
                    full_height: fh,
                    pixels: PixelBuffer::Rgba8(rgba),
                    color_space: ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: jojiu_core::FrameMetrics {
                        format_label: if rapid_preview { "高速连切预览".into() } else { "瞬切预览".into() },
                        backend_label: "Fast Stage Preview".into(),
                        source_bits: 8,
                        ..Default::default()
                    },
                }
            })
        };
        if let Some(mut f) = fast_frame {
            if gen_ref.load(Ordering::Acquire) != gen {
                return;
            }
            f.apply_exif_orientation();
            let nav_rgba = make_nav_thumb_rgba8(&f, 240);
            let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
            let meta = ActiveImageMeta {
                path: path.to_path_buf(),
                width: f.full_width.max(f.width),
                height: f.full_height.max(f.height),
                tex_width: f.width,
                tex_height: f.height,
                file_bytes,
                decode_ms: t0.elapsed().as_secs_f32() * 1000.0,
                format_label: if rapid_preview {
                    "高速连切预览 (停手自动无损精修)".into()
                } else {
                    "瞬切预览 (无损精修中)".into()
                },
                backend_label: "Fast Stage".into(),
                source_bits: 8,
                chroma_label: chroma_label.clone(),
                color_space: ColorSpaceTag::Srgb,
                icc_label: "sRGB".into(),
                is_raw_file: is_raw,
                is_psb_stream: false,
                is_svg_vector: is_svg,
                is_pdf_doc: false,
                pdf_page: 0,
                pdf_total_pages: 0,
                exif: ExifInfo::default(),
                ai_meta: None,
                comic_info: None,
            };
            sent.store(true, Ordering::Release);
            let _ = tx.send(DecodeResultMsg::OverviewReady {
                gen,
                meta,
                frame: f,
                color_tx: GpuColorTransform::Identity,
                scope,
                nav_rgba,
                refining_label: if rapid_preview { None } else { Some("无损精修中...".into()) },
            });
            fire_wake(wake_ref);
            if rapid_preview || gen_ref.load(Ordering::Acquire) != gen {
                return;
            }
        }
    }

    // Native Multi-Page PDF / Adobe Illustrator `.ai` / PowerPoint `.pptx` / Comic `.cbz` / CorelDRAW `.cdr` Path
    // Virtualized per-page decoding (< 70 ms first page!):
    // ContinuousScroll renders ONLY visible pages on demand at crisp fit-width aspect ratio (ZERO 16384px limit or stretching!)
    if is_pdf_or_ai || is_pptx || is_cbz || is_cdr {
        let doc_res: Option<(FrameImage, u32)> = if is_pptx {
            let target_edge = if rapid_preview {
                1024
            } else if doc_continuous {
                1440
            } else {
                1600
            };
            jojiu_codec::pptx_dec::decode_pptx_slide(path, pdf_page, target_edge).ok()
        } else if is_cbz {
            let target_edge = if rapid_preview {
                1280
            } else if doc_continuous {
                1600
            } else {
                0 // Keep full native comic scan resolution for crisp single-page zoom!
            };
            jojiu_codec::cbz_dec::decode_cbz_page(path, pdf_page, target_edge).ok()
        } else if is_cdr {
            let target_edge = if rapid_preview {
                1024
            } else if doc_continuous {
                1440
            } else {
                1600
            };
            jojiu_codec::cdr_dec::decode_cdr_page_from_path(path, pdf_page, target_edge).ok()
        } else {
            let target_edge = if rapid_preview {
                1024
            } else if doc_continuous {
                1440
            } else {
                1800
            };
            jojiu_platform::decode_pdf_page_index(path, pdf_page, target_edge).map(|(rgba, w, h, page_count)| {
                (
                    FrameImage {
                        width: w,
                        height: h,
                        full_width: w,
                        full_height: h,
                        pixels: PixelBuffer::Rgba8(rgba),
                        color_space: ColorSpaceTag::Srgb,
                        icc_profile: None,
                        exif_orientation: 1,
                        metrics: jojiu_core::FrameMetrics {
                            format_label: if ext == "ai" { "AI 矢量文档".into() } else { "PDF 矢量文档".into() },
                            backend_label: "Native OS Vector PDF".into(),
                            page_count,
                            source_bits: 8,
                            ..Default::default()
                        },
                    },
                    page_count,
                )
            })
        };

        if let Some((frame, page_count)) = doc_res {
            if gen_ref.load(Ordering::Acquire) != gen {
                return;
            }
            let w = frame.width;
            let h = frame.height;
            let is_cdr_vec = is_cdr && frame.metrics.backend_label.contains("Vector");
            let nav_rgba = make_nav_thumb_rgba8(&frame, 360);
            let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
            let meta = ActiveImageMeta {
                path: path.to_path_buf(),
                width: frame.full_width.max(w),
                height: frame.full_height.max(h),
                tex_width: w,
                tex_height: h,
                file_bytes,
                decode_ms: t0.elapsed().as_secs_f32() * 1000.0,
                format_label: frame.metrics.format_label.clone(),
                backend_label: frame.metrics.backend_label.clone(),
                source_bits: 8,
                chroma_label: "4:4:4 (RGB)".into(),
                color_space: ColorSpaceTag::Srgb,
                icc_label: if is_pptx {
                    "sRGB OOXML Slide".into()
                } else if is_cbz {
                    "sRGB Comic Archive".into()
                } else if is_cdr_vec {
                    "sRGB Vector (0-Mosaic Zoom)".into()
                } else if is_cdr {
                    "sRGB CDR Preview".into()
                } else {
                    "sRGB Vector (0-Mosaic Zoom)".into()
                },
                is_raw_file: false,
                is_psb_stream: false,
                is_svg_vector: is_cdr_vec,
                is_pdf_doc: !is_cdr || page_count > 1,
                pdf_page: pdf_page.min(page_count.saturating_sub(1)),
                pdf_total_pages: if is_cdr && page_count <= 1 { 0 } else { page_count },
                exif: ExifInfo::default(),
                ai_meta: None,
                comic_info: if is_cbz {
                    jojiu_codec::cbz_dec::get_comic_info(path)
                } else {
                    None
                },
            };
            sent.store(true, Ordering::Release);
            let _ = tx.send(DecodeResultMsg::FrameReady {
                gen,
                meta,
                frame,
                color_tx: GpuColorTransform::Identity,
                scope,
                nav_rgba,
            });
            return;
        }
    }

    let skip_heavy_meta = ((ext == "psb" || is_giant_tiff) && file_bytes > 256 * 1024 * 1024)
        || matches!(
            ext.as_str(),
            "avif" | "avifs" | "flc" | "fli" | "mng" | "anim" | "dwg" | "dxf" | "svg" | "svgz"
                | "xml" | "pano" | "qtvr" | "mov" | "cbz" | "cbr" | "pptx"
        );
    let exif = if skip_heavy_meta {
        ExifInfo::default()
    } else {
        engine.read_exif(path)
    };
    let ai_meta = if skip_heavy_meta || !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        None
    } else {
        extract_ai_metadata(&opened.head)
    };

    // Path 0: Two-Stage Instant RAW + Zero-Copy GPU Compute RCD (`R16_UNORM` / `R32_FLOAT` -> `RGBA16_FLOAT`)!
    // Never enter RAW path for giant non-RAW BigTIFFs (e.g. 3.92GB eso1242a.tif -> Path C mmap stream < 200ms!).
    // Respect `raw_sensor_mode` (RAW还原:开/关) strictly so IIQ/RAW with RAW还原:关 shows embedded JPG/RGB preview!
    if is_raw && !is_giant_tiff {
        if let Ok(hdr) = jojiu_codec::io::MappedMedia::open_header(path, 8 * 1024 * 1024) {
            if gen_ref.load(Ordering::Acquire) != gen {
                return;
            }
            // Stage 1 (< 25 ms): emit crisp embedded preview immediately so user never waits!
            let raw_preview_max = if cfg!(target_os = "macos") { 2560 } else { 3840 };
            if let Some(mut preview) = jojiu_codec::raw_dec::decode_raw_embedded_preview_scaled_with_path(
                Some(path),
                hdr.as_bytes(),
                false,
                raw_preview_max,
            ) {
                preview.apply_exif_orientation();
                let preview_ms = t0.elapsed().as_secs_f32() * 1000.0;
                let nav_rgba = make_nav_thumb_rgba8(&preview, 768);
                let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
                let color_tx = bake_cached_color_tx(
                    engine,
                    lut_keys,
                    preview.color_space,
                    preview.icc_profile.as_deref().map(|v| v.as_slice()),
                    wide_gamut_hdr,
                );
                let need_gpu_refine = raw_sensor_mode;
                let meta = ActiveImageMeta {
                    path: path.to_path_buf(),
                    width: preview.full_width.max(preview.width),
                    height: preview.full_height.max(preview.height),
                    tex_width: preview.width,
                    tex_height: preview.height,
                    file_bytes,
                    decode_ms: preview_ms,
                    format_label: if need_gpu_refine {
                        "RAW 原厂预览 (GPU 精修中)".into()
                    } else {
                        "RAW 内嵌预览图".into()
                    },
                    backend_label: preview.metrics.backend_label.clone(),
                    source_bits: 8,
                    chroma_label: chroma_label.clone(),
                    color_space: preview.color_space,
                    icc_label: preview.color_space.display_label().into(),
                    is_raw_file: true,
                    is_psb_stream: false,
                    is_svg_vector: false,
                    is_pdf_doc: false,
                    pdf_page: 0,
                    pdf_total_pages: 0,
                    exif: exif.clone(),
                    ai_meta: None,
                    comic_info: None,
                };
                sent.store(true, Ordering::Release);
                let _ = tx.send(DecodeResultMsg::OverviewReady {
                    gen,
                    meta,
                    frame: preview,
                    color_tx,
                    scope,
                    nav_rgba,
                    refining_label: if need_gpu_refine {
                        Some("GPU RCD 精修中...".into())
                    } else {
                        None
                    },
                });
                fire_wake(wake_ref);
                if !need_gpu_refine {
                    set_fg_io_gate(io_gate, false);
                    return;
                }
            }

            if gen_ref.load(Ordering::Acquire) != gen {
                return;
            }

            // Stage 2: extract single-channel Bayer sensor plane (zero-copy move!) & dispatch banded GPU Compute RCD!
            // Automatically falls back to exact pure-Rust CPU SIMD RAW decoder (`Path C`) when D3D Feature Level < 11_0 or WARP!
            if raw_sensor_mode && cfg!(target_os = "windows") && engine.hardware.allow_gpu_compute() {
                if let Some(transfer) =
                    jojiu_codec::raw_dec::extract_raw_sensor_for_gpu(path, hdr.as_bytes(), wide_gamut_hdr)
                {
                    if gen_ref.load(Ordering::Acquire) != gen {
                        return;
                    }
                    let decode_ms = t0.elapsed().as_secs_f32() * 1000.0;
                    let sensor_bits = transfer.sensor_bits;
                    let is_float = transfer.is_float;
                    let (payload, nav_rgba, ow, oh) = transfer_to_gpu_payload(transfer);
                    let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
                    let out_cs = if wide_gamut_hdr {
                        ColorSpaceTag::LinearSrgb
                    } else {
                        ColorSpaceTag::Srgb
                    };
                    let color_tx = bake_cached_color_tx(engine, lut_keys, out_cs, None, wide_gamut_hdr);
                    let meta = ActiveImageMeta {
                        path: path.to_path_buf(),
                        width: ow,
                        height: oh,
                        tex_width: ow,
                        tex_height: oh,
                        file_bytes,
                        decode_ms,
                        format_label: if is_float {
                            "HDR 浮点 RAW (GPU RCD)".into()
                        } else {
                            "RAW 原始数据 (GPU RCD 16F)".into()
                        },
                        backend_label: "Native GPU Compute RCD".into(),
                        source_bits: sensor_bits,
                        chroma_label: "4:4:4 (RAW)".into(),
                        color_space: out_cs,
                        icc_label: if wide_gamut_hdr {
                            "Wide-Gamut Linear scRGB / P3 (GPU RCD)".into()
                        } else {
                            out_cs.display_label().into()
                        },
                        is_raw_file: true,
                        is_psb_stream: false,
                        is_svg_vector: false,
                        is_pdf_doc: false,
                        pdf_page: 0,
                        pdf_total_pages: 0,
                        exif,
                        ai_meta: None,
                        comic_info: None,
                    };
                    sent.store(true, Ordering::Release);
                    let _ = tx.send(DecodeResultMsg::RawSensorReady {
                        gen,
                        meta,
                        payload,
                        color_tx,
                        scope,
                        nav_rgba,
                    });
                    return;
                }
            }
        }
    }

    // Path A: Giant JPEG (> 8 MB) OR <=2 GB RAM JPEG (> 2 MB):
    // 1) Instant WIC DCT-scaled overview (< 50–120 ms, ~6–12 MB RAM, 0 bytes `%TEMP%` disk writes!)
    // 2) On Windows (upright `orientation == 1` OR HDD/low-RAM): ZERO `%TEMP%` ScratchStore writes!
    //    Zooming past overview resolution seamlessly fetches 100% lossless native pixels via WIC Zero-Disk ROI!
    //    Only build NVMe `TilePyramid` on non-Windows or non-HDD/high-RAM rotated giant JPEGs.
    if is_giant_jpg {
        let icc = jojiu_codec::image_dec::extract_jpeg_icc_from_slice(&opened.head);
        let color_space = if icc.is_some() { ColorSpaceTag::EmbeddedIcc } else { ColorSpaceTag::Srgb };
        let icc_arc = icc.map(Arc::new);

        let is_insp = ext == "insp";
        let giant_ov_max = if is_insp {
            // 360° dual-fisheye zooms into a 78° FOV slice, so keep crisp 4096px (2560px on <=2 GB) overview!
            if ultra_low_ram {
                2560
            } else if low_ram_mode {
                3840
            } else {
                4096
            }
        } else if ultra_low_ram {
            1920
        } else if low_ram_mode || cfg!(target_os = "macos") {
            2560
        } else {
            3840
        };
        if let Some((rgba, ow, oh, fw, fh)) = jojiu_platform::decode_image_file_scaled(path, giant_ov_max) {
            if gen_ref.load(Ordering::Acquire) != gen {
                return;
            }
            let decode_ms = t0.elapsed().as_secs_f32() * 1000.0;
            let use_zero_disk_roi = cfg!(target_os = "windows") && jpeg_orient == 1;
            let mut ov_frame = FrameImage {
                width: ow,
                height: oh,
                full_width: fw,
                full_height: fh,
                pixels: PixelBuffer::Rgba8(rgba),
                color_space,
                icc_profile: icc_arc.clone(),
                exif_orientation: if use_zero_disk_roi { 1 } else { jpeg_orient },
                metrics: jojiu_core::FrameMetrics {
                    format_label: if use_zero_disk_roi {
                        "JPEG (零落盘无损流式)".into()
                    } else {
                        "JPEG (流式无损瓦片)".into()
                    },
                    backend_label: if use_zero_disk_roi {
                        "Win WIC Zero-Disk ROI".into()
                    } else {
                        "Win WIC + jojiu_tile".into()
                    },
                    source_bits: 8,
                    ..Default::default()
                },
            };
            if !use_zero_disk_roi {
                ov_frame.apply_exif_orientation();
            }
            let nav_rgba = make_nav_thumb_rgba8(&ov_frame, 240);
            let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
            let color_tx = bake_cached_color_tx(
                engine,
                lut_keys,
                color_space,
                icc_arc.as_deref().map(|v| v.as_slice()),
                wide_gamut_hdr,
            );
            let meta = ActiveImageMeta {
                path: path.to_path_buf(),
                width: ov_frame.full_width.max(ov_frame.width),
                height: ov_frame.full_height.max(ov_frame.height),
                tex_width: ov_frame.width,
                tex_height: ov_frame.height,
                file_bytes,
                decode_ms,
                format_label: ov_frame.metrics.format_label.clone(),
                backend_label: ov_frame.metrics.backend_label.clone(),
                source_bits: 8,
                chroma_label: chroma_label.clone(),
                color_space,
                icc_label: color_space.display_label().into(),
                is_raw_file: false,
                is_psb_stream: false,
                is_svg_vector: false,
                is_pdf_doc: false,
                pdf_page: 0,
                pdf_total_pages: 0,
                exif: exif.clone(),
                ai_meta: ai_meta.clone(),
                comic_info: None,
            };
            sent.store(true, Ordering::Release);
            let _ = tx.send(DecodeResultMsg::FrameReady {
                gen,
                meta,
                frame: ov_frame,
                color_tx,
                scope,
                nav_rgba,
            });
            set_fg_io_gate(io_gate, false);
            fire_wake(wake_ref);

            // Only build `%TEMP%` TilePyramid when NOT using Windows Zero-Disk WIC ROI and NOT on HDD/low-RAM!
            if !use_zero_disk_roi && !is_hdd && !low_ram_mode && gen_ref.load(Ordering::Acquire) == gen {
                if let Ok(pyr) = jojiu_tile::TilePyramid::from_wic_streaming(
                    path,
                    2048,
                    false,
                    color_space,
                    icc_arc,
                    8,
                    "JPEG",
                ) {
                    if gen_ref.load(Ordering::Acquire) == gen {
                        let _ = tx.send(DecodeResultMsg::TilePyramidReady {
                            gen,
                            pyramid: Arc::new(pyr),
                        });
                        fire_wake(wake_ref);
                    }
                }
            }
            return;
        }
    }

    // Path B: High-Pixel PNG:
    // On Windows (8-bit PNGs): NEVER stall 10–25s writing hundreds of MB to HDD `%TEMP%` before Frame 1!
    // Emit crisp WIC viewport overview in < 150 ms with 0 bytes written to disk, and fetch 100% lossless
    // original pixels on-demand via WIC Zero-Disk ROI whenever zoomed past overview!
    // (16-bit giant PNGs & macOS fall through cleanly to lossless streaming `TilePyramid::from_png_streaming`.)
    if is_giant_png {
        let png_bits = png_info.map(|(_, _, b, _)| b).unwrap_or(8);
        let has_iccp = opened.head.windows(4).any(|w| w == b"iCCP");
        if cfg!(target_os = "windows") && png_bits <= 8 && !has_iccp {
            let png_ov_max = if ultra_low_ram {
                1600
            } else if low_ram_mode {
                2560
            } else {
                3840
            };
            if let Some((rgba, ow, oh, fw, fh)) = jojiu_platform::decode_image_file_scaled(path, png_ov_max) {
                if gen_ref.load(Ordering::Acquire) != gen {
                    return;
                }
                let decode_ms = t0.elapsed().as_secs_f32() * 1000.0;
                let ov = FrameImage {
                    width: ow,
                    height: oh,
                    full_width: fw,
                    full_height: fh,
                    pixels: PixelBuffer::Rgba8(rgba),
                    color_space: ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: jojiu_core::FrameMetrics {
                        format_label: "PNG (零落盘无损流式)".into(),
                        backend_label: "Win WIC Zero-Disk ROI".into(),
                        source_bits: 8,
                        ..Default::default()
                    },
                };
                let nav_rgba = make_nav_thumb_rgba8(&ov, 240);
                let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
                let meta = ActiveImageMeta {
                    path: path.to_path_buf(),
                    width: fw,
                    height: fh,
                    tex_width: ow,
                    tex_height: oh,
                    file_bytes,
                    decode_ms,
                    format_label: ov.metrics.format_label.clone(),
                    backend_label: ov.metrics.backend_label.clone(),
                    source_bits: 8,
                    chroma_label: "4:4:4 (RGB)".into(),
                    color_space: ColorSpaceTag::Srgb,
                    icc_label: "sRGB".into(),
                    is_raw_file: false,
                    is_psb_stream: false,
                    is_svg_vector: false,
                    is_pdf_doc: false,
                    pdf_page: 0,
                    pdf_total_pages: 0,
                    exif: exif.clone(),
                    ai_meta: ai_meta.clone(),
                    comic_info: None,
                };
                sent.store(true, Ordering::Release);
                let _ = tx.send(DecodeResultMsg::FrameReady {
                    gen,
                    meta,
                    frame: ov,
                    color_tx: GpuColorTransform::Identity,
                    scope,
                    nav_rgba,
                });
                set_fg_io_gate(io_gate, false);
                fire_wake(wake_ref);
                return;
            }
        }
        if let Ok(pyr) = jojiu_tile::TilePyramid::from_png_streaming(path, 3840) {
            if gen_ref.load(Ordering::Acquire) != gen {
                return;
            }
            let decode_ms = t0.elapsed().as_secs_f32() * 1000.0;
            let ov = pyr.overview.clone();
            let nav_rgba = make_nav_thumb_rgba8(&ov, 240);
            let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
            let color_tx = bake_cached_color_tx(
                engine,
                lut_keys,
                pyr.color_space,
                pyr.icc_profile.as_deref().map(|v| v.as_slice()),
                wide_gamut_hdr,
            );
            let meta = ActiveImageMeta {
                path: path.to_path_buf(),
                width: pyr.width,
                height: pyr.height,
                tex_width: ov.width,
                tex_height: ov.height,
                file_bytes,
                decode_ms,
                format_label: ov.metrics.format_label.clone(),
                backend_label: "jojiu_tile Streaming PNG".into(),
                source_bits: pyr.bits_per_channel,
                chroma_label: "4:4:4 (RGB)".into(),
                color_space: pyr.color_space,
                icc_label: pyr.color_space.display_label().into(),
                is_raw_file: false,
                is_psb_stream: false,
                is_svg_vector: false,
                is_pdf_doc: false,
                pdf_page: 0,
                pdf_total_pages: 0,
                exif,
                ai_meta,
                comic_info: None,
            };
            sent.store(true, Ordering::Release);
            let _ = tx.send(DecodeResultMsg::OverviewReady {
                gen,
                meta,
                frame: ov,
                color_tx,
                scope,
                nav_rgba,
                refining_label: None,
            });
            let _ = tx.send(DecodeResultMsg::TilePyramidReady {
                gen,
                pyramid: Arc::new(pyr),
            });
            return;
        }
    }

    // Path C-0: Ultra-fast Giant TIFF (> 256 MB) persistent-mmap open + background mid-res scroll upgrade!
    // Emits instant ~25 ms overview first, AND for ultra-wide scrolls (e.g. 137272×2715) upgrades the
    // baseline texture from 1600×32 -> 12288×243 (10x sharper vertically, only ~11.9 MB VRAM!) in background!
    if is_giant_tiff && file_bytes > 256 * 1024 * 1024 {
        if let Ok(mut frame) = jojiu_codec::tiff_stream::decode_tiff_file_roi_fast(path, 1600, None, None) {
            if gen_ref.load(Ordering::Acquire) != gen {
                return;
            }
            frame.apply_exif_orientation();
            let full_w = frame.full_width.max(frame.width);
            let full_h = frame.full_height.max(frame.height);
            let is_wide_scroll = full_w > full_h.saturating_mul(4);
            let decode_ms = t0.elapsed().as_secs_f32() * 1000.0;
            let nav_rgba = make_nav_thumb_rgba8(&frame, 360);
            let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
            let color_tx = bake_cached_color_tx(
                engine,
                lut_keys,
                frame.color_space,
                frame.icc_profile.as_deref().map(|v| v.as_slice()),
                wide_gamut_hdr,
            );
            let source_bits = if frame.metrics.source_bits > 0 {
                frame.metrics.source_bits
            } else {
                8
            };
            let meta = ActiveImageMeta {
                path: path.to_path_buf(),
                width: full_w,
                height: full_h,
                tex_width: frame.width,
                tex_height: frame.height,
                file_bytes,
                decode_ms,
                format_label: frame.metrics.format_label.clone(),
                backend_label: frame.metrics.backend_label.clone(),
                source_bits,
                chroma_label: chroma_label.clone(),
                color_space: frame.color_space,
                icc_label: frame.color_space.display_label().into(),
                is_raw_file: is_raw,
                is_psb_stream: true,
                is_svg_vector: false,
                is_pdf_doc: false,
                pdf_page: 0,
                pdf_total_pages: 0,
                exif: exif.clone(),
                ai_meta: ai_meta.clone(),
                comic_info: None,
            };
            sent.store(true, Ordering::Release);
            if is_wide_scroll {
                let _ = tx.send(DecodeResultMsg::OverviewReady {
                    gen,
                    meta,
                    frame,
                    color_tx,
                    scope,
                    nav_rgba,
                    refining_label: None,
                });
                // Stage 2: silently bake crisp 12288px (Win) / 8192px (macOS) mid-res panoramic band (~11 MB VRAM!)
                if gen_ref.load(Ordering::Acquire) == gen {
                    let mid_edge = if cfg!(target_os = "macos") { 8192 } else { 12288 };
                    if let Ok(mut mid_frame) =
                        jojiu_codec::tiff_stream::decode_tiff_file_roi_fast(path, mid_edge, None, None)
                    {
                        if gen_ref.load(Ordering::Acquire) == gen {
                            mid_frame.apply_exif_orientation();
                            let nav2 = make_nav_thumb_rgba8(&mid_frame, 360);
                            let scope2 = compute_scope_from_rgba(&nav2.2, nav2.0, nav2.1);
                            let color_tx2 = bake_cached_color_tx(
                                engine,
                                lut_keys,
                                mid_frame.color_space,
                                mid_frame.icc_profile.as_deref().map(|v| v.as_slice()),
                                wide_gamut_hdr,
                            );
                            let meta2 = ActiveImageMeta {
                                path: path.to_path_buf(),
                                width: mid_frame.full_width.max(mid_frame.width),
                                height: mid_frame.full_height.max(mid_frame.height),
                                tex_width: mid_frame.width,
                                tex_height: mid_frame.height,
                                file_bytes,
                                decode_ms,
                                format_label: mid_frame.metrics.format_label.clone(),
                                backend_label: mid_frame.metrics.backend_label.clone(),
                                source_bits,
                                chroma_label,
                                color_space: mid_frame.color_space,
                                icc_label: mid_frame.color_space.display_label().into(),
                                is_raw_file: is_raw,
                                is_psb_stream: true,
                                is_svg_vector: false,
                                is_pdf_doc: false,
                                pdf_page: 0,
                                pdf_total_pages: 0,
                                exif,
                                ai_meta,
                                comic_info: None,
                            };
                            let _ = tx.send(DecodeResultMsg::FrameReady {
                                gen,
                                meta: meta2,
                                frame: mid_frame,
                                color_tx: color_tx2,
                                scope: scope2,
                                nav_rgba: nav2,
                            });
                        }
                    }
                }
            } else {
                let _ = tx.send(DecodeResultMsg::FrameReady {
                    gen,
                    meta,
                    frame,
                    color_tx,
                    scope,
                    nav_rgba,
                });
            }
            return;
        }
    }

    // Path C: Standard Images, Non-Bayer/LibRaw RAW, Giant PSB/BigTIFF mmap Stream, and Live SVG Vector
    let max_edge = if (ext == "psb" || is_giant_tiff) && file_bytes > 256 * 1024 * 1024 {
        Some(1600)
    } else if is_raw && !raw_sensor_mode {
        Some(4096)
    } else if ext == "psb" || is_giant_tiff || is_svg || is_cad_vector {
        Some(2048)
    } else {
        None
    };

    match engine.load_frame(path, max_edge, None) {
        Ok(frame_arc) => {
            if gen_ref.load(Ordering::Acquire) != gen {
                return;
            }
            if is_cad_vector {
                // Pre-build GPU CAD vertex buffers on the decode worker thread so UI upload is < 0.1 ms!
                jojiu_codec::dwg_dec::warm_gpu_cad_cache(path);
            }
            let decode_ms = t0.elapsed().as_secs_f32() * 1000.0;
            let frame = Arc::try_unwrap(frame_arc).unwrap_or_else(|a| (*a).clone());
            let nav_rgba = make_nav_thumb_rgba8(&frame, 360);
            let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
            let color_tx = bake_cached_color_tx(
                engine,
                lut_keys,
                frame.color_space,
                frame.icc_profile.as_deref().map(|v| v.as_slice()),
                wide_gamut_hdr,
            );
            let source_bits = if frame.metrics.source_bits > 0 {
                frame.metrics.source_bits
            } else {
                match frame.pixels {
                    PixelBuffer::Rgba8(_) => 8,
                    PixelBuffer::Rgba16(_) => 16,
                    PixelBuffer::RgbaF32(_) => 32,
                }
            };
            let meta = ActiveImageMeta {
                path: path.to_path_buf(),
                width: frame.full_width.max(frame.width),
                height: frame.full_height.max(frame.height),
                tex_width: frame.width,
                tex_height: frame.height,
                file_bytes,
                decode_ms,
                format_label: frame.metrics.format_label.clone(),
                backend_label: frame.metrics.backend_label.clone(),
                source_bits,
                chroma_label,
                color_space: frame.color_space,
                icc_label: frame.color_space.display_label().into(),
                is_raw_file: is_raw,
                is_psb_stream: ext == "psb" || is_giant_tiff,
                is_svg_vector: is_svg
                    || ((is_cad_vector || is_eps || is_cdr)
                        && (frame.metrics.backend_label.contains("Vector")
                            || frame.metrics.backend_label.contains("SVG"))),
                is_pdf_doc: false,
                pdf_page: 0,
                pdf_total_pages: 0,
                exif,
                ai_meta,
                comic_info: None,
            };
            sent.store(true, Ordering::Release);
            let _ = tx.send(DecodeResultMsg::FrameReady {
                gen,
                meta,
                frame,
                color_tx,
                scope,
                nav_rgba,
            });
        }
        Err(e) => {
            sent.store(true, Ordering::Release);
            let _ = tx.send(DecodeResultMsg::Error {
                gen,
                message: format!("{e}"),
            });
        }
    }
}

/// Low-priority `N+1` background prefetcher: decodes the next photo silently and hands pixels/sensor plane
/// straight to VRAM (dropping 100% CPU pixels immediately!) so pressing `→` flips in **< 5 ms**!
fn run_prefetch_job(
    engine: &JojiuEngine,
    gen_ref: &AtomicU64,
    lut_keys: &Mutex<HashSet<u64>>,
    gen: u64,
    path: &Path,
    raw_sensor_mode: bool,
    wide_gamut_hdr: bool,
) -> Option<PrefetchWorkerRes> {
    let t0 = Instant::now();
    let file_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    // Keep RAM strictly bounded: skip pre-loading giant > 120 MB files (those stream on-demand!)
    if file_bytes == 0 || file_bytes > 120 * 1024 * 1024 {
        return None;
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_qtvr_mov = ext == "mov" && jojiu_codec::retro_anim_dec::is_qtvr_mov_file(path);
    if matches!(ext.as_str(), "psb" | "mp4" | "mkv" | "avi" | "webm") || (ext == "mov" && !is_qtvr_mov) {
        return None;
    }
    if ext == "png" && png_decoded_bytes_over_24mb(path) {
        return None;
    }
    let is_raw = matches!(
        ext.as_str(),
        "dng" | "arw" | "cr2" | "cr3" | "crw" | "nef" | "nrw" | "raf" | "orf" | "rw2"
            | "pef" | "srw" | "srf" | "sr2" | "iiq" | "3fr" | "fff" | "erf" | "kdc" | "dcr"
            | "mrw" | "x3f" | "mdc" | "mef" | "mos" | "rwl" | "raw" | "tif" | "tiff"
    );
    let skip_exif = matches!(
        ext.as_str(),
        "avif" | "avifs" | "flc" | "fli" | "mng" | "anim" | "dwg" | "dxf" | "svg" | "svgz"
            | "xml" | "pano" | "qtvr" | "mov" | "cbz" | "cbr" | "pptx"
    );
    let exif = if skip_exif { ExifInfo::default() } else { engine.read_exif(path) };
    let ai_meta = read_ai_meta_lightweight(path, &ext);

    if is_raw && raw_sensor_mode && cfg!(target_os = "windows") {
        if let Ok(hdr) = jojiu_codec::io::MappedMedia::open_header(path, 65536) {
            if gen_ref.load(Ordering::Acquire) != gen {
                return None;
            }
            if let Some(transfer) =
                jojiu_codec::raw_dec::extract_raw_sensor_for_gpu(path, hdr.as_bytes(), wide_gamut_hdr)
            {
                if gen_ref.load(Ordering::Acquire) != gen {
                    return None;
                }
                let sensor_bits = transfer.sensor_bits;
                let is_float = transfer.is_float;
                let (payload, nav_rgba, ow, oh) = transfer_to_gpu_payload(transfer);
                let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
                let out_cs = if wide_gamut_hdr { ColorSpaceTag::LinearSrgb } else { ColorSpaceTag::Srgb };
                let color_tx = bake_cached_color_tx(engine, lut_keys, out_cs, None, wide_gamut_hdr);
                let meta = ActiveImageMeta {
                    path: path.to_path_buf(),
                    width: ow,
                    height: oh,
                    tex_width: ow,
                    tex_height: oh,
                    file_bytes,
                    decode_ms: t0.elapsed().as_secs_f32() * 1000.0,
                    format_label: if is_float {
                        "HDR 浮点 RAW (GPU RCD · 预取)".into()
                    } else {
                        "RAW 原始数据 (GPU RCD · 预取)".into()
                    },
                    backend_label: "Native GPU Compute RCD (Prefetch)".into(),
                    source_bits: sensor_bits,
                    chroma_label: "4:4:4 (RAW)".into(),
                    color_space: out_cs,
                    icc_label: if wide_gamut_hdr {
                        "Wide-Gamut Linear scRGB / P3 (GPU RCD)".into()
                    } else {
                        out_cs.display_label().into()
                    },
                    is_raw_file: true,
                    is_psb_stream: false,
                    is_svg_vector: false,
                    is_pdf_doc: false,
                    pdf_page: 0,
                    pdf_total_pages: 0,
                    exif,
                    ai_meta: None,
                    comic_info: None,
                };
                return Some(PrefetchWorkerRes::RawGpu {
                    item: PrefetchReadyItem {
                        path: path.to_path_buf(),
                        raw_sensor_mode,
                        meta,
                        color_tx,
                        scope,
                        nav_rgba,
                    },
                    payload,
                });
            }
        }
    }

    let is_cad_vector = matches!(ext.as_str(), "dwg" | "dxf");
    let max_edge = if ext == "insp" {
        Some(if engine.hardware.ultra_low_ram { 2560 } else { 4096 })
    } else if is_qtvr_mov {
        Some(if engine.hardware.low_ram_mode { 4096 } else { 8192 })
    } else if is_raw && !raw_sensor_mode {
        Some(4096)
    } else if is_cad_vector || matches!(ext.as_str(), "svg" | "svgz" | "pdf" | "ai" | "pptx" | "cdr" | "eps" | "ps") {
        Some(1800)
    } else if engine.hardware.ultra_low_ram {
        Some(1920)
    } else {
        None
    };
    let frame_arc = engine.load_frame(path, max_edge, None).ok()?;
    if gen_ref.load(Ordering::Acquire) != gen {
        return None;
    }
    if is_cad_vector {
        // Pre-build GPU CAD vertex buffers in prefetch worker so flipping to DWG activates GPU CAD in < 1 ms!
        jojiu_codec::dwg_dec::warm_gpu_cad_cache(path);
    }
    let frame = Arc::try_unwrap(frame_arc).unwrap_or_else(|a| (*a).clone());
    let nav_rgba = make_nav_thumb_rgba8(&frame, 640);
    let scope = compute_scope_from_rgba(&nav_rgba.2, nav_rgba.0, nav_rgba.1);
    let color_tx = bake_cached_color_tx(
        engine,
        lut_keys,
        frame.color_space,
        frame.icc_profile.as_deref().map(|v| v.as_slice()),
        wide_gamut_hdr,
    );
    let source_bits = if frame.metrics.source_bits > 0 {
        frame.metrics.source_bits
    } else {
        match frame.pixels {
            PixelBuffer::Rgba8(_) => 8,
            PixelBuffer::Rgba16(_) => 16,
            PixelBuffer::RgbaF32(_) => 32,
        }
    };
    let meta = ActiveImageMeta {
        path: path.to_path_buf(),
        width: frame.full_width.max(frame.width),
        height: frame.full_height.max(frame.height),
        tex_width: frame.width,
        tex_height: frame.height,
        file_bytes,
        decode_ms: t0.elapsed().as_secs_f32() * 1000.0,
        format_label: frame.metrics.format_label.clone(),
        backend_label: format!("{} (Prefetch)", frame.metrics.backend_label),
        source_bits,
        chroma_label: detect_chroma_for_path(path),
        color_space: frame.color_space,
        icc_label: frame.color_space.display_label().into(),
        is_raw_file: is_raw,
        is_psb_stream: false,
        is_svg_vector: matches!(ext.as_str(), "svg" | "svgz")
            || (matches!(ext.as_str(), "dwg" | "dxf" | "cdr" | "eps" | "ps")
                && (frame.metrics.backend_label.contains("Vector")
                    || frame.metrics.backend_label.contains("SVG"))),
        is_pdf_doc: matches!(ext.as_str(), "pdf" | "ai" | "pptx" | "cbz" | "cbr")
            || (ext == "cdr" && frame.metrics.page_count > 1),
        pdf_page: 0,
        pdf_total_pages: if ext == "cdr" && frame.metrics.page_count <= 1 {
            0
        } else {
            frame.metrics.page_count
        },
        exif,
        ai_meta,
        comic_info: if matches!(ext.as_str(), "cbz" | "cbr") {
            jojiu_codec::cbz_dec::get_comic_info(path)
        } else {
            None
        },
    };
    Some(PrefetchWorkerRes::Frame {
        item: PrefetchReadyItem {
            path: path.to_path_buf(),
            raw_sensor_mode,
            meta,
            color_tx,
            scope,
            nav_rgba,
        },
        frame,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_mapping_table_recognizes_all_raw_and_photo_formats_with_zero_pixels() {
        let samples = [
            ("DJI_0256_D.DNG", true, MediaCategory::Raw),
            ("DSC_4398.NEF", true, MediaCategory::Raw),
            ("Sony-DSC-F828.SRF", true, MediaCategory::Raw),
            ("phaseone.IIQ", true, MediaCategory::Raw),
            ("fuji.RAF", true, MediaCategory::Raw),
            ("sigma.X3F", true, MediaCategory::Raw),
            ("河野华2.jpg", false, MediaCategory::Image),
            ("scan.tif", true, MediaCategory::Image),
            ("eso1242a.psb", false, MediaCategory::Image),
            ("clip.mp4", false, MediaCategory::Video),
        ];
        for (name, exp_raw, exp_cat) in samples {
            let entry = MediaEntry::from_path(PathBuf::from(name));
            assert_eq!(entry.is_raw, exp_raw, "is_raw mismatch for {name}");
            assert_eq!(entry.category, exp_cat, "category mismatch for {name}");
        }
    }

    #[test]
    fn pano_mode_full_bleed_canvas_and_4_sphere_modes() {
        let engine = Arc::new(
            JojiuEngine::try_new_native(
                jojiu_core::GpuKind::Discrete,
                "Test GPU".into(),
                "Test".into(),
            )
            .expect("init native engine"),
        );
        let mut app = ViewerApp::new(engine, 1440.0, 900.0, 1.0, false);
        app.show_inspector = true;
        app.show_filmstrip = true;
        app.toolbar_collapsed = false;
        app.show_status_bar = true;
        app.inspector_alpha = 1.0;
        app.filmstrip_alpha = 1.0;
        app.status_bar_alpha = 1.0;
        app.entries = vec![
            MediaEntry::from_path(PathBuf::from("a.jpg")),
            MediaEntry::from_path(PathBuf::from("b.dng")),
            MediaEntry::from_path(PathBuf::from("c.nef")),
        ];
        app.rebuild_filtered_indices();
        app.selected_entry = Some(0);

        // Normal canvas leaves room for adaptive inspector and draggable filmstrip
        let normal_c = app.canvas_rect();
        assert!((normal_c.w - (1440.0 - app.inspector_width())).abs() < 1.0);
        assert!((normal_c.h - (900.0 - 46.0 - app.effective_filmstrip_height() - 26.0)).abs() < 1.0);

        // Panorama mode expands full-bleed across entire viewport height & width!
        app.pano_mode = PanoMode::LittlePlanet;
        let pano_c = app.canvas_rect();
        assert!((pano_c.w - 1440.0).abs() < 1.0);
        assert!((pano_c.h - (900.0 - 46.0 - 26.0)).abs() < 1.0);
        assert_eq!(PanoMode::Sphere.shader_mode(), 0);
        assert_eq!(PanoMode::LittlePlanet.shader_mode(), 1);
        assert_eq!(PanoMode::CrystalBall.shader_mode(), 2);
        assert_eq!(PanoMode::Fisheye.shader_mode(), 3);

        // Arrow-key stepping syncs selection index cleanly with wrap-around
        app.step_file(1);
        assert_eq!(app.selected_entry, Some(1));
        app.step_file(1);
        assert_eq!(app.selected_entry, Some(2));
        app.step_file(-1);
        assert_eq!(app.selected_entry, Some(1));
    }

    #[test]
    fn restored_studio_ui_image_info_columns_and_undo_remove_work() {
        let engine = Arc::new(
            JojiuEngine::try_new_native(
                jojiu_core::GpuKind::Discrete,
                "Test GPU".into(),
                "Test".into(),
            )
            .expect("init native engine"),
        );
        let mut app = ViewerApp::new(engine, 1440.0, 900.0, 1.0, false);
        app.show_inspector = true;
        app.show_filmstrip = true;
        app.toolbar_collapsed = false;
        app.show_status_bar = true;
        app.inspector_alpha = 1.0;
        app.filmstrip_alpha = 1.0;
        app.status_bar_alpha = 1.0;
        app.entries = vec![
            MediaEntry::from_path(PathBuf::from("photo1.nef")),
            MediaEntry::from_path(PathBuf::from("photo2.dng")),
        ];
        app.rebuild_filtered_indices();
        app.selected_entry = Some(0);
        app.active_meta = Some(ActiveImageMeta {
            path: PathBuf::from(r"C:\photos\DSC_4398.NEF"),
            width: 6048,
            height: 4032,
            tex_width: 6048,
            tex_height: 4032,
            file_bytes: 18_979_225,
            decode_ms: 82.0,
            format_label: "NEF (Nikon)".into(),
            backend_label: "Native".into(),
            source_bits: 14,
            chroma_label: "4:4:4 (RAW)".into(),
            color_space: ColorSpaceTag::Srgb,
            icc_label: "sRGB IEC61966-2.1 (默认)".into(),
            is_raw_file: true,
            is_psb_stream: false,
            is_svg_vector: false,
            is_pdf_doc: false,
            pdf_page: 0,
            pdf_total_pages: 0,
            exif: ExifInfo {
                camera_make: "NIKON CORPORATION".into(),
                camera_model: "NIKON Z5_2".into(),
                lens_model: "NIKKOR Z 24-70mm f/4 S".into(),
                iso: "ISO 8000".into(),
                ..Default::default()
            },
            ai_meta: None,
            comic_info: None,
        });

        let (left, right) = crate::dialogs::build_image_info_columns(app.active_meta.as_ref(), true, AppLang::ZhCn);
        assert_eq!(left.len(), 24);
        assert_eq!(right.len(), 23);
        let txt = crate::dialogs::format_image_info_plain_text(app.active_meta.as_ref(), true, AppLang::ZhCn);
        assert!(txt.contains("NIKON Z5_2"));
        assert!(txt.contains("NIKKOR Z 24-70mm f/4 S"));
        assert!(txt.contains("ISO 8000"));
        assert!(txt.contains("4:4:4 (RAW)"));

        // Remove entry & Ctrl+Z undo
        app.remove_entry(0);
        assert_eq!(app.entries.len(), 1);
        app.undo_remove();
        assert_eq!(app.entries.len(), 2);

        // Verify full UI draw stream renders Image Info modal, Shortcuts modal, Theme/Lang/App popups cleanly
        let tel = RenderTelemetry {
            gpu_name: "Test GPU".into(),
            backend_name: "D3D11".into(),
            swapchain: jojiu_render::SwapchainCapability::True10BitSdr,
            monitor_bits_per_color: 10,
            private_working_set_mb: 16.5,
            private_bytes_mb: 24.0,
        };
        app.show_image_info = true;
        let cmds = app.build_ui_draw_cmds(&tel);
        assert!(cmds.len() > 80);
        app.show_image_info = false;
        app.show_shortcuts = true;
        assert!(!app.build_ui_draw_cmds(&tel).is_empty());
    }

    #[test]
    fn svg_vector_zoom_produces_crisp_roi_without_self_cancel() {
        let svg_path = PathBuf::from(r"D:\AI\Gemini ZCP\Jojiu-Viewer\sc test\05_vector_doc\sample.svg");
        if !svg_path.exists() {
            return;
        }
        let engine = Arc::new(
            JojiuEngine::try_new_native(
                jojiu_core::GpuKind::Discrete,
                "Test GPU".into(),
                "Test".into(),
            )
            .expect("init native engine"),
        );
        let mut app = ViewerApp::new(engine, 1440.0, 900.0, 1.0, false);
        app.open_path(svg_path);
        for _ in 0..80 {
            app.poll_background();
            if app.active_meta.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let m = app.active_meta.as_ref().expect("meta ready").clone();
        assert!(m.is_svg_vector);
        // 1. Verify DWG-grade instant GPU Vector2D scene activates automatically on SVG open!
        assert!(app.active_gpu_vector2d, "SVG must activate zero-latency GPU Vector2D rendering!");
        assert!(
            app.pending_gpu_ops
                .iter()
                .any(|op| matches!(op, GpuUploadOp::UploadVector2dGpu(sc) if !sc.ops.is_empty())),
            "SVG open must emit non-empty UploadVector2dGpu scene!"
        );
        app.pending_gpu_ops.clear();
        // 2. Also verify fallback CPU floating-UV ROI path (when GPU Vector2D is disabled / false-color active)
        app.active_gpu_vector2d = false;
        let fz = app.fit_zoom();
        app.zoom_fit = false;
        app.zoom = fz * 8.6;
        let mut got_roi = false;
        for _ in 0..80 {
            app.poll_background();
            for op in app.pending_gpu_ops.drain(..) {
                if let GpuUploadOp::UploadPsbRoi { norm_rect: Some(_), frame, .. } = op {
                    assert!(frame.width >= 1000 && frame.height >= 600);
                    got_roi = true;
                }
            }
            if got_roi {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(got_roi, "Fallback SVG vector zoom must produce crisp UploadPsbRoi!");
    }

    #[test]
    fn gif_animation_loads_all_frames_and_loops_continuously() {
        // Minimal valid 1x1 3-frame animated GIF89a (20ms delay per frame, NETSCAPE2.0 infinite loop)
        let gif_bytes: &[u8] = &[
            // Header + Logical Screen Descriptor (1x1, GCT 2 colors)
            b'G', b'I', b'F', b'8', b'9', b'a',
            1, 0, 1, 0, 0x80, 0, 0,
            // Global Color Table: idx 0 = Red, idx 1 = Green
            255, 0, 0, 0, 255, 0,
            // NETSCAPE2.0 infinite loop extension
            0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0',
            0x03, 0x01, 0x00, 0x00, 0x00,
            // Frame 0 (delay = 2 * 10ms = 20ms, pixel = idx 0)
            0x21, 0xF9, 0x04, 0x04, 0x02, 0x00, 0x00, 0x00,
            0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0x00,
            0x02, 0x02, 0x44, 0x01, 0x00,
            // Frame 1 (delay = 2 * 10ms = 20ms, pixel = idx 1)
            0x21, 0xF9, 0x04, 0x04, 0x02, 0x00, 0x00, 0x00,
            0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0x00,
            0x02, 0x02, 0x4C, 0x01, 0x00,
            // Frame 2 (delay = 2 * 10ms = 20ms, pixel = idx 0)
            0x21, 0xF9, 0x04, 0x04, 0x02, 0x00, 0x00, 0x00,
            0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0x00,
            0x02, 0x02, 0x44, 0x01, 0x00,
            // Trailer
            0x3B,
        ];

        let tmp = std::env::temp_dir().join("jojiu_test_loop.gif");
        std::fs::write(&tmp, gif_bytes).unwrap();

        let engine = Arc::new(
            JojiuEngine::try_new_native(
                jojiu_core::GpuKind::Discrete,
                "Test GPU".into(),
                "Test".into(),
            )
            .expect("init native engine"),
        );
        let mut app = ViewerApp::new(engine, 1280.0, 800.0, 1.0, false);
        app.open_path(tmp.clone());

        let mut anim_updates = 0usize;
        for _ in 0..80 {
            app.poll_background();
            for op in app.pending_gpu_ops.drain(..) {
                if matches!(op, GpuUploadOp::UpdateAnimFrame { width: 1, height: 1, .. }) {
                    anim_updates += 1;
                }
            }
            if anim_updates >= 4 {
                break;
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(app.anim_frames.len(), 3, "GIF must load all 3 frames");
        assert!(app.needs_animation_tick(), "Animated GIF must keep event loop ticking");
        assert!(anim_updates >= 4, "GIF must loop past frame 2 back to frame 0 seamlessly (got {anim_updates})");
    }
}
