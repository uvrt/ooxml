//! Owns: a supplied description written into a reading's Markdown (the supply protocol's
//! framing, round 71; its values are `ooxml_base::supply`'s), the one home every format's
//! reading frames descriptions with:
//! - after a block: a blank line, then the text line for line, as Markdown (its blank lines
//!   at the start and end dropped), each line indented as the block's are (a list item's
//!   continuation, a footnote's) or quoted (`> `; a blank line `>`);
//! - in a table cell, right after the marker: one space, then the text's lines (each
//!   trimmed, blank ones dropped) joined by `<br>`; `|` escaped as `\|` in a GFM cell, the
//!   text HTML-escaped in a cell of a table written as HTML.

//! - asked to write a cell's after the table ([`CellDescriptions`]): in the cell, right
//!   after the marker, a pointer `[^picture-N]` (`[^embedded-N]`; never a number, so never a
//!   Word note's label); after the table, a blank line, then the note's definition: its
//!   first line after `[^picture-N]: `, the others indented by 4 (blank ones empty), in the
//!   frame the table is in. Several follow the table in the order of their markers.
//!
//! Also owns the protocol driven over any reading that writes its Markdown a piece at a time
//! (`queue`: [`Supplied`] over [`Pieces`]).
//!
//! Must not: know a format, or change the text but by these rules.

use ooxml_base::supply::{CellDescriptions, Context, Described};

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
    /// After the (outermost) table that holds a cell's marker, in the frame the table is in
    /// (`Lines`): the cell's description's note definition, where it is written there
    /// ([`moves`]). Not a request: it takes the answer of the cell's.
    AfterTable(Lines),
}

impl Frame {
    /// The protocol's context of a description in this frame.
    #[must_use]
    pub fn context(&self) -> Context {
        match self {
            Frame::Block(_) => Context::Block,
            Frame::GfmCell | Frame::HtmlCell => Context::Cell,
            Frame::AfterTable(_) => Context::AfterTable,
        }
    }

    /// Whether it is a table cell's.
    #[must_use]
    pub fn in_cell(&self) -> bool {
        matches!(self, Frame::GfmCell | Frame::HtmlCell)
    }
}

/// The note label of `kind` `ordinal`'s description written after its table:
/// `picture-N`, `embedded-N`.
#[must_use]
pub fn label(kind: Described, ordinal: usize) -> String {
    format!("{}-{ordinal}", kind.name())
}

/// Whether a cell's description `text` is written after its table as `cells` says: always
/// ([`CellDescriptions::AfterTable`]), never ([`CellDescriptions::Inline`]), or
/// ([`CellDescriptions::Auto`]) where it has more than one line that is not blank, or a
/// line that starts a block: `|`, `#`, `>`, a list marker (`-`, `*`, `+`, `1.`, `1)`), a
/// code fence. Text with nothing but white space is never.
#[must_use]
pub fn moves(text: &str, cells: CellDescriptions) -> bool {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let Some(first) = lines.next() else {
        return false;
    };
    match cells {
        CellDescriptions::Inline => false,
        CellDescriptions::AfterTable => true,
        CellDescriptions::Auto => lines.next().is_some() || starts_block(first),
    }
}

/// Whether `line` (trimmed) starts a block other than a paragraph.
fn starts_block(line: &str) -> bool {
    let marker_ends = |rest: &str| rest.is_empty() || rest.starts_with([' ', '\t']);
    if line.starts_with(['|', '#', '>']) || line.starts_with("```") || line.starts_with("~~~") {
        return true;
    }
    if let Some(rest) = line.strip_prefix(['-', '*', '+']) {
        return marker_ends(rest);
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    (1..=9).contains(&digits)
        && line
            .get(digits..)
            .and_then(|rest| rest.strip_prefix(['.', ')']))
            .is_some_and(marker_ends)
}

/// `text`, `kind` `ordinal`'s description, as its note's definition after its table, in
/// the frame `how`: inserted at the table's end (it ends in a line end); empty where the
/// text has nothing but white space.
#[must_use]
pub fn definition(kind: Described, ordinal: usize, text: &str, how: &Lines) -> String {
    let Some(lines) = kept_lines(text) else {
        return String::new();
    };
    let mut note = Vec::with_capacity(lines.len());
    for (k, line) in lines.iter().enumerate() {
        note.push(match k {
            0 => format!("[^{}]: {line}", label(kind, ordinal)),
            _ if line.trim().is_empty() => String::new(),
            _ => format!("    {line}"),
        });
    }
    block_lines(note.iter().map(String::as_str), how)
}

/// `text`'s lines from its first to its last that is not blank; `None` where all are.
fn kept_lines(text: &str) -> Option<Vec<&str>> {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().position(|l| !l.trim().is_empty())?;
    let last = lines.iter().rposition(|l| !l.trim().is_empty())?;
    lines.get(first..=last).map(<[&str]>::to_vec)
}

/// `lines` as a block after another, written as `how` says.
fn block_lines<'a>(lines: impl Iterator<Item = &'a str>, how: &Lines) -> String {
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

/// `text` as written in `frame`: the text inserted at the end of the block (it ends in a
/// line end) or right after the marker; empty where the text has nothing but white space.
#[must_use]
pub fn framed(text: &str, frame: &Frame) -> String {
    let Some(lines) = kept_lines(text) else {
        return String::new();
    };
    match frame {
        Frame::Block(how) => block_lines(lines.into_iter(), how),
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
        // a cell's description after its table is written by `definition`
        Frame::AfterTable(_) => String::new(),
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

    #[test]
    fn a_cells_description_after_its_table_is_a_note_it_points_to() {
        let text = "\nA list:\n\n| a | b |\n|---|---|\n- one\n";
        assert_eq!(label(Described::Embedded, 3), "embedded-3");
        assert_eq!(
            definition(Described::Picture, 2, text, &Lines::Top),
            "\n[^picture-2]: A list:\n\n    | a | b |\n    |---|---|\n    - one\n"
        );
        assert_eq!(
            definition(Described::Picture, 2, "x\n\ny", &Lines::Quote),
            ">\n> [^picture-2]: x\n>\n>     y\n"
        );
        assert_eq!(definition(Described::Picture, 1, " \n", &Lines::Top), "");
        assert_eq!(framed("x", &Frame::AfterTable(Lines::Top)), "");
        assert_eq!(Frame::AfterTable(Lines::Top).context(), Context::AfterTable);
        assert!(Frame::GfmCell.in_cell() && !Frame::AfterTable(Lines::Top).in_cell());
    }

    #[test]
    fn auto_moves_what_a_cell_cannot_say() {
        let auto = |t: &str| moves(t, CellDescriptions::Auto);
        for blocky in [
            "two\nlines",
            "| a |",
            "# Title",
            "> quoted",
            "- item",
            "* item",
            "+ item",
            "12. item",
            "3) item",
            "```",
            "~~~ rust",
            "  - indented",
            "-",
        ] {
            assert!(auto(blocky), "{blocky:?}");
        }
        for inline in [
            "A chart of sales",
            "\n  one line  \n\n",
            "-5 degrees",
            "2024.5 kg",
            "1234567890. x",
            "#",
        ] {
            assert_eq!(auto(inline), inline == "#", "{inline:?}");
        }
        assert!(!auto(" \n\t") && !moves(" ", CellDescriptions::AfterTable));
        assert!(moves("one", CellDescriptions::AfterTable) && !moves("a\nb", CellDescriptions::Inline));
    }
}
