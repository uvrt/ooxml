"""A toolbox of decks and Word documents (Phase 4, S1): both held by the one Rust host, a
deck beside a document in one session, and a Word call that names a deck (a copy's source)
refused as not supported until decks' blocks are served."""

from __future__ import annotations

from pathlib import Path

import pytest

from ooxml_edit.tools import Toolbox

import pptx_agent.tools as deck

docx = pytest.importorskip("docx_agent.tools")

DECK = Path(__file__).parent / "fixtures" / "real-basic-theme.pptx"


@pytest.fixture(scope="module")
def toolbox():
    # (the shared tools of both merge into one; the shared group is in both lists)
    with Toolbox([*deck.TOOLS, *docx.TOOLS], formats=[deck.FORMAT, docx.FORMAT],
                 groups=[*deck.GROUPS, *docx.GROUPS[1:]], workers=0) as box:
        yield box


def test_a_deck_and_a_document_share_one_host(toolbox):
    session = toolbox.session()
    word = toolbox.dispatch(session, "new_document", {"kind": "docx"})
    assert word.ok, word.error
    d2 = session.open(DECK.read_bytes(), DECK.name)
    assert [session.documents[d].kind for d in session.documents] == ["docx", "pptx"]
    assert toolbox.dispatch(session, "describe", {"doc": word.doc}).ok
    described = toolbox.dispatch(session, "describe", {"doc": d2})
    assert described.ok, described.error
    assert described.data["slides"]


def test_a_word_copy_from_a_deck_is_refused_not_supported(toolbox):
    session = toolbox.session()
    word = toolbox.dispatch(session, "new_document", {"kind": "docx"})
    d2 = session.open(DECK.read_bytes(), DECK.name)
    result = toolbox.dispatch(session, "word_copy_from", {
        "doc": word.doc, "source_doc": d2, "range": "p:00000001", "at": "end"})
    assert not result.ok
    assert result.error.code == "refused", result.error
    assert "not_supported" in (result.error.details or {}), result.error
