//! Markdown written block by block ([`BlockWriter`]) on made-up blocks: the same text as
//! [`render`] writes of them together, each piece final once given.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_word_model::markdown::model::{Block, Inline};
use ooxml_word_model::markdown::render::{render, BlockWriter};

fn paragraph(text: &str) -> Block {
    Block::Paragraph(vec![Inline::text(text)])
}

fn comment(text: &str) -> Block {
    Block::Comment(text.to_owned())
}

/// A comment above its block, comments in a row, a comment above an empty paragraph, a
/// comment before a footnote, a quote holding blank lines, and a comment last.
fn mixed() -> Vec<Block> {
    vec![
        comment("p1"),
        paragraph("Alpha"),
        comment("t1"),
        comment("p2"),
        Block::Paragraph(Vec::new()),
        comment("p3 empty"),
        Block::Quote(vec![paragraph("One"), paragraph("Two")]),
        comment("fn"),
        Block::Footnote("1".to_owned(), vec![paragraph("Note"), paragraph("More")]),
        comment("end"),
    ]
}

const MIXED: &str = "<!-- p1 -->\nAlpha\n\n<!-- t1 -->\n\n<!-- p2 -->\n<!-- p3 empty -->\n> One\n>\n> Two\n\n\
<!-- fn -->\n\n[^1]: Note\n\n    More\n\n<!-- end -->\n";

#[test]
fn blocks_render_with_comments_above_their_blocks() {
    assert_eq!(render(&mixed()), MIXED);
}

#[test]
fn blocks_written_one_by_one_are_the_text_render_writes() {
    let blocks = mixed();
    let mut writer = BlockWriter::default();
    let mut written = String::new();
    for block in &blocks {
        written.push_str(&writer.push(block));
        // what is written is final: the whole text starts with it
        assert!(MIXED.starts_with(&written), "{written:?}");
    }
    written.push_str(&writer.finish());
    assert_eq!(written, MIXED);
}

#[test]
fn trailing_blank_lines_wait_for_text_and_the_end_drops_them() {
    let mut writer = BlockWriter::default();
    assert_eq!(writer.push(&paragraph("Alpha")), "Alpha\n");
    assert_eq!(writer.push(&paragraph("Beta")), "\nBeta\n");
    assert_eq!(writer.push(&Block::Paragraph(Vec::new())), "");
    assert_eq!(writer.finish(), "");
}

#[test]
fn nothing_written_is_one_newline() {
    assert_eq!(render(&[]), "\n");
    assert_eq!(render(&[Block::Paragraph(Vec::new())]), "\n");
    assert_eq!(BlockWriter::default().finish(), "\n");
}
