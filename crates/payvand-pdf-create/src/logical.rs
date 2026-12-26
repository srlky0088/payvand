//! Reordering shaped glyphs from visual to logical (storage) order.
//!
//! `printpdf`'s shaper returns glyphs in *visual* order with the
//! logical text attached to one glyph per cluster (the cluster's
//! first glyph in logical order). In a right-to-left run that
//! carrier is the visually *last* glyph of its cluster, and glyphs
//! of merged clusters (e.g. around ZWNJ) carry no text at all —
//! relying on those texts loses characters that occur only once.
//! Writing the glyphs in visual order also makes text extraction
//! read Persian lines backwards.
//!
//! So: assign every glyph its logical substring by aligning the
//! visual glyph sequence against the bidi visual order of the
//! source line (UAX #9 L2 at character level), then emit the glyphs
//! sorted by logical position. `show_placed_glyphs` still kerns the
//! pen to each glyph's shaped position, so rendering is unchanged
//! while extraction follows the string. If alignment fails anywhere
//! the glyphs are returned untouched (visual order, shaper texts) —
//! never worse than the shaper's own output.
//!
//! Zero-width characters (ZWNJ/ZWJ, tabs) have no glyph of their
//! own; they are re-attached to the glyph of the preceding logical
//! character so the extracted string round-trips.

use printpdf::PlacedGlyph;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BidiClass {
    L,
    R,
    En,
    An,
    Neutral,
    /// Combining marks and join controls: take the surrounding level.
    Mark,
}

const LEVEL_UNRESOLVED: u8 = u8::MAX;

fn classify(c: char) -> BidiClass {
    let cp = u32::from(c);
    if is_mark(cp) {
        return BidiClass::Mark;
    }
    if (0x0660..=0x0669).contains(&cp) {
        // Arabic-Indic digits (٠١٢٣…).
        return BidiClass::An;
    }
    if c.is_ascii_digit() || (0x06F0..=0x06F9).contains(&cp) {
        // European digits and Extended Arabic-Indic digits (used in Persian).
        return BidiClass::En;
    }
    let rtl_block = (0x0590..=0x074F).contains(&cp)
        || (0x07C0..=0x07FF).contains(&cp)
        || (0x08A0..=0x08FF).contains(&cp)
        || (0xFB1D..=0xFDFF).contains(&cp)
        || (0xFE70..=0xFEFF).contains(&cp);
    if rtl_block {
        return if c.is_alphabetic() {
            BidiClass::R
        } else {
            BidiClass::Neutral
        };
    }
    if c.is_alphabetic() {
        BidiClass::L
    } else {
        BidiClass::Neutral
    }
}

fn is_mark(cp: u32) -> bool {
    matches!(
        cp,
        0x0300..=0x036F
            | 0x0591..=0x05BD
            | 0x05BF
            | 0x05C1..=0x05C2
            | 0x05C4..=0x05C7
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8
            | 0x06EA..=0x06ED
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
    )
}

/// Characters the shaper draws no glyph for (join controls, tab).
fn is_zerowidth(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}' | '\t')
}

/// Simplified UAX #9 embedding levels for one character: strong
/// classes per I1/I2 for paragraph levels 0/1, marks inherit the
/// preceding level, neutrals resolve N1/N2-style afterwards.
fn char_levels(chars: &[char]) -> Vec<u8> {
    let paragraph_level = chars
        .iter()
        .find_map(|&c| match classify(c) {
            BidiClass::L => Some(0),
            BidiClass::R => Some(1),
            _ => None,
        })
        .unwrap_or(0);

    let mut levels: Vec<u8> = Vec::with_capacity(chars.len());
    for (index, &c) in chars.iter().enumerate() {
        let level = match classify(c) {
            BidiClass::L => {
                if paragraph_level == 0 {
                    0
                } else {
                    2
                }
            }
            BidiClass::R => 1,
            BidiClass::En => 2,
            BidiClass::An => {
                if paragraph_level == 0 {
                    2
                } else {
                    3
                }
            }
            BidiClass::Mark => index
                .checked_sub(1)
                .and_then(|prev| levels.get(prev))
                .copied()
                .unwrap_or(paragraph_level),
            BidiClass::Neutral => LEVEL_UNRESOLVED,
        };
        levels.push(level);
    }

    // Zerowidth join controls are boundary neutrals for level
    // purposes; give them the paragraph level via the neutral pass
    // by treating unmatched marks at the start as unresolved too.
    let mut index = 0;
    while index < levels.len() {
        if levels[index] != LEVEL_UNRESOLVED {
            index += 1;
            continue;
        }
        let start = index;
        while index < levels.len() && levels[index] == LEVEL_UNRESOLVED {
            index += 1;
        }
        let before = if start == 0 {
            paragraph_level
        } else {
            levels[start - 1]
        };
        let after = if index >= levels.len() {
            paragraph_level
        } else {
            levels[index]
        };
        let resolved = if before % 2 == after % 2 {
            before
        } else {
            paragraph_level
        };
        for level in &mut levels[start..index] {
            *level = resolved;
        }
    }
    levels
}

