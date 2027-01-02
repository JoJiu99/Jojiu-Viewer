// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Native 2-Column Ultra-Detailed Image Information Modal, F1 Shortcuts Guide Modal,
//! and Persistent User Preferences / Star Ratings Storage.

use crate::app::{ActiveImageMeta, format_aspect_ratio, format_size};
use crate::i18n::AppLang;
use crate::theme::{space, CanvasBgPreset, UiAppearance, ViewerPalette};
use jojiu_render::{ColorF, RectF, TextAlign, UiDrawCmd};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum DialogAction {
    Close,
    CopyImageInfo,
    SaveImageInfo,
}

/// Build comprehensive 2-column (23 left + 23 right = 46 parameters!) studio Image Information tables.
pub fn build_image_info_columns(
    meta: Option<&ActiveImageMeta>,
    raw_sensor_mode: bool,
    lang: AppLang,
) -> (Vec<(&'static str, String)>, Vec<(&'static str, String)>) {
    let vo = |s: &str| -> String {
        if s.trim().is_empty() {
            "-".into()
        } else {
            lang.localize_meta(s)
        }
    };

    let Some(m) = meta else {
        return (vec![(lang.t("k_v_state"), "-".into())], vec![]);
    };

    let path_str = m.path.display().to_string();
    let dir_str = m
        .path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "-".into());
    let file_name = m
        .path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("-")
        .to_string();
    let ext_str = m
        .path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "-".into());
    let size_str = if m.file_bytes > 0 {
        format!("{} ({} B)", format_size(m.file_bytes), m.file_bytes)
    } else {
        "-".into()
    };
    let total_px = m.width as u64 * m.height as u64;
    let mp = total_px as f64 / 1_000_000.0;
    let dim_str = format!("{} × {} px ({:.2} MP)", m.width, m.height, mp);
    let total_px_str = format!("{total_px} px");
    let ar_str = format_aspect_ratio(m.width, m.height);
    let print_cm_str = if m.width > 0 && m.height > 0 {
        let w_cm = m.width as f64 / 300.0 * 2.54;
        let h_cm = m.height as f64 / 300.0 * 2.54;
        format!("{w_cm:.1} × {h_cm:.1} cm @ 300 DPI")
    } else {
        "-".into()
    };
    let uncomp_bytes = total_px * if m.source_bits > 8 { 8 } else { 4 };
    let comp_ratio_str = if m.file_bytes > 0 && uncomp_bytes > 0 {
        format!("{:.2}:1 ({} {})", uncomp_bytes as f64 / m.file_bytes as f64, lang.t("meta_raw_approx"), format_size(uncomp_bytes))
    } else {
        "-".into()
    };
    let bits_str = if m.is_raw_file && raw_sensor_mode {
        format!("{}-bit ({})", m.source_bits, lang.t("meta_raw_short"))
    } else {
        format!("{}-bit / ch ({}-bit RGBA)", m.source_bits, m.source_bits as u32 * 4)
    };
    let decode_str = format!("{:.1} ms · {}", m.decode_ms, vo(&m.backend_label));
    let tex_str = format!(
        "{} × {} px ({})",
        m.tex_width,
        m.tex_height,
        if m.tex_width >= m.width { lang.t("ii_1to1") } else { lang.t("ii_pyramid") }
    );
    let cs_str = if !m.icc_label.is_empty() {
        lang.localize_meta(&m.icc_label)
    } else {
        vo(&m.exif.source_color_space)
    };
    let fs_meta = std::fs::metadata(&m.path).ok();
    let created_str = fs_meta
        .as_ref()
        .and_then(|md| md.created().ok())
        .and_then(|st| st.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| {
            let local_secs = d.as_secs() as i64 + 8 * 3600;
            let days = local_secs.div_euclid(86_400);
            let rem = local_secs.rem_euclid(86_400);
            let z = days + 719_468;
            let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
            let doe = (z - era * 146_097) as u64;
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let y = yoe as i64 + era * 400;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp_m = (5 * doy + 2) / 153;
            let day = doy - (153 * mp_m + 2) / 5 + 1;
            let mon = if mp_m < 10 { mp_m + 3 } else { mp_m - 9 };
            let yr = if mon <= 2 { y + 1 } else { y };
            format!("{yr:04}-{mon:02}-{day:02} {:02}:{:02}:{:02}", rem / 3600, (rem % 3600) / 60, rem % 60)
        })
        .unwrap_or_else(|| "-".into());
    let readonly_str = fs_meta
        .as_ref()
        .map(|md| if md.permissions().readonly() { lang.t("ii_ro") } else { lang.t("ii_rw") })
        .unwrap_or("-")
        .to_string();
    let e = &m.exif;

    let left = vec![
        (lang.t("ii_name"), file_name),
        (lang.t("ii_dir"), dir_str),
        (lang.t("ii_path"), path_str),
        (lang.t("k_format"), format!("{ext_str} · {}", lang.localize_meta(&m.format_label))),
        (lang.t("k_v_size"), size_str),
        (lang.t("ii_comp"), comp_ratio_str),
        (lang.t("k_v_res"), dim_str),
        (lang.t("ii_total_px"), total_px_str),
        (lang.t("ii_ratio"), ar_str),
        (lang.t("ii_print"), print_cm_str),
        (lang.t("k_bits"), bits_str),
        (lang.t("k_chroma"), if m.chroma_label.is_empty() { "-".into() } else { m.chroma_label.clone() }),
        (lang.t("ii_tex"), tex_str),
        (lang.t("k_v_dec"), decode_str),
        (lang.t("ii_access"), readonly_str),
        (lang.t("ii_created"), created_str),
        (lang.t("ii_modified"), vo(&e.modified_time)),
        (lang.t("k_date"), vo(&e.capture_time)),
        (lang.t("ii_digitized"), vo(&e.digitized_time)),
        (lang.t("k_make"), vo(&e.camera_make)),
        (lang.t("k_camera"), vo(&e.camera_model)),
        (lang.t("k_serial"), vo(&e.body_serial)),
        (lang.t("k_lens"), vo(&e.lens_model)),
        (lang.t("k_lens_spec"), vo(&e.lens_spec)),
    ];

    let right = vec![
        (lang.t("k_focal"), vo(&e.focal_length)),
        (lang.t("ii_f35"), vo(&e.focal_length_35mm)),
        (lang.t("k_aperture"), vo(&e.f_number)),
        (lang.t("ii_max_ap"), vo(&e.max_aperture)),
        (lang.t("k_shutter"), vo(&e.exposure_time)),
        (lang.t("ii_ev"), vo(&e.exposure_bias)),
        (lang.t("k_iso"), vo(&e.iso)),
        (lang.t("k_meter"), vo(&e.metering_mode)),
        (lang.t("ii_wb"), vo(&e.white_balance)),
        (lang.t("k_flash"), vo(&e.flash)),
        (lang.t("k_program"), vo(&e.exposure_program)),
        (lang.t("ii_exp_mode"), vo(&e.exposure_mode)),
        (lang.t("k_scene"), vo(&e.scene_capture_type)),
        (lang.source_space(), cs_str),
        (lang.cmm_engine(), "moxcms 16b → 32b Float 65³ LUT".into()),
        (lang.t("cm_intent"), "Relative Colorimetric + BPC".into()),
        (lang.t("ii_orient"), vo(&e.orientation)),
        (lang.t("ii_contrast"), vo(&e.contrast)),
        (lang.t("ii_sat"), vo(&e.saturation)),
        (lang.t("ii_sharp"), vo(&e.sharpness)),
        (lang.t("k_software"), vo(&e.software)),
        (lang.t("k_doc_pages"), if m.pdf_total_pages > 1 {
            format!("{} / {}", m.pdf_page + 1, m.pdf_total_pages)
        } else if m.is_psb_stream {
            "PSB/TIFF Zero-RAM Stream".into()
        } else if m.is_svg_vector {
            "Infinite Vector ROI".into()
        } else if m.is_raw_file {
            lang.t("meta_raw_short").into()
        } else {
            "1 / 1".into()
        }),
        (lang.t("k_ai_meta"), m.ai_meta.as_ref().map(|a| {
            if a.generator.is_empty() { "Detected".into() } else { a.generator.clone() }
        }).unwrap_or_else(|| "-".into())),
    ];

    (left, right)
}

/// Format all Image Information + AI Generation Metadata as clean UTF-8 text for Copy / Save `.txt`.
pub fn format_image_info_plain_text(
    meta: Option<&ActiveImageMeta>,
    raw_sensor_mode: bool,
    lang: AppLang,
) -> String {
    let (left, right) = build_image_info_columns(meta, raw_sensor_mode, lang);
    let mut out = String::new();
    out.push_str(&format!("=== {} · {} ===\n", lang.app_title(), lang.t("dlg_info_title")));
    for (k, v) in left.iter().chain(right.iter()) {
        out.push_str(&format!("{k}: {v}\n"));
    }
    if let Some(ci) = meta.and_then(|m| m.comic_info.as_ref()) {
        out.push_str(&format!(
            "\n--- {} ---\n",
            if lang.is_zh() { "漫画信息 (ComicInfo.xml)" } else { "Comic Info (ComicInfo.xml)" }
        ));
        let mut push_f = |k: &str, v: &str| {
            if !v.is_empty() {
                out.push_str(&format!("{k}: {v}\n"));
            }
        };
        push_f(if lang.is_zh() { "标题" } else { "Title" }, &ci.title);
        push_f(if lang.is_zh() { "系列" } else { "Series" }, &ci.formatted_series());
        push_f(if lang.is_zh() { "作者/编剧" } else { "Writer" }, &ci.writer.join(", "));
        push_f(if lang.is_zh() { "画师/线稿" } else { "Penciller" }, &ci.penciller.join(", "));
        push_f(if lang.is_zh() { "描线" } else { "Inker" }, &ci.inker.join(", "));
        push_f(if lang.is_zh() { "上色" } else { "Colorist" }, &ci.colorist.join(", "));
        push_f(if lang.is_zh() { "嵌字" } else { "Letterer" }, &ci.letterer.join(", "));
        push_f(if lang.is_zh() { "封面画师" } else { "Cover Artist" }, &ci.cover_artist.join(", "));
        push_f(if lang.is_zh() { "编辑" } else { "Editor" }, &ci.editor.join(", "));
        push_f(if lang.is_zh() { "翻译" } else { "Translator" }, &ci.translator.join(", "));
        push_f(if lang.is_zh() { "出版社" } else { "Publisher" }, &ci.publisher);
        push_f(if lang.is_zh() { "出版品牌" } else { "Imprint" }, &ci.imprint);
        push_f(if lang.is_zh() { "发行日期" } else { "Release Date" }, &ci.release_date());
        push_f(if lang.is_zh() { "语言" } else { "Language" }, &ci.language_iso);
        push_f(if lang.is_zh() { "分级" } else { "Age Rating" }, &ci.age_rating);
        push_f(if lang.is_zh() { "漫画方向" } else { "Manga" }, &ci.manga);
        push_f(if lang.is_zh() { "类型" } else { "Genre" }, &ci.genre.join(", "));
        push_f(if lang.is_zh() { "标签" } else { "Tags" }, &ci.tags.join(", "));
        push_f(if lang.is_zh() { "角色" } else { "Characters" }, &ci.characters.join(", "));
        push_f(if lang.is_zh() { "团体" } else { "Teams" }, &ci.teams.join(", "));
        push_f(if lang.is_zh() { "地点" } else { "Locations" }, &ci.locations.join(", "));
        push_f(if lang.is_zh() { "剧情线" } else { "Story Arc" }, &ci.story_arc.join(", "));
        push_f(if lang.is_zh() { "系列分组" } else { "Series Group" }, &ci.series_group.join(", "));
        push_f("ISBN/GTIN", &ci.gtin);
        push_f(if lang.is_zh() { "评分" } else { "Rating" }, &ci.community_rating);
        push_f(if lang.is_zh() { "链接" } else { "Web" }, &ci.web);
        push_f(if lang.is_zh() { "简介" } else { "Summary" }, &ci.summary);
        push_f(if lang.is_zh() { "备注" } else { "Notes" }, &ci.notes);
    }
    if let Some(ai) = meta.and_then(|m| m.ai_meta.as_ref()) {
        out.push_str(&format!("\n--- {} ---\n", lang.t("k_ai_meta")));
        if !ai.generator.is_empty() {
            out.push_str(&format!("Generator: {}\n", ai.generator));
        }
        if !ai.positive_prompt.is_empty() {
            out.push_str(&format!("Prompt: {}\n", ai.positive_prompt));
        }
        if !ai.negative_prompt.is_empty() {
            out.push_str(&format!("Negative Prompt: {}\n", ai.negative_prompt));
        }
        if !ai.params_line.is_empty() {
            out.push_str(&format!("Parameters: {}\n", ai.params_line));
        }
    }
    out
}

