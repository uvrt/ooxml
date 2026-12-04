"""Excel's Rust host (Phase 4, S3): the :attr:`~ooxml_edit.tools.DocumentFormat.host` of the xlsx
format, whose settings :mod:`ooxml_edit.tools.hosted` makes a toolbox's one Rust host with, beside
the other hosted formats' (:class:`ooxml_edit.tools.hosted.HostMakers`).

The host opens, holds, undoes and saves every workbook; each workbook tool's call runs there, and
a tool not ported to it yet is refused as not supported (its ``details.not_supported`` names the
tool and action), changing nothing.  The application's settings of the format (``format``:
``grouping``, ``local_dates``, ``tables``) are the host's workbook format's, checked for their
form by the host.
"""

from __future__ import annotations

import json
import threading
from typing import Any


class WorkbookHosting:
    """How a toolbox's Rust host holds workbooks, with the application's settings of the
    format (``settings``: ``grouping``, ``local_dates`` and ``tables``, as the host takes
    them; ``None``: the defaults)."""

    #: The kind of the documents it holds.
    kind = "xlsx"

    _catalogue: "tuple[str, ...] | None" = None
    _catalogue_lock = threading.Lock()

    def __init__(self, settings: "dict[str, Any] | None" = None) -> None:
        self.workbook = settings

    def settings(self, font_dirs: Any) -> dict[str, Any]:
        """The application's settings of the workbook format, as the Rust host takes them by
        keyword (workbooks draw nothing: ``font_dirs`` are not read)."""
        return {"workbook": None if self.workbook is None else json.dumps(self.workbook)}

    def pages(self, font_dirs: Any, locale: Any) -> None:
        """Workbooks are not laid out by the host: none."""
        return None

    def opened(self, session: Any, doc: str) -> None:
        """Nothing is said of a workbook the application opened."""

    def catalogue(self) -> tuple[str, ...]:
        """The names of the host's tools."""
        with WorkbookHosting._catalogue_lock:
            if WorkbookHosting._catalogue is None:
                from ooxml_edit.tools.hosted import host_tools

                WorkbookHosting._catalogue = host_tools()
            return WorkbookHosting._catalogue


#: The format's host with the default settings.
HOSTING = WorkbookHosting()
