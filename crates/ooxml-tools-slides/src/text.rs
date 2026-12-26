//! Owns: `ppt_set_text` (pptx-agent 0.1's), for text into a shape or a table's cell
//! (`256.3/cell1,2`) on a slide, a layout or a master, or into a slide's speaker notes
//! (`256/notes`, the notes page made as 0.1 makes it where the slide has none,
//! `ooxml_slides::new_parts::notes`): the text replaced keeping each surviving character's
//! formatting (`ooxml_drawingml::text_edit::replace_body_text`, ooxml-edit's `dmltext`), then a
//! text spec's runs, paragraphs and frame written (`spec`); the shape's id stamped on its
//! first mutation (notes never), a layout placeholder's text marked as its prompt, each
//! target's fit for a short call ([`MAX_ITEM_FITS`]); values written by reference kept on
//! their shape (`facts`), and a table's source record dropping the columns written; a
//! paragraph or a run as the target refused as 0.1 refuses it once its address is read
//! (`steps`), a SmartArt node refused as waiting; text holding the outline's Markdown said
//! in a warning, as 0.1 says it (`read::markdown::escape_warning`).
//! Its writing of a shape's text ([`write_text`]) is also `replace_text`'s ([`replace_text`]).
//!
//! Must not: check the deck after the edit (the format's checks, [`crate::checks`]) or commit
//! (its editor does).

use crate::args::{Paragraph, SetText, SetTextItem};
use crate::call::{DeckCall, SERVED};
use crate::checks::Measuring;
use crate::checks::{fit_json, shape_fit, slide_id_of};
use crate::edit::{DeckEdit, Working};
use crate::read::markdown::escape_warning;
use crate::read::sheet::Sheet as Shapes;
use facts::{forget_cells, placed, Spot};
use holder::Place;
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_drawingml::text_edit::replace_body_text;
use ooxml_drawingml::text_edit::resegment;
use ooxml_drawingml::text_format::{cell_body, format_run, paragraph_places, run_places, RunFormat, SymbolFace};
use ooxml_fonts::OfficeTables;
use ooxml_slides::new_parts::{default_language, notes};
use ooxml_slides::reshape::with_shape;
use ooxml_slides::{Deck, PartKind, ShapeId, Sheet};
use ooxml_tools::written::Written;
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::{Attribute, Element, Node, QName};
use serde_json::{Map, Value};
use spec::{write_spec, Spec};
use std::sync::Arc;

pub(crate) mod cells;
pub(crate) mod facts;
pub mod format_text;
pub(crate) mod holder;
pub(crate) mod links;
pub mod replace_text;
pub(crate) mod spec;
pub(crate) mod steps;
pub(crate) mod symbol;

/// Up to this many items, a call returns each target's own fit; beyond it (and in a batch)
/// the checks' overflows say what does not fit.
pub const MAX_ITEM_FITS: usize = 3;
/// PresentationML's namespace.
const PML: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
/// The placeholders whose text is content, never a prompt.
pub(crate) const HEADER_FOOTER: [&str; 4] = ["dt", "ftr", "sldNum", "hdr"];

/// One item as it is written: its target and its text.
struct Item {
    field: String,
    /// The target, as the item names it.
    target: String,
    /// The shape's address, without its steps.
    shape: String,
    /// The table cell written, where the target names one.
    cell: Option<(usize, usize)>,
    /// The slide whose speaker notes are written, where the target names them (`256/notes`).
    notes: Option<u32>,
    text: String,
    /// Its text spec: the paragraphs' runs and formatting, the frame (none stated: plain
    /// text).
    spec: Spec,
    /// The values written into its text by reference, each with its offset in the text.
    placed: Vec<(usize, Written)>,
}

