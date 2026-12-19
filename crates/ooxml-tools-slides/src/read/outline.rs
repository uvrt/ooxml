//! Owns: a deck's slides as the compact Markdown reading view pptx-agent 0.1.27's
//! `to_outline` writes ([`outline`]): per slide a comment with its id, whether it is hidden
//! and its layout; its title as the heading; each shape's text, picture, table, chart or
//! SmartArt as a block under a comment with its address (a group's blocks between its
//! comments); and its speaker notes after `Notes:`. The same writer writes a slide as the
//! deck stream converts it ([`Mode::Convert`], [`converted`]): no id comments, a label line,
//! titled picture markers, embedded objects, and the records of what it shows.
//!
//! A paragraph is a list item by the bullet the slides resolver gives it (a character or
//! picture: a bullet; an automatic number: a number, from its first number).
//!
//! Must not: change the deck, or stamp an id.

use crate::read::markdown::{
    comment, destination, escape, inline_markdown, text_block, Inline, ListKind, Mark, Marks, Paragraph, NOTES_MARKER,
};
use crate::read::sheet::{Member, Shape, Sheet};
use crate::read::stream::{Embedded, Picture};
use ooxml_base::pystr::{py_flat, py_int};
use ooxml_chart::data::{chart_data, is_dot};
use ooxml_drawingml::diagram::diagram_nodes;
use ooxml_drawingml::drawable::Bullet;
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_fonts::OfficeTables;
use ooxml_opc::Package;
use ooxml_slides::{Deck, SlideEntry, SlidesError};
use ooxml_slides_layout::resolve::Kind;
use ooxml_slides_layout::SheetContext;
use ooxml_xml::view::{attr, child, children, elements, local, text};
use ooxml_xml::Element;
use std::sync::Arc;

const TITLE_TYPES: [&str; 2] = ["title", "ctrTitle"];
/// Typefaces read back as inline code.
const MONOSPACE: [&str; 18] = [
    "consolas",
    "courier new",
    "courier",
    "menlo",
    "monaco",
    "source code pro",
    "cascadia code",
    "cascadia mono",
    "lucida console",
    "sf mono",
    "roboto mono",
    "dejavu sans mono",
    "fira code",
    "fira mono",
    "jetbrains mono",
    "ibm plex mono",
    "andale mono",
    "noto sans mono",
];
pub(crate) const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The namespace of `asvg:svgBlip` (a deck naming another holds no SVG PowerPoint reads).
const ASVG: &str = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";
const SVG_BLIP_URI: &str = "{96DAC541-7B7A-43D3-8B79-37D633B846F1}";

/// Why a read (an outline, compact rows) could not be made.
#[derive(Debug)]
pub(crate) enum ReadError {
    /// A part the deck lists could not be read.
    Deck(SlidesError),
    /// A chart's part is missing: the chart's address.
    MissingChart(String),
}

impl From<SlidesError> for ReadError {
    fn from(error: SlidesError) -> Self {
        ReadError::Deck(error)
    }
}

/// How slides are written: as the outline (pptx-agent 0.1's `to_outline`, with its id
/// comments), or as the deck stream writes them ([`crate::read::stream`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The outline.
    Outline,
    /// The conversion: no id comments; each slide after a label line `Slide 3` (`Slide 3
    /// (hidden)`), its title the heading where it has one; an empty placeholder left out;
    /// a picture's marker with its title (the shape's name); an embedded object as a link
    /// to its part (`[Embedded object: Excel.Sheet.12](ppt/embeddings/x.xlsx)`), which the
    /// outline leaves out; the notes after `Notes:` alone.
    Convert,
}

/// A picture or an embedded object a converted slide shows, its marker on one line.
#[derive(Debug, Clone)]
pub(crate) enum Found {
    Picture(Picture),
    Embedded(Embedded),
}

/// One slide as written: its lines, ending in a blank one where it has any content; what
/// it shows of pictures and embedded objects (each with its slide's title as plain text),
/// each with the line of its marker.
pub(crate) struct Written {
    pub lines: Vec<String>,
    pub found: Vec<(usize, Found)>,
}

/// The outline of `slides` (slide entries of `deck`), ending in one newline; empty for none.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn outline(deck: &Deck, office: &Arc<OfficeTables>, slides: &[&SlideEntry]) -> Result<String, ReadError> {
    let layouts = deck.layouts()?;
    let mut out: Vec<String> = Vec::new();
    for entry in slides {
        let name = entry
            .layout
            .as_ref()
            .and_then(|part| layouts.iter().find(|l| &l.part == part))
            .map(|l| l.name.as_str());
        out.extend(slide(deck, office, entry, (Mode::Outline, 0), name)?.lines);
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    Ok(if out.is_empty() {
        String::new()
    } else {
        out.join("\n") + "\n"
    })
}

/// Slide `entry`, number `number` (from 1), as the conversion writes it ([`Mode::Convert`]).
///
/// # Errors
/// The package's error for a part it cannot read; a chart whose part is missing.
pub(crate) fn converted(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    entry: &SlideEntry,
    number: usize,
) -> Result<Written, ReadError> {
    slide(deck, office, entry, (Mode::Convert, number), None)
}

