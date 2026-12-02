#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_drawingml::tree::Node;
use ooxml_xml::{parse, Limits, Tree};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn tree(xml: &str) -> Tree {
    parse(xml.as_bytes(), &Limits::default()).unwrap()
}

#[test]
fn a_master_reads_its_colour_map_text_styles_background_and_shapes() {
    let t = tree(&format!(
        r#"<p:sldMaster {NS}><p:cSld name="M"><p:bg><p:bgRef idx="1002"><a:schemeClr val="bg2"/></p:bgRef></p:bg>
             <p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>
               <p:sp><p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>
             </p:spTree></p:cSld>
             <p:clrMap bg1="lt1" tx1="dk1"/>
             <p:txStyles><p:titleStyle><a:lvl1pPr algn="ctr"><a:defRPr sz="4400"/></a:lvl1pPr></p:titleStyle>
               <p:bodyStyle/><p:otherStyle><a:defPPr><a:defRPr sz="1800"/></a:defPPr></p:otherStyle></p:txStyles></p:sldMaster>"#
    ));
    let master = master(t.root());
    assert_eq!(master.sheet.name.as_deref(), Some("M"));
    let Some(Background::Reference(reference)) = &master.sheet.background else {
        panic!("{:?}", master.sheet.background);
    };
    assert_eq!(reference.idx, 1002);
    assert_eq!(master.sheet.shapes.len(), 1);
    let Node::Shape(title) = &master.sheet.shapes[0] else {
        panic!("{:?}", master.sheet.shapes);
    };
    assert_eq!(
        title.placeholder.as_ref().and_then(|p| p.kind.as_deref()),
        Some("title")
    );
    let map = master.colour_map.unwrap();
    assert_eq!(map.len(), 2);
    assert_eq!(map.get("tx1").map(String::as_str), Some("dk1"));
    let title_style = master.text_styles.title.unwrap();
    assert!(title_style.levels[0].is_some() && title_style.default.is_none());
    // an empty style states nothing
    assert_eq!(master.text_styles.body, None);
    assert!(master.text_styles.other.unwrap().default.is_some());
}

#[test]
fn a_layout_and_a_slide_read_their_override_and_show_master_shapes() {
    let t = tree(&format!(
        r#"<p:sldLayout {NS} type="titleOnly" showMasterSp="0"><p:cSld name="Title Only"><p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:bgPr></p:bg><p:spTree/></p:cSld>
             <p:clrMapOvr><a:overrideClrMapping bg1="dk1" tx1="lt1"/></p:clrMapOvr></p:sldLayout>"#
    ));
    let layout = layout(t.root());
    assert_eq!(layout.kind.as_deref(), Some("titleOnly"));
    assert!(!layout.show_master_shapes);
    assert_eq!(
        layout.colour_override.unwrap().get("bg1").map(String::as_str),
        Some("dk1")
    );
    assert!(matches!(layout.sheet.background, Some(Background::Fill(_))));

    let t = tree(&format!(
        r#"<p:sld {NS} showMasterSp="false"><p:cSld><p:spTree/></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#
    ));
    let slide = slide(t.root());
    assert!(!slide.show_master_shapes);
    assert_eq!(slide.colour_override, None);
    assert_eq!(slide.sheet, Sheet::default());

    // ooxml-common's is_true: only `1` and `true` are true; absent is shown
    for (value, shown) in [("on", false), ("1", true), ("0", false)] {
        let t = tree(&format!(r#"<p:sld {NS} showMasterSp="{value}"><p:cSld/></p:sld>"#));
        assert_eq!(super::slide(t.root()).show_master_shapes, shown, "{value}");
    }
    let t = tree(&format!(r#"<p:sld {NS}><p:cSld/></p:sld>"#));
    assert!(super::slide(t.root()).show_master_shapes);
}

#[test]
fn a_background_states_a_fill_before_a_reference() {
    // a bgPr whose fill reads as none falls through to the reference
    let t = tree(&format!(
        r#"<p:sld {NS}><p:cSld><p:bg><p:bgPr><a:effectLst/></p:bgPr><p:bgRef idx="1001"/></p:bg></p:cSld></p:sld>"#
    ));
    assert!(matches!(
        slide(t.root()).sheet.background,
        Some(Background::Reference(_))
    ));
    let t = tree(&format!(r#"<p:sld {NS}><p:cSld><p:bg/></p:cSld></p:sld>"#));
    assert_eq!(slide(t.root()).sheet.background, None);
}

#[test]
fn the_presentation_reads_its_notes_size_default_text_style_and_first_number() {
    let t = tree(&format!(
        r#"<p:presentation {NS} firstSlideNum="0"><p:notesSz cx="6858000" cy="9144000.7"/>
             <p:defaultTextStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#
    ));
    let props = presentation(t.root());
    assert_eq!(props.notes_size, Some((6_858_000, 9_144_000)));
    assert_eq!(props.first_slide_number, 0);
    assert!(props.default_text_style.is_some());
    let t = tree(&format!(r#"<p:presentation {NS}><p:notesSz cx="1"/></p:presentation>"#));
    let props = presentation(t.root());
    assert_eq!((props.notes_size, props.first_slide_number), (None, 1));
}
