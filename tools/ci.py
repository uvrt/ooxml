"""What CI runs for the Python packages, in one place.

The workflows (.github/workflows/ci.yml, freethreading.yml, release.yml) call this script
rather than spell out each package's installs and test command, so the seven packages'
differences live here and nowhere else:

    python tools/ci.py plan [--event EVENT] [--changed FILE]...
        Which packages to test, as GitHub Actions matrices (written to $GITHUB_OUTPUT when it
        is set, printed otherwise), and whether rust.yml's jobs run (`rust`, and `rust_<job>`
        for its path-filtered jobs, RUST_JOBS).  On a pull request only the packages a change touches, and
        every package that depends on one of them (``uses``, or ``pr_uses``, below); a change
        to a package's notes (NOTES) builds it without running its suite; a change to the test
        workflows or to this script (RUN_ALL_PREFIXES) runs everything.  A push to main, the
        nightly run and a manual run take all, but for rust.yml's wheels: a push to main builds
        them only when its changes (the merge's, against main before it) would on a pull
        request (``wheels_affected``); the nightly run, a manual run and release.yml build them
        every time.
        It refuses (exit 1) a pull request that edits a CHANGELOG.md, or changes what a
        package ships with no fragment for it (changelog_refusal, tools/changelog.py).
        Which Pythons each OS runs depends on the event (LEGS below): production runs
        CPython 3.15 (moving to 3.15t), development runs on macOS and macOS runners are
        scarce, so a pull request and a push to main run Linux and Windows on the newest
        Python and no macOS; the nightly and a manual run add every older Python on Linux
        and the newest on macOS.
        The free-threaded legs (`ft`, freethreading.yml) run on Linux only: nightly and manual
        runs, and a pull request that changes freethreading.yml.
    python tools/ci.py affected FILE...
        The packages those changed files select, one per line (for a quick look by hand).
    python tools/ci.py install PACKAGE [--free-threading]
        pip-installs the package (editable, with its test extras) and the siblings it needs,
        all from this checkout -- never from the old repositories.
    python tools/ci.py test PACKAGE [--event EVENT] [--free-threading] [--shard K/N] [--junit FILE]
        Runs the package's suite as its own repository's CI ran it; with --shard, only the
        test files of shard K of N (SHARDS below), with --junit, a JUnit report of it.
    python tools/ci.py shard PACKAGE K/N [--free-threading]
        The test files shard K of N runs, one per line.
    python tools/ci.py durations PACKAGE [--free-threading] JUNIT...
        Rewrites the package's GIL (or free-threaded) times in tools/ci_durations.json from
        the JUnit reports of a run's shards (the `junit-*` artifacts of python-tests.yml,
        ci.yml's run or freethreading.yml's), so the split stays even.
    python tools/ci.py gil-check PACKAGE
        On a free-threaded Python: importing the package, its modules and the extension
        modules its leg installs (``gil_imports``) leaves the GIL off.
    python tools/ci.py build-check PACKAGE
        The build job's checks: the version agrees with CHANGELOG.md and the changelog
        fragments (tools/changelog.py check), then ruff, and mypy where the package type checks,
        at the versions its dev extra pins (installed here); the same for its ``also_tests``
        folder where that has a ruff.toml (tools/office-tables).

Standard library only, Python 3.11+.
"""

from __future__ import annotations

import argparse
import functools
import json
import os
import subprocess
import sys
from pathlib import Path

import changelog
from changelog import RUST_WORKSPACE, is_notes, module_input

ROOT = Path(__file__).resolve().parent.parent
PY = ROOT / "python"

#: The Pythons the packages support, oldest first: every package's requires-python starts at the first.
PYTHONS = ["3.11", "3.12", "3.13", "3.14", "3.15"]

#: What a changed path changes besides the packages: the Rust core's Python module (MODULE)
#: and, within it, its bindings (BINDINGS).  ``uses`` names them as it names siblings.
MODULE = "ooxml-core"
BINDINGS = "ooxml-core bindings"
#: The oracle's own Python tests (crates/ooxml-oracle/pytest.ini: the harness's, python/tests,
#: and the recorded-Word tier, word/tests): run in docx-agent's environment (its tool host) by
#: docx-agent's suite (its ``also_tests``), so they run whenever docx-agent's tests do, and a
#: change to them or to what they read (ORACLE_TEST_PREFIXES) selects docx-agent's legs.
ORACLE_TESTS = "ooxml-oracle tests"
ORACLE_TEST_PREFIXES = ("crates/ooxml-oracle/python/", "crates/ooxml-oracle/word/", "crates/ooxml-oracle/pytest.ini",
                        "crates/ooxml-oracle/reference.toml", "crates/ooxml-oracle/decisions.toml",
                        "crates/ooxml-oracle/host/",
                        "crates/ooxml-oracle/powerpoint/", "crates/ooxml-oracle/frozen/",
                        "crates/ooxml-oracle/shared/", "crates/ooxml-oracle/capture/")
#: The host goldens (crates/ooxml-oracle/python/host_goldens.py): the oracle's tests replay their
#: docx streams, xlsx-agent's suite their mixed ones (a workbook beside a document), so a change to
#: them or to what records and replays them selects xlsx-agent's legs too.
HOST_GOLDENS = "host goldens"
HOST_GOLDENS_PREFIXES = ("crates/ooxml-oracle/host/", "crates/ooxml-oracle/python/host_goldens.py",
                         "crates/ooxml-oracle/python/host_features.py", "crates/ooxml-oracle/decisions.toml")

#: The font bundle (python/ooxml-fonts, the distribution ooxml-fonts): ooxml-core's dependency, data only
#: and no suite of its own.  Every leg that installs ooxml-core installs it from the checkout (a
#: sibling: it is not on PyPI), and a change to it selects their suites and rust.yml's `rust` job,
#: whose tests read its files.
FONTS = "ooxml-fonts"
FONTS_PREFIX = "python/ooxml-fonts/"

