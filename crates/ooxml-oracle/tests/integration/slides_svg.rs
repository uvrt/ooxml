//! The slide painter (`ooxml-slides-render`) against pptx2svg 0.3.10's SVG of every slide of the
//! pptx VRT and corpus decks (`frozen/pptx2svg/svg/`), unit by unit: the document, the
//! background and each member drawn. A unit differs only where the member's resolved model or
//! text layout differs as a registered decision admits (`models-known.json`,
//! `text-known.json`), or where its drawing differs as one admits (`svg-known.json`).

#![allow(clippy::unwrap_used, clippy::panic)]

use ooxml_fonts::testing::repo_office;
use ooxml_oracle::slides_model::Known;
use ooxml_oracle::slides_svg::{compare_tree, Admission, Frozen, SvgKnown};
use std::path::Path;

#[test]
fn every_frozen_slide_paints_as_pptx2svg_painted_it() {
    let oracle = Path::new(env!("CARGO_MANIFEST_DIR"));
    let frozen = oracle.join("frozen/pptx2svg");
    let read = |name: &str| Known::read(&std::fs::read_to_string(frozen.join(name)).unwrap()).unwrap();
    let (models, texts) = (read("models-known.json"), read("text-known.json"));
    let painting = SvgKnown::read(&std::fs::read_to_string(frozen.join("svg-known.json")).unwrap()).unwrap();
    for k in &painting {
        assert!(
            oracle.join("../..").join(&k.observation).is_file(),
            "{} is missing",
            k.observation
        );
    }
    let (model_dir, text_dir) = (frozen.join("models"), frozen.join("text"));
    let summary = compare_tree(
        &frozen.join("svg"),
        &frozen.join("decks"),
        Some(Frozen {
            folder: &model_dir,
            known: &models,
        }),
        Some(Frozen {
            folder: &text_dir,
            known: &texts,
        }),
        &painting,
        None,
        None,
    );
    let (slides, slides_equal, units, equal, different) = summary.totals();
    eprintln!(
        "slide svg: {} decks, {slides} slides ({slides_equal} equal), {units} units, {equal} equal, {different} different; known {:?}",
        summary.decks.len(),
        summary.known()
    );
    assert!(
        summary.decks.len() >= 16 && slides >= 73,
        "the frozen renders are there"
    );
    assert!(summary.skipped.is_empty(), "decks not compared: {:?}", summary.skipped);
    let shown: Vec<_> = summary
        .decks
        .iter()
        .flat_map(|(name, c)| c.differences.iter().map(move |d| (name, d)))
        .take(5)
        .collect();
    assert!(shown.is_empty(), "units that differ from 0.3.10's: {shown:#?}");
    // each unit a slide entry names differs: none is stale
    for k in &painting {
        if let Admission::Slide { slide, units } = &k.admission {
            let named: usize = painting
                .iter()
                .filter(|other| other.decision == k.decision)
                .filter_map(|other| match &other.admission {
                    Admission::Slide { units, .. } => Some(units.len()),
                    _ => None,
                })
                .sum();
            let found = summary.known().get(&k.decision).copied().unwrap_or_default();
            assert_eq!(
                found, named,
                "svg-known.json: {slide} {units:?}: a unit is drawn as 0.3.10 drew it"
            );
        }
    }
}

/// The `bold-line-limit` eraser (bold-without-cut-2026-12-25) erases the limit of 10 on a span's
/// line, and nothing else: not the line, another limit, or a shape's.
#[test]
fn the_bold_line_eraser_erases_only_its_limit() {
    use ooxml_oracle::slides_svg::erase;
    let line = |of: &str, more: &str| format!("<{of} x=\"1\" stroke=\"#000000\" stroke-width=\"0.8\"{more}>");
    let erased = |of: &str, more: &str| erase("bold-line-limit", &line(of, more));
    let limit = r#" stroke-miterlimit="10""#;
    assert_eq!(erased("tspan", limit), line("tspan", ""));
    let other = r#" stroke-miterlimit="8""#;
    assert_eq!(erased("tspan", other), line("tspan", other));
    assert_eq!(erased("rect", limit), line("rect", limit));
}

/// `svg`, fingerprinted, its text without the places of its letters (text-eighths-2026-12-29): what
/// a slide painted alike is compared by.
fn alike_but_for_places(svg: &str) -> String {
    use ooxml_oracle::slides_svg::{erase, fingerprinted};
    erase("letter-places-anchored", &erase("baselines", &fingerprinted(svg)))
}

