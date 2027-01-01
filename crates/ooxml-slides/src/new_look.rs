//! Owns: the look a new shape starts from ([`NewLook`]): what the deck's theme defines for one
//! of its kind (`a:objectDefaults`' `a:spDef`, `a:txDef`, `a:lnDef`), given to it over the look
//! PowerPoint gives one in a theme without definitions, which is what `new_shapes` makes
//! ([`NewLook::given_to`]), or under the text written into it since ([`NewLook::under_text`]).
//! What a call states is written over it afterwards, piece by piece. Everything that makes a
//! shape in the deck's own look comes here.
//!
//! As PowerPoint for Windows does it (`ooxml-oracle/powerpoint/observations/windows/new-looks.json`):
//! the definition's properties and its style each stand for PowerPoint's own whole, also where
//! they are empty or not there; its text frame's and its `a:defPPr`'s settings go over
//! PowerPoint's own one by one, on the shape's text and not in its list style; its geometry, its
//! place and its list levels count for nothing. Not followed: whether the text wraps and what
//! happens when it does not fit, for a new shape has the box its call states.
//!
//! Must not: find a slide's theme or carry a picture fill's relationship (the tools'), or
//! change a definition ([`crate::default_text`]).

use crate::default_shape::in_force;
use crate::default_text::Made;
use crate::looks::KeptLook;
use crate::new_parts::{a, p, A, R};
use ooxml_drawingml::shape_props::line_fill;
use ooxml_schema::orders::local::{BODY_PROPERTIES, PARAGRAPH_PROPERTIES, RUN_PROPERTIES, SHAPE_PROPERTIES};
use ooxml_xml::owned::{Order, Owned};
use ooxml_xml::view::{attr, child, local};
use ooxml_xml::Element;

/// A style's references, all needed.
const REFERENCES: [&str; 4] = ["lnRef", "fillRef", "effectRef", "fontRef"];
/// What is a new shape's own, not its look's.
const OWN_PLACE: [&str; 3] = ["xfrm", "prstGeom", "custGeom"];
/// What says how the text and its box fit: the call's box stays.
const FIT: [&str; 4] = ["wrap", "noAutofit", "normAutofit", "spAutoFit"];
/// What a run's properties say of the text itself, not of its look.
const OF_TEXT: [&str; 6] = ["lang", "altLang", "smtClean", "dirty", "err", "bmk"];

/// Whether nothing of `shape`'s outline is drawn: it says so, or neither it nor the shape's style
/// gives one a fill (`a:lnRef` 0), as a definition may leave it.
#[must_use]
pub fn draws_no_line(shape: &Element) -> bool {
    let outline = child(shape, "spPr").and_then(|properties| child(properties, "ln"));
    let fill = outline.and_then(line_fill);
    let reference = child(shape, "style").and_then(|style| child(style, "lnRef"));
    match fill {
        Some(fill) => local(fill) == "noFill",
        None => reference.and_then(|r| attr(r, "idx")).is_none_or(|index| index == "0"),
    }
}

/// The look a new shape of one kind starts from in a theme.
#[derive(Debug, Clone)]
pub struct NewLook {
    made: Made,
    /// `None`: PowerPoint's own.
    definition: Option<Element>,
}

impl NewLook {
    /// The look `theme` (its `a:theme`; none: PowerPoint's own) defines for `made`.
    #[must_use]
    pub fn of(theme: Option<&Element>, made: Made) -> NewLook {
        let definition = theme
            .and_then(|theme| child(theme, "objectDefaults"))
            .and_then(|defaults| child(defaults, made.tag()))
            .cloned();
        NewLook { made, definition }
    }

    /// [`NewLook::of`] the template itself, where the deck's `default` look is written over what it
    /// defines for shapes ([`crate::default_shape`]): that look is given by name, over this.
    #[must_use]
    pub fn of_template(theme: Option<&Element>, made: Made, default: Option<&KeptLook>) -> NewLook {
        let written = default.filter(|_| made == Made::Shape);
        match written.and_then(|default| in_force(theme?, default)) {
            Some(written) => NewLook {
                made,
                definition: written.before,
            },
            None => NewLook::of(theme, made),
        }
    }

    /// This look without the settings of a run that `said` names (`sz`, `b`, `solidFill`...): a
    /// look the shape has by name says them, in its list style, which a run's own would hide.
    #[must_use]
    pub fn without_text(mut self, said: &[&str]) -> NewLook {
        let Some(definition) = self.definition.as_ref().filter(|_| !said.is_empty()) else {
            return self;
        };
        let mut definition = Owned::open(definition);
        let run = definition
            .child("lstStyle")
            .and_then(|styles| styles.child("defPPr"))
            .and_then(|paragraph| paragraph.child("defRPr"));
        if let Some(run) = run {
            for name in said {
                run.remove_attr(name);
                if let Some(at) = run.place(name) {
                    run.remove(at);
                }
            }
            self.definition = Some(definition.close());
        }
        self
    }

    /// Whether its definition names parts of the theme's (a picture filling the shape).
    #[must_use]
    pub fn is_related(&self) -> bool {
        fn related(element: &Element) -> bool {
            element.attributes().iter().any(|a| a.name.namespace() == Some(R))
                || element.child_elements().any(|inner| related(inner))
        }
        let properties = self.definition.as_ref().and_then(|d| child(d, "spPr"));
        properties.is_some_and(related)
    }

