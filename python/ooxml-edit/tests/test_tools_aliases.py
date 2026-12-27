"""Aliases a model naturally writes, read before validation, and refusals that say what would
do: value aliases, argument-name aliases, "did you mean" and the retry key, on an application's own
tools (the format tools' are the Rust host's)."""

from __future__ import annotations

import datetime as dt

import pytest

from ooxml_edit.tools import (AliasWhen, Result, SubsetError, Toolbox, array, check_subset, integer,
                              names_as, number, obj, string, tool, validate_call)
from ooxml_edit.tools import fold_ref
from ooxml_edit.tools.registry import build_schema
from ooxml_edit.tools.schema import CallError, canonical, close_match


CLOCK = lambda: dt.datetime(2026, 10, 14, 12, 0, tzinfo=dt.timezone.utc)  # noqa: E731

FIT = string("Default none.", enum=["none", "normal", "shape"],
             aliases={"shrink": "normal", "resize": "shape"}, optional=True)


@tool("t_fit", "Set how text fits its box.",
      {"fit": FIT, "key": string("Retry key.", optional=True)},
      mutates=True)
def t_fit(call, fit="none", key=None):
    return Result(summary=f"fit {fit}", data={"fit": fit})


@tool("t_set", "Set an item's text.",
      {"item": integer("Item.", minimum=1),
       "text": string("Text."), "color": string("Colour.", optional=True)},
      mutates=True,
      aliases={"position": "item", "names": lambda a: "text" if a.get("item") == 1 else None})
def t_set(call, item, text, color=None):
    return Result(summary=f"set {item}", data={"item": item, "text": text})


@tool("t_count", "Count to a number, or name columns.",
      {"columns": integer("How many.", minimum=1, optional=True),
       "from_columns": array(string(), "Columns by name.", optional=True)},
      aliases={"columns": names_as("columns", "from_columns")})
def t_count(call, columns=None, from_columns=None):
    return Result(summary="counted", data={"columns": columns, "from_columns": from_columns})


@tool("t_style", "Style items.",
      {"items": array(obj({"target": string("Item."),
                           "box": obj({"x": number(), "w": number()}, "Box.", optional=True),
                           "space_before": number("Before.", optional=True),
                           "space_after": number("After.", optional=True),
                           "anchor": string("Anchor.", optional=True)}), "Items.")},
      mutates=True,
      aliases={"items[].top": "space_before", "items[].bottom": "space_after"})
def t_style(call, items):
    return Result(summary="styled", data={"items": items})


TOOLS = [t_fit, t_set, t_count, t_style]


@pytest.fixture
def toolbox():
    with Toolbox(TOOLS) as box:
        yield box


@pytest.fixture
def session(toolbox):
    return toolbox.session(clock=CLOCK)


# -- value aliases -------------------------------------------------------------------------------


def test_a_value_alias_is_read_as_its_value_with_a_warning(toolbox, session):
    result = toolbox.dispatch(session, "t_fit", {"fit": "shrink"})
    assert result.ok and result.data == {"fit": "normal"}
    assert result.warnings[0] == "fit 'shrink' read as 'normal'"
    result = toolbox.dispatch(session, "t_fit", {"fit": "Resize"})
    assert result.ok and result.data == {"fit": "shape"}


def test_value_aliases_are_never_sent():
    assert "valueAliases" not in str(canonical(t_fit.schema))
    assert t_fit.schema["properties"]["fit"]["valueAliases"] == {"shrink": "normal",
                                                                  "resize": "shape"}


def test_a_value_alias_must_read_as_an_enum_value():
    bad = build_schema({"fit": string("Fit.", enum=["none"], aliases={"shrink": "normal"})})
    with pytest.raises(SubsetError, match="not in the enum"):
        check_subset(bad, allow_bounds=True)
    with pytest.raises(SubsetError, match="outside the subset"):
        check_subset(bad)


# -- did you mean --------------------------------------------------------------------------------


def test_an_enum_refusal_says_did_you_mean(toolbox, session):
    result = toolbox.dispatch(session, "t_fit", {"fit": "Normal"})
    assert result.error.code == "invalid_arguments"
    assert "did you mean 'normal'?" in result.error.message
    assert result.error.valid_options == ["none", "normal", "shape"]
    result = toolbox.dispatch(session, "t_fit", {"fit": "sideways"})
    assert "did you mean" not in result.error.message


