//! Owns: what `ppt_arrange` align lines shapes up with ([`To`]): one another, the slide, the content
//! area, or a table's cell or row on the slide ([`Cells`]) -- where in that a shape goes
//! ([`Cells::stand`]), and each then tied to the cell its middle is in ([`Cells::tie`]), so that it moves
//! along with it as an icon `ppt_add_picture` puts there does (`ooxml_slides::cell_bond`).
//!
//! Not tied: a table, a connector, a placeholder, a member of a group (but one tied before is tied
//! anew), a group that holds a table or a tied shape, and what stands in no cell of what is named.
//!
//! Must not: move a shape ([`super::boxes`]), lay a table out ([`CellTable`]), or keep a tied shape with
//! its cell afterwards (`crate::shapes::bonded`).

use super::boxes::Mover;
use super::line_up::{at_edge, BOXES};
use super::{address, Answer};
use crate::args::{Arrange, ArrangeEdge};
use crate::edit::Working;
use crate::read::sheet::Frame;
use crate::shapes::bonded::close;
use crate::shapes::element_now;
use crate::shapes::frames::{slide_bounds, whole};
use crate::shapes::moving::{path_of, placement};
use crate::tables::cell_places::holds;
use crate::tables::cell_table::{cells_for, CellTable};
use crate::text::cells::{cell_step, table_of};
use crate::text::{resolve_at, text_address, Found};
use ooxml_base::pyfmt::repr_str;
use ooxml_slides::cell_bond::{with_bond, CellBond};
use ooxml_slides::table::{cell, rows};
use ooxml_slides::ShapeId;
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use ooxml_xml::view::{child, elements, local};
use ooxml_xml::Element;
use serde_json::{Map, Value};

/// What `to` takes beside a cell and a row.
const WORDS: [&str; 3] = ["shapes", "slide", "content_area"];

/// Said with `not_tied`.
const NOT_TIED: &str = "not_tied: does not move along with the table: a table, a connector, a placeholder, a member \
of a group, a group with a table or a tied shape in it, or a shape whose middle is in no cell named";

/// What shapes are lined up with.
pub(super) enum To {
    /// Their own bounds.
    Shapes,
    /// The slide.
    Slide,
    /// The content area.
    ContentArea,
    /// A cell or a row of a table.
    Cells(Box<Cells>),
}

/// A cell of a table, or a row of one.
pub(super) struct Cells {
    table: CellTable,
    row: usize,
    /// `None`: the whole row.
    column: Option<usize>,
}

/// What became of one shape lined up with a cell or a row.
struct Tie {
    /// The cell it is tied to, by address.
    cell: String,
    /// Where it stands on the slide.
    frame: Frame,
    /// Whether it was not so tied before.
    new: bool,
}

/// The shapes a warning names.
const NAMED: usize = 10;