#: The Excel oracle's driver (Phase 4 F0: moved out of xlsx-agent's tests; the E lanes measure with it):
#: a change to it, or to what it shares with the other Office oracles, is xlsx-agent's.
EXCEL_ORACLE_PREFIXES = ("crates/ooxml-oracle/excel/", "crates/ooxml-oracle/shared/")
#: The measured tables the crates' data is written from (tools/office-tables), the generators that
#: write either, and what they write: the tables' tests re-run the generators, in ooxml-common's
#: legs (its ``also_tests``), so a change to any of these selects those legs.
TABLE_TESTS = "office-tables tests"
TABLES_PREFIX = "tools/office-tables/"
TABLE_TEST_PREFIXES = (TABLES_PREFIX, "crates/ooxml-fonts/tools/", "crates/ooxml-fonts/data/",
                       "crates/ooxml-drawingml/tools/", "crates/ooxml-drawingml/data/",
                       "crates/ooxml-render/data/", "crates/ooxml-style-names/data/")

#: The Rust core's crates behind a facade package's tools: a change to their code (a module
#: input, not their own tests) selects that package's suite on a pull request, beside the
#: bindings its ``pr_uses`` names (#546 changed ppt_set_text's Rust and ran no pptx-agent test).
FACADE_CRATES = {
    "pptx-agent": ("ooxml-slides", "ooxml-slides-layout", "ooxml-tools-slides", "ooxml-session-slides"),
    "xlsx-agent": ("ooxml-sheets", "ooxml-session-sheets", "ooxml-tools-sheets"),
}

#: Each package: the monorepo packages its test run uses (itself included; a package's
#: tests run when any of them changes), its siblings to install (pip requirement paths,
#: relative to python/), its own extras, and how its suite runs.  ``uses`` is
#: the transitive closure of what is installed, so it is the dependency graph the path filter
#: follows.  ``pr_uses``, where given, replaces it on a pull request: the
#: package's own dependencies without the siblings only its tests install (a push to main
#: still runs the suite against every one of them).  ``"windows": False``: no Windows leg on
#: any event (_select).
PACKAGES: dict[str, dict] = {
    "ooxml-common": {
        # The font bundle (FONTS), for tests/test_fonts.py.
        "uses": ["ooxml-common", FONTS, TABLE_TESTS],
        # The measured tables' tests (TABLE_TESTS), run after the suite, GIL legs only; its lint
        # and type check run in the build job.
        "also_tests": "tools/office-tables",
        "siblings": [FONTS],
        "extras": "dev",
        "pytest": [],
        "mypy": True,
        # One leg (ubuntu, the newest Python) runs the suite under coverage instead, with
        # this floor: the suite is meant to hold the package by itself, not through the
        # renderers' suites.  86 since phase 5 PR 3b removed the well-covered zipparts/opc
        # (86.4% of what is left).
        "coverage": "86",
        # A Windows leg on every event (LEGS, "smoke"), the one package with one.  Its
        # Windows-specific code (the font folders) is gone, so the leg is a smoke test only.
        "windows_smoke": True,
        "gil_imports": ["fontTools.ttLib"],
    },
    "ooxml-edit": {
        # ooxml-core (built here by maturin): the Rust host behind the Toolbox, a dependency
        # since Phase 3 E2 (ooxml_core internal, reached only through ooxml_edit.tools.hosted).
        "uses": ["ooxml-common", "ooxml-core", FONTS, "ooxml-edit"],
        # On a pull request: the bindings, not the Rust core's other crates (main runs those).
        "pr_uses": ["ooxml-common", BINDINGS, "ooxml-edit"],
        "siblings": ["ooxml-common", FONTS, "ooxml-core"],
        "extras": "dev",
        "pytest": [],
        "ft_pytest": ["-v", "-o", "faulthandler_timeout=300"],
        "mypy": True,
        "mypy_siblings": ["ooxml-common"],
        # No Windows leg: ooxml-core's wheels are Linux only, and production runs Linux.
        "windows": False,
        "gil_imports": ["ooxml_core"],
    },
    "docx2svg": {
        # A thin layer over the Rust core's layout and drawing (ooxml-core, built here by maturin).
        "uses": ["ooxml-common", "ooxml-core", FONTS, "docx2svg"],
        # On a pull request: the bindings, not the Rust core's other crates (its tests hold the
        # layer to the core's own answers; a push to main runs them against every crate).
        "pr_uses": ["ooxml-common", BINDINGS, "docx2svg"],
        "siblings": ["ooxml-common", FONTS, "ooxml-core"],
        "extras": "dev",
        "pytest": ["-n", "auto", "--durations=30"],
        # A pull request leaves out the tests marked long; main, nightly and manual runs
        # take them.
        "pr_pytest": ["-m", "not long"],
        # Parallel as on the GIL leg (serial, it was the slowest free-threaded leg).
        "ft_pytest": ["-n", "auto"],
        "mypy": True,
        "mypy_siblings": ["ooxml-common"],
        "fonts": True,
        # The committed fixture is regenerable and current.
        "fixture_check": True,
        # No Windows leg: ooxml-core's wheels are Linux only, and production runs Linux.
        "windows": False,
        "gil_imports": ["ooxml_core"],
    },
    "docx-agent": {
        # ooxml-core (the Rust core, built here by maturin) serves its checks of ranges.
        "uses": ["ooxml-common", "ooxml-edit", "docx2svg", "ooxml-core", FONTS, "docx-agent", ORACLE_TESTS],
        # The oracle's tests (ORACLE_TESTS), run after the suite on its first shard, GIL legs only.
        "also_tests": "crates/ooxml-oracle",
        "siblings": ["ooxml-common", "ooxml-edit", "docx2svg", FONTS, "ooxml-core"],
        "extras": "dev,png",
        # A test past 5 minutes dumps every thread's stack (a hang is named, not a timeout).
        "pytest": ["-n", "auto", "--durations=30", "-o", "faulthandler_timeout=300"],
        "ft_pytest": ["-n", "auto", "-o", "faulthandler_timeout=300", "-v"],
        # The suite takes about 18 minutes on one Linux runner: split into this many jobs
        # on Linux (SHARDS below).
        "shards": 4,
        # No Windows leg, nightly either: production runs Linux only, and docx-agent has no
        # code of its own for Windows (its nightly Windows failures were in its tests'
        # deadlines and locks, R4 #8).
        "windows": False,
        "compile": ["src", "tests", "tools"],
        "mypy": False,
        "fonts": True,
        "lxml7": True,
        "gil_imports": ["lxml.etree", "lxml.html", "ooxml_core"],
    },
    "pptx-agent": {
        # ooxml-core (the Rust core, built here by maturin) holds every deck; docx-agent (and
        # docx2svg) for tests/test_mixed.py, a toolbox of decks and Word documents.
        "uses": ["ooxml-common", "ooxml-core", FONTS, "ooxml-edit", "docx2svg", "docx-agent", "pptx-agent"],
        # On a pull request: the bindings and the font bundle its slides are drawn with, not the
        # Rust core's other crates (main runs those).
        "pr_uses": ["ooxml-common", BINDINGS, FONTS, "ooxml-edit", "pptx-agent"],
        "siblings": ["ooxml-common", FONTS, "ooxml-core", "ooxml-edit", "docx2svg", "docx-agent"],
        "extras": "dev",
        "pytest": [],
        "ft_pytest": [],
        "mypy": False,
        # No Windows leg: ooxml-core's wheels are Linux only, and production runs Linux.
        "windows": False,
        "gil_imports": ["ooxml_core"],
    },
    "xlsx-agent": {
        # HOST_GOLDENS: its suite replays the host goldens' mixed streams (a workbook beside a
        # Word document, tests/test_host_goldens_mixed.py).
        "uses": ["ooxml-common", "ooxml-edit", "docx2svg", "ooxml-core", FONTS, "docx-agent", "xlsx-agent", HOST_GOLDENS],
        # On a pull request: its dependencies and the Python bindings of ooxml-core, not the
        # Rust core's other crates nor the test-only siblings (main runs those).
        "pr_uses": ["ooxml-common", "ooxml-edit", BINDINGS, "xlsx-agent", HOST_GOLDENS],
        # ooxml-core (the Rust core, built here by maturin) holds every workbook; test only:
        # docx-agent (and docx2svg) for tests/test_mixed.py, a toolbox of workbooks and Word
        # documents.
        "siblings": ["ooxml-common", "ooxml-edit", "docx2svg", FONTS, "ooxml-core", "docx-agent"],
        # arrow: pyarrow, so read_rows(form="arrow")'s tests run (they skip without it); its
        # 3.15t wheel leaves the GIL off.
        "extras": "test,arrow",
        # pytest-xdist for CI only: the suite builds ooxml-core and runs serially otherwise,
        # the slowest leg after docx-agent was split.
        "pip_extra": ["pytest-xdist>=3"],
        "pytest": ["-n", "auto"],
        "ft_pytest": ["-n", "auto"],
        "compile": ["src", "tests"],
        "mypy": True,
        "mypy_siblings": ["ooxml-edit"],
        # No Windows leg: ooxml-core's wheels are Linux only, and production runs Linux.
        "windows": False,
        "gil_imports": ["ooxml_core", "pyarrow"],
    },
}

