//! Owns: the face Word lays a run out with, and how good it is -- docx2svg's
//! `InstalledFonts.face`: installed faces by name ([`Catalogue`]), then the document's
//! embedded ones, then the chain of substitutes named for it, then a recorded symbol face,
//! then (as an approximation, reported) a default or generic substitute -- and the advance
//! of a character the face lacks, from the face Word falls back to for its script
//! ([`crate::fallback::WORD`], measured), else docx2svg's order (`_glyph_fallback`).
//! Every answer carries its [`Grade`], so the caller reports substitutions (design rule 8)
//! without this object recording anything.
//!
//! Must not: know about runs or paragraphs, or decide a character's slot or size.

use crate::catalogue::{lookup, Catalogue, FaceLoc, Folder, EPOCH_KEY};
use crate::embedded::{embed_style, embedded_face, EmbeddedPart};
use crate::fallback::{Slot, WORD as WORD_FALLBACK};
use crate::lookup::{FaceSource, WORD_LOOKUP};
use crate::recorded::{recorded_face, RecordedFace};
use crate::sfnt::{Decorations, Face, FaceMetrics};
use crate::store::FontStore;
use crate::substitutes::{
    default_substitutes, face_class, generic_fallbacks, substitution_for, word_substitutes, FaceClass, FontTable,
    SubstitutionKind, GENERIC_FALLBACKS, WORD_SUBSTITUTES,
};
use ooxml_base::{Digest, Digester};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// What a Word layout is configured with besides its folders (docx2svg's `ConvertOptions`
/// as `_fonts` reads it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordFontOptions {
    /// Face (lowercased) -> the face used in its place where it is absent.
    pub substitutes: Vec<(String, String)>,
    /// Lay an absent Symbol or Wingdings out from its recorded integers.
    pub recorded_faces: bool,
    /// Lay an absent face with no substitute named out with a default or generic one.
    pub fallbacks: bool,
}

impl Default for WordFontOptions {
    fn default() -> Self {
        WordFontOptions {
            substitutes: WORD_SUBSTITUTES
                .iter()
                .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
                .collect(),
            recorded_faces: true,
            fallbacks: true,
        }
    }
}

/// A substitution: what was asked for, what was used, and how good it is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Substitution {
    /// The family the document names.
    pub family: String,
    /// The family laid out in its place.
    pub substitute: String,
    /// Whether the two were measured to the same advances and line metrics.
    pub same_metrics: bool,
    /// How the substitute was chosen.
    pub kind: SubstitutionKind,
    /// For a generic substitute, the class it was chosen by.
    pub class: Option<FaceClass>,
}

/// How a face was found: the grade a coverage report gives it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Grade {
    /// Installed under the name asked for.
    Installed,
    /// Embedded in the document.
    Embedded,
    /// Another face, laid out in its place.
    Substituted(Substitution),
    /// Laid out from the integers recorded from Word's copy (no face to draw with).
    Recorded,
    /// Found nowhere, with no substitute.
    Missing,
}

/// A face a layout measures with.
#[derive(Debug, Clone)]
pub enum LayoutFace {
    /// A face read from a file or an embedded part.
    Sfnt(Arc<Face>),
    /// A symbol face's recorded integers.
    Recorded(&'static RecordedFace),
}

impl LayoutFace {
    /// Units per em.
    pub fn units_per_em(&self) -> u16 {
        match self {
            LayoutFace::Sfnt(face) => face.units_per_em(),
            LayoutFace::Recorded(face) => face.metrics.units_per_em,
        }
    }

    /// The advance of `ch` in font units, if the face has it.
    pub fn advance(&self, ch: char) -> Option<u16> {
        match self {
            LayoutFace::Sfnt(face) => face.advance(ch),
            LayoutFace::Recorded(face) => face.advance(ch),
        }
    }

    /// The legacy kern adjustment between two characters (a recorded face has none).
    pub fn kern(&self, left: char, right: char) -> i16 {
        match self {
            LayoutFace::Sfnt(face) => face.kern(left, right),
            LayoutFace::Recorded(_) => 0,
        }
    }

    /// The line and script metrics.
    pub fn metrics(&self) -> Option<FaceMetrics> {
        match self {
            LayoutFace::Sfnt(face) => face.metrics().ok(),
            LayoutFace::Recorded(face) => Some(face.metrics),
        }
    }

