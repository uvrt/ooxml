//! Owns: a cell format made from another with some of its parts changed, as xlsx-agent 0.1's
//! `Workbook.format` makes it (`edit/format.py`, `StyleTable`): the font, fill, border, number
//! format, alignment and protection asked ([`FormatSpec`]), a named cell style or another
//! cell's whole format; each font, fill and border equal to one the workbook has reused
//! (a font's parts in any order), else appended with its list's `count`; a number format's
//! code as the built-in id it is, the workbook's own, or one added from 164; each `apply*` flag
//! `1` exactly where that part differs from the cell style, as Excel writes it (measured by
//! 0.1, Excel 16.106); the cell format itself reused when identical
//! (`xf-reuse-identical-2026-12-06`) or appended.
//!
//! Must not: decide which cells take a format, or check what a caller asks (the tool does).

use super::nodes::{element, insert_child, places, remove_child, replace_child};
use super::styles::StyleSheet;
use super::{no_formats, WorkbookWriter};
use crate::SheetsError;
use ooxml_base::pyfmt::number_text;
use ooxml_xml::{Attribute, Element, Node, QName};
use std::collections::HashMap;
use std::sync::Arc;

/// A font's parts in the order Excel writes them (ECMA-376 Part 1, 18.8.22; measured).
const FONT_ORDER: [&str; 15] = [
    "b",
    "i",
    "strike",
    "condense",
    "extend",
    "outline",
    "shadow",
    "u",
    "vertAlign",
    "sz",
    "color",
    "name",
    "family",
    "charset",
    "scheme",
];
/// A border's sides in schema order (18.8.4).
const BORDER_SIDES: [&str; 5] = ["left", "right", "top", "bottom", "diagonal"];
/// An alignment's attributes in schema order (18.8.1).
const ALIGNMENT_ORDER: [&str; 9] = [
    "horizontal",
    "vertical",
    "textRotation",
    "wrapText",
    "indent",
    "relativeIndent",
    "justifyLastLine",
    "shrinkToFit",
    "readingOrder",
];
/// A cell format's attributes in the order Excel writes them.
const XF_ORDER: [&str; 13] = [
    "numFmtId",
    "fontId",
    "fillId",
    "borderId",
    "xfId",
    "quotePrefix",
    "pivotButton",
    "applyNumberFormat",
    "applyFont",
    "applyFill",
    "applyBorder",
    "applyAlignment",
    "applyProtection",
];
/// `styleSheet`'s children in schema order (18.8.39).
const SHEET_ORDER: [&str; 11] = [
    "numFmts",
    "fonts",
    "fills",
    "borders",
    "cellStyleXfs",
    "cellXfs",
    "cellStyles",
    "dxfs",
    "tableStyles",
    "colors",
    "extLst",
];
/// The built-in number formats a code is written as (18.8.30, "All Languages"; Excel wrote
/// `0.00` and `#,##0.00` as 2 and 4). Dates and times are left out: Excel shows some of them
/// in the system's date order.
const BUILTIN_CODES: [(&str, u32); 16] = [
    ("General", 0),
    ("0", 1),
    ("0.00", 2),
    ("#,##0", 3),
    ("#,##0.00", 4),
    ("0%", 9),
    ("0.00%", 10),
    ("0.00E+00", 11),
    ("# ?/?", 12),
    ("# ??/??", 13),
    ("#,##0 ;(#,##0)", 37),
    ("#,##0 ;[Red](#,##0)", 38),
    ("#,##0.00;(#,##0.00)", 39),
    ("#,##0.00;[Red](#,##0.00)", 40),
    ("##0.0E+0", 48),
    ("@", 49),
];
/// 18.8.7: the English names of the built-in cell styles (`cellStyle builtinId`).
const BUILTIN_STYLE_NAMES: [(u32, &str); 25] = [
    (0, "Normal"),
    (3, "Comma"),
    (4, "Currency"),
    (5, "Percent"),
    (6, "Comma [0]"),
    (7, "Currency [0]"),
    (8, "Hyperlink"),
    (9, "Followed Hyperlink"),
    (10, "Note"),
    (11, "Warning Text"),
    (15, "Title"),
    (16, "Heading 1"),
    (17, "Heading 2"),
    (18, "Heading 3"),
    (19, "Heading 4"),
    (20, "Input"),
    (21, "Output"),
    (22, "Calculation"),
    (23, "Check Cell"),
    (24, "Linked Cell"),
    (25, "Total"),
    (26, "Good"),
    (27, "Bad"),
    (28, "Neutral"),
    (53, "Explanatory Text"),
];
/// The most style names a refusal lists.
const MAX_STYLE_NAMES: usize = 40;

