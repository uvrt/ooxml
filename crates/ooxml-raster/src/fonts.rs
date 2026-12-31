//! Owns: the font database a drawing's text is drawn with ([`FontSet`]) and how one is put
//! together ([`FontLoader`]): the system's fonts, files and folders read where they are
//! installed, faces handed over as bytes (a document's embedded faces, or files read through
//! `ooxml-fonts`' [`FontStore`] port), and the faces the generic families name
//! ([`Families`]).
//!
//! resvg chooses a face from its database the way Python's rasteriser does only if the
//! database holds the same faces in the same order: of two faces that answer to one name,
//! weight, stretch and style, the first loaded draws both. resvg-py 0.5 loads the system's
//! fonts first, then the files it is given, then the folders
//! ([`FontLoader::resvg_py`]). A folder is walked by fontdb itself, in the order the
//! operating system lists it, as resvg-py's is.
//!
//! Must not: choose a face (resvg's database does), rewrite a font, or be rebuilt per
//! drawing: a set is built once and shared ([`FontSet`] is a cheap clone of an `Arc`).

use crate::chosen::Chosen;
use crate::fallback::{Choices, Selector};
use ooxml_fonts::fallback::POWERPOINT;
use ooxml_fonts::{DrawnFile, FallbackOrder, FolderTables, FontError, FontStore};
use std::path::Path;
use std::sync::Arc;

/// The faces the default and generic families name: usvg's `font_family` and fontdb's
/// `serif`, `sans-serif`, `cursive`, `fantasy` and `monospace` targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Families {
    /// The family a text that names none is drawn in (usvg's `font_family`).
    pub default: String,
    /// `serif`.
    pub serif: String,
    /// `sans-serif`.
    pub sans_serif: String,
    /// `cursive`.
    pub cursive: String,
    /// `fantasy`.
    pub fantasy: String,
    /// `monospace`.
    pub monospace: String,
    /// What the application falls back to for a character a text's face lacks.
    pub fallback: FallbackOrder,
}

impl Families {
    /// resvg-py 0.5's defaults on this platform (`svg_to_bytes` where the caller names
    /// none): Microsoft's faces on macOS and Windows, the Liberation faces on Linux, the
    /// generic names elsewhere; PowerPoint's fallback.
    pub fn platform_default() -> Families {
        let [default, serif, sans_serif, cursive, fantasy, monospace] =
            if cfg!(any(target_os = "macos", target_os = "windows")) {
                [
                    "Times New Roman",
                    "Times New Roman",
                    "Arial",
                    "Comic Sans MS",
                    "Impact",
                    "Courier New",
                ]
            } else if cfg!(target_os = "linux") {
                [
                    "Liberation Serif",
                    "Liberation Serif",
                    "Liberation Sans",
                    "Comic Neue",
                    "Anton",
                    "Liberation Mono",
                ]
            } else {
                ["serif", "serif", "sans-serif", "cursive", "fantasy", "monospace"]
            };
        Families {
            default: default.to_owned(),
            serif: serif.to_owned(),
            sans_serif: sans_serif.to_owned(),
            cursive: cursive.to_owned(),
            fantasy: fantasy.to_owned(),
            monospace: monospace.to_owned(),
            fallback: POWERPOINT,
        }
    }
}

impl Default for Families {
    fn default() -> Families {
        Families::platform_default()
    }
}

/// The faces drawings are drawn with: built once, shared by every drawing after.
#[derive(Debug, Clone)]
pub struct FontSet {
    database: Arc<fontdb::Database>,
    default_family: String,
    /// Which of its faces draws a character a text's face lacks.
    fallback: Selector,
    /// Which of its faces, by place, came from the system's set.
    system: std::ops::Range<usize>,
    /// The faces its texts were laid out in (`None`: resvg's database chooses).
    chosen: Option<Arc<Chosen>>,
}

impl FontSet {
    /// A set with no faces: a drawing's text draws nothing (an SVG without text needs none).
    pub fn empty() -> FontSet {
        FontLoader::new(Families::platform_default()).build()
    }

    /// How many faces the set holds.
    pub fn len(&self) -> usize {
        self.database.len()
    }

