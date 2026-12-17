//! Owns: where a text tool's item writes -- a shape's own text, the cells of its table, or a
//! slide's speaker notes ([`Place`]) -- and each body there changed in place
//! ([`change_bodies`], [`change_holders`]): a shape's id stamped on its first mutation, notes
//! never (they are not addressed by shape); and the hanging indent a character bullet takes
//! there, PowerPoint's for the size its paragraph is drawn at ([`hangings`]: 0.1's
//! `set_bullet(hanging=True)`), read through the one inheritance resolver.
//!
//! Must not: write DrawingML itself (`ooxml_drawingml::text_format` does), or make a notes
//! page (the caller makes it first, where it writes one).

use super::cells::{table_of, with_cells};
use super::Found;
use crate::edit::Working;
use ooxml_drawingml::text_format::{cell_body, shape_body};
use ooxml_slides::new_parts::notes;
use ooxml_slides::reshape::{shape_at, with_shape};
use ooxml_slides::ShapeIndex;
use ooxml_slides_layout::resolve::{resolve_shape, Kind};
use ooxml_slides_layout::text::ResolvedBody;
use ooxml_slides_layout::text_chain::DEFAULT_SIZE;
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, local};
use ooxml_xml::Element;
use std::sync::Arc;

/// Where internal errors say they came from.
const WHERE: &str = "tools-slides:text";
/// The hanging indent PowerPoint gives a bullet, EMU, by the largest size it is for (0.1's
/// `BULLET_HANGING`, measured in PowerPoint 16).
const BULLET_HANGING: [(f64, i64); 8] = [
    (12.0, 171_450),
    (18.0, 285_750),
    (25.0, 342_900),
    (35.0, 457_200),
    (44.0, 571_500),
    (55.0, 685_800),
    (72.0, 857_250),
    (f64::INFINITY, 1_143_000),
];

/// What in a body an item reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// All of it.
    Body,
    /// Paragraph `n`.
    Paragraph(usize),
    /// Run `run` of paragraph `paragraph`.
    Run { paragraph: usize, run: usize },
}

/// Where an item's text is.
#[derive(Clone, Copy)]
pub(crate) enum Place<'a> {
    /// A shape's own text, or (`cells` not empty) those cells of its table.
    Shape {
        found: &'a Found,
        cells: &'a [(usize, usize)],
    },
    /// The speaker notes on a notes page: its notes placeholder's text.
    Notes(&'a str),
}

/// A holder: `None` for a shape's (or the notes') own body, else a table's cell.
pub(crate) type Holder = Option<(usize, usize)>;

/// A holder's body as stored and as resolved.
type HeldBody<'r> = (Holder, Option<Arc<Element>>, Option<&'r ResolvedBody>);

/// `place` changed (a shape's id stamped first): `change` given each body it holds -- the
/// shape's or the notes' own, or each cell's -- made where `create` holds.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn change_bodies(
    working: &mut Working,
    place: Place<'_>,
    create: bool,
    mut change: impl FnMut(&mut Owned, Holder),
) -> Result<(), ToolError> {
    change_holders(working, place, |holder, cell| {
        let body = match cell {
            None => shape_body(holder, create),
            Some(_) => cell_body(holder, create),
        };
        body.map(|body| change(body, cell)).is_some()
    })
}

/// `place` changed (a shape's id stamped first): `change` given the shape (or the notes
/// placeholder) or each of its table's cells (`a:tc`), saying whether it changed it.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn change_holders(
    working: &mut Working,
    place: Place<'_>,
    mut change: impl FnMut(&mut Owned, Holder) -> bool,
) -> Result<(), ToolError> {
    let opened = |shape: &Element, change: &mut dyn FnMut(&mut Owned, Holder) -> bool| {
        let mut owned = Owned::open(shape);
        change(&mut owned, None).then(|| owned.close())
    };
    match place {
        Place::Notes(part) => {
            let tree = working.tree(part)?;
            if let Some(root) = notes::with_body(tree.root(), |shape| opened(shape, &mut change)) {
                working.put(part, tree.with_root(Arc::new(root)));
            }
        }
        Place::Shape { found, cells } => {
            working.mutating(&found.part, &found.local)?;
            let tree = working.tree(&found.part)?;
            let root = with_shape(tree.root(), &found.local, |shape| {
                if cells.is_empty() {
                    opened(shape, &mut change)
                } else {
                    with_cells(shape, cells, |tc, cell| change(tc, Some(cell)))
                }
            });
            if let Some(root) = root {
                working.put(&found.part, tree.with_root(Arc::new(root)));
            }
        }
    }
    Ok(())
}

