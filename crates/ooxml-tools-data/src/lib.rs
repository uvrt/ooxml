//! The data tools (data toolset step 5): CSV, TSV, JSON and NDJSON exports -- alone, or many
//! in a zip among other documents -- queried by name, without loading them into a workbook.
//!
//! Owns: a session's exports ([`DataSession`]): the files a host registers by name
//! ([`DataSession::register`]); the tools' definitions ([`args`], [`DataSession::specs`]) and
//! their handlers ([`DataSession::run`]): `data_open`, `data_query` (which also reads rows by
//! position), `data_profile`, `data_distinct`, `data_search`, `data_group`, `data_join` and
//! `data_close`; reading a registered zip's members as streams
//! (`archive`); and how replies are written within their budget (`reply`).
//!
//! # How files arrive
//!
//! The model never carries bytes or paths. The host's code registers a file or a zip under a
//! name; the tools name what is registered (`orders.csv`), or a zip's member
//! (`q3.zip/exports/orders.csv`). `data_open` reads one as the call says (its decimal mark,
//! date order, column types: part of the store's content key); any other tool opens an
//! export with the defaults when it is not open, and says so. The cache directory, the
//! limits and the user's locale are the host's settings ([`DataSettings`]), never a tool's
//! argument. A reply's `from.file` is the registered name or `<zip>/<member>`, never a host
//! path.
//!
//! # An export is not a dataset
//!
//! A dataset (`ooxml_tools::datasets`, `d:<id>`) is a small table a call derived and the
//! session keeps, immutable, its values each with their sources, stale when its source
//! document changes. An export is a registered file read into a store on disk, found by its
//! content (`key`: the BLAKE3 hash of its recipe and bytes, never the file's SHA-256, which
//! a kept dataset's provenance gives as `registered_key` when the application registered the
//! file with one): it never goes stale (a name registered again is a new export), and holds
//! up to millions of rows, read a page at a time. The two share the words where the meaning
//! is the same -- `from` (where it came from), `columns`, `types`, `rows` (a count) -- and
//! nothing else. Column types are the store's (`int`, `float`, `date`, `timestamp`, `time`,
//! `text`, `bool`), not a dataset's type labels.
//!
//! # A zip is read where it lies
//!
//! A registered zip's directory is read from its file, and each data member streamed from
//! it -- inflated as it is read, never whole, refused past its stated size, its CRC-32
//! checked at the end. Neither the zip nor a member is held in memory: a reader's buffer is.
//!
//! A host offers these tools through its `data` family (`ooxml-host`), which registers the
//! application's files and lists the session's exports ([`DataSession::exports`]).
//!
//! Must not: hold a lock while an export is read or a query runs; or cut a reply silently
//! (each page says what it left out, with the total and the next cursor).
#![forbid(unsafe_code)]

mod archive;
pub mod args;
mod reply;
mod session;
mod tools;

pub use ooxml_data::locales;
pub use ooxml_data::SourceKey;
pub use session::{DataLimits, DataSession, DataSettings, ExportBrief, RegisterOptions};
pub use tools::TOOLS;
