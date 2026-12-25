//! A fonts folder whose bold cut names itself the regular one (the bold instance of a
//! variable font left with the regular instance's names and style bits, only its
//! `usWeightClass` 700; a benchmark's fonts folder, lane p5-w8): a regular run is laid out
//! with the regular face's own advances and a bold run with the bold face's, as with the
//! faces named right. A made-up paragraph shaped as the benchmark's (a hanging indent, a
//! tab before it, a right indent, a section break after), whose lines wrapped a word early
//! when the bold cut stood in for the regular one. No Word recording: Word does not see a
//! folder's faces unless they are installed on the machine, and the probe installs nothing.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_derive::CacheBudget;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_fonts::{relabel, FileStamp, Folder, FontError, FontFile, FontStore, Location, WordFontOptions};
use ooxml_word_pages::{EngineBudgets, EngineOptions, FontSetup, PageEngine};
use ooxml_zip::{Method, NewEntry, Writer};
use std::collections::BTreeMap;
use std::sync::Arc;

const FILES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../python/ooxml-fonts/src/ooxml_fonts/files"
);
const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

struct Unlimited;

impl CacheBudget for Unlimited {
    fn reserve(&self, _bytes: usize) -> bool {
        true
    }
    fn release(&self, _bytes: usize) {}
    fn used(&self) -> usize {
        0
    }
}

/// Files by path in one folder, `/fonts`.
struct Memory(BTreeMap<String, Arc<[u8]>>);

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
        (folder == "/fonts").then(|| self.0.keys().cloned().collect())
    }
    fn open(&self, path: &str) -> Result<Box<dyn FontFile + '_>, FontError> {
        Ok(Box::new(MemoryFile(self.read(path)?)))
    }
    fn read(&self, path: &str) -> Result<Arc<[u8]>, FontError> {
        let name = path.strip_prefix("/fonts/").unwrap_or(path);
        self.0
            .get(name)
            .cloned()
            .ok_or_else(|| FontError::Store(path.to_owned()))
    }
    fn stamp(&self, path: &str) -> Option<FileStamp> {
        let data = self.read(path).ok()?;
        Some(FileStamp {
            modified_ns: 1_700_000_000_000_000_000,
            size: data.len() as u64,
        })
    }
}

/// A shipped face relabelled as "Probe Sans" in a style, its `OS/2` usWeightClass then set
/// to `weight`.
fn probe_face(file: &str, bold: bool, weight: u16) -> Arc<[u8]> {
    let mut data = relabel(
        &std::fs::read(format!("{FILES}/{file}")).unwrap(),
        "Probe Sans",
        bold,
        false,
    )
    .unwrap();
    let tables = usize::from(u16::from_be_bytes([data[4], data[5]]));
    let os2 = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|at| &data[*at..*at + 4] == b"OS/2")
        .map(|at| u32::from_be_bytes(data[at + 8..at + 12].try_into().unwrap()) as usize)
        .unwrap();
    data[os2 + 4..os2 + 6].copy_from_slice(&weight.to_be_bytes());
    Arc::from(data)
}

fn package(body: &str) -> Vec<u8> {
    let entry = |name: &str| NewEntry {
        name: name.into(),
        method: Method::Deflated,
        dos_time: 0x6000,
        dos_date: 0x5a21,
        external_attr: 0,
        create_system: 0,
    };
    let files = [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#.to_owned(),
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_owned(),
        ),
        (
            "word/document.xml",
            format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {W}><w:body>{body}</w:body></w:document>"#
            ),
        ),
    ];
    let mut w = Writer::new();
    for (name, data) in files {
        w.add(&entry(name), data.as_bytes()).unwrap();
    }
    w.finish(b"").unwrap()
}

/// The made-up document: a label, a tab to a stop just before the hanging indent's edge, a
/// value that runs onto a second line within a right indent, then a section break; and a
/// bold paragraph in the next section.
fn document() -> Vec<u8> {
    let page = r#"<w:pgSz w:w="11910" w:h="16840"/><w:pgMar w:top="1340" w:right="460" w:bottom="280" w:left="1260" w:header="360" w:footer="360"/>"#;
    let run = |bold: bool, text: &str| {
        let b = if bold { "<w:b/>" } else { "" };
        format!(
            r#"<w:r><w:rPr><w:rFonts w:ascii="Probe Sans" w:hAnsi="Probe Sans"/>{b}<w:sz w:val="20"/></w:rPr>{text}</w:r>"#
        )
    };
    let label = run(
        false,
        r#"<w:t>Probe label</w:t><w:tab/><w:t>somewhat longer made up value words that wrap onto another line here</w:t>"#,
    );
    let bold = run(
        true,
        "<w:t>Bold made up words that wrap within the column as a whole line of text does</w:t>",
    );
    package(&format!(
        r#"<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="4386"/></w:tabs><w:spacing w:before="2" w:after="0" w:line="240" w:lineRule="auto"/><w:ind w:left="4420" w:right="2280" w:hanging="4264"/><w:sectPr><w:type w:val="nextPage"/>{page}</w:sectPr></w:pPr>{label}</w:p><w:p>{bold}</w:p><w:sectPr>{page}</w:sectPr>"#
    ))
}

