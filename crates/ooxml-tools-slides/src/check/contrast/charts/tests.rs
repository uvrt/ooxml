//! A chart's and a diagram's texts held to what is drawn behind them, on made-up charts.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use crate::call::DeckCall;
use crate::check::contrast::{Contrast, Found, Weigher};
use crate::minimum::MinContrast;
use ooxml_base::Cancel;
use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use serde_json::{json, Map, Value};
use std::sync::Arc;

const SAMPLE: &[u8] = include_bytes!("../../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const SMARTART: &[u8] = include_bytes!(
    "../../../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx"
);
const XMLNS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const CHART: &str = "ppt/charts/chart1.xml";

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn solid(hex: &str) -> String {
    format!(r#"<a:solidFill><a:srgbClr val="{hex}"/></a:solidFill>"#)
}

fn filled(hex: &str) -> String {
    format!("<c:spPr>{}</c:spPr>", solid(hex))
}

/// Text properties: 10 pt in `hex`.
fn text(hex: &str) -> String {
    format!(
        r#"<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1000">{}</a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#,
        solid(hex)
    )
}

/// A series numbered `index`, its look `look`, its labels `at` in `hex` (none: no labels), their
/// box `boxed`.
fn series(index: usize, look: &str, labels: Option<(&str, &str, &str)>, values: &[f64]) -> String {
    let points = |of: &dyn Fn(usize) -> String| -> String {
        (0..values.len())
            .map(|i| format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, of(i)))
            .collect()
    };
    let count = values.len();
    let names = points(&|i| format!("C{i}"));
    let numbers = points(&|i| values[i].to_string());
    let labels = labels.map_or_else(String::new, |(at, hex, boxed)| {
        format!(
            r#"<c:dLbls>{boxed}{}<c:dLblPos val="{at}"/><c:showVal val="1"/></c:dLbls>"#,
            text(hex)
        )
    });
    format!(
        r#"<c:ser><c:idx val="{index}"/><c:order val="{index}"/><c:tx><c:v>S{index}</c:v></c:tx>{look}{labels}<c:cat><c:strLit><c:ptCount val="{count}"/>{names}</c:strLit></c:cat><c:val><c:numLit><c:ptCount val="{count}"/>{numbers}</c:numLit></c:val></c:ser>"#
    )
}

/// The axes, their labels in `hex`.
fn axes(hex: &str) -> String {
    let text = text(hex);
    format!(
        r#"<c:catAx><c:axId val="1"/><c:delete val="0"/><c:axPos val="b"/>{text}<c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:delete val="0"/><c:axPos val="l"/>{text}<c:crossAx val="1"/></c:valAx>"#
    )
}

/// A column chart of `series`, its axes `axes`, then `rest` of the chart and `area` of its space.
fn columns(series: &str, axes: &str, rest: &str, area: &str) -> String {
    space(
        &format!(
            r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>{series}<c:gapWidth val="20"/><c:axId val="1"/><c:axId val="2"/></c:barChart>{axes}"#
        ),
        rest,
        area,
    )
}

fn space(plot: &str, rest: &str, area: &str) -> String {
    format!(
        r#"<c:chartSpace {XMLNS}><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>{plot}</c:plotArea>{rest}</c:chart>{area}</c:chartSpace>"#
    )
}

/// The sample, its first slide the chart `chart` alone over `background`.
fn deck(chart: &str, background: &str) -> Deck {
    let slide = format!(
        r#"<p:sld {XMLNS}><p:cSld><p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="600000" y="600000"/><a:ext cx="6000000" cy="4000000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rId9"/></a:graphicData></a:graphic></p:graphicFrame></p:spTree></p:cSld></p:sld>"#,
        solid(background)
    );
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/></Relationships>"#;
    let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
    let types = String::from_utf8(package.read("[Content_Types].xml").unwrap().unwrap().to_vec()).unwrap();
    let types = types.replacen(
        "<Override ",
        r#"<Override PartName="/ppt/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/><Override "#,
        1,
    );
    let package = package
        .with_bytes("[Content_Types].xml", Arc::from(types.into_bytes()))
        .with_bytes("ppt/slides/slide1.xml", Arc::from(slide.into_bytes()))
        .with_bytes("ppt/slides/_rels/slide1.xml.rels", Arc::from(rels.as_bytes()))
        .with_bytes(CHART, Arc::from(chart.as_bytes()));
    Deck::read(package).unwrap()
}

fn found(deck: &Deck) -> Found {
    let given = Map::new();
    let call = DeckCall::bare(deck, "check", &given);
    let weigher = Weigher::new(deck, call.measuring(), MinContrast::of(4.5), None, &Never);
    weigher.slide(&deck.slides()[0])
}

