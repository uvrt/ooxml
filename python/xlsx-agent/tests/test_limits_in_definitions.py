"""What tool definitions say of an application's limits (round 77): the toolbox's own number,
filled in when it makes them, or none.  The three agents' tools and the data tools, as each
provider is sent them."""

from __future__ import annotations

import dataclasses
import json
import re

import pytest

from ooxml_edit.tools import Limits, Toolbox
from ooxml_edit.tools.adapters import PROVIDERS

import xlsx_agent.tools as book

docx = pytest.importorskip("docx_agent.tools")
pptx = pytest.importorskip("pptx_agent.tools")

#: The limits a model's call meets, none of them at its default.
OTHER = Limits(max_result_chars=23_456, max_list_items=47, max_images_per_call=9, max_image_edge=2_468,
               max_cells_per_write=6_789, max_pages_per_render=7, max_batch_ops=123,
               max_read_batch_chars=87_654)
#: A number said as a limit or a default: "at most 5,000", "Default 50".
SAID = re.compile(r"(?:at most|up to|default(?: and at most)?|max(?:imum)?) ([0-9][0-9,]*)", re.I)


def _definitions(provider, limits=None):
    libraries = [(book, book.DATA_TOOLS), (pptx, []), (docx, [])]
    found = {}
    for library, more in libraries:
        with Toolbox([*library.TOOLS, *more], formats=[library.FORMAT], groups=library.GROUPS, workers=0,
                     limits=limits, data_dir="." if more else None) as box:
            sent = box.definitions(provider, **({} if provider == "openai-chat" else {"defer": False}))
        for item in sent:
            item = item.get("function", item)
            found[library.__name__.split("_")[0], item.get("name")] = json.dumps(item, ensure_ascii=False)
    return found


@pytest.mark.parametrize("provider", PROVIDERS)
def test_no_definition_states_a_limits_default_to_a_toolbox_with_another(provider):
    defaults = {getattr(Limits(), field.name) for field in dataclasses.fields(Limits)
                if getattr(OTHER, field.name) != getattr(Limits(), field.name)}
    for (library, name), text in _definitions(provider, OTHER).items():
        assert not re.search(r"\{[a-z]+_[a-z_]+\}", text), (library, name)
        if not (name or "").startswith("data_"):
            said = {int(number.replace(",", "")) for number in SAID.findall(text)}
            assert not said & defaults, (library, name, said & defaults)


@pytest.mark.parametrize("provider", PROVIDERS)
def test_the_limits_that_refuse_or_set_a_default_are_the_toolboxs(provider):
    told, default = _definitions(provider, OTHER), _definitions(provider)
    for key, stated, usual in [
            (("xlsx", "xlsx_set_cells"), "At most 6,789.", "At most 5,000."),
            (("xlsx", "xlsx_read"), "Default 47, at most 500.", "Default 50, at most 500."),
            (("xlsx", "xlsx_query"), "Default 47, at most 500.", "Default 50, at most 500."),
            (("docx", "render"), "at most 7 per call", "at most 4 per call"),
            (("pptx", "render"), "at most 7 per call", "at most 4 per call"),
            (("xlsx", "batch"), "at most 123;", "at most 200;"),
            (("docx", "read_batch"), "at most 123.", "at most 200.")]:
        assert stated in told[key], key
        assert usual in default[key], key
    for name in ("xlsx_read", "xlsx_trace"):
        assert "Leave it out for the largest" in default["xlsx", name]


def test_a_page_never_defaults_to_more_rows_than_a_read_gives():
    assert Limits(max_list_items=900).stated()["rows_per_page"] == "500"
