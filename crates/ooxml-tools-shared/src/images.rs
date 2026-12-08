//! Owns: what a session keeps of a document's or a deck's drawn pages and slides between
//! `render` calls ([`ImageStore`], over the format's raster `R`): each image by what it draws
//! -- the page's SVG (its data attributes, which the rasteriser never reads, left out), its
//! width and the faces it is drawn with ([`page_key`]) -- so a page an edit left as it was is
//! not drawn again; a sheet whole, by its tiles and tiling ([`sheet_key`], [`ImageStore::sheet`]
//! tiling it where not kept); and the rasters
//! made for a document's faces (the last few). Least recently used go first, within
//! [`MAX_IMAGES`], the bytes the application bounds each document's store to
//! (`Limits.image_cache_bytes`, per document, counted as 0.1's toolbox store counted them: an
//! image's PNG and [`ENTRY_OVERHEAD`]; an image larger than the whole bound is drawn and
//! returned but not kept) and the session's memory budget.
//!
//! Must not: draw, or hold anything but bytes and rasters (no document, no layout).

use ooxml_base::{CacheBudget, Digest, DigestKey, Digester};
use ooxml_tools::tiles::{tiled_svg, Tile, Tiling};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

/// Images a document keeps at most (pages and sheets together).
pub const MAX_IMAGES: usize = 96;
/// Rasters a document keeps at most (each for one set of faces).
const MAX_RASTERS: usize = 2;
/// The bytes an image counts against `Limits.image_cache_bytes` beside its PNG (0.1's
/// `ENTRY_OVERHEAD`).
pub const ENTRY_OVERHEAD: u64 = 256;
/// What image keys are digested with.
const KEY: DigestKey = DigestKey::new(0x6f6f_786d_6c2d_7069, 0x7865_6c73_2d52_4431);

/// What an image is kept by.
pub type ImageKey = Digest;

/// What a drawing noted of its pictures: each note's code and what it says but the page.
pub type PictureNotes = Arc<[(String, String)]>;

/// One image kept, with what its drawing noted of its pictures (each its code,
/// `picture-reduced` or `picture-refused`, and what it says but the page), said again when it
/// is reused.
struct Kept {
    key: ImageKey,
    png: Arc<[u8]>,
    notes: PictureNotes,
}

/// The images kept, least recently used first, and the bytes they count ([`cost`]).
#[derive(Default)]
struct Images {
    kept: VecDeque<Kept>,
    bytes: u64,
}

/// What a document keeps of its drawn pages.
pub struct ImageStore<R> {
    budget: Option<Arc<dyn CacheBudget>>,
    max_bytes: Option<u64>,
    images: Mutex<Images>,
    rasters: Mutex<VecDeque<(Digest, Arc<R>)>>,
}

impl<R> std::fmt::Debug for ImageStore<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let images = self.images.lock().unwrap_or_else(PoisonError::into_inner).kept.len();
        f.debug_struct("ImageStore")
            .field("images", &images)
            .finish_non_exhaustive()
    }
}

impl<R> Default for ImageStore<R> {
    fn default() -> ImageStore<R> {
        ImageStore::new(None, None)
    }
}

impl<R> ImageStore<R> {
    /// A store whose images count against `budget` and keep at most `max_bytes`, each image its
    /// PNG and [`ENTRY_OVERHEAD`] (`None` each: within [`MAX_IMAGES`] only).
    #[must_use]
    pub fn new(budget: Option<Arc<dyn CacheBudget>>, max_bytes: Option<u64>) -> ImageStore<R> {
        ImageStore {
            budget,
            max_bytes,
            images: Mutex::new(Images::default()),
            rasters: Mutex::new(VecDeque::new()),
        }
    }

    /// The image kept under `key`, made the most recently used.
    #[must_use]
    pub fn get(&self, key: &ImageKey) -> Option<Arc<[u8]>> {
        self.get_noted(key).map(|(png, _)| png)
    }

    /// The image kept under `key` and its notes, made the most recently used.
    #[must_use]
    pub fn get_noted(&self, key: &ImageKey) -> Option<(Arc<[u8]>, PictureNotes)> {
        let mut images = self.images.lock().unwrap_or_else(PoisonError::into_inner);
        let at = images.kept.iter().position(|k| k.key == *key)?;
        let kept = images.kept.remove(at)?;
        let found = (Arc::clone(&kept.png), Arc::clone(&kept.notes));
        images.kept.push_back(kept);
        Some(found)
    }

