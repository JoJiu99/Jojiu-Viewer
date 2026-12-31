// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Native Pure-Rust Interactive Markdown Viewer (`Jojiu_UI`).
//!
//! Renders `.md` / `.markdown` documents directly through `UiDrawCmd` (Direct2D/DirectWrite on Windows,
//! Metal/CoreText on macOS) with zero external parser or browser dependencies:
//! - Full ATX headings (H1-H6) with GitHub-compatible anchor IDs
//! - Paragraphs, inline emphasis cleanup, inline links (`https://`, `#anchor`, relative `.md` files)
//! - Embedded local images (`![alt](path)`, `[![alt](img)](url)`, `<img src="...">`, `data:image/...;base64,...`)
//!   decoded via `JojiuEngine` (PNG/JPG/WebP/SVG/GIF/BMP/ICO/AVIF/HEIC) and displayed crisply via GPU `ThumbBitmap`
//! - Interactive HTML `<details>` / `<summary>` collapsible blocks (including `<details open>` & nested blocks)
//!   with clickable disclosure triangles (`▶` / `▼`) and Expand All / Collapse All controls
//! - Fenced code blocks, GFM pipe tables, blockquotes & GitHub Alerts (`[!NOTE]`..`[!CAUTION]`),
//!   ordered/unordered/task lists (`- [x]` / `- [ ]`), and horizontal rules.

use crate::modes::{emit_scrollbar, ScrollTarget};
use crate::theme::ViewerPalette;
use jojiu_codec::JojiuEngine;
use jojiu_core::PixelBuffer;
use jojiu_render::{ColorF, RectF, TextAlign, UiDrawCmd};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Dedicated `thumb_id` namespace for Markdown inline images (never collides with filmstrip / scope / nav).
pub const THUMB_ID_MD_IMG_BASE: u64 = 10_000_000;

/// Maximum number of embedded local images decoded per document (keeps RAM bounded).
const MAX_MD_IMAGES: usize = 64;

#[derive(Debug, Clone)]
pub enum MarkdownAction {
    ToggleDetails(usize),
    ExpandAllDetails,
    CollapseAllDetails,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    OpenUrl(String),
    JumpAnchor(String),
    OpenLocalFile(PathBuf),
}

#[derive(Debug, Clone)]
pub enum MdImageStatus {
    Loaded {
        thumb_id: u64,
        w: u32,
        h: u32,
        rgba: Vec<u8>,
    },
    RemoteOffline {
        url: String,
    },
    Missing {
        _resolved: String,
    },
}

#[derive(Debug, Clone)]
pub enum MdBlock {
    Heading {
        level: u8,
        text: String,
        anchor: String,
    },
    Paragraph {
        text: String,
        links: Vec<(String, String)>,
    },
    Image {
        alt: String,
        src: String,
        link_url: Option<String>,
        hint_width: Option<f32>,
        img_id: usize,
    },
    Details {
        id: usize,
        summary: String,
        default_open: bool,
        children: Vec<MdBlock>,
    },
    CodeBlock {
        lang: String,
        lines: Vec<String>,
    },
    Quote {
        alert_kind: Option<String>,
        lines: Vec<String>,
    },
    ListItem {
        ordered: bool,
        index: usize,
        indent: usize,
        checked: Option<bool>,
        text: String,
        links: Vec<(String, String)>,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    ThematicBreak,
}

pub struct MarkdownViewCtrl {
    pub active: bool,
    pub path: Option<PathBuf>,
    pub raw_bytes_len: u64,
    pub line_count: usize,
    pub blocks: Vec<MdBlock>,
    pub details_open: HashMap<usize, bool>,
    pub total_details: usize,
    pub images: HashMap<usize, MdImageStatus>,
    pub uploaded_thumb_ids: Vec<u64>,
    pub scroll_y: f32,
    pub max_scroll: f32,
    pub text_scale: f32,
    pub anchor_y: HashMap<String, f32>,
    pub last_canvas_h: f32,
}

impl Default for MarkdownViewCtrl {
    fn default() -> Self {
        Self {
            active: false,
            path: None,
            raw_bytes_len: 0,
            line_count: 0,
            blocks: Vec::new(),
            details_open: HashMap::new(),
            total_details: 0,
            images: HashMap::new(),
            uploaded_thumb_ids: Vec::new(),
            scroll_y: 0.0,
            max_scroll: 0.0,
            text_scale: 1.0,
            anchor_y: HashMap::new(),
            last_canvas_h: 600.0,
        }
    }
}

impl MarkdownViewCtrl {
    pub fn is_markdown_ext(ext_lower: &str) -> bool {
        matches!(ext_lower, "md" | "markdown")
    }

    /// Clear state and return any GPU `thumb_id`s that should be evicted.
    pub fn clear(&mut self) -> Vec<u64> {
        self.active = false;
        self.path = None;
        self.raw_bytes_len = 0;
        self.line_count = 0;
        self.blocks.clear();
        self.details_open.clear();
        self.total_details = 0;
        self.images.clear();
        self.scroll_y = 0.0;
        self.max_scroll = 0.0;
        self.anchor_y.clear();
        std::mem::take(&mut self.uploaded_thumb_ids)
    }

    /// Re-emit all loaded inline image RGBA payloads (e.g. after Windows HDR swapchain recreation).
    pub fn collect_gpu_uploads(&self) -> Vec<(u64, u32, u32, Vec<u8>)> {
        let mut out = Vec::new();
        for status in self.images.values() {
            if let MdImageStatus::Loaded { thumb_id, w, h, rgba } = status {
                out.push((*thumb_id, *w, *h, rgba.clone()));
            }
        }
        out
    }

    /// Load and parse a Markdown file from disk, decoding local/data-URI images via `engine`.
    /// Returns `(evict_ids, new_uploads)` for the caller to push onto `pending_gpu_ops`.
    pub fn open(
        &mut self,
        path: &Path,
        engine: &JojiuEngine,
    ) -> Result<(Vec<u64>, Vec<(u64, u32, u32, Vec<u8>)>), String> {
        let evict = self.clear();
        let bytes = std::fs::read(path).map_err(|e| format!("无法读取 Markdown 文件: {e}"))?;
        let raw_len = bytes.len() as u64;
        // Strip UTF-8 BOM if present; fall back gracefully to lossy UTF-8 for GBK/mixed files.
        let text = {
            let sliced = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
                &bytes[3..]
            } else {
                &bytes[..]
            };
            String::from_utf8_lossy(sliced).into_owned()
        };

