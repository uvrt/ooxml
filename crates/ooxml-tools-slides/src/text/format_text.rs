//! Owns: `ppt_format_text` (pptx-agent 0.1's), for a shape's text on a slide, a layout or a
//! master, or a slide's speaker notes (`256/notes`; a frame on a slide without notes makes its
//! notes page, as 0.1 does) -- all of it, one paragraph (`/pN`) or one run (`/pN/rM`): its runs' character
//! formatting, the sizes it sets removed (`size: 0`), its paragraphs' alignment, level,
//! spacing and bullet (a character bullet hung by the amount PowerPoint gives its size), and
//! its frame (insets, anchor, wrap, autofit, stored font scale), in 0.1's order, and its runs
//! made symbols (`symbol_font`, latin-symbols-2026-12-16: the face their `a:sym`, each
//! character with a symbol code written as its private-use alias, as Insert Symbol writes a
//! symbol; their Latin face kept, so PowerPoint draws them as before); written by
//! `ooxml_drawingml::text_format`; the notes' paragraphs and runs too (`256/notes/p0/r1`,
//! read by `steps`). The forms not ported yet are refused as waiting: a cell step on a shape
//! that is not a table, and SmartArt nodes.
//!
//! Must not: write DrawingML itself (`text_format` does), check the deck after the edit (the
//! format's checks) or commit (its editor does).

use super::cells::{cell_step, columns, grid, missing, table_of};
use super::holder::{cell_text_body, change_bodies, change_holders, hangings, Place, Scope};
use super::links::{part_of, related, unused_dropped};
use super::spec::{colour_refusal, deck_colour};
use super::symbol::{alias_of, face_of, unknown_face_note};
use super::{notes_made, resolve, resolve_shape_of, steps, waiting_form, Found};
use crate::args::{Align, Anchor, Autofit, Bullet, FormatText, FormatTextItem};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::shapes::{element_now, nothing_changed, with_kept};
use crate::targets::{named, ItemOf, Named};
use ooxml_base::pyfmt::{fixed6_trimmed, repr_str};
use ooxml_colour::spec::ColourSpec;
use ooxml_drawingml::text_format::{
    cell_body, clear_list_style_faces, clear_list_style_sizes, clear_paragraph_faces, clear_paragraph_sizes,
    clear_run_faces, format_cell_frame, format_frame, format_paragraph, format_run, map_run_text, paragraph_places,
    run_places, shape_body, AutofitMode, BulletFormat, FrameFormat, ParagraphFormat, RunFormat, SymbolFace,
};
use ooxml_slides::new_parts::notes::notes_part;
use ooxml_tools::unchanged::Judged;
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::sync::{Mutex, PoisonError};

/// EMU per point.
const EMU_PER_POINT: f64 = 12_700.0;
/// One item as it is written.
struct Item<'a> {
    field: String,
    /// The target, as the item names it.
    target: Named,
    /// The shape's address, without its steps.
    shape: String,
    /// The table's cells formatted, where the target names a table (empty: the shape's body),
    /// as the call's deck has them.
    cells: Vec<(usize, usize)>,
    /// Where the target names every cell of a table (`""`) or one of its rows or columns
    /// (`row2`, `col1`): which cells those are is found again on the version each prepare
    /// runs on (another writer may have added or taken out rows or columns since).
    lines: Option<String>,
    /// The slide whose speaker notes are formatted, where the target names them (`256/notes`).
    notes: Option<u32>,
    scope: Scope,
    given: &'a FormatTextItem,
    /// Its colour, read.
    colour: Option<ColourSpec>,
}

