//! Owns: Word's format on a host ([`HostBuilder::word`]).
//!
//! Must not: hold what the rest of the host reads, which knows a format as a
//! [`Format`](ooxml_session::Format) only.

use crate::HostBuilder;
use ooxml_session::DocKind;
use ooxml_session_word::WordFormat;
use std::sync::Arc;

impl HostBuilder {
    /// Word's format, next. Its `assets` is set at [`HostBuilder::build`] ([`HostBuilder::asset_kinds`]).
    #[must_use]
    pub fn word(self, mut format: WordFormat) -> HostBuilder {
        self.format_with(move |plan| {
            format.assets = plan.offers_assets(DocKind::Docx);
            Arc::new(format)
        })
    }
}
