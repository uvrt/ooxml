//! The cache file's format, version [`FORMAT_VERSION`].
//!
//! ```text
//! header   MAGIC (8 bytes), FORMAT_VERSION (u32 LE), 4 zero bytes
//! chunks   for each row chunk, for each column: one Arrow IPC stream -- a schema of that
//!          one field, the chunk's own dictionary when the column is dictionary-encoded,
//!          one record batch, the end-of-stream marker -- padded with zeros to 8 bytes
//!          (the chunks of all of a store's tables, in the order they were written)
//! footer   the catalog: an Arrow IPC stream (catalog_schema) of one row per table -- its
//!          name, its parent's name (null for the root), its rows, and where its two
//!          streams below are -- with the store's metadata (META_*); then, per table, an
//!          Arrow IPC stream of its data schema alone (no batch) and one of its index
//!          (index_schema): one row per chunk, its rows and, per column k, where its stream
//!          is (`k.offset`, `k.length`) and its statistics (`k.blanks`, `k.distinct`,
//!          `k.min`, `k.max`, null where not known; `min` and `max` typed as the column's
//!          values)
//! trailer  the footer's offset, the catalog stream's length, the length of the tables'
//!          streams after it (u64 LE each), FORMAT_VERSION (u32 LE), 4 zero bytes, MAGIC
//! ```
//!
//! A store has one or more tables: the root ([`ROOT`]) and, for an export with JSON
//! arrays, a table per array path, each named by its path from the root
//! (`root.rules`, `root.rules.ports`) and linked to its parent by its key columns
//! ([`PARENT`], [`ITEM`]). A table's chunks have one row boundary across its columns.
//!
//! Each column chunk is addressable on its own, so a query reads exactly the chunks it
//! names, and each carries its own dictionary, so no chunk read needs another. An open
//! reads the trailer and the footer only. All integers are little-endian.
//!
//! Version 2 (step 3) added the catalog and the tables; a version 1 file is never read
//! (its export is imported again, beside it, under the version 2 key).

use crate::DataError;
use arrow_array::RecordBatch;
use arrow_buffer::Buffer;
use arrow_ipc::reader::StreamDecoder;
use arrow_ipc::writer::StreamWriter;
use arrow_schema::{DataType, Field, Schema, SchemaRef};
use std::path::Path;

/// The first and last 8 bytes of every cache file.
pub const MAGIC: [u8; 8] = *b"OOXDATA\x01";
/// The format version: a file of another version is never read.
pub const FORMAT_VERSION: u32 = 2;
/// The header's length.
pub const HEADER_LEN: u64 = 16;
/// The trailer's length.
pub const TRAILER_LEN: u64 = 40;
/// The rows of a chunk an importer writes (the last chunk may have fewer).
pub const CHUNK_ROWS: usize = 65_536;
/// The index's fields per data column.
pub const INDEX_FIELDS_PER_COLUMN: usize = 6;

/// Metadata key: the format version.
pub const META_FORMAT: &str = "ooxml-data.format";
/// Metadata key: the export's content hash, in hex.
pub const META_KEY: &str = "ooxml-data.key";
/// Metadata key: what kind of export the store was read from (`csv`, `ndjson`, ...).
pub const META_SOURCE: &str = "ooxml-data.source";
/// The root table's name.
pub const ROOT: &str = "root";
/// A child table's key column: the row of its parent table (from 0) its row belongs to.
pub const PARENT: &str = "#parent";
/// A child table's key column: the row's position in its array (from 0).
pub const ITEM: &str = "#item";
/// The suffix of a parent table's count column of an array path (`rules#items`): the
/// array's items, 0 for an empty array, blank where the array is missing or null.
pub const ITEMS_SUFFIX: &str = "#items";
/// A field's metadata key: the role of a column the importer makes (`parent`, `item`
/// or `count`); absent on a column of the export's values.
pub const FIELD_ROLE: &str = "ooxml-data.role";

/// The header: MAGIC, the version, padding.
#[must_use]
pub fn header() -> [u8; HEADER_LEN as usize] {
    let mut out = [0u8; HEADER_LEN as usize];
    let (magic, rest) = out.split_at_mut(8);
    magic.copy_from_slice(&MAGIC);
    if let Some(version) = rest.get_mut(..4) {
        version.copy_from_slice(&FORMAT_VERSION.to_le_bytes());
    }
    out
}

/// Where the footer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trailer {
    /// The footer's offset: the catalog stream's.
    pub footer_at: u64,
    /// The catalog stream's length.
    pub catalog_len: u64,
    /// The length of the tables' schema and index streams, after the catalog.
    pub tables_len: u64,
}

