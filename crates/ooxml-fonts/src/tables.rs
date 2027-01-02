//! Owns: the Office tables a measure reads ([`OfficeTables`]): the one way to them, made from
//! the font bundle a build is pinned to ([`FontBundle`]) and handed to every measure that reads
//! them -- a deck's, a diagram's, a chart's, a metafile's, a drawing's in Word, a sheet's
//! column widths -- rather than reached through a global. A family is answered from the faces
//! the bundle lays out from its own files ([`OfficeTables::bundle_faces`]), else from the
//! measured tables compiled in ([`crate::office`]).
//!
//! An application's font folders come with it ([`OfficeTables::with_application`]): a face they
//! have is answered from their file before the bundle's and before a measured table, whoever asks
//! -- so a text, a chart and a drawing of one session are measured with the same file. Two
//! sessions with other folders have other tables, and are told apart by them ([`PartialEq`]).
//!
//! Must not: choose between the bundle's faces and an application's ([`crate::application`]
//! does), or a document's (the lookup order is [`crate::resolver`]'s), or read a file other than
//! theirs, through their stores.

use crate::bundle::{BundleError, FontBundle};
use crate::catalogue::{Folder, Location};
use crate::folders::{style_slot, FileCuts, FolderTables};
use crate::measured::metrics_from_files;
use crate::office::{self, OfficeFace};
use crate::on_slides::set_on_slides;
use crate::store::FontStore;
use crate::substitutes::{family_key, peeled};
use ooxml_base::Style;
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

/// The Office tables a measure reads: an application's faces, the bundle's own, then the
/// measured tables.
pub struct OfficeTables {
    package: Arc<Package>,
    application: Option<Arc<FolderTables>>,
    /// Whether they measure slides ([`OfficeTables::for_slides`]).
    slides: bool,
}

/// The font bundle's side, shared by the tables of every application's folders.
struct Package {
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
            .field("bundle", &self.package.bundle)
            .field("application", &self.application)
            .field("slides", &self.slides)
            .finish_non_exhaustive()
    }
}