/// Forward UAX #9 L2 at character level: returns, for each visual
/// position, the index of the logical character shown there.
fn visual_order(levels: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..levels.len()).collect();
    let Some(lowest_odd) = levels.iter().filter(|l| **l % 2 == 1).min().copied() else {
        return order;
    };
    let max_level = levels.iter().copied().max().unwrap_or(lowest_odd);
    for level in (lowest_odd..=max_level).rev() {
        let mut index = 0;
        while index < order.len() {
            if levels[order[index]] < level {
                index += 1;
                continue;
            }
            let mut end = index;
            while end < order.len() && levels[order[end]] >= level {
                end += 1;
            }
            order[index..end].reverse();
            index = end;
        }
    }
    order
}

/// A glyph with the logical span it was aligned to.
struct AlignedGlyph {
    glyph: PlacedGlyph,
    /// First logical character index covered by this glyph.
    start: usize,
    /// One past the last logical character index covered.
    end: usize,
}

/// Aligns visual `glyphs` against the visual character order of
/// `line`, assigning each glyph its logical text. On success returns
/// the glyphs in logical order; on any mismatch returns `None` and
/// the caller keeps the shaper's output untouched.
fn align_and_reorder(line: &str, glyphs: Vec<PlacedGlyph>) -> Option<Vec<PlacedGlyph>> {
    let chars: Vec<char> = line.chars().collect();
    let levels = char_levels(&chars);
    let visual = visual_order(&levels);
    // Visual character sequence and its logical indices.
    let visual_chars: Vec<char> = visual.iter().map(|&i| chars[i]).collect();

    let mut aligned: Vec<AlignedGlyph> = Vec::with_capacity(glyphs.len());
    let mut skipped_zerowidth: Vec<usize> = Vec::new();
    let mut pos = 0usize; // position in visual_chars

    for mut glyph in glyphs {
        if glyph.text.is_empty() {
            // Single-character glyph whose cluster text another
            // glyph carries: take the next visible character.
            while pos < visual_chars.len() && is_zerowidth(visual_chars[pos]) {
                skipped_zerowidth.push(visual[pos]);
                pos += 1;
            }
            let current = *visual.get(pos)?;
            glyph.text = chars[current].to_string();
            aligned.push(AlignedGlyph {
                glyph,
                start: current,
                end: current + 1,
            });
            pos += 1;
            continue;
        }
        // Carrier glyph: its text must match the next visible
        // characters, forward (LTR) or reversed (RTL ligature).
        // The shaper sometimes drops a character's glyph entirely
        // (and assigns cluster texts shifted around ZWNJ merges);
        // when the match fails, orphan the blocking visual
        // character — it is re-attached to a neighbouring glyph
        // below — and retry, a few times at most. The final
        // joined-text check decides whether any of this was sound.
        let text_chars: Vec<char> = glyph.text.chars().collect();
        let wanted: Vec<char> = text_chars
            .iter()
            .copied()
            .filter(|c| !is_zerowidth(*c))
            .collect();
        if wanted.is_empty() {
            return None;
        }
        let mut reversed_wanted = wanted.clone();
        reversed_wanted.reverse();
        let mut attempts = 0;
        let (start_pos, scan, span_zerowidth) = loop {
            let mut collected: Vec<char> = Vec::with_capacity(wanted.len());
            let mut span_zerowidth: Vec<usize> = Vec::new();
            let mut scan = pos;
            while scan < visual_chars.len() && collected.len() < wanted.len() {
                let vc = visual_chars[scan];
                if is_zerowidth(vc) {
                    span_zerowidth.push(visual[scan]);
                    scan += 1;
                    continue;
                }
                collected.push(vc);
                scan += 1;
            }
            if collected == wanted || collected == reversed_wanted {
                break (pos, scan, span_zerowidth);
            }
            if attempts >= 3 || pos >= visual_chars.len() {
                return None;
            }
            skipped_zerowidth.push(visual[pos]);
            pos += 1;
            attempts += 1;
        };
        // Span: logical indices covered between scan start and end,
        // including any zerowidth characters inside the span.
        let span_indices: Vec<usize> = visual[start_pos..scan].to_vec();
        let start = *span_indices.iter().min()?;
        let end = *span_indices.iter().max()? + 1;
        // Zerowidth characters inside the span that the carrier's
        // own text does not already contain go back into the
        // re-attachment pool (they re-join their logical neighbour).
        for zw_index in span_zerowidth {
            if !glyph.text.contains(chars[zw_index]) {
                skipped_zerowidth.push(zw_index);
            }
        }
        aligned.push(AlignedGlyph { glyph, start, end });
        pos = scan;
    }

    // Anything left in the visual sequence must be zerowidth only.
    while pos < visual_chars.len() {
        if !is_zerowidth(visual_chars[pos]) {
            return None;
        }
        skipped_zerowidth.push(visual[pos]);
        pos += 1;
    }

    // Re-attach skipped zerowidth characters to the glyph owning
    // the preceding logical character (or the following one when
    // the zerowidth leads the line).
    for &zw_index in &skipped_zerowidth {
        let owner_index = aligned
            .iter()
            .position(|entry| entry.start < zw_index && zw_index < entry.end)
            .or_else(|| aligned.iter().position(|entry| entry.end == zw_index))
            .or_else(|| aligned.iter().position(|entry| entry.start == zw_index + 1));
        if let Some(owner_index) = owner_index {
            aligned[owner_index].glyph.text.push(chars[zw_index]);
        }
    }

    aligned.sort_by_key(|entry| entry.start);
    let result: Vec<PlacedGlyph> = aligned.into_iter().map(|entry| entry.glyph).collect();
    // Soundness gate: the reassembled text must be exactly the line.
    // (The adapter additionally wraps every line in an /ActualText
    // span, so extraction stays correct even when this falls back.)
    let joined: String = result.iter().map(|g| g.text.as_str()).collect();
    if joined == line {
        Some(result)
    } else {
        None
    }
}