/// `ppt_set_text`.
pub fn set_text(args: &SetText, call: &DeckCall<'_>) -> ToolResult {
    if args.items.is_empty() {
        return ToolResult::nothing_given("written", "items");
    }
    let mut warnings = Vec::new();
    let mut items = Vec::new();
    for (index, given) in args.items.iter().enumerate() {
        match item(call, given, index, &mut warnings) {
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
        measuring: call.measuring(),
        language: call.language,
    };
    let edited = match editor.run(&edit) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let mut done = Done::new(format!("Set the text of {} target(s)", items.len()));
    done.changed = args.items.iter().map(|i| i.target.clone()).collect();
    let mut out = edited.out;
    // the text written that holds the outline's Markdown, said as 0.1 says it while writing
    if let Some(Value::Array(said)) = out.as_object_mut().and_then(|o| o.remove("warnings")) {
        warnings.extend(said.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    done.data = Some(out.into());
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
fn item(call: &DeckCall<'_>, given: &SetTextItem, index: usize, warnings: &mut Vec<String>) -> Result<Item, ToolError> {
    let field = &format!("items[{index}]");
    let (text, paragraphs) = given_text(given, call.office, field, warnings)?;
    let target = given.target.clone();
    let (head, steps) = target
        .split_once('/')
        .map_or((target.as_str(), None), |(h, s)| (h, Some(s)));
    // a colour that is not one is refused once the target is found, as 0.1 writes it
    let spec = Spec::of(paragraphs.as_deref(), given.frame.as_ref());
    let text = if paragraphs.is_some() {
        Some(spec.as_ref().map(Spec::text).unwrap_or_default())
    } else {
        text
    };
    let placed = placed(call.written, field, paragraphs.as_deref())
        .into_iter()
        .map(|(at, w)| (at, w.clone()))
        .collect();
    // a slide's notes, by its id with or without `s:` (`$agenda/notes` with a ref to `s:258`)
    let slide_head = head.strip_prefix("s:").unwrap_or(head);
    if steps == Some("notes") && slide_head.chars().all(|c| c.is_ascii_digit()) && !slide_head.is_empty() {
        let slide = notes_slide(call.deck, slide_head, &target, field)?;
        let spec = spec?;
        return Ok(Item {
            field: field.to_owned(),
            target: target.clone(),
            shape: slide_head.to_owned(),
            cell: None,
            notes: Some(slide),
            text: text.unwrap_or_default(),
            spec,
            placed: Vec::new(),
        });
    }
    if let Some(notes) = steps::notes_steps(call, &target, field) {
        let scope = notes?.1;
        return Err(whole_text_only(call, index, &target, &format!("{head}/notes"), scope));
    }
    let cell = match steps {
        Some(s) => match cells::cell_step(s) {
            Some(cell) => Some(cell),
            None => return Err(sub_target(call, index, &target, head, s)),
        },
        None => None,
    };
    let text = text.unwrap_or_default();
    let found = resolve_shape_of(call.deck, head, &target, field)?;
    found.takes_text(call.deck, &target, cell, field)?;
    let spec = spec?;
    if let (Some((row, column)), Some(_)) = (cell, spec.frame.wrap) {
        // 0.1's `TextFrame.wrap` refuses it on a cell, without a field
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{head}/cell{row},{column}: a table cell always wraps"),
            WayOut::names(["insets", "anchor", "autofit"]).unwrap_or_else(|| WayOut::one(Value::from("insets"))),
        ));
    }
    Ok(Item {
        field: field.to_owned(),
        target: target.clone(),
        shape: head.to_owned(),
        cell,
        notes: None,
        text,
        spec,
        placed,
    })
}

/// A target with steps past its holder (a paragraph or a run of a shape or a cell, or a step
/// 0.1 does not know): refused as 0.1 refuses it, once its address is checked as 0.1 resolves
/// it -- a SmartArt node is waiting.
fn sub_target(call: &DeckCall<'_>, index: usize, target: &str, head: &str, steps: &str) -> ToolError {
    let field = &format!("items[{index}]");
    let found = match resolve_shape_of(call.deck, head, target, field) {
        Ok(found) => found,
        Err(error) => return error,
    };
    let (first, rest) = steps.split_once('/').unwrap_or((steps, ""));
    if first.starts_with("node") {
        return waiting("on SmartArt nodes");
    }
    let shape = found.element(call.deck);
    let table = shape.as_deref().and_then(cells::table_of);
    let label = format!("{}.{}", found.sheet, found.local);
    let options = shape_options(call.deck, &found.part, &found.sheet.to_string());
    let (address, body, steps) = match (cells::cell_step(first), table) {
        (Some(cell), _) => {
            if let Err(error) = found.cell(call.deck, target, cell, field) {
                return error;
            }
            let (row, column) = cell;
            let body = table.and_then(|t| holder::cell_text_body(t, cell));
            (format!("{label}/cell{row},{column}"), body, rest)
        }
        // 0.1 fails inside on a paragraph of a table (a shape with no text frame): refused
        // as a step it does not know, as format_text refuses it
        (None, Some(_)) => return steps::unknown(&options, target, first, field),
        (None, None) => (
            label,
            shape
                .as_deref()
                .and_then(|s| child(s, "txBody"))
                .map(|b| Arc::new(b.clone())),
            steps,
        ),
    };
    if steps.is_empty() {
        return steps::unknown(&options, target, steps, field);
    }
    let holder = steps::Holder {
        address,
        body: body.as_deref(),
        options,
    };
    match steps::scope(&holder, target, steps, field) {
        Ok(scope) => whole_text_only(call, index, target, &holder.address, scope),
        Err(error) => error,
    }
}

/// A paragraph or a run as `ppt_set_text`'s target, refused as 0.1 refuses it
/// (`invalid_arguments` at the target) without its Python form (`<Paragraph 256.2/p0 'Plan'>
/// holds no text`): the way out the call made on the whole text it is in.
fn whole_text_only(call: &DeckCall<'_>, index: usize, target: &str, holder: &str, scope: holder::Scope) -> ToolError {
    let what = match scope {
        holder::Scope::Run { .. } => "a run",
        _ => "a paragraph",
    };
    let mut arguments = call.arguments.clone();
    if let Some(Value::Object(item)) = arguments
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .and_then(|items| items.get_mut(index))
    {
        item.insert("target".into(), Value::from(holder));
    }
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!(
            "{target} is {what}: ppt_set_text writes the whole text of {holder}; give its paragraphs there, \
             or format {what} with ppt_format_text"
        ),
        WayOut::call(TryCall {
            tool: "ppt_set_text".to_owned(),
            arguments,
            fill: Vec::new(),
        }),
    )
    .at(format!("items[{index}].target"))
}

/// The item's `text` and `paragraphs` as they are written ([`one_text`]); neither is refused.
fn given_text(
    given: &SetTextItem,
    office: &Arc<OfficeTables>,
    field: &str,
    warnings: &mut Vec<String>,
) -> Result<(Option<String>, Option<Vec<Paragraph>>), ToolError> {
    let (text, paragraphs) = one_text(
        given.text.as_deref(),
        office,
        given.paragraphs.as_deref(),
        field,
        warnings,
    )?;
    if text.is_none() && paragraphs.is_none() {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "give text or paragraphs",
            WayOut::names(["text", "paragraphs"]).unwrap_or_else(|| WayOut::one(Value::from("text"))),
        )
        .at(format!("{field}.text")));
    }
    Ok((text, paragraphs))
}

