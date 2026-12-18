//! Owns: how a [`Host`] is put together, the one way every embedder makes one (the Python
//! binding, the host replay, the benches, an application's own server): the formats in the
//! order given, each kind the toolbox does not offer held as packages with no tools, the asset
//! catalogue offered by the formats of the kinds named, a deck's fonts read through the
//! embedder's [`DeckFontCache`] only where decks are offered -- drawn with by a raster of the
//! host's own, its picture caches within [`HostSettings::picture_cache_bytes`] and dropped with
//! the host --, and the session tools.
//!
//! Must not: read an embedder's own settings' form (JSON, Python keywords): each comes typed.

use crate::fonts::{DeckFontCache, DeckFontDirs};
use crate::session::{Host, HostSettings};
use crate::tools::HostTools;
use crate::SessionTools;
use ooxml_session::{DocKind, Format, PackageFormat};
use ooxml_session_sheets::SheetsFormat;
use ooxml_session_slides::SlidesFormat;
use ooxml_session_word::WordFormat;
use ooxml_slides_render::SlideRaster;
use std::sync::Arc;

/// One format of the host, in the order given.
enum Slot {
    Word(Box<WordFormat>),
    Deck(Box<SlidesFormat>),
    Workbook(SheetsFormat),
    Other(Arc<dyn Format>),
}

/// A [`Host`] being put together: [`HostBuilder::new`] with the host's settings, its formats
/// in order, then [`HostBuilder::build`].
pub struct HostBuilder {
    settings: HostSettings,
    slots: Vec<Slot>,
    kinds: Option<Vec<DocKind>>,
    asset_kinds: Option<Vec<DocKind>>,
    deck_fonts: Option<(DeckFontDirs, Arc<DeckFontCache>)>,
    own: Arc<dyn SessionTools>,
}

impl HostBuilder {
    /// A host with `settings`, no format yet, its session tools [`HostTools`].
    #[must_use]
    pub fn new(settings: HostSettings) -> HostBuilder {
        HostBuilder {
            settings,
            slots: Vec::new(),
            kinds: None,
            asset_kinds: None,
            deck_fonts: None,
            own: Arc::new(HostTools),
        }
    }

    /// Word's format, next. Its `assets` is set at [`HostBuilder::build`] ([`HostBuilder::asset_kinds`]).
    #[must_use]
    pub fn word(mut self, format: WordFormat) -> HostBuilder {
        self.slots.push(Slot::Word(Box::new(format)));
        self
    }

    /// The deck format, next. Its `assets` is set at [`HostBuilder::build`], and its `raster` and
    /// `folders` too where [`HostBuilder::deck_fonts`] names folders.
    #[must_use]
    pub fn deck(mut self, format: SlidesFormat) -> HostBuilder {
        self.slots.push(Slot::Deck(Box::new(format)));
        self
    }

    /// The workbook format, next.
    #[must_use]
    pub fn workbook(mut self, format: SheetsFormat) -> HostBuilder {
        self.slots.push(Slot::Workbook(format));
        self
    }

    /// Any other format, next, as it is (a package format, a replay's frozen one, a test's).
    #[must_use]
    pub fn format(mut self, format: Arc<dyn Format>) -> HostBuilder {
        self.slots.push(Slot::Other(format));
        self
    }

    /// The kinds whose tools the toolbox offers: a format of another kind holds its documents
    /// as packages ([`PackageFormat`]), with no tools, and a deck's fonts are not read unless
    /// decks are offered. Not called: every kind.
    #[must_use]
    pub fn kinds(mut self, kinds: Vec<DocKind>) -> HostBuilder {
        self.kinds = Some(kinds);
        self
    }

    /// The kinds whose formats offer the settings' asset catalogue (Word's and the deck's).
    /// Not called: every kind. With no catalogue, none.
    #[must_use]
    pub fn asset_kinds(mut self, kinds: Vec<DocKind>) -> HostBuilder {
        self.asset_kinds = Some(kinds);
        self
    }

    /// The folders the deck format draws and measures with, read through `cache` (once per
    /// set of folders while the cache keeps it) when the host is built and decks are offered.
    #[must_use]
    pub fn deck_fonts(mut self, dirs: DeckFontDirs, cache: &Arc<DeckFontCache>) -> HostBuilder {
        self.deck_fonts = Some((dirs, Arc::clone(cache)));
        self
    }

    /// What runs the session tools ([`HostTools`] unless given).
    #[must_use]
    pub fn own(mut self, own: Arc<dyn SessionTools>) -> HostBuilder {
        self.own = own;
        self
    }

