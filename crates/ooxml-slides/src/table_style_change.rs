//! Owns: a table style (`a:tblStyle` of `ppt/tableStyles.xml`) made and changed: the one place
//! that writes one ([`with_style_changed`], [`with_new_style`]), the deck's default set
//! ([`with_default_style`]), and the part made where a deck has none ([`with_table_styles`]).
//! - A change writes what it names, region by region and edge by edge, and leaves the rest.
//! - PowerPoint draws an edge a deck's own `a:wholeTbl` leaves unstated as a 1 pt black line
//!   (`ooxml_slides_layout`'s table resolver). A `wholeTbl` made here states each of them, as no
//!   line; one that is there keeps what it leaves out.
//! - A new style's GUID is a uuid5 of its name and the look it is first given, so that two decks'
//!   styles of one name and another look are two styles where a table is copied between them.
//!
//! Must not: find a style by name (`table_styles`), parse a colour, or word a look.

use crate::deck::{Deck, SlidesError};
use crate::new_parts::{a, unwritable, A, CT, REL};
use crate::new_shapes::DEFAULT_TABLE_STYLE;
use ooxml_base::uuid::{braced_upper, uuid5};
use ooxml_colour::spec::ColourSpec;
use ooxml_drawingml::shape_props::{line_fill, put_line_fill, set_fill_in, set_line, Fill, Outline, OutlineColour};
use ooxml_drawingml::table_styles::{builtin_name, Region};
use ooxml_drawingml::text_format::colour_element;
use ooxml_opc::write::{with_override, with_relationship};
use ooxml_opc::Package;
use ooxml_xml::owned::{Order, Owned};
use ooxml_xml::view::{attr, elements, local};
use ooxml_xml::{Element, Tree};
use std::sync::Arc;

/// Where a deck's styles go where it has none.
const PART: &str = "ppt/tableStyles.xml";
/// The `uuid5` namespace of the styles made here.
const IDS: [u8; 16] = [
    0x5d, 0x0e, 0x8a, 0x31, 0x7c, 0x42, 0x4f, 0x96, 0xa3, 0x1b, 0x2e, 0x64, 0xc9, 0x70, 0xd8, 0x15,
];

const STYLE: Order = &[
    &["tblBg"],
    &["wholeTbl"],
    &["band1H"],
    &["band2H"],
    &["band1V"],
    &["band2V"],
    &["lastCol"],
    &["firstCol"],
    &["lastRow"],
    &["seCell"],
    &["swCell"],
    &["firstRow"],
    &["neCell"],
    &["nwCell"],
    &["extLst"],
];
const REGION: Order = &[&["tcTxStyle"], &["tcStyle"]];
const CELL: Order = &[&["tcBdr"], &["fill", "fillRef"], &["cell3D"]];
const FILL: Order = &[&["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"]];
const EDGES: Order = &[
    &["left"],
    &["right"],
    &["top"],
    &["bottom"],
    &["insideH"],
    &["insideV"],
    &["tl2br"],
    &["tr2bl"],
];
const TEXT: Order = &[
    &["font", "fontRef"],
    &["scrgbClr", "srgbClr", "hslClr", "sysClr", "schemeClr", "prstClr"],
    &["extLst"],
];
const LINE: Order = &[&["ln", "lnRef"]];

/// An edge of a region: a side of its own, or the lines between its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// `a:left`.
    Left,
    /// `a:right`.
    Right,
    /// `a:top`.
    Top,
    /// `a:bottom`.
    Bottom,
    /// `a:insideH`: between rows.
    InsideH,
    /// `a:insideV`: between columns.
    InsideV,
}

impl Edge {
    /// Every edge, in the schema's order.
    pub const ALL: [Edge; 6] = [
        Edge::Left,
        Edge::Right,
        Edge::Top,
        Edge::Bottom,
        Edge::InsideH,
        Edge::InsideV,
    ];

    fn tag(self) -> &'static str {
        match self {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
            Edge::InsideH => "insideH",
            Edge::InsideV => "insideV",
        }
    }
}

/// What a change gives one edge.
#[derive(Debug, Clone, PartialEq)]
pub enum EdgeChange {
    /// No line, whatever another region draws there.
    None,
    /// A line `width` EMU wide; without a colour the edge's own, else the text's (`tx1`).
    Line {
        /// EMU.
        width: i64,
        /// Its colour, where the change gives one.
        colour: Option<ColourSpec>,
    },
}

/// A change of one region: what is `None` or not named stays.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionChange {
    /// The region.
    pub region: Region,
    /// Its fill; [`Fill::Inherit`] takes away what it states.
    pub fill: Option<Fill>,
    /// Its text's colour; `Some(None)` takes away what it states.
    pub text: Option<Option<ColourSpec>>,
    /// Bold or not.
    pub bold: Option<bool>,
    /// Italic or not.
    pub italic: Option<bool>,
    /// The edges it names, each once.
    pub edges: Vec<(Edge, EdgeChange)>,
}