    /// The decorations' geometry (underline, strikeout); a recorded face has none.
    pub fn decorations(&self) -> Option<Decorations> {
        match self {
            LayoutFace::Sfnt(face) => face.decorations().ok(),
            LayoutFace::Recorded(_) => None,
        }
    }
}

/// The face a family resolved to, with its grade.
#[derive(Debug, Clone)]
pub struct Resolution {
    /// The face, or `None` for a [`Grade::Missing`] one.
    pub face: Option<LayoutFace>,
    /// How it was found.
    pub grade: Grade,
}

/// An advance and the units per em it is in, with the face it was taken from where the
/// run's face lacks the character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphAdvance {
    /// The advance, font units.
    pub advance: u16,
    /// Units per em of the face it was taken from.
    pub units_per_em: u16,
    /// The face it was taken from (or `.notdef`, the face's missing glyph), where the
    /// run's face lacks the character.
    pub fallback: Option<String>,
}

type Key = (String, bool, bool);

#[derive(Default)]
struct Caches {
    resolved: HashMap<Key, Resolution>,
    defaults: HashMap<Key, Option<(FaceLoc, Substitution)>>,
    glyphs: HashMap<(Key, char), Option<GlyphAdvance>>,
}

/// The faces Word lays a document out with: the installed ones, then the document's own.
/// Shared by a session's documents (it caches faces as it reads them; safe to use from
/// several threads).
pub struct WordFonts {
    store: Arc<dyn FontStore>,
    catalogue: Catalogue,
    embedded: HashMap<Key, Arc<Face>>,
    options: WordFontOptions,
    font_table: FontTable,
    epoch: Digest,
    caches: Mutex<Caches>,
}

impl std::fmt::Debug for WordFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WordFonts")
            .field("epoch", &self.epoch)
            .finish_non_exhaustive()
    }
}

impl WordFonts {
    /// The fonts of `folders` (in Word's order) read through `store`, with a document's
    /// embedded parts and font table classes.
    pub fn new(
        store: Arc<dyn FontStore>,
        folders: &[Folder],
        embedded: &[EmbeddedPart],
        font_table: FontTable,
        options: WordFontOptions,
    ) -> WordFonts {
        let catalogue = Catalogue::scan(store.as_ref(), folders);
        WordFonts::with_catalogue(store, catalogue, embedded, font_table, options)
    }

    /// As [`WordFonts::new`], over a catalogue already scanned (a session scans once).
    pub fn with_catalogue(
        store: Arc<dyn FontStore>,
        catalogue: Catalogue,
        embedded: &[EmbeddedPart],
        font_table: FontTable,
        options: WordFontOptions,
    ) -> WordFonts {
        let mut digest = Digester::new(EPOCH_KEY);
        digest.update(&catalogue.epoch().0);
        let mut faces = HashMap::new();
        for part in embedded {
            digest.update(part.family.as_bytes());
            digest.update(part.style.as_bytes());
            digest.update(&part.bytes);
            if let Ok(face) = embedded_face(part) {
                let (bold, italic) = embed_style(&part.style);
                faces.insert((part.family.to_lowercase(), bold, italic), Arc::new(face));
            }
        }
        for (from, to) in &options.substitutes {
            digest.update(from.as_bytes());
            digest.update(to.as_bytes());
        }
        digest.update(&[u8::from(options.recorded_faces), u8::from(options.fallbacks)]);
        let mut table: Vec<_> = font_table.iter().collect();
        table.sort_by(|a, b| a.0.cmp(b.0));
        for (name, entry) in table {
            digest.update(name.as_bytes());
            digest.update(format!("{:?}{:?}{:?}", entry.family, entry.pitch, entry.alt_name).as_bytes());
        }
        WordFonts {
            store,
            catalogue,
            embedded: faces,
            options,
            font_table,
            epoch: digest.finish(),
            caches: Mutex::new(Caches::default()),
        }
    }

    /// What a measure cached under these fonts is keyed by: the folders, files and their
    /// stamps, the embedded faces, the substitutes and the font table.
    pub fn epoch(&self) -> Digest {
        self.epoch
    }

    fn caches(&self) -> impl std::ops::DerefMut<Target = Caches> + '_ {
        self.caches.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load(&self, at: FaceLoc) -> Option<Arc<Face>> {
        self.catalogue.load(self.store.as_ref(), at)
    }

    /// The face Word lays `family` out with in a style, and its grade.
    pub fn resolve(&self, family: &str, bold: bool, italic: bool) -> Resolution {
        let key = (family.to_owned(), bold, italic);
        if let Some(found) = self.caches().resolved.get(&key) {
            return found.clone();
        }
        let found = self.find(family, bold, italic);
        self.caches().resolved.insert(key, found.clone());
        found
    }

    fn installed(&self, at: FaceLoc, grade: Grade) -> Resolution {
        match self.load(at) {
            Some(face) => Resolution {
                face: Some(LayoutFace::Sfnt(face)),
                grade,
            },
            None => Resolution {
                face: None,
                grade: Grade::Missing,
            },
        }
    }

