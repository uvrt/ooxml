//! Owns: a page's PNG as docx2svg's `svg_to_png` draws it with resvg -- the faces handed
//! over ([`PageRaster`]: the files and folders, the system's fonts or not, the face the
//! generic `sans-serif` names, read once), a metafile picture's SVG written inline on the
//! way in (`ooxml_raster::inline`), the faces a text loses to a face of another family under one name
//! found again without the rival's files (docx2svg's drawing plan, its passes drawn as one:
//! `ooxml_fonts::plan`), and the drawing itself (`ooxml-raster`); a document's raster made
//! from one with the system's fonts and folders, handed the faces its pages draw
//! ([`faces`], [`PageRaster::for_faces`]); and a page's text as the outlines it draws
//! ([`PageRaster::outlined`]).
//!
//! Must not: lay out or paint (the page's SVG is given), or change the SVG handed out.

pub mod faces;
pub mod sized;

use ooxml_fonts::plan::{text_queries, DrawingPlan, FacePool};
use ooxml_fonts::{application_files, FontStore};
pub use ooxml_raster::{Fit, Rgba};

use faces::{RasterFaces, RasterFile};
use ooxml_raster::outlines::{outline_text, GlyphSet, Outlined};
use ooxml_raster::{
    rasterise, Families, FontLoader, FontSet, PictureNote, PictureScaling, RasterError, RasterOptions, Withheld,
};
use std::path::Path;
use std::sync::Arc;

/// The passes `svg` is drawn in with `files` and the files under `folders` handed to the
/// rasteriser (docx2svg's `drawing_plan`, which its text as outlines follows), or `None`: one
/// pass draws every text in its own face. `store` reads the files.
#[must_use]
pub fn drawing_plan(store: &dyn FontStore, svg: &str, (files, folders): (&[String], &[String])) -> Option<DrawingPlan> {
    if files.is_empty() && folders.is_empty() || !svg.contains("<text") {
        return None;
    }
    let handed = handed(store, None, (files, folders), Families::platform_default()).handed_files();
    let queries = text_queries(svg);
    if queries.is_empty() {
        return None;
    }
    FacePool::read(store, &handed)?.plan(&queries)
}

/// The faces of `files`, then of the files under `folders` (the application's own), with
/// `system`'s: before them where no folder is given, as resvg-py loads them, else after them, so
/// that an installed copy of a face never draws in the place of the application's
/// ([`FontLoader::application_first`]).
fn handed(
    store: &dyn FontStore,
    system: Option<&FontSet>,
    (files, folders): (&[String], &[String]),
    families: Families,
) -> FontSet {
    let paths: Vec<&Path> = files.iter().map(Path::new).collect();
    if folders.is_empty() {
        return FontLoader::resvg_py(system, &paths, &[], families);
    }
    let mut loader = FontLoader::new(families);
    for path in paths {
        // resvg-py logs a file it cannot read and goes on.
        let _ = loader.file(path);
    }
    loader.application_first(&application_files(store, folders), system)
}

/// A page drawn as PNG ([`PageRaster::drawn`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagePng {
    /// The PNG.
    pub png: Vec<u8>,
    /// The pictures its decode budgets reduced or left out, in the order the page names them
    /// (`ooxml_raster::parts_of` names their parts).
    pub notes: Vec<PictureNote>,
}

/// The faces a document's pages are drawn with, read once.
pub struct PageRaster {
    fonts: FontSet,
    pool: Option<FacePool>,
    /// The system's fonts it was handed, for a document's raster made from it.
    system: Option<FontSet>,
    /// The files it was handed, for a document's raster made from it (after the faces').
    files: Vec<String>,
    /// The folders it was handed, for a document's raster made from it.
    folders: Vec<String>,
}

impl std::fmt::Debug for PageRaster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageRaster")
            .field("faces", &self.fonts.len())
            .finish_non_exhaustive()
    }
}

impl PageRaster {
    /// The faces it draws with (an SVG picture's fallback is drawn with them too).
    #[must_use]
    pub fn fonts(&self) -> &FontSet {
        &self.fonts
    }

    /// The faces of `files`, then of `folders`, the application's own; `system` (the system's
    /// fonts, read once by the caller, or none) before them where there is no folder, else after
    /// them; `sans_serif` the face the generic family
    /// names (the platform's default where `None`). `store` reads the handed files for the
    /// plan.
    pub fn new(
        store: &dyn FontStore,
        system: Option<&FontSet>,
        (files, folders): (&[String], &[String]),
        sans_serif: Option<&str>,
    ) -> PageRaster {
        let fonts = handed(store, system, (files, folders), families(sans_serif));
        let pool = FacePool::read(store, &fonts.handed_files());
        PageRaster {
            fonts,
            pool,
            system: system.cloned(),
            files: files.to_vec(),
            folders: folders.to_vec(),
        }
    }