/// Render the native 2-column scrollable Image Information Modal (returns `max_scroll`).
#[allow(clippy::too_many_arguments)]
pub fn emit_image_info_modal(
    win_w: f32,
    win_h: f32,
    scroll_y: f32,
    detached: bool,
    meta: Option<&ActiveImageMeta>,
    raw_sensor_mode: bool,
    pal: ViewerPalette,
    lang: AppLang,
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<(RectF, DialogAction)>,
) -> f32 {
    if !detached {
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(0.0, 0.0, win_w, win_h),
            color: pal.bg_modal_backdrop,
            radius: 0.0,
        });
    }

    let (mx, my, mw, mh, rad) = if detached {
        (0.0, 0.0, win_w, win_h, 0.0)
    } else {
        let mw = (win_w - 64.0).clamp(620.0, 860.0);
        let mh = (win_h - 60.0).clamp(420.0, 660.0);
        ((win_w - mw) * 0.5, (win_h - mh) * 0.5, mw, mh, 10.0)
    };
    let modal = RectF::new(mx, my, mw, mh);

    cmds.push(UiDrawCmd::FillRect {
        rect: modal,
        color: pal.bg_panel,
        radius: rad,
    });
    cmds.push(UiDrawCmd::StrokeRect {
        rect: modal,
        color: pal.border_strong,
        radius: rad,
        stroke_width: 1.2,
    });

    // Header (`hdr_h = 44px`, exact `space::OUTER` = 16px left/right edges)
    let hdr_h = 44.0;
    let footer_h = 52.0;
    let x_btn = RectF::new(mx + mw - space::OUTER - 26.0, my + (hdr_h - 26.0) * 0.5, 26.0, 26.0);
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(mx + space::OUTER, my + (hdr_h - 26.0) * 0.5, (x_btn.x - mx - space::OUTER - space::SECTION).max(160.0), 26.0),
        text: lang.t("dlg_info_title").into(),
        font_size: 15.0,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Left,
    });
    cmds.push(UiDrawCmd::FillRect {
        rect: x_btn,
        color: pal.bg_capsule,
        radius: 13.0,
    });
    cmds.push(UiDrawCmd::Text {
        rect: x_btn,
        text: "×".into(),
        font_size: 16.0,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Center,
    });
    hits.push((x_btn, DialogAction::Close));

    cmds.push(UiDrawCmd::Line {
        x0: mx + space::OUTER,
        y0: my + hdr_h,
        x1: mx + mw - space::OUTER,
        y1: my + hdr_h,
        color: pal.border_subtle,
        stroke_width: 1.0,
    });

    let viewport = RectF::new(
        mx + space::OUTER,
        my + hdr_h + space::SECTION,
        mw - space::OUTER * 2.0,
        mh - hdr_h - footer_h - space::SECTION * 2.0,
    );
    cmds.push(UiDrawCmd::PushClip(viewport));

    let (left, right) = build_image_info_columns(meta, raw_sensor_mode, lang);
    let col_gap = space::SECTION;
    let col_w = (viewport.w - col_gap - 12.0) * 0.5;
    let row_h = 26.0;
    let rows = left.len().max(right.len());

    let mut cy = viewport.y - scroll_y;
    for i in 0..rows {
        if cy + row_h >= viewport.y && cy <= viewport.bottom() {
            let row_bg = if i % 2 == 0 { pal.bg_card } else { pal.bg_panel };
            // Left cell
            if let Some((k, v)) = left.get(i) {
                let lr = RectF::new(viewport.x, cy, col_w, row_h - 2.0);
                cmds.push(UiDrawCmd::FillRect {
                    rect: lr,
                    color: row_bg,
                    radius: 4.0,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(lr.x + 8.0, lr.y, 94.0, lr.h),
                    text: (*k).into(),
                    font_size: 11.5,
                    color: pal.text_muted,
                    bold: false,
                    align: TextAlign::Left,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(lr.x + 104.0, lr.y, (lr.w - 112.0).max(40.0), lr.h),
                    text: v.clone(),
                    font_size: 11.5,
                    color: if i <= 10 { pal.badge_amber } else { pal.text_primary },
                    bold: false,
                    align: TextAlign::Right,
                });
            }
            // Right cell
            if let Some((k, v)) = right.get(i) {
                let rr = RectF::new(viewport.x + col_w + col_gap, cy, col_w, row_h - 2.0);
                cmds.push(UiDrawCmd::FillRect {
                    rect: rr,
                    color: row_bg,
                    radius: 4.0,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(rr.x + 8.0, rr.y, 98.0, rr.h),
                    text: (*k).into(),
                    font_size: 11.5,
                    color: pal.text_muted,
                    bold: false,
                    align: TextAlign::Left,
                });
                cmds.push(UiDrawCmd::Text {
                    rect: RectF::new(rr.x + 108.0, rr.y, (rr.w - 116.0).max(40.0), rr.h),
                    text: v.clone(),
                    font_size: 11.5,
                    color: if i == 13 || i == 14 { pal.badge_blue } else { pal.text_primary },
                    bold: false,
                    align: TextAlign::Right,
                });
            }
        }
        cy += row_h;
    }

    // ComicInfo.xml Metadata Card (when embedded inside `.cbz` / `.cbr`!)
    if let Some(ci) = meta.and_then(|m| m.comic_info.as_ref()) {
        cy += space::SECTION;
        let zh = lang.is_zh();
        let mut lines: Vec<String> = Vec::new();
        let mut add_l = |k_zh: &str, k_en: &str, v: String| {
            if !v.is_empty() {
                lines.push(format!("{}: {v}", if zh { k_zh } else { k_en }));
            }
        };
        add_l("标题", "Title", ci.title.clone());
        add_l("系列", "Series", ci.formatted_series());
        add_l("作者/编剧", "Writer", ci.writer.join(", "));
        add_l("画师/线稿", "Penciller", ci.penciller.join(", "));
        add_l("描线", "Inker", ci.inker.join(", "));
        add_l("上色", "Colorist", ci.colorist.join(", "));
        add_l("嵌字", "Letterer", ci.letterer.join(", "));
        add_l("封面", "Cover", ci.cover_artist.join(", "));
        add_l("翻译", "Translator", ci.translator.join(", "));
        add_l("出版社", "Publisher", ci.publisher.clone());
        add_l("发行日期", "Date", ci.release_date());
        add_l("类型", "Genre", ci.genre.join(", "));
        add_l("标签", "Tags", ci.tags.join(" · "));
        add_l("分级", "Age Rating", ci.age_rating.clone());
        add_l("语言", "Language", ci.language_iso.clone());
        if !ci.manga.is_empty() {
            let m_txt = if ci.is_rtl_manga() {
                if zh { "日漫 (右→左)" } else { "Manga (Right-to-Left)" }.to_string()
            } else {
                ci.manga.clone()
            };
            add_l("阅读方向", "Reading", m_txt);
        }
        add_l("角色", "Characters", ci.characters.join(", "));
        add_l("剧情线", "Story Arc", ci.story_arc.join(", "));
        add_l("ISBN/GTIN", "ISBN/GTIN", ci.gtin.clone());
        add_l("评分", "Rating", ci.community_rating.clone());
        add_l("链接", "Web", ci.web.clone());
        add_l("简介", "Summary", ci.summary.clone());
        add_l("备注", "Notes", ci.notes.clone());

        let body = lines.join("\n");
        let est_lines = lines
            .iter()
            .map(|l| ((l.chars().count() as f32 / 56.0).ceil() as usize).max(1))
            .sum::<usize>()
            .max(2);
        let card_h = (44.0 + est_lines as f32 * 16.5).clamp(96.0, 420.0);
        let ci_card = RectF::new(viewport.x, cy, viewport.w - 12.0, card_h);
        if ci_card.bottom() >= viewport.y && ci_card.y <= viewport.bottom() {
            cmds.push(UiDrawCmd::FillRect {
                rect: ci_card,
                color: pal.bg_card,
                radius: 6.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: ci_card,
                color: pal.border_strong,
                radius: 6.0,
                stroke_width: 1.0,
            });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(
                    ci_card.x + space::CARD_PAD,
                    ci_card.y + space::CARD_PAD,
                    ci_card.w - space::CARD_PAD * 2.0,
                    18.0,
                ),
                text: if zh {
                    "漫画元数据 · ComicInfo.xml (Komga)"
                } else {
                    "Comic Metadata · ComicInfo.xml (Komga)"
                }
                .into(),
                font_size: 12.0,
                color: pal.badge_blue,
                bold: true,
                align: TextAlign::Left,
            });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(
                    ci_card.x + space::CARD_PAD,
                    ci_card.y + space::CARD_PAD + 20.0,
                    ci_card.w - space::CARD_PAD * 2.0,
                    (ci_card.h - space::CARD_PAD * 2.0 - 22.0).max(20.0),
                ),
                text: body,
                font_size: 11.2,
                color: pal.text_primary,
                bold: false,
                align: TextAlign::Left,
            });
        }
        cy += ci_card.h;
    }

    // AI Generation Metadata Card (when embedded in PNG/JPEG/WebP!)
    if let Some(ai) = meta.and_then(|m| m.ai_meta.as_ref()) {
        cy += space::SECTION;
        let ai_card = RectF::new(viewport.x, cy, viewport.w - 12.0, 128.0);
        if ai_card.bottom() >= viewport.y && ai_card.y <= viewport.bottom() {
            cmds.push(UiDrawCmd::FillRect {
                rect: ai_card,
                color: pal.bg_card,
                radius: 6.0,
            });
            cmds.push(UiDrawCmd::StrokeRect {
                rect: ai_card,
                color: pal.border_strong,
                radius: 6.0,
                stroke_width: 1.0,
            });
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(ai_card.x + space::CARD_PAD, ai_card.y + space::CARD_PAD, ai_card.w - space::CARD_PAD * 2.0, 18.0),
                text: format!(
                    "{} · {}",
                    lang.t("k_ai_meta"),
                    if ai.generator.is_empty() { "AI" } else { &ai.generator }
                ),
                font_size: 12.0,
                color: pal.badge_green,
                bold: true,
                align: TextAlign::Left,
            });
            let mut body = String::new();
            if !ai.positive_prompt.is_empty() {
                body.push_str("Prompt: ");
                body.push_str(&ai.positive_prompt);
            }
            if !ai.negative_prompt.is_empty() {
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str("Negative: ");
                body.push_str(&ai.negative_prompt);
            }
            if !ai.params_line.is_empty() {
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(&ai.params_line);
            }
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(ai_card.x + space::CARD_PAD, ai_card.y + space::CARD_PAD + 18.0 + space::TIGHT, ai_card.w - space::CARD_PAD * 2.0, ai_card.h - space::CARD_PAD * 2.0 - 22.0),
                text: body,
                font_size: 11.0,
                color: pal.text_secondary,
                bold: false,
                align: TextAlign::Left,
            });
        }
        cy += ai_card.h;
    }

    cmds.push(UiDrawCmd::PopClip);
    let total_h = (cy + scroll_y) - viewport.y;
    let max_scroll = (total_h - viewport.h).max(0.0);
    if max_scroll > 1.0 {
        let track = RectF::new(viewport.right() - 6.0, viewport.y, 6.0, viewport.h.max(20.0));
        cmds.push(UiDrawCmd::FillRect {
            rect: track,
            color: ColorF::from_u8(255, 255, 255, 22),
            radius: 3.0,
        });
        let ratio = (viewport.h / total_h.max(1.0)).clamp(0.08, 1.0);
        let thumb_h = (track.h * ratio).clamp(26.0, track.h);
        let thumb_y = track.y + (scroll_y / max_scroll).clamp(0.0, 1.0) * (track.h - thumb_h);
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(track.x, thumb_y, track.w, thumb_h),
            color: ColorF::from_u8(168, 178, 196, 170),
            radius: 3.0,
        });
    }

    // Footer separator + Action buttons (exact `space::OUTER` = 16px edges, `space::ITEM` = 8px peer gap)
    let footer_y = my + mh - footer_h;
    cmds.push(UiDrawCmd::Line {
        x0: mx + space::OUTER,
        y0: footer_y,
        x1: mx + mw - space::OUTER,
        y1: footer_y,
        color: pal.border_subtle,
        stroke_width: 1.0,
    });
    let btn_y = footer_y + (footer_h - 28.0) * 0.5;
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(mx + space::OUTER, btn_y, 260.0, 28.0),
        text: lang.t("dlg_info_hint").into(),
        font_size: 11.0,
        color: pal.text_muted,
        bold: false,
        align: TextAlign::Left,
    });

    let close_btn = RectF::new(mx + mw - space::OUTER - 80.0, btn_y, 80.0, 28.0);
    let save_btn = RectF::new(close_btn.x - space::ITEM - 90.0, btn_y, 90.0, 28.0);
    let copy_btn = RectF::new(save_btn.x - space::ITEM - 90.0, btn_y, 90.0, 28.0);

    for (r, lbl, primary, act) in [
        (copy_btn, lang.t("btn_copy"), false, DialogAction::CopyImageInfo),
        (save_btn, lang.t("btn_save_txt"), false, DialogAction::SaveImageInfo),
        (close_btn, lang.t("btn_close"), true, DialogAction::Close),
    ] {
        cmds.push(UiDrawCmd::FillRect {
            rect: r,
            color: if primary { pal.accent } else { pal.bg_capsule },
            radius: 6.0,
        });
        cmds.push(UiDrawCmd::StrokeRect {
            rect: r,
            color: if primary { pal.accent } else { pal.border_strong },
            radius: 6.0,
            stroke_width: 1.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: r,
            text: lbl.into(),
            font_size: 12.0,
            color: if primary { ColorF::rgba(1.0, 1.0, 1.0, 1.0) } else { pal.text_primary },
            bold: primary,
            align: TextAlign::Center,
        });
        hits.push((r, act));
    }

    max_scroll
}

