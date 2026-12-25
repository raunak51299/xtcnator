//! Companion Image Code support on the app side: EPUB image catalog
//! (identity, intrinsic dimensions, cover detection), the CodeOnlyCompact
//! placeholder-EPUB rewrite, and the `.xtcimg` sidecar builder.
//!
//! The catalog is the single source of truth for image identity: scanning
//! walks the OPF spine in order, collects `<img>` and single-image
//! `<svg><image/></svg>` occurrences, resolves each `src` to its EPUB
//! archive path, and numbers every image (1-based, first-appearance
//! order) before any settings-dependent filtering, so an id means the
//! same picture whatever the settings. Only *qualifying* images —
//! intrinsic size at least the configured minimum, not external, and not
//! the cover when keep-cover is on — are cataloged and stamped, so ids
//! can have gaps. Reused assets (same archive path) share one id.
//!
//! CodeOnlyCompact rewriting replaces every qualifying occurrence with a
//! placeholder `<img>` pointing at a per-id 1×1 PNG entry
//! (`xtcimg/phNNNN.png`) sized by `!important` CSS to the exact compact
//! box, so crengine lays out a blank box of code height and text reflows.
//! The pixel-crisp code itself is stamped later, in `xtc-core`, from the
//! reported placeholder rect — crengine never resamples it.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use xtc_core::companion::{
    badge_size, compact_height, css_px_for_device, CompanionSettings, CompactStyle,
};

/// 1×1 transparent PNG used as every placeholder's intrinsic image; its
/// rendered size comes solely from the placeholder CSS box.
const PLACEHOLDER_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

/// Placeholder archive path for an image id.
pub fn placeholder_archive_path(image_id: u32) -> String {
    format!("xtcimg/ph{image_id:04}.png")
}

/// Extract the image id from a placeholder `src` (`.../xtcimg/ph0007.png`),
/// if any. Only meaningful for a prepared EPUB: authored images must go
/// through [`find_in_catalog`].
pub fn placeholder_id_from_src(src: &str) -> Option<u32> {
    let mut segments = src.rsplit('/');
    let file = segments.next()?;
    if segments.next()? != "xtcimg" {
        return None;
    }
    let digits = file.strip_prefix("ph")?.strip_suffix(".png")?;
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// One qualifying image in the EPUB, with its companion id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogImage {
    pub id: u32,
    /// Normalized EPUB archive path (the dedup key).
    pub archive_path: String,
    /// Figcaption text if present, else `alt`, else `title` ("" if none).
    pub alt: String,
    pub width: u32,
    pub height: u32,
}

/// Result of scanning an EPUB for companion images.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpubCatalog {
    pub book_id: u32,
    /// Qualifying images in ascending id order (ids can have gaps).
    pub images: Vec<CatalogImage>,
    /// Archive path of the cover image, when detected (regardless of the
    /// keep-cover setting; the cover is in `images` only when kept off).
    pub cover_path: Option<String>,
    /// Archive paths of spine images that did NOT qualify (too small,
    /// kept cover, unknown dimensions, over the id cap). Matching a
    /// wrapper-reported src against qualifying images alone can
    /// false-match a skipped image with the same basename/suffix, so
    /// ambiguity is judged against this list too (see find_in_catalog).
    pub other_image_paths: Vec<String>,
    /// Spine document archive paths in order.
    pub spine_paths: Vec<String>,
    /// OPF archive path ("" when none was found).
    pub opf_path: String,
}

impl EpubCatalog {
    pub fn by_archive_path(&self, archive_path: &str) -> Option<&CatalogImage> {
        self.images.iter().find(|i| i.archive_path == archive_path)
    }

    pub fn by_id(&self, id: u32) -> Option<&CatalogImage> {
        self.images.iter().find(|i| i.id == id)
    }
}

/// One stamped image occurrence's export record (manifest source).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanionImageRecord {
    pub id: u32,
    pub archive_path: String,
    pub alt: String,
    /// 1-based page of the first stamped occurrence.
    pub page: u32,
    /// Top-level chapter title containing that page ("" when none).
    pub chapter: String,
}

/// Match a wrapper-reported authored `src` to a catalog image:
/// exact normalized path, then unique archive-path suffix, then unique
/// basename. Uniqueness is judged against qualifying AND skipped
/// (`other_image_paths`) archive paths alike: a skipped image sharing
/// the suffix/basename makes the match ambiguous and yields None
/// (no stamp) rather than a wrong-image badge. Returns None for
/// external/unknown/ambiguous sources. The wrapper reports the raw
/// authored src; percent-decoding happens here, exactly once.
pub fn find_in_catalog<'a>(catalog: &'a EpubCatalog, src: &str) -> Option<&'a CatalogImage> {
    let src = src.trim();
    if src.is_empty() || is_external_src(src) {
        return None;
    }
    let stripped = strip_fragment_query(src);
    let decoded = percent_decode(stripped);
    if decoded.contains('\0') {
        return None;
    }
    let normalized = normalize_archive_path(&decoded);
    let others = &catalog.other_image_paths;
    if let Some(hit) = catalog.by_archive_path(&normalized) {
        let suffix = format!("/{normalized}");
        let ambiguous = others
            .iter()
            .any(|p| p == &normalized || p.ends_with(&suffix));
        return if ambiguous { None } else { Some(hit) };
    }
    // Suffix match handles authored "../Images/pic.jpg" from any doc dir.
    let suffix = format!("/{normalized}");
    let suffix_hits: Vec<&CatalogImage> = catalog
        .images
        .iter()
        .filter(|i| i.archive_path.ends_with(&suffix))
        .collect();
    let other_suffix_hits = others.iter().filter(|p| p.ends_with(&suffix)).count();
    if suffix_hits.len() == 1 && other_suffix_hits == 0 {
        return suffix_hits.first().copied();
    }
    // Basename fallback only when unambiguous across both lists.
    if let Some(base) = normalized.rsplit('/').next().filter(|b| !b.is_empty()) {
        let base_hits: Vec<&CatalogImage> = catalog
            .images
            .iter()
            .filter(|i| i.archive_path.rsplit('/').next() == Some(base))
            .collect();
        let other_base_hits = others
            .iter()
            .filter(|p| p.rsplit('/').next() == Some(base))
            .count();
        if base_hits.len() == 1 && other_base_hits == 0 {
            return base_hits.first().copied();
        }
    }
    None
}

fn is_external_src(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("//")
        || lower.starts_with("data:")
        || lower.starts_with("blob:")
        || lower.starts_with("mailto:")
}

fn strip_fragment_query(s: &str) -> &str {
    let end = s
        .find(|c| c == '#' || c == '?')
        .unwrap_or(s.len());
    &s[..end]
}

fn percent_decode(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Normalize `.`/`..`/empty segments of an archive path (`..` at the root
/// is dropped, matching resolution against an unknown base). Backslashes
/// (Windows-created zips) are treated as separators.
pub fn normalize_archive_path(path: &str) -> String {
    let owned = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in owned.split('/') {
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

/// Directory portion of an archive path ("" at the root).
pub fn archive_dir(path: &str) -> &str {
    match path.rfind('/') {
        Some(i) => &path[..i],
        None => "",
    }
}

/// Resolve `src` relative to the document at `doc_path` inside the archive.
/// None for external/empty sources.
pub fn resolve_src(doc_path: &str, src: &str) -> Option<String> {
    let src = src.trim();
    if src.is_empty() || is_external_src(src) {
        return None;
    }
    let stripped = strip_fragment_query(src);
    if stripped.is_empty() {
        return None;
    }
    let decoded = percent_decode(stripped);
    if decoded.contains('\0') {
        return None;
    }
    let joined = if let Some(rest) = decoded.strip_prefix('/') {
        rest.to_string()
    } else {
        let dir = archive_dir(doc_path);
        if dir.is_empty() {
            decoded.to_string()
        } else {
            format!("{dir}/{decoded}")
        }
    };
    let normalized = normalize_archive_path(&joined);
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

/// Relative archive path from `from_dir` to `to` (e.g. `../../img/p.png`).
pub fn relative_archive_path(from_dir: &str, to: &str) -> String {
    let from: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    let dest: Vec<&str> = to.split('/').filter(|s| !s.is_empty()).collect();
    let mut common = 0;
    while common < from.len() && common < dest.len() && from[common] == dest[common] {
        common += 1;
    }
    let mut out: Vec<&str> = vec![".."; from.len() - common];
    out.extend_from_slice(&dest[common..]);
    if out.is_empty() {
        ".".to_string()
    } else {
        out.join("/")
    }
}

// ---------------------------------------------------------------------------
// Small HTML/XML helpers (string scanning is deliberate: EPUB HTML is often
// not well-formed XML, and rewriting must preserve everything else byte-exact)
// ---------------------------------------------------------------------------

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi) = s[i + 1..].find(';') {
                let ent = &s[i + 1..i + 1 + semi];
                let decoded: Option<String> = match ent {
                    "amp" => Some("&".to_string()),
                    "lt" => Some("<".to_string()),
                    "gt" => Some(">".to_string()),
                    "quot" => Some("\"".to_string()),
                    "apos" => Some("'".to_string()),
                    _ => {
                        if let Some(hex) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).map(|c| c.to_string())
                        } else if let Some(dec) = ent.strip_prefix('#') {
                            dec.parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
                        } else {
                            None
                        }
                    }
                };
                if let Some(d) = decoded {
                    out.push_str(&d);
                    i = i + 1 + semi + 1;
                    continue;
                }
            }
        }
        // Push one full UTF-8 char.
        let ch_len = utf8_len(bytes[i]);
        let end = (i + ch_len).min(bytes.len());
        out.push_str(&s[i..end]);
        i = end;
    }
    out
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >= 0xF0 {
        4
    } else if first >= 0xE0 {
        3
    } else {
        2
    }
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn find_ci(haystack: &[u8], needle: &str, from: usize) -> Option<usize> {
    let needle = needle.as_bytes();
    if needle.is_empty() || haystack.len() < needle.len() || from > haystack.len() - needle.len() {
        return None;
    }
    let start = from;
    // Naive search: documents are small and this runs per tag.
    let mut i = start;
    while i + needle.len() <= haystack.len() {
        if haystack[i..i + needle.len()]
            .iter()
            .zip(needle)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// If bytes at `lt` start `<name` (optionally namespace-prefixed, e.g.
/// `<svg:image` matches "image") with a proper tag-name boundary,
/// returns the index just past the full name token.
fn tag_name_end(bytes: &[u8], lt: usize, name: &str) -> Option<usize> {
    if bytes.get(lt) != Some(&b'<') {
        return None;
    }
    let start = lt + 1;
    let mut end = start;
    while end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'-' | b'_' | b':'))
    {
        end += 1;
    }
    if end == start {
        return None;
    }
    let token = &bytes[start..end];
    let local = match token.iter().rposition(|b| *b == b':') {
        Some(p) => &token[p + 1..],
        None => token,
    };
    if local.len() != name.len()
        || !local
            .iter()
            .zip(name.as_bytes())
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
    {
        return None;
    }
    match bytes.get(end) {
        None => Some(end),
        Some(b) if b.is_ascii_whitespace() || *b == b'>' || *b == b'/' => Some(end),
        _ => None,
    }
}

