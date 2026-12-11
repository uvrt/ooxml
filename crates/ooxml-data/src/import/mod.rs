//! Imports: an export (CSV, TSV, a JSON array or NDJSON; from a path or a stream; plain or
//! zstd-compressed) read into a store of the cache directory.
//!
//! An import reads the export twice, with memory bounded by one chunk however long the
//! export is:
//!
//! 1. **Scan**, outside any lock: the bytes are hashed into the export's key (the recipe,
//!    [`Import::recipe`], and the bytes as decompressed), every field is parsed, each
//!    column's type is chosen from all of its values ([`infer`]'s rules), and every limit
//!    is checked. Everything an export can be refused for is found here, before anything
//!    is written. A stream, or a compressed export, is copied as decoded into a spool file
//!    in the cache directory, so the second pass reads it again without decoding.
//! 2. If the key's store is there, it is reused (after its own limits are checked against
//!    the directory's). Otherwise [`CacheDir::get_or_build`] builds it under the key's
//!    lock: the export is read again, its records converted chunk by chunk, with each
//!    chunk's statistics, and hashed again: an export that changed between the passes is
//!    refused. Another process importing the same export waits for the lock and reuses the
//!    store.
//!
//! A JSON export's arrays are child tables ([`tables`]), written beside the root in the
//! one store file. Each table's chunk is written when it has 65,536 rows; when the open
//! chunks of all tables together hold 64 MiB of fields, the largest is written early. So
//! an import holds one 64 MiB budget of fields (plus 8 bytes per pending value and the
//! dictionaries), and one record, however many tables it has.
//!
//! A delimited export's column whose cells are all JSON objects or arrays is expanded as a
//! JSON export's would be ([`cells`]): its objects as dotted columns, its arrays as child
//! tables. The scan finds those columns without holding them.
//!
//! An export written for a locale is read as it is written ([`readings`]): its delimiter is
//! found in its first bytes ([`delimit`]), numbers with a decimal comma or point and with
//! groups, and dates day or month first. Each column is read one way, decided on all its
//! values ([`infer::Seen::decide`]): a column whose values read both ways is read the way of
//! the import's locale ([`Import::locale`]), and reported as ambiguous with its first such
//! value ([`ColumnReading`], kept in the column's metadata). A schema
//! ([`Import::schema`]) reads a column otherwise: a type, a decimal mark, a date order.
//!
//! Excel is the reference: Excel for Mac opened made-up CSV files under six locales (the
//! oracle's `excel/observations/csv-open-excel.json`, tested in `tests/locale.rs`); a column
//! read the way of an en-US host reads each value as Excel reads its cell, except where it
//! differs on purpose (each in the oracle's `decisions.toml`):
//! - **the delimiter** (`csv-delimiter-from-data-2026-12-11`): Excel splits a CSV on one
//!   separator, the system's (Mac: `,` under en_US, en_GB and ja_JP, none of `,` `;` tab under
//!   nl_NL, de_DE and fr_FR); the import finds it in the data, as one host gets exports from
//!   several locales. A `sep=` line splits the same in both;
//! - **one reading per column** (`csv-one-reading-per-column-2026-12-11`): Excel reads each
//!   cell on its own, so a column of `03/04/2026` and `13/04/2026` holds 4 March and a text;
//!   the import reads a column one way (3 and 13 April);
//! - **no data conversion** (`csv-no-data-conversion-2026-12-11`): for `007`, a number of more
//!   than 15 digits or `1e3`, Excel asks whether to convert; the import keeps `007` text (a
//!   code) and integers exact, and reads `1e3` as 1000;
//! - **ISO with a `T`** (`csv-iso-t-timestamp-2026-12-11`): Excel opens `2026-04-03T13:45:00`
//!   as text; it is a timestamp here;
//! - **dates with points** (`csv-dotted-dates-2026-12-11`): Excel for en-US reads `3.4.2026` as
//!   text; the import reads it as dates with `/` are read, in the column's order;
//! - **two-digit years** (`csv-two-digit-year-windows-2026-12-11`): Excel for Mac reads `30` to
//!   `49` as 2030-2049; Windows' documented rule for imported dates, 00-29 as 2000-2029 and
//!   30-99 as 1930-1999, is followed.
//!
//! Excel for Mac reads a CSV's values with a decimal point and month first under every locale
//! it was started in, so the decimal comma and day-first readings follow Windows' documented
//! behaviour (the system's decimal mark and date order) with the same grammar. Currency
//! symbols, month names and times alone, which Excel reads, stay text for now.
//!
//! A host watches a long import ([`crate::ImportWatch`]): its progress is reported, and a
//! cancel stops it at the next check -- each chunk, at most 16 MiB of the export apart, and
//! while it waits for another build's lock. A cancelled import leaves no temporary file and
//! no spool, and lets its lock go.
//!
//! A session that kept an import's [`ContentKey`] finds its store again with
//! [`CacheDir::open_import`], without reading the export.
//!
//! Spool files hold an advisory lock while their import runs; an import deletes the
//! spool files whose lock it can take (their process died).

mod cells;
mod columns;
mod csv;
mod delimit;
mod forced;
mod infer;
mod json;
mod readings;
mod schema;
mod tables;
mod zstd;

pub use schema::{Ambiguity, ColumnRead, ColumnReading, DateOrder, Delimiter, DelimiterBy, ReadAs, ReadBy};