/// `ppt_format_text`.
pub fn format_text(args: &FormatText, call: &DeckCall<'_>) -> ToolResult {
    if args.items.is_empty() {
        return ToolResult::nothing_given("formatted", "items");
    }
    let mut notes = Vec::new();
    let items = match items_of(args, call, &mut notes) {
        Ok(items) => items,
        Err(error) => return ToolResult::failed(error),
    };
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let edit = FormatTextEdit {
        items: &items,
        judged: Mutex::default(),
        language: call.language,
    };
    let edited = match editor.run(&edit) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let judged = edit.judged.into_inner().unwrap_or_else(PoisonError::into_inner);
    let (changed, kept) = judged.split();
    // (a call of no items, as before, formatted none of none)
    let unchanged = changed.is_empty() && !args.items.is_empty();
    let mut done = Done::new(if unchanged {
        nothing_changed(kept.len(), "target", call.batch)
    } else {
        with_kept(format!("Formatted {} target(s)", changed.len()), kept.len())
    });
    done.changed = changed;
    done.checked = kept;
    done.unchanged = judged.unchanged();
    done.warnings = notes;
    let said: Vec<String> = serde_json::from_value(edited.out).unwrap_or_default();
    done.warnings.extend(said);
    let mut result = ToolResult::done(done);
    result.app.unchanged = unchanged;
    result
}

/// Each item for each target it names ([`named`]), checked and resolved.
///
/// # Errors
/// As [`named`] and [`item`], at the argument naming the target at fault.
fn items_of<'a>(
    args: &'a FormatText,
    call: &DeckCall<'_>,
    notes: &mut Vec<String>,
) -> Result<Vec<Item<'a>>, ToolError> {
    let mut items = Vec::new();
    for (index, given) in args.items.iter().enumerate() {
        let of = ItemOf {
            tool: "ppt_format_text",
            arguments: call.arguments,
            index,
        };
        for target in named(of, given.target.as_deref(), given.targets.as_deref(), notes)? {
            let read = item(call, given, index, &target);
            items.push(read.map_err(|error| target.at(error, &format!("items[{index}]")))?);
        }
    }
    Ok(items)
}

/// The refusal of a form of `ppt_format_text` not ported yet.
fn waiting(form: &str) -> ToolError {
    waiting_form("ppt_format_text", form)
}

/// The call made again with `fix` applied to item `index`'s arguments: a refusal's way out
/// where 0.1 offered no options (tool design rule 2).
fn again(call: &DeckCall<'_>, index: usize, fix: impl FnOnce(&mut Map<String, Value>)) -> WayOut {
    let of = ItemOf {
        tool: "ppt_format_text",
        arguments: call.arguments,
        index,
    };
    of.again(fix)
}

/// An item checked and its target resolved, in 0.1's order (`_text_targets`, `_format`).
fn item<'a>(
    call: &DeckCall<'_>,
    given: &'a FormatTextItem,
    index: usize,
    named: &Named,
) -> Result<Item<'a>, ToolError> {
    let field = format!("items[{index}]");
    let target = named.address.clone();
    if let Some((head, line)) = table_line(&target) {
        return line_item(call, given, (index, named), (head, line));
    }
    let (head, steps) = target.split_once('/').map_or((target.as_str(), ""), |(h, s)| (h, s));
    if let Some(notes) = steps::notes_steps(call, &target, &field) {
        let (slide, scope) = notes?;
        return notes_item(call, given, (index, named), slide, scope);
    }
    let found = resolve_shape_of(call.deck, head, &target, &field)?;
    let shape = found.element(call.deck);
    if let Some(table) = shape.as_deref().and_then(table_of) {
        let (first, rest) = steps.split_once('/').unwrap_or((steps, ""));
        let cells = if first.is_empty() {
            every_cell(table)
        } else if let Some(cell) = cell_step(first) {
            if let Some(message) = missing(head, &grid(table), cell) {
                return Err(ToolError::refusal(
                    Refusal::NotFound,
                    format!("{}: {message}", repr_str(&target)),
                    shapes_there(call, &found),
                )
                .at(format!("{field}.target")));
            }
            vec![cell]
        } else if first.starts_with("node") {
            return Err(waiting("on SmartArt nodes"));
        } else {
            return Err(steps::unknown(
                &super::shape_options(call.deck, &found.part, &found.sheet.to_string()),
                &target,
                first,
                &field,
            ));
        };
        let (body, one) = match cells.as_slice() {
            [cell] => (cell_text_body(table, *cell), Some(*cell)),
            _ => (None, None),
        };
        let scope = scope(call, &found, &target, rest, body.as_deref(), one, &field)?;
        let lines = first.is_empty().then(String::new);
        return checked(call, given, (index, named), head, (cells, lines), scope);
    }
    if steps
        .split('/')
        .next()
        .is_some_and(|s| s.starts_with("cell") || s.starts_with("node"))
    {
        return Err(waiting("on a table's cells and SmartArt nodes"));
    }
    let body = shape.as_deref().and_then(|s| child(s, "txBody"));
    let scope = scope(call, &found, &target, steps, body, None, &field)?;
    if shape.as_deref().map_or("", local) != "sp" {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{target} holds no text"),
            WayOut::one(Value::from("ppt_read_slides")),
        )
        .at(format!("{field}.target")));
    }
    checked(call, given, (index, named), head, (Vec::new(), None), scope)
}