/// The parts of a cell format, with their `apply*` flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Aspect {
    NumberFormat,
    Font,
    Fill,
    Border,
    Alignment,
    Protection,
}

const ASPECTS: [Aspect; 6] = [
    Aspect::NumberFormat,
    Aspect::Font,
    Aspect::Fill,
    Aspect::Border,
    Aspect::Alignment,
    Aspect::Protection,
];

impl Aspect {
    fn name(self) -> &'static str {
        match self {
            Aspect::NumberFormat => "NumberFormat",
            Aspect::Font => "Font",
            Aspect::Fill => "Fill",
            Aspect::Border => "Border",
            Aspect::Alignment => "Alignment",
            Aspect::Protection => "Protection",
        }
    }

    fn id(self) -> Option<&'static str> {
        match self {
            Aspect::NumberFormat => Some("numFmtId"),
            Aspect::Font => Some("fontId"),
            Aspect::Fill => Some("fillId"),
            Aspect::Border => Some("borderId"),
            Aspect::Alignment | Aspect::Protection => None,
        }
    }
}

/// A font's parts to change; `None` leaves a part as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FontSpec {
    /// Bold.
    pub bold: Option<bool>,
    /// Italic.
    pub italic: Option<bool>,
    /// The colour, as the file writes it (`FF1F3864`).
    pub color: Option<String>,
    /// The size in points.
    pub size: Option<f64>,
    /// The face's name.
    pub name: Option<String>,
}

impl FontSpec {
    fn is_empty(&self) -> bool {
        *self == FontSpec::default()
    }
}

/// Which sides of a target a border applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderSides {
    /// Every side of every cell.
    All,
    /// The target's outer edges.
    Outline,
    /// One side of every cell (`left`, `right`, `top`, `bottom`).
    Side(&'static str),
}

/// A border side's look: its style (`none` takes it away) and colour (`None`: Excel's
/// automatic colour).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorderLine {
    /// ST_BorderStyle.
    pub style: String,
    /// The colour, as the file writes it.
    pub color: Option<String>,
}

/// The sides of the target a cell is on, for an outline border.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Edges {
    /// The target's first row.
    pub top: bool,
    /// Its last row.
    pub bottom: bool,
    /// Its first column.
    pub left: bool,
    /// Its last column.
    pub right: bool,
}

impl Edges {
    fn has(self, side: &str) -> bool {
        match side {
            "top" => self.top,
            "bottom" => self.bottom,
            "left" => self.left,
            "right" => self.right,
            _ => false,
        }
    }
}

/// What a formatting call changes of a cell's format.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FormatSpec {
    /// The font's parts.
    pub font: FontSpec,
    /// The fill: `None` not asked, `Some(None)` no fill, `Some(Some(colour))` a solid fill.
    pub fill: Option<Option<String>>,
    /// The borders, in the order given.
    pub border: Vec<(BorderSides, BorderLine)>,
    /// `alignment horizontal` (`general` takes it away).
    pub horizontal: Option<String>,
    /// `alignment vertical`.
    pub vertical: Option<String>,
    /// `alignment wrapText`.
    pub wrap: Option<bool>,
    /// `protection locked`.
    pub locked: Option<bool>,
    /// A number format code.
    pub number_format: Option<String>,
    /// A cell style's `cellStyleXfs` index ([`WorkbookWriter::cell_style`]).
    pub style: Option<u32>,
    /// Another cell's format (`cellXfs` index) the cells take whole, the rest on top.
    pub like: Option<u32>,
}

impl FormatSpec {
    /// Whether it changes nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.font.is_empty()
            && self.fill.is_none()
            && self.border.is_empty()
            && self.horizontal.is_none()
            && self.vertical.is_none()
            && self.wrap.is_none()
            && self.locked.is_none()
            && self.number_format.is_none()
            && self.style.is_none()
            && self.like.is_none()
    }

    /// Whether it asks an outline border (which depends on a cell's edges).
    #[must_use]
    pub fn outlines(&self) -> bool {
        self.border.iter().any(|(sides, _)| *sides == BorderSides::Outline)
    }

    fn alignment(&self) -> bool {
        self.horizontal.is_some() || self.vertical.is_some() || self.wrap.is_some()
    }
}

/// The outline sides a merged area keeps ([`CellFormats::merged_sides`]).
#[derive(Debug, Clone, Default)]
pub struct MergedSides([Option<Element>; 4]);

/// The outline's sides, in the order [`CellFormats::merged_sides`] takes them.
const MERGED_SIDES: [&str; 4] = ["top", "bottom", "left", "right"];

/// The cell formats one call derives, with what it found of the fonts, fills and borders.
#[derive(Debug, Default)]
pub struct CellFormats {
    /// Each list's items by identity, read at first use.
    keys: HashMap<&'static str, HashMap<String, usize>>,
    /// The cell formats appended.
    added: usize,
}

