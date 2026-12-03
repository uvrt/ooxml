//! Owns: reading an element straight from the scanner's tokens (`ooxml_xml::scan`), with no
//! tree built and nothing interned: its text as lxml's `.text` holds it ([`lead`]), a string
//! item's text as xlsx-agent 0.1 reads it ([`item`]), and a sheet row's cells -- each `c` with
//! its attributes, its last `v`'s and `f`'s text and its last `is`'s text ([`RowCells`]).
//!
//! Each reader is called right after the element's start was handed out, and reads up to and
//! with its end; what it does not need inside is read past.
//!
//! Must not: type a value or say what a cell means (that is `cells`').

use crate::items::is_tag;
use ooxml_xml::{Scan, Tag, Token, XmlError};
use std::ops::Range;

/// The next token inside an element: its end comes before the scanner runs out.
fn next<'s>(reader: &'s mut Scan<'_>) -> Result<Token<'s>, XmlError> {
    reader.next()?.ok_or(XmlError::Syntax {
        offset: 0,
        message: "premature end of data",
    })
}

/// The element's text as lxml's `.text` holds it -- the text right after its start tag,
/// before any child node -- appended to `out`, read up to and with its end; whether there was
/// any.
///
/// # Errors
/// The part's XML error.
pub(crate) fn lead(reader: &mut Scan<'_>, out: &mut String) -> Result<bool, XmlError> {
    let start = out.len();
    loop {
        match next(reader)? {
            Token::Text(run) => out.push_str(run),
            Token::End => break,
            Token::Start(_) => {
                reader.skip()?;
                reader.skip()?;
                break;
            }
            Token::Comment(_) | Token::Pi { .. } | Token::Entity(_) => {
                reader.skip()?;
                break;
            }
        }
    }
    Ok(out.len() > start)
}

/// A string item's text (a shared string's `si`, or a cell's `is`) as 0.1 reads it, before
/// its escapes are decoded, appended to `out`: each child `t`'s text and each child run's `t`,
/// in order, joined; phonetic runs (`rPh`) left out. Read up to and with the item's end.
///
/// # Errors
/// The part's XML error.
pub(crate) fn item(reader: &mut Scan<'_>, out: &mut String) -> Result<(), XmlError> {
    loop {
        match next(reader)? {
            Token::End => return Ok(()),
            Token::Start(tag) if is_tag(&tag, "t") => {
                lead(reader, out)?;
            }
            Token::Start(tag) if is_tag(&tag, "r") => loop {
                match next(reader)? {
                    Token::End => break,
                    Token::Start(tag) if is_tag(&tag, "t") => {
                        lead(reader, out)?;
                    }
                    Token::Start(_) => reader.skip()?,
                    _ => {}
                }
            },
            Token::Start(_) => reader.skip()?,
            _ => {}
        }
    }
}

/// A `c` of a row, as read: where its attributes and the texts its value is read from are
/// kept in the row's [`RowCells`].
#[derive(Debug, Clone)]
struct CellRead {
    /// Its attributes (no namespace), in the row's attribute list.
    attributes: Range<usize>,
    /// The last `v`'s text (empty when it has none).
    v: Option<Range<usize>>,
    /// The last `f`: its attributes and its text.
    f: Option<(Range<usize>, Option<Range<usize>>)>,
    /// The last `is`'s text, escapes not decoded.
    is: Option<Range<usize>>,
}

/// A row of `sheetData`, as read: its attributes and its cells (SpreadsheetML's `c`,
/// transitional or strict), in the order of the file, their names and texts kept in one
/// buffer. One is reused from row to row.
#[derive(Debug, Default)]
pub(crate) struct RowCells {
    /// The row's texts: attribute names and values, and the cells' texts.
    text: String,
    /// Attributes with no namespace: the name's and the value's place in `text`.
    attributes: Vec<(Range<usize>, Range<usize>)>,
    /// The row's own attributes, in `attributes`.
    row: Range<usize>,
    cells: Vec<CellRead>,
}

