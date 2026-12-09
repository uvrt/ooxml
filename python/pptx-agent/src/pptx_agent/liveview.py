"""An application's live view of a deck the Rust host holds: the changes feed (lane CSL3).

A page that shows a deck as agents edit it -- each slide as SVG, redrawn where an edit
changed it -- asks the session's changes feed, which sends only what changed: on each changed
slide the shapes whose drawing changed (a shape of the slide, its layout or its master, each
by its address), the ids of those gone, the slide list when it changed, and each picture once,
by content address.  A :class:`FeedClient` keeps the latest drawing of every slide, keyed by
the slide's ``sldId``, and applies each answer::

    from pptx_agent.liveview import FeedClient

    client = FeedClient()
    client.update(session, "d1")                     # first call: every slide
    for slide in client.slides:                      # sldIds in slide order
        put(slide, client.svg(slide))
    ...
    answer = client.update(session, "d1")            # after edits: what changed since
    for slide in client.changed(answer):
        put(slide, client.svg(slide))

docs/liveview.md is the client protocol.  The work is the Rust host's
(``HostedSession.changes``, ooxml-edit's); this replaces 0.1's pptx2svg live view.
"""

from __future__ import annotations

import base64
import re
from dataclasses import dataclass, field
from typing import Any, Mapping

__all__ = ["FeedClient", "changes", "embed_pictures"]


def changes(session: Any, doc: str, *, since: str | None = None, pages: bool = True) -> dict[str, Any]:
    """What changed in the deck ``doc`` after ``since`` (a ``token`` an answer gave;
    ``None``: everything): the changes feed's answer as ``HostedSession.changes`` gives it
    (docs/liveview.md).  ``pages=False`` never paints: the version, parts and shapes only.
    Raises ``TypeError`` for a document that is not a deck the session's Rust host holds,
    the session's refusal (a ``ToolError``) otherwise."""
    if not callable(getattr(session, "changes", None)) or not callable(getattr(session, "kind_of", None)):
        raise TypeError("changes takes (session, doc): a deck's live view is its session's -- open it in one "
                        "(doc = session.open(data, name)) and call changes(session, doc)")
    if session.kind_of(doc) != "pptx":
        raise TypeError(f"{doc} is not a deck the session's Rust host holds; the changes feed of a Word "
                        "document is docx_agent.liveview's")
    return session.changes(doc, since, pages=pages)


def _quote(text: str) -> str:
    """``text`` as an attribute value, quoted as the Rust writer quotes it (``exact::quote``)."""
    escaped = text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    escaped = escaped.replace("\n", "&#10;").replace("\r", "&#13;").replace("\t", "&#9;")
    if '"' in escaped:
        if "'" in escaped:
            return '"' + escaped.replace('"', "&quot;") + '"'
        return "'" + escaped + "'"
    return '"' + escaped + '"'


@dataclass
class _Group:
    dy: int
    svg: str
    defs: str = ""


@dataclass
class _Slide:
    order: list[str] = field(default_factory=list)
    groups: dict[str, _Group] = field(default_factory=dict)


@dataclass
class FeedClient:
    """The latest drawing of every slide of one deck, kept by applying the changes feed's
    answers in order (docs/liveview.md): ``token`` (the next ``since``), ``slides`` (the
    ``sldId`` of each, in slide order), each slide's ``frames`` (``width``, ``height`` in
    points, ``width_px``, ``height_px``), its groups' order and content, and the ``pictures``
    sent, by content address (``(mime, bytes)``).  A slide is kept by its ``sldId``, never by
    its place, so a slide moved or one deleted before it keeps its drawing."""

    token: str | None = None
    slides: list[int] = field(default_factory=list)
    frames: dict[int, dict[str, Any]] = field(default_factory=dict)
    drawn: dict[int, _Slide] = field(default_factory=dict)
    pictures: dict[str, tuple[str, bytes]] = field(default_factory=dict)

    @property
    def slide_count(self) -> int:
        return len(self.slides)

    def update(self, session: Any, doc: str) -> dict[str, Any]:
        """``update(session, doc)``: the answer since this client's ``token``, applied."""
        answer = changes(session, doc, since=self.token)
        self.apply(answer)
        return answer

    def apply(self, answer: Mapping[str, Any]) -> None:
        """Apply one answer (with pages): a full one replaces every slide; otherwise the
        slide list where it is given, then each changed slide's removals, groups and order."""
        pages = answer.get("pages")
        if pages is None:
            raise ValueError("this answer has no pages: ask the changes feed with pages=True")
        if answer.get("full"):
            self.drawn = {}
        listed = pages.get("list")
        if listed is not None:
            self.slides = [entry["slide"] for entry in listed]
            self.frames = {entry["slide"]: {key: value for key, value in entry.items() if key != "slide"}
                           for entry in listed}
            self.drawn = {slide: self.drawn.get(slide, _Slide()) for slide in self.slides}
        for change in pages["changed"]:
            slide = self.drawn[change["slide"]]
            for gone in change["removed"]:
                slide.groups.pop(gone, None)
            defs = change["defs"]
            for id_, group in change["groups"].items():
                slide.groups[id_] = _Group(group["dy"], group["svg"], defs.get(id_, ""))
            for id_, dy in change["moved"].items():
                slide.groups[id_].dy = dy
            if "order" in change:
                slide.order = list(change["order"])
        self.pictures.update(answer.get("pictures", {}))
        self.token = answer["token"]

    @staticmethod
    def changed(answer: Mapping[str, Any]) -> list[int]:
        """The ``sldId`` of each slide an answer changed."""
        return [change["slide"] for change in answer["pages"]["changed"]]

    def svg(self, slide: int, *, embed: bool = False) -> str:
        """The slide ``slide`` (its ``sldId``) as one SVG document, byte for byte what the
        feed's writer writes for it (``feed_svg``); pictures referenced
        ``href="picture:<hash>"``, or embedded with ``embed`` (:func:`embed_pictures`).
        Raises ``KeyError`` for a slide the deck does not have."""
        frame, drawn = self.frames[slide], self.drawn[slide]
        out = [f'<svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="{frame["width"]}" '
               f'height="{frame["height"]}" viewBox="0 0 {frame["width_px"]} {frame["height_px"]}">\n'
               f'<rect width="{frame["width_px"]}" height="{frame["height_px"]}" fill="#FFFFFF"/>']
        for id_ in drawn.order:
            group = drawn.groups[id_]
            out.append(f'\n<g data-feed-group={_quote(id_)} transform="translate(0,{group.dy})">')
            if group.defs:
                out.append(f"\n<defs>{group.defs}</defs>")
            out.append(group.svg)
            out.append("\n</g>")
        out.append("\n</svg>\n")
        svg = "".join(out)
        return embed_pictures(svg, self.pictures) if embed else svg


#: A picture the changes feed draws by its content address.
_PICTURE_HREF = re.compile(r'href="picture:([0-9a-f]{32})"')


def embed_pictures(svg: str, pictures: Mapping[str, tuple[str, bytes]]) -> str:
    """``svg`` (a :class:`FeedClient` slide's) with every picture it references by content
    address embedded as a ``data:`` URI; an address ``pictures`` lacks raises ``KeyError``."""

    def replace(match: re.Match) -> str:
        mime, data = pictures[match.group(1)]
        return f'href="data:{mime};base64,{base64.b64encode(data).decode("ascii")}"'

    return _PICTURE_HREF.sub(replace, svg)
