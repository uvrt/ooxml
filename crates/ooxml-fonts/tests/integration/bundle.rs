//! The font bundle pin against the ooxml-fonts distribution in the repository, and a folder
//! that is not that bundle refused with what differs and the version to install.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::faces::{Disk, FILES};
use ooxml_fonts::{bundle_pin, BundleError, FileStamp, FontBundle, FontError, FontFile, FontStore};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The distribution's version, from its pyproject.toml.
fn distribution_version() -> String {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../python/ooxml-fonts/pyproject.toml"
    ))
    .unwrap();
    let line = text.lines().find(|l| l.starts_with("version")).unwrap();
    line.split('"').nth(1).unwrap().to_owned()
}

#[test]
fn the_pin_is_the_distributions_files_and_version() {
    let pin = bundle_pin();
    let mut shipped: Vec<String> = std::fs::read_dir(FILES)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".ttf"))
        .collect();
    shipped.sort();
    let pinned: Vec<&str> = pin.files.iter().map(|f| f.name).collect();
    assert_eq!(
        pinned, shipped,
        "data/bundle-pin.tsv is stale: python crates/ooxml-fonts/data/bundle_pin.py"
    );
    assert_eq!(
        pin.version,
        distribution_version(),
        "the pin names the distribution's version"
    );
    // every file at its pinned size and digest
    FontBundle::open(&Disk, FILES).expect("the repository's bundle is the pinned one");
}

/// Files by path, as a folder of copies a test can damage.
#[derive(Default)]
struct Copies(BTreeMap<String, Arc<[u8]>>);

struct NoReads;

impl FontFile for NoReads {
    fn read_at(&self, _offset: u64, _len: usize) -> Result<Vec<u8>, FontError> {
        Err(FontError::Store("not read at offsets".to_owned()))
    }
}

impl FontStore for Copies {
    fn entries(&self, folder: &str) -> Option<Vec<String>> {
        let prefix = format!("{folder}/");
        let names: Vec<String> = self
            .0
            .keys()
            .filter_map(|p| p.strip_prefix(&prefix).map(str::to_owned))
            .collect();
        (!names.is_empty()).then_some(names)
    }
    fn open(&self, _path: &str) -> Result<Box<dyn FontFile + '_>, FontError> {
        Ok(Box::new(NoReads))
    }
    fn read(&self, path: &str) -> Result<Arc<[u8]>, FontError> {
        self.0
            .get(path)
            .cloned()
            .ok_or_else(|| FontError::Store(path.to_owned()))
    }
    fn stamp(&self, path: &str) -> Option<FileStamp> {
        Some(FileStamp {
            modified_ns: 0,
            size: self.0.get(path)?.len() as u64,
        })
    }
}

/// The repository's bundle copied into memory at `made-up/bundle`.
fn copies() -> Copies {
    let mut out = Copies::default();
    for file in &bundle_pin().files {
        let data = std::fs::read(format!("{FILES}/{}", file.name)).unwrap();
        out.0.insert(format!("made-up/bundle/{}", file.name), Arc::from(data));
    }
    out
}

const FOLDER: &str = "made-up/bundle";

#[test]
fn a_whole_copy_opens_and_an_extra_file_is_not_looked_at() {
    let mut store = copies();
    store
        .0
        .insert(format!("{FOLDER}/Extra-Regular.ttf"), Arc::from(&b"not a font"[..]));
    let bundle = FontBundle::open(&store, FOLDER).unwrap();
    assert_eq!(bundle.folder(), FOLDER);
}

#[test]
fn no_folder_is_refused_with_the_version_to_install() {
    let err = FontBundle::open(&Copies::default(), FOLDER).unwrap_err();
    let version = bundle_pin().version;
    assert_eq!(
        err,
        BundleError::Missing {
            at: Some(FOLDER.to_owned()),
            version: version.to_owned()
        }
    );
    assert!(
        err.to_string().contains(&format!("install ooxml-fonts=={version}")),
        "{err}"
    );
}

#[test]
fn a_missing_file_is_named() {
    let mut store = copies();
    store.0.remove(&format!("{FOLDER}/Lato-Italic.ttf"));
    let err = FontBundle::open(&store, FOLDER).unwrap_err();
    assert!(
        matches!(&err, BundleError::MissingFile { file, .. } if file == "Lato-Italic.ttf"),
        "{err:?}"
    );
    assert!(
        err.to_string().contains("lacks Lato-Italic.ttf; install ooxml-fonts=="),
        "{err}"
    );
}

#[test]
fn a_damaged_or_other_release_of_a_file_is_refused() {
    // the same size, one byte changed: only the digest tells
    let mut store = copies();
    let path = format!("{FOLDER}/OpenSans-Regular.ttf");
    let mut bytes = store.0[&path].to_vec();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    store.0.insert(path.clone(), Arc::from(bytes));
    let err = FontBundle::open(&store, FOLDER).unwrap_err();
    assert!(
        matches!(&err, BundleError::Mismatch { file, what, .. } if file == "OpenSans-Regular.ttf" && what.starts_with("SHA-256")),
        "{err:?}"
    );
    // another size: told by the size
    store.0.insert(path, Arc::from(&b"short"[..]));
    let err = FontBundle::open(&store, FOLDER).unwrap_err();
    assert!(
        matches!(&err, BundleError::Mismatch { what, .. } if what.starts_with("5 bytes")),
        "{err:?}"
    );
}