/// An item's `text` and `paragraphs` as they are written: an empty one beside the other says
/// nothing, both saying the same are paragraphs (a warning says so), both saying different
/// things are refused (0.1's `given_text` and `one_text`).
pub(crate) fn one_text(
    text: Option<&str>,
    office: &Arc<OfficeTables>,
    paragraphs: Option<&[Paragraph]>,
    field: &str,
    warnings: &mut Vec<String>,
) -> Result<(Option<String>, Option<Vec<Paragraph>>), ToolError> {
    let mut text = text.map(str::to_owned);
    let mut paragraphs = paragraphs.map(<[Paragraph]>::to_vec);
    if let Some(given) = paragraphs.as_mut() {
        symbol::symbol_runs(given, office, field, warnings)?;
    }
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
    Ok((text, paragraphs))
}

/// The slide `head` (an sldId) whose notes `named` (`256/notes`) are: `not_found` in 0.1's
/// words where the deck has no such slide.
pub(crate) fn notes_slide(deck: &Deck, head: &str, named: &str, field: &str) -> Result<u32, ToolError> {
    let id: Option<u32> = head.parse().ok();
    match id.filter(|id| deck.slide(*id).is_some()) {
        Some(id) => Ok(id),
        None => Err(missing_slide(deck, head, named, &format!("{field}.target"))),
    }
}

