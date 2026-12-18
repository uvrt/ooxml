//! Imports: an export (CSV, TSV, a JSON array, object or NDJSON; from a path or a stream;
//! plain or zstd-compressed) read into a store of the cache directory.
//!
//! An import reads the export up to three times, with memory bounded by one chunk however
//! long the export is:
//!
//! 0. **Key**, outside any lock: the bytes are hashed into the export's key (the recipe,
//!    [`Import::recipe`], and the bytes as decompressed). If the key's store is there, it
//!    is reused (after its own limits are checked against the directory's), and nothing of
//!    the export is parsed. A stream, or a compressed export, is copied as decoded into a
//!    spool file in the cache directory, so the later passes read it again without
//!    decoding.
//! 1. **Scan**, outside any lock: every field is parsed, each column's type is chosen from
//!    all of its values ([`infer`]'s rules), and every limit is checked. Everything an
//!    export can be refused for is found here, before anything is written.
//! 2. **Build**: [`CacheDir::get_or_build`] builds the store under the key's lock: the
//!    export is read again, its records converted chunk by chunk, with each chunk's
//!    statistics. Another process importing the same export waits for the lock and reuses
//!    the store.
//!
//! The scan and the build hash the bytes again: an export that changed between the reads is
//! refused.
//!
//! A JSON export's arrays are child tables ([`tables`]), written beside the root in the
//! one store file. Each table's chunk is written when it has 65,536 rows; when the open
//! chunks of all tables together hold 16 MiB of fields, the largest is written early. So
//! an import holds one 16 MiB budget of fields (plus 8 bytes per pending value and the
//! dictionaries), and one record, however many tables it has. A chunk is written to the
//! store as it is encoded, with no copy of its stream held, so its peak memory is the same
//! for any number of rows once they fill a chunk.
//!
//! A delimited export's column whose cells are all JSON objects or arrays is expanded as a
//! JSON export's would be ([`cells`]): its objects as dotted columns, its arrays as child
//! tables. The scan finds those columns without holding them.
//!
//! An export written for a locale is read as it is written ([`readings`]): its delimiter is
//! found in its first bytes ([`delimit`]), numbers with a decimal comma or point and with
//! groups, and dates day or month first. Each column is read one way, decided on all its
//! values ([`infer::Seen::decide`]); how is kept in the column's metadata
//! (`ooxml-data.reading`, [`ColumnReading`]) and reported ([`ImportReport::readings`]).
//!
//! ## Import rules
//! They follow current standards and practice, not one application's defaults. Where values
//! leave a choice, the tie-breakers are, in order: never lose data; never guess silently;
//! standards and current practice; convenience.
//! - **Each column one type, decided on all its values**, so a value never reads otherwise
//!   than its neighbours. Type-consistency scoring, as dialect and type detection does it
//!   ([van den Burg et al. 2019](https://arxiv.org/abs/1811.11242)).
//! - **The delimiter from the data**, not the host: one host receives exports from several
//!   locales ([CleverCSV](https://github.com/alan-turing-institute/CleverCSV)).
//! - **White space around a value that is not text is no part of it**; text keeps it
//!   ([CSVW, parsing cells](https://www.w3.org/TR/tabular-data-model/#parsing-cells)).
//! - **Numbers:** a decimal mark and groups per column, an optional sign or accounting
//!   parentheses, `%` a hundredth; `007` stays text and integers stay exact (|n| <= 2^53 for
//!   a float column), so no code or id is changed
//!   ([Table Schema, number](https://datapackage.org/standard/table-schema/#number)).
//! - **Amounts:** one currency symbol (Unicode `Sc`) before or after every amount of a
//!   column: numbers, the symbol kept in the metadata; otherwise text, as stripping it would
//!   lose which currency ([Table Schema, bareNumber](https://datapackage.org/standard/table-schema/#number)).
//! - **Dates and times:** ISO 8601 / RFC 3339 (`T` or a space, `Z` or an offset, either
//!   case), stored as UTC with the offsets listed
//!   ([RFC 3339 5.6](https://www.rfc-editor.org/rfc/rfc3339#section-5.6)); dates day or
//!   month first; a time alone is a time of day (Arrow `Time64`)
//!   ([Table Schema, time](https://datapackage.org/standard/table-schema/#time)).
//! - **Month names**, in English and in each language ooxml-numfmt has measured names for
//!   (Dutch, German, French, Spanish, Italian), in any case, as `strptime`'s `%b` matches
//!   them ([POSIX strptime](https://pubs.opengroup.org/onlinepubs/9799919799/functions/strptime.html)).
//! - **Two-digit years:** POSIX's window, `69`-`99` 1969-1999 and `00`-`68` 2000-2068, fixed
//!   so a key never depends on the date of the import; reported; a schema moves it
//!   ([POSIX strptime `%y`](https://pubs.opengroup.org/onlinepubs/9799919799/functions/strptime.html)).
//! - **`YYYYMMDD` integers stay integers** with a `date_hint`; a schema's `as_type: date`
//!   reads them. ISO 8601's basic format and an integer id cannot be told apart by value.
//! - **A schema always wins**, then the caller's own ways ([`Import::decimal`],
//!   [`Import::date_order`]) ([Table Schema](https://datapackage.org/standard/table-schema/)).
//! - **The encoding from the bytes:** a byte-order mark, else the caller's, else UTF-16 by its
//!   NUL bytes, UTF-8, then Windows-1252 ([`decode`]; the
//!   [WHATWG Encoding Standard](https://encoding.spec.whatwg.org/)'s BOM sniffing and labels).
//! - **The table where it starts:** lines above the header that are not the table's (a title,
//!   a date line) are passed over and reported ([`delimit::preamble`]), as dialect sniffers
//!   find a table's start; never a line that could be the header.
//! - **No field dropped:** a record longer than the header keeps its extra fields as columns
//!   (`_extra1`, ...), reported; a shorter one is padded with blanks, reported.
//! - **Blanks only as named:** `N/A`, `-` or `Never` are data unless the caller names them
//!   ([`blanks`]; CSVW's `null`, Table Schema's `missingValues`), counted per column; a
//!   text column whose values mostly read as one type says which did not.
//! - **Not read yet:** ISO week dates (`2026-W14-5`), ordinal dates (`2026-093`), RFC 9557
//!   zone suffixes (`...+02:00[Europe/Amsterdam]`), currency codes (`EUR 12`) and leap
//!   seconds (`:60`) stay text: nothing is lost.
//!
//! ## Grey areas
//! Where reasonable methods disagree, or the values cannot settle it. Each has a default read
//! only on evidence, what `ooxml-data.reading` reports, how a [`ColumnRead`] overrides it,
//! and when the column stays text.
//! - **Day or month first, decimal point or comma** (`03/04/2026`, `1,234`): settled, in
//!   order, by the schema (`by: schema`), the import's ways (`import`), the column's own
//!   values (`data`: `13/04`, `1.234,5`, `12,345,678`), the export's other columns (`file`,
//!   with `*_from` naming the column; one export is written in one locale; columns that
//!   disagree settle nothing, `file_conflict`), then the user's locale when the caller gives
//!   one ([`Import::user_locale`], `locale`, its tag in `*_from`). Otherwise the column is
//!   text, reported as `ambiguous` (axis, record, value, the readings it `allows`); the
//!   host's default locale never decides. A schema type on such a column is refused, with
//!   the way out.
//! - **Two-digit years:** POSIX's window, `two_digit_years_from: 1969`; a schema's
//!   `two_digit_years_from` moves it. POSIX expects to change its default one day, so the
//!   window is reported with every column that used it.
//! - **Currency symbols:** a symbol names no currency (`$`, `¥`): the symbol is kept as
//!   written in `currency`. Several symbols, or amounts with and without one: text, with
//!   `mixed_currency`; a schema's `as_type: float` reads them, still reported.
//! - **A time alone or a duration** (`10:30`): a time of day when every value is one (hours
//!   0-23); `25:30` makes the column text. A schema's `as_type: text` keeps it as written.
//! - **`YYYYMMDD`:** integers, `date_hint: date`; a schema's `as_type: date` reads them.
//!   A column's name does not decide: names are missing, generic or in another language.
//! - **Epoch seconds or milliseconds:** integers, `epoch_hint`; a schema reads them.
//! - **Month names that two languages give different months:** none; the value is text.
//!
//! Excel (for Mac, under six locales: the oracle's `excel/observations/csv-open-excel.json`,
//! tested in `tests/integration/locale.rs`) is a compatibility reference only. A column read with a point
//! and month first reads each value as Excel reads its cell, except (each in the oracle's
//! `decisions.toml`):
//! - **the delimiter** (`csv-delimiter-from-data-2026-12-11`): Excel splits on the system's
//!   list separator; a `sep=` line splits the same in both;
//! - **one reading per column** (`csv-one-reading-per-column-2026-12-11`): Excel reads each
//!   cell alone, so `03/04/2026` and `13/04/2026` are 4 March and a text there;
//! - **no data conversion** (`csv-no-data-conversion-2026-12-11`): Excel asks whether to
//!   convert `007`, long integers and `1e3`;
//! - **ISO with a `T`** (`csv-iso-t-timestamp-2026-12-11`): text in Excel;
//! - **dates with points** (`csv-dotted-dates-2026-12-11`): text in Excel for en-US;
//! - **two-digit years** (`csv-two-digit-year-windows-2026-12-11`): Excel for Mac reads
//!   `50`-`99` as 1900s; Windows' documented window differs again;
//! - **white space around a date**: Excel keeps ` 03/04/2026 ` as text.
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