/// The text body of `table`'s cell `(row, column)`, where it has one.
pub(crate) fn cell_text_body(table: &Element, (row, column): (usize, usize)) -> Option<Arc<Element>> {
    let tr = table.child_elements().filter(|e| local(e) == "tr").nth(row)?;
    let tc = tr.child_elements().filter(|e| local(e) == "tc").nth(column)?;
    child(tc, "txBody").map(|b| Arc::new(b.clone()))
}

/// Each paragraph of `scope` in each body `place` holds (its holder and its place in the
/// body) with the hanging indent its character bullet takes: PowerPoint's for the size it is
/// drawn at, where it does not hang already (0.1's `set_bullet(hanging=True)`: the effective
/// indent negative keeps the indents). The size is its first run's with text, else its end
/// mark's, else its first run's, else -- a paragraph with none of them -- the size its level
/// takes (the resolver's), times the stored autofit scale.
///
/// # Errors
/// An internal error where the deck as written cannot be read.
pub(crate) fn hangings(
    working: &Working,
    place: Place<'_>,
    scope: Scope,
) -> Result<Vec<(Holder, usize, Option<i64>)>, ToolError> {
    let deck = working.deck_now()?;
    let (part, local_id, cells) = match place {
        Place::Shape { found, cells } => (found.part.as_str(), Some(found.local.as_str()), cells),
        Place::Notes(part) => (part, None, &[][..]),
    };
    let tree = deck
        .package()
        .tree(part)
        .ok()
        .flatten()
        .ok_or_else(|| ToolError::internal(format!("no part {part}"), WHERE))?;
    let path = match local_id {
        Some(id) => ShapeIndex::of_part(tree.root()).find(id).map(|i| i.path.clone()),
        None => notes::body_path(tree.root()),
    };
    let Some(path) = path else {
        return Ok(Vec::new());
    };
    let Some(shape) = shape_at(tree.root(), &path) else {
        return Ok(Vec::new());
    };
    let resolved =
        resolve_shape(&deck, working.office(), part, &path).map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let holders: Vec<HeldBody<'_>> = if cells.is_empty() {
        let body = resolved.as_ref().and_then(|e| match &e.kind {
            Kind::Shape(look) => look.text.as_ref(),
            _ => None,
        });
        vec![(None, child(shape, "txBody").map(|b| Arc::new(b.clone())), body)]
    } else {
        let table = table_of(shape);
        let look = resolved.as_ref().and_then(|e| match &e.kind {
            Kind::Table(look) => Some(&**look),
            _ => None,
        });
        cells
            .iter()
            .map(|&(r, c)| {
                let stored = table.and_then(|t| cell_text_body(t, (r, c)));
                let body = look
                    .and_then(|l| l.rows.get(r))
                    .and_then(|row| row.cells.get(c))
                    .and_then(|cell| cell.text.as_ref());
                (Some((r, c)), stored, body)
            })
            .collect()
    };
    let mut out = Vec::new();
    for (holder, stored, body) in holders {
        let places: Vec<usize> = stored
            .map(|b| {
                b.children()
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.as_element().is_some_and(|e| local(e) == "p"))
                    .map(|(i, _)| i)
                    .collect()
            })
            .unwrap_or_default();
        let chosen: Vec<usize> = match scope {
            Scope::Paragraph(p) | Scope::Run { paragraph: p, .. } => vec![p],
            Scope::Body => (0..places.len()).collect(),
        };
        for p in chosen {
            let Some(at) = places.get(p) else {
                continue;
            };
            out.push((holder, *at, hanging(body, p)));
        }
    }
    Ok(out)
}

/// The hanging indent paragraph `p` of `body` (as resolved) takes for a character bullet;
/// none where it hangs already.
fn hanging(body: Option<&ResolvedBody>, p: usize) -> Option<i64> {
    let paragraph = body.and_then(|b| b.paragraphs.get(p));
    let indent = paragraph.and_then(|p| p.properties.indent).unwrap_or(0.0);
    (indent >= 0.0).then(|| {
        let scale = body.map_or(1.0, |b| b.properties.font_scale);
        let size = paragraph.map_or(DEFAULT_SIZE, |p| {
            let first = p.runs.iter().find(|r| !r.text.is_empty());
            let own = match (first, &p.end) {
                (Some(run), _) => run.properties.font_size,
                (None, Some(end)) => end.font_size,
                (None, None) => p.runs.first().and_then(|r| r.properties.font_size),
            };
            own.unwrap_or(p.default_size)
        });
        bullet_hanging(ooxml_base::pyfmt::round2(size * scale))
    })
}

/// The hanging indent, EMU, PowerPoint gives a bullet at `size` points (0.1's
/// `bullet_hanging`).
fn bullet_hanging(size: f64) -> i64 {
    BULLET_HANGING
        .iter()
        .find(|(limit, _)| size <= *limit)
        .map_or(1_143_000, |(_, amount)| *amount)
}
