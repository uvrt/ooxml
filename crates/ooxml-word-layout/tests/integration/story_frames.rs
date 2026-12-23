//! A header's or footer's frames (`w:framePr`): which paragraphs stand in one, what is not laid
//! out and why, and a changed frame laid out again as whole. Where Word puts them is held by
//! `ooxml-oracle`'s `word_observed::story_frames`; here every character is 5 pt wide.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use super::relayout::verify;
use super::support::{anchor, engine, field, model, open_with, para, run, Mono, Part, Versions, W};
use ooxml_word_layout::facts::story_line_facts;
use ooxml_word_layout::geometry::LineSource;
use ooxml_word_layout::geometry::stories::{PageParts, StoryPage};
use ooxml_word_layout::paint::{paint_page, DocumentNames, GlyphSize, PaintContext};
use ooxml_word_layout::px::Px;
use ooxml_word_layout::story_layout::FrameLimit;
use ooxml_word_layout::DocumentLayout;

/// A4, 1 inch margins, the header and footer half an inch from the edge.
const SECTION: &str = r#"<w:sectPr><w:headerReference w:type="default" r:id="rIdH"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
/// Every position a frame states, back at its default: what cancels a style's frame.
const RESET: &str = r#"<w:framePr w:w="0" w:wrap="auto" w:vAnchor="margin" w:hAnchor="text" w:xAlign="left" w:y="0"/>"#;
const FRAME: &str = r#"<w:framePr w:wrap="around" w:vAnchor="text" w:hAnchor="margin" w:xAlign="right" w:y="1"/>"#;

fn settings(mode: u32) -> String {
    format!(
        r#"<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="{mode}"/></w:compat>"#
    )
}

