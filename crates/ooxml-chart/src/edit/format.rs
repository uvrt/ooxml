//! Owns: what a chart's formatting writes (ooxml-edit's `charts/format.py`): a colour
//! specification read ([`chart_colour`], `color_element`), a shape's fill and line, a marker,
//! gridlines, and one text-properties element's characters -- each where its schema
//! sequence puts it.
//!
//! Must not: find what it formats (the axes, series and text: `axes`, `looks`, `text_style`).

use super::make::Make;
use super::DataError;
use crate::pyfmt::round_half_even;
use ooxml_base::pyfmt::PyNumber;
use ooxml_base::pystr::py_flat;
use ooxml_colour::spec::{self, ColourSpec, CHART_SCHEMES};
use ooxml_drawingml::text_format::colour_element;
use ooxml_schema::orders::local as schema;
use ooxml_xml::owned::{Order, Owned};

/// The fills (`_FILL_TAGS`).
pub(crate) const FILLS: &[&str] = &["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];
/// `a:ln`'s fills.
const LINE_FILLS: &[&str] = &["noFill", "solidFill", "gradFill", "pattFill"];
/// EMU in a point.
const EMU_PER_POINT: f64 = 12700.0;

/// The colour a chart's specification names (`color_element`): [`ooxml_colour::spec`], its
/// theme colours the chart's.
///
/// # Errors
/// [`DataError`] (ooxml-edit's `FormatError`) for text that is not a colour.
pub fn chart_colour(given: &str) -> Result<ColourSpec, DataError> {
    spec::parse(given, CHART_SCHEMES).map_err(|error| DataError(error.0))
}

/// `a:solidFill` of `colour`.
fn solid(colour: &ColourSpec, make: &Make) -> Owned {
    let fill = make.a("solidFill");
    let element = colour_element(fill.name(), colour);
    fill.with(element)
}

/// A line width in points as EMU (`points_to_emu`).
///
/// # Errors
/// [`DataError`] past 0-1584 points.
pub fn points_to_emu(given: PyNumber) -> Result<i64, DataError> {
    let points = given.value();
    if !(0.0..=1584.0).contains(&points) {
        return Err(DataError(format!("a line width is in points, 0-1584 (got {given})")));
    }
    #[allow(clippy::cast_possible_truncation)] // at most 1584 * 12700
    Ok(round_half_even(points * EMU_PER_POINT) as i64)
}

/// A text size in points as hundredths (`text_size`).
///
/// # Errors
/// [`DataError`] past 1-400 points.
pub fn text_size(given: PyNumber) -> Result<i64, DataError> {
    let points = given.value();
    if !(1.0..=400.0).contains(&points) {
        return Err(DataError(format!("a text size is in points, 1-400 (got {given})")));
    }
    #[allow(clippy::cast_possible_truncation)] // at most 40000
    Ok(round_half_even(points * 100.0) as i64)
}

/// Take out every child of `parent` named one of `names` (`_replace`), then put `new` in
/// where `order` wants it.
pub(crate) fn replace(parent: &mut Owned, names: &[&str], new: Option<Owned>, order: Order) {
    let mut places: Vec<usize> = parent
        .elements()
        .into_iter()
        .filter(|(_, name)| names.contains(&name.as_str()))
        .map(|(at, _)| at)
        .collect();
    places.reverse();
    for at in places {
        parent.remove(at);
    }
    if let Some(new) = new {
        parent.insert_ordered(Some(order), new);
    }
}

/// The child `name` of `parent`, made by `new` where `order` puts it where there is none.
pub(crate) fn made<'a>(parent: &'a mut Owned, name: &str, order: Order, new: impl FnOnce() -> Owned) -> &'a mut Owned {
    parent.child_or_insert(name, Some(order), new)
}

/// A solid fill of `colour`, or none (`set_fill`).
pub(crate) fn set_fill(shape: &mut Owned, make: &Make, colour: Option<&ColourSpec>) {
    let new = colour.map_or_else(|| make.a("noFill"), |c| solid(c, make));
    replace(shape, FILLS, Some(make.top(new)), schema::SHAPE_PROPERTIES);
}

