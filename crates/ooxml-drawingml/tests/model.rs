//! A made-up theme and shape read and resolved: the colour map layered, a scheme colour
//! with its transforms, a style reference's `phClr`, a custom geometry and a text body.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_colour::{effective_colour_map, ColourMap, ResolvedColour, POWERPOINT, WORD};
use ooxml_drawingml::read::{fill, theme, tree};
use ooxml_drawingml::resolve::{self, colour_context, Resolved};
use ooxml_drawingml::source::{Fill, Geometry};
use ooxml_drawingml::text::{Bullet, TextFill};
use ooxml_drawingml::tree::Node;
use ooxml_xml::view::child;
use ooxml_xml::{parse, Limits, Tree};

const A: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="urn:p" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn tree_of(xml: &str) -> Tree {
    parse(xml.as_bytes(), &Limits::default()).unwrap()
}

fn theme_xml() -> String {
    format!(
        r#"<a:theme {A}><a:themeElements>
             <a:clrScheme name="t"><a:dk1><a:sysClr val="windowText" lastClr="101010"/></a:dk1>
               <a:lt1><a:srgbClr val="fafafa"/></a:lt1><a:accent1><a:srgbClr val="4472C4"/></a:accent1></a:clrScheme>
             <a:fmtScheme><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill>
               <a:solidFill><a:schemeClr val="phClr"><a:lumMod val="50000"/></a:schemeClr></a:solidFill></a:fillStyleLst>
               <a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
               <a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>
               <a:bgFillStyleLst><a:noFill/></a:bgFillStyleLst></a:fmtScheme>
           </a:themeElements></a:theme>"#
    )
}

#[test]
fn a_theme_reads_and_its_styles_resolve_with_the_reference_colour() {
    let t = tree_of(&theme_xml());
    let read = theme::theme(t.root());
    assert_eq!(
        read.colours.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
        ["dk1", "lt1", "accent1"]
    );
    assert_eq!(read.formats.fill_styles.len(), 2);
    assert_eq!(read.formats.effect_styles, [None]);
    assert_eq!(read.formats.fill_style(1001), Some(&Fill::None));
    assert!(read.formats.fill_style(1000).is_none() && read.formats.fill_style(0).is_none());

    let master: ColourMap = [("tx1".to_owned(), "lt1".to_owned())].into();
    let map = effective_colour_map(&[Some(&master), None]);
    let context = colour_context(Some(&read), map, POWERPOINT);
    let tx1 = ooxml_colour::SourceColour::scheme("tx1");
    assert_eq!(context.resolve(&tx1).unwrap().unwrap().hex(), "#fafafa");
    let accent = ooxml_colour::SourceColour::scheme("accent1");
    let placeholder = context.resolve_unrounded(&accent).unwrap();
    let shaded = resolve::fill(&context, read.formats.fill_style(2).unwrap(), placeholder, None).unwrap();
    let Some(Resolved::Solid(ResolvedColour { rgb, .. })) = shaded else {
        panic!("{shaded:?}");
    };
    // ooxml-common: apply_transforms("4472C4", [lumMod 50000], POWERPOINT) is #203864.
    assert_eq!(rgb, [0x20, 0x38, 0x64]);
    let no_placeholder = resolve::fill(&context, read.formats.fill_style(1).unwrap(), None, None).unwrap();
    assert_eq!(no_placeholder, None);
}

