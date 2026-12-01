#!/usr/bin/env python3
"""Frozen answers of xlsx-agent 0.1's addresses (Phase 4 E1a): every address its own tests
read, build or format, with the frozen reference's answer -- the data the Rust port's tests run
(crates/ooxml-sheets/tests/data/addresses.jsonl, ``tests/integration/addresses.rs``).

xlsx-agent 0.1's address tests (test_address, test_sheet_quoting and test_canonical_address)
call the library's API only, so the frozen streams hold none of them.  As a pytest plugin
(``-p freeze_addresses``) this module wraps ``xlsx_agent.address``'s public functions, its
classes' ``parse``, ``text``, ``clipped`` and their checks (``__post_init__``) while those
tests run, and writes each distinct call once, with what the reference answered:

* ``parse`` (``parse_address``), ``parse_as`` (``RangeAddress.parse`` and the others),
  ``canonical`` (``canonical_address``, with ``sheets`` when given): the address read, as its
  fields, kind and text, or the refusal (message, position, valid_options);
* ``build``: an address built from its fields, and the text it writes or the check's refusal;
* ``needs_quotes``, ``quote_sheet``, ``is_name``, ``is_address_name``, ``format_sheet``,
  ``format_cell``, ``format_range``, ``clipped``.

The formula lexer's calls (``xlsx_agent.formula``) are not recorded: it is not E1's.

    python freeze_addresses.py record     # in the Phase 4 reference's environment

``record`` takes the three test files from ``git archive`` of the reference's commit
(reference.toml, ``phase4.xlsx-agent``), runs them with this plugin, and writes the cases.
"""

from __future__ import annotations

import functools
import json
import os
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
OUT = ROOT / "crates" / "ooxml-sheets" / "tests" / "data" / "addresses.jsonl"
TESTS = ("test_address.py", "test_sheet_quoting.py", "test_canonical_address.py")

_cases: dict[str, None] = {}


def _keep(case: dict) -> None:
    _cases.setdefault(json.dumps(case, ensure_ascii=False, sort_keys=True), None)


def _area(area: Any) -> list[int] | None:
    if area is None:
        return None
    return [area.first.row, area.first.column, area.last.row, area.last.column]


def _sheet(sheet: Any) -> Any:
    if sheet is None:
        return None
    return {"id": sheet.id} if sheet.name is None else {"name": sheet.name}


def _plain(value: Any) -> Any:
    """A field's value as JSON, or ``{"python": repr}`` for one the Rust types cannot hold."""
    if value is None or isinstance(value, (str, int)):
        return value
    if isinstance(value, tuple) and all(v is None or isinstance(v, (str, int)) for v in value):
        return [_plain(v) for v in value]
    return {"python": repr(value)}


def _fields(address: Any) -> dict:
    from xlsx_agent import address as A
    if isinstance(address, A.SheetRef):
        id_ = address.id
        return {"class": "sheet", "name": _plain(address.name),
                "id": {"python": repr(id_)} if isinstance(id_, bool) else _plain(id_)}
    if isinstance(address, A.RangeAddress):
        return {"class": "range", "sheet": _sheet(address.sheet), "area": _area(address.area),
                "span": address.span}
    if isinstance(address, A.RefAddress):
        return {"class": "ref", "name": _plain(address.name), "rest": _plain(address.rest)}
    out = {"column": _plain(address.column), "key": _plain(address.key),
           "position": _plain(address.position), "keys": _plain(address.keys),
           "any_row": _plain(address.any_row), "any_column": _plain(address.any_column),
           "row_range": _plain(address.row_range)}
    if isinstance(address, A.DatasetAddress):
        return {"class": "dataset", "id": _plain(address.id), **out}
    return {"class": "table", "name": _plain(address.name),
            "region": None if address.region is None else _fields(address.region),
            "scope": _sheet(address.scope), **out}


def _read(address: Any) -> dict:
    return {"fields": _fields(address), "kind": address.kind, "text": address.text}


def _refusal(error: Exception) -> dict:
    return {"message": str(error), "position": getattr(error, "position", None),
            "valid_options": list(getattr(error, "valid_options", []))}


