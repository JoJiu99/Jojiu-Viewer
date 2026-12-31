// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Native Direct2D/Metal Interactive Mode Controllers & Studio Floating HUDs:
//! - Interactive 3D Model Viewer (Orbit / Pan / Zoom / Wireframe / Auto-Rotate / Presets)
//! - Video Transport Bar (`libmpv` Play/Pause, Frame Step, Seek Bar, Volume/Mute, HWDec, Export Frame)
//! - PDF / AI Multi-Page Floating Navigation Pill (`◀ Prev | Page X / N | Next ▶`)
//! - Native Right-Click Context Menus (Filmstrip Thumbnail + Main Preview Canvas)
//! - Interactive Draggable Scrollbars (OSS Notices / Image Info / Inspector)

use crate::i18n::AppLang;
use crate::theme::{space, ViewerPalette};
use jojiu_core::{ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer};
use jojiu_render::{ColorF, RectF, TextAlign, UiDrawCmd};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// =========================================================================
// OS Folder Reveal Helper
// =========================================================================

pub fn reveal_path_in_os(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let raw = resolved.to_string_lossy();
        let norm = raw.strip_prefix(r"\\?\").unwrap_or(&raw).replace('/', "\\");
        let _ = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", norm))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
}

// =========================================================================
// Smooth 60FPS Damped Zoom/Pan Animator
// =========================================================================

#[derive(Debug, Clone, Copy)]
pub struct ZoomAnim {
    pub start_zoom: f32,
    pub target_zoom: f32,
    pub start_pan_x: f32,
    pub target_pan_x: f32,
    pub start_pan_y: f32,
    pub target_pan_y: f32,
    pub target_fit: bool,
    pub started_at: Instant,
    pub duration_ms: f32,
}

impl ZoomAnim {
    /// Evaluate smooth cubic ease-out interpolation; returns `(zoom, pan_x, pan_y, finished)`.
    pub fn eval(&self) -> (f32, f32, f32, bool) {
        let raw_t = (self.started_at.elapsed().as_secs_f32() * 1000.0) / self.duration_ms.max(1.0);
        if raw_t >= 1.0 {
            return (self.target_zoom, self.target_pan_x, self.target_pan_y, true);
        }
        let t = raw_t.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let z = self.start_zoom + (self.target_zoom - self.start_zoom) * ease;
        let px = self.start_pan_x + (self.target_pan_x - self.start_pan_x) * ease;
        let py = self.start_pan_y + (self.target_pan_y - self.start_pan_y) * ease;
        (z, px, py, false)
    }
}

// =========================================================================
// Interactive Scrollbar Drag Tracker
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollTarget {
    OssNotices,
    ImageInfo,
    Inspector,
    MarkdownDoc,
    AboutDesc,
}

#[derive(Debug, Clone, Copy)]
pub struct ScrollbarDrag {
    pub target: ScrollTarget,
    pub track: RectF,
    pub max_scroll: f32,
}

pub fn emit_scrollbar(
    cmds: &mut Vec<UiDrawCmd>,
    track: RectF,
    scroll_y: f32,
    max_scroll: f32,
    viewport_h: f32,
    hovered: bool,
) {
    if max_scroll <= 1.0 || track.h < 20.0 {
        return;
    }
    cmds.push(UiDrawCmd::FillRect {
        rect: track,
        color: ColorF::from_u8(255, 255, 255, if hovered { 34 } else { 18 }),
        radius: track.w * 0.5,
    });
    let total_h = (viewport_h + max_scroll).max(1.0);
    let ratio = (viewport_h / total_h).clamp(0.08, 1.0);
    let thumb_h = (track.h * ratio).clamp(26.0, track.h);
    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_y = track.y + frac * (track.h - thumb_h);
    cmds.push(UiDrawCmd::FillRect {
        rect: RectF::new(track.x, thumb_y, track.w, thumb_h),
        color: ColorF::from_u8(180, 190, 210, if hovered { 215 } else { 150 }),
        radius: track.w * 0.5,
    });
}

// =========================================================================
// Right-Click Context Menu (Filmstrip + Main Canvas)
// =========================================================================

#[derive(Debug, Clone)]
pub enum ContextMenuKind {
    Filmstrip { entry_idx: usize, path: PathBuf },
    Canvas { path: PathBuf },
}

#[derive(Debug, Clone)]
pub enum ContextAction {
    RevealInFolder(PathBuf),
    CopyFilePath(PathBuf),
    ZoomFit,
    Zoom100,
    RotateCw,
    OpenImageInfo,
    RemoveEntry(usize),
    RemoveCurrent,
    ClearAll,
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub x: f32,
    pub y: f32,
    pub kind: ContextMenuKind,
}

pub fn emit_context_menu(
    menu: &ContextMenuState,
    win_w: f32,
    win_h: f32,
    mouse_x: f32,
    mouse_y: f32,
    alpha: f32,
    pal: ViewerPalette,
    lang: AppLang,
    cmds: &mut Vec<UiDrawCmd>,
) -> Vec<(RectF, ContextAction)> {
    let a = alpha.clamp(0.0, 1.0);
    let sa = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * a);
    let mut hits = Vec::new();
    let items: Vec<Option<(&'static str, ContextAction)>> = match &menu.kind {
        ContextMenuKind::Filmstrip { entry_idx, path } => vec![
            Some((lang.t("ctx_reveal"), ContextAction::RevealInFolder(path.clone()))),
            Some((lang.t("ctx_copy_path"), ContextAction::CopyFilePath(path.clone()))),
            Some((lang.t("ctx_remove"), ContextAction::RemoveEntry(*entry_idx))),
            None,
            Some((lang.t("ctx_clear"), ContextAction::ClearAll)),
        ],
        ContextMenuKind::Canvas { path } => vec![
            Some((lang.t("ctx_reveal"), ContextAction::RevealInFolder(path.clone()))),
            Some((lang.t("ctx_copy_path"), ContextAction::CopyFilePath(path.clone()))),
            None,
            Some((lang.t("ctx_fit"), ContextAction::ZoomFit)),
            Some((lang.t("ctx_100"), ContextAction::Zoom100)),
            Some((lang.t("ctx_rot_cw"), ContextAction::RotateCw)),
            Some((lang.t("ctx_info"), ContextAction::OpenImageInfo)),
            None,
            Some((lang.t("ctx_remove"), ContextAction::RemoveCurrent)),
            Some((lang.t("ctx_clear"), ContextAction::ClearAll)),
        ],
    };

    let mw = 196.0;
    let pad = space::ITEM_SM; // 6px uniform outer padding on all 4 edges
    let row_h = 26.0;
    let row_gap = space::MICRO; // 2px between sibling items
    let sep_h = 9.0;
    let mut content_h = 0.0_f32;
    for (idx, it) in items.iter().enumerate() {
        content_h += if it.is_some() { row_h } else { sep_h };
        if it.is_some() && items.get(idx + 1).is_some_and(|n| n.is_some()) {
            content_h += row_gap;
        }
    }
    let total_h = pad * 2.0 + content_h;
    let mx = menu.x.min((win_w - mw - space::ITEM).max(space::ITEM)).max(space::ITEM);
    let my = menu.y.min((win_h - total_h - space::ITEM).max(space::ITEM)).max(space::ITEM);
    let box_r = RectF::new(mx, my, mw, total_h);

    cmds.push(UiDrawCmd::FillRect {
        rect: RectF::new(mx + 2.0, my + 4.0, mw, total_h),
        color: sa(ColorF::from_u8(0, 0, 0, 110)),
        radius: 8.0,
    });
    cmds.push(UiDrawCmd::FillRect { rect: box_r, color: sa(pal.bg_panel), radius: 8.0 });
    cmds.push(UiDrawCmd::StrokeRect { rect: box_r, color: sa(pal.border_strong), radius: 8.0, stroke_width: 1.0 });

    let mut cy = my + pad;
    for (idx, entry) in items.iter().enumerate() {
        match entry {
            Some((lbl, act)) => {
                let rr = RectF::new(mx + pad, cy, mw - pad * 2.0, row_h);
                let is_danger = matches!(act, ContextAction::ClearAll);
                if rr.contains(mouse_x, mouse_y) {
                    cmds.push(UiDrawCmd::FillRect {
                        rect: rr,
                        color: sa(if is_danger { ColorF::from_u8(170, 48, 48, 175) } else { pal.accent }),
                        radius: 5.0,
                    });
                }
                cmds.push(UiDrawCmd::Text {
                    rect: rr.inset(space::ITEM, 0.0),
                    text: (*lbl).into(),
                    font_size: 12.0,
                    color: sa(if rr.contains(mouse_x, mouse_y) {
                        ColorF::rgba(1.0, 1.0, 1.0, 1.0)
                    } else if is_danger {
                        ColorF::from_u8(248, 132, 132, 255)
                    } else {
                        pal.text_primary
                    }),
                    bold: false,
                    align: TextAlign::Left,
                });
                hits.push((rr, act.clone()));
                cy += row_h;
                if items.get(idx + 1).is_some_and(|n| n.is_some()) {
                    cy += row_gap;
                }
            }
            None => {
                cmds.push(UiDrawCmd::Line {
                    x0: mx + space::CARD_PAD,
                    y0: cy + sep_h * 0.5,
                    x1: mx + mw - space::CARD_PAD,
                    y1: cy + sep_h * 0.5,
                    color: sa(pal.border_subtle),
                    stroke_width: 1.0,
                });
                cy += sep_h;
            }
        }
    }
    hits
}

// =========================================================================
// Interactive 3D Model Viewer Controller + Floating HUD
// =========================================================================

#[derive(Debug, Clone, Copy)]
pub enum Model3dAction {
    PresetFront,
    PresetBack,
    PresetTop,
    PresetBottom,
    PresetLeft,
    PresetSide,
    PresetIso,
    ToggleWireframe,
    ToggleAutoRotate,
    ResetView,
    ToggleStylePanel,
    ToggleHeatbed,
    ToggleXyzCube,
    SelectColorSlot(u8),
    PickColor([u8; 3]),
    ResetColor,
    NoOp,
}

const MODEL3D_PALETTE: [[u8; 3]; 14] = [
    [240, 243, 248], // Pearl White
    [194, 202, 214], // Studio Silver
    [118, 126, 138], // Titanium Gray
    [54, 60, 70],    // Matte Carbon
    [232, 74, 74],   // Signal Red
    [244, 138, 46],  // Filament Orange
    [242, 198, 56],  // Amber Gold
    [62, 188, 114],  // Emerald Green
    [42, 196, 196],  // Mint Cyan
    [58, 138, 244],  // Cobalt Blue
    [136, 98, 238],  // Silk Violet
    [236, 110, 172], // Sakura Pink
    [196, 132, 82],  // Silk Copper
    [122, 196, 248], // Glacier Sky
];