    /// Keep `png` under `key`, letting the least recently used go to make room; kept not at
    /// all where it is larger than the bound in bytes or the budget cannot give it room.
    pub fn put(&self, key: ImageKey, png: Arc<[u8]>) {
        self.put_noted(key, png, Arc::from(Vec::new()));
    }

    /// [`ImageStore::put`], with what its drawing noted of its pictures.
    pub fn put_noted(&self, key: ImageKey, png: Arc<[u8]>, notes: PictureNotes) {
        let size = cost(&png);
        if self.max_bytes.is_some_and(|max| size > max) {
            return;
        }
        let mut images = self.images.lock().unwrap_or_else(PoisonError::into_inner);
        if images.kept.iter().any(|k| k.key == key) {
            return;
        }
        while images.kept.len() >= MAX_IMAGES {
            self.let_go(&mut images);
        }
        if let Some(max) = self.max_bytes {
            while images.bytes + size > max {
                self.let_go(&mut images);
            }
        }
        if let Some(budget) = &self.budget {
            while !budget.reserve(png.len()) {
                if images.kept.is_empty() {
                    return;
                }
                self.let_go(&mut images);
            }
        }
        images.bytes += size;
        images.kept.push_back(Kept { key, png, notes });
    }

    fn let_go(&self, images: &mut Images) {
        if let Some(gone) = images.kept.pop_front() {
            images.bytes -= cost(&gone.png);
            if let Some(budget) = &self.budget {
                budget.release(gone.png.len());
            }
        }
    }

    /// The sheet kept under `key` (its [`sheet_key`]), else `tiles` tiled as `tiling` says
    /// ([`tiled_svg`], `base64` writing each tile's PNG) and drawn by `draw`, and kept; and
    /// whether it was kept.
    ///
    /// # Errors
    /// What `draw` says of the sheet it could not draw.
    pub fn sheet(
        &self,
        key: ImageKey,
        (tiles, tiling): (&[Tile<'_>], &Tiling),
        base64: fn(&[u8], &mut String),
        draw: impl FnOnce(&str) -> Result<Vec<u8>, String>,
    ) -> Result<(Arc<[u8]>, bool), String> {
        if let Some(png) = self.get(&key) {
            return Ok((png, true));
        }
        let (svg, _, _) = tiled_svg(tiles, tiling, base64);
        let png: Arc<[u8]> = Arc::from(draw(&svg)?);
        self.put(key, Arc::clone(&png));
        Ok((png, false))
    }

    /// The raster kept for faces `key`, or the one `make` makes, kept.
    pub fn raster(&self, key: Digest, make: impl FnOnce() -> R) -> Arc<R> {
        {
            let rasters = self.rasters.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((_, raster)) = rasters.iter().find(|(k, _)| *k == key) {
                return Arc::clone(raster);
            }
        }
        // Made without the lock: reading the faces takes a while, and another call may
        // draw meanwhile.
        let made = Arc::new(make());
        let mut rasters = self.rasters.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, raster)) = rasters.iter().find(|(k, _)| *k == key) {
            return Arc::clone(raster);
        }
        if rasters.len() >= MAX_RASTERS {
            rasters.pop_front();
        }
        rasters.push_back((key, Arc::clone(&made)));
        made
    }
}

/// What an image counts against the bound in bytes: its PNG and [`ENTRY_OVERHEAD`].
fn cost(png: &[u8]) -> u64 {
    png.len() as u64 + ENTRY_OVERHEAD
}

impl<R> Drop for ImageStore<R> {
    fn drop(&mut self) {
        let images = self.images.get_mut().unwrap_or_else(PoisonError::into_inner);
        if let Some(budget) = &self.budget {
            for gone in images.kept.drain(..) {
                budget.release(gone.png.len());
            }
        }
    }
}

