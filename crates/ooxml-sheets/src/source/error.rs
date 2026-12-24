//! Owns: why a workbook source is refused ([`SourceError`]), as xlsx-agent 0.1 refused it
//! (its `NameNotFound` and `RegionError`, with their codes, messages and options). A saved
//! value Excel would not keep is served, never refused (`stale-saved-values-served-2026-12-12`).
//!
//! Must not: choose a tool error's shape: the session maps each kind to one.

/// What kind of refusal, as the session maps it to a tool error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceErrorKind {
    /// Nothing has the name (0.1's `NameNotFound`): a `table`, `column` or `key`.
    NotFound {
        /// What was looked for.
        what: &'static str,
    },
    /// A region the workbook cannot give (0.1's `RegionError`), by its code
    /// (`ambiguous_name`, `scoped_name`, `position_out_of_range`, `no_key_column`,
    /// `duplicate_key`, `not_rows`, `too_many_cells`).
    Region(&'static str),
    /// A sheet that holds no cells (a chart sheet, a dialog sheet), named where cells are
    /// read: refused, as 0.1's read tools refused it.
    NoCells,
    /// The workbook's parts cannot be read (the message says why).
    Unreadable,
    /// The caller cancelled the read, or it ran past its deadline.
    Stopped,
}

/// A refused source: its kind, message, the address it names and what would work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceError {
    /// What kind of refusal.
    pub kind: SourceErrorKind,
    /// 0.1's message (a new refusal's own); never a cell's content.
    pub message: String,
    /// What would work: names, addresses or positions.
    pub valid_options: Vec<String>,
    /// Why, where the code has reasons (`header_unclear`: `merged_header`, `rows_above`,
    /// `multi_row_header`, `header_not_text`).
    pub reason: Option<&'static str>,
}

impl SourceError {
    /// Nothing has the name (0.1's `NameNotFound`): a `table`, `column` or `key`.
    #[must_use]
    pub fn not_found(what: &'static str, message: String, valid_options: Vec<String>) -> SourceError {
        SourceError {
            kind: SourceErrorKind::NotFound { what },
            message,
            valid_options,
            reason: None,
        }
    }

    pub(crate) fn unreadable(message: String) -> SourceError {
        SourceError {
            kind: SourceErrorKind::Unreadable,
            message,
            valid_options: Vec::new(),
            reason: None,
        }
    }

    /// A region (or dataset) that cannot give what is asked (0.1's `RegionError`), by its code.
    #[must_use]
    pub fn region(code: &'static str, message: String, valid_options: Vec<String>) -> SourceError {
        SourceError {
            kind: SourceErrorKind::Region(code),
            message,
            valid_options,
            reason: None,
        }
    }
}

impl SourceError {
    /// `self`, with why.
    #[must_use]
    pub(crate) fn because(mut self, reason: &'static str) -> SourceError {
        self.reason = Some(reason);
        self
    }
}

impl From<crate::SheetsError> for SourceError {
    fn from(error: crate::SheetsError) -> SourceError {
        SourceError {
            kind: SourceErrorKind::Unreadable,
            message: error.to_string(),
            valid_options: Vec::new(),
            reason: None,
        }
    }
}

impl From<crate::calculated::CalculateError> for SourceError {
    fn from(error: crate::calculated::CalculateError) -> SourceError {
        match error {
            crate::calculated::CalculateError::Sheets(error) => SourceError::from(error),
            crate::calculated::CalculateError::Stopped(_) => SourceError {
                kind: SourceErrorKind::Stopped,
                message: "stopped before it finished (the call was cancelled or ran past its deadline)".to_owned(),
                valid_options: Vec::new(),
                reason: None,
            },
        }
    }
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SourceError {}
