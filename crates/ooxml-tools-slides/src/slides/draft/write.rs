//! Owns: the paragraphs an outline's blocks become in one text body, as pptx-agent 0.1.27's
//! `outline/draft.py` writes them (`_Writer`, `_fill_body`): a list item a bullet or a number
//! of its level, written out only where the text body's list styles would not give it (their
//! chain: [`slide_chain`], [`notes_chain`]); a plain paragraph in a bulleted body without
//! one; bold, italic, strikethrough, code and links as runs.
//!
//! Must not: choose where text goes.

use super::layouts::{placeholder_of, title_type};
use super::outline::Block;
use super::values::{Placed, Values, LINE_BREAK};
use crate::edit::Working;
use crate::read::markdown::{normalise, Inline, ListKind, Mark};
use crate::read::outline::has_scheme;
use crate::text::links::related;
use ooxml_opc::Package;
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, elements, local};
use ooxml_xml::Element;
use std::sync::Arc;

const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The face code is written in (0.1's `CODE_FONT`).
const CODE_FONT: &str = "Consolas";
/// A bullet's and a number's margin and hanging indent at level 0, and a level's step.
const BULLET: (i64, i64) = (285_750, -285_750);
const NUMBER: (i64, i64) = (514_350, -514_350);
const LEVEL_STEP: i64 = 457_200;

/// A new DrawingML element.
pub(crate) use ooxml_slides::new_parts::a;

/// The list styles a text body's paragraphs inherit from, nearest first (0.1's
/// `style_chain`, `notes_chain`).
pub(crate) type Chain = Vec<Arc<Element>>;

/// `shape`'s `p:txBody/a:lstStyle`.
fn list_style(shape: &Element) -> Option<Arc<Element>> {
    child(shape, "txBody")
        .and_then(|b| b.child_elements().find(|e| local(e) == "lstStyle"))
        .cloned()
}

/// The master placeholder kind a placeholder type inherits from (0.1's `_MASTER_KIND`).
pub(crate) fn master_kind(kind: Option<&str>) -> &str {
    match kind {
        Some("title" | "ctrTitle") => "title",
        Some(other @ ("dt" | "ftr" | "sldNum" | "hdr")) => other,
        _ => "body",
    }
}

/// The shapes of a part's shape tree.
pub(crate) fn tree_shapes(root: &Element) -> impl Iterator<Item = &Element> {
    child(root, "cSld")
        .and_then(|c| child(c, "spTree"))
        .into_iter()
        .flat_map(elements)
}

/// The chain of a slide shape `shape` (0.1's `style_chain`): its own list style; for a
/// placeholder its layout placeholder's, its master placeholder's and the master's text
/// style for its kind; the presentation's default text style.
pub(crate) fn slide_chain(
    shape: &Element,
    placeholder: Option<(Option<&str>, Option<i64>)>,
    layout: Option<&Element>,
    master: Option<&Element>,
    presentation: Option<&Element>,
) -> Chain {
    let mut chain: Chain = list_style(shape).into_iter().collect();
    let mut style = None;
    if let Some((own, idx)) = placeholder {
        let mut kind = own.map(str::to_owned);
        if let Some(layout_shape) =
            layout.and_then(|l| crate::slides::empty_placeholders::layout_placeholder(l, own, idx))
        {
            chain.extend(list_style(layout_shape));
            if let Some(ph) = child(layout_shape, "nvSpPr")
                .and_then(|n| child(n, "nvPr"))
                .and_then(|n| child(n, "ph"))
            {
                kind = attr(ph, "type").map(str::to_owned);
            }
        }
        let wanted = master_kind(kind.as_deref());
        if let Some(found) = master
            .into_iter()
            .flat_map(tree_shapes)
            .find(|candidate| placeholder_of(candidate).is_some_and(|ph| master_kind(attr(ph, "type")) == wanted))
        {
            chain.extend(list_style(found));
        }
        style = Some(if title_type(kind.as_deref()) {
            "titleStyle"
        } else if matches!(kind.as_deref().unwrap_or("obj"), "body" | "subTitle" | "obj") {
            "bodyStyle"
        } else {
            "otherStyle"
        });
    }
    if let (Some(master), Some(style)) = (master, style) {
        chain.extend(
            child(master, "txStyles")
                .and_then(|t| t.child_elements().find(|e| local(e) == style))
                .cloned(),
        );
    }
    chain.extend(
        presentation
            .and_then(|p| p.child_elements().find(|e| local(e) == "defaultTextStyle"))
            .cloned(),
    );
    chain
}

/// The chain of a notes page's body `shape` (0.1's `notes_chain`): its own list style, the
/// notes master's body placeholder's and its notes style.
pub(crate) fn notes_chain(package: &Package, shape: &Element, master: Option<&str>) -> Chain {
    let mut chain: Chain = list_style(shape).into_iter().collect();
    let Some(tree) = master.and_then(|m| package.tree(m).ok().flatten()) else {
        return chain;
    };
    if let Some(body) = tree_shapes(tree.root())
        .find(|s| placeholder_of(s).is_some_and(|ph| attr(ph, "type").unwrap_or("obj") == "body"))
    {
        chain.extend(list_style(body));
    }
    chain.extend(tree.root().child_elements().find(|e| local(e) == "notesStyle").cloned());
    chain
}

/// The list kind the chain gives a paragraph of `level` (0.1's `_bullet`).
fn inherited(chain: &Chain, level: usize) -> ListKind {
    let name = format!("lvl{}pPr", level + 1);
    for style in chain {
        let Some(properties) = style.child_elements().find(|e| local(e) == name) else {
            continue;
        };
        for node in elements(properties) {
            match local(node) {
                "buNone" => return ListKind::Plain,
                "buChar" | "buBlip" => return ListKind::Bullet,
                "buAutoNum" => return ListKind::Number,
                _ => {}
            }
        }
    }
    ListKind::Plain
}

/// Paragraphs from outline blocks into one text body of one part (0.1's `_Writer`).
pub(super) struct Writer<'w> {
    working: &'w mut Working,
    /// The part the text is in (its hyperlinks' source).
    part: &'w str,
    chain: Chain,
    language: &'w str,
    /// The values the outline's texts name.
    values: &'w Values<'w>,
    /// Those of the text body so far, and its characters (a paragraph's end and a line break one
    /// each); `None` before its first paragraph.
    placed: Placed,
    length: Option<usize>,
}

