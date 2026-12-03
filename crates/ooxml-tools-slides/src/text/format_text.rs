//! Owns: `ppt_format_text` (pptx-agent 0.1's), for a shape's text on a slide, a layout or a
//! master -- all of it, one paragraph (`/pN`) or one run (`/pN/rM`): its runs' character
//! formatting, the sizes it sets removed (`size: 0`), its paragraphs' alignment, level,
//! spacing and bullet (a character bullet hung by the amount PowerPoint gives its size), and
//! its frame (insets, anchor, wrap, autofit, stored font scale), in 0.1's order; written by
//! `ooxml_drawingml::text_format`. The forms not ported yet are refused as waiting: a table
//! (its cells, a row, a column), notes, SmartArt nodes, a colour, a hyperlink, and a slide
//! whose checks would list a table's or a chart's facts.
//!
//! Must not: write DrawingML itself (`text_format` does), check the deck after the edit (the
//! format's checks) or commit (its editor does).

use super::{resolve, waiting_form, Found};
use crate::args::{Align, Anchor, Autofit, Bullet, FormatText, FormatTextItem};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use ooxml_base::pyfmt::{g, repr_str};
use ooxml_drawingml::text_format::{
    clear_list_style_sizes, clear_paragraph_sizes, format_frame, format_paragraph, format_run, paragraph_places,
    run_places, shape_body, AutofitMode, BulletFormat, FrameFormat, ParagraphFormat, RunFormat,
};
use ooxml_slides::reshape::{shape_at, with_shape};
use ooxml_slides::ShapeIndex;
use ooxml_slides_layout::resolve::{resolve_shape, Kind};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::sync::Arc;

/// EMU per point.
const EMU_PER_POINT: f64 = 12_700.0;
/// PowerPoint's size where nothing states one, points.
const DEFAULT_SIZE: f64 = 18.0;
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

/// What in a shape's text an item formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// All of it.
    Body,
    /// Paragraph `n`.
    Paragraph(usize),
    /// Run `run` of paragraph `paragraph`.
    Run { paragraph: usize, run: usize },
}

/// One item as it is written.
struct Item<'a> {
    field: String,
    /// The shape's address, without its steps.
    shape: String,
    scope: Scope,
    given: &'a FormatTextItem,
}

