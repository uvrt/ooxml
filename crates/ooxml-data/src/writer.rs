//! The writer an importer fills a store with.

use crate::format::{self, encode_stream, index_schema, stat_type, ChunkCodec, Trailer};
use crate::limits::check;
use crate::{DataError, Limits};
use arrow_array::cast::AsArray;
use arrow_array::{new_empty_array, new_null_array, Array, ArrayRef, OffsetSizeTrait, RecordBatch};
use arrow_array::{StringArray, UInt32Array, UInt64Array};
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

/// One table a store is begun with: its name, its parent's name (none for the root, which
/// comes first; a parent comes before its children) and its columns.
#[derive(Debug, Clone)]
pub struct TableSpec {
    /// The table's name ([`crate::format::ROOT`] for the root; a child's path).
    pub name: String,
    /// The parent table's name; `None` for the root.
    pub parent: Option<String>,
    /// The columns, a child's key columns first ([`crate::format::PARENT`],
    /// [`crate::format::ITEM`]).
    pub schema: Schema,
}

impl TableSpec {
    /// The root table of `schema`.
    #[must_use]
    pub fn root(schema: Schema) -> Self {
        Self {
            name: format::ROOT.to_owned(),
            parent: None,
            schema,
        }
    }
}

/// One table being written.
struct Written {
    spec: TableSpec,
    schema: SchemaRef,
    rows: u64,
    chunk_rows: Vec<u32>,
    /// Per column, per chunk.
    placed: Vec<Vec<Placed>>,
}

