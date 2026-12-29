"""The Word fragment of the system prompt, and what ``Toolbox.system_prompt`` prints of it for the
tools an agent has (round 84): a sentence is printed when its tools are there."""

from __future__ import annotations

import hashlib

import pytest

from ooxml_edit.tools import Toolbox
from ooxml_edit.tools.prompts import fragment_problems, tools_named

from docx_agent.tools import FORMAT, GROUPS, PROMPT, TOOLS


@pytest.fixture(scope="module")
def box():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        yield toolbox


@pytest.mark.parametrize(("roles", "digest"), [(None, "04c4577da094ab8b"), (["review"], "7977e886fc46bc92")])
def test_the_whole_text_is_the_one_applications_cache(box, roles, digest):
    """Applications cache the whole text, and tune their agents on it; a reviewer given by its
    roles alone gets it too, to name the calls that would fix its findings.  Changed on
    purpose?  Put the new digest here."""
    assert hashlib.sha256(box.system_prompt(roles=roles).encode()).hexdigest()[:16] == digest


def test_no_sentence_forgot_a_tool():
    assert fragment_problems(PROMPT, TOOLS) == []


def test_the_prompt_names_only_the_tools_that_are_there(box):
    """Each tool alone, and all but one: no text names a tool that is not sent."""
    names = list(box.tools)
    for sent in [*([name] for name in names), *([name for name in names if name != out] for out in names)]:
        assert tools_named(box.system_prompt(tools=sent), names) <= set(sent), sent


@pytest.mark.parametrize(("sent", "said"), [
    (["replace_text", "word_insert_text", "word_delete", "word_set_text"],
     "- To change words inside a paragraph, prefer replace_text with expect one, or word_insert_text and "
     "word_delete with find; word_set_text rewrites a whole paragraph."),
    (["replace_text", "word_set_text"],
     "- To change words inside a paragraph, prefer replace_text with expect one; word_set_text rewrites a "
     "whole paragraph."),
    (["word_insert_text", "word_delete"],
     "- To change words inside a paragraph, prefer word_insert_text and word_delete with find."),
    (["word_set_text"], "- word_set_text rewrites a whole paragraph."),
    (["word_set_tracking", "word_comments"],
     "- Tracked changes: word_set_tracking on makes every later edit a revision by its author. Comments, "
     "replies and resolving are never revisions."),
    (["word_changes"], "- Tracked changes: word_changes lists, accepts and rejects them."),
])
def test_a_line_about_several_tools_is_whole_for_those_that_are_there(box, sent, said):
    assert said in box.system_prompt(tools=sent).splitlines()


def test_a_role_set_is_told_of_the_actions_it_has(box):
    """Without ``accept`` tracked changes are only listed; without ``review`` nothing is read."""
    writer = box.system_prompt(roles=["review", "edit"])
    assert "revision by its author; word_changes lists them." in writer
    assert "word_changes lists, accepts and rejects them." in box.system_prompt()
    for role in ("edit", "resolve", "accept"):
        blind = box.system_prompt(roles=[role])
        assert "- You have no tool that reads a document" in blind and "describe" not in blind, role
    listing = box.system_prompt(roles=["review"], tools=["word_read", "word_fields", "check"])
    assert "word_fields" not in listing and "stale" not in listing      # (word_fields only lists for it)