    /// The raster that draws a document's pages as docx2svg's `convert_docx_to_png` draws
    /// them, made from this one's system fonts and folders: `faces`' files, each read where
    /// it is (an embedded face from its bytes), then the files and the folders this one was
    /// handed, with the system's fonts only where a face is missing (or as `faces` asks): first,
    /// or last where this one was handed folders, the application's ([`PageRaster::new`]);
    /// `sans-serif` the face `faces` names. `store` reads the files for the drawing plan.
    #[must_use]
    pub fn for_faces(&self, store: &dyn FontStore, faces: &RasterFaces) -> PageRaster {
        let families = families(faces.sans_serif.as_deref());
        let system = self.system.as_ref().filter(|_| !faces.skip_system());
        let last = system.filter(|_| !self.folders.is_empty());
        let mut loader = match system {
            Some(set) if last.is_none() => FontLoader::extending(set, families),
            _ => FontLoader::new(families),
        };
        for file in &faces.files {
            match file {
                // resvg-py logs a file it cannot read and goes on.
                RasterFile::Path(path) => {
                    let _ = loader.file(Path::new(path));
                }
                RasterFile::Embedded(bytes) => {
                    loader.bytes(Arc::clone(bytes));
                }
            }
        }
        for path in &self.files {
            let _ = loader.file(Path::new(path));
        }
        let fonts = loader.application_first(&application_files(store, &self.folders), last);
        let pool = FacePool::read(store, &fonts.handed_files());
        PageRaster {
            fonts,
            pool,
            system: self.system.clone(),
            files: self.files.clone(),
            folders: self.folders.clone(),
        }
    }

    /// Each of `svgs` drawn at its own size, at once over scoped threads (at most as many as
    /// the machine has cores); in order.
    #[must_use]
    pub fn png_all(&self, svgs: &[&str]) -> Vec<Result<Vec<u8>, String>> {
        self.drawn_all(svgs).into_iter().map(|d| d.map(|d| d.png)).collect()
    }

