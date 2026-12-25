//! Companion Image Code: ECC200 DataMatrix badges stamped into exported
//! pages so an offline Android companion app can resolve the 10-digit
//! payload (`BBBBBBIIII`) to a full-color original in the `.xtcimg` sidecar.
//!
//! Everything here works on the same row-major 8-bit grayscale buffers the
//! encoders consume (0 = black, 255 = white). Stamps are always drawn at
//! literal max-black/max-white — never dithered — and callers stamp *after*
//! dithering and after the Dark-Mode invert, so the code stays black-on-white
//! in both modes and both page formats.
//!
//! Badge geometry (spec): 12×12 modules, 1-module pure-white quiet zone on
//! all sides, 1 px pure-black hairline border around the outside:
//! total `(12 + 2) * scale + 2` px (58 px at scale 4, 44 px at scale 3).

/// Modules per side of the fixed ECC200 symbol.
pub const SYMBOL_MODULES: usize = 12;
/// Pure-white quiet-zone width in modules, on all sides.
pub const QUIET_ZONE_MODULES: usize = 1;
/// Hairline border width in pixels.
pub const BADGE_BORDER_PX: i32 = 1;
/// Stamp keeps at least this many screen pixels from every screen edge.
pub const BEZEL_GUARD_PX: i32 = 6;
/// Overlay badges sit this far inside the image's bottom-right corner.
pub const OVERLAY_INSET_PX: i32 = 4;
/// MinimalCard strip height in pixels.
pub const MINIMAL_CARD_HEIGHT: i32 = 70;
/// Horizontal/vertical padding inside a MinimalCard strip.
pub const MINIMAL_CARD_PAD: i32 = 6;
/// BareSquare layout box is the badge plus this many pixels of height.
pub const BARE_SQUARE_EXTRA_PX: i32 = 4;

/// Companion-image mode (persisted; default Off = current behavior, byte-identical).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompanionMode {
    #[default]
    Off,
    /// Keep the dithered image; stamp a tiny code inside its bottom-right.
    OverlayOnImage,
    /// Hide qualifying images pre-pagination; show only code/card.
    CodeOnlyCompact,
}

impl CompanionMode {
    /// Stable persisted-settings string.
    pub fn as_stable_str(&self) -> &'static str {
        match self {
            CompanionMode::Off => "off",
            CompanionMode::OverlayOnImage => "overlay_on_image",
            CompanionMode::CodeOnlyCompact => "code_only_compact",
        }
    }

    /// Parse a persisted string; unknown values fall back to Off.
    pub fn from_stable_str(s: &str) -> Self {
        match s {
            "overlay_on_image" => CompanionMode::OverlayOnImage,
            "code_only_compact" => CompanionMode::CodeOnlyCompact,
            _ => CompanionMode::Off,
        }
    }

    pub fn is_enabled(&self) -> bool {
        *self != CompanionMode::Off
    }
}

/// Compact-card style used by `CodeOnlyCompact`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompactStyle {
    /// Minimal centered code box (badge + 4 px).
    BareSquare,
    #[default]
    /// Horizontal strip: code at left, `IMG NN` + alt/caption label at right.
    MinimalCard,
}

impl CompactStyle {
    /// Stable persisted-settings string.
    pub fn as_stable_str(&self) -> &'static str {
        match self {
            CompactStyle::BareSquare => "bare_square",
            CompactStyle::MinimalCard => "minimal_card",
        }
    }

    /// Parse a persisted string; unknown values fall back to MinimalCard.
    pub fn from_stable_str(s: &str) -> Self {
        match s {
            "bare_square" => CompactStyle::BareSquare,
            _ => CompactStyle::MinimalCard,
        }
    }
}

/// Companion settings carried through a conversion run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompanionSettings {
    pub mode: CompanionMode,
    /// True: never hide/stamp the cover image; it is not added to `.xtcimg`.
    pub keep_cover: bool,
    /// Pixels per DataMatrix module (3 or 4; anything else means 4).
    pub module_scale: u8,
    pub compact_style: CompactStyle,
    /// Images narrower than this (intrinsic px) are skipped entirely.
    pub min_width: u16,
    /// Images shorter than this (intrinsic px) are skipped entirely.
    pub min_height: u16,
}

impl Default for CompanionSettings {
    fn default() -> Self {
        CompanionSettings {
            mode: CompanionMode::Off,
            keep_cover: true,
            module_scale: 4,
            compact_style: CompactStyle::MinimalCard,
            min_width: 160,
            min_height: 120,
        }
    }
}

impl CompanionSettings {
    /// Effective module scale: 3 when set to 3, else 4.
    pub fn scale(&self) -> u8 {
        effective_scale(self.module_scale)
    }
}

/// Effective module scale for a raw setting value: 3 stays 3, else 4.
pub fn effective_scale(scale: u8) -> u8 {
    if scale == 3 {
        3
    } else {
        4
    }
}

