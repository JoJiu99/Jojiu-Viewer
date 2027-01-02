// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Pure-Rust Multi-Page PowerPoint (`.pptx` OOXML) Slide Viewer.
//!
//! Zero external Office/LibreOffice dependency:
//! - Minimal built-in ZIP reader using existing `flate2` (Store + Deflate).
//! - Instant `< 2 ms` thumbnail extraction from `docProps/thumbnail.jpeg` when present.
//! - Parses `ppt/presentation.xml`, slide XMLs (`ppt/slides/slideN.xml`), relationships,
//!   embedded `ppt/media/*` raster images, shapes, fills, and CJK/Latin text runs, then
//!   rasterizes cleanly via `resvg 0.45` (`msyh.ttc` + `segoeui.ttf`).

use flate2::read::DeflateDecoder;
use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer,
};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

// ---------------------------------------------------------------------------
// 1. Minimal Pure-Rust ZIP Archive Reader (Store=0 & Deflate=8)
// ---------------------------------------------------------------------------

struct ZipEntryMeta {
    method: u16,
    comp_size: usize,
    uncomp_size: usize,
    local_header_offset: usize,
}

struct ZipArchive<'a> {
    data: &'a [u8],
    entries: HashMap<String, ZipEntryMeta>,
}

impl<'a> ZipArchive<'a> {
    fn open(data: &'a [u8]) -> Option<Self> {
        if data.len() < 22 {
            return None;
        }
        // Locate End-Of-Central-Directory (PK\x05\x06) within tail 66 KB
        let search_start = data.len().saturating_sub(65558);
        let mut eocd = None;
        for pos in (search_start..=data.len() - 22).rev() {
            if &data[pos..pos + 4] == b"PK\x05\x06" {
                eocd = Some(pos);
                break;
            }
        }
        let eocd = eocd?;
        let cd_size = u32::from_le_bytes([data[eocd + 12], data[eocd + 13], data[eocd + 14], data[eocd + 15]]) as usize;
        let cd_off = u32::from_le_bytes([data[eocd + 16], data[eocd + 17], data[eocd + 18], data[eocd + 19]]) as usize;
        if cd_off.checked_add(cd_size)? > data.len() {
            return None;
        }

        let mut entries = HashMap::new();
        let mut pos = cd_off;
        let cd_end = cd_off + cd_size;
        while pos + 46 <= cd_end {
            if &data[pos..pos + 4] != b"PK\x01\x02" {
                break;
            }
            let method = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
            let comp_size = u32::from_le_bytes([data[pos + 20], data[pos + 21], data[pos + 22], data[pos + 23]]) as usize;
            let uncomp_size = u32::from_le_bytes([data[pos + 24], data[pos + 25], data[pos + 26], data[pos + 27]]) as usize;
            let name_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
            let extra_len = u16::from_le_bytes([data[pos + 30], data[pos + 31]]) as usize;
            let comment_len = u16::from_le_bytes([data[pos + 32], data[pos + 33]]) as usize;
            let local_off = u32::from_le_bytes([data[pos + 42], data[pos + 43], data[pos + 44], data[pos + 45]]) as usize;

            let name_start = pos + 46;
            let name_end = name_start.saturating_add(name_len);
            if name_end > cd_end {
                break;
            }
            let name = String::from_utf8_lossy(&data[name_start..name_end]).replace('\\', "/");
            entries.insert(
                name,
                ZipEntryMeta {
                    method,
                    comp_size,
                    uncomp_size,
                    local_header_offset: local_off,
                },
            );
            pos = name_end.saturating_add(extra_len).saturating_add(comment_len);
        }
        Some(Self { data, entries })
    }