IMPORT_NAMES = {name: name.replace("-", "_") for name in PACKAGES}

#: The distributions with extension modules that a leg may install, and their top-level
#: module.  A package's ``gil_imports`` (gil-check imports them) are exactly the modules of
#: those its leg installs -- its own dependencies, its extras' and its siblings' (pip
#: requirements in pyproject.toml); tools/test_ci.py derives that set from the pyproject
#: files and compares, so a dependency dropped or added updates the list or fails the plan
#: job.  The tools (ruff, mypy, pytest) are not the packages' modules and are not listed.  A
#: new extension dependency goes here.
EXTENSION_DISTRIBUTIONS = {
    "fonttools": "fontTools", "lxml": "lxml", "ooxml-core": "ooxml_core", "pyarrow": "pyarrow",
    "resvg-py": "resvg_py",
}

#: A change to one of these runs every job of the test workflows: those workflows and this
#: script.  The other files under .github/ and tools/ (gates, release, the release tools) run
#: none of them: ci.yml's plan job runs tools/'s unit tests on every pull request.
RUN_ALL_PREFIXES = tuple(f".github/workflows/{name}.yml" for name in
                         ("ci", "python-tests", "freethreading", "rust", "rust-wheels")) + (
                     ".github/actions/", "tools/ci.py", "tools/ci_durations.json")

#: A package's notes (changelog.NOTES), which no test reads: a change to them, or to its
#: changelog fragments (python/<package>/changes/, tools/changelog.py), selects the package's
#: build job (build-check compares CHANGELOG.md and the fragments with the version), not its
#: suite nor rust.yml's jobs.  What the Python module ooxml-core is built from
#: (changelog.module_input: the workspace's files, RUST_WORKSPACE, and every crate but
#: NOT_MODULE_CRATES, which tools/test_ci.py checks against Cargo.toml) is tools/changelog.py's,
#: which holds a change to it to a fragment.  BINDING_PREFIXES: the module's Python bindings.
BINDING_PREFIXES = ("python/ooxml-core/", "crates/python/", "crates/ooxml-python-session/")

#: rust.yml's `rust` job (fmt, clippy, cargo test) runs on a change to the workspace or to the
#: packages whose files the crates' tests read or the differential tests compare with
#: (RUST_REFERENCE).  The lints, the dependency policy, the fuzz targets and xtask's code
#: generation run rust.yml only.
RUST_PREFIXES = RUST_WORKSPACE + ("crates/", "python/ooxml-core/", FONTS_PREFIX, "rustfmt.toml", "clippy.toml", "deny.toml",
                                  "DEPENDENCIES.md", "fuzz/", "xtask/", TABLES_PREFIX)
