"""Values styled by a scale given once: ``style_by_value`` and ``check``'s ``scale`` (round 36).

The toy: a board (kind ``pptx``) of labelled values, each with the step it is styled with
now; its ``scale_values`` hook reads a scale's targets (an address, a column ``col:<n>``,
``{{...}}`` references to the values it says were written by reference) and its writer
sets the steps.  Every value is made up.
"""

from __future__ import annotations

import dataclasses

import pytest
from ooxml_common.locales import Locale

from ooxml_edit.contrast import luminance, ratio, readable_text
from ooxml_edit import provenance
from ooxml_edit.tools import ToolError, shared
from ooxml_edit.tools.scales import (column_target, parse, read_value, reference_matches,
                                     reference_target)

NL_BE = dataclasses.replace(Locale(), decimal_separator=",", thousands_separator=".",
                            date_order="dmy", language="nl-BE", list_separator=";")
EN = Locale()

SCALE = {"name": "Score",
         "steps": [{"min": 1, "fill": "C62828", "label": "Low"},
                   {"min": 2.5, "fill": "F9A825"},
                   {"min": 4, "fill": "2E7D32", "label": "High"}],
         "targets": ["a1", "a2"]}


def scale(**changes):
    return {**SCALE, **changes}


# -- reading a scale -----------------------------------------------------------------------------


def test_white_or_black_text_is_the_one_of_more_contrast():
    assert ratio("FFFFFF", "000000") == pytest.approx(21.0)
    assert luminance("#FFFFFF") == pytest.approx(1.0)
    assert readable_text("2E7D32") == ("FFFFFF", 5.13)
    assert readable_text("F9A825") == ("000000", 10.66)
    assert readable_text("767676") == ("000000", 4.62)        # white has 4.54
    found = parse(SCALE)
    assert [(s.text, s.rule) for s in found.steps] == [("FFFFFF", "auto"), ("000000", "auto"),
                                                       ("FFFFFF", "auto")]
    assert found.notes == ()
    forced = parse(scale(steps=[{"min": 1, "fill": "F9A825", "text": "white"}]))
    assert forced.steps[0].text == "FFFFFF" and forced.steps[0].contrast < 4.5
    assert "below WCAG's 4.5:1" in forced.notes[0] and "text auto" in forced.notes[0]


def test_steps_take_ranges_from_their_min_to_the_next():
    found = parse(SCALE)
    assert found.by == "range" and found.name == "Score"
    assert [found.due(t, EN)[0].n for t in ("1", "2.49", "2.5", "3.99", "4", "17")] == [1, 1, 2, 2, 3, 3]
    step, why = found.due("0.5", EN)
    assert step is None and why == "0.5 is below the first step's min 1"
    assert found.style_name(found.steps[0]) == "Score 1 Low"
    assert found.style_name(found.steps[1]) == "Score 2"
    assert found.step_of_style("Score 3 High") == 2
    assert found.step_of_style("score 3 Excellent") == 2        # a label changed since
    assert found.step_of_style("Score 4") is None and found.step_of_style("Scores 1") is None


def test_a_max_makes_a_gap_that_is_meant():
    found = parse(scale(steps=[{"min": 1, "max": 2, "fill": "C62828"},
                               {"min": 3, "fill": "2E7D32"}]))
    assert found.notes == ("values above 2 and below 3 are in no step (step 1's max): skipped",)
    step, why = found.due("2.5", EN)
    assert step is None and why == "2.5 is in no step: between step 1's max 2 and step 2's min 3"


def test_steps_out_of_order_or_overlapping_are_refused_with_the_way_out():
    with pytest.raises(ToolError) as refused:
        parse(scale(steps=[{"min": 3, "fill": "2E7D32"}, {"min": 1, "fill": "C62828"}]))
    assert "lowest first" in refused.value.message and "[1.0, 3.0]" in refused.value.message
    with pytest.raises(ToolError) as refused:
        parse(scale(steps=[{"min": 1, "max": 3, "fill": "C62828"}, {"min": 2, "fill": "2E7D32"}]))
    assert "overlap" in refused.value.message
    with pytest.raises(ToolError) as refused:
        parse(scale(steps=[{"min": 1, "fill": "C62828"}, {"value": "5", "fill": "2E7D32"}]))
    assert "mix min and value" in refused.value.message
    with pytest.raises(ToolError) as refused:
        parse(scale(steps=[{"fill": "C62828"}]))
    assert "says no values" in refused.value.message
    with pytest.raises(ToolError) as refused:
        parse(scale(steps=[{"min": 1, "fill": "green"}]))
    assert refused.value.message.startswith("steps[0].fill 'green' is not a colour")
    assert refused.value.field == "scale" and refused.value.details["example"]["steps"]
    with pytest.raises(ToolError):
        parse(scale(targets=[]))
    with pytest.raises(ToolError):
        parse(scale(name="Level 2"))                 # its styles' numbers would run on


def test_exact_values_and_texts():
    found = parse(scale(steps=[{"value": n, "fill": f} for n, f in
                               ((1, "C62828"), (2, "EF6C00"), (3, "F9A825"), (4, "7CB342"),
                                (5, "2E7D32"))]))
    assert found.by == "value"
    assert found.due("3", EN)[0].n == 3 and found.due("3,0", NL_BE)[0].n == 3
    assert found.due("3.5", EN) == (None, "3.5 is no step's value; steps take 1, 2, 3, 4, 5")
    with pytest.raises(ToolError) as refused:
        parse(scale(steps=[{"value": 1, "fill": "C62828"}, {"value": 2, "fill": "F9A825"},
                           {"value": 4, "fill": "2E7D32"}]))
    assert "no step takes 3" in refused.value.message and "min/max" in refused.value.message
    texts = parse(scale(steps=[{"value": "Low", "fill": "C62828"}, {"value": "High", "fill": "2E7D32"}]))
    assert texts.by == "text" and texts.due("  high ", EN)[0].n == 2
    assert texts.due("Medium", EN) == (None, "'Medium' is no step's text; steps take 'Low', 'High'")
    with pytest.raises(ToolError):
        parse(scale(steps=[{"value": "Low", "fill": "C62828"}, {"value": "low", "fill": "2E7D32"}]))


