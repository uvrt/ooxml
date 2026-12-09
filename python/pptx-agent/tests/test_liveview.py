"""A deck's live view over the changes feed (lane CSL3): a client that starts empty and applies
each answer by slide rebuilds every slide as a session that opens the deck's saved bytes
afresh paints it, byte for byte, over seeded edits (shapes added, slides added, moved and
deleted, undos); the token carries its field key through; a moved slide keeps its drawing by
its ``sldId``; readers on threads while writers edit (on 3.15t with the GIL off too) each get
one version and end at the head."""

from __future__ import annotations

import random
import threading
from pathlib import Path

import pytest

from ooxml_edit.tools import Toolbox

from pptx_agent.liveview import FeedClient, changes, embed_pictures
from pptx_agent.tools import FORMAT, GROUPS, TOOLS

DECK = Path(__file__).parent / "fixtures" / "authoring-integration.pptx"
#: How long the threaded test's threads may take in all before it calls them deadlocked.
DEADLINE = 90.0


@pytest.fixture(scope="module")
def toolbox():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
        yield box


@pytest.fixture
def opened(toolbox):
    session = toolbox.session()
    return toolbox, session, session.open(DECK.read_bytes(), DECK.name)


def _afresh(box, session, doc) -> FeedClient:
    """The deck as a session that opens its saved bytes afresh paints it."""
    other = box.session()
    again = other.open(session.save(doc).data, "again.pptx")
    client = FeedClient()
    client.update(other, again)
    return client


def _same_slides(client: FeedClient, box, session, doc, at: str) -> None:
    fresh = _afresh(box, session, doc)
    assert client.slides == fresh.slides, at
    for slide in fresh.slides:
        assert client.svg(slide) == fresh.svg(slide), f"slide {slide}, {at}"


def _shape(box, session, doc, slide, n: int):
    item = {"preset": "rect", "box": {"x": 20 + (n % 7) * 60, "y": 300, "w": 50, "h": 40}, "text": f"shape {n}"}
    return box.dispatch(session, "ppt_add_shape", {"doc": doc, "slide": str(slide), "items": [item]})


def test_a_client_applying_the_feed_rebuilds_every_slide(opened):
    box, session, d1 = opened
    client = FeedClient()
    first = client.update(session, d1)
    assert first["full"] and client.slides == [entry["slide"] for entry in first["pages"]["list"]]
    _same_slides(client, box, session, d1, "first")
    rng = random.Random(7)
    for step in range(10):
        slide = rng.choice(client.slides)
        kind = rng.randrange(6)
        if kind in (0, 1):
            result = _shape(box, session, d1, slide, step)
        elif kind == 2:
            result = box.dispatch(session, "ppt_add_slide", {"doc": d1, "layout": "Authoring Contract Layout"})
        elif kind == 3:
            result = box.dispatch(session, "ppt_manage_slides", {"doc": d1, "action": "move", "slide": str(slide),
                                                                 "to": 1})
        elif kind == 4 and client.slide_count > 1:
            result = box.dispatch(session, "ppt_manage_slides", {"doc": d1, "action": "delete",
                                                                 "slide": str(slide)})
        else:
            result = box.dispatch(session, "undo", {"doc": d1})
        assert result.ok or result.error is not None
        answer = client.update(session, d1)
        assert not answer["full"], step
        assert set(client.changed(answer)) <= set(client.slides), step
        _same_slides(client, box, session, d1, f"step {step}")


def test_a_moved_slide_keeps_its_drawing_by_its_slide_id(opened):
    box, session, d1 = opened
    assert box.dispatch(session, "ppt_add_slide", {"doc": d1, "layout": "Authoring Contract Layout"}).ok
    client = FeedClient()
    client.update(session, d1)
    first, last = client.slides[0], client.slides[-1]
    drawn = {slide: client.svg(slide) for slide in client.slides}
    assert box.dispatch(session, "ppt_manage_slides", {"doc": d1, "action": "move", "slide": str(last),
                                                       "to": 1}).ok
    answer = client.update(session, d1)
    assert client.slides[:2] == [last, first]
    # the move changed the slides' places, not their drawings: each is the one it was
    assert {slide: client.svg(slide) for slide in client.slides} == drawn
    assert [change["slide"] for change in answer["pages"]["changed"]] == client.changed(answer)
    _same_slides(client, box, session, d1, "after the move")


def test_the_client_carries_the_token_with_its_field_key_through(opened):
    box, session, d1 = opened
    client = FeedClient()
    first = client.update(session, d1)
    # <nonce>-<seq>~<key>: the key names what the drawing's date fields show
    nonce_seq, key = client.token.split("~")
    assert nonce_seq == f"{first['session']}-{first['version']}" and key
    slide = client.slides[0]
    assert _shape(box, session, d1, slide, 1).ok
    answer = client.update(session, d1)
    assert answer["since"] == f"{nonce_seq}~{key}" and not answer["full"]
    assert client.changed(answer) == [slide]
    assert client.token.endswith(f"~{key}")
    _same_slides(client, box, session, d1, "after the shape")
    # an older token, of no key, is still answered as a delta
    older = changes(session, d1, since=client.token.split("~")[0])
    assert not older["full"] and older["token"] == client.token


def test_pictures_embed_and_a_word_document_is_refused_with_the_way_out(opened):
    box, session, d1 = opened
    client = FeedClient()
    client.update(session, d1)
    for slide in client.slides:
        assert "picture:" not in client.svg(slide, embed=True)
    assert embed_pictures('<image href="x.png"/>', {}) == '<image href="x.png"/>'
    with pytest.raises(TypeError, match="open it in one"):
        changes(object(), d1)


def test_readers_on_threads_during_writers_each_get_one_version(opened):
    """Four writers and three feed readers at once (on 3.15t with the GIL off too: the call
    lets the interpreter lock go): each answer's version never goes back, one ``behind`` is
    past it, and once the writers are done every reader's slides are the session's."""
    box, session, d1 = opened
    probe = FeedClient()
    probe.update(session, d1)
    target = probe.slides[0]
    errors: list = []
    done = threading.Event()

    def writer(w: int):
        def write():
            for n in range(4):
                result = _shape(box, session, d1, target, w * 10 + n)
                assert result.ok, result.error and result.error.to_json()
        return write

    readers = [FeedClient() for _ in range(3)]

    def reader(client: FeedClient):
        def read():
            last = -1
            while not done.is_set() or last < 0:
                answer = client.update(session, d1)
                assert answer["version"] >= last, "an answer of an earlier version"
                assert answer.get("behind", answer["version"] + 1) > answer["version"]
                last = answer["version"]
        return read

    def run(job):
        try:
            job()
        except BaseException as error:  # noqa: BLE001 -- reported below
            errors.append(error)

    writers = [threading.Thread(target=run, args=(writer(w),), daemon=True) for w in range(4)]
    reading = [threading.Thread(target=run, args=(reader(c),), daemon=True) for c in readers]
    for thread in writers + reading:
        thread.start()
    for thread in writers:
        thread.join(DEADLINE)
    done.set()
    for thread in reading:
        thread.join(DEADLINE)
    assert not any(t.is_alive() for t in writers + reading), "deadlock"
    assert not errors, errors
    for client in readers:
        while "behind" in client.update(session, d1):
            pass
        _same_slides(client, box, session, d1, "after the writers")
