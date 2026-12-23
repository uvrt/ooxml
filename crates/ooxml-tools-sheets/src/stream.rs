//! Owns: an Excel workbook read as Markdown where it lies, a window of rows at a time
//! ([`XlsxStream`], round 71): each sheet of the workbook, in its order, in chunks of bounded
//! size ([`Chunks`]) or written to a sink ([`XlsxStream::write_markdown`]), with the records
//! of the pictures shown ([`Picture`]). Asked for ([`XlsxStream::described`]), a description
//! of each, supplied by the caller in any order and framed in after the marker's line (the
//! supply protocol, `ooxml_markdown::supply`, as the Word and deck streams drive it).
//!
//! What it writes, per sheet: a label line `Sheet: Name (A1:F2000)`, the range the sheet's
//! `dimension` gives (none without one), ` (hidden)` after it for a hidden or very hidden
//! sheet; then its cells as a GFM table: the first row holding a shown value is the header,
//! the rows after it that hold one are its rows (rows that show nothing are left out); a
//! cell's value as its number format shows it in en-US (`ooxml_numfmt`, the readers' shown
//! value), its lines joined by `<br>`, Markdown and `|` escaped; a formula cell with no saved
//! value (a generator's workbook, never calculated) as its formula, a code span `` `=1+1` ``
//! (a shared group's other cell its group's text moved to it; `` `=…` `` where the text is
//! withheld), so that it is not read as a value. The table's columns are the
//! `dimension`'s, else those the first window of rows fills. Then the pictures (a marker with
//! the picture's name as title) and charts (the outline's `[chart: …]` line) its drawings
//! show, in anchor order. Sheets are apart by a blank line, and so are the blocks of one.
//! Asked for ([`RepeatedRows::Once`]), a run of identical rows is its first row and one row
//! that says which rows it stands for (`repeats`).
//!
//! **Known differences** from a reading of the whole sheet:
//! - a later window of rows that fills a column outside the table's ends it; a new table
//!   starts with the columns of both, its header the sheet's header row again (empty above
//!   the new columns);
//! - a merged area's other cells are written as the file stores them (Excel stores them
//!   empty): `mergeCells` comes after the rows and is not waited for;
//! - rows are written in the order the file stores them, a cell in the row that holds it.
//!
//! Memory: the workbook's structure, its shared strings and styles (read whole, as the store
//! reads them), and one window of a sheet's rows ([`WINDOW_ROWS`]); a sheet's drawing and
//! charts are read through a version of the package of their own, dropped after the sheet.
//! What grows with the workbook: the records.
//!
//! Must not: write the package, call back into its caller, read a sheet's store, or keep a
//! window's rows after its text is written.

mod drawing;
mod repeats;

use drawing::{drawing, objects, What};
use ooxml_base::supply::{Ahead, Asks, Described, Piece, SupplyError};
use ooxml_markdown::runs::{code, destination, escape};
use ooxml_markdown::supply::{Frame, Lines, Pieces, Slot, Supplied};
use ooxml_numfmt::CellFormat;
use ooxml_opc::{OpcError, StreamError, StreamedPackage, TreeScope};
use ooxml_sheets::book::{Cache, Refusal, SheetEntry};
use ooxml_sheets::cells::{area_of, ReadSettings, SheetPiece, SheetReader, TypedCell, TypedRow, ValueType};
use ooxml_sheets::{column_letters, SheetsError, Workbook};
use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, LazyLock};

pub use repeats::RepeatedRows;
use repeats::Run;

/// The rows a window holds: the most of a sheet held at once.
pub const WINDOW_ROWS: usize = 1024;

/// How values are shown: en-US (round 71, Q9a).
static SETTINGS: LazyLock<ReadSettings> = LazyLock::new(ReadSettings::default);

/// Why a package cannot be read as a workbook's Markdown where it lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XlsxStreamError {
    /// The package, or a part of it ([`StreamError`]: encrypted, legacy binary, not OPC,
    /// damaged, over a limit).
    Package(StreamError),
    /// An OPC package with no workbook part, another kind's main part, or a binary workbook.
    NotWorkbook(String),
    /// A sheet that cannot be read.
    Sheet {
        /// Its name.
        name: String,
        /// What is wrong.
        message: String,
    },
}