    fn find(&self, family: &str, bold: bool, italic: bool) -> Resolution {
        let missing = Resolution {
            face: None,
            grade: Grade::Missing,
        };
        if family.is_empty() {
            return missing;
        }
        WORD_LOOKUP
            .iter()
            .find_map(|source| self.in_source(*source, family, bold, italic))
            .unwrap_or(missing)
    }

    /// `family`'s face from one source of Word's order.
    fn in_source(&self, source: FaceSource, family: &str, bold: bool, italic: bool) -> Option<Resolution> {
        match source {
            FaceSource::Installed => {
                let at = self.catalogue.lookup(family, bold, italic)?;
                Some(self.installed(at, Grade::Installed))
            }
            FaceSource::Embedded(_) => lookup(&self.embedded, family, bold, italic).map(|face| Resolution {
                face: Some(LayoutFace::Sfnt(face)),
                grade: Grade::Embedded,
            }),
            FaceSource::Substitutes => {
                let (at, substitution) = self.named(family, bold, italic)?;
                Some(self.installed(at, Grade::Substituted(substitution)))
            }
            FaceSource::RecordedSymbols if self.options.recorded_faces => {
                recorded_face(family).map(|face| Resolution {
                    face: Some(LayoutFace::Recorded(face)),
                    grade: Grade::Recorded,
                })
            }
            FaceSource::Fallbacks if self.options.fallbacks => {
                let (at, substitution) = self.default(family, bold, italic)?;
                Some(self.installed(at, Grade::Substituted(substitution)))
            }
            _ => None,
        }
    }

    /// The first installed face of the chain of substitutes named for `family`.
    fn named(&self, family: &str, bold: bool, italic: bool) -> Option<(FaceLoc, Substitution)> {
        let substitute = |name: &str| {
            let key = name.to_lowercase();
            self.options
                .substitutes
                .iter()
                .find(|(from, _)| *from == key)
                .map(|(_, to)| to.clone())
        };
        let mut seen = vec![family.to_lowercase()];
        let mut name = substitute(family);
        while let Some(current) = name.filter(|n| !n.is_empty() && !seen.contains(&n.to_lowercase())) {
            if let Some(at) = self.catalogue.lookup(&current, bold, italic) {
                let measured = WORD_SUBSTITUTES
                    .iter()
                    .find(|(office, _)| *office == family.to_lowercase());
                let compatible = measured.is_some_and(|(_, s)| s.to_lowercase() == current.to_lowercase());
                return Some((
                    at,
                    Substitution {
                        family: family.to_owned(),
                        substitute: current,
                        same_metrics: compatible,
                        kind: SubstitutionKind::Named,
                        class: None,
                    },
                ));
            }
            seen.push(current.to_lowercase());
            name = substitute(&current);
        }
        None
    }

    /// The first installed substitute of `family` Word lays it out with where none is named
    /// ([`word_substitutes`]: its Office row, its `w:altName`, Word's default face, then
    /// its class's faces).
    fn default(&self, family: &str, bold: bool, italic: bool) -> Option<(FaceLoc, Substitution)> {
        let key = (family.to_lowercase(), bold, italic);
        if let Some(found) = self.caches().defaults.get(&key) {
            return found.clone();
        }
        let result = self.default_of(family, bold, italic, false);
        self.caches().defaults.insert(key, result.clone());
        result
    }

    /// [`WordFonts::default`] uncached; `alternative`: `family` is another face's
    /// `w:altName`, whose own alternative is not followed.
    fn default_of(&self, family: &str, bold: bool, italic: bool, alternative: bool) -> Option<(FaceLoc, Substitution)> {
        // An alternative neither installed, named nor an Office face is passed over: Word
        // lays the face out by its own rule (measured: an absent altName's face is Calibri).
        if alternative && substitution_for(family).is_none() {
            return None;
        }
        let mut result = None;
        for (name, kind) in word_substitutes(family, &self.font_table) {
            let found = match self.catalogue.lookup(&name, bold, italic) {
                Some(at) => Some((at, name.clone())),
                None => self.named(&name, bold, italic).map(|(at, s)| (at, s.substitute)),
            };
            // A face Word draws in its place (its altName, Calibri, Cambria) is itself found
            // as Word finds it: absent here too, through its own Office row (Caladea).
            let found = found.or_else(|| match kind {
                SubstitutionKind::WordDefault => self.office_row(&name, bold, italic),
                // laid out as the alternative itself is, where it is absent too (once: an
                // alternative's own alternative is not followed)
                SubstitutionKind::AltName if !alternative => self
                    .default_of(&name, bold, italic, true)
                    .map(|(at, s)| (at, s.substitute)),
                _ => None,
            });
            if let Some((at, used)) = found {
                let class = (kind == SubstitutionKind::Generic).then(|| face_class(family, &self.font_table));
                result = Some((
                    at,
                    Substitution {
                        family: family.to_owned(),
                        substitute: used,
                        same_metrics: false,
                        kind,
                        class,
                    },
                ));
                break;
            }
        }
        result
    }

