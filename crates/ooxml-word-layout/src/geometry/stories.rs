//! Owns: a page's header and footer as drawn (docx2svg's `_draw_stories` and `_draw_story`):
//! the story the page's kind shows, its page-number fields holding the page's values and
//! its `STYLEREF`s the page's texts, laid out as a document of its own and stacked from
//! where Word puts it -- a header's first line's box from `w:pgMar/@w:header` below the
//! page's top, a footer's last from `@w:footer` above its foot -- and each of its frames where
//! [`crate::story_layout`] has it on the page, a story page of its own.
//!
//! Must not: lay out the body, or compute what a `STYLEREF` shows (the layout has, per page).

use super::walk::Walked;
use super::PageFrame;
use crate::engine::DocumentLayout;
use crate::fields::{field_text, page_counts};
use crate::flow::{Flow, FlowState};
use crate::page_stories::story_on_page;
use crate::paginate::PageInfo;
use crate::px::Px;
use crate::stories::{story_references, StoryContext};
use crate::story_layout::{Story, StoryPlace};
use ooxml_word_model::model::{Block, Paragraph, Run, Table};
use ooxml_word_model::value::Text;
use ooxml_word_model::Model;
use std::sync::Arc;

/// What a page draws beyond its body: its header and footer, its footnotes, and what of
/// them is not drawn here, by reason.
#[derive(Debug, Clone, Default)]
pub struct PageParts {
    /// The header and footer.
    pub stories: Vec<StoryPage>,
    /// The footnotes it draws: at its foot, or at its columns' feet, or in its note area.
    pub footnotes: Vec<StoryPage>,
    /// The endnotes' continuation separator's line a page they go on to opens with, as a
    /// flow of its own (drawn before the body's lines).
    pub opening: Option<StoryPage>,
    /// What is not drawn.
    pub unpainted: Vec<String>,
}

/// A header or footer (or a page's footnotes) as a page draws it.
#[derive(Debug, Clone)]
pub struct StoryPage {
    /// `header` or `footer`.
    pub kind: &'static str,
    /// Its part (`word/header1.xml`).
    pub part: Text,
    /// Its blocks, the page's field values in.
    pub blocks: Arc<[Block]>,
    /// Its flow.
    pub flow: Flow,
    /// Its lines and rows as stacked on the page.
    pub walked: Walked,
    /// The right edge a note separator's line is cut at, where its column is narrower
    /// than the line (below mode 15).
    pub clip: Option<Px>,
    /// Its paragraphs broken again where they were placed (a note area's in a column of
    /// another width), by flow item.
    pub broken: crate::paginate::LineStore,
    /// How wide its text is laid out, where it is not the page's text column (a frame's).
    pub width: Option<Px>,
}

/// What a page's stories need beyond the layout: the story context and its flow state.
pub struct StoryJob<'a, 'm> {
    /// The context stories are laid out in.
    pub cx: &'a StoryContext<'a>,
    /// The model.
    pub model: &'m mut Model,
    /// The stories' measures, kept by content.
    pub state: &'m mut FlowState,
}

/// `blocks` with each field's run holding its text on the page `info` describes, where it
/// can be computed (`substitute_blocks`).
fn with_fields(blocks: &[Block], text: &dyn Fn(&Run) -> Option<String>) -> Vec<Block> {
    fn paragraph(p: &Arc<Paragraph>, text: &dyn Fn(&Run) -> Option<String>) -> Arc<Paragraph> {
        if !p.runs.iter().any(|r| r.field.is_some()) {
            return Arc::clone(p);
        }
        let runs: Vec<Run> = p
            .runs
            .iter()
            .map(|run| match run.field.as_ref().and_then(|_| text(run)) {
                Some(t) if *t != *run.text => Run {
                    text: Arc::from(t.as_str()),
                    ..run.clone()
                },
                _ => run.clone(),
            })
            .collect();
        Arc::new(Paragraph {
            runs: runs.into(),
            ..(**p).clone()
        })
    }
    fn block(b: &Block, text: &dyn Fn(&Run) -> Option<String>) -> Block {
        match b {
            Block::Paragraph(p) => Block::Paragraph(paragraph(p, text)),
            Block::Table(t) => {
                let rows = t
                    .rows
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|cell| cell.iter().map(|b| block(b, text)).collect())
                            .collect()
                    })
                    .collect();
                Block::Table(Arc::new(Table { rows, ..(**t).clone() }))
            }
        }
    }
    blocks.iter().map(|b| block(b, text)).collect()
}

/// A header's or footer's frame that reaches the body's text on this page alone (its fields
/// make it larger here than where the layout looked).
const REACHES_BODY: &str = "text around a header's or footer's frame that reaches the body on this page";

/// The header and footer page `page` (0-based, blank pages counted; `info`) shows, laid
/// out and stacked in `frame`, their frames each on its own after them; what of them is not
/// drawn as Word draws it goes to `unpainted`.
pub fn page_stories(
    job: &mut StoryJob<'_, '_>,
    layout: &DocumentLayout,
    frame: &PageFrame,
    (page, info): (usize, &PageInfo),
    unpainted: &mut Vec<String>,
) -> Vec<StoryPage> {
    let document = job.cx.document;
    if info.blank {
        return Vec::new();
    }
    let references = story_references(&document.sections);
    let (Some((headers, footers)), Some(section)) = (references.get(info.section), document.sections.get(info.section))
    else {
        return Vec::new();
    };
    let props = &section.properties;
    let counts = page_counts(layout, info.section);
    let format = props.page_number_format.as_deref();
    let text = |run: &Run| -> Option<String> {
        let field = run.field.as_ref()?;
        if &*field.keyword == "STYLEREF" {
            return None;
        }
        field_text(&field.instruction, &field.keyword, info.number, counts, format).ok()
    };
    let mut out = Vec::new();
    for (kind, refs) in [("header", headers), ("footer", footers)] {
        let Some(id) = refs.get(info.story.name()) else {
            continue;
        };
        let Some(blocks) = document.stories.get(id).filter(|b| !b.is_empty()) else {
            continue;
        };
        let blocks = story_on_page(blocks, layout.story_texts(job.cx.locale), page, id);
        let blocks: Arc<[Block]> = with_fields(&blocks, &text).into();
        let frames = layout.stories.frames(info.section, id);
        let story = Story::new(job.cx, job.model, job.state, (&blocks, frames), props);
        let place = StoryPlace {
            props,
            header: kind == "header",
            odd: page % 2 == 0,
            left: frame.left,
        };
        let (texts, reaches) = story.place(job.cx, &place, (frame.top, frame.bottom));
        if reaches {
            unpainted.push(REACHES_BODY.to_owned());
        }
        let part = document.story_parts.get(id).cloned().unwrap_or_else(|| id.clone());
        out.extend(texts.into_iter().map(|text| StoryPage {
            kind,
            part: part.clone(),
            blocks: text.blocks,
            flow: text.flow,
            walked: text.walked,
            clip: None,
            broken: text.broken,
            width: text.width,
        }));
    }
    out
}