/// An item naming a table's row or column (`head`'s `line`): its cells.
fn line_item<'a>(
    call: &DeckCall<'_>,
    given: &'a FormatTextItem,
    (index, named): (usize, &Named),
    (head, line): (&str, &str),
) -> Result<Item<'a>, ToolError> {
    let field = format!("items[{index}]");
    let target = named.address.as_str();
    let found = resolve_shape_of(call.deck, head, target, &field)?;
    if let Some(table) = found.element(call.deck).as_deref().and_then(table_of) {
        let cells = line_cells(table, head, line).map_err(|message| {
            ToolError::refusal(Refusal::NotFound, message, shapes_there(call, &found)).at(format!("{field}.target"))
        })?;
        return checked(
            call,
            given,
            (index, named),
            head,
            (cells, Some(line.to_owned())),
            Scope::Body,
        );
    }
    let message =
        format!("{head} is not a table: /row and /col name a table's row or column; a cell is <table>/cell1,2");
    let shape = head.to_owned();
    Err(ToolError::refusal(
        Refusal::InvalidArguments,
        message,
        again(call, index, |item| {
            named.put(item, &shape);
        }),
    )
    .at(format!("{field}.target")))
}

/// The shapes on `found`'s sheet, as a `not_found` lists them.
fn shapes_there(call: &DeckCall<'_>, found: &Found) -> WayOut {
    WayOut::names(super::shape_options(call.deck, &found.part, &found.sheet.to_string()))
        .unwrap_or_else(|| WayOut::one(Value::from("describe")))
}

/// The item's values checked, once its target is resolved: `cells` the table's cells it
/// formats (empty: the shape's body) and the lines they are found again by (`Item::lines`),
/// `scope` what in each.
fn checked<'a>(
    call: &DeckCall<'_>,
    given: &'a FormatTextItem,
    (index, named): (usize, &Named),
    head: &str,
    (cells, lines): (Vec<(usize, usize)>, Option<String>),
    scope: Scope,
) -> Result<Item<'a>, ToolError> {
    let field = format!("items[{index}]");
    let invalid = |message: String, at: String, way_out: WayOut| {
        ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(at)
    };
    if let Some(size) = given.size.filter(|s| *s != 0.0 && *s < 1.0) {
        let message = format!(
            "size {} is below 1 pt; give points from 1 to 400, or 0 to remove the size set here so the layout's applies",
            fixed6_trimmed(size)
        );
        return Err(invalid(
            message,
            format!("{field}.size"),
            again(call, index, |item| {
                item.remove("size");
            }),
        ));
    }
    let colour = given
        .color
        .as_deref()
        .map(deck_colour)
        .transpose()
        .map_err(colour_refusal)?;
    if let (Some(key), Scope::Paragraph(_) | Scope::Run { .. }) = (frame_keys(given).first(), scope) {
        return Err(frame_on_text(call, index, key));
    }
    if let (Some(_), Some((row, column))) = (given.wrap, cells.first()) {
        // 0.1 refuses it at the first cell, without a field
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{head}/cell{row},{column}: a table cell always wraps"),
            again(call, index, |item| {
                item.remove("wrap");
            }),
        ));
    }
    Ok(Item {
        field,
        target: named.clone(),
        shape: head.to_owned(),
        cells,
        lines,
        notes: None,
        scope,
        given,
        colour,
    })
}

