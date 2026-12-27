//! Owns: a theme's default text for new text boxes and shapes, what PowerPoint's "Set as
//! Default" writes: the size and the Latin face in `a:objectDefaults`' `a:txDef` and `a:spDef`
//! (`a:lstStyle/a:defPPr/a:defRPr`), read ([`DefaultText::of`]), changed ([`with_default_text`])
//! and given to a new shape as PowerPoint gives it, on its text and not in its list style
//! ([`DefaultText::given_to`]). Measured in PowerPoint for Mac: only `a:defPPr` counts, and a
//! definition stands for a new shape's whole look, so a theme without one is given PowerPoint's
//! own whole, and one there loses nothing but the size and face changed.
//!
//! Must not: follow anything else a definition states (a fill, insets, bold: `line_default` in
//! `new_shapes` reads a line's), or find a slide's theme (the deck's).

use crate::new_parts::a;
use ooxml_schema::orders::local::{PARAGRAPH_PROPERTIES, RUN_PROPERTIES};
use ooxml_xml::owned::{Order, Owned};
use ooxml_xml::view::{attr, child};
use ooxml_xml::Element;

/// The theme's own body font, as a face names it.
pub const THEME_BODY: &str = "+mn-lt";

const THEME: Order = &[
    &["themeElements"],
    &["objectDefaults"],
    &["extraClrSchemeLst"],
    &["custClrLst"],
    &["extLst"],
];
const DEFAULTS: Order = &[&["spDef"], &["lnDef"], &["txDef"], &["extLst"]];
const DEFINITION: Order = &[&["spPr"], &["bodyPr"], &["lstStyle"], &["style"], &["extLst"]];
/// `a:lstStyle`'s first child.
const LIST_STYLE: Order = &[&["defPPr"], &["lvl1pPr"]];

/// What is made: each kind has a default of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    /// A text box (`a:txDef`).
    TextBox,
    /// Any other shape (`a:spDef`).
    Shape,
}

impl Made {
    /// Both kinds.
    pub const ALL: [Made; 2] = [Made::TextBox, Made::Shape];

    fn tag(self) -> &'static str {
        match self {
            Made::TextBox => "txDef",
            Made::Shape => "spDef",
        }
    }

    /// The definition PowerPoint writes for one, its text's default empty: what a new one is
    /// made as without any.
    fn definition(self) -> Owned {
        let (properties, frame, align) = match self {
            Made::TextBox => (
                a("spPr").with(a("noFill")),
                a("bodyPr")
                    .with_attr("vert", "horz")
                    .with_attr("rtlCol", "0")
                    .with(a("spAutoFit")),
                "l",
            ),
            Made::Shape => (
                a("spPr"),
                a("bodyPr").with_attr("rtlCol", "0").with_attr("anchor", "ctr"),
                "ctr",
            ),
        };
        let text = a("defPPr").with_attr("algn", align).with(a("defRPr"));
        let definition = a(self.tag())
            .with(properties)
            .with(frame)
            .with(a("lstStyle").with(text));
        match self {
            Made::TextBox => definition,
            Made::Shape => definition.with(crate::new_shapes::shape_style(a("style"))),
        }
    }
}

/// The size and face new text takes where it states none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DefaultText {
    /// Hundredths of a point (`sz`).
    pub size: Option<i32>,
    /// The Latin face, or a theme pointer (`+mn-lt`).
    pub face: Option<String>,
}

impl DefaultText {
    /// The default `theme` (its `a:theme`) states for `made`; empty where it states none.
    #[must_use]
    pub fn of(theme: &Element, made: Made) -> DefaultText {
        let stated = ["objectDefaults", made.tag(), "lstStyle", "defPPr", "defRPr"]
            .into_iter()
            .try_fold(theme, |at, name| child(at, name));
        let Some(stated) = stated else {
            return DefaultText::default();
        };
        DefaultText {
            size: attr(stated, "sz").and_then(|sz| sz.parse().ok()),
            face: child(stated, "latin")
                .and_then(|latin| attr(latin, "typeface"))
                .filter(|face| !face.is_empty())
                .map(str::to_owned),
        }
    }

    /// Whether it states neither.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.size.is_none() && self.face.is_none()
    }

    /// The new shape `shape` with this default on its empty paragraph's end, where the text
    /// put in it takes its format from.
    #[must_use]
    pub fn given_to(&self, shape: &Element) -> Element {
        if self.is_empty() {
            return shape.clone();
        }
        let mut shape = Owned::open(shape);
        let end = shape
            .child("txBody")
            .and_then(|body| body.child("p"))
            .and_then(|paragraph| paragraph.child("endParaRPr"));
        if let Some(end) = end {
            if let Some(size) = self.size {
                end.set_attr("sz", &size.to_string());
            }
            if let Some(face) = &self.face {
                set_face(end, face);
            }
        }
        shape.close()
    }
}

/// A change of the default: what is left out stays as it was, `Some(None)` takes it away.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DefaultTextChange {
    /// Hundredths of a point.
    pub size: Option<Option<i32>>,
    /// The face.
    pub face: Option<Option<String>>,
}

/// `theme` (its `a:theme`) with `change` made in its default for text boxes and that for
/// shapes. A definition that then states neither and is as [`with_default_text`] made it goes.
#[must_use]
pub fn with_default_text(theme: &Element, change: &DefaultTextChange) -> Element {
    let mut root = Owned::open(theme);
    let sets = matches!(change.size, Some(Some(_))) || matches!(change.face, Some(Some(_)));
    let like = root.name().clone();
    if sets {
        root.sub(&like, "objectDefaults", Some(THEME));
    }
    if let Some(defaults) = root.child("objectDefaults") {
        for made in Made::ALL {
            if sets {
                defaults.child_or_insert(made.tag(), Some(DEFAULTS), || made.definition());
            }
            if let Some(definition) = defaults.child(made.tag()) {
                changed(definition, sets, change);
            }
            let ours = made.definition().close();
            if defaults.read_child(made.tag()).is_some_and(|d| *d == ours) {
                if let Some(at) = defaults.place(made.tag()) {
                    defaults.remove(at);
                }
            }
        }
    }
    root.close()
}

/// `change` made in one definition; `sets`: it states a size or a face.
fn changed(definition: &mut Owned, sets: bool, change: &DefaultTextChange) {
    let like = definition.name().clone();
    if sets {
        definition
            .sub(&like, "lstStyle", Some(DEFINITION))
            .sub(&like, "defPPr", Some(LIST_STYLE))
            .sub(&like, "defRPr", Some(PARAGRAPH_PROPERTIES));
    }
    let text = definition
        .child("lstStyle")
        .and_then(|styles| styles.child("defPPr"))
        .and_then(|paragraph| paragraph.child("defRPr"));
    let Some(text) = text else {
        return;
    };
    match &change.size {
        Some(Some(size)) => text.set_attr("sz", &size.to_string()),
        Some(None) => text.remove_attr("sz"),
        None => {}
    }
    match &change.face {
        Some(Some(face)) => set_face(text, face),
        Some(None) => without_face(text),
        None => {}
    }
}

/// `properties` with the Latin face `face`, what described the one before gone with it.
fn set_face(properties: &mut Owned, face: &str) {
    without_face(properties);
    let like = properties.name().clone();
    properties.insert_ordered(
        Some(RUN_PROPERTIES),
        Owned::like(&like, "latin").with_attr("typeface", face),
    );
}

fn without_face(properties: &mut Owned) {
    while let Some(at) = properties.place("latin") {
        properties.remove_with_space(at);
    }
}

#[cfg(test)]
mod tests;
