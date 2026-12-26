//! Reordering shaped glyphs from visual to logical (storage) order.
//!
//! `printpdf`'s shaper returns glyphs in *visual* order: for a
//! right-to-left run that is the reverse of the source string, which
//! is also the order glyphs reach the content stream — so text
//! extraction (`pdftotext`) reads Persian lines backwards even
//! though the `/ToUnicode` map per glyph is correct. PDF readers
//! cannot recover the logical string from a reversed stream without
//! bidi rules, so we reorder here instead: glyphs are emitted in
//! logical order while `show_placed_glyphs` kerns still move the pen
//! to each glyph's shaped position, leaving the rendering unchanged.
//!
//! The reorder is the inverse of UAX #9 rule L2 at *cluster*
//! granularity: the shaper groups glyphs into clusters (one glyph
//! carries the cluster text, the rest carry `""`), clusters never
//! span a direction run, and each cluster takes the embedding level
//! of its first strong character under a simplified level assignment
//! for the scripts this application emits (Arabic/Hebrew, Latin,
//! European and Arabic-Indic digits, neutrals, combining marks).

use printpdf::PlacedGlyph;

/// One shaped cluster: its glyphs in visual order plus the logical
/// substring they were shaped from.
struct Cluster {
    glyphs: Vec<PlacedGlyph>,
    text: String,
    level: u8,
}

/// Sentinel for "neutral, not yet resolved" before assignment.
const UNRESOLVED: u8 = u8::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BidiClass {
    L,
    R,
    En,
    An,
    Neutral,
    /// Combining marks and join controls: never decide a direction.
    Mark,
}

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
            | 0x200C
            | 0x200D
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
    )
}

/// The direction-deciding class of a cluster: its first compound
/// character that is not a combining mark or join control.
fn representative(cluster: &Cluster) -> Option<BidiClass> {
    cluster
        .text
        .chars()
        .map(classify)
        .find(|class| !matches!(class, BidiClass::Mark))
}

fn group_clusters(glyphs: Vec<PlacedGlyph>) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut pending: Vec<PlacedGlyph> = Vec::new();
    for glyph in glyphs {
        if glyph.text.is_empty() {
            // Continuation of the current cluster (a mark or a later
            // glyph of a ligature); before the first text-carrying
            // glyph these buffer into that first cluster.
            match clusters.last_mut() {
                Some(cluster) => cluster.glyphs.push(glyph),
                None => pending.push(glyph),
            }
        } else {
            let mut cluster_glyphs = std::mem::take(&mut pending);
            cluster_glyphs.push(glyph);
            // `text` is on the text-carrying glyph, which is the last
            // pushed here only when pending was empty; keep the text
            // from that specific glyph.
            let text = cluster_glyphs
                .iter()
                .find(|g| !g.text.is_empty())
                .map_or_else(String::new, |g| g.text.clone());
            clusters.push(Cluster {
                glyphs: cluster_glyphs,
                text,
                level: UNRESOLVED,
            });
        }
    }
    if !pending.is_empty() {
        // Glyphs with no text at all (degenerate shaping): keep them
        // as one leading cluster rather than dropping ink.
        clusters.insert(
            0,
            Cluster {
                glyphs: pending,
                text: String::new(),
                level: UNRESOLVED,
            },
        );
    }
    clusters
}

fn assign_levels(clusters: &mut [Cluster]) {
    let paragraph_level = clusters
        .iter()
        .find_map(|cluster| match representative(cluster) {
            Some(BidiClass::L) => Some(0),
            Some(BidiClass::R) => Some(1),
            _ => None,
        })
        .unwrap_or(0);

    for cluster in clusters.iter_mut() {
        cluster.level = match representative(cluster) {
            Some(BidiClass::L) => {
                if paragraph_level == 0 {
                    0
                } else {
                    2
                }
            }
            Some(BidiClass::R) => 1,
            Some(BidiClass::En) => 2,
            Some(BidiClass::An) => {
                if paragraph_level == 0 {
                    2
                } else {
                    3
                }
            }
            _ => UNRESOLVED,
        };
    }

    // Simplified N1/N2 neutral resolution: a neutral run takes the
    // surrounding level when both sides share a direction, otherwise
    // the paragraph embedding level (start/end act as paragraph level).
    let mut index = 0;
    while index < clusters.len() {
        if clusters[index].level != UNRESOLVED {
            index += 1;
            continue;
        }
        let start = index;
        while index < clusters.len() && clusters[index].level == UNRESOLVED {
            index += 1;
        }
        let before = if start == 0 {
            paragraph_level
        } else {
            clusters[start - 1].level
        };
        let after = if index >= clusters.len() {
            paragraph_level
        } else {
            clusters[index].level
        };
        let resolved = if before % 2 == after % 2 {
            before
        } else {
            paragraph_level
        };
        for cluster in &mut clusters[start..index] {
            cluster.level = resolved;
        }
    }
}

