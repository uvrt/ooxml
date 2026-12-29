"""Frozen streams (Phase 4 F0): every tool call pptx-agent's and xlsx-agent's own tests make,
recorded from the frozen reference (frozen_reference.py) as the Rust ports' oracle.

**What is recorded.**  The host goldens' recorder (host_goldens.Recorder) watches the reference's
Toolbox while a package's suite runs (``record``; the pytest plugin is tests/frozen_recorder.py): each
session a test makes is a *case* of open, blob, call, undo, save... events with every answer
normalised as the host goldens normalise one (host_goldens.py's notes), a session whose calls
overlapped a concurrent case (a multi-writer seed: a serial replay in commit order must give its
changes and final state).  On top of that, each call carries ``before``: every document the
session held when it began, as the package it was then (``{doc: {"package", "version", "kind",
"name", "state"}}``), so a replay can take up a case at any call -- after a call its side refused
(*waiting*), say -- from the state the reference started that call from.  A package is kept by
its parts (``states/``: ``parts/<sha256>.gz``, each part's bytes once, and ``packages/<id>.json``,
a package's ``[[part, sha256], ...]`` in its zip order, ``id`` the sha256 of that list), so the
thousands of states of a suite cost about the parts they change.

The streams are ``frozen/<package>/streams/tests/<test file>.jsonl``, the inputs the tests gave
``.../streams/inputs/`` (or the repository file with those bytes), the cases not recorded
``.../streams/skipped.json`` (with why: a toolbox of the test's own tools, say).  The calls that
read values from a source (a made-up grid's ``t:``, a dataset) are frozen by the R138 freezer too
(freeze_values.py; ``record --values``): ``frozen/<package>/values/values.jsonl``.

**Pinned.**  Everything a run would otherwise take from the machine: the faces (Office's and the
system's off, ``PPTX2SVG_OFFICE_FONTS=0``; the pptx2svg-fonts bundle and the metric tables
only), the time zone (UTC), the clock of a session made without one (host_goldens.FIXED_CLOCK).
A recording on this Mac replays the same on a Linux runner.

**The replay report** (``replay``): each case replayed by the packages of the environment it runs
in (:func:`head_case`) -- the checkout's, on the Rust host, for a package Phase 4 has moved there
(pptx-agent since S2, xlsx-agent since S3); the reference itself for one still in Python (every
call *equal*).  An application's event the host refuses as not supported (an open of a workbook
while declared tables apply) is *waiting* too, and a document whose open waits is left out of the
state a later call is taken up from.  Each
event is *equal*, *known* (its differences all admitted by the package's ``known-differences.toml``,
the host goldens' format), *waiting* (the actual side refused it as not supported: a
``not_supported`` detail in its error) or *different*; the report counts them per stream and per
tool, and fails on a difference.  After a waiting answer the case's later calls are each taken
up from the state the reference began it from (``before``), and a refusal among them counts as
waiting too (``waiting_after``): what the refused call would have made -- a ref, a step to undo --
is not in that state.  (``known-differences.toml`` lives beside the
streams: ``frozen/<package>/streams/``.)

    python frozen_streams.py record pptx-agent <staging>     # in the reference's environment
    python frozen_streams.py bless pptx-agent <staging>
    python frozen_streams.py replay pptx-agent [--streams 'tests/test_x*'] [--json report.json]
    python frozen_streams.py definitions pptx-agent          # the tool definitions, per provider
"""

from __future__ import annotations

import argparse
import fnmatch
import gzip
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
import zipfile
from collections import Counter
from pathlib import Path
from typing import Any, Callable

sys.path.insert(0, str(Path(__file__).resolve().parent))

import host_goldens  # noqa: E402
import short_batches  # noqa: E402

ORACLE = host_goldens.ORACLE
FROZEN = ORACLE / "frozen"
#: The packages whose suites are recorded: their folder below ``python/`` and module.
PACKAGES = {"pptx-agent": "pptx_agent", "xlsx-agent": "xlsx_agent"}
#: The providers whose tool definitions are frozen (ooxml_edit.tools.adapters.PROVIDERS).
PROVIDERS = ("anthropic", "openai-responses", "openai-chat")
#: How a stream's answer is classed by the report.
CLASSES = ("equal", "known", "waiting", "different")
SOURCE = "{package} {version} (frozen reference at {sha})"


def root_of(package: str) -> Path:
    """``frozen/<package>``: ``streams/`` (the streams' root: ``tests/``, ``inputs/``,
    ``states/``, ``skipped.json``, ``known-differences.toml``), ``values/`` (the R138 freezer's
    ``values.jsonl`` and its ``inputs/``) and ``definitions/``."""
    if package not in PACKAGES:
        raise SystemExit(f"no frozen package {package!r}; one of {sorted(PACKAGES)}")
    return FROZEN / package


def streams_of(package: str) -> Path:
    """The root of ``package``'s frozen streams (host_goldens' ``host`` for them)."""
    return root_of(package) / "streams"


def values_root(package: str) -> Path:
    """The folder of ``package``'s frozen values: ``values.jsonl`` and the ``inputs/`` it names."""
    return root_of(package) / "values"


# -- pinned ------------------------------------------------------------------------------------


def pin_slide_faces() -> None:
    """The run's faces and time zone, whatever the machine (the module's notes, *Pinned*)."""
    os.environ["PPTX2SVG_OFFICE_FONTS"] = "0"
    os.environ.pop("OOXML_FONT_DIRS", None)
    os.environ["TZ"] = "UTC"
    if hasattr(time, "tzset"):
        time.tzset()


# -- the states --------------------------------------------------------------------------------


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


