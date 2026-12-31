//! AI Image Generation Metadata Extractor (Stable Diffusion WebUI / ComfyUI / Flux / NovelAI).
//!
//! Zero-dependency parser for PNG `tEXt` / `iTXt` chunks and embedded JPEG/WebP prompt strings.

#[derive(Debug, Clone, Default)]
pub struct AiGenMetadata {
    pub generator: String,
    pub positive_prompt: String,
    pub negative_prompt: String,
    pub params_line: String,
    pub workflow_json: Option<String>,
    pub raw_text: String,
}

impl AiGenMetadata {
    pub fn is_present(&self) -> bool {
        !self.positive_prompt.is_empty()
            || !self.params_line.is_empty()
            || self.workflow_json.is_some()
            || !self.raw_text.is_empty()
    }
}

/// Extract AI generation metadata from raw file bytes (PNG / JPEG / WebP).
pub fn extract_ai_metadata(bytes: &[u8]) -> Option<AiGenMetadata> {
    // 1. PNG signature check: 89 50 4E 47 0D 0A 1A 0A
    if bytes.len() >= 16 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        if let Some(meta) = parse_png_chunks(bytes) {
            return Some(meta);
        }
    }

    // 2. Fallback scan for Stable Diffusion "Steps: " / ComfyUI JSON in JPEG/WebP EXIF/XMP/COM
    if bytes.len() <= 20 * 1024 * 1024 {
        if let Some(meta) = scan_embedded_prompt_strings(bytes) {
            return Some(meta);
        }
    }

    None
}

fn parse_png_chunks(bytes: &[u8]) -> Option<AiGenMetadata> {
    let mut pos = 8usize;
    let mut parameters_text: Option<String> = None;
    let mut comfy_prompt: Option<String> = None;
    let mut comfy_workflow: Option<String> = None;
    let mut nai_desc: Option<String> = None;
    let mut nai_comment: Option<String> = None;
    let mut software: Option<String> = None;

    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(len);
        if data_end + 4 > bytes.len() {
            break;
        }
        let chunk_data = &bytes[data_start..data_end];

        if ctype == b"tEXt" {
            if let Some(nul) = chunk_data.iter().position(|&b| b == 0) {
                let key = String::from_utf8_lossy(&chunk_data[..nul]).to_string();
                let val = String::from_utf8_lossy(&chunk_data[nul + 1..]).to_string();
                assign_kv(
                    &key,
                    val,
                    &mut parameters_text,
                    &mut comfy_prompt,
                    &mut comfy_workflow,
                    &mut nai_desc,
                    &mut nai_comment,
                    &mut software,
                );
            }
        } else if ctype == b"iTXt" {
            if let Some(nul1) = chunk_data.iter().position(|&b| b == 0) {
                let key = String::from_utf8_lossy(&chunk_data[..nul1]).to_string();
                // iTXt layout: key \0 comp_flag(1) comp_method(1) lang \0 translated_key \0 text
                if nul1 + 3 < chunk_data.len() {
                    let comp_flag = chunk_data[nul1 + 1];
                    if comp_flag == 0 {
                        let rest = &chunk_data[nul1 + 3..];
                        if let Some(nul2) = rest.iter().position(|&b| b == 0) {
                            let rest2 = &rest[nul2 + 1..];
                            if let Some(nul3) = rest2.iter().position(|&b| b == 0) {
                                let val = String::from_utf8_lossy(&rest2[nul3 + 1..]).to_string();
                                assign_kv(
                                    &key,
                                    val,
                                    &mut parameters_text,
                                    &mut comfy_prompt,
                                    &mut comfy_workflow,
                                    &mut nai_desc,
                                    &mut nai_comment,
                                    &mut software,
                                );
                            }
                        }
                    }
                }
            }
        } else if ctype == b"IEND" {
            break;
        }

        pos = data_end + 4;
    }

    if let Some(params) = parameters_text {
        return Some(parse_sd_parameters(&params));
    }

    if comfy_prompt.is_some() || comfy_workflow.is_some() {
        let mut meta = AiGenMetadata {
            generator: "ComfyUI / Flux".into(),
            ..Default::default()
        };
        if let Some(p) = &comfy_prompt {
            meta.positive_prompt = extract_comfy_text_snippets(p);
            meta.raw_text = p.clone();
        }
        meta.workflow_json = comfy_workflow.or(comfy_prompt);
        if meta.is_present() {
            return Some(meta);
        }
    }

    if nai_desc.is_some() || nai_comment.is_some() {
        let gen = software.unwrap_or_else(|| "NovelAI".into());
        return Some(AiGenMetadata {
            generator: gen,
            positive_prompt: nai_desc.unwrap_or_default(),
            negative_prompt: String::new(),
            params_line: nai_comment.clone().unwrap_or_default(),
            workflow_json: nai_comment,
            raw_text: String::new(),
        });
    }

    None
}