/// Render the F1 Keyboard Shortcuts Guide Modal matching V2.0.0.
pub fn emit_shortcuts_modal(
    win_w: f32,
    win_h: f32,
    detached: bool,
    pal: ViewerPalette,
    lang: AppLang,
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<(RectF, DialogAction)>,
) {
    if !detached {
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(0.0, 0.0, win_w, win_h),
            color: pal.bg_modal_backdrop,
            radius: 0.0,
        });
    }

    let hdr_h = 44.0;
    let footer_h = 52.0;
    let row_step = 28.0;
    let (mx, my, mw, mh, rad) = if detached {
        (0.0, 0.0, win_w, win_h, 0.0)
    } else {
        let mw = 588.0_f32.min(win_w - 48.0);
        let mh = (hdr_h + space::SECTION * 2.0 + 14.0 * row_step - 2.0 + footer_h).min(win_h - 32.0);
        ((win_w - mw) * 0.5, (win_h - mh) * 0.5, mw, mh, 10.0)
    };
    let modal = RectF::new(mx, my, mw, mh);

    cmds.push(UiDrawCmd::FillRect {
        rect: modal,
        color: pal.bg_panel,
        radius: rad,
    });
    cmds.push(UiDrawCmd::StrokeRect {
        rect: modal,
        color: pal.border_strong,
        radius: rad,
        stroke_width: 1.2,
    });

    let x_btn = RectF::new(mx + mw - space::OUTER - 26.0, my + (hdr_h - 26.0) * 0.5, 26.0, 26.0);
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(mx + space::OUTER, my + (hdr_h - 26.0) * 0.5, (x_btn.x - mx - space::OUTER - space::SECTION).max(160.0), 26.0),
        text: lang.t("dlg_sc_title").into(),
        font_size: 15.0,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Left,
    });

    cmds.push(UiDrawCmd::FillRect { rect: x_btn, color: pal.bg_capsule, radius: 13.0 });
    cmds.push(UiDrawCmd::Text {
        rect: x_btn,
        text: "×".into(),
        font_size: 16.0,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Center,
    });
    hits.push((x_btn, DialogAction::Close));

    cmds.push(UiDrawCmd::Line {
        x0: mx + space::OUTER,
        y0: my + hdr_h,
        x1: mx + mw - space::OUTER,
        y1: my + hdr_h,
        color: pal.border_subtle,
        stroke_width: 1.0,
    });

    let rows: [(&str, &str); 14] = [
        ("← / → / Home / End", lang.t("sc_01")),
        (lang.t("sc_k_wheel"), lang.t("sc_02")),
        (lang.t("sc_k_drag"), lang.t("sc_03")),
        (lang.t("sc_k_dbl"), lang.t("sc_04")),
        ("Ctrl/⌘+0 / Ctrl/⌘+1", lang.t("sc_05")),
        (lang.t("sc_k_num"), lang.t("sc_06")),
        ("R / Shift+R / H / V", lang.t("sc_07")),
        ("I / B / P", lang.t("sc_08")),
        ("Space / M", lang.t("sc_09")),
        ("PageUp / PageDown", lang.t("sc_10")),
        ("Del / ⌫ / Ctrl/⌘+Z", lang.t("sc_11")),
        ("Ctrl/⌘+O / Ctrl/⌘+W", lang.t("sc_12")),
        ("Ctrl+Alt+Q / ⌘+⌥+Q", lang.t("sc_13")),
        (lang.t("sc_k_zoompill"), lang.t("sc_14")),
    ];

    let mut cy = my + hdr_h + space::SECTION;
    let body_w = mw - space::OUTER * 2.0;
    for (idx, (k, desc)) in rows.iter().enumerate() {
        let rr = RectF::new(mx + space::OUTER, cy, body_w, 26.0);
        if idx % 2 == 0 {
            cmds.push(UiDrawCmd::FillRect { rect: rr, color: pal.bg_card, radius: 4.0 });
        }
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(rr.x + space::CARD_PAD, rr.y, 198.0, rr.h),
            text: (*k).into(),
            font_size: 11.5,
            color: pal.badge_blue,
            bold: true,
            align: TextAlign::Left,
        });
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(rr.x + space::CARD_PAD + 198.0 + space::SECTION, rr.y, (rr.w - space::CARD_PAD * 2.0 - 198.0 - space::SECTION).max(120.0), rr.h),
            text: (*desc).into(),
            font_size: 11.5,
            color: pal.text_primary,
            bold: false,
            align: TextAlign::Left,
        });
        // Crisp visible row separator line between every shortcut entry
        if idx + 1 < rows.len() {
            cmds.push(UiDrawCmd::Line {
                x0: rr.x + space::TIGHT,
                y0: rr.bottom() + 1.0,
                x1: rr.right() - space::TIGHT,
                y1: rr.bottom() + 1.0,
                color: ColorF::from_u8(130, 140, 156, 92),
                stroke_width: 1.0,
            });
        }
        cy += row_step;
    }

    let footer_y = my + mh - footer_h;
    cmds.push(UiDrawCmd::Line {
        x0: mx + space::OUTER,
        y0: footer_y,
        x1: mx + mw - space::OUTER,
        y1: footer_y,
        color: pal.border_subtle,
        stroke_width: 1.0,
    });
    let close_btn = RectF::new(mx + mw - space::OUTER - 80.0, footer_y + (footer_h - 28.0) * 0.5, 80.0, 28.0);
    cmds.push(UiDrawCmd::FillRect { rect: close_btn, color: pal.accent, radius: 6.0 });
    cmds.push(UiDrawCmd::Text {
        rect: close_btn,
        text: lang.t("btn_got_it").into(),
        font_size: 12.0,
        color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
        bold: true,
        align: TextAlign::Center,
    });
    hits.push((close_btn, DialogAction::Close));
}