mod blanks;
mod cells;
mod columns;
mod csv;
mod decode;
mod delimit;
mod forced;
mod infer;
mod json;
mod readings;
mod schema;
mod tables;
mod zstd;

pub use decode::{EncodingBy, TextEncoding};
pub use schema::{
    Ambiguity, ColumnRead, ColumnReading, DateOrder, Delimiter, DelimiterBy, ReadAs, ReadBy, TextBecause, Unread,
};

use crate::format::{CHUNK_ROWS, FIELD_ROLE};
use crate::watch::Ticker;
use crate::{CacheDir, ContentHasher, ContentKey, DataError, Limits, Location, Origin, Store, StoreWriter};
use crate::{ImportPhase, ImportWatch, TableSpec};
use arrow_schema::{Field, Schema};
use blanks::Blanks;
use columns::Column;
use delimit::Found;
use infer::{Cell, Decided, FileSays, Kind, Seen, UserWays};
use json::Members as _;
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
/// Metadata key: the records with more fields than the header, given extra columns.
const META_EXTRA: &str = "ooxml-data.extra_rows";
/// Metadata key: the first of them, as JSON (`[record, ...]`).
const META_EXTRA_RECORDS: &str = "ooxml-data.extra_records";
/// Metadata key: the lines before the header passed over, as JSON (`[count, [text, ...]]`).
const META_SKIPPED: &str = "ooxml-data.skipped_lines";
/// Metadata key: the export's encoding, where it is not UTF-8, and how it was found, as
/// JSON (`[name, by]`).
const META_ENCODING: &str = "ooxml-data.encoding";
/// The extra records, and the skipped lines, listed at most.
const LISTED: usize = 5;
/// The characters of a skipped line kept: a longer one is cut there and ends in `…`.
const SKIPPED_CHARS: usize = 200;
/// Metadata key: the empty lines skipped.
const META_EMPTY_LINES: &str = "ooxml-data.empty_lines";
/// Metadata key: a delimited export's delimiter.
const META_DELIMITER: &str = "ooxml-data.delimiter";
/// Metadata key: how it was chosen ([`DelimiterBy`]).
const META_DELIMITER_BY: &str = "ooxml-data.delimiter_by";
/// Metadata key: another delimiter that split the records nearly as well (a close call).
const META_DELIMITER_ALSO: &str = "ooxml-data.delimiter_also";
/// A column's metadata key: how it was read ([`ColumnReading`], as JSON).
const FIELD_READING: &str = "ooxml-data.reading";
/// Metadata key: a delimited export's expanded columns, as JSON (`[[place, name], ...]`).
const META_EXPANDED: &str = "ooxml-data.expanded";
/// A column's metadata key: its header as the export wrote it, where the column's name
/// differs (an empty or repeated header).
const FIELD_HEADER: &str = "ooxml-data.header";
/// The bytes of fields the chunks of all tables hold before the largest is written,
/// whatever its rows. A chunk's text takes about three times its bytes while it is built
/// and written (its arrays' growth, Arrow IPC's encoded body): 16 MiB keeps an import's
/// peak under the team's 64 MB build budget with a long text column, such as a CSV column of
/// JSON kept as text (round 62; 64 MiB let a 65,536-row chunk of it reach 59 MB in CI).
pub(crate) const CHUNK_BYTES: usize = 16 << 20;

