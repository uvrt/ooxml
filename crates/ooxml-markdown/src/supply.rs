//! Owns: a supplied description written into a reading's Markdown (the supply protocol's
//! framing, round 71; its values are `ooxml_base::supply`'s), the one home every format's
//! reading frames descriptions with:
//! - after a block: a blank line, then the text line for line, as Markdown (its blank lines
//!   at the start and end dropped), each line indented as the block's are (a list item's
//!   continuation, a footnote's) or quoted (`> `; a blank line `>`);
//! - in a table cell, right after the marker: one space, then the text's lines (each
//!   trimmed, blank ones dropped) joined by `<br>`; `|` escaped as `\|` in a GFM cell, the
//!   text HTML-escaped in a cell of a table written as HTML.
//!
//! Also owns the protocol driven over any reading that writes its Markdown a piece at a time
//! (`queue`: [`Supplied`] over [`Pieces`]).
//!
//! Must not: know a format, or change the text but by these rules.

use ooxml_base::supply::Context;

mod queue;
pub use queue::{Pieces, Slot, Supplied};

/// How a block's lines are written, so that a description after it stays in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lines {
    /// At the top: as they are.
    Top,
    /// Indented by this many spaces (a list item's continuation, a footnote's).
    Indent(usize),
    /// In a block quote.
    Quote,
}

/// Where a description goes: after a block, or in a table cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// After the block, its lines written as `Lines` says.
    Block(Lines),
    /// In a cell of a GFM table.
    GfmCell,
    /// In a cell of a table written as HTML.
    HtmlCell,
}

impl Frame {
    /// The protocol's context of a description in this frame.
    #[must_use]
    pub fn context(&self) -> Context {
        match self {
            Frame::Block(_) => Context::Block,
            Frame::GfmCell | Frame::HtmlCell => Context::Cell,
        }
    }
}

/// `text` as written in `frame`: the text inserted at the end of the block (it ends in a
/// line end) or right after the marker; empty where the text has nothing but white space.
#[must_use]
pub fn framed(text: &str, frame: &Frame) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().position(|l| !l.trim().is_empty());
    let last = lines.iter().rposition(|l| !l.trim().is_empty());
    let (Some(first), Some(last)) = (first, last) else {
        return String::new();
    };
    let lines = lines.get(first..=last).unwrap_or_default();
    match frame {
        Frame::Block(how) => {
            let mut out = String::from(if *how == Lines::Quote { ">\n" } else { "\n" });
            for line in lines {
                let blank = line.trim().is_empty();
                match how {
                    Lines::Top => out.push_str(line),
                    Lines::Indent(_) if blank => {}
                    Lines::Indent(pad) => {
                        out.push_str(&" ".repeat(*pad));
                        out.push_str(line);
                    }
                    Lines::Quote if blank => out.push('>'),
                    Lines::Quote => {
                        out.push_str("> ");
                        out.push_str(line);
                    }
                }
                out.push('\n');
            }
            out
        }
        Frame::GfmCell | Frame::HtmlCell => {
            let html = *frame == Frame::HtmlCell;
            let cell: Vec<String> = lines
                .iter()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .map(|l| {
                    if html {
                        ooxml_xml::escape::html(l)
                    } else {
                        l.replace('|', "\\|")
                    }
                })
                .collect();
            format!(" {}", cell.join("<br>"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_keep_their_lines_cells_join_them() {
        let text = "\n\nA *chart*\n\n  - of sales\n\n";
        assert_eq!(framed(text, &Frame::Block(Lines::Top)), "\nA *chart*\n\n  - of sales\n");
        assert_eq!(
            framed(text, &Frame::Block(Lines::Indent(3))),
            "\n   A *chart*\n\n     - of sales\n"
        );
        assert_eq!(
            framed(text, &Frame::Block(Lines::Quote)),
            ">\n> A *chart*\n>\n>   - of sales\n"
        );
        assert_eq!(framed("a | b\r\nc", &Frame::GfmCell), " a \\| b<br>c");
        assert_eq!(
            framed("<b>&'x'\n\ny", &Frame::HtmlCell),
            " &lt;b&gt;&amp;&#x27;x&#x27;<br>y"
        );
        assert_eq!(framed(" \n\t", &Frame::Block(Lines::Top)), "");
        assert_eq!(framed("", &Frame::GfmCell), "");
        assert_eq!(Frame::HtmlCell.context(), Context::Cell);
    }
}
