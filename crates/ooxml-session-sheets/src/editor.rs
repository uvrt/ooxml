//! Owns: a workbook's edits as one call commits them ([`CallEditor`], the call's
//! [`BookEditor`]): each edit worked out on the head the store hands it ([`BookEdit`]), the
//! parts it changed committed as one step (each part as the edit's package has it), the
//! version it made read as a workbook before it is published -- a package that is no
//! workbook refuses the commit, nothing changed -- through the session's generic edit seam
//! ([`ooxml_session::edit_seam`]).
//!
//! Must not: work an edit out, or outlive the call.

use crate::book::Book;
use ooxml_base::Cancel;
use ooxml_fonts::OfficeTables;
use ooxml_session::edit_seam::{commit_call, CallCommit, CommitRefused};
use ooxml_session::PartChange;
use ooxml_sheets::calculated::Versions;
use ooxml_sheets::cells::ReadSettings;
use ooxml_store::{Command, Txn};
use ooxml_tools::ToolError;
use ooxml_tools_sheets::edit::{BookEdit, BookEditor, Edited, Head};
use serde_json::Value;

/// Where the editor's own errors say they came from.
const WHERE: &str = "session-sheets:editor";

/// A workbook's editor for one call.
pub(crate) struct CallEditor<'a> {
    pub(crate) commit: CallCommit<'a, Book>,
    pub(crate) settings: &'a ReadSettings,
    pub(crate) office: &'a OfficeTables,
    pub(crate) versions: &'a Versions,
    pub(crate) cancel: &'a dyn Cancel,
}

impl BookEditor for CallEditor<'_> {
    fn run(&self, edit: &dyn BookEdit) -> Result<Edited, ToolError> {
        let command = Commit {
            edit,
            settings: self.settings,
            office: self.office,
            versions: self.versions,
            cancel: self.cancel,
        };
        let (out, changed) = commit_call(self.commit, &command)?;
        Ok(Edited { out, changed })
    }
}

/// A tool's edit as the workbook's store runs it.
struct Commit<'e> {
    edit: &'e dyn BookEdit,
    settings: &'e ReadSettings,
    office: &'e OfficeTables,
    versions: &'e Versions,
    cancel: &'e dyn Cancel,
}

impl Command<Book> for Commit<'_> {
    type Out = Value;
    type Error = CommitRefused<Book>;

    fn validate(&self, _doc: &Book) -> Result<(), Self::Error> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, Book>) -> Result<Value, Self::Error> {
        let book = tx.doc().clone();
        let read = book
            .read()
            .map_err(|e| CommitRefused::Tool(ToolError::internal(e.to_string(), WHERE)))?;
        let head = Head {
            book: read.workbook(),
            regions: read.regions(),
            sources: read.sources(),
            settings: self.settings,
            package: book.package(),
            version: tx.base().number(),
            office: self.office,
            versions: self.versions,
            cancel: self.cancel,
        };
        let prepared = self.edit.prepare(&head).map_err(CommitRefused::Tool)?;
        for part in prepared.reads {
            tx.read(part);
        }
        let Some(package) = prepared.package else {
            return Ok(prepared.out);
        };
        let mut parts = package.changed_parts(book.package());
        parts.sort();
        for part in parts {
            tx.read(part.clone());
            tx.write(PartChange::Restore {
                part,
                from: package.clone(),
            })?;
        }
        // the version made, read as a workbook once, here: a package that is none refuses
        // the commit, and the version published keeps what was read -- and the facts carried
        // to it from this head, where it is the package they were carried to
        let made = tx
            .doc()
            .read()
            .map_err(|e| CommitRefused::Tool(ToolError::internal(e.to_string(), WHERE)))?;
        if let Some(carried) = prepared.carried {
            made.sources().take_carried(made.workbook().package(), carried);
        }
        Ok(prepared.out)
    }
}

#[cfg(test)]
mod tests;
