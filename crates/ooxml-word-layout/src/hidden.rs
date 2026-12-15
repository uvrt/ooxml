//! Owns: which paragraphs vanish from the layout because hidden text is not printed (lane
//! p5-w3; Word measured by `crates/ooxml-oracle/word/probes/hidden_paragraphs_probe.py`,
//! `word/observations/hidden-paragraphs-word.json`): a paragraph whose mark is hidden
//! (`w:vanish`, written or through its style) and whose every run that shows something is
//! hidden too takes no room at all -- no line, no space before or after, no page break
//! before, no break of its runs -- while its list still counts it and the paragraphs beside
//! it read it for their contextual spacing (the flow's and the cell's business).
//!
//! Two kinds are left as they lay out today, Word's way not modelled (known differences in
//! the observation): a paragraph holding a section break (Word starts no page there), and a
//! hidden mark after visible runs (Word joins them to the next paragraph's first line). A
//! hidden paragraph with a visible mark is an empty line, as Word draws it.
//!
//! Must not: lay anything out, or decide what a cell's last paragraph does (it holds the
//! cell's end mark: it never vanishes, the table layout's rule).

use ooxml_word_model::model::{Paragraph, Run};
use ooxml_word_model::value::{Props, Value};
use ooxml_word_model::{Model, WordDocument};

fn hidden(props: &Props) -> bool {
    props.get("vanish").is_some_and(Value::truthy)
}

/// Whether a run draws anything when shown: text, a tab or break, a drawing.
fn shows(run: &Run) -> bool {
    !run.text.is_empty() || !run.breaks.is_empty() || !run.anchors.is_empty() || !run.drawings.is_empty()
}

/// Whether `paragraph` vanishes: its mark hidden, every run that shows something hidden, and
/// no section break held.
pub fn vanishes(model: &mut Model, document: &WordDocument, paragraph: &Paragraph) -> bool {
    if paragraph.section.is_some() || !hidden(&model.resolve_mark(document, paragraph)) {
        return false;
    }
    paragraph
        .runs
        .iter()
        .filter(|r| shows(r))
        .all(|r| hidden(&model.resolve_run(document, paragraph, r)))
}
