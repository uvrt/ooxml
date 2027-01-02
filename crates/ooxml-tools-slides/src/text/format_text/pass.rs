//! Owns: what `ppt_format_text` writes on the runs and paragraphs of one body ([`text_pass`]), and what it
//! takes out of them ([`Clear`]): a size, a typed face, a colour.
//!
//! A colour taken out leaves the list style of a shape that has one of the deck's looks ([`has_look`]):
//! the look's own text is there, which is what shows again.
//!
//! Must not: read an item, or find the body it is for.

use super::{chosen_paragraphs, chosen_runs, element_now, Place, Scope, Working};
use ooxml_drawingml::text_format::{
    clear_list_style_colours, clear_list_style_faces, clear_list_style_sizes, clear_paragraph_colours,
    clear_paragraph_faces, clear_paragraph_sizes, clear_run_colour, clear_run_faces, format_paragraph, format_run,
    ParagraphFormat, RunFormat,
};
use ooxml_slides::looks::Worn;
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;

/// What a format takes out of its text: the sizes (`size: 0`), the typed faces (`font:
/// "theme"`), the colours (`color: "inherit"`).
#[derive(Debug, Clone, Copy)]
pub(super) struct Clear {
    pub sizes: bool,
    pub faces: bool,
    pub colours: bool,
    /// The colours of the text's own list style too, where that is not a look's ([`has_look`]).
    pub listed_colours: bool,
}

impl Clear {
    pub(super) fn any(self) -> bool {
        self.sizes || self.faces || self.colours
    }
}

/// Whether the shape at `place` has one of the deck's looks.
pub(super) fn has_look(working: &mut Working, place: Place<'_>) -> Result<bool, ToolError> {
    Ok(match place {
        Place::Shape { found, .. } => element_now(working, found)?.is_some_and(|shape| Worn::of(&shape).is_some()),
        Place::Notes(_) => false,
    })
}

/// The runs, what is removed of them and the paragraphs (all but a character bullet) of
/// `scope`.
pub(super) fn text_pass(body: &mut Owned, scope: Scope, runs: &RunFormat, clear: Clear, paragraphs: &ParagraphFormat) {
    for at in chosen_paragraphs(body, scope) {
        let Some(paragraph) = body.at(at) else {
            continue;
        };
        let run_places = chosen_runs(paragraph, scope);
        for r in &run_places {
            if let Some(run) = paragraph.at(*r) {
                format_run(run, runs);
            }
        }
        match scope {
            Scope::Run { .. } => {
                for r in &run_places {
                    if let Some(properties) = paragraph.at(*r).and_then(|run| run.child("rPr")) {
                        if clear.sizes {
                            properties.remove_attr("sz");
                        }
                        if clear.faces {
                            clear_run_faces(properties);
                        }
                        if clear.colours {
                            clear_run_colour(properties);
                        }
                    }
                }
            }
            _ => {
                if clear.sizes {
                    clear_paragraph_sizes(paragraph);
                }
                if clear.faces {
                    clear_paragraph_faces(paragraph);
                }
                if clear.colours {
                    clear_paragraph_colours(paragraph);
                }
            }
        }
        if !matches!(scope, Scope::Run { .. }) {
            format_paragraph(paragraph, paragraphs);
        }
    }
    if scope == Scope::Body {
        // the shape's own list style's sizes go too (0.1's `TextFrame.clear_size`), and so
        // do its faces
        if clear.sizes {
            clear_list_style_sizes(body);
        }
        if clear.faces {
            clear_list_style_faces(body);
        }
        if clear.listed_colours {
            clear_list_style_colours(body);
        }
    }
}
