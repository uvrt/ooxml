//! Owns: where a sheet's lines lie along one axis, in EMUs, as Excel for Mac lays them out
//! ([`Sizes`]), for a drawing that keeps its size while its cells move (`editAs="oneCell"`).
//!
//! Measured (crates/ooxml-oracle/excel/observations/structure-excel.json, the anchor
//! `Moved` after columns of widths 12, 15 and 20 went in or out): a pixel is a point (12,700
//! EMUs); a column `w` characters wide is `⌊(256·w + ⌊128/d⌋)/256 · d⌋` pixels, `d` the
//! default font's widest digit ([`crate::widths::digit_width`]: 6 for Calibri 11,
//! [`crate::widths::column_pixels`]); a column with no width the sheet's default
//! ([`crate::widths::sheet_default_width`]); a row its `ht` in points, or the sheet's
//! `defaultRowHeight`; a hidden line none.

use super::lines::Line;
use crate::items::is;
use crate::widths::{column_pixels, sheet_default_width};
use ooxml_xml::Element;
use std::collections::BTreeMap;

/// EMUs in a point (Excel for Mac's pixel).
const EMU: i64 = 12_700;
/// A row's height when the sheet gives none, in points.
const ROW_HEIGHT: f64 = 15.0;

/// The sizes of a sheet's lines along one axis.
#[derive(Debug, Clone)]
pub(super) struct Sizes {
    default: i64,
    own: BTreeMap<u32, i64>,
}

impl Sizes {
    /// The sizes in `sheet` (a worksheet's root) along `axis`, `digit` the widest digit.
    pub(super) fn of(sheet: &Element, axis: Line, digit: u32) -> Sizes {
        let format = sheet.child_elements().find(|c| is(c, "sheetFormatPr"));
        let number = |name: &str| {
            format
                .and_then(|f| f.attribute(None, name))
                .and_then(|v| v.parse::<f64>().ok())
        };
        // a column is at most 255 characters: a few thousand pixels
        #[allow(clippy::cast_possible_truncation)]
        let chars = |width: f64| column_pixels(width, digit) as i64;
        let mut own = BTreeMap::new();
        let default = match axis {
            Line::Column => {
                let attribute = |name: &str| format.and_then(|f| f.attribute(None, name));
                let default = chars(sheet_default_width(
                    attribute("defaultColWidth"),
                    attribute("baseColWidth"),
                    format.is_some(),
                    digit,
                ));
                for col in sheet
                    .child_elements()
                    .filter(|c| is(c, "cols"))
                    .flat_map(|c| c.child_elements())
                {
                    let n = |name: &str| col.attribute(None, name).and_then(|v| v.parse::<u32>().ok());
                    let (Some(min), Some(max)) = (n("min"), n("max")) else {
                        continue;
                    };
                    let hidden = matches!(col.attribute(None, "hidden"), Some("1" | "true"));
                    let width = col.attribute(None, "width").and_then(|v| v.parse::<f64>().ok());
                    let size = if hidden { 0 } else { width.map_or(default, chars) };
                    for line in min..=max.min(Line::Column.limit()) {
                        own.insert(line, size * EMU);
                    }
                }
                default
            }
            Line::Row => {
                let points = number("defaultRowHeight").unwrap_or(ROW_HEIGHT);
                let data = sheet.child_elements().filter(|c| is(c, "sheetData"));
                for row in data.flat_map(|c| c.child_elements()) {
                    let Some(r) = row.attribute(None, "r").and_then(|v| v.parse::<u32>().ok()) else {
                        continue;
                    };
                    let hidden = matches!(row.attribute(None, "hidden"), Some("1" | "true"));
                    let height = row.attribute(None, "ht").and_then(|v| v.parse::<f64>().ok());
                    if hidden || height.is_some() {
                        let size = if hidden { 0.0 } else { height.unwrap_or(points) };
                        own.insert(r, (size * EMU as f64).round() as i64);
                    }
                }
                return Sizes {
                    default: (points * EMU as f64).round() as i64,
                    own,
                };
            }
        };
        Sizes {
            default: default * EMU,
            own,
        }
    }

    /// Where line `n` (1-based) starts, plus `offset`.
    pub(super) fn at(&self, n: u32, offset: i64) -> i64 {
        let before = self.own.range(..n);
        let count = i64::from(n.saturating_sub(1));
        let (lines, total) = before.fold((0i64, 0i64), |(c, t), (_, s)| (c + 1, t + s));
        (count - lines) * self.default + total + offset
    }

    /// The line (1-based) that `position` falls in, and the offset into it.
    pub(super) fn place(&self, position: i64, limit: u32) -> (u32, i64) {
        let (mut line, mut start) = (1u32, 0i64);
        for (&n, &size) in &self.own {
            let stretch = i64::from(n - line) * self.default;
            if position < start + stretch {
                break;
            }
            start += stretch;
            if position < start + size || size == 0 && position == start {
                return (n, position - start);
            }
            start += size;
            line = n + 1;
        }
        let ahead = if self.default > 0 {
            (position - start) / self.default
        } else {
            0
        };
        let n = (i64::from(line) + ahead.max(0)).min(i64::from(limit));
        let n = u32::try_from(n).unwrap_or(limit);
        (n, position - start - i64::from(n - line) * self.default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_xml::parse;

    #[test]
    fn a_column_is_its_characters_in_points() {
        // a column with no width: 8 characters with a `sheetFormatPr`, 10 without (Excel for
        // Mac, observations/widths-excel.json)
        for (format, default) in [(r#"<sheetFormatPr defaultRowHeight="15"/>"#, 53), ("", 65)] {
            let sheet = parse(
                format!(
                    r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{format}<cols><col min="2" max="2" width="20" customWidth="1"/><col min="3" max="3" width="15" customWidth="1"/></cols><sheetData/></worksheet>"#
                )
                .as_bytes(),
                &ooxml_xml::Limits::default(),
            )
            .unwrap();
            let sizes = Sizes::of(sheet.root(), Line::Column, 6);
            assert_eq!(sizes.at(2, 0), default * EMU);
            assert_eq!(sizes.at(4, 0), (default + 120 + 90) * EMU);
            assert_eq!(sizes.place((default + 120 + 10) * EMU, 16_384), (3, 10 * EMU));
            assert_eq!(sizes.place((2 * default + 210 + 7) * EMU, 16_384), (5, 7 * EMU));
        }
    }
}
