//! Owns: a cell written at the model level, as ooxml-edit's `Worksheet.write` writes it
//! ([`SheetEdit::write`]): text, a number, a boolean, a formula with or without its saved
//! value, or nothing, with or without a format; what the cell already holds left alone; a
//! formula replaced or written noted, for the calculation chain to go; a cell's format set
//! alone ([`SheetEdit::set_style`]); and a shared formula's group found and its master taken
//! out of it, its members' formulas kept ([`SheetEdit::shared_group`],
//! [`SheetEdit::release_shared`]).
//!
//! Rich text (E5-1b): runs, each with the cell's font and its own marks ([`RichRun`], the
//! item as `rich` builds it), a shared string of runs or an inline one.
//!
//! Must not: evaluate a formula, or move one's references itself (the caller's translator
//! does, as ooxml-edit's caller's lexer does).

use super::super::nodes::{
    append_child, element, insert_child, places, replace_child, text_element, text_nodes, with_attr, without_attr,
};
use super::super::rich::{rich_item, same_item, RichRun};
use super::super::strings::Strings;
use super::super::styles::StyleSheet;
use super::{shared, SheetEdit};
use crate::items::{child, leading_text};
use crate::sheet::read_cell;
use crate::{Area, Cell, SheetsError, Value, MAX_COLUMN, MAX_ROW};
use ooxml_xml::{Atom, Element, Node};
use std::sync::Arc;

/// The most characters a cell holds.
pub const MAX_TEXT: usize = 32_767;

/// A formula's saved value, as written.
#[derive(Debug, Clone, PartialEq)]
pub enum Cached {
    /// A number.
    Number(f64),
    /// Text (`t="str"`).
    Text(String),
    /// A boolean.
    Bool(bool),
}

/// What a cell is given at the model level.
#[derive(Debug, Clone, PartialEq)]
pub enum CellWrite {
    /// Nothing: the value goes, the cell's format stays.
    Blank,
    /// Text, stored as a shared string (inline without a table), whatever it looks like.
    Text(String),
    /// A finite number.
    Number(f64),
    /// A boolean.
    Bool(bool),
    /// A formula (its text, without `=`) and the value to save with it, if any.
    Formula {
        /// The formula's text.
        text: String,
        /// The saved value.
        cached: Option<Cached>,
    },
    /// Rich text: runs, each with the cell's font and its own marks.
    Rich(Vec<RichRun>),
}

impl From<&super::super::Write> for CellWrite {
    fn from(value: &super::super::Write) -> CellWrite {
        match value {
            super::super::Write::Blank => CellWrite::Blank,
            super::super::Write::Text(text) => CellWrite::Text(text.clone()),
            super::super::Write::Number(number) => CellWrite::Number(*number),
        }
    }
}

/// A shared formula's group: its `si`, its master (the first cell holding its text), the
/// text, the master's `ref`, and every member in the order of the sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedGroup {
    /// The group's `si`.
    pub si: String,
    /// The cell holding the text.
    pub master: Cell,
    /// The formula's text.
    pub text: String,
    /// The master's `ref`, when it reads as a range.
    pub area: Option<Area>,
    /// Every member, the master among them, in the order of the sheet.
    pub members: Vec<Cell>,
}