/// Reorder `glyphs` (visual order, from the shaper) into logical
/// order for the source `line`, assigning each glyph the logical
/// text it stands for. Falls back to the untouched visual glyphs
/// when alignment with the line fails.
#[must_use]
pub fn logical_order(line: &str, glyphs: Vec<PlacedGlyph>) -> Vec<PlacedGlyph> {
    if glyphs.is_empty() {
        return glyphs;
    }
    align_and_reorder(line, glyphs.clone()).unwrap_or(glyphs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(gid: u16, x: f32, text: &str) -> PlacedGlyph {
        PlacedGlyph {
            font: 0,
            gid,
            x,
            y: 0.0,
            text: text.to_owned(),
        }
    }

    fn gids(glyphs: &[PlacedGlyph]) -> Vec<u16> {
        glyphs.iter().map(|g| g.gid).collect()
    }

    fn joined_text(glyphs: &[PlacedGlyph]) -> String {
        glyphs.iter().map(|g| g.text.as_str()).collect()
    }

    #[test]
    fn pure_rtl_reverses_and_keeps_texts() {
        // Visual order of «قرارداد همکاری».
        let visual = vec![
            glyph(30, 0.0, "همکاری"),
            glyph(20, 50.0, " "),
            glyph(10, 60.0, "قرارداد"),
        ];
        let logical = logical_order("قرارداد همکاری", visual);
        assert_eq!(gids(&logical), vec![10, 20, 30]);
        assert_eq!(joined_text(&logical), "قرارداد همکاری");
    }

    #[test]
    fn latin_only_line_unchanged() {
        let visual = vec![
            glyph(1, 0.0, "Hello"),
            glyph(2, 30.0, " "),
            glyph(3, 40.0, "123"),
        ];
        let logical = logical_order("Hello 123", visual);
        assert_eq!(gids(&logical), vec![1, 2, 3]);
        assert_eq!(joined_text(&logical), "Hello 123");
    }

    #[test]
    fn latin_run_inside_rtl_line_reorders() {
        // Visual order of the logical «قرارداد ABC ثبت».
        let visual = vec![
            glyph(40, 0.0, "ثبت"),
            glyph(30, 20.0, " "),
            glyph(20, 30.0, "ABC"),
            glyph(15, 55.0, " "),
            glyph(10, 65.0, "قرارداد"),
        ];
        let logical = logical_order("قرارداد ABC ثبت", visual);
        assert_eq!(gids(&logical), vec![10, 15, 20, 30, 40]);
        assert_eq!(joined_text(&logical), "قرارداد ABC ثبت");
    }

    #[test]
    fn persian_digits_keep_logical_direction() {
        // Visual order of «مبلغ ۴۵۰ تومان».
        let visual = vec![
            glyph(40, 0.0, "تومان"),
            glyph(30, 30.0, " "),
            glyph(20, 40.0, "۴۵۰"),
            glyph(15, 60.0, " "),
            glyph(10, 70.0, "مبلغ"),
        ];
        let logical = logical_order("مبلغ ۴۵۰ تومان", visual);
        assert_eq!(gids(&logical), vec![10, 15, 20, 30, 40]);
        assert_eq!(joined_text(&logical), "مبلغ ۴۵۰ تومان");
    }

    #[test]
    fn merged_cluster_empties_get_their_characters() {
        // Visual glyphs of «می‌شود»: the merged cluster leaves د و ش
        // without text; alignment must restore every character.
        let visual = vec![
            glyph(14, 0.0, ""),
            glyph(13, 7.0, ""),
            glyph(12, 13.0, ""),
            glyph(11, 24.0, "ی"),
            glyph(10, 33.0, "م"),
        ];
        let logical = logical_order("می‌شود", visual);
        assert_eq!(gids(&logical), vec![10, 11, 12, 13, 14]);
        assert_eq!(joined_text(&logical), "می‌شود");
    }

    #[test]
    fn misaligned_glyphs_fall_back_to_visual_order() {
        // Carrier texts that cannot be the line: keep input as-is.
        let visual = vec![glyph(1, 0.0, "xyz"), glyph(2, 10.0, "q")];
        let logical = logical_order("قرارداد", visual.clone());
        assert_eq!(gids(&logical), gids(&visual));
        assert_eq!(joined_text(&logical), "xyzq");
    }
}
