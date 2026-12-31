//! Owns: `ppt_add_connector` (pptx-agent 0.1's): straight, elbow and curved connectors added
//! to a slide (or a layout or a master), each end on a shape -- glued to the site on the side
//! named, or facing the other end -- or at a point; routed as PowerPoint routes them
//! (`ooxml_drawingml::connectors`), made as 0.1 makes one (`ooxml_slides::new_shapes`: its id
//! the lowest free one the ledger gives, its name PowerPoint's, its stamp in place) in the look
//! the theme defines for lines, then its outline; each named by its `ref`. An end on a group is glued to one of its members
//! ([`group`]), which `data.joined` names.
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

mod group;
mod sites;

use super::new_look::{begun, theme_part, undrawn_said};
use super::{change_properties, emu, outline_of, outlined, says_nothing, shape_at};
use crate::args::{AddConnector, AddConnectorItem, AddConnectorKind, End as EndArg, Side as SideArg};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::{host_at, Host};
use crate::text::Found;
use ooxml_drawingml::connectors::{bent_frame, route, straight_frame, End, Frame, Kind};
use ooxml_fonts::OfficeTables;
use ooxml_slides::default_text::Made;
use ooxml_slides::new_shapes::{connector, connector_name, default_name, with_shape_added, Glued};
use ooxml_slides::Deck;
use ooxml_tools::news::News;
use ooxml_tools::{Done, ErrorCode, Refusal, ToolError, ToolResult, WayOut};
use serde_json::{json, Map, Value};
use sites::Side;
pub(crate) use sites::Sited;
use std::sync::Arc;

/// `ppt_add_connector`.
pub fn add_connector(args: &AddConnector, call: &DeckCall<'_>) -> ToolResult {
    if args.items.is_empty() {
        return ToolResult::nothing_given("added", "items");
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let edit = AddConnectorEdit { args };
    let edited = match editor.run(&edit) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let created: Vec<String> = edited
        .out
        .get("created")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let mut done = Done::new(format!("Added {} connector(s)", created.len()));
    done.refs = args
        .items
        .iter()
        .zip(&created)
        .filter_map(|(item, address)| Some((item.ref_.clone().filter(|r| !r.is_empty())?, address.clone())))
        .collect();
    done.news = Some(News::made(&created).of(&edited.out, &["joined"]).into());
    done.created = created;
    let warnings = edited.out.get("warnings").and_then(Value::as_array);
    done.warnings = warnings
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if let Some(joined) = edited
        .out
        .get("joined")
        .filter(|j| j.as_array().is_some_and(|j| !j.is_empty()))
    {
        done.data = Some(json!({ "joined": joined }).into());
    }
    ToolResult::done(done)
}

/// The edit: each item made, in order.
struct AddConnectorEdit<'a> {
    args: &'a AddConnector,
}

impl DeckEdit for AddConnectorEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let (mut created, mut joined, mut warnings) = (Vec::new(), Vec::new(), Vec::new());
        for (index, item) in self.args.items.iter().enumerate() {
            let (address, ends) = self.add(working, item, &format!("items[{index}]"), &mut warnings)?;
            joined.extend(ends.into_iter().map(|mut end| {
                end.insert("connector".into(), Value::from(address.as_str()));
                end
            }));
            created.push(address);
        }
        Ok(json!({ "created": created, "joined": joined, "warnings": warnings }))
    }
}

/// A site a connector's end is glued to: its shape's `cNvPr@id` and its index.
type Site = (String, usize);

/// An end as an item gives it: a shape and the side named, or a point (EMU).
enum Given {
    Shape(Found, SideArg),
    Point(f64, f64),
}

