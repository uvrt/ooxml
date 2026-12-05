//! Owns: a workbook's undo scopes ([`UndoScopes`]): a sheet's part and its relationships
//! part ([`ooxml_tools_sheets::undo_scope::sheet_scope`]; a withheld sheet is none); the workbook part, its
//! relationships, the content types, the shared strings, the styles and the calculation chain
//! the parts every sheet shares; a part key named by its part.
//!
//! Must not: take back a step (the session does), or read a sheet's content.

use crate::book::Book;
use ooxml_session::UndoScopes;
use ooxml_store::KeySet;
use ooxml_tools::ToolError;
use ooxml_tools_sheets::undo_scope::{shared_parts, sheet_scope};

/// A workbook's undo scopes: its sheets.
pub(crate) struct SheetScopes;

impl UndoScopes<Book> for SheetScopes {
    fn keys(&self, at: &Book, scope: &str) -> Result<KeySet<String>, ToolError> {
        let read = at
            .read()
            .map_err(|e| ToolError::internal(e.to_string(), "session-sheets:undo_scope"))?;
        Ok(KeySet::of(sheet_scope(read.workbook(), read.regions(), scope)?))
    }

    fn shared(&self, at: &Book) -> KeySet<String> {
        match at.read() {
            Ok(read) => KeySet::of(shared_parts(read.workbook())),
            // a version that reads as no workbook shares everything: only a plain undo
            Err(_) => {
                let mut all = KeySet::new();
                all.insert_everything();
                all
            }
        }
    }

    fn name(&self, key: &String) -> Option<String> {
        Some(key.clone())
    }
}

#[cfg(test)]
mod tests {
    // Tests may unwrap and index (docs/architecture/README.md, section 2.5).
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

    use crate::book::Book;
    use ooxml_opc::{Limits, Package};
    use ooxml_session::{Direction, PartChange, PartContent, SessionError, Stored, StoredDoc};
    use ooxml_store::{Caller, Clock, Command, Error, Store, StoreConfig, Txn};
    use std::sync::Arc;
    use std::time::Duration;

    /// Three sheets: Stock (sheet1), Lists (sheet2, hidden) and Totals (sheet3), with shared
    /// strings, styles and a calculation chain.
    const BOOK: &[u8] = include_bytes!(
        "../../ooxml-oracle/frozen/xlsx-agent/streams/inputs/155bae52529c383e3182a1a898c210ce41dc51474bfa5569ae81b2a9841f3841.xlsx"
    );

    struct Still;
    impl Clock for Still {
        fn monotonic(&self) -> Duration {
            Duration::ZERO
        }
    }

    /// A step that puts `parts` again, as they are.
    struct Put(&'static [&'static str]);

    impl Command<Book> for Put {
        type Out = ();
        type Error = Error<Book>;

        fn validate(&self, _doc: &Book) -> Result<(), Error<Book>> {
            Ok(())
        }

        fn prepare(&self, tx: &mut Txn<'_, Book>) -> Result<(), Error<Book>> {
            for part in self.0 {
                let bytes = tx.doc().package().read(part).unwrap().unwrap();
                tx.write(PartChange::Put {
                    part: (*part).to_owned(),
                    content: PartContent::Bytes(bytes),
                })?;
            }
            Ok(())
        }

        fn read_refusal(&self, _tx: &mut Txn<'_, Book>) {}
    }

    fn stored() -> Stored<Book> {
        let package = Package::open(Arc::from(BOOK), &Limits::default()).unwrap();
        let book = Book::new(package, None).unwrap();
        Stored::new(Store::new(book, StoreConfig::default(), Arc::new(Still)))
    }

    fn put(stored: &Stored<Book>, parts: &'static [&'static str]) {
        stored.store().run(&Caller::named("w"), &Put(parts)).unwrap();
    }

    const STOCK: &str = "xl/worksheets/sheet1.xml";
    const TOTALS: &str = "xl/worksheets/sheet3.xml";

    #[test]
    fn a_sheets_latest_step_is_taken_back_from_under_another_sheets() {
        let stored = stored();
        assert!(stored.scoped_undo());
        put(&stored, &[STOCK]);
        put(&stored, &[TOTALS]);
        let moved = stored.history(1, None, Direction::Undo, Some("stock")).unwrap();
        assert_eq!((moved.count, moved.scoped.len()), (1, 1), "{moved:?}");
        // Totals' step is still there: a plain scope on it finds it
        let moved = stored.history(1, None, Direction::Undo, Some("'Totals'")).unwrap();
        assert_eq!(moved.count, 1, "{moved:?}");
    }

    #[test]
    fn a_step_on_what_every_sheet_shares_is_no_one_sheets_to_take_back() {
        let stored = stored();
        put(&stored, &[STOCK, "xl/sharedStrings.xml"]);
        match stored.history(1, None, Direction::Undo, Some("Stock")) {
            Err(SessionError::ScopeEntangled { by_all, shared, .. }) => {
                assert!(by_all);
                assert_eq!(shared, ["xl/sharedStrings.xml"]);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_scope_naming_no_sheet_is_refused_as_0_1_refuses_it() {
        let stored = stored();
        put(&stored, &[STOCK]);
        match stored.history(1, None, Direction::Undo, Some("Nope")) {
            Err(SessionError::Refused(error)) => {
                assert_eq!(error.message(), "no sheet 'Nope' to undo in");
                assert_eq!(error.field(), Some("scope"));
            }
            other => panic!("{other:?}"),
        }
    }
}
