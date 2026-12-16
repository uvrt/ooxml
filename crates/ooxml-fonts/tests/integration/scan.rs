//! The fonts epoch of a fixed folder, pinned: one scan shared by the layout catalogue and
//! the drawing index (`FontScan`) keys measures as a scan of each did. (The header summary
//! against the whole-file reader is `scan`'s unit test.) And a family's faces chosen by
//! weight where their names and style bits say the same style.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_fonts::{
    relabel, Catalogue, FileStamp, Folder, FontError, FontFile, FontStore, Location, WordFontOptions, WordFonts,
};
use std::collections::BTreeMap;
use std::sync::Arc;

const FILES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../python/ooxml-fonts/src/ooxml_fonts/files"
);

/// Files by path, with fixed stamps: an epoch that does not depend on the checkout.
#[derive(Default)]
struct Memory {
    files: BTreeMap<String, Arc<[u8]>>,
}

struct MemoryFile(Arc<[u8]>);

impl FontFile for MemoryFile {
    fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>, FontError> {
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(self.0.len());
        let end = start.saturating_add(len).min(self.0.len());
        Ok(self.0[start..end].to_vec())
    }
}

impl FontStore for Memory {
    fn entries(&self, folder: &str) -> Option<Vec<String>> {
        let prefix = format!("{folder}/");
        let names: Vec<String> = self
            .files
            .keys()
            .filter_map(|p| p.strip_prefix(&prefix))
            .filter(|rest| !rest.contains('/'))
            .map(str::to_owned)
            .collect();
        (!names.is_empty()).then_some(names)
    }
    fn open(&self, path: &str) -> Result<Box<dyn FontFile + '_>, FontError> {
        let data = self.files.get(path).ok_or_else(|| FontError::Store(path.to_owned()))?;
        Ok(Box::new(MemoryFile(Arc::clone(data))))
    }
    fn read(&self, path: &str) -> Result<Arc<[u8]>, FontError> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| FontError::Store(path.to_owned()))
    }
    fn stamp(&self, path: &str) -> Option<FileStamp> {
        let data = self.files.get(path)?;
        Some(FileStamp {
            modified_ns: 1_700_000_000_000_000_000 + data.len() as i128,
            size: data.len() as u64,
        })
    }
}

fn shipped() -> Vec<(String, Arc<[u8]>)> {
    let mut out: Vec<(String, Arc<[u8]>)> = std::fs::read_dir(FILES)
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| {
            let name = e.file_name().into_string().unwrap().to_lowercase();
            name.ends_with(".ttf") || name.ends_with(".otf") || name.ends_with(".ttc")
        })
        .map(|e| {
            (
                e.file_name().into_string().unwrap(),
                Arc::from(std::fs::read(e.path()).unwrap()),
            )
        })
        .collect();
    out.sort();
    out
}

/// The shipped faces split over a folder and a Word bundle, the bundle holding a copy of
/// one of them (so the two orders differ).
fn store() -> (Memory, Vec<Folder>) {
    let mut memory = Memory::default();
    for (name, data) in shipped() {
        if name.starts_with("Carlito") {
            memory.files.insert(format!("/bundle/{name}"), Arc::clone(&data));
        }
        memory.files.insert(format!("/fonts/{name}"), data);
    }
    let folders = vec![
        Folder {
            location: Location::Folder,
            path: "/fonts".into(),
        },
        Folder {
            location: Location::WordBundle,
            path: "/bundle".into(),
        },
        Folder {
            location: Location::Folder,
            path: "/missing".into(),
        },
    ];
    (memory, folders)
}

fn hex(digest: ooxml_base::Digest) -> String {
    digest.0.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn the_fonts_epoch_of_a_fixed_folder_is_pinned() {
    let (memory, folders) = store();
    let catalogue = Catalogue::scan(&memory, &folders);
    let bundle_first = [folders[1].clone(), folders[0].clone(), folders[2].clone()];
    let drawing = Catalogue::scan(&memory, &bundle_first);
    let store: Arc<dyn FontStore> = Arc::new(memory);
    let fonts = WordFonts::new(
        Arc::clone(&store),
        &folders,
        &[],
        Default::default(),
        WordFontOptions::default(),
    );
    assert_eq!(
        (hex(catalogue.epoch()), hex(drawing.epoch()), hex(fonts.epoch())),
        (
            "d517c3f454f356a93ee22410c65c58cd".to_owned(),
            "ddd31fe31f6eb2203ace4cf459a82739".to_owned(),
            "b6db63c6d2c116f22cd608009c14a95a".to_owned()
        )
    );
}

/// A shipped face relabelled as `family`'s regular face (its names and style bits), its
/// `OS/2` usWeightClass then set to `weight`: the bold instance of a variable font left with
/// the regular instance's names, as a benchmark's fonts folder has them (lane p5-w8).
fn named_regular(file: &str, family: &str, weight: u16) -> Arc<[u8]> {
    let mut data = relabel(&std::fs::read(format!("{FILES}/{file}")).unwrap(), family, false, false).unwrap();
    let tables = usize::from(u16::from_be_bytes([data[4], data[5]]));
    let os2 = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|at| &data[*at..*at + 4] == b"OS/2")
        .map(|at| u32::from_be_bytes(data[at + 8..at + 12].try_into().unwrap()) as usize)
        .unwrap();
    data[os2 + 4..os2 + 6].copy_from_slice(&weight.to_be_bytes());
    Arc::from(data)
}

