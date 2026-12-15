//! Owns: a worksheet's comments (xlsx-agent 0.1.43's `read/comments.py` and
//! `Workbook.comments`): the notes its comments part holds, by cell ([`Comment`]).
//!
//! A worksheet relates to at most one comments part (ECMA-376 Part 1, §18.7), which lists its
//! `authors` and its `commentList`: each `comment` with the cell it is on (`ref`), its author
//! (`authorId`, an index into the authors) and its `text`, a string item read as a shared
//! string's is (rich runs joined, phonetic runs dropped). Excel's threaded comments
//! ([MS-XLSX]) are written beside a comment in this part too, which carries the thread as
//! text; that is what is read, and such a comment is marked `threaded`. The VML drawing that
//! shows a comment is presentation only and is not read.
//!
//! Must not: give a comment's author or text anywhere but a result that asked for it.

use super::{decode_xstring, SheetEntry};
use crate::cells::area_of;
use crate::items::{is_main, leading_text};
use crate::{Cell, SheetsError, Workbook};
use ooxml_opc::Relationship;
use ooxml_xml::Element;
use std::collections::HashSet;

/// One comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// The cell it is on.
    pub cell: Cell,
    /// Its author's name (`None` when the part names none).
    pub author: Option<String>,
    /// Its text, rich runs flattened.
    pub text: String,
    /// Whether it is the plain form of a threaded comment.
    pub threaded: bool,
}

impl Workbook {
    /// The comments of `sheet` (its comments part), in the file's order, redacted.
    ///
    /// # Errors
    /// The sheet's relationships, or a comments part's XML error.
    pub fn comments(&self, sheet: &SheetEntry) -> Result<Vec<Comment>, SheetsError> {
        let Some(part) = sheet.part.as_deref() else {
            return Ok(Vec::new());
        };
        let rels = self.package().relationships(part)?;
        let mut seen = HashSet::new();
        let unique: Vec<&Relationship> = rels
            .iter()
            .filter(|r| seen.insert(r.id.as_str()))
            .filter_map(|r| rels.get(&r.id))
            .collect();
        let held = |rel: &&Relationship, kind: &str| {
            !rel.external
                && rel.rel_type.rsplit('/').next() == Some(kind)
                && rel.target_part.as_deref().is_some_and(|p| self.package().has_part(p))
        };
        let mut threaded = HashSet::new();
        for rel in unique.iter().filter(|r| held(r, "threadedComment")) {
            let Some(tree) = rel
                .target_part
                .as_deref()
                .map(|p| self.package().tree(p))
                .transpose()?
                .flatten()
            else {
                continue;
            };
            for node in tree.root().child_elements() {
                if let Some(area) = node.attribute(None, "ref").and_then(area_of) {
                    threaded.insert(area.first);
                }
            }
        }
        let Some(rel) = unique.iter().find(|r| held(r, "comments")) else {
            return Ok(Vec::new());
        };
        let Some(tree) = rel
            .target_part
            .as_deref()
            .map(|p| self.package().tree(p))
            .transpose()?
            .flatten()
        else {
            return Ok(Vec::new());
        };
        let redact = |text: String| match self.redacted(&text) {
            std::borrow::Cow::Owned(changed) => changed,
            std::borrow::Cow::Borrowed(_) => text,
        };
        Ok(read_comments(tree.root(), &threaded)
            .into_iter()
            .map(|c| Comment {
                author: c.author.map(redact),
                text: redact(c.text),
                ..c
            })
            .collect())
    }
}

/// The comments of a comments part's root, in the file's order; a comment whose `ref` is not
/// one cell (or a range's first cell) is left out. `threaded`: the cells of the sheet's
/// threaded comments.
fn read_comments(root: &Element, threaded: &HashSet<Cell>) -> Vec<Comment> {
    let mut authors: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for child in root.child_elements() {
        if is_main(child, "authors") {
            authors = child
                .child_elements()
                .filter(|n| is_main(n, "author"))
                .map(|n| leading_text(n).unwrap_or_default())
                .collect();
        } else if is_main(child, "commentList") {
            for node in child.child_elements().filter(|n| is_main(n, "comment")) {
                let Some(area) = node.attribute(None, "ref").and_then(area_of) else {
                    continue;
                };
                let author = node
                    .attribute(None, "authorId")
                    .and_then(index)
                    .and_then(|at| authors.get(at).cloned());
                let text = node
                    .child_elements()
                    .find(|t| is_main(t, "text"))
                    .map(|t| item_text(t))
                    .unwrap_or_default();
                out.push(Comment {
                    cell: area.first,
                    author,
                    text,
                    threaded: threaded.contains(&area.first),
                });
            }
        }
    }
    out
}

/// A string item's text as 0.1's `item_text` reads it: its `t` children's and its runs' `t`
/// joined, in order (a phonetic run left out), the `_xHHHH_` escapes decoded.
pub(crate) fn item_text(item: &Element) -> String {
    let mut out = String::new();
    for child in item.child_elements() {
        if is_main(child, "t") {
            out.push_str(&leading_text(child).unwrap_or_default());
        } else if is_main(child, "r") {
            for grand in child.child_elements().filter(|g| is_main(g, "t")) {
                out.push_str(&leading_text(grand).unwrap_or_default());
            }
        }
    }
    decode_xstring(&out)
}

/// `authorId` as 0.1 reads it: Python's `int`, never below 0.
fn index(text: &str) -> Option<usize> {
    ooxml_base::pystr::py_int(text).and_then(|n| usize::try_from(n).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(xml: &str) -> ooxml_xml::Tree {
        ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).expect("well formed")
    }

    #[test]
    fn comments_by_cell_with_authors_and_runs() {
        let tree = root(
            r#"<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><authors><author>Ann</author></authors><commentList><comment ref="B2" authorId="0"><text><r><t>Check </t></r><r><t>this</t></r><rPh><t>x</t></rPh></text></comment><comment ref="C3:D4" authorId="7"><text><t>a_x0041_</t></text></comment><comment ref="bad"><text><t>no</t></text></comment></commentList></comments>"#,
        );
        let threaded: HashSet<Cell> = [Cell { row: 3, column: 3 }].into_iter().collect();
        let found = read_comments(tree.root(), &threaded);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].author.as_deref(), Some("Ann"));
        assert_eq!(found[0].text, "Check this");
        assert!(!found[0].threaded);
        assert_eq!(found[1].cell, Cell { row: 3, column: 3 });
        assert_eq!(found[1].author, None);
        assert_eq!(found[1].text, "aA");
        assert!(found[1].threaded);
    }
}