use crate::format::{CHUNK_ROWS, FIELD_ROLE};
use crate::watch::Ticker;
use crate::{CacheDir, ContentHasher, ContentKey, DataError, Limits, Location, Origin, Store, StoreWriter};
use crate::{ImportPhase, ImportWatch, TableSpec};
use arrow_schema::{Field, Schema};
use columns::Column;
use delimit::Found;
use infer::{Cell, Decided, Kind, Seen};
use ooxml_numfmt::Locale;
use readings::Reading;
use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use tables::{Role, Source, Tables};

/// Metadata key: the export's bytes, as decompressed.
const META_EXPORT_BYTES: &str = "ooxml-data.export_bytes";
/// Metadata key: the bytes of the export's longest field.
const META_LONGEST: &str = "ooxml-data.longest_field";
/// Metadata key: the records shorter than the header, padded with blanks.
const META_PADDED: &str = "ooxml-data.padded_rows";
/// Metadata key: the line of the first padded record.
const META_FIRST_PADDED: &str = "ooxml-data.first_padded_line";
/// Metadata key: the empty lines skipped.
const META_EMPTY_LINES: &str = "ooxml-data.empty_lines";
/// Metadata key: a delimited export's delimiter.
const META_DELIMITER: &str = "ooxml-data.delimiter";
/// Metadata key: how it was chosen ([`DelimiterBy`]).
const META_DELIMITER_BY: &str = "ooxml-data.delimiter_by";
/// A column's metadata key: how it was read ([`ColumnReading`], as JSON).
const FIELD_READING: &str = "ooxml-data.reading";
/// Metadata key: a delimited export's expanded columns, as JSON (`[[place, name], ...]`).
const META_EXPANDED: &str = "ooxml-data.expanded";
/// A column's metadata key: its header as the export wrote it, where the column's name
/// differs (an empty or repeated header).
const FIELD_HEADER: &str = "ooxml-data.header";
/// The bytes of fields the chunks of all tables hold before the largest is written,
/// whatever its rows.
pub(crate) const CHUNK_BYTES: usize = 64 << 20;

/// The next spool file's number in this process.
static NEXT_SPOOL: AtomicU64 = AtomicU64::new(0);

/// An export's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Comma-separated.
    Csv,
    /// Tab-separated (quoted as CSV is).
    Tsv,
    /// A JSON array of objects, or one JSON object per line (NDJSON): told apart by the
    /// first byte.
    Json,
}

/// How an export is read: its recipe. Two imports of the same bytes with different recipes
/// build different stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// The format.
    pub format: Format,
    /// CSV and TSV: the first record names the columns (else they are `column 1`, ...).
    pub header: bool,
    /// CSV: the delimiter, found in the export by default. TSV's is a tab.
    pub delimiter: Delimiter,
    /// The host's locale: how a column whose numbers or dates read both ways is read (its
    /// decimal separator and date order; a year-first order reads month first, as en-US),
    /// and the one column of an export with no delimiter is split on (its list separator).
    /// A column whose values read one way only is read that way, whatever the locale.
    pub locale: Locale,
    /// Columns read otherwise than detected: a type, a decimal mark, a date order.
    pub schema: Vec<ColumnRead>,
}

impl Import {
    /// An import of `format`, with a header row, its delimiter found, read for en-US.
    #[must_use]
    pub fn new(format: Format) -> Self {
        Self {
            format,
            header: true,
            delimiter: Delimiter::Auto,
            locale: Locale::default(),
            schema: Vec::new(),
        }
    }

    /// The recipe's text, hashed into the key, with the inference rules' version.
    #[must_use]
    pub fn recipe(&self) -> String {
        let (format, delimiter) = match self.format {
            Format::Csv => (
                "csv",
                delimit::byte(self.delimiter).map_or("auto".to_owned(), |b| b.to_string()),
            ),
            Format::Tsv => ("tsv", "tab".to_owned()),
            Format::Json => ("json", "none".to_owned()),
        };
        let header = self.header && self.format != Format::Json;
        let l = &self.locale;
        let mut schema = self.schema.clone();
        schema.sort();
        let schema = serde_json::to_string(&schema).unwrap_or_default();
        format!(
            "import rules {}; format {format}; header {header}; delimiter {delimiter}; locale {:?} {:?} {:?} {}; schema {schema}",
            infer::RULES_VERSION,
            l.decimal_separator,
            l.thousands_separator,
            l.list_separator,
            l.date_order,
        )
    }

    /// How a column that reads both ways is read: the locale's way.
    fn prefer(&self) -> Reading {
        Reading {
            comma: self.locale.decimal_separator == ',',
            dmy: self.locale.date_order == "dmy",
            epoch: None,
        }
    }

    /// The byte a delimited export with no delimiter is split on: the locale's list
    /// separator, when it is one of the candidates.
    fn list_separator(&self) -> u8 {
        match self.locale.list_separator {
            ';' => b';',
            '\t' => b'\t',
            _ => b',',
        }
    }
}