RUST_REFERENCE = ("ooxml-common", "ooxml-edit", "docx2svg", "docx-agent")


def _units(path: str) -> set[str]:
    """The packages and units (MODULE, BINDINGS) a change to ``path`` changes."""
    units: set[str] = set()
    if module_input(path):
        units.add(MODULE)
        if path.startswith(BINDING_PREFIXES + RUST_WORKSPACE):
            units.add(BINDINGS)
        units.update(name for name, crates in FACADE_CRATES.items() if path.startswith(_crates(crates)))
    if path.startswith(ORACLE_TEST_PREFIXES):
        units.add(ORACLE_TESTS)
    if path.startswith(HOST_GOLDENS_PREFIXES):
        units.add(HOST_GOLDENS)
    if path.startswith(EXCEL_ORACLE_PREFIXES):
        units.add("xlsx-agent")
    if path.startswith(TABLE_TEST_PREFIXES):
        units.add(TABLE_TESTS)
    if path.startswith(FONTS_PREFIX) and not is_notes(path):
        units.add(FONTS)
    parts = path.split("/")
    if len(parts) > 2 and parts[0] == "python" and parts[1] in PACKAGES and not is_notes(path):
        units.add(parts[1])
    return units


def rust_affected(changed: list[str]) -> bool:
    for path in changed:
        if path.startswith(RUN_ALL_PREFIXES + RUST_PREFIXES):
            return True
        if _units(path) & set(RUST_REFERENCE):
            return True
    return False


def rust_module_affected(changed: list[str]) -> bool:
    """rust.yml's `differential` and `rust-check`: the module, the packages they compare with
    or make their documents with (RUST_REFERENCE), or their own tests changed."""
    return any(path.startswith(RUN_ALL_PREFIXES + ("python/ooxml-core/tests/",))
               or _units(path) & {MODULE, *RUST_REFERENCE} for path in changed)


def wheels_affected(changed: list[str]) -> bool:
    """rust-wheels.yml: the bindings (the stable ABI, the free-threaded build), the workspace's
    and the module's crates' manifests and build scripts (a native dependency, manylinux);
    the crates' other code is built by `rust`, `differential` and `rust-check` already."""
    return any(path.startswith(RUN_ALL_PREFIXES) or BINDINGS in _units(path)
               or (module_input(path) and path.endswith(("/Cargo.toml", "/build.rs"))) for path in changed)


def _crates(names: tuple[str, ...]) -> tuple[str, ...]:
    return tuple(f"crates/{name}/" for name in names)


@functools.cache
def crate_folders(manifest: str) -> tuple[str, ...]:
    """The folders (from the root, ending in "/") whose changes can change what ``manifest``
    (a Cargo.toml, from the root) builds: its own and its path dependencies', transitively.
    Every crate's dependencies and build-dependencies count (target-specific ones too), and
    the manifest's own dev-dependencies (its tests and examples); a `workspace = true`
    dependency's path is the root Cargo.toml's.  Read from the manifests themselves, so the
    lists cannot drift from them; tomllib, so Python 3.11+ (`plan`, which runs on the newest)."""
    import tomllib

    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["dependencies"]
    start = (ROOT / manifest).parent.resolve()
    found: set[str] = set()
    todo = [start]
    while todo:
        folder = todo.pop()
        prefix = folder.relative_to(ROOT).as_posix() + "/"
        if prefix in found:
            continue
        found.add(prefix)
        data = tomllib.loads((folder / "Cargo.toml").read_text())
        tables = ("dependencies", "build-dependencies") + (("dev-dependencies",) if folder == start else ())
        for section in (data, *data.get("target", {}).values()):
            for table in tables:
                for name, spec in section.get(table, {}).items():
                    base = folder
                    if isinstance(spec, dict) and spec.get("workspace"):
                        spec, base = workspace.get(name), ROOT
                    if isinstance(spec, dict) and "path" in spec:
                        todo.append((base / spec["path"]).resolve())
    return tuple(sorted(found))


#: rust.yml's jobs that run on a pull request only when it changes their own paths (or
#: RUN_ALL_PREFIXES or RUST_WORKSPACE), and the events that run them.  A job's paths are its
#: "paths" and the crate_folders of its "manifest", the crate (or fuzz/) it builds.  rust.yml's other jobs
#: (fmt, clippy, tests, differential, wheels) follow `rust`, `rust_module` and `rust_wheels`.
#: - fuzz: fuzz/'s targets, 4 minutes each; nightly and manual runs only.  On a pull request
#:   that changes its paths the `rust` job checks that the targets still build (fuzz_check).
#: - loom: ooxml-store's commit path, model-checked.
#: - oracles: tools/rust_oracles.py -- the XML writer and the package save against ooxml-edit 0.1's
#:   Python, installed from the commit it names (REFERENCE).
#: - presets: ooxml-drawingml's preset table against the measured tables' PRESETS (TABLES_PREFIX)
#:   (crates/ooxml-drawingml/data/generate.py --check).
#: - deny: advisories.yml (cargo-deny over both locks, pip-audit) when a Cargo file, a
#:   pyproject.toml, the dependency policy or the check itself changes.
#: - data: ooxml-data's benchmark on a made-up 1M x 12 store and its import, its limits failing a regression.
#: - sheets: ooxml-session-sheets' benchmark of repeated table appends (a made-up 100k x 8 in 5,000-cell
#:   calls: time, CPU per append near 10k and 100k rows, resident memory per row, peak), its limits failing a
#:   regression.
#: - stream: the streamed Markdown read's memory and time on a made-up document of 20 and 200 MB
#:   (ooxml-word-model's stream_bench, Rust and docx_agent.convert), its bounds failing a regression;
#:   nightly and manual runs only.
#: - aarch64: the workspace's tests on Linux aarch64: nightly and manual runs, and a pull request
#:   that changes the crates that decode and draw pictures; no push to main.
FULL_EVENTS = ("push", "schedule", "workflow_dispatch")
PR_EVENTS = ("pull_request", *FULL_EVENTS)
NIGHTLY_EVENTS = ("schedule", "workflow_dispatch")
RUST_JOBS: dict[str, dict] = {
    "fuzz": {"paths": (), "manifest": "fuzz/Cargo.toml", "events": NIGHTLY_EVENTS},
    "loom": {"paths": (), "manifest": "crates/ooxml-store/Cargo.toml", "events": PR_EVENTS},
    "oracles": {"paths": ("tools/rust_oracles.py",),
                "manifest": "crates/ooxml-opc/Cargo.toml", "events": PR_EVENTS},
    "presets": {"paths": (TABLES_PREFIX, "crates/ooxml-drawingml/data/"), "events": PR_EVENTS},
    "deny": {"paths": ("deny.toml", "DEPENDENCIES.md", ".github/workflows/advisories.yml",
                       "tools/audit_requirements.py"), "suffixes": ("Cargo.toml", "Cargo.lock", "pyproject.toml"),
             "events": PR_EVENTS},
    "data": {"paths": (), "manifest": "crates/ooxml-data/Cargo.toml", "events": PR_EVENTS},
    "sheets": {"paths": (), "manifest": "crates/ooxml-session-sheets/Cargo.toml", "events": PR_EVENTS},
    "stream": {"paths": (), "manifest": "crates/ooxml-word-model/Cargo.toml", "events": NIGHTLY_EVENTS},
    "aarch64": {"paths": ("crates/ooxml-raster/", "crates/ooxml-prepare/", "crates/ooxml-render/"),
                "events": ("pull_request", *NIGHTLY_EVENTS)},
}


