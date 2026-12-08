//! The outline's dialect (pptx-agent's `MarkdownIt("commonmark").enable(["table",
//! "strikethrough"])`): docx-agent's without the footnote plugin.

use ooxml_markdown::{parse, parse_outline, Kind, Token};

fn kinds(tokens: &[Token]) -> Vec<Kind> {
    tokens
        .iter()
        .flat_map(|t| std::iter::once(t.kind).chain(t.children.iter().flatten().map(|c| c.kind)))
        .collect()
}

#[test]
fn an_outline_reads_footnotes_as_text() {
    let text = "Revenue[^1] and ^[inline]\n\n[^1]: The note\n";
    // as markdown-it-py reads it: two paragraphs of text
    let paragraph = [Kind::ParagraphOpen, Kind::Inline, Kind::Text, Kind::ParagraphClose];
    assert_eq!(kinds(&parse_outline(text)), [paragraph, paragraph].concat());
    let (document, _) = parse(text);
    assert!(kinds(&document).contains(&Kind::FootnoteRef));
}

#[test]
fn an_outline_reads_tables_and_strikethrough_as_a_document_does() {
    let text = "# T\n\n| a | ~~b~~ |\n| - | - |\n| 1 | 2 |\n";
    assert_eq!(parse_outline(text), parse(text).0);
}
