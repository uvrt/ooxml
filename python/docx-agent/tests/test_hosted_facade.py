"""The Toolbox over the Rust host (Phase 3, E1a): ``ooxml_edit.tools.Toolbox``, ``Session`` and
``Result`` with today's signatures, docx-agent's documents held and its calls run by the Rust
host (``ooxml_core.Host``, one per toolbox; ``HostSession``, one per session).

- Which toolbox runs on the host: a format the host's, the application's own tools beside it; a
  format held in Python beside them is refused (Phase 4 S3: the host holds every document).
- The application's tools keep their datasets, outputs and images in the Rust session (E1b,
  decision D3): read back as kept, a dataset kept again read fresh.
- The session clock reaches the host as a value: a new document's created date is the clock's;
  a fixed clock (a ``datetime``) and a locale make the same edits in two sessions save the same bytes.
- A session is dispatched as itself or a view: a wrapper around one is refused (``TypeError``).
- A call's ``Result`` is built from the reply's JSON, its ``ToolError`` from the reply's error,
  and its record is appended to the session's log.
- An application's own tool runs in the facade, and inside a Rust batch is refused with the way
  out "call it alone".
- ``dispatch_many`` runs a turn over the facade, each result the one the order given has.
- ``docx_format``'s settings reach the host's Word format (a minimum text size, one number or by kind; typography).

Every document is made up.
"""

from __future__ import annotations

import datetime as dt
import io
import re
import time
import zipfile

import pytest

from ooxml_edit.tools import Result, ToolError, Toolbox, string, tool
from ooxml_edit.tools.hosted import HostedSession, HostResult

from docx_agent.tools import FORMAT, GROUPS, TOOLS, docx_format
import word_docs

CLOCK_AT = dt.datetime(2031, 3, 4, 5, 6, 7, tzinfo=dt.timezone.utc)


def clock() -> dt.datetime:
    return CLOCK_AT


@tool("app_note", "Test only: an application's own tool that names no document.",
      {"text": string("What to note.")}, documents=())
def app_note(call, text):
    return Result(summary=f"noted {text}", data={"text": text})


@pytest.fixture(scope="module")
def box():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        yield toolbox


def opened(box, **given):
    session = box.session(clock=clock, **given)
    doc = session.open(word_docs.blank(), "report.docx")
    return session, doc


# -- which toolbox runs on the host ---------------------------------------------------------------


def test_a_toolbox_of_the_hosts_formats_and_tools_runs_its_sessions_on_the_host(box):
    session = box.session()
    assert isinstance(session, HostedSession)
    assert isinstance(session.view(roles=["review"]), type(session.view()))


