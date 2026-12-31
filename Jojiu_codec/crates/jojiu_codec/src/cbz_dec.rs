// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 JoJiu (玖九查看器 / Jojiu Viewer). All rights reserved.

//! Pure-Rust Streaming Comic Book Archive (`.cbz` & `.cbr`) Decoder + Komga `ComicInfo.xml` Parser.
//!
//! Zero extra crates & ultra-low memory footprint:
//! - **`.cbz` (ZIP / ZIP64)**: parses Central Directory via tail seek (never reads entire archive into RAM).
//! - **`.cbr` (RAR4 / RAR5 / misnamed ZIP)**: auto-detects container by magic bytes; reads Store-mode
//!   RAR4 & RAR5 headers directly in pure Rust via seek, and transparently falls back to host CLI
//!   (`tar`/bsdtar built into Windows 11 & macOS, or installed `7z` / `unrar` / `unar`) via stdout pipe
//!   (zero temp files on disk) for compressed RAR streams.
//! - **`ComicInfo.xml` (Anansi / ComicRack / Komga spec)**: automatically detects `ComicInfo.xml`
//!   (case-insensitive, UTF-8 / UTF-16LE / UTF-16BE, CDATA & XML entities), parsing Series, Volume,
//!   Title, Number/Count, Summary, Notes, Release Date, Publisher/Imprint, Language, AgeRating,
//!   Manga reading direction, GTIN/ISBN, Web, CommunityRating, all Creator roles, Genre, Tags,
//!   Characters, Teams, Locations, StoryArc, and SeriesGroup!
//! - Caches parsed page indices & `ComicInfo` (4-archive LRU) for instant 0 ms page flipping & continuous scroll.

use flate2::read::DeflateDecoder;
use jojiu_core::{
    CodecError, CodecResult, ColorSpaceTag, FrameImage, FrameMetrics, PixelBuffer,
};
use std::cmp::Ordering;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

// ---------------------------------------------------------------------------
// 1. Komga / ComicRack `ComicInfo.xml` Metadata Model & Zero-Dep XML Parser
// ---------------------------------------------------------------------------

/// Structured comic metadata imported from an embedded `ComicInfo.xml` (Komga / ComicRack v2.0).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComicInfo {
    pub title: String,
    pub series: String,
    pub number: String,
    pub count: Option<u32>,
    pub volume: Option<u32>,
    pub summary: String,
    pub notes: String,
    pub year: Option<i32>,
    pub month: Option<u32>,
    pub day: Option<u32>,
    pub writer: Vec<String>,
    pub penciller: Vec<String>,
    pub inker: Vec<String>,
    pub colorist: Vec<String>,
    pub letterer: Vec<String>,
    pub cover_artist: Vec<String>,
    pub editor: Vec<String>,
    pub translator: Vec<String>,
    pub publisher: String,
    pub imprint: String,
    pub genre: Vec<String>,
    pub tags: Vec<String>,
    pub web: String,
    pub page_count: Option<u32>,
    pub language_iso: String,
    pub format: String,
    pub black_and_white: String,
    pub manga: String,
    pub characters: Vec<String>,
    pub teams: Vec<String>,
    pub locations: Vec<String>,
    pub story_arc: Vec<String>,
    pub series_group: Vec<String>,
    pub age_rating: String,
    pub community_rating: String,
    pub gtin: String,
}

impl ComicInfo {
    pub fn is_empty(&self) -> bool {
        self.title.is_empty()
            && self.series.is_empty()
            && self.number.is_empty()
            && self.volume.is_none()
            && self.summary.is_empty()
            && self.notes.is_empty()
            && self.year.is_none()
            && self.writer.is_empty()
            && self.penciller.is_empty()
            && self.inker.is_empty()
            && self.colorist.is_empty()
            && self.letterer.is_empty()
            && self.cover_artist.is_empty()
            && self.editor.is_empty()
            && self.translator.is_empty()
            && self.publisher.is_empty()
            && self.imprint.is_empty()
            && self.genre.is_empty()
            && self.tags.is_empty()
            && self.characters.is_empty()
            && self.teams.is_empty()
            && self.locations.is_empty()
            && self.story_arc.is_empty()
            && self.series_group.is_empty()
            && self.age_rating.is_empty()
            && self.language_iso.is_empty()
            && self.manga.is_empty()
            && self.gtin.is_empty()
            && self.web.is_empty()
    }

    /// Komga-style formatted series line: `<Series> (Vol. <Volume>) #<Number>/<Count>`.
    pub fn formatted_series(&self) -> String {
        let mut out = String::new();
        if !self.series.is_empty() {
            out.push_str(&self.series);
        }
        if let Some(v) = self.volume {
            if v > 0 {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(&format!("(Vol.{v})"));
            }
        }
        if !self.number.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push('#');
            out.push_str(&self.number);
            if let Some(c) = self.count {
                if c > 0 {
                    out.push_str(&format!("/{c}"));
                }
            }
        }
        out
    }

    /// Formatted release date (`YYYY-MM-DD`, `YYYY-MM`, or `YYYY`).
    pub fn release_date(&self) -> String {
        match (self.year, self.month, self.day) {
            (Some(y), Some(m), Some(d)) if (1..=12).contains(&m) && (1..=31).contains(&d) => {
                format!("{y:04}-{m:02}-{d:02}")
            }
            (Some(y), Some(m), _) if (1..=12).contains(&m) => format!("{y:04}-{m:02}"),
            (Some(y), _, _) if y > 0 => format!("{y:04}"),
            _ => String::new(),
        }
    }

    /// Compact primary creators string (Writer / Penciller) for narrow Inspector rows.
    pub fn primary_creators(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for n in &self.writer {
            if !parts.iter().any(|p| p.eq_ignore_ascii_case(n)) {
                parts.push(n.clone());
            }
        }
        for n in &self.penciller {
            if !parts.iter().any(|p| p.eq_ignore_ascii_case(n)) {
                parts.push(n.clone());
            }
        }
        parts.join(", ")
    }

    pub fn is_rtl_manga(&self) -> bool {
        self.manga.eq_ignore_ascii_case("YesAndRightToLeft")
    }
}

