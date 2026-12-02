//! Owns: a deck's slides as the compact Markdown reading view pptx-agent 0.1.27's
//! `to_outline` writes ([`outline`]): per slide a comment with its id, whether it is hidden
//! and its layout; its title as the heading; each shape's text, picture, table, chart or
//! SmartArt as a block under a comment with its address (a group's blocks between its
//! comments); and its speaker notes after `Notes:`.
//!
//! A paragraph is a list item by the bullet it shows, looked up as 0.1 looks it up: its own
//! properties, then its list styles nearest first -- its own, its layout placeholder's (by
//! idx, else type, when one matches), the first master placeholder of its kind, the
//! master's text style for its kind (a placeholder's only), the presentation's default.
//! This is the outline's reading of a bullet's kind (plain, bullet or number), the frozen
//! reference's own; how a bullet looks is the resolver's.
//!
//! Must not: change the deck, or stamp an id.

use crate::read::markdown::{
    comment, destination, escape, inline_markdown, text_block, Inline, ListKind, Mark, Marks, Paragraph, NOTES_MARKER,
};
use crate::read::sheet::{Member, Shape, Sheet};
use ooxml_chart::data::{chart_data, is_dot};
use ooxml_drawingml::diagram::diagram_nodes;
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_opc::Package;
use ooxml_slides::{Deck, SlideEntry, SlidesError};
use ooxml_xml::view::{attr, child, children, elements, local, py_flat, py_int, text};
use ooxml_xml::{Element, Tree};
use std::collections::HashMap;

const TITLE_TYPES: [&str; 2] = ["title", "ctrTitle"];
const BODY_TYPES: [&str; 3] = ["body", "subTitle", "obj"];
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
const NOTES_MASTER: &str = "/notesMaster";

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

/// The outline of `slides` (slide entries of `deck`), ending in one newline; empty for none.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn outline(deck: &Deck, slides: &[&SlideEntry]) -> Result<String, ReadError> {
    let layouts = deck.layouts()?;
    let parts = Parts::of(deck, slides)?;
    let mut out: Vec<String> = Vec::new();
    for entry in slides {
        let name = entry
            .layout
            .as_ref()
            .and_then(|part| layouts.iter().find(|l| &l.part == part))
            .map(|l| l.name.as_str());
        out.extend(slide(deck, &parts, entry, name)?);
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

/// The trees the list styles come from: the slides' layouts and masters, the notes master
/// and the presentation, read once for the call.
struct Parts {
    trees: HashMap<String, Tree>,
    presentation: String,
    notes_master: Option<String>,
}

impl Parts {
    fn of(deck: &Deck, slides: &[&SlideEntry]) -> Result<Parts, SlidesError> {
        let package = deck.package();
        let presentation = deck.presentation().to_owned();
        let notes_master = package
            .relationships(&presentation)?
            .iter()
            .filter(|r| !r.external && r.rel_type.ends_with(NOTES_MASTER))
            .find_map(|r| r.target_part.clone())
            .filter(|p| package.has_part(p));
        let mut trees = HashMap::new();
        let wanted = slides
            .iter()
            .flat_map(|e| [e.layout.clone(), e.layout.as_ref().and(e.master.clone())])
            .chain([Some(presentation.clone()), notes_master.clone()])
            .flatten();
        for part in wanted {
            if let std::collections::hash_map::Entry::Vacant(slot) = trees.entry(part) {
                if let Some(tree) = package.tree(slot.key())? {
                    slot.insert(tree);
                }
            }
        }
        Ok(Parts {
            trees,
            presentation,
            notes_master,
        })
    }

    fn root(&self, part: Option<&str>) -> Option<&Element> {
        self.trees.get(part?).map(|t| &**t.root())
    }
}

/// Where a slide's text is read: the deck, its part and its key (`256`).
struct On<'d> {
    deck: &'d Deck,
    parts: &'d Parts,
    part: &'d str,
    key: String,
}