/// Interactive System File Association Guide modal: explains ON/OFF restore & zero-footprint portable
/// behavior, plus lists ALL four association categories with complete extension lists & descriptions!
pub fn emit_assoc_guide_modal(
    win_w: f32,
    win_h: f32,
    detached: bool,
    pal: ViewerPalette,
    lang: AppLang,
    cmds: &mut Vec<UiDrawCmd>,
    hits: &mut Vec<(RectF, DialogAction)>,
) {
    let zh = lang.is_zh();
    if !detached {
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(0.0, 0.0, win_w, win_h),
            color: pal.bg_modal_backdrop,
            radius: 0.0,
        });
    }

    let hdr_h = 44.0;
    let footer_h = 52.0;
    let (mx, my, mw, mh, rad) = if detached {
        (0.0, 0.0, win_w, win_h, 0.0)
    } else {
        let mw = 680.0_f32.min(win_w - 40.0);
        let mh = 560.0_f32.min(win_h - 36.0);
        ((win_w - mw) * 0.5, (win_h - mh) * 0.5, mw, mh, 10.0)
    };
    let modal = RectF::new(mx, my, mw, mh);

    cmds.push(UiDrawCmd::FillRect { rect: modal, color: pal.bg_panel, radius: rad });
    cmds.push(UiDrawCmd::StrokeRect { rect: modal, color: pal.border_strong, radius: rad, stroke_width: 1.2 });

    let x_btn = RectF::new(mx + mw - space::OUTER - 26.0, my + (hdr_h - 26.0) * 0.5, 26.0, 26.0);
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(mx + space::OUTER, my + (hdr_h - 26.0) * 0.5, (x_btn.x - mx - space::OUTER - space::SECTION).max(180.0), 26.0),
        text: (if zh { "系统默认格式关联说明" } else { "System File Association Guide" }).into(),
        font_size: 15.0,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Left,
    });
    cmds.push(UiDrawCmd::FillRect { rect: x_btn, color: pal.bg_capsule, radius: 13.0 });
    cmds.push(UiDrawCmd::Text {
        rect: x_btn,
        text: "×".into(),
        font_size: 16.0,
        color: pal.text_primary,
        bold: true,
        align: TextAlign::Center,
    });
    hits.push((x_btn, DialogAction::Close));

    cmds.push(UiDrawCmd::Line {
        x0: mx + space::OUTER,
        y0: my + hdr_h,
        x1: mx + mw - space::OUTER,
        y1: my + hdr_h,
        color: pal.border_subtle,
        stroke_width: 1.0,
    });

    let cw = mw - space::OUTER * 2.0;
    let cx = mx + space::OUTER;
    let mut cy = my + hdr_h + 12.0;

    // Top Mechanism Summary Card
    let info_h = 84.0;
    let info_card = RectF::new(cx, cy, cw, info_h);
    cmds.push(UiDrawCmd::FillRect { rect: info_card, color: pal.bg_card, radius: 8.0 });
    cmds.push(UiDrawCmd::StrokeRect { rect: info_card, color: pal.accent, radius: 8.0, stroke_width: 0.9 });
    let tips: [&str; 4] = if zh {
        [
            "• 开启（开）：将对应大类或全部格式设为玖九查看器默认打开，并自动备份系统原有默认程序。",
            "• 关闭（关）：立即移除玖九查看器接管记录，无损还原您系统先前默认的看图/视频/文档软件。",
            "• 绿色便携版：支持完整关联与还原，零磁盘缓存（Win 仅写注册表可逆备份，macOS 随包清除）。",
            "• Win 10/11 提示：若开启受保护格式时系统弹出「默认应用」，点一次「设为默认值」即永久免选。",
        ]
    } else {
        [
            "• ON (Takeover): Registers selected categories (or all) with Jojiu Viewer and backs up original handlers.",
            "• OFF (Restore): Cleanly removes Jojiu Viewer registration and restores your previous OS default apps.",
            "• Portable Zero-Footprint: Works identically without creating disk cache files (reversible registry/bundle backup).",
            "• Win 10/11 Tip: If OS Default Apps opens for protected formats, click 'Set default' once to skip prompts.",
        ]
    };
    for (i, line) in tips.iter().enumerate() {
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(cx + 12.0, cy + 7.0 + i as f32 * 17.5, cw - 24.0, 17.0),
            text: (*line).into(),
            font_size: 10.6,
            color: if i < 2 { pal.text_primary } else { pal.text_secondary },
            bold: false,
            align: TextAlign::Left,
        });
    }
    cy += info_h + 12.0;

    // 4 Category Cards dynamically built from `AssocCategory::exts()`
    let hi_blue = if pal.bg_panel.r < 0.5 {
        ColorF::from_u8(122, 190, 255, 255)
    } else {
        pal.accent
    };
    let cat_defs: [(&str, &str, AssocCategory, ColorF); 4] = [
        (
            if zh { "1. 常规图片" } else { "1. Standard Images" },
            if zh { "日常位图、动图、HDR 高动态范围与专业设计图层" } else { "Bitmaps, animations, HDR & layered design formats" },
            AssocCategory::Images,
            hi_blue,
        ),
        (
            if zh { "2. 相机 RAW" } else { "2. Camera RAW" },
            if zh { "单反 / 微单 / 中画幅 12–16 bit 无损传感器原图" } else { "Lossless 12–16 bit DSLR / mirrorless / medium-format RAW" },
            AssocCategory::Raw,
            ColorF::from_u8(245, 166, 35, 255),
        ),
        (
            if zh { "3. 视频媒体" } else { "3. Video Media" },
            if zh { "硬件加速播放、帧同步直方图/波形图与伪色曝光监看" } else { "Hardware playback, live FPS scopes & False Color monitoring" },
            AssocCategory::Video,
            ColorF::from_u8(52, 199, 89, 255),
        ),
        (
            if zh { "4. 文档 / 矢量 / 3D" } else { "4. Docs / Vector / 3D" },
            if zh { "无损矢量图纸、CAD 工程图、漫画归档与 GPU 交互式 3D 模型" } else { "Lossless vectors, CAD drawings, comics & GPU 3D models" },
            AssocCategory::Docs3d,
            ColorF::from_u8(168, 118, 255, 255),
        ),
    ];

    let avail_h = (my + mh - footer_h - 10.0 - cy).max(200.0);
    let card_gap = 8.0;
    let card_h = ((avail_h - card_gap * 3.0) / 4.0).clamp(64.0, 96.0);

    for (title, desc, cat, badge_col) in cat_defs {
        let exts = cat.exts();
        let card = RectF::new(cx, cy, cw, card_h);
        cmds.push(UiDrawCmd::FillRect { rect: card, color: pal.bg_card, radius: 7.0 });
        cmds.push(UiDrawCmd::StrokeRect { rect: card, color: pal.border_subtle, radius: 7.0, stroke_width: 0.9 });

        // Left accent bar
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(cx, cy + 6.0, 3.0, card_h - 12.0),
            color: badge_col,
            radius: 1.5,
        });

        // Header row: Category title + description + count badge
        let cnt_txt = if zh { format!("{} 种格式", exts.len()) } else { format!("{} formats", exts.len()) };
        let badge_w = 66.0;
        cmds.push(UiDrawCmd::FillRect {
            rect: RectF::new(cx + cw - badge_w - 10.0, cy + 7.0, badge_w, 18.0),
            color: pal.bg_capsule,
            radius: 9.0,
        });
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(cx + cw - badge_w - 10.0, cy + 7.0, badge_w, 18.0),
            text: cnt_txt,
            font_size: 10.0,
            color: badge_col,
            bold: true,
            align: TextAlign::Center,
        });

        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(cx + 12.0, cy + 6.0, 145.0, 20.0),
            text: title.into(),
            font_size: 11.8,
            color: pal.text_primary,
            bold: true,
            align: TextAlign::Left,
        });
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(cx + 158.0, cy + 6.5, (cw - 158.0 - badge_w - 20.0).max(120.0), 19.0),
            text: desc.into(),
            font_size: 10.4,
            color: pal.text_muted,
            bold: false,
            align: TextAlign::Left,
        });

        // Split extensions cleanly across 2 balanced lines so zero extensions are ever truncated!
        let mid = (exts.len() + 1) / 2;
        let line1 = exts[..mid].join("  ");
        let line2 = exts[mid..].join("  ");
        cmds.push(UiDrawCmd::Text {
            rect: RectF::new(cx + 12.0, cy + 29.0, cw - 24.0, 17.0),
            text: line1,
            font_size: 10.5,
            color: pal.text_secondary,
            bold: false,
            align: TextAlign::Left,
        });
        if !line2.is_empty() {
            cmds.push(UiDrawCmd::Text {
                rect: RectF::new(cx + 12.0, cy + 47.0, cw - 24.0, 17.0),
                text: line2,
                font_size: 10.5,
                color: pal.text_secondary,
                bold: false,
                align: TextAlign::Left,
            });
        }

        cy += card_h + card_gap;
    }

    let footer_y = my + mh - footer_h;
    cmds.push(UiDrawCmd::Line {
        x0: mx + space::OUTER,
        y0: footer_y,
        x1: mx + mw - space::OUTER,
        y1: footer_y,
        color: pal.border_subtle,
        stroke_width: 1.0,
    });
    let total_exts: usize = [
        AssocCategory::Images,
        AssocCategory::Raw,
        AssocCategory::Video,
        AssocCategory::Docs3d,
    ]
    .iter()
    .map(|c| c.exts().len())
    .sum();
    cmds.push(UiDrawCmd::Text {
        rect: RectF::new(mx + space::OUTER, footer_y + (footer_h - 22.0) * 0.5, cw - 110.0, 22.0),
        text: if zh {
            format!("总计支持 {total_exts} 种系统默认关联扩展名 · 随时可一键还原")
        } else {
            format!("Total {total_exts} supported OS extensions · Reversible anytime")
        },
        font_size: 10.8,
        color: pal.text_muted,
        bold: false,
        align: TextAlign::Left,
    });
    let close_btn = RectF::new(mx + mw - space::OUTER - 86.0, footer_y + (footer_h - 28.0) * 0.5, 86.0, 28.0);
    cmds.push(UiDrawCmd::FillRect { rect: close_btn, color: pal.accent, radius: 6.0 });
    cmds.push(UiDrawCmd::Text {
        rect: close_btn,
        text: lang.t("btn_got_it").into(),
        font_size: 12.0,
        color: ColorF::rgba(1.0, 1.0, 1.0, 1.0),
        bold: true,
        align: TextAlign::Center,
    });
    hits.push((close_btn, DialogAction::Close));
}

// =========================================================================
// Persistent User Preferences & Star Ratings (`%APPDATA%\JojiuViewer`)
// Portable builds (Windows standalone `.exe` without `unins000.exe`, or macOS `.app`
// outside `/Applications`) run 100% zero-footprint with ZERO config/cache files on disk!
// =========================================================================

pub fn is_portable_mode() -> bool {
    #[cfg(target_os = "windows")]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                // Installed via Setup.exe always places `unins000.exe` beside the main binary
                return !dir.join("unins000.exe").is_file();
            }
        }
        return true;
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(exe) = std::env::current_exe() {
            let s = exe.to_string_lossy();
            if s.starts_with("/Applications/") {
                return false;
            }
            if let Some(home) = std::env::var_os("HOME") {
                let user_apps = PathBuf::from(home).join("Applications");
                if exe.starts_with(&user_apps) {
                    return false;
                }
            }
        }
        return true;
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        false
    }
}

fn config_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("JojiuViewer");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config").join("JojiuViewer");
    }
    std::env::temp_dir().join("JojiuViewer")
}

fn ensure_config_dir() -> PathBuf {
    let p = config_dir();
    let _ = std::fs::create_dir_all(&p);
    p
}