fn decode_xml_text_bytes(raw: &[u8]) -> String {
    if raw.len() >= 2 && raw[0] == 0xFF && raw[1] == 0xFE {
        let u16s: Vec<u16> = raw[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
        let u16s: Vec<u16> = raw[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    let slice = if raw.len() >= 3 && raw[0] == 0xEF && raw[1] == 0xBB && raw[2] == 0xBF {
        &raw[3..]
    } else {
        raw
    };
    String::from_utf8_lossy(slice).into_owned()
}

fn unescape_xml(raw: &str) -> String {
    let s = raw.trim();
    let s = if let Some(inner) = s.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")) {
        return inner.trim().to_string();
    } else {
        s
    };
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(rel_semi) = bytes[i..].iter().take(16).position(|&b| b == b';') {
                let ent = &s[i + 1..i + rel_semi];
                let decoded = match ent {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                    }
                    _ if ent.starts_with('#') => {
                        ent[1..].parse::<u32>().ok().and_then(char::from_u32)
                    }
                    _ => None,
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i += rel_semi + 1;
                    continue;
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out.trim().to_string()
}

fn split_comic_list(val: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in val.split(|c| matches!(c, ',' | '，' | ';' | '；')) {
        let t = item.trim();
        if !t.is_empty() && !out.iter().any(|existing| existing.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    }
    out
}

/// Parse a `ComicInfo.xml` payload (Komga / ComicRack v2.0 schema) into `ComicInfo`.
pub fn parse_comic_info_xml(raw_bytes: &[u8]) -> Option<ComicInfo> {
    if raw_bytes.is_empty() || raw_bytes.len() > 4 * 1024 * 1024 {
        return None;
    }
    let text = decode_xml_text_bytes(raw_bytes);
    // Strip `<Pages>...</Pages>` nested block so inner `<Page .../>` elements never confuse top-level tags.
    let lower_all = text.to_ascii_lowercase();
    let cleaned: String = if let Some(ps) = lower_all.find("<pages") {
        if let Some(pe_rel) = lower_all[ps..].find("</pages>") {
            let mut s = String::with_capacity(text.len());
            s.push_str(&text[..ps]);
            s.push_str(&text[ps + pe_rel + 8..]);
            s
        } else {
            text
        }
    } else {
        text
    };

    let mut info = ComicInfo::default();
    let bytes = cleaned.as_bytes();
    let mut pos = 0usize;

    while pos < bytes.len() {
        let Some(lt_rel) = bytes[pos..].iter().position(|&b| b == b'<') else {
            break;
        };
        let lt = pos + lt_rel;
        if lt + 1 >= bytes.len() {
            break;
        }
        // Skip XML declarations `<?...?>`, comments `<!--...-->`, closing tags `</...>`
        if bytes[lt + 1] == b'?' {
            pos = cleaned[lt..].find("?>").map(|p| lt + p + 2).unwrap_or(bytes.len());
            continue;
        }
        if cleaned[lt..].starts_with("<!--") {
            pos = cleaned[lt..].find("-->").map(|p| lt + p + 3).unwrap_or(bytes.len());
            continue;
        }
        if bytes[lt + 1] == b'/' || bytes[lt + 1] == b'!' {
            pos = bytes[lt..].iter().position(|&b| b == b'>').map(|p| lt + p + 1).unwrap_or(bytes.len());
            continue;
        }
        let Some(gt_rel) = bytes[lt..].iter().position(|&b| b == b'>') else {
            break;
        };
        let gt = lt + gt_rel;
        let open_inner = cleaned[lt + 1..gt].trim();
        if open_inner.ends_with('/') {
            pos = gt + 1;
            continue;
        }
        let tag_name = open_inner
            .split(|c: char| c.is_ascii_whitespace())
            .next()
            .unwrap_or("");
        if tag_name.is_empty() || tag_name.eq_ignore_ascii_case("ComicInfo") {
            pos = gt + 1;
            continue;
        }

        // Find matching closing tag `</TagName>` (case-insensitive)
        let close_needle = format!("</{}", tag_name.to_ascii_lowercase());
        let rest_lower = cleaned[gt + 1..].to_ascii_lowercase();
        let Some(close_rel) = rest_lower.find(&close_needle) else {
            pos = gt + 1;
            continue;
        };
        let close_start = gt + 1 + close_rel;
        let close_end = bytes[close_start..]
            .iter()
            .position(|&b| b == b'>')
            .map(|p| close_start + p + 1)
            .unwrap_or(bytes.len());
        let raw_val = &cleaned[gt + 1..close_start];
        pos = close_end;

        let val = unescape_xml(raw_val);
        if val.is_empty() {
            continue;
        }

        match tag_name.to_ascii_lowercase().as_str() {
            "title" => info.title = val,
            "series" => info.series = val,
            "number" => info.number = val,
            "count" => info.count = val.parse::<i32>().ok().filter(|&v| v > 0).map(|v| v as u32),
            "volume" => info.volume = val.parse::<i32>().ok().filter(|&v| v >= 0).map(|v| v as u32),
            "summary" => info.summary = val,
            "notes" => info.notes = val,
            "year" => info.year = val.parse::<i32>().ok().filter(|&v| v > 0),
            "month" => info.month = val.parse::<u32>().ok().filter(|&v| (1..=12).contains(&v)),
            "day" => info.day = val.parse::<u32>().ok().filter(|&v| (1..=31).contains(&v)),
            "writer" => info.writer = split_comic_list(&val),
            "penciller" => info.penciller = split_comic_list(&val),
            "inker" => info.inker = split_comic_list(&val),
            "colorist" => info.colorist = split_comic_list(&val),
            "letterer" => info.letterer = split_comic_list(&val),
            "coverartist" => info.cover_artist = split_comic_list(&val),
            "editor" => info.editor = split_comic_list(&val),
            "translator" => info.translator = split_comic_list(&val),
            "publisher" => info.publisher = val,
            "imprint" => info.imprint = val,
            "genre" => info.genre = split_comic_list(&val),
            "tags" => info.tags = split_comic_list(&val),
            "web" => info.web = val,
            "pagecount" => info.page_count = val.parse::<u32>().ok().filter(|&v| v > 0),
            "languageiso" => info.language_iso = val,
            "format" => info.format = val,
            "blackandwhite" => info.black_and_white = val,
            "manga" => info.manga = val,
            "characters" => info.characters = split_comic_list(&val),
            "teams" => info.teams = split_comic_list(&val),
            "locations" => info.locations = split_comic_list(&val),
            "storyarc" => info.story_arc = split_comic_list(&val),
            "seriesgroup" => info.series_group = split_comic_list(&val),
            "agerating" => info.age_rating = val,
            "communityrating" => info.community_rating = val,
            "gtin" => info.gtin = val,
            _ => {}
        }
    }

    if info.is_empty() {
        None
    } else {
        Some(info)
    }
}

// ---------------------------------------------------------------------------
// 2. Unified Streaming Archive Index (`.cbz` ZIP64 + `.cbr` RAR4/RAR5/CLI)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum ArchiveEntrySource {
    Zip {
        method: u16,
        comp_size: u64,
        uncomp_size: u64,
        local_header_offset: u64,
    },
    RarStore {
        data_offset: u64,
        data_size: u64,
    },
    ExternalCli {
        tool: ExternalRarTool,
        /// Exact raw entry path reported by the CLI listing tool.
        raw_name: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExternalRarTool {
    Tar,
    SevenZip,
    Unrar,
}

#[derive(Clone, Debug)]
struct ComicPageEntry {
    name: String,
    ext_lower: String,
    source: ArchiveEntrySource,
}

#[derive(Clone)]
struct CachedComicIndex {
    path: PathBuf,
    file_len: u64,
    mtime_secs: u64,
    archive_label: &'static str,
    pages: Vec<ComicPageEntry>,
    comic_info: Option<ComicInfo>,
}

static CBZ_INDEX_CACHE: OnceLock<Mutex<VecDeque<Arc<CachedComicIndex>>>> = OnceLock::new();

fn cbz_cache() -> &'static Mutex<VecDeque<Arc<CachedComicIndex>>> {
    CBZ_INDEX_CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(4)))
}

fn is_comic_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "jpg"
            | "jpeg"
            | "jpe"
            | "jfif"
            | "png"
            | "webp"
            | "gif"
            | "bmp"
            | "tif"
            | "tiff"
            | "jxl"
            | "qoi"
            | "tga"
            | "ppm"
            | "pgm"
            | "pbm"
    )
}

