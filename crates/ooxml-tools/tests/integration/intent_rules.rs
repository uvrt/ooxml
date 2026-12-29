//! Every intent rule, declared once on a field, with a test (tool design rule 1). The
//! rules and where today's Python applies each are listed in the PR; the calls golden
//! (`tests/integration/calls.rs`) compares the ported tools' calls with today's dispatcher.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::ported;

use ooxml_tools::{ArgEnum, IntOrStr, NameOr, Named, NumOrStr, ToolArgs};
use ported::{Expect, ReplaceText, Stories, WordFormat, WordSetText};
use serde_json::{json, Map, Value};

/// How a list continues.
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum Lists {
    /// Restart.
    Restart,
    /// Continue.
    RunOn,
}

/// A pair of a table column and a data column.
#[derive(ToolArgs, Debug, PartialEq)]
struct Match {
    table: String,
    data: String,
}

/// A tool for the rules today's three ported tools do not use.
#[derive(ToolArgs, Debug, PartialEq)]
#[tool(name = "toy_rules", description = "Exercise the intent rules.", mutates)]
struct Rules {
    /// Document id.
    doc: String,
    /// Columns to take; empty means all.
    #[arg(empty_is_absent)]
    columns: Option<Vec<String>>,
    /// Date pattern.
    #[arg(empty_is_absent)]
    date_format: Option<String>,
    /// Pairs of a table column and a data column.
    #[arg(map_as_pairs)]
    pairs: Option<Vec<Match>>,
    /// How lists continue.
    #[arg(value_alias("continue", "run_on"), value_alias("run on", "run_on"))]
    lists: Option<Lists>,
    /// Which stories, decks and documents.
    #[arg(kinds("pptx", "docx"), kind_neutral("body", "all"))]
    stories: Option<String>,
    /// A grade: text or a number.
    grade: Option<NumOrStr>,
    /// Values, null for a blank.
    values: Option<Vec<Option<f64>>>,
    /// Slides.
    slides: Option<Vec<IntOrStr<1>>>,
    /// Free-form options.
    options: Option<Map<String, Value>>,
    /// Rows to read.
    #[arg(rename = "from", refused_alias = "markdown_from")]
    source: Option<String>,
}

fn accept<T: ToolArgs>(arguments: Value, kind: Option<&str>) -> (T, Vec<String>) {
    T::accept(arguments, kind).unwrap_or_else(|e| panic!("{}", e.to_json()))
}

/// A tool whose target has a name only one action reads (`edit_chart`'s `slide`).
#[derive(ToolArgs, Debug, PartialEq)]
#[tool(name = "toy_when", description = "Exercise the conditional alias.", mutates)]
struct When {
    /// Document id.
    doc: String,
    /// The object; add: where it goes.
    #[arg(alias_when("slide", "action", "add"))]
    target: Option<String>,
    /// What to do.
    action: String,
}

#[test]
fn alias_when() {
    let (call, notes) = accept::<When>(json!({"doc": "d1", "slide": "2", "action": "add"}), None);
    assert_eq!(call.target.as_deref(), Some("2"));
    assert_eq!(notes, ["slide read as target"]);
    // Another action: the name stays unknown, and is refused as one.
    let error = When::accept(json!({"doc": "d1", "slide": "2", "action": "read"}), None).unwrap_err();
    assert_eq!(error.field(), Some("slide"));
    // Both given while it applies: the call says one thing twice.
    let both = When::accept(json!({"doc": "d1", "slide": "2", "target": "3", "action": "add"}), None);
    assert!(both.unwrap_err().message().contains("say the same"));
    let export = When::spec().export(None);
    assert_eq!(
        export["aliases"],
        json!({"slide": {"name": "target", "when": {"action": "add"}}})
    );
}

