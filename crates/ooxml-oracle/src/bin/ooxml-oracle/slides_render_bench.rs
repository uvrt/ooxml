//! Drawing every slide of a deck (`ooxml-slides-render`), timed: for each deck given, cold --
//! the package opened, read as a deck, its faces read and every slide drawn, from nothing --
//! then warm -- every slide drawn again over the same deck and faces -- `--repeat N` times (5
//! by default). Prints each deck's slides and SVG bytes and the medians per slide in
//! milliseconds.

use ooxml_opc::{Limits, Package};
use ooxml_oracle::slides_text::CLOCK;
use ooxml_slides::Deck;
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts};
use std::sync::Arc;
use std::time::Instant;

fn draw_all(deck: &Deck, fonts: &SlideFonts, options: &RenderOptions) -> Result<usize, String> {
    let mut bytes = 0;
    for entry in deck.slides() {
        if let Some(svg) = render_slide(deck, entry, fonts, options).map_err(|e| e.to_string())? {
            bytes += svg.svg.len();
        }
    }
    Ok(bytes)
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times.get(times.len() / 2).copied().unwrap_or(f64::NAN)
}

fn bench(bytes: &Arc<[u8]>, repeat: usize) -> Result<(usize, usize, f64, f64), String> {
    let options = RenderOptions::at(CLOCK);
    let (mut cold, mut warm, mut slides, mut size) = (Vec::new(), Vec::new(), 0, 0);
    for _ in 0..repeat.max(1) {
        let start = Instant::now();
        let package = Package::open(Arc::clone(bytes), &Limits::default()).map_err(|e| e.to_string())?;
        let deck = Deck::read(package).map_err(|e| e.to_string())?;
        let fonts = SlideFonts::of_deck(&deck);
        size = draw_all(&deck, &fonts, &options)?;
        cold.push(start.elapsed().as_secs_f64() * 1000.0);
        let start = Instant::now();
        draw_all(&deck, &fonts, &options)?;
        warm.push(start.elapsed().as_secs_f64() * 1000.0);
        slides = deck.slides().len();
    }
    #[allow(clippy::cast_precision_loss)]
    let per = slides.max(1) as f64;
    Ok((slides, size, median(cold) / per, median(warm) / per))
}

pub fn main(args: Vec<String>) {
    let repeat: usize = args
        .iter()
        .position(|a| a == "--repeat")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(5);
    let mut after_repeat = false;
    for path in &args {
        let skip = path.starts_with("--") || after_repeat;
        after_repeat = path == "--repeat";
        if skip {
            continue;
        }
        let result = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| bench(&Arc::from(b), repeat));
        match result {
            Ok((slides, size, cold, warm)) => println!(
                "{path}: {slides} slides, {size} SVG bytes: per slide cold {cold:.2} ms, warm {warm:.2} ms (medians of {repeat})"
            ),
            Err(e) => println!("{path}: {e}"),
        }
    }
}