/// Where a slide's text is read: the deck, its part and its key (`256`).
struct On<'d> {
    deck: &'d Deck,
    part: &'d str,
    key: String,
    /// The slide's resolver: each paragraph's bullet.
    resolver: Option<SheetContext<'d>>,
    mode: Mode,
}

/// The most characters of a record's heading.
const HEADING_CHARS: usize = 1_000;

fn slide(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    entry: &SlideEntry,
    (mode, number): (Mode, usize),
    layout: Option<&str>,
) -> Result<Written, ReadError> {
    let sheet = Sheet::of(deck, &entry.part)?;
    let on = On {
        deck,
        part: &entry.part,
        key: entry.id.to_string(),
        resolver: SheetContext::new(deck, office, &entry.part)?,
        mode,
    };
    let hidden = sheet
        .root()
        .and_then(|r| attr(r, "show"))
        .is_some_and(|v| v == "0" || v == "false");
    let mut lines = match mode {
        Mode::Outline => {
            let mut words = vec![format!("s:{}", entry.id)];
            if hidden {
                words.push("hidden".into());
            }
            if let Some(name) = layout {
                words.push(format!("layout: {name}"));
            }
            vec![comment(&words.join(" "))]
        }
        Mode::Convert => {
            let label = format!("Slide {number}{}", if hidden { " (hidden)" } else { "" });
            vec![label, String::new()]
        }
    };
    let top = sheet.members();
    let title = first_title(&top);
    let mut heading = "#".to_owned();
    let mut plain = None;
    if let Some(title) = title {
        let joined = joined(&paragraph_items(&on, title.element));
        plain = Some(plain_text(&joined));
        let mut text = inline_markdown(&joined, false, false, true);
        if text.ends_with('#') {
            text.pop();
            text.push_str("\\#");
        }
        heading = format!("# {text}")
            .trim_end_matches(ooxml_base::pystr::py_space)
            .to_owned();
        if mode == Mode::Outline {
            heading.push(' ');
            heading.push_str(&comment(&id(&on, title)));
        }
    }
    if mode == Mode::Outline || title.is_some() {
        lines.push(heading);
        lines.push(String::new());
    }
    let mut found = Vec::new();
    blocks(&on, &top, title, &mut lines, &mut found)?;
    let notes = notes_block(deck, office, entry)?;
    if !notes.is_empty() {
        if mode == Mode::Outline {
            lines.push(comment(&format!("{}/notes", entry.id)));
        }
        lines.push(NOTES_MARKER.into());
        lines.push(String::new());
        lines.extend(notes);
        lines.push(String::new());
    }
    let heading = plain.filter(|t| !t.is_empty());
    for (_, record) in &mut found {
        match record {
            Found::Picture(p) => p.heading.clone_from(&heading),
            Found::Embedded(e) => e.heading.clone_from(&heading),
        }
    }
    Ok(Written { lines, found })
}

/// Inline items as plain text on one line (a break a space), white space collapsed, at most
/// [`HEADING_CHARS`] characters.
fn plain_text(items: &[Inline]) -> String {
    let mut text = String::new();
    for item in items {
        match item {
            Inline::Text(t, ..) => text.push_str(t),
            Inline::Br => text.push(' '),
            Inline::Html(_) | Inline::Img(..) => {}
        }
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").chars().take(HEADING_CHARS).collect()
}

/// The first shape (not a group) that is a title placeholder, depth first.
fn first_title<'a, 't>(members: &'a [Member<'t>]) -> Option<&'a Shape<'t>> {
    for member in members {
        if member.shape.kind() == "grpSp" {
            if let Some(found) = first_title(&member.members) {
                return Some(found);
            }
        } else if member.shape.kind() == "sp"
            && member.shape.placeholder.is_some()
            && member
                .shape
                .placeholder_type()
                .is_some_and(|t| TITLE_TYPES.contains(&t))
        {
            return Some(&member.shape);
        }
    }
    None
}

fn id(on: &On<'_>, shape: &Shape<'_>) -> String {
    format!("{}.{}", on.key, shape.local.as_deref().unwrap_or_default())
}

