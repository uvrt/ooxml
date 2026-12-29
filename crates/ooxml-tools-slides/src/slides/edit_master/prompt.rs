//! Owns: `ppt_edit_master set_prompt` (0.1's `Shape.set_prompt`, measured there in PowerPoint
//! 16): a layout placeholder's first paragraphs given the prompt's lines -- each paragraph's
//! formatting kept, a line past the last made like the one before -- and the placeholder marked
//! `hasCustomPrompt="1"`.
//!
//! Must not: write a slide's or a master's shape.

use super::{internal, placeholder_of, refused, Again};
use crate::args::EditMaster;
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::read::compact::kind_word;
use crate::text::{prompted, resolve_at, Found, HEADER_FOOTER};
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_drawingml::text_edit::replace_body_text;
use ooxml_slides::new_parts::a;
use ooxml_slides::{Deck, Sheet};
use ooxml_tools::news::News;
use ooxml_tools::{Done, ToolError};
use ooxml_xml::view::{attr, elements, local};
use ooxml_xml::{Children, Element, Node};
use serde_json::{json, Value};
use std::sync::Arc;

/// What the reply says of a prompt.
const NOTE: &str = "a prompt shows in an empty placeholder while editing, never in a show or an export";

/// `set_prompt`: the prompt `text` on the layout placeholder `target`.
pub(super) fn set_prompt(args: &EditMaster, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let Some(text) = args.text.as_deref() else {
        let message = "set_prompt needs text".to_owned();
        return Err(refused(call, message, Some("text"), "text", Value::from("Your prompt")));
    };
    let again = Again {
        tool: call.tool,
        arguments: call.arguments,
    };
    let target = args.target.as_deref().unwrap_or_default();
    let found = prompt_place(call.deck, target, again)?;
    let label = format!("{}.{}", found.sheet, found.local);
    let edit = PromptEdit { target, text, again };
    let edited = call.editor()?.run(&edit)?;
    let mut done = Done::new(format!("Set the prompt of {label}"));
    done.changed.push(label);
    done.news = Some(News::default().into());
    done.data = Some(json!({"prompt": edited.out, "note": NOTE}).into());
    Ok(done)
}

/// The layout placeholder `target` whose prompt is set, on `deck`: as the call reads it, and
/// again by each prepare on the version it runs on, where another writer may have deleted its
/// layout, or another editor's version may hold another shape under the id.
///
/// # Errors
/// As [`resolve_at`]; `invalid_arguments` for a shape that has no prompt.
fn prompt_place(deck: &Deck, target: &str, again: Again<'_>) -> Result<Found, ToolError> {
    let found = resolve_at(deck, target, "target")?;
    let label = format!("{}.{}", found.sheet, found.local);
    let shape = found
        .element(deck)
        .ok_or_else(|| internal(&"the shape found is gone"))?;
    let refused = |message: String| again.refused(message, None, "target", Value::from("L2.3"));
    let ph = placeholder_of(&shape);
    if ph.is_none() || !matches!(found.sheet, Sheet::Layout(_)) {
        let what = match (ph, &found.sheet) {
            (None, _) => "not a placeholder",
            (_, Sheet::Master(_)) => "on a master",
            _ => "on a slide",
        };
        return Err(refused(format!(
            "{label}: a prompt belongs to a layout's placeholder; this is {what}"
        )));
    }
    if let Some(kind) = ph.and_then(|p| attr(p, "type")).filter(|t| HEADER_FOOTER.contains(t)) {
        return Err(refused(format!(
            "{label}: a {kind} placeholder has no prompt; Document.set_footer fills it"
        )));
    }
    if local(&shape) != "sp" {
        return Err(refused(format!(
            "{label}: a {} holds no text",
            kind_word(local(&shape))
        )));
    }
    Ok(found)
}

/// The edit: the prompt written; it returns the placeholder's text.
struct PromptEdit<'a> {
    /// The placeholder, as the call names it: found again by each prepare, on the version
    /// it runs on.
    target: &'a str,
    text: &'a str,
    /// The call, for a refusal's way out.
    again: Again<'a>,
}

impl DeckEdit for PromptEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let found = prompt_place(working.deck(), self.target, self.again)?;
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
    // (a level past the lines given keeps its prompt)
    let old = elements(&body).filter(|e| local(e) == "p").map(paragraph_text);
    let old = old.skip(text.split('\n').count());
    let prompt: Vec<String> = text.split('\n').map(str::to_owned).chain(old).collect();
    let prompt = prompt.join("\n");
    let body = replace_body_text(&body, &prompt);
    let body = Node::Element(Arc::new(body));
    match at.and_then(|i| nodes.get_mut(i)) {
        Some(slot) => *slot = body,
        None => nodes.push(body),
    }
    if let Some(marked) = prompted(&nodes) {
        nodes = marked;
    }
    (shape.with_children(Children::from_vec(nodes)), prompt)
}

/// A text body with no paragraph (0.1's `_text_body(True)` of a shape without one).
fn empty_body() -> Element {
    ooxml_slides::new_parts::p("txBody")
        .with(a("bodyPr"))
        .with(a("lstStyle"))
        .close()
}
