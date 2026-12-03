//! Owns: `ppt_set_text` (pptx-agent 0.1's), for plain text into a shape on a slide, a layout
//! or a master: the text replaced keeping each surviving character's formatting
//! (`ooxml_drawingml::text_edit::replace_body_text`, ooxml-edit's `dmltext`), the shape's id stamped
//! on its first mutation, a layout placeholder's text marked as its prompt, each target's fit
//! for a short call ([`MAX_ITEM_FITS`]); the forms not ported yet refused as waiting (a text
//! spec, a frame, notes, table cells, paragraphs and runs, values written by reference, and a
//! slide whose checks would list a table's or a chart's facts).
//! Its writing of a shape's text ([`write_text`]) is also `replace_text`'s ([`replace_text`]).
//!
//! Must not: check the deck after the edit (the format's checks, [`crate::checks`]) or commit
//! (its editor does).

use crate::args::{SetText, SetTextItem};
use crate::call::{DeckCall, SERVED};
use crate::checks::{fit_json, shape_fit, slide_id_of};
use crate::edit::{DeckEdit, Working};
use crate::read::sheet::Sheet as Shapes;
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_drawingml::text_edit::replace_body_text;
use ooxml_slides::reshape::with_shape;
use ooxml_slides::{Deck, PartKind, ShapeId, Sheet};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, WayOut};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Attribute, Element, Node, QName};
use serde_json::{Map, Value};
use std::sync::Arc;

pub mod format_text;
pub mod replace_text;

/// Up to this many items, a call returns each target's own fit; beyond it (and in a batch)
/// the checks' overflows say what does not fit.
pub const MAX_ITEM_FITS: usize = 3;
/// PresentationML's namespace.
const PML: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
/// The placeholders whose text is content, never a prompt.
const HEADER_FOOTER: [&str; 4] = ["dt", "ftr", "sldNum", "hdr"];

/// One item as it is written: its target and its text.
struct Item {
    field: String,
    target: String,
    text: String,
}

