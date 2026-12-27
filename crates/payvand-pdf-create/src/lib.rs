//! Deterministic Persian text layout used before handing text to the
//! `printpdf` adapter (Phase 0 gate pending in CI).
//!
//! Rules enforced here and covered by tests (SPEC §7):
//! - words joined by ZWNJ (نیم‌فاصله) are never split across lines;
//! - line breaks happen only at spaces or after punctuation spacing;
//! - mixed Persian/Latin runs keep their original character order —
//!   visual bidi ordering is the PDF text-layout library's job and is
//!   verified in the Phase 0 interop gate, not faked here.

#[cfg(feature = "printpdf")]
pub mod adapter;
#[cfg(feature = "printpdf")]
mod logical;

use payvand_domain::Document;
use payvand_localization::{ZWNJ, kind_label, role_label};

/// A document laid out into display lines (without PDF encoding).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaidOutDocument {
    pub lines: Vec<String>,
}

/// Wrap one paragraph to at most `max_chars` characters per line.
///
/// Words are split on ASCII space and on ZWNJ-adjacent boundaries only at
/// real spaces: a ZWNJ inside a word keeps the word whole. A single word
/// longer than the line is hard-broken by char (never by byte, so UTF-8
/// and Persian combining sequences are not cut mid-codepoint beyond the
/// unavoidable long-word case).
#[must_use]
pub fn wrap_paragraph(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split(' ').filter(|word| !word.is_empty()) {
            let word_chars = word.chars().count();
            let needed = if current.is_empty() {
                word_chars
            } else {
                current.chars().count() + 1 + word_chars
            };
            if needed <= max_chars {
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(word);
            } else if word_chars > max_chars {
                // Flush current, then hard-break the oversized word.
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                let mut chunk_start = 0usize;
                let char_indices: Vec<usize> = word.char_indices().map(|(i, _)| i).collect();
                while chunk_start < char_indices.len() {
                    let chunk_end = (chunk_start + max_chars).min(char_indices.len());
                    let byte_start = char_indices[chunk_start];
                    let byte_end = if chunk_end < char_indices.len() {
                        char_indices[chunk_end]
                    } else {
                        word.len()
                    };
                    let chunk = &word[byte_start..byte_end];
                    if chunk_end < char_indices.len() {
                        lines.push(chunk.to_owned());
                    } else {
                        current.push_str(chunk);
                    }
                    chunk_start = chunk_end;
                }
            } else {
                lines.push(std::mem::take(&mut current));
                current.push_str(word);
            }
            debug_assert!(
                !current.contains(ZWNJ.to_string().as_str())
                    || current.chars().count() <= max_chars.max(word.chars().count())
            );
        }
        if !current.is_empty() || !text.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Lay out a complete document: title, kind/subject, participants, body.
///
/// `max_chars` is the target line width in characters; the printpdf
/// adapter maps this to its own measured text layout in Phase 0.
#[must_use]
pub fn layout_document(document: &Document, max_chars: usize) -> LaidOutDocument {
    let mut lines = Vec::new();
    lines.extend(wrap_paragraph(&document.title, max_chars));
    lines.push(String::new());

    let mut header = kind_label(&document.kind);
    if !document.subject.trim().is_empty() {
        header.push_str(" — ");
        header.push_str(&document.subject);
    }
    lines.extend(wrap_paragraph(&header, max_chars));
    lines.push(String::new());

    if !document.participants.is_empty() {
        lines.push("طرفین و مشارکت‌کنندگان:".to_owned());
        for participant in &document.participants {
            let line = format!(
                "{} — {}",
                participant.display_name,
                role_label(&participant.role)
            );
            lines.extend(wrap_paragraph(&line, max_chars));
        }
        lines.push(String::new());
    }

    if let Some(financial) = &document.financial {
        let has_amount = !financial.amount.trim().is_empty();
        let has_currency = !financial.currency.trim().is_empty();
        let has_terms = !financial.terms.trim().is_empty();
        if has_amount || has_currency || has_terms {
            lines.push("بخش مالی:".to_owned());
            if has_amount || has_currency {
                let mut amount_line = "مبلغ:".to_owned();
                if has_amount {
                    amount_line.push(' ');
                    amount_line.push_str(&financial.amount);
                }
                if has_currency {
                    amount_line.push(' ');
                    amount_line.push_str(&financial.currency);
                }
                lines.extend(wrap_paragraph(&amount_line, max_chars));
            }
            if has_terms {
                lines.extend(wrap_paragraph(&financial.terms, max_chars));
            }
            lines.push(String::new());
        }
    }

    lines.extend(wrap_paragraph(&document.body, max_chars));
    LaidOutDocument { lines }
}

#[cfg(test)]
mod tests {
    use super::*;
    use payvand_domain::{DocumentKind, Participant, ParticipantRole};

    #[test]
    fn zwnj_words_are_never_split() {
        // «می‌خواهم» contains ZWNJ and must stay on one line / unsplit.
        let text = "من می‌خواهم این سند را امضا کنم";
        let lines = wrap_paragraph(text, 12);
        for line in &lines {
            assert!(!line.ends_with(ZWNJ), "line must not end at ZWNJ: {line}");
            assert!(!line.starts_with(ZWNJ), "line must not start after ZWNJ");
        }
        assert!(lines.iter().any(|line| line.contains("می‌خواهم")));
        let joined = lines.join(" ");
        assert!(joined.contains("می‌خواهم"), "word was split: {joined}");
    }

    #[test]
    fn wrapping_respects_width_for_normal_words() {
        let lines = wrap_paragraph("یک دو سه چهار پنج شش هفت", 10);
        for line in &lines {
            assert!(line.chars().count() <= 10, "line too wide: {line}");
        }
    }

    #[test]
    fn rtl_document_lays_out_title_participants_body() {
        let participant = Participant::new("p1", "علی رضایی", ParticipantRole::Signer).unwrap();
        let doc = Document::new(
            "d1",
            "قرارداد همکاری",
            "موضوع نمونه",
            DocumentKind::Agreement,
            "این سند میان طرفین منعقد می‌شود و مفاد آن لازم‌الاتباع است.",
            vec![participant],
            0,
        )
        .unwrap();
        let laid_out = layout_document(&doc, 40);
        let text = laid_out.lines.join("\n");
        assert!(text.contains("قرارداد همکاری"));
        assert!(text.contains("علی رضایی"));
        assert!(text.contains("امضاکننده"));
        assert!(text.contains("لازم‌الاتباع"));
    }

    #[test]
    fn mixed_latin_segment_is_preserved() {
        let lines = wrap_paragraph("شناسه قرارداد ABC-123 ثبت شد", 40);
        assert!(lines[0].contains("ABC-123"));
    }

    #[test]
    fn financial_section_is_laid_out_when_present() {
        let mut doc = Document::new(
            "d-fin",
            "قرارداد نمونه",
            "",
            DocumentKind::Agreement,
            "متن بدنه",
            Vec::new(),
            1_700_000_000,
        )
        .unwrap();
        let without = layout_document(&doc, 72);
        assert!(!without.lines.iter().any(|l| l.contains("بخش مالی")));

        doc.financial =
            Some(payvand_domain::FinancialTerms::new("۵۰٬۰۰۰", "تومان", "تسویه نقدی").unwrap());
        let laid_out = layout_document(&doc, 72);
        assert!(laid_out.lines.iter().any(|l| l == "بخش مالی:"));
        assert!(
            laid_out
                .lines
                .iter()
                .any(|l| l.contains("۵۰٬۰۰۰") && l.contains("تومان"))
        );
        assert!(laid_out.lines.iter().any(|l| l.contains("تسویه نقدی")));

        // Currency-only terms are valid domain data and must not be
        // silently dropped from the rendered document.
        doc.financial =
            Some(payvand_domain::FinancialTerms::new("", "تومان", "").unwrap());
        let currency_only = layout_document(&doc, 72);
        assert!(currency_only.lines.iter().any(|l| l == "بخش مالی:"));
        assert!(currency_only.lines.iter().any(|l| l.contains("تومان")));
    }
}
