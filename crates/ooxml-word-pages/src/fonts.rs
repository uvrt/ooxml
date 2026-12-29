//! Owns: the fonts a document is laid out and drawn with -- the machine's folders scanned
//! once ([`FontSetup`]: one scan, the folders' [`FolderTables`]', indexed as Word's catalogue
//! for measuring and as the drawing index for naming faces in SVG, sharing the faces read), and per document its font table's classes and its embedded faces read from
//! its package ([`DocumentFonts`]), as docx2svg's `InstalledFonts` and `drawing_name` find
//! them.
//!
//! Must not: choose the folders (the caller passes docx2svg's, in Word's order) or read a
//! font file beyond what the fonts layer asks for.

use crate::drawings::vml::Inks;
use ooxml_base::Digest;
use ooxml_fonts::ink::TextInk;
use ooxml_fonts::{
    Catalogue, DrawingFonts, DrawingIndex, DrawingName, EmbeddedPart, Folder, FolderTables, FontStore, FontTable,
    FontTableEntry, Location, OfficeTables, WordFontOptions, WordFonts,
};
use ooxml_opc::Package;
use ooxml_word_layout::paint::FaceNames;
use ooxml_word_layout::WordGlyphs;
use ooxml_word_model::xmlread::{attr, child, children, local};
use std::sync::Arc;

/// The machine's fonts for one set of folders and options: scanned once, shared by every
/// document laid out with them.
pub struct FontSetup {
    store: Arc<dyn FontStore>,
    tables: Arc<FolderTables>,
    catalogue: Catalogue,
    index: Arc<DrawingIndex>,
    options: WordFontOptions,
    office: Arc<OfficeTables>,
}

impl std::fmt::Debug for FontSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontSetup")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl FontSetup {
    /// The faces of `folders` (Word's order) read through `store`, laid out with `options`; a
    /// drawing's text (DrawingML, a chart, a metafile) measured with the Office tables `office`,
    /// the faces of the application's folders among them ([`Location::Application`]) first.
    pub fn new(
        store: Arc<dyn FontStore>,
        folders: &[Folder],
        options: WordFontOptions,
        office: Arc<OfficeTables>,
    ) -> FontSetup {
        let tables = Arc::new(FolderTables::new(Arc::clone(&store), folders));
        let catalogue = Catalogue::of(tables.scan(), folders);
        let index = Arc::new(DrawingIndex::with_scan(Arc::clone(&store), tables.scan(), folders));
        let own: Vec<Folder> = folders
            .iter()
            .filter(|f| f.location == Location::Application)
            .cloned()
            .collect();
        let office = if own.is_empty() {
            office
        } else {
            let own = FolderTables::with_scan(Arc::clone(&store), Arc::clone(tables.scan()), &own);
            Arc::new(office.with_application(office.application(own)))
        };
        FontSetup {
            store,
            tables,
            catalogue,
            index,
            options,
            office,
        }
    }

    /// The folders' measure tables, over the same scan: a family's built from its faces when
    /// first asked for (what Excel's AutoFit measures a column's text with).
    #[must_use]
    pub fn folder_tables(&self) -> &Arc<FolderTables> {
        &self.tables
    }

    /// The application's own folders, merged with the font bundle (`None`: it named none).
    #[must_use]
    pub fn application(&self) -> Option<&Arc<FolderTables>> {
        self.office.folders()
    }

    /// The file of the installed face Word lays `family` out with in a style (the style
    /// asked for, else bold, else regular), or `None` where no folder holds one: neither a
    /// substitute nor a document's embedded face counts.
    #[must_use]
    pub fn installed(&self, family: &str, bold: bool, italic: bool) -> Option<&str> {
        let at = self.catalogue.lookup(family, bold, italic)?;
        self.catalogue.file(at.file)
    }

    /// The fonts of the document in `package`: these faces, with its font table and its
    /// embedded faces.
    pub fn document(&self, package: &Package) -> DocumentFonts {
        let table = font_table(package);
        let embedded = embedded_parts(package);
        let fonts = WordFonts::with_catalogue(
            Arc::clone(&self.store),
            self.catalogue.clone(),
            &embedded,
            table.clone(),
            self.options.clone(),
        );
        let epoch = fonts.epoch();
        let drawing = Arc::new(DrawingFonts::new(
            Arc::clone(&self.index),
            &embedded,
            table,
            self.options.clone(),
        ));
        DocumentFonts {
            glyphs: Arc::new(WordGlyphs::new(fonts)),
            names: Arc::new(Names(Arc::clone(&drawing))),
            inks: Arc::new(Names(Arc::clone(&drawing))),
            drawing,
            epoch,
            office: Arc::clone(&self.office),
        }
    }
}

