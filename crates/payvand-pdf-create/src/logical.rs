//! Reordering shaped glyphs from visual to logical (storage) order.
//!
//! The shaper returns glyphs in *visual* order, and the per-glyph
//! cluster text it attaches is unreliable around ZWNJ merges and
//! lam-alef ligatures (verified against glyph identities: a glyph
//! can carry a neighbouring cluster's text). So glyph texts are
//! assigned here from a second, independent source: the glyph
//! *identity* in the font — the text each glyph id stands for,
//! read from the font's `post` table names (`uniFEE3` is the meem
//! initial form, `uniFEFB` the lam-alef ligature, `space` a space).
//!
//! Glyphs are walked in visual order against the UAX #9 visual
//! character order of the line (computed at character level). Each
//! glyph must cover the next visible characters matching its
//! identity (forward, or reversed for right-to-left ligatures);
//! zerowidth characters (ZWNJ/ZWJ, tabs) and combining marks
//! cover no glyph and are re-attached to a neighbouring glyph so
//! the extracted string round-trips. A glyph's text is the exact
//! substring of the line it covers. If anything does not line up,
//! the glyphs fall back to visual order with identity texts —
//! never worse than the shaper's own output, and gid-consistent
//! for `/ToUnicode` either way.

use printpdf::PlacedGlyph;
use std::collections::HashMap;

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

/// Characters the shaper draws no glyph for (join controls, tab)
/// and combining marks: they never start a glyph's coverage.
fn is_free(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}' | '\t') || classify(c) == BidiClass::Mark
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

/// Equivalence group for identity matching: presentation-form
/// nominals can differ from the line's spelling in a few known
/// pairs (Arabic vs Persian yeh/kaf, teh marbuta spellings).
/// Group 0 means the character only equals itself.
fn equiv_group(c: char) -> u8 {
    match c {
        '\u{064A}' | '\u{06CC}' | '\u{0649}' => 1,
        '\u{0643}' | '\u{06A9}' => 2,
        '\u{0629}' | '\u{0647}' | '\u{06C3}' => 3,
        '\u{0671}' | '\u{0627}' => 4,
        _ => 0,
    }
}

fn chars_equiv(a: char, b: char) -> bool {
    a == b || (equiv_group(a) != 0 && equiv_group(a) == equiv_group(b))
}

/// The nominal text of a glyph-name codepoint: Arabic presentation
/// forms expand to their base spelling(s) via the embedded table.
fn nominal_char(c: char) -> String {
    let cp = u32::from(c);
    if ((0xFB50..=0xFDFF).contains(&cp) || (0xFE70..=0xFEFF).contains(&cp))
        && let Ok(cp16) = u16::try_from(cp)
        && let Ok(index) = PRESENTATION_DECOMP.binary_search_by_key(&cp16, |&(k, _)| k)
    {
        return PRESENTATION_DECOMP[index].1.to_owned();
    }
    c.to_string()
}

/// The logical text a glyph name stands for, if known. Suffixes
/// after `.` (contextual variants like `.long`) are dropped.
fn identity_for_name(name: &str) -> Option<String> {
    let base = name.split('.').next().unwrap_or("");
    if base.is_empty() {
        return None;
    }
    // Dot/mark glyphs draw part of a letter; they carry no text.
    if matches!(
        base,
        "arabic_dot" | "arabic_2dots" | "arabic_3dots" | "arabic_3dots_a"
    ) {
        return Some(String::new());
    }
    let ligature = match base {
        // AFII names for the join controls themselves.
        "afii61664" => Some("\u{200c}"),
        "afii57598" => Some("\u{200d}"),
        "f_f" => Some("ff"),
        "f_i" => Some("fi"),
        "f_l" => Some("fl"),
        "f_f_i" => Some("ffi"),
        "f_f_l" => Some("ffl"),
        "st" => Some("st"),
        "LamAlefWasla" => Some("\u{0644}\u{0622}"),
        _ => None,
    };
    if let Some(text) = ligature {
        return Some(text.to_owned());
    }
    let mut char_iter = base.chars();
    if let (Some(first), None) = (char_iter.next(), char_iter.next()) {
        // Single-character names: letters by name.
        return Some(first.to_string());
    }
    if let Some(hex) = base.strip_prefix("uni")
        && !hex.is_empty()
        && hex.len() % 4 == 0
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        let mut out = String::new();
        let mut index = 0;
        while index < hex.len() {
            let cp = u32::from_str_radix(&hex[index..index + 4], 16).ok()?;
            let c = char::from_u32(cp)?;
            // Vowel-sign presentation forms are marks.
            if (0xFE70..=0xFE7F).contains(&cp) {
                return Some(String::new());
            }
            out.push_str(&nominal_char(c));
            index += 4;
        }
        return Some(out);
    }
    if let Some(hex) = base.strip_prefix('u')
        && (4..=6).contains(&hex.len())
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        let cp = u32::from_str_radix(hex, 16).ok()?;
        let c = char::from_u32(cp)?;
        return Some(nominal_char(c));
    }
    if let Ok(index) = AGL_NAMES.binary_search_by_key(&base, |&(n, _)| n) {
        return Some(nominal_char(AGL_NAMES[index].1));
    }
    None
}