impl CellFormats {
    /// How many cell formats were appended.
    #[must_use]
    pub fn added(&self) -> usize {
        self.added
    }

    /// The cell format that is `base` with `spec` applied, `edges` the sides of the target
    /// the cell is on: `base` where nothing changes, an identical existing one, or one
    /// appended.
    ///
    /// # Errors
    /// A workbook without cell formats.
    pub fn derive(
        &mut self,
        writer: &mut WorkbookWriter,
        base: u32,
        spec: &FormatSpec,
        edges: Edges,
    ) -> Result<u32, SheetsError> {
        let sheet = writer.style_sheet()?.ok_or_else(no_formats)?;
        let base = spec.like.unwrap_or(base);
        let xfs = sheet.xfs();
        let start = xfs
            .get(base as usize)
            .or_else(|| xfs.first())
            .map(|x| (***x).clone())
            .ok_or_else(no_formats)?;
        let mut xf = start;
        let mut changed: Vec<Aspect> = Vec::new();
        if let Some(style) = spec.style {
            if let Some(applied) = apply_style(sheet, &xf, style) {
                xf = applied;
                changed = ASPECTS.to_vec();
            }
        }
        let mark = |aspect: Aspect, changed: &mut Vec<Aspect>| {
            if !changed.contains(&aspect) {
                changed.push(aspect);
            }
        };
        if let Some(code) = &spec.number_format {
            let id = number_format_id(sheet, code);
            xf = set_attr(&xf, "numFmtId", &id.to_string());
            mark(Aspect::NumberFormat, &mut changed);
        }
        if !spec.font.is_empty() {
            let font = font_of(sheet, &xf, &spec.font);
            let id = self.find_or_add(sheet, "fonts", font);
            xf = set_attr(&xf, "fontId", &id.to_string());
            mark(Aspect::Font, &mut changed);
        }
        if let Some(fill) = &spec.fill {
            let id = match fill {
                None => 0,
                Some(colour) => {
                    let fill = solid_fill(&sheet.root, colour);
                    self.find_or_add(sheet, "fills", fill)
                }
            };
            xf = set_attr(&xf, "fillId", &id.to_string());
            mark(Aspect::Fill, &mut changed);
        }
        if !spec.border.is_empty() {
            if let Some(border) = border_of(sheet, &xf, &spec.border, edges) {
                let id = self.find_or_add(sheet, "borders", border);
                xf = set_attr(&xf, "borderId", &id.to_string());
                mark(Aspect::Border, &mut changed);
            }
        }
        if spec.alignment() {
            xf = with_alignment(&sheet.root, &xf, spec);
            mark(Aspect::Alignment, &mut changed);
        }
        if let Some(locked) = spec.locked {
            xf = with_protection(&sheet.root, &xf, Some(locked), None);
            mark(Aspect::Protection, &mut changed);
        }
        if changed.is_empty() && spec.like.is_none() {
            return Ok(base);
        }
        xf = flagged(sheet, &xf, &changed);
        let before = sheet.count();
        let index = sheet.derived(xf);
        self.added += sheet.count() - before;
        Ok(index)
    }

    /// The sides of a merged area's outline Excel's Merge Cells keeps, from the formats of
    /// the cells along each side (`along`: top, bottom, left, right): a side is kept where
    /// every cell along it draws that side alike, and goes otherwise; inner sides always go
    /// (measured, excel/observations/merge-excel.json: `merge_over_values` keeps the bottom
    /// both bottom cells draw thick, `merge_box_first` and `merge_box_last` keep none of one
    /// cell's box; `merge_box_last` measured again in round 61, r61-close3).
    ///
    /// # Errors
    /// A workbook without cell formats.
    pub fn merged_sides(
        &mut self,
        writer: &mut WorkbookWriter,
        along: [&[u32]; 4],
    ) -> Result<MergedSides, SheetsError> {
        let sheet = writer.style_sheet()?.ok_or_else(no_formats)?;
        let xfs = sheet.xfs();
        let mut kept: [Option<Element>; 4] = Default::default();
        for ((side, styles), slot) in MERGED_SIDES.iter().zip(along).zip(kept.iter_mut()) {
            let mut lines = styles.iter().map(|style| {
                let xf = xfs.get(*style as usize).or_else(|| xfs.first());
                xf.and_then(|xf| item(sheet, "borders", xf, "borderId"))
                    .and_then(|border| {
                        border
                            .child_elements()
                            .find(|c| c.name().local() == *side)
                            .map(|c| (**c).clone())
                    })
                    .filter(|line| {
                        line.attribute(None, "style")
                            .is_some_and(|s| !s.is_empty() && s != "none")
                    })
            });
            let Some(Some(first)) = lines.next() else { continue };
            let key = canonical(&first);
            if lines.all(|line| line.is_some_and(|l| canonical(&l) == key)) {
                *slot = Some(first);
            }
        }
        Ok(MergedSides(kept))
    }