impl RowCells {
    /// The value of the row's attribute `local` (no namespace), if present.
    pub(crate) fn attribute(&self, local: &str) -> Option<&str> {
        self.find(&self.row, local)
    }

    /// The row's cells.
    pub(crate) fn cells(&self) -> impl Iterator<Item = CellView<'_>> {
        self.cells.iter().map(move |cell| CellView { row: self, cell })
    }

    fn text(&self, at: &Range<usize>) -> &str {
        self.text.get(at.clone()).unwrap_or_default()
    }

    fn find(&self, among: &Range<usize>, local: &str) -> Option<&str> {
        let (_, value) = self
            .attributes
            .get(among.clone())?
            .iter()
            .find(|(name, _)| self.text(name) == local)?;
        Some(self.text(value))
    }

    /// Keep a start tag's attributes that are in no namespace; where they are.
    fn keep(&mut self, tag: &Tag<'_>) -> Range<usize> {
        let first = self.attributes.len();
        for (name, value) in tag.attributes() {
            if name.namespace().is_none() {
                let at = self.text.len();
                self.text.push_str(name.local());
                let mid = self.text.len();
                self.text.push_str(value);
                self.attributes.push((at..mid, mid..self.text.len()));
            }
        }
        first..self.attributes.len()
    }

    /// Start a row in place of the row read before, from its start tag.
    pub(crate) fn start(&mut self, tag: &Tag<'_>) {
        self.text.clear();
        self.attributes.clear();
        self.cells.clear();
        self.row = self.keep(tag);
    }

    /// Read the row whose start was handed out last (and given to [`RowCells::start`]), up to
    /// and with its end.
    ///
    /// # Errors
    /// The part's XML error.
    pub(crate) fn read(&mut self, reader: &mut Scan<'_>) -> Result<(), XmlError> {
        loop {
            match next(reader)? {
                Token::End => return Ok(()),
                Token::Start(tag) if is_tag(&tag, "c") => {
                    let attributes = self.keep(&tag);
                    let cell = self.cell(reader, attributes)?;
                    self.cells.push(cell);
                }
                Token::Start(_) => reader.skip()?,
                _ => {}
            }
        }
    }

    /// The `c` whose start was handed out last, read up to and with its end.
    fn cell(&mut self, reader: &mut Scan<'_>, attributes: Range<usize>) -> Result<CellRead, XmlError> {
        let mut cell = CellRead {
            attributes,
            v: None,
            f: None,
            is: None,
        };
        loop {
            match next(reader)? {
                Token::End => return Ok(cell),
                Token::Start(tag) if is_tag(&tag, "v") => {
                    let at = self.text.len();
                    lead(reader, &mut self.text)?;
                    cell.v = Some(at..self.text.len());
                }
                Token::Start(tag) if is_tag(&tag, "f") => {
                    let kept = self.keep(&tag);
                    let at = self.text.len();
                    let text = lead(reader, &mut self.text)?.then_some(at..self.text.len());
                    cell.f = Some((kept, text));
                }
                Token::Start(tag) if is_tag(&tag, "is") => {
                    let at = self.text.len();
                    item(reader, &mut self.text)?;
                    cell.is = Some(at..self.text.len());
                }
                Token::Start(_) => reader.skip()?,
                _ => {}
            }
        }
    }
}

/// A cell of a [`RowCells`]: its start tag's attributes, and the children its value is read
/// from.
#[derive(Clone, Copy)]
pub(crate) struct CellView<'r> {
    row: &'r RowCells,
    cell: &'r CellRead,
}

