//! Where a value stands in a run, through white space, line breaks and capitals.

use super::super::tests::images;
use super::super::{read, Design, Made};
use super::*;
use crate::svg_picture::parse_svg;

/// `inner` read with each `{{v}}` the value `value`.
fn with(inner: &str, value: &str) -> Result<Design, SvgError> {
    let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 400 200'>{inner}</svg>");
    let put = |text: &str| {
        let (before, after) = text.split_once("{{v}}")?;
        let start = before.chars().count();
        let at = start..start + value.chars().count();
        let text = format!("{before}{value}{after}");
        Some(Filled {
            text,
            values: vec![Span { at, id: 7 }],
        })
    };
    let area = (0.0, 0.0, 400.0, 200.0);
    let mut sized = |blocks: &[super::super::TextBlock]| Some(super::super::flow::tests::sized(blocks));
    read(
        parse_svg(svg.as_bytes())?.root(),
        area,
        super::super::Given {
            theme: &|_| None,
            images: &images,
            values: &put,
            objects: super::super::Objects::NONE,
            looks: &|_, _| Ok(None),
        },
        &mut sized,
    )
}

/// Each run's text and the parts of it that are values.
fn runs(inner: &str, value: &str) -> Vec<(String, Vec<String>)> {
    let design = with(inner, value).unwrap();
    let Made::Text(block) = &design.items[0].made else {
        panic!("{:?}", design.items);
    };
    let part = |run: &Run, span: &Span| run.text.chars().skip(span.at.start).take(span.at.len()).collect();
    let one = |run: &Run| {
        (
            run.text.clone(),
            run.values.iter().map(|span| part(run, span)).collect(),
        )
    };
    block.lines.iter().flatten().map(one).collect()
}

#[track_caller]
fn is(inner: &str, value: &str, want: &[(&str, &[&str])]) {
    let want: Vec<(String, Vec<String>)> = want
        .iter()
        .map(|(text, values)| ((*text).to_owned(), values.iter().map(|v| (*v).to_owned()).collect()))
        .collect();
    assert_eq!(runs(inner, value), want);
}

#[test]
fn a_value_keeps_its_place() {
    is("<text>a  {{v}}  b</text>", "x  y", &[("a x y b", &["x y"])]);
    is("<text>a {{v}} </text>", " x ", &[("a x", &["x"])]);
    is("<text>{{v}} b</text>", "<b>&amp;", &[("<b>&amp; b", &["<b>&amp;"])]);
    is(
        "<text style='white-space:pre'>a  {{v}}</text>",
        "x\ny",
        &[("a  x", &["x"]), ("y", &["y"])],
    );
    is(
        "<text text-transform='uppercase'>ß {{v}}!</text>",
        "ß",
        &[("SS SS!", &["SS"])],
    );
    is(
        "<text text-transform='lowercase'>İ {{v}}!</text>",
        "İB",
        &[("i̇ i̇b!", &["i̇b"])],
    );
    is(
        "<text text-transform='capitalize'>ßa {{v}} c</text>",
        "ßa b",
        &[("SSa SSa B C", &["SSa B"])],
    );
}

#[test]
fn a_text_of_white_space_makes_nothing_and_says_so() {
    let design = with("<rect width='9' height='9'/><text id='t'>{{v}}</text>", " \n").unwrap();
    assert_eq!(design.items.len(), 1);
    assert!(design.notes.iter().any(|n| n.what.contains("white space only")));
}

#[test]
fn only_what_is_read_refuses_one() {
    let refused = |inner: &str| with(inner, "9").unwrap_err().0;
    assert!(refused("<rect width='{{v}}' height='9'/>").starts_with("a reference in the width of a rect"));
    assert!(refused("<style>rect{opacity:{{v}}}</style><rect width='9' height='9'/>").contains("a style element"));
    assert!(with("<rect id='{{v}}' data-a='{{v}}' width='9' height='9'/>", "9").is_ok());
}