fn starts_with_ci(bytes: &[u8], at: usize, needle: &str) -> bool {
    let n = needle.as_bytes();
    at + n.len() <= bytes.len()
        && bytes[at..at + n.len()]
            .iter()
            .zip(n)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// If bytes at `lt` start a comment / CDATA / doctype / processing
/// instruction, returns the index just past it (contents are never
/// scanned for tags).
fn special_skip_end(bytes: &[u8], lt: usize) -> Option<usize> {
    if starts_with_ci(bytes, lt, "<!--") {
        find_ci(bytes, "-->", lt + 4).map(|e| e + 3)
    } else if starts_with_ci(bytes, lt, "<![CDATA[") {
        find_ci(bytes, "]]>", lt + 9).map(|e| e + 3)
    } else if starts_with_ci(bytes, lt, "<!") || starts_with_ci(bytes, lt, "<?") {
        find_tag_end(bytes, lt).map(|e| e + 1)
    } else {
        None
    }
}

/// Find the next `<name` start-tag at/after `from`; returns its `<` index.
/// Comments/CDATA/doctype/PIs are skipped (matching `collect_tags`).
fn find_tag_start(bytes: &[u8], from: usize, name: &str) -> Option<usize> {
    let mut pos = from;
    while pos < bytes.len() {
        let Some(lt) = bytes[pos..]
            .iter()
            .position(|b| *b == b'<')
            .map(|p| p + pos)
        else {
            return None;
        };
        if let Some(end) = special_skip_end(bytes, lt) {
            pos = end;
            continue;
        }
        if tag_name_end(bytes, lt, name).is_some() {
            return Some(lt);
        }
        pos = lt + 1;
    }
    None
}

/// Index of the `>` closing the tag that starts before `from`, honoring
/// quoted attribute values.
fn find_tag_end(bytes: &[u8], from: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    let mut i = from;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

/// Parse attributes of one tag's text (`<name attr="v" ...>`), keys lowercased,
/// values entity-decoded.
fn parse_attrs(tag_text: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    let chars: Vec<char> = tag_text.chars().collect();
    let mut i = 0usize;
    // Skip '<' and the tag name.
    if i < chars.len() && chars[i] == '<' {
        i += 1;
    }
    while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '-' | '_' | ':')) {
        i += 1;
    }
    while i < chars.len() {
        while i < chars.len() && (chars[i].is_whitespace() || chars[i] == '/') {
            i += 1;
        }
        if i >= chars.len() || chars[i] == '>' {
            break;
        }
        let name_start = i;
        while i < chars.len()
            && !chars[i].is_whitespace()
            && chars[i] != '='
            && chars[i] != '>'
            && chars[i] != '/'
        {
            i += 1;
        }
        let name: String = chars[name_start..i].iter().collect::<String>().to_ascii_lowercase();
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < chars.len() && chars[i] == '=' {
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
                let q = chars[i];
                i += 1;
                let vstart = i;
                while i < chars.len() && chars[i] != q {
                    i += 1;
                }
                value = chars[vstart..i].iter().collect();
                if i < chars.len() {
                    i += 1;
                }
            } else {
                let vstart = i;
                while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '>' {
                    i += 1;
                }
                value = chars[vstart..i].iter().collect();
            }
        }
        if !name.is_empty() {
            attrs.insert(name, decode_entities(&value));
        }
    }
    attrs
}

/// All start tags named `name` in `text`: (start, end_exclusive, attrs).
/// Comments/CDATA/doctype/PIs are skipped so commented-out tags in an
/// OPF or XHTML never register.
fn collect_tags(text: &str, name: &str) -> Vec<(usize, usize, HashMap<String, String>)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let Some(lt) = bytes[pos..]
            .iter()
            .position(|b| *b == b'<')
            .map(|p| p + pos)
        else {
            break;
        };
        if let Some(end) = special_skip_end(bytes, lt) {
            pos = end;
            continue;
        }
        if tag_name_end(bytes, lt, name).is_some() {
            let Some(gt) = find_tag_end(bytes, lt) else {
                break;
            };
            out.push((lt, gt + 1, parse_attrs(&text[lt..=gt])));
            pos = gt + 1;
        } else {
            pos = lt + 1;
        }
    }
    out
}

fn figcaption_text(html: &str, img_start: usize) -> String {
    let bytes = html.as_bytes();
    // Last <figure opening before the image, not closed before it.
    let mut figure_start: Option<usize> = None;
    let mut pos = 0;
    while let Some(p) = find_tag_start(bytes, pos, "figure") {
        if p >= img_start {
            break;
        }
        figure_start = Some(p);
        pos = p + 7;
    }
    let Some(fs) = figure_start else {
        return String::new();
    };
    if let Some(close) = find_ci(bytes, "</figure", fs) {
        if close < img_start {
            return String::new();
        }
    }
    let Some(cs) = find_tag_start(bytes, fs, "figcaption") else {
        return String::new();
    };
    let Some(gt) = find_tag_end(bytes, cs) else {
        return String::new();
    };
    let Some(close) = find_ci(bytes, "</figcaption", gt + 1) else {
        return String::new();
    };
    collapse_ws(&decode_entities(&strip_tags(&html[gt + 1..close])))
}

/// One image occurrence found in a document.
#[derive(Debug, Clone)]
pub(crate) struct RawOccurrence {
    /// Byte span in the document to replace when rewriting.
    pub start: usize,
    pub end: usize,
    pub alt: String,
    /// Resolved archive path (None for external sources).
    pub resolved: Option<String>,
}

/// True when an `<svg>` segment contains drawing elements beyond a
/// single image (text, paths, shapes, extra images, gradients...):
/// such an SVG is not a single-image wrapper and must never be
/// collapsed to a placeholder or identity-stamped as one image.
fn svg_segment_has_other_drawing(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let Some(lt) = bytes[pos..]
            .iter()
            .position(|b| *b == b'<')
            .map(|p| p + pos)
        else {
            break;
        };
        if let Some(end) = special_skip_end(bytes, lt) {
            pos = end;
            continue;
        }
        if bytes.get(lt + 1) == Some(&b'/') {
            pos = lt + 2;
            continue;
        }
        let start = lt + 1;
        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'-' | b'_' | b':'))
        {
            end += 1;
        }
        if end == start {
            pos = lt + 1;
            continue;
        }
        let token = &segment[start..end];
        let local = match token.rfind(':') {
            Some(p) => &token[p + 1..],
            None => token,
        }
        .to_ascii_lowercase();
        if !matches!(
            local.as_str(),
            "svg" | "image" | "title" | "desc" | "metadata" | "a" | "g"
        ) {
            return true;
        }
        pos = end;
    }
    false
}

/// Scan a document for `<img>` tags and single-image `<svg>` wrappers, in
/// document order. Comments, CDATA, doctype/PIs, and `<script>`/`<style>`
/// contents are skipped.
pub(crate) fn scan_html_occurrences(html: &str, doc_path: &str) -> Vec<RawOccurrence> {
    let bytes = html.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let Some(lt) = bytes[pos..].iter().position(|b| *b == b'<').map(|p| p + pos) else {
            break;
        };
        if let Some(end) = special_skip_end(bytes, lt) {
            pos = end;
            continue;
        }
        let rawtext_close = if tag_name_end(bytes, lt, "script").is_some() {
            Some("</script")
        } else if tag_name_end(bytes, lt, "style").is_some() {
            Some("</style")
        } else {
            None
        };
        if let Some(close_name) = rawtext_close {
            let end = find_tag_end(bytes, lt)
                .and_then(|gt| find_ci(bytes, close_name, gt + 1))
                .and_then(|c| find_tag_end(bytes, c));
            match end {
                Some(gt) => {
                    pos = gt + 1;
                    continue;
                }
                None => break,
            }
        }
        if tag_name_end(bytes, lt, "img").is_some() {
            let Some(gt) = find_tag_end(bytes, lt) else {
                break;
            };
            let attrs = parse_attrs(&html[lt..=gt]);
            let src_raw = attrs
                .get("src")
                .or_else(|| attrs.get("href"))
                .cloned()
                .unwrap_or_default();
            let caption = figcaption_text(html, lt);
            let alt = if !caption.is_empty() {
                caption
            } else {
                attrs
                    .get("alt")
                    .or_else(|| attrs.get("title"))
                    .cloned()
                    .unwrap_or_default()
            };
            let alt = collapse_ws(&alt);
            out.push(RawOccurrence {
                start: lt,
                end: gt + 1,
                resolved: resolve_src(doc_path, &src_raw),
                alt,
            });
            pos = gt + 1;
        } else if let Some(name_end) = tag_name_end(bytes, lt, "svg") {
            let Some(gt) = find_tag_end(bytes, lt) else {
                break;
            };
            if gt > lt && bytes[gt - 1] == b'/' {
                // Self-closing <svg/>: no image inside; keep scanning.
                pos = gt + 1;
                continue;
            }
            let token = &html[lt + 1..name_end];
            let close_needle = format!("</{token}");
            let end = find_ci(bytes, &close_needle, gt + 1)
                .and_then(|c| find_tag_end(bytes, c))
                .map(|e| e + 1);
            let Some(end) = end else {
                // Unclosed <svg>: step over its opening tag and keep
                // scanning the rest of the document (don't break).
                pos = gt + 1;
                continue;
            };
            let segment = &html[lt..end];
            // Count <image> start tags in the segment.
            let image_tags = collect_tags(segment, "image");
            if image_tags.len() == 1 && !svg_segment_has_other_drawing(segment) {
                let (_, _, attrs) = &image_tags[0];
                let src_raw = attrs
                    .get("href")
                    .or_else(|| attrs.get("xlink:href"))
                    .or_else(|| attrs.get("src"))
                    .cloned()
                    .unwrap_or_default();
                let mut alt = attrs
                    .get("alt")
                    .or_else(|| attrs.get("title"))
                    .cloned()
                    .unwrap_or_default();
                if alt.is_empty() {
                    // <svg><title>…</title> as the label.
                    if let Some(ts) = find_tag_start(segment.as_bytes(), 0, "title") {
                        if let Some(tgt) = find_tag_end(segment.as_bytes(), ts) {
                            if let Some(tc) = find_ci(segment.as_bytes(), "</title", tgt + 1) {
                                alt = collapse_ws(&decode_entities(&strip_tags(
                                    &segment[tgt + 1..tc],
                                )));
                            }
                        }
                    }
                }
                if alt.is_empty() {
                    alt = figcaption_text(html, lt);
                }
                out.push(RawOccurrence {
                    start: lt,
                    end,
                    resolved: resolve_src(doc_path, &src_raw),
                    alt: collapse_ws(&alt),
                });
            }
            pos = end;
        } else {
            pos = lt + 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Intrinsic image dimensions from headers (no decoding)
// ---------------------------------------------------------------------------

/// Intrinsic `(width, height)` of PNG/JPEG/GIF/WebP/BMP bytes, if parseable.
pub fn image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    // PNG
    if bytes.len() >= 24
        && bytes[0..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
        && &bytes[12..16] == b"IHDR"
    {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return non_zero(w, h);
    }
    // GIF
    if bytes.len() >= 10 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a") {
        let w = u16::from_le_bytes(bytes[6..8].try_into().ok()?) as u32;
        let h = u16::from_le_bytes(bytes[8..10].try_into().ok()?) as u32;
        return non_zero(w, h);
    }
    // BMP
    if bytes.len() >= 26 && &bytes[0..2] == b"BM" {
        let w = i32::from_le_bytes(bytes[18..22].try_into().ok()?);
        let h = i32::from_le_bytes(bytes[22..26].try_into().ok()?);
        return non_zero(w.unsigned_abs(), h.unsigned_abs());
    }
    // JPEG: walk segments to a Start-Of-Frame.
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2usize;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            // Standalone markers (no length field): TEM, RST0-7, SOI, EOI.
            if marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
                i += 2;
                continue;
            }
            let len = u16::from_be_bytes(bytes[i + 2..i + 4].try_into().ok()?) as usize;
            if len < 2 {
                return None;
            }
            let is_sof = matches!(
                marker,
                0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF
            );
            if is_sof && len >= 7 && i + 9 <= bytes.len() {
                // length(2) precision(1) height(2) width(2)
                let h = u16::from_be_bytes(bytes[i + 5..i + 7].try_into().ok()?) as u32;
                let w = u16::from_be_bytes(bytes[i + 7..i + 9].try_into().ok()?) as u32;
                return non_zero(w, h);
            }
            i += 2 + len;
        }
        return None;
    }
    // WebP (sub-format branches check their own minimum lengths)
    if bytes.len() >= 21 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        match &bytes[12..16] {
            b"VP8X" => {
                if bytes.len() < 30 {
                    return None;
                }
                let w = (bytes[24] as u32)
                    | ((bytes[25] as u32) << 8)
                    | ((bytes[26] as u32) << 16);
                let h = (bytes[27] as u32)
                    | ((bytes[28] as u32) << 8)
                    | ((bytes[29] as u32) << 16);
                return non_zero(w + 1, h + 1);
            }
            b"VP8 " => {
                if bytes.len() < 30 {
                    return None;
                }
                let w = u16::from_le_bytes(bytes[26..28].try_into().ok()?) as u32 & 0x3FFF;
                let h = u16::from_le_bytes(bytes[28..30].try_into().ok()?) as u32 & 0x3FFF;
                return non_zero(w, h);
            }
            b"VP8L" => {
                if bytes.len() < 25 {
                    return None;
                }
                let v = u32::from_le_bytes(bytes[21..25].try_into().ok()?);
                return non_zero((v & 0x3FFF) + 1, ((v >> 14) & 0x3FFF) + 1);
            }
            _ => return None,
        }
    }
    None
}

