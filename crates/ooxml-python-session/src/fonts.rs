//! Owns: `ooxml_core.WordFonts` (lane L4): a machine's fonts for one set of folders, scanned
//! once and shared by every engine made with them; which installed face a family is laid out
//! with (`face`), and Word's measured substitutes (`default_substitutes`). And the machine's
//! font folders for Python (`user_font_dirs`, `word_font_folders`, `refresh_font_dirs`,
//! `FONT_DIRS_ENV`): ooxml-fonts' policy ([`ooxml_fonts::machine`]) handed this process's
//! environment, its folder walks kept once per process, and the slow-file-system warnings
//! ([`ooxml_fonts::slowfs`]) said on the `ooxml_core.fonts` logger -- as are, once per process,
//! the application's font files that cannot be used (a warning each) and which of its faces are
//! used in place of the font package's ([`tell`]).
//!
//! Must not: lay out, read a font file beyond the scan, or decide which folders Word searches
//! (ooxml-fonts does).

use ooxml_fonts::slowfs::{mounts, Mount, SlowChecks};
use ooxml_fonts::substitutes::WORD_SUBSTITUTES;
use ooxml_fonts::{Folder, FolderTables, FolderWalks, Location, Machine, Platform, WordFontOptions};
use ooxml_word_pages::{DiskFonts, FontSetup};
use pyo3::prelude::*;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

/// A machine's fonts for one set of folders (Word's order) and options, scanned once and
/// shared by every document laid out with them.
#[pyclass(frozen, name = "WordFonts", module = "ooxml_core")]
pub struct PyWordFonts {
    inner: Arc<FontSetup>,
}

impl PyWordFonts {
    /// The fonts, as a session's engines share them.
    pub(crate) fn setup(&self) -> Arc<FontSetup> {
        Arc::clone(&self.inner)
    }
}

#[pymethods]
impl PyWordFonts {
    /// `folders`: `(location, path)` pairs, `location` `"bundle"` for Word's own bundle,
    /// `"application"` for a folder the application named, else `"folder"`; `substitutes`: face
    /// (lowercased) -> the face used in its place.
    ///
    /// # Errors
    /// `ValueError` where the font bundle is missing or is not the ooxml-fonts release this
    /// build is pinned to (its Office tables measure what no face here holds).
    #[new]
    #[pyo3(signature = (folders, *, substitutes = None, recorded_faces = true, fallbacks = true))]
    fn new(
        py: Python<'_>,
        folders: Vec<(String, String)>,
        substitutes: Option<Vec<(String, String)>>,
        recorded_faces: bool,
        fallbacks: bool,
    ) -> PyResult<Self> {
        let folders: Vec<Folder> = folders
            .into_iter()
            .map(|(location, path)| Folder {
                location: match location.as_str() {
                    "bundle" => Location::WordBundle,
                    "application" => Location::Application,
                    _ => Location::Folder,
                },
                path,
            })
            .collect();
        let options = WordFontOptions {
            substitutes: substitutes.unwrap_or_else(|| WordFontOptions::default().substitutes),
            recorded_faces,
            fallbacks,
        };
        let office = crate::host::office_tables(py)?;
        let inner = py.detach(|| Arc::new(FontSetup::new(Arc::new(DiskFonts), &folders, options, office)));
        tell(py, inner.application().map(AsRef::as_ref))?;
        Ok(Self { inner })
    }

    /// The file of the installed face `family` is laid out with in a style (the style asked
    /// for, else bold, else regular), or `None` where no folder holds one: a substitute or a
    /// recorded face does not count.
    #[pyo3(signature = (family, bold = false, italic = false))]
    fn face(&self, family: &str, bold: bool, italic: bool) -> Option<String> {
        self.inner.installed(family, bold, italic).map(str::to_owned)
    }

    /// Word's faces (lowercased) and the open faces measured to their metrics, laid out in
    /// their place where they are absent: what `substitutes` holds when it is not given.
    #[staticmethod]
    fn default_substitutes() -> Vec<(&'static str, &'static str)> {
        WORD_SUBSTITUTES.to_vec()
    }
}

/// What was said of an application's fonts already, each once per process.
static TOLD: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
/// Python's `logging.INFO`.
const INFO: u8 = 20;

/// Say on the `ooxml_core.fonts` logger, each once per process, which files of an application's
/// folders cannot be used (warnings), and which of its faces are used in place of the font
/// package's or an Office table, with their files and versions (information). `None`: it named no
/// folder.
pub(crate) fn tell(py: Python<'_>, folders: Option<&FolderTables>) -> PyResult<()> {
    let Some(folders) = folders else {
        return Ok(());
    };
    let new = |line: &String| TOLD.lock().unwrap_or_else(PoisonError::into_inner).insert(line.clone());
    let logger = py.import("logging")?.call_method1("getLogger", ("ooxml_core.fonts",))?;
    for file in folders.unusable().into_iter().filter(new) {
        let line = format!(
            "the application's font file {file} cannot be used: it is damaged, cut short or no font. \
             Its faces are left out; the font package's, or an installed copy, are used where there are any"
        );
        logger.call_method1("warning", ("%s", line))?;
    }
    if logger.call_method1("isEnabledFor", (INFO,))?.extract::<bool>()? {
        for line in folders.said().into_iter().filter(new) {
            logger.call_method1("info", ("%s", line))?;
        }
    }
    Ok(())
}

/// The process's folder walks: every lookup of the machine's folders reuses them while no
/// folder changed (`refresh_font_dirs` forgets them).
static WALKS: LazyLock<FolderWalks> = LazyLock::new(FolderWalks::new);