impl std::fmt::Display for XlsxStreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            XlsxStreamError::Package(error) => error.fmt(f),
            XlsxStreamError::NotWorkbook(why) => write!(f, "not an Excel workbook: {why}"),
            XlsxStreamError::Sheet { name, message } => write!(f, "sheet {name:?}: {message}"),
        }
    }
}

impl std::error::Error for XlsxStreamError {}

impl From<StreamError> for XlsxStreamError {
    fn from(error: StreamError) -> XlsxStreamError {
        XlsxStreamError::Package(error)
    }
}

impl From<OpcError> for XlsxStreamError {
    fn from(error: OpcError) -> XlsxStreamError {
        XlsxStreamError::Package(error.into())
    }
}

impl XlsxStreamError {
    /// A sheet's error: the package's as [`XlsxStreamError::Package`].
    fn of_sheet(name: &str, error: SheetsError) -> XlsxStreamError {
        match error {
            SheetsError::Package(error) => error.into(),
            other => XlsxStreamError::Sheet {
                name: name.to_owned(),
                message: other.to_string(),
            },
        }
    }
}

/// A picture a sheet shows: where its marker is, what it shows and from where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Its place among the pictures, from 1.
    pub ordinal: usize,
    /// Where its marker (`![`) starts in the Markdown, in characters.
    pub offset: Option<usize>,
    /// What the marker links to: the media part, or an external picture's URI (empty where
    /// the picture names none).
    pub target: String,
    /// The relationship that names it (`r:embed`, or `r:link` for a linked picture).
    pub rel_id: Option<String>,
    /// The drawing part it is on.
    pub source_part: String,
    /// Its alternative text (`xdr:cNvPr/@descr`).
    pub alt: String,
    /// Its title, the shape's name (`xdr:cNvPr/@name`).
    pub title: Option<String>,
    /// Its size in EMU: its own frame's (`a:xfrm/a:ext`), else its anchor's.
    pub size_emu: Option<(i64, i64)>,
    /// That size in pixels at 96 dpi.
    pub size_px: Option<(i64, i64)>,
    /// Whether it is outside the package (`TargetMode="External"`; never fetched).
    pub external: bool,
    /// The sheet's name.
    pub sheet: String,
    /// The cell its anchor starts at (`B3`); `None` for an absolute anchor.
    pub anchor: Option<String>,
    /// The sheet's name, as the heading the picture is under.
    pub heading: Option<String>,
}

/// What a reading held at most, and what it read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    /// The sheets written.
    pub sheets: usize,
    /// The rows written (header rows included, once per table).
    pub rows: usize,
    /// The rows a note stands for ([`RepeatedRows::Once`]), not among `rows`: together the
    /// two are the `rows` of [`RepeatedRows::All`]. A note is in neither.
    pub rows_repeated: usize,
    /// The tables a later window's wider columns started.
    pub tables_widened: usize,
    /// The formula cells with no saved value, written as their formula's text.
    pub formulas_unsaved: usize,
    /// The largest piece of Markdown written at once (a window's rows), in bytes.
    pub largest_piece: usize,
    /// Where descriptions are asked for: the most requests outstanding at once.
    pub outstanding_peak: usize,
    /// Where descriptions are asked for: the most Markdown held at once behind an
    /// unanswered request, in bytes.
    pub held_peak: usize,
}

/// What a reading met, once it has ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pass {
    /// The pictures, in the order of their markers.
    pub pictures: Vec<Picture>,
    /// What it held at most.
    pub counters: Counters,
}

/// An Excel workbook read where it lies: its structure read, its sheets read as Markdown on
/// demand ([`XlsxStream::markdown`], [`XlsxStream::write_markdown`]).
pub struct XlsxStream {
    package: StreamedPackage,
    workbook: Arc<Workbook>,
}

impl std::fmt::Debug for XlsxStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XlsxStream")
            .field("sheets", &self.workbook.sheets().len())
            .finish_non_exhaustive()
    }
}