impl AddConnectorEdit<'_> {
    /// One item made: its address, and what is said of an end on a group.
    fn add(
        &self,
        working: &mut Working,
        item: &AddConnectorItem,
        field: &str,
        warnings: &mut Vec<String>,
    ) -> Result<(String, Vec<Map<String, Value>>), ToolError> {
        let begin = given_end(working, &item.from_, &format!("{field}.from"))?;
        let finish = given_end(working, &item.to, &format!("{field}.to"))?;
        let host = self.host(working, &begin, &finish, field)?;
        // what the ends are read on: the deck, or where one is new in this call, the deck as
        // the edit has left it
        let deck = deck_with(working, [&begin, &finish])?;
        let ([begin, finish], joined) = group::joined(&deck, working.office(), [begin, finish], field)?;
        let (ends, glued) = placed_ends((&deck, working.office()), &host, [&begin, &finish], field)?;
        let (Some(start), Some(end)) = (ends.first(), ends.get(1)) else {
            return Err(internal("an end went missing"));
        };
        let kind = match item.kind {
            AddConnectorKind::Straight => Kind::Straight,
            AddConnectorKind::Elbow => Kind::Elbow,
            AddConnectorKind::Curved => Kind::Curved,
        };
        let frame = frame_of(kind, start, end)?;
        let id = working
            .new_shape_ids(&host.key, &host.part, 1)?
            .first()
            .copied()
            .ok_or_else(|| internal("the ledger drew no id"))?;
        let name = item
            .name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| default_name(connector_name(kind), id));
        let glue = |k: usize| -> Option<Glued<'_>> {
            glued
                .get(k)
                .and_then(Option::as_ref)
                .map(|(raw, site)| (raw.as_str(), *site))
        };
        let element = connector(id, &name, &frame, glue(0), glue(1));
        let theme = theme_part(working, &host.part);
        let (element, _) = begun(working, &host.part, theme.as_deref(), Made::Line, &element)?;
        let local = id.to_string();
        warnings.extend(undrawn_said(&element, item.line.as_ref(), &host.address(&local)));
        let tree = working.tree(&host.part)?;
        let root = with_shape_added(tree.root(), element)
            .ok_or_else(|| internal(format!("{} has no shape tree", host.part)))?;
        working.put(&host.part, tree.with_root(Arc::new(root)));
        if let Some(line) = item.line.as_ref().filter(|l| !says_nothing(l)) {
            let outline = outline_of(line)?;
            change_properties(working, &host.part, &local, |properties, a| {
                outlined(properties, a, &outline);
            })?;
        }
        Ok((host.address(&local), joined))
    }

    /// Where the connector goes (0.1's): the slide its shape ends are on, else the `slide`
    /// named.
    ///
    /// # Errors
    /// Shape ends on two slides; two points and no slide named; a slide that is not one.
    fn host(&self, working: &Working, begin: &Given, finish: &Given, field: &str) -> Result<Host, ToolError> {
        let shapes: Vec<&Found> = [begin, finish]
            .into_iter()
            .filter_map(|g| match g {
                Given::Shape(found, _) => Some(found),
                Given::Point(..) => None,
            })
            .collect();
        let deck = working.deck();
        if let Some(first) = shapes.first() {
            if shapes.iter().any(|other| other.part != first.part) {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    "both ends must be on one slide",
                    WayOut::names(shape_addresses(deck, first)).unwrap_or_else(|| WayOut::one(Value::from("x, y"))),
                )
                .at(format!("{field}.to.shape")));
            }
            return host_at(deck, &first.sheet.to_string(), &format!("{field}.from.shape"));
        }
        match &self.args.slide {
            Some(slide) => host_at(deck, slide, "slide"),
            None => {
                let slides = deck.slides().iter().take(50).map(|s| format!("s:{}", s.id));
                Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    "name the slide when both ends are points",
                    WayOut::names(slides).unwrap_or_else(|| WayOut::one(Value::from("describe"))),
                )
                .at("slide"))
            }
        }
    }
}

/// Where the connector's ends are on the slide, and the sites it is glued to (0.1's
/// `_resolve_end` after the tool's sides): a shape's end on the site towards the side named,
/// both shapes facing each other where not named (0.1's `_auto_sides`), else the start's
/// right and the end's left.
///
/// # Errors
/// A shape without sites, or whose `cNvPr@id` is not unique; one that cannot be read.
fn placed_ends(
    (deck, office): (&Deck, &Arc<OfficeTables>),
    host: &Host,
    given: [&Given; 2],
    field: &str,
) -> Result<(Vec<End>, Vec<Option<Site>>), ToolError> {
    let mut sited = given.map(|end| match end {
        Given::Shape(found, side) => Sited::of(deck, office, found).map(|s| (s, *side)),
        Given::Point(..) => None,
    });
    if let [Some((first, a)), Some((second, b))] = &mut sited {
        let (auto_a, auto_b) = auto_sides(first.drawn, second.drawn);
        if *a == SideArg::Auto {
            *a = auto_a;
        }
        if *b == SideArg::Auto {
            *b = auto_b;
        }
    }
    let mut ends = Vec::new();
    let mut glued = Vec::new();
    for (position, (end, which)) in given.into_iter().zip(["from", "to"]).enumerate() {
        let at = format!("{field}.{which}.shape");
        match (end, sited.get(position).and_then(Option::as_ref)) {
            (Given::Shape(..), Some((shape, side))) => {
                let side = match side {
                    SideArg::Top => Side::Top,
                    SideArg::Bottom => Side::Bottom,
                    SideArg::Left => Side::Left,
                    SideArg::Right => Side::Right,
                    SideArg::Auto if position == 0 => Side::Right,
                    SideArg::Auto => Side::Left,
                };
                let site = shape.site_towards(side, &at, || shapes_with_sites(deck, office, host))?;
                let raw = shape.raw_id(&at)?;
                ends.push(
                    shape
                        .ends
                        .get(site)
                        .copied()
                        .ok_or_else(|| internal("a site went missing"))?,
                );
                glued.push(Some((raw.to_owned(), site)));
            }
            (Given::Point(x, y), _) => {
                ends.push(End::free((*x, *y)));
                glued.push(None);
            }
            (Given::Shape(found, _), None) => {
                return Err(internal(format!("{}.{} could not be read", found.sheet, found.local)));
            }
        }
    }
    Ok((ends, glued))
}