    /// Whether the set holds no face.
    pub fn is_empty(&self) -> bool {
        self.database.is_empty()
    }

    /// The family a text that names none is drawn in.
    pub fn default_family(&self) -> &str {
        &self.default_family
    }

    /// The family a drawing's text with the `font-family` stack `names` is drawn in, as
    /// resvg's database answers it: the first name it holds a face of (a face of the family at
    /// the normal weight, stretch and style, or the nearest), a generic family (`serif`,
    /// `sans-serif`, `cursive`, `fantasy`, `monospace`) as the family the set points it at;
    /// `None` where it holds none.
    pub fn drawn_family(&self, names: &[&str]) -> Option<String> {
        names.iter().find_map(|name| {
            let family = match *name {
                "serif" => fontdb::Family::Serif,
                "sans-serif" => fontdb::Family::SansSerif,
                "cursive" => fontdb::Family::Cursive,
                "fantasy" => fontdb::Family::Fantasy,
                "monospace" => fontdb::Family::Monospace,
                named => fontdb::Family::Name(named),
            };
            let families = [family];
            let query = fontdb::Query {
                families: &families,
                ..fontdb::Query::default()
            };
            let id = self.database.query(&query)?;
            let face = self.database.face(id)?;
            Some(match families[0] {
                fontdb::Family::Name(named) => named.to_owned(),
                _ => face
                    .families
                    .first()
                    .map_or_else(|| (*name).to_owned(), |(f, _)| f.clone()),
            })
        })
    }

    /// The bytes of font files the set holds in memory, each file's once however many of
    /// its faces (or sets sharing it) name it; a face fontdb reads from its path when drawn
    /// (the system's) holds none.
    pub fn held_bytes(&self) -> usize {
        let mut seen: std::collections::HashSet<usize> = std::collections::HashSet::new();
        let mut bytes = 0;
        for face in self.database.faces() {
            let (at, len) = match &face.source {
                fontdb::Source::Binary(data) => (Arc::as_ptr(data).cast::<u8>() as usize, (**data).as_ref().len()),
                fontdb::Source::SharedFile(_, data) => {
                    (Arc::as_ptr(data).cast::<u8>() as usize, (**data).as_ref().len())
                }
                fontdb::Source::File(_) => continue,
            };
            if seen.insert(at) {
                bytes += len;
            }
        }
        bytes
    }

    /// The same faces, each text drawn in the one `tables` laid it out in, not in the first of its
    /// typographic family, weight and style (decision laid-out-face-drawn-2026-12-31). A face
    /// loaded as bytes is the document's own and goes before them.
    #[must_use]
    pub fn laid_out_by(self, tables: &Arc<FolderTables>) -> FontSet {
        let chosen = Chosen::new(Arc::clone(tables), &self.database);
        FontSet {
            chosen: Some(Arc::new(chosen)),
            ..self
        }
    }

    /// usvg's font selector for the set.
    pub(crate) fn selector(&self) -> usvg::FontSelectionFn<'static> {
        match &self.chosen {
            Some(chosen) => Arc::clone(chosen).selector(),
            None => usvg::FontResolver::default_font_selector(),
        }
    }

    pub(crate) fn fallback(&self) -> Selector {
        self.fallback.clone()
    }

    pub(crate) fn database(&self) -> Arc<fontdb::Database> {
        Arc::clone(&self.database)
    }

    /// The files of its faces that are not the system's (the files and folders handed over),
    /// each once, in load order.
    pub fn handed_files(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (at, face) in self.database.faces().enumerate() {
            if self.system.contains(&at) {
                continue;
            }
            if let Some(path) = crate::withheld::source_path(&face.source) {
                if !out.iter().any(|p| p == path) {
                    out.push(path.to_owned());
                }
            }
        }
        out
    }
}

/// Puts a [`FontSet`] together, face by face, in the order faces are to be preferred.
#[derive(Debug, Clone)]
pub struct FontLoader {
    database: fontdb::Database,
    families: Families,
    system: std::ops::Range<usize>,
}