/// An engine whose fonts are `faces`, in `/fonts`.
fn engine(faces: &[(&str, Arc<[u8]>)]) -> PageEngine {
    let store = Memory(faces.iter().map(|(n, d)| ((*n).to_owned(), Arc::clone(d))).collect());
    let folder = Folder {
        location: Location::Folder,
        path: "/fonts".into(),
    };
    let options = WordFontOptions {
        substitutes: Vec::new(),
        recorded_faces: false,
        fallbacks: false,
    };
    let setup = Arc::new(FontSetup::new(
        Arc::new(store),
        &[folder],
        options,
        repo_office_tables(),
    ));
    let budgets = EngineBudgets {
        held: Arc::new(Unlimited),
        paint: Arc::new(Unlimited),
    };
    PageEngine::new(setup, EngineOptions::default(), budgets)
}

/// Each painted line's text and pens, page by page, laid out with `faces` in `/fonts`.
fn laid(faces: &[(&str, Arc<[u8]>)]) -> Vec<Vec<(String, Vec<String>)>> {
    let mut engine = engine(faces);
    let version = engine.lay_out_bytes(Arc::from(document())).unwrap().unwrap();
    (0..version.page_count())
        .map(|i| {
            let paint = engine.paint(&version, i).unwrap();
            paint
                .lines
                .iter()
                .flat_map(|l| l.spans.iter())
                .map(|s| {
                    (
                        s.chars.iter().collect(),
                        s.pens().map(|x| x.value().to_string()).collect(),
                    )
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_bold_cut_named_regular_lays_out_as_the_faces_named_right() {
    let regular = probe_face("Lato-Regular.ttf", false, 400);
    // Sorted before the regular file: the face found first under the regular name.
    let misnamed = probe_face("Lato-Bold.ttf", false, 700);
    let named_right = probe_face("Lato-Bold.ttf", true, 700);
    let got = laid(&[
        ("ProbeSans-Bold.ttf", Arc::clone(&misnamed)),
        ("ProbeSans-Regular.ttf", Arc::clone(&regular)),
    ]);
    let right = laid(&[
        ("ProbeSans-Bold.ttf", named_right),
        ("ProbeSans-Regular.ttf", Arc::clone(&regular)),
    ]);
    assert_eq!(got, right);
    // The label paragraph is on a page of its own and wraps once; set in the bold cut (its
    // only face) it lays out otherwise.
    assert_eq!(got.len(), 2);
    let wrapped = got[0]
        .iter()
        .filter(|(text, _)| text.chars().any(char::is_alphabetic))
        .count();
    assert!(wrapped >= 2, "{:?}", got[0]);
    let bold_only = laid(&[("ProbeSans-Bold.ttf", misnamed)]);
    assert_ne!(bold_only[0], got[0]);
}

/// Bold text in a family that has no bold: its regular, with the line round its letters Word
/// draws, 0.12 pt and 2 % of the size (42 px on this page: 0.5 px and 0.84), in their colour; none
/// where the file's own class is a bold one's (decision bold-without-cut-2026-12-25).
#[test]
fn bold_in_a_family_without_one_has_a_line_round_its_letters() {
    for (weight, lined) in [(400, true), (600, false)] {
        let face = probe_face("Lato-Regular.ttf", false, weight);
        let mut engine = engine(&[("ProbeSans-Regular.ttf", face)]);
        let version = engine.lay_out_bytes(Arc::from(document())).unwrap().unwrap();
        let svgs: Vec<String> = (0..version.page_count())
            .map(|i| engine.page_svg(&version, i).unwrap().0)
            .collect();
        let line = r##"stroke="#000000" stroke-width="1.34" stroke-miterlimit="10""##;
        assert!(!svgs[0].contains("stroke"), "{}", svgs[0]);
        assert_eq!(svgs[1].contains(line), lined, "{}", svgs[1]);
        assert!(!svgs[1].contains(r#"font-weight="bold""#), "{}", svgs[1]);
    }
}