    /// The format a cell of a merged area takes, as Excel's Merge Cells writes it: the first
    /// cell's format `anchor` whole, its border the `sides` kept on the outline's sides the
    /// cell is on (`edges`).
    ///
    /// # Errors
    /// A workbook without cell formats.
    pub fn merged(
        &mut self,
        writer: &mut WorkbookWriter,
        anchor: u32,
        sides: &MergedSides,
        edges: Edges,
    ) -> Result<u32, SheetsError> {
        let sheet = writer.style_sheet()?.ok_or_else(no_formats)?;
        let xfs = sheet.xfs();
        let xf = xfs
            .get(anchor as usize)
            .or_else(|| xfs.first())
            .map(|x| (***x).clone())
            .ok_or_else(no_formats)?;
        let root = Arc::clone(&sheet.root);
        let children: Vec<Node> = BORDER_SIDES
            .iter()
            .map(|side| {
                let drawn = MERGED_SIDES
                    .iter()
                    .zip(&sides.0)
                    .find(|(s, _)| *s == side && edges.has(side))
                    .and_then(|(_, line)| line.clone());
                Node::Element(Arc::new(drawn.unwrap_or_else(|| element(&root, side, &[], Vec::new()))))
            })
            .collect();
        let border = element(&root, "border", &[], children);
        let id = self.find_or_add(sheet, "borders", border);
        if digits(xf.attribute(None, "borderId")).unwrap_or(0) as usize == id {
            return Ok(anchor);
        }
        let xf = set_attr(&xf, "borderId", &id.to_string());
        let xf = flagged(sheet, &xf, &[Aspect::Border]);
        let before = sheet.count();
        let index = sheet.derived(xf);
        self.added += sheet.count() - before;
        Ok(index)
    }

    /// The index of an item equal to `wanted` in the list `container` (`fonts`, `fills`,
    /// `borders`), or its own once appended.
    fn find_or_add(&mut self, sheet: &mut StyleSheet, container: &'static str, wanted: Element) -> usize {
        let tag = &container[..container.len() - 1];
        let items: Vec<Arc<Element>> = sheet
            .container(container)
            .map(|(_, c)| places(c, tag).map(|(_, x)| Arc::clone(x)).collect())
            .unwrap_or_default();
        let keys = self.keys.entry(container).or_insert_with(|| {
            let mut keys = HashMap::new();
            for (at, item) in items.iter().enumerate() {
                keys.entry(canonical(item)).or_insert(at);
            }
            keys
        });
        let key = canonical(&wanted);
        if let Some(&found) = keys.get(&key) {
            return found;
        }
        let (at, parent) = made_container(sheet, container);
        let place = places(&parent, tag)
            .last()
            .map_or(parent.children().len(), |(at, _)| at + 1);
        let mut grown = insert_child(&parent, place, Node::Element(Arc::new(wanted)));
        if grown.attribute(None, "count").is_some() || grown.child_elements().count() > 1 {
            grown = set_attr(&grown, "count", &(items.len() + 1).to_string());
        }
        sheet.root = Arc::new(replace_child(&sheet.root, at, Node::Element(Arc::new(grown))));
        sheet.changed = true;
        keys.insert(key, items.len());
        items.len()
    }
}

impl WorkbookWriter {
    /// The `cellStyleXfs` index of the cell style named `name` (as the file names it, case
    /// aside, or a built-in style by its English name); `Err` with the refusal's detail (the
    /// names the workbook has) where it has none.
    ///
    /// # Errors
    /// The style part's XML error; a workbook without cell formats.
    pub fn cell_style(&mut self, name: &str) -> Result<Result<u32, String>, SheetsError> {
        let sheet = self.style_sheet()?.ok_or_else(no_formats)?;
        let mut found: Vec<(String, u32, Option<u32>)> = Vec::new();
        if let Some((_, styles)) = sheet.container("cellStyles") {
            for (_, node) in places(styles, "cellStyle") {
                let Some(xf) = digits(node.attribute(None, "xfId")) else {
                    continue;
                };
                found.push((
                    node.attribute(None, "name").unwrap_or_default().to_owned(),
                    xf,
                    digits(node.attribute(None, "builtinId")),
                ));
            }
        }
        let wanted = ooxml_base::pystr::casefold(name.trim_matches(ooxml_base::pystr::py_space));
        if !wanted.is_empty() {
            if let Some((_, xf, _)) = found.iter().find(|(s, _, _)| ooxml_base::pystr::casefold(s) == wanted) {
                return Ok(Ok(*xf));
            }
            let english = |id: u32| BUILTIN_STYLE_NAMES.iter().find(|(b, _)| *b == id).map(|(_, n)| *n);
            if let Some((_, xf, _)) = found.iter().find(|(_, _, builtin)| {
                builtin
                    .and_then(english)
                    .is_some_and(|n| ooxml_base::pystr::casefold(n) == wanted)
            }) {
                return Ok(Ok(*xf));
            }
        }
        let names: Vec<&str> = found.iter().take(MAX_STYLE_NAMES).map(|(s, _, _)| s.as_str()).collect();
        Ok(Err(format!(
            "the workbook has no cell style {}; it has: {}",
            ooxml_base::pyfmt::repr_str(name),
            if names.is_empty() {
                "none".to_owned()
            } else {
                names.join(", ")
            }
        )))
    }
}

