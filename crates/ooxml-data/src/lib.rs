//! The column store of data exports: each export (CSV or TSV, JSON arrays, NDJSON) is read
//! once into a cache file, which later calls open by its index and read a column chunk at a
//! time.
//!
//! Owns: the cache file's format ([`format`]: the column chunks Arrow-encoded and the index
//! over them), the content key an export's file is found by ([`ContentKey`]), the cache
//! directory with its atomic build and its wait-and-reuse across processes ([`CacheDir`]),
//! the writer an importer fills a store with ([`StoreWriter`]), an open store
//! ([`Store`]), the bounded cache of decoded chunks shared by a process's stores
//! ([`ChunkCache`]) and the limits a host sets on all of them ([`Limits`]).
//!
//! Must not: know OOXML (this crate has no dependency on the others, so it can be taken out
//! of the workspace whole), parse an export's text (the importer, a later step), or hold a
//! whole cache file in memory: an open reads its index, a query reads the chunks it names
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
mod io;
mod key;
mod limits;
mod store;
mod writer;

pub use cache::ChunkCache;
pub use dir::{Built, CacheDir, Origin};
pub use error::DataError;
pub use key::{ContentHasher, ContentKey};
pub use limits::Limits;
pub use store::Store;
pub use writer::{ColumnStats, StoreWriter};