        let line_count = text.lines().count().max(1);
        let mut parser = MdParser::new();
        let blocks = parser.parse(&text);
        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));

        // Initialize details open/closed state from `<details open>` attribute
        let mut details_open = HashMap::new();
        collect_details_defaults(&blocks, &mut details_open);
        let total_details = details_open.len();

        // Collect & decode all embedded images
        let mut img_specs = Vec::new();
        collect_images(&blocks, &mut img_specs);

        let mut images = HashMap::new();
        let mut uploads = Vec::new();
        let mut uploaded_ids = Vec::new();

        for (img_id, src) in img_specs.into_iter().take(MAX_MD_IMAGES) {
            let status = load_markdown_image(&src, base_dir, img_id, engine);
            if let MdImageStatus::Loaded { thumb_id, w, h, ref rgba } = status {
                uploads.push((thumb_id, w, h, rgba.clone()));
                uploaded_ids.push(thumb_id);
            }
            images.insert(img_id, status);
        }

        self.active = true;
        self.path = Some(path.to_path_buf());
        self.raw_bytes_len = raw_len;
        self.line_count = line_count;
        self.blocks = blocks;
        self.details_open = details_open;
        self.total_details = total_details;
        self.images = images;
        self.uploaded_thumb_ids = uploaded_ids;
        self.scroll_y = 0.0;
        self.max_scroll = 0.0;
        Ok((evict, uploads))
    }

    pub fn scroll_by(&mut self, delta_px: f32) {
        self.scroll_y = (self.scroll_y + delta_px).clamp(0.0, self.max_scroll.max(0.0));
    }

    pub fn set_text_scale(&mut self, scale: f32) {
        self.text_scale = scale.clamp(0.75, 2.0);
    }

    pub fn apply_action(&mut self, act: MarkdownAction) -> Option<MarkdownExternalEffect> {
        match act {
            MarkdownAction::ToggleDetails(id) => {
                let cur = self.details_open.get(&id).copied().unwrap_or(false);
                self.details_open.insert(id, !cur);
                None
            }
            MarkdownAction::ExpandAllDetails => {
                for v in self.details_open.values_mut() {
                    *v = true;
                }
                None
            }
            MarkdownAction::CollapseAllDetails => {
                for v in self.details_open.values_mut() {
                    *v = false;
                }
                None
            }
            MarkdownAction::ZoomIn => {
                self.set_text_scale(self.text_scale + 0.10);
                None
            }
            MarkdownAction::ZoomOut => {
                self.set_text_scale(self.text_scale - 0.10);
                None
            }
            MarkdownAction::ZoomReset => {
                self.text_scale = 1.0;
                None
            }
            MarkdownAction::JumpAnchor(anchor) => {
                let target_key = slugify_anchor(&anchor);
                if let Some(&y) = self.anchor_y.get(&target_key).or_else(|| {
                    self.anchor_y
                        .iter()
                        .find(|(k, _)| k.contains(&target_key) || target_key.contains(k.as_str()))
                        .map(|(_, v)| v)
                }) {
                    self.scroll_y = (y - 18.0).clamp(0.0, self.max_scroll.max(0.0));
                }
                None
            }
            MarkdownAction::OpenUrl(url) => Some(MarkdownExternalEffect::OpenUrl(url)),
            MarkdownAction::OpenLocalFile(p) => Some(MarkdownExternalEffect::OpenLocalFile(p)),
        }
    }

    /// Render the full interactive Markdown reader inside `canvas`, returning hit regions & scrollbar track.
    pub fn emit_canvas(
        &mut self,
        cmds: &mut Vec<UiDrawCmd>,
        canvas: RectF,
        pal: &ViewerPalette,
        zh: bool,
        mouse_x: f32,
        mouse_y: f32,
    ) -> (Vec<(RectF, MarkdownAction)>, Option<(ScrollTarget, RectF, f32)>) {
        let mut hits: Vec<(RectF, MarkdownAction)> = Vec::new();
        if !self.active || canvas.w < 80.0 || canvas.h < 60.0 {
            return (hits, None);
        }
        self.last_canvas_h = canvas.h;

        let sc = self.text_scale;
        let sb_gutter = 14.0;
        let top_bar_h = 34.0;
        let doc_area = RectF::new(
            canvas.x,
            canvas.y + top_bar_h,
            (canvas.w - sb_gutter).max(60.0),
            (canvas.h - top_bar_h).max(40.0),
        );

        // Background sheet (adaptive to Dark / Light theme)
        let is_light = pal.bg_canvas[0] > 0.55;
        let page_bg = if is_light {
            ColorF::from_u8(252, 252, 253, 255)
        } else {
            ColorF::from_u8(24, 27, 33, 255)
        };
        let card_bg = if is_light {
            ColorF::from_u8(242, 244, 248, 255)
        } else {
            ColorF::from_u8(33, 37, 45, 255)
        };
        let code_bg = if is_light {
            ColorF::from_u8(236, 239, 244, 255)
        } else {
            ColorF::from_u8(18, 21, 27, 255)
        };
        let table_hdr_bg = if is_light {
            ColorF::from_u8(233, 237, 244, 255)
        } else {
            ColorF::from_u8(39, 44, 54, 255)
        };
        let border_col = if is_light {
            ColorF::from_u8(210, 216, 224, 255)
        } else {
            ColorF::from_u8(56, 62, 74, 255)
        };
        let muted_col = pal.text_muted;
        let link_col = if is_light {
            ColorF::from_u8(19, 102, 214, 255)
        } else {
            ColorF::from_u8(102, 178, 255, 255)
        };

        // Fill reader canvas background
        cmds.push(UiDrawCmd::FillRect {
            rect: canvas,
            color: page_bg,
            radius: 0.0,
        });

        // Subtle header strip for Markdown controls (Expand/Collapse All + Font Scale + doc stats)
        let hdr_r = RectF::new(canvas.x, canvas.y, canvas.w, top_bar_h);
        cmds.push(UiDrawCmd::FillRect {
            rect: hdr_r,
            color: card_bg,
            radius: 0.0,
        });
        cmds.push(UiDrawCmd::Line {
            x0: hdr_r.x,
            y0: hdr_r.bottom(),
            x1: hdr_r.right(),
            y1: hdr_r.bottom(),
            color: border_col,
            stroke_width: 1.0,
        });

        // Left info label
        let fname = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Markdown".into());
        let img_ok = self
            .images
            .values()
            .filter(|s| matches!(s, MdImageStatus::Loaded { .. }))
            .count();
        let info_str = if zh {
            if self.total_details > 0 {
                format!(
                    "MD 阅读视图 · {} · {} 行 · {} 处折叠 · {} 张图片",
                    fname, self.line_count, self.total_details, img_ok
                )
            } else {
                format!(
                    "MD 阅读视图 · {} · {} 行 · {} 张图片",
                    fname, self.line_count, img_ok
                )
            }
        } else {
            format!(
                "Markdown Reader · {} · {} lines · {} collapsible · {} images",
                fname, self.line_count, self.total_details, img_ok
            )
        };
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(hdr_r.x + 14.0, hdr_r.y, (hdr_r.w - 310.0).max(80.0), hdr_r.h),
            text: info_str,
            font_size: 11.5,
            color: muted_col,
            bold: false,
            align: TextAlign::Left,
        });

        // Right controls: [全部展开] [全部收起] [A-] [100%] [A+]
        let mut rx = hdr_r.right() - 12.0;
        let btn_h = 22.0;
        let btn_y = hdr_r.y + (hdr_r.h - btn_h) * 0.5;

        let mut push_hdr_btn = |cmds: &mut Vec<UiDrawCmd>,
                                hits: &mut Vec<(RectF, MarkdownAction)>,
                                w: f32,
                                label: String,
                                act: MarkdownAction| {
            rx -= w;
            let r = RectF::new(rx, btn_y, w, btn_h);
            let hov = r.contains(mouse_x, mouse_y);
            cmds.push(UiDrawCmd::FillRect {
                rect: r,
                color: if hov { pal.accent } else { pal.bg_capsule },
                radius: 5.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: r,
                color: if hov { pal.accent } else { border_col },
                radius: 5.0,
                stroke_width: 0.9,
            });
            cmds.push(UiDrawCmd::Text {
                rect: r,
                text: label,
                font_size: 11.0,
                color: if hov {
                    ColorF::rgba(1.0, 1.0, 1.0, 1.0)
                } else {
                    pal.text_primary
                },
                bold: false,
                align: TextAlign::Center,
            });
            hits.push((r, act));
            rx -= 6.0;
        };

        push_hdr_btn(cmds, &mut hits, 28.0, "A+".into(), MarkdownAction::ZoomIn);
        push_hdr_btn(
            cmds,
            &mut hits,
            46.0,
            format!("{}%", (sc * 100.0).round() as i32),
            MarkdownAction::ZoomReset,
        );
        push_hdr_btn(cmds, &mut hits, 28.0, "A-".into(), MarkdownAction::ZoomOut);

        if self.total_details > 0 {
            push_hdr_btn(
                cmds,
                &mut hits,
                if zh { 66.0 } else { 78.0 },
                if zh { "全部收起".into() } else { "Collapse All".into() },
                MarkdownAction::CollapseAllDetails,
            );
            push_hdr_btn(
                cmds,
                &mut hits,
                if zh { 66.0 } else { 74.0 },
                if zh { "全部展开".into() } else { "Expand All".into() },
                MarkdownAction::ExpandAllDetails,
            );
        }

        // Centered comfortable reading column (max 900px)
        let pad_x = 28.0_f32.min(doc_area.w * 0.08);
        let col_w = (doc_area.w - pad_x * 2.0).clamp(240.0, 920.0);
        let col_x = doc_area.x + (doc_area.w - col_w) * 0.5;

        // Clip document body cleanly inside `doc_area`
        cmds.push(UiDrawCmd::PushClip(doc_area));

        self.anchor_y.clear();
        let base_dir = self
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));

        let mut ctx = RenderCtx {
            cmds,
            hits: &mut hits,
            pal,
            card_bg,
            code_bg,
            table_hdr_bg,
            border_col,
            muted_col,
            link_col,
            is_light,
            zh,
            sc,
            doc_area,
            scroll_y: self.scroll_y,
            mouse_x,
            mouse_y,
            details_open: &self.details_open,
            images: &self.images,
            base_dir: &base_dir,
            anchor_y: &mut self.anchor_y,
        };

        let mut cursor_y = 20.0_f32;
        for blk in &self.blocks {
            cursor_y = render_block(blk, col_x, col_w, cursor_y, 0, &mut ctx);
        }
        cursor_y += 40.0;

        cmds.push(UiDrawCmd::PopClip);

        self.max_scroll = (cursor_y - doc_area.h).max(0.0);
        if self.scroll_y > self.max_scroll {
            self.scroll_y = self.max_scroll;
        }

        // Interactive vertical scrollbar on right edge of canvas
        let sb_track = if self.max_scroll > 1.0 {
            let track = RectF::new(
                canvas.right() - 10.0,
                doc_area.y + 6.0,
                6.0,
                (doc_area.h - 12.0).max(24.0),
            );
            let sb_hov = RectF::new(track.x - 4.0, track.y, track.w + 8.0, track.h).contains(mouse_x, mouse_y);
            emit_scrollbar(cmds, track, self.scroll_y, self.max_scroll, cursor_y, sb_hov);
            Some((ScrollTarget::MarkdownDoc, track, self.max_scroll))
        } else {
            None
        };

        (hits, sb_track)
    }
}

pub enum MarkdownExternalEffect {
    OpenUrl(String),
    OpenLocalFile(PathBuf),
}

// =========================================================================
// Layout & Vector Rendering Engine
// =========================================================================

struct RenderCtx<'a> {
    cmds: &'a mut Vec<UiDrawCmd>,
    hits: &'a mut Vec<(RectF, MarkdownAction)>,
    pal: &'a ViewerPalette,
    card_bg: ColorF,
    code_bg: ColorF,
    table_hdr_bg: ColorF,
    border_col: ColorF,
    muted_col: ColorF,
    link_col: ColorF,
    is_light: bool,
    zh: bool,
    sc: f32,
    doc_area: RectF,
    scroll_y: f32,
    mouse_x: f32,
    mouse_y: f32,
    details_open: &'a HashMap<usize, bool>,
    images: &'a HashMap<usize, MdImageStatus>,
    base_dir: &'a Path,
    anchor_y: &'a mut HashMap<String, f32>,
}

impl<'a> RenderCtx<'a> {
    #[inline]
    fn screen_y(&self, doc_y: f32) -> f32 {
        self.doc_area.y + doc_y - self.scroll_y
    }

    #[inline]
    fn is_visible(&self, sy: f32, h: f32) -> bool {
        sy + h >= self.doc_area.y - 40.0 && sy <= self.doc_area.bottom() + 40.0
    }

    fn resolve_link_action(&self, target: &str) -> MarkdownAction {
        let t = target.trim();
        if let Some(frag) = t.strip_prefix('#') {
            return MarkdownAction::JumpAnchor(frag.to_string());
        }
        if t.starts_with("http://") || t.starts_with("https://") || t.starts_with("mailto:") {
            return MarkdownAction::OpenUrl(t.to_string());
        }
        // Local file link (strip optional #fragment)
        let path_part = t.split('#').next().unwrap_or(t);
        let decoded = percent_decode(path_part);
        let p = Path::new(&decoded);
        let resolved = if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.base_dir.join(p)
        };
        if resolved.exists() {
            MarkdownAction::OpenLocalFile(resolved)
        } else {
            MarkdownAction::OpenUrl(t.to_string())
        }
    }
}

