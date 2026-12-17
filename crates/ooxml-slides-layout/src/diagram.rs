//! Owns: the drawing of a SmartArt diagram whose file has no cached drawing (T6d's edits drop
//! it): its data model, layout definition, quick style and colours read through the frame's
//! relationships, laid out by `ooxml-drawingml`'s interpreter (`diagram::layout`) in the
//! frame's extent, and drawn as PowerPoint caches a drawing (`layout::drawing`), for the
//! resolver to resolve as it resolves a cached one; and the faces a diagram's text is
//! measured in ([`diagram_faces`]).
//!
//! Text is measured with Office's measured tables (`TableMeasurer::for_rules(&POWERPOINT, office)`),
//! never with the faces a machine or a deck has, so every caller resolves the same model.
//!
//! Must not: replace a cached drawing (PowerPoint's own layout keeps winning), draw a layout
//! whose algorithms the interpreter has not got (4c's: the frame stays empty), or paint.

use ooxml_colour::ColourContext;
use ooxml_drawingml::diagram::drawing::CachedDrawing;
use ooxml_drawingml::diagram::layout::{
    drawing, geometry, lays_out, presentation, DataModel, LayoutDef, Looks, Measuring,
};
use ooxml_drawingml::read::colour::colour_node;
use ooxml_drawingml::read::theme::{FontCollection, EAST_ASIAN_SCRIPTS};
use ooxml_drawingml::read::tree::Compatibility;
use ooxml_drawingml::tree::Frame;
use ooxml_fonts::OfficeTables;
use ooxml_opc::Package;
use ooxml_render::{TableMeasurer, POWERPOINT};
use ooxml_text::Faces;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::{Element, Tree};
use std::sync::Arc;

/// The theme font script a language's text takes its East Asian or complex-script face from.
fn script_of(lang: &str) -> Option<&'static str> {
    let prefix = lang.split('-').next().unwrap_or_default();
    Some(match (prefix, lang) {
        ("ko", _) => "Hang",
        ("ja", _) => "Jpan",
        ("zh", "zh-TW" | "zh-HK" | "zh-MO") => "Hant",
        ("zh", _) => "Hans",
        ("ar" | "fa" | "ur", _) => "Arab",
        ("he" | "yi", _) => "Hebr",
        ("th", _) => "Thai",
        _ => return None,
    })
}

/// The faces a diagram's text is measured in: the theme's minor font, its East Asian or
/// complex-script slot filled from the per-script face of the first language in the data
/// model (`model`) that takes one, where the slot is empty.
#[must_use]
pub fn diagram_faces(minor: &FontCollection, model: &Element) -> [Option<String>; 3] {
    let mut stack: Vec<&Element> = vec![model];
    let mut script = None;
    while let Some(n) = stack.pop() {
        if local(n) == "rPr" {
            script = attr(n, "lang").and_then(script_of);
            if script.is_some() {
                break;
            }
        }
        stack.extend(elements(n));
    }
    let scripted = script.and_then(|s| minor.scripts.iter().find(|(k, _)| k == s).map(|(_, f)| f.clone()));
    let east_asian = script.is_some_and(|s| EAST_ASIAN_SCRIPTS.contains(&s));
    let (ea, cs) = if east_asian { (scripted, None) } else { (None, scripted) };
    let stated = |f: &Option<String>| f.clone().filter(|f| !f.is_empty());
    [
        stated(&minor.latin),
        stated(&minor.east_asian).or(ea),
        stated(&minor.complex_script).or(cs),
    ]
}

/// A part `owner`'s relationship `id` names, read.
fn related_tree(package: &Package, owner: &str, id: Option<&str>) -> Option<Tree> {
    let rels = package.relationships(owner).ok()?;
    let target = rels.get(id?)?.target_part.clone()?;
    package.tree(&target).ok().flatten()
}

/// The drawing made for diagram `frame` in `owner` (its extent `size`, EMU), coloured by
/// `colours`, its lines from the theme part `theme`, and measured in the theme's `minor`
/// font; `None` where a part it needs is
/// missing or does not read, or the layout takes an algorithm the interpreter has not.
pub(crate) fn made_drawing(
    package: &Package,
    owner: &str,
    frame: &Frame,
    size: (f64, f64),
    (minor, theme): (Option<&FontCollection>, Option<&str>),
    colours: &ColourContext,
    office: &Arc<OfficeTables>,
) -> Option<CachedDrawing> {
    let ids = frame.diagram.as_ref()?;
    let data_part = CachedDrawing::data_part(package, owner, frame.fallback.as_deref())?;
    let model = package.tree(&data_part).ok().flatten()?;
    let def = related_tree(package, owner, ids.layout.as_deref())?;
    let quick_style = related_tree(package, owner, ids.quick_style.as_deref());
    let colour_def = related_tree(package, owner, ids.colours.as_deref());
    let def = LayoutDef::read(def.root()).ok()?;
    let data = DataModel::read(model.root()).ok()?;
    let p = presentation(&def, &data).ok()?;
    // a layout with an algorithm the interpreter has not (4c's) stays an empty frame
    if !lays_out(&p) {
        return None;
    }
    let [latin, east_asian, complex] = minor.map(|m| diagram_faces(m, model.root())).unwrap_or_default();
    // the measure a made drawing's text is fitted with
    let measure = TableMeasurer::for_rules(&POWERPOINT, Arc::clone(office));
    let measuring = Measuring {
        measure: &measure,
        faces: Faces {
            latin: latin.as_deref(),
            east_asian: east_asian.as_deref(),
            complex: complex.as_deref(),
            symbol: None,
        },
    };
    let laid = geometry(&p, &data, size, measuring);
    let theme = theme.and_then(|part| package.tree(part).ok().flatten());
    let line_styles = theme
        .as_ref()
        .and_then(|t| child(t.root(), "themeElements"))
        .and_then(|e| child(e, "fmtScheme"))
        .and_then(|f| child(f, "lnStyleLst"));
    let looks = Looks {
        quick_style: quick_style.as_ref().map(|t| &**t.root()),
        colours: colour_def.as_ref().map(|t| &**t.root()),
        line_styles,
    };
    let colour_of = |e: &Element| {
        let c = colours.resolve_unrounded(&colour_node(e)?).ok().flatten()?;
        Some([c.rgb[0], c.rgb[1], c.rgb[2], c.alpha])
    };
    let tree = drawing(model.root(), &data, &p, &laid, looks, &colour_of);
    Some(CachedDrawing::made(data_part, tree, &Compatibility::powerpoint()))
}
