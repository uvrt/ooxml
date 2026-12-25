"""Phase 4 CF-D1: another editor's version of an open deck coming in (co-authoring refresh,
``HostedSession.refresh``) through the facade.

What each test holds: their version comes in while four writers add shapes to a slide of
ours, the changes feed shows it as an ordinary version, and the writers' steps stay; nothing
changed here, the deck saves as their file; a step here on the slide they changed is handed
back, named with its tool, caller and slide part; a base this session never gave is refused.
Made-up decks only; the interleavings a test cannot force from Python are proved in Rust
(``ooxml-session-slides``' ``foreign`` and ``writers`` tests)."""

from __future__ import annotations

import io
import threading
import zipfile
from pathlib import Path

import pytest

from ooxml_edit.tools import Toolbox, ToolError
from pptx_agent.tools import FORMAT, GROUPS, TOOLS

DECK = (Path(__file__).parent / "fixtures" / "authoring-integration.pptx").read_bytes()
#: How long the threaded test's calls may take in all before it calls them deadlocked.
DEADLINE = 90.0


@pytest.fixture
def opened():
    """``(toolbox, session, doc)``: the made-up deck of one slide, open."""
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = box.session()
        yield box, session, session.open(DECK, "shared.pptx")


def _call(box, session, name: str, agent: str = "a", **arguments):
    result = box.dispatch(session.view(context={"agent": agent}), name, arguments)
    assert result.ok, result.to_json()
    return result


def _base(session, doc) -> str:
    """The version the server holds: the token of the feed's answer now."""
    return session.changes(doc, pages=False)["token"]


def _theirs(box, session, doc, text: str) -> bytes:
    """Their file: the deck now, opened by another editor, the first slide's title set, saved."""
    other = box.session()
    theirs = other.open(session.save(doc).data, "theirs.pptx")
    _call(box, other, "ppt_set_text", doc=theirs, items=[{"target": "256.2", "text": text}])
    return other.save(theirs).data


def test_their_version_comes_in_while_writers_add_shapes_and_the_feed_shows_it(opened):
    box, session, doc = opened
    _call(box, session, "ppt_add_slide", doc=doc, layout="Authoring Contract Layout")
    base = _base(session, doc)
    theirs = _theirs(box, session, doc, "Their words.")
    errors: list = []

    def writer(w: int):
        for k in range(3):
            box_ = {"preset": "rect", "box": {"x": 10 + 60 * w, "y": 10 + 50 * k, "w": 50, "h": 40}}
            _call(box, session, "ppt_add_shape", agent=f"w{w}", doc=doc, slide="257",
                  items=[{**box_, "text": f"writer {w} round {k}"}])

    def run(w: int):
        try:
            writer(w)
        except BaseException as error:  # noqa: BLE001 -- reported below
            errors.append(error)

    threads = [threading.Thread(target=run, args=(w,), daemon=True) for w in range(4)]
    for thread in threads:
        thread.start()
    came = session.refresh(doc, theirs, base=base, editor="Ada")
    for thread in threads:
        thread.join(DEADLINE)
        assert not thread.is_alive(), "a writer deadlocked"
    assert not errors, errors
    assert came["changed"] and came["handed_back"] == []
    assert "ppt/slides/slide1.xml" in came["parts"]
    changes = session.changes(doc, base)
    assert changes["version"] >= came["version"]
    assert any(page.get("slide") == 256 for page in changes["pages"]["changed"])
    with zipfile.ZipFile(io.BytesIO(session.save(doc).data)) as saved:
        text = "".join(saved.read(name).decode() for name in saved.namelist() if name.startswith("ppt/slides/slide"))
    assert "Their words." in text
    assert all(f"writer {w} round {k}" in text for w in range(4) for k in range(3))


def test_nothing_changed_here_saves_their_file(opened):
    box, session, doc = opened
    base = _base(session, doc)
    theirs = _theirs(box, session, doc, "Their words.")
    came = session.refresh(doc, theirs, base=base, editor="Ada")
    assert came["changed"]
    assert session.save(doc).data == theirs