def _job_paths_changed(job: str, changed: list[str] | None) -> bool:
    spec = RUST_JOBS[job]
    if changed is None:
        return True
    paths = spec["paths"] + (crate_folders(spec["manifest"]) if "manifest" in spec else ())
    for path in changed:
        if is_notes(path):
            continue
        if path.startswith(RUN_ALL_PREFIXES + RUST_WORKSPACE + paths):
            return True
        if path.endswith(spec.get("suffixes", ())):
            return True
    return False


def rust_job_runs(job: str, event: str, changed: list[str] | None) -> bool:
    """Whether rust.yml's ``job`` (RUST_JOBS) runs on ``event``, a pull request changing ``changed``."""
    if event not in RUST_JOBS[job]["events"]:
        return False
    return event != "pull_request" or _job_paths_changed(job, changed)


def affected(changed: list[str]) -> list[str]:
    """The packages whose tests a pull request changing ``changed`` (paths from the root)
    selects: those whose ``pr_uses`` (or ``uses``) a changed path changes."""
    if any(path.startswith(RUN_ALL_PREFIXES) for path in changed):
        return list(PACKAGES)
    touched = set().union(*map(_units, changed)) if changed else set()
    return [name for name, spec in PACKAGES.items() if touched & set(spec.get("pr_uses", spec["uses"]))]


def built(changed: list[str]) -> list[str]:
    """The packages whose build job a pull request runs: the tested ones, and those whose
    notes alone changed (build-check reads CHANGELOG.md); every one when the check itself
    (tools/changelog.py) changed."""
    if "tools/changelog.py" in changed:
        return list(PACKAGES)
    names = set(affected(changed))
    names |= {path.split("/")[1] for path in changed if is_notes(path) and path.split("/")[1] in PACKAGES}
    return [name for name in PACKAGES if name in names]


#: Which of a package's Pythons each OS runs, per event: "all" (PYTHONS), "newest",
#: "smoke" (the newest, for the packages marked windows_smoke only) or None (no legs).  Production runs CPython 3.15 on Linux and is
#: moving to 3.15t (the `ft` legs, Linux, every event); development and local test runs
#: happen on macOS, whose runners are few and shared by every run.  So a pull request and a
#: push to main run Linux on the newest Python, Windows only for the packages with code of
#: their own there (windows_smoke: a few minutes each), and no macOS; the nightly run and a
#: manual run (FULL_LEGS, also any event not named here) run every Python on Linux, so the
#: older ones requires-python still allows keep working, and the newest on Windows and
#: macOS for every package.
LEGS: dict[str, dict[str, str | None]] = {
    "pull_request": {"linux": "newest", "windows": "smoke", "macos": None},
    "push": {"linux": "newest", "windows": "smoke", "macos": None},
}
FULL_LEGS: dict[str, str | None] = {"linux": "all", "windows": "newest", "macos": "newest"}
RUNNERS = {"linux": "ubuntu-latest", "windows": "windows-latest", "macos": "macos-latest"}


def _select(name: str, versions: list[str], which: str | None, os_: str = "linux") -> list[str]:
    """The Pythons ``name`` runs on ``os_`` for ``which`` (LEGS); none on an OS the
    package opts out of (PACKAGES' ``"windows": False``)."""
    if which is None or PACKAGES[name].get(os_, True) is False:
        return []
    if which == "all":
        return versions
    if which == "newest":
        return versions[-1:]
    if which == "smoke":
        return versions[-1:] if PACKAGES[name].get("windows_smoke") else []
    raise ValueError(which)


#: The packages whose install builds the Rust core (ooxml-core, by maturin): their legs
#: carry `core`, and python-tests.yml restores the Rust build cache for them.
def _builds_core(name: str) -> bool:
    return "ooxml-core" in PACKAGES[name]["siblings"]


def _sharded(leg: dict[str, str | bool | int]) -> list[dict[str, str | bool | int]]:
    """``leg``, or one copy per shard (``shard``, ``shards``) for a package split on Linux."""
    count = PACKAGES[str(leg["package"])].get("shards", 1)
    if count == 1 or leg["os"] != RUNNERS["linux"]:
        return [leg]
    return [{**leg, "shard": k, "shards": count} for k in range(1, count + 1)]


