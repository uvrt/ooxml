"""Round 9: a batch op's ``comment`` and ``note`` (N4), and what a name that is no tool
most likely means -- a tool, and an action of it (N5).  Made-up tools and calls only."""

from __future__ import annotations



from ooxml_edit.tools.hints import singular



# -- N5: the tool and action a name means ----------------------------------------------------------


def test_singular():
    assert [singular(word) for word in ("pages", "categories", "series", "class", "row",
                                        "boxes", "classes")] == [
        "page", "category", "series", "class", "row", "box", "class"]


# -- N4: a batch op's comment ----------------------------------------------------------------------


# -- a withdrawn tool is refused with its way out (decision 6, R4 #11c) -----------------------------