/// `ppt_format_text`.
pub fn format_text(args: &FormatText, call: &DeckCall<'_>) -> ToolResult<Value> {
    if args.items.is_empty() {
        return ToolResult::nothing_given("formatted", "items");
    }
    let mut items = Vec::new();
    for (index, given) in args.items.iter().enumerate() {
        match item(call, given, index) {
            Ok(item) => items.push(item),
            Err(error) => return ToolResult::failed(error),
        }
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    if let Err(error) = editor.run(&FormatTextEdit { items: &items }) {
        return ToolResult::failed(error);
    }
    let mut done = Done::new(format!("Formatted {} target(s)", items.len()));
    done.changed = args.items.iter().map(|i| i.target.clone()).collect();
    ToolResult::done(done)
}

/// The refusal of a form of `ppt_format_text` not ported yet.
fn waiting(form: &str) -> ToolError {
    waiting_form("ppt_format_text", form)
}

/// The call made again with `fix` applied to item `index`'s arguments: a refusal's way out
/// where 0.1 offered no options (tool design rule 2).
fn again(call: &DeckCall<'_>, index: usize, fix: impl FnOnce(&mut Map<String, Value>)) -> WayOut {
    let mut arguments = call.arguments.clone();
    if let Some(Value::Object(item)) = arguments
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .and_then(|items| items.get_mut(index))
    {
        fix(item);
    }
    WayOut::call(TryCall {
        tool: "ppt_format_text".to_owned(),
        arguments,
        fill: Vec::new(),
    })
}

/// An item checked and its target resolved, in 0.1's order (`_text_targets`, `_format`).
fn item<'a>(call: &DeckCall<'_>, given: &'a FormatTextItem, index: usize) -> Result<Item<'a>, ToolError> {
    let field = format!("items[{index}]");
    let target = given.target.clone();
    let invalid = |message: String, at: String, way_out: WayOut| {
        ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(at)
    };
    if let Some((head, _)) = table_line(&target) {
        let found = resolve(call.deck, head, &field)?;
        if is_table(call, &found) {
            return Err(waiting("on a table's row or column"));
        }
        let message =
            format!("{head} is not a table: /row and /col name a table's row or column; a cell is <table>/cell1,2");
        let shape = head.to_owned();
        return Err(invalid(
            message,
            format!("{field}.target"),
            again(call, index, |item| {
                item.insert("target".into(), Value::from(shape));
            }),
        ));
    }
    let (head, steps) = target.split_once('/').map_or((target.as_str(), ""), |(h, s)| (h, s));
    if steps.split('/').next() == Some("notes") && !head.contains('.') {
        return Err(waiting("on notes"));
    }
    let found = resolve(call.deck, head, &field)?;
    let shape = found.element(call.deck);
    let kind = shape.as_deref().map_or("", local);
    if is_table(call, &found) {
        return Err(waiting("on a table's cells"));
    }
    let scope = scope(call, &found, &target, steps, shape.as_deref(), &field)?;
    if kind != "sp" {
        return Err(invalid(
            format!("{target} holds no text"),
            format!("{field}.target"),
            WayOut::one(Value::from("ppt_read_slides")),
        ));
    }
    if let Some(size) = given.size.filter(|s| *s != 0.0 && *s < 1.0) {
        let message = format!(
            "size {} is below 1 pt; give points from 1 to 400, or 0 to remove the size set here so the layout's applies",
            g(size)
        );
        return Err(invalid(
            message,
            format!("{field}.size"),
            again(call, index, |item| {
                item.remove("size");
            }),
        ));
    }
    if given.color.is_some() {
        return Err(waiting("with a colour"));
    }
    if given.hyperlink.is_some() {
        return Err(waiting("with a hyperlink"));
    }
    if let (Some(key), Scope::Paragraph(_) | Scope::Run { .. }) = (frame_keys(given).first(), scope) {
        let key = *key;
        return Err(invalid(
            "frame properties (insets, anchor, autofit, font_scale, wrap) go on a shape or cell".to_owned(),
            format!("{field}.{key}"),
            again(call, index, |item| {
                for name in FRAME_KEYS {
                    item.remove(name);
                }
            }),
        ));
    }
    if call.written.iter().any(|w| w.field.starts_with(&format!("{field}."))) {
        return Err(waiting("with values written by reference"));
    }
    found.check_waiting(call.deck, "ppt_format_text")?;
    Ok(Item {
        field,
        shape: head.to_owned(),
        scope,
        given,
    })
}

/// The frame's keys, in 0.1's order.
const FRAME_KEYS: [&str; 5] = ["autofit", "font_scale", "insets", "anchor", "wrap"];

/// The frame keys `given` has, in 0.1's order.
fn frame_keys(given: &FormatTextItem) -> Vec<&'static str> {
    let has = [
        given.autofit.is_some(),
        given.font_scale.is_some(),
        given.insets.is_some(),
        given.anchor.is_some(),
        given.wrap.is_some(),
    ];
    FRAME_KEYS
        .into_iter()
        .zip(has)
        .filter(|(_, h)| *h)
        .map(|(k, _)| k)
        .collect()
}

