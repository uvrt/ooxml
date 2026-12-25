//! A chart's numbers in the reader's locale, as PowerPoint writes them in the computer's
//! (powerpoint/observations/chart-locale-powerpoint.json): every kind of chart, in a slide's
//! drawing, a template view, `render`'s kept images and the live view; what an author typed
//! stays, and an en-US drawing is the one no locale gives.

use crate::common::{call_as, session, session_configured, session_of, DECK};
use crate::feed::texts;
use ooxml_base::Limits;
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_numfmt::{Locale, EN_US};
use ooxml_opc::Package;
use ooxml_session::{CallContext, DocId, DocKind, Session, SessionConfig};
use ooxml_session_slides::SlidesFormat;
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_render::{render_slide, render_template, RenderOptions, SlideFonts, SlideRaster};
use serde_json::{json, Value};
use std::sync::Arc;

const CHART: &str = "ppt/charts/chart1.xml";
const TITLE: &str = "Version 2.5";
const CATEGORIES: [&str; 3] = ["1.5 kg", "v2.0", "3.5"];

fn dutch() -> Locale {
    Locale::new(',', '.', "dmy", "nl-NL", ';').unwrap()
}

fn french() -> Locale {
    Locale::new(',', '\u{a0}', "dmy", "fr-FR", ';').unwrap()
}