/// The blocks of `members` and of their groups' members, each shape once, written to `out`;
/// in the outline a group showing any block marked around them. What a converted block
/// shows goes to `found`, with its marker's line in `out`.
/// `title` is the shape read as the heading: this very shape of the read (one per place),
/// never its element, which may be one node with an equal shape's (the parser shares equal
/// small subtrees).
fn blocks(
    on: &On<'_>,
    members: &[Member<'_>],
    title: Option<&Shape<'_>>,
    out: &mut Vec<String>,
    found: &mut Vec<(usize, Found)>,
) -> Result<(), ReadError> {
    let outline = on.mode == Mode::Outline;
    for member in members {
        let shape = &member.shape;
        if title.is_some_and(|t| std::ptr::eq(t, shape)) {
            continue;
        }
        if shape.kind() == "grpSp" {
            let start = out.len();
            if outline {
                out.push(comment(&group_label(on, shape)));
            }
            let inner = out.len();
            blocks(on, &member.members, title, out, found)?;
            if out.len() == inner {
                out.truncate(start);
            } else if outline {
                out.push(comment(&format!("/{}", id(on, shape))));
                out.push(String::new());
            }
            continue;
        }
        let Some(block) = shape_block(on, shape)? else {
            continue;
        };
        if outline {
            out.push(comment(&block.label));
        } else if block.lines.is_empty() {
            continue;
        }
        if let Some(record) = block.found {
            found.push((out.len(), record));
        }
        out.extend(block.lines);
        out.push(String::new());
    }
    Ok(())
}

/// `256.5 group "Agenda item 1"`.
fn group_label(on: &On<'_>, group: &Shape<'_>) -> String {
    let name = non_visual(group.element)
        .and_then(|c| attr(c, "name"))
        .unwrap_or_default();
    if name.is_empty() {
        return format!("{} group", id(on, group));
    }
    format!(
        "{} group \"{}\"",
        id(on, group),
        name.replace('\\', "\\\\").replace('"', "\\\"")
    )
}

/// A shape's `p:cNvPr`.
fn non_visual(element: &Element) -> Option<&Element> {
    elements(element)
        .find(|e| local(e).starts_with("nv"))
        .and_then(|nv| child(nv, "cNvPr"))
}

/// `ph: obj 1`.
fn placeholder_label(shape: &Shape<'_>) -> Option<String> {
    let ph = shape.placeholder?;
    let kind = attr(ph, "type").unwrap_or("obj");
    Some(match attr(ph, "idx").and_then(py_int) {
        Some(idx) => format!("ph: {kind} {idx}"),
        None => format!("ph: {kind}"),
    })
}

/// A shape's block: its comment label (the outline's), its lines, and what it shows.
struct Block {
    label: String,
    lines: Vec<String>,
    found: Option<Found>,
}

impl Block {
    fn of(words: &[String], lines: Vec<String>) -> Option<Block> {
        Some(Block {
            label: words.join(" "),
            lines,
            found: None,
        })
    }
}

/// A shape's block, `None` for a shape the outline leaves out.
fn shape_block(on: &On<'_>, shape: &Shape<'_>) -> Result<Option<Block>, ReadError> {
    let mut words = vec![id(on, shape)];
    let placeholder = placeholder_label(shape);
    match shape.kind() {
        "sp" => {
            let lines = match child(shape.element, "txBody") {
                Some(body) => text_block(&paragraphs(
                    on.deck.package(),
                    on.part,
                    body,
                    &kinds(on.resolver.as_ref(), &shape.path),
                )),
                None => Vec::new(),
            };
            if lines.is_empty() {
                let Some(placeholder) = placeholder else {
                    return Ok(None);
                };
                words.push(placeholder);
                words.push("empty".into());
                return Ok(Block::of(&words, Vec::new()));
            }
            words.extend(placeholder);
            Ok(Block::of(&words, lines))
        }
        "pic" => {
            words.push("picture".into());
            if vector(on, shape) {
                words.push("svg".into());
            }
            words.extend(placeholder);
            let (line, record) = picture(on, shape);
            let mut block = Block::of(&words, vec![line]);
            if let Some(block) = block.as_mut().filter(|_| on.mode == Mode::Convert) {
                block.found = Some(Found::Picture(record));
            }
            Ok(block)
        }
        "graphicFrame" => {
            let data = child(shape.element, "graphic").and_then(|g| child(g, "graphicData"));
            if let Some(table) = data.and_then(|d| child(d, "tbl")) {
                words.push("table".into());
                words.extend(placeholder);
                return Ok(Block::of(&words, table_lines(on, table)));
            }
            if let Some(chart) = data.and_then(|d| child(d, "chart")) {
                words.push("chart".into());
                let summary = chart_summary(on, chart)?.ok_or_else(|| ReadError::MissingChart(id(on, shape)))?;
                return Ok(Block::of(&words, vec![summary]));
            }
            if let Some(ids) = data.and_then(|d| child(d, "relIds")) {
                words.push("smartart".into());
                return Ok(Block::of(&words, smartart(on, ids)?));
            }
            let object = data.and_then(|d| first_descendant(d, "oleObj"));
            if let Some(object) = object.filter(|_| on.mode == Mode::Convert) {
                let (line, record) = embedded(on, object);
                return Ok(Some(Block {
                    label: String::new(),
                    lines: vec![line],
                    found: Some(Found::Embedded(record)),
                }));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// The internal part relationship `id` of `part` targets.
pub(crate) fn related(package: &Package, part: &str, id: Option<&str>) -> Option<String> {
    let id = id?;
    let rels = package.relationships(part).ok()?;
    let rel = rels.get(id)?;
    (!rel.external).then(|| rel.target_part.clone()).flatten()
}

fn blip<'t>(shape: &Shape<'t>) -> Option<&'t Element> {
    child(shape.element, "blipFill").and_then(|f| child(f, "blip"))
}

/// Whether a picture shows an SVG whose part is there.
fn vector(on: &On<'_>, shape: &Shape<'_>) -> bool {
    shows_svg(on.deck, on.part, shape)
}

/// Whether a picture of `part` shows an SVG whose part is there: an `asvg:svgBlip` in its
/// blip's extension, in the namespace PowerPoint reads.
pub(crate) fn shows_svg(deck: &Deck, part: &str, shape: &Shape<'_>) -> bool {
    let Some(blip) = blip(shape) else {
        return false;
    };
    let svg = child(blip, "extLst")
        .into_iter()
        .flat_map(elements)
        .filter(|e| attr(e, "uri") == Some(SVG_BLIP_URI))
        .find_map(|e| e.child_elements().find(|c| c.name().is(Some(ASVG), "svgBlip")));
    svg.and_then(|s| related(deck.package(), part, s.attribute(Some(REL), "embed")))
        .is_some_and(|found| deck.package().has_part(&found))
}

/// EMU in a pixel at 96 dpi.
const EMU_PER_PX: i64 = 9_525;

/// Where relationship `id` of the slide leads: an internal part's name, else the external
/// target as written (never fetched), and whether it is external; empty where it names none.
fn target_of(on: &On<'_>, id: Option<&str>) -> (String, bool) {
    if let Some(part) = related(on.deck.package(), on.part, id) {
        return (part, false);
    }
    let rels = on.deck.package().relationships(on.part).ok();
    let rel = id.and_then(|id| rels.as_ref()?.get(id).cloned());
    rel.map_or((String::new(), false), |r| (r.target.clone(), r.external))
}

/// `![alt](source)`, with its title (the shape's name) in the conversion; its record.
fn picture(on: &On<'_>, shape: &Shape<'_>) -> (String, Picture) {
    let names = child(shape.element, "nvPicPr").and_then(|n| child(n, "cNvPr"));
    let alt = names.and_then(|c| attr(c, "descr")).unwrap_or_default();
    let blip = blip(shape);
    let embed = blip.and_then(|b| b.attribute(Some(REL), "embed"));
    let mut source = related(on.deck.package(), on.part, embed).unwrap_or_default();
    let (mut rel_id, mut external) = (embed.filter(|_| !source.is_empty()), false);
    if source.is_empty() {
        let link = blip.and_then(|b| b.attribute(Some(REL), "link")).unwrap_or_default();
        source = on
            .deck
            .package()
            .relationships(on.part)
            .ok()
            .and_then(|rels| rels.get(link).map(|r| r.target.clone()))
            .unwrap_or_default();
        if !source.is_empty() {
            (rel_id, external) = (Some(link), target_of(on, Some(link)).1);
        }
    }
    let title = names.and_then(|c| attr(c, "name")).filter(|n| !n.is_empty());
    let shown = match title.filter(|_| on.mode == Mode::Convert) {
        Some(title) => format!(" \"{}\"", title.replace('\\', "\\\\").replace('"', "\\\"")),
        None => String::new(),
    };
    let line = format!("![{}]({}{shown})", escape(&py_flat(alt), false), destination(&source));
    let size = child(shape.element, "spPr")
        .and_then(|p| child(p, "xfrm"))
        .and_then(|x| child(x, "ext"))
        .and_then(|e| Some((attr(e, "cx")?.parse::<i64>().ok()?, attr(e, "cy")?.parse::<i64>().ok()?)));
    let record = Picture {
        ordinal: 0,
        offset: None,
        target: source,
        rel_id: rel_id.map(str::to_owned),
        source_part: on.part.to_owned(),
        alt: alt.to_owned(),
        title: title.map(str::to_owned),
        size_emu: size,
        size_px: size.map(|(cx, cy)| ((cx + EMU_PER_PX / 2) / EMU_PER_PX, (cy + EMU_PER_PX / 2) / EMU_PER_PX)),
        external,
        slide: 0,
        heading: None,
    };
    (line, record)
}

/// `[Embedded object: Excel.Sheet.12](ppt/embeddings/x.xlsx)`, and its record.
fn embedded(on: &On<'_>, object: &Element) -> (String, Embedded) {
    let prog_id = attr(object, "progId").unwrap_or_default();
    let rel_id = object.attribute(Some(REL), "id");
    let (target, external) = target_of(on, rel_id);
    let line = format!(
        "[Embedded object: {}]({})",
        escape(&py_flat(prog_id), false),
        destination(&target)
    );
    let record = Embedded {
        ordinal: 0,
        offset: None,
        prog_id: prog_id.to_owned(),
        target,
        rel_id: rel_id.map(str::to_owned),
        source_part: on.part.to_owned(),
        external,
        slide: 0,
        heading: None,
    };
    (line, record)
}

/// A table as a GFM table: merged cells empty, a break as `<br>`.
fn table_lines(on: &On<'_>, table: &Element) -> Vec<String> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for row in children(table, "tr") {
        let mut cells = Vec::new();
        for cell in children(row, "tc") {
            let merged = |name| matches!(attr(cell, name), Some("1" | "true"));
            let body = child(cell, "txBody");
            match body {
                Some(body) if !merged("hMerge") && !merged("vMerge") => {
                    let items: Vec<Vec<Inline>> = paragraphs(on.deck.package(), on.part, body, &[])
                        .into_iter()
                        .map(|p| p.inline)
                        .collect();
                    cells.push(inline_markdown(&joined(&items), false, true, false));
                }
                _ => cells.push(String::new()),
            }
        }
        rows.push(cells);
    }
    let Some(width) = rows.iter().map(Vec::len).max() else {
        return Vec::new();
    };
    for row in &mut rows {
        row.resize(width, String::new());
    }
    let line = |cells: &[String]| format!("| {} |", cells.join(" | "));
    let mut out = Vec::new();
    let mut rows = rows.into_iter();
    if let Some(head) = rows.next() {
        out.push(line(&head));
        out.push(format!("| {} |", vec!["---"; width].join(" | ")));
    }
    out.extend(rows.map(|r| line(&r)));
    out
}

/// `[chart: column; title: ...; series: A, B; categories: Q1, Q2]`.
/// `None` where the chart's part is missing.
fn chart_summary(on: &On<'_>, chart: &Element) -> Result<Option<String>, SlidesError> {
    let part = related(on.deck.package(), on.part, chart.attribute(Some(REL), "id"));
    let tree = match part {
        Some(part) => on.deck.package().tree(&part)?,
        None => None,
    };
    let summary_text = |t: &str| escape(&py_flat(t), false);
    let Some(tree) = tree else {
        return Ok(None);
    };
    let root = tree.root();
    let Ok(data) = chart_data(root) else {
        return Ok(Some("[chart: chart]".into()));
    };
    let dot = is_dot(root);
    let direction = first_descendant(root, "barDir")
        .and_then(|d| attr(d, "val"))
        .map(str::to_owned);
    let mut types: Vec<String> = Vec::new();
    for name in &data.types {
        let name = match name.as_str() {
            "line" if dot => "dot".to_owned(),
            "bar" => if direction.as_deref() == Some("col") {
                "column"
            } else {
                "bar"
            }
            .to_owned(),
            other => other.to_owned(),
        };
        if !types.contains(&name) {
            types.push(name);
        }
    }
    let mut words = vec![if types.is_empty() {
        "chart".to_owned()
    } else {
        types.join(" + ")
    }];
    if let Some(title) = data.title.as_ref().map(|t| t.text()).filter(|t| !t.is_empty()) {
        words.push(format!("title: {}", summary_text(&title)));
    }
    if !data.series.is_empty() {
        let names: Vec<String> = data
            .series
            .iter()
            .map(|s| summary_text(&s.name.as_ref().map(|n| n.text()).unwrap_or_default()))
            .collect();
        words.push(format!("series: {}", names.join(", ")));
    }
    let shown: Vec<String> = data
        .categories
        .iter()
        .enumerate()
        .map(|(k, c)| {
            let date = data.category_dates.as_ref().and_then(|d| d.get(k).cloned().flatten());
            summary_text(&date.unwrap_or_else(|| c.as_ref().map(|p| p.text()).unwrap_or_default()))
        })
        .collect();
    if !shown.is_empty() {
        words.push(format!("categories: {}", shown.join(", ")));
    }
    Ok(Some(format!("[chart: {}]", words.join("; "))))
}

fn first_descendant<'t>(root: &'t Element, name: &str) -> Option<&'t Element> {
    for element in elements(root) {
        if local(element) == name {
            return Some(element);
        }
        if let Some(found) = first_descendant(element, name) {
            return Some(found);
        }
    }
    None
}

