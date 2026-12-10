//! An open store: its schema and index, read at open; its column chunks, read when asked.

use crate::format::{self, decode_stream, index_schema, Trailer, INDEX_FIELDS_PER_COLUMN};
use crate::io::read_exact_at;
use crate::{ChunkCache, ColumnStats, DataError};
use arrow_array::cast::AsArray;
use arrow_array::types::{UInt32Type, UInt64Type};
use arrow_array::{Array, ArrayRef, RecordBatch};
use arrow_schema::SchemaRef;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The next store's id, which its chunks are cached under.
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// An open store. Opening reads the trailer and the footer only (a few KB); each column
/// chunk is read when a query asks for it, with a positional read, so any number of threads
/// read one store at once.
#[derive(Debug)]
pub struct Store {
    file: File,
    path: PathBuf,
    id: u64,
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
        let footer_len = usize::try_from(trailer.schema_len + trailer.index_len)
            .map_err(|_| DataError::corrupt(path, "footer too long"))?;
        let mut footer = vec![0u8; footer_len];
        read_exact_at(&file, &mut footer, trailer.footer_at).map_err(io)?;
        let index_bytes = footer.split_off(trailer.schema_len as usize);
        let bad = |why: String| DataError::corrupt(path, why);
        let (schema, none) = decode_stream(footer).map_err(|e| bad(format!("its schema: {e}")))?;
        let (index_schema_found, index) = decode_stream(index_bytes).map_err(|e| bad(format!("its index: {e}")))?;
        let index = index.ok_or_else(|| bad("no index".into()))?;
        if none.is_some() || index_schema_found.fields() != index_schema(&schema).fields() {
            return Err(bad("its index does not fit its schema".into()));
        }
        let rows: u64 = schema
            .metadata()
            .get(format::META_ROWS)
            .and_then(|r| r.parse().ok())
            .unwrap_or(u64::MAX);
        let chunk_rows = index
            .column(0)
            .as_primitive_opt::<UInt32Type>()
            .map(|a| a.values().to_vec());
        let chunk_rows = chunk_rows.ok_or_else(|| bad("its index's rows".into()))?;
        if chunk_rows.iter().map(|&n| u64::from(n)).sum::<u64>() != rows {
            return Err(bad("its chunks' rows do not add up to its rows".into()));
        }
        let places =
            places(&index, schema.fields().len(), trailer.footer_at).ok_or_else(|| bad("its index's places".into()))?;
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        Ok(Self {
            file,
            path: path.to_path_buf(),
            id,
            schema,
            rows,
            index,
            chunk_rows,
            places,
        })
    }

    /// The store's schema, with its metadata (`format::META_*`).
    #[must_use]
    pub fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    /// The store's rows.
    #[must_use]
    pub fn rows(&self) -> u64 {
        self.rows
    }

    /// The rows of each chunk, in order.
    #[must_use]
    pub fn chunk_rows(&self) -> &[u32] {
        &self.chunk_rows
    }

    /// The content key's hash, in hex, the store was built for.
    #[must_use]
    pub fn key_hex(&self) -> Option<&str> {
        self.schema.metadata().get(format::META_KEY).map(String::as_str)
    }

    /// The kind of export the store was read from.
    #[must_use]
    pub fn source(&self) -> Option<&str> {
        self.schema.metadata().get(format::META_SOURCE).map(String::as_str)
    }

    /// The store's file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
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
    /// As [`Store::read_column_chunk`].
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
                "no column {column} of chunk {chunk} in {}",
                self.path.display()
            ))
        })?;
        let mut bytes = vec![0u8; usize::try_from(length).unwrap_or(usize::MAX)];
        read_exact_at(&self.file, &mut bytes, offset).map_err(|e| DataError::io(&self.path, e))?;
        let bad = |why: String| DataError::corrupt(&self.path, format!("column {column} of chunk {chunk}: {why}"));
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
