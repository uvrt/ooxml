//! Owns: how far a face reaches above and below its baseline as Windows reads it (`reach`, asked through
//! [`crate::OfficeTables::reach`]), from `data/reaches.tsv` (written by
//! `crates/ooxml-fonts/tools/extract_font_metrics.py`): the `OS/2` win ascent and descent, or, where the
//! face sets USE_TYPO_METRICS, the typographic ascender with its line gap, and the descender -- what
//! PowerPoint stands a picture bullet by (decision text-bullets-2026-12-30). A line's own box is shared
//! by the `hhea` metrics ([`crate::OfficeFace`]).
//!
//! Must not: read a font file, or choose what stands in for a face without a row (the caller does).

use crate::cap::{family_row, rows, Rows};
use crate::office::OfficeFace;
use std::sync::OnceLock;

/// The reaches, by table key: up, down, units per em.
fn reaches() -> &'static Rows<3> {
    static REACHES: OnceLock<Rows<3>> = OnceLock::new();
    REACHES.get_or_init(|| rows(include_str!("../data/reaches.tsv")))
}

/// How far the face `family` is drawn with reaches up and down, in ems, found as
/// [`crate::cap::cap_ratio`] finds its table; `None` for one without a row.
pub(crate) fn reach<'t>(
    family: &str,
    metrics_for: impl Fn(&str) -> Option<&'t OfficeFace>,
    own_face: impl Fn(&str) -> Option<&'t OfficeFace>,
) -> Option<(f64, f64)> {
    let [up, down, em] = family_row(reaches(), family, metrics_for, own_face)?.map(f64::from);
    (em > 0.0).then_some((up / em, down / em))
}

#[cfg(test)]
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
        assert_eq!(reach("No Such Face 123"), None);
    }
}
