//! Owns: the Office tables a measure reads ([`OfficeTables`]): the one way to them, made from
//! the font bundle a build is pinned to ([`FontBundle`]) and handed to every measure that reads
//! them -- a deck's, a diagram's, a chart's, a metafile's, a drawing's in Word, a sheet's
//! column widths -- rather than reached through a global. A family is answered from the faces
//! the bundle lays out from its own files ([`OfficeTables::bundle_faces`]), else from the
//! measured tables compiled in ([`crate::office`]).
//!
//! Must not: choose between the bundle's faces and a document's or a folder's (the lookup order
//! is [`crate::resolver`]'s), or read a file other than the bundle's, through its store.

use crate::bundle::{BundleError, FontBundle};
use crate::catalogue::{Folder, Location};
use crate::folders::FolderTables;
use crate::measured::metrics_from_files;
use crate::office::{self, OfficeFace};
use crate::store::FontStore;
use crate::substitutes::family_key;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

/// A face's `(bold, italic)` slot.
type Slot = (bool, bool);

/// A family the bundle lays out from its own files: its name and its file for each slot.
type FileFamily = (&'static str, [(Slot, &'static str); 4]);

/// The families the bundle lays out from its own files, ahead of any measured table of the
/// same family (decision from-file-faces-2026-12-17): open faces PowerPoint lays out with
/// their own advances, all four cuts. The bundle's other faces are measured from the tables
/// compiled in (clones standing in for Office faces, measured from Office).
pub(crate) const FROM_FILE: [FileFamily; 2] = [
    (
        "Lato",
        [
            ((false, false), "Lato-Regular.ttf"),
            ((true, false), "Lato-Bold.ttf"),
            ((false, true), "Lato-Italic.ttf"),
            ((true, true), "Lato-BoldItalic.ttf"),
        ],
    ),
    (
        "Open Sans",
        [
            ((false, false), "OpenSans-Regular.ttf"),
            ((true, false), "OpenSans-Bold.ttf"),
            ((false, true), "OpenSans-Italic.ttf"),
            ((true, true), "OpenSans-BoldItalic.ttf"),
        ],
    ),
];

/// The Office tables a measure reads: the bundle's own faces, then the measured tables.
pub struct OfficeTables {
    bundle: FontBundle,
    store: Arc<dyn FontStore>,
    /// The faces read from the bundle's files, by family key, built when first asked for.
    from_file: OnceLock<BTreeMap<String, Arc<OfficeFace>>>,
    /// The bundle's files by name, scanned when first asked for.
    files: OnceLock<FolderTables>,
}

impl std::fmt::Debug for OfficeTables {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OfficeTables")
            .field("bundle", &self.bundle)
            .finish_non_exhaustive()
    }
}

/// Two are the same tables where their bundles are.
impl PartialEq for OfficeTables {
    fn eq(&self, other: &OfficeTables) -> bool {
        self.bundle == other.bundle
    }
}

impl Eq for OfficeTables {}

impl OfficeTables {
    /// The tables of the bundle in `folder`, read through `store` ([`FontBundle::open`]: every
    /// pinned file there and the pinned one).
    ///
    /// # Errors
    /// [`BundleError`] where the folder is not the bundle this build is pinned to.
    pub fn open(store: Arc<dyn FontStore>, folder: &str) -> Result<OfficeTables, BundleError> {
        let bundle = FontBundle::open(store.as_ref(), folder)?;
        Ok(OfficeTables::new(bundle, store))
    }

    /// The tables of `bundle`, opened already, its files read through `store`.
    #[must_use]
    pub fn new(bundle: FontBundle, store: Arc<dyn FontStore>) -> OfficeTables {
        OfficeTables {
            bundle,
            store,
            from_file: OnceLock::new(),
            files: OnceLock::new(),
        }
    }