fn quat_from_axis_angle(ax: f32, ay: f32, az: f32, angle: f32) -> [f32; 4] {
    let half = angle * 0.5;
    let (s, c) = half.sin_cos();
    let len = (ax * ax + ay * ay + az * az).sqrt().max(1e-7);
    [(ax / len) * s, (ay / len) * s, (az / len) * s, c]
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn quat_norm(q: [f32; 4]) -> [f32; 4] {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-7 {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn quat_from_yaw_pitch(yaw: f32, pitch: f32) -> [f32; 4] {
    let qy = quat_from_axis_angle(0.0, 1.0, 0.0, yaw);
    let qx = quat_from_axis_angle(1.0, 0.0, 0.0, pitch);
    quat_norm(quat_mul(qx, qy))
}

fn quat_to_mat3(q: [f32; 4]) -> [[f32; 3]; 3] {
    let [x, y, z, w] = quat_norm(q);
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    [
        [1.0 - 2.0 * (yy + zz), 2.0 * (xy - wz), 2.0 * (xz + wy)],
        [2.0 * (xy + wz), 1.0 - 2.0 * (xx + zz), 2.0 * (yz - wx)],
        [2.0 * (xz - wy), 2.0 * (yz + wx), 1.0 - 2.0 * (xx + yy)],
    ]
}

pub struct Model3dCtrl {
    pub path: Option<PathBuf>,
    pub scene: Option<jojiu_codec::mesh3d_dec::Mesh3dScene>,
    /// Unit quaternion `[x, y, z, w]` enabling true 360° free trackball rotation with ZERO gimbal lock or pitch limits!
    pub rot_q: [f32; 4],
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub wireframe: bool,
    pub auto_rotate: bool,
    pub show_heatbed: bool,
    pub style_panel_open: bool,
    pub style_panel_alpha: f32,
    /// Per-model independent colors (`PathBuf -> (start_rgb, end_rgb)`).
    /// Changing one model's color never alters any other model!
    pub per_model_colors: HashMap<PathBuf, ([u8; 3], [u8; 3])>,
    pub active_color_slot: u8,
    /// Draggable & collapsible floating XYZ Orientation Cube state (with smooth fade-in/out!).
    pub cube_collapsed: bool,
    pub cube_alpha: f32,
    pub cube_tab_alpha: f32,
    pub cube_box_rect: Option<RectF>,
    pub cube_toggle_rect: Option<RectF>,
    pub dragging_cube: bool,
    pub cube_drag_moved: bool,
    pub dirty: bool,
    pub last_tick: Instant,
}

impl Default for Model3dCtrl {
    fn default() -> Self {
        Self {
            path: None,
            scene: None,
            rot_q: quat_from_yaw_pitch(0.62, 0.42),
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            wireframe: false,
            auto_rotate: false,
            show_heatbed: false,
            style_panel_open: false,
            style_panel_alpha: 0.0,
            per_model_colors: HashMap::new(),
            active_color_slot: 0,
            cube_collapsed: false,
            cube_alpha: 1.0,
            cube_tab_alpha: 0.0,
            cube_box_rect: None,
            cube_toggle_rect: None,
            dragging_cube: false,
            cube_drag_moved: false,
            dirty: false,
            last_tick: Instant::now(),
        }
    }
}

impl Model3dCtrl {
    pub fn is_supported_ext(ext_lower: &str) -> bool {
        matches!(ext_lower, "stl" | "obj" | "glb" | "ply" | "3mf")
    }

    pub fn current_color(&self) -> Option<([u8; 3], [u8; 3])> {
        self.path.as_ref().and_then(|p| self.per_model_colors.get(p).copied())
    }

    pub fn clear(&mut self) {
        self.path = None;
        self.scene = None;
        self.auto_rotate = false;
        self.dragging_cube = false;
        self.cube_box_rect = None;
        self.cube_toggle_rect = None;
        self.dirty = false;
    }

    pub fn load(&mut self, path: &Path, ext_upper: &str) -> bool {
        if self.path.as_deref() == Some(path) && self.scene.is_some() {
            return true;
        }
        self.clear();
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        if let Some(scene) = jojiu_codec::mesh3d_dec::Mesh3dScene::from_bytes(&bytes, ext_upper) {
            self.path = Some(path.to_path_buf());
            self.scene = Some(scene);
            self.reset_view();
            return true;
        }
        false
    }

    pub fn reset_view(&mut self) {
        self.rot_q = quat_from_yaw_pitch(0.62, 0.42);
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.dirty = true;
    }

    pub fn rot_mat3(&self) -> [[f32; 3]; 3] {
        quat_to_mat3(self.rot_q)
    }

    /// True 360° unlimited free trackball orbit in ANY screen direction (zero pitch clamp or gimbal lock!).
    pub fn orbit_drag(&mut self, dx: f32, dy: f32) {
        let qy = quat_from_axis_angle(0.0, 1.0, 0.0, dx * 0.009);
        let qx = quat_from_axis_angle(1.0, 0.0, 0.0, dy * 0.009);
        self.rot_q = quat_norm(quat_mul(qx, quat_mul(qy, self.rot_q)));
        self.dirty = true;
    }

    pub fn spin_auto_rotate(&mut self, dt_sec: f32) {
        let qy = quat_from_axis_angle(0.0, 1.0, 0.0, dt_sec * 0.85);
        self.rot_q = quat_norm(quat_mul(qy, self.rot_q));
        self.dirty = true;
    }

    pub fn apply_action(&mut self, act: Model3dAction) {
        match act {
            Model3dAction::PresetFront => {
                self.rot_q = quat_from_yaw_pitch(0.0, 0.0);
                self.dirty = true;
            }
            Model3dAction::PresetBack => {
                self.rot_q = quat_from_yaw_pitch(std::f32::consts::PI, 0.0);
                self.dirty = true;
            }
            Model3dAction::PresetTop => {
                self.rot_q = quat_from_yaw_pitch(0.0, std::f32::consts::FRAC_PI_2);
                self.dirty = true;
            }
            Model3dAction::PresetBottom => {
                self.rot_q = quat_from_yaw_pitch(0.0, -std::f32::consts::FRAC_PI_2);
                self.dirty = true;
            }
            Model3dAction::PresetLeft => {
                self.rot_q = quat_from_yaw_pitch(-std::f32::consts::FRAC_PI_2, 0.0);
                self.dirty = true;
            }
            Model3dAction::PresetSide => {
                self.rot_q = quat_from_yaw_pitch(std::f32::consts::FRAC_PI_2, 0.0);
                self.dirty = true;
            }
            Model3dAction::PresetIso => self.reset_view(),
            Model3dAction::ToggleWireframe => {
                self.wireframe = !self.wireframe;
                self.dirty = true;
            }
            Model3dAction::ToggleAutoRotate => {
                self.auto_rotate = !self.auto_rotate;
                self.last_tick = Instant::now();
            }
            Model3dAction::ResetView => self.reset_view(),
            Model3dAction::ToggleStylePanel => {
                self.style_panel_open = !self.style_panel_open;
            }
            Model3dAction::ToggleHeatbed => {
                self.show_heatbed = !self.show_heatbed;
                self.dirty = true;
            }
            Model3dAction::ToggleXyzCube => {
                self.cube_collapsed = !self.cube_collapsed;
            }
            Model3dAction::SelectColorSlot(slot) => {
                self.active_color_slot = slot.min(1);
            }
            Model3dAction::PickColor(rgb) => {
                if let Some(p) = self.path.clone() {
                    let cur = self.per_model_colors.get(&p).copied();
                    let next = match cur {
                        None => (rgb, rgb),
                        Some((c0, c1)) => {
                            if self.active_color_slot == 0 {
                                (rgb, c1)
                            } else {
                                (c0, rgb)
                            }
                        }
                    };
                    self.per_model_colors.insert(p, next);
                    self.dirty = true;
                }
            }
            Model3dAction::ResetColor => {
                if let Some(p) = &self.path {
                    self.per_model_colors.remove(p);
                }
                self.active_color_slot = 0;
                self.dirty = true;
            }
            Model3dAction::NoOp => {}
        }
    }

    pub fn render_frame(&mut self, w: u32, h: u32, high_quality: bool) -> Option<FrameImage> {
        let scene = self.scene.as_ref()?;
        let rw = w.clamp(320, 1920);
        let rh = h.clamp(240, 1200);
        let opts = jojiu_codec::mesh3d_dec::Model3dRenderOpts {
            wireframe: self.wireframe,
            show_heatbed: self.show_heatbed,
            color_override: self.current_color(),
        };
        let rgba = scene.render_orbit_with_mat3(
            rw,
            rh,
            self.rot_mat3(),
            self.zoom,
            self.pan_x,
            self.pan_y,
            high_quality,
            opts,
        );
        self.dirty = false;
        Some(FrameImage {
            width: rw,
            height: rh,
            full_width: rw,
            full_height: rh,
            pixels: PixelBuffer::Rgba8(rgba),
            color_space: ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: format!("3D Mesh ({} tris)", scene.tri_count()),
                backend_label: "Native Rust 3D Phong".into(),
                source_bits: 8,
                ..Default::default()
            },
        })
    }

    fn emit_xyz_orientation_cube(
        &mut self,
        canvas: RectF,
        mouse_x: f32,
        mouse_y: f32,
        pal: ViewerPalette,
        lang: AppLang,
        cmds: &mut Vec<UiDrawCmd>,
        hits: &mut Vec<(RectF, Model3dAction)>,
    ) {
        self.cube_box_rect = None;
        self.cube_toggle_rect = None;
        let box_sz = 88.0_f32;
        if canvas.w < box_sz + 40.0 || canvas.h < box_sz + 40.0 {
            return;
        }

        // Collapsed micro-triangle tab flush at TOP-LEFT corner — appears ONLY on corner hot-zone hover!
        if self.cube_collapsed && self.cube_alpha <= 0.12 {
            if self.cube_tab_alpha > 0.02 {
                let ta = self.cube_tab_alpha.clamp(0.0, 1.0);
                let sta = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * ta);
                let tab_w = 24.0_f32;
                let tab_h = 14.0_f32;
                let tab_r = RectF::new(canvas.x + 2.0, canvas.y + 2.0, tab_w, tab_h);
                let hov = tab_r.contains(mouse_x, mouse_y);
                cmds.push(UiDrawCmd::FillRect {
                    rect: tab_r,
                    color: sta(if hov { pal.accent } else { ColorF::from_u8(24, 28, 36, 215) }),
                    radius: 4.0,
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: tab_r,
                    color: sta(if hov { ColorF::rgba(1.0, 1.0, 1.0, 0.85) } else { ColorF::from_u8(255, 255, 255, 55) }),
                    radius: 4.0,
                    stroke_width: 0.9,
                });
                let tcx = tab_r.x + tab_r.w * 0.5;
                let tcy = tab_r.y + tab_r.h * 0.5;
                let col = sta(ColorF::rgba(1.0, 1.0, 1.0, 0.95));
                cmds.push(UiDrawCmd::Line { x0: tcx - 3.5, y0: tcy - 1.5, x1: tcx, y1: tcy + 2.0, color: col, stroke_width: 1.3 });
                cmds.push(UiDrawCmd::Line { x0: tcx, y0: tcy + 2.0, x1: tcx + 3.5, y1: tcy - 1.5, color: col, stroke_width: 1.3 });
                self.cube_toggle_rect = Some(tab_r);
                hits.push((tab_r, Model3dAction::ToggleXyzCube));
            }
            return;
        }

        let a = self.cube_alpha.clamp(0.0, 1.0);
        if a <= 0.02 {
            return;
        }
        let sa = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * a);

        // Fixed at top-left of preview box; dragging the inner XYZ cube orbits the 3D camera directly!
        let box_r = RectF::new(
            canvas.x + space::SECTION,
            canvas.y + space::SECTION,
            box_sz,
            box_sz,
        );
        self.cube_box_rect = Some(box_r);
        cmds.push(UiDrawCmd::FillRect {
            rect: box_r,
            color: sa(ColorF::from_u8(18, 21, 26, 206)),
            radius: 10.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: box_r,
            color: sa(if self.dragging_cube { pal.accent } else { ColorF::from_u8(255, 255, 255, 42) }),
            radius: 10.0,
            stroke_width: if self.dragging_cube { 1.4 } else { 1.0 },
        });

        let cx = box_r.x + box_r.w * 0.5;
        let cy = box_r.y + box_r.h * 0.54;
        let rm = self.rot_mat3();
        let rot = |x: f32, y: f32, z: f32| -> (f32, f32, f32) {
            (
                rm[0][0] * x + rm[0][1] * y + rm[0][2] * z,
                rm[1][0] * x + rm[1][1] * y + rm[1][2] * z,
                rm[2][0] * x + rm[2][1] * y + rm[2][2] * z,
            )
        };
        let half = 17.0_f32;
        let proj = |x: f32, y: f32, z: f32| -> (f32, f32, f32) {
            let (rx, ry, rz) = rot(x, y, z);
            let p = 1.0 / (4.4 - rz * 0.55).max(1.2);
            (cx + rx * half * p * 4.2, cy - ry * half * p * 4.2, rz)
        };

        let zh = lang.is_zh();
        let faces: [([(f32, f32, f32); 4], (f32, f32, f32), &str, ColorF, Model3dAction); 6] = [
            (
                [(-1.0, -1.0, 1.0), (1.0, -1.0, 1.0), (1.0, 1.0, 1.0), (-1.0, 1.0, 1.0)],
                (0.0, 0.0, 1.0),
                if zh { "前" } else { "F" },
                ColorF::from_u8(66, 98, 152, 236),
                Model3dAction::PresetFront,
            ),
            (
                [(1.0, -1.0, -1.0), (-1.0, -1.0, -1.0), (-1.0, 1.0, -1.0), (1.0, 1.0, -1.0)],
                (0.0, 0.0, -1.0),
                if zh { "后" } else { "B" },
                ColorF::from_u8(52, 68, 96, 236),
                Model3dAction::PresetBack,
            ),
            (
                [(1.0, -1.0, 1.0), (1.0, -1.0, -1.0), (1.0, 1.0, -1.0), (1.0, 1.0, 1.0)],
                (1.0, 0.0, 0.0),
                if zh { "右" } else { "R" },
                ColorF::from_u8(136, 64, 68, 236),
                Model3dAction::PresetSide,
            ),
            (
                [(-1.0, -1.0, -1.0), (-1.0, -1.0, 1.0), (-1.0, 1.0, 1.0), (-1.0, 1.0, -1.0)],
                (-1.0, 0.0, 0.0),
                if zh { "左" } else { "L" },
                ColorF::from_u8(102, 54, 60, 236),
                Model3dAction::PresetLeft,
            ),
            (
                [(-1.0, 1.0, 1.0), (1.0, 1.0, 1.0), (1.0, 1.0, -1.0), (-1.0, 1.0, -1.0)],
                (0.0, 1.0, 0.0),
                if zh { "顶" } else { "T" },
                ColorF::from_u8(56, 122, 86, 236),
                Model3dAction::PresetTop,
            ),
            (
                [(-1.0, -1.0, -1.0), (1.0, -1.0, -1.0), (1.0, -1.0, 1.0), (-1.0, -1.0, 1.0)],
                (0.0, -1.0, 0.0),
                if zh { "底" } else { "D" },
                ColorF::from_u8(46, 86, 66, 236),
                Model3dAction::PresetBottom,
            ),
        ];

        let mut visible_faces: Vec<(f32, Vec<(f32, f32)>, (f32, f32), &str, ColorF, Model3dAction)> =
            Vec::with_capacity(3);
        for (verts, norm, lbl, base_col, act) in faces {
            let rn = rot(norm.0, norm.1, norm.2);
            if rn.2 <= 0.02 {
                continue;
            }
            let mut pts = Vec::with_capacity(4);
            let mut sum_x = 0.0;
            let mut sum_y = 0.0;
            let mut sum_z = 0.0;
            for v in verts {
                let (px, py, pz) = proj(v.0, v.1, v.2);
                pts.push((px, py));
                sum_x += px;
                sum_y += py;
                sum_z += pz;
            }
            let shade = (0.68 + rn.2 * 0.36).clamp(0.55, 1.12);
            let shaded = sa(ColorF::rgba(
                (base_col.r * shade).min(1.0),
                (base_col.g * shade).min(1.0),
                (base_col.b * shade).min(1.0),
                base_col.a,
            ));
            visible_faces.push((sum_z * 0.25, pts, (sum_x * 0.25, sum_y * 0.25), lbl, shaded, act));
        }
        visible_faces.sort_by(|a, b| a.0.total_cmp(&b.0));

        let (ox, oy, oz) = proj(-1.12, -1.12, -1.12);
        let axes = [
            (proj(0.65, -1.12, -1.12), "X", sa(ColorF::from_u8(242, 82, 82, 255))),
            (proj(-1.12, 0.65, -1.12), "Z", sa(ColorF::from_u8(74, 208, 118, 255))),
            (proj(-1.12, -1.12, 0.65), "Y", sa(ColorF::from_u8(84, 158, 255, 255))),
        ];
        for &((ax, ay, az), lbl, col) in &axes {
            if az < oz {
                cmds.push(UiDrawCmd::Line { x0: ox, y0: oy, x1: ax, y1: ay, color: col, stroke_width: 1.8 });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(ax - 7.0, ay - 7.0, 14.0, 14.0),
                    text: lbl.into(),
                    font_size: 9.5,
                    color: col,
                    bold: true,
                    align: TextAlign::Center,
                });
            }
        }

        // Absorb box background (specific face & collapse triangle pushed after so they win!)
        if !self.cube_collapsed {
            hits.push((box_r, Model3dAction::NoOp));
        }

        for (_, pts, (fcx, fcy), lbl, col, act) in &visible_faces {
            cmds.push(UiDrawCmd::FillPolygon { points: pts.clone(), color: *col });
            for k in 0..4 {
                let b0 = pts[k];
                let b1 = pts[(k + 1) % 4];
                cmds.push(UiDrawCmd::Line {
                    x0: b0.0,
                    y0: b0.1,
                    x1: b1.0,
                    y1: b1.1,
                    color: sa(ColorF::from_u8(220, 232, 248, 185)),
                    stroke_width: 1.0,
                });
            }
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(fcx - 10.0, fcy - 8.0, 20.0, 16.0),
                text: (*lbl).into(),
                font_size: 9.5,
                color: sa(ColorF::rgba(1.0, 1.0, 1.0, 0.96)),
                bold: true,
                align: TextAlign::Center,
            });
            if !self.cube_collapsed {
                hits.push((RectF::new(fcx - 10.0, fcy - 10.0, 20.0, 20.0), *act));
            }
        }

        for &((ax, ay, az), lbl, col) in &axes {
            if az >= oz {
                cmds.push(UiDrawCmd::Line { x0: ox, y0: oy, x1: ax, y1: ay, color: col, stroke_width: 2.0 });
                cmds.push(UiDrawCmd::Circle { cx: ax, cy: ay, radius: 2.2, fill: Some(col), stroke: None });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(ax - 7.0, ay - 7.0, 14.0, 14.0),
                    text: lbl.into(),
                    font_size: 9.5,
                    color: col,
                    bold: true,
                    align: TextAlign::Center,
                });
            }
        }
        // Collapse micro-triangle button in the TOP-LEFT corner of the XYZ cube box (matches collapsed top-left tab!)
        let tog_r = RectF::new(box_r.x + 2.0, box_r.y + 2.0, 16.0, 14.0);
        let thov = tog_r.contains(mouse_x, mouse_y);
        cmds.push(UiDrawCmd::FillRect {
            rect: tog_r,
            color: sa(if thov { pal.accent } else { ColorF::from_u8(42, 48, 58, 195) }),
            radius: 4.0,
        });
        let tcx = tog_r.x + tog_r.w * 0.5;
        let tcy = tog_r.y + tog_r.h * 0.5;
        let tcol = sa(ColorF::rgba(1.0, 1.0, 1.0, 0.92));
        cmds.push(UiDrawCmd::Line { x0: tcx - 3.0, y0: tcy + 1.5, x1: tcx, y1: tcy - 2.0, color: tcol, stroke_width: 1.3 });
        cmds.push(UiDrawCmd::Line { x0: tcx, y0: tcy - 2.0, x1: tcx + 3.0, y1: tcy + 1.5, color: tcol, stroke_width: 1.3 });
        self.cube_toggle_rect = Some(tog_r);
        if !self.cube_collapsed {
            hits.push((tog_r, Model3dAction::ToggleXyzCube));
        }

        // `XYZ` label in the TOP-RIGHT corner of the cube box (swapped cleanly with collapse triangle!)
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(box_r.right() - 36.0, box_r.y + 2.0, 31.0, 12.0),
            text: "XYZ".into(),
            font_size: 8.5,
            color: sa(ColorF::from_u8(168, 178, 194, 210)),
            bold: true,
            align: TextAlign::Right,
        });
    }

    fn emit_top_right_style_panel(
        &self,
        canvas: RectF,
        mouse_x: f32,
        mouse_y: f32,
        pal: ViewerPalette,
        lang: AppLang,
        cmds: &mut Vec<UiDrawCmd>,
        hits: &mut Vec<(RectF, Model3dAction)>,
    ) {
        let zh = lang.is_zh();
        // Compact narrow capsule button (78px width) cleanly at top-right of canvas
        let pill_w = 78.0_f32;
        let pill_h = 26.0_f32;
        let px = canvas.right() - space::SECTION - pill_w;
        let py = canvas.y + space::SECTION;
        let toggle_r = RectF::new(px, py, pill_w, pill_h);

        cmds.push(UiDrawCmd::FillRect {
            rect: toggle_r,
            color: if self.style_panel_open {
                pal.accent
            } else if toggle_r.contains(mouse_x, mouse_y) {
                ColorF::from_u8(42, 48, 58, 236)
            } else {
                ColorF::from_u8(20, 23, 29, 224)
            },
            radius: 13.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: toggle_r,
            color: if self.style_panel_open {
                pal.accent
            } else {
                ColorF::from_u8(255, 255, 255, 58)
            },
            radius: 13.0,
            stroke_width: 1.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: toggle_r,
            text: if zh {
                if self.style_panel_open { "热床/配色 ▴" } else { "热床/配色 ▾" }
            } else if self.style_panel_open {
                "Style ▴"
            } else {
                "Style ▾"
            }
            .into(),
            font_size: 10.5,
            color: ColorF::rgba(1.0, 1.0, 1.0, 0.96),
            bold: true,
            align: TextAlign::Center,
        });
        hits.push((toggle_r, Model3dAction::ToggleStylePanel));

        let pa = self.style_panel_alpha.clamp(0.0, 1.0);
        if pa <= 0.02 {
            return;
        }
        let sa = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * pa);
        let interactive = self.style_panel_open;

        // Expanded top-right floating card with smooth fade-in/out (`style_panel_alpha`)
        let card_w = 224.0_f32;
        let card_h = 162.0_f32;
        let cx = (canvas.right() - space::SECTION - card_w).max(canvas.x + space::SECTION);
        let cy = toggle_r.bottom() + space::ITEM_SM;
        let card = RectF::new(cx, cy, card_w, card_h);
        cmds.push(UiDrawCmd::FillRect {
            rect: card,
            color: sa(ColorF::from_u8(22, 25, 31, 240)),
            radius: 10.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: card,
            color: sa(ColorF::from_u8(255, 255, 255, 55)),
            radius: 10.0,
            stroke_width: 1.0,
        });
        if interactive {
            hits.push((card, Model3dAction::NoOp));
        }

        let pad = 12.0_f32;
        let mut y = card.y + pad;

        // 1. Heatbed (18cm × 18cm) Toggle Row (pill switch matching `仅看本次导入`)
        let bed_row = RectF::new(card.x + pad, y, card.w - pad * 2.0, 24.0);
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(bed_row.x, bed_row.y, bed_row.w - 40.0, bed_row.h),
            text: if zh { "显示热床 (18cm×18cm)" } else { "Heatbed (18×18 cm)" }.into(),
            font_size: 11.0,
            color: sa(ColorF::from_u8(232, 236, 242, 255)),
            bold: false,
            align: TextAlign::Left,
        });
        let sw_r = RectF::new(bed_row.right() - 30.0, bed_row.y + 4.5, 30.0, 15.0);
        cmds.push(UiDrawCmd::FillRect {
            rect: sw_r,
            color: sa(if self.show_heatbed { pal.accent } else { pal.bg_capsule }),
            radius: 7.5,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: sw_r,
            color: sa(if self.show_heatbed { pal.accent } else { pal.border_strong }),
            radius: 7.5,
            stroke_width: 0.9,
        });
        let kx = if self.show_heatbed { sw_r.right() - 7.5 } else { sw_r.x + 7.5 };
        cmds.push(UiDrawCmd::Circle {
            cx: kx,
            cy: sw_r.y + 7.5,
            radius: 5.5,
            fill: Some(sa(ColorF::rgba(1.0, 1.0, 1.0, 1.0))),
            stroke: None,
        });
        if interactive {
            hits.push((bed_row, Model3dAction::ToggleHeatbed));
        }

        y += 24.0 + 8.0;
        cmds.push(UiDrawCmd::Line {
            x0: card.x + pad,
            y0: y,
            x1: card.right() - pad,
            y1: y,
            color: sa(ColorF::from_u8(255, 255, 255, 28)),
            stroke_width: 1.0,
        });
        y += 8.0;

        // 2. Per-Model Independent Color Section: Two Color Swatch Circles (`色 → 色`) + Reset Button
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(card.x + pad, y, card.w - pad * 2.0, 15.0),
            text: if zh { "当前模型独立配色 (点击色圈)" } else { "Model Color (Per-Model)" }.into(),
            font_size: 10.0,
            color: sa(ColorF::from_u8(162, 170, 184, 255)),
            bold: false,
            align: TextAlign::Left,
        });
        y += 18.0;

        let cur_col = self.current_color();
        let (c0, c1) = cur_col.unwrap_or(([216, 224, 236], [194, 202, 214]));
        let c0_cx = card.x + pad + 14.0;
        let c_cy = y + 13.0;
        let c1_cx = c0_cx + 48.0;

        let r0 = RectF::new(c0_cx - 13.0, c_cy - 13.0, 26.0, 26.0);
        cmds.push(UiDrawCmd::Circle {
            cx: c0_cx,
            cy: c_cy,
            radius: 11.0,
            fill: Some(sa(ColorF::from_u8(c0[0], c0[1], c0[2], 255))),
            stroke: Some((
                sa(if self.active_color_slot == 0 {
                    pal.accent
                } else {
                    ColorF::from_u8(210, 216, 226, 180)
                }),
                if self.active_color_slot == 0 { 2.4 } else { 1.2 },
            )),
        });
        if interactive {
            hits.push((r0, Model3dAction::SelectColorSlot(0)));
        }

        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(c0_cx + 12.0, c_cy - 10.0, 24.0, 20.0),
            text: "→".into(),
            font_size: 13.0,
            color: sa(ColorF::from_u8(204, 212, 226, 235)),
            bold: true,
            align: TextAlign::Center,
        });

        let r1 = RectF::new(c1_cx - 13.0, c_cy - 13.0, 26.0, 26.0);
        cmds.push(UiDrawCmd::Circle {
            cx: c1_cx,
            cy: c_cy,
            radius: 11.0,
            fill: Some(sa(ColorF::from_u8(c1[0], c1[1], c1[2], 255))),
            stroke: Some((
                sa(if self.active_color_slot == 1 {
                    pal.accent
                } else {
                    ColorF::from_u8(210, 216, 226, 180)
                }),
                if self.active_color_slot == 1 { 2.4 } else { 1.2 },
            )),
        });
        if interactive {
            hits.push((r1, Model3dAction::SelectColorSlot(1)));
        }

        let rst_w = 50.0_f32;
        let rst_r = RectF::new(card.right() - pad - rst_w, c_cy - 11.0, rst_w, 22.0);
        cmds.push(UiDrawCmd::FillRect {
            rect: rst_r,
            color: sa(if rst_r.contains(mouse_x, mouse_y) {
                pal.accent
            } else {
                ColorF::from_u8(48, 54, 66, 235)
            }),
            radius: 11.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: rst_r,
            color: sa(ColorF::from_u8(255, 255, 255, 52)),
            radius: 11.0,
            stroke_width: 1.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: rst_r,
            text: if zh { "重置" } else { "Reset" }.into(),
            font_size: 10.5,
            color: sa(ColorF::rgba(1.0, 1.0, 1.0, 0.96)),
            bold: false,
            align: TextAlign::Center,
        });
        if interactive {
            hits.push((rst_r, Model3dAction::ResetColor));
        }

        y += 32.0;
        let cols = 7usize;
        let step_x = (card.w - pad * 2.0 - 20.0) / (cols - 1) as f32;
        let active_rgb = if self.active_color_slot == 0 { c0 } else { c1 };
        for (idx, &rgb) in MODEL3D_PALETTE.iter().enumerate() {
            let col = idx % cols;
            let row = idx / cols;
            let sx = card.x + pad + 10.0 + col as f32 * step_x;
            let sy = y + 10.0 + row as f32 * 24.0;
            let selected = cur_col.is_some() && active_rgb == rgb;
            let sw_hit = RectF::new(sx - 10.0, sy - 10.0, 20.0, 20.0);
            let hov = sw_hit.contains(mouse_x, mouse_y);
            cmds.push(UiDrawCmd::Circle {
                cx: sx,
                cy: sy,
                radius: if selected || hov { 8.5 } else { 7.5 },
                fill: Some(sa(ColorF::from_u8(rgb[0], rgb[1], rgb[2], 255))),
                stroke: Some((
                    sa(if selected {
                        ColorF::rgba(1.0, 1.0, 1.0, 1.0)
                    } else if hov {
                        pal.accent
                    } else {
                        ColorF::from_u8(255, 255, 255, 68)
                    }),
                    if selected { 2.0 } else { 1.0 },
                )),
            });
            if interactive {
                hits.push((sw_hit, Model3dAction::PickColor(rgb)));
            }
        }
    }

    pub fn emit_hud(
        &mut self,
        canvas: RectF,
        mouse_x: f32,
        mouse_y: f32,
        pal: ViewerPalette,
        lang: AppLang,
        cmds: &mut Vec<UiDrawCmd>,
    ) -> Vec<(RectF, Model3dAction)> {
        let mut hits = Vec::new();
        if self.scene.is_none() {
            return hits;
        }
        let tri_cnt = self.scene.as_ref().map_or(0, |s| s.tri_count());

        // Top-left floating draggable/collapsible XYZ Orientation Cube (基准立方体坐标轴方位盒)
        self.emit_xyz_orientation_cube(canvas, mouse_x, mouse_y, pal, lang, cmds, &mut hits);
        // Top-right narrow collapsible floating panel (18cm×18cm Heatbed + Per-Model Color `色 → 色` + Reset)
        self.emit_top_right_style_panel(canvas, mouse_x, mouse_y, pal, lang, cmds, &mut hits);

        let bar_w = 468.0_f32.min(canvas.w - space::SECTION * 2.0);
        let bar_h = 34.0;
        let bx = canvas.x + (canvas.w - bar_w) * 0.5;
        let by = canvas.bottom() - bar_h - space::SECTION;
        let bar = RectF::new(bx, by, bar_w, bar_h);
        cmds.push(UiDrawCmd::FillRect { rect: bar, color: ColorF::from_u8(20, 22, 26, 232), radius: 17.0 });
        cmds.push(UiDrawCmd::StrokeRect { rect: bar, color: ColorF::from_u8(255, 255, 255, 55), radius: 17.0, stroke_width: 1.0 });

        let btns: [(&str, f32, bool, Model3dAction); 7] = [
            (lang.t("m3d_front"), 46.0, false, Model3dAction::PresetFront),
            (lang.t("m3d_top"), 46.0, false, Model3dAction::PresetTop),
            (lang.t("m3d_side"), 46.0, false, Model3dAction::PresetSide),
            (lang.t("m3d_iso"), 46.0, false, Model3dAction::PresetIso),
            (lang.t("m3d_wire"), 50.0, self.wireframe, Model3dAction::ToggleWireframe),
            (lang.t("m3d_spin"), 50.0, self.auto_rotate, Model3dAction::ToggleAutoRotate),
            (lang.t("m3d_reset"), 48.0, false, Model3dAction::ResetView),
        ];
        let mut cx = bx + space::ITEM_SM;
        for (idx, (lbl, w, active, act)) in btns.into_iter().enumerate() {
            if idx == 4 {
                cx += space::TIGHT;
            }
            if cx + w > bar.right() - space::ITEM_SM {
                break;
            }
            let r = RectF::new(cx, by + 5.0, w, 24.0);
            let bg = if active {
                pal.accent
            } else if r.contains(mouse_x, mouse_y) {
                ColorF::from_u8(255, 255, 255, 42)
            } else {
                ColorF::from_u8(255, 255, 255, 18)
            };
            cmds.push(UiDrawCmd::FillRect { rect: r, color: bg, radius: 11.0 });
            cmds.push(UiDrawCmd::Text {
                rect: r,
                text: lbl.into(),
                font_size: 11.0,
                color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
                bold: active,
                align: TextAlign::Center,
            });
            hits.push((r, act));
            cx += w + space::TIGHT;
        }
        if bar.right() - cx > 54.0 {
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(cx + space::TIGHT, by, bar.right() - cx - space::CARD_PAD, bar_h),
                text: format!("{tri_cnt} tris"),
                font_size: 10.5,
                color: pal.badge_blue,
                bold: false,
                align: TextAlign::Right,
            });
        }
        hits
    }
}

