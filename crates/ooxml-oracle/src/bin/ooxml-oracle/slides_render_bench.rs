//! Drawing every slide of a deck (`ooxml-slides-render`), timed: for each deck given, cold --
//! the package opened, read as a deck, its faces read and every slide drawn, from nothing --
//! then warm -- every slide drawn again over the same deck and faces -- `--repeat N` times (5
//! by default). With `--png BUNDLE` each slide is drawn as PNG too (`SlideRaster`, the font
//! bundle's folder), from the slide drawn again with its pictures by reference (that drawing
//! not timed): cold with the bundle's faces read from nothing, warm over the same faces.
//! PNGs are drawn at the slide's own size, or `--width N` pixels wide (the slide budget is
//! measured at 1280). Prints each deck's slides and SVG bytes, the medians per slide in milliseconds, and with
//! `--png` a digest of every slide's PNG (one value to compare two builds' pixels by).

use ooxml_opc::{Limits, Package};
use ooxml_oracle::pixels::sha256_hex;
use ooxml_oracle::slides_text::CLOCK;
use ooxml_raster::Fit;
use ooxml_slides::Deck;
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts, SlideRaster};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Every slide drawn: SVG bytes, the milliseconds spent on SVG and on PNG, and the
/// slides' PNGs' digests run together.
fn draw_all(
    deck: &Deck,
    fonts: &SlideFonts,
    options: &RenderOptions,
    raster: Option<&SlideRaster>,
    fit: Fit,
) -> Result<(usize, f64, f64, String), String> {
    let (mut bytes, mut svg_ms, mut png_ms, mut digests) = (0, 0.0, 0.0, String::new());
    for entry in deck.slides() {
        let start = Instant::now();
        let drawn = render_slide(deck, entry, fonts, options).map_err(|e| e.to_string())?;
        svg_ms += start.elapsed().as_secs_f64() * 1000.0;
        if let Some(svg) = drawn {
            bytes += svg.svg.len();
            if let Some(raster) = raster {
                let by_reference = RenderOptions {
                    pictures_by_reference: true,
                    ..options.clone()
                };
                let slide = render_slide(deck, entry, fonts, &by_reference)
                    .map_err(|e| e.to_string())?
                    .ok_or("a slide drawn once is drawn again")?;
                let start = Instant::now();
                let png = raster.png_slide(&slide, fit).map_err(|e| e.to_string())?;
                png_ms += start.elapsed().as_secs_f64() * 1000.0;
                digests.push_str(&sha256_hex(&png));
            }
        }
    }
    Ok((bytes, svg_ms, png_ms, digests))
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times.get(times.len() / 2).copied().unwrap_or(f64::NAN)
}

/// Per slide, medians: SVG cold and warm, PNG cold and warm.
struct Timing {
    slides: usize,
    bytes: usize,
    svg: (f64, f64),
    png: Option<(f64, f64)>,
    /// The start of the digest of every slide's PNG (`-` without PNG).
    digest: String,
}

fn bench(bytes: &Arc<[u8]>, repeat: usize, bundle: Option<&Path>, fit: Fit) -> Result<Timing, String> {
    let options = RenderOptions::at(CLOCK);
    let mut times: [Vec<f64>; 4] = Default::default();
    let (mut slides, mut size, mut digest) = (0, 0, String::new());
    for _ in 0..repeat.max(1) {
        let start = Instant::now();
        let package = Package::open(Arc::clone(bytes), &Limits::default()).map_err(|e| e.to_string())?;
        let deck = Deck::read(package).map_err(|e| e.to_string())?;
        let fonts = SlideFonts::of_deck(&deck);
        let opened = start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        let raster = bundle.map(|folder| SlideRaster::folders(&[folder.to_path_buf()], false));
        let faces = start.elapsed().as_secs_f64() * 1000.0;
        let (bytes, svg, png, _) = draw_all(&deck, &fonts, &options, raster.as_ref(), fit)?;
        size = bytes;
        let (_, svg_warm, png_warm, digests) = draw_all(&deck, &fonts, &options, raster.as_ref(), fit)?;
        digest = sha256_hex(digests.as_bytes()).chars().take(16).collect();
        for (list, value) in times.iter_mut().zip([opened + svg, svg_warm, faces + png, png_warm]) {
            list.push(value);
        }
        slides = deck.slides().len();
    }
    #[allow(clippy::cast_precision_loss)]
    let per = slides.max(1) as f64;
    let [svg_cold, svg_warm, png_cold, png_warm] = times.map(|t| median(t) / per);
    Ok(Timing {
        slides,
        bytes: size,
        svg: (svg_cold, svg_warm),
        png: bundle.map(|_| (png_cold, png_warm)),
        digest,
    })
}

pub fn main(args: Vec<String>) {
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
    let repeat: usize = value("--repeat").and_then(|n| n.parse().ok()).unwrap_or(5);
    let bundle = value("--png").map(PathBuf::from);
    let fit = value("--width")
        .and_then(|n| n.parse().ok())
        .map_or(Fit::Original, Fit::Width);
    let mut after_flag = false;
    for path in &args {
        let skip = path.starts_with("--") || after_flag;
        after_flag = path == "--repeat" || path == "--png" || path == "--width";
        if skip {
            continue;
        }
        let result = std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| bench(&Arc::from(b), repeat, bundle.as_deref(), fit));
        match result {
            Ok(t) => {
                let png = t
                    .png
                    .map(|(cold, warm)| format!("; PNG cold {cold:.2} ms, warm {warm:.2} ms, digest {}", t.digest))
                    .unwrap_or_default();
                println!(
                    "{path}: {} slides, {} SVG bytes: per slide SVG cold {:.2} ms, warm {:.2} ms{png} (medians of {repeat})",
                    t.slides, t.bytes, t.svg.0, t.svg.1
                );
            }
            Err(e) => println!("{path}: {e}"),
        }
    }
}
