//! Owns: a sheet part as a save writes it ([`Valued`]): other values in some of its cells (what
//! its formulas give), its shared-string cells' indices renumbered, every other byte kept; and
//! what those cells use of the shared strings before that. In a cell given a value only its `t`,
//! its `vm` (what a rich value is, which the value no longer is), its `v` and its `is` change:
//! its `f` stays as it was.
//!
//! **A plain part** ([`plain`]) is read and written a window at a time, straight into the
//! compressor, by a walk over its tags. It is one the store read to its end (so well-formed),
//! written only in what the walk knows:
//! - UTF-8, the root unprefixed in the transitional namespace, its default one;
//! - in `sheetData` rows alone, `r` in digits and ascending; in a row cells alone, `r` in capitals
//!   and digits, of that row and ascending; in a cell `f`, `v` and `is` alone, the first two
//!   holding text or nothing; white space between them;
//! - no prefixed element, no namespace declared, no comment, CDATA section or instruction there,
//!   and none after `sheetData`, where no cell and no other `sheetData` is either;
//! - every cell given a value met.
//!
//! **Any other part** is read whole and scanned ([`text`]), each cell placed as the store places
//! it, its tree never built; what the walk made of it is let go.
//!
//! Must not: build a tree, or decide which cell has which value.

use super::block::placed;
use super::index::{walk_part_seen, Met};
use super::quick::{head, Text};
use super::{xml_error, RowEntry};
use crate::address::{MAX_COLUMN, MAX_ROW};
use crate::book::encode_xstring;
use crate::items::is_tag;
use crate::read::sheet::Walk;
use crate::write::shared::{self, Uses};
use crate::{Cell, SheetsError, SML_NS};
use ooxml_base::pyfmt::write_number_text;
use ooxml_base::pystr::py_space;
use ooxml_base::Cancel;
use ooxml_formula::Value;
use ooxml_opc::{Package, PartReader, PartWriter};
use ooxml_xml::{escape, scan, Limits, Scan, Token, XmlError};
use std::io::Read;
use std::sync::Arc;

/// The cells of a sheet given a value, by row and column, each once; a blank one: none.
pub(crate) type SheetValues = Vec<(Cell, Value)>;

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

/// A sheet part of a package, and the values its cells are given.
#[derive(Clone, Copy)]
pub(crate) struct Valued<'a> {
    pub(crate) package: &'a Package,
    pub(crate) part: &'a str,
    pub(crate) values: &'a [(Cell, Value)],
    pub(crate) limits: &'a Limits,
    /// The bytes of a plain part read at once.
    pub(crate) window: usize,
    /// Looked at once a window; a part stopped is an error, its caller's to tell.
    pub(crate) cancel: &'a dyn Cancel,
}

impl Valued<'_> {
    /// What its shared-string cells use of a table of `items` items, those given a value aside.
    ///
    /// # Errors
    /// The part's XML error, its bytes not read, or a stop.
    pub(crate) fn uses(&self, items: usize) -> Result<Uses, SheetsError> {
        let mut pass = Pass::new(self.values, None);
        pass.uses.used = vec![false; items];
        match self.plain(pass, None)? {
            Some(uses) => Ok(uses),
            None => shared::uses(self.part, &self.scanned()?, items),
        }
    }

    /// The part written, each index `i` as `map[i]` (`None`: as it is).
    ///
    /// # Errors
    /// As [`Valued::uses`], or the compressor's.
    pub(crate) fn written(&self, map: Option<&[Option<usize>]>) -> Result<PartWriter, SheetsError> {
        let mut out = self.package.part_writer(self.part)?;
        if self.plain(Pass::new(self.values, map), Some(&mut out))?.is_some() {
            return Ok(out);
        }
        let mut out = self.package.part_writer(self.part)?;
        let bytes = self.scanned()?;
        let moved = map.map(|map| shared::renumbered(self.part, &bytes, map)).transpose()?;
        out.write(moved.flatten().as_ref().unwrap_or(&bytes))?;
        Ok(out)
    }

    fn plain(&self, pass: Pass<'_>, out: Option<&mut PartWriter>) -> Result<Option<Uses>, SheetsError> {
        match self.package.reader(self.part)? {
            Some(source) => {
                let text = Text::new(Box::new(Filling(source)), self.window);
                plain(text, pass, out, self.cancel)
            }
            None => Ok(None),
        }
    }

    /// The part's whole text with the values, by a scan.
    fn scanned(&self) -> Result<Vec<u8>, SheetsError> {
        let bytes = self.package.read(self.part)?.unwrap_or_default();
        let (bytes, from) = match ooxml_xml::text_start(&bytes) {
            Some(from) => (bytes, from),
            // another encoding: as a tree writes it
            None => (
                self.package.tree(self.part)?.map_or(bytes, |tree| tree.write().into()),
                0,
            ),
        };
        text(self.part, (&bytes, from), self.limits, self.values)
    }
}

