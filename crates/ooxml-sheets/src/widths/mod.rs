//! Owns: column widths as Excel counts them (xlsx-agent 0.1.43's `edit/layout.py`, measured in
//! Excel for Mac 16.106): a width given in characters as Excel stores it ([`stored_width`]),
//! a fitted one as AutoFit makes it ([`text_pixels`], [`fit_padding`], [`fitted_width`]), in
//! the widest digit of the workbook's default font ([`digit_width`], [`default_face`]), the
//! faces whose own advance widths are known ([`measurable`]: `ooxml-fonts`' `OfficeTables::own_metrics`)
//! and a number's text as AutoFit measures it ([`fit_text`]).
//!
//! **Widths** are characters of the default font's widest digit, as Excel's Column Width
//! dialog takes them: 12 is stored `12.83203125` in Calibri 11 (widest digit 6 px): the
//! characters times the digit's pixels, rounded, plus 5 px, over the digit's pixels,
//! truncated to 1/256 (ECMA-376 Part 1, 18.3.1.13). Under one character the column is the
//! characters times the digit and its padding, rounded, with no padding added. The widest
//! digit is the default font's digits' advance widths at its size, each rounded to whole
//! pixels at [`PIXELS_PER_INCH`]. Measured in Excel for Mac 16.106 for Calibri 11 and 14,
//! Aptos 11, Arial 10 and Times New Roman 12 (`ooxml-oracle`'s
//! `excel/observations/widths-excel.json`; decision xlsx-column-width-unit-2026-12-11: the
//! Mac's 72 pixels per inch, Windows' 96 is not measured).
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
use ooxml_base::Style;
use ooxml_fonts::{OfficeFace, OfficeTables};
use ooxml_xml::Element;

/// The pixels Excel adds to a width set by hand.
pub const PADDING: u32 = 5;
/// The screen's pixels per inch the widths are counted in: a font's advance at its size in
/// points is this many pixels per 72 (Excel for Mac: 72, one pixel a point; decision
/// xlsx-column-width-unit-2026-12-11). Every pixel count of this module follows from it.
pub const PIXELS_PER_INCH: f64 = 72.0;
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

/// Whether `name`'s own advance widths are known (in `office`).
#[must_use]
pub fn measurable(office: &OfficeTables, name: &str) -> bool {
    office.own_metrics(name).is_some()
}

/// Whether [`digit_width`] can answer for `face` (its own widths, or a near face's).
#[must_use]
pub fn digit_known(office: &OfficeTables, face: &Face) -> bool {
    office.metrics_for(&face.name).is_some()
}

/// Each character's advance in pixels at [`PIXELS_PER_INCH`]: the face's own widths, or
/// with `near` the ones it is measured with when it has none of its own.
fn advances(office: &OfficeTables, face: &Face, text: &str, near: bool) -> Vec<f64> {
    let table: Option<&OfficeFace> = office
        .own_metrics(&face.name)
        .or_else(|| near.then(|| office.metrics_for(&face.name)).flatten());
    let Some(table) = table else {
        return Vec::new();
    };
    let bold = face.bold && table.has_bold_widths();
    let default = if bold {
        table.bold_default_width
    } else {
        table.default_width
    };
    let scale = face.size * (PIXELS_PER_INCH / 72.0) / f64::from(table.units_per_em.max(1));
    text.chars()
        .map(|c| f64::from(table.advance(c, Style::new(bold, false)).unwrap_or(default)) * scale)
        .collect()
}

#[allow(clippy::cast_possible_truncation)]
fn round(value: f64) -> i64 {
    // pixels: a few hundred at most
    (value + 0.5).floor() as i64
}

/// The widest digit's width in whole pixels (at least 1).
#[must_use]
pub fn digit_width(office: &OfficeTables, face: &Face) -> u32 {
    let widest = advances(office, face, "0123456789", true)
        .into_iter()
        .map(round)
        .max()
        .unwrap_or(1);
    u32::try_from(widest.max(1)).unwrap_or(1)
}

/// A text's width in pixels as AutoFit measures it, `digit` the default widest digit.
#[must_use]
pub fn text_pixels(office: &OfficeTables, face: &Face, text: &str, digit: u32) -> u32 {
    let total: i64 = advances(office, face, text, false).into_iter().map(round).sum();
    let total = u32::try_from(total.max(0)).unwrap_or(u32::MAX);
    widened(total, digit)
}

