#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::args::SetText;
use ooxml_fonts::testing::repo_office;
use ooxml_tools::ToolArgs;
use serde_json::Map;

const SQUARE: char = '\u{f06e}';

/// A call of `paragraphs` with `styles`, read as the host reads it: the paragraphs written and
/// everything said, or the refusal.
fn read(styles: &Value, paragraphs: &Value) -> Result<(Vec<Paragraph>, Vec<String>), ToolError> {
    let arguments = json!({"doc": "d1", "styles": styles, "items": [{"target": "256.2", "paragraphs": paragraphs}]});
    let (args, mut said) = SetText::accept(arguments, Some("pptx"))?;
    let given = args.items[0].paragraphs.as_deref().unwrap();
    let out = resolved(given, args.styles.as_ref(), repo_office(), "items[0]", &mut said)?;
    Ok((out, said))
}

fn styles() -> Value {
    json!({
        "head": {"bold": true, "size": 13, "space_after": 3},
        "note": {"size": 10.5, "color": "#595959"},
        "square": {"symbol": "Wingdings F06E", "size": 10}
    })
}

/// What `paragraphs` with [`styles`] write is what `plain`, which says each format in place, writes.
fn same(paragraphs: Value, plain: Value) {
    let (out, said) = read(&styles(), &paragraphs).unwrap();
    assert_eq!(said, [""; 0], "{paragraphs}");
    assert_eq!(out, read(&Value::Null, &plain).unwrap().0, "{paragraphs}");
}

fn refused(styles: &Value, paragraphs: &Value) -> Map<String, Value> {
    let error = read(styles, paragraphs).unwrap_err().to_json();
    error.as_object().unwrap().clone()
}

#[test]
fn a_style_is_its_fields_wherever_it_is_named() {
    same(
        json!([{"style": "head", "text": "Late vans."}, {"runs": [{"style": "note", "text": "north"}], "space_after": 6}]),
        json!([
            {"runs": [{"text": "Late vans.", "bold": true, "size": 13}], "space_after": 3},
            {"runs": [{"text": "north", "size": 10.5, "color": "#595959"}], "space_after": 6}
        ]),
    );
    // a run's style that says something of a paragraph says it of the run's
    same(
        json!([{"runs": [{"style": "head", "text": "Late"}, {"text": " vans"}]}]),
        json!([{"runs": [{"text": "Late", "bold": true, "size": 13}, {"text": " vans"}], "space_after": 3}]),
    );
}

#[test]
fn the_run_goes_before_its_style_and_that_before_the_paragraph() {
    same(
        json!([{"style": "note", "space_after": 1, "runs": [
            {"text": "Risk: ", "bold": true},
            {"style": "square", "color": "accent2", "repeat": 3},
            {"style": "head", "bold": false, "text": " north"}
        ]}]),
        json!([{"space_after": 1, "runs": [
            {"text": "Risk: ", "bold": true, "size": 10.5, "color": "#595959"},
            {"symbol": "Wingdings F06E", "repeat": 3, "size": 10, "color": "accent2"},
            {"text": " north", "bold": false, "size": 13, "color": "#595959"}
        ]}]),
    );
    // words of its own go before a style's symbol
    same(
        json!([{"runs": [{"style": "square", "text": "square"}]}]),
        json!([{"runs": [{"text": "square", "size": 10}]}]),
    );
}

#[test]
fn a_symbol_or_a_text_is_written_as_often_as_repeat_says() {
    let (out, said) = read(
        &Value::Null,
        &json!([{"runs": [
            {"symbol": "Wingdings F06E", "repeat": 14}, {"text": "* ", "repeat": 3}, {"text": "gone", "repeat": 0},
            {"symbol": "Wingdings F06E", "text": "\u{f06e}\u{f06e}"}, {"symbol": "Wingdings F06E", "text": "\u{f06e}\u{f06e}", "repeat": 5}
        ]}]),
    )
    .unwrap();
    assert_eq!(said, [""; 0]);
    let texts: Vec<&str> = out[0].runs.iter().map(|r| r.text.as_str()).collect();
    let squares = |n| SQUARE.to_string().repeat(n);
    assert_eq!(texts, [&squares(14), "* * * ", "", &squares(2), &squares(5)]);
    let over = refused(&Value::Null, &json!([{"runs": [{"text": "a", "repeat": 201}]}]));
    assert!(over["message"]
        .as_str()
        .unwrap()
        .ends_with("repeat is 201; at most 200"));
}

#[test]
fn a_long_text_is_not_repeated() {
    let run = |text: &str, times: i64| json!([{"runs": [{"text": text, "repeat": times}]}]);
    let (short, long) = ("x".repeat(20), "x".repeat(21));
    let (out, _) = read(&Value::Null, &run(&short, 200)).unwrap();
    assert_eq!(out[0].runs[0].text.len(), 4000);
    let error = refused(&Value::Null, &run(&long, 2));
    assert_eq!(
        error["message"],
        "repeat is for a symbol or a text of at most 20 characters; this one has 21"
    );
    assert_eq!(error["field"], "items[0].paragraphs[0].runs[0].repeat");
    assert_eq!(error["valid_options"], json!([1]));
    // once, or not at all, is no repetition
    assert_eq!(read(&Value::Null, &run(&long, 1)).unwrap().0[0].runs[0].text, long);
    assert_eq!(read(&Value::Null, &run(&long, 0)).unwrap().0[0].runs[0].text, "");
}

