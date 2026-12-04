//! The slide text layout against pptx2svg 0.3.10's over any folder of decks (a corpus kept
//! outside the repository): `slides-text-diff TEXTS DECKS [--show N] [--known-local FILE]`, with TEXTS written by
//! `python/frozen_text.py write --decks DECKS --out TEXTS`. Prints the totals, the bodies
//! admitted by each decision (`frozen/pptx2svg/text-known.json`), the differences counted by
//! field and per deck, and the first N differences. `--write OUT` also writes Rust's layout of
//! each deck, in the same form, below OUT.

use ooxml_oracle::slides_model::Known;
use ooxml_oracle::slides_text::{compare_tree, deck_json};
use std::path::{Path, PathBuf};

fn write_rust(decks: &Path, out: &Path) {
    let mut stack = vec![decks.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for path in entries.filter_map(Result::ok).map(|e| e.path()) {
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "pptx") {
                let Ok(bytes) = std::fs::read(&path) else { continue };
                let Ok(package) = ooxml_opc::Package::open(std::sync::Arc::from(bytes), &ooxml_opc::Limits::default())
                else {
                    continue;
                };
                let Ok(Ok(json)) = ooxml_slides::Deck::read(package).map(|d| deck_json(&d)) else {
                    continue;
                };
                let target = out
                    .join(path.strip_prefix(decks).unwrap_or(&path))
                    .with_extension("json");
                if let Some(parent) = target.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(target, serde_json::to_string_pretty(&json).unwrap_or_default());
            }
        }
    }
}

pub fn main(args: Vec<String>) {
    let (Some(texts), Some(decks)) = (args.first(), args.get(1)) else {
        eprintln!("usage: slides-text-diff TEXTS DECKS [--show N] [--known-local FILE] [--write OUT]");
        std::process::exit(2);
    };
    let show: usize = args
        .iter()
        .position(|a| a == "--show")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let known_path = concat!(env!("CARGO_MANIFEST_DIR"), "/frozen/pptx2svg/text-known.json");
    let known = std::fs::read_to_string(known_path)
        .map_err(|e| e.to_string())
        .and_then(|t| Known::read(&t))
        .unwrap_or_else(|e| {
            eprintln!("{known_path}: {e}");
            std::process::exit(2);
        });
    if let Some(out) = args.iter().position(|a| a == "--write").and_then(|i| args.get(i + 1)) {
        write_rust(&PathBuf::from(decks), &PathBuf::from(out));
    }
    let mut summary = compare_tree(&PathBuf::from(texts), &PathBuf::from(decks), &known);
    if let Some(local) = ooxml_oracle::slides_attribute::local_from_args(&args) {
        for (name, c) in &mut summary.decks {
            ooxml_oracle::slides_attribute::admit_local(&local, name, &mut c.differences, &mut c.known);
        }
    }
    let (slides, compared, equal, lines) = summary.totals();
    println!(
        "{} decks, {slides} slides, {compared} text bodies ({lines} lines) compared, {equal} equal; {} decks not compared",
        summary.decks.len(),
        summary.skipped.len()
    );
    let (tables, tables_equal, rows) = summary.table_totals();
    println!("{tables} tables ({rows} rows) compared, {tables_equal} with every row height equal");
    for (decision, n) in summary.known() {
        println!("  {n:6} bodies admitted by {decision}");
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
                "deck {name}: {} of {} bodies differ ({known} more as known differences)",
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
