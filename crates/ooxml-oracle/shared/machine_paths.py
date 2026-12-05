"""What an oracle says, kept free of the machine it ran on: the one cleaning every Office
oracle's ``Outcome.detail`` goes through as it is made (PowerPoint, Word, Excel), so a probe's
record, a printed line or a kept answer cannot hold this machine's paths or account name.

Loaded by file under a name of its own, as ``../capture/window_capture.py`` is (the oracles
are not a package).

Must not: import anything outside the standard library.
"""

from __future__ import annotations

from pathlib import Path

#: The repository's root (this module is ``crates/ooxml-oracle/shared/machine_paths.py``).
REPO_ROOT = Path(__file__).resolve().parents[3]


def cleaned(text: str | None) -> str:
    """``text`` with a path in the repository relative to its root, and any other path under
    the home folder (an oracle's staging folder, its group container) from ``~``."""
    home = str(Path.home())
    return (text or "").replace(f"{REPO_ROOT}/", "").replace(home, "~")