/// What is told of the chart over `background`, each as `(part, count, of, behind)`.
fn told(chart: &str, background: &str) -> Vec<(String, usize, usize, String)> {
    let found = found(&deck(chart, background));
    assert!(found.unknown.is_empty(), "{:?}", found.unknown);
    let short = |c: &Contrast| (c.part.clone(), c.count, c.of, c.behind.clone());
    found.measured.iter().map(short).collect()
}

fn entry(part: &str, count: usize, of: usize, behind: &str) -> (String, usize, usize, String) {
    (part.to_owned(), count, of, behind.to_owned())
}

const DARK: &str = "1F3864";
const PALE: &str = "DCE6F2";
const WHITE: &str = "FFFFFF";
const BLACK: &str = "000000";
const VALUES: [f64; 3] = [30.0, 28.0, 32.0];

#[test]
fn a_data_label_is_held_to_its_bar() {
    let one = |fill: &str, hex: &str| {
        let bars = series(0, &filled(fill), Some(("ctr", hex, "")), &VALUES);
        told(&columns(&bars, &axes(BLACK), "", ""), WHITE)
    };
    assert_eq!(one(DARK, WHITE), []);
    assert_eq!(one(PALE, WHITE), [entry("label:0/0", 3, 3, "#DCE6F2")]);
    assert_eq!(one(DARK, BLACK), [entry("label:0/0", 3, 3, "#1F3864")]);
}

