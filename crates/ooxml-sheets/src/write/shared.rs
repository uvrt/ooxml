//! Owns: a worksheet part's shared-string cells as a save sees them, scanned from its text (its
//! tree never built, however large the sheet): how many there are and which items they use
//! ([`uses`]), and the part's text with each cell's index renumbered ([`renumbered`]), every
//! other byte kept.
//!
//! A cell is SpreadsheetML's transitional `c` with `t="s"`, at any depth; its index is the
//! text of its one `v` child.
//!
//! Must not: build a tree, or change anything but a shared-string cell's index.

use crate::{SheetsError, SML_NS};
use ooxml_xml::{scan_text, Limits, PartText, Token, XmlError};

/// UTF-8's byte-order mark.
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// What a sheet's shared-string cells use.
#[derive(Debug, Default)]
pub(crate) struct Uses {
    /// The cells holding a shared string.
    pub(crate) cells: usize,
    /// For each item of the table, whether a cell uses it.
    pub(crate) used: Vec<bool>,
    /// The highest index a cell holds.
    pub(crate) highest: Option<usize>,
    /// Whether every index was read and the part can be renumbered in place: its root is a
    /// transitional worksheet's, its text UTF-8, and each cell's index one `v` of digits naming
    /// an item of the table.
    pub(crate) exact: bool,
}

/// A shared-string cell's index as the part spells it: where its text is, and the index read
/// (`None` where it is not one `v` holding a number alone).
struct Index {
    span: (usize, usize),
    value: Option<usize>,
}

/// A token, as [`cells`] needs it.
enum Event {
    /// A start tag: whether it is SpreadsheetML's, a shared-string cell's, a `v`.
    Start { sml: bool, cell: bool, value: bool },
    /// Text, and the index it spells.
    Text(Option<usize>),
    /// An end tag.
    End,
    /// A comment, processing instruction or entity reference.
    Other,
}

/// The part's text, and the byte-order mark before it, where the part is UTF-8 (`None`
/// otherwise: it cannot be renumbered in place).
fn text(part: &str, bytes: &[u8]) -> Result<(PartText, Option<usize>), SheetsError> {
    let text = PartText::decode(bytes).map_err(|error| xml(part, error))?;
    let bom = if bytes.starts_with(BOM) { BOM.len() } else { 0 };
    let same = bytes.get(bom..) == Some(text.as_str().as_bytes());
    Ok((text, same.then_some(bom)))
}

fn xml(part: &str, error: XmlError) -> SheetsError {
    SheetsError::Package(ooxml_opc::OpcError::Xml {
        part: part.to_owned(),
        error,
    })
}

/// Each shared-string cell of `text`, in order (`each(None)` for a cell whose index is not one
/// `v` of text alone); whether the root is a transitional SpreadsheetML element.
fn cells(text: &PartText, mut each: impl FnMut(Option<Index>)) -> Result<bool, XmlError> {
    scan_text(text, &Limits::default(), |reader| {
        let mut depth = 0usize;
        let mut root = None;
        // the open shared-string cell's depth, and its index so far (`Err`: not one plain `v`)
        let mut cell: Option<(usize, Result<Option<Index>, ()>)> = None;
        // the open `v`'s depth, where its content starts, and its text's span and value
        let mut value: Option<(usize, usize, Option<Index>)> = None;
        let mut odd = false;
        let mut before = reader.offset();
        loop {
            // what the token is, read before it is let go (the scanner holds it)
            let event = match reader.next()? {
                None => break,
                Some(Token::Start(tag)) => Event::Start {
                    sml: tag.name().namespace() == Some(SML_NS),
                    cell: tag.is(Some(SML_NS), "c") && tag.attribute(None, "t") == Some("s"),
                    value: tag.is(Some(SML_NS), "v"),
                },
                Some(Token::Text(t)) => Event::Text(digits(t)),
                Some(Token::End) => Event::End,
                Some(Token::Comment(_) | Token::Pi { .. } | Token::Entity(_)) => Event::Other,
            };
            let after = reader.offset();
            match event {
                Event::Start {
                    sml,
                    cell: is_cell,
                    value: is_value,
                } => {
                    depth += 1;
                    root.get_or_insert(sml);
                    if value.is_some() {
                        odd = true;
                    } else if is_cell {
                        cell = Some((depth, Ok(None)));
                    } else if is_value && cell.as_ref().is_some_and(|(d, _)| *d + 1 == depth) {
                        value = Some((depth, after, None));
                        odd = false;
                    }
                }
                Event::Text(read) => {
                    if let Some((_, start, found)) = value.as_mut() {
                        if found.is_some() || before != *start {
                            odd = true;
                        } else {
                            *found = Some(Index {
                                span: (before, after),
                                value: read,
                            });
                        }
                    }
                }
                Event::End => {
                    if value.as_ref().is_some_and(|(d, _, _)| *d == depth) {
                        let (_, _, found) = value.take().unwrap_or_default();
                        if let Some((_, index)) = cell.as_mut() {
                            *index = match (std::mem::replace(index, Err(())), found) {
                                (Ok(None), Some(found)) if !odd => Ok(Some(found)),
                                _ => Err(()),
                            };
                        }
                    }
                    if cell.as_ref().is_some_and(|(d, _)| *d == depth) {
                        let index = cell.take().and_then(|(_, index)| index.ok().flatten());
                        each(index);
                    }
                    depth = depth.saturating_sub(1);
                }
                Event::Other => {
                    if value.is_some() {
                        odd = true;
                    }
                }
            }
            before = after;
        }
        Ok(root.unwrap_or(false))
    })
}

/// An index written as digits, with white space around them allowed.
pub(crate) fn digits(text: &str) -> Option<usize> {
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace());
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

