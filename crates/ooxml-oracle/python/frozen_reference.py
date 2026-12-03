"""The Phase 4 frozen reference: PowerPoint's and Excel's Python as released at v2026.12.01.

Phase 4 moves pptx-agent, pptx2svg and xlsx-agent into Rust and deletes their Python from main.
Before that they are frozen, as docx-agent 0.1 was (reference_packages.py): the ``[phase4.*]``
entries of ``crates/ooxml-oracle/reference.toml`` name, for each frozen package, the commit, the
version it was released as there and the packages it runs (``needs``).  :func:`install` puts
them, from ``git archive`` of that commit, into the running interpreter's environment -- one of
their own, never the docx reference's (whose ooxml-common and ooxml-edit are older) -- and
:func:`check` fails a run that imports a frozen package from anywhere else (the checkout's
``python/``, say).  The gates' action and a lane's local run install it the same way::

    python crates/ooxml-oracle/python/frozen_reference.py install phase4

Not part of the docx reference's chain (reference_cache.py): a change here leaves the docx
reference cache warm.  Standard library only (tomli on Python 3.10).
"""

from __future__ import annotations

import argparse
import importlib.util
import os
import subprocess
import sys
import sysconfig
import tarfile
import tempfile
from dataclasses import dataclass
from pathlib import Path

if sys.version_info >= (3, 11):
    import tomllib
else:                                     # Python 3.10: the backport (docx-agent's dev extra)
    import tomli as tomllib

ROOT = Path(__file__).resolve().parents[3]
REFERENCE_TOML = Path(__file__).resolve().parents[1] / "reference.toml"
#: The variable a run that uses an installed frozen reference sets to its commit.
ENV = "PHASE4_REFERENCE_SHA"
#: The import name of each package folder below ``python/`` a Phase 4 entry may name.
MODULES = {"ooxml-common": "ooxml_common", "ooxml-edit": "ooxml_edit", "pptx2svg": "pptx2svg",
           "pptx2svg/packages/pptx2svg-fonts": "pptx2svg_fonts", "pptx-agent": "pptx_agent",
           "xlsx-agent": "xlsx_agent"}
#: What the installed packages need from outside the repository, beside their own pins: the
#: Markdown parser pptx-agent reads Markdown with, the PNG rasteriser, and pytest (with xdist) for
#: their suites.
EXTERNAL = ("lxml", "markdown-it-py", "mdit-py-plugins", "resvg-py", "pillow", "pytest", "pytest-xdist")


@dataclass(frozen=True)
class Entry:
    """One frozen package: its folder below ``python/``, commit, released version and needs."""

    package: str
    sha: str
    version: str
    needs: tuple[str, ...]


def entries(group: str = "phase4", path: Path = REFERENCE_TOML) -> list[Entry]:
    """The frozen packages of ``group`` (``[phase4.<package>]``), as reference.toml names them."""
    table = tomllib.loads(path.read_text()).get(group)
    if not isinstance(table, dict) or not table:
        raise SystemExit(f"{path}: no [{group}.<package>] entries")
    out = []
    for package, entry in table.items():
        sha = entry.get("sha")
        if not isinstance(sha, str) or len(sha) != 40 or any(c not in "0123456789abcdef" for c in sha):
            raise SystemExit(f"{path}: [{group}.{package}] sha must be a full commit id: {sha!r}")
        needs = tuple(entry.get("needs", ()))
        unknown = [name for name in (package, *needs) if name not in MODULES]
        if unknown:
            raise SystemExit(f"{path}: [{group}.{package}] names no package folder {unknown}")
        out.append(Entry(package, sha, str(entry["version"]), needs))
    return out


def commit(group: str = "phase4", path: Path = REFERENCE_TOML) -> str:
    """The one commit ``group``'s packages are frozen at (one environment holds them all)."""
    shas = {entry.sha for entry in entries(group, path)}
    if len(shas) != 1:
        raise SystemExit(f"{path}: the [{group}] packages name {len(shas)} commits; one environment holds one")
    return shas.pop()


