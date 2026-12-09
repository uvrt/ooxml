//! Owns: a deck's parts read into the model the inheritance resolver walks
//! (`ooxml-slides-layout`): a slide master ([`MasterPart`]: its colour map and text
//! styles), a layout ([`LayoutPart`]), a slide ([`SlidePart`]: its colour map override and
//! `showMasterSp`), a notes slide ([`NotesPart`]) and the notes master (a [`MasterPart`] whose
//! text style is its `p:notesStyle`), each with its common data
//! ([`Sheet`]: name, background, shape tree), read as pptx2svg 0.3.10 reads them
//! (`parse/parts.py`). Shape trees, fills, list styles, colour maps and themes are read
//! through `ooxml-drawingml`'s readers.
//!
//! What a part holds of its own XML only: what its relationships lead to (a slide's layout,
//! a layout's master, a master's theme) is the deck's ([`crate::Deck`]), so a part read is
//! kept by its content alone ([`crate::PartModels`]).
//!
//! Must not: resolve inheritance (a placeholder's chain, a colour, a text level: the
//! resolver's), or change a part.

use ooxml_colour::ColourMap;
use ooxml_drawingml::read::{fill, text, theme, tree};
use ooxml_drawingml::source::{Fill, StyleRef};
use ooxml_drawingml::text::ListStyle;
use ooxml_drawingml::tree::Node;
use ooxml_schema::a;
use ooxml_xml::view::{attr, attr_ns, attr_num, child, children};
use ooxml_xml::Element;

/// A part's background (`p:bg`).
#[derive(Debug, Clone, PartialEq)]
pub enum Background {
    /// `p:bgPr`'s fill.
    Fill(Fill),
    /// `p:bgRef`: an index into the theme's background fills (from 1001) with its colour.
    Reference(StyleRef),
}

/// What every slide, layout, master and notes slide has (`p:cSld`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sheet {
    /// `p:cSld@name`.
    pub name: Option<String>,
    /// `p:cSld/p:bg`, where it states a fill or a reference.
    pub background: Option<Background>,
    /// `p:cSld/p:spTree`'s members, in z-order.
    pub shapes: Vec<Node>,
}

/// A master's text styles (`p:txStyles`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextStyles {
    /// `p:titleStyle`.
    pub title: Option<ListStyle>,
    /// `p:bodyStyle`.
    pub body: Option<ListStyle>,
    /// `p:otherStyle`.
    pub other: Option<ListStyle>,
    /// A notes master's `p:notesStyle` (a slide master has none).
    pub notes: Option<ListStyle>,
}

/// A slide master's part.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MasterPart {
    /// Name, background, shapes.
    pub sheet: Sheet,
    /// `p:clrMap`, the slots it states.
    pub colour_map: Option<ColourMap>,
    /// `p:txStyles`.
    pub text_styles: TextStyles,
}

/// A slide layout's part.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutPart {
    /// Name, background, shapes.
    pub sheet: Sheet,
    /// `p:sldLayout@type`.
    pub kind: Option<String>,
    /// `p:clrMapOvr`'s mapping (`None` for the master's).
    pub colour_override: Option<ColourMap>,
    /// `@showMasterSp`: whether the master's shapes show (absent: they do).
    pub show_master_shapes: bool,
}

/// A slide's part.
#[derive(Debug, Clone, PartialEq)]
pub struct SlidePart {
    /// Name, background, shapes.
    pub sheet: Sheet,
    /// `p:clrMapOvr`'s mapping (`None` for the master's).
    pub colour_override: Option<ColourMap>,
    /// `@showMasterSp` ("Hide background graphics" when false; absent: shown).
    pub show_master_shapes: bool,
}

/// A notes slide's part.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NotesPart {
    /// Name, background, shapes (the slide image and the notes placeholder among them).
    pub sheet: Sheet,
}

/// What a presentation part says of the deck as a whole beyond its slide list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PresentationProps {
    /// `p:notesSz`, EMU, where stated.
    pub notes_size: Option<(i64, i64)>,
    /// `p:defaultTextStyle`.
    pub default_text_style: Option<ListStyle>,
    /// `@firstSlideNum` (absent: 1; 0 is legal).
    pub first_slide_number: i64,
    /// `p:embeddedFontLst`, in document order.
    pub embedded_fonts: Vec<EmbeddedFont>,
}

/// One `p:embeddedFont`: a family and the presentation part's relationships to its cuts
/// (pptx2svg's `read_embedded_fonts`: an entry without a typeface or without any cut is
/// left out).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmbeddedFont {
    /// `p:font/@typeface`, as written.
    pub typeface: String,
    /// `(bold, italic, relationship id)` of each cut it states, in `regular`, `bold`,
    /// `italic`, `boldItalic` order.
    pub cuts: Vec<(bool, bool, String)>,
}

