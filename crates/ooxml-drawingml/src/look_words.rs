//! Owns: the words that say a look as the file states it -- `fill accent2`,
//! `line #DDE5DF 0.75`, `text bg1 bold` -- one language for a shape's look and for each region of
//! a table style. A piece is a word and what follows it, apart by spaces; a look is its pieces
//! ([`joined`]), apart by `; `. A colour is written as the tools take one (`tx1 lumMod=75%`,
//! `#1F4E79`), a width and a size in points.
//!
//! Must not: resolve a colour, read XML (`crate::read`), or know what the look is of (its caller
//! names a shape or a region).

use crate::source::{Fill, GradientFill, GradientKind, GradientStop, Outline};
use crate::table_styles::Border;
use ooxml_base::pyfmt::general;
use ooxml_colour::SourceColour;

/// Colour transforms written as a percentage (OOXML states them in 1/1000 percent).
pub const PERCENT: [&str; 20] = [
    "lumMod", "lumOff", "tint", "shade", "alpha", "alphaMod", "alphaOff", "satMod", "satOff", "sat", "lum", "red",
    "green", "blue", "redMod", "greenMod", "blueMod", "redOff", "greenOff", "blueOff",
];
const EMU_PER_POINT: f64 = 12_700.0;
/// 1/60000 degree, as an angle is stated.
const PER_DEGREE: f64 = 60_000.0;

/// A look's pieces as one string.
#[must_use]
pub fn joined(pieces: &[String]) -> String {
    pieces.join("; ")
}

/// A colour as stated: `#` and the value of an sRGB colour, a scheme slot or system colour's name,
/// then its transforms.
#[must_use]
pub fn colour(colour: &SourceColour) -> String {
    let mut parts = vec![match colour {
        SourceColour::Srgb { hex, .. } => format!("#{hex}"),
        SourceColour::Scheme { slot, .. } => slot.clone(),
        SourceColour::System { value, .. } => value.clone(),
    }];
    for transform in colour.transforms() {
        let name = transform.kind.name();
        if transform.kind.valueless() {
            parts.push(name.to_owned());
        } else if PERCENT.contains(&name) {
            parts.push(format!("{name}={}%", general(transform.value / 1000.0, 6)));
        } else {
            parts.push(format!("{name}={}", general(transform.value, 17)));
        }
    }
    parts.join(" ")
}

/// `fill accent2`, `fill none`, `fill accent1 > accent2 90`.
#[must_use]
pub fn fill(fill: &Fill) -> String {
    format!("fill {}", paint(fill))
}

/// `line #DDE5DF 0.75`, `line none`; `side` in the place of `line` for an edge of a table
/// (`inside_h #C9D6CD 0.75`). A dash follows by its name; a width that is not stated is left out.
#[must_use]
pub fn line(side: &str, outline: &Outline) -> String {
    let mut parts = vec![side.to_owned()];
    match &outline.fill {
        Some(Fill::None) => return format!("{side} none"),
        Some(stated) => parts.push(paint(stated)),
        None => {}
    }
    parts.extend(outline.width.map(|width| general(width / EMU_PER_POINT, 4)));
    parts.extend(outline.dash.clone().filter(|dash| dash != "solid"));
    parts.join(" ")
}

/// A table style's edge: its line ([`line`]), or `theme` for one of the theme's lines.
#[must_use]
pub fn edge(side: &str, border: &Border) -> String {
    match border {
        Border::Line(outline) => line(side, outline),
        Border::Reference(reference) if reference.idx == 0 => format!("{side} none"),
        Border::Reference(_) => format!("{side} theme"),
    }
}

/// `text tx1 32 bold`: what is stated of the colour, the size (points), bold and italic; `None`
/// where nothing is. Bold or italic stated as off is `not bold`, `not italic`.
#[must_use]
pub fn text(
    colour: Option<&SourceColour>,
    size: Option<f64>,
    bold: Option<bool>,
    italic: Option<bool>,
) -> Option<String> {
    let mut parts: Vec<String> = colour.map(self::colour).into_iter().collect();
    parts.extend(size.map(|size| general(size, 6)));
    for (stated, word) in [(bold, "bold"), (italic, "italic")] {
        parts.extend(stated.map(|on| if on { word.to_owned() } else { format!("not {word}") }));
    }
    (!parts.is_empty()).then(|| format!("text {}", parts.join(" ")))
}

/// What a fill or a line is painted with.
fn paint(fill: &Fill) -> String {
    match fill {
        Fill::Solid(solid) => colour(solid),
        Fill::None => "none".to_owned(),
        Fill::Gradient(gradient) => stops(gradient),
        Fill::Image(_) => "picture".to_owned(),
        Fill::Pattern(_) => "pattern".to_owned(),
        Fill::Group => "group".to_owned(),
    }
}

/// `accent1 > accent2 75% > accent3 90`: the stops' colours, with where one stands if the stops
/// are not evenly spread there, then the angle in degrees, or `radial`.
fn stops(gradient: &GradientFill) -> String {
    #[allow(clippy::cast_precision_loss, reason = "a gradient has few stops")]
    let even = |n: usize| n as f64 / gradient.stops.len().saturating_sub(1).max(1) as f64;
    let stop = |(n, stop): (usize, &GradientStop)| {
        let mut said = colour(&stop.colour);
        if (stop.position - even(n)).abs() > 0.005 {
            said.push_str(&format!(" {}%", general(stop.position * 100.0, 4)));
        }
        said
    };
    let colours: Vec<String> = gradient.stops.iter().enumerate().map(stop).collect();
    let way = match gradient.kind {
        GradientKind::Linear => general(gradient.angle / PER_DEGREE, 6),
        GradientKind::Radial => "radial".to_owned(),
    };
    format!("{} {way}", colours.join(" > "))
}

#[cfg(test)]
mod tests;