/// The text `bytes` of the sheet `part`, in UTF-8 from `from` on, with `values`.
fn text(
    part: &str,
    (bytes, from): (&Arc<[u8]>, usize),
    limits: &Limits,
    values: &[(Cell, Value)],
) -> Result<Vec<u8>, SheetsError> {
    let text = bytes.get(from..).unwrap_or_default();
    let mut writer = Writer::new(values);
    writer.out.reserve(bytes.len() + bytes.len() / 8);
    writer.out.extend_from_slice(bytes.get(..from).unwrap_or_default());
    let mut meet = |reader: &mut Scan<'_>, met| {
        match met {
            Met::Data => {}
            Met::Other => reader.skip()?,
            Met::Row(entry, _) => {
                writer.row(text, reader, &entry)?;
                reader.reset_nodes(); // read before, within the limits
            }
        }
        Ok(true)
    };
    scan(bytes, limits, |reader| {
        walk_part_seen(reader, &mut Walk::default(), &mut 0, None, &mut meet)
    })
    .map_err(|e| xml_error(part, e))?;
    writer.copy_to(text, text.len());
    Ok(writer.out)
}

/// A part read as many bytes at a time as are asked for: one in pieces gives a row at a time.
struct Filling(PartReader);

impl Read for Filling {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut read = 0;
        while let Some(rest) = buf.get_mut(read..).filter(|rest| !rest.is_empty()) {
            match self.0.read(rest)? {
                0 => break,
                n => read += n,
            }
        }
        Ok(read)
    }
}

/// What a walk over a plain part does, and what it found.
struct Pass<'a> {
    writer: Writer<'a>,
    map: Option<&'a [Option<usize>]>,
    uses: Uses,
    /// Whether its text is written, not only its shared strings' uses counted.
    writes: bool,
    last_row: u32,
}

/// Walks the plain part `text`, its new text into `out`; `None`: it is not plain.
///
/// # Errors
/// The compressor's, or a stop.
fn plain(
    mut text: Text,
    mut pass: Pass<'_>,
    mut out: Option<&mut PartWriter>,
    cancel: &dyn Cancel,
) -> Result<Option<Uses>, SheetsError> {
    pass.writes = out.is_some();
    let Some((_, _, mut at)) = head(&mut text).filter(|(head, ..)| head_is_plain(head)) else {
        return Ok(None);
    };
    pass.writer.copy_to(&text.bytes, at);
    loop {
        if cancel.is_cancelled() {
            return Err(SheetsError::Unsupported("the save was stopped".to_owned()));
        }
        let Some((next, ended)) = pass.rows(&text.bytes, at) else {
            return Ok(None);
        };
        pass.writer.copy_to(&text.bytes, next);
        if let Some(out) = &mut out {
            out.write(&pass.writer.out)?;
        }
        pass.writer.out.clear();
        at = next;
        if ended {
            break;
        }
        match text.more(at) {
            Some(next) if !text.ended => at = next,
            _ => return Ok(None),
        }
        pass.writer.copied = at;
    }
    let Some(tail) = text.rest(at).filter(|tail| tail_is_plain(tail)) else {
        return Ok(None);
    };
    if pass.writer.next < pass.writer.values.len() {
        return Ok(None);
    }
    if let Some(out) = out {
        out.write(&tail)?;
    }
    Ok(Some(pass.uses))
}

const DATA_END: &[u8] = b"</sheetData>";
const ROW_END: &[u8] = b"</row>";

fn holds(text: &[u8], what: &[u8]) -> bool {
    text.windows(what.len()).any(|w| w == what)
}

/// Whether `text`, around `sheetData`, holds a `c` in any namespace, or another `sheetData`.
fn holds_cells(text: &[u8]) -> bool {
    let ends = |b: &u8| b.is_ascii_whitespace() || matches!(b, b'>' | b'/');
    let cell = |w: &[u8]| matches!(w, [b'<' | b':', b'c', end] if ends(end));
    text.windows(3).any(cell) || holds(text, b"sheetData")
}

