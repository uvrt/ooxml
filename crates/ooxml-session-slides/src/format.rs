//! Owns: [`SlidesFormat`] (the deck kind: its tools, hints and host facts; detection, opening
//! and a new deck, `crate::new_deck`) and [`SlidesDoc`] (one open deck: its
//! versions in the shared store as [`DeckDoc`]s, packages with their seen-id ledger, its lossless save, `open_document`'s summary,
//! its slides' images `render` drew ([`crate::drawing`]),
//! and its tool calls run on the deck at the version each reads, a changing call's edits
//! committed through the store by its editor, `crate::editor`, and the versions they made
//! finished as the session reads them).
//!
//! Must not: change a deck but through the store, or keep state a refused call left: a
//! refused call changes nothing.

use crate::addresses::Addressed;
use crate::call::SlidesCall;
use crate::check_memo::CheckMemos;
use crate::deck_reads::DeckReads;
use crate::drawing::{DeckRaster, SlideDrawing, SlideImages};
use crate::editor::{with_gone, Beside, CallEditor, Made};
use crate::feed::DeckFeed;
use crate::model::DeckDoc;
use crate::redline::Redline;
use crate::small_pictures::SmallMemo;
use ooxml_base::pyfmt::round2;
use ooxml_fonts::OfficeTables;
use ooxml_opc::{OpcError, Package};
use ooxml_session::assets::AssetSearch;
use ooxml_session::problems::Problem;
use ooxml_session::{
    each_declared, AnyVersion, CallContext, DocKind, Finished, Format, FormatDoc, FormatRun, LockSpent, NewDocument,
    OpenEnv, Registry, SessionError, StoreClock, Stored, StoredDoc, WithState,
};
use ooxml_slides::given::Given;
use ooxml_slides::touched::{Entry, SheetKind};
use ooxml_slides::validate::Validator;
use ooxml_slides::{is_deck, Deck, PartModels, SlidesError, EMU_PER_POINT};
use ooxml_slides_layout::faces::FaceMemo;
use ooxml_slides_layout::laid::LayoutMemo;
use ooxml_slides_render::SlideRaster;
use ooxml_store::{Caller, OpTxn, Store};
use ooxml_tools::problems::Validation;
use ooxml_tools::roles::HostFacts;
use ooxml_tools::{CallEnv, Holding, OpEffects, Tool, ToolError, ToolResult};
use ooxml_tools_slides::checks::{slide_id_of, Measuring, Opacities};
use ooxml_tools_slides::{clock_at, DeckEdit, DeckEditor, Edited, FIND_ASSET};
use serde_json::{Map, Value};
use std::any::Any;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

/// Where a deck's internal errors say they came from.
const WHERE: &str = "session-slides";
/// The state's field of the addresses given that name another editor's.
const GIVEN: &str = "given";

/// PowerPoint decks, as a session holds them.
#[derive(Debug, Clone)]
pub struct SlidesFormat {
    /// The application configured an asset catalogue (`deck_format(assets=...)`):
    /// `ppt_find_asset` is offered, `ppt_add_picture` takes `asset` and `ppt_add_svg` names one.
    pub assets: bool,
    /// The application's minimum text size by kind of deck text (`deck_format(min_text_size=...)`,
    /// read with [`ooxml_tools_slides::text_minimums`]; never a tool argument): what the
    /// checks of the ported tools report text below. Empty: no minimum.
    pub min_text_size: ooxml_tools_slides::TextMinimums,
    /// The application's minimum contrast (`deck_format(min_contrast=..., min_contrast_large=...)`,
    /// never a tool argument): what a changing call, a check, a render's facts and a save report
    /// text below. `None`: no minimum.
    pub min_contrast: Option<ooxml_tools_slides::MinContrast>,
    /// What the host draws with ([`SlideRaster`], built once from the font folders it is
    /// handed): the faces an SVG picture's PNG fallback is drawn with. `None`: none (an
    /// SVG's text is then not drawn in its fallback).
    pub raster: Option<Arc<SlideRaster>>,
    /// The Office tables every measure and drawing of a deck's text reads, after the deck's own
    /// faces: the font bundle's, the faces of the application's own font folders (`font_dirs`,
    /// `OOXML_FONT_DIRS`) before them where the host has any
    /// ([`OfficeTables::with_application`]) -- its checks' fit facts, a fitted height, a table's
    /// rows, a chart, a metafile.
    pub office: Arc<OfficeTables>,
}

impl SlidesFormat {
    /// The format with no asset catalogue, no minimum text size or contrast, and no raster, its text
    /// measured with `office`.
    #[must_use]
    pub fn new(office: Arc<OfficeTables>) -> SlidesFormat {
        SlidesFormat {
            assets: false,
            min_text_size: ooxml_tools_slides::TextMinimums::default(),
            min_contrast: None,
            raster: None,
            office,
        }
    }
}

/// The deck tools, registered on `tools`, `ppt_add_picture` taking `asset` and `ppt_add_svg` naming one
/// where `assets` (what [`SlidesFormat`] serves).
pub(crate) fn register(tools: &mut Registry, assets: bool) {
    ooxml_tools_slides::register(&mut tools.registrar(DocKind::Pptx));
    tools.undo_by_scope(DocKind::Pptx, "slide's (256)");
    tools.respecify(DocKind::Pptx, "ppt_add_picture", |spec| {
        ooxml_tools_slides::picture_with_assets(spec, assets);
    });
    tools.respecify(DocKind::Pptx, "ppt_add_svg", |spec| {
        ooxml_tools_slides::svg_with_assets(spec, assets);
    });
}

/// The catalogue's search tool, where the application configured one (`assets`).
pub(crate) fn asset_search(assets: bool) -> Option<AssetSearch> {
    assets.then_some(AssetSearch {
        name: FIND_ASSET,
        group: "ppt_objects",
        places_with: "ppt_add_picture asset, or in a drawing with ppt_add_svg",
    })
}

