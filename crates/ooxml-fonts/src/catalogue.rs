//! Owns: the index of every installed face by the family name a document gives it and the
//! style it asks for, built from a [`FontStore`]'s folders in the order Word searches them
//! (docx2svg's `installed_index`): the files of each folder sorted, first found winning --
//! except the families Word lays out from its own bundle although macOS has them
//! ([`WORD_PREFER_BUNDLE`]), whose bundle copy wins. And the catalogue's part of the fonts
//! epoch: a digest of the folders, the files and their stamps. And the installed faces
//! read so far ([`Catalogue::load`]): read once per catalogue and shared by every clone of
//! it, so the documents laid out with one machine's fonts hold one copy of each face
//! (lane L4b). The folders' files are scanned once ([`FontScan`]) for every order they
//! are indexed in: Word's layout catalogue and its drawing index share one scan, and one
//! set of faces read.
//!
//! Must not: substitute (that is [`crate::word`]), or read a whole file to index it.

use crate::scan::{scan_file, FaceSummary, ScannedFace};
use crate::sfnt::Face;
use crate::store::{FileStamp, FontStore};
use ooxml_base::{Digest, DigestKey, Digester};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// The families (lowercased) Word lays out from its bundle's copy although an earlier
/// folder has one (measured against Word for Mac, [`crate::machine`]): the bullet line of a
/// measured résumé is SymbolMT's 1.2251 em, not the system Symbol's 1.0.
pub const WORD_PREFER_BUNDLE: [&str; 1] = ["symbol"];

/// The file suffixes a folder's font files have (any case).
const FONT_SUFFIXES: [&str; 3] = [".ttf", ".otf", ".ttc"];

/// The key the fonts epoch is digested under: the epoch names fonts the machine has, not
/// content an author writes.
pub(crate) const EPOCH_KEY: DigestKey = DigestKey::new(0x6f6f_786d_6c2d_666f, 0x6e74_7365_706f_6368);

/// What kind of folder a font folder is: only Word's bundle is treated apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    /// The operating system's, the user's, the cloud cache's or an application's folder.
    Folder,
    /// Word's own bundle (`Microsoft Word.app/Contents/Resources/DFonts`).
    WordBundle,
}

/// One folder searched for faces.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Folder {
    /// What kind of folder.
    pub location: Location,
    /// Its path, as the store names it.
    pub path: String,
}

/// Where an indexed face is: its file (an index into [`Catalogue::files`]) and its number
/// in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FaceLoc {
    /// The file.
    pub file: usize,
    /// The face's number in the file.
    pub number: usize,
}

type Key = (String, bool, bool);

/// The installed faces read so far, by file and number in it: shared by every catalogue
/// over one scan.
type Loaded = Mutex<HashMap<(String, usize), Option<Arc<Face>>>>;

/// One scanned font file: its stamp and its faces.
#[derive(Debug)]
struct ScannedFile {
    stamp: FileStamp,
    faces: Vec<ScannedFace>,
}

/// The font files of some folders, each listed and scanned once (a few kilobytes of each
/// file, [`crate::scan`]), for catalogues to index in any order of those folders; and the
/// faces read whole so far, shared by those catalogues.
#[derive(Debug, Default)]
pub struct FontScan {
    /// Each folder's font files' paths, sorted by name; `None` where it is not a folder.
    listings: HashMap<String, Option<Vec<String>>>,
    files: HashMap<String, ScannedFile>,
    loaded: Loaded,
}

impl FontScan {
    /// Every font file of `folders`, read through `store`.
    pub fn read(store: &dyn FontStore, folders: &[Folder]) -> FontScan {
        let mut out = FontScan::default();
        for folder in folders {
            if out.listings.contains_key(&folder.path) {
                continue;
            }
            let listing = store.entries(&folder.path).map(|mut names| {
                names.retain(|name| FONT_SUFFIXES.iter().any(|s| name.to_lowercase().ends_with(s)));
                names.sort();
                names
                    .into_iter()
                    .map(|name| store.join(&folder.path, &name))
                    .collect::<Vec<String>>()
            });
            for path in listing.iter().flatten() {
                if out.files.contains_key(path) {
                    continue;
                }
                let stamp = store.stamp(path).unwrap_or_default();
                let faces = store.open(path).map(|f| scan_file(f.as_ref())).unwrap_or_default();
                out.files.insert(path.clone(), ScannedFile { stamp, faces });
            }
            out.listings.insert(folder.path.clone(), listing);
        }
        out
    }

    fn face(&self, path: &str, number: usize) -> Option<&ScannedFace> {
        self.files.get(path)?.faces.iter().find(|f| f.number == number)
    }

    /// Every scanned face of `folder`, with its file's path: the files in the folder's sorted
    /// order, each file's faces in its order; none where it is not a folder or was not
    /// scanned.
    pub(crate) fn faces_in<'s>(&'s self, folder: &str) -> impl Iterator<Item = (&'s str, &'s ScannedFace)> + 's {
        let paths = self.listings.get(folder).and_then(Option::as_ref);
        paths.into_iter().flatten().flat_map(move |path| {
            let faces = self.files.get(path).map_or(&[][..], |f| &f.faces[..]);
            faces.iter().map(move |face| (path.as_str(), face))
        })
    }
}

