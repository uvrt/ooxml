//! A corpus's differences from pptx2svg 0.3.10 attributed to the decisions Rust follows
//! (`ooxml_oracle::slides_attribute`): `slides-attribute MODELS TEXTS DECKS --out FILE
//! [--svgs SVGS]`, with MODELS and TEXTS the corpus's frozen models and text layouts
//! (`<name>.json` for each `DECKS/<name>.pptx`) and SVGS its frozen drawings
//! (`<name>/slide-NN.svg`), by which its tables and diagrams are attributed. Writes FILE, kept with the corpus outside the repository, for the
//! differentials' `--known-local FILE`, and prints the entries counted by decision.

use ooxml_oracle::slides_attribute::{attribute_deck, attribute_drawn, LocalKnown};
use ooxml_oracle::slides_model::Known;
use ooxml_oracle::slides_svg::{fingerprinted, SvgKnown};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn known(name: &str) -> Vec<Known> {
    let path = format!("{}/frozen/pptx2svg/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|t| Known::read(&t))
        .unwrap_or_else(|e| {
            eprintln!("{path}: {e}");
            std::process::exit(2);
        })
}

fn decks(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            decks(root, &path, out);
        } else if path.extension().is_some_and(|e| e == "pptx") {
            let name = path.strip_prefix(root).unwrap_or(&path).with_extension("");
            out.push(name.to_string_lossy().into_owned());
        }
    }
}

fn painting() -> Vec<SvgKnown> {
    let path = format!("{}/frozen/pptx2svg/svg-known.json", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|t| SvgKnown::read(&t))
        .unwrap_or_else(|e| {
            eprintln!("{path}: {e}");
            std::process::exit(2);
        })
}

/// A deck's frozen slides, fingerprinted, in order.
fn frozen_svgs(folder: &Path) -> Vec<String> {
    (1..)
        .map_while(|n| std::fs::read_to_string(folder.join(format!("slide-{n:02}.svg"))).ok())
        .map(|t| fingerprinted(&t))
        .collect()
}

fn read_json(path: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

pub fn main(args: Vec<String>) {
    let (Some(models), Some(texts), Some(root)) = (args.first(), args.get(1), args.get(2)) else {
        eprintln!("usage: slides-attribute MODELS TEXTS DECKS --out FILE [--svgs SVGS]");
        std::process::exit(2);
    };
    let svgs = args
        .iter()
        .position(|a| a == "--svgs")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    let painting = svgs.as_ref().map(|_| painting()).unwrap_or_default();
    let Some(out) = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)) else {
        eprintln!("usage: slides-attribute MODELS TEXTS DECKS --out FILE [--svgs SVGS]");
        std::process::exit(2);
    };
    let (models_known, texts_known) = (known("models-known.json"), known("text-known.json"));
    let (models, texts, root) = (PathBuf::from(models), PathBuf::from(texts), PathBuf::from(root));
    let mut names = Vec::new();
    decks(&root, &root, &mut names);
    let mut local = LocalKnown::default();
    for name in names {
        let Ok(bytes) = std::fs::read(root.join(format!("{name}.pptx"))) else {
            continue;
        };
        let Ok(package) = ooxml_opc::Package::open(Arc::from(bytes), &ooxml_opc::Limits::default()) else {
            continue;
        };
        let Ok(deck) = ooxml_slides::Deck::read(package) else {
            continue;
        };
        let model = read_json(&models.join(format!("{name}.json")));
        let text = read_json(&texts.join(format!("{name}.json")));
        let mut found = attribute_deck(&deck, model.as_ref(), text.as_ref(), &models_known, &texts_known);
        if let Some(svgs) = &svgs {
            let python = frozen_svgs(&svgs.join(&name));
            if !python.is_empty() {
                attribute_drawn(&deck, &python, &painting, &mut found);
            }
        }
        if !found.is_empty() {
            local.decks.insert(name, found);
        }
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for entries in local.decks.values() {
        for decision in entries.values().flatten() {
            *counts.entry(decision).or_default() += 1;
        }
    }
    for (decision, n) in counts {
        println!("  {n:6} {decision}");
    }
    let text = serde_json::to_string_pretty(&local.to_json()).unwrap_or_default();
    if let Err(e) = std::fs::write(out, text) {
        eprintln!("{out}: {e}");
        std::process::exit(2);
    }
}