/// `text` as a number when it is all ASCII digits.
fn digits(text: Option<&str>) -> Option<u32> {
    text.filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|t| t.parse().ok())
}

/// An element's identity, its children's order aside where the schema leaves it free (a
/// font's parts): name, attributes, text, children (0.1's `_canonical`).
fn canonical(node: &Element) -> String {
    let mut attributes: Vec<(String, String)> = node
        .attributes()
        .iter()
        .map(|a| (clark(&a.name), a.value.to_string()))
        .collect();
    attributes.sort();
    let text: String = node
        .children()
        .iter()
        .take_while(|n| n.as_element().is_none())
        .filter_map(Node::as_text)
        .collect();
    let mut children: Vec<String> = node.child_elements().map(|c| canonical(c)).collect();
    if node.name().local() == "font" {
        children.sort();
    }
    format!(
        "({:?},{attributes:?},{:?},[{}])",
        node.name().local(),
        text.trim_matches(ooxml_base::pystr::py_space),
        children.join(",")
    )
}

fn clark(name: &QName) -> String {
    match name.namespace() {
        Some(ns) => format!("{{{ns}}}{}", name.local()),
        None => name.local().to_owned(),
    }
}

/// The list `container` of the style sheet, made in its schema place when it has none: its
/// place among the root's children and itself.
fn made_container(sheet: &mut StyleSheet, container: &str) -> (usize, Element) {
    if let Some((at, found)) = sheet.container(container) {
        return (at, (**found).clone());
    }
    let later = SHEET_ORDER
        .iter()
        .position(|n| *n == container)
        .and_then(|i| SHEET_ORDER.get(i + 1..))
        .unwrap_or(&[]);
    let place = sheet
        .root
        .children()
        .iter()
        .position(|n| n.as_element().is_some_and(|e| later.contains(&e.name().local())))
        .unwrap_or(sheet.root.children().len());
    let made = element(&sheet.root, container, &[], Vec::new());
    sheet.root = Arc::new(insert_child(&sheet.root, place, Node::Element(Arc::new(made.clone()))));
    sheet.changed = true;
    (place, made)
}

/// A number format's id: a built-in code's, the workbook's own format of that code, or one
/// added from 164 (0.1's `number_format_id`).
fn number_format_id(sheet: &mut StyleSheet, code: &str) -> u32 {
    if let Some((_, id)) = BUILTIN_CODES.iter().find(|(c, _)| *c == code) {
        return *id;
    }
    let mut used: Vec<u32> = Vec::new();
    if let Some((_, container)) = sheet.container("numFmts") {
        for (_, node) in places(container, "numFmt") {
            if let Some(id) = digits(node.attribute(None, "numFmtId")) {
                used.push(id);
                if node.attribute(None, "formatCode") == Some(code) {
                    return id;
                }
            }
        }
    }
    let (at, container) = made_container(sheet, "numFmts");
    let number = used.iter().copied().max().unwrap_or(0).max(163) + 1;
    let node = element(
        &sheet.root,
        "numFmt",
        &[("numFmtId", &number.to_string()), ("formatCode", code)],
        Vec::new(),
    );
    let grown = insert_child(&container, container.children().len(), Node::Element(Arc::new(node)));
    let grown = set_attr(&grown, "count", &places(&grown, "numFmt").count().to_string());
    sheet.root = Arc::new(replace_child(&sheet.root, at, Node::Element(Arc::new(grown))));
    sheet.changed = true;
    number
}

/// The list `container`'s item `id` names (by `xf`'s attribute `attribute`), or `None`.
fn item(sheet: &StyleSheet, container: &str, xf: &Element, attribute: &str) -> Option<Element> {
    let number = digits(xf.attribute(None, attribute)).unwrap_or(0) as usize;
    let tag = &container[..container.len() - 1];
    sheet
        .container(container)
        .and_then(|(_, c)| places(c, tag).nth(number).map(|(_, x)| (**x).clone()))
}

