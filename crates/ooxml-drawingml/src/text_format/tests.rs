#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use super::*;
use ooxml_xml::{parse, Limits};

const HEAD: &str = r#"<p:txBody xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#;

fn body(inner: &str) -> Owned {
    let xml = format!("{HEAD}{inner}</p:txBody>");
    let tree = parse(xml.as_bytes(), &Limits::default()).unwrap();
    Owned::open(tree.root())
}

fn written(owned: Owned) -> String {
    let text = String::from_utf8(owned.close().write()).unwrap();
    let start = text.find('>').unwrap() + 1;
    text[start..text.len() - "</p:txBody>".len()].to_owned()
}

fn each_run(body: &mut Owned, format: &RunFormat) {
    for p in paragraph_places(body) {
        let paragraph = body.at(p).unwrap();
        for r in run_places(paragraph) {
            format_run(paragraph.at(r).unwrap(), format);
        }
    }
}

#[test]
fn a_run_is_formatted_in_its_keys_order_its_rpr_before_its_text() {
    let mut b = body(
        r#"<a:bodyPr/><a:p><a:r><a:t>One</a:t></a:r><a:br/><a:fld id="x" type="slidenum"><a:t>2</a:t></a:fld></a:p>"#,
    );
    let format = RunFormat {
        bold: Some(true),
        italic: Some(false),
        underline: Some(true),
        strike: Some(true),
        size: Some(20.5),
        spacing: Some(-1.25),
        font: Some("Arial".into()),
        symbol: None,
        colour: None,
        hyperlink: None,
    };
    each_run(&mut b, &format);
    assert_eq!(
        written(b),
        r#"<a:bodyPr/><a:p><a:r><a:rPr b="1" i="0" u="sng" strike="sngStrike" sz="2050" spc="-125"><a:latin typeface="Arial"/></a:rPr><a:t>One</a:t></a:r><a:br/><a:fld id="x" type="slidenum"><a:rPr b="1" i="0" u="sng" strike="sngStrike" sz="2050" spc="-125"><a:latin typeface="Arial"/></a:rPr><a:t>2</a:t></a:fld></a:p>"#
    );
}

