//! Owns: the workbook format on a host ([`HostBuilder::workbook`]).
//!
//! Must not: hold what the rest of the host reads, which knows a format as a
//! [`Format`](ooxml_session::Format) only.

use crate::HostBuilder;
use ooxml_session_sheets::SheetsFormat;
use std::sync::Arc;

impl HostBuilder {
    /// The workbook format, next.
    #[must_use]
    pub fn workbook(self, format: SheetsFormat) -> HostBuilder {
        self.format(Arc::new(format))
    }
}