#[test]
fn a_shape_reads_its_geometry_fill_and_text() {
    let xml = format!(
        r#"<p:spTree {A}><p:sp><p:nvSpPr><p:cNvPr id="4" name="Box" descr=""/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr>
             <p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="300" cy="200"/></a:xfrm>
               <a:custGeom><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="0"/></a:moveTo>
                 <a:arcTo wR="50" hR="50" stAng="10800000" swAng="21600000"/><a:close/></a:path></a:pathLst></a:custGeom>
               <a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:prstClr val="dkSeaGreen"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill>
             </p:spPr>
             <p:txBody><a:bodyPr anchor="dist" numCol="0"/><a:p><a:pPr algn="justLow"><a:buChar char="&amp;#x2022;"/></a:pPr>
               <a:r><a:rPr sz="1800"><a:hlinkClick r:id="rId9"/></a:rPr><a:t>Hi</a:t></a:r><a:br/></a:p></p:txBody></p:sp></p:spTree>"#
    );
    let t = tree_of(&xml);
    let nodes = tree::shape_tree(Some(t.root()), &tree::Compatibility::powerpoint());
    let Node::Shape(shape) = &nodes[0] else {
        panic!("{nodes:?}");
    };
    assert_eq!(shape.info.name.as_deref(), Some("Box"));
    assert_eq!(shape.info.alt_text, None);
    assert_eq!(shape.placeholder.as_ref().and_then(|p| p.idx), Some(1));
    let Some(Geometry::Custom(paths)) = &shape.geometry else {
        panic!("{:?}", shape.geometry);
    };
    assert_eq!(paths[0].commands, "M 0 0 A 50 50 0 0 1 100 0 A 50 50 0 0 1 0 0 Z");
    let Some(Fill::Gradient(g)) = &shape.fill else {
        panic!("{:?}", shape.fill);
    };
    assert_eq!(g.angle, 5_400_000.0);
    let text = shape.text.as_ref().unwrap();
    let body = text.properties.as_ref().unwrap();
    assert_eq!((body.anchor.as_deref(), body.columns), (Some("dist"), Some(1)));
    let paragraph = &text.paragraphs[0];
    let p = paragraph.properties.as_ref().unwrap();
    assert_eq!(
        (p.align.as_deref(), &p.bullet),
        (Some("justLow"), &Some(Bullet::Char("\u{2022}".into())))
    );
    let run = paragraph.runs[0].properties.as_ref().unwrap();
    assert_eq!(
        (run.size, run.underline, run.hyperlink.as_deref()),
        (Some(18.0), Some(true), Some("rId9"))
    );
    assert_eq!(paragraph.runs[1].text, "\n");
    let context = colour_context(None, effective_colour_map(&[]), WORD);
    let resolved = resolve::fill(&context, shape.fill.as_ref().unwrap(), None, None).unwrap();
    let Some(Resolved::Gradient(g)) = resolved else {
        panic!("{resolved:?}");
    };
    assert_eq!((g.angle, g.stops[0].colour.hex()), (90.0, "#8fbc8f".to_owned()));
    assert_eq!(fill::fill(None), None);
}

#[test]
fn a_font_scheme_reads_each_collection_and_its_first_east_asian_script() {
    let xml = format!(
        r#"<a:theme {A}><a:themeElements><a:fontScheme name="f">
             <a:majorFont><a:latin typeface="Aptos Display"/><a:ea typeface=""/><a:cs typeface=""/>
               <a:font script="Hans" typeface="DengXian Light"/><a:font script="Jpan" typeface=""/>
               <a:font script="Hang" typeface="Malgun Gothic"/></a:majorFont>
             <a:minorFont><a:latin typeface="Aptos"/><a:font script="Jpan" typeface="Yu Gothic"/>
               <a:font script="Hans" typeface="DengXian"/></a:minorFont>
           </a:fontScheme></a:themeElements></a:theme>"#
    );
    let t = tree_of(&xml);
    let fonts = theme::theme(t.root()).fonts;
    assert_eq!(fonts.major.latin.as_deref(), Some("Aptos Display"));
    // an empty face is kept as stated; the script list skips an empty Jpan for Hans
    assert_eq!(fonts.major.east_asian.as_deref(), Some(""));
    assert_eq!(fonts.major.east_asian_script.as_deref(), Some("DengXian Light"));
    assert_eq!(fonts.minor.east_asian, None);
    assert_eq!(fonts.minor.east_asian_script.as_deref(), Some("Yu Gothic"));
    assert_eq!(
        theme::theme(tree_of(&theme_xml()).root()).fonts,
        theme::FontScheme::default()
    );
}