impl FontLoader {
    /// No faces yet; the generic families pointed at `families`.
    pub fn new(families: Families) -> FontLoader {
        FontLoader {
            database: fontdb::Database::new(),
            families,
            system: 0..0,
        }
    }

    /// `set`'s faces to start from, in its order (a set of the system's fonts, read once,
    /// extended for each document); the generic families pointed at `families`.
    pub fn extending(set: &FontSet, families: Families) -> FontLoader {
        FontLoader {
            database: (*set.database).clone(),
            families,
            system: 0..set.database.len(),
        }
    }

    /// The set resvg-py 0.5 draws with when handed `files`, `folders` and (unless
    /// `system` is false) the system's fonts: the system's first, then each file, then
    /// each folder. A file that cannot be read is left out, as resvg-py leaves it out.
    pub fn resvg_py(system: Option<&FontSet>, files: &[&Path], folders: &[&Path], families: Families) -> FontSet {
        let mut loader = match system {
            Some(set) => FontLoader::extending(set, families),
            None => FontLoader::new(families),
        };
        for file in files {
            // resvg-py logs the failure and goes on.
            let _ = loader.file(file);
        }
        for folder in folders {
            loader.folder(folder);
        }
        loader.build()
    }

    /// The set a page is drawn with where an application names font folders of its own: `files`
    /// (the faces a layout chose, then those handed over), then its folders' files in the order
    /// `folders` gives them, then the system's fonts, so that of two copies of a face the
    /// application's draws, as its text is laid out (decision
    /// application-fonts-first-2026-12-29). What cannot be read is left out.
    pub fn application_first(mut self, folders: &[String], system: Option<&FontSet>) -> FontSet {
        for file in folders {
            let _ = self.file(Path::new(file));
        }
        if let Some(system) = system {
            let from = self.database.len();
            self.set(system);
            self.system = from..self.database.len();
        }
        self.build()
    }

    /// The faces of `file` filed as it says (`ooxml_fonts::DrawnFile`): each under its own names
    /// and weight, or under the family and once for each of the weights given, the file's bytes
    /// read once.
    ///
    /// # Errors
    /// The file cannot be read.
    pub fn filed(&mut self, file: &DrawnFile) -> std::io::Result<&mut FontLoader> {
        if file.filed.is_empty() {
            return self.file(Path::new(&file.path));
        }
        let mut alone = FontLoader::new(self.families.clone());
        alone.file(Path::new(&file.path))?;
        for filing in &file.filed {
            let number = |face: &&fontdb::FaceInfo| usize::try_from(face.index) == Ok(filing.number);
            let Some(face) = alone.database.faces().find(number) else {
                continue;
            };
            let mut face = face.clone();
            if let Some(family) = &filing.family {
                face.families = vec![(family.clone(), fontdb::Language::English_UnitedStates)];
            }
            if filing.weights.is_empty() {
                self.database.push_face_info(face);
                continue;
            }
            for weight in &filing.weights {
                face.weight = fontdb::Weight(*weight);
                self.database.push_face_info(face.clone());
            }
        }
        Ok(self)
    }

    /// The system's fonts (fontdb's `load_system_fonts`: the platform's font folders, or
    /// fontconfig's on Linux), read where they are installed.
    pub fn system(&mut self) -> &mut FontLoader {
        self.database.load_system_fonts();
        self
    }

    /// Every face of the file at `path`, its bytes read once and held by the set
    /// ([`fontdb::Source::SharedFile`]: resvg reads a face's data each time it shapes a chunk,
    /// which for a file it maps afresh).
    ///
    /// # Errors
    /// The file cannot be read.
    pub fn file(&mut self, path: &Path) -> std::io::Result<&mut FontLoader> {
        let data = std::fs::read(path)?;
        self.database
            .load_font_source(fontdb::Source::SharedFile(path.to_path_buf(), Arc::new(data)));
        Ok(self)
    }

    /// Every face of every font file under `folder`, walked by fontdb in the order the
    /// operating system lists each folder (resvg-py's order), each file's bytes read once and
    /// held by the set (as [`file`](Self::file) holds them); what cannot be read is left out.
    pub fn folder(&mut self, folder: &Path) -> &mut FontLoader {
        let before = self.database.len();
        self.database.load_fonts_dir(folder);
        self.share_from(before);
        self
    }

