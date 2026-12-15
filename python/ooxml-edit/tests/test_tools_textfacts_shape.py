"""Braces shaped like a reference that names no source (round 50), and a required argument a
batch's op leaves out (``replace_text``'s ``expect``).

``{{x/#1/name}}`` -- a reference without its ``d:`` -- was written as text, braces and all.  It
is refused now, naming the reference meant and how braces are written as text (``\\{{``); braces
around anything else (a template's ``{{name}}``) stay text, as before.  The tools that write
text are the Rust host's: the agents' suites hold the refusal in a call.
"""

from __future__ import annotations

import pytest

from ooxml_edit.tools import shared, textfacts


KNOWN = ["d:", "t:"]


@pytest.mark.parametrize("inside, meant", [
    ("by_item/#1/rating", ["d:by_item/#1/rating"]),                 # the prefix left out
    ("x/*/rating", ["d:x/*/rating"]),
    ("by_item/N-1/rating", ["d:by_item/N-1/rating"]),               # a dataset's id first
    ("d2/#1/rating", ["d2/t:<table>/#1/rating", "d:<dataset>/#1/rating"]),   # a document's handle
    ("D:by_item/#1/rating", ["d:by_item/#1/rating"]),               # other capitals, spacing
    ("d : by_item", ["d:by_item"]),
    ("ds:by_item/#1/rating", ["d:by_item/#1/rating"]),              # a word for a dataset
    ("table:checks/#1/rating", ["t:checks/#1/rating"]),
    ("src:x/#1/y", ["d:x/#1/y", "t:x/#1/y"]),                       # some prefix, then a path
])
def test_braces_shaped_like_a_reference_name_the_one_meant(inside, meant):
    assert textfacts.misread(inside, KNOWN, ["by_item"]) == meant


@pytest.mark.parametrize("inside", [
    "name", " first_name ", "client.name", "TODO: see a/b", "and/or", "1/2", "http://example.com/a",
    "d:", "Note: x", "TODO: a/b", "Note:x/y", "see: by_item/#1/rating", "d:by_item/#1/rating", "t:checks/#1/rating", "'x/#1'",
])
def test_other_braces_are_no_reference(inside):
    assert textfacts.misread(inside, KNOWN, ["by_item"]) == []


# -- replace_text's expect, left out ---------------------------------------------------------------


def test_expect_stays_required_in_the_definition():
    spec = shared.definition("replace_text")
    assert "expect" in spec.schema["required"] and spec.defaults == {"expect": "one"}
