//! Owns: values written by reference into a deck's text, kept on their shape as pptx-agent
//! 0.1's text tools keep them (`tools/textfacts.py`): where a target's text is ([`Spot`]: a
//! shape's, or a table cell's, whose frame keeps the facts), where each value is in the text
//! an item writes ([`placed`], [`replaced_at`]), the shape's facts after the write
//! ([`Spot::written`]: `ooxml_slides::provenance::facts_written`, in the call's step; after its
//! whole text was written anew, [`replace_each`]), and a
//! table's source record after cells were written without a source ([`forget_cells`], 0.1's
//! `tables.forget_cells`). Speaker notes take the values but keep no facts.
//!
//! Must not: write a shape's text (the text tools do), or a tags part but through
//! `ooxml_slides::provenance::tags`.

use super::cells::table_of;
use super::styles::Paragraph;
use super::Found;
use crate::edit::Working;
use ooxml_drawingml::read::text::paragraph_text;
use ooxml_opc::name::rels_for;
use ooxml_provenance::facts::place;
use ooxml_slides::provenance::tags::{held, stored, stored_each, tags_part, value, FACTS_TAG, PROVENANCE_TAG};
use ooxml_slides::provenance::{after_cells, facts_written, Cell};
use ooxml_slides::reshape::shape_at;
use ooxml_slides::ShapeIndex;
use ooxml_tools::written::Written;
use ooxml_tools::ToolError;
use ooxml_xml::view::{child, local};
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Where an internal error says it came from.
const WHERE: &str = "tools-slides:facts";

/// Where a target's text is: a shape's, or the cell `cell` of a table's (0.1's `Spot`, for a
/// whole shape or cell).
pub(crate) struct Spot {
    part: String,
    local: String,
    cell: Option<Cell>,
}

/// The text of a text body: its paragraphs joined by `\n` (0.1's `TextFrame.text`).
pub(crate) fn body_text(body: Option<&Element>) -> String {
    body.map(|b| {
        b.child_elements()
            .filter(|p| local(p) == "p")
            .map(|p| paragraph_text(p))
            .collect::<Vec<_>>()
            .join("\n")
    })
    .unwrap_or_default()
}

/// The cell `(row, column)` of `table`.
fn cell_of(table: &Element, (row, column): Cell) -> Option<&Element> {
    let tr = table.child_elements().filter(|e| local(e) == "tr").nth(row)?;
    tr.child_elements()
        .filter(|e| local(e) == "tc")
        .nth(column)
        .map(|tc| &**tc)
}

/// The text a fact's place counts in: `shape`'s, or its table's `cell`'s (0.1's `text_of`);
/// `None` where there is none.
pub(crate) fn text_in(shape: &Element, cell: Option<Cell>) -> Option<String> {
    match cell {
        Some(cell) => table_of(shape)
            .and_then(|t| cell_of(t, cell))
            .map(|tc| body_text(child(tc, "txBody"))),
        None => Some(body_text(child(shape, "txBody"))),
    }
}

impl Spot {
    /// The text of the shape `local` of `part`, or of its table's `cell`.
    pub(crate) fn at(part: &str, local: &str, cell: Option<Cell>) -> Spot {
        Spot {
            part: part.to_owned(),
            local: local.to_owned(),
            cell,
        }
    }

    /// The text of `found`, or of its table's `cell`.
    pub(crate) fn of(found: &Found, cell: Option<Cell>) -> Spot {
        Spot {
            part: found.part.clone(),
            local: found.local.clone(),
            cell,
        }
    }

    /// The text a fact's place counts in, as the edit has left it (0.1's `text_of`); `None`
    /// where there is none.
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub(crate) fn text(&self, working: &mut Working) -> Result<Option<String>, ToolError> {
        working.reads_shape(&self.part, &self.local);
        let tree = working.tree(&self.part)?;
        let root = tree.root();
        let Some(shape) = ShapeIndex::of_part(root)
            .find(&self.local)
            .and_then(|f| shape_at(root, &f.path))
        else {
            return Ok(None);
        };
        Ok(text_in(shape, self.cell))
    }