impl<'w> Writer<'w> {
    pub(super) fn new(
        working: &'w mut Working,
        part: &'w str,
        chain: Chain,
        language: &'w str,
        values: &'w Values<'w>,
    ) -> Writer<'w> {
        Writer {
            working,
            part,
            chain,
            language,
            values,
            placed: Placed::new(),
            length: None,
        }
    }

    /// The values of the text body written, each with its place in it; the next paragraph is
    /// another body's first.
    pub(super) fn placed(&mut self) -> Placed {
        self.length = None;
        std::mem::take(&mut self.placed)
    }

    /// The paragraphs of `blocks`.
    ///
    /// # Errors
    /// As [`related`].
    pub(crate) fn paragraphs(&mut self, blocks: &[Block]) -> Result<Vec<Owned>, ToolError> {
        let mut out = Vec::new();
        for block in blocks {
            out.extend(self.block(block, 0)?);
        }
        Ok(out)
    }

    fn block(&mut self, block: &Block, level: usize) -> Result<Vec<Owned>, ToolError> {
        let line = |line: &str| {
            vec![Inline::Text(
                line.to_owned(),
                crate::read::markdown::Marks::default().with(Mark::Code),
                None,
            )]
        };
        Ok(match block {
            Block::P(inline, _) | Block::H(_, inline) => vec![self.paragraph(ListKind::Plain, 0, 1, inline, false)?],
            Block::Quote(inner) => {
                let mut out = Vec::new();
                for block in inner {
                    out.extend(self.block(block, level)?);
                }
                out
            }
            Block::Code(text) => {
                let mut out = Vec::new();
                for text in text.trim_end_matches('\n').split('\n') {
                    out.push(self.paragraph(ListKind::Plain, 0, 1, &line(text), false)?);
                }
                out
            }
            Block::List { ordered, start, items } => self.list(*ordered, *start, items, level)?,
            _ => Vec::new(),
        })
    }

    fn list(&mut self, ordered: bool, start: i64, items: &[Vec<Block>], level: usize) -> Result<Vec<Owned>, ToolError> {
        let level = level.min(8);
        let kind = if ordered { ListKind::Number } else { ListKind::Bullet };
        let mut out = Vec::new();
        for (number, item) in items.iter().enumerate() {
            let mut first = true;
            for inner in item {
                match inner {
                    Block::List {
                        ordered, start, items, ..
                    } => out.extend(self.list(*ordered, *start, items, level + 1)?),
                    Block::P(inline, _) | Block::H(_, inline) if first => {
                        let from = if number == 0 { start } else { 1 };
                        out.push(self.paragraph(kind, level, from, inline, number == 0 && start != 1)?);
                        first = false;
                    }
                    other => out.extend(self.block(other, level)?),
                }
            }
            if first {
                out.push(self.paragraph(kind, level, 1, &[], false)?);
            }
        }
        Ok(out)
    }

    /// One paragraph (0.1's `_Writer.paragraph`).
    ///
    /// # Errors
    /// As [`related`].
    pub(crate) fn paragraph(
        &mut self,
        kind: ListKind,
        level: usize,
        start: i64,
        inline: &[Inline],
        restart: bool,
    ) -> Result<Owned, ToolError> {
        let mut paragraph = a("p");
        let inherited = inherited(&self.chain, level);
        let lvl = level.to_string();
        if kind == ListKind::Plain {
            if inherited != ListKind::Plain {
                paragraph.push(
                    a("pPr")
                        .with_attr("marL", "0")
                        .with_attr("indent", "0")
                        .with(a("buNone")),
                );
            }
        } else if kind == inherited && !restart {
            if level > 0 {
                paragraph.push(a("pPr").with_attr("lvl", &lvl));
            }
        } else {
            paragraph.push(list_properties(kind, inherited, level, start));
        }
        let mut length = self.length.map_or(0, |length| length + 1);
        let runs = self.runs(inline, &mut length)?;
        self.length = Some(length);
        let empty = runs.is_empty();
        for run in runs {
            paragraph.push(run);
        }
        if empty {
            paragraph.push(a("endParaRPr").with_attr("lang", self.language));
        }
        Ok(paragraph)
    }

    /// The runs of `inline`, which begins at `length` in its text body and moves it to its end.
    fn runs(&mut self, inline: &[Inline], length: &mut usize) -> Result<Vec<Owned>, ToolError> {
        let kept: Vec<Inline> = inline
            .iter()
            .filter(|i| matches!(i, Inline::Text(..) | Inline::Br))
            .cloned()
            .collect();
        let mut out = Vec::new();
        for item in normalise(&kept) {
            let Inline::Text(text, marks, href) = item else {
                out.push(line_break(self.language));
                *length += 1;
                continue;
            };
            let mut properties = a("rPr").with_attr("lang", self.language);
            for (mark, name, value) in [
                (Mark::Strong, "b", "1"),
                (Mark::Em, "i", "1"),
                (Mark::Strike, "strike", "sngStrike"),
            ] {
                if marks.has(mark) {
                    properties.set_attr(name, value);
                }
            }
            if marks.has(Mark::Code) {
                properties.push(a("latin").with_attr("typeface", CODE_FONT));
            }
            if let Some(href) = href.filter(|h| has_scheme(h)) {
                let (id, _) = related(self.working, self.part, &href)?;
                properties.push(a("hlinkClick").with_ns_attr(("r", RELATIONSHIPS), "id", &id));
            }
            let (text, placed) = self.values.shown(&text);
            let start = *length;
            *length += text.chars().count();
            if placed.is_empty() {
                out.push(a("r").with(properties).with(a("t").with_text(&text)));
                continue;
            }
            self.placed
                .extend(placed.into_iter().map(|(at, value)| (start + at, value)));
            for (n, line) in text.split(LINE_BREAK).enumerate() {
                if n > 0 {
                    out.push(line_break(self.language));
                }
                if !line.is_empty() {
                    out.push(a("r").with(properties.clone()).with(a("t").with_text(line)));
                }
            }
        }
        Ok(out)
    }
}