/// The next spool file's number in this process.
static NEXT_SPOOL: AtomicU64 = AtomicU64::new(0);

/// An export's format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Comma-separated.
    Csv,
    /// Tab-separated (quoted as CSV is).
    Tsv,
    /// A JSON array of objects, one JSON object (its arrays' items are the records, as in
    /// `{"value": [...]}`), or one JSON object per line (NDJSON): told apart by the first
    /// byte, and for an object by what follows it.
    Json,
}

/// The bytes of an export's start [`Format::sniffed`] reads.
const SNIFF_BYTES: u64 = 256;

impl Format {
    /// The format an export's first bytes say, decompressed when they are zstd's (as the
    /// import reads them): JSON when the first byte that is not white space, after a UTF-8
    /// byte-order mark, is `[` or `{`; else CSV.
    ///
    /// # Errors
    /// The bytes cannot be read, or their zstd compression is damaged.
    pub fn sniffed(src: impl Read) -> Result<Self, DataError> {
        let (src, _) = decoded(src)?;
        let mut head = Vec::with_capacity(SNIFF_BYTES as usize);
        src.take(SNIFF_BYTES).read_to_end(&mut head).map_err(read_error)?;
        let head = head.strip_prefix(b"\xEF\xBB\xBF".as_slice()).unwrap_or(&head);
        Ok(match head.iter().find(|b| !b.is_ascii_whitespace()) {
            Some(b'[' | b'{') => Self::Json,
            _ => Self::Csv,
        })
    }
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
    /// The host's locale (en-US unless set): only its list separator is used, to split the
    /// one column of an export with no delimiter. It never decides a value: a default says
    /// nothing of an export (see [`Import::user_locale`]).
    pub locale: Locale,
    /// The user's locale, when the caller gives it: it decides a column whose values read
    /// both ways and that nothing in the export settles (after the schema, the import's
    /// ways, the column's values and the export's other columns), reported as `locale`
    /// with its tag. A year-first date order reads month first.
    pub user_locale: Option<Locale>,
    /// The caller's decimal mark (`.` or `,`) for every column a schema does not give one:
    /// what the caller knows of the export, over what its values say.
    pub decimal: Option<char>,
    /// The caller's date order for every column a schema does not give one.
    pub date_order: Option<DateOrder>,
    /// Columns read otherwise than detected: a type, a decimal mark, a date order, a
    /// window for two-digit years, values that are blanks.
    pub schema: Vec<ColumnRead>,
    /// The export's encoding, when the caller knows it ([`decode`]): a byte-order mark
    /// still wins; otherwise UTF-8, UTF-16 found by its bytes, or Windows-1252.
    pub encoding: Option<TextEncoding>,
    /// CSV and TSV: the lines at the top passed over before the header (or the first
    /// record), quotes or not. `None`: lines that are not the table's are found
    /// ([`delimit::preamble`]); `Some(0)`: the first line is the header.
    pub skip_lines: Option<u64>,
    /// Values of every column that are blanks (`N/A`, `-`), as written (white space around
    /// them ignored). None by default: a value is data until the caller says it is not.
    pub blank_values: Vec<String>,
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
            user_locale: None,
            decimal: None,
            date_order: None,
            schema: Vec::new(),
            encoding: None,
            skip_lines: None,
            blank_values: Vec::new(),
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
            Format::Json => ("json", format!("none; json reader {}", json::READER_VERSION)),
        };
        let header = self.header && self.format != Format::Json;
        let mut schema = self.schema.clone();
        schema.sort();
        let schema = serde_json::to_string(&schema).unwrap_or_default();
        let mut blank_values = self.blank_values.clone();
        blank_values.sort();
        format!(
            "import rules {}; format {format}; header {header}; delimiter {delimiter}; list separator {:?}; \
             decimal {:?}; date order {:?}; user locale {}; schema {schema}; encoding {}; skip lines {:?}; \
             blank values {blank_values:?}",
            infer::RULES_VERSION,
            self.locale.list_separator,
            self.decimal,
            self.date_order,
            self.user_ways()
                .map_or("none".to_owned(), |u| format!("{} {:?}", u.tag, u.ways)),
            self.encoding.map_or("auto", TextEncoding::name),
            self.skip_lines,
        )
    }

    /// The ways of the user's locale, when given.
    fn user_ways(&self) -> Option<UserWays> {
        let l = self.user_locale.as_ref()?;
        Some(UserWays {
            ways: [l.decimal_separator == ',', l.date_order == "dmy"],
            tag: l.language.to_string(),
        })
    }

    /// The import's own ways: a decimal comma, day first (`None`: the data says).
    fn fixed(&self) -> [Option<bool>; 2] {
        [
            self.decimal.map(|d| d == ','),
            self.date_order.map(|o| o == DateOrder::Dmy),
        ]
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
    /// How the export was read: `csv`, `tsv`, `json-array`, `json-object` or `ndjson`.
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
    /// Records with more fields than the header: their extra fields are the columns
    /// `_extra1`, `_extra2`, ... (blank in the other rows).
    pub extra_rows: u64,
    /// The first of them (records, from 1), at most 5.
    pub extra_records: Vec<u64>,
    /// Lines before the header passed over: found ([`delimit::preamble`]) or as
    /// [`Import::skip_lines`] said.
    pub skipped_lines: u64,
    /// The first of them that are not blank, at most 5, each whole up to 200 characters (a
    /// longer one cut there, ending in `…`).
    pub skipped: Vec<String>,
    /// The export's encoding where it is not UTF-8 (its WHATWG name), and how it was found.
    pub encoding: Option<(String, EncodingBy)>,
    /// Columns named otherwise than their header (empty, or repeated): the column (from
    /// 1), its name and the header as written.
    pub renamed: Vec<(usize, String, String)>,
    /// The tables, the root first: each one's name and rows.
    pub tables: Vec<(String, u64)>,
    /// A delimited export's columns whose cells are JSON, expanded: each one's place in the
    /// export (from 1) and name. Each is kept as text, followed by its dotted columns
    /// (`<name>.<key>`) and its arrays' count columns (`<name>#items`); its arrays' tables
    /// are `root.<name>`, ....
    pub expanded: Vec<(usize, String)>,
    /// A delimited export's delimiter.
    pub delimiter: Option<char>,
    /// How it was chosen.
    pub delimiter_by: Option<DelimiterBy>,
    /// Another delimiter that split the header and records nearly as well, when it was
    /// detected on a close call: the import's `delimiter` reads it that way instead.
    pub delimiter_also: Option<char>,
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
            extra_rows: meta(META_EXTRA).unwrap_or(0),
            extra_records: json_meta(store, META_EXTRA_RECORDS).unwrap_or_default(),
            skipped_lines: json_meta::<(u64, Vec<String>)>(store, META_SKIPPED).map_or(0, |s| s.0),
            skipped: json_meta::<(u64, Vec<String>)>(store, META_SKIPPED)
                .map(|s| s.1)
                .unwrap_or_default(),
            encoding: json_meta(store, META_ENCODING),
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
            delimiter_also: store.metadata().get(META_DELIMITER_ALSO).and_then(|v| v.chars().next()),
            readings: store.tables().flat_map(readings_of).collect(),
        }
    }
}