def folders(group: str = "phase4", path: Path = REFERENCE_TOML) -> list[str]:
    """Every package folder ``group`` installs: the frozen packages and their needs, needs first."""
    found: dict[str, None] = {}
    for entry in entries(group, path):
        for name in (*entry.needs, entry.package):
            found.setdefault(name, None)
    order = list(MODULES)
    return sorted(found, key=order.index)


def _version_at(source: Path, folder: str) -> str:
    project = tomllib.loads((source / "python" / folder / "pyproject.toml").read_text())["project"]
    return str(project["version"])


def install(group: str = "phase4", *, python: str = sys.executable, keep: Path | None = None) -> str:
    """Install ``group``'s packages from ``git archive`` of their commit into ``python``'s
    environment (pip, the external packages too); the commit.  ``keep`` keeps the archive's
    files there (a lane's reference folder), else a temporary folder is used."""
    sha = commit(group)
    if subprocess.run(["git", "cat-file", "-e", f"{sha}^{{commit}}"], cwd=ROOT, capture_output=True).returncode:
        subprocess.run(["git", "fetch", "--no-tags", "--depth", "1", "origin", sha], cwd=ROOT, check=True)
    names = folders(group)
    with tempfile.TemporaryDirectory() as scratch:
        source = keep or Path(scratch) / "source"
        source.mkdir(parents=True, exist_ok=True)
        archive = Path(scratch) / "reference.tar"
        with open(archive, "wb") as out:
            subprocess.run(["git", "archive", sha, *[f"python/{name}" for name in names]], cwd=ROOT, stdout=out,
                           check=True)
        with tarfile.open(archive) as tar:
            tar.extractall(source, filter="data")
        for entry in entries(group):
            found = _version_at(source, entry.package)
            if found != entry.version:
                raise SystemExit(f"[{group}.{entry.package}] is {entry.version} in reference.toml, but "
                                 f"{found} at {sha[:12]}")
        pip = [python, "-m", "pip", "install", "--quiet"]
        subprocess.run([*pip, *EXTERNAL], check=True)
        # --no-deps: ooxml-edit names ooxml-core, which the reference never imports (a toolbox
        # of decks and workbooks keeps the Python session) and which is not installed
        subprocess.run([*pip, "--no-deps", *[str(source / "python" / name) for name in names]], check=True)
    return sha


def check(group: str = "phase4") -> str:
    """The commit of the installed reference this run uses; fails (SystemExit) unless :data:`ENV`
    names ``group``'s commit and each frozen module is the one installed in this environment's
    ``site-packages`` (not the checkout's, nor a source tree on the path)."""
    sha = os.environ.get(ENV)
    if sha != commit(group):
        raise SystemExit(f"{ENV}={sha} is not the [{group}] commit {commit(group)}: install the reference "
                         "(frozen_reference.py install) and set it")
    installed = Path(sysconfig.get_paths()["purelib"]).resolve()
    for name in folders(group):
        spec = importlib.util.find_spec(MODULES[name])
        origin = Path(spec.origin).resolve() if spec is not None and spec.origin else None
        if origin is None or not origin.is_relative_to(installed):
            raise SystemExit(f"{MODULES[name]} is imported from {origin}, not the installed reference")
    return sha


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    put = sub.add_parser("install", help="install a group's frozen packages into this interpreter's environment")
    put.add_argument("group", nargs="?", default="phase4")
    put.add_argument("--keep", type=Path, help="keep the archive's files in this folder")
    show = sub.add_parser("commit", help="print a group's commit")
    show.add_argument("group", nargs="?", default="phase4")
    args = parser.parse_args(argv)
    if args.command == "install":
        sha = install(args.group, keep=args.keep)
        print(f"the {args.group} reference: {', '.join(folders(args.group))} at {sha}; set {ENV}={sha}")
    else:
        print(commit(args.group))
    return 0


if __name__ == "__main__":
    sys.exit(main())