/// What an import found, kept in the store, so a reuse reports it too. Nothing was cut:
/// each change to the export's records is counted here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// How the export was read: `csv`, `tsv`, `json-array` or `ndjson`.
    pub layout: String,
    /// The rows.
    pub rows: u64,
    /// The export's bytes, as decompressed.
    pub export_bytes: u64,
    /// Records with fewer fields than the header, padded with blanks.
    pub padded_rows: u64,
    /// The line of the first of them.
    pub first_padded_line: Option<u64>,
    /// Empty lines skipped.
    pub empty_lines: u64,
    /// Columns named otherwise than their header (empty, or repeated): the column (from
    /// 1), its name and the header as written.
    pub renamed: Vec<(usize, String, String)>,
    /// The tables, the root first: each one's name and rows.
    pub tables: Vec<(String, u64)>,
    /// A delimited export's columns whose cells are JSON, expanded: each one's place in the
    /// export (from 1) and name. Each is replaced by its dotted columns (`<name>.<key>`),
    /// its arrays' tables (`root.<name>`, ...) and their count columns (`<name>#items`).
    pub expanded: Vec<(usize, String)>,
    /// A delimited export's delimiter.
    pub delimiter: Option<char>,
    /// How it was chosen.
    pub delimiter_by: Option<DelimiterBy>,
    /// How each column a reading applied to was read (its decimal mark, its date order,
    /// whether its values read both ways, ...), table by table.
    pub readings: Vec<ColumnReading>,
}

impl ImportReport {
    /// The report kept in `store`.
    #[must_use]
    pub fn of(store: &Store) -> Self {
        let meta = |key: &str| store.metadata().get(key).and_then(|v| v.parse().ok());
        let renamed = store.root().schema().fields().iter().enumerate();
        let renamed =
            renamed.filter_map(|(k, f)| Some((k + 1, f.name().clone(), f.metadata().get(FIELD_HEADER)?.clone())));
        Self {
            layout: store.source().unwrap_or_default().to_owned(),
            rows: store.root().rows(),
            export_bytes: meta(META_EXPORT_BYTES).unwrap_or(0),
            padded_rows: meta(META_PADDED).unwrap_or(0),
            first_padded_line: meta(META_FIRST_PADDED),
            empty_lines: meta(META_EMPTY_LINES).unwrap_or(0),
            renamed: renamed.collect(),
            tables: store.tables().map(|t| (t.name().to_owned(), t.rows())).collect(),
            expanded: store
                .metadata()
                .get(META_EXPANDED)
                .and_then(|v| serde_json::from_str(v).ok())
                .unwrap_or_default(),
            delimiter: store.metadata().get(META_DELIMITER).and_then(|v| v.chars().next()),
            delimiter_by: store
                .metadata()
                .get(META_DELIMITER_BY)
                .and_then(|v| serde_json::from_value(serde_json::Value::String(v.clone())).ok()),
            readings: store.tables().flat_map(readings_of).collect(),
        }
    }
}

/// How each of `table`'s columns a reading applied to was read.
fn readings_of(table: &crate::Table) -> Vec<ColumnReading> {
    let fields = table.schema().fields().iter();
    fields
        .filter_map(|f| {
            let mut reading: ColumnReading = serde_json::from_str(f.metadata().get(FIELD_READING)?).ok()?;
            (reading.table, reading.column) = (table.name().to_owned(), f.name().clone());
            Some(reading)
        })
        .collect()
}

/// An imported export: its store, whether this call built it, its key (which finds it
/// again: [`CacheDir::open_import`]) and its report.
#[derive(Debug)]
pub struct Imported {
    /// The store.
    pub store: Store,
    /// Built by this call, or reused.
    pub origin: Origin,
    /// The export's key.
    pub key: ContentKey,
    /// What the import found.
    pub report: ImportReport,
}

impl CacheDir {
    /// Imports the export at `path` (plain or zstd-compressed).
    ///
    /// # Errors
    /// The export goes past a limit ([`DataError::Limit`]) or cannot be read as `import`
    /// says ([`DataError::Malformed`]), each with where; it changed while it was read; the
    /// directory cannot be written.
    pub fn import_path(&self, path: &Path, import: &Import) -> Result<Imported, DataError> {
        self.import_path_watched(path, import, &ImportWatch::default())
    }

    /// As [`CacheDir::import_path`], reporting its progress and stopping when cancelled
    /// (`watch`).
    ///
    /// # Errors
    /// As [`CacheDir::import_path`]; [`DataError::Cancelled`], leaving no temporary file or
    /// spool and no lock held.
    pub fn import_path_watched(
        &self,
        path: &Path,
        import: &Import,
        watch: &ImportWatch<'_>,
    ) -> Result<Imported, DataError> {
        self.sweep_spools()?;
        let file = File::open(path).map_err(|e| DataError::io(path, e))?;
        let size = file.metadata().map_err(|e| DataError::io(path, e))?.len();
        let (mut src, compressed) = decoded(file)?;
        if compressed {
            let mut spool = Spool::new(self.root())?;
            return self.import(import, &mut src, Some(&mut spool), None, watch, None);
        }
        self.import(import, &mut src, None, Some(path), watch, Some(size))
    }

    /// Imports the export `src` streams (plain or zstd-compressed), spooled to the cache
    /// directory as it is read.
    ///
    /// # Errors
    /// As [`CacheDir::import_path`].
    pub fn import_reader(&self, src: impl Read, import: &Import) -> Result<Imported, DataError> {
        self.import_reader_watched(src, import, &ImportWatch::default())
    }