impl SlidesFormat {
    /// `package` opened, the addresses `given` before naming another editor's.
    fn open_given(
        &self,
        package: Package,
        given: Given,
        env: &OpenEnv<'_>,
    ) -> Result<Arc<dyn FormatDoc>, SessionError> {
        // with a redline, the deck held never has its copies; its app.xml describes the file
        let (package, app, redline) = match env.redline {
            Some(asked) => {
                let cleaned = ooxml_slides::redline::without_copies(&package).map_err(SessionError::format)?;
                let base = match &asked.base {
                    Some(data) => {
                        let base = crate::refresh::incoming(Arc::clone(data), &env.context.limits)?;
                        Some((base.package, crate::redline::file_name(data)))
                    }
                    None => None,
                };
                (cleaned.package.clone(), cleaned.raw.clone(), Some((cleaned, base)))
            }
            None => (package.clone(), package, None),
        };
        let models = Arc::new(PartModels::new(Arc::new(Budget(Arc::clone(&env.context.budget)))));
        let checks = CheckMemos::new(Arc::new(Budget(Arc::clone(&env.context.budget))));
        let budget = env
            .context
            .limits
            .version_cache_bytes
            .unwrap_or(ooxml_base::VERSION_CACHE_BYTES);
        let decks = Arc::new(DeckReads::new(models, budget));
        let faces = Arc::new(FaceMemo::default());
        let office = self.office.for_slides();
        let feed = DeckFeed::new(
            Arc::clone(&env.context.budget),
            Arc::clone(&decks),
            Arc::clone(&faces),
            Arc::clone(&office),
        );
        let deck = decks.read(&package).map_err(SessionError::format)?;
        let clock = Arc::new(StoreClock(Arc::clone(&env.context.clock)));
        let stored = Stored::new(Store::new(
            DeckDoc::opened_with_app(package.clone(), app).with_given(given),
            env.store,
            clock,
        ));
        // the deck as opened read once: the first call reads it from here, not again
        decks.keep(&stored.store().snapshot(), deck.clone());
        let redline = redline.map(|(cleaned, base)| {
            let opened = format!("{}-{}", env.nonce, stored.store().snapshot().seq().0);
            Redline::opened(&cleaned, base, opened)
        });
        Ok(Arc::new(SlidesDoc {
            stored,
            redline: RwLock::new(redline),
            nonce: env.nonce.to_owned(),
            decks,
            baseline: Baseline {
                opened: deck.clone(),
                found: OnceLock::new(),
            },
            presentation: deck.presentation().to_owned(),
            min_text_size: self.min_text_size.clone(),
            min_contrast: self.min_contrast,
            raster: self.raster.clone(),
            office,
            checks,
            faces,
            drawn: DeckRaster::new(Arc::clone(&env.context.budget)),
            layouts: LayoutMemo::new(Arc::new(Budget(Arc::clone(&env.context.budget)))),
            small_pictures: SmallMemo::new(Arc::new(Budget(Arc::clone(&env.context.budget)))),
            validator: Validator::default(),
            images: SlideImages::new(
                Some(Arc::clone(&env.context.budget)),
                env.context.limits.image_cache_bytes,
            ),
            feed,
        }))
    }
}

impl Format for SlidesFormat {
    fn kind(&self) -> DocKind {
        DocKind::Pptx
    }

    fn register(&self, tools: &mut Registry) {
        register(tools, self.assets);
    }

    fn asset_search(&self) -> Option<AssetSearch> {
        asset_search(self.assets)
    }

    fn host_facts(&self) -> Vec<(String, HostFacts)> {
        ooxml_tools_slides::host_facts()
    }

    fn tool_hints(&self) -> Vec<(String, String)> {
        ooxml_tools_slides::TOOL_HINTS
            .iter()
            .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
            .collect()
    }

    /// A deck keeps a redline: its changed slides' hidden copies, written as it is saved.
    fn takes_redline(&self) -> bool {
        true
    }

    fn open(&self, package: Package, env: &OpenEnv<'_>) -> Result<Arc<dyn FormatDoc>, SessionError> {
        self.open_given(package, Given::default(), env)
    }

    /// With the addresses given before it was saved that name another editor's
    /// ([`SlidesDoc`]'s `state`).
    fn open_with_state(&self, package: Package, state: &str, env: &OpenEnv<'_>) -> Result<WithState, SessionError> {
        let given = serde_json::from_str(state)
            .ok()
            .and_then(|state: Value| Given::from_json(state.get(GIVEN)?))
            .ok_or_else(|| SessionError::StateRefused {
                kind: DocKind::Pptx,
                reason: Some("the state is not one saved of a deck: open it without".to_owned()),
            })?;
        Ok(WithState {
            doc: self.open_given(package, given, env)?,
            numbers: None,
        })
    }

    fn detect(&self, bytes: &[u8], name: &str) -> bool {
        is_deck(bytes, name)
    }

    /// A slide's number by reference, `{{slide:s:262}}` (`ooxml_tools_slides::slide_refs`).
    fn own_prefixes(&self) -> Vec<String> {
        vec![ooxml_tools_slides::slide_refs::PREFIX.to_owned()]
    }

    /// A refused change names the deck at the version it read, as pptx-agent 0.1's replies do.
    fn refusal_names_document(&self) -> bool {
        true
    }

    /// A deck's texts are a check of numbers' (as pptx-agent 0.1 read them: [`SlidesDoc`]'s
    /// `number_texts`).
    fn gives_number_texts(&self) -> bool {
        true
    }

    fn gives_scale_values(&self) -> bool {
        true
    }