def plan(event: str, changed: list[str] | None) -> dict[str, str]:
    every = event != "pull_request" or changed is None     # every package and every job
    # rust.yml's wheels: a push to main filters as a pull request does (release.yml builds them).
    wheels = event not in ("pull_request", "push") or changed is None or wheels_affected(changed)
    names = list(PACKAGES) if every else affected(changed)
    builds = list(PACKAGES) if every else built(changed)
    legs = LEGS.get(event, FULL_LEGS)
    matrices: dict[str, list[dict[str, str | bool | int]]] = {os_: [] for os_ in RUNNERS}
    for name in names:
        for os_, runner in RUNNERS.items():
            for v in _select(name, PYTHONS, legs[os_], os_):
                leg: dict[str, str | bool | int] = {"package": name, "os": runner, "python": v}
                if os_ == "linux" and v == PYTHONS[-1]:
                    # The coverage leg (PACKAGES' "coverage"): Linux, the newest Python,
                    # which every event runs.
                    leg["coverage"] = True
                if _builds_core(name):
                    leg["core"] = True
                matrices[os_].extend(_sharded(leg))
    ft = [{"package": n, "os": RUNNERS["linux"], "python": "3.15t", **({"core": True} if _builds_core(n) else {})}
          for n in names]
    out = {
        "packages": names,
        "any": bool(names),
        "rust": every or rust_affected(changed),
        # rust.yml's differential and rust-check; its wheels.
        "rust_module": every or rust_module_affected(changed),
        "rust_wheels": wheels,
        # rust.yml's path-filtered jobs (RUST_JOBS): rust_fuzz, rust_loom, ...
        **{f"rust_{job}": rust_job_runs(job, event, changed) for job in RUST_JOBS},
        # A pull request that changes the fuzz targets' paths: the `rust` job builds them.
        "rust_fuzz_check": event == "pull_request" and _job_paths_changed("fuzz", changed),
        **{os_: {"include": legs_} for os_, legs_ in matrices.items()},
        # The free-threaded legs (freethreading.yml): Linux only; a pull request runs them
        # only when it changes that workflow (its `paths`).
        "ft": {"include": [shard for leg in ft for shard in _sharded(leg)]},
        # Whether ci.yml's Windows and macOS calls run at all: an empty matrix is an error
        # in Actions.
        "any_windows": bool(matrices["windows"]),
        "any_macos": bool(matrices["macos"]),
        "any_build": bool(builds),
        "build": {"include": [{"package": n} for n in builds]},
    }
    return {k: json.dumps(v) if not isinstance(v, bool) else str(v).lower() for k, v in out.items()}


def changelog_refusal(event: str, changed: list[str] | None, head_ref: str | None) -> str | None:
    """Why a pull request may not change ``changed``, or None (tools/changelog.py): only a
    release branch (RELEASE_BRANCH) writes a package's CHANGELOG.md, and any other pull
    request that changes what a package ships adds a fragment for it,
    python/<package>/changes/<topic>.<kind>.md, or a marker <topic>.none.md saying why no
    release is needed (missing_fragments); a retired package it touches holds removed
    fragments only, each saying what to use instead (changelog.problems)."""
    if event != "pull_request" or changed is None or changelog.is_release_branch(head_ref):
        return None
    reasons = []
    edited = changelog.direct_edits(changed, ROOT)
    if edited:
        reasons.append(f"{', '.join(edited)}: CHANGELOG.md is written at release time only (tools/changelog.py). "
                       f"Put the entry in python/<package>/{changelog.CHANGES}/<topic>.<kind>.md instead, "
                       f"kind one of {', '.join(changelog.KINDS)}.")
    missing = changelog.missing_fragments(changed, ROOT)
    if missing:
        reasons.append(f"{', '.join(missing)}: this pull request changes what the package ships but adds no "
                       f"fragment. Add python/<package>/{changelog.CHANGES}/<topic>.<kind>.md saying what changed "
                       f"(kind one of {', '.join(changelog.KINDS)}), or <topic>.{changelog.NONE}.md saying why no "
                       f"release is needed (tools/changelog.py).")
    touched = {parts[1] for parts in (path.split("/") for path in changed) if parts[0] == "python" and len(parts) > 2}
    for name in sorted(touched):
        if changelog.retired(PY / name):
            reasons += [f"python/{name} (retired): {problem}" for problem in changelog.problems(PY / name)]
    return "\n".join(reasons) or None


def _pip(*args: str) -> None:
    cmd = [sys.executable, "-m", "pip", "install", *args]
    print("+", " ".join(cmd), flush=True)
    subprocess.run(cmd, check=True)


def _req(path: str) -> str:
    """A pip requirement for ``path`` (under python/, maybe with [extras])."""
    base, _, extras = path.partition("[")
    return str(PY / base) + (f"[{extras}" if extras else "")


def install(name: str, free_threading: bool) -> None:
    spec = PACKAGES[name]
    _pip("--upgrade", "pip")
    if free_threading and spec.get("lxml7"):
        # lxml 6 turns the GIL back on when imported on 3.15t; lxml 7 (a pre-release for
        # now) does not, so it goes in first and the other installs find it there.
        _pip("--pre", "lxml>=7.0.0b1")
    args = [_req(s) for s in spec["siblings"]]
    args += ["-e", _req(f"{name}[{spec['extras']}]")]
    args += spec.get("pip_extra", [])
    # One resolve over all of them: every sibling requirement is met from this checkout.
    _pip(*args)


