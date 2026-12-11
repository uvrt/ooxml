//! Owns: column widths as Excel counts them (xlsx-agent 0.1.43's `edit/layout.py`, measured in
//! Excel for Mac 16.106): a width given in characters as Excel stores it ([`stored_width`]),
//! a fitted one as AutoFit makes it ([`text_pixels`], [`fit_padding`], [`fitted_width`]), in
//! the widest digit of the workbook's default font ([`digit_width`], [`default_face`]), the
//! faces whose own advance widths are known ([`measurable`]: `ooxml-fonts`' [`own_metrics`])
//! and a number's text as AutoFit measures it ([`fit_text`]).
//!
//! **Widths** are characters of the default font's widest digit, as Excel's Column Width
//! dialog takes them: 12 is stored `12.83203125` in Calibri 11 (widest digit 6 px): the
//! characters times the digit's pixels, rounded, plus 5 px, over the digit's pixels,
//! truncated to 1/256 (ECMA-376 Part 1, 18.3.1.13). The widest digit is the default font's
//! digits' advance widths at its size, each rounded to whole pixels at 72 per inch.
//!
//! **Fitted widths**: a text's width `T` in pixels is the sum of its characters' advance
//! widths at the font's size, each rounded to whole pixels (bold widths for bold); Excel adds
//! `max(0, T // (5 * digit) - 2)` pixels; a number is as wide as its shown text has
//! characters, each the cell font's widest digit; then the cell font's padding (7 px for a
//! digit of 5 to 8 px, 2 px less below, 2 px more for every 4 px above), over the default
//! widest digit, truncated to 1/256.
//!
//! Must not: read or write a sheet (the tools do, through the writer).

mod shown;

pub use shown::fit_text;

use crate::items::local;
use ooxml_fonts::{office_metrics_for, own_metrics, OfficeFace};
use ooxml_xml::Element;

/// The pixels Excel adds to a width set by hand.
pub const PADDING: u32 = 5;
/// A sheet's base column width in characters when its `sheetFormatPr` gives none
/// (ECMA-376 Part 1, 18.3.1.81).
pub const BASE_COLUMN_WIDTH: u32 = 8;
/// ... and when the sheet has no `sheetFormatPr` at all (what Excel for Mac wrote).
pub const BASE_COLUMN_WIDTH_ABSENT: u32 = 10;
/// The widest a column is, in characters.
pub const MAX_WIDTH: f64 = 255.0;
/// The faces a refusal names as measured.
pub const MEASURED_FONTS: &str =
    "Calibri, Arial, Helvetica, Times New Roman, Courier New, Cambria, Aptos, Aptos Narrow, Aptos Display";

/// A cell's font as measured: name, size in points, bold.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// The family.
    pub name: String,
    /// Points.
    pub size: f64,
    /// Bold.
    pub bold: bool,
}

impl Face {
    /// A `font` element as a face (Calibri 11 where it names none, Excel's default of the
    /// ECMA-376 era).
    #[must_use]
    pub fn of(font: Option<&Element>) -> Face {
        let mut face = Face {
            name: "Calibri".into(),
            size: 11.0,
            bold: false,
        };
        for child in font.into_iter().flat_map(Element::child_elements) {
            match local(child) {
                "name" => {
                    if let Some(name) = child.attribute(None, "val").filter(|v| !v.is_empty()) {
                        name.clone_into(&mut face.name);
                    }
                }
                "sz" => {
                    if let Ok(size) = child.attribute(None, "val").unwrap_or("11").trim().parse::<f64>() {
                        face.size = size;
                    }
                }
                "b" => {
                    let on = child.attribute(None, "val").unwrap_or("1").trim().to_lowercase();
                    face.bold = !matches!(on.as_str(), "0" | "false");
                }
                _ => {}
            }
        }
        face
    }

    fn upright(&self) -> Face {
        Face {
            bold: false,
            ..self.clone()
        }
    }
}

/// Whether `name`'s own advance widths are known.
#[must_use]
pub fn measurable(name: &str) -> bool {
    own_metrics(name).is_some()
}

/// Whether [`digit_width`] can answer for `face` (its own widths, or a near face's).
#[must_use]
pub fn digit_known(face: &Face) -> bool {
    office_metrics_for(&face.name).is_some()
}