#[cfg(target_os = "windows")]
mod win_reg_prefs {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const HKEY_CURRENT_USER: *mut c_void = 0x8000_0001usize as *mut c_void;
    const KEY_READ: u32 = 0x0002_0019;
    const KEY_WRITE: u32 = 0x0002_0006;
    const REG_SZ: u32 = 1;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            hkey: *mut c_void,
            subkey: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam: u32,
            sec: *const c_void,
            result: *mut *mut c_void,
            disp: *mut u32,
        ) -> i32;
        fn RegOpenKeyExW(
            hkey: *mut c_void,
            subkey: *const u16,
            options: u32,
            sam: u32,
            result: *mut *mut c_void,
        ) -> i32;
        fn RegSetValueExW(
            hkey: *mut c_void,
            name: *const u16,
            reserved: u32,
            typ: u32,
            data: *const u8,
            cb: u32,
        ) -> i32;
        fn RegQueryValueExW(
            hkey: *mut c_void,
            name: *const u16,
            reserved: *mut u32,
            typ: *mut u32,
            data: *mut u8,
            cb: *mut u32,
        ) -> i32;
        fn RegDeleteTreeW(hkey: *mut c_void, subkey: *const u16) -> i32;
        fn RegCloseKey(hkey: *mut c_void) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn read_sz(subkey: &str, name: &str) -> Option<String> {
        unsafe {
            let sk_w = to_wide(subkey);
            let mut hk: *mut c_void = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, sk_w.as_ptr(), 0, KEY_READ, &mut hk) != 0 {
                return None;
            }
            let name_w = to_wide(name);
            let mut typ = 0u32;
            let mut cb = 0u32;
            let r1 = RegQueryValueExW(
                hk,
                name_w.as_ptr(),
                std::ptr::null_mut(),
                &mut typ,
                std::ptr::null_mut(),
                &mut cb,
            );
            if r1 != 0 || cb < 2 || cb > 2 * 1024 * 1024 {
                RegCloseKey(hk);
                return None;
            }
            let mut buf = vec![0u16; (cb as usize + 1) / 2];
            let r2 = RegQueryValueExW(
                hk,
                name_w.as_ptr(),
                std::ptr::null_mut(),
                &mut typ,
                buf.as_mut_ptr() as *mut u8,
                &mut cb,
            );
            RegCloseKey(hk);
            if r2 != 0 {
                return None;
            }
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..end]))
        }
    }

    pub fn write_sz(subkey: &str, name: &str, val: &str) -> bool {
        unsafe {
            let sk_w = to_wide(subkey);
            let mut hk: *mut c_void = std::ptr::null_mut();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sk_w.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_WRITE,
                std::ptr::null(),
                &mut hk,
                std::ptr::null_mut(),
            ) != 0
            {
                return false;
            }
            let name_w = to_wide(name);
            let val_w = to_wide(val);
            let ok = RegSetValueExW(
                hk,
                name_w.as_ptr(),
                0,
                REG_SZ,
                val_w.as_ptr() as *const u8,
                (val_w.len() * 2) as u32,
            ) == 0;
            RegCloseKey(hk);
            ok
        }
    }

    pub fn delete_tree(subkey: &str) {
        unsafe {
            let sk_w = to_wide(subkey);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, sk_w.as_ptr());
        }
    }
}

#[cfg(target_os = "macos")]
fn mac_prefs_file(file_name: &str) -> PathBuf {
    if is_portable_mode() {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let res_dir = dir.join("../Resources");
                let _ = std::fs::create_dir_all(&res_dir);
                return res_dir.join(file_name);
            }
        }
    }
    ensure_config_dir().join(file_name)
}

#[derive(Debug, Clone)]
pub struct ViewerPrefs {
    pub lang: AppLang,
    pub appearance: UiAppearance,
    pub canvas_bg: CanvasBgPreset,
    pub high_contrast: bool,
    pub ui_scale: f32,
    pub show_inspector: bool,
    pub inspector_width_pref: f32,
    pub color_mgmt_collapsed: bool,
    pub insp_show_scope: bool,
    pub insp_show_fc: bool,
    pub insp_show_cm: bool,
    pub insp_show_params: bool,
    pub insp_show_footer: bool,
    pub show_filmstrip: bool,
    pub show_status_bar: bool,
    pub toolbar_collapsed: bool,
    pub nav_collapsed: bool,
    pub filmstrip_height: f32,
    pub dblclick_rel_zoom: f32,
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
    pub raw_sensor_mode: bool,
    pub scope_channel: u8,
    pub scope_waveform: bool,
    pub clip_shadow: bool,
    pub clip_highlight: bool,
    pub false_color: u8,
    pub doc_view_mode: u8,
    pub pano_coverage: u8,
    pub video_volume: f32,
    pub video_muted: bool,
    pub model3d_show_heatbed: bool,
    pub model3d_wireframe: bool,
    pub thumb_3d_auto_rotate: bool,
    pub global_fade_enabled: bool,
    pub slideshow_interval_sec: f32,
    pub win_x: Option<i32>,
    pub win_y: Option<i32>,
    pub win_w: i32,
    pub win_h: i32,
    pub win_maximized: bool,
}

impl Default for ViewerPrefs {
    fn default() -> Self {
        Self {
            lang: AppLang::ZhCn,
            appearance: UiAppearance::Dark,
            canvas_bg: CanvasBgPreset::MediumGray,
            high_contrast: false,
            ui_scale: 1.0,
            // First-run / fresh-install pure canvas default: collapse all 4 panels so users expand on demand;
            // once the user toggles any panel, their layout is persisted automatically for all future launches.
            show_inspector: false,
            inspector_width_pref: 310.0,
            color_mgmt_collapsed: false,
            insp_show_scope: true,
            insp_show_fc: true,
            insp_show_cm: true,
            insp_show_params: true,
            insp_show_footer: true,
            show_filmstrip: false,
            show_status_bar: false,
            toolbar_collapsed: true,
            nav_collapsed: false,
            filmstrip_height: 110.0,
            dblclick_rel_zoom: 2.0,
            image_assoc_enabled: false,
            assoc_images: false,
            assoc_raw: false,
            assoc_video: false,
            assoc_docs_3d: false,
            show_top_ram: true,
            show_top_slideshow: true,
            single_key_shortcuts: true,
            dropped_only: false,
            include_subfolders: false,
            raw_sensor_mode: false,
            scope_channel: 0,
            scope_waveform: false,
            clip_shadow: false,
            clip_highlight: false,
            false_color: 0,
            doc_view_mode: 0,
            pano_coverage: 2,
            video_volume: 1.0,
            video_muted: false,
            model3d_show_heatbed: false,
            model3d_wireframe: false,
            thumb_3d_auto_rotate: true,
            global_fade_enabled: true,
            slideshow_interval_sec: 3.0,
            win_x: None,
            win_y: None,
            win_w: 1400,
            win_h: 860,
            win_maximized: false,
        }
    }
}

pub fn parse_prefs_text(text: &str) -> ViewerPrefs {
    let mut p = ViewerPrefs::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "lang" => {
                if let Some(found) = AppLang::ALL.iter().find(|l| l.code_badge() == v.trim()) {
                    p.lang = *found;
                }
            }
            "appearance" => p.appearance = UiAppearance::from_str(v),
            "canvas_bg" => p.canvas_bg = CanvasBgPreset::from_str(v),
            "high_contrast" => p.high_contrast = v.trim() == "1",
            "ui_scale" => {
                if let Ok(s) = v.trim().parse::<f32>() {
                    p.ui_scale = s.clamp(1.0, 2.0);
                }
            }
            "show_inspector" => p.show_inspector = v.trim() != "0",
            "inspector_width" => {
                if let Ok(w) = v.trim().parse::<f32>() {
                    p.inspector_width_pref = w.clamp(256.0, 420.0);
                }
            }
            "color_mgmt_collapsed" => p.color_mgmt_collapsed = v.trim() == "1",
            "insp_show_scope" => p.insp_show_scope = v.trim() != "0",
            "insp_show_fc" => p.insp_show_fc = v.trim() != "0",
            "insp_show_cm" => p.insp_show_cm = v.trim() != "0",
            "insp_show_params" => p.insp_show_params = v.trim() != "0",
            "insp_show_footer" => p.insp_show_footer = v.trim() != "0",
            "show_filmstrip" => p.show_filmstrip = v.trim() != "0",
            "show_status_bar" => p.show_status_bar = v.trim() != "0",
            "toolbar_collapsed" => p.toolbar_collapsed = v.trim() == "1",
            "nav_collapsed" => p.nav_collapsed = v.trim() == "1",
            "filmstrip_height" => {
                if let Ok(h) = v.trim().parse::<f32>() {
                    p.filmstrip_height = h.clamp(58.0, 260.0);
                }
            }
            "dblclick_rel_zoom" => {
                if let Ok(z) = v.trim().parse::<f32>() {
                    p.dblclick_rel_zoom = z.clamp(1.25, 100.0);
                }
            }
            "image_assoc_enabled" => {
                let on = v.trim() == "1";
                p.image_assoc_enabled = on;
                if on && !p.assoc_images && !p.assoc_raw {
                    p.assoc_images = true;
                    p.assoc_raw = true;
                }
            }
            "assoc_images" => p.assoc_images = v.trim() == "1",
            "assoc_raw" => p.assoc_raw = v.trim() == "1",
            "assoc_video" => p.assoc_video = v.trim() == "1",
            "assoc_docs_3d" => p.assoc_docs_3d = v.trim() == "1",
            "show_top_ram" => p.show_top_ram = v.trim() != "0",
            "show_top_slideshow" => p.show_top_slideshow = v.trim() != "0",
            "single_key_shortcuts" => p.single_key_shortcuts = v.trim() != "0",
            "dropped_only" => p.dropped_only = v.trim() == "1",
            "include_subfolders" => p.include_subfolders = v.trim() == "1",
            "raw_sensor_mode" => p.raw_sensor_mode = v.trim() == "1",
            "scope_channel" => {
                if let Ok(c) = v.trim().parse::<u8>() {
                    p.scope_channel = c.min(4);
                }
            }
            "scope_waveform" => p.scope_waveform = v.trim() == "1",
            "clip_shadow" => p.clip_shadow = v.trim() == "1",
            "clip_highlight" => p.clip_highlight = v.trim() == "1",
            "false_color" => {
                if let Ok(c) = v.trim().parse::<u8>() {
                    p.false_color = c.min(5);
                }
            }
            "doc_view_mode" => {
                if let Ok(c) = v.trim().parse::<u8>() {
                    p.doc_view_mode = c.min(1);
                }
            }
            "pano_coverage" => {
                if let Ok(c) = v.trim().parse::<u8>() {
                    p.pano_coverage = c.min(3);
                }
            }
            "video_volume" => {
                if let Ok(vol) = v.trim().parse::<f32>() {
                    p.video_volume = vol.clamp(0.0, 1.0);
                }
            }
            "video_muted" => p.video_muted = v.trim() == "1",
            "model3d_show_heatbed" => p.model3d_show_heatbed = v.trim() == "1",
            "model3d_wireframe" => p.model3d_wireframe = v.trim() == "1",
            "thumb_3d_auto_rotate" => p.thumb_3d_auto_rotate = v.trim() != "0",
            "global_fade_enabled" => p.global_fade_enabled = v.trim() != "0",
            "slideshow_interval_sec" => {
                if let Ok(sec) = v.trim().parse::<f32>() {
                    p.slideshow_interval_sec = sec.clamp(0.0, 10.0);
                }
            }
            "win_x" => p.win_x = v.trim().parse::<i32>().ok(),
            "win_y" => p.win_y = v.trim().parse::<i32>().ok(),
            "win_w" => {
                if let Ok(w) = v.trim().parse::<i32>() {
                    p.win_w = w.clamp(720, 7680);
                }
            }
            "win_h" => {
                if let Ok(h) = v.trim().parse::<i32>() {
                    p.win_h = h.clamp(480, 4320);
                }
            }
            "win_maximized" => p.win_maximized = v.trim() == "1",
            _ => {}
        }
    }
    p
}