/// A diagram's nodes as a nested list.
fn smartart(on: &On<'_>, ids: &Element) -> Result<Vec<String>, SlidesError> {
    let part = related(on.deck.package(), on.part, ids.attribute(Some(REL), "dm"));
    let tree = match part {
        Some(part) => on.deck.package().tree(&part)?,
        None => None,
    };
    let nodes = tree.and_then(|t| diagram_nodes(t.root()).ok()).unwrap_or_default();
    let mut lines = Vec::new();
    let mut depth = 0;
    for (k, node) in nodes.iter().enumerate() {
        let level = if k == 0 { 0 } else { node.level.min(depth + 1) };
        depth = level;
        let item = [Inline::Text(node.text.clone(), Marks::default(), None)];
        let text = inline_markdown(&item, true, false, false);
        let indent = "  ".repeat(level);
        lines.push(if text.is_empty() {
            format!("{indent}-")
        } else {
            format!("{indent}- {text}")
        });
    }
    Ok(lines)
}

/// Paragraphs' inline items as one line, apart by breaks (a heading, a cell).
fn joined(paragraphs: &[Vec<Inline>]) -> Vec<Inline> {
    let mut out = Vec::new();
    for inline in paragraphs.iter().filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push(Inline::Br);
        }
        out.extend(inline.iter().cloned());
    }
    out
}

