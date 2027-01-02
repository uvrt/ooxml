//! Owns: the repository's font bundle opened as [`OfficeTables`], for tests, harnesses and fuzz
//! targets built from this checkout (feature `testing`): [`repo_office_tables`] (and
//! [`repo_office`], borrowed for the process; [`repo_office_with`]: with an application's font
//! folders), over a plain
//! file-system store of its own ([`RepoDisk`]: a test adapter of the [`FontStore`] port); and
//! made-up cuts of the bundle's faces, for a test's font folder ([`MadeCut`]), and faces whose every
//! letter is one box, told apart in a picture by its height ([`BoxFace`]).
//!
//! Must not: be compiled into a release build (only the `testing` feature brings it), or open a
//! folder other than the repository's bundle.

use crate::folders::FolderTables;
use crate::names::name_records;
use crate::relabel::{read_tables, write_sfnt};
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

/// [`repo_office_tables`] with the application's font folders `roots` before the bundle.
#[must_use]
pub fn repo_office_with(roots: &[String]) -> Arc<OfficeTables> {
    let office = repo_office();
    let own = FolderTables::application(Arc::new(RepoDisk), roots);
    Arc::new(office.with_application(office.application(own)))
}

/// [`repo_office_tables`] of an application whose own folder holds the bundle's Open Sans files: 3.003 by
/// its own numbers on a slide too, as the Mac that the older observations are from had it installed.
#[must_use]
#[allow(clippy::unwrap_used)] // a test's files, or no test
pub fn office_with_own_open_sans() -> Arc<OfficeTables> {
    static OPENED: OnceLock<Arc<OfficeTables>> = OnceLock::new();
    let opened = OPENED.get_or_init(|| {
        let names = ["Light", "Regular", "SemiBold", "Bold"].into_iter().flat_map(|cut| {
            [
                cut.to_owned(),
                format!("{cut}Italic").replace("RegularItalic", "Italic"),
            ]
        });
        let files: Vec<(String, Vec<u8>)> = names
            .map(|cut| {
                let name = format!("OpenSans-{cut}.ttf");
                let data = std::fs::read(std::path::Path::new(REPO_BUNDLE).join(&name)).unwrap();
                (name, data)
            })
            .collect();
        let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, f)| (n.as_str(), f.clone())).collect();
        repo_office_with(&[font_folder("own-open-sans", &files)])
    });
    Arc::clone(opened)
}

/// A made-up cut: one of the bundle's files under other names, at another weight class, its
/// advances scaled (so that a test can tell which file measured or drew a text).
#[derive(Debug, Clone, Copy)]
pub struct MadeCut<'a> {
    /// The bundle's file it is made from.
    pub from: &'a str,
    /// Its typographic family (name ID 16) and subfamily (17); name ID 1 is both, an italic
    /// cut's ("Light Italic") that of its upright.
    pub names: (&'a str, &'a str),
    /// Its `OS/2` weight class.
    pub weight: u16,
    /// Its advances, in thousandths of the file's.
    pub advances: u32,
}

impl MadeCut<'_> {
    /// The cut's file.
    ///
    /// # Panics
    /// Where the bundle's file cannot be read.
    #[must_use]
    #[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test's file, or no test
    pub fn file(&self) -> Vec<u8> {
        let data = std::fs::read(std::path::Path::new(REPO_BUNDLE).join(self.from)).unwrap();
        let mut tables = read_tables(&data).unwrap();
        let metrics = tables.iter().find(|(tag, _)| tag == b"hhea").unwrap().1[34..36].to_vec();
        let metrics = usize::from(u16::from_be_bytes([metrics[0], metrics[1]]));
        for (tag, bytes) in &mut tables {
            match &*tag {
                b"name" => *bytes = self.name_table(bytes),
                b"OS/2" => bytes[4..6].copy_from_slice(&self.weight.to_be_bytes()),
                b"hmtx" => {
                    for at in (0..metrics).map(|i| 4 * i) {
                        let own = u32::from(u16::from_be_bytes([bytes[at], bytes[at + 1]]));
                        let scaled = u16::try_from((own * self.advances + 500) / 1000).unwrap();
                        bytes[at..at + 2].copy_from_slice(&scaled.to_be_bytes());
                    }
                }
                _ => {}
            }
        }
        write_sfnt(tables)
    }

    /// The names of `old` that are neither the family's nor the cut's, and this cut's.
    fn name_table(&self, old: &[u8]) -> Vec<u8> {
        let (family, sub) = self.names;
        let full = format!("{family} {sub}");
        let postscript = full
            .replacen(&format!(" {sub}"), &format!("-{sub}"), 1)
            .replace(' ', "");
        let (legacy, style) = match full.strip_suffix(" Italic") {
            Some(upright) => (upright, "Italic"),
            None => (full.as_str(), "Regular"),
        };
        let own = [
            (1, legacy),
            (2, style),
            (4, &full),
            (6, &postscript),
            (16, family),
            (17, sub),
        ];
        let mut records: Vec<(u16, String)> = own.into_iter().map(|(id, name)| (id, name.to_owned())).collect();
        let kept = name_records(old)
            .into_iter()
            .filter(|r| r.platform == 3 && r.name_id > 25);
        records.extend(kept.map(|r| (r.name_id, r.text)));
        name_table(&records)
    }
}

