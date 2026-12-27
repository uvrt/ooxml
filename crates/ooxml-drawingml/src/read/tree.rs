//! Owns: reading a shape tree (`p:spTree`, `dsp:spTree`, a group) in z-order -- shapes,
//! connectors, pictures, groups, tables, and frames positioned only -- with markup
//! compatibility's choices taken as ooxml-common's `drawingml/read_tree.py` takes them: the
//! first choice that reads as a drawable node, else the fallback, else a positioned-only
//! choice -- where a choice is one the application may take ([`Compatibility`]).
//!
//! Must not: follow a relationship (a chart's part, a diagram's drawing) or resolve a
//! placeholder.

use super::fill::{
    blip_effects, effects, fill, line, relative_rect, shape_style, stated_effects, svg_blip, three_d, tile,
};
use super::geometry::{geometry, geometry_spec, group_xfrms, text_rect, xfrm};
use super::text::text_body;
use super::{int_of, is_true, non_empty, or, owned, NS_R};
use crate::tree::{
    Connector, DiagramIds, Frame, Group, Node, NodeInfo, Picture, Placeholder, Shape, Table, TableCell, TableRegions,
    TableRow, TextRect,
};
use ooxml_schema::{a, mc};
use ooxml_xml::view::{attr_ns, elements};
use ooxml_xml::{Element, NamespaceDecl};
use std::sync::Arc;

const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const DIAGRAM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const OLE: &str = "http://schemas.openxmlformats.org/presentationml/2006/ole";
const CHARTEX: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";

/// The namespaces PowerPoint understands in an `mc:Choice`'s `Requires`: each one it took
/// the choice for in `powerpoint/observations/alternate-content.json` (PowerPoint 16.106).
/// It took the fallback for VML and for a namespace it does not know.
pub const POWERPOINT_UNDERSTOOD: &[&str] = &[
    "http://schemas.openxmlformats.org/presentationml/2006/main",
    "http://schemas.openxmlformats.org/drawingml/2006/main",
    "http://schemas.openxmlformats.org/markup-compatibility/2006",
    "http://schemas.microsoft.com/office/powerpoint/2010/main",
    "http://schemas.microsoft.com/office/powerpoint/2012/main",
    "http://schemas.microsoft.com/office/powerpoint/2015/main",
    "http://schemas.microsoft.com/office/powerpoint/2015/09/main",
    "http://schemas.microsoft.com/office/powerpoint/2017/10/main",
    "http://schemas.microsoft.com/office/powerpoint/2018/8/main",
    "http://schemas.microsoft.com/office/drawing/2010/main",
    "http://schemas.microsoft.com/office/drawing/2012/main",
    "http://schemas.microsoft.com/office/drawing/2014/main",
    "http://schemas.microsoft.com/office/drawing/2016/11/main",
    "http://schemas.microsoft.com/office/drawing/2016/SVG/main",
    "http://schemas.microsoft.com/office/drawing/2017/model3d",
    "http://schemas.microsoft.com/office/drawing/2016/ink",
    "http://schemas.microsoft.com/office/drawing/2014/chartex",
    "http://schemas.microsoft.com/office/drawing/2007/8/2/chart",
    "http://schemas.microsoft.com/office/drawing/2014/chart",
    "http://schemas.microsoft.com/office/drawing/2010/diagram",
    "urn:schemas-microsoft-com:office:office",
    "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
    "http://schemas.microsoft.com/office/word/2010/wordml",
    "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main",
];

/// Which `mc:Choice` of an `mc:AlternateContent` a reader may take, and the namespace
/// declarations in scope where it reads (those of the elements above the shape tree, then
/// of each element it passes through).
#[derive(Debug, Clone)]
pub struct Compatibility {
    understood: Option<&'static [&'static str]>,
    scope: Arc<Vec<NamespaceDecl>>,
}