def test(name: str, event: str, free_threading: bool, coverage: bool = False,
         shard: tuple[int, int] | None = None, junit: Path | None = None) -> int:
    spec = PACKAGES[name]
    cwd = PY / name
    first = shard is None or shard[0] == 1      # the whole-package checks: once per suite
    if "compile" in spec and not free_threading and first:
        # A docstring's invalid escape is a SyntaxWarning, printed once and easy to miss.
        subprocess.run(
            [sys.executable, "-W", "error::SyntaxWarning", "-W", "error::DeprecationWarning",
             "-m", "compileall", "-q", "-f", *spec["compile"]],
            cwd=cwd, check=True,
        )
    if free_threading:
        args = ["-W", "error::RuntimeWarning", "-m", "pytest", "-q", "-W", "error::RuntimeWarning"]
        if spec.get("lxml7"):
            args += ["-W", "error::pytest.PytestUnraisableExceptionWarning"]
        args += spec.get("ft_pytest", [])
    else:
        args = ["-m", "pytest", "-q", *spec["pytest"]]
        if event == "pull_request":
            args += spec.get("pr_pytest", [])
    if junit is not None:
        # xunit1: each test case carries its file, which `durations` sums by.
        args += [f"--junitxml={junit.resolve()}", "-o", "junit_family=xunit1"]
    if shard is not None:
        args += shard_files(name, *shard, free_threading=free_threading)
    env = dict(os.environ)
    if free_threading:
        env["PYTHON_GIL"] = "0"
    if coverage and spec.get("coverage"):
        _pip("coverage>=7.6")
        env["COVERAGE_CORE"] = "sysmon"
        args = ["-m", "coverage", "run", *args]
    cmd = [sys.executable, *args]
    print("+ (in python/%s)" % name, " ".join(cmd), flush=True)
    code = subprocess.run(cmd, cwd=cwd, env=env).returncode
    if code:
        return code
    if coverage and spec.get("coverage"):
        code = subprocess.run([sys.executable, "-m", "coverage", "report", f"--fail-under={spec['coverage']}",
                               "--sort=cover"], cwd=cwd).returncode
    if not code and spec.get("fixture_check") and not free_threading and first:
        code = fixture_check(cwd)
    if not code and spec.get("also_tests") and not free_threading and first:
        code = also_test(ROOT / spec["also_tests"], spec["pytest"])
    return code


def also_test(folder: Path, pytest_args: list[str]) -> int:
    """The suite of ``folder`` (its own pytest.ini), in this environment: a package's
    ``also_tests``."""
    cmd = [sys.executable, "-m", "pytest", "-q", *(a for a in pytest_args if not a.startswith("--durations"))]
    print(f"+ (in {folder.relative_to(ROOT)})", " ".join(cmd), flush=True)
    return subprocess.run(cmd, cwd=folder).returncode


#: Each sharded package's recorded time per test file, in seconds summed over its tests,
#: on the GIL legs ("gil") and the free-threaded ones ("free-threaded"), split each on its
#: own (some files run only there: tests/test_block_edits_ft.py); `durations` writes them
#: from a run's JUnit reports.  A file not in it counts as the
#: median of those that are, so a new test file lands somewhere sensible until the next
#: refresh; a stale entry only makes the split less even, never drops a test.
DURATIONS = ROOT / "tools" / "ci_durations.json"


def test_files(name: str) -> list[str]:
    """The package's test files, relative to its folder: what pytest collects from tests/."""
    folder = PY / name
    return sorted(p.relative_to(folder).as_posix() for p in (folder / "tests").rglob("test_*.py"))


def _kind(free_threading: bool) -> str:
    return "free-threaded" if free_threading else "gil"


def _durations(name: str, free_threading: bool) -> dict[str, float]:
    if not DURATIONS.is_file():
        return {}
    return json.loads(DURATIONS.read_text(encoding="utf-8")).get(name, {}).get(_kind(free_threading), {})