impl XlsxStream {
    /// `package` as a workbook: its main part found (the package's officeDocument
    /// relationship) and checked to be an Excel workbook's, its sheet list read.
    ///
    /// # Errors
    /// [`XlsxStreamError::NotWorkbook`] where the package has no workbook part, declares
    /// another kind's main part, or is a binary workbook; the parts' errors.
    pub fn open(package: StreamedPackage) -> Result<XlsxStream, XlsxStreamError> {
        let workbook = Workbook::from_package_checked(package.package().clone()).map_err(|error| match error {
            SheetsError::Refused(refusal @ (Refusal::NotAWorkbook | Refusal::Xls | Refusal::Xlsb)) => {
                XlsxStreamError::NotWorkbook(refusal.message().to_owned())
            }
            SheetsError::Refused(refusal) => XlsxStreamError::Package(StreamError::Corrupt {
                part: None,
                message: refusal.message().to_owned(),
            }),
            SheetsError::Package(error) => error.into(),
            other => XlsxStreamError::NotWorkbook(other.to_string()),
        })?;
        let workbook = workbook.with_xml_limits(package.limits().xml);
        Ok(XlsxStream {
            package,
            workbook: Arc::new(workbook),
        })
    }

    /// The package read.
    #[must_use]
    pub fn package(&self) -> &StreamedPackage {
        &self.package
    }

    /// The workbook part's name.
    #[must_use]
    pub fn main_part(&self) -> &str {
        self.workbook.part()
    }

    /// The sheets' names, in the workbook's order.
    pub fn sheet_names(&self) -> impl Iterator<Item = &str> {
        self.workbook.sheets().iter().map(|s| s.name.as_str())
    }

    /// The drawing parts the sheets show, in the workbook's order, each once: where the
    /// pictures the Markdown shows are (their external links, say).
    ///
    /// # Errors
    /// A sheet's relationships part's.
    pub fn drawing_parts(&self) -> Result<Vec<String>, XlsxStreamError> {
        let mut parts: Vec<String> = Vec::new();
        for sheet in self.workbook.sheets().iter().filter_map(|s| s.part.as_deref()) {
            for part in self.package.relationships(sheet)?.iter().filter_map(drawing) {
                if !parts.contains(&part) {
                    parts.push(part);
                }
            }
        }
        Ok(parts)
    }

    /// The sheets as Markdown in chunks of at most `chunk_chars` characters (at least 1).
    /// The chunks hold nothing of the stream: they can outlive it and move to another thread.
    #[must_use]
    pub fn markdown(&self, chunk_chars: usize) -> Chunks {
        self.described(chunk_chars, Asks::default(), Ahead::default(), RepeatedRows::All)
    }

    /// As [`XlsxStream::markdown`], asking for the descriptions of the pictures where `asks`
    /// names them: each marker shown gives a request, right after the sheet's drawing is
    /// read ([`Chunks::next_piece`]), answered in any order ([`Chunks::supply`]) while the
    /// reading reads on within `ahead`. With nothing asked, no request comes and the text is
    /// [`XlsxStream::markdown`]'s. A sheet shows no embedded object: none is asked for.
    /// `repeated` says how a run of identical rows is written.
    #[must_use]
    pub fn described(&self, chunk_chars: usize, asks: Asks, ahead: Ahead, repeated: RepeatedRows) -> Chunks {
        Chunks(Supplied::new(
            self.sheets(asks, WINDOW_ROWS, repeated),
            chunk_chars,
            ahead,
        ))
    }

    /// The sheets as Markdown written to `sink`, a window at a time; what the reading met.
    ///
    /// # Errors
    /// As [`Chunks`], and `sink`'s ([`XlsxStreamError::Package`] [`StreamError::Io`]).
    pub fn write_markdown(&self, sink: &mut dyn Write) -> Result<Pass, XlsxStreamError> {
        let mut sheets = self.sheets(Asks::default(), WINDOW_ROWS, RepeatedRows::All);
        while let Some(text) = sheets.next_text()? {
            sink.write_all(text.as_bytes())
                .map_err(|e| StreamError::Io(e.to_string()))?;
        }
        Ok(sheets.pass())
    }

    fn sheets(&self, asks: Asks, window: usize, repeated: RepeatedRows) -> Sheets {
        Sheets {
            workbook: Arc::clone(&self.workbook),
            window,
            repeated,
            next: 0,
            sheet: None,
            asks,
            written: 0,
            slots: Vec::new(),
            pictures: Vec::new(),
            counters: Counters::default(),
        }
    }

