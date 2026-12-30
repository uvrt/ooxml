//! Owns: how far a face reaches above and below its baseline as Windows reads it (`reach`, asked through
//! [`crate::OfficeTables::reach`]), from `data/reaches.tsv` (written by
//! `crates/ooxml-fonts/tools/extract_font_metrics.py`): the `OS/2` win ascent and descent, or, where the
//! face sets USE_TYPO_METRICS, the typographic ascender with its line gap, and the descender -- what
//! PowerPoint stands a picture bullet by (decision text-bullets-2026-12-30) and shares a line's box
//! by (text-reaches-2026-12-30).
//!
//! And the same of a face whose file is at hand ([`of_file`]): an application's, a document's.
//!
//! Must not: find a font file, or choose what stands in for a face without a row (the caller does).

use crate::be::{i16_at, u16_at};
use crate::cap::{family_row, rows, Rows};
use crate::office::OfficeFace;
use crate::substitutes::{family_key, substitution_for};
use std::sync::OnceLock;

/// The reaches, by table key: up, down, units per em.
fn reaches() -> &'static Rows<3> {
    static REACHES: OnceLock<Rows<3>> = OnceLock::new();
    REACHES.get_or_init(|| rows(include_str!("../data/reaches.tsv")))
}

/// How far the face `family` reaches up and down, in ems: by its own row, else that of the face its
/// substitution row names (Arial, not the Arimo it is drawn with, whose numbers may be others), else
/// as [`crate::cap::cap_ratio`] finds its table; `None` for one without a row.
pub(crate) fn reach<'t>(
    family: &str,
    metrics_for: impl Fn(&str) -> Option<&'t OfficeFace>,
    own_face: impl Fn(&str) -> Option<&'t OfficeFace>,
) -> Option<(f64, f64)> {
    let own = |name: &str| reaches().get(&family_key(name)).copied();
    let named = own(family).or_else(|| own(&substitution_for(family)?.office));
    let found = named.or_else(|| family_row(reaches(), family, metrics_for, own_face));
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

    #[test]
    fn a_face_reaches_as_windows_reads_it() {
        let reach = |family: &str| super::reach(family, office_metrics_for, office_own_face);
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
