#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::looks::defined::defining;
use crate::looks::words::LookWords;
use ooxml_numfmt::Locale;
use ooxml_opc::{Limits, Package};
use ooxml_slides::kept_scales::SCALES_URI;
use ooxml_slides::looks::{home, with_looks, KeptLook};
use ooxml_tools::scales::KeptScale;
use std::sync::Arc;

/// pptx2svg's frozen sample: six slides on one master's layouts.
const SAMPLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const WHITE: &str = r#"<a:solidFill><a:schemeClr val="bg1"/></a:solidFill>"#;
const GREY_LINE: &str = r#"<a:ln w="9525"><a:solidFill><a:srgbClr val="DDE5DF"/></a:solidFill></a:ln>"#;
const NO_LINE: &str = "<a:ln><a:noFill/></a:ln>";
const CARD: (&str, &str) = ("card", "fill bg1; line #DDE5DF 0.75; corner 6");
const BANNER: (&str, &str) = ("banner", "fill accent1; text bg1 20 bold");
/// The card's corner on a shape of these tests.
const SIX: &str = r#"<a:gd name="adj" fmla="val 8333"/>"#;

fn hex(value: &str) -> String {
    format!(r#"<a:solidFill><a:srgbClr val="{value}"/></a:solidFill>"#)
}

/// A rounded rectangle, 144 by 72 pt, stating `looks`.
fn shape(id: u32, looks: &str) -> String {
    shape_of(id, "", SIX, looks)
}

fn shape_of(id: u32, record: &str, corner: &str, looks: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}">{record}</p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="1828800" cy="914400"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst>{corner}</a:avLst></a:prstGeom>{looks}</p:spPr><p:style><a:lnRef idx="2"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style></p:sp>"#
    )
}

/// A record of the card on a shape.
fn of_card(own: &str) -> String {
    format!(
        r#"<a:extLst><a:ext uri="urn:uvrt:pptx-agent:looks:v1"><uvl:worn xmlns:uvl="urn:uvrt:pptx-agent:looks:v1" look="card" gave="fill bg1" own="{own}"/></a:ext></a:extLst>"#
    )
}

