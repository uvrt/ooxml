//! Owns: a face's cap-height ratio (`cap_ratio`, asked through [`crate::OfficeTables::cap_ratio`]): its capitals' height over its em, from the
//! measured cap heights `data/cap-heights.tsv` (each measured table's upright `OS/2`
//! `sCapHeight` and units per em, written by `crates/ooxml-fonts/tools/extract_font_metrics.py` from
//! the file its advances are read from) -- what the render width rule sizes an image by
//! (decision render-width-smallest-text-2026-12-06, `ooxml_render::width`).
//!
//! Must not: read a font file, or choose a fallback ratio (the caller's rule does).

use crate::office::OfficeFace;
use crate::substitutes::family_key;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Rows of integers by table key, as the generator writes them for each measured face.
pub(crate) type Rows<const N: usize> = HashMap<String, [u32; N]>;

/// The rows of `text`: a table's name, then `N` integers.
pub(crate) fn rows<const N: usize>(text: &str) -> Rows<N> {
    let row = |line: &str| {
        let mut cells = line.split('\t');
        let name = family_key(cells.next()?);
        let numbers: Option<Vec<u32>> = cells.map(|cell| cell.parse().ok()).collect();
        Some((name, numbers?.try_into().ok()?))
    };
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(row)
        .collect()
}

/// The row, as `row` finds one by a table's name, of the face `family` is drawn with: the face's own
/// table's, else the table's its substitution row measures it with (Calibri's Carlito, the face the
/// raster draws), else the table's of its own cut with weight qualifiers peeled (`metrics_for` and
/// `own_face`: [`crate::OfficeTables`]').
pub(crate) fn family_row<'t, const N: usize>(
    row: impl Fn(&str) -> Option<[u32; N]>,
    family: &str,
    metrics_for: impl Fn(&str) -> Option<&'t OfficeFace>,
    own_face: impl Fn(&str) -> Option<&'t OfficeFace>,
) -> Option<[u32; N]> {
    row(family)
        .or_else(|| metrics_for(family).and_then(|t| row(&t.name)))
        .or_else(|| own_face(family).and_then(|t| row(&t.name)))
}

/// The measured cap heights, by table key: cap height, units per em.
fn caps() -> &'static Rows<2> {
    static CAPS: OnceLock<Rows<2>> = OnceLock::new();
    CAPS.get_or_init(|| rows(include_str!("../data/cap-heights.tsv")))
}

/// The cap-height ratio (capitals' height over the em) of the face `family` is drawn with
/// ([`family_row`]). `None` where no table is known or its face has no `OS/2` cap height.
pub(crate) fn cap_ratio<'t>(
    family: &str,
    metrics_for: impl Fn(&str) -> Option<&'t OfficeFace>,
    own_face: impl Fn(&str) -> Option<&'t OfficeFace>,
) -> Option<f64> {
    let row = |name: &str| caps().get(&family_key(name)).copied();
    let [cap, em] = family_row(row, family, metrics_for, own_face)?;
    (em > 0).then(|| f64::from(cap) / f64::from(em))
}

#[cfg(test)]
mod tests {
    use crate::office::{office_metrics_for, office_own_face};

    fn cap_ratio(family: &str) -> Option<f64> {
        super::cap_ratio(family, office_metrics_for, office_own_face)
    }

    #[test]
    fn a_face_is_read_by_its_table() {
        let carlito = cap_ratio("Carlito").unwrap();
        assert!((carlito - 1314.0 / 2048.0).abs() < 1e-9);
        // Calibri is drawn with Carlito
        assert_eq!(cap_ratio("Calibri"), Some(carlito));
        assert!((cap_ratio("aptos").unwrap() - 1346.0 / 2048.0).abs() < 1e-9);
        assert_eq!(cap_ratio("No Such Face 123"), None);
    }
}
