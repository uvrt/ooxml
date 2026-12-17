//! Owns: what a host's decks draw and measure with ([`DeckFonts`]), read from the folders a
//! host is handed ([`DeckFontDirs`]), and the cache that lets every host of a process with the
//! same folders share one reading of them ([`DeckFontCache`]): bounded by the font bytes it
//! holds, the least recently asked set dropped first, the newest always kept.
//!
//! Must not: be a process-wide static (an embedder holds its cache and hands it to each
//! [`crate::HostBuilder`]), or hold a set a host still uses alive past its bound (dropping one
//! only stops the cache keeping it: the hosts holding it keep theirs).

use ooxml_fonts::{FolderTables, FontBundle};
use ooxml_slides_render::SlideRaster;
use ooxml_word_pages::DiskFonts;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

/// The font bytes a [`DeckFontCache`] keeps by default: 128 MiB, room for about six sets of
/// folders with the font bundle (its files 22 MB, which each set holds whole). Measured
/// (lane p5-g3, release, a Mac with the files in the page cache): a set of the bundle costs
/// 21 MB of resident memory and 13-16 ms to read again, so a set dropped and asked again costs
/// little. A process with one set of folders (a toolbox's usual) reads them once at any bound.
pub const DECK_FONT_CACHE_BYTES: usize = 128 << 20;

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
    /// What they draw with ([`SlideRaster::folders`]): the application's folders, then the
    /// bundle's; no system font.
    pub raster: Arc<SlideRaster>,
    /// The application's folders' measure tables (`None`: no folder): 0.1 measured with them,
    /// not with the bundle's or the system's faces.
    pub folders: Option<Arc<FolderTables>>,
}

impl DeckFonts {
    /// The fonts of `dirs`, read from disk: every font file of the folders held in memory.
    #[must_use]
    pub fn read(dirs: &DeckFontDirs) -> DeckFonts {
        let drawn: Vec<PathBuf> = dirs
            .own
            .iter()
            .cloned()
            .chain([PathBuf::from(dirs.bundle.folder())])
            .collect();
        let roots: Vec<String> = dirs.own.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        DeckFonts {
            raster: Arc::new(SlideRaster::folders(&drawn, false)),
            folders: (!roots.is_empty()).then(|| Arc::new(FolderTables::application(Arc::new(DiskFonts), &roots))),
        }
    }

    /// The font bytes it holds in memory ([`SlideRaster::font_bytes`]).
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.raster.font_bytes()
    }
}

impl std::fmt::Debug for DeckFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeckFonts")
            .field("bytes", &self.bytes())
            .field("folders", &self.folders.is_some())
            .finish_non_exhaustive()
    }
}

/// What a [`DeckFontCache`] has done: its answers from what it kept, its readings, the sets
/// it dropped to stay within its bound, and what it keeps now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeckFontCounts {
    /// Asks answered with a set it kept.
    pub hits: u64,
    /// Asks it read the folders for.
    pub misses: u64,
    /// Sets it dropped to stay within its bound.
    pub evicted: u64,
    /// The sets it keeps.
    pub entries: usize,
    /// Their font bytes.
    pub bytes: usize,
}

/// The [`DeckFonts`] of each set of folders a process's hosts were handed, read once while
/// kept: at most `bound` font bytes, the least recently asked set dropped first, the newest
/// kept whatever its size. One reading at a time (a second host asking for the same folders
/// waits for the first's rather than reading them again).
#[derive(Debug)]
pub struct DeckFontCache {
    bound: usize,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// The sets kept, each with the tick it was last asked at.
    kept: Vec<Kept>,
    tick: u64,
    counts: DeckFontCounts,
}

#[derive(Debug)]
struct Kept {
    dirs: DeckFontDirs,
    fonts: DeckFonts,
    bytes: usize,
    asked: u64,
}

impl Default for DeckFontCache {
    fn default() -> Self {
        DeckFontCache::new(DECK_FONT_CACHE_BYTES)
    }
}

impl DeckFontCache {
    /// A cache keeping at most `bound` font bytes ([`DECK_FONT_CACHE_BYTES`] by default).
    #[must_use]
    pub fn new(bound: usize) -> DeckFontCache {
        DeckFontCache {
            bound,
            state: Mutex::new(State::default()),
        }
    }

    /// The fonts of `dirs`: the set kept, else read ([`DeckFonts::read`]) and kept, the least
    /// recently asked others dropped while the kept bytes pass the bound.
    pub fn fonts(&self, dirs: &DeckFontDirs) -> DeckFonts {
        self.fonts_with(dirs, DeckFonts::read)
    }