fn render_block(
    blk: &MdBlock,
    x: f32,
    w: f32,
    mut y: f32,
    depth: usize,
    ctx: &mut RenderCtx<'_>,
) -> f32 {
    let sc = ctx.sc;
    match blk {
        MdBlock::Heading { level, text, anchor } => {
            let (fs, pad_top, pad_bot, underline) = match level {
                1 => (23.0 * sc, 14.0 * sc, 10.0 * sc, true),
                2 => (18.5 * sc, 14.0 * sc, 8.0 * sc, true),
                3 => (15.5 * sc, 11.0 * sc, 6.0 * sc, false),
                4 => (14.0 * sc, 9.0 * sc, 5.0 * sc, false),
                _ => (13.0 * sc, 8.0 * sc, 4.0 * sc, false),
            };
            y += pad_top;
            ctx.anchor_y.insert(anchor.clone(), y);
            let lines = wrap_text(text, w, fs * 1.06);
            let lh = fs * 1.38;
            let total_h = lines.len() as f32 * lh;
            let sy = ctx.screen_y(y);
            if ctx.is_visible(sy, total_h + 10.0) {
                for (i, line) in lines.iter().enumerate() {
                    ctx.cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(x, sy + i as f32 * lh, w, lh),
                        text: line.clone(),
                        font_size: fs,
                        color: ctx.pal.text_primary,
                        bold: true,
                        align: TextAlign::Left,
                    });
                }
                if underline {
                    let ly = sy + total_h + 4.0;
                    ctx.cmds.push(UiDrawCmd::Line {
                        x0: x,
                        y0: ly,
                        x1: x + w,
                        y1: ly,
                        color: ctx.border_col,
                        stroke_width: 1.0,
                    });
                }
            }
            y += total_h + pad_bot + if underline { 6.0 } else { 0.0 };
        }

        MdBlock::Paragraph { text, links } => {
            let fs = 13.5 * sc;
            let lh = fs * 1.56;
            let lines = wrap_text(text, w, fs);
            let total_h = lines.len().max(1) as f32 * lh;
            let sy = ctx.screen_y(y);
            if ctx.is_visible(sy, total_h + 26.0) {
                for (i, line) in lines.iter().enumerate() {
                    ctx.cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(x, sy + i as f32 * lh, w, lh),
                        text: line.clone(),
                        font_size: fs,
                        color: ctx.pal.text_primary,
                        bold: false,
                        align: TextAlign::Left,
                    });
                }
            }
            y += total_h;
            // Render clickable link pills cleanly below paragraph if it contains links
            if !links.is_empty() {
                y = emit_link_pills(links, x, w, y + 3.0, ctx);
            }
            y += 8.0 * sc;
        }

        MdBlock::Image {
            alt,
            src,
            link_url,
            hint_width,
            img_id,
        } => {
            let status_opt = ctx.images.get(img_id).cloned();
            match status_opt {
                Some(MdImageStatus::Loaded { thumb_id, w: iw, h: ih, .. }) => {
                    let max_w = hint_width
                        .map(|hw| (hw * sc).min(w))
                        .unwrap_or(w)
                        .clamp(48.0, w);
                    let max_h = (520.0 * sc).max(220.0);
                    let aspect = (iw as f32 / ih.max(1) as f32).clamp(0.05, 20.0);
                    let mut draw_w = (iw as f32 * sc).min(max_w);
                    let mut draw_h = draw_w / aspect;
                    if draw_h > max_h {
                        draw_h = max_h;
                        draw_w = (draw_h * aspect).min(max_w);
                    }
                    let caption_h = if !alt.is_empty() { 20.0 * sc } else { 0.0 };
                    let card_pad = 6.0;
                    let total_h = draw_h + card_pad * 2.0 + caption_h;
                    let sy = ctx.screen_y(y);
                    if ctx.is_visible(sy, total_h) {
                        let card_w = (draw_w + card_pad * 2.0).min(w);
                        let card_r = RectF::new(x, sy, card_w, draw_h + card_pad * 2.0);
                        ctx.cmds.push(UiDrawCmd::FillRect {
                            rect: card_r,
                            color: ctx.card_bg,
                            radius: 8.0,
                        });
                        ctx.cmds.push(UiDrawCmd::StrokeRect {
                            rect: card_r,
                            color: ctx.border_col,
                            radius: 8.0,
                            stroke_width: 1.0,
                        });
                        let img_r = RectF::new(card_r.x + card_pad, card_r.y + card_pad, draw_w, draw_h);
                        ctx.cmds.push(UiDrawCmd::ThumbBitmap {
                            rect: img_r,
                            thumb_id,
                            radius: 4.0,
                        });
                        if let Some(url) = link_url {
                            let act = ctx.resolve_link_action(url);
                            ctx.hits.push((card_r, act));
                        }
                        if !alt.is_empty() {
                            ctx.cmds.push(UiDrawCmd::Text {
                                rect: RectF::new(card_r.x, card_r.bottom() + 2.0, card_r.w.max(220.0).min(w), caption_h),
                                text: alt.clone(),
                                font_size: 11.5 * sc,
                                color: ctx.muted_col,
                                bold: false,
                                align: TextAlign::Left,
                            });
                        }
                    }
                    y += total_h + 10.0 * sc;
                }
                Some(MdImageStatus::RemoteOffline { url }) => {
                    let h = 44.0 * sc;
                    let sy = ctx.screen_y(y);
                    if ctx.is_visible(sy, h) {
                        let r = RectF::new(x, sy, w.min(560.0), h);
                        let hov = r.contains(ctx.mouse_x, ctx.mouse_y);
                        ctx.cmds.push(UiDrawCmd::FillRect {
                            rect: r,
                            color: ctx.card_bg,
                            radius: 7.0,
                        });
                        ctx.cmds.push(UiDrawCmd::StrokeRect {
                            rect: r,
                            color: if hov { ctx.link_col } else { ctx.border_col },
                            radius: 7.0,
                            stroke_width: 1.0,
                        });
                        let title = if alt.is_empty() {
                            if ctx.zh { "在线图片（本地离线模式，点击浏览器打开）".into() } else { "Remote image (offline mode, click to open)".into() }
                        } else if ctx.zh {
                            format!("在线图片: {}（点击在浏览器查看）", alt)
                        } else {
                            format!("Remote image: {} (click to open)", alt)
                        };
                        ctx.cmds.push(UiDrawCmd::Text {
                            rect: RectF::new(r.x + 12.0, r.y + 4.0, r.w - 24.0, 18.0 * sc),
                            text: title,
                            font_size: 12.0 * sc,
                            color: ctx.link_col,
                            bold: true,
                            align: TextAlign::Left,
                        });
                        ctx.cmds.push(UiDrawCmd::Text {
                            rect: RectF::new(r.x + 12.0, r.y + 21.0 * sc, r.w - 24.0, 18.0 * sc),
                            text: url.clone(),
                            font_size: 10.5 * sc,
                            color: ctx.muted_col,
                            bold: false,
                            align: TextAlign::Left,
                        });
                        let open_target = link_url.clone().unwrap_or(url);
                        ctx.hits.push((r, MarkdownAction::OpenUrl(open_target)));
                    }
                    y += h + 10.0 * sc;
                }
                _ => {
                    let h = 36.0 * sc;
                    let sy = ctx.screen_y(y);
                    if ctx.is_visible(sy, h) {
                        let r = RectF::new(x, sy, w.min(540.0), h);
                        ctx.cmds.push(UiDrawCmd::FillRect {
                            rect: r,
                            color: ctx.card_bg,
                            radius: 6.0,
                        });
                        ctx.cmds.push(UiDrawCmd::StrokeRect {
                            rect: r,
                            color: ctx.border_col,
                            radius: 6.0,
                            stroke_width: 1.0,
                        });
                        let msg = if ctx.zh {
                            format!("图片未找到: {} ({})", if alt.is_empty() { src } else { alt }, src)
                        } else {
                            format!("Image not found: {} ({})", if alt.is_empty() { src } else { alt }, src)
                        };
                        ctx.cmds.push(UiDrawCmd::Text {
                            rect: RectF::new(r.x + 12.0, r.y, r.w - 24.0, h),
                            text: msg,
                            font_size: 11.5 * sc,
                            color: ctx.muted_col,
                            bold: false,
                            align: TextAlign::Left,
                        });
                    }
                    y += h + 8.0 * sc;
                }
            }
        }

        MdBlock::Details {
            id,
            summary,
            children,
            ..
        } => {
            let is_open = ctx.details_open.get(id).copied().unwrap_or(false);
            let fs = 13.5 * sc;
            let sum_lines = wrap_text(summary, (w - 44.0).max(100.0), fs * 1.04);
            let lh = fs * 1.48;
            let hdr_h = (sum_lines.len().max(1) as f32 * lh + 12.0 * sc).max(32.0 * sc);
            let start_y = y;
            let sy = ctx.screen_y(y);
            let hdr_r = RectF::new(x, sy, w, hdr_h);
            let hov = hdr_r.contains(ctx.mouse_x, ctx.mouse_y) && ctx.doc_area.contains(ctx.mouse_x, ctx.mouse_y);

            if ctx.is_visible(sy, hdr_h) {
                // Header pill card
                ctx.cmds.push(UiDrawCmd::FillRect {
                    rect: hdr_r,
                    color: if hov {
                        if ctx.is_light {
                            ColorF::from_u8(226, 234, 246, 255)
                        } else {
                            ColorF::from_u8(43, 51, 66, 255)
                        }
                    } else {
                        ctx.card_bg
                    },
                    radius: 7.0,
                });
                ctx.cmds.push(UiDrawCmd::StrokeRect {
                    rect: hdr_r,
                    color: if hov || is_open { ctx.pal.accent } else { ctx.border_col },
                    radius: 7.0,
                    stroke_width: 1.0,
                });

                // Crisp clickable disclosure triangle (`▶` collapsed / `▼` expanded)
                let tri_cx = hdr_r.x + 16.0;
                let tri_cy = hdr_r.y + hdr_h * 0.5;
                let tr = 4.8 * sc;
                let tri_pts = if is_open {
                    // Downward triangle ▼
                    vec![
                        (tri_cx - tr, tri_cy - tr * 0.65),
                        (tri_cx + tr, tri_cy - tr * 0.65),
                        (tri_cx, tri_cy + tr * 0.85),
                    ]
                } else {
                    // Rightward triangle ▶
                    vec![
                        (tri_cx - tr * 0.6, tri_cy - tr),
                        (tri_cx + tr * 0.85, tri_cy),
                        (tri_cx - tr * 0.6, tri_cy + tr),
                    ]
                };
                ctx.cmds.push(UiDrawCmd::FillPolygon {
                    points: tri_pts,
                    color: if hov || is_open {
                        ctx.pal.accent
                    } else {
                        ctx.pal.text_primary
                    },
                });

                // Summary label
                let text_y0 = hdr_r.y + (hdr_h - sum_lines.len().max(1) as f32 * lh) * 0.5;
                for (i, line) in sum_lines.iter().enumerate() {
                    ctx.cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(hdr_r.x + 30.0, text_y0 + i as f32 * lh, (w - 42.0).max(60.0), lh),
                        text: line.clone(),
                        font_size: fs,
                        color: ctx.pal.text_primary,
                        bold: true,
                        align: TextAlign::Left,
                    });
                }

                // Register full summary row (including triangle) as clickable toggle hit area
                ctx.hits.push((hdr_r, MarkdownAction::ToggleDetails(*id)));
            }

            y += hdr_h;
            if is_open {
                let body_top = y + 8.0 * sc;
                let mut cy = body_top;
                let indent_x = x + 18.0;
                let child_w = (w - 22.0).max(120.0);
                for child in children {
                    cy = render_block(child, indent_x, child_w, cy, depth + 1, ctx);
                }
                let body_bot = (cy + 4.0 * sc).max(body_top + 16.0);
                // Left guide line connecting expanded children to the disclosure triangle
                let guide_y0 = ctx.screen_y(start_y + hdr_h + 2.0);
                let guide_y1 = ctx.screen_y(body_bot - 4.0);
                if ctx.is_visible(guide_y0, (guide_y1 - guide_y0).max(1.0)) {
                    ctx.cmds.push(UiDrawCmd::Line {
                        x0: x + 9.0,
                        y0: guide_y0,
                        x1: x + 9.0,
                        y1: guide_y1,
                        color: ColorF::rgba(ctx.pal.accent.r, ctx.pal.accent.g, ctx.pal.accent.b, 0.55),
                        stroke_width: 2.0,
                    });
                }
                y = body_bot + 6.0 * sc;
            } else {
                y += 8.0 * sc;
            }
        }

        MdBlock::CodeBlock { lang, lines } => {
            let fs = 12.2 * sc;
            let lh = fs * 1.48;
            let pad_x = 12.0;
            let inner_w = (w - pad_x * 2.0).max(100.0);
            let mut wrapped = Vec::new();
            for raw in lines {
                if raw.is_empty() {
                    wrapped.push(String::new());
                } else {
                    wrapped.extend(wrap_text(raw, inner_w, fs * 0.96));
                }
            }
            if wrapped.is_empty() {
                wrapped.push(String::new());
            }
            let lang_h = if !lang.is_empty() { 20.0 * sc } else { 0.0 };
            let box_h = lang_h + wrapped.len() as f32 * lh + 16.0 * sc;
            let sy = ctx.screen_y(y);
            if ctx.is_visible(sy, box_h) {
                let r = RectF::new(x, sy, w, box_h);
                ctx.cmds.push(UiDrawCmd::FillRect {
                    rect: r,
                    color: ctx.code_bg,
                    radius: 7.0,
                });
                ctx.cmds.push(UiDrawCmd::StrokeRect {
                    rect: r,
                    color: ctx.border_col,
                    radius: 7.0,
                    stroke_width: 1.0,
                });
                let mut ly = r.y + 8.0 * sc;
                if !lang.is_empty() {
                    ctx.cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(r.x + pad_x, r.y + 4.0 * sc, inner_w, lang_h),
                        text: lang.to_ascii_uppercase(),
                        font_size: 10.0 * sc,
                        color: ctx.muted_col,
                        bold: true,
                        align: TextAlign::Right,
                    });
                    ly += lang_h - 4.0 * sc;
                }
                let code_col = if ctx.is_light {
                    ColorF::from_u8(30, 41, 59, 255)
                } else {
                    ColorF::from_u8(212, 224, 240, 255)
                };
                for (i, line) in wrapped.iter().enumerate() {
                    if !line.is_empty() {
                        ctx.cmds.push(UiDrawCmd::Text {
                            rect: RectF::new(r.x + pad_x, ly + i as f32 * lh, inner_w, lh),
                            text: line.clone(),
                            font_size: fs,
                            color: code_col,
                            bold: false,
                            align: TextAlign::Left,
                        });
                    }
                }
            }
            y += box_h + 10.0 * sc;
        }

        MdBlock::Quote { alert_kind, lines } => {
            let fs = 13.0 * sc;
            let lh = fs * 1.52;
            let inner_w = (w - 24.0).max(100.0);
            let mut wrapped = Vec::new();
            for l in lines {
                wrapped.extend(wrap_text(l, inner_w, fs));
            }
            if wrapped.is_empty() {
                wrapped.push(String::new());
            }
            let bar_col = match alert_kind.as_deref() {
                Some("TIP") => ColorF::from_u8(46, 170, 96, 255),
                Some("WARNING") => ColorF::from_u8(224, 158, 36, 255),
                Some("CAUTION") => ColorF::from_u8(220, 72, 72, 255),
                Some("IMPORTANT") => ColorF::from_u8(152, 102, 238, 255),
                _ => ctx.pal.accent,
            };
            let title_h = if alert_kind.is_some() { 20.0 * sc } else { 0.0 };
            let box_h = title_h + wrapped.len() as f32 * lh + 14.0 * sc;
            let sy = ctx.screen_y(y);
            if ctx.is_visible(sy, box_h) {
                let r = RectF::new(x, sy, w, box_h);
                ctx.cmds.push(UiDrawCmd::FillRect {
                    rect: r,
                    color: ColorF::rgba(bar_col.r, bar_col.g, bar_col.b, if ctx.is_light { 0.07 } else { 0.11 }),
                    radius: 6.0,
                });
                ctx.cmds.push(UiDrawCmd::FillRect {
                    rect: RectF::new(r.x, r.y, 3.5, r.h),
                    color: bar_col,
                    radius: 2.0,
                });
                let mut ly = r.y + 7.0 * sc;
                if let Some(kind) = alert_kind {
                    ctx.cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(r.x + 14.0, ly, inner_w, title_h),
                        text: kind.clone(),
                        font_size: 11.5 * sc,
                        color: bar_col,
                        bold: true,
                        align: TextAlign::Left,
                    });
                    ly += title_h;
                }
                for (i, line) in wrapped.iter().enumerate() {
                    ctx.cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(r.x + 14.0, ly + i as f32 * lh, inner_w, lh),
                        text: line.clone(),
                        font_size: fs,
                        color: ctx.pal.text_primary,
                        bold: false,
                        align: TextAlign::Left,
                    });
                }
            }
            y += box_h + 10.0 * sc;
        }

        MdBlock::ListItem {
            ordered,
            index,
            indent,
            checked,
            text,
            links,
        } => {
            let fs = 13.3 * sc;
            let lh = fs * 1.52;
            let indent_px = (*indent as f32 * 16.0).min(w * 0.25);
            let bullet_w = 24.0 * sc;
            let text_x = x + indent_px + bullet_w;
            let text_w = (w - indent_px - bullet_w).max(80.0);
            let lines = wrap_text(text, text_w, fs);
            let total_h = lines.len().max(1) as f32 * lh;
            let sy = ctx.screen_y(y);
            if ctx.is_visible(sy, total_h + 24.0) {
                if let Some(is_checked) = checked {
                    let cb = RectF::new(x + indent_px + 3.0, sy + (lh - 13.0 * sc) * 0.5, 13.0 * sc, 13.0 * sc);
                    ctx.cmds.push(UiDrawCmd::FillRect {
                        rect: cb,
                        color: if *is_checked { ctx.pal.accent } else { ctx.card_bg },
                        radius: 3.0,
                    });
                    ctx.cmds.push(UiDrawCmd::StrokeRect {
                        rect: cb,
                        color: if *is_checked { ctx.pal.accent } else { ctx.border_col },
                        radius: 3.0,
                        stroke_width: 1.0,
                    });
                    if *is_checked {
                        ctx.cmds.push(UiDrawCmd::Text {
                            rect: cb,
                            text: "✓".into(),
                            font_size: 10.0 * sc,
                            color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
                            bold: true,
                            align: TextAlign::Center,
                        });
                    }
                } else if *ordered {
                    ctx.cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(x + indent_px, sy, bullet_w - 4.0, lh),
                        text: format!("{index}."),
                        font_size: fs,
                        color: ctx.muted_col,
                        bold: true,
                        align: TextAlign::Right,
                    });
                } else {
                    ctx.cmds.push(UiDrawCmd::Circle {
                        cx: x + indent_px + 10.0,
                        cy: sy + lh * 0.5,
                        radius: 2.5 * sc,
                        fill: Some(ctx.pal.accent),
                        stroke: None,
                    });
                }

                for (i, line) in lines.iter().enumerate() {
                    ctx.cmds.push(UiDrawCmd::Text {
                        rect: RectF::new(text_x, sy + i as f32 * lh, text_w, lh),
                        text: line.clone(),
                        font_size: fs,
                        color: ctx.pal.text_primary,
                        bold: false,
                        align: TextAlign::Left,
                    });
                }
            }
            y += total_h;
            if !links.is_empty() {
                y = emit_link_pills(links, text_x, text_w, y + 2.0, ctx);
            }
            y += 4.0 * sc;
        }

        MdBlock::Table { headers, rows } => {
            let ncols = headers.len().max(1);
            let fs = 12.2 * sc;
            let lh = fs * 1.46;
            let cell_pad_x = 8.0;
            let cell_pad_y = 6.0 * sc;

            // Compute proportional column widths and normalize strictly to `w` so 7-column tables never clip!
            let mut col_weights = vec![4.0_f32; ncols];
            for (ci, h) in headers.iter().enumerate() {
                col_weights[ci] = col_weights[ci].max(estimate_units(h).clamp(3.0, 28.0));
            }
            for row in rows {
                for (ci, cell) in row.iter().take(ncols).enumerate() {
                    col_weights[ci] = col_weights[ci].max(estimate_units(cell).clamp(3.0, 38.0));
                }
            }
            let sum_w: f32 = col_weights.iter().sum::<f32>().max(1.0);
            let min_col = (w / ncols as f32).min(38.0);
            let mut col_widths: Vec<f32> = col_weights.iter().map(|cw| (w * cw / sum_w).max(min_col)).collect();
            let raw_total: f32 = col_widths.iter().sum::<f32>().max(1.0);
            if (raw_total - w).abs() > 0.5 {
                let scale = w / raw_total;
                for cw in &mut col_widths {
                    *cw *= scale;
                }
            }

            // Pre-wrap header + all rows
            let mut all_rows: Vec<(bool, Vec<Vec<String>>, f32)> = Vec::with_capacity(rows.len() + 1);
            let mut push_row = |is_hdr: bool, cells: &[String]| {
                let mut wrapped_cells = Vec::with_capacity(ncols);
                let mut max_lines = 1usize;
                for ci in 0..ncols {
                    let txt = cells.get(ci).map(|s| s.as_str()).unwrap_or("");
                    let cw = (col_widths[ci] - cell_pad_x * 2.0).max(28.0);
                    let ls = wrap_text(txt, cw, fs);
                    max_lines = max_lines.max(ls.len().max(1));
                    wrapped_cells.push(ls);
                }
                let rh = max_lines as f32 * lh + cell_pad_y * 2.0;
                all_rows.push((is_hdr, wrapped_cells, rh));
            };
            push_row(true, headers);
            for row in rows {
                push_row(false, row);
            }

            let total_h: f32 = all_rows.iter().map(|(_, _, rh)| *rh).sum();
            let sy = ctx.screen_y(y);
            if ctx.is_visible(sy, total_h) {
                let tbl_r = RectF::new(x, sy, w, total_h);
                ctx.cmds.push(UiDrawCmd::FillRect {
                    rect: tbl_r,
                    color: ctx.card_bg,
                    radius: 6.0,
                });
                let mut ry = sy;
                for (ri, (is_hdr, cells, rh)) in all_rows.iter().enumerate() {
                    if !ctx.is_visible(ry, *rh) {
                        ry += *rh;
                        continue;
                    }
                    if *is_hdr {
                        ctx.cmds.push(UiDrawCmd::FillRect {
                            rect: RectF::new(x, ry, w, *rh),
                            color: ctx.table_hdr_bg,
                            radius: 6.0,
                        });
                    } else if ri % 2 == 0 {
                        ctx.cmds.push(UiDrawCmd::FillRect {
                            rect: RectF::new(x, ry, w, *rh),
                            color: ColorF::rgba(1.0, 1.0, 1.0, if ctx.is_light { 0.35 } else { 0.025 }),
                            radius: 0.0,
                        });
                    }
                    if ri > 0 {
                        ctx.cmds.push(UiDrawCmd::Line {
                            x0: x,
                            y0: ry,
                            x1: x + w,
                            y1: ry,
                            color: ctx.border_col,
                            stroke_width: 0.8,
                        });
                    }
                    let mut cx = x;
                    for (ci, ls) in cells.iter().enumerate() {
                        let cw = col_widths[ci];
                        if ci > 0 {
                            ctx.cmds.push(UiDrawCmd::Line {
                                x0: cx,
                                y0: ry,
                                x1: cx,
                                y1: ry + *rh,
                                color: ctx.border_col,
                                stroke_width: 0.7,
                            });
                        }
                        for (li, line) in ls.iter().enumerate() {
                            ctx.cmds.push(UiDrawCmd::Text {
                                rect: RectF::new(
                                    cx + cell_pad_x,
                                    ry + cell_pad_y + li as f32 * lh,
                                    (cw - cell_pad_x * 2.0).max(20.0),
                                    lh,
                                ),
                                text: line.clone(),
                                font_size: fs,
                                color: ctx.pal.text_primary,
                                bold: *is_hdr,
                                align: TextAlign::Left,
                            });
                        }
                        cx += cw;
                    }
                    ry += *rh;
                }
                ctx.cmds.push(UiDrawCmd::StrokeRect {
                    rect: tbl_r,
                    color: ctx.border_col,
                    radius: 6.0,
                    stroke_width: 1.0,
                });
            }
            y += total_h + 12.0 * sc;
        }

        MdBlock::ThematicBreak => {
            y += 8.0 * sc;
            let sy = ctx.screen_y(y);
            if ctx.is_visible(sy, 4.0) {
                ctx.cmds.push(UiDrawCmd::Line {
                    x0: x,
                    y0: sy,
                    x1: x + w,
                    y1: sy,
                    color: ctx.border_col,
                    stroke_width: 1.0,
                });
            }
            y += 10.0 * sc;
        }
    }
    y
}

