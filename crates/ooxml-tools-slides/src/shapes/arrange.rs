//! Owns: `ppt_arrange` (pptx-agent 0.1's): its targets resolved and its options checked
//! against the action they are for, then the action -- the z-order ([`order`]: front, back,
//! forward, backward), moving ([`shift`]), grouping ([`grouping`]: group, ungroup), duplicating ([`duplicate`]),
//! deleting ([`delete`]), aligning and distributing ([`line_up`]), aligning to a table's cell, which ties the
//! shape to it ([`to_cell`]), laying out in a grid or a flow ([`layout`]), on what the shapes draw ([`boxes`]) -- and its reply: the shapes it
//! created, removed and changed, a new group's or copy's ref, and what lining up or laying
//! out did.
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

mod boxes;
pub(crate) mod delete;
mod duplicate;
mod grouping;
pub(crate) mod layout;
mod line_up;
mod order;
mod shift;
mod to_cell;

use super::{nothing_changed, shape_at, with_kept};
use crate::args::{Arrange, ArrangeAction};
use crate::call::DeckCall;
use crate::checks::Measuring;
use crate::edit::{DeckEdit, Working};
use crate::shapes::emu;
use crate::text::Found;
use ooxml_slides::{LedgerKey, Sheet};
use ooxml_tools::news::News;
use ooxml_tools::unchanged::Judged;
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, WayOut};
use serde_json::{json, Map, Value};
use std::sync::{Mutex, PoisonError};

/// The most shapes one duplicate with a `count` makes: what a reply names and a person looks
/// over.
const MAX_COPIES: usize = 200;

/// `ppt_arrange`.
pub fn arrange(args: &Arrange, call: &DeckCall<'_>) -> ToolResult {
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let edit = ArrangeEdit {
        args,
        arguments: call.arguments,
        judged: Mutex::default(),
        measuring: call.measuring(),
    };
    let edited = match editor.run(&edit) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let strings = |key: &str| -> Vec<String> {
        edited
            .out
            .get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default()
    };
    let summary = edited.out.get("summary").and_then(Value::as_str).map_or_else(
        || format!("{}: {} shape(s)", name(args.action), args.targets.len()),
        str::to_owned,
    );
    let judged = edit.judged.into_inner().unwrap_or_else(PoisonError::into_inner);
    let (moved, kept) = judged.split();
    let unchanged = moved.is_empty() && !kept.is_empty();
    let mut done = Done::new(if unchanged {
        nothing_changed(kept.len(), "shape", call.batch)
    } else {
        with_kept(summary, kept.len())
    });
    done.created = strings("created");
    done.removed = strings("removed");
    done.changed = strings("changed");
    done.changed.extend(moved);
    done.checked = kept;
    done.unchanged = judged.unchanged();
    done.warnings = strings("warnings");
    done.data = edited.out.get("data").filter(|d| !d.is_null()).cloned().map(Into::into);
    let told = edited.out.get("told").and_then(Value::as_object).cloned();
    let mut news = News {
        data: told.unwrap_or_default(),
        ..News::made(&done.created)
    };
    if args.action == ArrangeAction::Ungroup {
        // (the members, which the call names by their group)
        news.changed.clone_from(&done.changed);
    }
    done.news = Some(news.into());
    if let (Some(name), Some(group)) = (args.ref_.as_ref().filter(|r| !r.is_empty()), done.created.first()) {
        done.refs = vec![(name.clone(), group.clone())];
    }
    let mut result = ToolResult::done(done);
    result.app.unchanged = unchanged;
    result
}

/// The edit: the targets found, the options checked, the action taken.
struct ArrangeEdit<'a> {
    args: &'a Arrange,
    /// The call's arguments as the host took them, for a refusal's way out.
    arguments: &'a Map<String, Value>,
    /// What a move did to each shape, on the version the edit was last prepared on.
    judged: Mutex<Judged>,
    /// How the call measures (a table's rows drawn with their text).
    measuring: Measuring<'a>,
}

