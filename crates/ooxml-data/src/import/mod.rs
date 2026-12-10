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
//!    lock: the export is read again, its records converted chunk by chunk (at most
//!    65,536 rows or 64 MiB of fields), with each chunk's statistics, and hashed again: an
//!    export that changed between the passes is refused. Another process importing the
//!    same export waits for the lock and reuses the store.
//!
//! A session that kept an import's [`ContentKey`] finds its store again with
//! [`CacheDir::open_import`], without reading the export.
//!
//! Spool files hold an advisory lock while their import runs; an import deletes the
//! spool files whose lock it can take (their process died).

mod columns;
mod csv;
mod infer;
mod json;
mod zstd;

use crate::format::CHUNK_ROWS;
use crate::{CacheDir, ContentHasher, ContentKey, DataError, Limits, Location, Origin, Store, StoreWriter};
use arrow_schema::{Field, Schema};
use columns::Column;
use infer::{Cell, Kind, Seen};
use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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
/// A column's metadata key: its header as the export wrote it, where the column's name
/// differs (an empty or repeated header).
const FIELD_HEADER: &str = "ooxml-data.header";
/// The bytes of fields a chunk holds before it is written, whatever its rows.
const CHUNK_BYTES: usize = 64 << 20;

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
}

impl Import {
    /// An import of `format`, with a header row.
    #[must_use]
    pub fn new(format: Format) -> Self {
        Self { format, header: true }
    }

    /// The recipe's text, hashed into the key, with the inference rules' version.
    #[must_use]
    pub fn recipe(&self) -> String {
        let format = match self.format {
            Format::Csv => "csv",
            Format::Tsv => "tsv",
            Format::Json => "json",
        };
        let header = self.header && self.format != Format::Json;
        format!(
            "import rules {}; format {format}; header {header}",
            infer::RULES_VERSION
        )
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
}

impl ImportReport {
    /// The report kept in `store`.
    #[must_use]
    pub fn of(store: &Store) -> Self {
        let meta = |key: &str| store.schema().metadata().get(key).and_then(|v| v.parse().ok());
        let renamed = store.schema().fields().iter().enumerate();
        let renamed =
            renamed.filter_map(|(k, f)| Some((k + 1, f.name().clone(), f.metadata().get(FIELD_HEADER)?.clone())));
        Self {
            layout: store.source().unwrap_or_default().to_owned(),
            rows: store.rows(),
            export_bytes: meta(META_EXPORT_BYTES).unwrap_or(0),
            padded_rows: meta(META_PADDED).unwrap_or(0),
            first_padded_line: meta(META_FIRST_PADDED),
            empty_lines: meta(META_EMPTY_LINES).unwrap_or(0),
            renamed: renamed.collect(),
        }
    }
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
        self.sweep_spools()?;
        let file = File::open(path).map_err(|e| DataError::io(path, e))?;
        let (mut src, compressed) = decoded(file)?;
        if compressed {
            let mut spool = Spool::new(self.root())?;
            return self.import(import, &mut src, Some(&mut spool), None);
        }
        self.import(import, &mut src, None, Some(path))
    }

    /// Imports the export `src` streams (plain or zstd-compressed), spooled to the cache
    /// directory as it is read.
    ///
    /// # Errors
    /// As [`CacheDir::import_path`].
    pub fn import_reader(&self, src: impl Read, import: &Import) -> Result<Imported, DataError> {
        self.sweep_spools()?;
        let (mut src, _) = decoded(src)?;
        let mut spool = Spool::new(self.root())?;
        self.import(import, &mut src, Some(&mut spool), None)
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
        let longest = store.schema().metadata().get(META_LONGEST).and_then(|v| v.parse().ok());
        let columns = store.schema().fields().len() as u64;
        crate::limits::check("max_rows", limits.max_rows, store.rows())?;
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
    ) -> Result<Imported, DataError> {
        let limits = self.limits();
        let mut columns = Columns::default();
        let mut scan = Scan {
            limits,
            seen: Vec::new(),
            rows: 0,
            longest: 0,
        };
        let (key, walked) = match spool.as_deref_mut() {
            Some(spool) => {
                let mut copy = BufWriter::with_capacity(1 << 20, spool.file()?);
                let done = pass(import, src, Some(&mut copy), &mut columns, &mut scan, limits)?;
                copy.flush().map_err(|e| DataError::io(&spool.path, e))?;
                done
            }
            None => pass(import, src, None, &mut columns, &mut scan, limits)?,
        };
        if let Some(found) = self.open_import(&key)? {
            return Ok(found);
        }
        let kinds: Vec<Kind> = (0..columns.names.len())
            .map(|k| scan.seen.get(k).copied().unwrap_or_default().kind())
            .collect();
        let schema = columns.schema(&kinds, &walked, scan.longest);
        columns.frozen = true;
        let built = self.get_or_build(&key, &walked.layout, |writer| {
            let mut again: Box<dyn Read + '_> = match (spool, path) {
                (Some(spool), _) => Box::new(spool.reread()?),
                (None, Some(path)) => Box::new(decoded(File::open(path).map_err(|e| DataError::io(path, e))?)?.0),
                (None, None) => return Err(DataError::Invalid("an import with neither a path nor a spool".into())),
            };
            writer.begin(schema)?;
            let mut sink = Build {
                writer,
                columns: kinds.iter().map(|&kind| Column::new(kind)).collect(),
                rows: 0,
            };
            let (again_key, _) = pass(import, &mut again, None, &mut columns, &mut sink, limits)?;
            sink.flush()?;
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
struct Tee<'a, R> {
    src: R,
    hasher: ContentHasher,
    copy: Option<&'a mut dyn Write>,
}

impl<R: Read> Read for Tee<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.src.read(buf)?;
        let got = buf.get(..n).unwrap_or_default();
        self.hasher.update(got).map_err(std::io::Error::other)?;
        if let Some(copy) = self.copy.as_mut() {
            copy.write_all(got)?;
        }
        Ok(n)
    }
}