impl RegionChange {
    /// A change of `region` that names nothing yet.
    #[must_use]
    pub fn of(region: Region) -> RegionChange {
        RegionChange {
            region,
            fill: None,
            text: None,
            bold: None,
            italic: None,
            edges: Vec::new(),
        }
    }

    /// Whether it names nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == RegionChange::of(self.region)
    }

    /// Whether it states something, rather than only take away.
    fn states(&self) -> bool {
        self.states_text() || self.states_fill() || !self.edges.is_empty()
    }

    fn states_text(&self) -> bool {
        matches!(self.text, Some(Some(_))) || self.bold.is_some() || self.italic.is_some()
    }

    fn states_fill(&self) -> bool {
        self.fill.as_ref().is_some_and(|fill| *fill != Fill::Inherit)
    }

    /// Every colour it names.
    pub fn colours_mut(&mut self) -> impl Iterator<Item = &mut ColourSpec> {
        let fill = match &mut self.fill {
            Some(Fill::Solid(colour)) => Some(colour),
            _ => None,
        };
        let edges = self.edges.iter_mut().filter_map(|(_, edge)| match edge {
            EdgeChange::Line { colour, .. } => colour.as_mut(),
            EdgeChange::None => None,
        });
        fill.into_iter().chain(self.text.iter_mut().flatten()).chain(edges)
    }
}

/// `root` (an `a:tblStyleLst`) with a new style `name` that has `changes`, and its GUID.
/// `bare`: the colour of a line that is given none.
#[must_use]
pub fn with_new_style(root: &Element, name: &str, changes: &[RegionChange], bare: &ColourSpec) -> (Element, String) {
    let style = Owned::like(root.name(), "tblStyle").with_attr("styleId", "");
    let mut style = style.with_attr("styleName", name);
    if !changes.iter().any(|c| c.region == Region::WholeTable && c.states()) {
        whole_without_lines(&mut style);
    }
    changed(&mut style, changes, bare);
    let id = id_for(root, name, &style.clone().close(), |_| false);
    style.set_attr("styleId", &id);
    let mut root = Owned::open(root);
    root.push(style);
    (root.close(), id)
}

/// The GUID for a new style `name` of the look `look` (its `a:tblStyle`, its `styleId` empty) in
/// `root` (an `a:tblStyleLst`): of its name and look, one no style there has, nor PowerPoint, but
/// the one of `root` that `is_it`.
pub(crate) fn id_for(root: &Element, name: &str, look: &Element, is_it: impl Fn(&Element) -> bool) -> String {
    let look = look.write();
    let look = String::from_utf8_lossy(&look);
    let taken = |id: &str| builtin_name(id).is_some() || style_in(root, id).is_some_and(|there| !is_it(there));
    (0u32..)
        .map(|n| braced_upper(&uuid5(&IDS, &format!("{name}\n{look}\n{n}"))))
        .find(|id| !taken(id))
        .unwrap_or_default()
}

/// `root` (an `a:tblStyleLst`) with `changes` made in its style `id`, wherever it defines it.
#[must_use]
pub fn with_style_changed(root: &Element, id: &str, changes: &[RegionChange], bare: &ColourSpec) -> Element {
    let mut root = Owned::open(root);
    for place in root.places("tblStyle") {
        if let Some(style) = root.at(place) {
            if style.attr("styleId").is_some_and(|i| i.eq_ignore_ascii_case(id)) {
                changed(style, changes, bare);
            }
        }
    }
    root.close()
}

/// `root` (an `a:tblStyleLst`) with the style `id` the one a new table gets.
#[must_use]
pub fn with_default_style(root: &Element, id: &str) -> Element {
    let mut root = Owned::open(root);
    root.set_attr("def", id);
    root.close()
}

/// The style `id` of `root` (an `a:tblStyleLst`): the definition that is drawn, its last.
#[must_use]
pub fn style_in<'r>(root: &'r Element, id: &str) -> Option<&'r Element> {
    elements(root)
        .filter(|e| local(e) == "tblStyle")
        .filter(|e| attr(e, "styleId").is_some_and(|i| i.eq_ignore_ascii_case(id)))
        .last()
}

