//! Every XML part of the corpus scanned from a stream ([`ooxml_xml::scan_read_with`]) against
//! the same part scanned whole ([`ooxml_xml::scan`]): the same tokens, offsets and errors.
//! Here, where packages are read, as the XML crate sits beside the ZIP crate.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_xml::{scan, scan_read_with, Limits, Scan, Token, XmlError};
use ooxml_zip::Archive;
use std::io::{self, Read};
use std::path::Path;

/// A source handing over at most `chunk` bytes per read.
struct Chunked<'a>(&'a [u8], usize);

impl Read for Chunked<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.1.min(buf.len()).min(self.0.len());
        buf[..n].copy_from_slice(&self.0[..n]);
        self.0 = &self.0[n..];
        Ok(n)
    }
}

/// Every token, written out, with the offset after it.
fn tokens(reader: &mut Scan<'_>) -> Result<Vec<(String, usize)>, XmlError> {
    let mut out = Vec::new();
    while let Some(token) = reader.next()? {
        let token = match token {
            Token::Start(tag) => format!(
                "start {:?} {:?} {:?}",
                tag.name(),
                tag.attributes().collect::<Vec<_>>(),
                tag.namespaces().collect::<Vec<_>>()
            ),
            other => format!("{other:?}"),
        };
        out.push((token, reader.offset()));
    }
    Ok(out)
}

/// The XML parts (`.xml`, `.rels`, `.vml`) of every package in the oracle's case and host
/// inputs, and the XML files of the repository's data.
fn corpus() -> Vec<(String, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut parts = Vec::new();
    for dir in ["crates/ooxml-oracle/cases/inputs", "crates/ooxml-oracle/host/inputs"] {
        let mut files: Vec<_> = std::fs::read_dir(root.join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        for file in files {
            let Ok(archive) = Archive::read(std::fs::read(&file).unwrap().into(), &Default::default()) else {
                continue;
            };
            for entry in archive.entries() {
                let name = &entry.meta().name;
                if [".xml", ".rels", ".vml"].iter().any(|x| name.ends_with(x)) {
                    if let Ok(bytes) = archive.read_entry(entry) {
                        parts.push((format!("{}:{name}", file.display()), bytes));
                    }
                }
            }
        }
    }
    for dir in [
        "crates/ooxml-slides/data",
        "crates/ooxml-sheets/data",
        "crates/ooxml-chart/src/edit/create/golden",
    ] {
        let mut stack = vec![root.join(dir)];
        while let Some(path) = stack.pop() {
            for entry in std::fs::read_dir(&path).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|x| x == "xml") {
                    parts.push((path.display().to_string(), std::fs::read(&path).unwrap()));
                }
            }
        }
    }
    parts
}

/// Each part read in pieces through a window of the same size: 4 KiB; 7 bytes for parts
/// under 32 KiB, and 1 byte for parts under 4 KiB.
#[test]
fn every_part_of_the_corpus_streams_alike() {
    let parts = corpus();
    assert!(parts.len() > 5000, "{} parts", parts.len());
    let limits = Limits::default();
    for (name, bytes) in &parts {
        let expected = scan(bytes, &limits, tokens);
        let chunks: &[usize] = match bytes.len() {
            0..4096 => &[1, 7, 4096],
            4096..32768 => &[7, 4096],
            _ => &[4096],
        };
        for &chunk in chunks {
            let got = scan_read_with(Chunked(bytes, chunk), &limits, chunk, tokens);
            assert!(got == expected, "{name} at chunk {chunk}");
        }
    }
}