impl<'r> CellView<'r> {
    /// The value of the cell's attribute `local` (no namespace), if present.
    pub(crate) fn attribute(&self, local: &str) -> Option<&'r str> {
        self.row.find(&self.cell.attributes, local)
    }

    /// The last `v`'s text (empty when it has none).
    pub(crate) fn v(&self) -> Option<&'r str> {
        self.cell.v.as_ref().map(|at| self.row.text(at))
    }

    /// The last `f`: its attributes and its text.
    pub(crate) fn f(&self) -> Option<(Attributes<'r>, Option<&'r str>)> {
        let (kept, text) = self.cell.f.as_ref()?;
        let attributes = Attributes {
            row: self.row,
            kept: kept.clone(),
        };
        Some((attributes, text.as_ref().map(|at| self.row.text(at))))
    }

    /// The last `is`'s text, escapes not decoded.
    pub(crate) fn is(&self) -> Option<&'r str> {
        self.cell.is.as_ref().map(|at| self.row.text(at))
    }
}

/// A child's start-tag attributes (no namespace), kept in a [`RowCells`].
pub(crate) struct Attributes<'r> {
    row: &'r RowCells,
    kept: Range<usize>,
}

impl<'r> Attributes<'r> {
    /// The value of the attribute `local`, if present.
    pub(crate) fn attribute(&self, local: &str) -> Option<&'r str> {
        self.row.find(&self.kept, local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_xml::{scan, Limits};

    const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

    /// `read` on the root of `<root NS>{body}</root>`'s first child, then the root's end.
    fn first_child<T>(body: &str, read: impl FnOnce(&mut Scan<'_>) -> Result<T, XmlError>) -> T {
        let xml = format!("<root {NS}>{body}</root>");
        scan(xml.as_bytes(), &Limits::default(), |reader| {
            let Some(Token::Start(_)) = reader.next()? else {
                panic!("no root")
            };
            let Some(Token::Start(_)) = reader.next()? else {
                panic!("no child")
            };
            let out = read(reader)?;
            assert!(
                matches!(reader.next()?, Some(Token::End)),
                "the element was read to its end"
            );
            assert!(reader.next()?.is_none());
            Ok(out)
        })
        .unwrap()
    }

    fn lead_of(body: &str) -> Option<String> {
        first_child(body, |r| {
            let mut out = String::new();
            Ok(lead(r, &mut out)?.then_some(out))
        })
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
        first_child(body, |r| {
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
        let xml = format!("<root {NS}>{body}</root>");
        let row = scan(xml.as_bytes(), &Limits::default(), |reader| {
            reader.next()?;
            let mut row = RowCells::default();
            let Some(Token::Start(tag)) = reader.next()? else {
                panic!("no row")
            };
            row.start(&tag);
            row.read(reader)?;
            Ok(row)
        })
        .unwrap();
        assert_eq!((row.attribute("r"), row.attribute("hidden")), (Some("3"), Some("1")));
        let cells: Vec<CellView<'_>> = row.cells().collect();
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
        assert_eq!(a.v(), Some("5"));
        let (f, text) = a.f().unwrap();
        assert_eq!(
            (f.attribute("t"), f.attribute("si"), text),
            (Some("shared"), Some("0"), Some("B3*2"))
        );
        assert_eq!((b.v(), b.is(), b.f().is_none()), (Some(""), Some("y"), true));
        // a reused row holds the next row's cells only
        let next = r#"<row r="4"><c r="A4"><v>7</v></c></row>"#;
        let xml = format!("<root {NS}>{body}{next}</root>");
        let again = scan(xml.as_bytes(), &Limits::default(), |reader| {
            reader.next()?;
            let mut row = RowCells::default();
            for _ in 0..2 {
                let Some(Token::Start(tag)) = reader.next()? else {
                    panic!("no row")
                };
                row.start(&tag);
                row.read(reader)?;
            }
            Ok((
                row.attribute("r").map(str::to_owned),
                row.cells().map(|c| c.v().map(str::to_owned)).collect::<Vec<_>>(),
            ))
        })
        .unwrap();
        assert_eq!(again, (Some("4".to_owned()), vec![Some("7".to_owned())]));
    }
}