    fn new_document(&self, made: &NewDocument<'_>, env: &OpenEnv<'_>) -> Result<Vec<u8>, ToolError> {
        crate::new_deck::new_deck(made, env)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// One open deck.
pub struct SlidesDoc {
    /// Its versions and history: packages, with the ids seen since it was opened.
    stored: Stored<DeckDoc>,
    /// Its versions read as decks, their parts read into the deck model shared by them
    /// within the session's cache budget.
    decks: Arc<DeckReads>,
    /// The problems it opened with (`ooxml_slides::validate`, 0.1's `validate.check()`),
    /// found the first time something asks ([`SlidesDoc::baseline_problems`]).
    baseline: Baseline,
    /// Its presentation part as it was opened: what an unreadable version's validation names
    /// where the error names no part.
    presentation: String,
    /// The application's minimum text size by kind, as its format was made with: what the
    /// checks list `small_text` against.
    min_text_size: ooxml_tools_slides::TextMinimums,
    /// The application's minimum contrast, as its format was made with.
    min_contrast: Option<ooxml_tools_slides::MinContrast>,
    /// The host's raster, as its format was made with: the faces of an SVG's fallback.
    raster: Option<Arc<SlideRaster>>,
    /// The Office tables, as its format was made with.
    office: Arc<OfficeTables>,
    /// The facts `check` found of the newest version it was asked of.
    checks: CheckMemos,
    /// Its embedded faces' measure tables, kept across its versions until an edit changes
    /// the faces it lists or their font parts, with the application's font folders: what its
    /// checks, its pictures and its changes feed answer a face name by.
    faces: Arc<FaceMemo>,
    /// What its slides are drawn with: the host's raster with the embedded faces a slide
    /// names, kept for the last faces drawn while the cache budget holds their bytes.
    drawn: DeckRaster,
    /// Its text bodies laid out, kept across its versions until an edit changes a body, its
    /// frame or what it is measured with: a text edit lays out the shape it wrote again, not
    /// every body on its slide.
    layouts: LayoutMemo,
    /// Its pictures decoded small, kept across its versions by their content: what the
    /// contrast of text over them is measured with.
    small_pictures: SmallMemo,
    /// What its versions' validation found, kept by what each problem was found from, so
    /// that a version is validated again only where its edits wrote.
    validator: Validator,
    /// Its slides drawn by `render`, kept by what they draw.
    images: SlideImages,
    /// Its changes feed (the live view's).
    feed: DeckFeed,
    /// Its redline, where it has one: document state beside its versions, not a step
    /// ([`crate::redline`]).
    redline: RwLock<Option<Redline>>,
    /// The session's nonce: a save's token, `<nonce>-<seq>`, which its copies' marks name.
    nonce: String,
}

/// The problems a deck opened with, found the first time something asks: open reads the
/// deck's structure only, and a call that needs no problems (a read, a render) never parses
/// every slide for them. The deck as opened is kept for it (its package's parts are shared
/// with the versions after it).
struct Baseline {
    opened: Deck,
    found: OnceLock<Vec<Problem>>,
}

impl ooxml_tools_slides::OpenedProblems for SlidesDoc {
    fn problems(&self) -> &[Problem] {
        self.baseline_problems()
    }

    /// By the deck's own validator, which keeps what it found of the version it checked
    /// last: a check or a render finds again only the parts that differ from it.
    fn validation(&self, deck: &Deck) -> (Vec<Problem>, Validation) {
        ooxml_tools_slides::problems::validation_by(&self.validator, deck, self.baseline_problems())
    }
}

impl SlidesDoc {
    /// Whether the problems the deck opened with have been found yet: not at open, nor by a
    /// call that needs none of them (a read, a render).
    #[must_use]
    pub fn problems_found(&self) -> bool {
        self.baseline.found.get().is_some()
    }

    /// The problems the deck opened with: found once, the first time any caller asks (a
    /// caller asking meanwhile waits for them), by the deck's validator, which then holds
    /// the deck as opened as the version it checked last, as it did when open found them.
    fn baseline_problems(&self) -> &[Problem] {
        self.baseline.found.get_or_init(|| {
            self.validator
                .check(&self.baseline.opened)
                .iter()
                .map(ooxml_tools_slides::problems::problem)
                .collect()
        })
    }

    /// Run `edit` on the head as `caller`, outside any tool call (the application's own
    /// change, or another writer beside the tools): one step of no tool's, the ids it drew
    /// kept by the ledger.
    ///
    /// # Errors
    /// The edit's refusal, nothing changed; the store's, as a tool's error.
    pub fn edit(&self, caller: &Caller, edit: &dyn DeckEdit) -> Result<Edited, ToolError> {
        let made = Mutex::new(None);
        let editor = CallEditor {
            store: self.stored.store(),
            decks: &self.decks,
            caller,
            txn: None,
            sent: &[],
            made: &made,
            measuring: self.measuring("", None),
        };
        let edited = editor.run(edit)?;
        let last = made
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
            .and_then(|m| m.downcast::<Made>().ok());
        if let Some(made) = last {
            self.stored.stepped(made.last.seq().0, made.last.number(), None);
        }
        Ok(edited)
    }

    /// The deck `run`'s call reads, and its arguments with their addresses read against `given`.
    fn addressed(&self, given: &Given, tool: &dyn Tool, run: &FormatRun<'_>) -> Result<(Deck, Addressed), ToolError> {
        let deck = self.deck(run.doc.any());
        let deck = deck.map_err(|error| ToolError::internal(error.to_string(), WHERE))?;
        let sent = (run.arguments, &run.context.values.markup[..]);
        let read = Addressed::of(given, source_given(run).as_ref(), tool, sent)?;
        Ok((deck, read))
    }

    /// What draws the slides of a call `run`, where the host has a raster.
    fn drawing<'a>(&'a self, run: &'a FormatRun<'_>) -> Option<SlideDrawing<'a>> {
        self.raster.as_ref().map(|raster| SlideDrawing {
            raster,
            images: &self.images,
            budgets: &run.context.image_budgets,
            faces: &self.faces,
            office: &self.office,
            drawn: &self.drawn,
            fonts: std::sync::OnceLock::new(),
        })
    }

