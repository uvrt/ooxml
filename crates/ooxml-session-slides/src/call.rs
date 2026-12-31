//! Owns: one tool call on a deck as its handler runs it ([`SlidesCall`]: the deck read at the
//! version the call reads, the name the call gives it, the editor its edits run through).
//!
//! Must not: change the deck but through the session's store.

use ooxml_base::Cancel;
use ooxml_slides::Deck;
use ooxml_tools::{FormatCall, Run, ToolError, ToolResult};
use ooxml_tools_slides::{DeckCall, DeckEditor, Slides};
use serde_json::{Map, Value};
use std::any::Any;

/// One call on a deck.
pub struct SlidesCall<'a> {
    /// The deck at the version the call reads.
    pub deck: &'a Deck,
    /// The name the call gives it.
    pub name: &'a str,
    /// What its edits run through (the deck's store, or the host's batch's transaction).
    pub editor: &'a dyn DeckEditor,
    /// The call's cancellation.
    pub cancel: &'a dyn Cancel,
    /// The problems the deck opened with, found when a call first asks.
    pub baseline: &'a dyn ooxml_tools_slides::OpenedProblems,
    /// The call's locale's language.
    pub language: &'a str,
    /// The host's limits on the reply.
    pub limits: &'a ooxml_tools::Limits,
    /// The call's date: the host's, else the session's clock.
    pub date: &'a str,
    /// Whether it runs as an op of a host's batch.
    pub batch: bool,
    /// The values the host wrote into its arguments for references.
    pub written: &'a [ooxml_tools::written::Written],
    /// What the references in its arguments of markup say.
    pub markup: &'a [ooxml_tools::written::InMarkup],
    /// A `style_by_value` call's values, each with the step the host chose for it.
    pub styled: Option<&'a ooxml_tools::scales::Styled>,
    /// The session's blobs, where the host hands them over.
    pub blobs: Option<&'a dyn ooxml_tools::blobs::Blobs>,
    /// What a call placing a picture reads beside the blobs.
    pub pictures: ooxml_tools_pictures::PictureInputs<'a>,
    /// The rows of the sources the call names, as the host resolved them.
    pub sources: ooxml_tools_slides::DeckSources<'a>,
    /// What a check reads beside the deck.
    pub checking: ooxml_tools_slides::DeckChecking<'a>,
    /// The deck as the session opened it, where the call saves it.
    pub opened: Option<&'a ooxml_slides::Deck>,
    /// The deck's redline, where the call saves it and the deck has one.
    pub redline: Option<&'a ooxml_slides::saving::Redlined<'a>>,
    /// The other decks the call names.
    pub others: ooxml_tools_slides::DeckOthers<'a>,
    /// What draws the deck's slides, where the host has a raster.
    pub drawing: Option<&'a dyn ooxml_tools_slides::DeckDrawing>,
    /// The Office tables the deck's text is measured with (the font bundle's).
    pub office: &'a std::sync::Arc<ooxml_fonts::OfficeTables>,
}

impl FormatCall for SlidesCall<'_> {
    fn run(&self, tool: &str, arguments: &Map<String, Value>, run: &dyn Any) -> ToolResult {
        let Some(run) = run.downcast_ref::<Run<Slides>>() else {
            return ToolResult::failed(ToolError::internal(
                format!("{tool} is not a deck tool"),
                "session-slides:call",
            ));
        };
        let call = DeckCall {
            deck: self.deck,
            doc: self.name,
            tool,
            arguments,
            baseline: self.baseline,
            language: self.language,
            limits: self.limits,
            date: self.date,
            editor: Some(self.editor),
            batch: self.batch,
            written: self.written,
            markup: self.markup,
            styled: self.styled,
            blobs: self.blobs,
            pictures: self.pictures,
            sources: self.sources,
            checking: self.checking,
            opened: self.opened,
            redline: self.redline,
            others: self.others,
            drawing: self.drawing,
            office: self.office,
        };
        match run {
            Run::Read(read) => match read(&call, self.cancel) {
                Ok(done) => ToolResult::done(done),
                Err(error) => ToolResult::failed(error),
            },
            Run::Edit(edit) => edit(&call),
            Run::Tracking(edit) => edit(&call).0,
        }
    }
}