/// Two are the same tables where their bundles are and they hold the same reading of an
/// application's folders, or none: a text measured with one version of a face is never taken for
/// a text measured with another.
impl PartialEq for OfficeTables {
    fn eq(&self, other: &OfficeTables) -> bool {
        let same = match (&self.application, &other.application) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same && self.slides == other.slides && self.package.bundle == other.package.bundle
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
            package: Arc::new(Package {
                bundle,
                store,
                from_file: OnceLock::new(),
                files: OnceLock::new(),
            }),
            application: None,
            slides: false,
        }
    }

    /// These tables as a slide's text is measured with them, its charts and metafiles too: a face of
    /// the font package's own file by the numbers of Windows' version of it ([`OfficeFace::on_slides`]).
    /// A Word page's and a sheet's are as the files say.
    #[must_use]
    pub fn for_slides(self: &Arc<Self>) -> Arc<OfficeTables> {
        if self.slides {
            return Arc::clone(self);
        }
        Arc::new(OfficeTables {
            package: Arc::clone(&self.package),
            application: self.application.clone(),
            slides: true,
        })
    }

    /// `face` as these tables measure it.
    fn set<'f>(&self, face: &'f OfficeFace) -> &'f OfficeFace {
        if self.slides {
            face.on_slides()
        } else {
            face
        }
    }

    /// These tables with an application's font folders (`own`, [`FolderTables::application`])
    /// before the bundle ([`FolderTables::before`]).
    #[must_use]
    pub fn application(&self, own: FolderTables) -> Arc<FolderTables> {
        Arc::new(own.before(self.files()))
    }

    /// These tables, the application's faces (`folders`: [`OfficeTables::application`]) first.
    #[must_use]
    pub fn with_application(&self, folders: Arc<FolderTables>) -> OfficeTables {
        OfficeTables {
            package: Arc::clone(&self.package),
            application: Some(folders),
            slides: self.slides,
        }
    }

    /// The application's folders, merged with the bundle (`None`: it named none).
    #[must_use]
    pub fn folders(&self) -> Option<&Arc<FolderTables>> {
        self.application.as_ref()
    }

    /// The faces of `family` as the application supplies them, with the bundle's for the cuts it
    /// does not; `None` where no face of that name is the application's.
    pub(crate) fn supplied(&self, family: &str) -> Option<&Arc<FileCuts>> {
        self.application.as_ref()?.kept(family)
    }

    fn supplied_table(&self, family: &str) -> Option<&OfficeFace> {
        self.supplied(family).map(|cuts| self.set(&cuts.table))
    }

    /// The weights of the upright faces a rasteriser finds under `family`.
    pub(crate) fn weights(&self, family: &str) -> Vec<(u16, u16)> {
        let faces = self.application.as_deref().unwrap_or_else(|| self.files());
        faces.weights(family)
    }

    /// The bundle's files by the names they answer to.
    pub(crate) fn files(&self) -> &FolderTables {
        self.package.files.get_or_init(|| {
            let folder = Folder {
                location: Location::Folder,
                path: self.package.bundle.folder().to_owned(),
            };
            FolderTables::new(Arc::clone(&self.package.store), &[folder]).of_package()
        })
    }

    /// The bundle.
    #[must_use]
    pub fn bundle(&self) -> &FontBundle {
        &self.package.bundle
    }

    /// The store the bundle's files are read through.
    #[must_use]
    pub fn store(&self) -> &Arc<dyn FontStore> {
        &self.package.store
    }

    /// The faces the bundle lays out from its own files, by family key; a family whose files cannot be read is left
    /// out (its files were checked when the bundle was opened).
    pub fn bundle_faces(&self) -> &BTreeMap<String, Arc<OfficeFace>> {
        let Package {
            bundle,
            store,
            from_file,
            ..
        } = self.package.as_ref();
        from_file.get_or_init(|| read_faces(bundle, store.as_ref(), &FROM_FILE))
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
                .map(|(_, face)| self.set(face));
        }
        faces.get(&family_key(family)).map(|face| self.set(face))
    }

    /// The table `family` is measured with: the application's face of that family, else the
    /// bundle's, else its substitution row's measured table; `None` when nothing is known of it.
    pub fn metrics_for(&self, family: &str) -> Option<&OfficeFace> {
        self.supplied_table(family).or_else(|| self.known_metrics(family))
    }

    /// [`OfficeTables::metrics_for`] without the application's faces.
    fn known_metrics(&self, family: &str) -> Option<&OfficeFace> {
        self.bundle_face(family).or_else(|| office::office_metrics_for(family))
    }

    /// The table of the very face `family` names (weight qualifiers peeled, or its English
    /// name), including the faces no substitution row points at ([`office::office_own_face`]).
    /// An application's face of the family without the weight comes before a table of it, as it
    /// is what draws the text, and after a table of the very cut named.
    pub fn own_face(&self, family: &str) -> Option<&OfficeFace> {
        self.supplied_table(family)
            .or_else(|| self.bundle_face(family))
            .or_else(|| {
                self.application.as_ref()?;
                office::office_cut(family).or_else(|| peeled(family, |key| self.supplied_table(key)))
            })
            .or_else(|| office::office_own_face(family))
    }

    /// [`OfficeTables::own_face`] without the application's faces.
    fn known_face(&self, family: &str) -> Option<&OfficeFace> {
        self.bundle_face(family).or_else(|| office::office_own_face(family))
    }

    /// The table of the cut `family` names by its own name alone ([`office::office_cut`]).
    pub fn cut(&self, family: &str) -> Option<&OfficeFace> {
        self.supplied_table(family).or_else(|| self.known_cut(family))
    }

    fn known_cut(&self, family: &str) -> Option<&OfficeFace> {
        self.bundle_face(family).or_else(|| office::office_cut(family))
    }

    /// The table of the very face `family` names, for a caller that must know that face's own
    /// widths or say it cannot ([`office::own_metrics`]: a sheet's fitted column widths). An
    /// application's folders are not asked: a workbook takes none.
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
            self.known_face(f)
                .or_else(|| self.known_cut(f))
                .or_else(|| self.known_metrics(f))
        })
    }

    /// The cap-height ratio of the face `family` is drawn with ([`crate::cap`]), as measured of the
    /// bundle's and Office's faces, whoever supplies the face.
    #[must_use]
    pub fn cap_ratio(&self, family: &str) -> Option<f64> {
        crate::cap::cap_ratio(family, |f| self.known_metrics(f), |f| self.known_face(f))
    }

    /// How far the face `family` is drawn with in `style` reaches above and below its baseline, in
    /// ems, as Windows reads it: as the application's file of that cut says, else by its row
    /// ([`crate::reach`]).
    #[must_use]
    pub fn reach(&self, family: &str, style: Style) -> Option<(f64, f64)> {
        let own = |cuts: &&Arc<FileCuts>| cuts.own.get(style_slot(style.bold, style.italic)) == Some(&true);
        if let Some(own) = self.supplied(family).filter(own) {
            return Some(own.table.reaches(style));
        }
        crate::reach::reach(family, style, |f| self.known_metrics(f), |f| self.known_face(f))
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
        if let Ok(mut face) = metrics_from_files(family, &slots) {
            let names: Vec<(Slot, Option<&str>)> = files.iter().map(|(slot, name)| (*slot, Some(*name))).collect();
            set_on_slides(&mut face, &names);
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