impl Trailer {
    /// The trailer's bytes.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(TRAILER_LEN as usize);
        out.extend_from_slice(&self.footer_at.to_le_bytes());
        out.extend_from_slice(&self.catalog_len.to_le_bytes());
        out.extend_from_slice(&self.tables_len.to_le_bytes());
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&MAGIC);
        out
    }

    /// The trailer of a file `file_len` bytes long, from its last [`TRAILER_LEN`] bytes.
    ///
    /// # Errors
    /// Not this format's trailer, or one pointing outside the file.
    pub fn decode(bytes: &[u8; TRAILER_LEN as usize], file_len: u64, path: &Path) -> Result<Self, DataError> {
        let word = |at: usize| -> u64 {
            let mut le = [0u8; 8];
            if let Some(src) = bytes.get(at..at + 8) {
                le.copy_from_slice(src);
            }
            u64::from_le_bytes(le)
        };
        if bytes.get(32..) != Some(&MAGIC[..]) {
            return Err(DataError::corrupt(path, "no magic at its end"));
        }
        let version = word(24) & 0xffff_ffff;
        if version != u64::from(FORMAT_VERSION) {
            return Err(DataError::corrupt(path, format!("format version {version}")));
        }
        let trailer = Self {
            footer_at: word(0),
            catalog_len: word(8),
            tables_len: word(16),
        };
        let end = trailer
            .footer_at
            .checked_add(trailer.catalog_len)
            .and_then(|at| at.checked_add(trailer.tables_len))
            .and_then(|at| at.checked_add(TRAILER_LEN));
        if trailer.footer_at < HEADER_LEN || end != Some(file_len) {
            return Err(DataError::corrupt(path, "its trailer does not fit the file"));
        }
        Ok(trailer)
    }
}

/// The type a column's statistics are kept in: its values' type (a dictionary's values).
#[must_use]
pub fn stat_type(data_type: &DataType) -> DataType {
    match data_type {
        DataType::Dictionary(_, values) => values.as_ref().clone(),
        other => other.clone(),
    }
}

/// The catalog's schema: one row per table, its streams' places counted from the end of
/// the catalog stream.
#[must_use]
pub fn catalog_schema() -> Schema {
    let place = |name: &str| Field::new(name, DataType::UInt64, false);
    Schema::new(vec![
        Field::new("name", DataType::Utf8, false),
        Field::new("parent", DataType::Utf8, true),
        place("rows"),
        place("schema_at"),
        place("schema_len"),
        place("index_at"),
        place("index_len"),
    ])
}

/// The index's schema for a table of the data schema `data`.
#[must_use]
pub fn index_schema(data: &Schema) -> Schema {
    let mut fields = Vec::with_capacity(1 + INDEX_FIELDS_PER_COLUMN * data.fields().len());
    fields.push(Field::new("rows", DataType::UInt32, false));
    for (k, field) in data.fields().iter().enumerate() {
        let stat = stat_type(field.data_type());
        fields.push(Field::new(format!("{k}.offset"), DataType::UInt64, false));
        fields.push(Field::new(format!("{k}.length"), DataType::UInt64, false));
        fields.push(Field::new(format!("{k}.blanks"), DataType::UInt32, true));
        fields.push(Field::new(format!("{k}.distinct"), DataType::UInt32, true));
        fields.push(Field::new(format!("{k}.min"), stat.clone(), true));
        fields.push(Field::new(format!("{k}.max"), stat, true));
    }
    Schema::new(fields)
}

/// How a store's column chunks are written. A reader reads either: the codec is in each
/// IPC message, so it is not part of the format's version. The footer is never compressed.
///
/// Uncompressed is the default. Measured on the made-up 1M x 12 store (lane ph5-data,
/// 2026-12-10): 153 MB uncompressed and a 1M-row float column decoded in 1 ms; LZ4 61 MB
/// (2.5x) and 9-12 ms; zstd (C, not taken) 36 MB (4.2x) and 17-27 ms. The OS page cache
/// is the second tier of the chunk cache: it holds the file outside the process's resident
/// memory, shared by every process, and a miss there costs less than decoding a compressed
/// tier would, so there is no compressed tier. LZ4 is for a host short of disk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChunkCodec {
    /// Uncompressed.
    #[default]
    None,
    /// Arrow IPC's LZ4 frame compression of each buffer (pure-Rust `lz4_flex`, its safe
    /// encoder and decoder).
    Lz4,
}

/// `batch` (none: the schema alone) as an Arrow IPC stream of `schema`, its buffers
/// compressed by `codec`, padded to 8 bytes.
///
/// # Errors
/// Arrow cannot encode it.
pub fn encode_stream(schema: &Schema, batch: Option<&RecordBatch>, codec: ChunkCodec) -> Result<Vec<u8>, DataError> {
    let mut out = Vec::new();
    write_stream(&mut out, schema, batch, codec)?;
    Ok(out)
}