/// `named`'s slide `id` is not in the deck: `not_found` listing the slides, with the slide at
/// that position where `id` looks like one.
pub(crate) fn missing_slide(deck: &Deck, id: &str, named: &str, target: &str) -> ToolError {
    let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
    let mut message = format!(
        "no slide with id {id} (the slide ids are {})",
        ooxml_base::pyfmt::list(&ids)
    );
    if let Some(at) = id.parse::<usize>().ok().and_then(|n| ids.get(n)) {
        message.push_str(&format!(
            "; {id} looks like a position: deck.slides[{id}] is slide s:{at}"
        ));
    }
    let way_out = WayOut::names(slide_options(deck)).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    ToolError::refusal(Refusal::NotFound, format!("{}: {message}", repr_str(named)), way_out).at(target)
}

/// A shape found: its sheet's part and key, and its local id.
#[derive(Debug, Clone, PartialEq, Eq)]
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

    /// Checked as a shape whose text is written, or (`cell`) as the table holding that cell:
    /// as the call reads the deck, and again by each prepare on the version it runs on, where
    /// another writer may have taken the row out, or another editor's version (its save, whose
    /// new shapes take the lowest free ids) may hold another kind of shape under this id.
    ///
    /// # Errors
    /// `invalid_arguments` at the target for a shape that holds no text; as [`Found::cell`].
    pub(crate) fn takes_text(
        &self,
        deck: &Deck,
        target: &str,
        cell: Option<(usize, usize)>,
        field: &str,
    ) -> Result<(), ToolError> {
        if let Some(cell) = cell {
            return self.cell(deck, target, cell, field);
        }
        if self.element(deck).as_deref().map(local) == Some("sp") {
            return Ok(());
        }
        Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{target} holds no text"),
            WayOut::one(Value::from("ppt_read_slides")),
        )
        .at(format!("{field}.target")))
    }

    /// Checked as the cell `cell` of a table: refused where the shape is not a table, or the
    /// table has no such row or cell (0.1's words, `not_found` listing the shapes there).
    pub(crate) fn cell(&self, deck: &Deck, target: &str, cell: (usize, usize), field: &str) -> Result<(), ToolError> {
        let label = format!("{}.{}", self.sheet, self.local);
        let element = self.element(deck);
        let Some(table) = element.as_deref().and_then(cells::table_of) else {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{label} is not a table: a cell is <table>/cell1,2"),
                WayOut::one(Value::from(label.clone())),
            )
            .at(format!("{field}.target")));
        };
        match cells::missing(&label, &cells::grid(table), cell) {
            None => Ok(()),
            Some(message) => {
                let options = shape_options(deck, &self.part, &self.sheet.to_string());
                let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
                Err(
                    ToolError::refusal(Refusal::NotFound, format!("{}: {message}", repr_str(target)), way_out)
                        .at(format!("{field}.target")),
                )
            }
        }
    }
}

/// The shape `address` names, as 0.1's `resolve` finds it: `not_found` lists what is there.
pub(crate) fn resolve(deck: &Deck, address: &str, field: &str) -> Result<Found, ToolError> {
    resolve_shape_of(deck, address, address, field)
}

/// The shape `head` names, where `head` is the shape's part of the address `named` (`256.3`
/// of `256.3/cell1,2`): a refusal names the whole address, as 0.1's does.
pub(crate) fn resolve_shape_of(deck: &Deck, head: &str, named: &str, field: &str) -> Result<Found, ToolError> {
    shape_named(deck, head, named, &format!("{field}.target"))
}

/// The shape `address` names, a refusal at the argument `at` (`items[0].like`).
pub(crate) fn resolve_at(deck: &Deck, address: &str, at: &str) -> Result<Found, ToolError> {
    shape_named(deck, address, address, at)
}

