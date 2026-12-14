//! The limits a host sets on its exports and their stores.

use std::time::Duration;

/// The limits a host sets on its exports and their stores. Each is named, by its field's
/// name, in the refusal of an export that goes past it ([`crate::DataError::Limit`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The bytes of an export, as read (after decompression).
    pub max_export_bytes: u64,
    /// The rows of each table of an export (an export of JSON arrays has a table per
    /// array path: [`crate::Table`]).
    pub max_rows: u64,
    /// The columns of an export: of all its tables together, not counting the key
    /// columns that link a child table to its parent (`#parent`, `#item`).
    pub max_columns: u64,
    /// The tables of an export, its root included: one per JSON array path.
    pub max_tables: u64,
    /// How deep an export's JSON arrays nest: the root table is 0, a table of its
    /// arrays 1, a table of arrays inside their items 2, ...
    pub max_depth: u64,
    /// The bytes of one field (a CSV field, a JSON value): a field past it is refused with
    /// its whole length, its record and its column. Read whole up to it, so an application
    /// raises or lowers it (its host's `max_field_bytes` setting).
    pub max_field_bytes: u64,
    /// The bytes of one record (a CSV line, a JSON array item or NDJSON line), which is held
    /// whole while it is read; never less than `max_field_bytes` ([`Limits::record_bytes`]).
    pub max_record_bytes: u64,
    /// How long a call waits for another process building the same export.
    pub build_wait: Duration,
    /// The bytes of decoded chunks a [`crate::ChunkCache`] keeps.
    pub cache_bytes: u64,
}

impl Default for Limits {
    /// 1 GiB exports of up to 10 million rows per table and 1,000 columns, 64 tables
    /// nested at most 8 deep, fields of up to 2 MiB (as DuckDB's CSV reader; the user's
    /// ruling 2026-12-14) in records of up to 32 MiB, two minutes' wait and a 256 MiB cache.
    fn default() -> Self {
        Self {
            max_export_bytes: 1 << 30,
            max_rows: 10_000_000,
            max_columns: 1_000,
            max_tables: 64,
            max_depth: 8,
            max_field_bytes: 2 << 20,
            max_record_bytes: 32 << 20,
            build_wait: Duration::from_secs(120),
            cache_bytes: 256 << 20,
        }
    }
}

impl Limits {
    /// The bytes a record may have: `max_record_bytes`, or `max_field_bytes` where that is
    /// more, so a field within its own limit is never refused as a record.
    #[must_use]
    pub fn record_bytes(&self) -> u64 {
        self.max_record_bytes.max(self.max_field_bytes)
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