fn emit_link_pills(
    links: &[(String, String)],
    x: f32,
    w: f32,
    mut y: f32,
    ctx: &mut RenderCtx<'_>,
) -> f32 {
    let sc = ctx.sc;
    let fs = 11.2 * sc;
    let pill_h = 21.0 * sc;
    let gap = 6.0;
    let mut cx = x;
    let mut row_started = false;

    for (label, target) in links.iter().take(12) {
        let show_lbl = if label.is_empty() { target.as_str() } else { label.as_str() };
        let prefix = if target.starts_with('#') { "§ " } else { "↗ " };
        let full = format!("{prefix}{show_lbl}");
        let pill_w = (estimate_units(&full) * fs * 0.62 + 18.0).clamp(48.0, w);
        if row_started && cx + pill_w > x + w {
            cx = x;
            y += pill_h + 5.0;
        }
        let sy = ctx.screen_y(y);
        if ctx.is_visible(sy, pill_h) {
            let r = RectF::new(cx, sy, pill_w, pill_h);
            let hov = r.contains(ctx.mouse_x, ctx.mouse_y) && ctx.doc_area.contains(ctx.mouse_x, ctx.mouse_y);
            ctx.cmds.push(UiDrawCmd::FillRect {
                rect: r,
                color: if hov {
                    ColorF::rgba(ctx.link_col.r, ctx.link_col.g, ctx.link_col.b, 0.22)
                } else {
                    ColorF::rgba(ctx.link_col.r, ctx.link_col.g, ctx.link_col.b, 0.10)
                },
                radius: 5.0,
            });
            ctx.cmds.push(UiDrawCmd::StrokeRect {
                rect: r,
                color: ColorF::rgba(ctx.link_col.r, ctx.link_col.g, ctx.link_col.b, if hov { 0.9 } else { 0.4 }),
                radius: 5.0,
                stroke_width: 0.85,
            });
            ctx.cmds.push(UiDrawCmd::Text {
                rect: RectF::new(r.x + 6.0, r.y, (r.w - 12.0).max(12.0), r.h),
                text: full,
                font_size: fs,
                color: ctx.link_col,
                bold: false,
                align: TextAlign::Center,
            });
            let act = ctx.resolve_link_action(target);
            ctx.hits.push((r, act));
        }
        cx += pill_w + gap;
        row_started = true;
    }
    if row_started {
        y += pill_h + 4.0;
    }
    y
}

