"""The toolbox end to end on the toy tools: validation, errors, warnings, images, logs.

The toys are an application's own tools (decision D1): every format's documents are the
Rust host's, and the agents' suites hold a document's calls, versions and undo."""

from __future__ import annotations

import datetime as dt
import json
import logging
import pickle
import warnings
from pathlib import Path

import pytest

from ooxml_edit.tools import (ERROR_CODES, LimitError, Limits, Result, SYSTEM, ToolError,
                              Toolbox, integer, page_list, page_text, shared, string, tool)

import tools_toys
from ooxml_edit.tools.prompts import GENERAL

CLOCK = lambda: dt.datetime(2026, 10, 6, 12, 0, tzinfo=dt.timezone.utc)  # noqa: E731

KEPT: list[str] = []


class ToyWarning(UserWarning):
    """A library's own warning, as a format's are."""


@tool("toy_keep", "Test only: keep a line of a made-up list.",
      {"text": string("The line."), "at": string("Where.", enum=["start", "end"])},
      documents=(), mutates=True)
def toy_keep(call, text, at):
    if len(text) > 40:
        warnings.warn(f"the line is {len(text)} characters", ToyWarning)
    KEPT.insert(0 if at == "start" else len(KEPT), text)
    return Result(summary=f"Kept line {len(KEPT)}", changed=[f"line:{len(KEPT)}"])


@tool("toy_lines", "Test only: read the kept lines a page at a time.",
      {"cursor": string("Cursor.", optional=True),
       "page_chars": integer("Characters per page.", minimum=20, optional=True)}, documents=())
def toy_lines(call, cursor=None, page_chars=2000):
    text = "".join(f"{n}. {line}\n" for n, line in enumerate(KEPT, 1))
    try:
        page, after = page_text(text, cursor=cursor, limit=page_chars)
    except ValueError as exc:
        raise ToolError("invalid_arguments", str(exc), field="cursor") from None
    return Result(summary="lines", data=page, next_cursor=after)


TOOLS = [*tools_toys.TOOLS, toy_keep, toy_lines]


@pytest.fixture
def toolbox():
    KEPT.clear()
    with Toolbox(TOOLS, groups=tools_toys.GROUPS) as box:
        yield box


@pytest.fixture
def session(toolbox):
    return toolbox.session(clock=CLOCK)


def test_a_call_runs_and_reports(toolbox, session):
    result = toolbox.dispatch(session, "toy_keep", {"text": "Q3", "at": "end"})
    assert result.ok and result.doc is None and result.changed == ["line:1"]
    assert KEPT == ["Q3"]
    body = json.loads(toolbox.render_result("anthropic", result, "t")["content"][0]["text"])
    assert body["ok"] is True and body["summary"]


def test_openai_arguments_as_a_json_string_with_nulls(toolbox, session):
    result = toolbox.dispatch(session, "toy_lines", '{"cursor": null, "page_chars": null}')
    assert result.ok and result.data == ""


def test_every_error_code_is_documented():
    assert set(ERROR_CODES) >= {"not_found", "label_not_found", "ambiguous", "refused", "unit",
                                "invalid_arguments", "timeout", "limit", "layout_failed"}
    with pytest.raises(ValueError):
        ToolError("oops", "not a code")


@pytest.mark.parametrize("name, arguments, code, field, options", [
    ("toy_nope", {}, "invalid_arguments", None, None),
    ("toy_note", "{not json", "invalid_arguments", None, []),
    ("toy_note", {"page": 0, "text": "x"}, "invalid_arguments", "page", []),
    ("toy_keep", {"text": "x", "at": "middle"}, "invalid_arguments", "at", ["start", "end"]),
    ("toy_draw", {"page": 9, "width": 32}, "not_found", None, []),
    ("toy_lines", {"cursor": "zzz"}, "invalid_arguments", "cursor", []),
])
def test_errors_carry_a_code_a_field_and_the_valid_options(toolbox, session, name, arguments,
                                                           code, field, options):
    result = toolbox.dispatch(session, name, arguments)
    assert not result.ok and result.error.code == code
    assert result.error.field == field
    if options is not None:
        assert result.error.valid_options == options
    block = toolbox.render_result("anthropic", result, "t")
    assert block["is_error"] is True


def test_a_tool_error_takes_none_as_no_options():
    # Round 29, W11: a handler with no smaller choice to offer passed valid_options=None,
    # which crashed as an internal error; None is no options, as () is.
    error = ToolError("limit", "too many rows", valid_options=None)
    assert error.valid_options == [] and error.to_json()["valid_options"] == []
    assert pickle.loads(pickle.dumps(error)).valid_options == []

    @tool("toy_none", "Refuses with nothing to offer.", {}, documents=(), mutates=True)
    def toy_none(call):
        raise ToolError("limit", "the table is too big for one call", valid_options=None)

    with Toolbox([toy_none]) as box:
        result = box.dispatch(box.session(), "toy_none", {})
    assert result.error.code == "limit" and result.error.valid_options == []


