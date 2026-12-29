#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_fonts::testing::repo_office;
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
    /// Each template view asked: its key and width.
    templates: Mutex<Vec<(String, u32)>>,
    budgets: Vec<ImageBudget>,
    /// Each sheet asked: its tiles' labels and sizes, and its tiling.
    sheets: Mutex<Vec<(Vec<TileSeen>, Tiling)>>,
}

/// A tile as a sheet was handed it: its label, width and height.
type TileSeen = (String, i64, i64);

/// A PNG's header alone, `width` x `height` (all `png_size` reads).
fn png_of(width: u32, height: u32) -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 13];
    png.extend(b"IHDR");
    png.extend(width.to_be_bytes());
    png.extend(height.to_be_bytes());
    png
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
            png: Arc::from(png_of(ask.width, ask.width * 9 / 16)),
            cached,
            notes: Arc::from(Vec::new()),
            key: ooxml_base::Digest::default(),
        })
    }

    fn template(&self, _: &Deck, template: &Template, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let mut drawn = self.templates.lock().unwrap();
        let asked = (template.key.to_string(), ask.width);
        let cached = drawn.contains(&asked);
        drawn.push(asked);
        Ok(DrawnSlide {
            png: Arc::from(png_of(ask.width, ask.width * 9 / 16)),
            cached,
            notes: Arc::from(Vec::new()),
            key: ooxml_base::Digest::default(),
        })
    }

    fn sheet(&self, _: ImageKey, tiles: &[Tile<'_>], tiling: &Tiling) -> Result<(Arc<[u8]>, bool), String> {
        let asked = tiles.iter().map(|t| (t.label.to_owned(), t.width, t.height)).collect();
        self.sheets.lock().unwrap().push((asked, tiling.clone()));
        Ok((Arc::from(png_of(1, 1)), false))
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
            json!({"summary": done.summary, "data": done.data, "labels": labels, "warnings": done.warnings})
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
    assert_eq!(reply["summary"], "Rendered slide(s) 1; check: no issues");
    assert!(reply["data"].get("check").is_none(), "{reply}");
    let ratio = repo_office().cap_ratio("Calibri").unwrap();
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
    let layout = render_with(&deck, json!({"doc": "d1", "slides": ["L99"]}), Some(&drawing));
    assert_eq!(layout["code"], "not_found");
    let spent = Asked {
        budgets: vec![ImageBudget {
            span: BudgetSpan::Session,
            limit: 1,
            used: 1,
        }],
        ..Asked::default()
    };
    let tiles = render_with(&deck, json!({"doc": "d1", "slides": [1, 2], "sheet": {}}), Some(&spent));
    assert_eq!(tiles["code"], "limit", "{tiles}");
    assert!(spent.drawn.lock().unwrap().is_empty());
    let missing = render_with(&deck, json!({"doc": "d1", "slides": [99]}), Some(&drawing));
    assert_eq!(missing["code"], "not_found");
    assert!(drawing.drawn.lock().unwrap().is_empty());
    let unserved = render_with(&deck, json!({"doc": "d1", "slides": [1]}), None);
    assert_eq!(unserved["details"]["not_supported"], "render without a raster");
}

/// A sheet tiles the slides at 0.1's 360 px given no width (an overview, not the width rule),
/// each tile labelled with its number and id; a repeat's tiles are the ones single renders keep.
#[test]
fn a_sheet_tiles_the_slides_at_360_px_given_no_width() {
    let deck = with_runs(&run_of(1200, "", "small"));
    let drawing = Asked::default();
    let reply = render_with(
        &deck,
        json!({"doc": "d1", "slides": [1, 2], "sheet": {}}),
        Some(&drawing),
    );
    let widths: Vec<u32> = drawing.drawn.lock().unwrap().iter().map(|d| d.1).collect();
    assert_eq!(widths, [360, 360]);
    let least = 360;
    let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
    let (tiles, tiling) = drawing.sheets.lock().unwrap()[0].clone();
    assert_eq!(tiles[0].0, format!("1 · s:{}", ids[0]));
    assert_eq!(tiles[1].0, format!("2 · s:{}", ids[1]));
    assert_eq!((tiling.columns, tiling.width), (2, least));
    assert_eq!(
        reply["labels"],
        json!([format!("sheet of 2: s:{}, s:{}", ids[0], ids[1])])
    );
    assert_eq!(
        reply["data"]["sheet"]["slides"],
        json!([format!("s:{}", ids[0]), format!("s:{}", ids[1])])
    );
    assert_eq!(reply["data"]["cached"], false);
    assert!(reply["data"].get("cached_tiles").is_none());
    let summary = reply["summary"].as_str().unwrap();
    assert!(
        summary.starts_with(&format!(
            "Rendered 2 slide(s) as one sheet, 2 column(s) of {least} px, labelled with number and id; check: "
        )),
        "{summary}"
    );
    let again = render_with(
        &deck,
        json!({"doc": "d1", "slides": [1, 2], "sheet": {}}),
        Some(&drawing),
    );
    assert_eq!(again["data"]["cached_tiles"], json!([1, 2]));
}

/// A width given is each tile's, held to the slide's ceiling, `shrunk` saying from what.
#[test]
fn a_sheet_width_is_held_to_the_slides_ceiling() {
    let tiling = Tiling {
        columns: 1,
        width: 1280,
        asked: None,
        why: None,
    };
    // a 4:3 slide, 720 pt wide: 960 px at 4/3 px a point
    let held = sheet::held(tiling.clone(), 720.0);
    assert_eq!(held.width, 960);
    assert_eq!(held.shrunk().unwrap()["from"], 1280);
    assert_eq!(sheet::held(tiling, 960.0).width, 1280);
    let deck = with_runs(&run_of(1200, "", "Text"));
    let drawing = Asked::default();
    let reply = render_with(
        &deck,
        json!({"doc": "d1", "slides": [1], "width": 2000, "sheet": {}}),
        Some(&drawing),
    );
    assert_eq!(reply["data"]["sheet"]["width"], 1280);
    assert_eq!(reply["data"]["sheet"]["shrunk"]["from"], 2000);
}

/// The check's facts ride on the image; "no issues" only where it found none.
#[test]
fn the_checks_facts_ride_on_the_image() {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Text 2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="18288000" y="914400"/><a:ext cx="3657600" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p>{}</a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#,
        run_of(1800, "", "Gone")
    );
    let package = Package::open(Arc::from(SAMPLE), &Limits::default())
        .unwrap()
        .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
    let deck = Deck::read(package).unwrap();
    let drawing = Asked::default();
    let reply = render_with(&deck, json!({"doc": "d1", "slides": [1]}), Some(&drawing));
    let summary = reply["summary"].as_str().unwrap();
    assert!(
        summary.contains("; check: ") && summary.contains("off_slide 1"),
        "{summary}"
    );
    assert!(!summary.contains("no issues"));
    assert_eq!(reply["data"]["check"]["off_slide"].as_array().unwrap().len(), 1);
}