class StateStore:
    """Packages kept by their parts (the module's notes): ``parts/<sha256>.gz`` and
    ``packages/<id>.json`` below ``root``."""

    def __init__(self, root: Path) -> None:
        self.root = root
        self._known: set[str] = set()
        self._lock = threading.Lock()

    def _write(self, path: Path, data: bytes) -> None:
        if path.exists():
            return
        path.parent.mkdir(parents=True, exist_ok=True)
        partial = path.with_name(f".{path.name}.{os.getpid()}.{threading.get_ident()}")
        partial.write_bytes(data)
        os.replace(partial, path)

    def keep(self, data: bytes) -> str:
        """``data`` (a package) kept; its id."""
        with zipfile.ZipFile(io.BytesIO(data)) as package:
            listing = []
            for info in package.infolist():
                body = package.read(info)
                digest = _sha(body)
                listing.append([info.filename, digest])
                with self._lock:
                    fresh = digest not in self._known
                    self._known.add(digest)
                if fresh:
                    self._write(self.root / "parts" / f"{digest}.gz", gzip.compress(body, mtime=0))
        text = json.dumps(listing, separators=(",", ":")).encode()
        ident = _sha(text)
        self._write(self.root / "packages" / f"{ident}.json", text)
        return ident

    def listing(self, ident: str) -> list[list[str]]:
        return json.loads((self.root / "packages" / f"{ident}.json").read_bytes())

    def package(self, ident: str) -> bytes:
        """The package ``ident`` as a zip of its parts in their order (deflated)."""
        buffer = io.BytesIO()
        with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as out:
            for name, digest in self.listing(ident):
                body = gzip.decompress((self.root / "parts" / f"{digest}.gz").read_bytes())
                if _sha(body) != digest:
                    raise ValueError(f"part {digest[:12]} of package {ident[:12]} is not the part kept")
                out.writestr(name, body)
        return buffer.getvalue()

    def copy_into(self, other: "StateStore", idents: set[str]) -> None:
        """The packages ``idents`` this store holds and ``other`` does not, with their parts,
        copied into ``other`` (a recording of some streams holds only theirs)."""
        for ident in sorted(idents):
            if (other.root / "packages" / f"{ident}.json").exists() or \
                    not (self.root / "packages" / f"{ident}.json").exists():
                continue
            listing = self.listing(ident)
            other._write(other.root / "packages" / f"{ident}.json",
                         (self.root / "packages" / f"{ident}.json").read_bytes())
            for _name, digest in listing:
                other._write(other.root / "parts" / f"{digest}.gz",
                             (self.root / "parts" / f"{digest}.gz").read_bytes())

    def prune(self, idents: set[str]) -> int:
        """Every package but ``idents``, and every part none of them holds, removed; how many files."""
        parts = {digest for ident in idents for _name, digest in self.listing(ident)}
        gone = 0
        for folder, keep in (("packages", {f"{i}.json" for i in idents}), ("parts", {f"{d}.gz" for d in parts})):
            for path in sorted((self.root / folder).glob("*")) if (self.root / folder).is_dir() else ():
                if path.name not in keep:
                    path.unlink()
                    gone += 1
        return gone


def packages_of(lines: list[dict]) -> set[str]:
    """The packages a stream's ``before`` states name."""
    return {state["package"] for line in lines for state in (line.get("before") or {}).values()}


# -- the recorder ------------------------------------------------------------------------------


class FreezingRecorder(host_goldens.Recorder):
    """The host goldens' recorder, each call's event with the states it began from (``before``)."""

    def __init__(self, inputs: Path, test: Callable[[], str], store: StateStore) -> None:
        super().__init__(inputs, test)
        self.store = store

    def install(self) -> "FreezingRecorder":
        """The recorder's hooks, and each library's format maker (host_goldens.FORMAT_MAKERS)
        watched: a format it makes is remembered with its settings (a toolbox holding one is
        then its kit with those settings, not the application's own format)."""
        import importlib

        super().install()
        host_goldens.FOLDERS["keep"] = lambda data, name: host_goldens.keep_input(data, name, self.inputs)
        self._undo.append(lambda: host_goldens.FOLDERS.__setitem__("keep", None))
        self._keep_datasets_hook()
        for module_name, name in host_goldens.FORMAT_MAKERS.values():
            try:
                module = importlib.import_module(module_name)
            except ImportError:
                continue
            maker = getattr(module, name)

            def remembering(*args, maker=maker, **settings):
                fmt = maker(*args, **settings)
                if not args:
                    try:
                        held = dict(settings)
                        if held.get("assets") is not None:
                            held["assets"] = host_goldens.held_catalogue(held["assets"])
                        host_goldens.remember_format(fmt, held)
                    except host_goldens.NotJson:
                        pass                    # settings a stream cannot hold: the format stays unknown
                return fmt

            setattr(module, name, remembering)
            self._undo.append(lambda module=module, name=name, maker=maker: setattr(module, name, maker))
        return self

    def _keep_datasets_hook(self) -> None:
        """``Session.keep_datasets`` recorded as an event (``keep_datasets``: the datasets as
        host_goldens.held_dataset holds them), not a reason to leave the case out."""
        from ooxml_edit.tools import session as session_module

        recorder = self
        tainting = session_module.Session.keep_datasets      # the recorder's own wrapper

        def keep_datasets(session, entries):
            entries = list(entries)
            case = recorder._case_of(session)
            if case is None or recorder._is_inside():
                return tainting(session, entries)
            event: dict = {"event": "keep_datasets"}
            try:
                event["datasets"] = [host_goldens.held_dataset(entry) for entry in entries]
            except host_goldens.NotJson as why:
                case.taint(f"datasets kept by the application: {why}")
            with recorder._active(case):
                out = tainting(session, entries)
            recorder._add(case, event)
            return out

        session_module.Session.keep_datasets = keep_datasets
        self._undo.append(lambda: setattr(session_module.Session, "keep_datasets", tainting))

    def _call_event(self, case: Any, box: Any, session: Any, roles: Any, context: Any) -> dict:
        event = super()._call_event(case, box, session, roles, context)
        base = session.session if type(session).__name__ == "SessionView" else session
        # the saves are the recorder's own, not the application's (no save event)
        self._inside.depth = getattr(self._inside, "depth", 0) + 1
        try:
            before = {}
            for doc in sorted(base.documents):
                saved = base.save(doc)
                before[doc] = {"package": self.store.keep(saved.data), "version": saved.version,
                               "kind": saved.kind, "name": saved.name, "state": host_goldens.plain(saved.state)}
            event["before"] = before
        except host_goldens.NotJson as why:
            case.taint(f"a document's state: {why}")
        except Exception as exc:  # noqa: BLE001 -- a case whose states cannot be read is not kept
            case.taint(f"a document's state: {type(exc).__name__}: {exc}")
        finally:
            self._inside.depth -= 1
        return event