impl Compatibility {
    /// PowerPoint's: a choice whose `Requires` names only namespaces it understands
    /// ([`POWERPOINT_UNDERSTOOD`]), each prefix resolved through the declarations in scope.
    #[must_use]
    pub fn powerpoint() -> Self {
        Self {
            understood: Some(POWERPOINT_UNDERSTOOD),
            scope: Arc::default(),
        }
    }

    /// Every choice, whatever it requires (0.3.10's reading; Word's is not measured).
    #[must_use]
    pub fn every_choice() -> Self {
        Self {
            understood: None,
            scope: Arc::default(),
        }
    }

    /// This reading inside `element`: its declarations in scope after those already.
    #[must_use]
    pub fn within(&self, element: &Element) -> Self {
        let declared = element.namespaces();
        if declared.is_empty() || self.understood.is_none() {
            return self.clone();
        }
        let mut scope = Vec::clone(&self.scope);
        scope.extend(declared.iter().cloned());
        Self {
            understood: self.understood,
            scope: Arc::new(scope),
        }
    }

    /// This reading inside each of `elements`, outermost first.
    #[must_use]
    pub fn along<'e>(&self, elements: impl IntoIterator<Item = &'e Element>) -> Self {
        elements.into_iter().fold(self.clone(), |at, e| at.within(e))
    }

    /// Whether `choice` (read inside its `mc:AlternateContent`) may be taken: every prefix
    /// its `Requires` lists names a namespace understood. A prefix declared nowhere in scope
    /// names none.
    fn takes(&self, choice: mc::Choice<'_>) -> bool {
        let Some(understood) = self.understood else {
            return true;
        };
        let inside = self.within(choice.element());
        choice.requires().unwrap_or_default().split_whitespace().all(|prefix| {
            inside
                .scope
                .iter()
                .rev()
                .find(|d| d.prefix.as_deref() == Some(prefix))
                .is_some_and(|d| understood.contains(&&*d.uri))
        })
    }
}

/// A shape tree's (or a group's) members, in z-order, read with `reading` (the compatibility
/// in scope above `tree`).
pub fn shape_tree(tree: Option<&Element>, reading: &Compatibility) -> Vec<Node> {
    tree.map(|t| {
        let inside = reading.within(t);
        elements(t).filter_map(|e| node(e, &inside)).collect()
    })
    .unwrap_or_default()
}

/// One member read, `None` for what is not a drawable member.
pub fn node(element: &Element, reading: &Compatibility) -> Option<Node> {
    match element.name().local() {
        "sp" => Some(Node::Shape(Box::new(shape(a::Shape::new(element))))),
        "pic" => Some(Node::Picture(Box::new(picture(a::Picture::new(element))))),
        "cxnSp" => Some(Node::Connector(Box::new(connector(a::Connector::new(element))))),
        "grpSp" => Some(Node::Group(Box::new(group(a::GroupShape::new(element), reading)))),
        "graphicFrame" => Some(frame(a::GraphicFrame::new(element))),
        "AlternateContent" => alternate_content(mc::AlternateContent::new(element), reading),
        _ => None,
    }
}

/// The member of an `mc:AlternateContent` the shape tree draws: the first member of a choice
/// `reading` may take ([`Compatibility`]) that reads as a drawable node, else the fallback's first, else a positioned-only
/// choice; `None` for one that draws nothing (or for another element). The one home of the
/// choice: the tree reads this member, and the shapes' ids name it.
#[must_use]
pub fn drawn_member<'e>(content: &'e Element, reading: &Compatibility) -> Option<Drawn<'e>> {
    mc::AlternateContent::of(content)?;
    chosen(content, reading).map(|(member, reading, at, _)| Drawn { member, reading, at })
}

/// The drawn member of an `mc:AlternateContent` ([`drawn_member`]).
#[derive(Debug, Clone)]
pub struct Drawn<'e> {
    /// The member.
    pub member: &'e Element,
    /// The compatibility in scope above it (inside its `mc:Choice` or `mc:Fallback`).
    pub reading: Compatibility,
    /// Where it is: the place of its `mc:Choice` or `mc:Fallback` among the
    /// `mc:AlternateContent`'s children, and its own place among that one's (child nodes
    /// counted, as a node path counts them). The parser shares equal small subtrees, so a
    /// member is told apart from an equal one by its place, never by node identity.
    pub at: (usize, usize),
}