/// Total badge edge length in pixels: `(12 + 2) * scale + 2`.
pub fn badge_size(scale: u8) -> usize {
    (SYMBOL_MODULES + 2 * QUIET_ZONE_MODULES) * effective_scale(scale) as usize
        + 2 * BADGE_BORDER_PX as usize
}

/// Convert a target device-pixel length to CSS px for stylesheets:
/// crengine scales CSS `px` by `render_dpi / 96` (`lengthToPx` /
/// `scaleForRenderDPI`), so a literal `70px` in placeholder CSS lands
/// ~160 device px tall at 220 DPI. Rounding to nearest CSS px.
pub fn css_px_for_device(device_px: i32, dpi: u16) -> i32 {
    if dpi == 0 || device_px <= 0 {
        return device_px;
    }
    let dpi = i32::from(dpi);
    // Ceiling: never round a target size DOWN (e.g. a 58px badge must
    // not become 57.3 device px after crengine's dpi/96 scaling).
    ((device_px * 96) + dpi - 1) / dpi
}

/// Layout-box height (px) crengine reserves for a compacted image.
pub fn compact_height(style: CompactStyle, scale: u8) -> i32 {
    match style {
        CompactStyle::BareSquare => badge_size(scale) as i32 + BARE_SQUARE_EXTRA_PX,
        CompactStyle::MinimalCard => MINIMAL_CARD_HEIGHT,
    }
}

