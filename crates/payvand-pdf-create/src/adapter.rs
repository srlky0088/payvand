//! Phase 0 PDF rendering adapter over `printpdf`.
//!
//! The Persian layout comes from [`crate::layout_document`] (ZWNJ-safe
//! wrapping). Text is shaped by printpdf's `text_layout` engine with
//! the bundled Vazirmatn font (SIL `OFL` 1.1, see
//! `assets/fonts/Vazirmatn-OFL.txt`); printpdf subsets the font at
//! embed time, so only used glyphs are stored.
//!
//! Geometry: A4 portrait, right-aligned lines (each line's shaped
//! width is measured and its text matrix placed so the line ends at
//! the right margin), 14 pt type on 20 pt leading, 37 lines per
//! page. The shaper returns glyphs in visual order; we emit them in
//! logical order (see `crate::logical`) so the text layer extracts
//! as the original string while glyphs stay at their shaped
//! positions. CI cross-checks this with Poppler `pdftotext`.

use crate::layout_document;
use crate::logical::logical_order;
use payvand_domain::Document;
use printpdf::{
    AzulParsedFont, FontId, LineShaper, Mm, Op, ParsedFont, PdfDocument, PdfPage, PdfSaveOptions,
    Pt, TextMatrix, show_placed_glyphs,
};
use std::fmt;

const VAZIRMATN_REGULAR: &[u8] = include_bytes!("../assets/fonts/Vazirmatn-Regular.ttf");

const PAGE_WIDTH_MM: f32 = 210.0;
const PAGE_HEIGHT_MM: f32 = 297.0;
const RIGHT_MARGIN_MM: f32 = 190.0;
const TOP_MM: f32 = 280.0;
const FONT_SIZE_PT: f32 = 14.0;
const LINE_HEIGHT_PT: f32 = 20.0;
/// Lines that fit between `TOP_MM` (280mm) and the 15mm bottom margin at
/// 20pt leading: floor(265mm / 7.06mm) = 37.
const LINES_PER_PAGE: usize = 37;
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
    /// The text layout engine could not shape a line.
    ShapingFailed,
}

impl fmt::Display for PdfCreateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FontFailed => f.write_str("embedded font could not be parsed"),
            Self::WriteFailed => f.write_str("PDF serialization failed"),
            Self::ShapingFailed => f.write_str("text shaping failed"),
        }
    }
}

impl std::error::Error for PdfCreateError {}

fn page_ops(
    lines: &[String],
    shaper: &LineShaper,
    fonts: &[(FontId, &AzulParsedFont)],
) -> Result<Vec<Op>, PdfCreateError> {
    let mut ops = Vec::new();
    let mut y_mm = TOP_MM;
    for line in lines {
        let line_top_mm = y_mm;
        y_mm -= LINE_HEIGHT_PT * (25.4 / 72.0);
        let placed = shaper
            .shape(line, Pt(FONT_SIZE_PT))
            .map_err(|_| PdfCreateError::ShapingFailed)?;
        if placed.glyphs.is_empty() {
            continue;
        }
        // Emit in logical order at the shaped positions, with the
        // text matrix at the line's left edge so the line ends at
        // the right margin.
        let glyphs = logical_order(line, placed.glyphs);
        let x_pt = RIGHT_MARGIN_MM * 72.0 / 25.4 - placed.width.0;
        let y_pt = line_top_mm * 72.0 / 25.4;
        ops.push(Op::StartTextSection);
        ops.push(Op::SetTextMatrix {
            matrix: TextMatrix::Translate(Pt(x_pt), Pt(y_pt)),
        });
        // The /ActualText span carries the logical line for
        // extractors: around ZWNJ merges and lam-alef ligatures
        // the shaper's per-glyph cluster texts are shifted, so the
        // glyph stream alone cannot always reconstruct the string.
        ops.extend(show_placed_glyphs(
            fonts,
            Pt(FONT_SIZE_PT),
            &glyphs,
            Some(line.as_str()),
        ));
        ops.push(Op::EndTextSection);
    }
    Ok(ops)
}

/// Render a document to PDF bytes with the Persian text embedded.
///
/// # Errors
/// [`PdfCreateError::FontFailed`] if the bundled font cannot be parsed,
/// [`PdfCreateError::WriteFailed`] if serialization produces no output.
pub fn render_pdf(document: &Document) -> Result<Vec<u8>, PdfCreateError> {
    let laid_out = layout_document(document, LAYOUT_CHARS);
    let font = ParsedFont::from_bytes(VAZIRMATN_REGULAR, 0, &mut Vec::new())
        .ok_or(PdfCreateError::FontFailed)?;

    let shaper = LineShaper::new(&font);
    let mut pdf = PdfDocument::new(&document.title);
    let font_id = pdf.add_font(&font);
    let fonts = [(font_id, &*font)];

    let mut pages = Vec::new();
    let mut chunks = laid_out.lines.chunks(LINES_PER_PAGE).peekable();
    if chunks.peek().is_none() {
        pages.push(PdfPage::new(
            Mm(PAGE_WIDTH_MM),
            Mm(PAGE_HEIGHT_MM),
            page_ops(&[], &shaper, &fonts)?,
        ));
    } else {
        for chunk in chunks {
            pages.push(PdfPage::new(
                Mm(PAGE_WIDTH_MM),
                Mm(PAGE_HEIGHT_MM),
                page_ops(chunk, &shaper, &fonts)?,
            ));
        }
    }

    // optimize:false — the optimizer's text merge/drop pass must
    // not rewrite our deliberately logical-order glyph runs or
    // drop the /ActualText spans (it reads glyphs back with a
    // gap-equals-space heuristic tuned for visual-order runs).
    let save_options = PdfSaveOptions {
        optimize: false,
        ..PdfSaveOptions::default()
    };
    let bytes = pdf
        .with_pages(pages)
        .save(&save_options, &mut Vec::new());
    if bytes.len() <= 8 {
        return Err(PdfCreateError::WriteFailed);
    }
    Ok(bytes)
}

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

    /// Every laid-out sample line without a lam-alef ligature must
    /// round-trip through shaping + logical ordering exactly. Lines
    /// where the shaper merges a ligature fall back to visual order
    /// (the `/ActualText` span still carries the logical text).
    #[test]
    fn logical_text_matches_sample_lines() {
        let font = ParsedFont::from_bytes(VAZIRMATN_REGULAR, 0, &mut Vec::new()).unwrap();
        let shaper = LineShaper::new(&font);
        let laid_out = layout_document(&sample_document(), LAYOUT_CHARS);
        for line in &laid_out.lines {
            if line.contains("\u{0644}\u{0627}") {
                continue; // lam-alef ligature line: ActualText covers it
            }
            let placed = shaper.shape(line, Pt(FONT_SIZE_PT)).unwrap();
            let logical = logical_order(line, placed.glyphs);
            let joined: String = logical.iter().map(|g| g.text.as_str()).collect();
            assert_eq!(joined, *line, "logical text layer mismatch");
        }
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
