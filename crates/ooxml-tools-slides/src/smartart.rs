//! Owns: `edit_smartart` as a deck serves it (pptx-agent 0.1's `tools/charts.py` over
//! ooxml-edit's `charts/actions.py`): the SmartArt a target names (a graphic frame's
//! `dgm:relIds`, its data model through the holding part's relationship `r:dm`), refused as
//! 0.1 refuses a shape that is not SmartArt; the node a call numbers (depth first, from 0),
//! refused in 0.1's words with the numbers there are; the edit (ooxml-drawingml's
//! [`diagram_edit`]) made as one deck step -- the data model written, the cached drawing
//! patched, or dropped with its relationship, part and content type
//! ([`ooxml_opc::release`]); and 0.1's reply: every node as `{n, text, level}`.
//!
//! New empty text is marked with the deck's default language, else the call's locale's (as a
//! new chart's text is).
//!
//! Must not: change a diagram but through ooxml-drawingml, or the deck but through the
//! editor the call is handed.

use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::read::outline::{related, REL};
use crate::shapes::shape_at;
use crate::text::Found;
use ooxml_drawingml::diagram::{diagram_nodes, DiagramNode};
use ooxml_drawingml::diagram_edit::{drawing_relationship, Diagram, DiagramEdit, DiagramError, Drawing};
use ooxml_drawingml::text_edit::NewText;
use ooxml_opc::release::release;
use ooxml_opc::Package;
use ooxml_slides::new_parts::default_language;
use ooxml_slides::{reshape, ShapeIndex};
use ooxml_tools::news::News;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_shared::{EditSmartArt, SmartArtAction};
use ooxml_xml::view::{child, local};
use ooxml_xml::{Element, Tree};
use serde_json::{json, Map, Value};
use std::sync::{Arc, Mutex, PoisonError};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:smartart";

/// `edit_smartart`: a node's text set, a node added (at the top level, or under a node) or
/// removed.
#[must_use]
pub fn edit_smartart(args: &EditSmartArt, call: &DeckCall<'_>) -> ToolResult {
    match edited(args, call) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn edited(args: &EditSmartArt, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let shape = shape_at(call.deck, &args.target, "target")?;
    let address = format!("{}.{}", shape.sheet, shape.local);
    // refused before any edit, as 0.1 finds the diagram first
    diagram_part(call.deck.package(), &shape, &args.target)?;
    let language = default_language(call.deck.package(), call.deck.presentation(), Some(call.language));
    let edit = SmartArtEditing {
        args,
        doc: call.doc,
        address: &address,
        language: &language,
        nodes: Mutex::new(Vec::new()),
    };
    call.editor()?.run(&edit)?;
    let nodes = edit.nodes.into_inner().unwrap_or_else(PoisonError::into_inner);
    let mut done = Done::new(format!("{} on SmartArt {address}", args.action.as_str()));
    done.changed.push(address);
    let data = json!({ "nodes": nodes });
    // (a node added or removed numbers those after it anew)
    let told: &[&str] = if args.action == SmartArtAction::SetText {
        &[]
    } else {
        &["nodes"]
    };
    done.news = Some(News::default().of(&data, told).into());
    done.data = Some(data.into());
    Ok(done)
}

/// One `edit_smartart` call's edit, made on the version it runs on; the nodes as it left them.
struct SmartArtEditing<'a> {
    /// The call's arguments: its target found again by each prepare, on the version it runs on.
    args: &'a EditSmartArt,
    /// The name the call gives the deck (a way out's call names it so).
    doc: &'a str,
    address: &'a str,
    language: &'a str,
    nodes: Mutex<Vec<Value>>,
}

impl DeckEdit for SmartArtEditing<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        // the frame found again on the version this prepare runs on (another writer may have
        // taken it, or its slide, out since the call read the deck)
        let shape = &shape_at(working.deck(), &self.args.target, "target")?;
        let opened = Opened::of(working, shape, &self.args.target)?;
        let nodes = diagram_nodes(opened.model.root()).map_err(|_| too_deep(self.address))?;
        let chosen = match self.args.action {
            SmartArtAction::AddNode => None,
            _ => Some(self.node(&nodes)?),
        };
        let diagram = opened.diagram(self.language);
        let text = self.args.text.as_deref().unwrap_or_default();
        let made = match (self.args.action, chosen) {
            (SmartArtAction::SetText, Some(node)) => diagram.set_text(node, text),
            (SmartArtAction::AddNode, _) => diagram.add_node(None, text).map(Some),
            (SmartArtAction::AddChild, Some(node)) => diagram.add_node(Some(node), text).map(Some),
            (SmartArtAction::RemoveNode, Some(node)) => diagram.remove_node(node).map(Some),
            _ => Ok(None),
        }
        .map_err(|error| self.refusal(&error, chosen))?;
        let after = match made {
            None => nodes,
            Some(made) => {
                let after = diagram_nodes(&made.model).map_err(|_| too_deep(self.address))?;
                opened.written(working, shape, made)?;
                after
            }
        };
        let listed = after
            .iter()
            .enumerate()
            .map(|(n, node)| json!({"n": n, "text": node.text, "level": node.level}))
            .collect();
        *self.nodes.lock().unwrap_or_else(PoisonError::into_inner) = listed;
        Ok(Value::Null)
    }
}

