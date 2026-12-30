//! Date fields as PowerPoint for Windows writes them (`powerpoint/observations/windows/dates.json`,
//! decision dates-as-windows-2026-12-30): every type and language at the observation's own clock,
//! and the short dates and names it takes from Windows.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_opc::{Limits, Package};
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::{date_format, evaluate, format_date, Clock, FieldContext};
use ooxml_slides_layout::resolve::{resolve_slide, Kind};
use serde_json::Value;
use std::sync::Arc;

const SAMPLE: &[u8] = include_bytes!("../../frozen/pptx2svg/decks/vrt/sample.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";

fn observed() -> Value {
    serde_json::from_str(include_str!("../../powerpoint/observations/windows/dates.json")).unwrap()
}

/// `2026-12-30T07:48:31`.
fn clock(at: &str) -> Clock {
    let parts: Vec<u32> = at.split(['-', 'T', ':']).map(|p| p.parse().unwrap()).collect();
    Clock {
        year: i64::from(parts[0]),
        month: parts[1],
        day: parts[2],
        hour: parts[3],
        minute: parts[4],
        second: parts[5],
    }
}

fn context(now: Clock) -> FieldContext<'static> {
    FieldContext {
        slide_number: Some(1),
        now,
        language: Some("en-US"),
    }
}

#[test]
fn every_type_in_every_language_reads_as_windows_drew_it() {
    let observed = observed();
    let languages = observed["languages"].as_object().unwrap();
    let mut seen = 0;
    for (language, said) in languages {
        for day in said["days"].as_array().unwrap() {
            let at = context(clock(day["at"].as_str().unwrap()));
            for (kind, drawn) in day["drawn"].as_object().unwrap() {
                // another day than the text the file holds, which counts for nothing
                assert_eq!(
                    evaluate(Some(kind), "29/12/2026", Some(language), &at),
                    drawn.as_str().unwrap(),
                    "{language} {kind} at {}",
                    day["at"]
                );
                seen += 1;
            }
        }
    }
    assert_eq!((languages.len(), seen), (5, 225));
}

/// Windows' own short date, and the short names of the months no day was drawn in.
#[test]
fn the_short_date_and_the_months_are_windows_own() {
    for (language, said) in observed()["languages"].as_object().unwrap() {
        let data = &said["windows_data"];
        assert_eq!(date_format(1, language), data["short_date"], "{language}");
        for (month, name) in (1..).zip(data["short_months"].as_array().unwrap()) {
            let day = Clock {
                month,
                day: 5,
                ..clock("2026-01-01T00:00:00")
            };
            assert_eq!(&format_date(&day, "MMM", language), name, "{language}");
        }
    }
}

#[test]
fn cached_texts_spellings_and_languages_count_as_in_powerpoint() {
    let observed = observed();
    let now = clock(observed["languages"]["en-US"]["days"][0]["at"].as_str().unwrap());
    for case in observed["cases"].as_array().unwrap() {
        let text = |key: &str| case[key].as_str();
        let list = text("list_style_lang").map_or_else(String::new, |lang| {
            format!(r#"<a:lvl1pPr><a:defRPr lang="{lang}"/></a:lvl1pPr>"#)
        });
        let lang = text("lang").map_or_else(String::new, |lang| format!(r#" lang="{lang}""#));
        let cached = text("cached").map_or_else(String::new, |t| format!("<a:t>{t}</a:t>"));
        let kind = text("type").unwrap();
        let shape = format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="900" name="Date"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="4000000" cy="400000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle>{list}</a:lstStyle><a:p><a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="{kind}"><a:rPr{lang}/>{cached}</a:fld></a:p></p:txBody></p:sp></p:spTree>"#
        );
        let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
        let slide = String::from_utf8(package.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
        let slide = slide.replacen("</p:spTree>", &shape, 1);
        let deck = Deck::read(package.with_bytes(SLIDE, Arc::from(slide.into_bytes()))).unwrap();
        let office = ooxml_fonts::testing::repo_office();
        let resolved = resolve_slide(&deck, office, &deck.slides()[0]).unwrap().unwrap();
        let body = match &resolved.elements.last().unwrap().kind {
            Kind::Shape(look) => look.text.as_ref().unwrap(),
            other => panic!("{other:?}"),
        };
        let run = &body.paragraphs[0].runs[0];
        let written = evaluate(run.field_type.as_deref(), &run.text, run.lang.as_deref(), &context(now));
        assert_eq!(written, text("drawn").unwrap(), "{case}");
    }
}
