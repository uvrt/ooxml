//! Owns: `ppt_edit_master set_prompt` (0.1's `Shape.set_prompt`, measured there in PowerPoint
//! 16): a layout placeholder's first paragraphs given the prompt's lines -- each paragraph's
//! formatting kept, a line past the last made like the one before -- and the placeholder marked
//! `hasCustomPrompt="1"`.
//!
//! Must not: write a slide's or a master's shape.

use super::{internal, placeholder_of, refused};
use crate::args::EditMaster;
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::read::compact::kind_word;
use crate::text::{prompted, resolve_at, HEADER_FOOTER};
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_drawingml::text_edit::{paragraph_like, rebuild_paragraph};
use ooxml_slides::new_parts::a;
use ooxml_slides::Sheet;
use ooxml_tools::{Done, ToolError};
use ooxml_xml::view::{attr, elements, local};
use ooxml_xml::{Children, Element, Node};
use serde_json::{json, Value};
use std::sync::Arc;

/// What the reply says of a prompt.
const NOTE: &str = "a prompt shows in an empty placeholder while editing, never in a show or an export";

/// `set_prompt`: the prompt `text` on the layout placeholder `target`.
pub(super) fn set_prompt(args: &EditMaster, call: &DeckCall<'_>) -> Result<Done<Value>, ToolError> {
    let Some(text) = args.text.as_deref() else {
        let message = "set_prompt needs text".to_owned();
        return Err(refused(call, message, Some("text"), "text", Value::from("Your prompt")));
    };
    let deck = call.deck;
    let found = resolve_at(deck, args.target.as_deref().unwrap_or_default(), "target")?;
    let label = format!("{}.{}", found.sheet, found.local);
    let shape = found
        .element(deck)
        .ok_or_else(|| internal(&"the shape found is gone"))?;
    let ph = placeholder_of(&shape);
    if ph.is_none() || !matches!(found.sheet, Sheet::Layout(_)) {
        let what = match (ph, &found.sheet) {
            (None, _) => "not a placeholder",
            (_, Sheet::Master(_)) => "on a master",
            _ => "on a slide",
        };
        let message = format!("{label}: a prompt belongs to a layout's placeholder; this is {what}");
        return Err(refused(call, message, None, "target", Value::from("L2.3")));
    }
    if let Some(kind) = ph.and_then(|p| attr(p, "type")).filter(|t| HEADER_FOOTER.contains(t)) {
        let message = format!("{label}: a {kind} placeholder has no prompt; Document.set_footer fills it");
        return Err(refused(call, message, None, "target", Value::from("L2.3")));
    }
    if local(&shape) != "sp" {
        let message = format!("{label}: a {} holds no text", kind_word(local(&shape)));
        return Err(refused(call, message, None, "target", Value::from("L2.3")));
    }
    let edit = PromptEdit {
        target: args.target.as_deref().unwrap_or_default(),
        text,
    };
    let edited = call.editor()?.run(&edit)?;
    let mut done = Done::new(format!("Set the prompt of {label}"));
    done.changed.push(label);
    done.data = Some(json!({"prompt": edited.out, "note": NOTE}));
    Ok(done)
}

/// The edit: the prompt written; it returns the placeholder's text.
struct PromptEdit<'a> {
    /// The placeholder, as the call names it: found again by each prepare, on the version
    /// it runs on.
    target: &'a str,
    text: &'a str,
}

impl DeckEdit for PromptEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        // (another writer may have deleted its layout since the call read the deck)
        let found = resolve_at(working.deck(), self.target, "target")?;
        let text = working.change_shape(&found.part, &found.local, |shape| {
            let (written, text) = with_prompt(shape, self.text);
            Some((written, text))
        })?;
        Ok(Value::from(text.unwrap_or_default()))
    }
}

/// `shape` with its prompt `text` (0.1's `set_prompt`: paragraph `i` given line `i`, a line
/// past the last paragraph added like the one before it) and marked a prompt; its text then.
fn with_prompt(shape: &Element, text: &str) -> (Element, String) {
    let mut nodes: Vec<Node> = shape.children().to_vec();
    let at = nodes
        .iter()
        .position(|n| n.as_element().is_some_and(|e| local(e) == "txBody"));
    let body = at
        .and_then(|i| nodes.get(i))
        .and_then(Node::as_element)
        .map_or_else(empty_body, |b| (**b).clone());
    let mut children: Vec<Node> = body.children().to_vec();
    for (index, line) in text.split('\n').enumerate() {
        let places: Vec<usize> = (0..children.len())
            .filter(|&i| {
                children
                    .get(i)
                    .and_then(Node::as_element)
                    .is_some_and(|e| local(e) == "p")
            })
            .collect();
        let read = |i: usize| children.get(i).and_then(Node::as_element).map(Arc::clone);
        match places.get(index).copied() {
            Some(place) => {
                if let Some(new) = read(place).map(|p| rebuild_paragraph(&p, line)) {
                    if let Some(node) = children.get_mut(place) {
                        *node = Node::Element(Arc::new(new));
                    }
                }
            }
            None => {
                let last = places.last().copied();
                let template = last.and_then(read).unwrap_or_else(|| Arc::new(a("p").close()));
                let new = Node::Element(Arc::new(paragraph_like(&template, line)));
                children.insert(last.map_or(children.len(), |l| l + 1), new);
            }
        }
    }
    let body = body.with_children(Children::from_vec(children));
    let prompt: Vec<String> = elements(&body)
        .filter(|e| local(e) == "p")
        .map(paragraph_text)
        .collect();
    let body = Node::Element(Arc::new(body));
    match at.and_then(|i| nodes.get_mut(i)) {
        Some(slot) => *slot = body,
        None => nodes.push(body),
    }
    if let Some(marked) = prompted(&nodes) {
        nodes = marked;
    }
    (shape.with_children(Children::from_vec(nodes)), prompt.join("\n"))
}

/// A text body with no paragraph (0.1's `_text_body(True)` of a shape without one).
fn empty_body() -> Element {
    ooxml_slides::new_parts::p("txBody")
        .with(a("bodyPr"))
        .with(a("lstStyle"))
        .close()
}