/// A number's width in pixels: each character of its shown text the cell font's widest digit.
#[must_use]
pub fn number_pixels(office: &OfficeTables, face: &Face, shown: &str, digit: u32) -> u32 {
    let count = u32::try_from(shown.chars().count()).unwrap_or(u32::MAX);
    widened(count.saturating_mul(digit_width(office, face)), digit)
}

fn widened(total: u32, digit: u32) -> u32 {
    total + (total / (5 * digit.max(1))).saturating_sub(2)
}

/// The pixels AutoFit adds to a text in `face`: 5, and 2 more for every 4 pixels of its own
/// upright widest digit past the first.
#[must_use]
pub fn fit_padding(office: &OfficeTables, face: &Face) -> u32 {
    let own = digit_width(office, &face.upright());
    5 + 2 * ((own - 1) / 4)
}

/// A fitted column's width in the file's unit, for content `pixels` wide.
#[must_use]
pub fn fitted_width(pixels: u32, digit: u32, padding: u32) -> f64 {
    truncated(f64::from(pixels + padding) / f64::from(digit.max(1)))
}

/// A width given in `characters` as Excel stores it: the column's pixels over the digit's,
/// truncated to 1/256. From one character on, the pixels are the characters times the digit,
/// rounded, plus [`PADDING`] (8.43 in a 6 px digit: 51 + 5 = 56 px, `9.33203125`); under one,
/// the characters times the digit and its padding, rounded (0.5 in a 6 px digit: 6 px, `1`).
#[must_use]
pub fn stored_width(characters: f64, digit: u32) -> f64 {
    let digit = digit.max(1);
    let pixels = if characters < 1.0 {
        (characters * f64::from(digit + PADDING) + 0.5).floor()
    } else {
        (characters * f64::from(digit) + 0.5).floor() + f64::from(PADDING)
    };
    truncated(pixels / f64::from(digit))
}

/// A stored width in characters to two places, as Excel reads it: the column's pixels
/// (`trunc(((256 * width + trunc(128 / digit)) / 256) * digit)`, ECMA-376 Part 1, 18.3.1.13)
/// less the padding, over the widest digit's pixels; a column narrower than one character
/// (fewer pixels than the digit and its padding) is its pixels over those (`0.5` in a 6 px
/// digit: 3 px, 0.27). What [`stored_width`] takes back: given these characters it stores
/// the same width again.
#[must_use]
pub fn shown_width(stored: f64, digit: u32) -> f64 {
    let pixels = column_pixels(stored, digit);
    let digit = f64::from(digit.max(1));
    let padding = f64::from(PADDING);
    let characters = if pixels < digit + padding {
        pixels / (digit + padding)
    } else {
        (pixels - padding) / digit
    };
    (characters * 100.0 + 0.5).floor() / 100.0
}

/// A stored width's pixels on screen (ECMA-376 Part 1, 18.3.1.13): what Excel's object model
/// gives as a column's `width` in points on the Mac.
#[must_use]
pub fn column_pixels(stored: f64, digit: u32) -> f64 {
    let digit = f64::from(digit.max(1));
    (((256.0 * stored.max(0.0) + (128.0 / digit).trunc()) / 256.0) * digit).trunc()
}

/// A sheet's default column width as stored, from its `sheetFormatPr`'s `defaultColWidth`
/// and `baseColWidth` (`present`: the sheet has a `sheetFormatPr`): `defaultColWidth` where
/// it is a number, else `baseColWidth` characters ([`BASE_COLUMN_WIDTH`], or
/// [`BASE_COLUMN_WIDTH_ABSENT`] without a `sheetFormatPr`) as [`stored_width`] stores them.
/// Measured: `baseColWidth="8"` is a column of `8 * digit + 5` pixels, not rounded up.
#[must_use]
pub fn sheet_default_width(default_width: Option<&str>, base: Option<&str>, present: bool, digit: u32) -> f64 {
    if let Some(width) = default_width.and_then(|w| w.trim().parse::<f64>().ok()) {
        return width;
    }
    let base = base
        .filter(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|b| b.parse::<u32>().ok())
        .unwrap_or(if present {
            BASE_COLUMN_WIDTH
        } else {
            BASE_COLUMN_WIDTH_ABSENT
        });
    stored_width(f64::from(base), digit)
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
