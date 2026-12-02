//! A deck's embedded faces and the recorded symbol tables, Rust against pptx2svg 0.3.10's,
//! over any folder of decks (a corpus kept outside the repository): `faces-diff FROZEN DECKS
//! [--show N]`, with FROZEN written by `python/frozen_faces.py write --decks DECKS --out
//! FROZEN`. Prints the cuts and tables compared and equal, and the first N differences.

use ooxml_oracle::slides_faces::compare_tree;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(frozen), Some(decks)) = (args.first(), args.get(1)) else {
        eprintln!("usage: faces-diff FROZEN DECKS [--show N]");
        std::process::exit(2);
    };
    let show: usize = args
        .iter()
        .position(|a| a == "--show")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(10);
    let summary = compare_tree(&PathBuf::from(frozen), &PathBuf::from(decks));
    let [cuts, cuts_equal, tables, tables_equal] = summary.counts;
    println!(
        "{cuts} cuts compared, {cuts_equal} equal; {tables} tables compared, {tables_equal} equal; {} decks not compared",
        summary.skipped.len()
    );
    for (deck, why) in &summary.skipped {
        println!("not compared: {deck}: {why}");
    }
    for (deck, path, python, rust) in summary.differences.iter().take(show) {
        let cut = |v: &serde_json::Value| v.to_string().chars().take(300).collect::<String>();
        println!("{deck} {path}\n   0.3.10 {}\n   rust   {}", cut(python), cut(rust));
    }
    if !summary.differences.is_empty() {
        std::process::exit(1);
    }
}