/// IEEE CRC-32 (same polynomial as `zip`/PNG), table-driven.
pub fn crc32(bytes: &[u8]) -> u32 {
    static TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc = TABLE[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

/// Bump when the way image ids are assigned changes, so codes already on
/// a device can't resolve to the wrong picture in a newer bundle.
const IMAGE_NUMBERING_VERSION: u8 = 2;

/// Deterministic 6-digit book id, from the EPUB content and the image
/// numbering version.
pub fn book_id_for_bytes(epub_bytes: &[u8]) -> u32 {
    let mut seed = crc32(epub_bytes).to_le_bytes().to_vec();
    seed.push(IMAGE_NUMBERING_VERSION);
    crc32(&seed) % 1_000_000
}

/// 10-digit payload `BBBBBBIIII` (book id zero-padded to 6, 1-based image
/// id zero-padded to 4). Out-of-range ids are clamped into range.
pub fn payload(book_id: u32, image_id: u32) -> String {
    format!(
        "{:06}{:04}",
        book_id % 1_000_000,
        image_id.clamp(1, 9999)
    )
}

/// A 12×12 DataMatrix as `[row][col]` dark-module booleans (row 0 = top).
pub type DataMatrix12 = [[bool; SYMBOL_MODULES]; SYMBOL_MODULES];

/// Encode a payload into a fixed 12×12 ECC200 symbol. `None` when the
/// encoder rejects the payload or the symbol is not exactly 12×12.
pub fn encode_payload(payload: &str) -> Option<DataMatrix12> {
    let dm = datamatrix::DataMatrix::encode(
        payload.as_bytes(),
        datamatrix::SymbolSize::Square12,
    )
    .ok()?;
    let bmp = dm.bitmap();
    if bmp.width() != SYMBOL_MODULES || bmp.height() != SYMBOL_MODULES {
        return None;
    }
    let bits = bmp.bits();
    let mut out = [[false; SYMBOL_MODULES]; SYMBOL_MODULES];
    for row in 0..SYMBOL_MODULES {
        for col in 0..SYMBOL_MODULES {
            out[row][col] = bits[row * SYMBOL_MODULES + col];
        }
    }
    Some(out)
}

/// Axis-aligned rectangle in page pixels (may extend past the page edges).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GrayRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl GrayRect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        GrayRect { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }
    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
}

/// Clamp a preferred badge origin so the whole badge stays at least
/// [`BEZEL_GUARD_PX`] inside the screen rectangle `[0,page_w)×[0,page_h)`.
/// (Applies unchanged in landscape: callers pass the effective page size.)
pub fn clamp_badge_origin(
    preferred_x: i32,
    preferred_y: i32,
    badge: i32,
    page_w: i32,
    page_h: i32,
) -> (i32, i32) {
    let clamp_axis = |preferred: i32, page: i32| -> i32 {
        let max = page - BEZEL_GUARD_PX - badge;
        if max >= BEZEL_GUARD_PX {
            preferred.clamp(BEZEL_GUARD_PX, max)
        } else {
            // Page too small for the guard: center what fits.
            ((page - badge) / 2).max(0)
        }
    };
    (
        clamp_axis(preferred_x, page_w),
        clamp_axis(preferred_y, page_h),
    )
}

/// True when the preferred badge rect intersects the page at all.
/// Crengine reports not-yet-rendered images in the previous page's
/// document range with rects extending far below the page (the image is
/// pushed to the next page); their preferred badge origins are hundreds
/// of pixels below the page, and clamping those would manufacture an
/// orphan badge at the page corner — callers must bail instead. A
/// partially-overflowing preferred badge (e.g. a centered image whose
/// rect extends past the right edge) still intersects and is clamped
/// onto the visible image, as intended.
fn badge_preferred_intersects_page(
    preferred_x: i32,
    preferred_y: i32,
    badge: i32,
    page_w: i32,
    page_h: i32,
) -> bool {
    preferred_x < page_w
        && preferred_y < page_h
        && preferred_x + badge > 0
        && preferred_y + badge > 0
}

/// True when the preferred badge rect lies fully within the page.
/// Compact placeholders are small layout boxes that crengine either
/// renders whole on their page or pushes to the next; a pushed box
/// reported in this page's range near the bottom must bail rather than
/// stamp an orphan card, so the stricter fully-within test applies.
fn badge_preferred_within_page(
    preferred_x: i32,
    preferred_y: i32,
    badge: i32,
    page_w: i32,
    page_h: i32,
) -> bool {
    preferred_x >= 0
        && preferred_y >= 0
        && preferred_x + badge <= page_w
        && preferred_y + badge <= page_h
}

fn set_px(gray: &mut [u8], page_w: i32, page_h: i32, x: i32, y: i32, value: u8) {
    if x >= 0 && y >= 0 && x < page_w && y < page_h {
        gray[y as usize * page_w as usize + x as usize] = value;
    }
}

fn fill_rect(
    gray: &mut [u8],
    page_w: i32,
    page_h: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    value: u8,
) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(page_w);
    let y1 = (y + h).min(page_h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for yy in y0..y1 {
        let base = yy as usize * page_w as usize + x0 as usize;
        gray[base..base + (x1 - x0) as usize].fill(value);
    }
}

/// Draw one badge with its top-left corner at `(ox, oy)`: white field,
/// 1 px black border, 1-module quiet zone, scale×scale module blocks.
fn draw_badge_at(
    gray: &mut [u8],
    page_w: i32,
    page_h: i32,
    ox: i32,
    oy: i32,
    matrix: &DataMatrix12,
    scale: u8,
) {
    let s = effective_scale(scale) as i32;
    let total = badge_size(scale) as i32;
    fill_rect(gray, page_w, page_h, ox, oy, total, total, 255);
    // 1 px hairline border.
    for i in 0..total {
        set_px(gray, page_w, page_h, ox + i, oy, 0);
        set_px(gray, page_w, page_h, ox + i, oy + total - 1, 0);
        set_px(gray, page_w, page_h, ox, oy + i, 0);
        set_px(gray, page_w, page_h, ox + total - 1, oy + i, 0);
    }
    // Modules (quiet zone is the white margin between border and modules).
    let origin = BADGE_BORDER_PX + QUIET_ZONE_MODULES as i32 * s;
    for row in 0..SYMBOL_MODULES as i32 {
        for col in 0..SYMBOL_MODULES as i32 {
            let v = if matrix[row as usize][col as usize] {
                0
            } else {
                255
            };
            fill_rect(
                gray,
                page_w,
                page_h,
                ox + origin + col * s,
                oy + origin + row * s,
                s,
                s,
                v,
            );
        }
    }
}

fn buffer_ok(gray: &[u8], page_w: i32, page_h: i32) -> bool {
    page_w > 0
        && page_h > 0
        && gray.len() == page_w as usize * page_h as usize
}

/// Stamp an overlay badge inside the image rect's bottom-right corner,
/// bezel-clamped to the screen. Returns false (buffer untouched) when the
/// buffer/rect cannot hold a badge, the payload does not encode, or the
/// badge's preferred position is far off-page (a not-yet-rendered image
/// rect reported in this page's range — see
/// `badge_preferred_intersects_page`).
pub fn stamp_overlay(
    gray: &mut [u8],
    page_w: i32,
    page_h: i32,
    rect: GrayRect,
    payload: &str,
    scale: u8,
) -> bool {
    if !buffer_ok(gray, page_w, page_h) || rect.is_empty() {
        return false;
    }
    let badge = badge_size(scale) as i32;
    if rect.w < badge || rect.h < badge {
        return false;
    }
    let Some(matrix) = encode_payload(payload) else {
        return false;
    };
    let preferred_x = rect.right() - badge - OVERLAY_INSET_PX;
    let preferred_y = rect.bottom() - badge - OVERLAY_INSET_PX;
    if !badge_preferred_intersects_page(preferred_x, preferred_y, badge, page_w, page_h) {
        return false;
    }
    let (ox, oy) = clamp_badge_origin(preferred_x, preferred_y, badge, page_w, page_h);
    draw_badge_at(gray, page_w, page_h, ox, oy, &matrix, scale);
    true
}

/// Label lines for a MinimalCard: `IMG NN` plus the alt/caption truncated
/// (with `...`) to `max_chars` characters. Empty alt → just the IMG line.
pub fn card_label_lines(image_id: u32, alt: &str, max_chars: usize) -> Vec<String> {
    let mut lines = vec![format!("IMG {:02}", image_id)];
    // Normalize common typographic punctuation to ASCII for the bitmap font.
    let normalized: String = alt
        .chars()
        .map(|c| match c {
            '’' | '‘' => '\'',
            '“' | '”' => '"',
            '—' | '–' => '-',
            other => other,
        })
        .collect();
    let clean = normalized.split_whitespace().collect::<Vec<_>>().join(" ");
    // Mostly unsupported non-ASCII (e.g. CJK) would render as a row of
    // '?' glyphs: omit the caption line entirely in that case.
    let non_ascii = clean.chars().filter(|c| !c.is_ascii()).count();
    if non_ascii * 2 > clean.chars().count() {
        return lines;
    }
    // Boilerplate alt text ("image", a bare filename, ...) carries no
    // information beyond the IMG number — showing it adds noise, not
    // context, under the code on commercial EPUBs.
    let lower = clean.to_ascii_lowercase();
    let generic = matches!(
        lower.as_str(),
        "image" | "img" | "images" | "picture" | "photo" | "figure" | "pic" | "illustration"
    ) || [".jpg", ".jpeg", ".png", ".gif", ".webp", ".svg", ".bmp", ".avif"]
        .iter()
        .any(|ext| lower.ends_with(ext));
    if !clean.is_empty() && !generic && max_chars > 0 {
        let upper = clean.to_uppercase();
        let count = upper.chars().count();
        let text = if count > max_chars {
            let take = max_chars.saturating_sub(3);
            let head: String = upper.chars().take(take).collect();
            if take > 0 {
                format!("{head}...")
            } else {
                head
            }
        } else {
            upper
        };
        if !text.is_empty() {
            lines.push(text);
        }
    }
    lines
}

/// Stamp a compact code/card into an already-laid-out placeholder rect:
/// the rect is blanked to white first, then (BareSquare) the badge is
/// centered, or (MinimalCard) a bordered strip is drawn with the badge at
/// the left and `label_lines` crisp text at its right. Always literal
/// black-on-white. Returns false (buffer untouched, nothing blanked)
/// when the buffer is invalid, the payload does not encode, or the
/// badge's preferred position is not fully on-page (see
/// `badge_preferred_within_page`).
#[allow(clippy::too_many_arguments)]
pub fn stamp_compact(
    gray: &mut [u8],
    page_w: i32,
    page_h: i32,
    rect: GrayRect,
    payload: &str,
    scale: u8,
    style: CompactStyle,
    label_lines: &[String],
) -> bool {
    if !buffer_ok(gray, page_w, page_h) || rect.is_empty() {
        return false;
    }
    let Some(matrix) = encode_payload(payload) else {
        return false;
    };
    let badge = badge_size(scale) as i32;
    // Preferred badge origin per style, computed (and range-checked)
    // BEFORE blanking anything: a placeholder rect crengine pushed to
    // the next page can still appear in this page's range far below the
    // page, and stamping it here would blank/paint an orphan card.
    let (preferred_x, preferred_y) = match style {
        CompactStyle::BareSquare => (
            rect.x + (rect.w - badge) / 2,
            rect.y + (rect.h - badge) / 2,
        ),
        CompactStyle::MinimalCard => {
            let by = if rect.h >= badge {
                rect.y + (rect.h - badge) / 2
            } else {
                rect.y
            };
            (rect.x + MINIMAL_CARD_PAD, by)
        }
    };
    if !badge_preferred_within_page(preferred_x, preferred_y, badge, page_w, page_h) {
        return false;
    }
    fill_rect(gray, page_w, page_h, rect.x, rect.y, rect.w, rect.h, 255);
    match style {
        CompactStyle::BareSquare => {
            let (ox, oy) = clamp_badge_origin(preferred_x, preferred_y, badge, page_w, page_h);
            draw_badge_at(gray, page_w, page_h, ox, oy, &matrix, scale);
        }
        CompactStyle::MinimalCard => {
            // 1 px card border around the placeholder rect.
            for i in 0..rect.w {
                set_px(gray, page_w, page_h, rect.x + i, rect.y, 0);
                set_px(gray, page_w, page_h, rect.x + i, rect.bottom() - 1, 0);
            }
            for j in 0..rect.h {
                set_px(gray, page_w, page_h, rect.x, rect.y + j, 0);
                set_px(gray, page_w, page_h, rect.right() - 1, rect.y + j, 0);
            }
            let (ox, oy) = clamp_badge_origin(preferred_x, preferred_y, badge, page_w, page_h);
            draw_badge_at(gray, page_w, page_h, ox, oy, &matrix, scale);
            let text_x = ox + badge + 8;
            let max_x = (rect.right() - MINIMAL_CARD_PAD).min(page_w);
            let line_h = 16;
            let text_h = line_h * label_lines.len() as i32;
            let mut ty = if rect.h > text_h {
                rect.y + (rect.h - text_h) / 2
            } else {
                rect.y + 4
            };
            for line in label_lines {
                draw_text(gray, page_w, page_h, text_x, ty, line, 0, 2, max_x);
                ty += line_h;
            }
        }
    }
    true
}

/// Draw uppercase bitmap text (5×7 glyphs scaled by `scale`), clipped to
/// `max_x`. Unknown characters render as `?`. Pure black/white only.
pub fn draw_text(
    gray: &mut [u8],
    page_w: i32,
    page_h: i32,
    x: i32,
    y: i32,
    text: &str,
    value: u8,
    scale: i32,
    max_x: i32,
) {
    let step = 6 * scale;
    let mut cx = x;
    for ch in text.chars() {
        if cx + 5 * scale > max_x {
            break;
        }
        let glyph = glyph_for(ch);
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) != 0 {
                    fill_rect(
                        gray,
                        page_w,
                        page_h,
                        cx + col * scale,
                        y + row as i32 * scale,
                        scale,
                        scale,
                        value,
                    );
                }
            }
        }
        cx += step;
    }
}