    /// The target's text was written (`before`, the whole text it had): the facts `placed`
    /// (each with its offset in the target's text) kept, beside what the edit left of the
    /// old ones (0.1's `Spot.written`); whether that changed the record.
    ///
    /// # Errors
    /// As [`Working::tree`]; a tags part that cannot be written, as an internal error.
    pub(crate) fn written(
        &self,
        working: &mut Working,
        before: Option<&str>,
        placed: &[(usize, &Written)],
    ) -> Result<bool, ToolError> {
        let (Some(before), Some(after)) = (before, self.text(working)?) else {
            return Ok(false);
        };
        let new = facts_at(&after, placed);
        let kept = self.record(working, FACTS_TAG)?;
        let record = facts_written(kept.as_ref(), self.cell, before, &after, &new).filter(|record| *record != kept);
        if let Some(record) = &record {
            self.store(working, FACTS_TAG, record.as_ref())?;
        }
        Ok(record.is_some())
    }

    /// The record the tag `name` of the shape holds; `None` where it holds none (or an
    /// unreadable one, which is skipped as 0.1 skips it).
    pub(crate) fn record(&self, working: &mut Working, name: &str) -> Result<Option<Map<String, Value>>, ToolError> {
        working.reads_shape(&self.part, &self.local);
        working.tree(&self.part)?;
        let package = working.package_now()?;
        // the shape's tags part, found through the part's relationships
        working.depends_on(&rels_for(&self.part));
        if let Ok(Some(tags)) = tags_part(&package, &self.part, &self.local) {
            working.depends_on(&tags);
        }
        let held =
            value(&package, &self.part, &self.local, name).map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        Ok(held.as_deref().and_then(ooxml_provenance::record))
    }

    /// The tag `name` of the shape holding `record` (`None`: dropped), in the edit.
    pub(crate) fn store(
        &self,
        working: &mut Working,
        name: &str,
        record: Option<&Map<String, Value>>,
    ) -> Result<(), ToolError> {
        working.mutating(&self.part, &self.local)?;
        let text = record.map(|r| ooxml_provenance::dumps(&Value::Object(r.clone())));
        let package = working.package_now()?;
        let stored = stored(&package, &self.part, &self.local, name, text.as_deref())
            .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        working.adopt_stored(&stored)
    }
}

/// The whole text of each shape of `written` (by its local id in `part`) was written anew:
/// its facts kept (each with its offset in that text), and nothing of the record it had,
/// though a value of it may read as before; written only where that is another record: the
/// shapes it wrote.
///
/// # Errors
/// As [`Spot::written`].
pub(crate) fn replace_each<'s>(
    working: &mut Working,
    part: &str,
    written: &[(&'s str, Vec<(usize, &Written)>)],
) -> Result<Vec<&'s str>, ToolError> {
    let internal = |e: ooxml_slides::SlidesError| ToolError::internal(e.to_string(), WHERE);
    let tree = working.tree(part)?;
    let root = tree.root();
    let index = ShapeIndex::of_part(root);
    let package = working.package_now()?;
    let kept = held(&package, part, FACTS_TAG).map_err(internal)?;
    working.depends_on(&rels_for(part));
    let mut other: Vec<(&'s str, Option<String>)> = Vec::new();
    for (local, placed) in written {
        working.reads_shape(part, local);
        let shape = index.find(local).and_then(|f| shape_at(root, &f.path));
        let Some(after) = shape.and_then(|s| text_in(s, None)) else {
            continue;
        };
        let (tags, had) = kept.get(*local).map_or((None, None), |(t, v)| (Some(t), v.as_deref()));
        if let Some(tags) = tags {
            working.depends_on(tags);
        }
        let record = facts_written(None, None, "", &after, &facts_at(&after, placed)).flatten();
        if record != had.and_then(ooxml_provenance::record) {
            other.push((*local, record.map(|r| ooxml_provenance::dumps(&Value::Object(r)))));
        }
    }
    if other.is_empty() {
        return Ok(Vec::new());
    }
    working.mutating_each(part, other.iter().map(|(local, _)| *local))?;
    let values: Vec<(&str, Option<&str>)> = other.iter().map(|(local, text)| (*local, text.as_deref())).collect();
    let stored = stored_each(&working.package_now()?, part, FACTS_TAG, &values).map_err(internal)?;
    working.adopt_stored(&stored)?;
    Ok(other.into_iter().map(|(local, _)| local).collect())
}

/// The facts of `placed` as a record holds them, each with its place in `text`.
pub(super) fn facts_at(text: &str, placed: &[(usize, &Written)]) -> Vec<Value> {
    let fact = |(at, fact): &(usize, &Written)| {
        let (p, at) = place(text, *at);
        let mut record = fact.record.clone();
        record.insert("p".into(), Value::from(p));
        record.insert("at".into(), Value::from(at));
        Value::Object(record)
    };
    placed.iter().map(fact).collect()
}

/// The values of `written` by the field they were written into, for a call of many fields.
pub(crate) fn by_field(written: &[Written]) -> HashMap<&str, Vec<(usize, &Written)>> {
    let mut out: HashMap<&str, Vec<(usize, &Written)>> = HashMap::new();
    for fact in written {
        out.entry(&fact.field).or_default().push((fact.start, fact));
    }
    out
}

/// The values written into an item's text (`field`: `items[0]`), each with its offset in the
/// text the item writes: `text` as it is, `paragraphs` joined by `\n`, each paragraph its
/// runs' texts one after another (0.1's `placed`), or the `text` given in their place.
pub(crate) fn placed<'w>(
    written: &'w [Written],
    field: &str,
    paragraphs: Option<&[Paragraph]>,
) -> Vec<(usize, &'w Written)> {
    let at = |name: String| written.iter().filter(move |w| w.field == name);
    let mut out: Vec<(usize, &Written)> = at(format!("{field}.text")).map(|w| (w.start, w)).collect();
    let mut start = 0;
    for (j, paragraph) in paragraphs.unwrap_or_default().iter().enumerate() {
        let mut offset = start;
        let before = out.len();
        for (k, run) in paragraph.runs.iter().enumerate() {
            let name = format!("{field}.paragraphs[{j}].runs[{k}].text");
            out.extend(at(name).map(|w| (offset + w.start, w)));
            offset += run.text.chars().count();
        }
        if out.len() == before {
            out.extend(at(format!("{field}.paragraphs[{j}].text")).map(|w| (start + w.start, w)));
        }
        start = offset + 1;
    }
    out
}