/// The line (`set_line`): its colour (`keep_colour`: as it is; `None`: none), its width in
/// EMU and its dash (`ST_PresetLineDashVal`), where given.
pub(crate) fn set_line(
    shape: &mut Owned,
    make: &Make,
    colour: Option<&ColourSpec>,
    keep_colour: bool,
    width: Option<i64>,
    dash: Option<&str>,
) {
    let line = made(shape, "ln", schema::SHAPE_PROPERTIES, || make.top(make.a("ln")));
    if !keep_colour {
        let new = colour.map_or_else(|| make.a("noFill"), |c| solid(c, make));
        replace(line, LINE_FILLS, Some(new), schema::LINE);
    }
    if let Some(width) = width {
        line.set_attr("w", &width.to_string());
    }
    if let Some(dash) = dash {
        let new = make.a("prstDash").with_attr("val", dash);
        replace(line, &["prstDash", "custDash"], Some(new), schema::LINE);
    }
}

/// An empty `a:effectLst` where the shape has none (as Office writes one).
pub(crate) fn effects(shape: &mut Owned, make: &Make) {
    if shape.place("effectLst").is_none() {
        shape.insert_ordered(Some(schema::SHAPE_PROPERTIES), make.top(make.a("effectLst")));
    }
}

/// What a marker is given (`set_marker`): each `None` stays as it is.
#[derive(Debug, Clone, Default)]
pub(crate) struct MarkerLook<'a> {
    pub(crate) symbol: Option<&'a str>,
    pub(crate) size: Option<i64>,
    /// Its fill: a colour or (`Some(None)`) none.
    pub(crate) fill: Option<Option<&'a ColourSpec>>,
    /// Its outline: a colour or none.
    pub(crate) line: Option<Option<&'a ColourSpec>>,
}

/// `owner`'s `c:marker` (made where `order` puts it), given `look`.
pub(crate) fn set_marker(owner: &mut Owned, order: Order, make: &Make, look: &MarkerLook<'_>) {
    let marker = made(owner, "marker", order, || make.c("marker"));
    if let Some(symbol) = look.symbol {
        replace(
            marker,
            &["symbol"],
            Some(make.c("symbol").with_attr("val", symbol)),
            schema::MARKER,
        );
    }
    if let Some(size) = look.size {
        let new = make.c("size").with_attr("val", &size.to_string());
        replace(marker, &["size"], Some(new), schema::MARKER);
    }
    if look.fill.is_none() && look.line.is_none() {
        return;
    }
    let shape = made(marker, "spPr", schema::MARKER, || make.c("spPr"));
    if let Some(fill) = look.fill {
        set_fill(shape, make, fill);
    }
    if let Some(line) = look.line {
        let unset = shape
            .place("ln")
            .and_then(|at| shape.read(at))
            .is_none_or(|ln| ooxml_xml::view::attr(&ln, "w").is_none());
        let width = (line.is_some() && unset).then_some(9525);
        set_line(shape, make, line, false, width, None);
    }
    effects(shape, make);
}

/// `c:majorGridlines` (`major`) or `c:minorGridlines` as Office draws them (`gridline`):
/// 0.75 pt at 15% or 5% of the text colour.
pub(crate) fn gridline(make: &Make, major: bool) -> Owned {
    let (name, level) = if major {
        ("majorGridlines", 15000)
    } else {
        ("minorGridlines", 5000)
    };
    let colour = make
        .a("schemeClr")
        .with_attr("val", "tx1")
        .with(make.a("lumMod").with_attr("val", &level.to_string()))
        .with(make.a("lumOff").with_attr("val", &(100_000 - level).to_string()));
    let line = make
        .a("ln")
        .with_attr("w", "9525")
        .with_attr("cap", "flat")
        .with_attr("cmpd", "sng")
        .with_attr("algn", "ctr")
        .with(make.a("solidFill").with(colour))
        .with(make.a("round"));
    let shape = make.top(make.c("spPr").with(line).with(make.a("effectLst")));
    make.c(name).with(shape)
}