#[test]
fn empty_is_absent() {
    let (call, notes) = accept::<Rules>(json!({"doc": "d1", "columns": [], "date_format": ""}), None);
    assert_eq!((call.columns, call.date_format), (None, None));
    assert_eq!(
        notes,
        ["columns ignored: it is empty", "date_format ignored: it is empty"]
    );
    // A null optional is absent everywhere, silently (the OpenAI adapters send every one).
    let (call, notes) = accept::<WordFormat>(json!({"doc": "d1", "bold": null}), None);
    assert_eq!((call.bold, notes.len()), (None, 0));
}

#[test]
fn single_as_list() {
    let (call, notes) = accept::<WordFormat>(json!({"doc": "d1", "targets": "p:A"}), None);
    assert_eq!(call.targets, Some(vec!["p:A".to_owned()]));
    assert!(notes.is_empty());
    let (call, _) = accept::<WordFormat>(json!({"doc": "d1", "find": {"text": "x"}}), None);
    assert_eq!(call.find.unwrap()[0].text, "x");
}

#[test]
fn map_as_pairs() {
    let (call, notes) = accept::<Rules>(
        json!({"doc": "d1", "pairs": {"Region": "region", "Total": "sum"}}),
        None,
    );
    let pairs = call.pairs.unwrap();
    assert_eq!(
        pairs[1],
        Match {
            table: "Total".into(),
            data: "sum".into()
        }
    );
    assert_eq!(notes, ["pairs given as an object: read as 2 pair(s) {table, data}"]);
}

#[test]
fn value_alias() {
    let (call, notes) = accept::<Rules>(json!({"doc": "d1", "lists": "Run On"}), None);
    assert_eq!(call.lists, Some(Lists::RunOn));
    assert_eq!(notes, ["lists 'Run On' read as 'run_on'"]);
    // Never sent: the canonical schema has no valueAliases; the validation schema has.
    let spec = Rules::spec();
    assert!(spec.schema().validation()["properties"]["lists"]["valueAliases"].is_object());
    assert!(spec.schema().canonical()["properties"]["lists"]
        .get("valueAliases")
        .is_none());
}

#[test]
fn argument_alias() {
    let (call, notes) = accept::<WordFormat>(
        json!({"doc": "d1", "top": 6, "find": [{"text": "x", "range": "p:A"}]}),
        None,
    );
    assert_eq!(call.space_before, Some(6.0));
    assert_eq!(call.find.unwrap()[0].within.as_deref(), Some("p:A"));
    // The arguments' own aliases first, then each nested object's, as today's order.
    assert_eq!(notes, ["top read as space_before", "find[0].range read as within"]);
    let aliases: Vec<String> = WordFormat::spec()
        .aliases()
        .iter()
        .map(ooxml_tools::Alias::key)
        .collect();
    assert_eq!(aliases, ["top", "bottom", "find[].range"]);
}

#[test]
fn refused_alias() {
    // Not read as the argument (nor as the nearest name, `markdown` in today's tool): refused
    // as unknown, naming the argument meant.
    let error = Rules::accept(json!({"doc": "d1", "markdown_from": "d:1"}), None).unwrap_err();
    assert_eq!(
        error.message(),
        "unknown argument 'markdown_from'; did you mean 'from'?"
    );
    assert_eq!(error.field(), Some("markdown_from"));
    let (call, _) = accept::<Rules>(json!({"doc": "d1", "from": "d:1"}), None);
    assert_eq!(call.source.as_deref(), Some("d:1"));
    let export = Rules::spec().export(None);
    assert_eq!(export["aliases"]["markdown_from"], json!("refused:from"));
}

#[test]
fn default_for_a_required_argument() {
    let (call, notes) = accept::<ReplaceText>(json!({"doc": "d1", "find": "a", "replace": "b"}), None);
    assert_eq!(call.expect, Expect::One);
    assert_eq!(notes, ["expect not given: read as 'one'"]);
    // Still required in what is sent, so a strict decoder sends it.
    assert_eq!(
        ReplaceText::spec().schema().canonical()["required"],
        json!(["doc", "find", "replace", "expect"])
    );
}

