//! Owns: the Office tables a measure reads ([`OfficeTables`]): the one way to them, made from
//! the font bundle a build is pinned to ([`FontBundle`]) and handed to every measure that reads
//! them -- a deck's, a diagram's, a chart's, a metafile's, a drawing's in Word, a sheet's
//! column widths -- rather than reached through a global. A family is answered from the faces
//! the bundle lays out from its own files ([`OfficeTables::bundle_faces`]), else from the
//! measured tables compiled in ([`crate::office`]).
//!
//! Must not: choose between the bundle's faces and a document's or a folder's (the lookup order
//! is [`crate::lookup`]'s), or read a file other than the bundle's, through its store.

use crate::bundle::{BundleError, FontBundle};
use crate::measured::metrics_from_faces;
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
/// same family. None yet: the bundle's faces are measured from the tables compiled in, which
/// were read from the same files.
const FROM_FILE: [FileFamily; 0] = [];

/// The Office tables a measure reads: the bundle's own faces, then the measured tables.
pub struct OfficeTables {
    bundle: FontBundle,
    store: Arc<dyn FontStore>,
    /// The faces read from the bundle's files, by family key, built when first asked for.
    from_file: OnceLock<BTreeMap<String, Arc<OfficeFace>>>,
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
        }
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

    /// The faces the bundle lays out from its own files, by family key (a lookup's bundle
    /// source, [`crate::SourceTables::bundle`]); a family whose files cannot be read is left
    /// out (its files were checked when the bundle was opened).
    pub fn bundle_faces(&self) -> &BTreeMap<String, Arc<OfficeFace>> {
        self.from_file
            .get_or_init(|| read_faces(&self.bundle, self.store.as_ref(), &FROM_FILE))
    }

    fn bundle_face(&self, family: &str) -> Option<&OfficeFace> {
        self.bundle_faces().get(&family_key(family)).map(AsRef::as_ref)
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
        if let Ok(face) = metrics_from_faces(family, &slots) {
            out.insert(family_key(family), Arc::new(face));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_family_is_read_from_the_bundle_yet() {
        assert!(super::FROM_FILE.is_empty());
    }
}