/// What a text's characters are given (`set_text_style`): each `None` stays as it is.
#[derive(Debug, Clone, Default)]
pub struct TextLook {
    /// A typeface, or `+mn-lt` / `+mj-lt` for the theme's.
    pub font: Option<String>,
    /// Hundredths of a point.
    pub size: Option<i64>,
    /// Bold or not.
    pub bold: Option<bool>,
    /// Its colour.
    pub colour: Option<ColourSpec>,
}

/// Write `look` into one `a:defRPr` / `a:rPr` / `a:endParaRPr` (`style_characters`).
///
/// # Errors
/// [`DataError`] for a font that is not a typeface name.
pub(crate) fn style_characters(properties: &mut Owned, make: &Make, look: &TextLook) -> Result<(), DataError> {
    if let Some(size) = look.size {
        properties.set_attr("sz", &size.to_string());
    }
    if let Some(bold) = look.bold {
        properties.set_attr("b", if bold { "1" } else { "0" });
    }
    if let Some(colour) = &look.colour {
        replace(properties, FILLS, Some(solid(colour, make)), schema::RUN_PROPERTIES);
    }
    if let Some(font) = &look.font {
        let name = py_flat(font);
        let trimmed = font.trim_matches(|c: char| c.is_whitespace());
        if name.is_empty() || font.chars().count() > 31 {
            return Err(DataError(
                "a font is a typeface name of at most 31 characters, or +mn-lt / +mj-lt for the theme's".to_owned(),
            ));
        }
        let new = make.a("latin").with_attr("typeface", trimmed);
        replace(properties, &["latin"], Some(new), schema::RUN_PROPERTIES);
        let theme = match trimmed {
            "+mn-lt" => Some("mn"),
            "+mj-lt" => Some("mj"),
            _ => None,
        };
        if let Some(theme) = theme {
            for script in ["ea", "cs"] {
                let face = format!("+{theme}-{script}");
                let new = make.a(script).with_attr("typeface", &face);
                replace(properties, &[script], Some(new), schema::RUN_PROPERTIES);
            }
        }
    }
    Ok(())
}

/// The `a:defRPr` of a `c:txPr` (its first paragraph's), made where missing (`defaults_of`).
pub(crate) fn defaults_of<'a>(text: &'a mut Owned, make: &Make) -> &'a mut Owned {
    let paragraph = text.child_or_insert("p", None, || make.top(make.a("p")));
    paragraph_defaults(paragraph, make)
}

/// A paragraph's `a:pPr/a:defRPr`, each made where missing (`a:pPr` first).
fn paragraph_defaults<'a>(paragraph: &'a mut Owned, make: &Make) -> &'a mut Owned {
    let properties = paragraph.child_or_put("pPr", || make.a("pPr"), |_| 0);
    properties.child_or_insert("defRPr", None, || make.a("defRPr"))
}

/// Every character-properties element of a `c:rich` body (`rich_character_properties`):
/// each paragraph's `a:defRPr` (made), its runs' and fields' `a:rPr` (made) and its
/// `a:endParaRPr`, given to `style`; how many there were.
///
/// # Errors
/// What `style` returns.
pub(crate) fn rich_properties(
    rich: &mut Owned,
    make: &Make,
    style: &mut dyn FnMut(&mut Owned) -> Result<(), DataError>,
) -> Result<usize, DataError> {
    let mut count = 0;
    for at in rich.places("p") {
        let Some(paragraph) = rich.at(at) else { continue };
        style(paragraph_defaults(paragraph, make))?;
        count += 1;
        let runs: Vec<usize> = paragraph
            .elements()
            .into_iter()
            .filter(|(_, name)| name == "r" || name == "fld")
            .map(|(at, _)| at)
            .collect();
        for run in runs {
            let Some(run) = paragraph.at(run) else { continue };
            if run.place("rPr").is_none() {
                run.insert(0, make.a("rPr"));
            }
            if let Some(properties) = run.child("rPr") {
                style(properties)?;
                count += 1;
            }
        }
        if let Some(end) = paragraph.child("endParaRPr") {
            style(end)?;
            count += 1;
        }
    }
    Ok(count)
}