    /// As [`CacheDir::import_reader`], reporting its progress and stopping when cancelled
    /// (`watch`).
    ///
    /// # Errors
    /// As [`CacheDir::import_path_watched`].
    pub fn import_reader_watched(
        &self,
        src: impl Read,
        import: &Import,
        watch: &ImportWatch<'_>,
    ) -> Result<Imported, DataError> {
        self.sweep_spools()?;
        let (mut src, _) = decoded(src)?;
        let mut spool = Spool::new(self.root())?;
        self.import(import, &mut src, Some(&mut spool), None, watch, None)
    }

    /// The store of an import whose key a caller kept, if it is still there, without
    /// reading the export.
    ///
    /// # Errors
    /// The store goes past one of this directory's limits (it was built under looser
    /// ones); the file cannot be read.
    pub fn open_import(&self, key: &ContentKey) -> Result<Option<Imported>, DataError> {
        let Some(store) = self.open(key)? else { return Ok(None) };
        self.reused(store, key.clone()).map(Some)
    }

    fn reused(&self, store: Store, key: ContentKey) -> Result<Imported, DataError> {
        let report = ImportReport::of(&store);
        let limits = self.limits();
        let longest = store.metadata().get(META_LONGEST).and_then(|v| v.parse().ok());
        let mut columns = 0;
        let mut depths: HashMap<&str, u64> = HashMap::new();
        for table in store.tables() {
            let depth = table.parent().and_then(|p| depths.get(p)).map_or(0, |d| d + 1);
            depths.insert(table.name(), depth);
            let at = Location {
                table: table.parent().is_some().then(|| table.name().to_owned()),
                ..Location::default()
            };
            if table.rows() > limits.max_rows {
                return Err(limit_at("max_rows", limits.max_rows, table.rows(), at));
            }
            if depth > limits.max_depth {
                return Err(limit_at("max_depth", limits.max_depth, depth, at));
            }
            columns += table
                .schema()
                .fields()
                .iter()
                .filter(|f| !crate::writer::is_key(f))
                .count() as u64;
        }
        crate::limits::check("max_tables", limits.max_tables, depths.len() as u64)?;
        crate::limits::check("max_columns", limits.max_columns, columns)?;
        crate::limits::check("max_export_bytes", limits.max_export_bytes, report.export_bytes)?;
        crate::limits::check("max_field_bytes", limits.max_field_bytes, longest.unwrap_or(0))?;
        Ok(Imported {
            store,
            origin: Origin::Reused,
            key,
            report,
        })
    }

    fn import(
        &self,
        import: &Import,
        src: &mut dyn Read,
        mut spool: Option<&mut Spool>,
        path: Option<&Path>,
        watch: &ImportWatch<'_>,
        size: Option<u64>,
    ) -> Result<Imported, DataError> {
        let limits = self.limits();
        let mut tables = Tables::default();
        let ticker = Ticker::new(watch, ImportPhase::Scan, size);
        let mut scan = Scan::new(limits, Some(&ticker), &import.schema);
        let mut guesses = cells::Guesses::new(limits, &import.schema);
        let (key, walked) = match spool.as_deref_mut() {
            Some(spool) => {
                let mut copy = BufWriter::with_capacity(1 << 20, spool.file()?);
                let mut walk = Walk::new(&mut tables, &mut scan, Some(&mut guesses));
                let done = pass(import, src, Some(&mut copy), &mut walk, &ticker, limits, None)?;
                copy.flush().map_err(|e| DataError::io(&spool.path, e))?;
                done
            }
            None => pass(
                import,
                src,
                None,
                &mut Walk::new(&mut tables, &mut scan, Some(&mut guesses)),
                &ticker,
                limits,
                None,
            )?,
        };
        if let Some(found) = self.open_import(&key)? {
            return Ok(found);
        }
        guesses.finish(&mut tables, &mut scan)?;
        let (decided, specs, metadata) = settled(import, &tables, &scan, &walked)?;
        tables.frozen = true;
        let ticker = Ticker::new(watch, ImportPhase::Build, Some(walked.export_bytes));
        let built = self.get_or_build_cancellable(&key, &walked.layout, watch.cancel.as_ref(), |writer| {
            let mut again: Box<dyn Read + '_> = match (spool, path) {
                (Some(spool), _) => Box::new(spool.reread()?),
                (None, Some(path)) => Box::new(decoded(File::open(path).map_err(|e| DataError::io(path, e))?)?.0),
                (None, None) => return Err(DataError::Invalid("an import with neither a path nor a spool".into())),
            };
            writer.begin_tables(specs)?;
            for (name, value) in metadata {
                writer.set_metadata(name, value);
            }
            let mut sink = Build {
                writer,
                ticker: &ticker,
                tables: decided
                    .iter()
                    .map(|decided| BuildTable {
                        columns: decided.iter().map(|d| Column::new(d.kind, d.reading)).collect(),
                        rows: 0,
                        bytes: 0,
                    })
                    .collect(),
                bytes: 0,
                budget: self.chunk_bytes,
            };
            let mut walk = Walk::new(&mut tables, &mut sink, None);
            let (again_key, _) = pass(import, &mut again, None, &mut walk, &ticker, limits, walked.delimiter)?;
            sink.flush_all()?;
            if again_key != key {
                return Err(DataError::Invalid(
                    "the export changed while it was imported: import it again once it is whole".into(),
                ));
            }
            Ok(())
        })?;
        match built.origin {
            Origin::Reused => self.reused(built.store, key),
            Origin::Built => Ok(Imported {
                report: ImportReport::of(&built.store),
                store: built.store,
                origin: Origin::Built,
                key,
            }),
        }
    }

    /// Deletes the spool files of imports whose process died: those whose lock it can take.
    fn sweep_spools(&self) -> Result<(), DataError> {
        let root = self.root();
        let entries = std::fs::read_dir(root).map_err(|e| DataError::io(root, e))?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !(name.starts_with("spool-") && name.ends_with(".tmp")) {
                continue;
            }
            let Ok(file) = OpenOptions::new().read(true).write(true).open(entry.path()) else {
                continue;
            };
            if file.try_lock().is_ok() {
                drop(file);
                let _ = std::fs::remove_file(entry.path());
            }
        }
        Ok(())
    }
}