const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn embedded_fonts(root: &Element) -> Vec<EmbeddedFont> {
    let Some(list) = child(root, "embeddedFontLst") else {
        return Vec::new();
    };
    children(list, "embeddedFont")
        .filter_map(|node| {
            let typeface = child(node, "font")
                .and_then(|f| attr(f, "typeface"))
                .filter(|t| !t.is_empty())?;
            let cuts: Vec<(bool, bool, String)> = [
                ("regular", false, false),
                ("bold", true, false),
                ("italic", false, true),
                ("boldItalic", true, true),
            ]
            .into_iter()
            .filter_map(|(tag, bold, italic)| {
                let id = child(node, tag)
                    .and_then(|c| attr_ns(c, NS_R, "id"))
                    .filter(|v| !v.is_empty())?;
                Some((bold, italic, id.to_owned()))
            })
            .collect();
            (!cuts.is_empty()).then(|| EmbeddedFont {
                typeface: typeface.to_owned(),
                cuts,
            })
        })
        .collect()
}

/// The part kinds kept by content ([`crate::PartModels`]).
#[derive(Debug, Clone)]
pub(crate) enum Read {
    Master(std::sync::Arc<MasterPart>),
    Layout(std::sync::Arc<LayoutPart>),
    Slide(std::sync::Arc<SlidePart>),
    Notes(std::sync::Arc<NotesPart>),
    Theme(std::sync::Arc<theme::Theme>),
    TableStyles(std::sync::Arc<ooxml_drawingml::table_styles::TableStyles>),
    Ids(std::sync::Arc<crate::ids::ShapeIndex>),
    Rels(std::sync::Arc<ooxml_opc::Relationships>),
    Presentation(std::sync::Arc<PresentationProps>),
}

/// `p:sldMaster` read.
pub(crate) fn master(root: &Element) -> MasterPart {
    let styles = child(root, "txStyles");
    let style = |name: &str| text::list_style(styles.and_then(|s| child(s, name)));
    MasterPart {
        sheet: sheet(root),
        colour_map: theme::colour_map(child(root, "clrMap")),
        text_styles: TextStyles {
            title: style("titleStyle"),
            body: style("bodyStyle"),
            other: style("otherStyle"),
            notes: None,
        },
    }
}

/// `p:notesMaster` read, as a master: its shapes, colour map and `p:notesStyle`.
pub(crate) fn notes_master(root: &Element) -> MasterPart {
    MasterPart {
        sheet: sheet(root),
        colour_map: theme::colour_map(child(root, "clrMap")),
        text_styles: TextStyles {
            notes: text::list_style(child(root, "notesStyle")),
            ..TextStyles::default()
        },
    }
}

/// `p:sldLayout` read.
pub(crate) fn layout(root: &Element) -> LayoutPart {
    LayoutPart {
        sheet: sheet(root),
        kind: attr(root, "type").map(str::to_owned),
        colour_override: theme::colour_map_override(child(root, "clrMapOvr")),
        show_master_shapes: show_master_shapes(root),
    }
}

/// `p:sld` read.
pub(crate) fn slide(root: &Element) -> SlidePart {
    SlidePart {
        sheet: sheet(root),
        colour_override: theme::colour_map_override(child(root, "clrMapOvr")),
        show_master_shapes: show_master_shapes(root),
    }
}

/// `p:notes` read.
pub(crate) fn notes(root: &Element) -> NotesPart {
    NotesPart { sheet: sheet(root) }
}

/// What `p:presentation` says beyond its slide list.
pub(crate) fn presentation(root: &Element) -> PresentationProps {
    PresentationProps {
        notes_size: child(root, "notesSz").and_then(|n| Some((whole(n, "cx")?, whole(n, "cy")?))),
        default_text_style: text::list_style(child(root, "defaultTextStyle")),
        first_slide_number: whole(root, "firstSlideNum").unwrap_or(1),
        embedded_fonts: embedded_fonts(root),
    }
}

/// `p:cSld` of `root`.
fn sheet(root: &Element) -> Sheet {
    let common = child(root, "cSld");
    Sheet {
        name: common.and_then(|c| attr(c, "name")).map(str::to_owned),
        background: common.and_then(|c| child(c, "bg")).and_then(background),
        shapes: tree::shape_tree(
            common.and_then(|c| child(c, "spTree")),
            &tree::Compatibility::powerpoint().along([Some(root), common].into_iter().flatten()),
        ),
    }
}

/// `p:bg`: `p:bgPr`'s fill where it states one, else `p:bgRef` (pptx2svg's
/// `parse_background`).
fn background(bg: &Element) -> Option<Background> {
    if let Some(found) = child(bg, "bgPr").and_then(|p| fill::fill(Some(p))) {
        return Some(Background::Fill(found));
    }
    fill::style_ref(child(bg, "bgRef").map(a::StyleRef::new)).map(Background::Reference)
}

/// `@showMasterSp`: absent is shown; else `1` or `true` (ooxml-common's `is_true`).
fn show_master_shapes(root: &Element) -> bool {
    attr(root, "showMasterSp").is_none_or(|v| matches!(v, "1" | "true"))
}

/// A numeric attribute as ooxml-common's `int_attr` reads it: the number, toward zero.
fn whole(node: &Element, name: &str) -> Option<i64> {
    // Truncation toward zero is the point (Python's `int()` of a float); `as` saturates.
    #[allow(clippy::cast_possible_truncation)]
    attr_num(node, name).map(|v| v.trunc() as i64)
}

#[cfg(test)]
mod tests;