impl SmartArtEditing<'_> {
    /// The node `node` numbers (0.1's `resolve_node`): `invalid_arguments` where none is
    /// given, `not_found` past the end, each with the numbers there are.
    fn node<'n>(&self, nodes: &'n [DiagramNode]) -> Result<&'n DiagramNode, ToolError> {
        let numbers: Vec<Value> = (0..nodes.len()).map(Value::from).collect();
        let way_out = || WayOut::options(numbers.clone()).unwrap_or_else(|| WayOut::call(self.again("add_node", None)));
        let Some(node) = self.args.node else {
            let message = format!("{} needs node", self.args.action.as_str());
            return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out()).at("node"));
        };
        usize::try_from(node).ok().and_then(|n| nodes.get(n)).ok_or_else(|| {
            let message = format!("no node {node}; there are {}", nodes.len());
            ToolError::refusal(Refusal::NotFound, message, way_out()).at("node")
        })
    }

    /// The engine's refusal in 0.1's words: the last node kept (`invalid_arguments`, with
    /// the call that empties the node instead).
    fn refusal(&self, error: &DiagramError, node: Option<&DiagramNode>) -> ToolError {
        match error {
            DiagramError::LastNode => {
                let message = format!("{}: a diagram keeps at least one node", self.address);
                let node = self.args.node.filter(|_| node.is_some());
                ToolError::refusal(
                    Refusal::InvalidArguments,
                    message,
                    WayOut::call(self.again("set_text", node)),
                )
            }
            DiagramError::TooDeep => too_deep(self.address),
            DiagramError::NoDocument | DiagramError::NoNode(_) => {
                let message = format!("{}: {error}", self.address);
                ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from("describe")))
            }
        }
    }

    /// This call made again as `action` on `node`, its text to fill.
    fn again(&self, action: &str, node: Option<i64>) -> TryCall {
        let mut arguments = Map::new();
        arguments.insert("doc".into(), Value::from(self.doc));
        arguments.insert("target".into(), Value::from(self.args.target.as_str()));
        arguments.insert("action".into(), Value::from(action));
        if let Some(node) = node {
            arguments.insert("node".into(), Value::from(node));
        }
        arguments.insert("text".into(), Value::from(""));
        TryCall {
            tool: "edit_smartart".to_owned(),
            arguments,
            fill: vec!["text".to_owned()],
        }
    }
}

/// The SmartArt of a frame as an edit reads it: its data model and its cached drawing.
struct Opened {
    /// The data model's part and tree.
    data: String,
    model: Tree,
    /// The cached drawing's part and tree, where the diagram has one.
    drawing: Option<(String, Tree)>,
}

impl Opened {
    /// The SmartArt in the frame `shape` (`target` as the call names it), read: the edit
    /// depends on the frame's relationships, its data model and its drawing.
    ///
    /// # Errors
    /// As [`diagram_part`].
    fn of(working: &mut Working, shape: &Found, target: &str) -> Result<Opened, ToolError> {
        let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
        // the frame, read: the edit depends on its relationships
        working.tree(&shape.part)?;
        let package = working.package_now()?;
        let data = diagram_part(&package, shape, target)?;
        let model = working.tree(&data)?;
        let drawing = match drawing_relationship(model.root()) {
            Some(id) => {
                let target = package
                    .relationships(&shape.part)
                    .map_err(|e| internal(&e))?
                    .get(id)
                    .and_then(|r| r.target_part.clone())
                    .filter(|p| package.has_part(p));
                match target {
                    Some(part) => Some((part.clone(), working.tree(&part)?)),
                    None => None,
                }
            }
            None => None,
        };
        Ok(Opened { data, model, drawing })
    }

    /// The diagram to edit, new text marked `language`.
    fn diagram<'d>(&'d self, language: &'d str) -> Diagram<'d> {
        Diagram {
            model: self.model.root(),
            drawing: self.drawing.as_ref().map(|(_, tree)| &**tree.root()),
            language,
        }
    }

