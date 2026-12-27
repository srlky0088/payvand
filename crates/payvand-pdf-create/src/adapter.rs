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
//! page. The shaper may return glyphs in either order; alignment
//! (see `crate::logical`) emits them in logical order so the text
//! layer extracts as the original string while glyphs stay at
//! their shaped positions. CI cross-checks this with Poppler
//! `pdftotext`.

use crate::layout_document;
use crate::logical::{
    TextFixes, glyph_id_by_name, glyph_identity_map, insert_join_controls, logical_order,
    resolve_ligature_direction,
};
use payvand_domain::Document;
use printpdf::{
    AzulParsedFont, FontId, LineShaper, Mm, Op, ParsedFont, PdfDocument, PdfPage, PdfSaveOptions,
    Pt, TextMatrix, glyph_pdf_width, show_placed_glyphs,
};
use std::collections::HashMap;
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
    identity: &HashMap<u16, String>,
    fixes: &TextFixes,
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
        let glyphs = resolve_ligature_direction(
            insert_join_controls(
                logical_order(line, placed.glyphs, identity, fixes.paint_only_gid),
                fixes.join_gids,
            ),
            fixes.lam_alef,
        );
        let x_pt = RIGHT_MARGIN_MM * 72.0 / 25.4 - placed.width.0;
        let y_pt = line_top_mm * 72.0 / 25.4;
        ops.push(Op::StartTextSection);
        ops.push(Op::SetTextMatrix {
            matrix: TextMatrix::Translate(Pt(x_pt), Pt(y_pt)),
        });
        // No /ActualText span: poppler reorders RTL text inside
        // marked-content spans, so the glyph layer (logical
        // order, identity-derived texts) must stand on its own.
        ops.extend(show_placed_glyphs(fonts, Pt(FONT_SIZE_PT), &glyphs, None));
        ops.push(Op::EndTextSection);
    }
    Ok(ops)
}

