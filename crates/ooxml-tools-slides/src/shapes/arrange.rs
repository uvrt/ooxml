//! Owns: `ppt_arrange` (pptx-agent 0.1's): its targets resolved and its options checked
//! against the action they are for, then the action -- the z-order ([`order`]: front, back,
//! forward, backward), grouping ([`grouping`]: group, ungroup) and deleting ([`delete`]) --
//! and its reply: the shapes it created, removed and changed, and a new group's ref.
//!
//! Duplicating, aligning, distributing and laying out in a grid or a flow wait for their
//! port (T3c-2): refused as not supported.
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

mod delete;
mod grouping;
mod order;

use super::shape_at;
use crate::args::{Arrange, ArrangeAction};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::text::{waiting_form, Found};
use ooxml_slides::{LedgerKey, Sheet};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, WayOut};
use serde_json::{json, Value};

/// `ppt_arrange`.
pub fn arrange(args: &Arrange, call: &DeckCall<'_>) -> ToolResult<Value> {
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let edited = match editor.run(&ArrangeEdit { args }) {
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
    let mut done = Done::new(format!("{}: {} shape(s)", name(args.action), args.targets.len()));
    done.created = strings("created");
    done.removed = strings("removed");
    done.changed = strings("changed");
    if let (Some(name), Some(group)) = (args.ref_.as_ref().filter(|r| !r.is_empty()), done.created.first()) {
        done.refs = vec![(name.clone(), group.clone())];
    }
    ToolResult::done(done)
}

/// The edit: the targets found, the options checked, the action taken.
struct ArrangeEdit<'a> {
    args: &'a Arrange,
}

impl DeckEdit for ArrangeEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let args = self.args;
        let shapes = args
            .targets
            .iter()
            .enumerate()
            .map(|(i, target)| shape_at(working.deck(), target, &format!("targets[{i}]")))
            .collect::<Result<Vec<Found>, ToolError>>()?;
        owners_check(args)?;
        let (mut created, mut removed, mut changed) = (Vec::new(), Vec::new(), Vec::new());
        match args.action {
            ArrangeAction::Front | ArrangeAction::Back | ArrangeAction::Forward | ArrangeAction::Backward => {
                order::reorder(working, &shapes, args.action)?;
                changed = shapes.iter().map(address).collect();
            }
            ArrangeAction::Group => created.push(grouping::group(working, &shapes)?),
            ArrangeAction::Ungroup => {
                for shape in &shapes {
                    removed.push(address(shape));
                    changed.extend(grouping::ungroup(working, shape)?);
                }
            }
            ArrangeAction::Delete => {
                for (i, shape) in shapes.iter().enumerate() {
                    delete::delete(working, shape, i)?;
                    removed.push(address(shape));
                }
            }
            action @ (ArrangeAction::Duplicate
            | ArrangeAction::Align
            | ArrangeAction::Distribute
            | ArrangeAction::Grid
            | ArrangeAction::Flow) => return Err(waiting_form("ppt_arrange", name(action))),
        }
        Ok(json!({ "created": created, "removed": removed, "changed": changed }))
    }
}

/// An option given for another action refused, as 0.1 checks them in turn: `edge is for
/// align, not delete`.
fn owners_check(args: &Arrange) -> Result<(), ToolError> {
    use ArrangeAction::{Align, Distribute, Flow, Grid};
    let given: [(&str, bool, &[ArrangeAction]); 9] = [
        ("edge", args.edge.is_some(), &[Align]),
        ("to", args.to.is_some(), &[Align]),
        ("axis", args.axis.is_some(), &[Distribute]),
        ("within", args.within.is_some(), &[Distribute]),
        ("gap", args.gap.is_some(), &[Distribute, Grid, Flow]),
        ("gap_y", args.gap_y.is_some(), &[Grid, Flow]),
        ("columns", args.columns.is_some(), &[Grid, Flow]),
        ("rows", args.rows.is_some(), &[Grid]),
        ("box", args.box_.is_some(), &[Grid, Flow]),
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
fn ledger(found: &Found) -> LedgerKey {
    match found.sheet {
        Sheet::Slide(id) => LedgerKey::Slide(id),
        _ => LedgerKey::Part(found.part.clone()),
    }
}

#[cfg(test)]
mod tests;
