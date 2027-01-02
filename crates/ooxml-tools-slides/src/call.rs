//! Owns: what a deck's tool is handed ([`DeckCall`]: the deck at the version the call reads,
//! the name the call gives it, the tool and its arguments as the host took them, the call's
//! date and the clock its fields read from it ([`DeckCall::clock`]), for an editing
//! call the deck's editor its edits run through ([`DeckCall::editor`]), the session's
//! blobs and what a picture is placed with, and the rows of the sources it names
//! ([`DeckSources`]), and what a check reads beside the deck ([`DeckChecking`]: the
//! application's minimum text sizes, the deck's memo of checks), and the other decks it
//! names ([`DeckOthers`]), and what draws its slides ([`crate::DeckDrawing`])), the
//! format's types ([`Slides`]), and the refusal of a tool or form not ported yet
//! ([`not_supported`], decision D1's shape).
//!
//! Must not: change the deck but through its editor.

use crate::edit::DeckEditor;
use crate::minimum::{MinContrast, TextMinimums};
use ooxml_fonts::OfficeTables;
use ooxml_numfmt::{Locale, EN_US};
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;
use ooxml_tools::problems::Problem;
use ooxml_tools::sources::{no_rows, SourceMerge, SourceRefused, SourceRows, Sources, Unmerged, WritesValues};
use ooxml_tools::written::{InMarkup, Written};
use ooxml_tools::{FormatTypes, GivenCall, ToolError};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// The tools a deck is served by, besides the session's history (`undo`): what a
/// not-supported refusal names as the way out.
pub const SERVED: [&str; 35] = [
    "open_document",
    "new_document",
    "close_document",
    "read_blob",
    "undo",
    "find_text",
    "replace_text",
    "render",
    "check",
    "save_document",
    "set_properties",
    "describe",
    "ppt_read_slides",
    "ppt_design_facts",
    "ppt_compare_slides",
    "ppt_set_text",
    "ppt_format_text",
    "ppt_add_shape",
    "ppt_tiles",
    "ppt_add_svg",
    "ppt_add_connector",
    "ppt_set_shape",
    "ppt_arrange",
    "ppt_add_picture",
    "ppt_add_table",
    "ppt_edit_table",
    "edit_chart",
    "edit_smartart",
    "ppt_add_slide",
    "ppt_draft_slides",
    "ppt_manage_slides",
    "ppt_set_theme",
    "ppt_edit_master",
    "ppt_comments",
    "style_by_value",
];

/// The deck format's types: a tool reads, and edits through, one [`DeckCall`].
#[derive(Debug, Clone, Copy)]
pub struct Slides;

impl FormatTypes for Slides {
    type Version<'a> = DeckCall<'a>;
    type Editing<'a> = DeckCall<'a>;
    type Tracked = ();
}

/// The problems a deck opened with, as its host finds them: the first time a call asks
/// (open does not look for them; a read that needs none never makes them), the same ones
/// to every caller after.
pub trait OpenedProblems: Sync {
    /// The problems the deck opened with.
    fn problems(&self) -> &[Problem];

    /// `deck`'s problems now and those against [`OpenedProblems::problems`]
    /// ([`crate::problems::validation`]'s answer). A host that keeps what it found of the
    /// deck's versions before finds again only where they differ (an open deck's validator:
    /// a check or render of a version checked before costs nearly nothing).
    fn validation(&self, deck: &Deck) -> (Vec<Problem>, ooxml_tools::problems::Validation) {
        crate::problems::validation(deck, self.problems())
    }
}

/// A deck that opened with no problems (a call outside a session).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoProblems;

impl OpenedProblems for NoProblems {
    fn problems(&self) -> &[Problem] {
        &[]
    }
}