fn alternate_content(content: mc::AlternateContent<'_>, reading: &Compatibility) -> Option<Node> {
    chosen(content.element(), reading).map(|(_, _, _, found)| found)
}

/// The element children of `element` with their places among its child nodes.
fn placed(element: &Element) -> impl Iterator<Item = (usize, &Element)> {
    element
        .children()
        .iter()
        .enumerate()
        .filter_map(|(k, n)| n.as_element().map(|e| (k, &**e)))
}

/// A drawn member found: it, the compatibility above it, its place ([`Drawn::at`]), its node.
type Chosen<'e> = (&'e Element, Compatibility, (usize, usize), Node);

/// The drawn member of the `mc:AlternateContent` `content` with the compatibility above it,
/// its place and its node.
fn chosen<'e>(content: &'e Element, reading: &Compatibility) -> Option<Chosen<'e>> {
    let reading = reading.within(content);
    let mut positioned_only = None;
    let choices = placed(content).filter(|(_, e)| mc::Choice::of(e).is_some_and(|c| reading.takes(c)));
    for (c, choice) in choices {
        let inside = reading.within(choice);
        for (m, member) in placed(choice) {
            match node(member, &inside) {
                Some(Node::Frame(f)) => {
                    positioned_only.get_or_insert((member, inside.clone(), (c, m), Node::Frame(f)));
                }
                Some(found) => return Some((member, inside, (c, m), found)),
                None => {}
            }
        }
    }
    let fallback = placed(content)
        .find(|(_, e)| mc::Fallback::of(e).is_some())
        .and_then(|(f, fallback)| {
            let inside = reading.within(fallback);
            placed(fallback)
                .find_map(|(m, member)| node(member, &inside).map(|found| (member, inside.clone(), (f, m), found)))
        });
    fallback.or(positioned_only)
}

fn info(non_visual: Option<a::NonVisual<'_>>) -> NodeInfo {
    let drawing = non_visual.and_then(a::NonVisual::drawing);
    NodeInfo {
        name: owned(drawing.and_then(a::DrawingProperties::name)),
        id: owned(drawing.and_then(a::DrawingProperties::id)),
        alt_text: non_empty(drawing.and_then(a::DrawingProperties::descr)),
        hidden: is_true(drawing.and_then(a::DrawingProperties::hidden)),
    }
}

fn hyperlink(non_visual: Option<a::NonVisual<'_>>) -> Option<String> {
    let link = non_visual.and_then(a::NonVisual::drawing)?.hyperlink()?;
    owned(link.id())
}

fn placeholder(non_visual: Option<a::NonVisual<'_>>) -> Option<Placeholder> {
    let ph = non_visual?.application()?.placeholder()?;
    Some(Placeholder {
        kind: owned(ph.kind()),
        idx: ph.idx().map(int_of),
    })
}

fn shape(sp: a::Shape<'_>) -> Shape {
    let nv = sp.non_visual();
    let properties = sp.properties();
    let element = properties.map(a::ShapeProperties::element);
    Shape {
        info: info(nv),
        placeholder: placeholder(nv),
        xfrm: xfrm(properties.and_then(a::ShapeProperties::xfrm)),
        geometry: geometry(properties),
        fill: fill(element),
        outline: line(properties.and_then(a::ShapeProperties::line)),
        effects: stated_effects(properties.and_then(a::ShapeProperties::effects)),
        three_d: properties.and_then(|p| three_d(p.scene(), p.shape_3d())),
        style: shape_style(sp.style()),
        text: text_body(sp.text().map(a::TextBody::element)),
        text_xfrm: xfrm(sp.text_xfrm()),
        text_rect: text_rect(properties).map(|rect| TextRect {
            geometry: geometry_spec(properties),
            rect,
        }),
        hyperlink: hyperlink(nv),
    }
}

