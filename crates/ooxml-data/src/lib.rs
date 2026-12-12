//! The column store of data exports: each export (CSV or TSV, JSON arrays, NDJSON) is read
//! once into a cache file, which later calls open by its index and read a column chunk at a
//! time.
//!
//! Owns: the cache file's format ([`format`]: the column chunks Arrow-encoded and the index
//! over them), the content key an export's file is found by ([`ContentKey`]), an application's key
//! of a registered file and the stores built from it ([`SourceKey`]), the cache
//! directory with its atomic build and its wait-and-reuse across processes ([`CacheDir`]),
//! the writer an importer fills a store with ([`StoreWriter`]), the importers of CSV, TSV,
//! JSON arrays and NDJSON, plain or zstd-compressed ([`Import`], [`CacheDir::import_path`],
//! [`CacheDir::import_reader`]; nested JSON arrays as linked child tables, and JSON inside a
//! CSV's cells expanded the same way), an open store
//! and its tables ([`Store`], [`Table`]), the queries of a store's tables ([`query`]: a filter
//! sorted and paged, distinct values, a profile, a search across every table), the bounded cache of decoded chunks shared by a process's stores
//! ([`ChunkCache`]) and the limits a host sets on all of them ([`Limits`]).
//!
//! Must not: know OOXML parts or XML (no OOXML parts or XML dependency; its one workspace
//! dependency is ooxml-numfmt's `Locale`, the host's default reading of numbers and dates,
//! so it is extractable together with ooxml-numfmt (base, thiserror)), hold a whole export in memory (an import streams it, a chunk at
//! a time), or hold a whole cache file in memory: an open reads its index, a query reads the chunks it names
//! with positional reads, and many threads read one file at once without a lock.
//!
//! # The cache file is not an Arrow file
//!
//! A cache file holds Arrow IPC streams, one per column chunk, behind an index of its own
//! ([`format`]). It is not a `.arrow` (Arrow IPC file format) file and no other tool reads
//! it. Its one compatibility promise is its magic and its format version
//! ([`format::FORMAT_VERSION`]): a file of another version is never read, and the version is
//! part of the file's name, so a new version builds its own files beside the old ones.
//!
//! # Column chunks are uncompressed by default
//!
//! [`ChunkCodec`] says why, with the measurements: the OS page cache is the chunk cache's
//! second tier, and decoding LZ4 or zstd on every miss would cost more than it saves.
//! A host short of disk writes LZ4 ([`CacheDir::with_chunk_codec`]); every store reads
//! either.
//!
//! # The cache directory must be on a local disk
//!
//! Builds of one export wait for each other with advisory file locks (`flock` on Linux and
//! macOS, `LockFileEx` on Windows). Network file systems (NFS, SMB) may not honour them, and
//! two hosts sharing one directory over the network could then build one export at once. The
//! rename that publishes a file is still atomic there, so a reader never sees half a file,
//! but the host should give each machine a directory on its own disk.
#![forbid(unsafe_code)]

mod cache;
mod dir;
mod error;
pub mod format;
mod import;
mod io;
mod key;
mod limits;
pub mod locales;
mod naming;
pub mod query;
mod source;
mod store;
mod watch;
mod writer;

pub use cache::ChunkCache;
pub use dir::{Built, CacheDir, Origin};
pub use error::{DataError, Location, Unfit, Unsettled};
pub use format::ChunkCodec;
pub use import::{
    Ambiguity, ColumnRead, ColumnReading, DateOrder, Delimiter, DelimiterBy, EncodingBy, Format, Import, ImportReport,
    Imported, ReadAs, ReadBy, TextBecause, TextEncoding, Unread,
};
pub use key::{ContentHasher, ContentKey};
pub use limits::Limits;
pub use naming::TableName;
pub use source::{SourceKey, SourceManifest};
pub use store::{Store, Table};
pub use watch::{CancelToken, ImportPhase, ImportProgress, ImportWatch};
pub use writer::{ColumnStats, StoreWriter, TableSpec};