/// One call on a deck, as its handler is handed it.
#[derive(Clone, Copy)]
pub struct DeckCall<'a> {
    /// The deck at the version the call reads.
    pub deck: &'a Deck,
    /// The name the call gives the deck (its reply names it so).
    pub doc: &'a str,
    /// The tool called.
    pub tool: &'a str,
    /// Its arguments, as the host took them.
    pub arguments: &'a Map<String, Value>,
    /// The problems the deck opened with (`describe` lists them), found the first time a
    /// call asks.
    pub baseline: &'a dyn OpenedProblems,
    /// The language new text takes where the deck states none: the call's locale's.
    pub language: &'a str,
    /// The host's limits on the reply.
    pub limits: &'a ooxml_tools::Limits,
    /// The call's date (`2026-01-05T09:00:00Z`): the host's, else the session's clock, as a
    /// Word call's. A replay fixes it from its stream.
    pub date: &'a str,
    /// What its edits run through: the deck's store, or the host's batch's transaction
    /// (`None`: a reading call's, or a call made outside a session).
    pub editor: Option<&'a dyn DeckEditor>,
    /// Whether it runs as an op of a host's batch (whose checks say what each op would).
    pub batch: bool,
    /// The values the host wrote into its arguments for references (`{{d:...}}`).
    pub written: &'a [Written],
    /// What the references in its arguments of markup say (`ppt_add_svg`'s `svg`, `ppt_draft_slides`' `markdown`).
    pub markup: &'a [InMarkup],
    /// A `style_by_value` call's values, each with the step the host chose for it.
    pub styled: Option<&'a ooxml_tools::scales::Styled>,
    /// The session's blobs, where the host hands them over (`ppt_add_picture`'s `image`).
    pub blobs: Option<&'a dyn ooxml_tools::blobs::Blobs>,
    /// What a call placing a picture reads beside the blobs: the application's asset
    /// catalogue, the bytes the session keeps, the faces an SVG's fallback is drawn with.
    pub pictures: ooxml_tools_pictures::PictureInputs<'a>,
    /// The rows of the sources the call names (`from`), as the host resolved them.
    pub sources: DeckSources<'a>,
    /// What a check reads beside the deck.
    pub checking: DeckChecking<'a>,
    /// The deck as the session opened it, where the call saves it (`save_document` brings
    /// `app.xml` up to date with what changed since); `None` for any other call, or outside a
    /// session.
    pub opened: Option<&'a Deck>,
    /// The deck's redline, where the call saves it and the deck has one (`save_document`
    /// writes its copies, and says nothing of them); `None` for any other call.
    pub redline: Option<&'a ooxml_slides::saving::Redlined<'a>>,
    /// The other decks the call names (`ppt_manage_slides import`'s `source_doc`).
    pub others: DeckOthers<'a>,
    /// What draws the deck's slides (`render`): the session's raster and store of images;
    /// `None` outside a session, or for a host without a raster.
    pub drawing: Option<&'a dyn crate::render::DeckDrawing>,
    /// The Office tables the deck's text is measured with (the font bundle's).
    pub office: &'a Arc<OfficeTables>,
}

/// The other decks a call names, by the names it gives them, each at the version the session
/// pinned for the call (as Word's `Others` holds the other documents): a document the call
/// names that is not a deck is not among them.
#[derive(Clone, Copy, Default)]
pub struct DeckOthers<'a> {
    decks: &'a [(String, Deck)],
}

impl<'a> DeckOthers<'a> {
    /// None: a call naming no other deck.
    pub const NONE: DeckOthers<'static> = DeckOthers { decks: &[] };

    /// The decks `decks` holds, by name.
    #[must_use]
    pub fn new(decks: &'a [(String, Deck)]) -> Self {
        Self { decks }
    }

    /// The deck the call names `name`, where it names one.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&'a Deck> {
        self.decks.iter().find(|(given, _)| given == name).map(|(_, deck)| deck)
    }
}

/// What a check reads beside the deck: the application's minimum text sizes, the deck's memo
/// of the checks made of the version the call reads, and its faces.
#[derive(Clone, Copy)]
pub struct DeckChecking<'a> {
    /// The application's minimum text size by kind of text (`deck_format(min_text_size=...)`):
    /// what `small_text` lists text below. Empty: no minimum.
    pub minimums: &'a TextMinimums,
    /// The application's minimum contrast (`deck_format(min_contrast=...)`): what a check that
    /// names none, a render's facts and a save hold text to. `None`: none.
    pub contrast: Option<MinContrast>,
    /// The facts a check found of this version, kept by what it asked; `None`: none kept (a
    /// call made outside a session).
    pub memo: Option<&'a dyn CheckMemo>,
    /// The deck's embedded faces' tables, kept across its versions by its session, with the
    /// application's font folders: what every measure of its text answers a face name by;
    /// `None`: the deck's faces decoded for each measure, no folder (a call made outside a
    /// session).
    pub faces: Option<&'a ooxml_slides_layout::faces::FaceMemo>,
    /// The deck's text bodies laid out, kept across its versions by its session; `None`:
    /// each laid out every time (a call made outside a session).
    pub layouts: Option<&'a ooxml_slides_layout::laid::LayoutMemo>,
    /// The deck's pictures decoded small, kept across its versions by its session, for the
    /// contrast of text over them; `None`: each decoded once a call (a call made outside a
    /// session).
    pub pictures: Option<&'a dyn SmallPictures>,
    /// Reads a scale the deck keeps with what it coloured; `None`: none is read (a call made
    /// outside a session).
    pub scales: Option<ooxml_tools::scales::ReadsScale>,
}

