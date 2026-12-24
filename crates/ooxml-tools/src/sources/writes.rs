//! Owns: how a tool that writes a source's rows into text itself (`ppt_tiles`) gets one of
//! their values as a reference (`{{d:...}}`) to it writes it ([`WritesValues`]).
//!
//! Must not: write a value: the session does, by its references' own rule.

use super::{SourceMerge, SourceRows};
use crate::{GivenCall, ToolError};
use ooxml_numfmt::Locale;
use serde_json::{Map, Value};

/// One value of a source to write: its place in `rows` and the number format or date pattern
/// asked for (`0.0`, `d mmmm yyyy`).
#[derive(Clone, Copy)]
pub struct ValueAt<'a> {
    /// The rows it is among.
    pub rows: &'a SourceRows,
    /// Its row in them, from 0.
    pub row: usize,
    /// Its column, from 0.
    pub column: usize,
    /// Its format.
    pub format: Option<&'a str>,
    /// The argument that asks for it, for a refusal.
    pub field: &'a str,
}

/// A value's text, and the record a shape or a paragraph keeps of it.
pub type ValueWritten = (String, Map<String, Value>);

/// Values written as a reference writes them, whatever the source's format: the session's.
pub trait WritesValues: SourceMerge {
    /// The value's text and the record a document keeps of it, which names it by its row's
    /// position in the whole source (`d:sales/#12/total` also of `d:sales/#10:#20`); `None`
    /// for a blank.
    ///
    /// # Errors
    /// As a reference to it is refused (a format on the wrong kind of value; a value no text
    /// takes), never with the value.
    fn written(
        &self,
        value: ValueAt<'_>,
        locale: &Locale,
        retry: &dyn GivenCall,
    ) -> Result<Option<ValueWritten>, ToolError>;
}
