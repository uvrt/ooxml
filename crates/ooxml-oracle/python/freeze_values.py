"""Frozen answers of the Python host for the values a Word call reads from its sources (Phase 3
D3b): ``word_insert_markdown``'s ``from`` naming one text field (round 45, R65),
``word_edit_table``'s ``from`` naming rows, and each cell's one-value ``from`` with its
refusals (docx-agent's ``rust/served`` adapters: ``field_from``, ``sources_json``,
``_cell_froms``).  The host goldens do not hold them: their datasets are made by a test's own
tool, which the recorder leaves out.

A pytest plugin (``-p freeze_values``) run over docx-agent's tests writes, for each such call, one
line of ``frozen/values.jsonl``: the document as it was before the call (its bytes kept in
``host/inputs``, its id state), the session's datasets then (each with its values as the
adapters handed them over, as ``hosted_data.cell_json`` writes them), the session's clock and locale, the call, and the
Python host's answer normalised as the host goldens normalise one, with the document's parts'
digests after it.  The Rust host's replay of them is ``tests/integration/frozen_values.rs``.

The test's own formats beside Word's (a made-up grid whose ``t:`` names its tables) are frozen
too, as what the call asked of them: each address its resolver was given and what it answered
(the rows, or its refusal), and each run of addresses merged. Every other open document is
frozen as its bytes (a Word document), or as its handle, name, kind, ``value_sources`` and its
format's answers.

A call this cannot freeze is written as ``{"skipped": why}``: a dataset tied to a document.

Generalised in Phase 4 F0 to the libraries' other formats: a call of any tool that declares
source fields (``Tool.sources``: pptx-agent's ``ppt_add_table`` and ``ppt_edit_table``'s
``from``, a cell's ``from``) is frozen the same way, a document of the called document's own
format (a deck beside a deck) kept as its bytes and every other format (a made-up grid, a
workbook) as what the call asked of it, and the inputs kept where ``FROZEN_INPUTS`` names
(the host goldens' ``host/inputs`` by default; ``frozen/<package>/inputs`` for the Phase 4
frozen reference, frozen_streams.py's ``values``).

    FROZEN_OUT=<file> python -m pytest -p freeze_values python/docx-agent/tests/test_x.py
"""

from __future__ import annotations

import json
import os
import threading
import weakref
from pathlib import Path
from typing import Any

import host_goldens as goldens

#: The Word tools frozen (before their sources were declared); any tool declaring sources too.
_TOOLS = ("word_insert_markdown", "word_edit_table")


def _inputs() -> Path:
    """Where the documents' bytes are kept (``FROZEN_INPUTS``, else the host goldens' inputs)."""
    found = os.environ.get("FROZEN_INPUTS")
    return Path(found) if found else goldens.HOST / "inputs"
_LOCK = threading.Lock()


class SessionTable:
    """Values kept per session, shared by its views (:meth:`Session.view`): keyed by the session
    itself, weakly, so an entry goes with its session.  (Keyed by ``id(session.documents)``
    before Phase 4 F0, an id Python hands out again once the dict is collected: a later
    session's documents could be taken for an earlier one's, and a hosted session's
    ``documents`` is a new mapping each time it is read.)"""

    def __init__(self) -> None:
        self._items: "weakref.WeakKeyDictionary[Any, dict]" = weakref.WeakKeyDictionary()
        self._lock = threading.Lock()

    @staticmethod
    def base(session: Any) -> Any:
        """The session a view (of a view...) is of; a session itself."""
        while type(session).__name__ == "SessionView":
            session = session.session
        return session

    def of(self, session: Any) -> dict:
        """The values kept for ``session``'s session (a new empty mapping the first time)."""
        base = self.base(session)
        with self._lock:
            found = self._items.get(base)
            if found is None:
                found = self._items[base] = {}
            return found


#: Each session's documents as first opened, and the latest tracking call on each.
_OPENED = SessionTable()
_TRACKING = SessionTable()


def _reads_values(box: Any, name: str, arguments: Any) -> bool:
    """Whether the call reads values from a source: a ``from`` of one of :data:`_TOOLS` or of a
    tool declaring source fields (or a cell's ``from`` in its ``cells``)."""
    tool = name.rsplit(".", 1)[-1]
    declared = tuple(getattr(box.tools.get(tool), "sources", None) or ())
    if (tool not in _TOOLS and not declared) or not isinstance(arguments, dict):
        return False
    if any(arguments.get(field) for field in ("from", *declared)):
        return True
    cells = arguments.get("cells")
    return isinstance(cells, list) and any(isinstance(c, dict) and c.get("from") for c in cells)