def test_a_toolbox_with_tools_of_its_own_runs_on_the_host():
    with Toolbox([*TOOLS, app_note], formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        assert isinstance(toolbox.session(), HostedSession)


def test_a_format_held_in_python_is_refused_when_made():
    """Every document is the Rust host's (phase 5): a format without a host is refused,
    naming ``host=``, before any toolbox could take it beside the host's."""
    import dataclasses

    for kind in ("xlsx", "grid"):
        with pytest.raises(ValueError, match=f"the {kind} format gives no host"):
            dataclasses.replace(FORMAT, kind=kind, host=None)


# -- the clock, the result, the log ---------------------------------------------------------------


def test_the_sessions_clock_dates_a_new_document():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        session = toolbox.session(clock=clock)
        made = toolbox.dispatch(session, "new_document", {"kind": "docx"})
        assert made.ok, made.to_json()
        core = zipfile.ZipFile(io.BytesIO(session.save(made.doc).data)).read("docProps/core.xml").decode()
    assert "2031-03-04T05:06:07Z" in core, core


def _edited_in_a_new_session(box, **settings):
    """A new document made and edited in a new session with ``settings``: its saved bytes."""
    session = box.session(**settings)
    made = box.dispatch(session, "new_document", {"kind": "docx", "title": "Report"})
    doc = made.doc
    calls = [("word_set_tracking", {"doc": doc, "author": "Reviewer", "on": True}),
             ("word_insert_markdown", {"doc": doc, "at": "end", "markdown": "Checked on 1,5 units"}),
             ("word_fields", {"doc": doc, "action": "insert_date", "find": "Checked on"})]
    created = []
    for name, arguments in calls:
        done = box.dispatch(session, name, arguments)
        assert done.ok, done.to_json()
        created += done.created
    done = box.dispatch(session, "word_comments", {"doc": doc, "action": "add",
                                                   "items": [{"target": created[0], "text": "When?"}]})
    assert done.ok, done.to_json()
    return session.save(doc).data


def test_a_fixed_clock_and_locale_make_the_same_edits_save_the_same_bytes(box):
    from ooxml_common.locales import Locale

    dutch = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy", language="nl-NL",
                   list_separator=";")
    at = dt.datetime(2027, 1, 15, 8, 0, 0, tzinfo=dt.timezone.utc)
    first = _edited_in_a_new_session(box, clock=at, locale=dutch)
    time.sleep(1.1)                     # the wall clock moves on; the session's does not
    assert _edited_in_a_new_session(box, clock=at, locale=dutch) == first
    parts = zipfile.ZipFile(io.BytesIO(first))
    read = lambda name: parts.read(name).decode()      # noqa: E731
    assert "2027-01-15T08:00:00Z" in read("docProps/core.xml")
    assert 'w:date="2027-01-15T08:00:00Z"' in read("word/document.xml")
    assert 'w:date="2027-01-15T08:00:00Z"' in read("word/comments.xml")
    assert 'w:val="nl-NL"' in read("word/styles.xml")
    settings = read("word/settings.xml")
    assert '<w:decimalSymbol w:val=","/>' in settings and '<w:listSeparator w:val=";"/>' in settings


def test_a_replys_text_is_the_hosts_and_its_envelope_no_copy_of_the_data(box):
    """Round 70 B2: ``to_json`` is a new envelope whose values are the reply's own (no deep
    copy of a large reply), and ``to_text``, whole or cut, is the host's text as before."""
    session, doc = opened(box)
    box.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end", "markdown": "One.\n\nTwo."})
    import json

    text, files, app = session.rust.call("word_inspect", json.dumps({"doc": doc, "target": "body"}))
    done = box.dispatch(session, "word_inspect", {"doc": doc, "target": "body"})
    envelope = done.to_json()
    assert envelope == json.loads(text) and envelope is not done.envelope
    assert envelope["data"] is done.envelope["data"], "the reply's own data, not a copy"
    assert done.to_text() == text
    cut = json.loads(done.to_text(200))
    assert cut.get("data") is None and f"the result was {len(text)} characters" in cut["truncated"]
    assert done.data is not None and done.envelope["data"] is not None, "cutting changes no field"
    # round 70 B3: the cut names the paged call (the host's ask), never in the envelope itself
    cut = json.loads(done.to_text(len(text) - 1))
    assert cut.get("data") is None and cut["try_call"] == {"tool": "word_inspect", "arguments": {"doc": doc, "target": "body", "cursor": ""}}
    assert "try_call" not in json.loads(done.to_text())


def test_word_inspect_pages_a_long_body_and_outlines_it(box):
    """Round 70 B3: with ``cursor`` a long body comes in pages of whole blocks, each within
    the budget, the pages joined the blocks of the reply whole; a cursor of another version
    is refused with the first page's call; ``detail: outline`` is a fraction of the reply."""
    session, doc = opened(box)
    markdown = "\n\n".join(f"Paragraph {k} of a made-up report, long enough to fill pages soon." for k in range(400))
    box.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end", "markdown": markdown})
    whole = box.dispatch(session, "word_inspect", {"doc": doc, "target": "body"})
    blocks, cursor, pages = [], "", 0
    while cursor is not None:
        page = box.dispatch(session, "word_inspect", {"doc": doc, "target": "body", "cursor": cursor})
        assert page.ok and len(page.to_text(24000)) <= 24000 and page.total == len(whole.data["blocks"])
        blocks.extend(page.data["blocks"])
        cursor, pages = page.next_cursor, pages + 1
        if pages == 1:
            second = cursor
    assert pages > 2 and blocks == whole.data["blocks"]
    box.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end", "markdown": "One more."})
    stale = box.dispatch(session, "word_inspect", {"doc": doc, "target": "body", "cursor": second})
    assert not stale.ok and stale.error.code == "refused"
    assert stale.error.try_call["arguments"]["cursor"] == ""
    outline = box.dispatch(session, "word_inspect", {"doc": doc, "target": "body", "detail": "outline"})
    assert len(outline.to_text()) * 4 <= len(whole.to_text())   # plain short paragraphs: a quarter at most
    assert set(outline.data) == {"blocks"} and outline.data["blocks"][1]["type"] == "paragraph"


