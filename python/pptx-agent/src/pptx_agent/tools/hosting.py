"""PowerPoint's Rust host (Phase 4, S1): the :attr:`~ooxml_edit.tools.DocumentFormat.host` of the
pptx format, whose settings :mod:`ooxml_edit.tools.hosted` makes a toolbox's one Rust host with,
beside the other hosted formats' (:class:`ooxml_edit.tools.hosted.HostMakers`).

The host opens, holds, undoes and saves every deck; each deck tool's call runs there, and a tool
not ported to it yet is refused as not supported (its ``details.not_supported`` names the tool and
action), changing nothing.  The application's settings of the format (``deck_format``:
``min_text_size``, ``min_contrast``, the asset catalogue's folder and index) are the host's deck format's.
"""

from __future__ import annotations

import json
import threading
from typing import Any


class DeckHosting:
    """How a toolbox's Rust host holds decks, with the application's settings of the format
    (``min_text_size``: points, or points by kind of deck text; ``min_contrast``: the ratios any
    text and large text are held to; ``assets``: the asset
    catalogue's ``(folder, index)``, which the host reads itself)."""

    #: The kind of the documents it holds.
    kind = "pptx"

    _catalogue: "tuple[str, ...] | None" = None
    _catalogue_lock = threading.Lock()

    def __init__(self, *, min_text_size: Any = None,
                 min_contrast: "tuple[float | None, float | None]" = (None, None),
                 assets: "tuple[str, str | None] | None" = None) -> None:
        self.min_text_size = min_text_size
        self.min_contrast = min_contrast
        self.assets = assets

    def settings(self, font_dirs: Any) -> dict[str, Any]:
        """The application's settings of the deck format, as the Rust host takes them by
        keyword, for the sessions' ``font_dirs``: the folders a deck's text is measured with and
        an SVG picture's PNG fallback is drawn with (``deck_font_dirs``, :func:`deck_fonts`)."""
        minimum = None if self.min_text_size is None else json.dumps(self.min_text_size)
        return {"deck_min_text_size": minimum, "deck_min_contrast": self.min_contrast, "assets": self.assets,
                "deck_font_dirs": deck_fonts(font_dirs)}

    def pages(self, font_dirs: Any, locale: Any) -> None:
        """None: the host lays decks out itself, with the font folders :meth:`settings` gives it
        (``deck_font_dirs``); the page setup a format gives here is Word's (docx2svg's)."""
        return None

    def opened(self, session: Any, doc: str) -> None:
        """Nothing is said of a deck the application opened."""

    def catalogue(self) -> tuple[str, ...]:
        """The names of the host's tools (with an asset catalogue, its search tool too)."""
        with DeckHosting._catalogue_lock:
            if DeckHosting._catalogue is None:
                from ooxml_edit.tools.hosted import host_tools

                DeckHosting._catalogue = host_tools()
            names = DeckHosting._catalogue
        if self.assets is not None:
            from .format import FIND_ASSET

            names = (*names, FIND_ASSET)
        return names


def deck_fonts(font_dirs: Any) -> list[str]:
    """The application's font folders, as pptx-agent 0.1 used them: ``font_dirs`` (``None``:
    ``OOXML_FONT_DIRS``'s; ``[]``: none, the variable not read), which a deck's text is measured
    with (0.1's ``user_metrics``). An SVG picture's PNG fallback is drawn with them and then the
    font bundle (ooxml-core's own, ooxml-fonts), the system's fonts after them only without a
    bundle (pptx2svg's ``svg_to_png``)."""
    from ooxml_edit.tools.hosted import user_font_dirs

    return user_font_dirs(None if font_dirs is None else list(font_dirs))


#: The format's host with the default settings.
HOSTING = DeckHosting()