    /// The first installed face of `family`'s Office substitution row (or that face's named
    /// substitute), and the name it is installed under.
    fn office_row(&self, family: &str, bold: bool, italic: bool) -> Option<(FaceLoc, String)> {
        default_substitutes(family, &self.font_table)
            .into_iter()
            .filter(|(_, kind)| *kind == SubstitutionKind::Default)
            .find_map(|(name, _)| match self.catalogue.lookup(&name, bold, italic) {
                Some(at) => Some((at, name)),
                None => self.named(&name, bold, italic).map(|(at, s)| (at, s.substitute)),
            })
    }

    /// The advance of `ch` in the face Word lays `family` out with, and that face's units
    /// per em; where the face lacks the character (and fallbacks are on), the first face of
    /// Word's fallbacks that has it, else the face's own missing glyph. `None` where the
    /// family resolves to no face, or nothing answers.
    pub fn advance(&self, family: &str, bold: bool, italic: bool, ch: char) -> Option<GlyphAdvance> {
        let face = self.resolve(family, bold, italic).face?;
        if let Some(advance) = face.advance(ch) {
            return Some(GlyphAdvance {
                advance,
                units_per_em: face.units_per_em(),
                fallback: None,
            });
        }
        if !self.options.fallbacks {
            return None;
        }
        let key = ((family.to_owned(), bold, italic), ch);
        if let Some(found) = self.caches().glyphs.get(&key) {
            return found.clone();
        }
        let found = self.glyph_fallback(&face, family, bold, italic, ch);
        self.caches().glyphs.insert(key, found.clone());
        found
    }

    fn glyph_fallback(
        &self,
        face: &LayoutFace,
        family: &str,
        bold: bool,
        italic: bool,
        ch: char,
    ) -> Option<GlyphAdvance> {
        // Word's measured fallback (`fallback::WORD`), then docx2svg's unmeasured order (a
        // script it has no row for, or a face not installed here: emoji's Segoe UI Emoji,
        // emoji-follows-windows-2026-12-03, falls through to it as any missing face does)
        let measured = WORD_FALLBACK.face(ch, Slot::Empty).map(str::to_owned);
        let mut names: Vec<String> = measured.into_iter().collect();
        names.push("Times New Roman".to_owned());
        names.extend(word_substitutes(family, &self.font_table).into_iter().map(|(n, _)| n));
        for (_, faces) in GENERIC_FALLBACKS {
            names.extend(faces.iter().map(|n| (*n).to_owned()));
        }
        let mut seen: Vec<String> = Vec::new();
        for name in names {
            if seen.contains(&name) {
                continue;
            }
            seen.push(name.clone());
            let found = match self.catalogue.lookup(&name, bold, italic) {
                Some(at) => Some((at, name)),
                None => self.named(&name, bold, italic).map(|(at, s)| (at, s.substitute)),
            };
            let Some((at, used)) = found else { continue };
            let Some(other) = self.load(at) else { continue };
            if let Some(advance) = other.advance(ch) {
                return Some(GlyphAdvance {
                    advance,
                    units_per_em: other.units_per_em(),
                    fallback: Some(used),
                });
            }
        }
        match face {
            LayoutFace::Sfnt(own) => own.glyph_advance(0).map(|advance| GlyphAdvance {
                advance,
                units_per_em: own.units_per_em(),
                fallback: Some(".notdef".to_owned()),
            }),
            LayoutFace::Recorded(_) => None,
        }
    }

    /// The legacy kern adjustment between two characters in `family`'s face, font units;
    /// `None` where the family resolves to no face.
    pub fn kern(&self, family: &str, bold: bool, italic: bool, left: char, right: char) -> Option<i16> {
        self.resolve(family, bold, italic)
            .face
            .map(|face| face.kern(left, right))
    }

    /// The line and script metrics of `family`'s face, if it resolves to one.
    pub fn metrics(&self, family: &str, bold: bool, italic: bool) -> Option<FaceMetrics> {
        self.resolve(family, bold, italic).face.and_then(|face| face.metrics())
    }

    /// The decorations' geometry of `family`'s face, if it resolves to one that has it.
    pub fn decorations(&self, family: &str, bold: bool, italic: bool) -> Option<Decorations> {
        self.resolve(family, bold, italic)
            .face
            .and_then(|face| face.decorations())
    }

    /// The faces of a class Word falls back to, for a report.
    pub fn class_fallbacks(class: FaceClass) -> &'static [&'static str] {
        generic_fallbacks(class)
    }
}