/// What a pass found beside the records.
struct Walked {
    layout: String,
    export_bytes: u64,
    padded_rows: u64,
    first_padded_line: Option<u64>,
    empty_lines: u64,
}

/// One pass over the export: hashed, parsed and each record handed to `sink`; the key.
fn pass(
    import: &Import,
    src: &mut dyn Read,
    copy: Option<&mut dyn Write>,
    columns: &mut Columns,
    sink: &mut dyn Sink,
    limits: &Limits,
) -> Result<(ContentKey, Walked), DataError> {
    let mut tee = Tee {
        src,
        hasher: ContentHasher::new(&import.recipe(), limits),
        copy,
    };
    let mut walked = Walked {
        layout: String::new(),
        export_bytes: 0,
        padded_rows: 0,
        first_padded_line: None,
        empty_lines: 0,
    };
    {
        let mut buffered = BufReader::with_capacity(1 << 20, &mut tee);
        walk(import, &mut buffered, columns, sink, limits, &mut walked)?;
        // Whatever a reader left (white space after a JSON array) is part of the key.
        std::io::copy(&mut buffered, &mut std::io::sink()).map_err(read_error)?;
    }
    walked.export_bytes = tee.hasher.bytes();
    Ok((tee.hasher.finish(), walked))
}

/// The records of the export, each handed to `sink` as one field per column.
fn walk(
    import: &Import,
    src: &mut dyn BufRead,
    columns: &mut Columns,
    sink: &mut dyn Sink,
    limits: &Limits,
    walked: &mut Walked,
) -> Result<(), DataError> {
    let delimiter = match import.format {
        Format::Csv => b',',
        Format::Tsv => b'\t',
        Format::Json => return walk_json(src, columns, sink, limits, walked),
    };
    walked.layout = if delimiter == b',' { "csv" } else { "tsv" }.to_owned();
    let mut reader = csv::CsvReader::new(src, delimiter, import.header, limits)?;
    let mut record = 0;
    while let Some((line, fields)) = reader.next_record()? {
        if record == 0 && columns.names.is_empty() && !columns.frozen {
            let header = if import.header {
                fields.clone()
            } else {
                vec![""; fields.len()]
            };
            for name in &header {
                columns.add(name);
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
        if fields.len() > columns.names.len() {
            let why = format!(
                "this record has {} fields and the header {}: quote a field that holds the delimiter",
                fields.len(),
                columns.names.len()
            );
            return Err(DataError::malformed(at, why));
        }
        if fields.len() < columns.names.len() {
            walked.padded_rows += 1;
            walked.first_padded_line.get_or_insert(line);
        }
        let mut cells: Vec<Cell<'_>> = fields.iter().map(|f| Cell::Raw(f)).collect();
        cells.resize(columns.names.len(), Cell::Blank);
        sink.record(&at, &columns.names, &cells)?;
        record += 1;
    }
    walked.empty_lines = reader.empty_lines();
    Ok(())
}

fn walk_json(
    src: &mut dyn BufRead,
    columns: &mut Columns,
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
        let mut cells = vec![Cell::Blank; columns.names.len()];
        let mut set = vec![false; columns.names.len()];
        json::fields(&value, &at, &mut |path, cell| {
            let k = match columns.by_path.get(path) {
                Some(&k) => k,
                None if columns.frozen => {
                    return Err(DataError::Invalid("the export changed while it was imported".into()))
                }
                None => {
                    let mut at = at.clone();
                    at.name = Some(path.to_owned());
                    let found = columns.names.len() as u64 + 1;
                    if found > limits.max_columns {
                        return Err(limit_at("max_columns", limits.max_columns, found, at));
                    }
                    columns.add(path)
                }
            };
            if k >= cells.len() {
                cells.resize(k + 1, Cell::Blank);
                set.resize(k + 1, false);
            }
            if set.get(k).copied().unwrap_or(false) {
                let mut at = at.clone();
                (at.column, at.name) = (Some(k + 1), Some(path.to_owned()));
                let why =
                    "two values for one column: a key with a dot names the same column as the nested keys it spells";
                return Err(DataError::malformed(at, why));
            }
            if let (Some(slot), Some(flag)) = (cells.get_mut(k), set.get_mut(k)) {
                (*slot, *flag) = (cell, true);
            }
            Ok(())
        })?;
        sink.record(&at, &columns.names, &cells)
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
fn limit_at(limit: &'static str, max: u64, found: u64, at: Location) -> DataError {
    DataError::Limit {
        limit,
        max,
        found,
        at: Some(at),
    }
}

/// The columns' names, and for JSON the column of each path.
#[derive(Default)]
struct Columns {
    names: Vec<String>,
    /// The header as written, where the name differs.
    headers: Vec<Option<String>>,
    by_path: HashMap<String, usize>,
    /// The second pass: no column is added.
    frozen: bool,
}

impl Columns {
    /// Adds a column for `header`, named `column N` when it is empty and `header (2)`, ...
    /// when it is taken; its index.
    fn add(&mut self, header: &str) -> usize {
        let k = self.names.len();
        let base = if header.is_empty() {
            format!("column {}", k + 1)
        } else {
            header.to_owned()
        };
        let mut name = base.clone();
        let mut n = 1;
        while self.by_path.contains_key(&name) {
            n += 1;
            name = format!("{base} ({n})");
        }
        self.headers.push((name != header).then(|| header.to_owned()));
        self.by_path.insert(name.clone(), k);
        self.names.push(name);
        k
    }

    /// The store's schema: the columns typed, the import's findings in its metadata.
    fn schema(&self, kinds: &[Kind], walked: &Walked, longest: u64) -> Schema {
        let fields: Vec<Field> = self
            .names
            .iter()
            .zip(kinds)
            .zip(&self.headers)
            .map(|((name, kind), header)| {
                let field = Field::new(name, kind.data_type(), true);
                match header {
                    Some(header) => field.with_metadata(HashMap::from([(FIELD_HEADER.to_owned(), header.clone())])),
                    None => field,
                }
            })
            .collect();
        let mut metadata = HashMap::from([
            (META_EXPORT_BYTES.to_owned(), walked.export_bytes.to_string()),
            (META_LONGEST.to_owned(), longest.to_string()),
            (META_PADDED.to_owned(), walked.padded_rows.to_string()),
            (META_EMPTY_LINES.to_owned(), walked.empty_lines.to_string()),
        ]);
        if let Some(line) = walked.first_padded_line {
            metadata.insert(META_FIRST_PADDED.to_owned(), line.to_string());
        }
        Schema::new(fields).with_metadata(metadata)
    }
}

/// What a pass does with each record: one field per column.
trait Sink {
    fn record(&mut self, at: &Location, names: &[String], cells: &[Cell<'_>]) -> Result<(), DataError>;
}

/// The first pass: the columns' types, the rows and the longest field, against the limits.
struct Scan<'a> {
    limits: &'a Limits,
    seen: Vec<Seen>,
    rows: u64,
    longest: u64,
}

impl Sink for Scan<'_> {
    fn record(&mut self, at: &Location, names: &[String], cells: &[Cell<'_>]) -> Result<(), DataError> {
        self.rows += 1;
        if self.rows > self.limits.max_rows {
            return Err(limit_at("max_rows", self.limits.max_rows, self.rows, at.clone()));
        }
        if self.seen.len() < cells.len() {
            self.seen.resize(cells.len(), Seen::default());
        }
        for (k, (cell, seen)) in cells.iter().zip(&mut self.seen).enumerate() {
            let bytes = match cell {
                Cell::Raw(text) | Cell::Str(text) => text.len(),
                Cell::Text(text) => text.len(),
                Cell::Blank | Cell::Bool(_) | Cell::Num(_) => 0,
            } as u64;
            if bytes > self.limits.max_field_bytes {
                let mut at = at.clone();
                (at.column, at.name) = (Some(k + 1), names.get(k).cloned());
                return Err(limit_at("max_field_bytes", self.limits.max_field_bytes, bytes, at));
            }
            self.longest = self.longest.max(bytes);
            seen.add(cell.value());
        }
        Ok(())
    }
}

/// The second pass: the records converted into chunks, written as they fill.
struct Build<'w> {
    writer: &'w mut StoreWriter,
    columns: Vec<Column>,
    rows: usize,
}

impl Build<'_> {
    fn flush(&mut self) -> Result<(), DataError> {
        if self.rows == 0 {
            return Ok(());
        }
        let (arrays, stats) = self.columns.iter_mut().map(Column::finish).unzip();
        self.writer.push_chunk_with_stats(arrays, stats)?;
        self.rows = 0;
        Ok(())
    }
}

impl Sink for Build<'_> {
    fn record(&mut self, _: &Location, _: &[String], cells: &[Cell<'_>]) -> Result<(), DataError> {
        for (column, cell) in self.columns.iter_mut().zip(cells) {
            column.push(cell)?;
        }
        self.rows += 1;
        let bytes: usize = self.columns.iter().map(|c| c.bytes).sum();
        if self.rows == CHUNK_ROWS || bytes >= CHUNK_BYTES {
            self.flush()?;
        }
        Ok(())
    }
}
