//! Owns: reading a table style (`a:tblStyle`) and a deck's list of them (`a:tblStyleLst`,
//! `ppt/tableStyles.xml`) into [`crate::table_styles`]' model, as pptx2svg 0.3.10 reads them
//! (`parse/parts.py`'s `parse_table_style`): a region that states nothing, a text style that
//! states nothing and a background that states nothing are none. The first and last row and column
//! are kept when empty: PowerPoint's bands leave them out where the style has them at all.
//!
//! Must not: resolve a colour or a reference (`crate::resolve`), or know a built-in style
//! (`crate::table_styles`).

use super::colour::colour;
use super::fill::{effects, fill, line, style_ref};
use super::owned;
use crate::table_styles::{Border, Borders, Region, RegionStyle, RegionText, TableBackground, TableStyle, TableStyles};
use ooxml_schema::a;
use ooxml_xml::Element;
use std::sync::Arc;

/// `a:tblStyleLst`: its default style's id and its styles (one without a `styleId` left out).
#[must_use]
pub fn style_list(root: &Element) -> TableStyles {
    let list = a::TableStyleList::new(root);
    TableStyles {
        default_id: owned(list.default_id()),
        styles: list
            .styles()
            .filter_map(|s| table_style(s.element()).map(Arc::new))
            .collect(),
    }
}

/// `a:tblStyle`; `None` where it has no `styleId`.
#[must_use]
pub fn table_style(node: &Element) -> Option<TableStyle> {
    let style = a::TableStyle::new(node);
    let id = style.id().filter(|id| !id.is_empty())?;
    let mut regions: [Option<RegionStyle>; Region::COUNT] = Default::default();
    for region in Region::ALL {
        let element = match region {
            Region::WholeTable => style.whole_table(),
            Region::Band2V => style.band2_v(),
            Region::Band1V => style.band1_v(),
            Region::Band2H => style.band2_h(),
            Region::Band1H => style.band1_h(),
            Region::LastCol => style.last_col(),
            Region::FirstCol => style.first_col(),
            Region::LastRow => style.last_row(),
            Region::FirstRow => style.first_row(),
            Region::SwCell => style.sw_cell(),
            Region::SeCell => style.se_cell(),
            Region::NwCell => style.nw_cell(),
            Region::NeCell => style.ne_cell(),
        };
        if let Some(slot) = regions.get_mut(region.rank()) {
            *slot = element
                .and_then(region_style)
                .or_else(|| (element.is_some() && bounds_bands(region)).then(RegionStyle::default));
        }
    }
    Some(TableStyle {
        id: id.to_owned(),
        name: owned(style.name()),
        background: style.background().and_then(background),
        regions,
    })
}

/// Whether the bands stop at a region where the style has it, though it states nothing.
fn bounds_bands(region: Region) -> bool {
    matches!(
        region,
        Region::FirstRow | Region::LastRow | Region::FirstCol | Region::LastCol
    )
}

fn region_style(region: a::TableRegion<'_>) -> Option<RegionStyle> {
    let cell = region.cell();
    let borders = cell.and_then(a::TableCellStyle::borders);
    let parsed = RegionStyle {
        fill: fill(cell.and_then(a::TableCellStyle::fill).map(a::Any::element)),
        fill_ref: style_ref(cell.and_then(a::TableCellStyle::fill_ref)),
        text: region.text().and_then(text_style),
        borders: Borders {
            left: borders.and_then(a::TableBorders::left).and_then(border),
            right: borders.and_then(a::TableBorders::right).and_then(border),
            top: borders.and_then(a::TableBorders::top).and_then(border),
            bottom: borders.and_then(a::TableBorders::bottom).and_then(border),
            inside_h: borders.and_then(a::TableBorders::inside_h).and_then(border),
            inside_v: borders.and_then(a::TableBorders::inside_v).and_then(border),
        },
    };
    (parsed != RegionStyle::default()).then_some(parsed)
}

/// One edge: its own `a:ln`, else an `a:lnRef` into the theme's line styles.
fn border(edge: a::TableBorder<'_>) -> Option<Border> {
    line(edge.line())
        .map(|l| Border::Line(Box::new(l)))
        .or_else(|| style_ref(edge.line_ref()).map(Border::Reference))
}

/// `a:tcTxStyle`: `b` and `i` are `on`, `off` or `def` (none); a theme face (`a:fontRef`) is
/// `+mj-lt` or `+mn-lt`, standing where a stated Latin face does not.
fn text_style(node: a::TableTextStyle<'_>) -> Option<RegionText> {
    let on_off = |v: Option<&str>| match v {
        None | Some("def") => None,
        Some(v) => Some(v == "on"),
    };
    let font = node.font();
    let theme_face = match node.font_ref().and_then(a::StyleRef::idx) {
        Some("major") => Some("+mj-lt"),
        Some("minor") => Some("+mn-lt"),
        _ => None,
    };
    let parsed = RegionText {
        bold: on_off(node.bold()),
        italic: on_off(node.italic()),
        latin: font
            .and_then(a::TableFont::latin)
            .and_then(a::TextFont::typeface)
            .filter(|f| !f.is_empty())
            .or(theme_face)
            .map(str::to_owned),
        east_asian: owned(font.and_then(a::TableFont::east_asian).and_then(a::TextFont::typeface)),
        complex_script: owned(font.and_then(a::TableFont::complex).and_then(a::TextFont::typeface)),
        colour: colour(Some(node.element())),
    };
    (parsed != RegionText::default()).then_some(parsed)
}

/// `a:tblBg`.
fn background(node: a::TableBackground<'_>) -> Option<TableBackground> {
    let parsed = TableBackground {
        fill: fill(node.fill().map(a::Any::element)),
        fill_ref: style_ref(node.fill_ref()),
        effects: effects(node.effect().and_then(a::TableEffect::list)),
        effect_ref: style_ref(node.effect_ref()),
    };
    (parsed != TableBackground::default()).then_some(parsed)
}