/// Inverts UAX #9 L2: applying the level reversals in ascending
/// order to the visual sequence restores the logical sequence.
fn invert_visual_order(clusters: &mut [Cluster]) {
    let Some(lowest_odd) = clusters
        .iter()
        .map(|cluster| cluster.level)
        .filter(|level| level % 2 == 1)
        .min()
    else {
        return;
    };
    let max_level = clusters
        .iter()
        .map(|cluster| cluster.level)
        .max()
        .unwrap_or(lowest_odd);
    for level in lowest_odd..=max_level {
        let mut index = 0;
        while index < clusters.len() {
            if clusters[index].level < level {
                index += 1;
                continue;
            }
            let mut end = index;
            while end < clusters.len() && clusters[end].level >= level {
                end += 1;
            }
            clusters[index..end].reverse();
            index = end;
        }
    }
}

/// Reorder `glyphs` (visual order, from the shaper) into logical
/// order. Glyphs inside a cluster keep their relative order, and
/// every glyph keeps its shaped position, so rendering is unchanged
/// while extraction (`pdftotext`, copy/paste) follows the string.
#[must_use]
pub fn logical_order(glyphs: Vec<PlacedGlyph>) -> Vec<PlacedGlyph> {
    if glyphs.is_empty() {
        return glyphs;
    }
    let mut clusters = group_clusters(glyphs);
    assign_levels(&mut clusters);
    invert_visual_order(&mut clusters);
    clusters
        .into_iter()
        .flat_map(|cluster| cluster.glyphs)
        .collect()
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
    fn pure_rtl_clusters_reverse() {
        // Logical: «قرارداد همکاری» — visual order is the reverse.
        let visual = vec![
            glyph(30, 0.0, "همکاری"),
            glyph(20, 50.0, " "),
            glyph(10, 60.0, "قرارداد"),
        ];
        let logical = logical_order(visual);
        assert_eq!(gids(&logical), vec![10, 20, 30]);
        assert_eq!(joined_text(&logical), "قرارداد همکاری");
    }

    #[test]
    fn latin_only_line_is_unchanged() {
        let visual = vec![
            glyph(1, 0.0, "Hello"),
            glyph(2, 30.0, " "),
            glyph(3, 40.0, "123"),
        ];
        let logical = logical_order(visual);
        assert_eq!(gids(&logical), vec![1, 2, 3]);
        assert_eq!(joined_text(&logical), "Hello 123");
    }

    #[test]
    fn latin_run_inside_rtl_line_reorders() {
        // Logical: «قرارداد ABC ثبت» — visual: ثبت space ABC space قرارداد.
        let visual = vec![
            glyph(40, 0.0, "ثبت"),
            glyph(30, 20.0, " "),
            glyph(20, 30.0, "ABC"),
            glyph(15, 55.0, " "),
            glyph(10, 65.0, "قرارداد"),
        ];
        let logical = logical_order(visual);
        assert_eq!(gids(&logical), vec![10, 15, 20, 30, 40]);
        assert_eq!(joined_text(&logical), "قرارداد ABC ثبت");
    }

    #[test]
    fn persian_digits_keep_logical_direction() {
        // Logical: «مبلغ ۴۵۰ تومان» (۴۵۰ = U+06F4 U+06F5 U+06F0, class EN).
        let visual = vec![
            glyph(40, 0.0, "تومان"),
            glyph(30, 30.0, " "),
            glyph(20, 40.0, "۴۵۰"),
            glyph(15, 60.0, " "),
            glyph(10, 70.0, "مبلغ"),
        ];
        let logical = logical_order(visual);
        assert_eq!(gids(&logical), vec![10, 15, 20, 30, 40]);
        assert_eq!(joined_text(&logical), "مبلغ ۴۵۰ تومان");
    }

    #[test]
    fn empty_text_glyphs_travel_with_their_cluster() {
        // The second glyph (a mark, empty text) belongs to cluster 10.
        let visual = vec![
            glyph(20, 0.0, "همکاری"),
            glyph(11, 40.0, ""),
            glyph(10, 45.0, "قرارداد"),
        ];
        // Visual grouping puts gid 11 with cluster 20 (it follows it);
        // after reversal the cluster order flips as a whole.
        let logical = logical_order(visual);
        assert_eq!(joined_text(&logical), "قراردادهمکاری");
        assert_eq!(logical.len(), 3);
    }

    #[test]
    fn zwnj_cluster_uses_first_strong_character() {
        // «می‌خواهم» is one cluster in shaping; ZWNJ must not flip it.
        let visual = vec![
            glyph(30, 0.0, "را"),
            glyph(20, 15.0, " "),
            glyph(10, 25.0, "می‌خواهم"),
        ];
        let logical = logical_order(visual);
        assert_eq!(gids(&logical), vec![10, 20, 30]);
        assert_eq!(joined_text(&logical), "می‌خواهم را");
    }
}
