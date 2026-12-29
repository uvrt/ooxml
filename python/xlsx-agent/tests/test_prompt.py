"""The workbook fragment of the system prompt, and what ``Toolbox.system_prompt`` prints of it for the
tools an agent has (round 84): a sentence is printed when its tools are there."""

from __future__ import annotations

import pytest

from ooxml_edit.tools import Toolbox
from ooxml_edit.tools.prompts import fragment_problems, tools_named

from xlsx_agent.tools import FORMAT, GROUPS, PROMPT, TOOLS


@pytest.fixture(scope="module")
def box():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        yield toolbox


@pytest.mark.parametrize("roles", [None, ["review"]])
def test_the_whole_text_names_no_tool_a_workbook_lacks(box, roles):
    """No tool renders or checks a workbook, and up to 0.2.20 the text sent agents to both."""
    text = box.system_prompt(roles=roles)
    assert "render" not in text.lower() and "run check" not in text and "check's validation" not in text
    assert "Saving refuses new validation problems; fix them rather than work around them." in text
    assert PROMPT.strip() in text and "You edit documents only through the tools." in text


def test_no_sentence_forgot_a_tool():
    assert fragment_problems(PROMPT, TOOLS) == []


def test_the_prompt_names_only_the_tools_that_are_there(box):
    """Each tool alone, and all but one: no text names a tool that is not sent."""
    names = [*box.tools, "render", "check"]
    for sent in [*([name] for name in names), *([name for name in names if name != out] for out in names)]:
        assert tools_named(box.system_prompt(tools=sent), names) <= set(sent), sent


def test_nothing_tells_an_agent_that_only_reads_to_change_or_save(box):
    text = box.system_prompt(tools=["describe", "xlsx_read", "xlsx_query", "xlsx_derive", "read_batch"])
    assert "- xlsx_read reads cells by any address, paged; xlsx_query gives" in text
    assert "comes from a cell or xlsx_derive, with its address" in text
    for word in ("saving", "fix", "you edit", "items[]", "ref:"):
        assert word not in text.lower(), word
    assert "comes from a cell, with its address. A number" in box.system_prompt(tools=["xlsx_read"])