def test_an_unknown_argument_says_did_you_mean(toolbox, session):
    result = toolbox.dispatch(session, "t_set", {"item": 2, "text": "a",
                                                 "colour": "accent1"})
    assert result.error.field == "colour"
    assert result.error.message == "unknown argument 'colour'; did you mean 'color'?"


PRESETS = ["textbox", "rect", "roundRect", "round1Rect", "ellipse", "triangle", "other"]


@pytest.mark.parametrize("given, meant", [
    ("rectangle", "rect"),            # a prefix beats difflib's 'triangle'
    ("round", "roundRect"),           # the longest shared prefix, then the nearest
    ("roundRectangle", "roundRect"),
    ("rndrect", "roundRect"),         # an abbreviation
    ("Round-Rect", "roundRect"),      # case and separators
    ("trinagle", "triangle"),         # difflib
    ("x", None), ("zzz", None)])
def test_close_match_ranks_prefixes_and_abbreviations_before_difflib(given, meant):
    assert close_match(given, PRESETS) == meant


def test_close_match_still_finds_a_typo():
    assert close_match("nomral", ["none", "normal", "shape"]) == "normal"


def test_close_match():
    assert close_match("Accent-1", ["accent_1", "b"]) == "accent_1"
    assert close_match("insde_end", ["inside_end", "inside_base"]) == "inside_end"
    assert close_match("zzz", ["inside_end"]) is None


def test_validate_call_notes():
    notes: list[str] = []
    schema = build_schema({"items": array(build_param())})
    assert validate_call(schema, {"items": [{"fit": "SHRINK"}]}, notes) == {
        "items": [{"fit": "normal"}]}
    assert notes == ["items[0].fit 'SHRINK' read as 'normal'"]
    with pytest.raises(CallError):
        validate_call(schema, {"items": [{"fit": "squash"}]})


def build_param():
    from ooxml_edit.tools import obj
    return obj({"fit": FIT})


# -- argument-name aliases -----------------------------------------------------------------------


def test_an_argument_alias_is_renamed_with_a_warning(toolbox, session):
    result = toolbox.dispatch(session, "t_set", {"position": 2, "text": "a"})
    assert result.ok and result.data == {"item": 2, "text": "a"}
    assert result.warnings == ["position read as item"]


def test_an_alias_and_its_name_together_are_refused(toolbox, session):
    result = toolbox.dispatch(session, "t_set", {"position": 2, "item": 2,
                                                 "text": "a"})
    assert result.error.code == "invalid_arguments" and result.error.field == "position"
    assert "give item only" in result.error.message


def test_a_conditional_alias_applies_only_when_it_says_so(toolbox, session):
    result = toolbox.dispatch(session, "t_set", {"item": 1, "names": "x"})
    assert result.ok and result.data["text"] == "x"
    result = toolbox.dispatch(session, "t_set", {"item": 2, "names": "x",
                                                 "text": "y"})
    assert result.error.message.startswith("unknown argument 'names'")


def test_a_parameter_whose_value_can_only_mean_another(toolbox, session):
    result = toolbox.dispatch(session, "t_count", {"columns": ["a", "b"]})
    assert result.ok and result.data == {"columns": None, "from_columns": ["a", "b"]}
    assert result.warnings == ["columns read as from_columns"]
    result = toolbox.dispatch(session, "t_count", {"columns": 3})
    assert result.ok and result.data == {"columns": 3, "from_columns": None}
    assert result.warnings == []
    # Numbers written as strings, or names given with from_columns, are not read as it.
    result = toolbox.dispatch(session, "t_count", {"columns": ["3"]})
    assert result.error.field == "columns" and not result.warnings
    result = toolbox.dispatch(session, "t_count", {"columns": ["a"],
                                                   "from_columns": ["a"]})
    assert result.error.field == "columns"


def test_alias_definitions_are_checked():
    with pytest.raises(SubsetError, match="which is a parameter"):
        tool("t_x", "X.", {"doc": string("Doc."), "a": string("A.")},
             aliases={"a": "doc"})(lambda call, doc, a: None)
    with pytest.raises(SubsetError, match="which is not a parameter"):
        tool("t_x", "X.", {"doc": string("Doc.")}, aliases={"b": "c"})(lambda call, doc: None)


