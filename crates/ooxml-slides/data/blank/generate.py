#!/usr/bin/env python3
"""Write the parts of a new 16:9 deck, as pptx-agent 0.1.27 (the frozen reference) writes them.

pptx-agent 0.1's ``edit/blank.py`` wrote a new deck from tables measured in PowerPoint for Mac 16
(``make new presentation``, saved, read back): the Office theme, one master and its eleven
layouts, presProps, viewProps and tableStyles. This writes that deck at 16:9, with ``@LANG@``
where the text language goes and ``@DATE@`` where the date field's text goes, every part but
``docProps/core.xml`` and ``docProps/app.xml`` (which ooxml-slides writes for each new deck),
under this folder by part name (``ooxml_slides::new_deck`` lists them in ``build``'s zip order).
Other sizes are this deck resized (``ooxml_slides::slide_size``), as ``blank.build`` lays them
out. The crate reads the files with ``include_str!``.

Run with the frozen reference installed (``frozen_reference.py install phase4``) and
``PHASE4_REFERENCE_SHA`` set to its commit, from the repository root::

    PHASE4_REFERENCE_SHA=<commit> python crates/ooxml-slides/data/blank/generate.py [--check]

``--check`` fails when a file differs from what the reference writes. The Rust test against
``new-0.1.json`` (ooxml-session-slides) checks the deck the files make.
"""

from __future__ import annotations

import io
import sys
import zipfile
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / "ooxml-oracle" / "python"))

import frozen_reference  # noqa: E402

frozen_reference.check()
from pptx_agent.edit import blank  # noqa: E402

#: A date whose text (``M/D/YYYY``) is nowhere else in the parts.
DATE = datetime(2001, 2, 3, tzinfo=timezone.utc)
WRITTEN_BY_RUST = ("docProps/core.xml", "docProps/app.xml")


def parts() -> dict[str, bytes]:
    data = blank.build(*blank.SLIDE_SIZES["16:9"], language="@LANG@", created=DATE)
    out: dict[str, bytes] = {}
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        for name in archive.namelist():
            text = archive.read(name)
            assert b"@DATE@" not in text
            out[name] = text.replace(b">2/3/2001<", b">@DATE@<")
    for name in WRITTEN_BY_RUST:
        del out[name]
    return out


def main(argv: list[str]) -> int:
    check = "--check" in argv
    stale = []
    for name, text in parts().items():
        path = HERE / name
        if check:
            if not path.is_file() or path.read_bytes() != text:
                stale.append(name)
            continue
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text)
    for name in stale:
        print(f"{name}: differs from the frozen reference's; run without --check", file=sys.stderr)
    return 1 if stale else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
