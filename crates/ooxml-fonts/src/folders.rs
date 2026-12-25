//! Owns: the faces a set of font folders gives by name ([`FolderTables`]): the folders
//! scanned once ([`FontScan`], which Word's catalogue and drawing index share), their faces
//! indexed as PowerPoint finds them -- a face's name ID 1 in every language, else its English
//! name ID 16, the first copy of each style winning (ooxml-common's `office.index` and
//! `office.find`), else a name that is one cut's alone (its full or PostScript name, its
//! family's name with its subfamily's, a variable face's named instance) -- and each name's
//! cuts ([`FileCuts`]: the table its text is measured with and how a drawing asks for the same
//! faces) built the first time it is asked for and kept. And the folders under a folder, as a
//! rasteriser walks them ([`with_subfolders`]).
//!
//! Must not: choose between the folders' faces and a document's or the Office tables (that is
//! [`crate::resolver`]'s), or read a font file beyond the faces of a name asked for.

use crate::bold::thickened;
use crate::catalogue::{Folder, FontScan, Location};
use crate::drawing::{css_match, css_stretch, reaching_weight, CssFace};
use crate::measured::{metrics_from_sources, Source};
use crate::office::OfficeFace;
use crate::scan::{FaceSummary, FoundBy};
use crate::store::FontStore;
use crate::substitutes::{family_key, substitution_for};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// What of a face's names a name is, first to last as they are searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// Its family (name ID 1).
    Family,
    /// Its typographic family (name ID 16).
    Typographic,
    /// This cut's own (a full name, a named instance).
    Cut,
}

/// One indexed face: its file, what of its names it is indexed by, and the weight that name
/// gives a variable face (`None`: the style's, 400 or 700).
#[derive(Debug, Clone)]
struct Located {
    path: Arc<str>,
    found: Arc<FoundBy>,
    filed: Arc<FaceSummary>,
    by: By,
    at: Option<u16>,
}

/// How a drawing asks for one cut of a family: its CSS weight and stretch, whether the face
/// is an italic one, whether an italic run has to be slanted (the family has none), and whether
/// a bold one is thickened (it has no bold either).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CutName {
    /// The weight, a multiple of 100.
    pub weight: u16,
    /// The stretch keyword.
    pub stretch: &'static str,
    /// Whether the face is italic.
    pub italic: bool,
    /// Whether an italic run in it is an upright face slanted.
    pub slanted: bool,
    /// Whether a bold run in it is a face that is not bold with a line round its letters
    /// ([`crate::bold_line_pt`]).
    pub thickened: bool,
}

/// The faces a name gives: what its text is measured with, and what draws it.
#[derive(Debug)]
pub struct FileCuts {
    /// The measure table.
    pub table: Arc<OfficeFace>,
    /// The family a rasteriser files the faces under.
    pub family: String,
    /// Each style's cut, by [`style_slot`].
    pub cuts: [CutName; 4],
}

/// A `(bold, italic)` style's place in a family's cuts.
pub(crate) fn style_slot(bold: bool, italic: bool) -> usize {
    usize::from(bold) * 2 + usize::from(italic)
}

/// A style's face, and the weight a variable one is read and drawn at.
type Chosen<'a> = ((bool, bool), &'a Located, Option<u16>);