fn non_zero(w: u32, h: u32) -> Option<(u32, u32)> {
    if w == 0 || h == 0 {
        None
    } else {
        Some((w, h))
    }
}

/// Intrinsic size of an SVG document from `viewBox` or numeric
/// width/height attributes on `<svg>`.
pub fn svg_dimensions(text: &str) -> Option<(u32, u32)> {
    for (start, _end, attrs) in collect_tags(text, "svg") {
        let _ = start;
        if let Some(vb) = attrs.get("viewbox") {
            let nums: Vec<f64> = vb
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse().ok())
                .collect();
            if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                return non_zero(nums[2].round() as u32, nums[3].round() as u32);
            }
        }
        let parse_dim = |key: &str| -> Option<u32> {
            let v = attrs.get(key)?;
            let v = v.trim().trim_end_matches("px");
            let n: f64 = v.parse().ok()?;
            if n > 0.0 {
                Some(n.round() as u32)
            } else {
                None
            }
        };
        if let (Some(w), Some(h)) = (parse_dim("width"), parse_dim("height")) {
            return non_zero(w, h);
        }
    }
    None
}

fn read_entry<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> Option<Vec<u8>> {
    let mut entry = zip.by_name(name).ok()?;
    let mut buf = Vec::new();
    entry.read_to_end(&mut buf).ok()?;
    Some(buf)
}

/// Read an entry only if its decompressed size fits `max` (enforced on
/// actually-read bytes, not the header claim, via `take(max + 1)`).
fn read_entry_capped<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
    max: u64,
) -> Option<Vec<u8>> {
    let mut entry = zip.by_name(name).ok()?;
    let mut buf = Vec::new();
    entry.by_ref().take(max + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > max {
        return None;
    }
    Some(buf)
}

/// First `limit` decompressed bytes of an entry (image dimension
/// sniffing never needs more; avoids loading a huge image entry just
/// to read its header).
fn read_entry_prefix<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
    limit: u64,
) -> Option<Vec<u8>> {
    let mut entry = zip.by_name(name).ok()?;
    let mut buf = Vec::new();
    entry.by_ref().take(limit).read_to_end(&mut buf).ok()?;
    Some(buf)
}

fn entry_dimensions<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    archive_path: &str,
    cache: &mut HashMap<String, Option<(u32, u32)>>,
) -> Option<(u32, u32)> {
    if let Some(hit) = cache.get(archive_path) {
        return *hit;
    }
    let bytes = read_entry_prefix(zip, archive_path, MAX_SCAN_IMAGE_HEADER_BYTES);
    let dims = bytes.as_deref().and_then(|b| {
        let parsed = image_dimensions(b);
        parsed.or_else(|| {
            if archive_path.to_ascii_lowercase().ends_with(".svg") {
                svg_dimensions(&String::from_utf8_lossy(b))
            } else {
                None
            }
        })
    });
    cache.insert(archive_path.to_string(), dims);
    dims
}

/// Hostile-EPUB containment for the catalog scan (mirrors the engine
/// preflight limits; the scan can run before `Engine::open` validates).
const MAX_SCAN_EPUB_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_SCAN_ENTRIES: usize = 20_000;
const MAX_SCAN_CONTAINER_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SCAN_OPF_BYTES: u64 = 16 * 1024 * 1024;
const MAX_SCAN_TEXT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_SCAN_IMAGE_HEADER_BYTES: u64 = 1024 * 1024;