fn slide(deck: &Deck, parts: &Parts, entry: &SlideEntry, layout: Option<&str>) -> Result<Vec<String>, ReadError> {
    let sheet = Sheet::of(deck, &entry.part)?;
    let on = On {
        deck,
        parts,
        part: &entry.part,
        key: entry.id.to_string(),
    };
    let mut words = vec![format!("s:{}", entry.id)];
    if sheet
        .root()
        .and_then(|r| attr(r, "show"))
        .is_some_and(|v| v == "0" || v == "false")
    {
        words.push("hidden".into());
    }
    if let Some(name) = layout {
        words.push(format!("layout: {name}"));
    }
    let mut lines = vec![comment(&words.join(" "))];
    let top = sheet.members();
    let title = first_title(&top);
    let mut heading = "#".to_owned();
    if let Some(title) = title {
        let joined = joined(&paragraph_items(&on, title.element));
        let mut text = inline_markdown(&joined, false, false, true);
        if text.ends_with('#') {
            text.pop();
            text.push_str("\\#");
        }
        heading = format!("# {text}")
            .trim_end_matches(ooxml_xml::view::py_space)
            .to_owned();
        heading.push(' ');
        heading.push_str(&comment(&id(&on, title)));
    }
    lines.push(heading);
    lines.push(String::new());
    let title_element = title.map(|t| t.element);
    lines.extend(blocks(&on, entry, &top, title_element)?);
    let notes = notes_block(deck, parts, entry)?;
    if !notes.is_empty() {
        lines.push(comment(&format!("{}/notes", entry.id)));
        lines.push(NOTES_MARKER.into());
        lines.push(String::new());
        lines.extend(notes);
        lines.push(String::new());
    }
    Ok(lines)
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

/// The blocks of `members` and of their groups' members, each shape once; a group showing
/// any block marked around them.
fn blocks(
    on: &On<'_>,
    entry: &SlideEntry,
    members: &[Member<'_>],
    title: Option<&Element>,
) -> Result<Vec<String>, ReadError> {
    let mut out = Vec::new();
    for member in members {
        let shape = &member.shape;
        if title.is_some_and(|t| std::ptr::eq(t, shape.element)) {
            continue;
        }
        if shape.kind() == "grpSp" {
            let inner = blocks(on, entry, &member.members, title)?;
            if !inner.is_empty() {
                out.push(comment(&group_label(on, shape)));
                out.extend(inner);
                out.push(comment(&format!("/{}", id(on, shape))));
                out.push(String::new());
            }
            continue;
        }
        let Some((label, body)) = shape_block(on, entry, shape)? else {
            continue;
        };
        out.push(comment(&label));
        out.extend(body);
        out.push(String::new());
    }
    Ok(out)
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

/// A shape's comment label and lines, `None` for a shape the outline leaves out.
fn shape_block(
    on: &On<'_>,
    entry: &SlideEntry,
    shape: &Shape<'_>,
) -> Result<Option<(String, Vec<String>)>, ReadError> {
    let mut words = vec![id(on, shape)];
    let placeholder = placeholder_label(shape);
    match shape.kind() {
        "sp" => {
            let lines = match child(shape.element, "txBody") {
                Some(body) => text_block(&paragraphs(
                    on.deck.package(),
                    on.part,
                    body,
                    &style_chain(on, entry, shape),
                )),
                None => Vec::new(),
            };
            if lines.is_empty() {
                let Some(placeholder) = placeholder else {
                    return Ok(None);
                };
                words.push(placeholder);
                words.push("empty".into());
                return Ok(Some((words.join(" "), Vec::new())));
            }
            words.extend(placeholder);
            Ok(Some((words.join(" "), lines)))
        }
        "pic" => {
            words.push("picture".into());
            if vector(on, shape) {
                words.push("svg".into());
            }
            words.extend(placeholder);
            Ok(Some((words.join(" "), vec![picture(on, shape)])))
        }
        "graphicFrame" => {
            let data = child(shape.element, "graphic").and_then(|g| child(g, "graphicData"));
            if let Some(table) = data.and_then(|d| child(d, "tbl")) {
                words.push("table".into());
                words.extend(placeholder);
                return Ok(Some((words.join(" "), table_lines(on, table))));
            }
            if let Some(chart) = data.and_then(|d| child(d, "chart")) {
                words.push("chart".into());
                let summary = chart_summary(on, chart)?.ok_or_else(|| ReadError::MissingChart(id(on, shape)))?;
                return Ok(Some((words.join(" "), vec![summary])));
            }
            if let Some(ids) = data.and_then(|d| child(d, "relIds")) {
                words.push("smartart".into());
                return Ok(Some((words.join(" "), smartart(on, ids)?)));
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
    let Some(blip) = blip(shape) else {
        return false;
    };
    let svg = child(blip, "extLst")
        .into_iter()
        .flat_map(elements)
        .filter(|e| attr(e, "uri") == Some(SVG_BLIP_URI))
        .find_map(|e| e.child_elements().find(|c| c.name().is(Some(ASVG), "svgBlip")));
    svg.and_then(|s| related(on.deck.package(), on.part, s.attribute(Some(REL), "embed")))
        .is_some_and(|part| on.deck.package().has_part(&part))
}

/// `![alt](source)`.
fn picture(on: &On<'_>, shape: &Shape<'_>) -> String {
    let alt = child(shape.element, "nvPicPr")
        .and_then(|n| child(n, "cNvPr"))
        .and_then(|c| attr(c, "descr"))
        .unwrap_or_default();
    let blip = blip(shape);
    let mut source = blip
        .and_then(|b| related(on.deck.package(), on.part, b.attribute(Some(REL), "embed")))
        .unwrap_or_default();
    if source.is_empty() {
        let link = blip.and_then(|b| b.attribute(Some(REL), "link")).unwrap_or_default();
        source = on
            .deck
            .package()
            .relationships(on.part)
            .ok()
            .and_then(|rels| rels.get(link).map(|r| r.target.clone()))
            .unwrap_or_default();
    }
    format!("![{}]({})", escape(&py_flat(alt), false), destination(&source))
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

/// Each `a:p` of `body`: its list kind through `chain` (list styles, nearest first), level
/// and inline items.
fn paragraphs(package: &Package, part: &str, body: &Element, chain: &[Option<&Element>]) -> Vec<Paragraph> {
    let rels = package.relationships(part).ok();
    children(body, "p")
        .map(|paragraph| {
            let properties = child(paragraph, "pPr");
            let level = properties
                .and_then(|p| attr(p, "lvl"))
                .filter(|l| !l.is_empty())
                .and_then(py_int)
                .unwrap_or(0)
                .clamp(0, 8);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation, reason = "clamped to 0-8")]
            let level = level as usize;
            let (kind, start) = bullet(properties, level, chain);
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

fn bullet(properties: Option<&Element>, level: usize, chain: &[Option<&Element>]) -> (ListKind, i64) {
    let name = format!("lvl{}pPr", level + 1);
    let sources = std::iter::once(properties).chain(chain.iter().map(|style| style.and_then(|s| child(s, &name))));
    for source in sources.flatten() {
        for node in elements(source) {
            match local(node) {
                "buNone" => return (ListKind::Plain, 1),
                "buChar" | "buBlip" => return (ListKind::Bullet, 1),
                "buAutoNum" => {
                    let start = attr(node, "startAt")
                        .filter(|s| !s.is_empty())
                        .and_then(py_int)
                        .unwrap_or(1);
                    return (ListKind::Number, start);
                }
                _ => {}
            }
        }
    }
    (ListKind::Plain, 1)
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
fn has_scheme(target: &str) -> bool {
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

/// The master placeholder kind a placeholder type inherits from.
fn master_kind(kind: Option<&str>) -> &str {
    match kind {
        Some("title" | "ctrTitle") => "title",
        Some(k @ ("dt" | "ftr" | "sldNum" | "hdr")) => k,
        _ => "body",
    }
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

fn list_style(shape: &Element) -> Option<&Element> {
    child(shape, "txBody").and_then(|b| child(b, "lstStyle"))
}

/// The layout shape a slide placeholder inherits from: by idx when one only matches, else
/// by type when one only matches.
fn layout_placeholder<'a>(layout: &'a Element, kind: Option<&str>, idx: Option<i64>) -> Option<&'a Element> {
    let mut by_idx = Vec::new();
    let mut by_type = Vec::new();
    for shape in shape_tree(layout).into_iter().flat_map(elements) {
        if !matches!(local(shape), "sp" | "pic" | "cxnSp" | "grpSp" | "graphicFrame") {
            continue;
        }
        let Some(ph) = ph_of(shape) else {
            continue;
        };
        if attr(ph, "idx").and_then(py_int).unwrap_or(0) == idx.unwrap_or(0) {
            by_idx.push(shape);
        }
        if kind.is_some() && attr(ph, "type") == kind {
            by_type.push(shape);
        }
    }
    match (by_idx.as_slice(), by_type.as_slice()) {
        ([one], _) | (_, [one]) => Some(one),
        _ => None,
    }
}

/// The list styles a slide shape's paragraphs inherit from, nearest first (0.1's
/// `style_chain`).
fn style_chain<'a>(on: &On<'a>, entry: &SlideEntry, shape: &Shape<'a>) -> Vec<Option<&'a Element>> {
    let mut chain = vec![list_style(shape.element)];
    let layout = on.parts.root(entry.layout.as_deref());
    let master = layout.and(on.parts.root(entry.master.as_deref()));
    let mut style = None;
    if let Some(ph) = shape.placeholder {
        let wanted = attr(ph, "type");
        let idx = attr(ph, "idx").and_then(py_int);
        let found = layout.and_then(|l| layout_placeholder(l, wanted, idx));
        let kind = match found {
            Some(layout_shape) => {
                chain.push(list_style(layout_shape));
                ph_of(layout_shape).and_then(|ph| attr(ph, "type"))
            }
            None => wanted,
        };
        let inherits = master_kind(kind);
        let candidate = master
            .and_then(shape_tree)
            .into_iter()
            .flat_map(elements)
            .find(|c| first_descendant(c, "ph").is_some_and(|ph| master_kind(attr(ph, "type")) == inherits));
        if let Some(candidate) = candidate {
            chain.push(list_style(candidate));
        }
        style = Some(if kind.is_some_and(|k| TITLE_TYPES.contains(&k)) {
            "titleStyle"
        } else if BODY_TYPES.contains(&kind.unwrap_or("obj")) {
            "bodyStyle"
        } else {
            "otherStyle"
        });
    }
    if let (Some(master), Some(style)) = (master, style) {
        chain.push(child(master, "txStyles").and_then(|t| child(t, style)));
    }
    if let Some(presentation) = on.parts.root(Some(&on.parts.presentation)) {
        chain.push(child(presentation, "defaultTextStyle"));
    }
    chain
}

/// The slide's speaker notes as Markdown lines: its notes page's body placeholder, through
/// its own list style, the notes master's body placeholder's and the notes style.
fn notes_block(deck: &Deck, parts: &Parts, entry: &SlideEntry) -> Result<Vec<String>, SlidesError> {
    let Some(part) = entry.notes.as_deref() else {
        return Ok(Vec::new());
    };
    let Some(tree) = deck.package().tree(part)? else {
        return Ok(Vec::new());
    };
    let body_shape = shape_tree(tree.root())
        .into_iter()
        .flat_map(elements)
        .filter(|s| local(s) == "sp")
        .find(|s| ph_of(s).and_then(|ph| attr(ph, "type")) == Some("body"));
    let Some(body_shape) = body_shape else {
        return Ok(Vec::new());
    };
    let Some(body) = child(body_shape, "txBody") else {
        return Ok(Vec::new());
    };
    let mut chain = vec![list_style(body_shape)];
    if let Some(master) = parts.root(parts.notes_master.as_deref()) {
        let placeholder = shape_tree(master)
            .into_iter()
            .flat_map(elements)
            .find(|s| first_descendant(s, "ph").is_some_and(|ph| attr(ph, "type").unwrap_or("obj") == "body"));
        if let Some(placeholder) = placeholder {
            chain.push(list_style(placeholder));
        }
        chain.push(child(master, "notesStyle"));
    }
    Ok(text_block(&paragraphs(deck.package(), part, body, &chain)))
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
            let text = body_text(children(row, "tc").nth(c).and_then(|tc| child(tc, "txBody")));
            if !text.is_empty() {
                out.push((r, c, text));
            }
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
                if local(t) == "t" && !text(t).chars().all(ooxml_xml::view::py_space) {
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
