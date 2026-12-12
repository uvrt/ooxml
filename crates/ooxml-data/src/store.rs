//! An open store: its tables' schemas and indexes, read at open; their column chunks, read
//! when asked.

use crate::format::{self, decode_stream, index_schema, Trailer, INDEX_FIELDS_PER_COLUMN};
use crate::io::read_exact_at;
use crate::{ChunkCache, ColumnStats, DataError};
use arrow_array::cast::AsArray;
use arrow_array::types::{UInt32Type, UInt64Type};
use arrow_array::{Array, ArrayRef, RecordBatch};
use arrow_schema::SchemaRef;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// The next table's id, which its chunks are cached under.
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// An open store: one export's tables. Opening reads the trailer and the footer only (the
/// catalog, and each table's schema and index: a few KB per table); each column chunk is
/// read when a query asks for it, with a positional read, so any number of threads read
/// one store at once.
///
/// Every store has a root table ([`Store::root`], named [`format::ROOT`]): the export's
/// records, one row each, with nested JSON objects as dotted columns (`a.b`). Each JSON
/// array path is a child table ([`Store::table`]) named by its path from its parent
/// (`root.rules`; arrays inside its items: `root.rules.ports`), with a row per item. A
/// child's first two columns are its key ([`format::PARENT`]: the parent table's row, from
/// 0; [`format::ITEM`]: the item's place in its array, from 0); its rows come in its
/// parent's order, so `#parent` never decreases and its chunk statistics bound it. The
/// parent has a count column per array path (`rules#items`, [`format::ITEMS_SUFFIX`]):
/// the items, 0 for an empty array, blank where the array is missing or null.
#[derive(Debug)]
pub struct Store {
    path: PathBuf,
    metadata: HashMap<String, String>,
    root: Table,
    /// Each parent before its children.
    children: Vec<Table>,
}

/// One table of an open store: its schema and index, read at open; its column chunks,
/// read when asked. Its chunks have one row boundary across its columns
/// ([`Table::chunk_rows`]).
#[derive(Debug)]
pub struct Table {
    file: Arc<File>,
    path: Arc<Path>,
    id: u64,
    name: String,
    parent: Option<String>,
    schema: SchemaRef,
    rows: u64,
    /// The index: one row per chunk (`format::index_schema`).
    index: RecordBatch,
    chunk_rows: Vec<u32>,
    /// Per column, per chunk: the stream's offset and length.
    places: Vec<Vec<(u64, u64)>>,
}

impl Store {
    /// Opens the store at `path`.
    ///
    /// # Errors
    /// The file cannot be read, or is not a store of this format.
    pub fn open(path: &Path) -> Result<Self, DataError> {
        let io = |e| DataError::io(path, e);
        let file = File::open(path).map_err(io)?;
        let len = file.metadata().map_err(io)?.len();
        if len < format::HEADER_LEN + format::TRAILER_LEN {
            return Err(DataError::corrupt(path, "too short"));
        }
        let mut header = [0u8; format::HEADER_LEN as usize];
        read_exact_at(&file, &mut header, 0).map_err(io)?;
        if header != format::header() {
            return Err(DataError::corrupt(path, "not this format's header"));
        }
        let mut tail = [0u8; format::TRAILER_LEN as usize];
        read_exact_at(&file, &mut tail, len - format::TRAILER_LEN).map_err(io)?;
        let trailer = Trailer::decode(&tail, len, path)?;
        let bad = |why: String| DataError::corrupt(path, why);
        let footer_len =
            usize::try_from(trailer.catalog_len + trailer.tables_len).map_err(|_| bad("footer too long".into()))?;
        let mut footer = vec![0u8; footer_len];
        read_exact_at(&file, &mut footer, trailer.footer_at).map_err(io)?;
        let streams = footer.split_off(trailer.catalog_len as usize);
        let (catalog_schema, catalog) = decode_stream(footer).map_err(|e| bad(format!("its catalog: {e}")))?;
        let catalog = catalog.ok_or_else(|| bad("no catalog".into()))?;
        if catalog_schema.fields() != format::catalog_schema().fields() || catalog.num_rows() == 0 {
            return Err(bad("not this format's catalog".into()));
        }
        let entries = catalog_entries(&catalog).ok_or_else(|| bad("its catalog's columns".into()))?;
        let file = Arc::new(file);
        let shared: Arc<Path> = Arc::from(path);
        let mut tables: Vec<Table> = Vec::with_capacity(entries.len());
        for (k, entry) in entries.into_iter().enumerate() {
            let parent_ok = match (&entry.parent, k) {
                (None, 0) => true,
                (Some(parent), k) if k > 0 => tables.iter().any(|t| &t.name == parent),
                _ => false,
            };
            if !parent_ok || tables.iter().any(|t| t.name == entry.name) {
                return Err(bad(format!("its catalog's table {:?}", entry.name)));
            }
            let table = Table::decode(&file, &shared, &streams, entry, trailer.footer_at)
                .map_err(|why| bad(format!("its table: {why}")))?;
            tables.push(table);
        }
        let mut tables = tables.into_iter();
        let root = tables.next().ok_or_else(|| bad("no tables".into()))?;
        Ok(Self {
            path: path.to_path_buf(),
            metadata: catalog_schema
                .metadata()
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            root,
            children: tables.collect(),
        })
    }