fn paragraph_items(on: &On<'_>, element: &Element) -> Vec<Vec<Inline>> {
    child(element, "txBody")
        .map(|body| {
            paragraphs(on.deck.package(), on.part, body, &[])
                .into_iter()
                .map(|p| p.inline)
                .collect()
        })
        .unwrap_or_default()
}

/// Each `a:p` of `body`: its list kind (`kinds`, the resolver's, in order; plain past
/// them), level and inline items.
fn paragraphs(package: &Package, part: &str, body: &Element, kinds: &[(ListKind, i64)]) -> Vec<Paragraph> {
    let rels = package.relationships(part).ok();
    children(body, "p")
        .enumerate()
        .map(|(at, paragraph)| {
            let properties = child(paragraph, "pPr");
            let level = properties
                .and_then(|p| attr(p, "lvl"))
                .filter(|l| !l.is_empty())
                .and_then(py_int)
                .unwrap_or(0)
                .clamp(0, 8);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation, reason = "clamped to 0-8")]
            let level = level as usize;
            let (kind, start) = kinds.get(at).copied().unwrap_or((ListKind::Plain, 1));
            let mut inline = Vec::new();
            for node in elements(paragraph) {
                match local(node) {
                    "br" => inline.push(Inline::Br),
                    "r" | "fld" => {
                        let t = child(node, "t").map(text).unwrap_or_default();
                        if t.is_empty() {
                            continue;
                        }
                        let (marks, href) = run_marks(child(node, "rPr"), rels.as_ref());
                        inline.push(Inline::Text(t.replace('\u{b}', "\n"), marks, href));
                    }
                    _ => {}
                }
            }
            Paragraph {
                kind,
                level,
                start,
                inline,
            }
        })
        .collect()
}

