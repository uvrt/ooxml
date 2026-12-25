"""ooxml-core and its fonts (ooxml-fonts), as installed, open a deck and draw its first slide.

    python tools/check_core_draws.py [DECK]

Prints the Python and the C library it ran on.  release.yml runs it on the wheels of its run,
in environments that hold nothing else.  Standard library and ooxml-core only.
"""

from __future__ import annotations

import json
import platform
import sys
from importlib.metadata import version
from pathlib import Path

import ooxml_core
import ooxml_fonts

DECK = Path(__file__).resolve().parent.parent / "python" / "pptx-agent" / "tests" / "fixtures" / "sample.pptx"


def main(argv: list[str]) -> int:
    deck = Path(argv[0]) if argv else DECK
    print("Python", sys.version.replace("\n", " "), "on", *platform.libc_ver(), platform.machine())
    assert Path(ooxml_core.FONT_BUNDLE).resolve() == ooxml_fonts.FILES_DIR, "ooxml-core did not find ooxml-fonts"
    assert not hasattr(ooxml_core, "_alloc_stats"), "a released wheel counts allocations (alloc-count)"
    session = ooxml_core.Host().session()
    doc = session.open(deck.read_bytes(), name=deck.name)
    text, files, _ = session.call("render", json.dumps({"doc": doc, "slides": ["1"]}))
    reply = json.loads(text)
    assert reply.get("ok", True) and len(files) == 1, reply
    name, kind, png = files[0]
    assert png.startswith(b"\x89PNG\r\n\x1a\n"), (name, kind, png[:8])
    print("ooxml-core", version("ooxml-core"), "drew", name, len(png), "bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
