//! Owns: the measure tables a set of font folders gives ([`FolderTables`]): the folders
//! scanned once ([`FontScan`], which Word's catalogue and drawing index share), their faces
//! indexed as PowerPoint finds them (ooxml-common's `office.index` and `office.find`: a
//! face's name ID 1 in every language, else its English name ID 16, the first copy of each
//! style winning), and each family's table built from its faces the first time it is asked
//! for ([`crate::measured::metrics_from_faces_at`], ooxml-common's `office.metrics_of`) and
//! kept. And which families an application's own folders measure ([`FolderTables::layout_tables`]:
//! pptx2svg 0.3.10's `user_layout_metrics`), and the folders under a folder, as a rasteriser
//! walks them ([`with_subfolders`]).
//!
//! Must not: choose between the folders' tables and a document's or the Office tables (the
//! lookup order is [`crate::lookup`]'s), or read a font file beyond the faces of a family
//! asked for.

use crate::catalogue::{Folder, FontScan, Location};
use crate::measured::metrics_from_faces_at;
use crate::office::OfficeFace;
use crate::scan::FoundBy;
use crate::store::FontStore;
use crate::substitutes::{family_key, substitution_for};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// The families the `ooxml-fonts` distribution supplies (ooxml-common's
/// `BUNDLED_FAMILIES`): measured from a folder's copy even where the Office tables measure
/// the family as itself, the folder's release being the one drawn.
pub const BUNDLED_FAMILIES: [&str; 9] = [
    "Arimo",
    "Caladea",
    "Carlito",
    "Cousine",
    "Lato",
    "Noto Sans JP",
    "Open Sans",
    "Raleway",
    "Tinos",
];

/// One indexed face: its file and what PowerPoint finds it by.
#[derive(Debug)]
struct Located {
    path: String,
    found: FoundBy,
}

/// The measure tables of some font folders, by family, each built when first asked for.
pub struct FolderTables {
    store: Arc<dyn FontStore>,
    folders: Vec<Folder>,
    scan: Arc<FontScan>,
    /// Family key -> the faces found by it, in the folders' order.
    index: OnceLock<HashMap<String, Vec<Located>>>,
    /// Family key -> its table (`None`: no face, or none readable), as built.
    built: Mutex<HashMap<String, Option<Arc<OfficeFace>>>>,
}

impl std::fmt::Debug for FolderTables {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderTables")
            .field("folders", &self.folders)
            .finish_non_exhaustive()
    }
}

impl FolderTables {
    /// The faces of `folders`, in order, read through `store`: each folder's files listed and
    /// scanned once (a few kilobytes of each), no table built yet.
    pub fn new(store: Arc<dyn FontStore>, folders: &[Folder]) -> FolderTables {
        let scan = Arc::new(FontScan::read(store.as_ref(), folders));
        FolderTables {
            store,
            folders: folders.to_vec(),
            scan,
            index: OnceLock::new(),
            built: Mutex::new(HashMap::new()),
        }
    }

    /// An application's own folders (`roots`: `font_dirs`, `OOXML_FONT_DIRS`), each with the
    /// folders under it ([`with_subfolders`]).
    pub fn application(store: Arc<dyn FontStore>, roots: &[String]) -> FolderTables {
        let folders: Vec<Folder> = with_subfolders(store.as_ref(), roots)
            .into_iter()
            .map(|path| Folder {
                location: Location::Folder,
                path,
            })
            .collect();
        FolderTables::new(store, &folders)
    }

    /// The scan of the folders, for a catalogue of them in any order.
    pub fn scan(&self) -> &Arc<FontScan> {
        &self.scan
    }

    /// The folders, in order.
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    fn index(&self) -> &HashMap<String, Vec<Located>> {
        self.index.get_or_init(|| {
            let mut out: HashMap<String, Vec<Located>> = HashMap::new();
            for folder in &self.folders {
                for (path, face) in self.scan.faces_in(&folder.path) {
                    let Some(found) = &face.found_by else {
                        continue;
                    };
                    for key in found.families.union(&found.typographic) {
                        out.entry(key.clone()).or_default().push(Located {
                            path: path.to_owned(),
                            found: found.clone(),
                        });
                    }
                }
            }
            out
        })
    }

    /// The faces of `family` PowerPoint would use from these folders, one per style
    /// (ooxml-common's `office.find`): those whose name ID 1 is the family, else those
    /// found by their English name ID 16, nearest the style's weight first (400, or 700 for
    /// bold); the first of each style winning. Empty for a theme's pointer (`+mn-lt`) or a
    /// family no face answers to.
    fn find(&self, family: &str) -> Vec<&Located> {
        if family.is_empty() || family.starts_with('+') {
            return Vec::new();
        }
        let key = family_key(family);
        let Some(found) = self.index().get(&key) else {
            return Vec::new();
        };
        let own: Vec<&Located> = found.iter().filter(|f| f.found.families.contains(&key)).collect();
        let faces = if own.is_empty() {
            let mut by_weight: Vec<&Located> = found.iter().collect();
            by_weight.sort_by_key(|f| (i32::from(f.found.weight) - if f.found.bold { 700 } else { 400 }).abs());
            by_weight
        } else {
            own
        };
        let mut seen = HashSet::new();
        faces
            .into_iter()
            .filter(|f| seen.insert((f.found.bold, f.found.italic)))
            .collect()
    }