/// Scan `epub_path` and build the companion catalog for `settings`
/// (qualifying = intrinsic size ≥ min size, not external, not the cover
/// when `keep_cover`). Book id is over the raw file bytes.
pub fn scan_epub(epub_path: &Path, settings: &CompanionSettings) -> anyhow::Result<EpubCatalog> {
    use anyhow::Context;
    let file_len = std::fs::metadata(epub_path)
        .with_context(|| format!("reading {}", epub_path.display()))?
        .len();
    if file_len > MAX_SCAN_EPUB_BYTES {
        anyhow::bail!(
            "EPUB is too large to scan for companion images ({} bytes)",
            file_len
        );
    }
    let bytes = std::fs::read(epub_path)
        .with_context(|| format!("reading {}", epub_path.display()))?;
    let book_id = xtc_core::companion::book_id_for_bytes(&bytes);
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes))
        .with_context(|| format!("opening EPUB archive {}", epub_path.display()))?;
    if zip.len() > MAX_SCAN_ENTRIES {
        anyhow::bail!(
            "EPUB has too many entries to scan for companion images ({} entries)",
            zip.len()
        );
    }

    // OPF path from container.xml (first rootfile).
    let mut opf_path = String::new();
    if let Some(container) =
        read_entry_capped(&mut zip, "META-INF/container.xml", MAX_SCAN_CONTAINER_BYTES)
    {
        let text = String::from_utf8_lossy(&container);
        for (_, _, attrs) in collect_tags(&text, "rootfile") {
            if let Some(fp) = attrs.get("full-path") {
                opf_path = normalize_archive_path(&percent_decode(fp));
                break;
            }
        }
    }
    if opf_path.is_empty() {
        anyhow::bail!("EPUB has no package document (META-INF/container.xml)");
    }
    let opf_text = read_entry_capped(&mut zip, &opf_path, MAX_SCAN_OPF_BYTES)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .with_context(|| format!("reading package document {opf_path}"))?;

    // Manifest: id -> resolved archive path (+ properties).
    let mut manifest: HashMap<String, String> = HashMap::new();
    let mut cover_path: Option<String> = None;
    for (_, _, attrs) in collect_tags(&opf_text, "item") {
        let (Some(id), Some(href)) = (attrs.get("id"), attrs.get("href")) else {
            continue;
        };
        let Some(resolved) = resolve_src(&opf_path, href) else {
            continue;
        };
        if attrs
            .get("properties")
            .is_some_and(|p| p.split_whitespace().any(|t| t == "cover-image"))
            && cover_path.is_none()
        {
            cover_path = Some(resolved.clone());
        }
        manifest.insert(id.clone(), resolved);
    }
    // EPUB2-style <meta name="cover" content="ID"/>.
    if cover_path.is_none() {
        for (_, _, attrs) in collect_tags(&opf_text, "meta") {
            if attrs.get("name").is_some_and(|n| n == "cover") {
                if let Some(id) = attrs.get("content") {
                    cover_path = manifest.get(id).cloned();
                }
                break;
            }
        }
    }
    // Guide cover: an image href, or a document whose first image is it.
    // Always scanned (even when cover_path was already set by meta/
    // properties): the guide document still drives cover-doc detection
    // below. Only overwriting cover_path itself is gated.
    let mut cover_doc_path: Option<String> = None;
    for (_, _, attrs) in collect_tags(&opf_text, "reference") {
        if attrs.get("type").is_some_and(|t| t == "cover") {
            if let Some(href) = attrs.get("href") {
                let target = strip_fragment_query(href);
                if let Some(resolved) = resolve_src(&opf_path, target) {
                    if is_image_path(&resolved) {
                        if cover_path.is_none() {
                            cover_path = Some(resolved);
                        }
                    } else if cover_doc_path.is_none() {
                        cover_doc_path = Some(resolved);
                    }
                }
            }
            break;
        }
    }

    // Spine order (paths + ids in parallel; ids drive cover-doc
    // detection below, mirroring crengine's epubfmt cover logic).
    let mut spine_paths: Vec<String> = Vec::new();
    let mut spine_ids: Vec<String> = Vec::new();
    for (_, _, attrs) in collect_tags(&opf_text, "itemref") {
        if let Some(idref) = attrs.get("idref") {
            if let Some(p) = manifest.get(idref) {
                spine_paths.push(p.clone());
                spine_ids.push(idref.clone());
            }
        }
    }
    if spine_paths.is_empty() {
        // Fallback: manifest XHTML items in manifest order is not knowable
        // from the map; use any XHTML-ish entries present in the archive
        // sorted by name (better than nothing for malformed OPFs).
        let mut fallback: Vec<String> = zip
            .file_names()
            .map(|n| n.to_string())
            .filter(|n| {
                let l = n.to_ascii_lowercase();
                l.ends_with(".xhtml") || l.ends_with(".html") || l.ends_with(".htm")
            })
            .collect();
        fallback.sort();
        spine_paths = fallback;
    }

    // Guide-cover document: its first image occurrence is the cover.
    if cover_path.is_none() {
        if let Some(doc) = &cover_doc_path {
            if let Some(doc_bytes) = read_entry_capped(&mut zip, doc, MAX_SCAN_TEXT_BYTES) {
                let text = String::from_utf8_lossy(&doc_bytes);
                for occ in scan_html_occurrences(&text, doc) {
                    if let Some(resolved) = occ.resolved {
                        cover_path = Some(resolved);
                        break;
                    }
                }
            }
        }
    }

    // Spine documents crengine consumes as cover material and never
    // paginates as content (epubfmt.cpp: guide-cover reference, else
    // spine id == "cover", else a cover/titlepage-related id among the
    // first three spine items, extended over consecutive cover-related
    // ids within the first five). Images in those documents — other
    // than the cover image itself, which the generated cover page can
    // stamp when keep_cover is off — are never rendered, so they must
    // not consume companion ids (Sapiens title.jpg wasted id 1 and
    // shifted every stamped payload by one).
    let cover_doc_paths: HashSet<String> = {
        let ids_aligned = spine_ids.len() == spine_paths.len();
        let is_cover_related = |id: &str| {
            let l = id.to_ascii_lowercase();
            l.contains("cover") || l.contains("titlepage")
        };
        let mut cover_start: Option<usize> = None;
        if let Some(doc) = &cover_doc_path {
            cover_start = spine_paths.iter().position(|p| p == doc);
        }
        if cover_start.is_none() {
            if let Some(cp) = &cover_path {
                cover_start = spine_paths.iter().position(|p| p == cp);
            }
        }
        if cover_start.is_none() && ids_aligned {
            cover_start = spine_ids.iter().position(|id| id == "cover");
        }
        if cover_start.is_none() && ids_aligned {
            cover_start = (0..spine_ids.len().min(3))
                .find(|&j| is_cover_related(&spine_ids[j]));
        }
        match cover_start {
            Some(start) => {
                let mut last = start;
                if ids_aligned {
                    for j in (start + 1)..spine_ids.len().min(5) {
                        if is_cover_related(&spine_ids[j]) {
                            last = j;
                        } else {
                            break;
                        }
                    }
                }
                spine_paths[start..=last].iter().cloned().collect()
            }
            None => HashSet::new(),
        }
    };

    let mut images: Vec<CatalogImage> = Vec::new();
    let mut by_path: HashMap<String, usize> = HashMap::new();
    // Every paginated image takes a number BEFORE any settings-dependent
    // filter, so changing settings never moves a number to another picture.
    let mut numbered: HashSet<String> = HashSet::new();
    let mut dims_cache: HashMap<String, Option<(u32, u32)>> = HashMap::new();
    let mut other_image_paths: Vec<String> = Vec::new();
    let mut other_seen: HashSet<String> = HashSet::new();
    let mut push_other = |p: &str| {
        if other_seen.insert(p.to_string()) {
            other_image_paths.push(p.to_string());
        }
    };
    let min_w = u32::from(settings.min_width);
    let min_h = u32::from(settings.min_height);

    for doc_path in &spine_paths {
        let Some(doc_bytes) = read_entry_capped(&mut zip, doc_path, MAX_SCAN_TEXT_BYTES) else {
            continue;
        };
        let text = String::from_utf8_lossy(&doc_bytes).into_owned();
        for occ in scan_html_occurrences(&text, doc_path) {
            let Some(resolved) = occ.resolved else {
                continue;
            };
            // Cover-consumed documents are never paginated (see above):
            // their non-cover images get no id and no stamp.
            if cover_doc_paths.contains(doc_path)
                && cover_path.as_deref() != Some(resolved.as_str())
            {
                push_other(&resolved);
                continue;
            }
            // Enrich an existing entry's alt from a later occurrence.
            if let Some(&idx) = by_path.get(&resolved) {
                if images[idx].alt.is_empty() && !occ.alt.is_empty() {
                    images[idx].alt = occ.alt.clone();
                }
                continue;
            }
            if !numbered.insert(resolved.clone()) {
                continue;
            }
            let id = numbered.len() as u32;
            let Some((w, h)) = entry_dimensions(&mut zip, &resolved, &mut dims_cache) else {
                push_other(&resolved);
                continue;
            };
            if w < min_w || h < min_h {
                push_other(&resolved);
                continue;
            }
            let is_cover = cover_path.as_deref() == Some(resolved.as_str());
            if settings.keep_cover && is_cover {
                push_other(&resolved);
                continue;
            }
            if id > 9999 {
                push_other(&resolved);
                continue;
            }
            by_path.insert(resolved.clone(), images.len());
            images.push(CatalogImage {
                id,
                archive_path: resolved,
                alt: occ.alt,
                width: w,
                height: h,
            });
        }
    }

    // OPF-only cover: named by meta/properties/guide but never
    // referenced by a spine document. With keep_cover=false it still
    // needs an id so the generated cover page can stamp it (worker
    // cover_match looks it up in the catalog) — appended last with a
    // deterministic id when it meets the min dimensions; otherwise
    // (and always with keep_cover=true) it is recorded as skipped.
    if let Some(cp) = cover_path.clone() {
        if !by_path.contains_key(&cp) {
            // Spine images are all numbered by now, so this is stable too.
            let id = numbered.len() as u32 + 1;
            match entry_dimensions(&mut zip, &cp, &mut dims_cache) {
                Some((w, h))
                    if !settings.keep_cover && w >= min_w && h >= min_h && id <= 9999 =>
                {
                    by_path.insert(cp.clone(), images.len());
                    images.push(CatalogImage {
                        id,
                        archive_path: cp,
                        alt: String::new(),
                        width: w,
                        height: h,
                    });
                }
                _ => push_other(&cp),
            }
        }
    }

    Ok(EpubCatalog {
        book_id,
        images,
        cover_path,
        other_image_paths,
        spine_paths,
        opf_path,
    })
}

fn is_image_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".jpg", ".jpeg", ".png", ".gif", ".webp", ".bmp", ".svg", ".avif"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn xml_escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ---------------------------------------------------------------------------
// CodeOnlyCompact prepared EPUB
// ---------------------------------------------------------------------------

/// Rewrite one spine document: qualifying occurrences become placeholder
/// `<img>` tags; a `!important` stylesheet rule is injected into `<head>`.
/// Returns the rewritten document (unchanged when nothing qualified).
pub fn rewrite_html_for_compact(
    html: &str,
    doc_path: &str,
    catalog: &EpubCatalog,
    settings: &CompanionSettings,
    dpi: u16,
) -> String {
    let occs = scan_html_occurrences(html, doc_path);
    let scale = settings.scale();
    // Placeholder sizes are authored in CSS px, which crengine scales
    // by dpi/96 — convert the target device sizes down so the laid-out
    // box is actually compact_height() device pixels tall.
    let (style_width, width_attr) = match settings.compact_style {
        CompactStyle::MinimalCard => ("100%".to_string(), "100%".to_string()),
        CompactStyle::BareSquare => {
            let css_w = css_px_for_device(badge_size(scale) as i32, dpi);
            (format!("{css_w}px"), css_w.to_string())
        }
    };
    let box_h = css_px_for_device(compact_height(settings.compact_style, scale), dpi);

    let mut out = String::with_capacity(html.len());
    let mut cursor = 0usize;
    let mut replaced = false;
    for occ in &occs {
        let Some(resolved) = &occ.resolved else {
            continue;
        };
        let Some(img) = catalog.by_archive_path(resolved) else {
            continue;
        };
        out.push_str(&html[cursor..occ.start]);
        let rel = relative_archive_path(archive_dir(doc_path), &placeholder_archive_path(img.id));
        out.push_str(&format!(
            "<img class=\"xtcimg-ph\" src=\"{}\" alt=\"{}\" width=\"{}\" height=\"{}\" \
             style=\"width:{} !important;height:{}px !important;display:block !important;margin:0 auto !important;vertical-align:top !important;line-height:0 !important;font-size:0 !important;\"/>",
            rel,
            xml_escape_attr(&img.alt),
            width_attr,
            box_h,
            style_width,
            box_h,
        ));
        cursor = occ.end;
        replaced = true;
    }
    if !replaced {
        return html.to_string();
    }
    out.push_str(&html[cursor..]);

    // Inject the belt-and-braces stylesheet rule (inline !important should
    // already win; this also covers author rules crengine may rank above
    // inline non-important declarations).
    let css = format!(
        "<style>img.xtcimg-ph{{width:{} !important;height:{}px !important;display:block !important;margin:0 auto !important;vertical-align:top !important;line-height:0 !important;font-size:0 !important;}}</style>",
        style_width, box_h
    );
    let lower_bytes = out.as_bytes();
    // First non-self-closing <head> (find_tag_start already skips
    // comments/CDATA/PIs); self-closing <head/> is not an insertion
    // point. Fall back to <html>, then document start.
    let find_open_end = |name: &str| -> Option<usize> {
        let mut from = 0usize;
        while let Some(s) = find_tag_start(lower_bytes, from, name) {
            match find_tag_end(lower_bytes, s) {
                Some(gt) if !(gt > s && lower_bytes[gt - 1] == b'/') => return Some(gt + 1),
                Some(gt) => from = gt + 1,
                None => return None,
            }
        }
        None
    };
    let insert_at = find_open_end("head")
        .or_else(|| find_open_end("html"))
        .unwrap_or(0);
    out.insert_str(insert_at, &css);
    out
}

/// A prepared (rewritten) EPUB held in a temp file for the engine's
/// lifetime. Dropping it deletes the temp file. The handle is closed
/// (`TempPath`, not `NamedTempFile`): on Windows crengine cannot reopen
/// a path whose writer handle is still held open.
pub struct PreparedEpub {
    _temp: tempfile::TempPath,
    path: PathBuf,
}

impl PreparedEpub {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Find the OPF manifest close tag (`</manifest>` or `</<prefix>:manifest>`),
/// returning (byte index of its `<`, prefix including ':' or "").
fn find_manifest_close(text: &str) -> Option<(usize, String)> {
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    while pos < bytes.len() {
        let Some(lt) = find_ci(bytes, "</", pos) else {
            return None;
        };
        let start = lt + 2;
        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'-' | b'_' | b':'))
        {
            end += 1;
        }
        if end > start {
            let token = &text[start..end];
            let (prefix, local) = match token.rfind(':') {
                Some(p) => (&token[..=p], &token[p + 1..]),
                None => ("", token),
            };
            if local.eq_ignore_ascii_case("manifest") {
                return Some((lt, prefix.to_string()));
            }
        }
        pos = if end > start { end } else { lt + 2 };
    }
    None
}