def test_an_unknown_tool_suggests_near_names(toolbox, session):
    result = toolbox.dispatch(session, "toy_notte", {})
    assert result.error.valid_options[0] == "toy_note"


def test_a_tool_naming_a_document_is_refused_without_a_format(session):
    """Every document is the Rust host's: a toolbox without a format holds none, and a call
    naming one says how to open it."""
    @tool("toy_doc", "Test only: names a document.", {"doc": string("Document id.")})
    def toy_doc(call, doc):
        return Result(summary="read")

    with Toolbox([toy_doc]) as box:
        result = box.dispatch(box.session(), "toy_doc", {"doc": "d1"})
    assert result.error.code == "not_found"
    assert "give the toolbox a document format" in result.error.message


def test_warnings_are_collected_not_printed(toolbox, session):
    with warnings.catch_warnings(record=True) as escaped:
        warnings.simplefilter("always")
        for _ in range(2):  # every time, not once per location
            result = toolbox.dispatch(session, "toy_keep", {"text": "x" * 60, "at": "end"})
            assert result.warnings == ["ToyWarning: the line is 60 characters"]
    assert escaped == []


@tool("toy_keyed", "Test only: keep a line; key is a column's name, not a retry key.",
      {"text": string("The line."), "key": string("A column.", optional=True)},
      documents=(), mutates=True, retry_key=False)
def _keyed(call, text, key=None):
    KEPT.append(f"{key}:{text}")
    return Result(summary=f"added {key}:{text}")


def test_a_key_that_is_not_a_retry_key_never_skips_a_repeat():
    """Round 51: a tool whose ``key`` means a column (``retry_key=False``) runs every call;
    a repeat with the same key is a new change, not "already done"."""
    KEPT.clear()
    with Toolbox([*TOOLS, _keyed], groups=tools_toys.GROUPS) as box:
        session = box.session(clock=CLOCK)
        first = box.dispatch(session, "toy_keyed", {"text": "a", "key": "Ref"})
        second = box.dispatch(session, "toy_keyed", {"text": "b", "key": "Ref"})
        assert first.ok and second.ok and second.summary == "added Ref:b", second.to_json()
        assert KEPT == ["Ref:a", "Ref:b"]


def test_drawing_counts_images_against_the_budget(toolbox):
    session = toolbox.session(limits=Limits(image_budget=1))
    first = toolbox.dispatch(session, "toy_draw", {"page": 1, "width": 32})
    assert first.ok and len(first.images) == 1 and session.images_used == 1
    second = toolbox.dispatch(session, "toy_draw", {"page": 2, "width": 32})
    assert second.error.code == "limit"


def test_paging_through_a_long_read(toolbox, session):
    for n in range(30):
        toolbox.dispatch(session, "toy_keep", {"text": f"item {n:02}", "at": "end"})
    pages, cursor = [], None
    while True:
        result = toolbox.dispatch(session, "toy_lines", {"cursor": cursor, "page_chars": 100})
        pages.append(result.data)
        cursor = result.next_cursor
        if cursor is None:
            break
    assert len(pages) > 3 and all(len(page) <= 100 for page in pages)
    assert "".join(pages).splitlines()[-1] == "30. item 29"


def test_page_helpers():
    items, total, cursor = page_list(list(range(120)), limit=50)
    assert (len(items), total, cursor) == (50, 120, "c50")
    items, total, cursor = page_list(list(range(120)), cursor="c100", limit=50)
    assert (items[0], cursor) == (100, None)
    text, cursor = page_text("abc\n" * 10, limit=10)
    assert text.endswith("\n") and cursor


# -- blobs -------------------------------------------------------------------------------------


def test_a_session_takes_bytes_never_a_path(toolbox, tmp_path):
    session = toolbox.session()
    target = tmp_path / "logo.png"
    target.write_bytes(tools_toys.png(8, 4))
    for wrong in (str(target), target, Path("logo.png")):
        with pytest.raises(TypeError, match="bytes"):
            session.add_blob(wrong, "logo.png")


def test_blobs_are_checked_and_handled(toolbox):
    session = toolbox.session()
    png = tools_toys.png(8, 4)
    assert session.add_blob(png, "logo.png") == "b1"
    assert session.blob("b1").mime == "image/png"
    assert session.add_blob(b"# Title\n", "notes.md") == "b2"
    assert session.blob("b2").mime == "text/markdown"
    with pytest.raises(LimitError, match="declared"):
        session.add_blob(b"MZ\x90\x00", "logo.png", mime="image/png")
    with pytest.raises(ToolError) as caught:
        session.blob("b9")
    assert caught.value.code == "not_found"
    assert caught.value.valid_options == ["b1 (logo.png)", "b2 (notes.md)"]


def test_an_image_over_the_pixel_limit_is_refused_from_its_header(toolbox):
    session = toolbox.session(limits=Limits(max_image_pixels=100))
    with pytest.raises(LimitError, match="pixels"):
        session.add_blob(tools_toys.png(20, 20), "big.png")