// =========================================================================
// Video Playback Transport Controller + Bar (`libmpv` Native)
// =========================================================================

#[derive(Debug, Clone, Copy)]
pub enum VideoAction {
    TogglePlay,
    StepBack,
    StepForward,
    ToggleMute,
    ToggleHwDec,
    ToggleHdr,
    ToggleSpeedMenu,
    SetSpeed(f32),
    StartCustomSpeed,
    ExportFrame,
    SeekRatio(f32),
    VolumeRatio(f32),
    ReturnToFilmstrip,
    NoOp,
}

pub struct VideoCtrl {
    pub path: Option<PathBuf>,
    pub player: Option<jojiu_codec::mpv_dec::MpvPlayer>,
    pub playing: bool,
    pub time_sec: f32,
    pub synced_time_sec: f32,
    pub last_time_sync_at: Instant,
    pub duration_sec: f32,
    pub fps: f32,
    pub volume: f32,
    pub muted: bool,
    pub hwdec: bool,
    pub hdr_mode: bool,
    pub source_is_hdr: bool,
    pub system_hdr_display: bool,
    pub display_max_nits: f32,
    pub monitor_bits: u32,
    pub color_detected: bool,
    pub hdr_transfer_label: String,
    pub hdr_primaries_label: String,
    pub speed: f32,
    pub speed_menu_open: bool,
    pub speed_menu_alpha: f32,
    pub speed_btn_rect: Option<RectF>,
    pub custom_speed_editing: bool,
    pub custom_speed_text: String,
    pub rot_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
    pub false_color_mode: u32,
    pub embedded_gpu: bool,
    pub first_frame_ready: bool,
    pub raw_hevc_active: bool,
    pub video_hwnd_cached: Option<isize>,
    pub active_hdr_csp: bool,
    pub video_dims: (u32, u32),
    pub chroma_label: String,
    pub source_bits: u8,
    pub zoom_scale: f32,
    pub zoom_target: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub pan_target_x: f32,
    pub pan_target_y: f32,
    pub dragging_pan: bool,
    pub last_seq: u64,
    pub last_poll: Instant,
    pub last_scope_grab: Instant,
    pub scope_dirty: bool,
    pub seek_track: Option<RectF>,
    pub vol_track: Option<RectF>,
    pub dragging_seek: bool,
    pub dragging_vol: bool,
}

