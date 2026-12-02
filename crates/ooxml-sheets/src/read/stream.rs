//! Owns: reading an element straight from the pull reader's events, with no tree built: its
//! text as lxml's `.text` holds it ([`lead`]), a string item's text as xlsx-agent 0.1 reads it
//! ([`item`]), and a sheet row's cells -- each `c` with its attributes, its last `v`'s and
//! `f`'s text and its last `is`'s text ([`RowCells`]).
//!
//! Each reader is called right after the element's start was handed out, and reads up to and
//! with its end; what it does not need inside is read past.
//!
//! Must not: type a value or say what a cell means (that is `cells`').

use crate::items::is_head;
use ooxml_xml::{Atom, Event, Head, Node, Pull, XmlError};
use std::sync::Arc;

/// The next event inside an element: its end comes before the reader runs out.
fn next(reader: &mut Pull<'_>) -> Result<Event, XmlError> {
    reader.next()?.ok_or(XmlError::Syntax {
        offset: 0,
        message: "premature end of data",
    })
}

/// Read past the rest of the element whose start was handed out, up to and with its end.
///
/// # Errors
/// The part's XML error.
pub(crate) fn skip(reader: &mut Pull<'_>) -> Result<(), XmlError> {
    let mut depth = 1usize;
    while depth > 0 {
        match next(reader)? {
            Event::Start(_) => depth += 1,
            Event::End => depth -= 1,
            Event::Node(_) => {}
        }
    }
    Ok(())
}

/// The element's text as lxml's `.text` holds it -- the text right after its start tag,
/// before any child node -- read up to and with its end; `None` when there is none.
///
/// # Errors
/// The part's XML error.
pub(crate) fn lead(reader: &mut Pull<'_>) -> Result<Option<Atom>, XmlError> {
    let mut text: Option<Atom> = None;
    loop {
        match next(reader)? {
            Event::Node(Node::Text(run)) => {
                text = Some(match text {
                    None => run,
                    Some(before) => Atom::from(format!("{before}{run}")),
                });
            }
            Event::End => break,
            Event::Start(_) => {
                skip(reader)?;
                skip(reader)?;
                break;
            }
            Event::Node(_) => {
                skip(reader)?;
                break;
            }
        }
    }
    Ok(text.filter(|t| !t.is_empty()))
}

/// A string item's text (a shared string's `si`, or a cell's `is`) as 0.1 reads it, before
/// its escapes are decoded: each child `t`'s text and each child run's `t`, in order, joined;
/// phonetic runs (`rPh`) left out. Read up to and with the item's end.
///
/// # Errors
/// The part's XML error.
pub(crate) fn item(reader: &mut Pull<'_>, out: &mut String) -> Result<(), XmlError> {
    loop {
        match next(reader)? {
            Event::End => return Ok(()),
            Event::Node(_) => {}
            Event::Start(head) if is_head(&head, "t") => push(out, lead(reader)?),
            Event::Start(head) if is_head(&head, "r") => loop {
                match next(reader)? {
                    Event::End => break,
                    Event::Node(_) => {}
                    Event::Start(head) if is_head(&head, "t") => push(out, lead(reader)?),
                    Event::Start(_) => skip(reader)?,
                }
            },
            Event::Start(_) => skip(reader)?,
        }
    }
}

fn push(out: &mut String, text: Option<Atom>) {
    if let Some(text) = text {
        out.push_str(&text);
    }
}

/// A `c` of a row, as read: its start tag, and the children the cell's value is read from.
#[derive(Debug)]
pub(crate) struct CellRead {
    /// The start tag (its `r`, `s` and `t`).
    pub(crate) head: Arc<Head>,
    /// The last `v`'s text (empty when it has none).
    pub(crate) v: Option<Atom>,
    /// The last `f`: its start tag and its text.
    pub(crate) f: Option<(Arc<Head>, Option<Atom>)>,
    /// The last `is`'s text, escapes not decoded.
    pub(crate) is: Option<String>,
}

impl CellRead {
    /// The value of the cell's attribute `local` (no namespace), if present.
    pub(crate) fn attribute(&self, local: &str) -> Option<&str> {
        attribute(&self.head, local)
    }
}

/// The value of the attribute `local` (no namespace) of a start tag, if present.
pub(crate) fn attribute<'h>(head: &'h Head, local: &str) -> Option<&'h str> {
    head.attributes
        .iter()
        .find(|a| a.name.is(None, local))
        .map(|a| &*a.value)
}

/// A row of `sheetData`, as read: its start tag and its cells (SpreadsheetML's `c`,
/// transitional or strict), in the order of the file. One is reused from row to row.
#[derive(Debug, Default)]
pub(crate) struct RowCells {
    head: Option<Arc<Head>>,
    cells: Vec<CellRead>,
}

impl RowCells {
    /// The value of the row's attribute `local` (no namespace), if present.
    pub(crate) fn attribute(&self, local: &str) -> Option<&str> {
        self.head.as_deref().and_then(|h| attribute(h, local))
    }

    /// The row's cells.
    pub(crate) fn cells(&self) -> &[CellRead] {
        &self.cells
    }

    /// Read the row whose start, `head`, was handed out last, up to and with its end, in
    /// place of the row read before.
    ///
    /// # Errors
    /// The part's XML error.
    pub(crate) fn read(&mut self, reader: &mut Pull<'_>, head: Arc<Head>) -> Result<(), XmlError> {
        self.head = Some(head);
        self.cells.clear();
        loop {
            match next(reader)? {
                Event::End => return Ok(()),
                Event::Node(_) => {}
                Event::Start(head) if is_head(&head, "c") => {
                    let cell = cell(reader, head)?;
                    self.cells.push(cell);
                }
                Event::Start(_) => skip(reader)?,
            }
        }
    }
}

