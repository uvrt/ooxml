//! The limits a host sets on its exports and their stores.

use std::time::Duration;

/// The limits a host sets on its exports and their stores. Each is named, by its field's
/// name, in the refusal of an export that goes past it ([`crate::DataError::Limit`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The bytes of an export, as read (after decompression).
    pub max_export_bytes: u64,
    /// The rows of an export.
    pub max_rows: u64,
    /// The columns of an export.
    pub max_columns: u64,
    /// The bytes of one text field.
    pub max_field_bytes: u64,
    /// How long a call waits for another process building the same export.
    pub build_wait: Duration,
    /// The bytes of decoded chunks a [`crate::ChunkCache`] keeps.
    pub cache_bytes: u64,
}

impl Default for Limits {
    /// 1 GiB exports of up to 10 million rows and 1,000 columns, fields of up to 32 KiB
    /// (an Excel cell holds 32,767 characters), two minutes' wait and a 256 MiB cache.
    fn default() -> Self {
        Self {
            max_export_bytes: 1 << 30,
            max_rows: 10_000_000,
            max_columns: 1_000,
            max_field_bytes: 32 << 10,
            build_wait: Duration::from_secs(120),
            cache_bytes: 256 << 20,
        }
    }
}

/// `found` checked against `limit`, named `name`.
pub(crate) fn check(name: &'static str, max: u64, found: u64) -> Result<(), crate::DataError> {
    if found > max {
        return Err(crate::DataError::Limit {
            limit: name,
            max,
            found,
            at: None,
        });
    }
    Ok(())
}
