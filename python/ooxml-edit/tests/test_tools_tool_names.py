"""Round 40 (R44): a tool's name read the same however a model writes it -- a namespace
before it (``functions.``, the prefix OpenAI's APIs show a model), and another spelling of one
tool's name (another verb, a plural) -- and a name that is no tool naming the nearest real
ones.  An application's own made-up tools only (the format tools' names, and ``batch``'s ops,
are read the same way on the Rust host: the agents' suites hold them)."""

from __future__ import annotations

import pytest

from ooxml_edit.tools import REVIEW, Result, Toolbox, string, tool
from ooxml_edit.tools.hints import tool_alias


def _made(name, mutates=False):
    return tool(name, f"Made-up {name}.", {"note": string("A note.", optional=True)},
                documents=(), mutates=mutates)(lambda call, note=None: Result(summary=name))


TOOLS = [_made("t_add_picture", mutates=True), _made("t_read"), _made("t_add", mutates=True),
         _made("t_half", mutates=True)]


@pytest.fixture
def toolbox():
    with Toolbox(TOOLS) as box:
        yield box


@pytest.fixture
def session(toolbox):
    return toolbox.session()


@pytest.mark.parametrize("name, meant", [
    ("t_insert_picture", "t_add_picture"),       # another verb
    ("t_add_pictures", "t_add_picture"),         # a plural
    ("t_reads", "t_read"),
])
def test_another_spelling_of_one_tools_name(toolbox, name, meant):
    assert tool_alias(name, toolbox.tools, toolbox.tool_hints) == meant


@pytest.mark.parametrize("name", [
    "functions.t_read",     # a namespace is read before (Toolbox.tool_named)
    "", None, 3,
])
def test_what_is_no_alias(toolbox, name):
    assert tool_alias(name, toolbox.tools, toolbox.tool_hints) is None


def test_two_tools_saying_the_same_are_no_alias():
    tools = dict.fromkeys(["t_add_note", "t_insert_note", "t_read", "t_set"])
    assert tool_alias("t_create_note", tools) is None
    assert tool_alias("t_read_all", tools) is None


def test_a_direct_call_reads_another_spelling_as_the_tool(toolbox, session):
    for name in ("t_insert_picture", "functions.t_insert_picture", "functions.t_add_pictures"):
        result = toolbox.dispatch(session, name, {})
        assert result.ok and result.tool == "t_add_picture", result.to_json()
        assert result.warnings == [f"tool {name!r} read as 't_add_picture'"]


def test_a_name_that_is_no_tool_names_the_nearest(toolbox, session):
    result = toolbox.dispatch(session, "functions.t_ad", {})
    assert result.error.message.startswith("no tool 'functions.t_ad'; the nearest: t_add")
    assert result.error.valid_options[0] == "t_add"


def test_another_spelling_keeps_the_tools_roles(toolbox):
    reviewing = toolbox.session(roles=[REVIEW])
    result = toolbox.dispatch(reviewing, "t_insert_picture", {})
    assert not result.ok and result.error.code == "refused"
    assert "t_add_picture" in result.error.message


def test_the_applications_tool_names_are_never_read_as_others(toolbox):
    # system_prompt's tools are the application's own names: a namespace is read, another
    # spelling is not (it may be a tool the application runs itself).
    assert toolbox.tool_named("functions.t_read", aliases=False) == "t_read"
    assert toolbox.tool_named("t_reads", aliases=False) == "t_reads"
    assert toolbox.tool_named("t_reads") == "t_read"
    assert toolbox.tool_named("app_send_mail") == "app_send_mail"
