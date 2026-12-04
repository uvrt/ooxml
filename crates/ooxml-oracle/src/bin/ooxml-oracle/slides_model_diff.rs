//! The slide resolver against pptx2svg 0.3.10's resolved model over any folder of decks
//! (a corpus kept outside the repository): `slides-model-diff MODELS DECKS [--show N] [--known-local FILE]`, with
//! MODELS written by `python/frozen_models.py write --decks DECKS --out MODELS`. Prints the
//! totals, the elements admitted by each decision (`frozen/pptx2svg/models-known.json`), the
//! differences counted by field and per deck, and the first N differences.

use ooxml_oracle::slides_model::{compare_tree, Known};
use std::path::PathBuf;

pub fn main(args: Vec<String>) {
    let (Some(models), Some(decks)) = (args.first(), args.get(1)) else {
        eprintln!("usage: slides-model-diff MODELS DECKS [--show N] [--known-local FILE]");
        std::process::exit(2);
    };
    let show: usize = args
        .iter()
        .position(|a| a == "--show")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let known_path = concat!(env!("CARGO_MANIFEST_DIR"), "/frozen/pptx2svg/models-known.json");
    let known = std::fs::read_to_string(known_path)
        .map_err(|e| e.to_string())
        .and_then(|t| Known::read(&t))
        .unwrap_or_else(|e| {
            eprintln!("{known_path}: {e}");
            std::process::exit(2);
        });
    let mut summary = compare_tree(&PathBuf::from(models), &PathBuf::from(decks), &known);
    if let Some(local) = ooxml_oracle::slides_attribute::local_from_args(&args) {
        for (name, c) in &mut summary.decks {
            ooxml_oracle::slides_attribute::admit_local(&local, name, &mut c.differences, &mut c.known);
        }
    }
    let (slides, compared, equal) = summary.totals();
    println!(
        "{} decks, {slides} slides, {compared} elements compared, {equal} equal; {} decks not compared",
        summary.decks.len(),
        summary.skipped.len()
    );
    for (decision, n) in summary.known() {
        println!("  {n:6} elements admitted by {decision}");
    }
    for (name, why) in &summary.skipped {
        println!("  not compared: {name}: {why}");
    }
    for (field, n) in summary.by_field() {
        println!("  {n:6} {field}");
    }
    for (name, c) in &summary.decks {
        if !c.differences.is_empty() {
            let known: usize = c.known.values().sum();
            println!(
                "deck {name}: {} of {} elements differ ({known} more as known differences)",
                c.compared - c.equal - known,
                c.compared
            );
        }
    }
    let mut shown = 0;
    for c in summary.decks.values() {
        for (field, at, py, rs) in &c.differences {
            if shown >= show {
                return;
            }
            println!("{field} @ {at}\n   0.3.10 {py}\n   rust   {rs}");
            shown += 1;
        }
    }
}
