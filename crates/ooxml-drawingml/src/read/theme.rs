//! Owns: reading a theme's colour scheme, font scheme and format scheme, and colour maps
//! (`p:clrMap`, `p:clrMapOvr`, a chart's `c:clrMapOvr`), as ooxml-common
//! (`parse_color_scheme`, `parse_format_scheme`) and pptx2svg (`parse_color_map`,
//! `parse_font_scheme`) read them.
//!
//! Must not: resolve the scheme (`crate::resolve`, `ooxml-colour`) or choose a face for a
//! run (the consumer's: a deck's text resolution, the Word model's layout).

use super::colour::colour;
use super::fill::{effects, fill_element, line, three_d};
use crate::source::FormatScheme;
use ooxml_colour::{ColourMap, SourceColour, ThemeColours};
use ooxml_schema::a;
use ooxml_xml::view::elements;
use ooxml_xml::Element;

/// The colour scheme's slots, in schema order.
pub const SCHEME_SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
];

/// The colour-map slots.
pub const MAP_SLOTS: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink",
];

/// A theme as stated: its colour scheme (slot -> colour choice, in schema order, the slots
/// with a readable colour only), its font scheme and its format scheme.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Theme {
    /// The colour scheme.
    pub colours: Vec<(String, SourceColour)>,
    /// The font scheme.
    pub fonts: FontScheme,
    /// The format scheme.
    pub formats: FormatScheme,
}

/// One font collection of a theme (`a:majorFont`, `a:minorFont`): each typeface as stated
/// (an empty `typeface` kept as it is), `None` where the element or attribute is absent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontCollection {
    /// `a:latin@typeface`.
    pub latin: Option<String>,
    /// `a:ea@typeface`.
    pub east_asian: Option<String>,
    /// `a:cs@typeface`.
    pub complex_script: Option<String>,
    /// The first East Asian face of the per-script list ([`EAST_ASIAN_SCRIPTS`] in order;
    /// an empty face skipped).
    pub east_asian_script: Option<String>,
    /// The per-script list (`a:font@script` -> `@typeface`), in order, empty faces skipped.
    pub scripts: Vec<(String, String)>,
}

/// `a:fontScheme`: the heading (major) and body (minor) collections.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontScheme {
    /// `a:majorFont`.
    pub major: FontCollection,
    /// `a:minorFont`.
    pub minor: FontCollection,
}

/// The East Asian scripts of a collection's `a:font script="..."` list, in the order a face
/// is taken from them (pptx2svg's `EAST_ASIAN_SCRIPTS`: Japanese first, as PowerPoint's PDF
/// export of a stock theme chose it).
pub const EAST_ASIAN_SCRIPTS: [&str; 4] = ["Jpan", "Hans", "Hant", "Hang"];

impl Theme {
    /// The colour scheme as the colour engine takes it.
    pub fn colour_map(&self) -> ThemeColours {
        self.colours.iter().cloned().collect()
    }
}

/// A theme part's root (`a:theme`) read.
pub fn theme(root: &Element) -> Theme {
    let elements = a::Theme::new(root).elements();
    Theme {
        colours: colour_scheme(elements.and_then(a::ThemeElements::colours)),
        fonts: font_scheme(elements.and_then(a::ThemeElements::fonts)),
        formats: format_scheme(elements.and_then(a::ThemeElements::formats)),
    }
}

/// `a:fontScheme` as stated (empty where absent).
pub fn font_scheme(scheme: Option<a::FontScheme<'_>>) -> FontScheme {
    let Some(scheme) = scheme else {
        return FontScheme::default();
    };
    FontScheme {
        major: font_collection(scheme.major()),
        minor: font_collection(scheme.minor()),
    }
}

fn font_collection(collection: Option<a::FontCollection<'_>>) -> FontCollection {
    let Some(collection) = collection else {
        return FontCollection::default();
    };
    let face = |font: Option<a::TextFont<'_>>| font.and_then(a::TextFont::typeface).map(str::to_owned);
    let script = |wanted: &str| {
        collection
            .scripts()
            .find(|f| f.script() == Some(wanted))
            .and_then(a::TextFont::typeface)
            .filter(|t| !t.is_empty())
    };
    FontCollection {
        latin: face(collection.latin()),
        east_asian: face(collection.east_asian()),
        complex_script: face(collection.complex_script()),
        east_asian_script: EAST_ASIAN_SCRIPTS.iter().find_map(|s| script(s)).map(str::to_owned),
        scripts: collection
            .scripts()
            .filter_map(|f| {
                Some((
                    f.script()?.to_owned(),
                    f.typeface().filter(|t| !t.is_empty())?.to_owned(),
                ))
            })
            .collect(),
    }
}

/// `a:clrScheme` as slot -> colour choice.
pub fn colour_scheme(scheme: Option<a::ColourScheme<'_>>) -> Vec<(String, SourceColour)> {
    let Some(scheme) = scheme else {
        return Vec::new();
    };
    SCHEME_SLOTS
        .iter()
        .filter_map(|slot| {
            let holder = ooxml_xml::view::child(scheme.element(), slot);
            Some(((*slot).to_owned(), colour(holder)?))
        })
        .collect()
}

fn bare_fills(list: Option<a::Any<'_>>) -> Vec<crate::source::Fill> {
    list.map(|l| elements(l.element()).filter_map(fill_element).collect())
        .unwrap_or_default()
}

/// `a:fmtScheme`: what a style reference's index selects (empty where absent).
pub fn format_scheme(scheme: Option<a::FormatScheme<'_>>) -> FormatScheme {
    let Some(scheme) = scheme else {
        return FormatScheme::default();
    };
    FormatScheme {
        fill_styles: bare_fills(scheme.fill_styles()),
        line_styles: scheme
            .line_styles()
            .into_iter()
            .flat_map(a::LineStyleList::lines)
            .filter_map(|ln| line(Some(ln)))
            .collect(),
        effect_styles: scheme
            .effect_styles()
            .into_iter()
            .flat_map(a::EffectStyleList::styles)
            .map(|style| effects(style.effects()))
            .collect(),
        effect_3d: scheme
            .effect_styles()
            .into_iter()
            .flat_map(a::EffectStyleList::styles)
            .map(|style| three_d(style.scene(), style.shape_3d()))
            .collect(),
        background_fill_styles: bare_fills(scheme.background_fill_styles()),
    }
}

/// A colour map (`p:clrMap`, `a:overrideClrMapping`): only the slots it states; `None`
/// where it states none.
pub fn colour_map(map: Option<&Element>) -> Option<ColourMap> {
    let map = map?;
    let mapping: ColourMap = MAP_SLOTS
        .iter()
        .filter_map(|slot| Some(((*slot).to_owned(), ooxml_xml::view::attr(map, slot)?.to_owned())))
        .collect();
    (!mapping.is_empty()).then_some(mapping)
}

/// `p:clrMapOvr`: `None` for `a:masterClrMapping` ("the master's map") or no override.
pub fn colour_map_override(override_: Option<&Element>) -> Option<ColourMap> {
    let mapping = a::ColourMapOverride::new(override_?).mapping()?;
    colour_map(Some(mapping.element()))
}