def install(out: Path, test: Callable[[], str]) -> FreezingRecorder:
    """The recorder installed, writing inputs and states below ``out`` (a package's staging folder)."""
    pin_slide_faces()
    return FreezingRecorder(out / "inputs", test, StateStore(out / "states")).install()


def source(package: str) -> str:
    import importlib.metadata

    import frozen_reference

    sha = frozen_reference.check()
    return SOURCE.format(package=package, version=importlib.metadata.version(package), sha=sha)


# -- record and bless --------------------------------------------------------------------------


def record(package: str, out: Path, tests: list[str], workers: str, *, values: bool = False) -> int:
    """``package``'s suite at the frozen commit, run in this environment (the installed reference)
    with tests/frozen_recorder.py: its streams, inputs and states into ``out/<package>``.  With
    ``values``, with the R138 freezer instead (freeze_values.py, one process: its lines go to one
    file): each call reading values from a source into ``out/<package>.values.jsonl`` (beside the
    streams' folder, whose ``.jsonl`` files are all streams), the documents it names into
    ``out/<package>/inputs``."""
    import frozen_reference

    sha = frozen_reference.check()
    source_tree = out / "source"
    if not (source_tree / "python" / package / "tests").is_dir():
        # the frozen packages' folders whole (a suite reads its siblings' test support, its own
        # docs and examples), less their sources: the suite imports the installed reference
        source_tree.mkdir(parents=True, exist_ok=True)
        archive = subprocess.run(["git", "archive", sha, *[f"python/{name}" for name in frozen_reference.folders()]],
                                 cwd=host_goldens.ROOT, capture_output=True, check=True).stdout
        subprocess.run(["tar", "-x", "-C", str(source_tree)], input=archive, check=True)
        for name in frozen_reference.folders():
            shutil.rmtree(source_tree / "python" / name / "src", ignore_errors=True)
    suite = source_tree / "python" / package
    here = Path(__file__).resolve().parent
    staged = (out / package).resolve()
    staged.mkdir(parents=True, exist_ok=True)
    env = {**os.environ, "FROZEN_STREAMS_OUT": str(staged), "FROZEN_PACKAGE": package,
           "FROZEN_OUT": str(values_of(staged)), "FROZEN_INPUTS": str(staged / "inputs"),
           "PPTX2SVG_OFFICE_FONTS": "0", "TZ": "UTC",
           "PYTHONPATH": os.pathsep.join(filter(None, [str(here), str(here / "tests"), os.environ.get("PYTHONPATH")]))}
    env.pop("OOXML_FONT_DIRS", None)
    plugin = ["-p", "freeze_values", "-n", "0"] if values else \
        ["-p", "frozen_recorder", "-n", workers, "--dist", "loadfile"]
    if values:
        values_of(staged).unlink(missing_ok=True)
    command = [sys.executable, "-m", "pytest", "-q", *plugin, "-p", "no:cacheprovider",
               "--continue-on-collection-errors", *(tests or ["tests"])]
    print("+", " ".join(command), flush=True)
    return subprocess.run(command, cwd=suite, env=env, check=False).returncode


def bless(package: str, staged: Path, *, jobs: int = 1) -> int:
    """The recording ``staged/<package>`` made the frozen streams: each case kept where it replays
    to its recording twice (host_goldens.bless), and the states the kept cases name copied in."""
    target = streams_of(package)
    here = staged / package
    status = host_goldens.bless(here, target, jobs=jobs)
    if status:
        return status
    # the inputs a stream names below its lines' top level (an application's font folder in
    # its toolbox's settings, an asset catalogue's files): host_goldens.bless copies the top's
    for name in sorted(host_goldens.used_inputs(target)):
        source, kept_input = here / "inputs" / name, target / "inputs" / name
        if source.exists() and not kept_input.exists():
            shutil.copyfile(source, kept_input)
    kept = set()
    for path in host_goldens.streams(target).values():
        kept |= packages_of(host_goldens.read_stream(path))
    StateStore(here / "states").copy_into(StateStore(target / "states"), kept)
    gone = StateStore(target / "states").prune(kept)
    print(f"states: {len(kept)} package(s) kept" + (f", {gone} file(s) no stream names removed" if gone else ""))
    if values_of(here).is_file():
        bless_values(here, values_root(package))
    untooled(here)
    return 0


def untooled(staged: Path) -> dict[str, int]:
    """The recording's tests that made no tool call (the Python API's alone: nothing for the
    recorder), by test file; printed with the totals."""
    tests: dict[str, int] = {}
    for path in sorted((staged / "calls").glob("*.json")) if (staged / "calls").is_dir() else ():
        tests.update(json.loads(path.read_text(encoding="utf-8")))
    by_file = Counter(test.split("::")[0] for test, calls in tests.items() if calls <= 0)
    print(f"tests: {len(tests)} run, {len(tests) - sum(by_file.values())} with tool calls, "
          f"{sum(by_file.values())} without (the Python API alone)")
    for name, count in sorted(by_file.items(), key=lambda item: (-item[1], item[0])):
        print(f"  {count:4d}  {name}")
    return dict(by_file)