/// The font `xf` has with `wanted` applied (0.1's `_font`).
fn font_of(sheet: &StyleSheet, xf: &Element, wanted: &FontSpec) -> Element {
    let font = item(sheet, "fonts", xf, "fontId");
    let mut parts: Vec<(String, Element)> = Vec::new();
    if let Some(font) = &font {
        for child in font.child_elements() {
            let tag = child.name().local().to_owned();
            match parts.iter_mut().find(|(t, _)| *t == tag) {
                Some(slot) => slot.1 = (**child).clone(),
                None => parts.push((tag, (**child).clone())),
            }
        }
    }
    let root = &sheet.root;
    let put = |parts: &mut Vec<(String, Element)>, tag: &str, attribute: Option<(&str, &str)>| {
        let node = element(root, tag, attribute.as_slice(), Vec::new());
        match parts.iter_mut().find(|(t, _)| t == tag) {
            Some(slot) => slot.1 = node,
            None => parts.push((tag.to_owned(), node)),
        }
    };
    let drop = |parts: &mut Vec<(String, Element)>, tag: &str| parts.retain(|(t, _)| t != tag);
    for (tag, on) in [("b", wanted.bold), ("i", wanted.italic)] {
        match on {
            Some(true) => put(&mut parts, tag, None),
            Some(false) => drop(&mut parts, tag),
            None => {}
        }
    }
    if let Some(colour) = &wanted.color {
        put(&mut parts, "color", Some(("rgb", colour)));
    }
    if let Some(size) = wanted.size {
        put(&mut parts, "sz", Some(("val", &number_text(size))));
    }
    if let Some(name) = &wanted.name {
        let same = parts
            .iter()
            .find(|(t, _)| t == "name")
            .is_some_and(|(_, n)| n.attribute(None, "val") == Some(name.as_str()));
        if !same {
            put(&mut parts, "name", Some(("val", name)));
            // a theme font's binding would show the theme's font, and the family is the face's
            for gone in ["scheme", "family", "charset"] {
                drop(&mut parts, gone);
            }
        }
    }
    let mut children: Vec<Node> = Vec::new();
    for tag in FONT_ORDER {
        if let Some(at) = parts.iter().position(|(t, _)| t == tag) {
            children.push(Node::Element(Arc::new(parts.remove(at).1)));
        }
    }
    children.extend(parts.into_iter().map(|(_, e)| Node::Element(Arc::new(e))));
    element(root, "font", &[], children)
}

/// A solid fill of `colour` as Excel writes it (measured).
fn solid_fill(root: &Element, colour: &str) -> Element {
    let pattern = element(
        root,
        "patternFill",
        &[("patternType", "solid")],
        vec![
            Node::Element(Arc::new(element(root, "fgColor", &[("rgb", colour)], Vec::new()))),
            Node::Element(Arc::new(element(root, "bgColor", &[("indexed", "64")], Vec::new()))),
        ],
    );
    element(root, "fill", &[], vec![Node::Element(Arc::new(pattern))])
}

/// `side` drawn with `line` unless it is drawn already.
fn set_default<'a>(sides: &mut Vec<(&'a str, &'a BorderLine)>, side: &'static str, line: &'a BorderLine) {
    if !sides.iter().any(|(s, _)| *s == side) {
        sides.push((side, line));
    }
}