/// The erasers of a slide's letters (text-eighths-2026-12-29) leave out where its letters stand and
/// no more: not where a line starts, unless it is anchored, nor its text, size or advance.
#[test]
fn the_letter_erasers_erase_only_places() {
    use ooxml_oracle::slides_svg::erase;
    let line = |first: &str, second: &str, words: &str| {
        format!("<text x=\"0\" y=\"9\"><tspan{first} dy=\"0\" text-anchor=\"start\">{words}</tspan><tspan{second} fill=\"#FF0000\">b</tspan></text>")
    };
    let before = line(" x=\"4.5\"", "", "AV");
    let placed = line(
        " x=\"4.5 12\"",
        " x=\"20\" text-anchor=\"start\" style=\"font-kerning:none\"",
        "AV",
    );
    let places = |unit: &str| erase("letter-places", unit);
    assert_eq!(places(&placed), places(&before));
    assert_eq!(places(&before), before);
    assert_ne!(
        places(&line(" x=\"5 12\"", "", "AV")),
        before,
        "a line that starts elsewhere"
    );
    assert_ne!(places(&line(" x=\"4.5 12\"", "", "AW")), before, "another text");
    // a run cut in two and spaced is one again, another look is not
    let look = " font-size=\"9\" fill=\"#000000\"";
    let run = |inside: &str| {
        format!("<text x=\"0\" y=\"9\"><tspan x=\"4\" dy=\"0\" text-anchor=\"start\"{look}>{inside}</tspan></text>")
    };
    let cut = |more: &str| {
        run(&format!(
            "A line</tspan><tspan x=\"30\" text-anchor=\"start\"{more} letter-spacing=\"0.01\"> of text"
        ))
    };
    assert_eq!(places(&cut(look)), places(&run("A line of text")));
    assert_ne!(
        places(&cut(" font-size=\"9\" fill=\"#FF0000\"")),
        places(&run("A line of text"))
    );
    let anchored = |unit: &str| erase("letter-places-anchored", unit);
    let middle = before.replace("\"start\"", "\"middle\"").replace("4.5", "40");
    assert_ne!(places(&placed), places(&middle));
    assert_eq!(anchored(&placed), anchored(&middle));
    assert_ne!(
        anchored(&line(" x=\"4.5 12\"", "", "AW")),
        anchored(&middle),
        "another text"
    );
    let shape = "<path x=\"1 2\" d=\"M 0 0\"/>";
    assert_eq!((places(shape), anchored(shape)), (shape.to_owned(), shape.to_owned()));
}