#[test]
fn kind_neutral_fields() {
    let (call, notes) = accept::<Rules>(json!({"doc": "d1", "stories": "all"}), Some("xlsx"));
    assert_eq!(call.stories, None);
    assert_eq!(
        notes,
        ["stories ignored: it applies to pptx and docx, not to this xlsx document"]
    );
    // Another value asks something of the kind: kept, for the handler to refuse.
    let (call, notes) = accept::<Rules>(json!({"doc": "d1", "stories": "layouts"}), Some("xlsx"));
    assert_eq!((call.stories.as_deref(), notes.len()), (Some("layouts"), 0));
    // The empty values are neutral for every kind field.
    let (call, notes) = accept::<ReplaceText>(
        json!({"doc": "d1", "find": "a", "replace": "b", "expect": "all", "range": ""}),
        Some("pptx"),
    );
    assert_eq!((call.range, notes.len()), (None, 1));
}

#[test]
fn kind_fields_values_and_descriptions_in_what_is_sent() {
    let spec = ReplaceText::spec();
    let word = spec.canonical_for(Some(&["docx"]));
    assert!(word["properties"].get("slides").is_none());
    assert_eq!(word["properties"]["stories"]["enum"], json!(["body", "all"]));
    assert_eq!(
        word["properties"]["stories"]["description"],
        json!("Body (default) or all stories.")
    );
    let deck = spec.canonical_for(Some(&["pptx"]));
    assert!(deck["properties"].get("range").is_none());
    assert_eq!(
        deck["properties"]["stories"]["enum"],
        json!(["body", "all", "layouts", "masters"])
    );
    let both = spec.canonical_for(Some(&["docx", "pptx"]));
    assert_eq!(both, spec.canonical_for(None));
    // Still valid in a call: the whole schema is validated.
    let (call, _) = accept::<ReplaceText>(
        json!({"doc": "d1", "find": "a", "replace": "b", "expect": "all", "stories": "masters"}),
        Some("docx"),
    );
    assert_eq!(call.stories, Some(Stories::Masters));
}

#[test]
fn numbers_for_strings_nulls_for_items_and_free_objects() {
    let (call, _) = accept::<Rules>(
        json!({"doc": "d1", "grade": 3.5, "values": [1, null, 2.5], "slides": [2, "s:256"], "options": {"any": 1}}),
        None,
    );
    assert_eq!(call.grade, Some(NumOrStr::Num(3.5)));
    assert_eq!(call.values, Some(vec![Some(1.0), None, Some(2.5)]));
    assert_eq!(call.slides, Some(vec![IntOrStr::Int(2), IntOrStr::Str("s:256".into())]));
    assert_eq!(call.options.unwrap()["any"], json!(1));
    let validation = Rules::spec().schema().validation();
    assert_eq!(
        validation["properties"]["values"]["items"],
        json!({"type": "number", "orNull": true})
    );
    assert_eq!(
        validation["properties"]["grade"],
        json!({"type": "string", "description": "A grade: text or a number.", "orNumber": true})
    );
    // A whole number written as 2.0 is read as 2.
    let (call, _) = accept::<WordFormat>(json!({"doc": "d1", "find": [{"text": "x", "occurrence": 2.0}]}), None);
    assert_eq!(call.find.unwrap()[0].occurrence, Some(2));
}

#[test]
fn arguments_as_json_text() {
    let (call, _) = accept::<WordFormat>(json!("{\"doc\": \"d1\", \"bold\": true}"), None);
    assert_eq!(call.bold, Some(true));
    let (call, _) = accept::<WordSetText>(
        json!({"doc": "d1", "items": "[{\"target\": \"p:A\", \"text\": \"a\\vb\"}]"}),
        None,
    );
    assert_eq!(call.items.unwrap()[0].text, "a\u{b}b");
    let refused = WordSetText::accept(json!(""), None).unwrap_err();
    assert_eq!(refused.message(), "'doc' is required");
}

