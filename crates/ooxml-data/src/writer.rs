//! The writer an importer fills a store with.

use crate::format::{self, encode_stream, index_schema, stat_type, ChunkCodec, Trailer};
use crate::limits::check;
use crate::{DataError, Limits};
use arrow_array::cast::AsArray;
use arrow_array::{new_empty_array, new_null_array, Array, ArrayRef, OffsetSizeTrait, RecordBatch};
use arrow_array::{UInt32Array, UInt64Array};
use arrow_schema::{DataType, Schema, SchemaRef};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What an importer knows of one column of one chunk, kept in the store's index for a
/// query to skip chunks by. `None` where not known.
#[derive(Debug, Clone, Default)]
pub struct ColumnStats {
    /// The blank (null) fields.
    pub blanks: Option<u32>,
    /// The distinct values.
    pub distinct: Option<u32>,
    /// The least value: an array of one, typed as the column's values.
    pub min: Option<ArrayRef>,
    /// The greatest value: an array of one, typed as the column's values.
    pub max: Option<ArrayRef>,
}

/// Where one column chunk's stream is, and its statistics.
struct Placed {
    offset: u64,
    length: u64,
    stats: ColumnStats,
}

/// Writes a store: [`StoreWriter::begin`] with the schema, then each chunk of rows
/// ([`StoreWriter::push_chunk`]); [`crate::CacheDir::get_or_build`] hands one to the
/// importer and finishes it. Every limit is checked as the data comes, and an export past
/// one is refused, never cut.
pub struct StoreWriter {
    out: BufWriter<File>,
    path: PathBuf,
    limits: Limits,
    codec: ChunkCodec,
    metadata: HashMap<String, String>,
    schema: Option<SchemaRef>,
    at: u64,
    rows: u64,
    chunk_rows: Vec<u32>,
    /// Per column, per chunk.
    placed: Vec<Vec<Placed>>,
}

impl StoreWriter {
    /// A writer of a new file at `path`, of the export keyed `key_hex`, read from a `source`.
    pub(crate) fn create(
        path: &Path,
        key_hex: &str,
        source: &str,
        limits: &Limits,
        codec: ChunkCodec,
    ) -> Result<Self, DataError> {
        let file = File::create_new(path).map_err(|e| DataError::io(path, e))?;
        let mut out = BufWriter::with_capacity(1 << 20, file);
        out.write_all(&format::header()).map_err(|e| DataError::io(path, e))?;
        let metadata = HashMap::from([
            (format::META_FORMAT.to_owned(), format::FORMAT_VERSION.to_string()),
            (format::META_KEY.to_owned(), key_hex.to_owned()),
            (format::META_SOURCE.to_owned(), source.to_owned()),
        ]);
        Ok(Self {
            out,
            path: path.to_path_buf(),
            limits: limits.clone(),
            codec,
            metadata,
            schema: None,
            at: format::HEADER_LEN,
            rows: 0,
            chunk_rows: Vec::new(),
            placed: Vec::new(),
        })
    }

    /// The store's columns, before its first chunk.
    ///
    /// # Errors
    /// Called twice, or more columns than `max_columns`.
    pub fn begin(&mut self, schema: Schema) -> Result<(), DataError> {
        if self.schema.is_some() {
            return Err(DataError::Invalid("the store's schema is already set".into()));
        }
        check("max_columns", self.limits.max_columns, schema.fields().len() as u64)?;
        self.placed = schema.fields().iter().map(|_| Vec::new()).collect();
        self.schema = Some(Arc::new(schema));
        Ok(())
    }

    /// The next chunk of rows, one array per column, with no statistics.
    ///
    /// # Errors
    /// As [`StoreWriter::push_chunk_with_stats`].
    pub fn push_chunk(&mut self, columns: Vec<ArrayRef>) -> Result<(), DataError> {
        let none = vec![ColumnStats::default(); columns.len()];
        self.push_chunk_with_stats(columns, none)
    }