impl DeckEdit for ArrangeEdit<'_> {
    /// Its targets read by shape (a group's members with it), for:
    /// - the z-order: the members of the element holding each (the sheet's, where it is not
    ///   in a group), which it steps past or goes in front of or behind;
    /// - align: what each draws, the layout, master and theme its frame, its content area and
    ///   a table's text inherit from, the table whose cell or row it is lined up with, and the
    ///   connectors glued to each moved ([`super::glued::reroute`]);
    /// - move: its frame, and what that follows from, as `ppt_set_shape` reads it;
    /// - group: their frames as they inherit them, a new id from the members, its place
    ///   theirs; ungroup: its members, put in its place.
    ///
    /// Distributing, laying out, duplicating and deleting read the sheet whole.
    fn reads_shapes_only(&self) -> bool {
        use ArrangeAction::{Align, Back, Backward, Forward, Front, Group, Move, Ungroup};
        matches!(
            self.args.action,
            Front | Back | Forward | Backward | Move | Align | Group | Ungroup
        )
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let args = self.args;
        let shapes = args
            .targets
            .iter()
            .enumerate()
            .map(|(i, target)| shape_at(working.deck(), target, &format!("targets[{i}]")))
            .collect::<Result<Vec<Found>, ToolError>>()?;
        owners_check(args)?;
        for shape in &shapes {
            working.reads_shape(&shape.part, &shape.local);
            match args.action {
                ArrangeAction::Move | ArrangeAction::Align | ArrangeAction::Group => working.reads_design(&shape.part),
                ArrangeAction::Front | ArrangeAction::Back | ArrangeAction::Forward | ArrangeAction::Backward => {
                    working.reads_members(&shape.part);
                }
                _ => {}
            }
        }
        let mover = boxes::Mover {
            measuring: self.measuring,
        };
        let answer = match args.action {
            ArrangeAction::Front | ArrangeAction::Back | ArrangeAction::Forward | ArrangeAction::Backward => {
                order::reorder(working, &shapes, args.action)?;
                Answer {
                    changed: shapes.iter().map(address).collect(),
                    ..Answer::default()
                }
            }
            ArrangeAction::Move => shift::shift(working, args, &shapes)?,
            ArrangeAction::Group => Answer {
                created: vec![grouping::group(working, &shapes)?],
                ..Answer::default()
            },
            ArrangeAction::Ungroup => {
                let mut answer = Answer::default();
                for shape in &shapes {
                    answer.removed.push(address(shape));
                    answer.changed.extend(grouping::ungroup(working, shape)?);
                }
                answer
            }
            ArrangeAction::Duplicate => Answer {
                created: copied(working, args, &shapes)?,
                ..Answer::default()
            },
            ArrangeAction::Delete => {
                let mut answer = Answer::default();
                for (i, shape) in shapes.iter().enumerate() {
                    delete::delete(working, shape, i)?;
                    answer.removed.push(address(shape));
                }
                answer
            }
            ArrangeAction::Align => line_up::align(working, &mover, (args, self.arguments), &shapes)?,
            ArrangeAction::Distribute => line_up::distribute(working, &mover, args, &shapes)?,
            ArrangeAction::Grid | ArrangeAction::Flow => layout::lay_out(working, &mover, args, &shapes)?,
        };
        *self.judged.lock().unwrap_or_else(PoisonError::into_inner) = answer.judged;
        Ok(json!({
            "warnings": answer.warnings,
            "created": answer.created,
            "removed": answer.removed,
            "changed": answer.changed,
            "summary": answer.summary,
            "data": answer.data,
            "told": answer.told,
        }))
    }
}

/// What an action did: the shapes it created, removed and changed, and, where it words its
/// own, its summary and data.
#[derive(Default)]
struct Answer {
    created: Vec<String>,
    removed: Vec<String>,
    changed: Vec<String>,
    summary: Option<String>,
    data: Option<Value>,
    /// What of its data the call does not say, or says of its cells.
    told: Map<String, Value>,
    warnings: Vec<String>,
    /// What a move did to each shape.
    judged: Judged,
}

/// The copies of `shapes` a duplicate makes, set by set as the call made that often would (a
/// card's box and label stay one above the other), copy k at k times the offset, the icons of
/// a set tied to the cells of its own table ([`duplicate::Copies`]): their addresses.
///
/// # Errors
/// As [`copies`] and [`duplicate::duplicate`]; a `ref` for the copies of several targets.
fn copied(working: &mut Working, args: &Arrange, shapes: &[Found]) -> Result<Vec<String>, ToolError> {
    let count = copies(args)?;
    let mut originals = Vec::new();
    for shape in shapes {
        originals.push(duplicate::Original::of(working, shape)?);
    }
    let mut created = Vec::new();
    for copy in 1..=count {
        #[allow(clippy::cast_precision_loss, reason = "at most 200 copies")]
        let by = |d: Option<f64>| emu(d.unwrap_or(0.0) * copy as f64);
        let copies = duplicate::Copies::of(working, &originals)?;
        let by = (by(args.dx), by(args.dy));
        for (original, ids) in originals.iter().zip(copies.ids()) {
            let made = duplicate::duplicate(working, original, (ids.as_slice(), copies.beside(original)), by)?;
            created.push(address(&made));
        }
    }
    if args.ref_.as_ref().is_some_and(|r| !r.is_empty()) && created.len() != 1 {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "a ref names one new shape; duplicate one target to name its copy",
            WayOut::names(args.targets.iter().map(|t| format!("targets [{t}]")))
                .unwrap_or_else(|| WayOut::one(Value::from("targets"))),
        )
        .at("ref"));
    }
    Ok(created)
}

