//! Opening a deck and resolving every slide (`ooxml-slides-layout`), timed: for each deck given,
//! the package opened, read as a deck and each slide resolved through its layout and master,
//! from nothing each time (a fresh part memo), `--repeat N` times (5 by default). Prints each
//! deck's slides and elements and the median and every time in milliseconds -- the plan's
//! "open <= 300 ms" for 100 slides, measured with the resolver's work included.

use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_slides_layout::resolve_slide;
use std::sync::Arc;
use std::time::Instant;

fn once(bytes: &Arc<[u8]>) -> Result<(usize, usize), String> {
    let package = Package::open(Arc::clone(bytes), &Limits::default()).map_err(|e| e.to_string())?;
    let deck = Deck::read(package).map_err(|e| e.to_string())?;
    let mut elements = 0;
    for entry in deck.slides() {
        if let Some(slide) =
            resolve_slide(&deck, ooxml_fonts::testing::repo_office(), entry).map_err(|e| e.to_string())?
        {
            elements += slide.elements.len();
        }
    }
    Ok((deck.slides().len(), elements))
}

pub fn main(args: Vec<String>) {
    let repeat: usize = args
        .iter()
        .position(|a| a == "--repeat")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(5);
    let mut decks: Vec<&String> = Vec::new();
    let mut after_repeat = false;
    for a in &args {
        if !a.starts_with("--") && !after_repeat {
            decks.push(a);
        }
        after_repeat = a == "--repeat";
    }
    for path in decks {
        let bytes: Arc<[u8]> = match std::fs::read(path) {
            Ok(b) => Arc::from(b),
            Err(e) => {
                println!("{path}: {e}");
                continue;
            }
        };
        let mut times = Vec::new();
        let mut counts = (0, 0);
        for _ in 0..repeat.max(1) {
            let start = Instant::now();
            match once(&bytes) {
                Ok(c) => counts = c,
                Err(e) => {
                    println!("{path}: {e}");
                    break;
                }
            }
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        let mut sorted = times.clone();
        sorted.sort_by(f64::total_cmp);
        let median = sorted.get(sorted.len() / 2).copied().unwrap_or(f64::NAN);
        let shown: Vec<String> = times.iter().map(|t| format!("{t:.1}")).collect();
        println!(
            "{path}: {} slides, {} elements, {} bytes: median {median:.1} ms [{}]",
            counts.0,
            counts.1,
            bytes.len(),
            shown.join(", ")
        );
    }
}