impl Default for VideoCtrl {
    fn default() -> Self {
        Self {
            path: None,
            player: None,
            playing: false,
            time_sec: 0.0,
            synced_time_sec: 0.0,
            last_time_sync_at: Instant::now(),
            duration_sec: 0.0,
            fps: 30.0,
            volume: 1.0,
            muted: false,
            hwdec: true,
            hdr_mode: false,
            source_is_hdr: false,
            system_hdr_display: false,
            display_max_nits: 400.0,
            monitor_bits: 8,
            color_detected: false,
            hdr_transfer_label: String::new(),
            hdr_primaries_label: String::new(),
            speed: 1.0,
            speed_menu_open: false,
            speed_menu_alpha: 0.0,
            speed_btn_rect: None,
            custom_speed_editing: false,
            custom_speed_text: String::new(),
            rot_deg: 0,
            flip_h: false,
            flip_v: false,
            false_color_mode: 0,
            embedded_gpu: false,
            first_frame_ready: false,
            raw_hevc_active: false,
            video_hwnd_cached: None,
            active_hdr_csp: false,
            video_dims: (0, 0),
            chroma_label: String::new(),
            source_bits: 8,
            zoom_scale: 1.0,
            zoom_target: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            pan_target_x: 0.0,
            pan_target_y: 0.0,
            dragging_pan: false,
            last_seq: 0,
            last_poll: Instant::now(),
            last_scope_grab: Instant::now() - Duration::from_secs(5),
            scope_dirty: false,
            seek_track: None,
            vol_track: None,
            dragging_seek: false,
            dragging_vol: false,
        }
    }
}

impl VideoCtrl {
    pub fn is_video_ext(ext_lower: &str) -> bool {
        matches!(
            ext_lower,
            "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "flv" | "wmv"
                | "ts" | "mts" | "m2ts" | "mpg" | "mpeg" | "ogv" | "3gp" | "asf" | "vob" | "f4v"
                | "hevc" | "h265" | "265" | "h264" | "264" | "av1" | "mxf" | "rmvb" | "rm"
        )
    }

    pub fn stop(&mut self) {
        // CRITICAL: Destroy synchronously so DXGI flip-model swapchain detaches cleanly from `video_hwnd`
        // BEFORE any subsequent `open()` attaches to the same child HWND (prevents white-box race!).
        if let Some(p) = self.player.take() {
            drop(p);
        }
        self.path = None;
        self.playing = false;
        self.embedded_gpu = false;
        self.first_frame_ready = false;
        self.raw_hevc_active = false;
        self.active_hdr_csp = false;
        self.video_dims = (0, 0);
        self.chroma_label.clear();
        self.source_bits = 8;
        self.source_is_hdr = false;
        self.hdr_mode = false;
        self.color_detected = false;
        self.hdr_transfer_label.clear();
        self.hdr_primaries_label.clear();
        self.speed = 1.0;
        self.speed_menu_open = false;
        self.speed_menu_alpha = 0.0;
        self.speed_btn_rect = None;
        self.custom_speed_editing = false;
        self.custom_speed_text.clear();
        self.rot_deg = 0;
        self.flip_h = false;
        self.flip_v = false;
        self.zoom_scale = 1.0;
        self.zoom_target = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.pan_target_x = 0.0;
        self.pan_target_y = 0.0;
        self.dragging_pan = false;
        self.scope_dirty = false;
        self.time_sec = 0.0;
        self.synced_time_sec = 0.0;
        self.last_time_sync_at = Instant::now();
        self.duration_sec = 0.0;
        self.last_seq = 0;
        self.dragging_seek = false;
        self.dragging_vol = false;
    }

    pub fn sync_pipeline(&self) {
        if let Some(mpv) = self.player.as_ref() {
            mpv.apply_video_transform(self.rot_deg, self.flip_h, self.flip_v, self.false_color_mode);
        }
    }

    pub fn set_transform(&mut self, rot_deg: u16, flip_h: bool, flip_v: bool) {
        self.rot_deg = rot_deg % 360;
        self.flip_h = flip_h;
        self.flip_v = flip_v;
        // 100% live GPU shader flip + hardware video-rotate: ZERO reopen, ZERO white screen!
        self.sync_pipeline();
        if let Some(mpv) = self.player.as_ref() {
            mpv.kick_scope_sample();
        }
        self.scope_dirty = true;
    }

    pub fn set_false_color_mode(&mut self, mode: u32) {
        self.false_color_mode = mode;
        if let Some(mpv) = self.player.as_ref() {
            mpv.sync_gpu_shaders(self.flip_h, self.flip_v, mode);
            mpv.kick_scope_sample();
        }
    }