/// An item formatting the speaker notes of `slide` (all their text), checked as
/// [`checked`] checks a shape's.
fn notes_item<'a>(
    call: &DeckCall<'_>,
    given: &'a FormatTextItem,
    (index, named): (usize, &Named),
    slide: u32,
    scope: Scope,
) -> Result<Item<'a>, ToolError> {
    let field = format!("items[{index}]");
    let colour = given
        .color
        .as_deref()
        .map(deck_colour)
        .transpose()
        .map_err(colour_refusal)?;
    if let Some(size) = given.size.filter(|s| *s != 0.0 && *s < 1.0) {
        let message = format!(
            "size {} is below 1 pt; give points from 1 to 400, or 0 to remove the size set here so the layout's applies",
            fixed6_trimmed(size)
        );
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            message,
            again(call, index, |item| {
                item.remove("size");
            }),
        )
        .at(format!("{field}.size")));
    }
    if let (Some(key), Scope::Paragraph(_) | Scope::Run { .. }) = (frame_keys(given).first(), scope) {
        return Err(frame_on_text(call, index, key));
    }
    Ok(Item {
        field,
        target: named.clone(),
        shape: slide.to_string(),
        cells: Vec::new(),
        lines: None,
        notes: Some(slide),
        scope,
        given,
        colour,
    })
}

/// Every grid position of `table`, row by row (0.1's `iter_cells`, positions a merge covers
/// too).
fn every_cell(table: &Element) -> Vec<(usize, usize)> {
    let rows = grid(table).len();
    let width = columns(table);
    (0..rows).flat_map(|r| (0..width).map(move |c| (r, c))).collect()
}

/// The cells of `line` (`row2`, `col1`) of `table` at `head`; refused with 0.1's words where
/// the table has no such row or column, or a position on it has no cell.
fn line_cells(table: &Element, head: &str, line: &str) -> Result<Vec<(usize, usize)>, String> {
    let (which, digits) = match line.strip_prefix("row") {
        Some(digits) => ("row", digits),
        None => ("col", line.strip_prefix("col").unwrap_or_default()),
    };
    let at: usize = digits.parse().map_err(|_| format!("no {line}"))?;
    let rows = grid(table);
    let width = columns(table);
    let count = if which == "row" { rows.len() } else { width };
    if at >= count {
        let plural = if which == "row" { "rows" } else { "columns" };
        return Err(format!(
            "no {which}{at}: {head} has {count} {plural}, {which}0-{which}{}",
            count.saturating_sub(1)
        ));
    }
    let cells: Vec<(usize, usize)> = if which == "row" {
        (0..width).map(|c| (at, c)).collect()
    } else {
        (0..rows.len()).map(|r| (r, at)).collect()
    };
    match cells.iter().find_map(|cell| missing(head, &rows, *cell)) {
        Some(message) => Err(message),
        None => Ok(cells),
    }
}

