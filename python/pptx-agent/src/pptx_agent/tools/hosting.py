"""PowerPoint's Rust host (Phase 4, S1): the :attr:`~ooxml_edit.tools.DocumentFormat.host` of the
pptx format, whose settings :mod:`ooxml_edit.tools.hosted` makes a toolbox's one Rust host with,
beside the other hosted formats' (:class:`ooxml_edit.tools.hosted.HostMakers`).

The host opens, holds, undoes and saves every deck; each deck tool's call runs there, and a tool
not ported to it yet is refused as not supported (its ``details.not_supported`` names the tool and
action), changing nothing.  The application's settings of the format (``deck_format``:
``min_text_size``, the asset catalogue's folder and index) are the host's deck format's.
"""

from __future__ import annotations

import json
import threading
from typing import Any


class DeckHosting:
    """How a toolbox's Rust host holds decks, with the application's settings of the format
    (``min_text_size``: points, or points by kind of deck text; ``assets``: the asset
    catalogue's ``(folder, index)``, which the host reads itself)."""

    #: The kind of the documents it holds.
    kind = "pptx"

    _catalogue: "tuple[str, ...] | None" = None
    _catalogue_lock = threading.Lock()

    def __init__(self, *, min_text_size: Any = None, assets: "tuple[str, str | None] | None" = None) -> None:
        self.min_text_size = min_text_size
        self.assets = assets

    def settings(self) -> dict[str, Any]:
        """The application's settings of the deck format, as the Rust host takes them by
        keyword."""
        minimum = None if self.min_text_size is None else json.dumps(self.min_text_size)
        return {"deck_min_text_size": minimum, "assets": self.assets}

    def pages(self, font_dirs: Any, locale: Any) -> None:
        """Decks are not laid out by the host yet: none."""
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


#: The format's host with the default settings.
HOSTING = DeckHosting()
