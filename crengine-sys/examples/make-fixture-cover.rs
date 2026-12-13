//! Generates `tests/fixtures/mini-cover.epub`: a minimal EPUB with a
//! cover image (OPF guide `type="cover"` + `properties="cover-image"`)
//! followed by a single chapter. With the cover rendered as file page
//! 0, the Chapter 1 TOC entry points at file page 1 — the smoke test
//! asserts the wrapper reports exactly that (no extra cover offset).
//!
//! Run: cargo run -p crengine-sys --example make-fixture-cover

use std::io::Write;
use std::path::PathBuf;

use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

/// Full-screen white cover image (480x800 JPEG next to this file;
/// crengine rejects/flattens degenerate tiny images as covers).
const COVER_IMG: &[u8] = include_bytes!("cover-480x800.jpg");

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
    <dc:identifier id="BookID">urn:uuid:33333333-3333-4444-5555-666666666666</dc:identifier>
    <dc:title>Cover Fixture Book</dc:title>
    <dc:creator opf:role="aut">Fixture Author</dc:creator>
    <dc:language>en</dc:language>
    <meta name="cover" content="cover-image"/>
  </metadata>
  <manifest>
    <item id="cover" href="cover.xhtml" media-type="application/xhtml+xml"/>
    <item id="cover-image" href="cover.jpg" media-type="image/jpeg" properties="cover-image"/>
    <item id="titlepage" href="title.xhtml" media-type="application/xhtml+xml"/>
    <item id="chapter1" href="chapter1.xhtml" media-type="application/xhtml+xml"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
  </manifest>
  <spine toc="ncx">
    <itemref idref="cover"/>
    <itemref idref="titlepage"/>
    <itemref idref="chapter1"/>
  </spine>
  <guide>
    <reference type="cover" title="Cover" href="cover.xhtml"/>
  </guide>
</package>
"#;

const COVER_XHTML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Cover</title></head>
<body><img src="cover.jpg" alt="Cover"/></body>
</html>
"#;

const TITLE_XHTML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Title Page</title></head>
<body><h1>Cover Fixture Book</h1><p>by Fixture Author</p></body>
</html>
"#;

const CHAPTER1_XHTML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Chapter 1</title><style>h1 { page-break-before: always; }</style></head>
<body>
<h1>Chapter 1</h1>
<p>Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.</p>
</body>
</html>
"#;

const TOC_NCX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head>
    <meta name="dtb:uid" content="urn:uuid:33333333-3333-4444-5555-666666666666"/>
    <meta name="dtb:depth" content="1"/>
    <meta name="dtb:totalPageCount" content="0"/>
    <meta name="dtb:maxPageNumber" content="0"/>
  </head>
  <docTitle><text>Cover Fixture Book</text></docTitle>
  <navMap>
    <navPoint id="nav1" playOrder="1">
      <navLabel><text>Chapter 1</text></navLabel>
      <content src="chapter1.xhtml"/>
    </navPoint>
  </navMap>
</ncx>
"#;

fn main() -> std::io::Result<()> {
    let out: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/mini-cover.epub");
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
    zw.start_file("OEBPS/cover.xhtml", deflated)?;
    zw.write_all(COVER_XHTML.as_bytes())?;
    zw.start_file("OEBPS/cover.jpg", deflated)?;
    zw.write_all(COVER_IMG)?;
    zw.start_file("OEBPS/title.xhtml", deflated)?;
    zw.write_all(TITLE_XHTML.as_bytes())?;
    zw.start_file("OEBPS/chapter1.xhtml", deflated)?;
    zw.write_all(CHAPTER1_XHTML.as_bytes())?;
    zw.start_file("OEBPS/toc.ncx", deflated)?;
    zw.write_all(TOC_NCX.as_bytes())?;
    zw.finish()?;
    println!("wrote {}", out.display());
    Ok(())
}
