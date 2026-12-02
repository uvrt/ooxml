//! The fonts epoch of a fixed folder, pinned: one scan shared by the layout catalogue and
//! the drawing index (`FontScan`) keys measures as a scan of each did. (The header summary
//! against the whole-file reader is `scan`'s unit test.)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_fonts::{Catalogue, FileStamp, Folder, FontError, FontFile, FontStore, Location, WordFontOptions, WordFonts};
use std::collections::BTreeMap;
use std::sync::Arc;

const FILES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../python/pptx2svg/packages/pptx2svg-fonts/src/pptx2svg_fonts/files"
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
            "ec2303970f5ed6d805c84f412fd61e4b".to_owned(),
            "5693317d144aa71db8d949a0d7b2baac".to_owned(),
            "03014e00638d1f6925ca5cac6b31971c".to_owned()
        )
    );
}