/// Build the CodeOnlyCompact temp EPUB: every original entry verbatim,
/// spine documents rewritten with placeholders, placeholder PNG entries
/// added, and OPF manifest items for them. `catalog` must come from
/// `scan_epub` with the same `settings`.
pub fn prepare_compact_epub(
    source: &Path,
    catalog: EpubCatalog,
    settings: &CompanionSettings,
    dpi: u16,
) -> anyhow::Result<PreparedEpub> {
    prepare_compact_epub_limited(
        source,
        catalog,
        settings,
        dpi,
        crate::engine::MAX_EPUB_ENTRY_BYTES,
    )
}

/// [`prepare_compact_epub`] with an explicit per-entry decompressed cap
/// (the worker validates the archive first via
/// `engine::validate_epub_archive`; this bound keeps a lying ZIP header
/// from forcing an unbounded allocation even if that check is bypassed).
pub(crate) fn prepare_compact_epub_limited(
    source: &Path,
    catalog: EpubCatalog,
    settings: &CompanionSettings,
    dpi: u16,
    max_entry_bytes: u64,
) -> anyhow::Result<PreparedEpub> {
    use anyhow::Context;
    let spine: HashSet<&str> = catalog.spine_paths.iter().map(|s| s.as_str()).collect();
    let source_file = std::fs::File::open(source)
        .with_context(|| format!("reading {}", source.display()))?;
    let mut zip = zip::ZipArchive::new(source_file)
        .with_context(|| format!("opening EPUB archive {}", source.display()))?;

    let mut temp = tempfile::Builder::new()
        .prefix("xtc-companion-")
        .suffix(".epub")
        .tempfile()
        .context("creating prepared EPUB temp file")?;
    let path = temp.path().to_path_buf();

    let opf_dir = archive_dir(&catalog.opf_path).to_string();
    // Namespace prefix of the OPF's manifest close tag (e.g. "opf:"),
    // reused on injected items; "" for unprefixed OPFs.
    let item_prefix = read_entry_capped(&mut zip, &catalog.opf_path, MAX_SCAN_OPF_BYTES)
        .map(|b| {
            find_manifest_close(&String::from_utf8_lossy(&b))
                .map(|(_, p)| p)
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let manifest_items: String = catalog
        .images
        .iter()
        .map(|img| {
            format!(
                "<{item_prefix}item id=\"xtcimg-ph{:04}\" href=\"{}\" media-type=\"image/png\"/>",
                img.id,
                relative_archive_path(&opf_dir, &placeholder_archive_path(img.id))
            )
        })
        .collect::<Vec<_>>()
        .join("");

    {
        let mut writer = zip::ZipWriter::new(temp.as_file_mut());
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for idx in 0..zip.len() {
            let (name, bytes) = {
                let mut entry = zip.by_index(idx).context("reading EPUB entry")?;
                let name = entry.name().to_string();
                let declared = entry.size();
                if declared > max_entry_bytes {
                    anyhow::bail!(
                        "EPUB entry '{name}' is {declared} bytes, exceeding the \
                         {max_entry_bytes}-byte limit"
                    );
                }
                let mut buf = Vec::with_capacity((declared as usize).min(4 * 1024 * 1024));
                entry
                    .by_ref()
                    .take(max_entry_bytes + 1)
                    .read_to_end(&mut buf)
                    .context("reading EPUB entry")?;
                if buf.len() as u64 > max_entry_bytes {
                    anyhow::bail!(
                        "EPUB entry '{name}' decompresses beyond {max_entry_bytes} bytes"
                    );
                }
                (name, buf)
            };
            let is_mimetype = name == "mimetype";
            let options = if is_mimetype { stored } else { deflated };
            let out_bytes: Vec<u8> = if spine.contains(name.as_str())
                && name != catalog.opf_path
            {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                rewrite_html_for_compact(&text, &name, &catalog, settings, dpi).into_bytes()
            } else if name == catalog.opf_path {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                match find_manifest_close(&text) {
                    Some((pos, _)) => {
                        let mut t = text.clone();
                        t.insert_str(pos, &manifest_items);
                        t.into_bytes()
                    }
                    None => bytes,
                }
            } else {
                bytes
            };
            writer
                .start_file(&name, options)
                .with_context(|| format!("writing entry {name}"))?;
            writer
                .write_all(&out_bytes)
                .with_context(|| format!("writing entry {name}"))?;
        }
        for img in &catalog.images {
            let name = placeholder_archive_path(img.id);
            writer
                .start_file(&name, deflated)
                .with_context(|| format!("writing entry {name}"))?;
            writer
                .write_all(PLACEHOLDER_PNG)
                .with_context(|| format!("writing entry {name}"))?;
        }
        writer.finish().context("finishing prepared EPUB")?;
    }
    temp.as_file().sync_all().ok();
    // Close the handle before anyone opens the path (Windows sharing).
    let temp = temp.into_temp_path();

    Ok(PreparedEpub { _temp: temp, path })
}

// ---------------------------------------------------------------------------
// .xtcimg sidecar
// ---------------------------------------------------------------------------

/// Sidecar path for an exported book destination:
/// `<book_stem>.xtcimg` next to the `.xtc`/`.xtch`/`.xtcz`.
pub fn sidecar_path_for(book_dest: &Path) -> PathBuf {
    book_dest.with_extension("xtcimg")
}

fn image_extension(archive_path: &str, bytes: &[u8]) -> String {
    if let Some(ext) = Path::new(archive_path).extension() {
        let ext = ext.to_string_lossy().to_ascii_lowercase();
        if !ext.is_empty()
            && ext
                .chars()
                .all(|c| c.is_ascii_alphanumeric() && c.is_ascii())
        {
            return ext;
        }
    }
    // Sniff by magic when the archive name carries no usable extension.
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        "png".to_string()
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "jpg".to_string()
    } else if bytes.starts_with(b"GIF") {
        "gif".to_string()
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp".to_string()
    } else {
        "bin".to_string()
    }
}

/// Build the `.xtcimg` bundle bytes: a `Stored` (uncompressed) ZIP with
/// `manifest.json` first and `img/NNNN.<ext>` verbatim copies of the
/// original EPUB image entries. `book_id` is the payload's 6-digit string.
pub fn build_xtcimg_bytes(
    epub_path: &Path,
    book_id: &str,
    title: &str,
    author: &str,
    records: &[CompanionImageRecord],
) -> Result<Vec<u8>, String> {
    use serde::Serialize;
    #[derive(Serialize)]
    struct ManifestImage {
        id: u32,
        file: String,
        page: u32,
        chapter: String,
        alt: String,
    }
    #[derive(Serialize)]
    struct Manifest<'a> {
        version: u32,
        book_id: &'a str,
        title: &'a str,
        author: &'a str,
        images: Vec<ManifestImage>,
    }

    let file = std::fs::File::open(epub_path)
        .map_err(|e| format!("reading {}: {e}", epub_path.display()))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| format!("opening {}: {e}", epub_path.display()))?;

    let stored = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));

    let mut manifest_images = Vec::with_capacity(records.len());
    let mut image_payloads: Vec<(String, Vec<u8>)> = Vec::with_capacity(records.len());
    for record in records {
        let bytes = read_entry(&mut zip, &record.archive_path).ok_or_else(|| {
            format!(
                "image {} not found in {}",
                record.archive_path,
                epub_path.display()
            )
        })?;
        let ext = image_extension(&record.archive_path, &bytes);
        let file_name = format!("img/{:04}.{ext}", record.id);
        manifest_images.push(ManifestImage {
            id: record.id,
            file: file_name.clone(),
            page: record.page,
            chapter: record.chapter.clone(),
            alt: record.alt.clone(),
        });
        image_payloads.push((file_name, bytes));
    }

    let manifest = Manifest {
        version: 1,
        book_id,
        title,
        author,
        images: manifest_images,
    };
    let manifest_json =
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    writer
        .start_file("manifest.json", stored)
        .map_err(|e| e.to_string())?;
    writer
        .write_all(manifest_json.as_bytes())
        .map_err(|e| e.to_string())?;
    for (name, bytes) in &image_payloads {
        writer.start_file(name, stored).map_err(|e| e.to_string())?;
        writer.write_all(bytes).map_err(|e| e.to_string())?;
    }
    let cursor = writer.finish().map_err(|e| e.to_string())?;
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use xtc_core::companion::{CompanionMode, CompanionSettings};

    fn fake_png(w: u32, h: u32) -> Vec<u8> {
        let mut b = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        b.extend_from_slice(&13u32.to_be_bytes());
        b.extend_from_slice(b"IHDR");
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&[8, 6, 0, 0, 0]);
        b.extend_from_slice(&[0, 0, 0, 0]);
        b.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D']);
        b
    }

    fn fake_jpeg(w: u16, h: u16) -> Vec<u8> {
        // SOI + SOF0 (len 17: precision, height, width, 3 components...).
        let mut b = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
        b.extend_from_slice(&h.to_be_bytes());
        b.extend_from_slice(&w.to_be_bytes());
        b.extend_from_slice(&[0; 10]);
        b
    }

    fn make_test_epub(dir: &Path) -> (PathBuf, Vec<u8>, Vec<u8>) {
        let big_jpeg = fake_jpeg(800, 600);
        let cover_jpeg = fake_jpeg(1200, 1600);
        let small_png = fake_png(20, 10);
        let second_jpeg = fake_jpeg(640, 480);
        let diagram_svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 900 700"><rect width="900" height="700"/></svg>"#.to_vec();
        let container = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
        let opf = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="BookID">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="BookID">x</dc:identifier><dc:title>T</dc:title><meta name="cover" content="coverimg"/></metadata>
  <manifest>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="coverimg" href="images/cover.jpg" media-type="image/jpeg"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
  </manifest>
  <spine toc="ncx"><itemref idref="ch1"/></spine>
</package>"#;
        let chapter = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Ch1</title></head><body>
<h1>Chapter 1</h1>
<figure><img src="../images/big.jpg" alt="ignored alt"/><figcaption>A &amp; red fox</figcaption></figure>
<p>text <img src="../images/big.jpg" alt=""/> again</p>
<p><img src="../images/small.png" alt="tiny"/></p>
<svg viewBox="0 0 640 480" xmlns="http://www.w3.org/2000/svg"><title>Second chart</title><image width="640" height="480" href="../images/second.jpg"/></svg>
<p><img src="../images/diagram.svg" alt="Diagram"/></p>
<p><img src="../images/cover.jpg" alt="Cover"/></p>
<p><img src="https://example.invalid/external.jpg" alt="External"/></p>
</body></html>"#;
        let path = dir.join("test-book.epub");
        let file = std::fs::File::create(&path).unwrap();
        let mut zw = zip::ZipWriter::new(file);
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("mimetype", stored).unwrap();
        zw.write_all(b"application/epub+zip").unwrap();
        zw.start_file("META-INF/container.xml", deflated).unwrap();
        zw.write_all(container.as_bytes()).unwrap();
        zw.start_file("OEBPS/content.opf", deflated).unwrap();
        zw.write_all(opf.as_bytes()).unwrap();
        zw.start_file("OEBPS/text/ch1.xhtml", deflated).unwrap();
        zw.write_all(chapter.as_bytes()).unwrap();
        zw.start_file("OEBPS/images/big.jpg", deflated).unwrap();
        zw.write_all(&big_jpeg).unwrap();
        zw.start_file("OEBPS/images/second.jpg", deflated).unwrap();
        zw.write_all(&second_jpeg).unwrap();
        zw.start_file("OEBPS/images/small.png", deflated).unwrap();
        zw.write_all(&small_png).unwrap();
        zw.start_file("OEBPS/images/diagram.svg", deflated).unwrap();
        zw.write_all(&diagram_svg).unwrap();
        zw.start_file("OEBPS/images/cover.jpg", deflated).unwrap();
        zw.write_all(&cover_jpeg).unwrap();
        zw.finish().unwrap();
        (path, big_jpeg, second_jpeg)
    }

    fn settings(keep_cover: bool) -> CompanionSettings {
        CompanionSettings {
            mode: CompanionMode::CodeOnlyCompact,
            keep_cover,
            ..CompanionSettings::default()
        }
    }

    #[test]
    fn scan_assigns_ids_dedups_and_skips() {
        let dir = tempfile::tempdir().unwrap();
        let (path, _, _) = make_test_epub(dir.path());
        let catalog = scan_epub(&path, &settings(true)).unwrap();
        assert_eq!(catalog.cover_path.as_deref(), Some("OEBPS/images/cover.jpg"));
        assert_eq!(catalog.spine_paths, vec!["OEBPS/text/ch1.xhtml".to_string()]);
        let got: Vec<(&str, u32)> = catalog
            .images
            .iter()
            .map(|i| (i.archive_path.as_str(), i.id))
            .collect();
        assert_eq!(
            got,
            vec![
                ("OEBPS/images/big.jpg", 1),
                ("OEBPS/images/second.jpg", 3),
                ("OEBPS/images/diagram.svg", 4),
            ],
            "dedup + small skip + cover skip + external skip"
        );
        assert_eq!(catalog.images[0].alt, "A & red fox", "figcaption wins over alt");
        assert_eq!(catalog.images[1].alt, "Second chart", "svg <title> is the label");
        assert_eq!((catalog.images[0].width, catalog.images[0].height), (800, 600));
        let raw = std::fs::read(&path).unwrap();
        assert_eq!(catalog.book_id, xtc_core::companion::book_id_for_bytes(&raw));

        let catalog2 = scan_epub(&path, &settings(false)).unwrap();
        assert_eq!(catalog2.images.len(), 4, "cover joins the catalog when not kept");
        assert_eq!(catalog2.images[3].archive_path, "OEBPS/images/cover.jpg");
        assert_eq!(catalog2.images[3].id, 5);
    }

    #[test]
    fn image_ids_do_not_move_when_settings_change() {
        let dir = tempfile::tempdir().unwrap();
        let (path, _, _) = make_test_epub(dir.path());
        let ids = |min: u16, keep_cover: bool| {
            let st = CompanionSettings {
                min_width: min,
                min_height: min,
                ..settings(keep_cover)
            };
            let catalog = scan_epub(&path, &st).unwrap();
            catalog
                .images
                .into_iter()
                .map(|i| (i.archive_path, i.id))
                .collect::<HashMap<_, _>>()
        };
        let all = ids(0, false);
        for (min, keep_cover) in [(0, true), (160, false), (160, true), (700, true)] {
            let some = ids(min, keep_cover);
            assert!(some.len() < all.len());
            for (path, id) in some {
                assert_eq!(all[&path], id, "{path} moved (min {min}, cover {keep_cover})");
            }
        }
    }

    #[test]
    fn find_in_catalog_matches_authored_srcs() {
        let dir = tempfile::tempdir().unwrap();
        let (path, _, _) = make_test_epub(dir.path());
        let catalog = scan_epub(&path, &settings(true)).unwrap();
        assert_eq!(
            find_in_catalog(&catalog, "../images/big.jpg").map(|i| i.id),
            Some(1)
        );
        assert_eq!(
            find_in_catalog(&catalog, "images/second.jpg").map(|i| i.id),
            Some(3)
        );
        assert_eq!(find_in_catalog(&catalog, "https://x.invalid/big.jpg"), None);
        assert_eq!(find_in_catalog(&catalog, ""), None);
        // Placeholders are resolved by the CodeOnly stamping path only,
        // so an authored image can never borrow another image's id.
        assert_eq!(find_in_catalog(&catalog, "../xtcimg/ph0003.png"), None);
    }

    #[test]
    fn scanner_skips_comments_scripts_styles_and_cdata() {
        let html = "<html><head><style>.x{background:url(fake.jpg)}</style>\
            <script>var s=\"<img src='script.jpg'>\";</script></head><body>\
            <!-- <img src=\"comment.jpg\"> --><![CDATA[<img src=\"cdata.jpg\">]]>\
            <p><img src=\"real.jpg\" alt=\"Real\"></p></body></html>";
        let occs = scan_html_occurrences(html, "OEBPS/ch.xhtml");
        assert_eq!(occs.len(), 1, "only the real img counts: {occs:?}");
        assert_eq!(occs[0].resolved.as_deref(), Some("OEBPS/real.jpg"));
        assert_eq!(occs[0].alt, "Real");
    }

    #[test]
    fn scanner_svg_guards_and_prefixes() {
        // Single-image svg with a title: qualifies.
        let ok = scan_html_occurrences(
            "<svg viewBox=\"0 0 10 10\"><title>T</title><image href=\"a.jpg\"/></svg>",
            "OEBPS/ch.xhtml",
        );
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].resolved.as_deref(), Some("OEBPS/a.jpg"));
        assert_eq!(ok[0].alt, "T");
        // SVG with drawing text alongside the image: not a wrapper.
        let with_text = scan_html_occurrences(
            "<svg><text x=\"1\" y=\"2\">label</text><image href=\"a.jpg\"/></svg>",
            "OEBPS/ch.xhtml",
        );
        assert!(with_text.is_empty(), "svg with <text> must not collapse");
        // Two images: not a single-image wrapper.
        let two = scan_html_occurrences(
            "<svg><image href=\"a.jpg\"/><image href=\"b.jpg\"/></svg>",
            "OEBPS/ch.xhtml",
        );
        assert!(two.is_empty());
        // Namespace-prefixed svg/image still recognized.
        let prefixed = scan_html_occurrences(
            "<svg:svg><svg:image href=\"a.jpg\"/></svg:svg>",
            "OEBPS/ch.xhtml",
        );
        assert_eq!(prefixed.len(), 1);
        assert_eq!(prefixed[0].resolved.as_deref(), Some("OEBPS/a.jpg"));
    }

    #[test]
    fn find_in_catalog_ambiguity_with_skipped_images() {
        let catalog = EpubCatalog {
            book_id: 1,
            images: vec![CatalogImage {
                id: 1,
                archive_path: "ch2/fig.jpg".to_string(),
                alt: String::new(),
                width: 800,
                height: 600,
            }],
            cover_path: None,
            other_image_paths: vec!["ch1/fig.jpg".to_string()],
            spine_paths: vec![],
            opf_path: "content.opf".to_string(),
        };
        // Bare basename: a skipped image shares it -> ambiguous, no stamp.
        assert_eq!(find_in_catalog(&catalog, "fig.jpg"), None);
        // Exact full path: unambiguous.
        assert_eq!(find_in_catalog(&catalog, "ch2/fig.jpg").map(|i| i.id), Some(1));
        assert_eq!(find_in_catalog(&catalog, "../ch2/fig.jpg").map(|i| i.id), Some(1));
    }

    #[test]
    fn cover_consumed_docs_get_no_ids() {
        // Spine docs crengine consumes as cover material (ids containing
        // cover/titlepage at the spine start) are never paginated, so
        // their non-cover images (title.jpg) must not consume ids —
        // otherwise every stamped payload shifts by one (Sapiens IMG 1
        // gap). The cover image itself keeps an id when keep_cover off.
        use std::io::Write as _;
        let dir = tempfile::tempdir().unwrap();
        let container = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
        let opf = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="BookID">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="BookID">x</dc:identifier><dc:title>T</dc:title><meta name="cover" content="coverimg"/></metadata>
  <manifest>
    <item id="Cover" href="text/cover.xhtml" media-type="application/xhtml+xml"/>
    <item id="Titlepage" href="text/title.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="coverimg" href="images/cover.jpg" media-type="image/jpeg"/>
  </manifest>
  <guide><reference type="cover" href="text/cover.xhtml"/></guide>
  <spine toc="ncx"><itemref idref="Cover"/><itemref idref="Titlepage"/><itemref idref="ch1"/></spine>
</package>"#;
        let cover_doc = "<html><body><p><img src=\"../images/cover.jpg\"/></p></body></html>";
        let title_doc = "<html><body><p><img src=\"../images/title.jpg\"/></p></body></html>";
        let ch1_doc = "<html><body><p>text</p><p><img src=\"../images/big.jpg\"/></p></body></html>";
        let ncx = "<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"x\"/></head><docTitle><text>T</text></docTitle><navMap/></ncx>";
        let path = dir.path().join("coverbook.epub");
        let file = std::fs::File::create(&path).unwrap();
        let mut zw = zip::ZipWriter::new(file);
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("mimetype", stored).unwrap();
        zw.write_all(b"application/epub+zip").unwrap();
        for (name, text) in [
            ("META-INF/container.xml", container),
            ("OEBPS/content.opf", opf),
            ("OEBPS/text/cover.xhtml", cover_doc),
            ("OEBPS/text/title.xhtml", title_doc),
            ("OEBPS/text/ch1.xhtml", ch1_doc),
            ("OEBPS/toc.ncx", ncx),
        ] {
            zw.start_file(name, deflated).unwrap();
            zw.write_all(text.as_bytes()).unwrap();
        }
        for (name, bytes) in [
            ("OEBPS/images/cover.jpg", fake_jpeg(1200, 1600)),
            ("OEBPS/images/title.jpg", fake_jpeg(239, 550)),
            ("OEBPS/images/big.jpg", fake_jpeg(800, 600)),
        ] {
            zw.start_file(name, deflated).unwrap();
            zw.write_all(&bytes).unwrap();
        }
        zw.finish().unwrap();

        let kept = scan_epub(&path, &settings(true)).unwrap();
        let got: Vec<(u32, &str)> = kept
            .images
            .iter()
            .map(|i| (i.id, i.archive_path.as_str()))
            .collect();
        assert_eq!(got, vec![(2, "OEBPS/images/big.jpg")], "the kept cover still holds id 1");
        assert!(kept.other_image_paths.contains(&"OEBPS/images/title.jpg".to_string()));
        assert!(kept.other_image_paths.contains(&"OEBPS/images/cover.jpg".to_string()));

        let unkept = scan_epub(&path, &settings(false)).unwrap();
        let got2: Vec<(u32, &str)> = unkept
            .images
            .iter()
            .map(|i| (i.id, i.archive_path.as_str()))
            .collect();
        assert_eq!(
            got2,
            vec![
                (1, "OEBPS/images/cover.jpg"),
                (2, "OEBPS/images/big.jpg"),
            ],
            "cover image keeps an id for the generated cover page; title.jpg still gets none"
        );
        assert!(unkept.other_image_paths.contains(&"OEBPS/images/title.jpg".to_string()));
    }

    #[test]
    fn find_ci_past_end_returns_none() {
        assert_eq!(find_ci(b"hello world", "world", 100), None);
        assert_eq!(find_ci(b"hello", "lo", 4), None);
        assert_eq!(find_ci(b"hello", "hello", 0), Some(0));
        assert_eq!(find_ci(b"hello", "lo", 3), Some(3));
    }

    #[test]
    fn scanner_svg_selfclosing_prefixed_and_unclosed() {
        let doc = "OEBPS/ch.xhtml";
        // Self-closing <svg/> must not swallow the following real img.
        let occs = scan_html_occurrences(
            "<svg/><p><img src=\"real.jpg\"/></p>",
            doc,
        );
        assert_eq!(occs.len(), 1);
        assert_eq!(occs[0].resolved.as_deref(), Some("OEBPS/real.jpg"));
        // Prefixed svg/image with prefixed close tag.
        let occs = scan_html_occurrences(
            "<s:svg><s:image href=\"a.jpg\"/></s:svg>",
            doc,
        );
        assert_eq!(occs.len(), 1);
        assert_eq!(occs[0].resolved.as_deref(), Some("OEBPS/a.jpg"));
        // Unclosed <svg>: advance past its opening tag, keep scanning.
        let occs = scan_html_occurrences(
            "<svg><image href=\"a.jpg\"/><p><img src=\"real.jpg\"/></p>",
            doc,
        );
        assert_eq!(occs.len(), 1, "unclosed svg must not break the scan: {occs:?}");
        assert_eq!(occs[0].resolved.as_deref(), Some("OEBPS/real.jpg"));
    }

    #[test]
    fn rewrite_skips_commented_head() {
        let catalog = EpubCatalog {
            book_id: 1,
            images: vec![CatalogImage {
                id: 1,
                archive_path: "OEBPS/images/big.jpg".to_string(),
                alt: String::new(),
                width: 800,
                height: 600,
            }],
            cover_path: None,
            other_image_paths: vec![],
            spine_paths: vec!["OEBPS/text/ch.xhtml".to_string()],
            opf_path: "OEBPS/content.opf".to_string(),
        };
        let html = "<!-- <head> --><html><head><title>x</title></head><body>\
            <p><img src=\"../images/big.jpg\"/></p></body></html>";
        let out = rewrite_html_for_compact(
            html,
            "OEBPS/text/ch.xhtml",
            &catalog,
            &CompanionSettings::default(),
            220,
        );
        let style_at = out.find("<style>img.xtcimg-ph").expect("style injected");
        let comment_end = out.find("-->").expect("comment present");
        assert!(
            style_at > comment_end,
            "style must be injected after the real <head>, not inside the comment: {out}"
        );
    }

    #[test]
    fn guide_always_scanned_and_opf_only_cover_registered() {
        use std::io::Write as _;
        fn build(
            dir: &Path,
            opf: &str,
            docs: &[(&str, &str)],
            images: &[(&str, Vec<u8>)],
        ) -> PathBuf {
            let container = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oepbs-package+xml"/></rootfiles></container>"#;
            let path = dir.join("case.epub");
            let file = std::fs::File::create(&path).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let stored = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            let deflated = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            zw.start_file("mimetype", stored).unwrap();
            zw.write_all(b"application/epub+zip").unwrap();
            zw.start_file("META-INF/container.xml", deflated).unwrap();
            zw.write_all(container.as_bytes()).unwrap();
            zw.start_file("OEBPS/content.opf", deflated).unwrap();
            zw.write_all(opf.as_bytes()).unwrap();
            for (name, text) in docs {
                zw.start_file(name, deflated).unwrap();
                zw.write_all(text.as_bytes()).unwrap();
            }
            for (name, bytes) in images {
                zw.start_file(name, deflated).unwrap();
                zw.write_all(bytes).unwrap();
            }
            zw.finish().unwrap();
            path
        }

        let dir = tempfile::tempdir().unwrap();
        // Case 1: <meta name="cover"> already sets cover_path, but the
        // guide cover doc (id "front", not cover-related) must STILL be
        // consumed as a cover doc: its title.jpg gets no id.
        let opf1 = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="BookID">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="BookID">x</dc:identifier><dc:title>T</dc:title><meta name="cover" content="coverimg"/></metadata>
  <manifest>
    <item id="front" href="text/front.xhtml" media-type="application/xhtml+xml"/>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="coverimg" href="images/cover.jpg" media-type="image/jpeg"/>
  </manifest>
  <guide><reference type="cover" href="text/front.xhtml"/></guide>
  <spine toc="ncx"><itemref idref="front"/><itemref idref="ch1"/></spine>
</package>"#;
        let front = "<html><body><p><img src=\"../images/title.jpg\"/></p></body></html>";
        let ch1 = "<html><body><p><img src=\"../images/big.jpg\"/></p></body></html>";
        let ncx = "<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"x\"/></head><docTitle><text>T</text></docTitle><navMap/></ncx>";
        let path1 = build(
            dir.path(),
            opf1,
            &[
                ("OEBPS/text/front.xhtml", front),
                ("OEBPS/text/ch1.xhtml", ch1),
                ("OEBPS/toc.ncx", ncx),
            ],
            &[
                ("OEBPS/images/cover.jpg", fake_jpeg(1200, 1600)),
                ("OEBPS/images/title.jpg", fake_jpeg(239, 550)),
                ("OEBPS/images/big.jpg", fake_jpeg(800, 600)),
            ],
        );
        let cat1 = scan_epub(&path1, &settings(true)).unwrap();
        assert_eq!(
            cat1.images.iter().map(|i| (i.id, i.archive_path.as_str())).collect::<Vec<_>>(),
            vec![(1, "OEBPS/images/big.jpg")],
            "guide cover doc must be consumed even when meta cover already set"
        );
        assert!(cat1.other_image_paths.contains(&"OEBPS/images/title.jpg".to_string()));

        // Case 2: OPF-only cover (meta cover, never referenced by any
        // spine doc). keep_cover=false registers it appended (last id)
        // when it meets min dimensions; keep_cover=true leaves it out.
        let opf2 = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="BookID">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="BookID">x</dc:identifier><dc:title>T</dc:title><meta name="cover" content="coverimg"/></metadata>
  <manifest>
    <item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="coverimg" href="images/cover.jpg" media-type="image/jpeg"/>
  </manifest>
  <spine toc="ncx"><itemref idref="ch1"/></spine>
</package>"#;
        let path2 = build(
            dir.path(),
            opf2,
            &[("OEBPS/text/ch1.xhtml", ch1), ("OEBPS/toc.ncx", ncx)],
            &[
                ("OEBPS/images/cover.jpg", fake_jpeg(1200, 1600)),
                ("OEBPS/images/big.jpg", fake_jpeg(800, 600)),
            ],
        );
        let cat2 = scan_epub(&path2, &settings(false)).unwrap();
        assert_eq!(
            cat2.images.iter().map(|i| (i.id, i.archive_path.as_str())).collect::<Vec<_>>(),
            vec![(1, "OEBPS/images/big.jpg"), (2, "OEBPS/images/cover.jpg")],
            "OPF-only cover appended with a deterministic last id when keep_cover=false"
        );
        let cat2k = scan_epub(&path2, &settings(true)).unwrap();
        assert!(
            cat2k.images.iter().all(|i| i.archive_path != "OEBPS/images/cover.jpg"),
            "keep_cover=true must not register the OPF-only cover"
        );
    }

    #[test]
    fn prepare_rejects_oversized_entries_without_oom() {
        let dir = tempfile::tempdir().unwrap();
        let (path, _, _) = make_test_epub(dir.path());
        let st = settings(true);
        let catalog = scan_epub(&path, &st).unwrap();
        // A tiny entry cap must reject instead of allocating/reading whole entries.
        let result = prepare_compact_epub_limited(&path, catalog, &st, 220, 8);
        assert!(result.is_err(), "oversized entries must be rejected, got ok");
    }

    #[test]
    fn prepare_prefixed_manifest_close() {
        use std::io::Write as _;
        let dir = tempfile::tempdir().unwrap();
        let opf = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" xmlns:opf="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="BookID">
  <opf:metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="BookID">x</dc:identifier><dc:title>T</dc:title></opf:metadata>
  <opf:manifest>
    <opf:item id="ch1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <opf:item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <opf:item id="img1" href="images/big.jpg" media-type="image/jpeg"/>
  </opf:manifest>
  <opf:spine toc="ncx"><opf:itemref idref="ch1"/></opf:spine>
</package>"#;
        let container = r#"<?xml version="1.0"?><container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
        let ch1 = "<html><body><p><img src=\"../images/big.jpg\"/></p></body></html>";
        let ncx = "<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"x\"/></head><docTitle><text>T</text></docTitle><navMap/></ncx>";
        let path = dir.path().join("prefixed.epub");
        let file = std::fs::File::create(&path).unwrap();
        let mut zw = zip::ZipWriter::new(file);
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let deflated = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("mimetype", stored).unwrap();
        zw.write_all(b"application/epub+zip").unwrap();
        for (name, text) in [
            ("META-INF/container.xml", container),
            ("OEBPS/content.opf", opf),
            ("OEBPS/text/ch1.xhtml", ch1),
            ("OEBPS/toc.ncx", ncx),
        ] {
            zw.start_file(name, deflated).unwrap();
            zw.write_all(text.as_bytes()).unwrap();
        }
        zw.start_file("OEBPS/images/big.jpg", deflated).unwrap();
        zw.write_all(&fake_jpeg(800, 600)).unwrap();
        zw.finish().unwrap();

        let st = settings(true);
        let catalog = scan_epub(&path, &st).unwrap();
        assert_eq!(catalog.images.len(), 1, "prefixed OPF must scan: {:?}", catalog.images);
        let prepared = prepare_compact_epub(&path, catalog, &st, 220).unwrap();
        let file = std::fs::File::open(prepared.path()).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut prepared_opf = String::new();
        zip.by_name("OEBPS/content.opf")
            .unwrap()
            .read_to_string(&mut prepared_opf)
            .unwrap();
        assert!(
            prepared_opf.contains("<opf:item id=\"xtcimg-ph0001\""),
            "prefixed manifest items expected: {prepared_opf}"
        );
        let item_at = prepared_opf.find("xtcimg-ph0001").unwrap();
        let close_at = prepared_opf.find("</opf:manifest>").unwrap();
        assert!(item_at < close_at, "items inserted before </opf:manifest>");
    }

    #[test]
    fn dimension_parsers() {
        assert_eq!(image_dimensions(&fake_png(3, 4)), Some((3, 4)));
        assert_eq!(image_dimensions(&fake_jpeg(800, 600)), Some((800, 600)));
        let gif: &[u8] = b"GIF89a\x05\x00\x07\x00\x00";
        assert_eq!(image_dimensions(gif), Some((5, 7)));
        // WebP VP8L: 14-bit dims packed after the 0x2f signature byte.
        let mut webp = Vec::new();
        webp.extend_from_slice(b"RIFF\x00\x00\x00\x00WEBPVP8L");
        webp.extend_from_slice(&5u32.to_le_bytes());
        webp.push(0x2F);
        let packed: u32 = (319) | ((239) << 14); // w-1=319, h-1=239
        webp.extend_from_slice(&packed.to_le_bytes());
        assert_eq!(image_dimensions(&webp), Some((320, 240)));
        // WebP VP8X: 24-bit LE (size-1) width/height after flags+reserved.
        let mut vp8x = Vec::new();
        vp8x.extend_from_slice(b"RIFF\x00\x00\x00\x00WEBPVP8X");
        vp8x.extend_from_slice(&10u32.to_le_bytes());
        vp8x.extend_from_slice(&[0, 0, 0, 0]);
        vp8x.extend_from_slice(&[0x03, 0x02, 0x01]); // width-1 = 0x010203
        vp8x.extend_from_slice(&[0x06, 0x05, 0x04]); // height-1 = 0x040506
        assert_eq!(image_dimensions(&vp8x), Some((0x010204, 0x040507)));
        assert_eq!(image_dimensions(b"nope"), None);
        assert_eq!(
            svg_dimensions(r#"<svg viewBox="0 0 900 700"></svg>"#),
            Some((900, 700))
        );
    }

    #[test]
    fn placeholder_src_roundtrip() {
        assert_eq!(placeholder_id_from_src("../xtcimg/ph0007.png"), Some(7));
        assert_eq!(placeholder_id_from_src("xtcimg/ph9999.png"), Some(9999));
        assert_eq!(placeholder_id_from_src("images/photo.png"), None);
        // Authored names that merely contain "phNNNN.png" are not
        // placeholders, and non-ASCII names must not panic.
        assert_eq!(placeholder_id_from_src("images/graph0001.png"), None);
        assert_eq!(placeholder_id_from_src("images/ph0001.png"), None);
        assert_eq!(placeholder_id_from_src("xtcimg/graph0001.png"), None);
        assert_eq!(placeholder_id_from_src("images/graphiqué.png"), None);
        assert_eq!(placeholder_id_from_src("xtcimg/phiqué.png"), None);
        assert_eq!(
            relative_archive_path("OEBPS/text", "xtcimg/ph0001.png"),
            "../../xtcimg/ph0001.png"
        );
        assert_eq!(
            relative_archive_path("OEBPS", "xtcimg/ph0001.png"),
            "../xtcimg/ph0001.png"
        );
        assert_eq!(relative_archive_path("", "a/b.png"), "a/b.png");
    }

    #[test]
    fn prepare_compact_epub_rewrites_and_registers_placeholders() {
        let dir = tempfile::tempdir().unwrap();
        let (path, big_jpeg, _) = make_test_epub(dir.path());
        let st = settings(true);
        let catalog = scan_epub(&path, &st).unwrap();
        let prepared = prepare_compact_epub(&path, catalog, &st, 220).unwrap();
        let file = std::fs::File::open(prepared.path()).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        // mimetype stays first + stored.
        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name(), "mimetype");
        assert_eq!(first.compression(), zip::CompressionMethod::Stored);
        drop(first);
        let chapter = {
            let mut e = zip.by_name("OEBPS/text/ch1.xhtml").unwrap();
            let mut s = String::new();
            e.read_to_string(&mut s).unwrap();
            s
        };
        assert!(chapter.contains("xtcimg-ph"), "placeholder class present");
        assert!(chapter.contains("ph0001.png"));
        assert!(chapter.contains("../../xtcimg/ph0003.png") || chapter.contains("xtcimg/ph0003.png"));
        assert!(!chapter.contains("../images/big.jpg\""), "big.jpg img replaced");
        assert!(!chapter.contains("<svg"), "single-image svg replaced");
        assert!(chapter.contains("small.png"), "small image untouched");
        assert!(chapter.contains("images/cover.jpg"), "kept cover untouched");
        assert!(chapter.contains("img.xtcimg-ph"), "style rule injected");
        // Placeholder entries exist and are the 1x1 PNG.
        for id in [1, 3, 4] {
            let name = placeholder_archive_path(id);
            let bytes = read_entry(&mut zip, &name).expect("placeholder entry");
            assert_eq!(bytes, PLACEHOLDER_PNG);
        }
        // OPF gained manifest items; original big.jpg entry verbatim.
        let mut opf = String::new();
        zip.by_name("OEBPS/content.opf")
            .unwrap()
            .read_to_string(&mut opf)
            .unwrap();
        assert!(opf.contains("xtcimg-ph0001"));
        assert!(opf.contains("../xtcimg/ph0001.png"));
        let kept = read_entry(&mut zip, "OEBPS/images/big.jpg").unwrap();
        assert_eq!(kept, big_jpeg);
    }

    #[test]
    fn prepared_epub_opens_and_paginates_in_engine() {
        use crate::assets::Assets;
        use crate::engine::{Device, Engine, Typography};
        let dir = tempfile::tempdir().unwrap();
        let (path, _, _) = make_test_epub(dir.path());
        let st = settings(true);
        let catalog = scan_epub(&path, &st).unwrap();
        let prepared = prepare_compact_epub(&path, catalog, &st, 220).unwrap();
        let assets = Assets::prepare().unwrap();
        // The prepared temp path must be reopenable by crengine while
        // the PreparedEpub guard is alive (its file handle is closed).
        let mut engine = Engine::open(prepared.path(), &assets)
            .expect("prepared EPUB must open in crengine");
        engine.set_device(Device::X4);
        engine.set_typography(&Typography::default());
        let pages = engine.paginate().expect("prepared EPUB must paginate");
        assert!(pages > 0);
        // Placeholder boxes must land at their target device height
        // (~70px MinimalCard at 220 DPI after CSS->device conversion),
        // not the ~170px an unconverted `70px` CSS height produces.
        let mut ph_rects = Vec::new();
        for idx in 0..pages {
            for info in engine.image_rects_ex(idx) {
                if info.src.contains("xtcimg") {
                    ph_rects.push(info.rect);
                }
            }
        }
        assert!(!ph_rects.is_empty(), "prepared EPUB must have placeholder rects");
        for rect in &ph_rects {
            assert!(
                (55..=90).contains(&rect.h),
                "placeholder rect height {} must be ~70 device px",
                rect.h
            );
            assert_eq!(rect.w, 440, "MinimalCard placeholder spans the content width");
        }
        // Same placeholders at max font size / line spacing: the
        // placeholder CSS zeroes line-height/font-size so the
        // surrounding line box strut cannot inflate the card height
        // (measured 98px before this, 71px after).
        let mut max_typo = Typography::default();
        max_typo.font_size = 48;
        max_typo.line_spacing_pct = 160;
        engine.set_typography(&max_typo);
        let pages = engine.paginate().expect("max typography paginates");
        let mut ph_max = Vec::new();
        for idx in 0..pages {
            for info in engine.image_rects_ex(idx) {
                if info.src.contains("xtcimg") {
                    ph_max.push(info.rect);
                }
            }
        }
        assert!(!ph_max.is_empty(), "placeholders must exist at max typography");
        for rect in &ph_max {
            assert!(
                (55..=90).contains(&rect.h),
                "placeholder height at max typography {} must stay ~70 device px",
                rect.h
            );
        }
    }

    #[test]
    fn sidecar_bytes_stored_manifest_and_verbatim() {
        let dir = tempfile::tempdir().unwrap();
        let (path, big_jpeg, second_jpeg) = make_test_epub(dir.path());
        let records = vec![
            CompanionImageRecord {
                id: 1,
                archive_path: "OEBPS/images/big.jpg".to_string(),
                alt: "A & red fox".to_string(),
                page: 12,
                chapter: "Chapter 1".to_string(),
            },
            CompanionImageRecord {
                id: 2,
                archive_path: "OEBPS/images/second.jpg".to_string(),
                alt: "Second chart".to_string(),
                page: 13,
                chapter: "Chapter 1".to_string(),
            },
        ];
        let bytes = build_xtcimg_bytes(&path, "482910", "My Title", "An Author", &records).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let mut manifest = String::new();
        {
            let mut e = zip.by_name("manifest.json").unwrap();
            assert_eq!(e.compression(), zip::CompressionMethod::Stored);
            e.read_to_string(&mut manifest).unwrap();
        }
        let v: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(v["version"], 1);
        assert_eq!(v["book_id"], "482910");
        assert_eq!(v["title"], "My Title");
        assert_eq!(v["author"], "An Author");
        assert_eq!(v["images"][0]["id"], 1);
        assert_eq!(v["images"][0]["file"], "img/0001.jpg");
        assert_eq!(v["images"][0]["page"], 12);
        assert_eq!(v["images"][0]["chapter"], "Chapter 1");
        assert_eq!(v["images"][0]["alt"], "A & red fox");
        assert_eq!(v["images"][1]["file"], "img/0002.jpg");
        let img1 = read_entry(&mut zip, "img/0001.jpg").unwrap();
        assert_eq!(img1, big_jpeg, "image bytes verbatim");
        let img2 = read_entry(&mut zip, "img/0002.jpg").unwrap();
        assert_eq!(img2, second_jpeg);
        let e2 = zip.by_name("img/0002.jpg").unwrap();
        assert_eq!(e2.compression(), zip::CompressionMethod::Stored);
    }

    #[test]
    fn sidecar_path_replaces_extension() {
        assert_eq!(
            sidecar_path_for(Path::new("books/My Book.xtch")),
            PathBuf::from("books/My Book.xtcimg")
        );
        assert_eq!(
            sidecar_path_for(Path::new("a.b.xtcz")),
            PathBuf::from("a.b.xtcimg")
        );
    }
}
