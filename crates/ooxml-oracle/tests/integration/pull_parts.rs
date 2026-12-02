//! The pull reader against the tree parser (lane ph4-e1): every XML part of every package in
//! the repository (its fixtures, corpora and frozen inputs), read as events and folded into
//! elements, gives the root element `ooxml_xml::parse` gives -- or the same error. More
//! folders are read when `PULL_PARTS_DIRS` names them (paths split as `PATH` is), for a
//! one-off run over a corpus kept outside the repository.
//!
//! The test shard (a debug build) reads every tenth package; `PULL_PARTS_EVERY=1` reads
//! them all (about a minute in a release build: 1,842 packages, 28,550 parts, 2026-12-02).

use ooxml_base::{XmlLimits, ZipLimits};
use ooxml_xml::{parse, pull, Children, Element, Event, Head, Node, XmlError};
use ooxml_zip::Archive;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const PACKAGES: [&str; 9] = ["docx", "docm", "dotx", "pptx", "pptm", "potx", "xlsx", "xlsm", "xltx"];

/// The root element the events fold into; `None` when they do not make one element.
fn fold(input: &[u8], limits: &XmlLimits) -> Result<Option<Arc<Element>>, XmlError> {
    pull(input, limits, |reader| {
        let mut stack: Vec<(Arc<Head>, Vec<Node>)> = Vec::new();
        while let Some(event) = reader.next()? {
            match event {
                Event::Start(head) => stack.push((head, Vec::new())),
                Event::Node(node) => match stack.last_mut() {
                    Some(open) => open.1.push(node),
                    None => return Ok(None),
                },
                Event::End => {
                    let Some((head, children)) = stack.pop() else {
                        return Ok(None);
                    };
                    let element = Arc::new(Element::from_head(head, Children::from_vec(children)));
                    match stack.last_mut() {
                        Some(parent) => parent.1.push(Node::Element(element)),
                        None => return Ok(Some(element)),
                    }
                }
            }
        }
        Ok(None)
    })
}

fn packages(folder: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if !matches!(name.to_str(), Some("target" | ".git" | "node_modules")) {
                packages(&path, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| PACKAGES.contains(&e.to_ascii_lowercase().as_str()))
        {
            out.push(path);
        }
    }
}

#[test]
fn every_part_folds_to_the_parsed_tree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    packages(&root.join("crates"), &mut found);
    packages(&root.join("python"), &mut found);
    if let Some(more) = std::env::var_os("PULL_PARTS_DIRS") {
        for folder in std::env::split_paths(&more) {
            packages(&folder, &mut found);
        }
    }
    found.sort();
    let every: usize = std::env::var("PULL_PARTS_EVERY")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(10)
        .max(1);
    let found: Vec<PathBuf> = found.into_iter().step_by(every).collect();
    let limits = XmlLimits::default();
    let (mut parts, mut refused, mut differences) = (0usize, 0usize, Vec::new());
    for path in &found {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let Ok(archive) = Archive::read(Arc::from(bytes), &ZipLimits::default()) else {
            continue;
        };
        for entry in archive.entries() {
            let name = &entry.meta().name;
            if !(name.ends_with(".xml") || name.ends_with(".rels") || name.ends_with(".vml")) {
                continue;
            }
            let Ok(data) = archive.read_entry(entry) else { continue };
            parts += 1;
            let same = match (parse(&data, &limits), fold(&data, &limits)) {
                (Ok(tree), Ok(folded)) => folded.is_some_and(|f| **tree.root() == *f),
                (Err(a), Err(b)) => {
                    refused += 1;
                    a == b
                }
                _ => false,
            };
            if !same {
                differences.push(format!("{}: {name}", path.display()));
            }
        }
    }
    eprintln!("{} packages, {parts} parts ({refused} refused by both)", found.len());
    assert!(
        differences.is_empty(),
        "{} parts differ:\n{}",
        differences.len(),
        differences.join("\n")
    );
    assert!(parts * every > 10_000, "{parts} parts read");
}