def values_of(staged: Path) -> Path:
    """Where a package's recording (``staged``, its streams' folder) keeps its frozen values."""
    return staged.with_name(f"{staged.name}.values.jsonl")


def _value_inputs(line: dict) -> list[dict]:
    """The inputs a frozen-values line names (its document, as opened, and the other documents)."""
    found = [line.get("document", {}).get("input"), (line.get("opened") or {}).get("input")]
    found += [other.get("input") for other in line.get("others") or ()]
    return [spec for spec in found if isinstance(spec, dict)]


def bless_values(staged: Path, target: Path) -> None:
    """The R138 freezer's lines (:func:`values_of` ``staged``, in test order) made
    ``target/values.jsonl``, with the inputs they name (``target/inputs``: what is there is
    replaced)."""
    lines = [json.loads(line) for line in values_of(staged).read_text(encoding="utf-8").splitlines()
             if line.strip()]
    shutil.rmtree(target / "inputs", ignore_errors=True)
    for line in lines:
        for spec in _value_inputs(line):
            if spec["path"].startswith("$HOST/"):
                name = Path(spec["path"]).name
                spec["path"] = f"$HOST/inputs/{name}"
                source, kept = staged / "inputs" / name, target / "inputs" / name
                if not kept.exists():
                    kept.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(source, kept)
    (target / "values.jsonl").write_text("".join(json.dumps(line, sort_keys=True, ensure_ascii=False) + "\n"
                                                 for line in lines), encoding="utf-8")
    skipped = sum(1 for line in lines if "skipped" in line)
    print(f"values: {len(lines)} call(s) frozen" + (f", {skipped} skipped (why in the line)" if skipped else ""))


# -- the coverage map --------------------------------------------------------------------------


def _called(tree: Any) -> set[str]:
    """The names a module calls: ``f(...)`` and ``x.f(...)``."""
    import ast

    found = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Call):
            func = node.func
            if isinstance(func, ast.Attribute):
                found.add(func.attr)
            elif isinstance(func, ast.Name):
                found.add(func.id)
    return found


def coverage(package: str, staged: Path) -> dict:
    """The coverage map of ``package``'s tests the recorder could not see (they call its Python
    API alone; a recording's ``calls/`` says which): for each such test file, the tools that
    expose what it tests, or none ("API only, goes with the Python API").

    Read from the code, not run: the library's public functions and methods the test file calls
    (its *API*), and for each tool the names its handler's module calls; a tool exposes a test
    file's behaviour when its module calls some of that API, weighed by how few tool modules
    call each name (a name every tool calls says little); a tool's names are those its handler
    calls and, through the functions of its own module it calls, those they call.  Names any
    Python value answers (``replace``, ``index``) and builtins are left out.  The tools within
    half the best weight are listed (six at most), each with the names that tie it to the file.
    A guide for the lane that records a file's streams, not a proof."""
    import ast
    import importlib
    import inspect

    from ooxml_edit.tools import Toolbox

    module = PACKAGES[package]
    library = importlib.import_module(module)
    tools_module = importlib.import_module(f"{module}.tools")
    source = Path(inspect.getsourcefile(library)).parent
    api = set()
    for file in source.rglob("*.py"):
        if "tools" in file.relative_to(source).parts:
            continue
        for node in ast.walk(ast.parse(file.read_text(encoding="utf-8"))):
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and not node.name.startswith("_"):
                api.add(node.name)
    import builtins

    # what any Python value answers (str.replace, list.index, set...) names nothing of the library's
    api -= {name for kind in (str, bytes, list, dict, set, tuple, int, float) for name in dir(kind)}
    api -= set(dir(builtins)) | {"open", "new", "save", "to_bytes", "read", "close", "undo", "redo"}
    box = Toolbox(tools_module.TOOLS, formats=[tools_module.FORMAT], groups=tools_module.GROUPS, workers=0)
    functions_of: dict[str, dict[str, Any]] = {}

    def reach(function: Any) -> set[str]:
        """The names ``function`` calls, and those the functions of its module it calls call."""
        function = inspect.unwrap(function)            # a handler is wrapped by the tool decorator
        file = inspect.getsourcefile(function)
        if file not in functions_of:
            tree = ast.parse(Path(file).read_text(encoding="utf-8"))
            functions_of[file] = {node.name: node for node in ast.walk(tree)
                                  if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))}
        local = functions_of[file]
        start = local.get(function.__name__)
        if start is None:
            return set()
        seen, todo, names = {start.name}, [start], set()
        while todo:
            called = _called(todo.pop())
            names |= called
            for name in called:
                if name in local and name not in seen:
                    seen.add(name)
                    todo.append(local[name])
        return names

    tool_calls = {tool.name: set().union(*(reach(h) for h in tool.handlers.values())) & api
                  for tool in box.tools.values()}
    spread = Counter(name for names in tool_calls.values() for name in names)
    tests: dict[str, int] = {}
    for path in sorted((staged / package / "calls").glob("*.json")):
        tests.update(json.loads(path.read_text(encoding="utf-8")))
    by_file: dict[str, list[int]] = {}
    for test, calls in tests.items():
        counts = by_file.setdefault(test.split("::")[0], [0, 0])
        counts[0 if calls <= 0 else 1] += 1
    suite = staged / "source" / "python" / package / "tests"
    files = {}
    for name, (without, with_calls) in sorted(by_file.items()):
        if not without:
            continue
        path = suite / f"{name}.py"
        used = _called(ast.parse(path.read_text(encoding="utf-8"))) & api if path.exists() else set()
        weights = {tool: sum(1 / spread[n] for n in used & names) for tool, names in tool_calls.items()}
        best = max(weights.values(), default=0)
        exposed = sorted((tool for tool, weight in weights.items() if weight and weight >= best / 2),
                         key=lambda tool: -weights[tool])[:6]
        files[name] = {"tests_without_tool_calls": without, "tests_with_tool_calls": with_calls,
                       "tools": [{"tool": tool, "through": sorted(used & tool_calls[tool], key=lambda n: spread[n])[:6]}
                                 for tool in exposed] or "API only, goes with the Python API"}
    exposed_files = [f for f in files.values() if isinstance(f["tools"], list)]
    return {"package": package, "method": coverage.__doc__.split("\n\n")[1].replace("\n    ", " ").strip(),
            "counts": {"test_files": len(files), "tests_without_tool_calls": sum(f["tests_without_tool_calls"]
                                                                               for f in files.values()),
                       "files_with_tools": len(exposed_files),
                       "tests_with_tools": sum(f["tests_without_tool_calls"] for f in exposed_files),
                       "files_api_only": len(files) - len(exposed_files),
                       "tests_api_only": sum(f["tests_without_tool_calls"] for f in files.values()
                                             if not isinstance(f["tools"], list))},
            "files": files}


