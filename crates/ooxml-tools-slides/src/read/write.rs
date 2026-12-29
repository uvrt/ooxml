//! Owns: `ppt_read_slides`' `write` ([`write`]): the texts of slides, shapes, tables, cells and notes as
//! the `styles` and `items` `ppt_set_text` takes, to fill a copy of a page with other words. A text
//! that states no format is given as `text`, any other as `paragraphs`. A format used often is named
//! once ([`Names`]), where that is shorter: over everything asked for, so that a name means the same
//! on each page of the reply. Beside the items stand the empty places (`empty`), what a text has that
//! its item cannot say (`kept`), and the texts other tools write (`elsewhere`).
//!
//! Must not: change the deck, or read a text's formats itself (`text::as_written`).

use super::compact::{number, Listed};
use super::read_slides::{listed, read_error, span, targets, MARGIN};
use super::sheet::{Shape, Sheet as Shapes};
use crate::args::{Align, Bullet, Format, ReadSlides};
use crate::call::DeckCall;
use crate::read::outline::ReadError;
use crate::text::as_written::{Line, Piece, Said};
use crate::text::styles::over;
use crate::text::{cells, notes_slide, resolve_shape_of, shape_options, text_address, Found, HEADER_FOOTER};
use ooxml_base::pyfmt::repr_str;
use ooxml_opc::Relationships;
use ooxml_slides::new_parts::notes;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::Deck;
use ooxml_tools::paging::{offset, past_end};
use ooxml_tools::{Done, IntOrStr, Refusal, ToolError, TryCall, WayOut};
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// The placeholders that wait for words (`None`: content), not for a picture or a chart.
const FOR_WORDS: [&str; 5] = ["title", "ctrTitle", "subTitle", "body", "obj"];
/// The most empty places, and texts of other tools, a reply lists; the rest are counted.
const LISTED: usize = 60;
/// The most a run repeats (`repeat`).
const REPEAT: usize = 200;

/// What was found, by address.
#[derive(Default)]
struct Texts {
    seen: HashSet<String>,
    items: Vec<(String, Said)>,
    empty: Vec<String>,
    elsewhere: Vec<(String, &'static str)>,
}

/// Which of a table's cells are asked for.
#[derive(Clone, Copy)]
enum Cells {
    All,
    One((usize, usize)),
    Column(usize),
}

impl Cells {
    fn has(self, at: (usize, usize)) -> bool {
        match self {
            Cells::All => true,
            Cells::One(cell) => cell == at,
            Cells::Column(column) => column == at.1,
        }
    }
}

/// What the call asks for, found in the deck.
enum Asked {
    /// Slides, layouts or masters.
    Sheets(Vec<Listed>),
    /// A slide's speaker notes.
    Notes(u32),
    /// A shape, by the target that names it, with the steps after it (`cell1,0`).
    Shape(Found, String, Option<String>),
}

/// A part's shapes and links, read once however many targets are on it.
struct Read {
    shapes: Shapes,
    links: Relationships,
}

/// `write`: the texts of the slides or targets asked for.
///
/// # Errors
/// A target or slide the deck does not have; a cursor no page gave.
pub(super) fn write(args: &ReadSlides, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let deck = call.deck;
    let named = args.targets.as_deref().filter(|targets| !targets.is_empty());
    let mut of = String::new();
    let at = |i: usize| format!("targets[{i}]");
    let mut asked = Vec::new();
    if let Some(named) = named {
        for (i, target) in named.iter().enumerate() {
            asked.push(Asked::of(deck, target, &at(i)).map_err(|e| e.at(at(i)))?);
        }
    } else {
        let every = || (1..=deck.slides().len()).map(|n| IntOrStr::Int(i64::try_from(n).unwrap_or(i64::MAX)));
        let slides = args.slides.clone().unwrap_or_else(|| every().collect());
        let chosen = targets(deck, &slides)?;
        of = format!(" of slide(s) {}", span(&chosen));
        asked.push(Asked::Sheets(listed(deck, &chosen)?));
    }
    let mut read: HashMap<String, Read> = HashMap::new();
    for part in asked.iter().flat_map(Asked::parts) {
        if !read.contains_key(part) {
            let shapes = Shapes::of(deck, part).map_err(|e| read_error(ReadError::Deck(e)))?;
            let links = links(deck, part)?;
            read.insert(part.to_owned(), Read { shapes, links });
        }
    }
    let on = read
        .iter()
        .map(|(part, read)| (part.as_str(), (read.shapes.shapes(), &read.links)));
    let on: HashMap<&str, On<'_>> = on.collect();
    let mut texts = Texts::default();
    for (i, asked) in asked.iter().enumerate() {
        match asked {
            Asked::Sheets(sheets) => {
                for sheet in sheets {
                    let Some((shapes, links)) = on.get(sheet.part.as_str()) else {
                        continue;
                    };
                    for shape in shapes {
                        texts.shape(shape, &sheet.prefix, Cells::All, false, links);
                    }
                }
            }
            Asked::Notes(slide) => texts.notes(deck, *slide)?,
            Asked::Shape(found, target, step) => {
                let Some(on) = on.get(found.part.as_str()) else {
                    continue;
                };
                let target = (target.as_str(), step.as_deref());
                texts.target(deck, on, found, target).map_err(|e| e.at(at(i)))?;
            }
        }
    }
    let mut done = texts.reply(args, call)?;
    done.summary = format!("{} text(s){of} as ppt_set_text takes them", texts.items.len());
    if named.is_some() && args.slides.is_some() {
        done.warnings
            .push("slides ignored: targets says which texts".to_owned());
    }
    Ok(done)
}

/// A part's shapes, in order, and its links.
type On<'r> = (Vec<Shape<'r>>, &'r Relationships);

impl Asked {
    /// What `target` names: a slide, a slide's notes, or a shape with the steps after it.
    fn of(deck: &Deck, target: &str, field: &str) -> Result<Asked, ToolError> {
        let (head, step) = target.split_once('/').map_or((target, None), |(h, s)| (h, Some(s)));
        let sheet = head.starts_with("s:") || head.starts_with(|c: char| matches!(c, 'L' | 'M') || c.is_ascii_digit());
        if step.is_none() && sheet && !head.contains('.') {
            let chosen = targets(deck, &[IntOrStr::Str(head.to_owned())])?;
            return Ok(Asked::Sheets(listed(deck, &chosen)?));
        }
        if step == Some("notes") {
            let slide = head.strip_prefix("s:").unwrap_or(head);
            return Ok(Asked::Notes(notes_slide(deck, slide, target, field)?));
        }
        let found = resolve_shape_of(deck, head, target, field)?;
        Ok(Asked::Shape(found, target.to_owned(), step.map(str::to_owned)))
    }