// =========================================================================
// Markdown + HTML `<details>` / `<summary>` / `<img>` Parser
// =========================================================================

struct MdParser {
    next_details_id: usize,
    next_img_id: usize,
}

impl MdParser {
    fn new() -> Self {
        Self {
            next_details_id: 1,
            next_img_id: 1,
        }
    }

    fn parse(&mut self, src: &str) -> Vec<MdBlock> {
        let lines: Vec<&str> = src.lines().collect();
        let mut idx = 0usize;
        self.parse_range(&lines, &mut idx, false)
    }

    fn parse_range(&mut self, lines: &[&str], idx: &mut usize, stop_on_details_close: bool) -> Vec<MdBlock> {
        let mut out = Vec::new();
        while *idx < lines.len() {
            let line = lines[*idx];
            let trim = line.trim();

            if stop_on_details_close && contains_tag_ci(trim, "</details>") {
                *idx += 1;
                break;
            }
            if trim.is_empty() {
                *idx += 1;
                continue;
            }
            // Skip pure HTML comment lines (`<!-- ... -->`)
            if trim.starts_with("<!--") {
                while *idx < lines.len() && !lines[*idx].contains("-->") {
                    *idx += 1;
                }
                if *idx < lines.len() {
                    *idx += 1;
                }
                continue;
            }

            // 1. HTML `<details>` / `<summary>` collapsible block (supports inline or multi-line & nested!)
            if let Some(det_blk) = self.try_parse_details(lines, idx) {
                out.push(det_blk);
                continue;
            }

            // 2. Fenced code block (``` or ~~~)
            if trim.starts_with("```") || trim.starts_with("~~~") {
                let fence_ch = trim.as_bytes()[0];
                let fence_len = trim.bytes().take_while(|&b| b == fence_ch).count().max(3);
                let lang = trim[fence_len..].trim().to_string();
                *idx += 1;
                let mut code_lines = Vec::new();
                while *idx < lines.len() {
                    let lt = lines[*idx].trim();
                    if lt.bytes().take_while(|&b| b == fence_ch).count() >= fence_len
                        && lt.bytes().all(|b| b == fence_ch || b.is_ascii_whitespace())
                    {
                        *idx += 1;
                        break;
                    }
                    code_lines.push(lines[*idx].to_string());
                    *idx += 1;
                }
                out.push(MdBlock::CodeBlock { lang, lines: code_lines });
                continue;
            }

            // 3. Thematic break (`---`, `***`, `___`)
            if is_thematic_break(trim) {
                out.push(MdBlock::ThematicBreak);
                *idx += 1;
                continue;
            }

            // 4. ATX Heading (`#`..`######`)
            if let Some((level, raw_h)) = parse_atx_heading(trim) {
                let (clean, _) = clean_inline_markdown(raw_h);
                let anchor = slugify_anchor(&clean);
                out.push(MdBlock::Heading {
                    level,
                    text: clean,
                    anchor,
                });
                *idx += 1;
                continue;
            }

            // 5. Blockquote (`> ...`) + GitHub Alert (`> [!NOTE]` .. `[!CAUTION]`)
            if trim.starts_with('>') {
                let mut q_lines = Vec::new();
                let mut alert_kind = None;
                while *idx < lines.len() {
                    let t = lines[*idx].trim();
                    if let Some(rest) = t.strip_prefix('>') {
                        let r = rest.trim_start();
                        if q_lines.is_empty() && alert_kind.is_none() {
                            if let Some(ak) = parse_github_alert(r) {
                                alert_kind = Some(ak);
                                *idx += 1;
                                continue;
                            }
                        }
                        let (clean, _) = clean_inline_markdown(r);
                        q_lines.push(clean);
                        *idx += 1;
                    } else {
                        break;
                    }
                }
                out.push(MdBlock::Quote { alert_kind, lines: q_lines });
                continue;
            }

            // 6. GFM Pipe Table
            if *idx + 1 < lines.len()
                && trim.contains('|')
                && is_table_separator(lines[*idx + 1].trim())
            {
                let headers: Vec<String> = split_table_row(trim)
                    .into_iter()
                    .map(|c| clean_inline_markdown(&c).0)
                    .collect();
                *idx += 2;
                let mut rows = Vec::new();
                while *idx < lines.len() {
                    let rt = lines[*idx].trim();
                    if rt.is_empty() || !rt.contains('|') {
                        break;
                    }
                    let row: Vec<String> = split_table_row(rt)
                        .into_iter()
                        .map(|c| clean_inline_markdown(&c).0)
                        .collect();
                    rows.push(row);
                    *idx += 1;
                }
                out.push(MdBlock::Table { headers, rows });
                continue;
            }

            // 7. Standalone or inline image(s): `![alt](src)`, `[![alt](src)](href)`, or `<img ...>`
            let line_imgs = self.extract_images_from_line(trim);
            if !line_imgs.is_empty() {
                let leftover = strip_images_from_line(trim);
                if !leftover.trim().is_empty() {
                    let (clean, links) = clean_inline_markdown(&leftover);
                    if !clean.is_empty() {
                        out.push(MdBlock::Paragraph { text: clean, links });
                    }
                }
                out.extend(line_imgs);
                *idx += 1;
                continue;
            }

            // 8. List item (unordered `-/*/+`, ordered `1.`, or task list `- [x]` / `- [ ]`)
            if let Some(item) = parse_list_item(line) {
                out.push(item);
                *idx += 1;
                continue;
            }

            // 9. Skip pure wrapper HTML tags (`<div>`, `</div>`, `<p>`, `</p>`, `<br>`, `<center>`, etc.)
            if is_ignorable_html_wrapper(trim) {
                *idx += 1;
                continue;
            }

            // 10. Normal paragraph (merge consecutive plain text lines)
            let mut para_parts = Vec::new();
            while *idx < lines.len() {
                let l = lines[*idx];
                let t = l.trim();
                if t.is_empty()
                    || t.starts_with('#')
                    || t.starts_with('>')
                    || t.starts_with("```")
                    || t.starts_with("~~~")
                    || is_thematic_break(t)
                    || contains_tag_ci(t, "<details")
                    || (stop_on_details_close && contains_tag_ci(t, "</details>"))
                    || parse_list_item(l).is_some()
                    || has_image_syntax(t)
                    || (*idx + 1 < lines.len() && t.contains('|') && is_table_separator(lines[*idx + 1].trim()))
                {
                    break;
                }
                para_parts.push(t);
                *idx += 1;
            }
            if !para_parts.is_empty() {
                let joined = para_parts.join(" ");
                let (clean, links) = clean_inline_markdown(&joined);
                if !clean.is_empty() || !links.is_empty() {
                    out.push(MdBlock::Paragraph { text: clean, links });
                }
            } else {
                *idx += 1;
            }
        }
        out
    }

