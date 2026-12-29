//! Owns: how a [`Host`] is put together, the one way every embedder makes one (the Python
//! binding, the host replay, the benches, an application's own server): the formats in the
//! order given, each made when the host is built, for what that host is to be ([`HostPlan`]),
//! each kind the toolbox does not offer held as packages with no tools, the asset catalogue
//! offered by the formats of the kinds named, and the session tools.
//!
//! Must not: read an embedder's own settings' form (JSON, Python keywords): each comes typed; or
//! know a format: each puts itself on a host in a module of its own (`word`, `deck`,
//! `workbook`), compiled with its feature.

use crate::session::{Host, HostSettings};
use crate::tools::HostTools;
use crate::SessionTools;
use ooxml_session::{DocKind, Format, PackageFormat};
use std::sync::Arc;

/// The host being built, as a format made for it reads it ([`HostBuilder::format_with`]).
pub struct HostPlan<'a> {
    /// The host's settings.
    pub settings: &'a HostSettings,
    kinds: Option<&'a [DocKind]>,
    asset_kinds: Option<&'a [DocKind]>,
}

impl HostPlan<'_> {
    /// Whether the toolbox offers `kind`'s tools ([`HostBuilder::kinds`]).
    #[must_use]
    pub fn offers(&self, kind: DocKind) -> bool {
        self.kinds.is_none_or(|k| k.contains(&kind))
    }

    /// Whether `kind`'s format offers the settings' asset catalogue ([`HostBuilder::asset_kinds`]).
    #[must_use]
    pub fn offers_assets(&self, kind: DocKind) -> bool {
        self.settings.assets.is_some() && self.asset_kinds.is_none_or(|k| k.contains(&kind))
    }
}

/// One format of the host, in the order given: made when the host is built.
type Slot = Box<dyn FnOnce(&HostPlan<'_>) -> Arc<dyn Format> + Send>;

/// A [`Host`] being put together: [`HostBuilder::new`] with the host's settings, its formats
/// in order, then [`HostBuilder::build`].
pub struct HostBuilder {
    settings: HostSettings,
    slots: Vec<Slot>,
    kinds: Option<Vec<DocKind>>,
    asset_kinds: Option<Vec<DocKind>>,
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
            own: Arc::new(HostTools),
        }
    }

    /// Any format, next, as it is (a package format, a replay's frozen one, a test's).
    #[must_use]
    pub fn format(self, format: Arc<dyn Format>) -> HostBuilder {
        self.format_with(move |_| format)
    }

    /// A format, next, made by `make` when the host is built, for the host it is to be: how each
    /// of the library's formats takes its place (`word`, `deck`, `workbook`).
    #[must_use]
    pub fn format_with(mut self, make: impl FnOnce(&HostPlan<'_>) -> Arc<dyn Format> + Send + 'static) -> HostBuilder {
        self.slots.push(Box::new(make));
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

    /// What runs the session tools ([`HostTools`] unless given).
    #[must_use]
    pub fn own(mut self, own: Arc<dyn SessionTools>) -> HostBuilder {
        self.own = own;
        self
    }

    /// The host, each format made (blocking where one reads files for it, as decks with font
    /// folders of the embedder's do).
    #[must_use]
    pub fn build(self) -> Host {
        let HostBuilder {
            settings,
            slots,
            kinds,
            asset_kinds,
            own,
        } = self;
        let plan = HostPlan {
            settings: &settings,
            kinds: kinds.as_deref(),
            asset_kinds: asset_kinds.as_deref(),
        };
        let formats: Vec<Arc<dyn Format>> = slots
            .into_iter()
            .map(|slot| -> Arc<dyn Format> {
                let format = slot(&plan);
                let kind = format.kind();
                if plan.offers(kind) {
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
#[cfg(all(feature = "slides", feature = "word", feature = "sheets"))]
mod tests {
    use super::HostBuilder;
    use crate::fonts::{DeckFontCache, DeckFontDirs};
    use crate::session::{Host, HostSettings};
    use ooxml_fonts::FontBundle;
    use ooxml_raster::DiskFonts;
    use ooxml_session::assets::{AssetCatalogue, CatalogueError};
    use ooxml_session::DocKind;
    use ooxml_session_sheets::SheetsFormat;
    use ooxml_session_slides::SlidesFormat;
    use ooxml_session_word::WordFormat;
    use ooxml_tools::assets::Asset;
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

    /// The same, its decks drawn with the fonts of `dirs`, read through `cache`.
    fn with_fonts(dirs: &DeckFontDirs, cache: &Arc<DeckFontCache>) -> HostBuilder {
        HostBuilder::new(HostSettings::default())
            .word(WordFormat::default())
            .deck_with_fonts(
                SlidesFormat::new(ooxml_fonts::testing::repo_office_tables()),
                dirs.clone(),
                cache,
            )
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
        let word_only = with_fonts(&dirs, &cache).kinds(vec![DocKind::Docx]).build();
        let offered = names(&word_only);
        assert!(offered.iter().any(|n| n.starts_with("word_")));
        assert!(!offered.iter().any(|n| n.starts_with("ppt_")));
        assert_eq!(cache.counts().misses, 0);
        // offered: read once, then shared by the next host with the same folders while the
        // first holds them; each host's pictures its own
        let first = with_fonts(&dirs, &cache).build();
        let second = with_fonts(&dirs, &cache).build();
        let counts = cache.counts();
        assert_eq!((counts.misses, counts.hits, counts.entries), (1, 1, 1));
        drop((first, second));
        assert_eq!(cache.counts().entries, 0, "the fonts went with their hosts");
        let _third = with_fonts(&dirs, &cache).build();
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
