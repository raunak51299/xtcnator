# Companion Image Code Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Optional ECC200 DataMatrix stamps (Overlay / CodeOnlyCompact) + `.xtcimg` sidecar export, default Off, preview-identical, formats untouched.

**Architecture:** `xtc-core::companion` (pure Rust + `datamatrix`): payload/book-id, 12×12 encode, badge/card stamping, bezel clamp, label font. `src::companion`: EPUB catalog scan (identity/dims/cover), CodeOnly placeholder-EPUB rewrite, `.xtcimg` builder. `crengine-sys`: `xtc_book_image_rects_ex` (rect+src+alt). Worker: stamp after invert/progress, engine-source switching for CodeOnly, layout-key cache for Overlay toggles. Settings flattened like Progress; UI group in the Images/Output area of the settings panel.

**Tech Stack:** Rust, egui, zip crate (already a dep), `datamatrix` 0.4 (new, pure Rust).

**Spec:** `docs/superpowers/specs/2026-12-23-companion-image-code-design.md`

## Global Constraints

- Default Off must be byte-identical to current behavior (no stamp, no sidecar, no layout change).
- Stamps are literal 0/255 after dither+invert; never dithered, never inverted by Dark Mode.
- `xtc-core` zero C deps; no container/XTCZ format change; no new MSYS2 packages.
- Sidecar written only by Export/ExportAll, never during preview runs.

---

### Task 1: `xtc-core::companion` — payload, matrix, badge/card stamping

**Files:**
- Create: `xtc-core/src/companion.rs`; Modify: `xtc-core/src/lib.rs`, `xtc-core/Cargo.toml` (`datamatrix = "0.4"`)

**Interfaces:**
- Produces: `CompanionMode::{Off,OverlayOnImage,CodeOnlyCompact}` (+stable strings), `CompactStyle::{BareSquare,MinimalCard}`, `CompanionSettings{mode,keep_cover,module_scale,compact_style,min_width,min_height}` (Default = Off/true/4/MinimalCard/160/120, `scale()` clamps to 3|4)
- `crc32(bytes)`, `book_id_for_bytes(bytes) -> u32` (%1_000_000), `payload(book_id,image_id) -> String` (`{:06}{:04}`)
- `encode_payload(payload,&str) -> Option<[[bool;12];12]>` via `datamatrix` Square12; `badge_size(scale)`, `compact_height(style,scale)` (BareSquare badge+4, MinimalCard 70)
- `GrayRect{x,y,w,h}`, `clamp_badge_origin(x,y,badge,page_w,page_h)->(i32,i32)`, `stamp_overlay(gray,w,h,rect,payload,scale)->bool`, `stamp_compact(gray,w,h,rect,payload,scale,style,label_lines:&[String])->bool`

