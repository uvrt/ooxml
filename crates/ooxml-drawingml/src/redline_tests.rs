//! marked_body, struck_body and inserted_body on made-up bodies.

use super::{inserted_body, marked_body, same_text, struck_body};
use ooxml_xml::Limits;
use std::sync::Arc;

const HEAD: &str = r#"<p:txBody xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><a:bodyPr/><a:lstStyle/>"#;
const TAIL: &str = "</p:txBody>";
const DEL: &str = r#"<a:solidFill><a:srgbClr val="C00000"/></a:solidFill>"#;
const INS: &str = r#"<a:solidFill><a:srgbClr val="00B050"/></a:solidFill>"#;

fn body(paragraphs: &str) -> Arc<ooxml_xml::Element> {
    let xml = format!("{HEAD}{paragraphs}{TAIL}");
    let tree = ooxml_xml::parse(xml.as_bytes(), &Limits::default()).unwrap_or_else(|e| panic!("{e}"));
    Arc::clone(tree.root())
}

fn written(element: ooxml_xml::Element) -> String {
    let out = ooxml_xml::Tree::from_root(Arc::new(element)).write();
    let out = String::from_utf8(out).unwrap_or_default();
    let out = out.split_once("?>\n").map_or(out.clone(), |(_, rest)| rest.to_owned());
    out.strip_prefix(HEAD)
        .and_then(|rest| rest.strip_suffix(TAIL))
        .map_or(out.clone(), str::to_owned)
}

fn marked(old: &str, new: &str) -> String {
    written(marked_body(&body(old), &body(new)))
}

#[test]
fn unchanged_text_is_the_new_version() {
    let old = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Revenue grew</a:t></a:r></a:p>"#;
    let new = r#"<a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" i="1"/><a:t>Revenue grew</a:t></a:r></a:p>"#;
    assert_eq!(marked(old, new), new);
}

#[test]
fn deleted_words_take_the_old_runs_and_inserted_the_new() {
    let old = r#"<a:p><a:r><a:rPr lang="en-US" sz="1800"/><a:t>Revenue grew fast</a:t></a:r></a:p>"#;
    let new = r#"<a:p><a:r><a:rPr lang="en-US" sz="2000" i="1"/><a:t>Revenue fell fast</a:t></a:r><a:endParaRPr lang="en-US"/></a:p>"#;
    let want = format!(
        concat!(
            r#"<a:p><a:r><a:rPr lang="en-US" sz="2000" i="1"/><a:t>Revenue </a:t></a:r>"#,
            r#"<a:r><a:rPr lang="en-US" sz="1800" strike="sngStrike">{del}</a:rPr><a:t>grew</a:t></a:r>"#,
            r#"<a:r><a:rPr lang="en-US" sz="2000" i="1" b="1">{ins}</a:rPr><a:t>fell</a:t></a:r>"#,
            r#"<a:r><a:rPr lang="en-US" sz="2000" i="1"/><a:t> fast</a:t></a:r>"#,
            r#"<a:endParaRPr lang="en-US"/></a:p>"#
        ),
        del = DEL,
        ins = INS
    );
    assert_eq!(marked(old, new), want);
}