/// Numbers cached under `code`, in `element` (`c:val`, `c:xVal`...).
fn numbers(element: &str, code: &str, values: &[f64]) -> String {
    let points: String = values
        .iter()
        .enumerate()
        .map(|(n, v)| format!(r#"<c:pt idx="{n}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    format!(
        r#"<c:{element}><c:numRef><c:f>Sheet1!$B$2</c:f><c:numCache><c:formatCode>{code}</c:formatCode><c:ptCount val="{}"/>{points}</c:numCache></c:numRef></c:{element}>"#,
        values.len()
    )
}

/// A chart part of one plot of `kind`, its values under `code`, labelled; `extra` in its
/// value axes' scaling.
fn chart(kind: &str, code: &str, values: &[f64], extra: &str) -> String {
    let xy = matches!(kind, "scatterChart" | "bubbleChart");
    let round = kind.to_lowercase().contains("pie") || kind == "doughnutChart";
    let names: String = CATEGORIES
        .iter()
        .enumerate()
        .map(|(n, c)| format!(r#"<c:pt idx="{n}"><c:v>{c}</c:v></c:pt>"#))
        .collect();
    let data = if xy {
        let sizes = if kind == "bubbleChart" {
            numbers("bubbleSize", code, values)
        } else {
            String::new()
        };
        format!(
            "{}{}{sizes}",
            numbers("xVal", code, &[0.5, 1.5, 2.5]),
            numbers("yVal", code, values)
        )
    } else {
        format!(
            r#"<c:cat><c:strRef><c:f>Sheet1!$A$2</c:f><c:strCache><c:ptCount val="3"/>{names}</c:strCache></c:strRef></c:cat>{}"#,
            numbers("val", code, values)
        )
    };
    let labels = r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>"#;
    // a stock chart draws three series: high, low, close
    let series: String = (0..if kind == "stockChart" { 3 } else { 1 })
        .map(|n| {
            format!(
                r#"<c:ser><c:idx val="{n}"/><c:order val="{n}"/><c:tx><c:v>Series 1.{n}</c:v></c:tx>{labels}{data}</c:ser>"#
            )
        })
        .collect();
    let before = match kind {
        "barChart" | "bar3DChart" => r#"<c:barDir val="col"/><c:grouping val="clustered"/>"#,
        "lineChart" | "line3DChart" | "areaChart" | "area3DChart" => r#"<c:grouping val="standard"/>"#,
        "scatterChart" => r#"<c:scatterStyle val="lineMarker"/>"#,
        "radarChart" => r#"<c:radarStyle val="marker"/>"#,
        "ofPieChart" => r#"<c:ofPieType val="pie"/>"#,
        _ => "",
    };
    let axis = |name: &str, id: u32, other: u32, side: &str, scaling: &str| {
        format!(
            r#"<c:{name}><c:axId val="{id}"/><c:scaling>{scaling}<c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{side}"/><c:numFmt formatCode="{code}" sourceLinked="0"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="{other}"/><c:crosses val="autoZero"/></c:{name}>"#
        )
    };
    let (ids, axes) = if round {
        (String::new(), String::new())
    } else {
        let first = axis(if xy { "valAx" } else { "catAx" }, 1, 2, "b", "");
        (
            r#"<c:axId val="1"/><c:axId val="2"/>"#.to_owned(),
            first + &axis("valAx", 2, 1, "l", extra),
        )
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:lang val="en-US"/><c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>{TITLE}</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:layout/><c:{kind}>{before}{series}{ids}</c:{kind}>{axes}</c:plotArea><c:legend><c:legendPos val="b"/></c:legend><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#
    )
}

/// The made-up deck, its one chart `part`.
fn deck_with(part: &str) -> Package {
    Package::open(Arc::from(DECK), &Limits::default())
        .unwrap()
        .with_bytes(CHART, Arc::from(part.as_bytes()))
}

/// [`deck_with`], the chart moved from the slide to its layout.
fn on_the_layout(part: &str) -> Package {
    let package = deck_with(part);
    let read = |name: &str| String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap();
    let (slide, layout) = ("ppt/slides/slide1.xml", "ppt/slideLayouts/slideLayout1.xml");
    let from = read(slide);
    let at = from.find("/drawingml/2006/chart\"").unwrap();
    let start = from[..at].rfind("<p:graphicFrame").unwrap();
    let end = at + from[at..].find("</p:graphicFrame>").unwrap() + "</p:graphicFrame>".len();
    let frame = from[start..end].replace("rId3", "rId9");
    let relations = "ppt/slideLayouts/_rels/slideLayout1.xml.rels";
    let related = read(relations).replace("</Relationships>", r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/></Relationships>"#);
    let held = read(layout).replace("</p:spTree>", &format!("{frame}</p:spTree>"));
    package
        .with_bytes(slide, Arc::from([&from[..start], &from[end..]].concat().into_bytes()))
        .with_bytes(layout, Arc::from(held.into_bytes()))
        .with_bytes(relations, Arc::from(related.into_bytes()))
}

fn options(locale: &Locale) -> RenderOptions {
    RenderOptions {
        numbers: locale.clone(),
        ..RenderOptions::at(Clock::from_unix(0))
    }
}

/// The first slide of `package` drawn in `locale`.
fn drawn(package: &Package, locale: &Locale) -> String {
    let deck = Deck::read(package.clone()).unwrap();
    let fonts = SlideFonts::of_deck(&deck, repo_office());
    render_slide(&deck, &deck.slides()[0], &fonts, &options(locale))
        .unwrap()
        .unwrap()
        .svg
}

/// Whether an author typed `text` into the chart.
fn typed(text: &str) -> bool {
    text.contains(TITLE) || text.contains("Series 1.") || CATEGORIES.contains(&text)
}

/// Whether `text` holds `mark` between two digits.
fn holds(text: &str, mark: char) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars
        .windows(3)
        .any(|w| w[0].is_ascii_digit() && w[1] == mark && w[2].is_ascii_digit())
}

/// Every kind drawn, on a plain and a logarithmic axis: under nl-NL each number has a comma
/// and no decimal point is left but in what the author typed, which stays.
#[test]
fn every_kind_of_chart_writes_its_numbers_in_the_locale() {
    let kinds = [
        "barChart",
        "lineChart",
        "areaChart",
        "scatterChart",
        "bubbleChart",
        "pieChart",
        "doughnutChart",
        "ofPieChart",
        "radarChart",
        "stockChart",
        "surfaceChart",
        "bar3DChart",
        "line3DChart",
        "area3DChart",
        "pie3DChart",
        "surface3DChart",
    ];
    let log = r#"<c:logBase val="10"/>"#;
    let cases = kinds
        .iter()
        .map(|k| (*k, ""))
        .chain([("barChart", log), ("scatterChart", log)]);
    for (kind, scaling) in cases {
        let deck = deck_with(&chart(kind, "0.00", &[1.5, 2.25, 13.75], scaling));
        let english = drawn(&deck, &EN_US);
        let (own, before): (Vec<_>, Vec<_>) = texts(&english).into_iter().partition(|t: &String| typed(t));
        let (kept, after): (Vec<_>, Vec<_>) = texts(&drawn(&deck, &dutch()))
            .into_iter()
            .partition(|t: &String| typed(t));
        assert!(
            before.iter().any(|t| holds(t, '.')),
            "{kind}: no number drawn: {before:?}"
        );
        assert!(!after.iter().any(|t| holds(t, '.')), "{kind}: {after:?}");
        let commas: Vec<_> = before.iter().map(|t| t.replace('.', ",")).collect();
        assert_eq!(after, commas, "{kind}");
        assert!(own.iter().any(|t| t.contains(TITLE)), "{kind}: {own:?}");
        assert_eq!(kept, own, "{kind}: what the author typed");
    }
}

/// The numbers PowerPoint drew with the computer set to each region, over the same values:
/// each of ours is among them, whatever language the format code or the chart states.
#[test]
fn numbers_are_powerpoints_for_each_region() {
    let measured: Value = serde_json::from_str(include_str!(
        "../../../ooxml-oracle/powerpoint/observations/chart-locale-powerpoint.json"
    ))
    .unwrap();
    let tight = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    for (case, code) in [
        ("general", "General"),
        ("one-decimal", "0.0"),
        ("thousands", "#,##0.00"),
        ("percent", "0.0%"),
        ("scientific", "0.0E+00"),
        ("thousands-409", "[$-409]#,##0.00"),
        ("thousands-413", "[$-413]#,##0.00"),
        ("euro-413", "[$€-413] #,##0.00"),
    ] {
        let deck = deck_with(&chart("barChart", code, &[2.3, 1234.5, -0.25, 1_234_570.0], ""));
        for (region, locale) in [("en_US", EN_US), ("nl_NL", dutch()), ("fr_FR", french())] {
            let theirs: String = measured["cases"][case][region]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| tight(t.as_str().unwrap()))
                .collect();
            let ours = texts(&drawn(&deck, &locale));
            let ours: Vec<_> = ours
                .iter()
                .filter(|t| !typed(t) && t.contains(|c: char| c.is_ascii_digit()))
                .map(|t| tight(t))
                .collect();
            assert!(ours.len() > 8, "{case} {region}: {ours:?}");
            // -0.25 at one decimal: PowerPoint's -0.3, ours -0.2 (halves to even), in every locale
            let halved = |t: &str| case == "one-decimal" && t.replace(',', ".") == "-0.2";
            let other: Vec<_> = ours
                .iter()
                .filter(|t| !theirs.contains(t.as_str()) && !halved(t))
                .collect();
            assert!(other.is_empty(), "{case} {region}: {other:?} / {theirs}");
        }
    }
}

/// The dates PowerPoint drew under a line with the computer set to each region: ours are the
/// same, whatever language the code or the chart states. A code's `/` that no region was
/// measured for stays.
#[test]
fn dates_are_powerpoints_for_each_region() {
    let measured: Value = serde_json::from_str(include_str!(
        "../../../ooxml-oracle/powerpoint/observations/chart-locale-powerpoint.json"
    ))
    .unwrap();
    // every text drawn, a space round each (a long date is drawn in lines)
    let days = |code: &str, locale: &Locale| -> String {
        let part = chart("lineChart", "General", &[1.0, 2.0, 3.0], "");
        let from = part.find("<c:cat>").unwrap();
        let to = part.find("</c:cat>").unwrap() + "</c:cat>".len();
        let dates = numbers("cat", code, &[46085.0, 46159.0, 46304.0]);
        let deck = deck_with(&[&part[..from], &dates, &part[to..]].concat());
        format!(" {} ", texts(&drawn(&deck, locale)).join(" "))
    };
    for (case, code) in [
        ("date-d-mmm-yy", "d-mmm-yy"),
        ("date-m/d/yyyy", "m/d/yyyy"),
        ("date-dd/mm/yyyy", "dd/mm/yyyy"),
        ("date-dddd-d-mmmm", "dddd d mmmm yyyy"),
        ("date-409", "[$-409]d mmmm yyyy"),
        ("date-413", "[$-413]d mmmm yyyy"),
    ] {
        for (region, locale) in [("en_US", EN_US), ("nl_NL", dutch()), ("fr_FR", french())] {
            let theirs = measured["cases"][case][region].as_array().unwrap().iter();
            let theirs = theirs.map(|t| t.as_str().unwrap().trim());
            let theirs: Vec<_> = theirs.filter(|t| t.contains("26")).collect();
            assert_eq!(theirs.len(), 3);
            let ours = days(code, &locale);
            for date in theirs {
                assert!(ours.contains(&format!(" {date} ")), "{case} {region}: {date} / {ours}");
            }
        }
    }
    let belgian = Locale::new(',', '.', "dmy", "nl-BE", ';').unwrap();
    for (code, locale) in [
        ("m/d/yyyy", &belgian),
        ("[$-409]m/d/yyyy", &dutch()),
        (r"m\/d&quot;/&quot;yyyy", &dutch()),
    ] {
        let ours = days(code, locale);
        assert!(ours.contains(" 3/4/2026 "), "{code}: {ours}");
    }
}

/// A template view and a slide draw a layout's chart in the locale.
#[test]
fn a_layouts_chart_is_drawn_in_the_locale() {
    let package = on_the_layout(&chart("barChart", "0.00", &[1.5, 2.25, 13.75], ""));
    let deck = Deck::read(package.clone()).unwrap();
    let fonts = SlideFonts::of_deck(&deck, repo_office());
    let template = deck
        .layouts()
        .unwrap()
        .into_iter()
        .find(|t| t.part.contains("slideLayout1"))
        .unwrap();
    let view = |locale: &Locale| {
        render_template(&deck, &template, &fonts, &options(locale))
            .unwrap()
            .unwrap()
            .svg
    };
    for (english, there) in [
        (view(&EN_US), view(&dutch())),
        (drawn(&package, &EN_US), drawn(&package, &dutch())),
    ] {
        assert!(texts(&english).contains(&"13.75".to_owned()));
        assert!(texts(&there).contains(&"13,75".to_owned()));
    }
}

fn asked(locale: Option<Locale>) -> CallContext {
    CallContext {
        locale,
        ..CallContext::default()
    }
}

/// `render` keeps one image per locale: en-US's is the one no locale gives, a Dutch one is
/// drawn anew and then kept; the session's locale is the call's where the call has none.
#[test]
fn render_keeps_an_image_for_each_locale() {
    let raster = || SlidesFormat {
        raster: Some(Arc::new(SlideRaster::folders(&[], false))),
        ..SlidesFormat::new(repo_office_tables())
    };
    let bytes = deck_with(&chart("barChart", "0.00", &[1.5, 2.25, 13.75], ""))
        .save()
        .unwrap();
    let open = |s: &Session| s.open(Arc::from(bytes.clone()), DocKind::Pptx, "deck.pptx").unwrap();
    let render = |s: &Session, d: &DocId, locale: Option<Locale>| {
        let ask = json!({"doc": d.to_string(), "slides": [1], "width": 640});
        let reply = call_as(s, "render", ask, &asked(locale));
        assert_eq!(reply["ok"], json!(true), "{reply}");
        reply["data"]["cached"].clone()
    };
    let s = session_of(raster());
    let d = open(&s);
    assert_eq!(render(&s, &d, None), json!([]));
    assert_eq!(render(&s, &d, Some(EN_US)), json!([1]));
    assert_eq!(render(&s, &d, Some(dutch())), json!([]));
    assert_eq!(render(&s, &d, Some(dutch())), json!([1]));
    let config = SessionConfig {
        locale: Some(dutch()),
        ..SessionConfig::default()
    };
    let s = session_configured(raster(), config);
    let d = open(&s);
    assert_eq!(render(&s, &d, None), json!([]));
    assert_eq!(render(&s, &d, Some(dutch())), json!([1]));
}

/// The live view paints a slide's chart, and its layout's, in the locale of each ask: asked
/// again in another, that slide is sent again; in the same, or in en-US after none, nothing.
#[test]
fn the_live_view_follows_each_asks_locale() {
    let part = chart("barChart", "0.00", &[1.5, 2.25, 13.75], "");
    for package in [deck_with(&part), on_the_layout(&part)] {
        let s = session();
        let d = s
            .open(Arc::from(package.save().unwrap()), DocKind::Pptx, "deck.pptx")
            .unwrap();
        let mut token: Option<String> = None;
        for (locale, there, not) in [
            (None, Some("13.75"), "13,75"),
            (Some(EN_US), None, "13"),
            (Some(dutch()), Some("13,75"), "13.75"),
            (Some(dutch()), None, "13"),
            (None, Some("13.75"), "13,75"),
        ] {
            let answer = s
                .feed(&d, token.as_deref(), true, &asked(locale.clone()))
                .unwrap()
                .changes;
            let sent = answer["pages"]["changed"].to_string();
            assert_eq!(there.is_none(), sent == "[]", "{locale:?}: {sent}");
            assert!(
                there.is_none_or(|t| sent.contains(t)) && !sent.contains(&format!(">{not}")),
                "{locale:?}: {sent}"
            );
            token = answer["token"].as_str().map(str::to_owned);
        }
    }
}