#[allow(clippy::too_many_arguments)]
fn assign_kv(
    key: &str,
    val: String,
    parameters_text: &mut Option<String>,
    comfy_prompt: &mut Option<String>,
    comfy_workflow: &mut Option<String>,
    nai_desc: &mut Option<String>,
    nai_comment: &mut Option<String>,
    software: &mut Option<String>,
) {
    match key {
        "parameters" | "Parameters" => *parameters_text = Some(val),
        "prompt" | "Prompt" => *comfy_prompt = Some(val),
        "workflow" | "Workflow" => *comfy_workflow = Some(val),
        "Description" => *nai_desc = Some(val),
        "Comment" => *nai_comment = Some(val),
        "Software" => *software = Some(val),
        _ => {}
    }
}

fn parse_sd_parameters(raw: &str) -> AiGenMetadata {
    let positive;
    let mut negative = String::new();
    let mut params = String::new();

    if let Some(neg_idx) = raw.find("Negative prompt:") {
        positive = raw[..neg_idx].trim().to_string();
        let after_neg = &raw[neg_idx + "Negative prompt:".len()..];
        if let Some(steps_idx) = after_neg.find("\nSteps:") {
            negative = after_neg[..steps_idx].trim().to_string();
            params = after_neg[steps_idx + 1..].trim().to_string();
        } else {
            negative = after_neg.trim().to_string();
        }
    } else if let Some(steps_idx) = raw.find("\nSteps:") {
        positive = raw[..steps_idx].trim().to_string();
        params = raw[steps_idx + 1..].trim().to_string();
    } else {
        positive = raw.trim().to_string();
    }

    let generator = if params.contains("Flux") || params.contains("flux") {
        "Flux / SD WebUI".into()
    } else {
        "Stable Diffusion WebUI".into()
    };

    AiGenMetadata {
        generator,
        positive_prompt: positive,
        negative_prompt: negative,
        params_line: params,
        workflow_json: None,
        raw_text: raw.to_string(),
    }
}

/// Lightweight extractor that pulls `"text": "..."` prompt nodes out of ComfyUI prompt JSON.
fn extract_comfy_text_snippets(json: &str) -> String {
    let mut snippets = Vec::new();
    let needle = "\"text\": \"";
    let mut search = json;
    while let Some(idx) = search.find(needle) {
        let rest = &search[idx + needle.len()..];
        let mut end = 0usize;
        let mut escaped = false;
        for (i, ch) in rest.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                end = i;
                break;
            }
        }
        if end > 2 {
            let s = rest[..end].replace("\\n", "\n").replace("\\\"", "\"");
            if !s.trim().is_empty() && !snippets.contains(&s) {
                snippets.push(s);
            }
        }
        if end + 1 >= rest.len() {
            break;
        }
        search = &rest[end + 1..];
        if snippets.len() >= 4 {
            break;
        }
    }
    snippets.join("\n---\n")
}

/// Scan JPEG/WebP header bytes (first 128 KB) for ASCII Stable Diffusion `Steps:` blocks.
fn scan_embedded_prompt_strings(bytes: &[u8]) -> Option<AiGenMetadata> {
    let limit = bytes.len().min(131_072);
    let head = &bytes[..limit];
    let marker = b"Steps: ";
    let pos = head.windows(marker.len()).position(|w| w == marker)?;
    // Walk backwards to find start of printable ASCII / UTF-8 prompt text
    let mut start = pos;
    while start > 0 && (head[start - 1] >= 0x20 || matches!(head[start - 1], b'\n' | b'\r' | b'\t'))
    {
        start -= 1;
        if pos - start > 8192 {
            break;
        }
    }
    let mut end = pos + marker.len();
    while end < head.len() && (head[end] >= 0x20 || matches!(head[end], b'\n' | b'\r' | b'\t')) {
        end += 1;
        if end - start > 12288 {
            break;
        }
    }
    let text = String::from_utf8_lossy(&head[start..end]).trim().to_string();
    if text.len() > 16 {
        Some(parse_sd_parameters(&text))
    } else {
        None
    }
}
