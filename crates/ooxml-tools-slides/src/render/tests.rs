#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_opc::{Limits, Package};
use ooxml_render::width::{render_width, FALLBACK_CAP_RATIO};
use ooxml_tools::{BudgetSpan, ToolArgs};
use std::sync::Mutex;

/// pptx2svg's frozen sample: six slides on one master's layouts.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// A drawing that keeps what it is asked: each slide's id and width, a slide drawn before
/// at the same width answered as cached.
#[derive(Default)]
struct Asked {
    drawn: Mutex<Vec<(u32, u32)>>,
    budgets: Vec<ImageBudget>,
}

impl DeckDrawing for Asked {
    fn budgets(&self) -> &[ImageBudget] {
        &self.budgets
    }

    fn slide(&self, _: &Deck, entry: &SlideEntry, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let mut drawn = self.drawn.lock().unwrap();
        let cached = drawn.contains(&(entry.id, ask.width));
        drawn.push((entry.id, ask.width));
        Ok(DrawnSlide {
            png: Arc::from(vec![1, 2, 3]),
            cached,
            notes: Arc::from(Vec::new()),
        })
    }
}

/// The sample with its first slide's text box holding `runs` (`a:r` each).
fn with_runs(runs: &str) -> Deck {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Text 2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="2743200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p>{runs}</a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    Deck::read(package).unwrap()
}

fn run_of(size: u32, extra: &str, text: &str) -> String {
    format!(
        r#"<a:r><a:rPr lang="en-US" sz="{size}"{extra}><a:latin typeface="Calibri"/></a:rPr><a:t>{text}</a:t></a:r>"#
    )
}

fn render_with(deck: &Deck, arguments: Value, drawing: Option<&dyn DeckDrawing>) -> Value {
    let map = arguments.as_object().unwrap().clone();
    let call = DeckCall {
        drawing,
        ..DeckCall::bare(deck, "render", &map)
    };
    let (args, _) = Render::accept(arguments, Some("pptx")).unwrap();
    match render(&args, &call, &Never) {
        Ok(done) => {
            let labels: Vec<&str> = done.files.iter().map(|f| f.name.as_str()).collect();
            json!({"summary": done.summary, "data": done.data, "labels": labels})
        }
        Err(error) => error.to_json(),
    }
}

fn page_pt(deck: &Deck) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let pt = deck.size().0 as f64 / 12_700.0;
    pt
}

/// The smallest drawn text sizes the image: its capitals 7 px tall, within the floor and the
/// ceiling (decision render-width-smallest-text-2026-12-06).
#[test]
fn a_slide_is_drawn_as_wide_as_its_smallest_text_needs() {
    let deck = with_runs(&format!(
        "{}{}",
        run_of(2400, "", "Title"),
        run_of(1200, "", "small print")
    ));
    let drawing = Asked::default();
    let reply = render_with(&deck, json!({"doc": "d1", "slides": [1]}), Some(&drawing));
    assert_eq!(reply["summary"], "Rendered slide(s) 1");
    let ratio = ooxml_fonts::cap_ratio("Calibri").unwrap();
    let want = render_width(page_pt(&deck), Some((12.0, ratio)), None);
    assert!(want > 768 && want < 1280, "{want}");
    assert_eq!(drawing.drawn.lock().unwrap()[0].1, want);
}

/// Text without ink, or raised or lowered, does not size the image: here only the 40 pt run
/// does, which the floor holds.
#[test]
fn empty_and_shifted_runs_do_not_size_the_image() {
    let deck = with_runs(&format!(
        "{}{}{}",
        run_of(4000, "", "Big"),
        run_of(600, r#" baseline="30000""#, "2"),
        run_of(600, "", "  ")
    ));
    let drawing = Asked::default();
    render_with(&deck, json!({"doc": "d1", "slides": [1]}), Some(&drawing));
    let floor = render_width(page_pt(&deck), Some((40.0, FALLBACK_CAP_RATIO)), None);
    assert_eq!(drawing.drawn.lock().unwrap()[0].1, floor);
}

/// An explicit width wins, held to the ceiling; the reply labels each image and says which
/// the store held.
#[test]
fn an_explicit_width_wins_below_the_ceiling_and_cached_says_what_was_kept() {
    let deck = with_runs(&run_of(1200, "", "Text"));
    let drawing = Asked::default();
    let ceiling = render_width(page_pt(&deck), None, None);
    let first = render_with(
        &deck,
        json!({"doc": "d1", "slides": [1, 2], "width": 2000}),
        Some(&drawing),
    );
    assert_eq!(first["data"]["cached"], json!([]));
    let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
    assert_eq!(
        first["labels"],
        json!([format!("slide 1 (s:{})", ids[0]), format!("slide 2 (s:{})", ids[1])])
    );
    let again = render_with(
        &deck,
        json!({"doc": "d1", "slides": [2], "width": 2000}),
        Some(&drawing),
    );
    assert_eq!(again["data"]["cached"], json!([2]));
    render_with(&deck, json!({"doc": "d1", "slides": [1], "width": 640}), Some(&drawing));
    let widths: Vec<u32> = drawing.drawn.lock().unwrap().iter().map(|d| d.1).collect();
    assert_eq!(widths, [ceiling, ceiling, ceiling, 640]);
}

/// Refusals carry their way out (tool design rule 2) and draw nothing (rule 4: a call over
/// its images is refused before drawing).
#[test]
fn refusals_name_the_way_out_and_draw_nothing() {
    let deck = with_runs(&run_of(1200, "", "Text"));
    let drawing = Asked {
        budgets: vec![ImageBudget {
            span: BudgetSpan::Session,
            limit: 1,
            used: 0,
        }],
        ..Asked::default()
    };
    let none = render_with(&deck, json!({"doc": "d1"}), Some(&drawing));
    assert_eq!(none["code"], "invalid_arguments");
    assert_eq!(none["field"], "slides");
    assert_eq!(none["valid_options"][0], 1);
    let many = render_with(&deck, json!({"doc": "d1", "slides": [1, 2, 1, 2, 1]}), Some(&drawing));
    assert_eq!(many["code"], "limit");
    assert!(many["message"].as_str().unwrap().contains("sheet: {} tiles up to 30"));
    let over = render_with(&deck, json!({"doc": "d1", "slides": [1, 2]}), Some(&drawing));
    assert_eq!(over["code"], "limit");
    assert_eq!(over["details"]["budget"], "session");
    let layout = render_with(&deck, json!({"doc": "d1", "slides": ["L2"]}), Some(&drawing));
    assert_eq!(
        layout["details"]["not_supported"],
        "render of a layout or master on a deck"
    );
    let sheet = render_with(&deck, json!({"doc": "d1", "slides": [1], "sheet": {}}), Some(&drawing));
    assert_eq!(sheet["details"]["not_supported"], "render sheet on a deck");
    let missing = render_with(&deck, json!({"doc": "d1", "slides": [99]}), Some(&drawing));
    assert_eq!(missing["code"], "not_found");
    assert!(drawing.drawn.lock().unwrap().is_empty());
    let unserved = render_with(&deck, json!({"doc": "d1", "slides": [1]}), None);
    assert_eq!(unserved["details"]["not_supported"], "render without a raster");
}
