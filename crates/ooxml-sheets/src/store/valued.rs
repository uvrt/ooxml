//! Owns: a sheet part with other values in some of its cells ([`valued`]), as a save writes what
//! its formulas give: found by a scan of the part, or of the rows alone those cells are in where
//! an edit left it as its rows' bytes (its tree never built, however large the sheet), each cell
//! placed as the store places it, every other byte kept.
//!
//! In a cell given a value only its `t`, its `vm` (what a rich value is, which the value no
//! longer is), its `v` and its `is` change: its `f` stays as it was.
//!
//! Must not: build a tree, or decide which cell has which value.

use super::block::placed;
use super::index::{walk_part_seen, Met};
use super::{xml_error, RowEntry};
use crate::book::encode_xstring;
use crate::items::is_tag;
use crate::read::sheet::Walk;
use crate::{Cell, SheetsError};
use ooxml_base::pyfmt::write_number_text;
use ooxml_base::pystr::py_space;
use ooxml_formula::Value;
use ooxml_opc::{Package, PartVersion, Piece, Pieces};
use ooxml_xml::{escape, scan, Limits, Scan, Token, XmlError};
use std::ops::Range;
use std::sync::Arc;

/// The `t` of a cell that holds `value`.
fn kind(value: &Value) -> Option<&'static str> {
    match value {
        Value::Text(_) => Some("str"),
        Value::Bool(_) => Some("b"),
        Value::Error(_) => Some("e"),
        _ => None,
    }
}

/// The `v` that holds `value`, in the namespace `prefix` stands for, written at the end of `out`.
fn write_value(value: &Value, prefix: &str, out: &mut Vec<u8>) {
    let mut text = String::new();
    let mut space = "";
    match value {
        Value::Blank | Value::NotCalculated(_) => return,
        Value::Number(number) => write_number_text(&mut text, *number),
        Value::Bool(value) => text.push(if *value { '1' } else { '0' }),
        Value::Error(error) => text.push_str(error.code()),
        Value::Text(value) => {
            if value.trim_matches(py_space).len() < value.len() || value.contains('\n') {
                space = " xml:space=\"preserve\"";
            }
            text = escape::text(&encode_xstring(value));
        }
    }
    for piece in ["<", prefix, "v", space, ">", &text, "</", prefix, "v>"] {
        out.extend_from_slice(piece.as_bytes());
    }
}

/// `package` with each cell of `values` (by row and column, each once) in the sheet `part` given
/// its value, a blank one none; and the bytes that takes.
///
/// # Errors
/// The part's XML error, or its bytes not read.
pub(crate) fn valued(
    package: &Package,
    part: &str,
    limits: &Limits,
    values: &[(Cell, Value)],
) -> Result<(Package, usize), SheetsError> {
    if let Some(PartVersion::Pieces(pieces)) = package.part(part) {
        if let Some((pieces, size)) = rows(part, pieces, limits, values)? {
            return Ok((package.with_pieces(part, pieces), size));
        }
    }
    let bytes = package.read(part)?.unwrap_or_default();
    let (bytes, from) = match ooxml_xml::text_start(&bytes) {
        Some(from) => (bytes, from),
        // another encoding: as a tree writes it
        None => (package.tree(part)?.map_or(bytes, |tree| tree.write().into()), 0),
    };
    let (bytes, _) = text(part, (&bytes, from), limits, values)?;
    let size = bytes.len();
    Ok((package.with_bytes(part, bytes.into()), size))
}

