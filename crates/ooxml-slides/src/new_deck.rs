//! Owns: a new deck's package, as pptx-agent 0.1's `deck.new` makes one -- from nothing
//! ([`blank`]: the parts PowerPoint writes for a new 16:9 deck, `data/blank`, in the text
//! language and with the date asked, resized for another size) or from a template
//! ([`from_template`]: its masters, layouts, themes and properties, without its slides,
//! sections, custom shows or thumbnail, the core properties started again, a presentation).
//!
//! Must not: open the deck in a session (the host does), or word a refusal (the tool does).

use crate::properties::{new_app, new_core, with_core};
use crate::saving::saved_as;
use crate::slide_list::with_removed;
use crate::slide_size::with_design_resized;
use crate::{Deck, SlidesError};
use ooxml_opc::release::release;
use ooxml_opc::{Limits, Package};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::attr;
use ooxml_zip::{Method, NewEntry, Writer};
use std::sync::Arc;

/// `(name, its data file's text)` for each part name.
macro_rules! blank_parts {
    ($($name:literal),* $(,)?) => {
        [$(($name, include_str!(concat!("../data/blank/", $name)))),*]
    };
}

/// The parts of a new 16:9 deck (`data/blank`, written by its `generate.py` from the frozen
/// 0.1 reference), in the order 0.1's `blank.build` zips them; `@LANG@` and `@DATE@` mark the
/// text language and the date field's text. The core and extended properties follow them.
const BLANK: [(&str, &str); 32] = blank_parts!(
    "[Content_Types].xml",
    "_rels/.rels",
    "ppt/_rels/presentation.xml.rels",
    "ppt/presentation.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideLayouts/_rels/slideLayout2.xml.rels",
    "ppt/slideLayouts/slideLayout2.xml",
    "ppt/slideLayouts/_rels/slideLayout3.xml.rels",
    "ppt/slideLayouts/slideLayout3.xml",
    "ppt/slideLayouts/_rels/slideLayout4.xml.rels",
    "ppt/slideLayouts/slideLayout4.xml",
    "ppt/slideLayouts/_rels/slideLayout5.xml.rels",
    "ppt/slideLayouts/slideLayout5.xml",
    "ppt/slideLayouts/_rels/slideLayout6.xml.rels",
    "ppt/slideLayouts/slideLayout6.xml",
    "ppt/slideLayouts/_rels/slideLayout7.xml.rels",
    "ppt/slideLayouts/slideLayout7.xml",
    "ppt/slideLayouts/_rels/slideLayout8.xml.rels",
    "ppt/slideLayouts/slideLayout8.xml",
    "ppt/slideLayouts/_rels/slideLayout9.xml.rels",
    "ppt/slideLayouts/slideLayout9.xml",
    "ppt/slideLayouts/_rels/slideLayout10.xml.rels",
    "ppt/slideLayouts/slideLayout10.xml",
    "ppt/slideLayouts/_rels/slideLayout11.xml.rels",
    "ppt/slideLayouts/slideLayout11.xml",
    "ppt/theme/theme1.xml",
    "ppt/presProps.xml",
    "ppt/viewProps.xml",
    "ppt/tableStyles.xml",
);

/// The size the blank parts are laid out for.
const BLANK_SIZE: (i64, i64) = (12_192_000, 6_858_000);
/// The fonts and the theme a new deck's `app.xml` lists.
const FONTS_USED: [&str; 3] = ["Aptos", "Aptos Display", "Arial"];
const THEME_NAME: &str = "Office Theme";
/// The package relationship to a thumbnail.
const REL_THUMBNAIL: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";
/// The `p:ext` of a presentation's sections.
const SECTIONS_URI: &str = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}";

/// What a new deck is made with.
#[derive(Debug, Clone, Copy)]
pub struct NewDeck<'a> {
    /// Its slide size, EMU; `None`: the blank deck's 16:9, or the template's own.
    pub size: Option<(i64, i64)>,
    /// The title property.
    pub title: Option<&'a str>,
    /// The author (creator and last modifier).
    pub author: Option<&'a str>,
    /// When it is made, W3CDTF to the second (`2026-01-05T09:00:00Z`).
    pub created: &'a str,
}

/// PowerPoint's English name for a slide size (`app.xml`'s `PresentationFormat`).
#[must_use]
pub fn size_format(size: (i64, i64)) -> &'static str {
    match size {
        (12_192_000, 6_858_000) => "Widescreen",
        (9_144_000, 6_858_000) => "On-screen Show (4:3)",
        (9_144_000, 5_143_500) => "On-screen Show (16:9)",
        (9_144_000, 5_715_000) => "On-screen Show (16:10)",
        (7_315_200, 914_400) => "Banner",
        _ => "Custom",
    }
}

