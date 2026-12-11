//! Why a store could not be built, opened or read.

use arrow_schema::ArrowError;
use std::fmt;
use std::path::PathBuf;

/// Where in an export: each part that is known. Lines and records count from 1; a record
/// is a data row (a CSV header is not one).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Location {
    /// The byte, from 0, in the export as read (after decompression).
    pub byte: Option<u64>,
    /// The line.
    pub line: Option<u64>,
    /// The record.
    pub record: Option<u64>,
    /// The column, from 1.
    pub column: Option<usize>,
    /// The column's name.
    pub name: Option<String>,
    /// The table's name, when not the root (`root.rules`).
    pub table: Option<String>,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        if let Some(line) = self.line {
            parts.push(format!("line {line}"));
        }
        if let Some(record) = self.record {
            parts.push(format!("record {record}"));
        }
        match (self.column, &self.name) {
            (Some(column), Some(name)) => parts.push(format!("column {column} ({name:?})")),
            (Some(column), None) => parts.push(format!("column {column}")),
            (None, Some(name)) => parts.push(format!("column {name:?}")),
            (None, None) => {}
        }
        if let Some(table) = &self.table {
            parts.push(format!("table {table:?}"));
        }
        if let Some(byte) = self.byte {
            parts.push(format!("byte {byte}"));
        }
        if parts.is_empty() {
            parts.push("the export".into());
        }
        f.write_str(&parts.join(", "))
    }
}

/// A column whose values are not all of the type it is read as ([`DataError::NotOfType`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unfit {
    /// The table, when not the root.
    pub table: Option<String>,
    /// The column.
    pub column: String,
    /// The first distinct values that are not of the type (at most 5).
    pub values: Vec<String>,
}

/// A column read as a type whose values read two ways that nothing in the export settles
/// ([`DataError::Unsettled`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsettled {
    /// The table, when not the root.
    pub table: Option<String>,
    /// The column.
    pub column: String,
    /// The reading to give it: `decimal` or `date_order`.
    pub field: &'static str,
    /// The values that field allows.
    pub allows: Vec<String>,
}

/// Why a store could not be built, opened or read (section 2.5: one typed error per crate).
#[derive(Debug, thiserror::Error)]
pub enum DataError {
    /// An export goes past a limit the host set: the limit's name (a [`crate::Limits`] field),
    /// its value and what was found. Nothing is cut silently: the export is refused.
    #[error("{limit} is {max}, and the export has {found}{}", at.as_ref().map(|at| format!(" at {at}")).unwrap_or_default())]
    Limit {
        /// The limit's name, as the host sets it.
        limit: &'static str,
        /// The limit.
        max: u64,
        /// What the export has (or, for `build_wait`, the milliseconds waited).
        found: u64,
        /// Where in the export, when the import found it there.
        at: Option<Box<Location>>,
    },
    /// An export that cannot be read as its format says: where, why, and what would read.
    #[error("{at}: {why}")]
    Malformed {
        /// Where.
        at: Box<Location>,
        /// What is wrong, and what would read.
        why: String,
    },
    /// An export's bytes that are not of its encoding (the one given, marked, or UTF-8 after
    /// UTF-8 characters): where, and the encoding to give.
    #[error("{at}: {why}")]
    Encoding {
        /// Where.
        at: Box<Location>,
        /// What is wrong, and what would read.
        why: String,
    },
    /// A column the import reads as a type has values that are not of it: the column (and
    /// its table, when not the root), the first distinct values, and why with the ways out.
    #[error("{at}: {why}")]
    NotOfType {
        /// Where the first is.
        at: Box<Location>,
        /// The column and its values.
        unfit: Box<Unfit>,
        /// What is wrong, and what would read.
        why: String,
    },
    /// A column read as a type whose values read two ways (decimal mark, date order) that
    /// nothing settles: the column and the reading to give it.
    #[error("{why}")]
    Unsettled {
        /// The column, and the reading that settles it.
        unsettled: Box<Unsettled>,
        /// What is wrong, and what would read.
        why: String,
    },
    /// The host cancelled the import ([`crate::CancelToken`]); nothing of it is kept.
    #[error("the import was cancelled at {at}")]
    Cancelled {
        /// How far it had read.
        at: Box<Location>,
    },
    /// The writer was used out of order or given columns that do not fit its schema.
    #[error("{0}")]
    Invalid(String),
    /// A cache file that is not a store of this format, or is damaged.
    #[error("{path}: not a store of format {version}: {why}", version = crate::format::FORMAT_VERSION)]
    Corrupt {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        why: String,
    },
    /// Reading or writing a file failed.
    #[error("{path}: {source}")]
    Io {
        /// The file or directory.
        path: PathBuf,
        /// The failure.
        source: std::io::Error,
    },
    /// Arrow could not encode or decode a column chunk.
    #[error("arrow: {0}")]
    Arrow(#[from] ArrowError),
}

impl DataError {
    /// The I/O failure `source` on `path`.
    pub(crate) fn io(path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }

    /// The export is malformed at `at`: `why`.
    pub(crate) fn malformed(at: Location, why: impl Into<String>) -> Self {
        Self::Malformed {
            at: Box::new(at),
            why: why.into(),
        }
    }

    /// The file at `path` is damaged: `why`.
    pub(crate) fn corrupt(path: &std::path::Path, why: impl Into<String>) -> Self {
        Self::Corrupt {
            path: path.to_path_buf(),
            why: why.into(),
        }
    }
}