/// Frame properties given for a paragraph or a run, refused as 0.1 refuses them: the way out
/// the call without them.
fn frame_on_text(call: &DeckCall<'_>, index: usize, key: &str) -> ToolError {
    ToolError::refusal(
        Refusal::InvalidArguments,
        "frame properties (insets, anchor, autofit, font_scale, wrap) go on a shape or cell".to_owned(),
        again(call, index, |item| {
            for name in FRAME_KEYS {
                item.remove(name);
            }
        }),
    )
    .at(format!("items[{index}].{key}"))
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

/// The steps after the shape (`p1`, `p1/r0`) as a scope ([`steps::scope`]): `cell` the
/// table's cell they are in.
fn scope(
    call: &DeckCall<'_>,
    found: &Found,
    target: &str,
    steps: &str,
    body: Option<&Element>,
    cell: Option<(usize, usize)>,
    field: &str,
) -> Result<Scope, ToolError> {
    let mut address = format!("{}.{}", found.sheet, found.local);
    if let Some((row, column)) = cell {
        address.push_str(&format!("/cell{row},{column}"));
    }
    let holder = steps::Holder {
        address,
        body,
        options: super::shape_options(call.deck, &found.part, &found.sheet.to_string()),
    };
    steps::scope(&holder, target, steps, field)
}

/// The edit: each item's formatting written into its shape.
struct FormatTextEdit<'a> {
    items: &'a [Item<'a>],
    /// What each property did on the version the edit was last prepared on.
    judged: Mutex<Judged>,
    /// The language new text takes where the deck states none (a notes page made).
    language: &'a str,
}

/// The part of the slide `slide`.
fn slide_part(working: &Working, slide: u32) -> Result<String, ToolError> {
    // (another writer may have taken the slide out since the call read the deck)
    Ok(crate::place::slide_again(working.deck(), slide, "target")?.part.clone())
}

impl DeckEdit for FormatTextEdit<'_> {
    /// Each item reads and writes its own shape or cells (its runs, paragraphs and frame), a
    /// link the part's relationships, and a character bullet's hanging the layout, master and
    /// theme its size inherits from. Notes read more of the slide (its notes page found or
    /// made).
    fn reads_shapes_only(&self) -> bool {
        self.items.iter().all(|item| item.notes.is_none())
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let mut notes = Vec::new();
        let mut judged = Judged::default();
        for item in self.items {
            judged.target(&item.target.address);
            if let Some(slide) = item.notes {
                // notes are made only by what writes the frame (0.1's `_text_body(True)`)
                let part = match notes_part(working.deck_now()?.package(), &slide_part(working, slide)?) {
                    Some(part) => part,
                    None if !frame_format(item.given).is_empty() => notes_made(working, slide, self.language)?,
                    None => continue,
                };
                format_each(working, Place::Notes(&part), item, (&mut judged, &mut notes))?;
                continue;
            }
            let found = resolve(working.deck(), &item.shape, &item.field)
                .map_err(|error| item.target.at(error, &item.field))?;
            working.reads_shape(&found.part, &found.local);
            let cells = item
                .cells_on(working, &found)
                .map_err(|error| item.target.at(error, &item.field))?;
            let place = Place::Shape {
                found: &found,
                cells: &cells,
            };
            format_each(working, place, item, (&mut judged, &mut notes))?;
        }
        // (worked out again where another commit came first: the last one's stands)
        *self.judged.lock().unwrap_or_else(PoisonError::into_inner) = judged;
        Ok(Value::from(notes))
    }
}

impl Item<'_> {
    /// The table cells the item formats on the version `working` runs on: those the call
    /// named, or every cell, a row's or a column's, found again there.
    ///
    /// # Errors
    /// A row or column the table no longer has (`not_found`, at the target, the table's size
    /// the way out).
    fn cells_on(&self, working: &Working, found: &Found) -> Result<Vec<(usize, usize)>, ToolError> {
        let Some(line) = &self.lines else {
            return Ok(self.cells.clone());
        };
        let element = found.element(working.deck());
        let Some(table) = element.as_deref().and_then(table_of) else {
            return Ok(self.cells.clone());
        };
        if line.is_empty() {
            return Ok(every_cell(table));
        }
        line_cells(table, &self.shape, line).map_err(|message| {
            let size = json!({"rows": grid(table).len(), "columns": columns(table)});
            ToolError::refusal(Refusal::NotFound, message, WayOut::one(size)).at(format!("{}.target", self.field))
        })
    }
}