/// How many copies of each target a duplicate makes (`count`, 1 by default).
///
/// # Errors
/// More than [`MAX_COPIES`] shapes in one call, or a `ref` for more than one copy of a target:
/// `invalid_arguments`.
fn copies(args: &Arrange) -> Result<usize, ToolError> {
    let copies = args.count.and_then(|c| usize::try_from(c).ok()).unwrap_or(1).max(1);
    let targets = args.targets.len();
    if copies > 1 && copies * targets > MAX_COPIES {
        let most = (MAX_COPIES / targets).max(1);
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "{copies} copies of {targets} shape(s) are {}; one call makes at most {MAX_COPIES}: give count {most} \
                 or fewer, then call again",
                copies * targets
            ),
            WayOut::one(Value::from(most)),
        )
        .at("count"));
    }
    if copies > 1 && args.ref_.as_ref().is_some_and(|r| !r.is_empty()) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!(
                "a ref names one new shape, and count {copies} makes {}: leave ref out, created lists them",
                copies * targets
            ),
            WayOut::names(["count 1", "no ref"]).unwrap_or_else(|| WayOut::one(Value::from("count 1"))),
        )
        .at("ref"));
    }
    Ok(copies)
}

/// An option given for another action refused, as 0.1 checks them in turn: `edge is for
/// align, not delete`.
fn owners_check(args: &Arrange) -> Result<(), ToolError> {
    use ArrangeAction::{Align, Distribute, Duplicate, Flow, Grid};
    let given: [(&str, bool, &[ArrangeAction]); 10] = [
        ("edge", args.edge.is_some(), &[Align]),
        ("to", args.to.as_ref().is_some_and(|to| !to.trim().is_empty()), &[Align]),
        ("axis", args.axis.is_some(), &[Distribute]),
        ("within", args.within.is_some(), &[Distribute]),
        ("gap", args.gap.is_some(), &[Distribute, Grid, Flow]),
        ("gap_y", args.gap_y.is_some(), &[Grid, Flow]),
        ("columns", args.columns.is_some(), &[Grid, Flow]),
        ("rows", args.rows.is_some(), &[Grid]),
        ("box", args.box_.is_some(), &[Grid, Flow]),
        ("count", args.count.is_some(), &[Duplicate]),
    ];
    for (field, is_given, owners) in given {
        if is_given && !owners.contains(&args.action) {
            let names: Vec<&str> = owners.iter().map(|o| name(*o)).collect();
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{field} is for {}, not {}", names.join(" and "), name(args.action)),
                WayOut::names(names.iter().map(|n| format!("action {n}")))
                    .unwrap_or_else(|| WayOut::one(Value::from("action"))),
            )
            .at(field));
        }
    }
    Ok(())
}

/// An action as the arguments spell it.
fn name(action: ArrangeAction) -> &'static str {
    match action {
        ArrangeAction::Front => "front",
        ArrangeAction::Back => "back",
        ArrangeAction::Forward => "forward",
        ArrangeAction::Backward => "backward",
        ArrangeAction::Move => "move",
        ArrangeAction::Group => "group",
        ArrangeAction::Ungroup => "ungroup",
        ArrangeAction::Duplicate => "duplicate",
        ArrangeAction::Delete => "delete",
        ArrangeAction::Align => "align",
        ArrangeAction::Distribute => "distribute",
        ArrangeAction::Grid => "grid",
        ArrangeAction::Flow => "flow",
    }
}

/// A shape's address: `256.3`.
fn address(found: &Found) -> String {
    format!("{}.{}", found.sheet, found.local)
}

/// The ledger the new shape ids of `found`'s sheet are drawn from.
pub(crate) fn ledger(found: &Found) -> LedgerKey {
    match found.sheet {
        Sheet::Slide(id) => LedgerKey::Slide(id),
        _ => LedgerKey::Part(found.part.clone()),
    }
}

#[cfg(test)]
mod tests;