#[test]
fn a_style_phclr_continues_from_the_reference_unrounded_in_powerpoint() {
    // resolver-gaps-fills.json (decision fill-ref-1001-rounding-2026-12-02): a fillRef 1001
    // with an `808080 lumMod 50% lumOff 10%` reference (89.5 levels) under the background
    // style's `phClr lumMod 25% lumOff 20%` is 73,73,73 in PowerPoint; from the reference's
    // levels (90) it would be 73.5, 74. The fillRef 3 under `phClr lumMod 50% lumOff 10%` is
    // 70,70,70 either way.
    use ooxml_colour::{SourceColour, Transform, TransformKind};
    let t = |kind, value| Transform { kind, value };
    let grey = SourceColour::Srgb {
        hex: "808080".into(),
        linear: None,
        transforms: vec![t(TransformKind::LumMod, 50_000.0), t(TransformKind::LumOff, 10_000.0)],
    };
    let style = |lum_mod, lum_off| {
        Fill::Solid(SourceColour::Scheme {
            slot: "phClr".into(),
            transforms: vec![t(TransformKind::LumMod, lum_mod), t(TransformKind::LumOff, lum_off)],
        })
    };
    let grey_of = |rules, lum_mod, lum_off| {
        let context = colour_context(None, effective_colour_map(&[None]), rules);
        let reference = context.resolve_unrounded(&grey).unwrap();
        match resolve::fill(&context, &style(lum_mod, lum_off), reference, None).unwrap() {
            Some(Resolved::Solid(ResolvedColour { rgb, .. })) => rgb,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(grey_of(POWERPOINT, 25_000.0, 20_000.0), [73, 73, 73]);
    assert_eq!(grey_of(POWERPOINT, 50_000.0, 10_000.0), [70, 70, 70]);
    // Word keeps 0.3.10's levels (unmeasured): 90, then 73.5, which Word rounds half down.
    assert_eq!(grey_of(WORD, 25_000.0, 20_000.0), [73, 73, 73]);
}

#[test]
fn a_run_that_states_a_fill_other_than_one_colour_says_which() {
    // measured: text-fill-non-solid-2026-12-02 (powerpoint/observations/resolver-gaps-picture-text.json)
    let read = |fill: &str| {
        let t = tree_of(&format!(r#"<a:defRPr {A} sz="9600">{fill}</a:defRPr>"#));
        ooxml_drawingml::read::text::run_properties(Some(ooxml_schema::a::RunProperties::new(t.root())))
            .and_then(|r| r.other_fill)
    };
    assert_eq!(
        read(r#"<a:blipFill><a:blip r:embed="rId9"/></a:blipFill>"#),
        Some(TextFill::Picture)
    );
    assert_eq!(read("<a:noFill/>"), Some(TextFill::None));
    assert_eq!(read(r#"<a:pattFill prst="pct5"/>"#), Some(TextFill::Pattern));
    assert_eq!(read("<a:gradFill/>"), Some(TextFill::Gradient));
    assert_eq!(read(r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#), None);
    assert_eq!(read(""), None);
}

/// A slide whose root declares `p14`, holding one `mc:AlternateContent` per `Requires` given,
/// its choice a shape named `C<k>` and its fallback one named `F<k>`, each prefix but `p14`
/// declared on the `mc:AlternateContent` from `declared`.
fn alternates(requires: &[&str], declared: &str) -> Tree {
    let sp = |name: String| {
        format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#)
    };
    let members: String = requires
        .iter()
        .enumerate()
        .map(|(k, r)| {
            format!(
                r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" {declared}><mc:Choice Requires="{r}">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>"#,
                sp(format!("C{k}")),
                sp(format!("F{k}"))
            )
        })
        .collect();
    tree_of(&format!(
        r#"<p:sld {A} xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main"><p:cSld><p:spTree>{members}</p:spTree></p:cSld></p:sld>"#
    ))
}

fn drawn_names(t: &Tree, reading: &tree::Compatibility) -> Vec<String> {
    let common = child(t.root(), "cSld").unwrap();
    let sp_tree = child(common, "spTree");
    tree::shape_tree(sp_tree, &reading.along([t.root(), common]))
        .iter()
        .map(|n| match n {
            Node::Shape(s) => s.info.name.clone().unwrap_or_default(),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn powerpoint_takes_a_choice_only_when_it_understands_every_namespace_it_requires() {
    // observations/alternate-content.json: PowerPoint took the choice for p14 (declared on an
    // ancestor, the slide root) and for a14, and the fallback for VML, for a namespace it
    // does not know (alone or with p14), and here for a prefix declared nowhere
    let declared = r#"xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:unk="http://example.com/unknown""#;
    let t = alternates(&["p14", "a14", "v", "p14 unk", "zzq", "p14 a14"], declared);
    assert_eq!(
        drawn_names(&t, &tree::Compatibility::powerpoint()),
        ["C0", "C1", "F2", "F3", "F4", "C5"]
    );
    // 0.3.10's reading (Word's, unmeasured) takes every choice
    assert_eq!(
        drawn_names(&t, &tree::Compatibility::every_choice()),
        ["C0", "C1", "C2", "C3", "C4", "C5"]
    );
}

#[test]
fn a_graphic_frame_reads_its_placeholder_as_a_shape_does() {
    let frame = |id: u32, ph: &str, data: &str| {
        format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="F{id}"/><p:cNvGraphicFramePr/><p:nvPr>{ph}</p:nvPr></p:nvGraphicFramePr>
               <p:xfrm><a:off x="0" y="0"/><a:ext cx="10" cy="10"/></p:xfrm><a:graphic>{data}</a:graphic></p:graphicFrame>"#
        )
    };
    let table = r#"<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="10"/></a:tblGrid></a:tbl></a:graphicData>"#;
    let chart = r#"<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"/>"#;
    let xml = format!(
        "<p:spTree {A}>{}{}{}</p:spTree>",
        frame(2, r#"<p:ph type="tbl" idx="3"/>"#, table),
        frame(3, r#"<p:ph idx="1"/>"#, chart),
        frame(4, "", chart),
    );
    let t = tree_of(&xml);
    let nodes = tree::shape_tree(Some(t.root()), &tree::Compatibility::powerpoint());
    let Node::Table(table) = &nodes[0] else {
        panic!("{nodes:?}");
    };
    let ph = table.placeholder.as_ref().unwrap();
    assert_eq!((ph.kind.as_deref(), ph.idx), (Some("tbl"), Some(3)));
    let Node::Frame(chart) = &nodes[1] else {
        panic!("{nodes:?}");
    };
    assert_eq!(chart.placeholder.as_ref().map(|p| p.idx), Some(Some(1)));
    let Node::Frame(plain) = &nodes[2] else {
        panic!("{nodes:?}");
    };
    assert_eq!(plain.placeholder, None);
}

/// A shape's `a:scene3d` and `a:sp3d` read with their defaults, and a theme effect style's
/// 3-D taken where the shape states none; `a:sp3d` without a scene resolves to nothing.
#[test]
fn a_shape_s_3d_reads_and_resolves_over_its_effect_style() {
    let t = tree_of(&format!(
        r#"<p:spTree {A}><p:sp><p:nvSpPr><p:cNvPr id="2" name="s"/></p:nvSpPr><p:spPr>
             <a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="twoPt" dir="t"><a:rot lat="0" lon="0" rev="7200000"/></a:lightRig></a:scene3d>
             <a:sp3d contourW="7620"><a:bevelT w="25400" h="19050"/><a:contourClr><a:srgbClr val="333333"/></a:contourClr></a:sp3d>
           </p:spPr></p:sp></p:spTree>"#
    ));
    let three_d = tree::shape_tree(Some(t.root()), &tree::Compatibility::powerpoint())
        .into_iter()
        .find_map(|n| match n {
            Node::Shape(s) => s.three_d,
            _ => None,
        })
        .unwrap();
    let scene = three_d.scene.as_ref().unwrap();
    assert_eq!(
        (scene.camera.as_str(), scene.rig.as_str(), scene.revolution),
        ("orthographicFront", "twoPt", 7_200_000.0)
    );
    let shape = three_d.shape.as_ref().unwrap();
    let top = shape.top.as_ref().unwrap();
    assert_eq!(
        (top.width, top.height, top.preset.as_str(), shape.material.as_str()),
        (25400.0, 19050.0, "circle", "warmMatte")
    );

    let styled = theme::theme(
        tree_of(&theme_xml().replace(
            "<a:effectStyle><a:effectLst/></a:effectStyle>",
            r#"<a:effectStyle><a:effectLst/><a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d><a:bevelT/></a:sp3d></a:effectStyle>"#,
        ))
        .root(),
    );
    let theme_3d = styled.formats.effect_3d[0].as_ref().unwrap();
    let context = colour_context(Some(&styled), ColourMap::new(), POWERPOINT);
    let own = resolve::three_d(&context, Some(&three_d), Some(theme_3d), None).unwrap();
    assert_eq!(
        (own.rig.as_str(), own.revolution, own.contour.map(|(w, c)| (w, c.hex()))),
        ("twoPt", 120.0, Some((7620.0, "#333333".to_owned())))
    );
    let from_style = resolve::three_d(&context, None, Some(theme_3d), None).unwrap();
    assert_eq!(from_style.top.map(|b| (b.width, b.height)), Some((76200.0, 76200.0)));
    let flat = ooxml_drawingml::source::ThreeD { scene: None, ..three_d };
    assert!(resolve::three_d(&context, Some(&flat), None, None).is_none());
}

/// A picture fill reads its blip's effects as a picture does, and resolves their colours
/// (PowerPoint draws them alike: powerpoint/observations/picture-effects-powerpoint.json).
#[test]
fn a_picture_fill_reads_and_resolves_its_blip_effects() {
    let t = tree_of(&format!(
        r#"<p:spPr {A}><a:blipFill><a:blip r:embed="rId9"><a:alphaModFix amt="40000"/><a:grayscl/><a:duotone><a:srgbClr val="000080"/><a:srgbClr val="FFC000"/></a:duotone></a:blip><a:stretch><a:fillRect/></a:stretch></a:blipFill></p:spPr>"#
    ));
    let Some(Fill::Image(image)) = fill::fill(Some(t.root())) else {
        panic!("not a picture fill");
    };
    let effects = image.effects.clone().unwrap();
    assert_eq!(effects.alpha, Some(0.4));
    assert!(effects.grayscale);
    let context = colour_context(None, effective_colour_map(&[]), POWERPOINT);
    let Some(Resolved::Image(resolved)) = resolve::fill(&context, &Fill::Image(image), None, None).unwrap() else {
        panic!("not resolved as a picture");
    };
    assert_eq!(resolved.stated.blip, "rId9");
    let effects = resolved.effects.unwrap();
    assert_eq!(effects.alpha, Some(0.4));
    let (first, second) = effects.duotone.unwrap();
    assert_eq!((first.rgb, second.rgb), ([0, 0, 0x80], [0xFF, 0xC0, 0]));
    // none stated: none
    let t = tree_of(&format!(
        r#"<p:spPr {A}><a:blipFill><a:blip r:embed="rId9"/></a:blipFill></p:spPr>"#
    ));
    let Some(Fill::Image(image)) = fill::fill(Some(t.root())) else {
        panic!("not a picture fill");
    };
    assert_eq!(image.effects, None);
}
