//! Owns: the one rule for a slide's text in a file the font package ships in a newer version than
//! Windows has: it is set by the numbers of Windows' version and drawn with the package's letters.
//! Those are Open Sans's (decision open-sans-windows-2027-01-02): 1.10's advances and `kern` pairs
//! (`data/open-sans-windows.tsv`, integers written by `tools/open_sans_windows.py`), by the package's
//! file, each named with the SHA-256 it is pinned to. Any other file, an application's or a deck's,
//! the very same bytes too, is set by what it says itself: whoever reads a face says which of its
//! cuts are the package's own files ([`set_on_slides`]).
//!
//! Must not: read a font file, or say who is on a slide (the resolver and
//! [`crate::OfficeTables::for_slides`] do; a Word page and a sheet take the face as its file is).

use crate::measured::read_from;
use crate::office::{advances, read_matrix, ClassMatrix, Cut, CutRows, KernClasses, OfficeFace};
use ooxml_base::Style;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const TABLE: &str = include_str!("../data/open-sans-windows.tsv");

/// What Windows' version of the package's files says otherwise.
struct Rows {
    /// By file name: its units per em, and the advances that differ.
    files: HashMap<&'static str, (u32, HashMap<char, u32>)>,
    /// The pairs, every cut's.
    pairs: Arc<ClassMatrix>,
}

fn rows() -> &'static Rows {
    static READ: OnceLock<Rows> = OnceLock::new();
    READ.get_or_init(|| {
        let mut files: HashMap<&str, (u32, HashMap<char, u32>)> = HashMap::new();
        let mut pairs = ClassMatrix::default();
        for line in TABLE.lines().filter(|l| !l.starts_with('#')) {
            let fields: Vec<&'static str> = line.split('\t').collect();
            match fields.as_slice() {
                ["file", name, _, _, em] => files.entry(*name).or_default().0 = em.parse().unwrap_or_default(),
                ["widths", name, widths] => files.entry(*name).or_default().1 = advances(widths),
                [kind, classes @ ..] => read_matrix(&mut pairs, kind, classes),
                [] => {}
            }
        }
        Rows {
            files,
            pairs: Arc::new(pairs),
        }
    })
}

