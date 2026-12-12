//! Owns: the comments and hyperlinks of the sheets a read gives, by cell, read only when
//! asked for (0.1's `_Annotations`), and what a cell gives of them ([`Annotations::add`],
//! 0.1's `_cell`): a comment's author and text, a link's `url` or `location`, each text cut
//! at the page's length.
//!
//! Must not: give a comment or a link anywhere but the cell it is on.

use crate::call::BookCall;
use ooxml_sheets::book::Comment;
use ooxml_sheets::source::Link;
use ooxml_sheets::{Area, Cell};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The comments and hyperlinks of the sheets read, by the sheet as an address writes it and
/// the cell.
#[derive(Debug, Default)]
pub(crate) struct Annotations {
    comments: HashMap<(String, Cell), Comment>,
    /// The links over one cell.
    links: HashMap<(String, Cell), Link>,
    /// The links over more than one, in the file's order.
    spans: Vec<(String, Link)>,
}

impl Annotations {
    /// The comments (with `comments`) and hyperlinks (with `hyperlinks`) of `sheets` (each
    /// its name and its written form); the first of two on one cell kept.
    pub(crate) fn read(
        call: &BookCall<'_>,
        sheets: &[(String, String)],
        comments: bool,
        hyperlinks: bool,
    ) -> Result<Annotations, ooxml_sheets::source::SourceError> {
        let mut out = Annotations::default();
        if !comments && !hyperlinks {
            return Ok(out);
        }
        for (name, written) in sheets {
            let Some(sheet) = call.book.sheets().iter().find(|s| s.name == *name) else {
                continue;
            };
            if comments {
                for comment in call.book.comments(sheet)? {
                    out.comments.entry((written.clone(), comment.cell)).or_insert(comment);
                }
            }
            if hyperlinks && sheet.holds_cells() {
                let facts = call.sources.facts(call.book, sheet, call.settings)?;
                for link in call.regions.hyperlinks(call.book, sheet, &facts)? {
                    let area = link.link.area;
                    if area.first == area.last {
                        out.links.entry((written.clone(), area.first)).or_insert(link);
                    } else {
                        out.spans.push((written.clone(), link));
                    }
                }
            }
        }
        Ok(out)
    }

    /// The link over `cell` of `sheet`: one over it alone, else the first over a range
    /// holding it.
    fn link(&self, sheet: &str, cell: Cell) -> Option<&Link> {
        if let Some(found) = self.links.get(&(sheet.to_owned(), cell)) {
            return Some(found);
        }
        self.spans
            .iter()
            .find(|(written, link)| {
                let area = link.link.area;
                written == sheet
                    && (area.first.row..=area.last.row).contains(&cell.row)
                    && (area.first.column..=area.last.column).contains(&cell.column)
            })
            .map(|(_, link)| link)
    }

    /// The cells of `sheet` (as an address writes it) inside `within` that hold a comment or
    /// a link, in reading order: a link over several cells by the first of them inside
    /// `within`.
    pub(crate) fn cells(&self, sheet: &str, within: Area) -> Vec<Cell> {
        let rows = within.first.row..=within.last.row;
        let columns = within.first.column..=within.last.column;
        let inside = |cell: &Cell| rows.contains(&cell.row) && columns.contains(&cell.column);
        let mut out: Vec<Cell> = self
            .comments
            .keys()
            .chain(self.links.keys())
            .filter(|(written, cell)| written == sheet && inside(cell))
            .map(|(_, cell)| *cell)
            .collect();
        for (written, link) in &self.spans {
            let area = link.link.area;
            let first = Cell {
                row: area.first.row.max(within.first.row),
                column: area.first.column.max(within.first.column),
            };
            if written == sheet && first.row <= area.last.row && first.column <= area.last.column && inside(&first) {
                out.push(first);
            }
        }
        out.sort_by_key(|c| (c.row, c.column));
        out.dedup();
        out
    }

    /// `out` (a cell at `place`) with its comment and link, their texts cut at `cap`;
    /// whether any was cut (a link's place is cut without saying so, as 0.1 did).
    pub(crate) fn add(&self, place: &(String, Cell), out: &mut Map<String, Value>, cap: Option<usize>) -> bool {
        let mut cut = false;
        let over = |text: &str| cap.is_some_and(|cap| text.chars().count() > cap);
        let kept = |text: &str| match cap {
            Some(cap) => text.chars().take(cap).collect::<String>(),
            None => text.to_owned(),
        };
        if let Some(comment) = self.comments.get(place) {
            let mut note = Map::new();
            note.insert(
                "author".into(),
                comment.author.as_deref().map_or(Value::Null, Value::from),
            );
            if over(&comment.text) {
                note.insert("text".into(), Value::from(kept(&comment.text)));
                note.insert("length".into(), Value::from(comment.text.chars().count()));
                cut = true;
            } else {
                note.insert("text".into(), Value::from(comment.text.as_str()));
            }
            out.insert("comment".into(), Value::Object(note));
        }
        if self.links.is_empty() && self.spans.is_empty() {
            return cut;
        }
        if let Some(link) = self.link(&place.0, place.1) {
            let mut target = Map::new();
            if let Some(url) = &link.url {
                if over(url) {
                    target.insert("url_length".into(), Value::from(url.chars().count()));
                    target.insert("url".into(), Value::from(kept(url)));
                    cut = true;
                } else {
                    target.insert("url".into(), Value::from(url.as_str()));
                }
            }
            if let Some(location) = &link.link.location {
                target.insert("location".into(), Value::from(kept(location)));
            }
            out.insert("link".into(), Value::Object(target));
        }
        cut
    }
}