/// Whether the text up to and with `<sheetData>`, as [`head`] takes it, is a plain part's.
fn head_is_plain(head: &[u8]) -> bool {
    let before = head.len().saturating_sub(b"<sheetData>".len());
    let before = head.get(..before).unwrap_or_default();
    // past the declaration
    let from = before.windows(2).position(|w| w == b"?>").map_or(0, |at| at + 2);
    let root = before.get(from..).unwrap_or_default().trim_ascii_start();
    let root = root.split(|b| *b == b'>').next().unwrap_or_default();
    let name = root.split(u8::is_ascii_whitespace).next().unwrap_or_default();
    let default = format!("xmlns=\"{SML_NS}\"");
    // in double quotes alone, so that no value holds what looks like an attribute
    let declared = root.split(u8::is_ascii_whitespace).any(|a| a == default.as_bytes());
    declared && !name.contains(&b':') && !root.contains(&b'\'') && !holds_cells(before)
}

/// Whether the text from `</sheetData>` on is a plain part's.
fn tail_is_plain(tail: &[u8]) -> bool {
    let after = tail.get(DATA_END.len()..).unwrap_or_default();
    !holds_cells(after) && !holds(after, b"<!") && !holds(after, b"<?")
}

/// A tag of a plain part's row.
struct Tag<'t> {
    name: &'t [u8],
    kind: TagKind,
    /// Where it ends.
    end: usize,
    /// Its `r` and its `t`.
    r: Option<&'t [u8]>,
    t: Option<&'t [u8]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TagKind {
    Start,
    Empty,
    End,
}

impl<'t> Tag<'t> {
    /// The tag at `at`; `None` for anything but an unprefixed one that declares no namespace.
    fn at(text: &'t [u8], at: usize) -> Option<Tag<'t>> {
        let run = |from: usize, of: fn(&u8) -> bool| {
            let rest = text.get(from..)?;
            Some(from + rest.iter().position(|b| !of(b))?)
        };
        if *text.get(at)? != b'<' {
            return None;
        }
        let end = *text.get(at + 1)? == b'/';
        let from = at + 1 + usize::from(end);
        let mut next = run(from, u8::is_ascii_alphanumeric)?;
        let mut tag = Tag {
            name: text.get(from..next).filter(|name| !name.is_empty())?,
            kind: if end { TagKind::End } else { TagKind::Start },
            end: next + 1,
            r: None,
            t: None,
        };
        if end {
            return (*text.get(next)? == b'>').then_some(tag);
        }
        loop {
            let from = run(next, u8::is_ascii_whitespace)?;
            match text.get(from)? {
                b'>' => {
                    tag.end = from + 1;
                    return Some(tag);
                }
                b'/' if *text.get(from + 1)? == b'>' => {
                    (tag.kind, tag.end) = (TagKind::Empty, from + 2);
                    return Some(tag);
                }
                _ if from == next => return None,
                _ => {}
            }
            let named = run(from, |b| {
                b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-' | b'.')
            })?;
            let name = text.get(from..named)?;
            let mark = *text.get(named + 1)?;
            if name.is_empty() || name.starts_with(b"xmlns") || *text.get(named)? != b'=' || !b"\"'".contains(&mark) {
                return None;
            }
            let value = named + 2;
            let length = text.get(value..)?.iter().position(|b| *b == mark)?;
            let given = text.get(value..value + length)?;
            match name {
                b"r" => tag.r = Some(given),
                b"t" if given.contains(&b'&') => return None,
                b"t" => tag.t = Some(given),
                _ => {}
            }
            next = value + length + 1;
        }
    }
}

/// `digits` as a row's number, where they are one in its plainest form.
fn row_number(digits: &[u8]) -> Option<u32> {
    let plain = (1..=7).contains(&digits.len()) && *digits.first()? != b'0' && digits.iter().all(u8::is_ascii_digit);
    let number = || digits.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0'));
    plain.then(number).filter(|n| *n <= MAX_ROW)
}

/// The cell `reference` names, in its plainest form.
fn cell_named(reference: &[u8]) -> Option<(u32, u32)> {
    let letters = reference.iter().position(|b| !b.is_ascii_uppercase())?;
    let (letters, digits) = reference.split_at(letters);
    if !(1..=3).contains(&letters.len()) {
        return None;
    }
    let column = letters.iter().fold(0, |n, l| n * 26 + u32::from(l - b'A') + 1);
    let row = row_number(digits)?;
    (column <= MAX_COLUMN).then_some((row, column))
}

/// The first place from `at` on that is not white space.
fn past_space(text: &[u8], at: usize) -> usize {
    let rest = text.get(at..).unwrap_or_default();
    let space = rest.iter().position(|b| !b.is_ascii_whitespace());
    at + space.unwrap_or(rest.len())
}

impl<'a> Pass<'a> {
    fn new(values: &'a [(Cell, Value)], map: Option<&'a [Option<usize>]>) -> Pass<'a> {
        Pass {
            writer: Writer::new(values),
            map,
            uses: Uses {
                exact: true,
                ..Uses::default()
            },
            writes: false,
            last_row: 0,
        }
    }