    #[cfg(test)]
    fn windows_of(&self, window: usize, repeated: RepeatedRows) -> Sheets {
        self.sheets(Asks::default(), window, repeated)
    }
}

/// The sheet being written.
struct Sheet {
    entry: SheetEntry,
    reader: Option<SheetReader<'static>>,
    /// The `dimension`'s range, as written.
    dimension: Option<String>,
    labelled: bool,
    table: Table,
}

/// A sheet's table as it is written.
#[derive(Default)]
struct Table {
    /// The columns the `dimension` gives (first, last; from 1).
    given: Option<(u32, u32)>,
    /// The open table's columns.
    columns: Option<(u32, u32)>,
    /// The header row's cells as written (Markdown), by column, in column order.
    header: Vec<(u32, String)>,
    /// How a run of identical rows is written.
    repeated: RepeatedRows,
    /// The run the last row written started, where runs are written once.
    run: Option<Run>,
    /// Each number format read once.
    formats: HashMap<Option<Arc<str>>, CellFormat>,
    /// The formula cells with no saved value written since the count was last taken.
    unsaved: usize,
}

impl Table {
    /// A row's cells as written (Markdown), by column; empty where it shows nothing. A
    /// formula cell with no saved value shows its formula ([`unsaved`]).
    fn shown(&mut self, row: &TypedRow, date1904: bool, reader: &SheetReader<'_>) -> Vec<(u32, String)> {
        let mut out = Vec::new();
        for cell in &row.cells {
            if cell.t == ValueType::Blank {
                if let Some(formula) = unsaved(cell, reader) {
                    self.unsaved += 1;
                    out.push((cell.cell.column, formula));
                }
                continue;
            }
            let Some(value) = cell.shown_value() else { continue };
            let format = self
                .formats
                .entry(cell.format.clone())
                .or_insert_with(|| CellFormat::new(cell.format.as_deref(), &SETTINGS.locale));
            // a value no format can show (`####` whatever the width) as General shows it
            let text = format
                .text(value, date1904)
                .or_else(|| CellFormat::new(None, &SETTINGS.locale).text(value, date1904))
                .unwrap_or_default();
            if !text.is_empty() {
                out.push((cell.cell.column, cell_markdown(&text)));
            }
        }
        out
    }

    /// The window's rows written to `out` as table rows (a header and table opened where
    /// none is, a new one where the window fills a column outside the open one's), counted
    /// in `counters`.
    fn write(
        &mut self,
        rows: &[TypedRow],
        date1904: bool,
        reader: &SheetReader<'_>,
        out: &mut String,
        counters: &mut Counters,
    ) {
        let shown: Vec<(u32, Vec<(u32, String)>)> = rows
            .iter()
            .map(|r| (r.number, self.shown(r, date1904, reader)))
            .filter(|(_, cells)| !cells.is_empty())
            .collect();
        let Some(extent) = extent(shown.iter().flat_map(|(_, cells)| cells).map(|(c, _)| *c)) else {
            return;
        };
        let mut rows = shown.into_iter();
        match self.columns {
            None => {
                let Some((number, header)) = rows.next() else { return };
                let columns = self.given.unwrap_or(extent);
                let columns = (columns.0.min(extent.0), columns.1.max(extent.1));
                self.header = header;
                self.open(columns, out);
                counters.rows += 1;
                if self.repeated == RepeatedRows::Once {
                    self.run = Some(Run::new(number, self.header.clone()));
                }
            }
            Some(open) if extent.0 < open.0 || extent.1 > open.1 => {
                self.end_run(out, counters);
                out.push('\n');
                self.open((open.0.min(extent.0), open.1.max(extent.1)), out);
                counters.rows += 1;
                counters.tables_widened += 1;
            }
            Some(_) => {}
        }
        let columns = self.columns.unwrap_or(extent);
        for (number, cells) in rows {
            if self.run.as_mut().is_some_and(|run| run.takes(number, &cells)) {
                continue;
            }
            self.end_run(out, counters);
            line(columns, &cells, out);
            counters.rows += 1;
            if self.repeated == RepeatedRows::Once {
                self.run = Some(Run::new(number, cells));
            }
        }
    }