/// A new deck with no slides, in `language`: the Office theme, one master and its eleven
/// layouts, at `new.size` (0.1's `blank.build`).
///
/// # Errors
/// The package's, writing it.
pub fn blank(new: &NewDeck<'_>, language: &str, limits: &Limits) -> Result<Vec<u8>, SlidesError> {
    let size = new.size.unwrap_or(BLANK_SIZE);
    let language = language
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let date = date_text(new.created);
    let core = new_core(new.title, new.author, new.created).write();
    let app = new_app(size_format(size), &FONTS_USED, &[THEME_NAME]).write();
    let mut w = Writer::new();
    let made = BLANK
        .iter()
        .map(|(name, text)| {
            (
                *name,
                text.replace("@LANG@", &language).replace("@DATE@", &date).into_bytes(),
            )
        })
        .chain([("docProps/core.xml", core), ("docProps/app.xml", app)]);
    for (name, data) in made {
        // as `build` zips them: deflated, dated 1980-01-01, made on Unix
        let entry = NewEntry {
            name: name.to_owned(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 33,
            external_attr: 0,
            create_system: 3,
        };
        w.add(&entry, &data).map_err(ooxml_opc::OpcError::from)?;
    }
    let bytes = w.finish(b"").map_err(ooxml_opc::OpcError::from)?;
    if size == BLANK_SIZE {
        return Ok(bytes);
    }
    let package = Package::open(Arc::from(bytes), limits)?;
    let deck = Deck::read(package)?;
    Ok(with_design_resized(deck.package(), deck.presentation(), size)?.save()?)
}

/// `M/D/YYYY` of a W3CDTF date, as PowerPoint writes a new deck's date field.
fn date_text(created: &str) -> String {
    let mut parts = created
        .get(..10)
        .unwrap_or_default()
        .split('-')
        .map(|p| p.trim_start_matches('0'));
    let (year, month, day) = (parts.next(), parts.next(), parts.next());
    format!(
        "{}/{}/{}",
        month.unwrap_or_default(),
        day.unwrap_or_default(),
        year.unwrap_or_default()
    )
}

/// Whether `deck` holds macros (its main part a macro-enabled presentation or template),
/// which a new deck cannot be made from.
#[must_use]
pub fn macro_enabled(deck: &Deck) -> bool {
    deck.package()
        .content_types()
        .ok()
        .and_then(|types| types.of(deck.presentation()).map(|t| t.contains("macroEnabled")))
        .unwrap_or(false)
}

/// A new deck from `template` (a deck or a template, not macro-enabled: [`macro_enabled`]):
/// its slides deleted as a deck's are (their notes, charts and media with them), then its
/// sections, custom shows and thumbnail; the core properties started again (`new`'s title,
/// empty where none, and author, revision 1, made and modified `new.created`; the others the
/// template set kept); at `new.size` where given; saved as a presentation, app.xml brought up
/// to date (0.1's `deck.new` with a template).
///
/// # Errors
/// The package's, where a part is not XML or cannot be written.
pub fn from_template(template: &Deck, new: &NewDeck<'_>) -> Result<Vec<u8>, SlidesError> {
    let presentation = template.presentation();
    let mut package = template.package().clone();
    for slide in template.slides() {
        package = with_removed(&package, presentation, slide.id)?.package;
    }
    package = without_slide_lists(&package, presentation)?;
    let thumbnails: Vec<String> = package
        .relationships("")?
        .iter()
        .filter(|r| r.rel_type == REL_THUMBNAIL)
        .map(|r| r.id.clone())
        .collect();
    package = release(&package, "", &thumbnails)?.package;
    let author = new.author.filter(|a| !a.is_empty());
    package = with_core(
        &package,
        &[
            ("dc:title", None),
            ("dc:creator", None),
            ("cp:lastModifiedBy", None),
            ("dc:title", Some(new.title.unwrap_or_default())),
            ("dc:creator", author),
            ("cp:lastModifiedBy", author),
            ("cp:revision", Some("1")),
            ("dcterms:created", Some(new.created)),
            ("dcterms:modified", Some(new.created)),
        ],
    )?;
    if let Some(size) = new.size.filter(|s| *s != template.size()) {
        package = with_design_resized(&package, presentation, size)?;
    }
    let made = Deck::read(package)?;
    Ok(saved_as(&made, template, false)?.save()?)
}

/// The presentation without its sections' extension (an `p:extLst` left empty goes too) and
/// its custom shows: they listed the slides deleted.
fn without_slide_lists(package: &Package, presentation: &str) -> Result<Package, SlidesError> {
    let tree = package
        .tree(presentation)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{presentation} is not XML")))?;
    let mut root = Owned::open(tree.root());
    let mut changed = false;
    if let Some(at) = root.place("extLst") {
        if let Some(list) = root.at(at) {
            let sections: Vec<usize> = list
                .elements()
                .into_iter()
                .filter(|(place, _)| list.read(*place).is_some_and(|e| attr(&e, "uri") == Some(SECTIONS_URI)))
                .map(|(place, _)| place)
                .collect();
            for place in sections.into_iter().rev() {
                list.remove(place);
                changed = true;
            }
        }
        if root.at(at).is_some_and(|l| l.elements().is_empty()) {
            root.remove(at);
        }
    }
    if let Some(at) = root.place("custShowLst") {
        root.remove(at);
        changed = true;
    }
    if !changed {
        return Ok(package.clone());
    }
    Ok(package.with_tree(presentation, tree.with_root(Arc::new(root.close())))?)
}