fn connector(cxn: a::Connector<'_>) -> Connector {
    let properties = cxn.properties();
    Connector {
        info: info(cxn.non_visual()),
        xfrm: xfrm(properties.and_then(a::ShapeProperties::xfrm)),
        geometry: geometry(properties),
        outline: line(properties.and_then(a::ShapeProperties::line)),
        effects: stated_effects(properties.and_then(a::ShapeProperties::effects)),
        style: shape_style(cxn.style()),
    }
}

fn picture(pic: a::Picture<'_>) -> Picture {
    let nv = pic.non_visual();
    let properties = pic.properties();
    let blip_fill = pic.blip_fill();
    let blip = blip_fill.and_then(a::BlipFill::blip);
    Picture {
        info: info(nv),
        blip: blip.and_then(a::Blip::embed).map(str::to_owned),
        svg: svg_blip(blip),
        placeholder: placeholder(nv),
        xfrm: xfrm(properties.and_then(a::ShapeProperties::xfrm)),
        geometry: geometry(properties),
        outline: line(properties.and_then(a::ShapeProperties::line)),
        effects: effects(properties.and_then(a::ShapeProperties::effects)),
        three_d: properties.and_then(|p| three_d(p.scene(), p.shape_3d())),
        blip_effects: blip_effects(blip),
        src_rect: relative_rect(blip_fill.and_then(a::BlipFill::src_rect)),
        stretch: relative_rect(blip_fill.and_then(a::BlipFill::stretch).and_then(a::Stretch::fill_rect)),
        tile: tile(blip_fill.and_then(a::BlipFill::tile)),
        hyperlink: hyperlink(nv),
    }
}

fn group(grp: a::GroupShape<'_>, reading: &Compatibility) -> Group {
    let properties = grp.properties();
    let (outer, inner) = group_xfrms(properties.and_then(a::GroupProperties::xfrm));
    Group {
        info: info(grp.non_visual()),
        xfrm: outer,
        child_xfrm: inner,
        fill: fill(properties.map(a::GroupProperties::element)),
        effects: effects(properties.and_then(a::GroupProperties::effects)),
        children: shape_tree(Some(grp.element()), reading),
    }
}

fn frame(frame: a::GraphicFrame<'_>) -> Node {
    let info = info(frame.non_visual());
    let stated = placeholder(frame.non_visual());
    let placed = xfrm(frame.xfrm());
    let data = frame.graphic().and_then(a::Graphic::data);
    if let Some(tbl) = data.and_then(a::GraphicData::table) {
        return Node::Table(Box::new(table(tbl, info, stated, placed)));
    }
    let embed = |e: Option<&Element>, name: &str| e.and_then(|e| attr_ns(e, NS_R, name)).map(str::to_owned);
    let (what, fallback) = match data.and_then(a::GraphicData::uri).unwrap_or("") {
        CHART => (
            "chart".to_owned(),
            embed(
                data.and_then(a::GraphicData::chart).map(a::ChartReference::element),
                "id",
            ),
        ),
        DIAGRAM => (
            "diagram".to_owned(),
            embed(
                data.and_then(a::GraphicData::relationship_ids)
                    .map(a::RelationshipIds::element),
                "dm",
            ),
        ),
        CHARTEX => ("chartex".to_owned(), None),
        OLE => (
            "ole".to_owned(),
            data.and_then(a::GraphicData::ole)
                .and_then(a::OleObject::picture)
                .and_then(a::Picture::blip_fill)
                .and_then(a::BlipFill::blip)
                .and_then(a::Blip::embed)
                .map(str::to_owned),
        ),
        _ => (
            data.and_then(|d| d.elements().next()).map_or_else(
                || "graphicFrame".to_owned(),
                |first| first.element().name().local().to_owned(),
            ),
            None,
        ),
    };
    let ids = data
        .and_then(a::GraphicData::relationship_ids)
        .map(a::RelationshipIds::element);
    let diagram = ids.map(|ids| DiagramIds {
        layout: embed(Some(ids), "lo"),
        quick_style: embed(Some(ids), "qs"),
        colours: embed(Some(ids), "cs"),
    });
    Node::Frame(Box::new(Frame {
        what,
        info,
        placeholder: stated,
        xfrm: placed,
        fallback,
        diagram,
    }))
}