/// The paths checked for a slow file system already, each warned about once per process.
static SLOW: LazyLock<SlowChecks> = LazyLock::new(SlowChecks::new);

/// This process's mount table (Linux's `/proc/self/mountinfo`; none elsewhere or unreadable).
fn mount_table() -> &'static [Mount] {
    static TABLE: OnceLock<Vec<Mount>> = OnceLock::new();
    TABLE.get_or_init(|| {
        if cfg!(target_os = "linux") {
            std::fs::read_to_string("/proc/self/mountinfo")
                .map(|text| mounts(&text))
                .unwrap_or_default()
        } else {
            Vec::new()
        }
    })
}

/// What the folder policy reads of this machine: its platform and this process's environment.
fn machine() -> Machine {
    let platform = if cfg!(target_os = "macos") {
        Platform::MacOs
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Other
    };
    let home = if platform == Platform::Windows {
        "USERPROFILE"
    } else {
        "HOME"
    };
    Machine {
        platform,
        home: std::env::var(home).unwrap_or_default(),
        windir: std::env::var("WINDIR").ok(),
        font_dirs: std::env::var(ooxml_fonts::FONT_DIRS_ENV).ok(),
    }
}

/// The warnings for `paths` as `what` not said before, said on the `ooxml_core.fonts` logger.
fn warn_if_slow(py: Python<'_>, what: &str, paths: &[String]) -> PyResult<()> {
    let resolve = |path: &str| {
        Some(std::fs::canonicalize(path).map_or_else(|_| path.to_owned(), |p| p.to_string_lossy().into_owned()))
    };
    let warned = SLOW.check(what, paths, mount_table(), resolve);
    if warned.is_empty() {
        return Ok(());
    }
    let logger = py.import("logging")?.call_method1("getLogger", ("ooxml_core.fonts",))?;
    for message in warned {
        logger.call_method1("warning", ("%s", message))?;
    }
    Ok(())
}

/// Where this module and the font bundle are installed, checked once per process.
fn check_package(py: Python<'_>) -> PyResult<()> {
    let module = py.import("ooxml_core")?;
    let file: Option<PathBuf> = module.getattr("__file__").ok().and_then(|f| f.extract().ok());
    if let Some(folder) = file.as_deref().and_then(std::path::Path::parent) {
        warn_if_slow(py, "package", &[folder.to_string_lossy().into_owned()])?;
    }
    let bundle: Option<String> = module.getattr("FONT_BUNDLE").ok().and_then(|b| b.extract().ok());
    if let Some(bundle) = bundle {
        warn_if_slow(py, "font bundle", &[bundle])?;
    }
    Ok(())
}

/// `font_dirs` as given: `None` (not given), one path, or a sequence of them.
fn given_dirs(font_dirs: Option<&Bound<'_, PyAny>>) -> PyResult<Option<Vec<String>>> {
    let Some(given) = font_dirs.filter(|given| !given.is_none()) else {
        return Ok(None);
    };
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    if let Ok(one) = given.extract::<PathBuf>() {
        return Ok(Some(vec![text(one)]));
    }
    let many: Vec<PathBuf> = given.extract()?;
    Ok(Some(many.into_iter().map(text).collect()))
}

/// The application's own folders for `font_dirs` (`machine.user_font_dirs`), checked for a
/// slow file system.
fn own_dirs(py: Python<'_>, font_dirs: Option<&Bound<'_, PyAny>>) -> PyResult<Vec<String>> {
    let found = machine().user_font_dirs(given_dirs(font_dirs)?.as_deref());
    check_package(py)?;
    warn_if_slow(py, "font folder", &found)?;
    Ok(found)
}

/// An application's own font folders, as strings: `font_dirs` when it is given (a path, or a
/// sequence of them; an empty one is "none" and the environment is not read), else
/// `OOXML_FONT_DIRS` (`os.pathsep` separated); `~` expanded. The first time a folder, this
/// module or the font bundle is on a slow file system (WSL's Windows drives, a network file
/// system), a warning on the `ooxml_core.fonts` logger says so and what to do.
#[pyfunction]
#[pyo3(signature = (font_dirs = None))]
pub fn user_font_dirs(py: Python<'_>, font_dirs: Option<&Bound<'_, PyAny>>) -> PyResult<Vec<String>> {
    own_dirs(py, font_dirs)
}

/// Every folder Word's layout finds faces in on this machine, in Word's order, as
/// `(location, path)` pairs -- what `WordFonts` takes: the application's own
/// (`user_font_dirs(font_dirs)`) with the folders under them, as `"application"`, then the
/// operating system's folders (macOS: its four, then Word's bundle as `"bundle"`, then Office's
/// cloud-font families; elsewhere the usual folders with the folders under them). The walks are
/// kept while no folder changed.
#[pyfunction]
#[pyo3(signature = (font_dirs = None))]
pub fn word_font_folders(py: Python<'_>, font_dirs: Option<&Bound<'_, PyAny>>) -> PyResult<Vec<(String, String)>> {
    let own = own_dirs(py, font_dirs)?;
    let places = machine().word_places();
    let folders = py.detach(|| WALKS.word_folders(&DiskFonts, &places, &own));
    Ok(folders
        .into_iter()
        .map(|folder| {
            let location = match folder.location {
                Location::WordBundle => "bundle",
                Location::Application => "application",
                Location::Folder => "folder",
            };
            (location.to_owned(), folder.path)
        })
        .collect())
}

/// Forget every kept folder walk, so the next lookup reads the folders afresh: for what a
/// folder's time does not show (a font file rewritten in place, a coarse clock).
#[pyfunction]
pub fn refresh_font_dirs() {
    WALKS.forget();
}
