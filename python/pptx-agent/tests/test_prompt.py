"""The deck fragment of the system prompt, and what ``Toolbox.system_prompt`` prints of it for the
tools an agent has (round 84): a sentence is printed when its tools are there."""

from __future__ import annotations

import dataclasses
import hashlib

import pytest

from ooxml_edit.tools import Toolbox
from ooxml_edit.tools.prompts import fragment_problems, tools_named

from pptx_agent.tools import FORMAT, GROUPS, PROMPT, TOOLS

#: An agent that writes what its task tells it, and an agent that only reads.
WRITER = ["ppt_set_text", "ppt_format_text", "ppt_add_shape", "ppt_set_shape", "ppt_edit_table", "batch"]
READER = ["ppt_read_slides", "describe"]
SEARCH = "- Some tools are loaded on demand: search for a tool"


@pytest.fixture(scope="module")
def box():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        yield toolbox


def test_the_whole_text_is_the_one_applications_cache(box):
    """Applications cache the whole text, and tune their agents on it.  Changed on purpose?
    Put the new digest here."""
    assert hashlib.sha256(box.system_prompt().encode()).hexdigest()[:16] == "72264d2b814df914"


def test_a_reviewer_reads_of_the_editing_tools_it_is_to_name(box):
    """Given by its roles alone it gets the whole text: its role line asks for "the call that
    would fix" each finding, and names no tool.  What the application says it sends counts."""
    reviewer = box.system_prompt(roles=["review"])
    assert reviewer.startswith(box.system_prompt().rstrip()) and "the call that would fix it" in reviewer
    assert hashlib.sha256(reviewer.encode()).hexdigest()[:16] == "c42e40b571df0791"
    sent = box.definitions("anthropic", roles=["review"])
    assert "ppt_add_shape" in reviewer and "ppt_add_shape" not in box.system_prompt(roles=["review"], tools=sent)


def test_no_sentence_forgot_a_tool():
    assert fragment_problems(PROMPT, TOOLS) == []


def test_the_prompt_names_only_the_tools_that_are_there(box):
    """Each tool alone, and all but one: no text names a tool that is not sent."""
    names = list(box.tools)
    for sent in [*([name] for name in names), *([name for name in names if name != out] for out in names)]:
        assert tools_named(box.system_prompt(tools=sent), names) <= set(sent), sent


def test_an_agent_that_only_writes_is_not_sent_to_read_check_or_save(box):
    text = box.system_prompt(tools=WRITER)
    assert "- You have no tool that reads a document: its state is in the task" in text
    assert "- Copy addresses exactly as the task or a reply gives them" in text
    assert "ppt_add_shape with measure true" in text and "batch runs calls" in text
    assert SEARCH not in text and "sav" not in text.lower() and "render" not in text.lower()
    # A toolbox made of these tools has no others: the same text, and the search definitions() adds.
    with Toolbox([tool for tool in TOOLS if tool.name in WRITER], formats=[FORMAT], groups=GROUPS, workers=0) as few:
        assert [line for line in few.system_prompt().splitlines() if not line.startswith(SEARCH)] \
            == text.splitlines()


def test_nothing_tells_an_agent_that_only_reads_to_change_or_save(box):
    text = box.system_prompt(tools=READER)
    assert "Then ppt_read_slides for the slides the task touches." in text
    for word in ("save", "saving", "fix", "apply", "resolve", "you edit", "items[]", "ref:", "text tools"):
        assert word not in text.lower(), word


def test_an_agent_is_told_to_fill_a_copy_where_it_has_the_four_tools(box):
    four = ["ppt_read_slides", "ppt_manage_slides", "ppt_set_text", "batch"]
    line = "To make a page like a finished one: ppt_read_slides detail write on it"
    assert line in box.system_prompt(tools=four)
    for out in four:
        assert line not in box.system_prompt(tools=[name for name in four if name != out]), out


def test_an_agent_without_save_document_checks_before_it_finishes(box):
    text = box.system_prompt(tools=[*WRITER, "check"])
    assert "Before you finish, run check and fix what it reports." in text
    assert "- Before you finish: check (fit, collisions, validate)" in text and "sav" not in text.lower()


def test_the_line_about_searching_stays_where_the_model_can_search(box):
    whole = box.system_prompt()
    core = box.definitions("openai-responses", groups="core")
    assert SEARCH in whole and SEARCH in box.system_prompt(groups="all")
    for provider in ("anthropic", "openai-responses"):              # the tools loaded on demand are sent too
        assert box.system_prompt(tools=box.definitions(provider)) == whole
    assert SEARCH in box.system_prompt(tools=box.definitions("anthropic", groups=["ppt_slides"], defer=True))
    # a search the application runs itself may load any tool
    assert box.system_prompt(tools=[*core, {"type": "tool_search", "execution": "client"}]) == whole
    # names do not say that there is a search, and neither Chat Completions nor picked groups have one
    for text in (box.system_prompt(tools=list(box.tools)), box.system_prompt(tools=box.definitions("openai-chat"))):
        assert SEARCH not in text and len(text.splitlines()) == len(whole.splitlines()) - 1
    assert SEARCH not in box.system_prompt(tools=core) == box.system_prompt(groups="core")


def test_a_format_of_an_applications_own_may_give_a_plain_string():
    own = dataclasses.replace(FORMAT, prompt="Our decks: describe first, then render.")
    with Toolbox(TOOLS, formats=[own], groups=GROUPS, workers=0) as toolbox:
        for text in (toolbox.system_prompt(), toolbox.system_prompt(tools=["ppt_set_text"])):
            assert text.endswith("\n\nOur decks: describe first, then render.\n")