#[test]
fn exactly_one_of_a_group() {
    let mut spec = WordSetText::spec();
    spec.exactly_one.push(vec!["target".into(), "items".into()]);
    let error = spec.accept(json!({"doc": "d1"})).unwrap_err();
    assert_eq!(error.message(), "give exactly one of target, items");
    assert_eq!(error.field(), Some("target"));
    let error = spec
        .accept(json!({"doc": "d1", "target": "p:A", "items": []}))
        .unwrap_err();
    assert_eq!(error.message(), "give exactly one of target, items; got target, items");
    assert_eq!(error.field(), Some("items"));
    assert!(spec.accept(json!({"doc": "d1", "target": "p:A"})).is_ok());
}

#[test]
fn a_misplaced_attribute_is_a_definition_problem() {
    #[derive(ToolArgs)]
    #[tool(name = "toy_wrong", description = "Wrong attributes.")]
    #[allow(dead_code)]
    struct Wrong {
        /// Document id.
        doc: String,
        /// A flag.
        #[arg(minimum = 1, single_as_list)]
        flag: Option<bool>,
        /// Required, with empty_is_absent.
        #[arg(empty_is_absent)]
        name: String,
    }
    assert_eq!(
        Wrong::problems(),
        [
            "flag: minimum does not apply to a boolean",
            "flag: single_as_list does not apply to a boolean",
            "name: empty_is_absent on a required field",
        ]
    );
}

#[test]
fn calls_are_taken_on_many_threads_at_once() {
    // Nothing in the contract is shared or locked: specs are values, and the interpreter
    // lock (absent on 3.15t) is never needed for safety.
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ooxml_tools::ToolSpec>();
    assert_send_sync::<ooxml_tools::ToolError>();
    assert_send_sync::<ooxml_tools::ToolResult>();
    let threads: Vec<_> = (0..8)
        .map(|i| {
            std::thread::spawn(move || {
                let (call, notes) = WordFormat::accept(json!({"doc": format!("d{i}"), "top": i}), None).unwrap();
                assert_eq!(notes, ["top read as space_before"]);
                call.doc
            })
        })
        .collect();
    let docs: Vec<String> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(docs.len(), 8);
}

/// A tool whose sources take rows, and one of them one value as well.
#[derive(ToolArgs, Debug, PartialEq)]
#[tool(name = "toy_sources", description = "Read sources.")]
struct Sourced {
    /// Document id.
    doc: String,
    /// Rows only.
    #[arg(rename = "from", sources)]
    rows: Option<String>,
    /// Rows, or one value where rows are refused.
    #[arg(sources, rows_or_one)]
    field: Option<String>,
}

/// `rows_or_one` marks a source that may also name one value; the host reads every other
/// source as rows only. The spec's export is unchanged by it (never sent).
#[test]
fn rows_or_one_marks_a_source_that_may_name_one_value() {
    use ooxml_tools::Holding;
    let spec = Sourced::spec();
    assert_eq!(spec.paths(Holding::Sources), ["from", "field"]);
    assert_eq!(spec.paths(Holding::RowsOrOne), ["field"]);
    let export = spec.export(None);
    assert_eq!(export["sources"], json!(["from", "field"]));
    assert!(!export.to_string().contains("rows_or_one"));
}

/// The arguments as accepted, written out (order kept), with the notes; and the same from
/// [`ooxml_tools::validate`], which reads them borrowed.
fn accepted_text(arguments: &Value) -> (String, Vec<String>) {
    let spec = Rules::spec();
    let accepted = spec
        .accept(arguments.clone())
        .unwrap_or_else(|e| panic!("{}", e.to_json()));
    let mut notes = Vec::new();
    let borrowed = ooxml_tools::validate(&spec.arguments, arguments, &mut notes).unwrap();
    let text = serde_json::to_string(&accepted.arguments).unwrap();
    assert_eq!(serde_json::to_string(&borrowed).unwrap(), text);
    (text, accepted.notes)
}