    /// The open run ended, if there is one: its repeats written to `out` as their note, or
    /// in full where they are too few for one.
    fn end_run(&mut self, out: &mut String, counters: &mut Counters) {
        let (Some(run), Some(columns)) = (self.run.take(), self.columns) else {
            return;
        };
        if let Some(note) = run.note() {
            line(columns, &[(columns.0, note)], out);
            counters.rows_repeated += run.repeats();
        } else {
            for _ in 0..run.repeats() {
                line(columns, &run.cells, out);
            }
            counters.rows += run.repeats();
        }
    }

    /// A table over `columns` opened: its header row and delimiter row written.
    fn open(&mut self, columns: (u32, u32), out: &mut String) {
        self.columns = Some(columns);
        line(columns, &self.header, out);
        out.push('|');
        for _ in columns.0..=columns.1 {
            out.push_str(" --- |");
        }
        out.push('\n');
    }
}

/// The first and last of `columns`.
fn extent(columns: impl Iterator<Item = u32>) -> Option<(u32, u32)> {
    columns.fold(None, |found, c| match found {
        None => Some((c, c)),
        Some((first, last)) => Some((first.min(c), last.max(c))),
    })
}

/// A formula cell with no saved value (a workbook a generator wrote, never calculated) as a
/// GFM cell: its formula's text after `=` as a code span, so that it is not read as a value
/// (`` `=1+1` ``); a shared group's other cell its group's text moved to it; `` `=…` `` where
/// the text is withheld or cannot be known. `None` for any other cell.
fn unsaved(cell: &TypedCell, reader: &SheetReader<'_>) -> Option<String> {
    let formula = cell.formula.as_ref().filter(|f| f.cache == Cache::Absent)?;
    let text = match &formula.text {
        Some(text) => Some(text.clone()),
        None if formula.shared_from.is_some() => reader.member_text(cell),
        None => None,
    };
    let shown = match text {
        // a code span cannot span lines in a table row: a line break is a space, as in a span
        Some(text) => format!("={}", text.replace("\r\n", " ").replace(['\r', '\n'], " ")),
        None => "=\u{2026}".to_owned(),
    };
    // GFM splits a row at `|` before it reads code spans: escaped, it is `|` in the span
    Some(code(&shown).replace('|', "\\|"))
}

/// A table row over `columns`, its cells (Markdown) from `cells` (by column, in column order).
fn line(columns: (u32, u32), cells: &[(u32, String)], out: &mut String) {
    let mut cells = cells.iter().peekable();
    out.push('|');
    for column in columns.0..=columns.1 {
        out.push(' ');
        while cells.next_if(|(c, _)| *c < column).is_some() {}
        if let Some((_, text)) = cells.next_if(|(c, _)| *c == column) {
            out.push_str(text);
        }
        out.push_str(" |");
    }
    out.push('\n');
}

/// A cell's shown text as a GFM cell: each line escaped, `|` too, the lines joined by `<br>`.
fn cell_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (k, line) in text.lines().enumerate() {
        if k > 0 {
            out.push_str("<br>");
        }
        let line = escape(line);
        if line.contains('|') {
            out.push_str(&line.replace('|', "\\|"));
        } else {
            out.push_str(&line);
        }
    }
    out
}

/// The sheets read one window at a time.
struct Sheets {
    workbook: Arc<Workbook>,
    window: usize,
    repeated: RepeatedRows,
    /// The next sheet's place in the list.
    next: usize,
    sheet: Option<Sheet>,
    asks: Asks,
    /// The characters written so far.
    written: usize,
    slots: Vec<Slot>,
    pictures: Vec<Picture>,
    counters: Counters,
}

impl Sheets {
    fn pass(&self) -> Pass {
        Pass {
            pictures: self.pictures.clone(),
            counters: self.counters,
        }
    }