/// An item's run formatting.
fn run_format(given: &FormatTextItem, colour: Option<&ColourSpec>) -> RunFormat {
    RunFormat {
        colour: colour.cloned(),
        hyperlink: None,
        bold: given.bold,
        italic: given.italic,
        underline: given.underline,
        strike: given.strike,
        size: given.size.filter(|s| *s != 0.0),
        font: given.font.clone().filter(|f| !is_theme(f)),
        symbol: None,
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
pub(crate) fn frame_format(given: &FormatTextItem) -> FrameFormat {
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

/// The properties `given` gives, each on its own in the order they are written ([`format_item`]):
/// its name in a reply, and an item of it alone. `autofit` and the scale it stores are one.
fn each_property(given: &FormatTextItem) -> Vec<(&'static str, FormatTextItem)> {
    let mut out = Vec::new();
    macro_rules! each {
        ($($name:literal: $($field:ident)+;)*) => {$(
            if $(given.$field.is_some())||+ {
                out.push(($name, FormatTextItem { $($field: given.$field.clone(),)+ ..FormatTextItem::default() }));
            }
        )*};
    }
    each! {
        "bold": bold; "italic": italic; "underline": underline; "strike": strike; "size": size; "font": font;
        "color": color; "hyperlink": hyperlink; "align": align; "level": level; "space_before": space_before;
        "space_after": space_after; "line_spacing": line_spacing; "bullet": bullet; "symbol_font": symbol_font;
        "insets": insets; "anchor": anchor; "wrap": wrap;
    }
    if given.autofit.is_some() || given.font_scale.is_some() {
        let name = if given.autofit.is_some() {
            "autofit"
        } else {
            "font_scale"
        };
        let one = FormatTextItem {
            autofit: given.autofit,
            font_scale: given.font_scale,
            ..FormatTextItem::default()
        };
        out.push((name, one));
    }
    out
}

/// The item's properties written one after another, `judged` told of each whether it changed
/// the text it is written on: the shape, or the notes page.
fn format_each(
    working: &mut Working,
    place: Place<'_>,
    item: &Item<'_>,
    (judged, notes): (&mut Judged, &mut Vec<String>),
) -> Result<(), ToolError> {
    let now = |working: &mut Working| -> Result<Option<Element>, ToolError> {
        match place {
            Place::Shape { found, .. } => element_now(working, found),
            Place::Notes(part) => Ok(Some(Element::clone(working.tree(part)?.root()))),
        }
    };
    let mut before = now(working)?;
    for (name, one) in each_property(item.given) {
        format_item(working, place, item, &one, notes)?;
        let after = now(working)?;
        judged.note(&item.target.address, name, after != before);
        before = after;
    }
    Ok(())
}

/// What `given` (of `item`) formats on its shape, cells or notes, in 0.1's order (`_format`): the runs,
/// the sizes removed, the paragraphs (a character bullet last, hung by the size and indent
/// its paragraph then has), the frame.
fn format_item(
    working: &mut Working,
    place: Place<'_>,
    item: &Item<'_>,
    given: &FormatTextItem,
    notes: &mut Vec<String>,
) -> Result<(), ToolError> {
    let mut runs = run_format(given, item.colour.as_ref().filter(|_| given.color.is_some()));
    // a link: its relationship from the text's part first (empty: the runs' taken off)
    let mut added = None;
    match given.hyperlink.as_deref() {
        Some("") => runs.hyperlink = Some(None),
        Some(address) => {
            let (id, new) = related(working, part_of(&place), address)?;
            added = new.then(|| id.clone());
            runs.hyperlink = Some(Some(id));
        }
        None => {}
    }
    let clear = Clear {
        sizes: given.size == Some(0.0),
        faces: given.font.as_deref().is_some_and(is_theme),
    };
    let mut paragraphs = paragraph_format(given);
    let char_bullet = matches!(paragraphs.bullet, Some(BulletFormat::Char { .. }));
    if char_bullet {
        paragraphs.bullet = None;
    }
    let paragraph_keys = paragraphs != ParagraphFormat::default();
    let scope = item.scope;
    if !runs.is_empty() || clear.any() || paragraph_keys {
        change_bodies(working, place, false, |body, _| {
            text_pass(body, scope, &runs, clear, &paragraphs);
        })?;
    }
    if let Some(id) = added {
        unused_dropped(working, part_of(&place), &id)?;
    }
    if char_bullet && !matches!(scope, Scope::Run { .. }) {
        char_bullets(working, place, scope)?;
    }
    if let Some(font) = given.symbol_font.as_deref() {
        let field = format!("{}.symbol_font", item.field);
        notes.extend(unknown_face_note(&field, font));
        let mut symbols = Symbols::default();
        let face = face_of(font);
        change_holders(working, place, |holder, cell| {
            let body = match cell {
                None => shape_body(holder, false),
                Some(_) => cell_body(holder, false),
            };
            body.is_some_and(|body| symbols.pass(body, scope, &face))
        })?;
        notes.extend(symbols.notes(&field, font));
    }
    frame_pass(working, place, &frame_format(given))
}

/// What `symbol_font` found in its scope: the runs it saw and changed, and the characters it
/// left as text (no symbol code).
#[derive(Debug, Default)]
struct Symbols {
    runs: usize,
    changed: usize,
    left: usize,
}

impl Symbols {
    /// `body`'s runs (`a:r`; a field stays text) of `scope` made symbols of `face`: whether
    /// any changed.
    fn pass(&mut self, body: &mut Owned, scope: Scope, face: &SymbolFace) -> bool {
        let format = RunFormat {
            symbol: Some(face.clone()),
            ..RunFormat::default()
        };
        let before = self.changed;
        for at in chosen_paragraphs(body, scope) {
            let Some(paragraph) = body.at(at) else {
                continue;
            };
            for r in chosen_runs(paragraph, scope) {
                let Some(run) = paragraph.at(r).filter(|run| run.local() == "r") else {
                    continue;
                };
                self.runs += 1;
                let faced = run
                    .child("rPr")
                    .and_then(|p| p.child("sym"))
                    .is_some_and(|sym| sym.attr("typeface") == Some(face.typeface.as_str()));
                let left = &mut self.left;
                let mapped = map_run_text(run, |ch| {
                    if ch.is_whitespace() {
                        return None;
                    }
                    let alias = alias_of(ch);
                    if alias.is_none() {
                        *left += 1;
                    }
                    alias
                });
                if !faced {
                    format_run(run, &format);
                }
                if mapped || !faced {
                    self.changed += 1;
                }
            }
        }
        self.changed > before
    }

    /// What the reply says, at `field`: characters left as text, or nothing changed.
    fn notes(&self, field: &str, font: &str) -> Vec<String> {
        let mut out = Vec::new();
        if self.left > 0 {
            out.push(format!(
                "{field}: {} character(s) have no symbol code (20 to FF): left as text in the run's latin font",
                self.left
            ));
        }
        if self.runs == 0 {
            out.push(format!("{field}: the target has no text runs: nothing changed"));
        } else if self.changed == 0 {
            out.push(format!("{field}: the text is already {font} symbols: nothing changed"));
        }
        out
    }
}

/// The places of `body`'s paragraphs `scope` names.
fn chosen_paragraphs(body: &Owned, scope: Scope) -> Vec<usize> {
    let places = paragraph_places(body);
    match scope {
        Scope::Body => places,
        Scope::Paragraph(p) | Scope::Run { paragraph: p, .. } => places.get(p).copied().into_iter().collect(),
    }
}

/// The places of `paragraph`'s runs `scope` names.
fn chosen_runs(paragraph: &Owned, scope: Scope) -> Vec<usize> {
    match scope {
        Scope::Run { run, .. } => run_places(paragraph).get(run).copied().into_iter().collect(),
        _ => run_places(paragraph),
    }
}

/// A character bullet on each paragraph of `scope` in `place`, hung as PowerPoint hangs it
/// (0.1's `set_bullet()`).
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn char_bullets(working: &mut Working, place: Place<'_>, scope: Scope) -> Result<(), ToolError> {
    // (the size each paragraph is drawn at inherits from the layout, master and theme)
    if let Place::Shape { found, .. } = place {
        working.reads_shape(&found.part, &found.local);
        working.reads_design(&found.part);
    }
    let hangings = hangings(working, place, scope)?;
    change_bodies(working, place, false, |body, cell| {
        for (at, hanging) in hangings.iter().filter(|(c, _, _)| *c == cell).map(|(_, a, h)| (*a, *h)) {
            if let Some(paragraph) = body.at(at) {
                let bullet = ParagraphFormat {
                    bullet: Some(BulletFormat::Char { hanging }),
                    ..ParagraphFormat::default()
                };
                format_paragraph(paragraph, &bullet);
            }
        }
    })
}

/// `frame` written on `place`: a shape's or the notes' body properties, a cell's `tcPr`.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn frame_pass(working: &mut Working, place: Place<'_>, frame: &FrameFormat) -> Result<(), ToolError> {
    if frame.is_empty() {
        return Ok(());
    }
    change_holders(working, place, |holder, cell| {
        match cell {
            None => {
                if let Some(body) = shape_body(holder, true) {
                    format_frame(body, frame);
                }
            }
            Some(_) => format_cell_frame(holder, frame),
        }
        true
    })
}

/// `font: "theme"`: the typed faces taken out, so the theme's apply.
fn is_theme(font: &str) -> bool {
    font.trim().eq_ignore_ascii_case("theme")
}

/// What a format takes out of its text: the sizes (`size: 0`), the typed faces (`font:
/// "theme"`).
#[derive(Debug, Clone, Copy)]
struct Clear {
    sizes: bool,
    faces: bool,
}

impl Clear {
    fn any(self) -> bool {
        self.sizes || self.faces
    }
}

/// The runs, the sizes and faces removed and the paragraphs (all but a character bullet) of
/// `scope`.
fn text_pass(body: &mut Owned, scope: Scope, runs: &RunFormat, clear: Clear, paragraphs: &ParagraphFormat) {
    for at in chosen_paragraphs(body, scope) {
        let Some(paragraph) = body.at(at) else {
            continue;
        };
        let run_places = chosen_runs(paragraph, scope);
        for r in &run_places {
            if let Some(run) = paragraph.at(*r) {
                format_run(run, runs);
            }
        }
        match scope {
            Scope::Run { .. } => {
                for r in &run_places {
                    if let Some(properties) = paragraph.at(*r).and_then(|run| run.child("rPr")) {
                        if clear.sizes {
                            properties.remove_attr("sz");
                        }
                        if clear.faces {
                            clear_run_faces(properties);
                        }
                    }
                }
            }
            _ => {
                if clear.sizes {
                    clear_paragraph_sizes(paragraph);
                }
                if clear.faces {
                    clear_paragraph_faces(paragraph);
                }
            }
        }
        if !matches!(scope, Scope::Run { .. }) {
            format_paragraph(paragraph, paragraphs);
        }
    }
    if scope == Scope::Body {
        // the shape's own list style's sizes go too (0.1's `TextFrame.clear_size`), and so
        // do its faces
        if clear.sizes {
            clear_list_style_sizes(body);
        }
        if clear.faces {
            clear_list_style_faces(body);
        }
    }
}

#[cfg(test)]
mod tests;
