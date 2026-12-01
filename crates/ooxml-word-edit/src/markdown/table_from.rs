//! Owns: [`InsertTable`], a table of given cells written as a Markdown table is (docx-agent's
//! `_table_from`: `insert_blocks` of one table model) -- each cell's lines its literal text,
//! hard breaks between them, never read as Markdown -- with the table's record of where its
//! values came from kept under the id it is stamped with, in the same history step
//! (`keep_provenance`).
//!
//! Must not: decide what the cells or the record say (the tool that read the source does).

use super::{insertion, MarkdownInserted, Options, WriteMap};
use crate::policy::RevisionPolicy;
use crate::sink::EditSink;
use crate::{Result, WordDoc};
use ooxml_provenance::dumps;
use ooxml_store::{Command, Txn};
use ooxml_word_model::address::Place;
use ooxml_word_model::docx::provenance::{kind_of, Kind};
use ooxml_word_model::markdown::model::{Block, Inline, Table};
use serde_json::{Map, Value};

/// A table of given cells, written as a Markdown table is.
#[derive(Debug, Clone)]
pub struct InsertTable {
    /// The rows (a header row first, where `headed`), each cell as its lines.
    pub cells: Vec<Vec<Vec<String>>>,
    /// How many columns the table has.
    pub columns: usize,
    /// Whether the first row is a header row.
    pub headed: bool,
    /// `end`, `end:<story>`, `after:<id>`, `before:<id>` or `replace:<id>[..<id>]`.
    pub at: Place,
    /// The style each construct is written in (the table's, its cells').
    pub style_map: WriteMap,
    /// The table's record of where its values came from, kept under its id; `None`: none.
    pub record: Option<Map<String, Value>>,
    /// Untracked or tracked.
    pub policy: RevisionPolicy,
}

impl InsertTable {
    /// The table as the Markdown model holds one (`m.Table`): the header row's cells apart
    /// where it has one, no column aligned.
    fn blocks(&self) -> [Block; 1] {
        let inline = |lines: &Vec<String>| -> Vec<Inline> {
            let mut out = Vec::new();
            for (k, line) in lines.iter().enumerate() {
                if k > 0 {
                    out.push(Inline::Break);
                }
                if !line.is_empty() {
                    out.push(Inline::text(line.as_str()));
                }
            }
            out
        };
        let mut rows: Vec<Vec<Vec<Inline>>> = self.cells.iter().map(|row| row.iter().map(inline).collect()).collect();
        let header = if self.headed && !rows.is_empty() {
            rows.remove(0)
        } else {
            Vec::new()
        };
        [Block::Table(Table {
            header,
            rows,
            aligns: vec![None; self.columns],
            headed: self.headed,
        })]
    }
}

impl Command<WordDoc> for InsertTable {
    type Out = MarkdownInserted;
    type Error = crate::EditError;

    fn validate(&self, doc: &WordDoc) -> Result<()> {
        let docx = doc.docx()?;
        insertion::locate(doc, &docx, &self.at, &self.blocks()).map(|_| ())
    }

    fn prepare(&self, tx: &mut Txn<'_, WordDoc>) -> Result<MarkdownInserted> {
        let blocks = self.blocks();
        let out = {
            let mut sink = EditSink::new(tx, self.policy.clone());
            let out = insertion::insert(&mut sink, (&self.at, &self.style_map, &Options::default()), &blocks)?;
            crate::after::after_edit(&mut sink)?;
            out
        };
        let table = out.blocks.iter().find(|b| kind_of(b) == Some(Kind::Table));
        if let (Some(record), Some(table)) = (&self.record, table) {
            // the record is the document's bookkeeping, never a tracked change
            let mut sink = EditSink::new(tx, RevisionPolicy::Untracked);
            let text = dumps(&Value::Object(record.clone()));
            crate::provenance::store_record(&mut sink, "table", table, Some(&text))?;
        }
        Ok(out)
    }
}