- [x] **Step 1: Tests first** — crc32 known vector; payload format; encode→`DataMatrix::decode` roundtrip (12×12); badge 58/44px, border+quiet zone+module blocks; stamping after invert survives XTG+XTH encode/decode at pure 0/255; bezel clamp at right/bottom edges; too-small rect no-op; BareSquare centering; MinimalCard border/badge-left/label pixels.
- [x] **Step 2: Run** `cargo test -p xtc-core companion` — red.
- [x] **Step 3: Implement** (GF placement is the crate's job; orientation verified by the decode roundtrip test).
- [x] **Step 4: Run** — green.

### Task 2: Wrapper `_ex` rects + Engine layout cache

**Files:**
- Modify: `crengine-sys/wrapper.h`, `crengine-sys/wrapper.cpp` (collector gains src/alt/figcaption; shared page-image collection; old API kept), `crengine-sys/src/lib.rs`, `src/engine.rs` (`ImageRectInfo`, `image_rects_ex`, `apply_layout`/`cached_page_count`, `Typography: PartialEq`)

**Interfaces:**
- Produces: `xtc_book_image_rects_ex(book,page,out,cap,src_buf,src_stride,alt_buf,alt_stride)->n`; `Engine::image_rects_ex(i)->Vec<ImageRectInfo>`; `Engine::apply_layout(device,&Typography,aa,hint)->bool changed`; `Engine::cached_page_count()->Option<usize>` (set by `paginate()`).

- [x] **Step 1: Test** — mini fixture page with image: `_ex` rect src contains `image1.png`, alt `Fixture image`.
- [x] **Step 2:** Implement collector (attrs `src`/`href`/xlink, `alt`, ancestor `figure>figcaption` text) + generated-cover empty-src entry.
- [x] **Step 3:** Layout cache: identical (device,typography incl. resolved margins/hyph,rendering) reapplies nothing and `cached_page_count` is reused by the worker.

### Task 3: `src::companion` — catalog, prepared EPUB, sidecar builder

**Files:**
- Create: `src/companion.rs`; Modify: `src/main.rs` (`mod companion;`)

**Interfaces:**
- Produces: `CatalogImage{id,archive_path,alt,width,height}`, `EpubCatalog{book_id,images,cover_path}`, `scan_epub(path,&CompanionSettings)->Result<EpubCatalog>` (qualifying only), `PreparedEpub` (temp guard + path + catalog) via `prepare_compact_epub(path,&catalog,&CompanionSettings)`, placeholder rewriting (img + single-image svg, `!important` inline + `<style>`), `image_dimensions(bytes)`, `resolve_in_archive(...)`, `placeholder_id_from_src(src)->Option<u32>`
- `CompanionImageRecord{id,archive_path,alt,page,chapter}`, `build_xtcimg_bytes(epub_path,book_id,title,author,records)->Result<Vec<u8>,String>` (Stored), `sidecar_path_for(book_dest)->PathBuf`

- [x] **Step 1: Tests first** — temp EPUB (zip writer): dedup by path, small-image skip, cover keep/exclude, figcaption>alt, svg occurrence, dims parser (png/jpeg/gif/webp), prepared EPUB contents (ph entries, OPF manifest, untouched small img), sidecar Stored+manifest JSON+verbatim bytes.
- [x] **Step 2: Run** `cargo test companion` — red; **Step 3:** implement; **Step 4:** green.

### Task 4: Settings + worker wiring + export

**Files:**
- Modify: `src/settings.rs` (flattened `companion_*` fields, defaults, clamp/map, tests), `src/worker.rs` (`ConvertSettings.companion`, state catalog/prepared caches, ensure-engine-source, stamp/records in `run_conversion`, sidecar in `do_export`/`do_export_all`, completed snapshot fields), `src/export.rs` if helpers land there

- [x] **Step 1: Tests** — old settings JSON defaults (Off), roundtrip/map/clamp; worker integration on a temp EPUB with a real 480×400 PNG: Overlay page differs from Off only by a pure black/white badge (decode check), CodeOnly page count ≤ Off and badge present, no `.xtcimg` written by preview runs.
- [x] **Step 2–4:** Implement: stamp after progress (post-invert), chapter/page recording, Export writes `<stem>.xtcimg` after the book (cancel-checked), ExportAll adds sibling sidecar entries, `source_path` threaded into `run_conversion`/`CompletedBook`.
- [x] **Step 5: Run** `cargo test --workspace` — green (update default-sensitive asserts consciously).

### Task 5: UI panel + docs + ship verification

**Files:**
- Modify: `src/app.rs` (Companion group after dither strength: mode combo, keep-cover, scale combo, style combo (CodeOnly only), min-size sliders; sub-options enabled only when mode≠Off; changes `mark_dirty`; snapshot mapping), `README.md` (feature bullet + sidecar naming)

- [x] **Step 1:** UI + snapshot test extension.
- [x] **Step 2:** Full verification: MSYS2 packages present (`C:\msys64\mingw64\bin` on PATH), fresh `scripts\build-crengine.ps1`, `cargo test`, `cargo build --release`; manual-equivalent check: convert a fixture EPUB in Overlay+CodeOnly via worker tests and decode pages to confirm badge geometry.