/// `<table>/rowN` or `<table>/colN`: the table's address and the line.
fn table_line(target: &str) -> Option<(&str, &str)> {
    let (head, last) = target.rsplit_once('/')?;
    let digits = last.strip_prefix("row").or_else(|| last.strip_prefix("col"))?;
    (!head.is_empty() && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then_some((head, last))
}

/// Whether the shape found is a table's frame.
fn is_table(call: &DeckCall<'_>, found: &Found) -> bool {
    found.element(call.deck).is_some_and(|shape| {
        local(&shape) == "graphicFrame"
            && child(&shape, "graphic")
                .and_then(|g| child(g, "graphicData"))
                .and_then(|d| attr(d, "uri"))
                .is_some_and(|uri| uri.ends_with("/table"))
    })
}

/// The steps after the shape (`p1`, `p1/r0`) as a scope, as 0.1's `_step` reads them:
/// `not_found` for a paragraph or run that is not there, or a step it does not know.
fn scope(
    call: &DeckCall<'_>,
    found: &Found,
    target: &str,
    steps: &str,
    shape: Option<&Element>,
    field: &str,
) -> Result<Scope, ToolError> {
    if steps.is_empty() {
        return Ok(Scope::Body);
    }
    let address = format!("{}.{}", found.sheet, found.local);
    let not_found = |message: String| {
        let way_out = WayOut::names(super::shape_options(call.deck, &found.part, &found.sheet.to_string()))
            .unwrap_or_else(|| WayOut::one(Value::from("describe")));
        ToolError::refusal(Refusal::NotFound, format!("{}: {message}", repr_str(target)), way_out)
            .at(format!("{field}.target"))
    };
    let unknown = |step: &str| {
        not_found(format!(
            "cannot resolve {} in address {}",
            repr_str(step),
            repr_str(target)
        ))
    };
    let number = |step: &str, prefix: &str| -> Option<usize> {
        let digits = step.strip_prefix(prefix)?;
        (!digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    };
    let mut parts = steps.split('/');
    let first = parts.next().unwrap_or_default();
    if first.starts_with("cell") || first.starts_with("node") {
        return Err(waiting("on a table's cells and SmartArt nodes"));
    }
    let Some(p) = number(first, "p") else {
        return Err(unknown(first));
    };
    let body = shape.and_then(|s| child(s, "txBody"));
    let paragraphs: Vec<&Arc<Element>> = body
        .map(|b| b.child_elements().filter(|e| local(e) == "p").collect())
        .unwrap_or_default();
    let Some(paragraph) = paragraphs.get(p) else {
        return Err(not_found(format!(
            "{address} has {} paragraphs; no p{p}",
            paragraphs.len()
        )));
    };
    let Some(second) = parts.next() else {
        return Ok(Scope::Paragraph(p));
    };
    let Some(r) = number(second, "r") else {
        return Err(unknown(second));
    };
    let runs = paragraph
        .child_elements()
        .filter(|e| matches!(local(e), "r" | "fld"))
        .count();
    if r >= runs {
        return Err(not_found(format!("{address}/p{p} has {runs} runs; no r{r}")));
    }
    match parts.next() {
        Some(step) => Err(unknown(step)),
        None => Ok(Scope::Run { paragraph: p, run: r }),
    }
}

/// The edit: each item's formatting written into its shape.
struct FormatTextEdit<'a> {
    items: &'a [Item<'a>],
}

impl DeckEdit for FormatTextEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        for item in self.items {
            let found = resolve(working.deck(), &item.shape, &item.field)?;
            format_item(working, &found, item)?;
        }
        Ok(Value::Null)
    }
}

/// An item's run formatting.
fn run_format(given: &FormatTextItem) -> RunFormat {
    RunFormat {
        bold: given.bold,
        italic: given.italic,
        underline: given.underline,
        strike: given.strike,
        size: given.size.filter(|s| *s != 0.0),
        font: given.font.clone(),
    }
}

/// An item's paragraph formatting, its bullet a character bullet without its hanging indent
/// (worked out once the runs and levels are written).
fn paragraph_format(given: &FormatTextItem) -> ParagraphFormat {
    ParagraphFormat {
        align: given.align.map(|a| match a {
            Align::Left => "l",
            Align::Center => "ctr",
            Align::Right => "r",
            Align::Justify => "just",
        }),
        level: given.level,
        space_before: given.space_before,
        space_after: given.space_after,
        line_spacing: given.line_spacing,
        bullet: given.bullet.map(|b| match b {
            Bullet::None => BulletFormat::None,
            Bullet::Bullet => BulletFormat::Char { hanging: None },
            Bullet::Number => BulletFormat::Number,
        }),
    }
}