    /// The session's token of the version `at` (`<nonce>-<seq>`): a save's, as its copies'
    /// marks name it, or a base's.
    fn token(&self, at: &AnyVersion) -> String {
        format!("{}-{}", self.nonce, at.seq())
    }

    /// `at` read as a deck.
    fn deck(&self, at: &AnyVersion) -> Result<Deck, SessionError> {
        self.read(at).map_err(SessionError::format)
    }

    /// `at` read as a deck, the deck's own error where it cannot be (kept for the version,
    /// [`DeckReads`]; a read that fails is never kept).
    fn read(&self, at: &AnyVersion) -> Result<Deck, SlidesError> {
        match at.snapshot::<DeckDoc>() {
            Some(version) => self.decks.of(version),
            None => self.decks.read(at.package()),
        }
    }

    /// The slides `last` holds and `before` does not (`s:257`); none where either cannot be read.
    fn new_slides(&self, before: &AnyVersion, last: &AnyVersion) -> Vec<String> {
        let (Ok(then), Ok(now)) = (self.read(before), self.read(last)) else {
            return Vec::new();
        };
        let new = now.slides().iter().filter(|s| then.slide(s.id).is_none());
        new.map(|s| format!("s:{}", s.id)).collect()
    }

    /// `deck`'s problems against those it opened with (0.1's `validate_delta`: the save
    /// gate's comparison).
    fn validation_of(&self, deck: &Deck) -> Validation {
        ooxml_tools_slides::problems::validation_by(&self.validator, deck, self.baseline_problems()).1
    }

    /// The validation of a version that cannot be read as a deck (`error`): one new problem,
    /// `unreadable_part`, naming the part the error names (the presentation part as opened
    /// where it names none).
    fn unreadable(&self, error: &SlidesError) -> Validation {
        let part = match error {
            SlidesError::Package(OpcError::Xml { part, .. } | OpcError::NoPart(part)) => part,
            _ => &self.presentation,
        };
        Validation::unreadable(part, self.baseline_problems().len())
    }

    /// The checks of a version that cannot be read as a deck (`error`): no slide measured and
    /// its validation [`Self::unreadable`], so that the reply says the check could not run
    /// rather than carry no checks, which reads as nothing found.
    fn unreadable_checks(&self, error: &SlidesError) -> Map<String, Value> {
        let mut checks = Map::new();
        checks.insert("validate".into(), self.unreadable(error).to_json());
        checks
    }

    /// The checks of `deck` after a call that touched `touched` (one home for every deck
    /// tool: `ooxml_tools_slides::checks`), date fields laid out at the call's date (one for
    /// the whole call, #528; the epoch where the context names none, as a call's).
    /// `beside`: what its edits say beside its reply (`slide_numbers`, `icons`), and what that tells
    /// already;
    /// `wrote`: the shapes, cells and new slides whose words cut in two are told (`broken_word`);
    /// `before`: the deck before the call and what the call changed of it, which its text's contrast
    /// is told against (`None`: it changed nothing, or there is no minimum); `earlier`: the version
    /// before the call, read where its charts' labels are to be compared.
    fn checks_of(
        &self,
        deck: &Deck,
        beside: &Beside,
        (touched, wrote): (&[String], &[String]),
        before: Option<(&Deck, &[Entry])>,
        earlier: Option<&AnyVersion>,
        context: &CallContext,
    ) -> Map<String, Value> {
        let date = context.date.as_deref().unwrap_or_default();
        let measuring = self.measuring(date, context.locale.as_ref());
        let checked = (&self.validation_of(deck), &beside.renumbered[..]);
        let contrast = self.min_contrast.zip(before);
        let earlier = || self.read(earlier?).ok();
        let (slides, wide) = contrast
            .map(|(_, (_, entries))| looks_changed(entries))
            .unwrap_or_default();
        let minimums = ooxml_tools_slides::checks::Minimums {
            text: &self.min_text_size,
            contrast: contrast.map(|(minimum, (before, _))| ooxml_tools_slides::checks::ContrastAsked {
                minimum,
                before,
                pictures: Some(&self.small_pictures),
                slides: &slides,
                wide,
            }),
            before: Some(&earlier),
            told: &beside.told,
        };
        let mut checks =
            ooxml_tools_slides::checks::deck_checks_of(deck, (touched, wrote), measuring, minimums, checked);
        ooxml_tools_slides::followed::into_checks(&beside.followed, &mut checks);
        checks
    }

    /// How the deck's text is measured at `date`, its charts' numbers drawn as `locale` writes them.
    fn measuring<'a>(&'a self, date: &str, locale: Option<&'a ooxml_numfmt::Locale>) -> Measuring<'a> {
        Measuring {
            clock: clock_at(date),
            faces: Some(&self.faces),
            layouts: Some(&self.layouts),
            numbers: locale.unwrap_or(&ooxml_numfmt::EN_US),
            office: &self.office,
            pictures: Opacities(Some(&self.small_pictures)),
        }
    }
}

/// What a call's checks ask of it beside what it touched ([`Finished::format`]).
struct Renumbered {
    /// What its edits say beside its reply. What that `told` itself ends here: [`FormatDoc::checks`]
    /// reads it for this call's reply, a batch's checks and a `check` measure all.
    beside: Beside,
    /// The slides it made (`s:257`).
    slides: Vec<String>,
    /// The version before it.
    before: AnyVersion,
}

/// The slides whose look `entries` changed -- their own, or a layout's, a master's or a theme's that
/// they show -- and whether any did so by one of these.
fn looks_changed(entries: &[Entry]) -> (Vec<u32>, bool) {
    let (mut slides, mut wide) = (Vec::new(), false);
    for entry in entries {
        let affected = match entry {
            Entry::Sheet {
                kind: SheetKind::Slide,
                address,
                ..
            } => std::slice::from_ref(address),
            Entry::Sheet {
                affects: Some(affects), ..
            }
            | Entry::Theme { affects, .. }
            | Entry::Deck { affects, .. } => {
                wide |= !affects.is_empty();
                affects
            }
            Entry::Sheet { .. } | Entry::Part { .. } => &[],
        };
        slides.extend(affected.iter().filter_map(|a| slide_id_of(a)));
    }
    slides.sort_unstable();
    slides.dedup();
    (slides, wide)
}