#[test]
fn alike_texts_are_one_entry_and_some_of_a_part_say_of_how_many() {
    let labels = |hex| Some(("ctr", hex, ""));
    let one_dark = format!(r#"{}<c:dPt><c:idx val="1"/>{}</c:dPt>"#, filled(PALE), filled(DARK));
    let bars = series(0, &filled(PALE), labels(BLACK), &VALUES) + &series(1, &one_dark, labels(BLACK), &VALUES);
    let deck = deck(&columns(&bars, &axes("D9D9D9"), "", ""), WHITE);
    let found = found(&deck);
    let json: Vec<Value> = found.measured.iter().map(|c| Value::Object(c.to_json())).collect();
    let dark = json.iter().find(|e| e["part"] == "label:1/1").unwrap();
    assert_eq!((&dark["count"], &dark["of"]), (&json!(1), &json!(6)));
    // black reads on the pale bars, white on the dark one, no colour on both
    assert_eq!(dark.get("fix"), None);
    let names = json.iter().find(|e| e["part"] == "axis:category").unwrap();
    assert_eq!(
        *names,
        json!({"shape": "256.4", "part": "axis:category", "count": 3, "text": "C0", "color": "#D9D9D9", "behind": "#FFFFFF",
               "ratio": 1.41, "over": "background",
               "fix": {"action": "set_text_style", "target": "256.4", "part": "axis_labels", "style": {"color": "text1", "size": 10}}})
    );
    assert!(json.iter().any(|e| e["part"] == "axis:value"), "{json:?}");
    assert_eq!(json.len(), 3);
}

#[test]
fn a_label_partly_on_its_bar_is_held_to_all_that_lies_behind_it() {
    // a bar too low for its label: the label's foot on the dark bar, its head on the white slide
    let bars = series(0, &filled(DARK), Some(("inBase", WHITE, "")), &[30.0, 1.0, 32.0]);
    let part = told(&columns(&bars, &axes(BLACK), "", ""), WHITE);
    assert_eq!(part, [entry("label:0/1", 1, 3, "#FFFFFF")]);
}

#[test]
fn a_slice_and_a_see_through_bar_are_what_is_drawn() {
    let point = |i: usize, hex: &str| format!(r#"<c:dPt><c:idx val="{i}"/>{}</c:dPt>"#, filled(hex));
    let slices = point(0, DARK) + &point(1, PALE) + &point(2, DARK);
    let pie = series(0, &slices, Some(("ctr", WHITE, "")), &VALUES);
    let pie = space(
        &format!(r#"<c:pieChart><c:varyColors val="1"/>{pie}</c:pieChart>"#),
        "",
        "",
    );
    assert_eq!(told(&pie, WHITE), [entry("label:0/1", 1, 3, "#DCE6F2")]);
    // half of black over white, and over the dark slide
    let half =
        r#"<c:spPr><a:solidFill><a:srgbClr val="000000"><a:alpha val="50000"/></a:srgbClr></a:solidFill></c:spPr>"#;
    let bars = series(0, half, Some(("ctr", WHITE, "")), &VALUES);
    let see_through = |hex: &str| columns(&bars, &axes(hex), "", "");
    assert_eq!(told(&see_through(BLACK), WHITE), [entry("label:0/0", 3, 3, "#808080")]);
    assert_eq!(told(&see_through(WHITE), "202020"), []);
}

#[test]
fn a_chart_with_no_fill_shows_the_slide_and_its_area_and_a_legends_box_hide_it() {
    let legend = |boxed: &str| format!(r#"<c:legend><c:legendPos val="b"/>{boxed}{}</c:legend>"#, text(BLACK));
    let bars = series(0, &filled(DARK), None, &VALUES);
    let chart = |boxed: &str, area: &str| columns(&bars, &axes(WHITE), &legend(boxed), area);
    let only = [entry("legend:0", 1, 1, "#202020")];
    assert_eq!(told(&chart("", ""), "202020"), only);
    assert_eq!(told(&chart("", &filled("202020")), WHITE), only);
    // the box its legend states, which PowerPoint draws beneath it
    assert_eq!(told(&chart(&filled(WHITE), ""), "202020"), []);
    let labelled = |boxed: &str| series(0, &filled(PALE), Some(("ctr", WHITE, boxed)), &VALUES);
    assert_eq!(told(&columns(&labelled(&filled(DARK)), "", "", ""), WHITE), []);
}

#[test]
fn a_good_chart_has_nothing_to_say_and_one_not_laid_out_is_one_entry() {
    let bars: String = (0..5)
        .map(|i| series(i, &filled(DARK), Some(("ctr", WHITE, "")), &VALUES))
        .collect();
    let legend = r#"<c:legend><c:legendPos val="r"/></c:legend>"#;
    assert_eq!(told(&columns(&bars, &axes(BLACK), legend, ""), WHITE), []);
    let found = found(&deck(&space("", "", ""), WHITE));
    assert_eq!(found.measured, []);
    let unknown: Vec<Value> = found.unknown.iter().map(|c| Value::Object(c.to_json())).collect();
    assert_eq!(
        unknown,
        [json!({"shape": "256.4", "text": "the chart's own text", "behind": "unknown", "over": "chart"})]
    );
}

/// The deck of two diagrams with their drawings, the first's part `part` changed.
fn diagrams(part: &str, change: impl Fn(&str) -> String) -> Deck {
    let package = Package::open(Arc::from(SMARTART), &Limits::default()).unwrap();
    let before = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let after = change(&before);
    assert_ne!(before, after);
    Deck::read(package.with_bytes(part, Arc::from(after.into_bytes()))).unwrap()
}

#[test]
fn a_diagrams_texts_are_held_to_its_stored_drawing_and_one_without_is_unknown() {
    let drawing = "ppt/diagrams/drawing1.xml";
    // the shapes' blue made pale under their white text
    let pale = diagrams(drawing, |xml| {
        xml.replace(r#"<a:schemeClr val="accent1">"#, r#"<a:schemeClr val="bg1">"#)
    });
    let low = found(&pale);
    let first = &low.measured[0];
    assert_eq!(
        (first.shape.as_str(), first.over.as_str(), first.count, first.of),
        ("256.3", "diagram", 3, 3)
    );
    assert_eq!((first.ratio, first.fix.as_ref()), (Some(1.0), None));
    let undrawn = diagrams("ppt/slides/_rels/slide1.xml.rels", |xml| {
        let end = r#"Target="../diagrams/drawing1.xml"/>"#;
        let at = xml.find(end).unwrap();
        let start = xml[..at].rfind("<Relationship ").unwrap();
        xml.replace(&xml[start..at + end.len()], "")
    });
    let unknown = found(&undrawn).unknown;
    assert_eq!((unknown.len(), unknown[0].over.as_str()), (1, "diagram"));
}

/// A label of three runs in three colours: its entry quotes the run it is about; one of a symbol
/// alone names the symbol.
#[test]
fn a_label_of_several_colours_quotes_the_run_that_cannot_be_read() {
    let run = |words: &str, hex: &str| {
        format!(
            r#"<a:r><a:rPr lang="en-US" sz="1000">{}</a:rPr><a:t>{words}</a:t></a:r>"#,
            solid(hex)
        )
    };
    let label = |i: usize, runs: &str| {
        format!(
            r#"<c:dLbl><c:idx val="{i}"/><c:tx><c:rich><a:bodyPr/><a:p>{runs}</a:p></c:rich></c:tx><c:dLblPos val="ctr"/><c:showVal val="1"/></c:dLbl>"#
        )
    };
    let three = run("Up ", BLACK) + &run("by ", "404040") + &run("nine", "F0F0F0");
    let boxed = label(0, &three) + &label(1, &run("▲", "F0F0F0"));
    let bars = series(0, &filled(PALE), Some(("ctr", BLACK, &boxed)), &VALUES);
    let found = found(&deck(&columns(&bars, &axes(BLACK), "", ""), WHITE));
    let json: Vec<Value> = found.measured.iter().map(|c| Value::Object(c.to_json())).collect();
    assert_eq!(json.len(), 2, "{json:?}");
    let part = |name: &str| json.iter().find(|e| e["part"] == name).unwrap();
    assert_eq!(part("label:0/0")["text"], "nine", "{json:?}");
    assert_eq!(part("label:0/1")["symbol"], "▲", "{json:?}");
    assert_eq!(part("label:0/1").get("text"), None);
}