#[test]
fn a_symbol_face_replaces_the_runs_after_its_other_faces() {
    let mut b = body(
        r#"<a:bodyPr/><a:p><a:r><a:rPr lang="en-US"><a:latin typeface="Arial"/><a:sym typeface="Symbol" pitchFamily="18"/><a:hlinkClick r:id="rId2" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></a:rPr><a:t>x</a:t></a:r></a:p>"#,
    );
    let symbol = |typeface: &str, symbol_charset| RunFormat {
        symbol: Some(SymbolFace {
            typeface: typeface.into(),
            symbol_charset,
        }),
        ..RunFormat::default()
    };
    each_run(&mut b, &symbol("Wingdings 2", true));
    let out = written(b.clone());
    assert!(
        out.contains(r#"<a:latin typeface="Arial"/><a:sym typeface="Wingdings 2" charset="2"/><a:hlinkClick"#),
        "{out}"
    );
    each_run(&mut b, &symbol("Segoe Fluent Icons", false));
    assert!(written(b).contains(r#"<a:sym typeface="Segoe Fluent Icons"/>"#));
}

#[test]
fn a_runs_characters_are_replaced_one_for_one_and_an_unchanged_run_is_left() {
    let mut b = body(r#"<a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>J &amp; x</a:t></a:r></a:p>"#);
    let p = paragraph_places(&b)[0];
    let paragraph = b.at(p).unwrap();
    let r = run_places(paragraph)[0];
    let run = paragraph.at(r).unwrap();
    let alias = |ch: char| (ch == 'J').then_some('\u{f04a}');
    assert!(map_run_text(run, alias));
    assert!(!map_run_text(run, alias));
    assert_eq!(
        written(b),
        "<a:bodyPr/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>\u{f04a} &amp; x</a:t></a:r></a:p>"
    );
}

#[test]
fn a_colour_replaces_the_runs_fill_before_its_face() {
    let mut b = body(
        r#"<a:bodyPr/><a:p><a:r><a:rPr lang="en-US"><a:gradFill/><a:latin typeface="Arial"/></a:rPr><a:t>One</a:t></a:r></a:p>"#,
    );
    let colour = ooxml_colour::spec::parse("Accent 1 lumMod=75% inv", ooxml_colour::spec::DECK_SCHEMES).ok();
    let format = RunFormat {
        colour,
        ..RunFormat::default()
    };
    each_run(&mut b, &format);
    assert_eq!(
        written(b),
        r#"<a:bodyPr/><a:p><a:r><a:rPr lang="en-US"><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="75000"/><a:inv/></a:schemeClr></a:solidFill><a:latin typeface="Arial"/></a:rPr><a:t>One</a:t></a:r></a:p>"#
    );
}

#[test]
fn an_existing_attribute_keeps_its_place_and_a_face_goes_before_a_link() {
    let mut b = body(
        r#"<a:p><a:r><a:rPr lang="en-US" sz="1800" dirty="0"><a:hlinkClick r:id="rId2" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></a:rPr><a:t>x</a:t></a:r></a:p>"#,
    );
    each_run(
        &mut b,
        &RunFormat {
            size: Some(12.0),
            font: Some("+mn-lt".into()),
            ..RunFormat::default()
        },
    );
    let out = written(b);
    assert!(
        out.starts_with(
            r#"<a:p><a:r><a:rPr lang="en-US" sz="1200" dirty="0"><a:latin typeface="+mn-lt"/><a:hlinkClick"#
        ),
        "{out}"
    );
}

#[test]
fn clearing_sizes_takes_out_every_size_a_body_sets() {
    let mut b = body(
        r#"<a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="2000" b="1"/></a:lvl1pPr></a:lstStyle><a:p><a:pPr><a:defRPr sz="2800"/></a:pPr><a:r><a:rPr sz="2600"/><a:t>x</a:t></a:r><a:endParaRPr sz="2600"/></a:p>"#,
    );
    clear_body_sizes(&mut b);
    assert_eq!(
        written(b),
        r#"<a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr b="1"/></a:lvl1pPr></a:lstStyle><a:p><a:pPr><a:defRPr/></a:pPr><a:r><a:rPr/><a:t>x</a:t></a:r><a:endParaRPr/></a:p>"#
    );
}

#[test]
fn a_paragraph_takes_its_properties_in_schema_order() {
    let mut b = body(
        r#"<a:p><a:pPr><a:buFont typeface="Arial"/><a:buChar char="-"/><a:defRPr/></a:pPr><a:r><a:t>x</a:t></a:r></a:p>"#,
    );
    let paragraph = b.at(0).unwrap();
    format_paragraph(
        paragraph,
        &ParagraphFormat {
            align: Some("ctr"),
            level: Some(1),
            space_before: Some(6.0),
            space_after: Some(0.0),
            line_spacing: Some(1.2),
            bullet: Some(BulletFormat::Char { hanging: Some(285_750) }),
        },
    );
    assert_eq!(
        written(b),
        r#"<a:p><a:pPr algn="ctr" lvl="1" marL="285750" indent="-285750"><a:lnSpc><a:spcPct val="120000"/></a:lnSpc><a:spcBef><a:spcPts val="600"/></a:spcBef><a:spcAft><a:spcPts val="0"/></a:spcAft><a:buFont typeface="Arial"/><a:buChar char="•"/><a:defRPr/></a:pPr><a:r><a:t>x</a:t></a:r></a:p>"#
    );
}

#[test]
fn level_0_makes_no_properties_and_a_bullet_can_be_none_or_a_number() {
    let mut b = body(r#"<a:p><a:r><a:t>x</a:t></a:r></a:p><a:p><a:r><a:t>y</a:t></a:r></a:p>"#);
    format_paragraph(
        b.at(0).unwrap(),
        &ParagraphFormat {
            level: Some(0),
            ..ParagraphFormat::default()
        },
    );
    format_paragraph(
        b.at(1).unwrap(),
        &ParagraphFormat {
            bullet: Some(BulletFormat::Number),
            ..ParagraphFormat::default()
        },
    );
    assert_eq!(
        written(b),
        r#"<a:p><a:r><a:t>x</a:t></a:r></a:p><a:p><a:pPr><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>y</a:t></a:r></a:p>"#
    );
    let mut none = body(r#"<a:p><a:pPr><a:buAutoNum type="arabicPeriod"/></a:pPr></a:p>"#);
    format_paragraph(
        none.at(0).unwrap(),
        &ParagraphFormat {
            bullet: Some(BulletFormat::None),
            ..ParagraphFormat::default()
        },
    );
    assert_eq!(written(none), r#"<a:p><a:pPr><a:buNone/></a:pPr></a:p>"#);
}

#[test]
fn a_frame_takes_insets_anchor_wrap_and_autofit_keeping_a_stored_scale() {
    let mut b =
        body(r#"<a:bodyPr rtlCol="0"><a:normAutofit fontScale="90000" lnSpcReduction="10000"/></a:bodyPr><a:p/>"#);
    format_frame(
        &mut b,
        &FrameFormat {
            insets: Some([91_440, 45_720, 91_440, 45_720]),
            anchor: Some("ctr"),
            wrap: Some(false),
            autofit: Some(AutofitMode::Normal),
            font_scale: None,
        },
    );
    assert_eq!(
        written(b),
        r#"<a:bodyPr rtlCol="0" lIns="91440" tIns="45720" rIns="91440" bIns="45720" anchor="ctr" wrap="none"><a:normAutofit fontScale="90000" lnSpcReduction="10000"/></a:bodyPr><a:p/>"#
    );
    let mut scaled = body(r#"<a:bodyPr><a:normAutofit fontScale="90000" lnSpcReduction="10000"/></a:bodyPr><a:p/>"#);
    format_frame(
        &mut scaled,
        &FrameFormat {
            font_scale: Some(1.0),
            ..FrameFormat::default()
        },
    );
    assert_eq!(written(scaled), r#"<a:bodyPr><a:normAutofit/></a:bodyPr><a:p/>"#);
    let mut made = body(r#"<a:p/>"#);
    format_frame(
        &mut made,
        &FrameFormat {
            autofit: Some(AutofitMode::Shape),
            ..FrameFormat::default()
        },
    );
    assert_eq!(written(made), r#"<a:bodyPr><a:spAutoFit/></a:bodyPr><a:p/>"#);
}

#[test]
fn typed_faces_are_taken_out_but_a_symbols_face_and_a_bullets_stay() {
    let mut b = body(
        r#"<a:bodyPr/><a:lstStyle><a:lvl1pPr><a:buFont typeface="Arial"/><a:defRPr b="1"><a:latin typeface="Georgia"/><a:ea typeface="MS Mincho"/></a:defRPr></a:lvl1pPr></a:lstStyle><a:p><a:pPr><a:defRPr><a:cs typeface="Arial"/></a:defRPr></a:pPr><a:r><a:rPr i="1"><a:latin typeface="Verdana"/><a:sym typeface="Wingdings"/></a:rPr><a:t>x</a:t></a:r><a:endParaRPr><a:latin typeface="Verdana"/></a:endParaRPr></a:p>"#,
    );
    for p in paragraph_places(&b) {
        clear_paragraph_faces(b.at(p).unwrap());
    }
    clear_list_style_faces(&mut b);
    assert_eq!(
        written(b),
        r#"<a:bodyPr/><a:lstStyle><a:lvl1pPr><a:buFont typeface="Arial"/><a:defRPr b="1"/></a:lvl1pPr></a:lstStyle><a:p><a:pPr><a:defRPr/></a:pPr><a:r><a:rPr i="1"><a:sym typeface="Wingdings"/></a:rPr><a:t>x</a:t></a:r><a:endParaRPr/></a:p>"#
    );
}