    /// The parts it is on; notes are read by themselves.
    fn parts(&self) -> Vec<&str> {
        match self {
            Asked::Sheets(sheets) => sheets.iter().map(|sheet| sheet.part.as_str()).collect(),
            Asked::Notes(_) => Vec::new(),
            Asked::Shape(found, ..) => vec![found.part.as_str()],
        }
    }
}

impl Texts {
    /// The texts of the shape `found` (a group's members'), its table's, or of the cell or column
    /// that the step of `target` names.
    fn target(
        &mut self,
        deck: &Deck,
        (shapes, links): &On<'_>,
        found: &Found,
        (target, step): (&str, Option<&str>),
    ) -> Result<(), ToolError> {
        let own = shapes.iter().find(|s| s.local.as_deref() == Some(found.local.as_str()));
        let Some(own) = own else { return Ok(()) };
        let wanted = match (step, cells::table_of(own.element)) {
            (None, _) => Cells::All,
            (Some(step), Some(table)) => {
                let column = step.strip_prefix("col").and_then(|c| c.parse().ok());
                match (cells::cell_step(step), column) {
                    (Some(cell), _) => {
                        if cells::missing("", &cells::grid(table), cell).is_some() {
                            // (refused in the words of every tool that takes a cell)
                            found.cell(deck, target, cell, "targets")?;
                        }
                        Cells::One(cell)
                    }
                    (None, Some(column)) if column < cells::columns(table) => Cells::Column(column),
                    _ => return Err(no_step(deck, found, target, true)),
                }
            }
            (Some(_), None) => return Err(no_step(deck, found, target, false)),
        };
        let prefix = found.sheet.to_string();
        if own.kind() != "grpSp" {
            self.shape(own, &prefix, wanted, true, links);
            return Ok(());
        }
        for member in shapes.iter().filter(|s| s.path.starts_with(&own.path)) {
            self.shape(member, &prefix, wanted, false, links);
        }
        Ok(())
    }