def test_a_conditional_alias_definition_names_parameters():
    """An alias read only while an argument has a value (:class:`AliasWhen`) names a
    parameter to read as and an argument to watch, both the tool's own; the Rust export
    writes the same entry."""
    params = {"doc": string("Doc."), "target": string("Target."),
              "action": string("Action.", enum=["add", "read"])}
    defined = tool("t_x", "X.", params, aliases={"slide": AliasWhen("target", "action", "add")})(
        lambda call, doc, target, action: None)
    when = defined.aliases["slide"]
    assert when({"action": "add"}) == "target" and when({"action": "read"}) is None
    assert when.exported() == {"name": "target", "when": {"action": "add"}}
    with pytest.raises(SubsetError, match="'slide' as 'chart', which is not a parameter"):
        tool("t_x", "X.", params, aliases={"slide": AliasWhen("chart", "action", "add")})(
            lambda call, doc, target, action: None)
    with pytest.raises(SubsetError, match="while 'mode' is 'add', which is not a parameter"):
        tool("t_x", "X.", params, aliases={"slide": AliasWhen("target", "mode", "add")})(
            lambda call, doc, target, action: None)
    with pytest.raises(SubsetError, match="which is a parameter"):
        tool("t_x", "X.", params, aliases={"doc": AliasWhen("target", "action", "add")})(
            lambda call, doc, target, action: None)


# -- the retry key -----------------------------------------------------------------


def test_a_key_on_a_tool_without_one_explains_why(toolbox, session):
    result = toolbox.dispatch(session, "t_set", {"item": 1, "text": "a",
                                                 "key": "k1"})
    assert result.error.field == "key"
    assert "retry key is for the tools that create something" in result.error.message
    assert "safe to repeat" in result.error.message


# -- round 6: folded ref names, namespaced tools in a batch, nesting -----------------------------


@pytest.mark.parametrize("name, folded", [
    ("recNow", "rec_now"), ("scale-note", "scale_note"), ("HTTPLink", "http_link"),
    ("Sales-2024", "sales_2024"), ("rec_now", "rec_now"),
    ("A1", None), ("big chart", None), ("2nd", None), ("x" * 40, None), ("$x", None)])
def test_fold_ref(name, folded):
    assert fold_ref(name) == folded


def test_a_namespaced_tool_at_the_top_level(toolbox, session):
    result = toolbox.dispatch(session, "functions.t_set", {"item": 2, "text": "a"})
    assert result.ok and result.tool == "t_set"
    assert result.warnings == ["tool 'functions.t_set' read as 't_set'"]


def test_a_nested_alias_is_read_with_its_place(toolbox, session):
    result = toolbox.dispatch(session, "t_style", {"items": [
        {"target": "a"}, {"target": "b", "top": 6, "bottom": 4}]})
    assert result.ok and result.data["items"][1] == {"target": "b", "space_before": 6,
                                                     "space_after": 4}
    assert result.warnings == ["items[1].top read as space_before",
                               "items[1].bottom read as space_after"]
    result = toolbox.dispatch(session, "t_style", {"items": [
        {"target": "b", "top": 6, "space_before": 4}]})
    assert result.error.field == "items[0].top" and "give space_before only" in result.error.message


def test_nested_alias_definitions_are_checked():
    params = {"doc": string("Doc."), "items": array(obj({"a": string()}), "Items.")}
    with pytest.raises(SubsetError, match="which is a parameter"):
        tool("t_x", "X.", params, aliases={"items[].a": "a"})(lambda call, doc, items: None)
    with pytest.raises(SubsetError, match="which is not a parameter"):
        tool("t_x", "X.", params, aliases={"items[].b": "c"})(lambda call, doc, items: None)
    with pytest.raises(SubsetError, match="in no object parameter"):
        tool("t_x", "X.", params, aliases={"rows[].b": "a"})(lambda call, doc, items: None)



def test_a_list_given_to_a_string_means_the_named_list_whatever_it_holds():
    meant = names_as("category", "categories", any_list=True)
    assert meant({"category": ["Alpha", 2024]}) == "categories"
    assert meant({"category": "Alpha"}) is None
    assert meant({"category": ["Alpha"], "categories": ["Beta"]}) is None
    assert names_as("columns", "from_columns")({"columns": ["Alpha", 2024]}) is None