    /// [`PageRaster::png_all`], each page with the notes its pictures' decode budgets left
    /// ([`PageRaster::drawn`]).
    #[must_use]
    pub fn drawn_all(&self, svgs: &[&str]) -> Vec<Result<PagePng, String>> {
        let workers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZeroUsize::get)
            .min(svgs.len())
            .max(1);
        let chunk = svgs.len().div_ceil(workers).max(1);
        std::thread::scope(|scope| {
            let handles: Vec<_> = svgs
                .chunks(chunk)
                .map(|part| {
                    scope.spawn(move || {
                        part.iter()
                            .map(|svg| self.drawn(svg, Fit::Original, None).map_err(|e| e.to_string()))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| {
                    h.join()
                        .unwrap_or_else(|_| vec![Err("the rasteriser panicked".to_owned())])
                })
                .collect()
        })
    }

    /// `svg` drawn at `fit` over `background`, as PNG bytes. No file it links to is opened. It is
    /// trusted as a page of ours: a picture in it that is marked as a metafile's drawing is written
    /// inline (the pages made here mark none but those: `ooxml_raster::inline::from_outside`).
    ///
    /// # Errors
    /// The SVG cannot be read or drawn at that size.
    pub fn png(&self, svg: &str, fit: Fit, background: Option<Rgba>) -> Result<Vec<u8>, RasterError> {
        Ok(self.drawn(svg, fit, background)?.png)
    }

    /// [`PageRaster::png`], with a note for each picture its decode budgets reduced or left out
    /// (`ooxml_raster::budget`), in the order the page names them; the same pixels.
    ///
    /// # Errors
    /// As [`PageRaster::png`].
    pub fn drawn(&self, svg: &str, fit: Fit, background: Option<Rgba>) -> Result<PagePng, RasterError> {
        let svg = ooxml_raster::inline::inline_metafile_images(svg);
        let withheld = self.withheld(&svg);
        let options = RasterOptions {
            fit,
            background,
            withheld,
            pictures: PictureScaling::Direct,
        };
        let raster = rasterise(&svg, &self.fonts, &options)?;
        Ok(PagePng {
            png: raster.png()?,
            notes: raster.notes().to_vec(),
        })
    }

    /// `svg` with its text as the outlines this raster draws it with ([`PageRaster::drawn`]'s
    /// faces, passes and inline metafiles), each text also kept, transparent, over its
    /// outlines where `selectable`; the glyph definitions into `glyphs` where given
    /// (`ooxml_raster::outlines`). docx2svg's text as outlines.
    ///
    /// # Errors
    /// The SVG cannot be read.
    pub fn outlined(
        &self,
        svg: &str,
        selectable: bool,
        glyphs: Option<&mut GlyphSet>,
    ) -> Result<Outlined, RasterError> {
        let svg = ooxml_raster::inline::inline_metafile_images(svg);
        let withheld = self.withheld(&svg);
        outline_text(&svg, &self.fonts, withheld.as_ref(), selectable, glyphs)
    }

    /// The files each text's face is chosen without (`drawing_plan`), where any.
    fn withheld(&self, svg: &str) -> Option<Withheld> {
        let pool = self.pool.as_ref()?;
        if !svg.contains("<text") {
            return None;
        }
        let queries = text_queries(svg);
        let plan = pool.plan(&queries)?;
        let mut out = Withheld::default();
        for (value, found) in &queries {
            let pass = plan
                .passes
                .iter()
                .skip(1)
                .position(|(values, _)| values.contains(value))
                .map_or(0, |k| k + 1);
            let files = plan.passes.get(pass).map(|(_, w)| w.clone()).unwrap_or_default();
            for query in found {
                out.texts.insert(query.clone(), files.clone());
            }
        }
        Some(out)
    }
}

/// The generic families, `sans-serif` pointed at `sans_serif` (the platform's default where
/// `None` or empty).
fn families(sans_serif: Option<&str>) -> Families {
    let mut families = Families::platform_default();
    families.fallback = ooxml_fonts::fallback::WORD;
    if let Some(face) = sans_serif.filter(|f| !f.is_empty()) {
        face.clone_into(&mut families.sans_serif);
    }
    families
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base64(bytes: &[u8]) -> String {
        ooxml_base::base64::encode(bytes)
    }

    /// A page's picture its decode budgets refuse (a header of 70,000 pixels across and no
    /// pixels) is left out undecoded and noted; the page draws, and `png` draws it the same.
    #[test]
    fn a_page_notes_a_picture_over_its_budgets() {
        let mut bomb = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bomb.extend_from_slice(&70_000u32.to_be_bytes());
        bomb.extend_from_slice(&10u32.to_be_bytes());
        bomb.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/><image width="20" height="10" href="data:image/png;base64,{}"/></svg>"#,
            base64(&bomb)
        );
        let raster = PageRaster::new(&crate::DiskFonts, None, (&[], &[]), None);
        let drawn = raster
            .drawn(&svg, Fit::Original, None)
            .unwrap_or_else(|e| panic!("{e}"));
        let [note] = drawn.notes.as_slice() else {
            panic!("{:?}", drawn.notes)
        };
        assert_eq!(
            note.outcome,
            ooxml_raster::Outcome::Refused(ooxml_raster::Refusal::Side)
        );
        assert_eq!(note.digest, ooxml_raster::picture_digest(&bomb));
        assert_eq!(raster.png(&svg, Fit::Original, None).ok(), Some(drawn.png));
    }

    /// A page's SVG picture marked as a metafile's drawing links to a file: neither the page's
    /// PNG nor its outlines open it (a named pipe: its writer waits for a reader).
    #[cfg(unix)]
    #[test]
    fn a_marked_pictures_linked_file_is_not_opened() {
        use std::sync::atomic::{AtomicBool, Ordering};
        type Drawing = fn(&PageRaster, &str) -> bool;
        let ways: [(&str, Drawing); 2] = [
            ("png", |r, svg| r.png(svg, Fit::Original, None).is_ok()),
            ("outlines", |r, svg| r.outlined(svg, false, None).is_ok()),
        ];
        let raster = PageRaster::new(&crate::DiskFonts, None, (&[], &[]), None);
        let mut opened = Vec::new();
        for (name, draw) in ways {
            let pipe = std::env::temp_dir().join(format!("ooxml-page-link-{name}-{}.png", std::process::id()));
            let made = std::process::Command::new("mkfifo").arg(&pipe).status();
            assert!(made.is_ok_and(|s| s.success()));
            let marked = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" data-ooxml-metafile="gdi" viewBox="0 0 8 8"><image width="8" height="8" href="{}"/><text>A</text></svg>"#,
                pipe.display()
            );
            let page = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><image width="8" height="8" href="data:image/svg+xml;base64,{}"/></svg>"#,
                base64(marked.as_bytes())
            );
            let read = AtomicBool::new(false);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let to = std::fs::OpenOptions::new().write(true).open(&pipe);
                    read.store(true, Ordering::SeqCst);
                    drop(to);
                });
                let drawn = draw(&raster, &page);
                if read.load(Ordering::SeqCst) {
                    opened.push(name);
                } else {
                    // let the writer go
                    let _ = std::fs::read(&pipe);
                }
                assert!(drawn, "{name}");
            });
            let _ = std::fs::remove_file(&pipe);
        }
        assert!(opened.is_empty(), "opened the linked file: {opened:?}");
    }
}