    /// `shape`'s text, or its table's cells'; `named`: asked for by its own address, so also a
    /// footer's or an empty shape's.
    fn shape(&mut self, shape: &Shape<'_>, prefix: &str, wanted: Cells, named: bool, links: &Relationships) {
        let Some(local_id) = shape.local.as_deref() else { return };
        let address = format!("{prefix}.{local_id}");
        let kind = shape.placeholder_type();
        match shape.kind() {
            "sp" if !named && kind.is_some_and(|kind| HEADER_FOOTER.contains(&kind)) => {}
            "sp" => {
                let waits = shape.placeholder.is_some() && kind.is_none_or(|kind| FOR_WORDS.contains(&kind));
                self.text(address, child(shape.element, "txBody"), named || waits, links);
            }
            "graphicFrame" => {
                if let Some(table) = cells::table_of(shape.element) {
                    self.cells(&address, table, wanted, links);
                    return;
                }
                let data = child(shape.element, "graphic").and_then(|g| child(g, "graphicData"));
                let uri = data.and_then(|d| attr(d, "uri")).unwrap_or_default();
                if uri.contains("/chart") {
                    self.put_elsewhere(address, "a chart: edit_chart");
                } else if uri.contains("/diagram") {
                    self.put_elsewhere(address, "a SmartArt: edit_smartart");
                } else if named {
                    self.put_elsewhere(address, "an object: no text a tool writes");
                }
            }
            "pic" if named => self.put_elsewhere(address, "a picture: no text"),
            "cxnSp" if named => self.put_elsewhere(address, "a connector: no text"),
            _ => {}
        }
    }

    /// The cells of `table` that `wanted` has, but those another is merged over.
    fn cells(&mut self, address: &str, table: &Element, wanted: Cells, links: &Relationships) {
        let covered = |cell: &Element| {
            let is = |name: &str| matches!(attr(cell, name), Some("1" | "true"));
            is("hMerge") || is("vMerge")
        };
        for (r, row) in elements(table).filter(|e| local(e) == "tr").enumerate() {
            for (c, cell) in elements(row).filter(|e| local(e) == "tc").enumerate() {
                if wanted.has((r, c)) && !covered(cell) {
                    self.text(format!("{address}/cell{r},{c}"), child(cell, "txBody"), true, links);
                }
            }
        }
    }

    fn notes(&mut self, deck: &Deck, slide: u32) -> Result<(), ToolError> {
        let failed = |e: ooxml_opc::OpcError| ToolError::internal(e.to_string(), "ppt_read_slides");
        let address = format!("{slide}/notes");
        let part = deck
            .slide(slide)
            .and_then(|slide| notes::notes_part(deck.package(), &slide.part));
        let Some(part) = part else {
            self.text(address, None, true, &Relationships::default());
            return Ok(());
        };
        let tree = deck.package().tree(&part).map_err(failed)?;
        let shape = tree
            .as_ref()
            .and_then(|tree| shape_at(tree.root(), &notes::body_path(tree.root())?));
        self.text(
            address,
            shape.and_then(|s| child(s, "txBody")),
            true,
            &links(deck, &part)?,
        );
        Ok(())
    }

    /// The text at `address`, once; one without words among the empty places where it is `waited` for.
    fn text(&mut self, address: String, body: Option<&Element>, waited: bool, links: &Relationships) {
        let said = body.map(|body| Said::of(body, links)).unwrap_or_default();
        if !said.shows() && said.has_equation() {
            self.put_elsewhere(address, "an equation: no tool writes it");
        } else if (said.shows() || waited) && self.seen.insert(address.clone()) {
            if said.shows() {
                self.items.push((address, said));
            } else {
                self.empty.push(address);
            }
        }
    }

    fn put_elsewhere(&mut self, address: String, what: &'static str) {
        if self.seen.insert(address.clone()) {
            self.elsewhere.push((address, what));
        }
    }