/// The faces of some font folders by name, each name's read when first asked for.
pub struct FolderTables {
    store: Arc<dyn FontStore>,
    folders: Vec<Folder>,
    scan: Arc<FontScan>,
    /// Family key -> the faces found by it, in the folders' order.
    index: OnceLock<HashMap<String, Vec<Located>>>,
    /// Family key -> its cuts (`None`: no face, or none readable), as built.
    built: Mutex<HashMap<String, Option<Arc<FileCuts>>>>,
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
    /// scanned once (a few kilobytes of each), no face read yet.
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
                    let (Some(found), Some(filed)) = (&face.found_by, &face.summary) else {
                        continue;
                    };
                    let (path, found, filed) = (Arc::from(path), Arc::new(found.clone()), Arc::new(filed.clone()));
                    let mut add = |key: &str, by: By, at: Option<u16>| {
                        out.entry(key.to_owned()).or_default().push(Located {
                            path: Arc::clone(&path),
                            found: Arc::clone(&found),
                            filed: Arc::clone(&filed),
                            by,
                            at,
                        });
                    };
                    // name ID 1 of a variable face with a name ID 16 is its default instance's
                    let default = found.axis.filter(|_| !found.typographic.is_empty()).map(|a| a.1);
                    for key in &found.families {
                        add(key, By::Family, default);
                    }
                    for key in &found.typographic {
                        add(key, By::Typographic, None);
                    }
                    for key in &found.full {
                        add(key, By::Cut, found.axis.map(|a| a.1));
                    }
                    for (key, weight) in &found.instances {
                        add(key, By::Cut, Some(*weight));
                    }
                }
            }
            out
        })
    }

    fn by<'a>(&'a self, key: &str, by: By) -> impl Iterator<Item = &'a Located> {
        let found = self.index().get(key).map_or(&[][..], |f| &f[..]);
        found.iter().filter(move |f| f.by == by)
    }

    /// The faces of `family` PowerPoint would use from these folders, one per style: those
    /// whose name ID 1 is the family, else those found by their English name ID 16, nearest
    /// the style's weight first (400, or 700 for bold), the first of each style winning; else
    /// the one cut the name is, with its italic. A variable face gives its bold at 700 where
    /// no face of the family is bold. Empty for a theme's pointer (`+mn-lt`) or a name no face
    /// answers to.
    fn find(&self, family: &str) -> Vec<Chosen<'_>> {
        if family.is_empty() || family.starts_with('+') {
            return Vec::new();
        }
        let key = family_key(family);
        let mut faces: Vec<&Located> = self.by(&key, By::Family).collect();
        if faces.is_empty() {
            faces = self.by(&key, By::Typographic).collect();
            faces.sort_by_key(|f| (i32::from(f.found.weight) - if f.found.bold { 700 } else { 400 }).abs());
        }
        if faces.is_empty() {
            let italic = self.by(&format!("{key} italic"), By::Cut).next();
            let own = self.by(&key, By::Cut).next().map(|f| ((false, false), f, f.at));
            return own
                .into_iter()
                .chain(italic.map(|f| ((false, true), f, f.at)))
                .collect();
        }
        let mut seen = HashSet::new();
        let mut out: Vec<Chosen<'_>> = Vec::new();
        for f in faces {
            let slot = (f.found.bold, f.found.italic);
            if seen.insert(slot) {
                let regular = f.found.axis.map(|(least, _, most)| 400.clamp(least, most));
                out.push((slot, f, f.at.or(regular)));
            }
        }
        let bold: Vec<Chosen<'_>> = out
            .iter()
            .filter(|((bold, italic), f, _)| !bold && f.at.is_none() && !seen.contains(&(true, *italic)))
            .filter_map(|((_, italic), f, at)| {
                let weight = f.found.axis.map(|(least, _, most)| 700.clamp(least, most))?;
                (Some(weight) > *at).then_some(((true, *italic), *f, Some(weight)))
            })
            .collect();
        out.extend(bold);
        out
    }

    /// What `family` gives from these folders' faces, read the first time any spelling of it
    /// is asked for and kept; `None` where no face answers to it or its faces cannot be read.
    pub fn cuts(&self, family: &str) -> Option<Arc<FileCuts>> {
        let key = family_key(family);
        let built = || self.built.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = built().get(&key) {
            return found.clone();
        }
        let faces = self.find(family);
        let cuts = (!faces.is_empty()).then(|| self.build(family, &faces)).flatten();
        built().entry(key).or_insert(cuts).clone()
    }

    /// [`FolderTables::cuts`] of a name that is a weight's own, other than the regular's and the
    /// bold's: a variable face's, or a static cut's (one that also names, as name ID 16, the
    /// family it is a weight of).
    pub(crate) fn weight(&self, name: &str) -> Option<Arc<FileCuts>> {
        let found = self.find(name);
        let (_, face, at) = found.iter().find(|(slot, ..)| *slot == (false, false))?;
        let own = match face.found.axis {
            Some(_) => face.at.is_some() && !matches!(at, Some(400 | 700)),
            None => face.by != By::Typographic && !face.found.typographic.is_empty(),
        };
        own.then(|| self.cuts(name)).flatten()
    }

    /// [`FolderTables::cuts`] of the family of a variable face whose file is, unvaried, another
    /// weight than its regular (Raleway's and Noto Sans JP's are Thin).
    pub(crate) fn unlike_default(&self, family: &str) -> Option<Arc<FileCuts>> {
        let mut own = self.by(&family_key(family), By::Typographic);
        let other = own.any(|f| f.found.axis.is_some_and(|(_, default, _)| default != 400));
        other.then(|| self.cuts(family)).flatten()
    }

    fn build(&self, family: &str, faces: &[Chosen<'_>]) -> Option<Arc<FileCuts>> {
        let mut files: BTreeMap<&str, Arc<[u8]>> = BTreeMap::new();
        for (_, face, _) in faces {
            if !files.contains_key(&*face.path) {
                files.insert(&face.path, self.store.read(&face.path).ok()?);
            }
        }
        let sources: Vec<Source<'_>> = faces
            .iter()
            .map(|(slot, f, weight)| Source {
                slot: *slot,
                data: files.get(&*f.path).map_or(&[][..], |d| &d[..]),
                at: f.filed.offset,
                weight: *weight,
            })
            .collect();
        let table = Arc::new(metrics_from_sources(family, &sources).ok()?);
        let of = |bold: bool, italic: bool| {
            let order = [(bold, italic), (false, italic), (bold, false), (false, false)];
            let exact = order.iter().find_map(|s| faces.iter().find(|(slot, ..)| slot == s));
            exact.or(faces.first())
        };
        let name = |bold: bool, italic: bool| {
            let ((own_bold, _), face, at) = of(bold, italic)?;
            let class = at.unwrap_or(face.filed.css.0);
            Some(CutName {
                weight: at.map_or_else(|| self.asked_for(face), |w| reaching_weight(w, |_| true)),
                stretch: css_stretch(face.filed.css.1),
                italic: face.found.italic,
                slanted: italic && !face.found.italic,
                thickened: bold && !own_bold && !face.found.bold && thickened(family, Some(class)),
            })
        };
        let cuts = [
            name(false, false)?,
            name(false, true)?,
            name(true, false)?,
            name(true, true)?,
        ];
        let family = of(false, false)?.1.filed.families.first()?.clone();
        Some(Arc::new(FileCuts { table, family, cuts }))
    }

    /// The faces a rasteriser files under `family`, in the folders' order.
    fn filed<'a>(&'a self, family: &'a str) -> impl Iterator<Item = (&'a str, &'a FoundBy, &'a FaceSummary)> {
        let faces = self.folders.iter().flat_map(|f| self.scan.faces_in(&f.path));
        faces.filter_map(move |(path, face)| {
            let (found, filed) = (face.found_by.as_ref()?, face.summary.as_ref()?);
            let under = filed.families.iter().any(|f| f.eq_ignore_ascii_case(family));
            under.then_some((path, found, filed))
        })
    }

    /// The weight that finds a static `face` among those filed under its family.
    fn asked_for(&self, face: &Located) -> u16 {
        let family = face.filed.families.first().map_or("", String::as_str);
        let pool: Vec<CssFace> = self
            .filed(family)
            .map(|(path, _, filed)| CssFace {
                source: path.to_owned(),
                offset: filed.offset,
                css: filed.css,
            })
            .collect();
        let (class, width, style) = face.filed.css;
        reaching_weight(class, |w| {
            let found = css_match(&pool, width, style, w);
            found
                .first()
                .is_some_and(|f| *f.source == *face.path && f.offset == face.filed.offset)
        })
    }

    /// The weights of the upright faces a rasteriser files under `family`, each a range (a
    /// variable face's axis).
    pub(crate) fn weights(&self, family: &str) -> Vec<(u16, u16)> {
        self.filed(family)
            .filter(|(_, found, _)| !found.italic)
            .map(|(_, found, _)| found.axis.map_or((found.weight, found.weight), |a| (a.0, a.2)))
            .collect()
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{Folder, FolderTables, Location};
    use crate::testing::{font_folder, MadeCut, RepoDisk};
    use std::sync::Arc;

    /// Of a static family, the names that are a weight's own give that weight, its italic with
    /// it; the family's name, and one of a file that names no other family, give none.
    #[test]
    fn a_static_cut_is_a_weight_where_it_names_the_family_it_is_of() {
        let made = |from, sub, weight| MadeCut {
            from,
            names: ("Harbour Serif", sub),
            weight,
            advances: 1000,
        };
        let tinos = |cut: &str| std::fs::read(format!("{}/Tinos-{cut}.ttf", crate::testing::REPO_BUNDLE)).unwrap();
        let folder = font_folder(
            "static-weights",
            &[
                ("light.ttf", made("Tinos-Regular.ttf", "Light", 300).file()),
                ("light-italic.ttf", made("Tinos-Italic.ttf", "Light Italic", 300).file()),
                ("regular.ttf", tinos("Regular")),
                ("bold.ttf", tinos("Bold")),
            ],
        );
        let path = folder.clone();
        let location = Location::Folder;
        let tables = FolderTables::new(Arc::new(RepoDisk), &[Folder { location, path }]);
        for name in ["Harbour Serif Light", "harbour serif LIGHT", "HarbourSerif-Light"] {
            let found = tables.weight(name).unwrap();
            assert_eq!(found.cuts.map(|c| c.weight), [300; 4], "{name}");
        }
        let light = tables.weight("Harbour Serif Light").unwrap();
        assert_eq!(light.family, "Harbour Serif");
        assert_eq!(
            light.cuts.map(|c| (c.italic, c.slanted)),
            [(false, false), (true, false)].repeat(2)[..]
        );
        for name in [
            "Harbour Serif",
            "Harbour Serif Medium",
            "Tinos",
            "Tinos Bold",
            "Tinos Regular",
        ] {
            assert!(tables.weight(name).is_none(), "{name}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
