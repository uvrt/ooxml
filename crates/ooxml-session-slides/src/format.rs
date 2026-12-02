//! Owns: [`SlidesFormat`] (the deck kind: its tools, hints and host facts; detection, opening
//! and the refusal of a new deck until its port) and [`SlidesDoc`] (one open deck: its
//! versions in the shared store as [`DeckDoc`]s, packages with their seen-id ledger, its lossless save, `open_document`'s summary,
//! and its tool calls run on the deck at the version each reads).
//!
//! Must not: change a deck but through the store, or keep state a refused call left: a
//! refused call changes nothing.

use crate::call::SlidesCall;
use crate::model::DeckDoc;
use ooxml_base::pyfmt::round2;
use ooxml_opc::Package;
use ooxml_session::assets::AssetSearch;
use ooxml_session::problems::Problem;
use ooxml_session::{
    AnyVersion, DocKind, Finished, Format, FormatDoc, FormatRun, NewDocument, OpenEnv, Registry, SessionError,
    StoreClock, Stored, StoredDoc,
};
use ooxml_slides::{is_deck, Deck, PartModels, EMU_PER_POINT};
use ooxml_store::Store;
use ooxml_tools::roles::HostFacts;
use ooxml_tools::{CallEnv, OpEffects, Tool, ToolError, ToolResult, WayOut};
use ooxml_tools_slides::{FIND_ASSET, SERVED};
use serde_json::{Map, Value};
use std::any::Any;
use std::sync::Arc;

/// Where a deck's internal errors say they came from.
const WHERE: &str = "session-slides";

/// PowerPoint decks, as a session holds them.
#[derive(Debug, Clone, Default)]
pub struct SlidesFormat {
    /// The application configured an asset catalogue (`deck_format(assets=...)`):
    /// `ppt_find_asset` is offered and `ppt_add_picture` takes `asset`.
    pub assets: bool,
    /// The application's minimum text size by kind of deck text (`deck_format(min_text_size=...)`,
    /// read with [`ooxml_tools_slides::text_minimums`]; never a tool argument): what the
    /// checks of the ported tools report text below. Empty: no minimum.
    pub min_text_size: ooxml_tools_slides::TextMinimums,
}

impl Format for SlidesFormat {
    fn kind(&self) -> DocKind {
        DocKind::Pptx
    }

    fn register(&self, tools: &mut Registry) {
        ooxml_tools_slides::register(&mut tools.registrar(self.kind()));
        let assets = self.assets;
        tools.respecify(self.kind(), "ppt_add_picture", |spec| {
            ooxml_tools_slides::picture_with_assets(spec, assets);
        });
    }

    fn asset_search(&self) -> Option<AssetSearch> {
        self.assets.then_some(AssetSearch {
            name: FIND_ASSET,
            group: "ppt_objects",
            places_with: "ppt_add_picture asset",
        })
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

    fn open(&self, package: Package, env: &OpenEnv<'_>) -> Result<Arc<dyn FormatDoc>, SessionError> {
        let models = Arc::new(PartModels::new(Arc::new(Budget(Arc::clone(&env.context.budget)))));
        let deck = Deck::read_with(package.clone(), Arc::clone(&models)).map_err(SessionError::format)?;
        let baseline = ooxml_slides::validate::check(&deck)
            .iter()
            .map(ooxml_tools_slides::problems::problem)
            .collect();
        let clock = Arc::new(StoreClock(Arc::clone(&env.context.clock)));
        Ok(Arc::new(SlidesDoc {
            stored: Stored::new(Store::new(DeckDoc::opened(package), env.store, clock)),
            models,
            baseline,
        }))
    }

    fn detect(&self, bytes: &[u8], name: &str) -> bool {
        is_deck(bytes, name)
    }

    /// A deck's texts are a check of numbers' (as pptx-agent 0.1 read them): refused as not
    /// supported until their port ([`SlidesDoc`]'s `number_texts`).
    fn gives_number_texts(&self) -> bool {
        true
    }

    fn new_document(&self, made: &NewDocument<'_>, _env: &OpenEnv<'_>) -> Result<Vec<u8>, ToolError> {
        let way_out = WayOut::names(SERVED).unwrap_or_else(|| WayOut::call(made.retry.clone()));
        Err(ToolError::not_supported("new_document of a deck", way_out))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// One open deck.
pub struct SlidesDoc {
    /// Its versions and history: packages, with the ids seen since it was opened.
    stored: Stored<DeckDoc>,
    /// Its parts read into the deck model, shared by its versions within the session's
    /// cache budget.
    models: Arc<PartModels>,
    /// The problems it opened with (`ooxml_slides::validate`, 0.1's `validate.check()`).
    baseline: Vec<Problem>,
}

impl SlidesDoc {
    /// `at` read as a deck.
    fn deck(&self, at: &AnyVersion) -> Result<Deck, SessionError> {
        Deck::read_with(at.package().clone(), Arc::clone(&self.models)).map_err(SessionError::format)
    }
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

    fn save(&self, at: &AnyVersion, _checked: bool) -> Result<Vec<u8>, SessionError> {
        Ok(at.package().save()?)
    }

    fn run(&self, tool: &dyn Tool, run: &FormatRun<'_>) -> ToolResult<Value> {
        let deck = match self.deck(run.doc.any()) {
            Ok(deck) => deck,
            Err(error) => return ToolResult::failed(ToolError::internal(error.to_string(), WHERE)),
        };
        let call = SlidesCall {
            deck: &deck,
            name: run.named,
            cancel: run.cancel,
            baseline: &self.baseline,
            language: run.locale.map_or("en-US", |l| l.language.as_ref()),
            limits: &run.context.limits,
            date: run.date,
        };
        let mut effects = OpEffects::default();
        let mut env = CallEnv {
            cancel: run.cancel,
            format: &call,
            effects: &mut effects,
        };
        let mut result = tool.run(run.arguments, &mut env);
        effects.give_to(&mut result);
        result
    }

    fn finish(&self, _made: Box<dyn Any + Send>, _run: &FormatRun<'_>) -> Option<Finished> {
        None
    }

    fn baseline(&self) -> Vec<Problem> {
        self.baseline.clone()
    }

    /// The texts a check of numbers reads in a deck: not served until the deck's facts are
    /// ported (R5), nothing read.
    fn number_texts(
        &self,
        _at: &AnyVersion,
        _read: &ooxml_session::ValueRead<'_>,
    ) -> Option<Result<ooxml_session::ReadTexts, ToolError>> {
        let way_out = WayOut::names(SERVED).unwrap_or_else(|| WayOut::one(Value::from(SERVED[0])));
        Some(Err(ToolError::not_supported("check numbers on a deck", way_out)))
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

    /// None: a deck keeps no state beside its bytes. Its seen-id ledger is not saved, so
    /// after a reopen only the file's ids count (as in pptx-agent 0.1 and PowerPoint).
    fn state(&self, _at: &AnyVersion) -> Option<String> {
        None
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