def test_a_result_is_the_replys_json_and_its_record_is_logged(box):
    session, doc = opened(box)
    done = box.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end", "markdown": "Hello there."})
    assert isinstance(done, HostResult) and done.ok
    assert done.version == 1 and done.doc == doc
    assert done.touched and done.changed_parts, "the application's part"
    assert done.timing and done.timing["total"] >= done.timing["work"]
    refused = box.dispatch(session, "word_set_text", {"doc": doc, "target": "p:00000000", "text": "x"})
    assert not refused.ok and isinstance(refused.error, ToolError)
    assert refused.to_json()["error"]["code"] == refused.error.code
    assert [r.tool for r in session.log] == ["word_insert_markdown", "word_set_text"]
    assert session.log[1].ok is False and session.log[1].code == refused.error.code


def test_a_batchs_op_comments_are_kept_in_the_log(box):
    session, doc = opened(box)
    ops = [{"tool": "word_insert_markdown", "arguments": {"doc": doc, "at": "end", "markdown": "One."},
            "comment": "add the first"}]
    assert box.dispatch(session, "batch", {"ops": ops}).ok
    assert session.log[-1].comments == [{"op": 0, "comment": "add the first"}]


def test_a_save_document_output_reaches_the_application(box):
    session, doc = opened(box)
    saved = box.dispatch(session, "save_document", {"doc": doc, "name": "out.docx", "format": "docx"})
    assert saved.ok, saved.to_json()
    outputs = session.take_outputs()
    assert [o.name for o in outputs] == ["out.docx"]
    assert outputs[0].data.startswith(b"PK") and outputs[0].state


def test_roles_set_on_the_session_hold_its_calls(box):
    session, doc = opened(box)
    session.roles = ["review"]
    refused = box.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end", "markdown": "No."})
    assert not refused.ok and refused.error.details.get("roles") == ["review"], refused.to_json()
    with pytest.raises(ValueError):
        box.dispatch(session, "word_read", {"doc": doc}, roles=["edit"])


# -- the application's own tools (decision D1) ----------------------------------------------------


