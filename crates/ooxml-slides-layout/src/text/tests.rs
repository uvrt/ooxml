#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use ooxml_colour::{default_colour_map, POWERPOINT};
use ooxml_drawingml::read::theme::FontCollection;
use ooxml_drawingml::text::{Paragraph, TextRun};

fn srgb(hex: &str) -> SourceColour {
    SourceColour::Srgb {
        hex: hex.into(),
        transforms: Vec::new(),
        linear: None,
    }
}

fn level(size: f64, colour: &str) -> ParagraphProperties {
    ParagraphProperties {
        default_run: Some(RunProperties {
            size: Some(size),
            colour: Some(srgb(colour)),
            underline: Some(true),
            ..RunProperties::default()
        }),
        ..ParagraphProperties::default()
    }
}

fn style(levels: &[(usize, ParagraphProperties)], default: Option<ParagraphProperties>) -> ListStyle {
    let mut s = ListStyle {
        default,
        levels: Box::default(),
    };
    for (i, p) in levels {
        s.levels[*i] = Some(p.clone());
    }
    s
}

fn fonts() -> FontScheme {
    FontScheme {
        major: FontCollection {
            latin: Some("Heading".into()),
            ..FontCollection::default()
        },
        minor: FontCollection {
            latin: Some("Body".into()),
            east_asian: Some(String::new()),
            east_asian_script: Some("Yu Gothic".into()),
            scripts: vec![("Jpan".into(), "Yu Gothic".into())],
            ..FontCollection::default()
        },
    }
}

fn resolve_one(
    holder: Holder,
    kind: Option<&str>,
    own: Option<&ListStyle>,
    inherited: &Inherited<'_>,
    lvl: i64,
) -> drawable::RunProperties {
    let colours = ColourContext::new(None, default_colour_map(), POWERPOINT);
    let fonts = fonts();
    let link = |_: &str| None;
    let at = Resolving {
        colours: &colours,
        fonts: Some(&fonts),
        plain: false,
        link: &link,
    };
    let chain = StyleChain::new(own, holder, kind, inherited);
    let body = TextBody {
        paragraphs: vec![Paragraph {
            runs: vec![TextRun {
                text: "x".into(),
                properties: None,
                field_type: None,
            }],
            properties: Some(ParagraphProperties {
                level: Some(lvl),
                ..ParagraphProperties::default()
            }),
            end: None,
        }],
        ..TextBody::default()
    };
    super::body(&body, &[], &chain, &at).paragraphs[0].runs[0]
        .properties
        .clone()
}

#[test]
fn a_placeholder_walks_layout_and_master_style_and_takes_no_inherited_decoration() {
    let master_styles = TextStyles {
        body: Some(style(&[(0, level(28.0, "112233"))], None)),
        ..TextStyles::default()
    };
    let layout_body = TextBody {
        list_style: Some(style(&[(1, level(20.0, "445566"))], None)),
        ..TextBody::default()
    };
    let inherited = Inherited {
        layout: Some((&layout_body, "layout")),
        master_styles: Some((&master_styles, "master")),
        ..Inherited::default()
    };
    let top = resolve_one(Holder::Placeholder, Some("body"), None, &inherited, 0);
    assert_eq!(top.font_size, Some(28.0));
    assert_eq!(top.colour.unwrap().hex.to_lowercase(), "#112233");
    // underline is a decoration: not taken from an inherited style
    assert!(!top.underline);
    assert_eq!(top.font_family.as_deref(), Some("Body"));
    let second = resolve_one(Holder::Placeholder, Some("body"), None, &inherited, 1);
    assert_eq!(second.font_size, Some(20.0));
}

#[test]
fn a_plain_shape_skips_other_style_and_a_missing_level_takes_no_default_paragraph() {
    let master_styles = TextStyles {
        other: Some(style(&[(0, level(40.0, "FF0000"))], None)),
        ..TextStyles::default()
    };
    let default_style = style(&[(0, level(12.0, "00FF00"))], Some(level(30.0, "0000FF")));
    let inherited = Inherited {
        master_styles: Some((&master_styles, "master")),
        default_style: Some((&default_style, "presentation")),
        ..Inherited::default()
    };
    assert_eq!(
        resolve_one(Holder::Shape, None, None, &inherited, 0).font_size,
        Some(12.0)
    );
    assert_eq!(resolve_one(Holder::Shape, None, None, &inherited, 4).font_size, None);
    // a placeholder's defPPr does stand in
    assert_eq!(
        resolve_one(Holder::Placeholder, None, None, &inherited, 4).font_size,
        Some(30.0)
    );
    // the shape's own list style decorates
    let own = style(&[(0, level(9.0, "000000"))], None);
    assert!(resolve_one(Holder::Shape, None, Some(&own), &inherited, 0).underline);
}

