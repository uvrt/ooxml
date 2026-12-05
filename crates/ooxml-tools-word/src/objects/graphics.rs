//! Owns: Word's hosts of the chart tools (`ooxml_tools_chart`'s [`GraphicHost`] and
//! [`GraphicWriter`]): the chart a target names on a version -- the first drawing or group
//! member with that id (docx-agent's `Document.chart`), its part through its first
//! `c:chart`'s relationship -- refused as `not_found` or `refused` with the call that lists
//! the drawings; a chart edit planned in its own transaction and applied as one
//! [`EditGraphic`] command, the language new text is written in the document's
//! (`chart_language`), the styles part read for it; and a new chart inserted
//! ([`InsertChart`]: inline, in a paragraph of its own after the target, or at a position
//! in one) and finished in the same command, each finishing edit planned on the chart as
//! the step left it.
//!
//! Must not: plan a chart edit or word its reply (the chart tools do), or change the
//! document but through the command.

use super::edit_chart::{chart_language, styles_part};
use crate::planned::run_planned;
use crate::review::edit_refusal;
use crate::structure::common::{call, outcome, policy, Outcome};
use crate::{Editing, Version};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::Cancel;
use ooxml_chart::edit::create::WORD_LOOK;
use ooxml_chart::edit::GraphicEdit;
use ooxml_store::{Command, Txn};
use ooxml_tools::sources::{SourceMerge, SourceRows};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use ooxml_tools_chart::{
    ChartWords, FinishGraphic, Found, Graphic, GraphicHost, GraphicWriter, Inserted, NewGraphic, NoChart, Placed,
    Placement, Summaries, Warnings, WorkbookShape, Written,
};
use ooxml_word_edit::{ChartInserted, ChartParts, EditError, EditGraphic, InsertChart, Key, RevisionPolicy, WordDoc};
use ooxml_word_model::address::Address;
use ooxml_word_model::docx::drawings::graphics;
use ooxml_word_model::docx::graphics::chart_part;
use ooxml_word_model::docx::Docx;
use ooxml_xml::Tree;
use serde_json::json;
use std::sync::Arc;

/// Word's words for its charts (docx-agent's chart host): Word's measured look, its Edit
/// Data, the package a "document", a chart by its `id`, and docx-agent's summaries.
pub(super) const WORD_CHARTS: ChartWords = ChartWords {
    look: WORD_LOOK,
    application: "Word",
    document: "document",
    key: "id",
    workbook: WorkbookShape::Referenced,
    placement: Placement::Inline,
    summaries: Summaries {
        read: |id, _, _| format!("Read {id}"),
        changed: |action, id| format!("{action} on {id}"),
        added: |kind, id, place| format!("Inserted a {kind} chart {id} in {place}"),
    },
};

/// The charts of the version a read pins, for the call on the document `doc`.
pub(super) struct VersionGraphics<'a, 'v> {
    /// The version.
    pub(super) version: &'a Version<'v>,
    /// The call's cancel port: checked before the chart is found, and again once it is.
    pub(super) cancel: &'a dyn Cancel,
    /// The document as the call names it (in the refusals' way out).
    pub(super) doc: &'a str,
}

impl GraphicHost for VersionGraphics<'_, '_> {
    fn find(&self, address: &str) -> Result<Found, ToolError> {
        crate::review::stopped(self.cancel)?;
        let docx = self.version.docx()?;
        let found = word_graphic(&docx, self.doc, address)?;
        if found.is_ok() {
            crate::review::stopped(self.cancel)?;
        }
        Ok(found)
    }

    fn words(&self) -> ChartWords {
        WORD_CHARTS
    }
}

/// The charts the call's editor changes, for the call on the document `doc`.
pub(super) struct WordGraphics<'a, 'e> {
    /// The call's editor.
    pub(super) editing: &'a Editing<'e>,
    /// The document as the call names it (in the refusals' way out).
    pub(super) doc: &'a str,
}