fn table(
    tbl: a::Table<'_>,
    info: NodeInfo,
    placeholder: Option<Placeholder>,
    placed: Option<crate::source::Xfrm>,
) -> Table {
    let properties = tbl.properties();
    let style_id = properties
        .and_then(a::TableProperties::style_id)
        .map(|id| id.content())
        .map(|text| {
            text.trim_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
                .to_owned()
        })
        .filter(|id| !id.is_empty());
    Table {
        info,
        placeholder,
        xfrm: placed,
        columns: tbl
            .grid()
            .into_iter()
            .flat_map(a::TableGrid::columns)
            .map(|c| or(c.width(), 0.0))
            .collect(),
        rows: tbl.rows().map(row).collect(),
        regions: TableRegions {
            first_row: is_true(properties.and_then(a::TableProperties::first_row)),
            last_row: is_true(properties.and_then(a::TableProperties::last_row)),
            first_col: is_true(properties.and_then(a::TableProperties::first_col)),
            last_col: is_true(properties.and_then(a::TableProperties::last_col)),
            band_row: is_true(properties.and_then(a::TableProperties::band_row)),
            band_col: is_true(properties.and_then(a::TableProperties::band_col)),
        },
        style_id,
    }
}

/// The rows of the `a:tbl` `table`, each with its height, and with its cells where `wanted` says so.
pub fn table_rows(table: &Element, wanted: impl Fn(usize) -> bool) -> Vec<TableRow> {
    let rows = a::Table::new(table).rows().enumerate();
    rows.map(|(at, tr)| match wanted(at) {
        true => row(tr),
        false => TableRow {
            height: or(tr.height(), 0.0),
            cells: Vec::new(),
        },
    })
    .collect()
}

fn row(tr: a::TableRow<'_>) -> TableRow {
    TableRow {
        height: or(tr.height(), 0.0),
        cells: tr.cells().map(cell).collect(),
    }
}

fn cell(tc: a::TableCell<'_>) -> TableCell {
    let properties = tc.properties();
    let span = |v: Option<f64>| v.map(int_of).filter(|v| *v != 0).unwrap_or(1);
    let anchor = match properties
        .and_then(a::TableCellProperties::anchor)
        .filter(|v| !v.is_empty())
        .unwrap_or("t")
    {
        "t" => Some("t"),
        "ctr" => Some("ctr"),
        "b" => Some("b"),
        _ => None,
    };
    TableCell {
        text: text_body(tc.text().map(a::TextBody::element)),
        fill: fill(properties.map(a::TableCellProperties::element)),
        border_top: line(properties.and_then(a::TableCellProperties::border_top)),
        border_bottom: line(properties.and_then(a::TableCellProperties::border_bottom)),
        border_left: line(properties.and_then(a::TableCellProperties::border_left)),
        border_right: line(properties.and_then(a::TableCellProperties::border_right)),
        grid_span: span(tc.grid_span()),
        row_span: span(tc.row_span()),
        h_merge: is_true(tc.h_merge()),
        v_merge: is_true(tc.v_merge()),
        margin_left: properties.and_then(a::TableCellProperties::margin_left),
        margin_right: properties.and_then(a::TableCellProperties::margin_right),
        margin_top: properties.and_then(a::TableCellProperties::margin_top),
        margin_bottom: properties.and_then(a::TableCellProperties::margin_bottom),
        anchor: anchor.map(str::to_owned),
    }
}