fn is_comic_info_filename(path_in_archive: &str) -> bool {
    let base = path_in_archive
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or(path_in_archive)
        .to_ascii_lowercase();
    base == "comicinfo.xml"
}

fn should_skip_archive_entry(name: &str) -> bool {
    if name.is_empty() || name.ends_with('/') {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("__macosx/") || lower.contains("/__macosx/") {
        return true;
    }
    let base = name.rsplit('/').next().unwrap_or(name);
    base.starts_with('.')
}

/// Natural alphanumeric comparator so `ch1/page2.jpg` sorts before `ch1/page10.jpg`.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut ia, mut ib) = (0usize, 0usize);
    while ia < ab.len() && ib < bb.len() {
        let ca = ab[ia];
        let cb = bb[ib];
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let sa = ia;
            while ia < ab.len() && ab[ia].is_ascii_digit() {
                ia += 1;
            }
            let sb = ib;
            while ib < bb.len() && bb[ib].is_ascii_digit() {
                ib += 1;
            }
            let da = &a[sa..ia];
            let db = &b[sb..ib];
            let ta = da.trim_start_matches('0');
            let tb = db.trim_start_matches('0');
            match ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)) {
                Ordering::Equal => match da.len().cmp(&db.len()) {
                    Ordering::Equal => continue,
                    ord => return ord,
                },
                ord => return ord,
            }
        } else {
            let la = ca.to_ascii_lowercase();
            let lb = cb.to_ascii_lowercase();
            match la.cmp(&lb) {
                Ordering::Equal => {
                    ia += 1;
                    ib += 1;
                }
                ord => return ord,
            }
        }
    }
    ab.len().cmp(&bb.len())
}

// ---------------------------------------------------------------------------
// 2A. Pure-Rust ZIP / ZIP64 Parser (`.cbz` & misnamed ZIP `.cbr`)
// ---------------------------------------------------------------------------