/// `ppt_set_text`.
pub fn set_text(args: &SetText, call: &DeckCall<'_>) -> ToolResult<Value> {
    if args.items.is_empty() {
        return ToolResult::nothing_given("written", "items");
    }
    let mut warnings = Vec::new();
    let mut items = Vec::new();
    for (index, given) in args.items.iter().enumerate() {
        let field = format!("items[{index}]");
        match item(call, given, &field, &mut warnings) {
            Ok(item) => items.push(item),
            Err(error) => return ToolResult::failed(error),
        }
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let edit = SetTextEdit {
        items: &items,
        fits: items.len() <= MAX_ITEM_FITS && !call.batch,
        clock: call.clock(),
    };
    let edited = match editor.run(&edit) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let mut done = Done::new(format!("Set the text of {} target(s)", items.len()));
    done.changed = args.items.iter().map(|i| i.target.clone()).collect();
    done.data = Some(edited.out);
    done.warnings = warnings;
    ToolResult::done(done)
}

/// The refusal of a form of `ppt_set_text` not ported yet.
fn waiting(form: &str) -> ToolError {
    waiting_form("ppt_set_text", form)
}

/// The refusal of a form of `tool` not ported yet: the tools a deck is served by as the way
/// out.
pub(crate) fn waiting_form(tool: &str, form: &str) -> ToolError {
    let way_out = WayOut::names(SERVED).unwrap_or_else(|| WayOut::one(Value::from(SERVED[0])));
    ToolError::not_supported(&format!("{tool} {form} on a deck"), way_out)
}

/// An item checked, as 0.1 checks it before resolving its target (`one_text`).
fn item(call: &DeckCall<'_>, given: &SetTextItem, field: &str, warnings: &mut Vec<String>) -> Result<Item, ToolError> {
    let mut text = given.text.clone();
    let mut paragraphs = given.paragraphs.clone();
    // an empty one beside the other says nothing (0.1's `given_text`)
    if text.is_some() && paragraphs.is_some() {
        if paragraphs.as_ref().is_some_and(Vec::is_empty) {
            paragraphs = None;
        } else if text.as_deref() == Some("") {
            text = None;
        }
    }
    if let (Some(said), Some(spec)) = (&text, &paragraphs) {
        let written = spec
            .iter()
            .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        if *said != written {
            let message = format!(
                "text and paragraphs say different things ({}): give paragraphs alone to state the formatting, or text alone",
                parting(said, &written)
            );
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                message,
                WayOut::names(["text", "paragraphs"]).unwrap_or_else(|| WayOut::one(Value::from("text"))),
            )
            .at(format!("{field}.paragraphs")));
        }
        warnings.push(format!(
            "{field}: text and paragraphs say the same; paragraphs used -- give one of them"
        ));
        text = None;
    }
    if text.is_none() && paragraphs.is_none() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "give text or paragraphs",
            WayOut::names(["text", "paragraphs"]).unwrap_or_else(|| WayOut::one(Value::from("text"))),
        )
        .at(format!("{field}.text")));
    }
    let target = given.target.clone();
    let (head, steps) = target
        .split_once('/')
        .map_or((target.as_str(), None), |(h, s)| (h, Some(s)));
    if paragraphs.is_some() {
        return Err(waiting("paragraphs (a text spec)"));
    }
    if given.frame.is_some() {
        return Err(waiting("frame"));
    }
    match steps {
        Some(s) if s.split('/').next() == Some("notes") && !head.contains('.') => return Err(waiting("notes")),
        Some(s) if s.starts_with("cell") => return Err(waiting("table cells")),
        Some(_) => return Err(waiting("paragraphs, runs and SmartArt nodes")),
        None => {}
    }
    if call.written.iter().any(|w| w.field.starts_with(&format!("{field}."))) {
        return Err(waiting("with values written by reference"));
    }
    let text = text.unwrap_or_default();
    let found = resolve(call.deck, &target, field)?;
    if local(found.element(call.deck).as_ref().map_or(&*EMPTY, |e| &**e)) != "sp" {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{target} holds no text"),
            WayOut::one(Value::from("ppt_read_slides")),
        )
        .at(format!("{field}.target")));
    }
    found.check_waiting(call.deck, "ppt_set_text")?;
    Ok(Item {
        field: field.to_owned(),
        target,
        text,
    })
}

/// An element standing in for a shape that is not there.
static EMPTY: std::sync::LazyLock<Arc<Element>> = std::sync::LazyLock::new(|| {
    Arc::new(Element::new(
        Arc::new(QName::new(None, "none", None)),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    ))
});

/// A shape found: its sheet's part and key, and its local id.
pub(crate) struct Found {
    pub part: String,
    pub sheet: Sheet,
    pub local: String,
}

impl Found {
    /// Its element, as the deck has it.
    pub(crate) fn element(&self, deck: &Deck) -> Option<Arc<Element>> {
        let tree = deck.package().tree(&self.part).ok()??;
        let index = ooxml_slides::ShapeIndex::of_part(tree.root());
        let path = index.find(&self.local)?.path.clone();
        ooxml_slides::reshape::shape_at(tree.root(), &path).map(|e| Arc::new(e.clone()))
    }