/// Each paragraph's list kind and first number, as the resolver resolves the shape at `path`
/// on its sheet: a bullet character or picture is a bullet, an automatic number a number.
fn kinds(resolver: Option<&SheetContext<'_>>, path: &[usize]) -> Vec<(ListKind, i64)> {
    let Some(Kind::Shape(look)) = resolver.and_then(|r| r.shape(path)).map(|e| e.kind) else {
        return Vec::new();
    };
    look.text
        .iter()
        .flat_map(|body| &body.paragraphs)
        .map(|p| match (&p.properties.bullet, &p.picture_bullet) {
            (_, Some(_)) | (Some(Bullet::Char(_) | Bullet::Picture { .. }), _) => (ListKind::Bullet, 1),
            (Some(Bullet::AutoNumber { start, .. }), _) => (ListKind::Number, *start),
            (Some(Bullet::None) | None, None) => (ListKind::Plain, 1),
        })
        .collect()
}

fn run_marks(properties: Option<&Element>, rels: Option<&ooxml_opc::Relationships>) -> (Marks, Option<String>) {
    let Some(properties) = properties else {
        return (Marks::default(), None);
    };
    let on = |name| matches!(attr(properties, name), Some("1" | "true"));
    let mut marks = Marks::default();
    if on("b") {
        marks = marks.with(Mark::Strong);
    }
    if on("i") {
        marks = marks.with(Mark::Em);
    }
    if matches!(attr(properties, "strike"), Some("sngStrike" | "dblStrike")) {
        marks = marks.with(Mark::Strike);
    }
    let face = child(properties, "latin")
        .and_then(|l| attr(l, "typeface"))
        .unwrap_or_default();
    if MONOSPACE.contains(&face.to_lowercase().as_str()) {
        marks = marks.with(Mark::Code);
    }
    let href = child(properties, "hlinkClick")
        .filter(|link| attr(link, "action").is_none_or(str::is_empty))
        .and_then(|link| rels?.get(link.attribute(Some(REL), "id").unwrap_or_default()))
        .filter(|rel| rel.external && has_scheme(&rel.target))
        .map(|rel| rel.target.clone());
    (marks, href)
}

/// `^[A-Za-z][A-Za-z0-9+.-]*:`.
pub(crate) fn has_scheme(target: &str) -> bool {
    let mut chars = target.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return false;
        }
    }
    false
}

/// A shape's `p:ph`, under its non-visual properties.
fn ph_of(shape: &Element) -> Option<&Element> {
    let holder = match local(shape) {
        "pic" => "nvPicPr",
        "cxnSp" => "nvCxnSpPr",
        "grpSp" => "nvGrpSpPr",
        "graphicFrame" => "nvGraphicFramePr",
        _ => "nvSpPr",
    };
    child(shape, holder)
        .and_then(|n| child(n, "nvPr"))
        .and_then(|n| child(n, "ph"))
}

fn shape_tree(root: &Element) -> Option<&Element> {
    child(root, "cSld").and_then(|c| child(c, "spTree"))
}