    /// `family`'s measure table from these folders' faces (ooxml-common's `office.metrics`),
    /// built the first time any spelling of it is asked for and kept; `None` where no face
    /// answers to it or its faces cannot be read.
    pub fn table(&self, family: &str) -> Option<Arc<OfficeFace>> {
        let key = family_key(family);
        let built = || self.built.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = built().get(&key) {
            return found.clone();
        }
        let faces = self.find(family);
        let table = (!faces.is_empty()).then(|| self.build(family, &faces)).flatten();
        built().entry(key).or_insert(table).clone()
    }

    fn build(&self, family: &str, faces: &[&Located]) -> Option<Arc<OfficeFace>> {
        let mut files: HashMap<&str, Arc<[u8]>> = HashMap::new();
        for face in faces {
            if !files.contains_key(face.path.as_str()) {
                files.insert(&face.path, self.store.read(&face.path).ok()?);
            }
        }
        let slots: Vec<((bool, bool), &[u8], usize)> = faces
            .iter()
            .map(|f| {
                let data = files.get(f.path.as_str()).map_or(&[][..], |d| &d[..]);
                (
                    (f.found.bold, f.found.italic),
                    data,
                    usize::try_from(f.found.offset).unwrap_or(usize::MAX),
                )
            })
            .collect();
        metrics_from_faces_at(family, &slots).ok().map(Arc::new)
    }

    /// The tables these folders give `families`, by family key, as an application's own
    /// folders are measured from (pptx2svg 0.3.10's `user_layout_metrics`): every family a
    /// face answers to here, except one the Office tables measure as itself
    /// ([`has_own_table`]); and a [`BUNDLED_FAMILIES`] family whatever the Office tables
    /// hold, where none of its faces here is a variable one (a variable face's advances are
    /// its default instance's, which no run draws).
    pub fn layout_tables<'f>(&self, families: impl IntoIterator<Item = &'f str>) -> BTreeMap<String, Arc<OfficeFace>> {
        let families: Vec<&str> = families.into_iter().filter(|f| !f.is_empty()).collect();
        let mut out = BTreeMap::new();
        for family in &families {
            if has_own_table(family) {
                continue;
            }
            if let Some(table) = self.table(family) {
                out.insert(family_key(family), table);
            }
        }
        let bundled: HashSet<String> = BUNDLED_FAMILIES.iter().map(|f| family_key(f)).collect();
        for family in &families {
            let key = family_key(family);
            if !bundled.contains(&key) || out.contains_key(&key) {
                continue;
            }
            let faces = self.find(family);
            if faces.is_empty() || faces.iter().any(|f| f.found.variable) {
                continue;
            }
            if let Some(table) = self.table(family) {
                out.insert(key, table);
            }
        }
        out
    }
}

/// Whether the Office tables measure `family` with its own advances (ooxml-common's
/// `office.has_own_table`): a table of the very face, or a clone measured to the same
/// widths. A family reached only by peeling a weight word, or measured from another face, is
/// better measured from an installed copy.
#[must_use]
pub fn has_own_table(family: &str) -> bool {
    let Some(row) = substitution_for(family) else {
        return false;
    };
    let key = family_key(family);
    family_key(&row.office) == key && (row.same_metrics || family_key(&row.metrics) == key)
}

/// Every folder of `roots` that is one, each followed by the folders under it, sorted
/// (what a rasteriser handed a folder reads); a link to a folder listed, not descended; each
/// folder once. Walked afresh each call: [`crate::machine::FolderWalks`] keeps the walks.
pub fn with_subfolders(store: &dyn FontStore, roots: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for root in roots {
        for path in walk(store, root).unwrap_or_default() {
            if seen.insert(path.clone()) {
                out.push(path);
            }
        }
    }
    out
}

/// `root` and every folder under it, sorted after the root by path component; a link to a
/// folder listed, not descended. `None` where `root` is not a folder.
pub(crate) fn walk(store: &dyn FontStore, root: &str) -> Option<Vec<String>> {
    store.entries(root)?;
    let mut found: Vec<String> = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(folder) = pending.pop() {
        for (path, descend) in store.subfolders(&folder) {
            if descend {
                pending.push(path.clone());
            }
            found.push(path);
        }
    }
    sort_paths(&mut found);
    Some(std::iter::once(root.to_owned()).chain(found).collect())
}

/// `paths` sorted by path component, as Python sorts paths.
pub(crate) fn sort_paths(paths: &mut [String]) {
    paths.sort_by(|a, b| a.split('/').cmp(b.split('/')));
}