    /// Refused as waiting where the slides its checks measure hold what they do not check yet
    /// (a table's `row_slack`, a chart's `chart_title_font`), or where the shape keeps values
    /// written by reference.
    pub(crate) fn check_waiting(&self, deck: &Deck, tool: &str) -> Result<(), ToolError> {
        if let Some(shape) = self.element(deck) {
            let tagged = child(&shape, "nvSpPr")
                .and_then(|n| child(n, "nvPr"))
                .and_then(|n| child(n, "custDataLst"))
                .is_some_and(|l| child(l, "tags").is_some());
            if tagged {
                return Err(waiting_form(tool, "on a shape that keeps values written by reference"));
            }
        }
        let parts: Vec<&str> = match self.sheet {
            Sheet::Slide(_) => vec![self.part.as_str()],
            Sheet::Layout(_) | Sheet::Master(_) => deck
                .slides()
                .iter()
                .filter(|s| s.layout.as_deref() == Some(&*self.part) || s.master.as_deref() == Some(&*self.part))
                .map(|s| s.part.as_str())
                .collect(),
        };
        for part in parts {
            let Ok(shapes) = Shapes::of(deck, part) else {
                continue;
            };
            let framed = shapes.shapes().iter().any(|s| {
                s.kind() == "graphicFrame"
                    && child(s.element, "graphic")
                        .and_then(|g| child(g, "graphicData"))
                        .and_then(|d| attr(d, "uri"))
                        .is_some_and(|uri| uri.ends_with("/table") || uri.ends_with("/chart"))
            });
            if framed {
                return Err(waiting_form(
                    tool,
                    "on a slide with a table or chart (their checks wait)",
                ));
            }
        }
        Ok(())
    }
}

/// The shape `address` names, as 0.1's `resolve` finds it: `not_found` lists what is there.
pub(crate) fn resolve(deck: &Deck, address: &str, field: &str) -> Result<Found, ToolError> {
    let target = format!("{field}.target");
    let not_found = |message: String, options: Vec<String>| {
        let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
        ToolError::refusal(Refusal::NotFound, format!("{}: {message}", repr_str(address)), way_out).at(target.clone())
    };
    let parsed = ShapeId::parse(address).map_err(|message| not_found(message, slide_options(deck)))?;
    let (part, label) = match &parsed.sheet {
        Sheet::Slide(id) => match deck.slide(*id) {
            Some(entry) => (entry.part.clone(), id.to_string()),
            None => {
                let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
                let mut message = format!("no slide with id {id} (the slide ids are {})", py_list(&ids));
                if let Some(at) = ids.get(*id as usize) {
                    message.push_str(&format!(
                        "; {id} looks like a position: deck.slides[{id}] is slide s:{at}"
                    ));
                }
                return Err(not_found(message, slide_options(deck)));
            }
        },
        sheet => match deck.template(sheet).ok().flatten() {
            Some(template) => (template.part, sheet.to_string()),
            None => {
                let kind = if matches!(sheet, Sheet::Layout(_)) {
                    "layout"
                } else {
                    "master"
                };
                let keys: Vec<String> = templates(deck).into_iter().map(|(k, _)| repr_str(&k)).collect();
                let message = format!("no {kind} {sheet}; the deck has [{}]", keys.join(", "));
                let options = templates(deck).into_iter().map(|(k, n)| format!("{k} ({n})")).collect();
                return Err(not_found(message, options));
            }
        },
    };
    let index = deck
        .shape_index(&part)
        .map_err(|e| ToolError::internal(e.to_string(), "tools-slides:text"))?;
    if index.find(&parsed.local).is_none() {
        let message = format!("no shape {}.{} on slide {label}", parsed.sheet, parsed.local);
        return Err(not_found(message, shape_options(deck, &part, &label)));
    }
    Ok(Found {
        part,
        sheet: parsed.sheet,
        local: parsed.local,
    })
}

/// Python's repr of a list of numbers.
fn py_list(ids: &[u32]) -> String {
    format!("[{}]", ids.iter().map(u32::to_string).collect::<Vec<_>>().join(", "))
}

/// The slides, as a refusal lists them.
fn slide_options(deck: &Deck) -> Vec<String> {
    deck.slides().iter().take(50).map(|s| format!("s:{}", s.id)).collect()
}

/// The masters, then the layouts: key and name.
fn templates(deck: &Deck) -> Vec<(String, String)> {
    let masters = deck.masters().unwrap_or_default();
    let layouts = deck.layouts().unwrap_or_default();
    masters
        .into_iter()
        .chain(layouts)
        .take(50)
        .map(|t| (t.key.to_string(), t.name))
        .collect()
}