    pub fn reset_speed(&mut self) {
        self.speed = 1.0;
        self.synced_time_sec = self.time_sec;
        self.last_time_sync_at = Instant::now();
        self.speed_menu_open = false;
        self.custom_speed_editing = false;
        if let Some(mpv) = self.player.as_ref() {
            mpv.set_speed(1.0);
        }
    }

    /// Capture current `video_hwnd` rendered frame for seamless frozen backing behind right-click / dropdown menus.
    pub fn grab_freeze_rgba(&self) -> Option<(u32, u32, Vec<u8>)> {
        self.player.as_ref()?.grab_window_rgba()
    }

    /// Smoothly zoom video via scroll wheel (cursor-anchored normalized `nx, ny` in `[-0.5, 0.5]`).
    pub fn zoom_by_wheel(&mut self, delta_y: f32, cursor_nx: f32, cursor_ny: f32) {
        let factor = 1.14_f32.powf(delta_y.clamp(-4.0, 4.0));
        let old_z = self.zoom_target.max(0.25);
        let new_z = (old_z * factor).clamp(0.25, 16.0);
        if (new_z - 1.0).abs() < 0.03 && delta_y < 0.0 && old_z > 1.0 {
            self.reset_zoom_pan();
            return;
        }
        let ratio = new_z / old_z;
        // Anchor zoom around mouse cursor smoothly
        self.pan_target_x = (self.pan_target_x - cursor_nx * (ratio - 1.0) / new_z).clamp(-1.5, 1.5);
        self.pan_target_y = (self.pan_target_y - cursor_ny * (ratio - 1.0) / new_z).clamp(-1.5, 1.5);
        self.zoom_target = new_z;
        if new_z <= 1.01 {
            self.pan_target_x = 0.0;
            self.pan_target_y = 0.0;
        }
    }

    /// Smoothly toggle Fit (`100%`) <-> `200%` on left double-click over the video canvas!
    pub fn toggle_dblclick_zoom(&mut self, cursor_nx: f32, cursor_ny: f32) {
        if self.zoom_target > 1.08 || self.pan_target_x.abs() > 0.02 || self.pan_target_y.abs() > 0.02 {
            self.reset_zoom_pan();
        } else {
            self.zoom_target = 2.0;
            self.pan_target_x = (-cursor_nx * 0.5).clamp(-0.6, 0.6);
            self.pan_target_y = (-cursor_ny * 0.5).clamp(-0.6, 0.6);
        }
    }

    /// Set video zoom directly (e.g. from top Zoom menu presets `50%..400%` or `F`/`0`).
    pub fn set_zoom_target(&mut self, target_scale: f32) {
        let z = target_scale.clamp(0.25, 16.0);
        self.zoom_target = z;
        if z <= 1.01 {
            self.pan_target_x = 0.0;
            self.pan_target_y = 0.0;
        }
    }

    pub fn reset_zoom_pan(&mut self) {
        self.zoom_target = 1.0;
        self.pan_target_x = 0.0;
        self.pan_target_y = 0.0;
    }

    /// Direct 1:1 mouse drag pan across the video preview canvas.
    pub fn pan_by_drag(&mut self, dx_dip: f32, dy_dip: f32, canvas_w: f32, canvas_h: f32) {
        let cw = canvas_w.max(64.0);
        let ch = canvas_h.max(64.0);
        let z = self.zoom_scale.max(0.5);
        let limit = ((z - 0.5).max(0.25)).min(2.0);
        self.pan_target_x = (self.pan_target_x + dx_dip / (cw * z)).clamp(-limit, limit);
        self.pan_target_y = (self.pan_target_y + dy_dip / (ch * z)).clamp(-limit, limit);
        self.pan_x = self.pan_target_x;
        self.pan_y = self.pan_target_y;
        if let Some(mpv) = self.player.as_ref() {
            mpv.set_zoom_pan((self.zoom_scale as f64).log2(), self.pan_x as f64, self.pan_y as f64);
        }
    }

    /// Returns true while smooth video zoom/pan easing is in motion.
    pub fn zoom_anim_active(&self) -> bool {
        (self.zoom_scale - self.zoom_target).abs() > 0.002
            || (self.pan_x - self.pan_target_x).abs() > 0.0005
            || (self.pan_y - self.pan_target_y).abs() > 0.0005
    }

    /// Advance silky 60FPS ease-out interpolation for video zoom & pan and push to `libmpv` GPU!
    pub fn tick_zoom_pan(&mut self, dt_sec: f32) -> bool {
        if !self.zoom_anim_active() {
            return false;
        }
        let k = 1.0 - (-22.0 * dt_sec.clamp(0.001, 0.05)).exp();
        self.zoom_scale += (self.zoom_target - self.zoom_scale) * k;
        self.pan_x += (self.pan_target_x - self.pan_x) * k;
        self.pan_y += (self.pan_target_y - self.pan_y) * k;
        if (self.zoom_scale - self.zoom_target).abs() <= 0.002 {
            self.zoom_scale = self.zoom_target;
        }
        if (self.pan_x - self.pan_target_x).abs() <= 0.0005 {
            self.pan_x = self.pan_target_x;
        }
        if (self.pan_y - self.pan_target_y).abs() <= 0.0005 {
            self.pan_y = self.pan_target_y;
        }
        if let Some(mpv) = self.player.as_ref() {
            mpv.set_zoom_pan((self.zoom_scale as f64).log2(), self.pan_x as f64, self.pan_y as f64);
        }
        true
    }

    /// Take the latest asynchronously sampled scope RGBA frame (~6.7 Hz when Inspector Scope is visible,
    /// 0 Hz when hidden so 4K/8K video playback never stalls the GPU or UI thread!).
    pub fn poll_live_scope_rgba(&mut self, scope_visible: bool) -> Option<(u32, u32, Vec<u8>)> {
        let mpv = self.player.as_ref()?;
        mpv.set_scope_enabled(scope_visible);
        if !scope_visible {
            return None;
        }
        if self.scope_dirty {
            mpv.kick_scope_sample();
        }
        let res = mpv.take_live_scope_rgba();
        if res.is_some() {
            self.scope_dirty = false;
        }
        res
    }

    pub fn open(&mut self, path: &Path, video_hwnd: Option<isize>) -> bool {
        let next_raw_hevc = jojiu_codec::mpv_dec::MpvPlayer::needs_raw_hevc_demuxer(path);
        // FAST ZERO-WHITE-BOX REUSE: When switching between container videos on the same embedded
        // GPU swapchain, reuse the warm `libmpv` instance via `loadfile replace` instead of tearing
        // down & recreating the DXGI swapchain!
        if self.embedded_gpu
            && self.player.is_some()
            && self.raw_hevc_active == next_raw_hevc
            && self.video_hwnd_cached == video_hwnd
        {
            if let Some(mpv) = self.player.as_ref() {
                if mpv.load_file_replace(path, self.hwdec) {
                    self.path = Some(path.to_path_buf());
                    self.playing = false;
                    self.time_sec = 0.0;
                    self.synced_time_sec = 0.0;
                    self.last_time_sync_at = Instant::now();
                    self.duration_sec = 0.0;
                    self.video_dims = (0, 0);
                    self.chroma_label.clear();
                    self.source_bits = 8;
                    self.color_detected = false;
                    self.source_is_hdr = false;
                    self.hdr_transfer_label.clear();
                    self.hdr_primaries_label.clear();
                    self.rot_deg = 0;
                    self.flip_h = false;
                    self.flip_v = false;
                    self.zoom_scale = 1.0;
                    self.zoom_target = 1.0;
                    self.pan_x = 0.0;
                    self.pan_y = 0.0;
                    self.pan_target_x = 0.0;
                    self.pan_target_y = 0.0;
                    self.dragging_pan = false;
                    self.dragging_seek = false;
                    self.dragging_vol = false;
                    self.speed = 1.0;
                    mpv.set_speed(1.0);
                    mpv.sync_gpu_shaders(false, false, self.false_color_mode);
                    mpv.kick_scope_sample();
                    self.scope_dirty = true;
                    self.last_poll = Instant::now() - Duration::from_millis(100);
                    return true;
                }
            }
        }

        self.stop();
        self.video_hwnd_cached = video_hwnd;
        let mpv_res = if let Some(wid) = video_hwnd.filter(|&h| h != 0) {
            jojiu_codec::mpv_dec::MpvPlayer::open_embedded_hwnd_full(
                path,
                wid,
                self.muted,
                self.volume,
                self.hwdec,
                false,
                self.system_hdr_display,
                false,
                self.display_max_nits,
                self.monitor_bits,
                self.rot_deg,
                self.flip_h,
                self.flip_v,
                self.false_color_mode,
                0.0,
            )
            .or_else(|_| {
                jojiu_codec::mpv_dec::MpvPlayer::open_with_wakeup(
                    path,
                    3840,
                    2160,
                    self.muted,
                    self.volume,
                    self.hwdec,
                    None,
                )
            })
        } else {
            jojiu_codec::mpv_dec::MpvPlayer::open_with_wakeup(
                path,
                3840,
                2160,
                self.muted,
                self.volume,
                self.hwdec,
                None,
            )
        };
        if let Ok(mpv) = mpv_res {
            mpv.set_paused(true);
            mpv.set_speed(self.speed as f64);
            mpv.sync_gpu_shaders(self.flip_h, self.flip_v, self.false_color_mode);
            self.embedded_gpu = mpv.is_embedded_gpu();
            self.first_frame_ready = !self.embedded_gpu;
            self.raw_hevc_active = next_raw_hevc;
            self.active_hdr_csp = false;
            self.duration_sec = mpv.duration();
            self.fps = mpv.fps();
            self.time_sec = 0.0;
            self.synced_time_sec = 0.0;
            self.last_time_sync_at = Instant::now();
            self.playing = false;
            self.scope_dirty = true;
            self.last_scope_grab = Instant::now() - Duration::from_secs(1);
            self.path = Some(path.to_path_buf());
            self.player = Some(mpv);
            self.last_poll = Instant::now() - Duration::from_millis(100);
            true
        } else {
            false
        }
    }

    /// Hot-reopen embedded GPU `libmpv` at the exact timestamp `self.time_sec` when switching
    /// hardware/software decode or DXGI PQ <-> sRGB HDR output swapchain colorspace.
    pub fn reopen_embedded_full(&mut self) {
        let (Some(path), Some(wid)) = (self.path.clone(), self.video_hwnd_cached.filter(|&h| h != 0)) else {
            return;
        };
        let resume_t = self.time_sec as f64;
        let was_playing = self.playing;
        let want_hdr_csp = self.hdr_mode && self.system_hdr_display;
        self.first_frame_ready = false;
        self.video_dims = (0, 0);
        if let Some(old) = self.player.take() {
            drop(old);
        }
        if let Ok(mpv) = jojiu_codec::mpv_dec::MpvPlayer::open_embedded_hwnd_full(
            &path,
            wid,
            self.muted,
            self.volume,
            self.hwdec,
            self.hdr_mode,
            self.system_hdr_display,
            self.source_is_hdr,
            self.display_max_nits,
            self.monitor_bits,
            self.rot_deg,
            self.flip_h,
            self.flip_v,
            self.false_color_mode,
            resume_t,
        ) {
            mpv.set_speed(self.speed as f64);
            mpv.sync_gpu_shaders(self.flip_h, self.flip_v, self.false_color_mode);
            mpv.set_zoom_pan((self.zoom_scale as f64).log2(), self.pan_x as f64, self.pan_y as f64);
            mpv.set_paused(!was_playing);
            mpv.kick_scope_sample();
            self.active_hdr_csp = want_hdr_csp;
            self.embedded_gpu = mpv.is_embedded_gpu();
            self.synced_time_sec = resume_t as f32;
            self.last_time_sync_at = Instant::now();
            self.scope_dirty = true;
            self.player = Some(mpv);
            self.last_poll = Instant::now() - Duration::from_millis(100);
        }
    }