def _install() -> None:
    import xlsx_agent
    from xlsx_agent import address as A

    def wrap_function(name: str, record) -> None:
        original = getattr(A, name)

        @functools.wraps(original)
        def wrapper(*args, **kwargs):
            try:
                result = original(*args, **kwargs)
            except (A.AddressError, ValueError) as error:
                record(args, kwargs, None, error)
                raise
            record(args, kwargs, result, None)
            return result

        setattr(A, name, wrapper)
        if hasattr(xlsx_agent, name):
            setattr(xlsx_agent, name, wrapper)

    def answer(result, error, as_value=lambda r: r):
        if isinstance(error, A.AddressError):
            return {"error": _refusal(error)}
        if error is not None:
            return {"error": {"message": str(error)}}
        return {"ok": as_value(result)}

    def parse(args, kwargs, result, error):
        text = args[0] if args else kwargs.get("text")
        if isinstance(text, str):
            _keep({"op": "parse", "text": text, **answer(result, error, _read)})

    def canonical(args, kwargs, result, error):
        text = args[0] if args else kwargs.get("text")
        sheets = kwargs.get("sheets")
        if isinstance(text, str):
            _keep({"op": "canonical", "text": text, "sheets": None if sheets is None else list(sheets),
                   **answer(result, error)})

    def by_name(op):
        def record(args, kwargs, result, error):
            name = args[0] if args else next(iter(kwargs.values()), None)
            if isinstance(name, str):
                _keep({"op": op, "name": name, **answer(result, error)})
        return record

    def sheet_text(sheet):
        return sheet if isinstance(sheet, str) else sheet.text

    def format_sheet(args, kwargs, result, error):
        name = args[0] if args else kwargs.get("name")
        id_ = args[1] if len(args) > 1 else kwargs.get("id")
        _keep({"op": "format_sheet", "name": name, "id": id_, **answer(result, error)})

    def format_cell(args, kwargs, result, error):
        sheet, row, column = args
        _keep({"op": "format_cell", "sheet": sheet_text(sheet), "row": row, "column": column,
               **answer(result, error)})

    def format_range(args, kwargs, result, error):
        sheet = args[0]
        area = args[1] if len(args) > 1 else kwargs.get("area")
        span = args[2] if len(args) > 2 else kwargs.get("span", "cells")
        if isinstance(area, A.Cell):
            area = A.Area(area, area)
        _keep({"op": "format_range", "sheet": sheet_text(sheet), "area": _area(area), "span": span,
               **answer(result, error)})

    wrap_function("parse_address", parse)
    wrap_function("canonical_address", canonical)
    for op in ("needs_quotes", "quote_sheet", "is_name", "is_address_name"):
        wrap_function(op, by_name(op))
    wrap_function("format_sheet", format_sheet)
    wrap_function("format_cell", format_cell)
    wrap_function("format_range", format_range)

    classes = {"range": A.RangeAddress, "table": A.TableAddress, "dataset": A.DatasetAddress,
               "ref": A.RefAddress, "sheet": A.SheetRef}
    for label, cls in classes.items():
        check = cls.__post_init__

        def checked(self, _check=check):
            try:
                _check(self)
            except ValueError as error:
                _keep({"op": "build", "address": _fields(self), "error": {"message": str(error)}})
                raise

        cls.__post_init__ = checked
        written = cls.text.fget

        def text(self, _written=written):
            out = _written(self)
            _keep({"op": "build", "address": _fields(self), "ok": out})
            return out

        cls.text = property(text)
        if label == "sheet":
            continue
        parse_as = cls.parse.__func__

        def typed(klass, text, _parse=parse_as, _label=label):
            try:
                result = _parse(klass, text)
            except A.AddressError as error:
                _keep({"op": "parse_as", "class": _label, "text": text, "error": _refusal(error)})
                raise
            _keep({"op": "parse_as", "class": _label, "text": text, "ok": _read(result)})
            return result

        cls.parse = classmethod(typed)

    clipped = A.RangeAddress.clipped

    def clipped_(self, used):
        out = clipped(self, used)
        _keep({"op": "clipped", "address": self.text, "used": _area(used), "ok": _area(out)})
        return out

    A.RangeAddress.clipped = clipped_


# -- the pytest plugin ---------------------------------------------------------------------------

def pytest_configure(config):
    _install()


def pytest_unconfigure(config):
    out = os.environ.get("FREEZE_ADDRESSES_OUT")
    if out:
        lines = sorted(_cases, key=lambda line: (json.loads(line)["op"], line))
        Path(out).write_text("".join(line + "\n" for line in lines), encoding="utf-8")


# -- the command ---------------------------------------------------------------------------------

def record() -> int:
    sys.path.insert(0, str(HERE))
    import frozen_reference
    sha = next(e.sha for e in frozen_reference.entries() if e.package == "xlsx-agent")
    with tempfile.TemporaryDirectory() as scratch:
        archive = Path(scratch) / "tests.tar"
        with open(archive, "wb") as out:
            subprocess.run(["git", "archive", sha, "python/xlsx-agent/tests"], cwd=ROOT, stdout=out,
                           check=True)
        with tarfile.open(archive) as tar:
            tar.extractall(scratch, filter="data")
        tests = Path(scratch) / "python" / "xlsx-agent" / "tests"
        env = {**os.environ, "FREEZE_ADDRESSES_OUT": str(OUT),
               "PYTHONPATH": os.pathsep.join([str(HERE), str(tests)])}
        OUT.parent.mkdir(parents=True, exist_ok=True)
        run = subprocess.run([sys.executable, "-m", "pytest", "-q", "-p", "freeze_addresses",
                              "-p", "no:cacheprovider", *TESTS], cwd=tests, env=env)
    count = len(OUT.read_text(encoding="utf-8").splitlines()) if OUT.exists() else 0
    print(f"{count} cases in {OUT.relative_to(ROOT)}")
    return run.returncode


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    if argv != ["record"]:
        print(__doc__)
        return 2
    return record()


if __name__ == "__main__":
    sys.exit(main())