/// What the first pass settled: each column's type and reading, the tables' schemas, and
/// the store's metadata.
type Settled = (Vec<Vec<Decided>>, Vec<TableSpec>, Vec<(&'static str, String)>);

/// The columns' types and readings decided (`scan`), after the schema's names are checked
/// against `tables`; their schemas, and the store's metadata of what the import found.
fn settled(import: &Import, tables: &Tables, scan: &Scan<'_>, walked: &Walked) -> Result<Settled, DataError> {
    forced::check_schema(&import.schema, tables)?;
    let decided = scan.decide(tables, import)?;
    let specs = schemas(tables, &decided)?;
    let mut metadata = walked.metadata(scan.longest);
    let expanded = tables.expanded();
    if !expanded.is_empty() {
        let text = serde_json::to_string(&expanded).map_err(|e| DataError::Invalid(e.to_string()))?;
        metadata.push((META_EXPANDED, text));
    }
    Ok((decided, specs, metadata))
}

/// The export's bytes, decompressed if they are zstd's: and whether they were.
fn decoded<'a>(mut src: impl Read + 'a) -> Result<(Box<dyn Read + 'a>, bool), DataError> {
    let mut magic = Vec::with_capacity(4);
    (&mut src).take(4).read_to_end(&mut magic).map_err(read_error)?;
    let compressed = magic == zstd::MAGIC;
    let src = std::io::Cursor::new(magic).chain(src);
    if compressed {
        return Ok((
            Box::new(zstd::Unzstd::new(BufReader::with_capacity(1 << 20, src))),
            true,
        ));
    }
    Ok((Box::new(src), false))
}

/// A read error as the import's error: the one a reader below raised, if it did.
pub(crate) fn read_error(e: std::io::Error) -> DataError {
    if e.get_ref().is_some_and(|inner| inner.is::<DataError>()) {
        if let Some(Ok(err)) = e.into_inner().map(|inner| inner.downcast::<DataError>()) {
            return *err;
        }
        return DataError::Invalid("an import error was lost".into());
    }
    DataError::io(Path::new("the export"), e)
}

/// A file in the cache directory holding a stream's or a compressed export's bytes, as
/// decoded, between the passes; locked while it lives, deleted when dropped.
struct Spool {
    file: Option<File>,
    path: PathBuf,
}

impl Spool {
    fn new(root: &Path) -> Result<Self, DataError> {
        let n = NEXT_SPOOL.fetch_add(1, Ordering::Relaxed);
        let path = root.join(format!("spool-{}-{n}.tmp", std::process::id()));
        let io = |e| DataError::io(&path, e);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(DataError::Invalid(format!("{} is locked", path.display()))),
            Err(TryLockError::Error(e)) => return Err(io(e)),
        }
        Ok(Self { file: Some(file), path })
    }

    fn file(&self) -> Result<&File, DataError> {
        self.file
            .as_ref()
            .ok_or_else(|| DataError::Invalid("the spool is closed".into()))
    }

    /// The spooled bytes from the start.
    fn reread(&self) -> Result<impl Read + '_, DataError> {
        let mut file = self.file()?;
        file.rewind().map_err(|e| DataError::io(&self.path, e))?;
        Ok(file)
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        // Closed first: Windows deletes no open file.
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Reads through to its source, hashing what it reads and copying it to a spool.
struct Tee<'c, 't, R> {
    src: R,
    hasher: ContentHasher,
    copy: Option<&'c mut dyn Write>,
    ticker: &'t Ticker<'t, 't>,
}

impl<R: Read> Read for Tee<'_, '_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.src.read(buf)?;
        let got = buf.get(..n).unwrap_or_default();
        self.hasher.update(got).map_err(std::io::Error::other)?;
        if let Some(copy) = self.copy.as_mut() {
            copy.write_all(got)?;
        }
        self.ticker.read(n).map_err(std::io::Error::other)?;
        Ok(n)
    }
}

/// What a pass found beside the records.
struct Walked {
    layout: String,
    /// A delimited export's delimiter.
    delimiter: Option<Found>,
    export_bytes: u64,
    padded_rows: u64,
    first_padded_line: Option<u64>,
    empty_lines: u64,
}