#[test]
fn the_styles_nothing_names_are_told_in_one_line() {
    let said = |paragraphs: Value| {
        let items = json!([{"target": "256.2", "paragraphs": paragraphs}, {"target": "256.3", "text": "x"}]);
        let arguments = json!({"doc": "d1", "styles": styles(), "items": items});
        let (args, _) = SetText::accept(arguments, Some("pptx")).unwrap();
        let paragraphs = args.items.iter().filter_map(|i| i.paragraphs.as_ref()).flatten();
        unused(args.styles.as_ref(), paragraphs)
    };
    let one = json!([{"style": "Head", "text": "Late"}]);
    assert_eq!(said(one).as_deref(), Some("styles not used: note, square"));
    let all = json!([{"style": "head", "runs": [{"style": "square"}, {"style": "note", "text": "Late"}]}]);
    assert_eq!(said(all), None);
}

/// Rule 1, and what strict decoding would have kept a model from (both tools are never strict):
/// read as meant.
#[test]
fn the_forms_a_model_gives_are_read_as_meant() {
    let plain = json!([{"runs": [{"text": "Late", "bold": true, "size": 13}]}]);
    let want = read(&Value::Null, &plain).unwrap().0;
    let head = json!({"head": {"bold": true, "size": 13}});
    for (styles, paragraphs, notes) in [
        // the formats as a list, as an object in the name's place, a number as text
        (
            json!([{"name": "head", "bold": true, "size": 13}]),
            json!([{"style": "head", "text": "Late"}]),
            1,
        ),
        (
            Value::Null,
            json!([{"runs": [{"style": {"bold": true, "size": 13}, "text": "Late"}]}]),
            0,
        ),
        (
            json!({"head": {"bold": true, "size": "13"}}),
            json!([{"style": "head", "text": "Late"}]),
            0,
        ),
        (
            Value::Null,
            json!([{"runs": [{"text": "Late", "bold": true, "size": " 13.0 "}]}]),
            0,
        ),
        // the name in other letters (said once)
        (head.clone(), json!([{"style": "Head", "text": "Late"}]), 1),
        (head.clone(), json!([{"style": "$head", "runs": [{"text": "Late"}]}]), 1),
        // a run's fields on the paragraph; what is empty beside what is not; both alike
        (Value::Null, json!([{"text": "Late", "bold": true, "size": 13}]), 0),
        (head.clone(), json!([{"style": "head", "text": "Late", "runs": []}]), 0),
        (
            head.clone(),
            json!([{"style": "head", "text": "", "runs": [{"text": "Late"}]}]),
            0,
        ),
        (
            head.clone(),
            json!([{"style": "head", "text": "Late", "runs": [{"text": "Late"}]}]),
            1,
        ),
    ] {
        let (out, said) = read(&styles, &paragraphs).unwrap();
        assert_eq!(out, want, "{styles} {paragraphs}");
        assert_eq!(said.len(), notes, "{styles} {paragraphs}: {said:?}");
    }
    let (out, said) = read(&Value::Null, &json!([{"runs": [{"text": "Late"}, {"bold": true}]}])).unwrap();
    assert_eq!(out[0].runs[1].text, "");
    assert_eq!(
        said,
        ["items[0].paragraphs[0].runs[1] has no text and no symbol: nothing written for it"]
    );
    // a blank line is one, with nothing said
    assert_eq!(read(&Value::Null, &json!([{}, {"text": ""}])).unwrap().1, [""; 0]);
}

/// The rest is refused, and each refusal carries what works.
#[test]
fn what_cannot_be_meant_is_refused_with_what_works() {
    let late = |style: &str| json!([{"style": style, "text": "Late"}]);
    let wrong = refused(&styles(), &late("heading"));
    assert_eq!(wrong["message"], "no style 'heading' in this call's styles");
    assert_eq!(wrong["field"], "items[0].paragraphs[0].style");
    assert_eq!(wrong["valid_options"], json!(["head", "note", "square"]));
    let none = refused(&Value::Null, &late("head"));
    assert_eq!(
        none["message"],
        "'head' is no style of this call: it gives none, and they last for one call"
    );
    let way_out = &none["valid_options"][0]["styles"];
    assert!(read(way_out, &late("head")).is_ok(), "{way_out}");
    // two names alike but for their letters: neither is guessed
    let two = json!({"big one": {"size": 30}, "big_one": {"size": 40}});
    assert_eq!(
        refused(&two, &late("Big-One"))["valid_options"],
        json!(["big one", "big_one"])
    );

    let key = refused(&json!({"head": {"colour": "accent1"}}), &late("head"));
    assert_eq!(
        key["message"],
        "unknown argument 'styles.head.colour'; did you mean 'color'?"
    );
    let nested = refused(&json!({"head": {"style": "note"}}), &late("head"));
    assert_eq!(nested["field"], "styles.head.style");
    assert!(nested["valid_options"]
        .as_array()
        .unwrap()
        .contains(&json!("space_after")));
    let colour = refused(&json!({"head": {"color": "greyish"}}), &late("head"));
    assert_eq!(colour["field"], "styles.head.color");

    let both = refused(&Value::Null, &json!([{"text": "Late", "runs": [{"text": "Early"}]}]));
    assert_eq!(both["valid_options"], json!(["text", "runs"]));
    let symbol = refused(
        &Value::Null,
        &json!([{"runs": [{"symbol": "Wingdings F06E", "text": "Late"}]}]),
    );
    let way_out = json!([{"runs": symbol["valid_options"][0]}]);
    assert!(read(&Value::Null, &way_out).is_ok(), "{way_out}");

    // a text that is no number: the call given back runs once its one field is filled in
    let size = refused(&Value::Null, &json!([{"runs": [{"text": "Late", "size": "large"}]}]));
    assert_eq!(size["message"], "items[0].paragraphs[0].runs[0].size must be a number");
    let again = size["try_call"]["arguments"].clone();
    assert_eq!(size["try_call"]["fill"], json!(["items[0].paragraphs[0].runs[0].size"]));
    assert!(SetText::accept(again, Some("pptx")).is_ok());
}
