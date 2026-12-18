"""Every cache has an owner (round 70, A1): a deck opened, rendered and closed, the session
shut down and the toolbox closed, ``memory_held()`` is back at its baseline --
counts of what is alive, not the process's memory, so no timing or allocator enters.  A
shut-down session refuses further use, and a closed toolbox further sessions, each naming what
ended it; a session made before the toolbox closed goes on until it is shut down."""

from __future__ import annotations

import gc
from pathlib import Path

import pytest

from ooxml_edit.tools import Limits, SessionShutDown, Toolbox, memory_held

from pptx_agent.tools import FORMAT, GROUPS, TOOLS

#: A two-slide deck with a picture and embedded faces (fixtures/README.md).
DECK = Path(__file__).parent / "fixtures" / "real-basic-theme.pptx"


def _toolbox(**given) -> Toolbox:
    return Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0,
                   limits=Limits(image_budget=None, **given))


def _held() -> dict[str, int]:
    gc.collect()
    return memory_held()


def test_memory_held_returns_to_its_baseline_after_each_close():
    baseline = _held()
    assert {"deck_pictures", "deck_fonts", "session_caches"} <= set(baseline)
    for _ in range(3):
        box = _toolbox()
        session = box.session()
        doc = session.open(DECK.read_bytes(), DECK.name)
        rendered = box.dispatch(session, "render", {"doc": doc, "slides": [1, 2], "width": 640})
        assert rendered.ok, rendered.to_text()
        during = _held()
        assert during["deck_pictures"] > baseline["deck_pictures"]
        assert during["deck_fonts"] > baseline["deck_fonts"]
        session.close(doc)
        session.shutdown()
        session.shutdown()                  # again: nothing to do
        box.close()
        del box, session, rendered
        assert _held() == baseline


def test_a_shut_down_session_and_a_closed_toolbox_refuse_with_the_way_out():
    box = _toolbox()
    ended = box.session()
    ended.open(DECK.read_bytes(), DECK.name)
    ended.shutdown()
    with pytest.raises(SessionShutDown, match=r"Session\.shutdown\(\).*toolbox\.session\(\)"):
        box.dispatch(ended, "describe", {"doc": "d1"})
    live = box.session()                    # the toolbox goes on
    doc = live.open(DECK.read_bytes(), DECK.name)
    assert box.dispatch(live, "describe", {"doc": doc}).ok
    box.close()
    with pytest.raises(SessionShutDown, match=r"Toolbox\.close\(\).*new Toolbox"):
        box.session()
    box.close()                             # again: nothing to do
    # a session made before goes on, holding its host, until it is shut down
    assert box.dispatch(live, "describe", {"doc": doc}).ok
    live.shutdown()
    with pytest.raises(SessionShutDown, match=r"Session\.shutdown\(\)"):
        live.open(DECK.read_bytes(), DECK.name)


def test_the_picture_cache_is_a_named_limit():
    assert Limits().picture_cache_bytes == 64 * 1024 * 1024
    box = _toolbox(picture_cache_bytes=1)   # holds no picture past the drawing at hand
    session = box.session()
    doc = session.open(DECK.read_bytes(), DECK.name)
    assert box.dispatch(session, "render", {"doc": doc, "slides": [1, 2], "width": 640}).ok
    box.close()
    with pytest.raises(TypeError, match="picture_cache_byte"):
        Limits(picture_cache_byte=1)        # type: ignore[call-arg]