/// The shapes of `part`, as a refusal lists them: `256.2 (shape: Title 1)`.
pub(crate) fn shape_options(deck: &Deck, part: &str, label: &str) -> Vec<String> {
    let Ok(sheet) = Shapes::of(deck, part) else {
        return Vec::new();
    };
    sheet
        .shapes()
        .iter()
        .filter_map(|s| {
            let kind = match s.kind() {
                "sp" => "shape",
                "pic" => "picture",
                "cxnSp" => "connector",
                "grpSp" => "group",
                _ => "graphic_frame",
            };
            let name = name_of(s.element).filter(|n| !n.is_empty());
            let local = s.local.as_deref()?;
            Some(match name {
                Some(name) => format!("{label}.{local} ({kind}: {name})"),
                None => format!("{label}.{local} ({kind})"),
            })
        })
        .take(50)
        .collect()
}

/// A shape's name: its `cNvPr@name`.
fn name_of(shape: &Element) -> Option<&str> {
    let non_visual = shape
        .child_elements()
        .find(|e| local(e).starts_with("nv") && local(e).ends_with("Pr"))?;
    attr(child(non_visual, "cNvPr")?, "name")
}

/// Where `text` and the paragraphs' text `said` first differ, briefly (0.1's `_parting`).
fn parting(text: &str, said: &str) -> String {
    let given: Vec<&str> = text.split('\n').collect();
    let written: Vec<&str> = said.split('\n').collect();
    if given.len() != written.len() {
        return format!(
            "text has {} paragraph(s) split at \\n, paragraphs {}",
            given.len(),
            written.len()
        );
    }
    for (index, (one, other)) in given.iter().zip(&written).enumerate() {
        if one != other {
            let (a, b): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
            let at = a
                .iter()
                .zip(&b)
                .position(|(x, y)| x != y)
                .unwrap_or_else(|| a.len().min(b.len()));
            return format!(
                "paragraph {}: text has {}, paragraphs[{index}] {}",
                index + 1,
                repr_str(&near(&a, at)),
                repr_str(&near(&b, at))
            );
        }
    }
    "they differ".to_owned()
}

/// `line`, or the part of it around `at` when it is long (0.1's `_near`).
fn near(line: &[char], at: usize) -> String {
    const WIDTH: usize = 40;
    if line.len() <= WIDTH {
        return line.iter().collect();
    }
    let start = at.saturating_sub(WIDTH / 2).min(line.len() - WIDTH);
    let mut out = String::new();
    if start > 0 {
        out.push_str("...");
    }
    out.extend(line.get(start..start + WIDTH).unwrap_or_default());
    if start + WIDTH < line.len() {
        out.push_str("...");
    }
    out
}

/// The edit: each item's text written into its shape.
struct SetTextEdit<'a> {
    items: &'a [Item],
    fits: bool,
    clock: ooxml_slides_layout::fields::Clock,
}

impl DeckEdit for SetTextEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        for item in self.items {
            let found = resolve(working.deck(), &item.target, &item.field)?;
            write_text(working, &found, &item.text)?;
        }
        let mut fits = Map::new();
        if self.fits {
            let deck = working.deck_now()?;
            for item in self.items {
                if slide_id_of(&item.target).is_none() {
                    continue;
                }
                if let Some(fit) = shape_fit(&deck, &item.target, self.clock) {
                    fits.insert(item.target.clone(), fit_json(&fit));
                }
            }
        }
        let mut out = Map::new();
        out.insert("fits".into(), Value::Object(fits));
        Ok(Value::Object(out))
    }
}

/// `found`'s text written as `text` (0.1's `TextFrame.set_text` with a string): its id stamped
/// on its first mutation, each surviving character's formatting kept, a layout
/// placeholder's text marked as its prompt.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn write_text(working: &mut Working, found: &Found, text: &str) -> Result<(), ToolError> {
    let on_layout = working.deck().kind_of(&found.part) == Some(PartKind::Layout);
    working.mutating(&found.part, &found.local)?;
    let tree = working.tree(&found.part)?;
    if let Some(root) = with_shape(tree.root(), &found.local, |shape| written(shape, text, on_layout)) {
        working.put(&found.part, tree.with_root(Arc::new(root)));
    }
    Ok(())
}