    /// The page of the texts `args`' cursor names, each with the names it uses.
    fn reply(&self, args: &ReadSlides, call: &DeckCall<'_>) -> Result<Done, ToolError> {
        let mut arguments = call.arguments.clone();
        arguments.shift_remove("cursor");
        let first = TryCall {
            tool: "ppt_read_slides".into(),
            arguments,
            fill: Vec::new(),
        };
        let start = offset(args.cursor.as_deref(), &first)?;
        if start > 0 && start >= self.items.len() {
            return Err(past_end(args.cursor.as_deref(), &first));
        }
        let names = Names::of(self.items.iter().flat_map(|(_, said)| &said.lines));
        let mut data = Map::new();
        if start == 0 {
            put_listed(&mut data, "empty", &self.empty, |all| {
                all.iter().cloned().map(Value::from).collect()
            });
            let by_address = |all: &[(String, &'static str)]| -> Value {
                all.iter()
                    .map(|(at, what)| (at.clone(), Value::from(*what)))
                    .collect::<Map<_, _>>()
                    .into()
            };
            put_listed(&mut data, "elsewhere", &self.elsewhere, by_address);
        }
        let room = call.limits.result_chars.saturating_sub(MARGIN);
        let mut length = length(&Value::Object(data.clone()));
        let (mut styles, mut items, mut kept) = (Map::new(), Vec::new(), Map::new());
        for (address, said) in self.items.iter().skip(start) {
            let mut used = Vec::new();
            let item = names.item(address, said, &mut used);
            let also = said.kept();
            let new = used.into_iter().filter(|name| !styles.contains_key(name));
            let new: Map<String, Value> = new
                .filter_map(|name| Some((name.clone(), names.format(&name)?)))
                .collect();
            length += self::length(&item) + self::length(&Value::Object(new.clone()));
            if !also.is_empty() {
                length += address.len() + self::length(&Value::from(also.clone()));
            }
            if !items.is_empty() && length > room {
                break;
            }
            styles.extend(new);
            items.push(item);
            if !also.is_empty() {
                kept.insert(address.clone(), Value::from(also));
            }
        }
        let end = start + items.len();
        let mut out = Map::new();
        if !styles.is_empty() {
            out.insert("styles".into(), Value::Object(styles));
        }
        out.insert("items".into(), Value::Array(items));
        if !kept.is_empty() {
            out.insert("kept".into(), Value::Object(kept));
        }
        out.extend(data);
        let mut done = Done::new(String::new());
        done.data = Some(Value::Object(out).into());
        done.total = u64::try_from(self.items.len()).ok();
        done.next_cursor = (end < self.items.len()).then(|| format!("c{end}"));
        Ok(done)
    }
}

/// `all` under `key` where there are any, at most [`LISTED`] of them, the rest counted.
fn put_listed<T>(data: &mut Map<String, Value>, key: &str, all: &[T], said: impl Fn(&[T]) -> Value) {
    if all.is_empty() {
        return;
    }
    data.insert(key.into(), said(all.get(..LISTED).unwrap_or(all)));
    if all.len() > LISTED {
        data.insert(format!("{key}_left_out"), Value::from(all.len() - LISTED));
    }
}

fn length(value: &Value) -> usize {
    serde_json::to_string(value).map_or(0, |text| text.chars().count())
}

/// The relationships of `part`.
fn links(deck: &Deck, part: &str) -> Result<Relationships, ToolError> {
    let read = deck.package().relationships(part);
    read.map_err(|e| ToolError::internal(e.to_string(), "ppt_read_slides"))
}

/// The refusal of a step `target` names that `found` does not have.
fn no_step(deck: &Deck, found: &Found, target: &str, table: bool) -> ToolError {
    let address = text_address(found, None);
    let (message, options) = if table {
        (
            format!("of a table, name a cell ({address}/cell0,0), a column ({address}/col0) or {address} alone"),
            vec![address.clone(), format!("{address}/cell0,0"), format!("{address}/col0")],
        )
    } else {
        let options = shape_options(deck, &found.part, &found.sheet.to_string());
        (
            "write gives the whole text: name the shape alone".to_owned(),
            [vec![address.clone()], options].concat(),
        )
    };
    let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::one(Value::from(address.as_str())));
    ToolError::refusal(
        Refusal::InvalidArguments,
        format!("{}: {message}", repr_str(target)),
        way_out,
    )
}

/// The formats a reply names, each with its name.
struct Names(Vec<(Format, String)>);

/// The format of a paragraph that is one run of words, with its own.
fn whole(line: &Line) -> Option<Format> {
    match line.pieces.as_slice() {
        [one] if one.format.symbol.is_none() => Some(over(&one.format, &line.format)),
        _ => None,
    }
}

impl Names {
    /// The formats of `lines` that are shorter named: `a`, `b`, `c` in the order they come. (A name
    /// that says something, `bold13`, made a page of 24 cells 12% longer.)
    fn of<'l>(lines: impl Iterator<Item = &'l Line>) -> Names {
        let mut used: Vec<(Format, usize)> = Vec::new();
        let mut count = |format: Format| match used.iter_mut().find(|(known, _)| *known == format) {
            Some((_, times)) => *times += 1,
            None => used.push((format, 1)),
        };
        for line in lines {
            match whole(line) {
                Some(format) => count(format),
                None => {
                    line.pieces.iter().for_each(|piece| count(piece.format.clone()));
                    count(line.format.clone());
                }
            }
        }
        let shorter = |(format, times): &(Format, usize)| {
            // `"size":13,"bold":true` each time, or `"style":"a"` each time and `"a":{...},` once
            let own = length(&Value::Object(fields(format))).saturating_sub(2);
            times * own > times * r#""style":"a""#.len() + own + r#""a":{},"#.len()
        };
        let named = used.into_iter().filter(shorter).enumerate();
        Names(named.map(|(n, (format, _))| (format, letter(n))).collect())
    }

