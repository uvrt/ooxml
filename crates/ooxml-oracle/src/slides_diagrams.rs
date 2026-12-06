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

fn frames<'e>(element: &'e Element, out: &mut Vec<&'e Element>) {
    for e in elements(element) {
        if local(e) == "relIds" {
            out.push(e);
        } else {
            frames(e, out);
        }
    }
}

/// Every diagram of `package`, each compared.
#[must_use]
pub fn compare_package(package: &Package) -> Vec<Compared> {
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
        frames(tree.root(), &mut found);
        for ids in found {
            let target = |name| {
                attr(ids, name)
                    .and_then(|id| rels.get(id))
                    .and_then(|r| r.target_part.clone())
            };
            let (Some(data), Some(layout)) = (target("dm"), target("lo")) else {
                continue;
            };
            out.push(compare(package, &data, &layout));
        }
    }
    out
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

/// Every `.pptx` below `folder`, sorted, each with its diagrams compared (a deck that does not
/// open: none).
#[must_use]
pub fn compare_tree(folder: &Path) -> Vec<(PathBuf, Vec<Compared>)> {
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
        .into_iter()
        .map(|path| {
            let diagrams = std::fs::read(&path)
                .ok()
                .and_then(|b| Package::open(Arc::from(b), &Limits::default()).ok())
                .map(|p| compare_package(&p))
                .unwrap_or_default();
            (path, diagrams)
        })
        .filter(|(_, d)| !d.is_empty())
        .collect()
}