# -- the replay report -------------------------------------------------------------------------


#: The application's events that read the documents (not a tool's answer).
APP_EVENTS = ("save", "final", "undo", "redo", "close")

#: The events that answer from the documents' state: after a waiting answer each is taken up from
#: the state the reference began it from (``before``).
TAKEN_UP = ("call", "calls", "change")


def head_case(lines: list[dict], root: Path, asked: Callable[[dict], dict] = lambda event: event) -> list[dict]:
    """A case's events as this checkout's packages answer them (Phase 4 S2: the Rust host):
    :func:`host_goldens.replay_event` event by event, until an answer is *waiting* (refused as not
    supported); from then on each call is taken up in a new session from the states the reference
    began it from (its ``before``: every document as the package it was, the blobs given before),
    so a refused call leaves no cascade of differences behind it.  ``asked`` is what is called for a
    recorded event."""
    host_goldens.pin_faces()
    host_goldens.FOLDERS["host"] = root
    lines = host_goldens.expected_of(lines)
    head, events = lines[0], lines[1:]
    store = StateStore(root / "states")
    replayed = [head]
    blobs: list[dict] = []
    diverged = False
    with host_goldens.make_toolbox(head["toolbox"]) as box:
        session = host_goldens.case_session(box, head)
        begun_at: dict[str, int] = {}
        for event in events:
            if diverged and event.get("event") in TAKEN_UP and event.get("before") is not None:
                session = _taken_up(box, head, event["before"], blobs, store, root)
                begun_at = {doc: state.get("version") or 0 for doc, state in event["before"].items()}
            out = host_goldens.replay_event(box, session, asked(event), head, root)
            if "arguments" in event:
                out["arguments"] = event["arguments"]
            _from_version(out, begun_at)
            if event.get("event") == "blob":
                blobs.append(event)
            diverged = diverged or any(waiting(answer) for _tool, answer, _prefix in _answers(out))
            replayed.append(out)
    return replayed


def _taken_up(box: Any, head: dict, before: dict, blobs: list[dict], store: StateStore, root: Path) -> Any:
    """A new session of ``box`` holding the documents ``before`` names, each the package it was
    (with its id, name, kind and state), and the blobs given so far."""
    session = host_goldens.case_session(box, head)
    for blob in blobs:
        session.add_blob(host_goldens.input_bytes(blob["input"], root), blob["name"], blob["mime"])
    for doc, state in sorted(before.items(), key=lambda item: (len(item[0]), item[0])):
        try:
            session.open(store.package(state["package"]), state["name"], kind=state["kind"], doc_id=doc,
                         state=state["state"])
        except Exception as exc:  # noqa: BLE001 -- a document whose open waits is left out
            # (an open refused as not supported -- a workbook while declared tables apply, until
            # E2 -- leaves the document out: the calls naming it are refused after a waiting
            # answer, waiting too)
            if not waiting({"ok": False, "error": exc.to_json() if hasattr(exc, "to_json") else None}):
                raise
    return session


def _from_version(event: dict, begun_at: dict[str, int]) -> None:
    """A taken-up call's answered ``version`` counted from the version its document had in the
    reference (``begun_at``, from ``before``): the new session holding the package it was starts
    counting at 0, and the count is the session's, not a part of the package."""
    result = event.get("result")
    doc = (event.get("arguments") or {}).get("doc")
    if event.get("event") in ("call", "change") and isinstance(result, dict) and doc in begun_at \
            and isinstance(result.get("version"), int) and not isinstance(result.get("version"), bool):
        result["version"] += begun_at[doc]


def waiting(result: Any) -> bool:
    """Whether ``result`` (a normalised answer) is the not-supported refusal: a failure whose
    error names ``not_supported`` (the Rust host's refusal detail, D1's shape), or a batch's
    answer one of whose ops is refused so."""
    if not isinstance(result, dict):
        return False
    ops = (result.get("data") or {}).get("ops") if isinstance(result.get("data"), dict) else None
    if isinstance(ops, list) and any(isinstance(op, dict) and waiting({"ok": False, "error": op.get("error")})
                                     for op in ops):
        return True
    if result.get("ok") is not False:
        return False

    def names(value: Any) -> bool:
        if isinstance(value, dict):
            return "not_supported" in value or any(names(v) for v in value.values())
        if isinstance(value, list):
            return any(names(v) for v in value)
        return False

    return names(result.get("error"))


