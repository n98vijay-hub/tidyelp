//! Reads the text of a document on this computer so Pip can tell what it is.
//!
//! Supported: plain text (.txt, .csv, .md), Word (.docx) and PDF.
//! The text is used once, to pick a folder, and is never stored or sent anywhere.
//!
//! Documents from the internet can be broken or built to cause trouble, so:
//! - files over 25 MB are skipped;
//! - only the first pages of a PDF and the first 4 MB of a Word file's text are read
//!   (a small zip can expand to gigabytes);
//! - PDF and Word files are read on a separate thread with a time limit, so a
//!   file that makes the reader hang or crash only means "no text", never a
//!   frozen or crashed app.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

/// Larger documents are classified by name only.
pub const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;
/// At most this much text is returned.
pub const MAX_TEXT_CHARS: usize = 64 * 1024;
const MAX_XML_BYTES: u64 = 4 * 1024 * 1024;
const PDF_PAGES: u32 = 5;
const TIME_LIMIT: Duration = Duration::from_secs(5);

fn ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// The start of a document's text, or None if the type isn't supported, the
/// file is too big, or it couldn't be read in time.
pub fn text(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let out = match ext(path).as_str() {
        "txt" | "csv" | "md" => {
            let mut buf = Vec::new();
            fs::File::open(path)
                .ok()?
                .take(MAX_TEXT_CHARS as u64 * 4)
                .read_to_end(&mut buf)
                .ok()?;
            Some(String::from_utf8_lossy(&buf).into_owned())
        }
        "docx" => isolated(fs::read(path).ok()?, docx_text),
        "pdf" => isolated(fs::read(path).ok()?, pdf_text),
        _ => None,
    }?;
    let out: String = out.chars().take(MAX_TEXT_CHARS).collect();
    (!out.trim().is_empty()).then_some(out)
}

/// Runs a reader on its own thread. A panic ends only that thread, and a
/// reader that takes too long is abandoned.
fn isolated(bytes: Vec<u8>, read: fn(&[u8]) -> Option<String>) -> Option<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("tidyelp-extract".into())
        .spawn(move || {
            let _ = tx.send(read(&bytes));
        })
        .ok()?;
    rx.recv_timeout(TIME_LIMIT).ok().flatten()
}

/// Text of a Word document: the paragraphs of word/document.xml.
pub fn docx_text(bytes: &[u8]) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let entry = zip.by_name("word/document.xml").ok()?;
    let mut xml = Vec::new();
    entry.take(MAX_XML_BYTES).read_to_end(&mut xml).ok()?;
    Some(xml_text(&String::from_utf8_lossy(&xml)))
}

/// Strips XML tags, ends a line at each paragraph, and decodes the basic entities.
fn xml_text(xml: &str) -> String {
    let mut out = String::new();
    let mut tag = String::new();
    let mut in_tag = false;
    for c in xml.chars() {
        match (in_tag, c) {
            (false, '<') => {
                in_tag = true;
                tag.clear();
            }
            (true, '>') => {
                in_tag = false;
                if tag == "/w:p" || tag.starts_with("w:br") || tag.starts_with("w:tab") {
                    out.push(if tag == "/w:p" { '\n' } else { ' ' });
                }
            }
            (true, c) => tag.push(c),
            (false, c) => out.push(c),
        }
        if out.len() > MAX_TEXT_CHARS * 4 {
            break;
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Text of the first pages of a PDF.
pub fn pdf_text(bytes: &[u8]) -> Option<String> {
    let doc = lopdf::Document::load_mem(bytes).ok()?;
    let pages: Vec<u32> = doc.get_pages().keys().copied().take(PDF_PAGES as usize).collect();
    let mut out = String::new();
    for p in pages {
        if let Ok(t) = doc.extract_text(&[p]) {
            out.push_str(&t);
            out.push('\n');
        }
        if out.len() > MAX_TEXT_CHARS {
            break;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn docx(xml: &str) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            w.start_file("word/document.xml", opts).unwrap();
            w.write_all(xml.as_bytes()).unwrap();
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    /// A one-page PDF with the given text, built with lopdf.
    fn pdf(text: &str) -> Vec<u8> {
        use lopdf::content::{Content, Operation};
        use lopdf::{Document, Object, Stream, dictionary};
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font_id } });
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 12.into()]),
                Operation::new("Td", vec![50.into(), 700.into()]),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
                "Resources" => resources_id, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }),
        );
        let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog_id);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn reads_word_paragraphs() {
        let xml = r#"<w:document><w:body><w:p><w:r><w:t>Form W-2</w:t></w:r></w:p><w:p><w:r><w:t>Wage &amp; Tax Statement</w:t></w:r></w:p></w:body></w:document>"#;
        assert_eq!(docx_text(&docx(xml)).unwrap(), "Form W-2\nWage & Tax Statement\n");
    }

    #[test]
    fn reads_pdf_text() {
        let t = pdf_text(&pdf("Invoice number 42")).unwrap();
        assert!(t.contains("Invoice number 42"), "{t:?}");
    }

    #[test]
    fn broken_files_give_no_text() {
        assert_eq!(pdf_text(b"%PDF-1.4 not really"), None);
        assert_eq!(docx_text(b"PK not a zip"), None);
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("broken.pdf");
        fs::write(&p, b"%PDF-1.7\n garbage").unwrap();
        assert_eq!(text(&p), None);
    }

    #[test]
    fn word_text_is_capped() {
        // A big, highly compressible document: only the capped amount is read.
        let body = format!("<w:p><w:t>{}</w:t></w:p>", "a".repeat(10 * 1024 * 1024));
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            w.start_file("word/document.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(body.as_bytes()).unwrap();
            w.finish().unwrap();
        }
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("big.docx");
        fs::write(&p, buf.into_inner()).unwrap();
        let t = text(&p).unwrap();
        assert_eq!(t.chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn reads_files_by_type() {
        let d = tempfile::tempdir().unwrap();
        let w = d.path().join("letter.docx");
        fs::write(&w, docx("<w:p><w:t>Offer letter</w:t></w:p>")).unwrap();
        let p = d.path().join("bill.pdf");
        fs::write(&p, pdf("Electricity bill")).unwrap();
        let other = d.path().join("photo.jpg");
        fs::write(&other, b"\xff\xd8").unwrap();
        assert_eq!(text(&w).unwrap().trim(), "Offer letter");
        assert!(text(&p).unwrap().contains("Electricity bill"));
        assert_eq!(text(&other), None);
    }
}