/// `deck`'s package with a table styles part, and the part: the one it has, or a new one without a
/// style, PowerPoint's own default its default.
///
/// # Errors
/// The package's, where its relationships or content types cannot be read.
pub fn with_table_styles(deck: &Deck) -> Result<(Package, String), SlidesError> {
    let package = deck.package();
    if let Some(part) = deck.table_styles_part()? {
        return match package.has_part(&part) {
            true => Ok((package.clone(), part)),
            false => Err(unwritable(format!("the presentation names {part}, which is not there"))),
        };
    }
    let mut package = package.clone();
    if !package.has_part(PART) {
        let list = a("tblStyleLst").declaring("a", A).with_attr("def", DEFAULT_TABLE_STYLE);
        package = package.with_new_tree(PART, Tree::from_root(Arc::new(list.close())));
    }
    let package = with_override(&package, PART, &format!("{CT}presentationml.tableStyles+xml"))?;
    let (package, _) = with_relationship(&package, deck.presentation(), &format!("{REL}tableStyles"), PART)?;
    Ok((package, PART.to_owned()))
}

/// `style` with a `wholeTbl` that draws no line.
fn whole_without_lines(style: &mut Owned) {
    let like = style.name().clone();
    let edges = style
        .sub(&like, Region::WholeTable.local(), Some(STYLE))
        .sub(&like, "tcStyle", Some(REGION))
        .sub(&like, "tcBdr", Some(CELL));
    for edge in Edge::ALL {
        if edges.child(edge.tag()).is_none() {
            let none = Owned::like(&like, "ln").with(Owned::like(&like, "noFill"));
            edges.insert_ordered(Some(EDGES), Owned::like(&like, edge.tag()).with(none));
        }
    }
}

/// `changes` made in `style`.
fn changed(style: &mut Owned, changes: &[RegionChange], bare: &ColourSpec) {
    let like = style.name().clone();
    for change in changes {
        let tag = change.region.local();
        let there = style.child(tag).is_some();
        if !there && !change.states() {
            continue;
        }
        if !there && change.region == Region::WholeTable {
            whole_without_lines(style);
        }
        let region = style.sub(&like, tag, Some(STYLE));
        if change.states_text() || region.child("tcTxStyle").is_some() {
            text_changed(region.sub(&like, "tcTxStyle", Some(REGION)), change);
        }
        if !change.states_fill() && change.edges.is_empty() && region.child("tcStyle").is_none() {
            continue;
        }
        let cell = region.sub(&like, "tcStyle", Some(REGION));
        for (edge, line) in &change.edges {
            let edges = cell.sub(&like, "tcBdr", Some(CELL));
            edge_changed(edges.sub(&like, edge.tag(), Some(EDGES)), line, bare);
        }
        if let Some(fill) = &change.fill {
            removed(cell, &["fill", "fillRef"]);
            if *fill != Fill::Inherit {
                set_fill_in(cell.sub(&like, "fill", Some(CELL)), &like, fill, FILL);
            }
        }
    }
}

fn text_changed(text: &mut Owned, change: &RegionChange) {
    for (name, value) in [("b", change.bold), ("i", change.italic)] {
        if let Some(on) = value {
            text.set_attr(name, if on { "on" } else { "off" });
        }
    }
    if let Some(colour) = &change.text {
        removed(text, TEXT.get(1).copied().unwrap_or_default());
        if let Some(colour) = colour {
            let like = text.name().clone();
            text.insert_ordered(Some(TEXT), colour_element(&like, colour));
        }
    }
}

/// `edge` (an `a:left`...) given `change`; a theme line style it names (`a:lnRef`) gives its
/// colour to a line that is given none, and goes.
fn edge_changed(edge: &mut Owned, change: &EdgeChange, bare: &ColourSpec) {
    let like = edge.name().clone();
    let reference = edge.read_child("lnRef");
    removed(edge, &["lnRef"]);
    let (width, given) = match change {
        EdgeChange::None => {
            removed(edge, &["ln"]);
            edge.push(Owned::like(&like, "ln").with(Owned::like(&like, "noFill")));
            return;
        }
        EdgeChange::Line { width, colour } => (*width, colour.clone()),
    };
    let drawn = |line: Arc<Element>| line_fill(&line).is_some_and(|fill| local(fill) != "noFill");
    let known = reference.and_then(|r| elements(&r).next().map(Owned::open));
    let coloured = given.is_some() || edge.read_child("ln").is_some_and(drawn);
    let outline = Outline {
        colour: given
            .or_else(|| (!coloured).then(|| bare.clone()))
            .map(OutlineColour::Solid),
        width: Some(width),
        ..Outline::default()
    };
    set_line(edge, &like, "ln", LINE, &outline);
    if let (false, Some(colour), Some(line)) = (coloured, known, edge.child("ln")) {
        put_line_fill(line, Owned::like(&like, "solidFill").with(colour));
    }
}

/// `holder` without its children named `names`.
fn removed(holder: &mut Owned, names: &[&str]) {
    for name in names {
        while let Some(at) = holder.place(name) {
            holder.remove(at);
        }
    }
}

#[cfg(test)]
mod tests;