def _answers(event: dict) -> list[tuple[str, Any, str]]:
    """``(tool, answer, path prefix)`` of each answer an event holds: one per call of a ``calls``
    event, the call's for a ``call`` or ``change``, the event's own for the application's events
    (``(open)``, ``(save)``...)."""
    kind = event.get("event")
    if kind in ("call", "change"):
        return [(event.get("tool") or "?", event.get("result"), "result")]
    if kind == "calls":
        tools = [call[0] for call in event.get("calls") or []]
        results = event.get("results") or []
        return [(tool, results[i] if i < len(results) else None, f"results[{i}]") for i, tool in enumerate(tools)]
    refused = event.get("refused")
    return [(f"({kind})", {"ok": False, "error": refused} if refused is not None else None, "")]


def _touches(difference: dict | None, kind: Any, prefix: str) -> bool:
    """Whether ``difference`` (one event's) is about the answer at ``prefix``: any of its paths for
    an event of one answer; for a ``calls`` event the paths below that call's result
    (``results[2]...``) and those of the event as a whole (its outputs, what it raised)."""
    if difference is None:
        return False
    if kind != "calls":
        return True
    return any(not path.startswith("results[") or path == prefix or path.startswith((prefix + ".", prefix + "["))
               for path in difference["paths"])


#: The fields of a call's answer that count the session's own history, not the call's: the
#: version it answers (0.1 never numbers a version twice, an undone one included) and the ids
#: of the shapes it made (0.1 never draws an id twice, an undone or refused call's included);
#: and the datasets the session holds (``describe``'s: a waiting call's would-be dataset, as
#: ``xlsx_derive``'s, is not there). A call taken up after a waiting answer runs in a new session holding the package as it was
#: (:func:`_taken_up`), which has neither history: where these alone differ it is *waiting*
#: (taken up), never equal; any other difference is a difference.
SESSION_NUMBERS = tuple(re.compile(pattern) for pattern in (
    r"result\.version",
    r"result\.created\[\d+\]",
    r"result\.app\.touched\[\d+\]\.(?:created|shapes)\[\d+\]",
    r"result\.data\.(?:more_)?datasets(?:\[\d+\].*)?",
))


def _session_numbers_only(difference: dict | None) -> bool:
    """Whether ``difference`` (one ``call`` event's) is in :data:`SESSION_NUMBERS` alone."""
    paths = (difference or {}).get("paths") or []
    return bool(paths) and all(any(p.fullmatch(path) for p in SESSION_NUMBERS) for path in paths)


def classify(expected: list[dict], replayed: list[dict], left: list[dict], found: list[dict]) -> list[dict]:
    """Each answer of a case's expected events classed (:data:`CLASSES`): ``{"at", "tool",
    "class"}``.  ``found`` are the differences (host_goldens.differences), ``left`` those no
    known difference admits (host_goldens.unlisted)."""
    by_at = {d["at"]: d for d in found}
    left_at = {d["at"]: d for d in left}
    have_at = {e.get("at"): e for e in replayed}
    out = []
    after = False           # a waiting answer came before, in this case
    for event in expected[1:]:
        at = event.get("at")
        have = have_at.get(at, {})
        mine = _answers(have) if have else []
        for index, (tool, _answer, prefix) in enumerate(_answers(event)):  # _answer: the reference's
            answer = mine[index][1] if index < len(mine) else None
            cascade = taken = False
            if waiting(answer):
                kind = "waiting"
                after = True
            elif after and (refused(answer, _answer) or event.get("event") in APP_EVENTS) \
                    and _touches(left_at.get(at), event.get("event"), prefix):
                # a refusal, or the application's own read of the documents (a save, the final
                # state), after a waiting answer: what the refused call would have made (a ref, a
                # step to undo, the parts it changed) is not in the state it is taken up from
                kind, cascade = "waiting", True
            elif after and event.get("event") == "call" and _session_numbers_only(left_at.get(at)):
                # taken up from the state the reference began it in, without the session's
                # history: only the numbers that history gives differ (SESSION_NUMBERS)
                kind, taken = "waiting", True
            elif _touches(left_at.get(at), event.get("event"), prefix):
                kind = "different"
            elif _touches(by_at.get(at), event.get("event"), prefix):
                kind = "known"
            else:
                kind = "equal"
            out.append({"at": at, "tool": tool, "class": kind, **({"after": True} if cascade else {}),
                        **({"taken_up": True} if taken else {})})
    return out


def _ops(result: Any) -> list | None:
    """A batch's answer's ``data.ops``, or None for any other answer."""
    data = result.get("data") if isinstance(result, dict) else None
    ops = data.get("ops") if isinstance(data, dict) else None
    return ops if isinstance(ops, list) else None


def refused(result: Any, expected: Any = None) -> bool:
    """Whether ``result`` (a normalised answer) is a refusal: a failure with an error; or a
    batch's answer with an op refused (the rest applied) where the reference's answer
    ``expected`` is a batch's that applied every op -- after a waiting call, that op misses
    what the waiting call would have made (a ref), as a refused call does."""
    if isinstance(result, dict) and result.get("ok") is False and isinstance(result.get("error"), dict):
        return True
    ops, want = _ops(result), _ops(expected)
    if ops is None or want is None or not (isinstance(expected, dict) and expected.get("ok") is True):
        return False
    return any(isinstance(op, dict) and isinstance(op.get("error"), dict) for op in ops) \
        and not any(isinstance(op, dict) and op.get("error") is not None for op in want)