    /// The bundle's files by the names they answer to.
    pub(crate) fn files(&self) -> &FolderTables {
        self.files.get_or_init(|| {
            let folder = Folder {
                location: Location::Folder,
                path: self.bundle.folder().to_owned(),
            };
            FolderTables::new(Arc::clone(&self.store), &[folder])
        })
    }

    /// The bundle.
    #[must_use]
    pub fn bundle(&self) -> &FontBundle {
        &self.bundle
    }

    /// The store the bundle's files are read through.
    #[must_use]
    pub fn store(&self) -> &Arc<dyn FontStore> {
        &self.store
    }

    /// The faces the bundle lays out from its own files, by family key; a family whose files cannot be read is left
    /// out (its files were checked when the bundle was opened).
    pub fn bundle_faces(&self) -> &BTreeMap<String, Arc<OfficeFace>> {
        self.from_file
            .get_or_init(|| read_faces(&self.bundle, self.store.as_ref(), &FROM_FILE))
    }

    /// The bundle's face of `family`. Asked for on every measure of a run, so an ASCII name
    /// (nearly every one) is matched against the bundle's few family keys in place: its
    /// [`family_key`] is its trimmed ASCII lower case, and is not built.
    fn bundle_face(&self, family: &str) -> Option<&OfficeFace> {
        let faces = self.bundle_faces();
        if family.is_ascii() {
            let trimmed = family.trim();
            return faces
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(trimmed))
                .map(|(_, face)| face.as_ref());
        }
        faces.get(&family_key(family)).map(AsRef::as_ref)
    }

    /// The table `family` is measured with: the bundle's face of that family, else its
    /// substitution row's measured table; `None` when nothing is known of it.
    pub fn metrics_for(&self, family: &str) -> Option<&OfficeFace> {
        self.bundle_face(family).or_else(|| office::office_metrics_for(family))
    }

    /// The table of the very face `family` names (weight qualifiers peeled, or its English
    /// name), including the faces no substitution row points at ([`office::office_own_face`]).
    pub fn own_face(&self, family: &str) -> Option<&OfficeFace> {
        self.bundle_face(family).or_else(|| office::office_own_face(family))
    }

    /// The table of the cut `family` names by its own name alone ([`office::office_cut`]).
    pub fn cut(&self, family: &str) -> Option<&OfficeFace> {
        self.bundle_face(family).or_else(|| office::office_cut(family))
    }

    /// The table of the very face `family` names, for a caller that must know that face's own
    /// widths or say it cannot ([`office::own_metrics`]: a sheet's fitted column widths).
    pub fn own_metrics(&self, family: &str) -> Option<&OfficeFace> {
        if family.is_empty() {
            return None;
        }
        self.bundle_face(family).or_else(|| office::own_metrics(family))
    }

    /// Whether `family` has the symbol code `ch` aliases ([`crate::symbols`]): its map, else
    /// its table's advances.
    #[must_use]
    pub fn has_symbol_code(&self, family: &str, ch: char) -> Option<bool> {
        crate::symbols::has_symbol_code(family, ch, |f| {
            self.own_face(f).or_else(|| self.cut(f)).or_else(|| self.metrics_for(f))
        })
    }

    /// The cap-height ratio of the face `family` is drawn with ([`crate::cap`]).
    #[must_use]
    pub fn cap_ratio(&self, family: &str) -> Option<f64> {
        crate::cap::cap_ratio(family, |f| self.metrics_for(f), |f| self.own_face(f))
    }
}

