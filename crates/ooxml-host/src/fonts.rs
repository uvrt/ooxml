//! Owns: what a host's decks draw and measure with ([`DeckFonts`]), read from the folders a
//! host is handed ([`DeckFontDirs`]), and the registry that lets every host of a process with
//! the same folders share one reading of them while any of them lives ([`DeckFontCache`]):
//! it keeps weak references only, so the fonts go with the last host holding them.
//!
//! Must not: keep fonts alive itself (round 70, A1: a cache is owned by a host or session;
//! a process-wide static holds counters or weak references only), or read a set again while
//! a host still holds it.

use ooxml_fonts::{FolderTables, FontBundle, OfficeTables};
use ooxml_raster::DiskFonts;
use ooxml_slides_render::RasterFonts;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// The folders a host's decks draw and measure with: the application's own (`deck_font_dirs`:
/// `font_dirs`, else `OOXML_FONT_DIRS`), and the font bundle, required and opened already
/// (its files the ones this build is pinned to: [`FontBundle::open`]). No system font is drawn
/// with.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeckFontDirs {
    /// The application's folders, in order.
    pub own: Vec<PathBuf>,
    /// The font bundle.
    pub bundle: FontBundle,
}

/// What a host's decks draw and measure with, read from one [`DeckFontDirs`].
#[derive(Clone)]
pub struct DeckFonts {
    /// What they draw with: the application's faces, then the bundle's others
    /// ([`RasterFonts::merged`]); no system font. Each host draws with its own raster made of
    /// them (`SlideRaster::with_fonts`), its picture caches its own.
    pub raster: Arc<RasterFonts>,
    /// What they measure with: the same faces, then the tables measured from Office
    /// ([`OfficeTables::with_application`]).
    pub office: Arc<OfficeTables>,
}

impl DeckFonts {
    /// The fonts of `dirs`, read from disk: every font file of the folders held in memory.
    /// `office` holds the bundle of `dirs`.
    #[must_use]
    pub fn read(dirs: &DeckFontDirs, office: &Arc<OfficeTables>) -> DeckFonts {
        if dirs.own.is_empty() {
            let bundle = PathBuf::from(dirs.bundle.folder());
            return DeckFonts {
                raster: Arc::new(RasterFonts::folders(&[bundle], false)),
                office: Arc::clone(office),
            };
        }
        let roots: Vec<String> = dirs.own.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let folders = office.application(FolderTables::application(Arc::new(DiskFonts), &roots));
        DeckFonts {
            raster: Arc::new(RasterFonts::merged(&folders.drawn())),
            office: Arc::new(office.with_application(folders)),
        }
    }

    /// The font bytes it holds in memory ([`RasterFonts::font_bytes`]).
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.raster.font_bytes()
    }
}

impl std::fmt::Debug for DeckFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckFonts")
            .field("bytes", &self.bytes())
            .field("folders", &self.office.folders().is_some())
            .finish_non_exhaustive()
    }
}

/// What a [`DeckFontCache`] has done: its answers from a set a host still held, its readings,
/// and the sets alive now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeckFontCounts {
    /// Asks answered with a set a host still held.
    pub hits: u64,
    /// Asks it read the folders for.
    pub misses: u64,
    /// The sets some host still holds.
    pub entries: usize,
}

/// The [`DeckFonts`] of each set of folders a process's hosts were handed, as weak references:
/// a set is read once while any host holds it, and goes with the last of them. One reading at
/// a time (a second host asking for the same folders waits for the first's rather than
/// reading them again). It holds no bytes, so it may be a process-wide static.
#[derive(Debug, Default)]
pub struct DeckFontCache {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    kept: Vec<Kept>,
    hits: u64,
    misses: u64,
}

#[derive(Debug)]
struct Kept {
    dirs: DeckFontDirs,
    raster: Weak<RasterFonts>,
    folders: Option<Weak<FolderTables>>,
}