fn line_break(language: &str) -> Owned {
    a("br").with(a("rPr").with_attr("lang", language))
}

/// A list paragraph's `a:pPr` where the chain does not give its kind or it restarts.
fn list_properties(kind: ListKind, inherited: ListKind, level: usize, start: i64) -> Owned {
    let (margin, indent) = if kind == ListKind::Bullet { BULLET } else { NUMBER };
    let mut properties = a("pPr");
    if kind != inherited {
        #[allow(clippy::cast_possible_wrap, reason = "a level is at most 8")]
        let margin = margin + level as i64 * LEVEL_STEP;
        properties.set_attr("marL", &margin.to_string());
        properties.set_attr("indent", &indent.to_string());
    }
    if level > 0 {
        properties.set_attr("lvl", &level.to_string());
    }
    if kind == ListKind::Bullet {
        properties.push(
            a("buFont")
                .with_attr("typeface", "Arial")
                .with_attr("panose", "020B0604020202020204")
                .with_attr("pitchFamily", "34")
                .with_attr("charset", "0"),
        );
        properties.push(a("buChar").with_attr("char", "\u{2022}"));
    } else {
        properties.push(a("buFont").with_attr("typeface", "+mj-lt"));
        let mut numbering = a("buAutoNum").with_attr("type", "arabicPeriod");
        if start != 1 {
            numbering.set_attr("startAt", &start.to_string());
        }
        properties.push(numbering);
    }
    properties
}

/// `body` (a `p:txBody`) with its paragraphs replaced by `paragraphs`, one empty paragraph
/// where there are none (0.1's `_fill_body`).
pub(crate) fn fill_body(body: &mut Owned, paragraphs: Vec<Owned>, language: &str) {
    for place in body.places("p").into_iter().rev() {
        body.remove_with_space(place);
    }
    if paragraphs.is_empty() {
        body.push(a("p").with(a("endParaRPr").with_attr("lang", language)));
    }
    for paragraph in paragraphs {
        body.push(paragraph);
    }
}