    pub fn poll_frame(&mut self) -> Option<FrameImage> {
        let mpv = self.player.as_ref()?;

        // Silky 60 FPS continuous playhead needle interpolation between libmpv property polls!
        if self.playing && !self.dragging_seek {
            let est = self.synced_time_sec + self.last_time_sync_at.elapsed().as_secs_f32() * self.speed;
            let cap = if self.duration_sec > 0.1 { self.duration_sec } else { est };
            self.time_sec = est.clamp(0.0, cap);
        }

        let poll_ms = if !self.first_frame_ready || self.video_dims.0 == 0 { 16 } else { 80 };
        if self.last_poll.elapsed() >= Duration::from_millis(poll_ms) {
            self.last_poll = Instant::now();
            if self.duration_sec <= 0.1 {
                let d = mpv.duration();
                if d > 0.1 {
                    self.duration_sec = d;
                }
            }
            let f = mpv.fps();
            if f >= 1.0 {
                self.fps = f;
            }
            if self.video_dims.0 == 0 {
                if let Some((vw, vh)) = mpv.video_dims() {
                    self.video_dims = (vw, vh);
                    self.first_frame_ready = true;
                    self.scope_dirty = true;
                    if self.rot_deg != 0 || self.flip_h || self.flip_v || self.false_color_mode != 0 {
                        mpv.apply_video_transform(self.rot_deg, self.flip_h, self.flip_v, self.false_color_mode);
                    }
                }
            }
            if self.chroma_label.is_empty() {
                if let Some((cl, bits)) = mpv.pixel_format_and_chroma() {
                    self.chroma_label = cl;
                    self.source_bits = bits;
                }
            }
            // Auto-detect accurate SDR vs HDR (PQ / HLG / Dolby Vision / BT.2020) stream metadata
            if !self.color_detected {
                if let Some(info) = mpv.detect_color_info() {
                    self.color_detected = true;
                    self.source_is_hdr = info.is_hdr;
                    self.hdr_mode = info.is_hdr && self.system_hdr_display;
                    self.hdr_transfer_label = info.transfer;
                    self.hdr_primaries_label = info.primaries;
                    let want_hdr_csp = self.hdr_mode && self.system_hdr_display;
                    if self.embedded_gpu && self.system_hdr_display && want_hdr_csp != self.active_hdr_csp {
                        self.reopen_embedded_full();
                        return None;
                    } else if let Some(mpv) = self.player.as_ref() {
                        mpv.apply_color_pipeline(
                            self.hdr_mode,
                            self.system_hdr_display,
                            self.source_is_hdr,
                            self.display_max_nits,
                            self.monitor_bits,
                        );
                        mpv.kick_scope_sample();
                    }
                    self.scope_dirty = true;
                }
            }
            let t = mpv.time_pos();
            if t >= 0.0 && !self.dragging_seek {
                self.synced_time_sec = t;
                self.last_time_sync_at = Instant::now();
                if !self.playing || (self.time_sec - t).abs() > 0.18 {
                    self.time_sec = t;
                }
            }
            // Auto-reset playhead cleanly to 00:00:00:00 and pause when playback finishes!
            let reached_end = self.playing
                && (mpv.is_eof()
                    || (self.duration_sec > 0.25 && self.time_sec >= self.duration_sec - 0.08));
            if reached_end {
                self.playing = false;
                self.time_sec = 0.0;
                self.synced_time_sec = 0.0;
                self.last_time_sync_at = Instant::now();
                mpv.set_paused(true);
                mpv.seek_absolute(0.0);
            }
        }
        // Zero-copy embedded GPU mode presents frames directly on D3D11 SwapChain at native refresh rate!
        if self.embedded_gpu {
            return None;
        }
        let f = mpv.take_latest_frame()?;
        if f.seq == self.last_seq || f.width == 0 || f.height == 0 {
            return None;
        }
        self.last_seq = f.seq;
        Some(FrameImage {
            width: f.width,
            height: f.height,
            full_width: f.width,
            full_height: f.height,
            pixels: PixelBuffer::Rgba8(f.rgba),
            color_space: ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: "Video (libmpv)".into(),
                backend_label: if self.hwdec { "libmpv HWDec" } else { "libmpv SW" }.into(),
                source_bits: self.source_bits,
                ..Default::default()
            },
        })
    }

    pub fn apply_action(&mut self, act: VideoAction) {
        let Some(mpv) = self.player.as_mut() else { return; };
        match act {
            VideoAction::TogglePlay => {
                if !self.playing && (mpv.is_eof() || (self.duration_sec > 0.25 && self.time_sec >= self.duration_sec - 0.1)) {
                    self.time_sec = 0.0;
                    self.synced_time_sec = 0.0;
                    mpv.seek_absolute(0.0);
                }
                self.playing = !self.playing;
                self.synced_time_sec = self.time_sec;
                self.last_time_sync_at = Instant::now();
                mpv.set_paused(!self.playing);
            }
            VideoAction::StepBack => {
                let target = (self.time_sec - 5.0).max(0.0);
                self.time_sec = target;
                self.synced_time_sec = target;
                self.last_time_sync_at = Instant::now();
                mpv.seek_relative(-5.0);
                self.scope_dirty = true;
            }
            VideoAction::StepForward => {
                let dur = self.duration_sec.max(self.time_sec + 5.0);
                let target = (self.time_sec + 5.0).min(dur);
                self.time_sec = target;
                self.synced_time_sec = target;
                self.last_time_sync_at = Instant::now();
                mpv.seek_relative(5.0);
                self.scope_dirty = true;
            }
            VideoAction::ToggleMute => {
                self.muted = !self.muted;
                mpv.set_mute(self.muted);
            }
            VideoAction::ToggleHwDec => {
                self.hwdec = !self.hwdec;
                if self.embedded_gpu {
                    self.reopen_embedded_full();
                } else if let Some(mpv) = self.player.as_ref() {
                    mpv.set_hwdec(self.hwdec);
                    mpv.apply_video_transform(self.rot_deg, self.flip_h, self.flip_v, self.false_color_mode);
                    mpv.apply_color_pipeline(
                        self.hdr_mode,
                        self.system_hdr_display,
                        self.source_is_hdr,
                        self.display_max_nits,
                        self.monitor_bits,
                    );
                }
                self.scope_dirty = true;
            }
            VideoAction::ToggleHdr => {
                self.hdr_mode = !self.hdr_mode;
                let want_hdr_csp = self.hdr_mode && self.system_hdr_display;
                if self.embedded_gpu && self.system_hdr_display && want_hdr_csp != self.active_hdr_csp {
                    self.reopen_embedded_full();
                } else if let Some(mpv) = self.player.as_ref() {
                    mpv.apply_color_pipeline(
                        self.hdr_mode,
                        self.system_hdr_display,
                        self.source_is_hdr || self.hdr_mode,
                        self.display_max_nits,
                        self.monitor_bits,
                    );
                    mpv.kick_scope_sample();
                }
                self.scope_dirty = true;
            }
            VideoAction::ToggleSpeedMenu => {
                self.speed_menu_open = !self.speed_menu_open;
                if !self.speed_menu_open {
                    self.custom_speed_editing = false;
                }
            }
            VideoAction::SetSpeed(s) => {
                let clamped = s.clamp(0.25, 8.0);
                self.synced_time_sec = self.time_sec;
                self.last_time_sync_at = Instant::now();
                self.speed = clamped;
                self.speed_menu_open = false;
                self.custom_speed_editing = false;
                mpv.set_speed(clamped as f64);
            }
            VideoAction::StartCustomSpeed => {
                self.custom_speed_editing = true;
                self.custom_speed_text = format!("{:.2}", self.speed)
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string();
            }
            VideoAction::NoOp => {}
            VideoAction::ExportFrame => {}
            VideoAction::SeekRatio(r) => {
                let dur = self.duration_sec.max(0.1);
                let target = (r.clamp(0.0, 1.0) * dur) as f64;
                self.time_sec = target as f32;
                self.synced_time_sec = target as f32;
                self.last_time_sync_at = Instant::now();
                mpv.seek_fast(target);
                self.scope_dirty = true;
            }
            VideoAction::VolumeRatio(r) => {
                self.volume = r.clamp(0.0, 1.0);
                self.muted = self.volume <= 0.005;
                mpv.set_volume((self.volume * 100.0) as f64);
                mpv.set_mute(self.muted);
            }
            VideoAction::ReturnToFilmstrip => {}
        }
    }

    /// Premiere Pro (PR)-style dual-tier Video Transport & Ruler Timeline Bar (`height = 60px`):
    /// - Upper tier: PR calibrated time ruler with major/minor tick graduations + blue shield playhead needle
    /// - Lower tier: `[返回预览图]` toggle, `⏮ / ▶⏸ / ⏭`, `HH:MM:SS:FF` start & end timecodes, volume, HW/SW
    pub fn emit_bar(
        &mut self,
        bar_rect: RectF,
        canvas_right: f32,
        mouse_x: f32,
        mouse_y: f32,
        pal: ViewerPalette,
        lang: AppLang,
        filmstrip_visible: bool,
        cmds: &mut Vec<UiDrawCmd>,
    ) -> Vec<(RectF, VideoAction)> {
        let mut hits = Vec::new();
        cmds.push(UiDrawCmd::FillRect { rect: bar_rect, color: pal.bg_panel, radius: 0.0 });
        cmds.push(UiDrawCmd::Line {
            x0: bar_rect.x,
            y0: bar_rect.y,
            x1: bar_rect.right(),
            y1: bar_rect.y,
            color: pal.border_strong,
            stroke_width: 1.0,
        });

        let dur = self.duration_sec.max(0.1);
        let cur = self.time_sec.clamp(0.0, dur);
        let frac = (cur / dur).clamp(0.0, 1.0);

        // === Upper Tier: Premiere Pro Ruler Track aligned strictly to `space::SECTION` (12px) left & right ===
        let ruler_x = bar_rect.x + space::SECTION;
        let ruler_w = (bar_rect.w - space::SECTION * 2.0).max(120.0);
        let ruler_y = bar_rect.y + space::TIGHT;
        let ruler_h = 24.0;
        let seek_r = RectF::new(ruler_x, ruler_y, ruler_w, ruler_h);
        self.seek_track = Some(seek_r);

        // Dark PR ruler well
        cmds.push(UiDrawCmd::FillRect {
            rect: seek_r,
            color: ColorF::from_u8(20, 22, 26, 255),
            radius: 4.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: seek_r,
            color: pal.border_subtle,
            radius: 4.0,
            stroke_width: 1.0,
        });

        // Subtle played progress fill along bottom 4px of ruler
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(seek_r.x + 1.0, seek_r.bottom() - 4.0, ((seek_r.w - 2.0) * frac).max(0.0), 3.0),
            color: ColorF::from_u8(46, 134, 244, 210),
            radius: 1.5,
        });

        // Calibrated PR ruler ticks (major ticks every 10% with micro timecode + minor ticks every 2%)
        let major_count = ((ruler_w / 100.0).floor() as usize).clamp(4, 12);
        let sub_per_major = 5usize;
        let total_ticks = major_count * sub_per_major;
        for i in 0..=total_ticks {
            let t = i as f32 / total_ticks as f32;
            let tx = seek_r.x + 2.0 + t * (seek_r.w - 4.0);
            let is_major = i % sub_per_major == 0;
            let tick_h = if is_major { 9.0 } else { 4.5 };
            cmds.push(UiDrawCmd::Line {
                x0: tx,
                y0: seek_r.bottom() - tick_h - 3.0,
                x1: tx,
                y1: seek_r.bottom() - 3.0,
                color: if is_major {
                    ColorF::from_u8(152, 160, 174, 210)
                } else {
                    ColorF::from_u8(94, 100, 112, 165)
                },
                stroke_width: 1.0,
            });
            if is_major && i < total_ticks && ruler_w >= 460.0 {
                let tick_sec = t * dur;
                let lbl_x = if i == 0 { tx + 10.0 } else { tx + 4.0 };
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(lbl_x, seek_r.y + 1.0, 68.0, 11.0),
                    text: fmt_timecode(tick_sec, self.fps),
                    font_size: 8.5,
                    color: ColorF::from_u8(136, 144, 158, 210),
                    bold: false,
                    align: TextAlign::Left,
                });
            }
        }

        // PR Blue Playhead Shield + Vertical Needle
        let px = seek_r.x + 2.0 + frac * (seek_r.w - 4.0);
        let shield = vec![
            (px - 5.5, seek_r.y + 1.0),
            (px + 5.5, seek_r.y + 1.0),
            (px + 5.5, seek_r.y + 7.5),
            (px, seek_r.y + 12.0),
            (px - 5.5, seek_r.y + 7.5),
        ];
        cmds.push(UiDrawCmd::FillPolygon {
            points: shield,
            color: ColorF::from_u8(54, 148, 255, 255),
        });
        cmds.push(UiDrawCmd::Line {
            x0: px,
            y0: seek_r.y + 11.0,
            x1: px,
            y1: seek_r.bottom(),
            color: ColorF::from_u8(54, 148, 255, 255),
            stroke_width: 1.6,
        });
        let click_ratio = ((mouse_x - seek_r.x) / seek_r.w.max(1.0)).clamp(0.0, 1.0);
        hits.push((seek_r, VideoAction::SeekRatio(click_ratio)));

        // === Lower Tier: Proximity-grouped Controls aligned strictly to `space::SECTION` (12px) outer edges ===
        // Left Group (8px): Filmstrip Toggle + Current Timecode
        // Center Group (4px): ⏮ ▶ ⏭
        // Right Groups (16px inter-group gap): [Duration + 8px + Mute + 6px + Volume]  16px  [Export + 6px + HDR/SDR + 6px + HW/SW]
        let cy = bar_rect.y + 44.0;
        let mut cx = bar_rect.x + space::SECTION;

        // Collapse/Expand preview filmstrip toggle button (收缩/展开形式)
        let ret_r = RectF::new(cx, cy - 12.0, 88.0, 24.0);
        cmds.push(UiDrawCmd::FillRect {
            rect: ret_r,
            color: if filmstrip_visible {
                pal.accent
            } else if ret_r.contains(mouse_x, mouse_y) {
                pal.bg_card_hover
            } else {
                pal.bg_capsule
            },
            radius: 12.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: ret_r,
            color: if filmstrip_visible { pal.accent } else { pal.border_strong },
            radius: 12.0,
            stroke_width: 1.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: ret_r,
            text: if filmstrip_visible { lang.t("v_hide_strip") } else { lang.t("v_show_strip") }.into(),
            font_size: 11.0,
            color: if filmstrip_visible { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary },
            bold: filmstrip_visible,
            align: TextAlign::Center,
        });
        hits.push((ret_r, VideoAction::ReturnToFilmstrip));
        cx = ret_r.right() + space::ITEM;

        // Current Timecode (`00:00:00:00`, PR blue readout!)
        let show_cur_tc = bar_rect.w >= 540.0;
        let left_end = if show_cur_tc {
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(cx, cy - 11.0, 80.0, 22.0),
                text: fmt_timecode(cur, self.fps),
                font_size: 12.0,
                color: pal.badge_blue,
                bold: true,
                align: TextAlign::Left,
            });
            cx + 80.0
        } else {
            cx
        };

        // Right core action cluster width: [HW 48] + [HDR 46] + [Speed 48] + [Export 62] + gaps = 222px
        let right_core_w = 48.0 + 46.0 + 48.0 + 62.0 + space::ITEM_SM * 3.0 + space::SECTION;
        let transport_w = 38.0 + 32.0 + 38.0 + space::TIGHT * 2.0; // 116px
        let ideal_center = bar_rect.x + (bar_rect.w - transport_w) * 0.5;
        let max_tx = (bar_rect.right() - right_core_w - transport_w - space::ITEM).max(left_end + space::ITEM);
        let mut tx = ideal_center.min(max_tx).max(left_end + space::ITEM);
        for (lbl, bw, act, active) in [
            ("-5s", 38.0_f32, VideoAction::StepBack, false),
            ("", 32.0_f32, VideoAction::TogglePlay, self.playing),
            ("+5s", 38.0_f32, VideoAction::StepForward, false),
        ] {
            let r = RectF::new(tx, cy - 12.0, bw, 24.0);
            cmds.push(UiDrawCmd::FillRect {
                rect: r,
                color: if active { pal.accent } else if r.contains(mouse_x, mouse_y) { pal.bg_card_hover } else { pal.bg_capsule },
                radius: 12.0,
            });
            if lbl.is_empty() {
                crate::material_icons::emit_icon(
                    cmds,
                    r,
                    16.0,
                    ColorF::rgba(1.0, 1.0, 1.0, 1.0),
                    if self.playing { crate::material_icons::PAUSE } else { crate::material_icons::PLAY_ARROW },
                );
            } else {
                cmds.push(UiDrawCmd::Text {
                    rect: r,
                    text: lbl.into(),
                    font_size: 10.5,
                    color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
                    bold: true,
                    align: TextAlign::Center,
                });
            }
            hits.push((r, act));
            tx += bw + space::TIGHT;
        }
        let transport_right = tx;

        // Right Action Cluster (peer gap = `space::ITEM_SM` = 6px, outer right edge = `space::SECTION` = 12px)
        let mut rx = bar_rect.right() - space::SECTION;
        let hw_w = 48.0;
        rx -= hw_w;
        let hw_r = RectF::new(rx, cy - 12.0, hw_w, 24.0);
        cmds.push(UiDrawCmd::FillRect {
            rect: hw_r,
            color: if self.hwdec { pal.accent } else { pal.bg_capsule },
            radius: 12.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: hw_r,
            text: if self.hwdec { lang.t("v_hw") } else { lang.t("v_sw") }.into(),
            font_size: 11.0,
            color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
            bold: self.hwdec,
            align: TextAlign::Center,
        });
        hits.push((hw_r, VideoAction::ToggleHwDec));

        // HDR / SDR mode toggle button (strictly `HDR` or `SDR`)
        let hdr_w = 46.0;
        rx -= space::ITEM_SM + hdr_w;
        let hdr_r = RectF::new(rx, cy - 12.0, hdr_w, 24.0);
        cmds.push(UiDrawCmd::FillRect {
            rect: hdr_r,
            color: if self.hdr_mode {
                ColorF::from_u8(212, 134, 24, 255)
            } else if hdr_r.contains(mouse_x, mouse_y) {
                pal.bg_card_hover
            } else {
                pal.bg_capsule
            },
            radius: 12.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: hdr_r,
            color: if self.hdr_mode { ColorF::from_u8(245, 180, 66, 255) } else { pal.border_strong },
            radius: 12.0,
            stroke_width: 1.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: hdr_r,
            text: if self.hdr_mode { "HDR" } else { "SDR" }.into(),
            font_size: 11.0,
            color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
            bold: self.hdr_mode,
            align: TextAlign::Center,
        });
        hits.push((hdr_r, VideoAction::ToggleHdr));

        // Playback Speed Selector (`0.5x` .. `3.0x` + Custom; double-click resets to 1.0x!)
        let spd_w = 48.0;
        rx -= space::ITEM_SM + spd_w;
        let spd_r = RectF::new(rx, cy - 12.0, spd_w, 24.0);
        self.speed_btn_rect = Some(spd_r);
        let spd_active = (self.speed - 1.0).abs() > 0.01;
        let spd_lbl = if (self.speed - self.speed.round()).abs() < 0.01 {
            format!("{:.1}x", self.speed)
        } else {
            let s = format!("{:.2}", self.speed);
            format!("{}x", s.trim_end_matches('0'))
        };
        cmds.push(UiDrawCmd::FillRect {
            rect: spd_r,
            color: if self.speed_menu_open {
                pal.accent
            } else if spd_active {
                ColorF::from_u8(46, 108, 186, 240)
            } else if spd_r.contains(mouse_x, mouse_y) {
                pal.bg_card_hover
            } else {
                pal.bg_capsule
            },
            radius: 12.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: spd_r,
            color: if self.speed_menu_open || spd_active { pal.accent } else { pal.border_strong },
            radius: 12.0,
            stroke_width: 1.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: spd_r,
            text: spd_lbl,
            font_size: 10.6,
            color: ColorF::rgba(1.0, 1.0, 1.0, 0.96),
            bold: self.speed_menu_open || spd_active,
            align: TextAlign::Center,
        });
        hits.push((spd_r, VideoAction::ToggleSpeedMenu));

        if self.speed_menu_alpha > 0.02 {
            let sa_v = self.speed_menu_alpha.clamp(0.0, 1.0);
            let ssa = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * sa_v);
            let insp_space = bar_rect.right() - canvas_right;
            const SPEED_GRID: [(f32, &str); 14] = [
                (3.0, "3.0x"),   (2.5, "2.5x"),
                (2.0, "2.0x"),   (1.75, "1.75x"),
                (1.6, "1.6x"),   (1.5, "1.5x"),
                (1.4, "1.4x"),   (1.3, "1.3x"),
                (1.25, "1.25x"), (1.2, "1.2x"),
                (1.1, "1.1x"),   (1.0, "1.0x"),
                (0.75, "0.75x"), (0.5, "0.5x"),
            ];
            if insp_space >= 164.0 {
                let pop_w = 156.0_f32;
                let row_h = 26.0_f32;
                let custom_h = 28.0_f32;
                let pad = 8.0_f32;
                let pop_h = pad * 2.0 + 7.0 * row_h + 6.0 + custom_h;
                let pop_x = (spd_r.x + (spd_r.w - pop_w) * 0.5)
                    .max(canvas_right + 4.0)
                    .min(bar_rect.right() - pop_w - 8.0);
                let pop_y = (bar_rect.y - pop_h - 4.0).max(8.0);
                let pop_r = RectF::new(pop_x, pop_y, pop_w, pop_h);
                cmds.push(UiDrawCmd::FillRect {
                    rect: pop_r,
                    color: ssa(ColorF::from_u8(28, 30, 36, 248)),
                    radius: 10.0,
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: pop_r,
                    color: ssa(pal.border_strong),
                    radius: 10.0,
                    stroke_width: 1.1,
                });
                let col_w = (pop_w - pad * 2.0 - 6.0) * 0.5;
                for (idx, &(val, label)) in SPEED_GRID.iter().enumerate() {
                    let row = idx / 2;
                    let col = idx % 2;
                    let ir = RectF::new(
                        pop_r.x + pad + col as f32 * (col_w + 6.0),
                        pop_r.y + pad + row as f32 * row_h,
                        col_w,
                        row_h - 2.0,
                    );
                    let active = (self.speed - val).abs() < 0.015;
                    let hov = ir.contains(mouse_x, mouse_y);
                    if hov {
                        cmds.push(UiDrawCmd::FillRect {
                            rect: ir,
                            color: ssa(pal.bg_card_hover),
                            radius: 6.0,
                        });
                    }
                    cmds.push(UiDrawCmd::Text {
                        rect: ir,
                        text: label.into(),
                        font_size: 11.8,
                        color: ssa(if active {
                            ColorF::from_u8(240, 78, 96, 255)
                        } else {
                            ColorF::rgba(1.0, 1.0, 1.0, 0.94)
                        }),
                        bold: active,
                        align: TextAlign::Center,
                    });
                    if self.speed_menu_open {
                        hits.push((ir, VideoAction::SetSpeed(val)));
                    }
                }
                // Bottom `[ 自定义 ]` / Inline Custom Speed Input button
                let cust_r = RectF::new(pop_r.x + pad, pop_r.bottom() - pad - custom_h, pop_w - pad * 2.0, custom_h);
                let cust_hov = cust_r.contains(mouse_x, mouse_y);
                cmds.push(UiDrawCmd::FillRect {
                    rect: cust_r,
                    color: ssa(if self.custom_speed_editing {
                        pal.bg_panel
                    } else if cust_hov {
                        pal.bg_card_hover
                    } else {
                        ColorF::from_u8(38, 41, 48, 220)
                    }),
                    radius: 6.0,
                });
                cmds.push(UiDrawCmd::StrokeRect {
                    rect: cust_r,
                    color: ssa(if self.custom_speed_editing { pal.accent } else { pal.border_strong }),
                    radius: 6.0,
                    stroke_width: if self.custom_speed_editing { 1.3 } else { 1.0 },
                });
                let cust_txt = if self.custom_speed_editing {
                    format!("{}|x", self.custom_speed_text)
                } else if lang.is_zh() {
                    "自定义".into()
                } else {
                    "Custom".into()
                };
                cmds.push(UiDrawCmd::Text {
                    rect: cust_r,
                    text: cust_txt,
                    font_size: 11.5,
                    color: ssa(if self.custom_speed_editing { pal.badge_blue } else { pal.text_primary }),
                    bold: self.custom_speed_editing,
                    align: TextAlign::Center,
                });
                if self.speed_menu_open {
                    hits.push((cust_r, if self.custom_speed_editing { VideoAction::NoOp } else { VideoAction::StartCustomSpeed }));
                }
            } else {
                // Inspector collapsed: inline quick speed strip inside ruler bar (zero overlap with video!)
                let quick: [(f32, &str); 6] = [(0.5, "0.5x"), (0.75, "0.75x"), (1.0, "1.0x"), (1.5, "1.5x"), (2.0, "2.0x"), (3.0, "3.0x")];
                let seg_w = 40.0_f32;
                let pop_w = seg_w * quick.len() as f32 + 12.0;
                let pop_h = 24.0_f32;
                let pop_x = (spd_r.right() - pop_w).max(bar_rect.x + 12.0);
                let pop_y = bar_rect.y + 4.0;
                let pop_r = RectF::new(pop_x, pop_y, pop_w, pop_h);
                cmds.push(UiDrawCmd::FillRect { rect: pop_r, color: ssa(ColorF::from_u8(22, 25, 31, 248)), radius: 12.0 });
                cmds.push(UiDrawCmd::StrokeRect { rect: pop_r, color: ssa(pal.accent), radius: 12.0, stroke_width: 1.2 });
                for (idx, &(val, label)) in quick.iter().enumerate() {
                    let ir = RectF::new(pop_r.x + 6.0 + idx as f32 * seg_w, pop_r.y + 2.0, seg_w - 2.0, pop_h - 4.0);
                    let active = (self.speed - val).abs() < 0.015;
                    if active || ir.contains(mouse_x, mouse_y) {
                        cmds.push(UiDrawCmd::FillRect { rect: ir, color: ssa(if active { pal.accent } else { pal.bg_card_hover }), radius: 9.0 });
                    }
                    cmds.push(UiDrawCmd::Text { rect: ir, text: label.into(), font_size: 10.0, color: ssa(ColorF::rgba(1.0, 1.0, 1.0, 0.96)), bold: active, align: TextAlign::Center });
                    if self.speed_menu_open {
                        hits.push((ir, VideoAction::SetSpeed(val)));
                    }
                }
            }
        }

        // Single-Frame Lossless PNG Export button
        let exp_w = 62.0;
        rx -= space::ITEM_SM + exp_w;
        let exp_r = RectF::new(rx, cy - 12.0, exp_w, 24.0);
        cmds.push(UiDrawCmd::FillRect {
            rect: exp_r,
            color: if exp_r.contains(mouse_x, mouse_y) { pal.accent } else { pal.bg_capsule },
            radius: 12.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: exp_r,
            color: pal.border_strong,
            radius: 12.0,
            stroke_width: 1.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: exp_r,
            text: lang.t("v_snap").into(),
            font_size: 11.0,
            color: if exp_r.contains(mouse_x, mouse_y) { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary },
            bold: false,
            align: TextAlign::Center,
        });
        hits.push((exp_r, VideoAction::ExportFrame));

        // Responsive Audio + Duration controls: NEVER collide with `-5s / ▶ / +5s` on narrow windows!
        self.vol_track = None;
        let avail_before_export = rx - transport_right;
        if avail_before_export >= 112.0 {
            let vol_w = if avail_before_export >= 198.0 { 68.0 } else { 44.0 };
            rx -= space::ITEM + vol_w;
            let vol_r = RectF::new(rx, cy - 10.0, vol_w, 20.0);
            self.vol_track = Some(vol_r);
            let eff_v = if self.muted { 0.0 } else { self.volume };
            cmds.push(UiDrawCmd::FillRect { rect: RectF::new(vol_r.x, cy - 2.5, vol_r.w, 5.0), color: pal.bg_card, radius: 2.5 });
            cmds.push(UiDrawCmd::FillRect {
                rect: RectF::new(vol_r.x, cy - 2.5, vol_r.w * eff_v, 5.0),
                color: pal.accent,
                radius: 2.5,
            });
            cmds.push(UiDrawCmd::Circle {
                cx: vol_r.x + vol_r.w * eff_v,
                cy,
                radius: 5.0,
                fill: Some(ColorF::rgba(1.0, 1.0, 1.0, 1.0)),
                stroke: Some((pal.accent, 1.2)),
            });
            let v_ratio = ((mouse_x - vol_r.x) / vol_r.w.max(1.0)).clamp(0.0, 1.0);
            hits.push((vol_r, VideoAction::VolumeRatio(v_ratio)));
        }

        let mute_w = 26.0;
        if rx - space::ITEM_SM - mute_w >= transport_right + 6.0 {
            rx -= space::ITEM_SM + mute_w;
            let mute_r = RectF::new(rx, cy - 12.0, mute_w, 24.0);
            cmds.push(UiDrawCmd::FillRect {
                rect: mute_r,
                color: if mute_r.contains(mouse_x, mouse_y) { pal.bg_card_hover } else { pal.bg_capsule },
                radius: 12.0,
            });
            crate::material_icons::emit_icon(
                cmds,
                mute_r,
                15.5,
                pal.text_primary,
                if self.muted || self.volume <= 0.005 {
                    crate::material_icons::VOLUME_OFF
                } else {
                    crate::material_icons::VOLUME_UP
                },
            );
            hits.push((mute_r, VideoAction::ToggleMute));
        }

        // End / Total Duration Timecode (`00:00:00:00`) — only shown when clear of center controls!
        let dur_w = 80.0;
        if rx - space::ITEM - dur_w >= transport_right + 8.0 {
            rx -= space::ITEM + dur_w;
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(rx, cy - 11.0, dur_w, 22.0),
                text: fmt_timecode(dur, self.fps),
                font_size: 12.0,
                color: pal.text_muted,
                bold: false,
                align: TextAlign::Right,
            });
        }

        hits
    }
}