/// The slide's speaker notes as Markdown lines: its notes page's body placeholder, through
/// its own list style, the notes master's body placeholder's and the notes style.
fn notes_block(deck: &Deck, office: &Arc<OfficeTables>, entry: &SlideEntry) -> Result<Vec<String>, SlidesError> {
    let Some(part) = entry.notes.as_deref() else {
        return Ok(Vec::new());
    };
    let sheet = Sheet::of(deck, part)?;
    let shapes = sheet.shapes();
    let Some(body_shape) = shapes
        .iter()
        .find(|s| s.top && s.kind() == "sp" && s.placeholder_type() == Some("body"))
    else {
        return Ok(Vec::new());
    };
    let Some(body) = child(body_shape.element, "txBody") else {
        return Ok(Vec::new());
    };
    let resolver = SheetContext::new(deck, office, part)?;
    Ok(text_block(&paragraphs(
        deck.package(),
        part,
        body,
        &kinds(resolver.as_ref(), &body_shape.path),
    )))
}

/// One piece of a deck's text, raw (0.1's `TextBlock`): paragraphs joined by `\n`, a line
/// break as `\v`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextBlock {
    /// What `resolve` takes: `256.3`, `256.4/cell1,0`, `256.5/node2`, `256/notes`, `L2.3`.
    pub address: String,
    /// `title`, `text`, `cell`, `smartart`, `notes` or (on a layout) `prompt`.
    pub kind: &'static str,
    /// The text.
    pub text: String,
    /// The slide's number from 1; 0 on a layout or master.
    pub slide: usize,
    /// A layout's or master's key (`L2`, `M0`); `None` on a slide.
    pub part: Option<String>,
}

/// Where text is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Slides,
    Layouts,
    Masters,
    All,
}

/// The deck's text blocks (0.1's `outline_blocks`): the chosen slides' (numbers from 1),
/// then the masters', then the layouts', as `scope` reaches them.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn text_blocks(deck: &Deck, slides: &[usize], scope: Scope) -> Result<Vec<TextBlock>, SlidesError> {
    let mut out = Vec::new();
    if matches!(scope, Scope::Slides | Scope::All) {
        for &number in slides {
            let Some(entry) = deck.slides().get(number - 1) else {
                continue;
            };
            let sheet = Sheet::of(deck, &entry.part)?;
            out.extend(sheet_blocks(deck, &sheet, &entry.id.to_string(), number, None));
            let notes = notes_text(deck, entry)?;
            if !notes.is_empty() {
                out.push(TextBlock {
                    address: format!("{}/notes", entry.id),
                    kind: "notes",
                    text: notes,
                    slide: number,
                    part: None,
                });
            }
        }
    }
    let mut templates = Vec::new();
    if matches!(scope, Scope::Masters | Scope::All) {
        templates.extend(deck.masters()?);
    }
    if matches!(scope, Scope::Layouts | Scope::All) {
        templates.extend(deck.layouts()?);
    }
    for template in templates {
        let key = template.key.to_string();
        // read as its key resolves (the first of a key two templates share), so each
        // block's address leads back to the text it holds
        let part = deck.template(&template.key)?.map_or(template.part, |t| t.part);
        let sheet = Sheet::of(deck, &part)?;
        let on_layout = key.starts_with('L');
        out.extend(sheet_blocks(deck, &sheet, &key, 0, Some((key.clone(), on_layout))));
    }
    Ok(out)
}