/// A `name` table of `records`, English for Windows.
fn name_table(records: &[(u16, String)]) -> Vec<u8> {
    let word = |v: usize| u16::try_from(v).unwrap_or(0).to_be_bytes();
    let (mut out, mut strings) = (Vec::new(), Vec::new());
    out.extend([word(0), word(records.len()), word(6 + 12 * records.len())].concat());
    for (id, text) in records {
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let fields = [3, 1, 0x409, usize::from(*id), bytes.len(), strings.len()];
        out.extend(fields.map(word).concat());
        strings.extend(bytes);
    }
    out.extend(strings);
    out
}

/// A made-up face every letter of which is one box on the baseline, 2048 units an em.
#[derive(Debug, Clone, Copy)]
pub struct BoxFace<'a> {
    /// Its family (name ID 1): a regular's of that name.
    pub family: &'a str,
    /// Its typographic family and subfamily (name IDs 16 and 17), where it says them.
    pub typographic: Option<(&'a str, &'a str)>,
    /// Its `OS/2` weight and width class.
    pub class: (u16, u16),
    /// The box's height.
    pub height: i16,
    /// Every character's advance; the box is 200 narrower, in its middle.
    pub advance: i16,
    /// What its `kern` table and its `GPOS` `kern` feature take off "AV".
    pub kern: Option<(i16, i16)>,
}

impl BoxFace<'_> {
    /// The face's file.
    ///
    /// # Panics
    /// Where the bundle's Open Sans, whose character map it has, cannot be read.
    #[must_use]
    #[allow(clippy::unwrap_used, clippy::indexing_slicing)] // a test's file, or no test
    pub fn file(&self) -> Vec<u8> {
        let data = std::fs::read(std::path::Path::new(REPO_BUNDLE).join("OpenSans-Regular.ttf")).unwrap();
        let mut tables = read_tables(&data).unwrap();
        let kept: [&[u8; 4]; 8] = [b"head", b"hhea", b"maxp", b"OS/2", b"hmtx", b"cmap", b"post", b"name"];
        tables.retain(|(tag, _)| kept.contains(&tag));
        let of = |tag: &[u8; 4]| &tables.iter().find(|(t, _)| t == tag).unwrap().1;
        let glyphs = usize::from(u16::from_be_bytes([of(b"maxp")[4], of(b"maxp")[5]]));
        let map = crate::cmap::read_cmap_ranked(of(b"cmap"));
        let glyph = |c: char| map[&u32::from(c)];
        let (space, pair) = (glyph(' ') as usize, [glyph('A'), glyph('V')]);
        let pair = pair.map(|g| i16::try_from(g).unwrap());
        let words = |words: &[i16]| -> Vec<u8> { words.iter().flat_map(|w| w.to_be_bytes()).collect() };
        // one contour of four points on the curve, each step two bytes
        let (left, wide, high) = (100, self.advance - 200, self.height);
        let mut drawn = words(&[1, left, 0, left + wide, high, 3, 0]);
        drawn.extend([1; 4]);
        drawn.extend(words(&[left, 0, wide, 0, 0, high, 0, -high]));
        let (mut glyf, mut loca) = (Vec::new(), 0_u32.to_be_bytes().to_vec());
        for number in 0..glyphs {
            if number != space {
                glyf.extend(&drawn);
            }
            loca.extend(u32::try_from(glyf.len()).unwrap().to_be_bytes());
        }
        let mut names = vec![
            (1, self.family.to_owned()),
            (2, "Regular".to_owned()),
            (4, self.family.to_owned()),
            (6, format!("{}-Regular", self.family.replace(' ', ""))),
        ];
        if let Some((family, sub)) = self.typographic {
            names.extend([(16, family.to_owned()), (17, sub.to_owned())]);
        }
        for (tag, bytes) in &mut tables {
            match &*tag {
                b"name" => *bytes = name_table(&names),
                b"head" => bytes[50..52].copy_from_slice(&[0, 1]),
                b"hhea" => bytes[34..36].copy_from_slice(&u16::try_from(glyphs).unwrap().to_be_bytes()),
                b"hmtx" => *bytes = words(&[self.advance, left]).repeat(glyphs),
                b"OS/2" => {
                    bytes[4..6].copy_from_slice(&self.class.0.to_be_bytes());
                    bytes[6..8].copy_from_slice(&self.class.1.to_be_bytes());
                }
                _ => {}
            }
        }
        tables.extend([(*b"glyf", glyf), (*b"loca", loca)]);
        if let Some((legacy, feature)) = self.kern {
            let [first, second] = pair;
            // one subtable of one pair
            let table = words(&[0, 1, 0, 20, 1, 1, 6, 0, 0, first, second, legacy]);
            tables.push((*b"kern", table));
            // every script's `kern` feature: one lookup of one pair
            let mut gpos = words(&[1, 0, 10, 30, 44, 1]);
            gpos.extend(b"DFLT");
            gpos.extend(words(&[8, 4, 0, 0, -1, 1, 0, 1]));
            gpos.extend(b"kern");
            gpos.extend(words(&[8, 0, 1, 0]));
            gpos.extend(words(&[1, 4, 2, 0, 1, 8]));
            gpos.extend(words(&[1, 12, 4, 0, 1, 18, 1, 1, first, 1, second, feature]));
            tables.push((*b"GPOS", gpos));
        }
        write_sfnt(tables)
    }
}

/// A fresh folder holding `files`, for a test's font folder.
///
/// # Panics
/// Where it cannot be written.
#[must_use]
#[allow(clippy::unwrap_used)] // a test's folder, or no test
pub fn font_folder(name: &str, files: &[(&str, Vec<u8>)]) -> String {
    let folder = std::env::temp_dir().join(format!("ooxml-fonts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    for (file, bytes) in files {
        std::fs::write(folder.join(file), bytes).unwrap();
    }
    folder.to_string_lossy().into_owned()
}