/// A table of four rows and three columns in the style `style`, each cell's properties as `cell` has them.
fn table(id: u32, style: &str, cell: impl Fn(usize, usize) -> String) -> String {
    let row = |r: usize| {
        let cells: String = (0..3)
            .map(|c| {
                format!(
                    "<a:tc><a:txBody><a:bodyPr/><a:p/></a:txBody><a:tcPr>{}</a:tcPr></a:tc>",
                    cell(r, c)
                )
            })
            .collect();
        format!(r#"<a:tr h="370840">{cells}</a:tr>"#)
    };
    let rows: String = (0..4).map(row).collect();
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Table {id}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="2743200" cy="1483360"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1">{style}</a:tblPr><a:tblGrid><a:gridCol w="914400"/><a:gridCol w="914400"/><a:gridCol w="914400"/></a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

/// A scale of these tests: a step a colour, for the whole numbers from its `min`.
struct FromMin {
    name: String,
    steps: Vec<(String, i64)>,
}

impl KeptScale for FromMin {
    fn name(&self) -> &str {
        &self.name
    }

    fn gives(&self, fill: &str) -> bool {
        self.steps.iter().any(|(own, _)| own == fill)
    }

    fn fits(&self, text: &str, fill: &str, _: &Locale) -> bool {
        let value: Option<i64> = text.parse().ok();
        let step = value.and_then(|value| self.steps.iter().rev().find(|(_, min)| *min <= value));
        step.is_some_and(|(own, _)| own == fill)
    }
}

fn read_scale(kept: &Map<String, Value>) -> Option<Box<dyn KeptScale>> {
    let steps = kept.get("steps")?.as_array()?.iter();
    let steps = steps.map(|step| Some((step["fill"].as_str()?.to_owned(), step["min"].as_i64()?)));
    Some(Box::new(FromMin {
        name: kept.get("name")?.as_str()?.to_owned(),
        steps: steps.collect::<Option<_>>()?,
    }))
}

/// The shape or frame of `xml` keeping a scale: red from 0, green from 5.
fn scaled(xml: &str, name: &str) -> String {
    let is = format!(
        "{{&quot;name&quot;:&quot;{name}&quot;,&quot;steps&quot;:[{{&quot;fill&quot;:&quot;F4B6B6&quot;,&quot;min&quot;:0}},{{&quot;fill&quot;:&quot;A8D8B0&quot;,&quot;min&quot;:5}}]}}"
    );
    let ext = format!(r#"<a:ext uri="{SCALES_URI}"><uvs:scale xmlns:uvs="{SCALES_URI}" is="{is}"/></a:ext>"#);
    let (head, tail) = xml.split_once("<p:cNvPr ").unwrap();
    let (own, tail) = tail.split_once('>').unwrap();
    match own.strip_suffix('/') {
        Some(own) => format!("{head}<p:cNvPr {own}><a:extLst>{ext}</a:extLst></p:cNvPr>{tail}"),
        None => {
            // (beside a look's record)
            let (record, tail) = tail.split_once("</p:cNvPr>").unwrap();
            let list = match record.strip_suffix("</a:extLst>") {
                Some(record) => format!("{record}{ext}</a:extLst>"),
                None => format!("<a:extLst>{ext}</a:extLst>"),
            };
            format!("{head}<p:cNvPr {own}>{list}</p:cNvPr>{tail}")
        }
    }
}

fn saying(xml: &str, text: &str) -> String {
    let body = format!("<p:txBody><a:bodyPr/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>");
    xml.replace("</p:sp>", &body)
}

/// What a check tells of the sample with `slides` in the place of its first ones, keeping `looks`.
fn told(looks: &[(&str, &str)], slides: &[String]) -> Value {
    told_with(looks, None, slides)
}

/// [`told`], where the look `default` is the one new shapes get.
fn told_with(looks: &[(&str, &str)], default: Option<(&str, &str)>, slides: &[String]) -> Value {
    let mut package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    for (n, shapes) in slides.iter().enumerate() {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
        );
        package = package.with_bytes(&format!("ppt/slides/slide{}.xml", n + 1), Arc::from(xml.into_bytes()));
    }
    let deck = Deck::read(package.clone()).unwrap();
    let part = home(&deck).unwrap().unwrap();
    let looks: Vec<KeptLook> = (looks.iter())
        .map(|(name, words)| KeptLook {
            name: (*name).to_owned(),
            words: (*words).to_owned(),
        })
        .collect();
    let tree = package.tree(&part).unwrap().unwrap();
    let mut theme = with_looks(tree.root(), &looks, default.map(|(name, _)| name));
    if let Some((_, words)) = default {
        theme = defining(&theme, &LookWords::kept(words).unwrap(), words).unwrap();
    }
    let deck = Deck::read(package.with_bytes(&part, Arc::from(theme.write()))).unwrap();
    let ids: Vec<u32> = deck.slides().iter().take(slides.len()).map(|slide| slide.id).collect();
    let scales = Scales {
        reads: Some(read_scale),
        locale: &ooxml_numfmt::EN_US,
    };
    template_json(&deck, &ids, scales).unwrap()
}

/// The entries of `kind` without their addresses' slides' ids.
fn entries<'v>(found: &'v Value, kind: &str) -> &'v Vec<Value> {
    found[kind].as_array().unwrap()
}