impl GraphicHost for WordGraphics<'_, '_> {
    /// The chart on the head the call's editor holds.
    fn find(&self, address: &str) -> Result<Found, ToolError> {
        let head = self.editing.editor.current();
        let docx = head
            .doc()
            .docx()
            .map_err(|e| ToolError::internal(e.to_string(), "word:model"))?;
        word_graphic(&docx, self.doc, address)
    }

    fn words(&self) -> ChartWords {
        WORD_CHARTS
    }
}

impl GraphicWriter for WordGraphics<'_, '_> {
    fn write<E: GraphicEdit<Out = Warnings>>(
        &self,
        address: &str,
        read: &TryCall,
        plan: &(dyn Fn(&Found, &str) -> Result<E, ToolError> + Sync),
    ) -> Result<Written, ToolError> {
        let planned = |tx: &mut Txn<'_, WordDoc>| self.planned(tx, address, plan);
        let (edited, version) = match run_planned(self.editing, planned)? {
            Ok(done) => (done.out.0, done.version),
            Err(error) => return Err(edit_refusal(error, "", read.clone())),
        };
        let after = version
            .doc()
            .docx()
            .map_err(|e| ToolError::internal(e.to_string(), "word:model"))?;
        Ok(Written {
            warnings: edited.warnings.into_iter().chain(edited.out).collect(),
            after: word_graphic(&after, self.doc, address)?,
        })
    }

    fn insert(
        &self,
        at: &str,
        read: &TryCall,
        graphic: &(dyn NewGraphic + Sync),
        place: Placed,
        finish: &(dyn FinishGraphic + Sync),
    ) -> Result<Inserted, ToolError> {
        let command = InsertFinished {
            insert: InsertChart {
                at: Address::parse(at),
                chart: Parts(graphic),
                size: place.size,
                policy: policy(self.editing),
            },
            finish,
            policy: policy(self.editing),
        };
        let done = match self.editing.editor.run(self.editing.caller, &command) {
            Ok(done) => done,
            Err(error) => return Err(edit_refusal(error, "", read.clone())),
        };
        let (inserted, warnings) = done.out;
        let after = done
            .version
            .doc()
            .docx()
            .map_err(|e| ToolError::internal(e.to_string(), "word:model"))?;
        let tree = after
            .package
            .tree(&inserted.part)
            .map_err(|e| ToolError::internal(e.to_string(), "word:model"))?;
        let frame = inserted.drawing.id.clone();
        let block = inserted.drawing.created.iter().find(|c| c.starts_with("p:")).cloned();
        let edit: Outcome = inserted.drawing.into();
        let mut result = outcome(&[edit], String::new(), None);
        // one warning per edit of the chart made untracked, as docx-agent warns each
        result.warnings.extend(warnings);
        Ok(Inserted {
            frame,
            block,
            root: tree.map(|t| Arc::clone(t.root())),
            result,
        })
    }

    fn language(&self) -> Result<String, ToolError> {
        self.editing
            .editor
            .current()
            .doc()
            .docx()
            .map(|docx| chart_language(&docx, self.editing))
            .map_err(|e| ToolError::internal(e.to_string(), "word:model"))
    }

    fn rows(&self, given: &str, retry: &TryCall) -> Result<&SourceRows, ToolError> {
        crate::sources::rows_named(Some(given), self.editing, retry)?
            .ok_or_else(|| ooxml_tools::sources::no_rows(given, "from", retry))
    }

    fn merge(&self) -> &dyn SourceMerge {
        self.editing.others.merge()
    }

    fn locale(&self) -> ooxml_numfmt::Locale {
        self.editing.locale.cloned().unwrap_or_default()
    }
}

/// A new chart's parts (the chart tools' [`NewGraphic`]) as the edit core makes a chart of
/// them.
struct Parts<'a>(&'a dyn NewGraphic);

impl ChartParts for Parts<'_> {
    fn parts(&self, part: &str, workbook_rel: &str) -> Result<(Tree, Arc<[u8]>), EditError> {
        Ok(self.0.parts(part, workbook_rel)?)
    }
}

