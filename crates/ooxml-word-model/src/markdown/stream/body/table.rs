//! Owns: a body table read from the stream. A table whose XML is at most [`TABLE_HOLD`] is
//! held whole and read as a whole reading reads it. A larger one is read in row windows:
//! rows are held up to [`TABLE_HOLD`] of their XML and a window ends only before a row none
//! of whose cells continues a vertical merge (so a merge, and the tracked changes Accept All
//! makes of it, is always read whole); each window is read as a whole reading reads a table
//! of the table's properties and those rows, its cells' table-style regions counted in the
//! whole table. Each window's rows go on the table written before them where both are GFM
//! with the same columns and column alignments, or both HTML with the same columns; else
//! that table ends and another starts.
//!
//! Must not: hold more of a table than [`TABLE_HOLD`] and the rows of one merge.

use super::Body;
use crate::docx::tables::{leading_header_rows, own_rows, row_cells};
use crate::ids::W;
use crate::markdown::read::{build, table_piece, Placed, Record, TablePiece};
use crate::markdown::render::render_table;
use crate::markdown::stream::source::Window;
use crate::view::View;
use ooxml_markdown::supply::Frame as Framed;
use ooxml_xml::{Children, Element, Head, Node, Token, XmlError};
use std::sync::Arc;

/// The most XML of a table held at once, in bytes: a table up to this size is read whole;
/// past it, its rows are read in windows of about this size (a merge's rows held together
/// whatever their size).
pub(crate) const TABLE_HOLD: usize = 1 << 20;

/// What the rows written so far of a table read in windows are.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Written {
    Gfm {
        columns: usize,
        aligns: Vec<Option<String>>,
    },
    Html {
        columns: usize,
    },
}

/// A table being read: held by the body between the windows it writes.
pub(super) struct TableRead {
    head: Arc<Head>,
    path: Box<[u32]>,
    /// `w:tblPr`, `w:tblGrid`: every window holds them.
    properties: Vec<Node>,
    held: Vec<Node>,
    held_bytes: usize,
    windows: usize,
    /// The table's rows in the view before the window.
    before: usize,
    headers: usize,
    /// The table written so far, and its lines.
    written: Option<(Written, usize)>,
}