/// Marked for an editor (`edit_marks`), every slide that paints as 0.3.10 painted it but for the
/// places of its letters and lines also paints so as 0.3.10 marked it (`frozen/pptx2svg/svg-marks/`): each
/// member's resources scoped to it, its source layer beside its id, the size in points.
#[test]
fn every_slide_painted_alike_is_marked_alike() {
    use ooxml_oracle::slides_svg::{deck_svgs, deck_svgs_with};
    use ooxml_oracle::slides_text::CLOCK;
    use ooxml_slides_render::RenderOptions;

    let frozen = Path::new(env!("CARGO_MANIFEST_DIR")).join("frozen/pptx2svg");
    let marked_options = RenderOptions {
        edit_marks: true,
        ..RenderOptions::at(CLOCK)
    };
    let (mut alike, mut differ) = (0, Vec::new());
    for set in ["vrt", "corpus"] {
        let mut decks: Vec<_> = std::fs::read_dir(frozen.join("decks").join(set))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        decks.sort();
        for path in decks {
            let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(&path).unwrap();
            let package = ooxml_opc::Package::open(std::sync::Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
            let deck = ooxml_slides::Deck::read(package).unwrap();
            let (plain, marked) = (
                deck_svgs(&deck).unwrap(),
                deck_svgs_with(&deck, &marked_options).unwrap(),
            );
            for (n, (plain, marked)) in plain.iter().zip(&marked).enumerate() {
                let file = format!("{set}/{stem}/slide-{:02}.svg", n + 1);
                let read =
                    |kind: &str| alike_but_for_places(&std::fs::read_to_string(frozen.join(kind).join(&file)).unwrap());
                if alike_but_for_places(plain) != read("svg") {
                    continue;
                }
                if alike_but_for_places(marked) == read("svg-marks") {
                    alike += 1;
                } else {
                    differ.push(file);
                }
            }
        }
    }
    eprintln!("marked slides: {alike} alike, {} differ", differ.len());
    assert!(alike > 0, "some slide paints byte for byte");
    assert!(
        differ.is_empty(),
        "marked otherwise than 0.3.10 marked them: {differ:?}"
    );
}

/// Drawn as PNG (the deck's embedded faces, then the ooxml-fonts bundle read where it is, no
/// system font, as 0.3.10 handed them to resvg), every slide
/// that paints as 0.3.10 painted it but for the places of its letters and lines draws pixel for pixel as 0.3.10
/// drew it (`frozen/pptx2svg/png/`) from 0.3.10's own SVG (its letters stand elsewhere in ours: the
/// same SVG is what says that the raster draws alike), and ours the same by either way in; its pixels compared decoded (a slide's PNG is compressed
/// otherwise than 0.3.10's); or, where it halves a picture drawn much smaller than its pixels
/// as PowerPoint does (decision picture-scaling-2026-12-04), draws as 0.3.10 drew it with its
/// pictures sampled directly, as 0.3.10 sampled them. An unoptimised build (resvg takes seconds a slide there) draws
/// the first three such slides only.
#[test]
fn every_slide_painted_alike_draws_alike() {
    let most = if cfg!(debug_assertions) { 3 } else { usize::MAX };
    use ooxml_oracle::pixels::png_pixels;
    use ooxml_oracle::slides_svg::deck_svgs;
    use ooxml_slides_render::SlideRaster;

    let oracle = Path::new(env!("CARGO_MANIFEST_DIR"));
    let frozen = oracle.join("frozen/pptx2svg");
    let raster = SlideRaster::folders(&[oracle.join("../../python/ooxml-fonts/src/ooxml_fonts/files")], false);
    assert!(raster.fonts().len() >= 26, "the bundle's faces are there");
    let direct = SlideRaster::folders(&[oracle.join("../../python/ooxml-fonts/src/ooxml_fonts/files")], false)
        .sampling(ooxml_raster::PictureScaling::Direct);
    let (mut alike, mut halved, mut differ) = (0, Vec::new(), Vec::new());
    for set in ["vrt", "corpus"] {
        let mut decks: Vec<_> = std::fs::read_dir(frozen.join("decks").join(set))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        decks.sort();
        for path in decks {
            let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(&path).unwrap();
            let package = ooxml_opc::Package::open(std::sync::Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
            let deck = ooxml_slides::Deck::read(package).unwrap();
            let faces = ooxml_slides_layout::faces::KeptFaces::of(&ooxml_slides_layout::faces::deck_faces(&deck, None));
            for (n, svg) in deck_svgs(&deck).unwrap().iter().enumerate() {
                let file = format!("{set}/{stem}/slide-{:02}", n + 1);
                let frozen_svg = std::fs::read_to_string(frozen.join("svg").join(format!("{file}.svg"))).unwrap();
                if alike_but_for_places(svg) != alike_but_for_places(&frozen_svg)
                    || alike + halved.len() + differ.len() >= most
                {
                    continue;
                }
                let by_reference = ooxml_slides_render::RenderOptions {
                    pictures_by_reference: true,
                    ..ooxml_slides_render::RenderOptions::at(ooxml_oracle::slides_text::CLOCK)
                };
                let slide = deck.slides().get(n).unwrap();
                let fonts = ooxml_slides_render::SlideFonts::of_deck(&deck, repo_office());
                let drawn = ooxml_slides_render::render_slide(&deck, slide, &fonts, &by_reference)
                    .unwrap()
                    .unwrap();
                // the deck's embedded faces the slide names, as `render` draws it
                let embedded = ooxml_slides_layout::faces::drawn_faces(&deck, &faces.wanted(&drawn.families));
                let (raster, direct) = (raster.with_faces(&embedded), direct.with_faces(&embedded));
                let png = raster.png(svg, ooxml_raster::Fit::Original).unwrap();
                assert!(!drawn.svg.contains(";base64,"), "{file}: a picture written in base64");
                assert_eq!(
                    raster.png_slide(&drawn, ooxml_raster::Fit::Original).unwrap(),
                    png,
                    "{file} by reference"
                );
                let noted = raster
                    .drawn(&drawn, deck.package(), ooxml_raster::Fit::Original)
                    .unwrap();
                assert_eq!(
                    (&noted.png, noted.notes.len()),
                    (&png, 0),
                    "{file} drawn with its notes"
                );
                let want = std::fs::read(frozen.join("png").join(format!("{file}.png"))).unwrap();
                let frozen_png = |by: &SlideRaster| {
                    png_pixels(&by.png(&frozen_svg, ooxml_raster::Fit::Original).unwrap()) == png_pixels(&want)
                };
                if frozen_png(&raster) {
                    alike += 1;
                } else if frozen_png(&direct) {
                    halved.push(file);
                } else {
                    differ.push(file);
                }
            }
        }
    }
    eprintln!(
        "slide png: {alike} alike, {} alike but for picture-scaling-2026-12-04 {halved:?}, {} differ",
        halved.len(),
        differ.len()
    );
    assert!(alike > 0, "some slide paints byte for byte");
    assert!(differ.is_empty(), "drawn otherwise than 0.3.10 drew them: {differ:?}");
}

/// A picture its decode budgets refuse when drawn (a PNG whose header says 65,535 pixels square,
/// and no pixels behind it: it streams to nothing) is left out of the slide's drawing without
/// being decoded whole, and the slide says so, naming every media part holding those bytes; the
/// rest of the slide draws.
#[test]
fn a_picture_over_its_budgets_is_noted_by_its_parts() {
    use ooxml_slides_render::SlideRaster;

    let oracle = Path::new(env!("CARGO_MANIFEST_DIR"));
    let frozen = oracle.join("frozen/pptx2svg");
    let raster = SlideRaster::folders(&[oracle.join("../../python/ooxml-fonts/src/ooxml_fonts/files")], false);
    let mut bomb = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bomb.extend_from_slice(&65_535u32.to_be_bytes());
    bomb.extend_from_slice(&65_535u32.to_be_bytes());
    bomb.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    let options = ooxml_slides_render::RenderOptions {
        pictures_by_reference: true,
        ..ooxml_slides_render::RenderOptions::at(ooxml_oracle::slides_text::CLOCK)
    };
    let mut decks: Vec<_> = std::fs::read_dir(frozen.join("decks/vrt"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    decks.sort();
    for path in decks {
        let bytes = std::fs::read(&path).unwrap();
        let package = ooxml_opc::Package::open(std::sync::Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
        let pngs: Vec<String> = package
            .part_names()
            .into_iter()
            .filter(|n| n.contains("/media/") && n.ends_with(".png"))
            .collect();
        let Some(first) = pngs.first() else { continue };
        let swapped = package.with_bytes(first, std::sync::Arc::from(bomb.clone()));
        let deck = ooxml_slides::Deck::read(swapped).unwrap();
        let fonts = ooxml_slides_render::SlideFonts::of_deck(&deck, repo_office());
        for slide in deck.slides() {
            let Some(svg) = ooxml_slides_render::render_slide(&deck, slide, &fonts, &options).unwrap() else {
                continue;
            };
            let drawn = raster.drawn(&svg, deck.package(), ooxml_raster::Fit::Original).unwrap();
            let Some(said) = drawn.notes.first() else { continue };
            assert_eq!(said.parts, vec![first.clone()], "{}", path.display());
            assert_eq!(
                said.note.outcome,
                ooxml_raster::Outcome::Refused(ooxml_raster::Refusal::Unreadable)
            );
            assert_eq!((said.note.width, said.note.height), (65_535, 65_535));
            assert!(!drawn.png.is_empty());
            return;
        }
    }
    panic!("no frozen deck draws a PNG picture");
}

/// The `alternate-choice` eraser admits two pictures at one path that differ only in which
/// `mc:AlternateContent` member is drawn -- label, id, payload -- and nothing else: not a
/// different frame, size or geometry, and not a unit with text.
#[test]
fn the_alternate_choice_eraser_erases_only_which_member() {
    use ooxml_oracle::slides_svg::erase;
    let picture = |label: &str, id: &str, at: &str, width: &str, href: &str| {
        format!(
            "<g role=\"img\" aria-label=\"{label}\" data-pptx-id=\"258.{id}\" data-pptx-path=\"3\" \
             transform=\"translate({at})\"><image href=\"data:fingerprint;{href}\" x=\"0\" y=\"0\" \
             width=\"{width}\" height=\"80\" preserveAspectRatio=\"none\"></image></g>"
        )
    };
    let same = |a: &str, b: &str| erase("alternate-choice", a) == erase("alternate-choice", b);
    let choice = picture("Choice vector", "210", "48, 202.667", "320", "image/svg+xml,2daf");
    let fallback = picture("Fallback raster", "211", "48, 202.667", "320", "image/png,1x1:8:6:ab");
    assert!(same(&choice, &fallback));
    let moved = picture("Fallback raster", "211", "50, 202.667", "320", "image/png,1x1:8:6:ab");
    assert!(!same(&choice, &moved), "a different frame");
    let wider = picture("Fallback raster", "211", "48, 202.667", "330", "image/png,1x1:8:6:ab");
    assert!(!same(&choice, &wider), "a different size");
    let shaped = fallback.replace("<image ", "<path d=\"M0 0L1 1\"></path><image ");
    assert!(!same(&choice, &shaped), "a different geometry");
    let text =
        |label: &str| format!("<g role=\"img\" aria-label=\"{label}\"><image href=\"a\"></image><text>x</text></g>");
    assert!(!same(&text("A"), &text("B")), "a unit with text is not a picture");
}

/// A deck's chart lines and slices at their stated width, 1.5 pt where none is stated, and not
/// scaled with the path (`freeform-paths.json`, `chart_line` and `on_screen`): the VRT's line and
/// radar charts, whose lines state none.
#[test]
fn a_charts_lines_are_as_thick_as_stated() {
    let gallery = include_bytes!("../../frozen/pptx2svg/decks/vrt/chart-gallery.pptx");
    let package =
        ooxml_opc::Package::open(std::sync::Arc::from(gallery.as_slice()), &ooxml_opc::Limits::default()).unwrap();
    let deck = ooxml_slides::Deck::read(package).unwrap();
    let svgs = ooxml_oracle::slides_svg::deck_svgs(&deck).unwrap();
    for (slide, lines) in [(3, 3), (10, 2)] {
        let svg = &svgs[slide - 1];
        let paths = svg.split("<path ").skip(1).map(|p| p.split('>').next().unwrap());
        let series: Vec<&str> = paths.filter(|p| p.contains("stroke-width=\"2\"")).collect();
        assert_eq!(series.len(), lines, "slide {slide}");
        assert!(
            series.iter().all(|p| !p.contains("scale(")),
            "slide {slide}: {series:?}"
        );
    }
}

/// The `custom-path-scale` eraser (custom-path-outline-2026-12-24) erases a path's own scale and
/// fill rule, and nothing else: not where it runs, nor its stated width, and no path of a preset.
#[test]
fn the_custom_path_eraser_erases_only_the_scale() {
    use ooxml_oracle::slides_svg::erase;
    let path = |width: &str, data: &str, more: &str| {
        format!("<g><path fill=\"none\" stroke-width=\"{width}\" d=\"{data}\"{more}></path></g>")
    };
    let erased = |p: &str| erase("custom-path-scale", p);
    let ours = |width: &str, data: &str| erased(&path(width, data, " fill-rule=\"evenodd\""));
    let theirs = erased(&path("2", "M 0 30 L 60 0", " transform=\"scale(1.5, 2)\""));
    assert_eq!(theirs, ours("2", "M 0 60 L 90 0"));
    assert_ne!(theirs, ours("3", "M 0 60 L 90 0"), "another width");
    assert_ne!(theirs, ours("2", "M 0 60 L 91 0"), "another place");
    let preset = path("2", "M 0.5 60 L 90 0", "");
    assert_eq!(erased(&preset), preset);
}

/// The `line-corners` eraser (line-join-2026-12-25) erases a round join and a mitre's limit, and
/// nothing else of a line: not another join, its width, cap or dashes.
#[test]
fn the_line_corners_eraser_erases_only_a_round_join_and_a_limit() {
    use ooxml_oracle::slides_svg::erase;
    let line = |more: &str| format!("<g><rect stroke-width=\"2\"{more} width=\"9\"></rect></g>");
    let erased = |more: &str| erase("line-corners", &line(more));
    assert_eq!(erased(r#" stroke-linejoin="round""#), line(""));
    let mitred = r#" stroke-linejoin="miter""#;
    assert_eq!(erased(&format!(r#"{mitred} stroke-miterlimit="8""#)), line(mitred));
    for kept in [
        mitred,
        r#" stroke-linejoin="bevel""#,
        r#" stroke-linecap="round""#,
        r#" stroke-dasharray="4 3""#,
    ] {
        assert_eq!(erased(kept), line(kept));
    }
}

/// The `glyph-positions` eraser (glyph-positions-absent-faces-2026-12-15) erases where the
/// glyphs of a text in a face the painter positions stand -- an `x` list or one `x`, the anchor,
/// the spread -- and nothing else: not its text, size, colour or line advance, and not a text
/// in a face it does not position (Calibri).
#[test]
fn the_glyph_positions_eraser_erases_only_where_glyphs_stand() {
    use ooxml_oracle::slides_svg::erase;
    let text = |face: &str, prefix: &str, size: &str, fill: &str, body: &str| {
        format!(
            "<g><text x=\"0\" y=\"20\" xml:space=\"preserve\"><tspan {prefix} font-size=\"{size}\" \
             font-family=\"{face}, Carlito, sans-serif\" fill=\"{fill}\">{body}</tspan></text></g>"
        )
    };
    let same = |a: &str, b: &str| erase("glyph-positions", a) == erase("glyph-positions", b);
    let flowing = r#"x="480" dy="0" text-anchor="middle" word-spacing="1.5""#;
    let placed = r#"x="460 471.2 480.6" dy="0" text-anchor="start""#;
    let aptos = |prefix, size, fill, body| text("Aptos", prefix, size, fill, body);
    assert!(same(
        &aptos(flowing, "24", "#000000", "One"),
        &aptos(placed, "24", "#000000", "One")
    ));
    let moved = r#"x="460 471.2 480.6" dy="28.80" text-anchor="start""#;
    assert!(
        !same(
            &aptos(flowing, "24", "#000000", "One"),
            &aptos(moved, "24", "#000000", "One")
        ),
        "another line"
    );
    assert!(
        !same(
            &aptos(flowing, "24", "#000000", "One"),
            &aptos(placed, "24", "#000000", "Two")
        ),
        "other text"
    );
    assert!(
        !same(
            &aptos(flowing, "24", "#000000", "One"),
            &aptos(placed, "28", "#000000", "One")
        ),
        "another size"
    );
    assert!(
        !same(
            &aptos(flowing, "24", "#000000", "One"),
            &aptos(placed, "24", "#FF0000", "One")
        ),
        "another colour"
    );
    let calibri = |prefix| text("Calibri", prefix, "24", "#000000", "One");
    assert!(
        !same(&calibri(flowing), &calibri(placed)),
        "a face it does not position"
    );
}

/// The `unstated-chart-line-width` restater admits a chart line that states no width (0.3.10's
/// 1 pt, `1.333`, where PowerPoint draws 0.75 pt, `1`) and nothing else in the same unit: in
/// authoring-integration's chart, where the bars' line states no width, a gridline that states
/// 0.75 pt, which 0.3.10 is made to draw 1 pt, is still a difference, though every stroke that
/// parts is 1.333 against 1.
#[test]
fn the_unstated_chart_line_restater_admits_only_unstated_lines() {
    use ooxml_oracle::slides_svg::{compare_slides, deck_svgs, fingerprinted, restated, units};
    use ooxml_slides::Deck;
    use std::collections::BTreeMap;

    let frozen = Path::new(env!("CARGO_MANIFEST_DIR")).join("frozen/pptx2svg");
    let painting = SvgKnown::read(&std::fs::read_to_string(frozen.join("svg-known.json")).unwrap()).unwrap();
    let decision = "chart-line-default-width-2026-12-08";
    let bytes = std::fs::read(frozen.join("decks/vrt/authoring-integration.pptx")).unwrap();
    let package = ooxml_opc::Package::open(std::sync::Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
    let python =
        fingerprinted(&std::fs::read_to_string(frozen.join("svg/vrt/authoring-integration/slide-01.svg")).unwrap());
    let chart_key = units(&python)
        .unwrap()
        .into_iter()
        .find(|(_, unit)| unit.contains("Chart contract"))
        .unwrap()
        .0;
    let compare = |python: &str, package: &ooxml_opc::Package| {
        let deck = Deck::read(package.clone()).unwrap();
        let rust = deck_svgs(&deck).unwrap();
        let restated = restated(&deck, &painting);
        let c = compare_slides(&[python.to_owned()], &rust[..1], &BTreeMap::new(), &painting, &restated);
        let rust = units(&fingerprinted(&rust[0])).unwrap().remove(&chart_key).unwrap();
        (c, rust)
    };
    // 0.3.10's lines on the chart as it is now laid out (chart-titles-2026-12-30 moved its title and plot)
    let of_0_3_10 = |package: &ooxml_opc::Package| {
        let deck = Deck::read(package.clone()).unwrap();
        let wide = ooxml_oracle::slides_svg::restate("unstated-chart-line-width", &deck).unwrap();
        fingerprinted(&deck_svgs(&wide).unwrap()[0])
    };
    let python = of_0_3_10(&package);
    let differs = |c: &ooxml_oracle::slides_svg::Comparison| c.differences.iter().any(|(_, k, _)| *k == chart_key);

    // as it is: the bars' unstated line is the chart's only difference, and it is admitted
    let (c, rust) = compare(&python, &package);
    assert_ne!(units(&python).unwrap()[&chart_key], rust, "the bars are drawn 0.75 pt");
    assert!(!differs(&c), "{:#?}", c.differences);
    assert!(c.known.get(decision).is_some_and(|n| *n >= 1), "{:?}", c.known);

    // the gridlines state 0.75 pt; 0.3.10's drawing of them made 1 pt
    let chart = "ppt/charts/chart1.xml";
    let xml = String::from_utf8(package.read(chart).unwrap().unwrap().to_vec()).unwrap();
    let stated = "<c:majorGridlines><c:spPr><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"000000\"/>\
                  </a:solidFill></a:ln></c:spPr></c:majorGridlines>";
    assert!(xml.contains("<c:majorGridlines></c:majorGridlines>"));
    let with = |stated: &str| {
        let xml = xml.replace("<c:majorGridlines></c:majorGridlines>", stated);
        package.with_bytes(chart, std::sync::Arc::from(xml.into_bytes()))
    };
    let gridlines = with(stated);
    let python = of_0_3_10(&with(&stated.replace("9525", "12700")));
    let (c, rust) = compare(&python, &gridlines);
    // its axis labels' glyphs positioned as glyph-positions-absent-faces-2026-12-15 says, its
    // lines' corners as line-join-2026-12-25 does
    let one_point = |unit: &str| {
        let unit = ooxml_oracle::slides_svg::erase("glyph-positions", unit);
        ooxml_oracle::slides_svg::erase("line-corners", &unit).replace("stroke-width=\"1.333\"", "stroke-width=\"1\"")
    };
    assert_eq!(
        one_point(&units(&python).unwrap()[&chart_key]),
        one_point(&rust),
        "every stroke that parts is 1.333 against 1"
    );
    assert!(
        differs(&c),
        "a stated line drawn 1 pt is not the decision's: {:?}",
        c.known
    );
}

/// A picture whose media part the package does not hold, or whose header says a side over
/// 65,535 px, draws PowerPoint's placeholder in its frame (decision
/// picture-placeholder-2026-12-05), in the SVG and so in the PNG: the frame white inside a grey
/// border, the icon, and the text in the caller's language (en-US's for one not measured).
#[test]
fn a_picture_whose_part_is_absent_draws_the_placeholder() {
    let oracle = Path::new(env!("CARGO_MANIFEST_DIR"));
    let frozen = oracle.join("frozen/pptx2svg");
    let mut decks: Vec<_> = std::fs::read_dir(frozen.join("decks/vrt"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    decks.sort();
    for path in decks {
        let bytes = std::fs::read(&path).unwrap();
        let package = ooxml_opc::Package::open(std::sync::Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
        let Some(first) = package
            .part_names()
            .into_iter()
            .find(|n| n.contains("/media/") && n.ends_with(".png"))
        else {
            continue;
        };
        let mut wide = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        wide.extend_from_slice(&70_000u32.to_be_bytes());
        wide.extend_from_slice(&10u32.to_be_bytes());
        wide.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        let wide = package.with_bytes(&first, std::sync::Arc::from(wide));
        for unshown in [package.without(&first).unwrap(), wide] {
            let deck = ooxml_slides::Deck::read(unshown).unwrap();
            let fonts = ooxml_slides_render::SlideFonts::of_deck(&deck, repo_office());
            for (language, text) in [
                (None, "The picture can"),
                (Some("nl-NL"), "De afbeelding kan niet worden weergegeven."),
                (Some("de-DE"), "The picture can"),
            ] {
                let options = ooxml_slides_render::RenderOptions {
                    language: language.map(str::to_owned),
                    ..ooxml_slides_render::RenderOptions::at(ooxml_oracle::slides_text::CLOCK)
                };
                let shown: Vec<String> = deck
                    .slides()
                    .iter()
                    .filter_map(|slide| ooxml_slides_render::render_slide(&deck, slide, &fonts, &options).unwrap())
                    .map(|svg| svg.svg)
                    .filter(|svg| svg.contains("#6d6d6d"))
                    .collect();
                if shown.is_empty() {
                    break;
                }
                for svg in &shown {
                    assert!(svg.contains(text), "{}: {svg}", path.display());
                    assert!(svg.contains("Segoe UI"), "{}", path.display());
                }
                // the text's baseline at the frame's top + 18.36 pt, its origin at its left + 27 pt
                let at = shown[0].find("The picture can").unwrap_or(0);
                let before = &shown[0][..at];
                let text = before.rfind("<g transform=\"translate(36, 0)\">");
                let y = before
                    .rsplit_once("<text x=\"0\" y=\"")
                    .and_then(|(_, rest)| rest.split('"').next())
                    .and_then(|v| v.parse::<f64>().ok());
                if language.is_none() {
                    assert!(text.is_some(), "{}", path.display());
                    assert!(y.is_some_and(|y| (y - 18.36 * 4.0 / 3.0).abs() < 0.05), "{y:?}");
                }
            }
        }
        return;
    }
    panic!("no frozen deck holds a PNG picture");
}

/// A few layouts' and masters' template views (`render_template`: what a slide on one starts
/// as, its own placeholders a wireframe) paint byte for byte as 0.3.10 painted them
/// (`frozen/pptx2svg/templates/<set>/<deck>/<part>.svg`, drawn with
/// `ConvertOptions(slide_numbers=[], templates=[part])`, pictures fingerprinted), but for the
/// units a `"view"` entry of `svg-known.json` admits under its decision; every such entry
/// admits a unit that differs (none is stale).
#[test]
fn template_views_paint_as_pptx2svg_painted_them() {
    use ooxml_oracle::slides_svg::{fingerprinted, view_differences, Admission};
    use ooxml_oracle::slides_text::CLOCK;
    use ooxml_slides_render::{render_template, RenderOptions, SlideFonts};

    let oracle = Path::new(env!("CARGO_MANIFEST_DIR"));
    let frozen = oracle.join("frozen/pptx2svg");
    let painting = SvgKnown::read(&std::fs::read_to_string(frozen.join("svg-known.json")).unwrap()).unwrap();
    let mut used = Vec::new();
    let mut compared = 0;
    for set in ["vrt", "corpus"] {
        for folder in std::fs::read_dir(frozen.join("templates").join(set)).unwrap() {
            let folder = folder.unwrap().path();
            let stem = folder.file_name().unwrap().to_string_lossy().into_owned();
            let bytes = std::fs::read(frozen.join("decks").join(set).join(format!("{stem}.pptx"))).unwrap();
            let package = ooxml_opc::Package::open(std::sync::Arc::from(bytes), &ooxml_opc::Limits::default()).unwrap();
            let deck = ooxml_slides::Deck::read(package).unwrap();
            let fonts = SlideFonts::of_deck(&deck, repo_office());
            let templates: Vec<_> = deck
                .masters()
                .unwrap()
                .into_iter()
                .chain(deck.layouts().unwrap())
                .collect();
            for view in std::fs::read_dir(&folder).unwrap() {
                let view = view.unwrap().path();
                let part = view.file_stem().unwrap().to_string_lossy().into_owned();
                let template = templates
                    .iter()
                    .find(|t| t.part.ends_with(&format!("/{part}.xml")))
                    .unwrap_or_else(|| panic!("{stem} has no {part}"));
                let drawn = render_template(&deck, template, &fonts, &RenderOptions::at(CLOCK))
                    .unwrap()
                    .unwrap();
                let wanted = std::fs::read_to_string(&view).unwrap();
                let drawn = fingerprinted(&drawn.svg);
                if drawn != wanted {
                    let name = format!("{set}/{stem}/{part}");
                    let (different, admitted) = view_differences(&painting, &name, &wanted, &drawn).unwrap();
                    assert!(
                        different.is_empty(),
                        "{name} ({}) is painted otherwise than 0.3.10 painted it: {different:?}",
                        template.key
                    );
                    used.extend(admitted.into_iter().map(|k| k.decision.clone() + " " + &name));
                }
                compared += 1;
            }
        }
    }
    assert!(compared >= 5, "the frozen template views are there");
    for known in &painting {
        if let Admission::View { view, .. } = &known.admission {
            assert!(
                oracle.join("../..").join(&known.observation).is_file(),
                "{} is missing",
                known.observation
            );
            let key = format!("{} {view}", known.decision);
            assert!(
                used.contains(&key),
                "svg-known.json: {key} admits nothing that differs: remove it"
            );
        }
    }
}
