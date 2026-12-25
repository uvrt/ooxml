//! Drawing every slide of a deck (`ooxml-slides-render`), timed: for each deck given, cold --
//! the package opened, read as a deck, its faces read and every slide drawn, from nothing --
//! then warm -- every slide drawn again over the same deck and faces -- `--repeat N` times (5
//! by default). With `--png BUNDLE` each slide is drawn as PNG too (`SlideRaster`, the deck's
//! embedded faces the slide names, then the font bundle's folder, as `render` draws it; a
//! raster made for a slide's faces is not timed and serves every later slide naming the same), from the slide drawn again with its
//! pictures by reference (that drawing not timed): cold with the bundle's faces read from nothing; warm over the same faces, each
//! slide drawn as one not seen before; and held, every slide drawn a third time, the
//! backdrops the warm pass kept drawn over (a slide drawn again unchanged, or after a slide
//! sharing its master and layout). PNGs are drawn at the slide's own size, or `--width N`
//! pixels wide (the slide budget is measured at 1280). Prints each deck's slides and SVG
//! bytes, the medians per slide in milliseconds, and with `--png` the megapixels a slide,
//! the warm milliseconds a megapixel, the PNG bytes a slide and a digest of every slide's
//! decoded pixels (one value to compare two builds' pixels by, whatever compressed them).
//! `--out DIR` also writes each slide's SVG and PNG, from the first cold pass, to
//! `DIR/<deck>-<slide>.svg` and `.png`.

use ooxml_fonts::FaceResolver;
use ooxml_opc::{Limits, Package};
use ooxml_oracle::pixels::{png_pixels, sha256_hex};
use ooxml_oracle::slides_text::CLOCK;
use ooxml_raster::Fit;
use ooxml_slides::Deck;
use ooxml_slides_layout::faces::{deck_faces, drawn_faces, KeptFaces};
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts, SlideRaster, SlideSvg};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Every slide drawn once.
#[derive(Default)]
struct Drawing {
    /// SVG bytes.
    svg_bytes: usize,
    svg_ms: f64,
    png_ms: f64,
    /// PNG bytes and pixels.
    png_bytes: usize,
    pixels: u64,
    /// The slides' pixels' digests run together.
    digests: String,
}

/// What a deck's slides are drawn as PNG with: the bundle's raster, and that raster with each
/// set of the deck's embedded faces a slide names, made once.
struct DeckRasters {
    host: Arc<SlideRaster>,
    faces: KeptFaces,
    made: RefCell<HashMap<BTreeSet<String>, Arc<SlideRaster>>>,
}

impl DeckRasters {
    fn of(&self, deck: &Deck, svg: &SlideSvg) -> Arc<SlideRaster> {
        let wanted = self.faces.wanted(&svg.families);
        if wanted.is_empty() {
            return Arc::clone(&self.host);
        }
        let mut made = self.made.borrow_mut();
        let raster = made
            .entry(wanted)
            .or_insert_with_key(|wanted| Arc::new(self.host.with_faces(&drawn_faces(deck, wanted))));
        Arc::clone(raster)
    }
}

/// Every slide drawn: SVG, and PNG where `raster` is given.
fn draw_all(
    deck: &Deck,
    fonts: &SlideFonts,
    options: &RenderOptions,
    raster: Option<&DeckRasters>,
    fit: Fit,
    write: Option<(&Path, &str)>,
) -> Result<Drawing, String> {
    let mut out = Drawing::default();
    for (number, entry) in (1..).zip(deck.slides()) {
        let file = |ext: &str| write.map(|(dir, stem)| dir.join(format!("{stem}-{number}.{ext}")));
        let start = Instant::now();
        let drawn = render_slide(deck, entry, fonts, options).map_err(|e| e.to_string())?;
        out.svg_ms += start.elapsed().as_secs_f64() * 1000.0;
        if let Some(svg) = drawn {
            out.svg_bytes += svg.svg.len();
            if let Some(path) = file("svg") {
                std::fs::write(path, svg.svg.as_bytes()).map_err(|e| e.to_string())?;
            }
            if let Some(raster) = raster {
                let by_reference = RenderOptions {
                    pictures_by_reference: true,
                    ..options.clone()
                };
                let slide = render_slide(deck, entry, fonts, &by_reference)
                    .map_err(|e| e.to_string())?
                    .ok_or("a slide drawn once is drawn again")?;
                let raster = raster.of(deck, &slide);
                let start = Instant::now();
                let png = raster.png_slide(&slide, fit).map_err(|e| e.to_string())?;
                out.png_ms += start.elapsed().as_secs_f64() * 1000.0;
                out.png_bytes += png.len();
                if let Some(path) = file("png") {
                    std::fs::write(path, &png).map_err(|e| e.to_string())?;
                }
                let pixels = png_pixels(&png);
                out.pixels += png_size(&pixels);
                out.digests.push_str(&pixels);
            }
        }
    }
    Ok(out)
}