    /// The rows of `text` from `at` on, as far as it holds them whole: where the next one is, or
    /// the end of them all; `None`: not plain.
    fn rows(&mut self, text: &[u8], mut at: usize) -> Option<(usize, bool)> {
        // a row begun before this has its end in `text`, and so has each of its tags
        let rest = text.get(at..)?;
        let last = rest.windows(ROW_END.len()).rposition(|w| w == ROW_END);
        let last = last.map_or(at, |last| at + last + ROW_END.len());
        let rest = text.get(last..)?;
        let end = rest.windows(DATA_END.len()).position(|w| w == DATA_END);
        let whole = end.map_or(last, |end| last + end);
        loop {
            at = past_space(text, at);
            if text.get(at..)?.starts_with(DATA_END) {
                return Some((at, true));
            }
            if at >= whole {
                return Some((at, false));
            }
            at = self.row(text, at)?;
        }
    }

    /// The row at `at`: where it ends.
    fn row(&mut self, text: &[u8], at: usize) -> Option<usize> {
        let row = Tag::at(text, at)?;
        let number = row_number(row.r?).filter(|n| *n > self.last_row)?;
        self.last_row = number;
        match (row.name, row.kind) {
            (b"row", TagKind::Empty) => return Some(row.end),
            (b"row", TagKind::Start) => {}
            _ => return None,
        }
        let (mut at, mut column) = (row.end, 0);
        loop {
            at = past_space(text, at);
            let tag = Tag::at(text, at)?;
            match (tag.name, tag.kind) {
                (b"row", TagKind::End) => return Some(tag.end),
                (b"c", TagKind::Start | TagKind::Empty) => {}
                _ => return None,
            }
            let (row, own) = cell_named(tag.r?)?;
            if row != number || own <= column {
                return None;
            }
            column = own;
            at = self.cell(text, (at, &tag), (row, own))?;
        }
    }