/// An item's frame formatting.
fn frame_format(given: &FormatTextItem) -> FrameFormat {
    let emu = |points: f64| (points * EMU_PER_POINT).round_ties_even() as i64;
    FrameFormat {
        insets: given
            .insets
            .as_ref()
            .map(|i| [emu(i.left), emu(i.top), emu(i.right), emu(i.bottom)]),
        anchor: given.anchor.map(|a| match a {
            Anchor::Top => "t",
            Anchor::Middle => "ctr",
            Anchor::Bottom => "b",
        }),
        wrap: given.wrap,
        autofit: given.autofit.map(|a| match a {
            Autofit::None => AutofitMode::None,
            Autofit::Normal => AutofitMode::Normal,
            Autofit::Shape => AutofitMode::Shape,
        }),
        font_scale: given.font_scale,
    }
}

/// `found`'s shape changed by `change` (its text body, made where `create` holds), its id
/// stamped first.
fn change_shape(
    working: &mut Working,
    found: &Found,
    create: bool,
    change: impl FnOnce(&mut Owned),
) -> Result<(), ToolError> {
    working.mutating(&found.part, &found.local)?;
    let tree = working.tree(&found.part)?;
    let root = with_shape(tree.root(), &found.local, |shape| {
        let mut owned = Owned::open(shape);
        let body = shape_body(&mut owned, create)?;
        change(body);
        Some(owned.close())
    });
    if let Some(root) = root {
        working.put(&found.part, tree.with_root(Arc::new(root)));
    }
    Ok(())
}

/// One item's formatting on its shape, in 0.1's order (`_format`): the runs, the sizes
/// removed, the paragraphs (a character bullet last, hung by the size and indent its
/// paragraph then has), the frame.
fn format_item(working: &mut Working, found: &Found, item: &Item<'_>) -> Result<(), ToolError> {
    let given = item.given;
    let runs = run_format(given);
    let clear = given.size == Some(0.0);
    let mut paragraphs = paragraph_format(given);
    let char_bullet = matches!(paragraphs.bullet, Some(BulletFormat::Char { .. }));
    if char_bullet {
        paragraphs.bullet = None;
    }
    let paragraph_keys = paragraphs != ParagraphFormat::default();
    let scope = item.scope;
    if !runs.is_empty() || clear || paragraph_keys {
        change_shape(working, found, false, |body| {
            text_pass(body, scope, &runs, clear, &paragraphs);
        })?;
    }
    if char_bullet && !matches!(scope, Scope::Run { .. }) {
        let hangings = hangings(working, found, scope)?;
        change_shape(working, found, false, |body| {
            for (at, hanging) in hangings {
                if let Some(paragraph) = body.at(at) {
                    let bullet = ParagraphFormat {
                        bullet: Some(BulletFormat::Char { hanging }),
                        ..ParagraphFormat::default()
                    };
                    format_paragraph(paragraph, &bullet);
                }
            }
        })?;
    }
    let frame = frame_format(given);
    if !frame.is_empty() {
        change_shape(working, found, true, |body| format_frame(body, &frame))?;
    }
    Ok(())
}