    /// The faces from position `from` on that fontdb loaded by path given their file's bytes,
    /// read once per file: the database rebuilt in the same order (a face's place decides
    /// which of two alike faces draws). A file that can no longer be read keeps its path.
    fn share_from(&mut self, from: usize) {
        let needs = self
            .database
            .faces()
            .skip(from)
            .any(|f| matches!(f.source, fontdb::Source::File(_)));
        if !needs {
            return;
        }
        let mut read: std::collections::HashMap<std::path::PathBuf, Option<fontdb::Source>> =
            std::collections::HashMap::new();
        let mut rebuilt = fontdb::Database::new();
        for (at, face) in self.database.faces().enumerate() {
            let mut face = face.clone();
            if let (true, fontdb::Source::File(path)) = (at >= from, &face.source) {
                let shared = read.entry(path.clone()).or_insert_with(|| {
                    std::fs::read(path)
                        .ok()
                        .map(|data| fontdb::Source::SharedFile(path.clone(), Arc::new(data)))
                });
                if let Some(source) = shared {
                    face.source = source.clone();
                }
            }
            rebuilt.push_face_info(face);
        }
        self.database = rebuilt;
    }

    /// Every face of a font file's bytes: an embedded face, de-obfuscated.
    pub fn bytes(&mut self, data: Arc<[u8]>) -> &mut FontLoader {
        self.database.load_font_source(fontdb::Source::Binary(Arc::new(data)));
        self
    }

    /// Every face of `set`, after those loaded so far and in its order, their bytes shared with
    /// `set`, not read again: a host's files and folders, read once, after a document's own
    /// faces (resvg-py's order: the system's, the files handed over, then the folders).
    pub fn set(&mut self, set: &FontSet) -> &mut FontLoader {
        for face in set.database.faces() {
            self.database.push_face_info(face.clone());
        }
        self
    }

    /// Every face of the file `path` names in `store`, read through the port.
    ///
    /// # Errors
    /// The store cannot read the file.
    pub fn from_store(&mut self, store: &dyn FontStore, path: &str) -> Result<&mut FontLoader, FontError> {
        let data = store.read(path)?;
        Ok(self.bytes(data))
    }

    /// The set, ready to draw with.
    pub fn build(mut self) -> FontSet {
        let Families {
            default,
            serif,
            sans_serif,
            cursive,
            fantasy,
            monospace,
            fallback,
        } = self.families;
        let system = self.system;
        self.database.set_serif_family(serif);
        self.database.set_sans_serif_family(sans_serif);
        self.database.set_cursive_family(cursive);
        self.database.set_fantasy_family(fantasy);
        self.database.set_monospace_family(monospace);
        FontSet {
            database: Arc::new(self.database),
            default_family: default,
            fallback: Selector {
                order: fallback,
                choices: Arc::new(Choices::default()),
            },
            system,
            chosen: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Families, FontLoader};
    use std::path::PathBuf;

    fn bundled(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../python/ooxml-fonts/src/ooxml_fonts/files")
            .join(name)
    }

    #[test]
    fn a_set_counts_each_file_it_holds_once() {
        let file = bundled("Caladea-Regular.ttf");
        let size = usize::try_from(std::fs::metadata(&file).unwrap().len()).unwrap();
        let mut loader = FontLoader::new(Families::platform_default());
        loader.file(&file).unwrap();
        let set = loader.build();
        assert_eq!(set.held_bytes(), size);
        // a set made over it shares its bytes, and counts them once with a face of its own
        let mut over = FontLoader::new(Families::platform_default());
        over.bytes(std::fs::read(bundled("Caladea-Bold.ttf")).unwrap().into());
        over.set(&set);
        let bold = usize::try_from(std::fs::metadata(bundled("Caladea-Bold.ttf")).unwrap().len()).unwrap();
        assert_eq!(over.build().held_bytes(), size + bold);
        assert_eq!(FontLoader::new(Families::platform_default()).build().held_bytes(), 0);
    }
}