/// Whether `address` is a whole slide's.
fn is_slide(address: &str) -> bool {
    address.starts_with("s:") && !address.contains(['.', '/'])
}

/// A touched entry as the application reads it.
fn entry_json(entry: &Entry) -> Value {
    let list = |items: &[String]| Value::from(items.to_vec());
    let mut out = Map::new();
    match entry {
        Entry::Sheet {
            kind,
            address,
            made,
            shapes,
            created,
            removed,
            whole,
            notes,
            comments,
            affects,
        } => {
            let key = match kind {
                SheetKind::Slide => "slide",
                SheetKind::Layout => "layout",
                SheetKind::Master => "master",
            };
            out.insert(key.into(), Value::from(address.as_str()));
            if let Some(made) = made {
                let said = if *made { "created" } else { "removed" };
                out.insert(said.into(), list(std::slice::from_ref(address)));
                return Value::Object(out);
            }
            for (name, items) in [("shapes", shapes), ("created", created), ("removed", removed)] {
                if !items.is_empty() {
                    out.insert(name.into(), list(items));
                }
            }
            for (name, flag) in [("whole", whole), ("notes", notes), ("comments", comments)] {
                if *flag {
                    out.insert(name.into(), Value::Bool(true));
                }
            }
            if let Some(affects) = affects {
                out.insert("affects".into(), list(affects));
            }
        }
        Entry::Theme { key, affects } => {
            out.insert("theme".into(), Value::from(key.as_str()));
            out.insert("affects".into(), list(affects));
        }
        Entry::Deck { changes, affects } => {
            out.insert("deck".into(), list(changes));
            if !affects.is_empty() {
                out.insert("affects".into(), list(affects));
            }
        }
        Entry::Part { part, made } => {
            out.insert("part".into(), Value::from(part.as_str()));
            if let Some(made) = made {
                let said = if *made { "created" } else { "removed" };
                out.insert(said.into(), list(std::slice::from_ref(part)));
            }
        }
    }
    Value::Object(out)
}

/// The session's cache budget as the part models' memo reserves from it.
struct Budget(Arc<dyn ooxml_base::CacheBudget>);

impl ooxml_derive::CacheBudget for Budget {
    fn reserve(&self, bytes: usize) -> bool {
        self.0.reserve(bytes)
    }

    fn release(&self, bytes: usize) {
        self.0.release(bytes);
    }

    fn used(&self) -> usize {
        self.0.used()
    }
}

impl FormatDoc for SlidesDoc {
    fn stored(&self) -> &dyn StoredDoc {
        &self.stored
    }

    /// The deck's changes feed: its slides as pages, each naming its slide.
    fn changes(&self, ask: &ooxml_session::FeedAsk<'_>) -> Option<Result<ooxml_session::FeedAnswer, ToolError>> {
        Some(self.feed.changes(ask, &|| self.stored.head()))
    }

    /// The version's package with its redline copies where it has a redline, `app.xml`
    /// brought up to date with the slides it changed since the deck was opened (0.1's
    /// `write_replacements`; [`ooxml_slides::saving::saved_as`]).
    fn save(&self, at: &AnyVersion, _how: ooxml_session::SaveHow) -> Result<ooxml_session::FormatSaved, SessionError> {
        let deck = self.deck(at)?;
        let opened = self.decks.read(&app_base(at)).map_err(SessionError::format)?;
        let guard = self.redline.read().unwrap_or_else(PoisonError::into_inner);
        let token = self.token(at);
        let saved = with_redlined(guard.as_ref(), &token, |redlined| {
            ooxml_slides::saving::saved_as(&deck, &opened, false, redlined)
        })
        .map_err(SessionError::format)?;
        Ok(ooxml_session::FormatSaved {
            data: saved.package.save()?,
            facts: ooxml_session::SaveFacts {
                redline: guard.as_ref().map(|r| r.saved(saved.copies)),
            },
        })
    }

    /// Their file without its redline copies (taken out always, redline or not).
    fn incoming(&self, data: Arc<[u8]>, limits: &ooxml_base::Limits) -> Result<ooxml_opc::Package, SessionError> {
        Ok(crate::refresh::incoming(data, limits)?.package)
    }

    /// Their version taken in; with a redline, the slides only they changed compared with
    /// it from now on ([`Redline::refreshed`]).
    fn refresh(&self, asked: &ooxml_session::RefreshAsk<'_>) -> Result<ooxml_session::FormatRefreshed, SessionError> {
        let (refreshed, moved) = crate::refresh::refreshed(&self.stored, asked)?;
        let mut guard = self.redline.write().unwrap_or_else(PoisonError::into_inner);
        if let (Some(redline), Some(moved)) = (guard.as_mut(), moved) {
            redline.took_in(&moved.cleaned);
            let theirs = crate::redline::slides_of_blocks(&refreshed.blocks);
            let name = self.token(&refreshed.version);
            redline
                .refreshed(&moved.before, &moved.after, &theirs, name)
                .map_err(SessionError::format)?;
        }
        Ok(refreshed)
    }