pub fn serialize_prefs_text(p: &ViewerPrefs) -> String {
    let wx = p.win_x.map(|v| format!("win_x={v}\n")).unwrap_or_default();
    let wy = p.win_y.map(|v| format!("win_y={v}\n")).unwrap_or_default();
    format!(
        "lang={}\nappearance={}\ncanvas_bg={}\nhigh_contrast={}\nui_scale={:.2}\nshow_inspector={}\ninspector_width={:.1}\ncolor_mgmt_collapsed={}\ninsp_show_scope={}\ninsp_show_fc={}\ninsp_show_cm={}\ninsp_show_params={}\ninsp_show_footer={}\nshow_filmstrip={}\nshow_status_bar={}\ntoolbar_collapsed={}\nnav_collapsed={}\nfilmstrip_height={:.1}\ndblclick_rel_zoom={:.2}\nimage_assoc_enabled={}\nassoc_images={}\nassoc_raw={}\nassoc_video={}\nassoc_docs_3d={}\nshow_top_ram={}\nshow_top_slideshow={}\nsingle_key_shortcuts={}\ndropped_only={}\ninclude_subfolders={}\nraw_sensor_mode={}\nscope_channel={}\nscope_waveform={}\nclip_shadow={}\nclip_highlight={}\nfalse_color={}\ndoc_view_mode={}\npano_coverage={}\nvideo_volume={:.2}\nvideo_muted={}\nmodel3d_show_heatbed={}\nmodel3d_wireframe={}\nthumb_3d_auto_rotate={}\nglobal_fade_enabled={}\nslideshow_interval_sec={:.2}\n{}{}win_w={}\nwin_h={}\nwin_maximized={}\n",
        p.lang.code_badge(),
        p.appearance.as_str(),
        p.canvas_bg.as_str(),
        if p.high_contrast { 1 } else { 0 },
        p.ui_scale,
        if p.show_inspector { 1 } else { 0 },
        p.inspector_width_pref.clamp(256.0, 420.0),
        if p.color_mgmt_collapsed { 1 } else { 0 },
        if p.insp_show_scope { 1 } else { 0 },
        if p.insp_show_fc { 1 } else { 0 },
        if p.insp_show_cm { 1 } else { 0 },
        if p.insp_show_params { 1 } else { 0 },
        if p.insp_show_footer { 1 } else { 0 },
        if p.show_filmstrip { 1 } else { 0 },
        if p.show_status_bar { 1 } else { 0 },
        if p.toolbar_collapsed { 1 } else { 0 },
        if p.nav_collapsed { 1 } else { 0 },
        p.filmstrip_height.clamp(58.0, 260.0),
        p.dblclick_rel_zoom.clamp(1.25, 100.0),
        if p.image_assoc_enabled { 1 } else { 0 },
        if p.assoc_images { 1 } else { 0 },
        if p.assoc_raw { 1 } else { 0 },
        if p.assoc_video { 1 } else { 0 },
        if p.assoc_docs_3d { 1 } else { 0 },
        if p.show_top_ram { 1 } else { 0 },
        if p.show_top_slideshow { 1 } else { 0 },
        if p.single_key_shortcuts { 1 } else { 0 },
        if p.dropped_only { 1 } else { 0 },
        if p.include_subfolders { 1 } else { 0 },
        if p.raw_sensor_mode { 1 } else { 0 },
        p.scope_channel.min(4),
        if p.scope_waveform { 1 } else { 0 },
        if p.clip_shadow { 1 } else { 0 },
        if p.clip_highlight { 1 } else { 0 },
        p.false_color.min(5),
        p.doc_view_mode.min(1),
        p.pano_coverage.min(3),
        p.video_volume.clamp(0.0, 1.0),
        if p.video_muted { 1 } else { 0 },
        if p.model3d_show_heatbed { 1 } else { 0 },
        if p.model3d_wireframe { 1 } else { 0 },
        if p.thumb_3d_auto_rotate { 1 } else { 0 },
        if p.global_fade_enabled { 1 } else { 0 },
        p.slideshow_interval_sec.clamp(0.0, 10.0),
        wx,
        wy,
        p.win_w,
        p.win_h,
        if p.win_maximized { 1 } else { 0 },
    )
}

/// Load persistent user preferences (ZERO cache files on disk!):
/// - Windows (portable & installed): reads from `HKCU\Software\JojiuViewer\Prefs` -> `"Settings"`
///   (with one-time fallback migration from legacy `%APPDATA%\JojiuViewer\prefs.txt`).
/// - macOS: reads from `.app/Contents/Resources/prefs.ini` (portable) or `~/.config/JojiuViewer/prefs.txt` (installed).
pub fn load_prefs() -> ViewerPrefs {
    #[cfg(target_os = "windows")]
    {
        if let Some(text) = win_reg_prefs::read_sz("Software\\JojiuViewer\\Prefs", "Settings") {
            return parse_prefs_text(&text);
        }
        if !is_portable_mode() {
            if let Ok(text) = std::fs::read_to_string(config_dir().join("prefs.txt")) {
                return parse_prefs_text(&text);
            }
        }
        return ViewerPrefs::default();
    }
    #[cfg(target_os = "macos")]
    {
        let path = mac_prefs_file("prefs.ini");
        if let Ok(text) = std::fs::read_to_string(&path) {
            return parse_prefs_text(&text);
        }
        if !is_portable_mode() {
            if let Ok(text) = std::fs::read_to_string(config_dir().join("prefs.txt")) {
                return parse_prefs_text(&text);
            }
        }
        return ViewerPrefs::default();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        ViewerPrefs::default()
    }
}

/// Save persistent user preferences immediately without generating any disk cache files:
/// - Windows (portable & installed): writes to `HKCU\Software\JojiuViewer\Prefs` -> `"Settings"`.
/// - macOS: writes to `.app/Contents/Resources/prefs.ini` (portable) or `~/.config/JojiuViewer/prefs.txt` (installed).
pub fn save_prefs(p: &ViewerPrefs) {
    let content = serialize_prefs_text(p);
    #[cfg(target_os = "windows")]
    {
        let _ = win_reg_prefs::write_sz("Software\\JojiuViewer\\Prefs", "Settings", &content);
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let path = mac_prefs_file("prefs.ini");
        let _ = std::fs::write(path, content);
        return;
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = content;
    }
}

/// Reversible per-user Windows & macOS image/RAW/vector format association master switch.
/// - ON (`enable = true`): backs up the user's original per-extension default handlers, registers
///   the complete official OS default-app capabilities chain (`ProgID` + `Applications` +
///   `Capabilities\FileAssociations` + `RegisteredApplications` + `SHChangeNotify` on Windows;
///   `LaunchServices` on macOS), and opens Windows Settings straight to Jojiu Viewer's 1-click
///   "Set default" page when Windows `UserChoice` locks standard formats like `.jpg`/`.png`.
/// - OFF (`enable = false`): cleanly removes Jojiu Viewer's registration and restores every
///   extension back to the backed-up original default handler (or system fallback).
/// Returns `Ok((associated_count, opened_os_settings))`.
/// Independent OS default file association categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssocCategory {
    Images,
    Raw,
    Video,
    Docs3d,
}

impl AssocCategory {
    pub fn exts(self) -> &'static [&'static str] {
        match self {
            AssocCategory::Images => &[
                ".jpg", ".jpeg", ".jfif", ".png", ".apng", ".webp", ".bmp", ".gif", ".tif", ".tiff",
                ".ico", ".psd", ".psb", ".heic", ".heif", ".avif", ".jxl", ".exr", ".hdr",
            ],
            AssocCategory::Raw => &[
                ".dng", ".arw", ".cr2", ".cr3", ".crw", ".nef", ".nrw", ".raf", ".orf", ".rw2",
                ".iiq", ".pef", ".srw", ".3fr", ".fff", ".mrw", ".mos",
            ],
            AssocCategory::Video => &[
                ".mp4", ".mov", ".mkv", ".webm", ".avi", ".wmv", ".flv", ".ts", ".m2ts", ".m4v",
                ".hevc",
            ],
            AssocCategory::Docs3d => &[
                ".pdf", ".svg", ".svgz", ".ai", ".cdr", ".eps", ".dwg", ".dxf", ".3mf", ".stl",
                ".obj", ".glb", ".fbx", ".ply", ".blend", ".cbz", ".cbr", ".pptx", ".md",
            ],
        }
    }
}

pub fn set_category_file_associations(cat: AssocCategory, enable: bool) -> Result<(usize, bool), String> {
    set_exts_file_associations(cat.exts(), enable)
}

pub fn set_image_file_associations(enable: bool) -> Result<(usize, bool), String> {
    let mut all: Vec<&'static str> = Vec::new();
    for cat in [AssocCategory::Images, AssocCategory::Raw, AssocCategory::Video, AssocCategory::Docs3d] {
        all.extend_from_slice(cat.exts());
    }
    set_exts_file_associations(&all, enable)
}