def test_a_value_is_one_number_in_the_locale():
    assert read_value("2,5", NL_BE) == 2.5 and read_value("2.5", EN) == 2.5
    assert read_value("1.234,5", NL_BE) == 1234.5 and read_value("1,234.5", EN) == 1234.5
    assert read_value("85 %", EN) == 85 and read_value("3/5", EN) == 3
    assert read_value("3 out of 5", EN) == 3 and read_value("−2", EN) == -2
    assert read_value("n/a", EN) is None and read_value("2 of 3", EN) is None
    assert read_value("Score 3", EN) is None and read_value("", EN) is None


def test_targets_name_columns_and_references():
    assert column_target("t:3A1F09C2/col2") == ("t:3A1F09C2", 2)
    assert column_target("256.7/col0") == ("256.7", 0) and column_target("256.7/cell0,1") is None
    assert reference_target("{{d:scores/*/score}}") == "d:scores/*/score"
    assert reference_target("d:scores") is None
    assert reference_matches("d:scores/*/score", "d:scores/North/score")
    assert reference_matches("d:scores/*/score", "d:Scores/North/score:0.0")
    assert not reference_matches("d:scores/*/score", "d:scores/North/rate")
    assert reference_matches("*", "t:costs/#3/total")


# -- the toy board ---------------------------------------------------------------------------------


def test_the_definitions():
    tool = shared.definition("style_by_value")
    assert tool.group == shared.MISC and tool.mutates
    assert set(tool.canonical["properties"]) == {"doc", "scale", "preview"}
    assert tool.canonical["properties"]["scale"]["properties"]["show"]["enum"] == ["value", "label"]
    assert shared.definition("check").canonical["properties"]["scale"]["properties"]["show"]
    steps = tool.canonical["properties"]["scale"]["properties"]["steps"]["items"]
    assert set(steps["properties"]) == {"fill", "min", "max", "value", "text", "label"}
    check = shared.definition("check").canonical["properties"]["scale"]
    assert "description" not in check["properties"]["steps"]["items"]["properties"]["fill"]
    assert tool.reads({"preview": True})
    assert not tool.reads({})
    labelled = {"scale": scale(show="label")}
    assert tool.value_reads(labelled)
    assert shared.definition("check").value_reads(labelled)
    assert not shared.definition("check").value_reads({"scale": SCALE})


# -- labels (round 38) ---------------------------------------------------------------------------

LABELLED = [{"min": 1, "fill": "C62828", "label": "Low"},
            {"min": 2.5, "fill": "F9A825", "label": "Middle"},
            {"min": 4, "fill": "2E7D32", "label": "High"}]


def labels(**changes):
    return scale(**{"steps": LABELLED, "show": "label", **changes})


def test_a_label_follows_edits_of_its_own_text():
    def one(text, at=0, p=0, **more):
        return {"p": p, "at": at, "text": text, "value": 1.4, **more}

    whole = [one("Low")]
    assert provenance.labels_after_edit(whole, "Low", "Lowish") == [one("Lowish")]
    assert provenance.labels_after_edit(whole, "Low", "2,7") == [one("2,7")]
    assert provenance.labels_after_edit(whole, "Low", "") == []
    inner = [one("Low", at=7)]
    old = "Level: Low here"
    assert provenance.labels_after_edit(inner, old, "Level: Lower here") == [one("Lower", at=7)]
    assert provenance.labels_after_edit(inner, old, "Our level: Low here") == [one("Low", at=11)]
    assert provenance.labels_after_edit(inner, old, "Level: Low there") == [one("Low", at=7)]
    assert provenance.labels_after_edit(inner, old, "Level: Lo") == []         # past its edge
    assert provenance.labels_after_edit(inner, old, "Level: Hi here") == [one("Hi", at=7)]
    assert provenance.labels_after_edit(inner, old, old) == inner
    # A fact, by contrast, goes with an edit of its text; read without the text it was
    # kept with, a whole holder's label is its text now.
    assert provenance.facts_after_edit(inner, old, "Level: Lower here") == []
    assert provenance.labels_found(whole, "Medium", whole=True) == [one("Medium")]
    assert provenance.labels_found(whole, "Medium") == []


def test_show_label_needs_a_label_per_step_none_twice():
    assert parse(labels()).labels and parse(labels(show="labels")).show == "label"
    assert not parse(SCALE).labels and parse(scale(show="")).show == "value"
    with pytest.raises(ToolError) as refused:
        parse(scale(show="label"))                      # step 2 has no label
    assert "step 2 has none: give every step a label" in refused.value.message
    with pytest.raises(ToolError) as refused:
        parse(labels(steps=[{**LABELLED[0]}, {**LABELLED[1], "label": "low"}]))
    assert "steps 1 and 2 are both labelled 'low'" in refused.value.message
    with pytest.raises(ToolError) as refused:
        parse(scale(show="name"))
    assert "value (the text is the value, the default) or label" in refused.value.message
    found = parse(labels())
    assert found.step_of_label(" high ").n == 3 and found.step_of_label("2") is None


