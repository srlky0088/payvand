//! Phase 0 PDF rendering adapter over `printpdf`.
//!
//! The Persian layout comes from [`crate::layout_document`] (ZWNJ-safe
//! wrapping). Text is shaped by printpdf's `text_layout` engine with
//! the bundled Vazirmatn font (SIL `OFL` 1.1, see
//! `assets/fonts/Vazirmatn-OFL.txt`); printpdf subsets the font at
//! embed time, so only used glyphs are stored.
//!
//! Geometry: A4 portrait, right-aligned lines (cursor at the right
//! margin; the shaping engine lays RTL runs out right-to-left),
//! 14 pt type on 20 pt leading, 38 lines per page. Visual bidi
//! correctness is cross-checked in CI by extracting the text layer
//! with Poppler `pdftotext`; pixel-perfect proof is a Phase 1 gate.

use crate::layout_document;
use payvand_domain::Document;
use printpdf::{
    Mm, Op, ParsedFont, PdfDocument, PdfFontHandle, PdfPage, PdfSaveOptions, Point, Pt, TextItem,
};
use std::fmt;

const VAZIRMATN_REGULAR: &[u8] = include_bytes!("../assets/fonts/Vazirmatn-Regular.ttf");

const PAGE_WIDTH_MM: f32 = 210.0;
const PAGE_HEIGHT_MM: f32 = 297.0;
const RIGHT_MARGIN_MM: f32 = 190.0;
const TOP_MM: f32 = 280.0;
const BOTTOM_MM: f32 = 15.0;
const FONT_SIZE_PT: f32 = 14.0;
const LINE_HEIGHT_PT: f32 = 20.0;
/// Lines that fit between TOP_MM and BOTTOM_MM at 20 pt leading.
const LINES_PER_PAGE: usize = ((TOP_MM - BOTTOM_MM) * 72.0 / (25.4 * LINE_HEIGHT_PT)) as usize;
/// Layout width handed to the deterministic wrapper (≈78 chars at 14 pt
/// across the 170 mm text column).
const LAYOUT_CHARS: usize = 78;

/// Errors from the `printpdf` adapter. Messages never contain document
/// body text beyond what the caller already holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfCreateError {
    /// The bundled font could not be parsed.
    FontFailed,
    /// The PDF writer failed to serialize.
    WriteFailed,
}

impl fmt::Display for PdfCreateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FontFailed => f.write_str("embedded font could not be parsed"),
            Self::WriteFailed => f.write_str("PDF serialization failed"),
        }
    }
}

impl std::error::Error for PdfCreateError {}

fn page_ops(lines: &[String], font_handle: PdfFontHandle) -> Vec<Op> {
    let mut ops = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let y_mm = TOP_MM - (index as f32 * LINE_HEIGHT_PT) * (25.4 / 72.0);
        ops.push(Op::StartTextSection);
        ops.push(Op::SetTextCursor {
            pos: Point::new(Mm(RIGHT_MARGIN_MM), Mm(y_mm)),
        });
        ops.push(Op::SetFont {
            font: font_handle.clone(),
            size: Pt(FONT_SIZE_PT),
        });
        ops.push(Op::SetLineHeight {
            lh: Pt(LINE_HEIGHT_PT),
        });
        ops.push(Op::ShowText {
            items: vec![TextItem::Text(line.clone())],
        });
        ops.push(Op::EndTextSection);
    }
    ops
}

/// Render a document to PDF bytes with the Persian text embedded.
pub fn render_pdf(document: &Document) -> Result<Vec<u8>, PdfCreateError> {
    let laid_out = layout_document(document, LAYOUT_CHARS);
    let font = ParsedFont::from_bytes(VAZIRMATN_REGULAR, 0, &mut Vec::new())
        .map_err(|_| PdfCreateError::FontFailed)?;

    let mut pdf = PdfDocument::new(&document.title);
    let font_id = pdf.add_font(&font);
    let handle = PdfFontHandle::External(font_id);

    let mut pages = Vec::new();
    let mut chunks = laid_out.lines.chunks(LINES_PER_PAGE).peekable();
    if chunks.peek().is_none() {
        pages.push(PdfPage::new(
            Mm(PAGE_WIDTH_MM),
            Mm(PAGE_HEIGHT_MM),
            page_ops(&[String::new()], handle),
        ));
    } else {
        for chunk in chunks {
            pages.push(PdfPage::new(
                Mm(PAGE_WIDTH_MM),
                Mm(PAGE_HEIGHT_MM),
                page_ops(chunk, handle.clone()),
            ));
        }
    }

    let bytes = pdf
        .with_pages(pages)
        .save(&PdfSaveOptions::default(), &mut Vec::new());
    if bytes.len() <= 8 {
        return Err(PdfCreateError::WriteFailed);
    }
    Ok(bytes)
}

/// Same as [`render_pdf`] but discards the document body after layout
/// (convenience for callers that only need bytes).
pub fn render_document_lines(document: &Document) -> Result<Vec<String>, PdfCreateError> {
    let _ = render_pdf(document)?;
    Ok(layout_document(document, LAYOUT_CHARS).lines)
}

const _: f32 = (TOP_MM - BOTTOM_MM) / (LINE_HEIGHT_PT * 25.4 / 72.0);

#[cfg(test)]
mod tests {
    use super::*;
    use payvand_domain::{DocumentKind, Participant, ParticipantRole};

    fn sample_document() -> Document {
        let participant = Participant::new("p1", "علی رضایی", ParticipantRole::Signer).unwrap();
        Document::new(
            "d1",
            "قرارداد همکاری",
            "موضوع نمونه",
            DocumentKind::Agreement,
            "این سند میان طرفین منعقد می‌شود و مفاد آن لازم‌الاتباع است.",
            vec![participant],
            0,
        )
        .unwrap()
    }

    #[test]
    fn renders_persian_pdf_with_embedded_font() {
        let bytes = render_pdf(&sample_document()).expect("render must succeed");
        assert!(bytes.starts_with(b"%PDF"), "output must be a PDF");
        assert!(
            bytes.len() > 2_000,
            "unexpectedly small PDF: {}",
            bytes.len()
        );

        // CI cross-checks the text layer with pdftotext; expose the file
        // when the harness asks for artifacts.
        if let Ok(dir) = std::env::var("PAYVAND_PHASE0_ARTIFACTS") {
            let dir = std::path::PathBuf::from(dir);
            if std::fs::create_dir_all(&dir).is_ok() {
                let _ = std::fs::write(dir.join("persian.pdf"), &bytes);
            }
        }
    }
}