impl Walked {
    /// The store's metadata of what the import found.
    fn metadata(&self, longest: u64) -> Vec<(&'static str, String)> {
        let mut metadata = vec![
            (META_EXPORT_BYTES, self.export_bytes.to_string()),
            (META_LONGEST, longest.to_string()),
            (META_PADDED, self.padded_rows.to_string()),
            (META_EMPTY_LINES, self.empty_lines.to_string()),
        ];
        if let Some(line) = self.first_padded_line {
            metadata.push((META_FIRST_PADDED, line.to_string()));
        }
        if let Some(found) = self.delimiter {
            metadata.push((META_DELIMITER, char::from(found.byte).to_string()));
            let by = serde_json::to_value(found.by).ok();
            let by = by.as_ref().and_then(serde_json::Value::as_str).unwrap_or_default();
            metadata.push((META_DELIMITER_BY, by.to_owned()));
        }
        metadata
    }
}

/// What a pass hands each record to: the tables, the sink of their rows, and in the scan
/// the guesses of which delimited columns hold JSON.
struct Walk<'a, 'l> {
    tables: &'a mut Tables,
    sink: &'a mut dyn Sink,
    guesses: Option<&'a mut cells::Guesses<'l>>,
}

impl<'a, 'l> Walk<'a, 'l> {
    fn new(tables: &'a mut Tables, sink: &'a mut dyn Sink, guesses: Option<&'a mut cells::Guesses<'l>>) -> Self {
        Self { tables, sink, guesses }
    }
}

/// One pass over the export: hashed, parsed and each record handed to `walk`; the key. The
/// pass's last check reports its end.
fn pass<'t>(
    import: &Import,
    src: &mut dyn Read,
    copy: Option<&mut dyn Write>,
    walk: &mut Walk<'_, '_>,
    ticker: &'t Ticker<'t, 't>,
    limits: &Limits,
    delimiter: Option<Found>,
) -> Result<(ContentKey, Walked), DataError> {
    walk.tables.begin_pass();
    let mut tee = Tee {
        src,
        hasher: ContentHasher::new(&import.recipe(), limits),
        copy,
        ticker,
    };
    let mut walked = Walked {
        layout: String::new(),
        delimiter,
        export_bytes: 0,
        padded_rows: 0,
        first_padded_line: None,
        empty_lines: 0,
    };
    {
        let mut buffered = BufReader::with_capacity(1 << 20, &mut tee);
        records(import, &mut buffered, walk, limits, &mut walked)?;
        // Whatever a reader left (white space after a JSON array) is part of the key.
        std::io::copy(&mut buffered, &mut std::io::sink()).map_err(read_error)?;
    }
    walked.export_bytes = tee.hasher.bytes();
    ticker.check()?;
    Ok((tee.hasher.finish(), walked))
}

/// The records of the export, each handed to `walk`'s sink as its rows.
fn records(
    import: &Import,
    src: &mut dyn BufRead,
    walk: &mut Walk<'_, '_>,
    limits: &Limits,
    walked: &mut Walked,
) -> Result<(), DataError> {
    let given = match import.format {
        Format::Csv => delimit::byte(import.delimiter),
        Format::Tsv => Some(b'\t'),
        Format::Json => return walk_json(src, walk.tables, walk.sink, limits, walked),
    };
    walked.layout = if import.format == Format::Csv { "csv" } else { "tsv" }.to_owned();
    // The first bytes, read once: the delimiter is found in them (the first pass), and a
    // `sep=` line skipped; they are then read again in front of the rest.
    let mut sample = Vec::with_capacity(delimit::SAMPLE);
    (&mut *src)
        .take(delimit::SAMPLE as u64)
        .read_to_end(&mut sample)
        .map_err(read_error)?;
    let found = match (walked.delimiter, given) {
        (Some(found), _) => found,
        (None, Some(byte)) => Found::given(byte),
        (None, None) => delimit::detect(&sample, sample.len() < delimit::SAMPLE, import.list_separator()),
    };
    walked.delimiter = Some(found);
    let mut sample = std::io::Cursor::new(sample);
    sample.set_position(found.skip as u64);
    let src = sample.chain(src);
    let Walk { tables, sink, guesses } = walk;
    let mut reader = csv::CsvReader::new(src, found.byte, import.header, limits)?.after(found.skip, found.lines);
    let mut record = 0;
    while let Some((line, fields)) = reader.next_record()? {
        if record == 0 && tables.root_names().is_empty() && !tables.frozen {
            let header = if import.header {
                fields.clone()
            } else {
                vec![""; fields.len()]
            };
            for name in &header {
                tables.add_root_column(name);
            }
        }
        if record == 0 && import.header {
            record = 1;
            continue;
        }
        let n = record + u64::from(!import.header);
        let at = Location {
            line: Some(line),
            record: Some(n),
            ..Location::default()
        };
        let width = tables.csv_width();
        if fields.len() > width {
            let why = format!(
                "this record has {} fields and the header {width}: quote a field that holds the delimiter",
                fields.len(),
            );
            return Err(DataError::malformed(at, why));
        }
        if fields.len() < width {
            walked.padded_rows += 1;
            walked.first_padded_line.get_or_insert(line);
        }
        let mut cells: Vec<Cell<'_>> = fields.iter().map(|f| Cell::Raw(f)).collect();
        cells.resize(width, Cell::Blank);
        tables.root_row(&at, &cells, limits, &mut **sink)?;
        if let Some(guesses) = guesses.as_deref_mut() {
            guesses.see(tables.root_names(), &at, &fields);
        }
        record += 1;
    }
    walked.empty_lines = reader.empty_lines();
    Ok(())
}

