//! Text as outlines (`ooxml_raster::outlines`), on made-up text with the bundle's faces: an
//! outlined SVG drawn by resvg against the same SVG with its text -- resvg shaping and
//! placing the glyphs itself in one, drawing the paths written from its own layout in the
//! other -- and what the outlined document holds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_raster::outlines::{embed_glyphs, glyph_sheet, outline_text, GlyphSet, Outlined};
use ooxml_raster::{rasterise, Families, Fit, FontLoader, FontSet, RasterOptions};
use std::path::PathBuf;
use std::sync::OnceLock;

fn fonts() -> &'static FontSet {
    static FONTS: OnceLock<FontSet> = OnceLock::new();
    FONTS.get_or_init(|| {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/ooxml-fonts/src/ooxml_fonts/files");
        let mut families = Families::platform_default();
        families.default = "Tinos".into();
        families.sans_serif = "Carlito".into();
        families.serif = "Tinos".into();
        families.monospace = "Cousine".into();
        let mut loader = FontLoader::new(families);
        loader.folder(&folder);
        loader.build()
    })
}

fn svg(body: &str, defs: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"600\" height=\"100\" viewBox=\"0 0 600 100\">{defs}\
         <rect width=\"600\" height=\"100\" fill=\"#fff\"/>{body}</svg>"
    )
}

fn outlined(svg: &str) -> Outlined {
    outline_text(svg, fonts(), None, false, None).expect("outlined")
}

/// Pixels that differ between the two drawings, and the largest difference of a channel.
fn difference(a: &str, b: &str) -> (usize, u8) {
    let options = RasterOptions {
        fit: Fit::Zoom(2.0),
        ..RasterOptions::default()
    };
    let one = rasterise(a, fonts(), &options).expect("drawn");
    let two = rasterise(b, fonts(), &options).expect("drawn");
    let (p, q) = (one.premultiplied(), two.premultiplied());
    assert_eq!(p.len(), q.len());
    let mut count = 0;
    let mut most = 0u8;
    for (x, y) in p.chunks(4).zip(q.chunks(4)) {
        let d = x.iter().zip(y).map(|(m, n)| m.abs_diff(*n)).max().unwrap_or(0);
        if d > 0 {
            count += 1;
            most = most.max(d);
        }
    }
    (count, most)
}

fn assert_same_pixels(source: &str, outlined: &str) {
    let (count, most) = difference(source, outlined);
    assert!(count == 0, "{count} pixels differ, by up to {most}\n{outlined}");
}

const CASES: &[&str] = &[
    r#"<text x="10" y="60" font-family="Carlito" font-size="40">Hamburgefonstiv AVATAR fi ffl</text>"#,
    r#"<text x="10" y="60" font-family="Arimo" font-size="40" font-weight="bold">Bold variable Wave</text>"#,
    r#"<text x="10" y="60" font-family="Raleway" font-size="40" font-weight="300">Light Raleway fi</text>"#,
    r##"<text x="300" y="60" font-family="Lato" font-size="30" text-anchor="middle" fill="#c00">Centred <tspan font-weight="bold" fill="#00c">bold</tspan> mix</text>"##,
    r#"<text x="10" y="60" font-family="Carlito, sans-serif" font-size="30">日本語 mixed テキスト</text>"#,
    r#"<text x="10" y="60" xml:space="preserve" font-family="Tinos" font-size="30"><tspan x="10" text-decoration="underline">Under line</tspan><tspan x="200" font-style="italic" text-decoration="line-through">struck</tspan></text>"#,
    r#"<g transform="translate(20 0) rotate(3)"><text x="10" y="60" font-family="Lato" font-size="36" opacity="0.7">In a group</text></g>"#,
    // what the Python outliner kept as text, now drawn from usvg's own layout
    r#"<text x="10" y="60" font-family="Carlito" font-size="30" rotate="10">Turned</text>"#,
    r#"<style>text { font-size: 30px }</style><text x="10" y="60" font-family="Carlito">Styled</text>"#,
    r##"<text x="10" y="60" font-family="Lato" font-size="40" fill="#08c" stroke="#000" stroke-width="1">Stroked</text>"##,
    r#"<text x="10" y="60" font-family="Carlito" font-size="40" style="font-variant-ligatures:none">titan office</text>"#,
    r##"<text x="10" y="60" font-family="Lato" font-size="40" fill="#08c" fill-opacity="0.5">See through</text>"##,
];

#[test]
fn the_outlines_draw_the_pixels_the_text_draws() {
    for body in CASES {
        let source = svg(body, "");
        let out = outlined(&source);
        assert!(out.kept.is_empty(), "{:?}", out.kept);
        assert!(!out.svg.contains("<text"), "{}", out.svg);
        assert_same_pixels(&source, &out.svg);
    }
}

