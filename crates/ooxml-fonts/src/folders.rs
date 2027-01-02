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
//! An application's folders are merged with the font package's ([`FolderTables::before`]):
//! which of the two has each face is [`crate::application`]'s to say, and everything here --
//! the tables, the cuts, the files drawn -- follows it.
//!
//! Must not: choose between the folders' faces and a document's or the Office tables (that is
//! [`crate::resolver`]'s), or read a font file beyond the faces of a name asked for.

use crate::application::{drawn, merged, said, DrawnFile, Entry};
use crate::bold::thickened;
use crate::catalogue::{Folder, FontScan, Location};
use crate::drawing::{css_match, css_stretch, reaching_weight, CssFace};
use crate::measured::{metrics_from_sources, metrics_supplied, read_from, Source};
use crate::office::OfficeFace;
use crate::on_slides::set_on_slides;
use crate::store::FontStore;
use crate::substitutes::{family_key, substitution_for};
use ooxml_base::Style;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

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

/// One indexed face: what of its names it is indexed by, and the weight that name gives a
/// variable face (`None`: the style's, 400 or 700).
#[derive(Debug, Clone)]
struct Located {
    face: Arc<Entry>,
    by: By,
    at: Option<u16>,
}

/// What a name finds: its faces, in the folders' order, and what they give, built when first
/// asked for (`None`: none readable, or none the application's).
#[derive(Debug, Default)]
struct Named {
    faces: Vec<Located>,
    built: OnceLock<Option<Arc<FileCuts>>>,
    styled: OnceLock<Option<Styled>>,
}

/// Each style of a name, by [`style_slot`]: how a drawing asks for it, and the face it is, its
/// file and its number there. The one choice both the measure table and the rasteriser follow.
#[derive(Debug)]
struct Styled {
    cuts: [CutName; 4],
    faces: [(Arc<str>, usize); 4],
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
    /// Whether each style's numbers are of a face from these folders, not of the font package's
    /// beside another cut of theirs, by [`style_slot`].
    pub(crate) own: [bool; 4],
}

/// A `(bold, italic)` style's place in a family's cuts.
pub(crate) fn style_slot(bold: bool, italic: bool) -> usize {
    usize::from(bold) * 2 + usize::from(italic)
}

/// A style's face, and the weight a variable one is read and drawn at.
type Chosen<'a> = ((bool, bool), &'a Located, Option<u16>);

/// The face of `faces` a style has: its own, else its upright's or italic's, else the regular's.
fn nearest<'f, 'a>(faces: &'f [Chosen<'a>], bold: bool, italic: bool) -> Option<&'f Chosen<'a>> {
    let order = [(bold, italic), (false, italic), (bold, false), (false, false)];
    let exact = order.iter().find_map(|s| faces.iter().find(|(slot, ..)| slot == s));
    exact.or(faces.first())
}

/// The faces of some font folders by name, each name's read when first asked for.
pub struct FolderTables {
    store: Arc<dyn FontStore>,
    folders: Vec<Folder>,
    scan: Arc<FontScan>,
    /// The font package's, of an application's folders merged with it.
    package: Option<Package>,
    /// Whether the folders are the font package's own.
    is_package: bool,
    /// The faces used, in the folders' order.
    faces: OnceLock<Vec<Arc<Entry>>>,
    /// Family key -> what it finds.
    index: OnceLock<HashMap<String, Named>>,
}

