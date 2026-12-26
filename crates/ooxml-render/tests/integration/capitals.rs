//! Text in capitals (`a:rPr@cap`) laid out and drawn as PowerPoint shows it
//! (`powerpoint/observations/text-caps.json`, decision text-caps-2026-12-26).

use ooxml_drawingml::drawable::{
    BodyProperties, Colour, Hyperlink, Paragraph, RunProperties, Table, TableCell, TableRow, TextBody, TextRun,
    Transform,
};
use ooxml_drawingml::layout::table::row_heights;
use ooxml_drawingml::layout::{lay_out, sp_autofit_needed};
use ooxml_drawingml::text::Capitals;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::text::body::render_text_body;
use ooxml_render::{Painter, TableMeasurer, POWERPOINT};
use ooxml_scene::markup::write_element;

const PX: f64 = 4.0 / 3.0;
const EMU: f64 = 12_700.0;

fn run(text: &str, capitals: Capitals) -> TextRun {
    TextRun {
        text: text.into(),
        properties: RunProperties {
            font_size: Some(30.0),
            font_family: Some("Arial".into()),
            capitals,
            ..RunProperties::default()
        },
    }
}

fn body(run: TextRun) -> TextBody {
    TextBody {
        paragraphs: vec![Paragraph {
            runs: vec![run],
            ..Paragraph::default()
        }],
        properties: BodyProperties {
            margin_left: 0.0,
            margin_right: 0.0,
            margin_top: 0.0,
            margin_bottom: 0.0,
            ..BodyProperties::default()
        },
    }
}

fn frame(width: f64) -> Transform {
    Transform {
        extent_width: width * EMU,
        extent_height: 300.0 * EMU,
        ..Transform::default()
    }
}

fn svg(text: &TextBody) -> String {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let mut painter = Painter::new(POWERPOINT, &measure, repo_office_tables());
    let mut svg = String::new();
    for element in render_text_body(text, &frame(600.0), &mut painter, None, 0.0) {
        write_element(&mut svg, &element);
    }
    svg
}

/// The numbers `name="..."` says, in order.
fn numbers(svg: &str, name: &str) -> Vec<f64> {
    svg.split(&format!(" {name}=\""))
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().parse().unwrap())
        .collect()
}

/// alone-small, letters-typed-small: capitals at the full size, the rest at four fifths.
#[test]
fn small_capitals_are_drawn_smaller() {
    let drawn = svg(&body(run("McDonald 1ª", Capitals::Small)));
    assert_eq!(
        numbers(&drawn, "font-size"),
        [40.0, 32.0, 40.0, 32.0, 40.0, 32.0],
        "{drawn}"
    );
    for part in [">M<", ">C<", ">D<", ">ONALD<", ">ª<"] {
        assert!(drawn.contains(part), "{part}: {drawn}");
    }
}

/// `all` is drawn as the same letters typed.
#[test]
fn all_capitals_are_drawn_as_capitals_typed() {
    assert_eq!(
        svg(&body(run("Straße, tomato", Capitals::All))),
        svg(&body(run("STRAßE, TOMATO", Capitals::None)))
    );
}

/// mark-*-small, spaced-600-small: a run in small capitals stays one run: every part has its
/// link and underline, the highlight is as high as full-size text, the spacing is of the letters.
#[test]
fn a_run_in_small_capitals_keeps_its_marks() {
    let marked = |capitals| {
        let mut one = run("AbcDe", capitals);
        one.properties.underline = true;
        one.properties.spacing = 6.0;
        one.properties.highlight = Some(Colour::opaque("#FFFF00"));
        one.properties.hyperlink = Some(Hyperlink {
            url: "https://example.com/".into(),
            tooltip: None,
        });
        svg(&body(one))
    };
    let small = marked(Capitals::Small);
    let parts = small.matches("<tspan").count();
    assert_eq!(small.matches("underline").count(), parts, "{small}");
    assert!(parts >= 4, "{small}");
    let spacings = numbers(&small, "letter-spacing");
    assert_eq!(spacings, [8.0, 6.4, 8.0, 6.4], "{small}");
    let high = |svg: &str| {
        let mut heights = numbers(&svg[..svg.find("<text").unwrap()], "height");
        heights.dedup();
        heights
    };
    assert_eq!(high(&small), high(&marked(Capitals::None)), "{small}");
}

/// raised-30000-36-small: superscript's two thirds, and no smaller.
#[test]
fn raised_small_capitals_are_two_thirds() {
    let mut one = run("Hx", Capitals::Small);
    one.properties.baseline = 30.0;
    let sizes = numbers(&svg(&body(one)), "font-size");
    assert!(
        sizes.iter().all(|s| (s - 30.0 * PX * 2.0 / 3.0).abs() < 0.001),
        "{sizes:?}"
    );
}

/// stacked-small: each letter at its own size, once.
#[test]
fn stacked_small_capitals_are_drawn_at_their_size() {
    let mut text = body(run("Hx", Capitals::Small));
    text.properties.vert = "wordArtVert".into();
    let drawn = svg(&text);
    assert_eq!(numbers(&drawn, "font-size"), [40.0, 32.0], "{drawn}");
    assert!(drawn.contains(">X<"), "{drawn}");
}

/// A row grows for a line more, and a shape that fits its text for the same: both measure the
/// letters drawn. "Several climbers" is one line as typed and two in capitals.
#[test]
fn a_row_and_a_shape_grow_for_the_letters_drawn() {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let width = 235.0;
    let grown = |text: &TextBody| {
        let table = Table {
            rows: vec![TableRow {
                height: 10.0 * EMU,
                cells: vec![TableCell {
                    text: Some(text.clone()),
                    ..TableCell::default()
                }],
            }],
            columns: vec![width * EMU],
            ..Table::default()
        };
        row_heights(&table, POWERPOINT.layout(), &measure, (1.0, 1.0))[0]
    };
    let lines = |text: &TextBody| {
        lay_out(text, &frame(width), POWERPOINT.layout(), &measure).columns[0]
            .lines
            .len()
    };
    let [typed, all, capitals] = [
        body(run("Several climbers", Capitals::None)),
        body(run("Several climbers", Capitals::All)),
        body(run("SEVERAL CLIMBERS", Capitals::None)),
    ];
    assert_eq!([lines(&typed), lines(&all)], [1, 2]);
    assert_eq!(grown(&all), grown(&capitals));
    assert!(grown(&all) > grown(&typed) * 1.7);
    let mut shape = all.clone();
    shape.properties.auto_fit = "spAutoFit".into();
    let mut wanted = capitals.clone();
    wanted.properties.auto_fit = "spAutoFit".into();
    let needs = |text: &TextBody| sp_autofit_needed(text, width * EMU, 10.0 * EMU, POWERPOINT.layout(), &measure);
    assert_eq!(needs(&shape), needs(&wanted));
}