/// A cell's format, as ooxml-edit reads `s` (digits only, else 0).
fn style_of(node: &Element) -> u32 {
    node.attribute(None, "s")
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

pub(super) fn checked(cell: Cell, value: &CellWrite) -> Result<(), SheetsError> {
    if !(1..=MAX_ROW).contains(&cell.row) || !(1..=MAX_COLUMN).contains(&cell.column) {
        return Err(SheetsError::InvalidWrite(format!(
            "row {}, column {} is outside the sheet",
            cell.row, cell.column
        )));
    }
    let text = |t: &str| {
        let length = t.chars().count();
        if length > MAX_TEXT {
            return Err(SheetsError::InvalidWrite(format!(
                "text of {length} characters is longer than a cell holds ({MAX_TEXT})"
            )));
        }
        Ok(())
    };
    let number = |n: f64| {
        if !n.is_finite() {
            return Err(SheetsError::InvalidWrite(format!("{n} is not a finite number")));
        }
        Ok(())
    };
    match value {
        CellWrite::Rich(runs) => text(&runs.iter().map(|r| r.text.as_str()).collect::<String>()),
        CellWrite::Text(t)
        | CellWrite::Formula {
            cached: Some(Cached::Text(t)),
            ..
        } => text(t),
        CellWrite::Number(n)
        | CellWrite::Formula {
            cached: Some(Cached::Number(n)),
            ..
        } => number(*n),
        _ => Ok(()),
    }
}

impl SheetEdit {
    /// Write `value` into `cell`, with the format `style` (`None` keeps the cell's); whether
    /// anything changed (ooxml-edit's `Worksheet.write`). Writing what the cell holds already
    /// changes nothing; a blank with no format given to a cell holding nothing else removes
    /// it. Rich text's runs take the font of the format the cell has once written (`styles`').
    ///
    /// # Errors
    /// A position off the grid, text over [`MAX_TEXT`] characters, a number that is not
    /// finite, or the master of a shared formula other cells use
    /// ([`SheetsError::SharedFormula`]); nothing is changed then.
    pub(crate) fn write(
        &mut self,
        cell: Cell,
        value: &CellWrite,
        style: Option<u32>,
        strings: &mut Option<Strings>,
        styles: Option<&StyleSheet>,
    ) -> Result<bool, SheetsError> {
        checked(cell, value)?;
        let normalised = normalised(value)?;
        let value = normalised.as_ref();
        let found = self.find(cell)?;
        let built = match value {
            CellWrite::Rich(runs) => {
                let effective = style.unwrap_or_else(|| found.as_ref().map_or(0, |(_, _, n)| style_of(n)));
                Some(self.rich(runs, effective, strings.as_ref(), styles))
            }
            _ => None,
        };
        let built = built.as_ref();
        match &found {
            None if matches!(value, CellWrite::Blank) && style.unwrap_or(0) == 0 => return Ok(false),
            None => {}
            Some((_, _, node)) => {
                let same = self.is(node, value, strings.as_ref(), built)?;
                if same && style.is_none_or(|s| style_of(node) == s) {
                    return Ok(false);
                }
                if !same {
                    check_formula(node)?;
                }
            }
        }
        let was_string = found
            .as_ref()
            .is_some_and(|(_, _, n)| n.attribute(None, "t") == Some("s"));
        let created = found.is_none();
        // a new cell is made whole, then put in its row once
        let (at, node) = match found {
            Some((place, at, node)) => (Some((place, at)), node),
            None => {
                let reference = cell.reference()?;
                (None, Arc::new(self.bare_cell(cell, &[("r", reference.as_str())])?))
            }
        };
        let mut written = (*node).clone();
        if let Some(style) = style {
            if style_of(&written) != style {
                written = if style == 0 {
                    without_attr(&written, "s")
                } else {
                    with_attr(&written, "s", &style.to_string())
                };
            }
        }
        if !self.is(&written, value, strings.as_ref(), built)? {
            written = self.put(&written, value, strings, built);
        }
        let emptied = matches!(value, CellWrite::Blank)
            && written.attribute(None, "s").is_none()
            && written.child_elements().next().is_none();
        let filled = !matches!(value, CellWrite::Blank);
        let is_string = !emptied && written.attribute(None, "t") == Some("s");
        self.string_cells += i64::from(is_string) - i64::from(was_string);
        match at {
            // a cell made is never emptied: a blank without a format makes none
            None => {
                let (place, _, placed) = self.place(cell, written)?;
                let row = self
                    .row(place)
                    .cloned()
                    .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
                self.note_plain(cell, (filled, created, emptied), &placed, &row, &node);
            }
            Some((place, at)) => {
                let row = self
                    .row(place)
                    .cloned()
                    .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
                self.note_plain(cell, (filled, created, emptied), &written, &row, &node);
                if emptied {
                    self.take_out(place, at)?;
                } else {
                    self.put_row(place, replace_child(&row, at, Node::Element(Arc::new(written))));
                }
            }
        }
        self.changed = true;
        Ok(true)
    }

    /// The string item rich text's `runs` are written as in a cell of format `style`.
    fn rich(&self, runs: &[RichRun], style: u32, strings: Option<&Strings>, styles: Option<&StyleSheet>) -> Element {
        let font = styles.and_then(|s| s.font(style));
        let parent = strings.map_or(&*self.root, Strings::parent);
        rich_item(parent, font.as_deref(), runs)
    }

    /// Whether `node` holds exactly `value`, stored as the same kind (`_is`): a formula as
    /// the same plain formula, with its saved value when one is given; rich text as the
    /// same runs (`built`, its item).
    fn is(
        &self,
        node: &Element,
        value: &CellWrite,
        strings: Option<&Strings>,
        built: Option<&Element>,
    ) -> Result<bool, SheetsError> {
        let formula = child(node, "f");
        if let (CellWrite::Rich(_), Some(built)) = (value, built) {
            let item = match node.attribute(None, "t") {
                Some("s") => child(node, "v")
                    .and_then(leading_text)
                    .and_then(|t| ooxml_base::pystr::py_int(&t))
                    .and_then(|i| strings.and_then(|s| s.item(i)))
                    .map(|e| (**e).clone()),
                Some("inlineStr") => child(node, "is").cloned(),
                _ => None,
            };
            return Ok(formula.is_none() && item.is_some_and(|item| same_item(&item, built)));
        }
        if let CellWrite::Formula { text, cached } = value {
            let Some(formula) = formula else { return Ok(false) };
            if formula.attribute(None, "t").unwrap_or("normal") != "normal"
                || leading_text(formula).unwrap_or_default() != *text
            {
                return Ok(false);
            }
            return match cached {
                None => Ok(true),
                Some(Cached::Number(n)) => self.holds_value(node, &CellWrite::Number(*n), strings, true),
                Some(Cached::Text(t)) => self.holds_value(node, &CellWrite::Text(t.clone()), strings, true),
                Some(Cached::Bool(b)) => self.holds_value(node, &CellWrite::Bool(*b), strings, true),
            };
        }
        if formula.is_some() {
            return Ok(false);
        }
        self.holds_value(node, value, strings, false)
    }

    /// Whether `node` holds `value` already (`_holds`; `cached`: as a formula's result,
    /// where text is `t="str"`).
    pub(super) fn holds_value(
        &self,
        node: &Element,
        value: &CellWrite,
        strings: Option<&Strings>,
        cached: bool,
    ) -> Result<bool, SheetsError> {
        let current = read_cell(node, &self.part, &|index| shared(strings, index))?;
        let kind = node.attribute(None, "t");
        Ok(match value {
            // A shared string the table lacks reads as no value, but is not a blank cell.
            CellWrite::Blank => current.is_none() && !(kind == Some("s") && child(node, "v").is_some()),
            CellWrite::Bool(b) => kind == Some("b") && current == Some(Value::Bool(*b)),
            CellWrite::Text(text) => {
                let kinds: &[&str] = if cached { &["str"] } else { &["s", "inlineStr", "str"] };
                let rich = match kind {
                    Some("s") => child(node, "v")
                        .and_then(leading_text)
                        .and_then(|t| ooxml_base::pystr::py_int(&t))
                        .is_some_and(|i| strings.is_some_and(|s| s.is_rich(i))),
                    Some("inlineStr") => child(node, "is").is_some_and(|item| child(item, "r").is_some()),
                    _ => false,
                };
                !rich && kind.is_some_and(|k| kinds.contains(&k)) && current == Some(Value::Text(text.clone()))
            }
            CellWrite::Number(number) => {
                kind.unwrap_or("n") == "n"
                    && matches!(current, Some(Value::Number(v) | Value::Integer(v)) if v == *number)
            }
            CellWrite::Formula { .. } | CellWrite::Rich(_) => false,
        })
    }

    /// `node` holding `value` instead of what it holds -- formula, value, type (`_put`).
    fn put(
        &mut self,
        node: &Element,
        value: &CellWrite,
        strings: &mut Option<Strings>,
        built: Option<&Element>,
    ) -> Element {
        let mut written = node.clone();
        if matches!(value, CellWrite::Formula { .. }) || child(&written, "f").is_some() {
            let found = places(&written, "f").next().map(|(at, _)| at);
            if let Some(at) = found {
                written = super::super::nodes::remove_child(&written, at);
            }
            self.formulas_changed = true;
        }
        let kept: Vec<Node> = written
            .children()
            .iter()
            .filter(|n| {
                !n.as_element()
                    .is_some_and(|e| crate::items::is(e, "v") || crate::items::is(e, "is"))
            })
            .cloned()
            .collect();
        written = without_attr(&written.with_children(ooxml_xml::Children::from_vec(kept)), "t");
        let cached = match value {
            CellWrite::Formula { text, cached } => {
                let formula = element(&written, "f", &[], text_nodes(text));
                written = insert_child(&written, 0, Node::Element(Arc::new(formula)));
                match cached {
                    None => return written,
                    Some(Cached::Number(n)) => CellWrite::Number(*n),
                    Some(Cached::Bool(b)) => CellWrite::Bool(*b),
                    Some(Cached::Text(t)) => {
                        written = with_attr(&written, "t", "str");
                        return before_extensions(&written, element(&written, "v", &[], text_nodes(t)));
                    }
                }
            }
            other => other.clone(),
        };
        let text = match &cached {
            CellWrite::Blank | CellWrite::Formula { .. } => return written,
            CellWrite::Rich(_) => {
                let Some(item) = built else { return written };
                match strings.as_mut() {
                    Some(table) => {
                        written = with_attr(&written, "t", "s");
                        table.add_rich(item.clone()).to_string()
                    }
                    None => {
                        written = with_attr(&written, "t", "inlineStr");
                        let inline = element(&written, "is", &[], item.children().iter().cloned().collect());
                        return before_extensions(&written, inline);
                    }
                }
            }
            CellWrite::Bool(b) => {
                written = with_attr(&written, "t", "b");
                if *b {
                    "1".to_owned()
                } else {
                    "0".to_owned()
                }
            }
            CellWrite::Text(t) => match strings.as_mut() {
                Some(table) => {
                    written = with_attr(&written, "t", "s");
                    table.add(t).to_string()
                }
                None => {
                    written = with_attr(&written, "t", "inlineStr");
                    let inline = element(
                        &written,
                        "is",
                        &[],
                        vec![Node::Element(Arc::new(text_element(&written, t)))],
                    );
                    return before_extensions(&written, inline);
                }
            },
            CellWrite::Number(n) => ooxml_base::pyfmt::number_text(*n),
        };
        let raw = element(&written, "v", &[], vec![Node::Text(Atom::from(text.as_str()))]);
        before_extensions(&written, raw)
    }

    /// Give `cell` the format `style`, its value and formula untouched; whether anything
    /// changed (ooxml-edit's `set_style`). A position without a cell gets one holding only
    /// the format; format 0 given to a cell holding nothing else removes it.
    ///
    /// # Errors
    /// A position off the grid, or a reference that cannot be read.
    pub(crate) fn set_style(&mut self, cell: Cell, style: u32) -> Result<bool, SheetsError> {
        self.not_plain();
        checked(cell, &CellWrite::Blank)?;
        let (place, at, node) = match self.find(cell)? {
            None if style == 0 => return Ok(false),
            None => {
                let reference = cell.reference()?;
                self.create(cell, &[("r", reference.as_str())])?
            }
            Some(found) if style_of(&found.2) == style => return Ok(false),
            Some(found) => found,
        };
        let written = if style == 0 {
            without_attr(&node, "s")
        } else {
            with_attr(&node, "s", &style.to_string())
        };
        let bare = written.child_elements().next().is_none()
            && written.attributes().iter().all(|a| matches!(a.name.local(), "r" | "t"));
        if style == 0 && bare {
            self.take_out(place, at)?;
        } else {
            let row = self
                .row(place)
                .cloned()
                .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
            self.put_row(place, replace_child(&row, at, Node::Element(Arc::new(written))));
        }
        self.changed = true;
        Ok(true)
    }

    /// The shared formula group `cell` is a member of (`shared_group`); `None` for a cell
    /// with no formula or a normal one, or a group whose master is not there.
    ///
    /// # Errors
    /// A reference that cannot be read.
    pub(crate) fn shared_group(&mut self, cell: Cell) -> Result<Option<SharedGroup>, SheetsError> {
        let Some((_, _, node)) = self.find(cell)? else {
            return Ok(None);
        };
        let Some(si) = child(&node, "f")
            .filter(|f| f.attribute(None, "t") == Some("shared"))
            .and_then(|f| f.attribute(None, "si"))
            .map(str::to_owned)
        else {
            return Ok(None);
        };
        // every row is scanned: the staged ones go into sheetData first
        self.flush()?;
        let mut members = Vec::new();
        let mut master: Option<(Cell, Arc<Element>)> = None;
        for (number, place) in self.rows.iter().collect::<Vec<_>>() {
            let Some(row) = self.row(place).cloned() else { continue };
            for (column, _, other) in super::cells(&row)? {
                let Some(found) = child(&other, "f") else { continue };
                if found.attribute(None, "t") != Some("shared") || found.attribute(None, "si") != Some(si.as_str()) {
                    continue;
                }
                let position = Cell {
                    row: u32::try_from(number).unwrap_or(0),
                    column,
                };
                members.push(position);
                if master.is_none() && leading_text(found).is_some_and(|t| !t.is_empty()) {
                    master = Some((position, Arc::new(found.clone())));
                }
            }
        }
        let Some((at, formula)) = master else { return Ok(None) };
        let area = formula
            .attribute(None, "ref")
            .filter(|r| !r.is_empty())
            .and_then(|r| Area::parse(r).ok());
        Ok(Some(SharedGroup {
            si,
            master: at,
            text: leading_text(&formula).unwrap_or_default(),
            area,
            members,
        }))
    }

    /// Take the master `cell` out of its shared formula group, every other member keeping
    /// its formula (`release_shared`); the cells whose formula changed (none for a cell that
    /// is no master). `translate(text, rows, columns)` is the master's formula moved by a
    /// member's offset; `written` the members about to be written, left alone.
    ///
    /// # Errors
    /// `translate`'s refusal (before anything changes), or a reference that cannot be read.
    pub(crate) fn release_shared(
        &mut self,
        cell: Cell,
        translate: &dyn Fn(&str, i64, i64) -> Result<String, SheetsError>,
        written: &[Cell],
    ) -> Result<Vec<Cell>, SheetsError> {
        let Some(group) = self.shared_group(cell)? else {
            return Ok(Vec::new());
        };
        if group.master != cell {
            return Ok(Vec::new());
        }
        let others: Vec<Cell> = group
            .members
            .iter()
            .copied()
            .filter(|m| *m != cell && !written.contains(m))
            .collect();
        let offset = |m: &Cell| {
            (
                i64::from(m.row) - i64::from(cell.row),
                i64::from(m.column) - i64::from(cell.column),
            )
        };
        let move_to = |m: &Cell| {
            let (rows, columns) = offset(m);
            translate(&group.text, rows, columns)
        };
        let mut moved: Vec<(Cell, String)> = Vec::new();
        let mut regular = false;
        let mut span = None;
        if let Some(first) = others.first() {
            moved.push((*first, move_to(first)?));
            let top = Cell {
                row: others.iter().map(|m| m.row).min().unwrap_or(first.row),
                column: others.iter().map(|m| m.column).min().unwrap_or(first.column),
            };
            let bottom = Cell {
                row: others.iter().map(|m| m.row).max().unwrap_or(first.row),
                column: others.iter().map(|m| m.column).max().unwrap_or(first.column),
            };
            regular = top == *first;
            span = Some(Area {
                first: top,
                last: bottom,
            });
            if !regular {
                moved = others
                    .iter()
                    .map(|m| Ok((*m, move_to(m)?)))
                    .collect::<Result<_, SheetsError>>()?;
            }
        }
        let mut changed = vec![cell];
        self.rewrite_formula(cell, |f| plain(f, &group.text))?;
        if regular {
            if let (Some((first, text)), Some(span)) = (moved.first(), span) {
                let reference = span.reference()?;
                self.rewrite_formula(*first, |f| with_attr(&with_text(f, text), "ref", &reference))?;
                changed.push(*first);
            }
        } else {
            for (member, text) in &moved {
                self.rewrite_formula(*member, |f| plain(f, text))?;
                changed.push(*member);
            }
        }
        self.formulas_changed = true;
        self.changed = true;
        Ok(changed)
    }

    /// `cell`'s formula replaced by `change` of it.
    fn rewrite_formula(&mut self, cell: Cell, change: impl Fn(&Element) -> Element) -> Result<(), SheetsError> {
        self.not_plain();
        let Some((place, at, node)) = self.find(cell)? else {
            return Ok(());
        };
        let Some((index, formula)) = places(&node, "f").next() else {
            return Ok(());
        };
        let written = replace_child(&node, index, Node::Element(Arc::new(change(formula))));
        let row = self
            .row(place)
            .cloned()
            .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
        self.put_row(place, replace_child(&row, at, Node::Element(Arc::new(written))));
        Ok(())
    }
}

/// `value` as written: a formula's one leading `=` taken off (ooxml-edit's `Formula`).
///
/// # Errors
/// A formula without text.
fn normalised(value: &CellWrite) -> Result<std::borrow::Cow<'_, CellWrite>, SheetsError> {
    let CellWrite::Formula { text, cached } = value else {
        return Ok(std::borrow::Cow::Borrowed(value));
    };
    let text = text.strip_prefix('=').unwrap_or(text);
    if text.trim_matches(ooxml_base::pystr::py_space).is_empty() {
        return Err(SheetsError::InvalidWrite(
            "a formula needs text; write a blank for a blank cell".to_owned(),
        ));
    }
    Ok(std::borrow::Cow::Owned(CellWrite::Formula {
        text: text.to_owned(),
        cached: cached.clone(),
    }))
}