    /// The store's metadata (`format::META_*`, and the importer's).
    #[must_use]
    pub fn metadata(&self) -> &HashMap<String, String> {
        &self.metadata
    }

    /// The content key's hash, in hex, the store was built for.
    #[must_use]
    pub fn key_hex(&self) -> Option<&str> {
        self.metadata.get(format::META_KEY).map(String::as_str)
    }

    /// The kind of export the store was read from.
    #[must_use]
    pub fn source(&self) -> Option<&str> {
        self.metadata.get(format::META_SOURCE).map(String::as_str)
    }

    /// The store's file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The tables: the root first, each parent before its children (an import adds a child
    /// table when it first meets its array path).
    pub fn tables(&self) -> impl Iterator<Item = &Table> {
        std::iter::once(&self.root).chain(&self.children)
    }

    /// The root table: one row per record of the export.
    #[must_use]
    pub fn root(&self) -> &Table {
        &self.root
    }

    /// The table named `name` (`root`, `root.rules`, ...).
    ///
    /// # Errors
    /// No such table: the refusal lists the store's tables.
    pub fn table(&self, name: &str) -> Result<&Table, DataError> {
        self.tables().find(|t| t.name == name).ok_or_else(|| {
            let names: Vec<&str> = self.tables().map(|t| t.name.as_str()).collect();
            DataError::Invalid(format!(
                "no table {name:?} in {}: its tables are {}",
                self.path.display(),
                names.join(", ")
            ))
        })
    }
}

/// One catalog row.
struct Entry {
    name: String,
    parent: Option<String>,
    rows: u64,
    schema: (u64, u64),
    index: (u64, u64),
}

fn catalog_entries(catalog: &RecordBatch) -> Option<Vec<Entry>> {
    let names = catalog.column(0).as_string_opt::<i32>()?;
    let parents = catalog.column(1).as_string_opt::<i32>()?;
    let number = |k: usize| catalog.columns().get(k)?.as_primitive_opt::<UInt64Type>();
    let (rows, schema_at, schema_len, index_at, index_len) =
        (number(2)?, number(3)?, number(4)?, number(5)?, number(6)?);
    Some(
        (0..catalog.num_rows())
            .map(|k| Entry {
                name: names.value(k).to_owned(),
                parent: parents.is_valid(k).then(|| parents.value(k).to_owned()),
                rows: rows.value(k),
                schema: (schema_at.value(k), schema_len.value(k)),
                index: (index_at.value(k), index_len.value(k)),
            })
            .collect(),
    )
}

/// The bytes of `streams` at `(at, len)`, if they are inside it.
fn slice(streams: &[u8], (at, len): (u64, u64)) -> Result<Vec<u8>, String> {
    let at = usize::try_from(at).map_err(|e| e.to_string())?;
    let end = usize::try_from(len).ok().and_then(|len| at.checked_add(len));
    end.and_then(|end| streams.get(at..end))
        .map(<[u8]>::to_vec)
        .ok_or_else(|| "a stream outside the footer".into())
}

impl Table {
    /// The table of the catalog row `entry`, its streams in `streams`.
    fn decode(
        file: &Arc<File>,
        path: &Arc<Path>,
        streams: &[u8],
        entry: Entry,
        footer_at: u64,
    ) -> Result<Self, String> {
        let name = &entry.name;
        let (schema, none) =
            decode_stream(slice(streams, entry.schema)?).map_err(|e| format!("{name}'s schema: {e}"))?;
        let (index_schema_found, index) =
            decode_stream(slice(streams, entry.index)?).map_err(|e| format!("{name}'s index: {e}"))?;
        let index = index.ok_or_else(|| format!("{name} has no index"))?;
        if none.is_some() || index_schema_found.fields() != index_schema(&schema).fields() {
            return Err(format!("{name}'s index does not fit its schema"));
        }
        let chunk_rows = index
            .column(0)
            .as_primitive_opt::<UInt32Type>()
            .map(|a| a.values().to_vec())
            .ok_or_else(|| format!("{name}'s index's rows"))?;
        if chunk_rows.iter().map(|&n| u64::from(n)).sum::<u64>() != entry.rows {
            return Err(format!("{name}'s chunks' rows do not add up to its rows"));
        }
        let places =
            places(&index, schema.fields().len(), footer_at).ok_or_else(|| format!("{name}'s index's places"))?;
        Ok(Self {
            file: file.clone(),
            path: path.clone(),
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            name: entry.name,
            parent: entry.parent,
            schema,
            rows: entry.rows,
            index,
            chunk_rows,
            places,
        })
    }