def test_an_application_tool_runs_in_the_facade_and_in_a_batch_is_refused_call_it_alone():
    with Toolbox([*TOOLS, app_note], formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        session, doc = opened(toolbox)
        assert isinstance(session, HostedSession)
        alone = toolbox.dispatch(session, "app_note", {"text": "hi"})
        assert alone.ok and alone.data == {"text": "hi"}, alone.to_json()
        batch = toolbox.dispatch(session, "batch", {"ops": [
            {"tool": "app_note", "arguments": {"text": "hi"}},
            {"tool": "word_insert_markdown", "arguments": {"doc": doc, "at": "end", "markdown": "Kept."}}]})
        assert batch.ok, batch.to_json()
        refused = batch.data["ops"][0]["error"]
        assert refused["message"] == ("app_note is the application's own tool, which cannot run inside a batch: "
                                      "call it alone")
        assert batch.data["applied"] == 1


@tool("app_peek", "Test only: an application's own tool that names a document.", {"doc": string("Document id.")})
def app_peek(call, doc):
    return Result(summary="peeked")


def test_an_application_tool_naming_a_document_the_host_holds_is_refused_with_the_way_out():
    with Toolbox([*TOOLS, app_peek], formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        session, doc = opened(toolbox)
        refused = toolbox.dispatch(session, "app_peek", {"doc": doc})
        assert not refused.ok and refused.error.code == "refused", refused.to_json()
        assert refused.error.details == {"held_by_host": [doc]}
        assert "read or change it with the host's tools" in refused.error.message
        assert session.log[-1].tool == "app_peek" and session.log[-1].code == "refused"


class _Wrapped:
    """An application's object around a session, every attribute the session's."""

    def __init__(self, session):
        self._session = session

    def __getattr__(self, name):
        return getattr(self._session, name)


def test_a_wrapped_session_is_refused_as_no_session_with_the_view_as_the_way_out(box):
    session, doc = opened(box)
    wrapped = _Wrapped(session)
    arguments = {"doc": doc, "at": "end", "markdown": "Kept."}
    for refused in (lambda: box.dispatch(wrapped, "word_insert_markdown", arguments),
                    lambda: box.dispatch_many(wrapped, [("word_insert_markdown", arguments)])):
        with pytest.raises(TypeError) as raised:
            refused()
        message = str(raised.value)
        assert "not a _Wrapped" in message and "session.view(roles=..., context={...})" in message
        assert "application's own tool" not in message
    done = box.dispatch(session.view(context={"agent": "writer-3"}), "word_insert_markdown", arguments)
    assert done.ok and done.version == 1, done.to_json()


# -- the application's tools' stores: the Rust session's (E1b, decision D3) ------------------------


ROWS = [{"Region": "North", "Units": 3, "Day": dt.date(2026, 1, 5)},
        {"Region": "South", "Units": 2.5, "Day": None}]


@tool("app_keep", "Test only: keep a made-up dataset.", {"id": string("Its id."), "units": string("North's units.")},
      documents=())
def app_keep(call, id, units):
    from ooxml_edit.tools import Dataset

    rows = [dict(ROWS[0], Units=int(units)), ROWS[1]]
    call.define_dataset(id, Dataset.from_records(rows, types={"Units": "number"}), source=None)
    return Result(summary=f"kept d:{id}")


@tool("app_show", "Test only: show images.", {"count": string("How many.")}, documents=())
def app_show(call, count):
    call.session.reserve_images(int(count))
    return Result(summary="shown")


@pytest.fixture(scope="module")
def own_box():
    from ooxml_edit.tools import Limits

    with Toolbox([*TOOLS, app_keep, app_show], formats=[FORMAT], groups=GROUPS, workers=0,
                 limits=Limits(image_budget=3)) as toolbox:
        yield toolbox


def test_an_application_tools_dataset_is_kept_in_the_rust_session_and_placed_from(own_box):
    session, doc = opened(own_box)
    assert own_box.dispatch(session, "app_keep", {"id": "sales", "units": "3"}).ok
    assert session.dataset_ids() == ["d:sales"]
    entry = session.dataset("d:sales")
    assert entry.dataset.records() == ROWS, "the values exactly as kept"
    assert not entry.stale and not entry.closed and entry.doc is None
    placed = own_box.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end",
                                                               "markdown": "North: {{d:sales/North/Units}}."})
    assert placed.ok, placed.to_json()
    assert "North: 3." in own_box.dispatch(session, "word_read", {"doc": doc}).data
    described = own_box.dispatch(session, "describe", {"doc": doc}).data["datasets"]
    assert described == [{"id": "d:sales", "columns": ["Region", "Units", "Day"], "types": {"Units": "number"},
                          "rows": 2}]


def test_a_dataset_kept_again_is_read_fresh_and_one_dropped_is_gone(own_box):
    session, _doc = opened(own_box)
    assert own_box.dispatch(session, "app_keep", {"id": "sales", "units": "3"}).ok
    first = session.dataset("d:sales")
    assert session.dataset("d:sales") is first, "one view while the keeping is the same"
    assert own_box.dispatch(session, "app_keep", {"id": "sales", "units": "7"}).ok
    again = session.dataset("d:sales")
    assert again is not first and again.serial != first.serial
    assert again.dataset.rows[0][1] == 7
    session.drop_dataset("d:sales")
    with pytest.raises(ToolError) as refused:
        session.dataset("d:sales")
    assert refused.value.code == "not_found"
    from ooxml_edit.tools import Dataset, DatasetEntry

    session.keep_datasets([DatasetEntry("sales", Dataset(("Region",), [("West",)]))])
    assert session.dataset("d:sales").dataset.rows == (("West",),), "kept again after a drop: read fresh"