/// The shape `head` names (of the address `named`), a refusal at the argument `target`.
fn shape_named(deck: &Deck, head: &str, named: &str, target: &str) -> Result<Found, ToolError> {
    let address = head;
    let target = target.to_owned();
    let not_found = |message: String, options: Vec<String>| {
        let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
        ToolError::refusal(Refusal::NotFound, format!("{}: {message}", repr_str(named)), way_out).at(target.clone())
    };
    let parsed = ShapeId::parse(address).map_err(|message| not_found(message, shapes_near(deck, address)))?;
    let (part, label) = match &parsed.sheet {
        Sheet::Slide(id) => match deck.slide(*id) {
            Some(entry) => (entry.part.clone(), id.to_string()),
            None => return Err(missing_slide(deck, &id.to_string(), named, &target)),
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

/// The shapes on the slide an address that cannot be read starts with (0.1's
/// `_shapes_near`): its slide's, else the slides.
fn shapes_near(deck: &Deck, address: &str) -> Vec<String> {
    match crate::checks::slide_id_of(address).and_then(|id| deck.slide(id)) {
        Some(entry) => shape_options(deck, &entry.part, &entry.id.to_string()),
        None => slide_options(deck),
    }
}

/// The slides, as a refusal lists them.
fn slide_options(deck: &Deck) -> Vec<String> {
    deck.slides().iter().take(50).map(|s| format!("s:{}", s.id)).collect()
}

/// The masters, then the layouts: key and name.
pub(crate) fn templates(deck: &Deck) -> Vec<(String, String)> {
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
            let kind = crate::read::compact::kind_word(s.kind());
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
    measuring: Measuring<'a>,
    /// The language new text takes where the deck states none.
    language: &'a str,
}

impl DeckEdit for SetTextEdit<'_> {
    /// Text into shapes and cells: each item reads and writes its own shape (its tags, its
    /// text, its paragraphs and frame), its links the part's relationships, and its fit and
    /// its character bullets' hanging the layout, master and theme above it. Notes read more
    /// of the slide (its notes page found or made).
    fn reads_shapes_only(&self) -> bool {
        self.items.iter().all(|item| item.notes.is_none())
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let mut cells_written = Vec::new();
        let mut warnings = Vec::new();
        let before = if self.items.iter().any(|item| item.cell.is_some()) {
            Some(working.deck_now()?)
        } else {
            None
        };
        for item in self.items {
            if let Some(slide) = item.notes {
                let old = notes_text(working, slide)?;
                warnings.extend(escape_warning(&item.text, &old, &format!("{slide}/notes")));
                // the notes take the values but keep no facts
                let part = write_notes(working, slide, &item.text, self.language)?;
                write_spec(working, Place::Notes(&part), &item.spec)?;
                continue;
            }
            let found = resolve(working.deck(), &item.shape, &item.field)?;
            found.takes_text(working.deck(), &item.target, item.cell, &item.field)?;
            let spot = Spot::of(&found, item.cell);
            let before = spot.text(working)?;
            let address = text_address(&found, item.cell);
            warnings.extend(escape_warning(
                &item.text,
                before.as_deref().unwrap_or_default(),
                &address,
            ));
            match item.cell {
                Some(cell) => write_cell_text(working, &found, cell, &item.text)?,
                None => write_text(working, &found, &item.text)?,
            }
            let cells: Vec<(usize, usize)> = item.cell.into_iter().collect();
            let place = Place::Shape {
                found: &found,
                cells: &cells,
            };
            write_spec(working, place, &item.spec)?;
            let placed: Vec<(usize, &Written)> = item.placed.iter().map(|(at, w)| (*at, w)).collect();
            spot.written(working, before.as_deref(), &placed)?;
            if let Some(cell) = item.cell {
                cells_written.push((found, cell));
            }
        }
        let written: Vec<(&Found, (usize, usize))> = cells_written.iter().map(|(f, c)| (f, *c)).collect();
        forget_cells(working, &written)?;
        let mut fits = Map::new();
        if self.fits {
            let deck = working.deck_now()?;
            for item in self.items.iter().filter(|i| i.cell.is_none() && i.notes.is_none()) {
                let Some(slide) = slide_id_of(&item.shape) else {
                    continue;
                };
                // the fit inherits from the slide's layout, master and theme
                if let Some(part) = working.deck().slide(slide).map(|s| s.part.clone()) {
                    working.reads_design(&part);
                }
                if let Some(fit) = shape_fit(&deck, &item.shape, self.measuring) {
                    fits.insert(item.shape.clone(), fit_json(&fit));
                }
            }
        }
        let mut out = Map::new();
        out.insert("fits".into(), Value::Object(fits));
        if let Some(before) = &before {
            let rows = cells::row_changes(working, before, &written, self.measuring)?;
            if !rows.is_empty() {
                out.insert("row_changes".into(), Value::Object(rows));
            }
        }
        out.insert("warnings".into(), Value::from(warnings));
        Ok(Value::Object(out))
    }
}

/// The address 0.1 gives a text frame: the shape's (`256.2`), or its cell's
/// (`256.5/cell0,1`).
pub(crate) fn text_address(found: &Found, cell: Option<(usize, usize)>) -> String {
    match cell {
        Some((row, column)) => format!("{}.{}/cell{row},{column}", found.sheet, found.local),
        None => format!("{}.{}", found.sheet, found.local),
    }
}

/// The text of the speaker notes of `slide` as the edit has left them (0.1's notes
/// `TextFrame.text`): empty where it has no notes page.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn notes_text(working: &mut Working, slide: u32) -> Result<String, ToolError> {
    let deck = working.deck_now()?;
    let Some(slide_part) = deck.slide(slide).map(|s| s.part.clone()) else {
        return Ok(String::new());
    };
    let Some(part) = notes::notes_part(deck.package(), &slide_part) else {
        return Ok(String::new());
    };
    let tree = working.tree(&part)?;
    let root = tree.root();
    Ok(notes::body_path(root)
        .and_then(|path| ooxml_slides::reshape::shape_at(root, &path))
        .map(|shape| facts::body_text(child(shape, "txBody")))
        .unwrap_or_default())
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

/// The speaker notes of `slide` written as `text` (0.1's notes host): its notes page made
/// first where it has none, with the deck's notes master where it has none
/// (`ooxml_slides::new_parts::notes`); each surviving character's formatting kept. Notes are
/// not addressed by shape: nothing is stamped. Its notes page's part.
///
/// # Errors
/// As [`Working::tree`]; a notes page without a notes placeholder, as 0.1 refuses it.
pub(crate) fn write_notes(working: &mut Working, slide: u32, text: &str, language: &str) -> Result<String, ToolError> {
    let part = notes_made(working, slide, language)?;
    let tree = working.tree(&part)?;
    if let Some(root) = notes::with_body(tree.root(), |shape| written(shape, text, false)) {
        working.put(&part, tree.with_root(Arc::new(root)));
    }
    Ok(part)
}

/// The notes page of `slide`, made first where it has none (with the deck's notes master
/// where it has none).
///
/// # Errors
/// As [`write_notes`].
pub(crate) fn notes_made(working: &mut Working, slide: u32, language: &str) -> Result<String, ToolError> {
    let deck = working.deck_now()?;
    let package = deck.package();
    let Some(number) = deck.slides().iter().position(|s| s.id == slide) else {
        // (another writer took the slide out since the call read the deck)
        return Err(missing_slide(
            &deck,
            &slide.to_string(),
            &format!("s:{slide}"),
            "target",
        ));
    };
    let slide_part = deck.slides().get(number).map(|s| s.part.clone()).unwrap_or_default();
    let language = default_language(package, deck.presentation(), Some(language));
    let (after, part) = notes::add_notes(
        package,
        deck.presentation(),
        &slide_part,
        number + 1,
        &language,
        deck.size(),
    )
    .map_err(|e| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            e.to_string(),
            WayOut::one(Value::from("describe")),
        )
    })?;
    working.adopt(&after)?;
    Ok(part)
}