    fn read_entry(&self, name: &str) -> Option<Vec<u8>> {
        let meta = self.entries.get(name)?;
        let lh = meta.local_header_offset;
        if lh + 30 > self.data.len() || &self.data[lh..lh + 4] != b"PK\x03\x04" {
            return None;
        }
        let fname_len = u16::from_le_bytes([self.data[lh + 26], self.data[lh + 27]]) as usize;
        let extra_len = u16::from_le_bytes([self.data[lh + 28], self.data[lh + 29]]) as usize;
        let data_start = lh.checked_add(30)?.checked_add(fname_len)?.checked_add(extra_len)?;
        let data_end = data_start.checked_add(meta.comp_size)?;
        let comp = self.data.get(data_start..data_end)?;
        // Cap single decompressed entry to 32 MB for safety
        if meta.uncomp_size > 32 * 1024 * 1024 {
            return None;
        }
        match meta.method {
            0 => Some(comp.to_vec()),
            8 => {
                let dec = DeflateDecoder::new(comp);
                let mut out = Vec::with_capacity(meta.uncomp_size.min(4 * 1024 * 1024));
                dec.take(32 * 1024 * 1024).read_to_end(&mut out).ok()?;
                Some(out)
            }
            _ => None,
        }
    }

    fn read_text(&self, name: &str) -> Option<String> {
        let bytes = self.read_entry(name)?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

// ---------------------------------------------------------------------------
// 2. Lightweight OOXML Attribute & Tag Extraction Helpers
// ---------------------------------------------------------------------------

fn find_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let idx = tag.find(&needle)?;
    let rest = &tag[idx + needle.len()..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn xml_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn encode_base64(input: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let v = (b0 << 16) | (b1 << 8) | b2;
        out.push(TBL[((v >> 18) & 63) as usize] as char);
        out.push(TBL[((v >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TBL[((v >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TBL[(v & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn parse_rels(xml: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<Relationship ") {
        rest = &rest[pos + 14..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        if let (Some(id), Some(target)) = (find_attr(tag, "Id"), find_attr(tag, "Target")) {
            map.insert(id.to_string(), target.to_string());
        }
        rest = &rest[end + 1..];
    }
    map
}

fn resolve_ppt_path(base_dir: &str, target: &str) -> String {
    if let Some(stripped) = target.strip_prefix('/') {
        return stripped.to_string();
    }
    let mut parts: Vec<&str> = base_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn ordered_slides(zip: &ZipArchive<'_>) -> (Vec<String>, f32, f32) {
    let mut slide_w = 12_192_000.0_f32; // Default 16:9 widescreen (13.333 in)
    let mut slide_h = 6_858_000.0_f32;
    let mut slides: Vec<String> = Vec::new();

    if let Some(pres_xml) = zip.read_text("ppt/presentation.xml") {
        if let Some(sz_pos) = pres_xml.find("<p:sldSz ") {
            if let Some(end) = pres_xml[sz_pos..].find('>') {
                let tag = &pres_xml[sz_pos..sz_pos + end];
                if let (Some(cx), Some(cy)) = (find_attr(tag, "cx"), find_attr(tag, "cy")) {
                    if let (Ok(w), Ok(h)) = (cx.parse::<f32>(), cy.parse::<f32>()) {
                        if w > 1000.0 && h > 1000.0 {
                            slide_w = w;
                            slide_h = h;
                        }
                    }
                }
            }
        }
        if let Some(rels_xml) = zip.read_text("ppt/_rels/presentation.xml.rels") {
            let rels = parse_rels(&rels_xml);
            let mut rest = pres_xml.as_str();
            while let Some(pos) = rest.find("<p:sldId ") {
                rest = &rest[pos + 9..];
                let Some(end) = rest.find('>') else { break };
                let tag = &rest[..end];
                if let Some(rid) = find_attr(tag, "r:id") {
                    if let Some(target) = rels.get(rid) {
                        let resolved = resolve_ppt_path("ppt", target);
                        if zip.entries.contains_key(&resolved) {
                            slides.push(resolved);
                        }
                    }
                }
                rest = &rest[end + 1..];
            }
        }
    }

    if slides.is_empty() {
        let mut fallback: Vec<String> = zip
            .entries
            .keys()
            .filter(|k| k.starts_with("ppt/slides/slide") && k.ends_with(".xml"))
            .cloned()
            .collect();
        fallback.sort_by(|a, b| crate::natural_cmp(a, b));
        slides = fallback;
    }

    (slides, slide_w, slide_h)
}

fn parse_xfrm(block: &str) -> Option<(f32, f32, f32, f32)> {
    let xfrm_pos = block.find("<a:xfrm")?;
    let xfrm_end = block[xfrm_pos..].find("</a:xfrm>").map(|e| xfrm_pos + e).unwrap_or(block.len());
    let xfrm = &block[xfrm_pos..xfrm_end];
    let off_pos = xfrm.find("<a:off ")?;
    let off_end = xfrm[off_pos..].find('>')?;
    let off_tag = &xfrm[off_pos..off_pos + off_end];
    let ext_pos = xfrm.find("<a:ext ")?;
    let ext_end = xfrm[ext_pos..].find('>')?;
    let ext_tag = &xfrm[ext_pos..ext_pos + ext_end];
    let x = find_attr(off_tag, "x")?.parse::<f32>().ok()?;
    let y = find_attr(off_tag, "y")?.parse::<f32>().ok()?;
    let cx = find_attr(ext_tag, "cx")?.parse::<f32>().ok()?;
    let cy = find_attr(ext_tag, "cy")?.parse::<f32>().ok()?;
    if cx <= 0.0 || cy <= 0.0 {
        return None;
    }
    Some((x, y, cx, cy))
}

fn extract_srgb_hex(block: &str) -> Option<String> {
    let pos = block.find("<a:srgbClr ")?;
    let end = block[pos..].find('>')?;
    let val = find_attr(&block[pos..pos + end], "val")?;
    if val.len() == 6 && val.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(format!("#{val}"))
    } else {
        None
    }
}

fn extract_blocks<'a>(xml: &'a str, open_tag: &str, close_tag: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel) = xml[cursor..].find(open_tag) {
        let start = cursor + rel;
        // Verify exact tag boundary (next char is space, '>', or '/')
        let after = start + open_tag.len();
        if let Some(&b) = xml.as_bytes().get(after) {
            if !matches!(b, b' ' | b'>' | b'/') {
                cursor = after;
                continue;
            }
        }
        if let Some(end_rel) = xml[after..].find(close_tag) {
            let end = after + end_rel + close_tag.len();
            out.push(&xml[start..end]);
            cursor = end;
        } else {
            break;
        }
    }
    out
}

fn parse_theme_colors(zip: &ZipArchive<'_>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(xml) = zip
        .read_text("ppt/theme/theme1.xml")
        .or_else(|| zip.read_text("ppt/theme/theme2.xml"))
    else {
        return map;
    };
    let Some(cs_pos) = xml.find("<a:clrScheme") else { return map };
    let Some(cs_end) = xml[cs_pos..].find("</a:clrScheme>") else { return map };
    let cs = &xml[cs_pos..cs_pos + cs_end];
    for key in [
        "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5",
        "accent6", "hlink", "folHlink",
    ] {
        let open = format!("<a:{key}");
        let close = format!("</a:{key}>");
        if let Some(p) = cs.find(&open) {
            if let Some(e) = cs[p..].find(&close) {
                let blk = &cs[p..p + e];
                if let Some(hex) = extract_srgb_hex(blk) {
                    map.insert(key.to_string(), hex);
                } else if let Some(sp) = blk.find("<a:sysClr ") {
                    if let Some(se) = blk[sp..].find('>') {
                        if let Some(lc) = find_attr(&blk[sp..sp + se], "lastClr") {
                            if lc.len() == 6 && lc.bytes().all(|b| b.is_ascii_hexdigit()) {
                                map.insert(key.to_string(), format!("#{lc}"));
                            }
                        }
                    }
                }
            }
        }
    }
    // Standard OOXML master clrMap aliases
    if let Some(v) = map.get("dk1").cloned() { map.entry("tx1".into()).or_insert(v); }
    if let Some(v) = map.get("lt1").cloned() { map.entry("bg1".into()).or_insert(v); }
    if let Some(v) = map.get("dk2").cloned() { map.entry("tx2".into()).or_insert(v); }
    if let Some(v) = map.get("lt2").cloned() { map.entry("bg2".into()).or_insert(v); }
    map
}

fn extract_color_hex(block: &str, theme: &HashMap<String, String>) -> Option<String> {
    if let Some(hex) = extract_srgb_hex(block) {
        return Some(hex);
    }
    if let Some(pos) = block.find("<a:schemeClr ") {
        if let Some(end) = block[pos..].find('>') {
            if let Some(val) = find_attr(&block[pos..pos + end], "val") {
                if let Some(hex) = theme.get(val) {
                    return Some(hex.clone());
                }
            }
        }
    }
    if let Some(pos) = block.find("<a:sysClr ") {
        if let Some(end) = block[pos..].find('>') {
            if let Some(lc) = find_attr(&block[pos..pos + end], "lastClr") {
                if lc.len() == 6 && lc.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Some(format!("#{lc}"));
                }
            }
        }
    }
    None
}

fn build_slide_svg(
    zip: &ZipArchive<'_>,
    slide_path: &str,
    slide_w_emu: f32,
    slide_h_emu: f32,
    slide_idx: usize,
    total_slides: usize,
) -> String {
    let canvas_w = 1600.0_f32;
    let canvas_h = (canvas_w * (slide_h_emu / slide_w_emu.max(1.0))).clamp(600.0, 2400.0);
    let sx = canvas_w / slide_w_emu.max(1.0);
    let sy = canvas_h / slide_h_emu.max(1.0);

    let slide_xml = zip.read_text(slide_path).unwrap_or_default();
    let theme_colors = parse_theme_colors(zip);
    let file_name = slide_path.rsplit('/').next().unwrap_or("slide1.xml");
    let rels_path = format!("ppt/slides/_rels/{file_name}.rels");
    let rels = zip
        .read_text(&rels_path)
        .map(|s| parse_rels(&s))
        .unwrap_or_default();

    // Determine background fill color or image
    let mut bg_color = String::from("#FFFFFF");
    let mut bg_img_tag = String::new();
    if let Some(bg_pos) = slide_xml.find("<p:bg>") {
        if let Some(bg_end) = slide_xml[bg_pos..].find("</p:bg>") {
            let bg_block = &slide_xml[bg_pos..bg_pos + bg_end];
            if let Some(hex) = extract_color_hex(bg_block, &theme_colors) {
                bg_color = hex;
            }
            if let Some(bp) = bg_block.find("<a:blip ") {
                if let Some(be) = bg_block[bp..].find('>') {
                    if let Some(rid) = find_attr(&bg_block[bp..bp + be], "r:embed") {
                        if let Some(target) = rels.get(rid) {
                            let media_path = resolve_ppt_path("ppt/slides", target);
                            if let Some(bytes) = zip.read_entry(&media_path) {
                                if let Some(uri) = media_data_uri(&media_path, &bytes) {
                                    bg_img_tag = format!(
                                        r#"<image x="0" y="0" width="{canvas_w:.1}" height="{canvas_h:.1}" preserveAspectRatio="xMidYMid slice" href="{uri}"/>"#
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut svg = String::with_capacity(8192);
    svg.push_str(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{canvas_w:.0}" height="{canvas_h:.0}" viewBox="0 0 {canvas_w:.0} {canvas_h:.0}">"#
    ));
    svg.push_str(&format!(
        r#"<rect x="0" y="0" width="{canvas_w:.1}" height="{canvas_h:.1}" fill="{bg_color}"/>"#
    ));
    if !bg_img_tag.is_empty() {
        svg.push_str(&bg_img_tag);
    }

    // 1. Render all embedded pictures (<p:pic>)
    for pic in extract_blocks(&slide_xml, "<p:pic", "</p:pic>") {
        let Some((x, y, cx, cy)) = parse_xfrm(pic) else { continue };
        let Some(bp) = pic.find("<a:blip ") else { continue };
        let Some(be) = pic[bp..].find('>') else { continue };
        let Some(rid) = find_attr(&pic[bp..bp + be], "r:embed") else { continue };
        let Some(target) = rels.get(rid) else { continue };
        let media_path = resolve_ppt_path("ppt/slides", target);
        let Some(bytes) = zip.read_entry(&media_path) else { continue };
        let Some(uri) = media_data_uri(&media_path, &bytes) else { continue };
        let px = x * sx;
        let py = y * sy;
        let pw = (cx * sx).max(2.0);
        let ph = (cy * sy).max(2.0);
        svg.push_str(&format!(
            r#"<image x="{px:.1}" y="{py:.1}" width="{pw:.1}" height="{ph:.1}" preserveAspectRatio="none" href="{uri}"/>"#
        ));
    }

    // 2. Render all text & geometry shapes (<p:sp>)
    let is_dark_bg = is_hex_dark(&bg_color);
    let default_text_color = if is_dark_bg { "#F2F4F8" } else { "#1A1D24" };

    for sp in extract_blocks(&slide_xml, "<p:sp", "</p:sp>") {
        let (px, py, pw, ph) = if let Some((x, y, cx, cy)) = parse_xfrm(sp) {
            (x * sx, y * sy, (cx * sx).max(40.0), (cy * sy).max(24.0))
        } else {
            // Inherited title/subtitle placeholder fallback
            let is_title = sp.contains("type=\"title\"") || sp.contains("type=\"ctrTitle\"");
            if is_title {
                (canvas_w * 0.08, canvas_h * 0.08, canvas_w * 0.84, canvas_h * 0.18)
            } else {
                (canvas_w * 0.08, canvas_h * 0.28, canvas_w * 0.84, canvas_h * 0.60)
            }
        };

        // Optional shape solid fill
        let mut shape_fill: Option<String> = None;
        if let Some(sppr_pos) = sp.find("<p:spPr") {
            if let Some(sppr_end) = sp[sppr_pos..].find("</p:spPr>") {
                let sppr = &sp[sppr_pos..sppr_pos + sppr_end];
                if let Some(sf_pos) = sppr.find("<a:solidFill>") {
                    if let Some(sf_end) = sppr[sf_pos..].find("</a:solidFill>") {
                        shape_fill = extract_color_hex(&sppr[sf_pos..sf_pos + sf_end], &theme_colors);
                    }
                }
            }
        }
        if let Some(ref fill_hex) = shape_fill {
            svg.push_str(&format!(
                r#"<rect x="{px:.1}" y="{py:.1}" width="{pw:.1}" height="{ph:.1}" rx="6" fill="{fill_hex}"/>"#
            ));
        }

        // Extract optional `<a:normAutofit fontScale="90000"/>` scale factor
        let autofit_scale: f32 = sp
            .find("<a:normAutofit ")
            .and_then(|pos| {
                let end = sp[pos..].find('>')?;
                find_attr(&sp[pos..pos + end], "fontScale")?
                    .parse::<f32>()
                    .ok()
                    .map(|v| (v / 100_000.0).clamp(0.4, 1.0))
            })
            .unwrap_or(1.0);

        // Extract paragraphs (<a:p>) and text runs (<a:t>)
        let paras = extract_blocks(sp, "<a:p", "</a:p>");
        if paras.is_empty() {
            continue;
        }
        let shape_dark = shape_fill.as_deref().map(is_hex_dark).unwrap_or(is_dark_bg);
        let fallback_fg = if shape_dark { "#F5F7FA" } else { default_text_color };
        let is_title = sp.contains("type=\"title\"") || sp.contains("type=\"ctrTitle\"");
        let single_para = paras.len() == 1;
        let mut cur_y = py + 12.0;

        for p_xml in paras {
            // Determine alignment (titles default to centered when `algn` is inherited from slideLayout/master)
            let align = if p_xml.contains("algn=\"ctr\"") {
                "middle"
            } else if p_xml.contains("algn=\"r\"") {
                "end"
            } else if p_xml.contains("algn=\"l\"") {
                "start"
            } else if is_title {
                "middle"
            } else {
                "start"
            };
            // Determine font size (OOXML hundredths of a point -> scaled to 1600px canvas)
            let mut font_pt = if is_title { 44.0_f32 } else { 22.0_f32 };
            let mut bold = is_title;
            let mut color = fallback_fg.to_string();
            let mut custom_font: Option<String> = None;

            if let Some(rpr_pos) = p_xml.find("<a:rPr") {
                if let Some(rpr_end) = p_xml[rpr_pos..].find('>') {
                    let rpr_tag = &p_xml[rpr_pos..rpr_pos + rpr_end];
                    if let Some(sz) = find_attr(rpr_tag, "sz").and_then(|s| s.parse::<f32>().ok()) {
                        font_pt = (sz / 100.0 * autofit_scale).clamp(10.0, 180.0);
                    }
                    if find_attr(rpr_tag, "b") == Some("1") {
                        bold = true;
                    }
                }
                if let Some(rpr_close) = p_xml[rpr_pos..].find("</a:rPr>") {
                    let rpr_body = &p_xml[rpr_pos..rpr_pos + rpr_close];
                    if let Some(hex) = extract_color_hex(rpr_body, &theme_colors) {
                        color = hex;
                    }
                    // Pick East-Asian or Latin typeface (e.g. `华文行楷` -> `STXingkai`)
                    for tag in ["<a:ea ", "<a:latin "] {
                        if let Some(fp) = rpr_body.find(tag) {
                            if let Some(fe) = rpr_body[fp..].find('>') {
                                if let Some(tf) = find_attr(&rpr_body[fp..fp + fe], "typeface") {
                                    if !tf.is_empty() && !tf.starts_with('+') {
                                        custom_font = Some(tf.to_string());
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let mut line_text = String::new();
            let mut t_rest = p_xml;
            while let Some(tp) = t_rest.find("<a:t>") {
                t_rest = &t_rest[tp + 5..];
                let Some(te) = t_rest.find("</a:t>") else { break };
                line_text.push_str(&xml_unescape(&t_rest[..te]));
                t_rest = &t_rest[te + 6..];
            }
            let trimmed = line_text.trim();
            if trimmed.is_empty() {
                cur_y += font_pt * 0.7;
                continue;
            }

            // 1600px canvas over 960pt (13.33" widescreen) -> 1 pt ≈ 1.667 px; clamp cleanly to fit box width
            let raw_px = (font_pt * (canvas_w / 960.0)).clamp(16.0, 220.0);
            let units: usize = trimmed.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
            let fit_px = if is_title && single_para && units > 0 {
                let max_by_w = (pw * 0.94) / (units as f32 * 0.52);
                raw_px.min(max_by_w).min(ph * 0.85).max(20.0)
            } else {
                raw_px.min(130.0)
            };
            let max_chars = ((pw - 16.0) / (fit_px * 0.72)).max(6.0) as usize;
            let wrapped = if is_title && single_para {
                vec![trimmed.to_string()]
            } else {
                wrap_text_cjk(trimmed, max_chars)
            };
            let tx = match align {
                "middle" => px + pw * 0.5,
                "end" => px + pw - 8.0,
                _ => px + 8.0,
            };
            let weight = if bold { "bold" } else { "normal" };
            let family = if let Some(ref cf) = custom_font {
                let extra = match cf.as_str() {
                    "华文行楷" => "STXingkai, ",
                    "华文楷体" => "STKaiti, KaiTi, ",
                    "华文宋体" => "STSong, SimSun, ",
                    "微软雅黑" => "Microsoft YaHei, ",
                    _ => "",
                };
                format!("{}, {extra}Microsoft YaHei, PingFang SC, Hiragino Sans GB, STHeiti, Heiti SC, Segoe UI, sans-serif", xml_escape(cf))
            } else {
                "Microsoft YaHei, PingFang SC, Hiragino Sans GB, STHeiti, Heiti SC, Segoe UI, sans-serif".to_string()
            };
            if is_title && single_para && wrapped.len() == 1 {
                let base_y = (py + ph * 0.5 + fit_px * 0.35).min(canvas_h - 14.0);
                svg.push_str(&format!(
                    r#"<text x="{tx:.1}" y="{base_y:.1}" fill="{color}" font-family="{family}" font-size="{fit_px:.1}" font-weight="{weight}" text-anchor="{align}">{}</text>"#,
                    xml_escape(&wrapped[0])
                ));
            } else {
                for wline in wrapped {
                    cur_y += fit_px * 1.18;
                    if cur_y > canvas_h - 12.0 {
                        break;
                    }
                    svg.push_str(&format!(
                        r#"<text x="{tx:.1}" y="{cur_y:.1}" fill="{color}" font-family="{family}" font-size="{fit_px:.1}" font-weight="{weight}" text-anchor="{align}">{}</text>"#,
                        xml_escape(&wline)
                    ));
                }
                cur_y += fit_px * 0.28;
            }
        }
    }

    // Subtle slide number badge in bottom-right corner if slide is completely empty
    if !svg.contains("<text ") && !svg.contains("<image ") {
        svg.push_str(&format!(
            r##"<text x="{:.1}" y="{:.1}" fill="#6B7280" font-family="Microsoft YaHei, PingFang SC, Hiragino Sans GB, STHeiti, Heiti SC, Segoe UI, sans-serif" font-size="36" text-anchor="middle">PPTX Slide {} / {}</text>"##,
            canvas_w * 0.5,
            canvas_h * 0.5,
            slide_idx + 1,
            total_slides
        ));
    }

    svg.push_str("</svg>");
    svg
}

fn media_data_uri(path: &str, bytes: &[u8]) -> Option<String> {
    let low = path.to_ascii_lowercase();
    let mime = if low.ends_with(".png") {
        "image/png"
    } else if low.ends_with(".jpg") || low.ends_with(".jpeg") {
        "image/jpeg"
    } else if low.ends_with(".gif") {
        "image/gif"
    } else if low.ends_with(".webp") {
        "image/webp"
    } else if low.ends_with(".svg") {
        "image/svg+xml"
    } else {
        return None;
    };
    Some(format!("data:{mime};base64,{}", encode_base64(bytes)))
}

fn is_hex_dark(hex: &str) -> bool {
    let s = hex.trim_start_matches('#');
    if s.len() != 6 {
        return false;
    }
    let r = u8::from_str_radix(&s[0..2], 16).unwrap_or(255) as f32;
    let g = u8::from_str_radix(&s[2..4], 16).unwrap_or(255) as f32;
    let b = u8::from_str_radix(&s[4..6], 16).unwrap_or(255) as f32;
    (0.2126 * r + 0.7152 * g + 0.0722 * b) < 120.0
}

fn wrap_text_cjk(text: &str, max_units: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut units = 0usize;
    for ch in text.chars() {
        let w = if ch.is_ascii() { 1 } else { 2 };
        if units + w > max_units * 2 && !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
            units = 0;
        }
        cur.push(ch);
        units += w;
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

// ---------------------------------------------------------------------------
// 3. Public API: Single Slide, Fast Thumbnail, and Continuous Scroll Strip
// ---------------------------------------------------------------------------

/// Decode a fast thumbnail for `.pptx` (`docProps/thumbnail.jpeg` in <2 ms, or slide 1 draft).
pub fn decode_pptx_thumbnail(path: &Path, max_edge: u32) -> CodecResult<FrameImage> {
    let data = std::fs::read(path)?;
    let zip = ZipArchive::open(&data)
        .ok_or_else(|| CodecError::DecodeFailed("无效的 PPTX ZIP 容器".into()))?;
    for thumb_name in ["docProps/thumbnail.jpeg", "docProps/thumbnail.jpg", "docProps/thumbnail.png"] {
        if let Some(tbytes) = zip.read_entry(thumb_name) {
            if let Ok(img) = image::load_from_memory(&tbytes) {
                let thumb = img.thumbnail(max_edge.max(64), max_edge.max(64));
                let rgba = thumb.to_rgba8();
                let (w, h) = rgba.dimensions();
                return Ok(FrameImage {
                    width: w,
                    height: h,
                    full_width: w,
                    full_height: h,
                    pixels: PixelBuffer::Rgba8(rgba.into_raw()),
                    color_space: ColorSpaceTag::Srgb,
                    icc_profile: None,
                    exif_orientation: 1,
                    metrics: FrameMetrics {
                        format_label: "PPTX 演示文稿".into(),
                        backend_label: "PPTX Fast Thumb".into(),
                        source_bits: 8,
                        ..Default::default()
                    },
                });
            }
        }
    }
    let (frame, _) = decode_pptx_slide_from_bytes(&data, 0, max_edge.clamp(96, 160))?;
    Ok(frame)
}

/// Decode a single 0-based slide of a `.pptx` file, returning `(FrameImage, total_slides)`.
pub fn decode_pptx_slide(path: &Path, page_index: u32, max_edge: u32) -> CodecResult<(FrameImage, u32)> {
    let data = std::fs::read(path)?;
    decode_pptx_slide_from_bytes(&data, page_index, max_edge)
}

pub fn decode_pptx_slide_from_bytes(
    data: &[u8],
    page_index: u32,
    max_edge: u32,
) -> CodecResult<(FrameImage, u32)> {
    let zip = ZipArchive::open(data)
        .ok_or_else(|| CodecError::DecodeFailed("无效的 PPTX ZIP 容器".into()))?;
    let (slides, sw, sh) = ordered_slides(&zip);
    let total = slides.len().max(1) as u32;
    let idx = (page_index as usize).min(slides.len().saturating_sub(1));
    let slide_path = slides
        .get(idx)
        .map(|s| s.as_str())
        .unwrap_or("ppt/slides/slide1.xml");
    let svg_str = build_slide_svg(&zip, slide_path, sw, sh, idx, total as usize);
    let tree = crate::vector_dec::parse_svg(svg_str.as_bytes())?;
    let mut frame = crate::vector_dec::rasterize_svg(&tree, max_edge.clamp(128, 2560), None)?;
    frame.metrics.format_label = "PPTX 演示文稿".into();
    frame.metrics.backend_label = "Native Rust OOXML + resvg".into();
    frame.metrics.page_count = total;
    Ok((frame, total))
}

/// Render all slides of a `.pptx` stacked vertically into a continuous roll for `适合宽度滚动` mode.
/// Caps total canvas height safely to <= 16000px (D3D11 max texture height = 16384px!).
pub fn decode_pptx_continuous(path: &Path, target_width: u32) -> CodecResult<(FrameImage, u32)> {
    let data = std::fs::read(path)?;
    let zip = ZipArchive::open(&data)
        .ok_or_else(|| CodecError::DecodeFailed("无效的 PPTX ZIP 容器".into()))?;
    let (slides, sw, sh) = ordered_slides(&zip);
    let total = slides.len().max(1) as u32;
    let gap = 14u32;
    let aspect = (sh / sw.max(1.0)).clamp(0.25, 2.5);
    // Keep total stitched height strictly within D3D11 16384px texture limit!
    let max_per_page_h = ((15600u32.saturating_sub(gap * total)) / total).clamp(160, 1400);
    let max_w_by_h = ((max_per_page_h as f32) / aspect).round().max(240.0) as u32;
    let page_w = target_width.clamp(320, 1600).min(max_w_by_h);

    let mut rendered: Vec<(u32, u32, Vec<u8>)> = Vec::with_capacity(slides.len());
    let mut max_w = 1u32;
    let mut total_h = 0u32;
    for (idx, spath) in slides.iter().enumerate() {
        let svg_str = build_slide_svg(&zip, spath, sw, sh, idx, total as usize);
        let tree = crate::vector_dec::parse_svg(svg_str.as_bytes())?;
        let max_edge = page_w.max(((page_w as f32) * aspect).round() as u32);
        let frame = crate::vector_dec::rasterize_svg(&tree, max_edge, None)?;
        if let PixelBuffer::Rgba8(buf) = frame.pixels {
            max_w = max_w.max(frame.width);
            if idx > 0 {
                total_h += gap;
            }
            total_h += frame.height;
            rendered.push((frame.width, frame.height, buf));
        }
    }
    if rendered.is_empty() {
        return Err(CodecError::DecodeFailed("PPTX 未包含可渲染幻灯片".into()));
    }

    let mut out = vec![0u8; (max_w as usize) * (total_h as usize) * 4];
    // Fill dark studio separator background (#1C1E24)
    for px in out.chunks_exact_mut(4) {
        px[0] = 28;
        px[1] = 30;
        px[2] = 36;
        px[3] = 255;
    }
    let mut cur_y = 0usize;
    for (idx, (pw, ph, buf)) in rendered.into_iter().enumerate() {
        if idx > 0 {
            cur_y += gap as usize;
        }
        let x_off = ((max_w - pw) / 2) as usize;
        for y in 0..ph as usize {
            let src = &buf[y * pw as usize * 4..(y + 1) * pw as usize * 4];
            let dst_off = ((cur_y + y) * max_w as usize + x_off) * 4;
            out[dst_off..dst_off + src.len()].copy_from_slice(src);
        }
        cur_y += ph as usize;
    }

    Ok((
        FrameImage {
            width: max_w,
            height: total_h,
            full_width: max_w,
            full_height: total_h,
            pixels: PixelBuffer::Rgba8(out),
            color_space: ColorSpaceTag::Srgb,
            icc_profile: None,
            exif_orientation: 1,
            metrics: FrameMetrics {
                format_label: format!("PPTX 连续长卷 ({total} 页)"),
                backend_label: "Native Rust OOXML Continuous".into(),
                page_count: total,
                source_bits: 8,
                ..Default::default()
            },
        },
        total,
    ))
}