def test_a_dataset_the_host_kept_reads_back_from_its_json(own_box):
    from ooxml_edit.tools import Dataset, DatasetEntry
    from ooxml_edit.tools.hosted_data import HostDatasets, OtherValue

    session, _doc = opened(own_box)
    given = Dataset(("a", "b"), [(dt.datetime(2026, 1, 5, 9, 30), float("nan")), (2 ** 70, "x")],
                    sources=[[("A1",), ()], [(), ("B2",)]], keys=1, formats=(None, "0.0"),
                    markdown={(1, 1): "**x**"})
    session.keep_datasets([DatasetEntry("odd", given)])
    fresh = HostDatasets(session.rust).get("d:odd").dataset      # (no copy of its own: read from the JSON)
    assert fresh.rows == ((dt.datetime(2026, 1, 5, 9, 30), OtherValue("not a finite number")), (2 ** 70, "x"))
    assert fresh.sources == given.sources and fresh.keys == 1 and fresh.formats == (None, "0.0")
    assert fresh.markdown_at(1, 1) == "**x**"


def test_the_datasets_limit_is_the_rust_sessions(own_box):
    from ooxml_edit.tools import Dataset, DatasetEntry, Limits

    session = own_box.session(limits=Limits(max_datasets=1))
    session.keep_datasets([DatasetEntry("one", Dataset(("a",), [(1,)]))])
    with pytest.raises(ToolError) as refused:
        session.keep_datasets([DatasetEntry("two", Dataset(("a",), [(1,)]))])
    assert refused.value.code == "limit" and session.dataset_ids() == ["d:one"]


def test_a_limit_reaches_the_application_with_the_numbers_the_tools_refusal_has(box):
    # upload-limits-raised-2026-12-09: the LimitError raised to the application carries limit,
    # given and setting, and details, as the tool's refusal does; its message is unchanged
    import pickle
    import struct

    from ooxml_edit.tools import LimitError, Limits

    session = box.session(limits=Limits(max_documents=1, max_image_pixels=100))
    session.open(word_docs.blank(), "a.docx")
    with pytest.raises(LimitError) as caught:
        session.open(word_docs.blank(), "b.docx")
    error = caught.value
    assert str(error) == ("1 documents are open; at most 1: close_document one you are done with "
                          "(save it first if it changed)")
    assert (error.limit, error.given, error.setting) == (1, 2, "max_documents")
    assert error.details == {"limit": 1, "given": 2, "setting": "max_documents"}
    assert pickle.loads(pickle.dumps(error)).details == error.details
    header = b"\x89PNG\r\n\x1a\n" + struct.pack(">I4sII", 13, b"IHDR", 20, 20) + b"\x08\x06\x00\x00\x00"
    with pytest.raises(LimitError) as caught:
        session.add_blob(header + b"\x00" * 4, "big.png")
    assert str(caught.value) == "big.png is 20x20 pixels; at most 100 decoded"
    assert caught.value.details == {"limit": 100, "given": 400, "setting": "max_image_pixels"}
    with pytest.raises(LimitError) as caught:
        session.add_blob(b"MZ\x90\x00", "logo.png", mime="image/png")
    assert str(caught.value) == "logo.png is declared image/png but its bytes are application/octet-stream"
    assert caught.value.details == {} and caught.value.setting is None


def test_an_application_tools_images_count_against_the_rust_sessions_budget(own_box):
    session, _doc = opened(own_box)
    assert session.images_remaining() == 3
    assert own_box.dispatch(session, "app_show", {"count": "2"}).ok
    assert session.images_remaining() == 1
    over = own_box.dispatch(session, "app_show", {"count": "2"})
    assert not over.ok and over.error.code == "limit" and over.error.details["budget"] == "session", over.to_json()
    session.release_images(1)
    assert session.images_remaining() == 2