/// A cell holding the master of a shared formula other cells use is refused
/// (`_check_formula`).
fn check_formula(node: &Element) -> Result<(), SheetsError> {
    if let Some(formula) = child(node, "f") {
        if formula.attribute(None, "t") == Some("shared")
            && formula.attribute(None, "ref").is_some_and(|r| !r.is_empty())
        {
            return Err(SheetsError::SharedFormula {
                cell: node.attribute(None, "r").unwrap_or("?").to_owned(),
                reference: formula.attribute(None, "ref").unwrap_or_default().to_owned(),
                si: formula.attribute(None, "si").map(str::to_owned),
            });
        }
    }
    Ok(())
}

/// A formula `f` with its text replaced.
fn with_text(formula: &Element, text: &str) -> Element {
    let kept: Vec<Node> = formula
        .children()
        .iter()
        .filter(|n| !matches!(n, Node::Text(_)))
        .cloned()
        .collect();
    let mut children = text_nodes(text);
    children.extend(kept);
    formula.with_children(ooxml_xml::Children::from_vec(children))
}

/// A shared formula's `f` made a normal one holding `text` (`_plain`).
fn plain(formula: &Element, text: &str) -> Element {
    let mut out = formula.clone();
    for name in ["t", "ref", "si"] {
        out = without_attr(&out, name);
    }
    with_text(&out, text)
}

/// `cell` with `child` appended, before its `extLst` if it has one.
fn before_extensions(cell: &Element, child: Element) -> Element {
    match places(cell, "extLst").next() {
        Some((at, _)) => insert_child(cell, at, Node::Element(Arc::new(child))),
        None => append_child(cell, child),
    }
}