/// `pieces` with the rows of `values` written anew, and the bytes of those; `None`: a row of them is not a piece.
fn rows(
    part: &str,
    pieces: &Pieces,
    limits: &Limits,
    values: &[(Cell, Value)],
) -> Result<Option<(Pieces, usize)>, SheetsError> {
    let mut found: Vec<(usize, Piece)> = Vec::new();
    for (cell, _) in values.chunk_by(|a, b| a.0.row == b.0.row).filter_map(<[_]>::first) {
        match pieces.first_from(i64::from(cell.row)) {
            Some((at, piece)) if piece.key() == i64::from(cell.row) => found.push((at, piece.clone())),
            _ => return Ok(None),
        }
    }
    // those rows alone as a part
    let alone = found.iter().map(|(_, piece)| piece.clone()).collect();
    let alone = Pieces::new(pieces.head().to_vec(), alone, pieces.tail().to_vec()).to_vec()?;
    let (written, ends) = text(part, (&alone.into(), 0), limits, values)?;
    if ends.len() != found.len() {
        return Ok(None);
    }
    let written: Arc<[u8]> = written.into();
    let mut from = pieces.head().len();
    let mut splices: Vec<(Range<usize>, Vec<Piece>)> = Vec::new();
    for ((at, old), end) in found.into_iter().zip(ends) {
        let new = Piece::new(Arc::clone(&written), from..end, old.key(), old.span());
        from = end;
        match splices.last_mut() {
            Some((range, put)) if range.end == at => {
                range.end = at + 1;
                put.push(new);
            }
            _ => splices.push((at..at + 1, vec![new])),
        }
    }
    let pieces = pieces.spliced(pieces.head().to_vec(), splices, pieces.tail().to_vec());
    Ok(Some((pieces, written.len())))
}

/// The text `bytes` of the sheet `part`, in UTF-8 from `from` on, with `values`; and where each row
/// ends in it.
fn text(
    part: &str,
    (bytes, from): (&Arc<[u8]>, usize),
    limits: &Limits,
    values: &[(Cell, Value)],
) -> Result<(Vec<u8>, Vec<usize>), SheetsError> {
    let mut writer = Writer {
        text: bytes.get(from..).unwrap_or_default(),
        values,
        next: 0,
        last: (0, 0),
        ascending: true,
        out: Vec::with_capacity(bytes.len() + bytes.len() / 8),
        copied: 0,
        ends: Vec::new(),
    };
    writer.out.extend_from_slice(bytes.get(..from).unwrap_or_default());
    let mut meet = |reader: &mut Scan<'_>, met| {
        match met {
            Met::Data => {}
            Met::Other => reader.skip()?,
            Met::Row(entry, _) => {
                writer.row(reader, &entry)?;
                reader.reset_nodes(); // read before, within the limits
            }
        }
        Ok(true)
    };
    scan(bytes, limits, |reader| {
        walk_part_seen(reader, &mut Walk::default(), &mut 0, None, &mut meet)
    })
    .map_err(|e| xml_error(part, e))?;
    writer.copy_to(writer.text.len());
    Ok((writer.out, writer.ends))
}

/// A cell that is given a value, as it is read: where its texts are in the part's.
struct Open {
    /// Its place in the values.
    value: usize,
    tag: (usize, usize),
    /// Its `v`s and `is`s.
    old: Vec<(usize, usize)>,
    /// Where its `f` ends.
    formula: Option<usize>,
    child: Child,
}

/// The child of a cell being read.
#[derive(Clone, Copy)]
enum Child {
    /// A `v` or an `is`, and where it starts.
    Old(usize),
    Formula,
    Other,
}

struct Writer<'a> {
    text: &'a [u8],
    values: &'a [(Cell, Value)],
    /// The value after the one given last.
    next: usize,
    /// The cell met last, and whether each was after the one before.
    last: (u32, u32),
    ascending: bool,
    out: Vec<u8>,
    /// How far the text was copied, or passed over.
    copied: usize,
    /// Where each row ends in `out`.
    ends: Vec<usize>,
}