def test_an_application_output_is_kept_in_the_rust_session_until_taken(own_box):
    from ooxml_edit.tools.session import Output

    session, doc = opened(own_box)
    session.add_output(Output("notes.txt", "txt", b"hello", validate={"new": []}))
    assert own_box.dispatch(session, "save_document", {"doc": doc, "name": "out.docx", "format": "docx"}).ok
    taken = session.take_outputs()
    assert [(o.name, o.data[:2]) for o in taken] == [("notes.txt", b"he"), ("out.docx", b"PK")]
    assert taken[0].validate == {"new": []} and session.take_outputs() == []
    handed = []
    session = own_box.session(on_output=handed.append)
    doc = session.open(word_docs.blank(), "report.docx")
    assert own_box.dispatch(session, "save_document", {"doc": doc, "name": "out.docx", "format": "docx"}).ok
    assert [o.name for o in handed] == ["out.docx"] and session.take_outputs() == []


# -- a turn ------------------------------------------------------------------------------------------


def test_dispatch_many_answers_as_the_calls_in_the_order_given(box):
    session, doc = opened(box)
    other = session.open(word_docs.blank(), "other.docx")
    calls = [("word_insert_markdown", {"doc": doc, "at": "end", "markdown": "First."}),
             ("word_read", {"doc": doc}),
             ("word_insert_markdown", {"doc": other, "at": "end", "markdown": "Elsewhere."}),
             ("word_insert_markdown", {"doc": doc, "at": "end", "markdown": "Second."}),
             ("word_read", {"doc": doc})]
    results = box.dispatch_many(session, calls)
    assert all(r.ok for r in results), [r.to_json() for r in results if not r.ok]
    assert "First." in results[1].data and "Second." not in results[1].data
    assert "Second." in results[4].data
    assert [r.version for r in results] == [1, 1, 1, 2, 2]


# -- the format's settings -----------------------------------------------------------------------


def test_docx_formats_min_text_size_reaches_check_as_one_number_or_by_kind():
    small = '<w:p><w:r><w:rPr><w:sz w:val="12"/></w:rPr><w:t>small print</w:t></w:r></w:p>'
    data = word_docs.with_body(small)
    for minimum in (10, {"body": 10}):
        with Toolbox(TOOLS, formats=[docx_format(min_text_size=minimum)], groups=GROUPS, workers=0) as toolbox:
            session = toolbox.session(clock=clock)
            doc = session.open(data, "small.docx")
            checked = toolbox.dispatch(session, "check", {"doc": doc, "include": ["layout"]})
            assert checked.ok, checked.to_json()
            assert checked.data["layout"].get("small_text"), (minimum, checked.data)
    with Toolbox(TOOLS, formats=[docx_format(min_text_size={"table": 10})], groups=GROUPS, workers=0) as toolbox:
        session = toolbox.session(clock=clock)
        doc = session.open(data, "small.docx")
        checked = toolbox.dispatch(session, "check", {"doc": doc, "include": ["layout"]})
        assert checked.ok and not checked.data["layout"].get("small_text"), "a kind left out is not checked"


def test_docx_formats_typography_off_writes_text_as_given():
    text = "Note : voir ci-dessous"
    for typography, spaced in ((True, True), (False, False)):
        with Toolbox(TOOLS, formats=[docx_format(typography=typography)], groups=GROUPS, workers=0) as toolbox:
            session = toolbox.session(clock=clock)
            doc = session.open(word_docs.blank(language="fr-FR"), "note.docx")
            done = toolbox.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end", "markdown": text})
            assert done.ok, done.to_json()
            body = zipfile.ZipFile(io.BytesIO(session.save(doc).data)).read("word/document.xml").decode()
            assert ("Note :" in body) is spaced, (typography, re.findall(r"Note.{0,3}:", body))