/// What passes as given is moved into the accepted arguments, never copied (phase 5, A3);
/// what an intent rule reads as another value is rebuilt there and only there: the result
/// is byte for byte what a rebuild of every value gave, in the schema's order.
#[test]
fn accepted_as_given_or_rebuilt_where_read_as_another() {
    let cases = [
        // as given, in the schema's order: the same
        (
            json!({"doc": "d1", "slides": [1, "2-3"], "values": [1.5, null, 2.0], "options": {"z": 1, "a": [2]}}),
            r#"{"doc":"d1","values":[1.5,null,2.0],"slides":[1,"2-3"],"options":{"z":1,"a":[2]}}"#,
        ),
        // another order: the schema's; a null optional left out
        (
            json!({"options": {"b": null}, "lists": null, "grade": 2, "doc": "d1"}),
            r#"{"doc":"d1","grade":2,"options":{"b":null}}"#,
        ),
        // 3.0 read as 3 deep in an array; the items before and after as given
        (
            json!({"doc": "d1", "slides": [1, 3.0, "4", 5]}),
            r#"{"doc":"d1","slides":[1,3,"4",5]}"#,
        ),
        // an alias of a value, an empty value left out, pairs from an object
        (
            json!({"doc": "d1", "lists": "continue", "columns": [], "pairs": {"A": "a"}}),
            r#"{"doc":"d1","pairs":[{"table":"A","data":"a"}],"lists":"run_on"}"#,
        ),
        // pair items in the schema's order
        (
            json!({"doc": "d1", "pairs": [{"data": "a", "table": "A"}, {"table": "B", "data": "b"}]}),
            r#"{"doc":"d1","pairs":[{"table":"A","data":"a"},{"table":"B","data":"b"}]}"#,
        ),
    ];
    for (arguments, want) in cases {
        let (text, _) = accepted_text(&arguments);
        assert_eq!(text, want, "{arguments}");
    }
    let (_, notes) = accepted_text(&json!({"doc": "d1", "lists": "continue", "columns": [], "pairs": {"A": "a"}}));
    assert_eq!(
        notes,
        [
            "columns ignored: it is empty",
            "pairs given as an object: read as 1 pair(s) {table, data}",
            "lists 'continue' read as 'run_on'"
        ]
    );
}

/// A shadow, as an object or as its one word.
#[derive(ToolArgs, Debug, PartialEq)]
struct Shade {
    #[arg(sent_required)]
    color: Option<String>,
    #[arg(sent_required, minimum = 0)]
    blur: Option<f64>,
}

/// A tool whose definition shows other arguments than it reads.
#[derive(ToolArgs, Debug, PartialEq)]
#[tool(name = "toy_shown", description = "Exercise what a definition shows.", mutates)]
struct Shown {
    doc: String,
    #[arg(sent_required, single_as_list)]
    targets: Option<Vec<String>>,
    #[arg(not_sent)]
    target: Option<String>,
    #[arg(text_as = "color")]
    shade: Option<Shade>,
}

/// `sent_required`, `not_sent`, `text_as`: the definition's required list and its keys are not
/// what a call is held to.
#[test]
fn a_definition_may_show_less_and_require_more_than_a_call_needs() {
    let shown = Shown::spec().canonical_for(None);
    assert_eq!(shown["required"], json!(["doc", "targets"]));
    assert_eq!(shown["properties"].get("target"), None);
    assert_eq!(shown["properties"]["shade"]["required"], json!(["color", "blur"]));
    assert!(!shown.to_string().contains("sentRequired") && !shown.to_string().contains("orText"));
    let (old, notes) = Shown::accept(json!({"doc": "d1", "target": "256.3"}), None).unwrap();
    assert_eq!(
        (old.target.as_deref(), old.targets, notes.len()),
        (Some("256.3"), None, 0)
    );
    let (word, notes) = Shown::accept(json!({"doc": "d1", "shade": "none"}), None).unwrap();
    let shade = Shade {
        color: Some("none".to_owned()),
        blur: None,
    };
    assert_eq!(word.shade, Some(shade));
    assert_eq!(notes.len(), 1);
    let refused = Shown::accept(json!({"doc": "d1", "aim": "256.3"}), None).unwrap_err();
    let refused = refused.to_json().to_string();
    assert!(
        refused.contains("targets") && !refused.contains("\"target\""),
        "{refused}"
    );
}