#[test]
fn theme_pointers_expand_and_the_japanese_face_is_for_japanese_runs() {
    let f = fonts();
    assert_eq!(typeface(Some(&f), Some("+mj-lt")).as_deref(), Some("Heading"));
    assert_eq!(typeface(Some(&f), Some("+mn-cs")), None);
    assert_eq!(typeface(None, Some("+mn-lt")), None);
    assert_eq!(typeface(None, Some("Arial")).as_deref(), Some("Arial"));
    assert_eq!(
        east_asian_name(Some(&f), None, Some("ja-JP"), None).as_deref(),
        Some("Yu Gothic")
    );
    assert_eq!(east_asian_name(Some(&f), None, Some("en-US"), None), None);
    assert_eq!(
        east_asian_name(Some(&f), Some(""), Some("en-US"), Some("ja-JP")).as_deref(),
        Some("Yu Gothic")
    );
    assert_eq!(east_asian_name(Some(&f), None, Some("zh-CN"), Some("ja-JP")), None);
    assert_eq!(
        east_asian_name(Some(&f), Some("SimSun"), None, None).as_deref(),
        Some("SimSun")
    );
}

/// `glyph-fallback.json`: a run naming no East Asian or complex-script face takes the theme's
/// face for its language's script (sample.pptx's theme: Hans SimSun, Hant PMingLiU, Hang
/// Malgun Gothic, Thai Cordia New), else `a:ea` / `a:cs`.
#[test]
fn a_run_takes_the_theme_face_of_its_language_script() {
    let mut f = fonts();
    f.minor.scripts = [
        ("Hans", "SimSun"),
        ("Hant", "PMingLiU"),
        ("Hang", "Malgun Gothic"),
        ("Thai", "Cordia New"),
    ]
    .map(|(s, t)| (s.to_owned(), t.to_owned()))
    .to_vec();
    f.minor.complex_script = Some(String::new());
    let ea = |lang| east_asian_name(Some(&f), None, Some(lang), None);
    assert_eq!(ea("zh-CN").as_deref(), Some("SimSun"));
    assert_eq!(ea("zh-TW").as_deref(), Some("PMingLiU"));
    assert_eq!(ea("zh-HK").as_deref(), Some("PMingLiU"));
    assert_eq!(ea("ko-KR").as_deref(), Some("Malgun Gothic"));
    assert_eq!(ea("en-US"), None);
    assert_eq!(
        complex_script_name(Some(&f), None, Some("th-TH")).as_deref(),
        Some("Cordia New")
    );
    assert_eq!(complex_script_name(Some(&f), None, Some("en-US")), None);
    assert_eq!(
        complex_script_name(Some(&f), Some("Tahoma"), Some("th-TH")).as_deref(),
        Some("Tahoma")
    );
}

#[test]
fn diagram_text_skips_the_deck_styles_and_an_unstated_size_is_eighteen() {
    // probe `smartart_sized_probe.py unsized`, `unsized-styled`: defaultTextStyle 20 pt,
    // otherStyle 28 pt, an unsized custT run drawn at 18 (decision custT-unsized-run-2026-12-08)
    let master_styles = TextStyles {
        other: Some(style(&[(0, level(28.0, "FF0000"))], None)),
        ..TextStyles::default()
    };
    let default_style = style(&[(0, level(20.0, "00FF00"))], None);
    let inherited = Inherited {
        master_styles: Some((&master_styles, "master")),
        default_style: Some((&default_style, "presentation")),
        ..Inherited::default()
    };
    assert_eq!(
        resolve_one(Holder::Diagram, None, None, &inherited, 0).font_size,
        Some(18.0)
    );
    let own = style(&[(0, level(9.0, "000000"))], None);
    assert_eq!(
        resolve_one(Holder::Diagram, None, Some(&own), &inherited, 0).font_size,
        Some(9.0)
    );
}