impl Writer<'_> {
    fn copy_to(&mut self, to: usize) {
        self.out
            .extend_from_slice(self.text.get(self.copied..to).unwrap_or_default());
        self.copied = to;
    }

    /// The place of the value the cell at `at` is given.
    fn wanted(&mut self, at: (u32, u32)) -> Option<usize> {
        self.ascending &= at > self.last;
        self.last = at;
        let place = |(cell, _): &(Cell, Value)| (cell.row, cell.column);
        if self.ascending && self.values.get(self.next).is_none_or(|next| at < place(next)) {
            return None;
        }
        let found = match self.values.get(self.next) {
            Some(next) if place(next) == at => self.next,
            _ => self.values.binary_search_by_key(&at, place).ok()?,
        };
        self.next = found + 1;
        Some(found)
    }

    /// The row `entry`, its start read, to its end.
    fn row(&mut self, reader: &mut Scan<'_>, entry: &RowEntry) -> Result<(), XmlError> {
        let (mut column, mut depth) = (0, 0_usize);
        let mut cell: Option<Open> = None;
        loop {
            let start = reader.offset();
            let Some((token, end)) = reader.next_spanned()? else {
                return Err(XmlError::Syntax {
                    offset: start,
                    message: "premature end of data",
                });
            };
            match token {
                Token::Start(tag) => {
                    if depth == 0 && is_tag(&tag, "c") {
                        let reference = tag.attribute(None, "r").filter(|r| !r.is_empty());
                        let (row, at, off_grid) = placed(reference, entry, column);
                        column = u32::try_from(at).unwrap_or(u32::MAX);
                        let at = (u32::try_from(row).unwrap_or(u32::MAX), column);
                        let value = (!off_grid).then(|| self.wanted(at)).flatten();
                        cell = value.map(|value| Open {
                            value,
                            tag: (start, end),
                            old: Vec::new(),
                            formula: None,
                            child: Child::Other,
                        });
                    } else if let Some(cell) = cell.as_mut().filter(|_| depth == 1) {
                        cell.child = if is_tag(&tag, "v") || is_tag(&tag, "is") {
                            Child::Old(start)
                        } else if is_tag(&tag, "f") {
                            Child::Formula
                        } else {
                            Child::Other
                        };
                    }
                    depth += 1;
                }
                Token::End if depth == 0 => {
                    self.ends.push(self.out.len() + end.saturating_sub(self.copied));
                    return Ok(());
                }
                Token::End => {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(cell) = cell.take() {
                            self.write(&cell);
                        }
                    } else if let Some(cell) = cell.as_mut().filter(|_| depth == 1) {
                        match cell.child {
                            Child::Old(start) => cell.old.push((start, end)),
                            Child::Formula => cell.formula = Some(end),
                            Child::Other => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// `cell`, up to the last of its texts that change.
    fn write(&mut self, cell: &Open) {
        let Some((_, value)) = self.values.get(cell.value) else {
            return;
        };
        let (start, end) = cell.tag;
        let tag = self.text.get(start..end).unwrap_or_default();
        if tag.ends_with(b"/>") {
            return; // it holds nothing
        }
        self.copy_to(start);
        let prefix = start_tag(tag, kind(value), &mut self.out);
        self.copied = end;
        let at = cell.old.first().map(|(start, _)| *start).or(cell.formula);
        self.copy_to(at.unwrap_or(end));
        write_value(value, &prefix, &mut self.out);
        for (start, end) in &cell.old {
            self.copy_to(*start);
            self.copied = *end;
        }
    }
}

/// A `c`'s start tag as the part writes it, with `kind` as its `t` and without a `vm`, written at
/// the end of `out`; the prefix of its name (`x:`, or none).
fn start_tag(tag: &[u8], kind: Option<&str>, out: &mut Vec<u8>) -> String {
    let space = |b: &u8| b.is_ascii_whitespace();
    let inside = tag.strip_suffix(b">").unwrap_or(tag);
    let name = inside.iter().position(space).unwrap_or(inside.len());
    let (name, mut rest) = inside.split_at(name);
    out.extend_from_slice(name);
    let mut kind = kind;
    // each attribute with the space before it: a name, `=`, and a value in quotes
    while let Some(equals) = rest.iter().position(|b| *b == b'=') {
        let (before, after) = rest.split_at(equals);
        let quote = after.iter().position(|b| matches!(b, b'"' | b'\''));
        let end = quote.and_then(|q| {
            let (mark, value) = after.get(q..)?.split_first()?;
            Some(q + 2 + value.iter().position(|b| b == mark)?)
        });
        let Some((attribute, next)) = end.and_then(|end| rest.split_at_checked(equals + end)) else {
            break;
        };
        match before.trim_ascii() {
            b"vm" => {}
            b"t" => out.extend_from_slice(typed(kind.take()).as_bytes()),
            _ => out.extend_from_slice(attribute),
        }
        rest = next;
    }
    out.extend_from_slice(typed(kind).as_bytes());
    out.extend_from_slice(rest);
    out.push(b'>');
    let name = String::from_utf8_lossy(name.get(1..).unwrap_or_default());
    name.rfind(':')
        .and_then(|colon| name.get(..=colon))
        .unwrap_or_default()
        .to_owned()
}

fn typed(kind: Option<&str>) -> String {
    kind.map_or_else(String::new, |kind| format!(" t=\"{kind}\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#;

    fn given(rows: &str, values: &[(&str, Value)]) -> String {
        let at = |(name, value): &(&str, Value)| (Cell::parse(name).unwrap(), value.clone());
        let mut values: Vec<_> = values.iter().map(at).collect();
        values.sort_by_key(|(cell, _)| (cell.row, cell.column));
        let bytes: Arc<[u8]> = format!("{HEAD}{rows}</sheetData></worksheet>").into_bytes().into();
        let (out, _) = text("s", (&bytes, 0), &Limits::default(), &values).unwrap();
        let out = String::from_utf8(out).unwrap();
        let rows = out.strip_prefix(HEAD).unwrap();
        rows.strip_suffix("</sheetData></worksheet>").unwrap().to_owned()
    }

    #[test]
    fn each_kind_of_value_replaces_what_the_cell_held_and_nothing_else() {
        let rows = r#"<row r="1" ht="9"><c r="A1"  s="2" t='str' cm="1"><f a="v>">1&lt;2</f> <v>old</v></c><c r="B1"><v>1</v></c>
          <c r="C1"><f>1</f></c><c r="D1" vm="3" t="e"><f/><v>#VALUE!</v></c><c r="E1" t="str"><f t="shared" si="0"/><v/></c><c r="F1" t="inlineStr"><is><t>a</t></is></c></row>"#;
        let values = [
            ("A1", Value::Number(0.1 + 0.2)),
            ("C1", Value::Text(" a<b\r_x0041_ ".into())),
            ("D1", Value::Bool(true)),
            ("E1", Value::Error(ooxml_formula::ExcelError::NotAvailable)),
            ("F1", Value::Blank),
        ];
        assert_eq!(
            given(rows, &values),
            r#"<row r="1" ht="9"><c r="A1"  s="2" cm="1"><f a="v>">1&lt;2</f> <v>0.30000000000000004</v></c><c r="B1"><v>1</v></c>
          <c r="C1" t="str"><f>1</f><v xml:space="preserve"> a&lt;b_x000D__x005F_x0041_ </v></c><c r="D1" t="b"><f/><v>1</v></c><c r="E1" t="e"><f t="shared" si="0"/><v>#N/A</v></c><c r="F1"></c></row>"#
        );
        assert_eq!(
            given(rows, &[("A1", Value::Text("".into()))])
                .matches("<v></v>")
                .count(),
            1
        );
        assert_eq!(given(rows, &[]), rows);
    }

    #[test]
    fn a_cell_is_found_where_the_store_places_it() {
        // no reference, a reference in another row, rows and cells out of order, one prefixed
        let rows = r#"<row><c><f>1</f></c><c><f>2</f></c></row><row r="9"><c r="C9"><f>3</f></c><c r="B9"><f>4</f></c><c r="D3"><f>5</f></c></row><row r="4"><c><f>6</f></c></row><x:row xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" r="5"><x:c r="A5"><x:v>1</x:v><x:f>7</x:f></x:c></x:row>"#;
        let names = ["A1", "B1", "C9", "B9", "D3", "A4", "A5"];
        let values: Vec<_> = names
            .iter()
            .zip(1..)
            .map(|(n, v)| (*n, Value::Number(v.into())))
            .collect();
        let out = given(rows, &values);
        for n in 1..=6 {
            assert!(out.contains(&format!("<f>{n}</f><v>{n}</v>")), "{n}: {out}");
        }
        assert!(out.contains(r#"<x:c r="A5"><x:v>7</x:v><x:f>7</x:f></x:c>"#), "{out}");
    }
}