/// The font package's side of an application's folders.
struct Package {
    store: Arc<dyn FontStore>,
    /// The families, by key, that the application has some face of and the package has too, or
    /// stands in for.
    replaced: HashSet<String>,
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
        FolderTables::with_scan(store, scan, folders)
    }

    /// As [`FolderTables::new`], over `scan` (which covers `folders`).
    pub fn with_scan(store: Arc<dyn FontStore>, scan: Arc<FontScan>, folders: &[Folder]) -> FolderTables {
        FolderTables {
            store,
            folders: folders.to_vec(),
            scan,
            package: None,
            is_package: false,
            faces: OnceLock::new(),
            index: OnceLock::new(),
        }
    }

    /// These, whose folder is the font package's own.
    pub(crate) fn of_package(self) -> FolderTables {
        FolderTables {
            is_package: true,
            ..self
        }
    }

    /// An application's own folders (`roots`: `font_dirs`, `OOXML_FONT_DIRS`), each with the
    /// folders under it ([`with_subfolders`]).
    pub fn application(store: Arc<dyn FontStore>, roots: &[String]) -> FolderTables {
        let folders: Vec<Folder> = with_subfolders(store.as_ref(), roots)
            .into_iter()
            .map(|path| Folder {
                location: Location::Application,
                path,
            })
            .collect();
        FolderTables::new(store, &folders)
    }

    /// These, an application's, before `package`'s, the font package's: each face the
    /// application's where it has it, else the package's ([`merged`]). A file of the
    /// application's that cannot be measured with is left out ([`FolderTables::unusable`]), so
    /// that the package's face stays. A name none of whose faces is the application's finds
    /// nothing here ([`FolderTables::cuts`]): the package answers it.
    #[must_use]
    pub fn before(self, package: &FolderTables) -> FolderTables {
        let own = self.entries(true);
        let (faces, replaced) = merged(own, package.faces());
        FolderTables {
            package: Some(Package {
                store: Arc::clone(&package.store),
                replaced,
            }),
            faces: OnceLock::from(faces),
            index: OnceLock::new(),
            ..self
        }
    }

    /// The font files of the folders none of whose faces can be measured with: damaged, cut
    /// short or no font.
    #[must_use]
    pub fn unusable(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for folder in &self.folders {
            let whole: HashSet<&str> = self
                .scan
                .faces_in(&folder.path)
                .filter(|(path, face)| self.scan.whole(path, face))
                .map(|(path, _)| path)
                .collect();
            let bad = self.scan.listed(&folder.path).filter(|path| !whole.contains(path));
            out.extend(bad.map(str::to_owned));
        }
        out
    }

    /// The files a rasteriser is handed to draw with the faces these measure with, in order.
    #[must_use]
    pub fn drawn(&self) -> Vec<DrawnFile> {
        drawn(self.faces())
    }

    /// A line for each family these answer in place of the font package or an Office table.
    #[must_use]
    pub fn said(&self) -> Vec<String> {
        let none = HashSet::new();
        said(self.faces(), self.package.as_ref().map_or(&none, |p| &p.replaced))
    }

    /// The scan of the folders, for a catalogue of them in any order.
    pub fn scan(&self) -> &Arc<FontScan> {
        &self.scan
    }

    /// The folders, in order.
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// The faces of the folders, in order; those that can be measured with alone where `whole`.
    fn entries(&self, whole: bool) -> Vec<Arc<Entry>> {
        let mut out = Vec::new();
        for folder in &self.folders {
            for (path, face) in self.scan.faces_in(&folder.path) {
                let (Some(found), Some(filed)) = (&face.found_by, &face.summary) else {
                    continue;
                };
                if whole && !self.scan.whole(path, face) {
                    continue;
                }
                out.push(Arc::new(Entry {
                    path: Arc::from(path),
                    number: face.number,
                    found: Arc::new(found.clone()),
                    filed: Arc::new(filed.clone()),
                    package: false,
                    weights: None,
                    stands_for: None,
                }));
            }
        }
        out
    }

    fn faces(&self) -> &[Arc<Entry>] {
        self.faces.get_or_init(|| self.entries(false))
    }

    fn index(&self) -> &HashMap<String, Named> {
        self.index.get_or_init(|| {
            let mut out: HashMap<String, Named> = HashMap::new();
            for face in self.faces() {
                let mut add = |key: &str, by: By, at: Option<u16>| {
                    // a weight another file has is that file's
                    if at.is_none_or(|w| face.used_at(w)) {
                        out.entry(key.to_owned()).or_default().faces.push(Located {
                            face: Arc::clone(face),
                            by,
                            at,
                        });
                    }
                };
                if let Some(family) = &face.stands_for {
                    add(&family_key(family), By::Family, None);
                    continue;
                }
                let found = &face.found;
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
            out
        })
    }

    fn by<'a>(&'a self, key: &str, by: By) -> impl Iterator<Item = &'a Located> {
        let found = self.index().get(key).map_or(&[][..], |f| &f.faces[..]);
        found.iter().filter(move |f| f.by == by)
    }

    /// The faces of `family` PowerPoint would use from these folders, one per style: those
    /// whose name ID 1 is the family, else those found by their English name ID 16, nearest
    /// the style's weight first (400, or 700 for bold), the first of each style winning; else
    /// the one cut the name is, with its italic. A variable face gives its bold at 700 where
    /// no face of the family is bold. Of a family that is the application's in part, a style the
    /// first names give no face is looked for among the second, whichever side has it. Empty for
    /// a theme's pointer (`+mn-lt`) or a name no face answers to.
    fn find(&self, family: &str) -> Vec<Chosen<'_>> {
        if family.is_empty() || family.starts_with('+') {
            return Vec::new();
        }
        let key = family_key(family);
        let mut faces: Vec<&Located> = self.by(&key, By::Family).collect();
        if faces.is_empty() || self.shared(&key) {
            let mut more: Vec<&Located> = self.by(&key, By::Typographic).collect();
            more.sort_by_key(|f| f.face.distance(if f.face.found.bold { 700 } else { 400 }));
            faces.extend(more);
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
        for &f in &faces {
            let slot = (f.face.found.bold, f.face.found.italic);
            if seen.insert(slot) {
                out.push((slot, f, f.at.or_else(|| f.face.nearest(400))));
            }
        }
        // a weight one side has as a file of its own and the other as a variable face's
        for (name, italic) in [(key.clone(), false), (format!("{key} italic"), true)] {
            let other = self.by(&name, By::Cut).next();
            let mixed = |f: &&Located| out.iter().any(|(_, o, _)| o.face.package != f.face.package);
            if let Some(f) = other.filter(|f| !seen.contains(&(false, italic)) && mixed(f)) {
                seen.insert((false, italic));
                out.push(((false, italic), f, f.at));
            }
        }
        let mut bold: Vec<Chosen<'_>> = Vec::new();
        for &f in &faces {
            let (is_bold, italic) = (f.face.found.bold, f.face.found.italic);
            let Some(weight) = f.face.nearest(700).filter(|_| !is_bold && f.at.is_none()) else {
                continue;
            };
            // the face that is the style's regular at a heavier weight, else one whose regular
            // is another file's
            let enough = if out.iter().any(|(_, chosen, _)| std::ptr::eq(*chosen, f)) {
                Some(weight) > f.face.nearest(400)
            } else {
                f.face.weights.is_some() && weight >= 600
            };
            if enough && seen.insert((true, italic)) {
                bold.push(((true, italic), f, Some(weight)));
            }
        }
        out.extend(bold);
        out
    }

    /// Whether some of the faces found by `key` are the application's and some the package's.
    fn shared(&self, key: &str) -> bool {
        let faces = self.index().get(key).map_or(&[][..], |f| &f.faces[..]);
        faces.iter().any(|f| f.face.package) && faces.iter().any(|f| !f.face.package)
    }

    /// What `family` gives from these folders' faces, read the first time any spelling of it
    /// is asked for and kept; `None` where no face answers to it or its faces cannot be read,
    /// and, of an application's folders merged with the font package's, where none of its faces
    /// is the application's.
    pub fn cuts(&self, family: &str) -> Option<Arc<FileCuts>> {
        self.kept(family).cloned()
    }

    /// [`FolderTables::cuts`], where it is kept.
    pub(crate) fn kept(&self, family: &str) -> Option<&Arc<FileCuts>> {
        let named = self.index().get(&family_key(family))?;
        let build = || {
            let faces = self.find(family);
            let own = faces.iter().any(|(_, f, _)| !f.face.package);
            let cuts = self.styled(named, family).filter(|_| own)?.cuts;
            self.build(family, &faces, cuts)
        };
        named.built.get_or_init(build).as_ref()
    }

    /// [`FolderTables::cuts`] of a name that is a weight's own, other than the regular's and the
    /// bold's: a variable face's, or a static cut's (one that also names, as name ID 16, the
    /// family it is a weight of).
    pub(crate) fn weight(&self, name: &str) -> Option<Arc<FileCuts>> {
        let found = self.find(name);
        let (_, face, at) = found.iter().find(|(slot, ..)| *slot == (false, false))?;
        let own = match face.face.found.axis {
            Some(_) => face.at.is_some() && !matches!(at, Some(400 | 700)),
            None => face.by != By::Typographic && !face.face.found.typographic.is_empty(),
        };
        own.then(|| self.cuts(name)).flatten()
    }

    /// [`FolderTables::cuts`] of the family of a variable face whose file is, unvaried, another
    /// weight than its regular (Raleway's and Noto Sans JP's are Thin).
    pub(crate) fn unlike_default(&self, family: &str) -> Option<Arc<FileCuts>> {
        let mut own = self.by(&family_key(family), By::Typographic);
        let other = own.any(|f| f.face.found.axis.is_some_and(|(_, default, _)| default != 400));
        other.then(|| self.cuts(family)).flatten()
    }

    /// The face the text of `family` is laid out in where its drawing asks for `weight`, the width
    /// class `stretch` and an italic or not ([`FileCuts::cuts`]): its file and its number there.
    /// `None` where no face answers to the name, or none of its styles is asked for so. A
    /// rasteriser that looked for it by the names in the files could not tell a family's Display
    /// cut from its regular: both are of one typographic family, weight and style.
    #[must_use]
    pub fn drawn_by(&self, family: &str, (weight, stretch, italic): (u16, u16, bool)) -> Option<(&str, usize)> {
        let named = self.index().get(&family_key(family))?;
        let styled = self.styled(named, family)?;
        let asked = |cut: &CutName| cut.weight == weight && cut.stretch == css_stretch(stretch);
        let cuts = || styled.cuts.iter().enumerate().filter(|(_, cut)| asked(cut));
        // (a slanted upright may be asked for as an italic)
        let slot = cuts()
            .find(|(_, cut)| cut.italic == italic)
            .or_else(|| cuts().find(|(slot, _)| italic && slot % 2 == 1))?
            .0;
        styled.faces.get(slot).map(|(path, number)| (&**path, *number))
    }

    fn styled<'n>(&self, named: &'n Named, family: &str) -> Option<&'n Styled> {
        let choose = || self.style(family, &self.find(family));
        named.styled.get_or_init(choose).as_ref()
    }

    fn style(&self, family: &str, faces: &[Chosen<'_>]) -> Option<Styled> {
        let name = |bold: bool, italic: bool| {
            let ((own_bold, _), Located { face, .. }, at) = nearest(faces, bold, italic)?;
            let class = at.unwrap_or(face.filed.css.0);
            let cut = CutName {
                weight: at.map_or_else(|| self.asked_for(face), |w| reaching_weight(w, |_| true)),
                stretch: css_stretch(face.filed.css.1),
                italic: face.found.italic,
                slanted: italic && !face.found.italic,
                thickened: bold && !own_bold && !face.found.bold && thickened(family, Some(class)),
            };
            Some((cut, (Arc::clone(&face.path), face.number)))
        };
        let (upright, slanted) = (name(false, false)?, name(false, true)?);
        let (bold, both) = (name(true, false)?, name(true, true)?);
        Some(Styled {
            cuts: [upright.0, slanted.0, bold.0, both.0],
            faces: [upright.1, slanted.1, bold.1, both.1],
        })
    }

    fn build(&self, family: &str, faces: &[Chosen<'_>], cuts: [CutName; 4]) -> Option<Arc<FileCuts>> {
        let mut files: BTreeMap<&str, Arc<[u8]>> = BTreeMap::new();
        for (_, Located { face, .. }, _) in faces {
            if !files.contains_key(&*face.path) {
                let package = self.package.as_ref().filter(|_| face.package);
                let store = package.map_or(&self.store, |p| &p.store);
                files.insert(&face.path, store.read(&face.path).ok()?);
            }
        }
        let sources: Vec<Source<'_>> = faces
            .iter()
            .map(|(slot, f, weight)| Source {
                slot: *slot,
                data: files.get(&*f.face.path).map_or(&[][..], |d| &d[..]),
                at: f.face.filed.offset,
                weight: *weight,
            })
            .collect();
        // the line gap of a face whose table or whose package's copy says one
        let gap = |p: &Package| p.replaced.contains(&family_key(family)) || has_own_table(family);
        let metrics = if self.package.as_ref().is_some_and(gap) {
            metrics_supplied
        } else {
            metrics_from_sources
        };
        let mut table = metrics(family, &sources).ok()?;
        let files: Vec<((bool, bool), Option<&str>)> = faces
            .iter()
            .map(|(slot, Located { face, .. }, _)| {
                let name = face.path.rsplit(['/', '\\']).next();
                (*slot, name.filter(|_| self.is_package || face.package))
            })
            .collect();
        set_on_slides(&mut table, &files);
        let table = Arc::new(table);
        let upright = &nearest(faces, false, false)?.1.face;
        let own = [Style::REGULAR, Style::ITALIC, Style::BOLD, Style::BOLD_ITALIC].map(|style| {
            let mut slots = read_from(style).iter();
            let read = slots.find_map(|slot| faces.iter().find(|(s, ..)| s == slot));
            read.is_some_and(|(_, located, _)| !located.face.package)
        });
        Some(Arc::new(FileCuts {
            table,
            family: upright.families().next()?.to_owned(),
            cuts,
            own,
        }))
    }

    /// The faces a rasteriser files under `family`, in the folders' order.
    fn filed<'a>(&'a self, family: &'a str) -> impl Iterator<Item = &'a Arc<Entry>> {
        let faces = self.faces().iter();
        faces.filter(move |face| face.families().any(|f| f.eq_ignore_ascii_case(family)))
    }

    /// The weight that finds a static `face` among those filed under its family.
    fn asked_for(&self, face: &Entry) -> u16 {
        let family = face.families().next().unwrap_or_default();
        let pool: Vec<CssFace> = self
            .filed(family)
            .flat_map(|f| {
                let (class, width, style) = f.filed.css;
                let classes = f.weights.as_deref().map_or_else(|| vec![class], <[u16]>::to_vec);
                classes.into_iter().map(move |class| CssFace {
                    source: f.path.to_string(),
                    offset: f.filed.offset,
                    css: (class, width, style),
                })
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
    /// variable face's axis, or one weight it is used at).
    pub(crate) fn weights(&self, family: &str) -> Vec<(u16, u16)> {
        let upright = self.filed(family).filter(|f| !f.found.italic);
        upright
            .flat_map(|f| match (&f.weights, f.found.axis) {
                (Some(weights), _) => weights.iter().map(|w| (*w, *w)).collect::<Vec<_>>(),
                (None, Some((least, _, most))) => vec![(least, most)],
                (None, None) => vec![(f.found.weight, f.found.weight)],
            })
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