/// The border `xf` has with `wanted` applied; `None` where no side is asked (an outline of
/// a cell inside the target) (0.1's `_border`).
fn border_of(sheet: &StyleSheet, xf: &Element, wanted: &[(BorderSides, BorderLine)], edges: Edges) -> Option<Element> {
    let mut sides: Vec<(&str, &BorderLine)> = Vec::new();
    for (which, line) in wanted {
        match which {
            BorderSides::All => {
                for side in ["left", "right", "top", "bottom"] {
                    set_default(&mut sides, side, line);
                }
            }
            BorderSides::Outline => {
                for side in ["top", "bottom", "left", "right"] {
                    if edges.has(side) {
                        set_default(&mut sides, side, line);
                    }
                }
            }
            BorderSides::Side(side) => match sides.iter_mut().find(|(s, _)| s == side) {
                Some(slot) => slot.1 = line,
                None => sides.push((side, line)),
            },
        }
    }
    if sides.is_empty() {
        return None;
    }
    let root = &sheet.root;
    let border = item(sheet, "borders", xf, "borderId");
    let mut present: Vec<(String, Element)> = Vec::new();
    if let Some(border) = &border {
        for child in border.child_elements() {
            let tag = child.name().local().to_owned();
            match present.iter_mut().find(|(t, _)| *t == tag) {
                Some(slot) => slot.1 = (**child).clone(),
                None => present.push((tag, (**child).clone())),
            }
        }
    }
    for (side, line) in sides {
        let node = if line.style == "none" {
            element(root, side, &[], Vec::new())
        } else {
            let colour = match &line.color {
                None => element(root, "color", &[("indexed", "64")], Vec::new()),
                Some(rgb) => element(root, "color", &[("rgb", rgb)], Vec::new()),
            };
            element(
                root,
                side,
                &[("style", &line.style)],
                vec![Node::Element(Arc::new(colour))],
            )
        };
        match present.iter_mut().find(|(t, _)| t == side) {
            Some(slot) => slot.1 = node,
            None => present.push((side.to_owned(), node)),
        }
    }
    let mut children: Vec<Node> = Vec::new();
    for side in BORDER_SIDES {
        let node = match present.iter().position(|(t, _)| t == side) {
            Some(at) => present.remove(at).1,
            None => element(root, side, &[], Vec::new()),
        };
        children.push(Node::Element(Arc::new(node)));
    }
    children.extend(present.into_iter().map(|(_, e)| Node::Element(Arc::new(e))));
    let attributes: Vec<Attribute> = border.map(|b| b.attributes().to_vec()).unwrap_or_default();
    let made = element(root, "border", &[], children);
    Some(with_attributes(&made, attributes))
}