impl Uses {
    /// One more cell, whose index (`None`: not one `v` that spells it) is to be one of `items` items.
    pub(crate) fn cell(&mut self, index: Option<usize>) {
        self.cells += 1;
        match index.and_then(|i| Some((i, self.used.get_mut(i)?))) {
            Some((i, used)) => {
                *used = true;
                self.highest = self.highest.max(Some(i));
            }
            None => self.exact = false,
        }
    }
}

/// What the shared-string cells of the worksheet part `part` (its `bytes`) use, of a table of
/// `items` items.
///
/// # Errors
/// The part's XML error.
pub(crate) fn uses(part: &str, bytes: &[u8], items: usize) -> Result<Uses, SheetsError> {
    let (text, bom) = text(part, bytes)?;
    let mut uses = Uses {
        used: vec![false; items],
        exact: bom.is_some(),
        ..Uses::default()
    };
    let root = cells(&text, |index| uses.cell(index.and_then(|i| i.value))).map_err(|error| xml(part, error))?;
    uses.exact &= root;
    Ok(uses)
}

/// The worksheet part `part` (its `bytes`, read [`exact`](Uses::exact) by [`uses`]) with each
/// shared-string cell's index `i` written as `map[i]`, every other byte as it was; `None` when
/// no index changes.
///
/// # Errors
/// The part's XML error; [`SheetsError::Unsupported`] for a part that is not exact, or an index
/// that `map` drops.
pub(crate) fn renumbered(part: &str, bytes: &[u8], map: &[Option<usize>]) -> Result<Option<Vec<u8>>, SheetsError> {
    let (text, bom) = text(part, bytes)?;
    let not_exact = || SheetsError::Unsupported(format!("{part}: a shared-string index that cannot be renumbered"));
    let bom = bom.ok_or_else(not_exact)?;
    let source = text.as_str();
    let mut out: Option<String> = None;
    let mut copied = 0usize;
    let mut failed = false;
    cells(&text, |index| {
        let found = index.and_then(|i| Some((i.span, map.get(i.value?).copied().flatten()?, i.value?)));
        let Some(((start, end), new, old)) = found else {
            failed = true;
            return;
        };
        if new == old {
            return;
        }
        let out = out.get_or_insert_with(|| String::with_capacity(source.len()));
        out.push_str(source.get(copied..start).unwrap_or_default());
        out.push_str(&new.to_string());
        copied = end;
    })
    .map_err(|error| xml(part, error))?;
    if failed {
        return Err(not_exact());
    }
    Ok(out.map(|mut out| {
        out.push_str(source.get(copied..).unwrap_or_default());
        let mut written = Vec::with_capacity(bom + out.len());
        written.extend_from_slice(bytes.get(..bom).unwrap_or_default());
        written.extend_from_slice(out.as_bytes());
        written
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

    fn sheet(cells: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet {NS}><sheetData><row r="1">{cells}</row></sheetData></worksheet>"#
        )
    }

    #[test]
    fn the_cells_holding_a_shared_string_are_read_from_the_text() {
        let part = sheet(
            r#"<c r="A1" t="s"><v>2</v></c><c r="B1"><v>7</v></c><c r="C1" t="s"><v> 0 </v></c><c r="D1" t="str"><v>9</v></c>"#,
        );
        let uses = uses("s", part.as_bytes(), 3).unwrap();
        assert_eq!(
            (uses.cells, uses.used, uses.highest, uses.exact),
            (2, vec![true, false, true], Some(2), true)
        );
    }

    #[test]
    fn an_index_that_cannot_be_renumbered_makes_the_part_inexact() {
        for cells in [
            r#"<c r="A1" t="s"><v>3</v></c>"#,
            r#"<c r="A1" t="s"><v>x</v></c>"#,
            r#"<c r="A1" t="s"/>"#,
            r#"<c r="A1" t="s"><v>1</v><v>0</v></c>"#,
            r#"<c r="A1" t="s"><v>1<!-- c -->0</v></c>"#,
        ] {
            let uses = uses("s", sheet(cells).as_bytes(), 3).unwrap();
            assert_eq!(uses.cells, 1, "{cells}");
            assert!(!uses.exact, "{cells}");
            assert!(renumbered("s", sheet(cells).as_bytes(), &[Some(0), Some(1), Some(2)]).is_err());
        }
        let strict = r#"<worksheet xmlns="http://purl.oclc.org/ooxml/spreadsheetml/main"><sheetData/></worksheet>"#;
        assert!(!uses("s", strict.as_bytes(), 1).unwrap().exact);
    }

    #[test]
    fn the_indices_are_renumbered_in_place() {
        let part = sheet(
            r#"<c r="A1" t="s"><v>2</v></c><c r="B1" s="1"><v>2</v></c><c r="C1" t="s"><v><![CDATA[0]]></v></c><c r="D1" t="s"><v>12</v></c>"#,
        );
        let mut map = vec![None; 13];
        map[0] = Some(0);
        map[2] = Some(1);
        map[12] = Some(5);
        let mut bytes = BOM.to_vec();
        bytes.extend_from_slice(part.as_bytes());
        let out = renumbered("s", &bytes, &map).unwrap().unwrap();
        let expected = sheet(
            r#"<c r="A1" t="s"><v>1</v></c><c r="B1" s="1"><v>2</v></c><c r="C1" t="s"><v><![CDATA[0]]></v></c><c r="D1" t="s"><v>5</v></c>"#,
        );
        assert_eq!(out.get(..3), Some(BOM));
        assert_eq!(std::str::from_utf8(out.get(3..).unwrap()).unwrap(), expected);
        let same: Vec<Option<usize>> = (0..13).map(Some).collect();
        assert_eq!(renumbered("s", &bytes, &same).unwrap(), None);
    }
}