/// SMPTE / Premiere Pro frame-accurate timecode `HH:MM:SS:FF` (`00:00:00:00`).
pub fn fmt_timecode(sec: f32, fps: f32) -> String {
    let f_rate = fps.clamp(1.0, 240.0).round() as u32;
    let total_frames = (sec.max(0.0) * f_rate as f32).floor() as u64;
    let ff = (total_frames % f_rate as u64) as u32;
    let total_secs = total_frames / f_rate as u64;
    let ss = (total_secs % 60) as u32;
    let mm = ((total_secs / 60) % 60) as u32;
    let hh = (total_secs / 3600) as u32;
    format!("{hh:02}:{mm:02}:{ss:02}:{ff:02}")
}

// =========================================================================
// PDF / AI / PPTX Multi-Page Floating Navigation Pill & 3-Mode View Menu
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocViewMode {
    /// 适合宽度滚动 (I): All pages expanded vertically; mouse wheel & Up/Down scroll smoothly
    ContinuousScroll,
    /// 适合一个整页 (O): Single full page fitted to viewport; mouse wheel or floating pill flips pages
    SinglePage,
    /// 阅读模式 (Ctrl+H): Single page full-screen distraction-free reading mode
    ReadingMode,
}

#[derive(Debug, Clone, Copy)]
pub enum PdfNavAction {
    PrevPage,
    NextPage,
    ToggleViewMenu,
    SetViewMode(DocViewMode),
}