/// As [`encode_stream`], written to `out` as it is encoded, with no copy of the stream
/// held: its length.
///
/// # Errors
/// Arrow cannot encode it, or `out` cannot be written.
pub(crate) fn write_stream(
    out: &mut dyn std::io::Write,
    schema: &Schema,
    batch: Option<&RecordBatch>,
    codec: ChunkCodec,
) -> Result<u64, DataError> {
    let compression = match codec {
        ChunkCodec::None => None,
        ChunkCodec::Lz4 => Some(arrow_ipc::CompressionType::LZ4_FRAME),
    };
    let options = arrow_ipc::writer::IpcWriteOptions::default().try_with_compression(compression)?;
    let mut counted = Counted { out, bytes: 0 };
    let mut writer = StreamWriter::try_new_with_options(&mut counted, schema, options)?;
    if let Some(batch) = batch {
        writer.write(batch)?;
    }
    writer.finish()?;
    drop(writer);
    let pad = counted.bytes.next_multiple_of(8) - counted.bytes;
    let zeros = [0u8; 8];
    let pad = zeros.get(..usize::try_from(pad).unwrap_or(0)).unwrap_or_default();
    std::io::Write::write_all(&mut counted, pad).map_err(|e| DataError::io(Path::new("the store"), e))?;
    Ok(counted.bytes)
}

/// A writer that counts the bytes written through it.
struct Counted<'a> {
    out: &'a mut dyn std::io::Write,
    bytes: u64,
}

impl std::io::Write for Counted<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.out.write(buf)?;
        self.bytes += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

/// The schema and the one batch (if any) of an Arrow IPC stream written by
/// [`encode_stream`]: decoded without copying `bytes` again.
///
/// # Errors
/// Not one such stream: why.
pub fn decode_stream(bytes: Vec<u8>) -> Result<(SchemaRef, Option<RecordBatch>), String> {
    let mut buffer = Buffer::from_vec(bytes);
    let mut decoder = StreamDecoder::new();
    let mut batch = None;
    while !buffer.is_empty() {
        let before = buffer.len();
        if let Some(found) = decoder.decode(&mut buffer).map_err(|e| e.to_string())? {
            if batch.replace(found).is_some() {
                return Err("more than one batch".into());
            }
        }
        if buffer.len() == before {
            break;
        }
    }
    // What is left after the end-of-stream marker is the padding.
    if buffer.iter().any(|&b| b != 0) {
        return Err("bytes after the stream's end".into());
    }
    decoder.finish().map_err(|e| e.to_string())?;
    let schema = decoder.schema().ok_or("no schema")?;
    Ok((schema, batch))
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow_array::{ArrayRef, Int64Array};
    use std::sync::Arc;

    #[test]
    fn a_trailer_reads_back() {
        let trailer = Trailer {
            footer_at: 1000,
            catalog_len: 200,
            tables_len: 300,
        };
        let bytes: [u8; 40] = trailer.encode().try_into().unwrap();
        assert_eq!(Trailer::decode(&bytes, 1540, Path::new("x")).unwrap(), trailer);
        assert!(Trailer::decode(&bytes, 1541, Path::new("x")).is_err());
        let mut other = bytes;
        other[24] = 1;
        let err = Trailer::decode(&other, 1540, Path::new("x")).unwrap_err().to_string();
        assert!(err.contains("format version 1"), "{err}");
    }

    #[test]
    fn a_stream_reads_back_padded() {
        let schema = Schema::new(vec![Field::new("n", DataType::Int64, false)]);
        let column: ArrayRef = Arc::new(Int64Array::from(vec![1, 2, 3]));
        let batch = RecordBatch::try_new(Arc::new(schema.clone()), vec![column]).unwrap();
        let bytes = encode_stream(&schema, Some(&batch), ChunkCodec::None).unwrap();
        assert_eq!(bytes.len() % 8, 0);
        let (back_schema, back) = decode_stream(bytes).unwrap();
        assert_eq!(back_schema.as_ref(), &schema);
        assert_eq!(back.unwrap(), batch);
        let (_, none) = decode_stream(encode_stream(&schema, None, ChunkCodec::None).unwrap()).unwrap();
        assert!(none.is_none());
    }

    #[test]
    fn a_dictionarys_statistics_are_typed_as_its_values() {
        let dict = DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8));
        let index = index_schema(&Schema::new(vec![Field::new("t", dict, true)]));
        assert_eq!(index.fields().len(), 1 + INDEX_FIELDS_PER_COLUMN);
        assert_eq!(index.field_with_name("0.min").unwrap().data_type(), &DataType::Utf8);
    }
}