/// Every installed face by `(family lowercased, bold, italic)`.
#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    files: Vec<String>,
    index: HashMap<Key, FaceLoc>,
    epoch: Digest,
    scan: Arc<FontScan>,
}

impl Catalogue {
    /// The catalogue of `folders`, searched in order.
    pub fn scan(store: &dyn FontStore, folders: &[Folder]) -> Catalogue {
        Catalogue::of(&Arc::new(FontScan::read(store, folders)), folders)
    }

    /// The catalogue of `folders`, searched in order, over `scan` (which covers them): the
    /// same as [`Catalogue::scan`] reads, without reading a file again.
    pub fn of(scan: &Arc<FontScan>, folders: &[Folder]) -> Catalogue {
        let mut out = Catalogue {
            scan: Arc::clone(scan),
            ..Catalogue::default()
        };
        let mut file_ids: HashMap<String, usize> = HashMap::new();
        let mut digest = Digester::new(EPOCH_KEY);
        for folder in folders {
            digest.update(folder.path.as_bytes());
            digest.update(&[0, u8::from(folder.location == Location::WordBundle)]);
            let Some(Some(paths)) = scan.listings.get(&folder.path) else {
                continue;
            };
            for path in paths {
                let scanned = scan.files.get(path);
                let stamp = scanned.map(|f| f.stamp).unwrap_or_default();
                digest.update(path.as_bytes());
                digest.update(&stamp.modified_ns.to_le_bytes());
                digest.update(&stamp.size.to_le_bytes());
                let file = match file_ids.get(path) {
                    Some(&known) => known,
                    None => {
                        out.files.push(path.clone());
                        file_ids.insert(path.clone(), out.files.len() - 1);
                        out.files.len() - 1
                    }
                };
                if let Some(scanned) = scanned {
                    out.add(folder.location, file, &scanned.faces);
                }
            }
        }
        out.epoch = digest.finish();
        out
    }

    fn add(&mut self, location: Location, file: usize, faces: &[ScannedFace]) {
        for face in faces {
            let Some((bold, italic, families)) = &face.named else {
                continue;
            };
            let at = FaceLoc {
                file,
                number: face.number,
            };
            for family in families {
                let key = (family.to_lowercase(), *bold, *italic);
                if location == Location::WordBundle && WORD_PREFER_BUNDLE.contains(&key.0.as_str()) {
                    self.index.insert(key, at);
                } else {
                    self.index.entry(key).or_insert(at);
                }
            }
        }
    }

    /// The face for `family` in a style: the style asked for, else bold without italic,
    /// else regular (docx2svg's `_lookup`).
    pub fn lookup(&self, family: &str, bold: bool, italic: bool) -> Option<FaceLoc> {
        lookup(&self.index, family, bold, italic)
    }

    /// Every face the index holds, each once, in no order.
    pub fn faces(&self) -> Vec<FaceLoc> {
        let mut out: Vec<FaceLoc> = self.index.values().copied().collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The face at `at`, read through `store` the first time any catalogue over this one's
    /// scan asks (its clones, and the other orders of its folders); `None` where it cannot
    /// be read.
    pub(crate) fn load(&self, store: &dyn FontStore, at: FaceLoc) -> Option<Arc<Face>> {
        let loaded = || self.scan.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.file(at.file)?;
        let key = (path.to_owned(), at.number);
        if let Some(found) = loaded().get(&key) {
            return found.clone();
        }
        let face = store
            .read(path)
            .ok()
            .and_then(|data| Face::new(data, at.number, path).ok())
            .map(Arc::new);
        loaded().entry(key).or_insert(face).clone()
    }

    /// What a rasteriser files the face at `at` under, from the scan; `None` where the face
    /// cannot be read.
    pub fn summary(&self, at: FaceLoc) -> Option<&FaceSummary> {
        self.scan.face(self.file(at.file)?, at.number)?.summary.as_ref()
    }

    /// The path of an indexed file.
    pub fn file(&self, file: usize) -> Option<&str> {
        self.files.get(file).map(String::as_str)
    }

    /// Every indexed file's path, in the order first found.
    pub fn files(&self) -> &[String] {
        &self.files
    }

    /// A digest of the folders, their files and the files' stamps.
    pub fn epoch(&self) -> Digest {
        self.epoch
    }
}

/// `(key, bold, italic)`, else `(key, bold, false)`, else `(key, false, false)`.
pub(crate) fn lookup<V: Clone>(index: &HashMap<Key, V>, family: &str, bold: bool, italic: bool) -> Option<V> {
    let key = family.to_lowercase();
    [(bold, italic), (bold, false), (false, false)]
        .into_iter()
        .find_map(|(b, i)| index.get(&(key.clone(), b, i)).cloned())
}