#[test]
fn characters_placed_one_by_one_are_one_group_and_draw_the_same_pixels() {
    // a renderer that places every character (docx2svg) writes an x for each
    let xs: Vec<String> = (0..12)
        .map(|k| format!("{:.4}", 10.0 + 17.3127 * f64::from(k)))
        .collect();
    let source = svg(
        &format!(
            r#"<text x="{}" y="60" font-family="Carlito" font-size="29.3">Placed apart</text>"#,
            xs.join(" ")
        ),
        "",
    );
    let out = outlined(&source);
    assert!(out.svg.matches("<g transform=").count() <= 2, "{}", out.svg);
    assert_same_pixels(&source, &out.svg);
}

#[test]
fn a_gradient_is_written_in_the_texts_user_space() {
    let defs = r##"<defs><linearGradient id="fade"><stop offset="0" stop-color="#f00"/><stop offset="1" stop-color="#00f"/></linearGradient></defs>"##;
    let source = svg(
        r#"<text x="10" y="60" font-family="Lato" font-size="40" fill="url(#fade)">A gradient</text>"#,
        defs,
    );
    let out = outlined(&source);
    let at = out
        .svg
        .find("<linearGradient id=\"gradient-t")
        .unwrap_or_else(|| panic!("{}", out.svg));
    assert!(
        out.svg[at..].starts_with("<linearGradient id=\"gradient-t")
            && out.svg[at..].contains("gradientUnits=\"userSpaceOnUse\"")
    );
    assert_same_pixels(&source, &out.svg);
    // two pages' gradients of one id are two definitions
    let other = defs.replace("#f00", "#0f0");
    let again = outlined(&svg(
        r#"<text x="10" y="60" font-family="Lato" font-size="40" fill="url(#fade)">A gradient</text>"#,
        &other,
    ));
    let id = |s: &str| {
        s[s.find("id=\"gradient-t").unwrap()..]
            .split('"')
            .nth(1)
            .unwrap()
            .to_owned()
    };
    assert_ne!(id(&out.svg), id(&again.svg));
}

#[test]
fn repeated_glyphs_are_one_definition_each_and_the_same_bytes_every_time() {
    let source = svg(
        r#"<text x="10" y="40" font-family="Carlito" font-size="20">aaaa</text><text x="10" y="80" font-family="Carlito" font-size="30">aa</text>"#,
        "",
    );
    let out = outlined(&source);
    assert_eq!(out.svg.matches("<path id=").count(), 1, "{}", out.svg);
    assert_eq!(out.svg.matches("<use ").count(), 6);
    assert_eq!(outlined(&source), out);
    assert!(out.glyphs.iter().all(|id| id.len() == 7 && id.starts_with('g')));
}

#[test]
fn one_glyph_set_for_several_pages() {
    let pages = [
        svg(
            r#"<text x="10" y="60" font-family="Carlito" font-size="30">First page</text>"#,
            "",
        ),
        svg(
            r#"<text x="10" y="60" font-family="Lato" font-size="30">Second page, first</text>"#,
            "",
        ),
    ];
    let alone: Vec<Outlined> = pages.iter().map(|p| outlined(p)).collect();
    let mut set = GlyphSet::default();
    let shared: Vec<Outlined> = pages
        .iter()
        .map(|p| outline_text(p, fonts(), None, false, Some(&mut set)).expect("outlined"))
        .collect();
    for (one, other) in alone.iter().zip(&shared) {
        assert!(!other.svg.contains("<path id=") && !other.svg.contains("data-outline-glyphs"));
        assert_eq!(other.glyphs, one.glyphs);
        assert_eq!(embed_glyphs(&other.svg, &set), one.svg);
    }
    let distinct: std::collections::BTreeSet<&String> = alone.iter().flat_map(|o| &o.glyphs).collect();
    assert_eq!(set.definitions.len(), distinct.len());
    let mut again = GlyphSet::default();
    for page in pages.iter().rev() {
        outline_text(page, fonts(), None, false, Some(&mut again)).expect("outlined");
    }
    assert_eq!(glyph_sheet(&again), glyph_sheet(&set));
}