    fn fonts_with(&self, dirs: &DeckFontDirs, read: impl FnOnce(&DeckFontDirs) -> DeckFonts) -> DeckFonts {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.tick += 1;
        let tick = state.tick;
        if let Some(kept) = state.kept.iter_mut().find(|k| k.dirs == *dirs) {
            kept.asked = tick;
            let fonts = kept.fonts.clone();
            state.counts.hits += 1;
            return fonts;
        }
        let fonts = read(dirs);
        let bytes = fonts.bytes();
        state.counts.misses += 1;
        state.counts.bytes += bytes;
        state.kept.push(Kept {
            dirs: dirs.clone(),
            fonts: fonts.clone(),
            bytes,
            asked: tick,
        });
        while state.counts.bytes > self.bound && state.kept.len() > 1 {
            let Some(oldest) = state
                .kept
                .iter()
                .enumerate()
                .min_by_key(|(_, k)| k.asked)
                .map(|(at, _)| at)
            else {
                break;
            };
            let dropped = state.kept.swap_remove(oldest);
            state.counts.bytes -= dropped.bytes;
            state.counts.evicted += 1;
        }
        state.counts.entries = state.kept.len();
        fonts
    }

    /// What it has done, and what it keeps.
    #[must_use]
    pub fn counts(&self) -> DeckFontCounts {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).counts
    }

    /// The bound it keeps within, in font bytes.
    #[must_use]
    pub fn bound(&self) -> usize {
        self.bound
    }
}

#[cfg(test)]
mod tests {
    use super::{DeckFontCache, DeckFontDirs, DeckFonts};
    use ooxml_fonts::{bundle_pin, FontBundle};
    use ooxml_word_pages::DiskFonts;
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

    fn size(face: &str) -> usize {
        usize::try_from(std::fs::metadata(bundled(face)).unwrap().len()).unwrap()
    }

    #[test]
    fn a_folder_set_is_read_once_and_its_bytes_counted() {
        let dir = folder("Caladea-Regular.ttf");
        let cache = DeckFontCache::default();
        let first = cache.fonts(&own(&dir));
        let again = cache.fonts(&own(&dir));
        assert!(Arc::ptr_eq(&first.raster, &again.raster));
        assert!(first.folders.is_some());
        assert_eq!(first.bytes(), size("Caladea-Regular.ttf") + bundle_bytes());
        let counts = cache.counts();
        assert_eq!(
            (counts.hits, counts.misses, counts.evicted, counts.entries),
            (1, 1, 0, 1)
        );
        assert_eq!(counts.bytes, size("Caladea-Regular.ttf") + bundle_bytes());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_least_recently_asked_set_is_dropped_past_the_bound_and_its_holders_keep_it() {
        let faces = ["Caladea-Regular.ttf", "Caladea-Bold.ttf", "Caladea-Italic.ttf"];
        let dirs: Vec<PathBuf> = faces.iter().map(|f| folder(f)).collect();
        // room for two of the three, each with the bundle
        let cache = DeckFontCache::new(size(faces[0]) + size(faces[1]) + size(faces[2]) / 2 + 2 * bundle_bytes());
        let a = cache.fonts(&own(&dirs[0]));
        cache.fonts(&own(&dirs[1]));
        cache.fonts(&own(&dirs[0])); // a asked again: b is now the least recent
        cache.fonts(&own(&dirs[2]));
        let counts = cache.counts();
        assert_eq!((counts.misses, counts.evicted, counts.entries), (3, 1, 2));
        assert_eq!(counts.bytes, size(faces[0]) + size(faces[2]) + 2 * bundle_bytes());
        // a kept: a hit; b dropped: read again
        let again = cache.fonts(&own(&dirs[0]));
        assert!(Arc::ptr_eq(&a.raster, &again.raster));
        assert_eq!(cache.counts().hits, 2);
        cache.fonts(&own(&dirs[1]));
        assert_eq!(cache.counts().misses, 4);
        // the set dropped stays whole for a host still holding it
        assert_eq!(a.bytes(), size(faces[0]) + bundle_bytes());
        for dir in dirs {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn the_newest_set_is_kept_however_large() {
        let dir = folder("Caladea-Regular.ttf");
        let cache = DeckFontCache::new(1);
        let first = cache.fonts(&own(&dir));
        let again = cache.fonts(&own(&dir));
        assert!(Arc::ptr_eq(&first.raster, &again.raster));
        let counts = cache.counts();
        assert_eq!((counts.hits, counts.misses, counts.entries), (1, 1, 1));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_bundle_alone_is_drawn_with_and_not_measured_with() {
        let dirs = DeckFontDirs {
            own: Vec::new(),
            bundle: bundle(),
        };
        let cache = DeckFontCache::default();
        let read = std::cell::Cell::new(0);
        let fonts = cache.fonts_with(&dirs, |dirs| {
            read.set(read.get() + 1);
            DeckFonts::read(dirs)
        });
        assert!(fonts.folders.is_none());
        assert_eq!(fonts.bytes(), bundle_bytes());
        assert_eq!(read.get(), 1);
    }
}
