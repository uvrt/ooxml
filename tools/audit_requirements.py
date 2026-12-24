"""The Python packages' requirements from outside this repository, for pip-audit
(.github/workflows/advisories.yml).

    python tools/audit_requirements.py newest
        Every requirement of python/*/pyproject.toml -- dependencies, extras, build system --
        as written there: what an install or CI takes today.
    python tools/audit_requirements.py oldest
        The oldest version (``name==x``) of each requirement an application can install with a
        package: its dependencies and its extras but DEV_EXTRAS.  A floor with a known
        vulnerability lets an application keep it.

The packages of this repository are left out: they are not on PyPI, where their names could be
anyone's.  Standard library only, Python 3.11+.
"""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path

PY = Path(__file__).resolve().parent.parent / "python"
#: The extras only this repository's own tests and checks install.
DEV_EXTRAS = {"dev", "test"}
NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")


def _name(requirement: str) -> str:
    match = NAME.match(requirement)
    if match is None:
        raise ValueError(f"not a requirement: {requirement!r}")
    return re.sub(r"[-_.]+", "-", match[0]).lower()


def _floor(requirement: str) -> str:
    match = re.search(r"(?:>=|==)\s*([^,;\s]+)", requirement)
    if match is None:
        raise ValueError(f"{requirement!r} names no oldest version (>=)")
    return f"{_name(requirement)}=={match[1]}"


def requirements(which: str, root: Path = PY) -> list[str]:
    """The ``newest`` or ``oldest`` requirements of the packages under ``root``, sorted."""
    projects = [tomllib.loads(path.read_text(encoding="utf-8")) for path in sorted(root.glob("*/pyproject.toml"))]
    ours = {_name(p["project"]["name"]) for p in projects}
    found = set()
    for project in projects:
        shipped = list(project["project"].get("dependencies", []))
        others = list(project["build-system"]["requires"])
        for extra, names in project["project"].get("optional-dependencies", {}).items():
            (others if extra in DEV_EXTRAS else shipped).extend(names)
        if which == "oldest":
            found |= {_floor(r) for r in shipped if _name(r) not in ours}
        else:
            found |= {r for r in shipped + others if _name(r) not in ours}
    return sorted(found)


if __name__ == "__main__":
    if sys.argv[1:] not in (["newest"], ["oldest"]):
        sys.exit(__doc__)
    print("\n".join(requirements(sys.argv[1])))