def report(rows: dict[str, list[dict]]) -> dict:
    """The counts of classed answers (``{stream: [classify's rows]}``): per stream, per tool, all."""
    streams = {name: dict(Counter(row["class"] for row in found)) for name, found in sorted(rows.items())}
    tools: dict[str, Counter] = {}
    for found in rows.values():
        for row in found:
            tools.setdefault(row["tool"], Counter())[row["class"]] += 1
    total = Counter(row["class"] for found in rows.values() for row in found)
    after = sum(1 for found in rows.values() for row in found if row.get("after"))
    taken = sum(1 for found in rows.values() for row in found if row.get("taken_up"))
    return {"streams": streams, "tools": {tool: dict(tools[tool]) for tool in sorted(tools)},
            "total": {name: total.get(name, 0) for name in CLASSES}, "waiting_after": after,
            "waiting_taken_up": taken}


def table(found: dict, key: str) -> str:
    """``found[key]`` (report's ``streams`` or ``tools``) as a Markdown table."""
    lines = [f"| {key[:-1]} | " + " | ".join(CLASSES) + " |", "|---|" + "---:|" * len(CLASSES)]
    for name, counts in found[key].items():
        lines.append(f"| {name} | " + " | ".join(str(counts.get(c, 0)) for c in CLASSES) + " |")
    return "\n".join(lines)


def deck_case(lines: list[dict], root: Path) -> list[dict]:
    """:func:`head_case` of a case of pptx-agent's, its batches asked for the whole replies the
    recording has; then again as recorded, each short reply held to its whole one
    (:mod:`short_batches`) and every other event the same.

    Raises :class:`ValueError` where one is not."""
    whole = head_case(lines, root, short_batches.asked_whole)
    if not any(event.get("tool") == "batch" for event in lines):
        return whole
    for short, event in zip(head_case(lines, root), whole):
        unheld = ["the event"] if short != event else []
        if event.get("tool") == "batch" and "result" in event:
            unheld = short_batches.unheld(short["result"], event["result"])
        if unheld:
            raise ValueError(f"at {event.get('at')}, the short reply: {', '.join(unheld)}")
    return whole


ReplayCase = Callable[[list[dict], Path], list[dict]]


def replay(package: str, patterns: list[str], actual: ReplayCase | None = None) -> tuple[dict, list[dict]]:
    """Every frozen case of ``package`` (the streams ``patterns`` names, or all) replayed by
    ``actual`` (default: this environment's packages, case by case as :func:`head_case` takes a
    case up after a waiting answer, a deck's batches as :func:`deck_case` asks for them; in the
    reference's environment, the reference itself); the
    report and the differences no known difference admits."""
    target = streams_of(package)
    pin_slide_faces()
    actual = actual or (deck_case if package == "pptx-agent" else head_case)
    entries = host_goldens.known_entries(target / "known-differences.toml")
    rows: dict[str, list[dict]] = {}
    unexplained: list[dict] = []
    for name, path in host_goldens.streams(target).items():
        if patterns and not any(fnmatch.fnmatchcase(name, p) for p in patterns):
            continue
        for case, events in host_goldens.cases_of(host_goldens.read_stream(path)).items():
            expected = host_goldens.expected_of(events)
            try:
                replayed = actual(events, target)
            except Exception as exc:  # noqa: BLE001 -- a case the actual side cannot run differs throughout
                replayed = [expected[0]]
                unexplained.append({"stream": name, "case": case, "raised": f"{type(exc).__name__}: {exc}"})
            found = host_goldens.differences(expected, replayed)
            left, _used = host_goldens.unlisted(name, case, found, entries)
            classed = classify(expected, replayed, left, found)
            rows.setdefault(name, []).extend(classed)
            different = {row["at"] for row in classed if row["class"] == "different"}
            unexplained.extend({"stream": name, "case": case, **{k: v for k, v in d.items() if k != "strings"}}
                               for d in left if d["at"] in different)
    return report(rows), unexplained


# -- the tool definitions ----------------------------------------------------------------------


def definitions(package: str) -> dict[str, list]:
    """``package``'s tool definitions, by provider: each provider's default (every tool, deferred
    where the provider has tool search) and, where that defers, every tool undeferred."""
    import importlib

    from ooxml_edit.tools import Toolbox

    library = importlib.import_module(f"{PACKAGES[package]}.tools")
    box = Toolbox(library.TOOLS, formats=[library.FORMAT], groups=library.GROUPS, workers=0)
    out: dict[str, list] = {}
    for provider in PROVIDERS:
        out[provider] = box.definitions(provider)
        if provider in ("anthropic", "openai-responses"):
            out[f"{provider}.undeferred"] = box.definitions(provider, defer=False)
    return out