/// Resolve the glyph-selection fixes for the bundled font:
/// dedicated invisible glyphs for ZWNJ/ZWJ (found by identity
/// text), the lam-alef ligature component ids by glyph name
/// (alef advance measured at the text size), and an invisible
/// paint-only glyph for duplicate glyphs.
fn text_fixes(font: &ParsedFont, identity: &HashMap<u16, String>) -> TextFixes {
    // Dedicated invisible glyphs for ZWNJ/ZWJ (see
    // `insert_join_controls`); found by their identity text.
    let join_gid = |control: &str| {
        identity
            .iter()
            .find(|(_, text)| text.as_str() == control)
            .map(|(&gid, _)| gid)
    };
    let lam_alef = match (
        glyph_id_by_name(VAZIRMATN_REGULAR, "uniFEFB"),
        glyph_id_by_name(VAZIRMATN_REGULAR, "uniFEDF"),
        glyph_id_by_name(VAZIRMATN_REGULAR, "uniFE8E"),
    ) {
        (Some(lig), Some(lam), Some(alef)) => {
            // Advances are ~10^3 units, exact in f32.
            #[allow(clippy::cast_precision_loss)]
            let advance_pt = glyph_pdf_width(font, alef) as f32 / 1000.0 * FONT_SIZE_PT;
            Some((lig, lam, alef, advance_pt))
        }
        _ => None,
    };
    TextFixes {
        join_gids: (join_gid("\u{200c}"), join_gid("\u{200d}")),
        lam_alef,
        paint_only_gid: glyph_id_by_name(VAZIRMATN_REGULAR, "uniFEFF"),
    }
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
    let identity = glyph_identity_map(VAZIRMATN_REGULAR);
    let fixes = text_fixes(&font, &identity);
    let mut pdf = PdfDocument::new(&document.title);
    let font_id = pdf.add_font(&font);
    let fonts = [(font_id, &*font)];

    let mut pages = Vec::new();
    let mut chunks = laid_out.lines.chunks(LINES_PER_PAGE).peekable();
    if chunks.peek().is_none() {
        pages.push(PdfPage::new(
            Mm(PAGE_WIDTH_MM),
            Mm(PAGE_HEIGHT_MM),
            page_ops(&[], &shaper, &fonts, &identity, &fixes)?,
        ));
    } else {
        for chunk in chunks {
            pages.push(PdfPage::new(
                Mm(PAGE_WIDTH_MM),
                Mm(PAGE_HEIGHT_MM),
                page_ops(chunk, &shaper, &fonts, &identity, &fixes)?,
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

#[cfg(test)]
mod tests {
    use super::*;
    use payvand_domain::{DocumentKind, Participant, ParticipantRole};
    use printpdf::TextItem;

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

    /// Every laid-out sample line must round-trip through shaping
    /// and logical ordering exactly (identity-driven alignment
    /// covers ligature lines too).
    #[test]
    fn logical_text_matches_sample_lines() {
        let font = ParsedFont::from_bytes(VAZIRMATN_REGULAR, 0, &mut Vec::new()).unwrap();
        let shaper = LineShaper::new(&font);
        let identity = glyph_identity_map(VAZIRMATN_REGULAR);
        assert_eq!(identity.get(&592).map(String::as_str), Some(" "));
        assert_eq!(identity.get(&541).map(String::as_str), Some("."));
        assert_eq!(
            identity.get(&1301).map(String::as_str),
            Some("\u{0644}\u{0627}")
        );
        assert_eq!(identity.get(&676).map(String::as_str), Some("\u{0622}"));
        assert_eq!(identity.get(&901).map(String::as_str), Some("\u{06F0}"));
        assert_eq!(glyph_id_by_name(VAZIRMATN_REGULAR, "uniFEFB"), Some(1301));
        assert_eq!(glyph_id_by_name(VAZIRMATN_REGULAR, "uniFEDF"), Some(1262));
        assert_eq!(glyph_id_by_name(VAZIRMATN_REGULAR, "uniFE8E"), Some(1173));
        let laid_out = layout_document(&sample_document(), LAYOUT_CHARS);
        for line in &laid_out.lines {
            let placed = shaper.shape(line, Pt(FONT_SIZE_PT)).unwrap();
            let logical = logical_order(line, placed.glyphs, &identity, None);
            let joined: String = logical.iter().map(|g| g.text.as_str()).collect();
            assert_eq!(joined, *line, "logical text layer mismatch");
        }
    }

    /// The emitted ops must give each glyph id at most one
    /// non-empty text: `/ToUnicode` keeps a single string per
    /// glyph id for the whole document, so conflicting texts
    /// extract wrong at all but one position.
    #[test]
    fn ops_texts_are_gid_consistent() {
        let font = ParsedFont::from_bytes(VAZIRMATN_REGULAR, 0, &mut Vec::new()).unwrap();
        let identity = glyph_identity_map(VAZIRMATN_REGULAR);
        let fixes = text_fixes(&font, &identity);
        assert!(fixes.lam_alef.is_some(), "lam-alef fix must resolve");
        assert!(
            fixes.paint_only_gid.is_some(),
            "paint-only gid must resolve"
        );
        let shaper = LineShaper::new(&font);
        let mut doc = PdfDocument::new("t");
        let font_id = doc.add_font(&font);
        let fonts = [(font_id, &*font)];
        let laid_out = layout_document(&sample_document(), LAYOUT_CHARS);
        let ops = page_ops(&laid_out.lines, &shaper, &fonts, &identity, &fixes).unwrap();
        let mut seen: HashMap<u16, String> = HashMap::new();
        let mut conflict: Option<String> = None;
        for op in &ops {
            if let Op::ShowText { items } = op {
                for item in items {
                    if let TextItem::GlyphIds(codepoints) = item {
                        for cp in codepoints {
                            let Some(text) = cp.cid.as_ref().filter(|s| !s.is_empty()) else {
                                continue;
                            };
                            match seen.get(&cp.gid) {
                                Some(previous) if previous != text => {
                                    let gid = cp.gid;
                                    conflict.get_or_insert_with(|| {
                                        format!("gid {gid} carries {previous:?} and {text:?}")
                                    });
                                }
                                _ => {
                                    seen.insert(cp.gid, text.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(conflict.is_none(), "gid text conflict: {conflict:?}");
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