/// Pictures decoded small ([`ooxml_raster::small`]), kept by their content.
pub trait SmallPictures: Sync {
    /// `data` decoded small, as kept or decoded now; `None` where it cannot be.
    fn small(&self, data: &[u8]) -> Option<Arc<ooxml_raster::SmallPicture>>;
}

/// No minimum text size.
static NO_MINIMUMS: TextMinimums = BTreeMap::new();

impl DeckChecking<'_> {
    /// No minimums, no memo.
    pub const NONE: DeckChecking<'static> = DeckChecking {
        minimums: &NO_MINIMUMS,
        contrast: None,
        memo: None,
        faces: None,
        layouts: None,
        pictures: None,
        scales: None,
    };
}

/// The facts the checks of one version of a deck found, kept by what each asked (0.1's
/// `entry.check_cache`): a check asked again of the same version is answered from here. A
/// memo answers only for the version it is handed for, so an edit's version is never
/// answered with the facts of the one before.
pub trait CheckMemo: Sync {
    /// The facts kept under `key`, if any.
    fn get(&self, key: &str) -> Option<Arc<Map<String, Value>>>;
    /// Keep `facts` under `key`.
    fn put(&self, key: String, facts: Arc<Map<String, Value>>);
}

/// The rows of the sources a call names, as the host resolved them before the call (a
/// dataset `d:`, another open document's table `t:` -- a workbook's saved values among them),
/// with how a run of their addresses is written and the locale their values are written in.
#[derive(Clone, Copy)]
pub struct DeckSources<'a> {
    /// The rows of each source resolved, and the host's refusals.
    pub rows: &'a Sources,
    /// How a run of the sources' addresses is written (each by its document's format), and
    /// one of their values as a reference writes it; `None`: as they are, none written.
    pub merge: Option<&'a (dyn WritesValues + Sync)>,
    /// The locale the call reads under (the call's, else the session's); `None`: en-US.
    pub locale: Option<&'a Locale>,
}

/// No sources: a call naming none, or made outside a host.
static NO_SOURCES: Sources = Sources {
    rows: Vec::new(),
    refused: Vec::new(),
};

impl<'a> DeckSources<'a> {
    /// No sources.
    pub const NONE: DeckSources<'static> = DeckSources {
        rows: &NO_SOURCES,
        merge: None,
        locale: None,
    };

    /// The rows the host resolved `given` to (the call's `from` as it gives it).
    #[must_use]
    pub fn named(&self, given: &str) -> Option<&'a SourceRows> {
        self.rows.rows.iter().find(|r| r.given == given)
    }

    /// The host's refusal of `given` (the call's `from`), where it refused it.
    #[must_use]
    pub fn refused(&self, given: &str) -> Option<&'a SourceRefused> {
        self.rows.refused.iter().find(|r| r.field.is_none() && r.given == given)
    }

    /// The rows the host resolved `given` (the call's `from`) to.
    ///
    /// # Errors
    /// The host's refusal of it, in its words; none for it, as an unknown source.
    pub fn resolved(&self, given: &str, retry: &dyn GivenCall) -> Result<&'a SourceRows, ToolError> {
        match self.refused(given) {
            Some(refused) => Err(refused.refusal(retry)),
            None => self.named(given).ok_or_else(|| no_rows(given, "from", retry)),
        }
    }

    /// How a run of the sources' addresses is written.
    #[must_use]
    pub fn merge(&self) -> &(dyn SourceMerge + Sync) {
        match self.merge {
            Some(merge) => merge,
            None => &Unmerged,
        }
    }
}

