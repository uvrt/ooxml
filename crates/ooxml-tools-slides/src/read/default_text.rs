//! Owns: what a new text box or shape without a size or font of its own is given
//! ([`default_text`], `describe`'s `default_text`): one of each made as `ppt_add_shape` makes it,
//! in the look the theme defines, and read by the resolver that draws a slide, so that whatever gives
//! the size or font -- the theme's default (`a:txDef`, `a:spDef`), else the presentation's
//! `p:defaultTextStyle`, else PowerPoint's own fallback -- is said as it comes out.
//!
//! Must not: walk a style chain (`ooxml_slides_layout`), or say what else a default states (bold,
//! a fill), which a new shape gets too.

use super::compact::number;
use crate::call::DeckCall;
use ooxml_drawingml::shape_props::Transform;
use ooxml_drawingml::text_edit::replace_body_text;
use ooxml_slides::default_text::{Made, THEME_BODY};
use ooxml_slides::new_look::NewLook;
use ooxml_slides::new_shapes::{autoshape, text_box, Autofit, NewShape};
use ooxml_slides::SlidesError;
use ooxml_slides_layout::resolve::Kind;
use ooxml_slides_layout::text::typeface;
use ooxml_slides_layout::text_chain::{Layer, Source, DEFAULT_SIZE};
use ooxml_slides_layout::SheetContext;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::child;
use ooxml_xml::Element;
use serde_json::{Map, Value};

/// The size and font a new text box on `master`'s slides gets where they are not 18 pt and the
/// theme's body font; `shapes` those of other shapes where they differ (`null`: 18 pt and the
/// body font); `from: presentation` where the theme's default gives none of them. `None` where
/// both kinds get 18 pt and the body font.
///
/// # Errors
/// The package's error for a part it cannot read.
pub(crate) fn default_text(call: &DeckCall<'_>, master: &str) -> Result<Option<Value>, SlidesError> {
    let Some(context) = SheetContext::new(call.deck, call.office, master)? else {
        return Ok(None);
    };
    let theme = match call.deck.theme_of(master) {
        Some(theme) => call.deck.package().tree(theme)?,
        None => None,
    };
    let mut by_theme = false;
    let mut said = |made| {
        let look = NewLook::of(theme.as_ref().map(|t| &**t.root()), made);
        differing(&context, &look.given_to(&unstyled(made)), &mut by_theme)
    };
    let (mut text_box, shape) = (said(Made::TextBox), said(Made::Shape));
    if text_box != shape {
        let shapes = if shape.is_empty() {
            Value::Null
        } else {
            Value::Object(shape)
        };
        text_box.insert("shapes".into(), shapes);
    }
    if text_box.is_empty() {
        return Ok(None);
    }
    if !by_theme {
        text_box.insert("from".into(), Value::from("presentation"));
    }
    Ok(Some(Value::Object(text_box)))
}

/// A new shape as `ppt_add_shape` makes it.
fn unstyled(made: Made) -> Element {
    let shape = NewShape {
        id: 0,
        name: "",
        frame: Transform::default(),
        language: "en-US",
    };
    match made {
        Made::TextBox => text_box(&shape, Autofit::None),
        Made::Shape | Made::Line => autoshape(&shape, "rect", &[]),
    }
}

/// The size and font `shape`'s text is drawn in on `context`'s sheet, each only where it is not
/// 18 pt or the theme's body font; `by_theme` where the shape itself states one of them.
fn differing(context: &SheetContext<'_>, shape: &Element, by_theme: &mut bool) -> Map<String, Value> {
    let mut said = Map::new();
    let Some(Kind::Shape(look)) = context.new_shape(&worded(shape)).map(|e| e.kind) else {
        return said;
    };
    let run = look
        .text
        .as_ref()
        .and_then(|body| body.paragraphs.first())
        .and_then(|paragraph| paragraph.runs.first());
    let Some(run) = run else {
        return said;
    };
    if let Some(size) = run.properties.font_size.filter(|size| *size != DEFAULT_SIZE) {
        *by_theme |= run.sources.size == Some(Source::Run);
        said.insert("size".into(), number(size));
    }
    let body_font = typeface(context.fonts(), Some(THEME_BODY));
    if let Some(face) = run
        .properties
        .font_family
        .as_ref()
        .filter(|f| Some(*f) != body_font.as_ref())
    {
        *by_theme |= matches!(run.sources.latin, Some(Source::Run | Source::Layer(Layer::FontRef, _)));
        said.insert("font".into(), Value::from(face.as_str()));
    }
    said
}

/// `shape` with a word in it: its format is a run's.
fn worded(shape: &Element) -> Element {
    let Some(body) = child(shape, "txBody").map(|body| replace_body_text(body, "x")) else {
        return shape.clone();
    };
    let mut shape = Owned::open(shape);
    if let Some(at) = shape.place("txBody") {
        shape.remove(at);
        shape.insert(at, Owned::open(&body));
    }
    shape.close()
}
