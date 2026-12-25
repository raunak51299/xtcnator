use crengine_sys::*;

fn fixture() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/mini.epub")
}

#[test]
fn opens_fixture_and_renders() {
    unsafe {
        let path = std::ffi::CString::new(fixture().to_str().unwrap()).unwrap();
        let empty = std::ffi::CString::new("").unwrap();
        let book = xtc_book_open(path.as_ptr(), empty.as_ptr(), empty.as_ptr());
        assert!(!book.is_null());
        xtc_book_set_screen(book, 480, 800, 220);
        assert_eq!(xtc_book_paginate(book), 0);
        let pages = xtc_book_page_count(book);
        assert!(pages > 0);
        let mut w = 0; let mut h = 0;
        let buf = xtc_book_render_page(book, 0, &mut w, &mut h);
        assert!(!buf.is_null());
        assert_eq!((w, h), (480, 800));
        xtc_book_close(book);
    }
}

#[test]
fn reads_metadata_and_toc() {
    unsafe {
        let path = std::ffi::CString::new(fixture().to_str().unwrap()).unwrap();
        let empty = std::ffi::CString::new("").unwrap();
        let book = xtc_book_open(path.as_ptr(), empty.as_ptr(), empty.as_ptr());
        assert!(!book.is_null());
        let mut title = [0i8; 256];
        let mut author = [0i8; 256];
        let mut lang = [0i8; 32];
        xtc_book_metadata(book, title.as_mut_ptr(), 256, author.as_mut_ptr(), 256, lang.as_mut_ptr(), 32);
        let title = std::ffi::CStr::from_ptr(title.as_ptr()).to_str().unwrap();
        assert_eq!(title, "Fixture Book");
        let mut pages = [0i32; 32];
        let mut depths = [0u8; 32];
        let mut titles = vec![0u8; 32 * 128];
        let n = xtc_book_toc(book, titles.as_mut_ptr() as *mut i8, 128, pages.as_mut_ptr(), depths.as_mut_ptr(), 32);
        assert_eq!(n, 2);
        // mini.epub's NCX is flat: both entries are top-level.
        assert_eq!([depths[0], depths[1]], [0, 0]);
        // NULL depths are tolerated (depths simply not written).
        let n = xtc_book_toc(book, titles.as_mut_ptr() as *mut i8, 128, pages.as_mut_ptr(), std::ptr::null_mut(), 32);
        assert_eq!(n, 2);
        xtc_book_close(book);
    }
}

fn render_first_page(fixture_name: &str) -> Vec<u8> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let epub = root.join("tests/fixtures").join(fixture_name);
    let fonts = root.join("assets/fonts");
    unsafe {
        let epub_c = std::ffi::CString::new(epub.to_str().unwrap()).unwrap();
        let fonts_c = std::ffi::CString::new(fonts.to_str().unwrap()).unwrap();
        let empty = std::ffi::CString::new("").unwrap();
        let book = xtc_book_open(epub_c.as_ptr(), fonts_c.as_ptr(), empty.as_ptr());
        assert!(!book.is_null(), "open {fixture_name}");
        xtc_book_set_screen(book, 480, 800, 220);
        xtc_book_set_typography(
            book, empty.as_ptr(), 36, 120, 20, 20, 20, 20, -1, empty.as_ptr(), 0, 400, 100, 1,
        );
        assert_eq!(xtc_book_paginate(book), 0, "paginate {fixture_name}");
        let mut w = 0;
        let mut h = 0;
        let buf = xtc_book_render_page(book, 0, &mut w, &mut h);
        assert!(!buf.is_null(), "render {fixture_name}");
        let page = std::slice::from_raw_parts(buf, (w * h) as usize).to_vec();
        xtc_book_close(book);
        page
    }
}

/// The fixture chapters pin `font-family: "Lucida Sans", serif`; Lucida
/// Sans has no U+2212 MINUS SIGN glyph, so the minus in `minus.epub` can
/// only come from crengine's per-glyph fallback font. If fallback does
/// not supply it, the page renders identically to `question-minus.epub`
/// (same text with a literal '?').
#[test]
fn minus_sign_uses_fallback_font() {
    let minus = render_first_page("minus.epub");
    let question = render_first_page("question-minus.epub");
    assert!(
        minus != question,
        "U+2212 rendered identically to '?': fallback font did not supply the minus glyph"
    );
}

/// `mini-cover.epub` has a cover image (generated cover = file page
/// 0) followed by a title page and Chapter 1, whose heading renders
/// on file page 1. crengine's TOC page numbers already count the
/// cover page in the paginated page list, so the wrapper must report
/// 1 without adding a further cover offset (doing so made every
/// chapter land one page late on device).
#[test]
fn toc_start_pages_are_cover_inclusive_file_indices() {
    let epub = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/mini-cover.epub");
    unsafe {
        let path = std::ffi::CString::new(epub.to_str().unwrap()).unwrap();
        let empty = std::ffi::CString::new("").unwrap();
        let book = xtc_book_open(path.as_ptr(), empty.as_ptr(), empty.as_ptr());
        assert!(!book.is_null(), "open mini-cover.epub");
        xtc_book_set_screen(book, 480, 800, 220);
        assert_eq!(xtc_book_paginate(book), 0, "paginate mini-cover.epub");
        let mut starts = [0i32; 4];
        let mut depths = [0u8; 4];
        let mut titles = vec![0u8; 4 * 256];
        let n = xtc_book_toc(
            book,
            titles.as_mut_ptr() as *mut i8,
            256,
            starts.as_mut_ptr(),
            depths.as_mut_ptr(),
            4,
        );
        xtc_book_close(book);
        assert_eq!(n, 1, "expected one TOC entry, got {n}");
        let title = std::ffi::CStr::from_ptr(titles.as_ptr() as *const i8).to_str().unwrap();
        assert_eq!(title, "Chapter 1");
        assert_eq!(
            starts[0], 1,
            "Chapter 1 heading is on file page 1 (cover is page 0); wrapper must not add a cover offset"
        );
    }
}

/// Landscape pages are a single full-width column: crengine's default
/// two-column spread only had its first column drawn.
#[test]
fn landscape_text_spans_the_page_width() {
    unsafe {
        let path = std::ffi::CString::new(fixture().to_str().unwrap()).unwrap();
        let empty = std::ffi::CString::new("").unwrap();
        let book = xtc_book_open(path.as_ptr(), empty.as_ptr(), empty.as_ptr());
        assert!(!book.is_null());
        xtc_book_set_screen(book, 800, 480, 220);
        xtc_book_set_typography(
            book, empty.as_ptr(), 26, 120, 20, 20, 20, 20, -1, empty.as_ptr(), 0, 400, 100, 1,
        );
        assert_eq!(xtc_book_paginate(book), 0);
        let mut w = 0;
        let mut h = 0;
        let buf = xtc_book_render_page(book, 0, &mut w, &mut h);
        assert!(!buf.is_null());
        let page = std::slice::from_raw_parts(buf, (w * h) as usize);
        let rightmost_ink = page
            .chunks(w as usize)
            .filter_map(|row| row.iter().rposition(|&v| v < 128))
            .max()
            .expect("page has ink");
        xtc_book_close(book);
        assert!(rightmost_ink > 600, "text stops at x={rightmost_ink} of 800");
    }
}

#[test]
fn bad_path_returns_null() {
    unsafe {
        let path = std::ffi::CString::new("Z:/does/not/exist.epub").unwrap();
        let empty = std::ffi::CString::new("").unwrap();
        assert!(xtc_book_open(path.as_ptr(), empty.as_ptr(), empty.as_ptr()).is_null());
    }
}