/// A layout or master is drawn as its template view (0.1's labels, summary, note), kept by its
/// key in `cached`, as wide as its smallest text needs given no width; on a sheet, `L2 name`.
#[test]
fn layouts_and_masters_are_drawn_as_their_template_views() {
    let deck = with_runs(&run_of(1200, "", "Text"));
    let drawing = Asked::default();
    let layout = deck.template(&Sheet::Layout(2)).unwrap().unwrap();
    let master = deck.template(&Sheet::Master(0)).unwrap().unwrap();
    let mixed = render_with(
        &deck,
        json!({"doc": "d1", "slides": ["L2", 1, "M0"], "width": 320}),
        Some(&drawing),
    );
    assert_eq!(
        mixed["labels"],
        json!([
            format!("layout L2 {}", repr_str(&layout.name)),
            "slide 1 (s:256)",
            format!("master M0 {}", repr_str(&master.name)),
        ])
    );
    let summary = mixed["summary"].as_str().unwrap();
    assert!(
        summary.starts_with("Rendered slide(s) 1, L2 (layout), M0 (master); check: "),
        "{summary}"
    );
    assert_eq!(mixed["data"]["template_note"], TEMPLATE_NOTE);
    assert_eq!(mixed["data"]["cached"], json!([]));
    let again = render_with(
        &deck,
        json!({"doc": "d1", "slides": ["L2"], "width": 320}),
        Some(&drawing),
    );
    assert_eq!(again["summary"], "Rendered L2 (layout)");
    assert_eq!(again["data"]["cached"], json!(["L2"]));
    assert!(again["data"].get("check").is_none());
    // no width: the smallest text's rule, as a slide's
    render_with(&deck, json!({"doc": "d1", "slides": ["M0"]}), Some(&drawing));
    let view = resolve_template(&deck, repo_office(), &master).unwrap().unwrap().view;
    let (size, face) = smallest_drawn(&view).unwrap();
    let ratio = face
        .as_deref()
        .and_then(|face| repo_office().cap_ratio(face))
        .unwrap_or(FALLBACK_CAP_RATIO);
    let wanted = render_width(page_pt(&deck), Some((size, ratio)), None);
    assert_eq!(
        drawing.templates.lock().unwrap().last().unwrap(),
        &("M0".to_owned(), wanted)
    );
    let sheet = render_with(
        &deck,
        json!({"doc": "d1", "slides": [1, "L2"], "sheet": {}}),
        Some(&drawing),
    );
    assert_eq!(sheet["data"]["sheet"]["slides"], json!(["s:256", "L2"]));
    assert_eq!(sheet["data"]["template_note"], TEMPLATE_NOTE);
    let (tiles, _) = drawing.sheets.lock().unwrap().pop().unwrap();
    assert_eq!(tiles[1].0, format!("L2 {}", layout.name));
}