def split(files: list[str], durations: dict[str, float], count: int) -> list[list[str]]:
    """``files`` in ``count`` shards of about equal recorded time: the longest file first,
    each to the shard with the least time so far (the lowest-numbered on a tie).  The
    same inputs give the same split on every runner."""
    known = sorted(durations.values())
    default = known[len(known) // 2] if known else 1.0
    weight = {f: durations.get(f, default) for f in files}
    shards: list[list[str]] = [[] for _ in range(count)]
    totals = [0.0] * count
    for f in sorted(files, key=lambda f: (-weight[f], f)):
        k = min(range(count), key=lambda i: (totals[i], i))
        shards[k].append(f)
        totals[k] += weight[f]
    return [sorted(s) for s in shards]


def shard_files(name: str, index: int, count: int, free_threading: bool = False) -> list[str]:
    """The test files shard ``index`` (from 1) of ``count`` runs."""
    if not 1 <= index <= count:
        raise ValueError(f"shard {index} of {count}")
    return split(test_files(name), _durations(name, free_threading), count)[index - 1]


def durations_from_junit(reports: list[Path]) -> dict[str, float]:
    """Seconds per test file, summed over the test cases of JUnit (xunit1) reports."""
    import xml.etree.ElementTree as ET

    out: dict[str, float] = {}
    for report in reports:
        for case in ET.parse(report).getroot().iter("testcase"):
            f = case.get("file")
            if f:
                out[f] = out.get(f, 0.0) + float(case.get("time") or 0.0)
    return {f: round(t, 1) for f, t in sorted(out.items())}


def write_durations(name: str, reports: list[Path], free_threading: bool = False) -> dict[str, float]:
    found = durations_from_junit(reports)
    data = json.loads(DURATIONS.read_text(encoding="utf-8")) if DURATIONS.is_file() else {}
    data.setdefault(name, {})[_kind(free_threading)] = found
    DURATIONS.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    return found


def _shard_arg(text: str) -> tuple[int, int]:
    index, _, count = text.partition("/")
    return int(index), int(count)


def fixture_check(cwd: Path) -> int:
    """docx2svg: tools/make_layout_sweep.py regenerates tests/fixtures/ to the committed bytes.

    The archive's bytes are deflate's; CPython 3.14+ on Windows deflates with zlib-ng, whose
    bytes differ from zlib's for the same parts, so there the .docx files are left out of the
    diff and tests/test_parse.py's part-by-part comparison is the check.
    """
    import zlib

    subprocess.run([sys.executable, "tools/make_layout_sweep.py"], cwd=cwd, check=True)
    pathspec = ["tests/fixtures/"]
    if hasattr(zlib, "ZLIBNG_VERSION"):
        print("deflate is zlib-ng: tests/fixtures/*.docx compared part by part (tests/test_parse.py)")
        pathspec.append(":(exclude)tests/fixtures/*.docx")
    code = subprocess.run(["git", "diff", "--exit-code", "--", *pathspec], cwd=cwd).returncode
    if code:
        print("tests/fixtures/ is stale: rerun tools/make_layout_sweep.py")
    return code


def gil_check(name: str) -> int:
    spec = PACKAGES[name]
    code = f"""
import importlib, pkgutil, sys
assert hasattr(sys, "_is_gil_enabled"), "not a free-threaded build"
import {IMPORT_NAMES[name]} as package
for module in pkgutil.walk_packages(package.__path__, package.__name__ + "."):
    if not module.name.endswith("__main__"):
        importlib.import_module(module.name)
import {", ".join(spec["gil_imports"])}  # the extension modules its leg installs
if {bool(spec.get('lxml7'))}:
    import lxml.etree
    assert lxml.etree.LXML_VERSION >= (7,), lxml.etree.LXML_VERSION
print(sys.version)
sys.exit("the GIL is enabled" if sys._is_gil_enabled() else 0)
"""
    return subprocess.run([sys.executable, "-W", "error::RuntimeWarning", "-c", code]).returncode


def lint_pins(name: str) -> list[str]:
    """The linters (ruff, mypy) at the versions the package's dev extra pins."""
    import tomllib  # Python 3.11+: the build job runs 3.12

    project = tomllib.loads((PY / name / "pyproject.toml").read_text(encoding="utf-8"))["project"]
    return [r for r in project["optional-dependencies"]["dev"] if r.startswith(("ruff==", "mypy=="))]


def build_check(name: str) -> None:
    spec = PACKAGES[name]
    cwd = PY / name
    subprocess.run([sys.executable, str(ROOT / "tools" / "changelog.py"), "check", name], check=True)
    _pip(*lint_pins(name))
    subprocess.run(["ruff", "check", "."], cwd=cwd, check=True)
    if spec["mypy"]:
        siblings = spec.get("mypy_siblings", [])
        if siblings:
            # Their sources for the type check only: never their dependencies (ooxml-edit's
            # ooxml-core would be built here).
            _pip("--no-deps", *[_req(s) for s in siblings])
        subprocess.run(["mypy"], cwd=cwd, check=True)
    also = ROOT / spec["also_tests"] if spec.get("also_tests") else None
    if also and (also / "ruff.toml").is_file():
        subprocess.run(["ruff", "check", "."], cwd=also, check=True)
        subprocess.run(["mypy"], cwd=also, check=True)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("plan")
    p.add_argument("--event", default=os.environ.get("GITHUB_EVENT_NAME", "pull_request"))
    p.add_argument("--changed", action="append",
                   help="a changed path (repeat); default on a pull request and a push: git diff HEAD^1 HEAD")
    p.add_argument("--head-ref", default=os.environ.get("GITHUB_HEAD_REF"),
                   help="a pull request's branch (default $GITHUB_HEAD_REF): only a release branch writes CHANGELOG.md")
    a = sub.add_parser("affected")
    a.add_argument("files", nargs="+")
    sh = sub.add_parser("shard")
    sh.add_argument("package", choices=list(PACKAGES))
    sh.add_argument("shard", type=_shard_arg, help="K/N")
    sh.add_argument("--free-threading", action="store_true")
    du = sub.add_parser("durations")
    du.add_argument("package", choices=list(PACKAGES))
    du.add_argument("--free-threading", action="store_true", help="the reports are of the free-threaded legs")
    du.add_argument("reports", nargs="+", type=Path)
    for command in ("install", "test", "gil-check", "build-check"):
        s = sub.add_parser(command)
        s.add_argument("package", choices=list(PACKAGES))
        if command in ("install", "test"):
            s.add_argument("--free-threading", action="store_true")
        if command == "test":
            s.add_argument("--event", default=os.environ.get("GITHUB_EVENT_NAME", "push"))
            s.add_argument("--coverage", action="store_true", help="the coverage leg, where the package has one")
            s.add_argument("--shard", type=_shard_arg, help="K/N: only shard K of N's test files")
            s.add_argument("--junit", type=Path, help="write a JUnit (xunit1) report here")
    args = parser.parse_args(argv)

    if args.command == "affected":
        print("\n".join(affected(args.files)))
        return 0
    if args.command == "plan":
        changed = args.changed
        if changed is None and args.event in ("pull_request", "push"):
            # A pull request's checkout is its merge commit, and a push to main is a pull
            # request's merge (main takes merges only): the first parent is the base.
            diff = subprocess.run(["git", "diff", "--name-only", "HEAD^1", "HEAD"], cwd=ROOT,
                                  capture_output=True, text=True, check=True)
            changed = [line for line in diff.stdout.splitlines() if line]
            print(f"{len(changed)} changed files", file=sys.stderr)
        refused = changelog_refusal(args.event, changed, args.head_ref)
        if refused:
            print(refused, file=sys.stderr)
            return 1
        result = plan(args.event, changed)
        target = os.environ.get("GITHUB_OUTPUT")
        if target:
            with open(target, "a", encoding="utf-8") as fh:
                for k, v in result.items():
                    fh.write(f"{k}={v}\n")
        for k, v in result.items():
            print(f"{k}={v}")
        return 0
    if args.command == "install":
        install(args.package, args.free_threading)
        return 0
    if args.command == "test":
        return test(args.package, args.event, args.free_threading, args.coverage, args.shard, args.junit)
    if args.command == "shard":
        print("\n".join(shard_files(args.package, *args.shard, free_threading=args.free_threading)))
        return 0
    if args.command == "durations":
        found = write_durations(args.package, args.reports, args.free_threading)
        print(f"{len(found)} files, {sum(found.values()):.0f} s", file=sys.stderr)
        return 0
    if args.command == "gil-check":
        return gil_check(args.package)
    if args.command == "build-check":
        build_check(args.package)
        return 0
    return 2


if __name__ == "__main__":
    sys.exit(main())