/// The `c` whose start, `head`, was handed out last, read up to and with its end.
fn cell(reader: &mut Pull<'_>, head: Arc<Head>) -> Result<CellRead, XmlError> {
    let mut cell = CellRead {
        head,
        v: None,
        f: None,
        is: None,
    };
    loop {
        match next(reader)? {
            Event::End => return Ok(cell),
            Event::Node(_) => {}
            Event::Start(head) if is_head(&head, "v") => {
                cell.v = Some(lead(reader)?.unwrap_or_else(|| Atom::from("")));
            }
            Event::Start(head) if is_head(&head, "f") => {
                let text = lead(reader)?;
                cell.f = Some((head, text));
            }
            Event::Start(head) if is_head(&head, "is") => {
                let mut text = String::new();
                item(reader, &mut text)?;
                cell.is = Some(text);
            }
            Event::Start(_) => skip(reader)?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_xml::{pull, Limits};

    const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

    /// `read` on the root of `<root NS>{body}</root>`'s first child, then the root's end.
    fn first_child<T>(body: &str, read: impl FnOnce(&mut Pull<'_>, Arc<Head>) -> Result<T, XmlError>) -> T {
        let xml = format!("<root {NS}>{body}</root>");
        pull(xml.as_bytes(), &Limits::default(), |reader| {
            let Some(Event::Start(_)) = reader.next()? else {
                panic!("no root")
            };
            let Some(Event::Start(head)) = reader.next()? else {
                panic!("no child")
            };
            let out = read(reader, head)?;
            assert_eq!(reader.next()?, Some(Event::End), "the element was read to its end");
            assert_eq!(reader.next()?, None);
            Ok(out)
        })
        .unwrap()
    }

    fn lead_of(body: &str) -> Option<String> {
        first_child(body, |r, _| lead(r)).map(|t| t.to_string())
    }

    #[test]
    fn lead_is_the_text_before_the_first_child_node() {
        assert_eq!(lead_of("<v>12</v>").as_deref(), Some("12"));
        assert_eq!(lead_of("<v>1<!--c-->2</v>").as_deref(), Some("1"));
        assert_eq!(lead_of("<v>1<?p x?>2</v>").as_deref(), Some("1"));
        assert_eq!(lead_of("<v>a<x>b<y/></x>c</v>").as_deref(), Some("a"));
        assert_eq!(lead_of("<v><x/>1</v>"), None);
        assert_eq!(lead_of("<v/>"), None);
        assert_eq!(lead_of("<v>a<![CDATA[<b>]]>&amp;c</v>").as_deref(), Some("a<b>&c"));
    }

    fn item_of(body: &str) -> String {
        first_child(body, |r, _| {
            let mut out = String::new();
            item(r, &mut out)?;
            Ok(out)
        })
    }

    #[test]
    fn an_item_is_its_t_and_its_runs_t_phonetics_left_out() {
        assert_eq!(item_of("<si><t>plain</t></si>"), "plain");
        assert_eq!(
            item_of("<si><t>a</t><r><rPr/><t>b</t><rPh><t>x</t></rPh></r><rPh><t>y</t></rPh><t>c</t></si>"),
            "abc"
        );
        // only a run's own `t`: one nested deeper is left out
        assert_eq!(item_of("<si><r><r><t>z</t></r><t>w</t></r></si>"), "w");
        // the strict namespace's `t` and `r` count too; another namespace's do not
        let strict =
            r#"<si><t xmlns="http://purl.oclc.org/ooxml/spreadsheetml/main">s</t><o:t xmlns:o="urn:o">o</o:t></si>"#;
        assert_eq!(item_of(strict), "s");
        assert_eq!(item_of("<si><t>a<!--c-->b</t><t/></si>"), "a");
    }

    #[test]
    fn a_row_holds_its_cells_last_children_winning() {
        let body = r#"<row r="3" hidden="1"><c r="A3" s="2"><f t="shared" si="0">B3*2</f><v>4</v><v>5</v></c><extLst><c r="Z9"/></extLst><c r="B3" t="inlineStr"><is><t>x</t></is><is><r><t>y</t></r></is><v/></c></row>"#;
        let row = first_child(body, |r, head| {
            let mut row = RowCells::default();
            row.read(r, head)?;
            Ok(row)
        });
        assert_eq!((row.attribute("r"), row.attribute("hidden")), (Some("3"), Some("1")));
        let cells = row.cells();
        assert_eq!(
            cells.len(),
            2,
            "a `c` outside the row's own children is not one of its cells"
        );
        let (a, b) = (&cells[0], &cells[1]);
        assert_eq!(
            (a.attribute("r"), a.attribute("s"), a.attribute("t")),
            (Some("A3"), Some("2"), None)
        );
        assert_eq!(a.v.as_deref(), Some("5"));
        let (f, text) = a.f.as_ref().unwrap();
        assert_eq!(
            (attribute(f, "t"), attribute(f, "si"), text.as_deref()),
            (Some("shared"), Some("0"), Some("B3*2"))
        );
        assert_eq!(
            (b.v.as_deref(), b.is.as_deref(), b.f.is_none()),
            (Some(""), Some("y"), true)
        );
    }
}
