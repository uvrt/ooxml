//! SmartArt drawings made by the interpreter against the cached drawings PowerPoint saved
//! (R3c-4b's cases C2-C4 at T0), over any folder of decks:
//! `diagram-drawing DECKS [-v] [--png BUNDLE OUT]`. Prints each diagram's verdict (T0, off,
//! or not made: a layout 4c lays out) with its structural differences, the fields the geometry and fitted size drive with
//! `-v`, and the totals; fails where any is off. With `--png`, each slide with a diagram is
//! drawn 1280 px wide (`--width N`: N px; fallback faces from `BUNDLE`) as cached and as made, to
//! `OUT/<deck>-<slide>-{cached,made}.png` (pixels (a)). `diagram-drawing --pair REF INPUT`
//! compares the drawings made for deck `INPUT` with those PowerPoint saved in `REF` (case C4:
//! an edited deck and PowerPoint's save of it).

use ooxml_opc::Package;
use ooxml_oracle::slides_diagram_drawing::{compare_made, dropped, DrawingCompared};
use ooxml_oracle::slides_diagrams::{decks, open};
use ooxml_oracle::slides_text::CLOCK;
use ooxml_raster::Fit;
use ooxml_slides::Deck;
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts, SlideRaster};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Slide `number` of `package` drawn as PNG `width` px wide.
fn png(package: &Package, number: usize, raster: &SlideRaster, width: u32) -> Result<Vec<u8>, String> {
    let deck = Deck::read(package.clone()).map_err(|e| e.to_string())?;
    let entry = deck.slides().get(number - 1).ok_or("no such slide")?;
    let options = RenderOptions {
        pictures_by_reference: true,
        ..RenderOptions::at(CLOCK)
    };
    let slide = render_slide(
        &deck,
        entry,
        &SlideFonts::of_deck(&deck, ooxml_fonts::testing::repo_office()),
        &options,
    )
    .map_err(|e| e.to_string())?
    .ok_or("the slide reads as nothing")?;
    raster.png_slide(&slide, Fit::Width(width)).map_err(|e| e.to_string())
}

/// One diagram's verdict, its structural differences, and with `verbose` its sized fields.
fn report(deck: &str, c: &DrawingCompared, verbose: bool) {
    let verdict = match (c.made, c.t0()) {
        (None, _) => "not made",
        (_, true) => "T0",
        _ => "off",
    };
    println!(
        "{deck} slide {}: {verdict} ({} shapes, made {:?}; {} sized fields)",
        c.slide,
        c.cached,
        c.made,
        c.sized.values().map(|(n, _)| n).sum::<usize>()
    );
    for (field, (count, first)) in &c.structure {
        println!("  {field} x{count}: {first}");
    }
    if verbose {
        for (field, (count, first)) in &c.sized {
            println!("  sized {field} x{count}: {first}");
        }
    }
}

pub fn main(args: Vec<String>) -> ExitCode {
    let Some(folder) = args.first() else {
        eprintln!("usage: diagram-drawing (DECKS | --pair REF INPUT) [-v] [--png BUNDLE OUT [--width N]]");
        return ExitCode::from(2);
    };
    let verbose = args.iter().any(|a| a == "-v");
    let pairs: Vec<(PathBuf, PathBuf)> = match args.as_slice() {
        [flag, reference, input, ..] if flag == "--pair" => vec![(reference.into(), input.into())],
        _ => decks(Path::new(folder)).into_iter().map(|p| (p.clone(), p)).collect(),
    };
    let pngs = args.iter().position(|a| a == "--png").and_then(|i| {
        let bundle = PathBuf::from(args.get(i + 1)?);
        Some((SlideRaster::folders(&[bundle], false), PathBuf::from(args.get(i + 2)?)))
    });
    let width = args
        .iter()
        .position(|a| a == "--width")
        .and_then(|i| args.get(i + 1)?.parse().ok())
        .unwrap_or(1280);
    let (mut diagrams, mut held, mut unmade) = (0, 0, 0);
    for (reference, input) in pairs {
        let (Some(cached), Some(made)) = (open(&reference), open(&input)) else {
            continue;
        };
        let compared = match compare_made(&cached, &made) {
            Ok(c) => c,
            Err(e) => {
                println!("{}: {e}", input.display());
                diagrams += 1;
                continue;
            }
        };
        let stem = input
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut drawn = Vec::new();
        for c in &compared {
            diagrams += 1;
            held += usize::from(c.t0());
            unmade += usize::from(c.made.is_none());
            report(&input.display().to_string(), c, verbose);
            let Some((raster, out)) = &pngs else { continue };
            if drawn.contains(&c.slide) {
                continue;
            }
            drawn.push(c.slide);
            for (tag, p) in [("cached", Ok(cached.clone())), ("made", dropped(&made))] {
                let written = p.and_then(|p| png(&p, c.slide, raster, width)).and_then(|bytes| {
                    std::fs::write(out.join(format!("{stem}-{}-{tag}.png", c.slide)), bytes).map_err(|e| e.to_string())
                });
                if let Err(e) = written {
                    println!("  png {tag}: {e}");
                }
            }
        }
    }
    println!("{diagrams} diagrams, {held} at T0, {unmade} not made");
    if held + unmade == diagrams {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
