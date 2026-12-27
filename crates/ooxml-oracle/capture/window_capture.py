"""An Office application's document window captured on screen, for the PowerPoint and Word oracles.

Owns: the capture tool -- ``capture.swift`` beside this module, built by ``swiftc`` once per
source and kept in the oracle's folder under the source's SHA-256 (:func:`tool`) -- and one
capture with it (:func:`window`): the application's windows at the given size in points, the one
whose title names the staged document kept, the others dropped.

Must not: take a lock, launch or quit an application, or keep the display awake: the oracle that
calls it does all three (``powerpoint/oracle.py``, ``word/oracle.py``: ``Session.capture_window``).
Standard library only.
"""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path
from time import sleep

#: The ScreenCaptureKit window capture's source.
SOURCE = Path(__file__).resolve().parent / "capture.swift"
#: ScreenCaptureKit's "the user declined" (SCStreamErrorDomain).
REFUSED = "Code=-3801"
#: The seconds before the one other try after :data:`REFUSED`.
REFUSED_WAIT = 2


def tool(oracle_dir: Path) -> Path:
    """The capture tool built from :data:`SOURCE` by ``swiftc``, kept in ``oracle_dir`` under the
    source's SHA-256 (built once per source)."""
    source = SOURCE.read_bytes()
    built = oracle_dir / f"capture-{hashlib.sha256(source).hexdigest()[:16]}"
    if not built.exists():
        oracle_dir.mkdir(parents=True, exist_ok=True)
        building = built.with_suffix(".building")
        subprocess.run(["swiftc", "-O", str(SOURCE), "-o", str(building)], check=True,
                       capture_output=True, timeout=600)
        os.replace(building, built)
    return built


def window(built: Path, bundle: str, width: str, height: str, staged: str, kept: Path) -> str | None:
    """The window of application ``bundle`` titled with ``staged`` (the staged document's name)
    captured by the tool ``built`` at ``width`` x ``height`` points and moved to ``kept``; ``None``
    when done, else why not."""
    failed = _taken(built, bundle, width, height, staged, kept)
    if failed is not None and REFUSED in failed:
        # On a loaded machine macOS's capture service can check the permission of the helper that just
        # ended instead of this one's and answer "declined": one more try, a second refusal is real.
        sleep(REFUSED_WAIT)
        failed = _taken(built, bundle, width, height, staged, kept)
    return failed


def _taken(built: Path, bundle: str, width: str, height: str, staged: str, kept: Path) -> str | None:
    """:func:`window`'s one try, in a process of its own."""
    with tempfile.TemporaryDirectory(prefix="office-capture-") as shots:
        prefix = Path(shots) / "window"
        try:
            taken = subprocess.run([str(built), str(prefix), width, height, bundle], capture_output=True,
                                   text=True, timeout=90)
        except subprocess.TimeoutExpired:
            return "the capture did not return within 90 s"
        found = [json.loads(line[len("RESULT "):]) for line in taken.stdout.splitlines()
                 if line.startswith("RESULT ")]
        ours = [w for w in found if w.get("ok") and staged in w.get("title", "")]
        if len(ours) != 1:
            return (f"expected one window titled {staged}, found {found}: "
                    f"{taken.stdout[-1000:]}{taken.stderr[-500:]}")
        shutil.move(ours[0]["path"], kept)
    return None