impl Kept {
    /// Its fonts with `office`, where a host still holds them.
    fn alive(&self, office: &Arc<OfficeTables>) -> Option<DeckFonts> {
        let raster = self.raster.upgrade()?;
        let office = match &self.folders {
            Some(folders) => Arc::new(office.with_application(folders.upgrade()?)),
            None => Arc::clone(office),
        };
        Some(DeckFonts { raster, office })
    }
}

impl DeckFontCache {
    /// A cache with no set yet.
    #[must_use]
    pub fn new() -> DeckFontCache {
        DeckFontCache::default()
    }

    /// The fonts of `dirs`, measured with after `office`'s bundle, the one of `dirs`: the set a
    /// host still holds, else read ([`DeckFonts::read`]); the sets no host holds any more
    /// forgotten.
    pub fn fonts(&self, dirs: &DeckFontDirs, office: &Arc<OfficeTables>) -> DeckFonts {
        self.fonts_with(dirs, office, DeckFonts::read)
    }

    /// The application's folders of `dirs`, where a host holds them.
    #[must_use]
    pub fn held(&self, dirs: &DeckFontDirs) -> Option<Arc<FolderTables>> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = state.kept.iter().find(|k| k.dirs == *dirs)?;
        kept.folders.as_ref()?.upgrade()
    }

    fn fonts_with(
        &self,
        dirs: &DeckFontDirs,
        office: &Arc<OfficeTables>,
        read: impl FnOnce(&DeckFontDirs, &Arc<OfficeTables>) -> DeckFonts,
    ) -> DeckFonts {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.kept.retain(|k| k.raster.strong_count() > 0);
        if let Some(fonts) = state
            .kept
            .iter()
            .find(|k| k.dirs == *dirs)
            .and_then(|k| k.alive(office))
        {
            state.hits += 1;
            return fonts;
        }
        state.kept.retain(|k| k.dirs != *dirs);
        let fonts = read(dirs, office);
        state.misses += 1;
        state.kept.push(Kept {
            dirs: dirs.clone(),
            raster: Arc::downgrade(&fonts.raster),
            folders: fonts.office.folders().map(Arc::downgrade),
        });
        fonts
    }

    /// What it has done, and the sets alive now.
    #[must_use]
    pub fn counts(&self) -> DeckFontCounts {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        DeckFontCounts {
            hits: state.hits,
            misses: state.misses,
            entries: state.kept.iter().filter(|k| k.raster.strong_count() > 0).count(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DeckFontCache, DeckFontDirs, DeckFonts};
    use ooxml_fonts::testing::{font_folder, repo_office, MadeCut};
    use ooxml_fonts::{bundle_pin, FontBundle};
    use ooxml_raster::DiskFonts;
    use ooxml_slides_render::SlideRaster;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, OnceLock};

    fn files() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files")
    }

    fn bundled(name: &str) -> PathBuf {
        files().join(name)
    }

    /// The repository's bundle, opened once.
    fn bundle() -> FontBundle {
        static OPENED: OnceLock<FontBundle> = OnceLock::new();
        OPENED
            .get_or_init(|| FontBundle::open(&DiskFonts, &files().to_string_lossy()).unwrap())
            .clone()
    }

    /// The bundle's font bytes, which every set holds whole.
    fn bundle_bytes() -> usize {
        bundle_pin()
            .files
            .iter()
            .map(|f| usize::try_from(f.size).unwrap())
            .sum()
    }

    /// A made-up application folder holding one copy of the bundle's `face`.
    fn folder(face: &str) -> PathBuf {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let at = MADE.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ooxml-host-fonts-{}-{at}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(bundled(face), dir.join(face)).unwrap();
        dir
    }

    fn own(dir: &Path) -> DeckFontDirs {
        DeckFontDirs {
            own: vec![dir.to_path_buf()],
            bundle: bundle(),
        }
    }

    fn size_in(dir: &Path, face: &str) -> usize {
        usize::try_from(std::fs::metadata(dir.join(face)).unwrap().len()).unwrap()
    }

    fn size(face: &str) -> usize {
        size_in(&files(), face)
    }

    #[test]
    fn a_folder_set_is_read_once_while_a_host_holds_it() {
        let dir = folder("Caladea-Regular.ttf");
        let cache = DeckFontCache::new();
        let first = cache.fonts(&own(&dir), repo_office());
        let again = cache.fonts(&own(&dir), repo_office());
        assert!(Arc::ptr_eq(&first.raster, &again.raster));
        assert!(first.office.folders().is_some() && first.office == again.office);
        assert!(Arc::ptr_eq(
            &cache.held(&own(&dir)).unwrap(),
            first.office.folders().unwrap()
        ));
        // the application's copy is held in the place of the bundle's
        assert_eq!(first.bytes(), bundle_bytes());
        assert_eq!(size("Caladea-Regular.ttf"), size_in(&dir, "Caladea-Regular.ttf"));
        let counts = cache.counts();
        assert_eq!((counts.hits, counts.misses, counts.entries), (1, 1, 1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// An application's own copy of a face the bundle has -- here made half as wide -- draws the
    /// text, as it measures it (decision application-fonts-first-2026-12-29).
    #[test]
    fn an_applications_copy_of_a_face_draws_before_the_bundles() {
        let cut = MadeCut {
            from: "OpenSans-Regular.ttf",
            names: ("Open Sans", "Regular"),
            weight: 400,
            advances: 500,
        };
        let theirs = PathBuf::from(font_folder("host-order", &[("OpenSans-Regular.ttf", cut.file())]));
        let empty = PathBuf::from(font_folder("host-empty", &[]));
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="40"><text x="5" y="30" font-size="24" font-family="Open Sans">Harbour</text></svg>"#;
        let drawn = |dirs: &DeckFontDirs| {
            let fonts = SlideRaster::with_fonts(DeckFonts::read(dirs, repo_office()).raster, 0);
            let drawn = ooxml_raster::rasterise(svg, fonts.fonts(), &ooxml_raster::RasterOptions::default());
            drawn.unwrap().premultiplied().to_vec()
        };
        let folder_alone = SlideRaster::folders(std::slice::from_ref(&theirs), false);
        let alone = ooxml_raster::rasterise(svg, folder_alone.fonts(), &ooxml_raster::RasterOptions::default());
        assert_eq!(drawn(&own(&theirs)), alone.unwrap().premultiplied());
        assert!(drawn(&own(&theirs)) != drawn(&own(&empty)), "the copies differ");
    }

    #[test]
    fn a_set_no_host_holds_goes_and_is_read_again() {
        let dirs: Vec<PathBuf> = ["Caladea-Bold.ttf", "Caladea-Italic.ttf"]
            .iter()
            .map(|f| folder(f))
            .collect();
        let cache = DeckFontCache::new();
        let a = cache.fonts(&own(&dirs[0]), repo_office());
        let b = cache.fonts(&own(&dirs[1]), repo_office());
        assert_eq!(cache.counts().entries, 2);
        let weak = Arc::downgrade(&b.raster);
        drop(b);
        // the cache kept no strong reference: the set went with its last holder
        assert!(weak.upgrade().is_none());
        assert_eq!(cache.counts().entries, 1);
        let again = cache.fonts(&own(&dirs[1]), repo_office());
        assert_eq!((cache.counts().misses, cache.counts().hits), (3, 0));
        // one still held is shared
        assert!(Arc::ptr_eq(
            &cache.fonts(&own(&dirs[0]), repo_office()).raster,
            &a.raster
        ));
        assert_eq!(cache.counts().hits, 1);
        drop((a, again));
        assert_eq!(cache.counts().entries, 0);
        for dir in dirs {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn the_bundle_alone_is_drawn_with_and_not_measured_with() {
        let dirs = DeckFontDirs {
            own: Vec::new(),
            bundle: bundle(),
        };
        let cache = DeckFontCache::new();
        let read = std::cell::Cell::new(0);
        let fonts = cache.fonts_with(&dirs, repo_office(), |dirs, office| {
            read.set(read.get() + 1);
            DeckFonts::read(dirs, office)
        });
        assert!(fonts.office.folders().is_none());
        assert_eq!(fonts.bytes(), bundle_bytes());
        assert_eq!(read.get(), 1);
    }
}