    fn try_parse_details(&mut self, lines: &[&str], idx: &mut usize) -> Option<MdBlock> {
        let trim = lines[*idx].trim();
        let low = trim.to_ascii_lowercase();
        let open_pos = low.find("<details")?;
        let tag_end_rel = low[open_pos..].find('>')?;
        let open_tag = &low[open_pos..open_pos + tag_end_rel + 1];
        let default_open = open_tag.contains(" open") || open_tag.contains("open=");

        let id = self.next_details_id;
        self.next_details_id += 1;

        let after_open = trim[open_pos + tag_end_rel + 1..].trim();
        // Handle single-line `<details><summary>Title</summary>Body</details>`
        if let Some(close_pos) = after_open.to_ascii_lowercase().find("</details>") {
            let inner = after_open[..close_pos].trim();
            let (summary, body_rest) = extract_inline_summary(inner);
            let mut children = Vec::new();
            if !body_rest.is_empty() {
                let sub_lines: Vec<&str> = body_rest.lines().collect();
                let mut si = 0;
                children = self.parse_range(&sub_lines, &mut si, false);
            }
            *idx += 1;
            return Some(MdBlock::Details {
                id,
                summary: if summary.is_empty() { "点击展开详情 / Details".into() } else { summary },
                default_open,
                children,
            });
        }

        let mut summary = String::new();
        let mut initial_children = Vec::new();
        if !after_open.is_empty() {
            let (sum, rest) = extract_inline_summary(after_open);
            if !sum.is_empty() {
                summary = sum;
            }
            if !rest.is_empty() {
                let sub_lines: Vec<&str> = rest.lines().collect();
                let mut si = 0;
                initial_children = self.parse_range(&sub_lines, &mut si, false);
            }
        }
        *idx += 1;

        // Look for `<summary>...</summary>` on following lines before body
        while *idx < lines.len() && summary.is_empty() {
            let t = lines[*idx].trim();
            if t.is_empty() {
                *idx += 1;
                continue;
            }
            if contains_tag_ci(t, "</details>") {
                *idx += 1;
                return Some(MdBlock::Details {
                    id,
                    summary: "点击展开详情 / Details".into(),
                    default_open,
                    children: initial_children,
                });
            }
            if contains_tag_ci(t, "<summary") {
                let mut buf = t.to_string();
                while !contains_tag_ci(&buf, "</summary>") && *idx + 1 < lines.len() {
                    *idx += 1;
                    buf.push(' ');
                    buf.push_str(lines[*idx].trim());
                }
                let (sum, rest) = extract_inline_summary(&buf);
                summary = sum;
                if !rest.is_empty() {
                    let sub_lines: Vec<&str> = rest.lines().collect();
                    let mut si = 0;
                    initial_children.extend(self.parse_range(&sub_lines, &mut si, false));
                }
                *idx += 1;
                break;
            } else {
                break;
            }
        }

        let mut children = initial_children;
        children.extend(self.parse_range(lines, idx, true));
        if summary.is_empty() {
            summary = "点击展开详情 / Details".into();
        }
        Some(MdBlock::Details {
            id,
            summary,
            default_open,
            children,
        })
    }

    fn extract_images_from_line(&mut self, line: &str) -> Vec<MdBlock> {
        let mut imgs = Vec::new();
        // 1. Markdown linked images `[![alt](src)](href)` and plain `![alt](src)`
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            // Linked badge/image: `[![alt](src)](href)`
            if i + 2 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'!' && bytes[i + 2] == b'[' {
                if let Some((alt, src, after_img)) = parse_md_img_at(line, i + 1) {
                    if after_img < bytes.len() && bytes[after_img] == b']' {
                        if let Some((href, end_pos)) = parse_paren_target(line, after_img + 1) {
                            let img_id = self.next_img_id;
                            self.next_img_id += 1;
                            imgs.push(MdBlock::Image {
                                alt,
                                src,
                                link_url: Some(href),
                                hint_width: None,
                                img_id,
                            });
                            i = end_pos;
                            continue;
                        }
                    }
                }
            }
            // Plain image: `![alt](src)`
            if i + 1 < bytes.len() && bytes[i] == b'!' && bytes[i + 1] == b'[' {
                if let Some((alt, src, end_pos)) = parse_md_img_at(line, i) {
                    let img_id = self.next_img_id;
                    self.next_img_id += 1;
                    imgs.push(MdBlock::Image {
                        alt,
                        src,
                        link_url: None,
                        hint_width: None,
                        img_id,
                    });
                    i = end_pos;
                    continue;
                }
            }
            // HTML `<img ...>`
            if bytes[i] == b'<' && line[i..].to_ascii_lowercase().starts_with("<img") {
                if let Some(gt_rel) = line[i..].find('>') {
                    let tag = &line[i..i + gt_rel + 1];
                    if let Some(src) = extract_html_attr(tag, "src") {
                        let alt = extract_html_attr(tag, "alt").unwrap_or_default();
                        let hint_width = extract_html_attr(tag, "width")
                            .and_then(|s| s.trim_end_matches("px").trim().parse::<f32>().ok())
                            .filter(|&w| w >= 24.0 && w <= 2400.0);
                        let img_id = self.next_img_id;
                        self.next_img_id += 1;
                        imgs.push(MdBlock::Image {
                            alt,
                            src,
                            link_url: None,
                            hint_width,
                            img_id,
                        });
                    }
                    i += gt_rel + 1;
                    continue;
                }
            }
            i += 1;
        }
        imgs
    }
}