    /// The next piece of text; `None` past the last sheet.
    fn piece(&mut self) -> Result<Option<String>, XlsxStreamError> {
        loop {
            if self.sheet.is_none() {
                let Some(entry) = self.workbook.sheets().get(self.next).cloned() else {
                    return Ok(None);
                };
                self.next += 1;
                let reader = if entry.holds_cells() {
                    Some(
                        SheetReader::new(&self.workbook, &entry, &SETTINGS, self.window)
                            .map_err(|e| XlsxStreamError::of_sheet(&entry.name, e))?,
                    )
                } else {
                    None
                };
                self.sheet = Some(Sheet {
                    entry,
                    reader,
                    dimension: None,
                    labelled: false,
                    table: Table {
                        repeated: self.repeated,
                        ..Table::default()
                    },
                });
            }
            let mut text = String::new();
            let done = self.read_on(&mut text)?;
            if done {
                self.end_sheet(&mut text)?;
            }
            if !text.is_empty() {
                self.counters.largest_piece = self.counters.largest_piece.max(text.len());
                self.written += text.chars().count();
                return Ok(Some(text));
            }
        }
    }

    /// The sheet's label line, written once, before its first block.
    fn label(&mut self, out: &mut String) {
        let Some(sheet) = self.sheet.as_mut().filter(|s| !s.labelled) else {
            return;
        };
        sheet.labelled = true;
        if self.counters.sheets > 0 {
            out.push('\n');
        }
        self.counters.sheets += 1;
        out.push_str("Sheet: ");
        out.push_str(&escape(&ooxml_base::pystr::py_flat(&sheet.entry.name)));
        if let Some(range) = &sheet.dimension {
            out.push_str(&format!(" ({range})"));
        }
        if !sheet.entry.visible() {
            out.push_str(" (hidden)");
        }
        out.push('\n');
    }

    /// The sheet's next window written to `out`; whether its rows have ended.
    fn read_on(&mut self, out: &mut String) -> Result<bool, XlsxStreamError> {
        let date1904 = self.workbook.date1904();
        loop {
            let Some(sheet) = self.sheet.as_mut() else {
                return Ok(true);
            };
            let Some(reader) = sheet.reader.as_mut() else {
                return Ok(true);
            };
            let piece = reader
                .next_piece()
                .map_err(|e| XlsxStreamError::of_sheet(&sheet.entry.name, e))?;
            match piece {
                None => {
                    sheet.table.end_run(out, &mut self.counters);
                    return Ok(true);
                }
                Some(SheetPiece::Element(element)) => {
                    if ooxml_xml::view::local(&element) == "dimension" {
                        let reference = element.attribute(None, "ref").unwrap_or_default().trim().to_owned();
                        if let Some(area) = area_of(&reference) {
                            sheet.table.given = Some((area.first.column, area.last.column));
                            sheet.dimension = Some(reference);
                        }
                    }
                }
                Some(SheetPiece::Rows(rows)) => {
                    let mut table = String::new();
                    let opened = sheet.table.columns.is_some();
                    sheet
                        .table
                        .write(&rows, date1904, reader, &mut table, &mut self.counters);
                    self.counters.formulas_unsaved += std::mem::take(&mut sheet.table.unsaved);
                    if table.is_empty() {
                        continue;
                    }
                    self.label(out);
                    if !opened {
                        out.push('\n');
                    }
                    out.push_str(&table);
                    return Ok(false);
                }
            }
        }
    }