fn parse_zip_central_directory(
    file: &mut File,
    file_len: u64,
) -> CodecResult<(Vec<ComicPageEntry>, Option<ComicPageEntry>)> {
    if file_len < 22 {
        return Err(CodecError::DecodeFailed("CBZ 文件过小，不是有效的 ZIP 归档".into()));
    }
    let tail_len = file_len.min(65558) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)?;

    let mut eocd_rel = None;
    for pos in (0..=tail.len().saturating_sub(22)).rev() {
        if &tail[pos..pos + 4] == b"PK\x05\x06" {
            let comment_len = u16::from_le_bytes([tail[pos + 20], tail[pos + 21]]) as usize;
            if pos + 22 + comment_len <= tail.len() {
                eocd_rel = Some(pos);
                break;
            }
        }
    }
    let eocd_rel = eocd_rel
        .ok_or_else(|| CodecError::DecodeFailed("未找到 CBZ ZIP 中央目录结束标记 (EOCD)".into()))?;
    let eocd_abs = tail_start + eocd_rel as u64;

    let mut cd_size = u32::from_le_bytes([
        tail[eocd_rel + 12],
        tail[eocd_rel + 13],
        tail[eocd_rel + 14],
        tail[eocd_rel + 15],
    ]) as u64;
    let mut cd_offset = u32::from_le_bytes([
        tail[eocd_rel + 16],
        tail[eocd_rel + 17],
        tail[eocd_rel + 18],
        tail[eocd_rel + 19],
    ]) as u64;

    if (cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF) && eocd_abs >= 20 {
        let mut loc = [0u8; 20];
        file.seek(SeekFrom::Start(eocd_abs - 20))?;
        if file.read_exact(&mut loc).is_ok() && &loc[0..4] == b"PK\x06\x07" {
            let z64_off = u64::from_le_bytes([
                loc[8], loc[9], loc[10], loc[11], loc[12], loc[13], loc[14], loc[15],
            ]);
            if z64_off + 56 <= file_len {
                let mut z64 = [0u8; 56];
                file.seek(SeekFrom::Start(z64_off))?;
                if file.read_exact(&mut z64).is_ok() && &z64[0..4] == b"PK\x06\x06" {
                    cd_size = u64::from_le_bytes([
                        z64[40], z64[41], z64[42], z64[43], z64[44], z64[45], z64[46], z64[47],
                    ]);
                    cd_offset = u64::from_le_bytes([
                        z64[48], z64[49], z64[50], z64[51], z64[52], z64[53], z64[54], z64[55],
                    ]);
                }
            }
        }
    }

    if cd_offset.saturating_add(cd_size) > file_len || cd_size > 64 * 1024 * 1024 {
        return Err(CodecError::DecodeFailed("CBZ 中央目录偏移或长度越界".into()));
    }

    let mut cd = vec![0u8; cd_size as usize];
    file.seek(SeekFrom::Start(cd_offset))?;
    file.read_exact(&mut cd)?;

    let mut pages = Vec::new();
    let mut comic_info_entry: Option<ComicPageEntry> = None;
    let mut pos = 0usize;
    while pos + 46 <= cd.len() {
        if &cd[pos..pos + 4] != b"PK\x01\x02" {
            break;
        }
        let flags = u16::from_le_bytes([cd[pos + 8], cd[pos + 9]]);
        let method = u16::from_le_bytes([cd[pos + 10], cd[pos + 11]]);
        let mut comp_size =
            u32::from_le_bytes([cd[pos + 20], cd[pos + 21], cd[pos + 22], cd[pos + 23]]) as u64;
        let mut uncomp_size =
            u32::from_le_bytes([cd[pos + 24], cd[pos + 25], cd[pos + 26], cd[pos + 27]]) as u64;
        let name_len = u16::from_le_bytes([cd[pos + 28], cd[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[pos + 30], cd[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd[pos + 32], cd[pos + 33]]) as usize;
        let mut local_off =
            u32::from_le_bytes([cd[pos + 42], cd[pos + 43], cd[pos + 44], cd[pos + 45]]) as u64;

        let name_start = pos + 46;
        let name_end = name_start.saturating_add(name_len);
        let extra_end = name_end.saturating_add(extra_len);
        let next_pos = extra_end.saturating_add(comment_len);
        if next_pos > cd.len() {
            break;
        }

        if (uncomp_size == 0xFFFF_FFFF || comp_size == 0xFFFF_FFFF || local_off == 0xFFFF_FFFF)
            && extra_end <= cd.len()
        {
            let mut ep = name_end;
            while ep + 4 <= extra_end {
                let hid = u16::from_le_bytes([cd[ep], cd[ep + 1]]);
                let hsz = u16::from_le_bytes([cd[ep + 2], cd[ep + 3]]) as usize;
                let data_p = ep + 4;
                if data_p + hsz > extra_end {
                    break;
                }
                if hid == 0x0001 {
                    let mut cur = data_p;
                    if uncomp_size == 0xFFFF_FFFF && cur + 8 <= data_p + hsz {
                        uncomp_size = u64::from_le_bytes([
                            cd[cur], cd[cur + 1], cd[cur + 2], cd[cur + 3], cd[cur + 4],
                            cd[cur + 5], cd[cur + 6], cd[cur + 7],
                        ]);
                        cur += 8;
                    }
                    if comp_size == 0xFFFF_FFFF && cur + 8 <= data_p + hsz {
                        comp_size = u64::from_le_bytes([
                            cd[cur], cd[cur + 1], cd[cur + 2], cd[cur + 3], cd[cur + 4],
                            cd[cur + 5], cd[cur + 6], cd[cur + 7],
                        ]);
                        cur += 8;
                    }
                    if local_off == 0xFFFF_FFFF && cur + 8 <= data_p + hsz {
                        local_off = u64::from_le_bytes([
                            cd[cur], cd[cur + 1], cd[cur + 2], cd[cur + 3], cd[cur + 4],
                            cd[cur + 5], cd[cur + 6], cd[cur + 7],
                        ]);
                    }
                    break;
                }
                ep = data_p + hsz;
            }
        }

        let name = String::from_utf8_lossy(&cd[name_start..name_end]).replace('\\', "/");
        pos = next_pos;

        if (flags & 1) != 0 || should_skip_archive_entry(&name) {
            continue;
        }
        if !matches!(method, 0 | 8) || uncomp_size == 0 || uncomp_size > 96 * 1024 * 1024 {
            continue;
        }
        let source = ArchiveEntrySource::Zip {
            method,
            comp_size,
            uncomp_size,
            local_header_offset: local_off,
        };
        if is_comic_info_filename(&name) && uncomp_size <= 4 * 1024 * 1024 {
            let prefer = comic_info_entry
                .as_ref()
                .map_or(true, |prev| name.len() < prev.name.len());
            if prefer {
                comic_info_entry = Some(ComicPageEntry {
                    name,
                    ext_lower: "xml".into(),
                    source,
                });
            }
            continue;
        }
        let base = name.rsplit('/').next().unwrap_or(&name);
        let ext_lower = base
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        if is_comic_image_ext(&ext_lower) {
            pages.push(ComicPageEntry {
                name,
                ext_lower,
                source,
            });
        }
    }

    pages.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    if pages.is_empty() {
        return Err(CodecError::DecodeFailed("CBZ 归档中未包含受支持的图像页面".into()));
    }
    Ok((pages, comic_info_entry))
}

// ---------------------------------------------------------------------------
// 2B. Pure-Rust Store RAR4 / RAR5 Scanner + Host CLI Fallback for Compressed `.cbr`
// ---------------------------------------------------------------------------

fn read_rar5_vint(file: &mut File) -> Option<(u64, usize)> {
    let mut val = 0u64;
    let mut shift = 0u32;
    let mut count = 0usize;
    let mut b = [0u8; 1];
    while count < 10 {
        if file.read_exact(&mut b).is_err() {
            return None;
        }
        count += 1;
        val |= ((b[0] & 0x7F) as u64) << shift;
        if (b[0] & 0x80) == 0 {
            return Some((val, count));
        }
        shift += 7;
    }
    None
}

/// Pure-Rust zero-dependency scanner for uncompressed (Store) RAR4 & RAR5 `.cbr` archives.
/// Returns `Ok(Some((pages, comic_info_entry)))` when ALL image pages & ComicInfo.xml are Store-mode;
/// returns `Ok(None)` if compressed RAR blocks are present so host CLI (`tar`/`7z`/`unrar`) takes over.
fn try_parse_rar_store(
    file: &mut File,
    file_len: u64,
    is_rar5: bool,
) -> CodecResult<Option<(Vec<ComicPageEntry>, Option<ComicPageEntry>)>> {
    let mut pages = Vec::new();
    let mut comic_info_entry: Option<ComicPageEntry> = None;
    let mut saw_compressed_needed = false;

    if !is_rar5 {
        // RAR4 format: starts after 7-byte marker `Rar!\x1A\x07\x00`
        let mut pos = 7u64;
        while pos + 7 <= file_len {
            file.seek(SeekFrom::Start(pos))?;
            let mut hdr = [0u8; 7];
            if file.read_exact(&mut hdr).is_err() {
                break;
            }
            let head_type = hdr[2];
            let head_flags = u16::from_le_bytes([hdr[3], hdr[4]]);
            let head_size = u16::from_le_bytes([hdr[5], hdr[6]]) as u64;
            if head_size < 7 || pos + head_size > file_len {
                break;
            }
            if head_type == 0x7B {
                // ENDARC
                break;
            }
            let mut add_size = 0u64;
            if head_type == 0x74 && head_size >= 32 {
                let mut rest = vec![0u8; (head_size - 7) as usize];
                file.read_exact(&mut rest)?;
                let mut pack_size =
                    u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as u64;
                let method = rest[18]; // 0x30 = Store
                let name_size = u16::from_le_bytes([rest[19], rest[20]]) as usize;
                let mut name_off = 25usize;
                if (head_flags & 0x0100) != 0 && rest.len() >= 33 {
                    // LHD_LARGE: HIGH_PACK_SIZE (4B) + HIGH_UNP_SIZE (4B)
                    let hi_pack =
                        u32::from_le_bytes([rest[25], rest[26], rest[27], rest[28]]) as u64;
                    pack_size |= hi_pack << 32;
                    name_off = 33;
                }
                add_size = pack_size;
                let is_dir = (head_flags & 0x00E0) == 0x00E0;
                let encrypted = (head_flags & 0x0004) != 0;
                if !is_dir && !encrypted && name_off + name_size <= rest.len() {
                    let raw_name = &rest[name_off..name_off + name_size];
                    let clean_bytes = raw_name.split(|&b| b == 0).next().unwrap_or(raw_name);
                    let name = String::from_utf8_lossy(clean_bytes).replace('\\', "/");
                    if !should_skip_archive_entry(&name) {
                        let data_off = pos + head_size;
                        let is_xml = is_comic_info_filename(&name);
                        let base = name.rsplit('/').next().unwrap_or(&name);
                        let ext_lower = base
                            .rsplit_once('.')
                            .map(|(_, e)| e.to_ascii_lowercase())
                            .unwrap_or_default();
                        let is_img = is_comic_image_ext(&ext_lower);
                        if is_xml || is_img {
                            if method != 0x30 {
                                saw_compressed_needed = true;
                                break;
                            }
                            if pack_size > 0 && data_off.saturating_add(pack_size) <= file_len {
                                let source = ArchiveEntrySource::RarStore {
                                    data_offset: data_off,
                                    data_size: pack_size,
                                };
                                if is_xml && pack_size <= 4 * 1024 * 1024 {
                                    let prefer = comic_info_entry
                                        .as_ref()
                                        .map_or(true, |p| name.len() < p.name.len());
                                    if prefer {
                                        comic_info_entry = Some(ComicPageEntry {
                                            name,
                                            ext_lower: "xml".into(),
                                            source,
                                        });
                                    }
                                } else if is_img && pack_size <= 96 * 1024 * 1024 {
                                    pages.push(ComicPageEntry {
                                        name,
                                        ext_lower,
                                        source,
                                    });
                                }
                            }
                        }
                    }
                }
            } else if (head_flags & 0x8000) != 0 && head_size >= 11 {
                let mut sz_buf = [0u8; 4];
                if file.read_exact(&mut sz_buf).is_ok() {
                    add_size = u32::from_le_bytes(sz_buf) as u64;
                }
            }
            pos = pos.saturating_add(head_size).saturating_add(add_size);
        }
    } else {
        // RAR5 format: starts after 8-byte marker `Rar!\x1A\x07\x01\x00`
        let mut pos = 8u64;
        while pos + 8 <= file_len {
            file.seek(SeekFrom::Start(pos))?;
            let mut crc = [0u8; 4];
            if file.read_exact(&mut crc).is_err() {
                break;
            }
            let Some((head_size, sz_len)) = read_rar5_vint(file) else {
                break;
            };
            let hdr_body_start = pos + 4 + sz_len as u64;
            let hdr_end = hdr_body_start.saturating_add(head_size);
            if head_size == 0 || hdr_end > file_len || head_size > 2 * 1024 * 1024 {
                break;
            }
            let Some((head_type, _)) = read_rar5_vint(file) else {
                break;
            };
            let Some((head_flags, _)) = read_rar5_vint(file) else {
                break;
            };
            let _extra_size = if (head_flags & 0x0001) != 0 {
                read_rar5_vint(file).map(|v| v.0).unwrap_or(0)
            } else {
                0
            };
            let data_size = if (head_flags & 0x0002) != 0 {
                read_rar5_vint(file).map(|v| v.0).unwrap_or(0)
            } else {
                0
            };

            if head_type == 5 {
                // End of archive
                break;
            }
            if head_type == 2 {
                // File header
                if let (Some((file_flags, _)), Some((_unp_size, _)), Some((_attrs, _))) = (
                    read_rar5_vint(file),
                    read_rar5_vint(file),
                    read_rar5_vint(file),
                ) {
                    if (file_flags & 0x0002) != 0 {
                        let mut skip4 = [0u8; 4];
                        let _ = file.read_exact(&mut skip4);
                    }
                    if (file_flags & 0x0004) != 0 {
                        let mut skip4 = [0u8; 4];
                        let _ = file.read_exact(&mut skip4);
                    }
                    if let (Some((comp_info, _)), Some((_host_os, _)), Some((name_len, _))) = (
                        read_rar5_vint(file),
                        read_rar5_vint(file),
                        read_rar5_vint(file),
                    ) {
                        let is_dir = (file_flags & 0x0001) != 0;
                        let method = (comp_info >> 7) & 7; // 0 = Store
                        if !is_dir && name_len > 0 && name_len <= 4096 {
                            let mut nbuf = vec![0u8; name_len as usize];
                            if file.read_exact(&mut nbuf).is_ok() {
                                let name = String::from_utf8_lossy(&nbuf).replace('\\', "/");
                                if !should_skip_archive_entry(&name) {
                                    let is_xml = is_comic_info_filename(&name);
                                    let base = name.rsplit('/').next().unwrap_or(&name);
                                    let ext_lower = base
                                        .rsplit_once('.')
                                        .map(|(_, e)| e.to_ascii_lowercase())
                                        .unwrap_or_default();
                                    let is_img = is_comic_image_ext(&ext_lower);
                                    if is_xml || is_img {
                                        if method != 0 {
                                            saw_compressed_needed = true;
                                            break;
                                        }
                                        if data_size > 0 && hdr_end.saturating_add(data_size) <= file_len {
                                            let source = ArchiveEntrySource::RarStore {
                                                data_offset: hdr_end,
                                                data_size,
                                            };
                                            if is_xml && data_size <= 4 * 1024 * 1024 {
                                                let prefer = comic_info_entry
                                                    .as_ref()
                                                    .map_or(true, |p| name.len() < p.name.len());
                                                if prefer {
                                                    comic_info_entry = Some(ComicPageEntry {
                                                        name,
                                                        ext_lower: "xml".into(),
                                                        source,
                                                    });
                                                }
                                            } else if is_img && data_size <= 96 * 1024 * 1024 {
                                                pages.push(ComicPageEntry {
                                                    name,
                                                    ext_lower,
                                                    source,
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            pos = hdr_end.saturating_add(data_size);
        }
    }

    if saw_compressed_needed || pages.is_empty() {
        return Ok(None);
    }
    pages.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    Ok(Some((pages, comic_info_entry)))
}

fn run_hidden_cmd(program: &str, args: &[&str]) -> Option<Vec<u8>> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok()?;
    if out.status.success() {
        Some(out.stdout)
    } else {
        None
    }
}

fn find_external_rar_listing(path: &Path) -> Option<(ExternalRarTool, Vec<String>)> {
    let p_str = path.to_string_lossy().into_owned();
    // 1. Built-in `tar` (bsdtar/libarchive on Windows 11 23H2+ & macOS)
    if let Some(out) = run_hidden_cmd("tar", &["-tf", &p_str]) {
        let lines: Vec<String> = String::from_utf8_lossy(&out)
            .lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if !lines.is_empty() {
            return Some((ExternalRarTool::Tar, lines));
        }
    }
    // 2. Installed `7z`
    let sevenz_bins: &[&str] = if cfg!(target_os = "windows") {
        &["7z", r"C:\Program Files\7-Zip\7z.exe", r"C:\Program Files (x86)\7-Zip\7z.exe"]
    } else {
        &["7z", "/opt/homebrew/bin/7z", "/usr/local/bin/7z"]
    };
    for bin in sevenz_bins {
        if let Some(out) = run_hidden_cmd(bin, &["l", "-slt", "-ba", &p_str]) {
            let mut names = Vec::new();
            for line in String::from_utf8_lossy(&out).lines() {
                if let Some(rest) = line.strip_prefix("Path = ") {
                    let clean = rest.trim_end_matches('\r').to_string();
                    if !clean.is_empty() {
                        names.push(clean);
                    }
                }
            }
            if !names.is_empty() {
                return Some((ExternalRarTool::SevenZip, names));
            }
        }
    }
    // 3. Installed `unrar`
    let unrar_bins: &[&str] = if cfg!(target_os = "windows") {
        &["unrar", r"C:\Program Files\WinRAR\UnRAR.exe"]
    } else {
        &["unrar", "/opt/homebrew/bin/unrar", "/usr/local/bin/unrar"]
    };
    for bin in unrar_bins {
        if let Some(out) = run_hidden_cmd(bin, &["lb", &p_str]) {
            let lines: Vec<String> = String::from_utf8_lossy(&out)
                .lines()
                .map(|l| l.trim_end_matches('\r').to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if !lines.is_empty() {
                return Some((ExternalRarTool::Unrar, lines));
            }
        }
    }
    None
}

fn extract_external_rar_entry(
    path: &Path,
    tool: ExternalRarTool,
    raw_name: &str,
) -> CodecResult<Vec<u8>> {
    let p_str = path.to_string_lossy().into_owned();
    let res = match tool {
        ExternalRarTool::Tar => run_hidden_cmd("tar", &["-xOf", &p_str, raw_name]),
        ExternalRarTool::SevenZip => {
            let bins: &[&str] = if cfg!(target_os = "windows") {
                &["7z", r"C:\Program Files\7-Zip\7z.exe", r"C:\Program Files (x86)\7-Zip\7z.exe"]
            } else {
                &["7z", "/opt/homebrew/bin/7z", "/usr/local/bin/7z"]
            };
            bins.iter()
                .find_map(|bin| run_hidden_cmd(bin, &["e", "-so", &p_str, raw_name]))
        }
        ExternalRarTool::Unrar => {
            let bins: &[&str] = if cfg!(target_os = "windows") {
                &["unrar", r"C:\Program Files\WinRAR\UnRAR.exe"]
            } else {
                &["unrar", "/opt/homebrew/bin/unrar", "/usr/local/bin/unrar"]
            };
            bins.iter()
                .find_map(|bin| run_hidden_cmd(bin, &["p", "-inul", &p_str, raw_name]))
        }
    };
    res.filter(|v| !v.is_empty())
        .ok_or_else(|| CodecError::DecodeFailed(format!("无法从压缩 CBR 提取条目: {raw_name}")))
}

fn read_comic_entry_bytes(path: &Path, entry: &ComicPageEntry) -> CodecResult<Vec<u8>> {
    match &entry.source {
        ArchiveEntrySource::Zip {
            method,
            comp_size,
            uncomp_size,
            local_header_offset,
        } => {
            let mut file = File::open(path)?;
            file.seek(SeekFrom::Start(*local_header_offset))?;
            let mut lh = [0u8; 30];
            file.read_exact(&mut lh)?;
            if &lh[0..4] != b"PK\x03\x04" {
                return Err(CodecError::DecodeFailed("CBZ 本地文件头损坏".into()));
            }
            let fname_len = u16::from_le_bytes([lh[26], lh[27]]) as u64;
            let extra_len = u16::from_le_bytes([lh[28], lh[29]]) as u64;
            let data_start = local_header_offset
                .checked_add(30)
                .and_then(|v| v.checked_add(fname_len))
                .and_then(|v| v.checked_add(extra_len))
                .ok_or_else(|| CodecError::DecodeFailed("CBZ 数据偏移溢出".into()))?;

            let comp_len = (*comp_size).min(96 * 1024 * 1024) as usize;
            let mut comp = vec![0u8; comp_len];
            file.seek(SeekFrom::Start(data_start))?;
            file.read_exact(&mut comp)?;

            match *method {
                0 => Ok(comp),
                8 => {
                    let mut dec = DeflateDecoder::new(comp.as_slice());
                    let mut out =
                        Vec::with_capacity((*uncomp_size as usize).min(16 * 1024 * 1024));
                    dec.by_ref()
                        .take(96 * 1024 * 1024)
                        .read_to_end(&mut out)
                        .map_err(|e| {
                            CodecError::DecodeFailed(format!("CBZ 页面 Deflate 解压失败: {e}"))
                        })?;
                    Ok(out)
                }
                other => Err(CodecError::DecodeFailed(format!(
                    "CBZ 页面压缩方式不受支持 (method={other})"
                ))),
            }
        }
        ArchiveEntrySource::RarStore {
            data_offset,
            data_size,
        } => {
            let mut file = File::open(path)?;
            let len = (*data_size).min(96 * 1024 * 1024) as usize;
            let mut buf = vec![0u8; len];
            file.seek(SeekFrom::Start(*data_offset))?;
            file.read_exact(&mut buf)?;
            Ok(buf)
        }
        ArchiveEntrySource::ExternalCli { tool, raw_name } => {
            extract_external_rar_entry(path, *tool, raw_name)
        }
    }
}

fn load_or_get_comic_index(path: &Path) -> CodecResult<Arc<CachedComicIndex>> {
    let meta = std::fs::metadata(path)?;
    let file_len = meta.len();
    let mtime_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if let Ok(guard) = cbz_cache().lock() {
        if let Some(hit) = guard
            .iter()
            .find(|c| c.path == path && c.file_len == file_len && c.mtime_secs == mtime_secs)
        {
            return Ok(Arc::clone(hit));
        }
    }

    let mut file = File::open(path)?;
    let mut magic = [0u8; 8];
    let n = file.read(&mut magic)?;
    let is_rar4 = n >= 7 && &magic[..7] == b"Rar!\x1A\x07\x00";
    let is_rar5 = n >= 8 && &magic[..8] == b"Rar!\x1A\x07\x01\x00";

    let (archive_label, pages, comic_info_entry) = if is_rar4 || is_rar5 {
        if let Some((p, ci)) = try_parse_rar_store(&mut file, file_len, is_rar5)? {
            ("CBR", p, ci)
        } else if let Some((tool, raw_names)) = find_external_rar_listing(path) {
            let mut p = Vec::new();
            let mut ci: Option<ComicPageEntry> = None;
            for raw_name in raw_names {
                let norm = raw_name.replace('\\', "/");
                if should_skip_archive_entry(&norm) {
                    continue;
                }
                let source = ArchiveEntrySource::ExternalCli {
                    tool,
                    raw_name: raw_name.clone(),
                };
                if is_comic_info_filename(&norm) {
                    let prefer = ci.as_ref().map_or(true, |prev| norm.len() < prev.name.len());
                    if prefer {
                        ci = Some(ComicPageEntry {
                            name: norm,
                            ext_lower: "xml".into(),
                            source,
                        });
                    }
                    continue;
                }
                let base = norm.rsplit('/').next().unwrap_or(&norm);
                let ext_lower = base
                    .rsplit_once('.')
                    .map(|(_, e)| e.to_ascii_lowercase())
                    .unwrap_or_default();
                if is_comic_image_ext(&ext_lower) {
                    p.push(ComicPageEntry {
                        name: norm,
                        ext_lower,
                        source,
                    });
                }
            }
            p.sort_by(|a, b| natural_cmp(&a.name, &b.name));
            if p.is_empty() {
                return Err(CodecError::DecodeFailed(
                    "CBR 归档中未找到受支持的图像页面".into(),
                ));
            }
            ("CBR", p, ci)
        } else {
            return Err(CodecError::DecodeFailed(
                "压缩型 CBR (RAR) 需要系统自带 tar (Win11/macOS) 或安装 7-Zip / UnRAR".into(),
            ));
        }
    } else {
        // Standard ZIP / ZIP64 (covers `.cbz` and ZIP-packed `.cbr`)
        let (p, ci) = parse_zip_central_directory(&mut file, file_len)?;
        let lbl = if path
            .extension()
            .and_then(|s| s.to_str())
            .map_or(false, |e| e.eq_ignore_ascii_case("cbr"))
        {
            "CBR"
        } else {
            "CBZ"
        };
        (lbl, p, ci)
    };

    let comic_info = comic_info_entry
        .as_ref()
        .and_then(|entry| read_comic_entry_bytes(path, entry).ok())
        .and_then(|xml_bytes| parse_comic_info_xml(&xml_bytes));

    let entry = Arc::new(CachedComicIndex {
        path: path.to_path_buf(),
        file_len,
        mtime_secs,
        archive_label,
        pages,
        comic_info,
    });

    if let Ok(mut guard) = cbz_cache().lock() {
        guard.retain(|c| c.path != path);
        if guard.len() >= 4 {
            guard.pop_front();
        }
        guard.push_back(Arc::clone(&entry));
    }
    Ok(entry)
}

// ---------------------------------------------------------------------------
// 3. Page Image Decoding & Public API
// ---------------------------------------------------------------------------

fn decode_image_payload(bytes: &[u8], ext_lower: &str, max_edge: u32) -> CodecResult<FrameImage> {
    // 1. Fast SIMD JPEG path via zune-jpeg
    if matches!(ext_lower, "jpg" | "jpeg" | "jpe" | "jfif")
        || (bytes.len() >= 3 && &bytes[0..3] == b"\xFF\xD8\xFF")
    {
        let mut decoder = zune_jpeg::JpegDecoder::new(bytes);
        if decoder.decode_headers().is_ok() {
            let icc = decoder.icc_profile();
            if let Ok(raw) = decoder.decode() {
                if let Some(info) = decoder.info() {
                    let w = info.width as u32;
                    let h = info.height as u32;
                    let px_cnt = (w as usize).saturating_mul(h as usize);
                    let mut rgba = Vec::with_capacity(px_cnt * 4);
                    if raw.len() == px_cnt * 3 {
                        for rgb in raw.chunks_exact(3) {
                            rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                        }
                    } else if raw.len() == px_cnt {
                        for &g in &raw {
                            rgba.extend_from_slice(&[g, g, g, 255]);
                        }
                    } else if raw.len() == px_cnt * 4 {
                        rgba = raw;
                    }
                    if rgba.len() == px_cnt * 4 && w > 0 && h > 0 {
                        let orient = crate::image_dec::read_exif_orientation(bytes);
                        let mut frame = FrameImage {
                            width: w,
                            height: h,
                            full_width: w,
                            full_height: h,
                            pixels: PixelBuffer::Rgba8(rgba),
                            color_space: if icc.is_some() {
                                ColorSpaceTag::EmbeddedIcc
                            } else {
                                ColorSpaceTag::Srgb
                            },
                            icc_profile: icc.map(Arc::new),
                            exif_orientation: orient,
                            metrics: FrameMetrics {
                                source_bits: 8,
                                ..Default::default()
                            },
                        };
                        frame.apply_exif_orientation();
                        return maybe_downscale_rgba(frame, max_edge);
                    }
                }
            }
        }
    }

    // 2. JPEG XL path via image_dec (`jxl-oxide`)
    if ext_lower == "jxl"
        || (bytes.len() >= 2 && &bytes[0..2] == b"\xFF\x0A")
        || (bytes.len() >= 12 && &bytes[0..12] == b"\x00\x00\x00\x0CJXL \r\n\x87\n")
    {
        if let Ok(mut f) = crate::image_dec::decode_standard_image(
            bytes,
            jojiu_core::MediaFormat::LiveAnim,
            max_edge > 0 && max_edge <= 256,
        ) {
            f.apply_exif_orientation();
            return maybe_downscale_rgba(f, max_edge);
        }
    }

    // 3. Generic PNG / WebP / GIF / BMP / TIFF / QOI / TGA / PPM via `image` crate
    let img = image::load_from_memory(bytes)
        .map_err(|e| CodecError::DecodeFailed(format!("漫画页面图像解码失败: {e}")))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let orient = crate::image_dec::read_exif_orientation(bytes);
    let mut frame = FrameImage {
        width: w,
        height: h,
        full_width: w,
        full_height: h,
        pixels: PixelBuffer::Rgba8(rgba.into_raw()),
        color_space: ColorSpaceTag::Srgb,
        icc_profile: None,
        exif_orientation: orient,
        metrics: FrameMetrics {
            source_bits: 8,
            ..Default::default()
        },
    };
    frame.apply_exif_orientation();
    maybe_downscale_rgba(frame, max_edge)
}

fn maybe_downscale_rgba(mut frame: FrameImage, max_edge: u32) -> CodecResult<FrameImage> {
    let cur_max = frame.width.max(frame.height);
    if max_edge == 0 || cur_max <= max_edge {
        return Ok(frame);
    }
    let scale = max_edge as f32 / cur_max.max(1) as f32;
    let nw = ((frame.width as f32 * scale).round() as u32).max(1);
    let nh = ((frame.height as f32 * scale).round() as u32).max(1);
    if let PixelBuffer::Rgba8(raw) = frame.pixels {
        if let Some(img) = image::RgbaImage::from_raw(frame.width, frame.height, raw) {
            let filter = if max_edge <= 256 {
                image::imageops::FilterType::Triangle
            } else {
                image::imageops::FilterType::CatmullRom
            };
            let resized = image::imageops::resize(&img, nw, nh, filter);
            frame.width = nw;
            frame.height = nh;
            frame.pixels = PixelBuffer::Rgba8(resized.into_raw());
            return Ok(frame);
        }
        return Err(CodecError::DecodeFailed("漫画缩放缓冲区重建失败".into()));
    }
    Ok(frame)
}

/// Return parsed Komga `ComicInfo.xml` metadata for a `.cbz` or `.cbr` archive (instant LRU cache hit!).
pub fn get_comic_info(path: &Path) -> Option<ComicInfo> {
    load_or_get_comic_index(path)
        .ok()
        .and_then(|idx| idx.comic_info.clone())
}

/// Fast cover thumbnail (page 0) for filmstrip (supports both `.cbz` and `.cbr`).
pub fn decode_cbz_thumbnail(path: &Path, max_edge: u32) -> CodecResult<FrameImage> {
    let index = load_or_get_comic_index(path)?;
    let (mut frame, total) = decode_cbz_page(path, 0, max_edge.clamp(64, 256))?;
    frame.metrics.format_label = format!("{} 漫画包 ({total} 页)", index.archive_label);
    frame.metrics.backend_label = format!("Native {} Cover", index.archive_label);
    frame.metrics.page_count = total;
    Ok(frame)
}

/// Decode a specific 0-based page from a `.cbz` or `.cbr` archive.
/// Pass `max_edge == 0` to keep full native scan resolution for crisp zooming!
pub fn decode_cbz_page(
    path: &Path,
    page_index: u32,
    max_edge: u32,
) -> CodecResult<(FrameImage, u32)> {
    let index = load_or_get_comic_index(path)?;
    let total = index.pages.len() as u32;
    let idx = (page_index as usize).min(index.pages.len().saturating_sub(1));
    let entry = &index.pages[idx];
    let payload = read_comic_entry_bytes(path, entry)?;
    let mut frame = decode_image_payload(&payload, &entry.ext_lower, max_edge)?;
    let xml_tag = if index.comic_info.is_some() {
        " · ComicInfo"
    } else {
        ""
    };
    frame.metrics.format_label = format!("{} 漫画档案 ({total} 页{xml_tag})", index.archive_label);
    frame.metrics.backend_label = format!("Native Streaming {}", index.archive_label);
    frame.metrics.page_count = total;
    Ok((frame, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::DeflateEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn build_test_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data, deflate) in entries {
            let local_off = out.len() as u32;
            let (method, comp): (u16, Vec<u8>) = if *deflate {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::fast());
                enc.write_all(data).unwrap();
                (8, enc.finish().unwrap())
            } else {
                (0, data.to_vec())
            };
            let nb = name.as_bytes();
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(nb);
            out.extend_from_slice(&comp);

            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(nb);
        }
        let cd_off = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn build_test_rar4_store(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"Rar!\x1A\x07\x00");
        // Main archive header (0x73, 13 bytes)
        out.extend_from_slice(&[0x00, 0x00, 0x73, 0x00, 0x00, 13, 0, 0, 0, 0, 0, 0, 0]);
        for (name, data) in entries {
            let nb = name.as_bytes();
            let head_size = (32 + nb.len()) as u16;
            out.extend_from_slice(&0u16.to_le_bytes()); // CRC
            out.push(0x74); // FILE_HEAD
            out.extend_from_slice(&0x8000u16.to_le_bytes()); // flags
            out.extend_from_slice(&head_size.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // pack_size
            out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // unp_size
            out.push(2); // host OS
            out.extend_from_slice(&0u32.to_le_bytes()); // file CRC
            out.extend_from_slice(&0u32.to_le_bytes()); // ftime
            out.push(20); // unp_ver
            out.push(0x30); // method = Store
            out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // attr
            out.extend_from_slice(nb);
            out.extend_from_slice(data);
        }
        // ENDARC (0x7B)
        out.extend_from_slice(&[0x00, 0x00, 0x7B, 0x00, 0x00, 7, 0]);
        out
    }

    fn make_solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(rgba));
        let mut cursor = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut cursor, image::ImageFormat::Png)
            .unwrap();
        cursor.into_inner()
    }

    #[test]
    fn decodes_multipage_cbz_in_natural_order_and_ignores_macosx() {
        let p2 = make_solid_png(128, 96, [220, 40, 40, 255]);
        let p10 = make_solid_png(80, 60, [40, 180, 60, 255]);
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<ComicInfo>
  <Title>Chapter 1 &amp; Prologue</Title>
  <Series>Jojiu Chronicles</Series>
  <Volume>2</Volume>
  <Number>1</Number>
  <Count>12</Count>
  <Writer>Alice, Bob</Writer>
  <Penciller>Carol</Penciller>
  <Publisher>Studio Press</Publisher>
  <Year>2026</Year>
  <Month>5</Month>
  <Day>18</Day>
  <Genre>Sci-Fi, Adventure</Genre>
  <Tags>cyberpunk，mecha, 4K Scan, cyberpunk</Tags>
  <AgeRating>Teen</AgeRating>
  <Manga>YesAndRightToLeft</Manga>
  <LanguageISO>zh</LanguageISO>
  <Summary><![CDATA[First volume summary <test>]]></Summary>
  <Pages><Page Image="0" Type="FrontCover"/></Pages>
</ComicInfo>"#
        .as_bytes();
        let zip_bytes = build_test_zip(&[
            ("__MACOSX/._page2.png", b"junk", false),
            ("ComicInfo.xml", xml, true),
            ("ch1/page10.png", &p10, true),
            ("ch1/page2.png", &p2, false),
        ]);
        let tmp = std::env::temp_dir().join("jojiu_test_comic.cbz");
        std::fs::write(&tmp, &zip_bytes).unwrap();

        let (f0, total) = decode_cbz_page(&tmp, 0, 0).unwrap();
        assert_eq!(total, 2);
        assert_eq!((f0.width, f0.height), (128, 96));
        assert!(f0.metrics.format_label.contains("ComicInfo"));
        let (f1, _) = decode_cbz_page(&tmp, 1, 0).unwrap();
        assert_eq!((f1.width, f1.height), (80, 60));

        let ci = get_comic_info(&tmp).expect("must parse ComicInfo.xml from CBZ");
        assert_eq!(ci.title, "Chapter 1 & Prologue");
        assert_eq!(ci.formatted_series(), "Jojiu Chronicles (Vol.2) #1/12");
        assert_eq!(ci.writer, vec!["Alice", "Bob"]);
        assert_eq!(ci.penciller, vec!["Carol"]);
        assert_eq!(ci.tags, vec!["cyberpunk", "mecha", "4K Scan"]);
        assert_eq!(ci.genre, vec!["Sci-Fi", "Adventure"]);
        assert_eq!(ci.release_date(), "2026-05-18");
        assert!(ci.is_rtl_manga());
        assert_eq!(ci.summary, "First volume summary <test>");

        let thumb = decode_cbz_thumbnail(&tmp, 64).unwrap();
        assert_eq!(thumb.width, 64);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn decodes_store_rar4_cbr_and_embedded_comicinfo_xml() {
        let p1 = make_solid_png(64, 48, [30, 120, 240, 255]);
        let xml = b"<ComicInfo><Series>RAR Test</Series><Tags>tagA, tagB</Tags></ComicInfo>";
        let rar_bytes = build_test_rar4_store(&[("ComicInfo.xml", xml), ("01.png", &p1)]);
        let tmp = std::env::temp_dir().join("jojiu_test_comic.cbr");
        std::fs::write(&tmp, &rar_bytes).unwrap();

        let (f0, total) = decode_cbz_page(&tmp, 0, 0).unwrap();
        assert_eq!(total, 1);
        assert_eq!((f0.width, f0.height), (64, 48));
        assert!(f0.metrics.format_label.contains("CBR"));

        let ci = get_comic_info(&tmp).expect("must parse ComicInfo.xml from CBR");
        assert_eq!(ci.series, "RAR Test");
        assert_eq!(ci.tags, vec!["tagA", "tagB"]);
        let _ = std::fs::remove_file(&tmp);
    }
}
