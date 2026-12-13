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

#[test]
fn bad_path_returns_null() {
    unsafe {
        let path = std::ffi::CString::new("Z:/does/not/exist.epub").unwrap();
        let empty = std::ffi::CString::new("").unwrap();
        assert!(xtc_book_open(path.as_ptr(), empty.as_ptr(), empty.as_ptr()).is_null());
    }
}
