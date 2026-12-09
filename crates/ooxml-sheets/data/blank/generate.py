#!/usr/bin/env python3
"""Write the parts of a new workbook, as xlsx-agent 0.1.43 (the frozen reference) writes them.

xlsx-agent 0.1's ``edit/blank.py`` wrote a new workbook from what Excel writes for a new blank
workbook (measured in Excel for Mac 16.106, the platform's defaults Excel for Windows'): the
Office theme with Aptos Narrow as the body face, the styles, one sheet ``Sheet1``, the workbook
and its relationships, the extended properties.  This writes every part of ``build()`` but
``docProps/core.xml`` (which ooxml-sheets writes for each new workbook: its title, author and
date) under this folder by part name (``ooxml_sheets::write::blank`` lists them in ``build``'s
zip order).  The crate reads the files with ``include_str!``.

Run with the frozen reference installed (``frozen_reference.py install phase4``) and
``PHASE4_REFERENCE_SHA`` set to its commit, from the repository root::

    PHASE4_REFERENCE_SHA=<commit> python crates/ooxml-sheets/data/blank/generate.py [--check]

``--check`` fails when a file differs from what the reference writes.  The frozen streams
(``tests/test_write_table``) and ooxml-sheets' ``blank`` tests check the workbook the files make.
"""

from __future__ import annotations

import io
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2] / "ooxml-oracle" / "python"))

import frozen_reference  # noqa: E402

frozen_reference.check()
from xlsx_agent.edit import blank  # noqa: E402

WRITTEN_BY_RUST = ("docProps/core.xml",)


def parts() -> dict[str, bytes]:
    out: dict[str, bytes] = {}
    with zipfile.ZipFile(io.BytesIO(blank.build())) as archive:
        for name in archive.namelist():
            out[name] = archive.read(name)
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