/// Where each replacement starts in the new text (0.1's `_replaced_at`): `matches` are the
/// pattern's in the old text, in characters (a literal's empty ones left out); none for a
/// regular expression's replacement with groups (`\1`), whose length is not `replace`'s.
pub(crate) fn replaced_at(matches: &[(usize, usize)], replace: &str, regex: bool) -> Vec<usize> {
    if regex && replace.contains('\\') {
        return Vec::new();
    }
    let length = i64::try_from(replace.chars().count()).unwrap_or(i64::MAX);
    let mut delta: i64 = 0;
    let mut out = Vec::new();
    for (start, end) in matches {
        if !regex && end == start {
            continue;
        }
        let start_i = i64::try_from(*start).unwrap_or(0);
        out.push(usize::try_from(start_i + delta).unwrap_or(0));
        delta += length - (i64::try_from(*end).unwrap_or(0) - start_i);
    }
    out
}

/// Cells written without a source (`ppt_set_text`, `replace_text`): each table's source
/// record drops the columns written in its block (0.1's `forget_cells`,
/// `ooxml_slides::provenance::after_cells`), tables in the order first written.
///
/// # Errors
/// As [`Working::tree`].
pub(crate) fn forget_cells(working: &mut Working, written: &[(&Found, Cell)]) -> Result<(), ToolError> {
    let mut tables: Vec<(Spot, Vec<Cell>)> = Vec::new();
    for (found, cell) in written {
        match tables
            .iter_mut()
            .find(|(t, _)| t.part == found.part && t.local == found.local)
        {
            Some((_, cells)) => cells.push(*cell),
            None => tables.push((Spot::of(found, None), vec![*cell])),
        }
    }
    for (table, cells) in tables {
        working.reads_shape(&table.part, &table.local);
        let tree = working.tree(&table.part)?;
        let frame = ShapeIndex::of_part(tree.root())
            .find(&table.local)
            .and_then(|f| shape_at(tree.root(), &f.path))
            .is_some_and(|s| local(s) == "graphicFrame");
        if !frame {
            continue;
        }
        let record = table.record(working, PROVENANCE_TAG)?;
        let after = after_cells(record.as_ref(), &cells);
        if after != record {
            table.store(working, PROVENANCE_TAG, after.as_ref())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