/// The cell `cell` of the table `found` written as `text` (0.1's `TableCell.set_text`): the
/// table's id stamped on its first mutation, each surviving character's formatting kept, a
/// cell with no text body given one.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn write_cell_text(
    working: &mut Working,
    found: &Found,
    cell: (usize, usize),
    text: &str,
) -> Result<(), ToolError> {
    working.mutating(&found.part, &found.local)?;
    let tree = working.tree(&found.part)?;
    let root = with_shape(tree.root(), &found.local, |shape| {
        cells::with_cells(shape, &[cell], |tc, _| cell_written(tc, text))
    });
    if let Some(root) = root {
        working.put(&found.part, tree.with_root(Arc::new(root)));
    }
    Ok(())
}

/// The cell `cell`'s first paragraph cut so that its first character, `ch`, is a run of its
/// own in symbol face `face` (`ppt_edit_table`'s `symbol`, written before the cell's text),
/// the cell's formatting kept.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn write_cell_symbol(
    working: &mut Working,
    found: &Found,
    cell: (usize, usize),
    ch: char,
    face: &SymbolFace,
) -> Result<(), ToolError> {
    let tree = working.tree(&found.part)?;
    let format = RunFormat {
        symbol: Some(face.clone()),
        ..RunFormat::default()
    };
    let root = with_shape(tree.root(), &found.local, |shape| {
        cells::with_cells(shape, &[cell], |tc, _| {
            let Some(body) = cell_body(tc, false) else {
                return false;
            };
            let Some(paragraph) = paragraph_places(body).first().and_then(|at| body.at(*at)) else {
                return false;
            };
            let text = paragraph_text(&paragraph.clone().close());
            let Some(rest) = text.strip_prefix(ch) else {
                return false;
            };
            let mut pieces = vec![ch.to_string()];
            for (k, part) in rest.split('\u{b}').enumerate() {
                if k > 0 {
                    pieces.push('\u{b}'.to_string());
                }
                if !part.is_empty() {
                    pieces.push(part.to_owned());
                }
            }
            if let Some(cut) = resegment(&paragraph.clone().close(), &pieces) {
                *paragraph = Owned::open(&cut);
            }
            match run_places(paragraph).first().and_then(|at| paragraph.at(*at)) {
                Some(run) => {
                    format_run(run, &format);
                    true
                }
                None => false,
            }
        })
    });
    if let Some(root) = root {
        working.put(&found.part, tree.with_root(Arc::new(root)));
    }
    Ok(())
}