fn walk_json(
    src: &mut dyn BufRead,
    tables: &mut Tables,
    sink: &mut dyn Sink,
    limits: &Limits,
    walked: &mut Walked,
) -> Result<(), DataError> {
    let mut on = |record: u64, line: u64, value: serde_json::Value| -> Result<(), DataError> {
        let at = Location {
            line: (line > 0).then_some(line),
            record: Some(record),
            ..Location::default()
        };
        tables.json_record(&value, &at, limits, sink)
    };
    if json::is_array(src)? {
        walked.layout = "json-array".to_owned();
        json::array(src, limits, &mut on)
    } else {
        walked.layout = "ndjson".to_owned();
        json::lines(src, limits, &mut on)
    }
}

/// `max` of `limit` refused at `at`.
pub(crate) fn limit_at(limit: &'static str, max: u64, found: u64, at: Location) -> DataError {
    DataError::Limit {
        limit,
        max,
        found,
        at: Some(Box::new(at)),
    }
}

/// Each table's schema: its columns typed (`kinds`), the importer's columns marked with
/// their role.
fn schemas(tables: &Tables, decided: &[Vec<Decided>]) -> Result<Vec<TableSpec>, DataError> {
    tables
        .list
        .iter()
        .zip(decided)
        .map(|(table, decided)| {
            let columns = &table.columns;
            let fields: Vec<Field> = columns
                .names
                .iter()
                .zip(decided)
                .zip(columns.headers.iter().zip(&columns.roles))
                .map(|((name, decided), (header, role))| {
                    let mut metadata = HashMap::new();
                    if let Some(note) = &decided.note {
                        let note = serde_json::to_string(note).map_err(|e| DataError::Invalid(e.to_string()))?;
                        metadata.insert(FIELD_READING.to_owned(), note);
                    }
                    if let Some(header) = header {
                        metadata.insert(FIELD_HEADER.to_owned(), header.clone());
                    }
                    if let Some(role) = role {
                        metadata.insert(FIELD_ROLE.to_owned(), role.name().to_owned());
                    }
                    let key = matches!(role, Some(Role::Parent | Role::Item));
                    Ok(Field::new(name, decided.kind.data_type(), !key).with_metadata(metadata))
                })
                .collect::<Result<_, DataError>>()?;
            Ok(TableSpec {
                name: table.name.clone(),
                parent: table.parent.and_then(|p| tables.list.get(p)).map(|p| p.name.clone()),
                schema: Schema::new(fields),
            })
        })
        .collect()
}

/// What a pass does with each row: the table's index, the tables, where its record is,
/// one field per column of the table.
trait Sink {
    fn row(&mut self, t: usize, tables: &Tables, at: &Location, cells: &[Cell<'_>]) -> Result<(), DataError>;
}

/// The first pass: the columns' types, each table's rows and the longest field, against
/// the limits.
pub(crate) struct Scan<'a> {
    limits: &'a Limits,
    /// None for a guess of a column's JSON ([`cells`]): its rows are the root's.
    ticker: Option<&'a Ticker<'a, 'a>>,
    /// Per table, per column.
    seen: Vec<Vec<Seen>>,
    /// Per table.
    rows: Vec<u64>,
    longest: u64,
    /// The columns a schema gives a type, checked.
    checks: forced::Checks<'a>,
}

impl<'a> Scan<'a> {
    fn new(limits: &'a Limits, ticker: Option<&'a Ticker<'a, 'a>>, schema: &'a [ColumnRead]) -> Self {
        Self {
            limits,
            ticker,
            seen: Vec::new(),
            rows: Vec::new(),
            longest: 0,
            checks: forced::Checks::new(schema),
        }
    }

    /// The types and rows the guesses `subs` scanned, as [`Tables::expand`] placed their
    /// tables (`sources`: where each root column comes from).
    fn absorb(&mut self, sources: &[Source], subs: Vec<Scan<'a>>) {
        let root = self.seen.first().map_or(&[][..], Vec::as_slice);
        let seen = |k: Option<&Vec<Seen>>, j: usize| k.and_then(|s| s.get(j)).copied().unwrap_or_default();
        let columns = sources
            .iter()
            .map(|source| match *source {
                Source::Plain(k) => root.get(k).copied().unwrap_or_default(),
                Source::Json(n, j) => seen(subs.get(n).and_then(|s| s.seen.first()), j),
            })
            .collect();
        if self.seen.is_empty() {
            self.seen.push(Vec::new());
        }
        if let Some(root) = self.seen.first_mut() {
            *root = columns;
        }
        self.rows.resize(1, 0);
        let mut checks = Vec::new();
        for sub in subs {
            self.seen.extend(sub.seen.into_iter().skip(1));
            self.rows.extend(sub.rows.into_iter().skip(1));
            checks.push(sub.checks);
        }
        self.checks.absorb(checks);
    }

