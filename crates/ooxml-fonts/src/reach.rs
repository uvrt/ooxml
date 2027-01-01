//! Owns: how far a face reaches above and below its baseline as Windows reads it (`reach`, asked through
//! [`crate::OfficeTables::reach`]), from `data/reaches.tsv` (written by
//! `crates/ooxml-fonts/tools/extract_font_metrics.py`) and `data/reach-cuts.tsv` (read on Windows): the `OS/2` win ascent and descent, or, where the
//! face sets USE_TYPO_METRICS, the typographic ascender with its line gap, and the descender -- what
//! PowerPoint stands a picture bullet by (decision text-bullets-2026-12-30) and shares a line's box
//! by (text-reaches-2026-12-30). A family's bold and italic cuts have rows of their own where they
//! say otherwise than its upright (text-reach-cuts-2027-01-01).
//!
//! And the same of a face whose file is at hand ([`of_file`]): an application's, a document's.
//!
//! Must not: find a font file, or choose what stands in for a face without a row (the caller does).

use crate::be::{i16_at, u16_at};
use crate::cap::{family_row, rows, Rows};
use crate::office::{Cut, OfficeFace};
use crate::substitutes::{family_key, substitution_for};
use ooxml_base::Style;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The uprights' reaches, by table key: up, down, units per em.
fn reaches() -> &'static Rows<3> {
    static REACHES: OnceLock<Rows<3>> = OnceLock::new();
    REACHES.get_or_init(|| rows(include_str!("../data/reaches.tsv")))
}

/// Each family's cuts, by table key, with what a row of [`reaches`] says of each.
type CutReaches = HashMap<String, Vec<(Cut, [u32; 3])>>;

/// The bold, italic and bold italic cuts' of the families whose cuts do not all reach as far, as
/// [`reaches`]: every cut such a family has.
fn cut_reaches() -> &'static CutReaches {
    static CUTS: OnceLock<CutReaches> = OnceLock::new();
    CUTS.get_or_init(|| {
        let mut out = CutReaches::new();
        for line in include_str!("../data/reach-cuts.tsv").lines() {
            let mut cells = line.split('\t');
            let (Some(name), Some(cut)) = (cells.next(), cells.next().and_then(cut_named)) else {
                continue;
            };
            let numbers: Vec<u32> = cells.filter_map(|cell| cell.parse().ok()).collect();
            if let Ok(numbers) = numbers.try_into() {
                out.entry(family_key(name)).or_default().push((cut, numbers));
            }
        }
        out
    })
}

/// The cut a row of `data/reach-cuts.tsv` names.
fn cut_named(name: &str) -> Option<Cut> {
    match name {
        "bold" => Some(Cut::Bold),
        "italic" => Some(Cut::Italic),
        "bold_italic" => Some(Cut::BoldItalic),
        _ => None,
    }
}

/// The row of the face with the table `name` in `style`: that cut's, else the nearest's the family
/// has ([`Cut::order`]: Windows draws a bold italic it lacks from the bold, and stands it so), else
/// the upright's. `None` where the upright has none.
fn row(name: &str, style: Style) -> Option<[u32; 3]> {
    let key = family_key(name);
    let upright = reaches().get(&key).copied()?;
    let own = cut_reaches().get(&key);
    let cut = |cut: &Cut| own?.iter().find(|(c, _)| c == cut).map(|(_, numbers)| *numbers);
    Some(Cut::of(style).order().iter().find_map(cut).unwrap_or(upright))
}

/// How far the face `family` reaches up and down in `style`, in ems: by its own row, else that of
/// the face its substitution row names (Arial, not the Arimo it is drawn with, whose numbers may be
/// others), else as [`crate::cap::cap_ratio`] finds its table; `None` for one without a row.
pub(crate) fn reach<'t>(
    family: &str,
    style: Style,
    metrics_for: impl Fn(&str) -> Option<&'t OfficeFace>,
    own_face: impl Fn(&str) -> Option<&'t OfficeFace>,
) -> Option<(f64, f64)> {
    let row = |name: &str| row(name, style);
    let named = row(family).or_else(|| row(&substitution_for(family)?.office));
    let found = named.or_else(|| family_row(row, family, metrics_for, own_face));
    let [up, down, em] = found?.map(f64::from);
    (em > 0.0).then_some((up / em, down / em))
}