/// Each character's advance in points (= pixels at 72 per inch): the face's own widths, or
/// with `near` the ones it is measured with when it has none of its own.
fn advances(face: &Face, text: &str, near: bool) -> Vec<f64> {
    let table: Option<&OfficeFace> =
        own_metrics(&face.name).or_else(|| near.then(|| office_metrics_for(&face.name)).flatten());
    let Some(table) = table else {
        return Vec::new();
    };
    let bold = face.bold && table.has_bold_widths();
    let default = if bold {
        table.bold_default_width
    } else {
        table.default_width
    };
    let scale = face.size / f64::from(table.units_per_em.max(1));
    text.chars()
        .map(|c| f64::from(table.advance(c, bold).unwrap_or(default)) * scale)
        .collect()
}

#[allow(clippy::cast_possible_truncation)]
fn round(value: f64) -> i64 {
    // pixels: a few hundred at most
    (value + 0.5).floor() as i64
}

/// The widest digit's width in whole pixels (at least 1).
#[must_use]
pub fn digit_width(face: &Face) -> u32 {
    let widest = advances(face, "0123456789", true)
        .into_iter()
        .map(round)
        .max()
        .unwrap_or(1);
    u32::try_from(widest.max(1)).unwrap_or(1)
}

/// A text's width in pixels as AutoFit measures it, `digit` the default widest digit.
#[must_use]
pub fn text_pixels(face: &Face, text: &str, digit: u32) -> u32 {
    let total: i64 = advances(face, text, false).into_iter().map(round).sum();
    let total = u32::try_from(total.max(0)).unwrap_or(u32::MAX);
    widened(total, digit)
}

/// A number's width in pixels: each character of its shown text the cell font's widest digit.
#[must_use]
pub fn number_pixels(face: &Face, shown: &str, digit: u32) -> u32 {
    let count = u32::try_from(shown.chars().count()).unwrap_or(u32::MAX);
    widened(count.saturating_mul(digit_width(face)), digit)
}

fn widened(total: u32, digit: u32) -> u32 {
    total + (total / (5 * digit.max(1))).saturating_sub(2)
}

/// The pixels AutoFit adds to a text in `face`: 5, and 2 more for every 4 pixels of its own
/// upright widest digit past the first.
#[must_use]
pub fn fit_padding(face: &Face) -> u32 {
    let own = digit_width(&face.upright());
    5 + 2 * ((own - 1) / 4)
}

/// A fitted column's width in the file's unit, for content `pixels` wide.
#[must_use]
pub fn fitted_width(pixels: u32, digit: u32, padding: u32) -> f64 {
    truncated(f64::from(pixels + padding) / f64::from(digit.max(1)))
}

/// A width given in `characters` as Excel stores it.
#[must_use]
pub fn stored_width(characters: f64, digit: u32) -> f64 {
    let pixels = (characters * f64::from(digit) + 0.5).floor() + f64::from(PADDING);
    truncated(pixels / f64::from(digit.max(1)))
}

/// A stored width in characters to two places, as ECMA-376 Part 1, 18.3.1.13 translates it:
/// the column's pixels (`trunc(((256 * width + trunc(128 / digit)) / 256) * digit)`) less the
/// padding, over the widest digit's pixels; 0 for a column no wider than its padding. What
/// [`stored_width`] takes back: given these characters it stores the same width again.
#[must_use]
pub fn shown_width(stored: f64, digit: u32) -> f64 {
    let digit = f64::from(digit.max(1));
    let pixels = (((256.0 * stored + (128.0 / digit).trunc()) / 256.0) * digit).trunc();
    let characters = ((pixels - f64::from(PADDING)) / digit).max(0.0);
    (characters * 100.0 + 0.5).floor() / 100.0
}

fn truncated(value: f64) -> f64 {
    (value * 256.0).floor() / 256.0
}

/// The workbook's default font: the `Normal` style's (`cellStyleXfs` 0), from the
/// stylesheet's root (`None`: no stylesheet, Calibri 11).
#[must_use]
pub fn default_face(styles: Option<&Element>) -> Face {
    let font = styles.and_then(|root| {
        let number = root
            .child_elements()
            .find(|c| local(c) == "cellStyleXfs")
            .and_then(|base| base.child_elements().next())
            .and_then(|xf| xf.attribute(None, "fontId"))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        root.child_elements()
            .find(|c| local(c) == "fonts")
            .and_then(|fonts| fonts.child_elements().nth(number).cloned())
    });
    Face::of(font.as_deref())
}