    /// Each table's columns' types and readings, each decided on all its values
    /// ([`Seen::decide`]) under `import`'s locale and schema; the importer's columns are
    /// integers. A column whose values do not fit its schema type is refused, at the first
    /// that does not.
    fn decide(&self, tables: &Tables, import: &Import) -> Result<Vec<Vec<Decided>>, DataError> {
        let prefer = import.prefer();
        let decide_one = |t: usize, table: &tables::Table, k: usize| -> Result<Decided, DataError> {
            if table.columns.roles.get(k).copied().flatten().is_some() {
                return Ok(Decided {
                    kind: Kind::Int,
                    reading: Reading::default(),
                    note: None,
                });
            }
            let name = table.columns.names.get(k).map_or("", String::as_str);
            let rule = import
                .schema
                .iter()
                .find(|r| r.table_name() == table.name && r.column == name);
            let fits = self.checks.fits(&table.name, name);
            let seen = self.seen.get(t).and_then(|s| s.get(k)).copied().unwrap_or_default();
            let decided = seen.decide(prefer, rule, fits);
            if rule.is_some_and(|r| r.as_type.is_some()) && !fits.get(decided.reading.index()).copied().unwrap_or(false)
            {
                return Err(self.checks.refusal(&table.name, name, decided.reading));
            }
            Ok(decided)
        };
        tables
            .list
            .iter()
            .enumerate()
            .map(|(t, table)| {
                (0..table.columns.names.len())
                    .map(|k| decide_one(t, table, k))
                    .collect()
            })
            .collect()
    }
}

impl Sink for Scan<'_> {
    fn row(&mut self, t: usize, tables: &Tables, at: &Location, cells: &[Cell<'_>]) -> Result<(), DataError> {
        if self.rows.len() <= t {
            self.rows.resize(t + 1, 0);
            self.seen.resize(t + 1, Vec::new());
        }
        let table = tables.list.get(t);
        let here = || {
            let mut at = at.clone();
            at.table = table.filter(|_| t > 0).map(|table| table.name.clone());
            at
        };
        let rows = self.rows.get_mut(t).map_or(0, |n| {
            *n += 1;
            *n
        });
        if rows > self.limits.max_rows {
            return Err(limit_at("max_rows", self.limits.max_rows, rows, here()));
        }
        let Some(seen) = self.seen.get_mut(t) else {
            return Ok(());
        };
        if seen.len() < cells.len() {
            seen.resize(cells.len(), Seen::default());
        }
        for (k, (cell, seen)) in cells.iter().zip(seen.iter_mut()).enumerate() {
            let bytes = match cell {
                Cell::Raw(text) | Cell::Str(text) => text.len(),
                Cell::Blank | Cell::Bool(_) | Cell::Num(_) | Cell::Int(_) => 0,
            } as u64;
            if bytes > self.limits.max_field_bytes {
                let mut at = here();
                (at.column, at.name) = (Some(k + 1), table.and_then(|t| t.columns.names.get(k)).cloned());
                return Err(limit_at("max_field_bytes", self.limits.max_field_bytes, bytes, at));
            }
            self.longest = self.longest.max(bytes);
            seen.see(cell, at.record.unwrap_or(0));
        }
        let place = |k: usize| {
            let mut at = here();
            (at.column, at.name) = (Some(k + 1), table.and_then(|t| t.columns.names.get(k)).cloned());
            at
        };
        self.checks.row(t, tables, cells, &place);
        if let (0, Some(ticker)) = (t, self.ticker) {
            ticker.row();
            if ticker.rows().is_multiple_of(CHUNK_ROWS as u64) {
                ticker.check()?;
            }
        }
        Ok(())
    }
}

/// One table's chunk being built.
struct BuildTable {
    columns: Vec<Column>,
    rows: usize,
    /// Its columns' bytes.
    bytes: usize,
}

/// The second pass: the rows converted into chunks, each table's written when it has
/// [`CHUNK_ROWS`] rows, or, when all tables' chunks together hold `budget` bytes, the
/// largest table's first: memory is bounded by one budget however many tables there are.
/// A table's columns are always written together, so its chunks keep one row boundary.
struct Build<'w> {
    writer: &'w mut StoreWriter,
    ticker: &'w Ticker<'w, 'w>,
    tables: Vec<BuildTable>,
    bytes: usize,
    budget: usize,
}

impl Build<'_> {
    fn flush(&mut self, t: usize) -> Result<(), DataError> {
        let Some(table) = self.tables.get_mut(t) else {
            return Ok(());
        };
        if table.rows == 0 {
            return Ok(());
        }
        let (arrays, stats) = table.columns.iter_mut().map(Column::finish).unzip();
        self.bytes -= table.bytes;
        (table.rows, table.bytes) = (0, 0);
        self.writer.push_table_chunk(t, arrays, stats)?;
        self.ticker.check()
    }

    fn flush_all(&mut self) -> Result<(), DataError> {
        (0..self.tables.len()).try_for_each(|t| self.flush(t))
    }
}

impl Sink for Build<'_> {
    fn row(&mut self, t: usize, _: &Tables, _: &Location, cells: &[Cell<'_>]) -> Result<(), DataError> {
        let table = self
            .tables
            .get_mut(t)
            .ok_or_else(|| DataError::Invalid("the export changed while it was imported".into()))?;
        for (column, cell) in table.columns.iter_mut().zip(cells) {
            column.push(cell)?;
        }
        table.rows += 1;
        let bytes: usize = table.columns.iter().map(|c| c.bytes).sum();
        self.bytes = self.bytes - table.bytes + bytes;
        table.bytes = bytes;
        if t == 0 {
            self.ticker.row();
        }
        if table.rows == CHUNK_ROWS {
            return self.flush(t);
        }
        if self.bytes >= self.budget {
            let largest = self.tables.iter().enumerate().max_by_key(|(_, table)| table.bytes);
            if let Some((largest, _)) = largest {
                return self.flush(largest);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