// =========================================================================
// Image Decoding & Path Resolution Helpers
// =========================================================================

fn collect_details_defaults(blocks: &[MdBlock], map: &mut HashMap<usize, bool>) {
    for b in blocks {
        if let MdBlock::Details { id, default_open, children, .. } = b {
            map.insert(*id, *default_open);
            collect_details_defaults(children, map);
        }
    }
}

fn collect_images(blocks: &[MdBlock], out: &mut Vec<(usize, String)>) {
    for b in blocks {
        match b {
            MdBlock::Image { img_id, src, .. } => out.push((*img_id, src.clone())),
            MdBlock::Details { children, .. } => collect_images(children, out),
            _ => {}
        }
    }
}

fn load_markdown_image(
    src: &str,
    base_dir: &Path,
    img_id: usize,
    engine: &JojiuEngine,
) -> MdImageStatus {
    let clean_src = src.trim().trim_matches(|c| c == '<' || c == '>');
    let thumb_id = THUMB_ID_MD_IMG_BASE + img_id as u64;

    // 1. Inline Base64 Data URI (`data:image/png;base64,...`)
    if let Some(rest) = clean_src.strip_prefix("data:image/") {
        if let Some(b64_pos) = rest.find(";base64,") {
            let b64 = &rest[b64_pos + 8..];
            if let Some(raw_bytes) = decode_base64(b64) {
                if let Ok(frame) = decode_memory_image_rgba8(&raw_bytes) {
                    return MdImageStatus::Loaded {
                        thumb_id,
                        w: frame.0,
                        h: frame.1,
                        rgba: frame.2,
                    };
                }
            }
        }
        return MdImageStatus::Missing {
            _resolved: "data:image (decode failed)".into(),
        };
    }

    // 2. Remote URL (strictly offline privacy boundary — never fetch over network silently)
    if clean_src.starts_with("http://") || clean_src.starts_with("https://") {
        return MdImageStatus::RemoteOffline {
            url: clean_src.to_string(),
        };
    }

    // 3. Local path (relative, absolute, or `file:///...`, with URL percent-decoding)
    let stripped = clean_src
        .split('?')
        .next()
        .unwrap_or(clean_src)
        .split('#')
        .next()
        .unwrap_or(clean_src);
    let stripped = stripped
        .strip_prefix("file:///")
        .or_else(|| stripped.strip_prefix("file://"))
        .unwrap_or(stripped);
    let decoded = percent_decode(stripped);
    let p = Path::new(&decoded);
    let resolved = if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    };

    if !resolved.is_file() {
        return MdImageStatus::Missing {
            _resolved: resolved.display().to_string(),
        };
    }

    // Decode using JojiuEngine (supports PNG, JPG, WebP, SVG, GIF, BMP, ICO, AVIF, HEIC, TIFF, etc.)
    if let Ok(frame) = engine.load_frame(&resolved, Some(1600), None) {
        let rgba = match &frame.pixels {
            PixelBuffer::Rgba8(v) => v.clone(),
            PixelBuffer::Rgba16(v) => v.iter().map(|&x| (x >> 8) as u8).collect(),
            PixelBuffer::RgbaF32(v) => v
                .iter()
                .map(|&x| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
                .collect(),
        };
        if frame.width > 0 && frame.height > 0 && rgba.len() == (frame.width * frame.height * 4) as usize {
            return MdImageStatus::Loaded {
                thumb_id,
                w: frame.width,
                h: frame.height,
                rgba,
            };
        }
    }

    MdImageStatus::Missing {
        _resolved: resolved.display().to_string(),
    }
}

fn decode_memory_image_rgba8(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), ()> {
    let fmt = jojiu_codec::io::detect_format(Path::new("inline.png"), bytes);
    let frame = jojiu_codec::image_dec::decode_standard_image_scaled(bytes, fmt, false, 1600).map_err(|_| ())?;
    let rgba = match frame.pixels {
        PixelBuffer::Rgba8(v) => v,
        PixelBuffer::Rgba16(v) => v.into_iter().map(|x| (x >> 8) as u8).collect(),
        PixelBuffer::RgbaF32(v) => v
            .into_iter()
            .map(|x| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
            .collect(),
    };
    if frame.width > 0 && frame.height > 0 {
        Ok((frame.width, frame.height, rgba))
    } else {
        Err(())
    }
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

// =========================================================================
// Text Parsing, Wrapping & Cleanup Helpers
// =========================================================================

fn contains_tag_ci(line: &str, needle_lower: &str) -> bool {
    line.to_ascii_lowercase().contains(needle_lower)
}

fn extract_inline_summary(s: &str) -> (String, String) {
    let low = s.to_ascii_lowercase();
    let Some(start) = low.find("<summary") else {
        return (String::new(), s.trim().to_string());
    };
    let Some(gt_rel) = low[start..].find('>') else {
        return (String::new(), s.trim().to_string());
    };
    let content_start = start + gt_rel + 1;
    let Some(end_rel) = low[content_start..].find("</summary>") else {
        let raw = strip_html_tags(&s[content_start..]);
        return (clean_inline_markdown(&raw).0, String::new());
    };
    let content_end = content_start + end_rel;
    let raw_sum = strip_html_tags(&s[content_start..content_end]);
    let (clean_sum, _) = clean_inline_markdown(&raw_sum);
    let rest = s[content_end + "</summary>".len()..].trim().to_string();
    (clean_sum, rest)
}

fn strip_html_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}

fn is_ignorable_html_wrapper(trim: &str) -> bool {
    let low = trim.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "<div align=\"center\">"
            | "<div>"
            | "</div>"
            | "<p>"
            | "</p>"
            | "<p align=\"center\">"
            | "<center>"
            | "</center>"
            | "<br>"
            | "<br/>"
            | "<br />"
            | "<hr>"
            | "<hr/>"
            | "</details>"
    )
}

fn is_thematic_break(trim: &str) -> bool {
    if trim.len() < 3 {
        return false;
    }
    let mut ch_opt = None;
    let mut count = 0usize;
    for ch in trim.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if matches!(ch, '-' | '*' | '_') {
            if let Some(prev) = ch_opt {
                if prev != ch {
                    return false;
                }
            } else {
                ch_opt = Some(ch);
            }
            count += 1;
        } else {
            return false;
        }
    }
    count >= 3
}

fn parse_atx_heading(trim: &str) -> Option<(u8, &str)> {
    let hashes = trim.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = &trim[hashes..];
        if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') {
            return Some((hashes as u8, rest.trim().trim_end_matches('#').trim()));
        }
    }
    None
}

fn parse_github_alert(s: &str) -> Option<String> {
    let t = s.trim();
    for k in ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"] {
        if t.eq_ignore_ascii_case(&format!("[!{k}]")) {
            return Some(k.to_string());
        }
    }
    None
}

fn is_table_separator(trim: &str) -> bool {
    if !trim.contains('|') || !trim.contains('-') {
        return false;
    }
    let mut has_dash = false;
    for ch in trim.chars() {
        if ch == '-' {
            has_dash = true;
        } else if !matches!(ch, '|' | ':' | ' ' | '\t') {
            return false;
        }
    }
    has_dash
}

fn split_table_row(trim: &str) -> Vec<String> {
    let s = trim.trim_matches('|');
    s.split('|').map(|c| c.trim().to_string()).collect()
}

fn parse_list_item(line: &str) -> Option<MdBlock> {
    let leading_spaces = line.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
    let indent = leading_spaces / 2;
    let rest = line[leading_spaces..].trim_start();

    // Unordered list `- `, `* `, `+ `
    if let Some(body) = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))
    {
        let (checked, text_raw) = if let Some(r) = body.strip_prefix("[x] ").or_else(|| body.strip_prefix("[X] ")) {
            (Some(true), r)
        } else if let Some(r) = body.strip_prefix("[ ] ") {
            (Some(false), r)
        } else {
            (None, body)
        };
        let (text, links) = clean_inline_markdown(text_raw);
        return Some(MdBlock::ListItem {
            ordered: false,
            index: 0,
            indent,
            checked,
            text,
            links,
        });
    }

    // Ordered list `1. `
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && digits <= 5 {
        let after = &rest[digits..];
        if let Some(body) = after.strip_prefix(". ").or_else(|| after.strip_prefix(") ")) {
            let index = rest[..digits].parse::<usize>().unwrap_or(1);
            let (text, links) = clean_inline_markdown(body);
            return Some(MdBlock::ListItem {
                ordered: true,
                index,
                indent,
                checked: None,
                text,
                links,
            });
        }
    }
    None
}

fn parse_md_img_at(s: &str, start: usize) -> Option<(String, String, usize)> {
    let bytes = s.as_bytes();
    if start + 1 >= bytes.len() || bytes[start] != b'!' || bytes[start + 1] != b'[' {
        return None;
    }
    let close_b = s[start + 2..].find(']')? + start + 2;
    let alt = s[start + 2..close_b].to_string();
    let (target, end_pos) = parse_paren_target(s, close_b + 1)?;
    // Strip optional quoted title (`"title"` or `'title'`) while preserving spaces in local file paths!
    let mut t = target.trim();
    if let Some(stripped) = t.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        t = stripped.trim();
    } else if (t.ends_with('"') || t.ends_with('\'')) && t.len() >= 2 {
        let q = t.as_bytes()[t.len() - 1] as char;
        if let Some(open_q) = t[..t.len() - 1].rfind(q) {
            let before = t[..open_q].trim_end();
            if !before.is_empty() && open_q > 0 && t.as_bytes()[open_q - 1].is_ascii_whitespace() {
                t = before;
            }
        }
    }
    let src = t.trim_matches(|c| c == '<' || c == '>').to_string();
    if src.is_empty() {
        return None;
    }
    Some((alt, src, end_pos))
}

fn parse_paren_target(s: &str, start: usize) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    if start >= bytes.len() || bytes[start] != b'(' {
        return None;
    }
    let mut depth = 1usize;
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            depth += 1;
        } else if bytes[i] == b')' {
            depth -= 1;
            if depth == 0 {
                return Some((s[start + 1..i].trim().to_string(), i + 1));
            }
        }
        i += 1;
    }
    None
}