    /// The id its chunks are cached under ([`ChunkCache`]).
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    /// The table's name: [`format::ROOT`], or a child's path (`root.rules`).
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The parent table's name; `None` for the root.
    #[must_use]
    pub fn parent(&self) -> Option<&str> {
        self.parent.as_deref()
    }

    /// The table's schema. A field's metadata may name its role ([`format::FIELD_ROLE`]):
    /// a child's key columns, or a parent's count columns.
    #[must_use]
    pub fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    /// The table's rows.
    #[must_use]
    pub fn rows(&self) -> u64 {
        self.rows
    }

    /// The rows of each chunk, in order: one boundary across all of the table's columns.
    #[must_use]
    pub fn chunk_rows(&self) -> &[u32] {
        &self.chunk_rows
    }

    /// The statistics of `column` in `chunk`, as the importer gave them.
    #[must_use]
    pub fn stats(&self, column: usize, chunk: usize) -> Option<ColumnStats> {
        if column >= self.places.len() || chunk >= self.chunk_rows.len() {
            return None;
        }
        let field = |j: usize| self.index.columns().get(1 + INDEX_FIELDS_PER_COLUMN * column + j);
        let count = |j: usize| {
            let array = field(j)?.as_primitive_opt::<UInt32Type>()?;
            array.is_valid(chunk).then(|| array.value(chunk))
        };
        let value =
            |j: usize| -> Option<ArrayRef> { field(j).filter(|a| a.is_valid(chunk)).map(|a| a.slice(chunk, 1)) };
        Some(ColumnStats {
            blanks: count(2),
            distinct: count(3),
            min: value(4),
            max: value(5),
        })
    }

    /// `column` of `chunk`, from `cache` or read and kept there.
    ///
    /// # Errors
    /// As [`Table::read_column_chunk`].
    pub fn column_chunk(&self, column: usize, chunk: usize, cache: &ChunkCache) -> Result<ArrayRef, DataError> {
        cache.get_or_load((self.id, column, chunk), || self.read_column_chunk(column, chunk))
    }

    /// `column` of `chunk`, read from the file (one positional read) and decoded.
    ///
    /// # Errors
    /// No such column or chunk; the file cannot be read; the chunk is damaged.
    pub fn read_column_chunk(&self, column: usize, chunk: usize) -> Result<ArrayRef, DataError> {
        let place = self.places.get(column).and_then(|chunks| chunks.get(chunk));
        let (&(offset, length), field) = place.zip(self.schema.fields().get(column)).ok_or_else(|| {
            DataError::Invalid(format!(
                "no column {column} of chunk {chunk} in table {:?} of {} ({} columns, {} chunks)",
                self.name,
                self.path.display(),
                self.places.len(),
                self.chunk_rows.len()
            ))
        })?;
        let mut bytes = vec![0u8; usize::try_from(length).unwrap_or(usize::MAX)];
        read_exact_at(&self.file, &mut bytes, offset).map_err(|e| DataError::io(&self.path, e))?;
        let bad = |why: String| {
            DataError::corrupt(
                &self.path,
                format!("table {:?}, column {column} of chunk {chunk}: {why}", self.name),
            )
        };
        let (schema, batch) = decode_stream(bytes).map_err(bad)?;
        let batch = batch.ok_or_else(|| bad("no batch".into()))?;
        let rows = self.chunk_rows.get(chunk).map(|&n| n as usize);
        match (schema.fields().first(), batch.columns()) {
            (Some(found), [array]) if found.data_type() == field.data_type() && Some(array.len()) == rows => {
                Ok(array.clone())
            }
            _ => Err(bad("not the column the index names".into())),
        }
    }
}

/// Per column, per chunk, the stream's offset and length, all inside the chunks' area
/// (before `footer_at`); `None` if the index says otherwise.
fn places(index: &RecordBatch, columns: usize, footer_at: u64) -> Option<Vec<Vec<(u64, u64)>>> {
    (0..columns)
        .map(|k| {
            let at = 1 + INDEX_FIELDS_PER_COLUMN * k;
            let offsets = index.columns().get(at)?.as_primitive_opt::<UInt64Type>()?;
            let lengths = index.columns().get(at + 1)?.as_primitive_opt::<UInt64Type>()?;
            offsets
                .values()
                .iter()
                .zip(lengths.values())
                .map(|(&offset, &length)| {
                    let end = offset.checked_add(length)?;
                    (offset >= format::HEADER_LEN && end <= footer_at).then_some((offset, length))
                })
                .collect()
        })
        .collect()
}