/// 5×7 glyphs as row bitmasks (bit 4 = leftmost column), uppercase-centric.
fn glyph_for(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        'X' => [0x11, 0x0A, 0x04, 0x04, 0x04, 0x0A, 0x11],
        'Y' => [0x11, 0x0A, 0x04, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x0E, 0x11, 0x01, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ' ' => [0; 7],
        '.' => [0, 0, 0, 0, 0, 0x0C, 0x0C],
        ',' => [0, 0, 0, 0, 0x0C, 0x04, 0x08],
        ':' => [0, 0x0C, 0x0C, 0, 0x0C, 0x0C, 0],
        ';' => [0, 0x0C, 0x0C, 0, 0x0C, 0x04, 0x08],
        '-' => [0, 0, 0, 0x1F, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 0x1F],
        '+' => [0, 0x04, 0x04, 0x0E, 0x04, 0x04, 0],
        '=' => [0, 0x1F, 0, 0x1F, 0, 0, 0],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '\'' => [0x04, 0x04, 0x08, 0, 0, 0, 0],
        '"' => [0x0A, 0x0A, 0x0A, 0, 0, 0, 0],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0, 0x04],
        '?' => [0x0E, 0x11, 0x01, 0x06, 0x04, 0, 0x04],
        '%' => [0x19, 0x1A, 0x02, 0x04, 0x08, 0x16, 0x13],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        '*' => [0x04, 0x15, 0x0E, 0x1F, 0x0E, 0x15, 0x04],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x16, 0x10, 0x0E],
        _ => {
            let up = ch.to_ascii_uppercase();
            if up != ch {
                glyph_for(up)
            } else {
                [0x0E, 0x11, 0x01, 0x06, 0x04, 0x00, 0x04] // '?'
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::decode_page;
    use crate::encode::{encode_xtg, encode_xth};

    fn px(gray: &[u8], w: i32, x: i32, y: i32) -> u8 {
        gray[y as usize * w as usize + x as usize]
    }

    /// Sample every module center of a stamped badge and compare to matrix.
    fn assert_badge_modules(
        gray: &[u8],
        w: i32,
        ox: i32,
        oy: i32,
        scale: u8,
        matrix: &DataMatrix12,
    ) {
        let s = effective_scale(scale) as i32;
        let origin = 1 + s;
        for row in 0..12 {
            for col in 0..12 {
                let cx = ox + origin + col as i32 * s + s / 2;
                let cy = oy + origin + row as i32 * s + s / 2;
                let want = if matrix[row][col] { 0 } else { 255 };
                assert_eq!(px(gray, w, cx, cy), want, "module ({col},{row})");
            }
        }
    }

    #[test]
    fn crc32_and_book_id_known_vectors() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        // Must differ from the version 1 scheme (`crc32 % 1_000_000`).
        assert_ne!(book_id_for_bytes(b"123456789"), 780_262);
    }

    #[test]
    fn payload_format_and_clamping() {
        assert_eq!(payload(482910, 7), "4829100007");
        assert_eq!(payload(0, 1), "0000000001");
        assert_eq!(payload(1_482_910, 0), "4829100001");
        assert_eq!(payload(5, 12345), "0000059999");
        let p = payload(42, 42);
        assert_eq!(p.len(), 10);
        assert!(p.bytes().all(|b| b.is_ascii_digit()));
    }

    #[test]
    fn encode_is_12x12_and_decodes_roundtrip() {
        for text in ["4829100007", "0000000001", "9999999999", "7802620003"] {
            let m = encode_payload(text).expect("payload encodes");
            let flat: Vec<bool> = m.iter().flatten().copied().collect();
            assert_eq!(flat.len(), 144);
            let back =
                datamatrix::DataMatrix::decode(&flat, 12).expect("matrix decodes");
            assert_eq!(back, text.as_bytes(), "roundtrip for {text}");
        }
        assert_ne!(
            encode_payload("4829100007"),
            encode_payload("4829100008"),
            "different payloads must produce different symbols"
        );
    }

    #[test]
    fn badge_and_compact_dimensions() {
        assert_eq!(badge_size(4), 58);
        assert_eq!(badge_size(3), 44);
        assert_eq!(effective_scale(3), 3);
        assert_eq!(effective_scale(4), 4);
        assert_eq!(effective_scale(99), 4);
        assert_eq!(effective_scale(0), 4);
        assert_eq!(compact_height(CompactStyle::BareSquare, 4), 62);
        assert_eq!(compact_height(CompactStyle::BareSquare, 3), 48);
        assert_eq!(compact_height(CompactStyle::MinimalCard, 4), 70);
        assert_eq!(compact_height(CompactStyle::MinimalCard, 3), 70);
        // CSS px conversion at device DPIs (70 device px at 220 DPI
        // must be written as 31 CSS px so crengine's dpi/96 scaling
        // lands back at ~70 device px).
        assert_eq!(css_px_for_device(70, 220), 31);
        assert_eq!(css_px_for_device(62, 220), 28);
        assert_eq!(css_px_for_device(58, 220), 26);
        assert_eq!(css_px_for_device(70, 212), 32);
        assert_eq!(css_px_for_device(70, 96), 70);
        assert_eq!(css_px_for_device(70, 0), 70);
    }

    #[test]
    fn mode_and_style_stable_strings() {
        assert_eq!(CompanionMode::Off.as_stable_str(), "off");
        assert_eq!(CompanionMode::OverlayOnImage.as_stable_str(), "overlay_on_image");
        assert_eq!(
            CompanionMode::CodeOnlyCompact.as_stable_str(),
            "code_only_compact"
        );
        assert_eq!(CompanionMode::from_stable_str("overlay_on_image"), CompanionMode::OverlayOnImage);
        assert_eq!(CompanionMode::from_stable_str("nonsense"), CompanionMode::Off);
        assert_eq!(CompactStyle::BareSquare.as_stable_str(), "bare_square");
        assert_eq!(CompactStyle::MinimalCard.as_stable_str(), "minimal_card");
        assert_eq!(CompactStyle::from_stable_str("bare_square"), CompactStyle::BareSquare);
        assert_eq!(CompactStyle::from_stable_str("nonsense"), CompactStyle::MinimalCard);
        assert!(!CompanionMode::Off.is_enabled());
        assert!(CompanionMode::OverlayOnImage.is_enabled());
        let d = CompanionSettings::default();
        assert_eq!(d.mode, CompanionMode::Off);
        assert!(d.keep_cover);
        assert_eq!(d.scale(), 4);
        assert_eq!(d.compact_style, CompactStyle::MinimalCard);
        assert_eq!((d.min_width, d.min_height), (160, 120));
    }

    #[test]
    fn stamp_overlay_geometry_border_quietzone_modules() {
        let (w, h) = (480i32, 800i32);
        let mut gray = vec![200u8; (w * h) as usize];
        let p = payload(482910, 7);
        let matrix = encode_payload(&p).unwrap();
        let rect = GrayRect::new(100, 100, 300, 300);
        assert!(stamp_overlay(&mut gray, w, h, rect, &p, 4));
        // Bottom-right inside the rect, inset 4: origin (338, 338), size 58.
        let (ox, oy) = (338, 338);
        assert_eq!(px(&gray, w, ox, oy), 0, "border corner");
        assert_eq!(px(&gray, w, ox + 57, oy), 0);
        assert_eq!(px(&gray, w, ox, oy + 57), 0);
        assert_eq!(px(&gray, w, ox + 57, oy + 57), 0);
        assert_eq!(px(&gray, w, ox + 30, oy), 0, "border edge");
        // Quiet zone: pure white inside the border (background was 200).
        assert_eq!(px(&gray, w, ox + 1, oy + 1), 255);
        assert_eq!(px(&gray, w, ox + 4, oy + 30), 255);
        assert_eq!(px(&gray, w, ox + 30, oy + 4), 255);
        // Just outside the badge the gray-200 background is untouched.
        assert_eq!(px(&gray, w, ox - 1, oy + 30), 200);
        assert_eq!(px(&gray, w, ox + 30, oy - 1), 200);
        assert_badge_modules(&gray, w, ox, oy, 4, &matrix);
    }

    #[test]
    fn stamp_survives_invert_and_both_encoders() {
        let (w, h) = (240i32, 300i32);
        let p = payload(123456, 42);
        let matrix = encode_payload(&p).unwrap();
        let rect = GrayRect::new(20, 30, 200, 220);
        // Simulate the worker: gray content -> dark-mode invert -> stamp.
        let mut gray = vec![128u8; (w * h) as usize];
        for v in gray.iter_mut() {
            *v = 255 - *v;
        }
        assert!(stamp_overlay(&mut gray, w, h, rect, &p, 4));
        let ox = 20 + 200 - 58 - 4;
        let oy = 30 + 220 - 58 - 4;
        // In the gray buffer the badge is already literal black/white.
        assert_badge_modules(&gray, w, ox, oy, 4, &matrix);
        for encoded in [
            encode_xtg(w as u16, h as u16, &gray),
            encode_xth(w as u16, h as u16, &gray),
        ] {
            let decoded = decode_page(&encoded).unwrap();
            assert_badge_modules(&decoded.pixels, w, ox, oy, 4, &matrix);
            assert_eq!(px(&decoded.pixels, w, ox, oy), 0, "border stays black");
            assert_eq!(px(&decoded.pixels, w, ox + 2, oy + 2), 255, "quiet zone stays white");
        }
    }

    #[test]
    fn bezel_guard_clamps_to_screen_inset() {
        assert_eq!(clamp_badge_origin(1000, 1000, 58, 480, 800), (416, 736));
        assert_eq!(clamp_badge_origin(-50, -50, 58, 480, 800), (6, 6));
        assert_eq!(clamp_badge_origin(100, 100, 58, 480, 800), (100, 100));
        // Landscape (swapped dims) clamps against the swapped size.
        assert_eq!(clamp_badge_origin(1000, 1000, 58, 800, 480), (736, 416));

        // Integration: an image running to the right/bottom screen edges
        // still gets a badge fully inside the 6 px guard.
        let (w, h) = (480i32, 800i32);
        let mut gray = vec![255u8; (w * h) as usize];
        let rect = GrayRect::new(400, 700, 80, 100);
        assert!(stamp_overlay(&mut gray, w, h, rect, &payload(1, 1), 4));
        let mut min_x = i32::MAX;
        let mut max_x = 0;
        let mut min_y = i32::MAX;
        let mut max_y = 0;
        for y in 0..h {
            for x in 0..w {
                if px(&gray, w, x, y) == 0 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        assert!(min_x >= BEZEL_GUARD_PX && min_y >= BEZEL_GUARD_PX, "badge min inset");
        assert!(
            max_x < w - BEZEL_GUARD_PX && max_y < h - BEZEL_GUARD_PX,
            "badge max inset: ({max_x},{max_y})"
        );
    }

    #[test]
    fn stamp_overlay_bails_for_off_page_preferred_badge() {
        // Regression (Sapiens pp.17-18): crengine reports the NEXT image
        // in the current page's range with a rect extending far below
        // the page (it is pushed to the next page). Its preferred badge
        // origin is hundreds of px out of bounds; clamping it used to
        // manufacture an orphan badge at the page's bottom-right corner
        // on both the text page and the image's own page.
        let (w, h) = (480i32, 800i32);
        for rect in [
            GrayRect::new(45, 630, 390, 610), // next image, starts near page bottom
            GrayRect::new(45, 332, 390, 610), // same image on the preceding text page
        ] {
            let mut gray = vec![200u8; (w * h) as usize];
            let before = gray.clone();
            assert!(
                !stamp_overlay(&mut gray, w, h, rect, &payload(1, 1), 4),
                "off-page preferred badge must bail for {rect:?}"
            );
            assert_eq!(gray, before, "bailed stamp must not touch the buffer");
        }
        // The same image fully on-page stamps normally...
        let mut gray = vec![255u8; (w * h) as usize];
        assert!(stamp_overlay(
            &mut gray,
            w,
            h,
            GrayRect::new(45, 20, 390, 610),
            &payload(1, 1),
            4
        ));
        // ...and an image flush with the screen edges still stamps via
        // the (2px) bezel clamp.
        let mut gray = vec![255u8; (w * h) as usize];
        assert!(stamp_overlay(
            &mut gray,
            w,
            h,
            GrayRect::new(400, 700, 80, 100),
            &payload(1, 1),
            4
        ));
        assert_eq!(px(&gray, w, 416, 736), 0, "clamped badge corner");
        // A centered image whose rect overflows the right edge by 30px
        // (real crengine geometry) still stamps: the preferred badge
        // intersects the page and clamps onto the visible image.
        let mut gray = vec![255u8; (w * h) as usize];
        assert!(stamp_overlay(
            &mut gray,
            w,
            h,
            GrayRect::new(70, 326, 440, 375),
            &payload(1, 1),
            4
        ));
        assert_eq!(px(&gray, w, 416, 639), 0, "overflow-clamped badge corner");
    }

    #[test]
    fn stamp_compact_bails_for_phantom_below_page_without_blanking() {
        let (w, h) = (480i32, 800i32);
        let mut gray = vec![200u8; (w * h) as usize];
        let before = gray.clone();
        assert!(!stamp_compact(
            &mut gray,
            w,
            h,
            GrayRect::new(40, 760, 400, 70),
            &payload(1, 1),
            4,
            CompactStyle::MinimalCard,
            &card_label_lines(1, "x", 10)
        ));
        assert!(!stamp_compact(
            &mut gray,
            w,
            h,
            GrayRect::new(100, 780, 58, 62),
            &payload(1, 1),
            4,
            CompactStyle::BareSquare,
            &[]
        ));
        assert_eq!(gray, before, "phantom compact stamp must not blank anything");
    }

    #[test]
    fn stamp_overlay_rejects_small_rects_and_bad_buffers() {
        let (w, h) = (240i32, 240i32);
        let mut gray = vec![255u8; (w * h) as usize];
        let before = gray.clone();
        assert!(!stamp_overlay(
            &mut gray,
            w,
            h,
            GrayRect::new(10, 10, 40, 40),
            &payload(1, 1),
            4
        ));
        assert_eq!(gray, before, "rejected stamp must not touch the buffer");
        assert!(stamp_overlay(
            &mut gray,
            w,
            h,
            GrayRect::new(10, 10, 200, 200),
            &payload(1, 1),
            4
        ));
        let mut bad = vec![255u8; 10];
        assert!(!stamp_overlay(&mut bad, w, h, GrayRect::new(0, 0, 200, 200), "x", 4));
    }

    #[test]
    fn stamp_compact_bare_square_centers_badge() {
        let (w, h) = (480i32, 800i32);
        let mut gray = vec![200u8; (w * h) as usize];
        let p = payload(482910, 3);
        let rect = GrayRect::new(100, 100, 200, 62);
        assert!(stamp_compact(
            &mut gray,
            w,
            h,
            rect,
            &p,
            4,
            CompactStyle::BareSquare,
            &[]
        ));
        // Rect blanked white, background outside untouched.
        assert_eq!(px(&gray, w, 100, 100), 255);
        assert_eq!(px(&gray, w, 99, 100), 200);
        // Badge centered: origin (100 + (200-58)/2, 100 + (62-58)/2) = (171, 102).
        assert_eq!(px(&gray, w, 171, 102), 0);
        assert_eq!(px(&gray, w, 171 + 57, 102 + 57), 0);
        let matrix = encode_payload(&p).unwrap();
        assert_badge_modules(&gray, w, 171, 102, 4, &matrix);
    }

    #[test]
    fn stamp_compact_minimal_card_border_badge_and_label() {
        let (w, h) = (480i32, 800i32);
        let mut gray = vec![200u8; (w * h) as usize];
        let p = payload(482910, 4);
        let rect = GrayRect::new(40, 100, 400, 70);
        let lines = card_label_lines(4, "A red fox jumps over the lazy dog", 12);
        assert!(stamp_compact(
            &mut gray,
            w,
            h,
            rect,
            &p,
            4,
            CompactStyle::MinimalCard,
            &lines
        ));
        // Card border around the full rect.
        assert_eq!(px(&gray, w, 40, 100), 0);
        assert_eq!(px(&gray, w, 439, 100), 0);
        assert_eq!(px(&gray, w, 40, 169), 0);
        assert_eq!(px(&gray, w, 439, 169), 0);
        // Interior blanked white (badge pad area).
        assert_eq!(px(&gray, w, 42, 102), 255);
        // Badge at left pad x=46, vertically centered y=106.
        assert_eq!(px(&gray, w, 46, 106), 0);
        assert_eq!(px(&gray, w, 46 + 57, 106 + 57), 0);
        let matrix = encode_payload(&p).unwrap();
        assert_badge_modules(&gray, w, 46, 106, 4, &matrix);
        // Label ink exists to the right of the badge, inside the card.
        let mut ink = 0usize;
        for y in 101..169 {
            for x in (46 + 58 + 8)..439 {
                if px(&gray, w, x, y) == 0 {
                    ink += 1;
                }
            }
        }
        assert!(ink > 50, "label should draw ink, found {ink}");
    }

    #[test]
    fn card_label_lines_truncate_and_uppercase() {
        assert_eq!(card_label_lines(4, "", 20), vec!["IMG 04".to_string()]);
        assert_eq!(
            card_label_lines(7, "  a   red  fox ", 20),
            vec!["IMG 07".to_string(), "A RED FOX".to_string()]
        );
        // Typographic punctuation is normalized to ASCII for the bitmap font.
        assert_eq!(
            card_label_lines(9, "l’homme — “test” – ok", 30),
            vec!["IMG 09".to_string(), "L'HOMME - \"TEST\" - OK".to_string()]
        );
        // Mostly unsupported non-ASCII alt: second line omitted entirely.
        assert_eq!(
            card_label_lines(3, "这是一个中文标题", 30),
            vec!["IMG 03".to_string()]
        );
        // Generic boilerplate alts and bare filenames show no second line.
        for generic in ["image", "Image", "IMG", "photo", "f002a.jpg", "diagram.PNG"] {
            assert_eq!(
                card_label_lines(4, generic, 20),
                vec!["IMG 04".to_string()],
                "generic alt {generic:?} must be filtered"
            );
        }
        let lines = card_label_lines(12, "abcdefghijklmnopqrstuvwxyz", 10);
        assert_eq!(lines[0], "IMG 12");
        assert_eq!(lines[1], "ABCDEFG...");
        assert_eq!(lines[1].chars().count(), 10);
    }
}