    /// `made` written: the data model, the cached drawing patched, or dropped with its
    /// relationship, part and content type.
    ///
    /// # Errors
    /// As [`Working::adopt_released`].
    fn written(&self, working: &mut Working, shape: &Found, made: DiagramEdit) -> Result<(), ToolError> {
        working.put(&self.data, self.model.with_root(Arc::new(made.model)));
        match made.drawing {
            Drawing::Kept => {}
            Drawing::Patched(root) => {
                if let Some((part, tree)) = &self.drawing {
                    working.put(part, tree.with_root(Arc::new(root)));
                }
            }
            Drawing::Dropped(id) => {
                let released = release(&working.package_now()?, &shape.part, &[id])
                    .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
                working.adopt_released(&released)?;
            }
        }
        Ok(())
    }
}

/// The text of node `node` (numbered depth first, from 0) of the SmartArt in the frame
/// `shape` rewritten as `new` says (`replace_text` in a SmartArt node, round 61): the data model
/// written, the cached drawing patched or dropped.
///
/// # Errors
/// A diagram gone or too deep, a node it does not have.
pub(crate) fn set_node_text(
    working: &mut Working,
    shape: &Found,
    node: usize,
    new: &NewText<'_>,
    language: &str,
) -> Result<(), ToolError> {
    let address = format!("{}.{}", shape.sheet, shape.local);
    let opened = Opened::of(working, shape, &address)?;
    let nodes = diagram_nodes(opened.model.root()).map_err(|_| too_deep(&address))?;
    let Some(chosen) = nodes.get(node) else {
        return Err(ToolError::internal(format!("{address} has no node {node}"), WHERE));
    };
    let made = opened.diagram(language).rewrite(chosen, new).map_err(|error| {
        ToolError::refusal(
            Refusal::Refused,
            format!("{address}: {error}"),
            WayOut::one(Value::from("describe")),
        )
    })?;
    if let Some(made) = made {
        opened.written(working, shape, made)?;
    }
    Ok(())
}

/// A diagram nested too deep to read (as reading it refuses it).
fn too_deep(address: &str) -> ToolError {
    let message = format!("{address}: the diagram's nodes nest too deep to edit");
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from("describe")))
}

/// The data model part of the SmartArt in the frame `shape` (`target` as the call names
/// it): through the relationship `r:dm` of its `dgm:relIds`.
///
/// # Errors
/// The shape gone (`not_found`); a shape that is not SmartArt, `invalid_arguments` at
/// `target` with the SmartArt on its sheet (0.1's words); a diagram without its data model.
fn diagram_part(package: &Package, shape: &Found, target: &str) -> Result<String, ToolError> {
    let internal = |e: &dyn std::fmt::Display| ToolError::internal(e.to_string(), WHERE);
    let tree = package
        .tree(&shape.part)
        .map_err(|e| internal(&e))?
        .ok_or_else(|| ToolError::internal(format!("the deck has no part {}", shape.part), WHERE))?;
    let index = ShapeIndex::of_part(tree.root());
    let element = index
        .find(&shape.local)
        .and_then(|entry| reshape::shape_at(tree.root(), &entry.path));
    let Some(element) = element else {
        let message = format!("no shape {target}");
        return Err(ToolError::refusal(Refusal::NotFound, message, WayOut::one(Value::from("describe"))).at("target"));
    };
    let Some(ids) = relationship_ids(element) else {
        let message = format!("{target} is not SmartArt");
        let others = index
            .shapes()
            .iter()
            .filter(|e| reshape::shape_at(tree.root(), &e.path).is_some_and(|e| relationship_ids(e).is_some()))
            .map(|e| format!("{}.{}", shape.sheet, e.local));
        let way_out = WayOut::names(others).unwrap_or_else(|| WayOut::one(Value::from("describe")));
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at("target"));
    };
    related(package, &shape.part, ids.attribute(Some(REL), "dm")).ok_or_else(|| {
        let message = format!("{}.{}: the diagram's data model is missing", shape.sheet, shape.local);
        ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from("describe")))
    })
}

/// A graphic frame's `dgm:relIds` (0.1's `has_diagram`).
fn relationship_ids(frame: &Element) -> Option<&Element> {
    if local(frame) != "graphicFrame" {
        return None;
    }
    child(frame, "graphic")
        .and_then(|g| child(g, "graphicData"))
        .and_then(|d| child(d, "relIds"))
}

#[cfg(test)]
mod tests;