/// An end as the item gives it (0.1's `_end`): a shape found in the deck (or made earlier in
/// this call), else a point.
///
/// # Errors
/// A shape and a point both, or neither; a shape that is not there.
fn given_end(working: &Working, end: &EndArg, field: &str) -> Result<Given, ToolError> {
    if let Some(shape) = &end.shape {
        if end.x.is_some() || end.y.is_some() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "an end is a shape or a point, not both",
                WayOut::names(["shape", "x, y"]).unwrap_or_else(|| WayOut::one(Value::from("shape"))),
            )
            .at(format!("{field}.x")));
        }
        let at = format!("{field}.shape");
        let found = match shape_at(working.deck(), shape, &at) {
            Err(error) if error.code() == ErrorCode::Refusal(Refusal::NotFound) => {
                // a shape this call made is in the deck as the edit has left it
                shape_at(&working.deck_now()?, shape, &at).map_err(|_| error)?
            }
            other => other?,
        };
        return Ok(Given::Shape(found, end.side.unwrap_or(SideArg::Auto)));
    }
    match (end.x, end.y) {
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        (Some(x), Some(y)) => Ok(Given::Point(emu(x) as f64, emu(y) as f64)),
        _ => Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "an end needs a shape, or both x and y",
            WayOut::names(["shape", "x, y"]).unwrap_or_else(|| WayOut::one(Value::from("shape"))),
        )
        .at(format!("{field}.shape"))),
    }
}

/// The deck the ends are read on: as opened, unless an end is a shape it has not.
///
/// # Errors
/// As [`Working::deck_now`].
fn deck_with(working: &Working, ends: [&Given; 2]) -> Result<Deck, ToolError> {
    let deck = working.deck();
    let known = |found: &Found| {
        deck.shape_index(&found.part)
            .is_ok_and(|index| index.find(&found.local).is_some())
    };
    let all_known = ends.iter().all(|end| match end {
        Given::Shape(found, _) => known(found),
        Given::Point(..) => true,
    });
    if all_known {
        Ok(deck.clone())
    } else {
        working.deck_now()
    }
}

/// Sides that face each other (0.1's `_auto_sides`): bottom to top when the second shape is
/// wholly below the first, top to bottom wholly above, else side to side. A shape that draws
/// nothing faces right to left.
fn auto_sides(first: Option<(i64, i64, i64, i64)>, second: Option<(i64, i64, i64, i64)>) -> (SideArg, SideArg) {
    let (Some(a), Some(b)) = (first, second) else {
        return (SideArg::Right, SideArg::Left);
    };
    let (a_bottom, b_bottom) = (a.1 + a.3, b.1 + b.3);
    if b.1 >= a_bottom {
        return (SideArg::Bottom, SideArg::Top);
    }
    if b_bottom <= a.1 {
        return (SideArg::Top, SideArg::Bottom);
    }
    if b.0 >= a.0 + a.2 {
        return (SideArg::Right, SideArg::Left);
    }
    if b.0 + b.2 <= a.0 {
        return (SideArg::Left, SideArg::Right);
    }
    // centres compared as 0.1 compares them: halves of whole EMU
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    let centre = |x: i64, w: i64| x as f64 + w as f64 / 2.0;
    if centre(b.0, b.2) >= centre(a.0, a.2) {
        (SideArg::Right, SideArg::Left)
    } else {
        (SideArg::Left, SideArg::Right)
    }
}

/// The frame of a connector of `kind` from `start` to `end` (0.1's `_frame_in`, in the
/// slide's space: a connector is added to the shape tree itself).
///
/// # Errors
/// None in practice: a route has three to six points.
fn frame_of(kind: Kind, start: &End, end: &End) -> Result<Frame, ToolError> {
    match kind {
        Kind::Straight => Ok(straight_frame(start.point, end.point)),
        _ => bent_frame(&route(start, end), kind.family()).ok_or_else(|| internal("a route of other than 2 to 5 runs")),
    }
}

/// The shapes of the host that have connection sites, as a refusal lists them.
fn shapes_with_sites(deck: &Deck, office: &Arc<OfficeTables>, host: &Host) -> Vec<String> {
    let Ok(index) = deck.shape_index(&host.part) else {
        return Vec::new();
    };
    index
        .shapes()
        .iter()
        .filter_map(|entry| {
            let found = Found {
                part: host.part.clone(),
                sheet: host.sheet.clone(),
                local: entry.local.clone(),
            };
            let sited = Sited::of(deck, office, &found)?;
            (!sited.ends.is_empty()).then_some(sited.address)
        })
        .take(50)
        .collect()
}

/// The shapes on the slide `found` is on, as a refusal lists them.
fn shape_addresses(deck: &Deck, found: &Found) -> Vec<String> {
    crate::text::shape_options(deck, &found.part, &found.sheet.to_string())
}

fn internal(message: impl Into<String>) -> ToolError {
    ToolError::internal(message, "tools-slides:add_connector")
}

#[cfg(test)]
mod tests;