/// A warning for each cell where shapes the call lined up (`tied`) lie on each other, by their boxes, and
/// it moved or tied one of them (`changed`).
fn piled(tied: &[(String, Tie)], changed: &[String]) -> Vec<String> {
    let mut cells: Vec<&str> = Vec::new();
    for (_, tie) in tied {
        if !cells.contains(&tie.cell.as_str()) {
            cells.push(&tie.cell);
        }
    }
    let on = |a: Frame, b: Frame| a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
    let warning = |cell: &str| {
        let own: Vec<&(String, Tie)> = tied.iter().filter(|(_, tie)| tie.cell == cell).collect();
        let on_another = |(name, tie): &(String, Tie)| own.iter().any(|(n, t)| n != name && on(t.frame, tie.frame));
        let piled: Vec<&str> = own
            .iter()
            .filter(|shape| on_another(shape))
            .map(|(name, _)| name.as_str())
            .collect();
        if !piled.iter().any(|name| changed.iter().any(|own| own == name)) {
            return None;
        }
        let named: Vec<&str> = piled.iter().take(NAMED).copied().collect();
        let more = match piled.len() - named.len() {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        let (count, named) = (piled.len(), named.join(", "));
        Some(format!("{count} shapes lie on each other in {cell}: {named}{more}"))
    };
    cells.into_iter().filter_map(warning).collect()
}

/// A refusal of what `to` says.
fn refused(message: String) -> ToolError {
    let way_out = WayOut::names(WORDS).unwrap_or_else(|| WayOut::one(Value::from("slide")));
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("to")
}

impl To {
    /// What `args.to` says for shapes on `host`'s sheet; `arguments` as the call gave them.
    ///
    /// # Errors
    /// No word it takes, no table's cell or row (the table's cells its options), or one of another
    /// slide; as [`CellTable::of`].
    pub(super) fn of(
        working: &mut Working,
        mover: &Mover<'_>,
        (args, arguments): (&Arrange, &Map<String, Value>),
        host: &Found,
    ) -> Result<To, ToolError> {
        let given = args.to.as_deref().unwrap_or_default().trim();
        match given.to_lowercase().replace([' ', '-'], "_").as_str() {
            "" | "shapes" => return Ok(To::Shapes),
            "slide" => return Ok(To::Slide),
            "content_area" => return Ok(To::ContentArea),
            _ => {}
        }
        let (head, step) = given.split_once('/').unwrap_or((given, ""));
        let takes = "to takes shapes, slide, content_area, or a table's cell (256.7/cell2,0) or row (256.7/row2)";
        if ShapeId::parse(head).is_err() {
            return Err(refused(format!("to is {}; {takes}", repr_str(given))));
        }
        let found = resolve_at(working.deck(), head, "to")?;
        let frame = found.element(working.deck());
        let Some(table) = frame.as_deref().and_then(table_of) else {
            return Err(refused(format!("{head} is no table; {takes}")));
        };
        if found.part != host.part {
            return Err(refused(format!(
                "{given} is on another slide than {}: name a table on that slide",
                address(host)
            )));
        }
        let row = step.strip_prefix("row").and_then(|row| row.parse::<usize>().ok());
        let named = match (cell_step(step), row) {
            (Some((row, column)), _) => cell(table, row, column).map(|_| (row, Some(column))),
            (None, Some(row)) => (row < rows(table).count()).then_some((row, None)),
            _ => None,
        };
        let Some((row, column)) = named else {
            return Err(no_cell(given, (&found, table), (step, arguments)));
        };
        let table = CellTable::of(working, found, mover.measuring)?;
        let table = table.ok_or_else(|| refused(format!("{given} is in no table of a slide; {takes}")))?;
        Ok(To::Cells(Box::new(Cells { table, row, column })))
    }

    /// Its name in the reply's summary.
    pub(super) fn name(&self) -> String {
        match self {
            To::Shapes => "the shapes".to_owned(),
            To::Slide => "the slide".to_owned(),
            To::ContentArea => "the content area".to_owned(),
            To::Cells(cells) => cells.address(),
        }
    }
}

/// The refusal of `given`, a table's that is no cell or row of it: its cells there, and the call with the
/// first.
fn no_cell(
    given: &str,
    (found, table): (&Found, &Element),
    (step, arguments): (&str, &Map<String, Value>),
) -> ToolError {
    let listed = cells_for((found, table), step);
    let own = text_address(found, None);
    let message = format!("{given} is no cell or row of the table: name a cell, or a row as {own}/row0");
    let Some(first) = listed.first().cloned() else {
        return refused(message);
    };
    let mut arguments = arguments.clone();
    arguments.insert("to".into(), Value::from(first));
    let call = TryCall {
        tool: "ppt_arrange".to_owned(),
        arguments,
        fill: Vec::new(),
    };
    let way_out = match WayOut::names(listed) {
        Some(cells) => cells.and_call(call),
        None => WayOut::call(call),
    };
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("to")
}

impl Cells {
    /// Its address: `256.7/cell2,0`, `256.7/row2`.
    fn address(&self) -> String {
        match self.column {
            Some(column) => text_address(&self.table.found, Some((self.row, column))),
            None => format!("{}/row{}", text_address(&self.table.found, None), self.row),
        }
    }

    /// Where it is on the slide: left, top, width and height; a merged cell with all it covers.
    pub(super) fn area(&self) -> Frame {
        let places = &self.table.places;
        let region = match self.column {
            Some(column) => places.region((self.row, column)),
            None => places.row(self.row),
        };
        let (x0, y0, x1, y1) = places.rect(&region);
        (whole(x0), whole(y0), whole(x1 - x0), whole(y1 - y0))
    }

    /// Where a shape that draws `drawn` goes in `area`, its left and its top (`None`: as it is): on `edge`,
    /// else in the middle, of a cell both ways, of a row down it alone. One that is not in the cell, or the
    /// row, the way `edge` does not say comes to the middle of it that way.
    pub(super) fn stand(&self, edge: Option<ArrangeEdge>, area: Frame, drawn: Frame) -> (Option<f64>, Option<f64>) {
        let size = (drawn.2, drawn.3);
        let (left, top) = edge.map_or((None, None), |edge| at_edge(edge, area, size));
        let within =
            |from: i64, size: i64, start: i64, length: i64| (start..=start + length).contains(&(from + size / 2));
        let across = self.column.is_some() && (edge.is_none() || !within(drawn.0, drawn.2, area.0, area.2));
        let down = edge.is_none() || !within(drawn.1, drawn.3, area.1, area.3);
        let middle = (
            at_edge(ArrangeEdge::Center, area, size).0.filter(|_| across),
            at_edge(ArrangeEdge::Middle, area, size).1.filter(|_| down),
        );
        (left.or(middle.0), top.or(middle.1))
    }

    /// Refuses `shapes` where one is the table itself, or a group it is in.
    ///
    /// # Errors
    /// So; as [`path_of`].
    pub(super) fn refuse_own(&self, working: &mut Working, shapes: &[Found]) -> Result<(), ToolError> {
        let own = path_of(working, &self.table.found)?;
        for shape in shapes {
            if own.starts_with(&path_of(working, shape)?) {
                let others = shapes.iter().filter(|other| *other != shape).map(address);
                let message = format!("{} cannot go in {}: it has that table", address(shape), self.address());
                let way_out = WayOut::names(others).unwrap_or_else(|| WayOut::one(Value::from("to slide")));
                return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("targets"));
            }
        }
        Ok(())
    }

    /// `shapes`, where they now stand, tied to the cells their middles are in, and `answer` told: the cell of
    /// each, those not tied, those that lie on each other, and a shape tied that did not move among the
    /// changed.
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub(super) fn tie_all(
        &self,
        working: &mut Working,
        shapes: &[Found],
        answer: &mut Answer,
    ) -> Result<(), ToolError> {
        let (mut tied, mut loose) = (Vec::new(), Vec::new());
        for shape in shapes {
            let name = address(shape);
            let Some(tie) = self.tie(working, shape)? else {
                loose.push(name);
                continue;
            };
            if tie.new && !answer.changed.contains(&name) {
                answer.changed.push(name.clone());
            }
            tied.push((name, tie));
        }
        answer.warnings.extend(piled(&tied, &answer.changed));
        let cells = tied.into_iter().map(|(name, tie)| (name, Value::from(tie.cell)));
        let cells: Map<String, Value> = cells.collect();
        let mut said = Map::new();
        if !cells.is_empty() {
            let more = cells.len().saturating_sub(BOXES);
            let summary = answer.summary.take().unwrap_or_default();
            let to = match cells.len() {
                1 => "1 tied to its cell, to move with it".to_owned(),
                count => format!("{count} tied to their cells, to move with them"),
            };
            answer.summary = Some(format!("{summary}; {to}"));
            said.insert("cells".into(), Value::Object(cells.into_iter().take(BOXES).collect()));
            if more > 0 {
                said.insert("cells_left_out".into(), Value::from(more));
            }
        }
        if !loose.is_empty() {
            let more = loose.len().saturating_sub(BOXES);
            loose.truncate(BOXES);
            said.insert("not_tied".into(), Value::from(loose));
            if more > 0 {
                said.insert("not_tied_left_out".into(), Value::from(more));
            }
            said.insert("not_tied_note".into(), Value::from(NOT_TIED));
        }
        // (the one cell a call names is what it says itself)
        let news = said
            .iter()
            .filter(|(name, _)| self.column.is_none() || !name.starts_with("cells"));
        answer
            .told
            .extend(news.map(|(name, value)| (name.clone(), value.clone())));
        if let Some(Value::Object(data)) = &mut answer.data {
            data.extend(said);
        }
        Ok(())
    }

    /// `shape` tied to the cell its middle is in, in place of one it was tied to; `None` where it is not one
    /// that is tied, or stands in none of the cells named. It stands where in the cell it did, at a side
    /// say, where that is where it is; else as far from the middle as it is.
    ///
    /// # Errors
    /// As [`Working::tree`].
    fn tie(&self, working: &mut Working, shape: &Found) -> Result<Option<Tie>, ToolError> {
        let member = path_of(working, shape)?.len() > 1;
        let Some(element) = element_now(working, shape)? else {
            return Ok(None);
        };
        let was = CellBond::of(&element);
        if (member && was.is_none()) || !can_be_tied(&element) {
            return Ok(None);
        }
        let placed = placement(&working.deck_now()?, working.office(), shape);
        let Some(frame) = placed.as_ref().and_then(slide_bounds) else {
            return Ok(None);
        };
        let places = &self.table.places;
        let at = match self.column {
            Some(column) => Some((self.row, column)).filter(|at| holds(places.rect(&places.region(*at)), frame)),
            None => places
                .under(frame)
                .filter(|at| (at.0..=places.region(*at).bottom).contains(&self.row)),
        };
        let Some(at) = at else { return Ok(None) };
        let tiled = local(&element) == "grpSp";
        let from = |anchor: &str| {
            let (_, put) = places.put(at, anchor, frame, tiled);
            match close(frame, (put.0, put.1)) {
                true => (0, 0),
                false => (frame.0 - put.0, frame.1 - put.1),
            }
        };
        let kept = was.map(|was| was.anchor).filter(|anchor| from(anchor) == (0, 0));
        let anchor = kept.unwrap_or("center");
        let Some(bond) = self.table.bond(at, (anchor, frame)) else {
            return Ok(None);
        };
        let bond = CellBond {
            nudge: from(anchor),
            ..bond
        };
        let new = was != Some(bond);
        if new {
            // (one tied so already is not even stamped: a call that changes nothing makes no version)
            working.change_shape(&shape.part, &shape.local, |shape| {
                Some((with_bond(shape, Some(&bond))?, ()))
            })?;
        }
        let region = places.region(at);
        Ok(Some(Tie {
            cell: text_address(&self.table.found, Some((region.top, region.left))),
            frame,
            new,
        }))
    }
}

/// Whether `shape` is of a kind that is tied to a cell.
fn can_be_tied(shape: &Element) -> bool {
    fn holds_own(group: &Element) -> bool {
        group.child_elements().any(|member| {
            let own = table_of(member).is_some() || CellBond::of(member).is_some();
            own || local(member) == "grpSp" && holds_own(member)
        })
    }
    let placeholder = elements(shape)
        .find(|own| local(own).starts_with("nv"))
        .and_then(|own| child(own, "nvPr"))
        .is_some_and(|own| child(own, "ph").is_some());
    let kind = local(shape);
    !placeholder && kind != "cxnSp" && table_of(shape).is_none() && !(kind == "grpSp" && holds_own(shape))
}