/// `shape` with its text `value` (`\n` between paragraphs, `\v` a line break), each surviving
/// character's formatting kept, and on a layout its placeholder's text marked as its prompt
/// (measured in PowerPoint 16: `hasCustomPrompt="1"`); `None` where nothing changes.
fn written(shape: &Element, value: &str, on_layout: bool) -> Option<Element> {
    let mut nodes: Vec<Node> = shape.children().to_vec();
    let at = nodes
        .iter()
        .position(|n| n.as_element().is_some_and(|e| local(e) == "txBody"));
    let body = match at.and_then(|i| nodes.get(i)).and_then(Node::as_element) {
        Some(body) => Arc::clone(body),
        None => Arc::new(Element::new(
            Arc::new(QName::new(shape.name().prefix(), "txBody", Some(PML))),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )),
    };
    let same = at.is_some() && {
        let old: Vec<String> = body
            .child_elements()
            .filter(|p| local(p) == "p")
            .map(|p| paragraph_text(p))
            .collect();
        old == value.split('\n').map(str::to_owned).collect::<Vec<_>>()
    };
    let mut changed = false;
    if !same {
        let new = Node::Element(Arc::new(replace_body_text(&body, value)));
        match at.and_then(|i| nodes.get_mut(i)) {
            Some(slot) => *slot = new,
            None => nodes.push(new),
        }
        changed = true;
    }
    if on_layout {
        if let Some(prompted) = prompted(&nodes) {
            nodes = prompted;
            changed = true;
        }
    }
    changed.then(|| shape.with_children(ooxml_xml::Children::from_vec(nodes)))
}

/// `nodes` (a shape's children) with its placeholder's `hasCustomPrompt="1"` where it is a
/// placeholder whose text is a prompt and does not say so yet; `None` otherwise.
fn prompted(nodes: &[Node]) -> Option<Vec<Node>> {
    let at = nodes
        .iter()
        .position(|n| n.as_element().is_some_and(|e| local(e) == "nvSpPr"))?;
    let non_visual = nodes.get(at)?.as_element()?;
    let properties = child(non_visual, "nvPr")?;
    let placeholder = child(properties, "ph")?;
    if attr(placeholder, "type").is_some_and(|t| HEADER_FOOTER.contains(&t))
        || attr(placeholder, "hasCustomPrompt") == Some("1")
    {
        return None;
    }
    let mut attributes: Vec<Attribute> = placeholder
        .attributes()
        .iter()
        .filter(|a| !(a.name.namespace().is_none() && a.name.local() == "hasCustomPrompt"))
        .cloned()
        .collect();
    let replaced_at = placeholder
        .attributes()
        .iter()
        .position(|a| a.name.namespace().is_none() && a.name.local() == "hasCustomPrompt");
    let prompt = Attribute {
        name: Arc::new(QName::new(None, "hasCustomPrompt", None)),
        value: Arc::from("1"),
    };
    match replaced_at {
        Some(i) => attributes.insert(i, prompt),
        None => attributes.push(prompt),
    }
    let new_ph = Element::new(
        placeholder.name().clone(),
        placeholder.namespaces().to_vec(),
        attributes,
        placeholder.children().to_vec(),
    );
    let swap = |parent: &Element, old: &Element, new: Element| -> Element {
        let kids = parent
            .children()
            .iter()
            .map(|n| match n.as_element() {
                Some(e) if std::ptr::eq(&**e, old) => Node::Element(Arc::new(new.clone())),
                _ => n.clone(),
            })
            .collect();
        parent.with_children(ooxml_xml::Children::from_vec(kids))
    };
    let new_properties = swap(properties, placeholder, new_ph);
    let new_non_visual = swap(non_visual, properties, new_properties);
    let mut out = nodes.to_vec();
    if let Some(slot) = out.get_mut(at) {
        *slot = Node::Element(Arc::new(new_non_visual));
    }
    Some(out)
}

#[cfg(test)]
mod tests;