def test_a_step_here_on_their_slide_is_handed_back_and_named(opened):
    box, session, doc = opened
    base = _base(session, doc)
    theirs = _theirs(box, session, doc, "Their words.")
    _call(box, session, "ppt_set_text", agent="b", doc=doc, items=[{"target": "256.2", "text": "Our words."}])
    came = session.refresh(doc, theirs, base=base, editor="Ada")
    [back] = came["handed_back"]
    assert back["tool"] == "ppt_set_text" and back["context"].get("agent") == "b"
    assert back["blocks"] == ["256.2"] and back["undo"] > back["step"]


def test_a_base_this_session_never_gave_is_refused(opened):
    box, session, doc = opened
    theirs = _theirs(box, session, doc, "Their words.")
    with pytest.raises(ToolError):
        session.refresh(doc, theirs, base="0000000000000000-1", editor="Ada")


def test_their_base_named_by_its_bytes_is_found_or_merged_three_ways(opened):
    box, session, doc = opened
    saved = session.save(doc).data
    theirs = _theirs(box, session, doc, "Their words.")
    _call(box, session, "ppt_add_slide", doc=doc, layout="Authoring Contract Layout")
    came = session.refresh(doc, theirs, base_data=saved, editor="Ada")
    assert came["base"] == "saved" and "history_from" not in came
    assert came["changed"] and came["handed_back"] == []
    # a version this session never had: their change from it merged onto ours
    other = box.session()
    server = other.open(DECK, "server.pptx")
    _call(box, other, "ppt_add_shape", doc=server, slide="256",
          items=[{"preset": "rect", "box": {"x": 10, "y": 10, "w": 50, "h": 40}, "text": "Server box."}])
    server_bytes = other.save(server).data
    _call(box, other, "ppt_set_text", doc=server, items=[{"target": "256.2", "text": "Server words."}])
    came = session.refresh(doc, other.save(server).data, base_data=server_bytes, editor="Ada")
    assert came["base"] == "foreign" and isinstance(came["history_from"], int)
    with zipfile.ZipFile(io.BytesIO(session.save(doc).data)) as now:
        assert "Server words." in now.read("ppt/slides/slide1.xml").decode()


def test_a_refresh_naming_no_base_is_refused_naming_both_ways(opened):
    box, session, doc = opened
    theirs = _theirs(box, session, doc, "Their words.")
    with pytest.raises(ToolError) as refused:
        session.refresh(doc, theirs, editor="Ada")
    wire = str(refused.value.to_json())
    assert refused.value.code == "invalid_arguments" and "base_data" in wire and "token" in wire


def test_an_address_given_before_for_a_slide_of_ours_is_refused_naming_both_after_a_reopen_too(opened):
    box, session, doc = opened
    saved = session.save(doc)
    assert saved.state is None
    other = box.session()
    theirs = other.open(saved.data, "theirs.pptx")
    for where, name in ((session, doc), (other, theirs)):
        _call(box, where, "ppt_add_slide", doc=name, layout="Authoring Contract Layout")
    came = session.refresh(doc, other.save(theirs).data, base_data=saved.data, editor="Ada")
    assert came["renumbered"] == [{"was": "s:257", "now": "s:258"}]
    delete = {"action": "delete", "slide": "s:257"}
    saved = session.save(doc)
    again = box.session()
    reopened = again.open(saved.data, "shared.pptx", state=saved.state)
    for where, name in ((session, doc), (again, reopened)):
        refused = box.dispatch(where.view(context={"agent": "a"}), "ppt_manage_slides", {"doc": name, **delete})
        assert not refused.ok and refused.to_json()["error"]["valid_options"] == ["s:258", "s:257!"]
        _call(box, where, "ppt_manage_slides", doc=name, action="delete", slide="s:257!")