/// `tc` (an `a:tc`) with its text `value`, each surviving character's formatting kept;
/// whether it changed.
fn cell_written(tc: &mut Owned, value: &str) -> bool {
    let old = tc.read_child("txBody");
    if let Some(body) = &old {
        let paragraphs: Vec<String> = body
            .child_elements()
            .filter(|p| local(p) == "p")
            .map(|p| paragraph_text(p))
            .collect();
        if paragraphs == value.split('\n').map(str::to_owned).collect::<Vec<_>>() {
            return false;
        }
    }
    let Some(body) = cell_body(tc, true) else {
        return false;
    };
    let new = replace_body_text(&body.clone().close(), value);
    *body = Owned::open(&new);
    true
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
pub(crate) fn prompted(nodes: &[Node]) -> Option<Vec<Node>> {
    let at = nodes
        .iter()
        .position(|n| n.as_element().is_some_and(|e| local(e) == "nvSpPr"))?;
    let non_visual = nodes.get(at)?.as_element()?;
    let place = ooxml_slides::reshape::child_path(non_visual, &["nvPr", "ph"])?;
    let placeholder = ooxml_slides::reshape::element_at(non_visual, &place)?;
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
    let new_non_visual = ooxml_slides::reshape::replaced_at(non_visual, &place, new_ph)?;
    let mut out = nodes.to_vec();
    if let Some(slot) = out.get_mut(at) {
        *slot = Node::Element(Arc::new(new_non_visual));
    }
    Some(out)
}

#[cfg(test)]
mod tests;