/// A look, named once and used often.
#[derive(ToolArgs, Debug, PartialEq)]
struct Look {
    #[arg(minimum = 1, numeric_text)]
    size: Option<f64>,
    #[arg(numeric_text)]
    level: Option<i64>,
    color: Option<String>,
}

/// A tool whose call names its looks: never strict, so its own order stands.
#[derive(ToolArgs, Debug, PartialEq)]
#[tool(name = "toy_named", description = "Exercise named values.", mutates, strict = false)]
struct Looks {
    /// Document id.
    doc: String,
    /// Looks by name.
    looks: Option<Named<Look>>,
    /// The look taken.
    look: NameOr<Look>,
}

/// The same in a tool that may be sent strict: a problem of its definition.
#[derive(ToolArgs, Debug, PartialEq)]
#[tool(name = "toy_strict", description = "Named values, strict.", mutates)]
struct StrictLooks {
    /// Document id.
    doc: String,
    /// Looks by name.
    looks: Option<Named<Look>>,
}

/// `Named`, `NameOr`, `numeric_text`: what is sent, and what is read as what.
#[test]
fn values_are_named_once_and_each_is_checked_by_its_path() {
    assert_eq!(Looks::problems(), [""; 0]);
    assert_eq!(StrictLooks::problems(), ["$.looks: named values in a strict tool"]);
    let sent = Looks::spec().canonical_for(None);
    let names: Vec<&String> = sent["properties"].as_object().unwrap().keys().collect();
    assert_eq!(names, ["doc", "looks", "look"]);
    assert_eq!(
        sent["properties"]["looks"],
        json!({"type": "object", "description": "Looks by name.", "additionalProperties": true})
    );
    assert_eq!(sent["properties"]["look"]["type"], "string");

    let look = || Look {
        size: Some(13.0),
        level: Some(2),
        color: None,
    };
    let list = "looks given as a list: read by its names";
    for (looks, said) in [
        (json!({"head": {"size": 13, "level": 2}}), None),
        (json!({"head": {"size": " 13.0", "level": "2"}, "gone": null}), None),
        (json!([{"name": "head", "size": 13, "level": 2}]), Some(list)),
    ] {
        let (read, notes) = Looks::accept(json!({"doc": "d1", "looks": looks, "look": "head"}), None).unwrap();
        assert_eq!(read.looks, Some(Named(vec![("head".to_owned(), look())])), "{looks}");
        assert_eq!(read.look, NameOr::Name("head".to_owned()));
        assert_eq!(notes.first().map(String::as_str), said);
    }
    let itself = json!({"doc": "d1", "look": {"size": "13", "level": 2}});
    let (read, _) = Looks::accept(itself, None).unwrap();
    assert_eq!(read.look, NameOr::Given(Box::new(look())));

    for (looks, field) in [
        (json!({"head": {"colour": "red"}}), "looks.head.colour"),
        (json!({"head": {"size": "big"}}), "looks.head.size"),
        (json!({"head": {"level": "1.5"}}), "looks.head.level"),
        (json!([{"name": "head", "size": 0}]), "looks[0].size"),
        (json!("head"), "looks"),
        (json!(["head"]), "looks"),
    ] {
        let refused = Looks::accept(json!({"doc": "d1", "looks": looks, "look": "head"}), None).unwrap_err();
        assert_eq!(refused.field(), Some(field), "{looks}");
        // what the refusal gives works
        if let Some(call) = refused.to_json().get("try_call") {
            assert!(Looks::accept(call["arguments"].clone(), None).is_ok(), "{call}");
        }
    }
}