    fn redline(&self, ask: &ooxml_session::RedlineAsk) -> Option<Result<Value, ToolError>> {
        let mut guard = self.redline.write().unwrap_or_else(PoisonError::into_inner);
        let Some(redline) = guard.as_mut() else {
            if *ask == ooxml_session::RedlineAsk::Off {
                return Some(Ok(serde_json::json!({"redline": "off", "changed": false})));
            }
            return Some(Err(ToolError::refusal(
                ooxml_tools::Refusal::Refused,
                "this deck has no redline: open it with redline=\"hidden-slides\" to keep one",
                ooxml_tools::WayOut::one(Value::from(ooxml_session::HIDDEN_SLIDES)),
            )));
        };
        let head = self.stored.head();
        let token = format!("{}-{}", self.nonce, head.seq().0);
        let answer = redline.answer(ask, head.doc().package(), &token);
        if answer.is_ok() && *ask == ooxml_session::RedlineAsk::Off {
            *guard = None;
        }
        Some(answer)
    }

    fn run(&self, tool: &dyn Tool, run: &FormatRun<'_>) -> ToolResult {
        let given = given_at(run.doc.any());
        let (deck, read) = match self.addressed(&given, tool, run) {
            Ok(read) => read,
            Err(error) => return ToolResult::failed(error),
        };
        let memo = self.checks.at(run.doc.any().seq());
        // a save's redline: its bases, held for the call (a refresh or an accept waits)
        let saving = tool.spec().name.as_str() == "save_document";
        let guard = saving.then(|| self.redline.read().unwrap_or_else(PoisonError::into_inner));
        let token = self.token(run.doc.any());
        let redline = guard.as_ref().and_then(|g| g.as_ref());
        let bases = redline.map(Redline::bases).unwrap_or_default();
        let lookup = redline.map(Redline::lookup);
        let redlined = lookup.as_ref().map(|lookup| ooxml_slides::saving::Redlined {
            save: &token,
            bases: &bases,
            base_of: lookup,
        });
        // read again only for a save: the deck as opened is what app.xml is brought up to date from
        let opened = match saving.then(|| self.decks.read(&app_base(run.doc.any()))).transpose() {
            Ok(opened) => opened,
            Err(error) => return ToolResult::failed(ToolError::internal(error.to_string(), WHERE)),
        };
        let editor = CallEditor {
            store: self.stored.store(),
            decks: &self.decks,
            caller: &run.context.caller,
            txn: run.txn,
            sent: &read.sent,
            made: run.made,
            measuring: self.measuring(run.date, run.locale),
        };
        let others = others_of(run);
        let drawing = self.drawing(run);
        let call = SlidesCall {
            deck: &deck,
            editor: &editor,
            name: run.named,
            cancel: run.cancel,
            baseline: self,
            language: run.locale.map_or("en-US", |l| l.language.as_ref()),
            limits: &run.context.limits,
            date: run.date,
            batch: run.txn.is_some(),
            written: &run.context.values.written,
            markup: &read.markup,
            styled: run.context.values.styled.as_ref(),
            blobs: run.context.blobs.as_deref(),
            pictures: ooxml_tools_pictures::PictureInputs {
                assets: run.context.assets.as_deref(),
                kept: run.context.kept.as_deref(),
                fonts: self.raster.as_deref().map(SlideRaster::fonts),
            },
            sources: sources_of(run),
            checking: ooxml_tools_slides::DeckChecking {
                minimums: &self.min_text_size,
                contrast: self.min_contrast,
                memo: Some(&memo),
                faces: Some(&self.faces),
                layouts: Some(&self.layouts),
                pictures: Some(&self.small_pictures),
                scales: Some(ooxml_session::scales::read_kept),
            },
            opened: opened.as_ref(),
            redline: redlined.as_ref(),
            others: ooxml_tools_slides::DeckOthers::new(&others),
            drawing: drawing.as_ref().map(|d| d as &dyn ooxml_tools_slides::DeckDrawing),
            office: &self.office,
        };
        let mut effects = OpEffects::default();
        let mut env = CallEnv {
            cancel: run.cancel,
            format: &call,
            effects: &mut effects,
            typed: run.typed,
        };
        let mut result = run_named(&deck, tool, read.arguments, &mut env);
        effects.give_to(&mut result);
        with_gone(run.made, &mut result);
        crate::addresses::said(&given, &mut result);
        result
    }

    fn finish(&self, made: Box<dyn Any + Send>, _run: &FormatRun<'_>) -> Option<Finished> {
        let made = *made.downcast::<Made>().ok()?;
        let (before, last) = (Stored::<DeckDoc>::any(made.before), Stored::<DeckDoc>::any(made.last));
        let slides = self.new_slides(&before, &last);
        let from = before.clone();
        Some(Finished {
            first: made.first.seq().0,
            before,
            last,
            batch: made.batch,
            format: Some(Arc::new(Renumbered {
                beside: made.beside,
                slides,
                before: from,
            })),
            lock: LockSpent {
                held: made.held,
                waited: made.waited,
            },
        })
    }

    fn baseline(&self) -> Vec<Problem> {
        self.baseline_problems().to_vec()
    }

    /// A slide's number by reference (`{{slide:s:262}}`), read at the version the op reads.
    fn own_fact(
        &self,
        at: &AnyVersion,
        txn: Option<&dyn OpTxn>,
        prefix: &str,
        name: &str,
    ) -> Option<ooxml_session::OwnFact> {
        if prefix != ooxml_tools_slides::slide_refs::PREFIX {
            return None;
        }
        let current = txn.and_then(|t| t.current::<DeckDoc>()).map(Stored::<DeckDoc>::any);
        let at = current.as_ref().unwrap_or(at);
        let deck = self.deck(at).map_err(|e| ToolError::internal(e.to_string(), WHERE));
        Some(deck.and_then(|deck| {
            let name = crate::addresses::in_text(&given_at(at), name)?;
            ooxml_tools_slides::slide_refs::slide_number(&deck, &name)
        }))
    }

    /// The save gate's comparison. A version that cannot be read as a deck is one new
    /// problem, `unreadable_part`, naming the part it could not read (the presentation part as
    /// opened where the error names none), so the gate refuses the save rather than skip the
    /// check, as a workbook's.
    fn validation(&self, at: &AnyVersion) -> Option<Validation> {
        Some(match self.read(at) {
            Ok(deck) => self.validation_of(&deck),
            Err(error) => self.unreadable(&error),
        })
    }

