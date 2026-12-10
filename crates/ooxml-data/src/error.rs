//! Why a store could not be built, opened or read.

use arrow_schema::ArrowError;
use std::path::PathBuf;

/// Why a store could not be built, opened or read (section 2.5: one typed error per crate).
#[derive(Debug, thiserror::Error)]
pub enum DataError {
    /// An export goes past a limit the host set: the limit's name (a [`crate::Limits`] field),
    /// its value and what was found. Nothing is cut silently: the export is refused.
    #[error("{limit} is {max}, and the export has {found}")]
    Limit {
        /// The limit's name, as the host sets it.
        limit: &'static str,
        /// The limit.
        max: u64,
        /// What the export has (or, for `build_wait`, the milliseconds waited).
        found: u64,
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

    /// The file at `path` is damaged: `why`.
    pub(crate) fn corrupt(path: &std::path::Path, why: impl Into<String>) -> Self {
        Self::Corrupt {
            path: path.to_path_buf(),
            why: why.into(),
        }
    }
}
