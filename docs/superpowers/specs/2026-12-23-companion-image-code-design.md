# Companion Image Code (`.xtcimg`) — Design

- **Date:** 2026-12-23
- **Status:** Approved (user spec, this document records the builder choices it left open)
- **Project root:** `xtc-converter/`

## Intent and why

Xteink X4 (480×800) / X3 (528×792) e-readers running CrossPoint render monochrome
pages. Full-color illustrations in an EPUB degrade to dithered gray. A reader can
scan a tiny code printed on the page with an offline Android companion app and
view the original full-color image there. The converter therefore optionally
stamps a scannable ECC200 DataMatrix that encodes *where* the original lives in a
sidecar bundle (`.xtcimg`), without changing the `.xtc`/`.xtch` formats.

## Goals

- G1 Persisted setting (default **Off** = byte-identical current behavior):
  `OverlayOnImage`, `CodeOnlyCompact`; sub-options keep-cover (default on),
  module scale 3/4 px (default 4), compact style
  `BareSquare`/`MinimalCard` (default), min image size (default 160×120).
- G2 Code: ECC200 DataMatrix 12×12, payload `BBBBBBIIII`
  (book id = 6 digits derived from the EPUB's CRC-32 and the image numbering
  version; image id 1-based, deduplicated by EPUB archive path and assigned to
  every paginated image before size/cover filtering, so ids can have gaps but
  never move when settings change), 1-module white quiet zone, 1 px black hairline border,
  stamped post-dither and post-invert at literal black/white in 1-bit and 2-bit.
- G3 `CodeOnlyCompact` collapses qualifying images *before* pagination so text
  reflows; the code/card is stamped pixel-crisp after layout from the reported
  placeholder rect.
- G4 Export (only on real export, never preview) writes `<book_stem>.xtcimg`
  next to the `.xtc`/`.xtch` (and as a sibling entry in ExportAll ZIPs):
  `Stored` ZIP with `manifest.json` + verbatim original image bytes.
- G5 Preview parity: preview decodes exact exported bytes, so all modes/styling
  choices show accurately; Off↔Overlay toggles skip re-pagination when layout
  inputs are unchanged.

## Non-goals / anti-goals

- No Android app, no URL/online lookup, no change to XTC/XTCH/XTCZ or CrossPoint.
- No codes for CSS background images (crengine does not report them as image
  nodes), external (`http(s):`/`data:`) images, or images below the min size.
- Anti-goal: a stamp that dithering/invert/rotation could blur or invert away.

## Constraints

- `xtc-core` stays pure Rust with zero C dependencies (`datamatrix` 0.4 is pure
  Rust; MSYS2 MinGW64 GNU build unchanged otherwise).
- Existing worker invariants hold: a cancelled/failed run never replaces the
  exportable snapshot; export bytes ≡ preview bytes.

## Approaches considered

- **A. Pre-layout compaction in Rust (chosen for CodeOnly):** scan the EPUB,
  rewrite qualifying `<img>` and single-image `<svg><image/></svg>` to a
  fixed-height placeholder `<img>` (distinct `xtcimg/phNNNN.png` per image id,
  inline `!important` size CSS + injected stylesheet rule), then let crengine
  lay out the blank box and report its rect. crengine's `!important` support and
  `getStyledImageSize` (both CSS width+height win over intrinsic size) make the
  box exact; the 1×1 placeholder is never resampled into the stamp.
- **B. DOM/CSS mutation inside `crengine-sys`:** hide/shrink nodes via ldom
  before pagination. Rejected: node mutation + style recomputation is fragile in
  crengine-ng, widens the C++ surface, and identity (archive path, caption) is
  harder to obtain than from the EPUB itself.
- **C. Post-render blanking only:** rejected — leaves full-height whitespace,
  violating the reflow requirement.

For identity in Overlay mode: the wrapper gains `xtc_book_image_rects_ex`
(rect + authored `src` + `alt`/figcaption text per node); matching rects to the
Rust catalog by resolved/suffix path is strictly more reliable than pure
document-order matching, which is kept only as the resolution fallback.

## Design

### Stamp (`xtc-core::companion`)

Badge pixel size `(12 + 2) * scale + 2` (58 px @4, 44 px @3): 1 px black
border, 1-module white quiet zone, modules at integer scale. Overlay stamps at
the image rect's bottom-right, clamped by the bezel guard (badge stays ≥6 px
inside the screen rectangle). Compact stamps blank the placeholder rect to
white, then: `BareSquare` centers the badge; `MinimalCard` draws a 1 px card
border (70 px tall, full placeholder width), badge at left (6 px pad,
vertically centered), and a crisp bitmap-font label (`IMG NN` + truncated
alt/caption) to its right.

### Catalog (`src::companion`)

Parse container.xml/OPF (cover via `<meta name="cover">`, `cover-image`
property, guide cover), walk the spine in order, collect `<img>` and
single-image `<svg>` occurrences with archive-resolved path, alt/figcaption
text, and intrinsic dimensions parsed from PNG/JPEG/GIF/WebP/BMP headers.
Qualifying = intrinsic size ≥ min size, not an external image, and not the
cover when keep-cover is on; ids assigned in first-appearance order among
qualifying images (cap 9999).

### Worker integration

`ConvertSettings.companion` drives three paths. Off: untouched pipeline.
Overlay: layout source is the original EPUB (no re-pagination on toggle — the
`Engine` caches its applied layout key and skips `set_*`/paginate when only
companion overlay fields changed). CodeOnly: the engine is reopened on a
temporary prepared EPUB (all entries verbatim except rewritten spine HTML,
injected placeholder CSS/images and OPF manifest items), so pagination reflows;
the temp lives in worker state while the engine is open on it.

Stamp order per page: render → dither image rects → negative invert → progress
bar → companion stamp (literal 0/255, so invert cannot flip it) → 180° rotate →
encode. First stamped page + containing top-level chapter are recorded per
image id into the completed snapshot for the manifest.

### Sidecar (`.xtcimg`)

Naming convention (builder choice): **`<exported_book_stem>.xtcimg`** next to
the exported book (the 6-digit book id is inside the payload/manifest, not the
filename). `Stored` ZIP: `manifest.json`
`{version, book_id, title, author, images:[{id, file, page, chapter, alt}]}` and
`img/NNNN.<ext>` entries copied byte-for-byte from the EPUB archive. Title/author
follow the same export-time overrides as the container. In ExportAll, the
sidecar rides in the batch ZIP as `<stem>.xtcimg` beside `<stem>.xtc[ h]`.

### Generated cover page

An EPub's crengine-generated full-page cover reports an empty-src full-page
rect. With keep-cover on it is never stamped/hidden. With it off, Overlay
stamps the cover payload; CodeOnly blanks the page and stamps a centered
code/card (documented limitation: the generated cover is drawn by crengine
from the OPF cover item, so it cannot be layout-collapsed like spine images).

## Decided vs left to the builder

Decided by the user spec: modes/defaults, payload, badge geometry, stamp order,
bezel guard, Stored sidecar + manifest schema, preview parity, test list.
Builder choices: Rust preprocessing (A above), wrapper `_ex` API shape,
`<book_stem>.xtcimg` naming, 5×7 bitmap label font in `xtc-core` (no new font
dep), layout-key caching inside `Engine` for the no-repagination requirement.