# -- logs and prompts --------------------------------------------------------------------------


def test_calls_are_logged_with_a_digest_not_content(toolbox, session, caplog):
    secret = "the merger closes on Friday"
    with caplog.at_level(logging.INFO, logger="ooxml_edit.tools"):
        toolbox.dispatch(session, "toy_keep", {"text": secret, "at": "end"})
    record = session.log[-1]
    assert record.tool == "toy_keep" and record.docs == [] and record.ok
    assert record.shape == {"text": f"str[{len(secret)}]", "at": "str[3]"}
    assert record.arguments is None and len(record.digest) == 16
    assert secret not in caplog.text and record.digest in caplog.text
    assert secret not in json.dumps(record.to_json())


def test_an_internal_failure_is_logged_at_error_once_with_its_trace(caplog):
    @tool("toy_fail", "Test only: a call a library fails inside.", {}, documents=())
    def toy_fail(call):
        raise ToolError("internal", "the call failed inside the library; nothing changed",
                        details={"trace": "panic:toy_fail:1: boom"})

    with Toolbox([*TOOLS, toy_fail]) as box:
        session = box.session(clock=CLOCK)
        with caplog.at_level(logging.ERROR, logger="ooxml_edit.tools"):
            result = box.dispatch(session, "toy_fail", {})
            box.dispatch(session, "toy_keep", {"text": "x", "at": "end"})
    assert result.error.code == "internal"
    errors = [r for r in caplog.records if r.levelno == logging.ERROR]
    assert len(errors) == 1
    line = errors[0].getMessage()
    assert "tool=toy_fail" in line and "trace=panic:toy_fail:1: boom" in line
    assert "nothing changed" in line


def test_the_system_prompt_is_mechanics_and_the_app_appends(toolbox):
    prompt = toolbox.system_prompt(extra="House style: one accent colour.")
    assert prompt.startswith(GENERAL.strip()[:40])   # no format's tools: the general fragment
    assert prompt.rstrip().endswith("House style: one accent colour.")
    lowered = SYSTEM.lower()
    for word in ("palette", "legend", "house style", "density", "font family"):
        assert word not in lowered
    assert len(SYSTEM) < 3000   # about 600 tokens


def test_the_clock_is_the_sessions(toolbox):
    session = toolbox.session(clock=CLOCK)
    assert session.now() == CLOCK() and session.created_at == CLOCK()


@pytest.mark.parametrize("name", ["batch", "read_batch"])
def test_a_batch_without_a_format_is_refused_with_the_way_out(name):
    """``batch`` and ``read_batch`` run on the Rust host: a toolbox of the application's own
    tools alone refuses them, saying to call each tool on its own."""
    batches = [t for t in shared.SESSION_TOOLS if t.name == "batch"] + [shared.READ_BATCH]
    with Toolbox([*TOOLS, *batches]) as box:
        result = box.dispatch(box.session(), name, {"ops": [{"tool": "toy_pages", "arguments": {}}]})
    assert result.error.code == "refused"
    assert result.error.message.endswith("call each tool on its own")
    assert result.error.details == {"not_supported": f"{name} without a document format"}


# -- phase 5, p5-py6: sources, text facts and numbers are the Rust host's -----------------------


def test_an_own_tool_declaring_sources_or_facts_is_refused_with_the_way_out():
    @tool("own_from", "Test only: place a made-up source.", {"from": string("Rows.")},
          sources=("from",))
    def own_from(call, **arguments):
        return Result(summary="never")

    @tool("own_text", "Test only: write a made-up text.", {"text": string("Text.")}, facts=("text",))
    def own_text(call, **arguments):
        return Result(summary="never")

    for made, field in ((own_from, "sources"), (own_text, "facts")):
        with pytest.raises(ValueError) as refused:
            Toolbox([*tools_toys.TOOLS, made], groups=tools_toys.GROUPS, workers=0)
        message = str(refused.value)
        assert f"{made.name} declares {field}=" in message
        assert "datasets=" in message and "call.dataset(value)" in message


def test_numbers_are_a_mapping_for_the_host_and_need_a_format():
    from ooxml_edit.tools.session import number_rules

    assert number_rules(None) is None
    assert number_rules({"ignore": ("ISO 9001",), "whole_numbers": True}) == {
        "ignore": ["ISO 9001"], "whole_numbers": True}
    with pytest.raises(ValueError, match="numbers is a mapping of ignore, whole_numbers"):
        number_rules(["ISO 9001"])
    # check runs on the Rust host: a toolbox of own tools alone takes no numbers, in either place
    with pytest.raises(ValueError, match="give the toolbox a document format"):
        Toolbox(tools_toys.TOOLS, groups=tools_toys.GROUPS, workers=0, numbers={"whole_numbers": True})
    with Toolbox(tools_toys.TOOLS, groups=tools_toys.GROUPS, workers=0) as box:
        assert box.numbers is None and box.session().numbers is None
        with pytest.raises(ValueError, match="give the toolbox a document format"):
            box.session(numbers={"whole_numbers": True})
