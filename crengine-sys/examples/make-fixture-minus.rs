//! Generates `tests/fixtures/minus.epub` and
//! `tests/fixtures/question-minus.epub`: minimal EPUB 2 books whose single
//! chapter is identical except one character — U+2212 MINUS SIGN in the
//! first, ASCII '?' in the second. The chapter CSS pins
//! `font-family: "Lucida Sans", serif` (a Windows system font that has no
//! U+2212 glyph), so the smoke test can tell whether crengine's per-glyph
//! fallback font supplied the minus sign: if it does not, the two books
//! render pixel-identical pages.
//!
//! Run: cargo run -p crengine-sys --example make-fixture-minus

use std::io::Write;
use std::path::PathBuf;

use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

const CONTAINER_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;

const CONTENT_OPF: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="BookID">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:identifier id="BookID">urn:uuid:22222222-2222-3333-4444-555555555555</dc:identifier>
    <dc:title>Minus Fixture</dc:title>
    <dc:creator opf:role="aut">Fixture Author</dc:creator>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="chapter1" href="chapter1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
  </manifest>
  <spine toc="ncx">
    <itemref idref="chapter1"/>
  </spine>
</package>
"#;

const TOC_NCX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head>
    <meta name="dtb:uid" content="urn:uuid:22222222-2222-3333-4444-555555555555"/>
    <meta name="dtb:depth" content="1"/>
    <meta name="dtb:totalPageCount" content="0"/>
    <meta name="dtb:maxPageNumber" content="0"/>
  </head>
  <docTitle><text>Minus Fixture</text></docTitle>
  <navMap>
    <navPoint id="nav1" playOrder="1">
      <navLabel><text>Chapter 1</text></navLabel>
      <content src="chapter1.xhtml"/>
    </navPoint>
  </navMap>
</ncx>
"#;

fn chapter_xhtml(minus_char: char) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter 1</title>
<style>body {{ font-family: "Lucida Sans", serif; }}</style>
</head>
<body>
<p>Equation: x = 15 {minus_char} 8 and y {minus_char} 3 = 41.</p>
<p>Plain text follows here with enough words to fill the first page nicely for rendering.</p>
</body>
</html>
"#
    )
}

fn write_book(out: PathBuf, minus_char: char) -> std::io::Result<()> {
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create(&out)?;
    let mut zw = zip::ZipWriter::new(file);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zw.start_file("mimetype", stored)?;
    zw.write_all(b"application/epub+zip")?;
    zw.start_file("META-INF/container.xml", deflated)?;
    zw.write_all(CONTAINER_XML.as_bytes())?;
    zw.start_file("OEBPS/content.opf", deflated)?;
    zw.write_all(CONTENT_OPF.as_bytes())?;
    zw.start_file("OEBPS/chapter1.xhtml", deflated)?;
    zw.write_all(chapter_xhtml(minus_char).as_bytes())?;
    zw.start_file("OEBPS/toc.ncx", deflated)?;
    zw.write_all(TOC_NCX.as_bytes())?;
    zw.finish()?;
    println!("wrote {}", out.display());
    Ok(())
}

fn main() -> std::io::Result<()> {
    let dir: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
    write_book(dir.join("minus.epub"), '\u{2212}')?;
    write_book(dir.join("question-minus.epub"), '?')?;
    Ok(())
}