#[allow(clippy::too_many_arguments)]
pub fn emit_pdf_nav_pill(
    canvas: RectF,
    cur_page: u32,
    total_pages: u32,
    view_mode: DocViewMode,
    view_menu_open: bool,
    view_menu_alpha: f32,
    mouse_x: f32,
    mouse_y: f32,
    pal: ViewerPalette,
    lang: AppLang,
    cmds: &mut Vec<UiDrawCmd>,
) -> Vec<(RectF, PdfNavAction)> {
    let mut hits = Vec::new();
    if total_pages == 0 {
        return hits;
    }
    let pill_w = 278.0;
    let pill_h = 34.0;
    let px = canvas.x + (canvas.w - pill_w) * 0.5;
    let py = canvas.bottom() - pill_h - space::SECTION;
    let pill = RectF::new(px, py, pill_w, pill_h);
    cmds.push(UiDrawCmd::FillRect { rect: pill, color: ColorF::from_u8(22, 24, 28, 235), radius: 17.0 });
    cmds.push(UiDrawCmd::StrokeRect { rect: pill, color: pal.border_strong, radius: 17.0, stroke_width: 1.0 });

    let prev_r = RectF::new(px + space::ITEM_SM, py + 5.0, 56.0, 24.0);
    let can_prev = cur_page > 0;
    cmds.push(UiDrawCmd::FillRect {
        rect: prev_r,
        color: if can_prev && prev_r.contains(mouse_x, mouse_y) { pal.accent } else { ColorF::from_u8(255, 255, 255, 18) },
        radius: 12.0,
    });
    cmds.push(UiDrawCmd::Text {
        rect: prev_r,
        text: lang.t("pdf_prev").into(),
        font_size: 11.0,
        color: if can_prev { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_muted },
        bold: false,
        align: TextAlign::Center,
    });
    if can_prev {
        hits.push((prev_r, PdfNavAction::PrevPage));
    }

    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(px + 64.0, py, 96.0, pill_h),
        text: format!("{} / {}", cur_page + 1, total_pages),
        font_size: 11.5,
        color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
        bold: true,
        align: TextAlign::Center,
    });

    let next_r = RectF::new(px + 162.0, py + 5.0, 56.0, 24.0);
    let can_next = cur_page + 1 < total_pages;
    cmds.push(UiDrawCmd::FillRect {
        rect: next_r,
        color: if can_next && next_r.contains(mouse_x, mouse_y) { pal.accent } else { ColorF::from_u8(255, 255, 255, 18) },
        radius: 12.0,
    });
    cmds.push(UiDrawCmd::Text {
        rect: next_r,
        text: lang.t("pdf_next").into(),
        font_size: 11.0,
        color: if can_next { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_muted },
        bold: false,
        align: TextAlign::Center,
    });
    if can_next {
        hits.push((next_r, PdfNavAction::NextPage));
    }

    // Subtle vertical divider before View-Mode expand button
    cmds.push(UiDrawCmd::Line {
        x0: px + 224.0,
        y0: py + 8.0,
        x1: px + 224.0,
        y1: py + pill_h - 8.0,
        color: pal.border_strong,
        stroke_width: 1.0,
    });

    // Expand View-Mode dropdown trigger button (视图模式 ▾)
    let mode_r = RectF::new(px + 230.0, py + 5.0, 42.0, 24.0);
    let mode_hov = mode_r.contains(mouse_x, mouse_y);
    cmds.push(UiDrawCmd::FillRect {
        rect: mode_r,
        color: if view_menu_open || mode_hov {
            pal.accent
        } else {
            ColorF::from_u8(255, 255, 255, 18)
        },
        radius: 12.0,
    });
    let mode_icon = match view_mode {
        DocViewMode::ContinuousScroll => "↕ ▾",
        DocViewMode::SinglePage => "▢ ▾",
        DocViewMode::ReadingMode => "⛶ ▾",
    };
    cmds.push(UiDrawCmd::Text {
        rect: mode_r,
        text: mode_icon.into(),
        font_size: 11.0,
        color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
        bold: view_menu_open,
        align: TextAlign::Center,
    });
    hits.push((mode_r, PdfNavAction::ToggleViewMenu));

    // Expanded 3-option popup menu with smooth fade-in/out!
    if view_menu_alpha > 0.02 {
        let va = view_menu_alpha.clamp(0.0, 1.0);
        let sva = |c: ColorF| ColorF::rgba(c.r, c.g, c.b, c.a * va);
        let menu_w = 228.0;
        let row_h = 34.0;
        let menu_h = row_h * 3.0 + 10.0;
        let mx = (mode_r.right() - menu_w).clamp(canvas.x + 8.0, (canvas.right() - menu_w - 8.0).max(canvas.x + 8.0));
        let my = (py - menu_h - 8.0).max(canvas.y + 8.0);
        let menu_r = RectF::new(mx, my, menu_w, menu_h);
        cmds.push(UiDrawCmd::FillRect {
            rect: menu_r,
            color: sva(ColorF::from_u8(36, 38, 43, 248)),
            radius: 7.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: menu_r,
            color: sva(pal.border_strong),
            radius: 7.0,
            stroke_width: 1.0,
        });

        let is_zh = lang.is_zh();
        let items: [(DocViewMode, &str, &str, &str); 3] = [
            (
                DocViewMode::ContinuousScroll,
                "↕",
                if is_zh { "适合宽度滚动(I)" } else { "Fit Width Scroll (I)" },
                "",
            ),
            (
                DocViewMode::SinglePage,
                "▢",
                if is_zh { "适合一个整页(O)" } else { "Fit Single Page (O)" },
                "",
            ),
            (
                DocViewMode::ReadingMode,
                "⛶",
                if is_zh { "阅读模式" } else { "Reading Mode" },
                "Ctrl+H",
            ),
        ];

        for (i, (m, icon, label, shortcut)) in items.into_iter().enumerate() {
            let rr = RectF::new(mx + 4.0, my + 5.0 + i as f32 * row_h, menu_w - 8.0, row_h);
            let active = view_mode == m;
            let hov = rr.contains(mouse_x, mouse_y);
            if hov {
                cmds.push(UiDrawCmd::FillRect {
                    rect: rr,
                    color: sva(pal.accent),
                    radius: 5.0,
                });
            }
            if active {
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(rr.x + 4.0, rr.y, 18.0, rr.h),
                    text: "✓".into(),
                    font_size: 12.5,
                    color: sva(ColorF::rgba(1.0, 1.0, 1.0, 1.0)),
                    bold: true,
                    align: TextAlign::Center,
                });
            }
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(rr.x + 24.0, rr.y, 20.0, rr.h),
                text: icon.into(),
                font_size: 13.0,
                color: sva(ColorF::rgba(1.0, 1.0, 1.0, 0.92)),
                bold: false,
                align: TextAlign::Center,
            });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(rr.x + 46.0, rr.y, 128.0, rr.h),
                text: label.into(),
                font_size: 12.5,
                color: sva(ColorF::rgba(1.0, 1.0, 1.0, 1.0)),
                bold: active,
                align: TextAlign::Left,
            });
            if !shortcut.is_empty() {
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(rr.right() - 56.0, rr.y, 50.0, rr.h),
                    text: shortcut.into(),
                    font_size: 11.5,
                    color: sva(if hov { ColorF::rgba(1.0, 1.0, 1.0, 0.95) } else { pal.text_muted }),
                    bold: false,
                    align: TextAlign::Right,
                });
            }
            if view_menu_open {
                hits.push((rr, PdfNavAction::SetViewMode(m)));
            }
        }
    }
    hits
}