impl fmt::Debug for DeckCall<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeckCall")
            .field("doc", &self.doc)
            .field("tool", &self.tool)
            .field("date", &self.date)
            .field("editing", &self.editor.is_some())
            .field("batch", &self.batch)
            .finish_non_exhaustive()
    }
}

impl<'a> DeckCall<'a> {
    /// The deck's editor, which an editing handler runs its edits through.
    ///
    /// # Errors
    /// An internal error for a call handed none (a reading call's).
    pub fn editor(&self) -> Result<&dyn DeckEditor, ToolError> {
        self.editor
            .ok_or_else(|| ToolError::internal(format!("{} was handed no editor", self.tool), "tools-slides:call"))
    }

    /// The moment the call's date names, which a slide's date and time fields show; the
    /// epoch where it names none (as a Word call's day).
    #[must_use]
    pub fn clock(&self) -> Clock {
        clock_at(self.date)
    }

    /// The locale a chart's numbers are drawn in: the call's, en-US where none was set.
    #[must_use]
    pub fn numbers(&self) -> &'a Locale {
        self.sources.locale.unwrap_or(&EN_US)
    }

    /// How the call measures the deck's text: at its clock, with the application's font
    /// folders.
    #[must_use]
    pub fn measuring(&self) -> crate::checks::Measuring<'a> {
        crate::checks::Measuring {
            clock: self.clock(),
            faces: self.checking.faces,
            layouts: self.checking.layouts,
            numbers: self.numbers(),
            office: self.office,
            pictures: crate::checks::Opacities(self.checking.pictures),
        }
    }
}

#[cfg(test)]
impl<'a> DeckCall<'a> {
    /// A reading call `tool` on `deck` with `arguments`, outside a session (tests): `d1` at the
    /// replays' date, the default limits, nothing beside the deck. A test sets what it needs
    /// over it (`DeckCall { editor, ..DeckCall::bare(..) }`).
    pub(crate) fn bare(deck: &'a Deck, tool: &'a str, arguments: &'a Map<String, Value>) -> DeckCall<'a> {
        DeckCall {
            deck,
            doc: "d1",
            tool,
            arguments,
            baseline: &NoProblems,
            language: "en-US",
            limits: &ooxml_tools::Limits::DEFAULT,
            date: "2026-01-05T09:00:00Z",
            editor: None,
            batch: false,
            written: &[],
            markup: &[],
            styled: None,
            blobs: None,
            pictures: ooxml_tools_pictures::PictureInputs::default(),
            sources: DeckSources::NONE,
            checking: DeckChecking::NONE,
            opened: None,
            redline: None,
            others: DeckOthers::NONE,
            drawing: None,
            office: ooxml_fonts::testing::repo_office(),
        }
    }
}

/// The moment a call's date names (`2026-01-05T09:00:00Z`), which a slide's date and time
/// fields show; the epoch where it names none.
#[must_use]
pub fn clock_at(date: &str) -> Clock {
    clock_of(date).unwrap_or_else(|| Clock::from_unix(0))
}

/// `YYYY-MM-DDTHH:MM:SS`, the rest (a zone, a fraction) ignored.
fn clock_of(date: &str) -> Option<Clock> {
    let number = |from: usize, to: usize| -> Option<u32> {
        let digits = date.get(from..to)?;
        digits
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| digits.parse().ok())?
    };
    let separated = date.as_bytes().get(4..17).is_some_and(|b| {
        b.first() == Some(&b'-')
            && b.get(3) == Some(&b'-')
            && b.get(6) == Some(&b'T')
            && b.get(9) == Some(&b':')
            && b.get(12) == Some(&b':')
    });
    if !separated {
        return None;
    }
    let clock = Clock {
        year: i64::from(number(0, 4)?),
        month: number(5, 7)?,
        day: number(8, 10)?,
        hour: number(11, 13)?,
        minute: number(14, 16)?,
        second: number(17, 19)?,
    };
    let valid = (1..=12).contains(&clock.month)
        && (1..=31).contains(&clock.day)
        && clock.hour < 24
        && clock.minute < 60
        && clock.second < 60;
    valid.then_some(clock)
}

#[cfg(test)]
mod tests;
