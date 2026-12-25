//! Owns: a workbook's paged bulk read (round 69, PR3: `read_rows`, [`SheetsRows`]): the
//! version read held, every page read from it as `xlsx_read` reads its target
//! ([`ooxml_tools_sheets::rows_page`]), a page at a time, each when it is asked for, all at the
//! moment it began.
//!
//! Must not: change the workbook, or read another version than the one it holds.

use crate::book::Book;
use ooxml_base::Cancel;
use ooxml_fonts::OfficeTables;
use ooxml_session::AnyVersion;
use ooxml_sheets::calculated::{Seen, Versions};
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::clean::{unmatched_warning, UNMATCHED};
use ooxml_tools::rows::{Counted, RowsAsk, RowsPage, RowsReader};
use ooxml_tools::{ArgPath, ToolArgs, ToolError};
use ooxml_tools_sheets::args::XlsxRead;
use ooxml_tools_sheets::BookCall;
use std::sync::Arc;

/// Where a bulk read's internal errors say they came from.
const WHERE: &str = "session-sheets:rows";

/// Any of these ends the read.
struct Stops(Vec<Arc<dyn Cancel>>);

impl Cancel for Stops {
    fn is_cancelled(&self) -> bool {
        self.0.iter().any(|stop| stop.is_cancelled())
    }
}

/// A bulk read of one version of a workbook.
pub(crate) struct SheetsRows {
    at: AnyVersion,
    args: XlsxRead,
    ask: RowsAsk,
    settings: ReadSettings,
    office: Arc<OfficeTables>,
    /// What the workbook's versions keep of their calculations.
    versions: Arc<Versions>,
    /// What ends the read of a page.
    stops: Stops,
    /// The next page's first row; `None` after the last page.
    next: Option<usize>,
    /// The cells read so far whose value a declared column's rule changed, and of those the
    /// ones holding an extract's label but no value.
    cleaned: Counted,
    unmatched: Counted,
}

impl SheetsRows {
    /// The read `ask` asks of the version `at`.
    ///
    /// # Errors
    /// Arguments that are not `xlsx_read`'s (the host admits them first: an internal error).
    pub(crate) fn new(
        at: AnyVersion,
        ask: RowsAsk,
        settings: ReadSettings,
        (office, versions): (Arc<OfficeTables>, Arc<Versions>),
    ) -> Result<SheetsRows, ToolError> {
        let args = XlsxRead::from_taken(&ask.arguments, None, ArgPath::ROOT)
            .map_err(|e| ToolError::internal(format!("a bulk read's arguments: {e:?}"), WHERE))?;
        let stops = Stops(vec![Arc::clone(&ask.cancel)]);
        Ok(SheetsRows {
            at,
            args,
            settings: ReadSettings {
                now: ask.now,
                ..settings
            },
            ask,
            office,
            versions,
            stops,
            next: Some(0),
            cleaned: Counted::default(),
            unmatched: Counted::default(),
        })
    }

    fn read(&self, first: usize) -> Result<(RowsPage, Option<usize>), ToolError> {
        let book = self
            .at
            .snapshot::<Book>()
            .map(|s| s.doc())
            .ok_or_else(|| ToolError::internal("not a workbook's version", WHERE))?;
        let read = book.read().map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        let call = BookCall {
            book: read.workbook(),
            regions: read.regions(),
            sources: read.sources(),
            versions: &self.versions,
            cancel: &self.stops,
            settings: &self.settings,
            seen: &Seen::default(),
            limits: &self.ask.limits,
            noted: book.noted(),
            doc: &self.ask.doc,
            version: self.at.number(),
            name: &self.ask.file,
            policies: &[],
            tool: "xlsx_read",
            arguments: &self.ask.arguments,
            datasets: None,
            others: &[],
            editor: None,
            opened: None,
            office: &self.office,
        };
        ooxml_tools_sheets::rows_page(&call, &self.args, first, self.ask.page_rows, self.ask.form)
    }
}

impl SheetsRows {
    /// `page`'s counts added to the read's; a page's data given the read's so far (each
    /// page's replaces the one before), and the last page's warnings the read's cells that
    /// hold an extract's label but no value (a count that does not depend on the pages).
    fn counted(&mut self, page: &mut RowsPage) {
        self.cleaned.extend(&page.cleaned);
        self.unmatched.extend(&page.unmatched);
        if let Some(data) = &mut page.data {
            if self.cleaned.count > 0 {
                data.insert("cleaned".into(), self.cleaned.to_json());
            }
            if self.unmatched.count > 0 {
                data.insert(UNMATCHED.into(), self.unmatched.to_json());
            }
        }
        if let (None, Some(first)) = (self.next, self.unmatched.first.first()) {
            page.warnings.push(unmatched_warning(self.unmatched.count, first, None));
        }
    }
}

impl RowsReader for SheetsRows {
    fn next_page(&mut self) -> Option<Result<RowsPage, ToolError>> {
        let first = self.next.take()?;
        match self.read(first) {
            Ok((mut page, next)) => {
                self.next = next;
                self.counted(&mut page);
                Some(Ok(page))
            }
            Err(error) => Some(Err(error)),
        }
    }

    fn version(&self) -> u64 {
        self.at.number()
    }

    fn stopped_by(&mut self, stop: Arc<dyn Cancel>) {
        self.stops.0.push(stop);
    }
}