    /// The host. Reads a deck's fonts where [`HostBuilder::deck_fonts`] names them and decks
    /// are offered (blocking: the folders' files are read unless the cache keeps them).
    #[must_use]
    pub fn build(self) -> Host {
        let HostBuilder {
            settings,
            slots,
            kinds,
            asset_kinds,
            deck_fonts,
            own,
        } = self;
        let offered = |kind: DocKind| kinds.as_ref().is_none_or(|k| k.contains(&kind));
        let assets =
            |kind: DocKind| settings.assets.is_some() && asset_kinds.as_ref().is_none_or(|k| k.contains(&kind));
        let formats: Vec<Arc<dyn Format>> = slots
            .into_iter()
            .map(|slot| -> Arc<dyn Format> {
                let format: Arc<dyn Format> = match slot {
                    Slot::Word(mut word) => {
                        word.assets = assets(DocKind::Docx);
                        Arc::new(*word)
                    }
                    Slot::Deck(mut deck) => {
                        deck.assets = assets(DocKind::Pptx);
                        if let (Some((dirs, cache)), true) = (&deck_fonts, offered(DocKind::Pptx)) {
                            let fonts = cache.fonts(dirs);
                            let raster = SlideRaster::with_fonts(fonts.raster, settings.picture_cache_bytes);
                            deck.raster = Some(Arc::new(raster));
                            deck.folders = fonts.folders;
                        }
                        Arc::new(*deck)
                    }
                    Slot::Workbook(book) => Arc::new(book),
                    Slot::Other(format) => format,
                };
                let kind = format.kind();
                if offered(kind) {
                    format
                } else {
                    Arc::new(PackageFormat(kind))
                }
            })
            .collect();
        Host::new(formats, settings, own)
    }
}

#[cfg(test)]
mod tests {
    use super::HostBuilder;
    use crate::fonts::{DeckFontCache, DeckFontDirs};
    use crate::session::{Host, HostSettings};
    use ooxml_fonts::FontBundle;
    use ooxml_session::assets::{AssetCatalogue, CatalogueError};
    use ooxml_session::DocKind;
    use ooxml_session_sheets::SheetsFormat;
    use ooxml_session_slides::SlidesFormat;
    use ooxml_session_word::WordFormat;
    use ooxml_tools::assets::Asset;
    use ooxml_word_pages::DiskFonts;
    use std::path::PathBuf;
    use std::sync::Arc;

    #[derive(Debug)]
    struct NoAssets;

    impl AssetCatalogue for NoAssets {
        fn search(&self, _query: &str, _limit: usize) -> Vec<Asset> {
            Vec::new()
        }

        fn get(&self, _id: &str) -> Result<(Vec<u8>, String), CatalogueError> {
            Err(CatalogueError::Missing)
        }
    }

    fn names(host: &Host) -> Vec<String> {
        host.catalogue().entries().iter().map(|e| e.name().to_owned()).collect()
    }

    fn all_three(settings: HostSettings) -> HostBuilder {
        HostBuilder::new(settings)
            .word(WordFormat::default())
            .deck(SlidesFormat::new(ooxml_fonts::testing::repo_office_tables()))
            .workbook(SheetsFormat::new(ooxml_fonts::testing::repo_office_tables()))
    }

    /// The repository's font bundle.
    fn bundle() -> FontBundle {
        let files = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
        FontBundle::open(&DiskFonts, &files.to_string_lossy()).unwrap()
    }

    #[test]
    fn a_kind_the_toolbox_does_not_offer_has_no_tools_and_its_fonts_are_not_read() {
        let every = names(&all_three(HostSettings::default()).build());
        assert!(every.iter().any(|n| n.starts_with("ppt_")));
        assert!(every.iter().any(|n| n.starts_with("word_")));
        let cache = Arc::new(DeckFontCache::new());
        let dirs = DeckFontDirs {
            own: Vec::new(),
            bundle: bundle(),
        };
        let word_only = all_three(HostSettings::default())
            .kinds(vec![DocKind::Docx])
            .deck_fonts(dirs.clone(), &cache)
            .build();
        let offered = names(&word_only);
        assert!(offered.iter().any(|n| n.starts_with("word_")));
        assert!(!offered.iter().any(|n| n.starts_with("ppt_")));
        assert_eq!(cache.counts().misses, 0);
        // offered: read once, then shared by the next host with the same folders while the
        // first holds them; each host's pictures its own
        let first = all_three(HostSettings::default())
            .deck_fonts(dirs.clone(), &cache)
            .build();
        let second = all_three(HostSettings::default())
            .deck_fonts(dirs.clone(), &cache)
            .build();
        let counts = cache.counts();
        assert_eq!((counts.misses, counts.hits, counts.entries), (1, 1, 1));
        drop((first, second));
        assert_eq!(cache.counts().entries, 0, "the fonts went with their hosts");
        let _third = all_three(HostSettings::default()).deck_fonts(dirs, &cache).build();
        assert_eq!(cache.counts().misses, 2);
    }

    #[test]
    fn the_catalogue_is_offered_by_the_kinds_named_and_only_with_a_catalogue() {
        let finds = |host: &Host| {
            let names = names(host);
            (
                names.iter().any(|n| n == "word_find_asset"),
                names.iter().any(|n| n == "ppt_find_asset"),
            )
        };
        assert_eq!(finds(&all_three(HostSettings::default()).build()), (false, false));
        let with = || HostSettings {
            assets: Some(Arc::new(NoAssets)),
            ..HostSettings::default()
        };
        assert_eq!(finds(&all_three(with()).build()), (true, true));
        assert_eq!(
            finds(&all_three(with()).asset_kinds(vec![DocKind::Pptx]).build()),
            (false, true)
        );
    }
}