    /// 0.1's checks after a changing call: the slides it touched (and those a layout or
    /// master it touched shows on) measured, and the validation delta.
    fn checks(
        &self,
        at: &AnyVersion,
        made: Option<&(dyn Any + Send + Sync)>,
        touched: &[String],
        context: &CallContext,
    ) -> Option<Map<String, Value>> {
        let made = made.and_then(|m| m.downcast_ref::<Renumbered>());
        let slides = made.map_or(&[][..], |m| &m.slides);
        let beside = made.map_or_else(Beside::default, |m| m.beside.clone());
        // a slide it only moved or styled holds words that were cut before it
        let wrote = touched.iter().filter(|a| !is_slide(a) || slides.contains(a));
        let wrote: Vec<String> = wrote.cloned().collect();
        let earlier = made.map(|m| &m.before);
        let before = earlier.filter(|_| self.min_contrast.is_some());
        let before = before.and_then(|version| self.read(version).ok());
        Some(match self.read(at) {
            Ok(deck) => {
                let entries = before.as_ref().map(|then| ooxml_slides::touched::touched(then, &deck));
                let before = before.as_ref().zip(entries.as_deref());
                self.checks_of(&deck, &beside, (touched, &wrote), before, earlier, context)
            }
            Err(error) => self.unreadable_checks(&error),
        })
    }