/// Gives `face` what a slide sets it by where that is not what its files say. `cuts`: the slots it was
/// read from, each with its file's name where that is the package's own file.
pub(crate) fn set_on_slides(face: &mut OfficeFace, cuts: &[((bool, bool), Option<&str>)]) {
    let rows = rows();
    let mut slides: Option<OfficeFace> = None;
    for style in [Style::REGULAR, Style::BOLD, Style::ITALIC, Style::BOLD_ITALIC] {
        let cut = Cut::of(style);
        if face.rows(cut).widths.is_empty() {
            continue;
        }
        let read = read_from(style)
            .iter()
            .find_map(|s| cuts.iter().find(|(slot, _)| slot == s));
        let Some((em, widths)) = read.and_then(|(_, file)| rows.files.get((*file)?)) else {
            continue;
        };
        let (em, units) = ((*em).max(1), face.units_per_em);
        // (a family's table is in the em of its upright, which may be another's file)
        let scaled = |v: u32| (v * units + em / 2) / em;
        let set = slides.get_or_insert_with(|| face.clone()).rows_mut(cut);
        for (&ch, &width) in widths {
            if let Some(own) = set.widths.insert(ch, scaled(width)) {
                set.drawn.insert(ch, own);
            }
        }
        let scale = f64::from(units) / f64::from(em);
        set.windows_kerning = Some(KernClasses::Shared(Arc::clone(&rows.pairs), scale));
    }
    let Some(mut slides) = slides else {
        return;
    };
    // a cut that is no such file kerns by its own table, or not at all: never by another cut's
    for rows in slides.cuts.iter_mut().filter(|rows| !rows.widths.is_empty()) {
        let CutRows {
            windows_kerning,
            legacy_kerning,
            ..
        } = rows;
        if windows_kerning.is_none() && legacy_kerning.is_none() {
            *windows_kerning = Some(KernClasses::Pairs(HashMap::new()));
        }
    }
    face.slides = Some(Arc::new(slides));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::bundle_pin;
    use crate::office::KerningSource;

    /// Every row is of a file the package is pinned to, as it was when the row was written: another
    /// release of Open Sans needs the table written again.
    #[test]
    fn the_rows_are_of_the_pinned_files() {
        let mut files = 0;
        for line in TABLE.lines().filter(|l| l.starts_with("file\t")) {
            let fields: Vec<&str> = line.split('\t').collect();
            let pinned = bundle_pin().files.iter().find(|f| f.name == fields[1]).unwrap();
            assert_eq!(pinned.sha256, fields[2], "{}", fields[1]);
            assert_eq!(fields[4], "2048");
            files += 1;
        }
        let shipped = bundle_pin().files.iter().filter(|f| f.name.starts_with("OpenSans-"));
        assert_eq!(files, shipped.count());
        assert_eq!(rows().files.len(), files);
        assert!(rows()
            .files
            .values()
            .all(|(em, widths)| *em == 2048 && widths.len() > 100));
    }

    fn face(em: u32, cuts: &[(Cut, u32)]) -> OfficeFace {
        let mut out = OfficeFace {
            units_per_em: em,
            ..OfficeFace::default()
        };
        for &(cut, width) in cuts {
            out.rows_mut(cut).widths = HashMap::from([(',', width), ('T', 1), ('o', 2)]);
        }
        out
    }

    const REGULAR: (bool, bool) = (false, false);
    const BOLD: (bool, bool) = (true, false);

    #[test]
    fn the_packages_file_is_set_by_windows_numbers_and_drawn_by_its_own() {
        let mut own = face(2048, &[(Cut::Upright, 530)]);
        set_on_slides(&mut own, &[(REGULAR, Some("OpenSans-Regular.ttf"))]);
        assert_eq!(own.advance(',', Style::REGULAR), Some(530), "a Word page's");
        assert!(!own.kerns_from(KerningSource::POWERPOINT));
        let slide = own.on_slides();
        assert_eq!(slide.advance(',', Style::REGULAR), Some(502));
        assert_eq!(slide.drawn_advance(',', Style::REGULAR), Some(530));
        let kern = |source| slide.kern_from(source, 'T', 'o', Style::REGULAR);
        assert!(kern(KerningSource::POWERPOINT) < 0);
        assert_eq!(kern(KerningSource::WORD), 0);
    }

    #[test]
    fn another_file_keeps_its_own_numbers() {
        let mut own = face(2048, &[(Cut::Upright, 530)]);
        set_on_slides(&mut own, &[(REGULAR, None)]);
        assert!(own.slides.is_none());
        set_on_slides(&mut own, &[(REGULAR, Some("Lato-Regular.ttf"))]);
        assert!(own.slides.is_none() && std::ptr::eq(own.on_slides(), &own));
    }

    /// An application's bold, which has no pairs, beside the package's regular: not kerned by that
    /// one's. And its regular of another em beside the package's bold.
    #[test]
    fn a_family_of_both_takes_each_cut_by_its_file() {
        let mut own = face(2048, &[(Cut::Upright, 530), (Cut::Bold, 600)]);
        set_on_slides(&mut own, &[(REGULAR, Some("OpenSans-Regular.ttf")), (BOLD, None)]);
        let slide = own.on_slides();
        let kern = |style| slide.kern_from(KerningSource::POWERPOINT, 'T', 'o', style);
        assert_eq!((slide.advance(',', Style::BOLD), kern(Style::BOLD)), (Some(600), 0));
        assert!(kern(Style::REGULAR) < 0);
        let whole = kern(Style::REGULAR);

        let mut own = face(1024, &[(Cut::Upright, 265), (Cut::Bold, 292)]);
        set_on_slides(&mut own, &[(REGULAR, None), (BOLD, Some("OpenSans-Bold.ttf"))]);
        let slide = own.on_slides();
        let kern = |style| slide.kern_from(KerningSource::POWERPOINT, 'T', 'o', style);
        assert!(slide.kerns_from(KerningSource::POWERPOINT));
        assert_eq!(
            (slide.advance(',', Style::REGULAR), kern(Style::REGULAR)),
            (Some(265), 0)
        );
        assert_eq!(slide.advance(',', Style::BOLD), Some(297), "594 of 2048");
        assert!((kern(Style::BOLD) * 2 - whole).abs() <= 1);
    }
}
