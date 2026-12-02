//! The slide resolver against pptx2svg 0.3.10's resolved model over any folder of decks
//! (a corpus kept outside the repository): `slides-model-diff MODELS DECKS [--show N]`, with
//! MODELS written by `python/frozen_models.py write --decks DECKS --out MODELS`. Prints the
//! totals, the elements admitted by each decision (`frozen/pptx2svg/models-known.json`), the
//! differences counted by field and per deck, and the first N differences.

use ooxml_oracle::slides_model::{compare_tree, Known};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(models), Some(decks)) = (args.first(), args.get(1)) else {
        eprintln!("usage: slides-model-diff MODELS DECKS [--show N]");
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
    let summary = compare_tree(&PathBuf::from(models), &PathBuf::from(decks), &known);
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