/// The pixel count `png_pixels` wrote (`WxH:...`), 0 where it did not decode.
fn png_size(pixels: &str) -> u64 {
    let size = pixels.split(':').next().unwrap_or_default();
    let mut sides = size.split('x').map(|n| n.parse::<u64>().unwrap_or(0));
    sides.next().unwrap_or(0) * sides.next().unwrap_or(0)
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times.get(times.len() / 2).copied().unwrap_or(f64::NAN)
}

/// Per slide, medians: SVG cold and warm, PNG cold, warm and held.
struct Timing {
    slides: usize,
    bytes: usize,
    svg: (f64, f64),
    png: Option<(f64, f64, f64)>,
    /// PNG bytes and pixels, per slide.
    png_bytes: usize,
    pixels: u64,
    /// The start of the digest of every slide's pixels (`-` without PNG).
    digest: String,
}

fn bench(
    bytes: &Arc<[u8]>,
    repeat: usize,
    bundle: Option<&Path>,
    fit: Fit,
    write: Option<(&Path, &str)>,
) -> Result<Timing, String> {
    let options = RenderOptions::at(CLOCK);
    let mut times: [Vec<f64>; 5] = Default::default();
    let (mut slides, mut size, mut digest) = (0, 0, String::new());
    let (mut png_bytes, mut pixels) = (0, 0);
    for pass in 0..repeat.max(1) {
        let start = Instant::now();
        let package = Package::open(Arc::clone(bytes), &Limits::default()).map_err(|e| e.to_string())?;
        let deck = Deck::read(package).map_err(|e| e.to_string())?;
        let faces = deck_faces(&deck, None);
        let office = ooxml_fonts::testing::repo_office();
        let fonts = SlideFonts::of_faces(
            &Arc::new(FaceResolver::new(faces.tables(), office.clone(), None)),
            office,
        );
        let faces = KeptFaces::of(&faces);
        let opened = start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        let raster = bundle.map(|folder| DeckRasters {
            host: Arc::new(SlideRaster::folders(&[folder.to_path_buf()], false)),
            faces,
            made: RefCell::default(),
        });
        let faces = start.elapsed().as_secs_f64() * 1000.0;
        let cold = draw_all(
            &deck,
            &fonts,
            &options,
            raster.as_ref(),
            fit,
            write.filter(|_| pass == 0),
        )?;
        size = cold.svg_bytes;
        let warm = draw_all(&deck, &fonts, &options, raster.as_ref(), fit, None)?;
        let held = match raster.as_ref() {
            Some(raster) => draw_all(&deck, &fonts, &options, Some(raster), fit, None)?,
            None => Drawing::default(),
        };
        if warm.digests != cold.digests || (raster.is_some() && held.digests != warm.digests) {
            return Err("a slide drawn again draws other pixels".into());
        }
        digest = sha256_hex(warm.digests.as_bytes()).chars().take(16).collect();
        (png_bytes, pixels) = (warm.png_bytes, warm.pixels);
        let values = [
            opened + cold.svg_ms,
            warm.svg_ms,
            faces + cold.png_ms,
            warm.png_ms,
            held.png_ms,
        ];
        for (list, value) in times.iter_mut().zip(values) {
            list.push(value);
        }
        slides = deck.slides().len();
    }
    #[allow(clippy::cast_precision_loss)]
    let per = slides.max(1) as f64;
    let [svg_cold, svg_warm, png_cold, png_warm, png_held] = times.map(|t| median(t) / per);
    Ok(Timing {
        slides,
        bytes: size,
        svg: (svg_cold, svg_warm),
        png: bundle.map(|_| (png_cold, png_warm, png_held)),
        png_bytes: png_bytes / slides.max(1),
        pixels: pixels / u64::try_from(slides.max(1)).unwrap_or(1),
        digest,
    })
}

pub fn main(args: Vec<String>) {
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
    let repeat: usize = value("--repeat").and_then(|n| n.parse().ok()).unwrap_or(5);
    let bundle = value("--png").map(PathBuf::from);
    let out = value("--out").map(PathBuf::from);
    let fit = value("--width")
        .and_then(|n| n.parse().ok())
        .map_or(Fit::Original, Fit::Width);
    let mut after_flag = false;
    for path in &args {
        let skip = path.starts_with("--") || after_flag;
        after_flag = matches!(path.as_str(), "--repeat" | "--png" | "--width" | "--out");
        if skip {
            continue;
        }
        let result = std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| {
            let stem = Path::new(path)
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            let write = out.as_deref().map(|dir| (dir, stem.as_str()));
            bench(&Arc::from(b), repeat, bundle.as_deref(), fit, write)
        });
        match result {
            Ok(t) => {
                let png = t
                    .png
                    .map(|(cold, warm, held)| {
                        #[allow(clippy::cast_precision_loss)]
                        let megapixels = t.pixels as f64 / 1e6;
                        format!(
                            "; PNG {megapixels:.2} Mpx, cold {cold:.2} ms, warm {warm:.2} ms ({:.1} ms/Mpx), held {held:.2} ms, {} bytes, digest {}",
                            warm / megapixels,
                            t.png_bytes,
                            t.digest
                        )
                    })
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