fn parts(header: &str) -> Vec<Part<'static>> {
    let style = |id: &str, base: &str, ppr: &str| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{id}"/><w:basedOn w:val="{base}"/><w:pPr>{ppr}</w:pPr></w:style>"#
        )
    };
    let styles = [
        style("Framed", "Normal", FRAME),
        style("Child", "Framed", ""),
        style("Reset", "Child", RESET),
        style("Again", "Reset", FRAME),
        style("Low", "Normal", &FRAME.replace(r#"w:y="1""#, r#"w:y="2000""#)),
    ]
    .concat();
    vec![
        Part {
            id: "rIdH",
            kind: "header",
            name: "header1.xml",
            xml: format!("<w:hdr {W}>{header}</w:hdr>"),
        },
        Part {
            id: "rIdS",
            kind: "styles",
            name: "styles.xml",
            xml: format!(
                r#"<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="20"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>{styles}</w:styles>"#
            ),
        },
    ]
}

fn body(paragraphs: usize) -> String {
    let text = para("", &run("body text"));
    format!("{}{SECTION}", text.repeat(paragraphs))
}

/// A document of `header` laid out in `mode`, and its first page's stories.
fn laid(header: &str, mode: u32) -> (DocumentLayout, PageParts) {
    let mut model: Versions = model();
    let document = open_with(&mut model, &body(3), Some(&settings(mode)), &parts(header));
    let mut engine = engine();
    let layout = engine.lay_out(&mut model, &document);
    let parts = engine.page_parts(&mut model, &layout, 0);
    (layout, parts)
}

/// How many frames of its own width the header has on the page.
fn frames(parts: &PageParts) -> usize {
    parts.stories.iter().filter(|s| s.width.is_some()).count()
}

fn styled(style: &str) -> String {
    para(&format!(r#"<w:pStyle w:val="{style}"/>"#), &run("abcd"))
}

fn framed(ppr: &str, text: &str) -> String {
    para(ppr, &run(text))
}

fn limit(header: &str, mode: u32) -> Option<FrameLimit> {
    laid(header, mode).0.stories.frame_limits.values().next().copied()
}

fn left(story: &StoryPage) -> Px {
    story.walked.lines[0].left
}

#[test]
fn a_frame_is_read_from_the_resolved_properties() {
    let framed_with = |own: &str| para(&format!(r#"<w:pStyle w:val="Framed"/>{own}"#), &run("abcd"));
    let cases = [
        (styled("Framed"), 1),
        (styled("Child"), 1),
        (styled("Reset"), 0),
        (styled("Again"), 1),
        (framed_with(RESET), 0),
        // Its attributes are inherited one by one: what it does not state stays.
        (framed_with(r#"<w:framePr w:w="0" w:wrap="auto"/>"#), 1),
        (framed(r#"<w:framePr w:vAnchor="page" w:x="0"/>"#, "abcd"), 0),
        (framed(r#"<w:framePr w:vAnchor="text"/>"#, "abcd"), 1),
    ];
    for (paragraph, expected) in cases {
        for mode in [15, 14] {
            let (layout, parts) = laid(&format!("{paragraph}{}", para("", &run("text"))), mode);
            assert_eq!(frames(&parts), expected, "mode {mode}: {paragraph}");
            assert!(layout.stories.frame_limits.is_empty(), "mode {mode}: {paragraph}");
        }
    }
}

#[test]
fn a_frame_takes_the_width_of_its_text_and_adds_no_height() {
    let (layout, parts) = laid(&framed(FRAME, "abcd"), 15);
    let [frame] = parts.stories.as_slice() else {
        panic!("{} stories", parts.stories.len());
    };
    // Four characters of 5 pt, right against the margin at 523.3 pt.
    assert_eq!(frame.width, Some(Px::twips(400)));
    assert_eq!(
        left(frame),
        Px::int(Px::twips(11906 - 1440 - 400).round_half_up()).quantise()
    );
    let geometry = layout.page_geometry(0).unwrap();
    assert_eq!(geometry.frame.top, Px::twips(1440));
}

#[test]
fn text_goes_beside_a_frame_in_mode_15_and_under_it_below() {
    let long = "word ".repeat(30);
    let header = format!("{}{}", framed(FRAME, "abcd"), para("", &run(&long)));
    let ends = |mode| {
        let (_, parts) = laid(&header, mode);
        assert_eq!(parts.stories.len(), 2);
        let own = parts.stories.iter().find(|s| s.width.is_none()).unwrap();
        let measured = &own.flow.items[0].para().unwrap().measured.measured;
        (own.broken.len(), measured.lines[0].end)
    };
    let (beside, short) = ends(15);
    let (under, whole) = ends(14);
    assert_eq!((beside, under), (1, 0));
    assert!(short < whole, "{short} of {whole}");
}

#[test]
fn a_paragraph_is_a_fact_once_whether_framed_or_not() {
    let header = |ppr| {
        format!(
            "{}{}{}",
            para("", &run("first")),
            framed(ppr, "abcd"),
            para("", &run("last"))
        )
    };
    let anchors = |ppr| {
        let facts = story_line_facts(&laid(&header(ppr), 15).1);
        let mut found: Vec<_> = facts
            .iter()
            .map(|f| format!("{} {:?}", f.kind, f.line.anchor))
            .collect();
        found.sort();
        found
    };
    let framed = anchors(FRAME);
    assert_eq!(framed.len(), 3);
    assert_eq!(framed, anchors(""));
}

#[test]
fn what_is_not_laid_out_says_why() {
    let table = r#"<w:tbl><w:tblPr><w:tblW w:w="4000" w:type="dxa"/><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let text = para("", &run(&"word ".repeat(30)));
    let low = FRAME.replace(r#"w:y="1""#, r#"w:y="2000""#);
    // Wide on the left of an odd page's text and tall: beside it on one page in two.
    let turning = r#"<w:framePr w:w="600" w:h="500" w:hSpace="1" w:wrap="around" w:vAnchor="text" w:hAnchor="page" w:xAlign="inside" w:y="1"/>"#;
    let left = FRAME.replace("right", "left");
    let cases = [
        (format!("{}{text}", framed(&low, "abcd")), "reaches the body's text"),
        (
            format!("{}{table}{text}", framed(&left, "abcd")),
            "a table goes beside it",
        ),
        (
            format!("{}{text}", para(FRAME, &anchor("wrapNone", 0, 0, 200, 200))),
            "a floating drawing",
        ),
    ];
    for (header, why) in &cases {
        let found = limit(header, 15).unwrap_or_else(|| panic!("laid out: {header}"));
        assert!(found.why.contains(why), "{}: {header}", found.why);
        assert_eq!((found.block, found.declared), (0, true));
    }
    // Below mode 15 no table is moved, and no height is another's.
    assert_eq!(limit(&cases[1].0, 14), None);
    // In the margin on both sides, a frame takes no line's room.
    assert_eq!(limit(&format!("{}{text}", framed(turning, "a")), 15), None);
}

#[test]
fn a_frame_taller_on_one_side_is_not_laid_out() {
    // At the start of an odd page's lines it takes room from the indented text; at their end,
    // on an even page, more words go over.
    let turning = r#"<w:framePr w:w="3000" w:h="700" w:wrap="around" w:vAnchor="text" w:hAnchor="margin" w:xAlign="inside" w:y="1"/>"#;
    let text = para(r#"<w:ind w:left="3000"/>"#, &run(&"word ".repeat(24)));
    let header = format!("{}{text}", framed(turning, "abcd"));
    let found = limit(&header, 15).unwrap();
    assert!(found.why.contains("every other page"), "{}", found.why);
    assert_eq!(limit(&header, 14), None);
}

#[test]
fn a_frame_only_a_style_states_is_laid_out_as_a_paragraph_where_it_has_a_limit() {
    let header = format!("{}{}", styled("Low"), para("", &run("text")));
    let (layout, parts) = laid(&header, 15);
    let found = layout.stories.frame_limits.values().next().unwrap();
    assert!(!found.declared);
    let [own] = parts.stories.as_slice() else {
        panic!("{} stories", parts.stories.len());
    };
    assert_eq!((own.width, own.flow.items.len()), (None, 2));
}

/// A table in a header beside or below a frame, its lines read from the row that draws
/// them: `PAGE` in its second row says each page's own number.
#[test]
fn a_page_field_in_a_table_by_a_frame_says_its_page() {
    let row = |content: &str| format!("<w:tr><w:tc><w:tcPr/>{}</w:tc></w:tr>", para("", content));
    let table = |width: i64| {
        format!(
            r#"<w:tbl><w:tblPr><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid><w:gridCol w:w="{width}"/></w:tblGrid>{}{}</w:tbl>"#,
            row(&run("first")),
            row(&field("PAGE", "9"))
        )
    };
    let framed_at_right = framed(FRAME, "abcd");
    for (width, below) in [(4000, false), (9000, true)] {
        let header = format!("{framed_at_right}{}{}", table(width), para("", &run("last")));
        let mut model: Versions = model();
        let document = open_with(&mut model, &body(200), Some(&settings(15)), &parts(&header));
        let mut engine = engine();
        let layout = engine.lay_out(&mut model, &document);
        assert!(layout.stories.frame_limits.is_empty());
        assert!(layout.page_count() > 2);
        for page in 0..layout.page_count() {
            let stories = engine.page_parts(&mut model, &layout, page);
            let own = stories.stories.iter().find(|s| s.width.is_none()).unwrap();
            let frame = stories.stories.iter().find(|s| s.width.is_some()).unwrap();
            let rows: Vec<_> = own
                .walked
                .lines
                .iter()
                .filter_map(|l| match l.source {
                    LineSource::Cell { row, .. } => Some(own.walked.rows[row as usize].1.row),
                    _ => None,
                })
                .collect();
            assert_eq!(rows, [0, 1]);
            let moved = own.walked.rows[0].1.top > frame.walked.lines[0].top;
            assert_eq!(moved, below, "{width} twips wide");
            let cx = PaintContext {
                faces: &Mono,
                names: &DocumentNames,
                glyph_size: GlyphSize::Device,
            };
            let paint = paint_page(&layout, &mut model, page, &stories, &cx).unwrap();
            let texts: Vec<String> = paint
                .lines
                .iter()
                .filter(|l| l.story.is_some())
                .map(|l| l.spans.iter().flat_map(|s| &s.chars).collect())
                .collect();
            assert!(texts.contains(&(page + 1).to_string()), "page {page}: {texts:?}");
        }
    }
}

#[test]
fn a_changed_frame_is_laid_out_again_as_whole() {
    let long = para("", &run(&"word ".repeat(40)));
    let header = |ppr: &str, text: &str| format!("{}{long}", framed(ppr, text));
    let left = FRAME.replace("right", "left");
    let settings = settings(15);
    let mut kept_model = model();
    let mut kept = engine();
    let body = body(120);
    let first = open_with(&mut kept_model, &body, Some(&settings), &parts(&header(FRAME, "ab")));
    let mut previous = kept.lay_out(&mut kept_model, &first);
    let low = FRAME.replace(r#"w:y="1""#, r#"w:y="2000""#);
    for (ppr, text) in [
        (FRAME, "ab and more words"),
        (left.as_str(), "ab"),
        (low.as_str(), "ab"),
        ("", "ab"),
        (FRAME, "ab"),
    ] {
        let parts = parts(&header(ppr, text));
        let document = open_with(&mut kept_model, &body, Some(&settings), &parts);
        let relaid = kept.relayout(&mut kept_model, &document, &previous);
        verify(
            &format!("{text} {ppr}"),
            (&mut kept, &mut kept_model),
            (&relaid, &previous),
            (&body, Some(&settings), &parts),
        );
        previous = relaid;
    }
}
