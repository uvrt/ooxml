"""Round 68: a deck opened with a redline (``HostedSession.open(redline="hidden-slides")``)
through the facade.

What each test holds: a save writes each changed slide again as a hidden copy at the end and
says so (``SavedDocument.redline``), the agent's ``save_document`` writes the same copies and
its reply says nothing of them; the file opened again is cleaned (the tools see its own slides,
a slide number by reference counts them) and ``redline("list")`` names what it held;
``accept`` and ``off``; the toolbox's ``redline`` setting and an open's own; a redline of a
document or a workbook, a token for ``redline_base`` and an unknown mode are refused.
Made-up decks only; the per-slide base rule of a refresh is proved in Rust
(``ooxml-session-slides``' ``redline`` tests)."""

from __future__ import annotations

import io
import zipfile
from pathlib import Path

import pytest

from ooxml_edit.errors import ArgumentError
from ooxml_edit.tools import RedlineSaved, Toolbox, ToolError
from pptx_agent.tools import FORMAT, GROUPS, TOOLS

DECK = (Path(__file__).parent / "fixtures" / "authoring-integration.pptx").read_bytes()


def _call(box, session, tool: str, **arguments):
    result = box.dispatch(session.view(), tool, arguments)
    assert result.ok, result.to_json()
    return result


def _hidden(data: bytes) -> list[bool]:
    """Each slide part's ``show="0"``, in part order."""
    with zipfile.ZipFile(io.BytesIO(data)) as package:
        names = sorted((n for n in package.namelist()
                        if n.startswith("ppt/slides/slide") and n.endswith(".xml")),
                       key=lambda n: int(n[len("ppt/slides/slide"):-4]))
        return ['show="0"' in package.read(n).decode() for n in names]


@pytest.fixture
def box():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as made:
        yield made


def _two_slides(box) -> bytes:
    session = box.session()
    doc = session.open(DECK, "base.pptx")
    _call(box, session, "ppt_add_slide", doc=doc, layout="Authoring Contract Layout")
    return session.save(doc).data


def test_a_save_writes_hidden_copies_and_the_tools_never_see_them(box):
    base = _two_slides(box)
    session = box.session()
    doc = session.open(base, "deck.pptx", redline="hidden-slides")
    _call(box, session, "ppt_set_text", doc=doc, items=[{"target": "256.2", "text": "Ours now"}])
    saved = session.save(doc)
    assert saved.redline == RedlineSaved(copies=1, removed=0, kept_from_file=0)
    assert _hidden(saved.data) == [False, False, True]
    reply = _call(box, session, "save_document", doc=doc, name="out.pptx", format="pptx")
    assert "cop" not in str(reply.to_json())
    # opened again: two slides for the tools, the copy listed as taken out
    again = box.session()
    reopened = again.open(saved.data, "deck.pptx", redline="hidden-slides")
    outline = _call(box, again, "ppt_read_slides", doc=reopened, detail="outline")
    assert "slide(s) 1, 2" in outline.to_json()["summary"]
    _call(box, again, "ppt_set_text", doc=reopened,
          items=[{"target": "256.2", "text": "Last is slide {{slide:s:257}}"}])
    text = _call(box, again, "ppt_read_slides", doc=reopened, detail="outline").to_json()["data"]
    assert "Last is slide 2" in text
    listed = again.redline(reopened, "list")
    assert [c["kind"] for c in listed["cleaned"]] == ["changed"]
    assert [c["slide"] for c in listed["copies"]] == ["s:256"]
    # accepted: nothing to write; off: no redline at all
    assert again.redline(reopened, "accept", of=["s:256"])["accepted"] == ["s:256"]
    assert again.redline(reopened, "list")["copies"] == []
    with pytest.raises(ToolError) as refused:
        again.redline(reopened, "accept", of=["256"])
    assert refused.value.code == "not_found"
    again.redline(reopened, "off")
    assert again.save(reopened).redline is None


def test_the_toolbox_setting_is_the_default_an_open_overrides(box):
    base = _two_slides(box)
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0, redline="hidden-slides") as on:
        session = on.session()
        doc = session.open(base, "deck.pptx")
        assert session.save(doc).redline is not None
        plain = session.open(base, "plain.pptx", redline="off")
        assert session.save(plain).redline is None
    with pytest.raises(ArgumentError):
        Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0, redline="on")


def test_refusals_name_what_to_send(box):
    session = box.session()
    with pytest.raises(ArgumentError, match="hidden-slides"):
        session.open(DECK, "deck.pptx", redline="visible")
    with pytest.raises(ArgumentError, match="bytes of the base version"):
        session.open(DECK, "deck.pptx", redline="hidden-slides", redline_base="abc-3")
    with pytest.raises(ArgumentError, match="redline=.hidden-slides."):
        session.open(DECK, "deck.pptx", redline="off", redline_base=DECK)
    doc = session.open(DECK, "deck.pptx")
    with pytest.raises(ToolError, match="no redline"):
        session.redline(doc, "list")


def test_a_redline_of_a_document_is_refused():
    docx = pytest.importorskip("docx_agent.tools")
    with Toolbox([*TOOLS, *docx.TOOLS], formats=[FORMAT, docx.FORMAT], groups=GROUPS, workers=0) as both:
        session = both.session()
        # (refused before the bytes are read: any package will do)
        with pytest.raises(ArgumentError, match="pptx decks"):
            session.open(DECK, "report.docx", kind="docx", redline="hidden-slides")