/// How far the face whose `OS/2` table is `os2` reaches up and down as Windows reads it, font
/// units: what the rows are made of. `None` where the table is too short or says nothing, and for a
/// `variable` face that sets USE_TYPO_METRICS and has a line gap: PowerPoint stands those of Windows
/// (Sitka, Bahnschrift) without it, as their `hhea` metrics say.
pub(crate) fn of_file(os2: &[u8], variable: bool) -> Option<(u32, u32)> {
    let (up, down) = if u16_at(os2, 62)? & 0x80 != 0 {
        let typo = |at: usize| i16_at(os2, at).map(i32::from);
        let gap = typo(72)?;
        if variable && gap != 0 {
            return None;
        }
        (typo(68)? + gap, -typo(70)?)
    } else {
        (i32::from(u16_at(os2, 74)?), i32::from(u16_at(os2, 76)?))
    };
    let (up, down) = (u32::try_from(up).ok()?, u32::try_from(down).ok()?);
    (up + down > 0).then_some((up, down))
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use crate::office::{office_metrics_for, office_own_face};
    use ooxml_base::Style;

    #[test]
    fn a_face_reaches_as_windows_reads_it() {
        let reach = |family: &str| super::reach(family, Style::REGULAR, office_metrics_for, office_own_face);
        // USE_TYPO_METRICS: the typographic ascender (2800) and line gap (2867); win is 4880 and 2660
        assert_eq!(reach("Gabriola"), Some((5667.0 / 4096.0, 1296.0 / 4096.0)));
        // win: its hhea ascender and descender are 1521 and 527
        assert_eq!(reach("Consolas"), Some((1884.0 / 2048.0, 514.0 / 2048.0)));
        // Calibri is drawn with Carlito
        assert_eq!(reach("Calibri"), reach("Carlito"));
        // Arial's own win ascent, not Arimo's (1921)
        let arial = Some((1854.0 / 2048.0, 434.0 / 2048.0));
        for name in ["Arial", "Arial Bold", "Helvetica", "Liberation Sans"] {
            assert_eq!(reach(name), arial, "{name}");
        }
        assert_eq!(reach("Arimo"), Some((1921.0 / 2048.0, 434.0 / 2048.0)));
        // its own, not those of the Noto Sans JP it is measured with
        assert_eq!(reach("游ゴシック"), Some((2017.0 / 2048.0, 619.0 / 2048.0)));
        // variable on Windows: without the line gap (563)
        assert_eq!(reach("Sitka Text"), Some((1703.0 / 2250.0, 547.0 / 2250.0)));
        assert_eq!(reach("No Such Face 123"), None);
    }

    #[test]
    fn a_cut_reaches_by_numbers_of_its_own() {
        let reach = |family: &str, style| super::reach(family, style, office_metrics_for, office_own_face);
        let [regular, bold, italic, both] = [Style::REGULAR, Style::BOLD, Style::ITALIC, Style::BOLD_ITALIC];
        let heavy = Some((885.0 / 1000.0, 198.0 / 1000.0));
        assert_eq!(reach("NanumGothic", bold), heavy);
        // it has a bold and no italics
        assert_eq!(reach("NanumGothic", both), heavy);
        assert_eq!(reach("NanumGothic", italic), reach("NanumGothic", regular));
        // all four
        let cordia = [regular, bold, italic, both].map(|style| reach("cordia new", style).unwrap().1 * 4096.0);
        assert_eq!(cordia, [2000.0, 1708.0, 1876.0, 1634.0]);
        // a name in another language
        assert_eq!(reach("游ゴシック", bold), reach("Yu Gothic", bold));
        assert_ne!(reach("游ゴシック", bold), reach("游ゴシック", regular));
        // no rows of its own: its cuts reach as its upright
        assert_eq!(reach("Arial", bold), reach("Arial", regular));
        assert_eq!(reach("No Such Face 123", bold), None);
    }

    /// Kept by hand: sorted, no cut twice, each read, and each of a family with an upright here.
    #[test]
    fn the_rows_of_cuts_are_in_order() {
        let text = include_str!("../data/reach-cuts.tsv");
        let rows: Vec<Vec<&str>> = text
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| line.split('\t').collect())
            .collect();
        for pair in rows.windows(2) {
            assert!(pair[0][..2] < pair[1][..2], "{pair:?}");
        }
        for row in &rows {
            assert!(super::reaches().contains_key(&super::family_key(row[0])), "{row:?}");
        }
        assert_eq!(super::cut_reaches().values().map(Vec::len).sum::<usize>(), rows.len());
    }

    #[test]
    fn a_file_says_how_far_its_face_reaches() {
        let os2 = |typographic: bool| {
            let mut table = vec![0; 78];
            let words = [
                (62, if typographic { 0x80 } else { 0 }),
                (68, 700),
                (72, 90),
                (74, 950),
                (76, 250),
            ];
            for (at, value) in words.into_iter().chain([(70, 0xffff - 199)]) {
                table[at..at + 2].copy_from_slice(&u16::to_be_bytes(value));
            }
            table
        };
        assert_eq!(super::of_file(&os2(false), false), Some((950, 250)));
        assert_eq!(super::of_file(&os2(false), true), Some((950, 250)));
        assert_eq!(super::of_file(&os2(true), false), Some((790, 200)));
        assert_eq!(super::of_file(&os2(true), true), None);
        assert_eq!(super::of_file(&os2(false)[..70], false), None);
        assert_eq!(super::of_file(&[0; 78], false), None);
    }
}