/// A document's fonts: what its layout measures with, and how its SVG names faces.
#[derive(Clone)]
pub struct DocumentFonts {
    /// The faces, as the layout's port.
    pub glyphs: Arc<WordGlyphs>,
    /// How the SVG names faces.
    pub names: Arc<dyn FaceNames>,
    /// A text path's outlines, in the faces Word draws with.
    pub inks: Arc<dyn Inks>,
    /// The faces Word draws the document with, for a rasteriser to be handed
    /// ([`crate::png::faces`]).
    pub drawing: Arc<DrawingFonts>,
    /// What measures under these fonts are keyed by: a change means a new engine.
    pub epoch: Digest,
    /// The Office tables a drawing's text is measured with (the font bundle's).
    pub office: Arc<OfficeTables>,
}

impl std::fmt::Debug for DocumentFonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentFonts")
            .field("epoch", &self.epoch)
            .finish_non_exhaustive()
    }
}

/// Faces named as docx2svg names them on this machine (`drawing_name`), and their outlines
/// (`InstalledFonts.ink`).
struct Names(Arc<DrawingFonts>);

impl FaceNames for Names {
    fn drawing_name(&self, family: &str, bold: bool, italic: bool) -> Option<DrawingName> {
        self.0.drawing_name(family, bold, italic)
    }

    fn draws(&self, family: &str, bold: bool, italic: bool, ch: char) -> bool {
        self.0
            .drawing_face(family, bold, italic)
            .is_some_and(|face| face.advance(ch).is_some())
    }
}

impl Inks for Names {
    fn ink(&self, family: &str, bold: bool, italic: bool, text: &str, oblique: f64) -> Option<TextInk> {
        let face = self.0.drawing_face(family, bold, italic)?;
        let upright = !face.style().is_ok_and(|(_, italic)| italic);
        face.ink(text, if italic && upright { oblique } else { 0.0 })
    }
}

/// Where docx2svg reads the font table: this part, whatever the main part's name
/// (`font_table_classes`, `embedded_faces`).
const FONT_TABLE: &str = "word/fontTable.xml";

/// `word/fontTable.xml`'s `w:family`, `w:pitch` and `w:altName` per face, by its name lowercased
/// (docx2svg's `font_table_classes`); empty where the part is missing or unreadable.
pub fn font_table(package: &Package) -> FontTable {
    let mut out = FontTable::new();
    let Ok(Some(tree)) = package.tree(FONT_TABLE) else {
        return out;
    };
    for font in children(tree.root(), "font") {
        let Some(name) = attr(font, "name") else { continue };
        let value = |what: &str| child(font, what).and_then(|e| attr(e, "val")).map(str::to_owned);
        out.insert(
            name.to_lowercase(),
            FontTableEntry {
                family: value("family"),
                pitch: value("pitch"),
                alt_name: value("altName"),
            },
        );
    }
    out
}

/// Every embedded face of the font table, with its part's bytes as stored (docx2svg's
/// `embedded_faces`): `w:embedRegular`, `w:embedBold`, ... with a relationship to a part
/// the package has.
pub fn embedded_parts(package: &Package) -> Vec<EmbeddedPart> {
    let mut out = Vec::new();
    let Ok(Some(tree)) = package.tree(FONT_TABLE) else {
        return out;
    };
    let Ok(rels) = package.relationships(FONT_TABLE) else {
        return out;
    };
    for font in children(tree.root(), "font") {
        let Some(name) = attr(font, "name") else { continue };
        for embed in ooxml_word_model::xmlread::elements(font) {
            let Some(style) = local(embed).strip_prefix("embed") else {
                continue;
            };
            let (Some(id), Some(key)) = (attr(embed, "id"), attr(embed, "fontKey")) else {
                continue;
            };
            let Some(target) = rels.get(id).filter(|r| !r.external).and_then(|r| r.target_part.clone()) else {
                continue;
            };
            let Ok(Some(bytes)) = package.read(&target) else {
                continue;
            };
            out.push(EmbeddedPart {
                family: name.to_owned(),
                style: style.to_owned(),
                key: key.trim_matches(|c| c == '{' || c == '}').to_owned(),
                bytes: bytes.to_vec(),
            });
        }
    }
    out
}