/// A page's key: its SVG without the attributes named `data` and a suffix (Word's
/// ` data-docx-`: `data-docx-path="..."`), drawn `width` pixels wide with the faces `faces`
/// names.
#[must_use]
pub fn page_key(svg: &str, data: &str, width: i64, faces: Digest) -> ImageKey {
    let mut digester = Digester::new(KEY);
    digester.update(b"page\0");
    let mut rest = svg;
    while let Some(at) = rest.find(data) {
        digester.update(rest.get(..at).unwrap_or_default().as_bytes());
        let after = rest.get(at + 1..).unwrap_or_default();
        // ` data-docx-name="value"`: the attribute ends at its value's closing quote.
        let end = after
            .find("=\"")
            .and_then(|eq| after.get(eq + 2..)?.find('"').map(|q| eq + 2 + q + 1));
        match end {
            Some(end) => rest = after.get(end..).unwrap_or_default(),
            None => {
                digester.update(rest.get(at..).unwrap_or_default().as_bytes());
                rest = "";
            }
        }
    }
    digester.update(rest.as_bytes());
    digester.update(&width.to_le_bytes());
    digester.update(&faces.0);
    digester.finish()
}

/// A sheet's key: its tiles' keys and its tiling.
#[must_use]
pub fn sheet_key(tiles: &[ImageKey], columns: i64, width: i64) -> ImageKey {
    let mut digester = Digester::new(KEY);
    digester.update(b"sheet\0");
    for tile in tiles {
        digester.update(&tile.0);
    }
    digester.update(&columns.to_le_bytes());
    digester.update(&width.to_le_bytes());
    digester.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORD: &str = " data-docx-";
    /// The key of `<g><text>A</text></g>` at 1000 px with no faces, as Word's store made it.
    const PINNED: &str = "[80, 54, bb, ce, ed, 8a, dd, bd, 28, a5, 6f, f4, d2, 4b, b5, 29]";

    #[test]
    fn the_data_attributes_are_not_in_the_key() {
        let faces = Digest::default();
        let a = page_key(
            r#"<g data-docx-path="w:body/w:p[1]" data-docx-id="p:1"><text>A</text></g>"#,
            WORD,
            1000,
            faces,
        );
        let b = page_key(
            r#"<g data-docx-path="w:body/w:p[2]" data-docx-id="p:2"><text>A</text></g>"#,
            WORD,
            1000,
            faces,
        );
        let c = page_key(
            r#"<g data-docx-path="w:body/w:p[2]"><text>B</text></g>"#,
            WORD,
            1000,
            faces,
        );
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, page_key(r#"<g><text>A</text></g>"#, WORD, 800, faces));
        // the key is the digest of what is drawn, as Word's store made it before it moved here
        let mut digester = Digester::new(KEY);
        digester.update(b"page\0");
        digester.update(br#"<g><text>A</text></g>"#);
        digester.update(&1000i64.to_le_bytes());
        digester.update(&faces.0);
        assert_eq!(a, digester.finish());
        assert_eq!(format!("{:02x?}", a.0), PINNED);
    }

    #[test]
    fn the_least_recently_used_goes_first() {
        let store: ImageStore<()> = ImageStore::default();
        let key = |n: u8| Digest([n; 16]);
        for n in 0..=u8::try_from(MAX_IMAGES).unwrap() {
            store.put(key(n), Arc::from(vec![n]));
            if n == 0 {
                assert!(store.get(&key(0)).is_some());
            }
        }
        assert!(store.get(&key(0)).is_none());
        assert_eq!(store.get(&key(5)).as_deref(), Some(&[5][..]));
    }

    #[test]
    fn the_bound_in_bytes_lets_the_least_recently_used_go() {
        // each image counts its PNG and the overhead
        let store: ImageStore<()> = ImageStore::new(None, Some(2 * ENTRY_OVERHEAD + 6));
        let key = |n: u8| Digest([n; 16]);
        store.put(key(1), Arc::from(vec![1; 3]));
        store.put(key(2), Arc::from(vec![2; 3]));
        assert!(store.get(&key(1)).is_some());
        store.put(key(3), Arc::from(vec![3; 2]));
        // 2 went (least recently used), 1 and 3 fit
        assert!(store.get(&key(2)).is_none());
        assert!(store.get(&key(1)).is_some() && store.get(&key(3)).is_some());
        // larger than the whole bound: not kept, and nothing let go for it
        store.put(key(4), Arc::from(vec![4; 6 + ENTRY_OVERHEAD as usize + 1]));
        assert!(store.get(&key(4)).is_none());
        assert!(store.get(&key(1)).is_some() && store.get(&key(3)).is_some());
        // a 1-byte PNG costs 257 bytes: a bound of 256 keeps nothing
        let none: ImageStore<()> = ImageStore::new(None, Some(ENTRY_OVERHEAD));
        none.put(key(1), Arc::from(vec![1; 1]));
        assert!(none.get(&key(1)).is_none());
    }
}
