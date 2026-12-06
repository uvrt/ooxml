//! SmartArt geometry laid out by the layout interpreter against the cached drawing PowerPoint
//! saved (R3c-4b's case C2), over any folder of decks (a corpus kept outside the repository):
//! `diagram-geometry DECKS [-v]`. Prints each diagram's verdict (T1, T2 or off) with its
//! largest edge differences, each shape with `-v`, and the totals; fails where any is off.

use ooxml_oracle::slides_diagram_geometry::{compare_geometry, Verdict};
use ooxml_oracle::slides_diagrams::{decks, open};
use std::path::Path;
use std::process::ExitCode;

fn rect(r: &ooxml_drawingml::diagram::layout::Rect) -> String {
    format!("{:.0},{:.0} {:.0}x{:.0}", r.x, r.y, r.width, r.height)
}

pub fn main(args: Vec<String>) -> ExitCode {
    let Some(folder) = args.first() else {
        eprintln!("usage: diagram-geometry DECKS [-v]");
        return ExitCode::from(2);
    };
    let verbose = args.iter().any(|a| a == "-v");
    let (mut diagrams, mut within) = (0, 0);
    for path in decks(Path::new(folder)) {
        let Some(package) = open(&path) else { continue };
        for c in compare_geometry(&package) {
            diagrams += 1;
            let verdict = c.verdict();
            within += usize::from(verdict != Verdict::Off);
            let (x, y) = c
                .shapes
                .iter()
                .map(|s| s.worst())
                .fold((0.0_f64, 0.0_f64), |a, b| (a.0.max(b.0), a.1.max(b.1)));
            let step = c.shapes.iter().map(|s| s.font_step()).fold(0.0_f64, f64::max);
            println!(
                "{} {}: {verdict:?} ({} shapes; edges x {x:.0} y {y:.0} EMU; font {step}){}",
                path.display(),
                c.parts.data,
                c.shapes.len(),
                c.missing.as_deref().map(|m| format!(" {m}")).unwrap_or_default()
            );
            if verbose {
                for s in &c.shapes {
                    let ours = s.ours.as_ref();
                    println!(
                        "  {:18} saved {} tx {} sz {:?} | ours {} tx {} sz {:?}",
                        s.name,
                        rect(&s.saved.0),
                        s.saved.2.as_ref().map(rect).unwrap_or_default(),
                        s.saved.3,
                        ours.map(|o| rect(&o.frame)).unwrap_or_default(),
                        ours.and_then(|o| o.text.as_ref()).map(rect).unwrap_or_default(),
                        ours.and_then(|o| o.font_size)
                    );
                }
            }
        }
    }
    println!("{diagrams} diagrams, {within} within T1/T2");
    if within == diagrams {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
