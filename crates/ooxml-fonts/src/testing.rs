//! Owns: the repository's font bundle opened as [`OfficeTables`], for tests, harnesses and fuzz
//! targets built from this checkout (feature `testing`): [`repo_office_tables`] (and
//! [`repo_office`], borrowed for the process), over a plain
//! file-system store of its own ([`RepoDisk`]: a test adapter of the [`FontStore`] port).
//!
//! Must not: be compiled into a release build (only the `testing` feature brings it), or open a
//! folder other than the repository's bundle.

use crate::store::{FileStamp, FontFile, FontStore};
use crate::tables::OfficeTables;
use crate::FontError;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, OnceLock};

/// The repository's bundle: the ooxml-fonts distribution's files.
pub const REPO_BUNDLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../python/ooxml-fonts/src/ooxml_fonts/files"
);

/// Files read from the file system, for tests.
#[derive(Debug, Clone, Copy, Default)]
pub struct RepoDisk;

struct DiskFile(std::fs::File);

fn store_error(e: std::io::Error) -> FontError {
    FontError::Store(e.to_string())
}

impl FontFile for DiskFile {
    fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>, FontError> {
        let mut file = &self.0;
        file.seek(SeekFrom::Start(offset)).map_err(store_error)?;
        let mut out = Vec::new();
        file.take(len as u64).read_to_end(&mut out).map_err(store_error)?;
        Ok(out)
    }
}

impl FontStore for RepoDisk {
    fn entries(&self, folder: &str) -> Option<Vec<String>> {
        let listing = std::fs::read_dir(folder).ok()?;
        Some(listing.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect())
    }

    fn open(&self, path: &str) -> Result<Box<dyn FontFile + '_>, FontError> {
        Ok(Box::new(DiskFile(std::fs::File::open(path).map_err(store_error)?)))
    }

    fn read(&self, path: &str) -> Result<Arc<[u8]>, FontError> {
        std::fs::read(path).map(Arc::from).map_err(store_error)
    }

    fn stamp(&self, path: &str) -> Option<FileStamp> {
        let meta = std::fs::metadata(path).ok()?;
        Some(FileStamp {
            modified_ns: 0,
            size: meta.len(),
        })
    }
}

/// The repository's bundle as [`OfficeTables`], opened once per process.
///
/// # Panics
/// Where the repository's bundle is not the one this build is pinned to (a test cannot run
/// without it; the message says what differs).
#[must_use]
#[allow(clippy::panic)] // a harness without the bundle cannot measure; it says why
pub fn repo_office() -> &'static Arc<OfficeTables> {
    static OPENED: OnceLock<Arc<OfficeTables>> = OnceLock::new();
    OPENED.get_or_init(|| match OfficeTables::open(Arc::new(RepoDisk), REPO_BUNDLE) {
        Ok(tables) => Arc::new(tables),
        Err(e) => panic!("{e}"),
    })
}

/// [`repo_office`], a handle of its own.
///
/// # Panics
/// As [`repo_office`].
#[must_use]
pub fn repo_office_tables() -> Arc<OfficeTables> {
    Arc::clone(repo_office())
}