/// A new chart inserted and finished, one step: the chart, then each finishing edit planned
/// on the chart as the edit before left it.
struct InsertFinished<'a> {
    insert: InsertChart<Parts<'a>>,
    finish: &'a dyn FinishGraphic,
    policy: RevisionPolicy,
}

impl Command<WordDoc> for InsertFinished<'_> {
    type Out = (ChartInserted, Warnings);
    type Error = EditError;

    fn validate(&self, doc: &WordDoc) -> Result<(), EditError> {
        self.insert.validate(doc)
    }

    fn prepare(&self, tx: &mut Txn<'_, WordDoc>) -> Result<Self::Out, EditError> {
        let inserted = self.insert.insert(tx)?;
        let drawing = inserted.drawing.id.clone();
        let mut warnings = Vec::new();
        let mut done = 0;
        loop {
            let docx = tx.doc().docx()?;
            let Some(edit) = self.finish.next(done, &docx.package, &inserted.part, &drawing) else {
                break;
            };
            let command = EditGraphic {
                drawing: drawing.clone(),
                edit: edit?,
                policy: self.policy.clone(),
            };
            command.validate(tx.doc())?;
            let edited = command.prepare(tx)?;
            warnings.extend(edited.warnings.into_iter().chain(edited.out));
            done += 1;
        }
        Ok((inserted, warnings))
    }
}

impl WordGraphics<'_, '_> {
    /// The command a chart edit is on the transaction's version: the chart `address` names
    /// found there and `plan` made of it in the language new text is written in; the styles
    /// part read for that language (the chart's part the command reads itself).
    pub(super) fn planned<E: GraphicEdit>(
        &self,
        tx: &mut Txn<'_, WordDoc>,
        address: &str,
        plan: &dyn Fn(&Found, &str) -> Result<E, ToolError>,
    ) -> Result<(EditGraphic<E>, ()), ToolError> {
        let docx = tx
            .doc()
            .docx()
            .map_err(|e| ToolError::internal(e.to_string(), "word:model"))?;
        let found = word_graphic(&docx, self.doc, address)?;
        let edit = plan(&found, &chart_language(&docx, self.editing))?;
        let command = EditGraphic {
            drawing: address.to_owned(),
            edit,
            policy: policy(self.editing),
        };
        if let Some(part) = styles_part(&docx) {
            tx.read(Key::part(part.as_str()));
        }
        Ok((command, ()))
    }
}

/// The chart `address` names in `docx` (the first drawing or group member with that id):
/// its part and the part's root; why it cannot be read where the part is missing or not
/// XML.
///
/// # Errors
/// `not_found` for an address no drawing has, `refused` for a drawing that is not a chart.
fn word_graphic(docx: &Docx, doc: &str, address: &str) -> Result<Found, ToolError> {
    let drawings = graphics(docx);
    let charts = || drawings.iter().filter(|d| d.kind == "chart").map(|d| d.id.clone());
    let list = call("word_drawings", &[("doc", json!(doc)), ("action", json!("list"))]);
    let way_out = || WayOut::names(charts()).map_or_else(|| WayOut::call(list.clone()), |w| w.and_call(list.clone()));
    let Some(drawing) = drawings.iter().find(|d| d.id == address) else {
        let message = format!("no drawing {}", repr_str(address));
        return Err(ToolError::refusal(Refusal::NotFound, message, way_out()));
    };
    if drawing.kind != "chart" {
        let message = format!("{address} is a {}, not a chart", drawing.kind);
        return Err(ToolError::refusal(Refusal::Refused, message, way_out()));
    }
    let Some(part) = chart_part(docx, &drawing.part, &drawing.element) else {
        return Ok(Err(NoChart::NoPart));
    };
    let Ok(Some(tree)) = docx.package.tree(&part) else {
        return Ok(Err(NoChart::NotXml));
    };
    Ok(Ok(Graphic {
        holder: drawing.part.clone(),
        chart: part,
        frame: address.to_owned(),
        package: docx.package.clone(),
        root: Arc::clone(tree.root()),
    }))
}
