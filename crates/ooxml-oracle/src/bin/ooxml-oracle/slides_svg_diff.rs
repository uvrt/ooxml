//! The slide painter against pptx2svg 0.3.10 over any folder of decks (a corpus kept outside
//! the repository): `slides-svg-diff SVGS DECKS [--models DIR] [--texts DIR] [--show N] [--write OUT] [--known-local FILE]`, with SVGS written by
//! `python/frozen_renders.py svgs --decks DECKS --out SVGS`. Prints the totals, the units
//! admitted as known differences and those waiting for a kind the painter does not draw yet,
//! the decks not compared, and the first N differences. `--models` and `--texts` name the
//! decks' frozen models and text layouts, whose known differences attribute a unit as known.
//! `--write OUT` also writes Rust's documents below OUT.

use ooxml_oracle::slides_model::Known;
use ooxml_oracle::slides_svg::{compare_tree, Frozen, SvgKnown};
use std::path::PathBuf;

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

pub fn main(args: Vec<String>) {
    let (Some(svgs), Some(decks)) = (args.first(), args.get(1)) else {
        eprintln!("usage: slides-svg-diff SVGS DECKS [--models DIR] [--texts DIR] [--show N] [--write OUT] [--known-local FILE]");
        std::process::exit(2);
    };
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let show: usize = flag("--show").and_then(|n| n.parse().ok()).unwrap_or(0);
    let out = flag("--write").map(PathBuf::from);
    let (models, texts) = (known("models-known.json"), known("text-known.json"));
    let frozen = |folder: Option<&String>, known: &[Known]| folder.map(|f| (PathBuf::from(f), known.to_vec()));
    let (m, t) = (frozen(flag("--models"), &models), frozen(flag("--texts"), &texts));
    let painting_path = format!("{}/frozen/pptx2svg/svg-known.json", env!("CARGO_MANIFEST_DIR"));
    let painting = std::fs::read_to_string(&painting_path)
        .map_err(|e| e.to_string())
        .and_then(|t| SvgKnown::read(&t))
        .unwrap_or_else(|e| {
            eprintln!("{painting_path}: {e}");
            std::process::exit(2);
        });
    let summary = compare_tree(
        &PathBuf::from(svgs),
        &PathBuf::from(decks),
        m.as_ref().map(|(f, k)| Frozen { folder: f, known: k }),
        t.as_ref().map(|(f, k)| Frozen { folder: f, known: k }),
        &painting,
        ooxml_oracle::slides_attribute::local_from_args(&args).as_ref(),
        out.as_deref(),
    );
    let (slides, slides_equal, units, equal, different) = summary.totals();
    println!(
        "{} decks, {slides} slides ({slides_equal} equal byte for byte), {units} units: {equal} equal, {different} different; {} decks not compared",
        summary.decks.len(),
        summary.skipped.len()
    );
    for (decision, n) in summary.known() {
        println!("  {n:6} known: {decision}");
    }
    for (what, n) in summary.below() {
        println!("  {n:6} below ({what})");
    }
    for (why, n) in summary.waiting() {
        println!("  {n:6} waiting: {why}");
    }
    for (name, why) in &summary.skipped {
        println!("  not compared: {name}: {why}");
    }
    for (name, c) in &summary.decks {
        if !c.differences.is_empty() {
            println!("deck {name}: {} of {} units differ", c.differences.len(), c.units());
        }
    }
    let mut shown = 0;
    for (name, c) in &summary.decks {
        for (slide, key, detail) in &c.differences {
            if shown >= show {
                return;
            }
            println!("{name} slide {slide} {key}\n    {detail}");
            shown += 1;
        }
    }
}