    /// The next chunk of rows, one array per column, with each column's statistics.
    ///
    /// # Errors
    /// No schema yet; columns or statistics that do not fit it; an empty chunk; past
    /// `max_rows` or `max_field_bytes`; the file cannot be written.
    pub fn push_chunk_with_stats(&mut self, columns: Vec<ArrayRef>, stats: Vec<ColumnStats>) -> Result<(), DataError> {
        let schema = self
            .schema
            .clone()
            .ok_or_else(|| DataError::Invalid("no schema: call begin first".into()))?;
        if stats.len() != schema.fields().len() {
            return Err(DataError::Invalid(format!(
                "{} statistics for {} columns",
                stats.len(),
                schema.fields().len()
            )));
        }
        // Checks the columns' count, types, lengths and nulls against the schema.
        let batch = RecordBatch::try_new(schema.clone(), columns)?;
        let rows = batch.num_rows();
        let chunk_rows = u32::try_from(rows).ok().filter(|&n| n > 0);
        let chunk_rows = chunk_rows.ok_or_else(|| DataError::Invalid(format!("a chunk of {rows} rows")))?;
        check("max_rows", self.limits.max_rows, self.rows + u64::from(chunk_rows))?;
        for column in batch.columns() {
            check(
                "max_field_bytes",
                self.limits.max_field_bytes,
                longest_field(column.as_ref()),
            )?;
        }
        for ((field, column), (stats, placed)) in schema
            .fields()
            .iter()
            .zip(batch.columns())
            .zip(stats.into_iter().zip(&mut self.placed))
        {
            check_stats(field.name(), &stat_type(field.data_type()), &stats)?;
            let one = Arc::new(Schema::new(vec![field.as_ref().clone()]));
            let stream = encode_stream(
                &one,
                Some(&RecordBatch::try_new(one.clone(), vec![column.clone()])?),
                self.codec,
            )?;
            self.out.write_all(&stream).map_err(|e| DataError::io(&self.path, e))?;
            let length = stream.len() as u64;
            placed.push(Placed {
                offset: self.at,
                length,
                stats,
            });
            self.at += length;
        }
        self.rows += u64::from(chunk_rows);
        self.chunk_rows.push(chunk_rows);
        Ok(())
    }

    /// Writes the footer and the trailer and syncs the file to disk: the file at `path` is
    /// whole.
    pub(crate) fn finish(mut self) -> Result<PathBuf, DataError> {
        let schema = self
            .schema
            .clone()
            .ok_or_else(|| DataError::Invalid("no schema: call begin first".into()))?;
        self.metadata
            .insert(format::META_ROWS.to_owned(), self.rows.to_string());
        let mut metadata = schema.metadata().clone();
        metadata.extend(self.metadata.drain());
        let data_schema = schema.as_ref().clone().with_metadata(metadata);
        let index = self.index(&data_schema)?;
        let schema_stream = encode_stream(&data_schema, None, ChunkCodec::None)?;
        let index_stream = encode_stream(index.schema_ref(), Some(&index), ChunkCodec::None)?;
        let trailer = Trailer {
            footer_at: self.at,
            schema_len: schema_stream.len() as u64,
            index_len: index_stream.len() as u64,
        };
        let path = self.path.clone();
        for part in [&schema_stream, &index_stream, &trailer.encode()] {
            self.out.write_all(part).map_err(|e| DataError::io(&path, e))?;
        }
        let file = self
            .out
            .into_inner()
            .map_err(|e| DataError::io(&path, e.into_error()))?;
        file.sync_all().map_err(|e| DataError::io(&path, e))?;
        Ok(path)
    }

