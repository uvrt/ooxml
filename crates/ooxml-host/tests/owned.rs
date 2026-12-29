//! Every cache has an owner (round 70, A1): what a host's decks keep to draw them -- their
//! pictures, backdrops and fonts -- goes with the host, and what a session keeps goes when it
//! shuts down: `ooxml_base::held` is back at its baseline after every round of open, render
//! and close. One test in its own binary, as the counts are the process's.
//!
//! The deck is made up (ooxml-tools-slides' add_picture reference deck: two slides, two
//! pictures).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, PartStore};
use ooxml_fonts::FontBundle;
use ooxml_host::{CallAs, DeckFontCache, DeckFontDirs, Host, HostBuilder, HostSession, HostSettings};
use ooxml_raster::DiskFonts;
use ooxml_session::{DocKind, SessionConfig};
use ooxml_session_slides::SlidesFormat;
use ooxml_store::StoreConfig;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const DECK: &[u8] = include_bytes!("../../ooxml-tools-slides/src/shapes/add_picture/pictures.pptx");

struct Still;

impl Clock for Still {
    fn now(&self) -> Timestamp {
        Timestamp {
            seconds: 1_767_603_600,
            nanos: 0,
        }
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

struct NoFonts;

impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}

struct NoParts;

impl PartStore for NoParts {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }
    fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Ok(())
    }
}

struct Unlimited;

impl CacheBudget for Unlimited {
    fn reserve(&self, _: usize) -> bool {
        true
    }
    fn release(&self, _: usize) {}
    fn used(&self) -> usize {
        0
    }
}

struct Never;

impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn context() -> Context {
    Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: ooxml_base::Limits::default(),
        locale: ooxml_base::Locale::default(),
    }
}

fn bundle() -> FontBundle {
    let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
    FontBundle::open(&DiskFonts, &files.to_string_lossy()).unwrap()
}

/// A host of decks drawn with the bundle, its fonts read through `cache`.
fn deck_host(cache: &Arc<DeckFontCache>) -> Host {
    let dirs = DeckFontDirs {
        own: Vec::new(),
        bundle: bundle(),
    };
    HostBuilder::new(HostSettings::default())
        .deck_with_fonts(
            SlidesFormat::new(ooxml_fonts::testing::repo_office_tables()),
            dirs,
            cache,
        )
        .build()
}

fn held() -> BTreeMap<&'static str, usize> {
    ooxml_base::held::held().into_iter().collect()
}

fn call(session: &HostSession, tool: &str, arguments: Value) -> Value {
    Value::Object(session.call(tool, arguments, &CallAs::default()).unwrap().to_json())
}

#[test]
fn a_host_and_its_sessions_let_go_of_what_they_hold() {
    let baseline = held();
    let cache = Arc::new(DeckFontCache::new());
    for round in 0..3 {
        let host = Arc::new(deck_host(&cache));
        let session = host.session(
            SessionConfig {
                store: StoreConfig::default(),
                locale: None,
                fixed_time: None,
            },
            context(),
        );
        let d = session.open(Arc::from(DECK), DocKind::Pptx, "pictures.pptx").unwrap();
        let rendered = call(
            &session,
            "render",
            json!({"doc": d.to_string(), "slides": [1, 2], "width": 640}),
        );
        assert_eq!(rendered["ok"], json!(true), "{rendered}");
        let during = held();
        assert!(during["deck_pictures"] > baseline["deck_pictures"], "{during:?}");
        assert!(during["deck_fonts"] > baseline["deck_fonts"], "{during:?}");

        session.shutdown();
        assert!(session.session().documents().is_empty());
        let after = call(&session, "render", json!({"doc": d.to_string(), "slides": [1]}));
        assert_eq!(
            after["ok"],
            json!(false),
            "a shut-down session holds no document: {after}"
        );
        // the host's picture cache and fonts are the host's: held while it lives
        assert_eq!(held()["deck_fonts"], during["deck_fonts"]);
        drop(session);
        drop(host);
        assert_eq!(held(), baseline, "round {round}: everything let go with its owner");
        assert_eq!(cache.counts().entries, 0);
    }
    assert_eq!(
        cache.counts().misses,
        3,
        "each host read its fonts: no static kept them"
    );
}