/// `xf` with its alignment's asked parts changed (0.1's `_alignment`).
fn with_alignment(root: &Element, xf: &Element, spec: &FormatSpec) -> Element {
    let found = places(xf, "alignment").next().map(|(at, a)| (at, Arc::clone(a)));
    let mut values: Vec<(String, String)> = found
        .as_ref()
        .map(|(_, a)| {
            a.attributes()
                .iter()
                .map(|x| (x.name.local().to_owned(), x.value.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let put = |values: &mut Vec<(String, String)>, name: &str, value: Option<&str>| match value {
        Some(value) => match values.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = value.to_owned(),
            None => values.push((name.to_owned(), value.to_owned())),
        },
        None => values.retain(|(n, _)| n != name),
    };
    if let Some(h) = &spec.horizontal {
        put(&mut values, "horizontal", Some(h));
    }
    if let Some(v) = &spec.vertical {
        put(&mut values, "vertical", Some(v));
    }
    if let Some(wrap) = spec.wrap {
        put(&mut values, "wrapText", wrap.then_some("1"));
    }
    if values.iter().any(|(n, v)| n == "horizontal" && v == "general") {
        put(&mut values, "horizontal", None);
    }
    let mut xf = match &found {
        Some((at, _)) => remove_child(xf, *at),
        None => xf.clone(),
    };
    if !values.is_empty() {
        let mut ordered: Vec<(&str, &str)> = Vec::new();
        for name in ALIGNMENT_ORDER {
            if let Some((n, v)) = values.iter().find(|(n, _)| n == name) {
                ordered.push((n, v));
            }
        }
        for (n, v) in &values {
            if !ALIGNMENT_ORDER.contains(&n.as_str()) {
                ordered.push((n, v));
            }
        }
        xf = with_xf_child(&xf, element(root, "alignment", &ordered, Vec::new()));
    }
    xf
}

/// Whether an attribute reads as true, `default` where it is left out.
fn on(value: Option<&str>, default: bool) -> bool {
    value.map_or(default, |v| {
        matches!(
            v.trim_matches(ooxml_base::pystr::py_space).to_lowercase().as_str(),
            "1" | "true"
        )
    })
}

/// A format's protection: (locked, hidden).
fn protection(xf: &Element) -> (bool, bool) {
    places(xf, "protection").next().map_or((true, false), |(_, p)| {
        (
            on(p.attribute(None, "locked"), true),
            on(p.attribute(None, "hidden"), false),
        )
    })
}

/// `xf` with its protection's `locked` and `hidden` set where given (0.1's `_protection`).
fn with_protection(root: &Element, xf: &Element, locked: Option<bool>, hidden: Option<bool>) -> Element {
    let (was_locked, was_hidden) = protection(xf);
    let (locked, hidden) = (locked.unwrap_or(was_locked), hidden.unwrap_or(was_hidden));
    let mut xf = match places(xf, "protection").next() {
        Some((at, _)) => remove_child(xf, at),
        None => xf.clone(),
    };
    if !locked || hidden {
        let mut attributes: Vec<(&str, &str)> = Vec::new();
        if !locked {
            attributes.push(("locked", "0"));
        }
        if hidden {
            attributes.push(("hidden", "1"));
        }
        xf = with_xf_child(&xf, element(root, "protection", &attributes, Vec::new()));
    }
    xf
}

/// `xf` with `child` put in its schema place: alignment before protection before extLst
/// (18.8.45; 0.1's `_insert_xf_child`).
fn with_xf_child(xf: &Element, child: Element) -> Element {
    const ORDER: [&str; 3] = ["alignment", "protection", "extLst"];
    let rank = ORDER.iter().position(|n| *n == child.name().local()).unwrap_or(0);
    let place = xf.children().iter().position(|n| {
        n.as_element()
            .and_then(|e| ORDER.iter().position(|o| *o == e.name().local()))
            .is_some_and(|r| r > rank)
    });
    insert_child(xf, place.unwrap_or(xf.children().len()), Node::Element(Arc::new(child)))
}

/// `xf` with the cell style `style`'s parts it includes, and its `xfId`; `None` where the
/// workbook has no such style format (0.1's `_apply_style`).
fn apply_style(sheet: &StyleSheet, xf: &Element, style: u32) -> Option<Element> {
    let source = sheet
        .container("cellStyleXfs")
        .and_then(|(_, c)| places(c, "xf").nth(style as usize).map(|(_, x)| Arc::clone(x)))?;
    let mut xf = xf.clone();
    for aspect in ASPECTS {
        let flag = source
            .attribute(None, &format!("apply{}", aspect.name()))
            .unwrap_or("1");
        if matches!(
            flag.trim_matches(ooxml_base::pystr::py_space).to_lowercase().as_str(),
            "0" | "false"
        ) {
            continue; // the style leaves it out
        }
        if let Some(id) = aspect.id() {
            xf = set_attr(&xf, id, source.attribute(None, id).unwrap_or("0"));
            continue;
        }
        let tag = if aspect == Aspect::Alignment {
            "alignment"
        } else {
            "protection"
        };
        loop {
            let found = places(&xf, tag).next().map(|(at, _)| at);
            let Some(at) = found else { break };
            xf = remove_child(&xf, at);
        }
        if aspect == Aspect::Protection {
            let (locked, hidden) = protection(&source);
            xf = with_protection(&sheet.root, &xf, Some(locked), Some(hidden));
        } else if let Some((_, given)) = places(&source, "alignment").next() {
            if !given.attributes().is_empty() {
                xf = with_xf_child(&xf, (**given).clone());
            }
        }
    }
    Some(set_attr(&xf, "xfId", &style.to_string()))
}

/// One part of a format, as compared for its `apply*` flag (0.1's `_part`).
fn part(xf: &Element, aspect: Aspect) -> String {
    if let Some(id) = aspect.id() {
        return xf.attribute(None, id).unwrap_or("0").to_owned();
    }
    if aspect == Aspect::Protection {
        return format!("{:?}", protection(xf));
    }
    let mut attributes: Vec<(String, String)> = places(xf, "alignment")
        .next()
        .map(|(_, a)| {
            a.attributes()
                .iter()
                .map(|x| (clark(&x.name), x.value.to_string()))
                .collect()
        })
        .unwrap_or_default();
    attributes.sort();
    format!("{attributes:?}")
}

/// `xf` with each changed part's `apply*` flag `1` where it differs from its cell style's,
/// left out where the same, and its attributes in the order Excel writes them (0.1's
/// `_flags`).
fn flagged(sheet: &StyleSheet, xf: &Element, changed: &[Aspect]) -> Element {
    let style = digits(xf.attribute(None, "xfId")).and_then(|i| {
        sheet
            .container("cellStyleXfs")
            .and_then(|(_, c)| places(c, "xf").nth(i as usize).map(|(_, x)| Arc::clone(x)))
    });
    let mut xf = xf.clone();
    for aspect in changed {
        let flag = format!("apply{}", aspect.name());
        let same = style.as_ref().is_some_and(|s| part(&xf, *aspect) == part(s, *aspect));
        xf = if same {
            super::nodes::without_attr(&xf, &flag)
        } else {
            set_attr(&xf, &flag, "1")
        };
    }
    let mut attributes: Vec<Attribute> = xf.attributes().to_vec();
    let mut ordered: Vec<Attribute> = Vec::new();
    for name in XF_ORDER {
        if let Some(at) = attributes
            .iter()
            .position(|a| a.name.namespace().is_none() && a.name.local() == name)
        {
            ordered.push(attributes.remove(at));
        }
    }
    ordered.extend(attributes);
    with_attributes(&xf, ordered)
}

fn set_attr(element: &Element, local: &str, value: &str) -> Element {
    super::nodes::with_attr(element, local, value)
}

fn with_attributes(element: &Element, attributes: Vec<Attribute>) -> Element {
    let head = element.head();
    element.with_head(ooxml_xml::Head {
        name: head.name.clone(),
        namespaces: head.namespaces.clone(),
        attributes: attributes.into(),
    })
}