#[test]
fn selectable_text_is_kept_transparent_over_the_outlines() {
    let source = svg(
        r##"<text x="10" y="60" font-family="Carlito" font-size="40" fill="#123456">Find me</text>"##,
        "",
    );
    let out = outline_text(&source, fonts(), None, true, None).expect("outlined");
    assert!(out.svg.contains("aria-hidden=\"true\""));
    assert!(out
        .svg
        .contains(r##"<text x="10" y="60" font-family="Carlito" font-size="40" fill="#123456" fill-opacity="0" stroke-opacity="0" data-text-layer="">Find me</text>"##));
    assert_same_pixels(&source, &out.svg);
}

#[test]
fn a_text_holding_a_link_keeps_it_clickable() {
    let source = svg(
        r#"<text x="10" y="60" font-family="Carlito" font-size="30">See <a href="https://example.com/a">the page</a></text>"#,
        "",
    );
    let out = outlined(&source);
    assert!(out
        .svg
        .contains("data-text-layer=\"\">See <a href=\"https://example.com/a\">the page</a></text>"));
    assert_same_pixels(&source, &out.svg);
}

#[test]
fn what_is_not_drawn_from_outlines_stays_text_and_says_why() {
    let pattern = r##"<defs><pattern id="dots" width="4" height="4" patternUnits="userSpaceOnUse"><rect width="2" height="2" fill="#000"/></pattern></defs>"##;
    for (body, defs, reason) in [
        (
            r#"<text x="10" y="60" font-family="Carlito" font-size="30" fill="url(#dots)">Dotted</text>"#,
            pattern,
            "pattern",
        ),
        (
            r#"<text id="same" x="10" y="60" font-family="Carlito">One</text><rect id="same"/>"#,
            "",
            "id",
        ),
    ] {
        let source = svg(body, defs);
        let out = outlined(&source);
        assert_eq!(out.svg, source);
        assert_eq!(out.kept.len(), 1, "{:?}", out.kept);
        assert!(out.kept[0].reason.contains(reason), "{:?}", out.kept);
        assert!(out.kept[0].message().starts_with("Carlito: "));
    }
}

#[test]
fn a_text_in_definitions_or_hidden_is_left_quietly_and_no_text_is_no_change() {
    let source = svg(
        r#"<defs><text id="unused" font-family="Carlito">Unused</text></defs><text display="none">Hidden</text>"#,
        "",
    );
    let out = outlined(&source);
    assert!(out.kept.is_empty(), "{:?}", out.kept);
    let plain = svg(r#"<rect x="1" y="1" width="2" height="2"/>"#, "");
    assert_eq!(outlined(&plain).svg, plain);
}

#[test]
fn a_page_sized_in_points_is_outlined_in_its_user_units() {
    // docx2svg's pages: a size in points over a viewBox in pixels
    let source = r#"<svg xmlns="http://www.w3.org/2000/svg" width="450pt" height="75pt" viewBox="0 0 600 100"><text x="10" y="60" font-family="Carlito" font-size="40">Points</text></svg>"#;
    let out = outlined(source);
    assert!(out.kept.is_empty() && !out.svg.contains("<text"), "{}", out.svg);
    assert!(out
        .svg
        .starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" width="450pt" height="75pt""#));
    let sized = |s: &str| s.replacen(r#"width="450pt" height="75pt""#, r#"width="600" height="100""#, 1);
    assert_same_pixels(&sized(source), &sized(&out.svg));
}

/// `font-variant-ligatures` as a `style` says it: letters apart with `none`, joined with
/// nothing said and with `normal`, an attribute of the name taken no notice of (as in a
/// browser); a picture written inline takes the page's own value, not the text's beside it.
#[test]
fn text_takes_ligatures_as_its_style_says() {
    let text = |attrs: &str, body: &str| {
        svg(
            &format!(r#"<text x="10" y="60" font-family="Carlito" font-size="40" {attrs}>{body}</text>"#),
            "",
        )
    };
    let none = r#"style="font-variant-ligatures:none""#;
    let joined = text("", "titan office");
    let apart = text(none, "titan office");
    assert!(difference(&joined, &apart).0 > 0);
    assert_eq!(outlined(&text("", "tti")).glyphs.len(), 1, "one glyph");
    assert_eq!(outlined(&text(none, "tti")).glyphs.len(), 2, "a t twice and an i");
    assert_same_pixels(
        &joined,
        &text(r#"style="font-variant-ligatures:normal""#, "titan office"),
    );
    assert_same_pixels(&joined, &text(r#"font-variant-ligatures="none""#, "titan office"));
    // a letter at each x, as a WordArt text path of a Word page is written: the same either way
    let at_each = |attrs: &str| text(attrs, "tti").replace(r#"x="10""#, r#"x="10 30 50""#);
    assert_same_pixels(&at_each(""), &at_each(none));
    let kept = r#"<tspan style="font-variant-ligatures:normal">titan office</tspan>"#;
    assert_same_pixels(&joined, &text(none, kept));

    let metafile = r#"<svg xmlns="http://www.w3.org/2000/svg" data-ooxml-metafile="emf" viewBox="0 0 600 100"><text x="10" y="60" font-family="Carlito" font-size="40">titan office</text></svg>"#;
    let picture = format!(
        r#"<image x="0" y="0" width="600" height="100" href="data:image/svg+xml;base64,{}"/>"#,
        payload(metafile)
    );
    let beside = format!(r#"<text x="10" y="95" font-family="Carlito" font-size="8" {none}>titan</text>"#);
    let page = svg(&format!("{beside}{picture}"), "");
    let plain = joined.replace("<text x=\"10\" y=\"60\"", &format!("{beside}<text x=\"10\" y=\"60\""));
    assert_same_pixels(&ooxml_raster::inline::inline_metafile_images(&page), &plain);
    // a picture that is an SVG of its own says so for itself
    let own = |text: &str| svg(&picture.replace(&payload(metafile), &payload(text)), "");
    let stated = metafile.replace("<text ", &format!("<text {none} "));
    assert!(difference(&own(metafile), &own(&stated)).0 > 0);
}

fn payload(text: &str) -> String {
    ooxml_base::base64::encode(text.as_bytes())
}