    /// The index batch: one row per chunk.
    fn index(&self, data_schema: &Schema) -> Result<RecordBatch, DataError> {
        let mut columns: Vec<ArrayRef> = vec![Arc::new(UInt32Array::from(self.chunk_rows.clone()))];
        for (field, placed) in data_schema.fields().iter().zip(&self.placed) {
            let stat = stat_type(field.data_type());
            columns.push(Arc::new(placed.iter().map(|p| p.offset).collect::<UInt64Array>()));
            columns.push(Arc::new(placed.iter().map(|p| p.length).collect::<UInt64Array>()));
            columns.push(Arc::new(placed.iter().map(|p| p.stats.blanks).collect::<UInt32Array>()));
            columns.push(Arc::new(
                placed.iter().map(|p| p.stats.distinct).collect::<UInt32Array>(),
            ));
            columns.push(stat_column(&stat, placed.iter().map(|p| p.stats.min.as_ref()))?);
            columns.push(stat_column(&stat, placed.iter().map(|p| p.stats.max.as_ref()))?);
        }
        Ok(RecordBatch::try_new(Arc::new(index_schema(data_schema)), columns)?)
    }
}

/// One column of the index's minima or maxima: each chunk's value, or null.
fn stat_column<'a>(stat: &DataType, values: impl Iterator<Item = Option<&'a ArrayRef>>) -> Result<ArrayRef, DataError> {
    let nulls = new_null_array(stat, 1);
    let values: Vec<&dyn Array> = values.map(|v| v.map_or(nulls.as_ref(), AsRef::as_ref)).collect();
    if values.is_empty() {
        return Ok(new_empty_array(stat));
    }
    Ok(arrow_select::concat::concat(&values)?)
}

/// Statistics fit for the column `name` of values typed `stat`.
fn check_stats(name: &str, stat: &DataType, stats: &ColumnStats) -> Result<(), DataError> {
    for value in [&stats.min, &stats.max].into_iter().flatten() {
        if value.len() != 1 || value.data_type() != stat {
            return Err(DataError::Invalid(format!(
                "the statistics of column {name:?} must be one value of {stat}, not {} of {}",
                value.len(),
                value.data_type()
            )));
        }
    }
    Ok(())
}

/// The bytes of the longest text or binary field of `array` (a dictionary's: of its
/// values); 0 for other types.
fn longest_field(array: &dyn Array) -> u64 {
    fn longest<O: OffsetSizeTrait>(offsets: &[O]) -> u64 {
        let ends = offsets.iter().skip(1);
        let widest = offsets
            .iter()
            .zip(ends)
            .map(|(a, b)| b.as_usize().saturating_sub(a.as_usize()))
            .max();
        widest.unwrap_or(0) as u64
    }
    if let Some(dictionary) = array.as_any_dictionary_opt() {
        return longest_field(dictionary.values().as_ref());
    }
    if let Some(text) = array.as_string_opt::<i32>() {
        return longest(text.value_offsets());
    }
    if let Some(text) = array.as_string_opt::<i64>() {
        return longest(text.value_offsets());
    }
    if let Some(bytes) = array.as_binary_opt::<i32>() {
        return longest(bytes.value_offsets());
    }
    if let Some(bytes) = array.as_binary_opt::<i64>() {
        return longest(bytes.value_offsets());
    }
    if let Some(views) = array.as_string_view_opt() {
        return views.iter().flatten().map(str::len).max().unwrap_or(0) as u64;
    }
    if let Some(views) = array.as_binary_view_opt() {
        return views.iter().flatten().map(<[u8]>::len).max().unwrap_or(0) as u64;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow_array::types::Int32Type;
    use arrow_array::{DictionaryArray, Int32Array, StringArray};

    #[test]
    fn the_longest_field_of_text_and_of_a_dictionary() {
        let text = StringArray::from(vec![Some("ab"), None, Some("abcde"), Some("")]);
        assert_eq!(longest_field(&text), 5);
        let keys = Int32Array::from(vec![0, 0, 1]);
        let dict = DictionaryArray::<Int32Type>::try_new(keys, Arc::new(StringArray::from(vec!["x", "xyz"]))).unwrap();
        assert_eq!(longest_field(&dict), 3);
        assert_eq!(longest_field(&Int32Array::from(vec![1_000_000])), 0);
    }
}