def _dataset(entry: Any) -> dict:
    from ooxml_edit.tools.hosted_data import cell_json as _value

    data = entry.dataset
    return {"id": entry.id, "columns": [str(c) for c in data.columns],
            "rows": [[_value(v) for v in row] for row in data.rows],
            "sources": [[list(s) for s in row] for row in data.sources] if data.sources is not None else None,
            "keys": data.keys, "types": list(data.types) if data.types is not None else None,
            "markdown": [[r, c, md] for (r, c), md in sorted((data.markdown or {}).items())],
            "cache": dict(data.cache) if data.cache else None,
            "doc": entry.doc, "stale": bool(entry.stale)}


def _skip(session: Any) -> str | None:
    for entry in session.dataset_entries():
        if entry.doc is not None:
            return f"d:{entry.id} is tied to document {entry.doc}"
    return None


def _rows(found: Any) -> dict:
    """A resolver's answer: the rows (as :func:`_dataset` writes a dataset), or its refusal."""
    if isinstance(found, BaseException):
        return {"refused": {"code": getattr(found, "code", type(found).__name__),
                            "message": getattr(found, "message", str(found)),
                            "options": goldens.plain(list(getattr(found, "valid_options", None) or []))}}

    class _Entry:
        id = ""
        dataset = found
        doc = None
        stale = False

    rows = _dataset(_Entry())
    del rows["id"], rows["doc"], rows["stale"]
    return {"rows": rows}


class _Hooks:
    """The hooks a call uses of the formats other than the called document's (``kind``),
    wrapped to freeze what they answer."""

    def __init__(self, session: Any, kind: str) -> None:
        self.answers: dict[str, list] = {}
        self.merges: list = []
        self.undo: list = []
        for fmt in {id(f): f for f in session.formats.values()}.values():
            if fmt.kind != kind:
                self._wrap(fmt)

    def _wrap(self, fmt: Any) -> None:
        kind = fmt.kind
        answers = self.answers.setdefault(kind, [])
        for prefix, resolver in list((fmt.datasets or {}).items()):
            def wrapped(document, address, resolver=resolver):
                try:
                    found = resolver(document, address)
                except Exception as exc:
                    answers.append([id(document), address, _rows(exc)])
                    raise
                answers.append([id(document), address, _rows(found)])
                return found
            fmt.datasets[prefix] = wrapped
            self.undo.append(lambda fmt=fmt, prefix=prefix, resolver=resolver:
                             fmt.datasets.__setitem__(prefix, resolver))
        merge = fmt.merge_sources
        if merge is not None:
            def merged(addresses, merge=merge):
                found = list(merge(addresses))
                self.merges.append([kind, list(addresses), found])
                return found
            object.__setattr__(fmt, "merge_sources", merged)
            self.undo.append(lambda fmt=fmt, merge=merge: object.__setattr__(fmt, "merge_sources", merge))

    def restore(self) -> None:
        for undo in reversed(self.undo):
            undo()


def _others(session: Any, main: Any, kind: str) -> list:
    """The other open documents: one of the called document's format (``kind``) as its bytes
    and state; one of another format as its handle, name and kind, and its ``value_sources``."""
    found = []
    for handle, entry in session.documents.items():
        if handle == main:
            continue
        if entry.kind == kind:
            saved = session.save(handle)
            found.append({"doc": handle, "kind": entry.kind, "name": saved.name,
                          "input": goldens.keep_input(saved.data, saved.name, _inputs()),
                          "state": goldens.plain(saved.state)})
            continue
        fmt = session.formats[entry.kind]
        values = fmt.value_sources(entry.subject) if fmt.value_sources is not None else None
        found.append({"doc": handle, "kind": entry.kind, "name": entry.name, "subject": id(entry.subject),
                      "prefixes": sorted(fmt.datasets or {}),
                      "value_sources": None if values is None else [str(v) for v in values]})
    return found


def _kind_of(session: Any, doc: Any) -> str:
    """The called document's format (Word's where the call names none open)."""
    entry = session.documents.get(doc) if isinstance(doc, str) else None
    return entry.kind if entry is not None else "docx"