/// A private-use character its run's face has no glyph for -- U+F098 in Calibri, no `a:sym`;
/// in Symbol, the run's `a:sym` -- is a warning and a `missing_glyphs` fact: PowerPoint draws
/// an empty box. Under `a:sym` Wingdings 2, which has it, and in plain text, nothing is said
/// (powerpoint/observations/symbol-font.json, symbol-font-sym-2026-12-15).
#[test]
fn a_private_use_character_its_face_lacks_is_said() {
    let pua = '\u{f098}';
    let sym = |face: &str| {
        format!(
            r#"<a:r><a:rPr lang="en-US" sz="1800"><a:latin typeface="+mn-lt"/><a:sym typeface="{face}"/></a:rPr><a:t>{pua}</a:t></a:r>"#
        )
    };
    let runs = [
        run_of(1800, "", "Plain \u{f098}\u{f098}"),
        sym("Wingdings 2"),
        sym("Symbol"),
        run_of(1800, "", "and text"),
    ]
    .concat();
    let deck = with_runs(&runs);
    let drawing = Asked::default();
    let reply = render_with(&deck, json!({"doc": "d1", "slides": [1]}), Some(&drawing));
    let warnings: Vec<&str> = reply["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let glyphs: Vec<&&str> = warnings.iter().filter(|w| w.contains("no glyph")).collect();
    assert_eq!(glyphs.len(), 2, "{warnings:?}");
    assert!(
        glyphs[0].starts_with("U+F098 at 256.2, 2x has no glyph in 'Calibri' (its latin font)"),
        "{}",
        glyphs[0]
    );
    assert!(glyphs[1].contains("in 'Symbol' (its symbol font)"), "{}", glyphs[1]);
    let facts = &reply["data"]["check"]["missing_glyphs"];
    assert_eq!(
        facts,
        &json!([
            {"at": "256.2", "char": "U+F098", "face": "Calibri", "slot": "latin", "count": 2},
            {"at": "256.2", "char": "U+F098", "face": "Symbol", "slot": "symbol"}
        ])
    );
}

/// A symbol another font draws is no fault: a check tells it, a render's facts do not.
#[test]
fn a_character_its_font_lacks_is_not_among_a_renders_facts() {
    let deck = with_runs(&run_of(1800, "", "Rated ★ and \u{2060}more"));
    let reply = render_with(&deck, json!({"doc": "d1", "slides": [1]}), Some(&Asked::default()));
    assert!(
        reply["summary"].as_str().unwrap().contains("check: no issues"),
        "{reply}"
    );
    assert!(reply["data"]["check"]["missing_characters"].is_null(), "{reply}");
}
