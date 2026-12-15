//! Owns: text as outlines for Python (docx2svg's `text="outlines"`): a glyph set shared by
//! a document's pages as the `dict` docx2svg's caller holds (id -> `<path id d/>`), read in
//! and the definitions a call adds written back; the texts left as text as rows; and
//! `ooxml_core.glyph_sheet` and `ooxml_core.embed_glyphs` (`ooxml_raster::outlines`).
//!
//! Must not: outline (ooxml-raster does), or hold the interpreter lock while outlining.

use ooxml_raster::outlines::{embed_glyphs as embed, glyph_sheet as sheet, GlyphSet, KeptText};
use pyo3::prelude::*;
use pyo3::types::PyDict;

/// A text left as text, for Python: `(reason, family, sample, message)`.
pub(crate) type KeptRow = (String, String, String, String);

/// A page outlined, for Python: `(svg, what is not drawn as Word draws it, kept, glyph ids)`.
pub(crate) type OutlinedRow = (String, Vec<String>, Vec<KeptRow>, Vec<String>);

/// `kept` as rows.
pub(crate) fn kept_rows(kept: &[KeptText]) -> Vec<KeptRow> {
    kept.iter()
        .map(|k| (k.reason.clone(), k.family.clone(), k.sample.clone(), k.message()))
        .collect()
}

/// The glyph set a `dict` holds (its `str` keys and values; others ignored).
pub(crate) fn glyph_set(glyphs: &Bound<'_, PyDict>) -> GlyphSet {
    let mut set = GlyphSet::default();
    for (key, value) in glyphs.iter() {
        if let (Ok(key), Ok(value)) = (key.extract::<String>(), value.extract::<String>()) {
            set.definitions.insert(key, value);
        }
    }
    set
}

/// The definitions `set` holds that `glyphs` does not, added to it.
pub(crate) fn write_back(glyphs: &Bound<'_, PyDict>, set: &GlyphSet) -> PyResult<()> {
    for (key, value) in &set.definitions {
        if !glyphs.contains(key)? {
            glyphs.set_item(key, value)?;
        }
    }
    Ok(())
}

/// The glyph definitions of pages outlined with one shared `glyphs` dict as one `<svg>`
/// element that draws nothing and takes no room, to put once in the HTML page that shows
/// them inline; ordered by id.
#[pyfunction]
pub(crate) fn glyph_sheet(glyphs: &Bound<'_, PyDict>) -> String {
    sheet(&glyph_set(glyphs))
}

/// A page outlined with a shared `glyphs` dict with the definitions it uses put back into
/// it: standalone again.
#[pyfunction]
pub(crate) fn embed_glyphs(svg: &str, glyphs: &Bound<'_, PyDict>) -> String {
    embed(svg, &glyph_set(glyphs))
}