    /// The sheet ended: its label (where no table wrote it), then its drawings' pictures and
    /// charts, each a block of its own; its records placed.
    fn end_sheet(&mut self, out: &mut String) -> Result<(), XlsxStreamError> {
        self.label(out);
        let Some(sheet) = self.sheet.take() else { return Ok(()) };
        let Some(part) = sheet.entry.part.as_deref() else {
            return Ok(());
        };
        // the drawings' and charts' trees kept in a scope of their own, dropped here
        let package = self.workbook.package().scoped(TreeScope::new(|_| false));
        let found = objects(&package, part).map_err(|e| XlsxStreamError::of_sheet(&sheet.entry.name, e.into()))?;
        let name = sheet.entry.name;
        for object in found {
            out.push('\n');
            let start = self.written + out.chars().count();
            let anchor = object
                .cell
                .map(|(row, column)| format!("{}{row}", column_letters(column).unwrap_or_default()));
            match object.what {
                What::Chart(line) => out.push_str(&line),
                What::Picture(shown) => {
                    let title = match &shown.title {
                        Some(title) => format!(" \"{}\"", title.replace('\\', "\\\\").replace('"', "\\\"")),
                        None => String::new(),
                    };
                    let marker = out.len();
                    out.push_str(&format!(
                        "![{}]({}{title})",
                        escape(&ooxml_base::pystr::py_flat(&shown.alt)),
                        destination(&shown.target)
                    ));
                    self.pictures.push(Picture {
                        ordinal: self.pictures.len() + 1,
                        offset: Some(start),
                        size_px: shown.size_px(),
                        target: shown.target,
                        rel_id: shown.rel_id,
                        source_part: object.part,
                        alt: shown.alt,
                        title: shown.title,
                        size_emu: shown.size_emu,
                        external: shown.external,
                        sheet: name.clone(),
                        anchor,
                        heading: Some(name.clone()),
                    });
                    if self.asks.asks(Described::Picture) {
                        self.slots.push(Slot {
                            kind: Described::Picture,
                            ordinal: self.pictures.len(),
                            at: out.len() + 1,
                            marker,
                            frame: Frame::Block(Lines::Top),
                        });
                    }
                }
            }
            out.push('\n');
        }
        Ok(())
    }
}

impl Pieces for Sheets {
    type Error = XlsxStreamError;

    fn next_text(&mut self) -> Result<Option<String>, XlsxStreamError> {
        self.piece()
    }

    fn take_slots(&mut self) -> Vec<Slot> {
        std::mem::take(&mut self.slots)
    }

    fn written(&self) -> usize {
        self.written
    }

    fn inserted(&mut self, at: usize, chars: usize) {
        self.written += chars;
        for picture in &mut self.pictures {
            if let Some(o) = picture.offset.as_mut().filter(|o| **o >= at) {
                *o += chars;
            }
        }
    }
}

/// The sheets' Markdown in chunks of at most a given number of characters, read as they are
/// asked for; what the reading met, once it has ended ([`Chunks::pass`]). Asked for
/// descriptions ([`XlsxStream::described`]), its pieces ([`Chunks::next_piece`]) are text and
/// requests.
pub struct Chunks(Supplied<Sheets>);

impl std::fmt::Debug for Chunks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chunks").finish_non_exhaustive()
    }
}

impl Chunks {
    /// As it is, each request carrying the last `chars` characters (at most) of the
    /// Markdown before its marker, written without descriptions, and where the marker starts
    /// in it (`ooxml_markdown::supply::Supplied::with_before`).
    #[must_use]
    pub fn with_before(self, chars: usize) -> Chunks {
        Chunks(self.0.with_before(chars))
    }

    /// Picture `ordinal`'s record (its offset `None`).
    #[must_use]
    pub fn picture(&self, ordinal: usize) -> Option<Picture> {
        let mut picture = self.0.reading().pictures.get(ordinal.checked_sub(1)?)?.clone();
        picture.offset = None;
        Some(picture)
    }

    /// What the reading met so far (all of it once the chunks have ended).
    #[must_use]
    pub fn pass(&self) -> Pass {
        let mut pass = self.0.reading().pass();
        (pass.counters.outstanding_peak, pass.counters.held_peak) = self.0.peaks();
        pass
    }

    /// The next piece: a request, a wait or text, as the Word stream's
    /// (`ooxml_markdown::supply::Supplied::next_piece`). `None` at the end.
    pub fn next_piece(&mut self) -> Option<Result<Piece, XlsxStreamError>> {
        self.0.next_piece()
    }

    /// The answer to the request for the description of `kind` `ordinal`: `None` or empty
    /// text, the marker alone; else the text, a block of its own after the marker's.
    ///
    /// # Errors
    /// [`SupplyError`]: no such request is outstanding, or it was answered.
    pub fn supply(&mut self, kind: Described, ordinal: usize, text: Option<&str>) -> Result<(), SupplyError> {
        self.0.supply(kind, ordinal, text)
    }
}

impl Iterator for Chunks {
    type Item = Result<String, XlsxStreamError>;

    /// The next chunk of text. A reading asked for descriptions ([`XlsxStream::described`])
    /// is read with [`Chunks::next_piece`]: here it ends at its first request.
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next_text()
    }
}

#[cfg(test)]
mod tests;