/// A frame's text, raw: its `a:p` children's, joined by `\n`.
fn body_text(body: Option<&Element>) -> String {
    body.map(|b| children(b, "p").map(paragraph_text).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
}

/// One slide's, layout's or master's blocks, title first. `template` is a layout's or
/// master's key and whether it is a layout.
fn sheet_blocks(
    deck: &Deck,
    sheet: &Sheet,
    key: &str,
    number: usize,
    template: Option<(String, bool)>,
) -> Vec<TextBlock> {
    let mut shapes = Vec::new();
    flat_shapes(sheet.members(), &mut shapes);
    let title = shapes.iter().position(|s| {
        s.kind() == "sp" && s.placeholder.is_some() && s.placeholder_type().is_some_and(|t| TITLE_TYPES.contains(&t))
    });
    let mut order: Vec<usize> = title.into_iter().collect();
    order.extend((0..shapes.len()).filter(|k| Some(*k) != title));
    let part = template.as_ref().map(|(k, _)| k.clone());
    let on_layout = template.as_ref().is_some_and(|(_, layout)| *layout);
    let address = |shape: &Shape<'_>| format!("{key}.{}", shape.local.as_deref().unwrap_or_default());
    let mut out = Vec::new();
    let block = |address: String, kind: &'static str, text: String| TextBlock {
        address,
        kind,
        text,
        slide: number,
        part: part.clone(),
    };
    for k in order {
        let Some(shape) = shapes.get(k) else {
            continue;
        };
        match shape.kind() {
            "sp" => {
                let text = body_text(child(shape.element, "txBody"));
                if text.is_empty() || (part.is_some() && fields_only(shape.element)) {
                    continue;
                }
                let prompt = on_layout
                    && shape
                        .placeholder
                        .is_some_and(|ph| matches!(attr(ph, "hasCustomPrompt"), Some("1" | "true")));
                let kind = if Some(k) == title {
                    "title"
                } else if prompt {
                    "prompt"
                } else {
                    "text"
                };
                out.push(block(address(shape), kind, text));
            }
            "graphicFrame" => {
                let data = child(shape.element, "graphic").and_then(|g| child(g, "graphicData"));
                if let Some(table) = data.and_then(|d| child(d, "tbl")) {
                    for (row, column, text) in table_cells(table) {
                        out.push(block(format!("{}/cell{row},{column}", address(shape)), "cell", text));
                    }
                } else if let Some(ids) = data.and_then(|d| child(d, "relIds")) {
                    let part_name = sheet_part(deck, key);
                    let data_part = part_name
                        .as_deref()
                        .and_then(|p| related(deck.package(), p, ids.attribute(Some(REL), "dm")));
                    let tree = data_part.and_then(|p| deck.package().tree(&p).ok().flatten());
                    let nodes = tree.and_then(|t| diagram_nodes(t.root()).ok()).unwrap_or_default();
                    for (n, node) in nodes.iter().enumerate() {
                        if !node.text.is_empty() {
                            out.push(block(
                                format!("{}/node{n}", address(shape)),
                                "smartart",
                                node.text.clone(),
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The part a sheet key names.
fn sheet_part(deck: &Deck, key: &str) -> Option<String> {
    let sheet = ooxml_slides::Sheet::parse(key)?;
    match sheet {
        ooxml_slides::Sheet::Slide(id) => deck.slide(id).map(|e| e.part.clone()),
        _ => deck.template(&sheet).ok().flatten().map(|t| t.part),
    }
}

/// Every shape that is not a group, depth first.
fn flat_shapes<'t>(members: Vec<Member<'t>>, out: &mut Vec<Shape<'t>>) {
    for member in members {
        if member.shape.kind() == "grpSp" {
            flat_shapes(member.members, out);
        } else {
            out.push(member.shape);
        }
    }
}

/// Each grid position a merge does not hide, row by row, with its text where it has any.
fn table_cells(table: &Element) -> Vec<(usize, usize, String)> {
    let mut cells = visible_cells(table);
    cells.retain(|(_, _, text)| !text.is_empty());
    cells
}

/// Each grid position a merge does not hide, row by row, with its text (empty where it has
/// none).
pub(crate) fn visible_cells(table: &Element) -> Vec<(usize, usize, String)> {
    let rows: Vec<&Element> = children(table, "tr").collect();
    let columns = child(table, "tblGrid").map_or(0, |g| children(g, "gridCol").count());
    let set = |tc: &Element, name| matches!(attr(tc, name), Some("1" | "true"));
    let span = |tc: &Element, name| attr(tc, name).and_then(py_int).unwrap_or(1).max(1);
    // each region's top-left and bottom-right, as 0.1's `_regions`
    let mut regions: Vec<(usize, usize, i64, i64)> = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, tc) in children(row, "tc").enumerate() {
            if set(tc, "hMerge") || set(tc, "vMerge") {
                continue;
            }
            #[allow(clippy::cast_possible_wrap, reason = "a table's rows and columns are few")]
            let (top, left) = (r as i64, c as i64);
            regions.push((r, c, top + span(tc, "rowSpan") - 1, left + span(tc, "gridSpan") - 1));
        }
    }
    let mut out = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for c in 0..columns {
            #[allow(clippy::cast_possible_wrap, reason = "a table's rows and columns are few")]
            let (ri, ci) = (r as i64, c as i64);
            let origin = regions
                .iter()
                .find(|(top, left, bottom, right)| {
                    *top as i64 <= ri && ri <= *bottom && *left as i64 <= ci && ci <= *right
                })
                .map_or((r, c), |(top, left, ..)| (*top, *left));
            if origin != (r, c) {
                continue;
            }
            out.push((
                r,
                c,
                body_text(children(row, "tc").nth(c).and_then(|tc| child(tc, "txBody"))),
            ));
        }
    }
    out
}

/// Whether a shape's text is all fields (a date, a slide number), with no run of its own.
fn fields_only(shape: &Element) -> bool {
    let mut fields = false;
    let mut own = false;
    every(shape, &mut |node| match local(node) {
        "fld" => fields = true,
        "r" => {
            every(node, &mut |t| {
                if local(t) == "t" && !text(t).chars().all(ooxml_base::pystr::py_space) {
                    own = true;
                }
            });
        }
        _ => {}
    });
    fields && !own
}

fn every<'a>(root: &'a Element, visit: &mut impl FnMut(&'a Element)) {
    visit(root);
    for child in root.child_elements() {
        every(child, visit);
    }
}

/// A slide's speaker notes, raw; empty without.
fn notes_text(deck: &Deck, entry: &SlideEntry) -> Result<String, SlidesError> {
    let Some(part) = entry.notes.as_deref() else {
        return Ok(String::new());
    };
    let Some(tree) = deck.package().tree(part)? else {
        return Ok(String::new());
    };
    let body = shape_tree(tree.root())
        .into_iter()
        .flat_map(elements)
        .filter(|s| local(s) == "sp")
        .find(|s| ph_of(s).and_then(|ph| attr(ph, "type")) == Some("body"));
    Ok(body_text(body.and_then(|b| child(b, "txBody"))))
}