    /// `shape`, new and without text, with this look.
    #[must_use]
    pub fn given_to(&self, shape: &Element) -> Element {
        let Some(definition) = &self.definition else {
            return shape.clone();
        };
        let mut shape = Owned::open(shape);
        if let Some(properties) = shape.child("spPr") {
            for (place, name) in properties.elements().into_iter().rev() {
                if !OWN_PLACE.contains(&name.as_str()) {
                    properties.remove(place);
                }
            }
            for stated in child(definition, "spPr").into_iter().flat_map(Element::child_elements) {
                if !OWN_PLACE.contains(&local(stated)) {
                    put(properties, SHAPE_PROPERTIES, stated);
                }
            }
        }
        self.style_given(definition, &mut shape);
        if let Some(body) = shape.child("txBody") {
            if let (Some(frame), Some(stated)) = (body.child("bodyPr"), child(definition, "bodyPr")) {
                over(frame, stated, BODY_PROPERTIES, &FIT, Wins::Stated);
            }
            self.text_given(definition, body, Wins::Stated);
        }
        shape.close()
    }

    /// `shape`, its text written since it was given this look, with the look's text format
    /// under what each paragraph and run states.
    #[must_use]
    pub fn under_text(&self, shape: &Element) -> Element {
        let mut shape = Owned::open(shape);
        if let (Some(definition), Some(body)) = (&self.definition, shape.child("txBody")) {
            self.text_given(definition, body, Wins::Own);
        }
        shape.close()
    }

    /// The definition's style for the shape's; none where it has none. (One that lacks a
    /// reference is not a style: PowerPoint's own stays.)
    fn style_given(&self, definition: &Element, shape: &mut Owned) {
        let stated = child(definition, "style");
        if stated.is_some_and(|style| REFERENCES.iter().any(|tag| child(style, tag).is_none())) {
            return;
        }
        if let Some(at) = shape.place("style") {
            shape.remove(at);
        }
        let style = stated.map(|style| {
            let references = REFERENCES.iter().filter_map(|tag| child(style, tag));
            references.fold(p("style"), |out, reference| out.with(copied(reference)))
        });
        if let (Some(style), Some(at)) = (style, shape.place("spPr")) {
            shape.insert(at + 1, style);
        }
    }

    /// The definition's text format on each paragraph of `body` and its runs.
    fn text_given(&self, definition: &Element, body: &mut Owned, wins: Wins) {
        let Some(paragraph) = child(definition, "lstStyle").and_then(|styles| child(styles, "defPPr")) else {
            return;
        };
        let mut format = copied(paragraph);
        if let Some(at) = format.place("defRPr") {
            format.remove(at);
        }
        if self.made == Made::TextBox && format.attr("algn") == Some("l") {
            // (what a text box has without it, and has here: PowerPoint's own definition says so)
            format.remove_attr("algn");
        }
        let format = format.close();
        let run = child(paragraph, "defRPr");
        for place in body.places("p") {
            let Some(paragraph) = body.at(place) else { continue };
            if !format.attributes().is_empty() || !format.children().is_empty() {
                if paragraph.place("pPr").is_none() {
                    paragraph.insert(0, a("pPr"));
                }
                if let Some(properties) = paragraph.child("pPr") {
                    over(properties, &format, PARAGRAPH_PROPERTIES, &[], wins);
                }
            }
            let Some(run) = run else { continue };
            for (place, name) in paragraph.elements() {
                let Some(piece) = paragraph.at(place) else { continue };
                match name.as_str() {
                    "endParaRPr" => over(piece, run, RUN_PROPERTIES, &OF_TEXT, wins),
                    "r" | "br" | "fld" => {
                        if piece.place("rPr").is_none() {
                            piece.insert(0, a("rPr"));
                        }
                        if let Some(properties) = piece.child("rPr") {
                            over(properties, run, RUN_PROPERTIES, &OF_TEXT, wins);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Which of two settings of one thing stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wins {
    /// The definition's.
    Stated,
    /// The one there.
    Own,
}

/// `stated`'s attributes and children, but for those named `not`, each put on `properties`,
/// whose children follow `order`: over or under what they say of the same thing.
fn over(properties: &mut Owned, stated: &Element, order: Order, not: &[&str], wins: Wins) {
    for attribute in stated.attributes() {
        let name = attribute.name.local();
        let free = wins == Wins::Stated || properties.attr(name).is_none();
        if attribute.name.namespace().is_none() && !not.contains(&name) && free {
            properties.set_attr(name, &attribute.value);
        }
    }
    for one in stated.child_elements().filter(|e| !not.contains(&local(e))) {
        let same = order.iter().find(|step| step.contains(&local(one)));
        let there = same
            .into_iter()
            .flat_map(|step| step.iter())
            .find_map(|name| properties.place(name));
        match there {
            Some(_) if wins == Wins::Own => continue,
            Some(at) => properties.remove(at),
            None => None,
        };
        put(properties, order, one);
    }
}

/// A copy of `element` put among `parent`'s children; none of an extension list, whose
/// extensions may name the definition.
fn put(parent: &mut Owned, order: Order, element: &Element) {
    if local(element) != "extLst" && element.name().namespace() == Some(A) {
        parent.insert_ordered(Some(order), copied(element));
    }
}

/// `element` with the prefixes a slide declares, without extensions.
pub(crate) fn copied(element: &Element) -> Owned {
    let mut out = a(local(element));
    for attribute in element.attributes() {
        match attribute.name.namespace() {
            None => out.set_attr(attribute.name.local(), &attribute.value),
            Some(R) => out.set_ns_attr(("r", R), attribute.name.local(), &attribute.value),
            Some(_) => {}
        }
    }
    element
        .child_elements()
        .filter(|e| local(e) != "extLst" && e.name().namespace() == Some(A))
        .fold(out, |out, inner| out.with(copied(inner)))
}

#[cfg(test)]
mod tests;