/// `powerpoint/observations/text-spacing.json`, `layers`: a master's title style reaches a
/// title, what the layout states comes before it, the box's own list style before both, and a
/// stated 0 is stated.
#[test]
fn character_spacing_is_inherited_as_the_size_is() {
    let spaced = |points: f64| ParagraphProperties {
        default_run: Some(RunProperties {
            spacing: Some(points),
            ..RunProperties::default()
        }),
        ..ParagraphProperties::default()
    };
    let master_styles = TextStyles {
        title: Some(style(&[(0, spaced(6.0))], None)),
        ..TextStyles::default()
    };
    let layout_body = TextBody {
        list_style: Some(style(&[(0, spaced(2.0))], None)),
        ..TextBody::default()
    };
    let title = |layout: bool, own: Option<f64>| {
        let inherited = Inherited {
            layout: layout.then_some((&layout_body, "layout")),
            master_styles: Some((&master_styles, "master")),
            ..Inherited::default()
        };
        let own = own.map(|points| style(&[(0, spaced(points))], None));
        resolve_one(Holder::Placeholder, Some("title"), own.as_ref(), &inherited, 0).spacing
    };
    assert_eq!([title(false, None), title(true, None)], [6.0, 2.0]);
    assert_eq!([title(true, Some(5.0)), title(true, Some(0.0))], [5.0, 0.0]);
}

/// `kern` comes down as the size does: a master's 12 pt, the layout's before it, a stated 0 is
/// stated; where nobody states it, letters are not kerned.
#[test]
fn kerning_is_inherited_as_the_size_is() {
    let kerned = |points: f64| ParagraphProperties {
        default_run: Some(RunProperties {
            kern: Some(points),
            ..RunProperties::default()
        }),
        ..ParagraphProperties::default()
    };
    let title = |master: Option<f64>, own: Option<f64>| {
        let master_styles = TextStyles {
            title: master.map(|points| style(&[(0, kerned(points))], None)),
            ..TextStyles::default()
        };
        let inherited = Inherited {
            master_styles: Some((&master_styles, "master")),
            ..Inherited::default()
        };
        let own = own.map(|points| style(&[(0, kerned(points))], None));
        resolve_one(Holder::Placeholder, Some("title"), own.as_ref(), &inherited, 0).advances
    };
    let from = |kern_from| Advances::Eighths { kern_from };
    assert_eq!(title(Some(12.0), None), from(Some(12.0)));
    assert_eq!(title(Some(12.0), Some(0.0)), from(Some(0.0)));
    assert_eq!(title(None, None), from(None));
    assert_eq!(title(None, Some(18.0)), from(Some(18.0)));
}

/// `layers` of text-caps.json: a title takes the master's capitals, the layout's before them,
/// `none` among these, and its own before both; a run in a symbol face keeps its letters.
#[test]
fn capitals_are_inherited_as_the_size_is() {
    let stated = |capitals, face: Option<&str>| ParagraphProperties {
        default_run: Some(RunProperties {
            capitals: Some(capitals),
            latin: face.map(str::to_owned),
            ..RunProperties::default()
        }),
        ..ParagraphProperties::default()
    };
    let title = |layout: Option<Capitals>, own: Option<Capitals>, face: Option<&str>| {
        let master_styles = TextStyles {
            title: Some(style(&[(0, stated(Capitals::All, face))], None)),
            ..TextStyles::default()
        };
        let layout = layout.map(|capitals| TextBody {
            list_style: Some(style(&[(0, stated(capitals, None))], None)),
            ..TextBody::default()
        });
        let inherited = Inherited {
            layout: layout.as_ref().map(|body| (body, "layout")),
            master_styles: Some((&master_styles, "master")),
            ..Inherited::default()
        };
        let own = own.map(|capitals| style(&[(0, stated(capitals, None))], None));
        resolve_one(Holder::Placeholder, Some("title"), own.as_ref(), &inherited, 0).capitals
    };
    assert_eq!(title(None, None, None), Capitals::All);
    assert_eq!(title(Some(Capitals::None), None, None), Capitals::None);
    assert_eq!(title(Some(Capitals::Small), None, None), Capitals::Small);
    assert_eq!(title(Some(Capitals::None), Some(Capitals::All), None), Capitals::All);
    assert_eq!(title(None, None, Some("Wingdings")), Capitals::None);
}