    /// A batch's checks: what its ops touched read from what it changed (each slide, layout
    /// and master whose drawing changed), and the slide numbers by reference its ops kept
    /// current, as their net (0.1 lists them at the outermost batch's end).
    fn batch_checks(
        &self,
        before: Option<&AnyVersion>,
        after: &AnyVersion,
        made: Option<&(dyn Any + Send + Sync)>,
        context: &CallContext,
        _cancel: &ooxml_session::CallCancel<'_>,
    ) -> Option<Map<String, Value>> {
        let now = match self.read(after) {
            Ok(now) => now,
            Err(error) => return Some(self.unreadable_checks(&error)),
        };
        let then = before.and_then(|b| self.deck(b).ok());
        let entries = then.as_ref().map(|then| ooxml_slides::touched::touched(then, &now));
        let mut wrote = Vec::new();
        let touched: Vec<String> = entries
            .clone()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|entry| match entry {
                // review comments change no drawing: a sheet whose only change is its comments is
                // not measured (0.1 reads a comment's address, `c:...`, as no slide)
                Entry::Sheet {
                    address,
                    made,
                    shapes,
                    whole,
                    notes,
                    ..
                } if made.is_some() || !shapes.is_empty() || whole || notes => {
                    if made == Some(true) {
                        wrote.push(address.clone());
                    } else {
                        wrote.extend(shapes);
                    }
                    Some(address)
                }
                _ => None,
            })
            .collect();
        let made = made.and_then(|m| m.downcast_ref::<Renumbered>());
        let beside = Beside {
            told: Vec::new(),
            ..made.map_or_else(Beside::default, |m| m.beside.clone())
        };
        let changed = then.as_ref().zip(entries.as_deref());
        Some(self.checks_of(&now, &beside, (&touched, &wrote), changed, before, context))
    }

    /// What two ops say beside, as one ([`Beside::then`]).
    fn merged_made(
        &self,
        earlier: Arc<dyn Any + Send + Sync>,
        later: Arc<dyn Any + Send + Sync>,
    ) -> Arc<dyn Any + Send + Sync> {
        match (earlier.downcast_ref::<Renumbered>(), later.downcast_ref::<Renumbered>()) {
            (Some(earlier), Some(now)) => Arc::new(Renumbered {
                beside: earlier.beside.clone().then(now.beside.clone()),
                slides: earlier.slides.iter().chain(&now.slides).cloned().collect(),
                before: earlier.before.clone(),
            }),
            _ => later,
        }
    }

    /// What a call touched in the deck's own addresses (0.1's `touched.py`).
    fn touched(&self, before: &AnyVersion, after: &AnyVersion, _made: Option<&(dyn Any + Send + Sync)>) -> Vec<Value> {
        let (Ok(then), Ok(now)) = (self.deck(before), self.deck(after)) else {
            return Vec::new();
        };
        ooxml_slides::touched::touched(&then, &now)
            .iter()
            .map(entry_json)
            .collect()
    }

    /// The texts a check of numbers reads in a deck (`ooxml_tools_slides::check::number_texts`):
    /// each text's scope its slide (`{"slides": ["s:256"]}`), its place the slide.
    fn scale_values(
        &self,
        at: &AnyVersion,
        scale: &ooxml_session::scales::Scale,
        read: &ooxml_session::ValueRead<'_>,
    ) -> Option<Result<ooxml_session::ReadValues, ToolError>> {
        let deck = match self.deck(at) {
            Ok(deck) => deck,
            Err(e) => return Some(Err(ToolError::internal(e.to_string(), "scale_values"))),
        };
        let steps: Vec<(String, String)> = scale.steps.iter().map(|s| (s.fill.clone(), s.text.clone())).collect();
        Some(
            ooxml_tools_slides::scales::scale_values(&deck, &scale.targets, &steps, read.scope, scale.labels).map(
                |values| ooxml_session::ReadValues {
                    values,
                    warnings: Vec::new(),
                },
            ),
        )
    }

    fn number_texts(
        &self,
        at: &AnyVersion,
        read: &ooxml_session::ValueRead<'_>,
    ) -> Option<Result<ooxml_session::ReadTexts, ToolError>> {
        let deck = match self.deck(at) {
            Ok(deck) => deck,
            Err(e) => return Some(Err(ToolError::internal(e.to_string(), "number_texts"))),
        };
        let found = match ooxml_tools_slides::check::number_texts(&deck, read.scope) {
            Ok(found) => found,
            Err(e) => return Some(Err(e)),
        };
        let texts = found
            .into_iter()
            .map(|text| {
                let mut scope = Map::new();
                scope.insert("slides".into(), Value::from(vec![text.slide.clone()]));
                let mut place = Map::new();
                place.insert("slide".into(), Value::from(text.slide));
                ooxml_session::numbers::NumberText {
                    at: text.at,
                    text: text.text,
                    written: text.written,
                    scope,
                    place,
                }
            })
            .collect();
        Some(Ok(ooxml_session::ReadTexts {
            texts,
            warnings: Vec::new(),
        }))
    }

    /// pptx-agent's summary of an opened deck: its slides, title, size in points, and what
    /// to call next.
    fn summary(&self, at: &AnyVersion) -> Option<Map<String, Value>> {
        let deck = self.deck(at).ok()?;
        let (width, height) = deck.size();
        let points = |emu: i64| Value::from(round2(emu as f64 / EMU_PER_POINT));
        let mut size = Map::new();
        size.insert("w".into(), points(width));
        size.insert("h".into(), points(height));
        let mut out = Map::new();
        out.insert("slides".into(), Value::from(deck.slides().len()));
        out.insert("title".into(), deck.title().map_or(Value::Null, Value::from));
        out.insert("size".into(), Value::Object(size));
        out.insert("next".into(), Value::from("call describe"));
        Some(out)
    }

    /// pptx-agent 0.1's `Document.provenance()`: each frame's source record and each
    /// shape's or table's text facts still true, by shape address
    /// (`ooxml_tools_slides::provenance`).
    fn provenance(&self, at: &AnyVersion) -> Result<ooxml_session::KeptRecords, SessionError> {
        ooxml_tools_slides::provenance::deck_provenance(&self.deck(at)?).map_err(SessionError::format)
    }

    /// 0.1's reply of a new deck: its slides, size and layouts.
    fn made(&self, at: &AnyVersion, id: &str, _described: &Map<String, Value>) -> Option<(String, Map<String, Value>)> {
        crate::new_deck::made_reply(&self.deck(at).ok()?, id)
    }

    /// The addresses given here that name another editor's since their version came in, which
    /// the file does not say; none where there are none, as in a deck no version came in to.
    /// Its seen-id ledger is not saved, so after a reopen only the file's ids count (as in
    /// pptx-agent 0.1 and PowerPoint).
    fn state(&self, at: &AnyVersion) -> Option<String> {
        let given = given_at(at);
        (!given.is_empty()).then(|| serde_json::json!({ GIVEN: given.to_json() }).to_string())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// `tool` run on `deck` with the arguments `given`, each shape or placeholder named on its
/// slide (`s:257/title`), where the tool takes an address, read as that shape's address on
/// `deck`, the version the call reads ([`ooxml_tools_slides::placeholders`]).
fn run_named(deck: &Deck, tool: &dyn Tool, given: Map<String, Value>, env: &mut CallEnv<'_>) -> ToolResult {
    let mut arguments = Value::Object(given);
    let paths = tool.spec().paths(Holding::Refs);
    let read = each_declared(&mut arguments, &paths, &mut |value, field| {
        let named = value.as_str().map_or(Ok(None), |text| {
            ooxml_tools_slides::placeholders::named(deck, text, field)
        })?;
        if let Some(address) = named {
            *value = Value::from(address);
        }
        Ok(())
    });
    match (read, arguments) {
        (Ok(()), Value::Object(arguments)) => tool.run(&arguments, env),
        (Ok(()), _) => ToolResult::failed(ToolError::internal("arguments read to no object", WHERE)),
        (Err(error), _) => ToolResult::failed(error),
    }
}

/// The rows the call `run` names, as its tools read them.
fn sources_of<'a>(run: &'a FormatRun<'_>) -> ooxml_tools_slides::DeckSources<'a> {
    ooxml_tools_slides::DeckSources {
        rows: &run.context.values.sources,
        merge: run.context.sources_merge.as_deref().map(|m| m as _),
        locale: run.locale,
    }
}

/// The other decks the call `run` names (import's source), read as decks; any other kind of
/// document is not among them.
fn others_of(run: &FormatRun<'_>) -> Vec<(String, Deck)> {
    run.others
        .iter()
        .filter(|(_, opened)| opened.kind() == ooxml_session::DocKind::Pptx)
        .filter_map(|(name, opened)| Some((name.clone(), Deck::read(opened.any().package().clone()).ok()?)))
        .collect()
}

/// What `run` makes of a save with `redline`'s copies (`None`: none), the save `token`.
fn with_redlined<T>(
    redline: Option<&Redline>,
    token: &str,
    run: impl FnOnce(Option<&ooxml_slides::saving::Redlined<'_>>) -> T,
) -> T {
    let Some(redline) = redline else {
        return run(None);
    };
    let bases = redline.bases();
    let lookup = redline.lookup();
    run(Some(&ooxml_slides::saving::Redlined {
        save: token,
        bases: &bases,
        base_of: &lookup,
    }))
}

/// The addresses given of the deck the call `run` copies a slide from, where it names one.
fn source_given(run: &FormatRun<'_>) -> Option<Given> {
    let name = run.arguments.get("source_doc")?.as_str()?;
    let (_, opened) = run.others.iter().find(|(other, _)| other == name)?;
    Some(given_at(opened.any()))
}

/// The addresses given that name another editor's at `at`.
fn given_at(at: &AnyVersion) -> Given {
    at.snapshot::<DeckDoc>()
        .map_or_else(Given::default, |version| version.doc().given().clone())
}

/// The package whose slides `at`'s `app.xml` describes, which a save brings it up to date
/// from: as the deck was opened, or as another editor's version came in
/// ([`DeckDoc::app_base`]).
fn app_base(at: &AnyVersion) -> Package {
    at.snapshot::<DeckDoc>()
        .map_or_else(|| at.package().clone(), |version| version.doc().app_base().clone())
}