fn extract_html_attr(tag: &str, attr: &str) -> Option<String> {
    let low = tag.to_ascii_lowercase();
    let needle = format!("{attr}=");
    let pos = low.find(&needle)?;
    let rest = tag[pos + needle.len()..].trim_start();
    let quote = rest.as_bytes().first().copied()?;
    if quote == b'"' || quote == b'\'' {
        let inner = &rest[1..];
        let end = inner.find(quote as char)?;
        Some(inner[..end].to_string())
    } else {
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        Some(rest[..end].to_string())
    }
}

fn has_image_syntax(s: &str) -> bool {
    s.contains("![") || s.to_ascii_lowercase().contains("<img")
}

fn strip_images_from_line(s: &str) -> String {
    let mut out = String::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 2 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'!' && bytes[i + 2] == b'[' {
            if let Some((_, _, after_img)) = parse_md_img_at(s, i + 1) {
                if after_img < bytes.len() && bytes[after_img] == b']' {
                    if let Some((_, end_pos)) = parse_paren_target(s, after_img + 1) {
                        i = end_pos;
                        continue;
                    }
                }
            }
        }
        if i + 1 < bytes.len() && bytes[i] == b'!' && bytes[i + 1] == b'[' {
            if let Some((_, _, end_pos)) = parse_md_img_at(s, i) {
                i = end_pos;
                continue;
            }
        }
        if bytes[i] == b'<' && s[i..].to_ascii_lowercase().starts_with("<img") {
            if let Some(gt_rel) = s[i..].find('>') {
                i += gt_rel + 1;
                continue;
            }
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Strip inline Markdown punctuation (`**`, `*`, `` ` ``, `~~`, HTML tags) and extract `[label](url)` links.
fn clean_inline_markdown(input: &str) -> (String, Vec<(String, String)>) {
    let mut out = String::with_capacity(input.len());
    let mut links = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // Inline `[label](url)` link
        if bytes[i] == b'[' && (i == 0 || bytes[i - 1] != b'!') {
            if let Some(cb_rel) = input[i + 1..].find(']') {
                let cb = i + 1 + cb_rel;
                if let Some((url, end_pos)) = parse_paren_target(input, cb + 1) {
                    let raw_lbl = &input[i + 1..cb];
                    let clean_lbl = strip_emphasis(raw_lbl);
                    out.push_str(&clean_lbl);
                    let clean_url = url.split_whitespace().next().unwrap_or("").to_string();
                    if !clean_url.is_empty() {
                        links.push((clean_lbl, clean_url));
                    }
                    i = end_pos;
                    continue;
                }
            }
        }
        // Simple inline HTML `<br>` / `<b>` / `<code>` / `<a>` tags
        if bytes[i] == b'<' {
            if let Some(gt_rel) = input[i..].find('>') {
                let tag = &input[i..i + gt_rel + 1];
                let low = tag.to_ascii_lowercase();
                if low.starts_with("<br") {
                    out.push(' ');
                    i += gt_rel + 1;
                    continue;
                }
                if low.starts_with("<a ") || low.starts_with("</a>") || low.starts_with("<b") || low.starts_with("</b")
                    || low.starts_with("<strong") || low.starts_with("</strong")
                    || low.starts_with("<code") || low.starts_with("</code")
                    || low.starts_with("<em") || low.starts_with("</em")
                    || low.starts_with("<span") || low.starts_with("</span")
                    || low.starts_with("<sub") || low.starts_with("</sub")
                    || low.starts_with("<sup") || low.starts_with("</sup")
                {
                    if low.starts_with("<a ") {
                        if let Some(href) = extract_html_attr(tag, "href") {
                            links.push((href.clone(), href));
                        }
                    }
                    i += gt_rel + 1;
                    continue;
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    let cleaned = strip_emphasis(&out)
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ");
    (cleaned.trim().to_string(), links)
}

fn strip_emphasis(s: &str) -> String {
    let s = s.replace("**", "").replace("__", "").replace("~~", "");
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if ch == '`' {
            continue;
        }
        if ch == '\\' && idx + 1 < chars.len() && matches!(chars[idx + 1], '*' | '_' | '#' | '[' | ']' | '`' | '|') {
            continue;
        }
        out.push(ch);
    }
    out
}

fn slugify_anchor(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' || ('\u{4E00}'..='\u{9FFF}').contains(&ch) {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else if ch.is_whitespace() {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Estimate visual half-width character units (CJK/full-width = 1.95, wide uppercase = 1.15, narrow = 0.65).
fn estimate_units(s: &str) -> f32 {
    s.chars().map(char_units).sum()
}

#[inline]
fn char_units(ch: char) -> f32 {
    if ch as u32 >= 0x2E80 {
        1.92
    } else if matches!(ch, 'i' | 'l' | 'I' | '1' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' | ' ') {
        0.62
    } else if matches!(ch, 'W' | 'M' | 'w' | 'm' | '@' | '%') {
        1.25
    } else if ch.is_ascii_uppercase() {
        1.08
    } else {
        0.95
    }
}

/// Word/CJK-aware text wrapper fitting lines cleanly inside `max_px` at `font_size`.
fn wrap_text(text: &str, max_px: f32, font_size: f32) -> Vec<String> {
    let unit_px = (font_size * 0.56).max(4.0);
    let max_units = (max_px / unit_px).max(8.0);
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_u = 0.0_f32;
    let mut last_break_byte: Option<usize> = None;

    for ch in text.chars() {
        if ch == '\n' {
            lines.push(std::mem::take(&mut cur));
            cur_u = 0.0;
            last_break_byte = None;
            continue;
        }
        let u = char_units(ch);
        if cur_u + u > max_units && !cur.is_empty() {
            if let Some(bp) = last_break_byte {
                if bp > 0 && bp < cur.len() {
                    let tail = cur[bp..].trim_start().to_string();
                    cur.truncate(bp);
                    lines.push(cur.trim_end().to_string());
                    cur = tail;
                    cur_u = estimate_units(&cur);
                    last_break_byte = None;
                    cur.push(ch);
                    cur_u += u;
                    continue;
                }
            }
            lines.push(std::mem::take(&mut cur));
            cur_u = 0.0;
            last_break_byte = None;
            if ch == ' ' {
                continue;
            }
        }
        if ch == ' ' || ch == '/' || ch == '-' || ch as u32 >= 0x2E80 {
            last_break_byte = Some(cur.len() + ch.len_utf8());
        }
        cur.push(ch);
        cur_u += u;
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_details_summary_and_images_cleanly() {
        let md = r#"
# Title

![Logo](ico/about_logo_128.png)

<img src="sc test/01_photo/sample.png" alt="Sample" width="320" />

<details>
<summary>点击展开参数</summary>

- 项目 1
- [x] 已完成任务

<details open>
<summary>二级折叠块</summary>

| 名称 | 值 |
| :--- | :--- |
| 引擎 | Pure Rust |

</details>
</details>
"#;
        let mut p = MdParser::new();
        let blocks = p.parse(md);
        assert!(blocks.iter().any(|b| matches!(b, MdBlock::Heading { level: 1, .. })));
        assert_eq!(
            blocks.iter().filter(|b| matches!(b, MdBlock::Image { .. })).count(),
            2
        );
        let det = blocks
            .iter()
            .find_map(|b| match b {
                MdBlock::Details { summary, default_open, children, .. } => {
                    Some((summary.clone(), *default_open, children.clone()))
                }
                _ => None,
            })
            .expect("top-level details block");
        assert_eq!(det.0, "点击展开参数");
        assert!(!det.1);
        assert!(det.2.iter().any(|c| matches!(c, MdBlock::Details { default_open: true, .. })));
    }

    #[test]
    fn opens_markdown_decodes_local_image_and_toggles_details() {
        let engine = JojiuEngine::try_new_native(
            jojiu_core::GpuKind::Discrete,
            "Test".into(),
            "D3D11".into(),
        )
        .expect("engine");
        let tmp = std::env::temp_dir().join("jojiu_md_view_test.md");
        let logo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("ico")
            .join("about_logo_128.png");
        let content = format!(
            "# 测试文档\n\n![Logo]({})\n\n<details>\n<summary>展开详情</summary>\n\n内部内容\n\n</details>\n",
            logo.display().to_string().replace('\\', "/")
        );
        std::fs::write(&tmp, content).unwrap();

        let mut ctrl = MarkdownViewCtrl::default();
        let (_evict, uploads) = ctrl.open(&tmp, &engine).expect("open md");
        let _ = std::fs::remove_file(&tmp);

        assert!(ctrl.active);
        assert_eq!(ctrl.total_details, 1);
        assert_eq!(uploads.len(), 1, "local PNG image should be decoded & uploaded");
        assert_eq!(uploads[0].1, 128);
        assert_eq!(uploads[0].2, 128);
        assert_eq!(ctrl.details_open.get(&1), Some(&false));

        // Simulate clicking the disclosure triangle / summary header
        ctrl.apply_action(MarkdownAction::ToggleDetails(1));
        assert_eq!(ctrl.details_open.get(&1), Some(&true));
        ctrl.apply_action(MarkdownAction::CollapseAllDetails);
        assert_eq!(ctrl.details_open.get(&1), Some(&false));

        // Verify real LEGAL.md 29-row 7-column open-source table matches `OSS_COMPONENTS`
        let legal_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("LEGAL.md");
        let legal_src = std::fs::read_to_string(&legal_path).expect("read LEGAL.md");
        let mut p = MdParser::new();
        let blocks = p.parse(&legal_src);
        let tbl = blocks
            .iter()
            .find_map(|b| match b {
                MdBlock::Table { headers, rows } => Some((headers.len(), rows.len())),
                _ => None,
            })
            .expect("LEGAL.md must contain the OSS table");
        assert_eq!(tbl.0, 7);
        assert_eq!(tbl.1, crate::about_oss::OSS_COMPONENTS.len());
    }
}