/// The runs, the sizes removed and the paragraphs (all but a character bullet) of `scope`.
fn text_pass(body: &mut Owned, scope: Scope, runs: &RunFormat, clear: bool, paragraphs: &ParagraphFormat) {
    let places = paragraph_places(body);
    let chosen: Vec<usize> = match scope {
        Scope::Body => places,
        Scope::Paragraph(p) | Scope::Run { paragraph: p, .. } => places.get(p).copied().into_iter().collect(),
    };
    for at in chosen {
        let Some(paragraph) = body.at(at) else {
            continue;
        };
        let run_places: Vec<usize> = match scope {
            Scope::Run { run, .. } => run_places(paragraph).get(run).copied().into_iter().collect(),
            _ => run_places(paragraph),
        };
        for r in &run_places {
            if let Some(run) = paragraph.at(*r) {
                format_run(run, runs);
            }
        }
        if clear {
            match scope {
                Scope::Run { .. } => {
                    for r in &run_places {
                        if let Some(properties) = paragraph.at(*r).and_then(|run| run.child("rPr")) {
                            properties.remove_attr("sz");
                        }
                    }
                }
                _ => clear_paragraph_sizes(paragraph),
            }
        }
        if !matches!(scope, Scope::Run { .. }) {
            format_paragraph(paragraph, paragraphs);
        }
    }
    if clear && scope == Scope::Body {
        // the shape's own list style's sizes go too (0.1's `TextFrame.clear_size`)
        clear_list_style_sizes(body);
    }
}

/// Each paragraph of `scope` (its place in the body) with the hanging indent its character
/// bullet takes: PowerPoint's for its size, where it does not hang already (0.1's
/// `set_bullet(hanging=True)`: the effective indent negative keeps the indents).
fn hangings(working: &Working, found: &Found, scope: Scope) -> Result<Vec<(usize, Option<i64>)>, ToolError> {
    let deck = working.deck_now()?;
    let tree = deck
        .package()
        .tree(&found.part)
        .ok()
        .flatten()
        .ok_or_else(|| ToolError::internal(format!("no part {}", found.part), "tools-slides:format_text"))?;
    let index = ShapeIndex::of_part(tree.root());
    let Some(path) = index.find(&found.local).map(|i| i.path.clone()) else {
        return Ok(Vec::new());
    };
    let places: Vec<usize> = shape_at(tree.root(), &path)
        .and_then(|s| child(s, "txBody"))
        .map(|b| {
            b.children()
                .iter()
                .enumerate()
                .filter(|(_, n)| n.as_element().is_some_and(|e| local(e) == "p"))
                .map(|(i, _)| i)
                .collect()
        })
        .unwrap_or_default();
    let resolved = resolve_shape(&deck, &found.part, &path)
        .map_err(|e| ToolError::internal(e.to_string(), "tools-slides:format_text"))?;
    let body = resolved.as_ref().and_then(|e| match &e.kind {
        Kind::Shape(look) => look.text.as_ref(),
        _ => None,
    });
    let chosen: Vec<usize> = match scope {
        Scope::Paragraph(p) | Scope::Run { paragraph: p, .. } => vec![p],
        Scope::Body => (0..places.len()).collect(),
    };
    let mut out = Vec::new();
    for p in chosen {
        let Some(at) = places.get(p) else {
            continue;
        };
        let paragraph = body.and_then(|b| b.paragraphs.get(p));
        let indent = paragraph.and_then(|p| p.properties.indent).unwrap_or(0.0);
        let hanging = (indent >= 0.0).then(|| {
            let scale = body.map_or(1.0, |b| b.properties.font_scale);
            let stated = paragraph.and_then(|p| {
                let first = p.runs.iter().find(|r| !r.text.is_empty());
                match (first, &p.end) {
                    (Some(run), _) => run.properties.font_size,
                    (None, Some(end)) => end.font_size,
                    (None, None) => p.runs.first().and_then(|r| r.properties.font_size),
                }
            });
            let size = ooxml_base::pyfmt::round2(stated.unwrap_or(DEFAULT_SIZE) * scale);
            bullet_hanging(size)
        });
        out.push((*at, hanging));
    }
    Ok(out)
}

/// The hanging indent, EMU, PowerPoint gives a bullet at `size` points (0.1's
/// `bullet_hanging`).
fn bullet_hanging(size: f64) -> i64 {
    BULLET_HANGING
        .iter()
        .find(|(limit, _)| size <= *limit)
        .map_or(1_143_000, |(_, amount)| *amount)
}

#[cfg(test)]
mod tests;