/// The store's metadata `key`, read as JSON.
fn json_meta<T: serde::de::DeserializeOwned>(store: &Store, key: &str) -> Option<T> {
    serde_json::from_str(store.metadata().get(key)?).ok()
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
        // The key first, from the bytes alone (a stream spooled as it is read): a store already
        // there is the import, and nothing of the export is parsed.
        let ticker = Ticker::new(watch, ImportPhase::Key, size);
        let key = match spool.as_deref_mut() {
            Some(spool) => {
                let mut copy = BufWriter::with_capacity(1 << 20, spool.file()?);
                let key = hashed(import, src, Some(&mut copy), &ticker, limits)?;
                copy.flush().map_err(|e| DataError::io(&spool.path, e))?;
                key
            }
            None => hashed(import, src, None, &ticker, limits)?,
        };
        if let Some(found) = self.open_import(&key)? {
            return Ok(found);
        }
        let spool = spool.as_deref();
        let mut tables = Tables::default();
        let ticker = Ticker::new(watch, ImportPhase::Scan, size);
        let mut scan = Scan::new(limits, Some(&ticker), &import.schema);
        let mut guesses = cells::Guesses::new(limits, &import.schema);
        let mut blanking = Blanks::new(&import.blank_values, &import.schema).sink(&mut scan);
        let mut walk = Walk::new(&mut tables, &mut blanking, Some(&mut guesses));
        let (scanned, walked) = pass(import, &mut reread(spool, path)?, &mut walk, &ticker, limits, FIRST)?;
        if scanned != key {
            return Err(changed());
        }
        scan.blanked = blanking.counts();
        guesses.finish(&mut tables, &mut scan)?;
        let (decided, specs, metadata) = settled(import, &tables, &scan, &walked)?;
        tables.frozen = true;
        let ticker = Ticker::new(watch, ImportPhase::Build, Some(walked.export_bytes));
        let built = self.get_or_build_cancellable(&key, &walked.layout, watch.cancel.as_ref(), |writer| {
            let mut again = reread(spool, path)?;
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
            let mut blanking = Blanks::new(&import.blank_values, &import.schema).sink(&mut sink);
            let mut walk = Walk::new(&mut tables, &mut blanking, None);
            let (again_key, _) = pass(import, &mut again, &mut walk, &ticker, limits, walked.fixed())?;
            sink.flush_all()?;
            if again_key != key {
                return Err(changed());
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
    let mut decided = scan.decide(tables, import)?;
    for k in tables.json_text_columns() {
        if let Some(d) = decided.first_mut().and_then(|root| root.get_mut(k)) {
            d.note.get_or_insert_with(ColumnReading::default).json_parsed = true;
        }
    }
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
    /// The encoding read.
    encoding: Option<decode::Sniffed>,
    extra_rows: u64,
    extra_records: Vec<u64>,
    /// The lines before the header passed over, and the first of them that are not blank.
    skipped_lines: u64,
    skipped: Vec<String>,
}

/// What the first pass found that the second reads by: the delimiter and the encoding.
type Fixed = (Option<Found>, Option<decode::Sniffed>);

/// The first pass's: nothing fixed yet.
const FIRST: Fixed = (None, None);

impl Walked {
    fn fixed(&self) -> Fixed {
        (self.delimiter, self.encoding)
    }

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
        let json = |value: serde_json::Value| value.to_string();
        if self.extra_rows > 0 {
            metadata.push((META_EXTRA, self.extra_rows.to_string()));
            metadata.push((META_EXTRA_RECORDS, json(serde_json::json!(self.extra_records))));
        }
        if self.skipped_lines > 0 {
            metadata.push((
                META_SKIPPED,
                json(serde_json::json!([self.skipped_lines, self.skipped])),
            ));
        }
        if let Some((name, by)) = self.encoding.and_then(decode::Sniffed::reported) {
            metadata.push((META_ENCODING, json(serde_json::json!([name, by]))));
        }
        if let Some(found) = self.delimiter {
            metadata.push((META_DELIMITER, char::from(found.byte).to_string()));
            let by = serde_json::to_value(found.by).ok();
            let by = by.as_ref().and_then(serde_json::Value::as_str).unwrap_or_default();
            metadata.push((META_DELIMITER_BY, by.to_owned()));
            if let Some(also) = found.also {
                metadata.push((META_DELIMITER_ALSO, char::from(also).to_string()));
            }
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

/// The export's key, from its bytes alone (copied to `copy` as they are read). The read's
/// last check reports its end.
fn hashed<'t>(
    import: &Import,
    src: &mut dyn Read,
    copy: Option<&mut dyn Write>,
    ticker: &'t Ticker<'t, 't>,
    limits: &Limits,
) -> Result<ContentKey, DataError> {
    let mut tee = Tee {
        src,
        hasher: ContentHasher::new(&import.recipe(), limits),
        copy,
        ticker,
    };
    std::io::copy(&mut tee, &mut std::io::sink()).map_err(read_error)?;
    ticker.check()?;
    Ok(tee.hasher.finish())
}

/// The export from its start again: its spool, else its file.
fn reread<'s>(spool: Option<&'s Spool>, path: Option<&Path>) -> Result<Box<dyn Read + 's>, DataError> {
    match (spool, path) {
        (Some(spool), _) => Ok(Box::new(spool.reread()?)),
        (None, Some(path)) => Ok(decoded(File::open(path).map_err(|e| DataError::io(path, e))?)?.0),
        (None, None) => Err(DataError::Invalid("an import with neither a path nor a spool".into())),
    }
}

/// The refusal of an export that changed between two of its reads.
fn changed() -> DataError {
    DataError::Invalid("the export changed while it was imported: import it again once it is whole".into())
}

/// One pass over the export: hashed, decoded, parsed and each record handed to `walk`; the
/// key. The second pass reads with the first's `delimiter` and `encoding`. The pass's last
/// check reports its end.
fn pass<'t>(
    import: &Import,
    src: &mut dyn Read,
    walk: &mut Walk<'_, '_>,
    ticker: &'t Ticker<'t, 't>,
    limits: &Limits,
    (delimiter, encoding): Fixed,
) -> Result<(ContentKey, Walked), DataError> {
    walk.tables.begin_pass();
    let mut tee = Tee {
        src,
        hasher: ContentHasher::new(&import.recipe(), limits),
        copy: None,
        ticker,
    };
    let mut walked = Walked {
        layout: String::new(),
        delimiter,
        export_bytes: 0,
        padded_rows: 0,
        first_padded_line: None,
        empty_lines: 0,
        encoding: None,
        extra_rows: 0,
        extra_records: Vec::new(),
        skipped_lines: 0,
        skipped: Vec::new(),
    };
    {
        let mut buffered = BufReader::with_capacity(1 << 20, &mut tee);
        let delimited = import.format != Format::Json;
        let text = decode::decode(&mut buffered, import.encoding, delimited, encoding)?;
        let mut text = BufReader::with_capacity(1 << 20, text);
        records(import, &mut text, walk, limits, &mut walked)?;
        // Whatever a reader left (white space after a JSON array) is part of the key.
        std::io::copy(&mut text, &mut std::io::sink()).map_err(read_error)?;
        walked.encoding = Some(text.get_ref().sniffed());
        drop(text);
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
    let found = match walked.delimiter {
        Some(found) => found,
        None => dialect(import, given, &sample, walked),
    };
    walked.delimiter = Some(found);
    let mut sample = std::io::Cursor::new(sample);
    sample.set_position(found.skip as u64);
    let src = sample.chain(src);
    let Walk { tables, sink, guesses } = walk;
    let mut reader = csv::CsvReader::new(src, found.byte, import.header, limits)?.after(found.skip, found.lines);
    let mut record = 0;
    let mut header_width = 0;
    while let Some((line, fields)) = reader.next_record().map_err(|e| named(e, tables.root_names()))? {
        if record == 0 {
            header_width = fields.len();
        }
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
        let mut width = tables.csv_width();
        if fields.len() > header_width {
            // Extra fields: columns of their own, never dropped.
            if !tables.frozen {
                for k in width..fields.len() {
                    tables.add_root_column(&format!("_extra{}", k + 1 - header_width));
                }
                width = tables.csv_width();
            }
            walked.extra_rows += 1;
            if walked.extra_records.len() < LISTED {
                walked.extra_records.push(n);
            }
        }
        if fields.len() > width {
            return Err(DataError::Invalid("the export changed while it was imported".into()));
        }
        if fields.len() < header_width {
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

/// `error` with its column's name from `names` (the header's), where it says only its number.
fn named(mut error: DataError, names: &[String]) -> DataError {
    if let DataError::Limit { at: Some(at), .. } = &mut error {
        if at.name.is_none() {
            at.name = at
                .column
                .and_then(|c| names.get(c.checked_sub(1)?))
                .filter(|n| !n.is_empty())
                .cloned();
        }
    }
    error
}

/// A delimited export's delimiter (`given`, or found in `sample`), and the bytes and lines
/// before its first record: a byte-order mark, a `sep=` line, and the lines before the
/// header -- `skip_lines`, or those found ([`delimit::preamble`]), counted in `walked`.
fn dialect(import: &Import, given: Option<u8>, sample: &[u8], walked: &mut Walked) -> Found {
    let whole = sample.len() < delimit::SAMPLE;
    let bom = if sample.starts_with(b"\xEF\xBB\xBF") { 3 } else { 0 };
    let (skip, lines) = delimit::lines(sample.get(bom..).unwrap_or_default(), import.skip_lines.unwrap_or(0));
    let at = bom + skip;
    let body = sample.get(at..).unwrap_or_default();
    let found = match given {
        Some(byte) => Found::given(byte),
        None => delimit::detect(body, whole, import.list_separator()),
    };
    let (mut skip, mut skipped_lines) = (at + found.skip, lines);
    let mut found_lines = found.lines;
    if import.skip_lines.is_none() && import.header {
        let (bytes, more) = delimit::preamble(sample.get(skip..).unwrap_or_default(), found.byte, whole);
        let before = skip;
        skip += bytes;
        skipped_lines += more;
        found_lines += more;
        walked.skipped = skipped_texts(sample.get(before..skip).unwrap_or_default());
    } else if lines > 0 {
        walked.skipped = skipped_texts(sample.get(bom..at).unwrap_or_default());
    }
    walked.skipped_lines = skipped_lines;
    Found {
        skip,
        lines: lines + found_lines,
        ..found
    }
}

/// The first [`LISTED`] lines of `bytes` that are not blank, each whole up to
/// [`SKIPPED_CHARS`] characters (a longer one cut there, marked `…`).
fn skipped_texts(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .flat_map(|l| l.split('\r'))
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(LISTED)
        .map(|l| match l.char_indices().nth(SKIPPED_CHARS) {
            Some((at, _)) => format!("{}…", l.get(..at).unwrap_or(l).trim_end()),
            None => l.to_owned(),
        })
        .collect()
}

fn walk_json(
    src: &mut dyn BufRead,
    tables: &mut Tables,
    sink: &mut dyn Sink,
    limits: &Limits,
    walked: &mut Walked,
) -> Result<(), DataError> {
    let start = json::start(src)?;
    let mut streamed = Streamed {
        tables,
        sink,
        limits,
        at: Location::default(),
        number: 0,
        members: Vec::new(),
        arrays: Vec::new(),
    };
    match start {
        json::Start::Object => {
            let one = json::objects(src, limits, &mut streamed)?;
            walked.layout = if one { "json-object" } else { "ndjson" }.to_owned();
            Ok(())
        }
        json::Start::Array => {
            walked.layout = "json-array".to_owned();
            json::array(src, limits, &mut |record, line, value| {
                streamed.whole(record, line, value)
            })
        }
        json::Start::Other => {
            walked.layout = "ndjson".to_owned();
            json::lines(src, limits, &mut |record, line, value| {
                streamed.whole(record, line, value)
            })
        }
    }
}

/// A JSON export's records made into rows: whole, or member by member.
struct Streamed<'a> {
    tables: &'a mut Tables,
    sink: &'a mut dyn Sink,
    limits: &'a Limits,
    /// Where the record read member by member is.
    at: Location,
    /// Its root row.
    number: u64,
    /// Its members so far.
    members: Vec<(String, tables::Member)>,
    /// Its arrays: each one's member and child table.
    arrays: Vec<(usize, usize)>,
}

impl Streamed<'_> {
    /// The record read member by member is at `here`.
    fn place(&mut self, here: json::Here) {
        (self.at.byte, self.at.line) = (Some(here.byte), Some(here.line));
    }
}

impl json::Members for Streamed<'_> {
    fn begin(&mut self, record: u64) {
        self.at = Location {
            record: Some(record),
            ..Location::default()
        };
        self.members.clear();
        self.arrays.clear();
        // The record's root row is numbered first: its arrays' items link to it.
        self.number = self.tables.object_begin();
    }

    fn scalar(&mut self, path: String, value: serde_json::Value) -> Result<(), DataError> {
        self.members.push((path, tables::Member::Scalar(value)));
        Ok(())
    }

    fn array(&mut self, path: String, here: json::Here) -> Result<usize, DataError> {
        self.place(here);
        let child = self.tables.object_array(&path, &self.at, self.limits)?;
        self.members.push((path, tables::Member::Count(0)));
        self.arrays.push((self.members.len() - 1, child));
        Ok(self.arrays.len() - 1)
    }

    fn item(&mut self, array: usize, item: u64, value: serde_json::Value, here: json::Here) -> Result<(), DataError> {
        let Some(&(_, child)) = self.arrays.get(array) else {
            return Err(DataError::Invalid(format!("no array {array}")));
        };
        self.place(here);
        self.tables.object_item(
            child,
            (self.number, item),
            &value,
            &self.at,
            self.limits,
            &mut *self.sink,
        )
    }

    fn array_end(&mut self, array: usize, items: u64) {
        if let Some((_, tables::Member::Count(n))) = self
            .arrays
            .get(array)
            .and_then(|&(member, _)| self.members.get_mut(member))
        {
            *n = items;
        }
    }

    fn end(&mut self, here: json::Here) -> Result<(), DataError> {
        self.place(here);
        self.tables
            .object_end(&self.members, &self.at, self.limits, &mut *self.sink)
    }

    fn whole(&mut self, record: u64, line: u64, value: serde_json::Value) -> Result<(), DataError> {
        let at = Location {
            line: (line > 0).then_some(line),
            record: Some(record),
            ..Location::default()
        };
        self.tables.json_record(&value, &at, self.limits, &mut *self.sink)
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
    /// The values read as blanks because the import named them, by table and column.
    blanked: HashMap<(String, String), u64>,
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
            blanked: HashMap::new(),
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
    /// ([`Seen::decide`]) under `import`'s schema and ways, then what the export's other
    /// columns settle: a delimited export's columns are one file, each JSON table its own
    /// (one export is written in one locale). The importer's columns are integers. A column
    /// whose values do not fit its schema type is refused, at the first that does not; so is
    /// a typed column whose values read two ways that nothing settles.
    fn decide(&self, tables: &Tables, import: &Import) -> Result<Vec<Vec<Decided>>, DataError> {
        let fixed = import.fixed();
        let user = import.user_ways();
        let rule = |table: &tables::Table, k: usize| {
            let name = table.columns.names.get(k).map_or("", String::as_str);
            import
                .schema
                .iter()
                .find(|r| r.table_name() == table.name && r.column == name)
        };
        let data = |table: &tables::Table, k: usize| table.columns.roles.get(k).copied().flatten().is_none();
        let seen = |t: usize, k: usize| self.seen.get(t).and_then(|s| s.get(k)).copied().unwrap_or_default();
        let name = |table: &tables::Table, k: usize| table.columns.names.get(k).cloned().unwrap_or_default();
        // What each scope's columns settle: one scope for a delimited export, else a table each.
        let one_file = import.format != Format::Json;
        let mut says: Vec<[FileSays; 2]> = vec![Default::default(); tables.list.len()];
        for (t, table) in tables.list.iter().enumerate() {
            for k in (0..table.columns.names.len()).filter(|&k| data(table, k)) {
                let fits = self.checks.fits(&table.name, &name(table, k));
                let settles = seen(t, k).settles(rule(table, k), fixed, fits);
                let scope = if one_file { 0 } else { t };
                for (axis, way) in settles.iter().enumerate() {
                    if let (Some(way), Some(says)) = (way, says.get_mut(scope).and_then(|s| s.get_mut(axis))) {
                        says.add(*way, || (table.name.clone(), name(table, k)));
                    }
                }
            }
        }
        let decide_one = |t: usize, table: &tables::Table, k: usize| -> Result<Decided, DataError> {
            if !data(table, k) {
                return Ok(Decided {
                    kind: Kind::Int,
                    reading: Reading::default(),
                    note: None,
                    unsettled: None,
                });
            }
            let (rule, column) = (rule(table, k), name(table, k));
            let fits = self.checks.fits(&table.name, &column);
            let file = says.get(if one_file { 0 } else { t }).cloned().unwrap_or_default();
            let mut decided = seen(t, k).decide(&table.name, rule, fixed, &file, user.as_ref(), fits);
            if let Some(&n) = self.blanked.get(&(table.name.clone(), column.clone())) {
                decided.note.get_or_insert_with(ColumnReading::default).blank_values = n;
            }
            let Some(want) = rule.and_then(|r| r.as_type) else {
                return Ok(decided);
            };
            if let (Some(axis), Some(note)) = (decided.unsettled, &decided.note) {
                return Err(unsettled_refusal(&table.name, &column, want, axis, note));
            }
            if !fits.get(decided.reading.index()).copied().unwrap_or(false) {
                return Err(self.checks.refusal(&table.name, &column, decided.reading));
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

/// The refusal of a column a schema types whose values read two ways (`axis`: 0 the decimal
/// mark, 1 the date order) that nothing settled, with the way out.
fn unsettled_refusal(table: &str, column: &str, want: ReadAs, axis: usize, note: &ColumnReading) -> DataError {
    let want = serde_json::to_value(want).ok();
    let want = want.as_ref().and_then(serde_json::Value::as_str).unwrap_or("its type");
    let (what, field, options) = match axis {
        0 => ("with a decimal point or a decimal comma", "decimal", [".", ","]),
        _ => ("day first or month first", "date_order", ["dmy", "mdy"]),
    };
    let sample = note.ambiguous.first();
    let value = sample.map_or(String::new(), |a| format!(" ({:?}, record {})", a.value, a.record));
    let why = format!(
        "column {column:?} is read as {want}, and its values read both {what}{value}, and no other column of the \
         export settles which: give the column's {field} ({:?} or {:?})",
        options[0], options[1]
    );
    DataError::Unsettled {
        unsettled: Box::new(crate::Unsettled {
            table: (table != crate::format::ROOT).then(|| table.to_owned()),
            column: column.to_owned(),
            field,
            allows: options.map(str::to_owned).to_vec(),
        }),
        why,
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
            let from = seen.len();
            seen.resize(cells.len(), Seen::default());
            let names = table.map(|t| (t.name.as_str(), &t.columns.names));
            for (k, s) in seen.iter_mut().enumerate().skip(from) {
                let name = names.and_then(|(t, n)| Some((t, n.get(k)?.as_str())));
                let window = self
                    .checks
                    .schema()
                    .iter()
                    .find(|r| Some((r.table_name(), r.column.as_str())) == name);
                s.ruled = window.is_some();
                if let Some(window) = window.and_then(|r| r.two_digit_years_from) {
                    s.from = window;
                }
            }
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