fn folder(path: &str) -> Folder {
    Folder {
        location: Location::Folder,
        path: path.into(),
    }
}

/// The file the catalogue holds for `family` in a style.
fn file_of(catalogue: &Catalogue, family: &str, bold: bool) -> String {
    let at = catalogue.lookup(family, bold, false).unwrap();
    catalogue.file(at.file).unwrap().to_owned()
}

#[test]
fn a_bold_cut_named_regular_is_the_bold_face_by_its_weight() {
    let mut memory = Memory::default();
    // Listed first (sorted by name), named regular, weight 700.
    memory.files.insert(
        "/a/ProbeSans-Bold.ttf".into(),
        named_regular("Lato-Bold.ttf", "Probe Sans", 700),
    );
    memory.files.insert(
        "/a/ProbeSans-Regular.ttf".into(),
        named_regular("Lato-Regular.ttf", "Probe Sans", 400),
    );
    let catalogue = Catalogue::scan(&memory, &[folder("/a")]);
    assert_eq!(file_of(&catalogue, "Probe Sans", false), "/a/ProbeSans-Regular.ttf");
    assert_eq!(file_of(&catalogue, "probe sans", true), "/a/ProbeSans-Bold.ttf");

    // What a run measures: the regular face's advance, the bold run the bold face's.
    let regular = ooxml_fonts::Face::new(memory.read("/a/ProbeSans-Regular.ttf").unwrap(), 0, "r").unwrap();
    let bold = ooxml_fonts::Face::new(memory.read("/a/ProbeSans-Bold.ttf").unwrap(), 0, "b").unwrap();
    let store: Arc<dyn FontStore> = Arc::new(memory);
    let fonts = WordFonts::new(
        store,
        &[folder("/a")],
        &[],
        Default::default(),
        WordFontOptions::default(),
    );
    for ch in ['x', ' ', 'W'] {
        assert_eq!(
            fonts.advance("Probe Sans", false, false, ch).unwrap().advance,
            regular.advance(ch).unwrap()
        );
        assert_eq!(
            fonts.advance("Probe Sans", true, false, ch).unwrap().advance,
            bold.advance(ch).unwrap()
        );
    }
    assert_ne!(regular.advance('x'), bold.advance('x'));
}

#[test]
fn a_heavy_face_alone_stays_regular_and_one_folder_s_cuts_go_by_weight() {
    // A family whose only face is heavy keeps it as its regular face.
    let mut memory = Memory::default();
    memory.files.insert(
        "/a/Heavy.ttf".into(),
        named_regular("Lato-Bold.ttf", "Probe Heavy", 900),
    );
    // Named regular at 700 in an earlier folder, at 400 in a later one: the heavy one is the
    // family's bold, the lighter its regular.
    memory.files.insert(
        "/a/Early.ttf".into(),
        named_regular("Lato-Bold.ttf", "Probe Early", 700),
    );
    memory.files.insert(
        "/b/Late.ttf".into(),
        named_regular("Lato-Regular.ttf", "Probe Early", 400),
    );
    // Two regular cuts of one folder, at 300 and 450: the one nearest 400 is regular.  And
    // one folder's face wins over a later folder's nearer one.
    memory.files.insert(
        "/a/Light.ttf".into(),
        named_regular("Lato-Regular.ttf", "Probe Pair", 300),
    );
    memory.files.insert(
        "/a/Plain.ttf".into(),
        named_regular("Lato-Regular.ttf", "Probe Pair", 450),
    );
    memory.files.insert(
        "/b/Nearest.ttf".into(),
        named_regular("Lato-Regular.ttf", "Probe Pair", 400),
    );
    let catalogue = Catalogue::scan(&memory, &[folder("/a"), folder("/b")]);
    assert_eq!(file_of(&catalogue, "Probe Heavy", false), "/a/Heavy.ttf");
    assert_eq!(file_of(&catalogue, "Probe Early", false), "/b/Late.ttf");
    assert_eq!(file_of(&catalogue, "Probe Early", true), "/a/Early.ttf");
    assert_eq!(file_of(&catalogue, "Probe Pair", false), "/a/Plain.ttf");
}