    fn name(&self, format: &Format, used: &mut Vec<String>) -> Option<Value> {
        let (_, name) = self.0.iter().find(|(known, _)| known == format)?;
        used.push(name.clone());
        Some(Value::from(name.as_str()))
    }

    /// What the format `name` states.
    fn format(&self, name: &str) -> Option<Value> {
        let (format, _) = self.0.iter().find(|(_, known)| known == name)?;
        Some(Value::Object(fields(format)))
    }

    /// `said` as `ppt_set_text`'s item for `address`; the names it takes put in `used`.
    fn item(&self, address: &str, said: &Said, used: &mut Vec<String>) -> Value {
        let mut out = Map::new();
        out.insert("target".into(), Value::from(address));
        if let Some(text) = said.plain() {
            out.insert("text".into(), Value::from(text));
        } else {
            let paragraphs = said.lines.iter().map(|line| self.paragraph(line, used)).collect();
            out.insert("paragraphs".into(), Value::Array(paragraphs));
        }
        Value::Object(out)
    }

    fn paragraph(&self, line: &Line, used: &mut Vec<String>) -> Value {
        let mut out = Map::new();
        if let (Some(format), [one]) = (whole(line), line.pieces.as_slice()) {
            let name = self.name(&format, used);
            // (a run's own formats have no place on a paragraph)
            if name.is_some() || one.format == Format::default() {
                let own = if name.is_none() {
                    fields(&line.format)
                } else {
                    Map::new()
                };
                out.extend(name.map(|name| ("style".to_owned(), name)));
                out.insert("text".into(), Value::from(one.text.as_str()));
                out.extend(own);
                return Value::Object(out);
            }
        }
        let name = self.name(&line.format, used);
        let own = if name.is_none() {
            fields(&line.format)
        } else {
            Map::new()
        };
        out.extend(name.map(|name| ("style".to_owned(), name)));
        let runs = line.pieces.iter().flat_map(|piece| self.runs(piece, used)).collect();
        out.insert("runs".into(), Value::Array(runs));
        out.extend(own);
        Value::Object(out)
    }

    /// `piece` as a run; a symbol there more often than a run may repeat it, as more than one.
    fn runs(&self, piece: &Piece, used: &mut Vec<String>) -> Vec<Value> {
        let name = self.name(&piece.format, used);
        let own = if name.is_none() {
            fields(&piece.format)
        } else {
            Map::new()
        };
        let run = |text: Option<&str>, times: usize| {
            let mut out = Map::new();
            out.extend(name.clone().map(|name| ("style".to_owned(), name)));
            out.extend(text.map(|text| ("text".to_owned(), Value::from(text))));
            out.extend(own.clone());
            if times > 1 {
                out.insert("repeat".into(), Value::from(times));
            }
            Value::Object(out)
        };
        if piece.format.symbol.is_none() {
            return vec![run(Some(&piece.text), 1)];
        }
        let all = piece.text.chars().count();
        (0..all)
            .step_by(REPEAT)
            .map(|from| run(None, REPEAT.min(all - from)))
            .collect()
    }
}

/// `a` to `z`, then `a2` to `z2`.
fn letter(n: usize) -> String {
    let letter = char::from(b"abcdefghijklmnopqrstuvwxyz".get(n % 26).copied().unwrap_or(b'a'));
    match n / 26 {
        0 => letter.to_string(),
        round => format!("{letter}{}", round + 1),
    }
}

/// What `format` states, by the names of the arguments.
fn fields(format: &Format) -> Map<String, Value> {
    let text = |value: &Option<String>| value.as_deref().map(Value::from);
    let align = format.align.map(|align| match align {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
        Align::Justify => "justify",
    });
    let bullet = format.bullet.map(|bullet| match bullet {
        Bullet::None => "none",
        Bullet::Bullet => "bullet",
        Bullet::Number => "number",
    });
    let all = [
        ("symbol", text(&format.symbol)),
        ("bold", format.bold.map(Value::from)),
        ("italic", format.italic.map(Value::from)),
        ("underline", format.underline.map(Value::from)),
        ("size", format.size.map(number)),
        ("font", text(&format.font)),
        ("color", text(&format.color)),
        ("hyperlink", text(&format.hyperlink)),
        ("align", align.map(Value::from)),
        ("bullet", bullet.map(Value::from)),
        ("level", format.level.map(Value::from)),
        ("space_before", format.space_before.map(number)),
        ("space_after", format.space_after.map(number)),
        ("line_spacing", format.line_spacing.map(number)),
    ];
    let stated = all
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?)));
    stated.collect()
}
