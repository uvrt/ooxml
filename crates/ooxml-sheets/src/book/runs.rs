//! Owns: a text's formatted runs as xlsx-agent 0.1 reads them, for its Markdown: a string
//! item's rich runs (`ooxml_edit.sheets.rich_runs`: each `r` of the item, any namespace, its
//! `t`s' text and its `rPr`'s `b`, `i` and `strike`), the shared-string table's read once
//! (`SharedStrings._read_rich`: an item with a SpreadsheetML `r`), escapes decoded and the
//! workbook's redaction applied (`_redacted`).
//!
//! Must not: write Markdown (`ooxml-markdown` and the tools do).

use super::{decode_xstring, once, Workbook};
use crate::cells::{CellData, TextRuns, TypedCell};
use crate::items::{is_main, leading_text, local};
use crate::read::strings::read_items;
use crate::SheetsError;
use ooxml_markdown::runs::{merge, plain, Run};
use ooxml_xml::Element;
use std::sync::Arc;

/// Each shared item's rich runs, in the table's order (`None` for a plain item).
pub(crate) type RichTable = Arc<[Option<Arc<[Run]>>]>;

/// Whether a run property is on (ST_Boolean `val`, on when left out).
fn on(property: &Element) -> bool {
    let val = property.attribute(None, "val").unwrap_or("true").trim();
    val == "1" || val.eq_ignore_ascii_case("true")
}

/// A string item's runs with their marks, escapes decoded and alike neighbours joined;
/// `None` for an item with no run.
pub(crate) fn rich_runs(item: &Element) -> Option<Vec<Run>> {
    let mut runs = Vec::new();
    for child in item.child_elements().filter(|c| local(c) == "r") {
        let mut run = Run::default();
        let mut text = String::new();
        for grand in child.child_elements() {
            match local(grand) {
                "t" => text.push_str(&leading_text(grand).unwrap_or_default()),
                "rPr" => {
                    for property in grand.child_elements() {
                        match local(property) {
                            "b" => run.bold = on(property),
                            "i" => run.italic = on(property),
                            "strike" => run.strike = on(property),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        run.text = decode_xstring(&text);
        runs.push(run);
    }
    (!runs.is_empty()).then(|| merge(runs))
}

impl Workbook {
    /// The shared items' rich runs, read once.
    fn rich_strings(&self) -> Result<RichTable, SheetsError> {
        once(&self.rich_strings, || {
            let Some(part) = self.related("sharedStrings")? else {
                return Ok(Arc::from(Vec::new()));
            };
            let bytes = self.package.read(&part)?.unwrap_or_else(|| Arc::from(&[][..]));
            let mut items = Vec::new();
            read_items(&part, &bytes, &self.xml_limits, &mut |item| {
                let rich = item.child_elements().any(|c| is_main(c, "r"));
                items.push(rich.then(|| rich_runs(&item)).flatten().map(Arc::from));
            })?;
            Ok(Arc::from(items))
        })
    }

    /// Whether a cell's text may have rich runs (0.1's `SharedStrings.maybe_rich`): the
    /// shared-string table has a rich item, or there is no table (a cell's own inline text
    /// may).
    ///
    /// # Errors
    /// The shared-string table's XML error.
    pub fn maybe_rich(&self) -> Result<bool, SheetsError> {
        if self.related("sharedStrings")?.is_none() {
            return Ok(true);
        }
        Ok(self.rich_strings()?.iter().any(Option::is_some))
    }

    /// A text cell's runs as its Markdown is written from (0.1's `text_markdown` input): its
    /// rich runs, redacted as 0.1 redacts them (each run's text, or the whole text as one
    /// unmarked run where a term crosses runs); its text as one unmarked run otherwise
    /// (already redacted). Empty for a cell that is not text.
    ///
    /// # Errors
    /// The shared-string table's XML error.
    pub fn text_runs(&self, cell: &TypedCell) -> Result<Vec<Run>, SheetsError> {
        let CellData::Text(text) = &cell.v else {
            return Ok(Vec::new());
        };
        let rich = match &cell.rich {
            Some(TextRuns::Shared(index)) => self.rich_strings()?.get(*index).cloned().flatten(),
            Some(TextRuns::Inline(runs)) => Some(runs.clone()),
            None => None,
        };
        Ok(match rich {
            Some(runs) => self.redacted_runs(&runs),
            None => merge([Run::plain(text)]),
        })
    }

    /// `runs` redacted (0.1's `_redacted`).
    fn redacted_runs(&self, runs: &[Run]) -> Vec<Run> {
        if self.redaction.is_none() {
            return runs.to_vec();
        }
        let whole = self.redacted(&plain(runs)).into_owned();
        let shown = merge(runs.iter().map(|run| Run {
            text: self.redacted(&run.text).into_owned(),
            ..run.clone()
        }));
        if plain(&shown) == whole {
            shown
        } else {
            merge([Run::plain(&whole)])
        }
    }
}