/// Writes a store: [`StoreWriter::begin`] with one table's schema (or
/// [`StoreWriter::begin_tables`] with several), then each chunk of rows of a table
/// ([`StoreWriter::push_chunk`], [`StoreWriter::push_table_chunk`]); chunks of different
/// tables may come in any order. [`crate::CacheDir::get_or_build`] hands one to the
/// importer and finishes it. Every limit is checked as the data comes, and an export past
/// one is refused, never cut.
pub struct StoreWriter {
    out: BufWriter<File>,
    path: PathBuf,
    limits: Limits,
    codec: ChunkCodec,
    metadata: HashMap<String, String>,
    tables: Vec<Written>,
    at: u64,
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
            tables: Vec::new(),
            at: format::HEADER_LEN,
        })
    }

    /// The store's one table, the root, before its first chunk.
    ///
    /// # Errors
    /// As [`StoreWriter::begin_tables`].
    pub fn begin(&mut self, schema: Schema) -> Result<(), DataError> {
        self.begin_tables(vec![TableSpec::root(schema)])
    }

    /// The store's tables, before the first chunk: the root first, each parent before its
    /// children.
    ///
    /// # Errors
    /// Called twice; no tables; a name twice; a parent that does not come before its child;
    /// past `max_tables`, `max_depth` or `max_columns` (all tables' columns but the key
    /// columns).
    pub fn begin_tables(&mut self, tables: Vec<TableSpec>) -> Result<(), DataError> {
        if !self.tables.is_empty() {
            return Err(DataError::Invalid("the store's tables are already set".into()));
        }
        check("max_tables", self.limits.max_tables, tables.len() as u64)?;
        let mut depths: HashMap<&str, u64> = HashMap::new();
        let mut columns = 0u64;
        for (k, table) in tables.iter().enumerate() {
            let depth = match (&table.parent, k) {
                (None, 0) => 0,
                (Some(parent), k) if k > 0 => depths.get(parent.as_str()).map(|d| d + 1).ok_or_else(|| {
                    DataError::Invalid(format!(
                        "table {:?}: its parent {parent:?} does not come before it",
                        table.name
                    ))
                })?,
                _ => {
                    return Err(DataError::Invalid(format!(
                        "table {:?}: the root comes first and has no parent; every other table has one",
                        table.name
                    )))
                }
            };
            check("max_depth", self.limits.max_depth, depth)?;
            if depths.insert(&table.name, depth).is_some() {
                return Err(DataError::Invalid(format!("two tables named {:?}", table.name)));
            }
            columns += table.schema.fields().iter().filter(|f| !is_key(f)).count() as u64;
        }
        if tables.is_empty() {
            return Err(DataError::Invalid("a store has at least one table".into()));
        }
        check("max_columns", self.limits.max_columns, columns)?;
        self.tables = tables
            .into_iter()
            .map(|spec| Written {
                schema: Arc::new(spec.schema.clone()),
                placed: spec.schema.fields().iter().map(|_| Vec::new()).collect(),
                spec,
                rows: 0,
                chunk_rows: Vec::new(),
            })
            .collect();
        Ok(())
    }

    /// A value of the store's metadata (beside `format::META_*`).
    pub(crate) fn set_metadata(&mut self, key: &str, value: String) {
        self.metadata.insert(key.to_owned(), value);
    }

    /// The root's next chunk of rows, one array per column, with no statistics.
    ///
    /// # Errors
    /// As [`StoreWriter::push_table_chunk`].
    pub fn push_chunk(&mut self, columns: Vec<ArrayRef>) -> Result<(), DataError> {
        let none = vec![ColumnStats::default(); columns.len()];
        self.push_table_chunk(0, columns, none)
    }

    /// The root's next chunk of rows, one array per column, with each column's statistics.
    ///
    /// # Errors
    /// As [`StoreWriter::push_table_chunk`].
    pub fn push_chunk_with_stats(&mut self, columns: Vec<ArrayRef>, stats: Vec<ColumnStats>) -> Result<(), DataError> {
        self.push_table_chunk(0, columns, stats)
    }

    /// The next chunk of rows of the table `table` (its place in [`StoreWriter::begin_tables`]),
    /// one array per column, all of one length, with each column's statistics.
    ///
    /// # Errors
    /// No tables yet, or no such table; columns or statistics that do not fit its schema; an
    /// empty chunk; past `max_rows` (of the table) or `max_field_bytes`; the file cannot be
    /// written.
    pub fn push_table_chunk(
        &mut self,
        table: usize,
        columns: Vec<ArrayRef>,
        stats: Vec<ColumnStats>,
    ) -> Result<(), DataError> {
        if self.tables.is_empty() {
            return Err(DataError::Invalid("no tables: call begin first".into()));
        }
        let count = self.tables.len();
        let written = self
            .tables
            .get_mut(table)
            .ok_or_else(|| DataError::Invalid(format!("no table {table} of {count}")))?;
        let schema = written.schema.clone();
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
        check("max_rows", self.limits.max_rows, written.rows + u64::from(chunk_rows))?;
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
            .zip(stats.into_iter().zip(&mut written.placed))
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
        written.rows += u64::from(chunk_rows);
        written.chunk_rows.push(chunk_rows);
        Ok(())
    }

    /// Writes the footer and the trailer and syncs the file to disk: the file at `path` is
    /// whole.
    pub(crate) fn finish(mut self) -> Result<PathBuf, DataError> {
        if self.tables.is_empty() {
            return Err(DataError::Invalid("no tables: call begin first".into()));
        }
        let path = self.path.clone();
        let footer_at = self.at;
        // The tables' streams, placed after the catalog once its length is known.
        let mut streams = Vec::new();
        for table in &self.tables {
            let index = table.index()?;
            streams.push((
                encode_stream(&table.schema, None, ChunkCodec::None)?,
                encode_stream(index.schema_ref(), Some(&index), ChunkCodec::None)?,
            ));
        }
        let catalog_stream = {
            // Per table: its schema's and its index's offset and length.
            let (mut at, mut places) = (0u64, Vec::new());
            for (schema, index) in &streams {
                places.push([at, schema.len() as u64, at + schema.len() as u64, index.len() as u64]);
                at += (schema.len() + index.len()) as u64;
            }
            let names: StringArray = self.tables.iter().map(|t| Some(t.spec.name.as_str())).collect();
            let parents: StringArray = self.tables.iter().map(|t| t.spec.parent.as_deref()).collect();
            let column = |j: usize| -> ArrayRef {
                Arc::new(
                    places
                        .iter()
                        .map(|p| p.get(j).copied().unwrap_or(0))
                        .collect::<UInt64Array>(),
                )
            };
            let schema = Arc::new(format::catalog_schema().with_metadata(self.metadata.clone()));
            let batch = RecordBatch::try_new(
                schema.clone(),
                vec![
                    Arc::new(names),
                    Arc::new(parents),
                    Arc::new(self.tables.iter().map(|t| t.rows).collect::<UInt64Array>()),
                    column(0),
                    column(1),
                    column(2),
                    column(3),
                ],
            )?;
            encode_stream(&schema, Some(&batch), ChunkCodec::None)?
        };
        let tables_len: usize = streams.iter().map(|(s, i)| s.len() + i.len()).sum();
        let trailer = Trailer {
            footer_at,
            catalog_len: catalog_stream.len() as u64,
            tables_len: tables_len as u64,
        };
        self.out
            .write_all(&catalog_stream)
            .map_err(|e| DataError::io(&path, e))?;
        for (schema, index) in &streams {
            self.out.write_all(schema).map_err(|e| DataError::io(&path, e))?;
            self.out.write_all(index).map_err(|e| DataError::io(&path, e))?;
        }
        self.out
            .write_all(&trailer.encode())
            .map_err(|e| DataError::io(&path, e))?;
        let file = self
            .out
            .into_inner()
            .map_err(|e| DataError::io(&path, e.into_error()))?;
        file.sync_all().map_err(|e| DataError::io(&path, e))?;
        Ok(path)
    }
}

impl Written {
    /// The index batch: one row per chunk.
    fn index(&self) -> Result<RecordBatch, DataError> {
        let mut columns: Vec<ArrayRef> = vec![Arc::new(UInt32Array::from(self.chunk_rows.clone()))];
        for (field, placed) in self.schema.fields().iter().zip(&self.placed) {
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
        let options = arrow_array::RecordBatchOptions::new().with_row_count(Some(self.chunk_rows.len()));
        Ok(RecordBatch::try_new_with_options(
            Arc::new(index_schema(&self.schema)),
            columns,
            &options,
        )?)
    }
}

/// Whether `field` is a key column linking a child table to its parent.
pub(crate) fn is_key(field: &arrow_schema::Field) -> bool {
    matches!(
        field.metadata().get(format::FIELD_ROLE).map(String::as_str),
        Some("parent" | "item")
    )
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