/// Each family of `families` read from the bundle's files.
fn read_faces(
    bundle: &FontBundle,
    store: &dyn FontStore,
    families: &[FileFamily],
) -> BTreeMap<String, Arc<OfficeFace>> {
    let mut out = BTreeMap::new();
    for (family, files) in families {
        let read: Option<Vec<(Slot, Arc<[u8]>)>> = files
            .iter()
            .map(|(slot, name)| Some((*slot, store.read(&store.join(bundle.folder(), name)).ok()?)))
            .collect();
        let Some(read) = read else {
            continue;
        };
        let slots: Vec<(Slot, &[u8])> = read.iter().map(|(slot, data)| (*slot, &data[..])).collect();
        if let Ok(face) = metrics_from_files(family, &slots) {
            out.insert(family_key(family), Arc::new(face));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::office::KerningSource;
    use ooxml_base::Style;

    fn bundled(name: &str) -> Arc<OfficeFace> {
        let tables = crate::testing::repo_office_tables();
        Arc::clone(&tables.bundle_faces()[&family_key(name)])
    }

    /// Lato and Open Sans are laid out from the bundle's files, all four cuts: every character
    /// each cut maps, the `hhea` line metrics, and no compiled-in table of them.
    #[test]
    fn lato_and_open_sans_are_read_from_the_bundle_files() {
        let tables = crate::testing::repo_office_tables();
        let keys: Vec<&str> = tables.bundle_faces().keys().map(String::as_str).collect();
        assert_eq!(keys, ["lato", "open sans"]);
        for (family, metrics) in [("Lato", (2000, 1974, -426)), ("Open Sans", (2048, 2189, -600))] {
            let face = bundled(family);
            assert_eq!((face.units_per_em, face.ascender, face.descender), metrics, "{family}");
            assert_eq!((face.line_gap, face.variable), (Some(0), false), "{family}");
            for style in [Style::REGULAR, Style::BOLD, Style::ITALIC, Style::BOLD_ITALIC] {
                assert!(face.has_cut(style), "{family} {style:?}");
                // a character outside the old tables' sample, at its own advance
                assert!(face.advance('\u{1e9e}', style).is_some(), "{family} {style:?}");
            }
            // the italic is its own cut, narrower than the upright
            assert!(
                face.advance('m', Style::ITALIC) < face.advance('m', Style::REGULAR),
                "{family}"
            );
            assert!(face.legacy_pairs().is_none(), "{family}: no legacy kern table");
            assert!(!face.kerns_from(KerningSource::POWERPOINT) && !face.kerns_from(KerningSource::WORD));
            assert!(office::office_face(family).is_none(), "{family}: no compiled-in table");
            assert!(std::ptr::eq(tables.metrics_for(family).unwrap(), face.as_ref()));
        }
    }

    /// The face packs' writer leaves out the same families (`tools/extract_font_metrics.py`).
    #[test]
    fn the_extractor_packs_no_table_of_a_family_read_from_file() {
        let names: Vec<String> = FROM_FILE.iter().map(|(family, _)| format!("\"{family}\"")).collect();
        let line = format!("FROM_FILE = ({})", names.join(", "));
        assert!(
            include_str!("../tools/extract_font_metrics.py").contains(&line),
            "{line}"
        );
    }

    /// A family is found by its key however it is spelled, ASCII or not.
    #[test]
    fn a_bundle_family_is_found_by_any_spelling() {
        let tables = crate::testing::repo_office_tables();
        let lato = bundled("Lato");
        for spelling in ["Lato", " LATO ", "lato\t", "Ｌａｔｏ", "\u{3000}Lato"] {
            assert!(
                std::ptr::eq(tables.bundle_face(spelling).unwrap(), lato.as_ref()),
                "{spelling:?}"
            );
        }
        assert!(tables.bundle_face("Lato Light").is_none() && tables.bundle_face("").is_none());
    }

    /// Lato's `GPOS` `kern` feature is kept per glyph, each cut its own (Open Sans 3.003 has
    /// no `kern` feature).
    #[test]
    fn lato_kerns_from_its_gpos_pairs_per_cut() {
        let lato = bundled("Lato");
        assert!(lato.kerns_from(KerningSource::FEATURE));
        let upright = lato.kern('A', 'V', Style::REGULAR);
        assert!(upright < 0);
        assert!(lato.kern('T', 'o', Style::ITALIC) < 0);
        assert_eq!(lato.kern('a', 'b', Style::REGULAR), 0);
        assert!(!bundled("Open Sans").kerns());
    }
}