#[allow(non_snake_case)]
fn set_exts_file_associations(EXTS: &[&str], enable: bool) -> Result<(usize, bool), String> {
    let portable = is_portable_mode();
    let backup_path = if portable {
        #[cfg(target_os = "macos")]
        {
            // Keep macOS portable backup inside the `.app` itself so deleting the `.app` leaves 0 bytes
            std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(|d| d.join("../Resources/assoc_backup.tsv")))
                .unwrap_or_else(|| config_dir().join("assoc_backup.tsv"))
        }
        #[cfg(not(target_os = "macos"))]
        {
            config_dir().join("assoc_backup.tsv")
        }
    } else {
        ensure_config_dir().join("assoc_backup.tsv")
    };

    #[cfg(target_os = "windows")]
    {
        use std::ffi::c_void;
        use std::os::windows::ffi::OsStrExt;

        const HKEY_CURRENT_USER: *mut c_void = 0x8000_0001usize as *mut c_void;
        const KEY_READ: u32 = 0x0002_0019;
        const KEY_WRITE: u32 = 0x0002_0006;
        const REG_NONE: u32 = 0;
        const REG_SZ: u32 = 1;
        const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
        const SHCNF_IDLIST: u32 = 0;
        const SW_SHOWNORMAL: i32 = 1;

        #[link(name = "advapi32")]
        extern "system" {
            fn RegCreateKeyExW(
                hkey: *mut c_void,
                subkey: *const u16,
                reserved: u32,
                class: *const u16,
                options: u32,
                sam: u32,
                sec: *const c_void,
                result: *mut *mut c_void,
                disp: *mut u32,
            ) -> i32;
            fn RegOpenKeyExW(
                hkey: *mut c_void,
                subkey: *const u16,
                options: u32,
                sam: u32,
                result: *mut *mut c_void,
            ) -> i32;
            fn RegSetValueExW(
                hkey: *mut c_void,
                name: *const u16,
                reserved: u32,
                typ: u32,
                data: *const u8,
                cb: u32,
            ) -> i32;
            fn RegQueryValueExW(
                hkey: *mut c_void,
                name: *const u16,
                reserved: *mut u32,
                typ: *mut u32,
                data: *mut u8,
                cb: *mut u32,
            ) -> i32;
            fn RegDeleteValueW(hkey: *mut c_void, name: *const u16) -> i32;
            fn RegDeleteTreeW(hkey: *mut c_void, subkey: *const u16) -> i32;
            fn RegCloseKey(hkey: *mut c_void) -> i32;
        }
        #[link(name = "shell32")]
        extern "system" {
            fn SHChangeNotify(
                event_id: i32,
                flags: u32,
                item1: *const c_void,
                item2: *const c_void,
            );
            fn ShellExecuteW(
                hwnd: *mut c_void,
                verb: *const u16,
                file: *const u16,
                params: *const u16,
                dir: *const u16,
                show: i32,
            ) -> isize;
        }

        fn to_wide(s: &str) -> Vec<u16> {
            std::ffi::OsStr::new(s)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        }

        unsafe fn reg_set_sz(subkey: &str, name: Option<&str>, val: &str) -> bool {
            let sk_w = to_wide(subkey);
            let mut hk: *mut c_void = std::ptr::null_mut();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sk_w.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_WRITE,
                std::ptr::null(),
                &mut hk,
                std::ptr::null_mut(),
            ) != 0
            {
                return false;
            }
            let name_w = name.map(to_wide);
            let name_ptr = name_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
            let val_w = to_wide(val);
            let ok = RegSetValueExW(
                hk,
                name_ptr,
                0,
                REG_SZ,
                val_w.as_ptr() as *const u8,
                (val_w.len() * 2) as u32,
            ) == 0;
            RegCloseKey(hk);
            ok
        }

        unsafe fn reg_set_none(subkey: &str, name: &str) -> bool {
            let sk_w = to_wide(subkey);
            let mut hk: *mut c_void = std::ptr::null_mut();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sk_w.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_WRITE,
                std::ptr::null(),
                &mut hk,
                std::ptr::null_mut(),
            ) != 0
            {
                return false;
            }
            let name_w = to_wide(name);
            let ok = RegSetValueExW(hk, name_w.as_ptr(), 0, REG_NONE, std::ptr::null(), 0) == 0;
            RegCloseKey(hk);
            ok
        }

        unsafe fn reg_query_sz(subkey: &str, name: Option<&str>) -> Option<String> {
            let sk_w = to_wide(subkey);
            let mut hk: *mut c_void = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, sk_w.as_ptr(), 0, KEY_READ, &mut hk) != 0 {
                return None;
            }
            let name_w = name.map(to_wide);
            let name_ptr = name_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
            let mut typ = 0u32;
            let mut cb = 0u32;
            let r1 = RegQueryValueExW(
                hk,
                name_ptr,
                std::ptr::null_mut(),
                &mut typ,
                std::ptr::null_mut(),
                &mut cb,
            );
            if r1 != 0 || cb < 2 || (typ != REG_SZ && typ != 2) {
                RegCloseKey(hk);
                return None;
            }
            let mut buf = vec![0u16; (cb as usize + 1) / 2];
            let r2 = RegQueryValueExW(
                hk,
                name_ptr,
                std::ptr::null_mut(),
                &mut typ,
                buf.as_mut_ptr() as *mut u8,
                &mut cb,
            );
            RegCloseKey(hk);
            if r2 != 0 {
                return None;
            }
            while buf.last() == Some(&0) {
                buf.pop();
            }
            Some(String::from_utf16_lossy(&buf))
        }

        unsafe fn reg_delete_val(subkey: &str, name: Option<&str>) -> bool {
            let sk_w = to_wide(subkey);
            let mut hk: *mut c_void = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, sk_w.as_ptr(), 0, KEY_WRITE, &mut hk) != 0 {
                return false;
            }
            let name_w = name.map(to_wide);
            let name_ptr = name_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
            let ok = RegDeleteValueW(hk, name_ptr) == 0;
            RegCloseKey(hk);
            ok
        }

        unsafe fn reg_delete_tree(subkey: &str) {
            let sk_w = to_wide(subkey);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, sk_w.as_ptr());
        }

        unsafe fn open_ms_settings(uri: &str) -> bool {
            let verb = to_wide("open");
            let target = to_wide(uri);
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            ) > 32
        }

        let exe = std::env::current_exe().map_err(|e| format!("{e}"))?;
        let exe_str = exe.display().to_string();
        let exe_name = exe
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Jojiu-Viewer-V2.0.0.exe");
        let prog_id = "JojiuViewer.Image";
        let reg_app_name = "Jojiu Viewer";
        let cap_key = r"Software\JojiuViewer\Capabilities";
        let app_key = format!(r"Software\Classes\Applications\{exe_name}");

        if enable {
            // 1. Snapshot user's existing HKCU defaults once before modifying anything so OFF restores 100%!
            //    In Portable Mode, store the snapshot in HKCU\Software\JojiuViewer\AssocBackup (0 disk files!).
            let has_backup = if portable {
                unsafe { reg_query_sz(r"Software\JojiuViewer", Some("AssocBackup")).is_some() }
            } else {
                backup_path.exists()
            };
            if !has_backup {
                let mut bak = String::new();
                unsafe {
                    for ext in EXTS {
                        if let Some(prev) = reg_query_sz(&format!(r"Software\Classes\{ext}"), None) {
                            if !prev.is_empty() && prev != prog_id {
                                bak.push_str(ext);
                                bak.push('\t');
                                bak.push_str(&prev);
                                bak.push('\n');
                            }
                        }
                    }
                    if portable {
                        reg_set_sz(r"Software\JojiuViewer", Some("AssocBackup"), &bak);
                    } else {
                        let _ = std::fs::write(&backup_path, bak);
                    }
                }
            }

            let open_cmd = format!("\"{exe_str}\" \"%1\"");
            let icon_val = format!("\"{exe_str}\",0");
            let mut count = 0usize;
            let mut has_locked_other = false;

            unsafe {
                // 2. ProgID registration
                reg_set_sz(&format!(r"Software\Classes\{prog_id}"), None, "Jojiu Viewer Image");
                reg_set_sz(
                    &format!(r"Software\Classes\{prog_id}"),
                    Some("FriendlyTypeName"),
                    "Jojiu Viewer Image",
                );
                reg_set_sz(&format!(r"Software\Classes\{prog_id}\DefaultIcon"), None, &icon_val);
                reg_set_sz(
                    &format!(r"Software\Classes\{prog_id}\shell\open\command"),
                    None,
                    &open_cmd,
                );

                // 3. Applications\<exe> registration (clean name & icon in Open With)
                reg_set_sz(&app_key, Some("FriendlyAppName"), "Jojiu Viewer - 玖九查看器");
                reg_set_sz(&format!(r"{app_key}\DefaultIcon"), None, &icon_val);
                reg_set_sz(&format!(r"{app_key}\shell\open\command"), None, &open_cmd);

                // 4. Official Microsoft RegisteredApplications + Capabilities\FileAssociations
                reg_set_sz(cap_key, Some("ApplicationName"), reg_app_name);
                reg_set_sz(
                    cap_key,
                    Some("ApplicationDescription"),
                    "Jojiu Viewer - 玖九查看器",
                );
                reg_set_sz(
                    r"Software\RegisteredApplications",
                    Some(reg_app_name),
                    cap_key,
                );

                for ext in EXTS {
                    let ext_key = format!(r"Software\Classes\{ext}");
                    // Set default ProgID for unlocked formats (RAW, PSB, JXL, CDR, EPS, CBZ, etc.)
                    // so double-clicking opens directly in Jojiu Viewer with ZERO picker popup!
                    let ok1 = reg_set_sz(&ext_key, None, prog_id);
                    let ok2 = reg_set_none(&format!(r"{ext_key}\OpenWithProgids"), prog_id);
                    let _ = reg_set_sz(&format!(r"{app_key}\SupportedTypes"), Some(ext), "");
                    let _ = reg_set_sz(&format!(r"{cap_key}\FileAssociations"), Some(ext), prog_id);
                    if ok1 || ok2 {
                        count += 1;
                    }
                    // Check if Windows UserChoice locks common formats to another app (e.g. Photos)
                    if matches!(*ext, ".jpg" | ".jpeg" | ".png" | ".gif" | ".webp" | ".bmp") {
                        let uc = format!(
                            r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoice"
                        );
                        if let Some(uc_pid) = reg_query_sz(&uc, Some("ProgId")) {
                            if uc_pid != prog_id {
                                has_locked_other = true;
                            }
                        }
                    }
                }

                // 5. Notify Windows Explorer immediately so icons & associations take effect!
                SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());

                // 6. If Windows UserChoice locks JPG/PNG/GIF, jump straight to Windows 11's official
                //    1-click "Set default" page for Jojiu Viewer (falls back cleanly on Win10)!
                let opened_settings = if has_locked_other {
                    open_ms_settings("ms-settings:defaultapps?registeredAppUser=Jojiu%20Viewer")
                        || open_ms_settings("ms-settings:defaultapps")
                } else {
                    false
                };
                Ok((count, opened_settings))
            }
        } else {
            // Restore original HKCU defaults from backup (registry in portable mode, or file in installed mode)
            let mut backup_map: HashMap<String, String> = HashMap::new();
            let reg_bak = unsafe { reg_query_sz(r"Software\JojiuViewer", Some("AssocBackup")) };
            let bak_text = reg_bak.or_else(|| std::fs::read_to_string(&backup_path).ok());
            if let Some(text) = bak_text {
                for line in text.lines() {
                    if let Some((ext, prev)) = line.split_once('\t') {
                        if !ext.is_empty() && !prev.is_empty() && prev != prog_id {
                            backup_map.insert(ext.to_string(), prev.to_string());
                        }
                    }
                }
            }

            let mut count = 0usize;
            let mut userchoice_still_jojiu = false;
            unsafe {
                for ext in EXTS {
                    let ext_key = format!(r"Software\Classes\{ext}");
                    let del_ow = reg_delete_val(&format!(r"{ext_key}\OpenWithProgids"), Some(prog_id));
                    let cur_def = reg_query_sz(&ext_key, None);
                    let mut restored = false;
                    if cur_def.as_deref() == Some(prog_id) {
                        if let Some(orig) = backup_map.get(*ext) {
                            restored = reg_set_sz(&ext_key, None, orig);
                        } else {
                            restored = reg_delete_val(&ext_key, None);
                        }
                    }
                    if del_ow || restored {
                        count += 1;
                    }
                    let uc = format!(
                        r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoice"
                    );
                    if reg_query_sz(&uc, Some("ProgId")).as_deref() == Some(prog_id) {
                        userchoice_still_jojiu = true;
                    }
                }

                reg_delete_tree(&format!(r"Software\Classes\{prog_id}"));
                reg_delete_tree(&app_key);
                reg_delete_tree(cap_key);
                reg_delete_tree(r"Software\JojiuViewer");
                let _ = reg_delete_val(r"Software\RegisteredApplications", Some(reg_app_name));
                let _ = std::fs::remove_file(&backup_path);

                SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());

                // If the user had previously set Jojiu Viewer via Windows Settings UserChoice,
                // open Default Apps so they can restore Windows Photos in 1 click (zero dead ProgID)!
                let opened_settings = if userchoice_still_jojiu {
                    open_ms_settings("ms-settings:defaultapps")
                } else {
                    false
                };
                Ok((count, opened_settings))
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{c_char, c_void, CStr};
        #[link(name = "CoreFoundation", kind = "framework")]
        extern "C" {
            fn CFStringCreateWithBytes(
                alloc: *const c_void,
                bytes: *const u8,
                num_bytes: isize,
                encoding: u32,
                is_external_representation: u8,
            ) -> *const c_void;
            fn CFStringGetCString(
                the_string: *const c_void,
                buffer: *mut c_char,
                buffer_size: isize,
                encoding: u32,
            ) -> u8;
            fn CFRelease(cf: *const c_void);
        }
        #[link(name = "CoreServices", kind = "framework")]
        extern "C" {
            fn LSCopyDefaultRoleHandlerForContentType(
                in_content_type: *const c_void,
                in_role: u32,
            ) -> *const c_void;
            fn LSSetDefaultRoleHandlerForContentType(
                in_content_type: *const c_void,
                in_role: u32,
                in_handler_bundle_id: *const c_void,
            ) -> i32;
        }
        const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
        const K_LS_ROLES_VIEWER: u32 = 0x0000_0002;
        // Map requested extensions per category into their corresponding macOS UTIs so
        // individual category switches (Images / RAW / Video / Docs3d) work accurately on macOS!
        let mut utis: Vec<&'static str> = Vec::new();
        let mut push_uti = |u: &'static str| {
            if !utis.contains(&u) {
                utis.push(u);
            }
        };
        for ext in EXTS {
            match *ext {
                ".jpg" | ".jpeg" | ".jfif" => push_uti("public.jpeg"),
                ".png" => push_uti("public.png"),
                ".tif" | ".tiff" => push_uti("public.tiff"),
                ".gif" => push_uti("com.compuserve.gif"),
                ".webp" => push_uti("org.webmproject.webp"),
                ".bmp" => push_uti("com.microsoft.bmp"),
                ".heic" => push_uti("public.heic"),
                ".heif" => push_uti("public.heif"),
                ".avif" => push_uti("public.avif"),
                ".jxl" => push_uti("public.jpeg-xl"),
                ".psd" | ".psb" => push_uti("com.adobe.photoshop-image"),
                ".exr" => push_uti("com.ilm.openexr-image"),
                ".dng" => {
                    push_uti("public.camera-raw-image");
                    push_uti("com.adobe.raw-image");
                }
                ".nef" | ".nrw" => push_uti("com.nikon.raw-image"),
                ".arw" => push_uti("com.sony.raw-image"),
                ".cr2" => push_uti("com.canon.cr2-raw-image"),
                ".cr3" => push_uti("com.canon.cr3-raw-image"),
                ".raf" => push_uti("com.fuji.raw-image"),
                ".orf" => push_uti("com.olympus.raw-image"),
                ".rw2" => push_uti("com.panasonic.raw-image"),
                ".pef" => push_uti("com.pentax.raw-image"),
                ".srw" => push_uti("com.samsung.raw-image"),
                ".mp4" | ".m4v" => push_uti("public.mpeg-4"),
                ".mov" => push_uti("com.apple.quicktime-movie"),
                ".mkv" => push_uti("org.matroska.mkv"),
                ".webm" => push_uti("org.webmproject.webm"),
                ".avi" => push_uti("public.avi"),
                ".ts" | ".m2ts" => push_uti("public.mpeg-2-transport-stream"),
                ".pdf" | ".ai" => push_uti("com.adobe.pdf"),
                ".svg" | ".svgz" => push_uti("public.svg-image"),
                ".eps" => push_uti("com.adobe.encapsulated-postscript"),
                ".pptx" => push_uti("org.openxmlformats.presentationml.presentation"),
                ".md" => push_uti("net.daringfireball.markdown"),
                _ => {}
            }
        }
        if utis.is_empty() {
            return Ok((0, false));
        }

        let mut count = 0usize;
        unsafe {
            // Load existing per-UTI backup map so toggling individual categories preserves other categories' backups
            let mut backup_map: HashMap<String, String> = HashMap::new();
            if let Ok(text) = std::fs::read_to_string(&backup_path) {
                for line in text.lines() {
                    if let Some((uti, orig)) = line.split_once('\t') {
                        if !uti.is_empty() && !orig.is_empty() && orig != "com.jojiu.viewer" {
                            backup_map.insert(uti.to_string(), orig.to_string());
                        }
                    }
                }
            }
            if enable {
                for uti in &utis {
                    if backup_map.contains_key(*uti) {
                        continue;
                    }
                    let cf_uti = CFStringCreateWithBytes(
                        std::ptr::null(),
                        uti.as_ptr(),
                        uti.len() as isize,
                        K_CF_STRING_ENCODING_UTF8,
                        0,
                    );
                    if !cf_uti.is_null() {
                        let cur = LSCopyDefaultRoleHandlerForContentType(cf_uti, K_LS_ROLES_VIEWER);
                        if !cur.is_null() {
                            let mut cbuf = [0 as c_char; 256];
                            if CFStringGetCString(
                                cur,
                                cbuf.as_mut_ptr(),
                                cbuf.len() as isize,
                                K_CF_STRING_ENCODING_UTF8,
                            ) != 0
                            {
                                if let Ok(orig) = CStr::from_ptr(cbuf.as_ptr()).to_str() {
                                    if !orig.is_empty() && orig != "com.jojiu.viewer" {
                                        backup_map.insert((*uti).to_string(), orig.to_string());
                                    }
                                }
                            }
                            CFRelease(cur);
                        }
                        CFRelease(cf_uti);
                    }
                }
                let mut bak = String::new();
                for (u, o) in &backup_map {
                    bak.push_str(u);
                    bak.push('\t');
                    bak.push_str(o);
                    bak.push('\n');
                }
                let _ = std::fs::write(&backup_path, bak);

                let bundle_id = "com.jojiu.viewer";
                let cf_bundle = CFStringCreateWithBytes(
                    std::ptr::null(),
                    bundle_id.as_ptr(),
                    bundle_id.len() as isize,
                    K_CF_STRING_ENCODING_UTF8,
                    0,
                );
                if cf_bundle.is_null() {
                    return Err("创建 macOS Bundle ID 失败".into());
                }
                for uti in &utis {
                    let cf_uti = CFStringCreateWithBytes(
                        std::ptr::null(),
                        uti.as_ptr(),
                        uti.len() as isize,
                        K_CF_STRING_ENCODING_UTF8,
                        0,
                    );
                    if !cf_uti.is_null() {
                        if LSSetDefaultRoleHandlerForContentType(cf_uti, K_LS_ROLES_VIEWER, cf_bundle) == 0 {
                            count += 1;
                        }
                        CFRelease(cf_uti);
                    }
                }
                CFRelease(cf_bundle);
            } else {
                for uti in &utis {
                    let default_fb = if matches!(
                        *uti,
                        "public.mpeg-4"
                            | "com.apple.quicktime-movie"
                            | "org.matroska.mkv"
                            | "org.webmproject.webm"
                            | "public.avi"
                            | "public.mpeg-2-transport-stream"
                    ) {
                        "com.apple.QuickTimePlayerX"
                    } else {
                        "com.apple.Preview"
                    };
                    let target_bid = backup_map
                        .remove(*uti)
                        .unwrap_or_else(|| default_fb.to_string());
                    let cf_uti = CFStringCreateWithBytes(
                        std::ptr::null(),
                        uti.as_ptr(),
                        uti.len() as isize,
                        K_CF_STRING_ENCODING_UTF8,
                        0,
                    );
                    let cf_bid = CFStringCreateWithBytes(
                        std::ptr::null(),
                        target_bid.as_ptr(),
                        target_bid.len() as isize,
                        K_CF_STRING_ENCODING_UTF8,
                        0,
                    );
                    if !cf_uti.is_null() && !cf_bid.is_null() {
                        if LSSetDefaultRoleHandlerForContentType(cf_uti, K_LS_ROLES_VIEWER, cf_bid) == 0 {
                            count += 1;
                        }
                    }
                    if !cf_bid.is_null() { CFRelease(cf_bid); }
                    if !cf_uti.is_null() { CFRelease(cf_uti); }
                }
                if backup_map.is_empty() {
                    let _ = std::fs::remove_file(&backup_path);
                } else {
                    let mut bak = String::new();
                    for (u, o) in &backup_map {
                        bak.push_str(u);
                        bak.push('\t');
                        bak.push_str(o);
                        bak.push('\n');
                    }
                    let _ = std::fs::write(&backup_path, bak);
                }
            }
        }
        Ok((count, false))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = (enable, backup_path);
        Ok((EXTS.len(), false))
    }
}