#[test]
fn run_properties_stay_in_schema_order_and_faces_untouched() {
    let props = r#"<a:ln w="9525"/><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:effectLst/><a:latin typeface="Aptos"/><a:ea typeface="Yu Gothic"/><a:cs typeface="Arial"/>"#;
    let old = format!(r#"<a:p><a:r><a:rPr sz="1400">{props}</a:rPr><a:t>Old</a:t></a:r></a:p>"#);
    let new = format!(r#"<a:p><a:r><a:rPr sz="1400">{props}</a:rPr><a:t>New</a:t></a:r></a:p>"#);
    let got = marked(&old, &new);
    let deleted = props.replace(r#"<a:solidFill><a:schemeClr val="tx1"/></a:solidFill>"#, DEL);
    let inserted = props.replace(r#"<a:solidFill><a:schemeClr val="tx1"/></a:solidFill>"#, INS);
    assert_eq!(
        got,
        format!(
            r#"<a:p><a:r><a:rPr sz="1400" strike="sngStrike">{deleted}</a:rPr><a:t>Old</a:t></a:r><a:r><a:rPr sz="1400" b="1">{inserted}</a:rPr><a:t>New</a:t></a:r></a:p>"#
        )
    );
}

#[test]
fn deleted_runs_lose_links_and_relationship_references() {
    let old = r#"<a:p><a:r><a:rPr><a:hlinkClick r:id="rId4"/><a:hlinkMouseOver r:id="rId5"/></a:rPr><a:t>site</a:t></a:r></a:p>"#;
    let new = r#"<a:p><a:r><a:rPr><a:hlinkClick r:id="rId7"/></a:rPr><a:t>page</a:t></a:r></a:p>"#;
    let got = marked(old, new);
    assert_eq!(
        got,
        format!(
            r#"<a:p><a:r><a:rPr strike="sngStrike">{DEL}</a:rPr><a:t>site</a:t></a:r><a:r><a:rPr b="1">{INS}<a:hlinkClick r:id="rId7"/></a:rPr><a:t>page</a:t></a:r></a:p>"#
        )
    );
    // a link compares by its shown text: the same words, another address, are kept
    let moved = r#"<a:p><a:r><a:rPr><a:hlinkClick r:id="rId9"/></a:rPr><a:t>site</a:t></a:r></a:p>"#;
    assert_eq!(marked(old, moved), moved);
}

#[test]
fn slide_numbers_and_dates_are_always_equal_other_fields_by_text() {
    let field = |kind: &str, shown: &str| {
        format!(r#"<a:fld id="{{B1}}" type="{kind}"><a:rPr lang="en-US"/><a:t>{shown}</a:t></a:fld>"#)
    };
    let old = format!("<a:p>{}</a:p>", field("slidenum", "3"));
    let new = format!("<a:p>{}</a:p>", field("slidenum", "7"));
    assert_eq!(marked(&old, &new), new);
    let old = format!("<a:p>{}</a:p>", field("datetime1", "1/2/2026"));
    let new = format!("<a:p>{}</a:p>", field("datetime1", "3/4/2026"));
    assert_eq!(marked(&old, &new), new);
    let old = format!("<a:p>{}</a:p>", field("footer", "Draft"));
    let new = format!("<a:p>{}</a:p>", field("footer", "Final"));
    assert_eq!(
        marked(&old, &new),
        format!(
            r#"<a:p><a:r><a:rPr lang="en-US" strike="sngStrike">{DEL}</a:rPr><a:t>Draft</a:t></a:r><a:fld id="{{B1}}" type="footer"><a:rPr lang="en-US" b="1">{INS}</a:rPr><a:t>Final</a:t></a:fld></a:p>"#
        )
    );
}

#[test]
fn paragraphs_pair_by_text_extra_ones_struck_or_inserted() {
    let old = r#"<a:p><a:r><a:t>Alpha</a:t></a:r></a:p><a:p><a:r><a:t>Beta</a:t></a:r></a:p>"#;
    let new = r#"<a:p><a:r><a:t>Alpha</a:t></a:r></a:p><a:p><a:r><a:t>Gamma</a:t></a:r></a:p><a:p><a:r><a:t>Delta</a:t></a:r></a:p>"#;
    assert_eq!(
        marked(old, new),
        format!(
            concat!(
                "<a:p><a:r><a:t>Alpha</a:t></a:r></a:p>",
                r#"<a:p><a:r><a:rPr strike="sngStrike">{del}</a:rPr><a:t>Beta</a:t></a:r>"#,
                r#"<a:r><a:rPr b="1">{ins}</a:rPr><a:t>Gamma</a:t></a:r></a:p>"#,
                r#"<a:p><a:r><a:rPr b="1">{ins}</a:rPr><a:t>Delta</a:t></a:r></a:p>"#
            ),
            del = DEL,
            ins = INS
        )
    );
}

#[test]
fn an_emptied_placeholder_shows_its_old_text_struck() {
    let old = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Title</a:t></a:r></a:p>"#;
    let new = r#"<a:p><a:endParaRPr lang="en-US"/></a:p>"#;
    assert_eq!(
        marked(old, new),
        format!(
            r#"<a:p><a:r><a:rPr lang="en-US" strike="sngStrike">{DEL}</a:rPr><a:t>Title</a:t></a:r><a:endParaRPr lang="en-US"/></a:p>"#
        )
    );
    // and the other way: text put into an empty one is inserted
    assert_eq!(
        marked(new, old),
        format!(r#"<a:p><a:r><a:rPr lang="en-US" b="1">{INS}</a:rPr><a:t>Title</a:t></a:r></a:p>"#)
    );
}

#[test]
fn cjk_is_marked_by_character() {
    let old = r#"<a:p><a:r><a:rPr lang="ja-JP"/><a:t>売上高は増加</a:t></a:r></a:p>"#;
    let new = r#"<a:p><a:r><a:rPr lang="ja-JP"/><a:t>売上高は減少</a:t></a:r></a:p>"#;
    assert_eq!(
        marked(old, new),
        format!(
            r#"<a:p><a:r><a:rPr lang="ja-JP"/><a:t>売上高は</a:t></a:r><a:r><a:rPr lang="ja-JP" strike="sngStrike">{DEL}</a:rPr><a:t>増加</a:t></a:r><a:r><a:rPr lang="ja-JP" b="1">{INS}</a:rPr><a:t>減少</a:t></a:r></a:p>"#
        )
    );
}

#[test]
fn line_breaks_are_kept_whole() {
    let old = r#"<a:p><a:r><a:t>One</a:t></a:r><a:br><a:rPr sz="1200"/></a:br><a:r><a:t>Two</a:t></a:r></a:p>"#;
    let new = r#"<a:p><a:r><a:t>One</a:t></a:r><a:br><a:rPr sz="1200"/></a:br><a:r><a:t>Three</a:t></a:r></a:p>"#;
    assert_eq!(
        marked(old, new),
        format!(
            r#"<a:p><a:r><a:t>One</a:t></a:r><a:br><a:rPr sz="1200"/></a:br><a:r><a:rPr strike="sngStrike">{DEL}</a:rPr><a:t>Two</a:t></a:r><a:r><a:rPr b="1">{INS}</a:rPr><a:t>Three</a:t></a:r></a:p>"#
        )
    );
}

#[test]
fn whole_bodies_struck_or_inserted() {
    let paragraphs = r#"<a:p><a:pPr lvl="1"/><a:r><a:rPr><a:hlinkClick r:id="rId2"/></a:rPr><a:t>Gone</a:t></a:r><a:endParaRPr/></a:p>"#;
    assert_eq!(
        written(struck_body(&body(paragraphs))),
        format!(
            r#"<a:p><a:pPr lvl="1"/><a:r><a:rPr strike="sngStrike">{DEL}</a:rPr><a:t>Gone</a:t></a:r><a:endParaRPr/></a:p>"#
        )
    );
    assert_eq!(
        written(inserted_body(&body(paragraphs))),
        format!(
            r#"<a:p><a:pPr lvl="1"/><a:r><a:rPr b="1">{INS}<a:hlinkClick r:id="rId2"/></a:rPr><a:t>Gone</a:t></a:r><a:endParaRPr/></a:p>"#
        )
    );
}

#[test]
fn same_text_compares_as_the_marking_does() {
    let a = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Plan</a:t></a:r></a:p>"#;
    let bold = r#"<a:p><a:r><a:rPr lang="en-US" b="1"/><a:t>Plan</a:t></a:r></a:p>"#;
    let other = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Plans</a:t></a:r></a:p>"#;
    let field = |n: &str| {
        format!(
            r#"<a:p><a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="slidenum"><a:t>{n}</a:t></a:fld></a:p>"#
        )
    };
    assert!(same_text(&body(a), &body(bold)));
    assert!(!same_text(&body(a), &body(other)));
    assert!(same_text(&body(&field("3")), &body(&field("7"))));
}
