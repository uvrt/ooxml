//! A deck's SmartArt drawings made by the interpreter (`ooxml-slides-layout`'s `diagram`,
//! for a diagram without a cached drawing) against the cached drawings PowerPoint saved
//! (R3c-4b's cases C2-C4 at T0): the deck resolved as it is and with every cached drawing
//! dropped, each diagram's shapes compared in z-order, field by field in the resolved model's
//! form ([`crate::slides_model`]). A field the geometry or the fitted size drives (frames,
//! text margins, font sizes and what follows them: indents, tab stops) is T1/T2's
//! (`slides_diagram_geometry`) and counted apart. Used by the repository's decks' test and by
//! `diagram-drawing` over any folder of decks.

use crate::slides_model::{element_json, walk};
use ooxml_fonts::testing::repo_office;
use ooxml_opc::Package;
use ooxml_slides::Deck;
use ooxml_slides_layout::{resolve_slide, Element, Kind};
use std::collections::BTreeMap;

/// The fields T0 leaves to the geometry and the fitted size.
const SIZED: [&str; 7] = [
    "transform",
    "text.properties.margin_",
    "font_size",
    "margin_left",
    "indent",
    "tab_stops",
    "default_tab_size",
];

/// One diagram's made drawing against its cached one.
#[derive(Debug, Clone, Default)]
pub struct DrawingCompared {
    /// Its slide, 1-based.
    pub slide: usize,
    /// The shapes PowerPoint's drawing has.
    pub cached: usize,
    /// The shapes ours has (`None`: nothing was made, the frame stays empty).
    pub made: Option<usize>,
    /// Differences T0 holds to, by folded field: their count and the first's place and values.
    pub structure: BTreeMap<String, (usize, String)>,
    /// Differences the geometry or the fitted size drives, by folded field: their count and
    /// the first's place and values.
    pub sized: BTreeMap<String, (usize, String)>,
}

impl DrawingCompared {
    /// Whether T0 holds: the same shapes in the same order, every structural field equal.
    #[must_use]
    pub fn t0(&self) -> bool {
        self.made == Some(self.cached) && self.structure.is_empty()
    }
}

/// `package` with every cached diagram drawing dropped.
///
/// # Errors
/// The package's error for a part it cannot drop.
pub fn dropped(package: &Package) -> Result<Package, String> {
    let mut out = package.clone();
    for name in package.part_names() {
        if name.starts_with("ppt/diagrams/drawing") {
            out = out.without(&name).map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

/// The diagrams a slide shows, in drawing order (groups walked).
fn diagrams(elements: &[Element], out: &mut Vec<Vec<Element>>) {
    for e in elements {
        match &e.kind {
            Kind::Diagram(look) => out.push(look.children.clone()),
            Kind::Frame(what) if what == "diagram" => out.push(Vec::new()),
            Kind::Group { children, .. } => diagrams(children, out),
            _ => {}
        }
    }
}

/// Each slide's diagrams (their drawn shapes), by slide number.
type SlideDiagrams = Vec<(usize, Vec<Vec<Element>>)>;

/// Each slide's diagrams of `deck`, by slide number.
fn per_slide(deck: &Deck) -> Result<SlideDiagrams, String> {
    let mut out = Vec::new();
    for (number, entry) in deck.slides().iter().enumerate() {
        let Some(slide) = resolve_slide(deck, repo_office(), entry).map_err(|e| e.to_string())? else {
            continue;
        };
        let mut found = Vec::new();
        diagrams(&slide.elements, &mut found);
        if !found.is_empty() {
            out.push((number + 1, found));
        }
    }
    Ok(out)
}

/// Every diagram of `package` with a cached drawing, its made drawing compared.
///
/// # Errors
/// The package's or the deck's error for a part it cannot read.
pub fn compare_drawings(package: &Package) -> Result<Vec<DrawingCompared>, String> {
    compare_made(package, &dropped(package)?)
}

/// Every diagram of `reference` with a cached drawing against the drawing made for the same
/// diagram of `input` (`reference` dropped, or the deck an edit dropped it from: case C4).
///
/// # Errors
/// The package's or the deck's error for a part it cannot read.
pub fn compare_made(reference: &Package, input: &Package) -> Result<Vec<DrawingCompared>, String> {
    let cached = per_slide(&Deck::read(reference.clone()).map_err(|e| e.to_string())?)?;
    let made = per_slide(&Deck::read(dropped(input)?).map_err(|e| e.to_string())?)?;
    let made: BTreeMap<usize, Vec<Vec<Element>>> = made.into_iter().collect();
    let mut out = Vec::new();
    for (slide, diagrams) in cached {
        for (index, shapes) in diagrams.iter().enumerate() {
            if shapes.is_empty() {
                continue;
            }
            let ours = made.get(&slide).and_then(|d| d.get(index)).filter(|d| !d.is_empty());
            let mut compared = DrawingCompared {
                slide,
                cached: shapes.len(),
                made: ours.map(Vec::len),
                ..DrawingCompared::default()
            };
            for (n, (a, b)) in shapes.iter().zip(ours.into_iter().flatten()).enumerate() {
                let mut found = Vec::new();
                walk(
                    &element_json(a),
                    &element_json(b),
                    &mut Vec::new(),
                    &n.to_string(),
                    &mut found,
                );
                for (field, at, x, y) in found {
                    let into = if SIZED.iter().any(|s| field.contains(s)) {
                        &mut compared.sized
                    } else {
                        &mut compared.structure
                    };
                    into.entry(field).or_insert((0, format!("{at}: {x} | {y}"))).0 += 1;
                }
            }
            out.push(compared);
        }
    }
    Ok(out)
}
