//! Owns: the deck format on a host ([`HostBuilder::deck`]), and what its decks draw and measure
//! with where the embedder names font folders ([`HostBuilder::deck_with_fonts`]): read through
//! the embedder's [`DeckFontCache`] only where decks are offered, and drawn with by a raster of
//! the host's own, its picture caches within
//! [`HostSettings::picture_cache_bytes`](crate::HostSettings::picture_cache_bytes) and dropped
//! with the host.
//!
//! Must not: hold what the rest of the host reads, which knows a format as a
//! [`Format`](ooxml_session::Format) only.

use crate::fonts::{DeckFontCache, DeckFontDirs};
use crate::HostBuilder;
use ooxml_session::DocKind;
use ooxml_session_slides::SlidesFormat;
use ooxml_slides_render::SlideRaster;
use std::sync::Arc;

impl HostBuilder {
    /// The deck format, next. Its `assets` is set at [`HostBuilder::build`]
    /// ([`HostBuilder::asset_kinds`]).
    #[must_use]
    pub fn deck(self, mut format: SlidesFormat) -> HostBuilder {
        self.format_with(move |plan| {
            format.assets = plan.offers_assets(DocKind::Pptx);
            Arc::new(format)
        })
    }

    /// The deck format, next, as [`HostBuilder::deck`], drawing and measuring with the folders
    /// `dirs` names, their faces before the font bundle's: its `raster` is set, and its `office`
    /// given them, when the host is built and decks are offered, the folders read through
    /// `cache` (once per set of folders while the cache keeps it; blocking: their files are read
    /// unless the cache keeps them).
    #[must_use]
    pub fn deck_with_fonts(
        self,
        mut format: SlidesFormat,
        dirs: DeckFontDirs,
        cache: &Arc<DeckFontCache>,
    ) -> HostBuilder {
        let cache = Arc::clone(cache);
        self.format_with(move |plan| {
            format.assets = plan.offers_assets(DocKind::Pptx);
            if plan.offers(DocKind::Pptx) {
                let fonts = cache.fonts(&dirs, &format.office);
                let raster = SlideRaster::with_fonts(fonts.raster, plan.settings.picture_cache_bytes);
                format.raster = Some(Arc::new(raster));
                format.office = fonts.office;
            }
            Arc::new(format)
        })
    }
}