def _case(session: Any, box: Any, name: str, arguments: dict, test: str) -> dict:
    case: dict = {"test": test, "tool": name.rsplit(".", 1)[-1], "arguments": goldens.plain(arguments)}
    why = _skip(session)
    if why is not None:
        case["skipped"] = why
        return case
    doc = arguments.get("doc")
    saved = session.save(doc)
    case["document"] = {"name": saved.name,
                        "input": goldens.keep_input(saved.data, saved.name, _inputs()),
                        "state": goldens.plain(saved.state), "version": saved.version}
    case["datasets"] = [_dataset(e) for e in session.dataset_entries()]
    opened = _OPENED.of(session).get(doc)
    if opened is not None:
        case["opened"] = {"name": opened["name"], "state": opened["state"],
                          "input": goldens.keep_input(opened["data"], opened["name"], _inputs())}
    tracking = _TRACKING.of(session).get(doc)
    if tracking is not None:
        case["tracking"] = tracking
    case["formats"] = sorted(({"kind": f.kind, "prefixes": sorted(f.datasets or {})}
                              for f in {id(f): f for f in session.formats.values()}.values()
                              if f.kind != _kind_of(session, doc)), key=lambda f: f["kind"])
    now = session.now()
    case["clock"] = now.isoformat() if hasattr(now, "isoformat") else None
    locale = getattr(session, "locale", None)
    case["locale"] = None if locale is None else {
        "decimal_separator": locale.decimal_separator, "thousands_separator": locale.thousands_separator,
        "date_order": locale.date_order, "language": locale.language, "list_separator": locale.list_separator}
    return case


def pytest_configure(config: Any) -> None:
    from ooxml_edit.tools import Toolbox
    from ooxml_edit.tools import session as sessions

    # every date a call writes the same, and every layout of the repository's faces, as the
    # host goldens record them
    sessions.utc_now = lambda: goldens.FIXED_CLOCK
    goldens.pin_faces()
    original = Toolbox.dispatch
    opening = sessions.Session.open

    def open_(session, data, name, *args, **kwargs):
        # what each document was opened as: the session's first version of it (what a
        # call compares with "the original")
        doc = opening(session, data, name, *args, **kwargs)
        _OPENED.of(session)[doc] = {
            "data": bytes(data), "name": name, "state": goldens.plain(kwargs.get("state"))}
        return doc

    sessions.Session.open = open_

    def dispatch(box, session, name, arguments, *args, **kwargs):
        parsed = json.loads(arguments) if isinstance(arguments, str) else arguments
        if str(name).rsplit(".", 1)[-1] == "word_set_tracking" and isinstance(parsed, dict):
            result = original(box, session, name, arguments, *args, **kwargs)
            if result.ok and getattr(session, "documents", None) is not None:
                _TRACKING.of(session)[parsed.get("doc")] = goldens.plain(parsed)
            return result
        if not _reads_values(box, str(name), parsed) or getattr(session, "documents", None) is None:
            return original(box, session, name, arguments, *args, **kwargs)
        test = os.environ.get("PYTEST_CURRENT_TEST", "").split(" ")[0]
        try:
            case = _case(session, box, str(name), dict(parsed), test)
        except Exception as exc:  # noqa: BLE001 -- a call that cannot be frozen is said so
            case = {"test": test, "tool": str(name), "arguments": goldens.plain(parsed),
                    "skipped": f"not frozen: {type(exc).__name__}: {exc}"}
        kind = _kind_of(session, parsed.get("doc"))
        hooks = _Hooks(session, kind)
        others = _others(session, parsed.get("doc"), kind)
        try:
            result = original(box, session, name, arguments, *args, **kwargs)
        finally:
            hooks.restore()
        if "skipped" not in case:
            for other in others:
                subject = other.pop("subject", None)
                if subject is not None:
                    other["answers"] = [[address, answer] for doc, address, answer
                                        in hooks.answers.get(other["kind"], []) if doc == subject]
            case["others"] = others
            case["merges"] = hooks.merges
            case["result"] = goldens.normalised_result(result)
            doc = parsed.get("doc")
            case["after"] = goldens.part_digests(session.save(doc).data) if doc in session.documents else None
        with _LOCK, open(os.environ["FROZEN_OUT"], "a", encoding="utf-8") as out:
            out.write(json.dumps(case, sort_keys=True, ensure_ascii=False) + "\n")
        return result

    Toolbox.dispatch = dispatch