def write_definitions(package: str) -> None:
    """``frozen/<package>/definitions/<provider>.json``: each byte for byte as the reference gives
    it (``json.dumps`` with ``indent=1``, keys in the reference's order, UTF-8)."""
    folder = root_of(package) / "definitions"
    folder.mkdir(parents=True, exist_ok=True)
    for name, found in definitions(package).items():
        (folder / f"{name}.json").write_text(json.dumps(found, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


def changed_definitions(package: str) -> dict[str, str]:
    """The tools a registered decision changed since ``package``'s frozen definitions, with that
    decision (``changed-definitions.toml``, the list the facade tests read too)."""
    import tomllib

    with open(ORACLE / "changed-definitions.toml", "rb") as f:
        return dict(tomllib.load(f).get(package.split("-")[0], {}))


def _definition_name(definition: dict) -> str:
    return definition.get("name") or definition.get("function", {}).get("name", "")


def _groups_holding(value: Any, tools: dict[str, str]) -> set[str]:
    """The namespaces in ``value`` holding one of ``tools``."""
    if isinstance(value, list):
        return set().union(*(_groups_holding(v, tools) for v in value))
    if isinstance(value, dict):
        own = {value["name"]} if value.get("type") == "namespace" and any(
            _definition_name(t) in tools for t in value.get("tools", [])) else set()
        return own.union(*(_groups_holding(v, tools) for v in value.values() if isinstance(v, list)))
    return set()


def _without(value: Any, tools: dict[str, str], groups: set[str] = frozenset()) -> Any:
    """``value`` without ``tools``' definitions, at any depth (a provider's namespaces hold their
    group's tools; a listed tool the frozen definitions lack, a new one, goes the same way), and
    without the description of ``groups``' namespaces."""
    if isinstance(value, list):
        return [_without(v, tools, groups) for v in value
                if not (isinstance(v, dict) and _definition_name(v) in tools)]
    if isinstance(value, dict):
        holds = value.get("type") == "namespace" and value.get("name") in groups
        return {k: _without(v, tools, groups) for k, v in value.items() if not (holds and k == "description")}
    return value


def _definitions_of(value: Any, tool: str) -> list:
    """``tool``'s definitions in ``value``, at any depth."""
    if isinstance(value, list):
        return [d for v in value for d in _definitions_of(v, tool)]
    if isinstance(value, dict):
        own = [value] if _definition_name(value) == tool and value.get("type") != "namespace" else []
        return own + [d for v in value.values() if isinstance(v, list) for d in _definitions_of(v, tool)]
    return []


def definitions_differ(package: str) -> list[str]:
    """The providers whose definitions the reference gives otherwise than frozen, the tools a
    decision changed (``changed_definitions``) left out; and each such tool no provider gives
    otherwise any more (a stale entry), as ``stale <tool>``."""
    folder = root_of(package) / "definitions"
    changed = changed_definitions(package)
    out = []
    differs: set[str] = set()
    for name, found in definitions(package).items():
        path = folder / f"{name}.json"
        if not path.exists():
            out.append(name)
            continue
        frozen = json.loads(path.read_text(encoding="utf-8"))
        # a group's description names its tools: a group given a tool 0.1 did not have says so
        groups = _groups_holding(found, {t: d for t, d in changed.items() if not _definitions_of(frozen, t)})
        text = json.dumps(_without(found, changed, groups), indent=1, ensure_ascii=False)
        if text != json.dumps(_without(frozen, changed, groups), indent=1, ensure_ascii=False):
            out.append(name)
        differs.update(t for t in changed if _definitions_of(found, t) != _definitions_of(frozen, t))
    return out + [f"stale {t}" for t in sorted(set(changed) - differs)]


# -- the command -------------------------------------------------------------------------------


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    rec = sub.add_parser("record", help="run a package's suite with the recorder (in the reference's environment)")
    rec.add_argument("package")
    rec.add_argument("out", type=Path)
    rec.add_argument("tests", nargs="*", help="test files (default: the suite)")
    rec.add_argument("-n", "--workers", default="3")
    rec.add_argument("--values", action="store_true", help="the R138 freezer's calls reading sources instead")
    bl = sub.add_parser("bless", help="keep a recording's cases that replay to it twice")
    bl.add_argument("package")
    bl.add_argument("staged", type=Path)
    bl.add_argument("--jobs", type=int, default=1)
    rp = sub.add_parser("replay", help="replay the frozen streams; report equal, known, waiting, different")
    rp.add_argument("package")
    rp.add_argument("--streams", action="append", default=[])
    rp.add_argument("--json", type=Path)
    cv = sub.add_parser("coverage", help="write the coverage map of the tests without tool calls")
    cv.add_argument("package")
    cv.add_argument("staged", type=Path, help="a whole suite's recording (its calls/ and source/)")
    df = sub.add_parser("definitions", help="write (or --check) the frozen tool definitions")
    df.add_argument("package")
    df.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)
    if args.command == "record":
        return record(args.package, args.out, args.tests, args.workers, values=args.values)
    if args.command == "bless":
        return bless(args.package, args.staged, jobs=args.jobs)
    if args.command == "coverage":
        found = coverage(args.package, args.staged)
        (root_of(args.package) / "coverage.json").write_text(json.dumps(found, indent=1, ensure_ascii=False) + "\n",
                                                             encoding="utf-8")
        print(json.dumps(found["counts"]))
        return 0
    if args.command == "definitions":
        if args.check:
            differ = definitions_differ(args.package)
            print(f"{args.package} definitions: " + ("equal" if not differ else f"differ for {', '.join(differ)}"))
            return 1 if differ else 0
        write_definitions(args.package)
        return 0
    found, unexplained = replay(args.package, args.streams)
    if args.json:
        args.json.write_text(json.dumps({**found, "unexplained": unexplained}, indent=1) + "\n", encoding="utf-8")
    print(table(found, "tools"))
    total = found["total"]
    print(f"{args.package}: " + ", ".join(f"{total[c]} {c}" for c in CLASSES) +
          f" over {len(found['streams'])} stream(s); {found['waiting_after']} of the waiting refused after a "
          f"waiting call in their case, {found['waiting_taken_up']} taken up after one differing only in the "
          "session's version, new ids or datasets")
    values = values_root(args.package) / "values.jsonl"
    if values.exists():
        tools = Counter(json.loads(line)["tool"] for line in values.read_text(encoding="utf-8").splitlines() if line)
        print(f"frozen values (freeze_values.py; the Rust host's replay of them comes with S2): {sum(tools.values())} "
              "call(s): " + ", ".join(f"{tool} {count}" for tool, count in sorted(tools.items())))
    for item in unexplained[:20]:
        print(f"  differs: {item['stream']} {item['case']} at {item.get('at')}: "
              f"{item.get('raised') or ', '.join(item.get('paths', [])[:3])}")
    return 1 if unexplained else 0


if __name__ == "__main__":
    sys.exit(main())