    /// The cell `tag` starts at `start`: where it ends.
    fn cell(&mut self, text: &[u8], (start, tag): (usize, &Tag<'_>), at: (u32, u32)) -> Option<usize> {
        let value = self.writer.wanted(at);
        let shared = tag.t == Some(b"s");
        if tag.kind == TagKind::Empty {
            if shared {
                self.uses.cell(None);
            }
            return Some(tag.end);
        }
        let mut open = value.map(|value| Open::new(value, (start, tag.end)));
        // the text of its one `v`
        let (mut index, mut values) = (None, 0);
        let mut next = tag.end;
        let end = loop {
            let from = past_space(text, next);
            let child = Tag::at(text, from)?;
            next = match (child.name, child.kind) {
                (b"c", TagKind::End) => break child.end,
                (b"f" | b"v" | b"is", TagKind::Empty) => child.end,
                (b"f" | b"v", TagKind::Start) => {
                    let length = text.get(child.end..)?.iter().position(|b| *b == b'<')?;
                    let ends = Tag::at(text, child.end + length)?;
                    if ends.kind != TagKind::End || ends.name != child.name {
                        return None;
                    }
                    if child.name == b"v" {
                        index = (length > 0).then_some((child.end, child.end + length));
                    }
                    ends.end
                }
                (b"is", TagKind::Start) => inline_end(text, child.end)?,
                _ => return None,
            };
            values += usize::from(child.name == b"v");
            match &mut open {
                Some(open) if child.name == b"f" => open.formula = Some(next),
                Some(open) => open.old.push((from, next)),
                None => {}
            }
        };
        if let Some(open) = open {
            if self.writes {
                self.writer.write(text, &open);
            }
        } else if shared {
            self.index(text, index.filter(|_| values == 1))?;
        }
        Some(end)
    }

    /// The index a shared-string cell spells at `span`, counted, or written as the map has it.
    fn index(&mut self, text: &[u8], span: Option<(usize, usize)>) -> Option<()> {
        let spelled = span.and_then(|(from, to)| text.get(from..to));
        if spelled.is_some_and(|text| text.contains(&b'&')) {
            return None;
        }
        let index = spelled.and_then(|text| shared::digits(std::str::from_utf8(text).ok()?));
        let Some(map) = self.map else {
            self.uses.cell(index);
            return Some(());
        };
        let ((from, to), old) = (span?, index?);
        let new = (*map.get(old)?)?;
        if new != old {
            self.writer.copy_to(text, from);
            self.writer.out.extend_from_slice(new.to_string().as_bytes());
            self.writer.copied = to;
        }
        Some(())
    }
}

/// Where the inline string whose content is at `at` ends.
fn inline_end(text: &[u8], mut at: usize) -> Option<usize> {
    let mut depth = 0_usize;
    loop {
        at += text.get(at..)?.iter().position(|b| *b == b'<')?;
        let tag = Tag::at(text, at)?;
        at = tag.end;
        match tag.kind {
            _ if matches!(tag.name, b"c" | b"row") => return None,
            TagKind::End if depth == 0 => return (tag.name == b"is").then_some(at),
            TagKind::End => depth -= 1,
            TagKind::Start => depth += 1,
            TagKind::Empty => {}
        }
    }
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

impl Open {
    fn new(value: usize, tag: (usize, usize)) -> Open {
        Open {
            value,
            tag,
            old: Vec::new(),
            formula: None,
            child: Child::Other,
        }
    }
}

/// The child of a cell being read.
#[derive(Clone, Copy)]
enum Child {
    /// A `v` or an `is`, and where it starts.
    Old(usize),
    Formula,
    Other,
}

/// Writes a text anew, read from its start to its end.
struct Writer<'a> {
    values: &'a [(Cell, Value)],
    /// The value after the one given last.
    next: usize,
    /// The cell met last, and whether each was after the one before.
    last: (u32, u32),
    ascending: bool,
    out: Vec<u8>,
    /// How far the text was copied, or passed over.
    copied: usize,
}

impl<'a> Writer<'a> {
    fn new(values: &'a [(Cell, Value)]) -> Writer<'a> {
        Writer {
            values,
            next: 0,
            last: (0, 0),
            ascending: true,
            out: Vec::new(),
            copied: 0,
        }
    }

    fn copy_to(&mut self, text: &[u8], to: usize) {
        self.out
            .extend_from_slice(text.get(self.copied..to).unwrap_or_default());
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
    fn row(&mut self, text: &[u8], reader: &mut Scan<'_>, entry: &RowEntry) -> Result<(), XmlError> {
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
                        cell = value.map(|value| Open::new(value, (start, end)));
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
                Token::End if depth == 0 => return Ok(()),
                Token::End => {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(cell) = cell.take() {
                            self.write(text, &cell);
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
    fn write(&mut self, text: &[u8], cell: &Open) {
        let Some((_, value)) = self.values.get(cell.value) else {
            return;
        };
        let (start, end) = cell.tag;
        let tag = text.get(start..end).unwrap_or_default();
        if tag.ends_with(b"/>") {
            return; // it holds nothing
        }
        self.copy_to(text, start);
        let prefix = start_tag(tag, kind(value), &mut self.out);
        self.copied = end;
        let at = cell.old.first().map(|(start, _)| *start).or(cell.formula);
        self.copy_to(text, at.unwrap_or(end));
        write_value(value, &prefix, &mut self.out);
        for (start, end) in &cell.old {
            self.copy_to(text, *start);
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
mod same_tests;
#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#;

    fn given(rows: &str, values: &[(&str, Value)]) -> String {
        let at = |(name, value): &(&str, Value)| (Cell::parse(name).unwrap(), value.clone());
        let mut values: Vec<_> = values.iter().map(at).collect();
        values.sort_by_key(|(cell, _)| (cell.row, cell.column));
        let bytes: Arc<[u8]> = format!("{HEAD}{rows}</sheetData></worksheet>").into_bytes().into();
        let out = text("s", (&bytes, 0), &Limits::default(), &values).unwrap();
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