pub fn load_ratings() -> HashMap<PathBuf, u8> {
    let mut map = HashMap::new();
    let text_opt: Option<String> = {
        #[cfg(target_os = "windows")]
        {
            win_reg_prefs::read_sz("Software\\JojiuViewer\\Prefs", "Ratings").or_else(|| {
                if !is_portable_mode() {
                    std::fs::read_to_string(config_dir().join("ratings.tsv")).ok()
                } else {
                    None
                }
            })
        }
        #[cfg(target_os = "macos")]
        {
            std::fs::read_to_string(mac_prefs_file("ratings.tsv")).ok()
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            None
        }
    };
    let Some(text) = text_opt else {
        return map;
    };
    for line in text.lines() {
        if let Some((p, r)) = line.split_once('\t') {
            if let Ok(v) = r.trim().parse::<u8>() {
                if (1..=5).contains(&v) {
                    map.insert(PathBuf::from(p), v);
                }
            }
        }
    }
    map
}

pub fn save_ratings(map: &HashMap<PathBuf, u8>) {
    let mut buf = String::new();
    for (p, &r) in map {
        if (1..=5).contains(&r) {
            buf.push_str(&p.to_string_lossy());
            buf.push('\t');
            buf.push_str(&r.to_string());
            buf.push('\n');
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = win_reg_prefs::write_sz("Software\\JojiuViewer\\Prefs", "Ratings", &buf);
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::fs::write(mac_prefs_file("ratings.tsv"), buf);
        return;
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = buf;
    }
}

/// Headless uninstall cleanup invoked by the OS uninstaller (`--uninstall-cleanup`):
/// 1. Restores all backed-up OS default file associations & removes Jojiu Viewer registrations.
/// 2. Deletes all persisted user config, ratings, registry preferences, caches, and saved-state folders.
pub fn run_uninstall_cleanup() {
    // 1. Always restore original OS default file associations first
    let _ = set_image_file_associations(false);

    // 2. Delete user config directory (`%APPDATA%\JojiuViewer` or `~/.config/JojiuViewer`)
    let cfg_dir = config_dir();
    let _ = std::fs::remove_dir_all(&cfg_dir);

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(home);
            for rel in [
                "Library/Caches/com.jojiu.viewer",
                "Library/Application Support/JojiuViewer",
                "Library/Saved Application State/com.jojiu.viewer.savedState",
            ] {
                let _ = std::fs::remove_dir_all(h.join(rel));
            }
            let _ = std::fs::remove_file(h.join("Library/Preferences/com.jojiu.viewer.plist"));
        }
    }

    #[cfg(target_os = "windows")]
    {
        win_reg_prefs::delete_tree("Software\\JojiuViewer");
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let _ = std::fs::remove_dir_all(PathBuf::from(local).join("JojiuViewer"));
        }
    }
}

#[cfg(test)]
mod prefs_tests {
    use super::*;

    #[test]
    fn prefs_roundtrip_preserves_all_menu_and_option_fields() {
        let mut p = ViewerPrefs::default();
        p.lang = AppLang::En;
        p.toolbar_collapsed = true;
        p.nav_collapsed = true;
        p.include_subfolders = true;
        p.raw_sensor_mode = true;
        p.scope_channel = 3;
        p.scope_waveform = true;
        p.clip_shadow = true;
        p.clip_highlight = true;
        p.false_color = 4;
        p.doc_view_mode = 1;
        p.pano_coverage = 1;
        p.video_volume = 0.65;
        p.video_muted = true;
        p.model3d_show_heatbed = true;
        p.model3d_wireframe = true;
        p.global_fade_enabled = false;
        p.slideshow_interval_sec = 5.5;
        let text = serialize_prefs_text(&p);
        let back = parse_prefs_text(&text);
        assert_eq!(back.lang, AppLang::En);
        assert!(back.toolbar_collapsed);
        assert!(back.nav_collapsed);
        assert!(back.include_subfolders);
        assert!(back.raw_sensor_mode);
        assert_eq!(back.scope_channel, 3);
        assert!(back.scope_waveform);
        assert!(back.clip_shadow && back.clip_highlight);
        assert_eq!(back.false_color, 4);
        assert_eq!(back.doc_view_mode, 1);
        assert_eq!(back.pano_coverage, 1);
        assert!((back.video_volume - 0.65).abs() < 0.02);
        assert!(back.video_muted);
        assert!(back.model3d_show_heatbed && back.model3d_wireframe);
        assert!(!back.global_fade_enabled);
        assert!((back.slideshow_interval_sec - 5.5).abs() < 0.02);
    }
}