#[test]
fn a_shape_that_looks_as_a_look_says_is_not_told_with_a_record_or_without() {
    let card = format!("{WHITE}{GREY_LINE}");
    let slide = [
        shape(2, &card),
        shape_of(3, &of_card(""), SIX, &card),
        // the template's default and a style untouched, and what draws nothing
        shape(4, ""),
        shape(5, &format!("<a:noFill/>{NO_LINE}")),
        // the banner says nothing of a line, and this has none
        shape(
            6,
            &format!(r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>{NO_LINE}"#),
        ),
    ]
    .concat();
    let found = told(&[CARD, BANNER], &[slide]);
    assert_eq!(entries(&found, "shapes"), &Vec::<Value>::new());
    assert_eq!(said(&found), ", nothing off the template");
}

#[test]
fn the_look_new_shapes_get_hides_nothing_that_departs() {
    let card = format!("{WHITE}{GREY_LINE}");
    let slide = [
        shape(2, &card),
        shape_of(3, &of_card(""), SIX, &card),
        // the template's own default
        shape(4, ""),
        // all the theme's definition says, without the corner it cannot say; and another fill
        shape_of(5, "", r#"<a:gd name="adj" fmla="val 0"/>"#, &card),
        shape(6, &format!("{}{GREY_LINE}", hex("FF0000"))),
    ]
    .concat();
    let slides = [slide];
    let found = told_with(&[CARD, BANNER], Some(CARD), &slides);
    assert_eq!(entries(&found, "shapes").len(), 2, "{found}");
    assert_eq!(found, told(&[CARD, BANNER], &slides));
}

#[test]
fn a_shape_is_told_by_the_look_it_is_like_and_what_it_has_instead() {
    let odd = format!("{}{GREY_LINE}", hex("123456"));
    let slides = [
        [shape(2, &odd), shape(3, &odd)].concat(),
        [shape(2, &odd), shape(3, &format!("{WHITE}{NO_LINE}"))].concat(),
    ];
    let found = told(&[CARD, BANNER], &slides);
    let shapes = entries(&found, "shapes");
    assert_eq!(shapes.len(), 2, "{found}");
    let first = &shapes[0];
    assert_eq!(first["like"], "card");
    assert_eq!(first["but"], "fill #123456");
    assert_eq!(first["not"], "fill bg1");
    assert_eq!((&first["count"], &first["slides"]), (&json!(3), &json!([1, 2])));
    let fix = json!({"tool": "ppt_set_shape", "items": [{"targets": first["at"], "look": "card"}]});
    assert_eq!(first["fix"], fix);
    assert_eq!(shapes[1]["but"], "line none");
    assert_eq!(shapes[1]["fix"]["items"][0]["look"], "card");
    assert!(said(&found).starts_with(", off the template most on slides 1, 2: 4 shape(s)"));
}

#[test]
fn a_line_or_shadow_the_look_does_not_say_is_told_and_a_corner_of_another_size() {
    let accent = r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#;
    let black = GREY_LINE.replace("DDE5DF", "000000");
    let wide = r#"<a:gd name="adj" fmla="val 30000"/>"#;
    let slide = [
        shape(2, &format!("{accent}{black}")),
        shape_of(3, "", wide, &format!("{WHITE}{GREY_LINE}")),
    ]
    .concat();
    let found = told(&[CARD, BANNER], &[slide]);
    let shapes = entries(&found, "shapes");
    assert_eq!(
        (&shapes[0]["like"], &shapes[0]["but"]),
        (&json!("banner"), &json!("line #000000 0.75"))
    );
    assert_eq!(shapes[0]["fix"]["items"][0]["line"], json!({"color": "none"}));
    assert_eq!(
        (&shapes[1]["but"], &shapes[1]["not"]),
        (&json!("corner 22"), &json!("corner 6"))
    );
    // the look gives each its own adjustment; above half the side it rounds no more
    assert_eq!(
        shapes[1]["fix"]["items"][0],
        json!({"targets": shapes[1]["at"], "look": "card"})
    );
    let round = r#"<a:gd name="adj" fmla="val 90000"/>"#;
    let slide = [shape_of(2, "", round, &format!("{WHITE}{GREY_LINE}"))];
    let found = told(&[("pill", "fill bg1; line #DDE5DF 0.75; corner 36")], &slide);
    assert_eq!(said(&found), ", nothing off the template");
}

#[test]
fn a_shape_with_a_record_is_held_against_its_own_look() {
    let looks = format!("{}{NO_LINE}", hex("123456"));
    let found = told(&[CARD, BANNER], &[shape_of(2, &of_card("fill line"), SIX, &looks)]);
    let told_of = &entries(&found, "shapes")[0];
    assert_eq!(told_of["like"], "card");
    assert_eq!(told_of["but"], "fill #123456; line none");
    assert_eq!(
        told_of["fix"]["items"][0],
        json!({"targets": told_of["at"], "look": "card"})
    );
    // one piece of shapes that all have the record is that piece; with one that has none, the look
    let odd = format!("{}{GREY_LINE}", hex("123456"));
    let recorded = |id: u32| shape_of(id, &of_card(""), SIX, &odd);
    let fix = |shapes: [String; 2]| {
        let found = told(&[CARD, BANNER], &[shapes.concat()]);
        entries(&found, "shapes")[0]["fix"]["items"][0].clone()
    };
    assert_eq!(fix([recorded(2), recorded(3)])["fill"], "bg1");
    for shapes in [[recorded(2), shape(3, &odd)], [shape(2, &odd), recorded(3)]] {
        let fix = fix(shapes);
        assert_eq!((&fix["look"], fix.get("fill")), (&json!("card"), None));
    }
}

#[test]
fn a_shape_like_no_look_is_told_by_its_first_piece_in_none_and_a_fixed_theme_colour_as_one() {
    let deck = Deck::read(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()).unwrap();
    let colours = deck.design().unwrap().colours;
    let accent = colours.iter().find(|(slot, _)| *slot == "accent2").unwrap();
    let fill = hex(accent.1.trim_start_matches('#'));
    let slide = [shape(2, &format!("{fill}{NO_LINE}"))];
    let found = told(&[CARD], &slide);
    let shape = &entries(&found, "shapes")[0];
    assert_eq!(shape["has"], format!("fill {}", accent.1.to_uppercase()));
    assert_eq!(shape["fixed"], "accent2");
    assert_eq!(shape.get("like"), None);
    // a look of that theme colour is the one it is like
    let found = told(&[CARD, ("panel", "fill accent2")], &slide);
    let shape = &entries(&found, "shapes")[0];
    assert_eq!(
        (&shape["like"], &shape["not"]),
        (&json!("panel"), &json!("fill accent2"))
    );
    assert_eq!(shape["fix"]["items"][0]["look"], "panel");
}

#[test]
fn more_than_three_shapes_alone_are_one_number_and_freeforms_too() {
    let odd = |id: u32| shape(id, &format!("{}{NO_LINE}", hex(&format!("1234{id:02}"))));
    let path = |id: u32| {
        let preset = format!(r#"<a:prstGeom prst="roundRect"><a:avLst>{SIX}</a:avLst></a:prstGeom>"#);
        odd(id).replace(&preset, r#"<a:custGeom><a:pathLst><a:path w="1" h="1"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:close/></a:path></a:pathLst></a:custGeom>"#)
    };
    let few: String = (2..5).map(odd).collect();
    assert_eq!(entries(&told(&[CARD], &[few]), "shapes").len(), 3);
    let many: String = (2..6).map(odd).chain((6..8).map(path)).collect();
    let found = told(&[CARD], &[many]);
    let expected = json!([{"single": 4, "slides": [1]}, {"freeforms": 2, "slides": [1]}]);
    assert_eq!(found["shapes"], expected);
    assert!(said(&found).ends_with("6 shape(s)"), "{}", said(&found));
}

#[test]
fn tables_in_another_style_are_told_by_its_name_and_none() {
    let medium = "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>";
    let light = "<a:tableStyleId>{9D7B030F-B1BA-407E-8D8B-5F3A1F0E8B3D}</a:tableStyleId>";
    let plain = |_, _| String::new();
    let slides = [
        [table(2, medium, plain), table(3, "", plain)].concat(),
        [table(2, "", plain), table(3, light, plain)].concat(),
    ];
    let found = told(&[], &slides);
    let tables = entries(&found, "tables");
    assert_eq!(tables.len(), 2, "{found}");
    assert_eq!((&tables[0]["style"], &tables[0]["count"]), (&json!("none"), &json!(2)));
    assert_eq!(
        tables[0]["fix"],
        "ppt_edit_table set_style Medium Style 2 - Accent 1, on each"
    );
    assert_eq!(tables[1]["fix"]["style"], "Medium Style 2 - Accent 1");
    assert_eq!(tables[1]["fix"]["target"], tables[1]["at"][0]);
    assert_eq!(entries(&found, "cells").len(), 0);
}

#[test]
fn cells_are_told_by_what_they_state_a_column_as_one_and_what_their_style_gives_not() {
    let medium = "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>";
    let accent = r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#;
    let border = r#"<a:lnB w="12700"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:lnB>"#;
    let cell = |r: usize, c: usize| match (r, c) {
        // the header's own fill is what the style gives it
        (0, _) => accent.to_owned(),
        (_, 2) => hex("F7DC6F"),
        (1, 0) => border.to_owned(),
        _ => String::new(),
    };
    let found = told(&[], &[table(2, medium, cell)]);
    let cells = entries(&found, "cells");
    assert_eq!(cells.len(), 2, "{found}");
    assert_eq!(cells[0]["own"], "fill #F7DC6F");
    assert_eq!((&cells[0]["cells"], &cells[0]["tables"]), (&json!(3), &json!(1)));
    assert!(cells[0]["at"][0].as_str().unwrap().ends_with(".2 column 2"));
    assert_eq!(cells[1]["own"], "borders #C00000 1");
    assert!(cells[1]["at"][0].as_str().unwrap().ends_with(".2/cell1,0"));
    // each with the call that gives it back to the style
    let table = cells[1]["at"][0].as_str().unwrap().trim_end_matches("/cell1,0");
    assert_eq!(
        cells[0]["fix"],
        json!({"tool": "ppt_edit_table", "target": table, "action": "format_cells",
            "rows": [1, 2, 3], "columns": [2], "fill": "inherit"})
    );
    assert_eq!(
        cells[1]["fix"],
        json!({"tool": "ppt_edit_table", "target": table, "action": "format_cells", "rows": [1], "columns": [0],
            "borders": [{"side": "bottom", "width": 0, "color": "inherit"}]})
    );
}

#[test]
fn cells_no_one_call_gives_back_alone_are_told_the_call_in_words() {
    let medium = "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>";
    let line = |name: &str, colour: &str| {
        let fill = hex(colour);
        format!(r#"<a:{name} w="12700">{fill}</a:{name}>"#)
    };
    let fixes = |slides: &[String]| -> Vec<Value> {
        let found = told(&[], slides);
        entries(&found, "cells")
            .iter()
            .map(|cell| cell["fix"].clone())
            .collect()
    };
    let (fill, border) = (
        json!("ppt_edit_table format_cells fill inherit, on those cells"),
        json!("ppt_edit_table format_cells borders color inherit, on those cells"),
    );
    // two cells across, the other two in another colour
    let crossed = |r: usize, c: usize| match (r, c) {
        (1, 0) | (2, 1) => hex("F7DC6F"),
        (1, 1) | (2, 0) => hex("123456"),
        _ => String::new(),
    };
    assert_eq!(fixes(&[table(2, medium, crossed)]), [fill.clone(), fill.clone()]);
    // across with nothing between: one call does it
    let apart = |r: usize, c: usize| match (r, c) {
        (1, 0) | (2, 1) => hex("F7DC6F"),
        _ => String::new(),
    };
    assert_eq!(fixes(&[table(2, medium, apart)])[0]["columns"], json!([0, 1]));
    // in two tables
    let one = |r: usize, _: usize| match r {
        1 => hex("F7DC6F"),
        _ => String::new(),
    };
    assert_eq!(fixes(&[table(2, medium, one) + &table(3, medium, one)]), [fill]);
    // another line on the other side of the edge
    let edge = |r: usize, c: usize| match (r, c) {
        (1, 0) => line("lnB", "C00000"),
        (2, 0) => line("lnT", "2E7D32"),
        _ => String::new(),
    };
    assert_eq!(fixes(&[table(2, medium, edge)]), [border.clone(), border]);
    // every side of every cell
    let all = |_: usize, _: usize| ["lnL", "lnR", "lnT", "lnB"].map(|name| line(name, "C00000")).concat();
    let every = fixes(&[table(2, medium, all)]);
    assert_eq!(
        every[0]["borders"],
        json!([{"side": "all", "width": 0, "color": "inherit"}])
    );
    assert_eq!((every[0].get("rows"), every[0].get("columns")), (None, None));
}

#[test]
fn a_deck_without_looks_tells_its_commonest_formats_in_a_looks_words() {
    let card = format!("{WHITE}{GREY_LINE}");
    let slide: String = (2..5)
        .map(|id| shape(id, &card))
        .chain((5..7).map(|id| shape(id, &hex("123456"))))
        .collect();
    let found = told(&[], &[slide]);
    let expected = json!({"looks": "none", "commonest": [
        {"look": "fill bg1; line #DDE5DF 0.75; corner 6", "count": 3, "slides": [1]}]});
    assert_eq!(found["shapes"], expected);
    assert_eq!(said(&found), ", nothing off the template; the deck has no looks");
    assert_eq!(told(&[], &[String::new()])["shapes"], json!({"looks": "none"}));
}

#[test]
fn a_reply_keeps_its_size() {
    let pair = |n: u32| {
        let looks = format!("{}{NO_LINE}", hex(&format!("1234{n:02}")));
        [shape(2 * n, &looks), shape(2 * n + 1, &looks)].concat()
    };
    let found = told(&[CARD], &[(10..30).map(pair).collect()]);
    assert_eq!(entries(&found, "shapes").len(), ENTRIES);
    assert_eq!(found["shapes_left_out"], 8);
    assert!(said(&found).contains("at least"), "{}", said(&found));
}

#[test]
fn of_two_looks_it_is_as_like_the_first_in_the_list_is_told() {
    let slide = [shape(2, &format!("{WHITE}{}", GREY_LINE.replace("DDE5DF", "000000")))];
    let (one, two) = (
        ("one", "fill bg1; line #DDE5DF 0.75"),
        ("two", "fill bg1; line accent1 2"),
    );
    for (looks, first) in [([one, two], "one"), ([two, one], "two")] {
        assert_eq!(entries(&told(&looks, &slide), "shapes")[0]["like"], first);
    }
}

/// A table whose second column says `values`, each filled `fills`, keeping the scale `Score`.
fn scores(values: [&str; 3], fills: [&str; 3]) -> String {
    let medium = "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>";
    let cell = |r: usize, c: usize| match (r, c) {
        (1.., 1) => hex(fills[r - 1]),
        _ => String::new(),
    };
    let mut xml = table(2, medium, cell);
    for (value, fill) in values.iter().zip(fills) {
        // (each fill once more, from the first cell that says nothing yet)
        let empty = format!("<a:p/></a:txBody><a:tcPr>{}", hex(fill));
        let said = empty.replace("<a:p/>", &format!("<a:p><a:r><a:t>{value}</a:t></a:r></a:p>"));
        xml = xml.replacen(&empty, &said, 1);
    }
    scaled(&xml, "Score")
}

#[test]
fn cells_coloured_by_a_scale_are_its_own_line_and_count_as_nothing_off() {
    let found = told(&[], &[scores(["2", "7", "9"], ["F4B6B6", "A8D8B0", "A8D8B0"])]);
    assert_eq!(found["scales"], json!([{"scale": "Score", "cells": 3, "slides": [1]}]));
    assert_eq!(entries(&found, "cells").len(), 0, "{found}");
    assert_eq!(said(&found), ", nothing off the template; the deck has no looks");
}

#[test]
fn a_cell_of_another_value_than_its_colour_s_is_told_with_the_scale() {
    // 7 with the colour of 2; a colour the scale does not have
    let found = told(&[], &[scores(["2", "7", "9"], ["F4B6B6", "F4B6B6", "123456"])]);
    assert_eq!(found["scales"][0]["cells"], 1, "{found}");
    let cells = entries(&found, "cells");
    assert_eq!(cells.len(), 2, "{found}");
    let of = |own: &str| cells.iter().find(|cell| cell["own"] == own).unwrap();
    let other = of("fill #F4B6B6");
    assert_eq!((&other["scale"], &other["cells"]), (&json!("Score"), &json!(1)));
    assert!(other["at"][0].as_str().unwrap().ends_with("/cell2,1"));
    assert!(other["fix"].as_str().unwrap().contains("style_by_value with Score"));
    let own = of("fill #123456");
    assert_eq!((own.get("scale"), &own["fix"]["fill"]), (None, &json!("inherit")));
    assert_eq!(
        (&own["fix"]["rows"], &own["fix"]["columns"]),
        (&json!([3]), &json!([1]))
    );
}

#[test]
fn a_record_of_a_scale_that_cannot_be_read_hides_nothing() {
    let xml = scores(["2", "7", "9"], ["F4B6B6", "A8D8B0", "A8D8B0"]).replace("&quot;steps&quot;", "&quot;no&quot;");
    let found = told(&[], &[xml]);
    assert_eq!(found.get("scales"), None);
    assert_eq!(entries(&found, "cells").len(), 2, "{found}");
}

#[test]
fn a_shape_with_a_look_coloured_by_a_scale_is_held_against_the_rest_of_the_look() {
    let red = |line: &str| format!("{}{line}", hex("F4B6B6"));
    let worn = |id: u32, line: &str| shape_of(id, &of_card("fill"), SIX, &red(line));
    let slide = [
        scaled(&saying(&worn(2, GREY_LINE), "2"), "Score"),
        // one never given a look
        scaled(&saying(&shape(3, &red(GREY_LINE)), "3"), "Score"),
        // another line as well
        scaled(&saying(&worn(4, NO_LINE), "4"), "Score"),
        // the colour of another value
        scaled(&saying(&worn(5, GREY_LINE), "8"), "Score"),
    ]
    .concat();
    let found = told(&[CARD], &[slide]);
    assert_eq!(
        found["scales"],
        json!([{"scale": "Score", "shapes": 3, "slides": [1]}]),
        "{found}"
    );
    let shapes = entries(&found, "shapes");
    assert_eq!(shapes.len(), 2, "{found}");
    let of = |but: &str| shapes.iter().find(|shape| shape["but"] == but).unwrap();
    let line = of("line none");
    // (not the look whole, which would take the colour away)
    assert_eq!(line["fix"]["items"][0].get("look"), None, "{found}");
    assert!(line["fix"]["items"][0].get("line").is_some(), "{found}");
    let other = of("fill #F4B6B6");
    assert_eq!(other["scale"], "Score");
    assert!(other["fix"].as_str().unwrap().contains("style_by_value"));
}

#[test]
fn a_shape_coloured_by_a_scale_in_a_group_follows_it_and_is_no_format_of_a_deck_without_looks() {
    let tile = |id: u32| scaled(&saying(&shape(id, &hex("A8D8B0")), "6"), "Score");
    let tiles: String = (3..7).map(tile).collect();
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="2" name="Tiles"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{tiles}</p:grpSp>"#
    );
    let found = told(&[], &[group]);
    assert_eq!(found["scales"][0]["shapes"], 4, "{found}");
    assert_eq!(found["shapes"], json!({"looks": "none"}));
}

#[test]
fn of_two_scales_with_one_colour_the_one_that_fits_the_value_is_named() {
    // (Other, the newer, gives the red from 5 and no value below it)
    let other = |xml: &str| {
        let xml = scaled(xml, "Other");
        let (head, tail) = xml.rsplit_once("<uvs:scale").unwrap();
        let (own, tail) = tail.split_once("/>").unwrap();
        let own = own
            .replace("&quot;min&quot;:5", "&quot;min&quot;:50")
            .replace("&quot;min&quot;:0", "&quot;min&quot;:20");
        format!("{head}<uvs:scale{own}/>{tail}")
    };
    let tile = |id: u32, text: &str| other(&scaled(&saying(&shape(id, &hex("F4B6B6")), text), "Score"));
    let found = told(&[], &[[tile(2, "3"), tile(3, "30"), tile(4, "9")].concat()]);
    let scales = json!([
        {"scale": "Score", "shapes": 1, "slides": [1]},
        {"scale": "Other", "shapes": 1, "slides": [1]},
    ]);
    assert_eq!(found["scales"], scales, "{found}");
}
