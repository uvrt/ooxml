//! A deck's SmartArt presentation trees made by `ooxml-drawingml`'s layout interpreter
//! (`diagram::layout`) from each diagram's data model and layout definition, against the tree
//! PowerPoint saved in the data model (R3c-4b's case C1: exact). Used by the repository's
//! decks' test and by `diagram-trees` over any folder of decks.

use ooxml_drawingml::diagram::layout::{presentation, saved_tree, DataModel, LayoutDef};
use ooxml_opc::{Limits, Package};
use ooxml_xml::view::{attr, elements, local};
use ooxml_xml::Element;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One diagram compared.
#[derive(Debug, Clone)]
pub struct Compared {
    /// The data model's part.
    pub data: String,
    /// The layout definition's `uniqueId`.
    pub layout: String,
    /// How many presentation nodes PowerPoint saved.
    pub nodes: usize,
    /// Where the trees first differ, or why there is nothing to compare; `None`: equal.
    pub difference: Option<String>,
}

/// One diagram of a deck: the part its frame sits in, its parts and its frame's size.
#[derive(Debug, Clone)]
pub struct DiagramParts {
    /// The slide.
    pub owner: String,
    /// The data model.
    pub data: String,
    /// The layout definition.
    pub layout: String,
    /// The frame's extent, EMU.
    pub size: (f64, f64),
}

/// Each `dgm:relIds` below `element`, with the extent of the frame it sits in.
fn frames<'e>(element: &'e Element, size: (f64, f64), out: &mut Vec<(&'e Element, (f64, f64))>) {
    for e in elements(element) {
        if local(e) == "relIds" {
            out.push((e, size));
            continue;
        }
        let size = if local(e) == "graphicFrame" {
            elements(e)
                .find(|x| local(x) == "xfrm")
                .and_then(|x| elements(x).find(|n| local(n) == "ext"))
                .and_then(|ext| Some((attr(ext, "cx")?.parse().ok()?, attr(ext, "cy")?.parse().ok()?)))
                .unwrap_or(size)
        } else {
            size
        };
        frames(e, size, out);
    }
}

/// Every diagram of `package`'s slides, in slide order.
#[must_use]
pub fn diagrams(package: &Package) -> Vec<DiagramParts> {
    let mut out = Vec::new();
    let mut owners: Vec<String> = package
        .part_names()
        .into_iter()
        .filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
        .collect();
    owners.sort();
    for owner in owners {
        let Ok(rels) = package.relationships(&owner) else {
            continue;
        };
        if !rels.iter().any(|r| r.rel_type.ends_with("/diagramData")) {
            continue;
        }
        let Ok(Some(tree)) = package.tree(&owner) else { continue };
        let mut found = Vec::new();
        frames(tree.root(), (0.0, 0.0), &mut found);
        for (ids, size) in found {
            let target = |name| {
                attr(ids, name)
                    .and_then(|id| rels.get(id))
                    .and_then(|r| r.target_part.clone())
            };
            let (Some(data), Some(layout)) = (target("dm"), target("lo")) else {
                continue;
            };
            out.push(DiagramParts {
                owner: owner.clone(),
                data,
                layout,
                size,
            });
        }
    }
    out
}

/// Every diagram of `package`, each compared.
#[must_use]
pub fn compare_package(package: &Package) -> Vec<Compared> {
    diagrams(package)
        .iter()
        .map(|d| compare(package, &d.data, &d.layout))
        .collect()
}

fn compare(package: &Package, data: &str, layout: &str) -> Compared {
    let mut compared = Compared {
        data: data.to_owned(),
        layout: String::new(),
        nodes: 0,
        difference: None,
    };
    let (Ok(Some(model)), Ok(Some(def))) = (package.tree(data), package.tree(layout)) else {
        compared.difference = Some("a part does not read".to_owned());
        return compared;
    };
    let def = match LayoutDef::read(def.root()) {
        Ok(def) => def,
        Err(e) => {
            compared.difference = Some(e.to_string());
            return compared;
        }
    };
    compared.layout = def.unique_id.clone().unwrap_or_default();
    let Some(saved) = saved_tree(model.root()) else {
        compared.difference = Some("no saved presentation tree".to_owned());
        return compared;
    };
    compared.nodes = saved.nodes.len();
    compared.difference = match DataModel::read(model.root()) {
        Err(e) => Some(e.to_string()),
        Ok(points) => match presentation(&def, &points) {
            Err(e) => Some(e.to_string()),
            Ok(made) => made.tree.first_difference(&saved),
        },
    };
    compared
}

/// Every `.pptx` below `folder`, sorted.
#[must_use]
pub fn decks(folder: &Path) -> Vec<PathBuf> {
    let mut decks = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for path in entries.filter_map(Result::ok).map(|e| e.path()) {
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "pptx") {
                decks.push(path);
            }
        }
    }
    decks.sort();
    decks
}

/// The package of the deck at `path`, where it opens.
#[must_use]
pub fn open(path: &Path) -> Option<Package> {
    let bytes = std::fs::read(path).ok()?;
    Package::open(Arc::from(bytes), &Limits::default()).ok()
}

/// Every `.pptx` below `folder`, sorted, each with its diagrams compared (a deck that does not
/// open: none).
#[must_use]
pub fn compare_tree(folder: &Path) -> Vec<(PathBuf, Vec<Compared>)> {
    decks(folder)
        .into_iter()
        .map(|path| {
            let diagrams = open(&path).map(|p| compare_package(&p)).unwrap_or_default();
            (path, diagrams)
        })
        .filter(|(_, d)| !d.is_empty())
        .collect()
}