impl Body<'_> {
    /// A `w:tbl` whose start tag (`head`) was read last, at `path`: read through its end
    /// and written (paragraphs whose marks join it into its first cell).
    pub(super) fn table(&mut self, head: Head, path: Vec<u32>, out: &mut String) -> Result<(), XmlError> {
        self.pending_bytes = 0;
        let joins = std::mem::take(&mut self.pending);
        let path: Box<[u32]> = path.into_boxed_slice();
        self.reading.join_into(&self.part, path.clone(), joins);
        self.break_group(out);
        let table = TableRead {
            head: Arc::new(head),
            path,
            properties: Vec::new(),
            held: Vec::new(),
            held_bytes: 0,
            windows: 0,
            before: 0,
            headers: 0,
            written: None,
        };
        self.table_rows(table, out)
    }

    /// The rows of `table` read on, from the scanner's place, until a window of them is
    /// written (the table then waits in `self.table` for the next call: its window's
    /// Markdown goes out before more rows are read) or the table ends.
    pub(super) fn table_rows(&mut self, mut table: TableRead, out: &mut String) -> Result<(), XmlError> {
        loop {
            let at = self.scan.offset();
            match self.scan.next()? {
                Some(Token::Start(_)) => {}
                Some(Token::End) | None => break,
                Some(_) => continue,
            }
            let element = Arc::new(self.scan.element()?);
            let size = self.scan.offset().saturating_sub(at);
            self.counters.window_peak = self.scan.window_peak().unwrap_or(0);
            let named = |local: &str| element.name().is(Some(W), local);
            if table.held.is_empty() && table.windows == 0 && (named("tblPr") || named("tblGrid")) {
                table.properties.push(Node::Element(element));
                continue;
            }
            let cut = table.held_bytes + size > self.table_hold && !table.held.is_empty() && cuts_before(&element);
            if cut {
                self.window(&mut table, false, out);
            }
            table.held.push(Node::Element(element));
            table.held_bytes += size;
            self.counters.table_held = self.counters.table_held.max(table.held_bytes);
            if cut {
                self.table = Some(table);
                return Ok(());
            }
        }
        self.window(&mut table, true, out);
        self.last_list = None;
        Ok(())
    }

    /// The rows held read and written: the whole table where it is `last` and the first
    /// window, else a window of it.
    fn window(&mut self, table: &mut TableRead, last: bool, out: &mut String) {
        let mut children = table.properties.clone();
        children.append(&mut table.held);
        table.held_bytes = 0;
        let element = Arc::new(Element::from_head(
            Arc::clone(&table.head),
            Children::from_vec(children),
        ));
        let placed = Placed {
            element,
            path: table.path.clone(),
        };
        if let Some(anchors) = self.anchors.as_mut() {
            anchors.read(&placed.element);
        }
        let kept: Vec<Arc<Element>> = own_rows(&placed.element)
            .into_iter()
            .map(|(row, _)| row)
            .filter(|row| !View::Final.removes_row(row))
            .collect();
        // the paragraphs of the rows read, in their cells (nested tables' too)
        self.counters.paragraphs += kept
            .iter()
            .map(|row| crate::parts::descendants(row, W, "p").len())
            .sum::<usize>();
        if table.windows == 0 {
            table.headers = leading_header_rows(&kept.iter().map(|r| &**r).collect::<Vec<_>>());
        }
        let whole = last && table.windows == 0;
        let window = (!whole).then_some(Window {
            before: table.before,
            rows: last.then_some(table.before + kept.len()),
            headers: table.headers,
        });
        let part = self.part.clone();
        self.reading.source_mut().set_block(&part, vec![placed.clone()], window);
        let records = self.reading.table_with(&part, &placed, None);
        let start = out.len();
        if whole {
            let blocks = build(&mut self.reading, &records, false);
            for block in &blocks {
                self.block(block, out);
            }
        } else {
            let continued = table.windows > 0;
            for record in records {
                match record {
                    Record::Table(mut found) => {
                        if continued {
                            found.header_rows = 0;
                        }
                        let piece = table_piece(&mut self.reading, &found, continued);
                        self.piece(table, piece, found.columns, out);
                    }
                    other => {
                        self.close(table, out);
                        let blocks = build(&mut self.reading, &[other], false);
                        for block in &blocks {
                            self.block(block, out);
                        }
                    }
                }
            }
            if last {
                self.close(table, out);
            }
        }
        self.reading.source_mut().set_current(Vec::new());
        self.place_markers(out, start);
        table.windows += 1;
        table.before += kept.len();
    }

    /// A window's table written: its rows on the table before where they agree, else a
    /// table of its own.
    fn piece(&mut self, table: &mut TableRead, piece: TablePiece, columns: usize, out: &mut String) {
        let (lines, kind) = match piece {
            TablePiece::Gfm(gfm) => {
                let aligns = gfm.aligns.clone();
                (render_table(&gfm), Written::Gfm { columns, aligns })
            }
            TablePiece::Html(html) => (
                html.split('\n').map(str::to_owned).collect::<Vec<_>>(),
                Written::Html { columns },
            ),
        };
        let html = matches!(kind, Written::Html { .. });
        let joined = table.written.as_ref().is_some_and(|(before, _)| *before == kind);
        // a GFM table's rows after its header and delimiter lines; an HTML table's between
        // its `<table>` and `</table>`
        let end = lines.len().saturating_sub(usize::from(html));
        let from = match (joined, html) {
            (false, _) => 0,
            (true, true) => 1,
            (true, false) => 2,
        };
        if !joined {
            self.close(table, out);
            self.writer.begin_block();
            table.written = Some((kind, 0));
        }
        let rows: Vec<String> = lines.get(from..end).unwrap_or_default().to_vec();
        if let Some((_, count)) = table.written.as_mut() {
            *count += rows.len();
        }
        self.lines(rows, out);
        self.ended(out, if html { Framed::HtmlCell } else { Framed::GfmCell });
    }

    /// The table written so far ends.
    fn close(&mut self, table: &mut TableRead, out: &mut String) {
        let Some((kind, mut count)) = table.written.take() else {
            return;
        };
        if matches!(kind, Written::Html { .. }) {
            self.lines(vec!["</table>".to_owned()], out);
            count += 1;
        }
        self.writer.end_block(count);
        self.closed(out);
    }
}

/// Whether a window may end before `element`, a child of a table: it is a row (or holds
/// rows) none of whose cells continues a vertical merge, as either side of a tracked
/// change has it.
fn cuts_before(element: &Arc<Element>) -> bool {
    let rows: Vec<Arc<Element>> = if element.name().is(Some(W), "tr") {
        vec![Arc::clone(element)]
    } else {
        own_rows(element).into_iter().map(|(row, _)| row).collect()
    };
    !rows.is_empty()
        && rows
            .iter()
            .all(|row| row_cells(row).iter().all(|(cell, _)| !continues(cell)))
}

/// Whether a cell's properties (or those a tracked change records) continue a vertical
/// merge.
fn continues(cell: &Element) -> bool {
    let merge_continues = |properties: &Element| {
        properties
            .find(Some(W), "vMerge")
            .is_some_and(|m| !matches!(m.attribute(Some(W), "val"), Some("restart")))
    };
    let Some(properties) = cell.find(Some(W), "tcPr") else {
        return false;
    };
    merge_continues(properties)
        || properties
            .find(Some(W), "tcPrChange")
            .and_then(|c| c.find(Some(W), "tcPr"))
            .is_some_and(|p| merge_continues(p))
}