/// Identity text with combining marks removed (used for matching
/// and for fallback texts).
fn filtered_identity(text: &str) -> Vec<char> {
    text.chars().filter(|&c| !is_mark(u32::from(c))).collect()
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let pair = bytes.get(offset..offset + 2)?;
    Some(u16::from_be_bytes([pair[0], pair[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let quad = bytes.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([quad[0], quad[1], quad[2], quad[3]]))
}

/// Glyph names by glyph id from a `post` format 2.0 table; empty on
/// any inconsistency (callers then treat identities as unknown).
fn glyph_names(font_bytes: &[u8]) -> Vec<String> {
    let num_tables = read_u16(font_bytes, 4).unwrap_or(0) as usize;
    let mut post_offset = None;
    for i in 0..num_tables {
        let record = 12 + i * 16;
        let Some(tag) = font_bytes.get(record..record + 4) else {
            break;
        };
        if tag == b"post" {
            post_offset = read_u32(font_bytes, record + 8).map(|v| v as usize);
            break;
        }
    }
    let Some(post) = post_offset else {
        return Vec::new();
    };
    if read_u32(font_bytes, post) != Some(0x0002_0000) {
        return Vec::new();
    }
    let Some(num_glyphs) = read_u16(font_bytes, post + 32) else {
        return Vec::new();
    };
    let num_glyphs = num_glyphs as usize;
    let indices_start = post + 34;
    let mut names: Vec<String> = Vec::with_capacity(num_glyphs);
    let mut custom: Vec<Option<String>> = Vec::new();
    let mut cursor = indices_start + num_glyphs * 2;
    for gid in 0..num_glyphs {
        let Some(index) = read_u16(font_bytes, indices_start + gid * 2).map(usize::from) else {
            return Vec::new();
        };
        if index < STANDARD_POST_NAMES.len() {
            names.push(STANDARD_POST_NAMES[index].to_owned());
            continue;
        }
        let custom_index = index - STANDARD_POST_NAMES.len();
        while custom.len() <= custom_index {
            custom.push(None);
        }
        if custom[custom_index].is_none() {
            let Some(len) = font_bytes.get(cursor).map(|b| usize::from(*b)) else {
                return Vec::new();
            };
            let Some(raw) = font_bytes.get(cursor + 1..cursor + 1 + len) else {
                return Vec::new();
            };
            custom[custom_index] = Some(String::from_utf8_lossy(raw).into_owned());
            cursor += 1 + len;
        }
        names.push(custom[custom_index].clone().unwrap_or_default());
    }
    names
}

/// Map from glyph id to the logical text the glyph stands for,
/// built from the font's `post` table names. Glyphs with unknown
/// names are absent from the map.
#[must_use]
pub fn glyph_identity_map(font_bytes: &[u8]) -> HashMap<u16, String> {
    let mut map = HashMap::new();
    for (gid, name) in glyph_names(font_bytes).iter().enumerate() {
        if let Ok(gid16) = u16::try_from(gid)
            && let Some(text) = identity_for_name(name)
        {
            map.insert(gid16, text);
        }
    }
    map
}

/// A glyph with the logical span it was aligned to.
struct AlignedGlyph {
    glyph: PlacedGlyph,
    start: usize,
    end: usize,
}

/// Identity chars match the accumulated visual chars?
fn identity_matches(identity: &[char], accumulated: &[char]) -> bool {
    if identity.len() != accumulated.len() {
        return false;
    }
    let forward = identity
        .iter()
        .zip(accumulated)
        .all(|(&a, &b)| chars_equiv(a, b));
    if forward {
        return true;
    }
    // Right-to-left ligature: identity is in logical order.
    identity
        .iter()
        .rev()
        .zip(accumulated)
        .all(|(&a, &b)| chars_equiv(a, b))
}

/// True if `want` matches a suffix of `prev_covered` (the glyph
/// re-emits part of the previous glyph's letter).
fn is_duplicate(want: &[char], prev_covered: &[char]) -> bool {
    if want.is_empty() || want.len() > prev_covered.len() {
        return false;
    }
    let suffix = &prev_covered[prev_covered.len() - want.len()..];
    identity_matches(want, suffix)
}

/// Aligns visual `glyphs` against the visual character order of
/// `line` using glyph identities. On success returns the glyphs
/// in logical order with texts taken from the line; on any
/// mismatch returns `None`.
fn align_and_reorder(
    line: &str,
    glyphs: Vec<PlacedGlyph>,
    identity: &HashMap<u16, String>,
    paint_only_gid: Option<u16>,
) -> Option<Vec<PlacedGlyph>> {
    let chars: Vec<char> = line.chars().collect();
    let levels = char_levels(&chars);
    let visual = visual_order(&levels);
    let visual_chars: Vec<char> = visual.iter().map(|&i| chars[i]).collect();

    let mut aligned: Vec<AlignedGlyph> = Vec::with_capacity(glyphs.len());
    let mut pos = 0usize; // position in visual_chars
    let mut prev_covered: Vec<char> = Vec::new();

    for mut glyph in glyphs {
        let want: Vec<char> = identity
            .get(&glyph.gid)
            .map_or_else(Vec::new, |text| filtered_identity(text));
        if want.is_empty() {
            // Mark/dot glyph (or unknown identity): covers nothing.
            glyph.text = String::new();
            let at = visual.get(pos).copied().unwrap_or(chars.len());
            aligned.push(AlignedGlyph {
                glyph,
                start: at,
                end: at,
            });
            continue;
        }
        let start_pos = pos;
        let mut accumulated: Vec<char> = Vec::with_capacity(want.len());
        // Logical span covered so far. In RTL runs the logical
        // indices decrease along the visual walk, so track the
        // min/max rather than first/last.
        let mut lo = usize::MAX;
        let mut hi = 0usize;
        while pos < visual_chars.len() && accumulated.len() < want.len() {
            let vc = visual_chars[pos];
            if is_free(vc) {
                pos += 1;
                continue;
            }
            accumulated.push(vc);
            let logical_index = visual[pos];
            lo = lo.min(logical_index);
            hi = hi.max(logical_index + 1);
            pos += 1;
            if identity_matches(&want, &accumulated) {
                break;
            }
        }
        if identity_matches(&want, &accumulated) {
            let (start, end) = (lo, hi);
            glyph.text = chars[start..end].iter().collect();
            aligned.push(AlignedGlyph { glyph, start, end });
            prev_covered = accumulated;
            continue;
        }
        // The shaper sometimes emits a glyph twice around a
        // ligature (e.g. an alef after a lam-alef ligature glyph,
        // both painting the same letter). If this glyph's
        // identity is a suffix of what the previous glyph covered,
        // it paints a duplicate: cover nothing, keep the paint.
        if is_duplicate(&want, &prev_covered) {
            pos = start_pos;
            glyph.text = String::new();
            // Repaint with the invisible glyph: keeping the real
            // gid would make extraction repeat its text here
            // (the serializer's /ToUnicode keeps one string per
            // gid doc-wide).
            if let Some(paint_only) = paint_only_gid {
                glyph.gid = paint_only;
            }
            let at = visual.get(pos).copied().unwrap_or(chars.len());
            aligned.push(AlignedGlyph {
                glyph,
                start: at,
                end: at,
            });
            continue;
        }
        return None;
    }

    // Remaining visual characters must all be free (they are
    // re-attached below); a leftover visible char means the
    // glyphs did not account for the line.
    if visual_chars[pos..].iter().any(|&c| !is_free(c)) {
        return None;
    }

    // Re-attach free characters not inside any span (leading or
    // trailing join controls/marks) to the glyph owning the
    // preceding logical character, or the following one.
    let covered: Vec<bool> = {
        let mut flags = vec![false; chars.len()];
        for entry in &aligned {
            for flag in flags
                .iter_mut()
                .skip(entry.start)
                .take(entry.end - entry.start)
            {
                *flag = true;
            }
        }
        flags
    };
    let mut orphans: Vec<usize> = Vec::new();
    for (index, &c) in chars.iter().enumerate() {
        if is_free(c) && !covered[index] {
            orphans.push(index);
        }
    }
    for orphan in orphans {
        let owner_index = aligned
            .iter()
            .position(|entry| entry.start < orphan && orphan < entry.end)
            .or_else(|| aligned.iter().position(|entry| entry.end == orphan))
            .or_else(|| aligned.iter().position(|entry| entry.start == orphan + 1));
        if let Some(owner_index) = owner_index {
            aligned[owner_index].glyph.text.push(chars[orphan]);
        }
    }

    aligned.sort_by_key(|entry| entry.start);
    let result: Vec<PlacedGlyph> = aligned.into_iter().map(|entry| entry.glyph).collect();
    // Soundness gate: the reassembled text must be exactly the line.
    let joined: String = result.iter().map(|g| g.text.as_str()).collect();
    if joined == line { Some(result) } else { None }
}

/// Glyph id for a `post` table name in `font_bytes`.
#[must_use]
pub fn glyph_id_by_name(font_bytes: &[u8], name: &str) -> Option<u16> {
    glyph_names(font_bytes)
        .iter()
        .position(|n| n == name)
        .and_then(|index| u16::try_from(index).ok())
}

/// Resolved glyph-selection fixes applied after alignment.
#[derive(Debug, Clone, Copy)]
pub struct TextFixes {
    /// `(zwnj_gid, zwj_gid)` for `insert_join_controls`.
    pub join_gids: (Option<u16>, Option<u16>),
    /// `(ligature_gid, lam_initial_gid, alef_final_gid, alef_advance_pt)`
    /// for `resolve_ligature_direction`.
    pub lam_alef: Option<(u16, u16, u16, f32)>,
    /// Invisible glyph used to repaint duplicate glyphs (see
    /// `logical_order`): its text is empty everywhere, so
    /// extraction skips it while paint stays (invisible).
    pub paint_only_gid: Option<u16>,
}

/// The lam-alef ligature glyph paints the visual pair lam+alef,
/// whose logical string is either "لا" or "ال" depending on the
/// word — but `/ToUnicode` allows each glyph id only one string
/// document-wide, so one direction always extracts wrong.
///
/// Keep the ligature glyph itself for the "ال" direction (its
/// text extracts verbatim at the ligature's position, and the
/// original joined shape paints correctly). For the "لا"
/// direction, replace the ligature with its two component
/// glyphs in visual order (alef component left, lam component
/// right by the alef advance — the ligature's own shape): RTL
/// extraction reverses the run, reading lam+alef, and both
/// components carry single-valued texts everywhere.
#[must_use]
pub fn resolve_ligature_direction(
    glyphs: Vec<PlacedGlyph>,
    lam_alef: Option<(u16, u16, u16, f32)>,
) -> Vec<PlacedGlyph> {
    let Some((ligature_gid, lam_gid, alef_gid, alef_advance_pt)) = lam_alef else {
        return glyphs;
    };
    let mut out: Vec<PlacedGlyph> = Vec::with_capacity(glyphs.len() + 4);
    for glyph in glyphs {
        if glyph.gid == ligature_gid && glyph.text == "\u{0644}\u{0627}" {
            out.push(PlacedGlyph {
                font: glyph.font,
                gid: alef_gid,
                x: glyph.x,
                y: glyph.y,
                text: "\u{0627}".to_owned(),
            });
            out.push(PlacedGlyph {
                font: glyph.font,
                gid: lam_gid,
                x: glyph.x + alef_advance_pt,
                y: glyph.y,
                text: "\u{0644}".to_owned(),
            });
        } else {
            out.push(glyph);
        }
    }
    out
}

/// Split join controls (ZWNJ/ZWJ) out of glyph texts onto
/// dedicated invisible glyphs.
///
/// `/ToUnicode` maps each glyph id to one string, so a glyph
/// that sometimes carries a trailing ZWNJ (alignment re-attaches
/// orphaned join controls to it) would conflict with its plain
/// occurrences. The font has zero-advance empty glyphs for the
/// join controls themselves; emitting those with the control as
/// their text keeps every other glyph's mapping single-valued
/// and extraction keeps the control at its logical position.
#[must_use]
pub fn insert_join_controls(
    glyphs: Vec<PlacedGlyph>,
    join_gids: (Option<u16>, Option<u16>),
) -> Vec<PlacedGlyph> {
    if join_gids.0.is_none() && join_gids.1.is_none() {
        return glyphs;
    }
    let mut out: Vec<PlacedGlyph> = Vec::with_capacity(glyphs.len() + 4);
    for glyph in glyphs {
        let before = out.len();
        let mut segment = String::new();
        for c in glyph.text.chars() {
            let control_gid = match c {
                '\u{200c}' => join_gids.0,
                '\u{200d}' => join_gids.1,
                _ => None,
            };
            if let Some(gid) = control_gid {
                if !segment.is_empty() {
                    let mut part = glyph.clone();
                    part.text = std::mem::take(&mut segment);
                    out.push(part);
                }
                out.push(PlacedGlyph {
                    font: glyph.font,
                    gid,
                    x: glyph.x,
                    y: glyph.y,
                    text: c.to_string(),
                });
            } else {
                segment.push(c);
            }
        }
        if !segment.is_empty() || out.len() == before {
            let mut part = glyph;
            part.text = segment;
            out.push(part);
        }
    }
    out
}

/// Fallback glyph texts: identity text (marks removed) where
/// known, the shaper's text otherwise.
fn fallback_glyphs(
    mut glyphs: Vec<PlacedGlyph>,
    identity: &HashMap<u16, String>,
) -> Vec<PlacedGlyph> {
    for glyph in &mut glyphs {
        if let Some(text) = identity.get(&glyph.gid) {
            glyph.text = filtered_identity(text).iter().collect();
        }
    }
    glyphs
}

/// Reorder `glyphs` (visual order, from the shaper) into logical
/// order for the source `line`, assigning each glyph the logical
/// substring its identity covers. Falls back to visual order with
/// identity texts when alignment with the line fails.
#[must_use]
pub fn logical_order(
    line: &str,
    glyphs: Vec<PlacedGlyph>,
    identity: &HashMap<u16, String>,
    paint_only_gid: Option<u16>,
) -> Vec<PlacedGlyph> {
    if glyphs.is_empty() {
        return glyphs;
    }
    match align_and_reorder(line, glyphs.clone(), identity, paint_only_gid) {
        Some(aligned) => aligned,
        None => {
            // The shaper may return glyphs in logical rather
            // than visual order (azul does for RTL lines);
            // alignment walks visual order, so retry reversed.
            let mut reversed = glyphs.clone();
            reversed.reverse();
            match align_and_reorder(line, reversed, identity, paint_only_gid) {
                Some(aligned) => aligned,
                None => fallback_glyphs(glyphs, identity),
            }
        }
    }
}

#[rustfmt::skip]
const STANDARD_POST_NAMES: [&str; 258] = [
    ".notdef", ".null", "nonmarkingreturn", "space", "exclam", "quotedbl",
    "numbersign", "dollar", "percent", "ampersand", "quotesingle", "parenleft",
    "parenright", "asterisk", "plus", "comma", "hyphen", "period",
    "slash", "zero", "one", "two", "three", "four",
    "five", "six", "seven", "eight", "nine", "colon",
    "semicolon", "less", "equal", "greater", "question", "at",
    "A", "B", "C", "D", "E", "F",
    "G", "H", "I", "J", "K", "L",
    "M", "N", "O", "P", "Q", "R",
    "S", "T", "U", "V", "W", "X",
    "Y", "Z", "bracketleft", "backslash", "bracketright", "asciicircum",
    "underscore", "grave", "a", "b", "c", "d",
    "e", "f", "g", "h", "i", "j",
    "k", "l", "m", "n", "o", "p",
    "q", "r", "s", "t", "u", "v",
    "w", "x", "y", "z", "braceleft", "bar",
    "braceright", "asciitilde", "Adieresis", "Aring", "Ccedilla", "Eacute",
    "Ntilde", "Odieresis", "Udieresis", "aacute", "agrave", "acircumflex",
    "adieresis", "atilde", "aring", "ccedilla", "eacute", "egrave",
    "ecircumflex", "edieresis", "iacute", "igrave", "icircumflex", "idieresis",
    "ntilde", "oacute", "ograve", "ocircumflex", "odieresis", "otilde",
    "uacute", "ugrave", "ucircumflex", "udieresis", "dagger", "degree",
    "cent", "sterling", "section", "bullet", "paragraph", "germandbls",
    "registered", "copyright", "trademark", "acute", "dieresis", "notequal",
    "AE", "Oslash", "infinity", "plusminus", "lessequal", "greaterequal",
    "yen", "mu", "partialdiff", "summation", "product", "pi",
    "integral", "ordfeminine", "ordmasculine", "Omega", "ae", "oslash",
    "questiondown", "exclamdown", "logicalnot", "radical", "florin", "approxequal",
    "Delta", "guillemotleft", "guillemotright", "ellipsis", "nonbreakingspace", "Agrave",
    "Atilde", "Otilde", "OE", "oe", "endash", "emdash",
    "quotedblleft", "quotedblright", "quoteleft", "quoteright", "divide", "lozenge",
    "ydieresis", "Ydieresis", "fraction", "currency", "guilsinglleft", "guilsinglright",
    "fi", "fl", "daggerdbl", "periodcentered", "quotesinglbase", "quotedblbase",
    "perthousand", "Acircumflex", "Ecircumflex", "Aacute", "Edieresis", "Egrave",
    "Iacute", "Icircumflex", "Idieresis", "Igrave", "Oacute", "Ocircumflex",
    "apple", "Ograve", "Uacute", "Ucircumflex", "Ugrave", "dotlessi",
    "circumflex", "tilde", "macron", "breve", "dotaccent", "ring",
    "cedilla", "hungarumlaut", "ogonek", "caron", "Lslash", "lslash",
    "Scaron", "scaron", "Zcaron", "zcaron", "brokenbar", "Eth",
    "eth", "Yacute", "yacute", "Thorn", "thorn", "minus",
    "multiply", "onesuperior", "twosuperior", "threesuperior", "onehalf", "onequarter",
    "threequarters", "franc", "Gbreve", "gbreve", "Idotaccent", "Scedilla",
    "scedilla", "Cacute", "cacute", "Ccaron", "ccaron", "dcroat",
];

#[rustfmt::skip]
const PRESENTATION_DECOMP: &[(u16, &str)] = &[
    (0xFB50, "ٱ"),
    (0xFB51, "ٱ"),
    (0xFB56, "پ"),
    (0xFB57, "پ"),
    (0xFB58, "پ"),
    (0xFB59, "پ"),
    (0xFB66, "ٹ"),
    (0xFB67, "ٹ"),
    (0xFB68, "ٹ"),
    (0xFB69, "ٹ"),
    (0xFB6A, "ڤ"),
    (0xFB6B, "ڤ"),
    (0xFB6C, "ڤ"),
    (0xFB6D, "ڤ"),
    (0xFB7A, "چ"),
    (0xFB7B, "چ"),
    (0xFB7C, "چ"),
    (0xFB7D, "چ"),
    (0xFB88, "ڈ"),
    (0xFB89, "ڈ"),
    (0xFB8A, "ژ"),
    (0xFB8B, "ژ"),
    (0xFB8C, "ڑ"),
    (0xFB8D, "ڑ"),
    (0xFB8E, "ک"),
    (0xFB8F, "ک"),
    (0xFB90, "ک"),
    (0xFB91, "ک"),
    (0xFB92, "گ"),
    (0xFB93, "گ"),
    (0xFB94, "گ"),
    (0xFB95, "گ"),
    (0xFB9E, "ں"),
    (0xFB9F, "ں"),
    (0xFBA5, "ۀ"),
    (0xFBA7, "ہ"),
    (0xFBA8, "ہ"),
    (0xFBA9, "ہ"),
    (0xFBAA, "ھ"),
    (0xFBAB, "ھ"),
    (0xFBAC, "ھ"),
    (0xFBAD, "ھ"),
    (0xFBAE, "ے"),
    (0xFBAF, "ے"),
    (0xFBB0, "ۓ"),
    (0xFBB1, "ۓ"),
    (0xFBD3, "ڭ"),
    (0xFBD4, "ڭ"),
    (0xFBD5, "ڭ"),
    (0xFBD6, "ڭ"),
    (0xFBD7, "ۇ"),
    (0xFBD8, "ۇ"),
    (0xFBD9, "ۆ"),
    (0xFBDA, "ۆ"),
    (0xFBDB, "ۈ"),
    (0xFBDC, "ۈ"),
    (0xFBDE, "ۋ"),
    (0xFBDF, "ۋ"),
    (0xFBE2, "ۉ"),
    (0xFBE3, "ۉ"),
    (0xFBE8, "ى"),
    (0xFBE9, "ى"),
    (0xFBFC, "ی"),
    (0xFBFD, "ی"),
    (0xFBFE, "ی"),
    (0xFBFF, "ی"),
    (0xFDF2, "الله"),
    (0xFDFC, "ریال"),
    (0xFE70, " ً"),
    (0xFE71, "ـً"),
    (0xFE72, " ٌ"),
    (0xFE74, " ٍ"),
    (0xFE76, " َ"),
    (0xFE77, "ـَ"),
    (0xFE78, " ُ"),
    (0xFE79, "ـُ"),
    (0xFE7A, " ِ"),
    (0xFE7B, "ـِ"),
    (0xFE7C, " ّ"),
    (0xFE7D, "ـّ"),
    (0xFE7E, " ْ"),
    (0xFE7F, "ـْ"),
    (0xFE80, "ء"),
    (0xFE81, "آ"),
    (0xFE82, "آ"),
    (0xFE83, "أ"),
    (0xFE84, "أ"),
    (0xFE85, "ؤ"),
    (0xFE86, "ؤ"),
    (0xFE87, "إ"),
    (0xFE88, "إ"),
    (0xFE89, "ئ"),
    (0xFE8A, "ئ"),
    (0xFE8B, "ئ"),
    (0xFE8C, "ئ"),
    (0xFE8D, "ا"),
    (0xFE8E, "ا"),
    (0xFE8F, "ب"),
    (0xFE90, "ب"),
    (0xFE91, "ب"),
    (0xFE92, "ب"),
    (0xFE93, "ة"),
    (0xFE94, "ة"),
    (0xFE95, "ت"),
    (0xFE96, "ت"),
    (0xFE97, "ت"),
    (0xFE98, "ت"),
    (0xFE99, "ث"),
    (0xFE9A, "ث"),
    (0xFE9B, "ث"),
    (0xFE9C, "ث"),
    (0xFE9D, "ج"),
    (0xFE9E, "ج"),
    (0xFE9F, "ج"),
    (0xFEA0, "ج"),
    (0xFEA1, "ح"),
    (0xFEA2, "ح"),
    (0xFEA3, "ح"),
    (0xFEA4, "ح"),
    (0xFEA5, "خ"),
    (0xFEA6, "خ"),
    (0xFEA7, "خ"),
    (0xFEA8, "خ"),
    (0xFEA9, "د"),
    (0xFEAA, "د"),
    (0xFEAB, "ذ"),
    (0xFEAC, "ذ"),
    (0xFEAD, "ر"),
    (0xFEAE, "ر"),
    (0xFEAF, "ز"),
    (0xFEB0, "ز"),
    (0xFEB1, "س"),
    (0xFEB2, "س"),
    (0xFEB3, "س"),
    (0xFEB4, "س"),
    (0xFEB5, "ش"),
    (0xFEB6, "ش"),
    (0xFEB7, "ش"),
    (0xFEB8, "ش"),
    (0xFEB9, "ص"),
    (0xFEBA, "ص"),
    (0xFEBB, "ص"),
    (0xFEBC, "ص"),
    (0xFEBD, "ض"),
    (0xFEBE, "ض"),
    (0xFEBF, "ض"),
    (0xFEC0, "ض"),
    (0xFEC1, "ط"),
    (0xFEC2, "ط"),
    (0xFEC3, "ط"),
    (0xFEC4, "ط"),
    (0xFEC5, "ظ"),
    (0xFEC6, "ظ"),
    (0xFEC7, "ظ"),
    (0xFEC8, "ظ"),
    (0xFEC9, "ع"),
    (0xFECA, "ع"),
    (0xFECB, "ع"),
    (0xFECC, "ع"),
    (0xFECD, "غ"),
    (0xFECE, "غ"),
    (0xFECF, "غ"),
    (0xFED0, "غ"),
    (0xFED1, "ف"),
    (0xFED2, "ف"),
    (0xFED3, "ف"),
    (0xFED4, "ف"),
    (0xFED5, "ق"),
    (0xFED6, "ق"),
    (0xFED7, "ق"),
    (0xFED8, "ق"),
    (0xFED9, "ك"),
    (0xFEDA, "ك"),
    (0xFEDB, "ك"),
    (0xFEDC, "ك"),
    (0xFEDD, "ل"),
    (0xFEDE, "ل"),
    (0xFEDF, "ل"),
    (0xFEE0, "ل"),
    (0xFEE1, "م"),
    (0xFEE2, "م"),
    (0xFEE3, "م"),
    (0xFEE4, "م"),
    (0xFEE5, "ن"),
    (0xFEE6, "ن"),
    (0xFEE7, "ن"),
    (0xFEE8, "ن"),
    (0xFEE9, "ه"),
    (0xFEEA, "ه"),
    (0xFEEB, "ه"),
    (0xFEEC, "ه"),
    (0xFEED, "و"),
    (0xFEEE, "و"),
    (0xFEEF, "ى"),
    (0xFEF0, "ى"),
    (0xFEF1, "ي"),
    (0xFEF2, "ي"),
    (0xFEF3, "ي"),
    (0xFEF4, "ي"),
    (0xFEF5, "لآ"),
    (0xFEF6, "لآ"),
    (0xFEF7, "لأ"),
    (0xFEF8, "لأ"),
    (0xFEF9, "لإ"),
    (0xFEFA, "لإ"),
    (0xFEFB, "لا"),
    (0xFEFC, "لا"),
];

#[rustfmt::skip]
const AGL_NAMES: &[(&str, char)] = &[
    ("AE", '\u{00C6}'),
    ("AEacute", '\u{01FC}'),
    ("Aacute", '\u{00C1}'),
    ("Abreve", '\u{0102}'),
    ("Acircumflex", '\u{00C2}'),
    ("Adieresis", '\u{00C4}'),
    ("Agrave", '\u{00C0}'),
    ("Amacron", '\u{0100}'),
    ("Aogonek", '\u{0104}'),
    ("Aring", '\u{00C5}'),
    ("Aringacute", '\u{01FA}'),
    ("Atilde", '\u{00C3}'),
    ("Cacute", '\u{0106}'),
    ("Ccaron", '\u{010C}'),
    ("Ccedilla", '\u{00C7}'),
    ("Ccircumflex", '\u{0108}'),
    ("Dcaron", '\u{010E}'),
    ("Dcroat", '\u{0110}'),
    ("Delta", '\u{2206}'),
    ("Eacute", '\u{00C9}'),
    ("Ebreve", '\u{0114}'),
    ("Ecaron", '\u{011A}'),
    ("Ecircumflex", '\u{00CA}'),
    ("Edieresis", '\u{00CB}'),
    ("Edotaccent", '\u{0116}'),
    ("Egrave", '\u{00C8}'),
    ("Emacron", '\u{0112}'),
    ("Eng", '\u{014A}'),
    ("Eogonek", '\u{0118}'),
    ("Eth", '\u{00D0}'),
    ("Euro", '\u{20AC}'),
    ("Gbreve", '\u{011E}'),
    ("Gcircumflex", '\u{011C}'),
    ("Hbar", '\u{0126}'),
    ("Hcircumflex", '\u{0124}'),
    ("IJ", '\u{0132}'),
    ("Iacute", '\u{00CD}'),
    ("Ibreve", '\u{012C}'),
    ("Icircumflex", '\u{00CE}'),
    ("Idieresis", '\u{00CF}'),
    ("Idotaccent", '\u{0130}'),
    ("Igrave", '\u{00CC}'),
    ("Imacron", '\u{012A}'),
    ("Iogonek", '\u{012E}'),
    ("Itilde", '\u{0128}'),
    ("Jcircumflex", '\u{0134}'),
    ("Lacute", '\u{0139}'),
    ("Lcaron", '\u{013D}'),
    ("Ldot", '\u{013F}'),
    ("Lslash", '\u{0141}'),
    ("Nacute", '\u{0143}'),
    ("Ncaron", '\u{0147}'),
    ("Ntilde", '\u{00D1}'),
    ("OE", '\u{0152}'),
    ("Oacute", '\u{00D3}'),
    ("Obreve", '\u{014E}'),
    ("Ocircumflex", '\u{00D4}'),
    ("Odieresis", '\u{00D6}'),
    ("Ograve", '\u{00D2}'),
    ("Ohorn", '\u{01A0}'),
    ("Ohungarumlaut", '\u{0150}'),
    ("Omacron", '\u{014C}'),
    ("Omega", '\u{2126}'),
    ("Oslash", '\u{00D8}'),
    ("Oslashacute", '\u{01FE}'),
    ("Otilde", '\u{00D5}'),
    ("Racute", '\u{0154}'),
    ("Rcaron", '\u{0158}'),
    ("Sacute", '\u{015A}'),
    ("Scaron", '\u{0160}'),
    ("Scedilla", '\u{015E}'),
    ("Scircumflex", '\u{015C}'),
    ("Tbar", '\u{0166}'),
    ("Tcaron", '\u{0164}'),
    ("Thorn", '\u{00DE}'),
    ("Uacute", '\u{00DA}'),
    ("Ubreve", '\u{016C}'),
    ("Ucircumflex", '\u{00DB}'),
    ("Udieresis", '\u{00DC}'),
    ("Ugrave", '\u{00D9}'),
    ("Uhorn", '\u{01AF}'),
    ("Uhungarumlaut", '\u{0170}'),
    ("Umacron", '\u{016A}'),
    ("Uogonek", '\u{0172}'),
    ("Uring", '\u{016E}'),
    ("Utilde", '\u{0168}'),
    ("Wacute", '\u{1E82}'),
    ("Wcircumflex", '\u{0174}'),
    ("Wgrave", '\u{1E80}'),
    ("Yacute", '\u{00DD}'),
    ("Ycircumflex", '\u{0176}'),
    ("Ydieresis", '\u{0178}'),
    ("Ygrave", '\u{1EF2}'),
    ("Zacute", '\u{0179}'),
    ("Zcaron", '\u{017D}'),
    ("Zdotaccent", '\u{017B}'),
    ("aacute", '\u{00E1}'),
    ("abreve", '\u{0103}'),
    ("acircumflex", '\u{00E2}'),
    ("acute", '\u{00B4}'),
    ("acutecomb", '\u{0301}'),
    ("adieresis", '\u{00E4}'),
    ("ae", '\u{00E6}'),
    ("aeacute", '\u{01FD}'),
    ("agrave", '\u{00E0}'),
    ("amacron", '\u{0101}'),
    ("ampersand", '\u{0026}'),
    ("aogonek", '\u{0105}'),
    ("approxequal", '\u{2248}'),
    ("aring", '\u{00E5}'),
    ("aringacute", '\u{01FB}'),
    ("asciicircum", '\u{005E}'),
    ("asciitilde", '\u{007E}'),
    ("asterisk", '\u{002A}'),
    ("at", '\u{0040}'),
    ("atilde", '\u{00E3}'),
    ("backslash", '\u{005C}'),
    ("bar", '\u{007C}'),
    ("braceleft", '\u{007B}'),
    ("braceright", '\u{007D}'),
    ("bracketleft", '\u{005B}'),
    ("bracketright", '\u{005D}'),
    ("breve", '\u{02D8}'),
    ("brokenbar", '\u{00A6}'),
    ("bullet", '\u{2022}'),
    ("cacute", '\u{0107}'),
    ("caron", '\u{02C7}'),
    ("ccaron", '\u{010D}'),
    ("ccedilla", '\u{00E7}'),
    ("ccircumflex", '\u{0109}'),
    ("cedilla", '\u{00B8}'),
    ("cent", '\u{00A2}'),
    ("circumflex", '\u{02C6}'),
    ("colon", '\u{003A}'),
    ("comma", '\u{002C}'),
    ("copyright", '\u{00A9}'),
    ("currency", '\u{00A4}'),
    ("dagger", '\u{2020}'),
    ("daggerdbl", '\u{2021}'),
    ("dcaron", '\u{010F}'),
    ("dcroat", '\u{0111}'),
    ("degree", '\u{00B0}'),
    ("dieresis", '\u{00A8}'),
    ("divide", '\u{00F7}'),
    ("dollar", '\u{0024}'),
    ("dotaccent", '\u{02D9}'),
    ("dotlessi", '\u{0131}'),
    ("eacute", '\u{00E9}'),
    ("ebreve", '\u{0115}'),
    ("ecaron", '\u{011B}'),
    ("ecircumflex", '\u{00EA}'),
    ("edieresis", '\u{00EB}'),
    ("edotaccent", '\u{0117}'),
    ("egrave", '\u{00E8}'),
    ("eight", '\u{0038}'),
    ("ellipsis", '\u{2026}'),
    ("emacron", '\u{0113}'),
    ("emdash", '\u{2014}'),
    ("endash", '\u{2013}'),
    ("eng", '\u{014B}'),
    ("eogonek", '\u{0119}'),
    ("equal", '\u{003D}'),
    ("estimated", '\u{212E}'),
    ("eth", '\u{00F0}'),
    ("exclam", '\u{0021}'),
    ("exclamdbl", '\u{203C}'),
    ("exclamdown", '\u{00A1}'),
    ("figuredash", '\u{2012}'),
    ("five", '\u{0035}'),
    ("fiveeighths", '\u{215D}'),
    ("florin", '\u{0192}'),
    ("four", '\u{0034}'),
    ("fraction", '\u{2044}'),
    ("franc", '\u{20A3}'),
    ("gbreve", '\u{011F}'),
    ("gcircumflex", '\u{011D}'),
    ("germandbls", '\u{00DF}'),
    ("grave", '\u{0060}'),
    ("gravecomb", '\u{0300}'),
    ("greater", '\u{003E}'),
    ("greaterequal", '\u{2265}'),
    ("guillemotleft", '\u{00AB}'),
    ("guillemotright", '\u{00BB}'),
    ("guilsinglleft", '\u{2039}'),
    ("guilsinglright", '\u{203A}'),
    ("hbar", '\u{0127}'),
    ("hcircumflex", '\u{0125}'),
    ("hungarumlaut", '\u{02DD}'),
    ("hyphen", '\u{002D}'),
    ("iacute", '\u{00ED}'),
    ("ibreve", '\u{012D}'),
    ("icircumflex", '\u{00EE}'),
    ("idieresis", '\u{00EF}'),
    ("igrave", '\u{00EC}'),
    ("ij", '\u{0133}'),
    ("imacron", '\u{012B}'),
    ("infinity", '\u{221E}'),
    ("integral", '\u{222B}'),
    ("iogonek", '\u{012F}'),
    ("itilde", '\u{0129}'),
    ("jcircumflex", '\u{0135}'),
    ("kgreenlandic", '\u{0138}'),
    ("lacute", '\u{013A}'),
    ("lcaron", '\u{013E}'),
    ("ldot", '\u{0140}'),
    ("less", '\u{003C}'),
    ("lessequal", '\u{2264}'),
    ("lira", '\u{20A4}'),
    ("logicalnot", '\u{00AC}'),
    ("longs", '\u{017F}'),
    ("lozenge", '\u{25CA}'),
    ("lslash", '\u{0142}'),
    ("macron", '\u{00AF}'),
    ("minus", '\u{2212}'),
    ("minute", '\u{2032}'),
    ("mu", '\u{00B5}'),
    ("multiply", '\u{00D7}'),
    ("nacute", '\u{0144}'),
    ("napostrophe", '\u{0149}'),
    ("ncaron", '\u{0148}'),
    ("nine", '\u{0039}'),
    ("notequal", '\u{2260}'),
    ("ntilde", '\u{00F1}'),
    ("numbersign", '\u{0023}'),
    ("oacute", '\u{00F3}'),
    ("obreve", '\u{014F}'),
    ("ocircumflex", '\u{00F4}'),
    ("odieresis", '\u{00F6}'),
    ("oe", '\u{0153}'),
    ("ogonek", '\u{02DB}'),
    ("ograve", '\u{00F2}'),
    ("ohorn", '\u{01A1}'),
    ("ohungarumlaut", '\u{0151}'),
    ("omacron", '\u{014D}'),
    ("one", '\u{0031}'),
    ("oneeighth", '\u{215B}'),
    ("onehalf", '\u{00BD}'),
    ("onequarter", '\u{00BC}'),
    ("ordfeminine", '\u{00AA}'),
    ("ordmasculine", '\u{00BA}'),
    ("oslash", '\u{00F8}'),
    ("oslashacute", '\u{01FF}'),
    ("otilde", '\u{00F5}'),
    ("paragraph", '\u{00B6}'),
    ("parenleft", '\u{0028}'),
    ("parenright", '\u{0029}'),
    ("partialdiff", '\u{2202}'),
    ("percent", '\u{0025}'),
    ("period", '\u{002E}'),
    ("periodcentered", '\u{00B7}'),
    ("perthousand", '\u{2030}'),
    ("peseta", '\u{20A7}'),
    ("plus", '\u{002B}'),
    ("plusminus", '\u{00B1}'),
    ("product", '\u{220F}'),
    ("question", '\u{003F}'),
    ("questiondown", '\u{00BF}'),
    ("quotedbl", '\u{0022}'),
    ("quotedblbase", '\u{201E}'),
    ("quotedblleft", '\u{201C}'),
    ("quotedblright", '\u{201D}'),
    ("quoteleft", '\u{2018}'),
    ("quotereversed", '\u{201B}'),
    ("quoteright", '\u{2019}'),
    ("quotesinglbase", '\u{201A}'),
    ("quotesingle", '\u{0027}'),
    ("racute", '\u{0155}'),
    ("radical", '\u{221A}'),
    ("rcaron", '\u{0159}'),
    ("registered", '\u{00AE}'),
    ("ring", '\u{02DA}'),
    ("sacute", '\u{015B}'),
    ("scaron", '\u{0161}'),
    ("scedilla", '\u{015F}'),
    ("scircumflex", '\u{015D}'),
    ("second", '\u{2033}'),
    ("section", '\u{00A7}'),
    ("semicolon", '\u{003B}'),
    ("seven", '\u{0037}'),
    ("seveneighths", '\u{215E}'),
    ("six", '\u{0036}'),
    ("slash", '\u{002F}'),
    ("space", '\u{0020}'),
    ("sterling", '\u{00A3}'),
    ("summation", '\u{2211}'),
    ("tbar", '\u{0167}'),
    ("tcaron", '\u{0165}'),
    ("thorn", '\u{00FE}'),
    ("three", '\u{0033}'),
    ("threeeighths", '\u{215C}'),
    ("threequarters", '\u{00BE}'),
    ("tilde", '\u{02DC}'),
    ("tildecomb", '\u{0303}'),
    ("trademark", '\u{2122}'),
    ("two", '\u{0032}'),
    ("uacute", '\u{00FA}'),
    ("ubreve", '\u{016D}'),
    ("ucircumflex", '\u{00FB}'),
    ("udieresis", '\u{00FC}'),
    ("ugrave", '\u{00F9}'),
    ("uhorn", '\u{01B0}'),
    ("uhungarumlaut", '\u{0171}'),
    ("umacron", '\u{016B}'),
    ("underscore", '\u{005F}'),
    ("underscoredbl", '\u{2017}'),
    ("uogonek", '\u{0173}'),
    ("uring", '\u{016F}'),
    ("utilde", '\u{0169}'),
    ("wacute", '\u{1E83}'),
    ("wcircumflex", '\u{0175}'),
    ("wgrave", '\u{1E81}'),
    ("yacute", '\u{00FD}'),
    ("ycircumflex", '\u{0177}'),
    ("ydieresis", '\u{00FF}'),
    ("yen", '\u{00A5}'),
    ("ygrave", '\u{1EF3}'),
    ("zacute", '\u{017A}'),
    ("zcaron", '\u{017E}'),
    ("zdotaccent", '\u{017C}'),
    ("zero", '\u{0030}'),
];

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

    fn idmap(entries: &[(u16, &str)]) -> HashMap<u16, String> {
        entries
            .iter()
            .map(|&(gid, text)| (gid, text.to_owned()))
            .collect()
    }

    fn gids(glyphs: &[PlacedGlyph]) -> Vec<u16> {
        glyphs.iter().map(|g| g.gid).collect()
    }

    fn joined_text(glyphs: &[PlacedGlyph]) -> String {
        glyphs.iter().map(|g| g.text.as_str()).collect()
    }

    #[test]
    fn pure_rtl_reverses_by_identity() {
        // Visual glyphs of «قرارداد همکاری» (word-level glyphs);
        // shaper texts are garbage on purpose — identity alone
        // must drive this.
        let visual = vec![
            glyph(30, 0.0, "junk"),
            glyph(20, 20.0, " "),
            glyph(10, 40.0, "junk"),
        ];
        let identity = idmap(&[(30, "همکاری"), (20, " "), (10, "قرارداد")]);
        let logical = logical_order("قرارداد همکاری", visual, &identity, None);
        assert_eq!(gids(&logical), vec![10, 20, 30]);
        assert_eq!(joined_text(&logical), "قرارداد همکاری");
    }

    #[test]
    fn latin_only_line_unchanged() {
        let visual = vec![glyph(1, 0.0, ""), glyph(2, 30.0, ""), glyph(3, 40.0, "")];
        let identity = idmap(&[(1, "Hello"), (2, " "), (3, "123")]);
        let logical = logical_order("Hello 123", visual, &identity, None);
        assert_eq!(gids(&logical), vec![1, 2, 3]);
        assert_eq!(joined_text(&logical), "Hello 123");
    }

    #[test]
    fn latin_run_inside_rtl_line_reorders() {
        // Visual order of the logical «قرارداد ABC ثبت».
        let visual = vec![
            glyph(40, 0.0, ""),
            glyph(30, 20.0, ""),
            glyph(20, 30.0, ""),
            glyph(15, 55.0, ""),
            glyph(10, 65.0, ""),
        ];
        let identity = idmap(&[
            (40, "ثبت"),
            (30, " "),
            (20, "ABC"),
            (15, " "),
            (10, "قرارداد"),
        ]);
        let logical = logical_order("قرارداد ABC ثبت", visual, &identity, None);
        assert_eq!(gids(&logical), vec![10, 15, 20, 30, 40]);
        assert_eq!(joined_text(&logical), "قرارداد ABC ثبت");
    }

    #[test]
    fn persian_digits_keep_logical_direction() {
        // Visual order of «مبلغ ۴۵۰ تومان».
        let visual = vec![
            glyph(40, 0.0, ""),
            glyph(30, 30.0, ""),
            glyph(20, 40.0, ""),
            glyph(15, 60.0, ""),
            glyph(10, 70.0, ""),
        ];
        let identity = idmap(&[
            (40, "تومان"),
            (30, " "),
            (20, "۴۵۰"),
            (15, " "),
            (10, "مبلغ"),
        ]);
        let logical = logical_order("مبلغ ۴۵۰ تومان", visual, &identity, None);
        assert_eq!(gids(&logical), vec![10, 15, 20, 30, 40]);
        assert_eq!(joined_text(&logical), "مبلغ ۴۵۰ تومان");
    }

    #[test]
    fn zwnj_cluster_by_identity() {
        // Visual glyphs of «می‌شود» with per-letter identities.
        let visual = vec![
            glyph(14, 0.0, ""),
            glyph(13, 7.0, ""),
            glyph(12, 13.0, ""),
            glyph(11, 24.0, ""),
            glyph(10, 33.0, ""),
        ];
        let identity = idmap(&[(14, "د"), (13, "و"), (12, "ش"), (11, "ی"), (10, "م")]);
        let logical = logical_order("می‌شود", visual, &identity, None);
        assert_eq!(gids(&logical), vec![10, 11, 12, 13, 14]);
        assert_eq!(joined_text(&logical), "می‌شود");
    }

    #[test]
    fn lam_alef_ligature_covers_two_chars() {
        // Visual glyphs of «الاتباع»: the ligature glyph covers
        // the logical ل+ا pair.
        let visual = vec![
            glyph(60, 0.0, ""),
            glyph(50, 10.0, ""),
            glyph(40, 20.0, ""),
            glyph(30, 30.0, ""),
            glyph(20, 40.0, ""),
            glyph(10, 50.0, ""),
        ];
        let identity = idmap(&[
            (60, "ع"),
            (50, "ا"),
            (40, "ب"),
            (30, "ت"),
            (20, "ا"),
            (10, "لا"),
        ]);
        let logical = logical_order("الاتباع", visual, &identity, None);
        assert_eq!(gids(&logical), vec![10, 20, 30, 40, 50, 60]);
        assert_eq!(joined_text(&logical), "الاتباع");
    }

    #[test]
    fn identity_mismatch_falls_back_to_identity_texts() {
        // Glyph 1 claims to be ز but the line has د there:
        // alignment must fail and keep visual order with
        // identity texts.
        let visual = vec![glyph(1, 0.0, "shaper"), glyph(2, 10.0, "shaper")];
        let identity = idmap(&[(1, "ز"), (2, "ر")]);
        let logical = logical_order("ارد", visual, &identity, None);
        assert_eq!(gids(&logical), vec![1, 2]);
        assert_eq!(joined_text(&logical), "زر");
    }

    #[test]
    fn lam_alef_la_splits_and_al_keeps_ligature() {
        // «لا» on the ligature glyph splits into components in
        // visual order (alef left, lam right); «ال» keeps the
        // ligature glyph with its text.
        let glyphs = vec![
            glyph(1301, 10.0, "\u{0627}\u{0644}"),
            glyph(1301, 30.0, "\u{0644}\u{0627}"),
        ];
        let fix = Some((1301, 1262, 1173, 8.0));
        let out = resolve_ligature_direction(glyphs, fix);
        assert_eq!(gids(&out), vec![1301, 1173, 1262]);
        assert_eq!(joined_text(&out), "\u{0627}\u{0644}\u{0627}\u{0644}");
        assert_eq!(out[0].x, 10.0);
        assert_eq!(out[1].x, 30.0);
        assert_eq!(out[2].x, 38.0);
    }

    #[test]
    fn duplicate_glyph_repainted_with_paint_only_gid() {
        // Visual glyphs of «الاتباع» plus a duplicate alef glyph
        // after the lam-alef ligature (azul emits one).
        let visual = vec![
            glyph(60, 0.0, ""),
            glyph(50, 10.0, ""),
            glyph(40, 20.0, ""),
            glyph(30, 30.0, ""),
            glyph(20, 40.0, ""),
            glyph(10, 50.0, ""),
            glyph(50, 55.0, ""),
        ];
        let identity = idmap(&[
            (60, "ع"),
            (50, "ا"),
            (40, "ب"),
            (30, "ت"),
            (20, "ا"),
            (10, "لا"),
        ]);
        let logical = logical_order("الاتباع", visual, &identity, Some(1303));
        assert_eq!(joined_text(&logical), "الاتباع");
        assert!(logical.iter().any(|g| g.gid == 1303 && g.text.is_empty()));
    }

    #[test]
    fn join_controls_split_onto_dedicated_glyphs() {
        // ی carrying a trailing ZWNJ from re-attachment.
        let glyphs = vec![glyph(10, 0.0, "ی\u{200c}"), glyph(11, 5.0, "م")];
        let out = insert_join_controls(glyphs, (Some(322), Some(320)));
        assert_eq!(gids(&out), vec![10, 322, 11]);
        assert_eq!(joined_text(&out), "ی\u{200c}م");
    }

    #[test]
    fn identity_for_name_rules() {
        assert_eq!(identity_for_name("space").as_deref(), Some(" "));
        assert_eq!(identity_for_name("period").as_deref(), Some("."));
        assert_eq!(identity_for_name("uni0627").as_deref(), Some("ا"));
        assert_eq!(identity_for_name("uniFEE3.long").as_deref(), Some("م"));
        assert_eq!(identity_for_name("uniFEFB").as_deref(), Some("لا"));
        assert_eq!(identity_for_name("arabic_dot").as_deref(), Some(""));
        assert_eq!(identity_for_name("zero").as_deref(), Some("0"));
        assert_eq!(identity_for_name("A").as_deref(), Some("A"));
        assert_eq!(identity_for_name("afii61664").as_deref(), Some("\u{200c}"));
        assert_eq!(identity_for_name("afii57598").as_deref(), Some("\u{200d}"));
        assert_eq!(identity_for_name(".notdef"), None);
        assert_eq!(identity_for_name("no_such_glyph_name"), None);
    }
}
