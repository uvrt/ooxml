"""The toolbox: definitions out, calls in, results back.

:class:`Toolbox` holds the tools of one or more format libraries and the formats they
describe, makes sessions, emits provider definitions, and runs calls.  Every format's
documents are the Rust host's (:attr:`~.session.DocumentFormat.host`, :mod:`.hosted`): a
format tool's call runs there, and so does ``batch`` and ``read_batch``.  What runs here is
an application's own tool (decision D1), which names no document.  Such a call goes:

1. the tool is looked up (an unknown name is ``invalid_arguments``, with the near names);
2. the arguments -- a dict, or the JSON string OpenAI sends; an array or object argument
   written as a JSON string is parsed too -- are validated against the tool's schema,
   bounds and either/or rules included, whatever the provider's strict mode did
   (``invalid_arguments`` names the field and the allowed values);
3. the call's roles are checked, its datasets and sources found, and the references in its
   declared texts written as the values they name;
4. the handler runs;
5. warnings the libraries raise are collected into the result, never printed; exceptions
   become error results with a code and, where there is a closed set, ``valid_options``.

:meth:`Toolbox.dispatch_many` runs one assistant turn's calls, results in call order.

**Datasets.**  A call may keep a table of values it derived for the session
(``call.define_dataset("by_region", dataset)``, :class:`~.datasets.Dataset`); a later call
may name it ``d:by_region`` wherever its tool declares a dataset (``Tool.datasets``).  The
dispatcher checks the id exists before the handler runs -- an unknown one is ``not_found``
with the known ids -- and warns when a dataset a call names is stale (its source changed
since).  The handler reads it with ``call.dataset(value)``.

**Sources.**  A tool that takes rows (``Tool.sources``) names a dataset, or a run of its
rows (:mod:`.sources`).  The handler reads it with ``call.source(value)``.

**Text facts.**  A tool may declare text arguments that hold references to one value of a
dataset (``Tool.facts``; ``{{d:by_topic/door/mean}}``, :mod:`.textfacts`).  The dispatcher
writes each value in its reference's place before the handler runs (``call.facts`` says
what went where) and lists them in the result's ``data.facts``; a reference that names no
single value refuses the call.
"""

from __future__ import annotations

import copy
import datetime as _dt
import difflib
import json
import logging
import os
import re
import threading
import time
import warnings
from contextlib import contextmanager
from typing import Any, Callable, Iterable, Iterator, Mapping, Sequence

from ..errors import ArgumentError, ArgumentTypeError, UnitError
from . import adapters, hosted, prompts, textfacts
from .hints import action_hints, tool_alias, tool_hints
from .datasets import (DATASET_PREFIX, Dataset, DatasetEntry, check_dataset_id,
                       dataset_id, row_range, rows_text)
from .numbers import NumberRules, rules_of
from .limits import LimitError, Limits
from .logs import CallRecord, digest, log_call, log_internal, logger, shape
from .registry import (ACCEPT, ANY_ROLE, CORE, EDIT, RESOLVE, ROLES, Tool, ToolGroup,
                       merge_tools, role_set)
from .results import Image, Result, ToolError
from .schema import CallError, validate_call
from .session import (NO_CONTEXT, Clock, DocumentFormat, Output, Session,
                      SessionView, font_dirs_of, locale_of, narrowed)
from .sources import Rows, qualify, refusal
from .shared import SPECS as SHARED_SPECS
from .timing import CallClock
from .worker import (InProcess, SubprocessPool, ThreadRunner, WorkerPool, default_workers,
                     gil_enabled, refuse_while_bootstrapping, run_all, takes_affinity,
                     takes_lane)

class CallContext:
    """What the calls of one dispatch share."""

    def __init__(self) -> None:
        #: ``id -> entry``: datasets defined, not yet kept (a failure drops them).
        self.datasets: dict[str, DatasetEntry] = {}
        #: Datasets the calls named in declared arguments, by id: warned about when stale.
        self.datasets_used: dict[str, DatasetEntry] = {}
        #: The roles the calls run with: the session's, a view's, or the dispatch's own.
        self.roles: tuple[str, ...] = ROLES
        #: The application's context of the calls (:attr:`Call.caller`); none by default.
        self.caller: Mapping[str, Any] = NO_CONTEXT


def _queues(pool: Any) -> bool:
    """Whether ``pool.run`` takes ``queue_timeout``: this package's runners do."""
    return (isinstance(pool, (WorkerPool, SubprocessPool, ThreadRunner, InProcess))
            and takes_lane(pool))


class Call:
    """What an application's own tool's handler gets: the session and the means to answer."""

    def __init__(self, toolbox: "Toolbox", session: Session, tool: Tool,
                 arguments: Mapping[str, Any], context: CallContext | None = None) -> None:
        self.toolbox = toolbox
        self.session = session
        self.tool = tool
        self.arguments = arguments
        self.result = Result()
        self.context = context or CallContext()
        #: The values the dispatcher wrote for references in the text arguments
        #: (``Tool.facts``), in order: each a :class:`~.textfacts.Fact` -- the argument,
        #: the value's place in its text as the handler gets it, and its record.
        self.facts: list[textfacts.Fact] = []

    @property
    def caller(self) -> Mapping[str, Any]:
        """The application's context of this call, read-only: what the session view it came
        through carries (:meth:`Session.view`) and the dispatch added
        (``Toolbox.dispatch(..., context=...)``) -- say ``{"agent": "reviewer-1"}``, for
        an application's tool to know which of its agents called.  Empty for a call on a
        session itself.  The model never sees it."""
        return self.context.caller

    @property
    def roles(self) -> tuple[str, ...]:
        """The roles this call runs with (the session's, or its view's): what it was
        checked against."""
        return self.context.roles

    @property
    def changing(self) -> bool:
        """Whether this call changes something (:meth:`Tool.changes`): false for a changing
        tool's reading mode."""
        return self.tool.changes(self.arguments)

    def define_dataset(self, id: str, dataset: Dataset, *, source: Any = None,
                       origin: str | None = None, also: Sequence[Any] = ()) -> str:
        """Keep ``dataset`` in the session as ``d:<id>`` once the call succeeds; its address.

        ``source`` is what it was derived from: ``None`` (no document: never stale), or a
        :class:`~.datasets.DatasetEntry` (a dataset derived from a dataset, which inherits
        its source).  ``origin``: the address it was derived from; a dataset derived from a
        dataset has that dataset as its origin unless given.  ``also``: the other datasets it
        read (a join's other table), each a :class:`~.datasets.DatasetEntry`; it is stale
        when any of them is too (:attr:`DatasetEntry.also <.datasets.DatasetEntry.also>`).
        An existing id is replaced.  ``limit`` when the dataset is over
        ``Limits.max_dataset_cells`` or the session would keep over ``Limits.max_datasets``.

        A document's handle is refused (``ArgumentError``): the Rust host holds every
        document, and an application's tool reads none; keep a dataset made from one's saved
        bytes with :meth:`~.session.Session.keep_datasets` (``DatasetEntry(id, dataset,
        doc=...)``)."""
        id = check_dataset_id(id)
        if not isinstance(dataset, Dataset):
            raise TypeError(f"define_dataset takes a Dataset, not {type(dataset).__name__}")
        for given in (source, *also):
            if given is not None and not isinstance(given, DatasetEntry):
                raise ArgumentError(
                    f"define_dataset takes None or a DatasetEntry as a source, not {given!r}: the "
                    "Rust host holds every document; to keep a dataset made from a document, give "
                    "session.keep_datasets a DatasetEntry(id, dataset, doc=...)")
        limits = self.limits
        if dataset.cells > limits.max_dataset_cells:
            raise ToolError("limit", f"the dataset has {dataset.cells} values ({len(dataset.rows)} "
                            f"rows of {len(dataset.columns)} columns); at most "
                            f"{limits.max_dataset_cells}: group, filter or take the top rows")
        known = set(self.session.dataset_ids()) | {DATASET_PREFIX + key
                                                     for key in self.context.datasets}
        if DATASET_PREFIX + id not in known and len(known) >= limits.max_datasets:
            raise ToolError("limit", f"{len(known)} datasets are kept; at most "
                            f"{limits.max_datasets}: reuse an id to replace one",
                            valid_options=sorted(known))
        defined_at = self.session.now()
        if isinstance(source, DatasetEntry):
            entry = source.derived(id, dataset, defined_at=defined_at)
            if origin is not None:
                entry.origin = origin
        else:
            entry = DatasetEntry(id, dataset, defined_at=defined_at, origin=origin)
        entry.also = (*entry.also, *(other.derived(other.id, other.dataset) for other in also))
        self.context.datasets.pop(id, None)
        self.context.datasets[id] = entry
        if entry.address not in self.result.datasets:
            self.result.datasets.append(entry.address)
        return entry.address

    def dataset(self, address: str, *, field: str | None = None) -> DatasetEntry:
        """The dataset ``address`` names (``d:by_region``, with or without what follows the
        id): one this call defined, else the session's.  ``not_found`` lists the ids there
        are."""
        found = dataset_id(address) if isinstance(address, str) and address.startswith(
            DATASET_PREFIX) else address
        pending = self.context.datasets.get(found) if isinstance(found, str) else None
        if pending is not None:
            return pending
        try:
            return self.session.dataset(address, field=field)
        except ToolError as error:
            error.valid_options = list(dict.fromkeys(
                error.valid_options + [DATASET_PREFIX + key for key in self.context.datasets]))
            raise

    def source(self, value: str, *, field: str | None = None, fact: bool = False) -> Rows:
        """The rows a source names (:mod:`.sources`): a whole dataset (``d:by_region``) or a
        run of its rows (``d:by_region/#9:#16``, ``/#9:`` to the last, ``/#9``;
        :func:`~.datasets.row_range`).  A row past a dataset's last is refused, never cut.
        Anything else is refused with the datasets there are: the Rust host holds every
        document, and an application's tool reads none.  ``fact``: the source of a reference
        in a text (:meth:`fact`), for a refusal's words."""
        if not (isinstance(value, str) and value.startswith(DATASET_PREFIX)):
            try:
                qualify(value, {}, {}, field=field)
            except ToolError as error:
                raise Toolbox._source_refiner(self.session, self.tool, self.arguments,
                                              self.context.datasets)(
                    error, value, error.field or field, fact=fact) from None
        entry = self.dataset(value, field=field)
        address, dataset = entry.address, entry.dataset
        if value != entry.address:
            found = row_range(value)
            if found is None:
                raise ToolError("invalid_arguments", f"a source is a whole dataset "
                                f"({entry.address}) or a run of its rows "
                                f"({entry.address}/#1:#9, /#10: to the last), not "
                                "another part of one", field=field,
                                valid_options=[entry.address, f"{entry.address}/#1:"])
            _, first, last = found
            count = len(dataset.rows)
            if max(first, last or first) > count:
                raise ToolError("invalid_arguments", f"{entry.address} has {count} rows; "
                                f"there is no row #{max(first, last or first)} (nothing "
                                "is cut)", field=field,
                                valid_options=[entry.address + rows_text(min(first, count),
                                                                        count)]
                                if count else [])
            dataset = dataset.row_slice(first, last)
            address = entry.address + rows_text(first, last)
        self.context.datasets_used.setdefault(entry.id, entry)
        return Rows(address, dataset, doc=entry.doc, kind=entry.kind,
                    name=entry.name, version=entry.version, stale=entry.stale)

    def facts_at(self, field: str) -> list[textfacts.Fact]:
        """The values written into the argument ``field`` (``items[0].text``), in order."""
        return [fact for fact in self.facts if fact.field == field]

    def fact(self, address: str, *, field: str | None = None) -> tuple[str, dict[str, Any]]:
        """The text a reference's ``address`` writes (:mod:`.textfacts`) and the record of
        it: one value of a dataset (``d:by_topic/door/mean``), in the session's locale,
        through the number format after it (``:0.0``) when there is one."""
        try:
            return self._fact(address, field)
        except ToolError as error:
            suffix = textfacts.bad_format(address)
            if suffix is not None and error.code in ("not_found", "invalid_arguments"):
                raise textfacts.format_error(address, suffix, field) from error
            if error.field is None:
                error.field = field
            raise

    def _fact(self, address: str, field: str | None) -> tuple[str, dict[str, Any]]:
        source, segments, fmt = textfacts.split(address)
        rows = self.source(source, field=field, fact=True)
        row, column = textfacts.pick(rows, segments, address, field=field, locale=self.locale)
        text = textfacts.value_text(rows.dataset.rows[row][column], self.locale,
                                    type=rows.type(column), format=fmt,
                                    where=rows.where(row, column), field=field)
        return text, textfacts.record(rows, row, column, address, text, fmt)

    @property
    def limits(self) -> Limits:
        return self.session.limits

    @property
    def font_dirs(self) -> tuple[str, ...] | None:
        """The session's font folders (:attr:`Session.font_dirs`): pass them to work run in
        a worker process, which does not see the session."""
        return self.session.font_dirs

    @property
    def locale(self) -> Any:
        """The session's regional settings (:attr:`Session.locale`, an
        :class:`ooxml_common.locales.Locale`; en-US unless the application gave one): pass
        it to work run in a worker process -- a renderer's ``ConvertOptions(locale=...)`` --
        which does not see the session."""
        return self.session.locale

    def now(self) -> Any:
        return self.session.now()

    def blob(self, handle: str) -> Any:
        return self.session.blob(handle)

    def warn(self, message: str) -> None:
        self.result.warnings.append(message)

    def image(self, data: bytes, width: int, height: int, *, media_type: str = "image/png",
              label: str = "") -> Image:
        """Attach an image to the result, within the per-call and session limits."""
        limits = self.limits
        if len(self.result.images) >= limits.max_images_per_call:
            raise ToolError("limit", f"at most {limits.max_images_per_call} images per call")
        if max(width, height) > limits.max_image_edge:
            raise ToolError("limit", f"{width}x{height} px is over the "
                            f"{limits.max_image_edge} px long-edge limit")
        self.session.reserve_images(1)
        image = Image(data, width, height, media_type, label)
        self.result.images.append(image)
        return image

    def run(self, fn: Callable[..., Any], *args: Any, timeout: float | None = None,
            affinity: Any = None, affinity_wait: float | None = None, lane: Any = None,
            on_late: "Callable[[Any], Any] | None" = None, queued: bool = False,
            **kwargs: Any) -> Any:
        """Run ``fn`` in a worker process (or in-process: :mod:`.worker`); ``timeout`` (s)
        defaults to the render deadline.  ``affinity``: to the worker that took the last
        task with that key, waited for at most ``affinity_wait`` s while busy (the
        :mod:`.worker` module's notes; an application's runner that does not say it takes
        them is not handed them).  ``lane``: :data:`~.worker.RENDER_LANE` for a task that
        draws images (:meth:`_lane`).  ``queued``: the wait for a worker bounded on its own
        (:attr:`~.limits.Limits.worker_queue_timeout`), ``timeout`` counting from when one
        takes the task, and past its deadline its worker finishes it rather than being stopped,
        as the render lane's (a render's layout, round 39: the worker holds the document's
        layouts, which a stop would lose)."""
        pool = self.toolbox.pool
        if affinity is not None and takes_affinity(pool):
            kwargs = {**kwargs, "affinity": affinity, "affinity_wait": affinity_wait}
        kwargs.update(self._lane(pool, lane, on_late))
        if queued and _queues(pool):
            kwargs.setdefault("queue_timeout", self.limits.worker_queue_timeout)
        if queued and takes_lane(pool):
            kwargs["overrun"] = True
        return pool.run(fn, *args, timeout=timeout or self.limits.render_timeout, **kwargs)

    def run_all(self, fn: Callable[..., Any], calls: Sequence[tuple], *,
                timeouts: Sequence[float], lane: Any = None,
                on_late: "Sequence[Callable[[Any], Any] | None] | None" = None) -> list[Any]:
        """``fn(*args)`` for each ``args`` in ``calls``, at once over the pool's workers, each
        with its own deadline; the results in order, an exception in its place (none is
        raised: the handler keeps what succeeded, then raises).  The chunks of one render
        (:func:`~.worker.run_all`); give each a deadline by its size
        (:meth:`~.limits.Limits.render_timeout_for`).  ``lane`` and each call's
        ``on_late``: :meth:`run`'s."""
        pool = self.toolbox.pool
        options = [self._lane(pool, lane, on_late[index] if on_late else None)
                   for index in range(len(calls))]
        return run_all(pool, fn, calls, timeouts, options)

    def _lane(self, pool: Any, lane: Any, on_late: Any) -> dict:
        """What ``pool.run`` is handed for a task in ``lane``: for the render lane (round
        39), the lane -- it yields to other work, and its worker is not stopped at its
        deadline unless it is still busy as long again -- ``on_late`` (what to do with a
        result that came after it), and its wait for a worker bounded on its own
        (:attr:`~.limits.Limits.worker_queue_timeout`), so its deadline counts from when a
        worker takes it: a render that waited behind layouts is not stopped half drawn.
        Nothing for other work, or a runner that does not take them."""
        if lane is None or not takes_lane(pool):
            return {}
        out: dict = {"lane": lane, "on_late": on_late}
        if _queues(pool):
            out["queue_timeout"] = self.limits.worker_queue_timeout
        return out

    @property
    def parallelism(self) -> int:
        """How many tasks :meth:`run_all` runs at once: split work into this many chunks."""
        return self.toolbox.parallelism

    def check_images(self, count: int) -> None:
        """Refuse with ``limit`` before rendering when ``count`` more images would pass the
        per-call limit or the session's or round's budget (:meth:`Session.check_images`):
        a call to be refused costs nothing.  :meth:`image` still counts each image."""
        limits = self.limits
        if len(self.result.images) + count > limits.max_images_per_call:
            raise ToolError("limit", f"at most {limits.max_images_per_call} images per call")
        self.session.check_images(count)

    def output(self, name: str, format: str, data: bytes) -> dict[str, Any]:
        """Hand a file to the application.  The model gets the name, format and size --
        never the bytes."""
        output = Output(name=name, format=format, data=data)
        self.session.add_output(output)
        return output.describe()


#: :meth:`Toolbox.session`'s ``font_dirs`` and ``locale`` when not given: the toolbox's own.
_TOOLBOX_DEFAULT: Any = object()


def _with_format_tools(tools: dict[str, Tool],
                       formats: Iterable[DocumentFormat]) -> dict[str, Tool]:
    """``tools`` with each format's configured tools (:attr:`DocumentFormat.tools`): new
    names after the others, a name already there replaced in its place -- only a tool
    that serves that format's kind alone, so no other library's handler is lost."""
    for fmt in formats:
        for extra in fmt.tools:
            existing = tools.get(extra.name)
            if existing is not None and not set(existing.handlers) <= {fmt.kind}:
                raise ValueError(f"the {fmt.kind} format's {extra.name!r} would replace a "
                                 "tool other kinds serve too")
            tools[extra.name] = extra
    return tools


def _served(tools: dict[str, Tool]) -> dict[str, Tool]:
    """``tools``, each with a handler for any kind and parameters of some kinds only
    (``undo``'s ``scope``) copied with the kinds it serves here -- the kinds the other
    tools' handlers serve, the libraries loaded (:attr:`Tool.kinds_served`) -- so it is sent
    only theirs.  The libraries decide, not the formats configured, so configuring a
    format changes no definition."""
    kinds = tuple(dict.fromkeys(kind for item in tools.values() for kind in item.handlers
                                if kind is not None))
    if not kinds:
        return tools
    for name, item in tools.items():
        if None in item.handlers and (item.kind_fields or item.kind_values
                                      or item.kind_descriptions):
            served = copy.copy(item)
            served.kinds_served = kinds
            tools[name] = served
    return tools


#: The runners ``Toolbox(runner=...)`` takes by name: the default pool, or threads.

#: The runners ``Toolbox(runner=...)`` takes by name: the default pool, or threads.
RUNNERS = ("processes", "threads")

_THREADS_GIL_WARNED: list[bool] = []


def _warn_threads_gil() -> None:
    """Once per process: ``runner="threads"`` asked for, the GIL on."""
    if _THREADS_GIL_WARNED:
        return
    _THREADS_GIL_WARNED.append(True)
    logger.warning("Toolbox(runner=\"threads\") needs a free-threaded Python with the GIL off "
                   "(python3.15t, PYTHON_GIL=0, lxml 7 or later); this one has the GIL on, "
                   "where threads take turns, so the work runs in worker processes instead")


class Toolbox:
    """The tools of one or more libraries, ready for a provider and a session."""

    def __init__(self, tools: Iterable[Tool], *, formats: Iterable[DocumentFormat] = (),
                 groups: Iterable[ToolGroup] = (), limits: Limits | None = None,
                 allow_new_problems: bool = False, workers: int | None = None,
                 start_method: str = "spawn", log_arguments: bool = False,
                 error_map: Mapping[type[BaseException], Any] | None = None,
                 strict_first: Sequence[str] | None = None,
                 runner: Any = None, font_dirs: Any = None, locale: Any = None,
                 roles: str | Iterable[str] | None = None, prewarm: bool = True,
                 numbers: Any = None, data_dir: Any = None) -> None:
        """``workers`` worker processes render and lay out (:class:`~.worker.WorkerPool`);
        ``None`` (the default) is what this process may use -- its CPUs and its container's
        CPU quota, at most eight (:func:`~.worker.default_workers`).  One call's views
        are drawn over all of them at once, in chunks.  In a daemonic process, which
        may not start multiprocessing children, the pool uses ``workers`` subprocess
        workers instead (:class:`~.worker.SubprocessPool`), by itself; ``0`` runs the work
        in-process, in threads, whose deadlines bound the wait but cannot stop the work.
        ``runner`` replaces the pool: anything with ``run(fn, *args, timeout=...,
        **kwargs)`` and ``close()`` -- a :class:`~.worker.SubprocessPool`, an
        :class:`~.worker.InProcess`, a ``WorkerPool(fallback=...)`` of the application's
        choice, or its own executor (with a ``size``, its work is spread over that many).
        ``runner="threads"`` opts in to :class:`~.worker.ThreadRunner`: ``workers``
        threads of this process instead of processes, for a free-threaded Python with the
        GIL off (``python3.15t``, ``PYTHON_GIL=0``, lxml 7) -- warmed once per process, no
        worker to start, but a task past its deadline is abandoned, not stopped.  With the
        GIL on, threads would take turns, so the default pool runs the work instead, with a
        warning once.  ``runner="processes"`` is the default pool by name.

        ``prewarm`` starts every worker in the background when the pool is first needed;
        :meth:`warm` does it at once (at the application's start).  Starting never counts
        against a call's deadline.  The pool runs an application's own tools' work
        (:meth:`Call.run`); a format's work runs on the Rust host.

        ``formats``: each a :class:`~.session.DocumentFormat` whose documents the Rust host
        holds (its ``host``); one without is refused (``ArgumentError``).

        ``font_dirs`` -- the application's own font folders, searched before the operating
        system's for every render and measurement -- is the default of the sessions this
        toolbox makes (:meth:`session` overrides it per session).  ``None`` leaves it to
        the renderers: ``OOXML_FONT_DIRS``, then the system's folders.  It is never a tool
        argument: the model neither sees nor sets it.

        ``locale`` -- the regional settings documents are drawn and edited in, an
        :class:`ooxml_common.locales.Locale` (decimal and thousands separators, date order,
        language, list separator) -- is likewise the default of the sessions this toolbox
        makes, forwarded to every format and to the work run in worker processes.  ``None``
        is en-US (:data:`~.session.DEFAULT_LOCALE`, which is
        :data:`ooxml_common.locales.EN_US`), always: never the operating system's.  Not a
        tool argument either.

        ``roles`` -- what the model may do: any of ``review`` (read, find, render, check,
        compare; add and reply to comments), ``resolve`` (resolve, reopen and delete
        comments), ``accept`` (accept and reject tracked changes) and ``edit`` (every other
        change) -- is the default of the sessions this
        toolbox makes and of :meth:`definitions`, :meth:`allowed_tools` and
        :meth:`system_prompt`; each takes ``roles=`` to override it.  ``None``, the
        default, is all four: every tool, the definitions and prompt as without roles.  A
        call outside the session's roles is refused, inside ``batch`` too.

        ``numbers`` -- the rules of ``check``'s numbers (round 36): the application's ignore
        list and whether whole numbers are compared, a :class:`~.numbers.NumberRules` (or a
        mapping of its fields) -- is the default of the sessions this toolbox makes.  Not a
        tool argument.

        ``data_dir`` -- the folder the data tools (:mod:`.data`) build their exports' stores
        in, on a local disk -- turns those tools on: a toolbox given them without it is
        refused (``ArgumentError``), and a session registers its exports with
        :meth:`~.hosted.HostedSession.register_data`.  The data tools run on the Rust host,
        beside a format it holds.  Not a tool argument."""
        self.formats: dict[str, DocumentFormat] = {fmt.kind: fmt for fmt in formats}
        self.tools: dict[str, Tool] = _served(_with_format_tools(merge_tools(tools),
                                                                 self.formats.values()))
        #: Claude's strict priority: the application's order, else each format's in turn.
        self.strict_first: list[str] = list(dict.fromkeys(
            strict_first if strict_first is not None
            else [name for fmt in self.formats.values() for name in fmt.strict_first]))
        self.groups: dict[str, ToolGroup] = {group.name: group for group in groups}
        #: The formats' :attr:`~.session.DocumentFormat.tool_hints`, for a name that is
        #: no tool.
        self.tool_hints: dict[str, str] = {name: target for fmt in self.formats.values()
                                           for name, target in fmt.tool_hints.items()}
        #: The formats' :attr:`~.session.DocumentFormat.withdrawn` tools no tool here serves,
        #: each with its way out.
        self.withdrawn: dict[str, str] = {name: instead for fmt in self.formats.values()
                                          for name, instead in fmt.withdrawn.items() if name not in self.tools}
        self.limits = limits or Limits()
        #: The validate gate's override: the application's to set, never the model's.
        self.allow_new_problems = allow_new_problems
        self.log_arguments = log_arguments
        #: The default :attr:`Session.font_dirs` of the sessions this toolbox makes.
        self.font_dirs: tuple[str, ...] | None = font_dirs_of(font_dirs)
        #: The default :attr:`Session.locale` of the sessions this toolbox makes.
        self.locale: Any = locale_of(locale)
        #: Whether the application gave :attr:`locale` (the data tools' user locale is only
        #: one it gave; the default never decides).
        self.locale_given = locale is not None
        # (as given: a tag alone gives the data tools its ways from the CLDR)
        self._data_locale: Any = locale
        #: The data tools' folder (:mod:`.data`); ``None``: no data tools.
        self.data_dir: Any = None if data_dir is None else os.fspath(data_dir)
        #: The default :attr:`Session.numbers` of the sessions this toolbox makes.
        self.numbers: NumberRules = rules_of(numbers)
        #: The default roles of the sessions, definitions and prompt (:data:`~.registry.ROLES`).
        self.roles: tuple[str, ...] = role_set(roles)
        self._workers = default_workers() if workers is None else workers
        self._start_method = start_method
        self._prewarm = prewarm
        if isinstance(runner, str) and runner not in RUNNERS:
            raise ArgumentError(f"runner is one of {RUNNERS}, or a runner object, "
                                f"not {runner!r}")
        #: ``"threads"`` when the application asked for :class:`~.worker.ThreadRunner`.
        self._runner_name = runner if isinstance(runner, str) else None
        self._pool: Any = None if isinstance(runner, str) else runner
        self._pool_lock = threading.Lock()
        # The libraries' typed refusals first, so the application's map may name a subclass
        # otherwise; the closest class in an exception's MRO wins.
        self._errors: dict[type[BaseException], Any] = dict(BASE_ERRORS)
        self._errors.update(error_map or {})
        self._warning_categories = tuple(category for fmt in self.formats.values()
                                         for category in fmt.warnings)
        # Phase 3 E1: the Rust host behind this toolbox, where it runs its sessions
        # (hosted.runs_on_host).
        self._hosting = hosted.Hosting(self) if hosted.runs_on_host(self) else None
        self._check_data_tools()
        for category in self._warning_categories:
            # Every occurrence reaches the collector, not only the first per location.  A
            # filter the application adds later for these categories takes precedence.
            warnings.filterwarnings("always", category=category)

    def _check_data_tools(self) -> None:
        """The data tools offered only with a ``data_dir`` and the Rust host; a ``data_dir``
        only where the host runs the sessions."""
        if self.data_dir is not None and self._hosting is None:
            raise ArgumentError("data_dir needs a format the Rust host holds: the data tools run on it")
        if not any(name.startswith("data_") for name in self.tools):
            return                              # (no data tool: the core need not be asked)
        names = hosted.data_tool_names()
        given = [name for name in self.tools if name in names]
        if given and (self.data_dir is None or self._hosting is None):
            raise ArgumentError(f"{given[0]} is a data tool, which needs Toolbox(data_dir=...), the folder its "
                                "exports' stores are built in, and a format the Rust host holds")

    # -- sessions and definitions ------------------------------------------------------------

    def session(self, *, clock: Clock | _dt.datetime | None = None, limits: Limits | None = None,
                on_output: Callable[[Output], None] | None = None,
                font_dirs: Any = _TOOLBOX_DEFAULT, locale: Any = _TOOLBOX_DEFAULT,
                roles: Any = _TOOLBOX_DEFAULT, numbers: Any = _TOOLBOX_DEFAULT,
                tools: Iterable[Any] | None = None) -> Session:
        """A new session.  ``font_dirs`` replaces the toolbox's :attr:`font_dirs` for this
        session (``None``: the renderers' default; ``[]``: no folders of the
        application's, ``OOXML_FONT_DIRS`` not read either); ``locale`` the toolbox's
        :attr:`locale` (``None``: en-US) -- one user's or client's own; ``roles`` the
        toolbox's :attr:`roles` (``None``: all), to match the definitions sent for it;
        ``numbers`` the toolbox's :attr:`numbers` (``None``: the defaults).  ``clock``: the
        time the session's writes are dated by (a ``datetime``: fixed; see :class:`Session`).
        ``tools``: what the application sends the session's model, read as
        :meth:`system_prompt` reads it, so that a refusal on the Rust host names no other
        tool as its way out; ``None``: every tool of the toolbox."""
        if self._hosting is not None:
            sent = None if tools is None else [tool.name for tool in self._sent(tools)]
            given = locale is not _TOOLBOX_DEFAULT and locale is not None
            own = self.locale_given if locale is _TOOLBOX_DEFAULT else given
            return self._hosting.session(
                data_locale=(self._data_locale if locale is _TOOLBOX_DEFAULT else locale) if own else None,
                clock=clock, limits=limits or self.limits, on_output=on_output,
                font_dirs=self.font_dirs if font_dirs is _TOOLBOX_DEFAULT else font_dirs,
                locale=self.locale if locale is _TOOLBOX_DEFAULT else locale,
                roles=self.roles if roles is _TOOLBOX_DEFAULT else roles,
                numbers=self.numbers if numbers is _TOOLBOX_DEFAULT else numbers, tools=sent)
        return Session(clock=clock, limits=limits or self.limits,
                       on_output=on_output,
                       font_dirs=self.font_dirs if font_dirs is _TOOLBOX_DEFAULT else font_dirs,
                       locale=self.locale if locale is _TOOLBOX_DEFAULT else locale,
                       roles=self.roles if roles is _TOOLBOX_DEFAULT else roles,
                       numbers=self.numbers if numbers is _TOOLBOX_DEFAULT else numbers)

    def tool_named(self, name: Any, notes: list[str] | None = None, *,
                   aliases: bool = True) -> Any:
        """The tool name ``name`` stands for: itself; the name after the last dot when a
        model wrote a namespace before a tool's name (``functions.ppt_set_text``, the
        prefix OpenAI's APIs show a model; a Responses group's ``charts.edit_chart``) -- no
        tool name has a dot; and with ``aliases``, the one tool whose name says the same in
        other words (:func:`.hints.tool_alias`: ``word_replace_text`` for
        ``replace_text``, ``x_insert_picture`` for ``x_add_picture``), with a namespace or
        without.  ``notes`` gets a line for each name read as another.  The calls a
        provider sends, a ``batch``'s and a ``read_batch``'s ops are read the same way
        (round 40, R44); a name that is none of these is returned as it is."""
        if not isinstance(name, str) or name in self.tools:
            return name
        bare = name.rsplit(".", 1)[1] if "." in name else name
        if bare in self.withdrawn:      # refused with its way out (_no_tool), not read as another
            return bare
        meant = bare if bare in self.tools else \
            tool_alias(bare, self.tools, self.tool_hints) if aliases else None
        if meant is None:
            return name
        if notes is not None:
            notes.append(f"tool {name!r} read as {meant!r}")
        return meant

    def tool(self, name: str, notes: list[str] | None = None,
             roles: Sequence[str] | None = None) -> Tool:
        """The tool ``name`` names (:meth:`tool_named`); ``invalid_arguments`` otherwise,
        naming the tool (and action) it most likely means (:meth:`_no_tool`)."""
        name = self.tool_named(name, notes)
        if name not in self.tools:
            raise self._no_tool(name, roles)
        return self.tools[name]

    def _no_tool(self, name: Any, roles: Sequence[str] | None) -> ToolError:
        """``refused`` for a withdrawn tool (:attr:`withdrawn`: ``details.not_supported`` and
        its way out); otherwise ``invalid_arguments`` for a name that is no tool: the tools,
        and their actions, it most likely means (:func:`.hints.tool_hints`: ``x_add_chart``, ``edit_chart``
        with action ``add``), else the names close to it -- of ``roles``' tools (all
        without).  A hint outside the roles is named with the role it needs, never in
        ``valid_options``."""
        bare = str(name).rsplit(".", 1)[-1]        # a namespace is no part of the likeness
        if bare in self.withdrawn:
            return ToolError("refused", f"{bare} is withdrawn until the Rust session has it; {self.withdrawn[bare]}",
                             details={"not_supported": f"{bare} (withdrawn)"})
        roles = tuple(ROLES if roles is None else roles)
        tools = [tool for tool in self.tools.values() if tool.roles & set(roles)]
        found = tool_hints(name, self.tools, self.tool_hints)
        usable = [hint for hint in found if self._hint_role(hint, roles) is None]
        near = difflib.get_close_matches(bare, [tool.name for tool in tools], 5, 0.5)
        message = f"no tool {name!r}"
        if usable:
            message += ": use " + ", or ".join(str(hint) for hint in usable)
        elif found:
            message += (f": {found[0]} does that, and needs the "
                        f"{self._hint_role(found[0], roles)} role; this session has "
                        f"{', '.join(roles)}")
        elif near:
            message += "; the nearest: " + ", ".join(near[:3])
        barred = {hint.tool for hint in found} - {hint.tool for hint in usable}
        options = list(dict.fromkeys([hint.tool for hint in usable]
                                     + [name for name in near if name not in barred]))[:5]
        if not options and not found:
            options = sorted(tool.name for tool in tools)
        return ToolError("invalid_arguments", message, valid_options=options)

    def _hint_role(self, hint: Any, roles: Sequence[str]) -> str | None:
        """The role a hint's call needs that ``roles`` lack; ``None`` when they have it."""
        tool = self.tools[hint.tool]
        if hint.action is None:
            if tool.roles & set(roles):
                return None
            return sorted(tool.roles, key=lambda role: (role != EDIT, role))[0]
        needed = tool._action_role(hint.action)
        return None if needed == ANY_ROLE or needed in roles else needed

    def select(self, groups: str | Iterable[str] | None = None, *,
               roles: str | Iterable[str] | None = _TOOLBOX_DEFAULT) -> list[Tool]:
        """The tools to send: all (``None`` or ``"all"``), or core plus the named groups;
        of those, the ones in the toolsets of ``roles`` (default the toolbox's), each
        offering only the roles' actions, a reviewer's main tools in the core of a role set
        without ``edit`` (:meth:`Tool.for_roles`)."""
        roles = self.roles if roles is _TOOLBOX_DEFAULT else role_set(roles)
        sent = [tool for tool in (tool.for_roles(roles) for tool in self.tools.values())
                if tool is not None]
        if groups is None or groups == "all":
            return sent
        wanted = {CORE} | ({groups} if isinstance(groups, str) else set(groups))
        unknown = wanted - {tool.group for tool in self.tools.values()} - {CORE}
        if unknown:
            raise ArgumentError(f"unknown group(s) {sorted(unknown)}")
        return [tool for tool in sent if tool.group in wanted]

    def definitions(self, provider: str = "anthropic", *,
                    groups: str | Iterable[str] | None = None, defer: bool | None = None,
                    roles: str | Iterable[str] | None = _TOOLBOX_DEFAULT,
                    **options: Any) -> list[dict[str, Any]]:
        """Provider-ready tool definitions: ``anthropic``, ``openai-responses`` or
        ``openai-chat``.

        ``groups`` picks what is sent: ``None`` or ``"all"`` for every tool, or the core
        plus the named groups.  ``defer`` loads the non-core tools on demand through the
        provider's tool search: on Claude ``defer_loading`` and the BM25 search tool, with
        ``cache_control`` on the last core tool; on the Responses API each group a
        ``namespace`` with ``defer_loading``, and ``tool_search``.  By default it is on when
        every tool is sent to a provider that has tool search, and off when the application
        picked groups.  Chat Completions has no tool search: pick groups there.  Other
        options go to the adapter (``cache``, ``strict``, ``namespaces``).

        ``roles`` (default the toolbox's :attr:`roles`) sends only the tools of those
        roles, a mixed tool with only their actions in its ``action`` enum: the core is
        the core tools of the roles, and for a role set without ``edit`` its reviewing
        tools too (:attr:`Tool.review_core`: comments).  All roles is every tool, as
        without roles.
        """
        tools = self.select(groups, roles=roles)
        everything = groups is None or groups == "all"
        if defer is None:
            defer = everything and provider in ("anthropic", "openai-responses")
        if provider == "anthropic":
            options.setdefault("strict_first", self.strict_first)
            options["defer"] = defer
        elif provider == "openai-responses":
            options.setdefault("groups", self.groups.values())
            options.setdefault("namespaces", defer)
            options["defer"] = defer
        elif defer:
            options["defer"] = defer
        return adapters.definitions_for(provider, tools, **options)

    def allowed_tools(self, groups: str | Iterable[str] | None = None, *,
                      provider: str = "openai-responses",
                      roles: str | Iterable[str] | None = _TOOLBOX_DEFAULT) -> dict[str, Any]:
        """An OpenAI ``tool_choice`` limiting calls to the core and ``groups`` (of the
        ``roles``' tools), while the ``tools`` sent (and so the cache) stay the same: for an
        application that sends every definition without tool search and narrows by turn."""
        names = [tool.name for tool in self.select(groups, roles=roles)]
        return adapters.openai_allowed_tools(names, chat=provider == "openai-chat")

    def system_prompt(self, *, extra: str | None = None,
                      roles: str | Iterable[str] | None = _TOOLBOX_DEFAULT,
                      tools: Iterable[Any] | None = None,
                      groups: str | Iterable[str] | None = None) -> str:
        """The shared fragment, each format's fragment, the role line of ``roles`` (default
        the toolbox's; a role set without ``edit`` is told it reviews, and that it may comment
        where a tool places comments, :func:`.prompts.role_line`; one with ``edit`` gets no
        line), then the application's ``extra``.

        Where a tool places comments, or settles tracked changes, is decided over the tools
        sent: ``tools`` -- what the application sends, as names, :class:`Tool` objects or
        the definitions themselves (any provider's; a name the toolbox does not have, an
        application's own tool or a tool search, says nothing) -- or ``groups``, the
        same as :meth:`definitions`' with the same ``roles`` (one or the other).  Neither:
        over the whole toolbox, as before.

        So are the fragments (round 64, F1): a format's, and the shared fragment's lines about
        documents (:data:`.prompts.SYSTEM`), only where a tool of the format's own is sent --
        one with a handler for its kind that is no shared tool; without any, the shared
        fragment is :data:`.prompts.GENERAL`.  The data tools' fragment
        (:data:`.prompts.DATA`) where a data tool is sent."""
        roles = self.roles if roles is _TOOLBOX_DEFAULT else role_set(roles)
        if tools is not None and groups is not None:
            raise ArgumentError("system_prompt takes tools or groups, not both: groups for the "
                                "definitions(groups=...) sent, tools for any other set")
        if groups is not None:
            sent = [self.tools[tool.name] for tool in self.select(groups, roles=roles)]
        elif tools is not None:
            sent = self._sent(tools)
        else:
            sent = list(self.tools.values())
        # Comments are what a resolver acts on, tracked changes what accept settles: a tool
        # with a resolve (accept) action has them.
        comments = any(_needs(tool, RESOLVE) for tool in sent)
        tracked = any(_needs(tool, ACCEPT) for tool in sent)
        # read_batch is named where it is sent, and a role set has it (round 32, R15).
        reads = any(tool.name == "read_batch" and tool.roles & set(roles) for tool in sent)
        # Round 64 (F1): a format's fragment, and the shared fragment's document lines, only
        # where one of the format's own tools is sent; the data tools' where one of them is.
        fragments = [fmt.prompt for fmt in self.formats.values() if _offers_own(sent, fmt.kind)]
        named = [tool.name for tool in sent if tool.name.startswith("data_")]
        if named and set(named) & set(hosted.data_tool_names()):
            fragments.append(prompts.DATA)
        documents = any(_offers_own(sent, kind) for kind in self.formats)
        return prompts.system_prompt(*fragments, extra=extra, roles=roles, comments=comments,
                                     tracked=tracked, reads=reads, documents=documents)

    def _sent(self, tools: Iterable[Any]) -> list[Tool]:
        """The toolbox's tools among ``tools``: names, :class:`Tool` objects (an
        application's own, not in the toolbox, as it is) or provider definitions -- an
        Anthropic or Responses function, a Chat Completions ``function``, a Responses
        ``namespace`` of them.  What names none of the toolbox's tools is left out."""
        if isinstance(tools, (str, Mapping, Tool)):
            tools = [tools]
        found: dict[str, Tool] = {}
        stack = list(tools)[::-1]
        while stack:
            item = stack.pop()
            if isinstance(item, Tool):
                found.setdefault(item.name, self.tools.get(item.name, item))
                continue
            if isinstance(item, Mapping):
                if item.get("type") == "namespace":
                    stack.extend(list(item.get("tools") or [])[::-1])
                    continue
                function = item.get("function")
                item = function.get("name") if isinstance(function, Mapping) \
                    else item.get("name")
                if not isinstance(item, str):
                    continue        # a definition of no tool of its own: a tool search
            if not isinstance(item, str):
                raise ArgumentTypeError(f"the tools sent are names, Tool objects or "
                                        f"definitions, not {type(item).__name__}")
            name = self.tool_named(item, aliases=False)    # the application's own names
            if name in self.tools:
                found.setdefault(name, self.tools[name])
        return list(found.values())

    def render_result(self, provider: str, result: Result, call_id: str, *,
                      images: str | None = None, detail: str | None = None) -> Any:
        """One result as the provider wants it (for Chat Completions, and for the Responses
        API with ``images="message"``: a list).  ``images`` and ``detail`` are OpenAI's:
        :func:`~.adapters.openai_responses_items`."""
        limit = self.limits.max_result_chars
        if provider == "anthropic" and images is None and detail is None:
            return adapters.anthropic_tool_result(result, call_id, limit=limit)
        if provider == "openai-responses" and images in (None, "output"):
            return adapters.openai_function_call_output(result, call_id, limit=limit,
                                                        detail=detail or "auto")
        return adapters.results_for(provider, [(call_id, result)], limit=limit,
                                    images=images, detail=detail)

    def render_results(self, provider: str, results: Sequence[tuple[str, Result]], *,
                       images: str | None = None, detail: str | None = None) -> Any:
        """One assistant turn's results, in call order, as the provider wants them.  On the
        Responses API ``images="message"`` puts the images in a user message after the
        outputs instead of in them; ``detail`` sets OpenAI's image detail."""
        return adapters.results_for(provider, results, limit=self.limits.max_result_chars,
                                    images=images, detail=detail)

    # -- running calls -----------------------------------------------------------------------

    @property
    def pool(self) -> Any:
        """What runs CPU-bound work: the :class:`~.worker.WorkerPool`, made when first
        needed, or the ``runner`` the application gave."""
        with self._pool_lock:
            if self._pool is None:
                if self._runner_name == "threads" and not gil_enabled():
                    self._pool = ThreadRunner(
                        max(1, self._workers),
                        start_timeout=self.limits.worker_start_timeout,
                        max_abandoned=self.limits.max_abandoned_threads)
                else:
                    if self._runner_name == "threads":
                        _warn_threads_gil()
                    self._pool = WorkerPool(self._workers, start_method=self._start_method,
                                            start_timeout=self.limits.worker_start_timeout)
                    self._pool.render_workers = self.limits.render_workers
                if self._prewarm:
                    self._pool.warm()
            return self._pool

    @property
    def parallelism(self) -> int:
        """How many tasks the pool runs at once: its ``size`` (1 in-process, or for a
        runner that says nothing)."""
        pool = self.pool
        if getattr(pool, "in_process", False):
            return 1
        size = getattr(pool, "size", 1)
        return max(1, size) if isinstance(size, int) else 1

    def warm(self, *, wait: bool = False) -> None:
        """Start the worker processes now, in the background -- at the application's start,
        say, so no call waits for a cold worker; ``wait`` returns once they are ready.  A runner without ``warm``
        is left as it is."""
        pool = self.pool
        warm = getattr(pool, "warm", None)
        if warm is not None:
            warm(wait=wait)

    def close(self) -> None:
        with self._pool_lock:
            pool, self._pool = self._pool, None
        if pool is not None:
            pool.close()

    def __enter__(self) -> "Toolbox":
        return self

    def __exit__(self, *exc: Any) -> None:
        self.close()

    def dispatch(self, session: Session | SessionView, name: str, arguments: Any, *,
                 roles: str | Iterable[str] | None = None,
                 context: Mapping[str, Any] | None = None) -> Result:
        """Run one call and return its result; never raises for the model's mistakes.

        ``session`` is a session or a view of one (:meth:`Session.view`), whose roles the
        call is held to and whose context its handlers see (:attr:`Call.caller`).
        ``roles`` narrows them for this call alone, ``context`` adds to the context: what a
        view does, per call.  Roles the session (view) does not have are a ``ValueError``
        -- the application's mistake, not the model's -- and so is a ``session`` that is
        neither a :class:`Session` nor a :class:`SessionView` (a wrapper around one): a
        ``TypeError`` that says to pass ``session.view(roles=..., context={...})``.

        In a worker process that is still starting -- a main module with no ``__main__``
        guard, imported again there -- it stops that process instead (see
        :mod:`.worker`): the program's work does not run once more in each worker."""
        refuse_while_bootstrapping()
        _require_session(session)
        if self._hosting is not None and _on_host(session):
            return self._hosting.dispatch(session, name, arguments, roles=roles, context=context)
        return self._dispatch(session, name, arguments, roles=roles, context=context)

    def _dispatch(self, session: Session | SessionView, name: str, arguments: Any, *,
                  roles: str | Iterable[str] | None = None,
                  context: Mapping[str, Any] | None = None) -> Result:
        """:meth:`dispatch` of a call that runs here: an application's own tool's (decision
        D1), which names no document."""
        refuse_while_bootstrapping()
        session, roles, caller = _caller(session, roles, context)
        started = time.perf_counter()
        clock = CallClock()         # round 58: Result.timing
        doc_ids: list[str] = []
        clean: Any = arguments
        notes: list[str] = []       # aliases read: warnings first
        try:
            tool = self.tool(name, notes, roles)
            name = tool.name
            _check_role(tool, None, roles)
            clean = self._arguments(tool, arguments, notes, roles=roles)
            _check_role(tool, clean, roles)
            if tool.composite:
                raise ToolError(
                    "refused", f"{tool.name} runs on the Rust host, which holds the documents its "
                    "ops change or read; this toolbox has no format the host holds: call each tool "
                    "on its own", details={"not_supported": f"{tool.name} without a document format"})
            doc_ids = tool.doc_ids(clean)
            session.held_in_python(tool, doc_ids)
            clean = self._sources(session, tool, clean)
            result = self._run(session, tool, clean, roles=roles, caller=caller)
        except ToolError as error:
            result = Result.failure(error)
        except Exception as exc:  # noqa: BLE001 -- the model gets an error result
            result = Result.failure(self.map_exception(exc))
        result.warnings[:0] = notes
        result.tool = name
        result.duration = time.perf_counter() - started
        result.timing = clock.timing()
        self._record(session, name, doc_ids, clean, result, roles, caller)
        return result

    def dispatch_many(self, session: Session | SessionView, calls: Sequence[tuple[str, Any]],
                      *, max_workers: int = 8, roles: str | Iterable[str] | None = None,
                      context: Mapping[str, Any] | None = None) -> list[Result]:
        """Run one turn's calls, results in call order.  ``session``, ``roles`` and
        ``context`` as for :meth:`dispatch`, for every call.  On the Rust host
        (:mod:`.hosted`) calls on different documents run at once, and reads of one document
        side by side; a toolbox of an application's own tools alone runs them in the order
        given (``max_workers`` is the host's)."""
        refuse_while_bootstrapping()
        _require_session(session)
        if self._hosting is not None and _on_host(session):
            return self._hosting.dispatch_many(session, calls, max_workers=max_workers, roles=roles,
                                               context=context)
        return [self._dispatch(session, name, arguments, roles=roles, context=context)
                for name, arguments in calls]

    def _arguments(self, tool: Tool, arguments: Any, notes: list[str] | None = None,
                   comments: list[dict[str, Any]] | None = None,
                   roles: Sequence[str] | None = None) -> dict[str, Any]:
        """The call's arguments, parsed, aliases read (``notes`` gets a line for each) and
        validated: ``invalid_arguments`` otherwise.  A batch's ops' ``comment`` and
        ``note`` are taken out first, to ``comments`` (:func:`_op_comments`)."""
        notes = notes if notes is not None else []
        if isinstance(arguments, (str, bytes)):
            try:
                arguments = json.loads(arguments or "{}")
            except ValueError as exc:
                raise ToolError("invalid_arguments", f"the arguments are not JSON: {exc}") from None
        if arguments is None:
            arguments = {}
        if tool.composite:
            arguments = _op_comments(arguments, comments if comments is not None else [])
        arguments = _aliased(tool, arguments, notes)
        arguments = _defaulted(tool, arguments, notes)
        arguments = _json_strings(tool.schema, arguments)
        try:
            clean = validate_call(tool.schema, arguments, notes)
        except CallError as exc:
            message = exc.message
            if exc.field == "action" and isinstance(arguments, Mapping):
                message = self._action_message(tool, arguments.get("action"), message, roles)
            if exc.field == "key" and tool.mutates:
                message = (f"{tool.name} takes no key: a retry key is for the tools that "
                           "create something, so a repeat makes nothing twice; this one is "
                           "safe to repeat as it is -- resend without key")
            raise ToolError("invalid_arguments", message, field=exc.field,
                            valid_options=exc.valid_options) from None
        for group in tool.exactly_one:
            given = [name for name in group if name in clean]
            if len(given) != 1:
                raise ToolError("invalid_arguments",
                                f"give exactly one of {', '.join(group)}"
                                + (f"; got {', '.join(given)}" if given else ""),
                                field=given[1] if len(given) > 1 else group[0],
                                valid_options=list(group))
        return clean

    def _action_message(self, tool: Tool, value: Any, message: str,
                        roles: Sequence[str] | None) -> str:
        """The message for an ``action`` ``tool`` lacks: the action of its own it means with
        a verb read (``add_row``: ``insert_row``), else the other tools that have it, of
        ``roles`` (:func:`.hints.action_hints`); the validator's message otherwise."""
        own, found = action_hints(tool, value, self.tools, self.tool_hints)
        base = message.split("; did you mean", 1)[0]
        if own is not None:
            return f"{base}; did you mean {own!r}?"
        usable = [hint for hint in found
                  if self._hint_role(hint, tuple(ROLES if roles is None else roles)) is None]
        if not usable:
            return message
        return f"{base}; use " + ", or ".join(map(str, usable))

    def _run(self, session: Session, tool: Tool, arguments: dict[str, Any], *,
             roles: Sequence[str] = ROLES, caller: Mapping[str, Any] = NO_CONTEXT) -> Result:
        """One call of an application's own tool, its arguments validated."""
        handler = tool.handler_for(None)
        if handler is None:
            raise ToolError("invalid_arguments", f"{tool.name} needs a document, and this session holds none",
                            valid_options=sorted(k for k in tool.handlers if k))
        context = _context(roles, caller)
        with collect_warnings() as caught:
            call = Call(self, session, tool, dict(arguments), context)
            self._with_datasets(tool, call.arguments, call)
            arguments = self._with_facts(tool, dict(call.arguments), call)
            returned = handler(call, **arguments)
            result = _as_result(returned, call.result)
            _report_facts(call, result)
            if not result.ok:
                result.datasets = []
            else:
                self._keep_datasets(session, context, result)
        result.warnings.extend(caught)
        return result

    @staticmethod
    def _with_datasets(tool: Tool, arguments: Mapping[str, Any], call: Call) -> None:
        """Check every ``d:<id>`` in a declared dataset or source argument names a dataset:
        one this call defined, or the session's.  The value is left as it is."""
        if not tool.datasets and not tool.sources:
            return
        used = call.context.datasets_used

        def resolve(value: Any, where: str) -> Any:
            if isinstance(value, str) and value.startswith(DATASET_PREFIX):
                entry = call.dataset(value, field=where)
                used.setdefault(entry.id, entry)
            return value

        for path in (*tool.datasets, *tool.sources):
            _walk(arguments, path.split("."), "", resolve)

    @staticmethod
    def _with_facts(tool: Tool, arguments: dict[str, Any], call: Call) -> dict[str, Any]:
        """``arguments`` with every reference in a declared text (``Tool.facts``) replaced
        by the value it names, escaped ones unescaped; ``call.facts`` says what was written
        where.  Refused whole when one names no single value."""
        if not tool.facts:
            return arguments
        known = [DATASET_PREFIX]
        ids: dict[str, list[str]] = {}

        def expand(text: str, where: str) -> str:
            if "{{" not in text:
                return text
            if "datasets" not in ids:
                # Round 50: braces shaped like a reference that names no source are refused
                # with the nearest one (textfacts.misread), which reads the dataset ids.
                ids["datasets"] = list(dict.fromkeys(
                    [*call.context.datasets, *(entry.id for entry in call.session.dataset_entries())]))
            written, found = textfacts.expand(
                text, where, known, lambda address, at: call.fact(address, field=at),
                datasets=ids["datasets"])
            call.facts.extend(found)
            return written

        for path in tool.facts:
            arguments = textfacts.walk_texts(arguments, path.split("."), "", expand)
        call.arguments = arguments
        return arguments

    @staticmethod
    def _sources(session: Session, tool: Tool, arguments: dict[str, Any]) -> dict[str, Any]:
        """``arguments`` with every declared source checked to be a dataset (``d:``), or
        refused with the datasets there are (:meth:`_source_refiner`): the Rust host holds
        every document, and an application's tool reads none.  ``""`` -- a strict decoder's
        placeholder for a source not given -- is left for the handler."""
        if not tool.sources:
            return arguments
        refine = Toolbox._source_refiner(session, tool, arguments)

        def resolve(value: Any, where: str) -> Any:
            if not isinstance(value, str) or not value or value.startswith(DATASET_PREFIX):
                return value
            try:
                qualify(value, {}, {}, field=where)
            except ToolError as error:
                raise refine(error, value, where) from None
            return value

        for path in tool.sources:
            arguments = _walk(arguments, path.split("."), "", resolve)
        return arguments

    @staticmethod
    def _source_refiner(session: Session, tool: Tool, arguments: Mapping[str, Any],
                        datasets: Iterable[str] = ()) -> Callable[..., ToolError]:
        """Round 56 (R120): ``refine(error, value, where, fact=False)``, the refusal of a
        source value that names no dataset (:func:`.sources.refusal`): the datasets there
        are offered (``datasets``: the ids this call defined too), and the call with the one
        there is, when there is one and ``where`` is a top-level argument.  ``fact``:
        ``value`` is a reference's address in a text (``{{t:stock/#1/count}}``)."""
        batch = list(datasets)

        def refine(error: ToolError, value: str, where: str | None,
                   fact: bool = False) -> ToolError:
            def call(address: str) -> dict[str, Any] | None:
                if not where or where not in arguments:
                    return None
                meant = {key: value for key, value in arguments.items()
                         if value is not None and value != ""}
                return {"tool": tool.name, "arguments": {**meant, where: address}}

            return refusal(error, value, session, field=where, datasets=batch,
                           call=None if fact else call, fact=fact)

        return refine

    @staticmethod
    def _keep_datasets(session: Session, context: CallContext, result: Result) -> None:
        """Keep the datasets a call defined; warn about the stale ones it defined or
        named."""
        session.keep_datasets(list(context.datasets.values()))
        named = {**context.datasets_used, **context.datasets}
        for entry in named.values():
            if entry.stale:
                result.warnings.append(_stale_warning(entry))

    # -- results -------------------------------------------------------------------------

    def map_exception(self, exc: BaseException) -> ToolError:
        """A library exception as an error code, with its valid options when known: the
        closest class in its MRO that :data:`BASE_ERRORS` or the application's
        ``error_map`` name; else a :class:`LimitError` is ``limit``, a
        ``TimeoutError`` ``timeout``, a ``KeyError`` or ``IndexError`` ``not_found``, any
        other ``ValueError`` ``unit``, and anything else ``internal``, logged."""
        for cls in type(exc).__mro__:
            if cls in self._errors:
                mapping = self._errors[cls]
                code, options = (mapping, None) if isinstance(mapping, str) else mapping
                valid = list(options(exc)) if options else []
                return ToolError(code, _message(exc), valid_options=valid)
        if isinstance(exc, LimitError):
            return ToolError("limit", _message(exc), details=exc.details)
        if isinstance(exc, TimeoutError):
            return ToolError("timeout", _message(exc))
        if isinstance(exc, (KeyError, IndexError)):
            return ToolError("not_found", _message(exc))
        if isinstance(exc, ValueError):
            return ToolError("unit", _message(exc))
        logger.exception("unexpected %s in a tool call", type(exc).__name__, exc_info=exc)
        return ToolError("internal", f"{type(exc).__name__}: {_message(exc)}")

    def _record(self, session: Session, name: str, doc_ids: list[str], arguments: Any,
                result: Result, roles: Sequence[str] = ROLES,
                caller: Mapping[str, Any] = NO_CONTEXT) -> None:
        loggable = arguments if isinstance(arguments, Mapping) else {"raw": str(arguments)}
        record = CallRecord(
            tool=name, docs=list(doc_ids), digest=digest(loggable), shape=shape(loggable),
            ok=result.ok, code=result.error.code if result.error else None,
            summary=result.summary, duration=result.duration, version=result.version,
            arguments=dict(loggable) if self.log_arguments else None,
            roles=list(roles) if tuple(roles) != tuple(session.roles) else None,
            context=dict(caller) if caller else None)
        session.log.append(record)
        if logger.isEnabledFor(logging.INFO):
            log_call(record)
        if result.error is not None and result.error.code == "internal":
            log_internal(record, result.error.message, result.error.details.get("trace"))


#: The codes of the libraries' typed refusals (:mod:`ooxml_edit.errors`), in every format:
#: a value the library refuses is ``invalid_arguments``, one out of its range or in the
#: wrong unit ``unit``.  The application's ``error_map`` may map a subclass otherwise.
BASE_ERRORS: dict[type[BaseException], str] = {
    ArgumentError: "invalid_arguments",
    UnitError: "unit",
}

#: The keys of a batch op a model writes about the op, never run (round 9, N4).
OP_COMMENTS = ("comment", "note")

#: The longest comment the call log keeps, in characters.
MAX_COMMENT = 500


def _op_comments(arguments: Any, comments: list[dict[str, Any]]) -> Any:
    """A batch's arguments with each op's ``comment`` and ``note`` taken out, unsent: a
    model's words about its op (``"fix title"``), which change nothing.  Each op's go to
    ``comments`` (``{"op": 3, "comment": "fix title"}``), for the call log -- a value that
    is not a string as its JSON, at most :data:`MAX_COMMENT` characters each."""
    ops = arguments.get("ops") if isinstance(arguments, Mapping) else None
    if not isinstance(ops, list):
        return arguments
    kept = []
    for index, op in enumerate(ops):
        if isinstance(op, Mapping) and any(key in op for key in OP_COMMENTS):
            said = {key: _comment_text(op[key]) for key in OP_COMMENTS
                    if op.get(key) is not None}
            if said:
                comments.append({"op": index, **said})
            op = {key: value for key, value in op.items() if key not in OP_COMMENTS}
        kept.append(op)
    return {**arguments, "ops": kept}


def _comment_text(value: Any) -> str:
    text = value if isinstance(value, str) else json.dumps(value, ensure_ascii=False,
                                                           default=str)
    return text if len(text) <= MAX_COMMENT else text[:MAX_COMMENT - 1] + "\u2026"


def _aliased(tool: Tool, arguments: Any, notes: list[str]) -> Any:
    """``arguments`` with every name in ``tool.aliases`` renamed to the tool's own, a note
    for each (``from_columns read as columns``; a nested one with its place,
    ``items[2].top read as space_before``).  An alias given with the name it stands for is
    refused: the call says one thing twice."""
    if not tool.aliases or not isinstance(arguments, Mapping):
        return arguments
    renamed: Any = dict(arguments)
    for alias, name in tool.aliases.items():
        *path, key = alias.split(".")
        if path:
            def rename(node: Any, where: str, key: str = key, name: Any = name) -> Any:
                return _renamed(node, key, name, where, notes)

            renamed = _walk(renamed, path, "", rename)
        else:
            renamed = _renamed(renamed, key, name, "", notes)
    return renamed


def _defaulted(tool: Tool, arguments: Any, notes: list[str]) -> Any:
    """``arguments`` with each required argument of ``tool.defaults`` it leaves out (or
    gives as null) set to its default, a note for each (``expect not given: read as
    'one'``; round 50, R102)."""
    if not tool.defaults or not isinstance(arguments, Mapping):
        return arguments
    missing = {name: value for name, value in tool.defaults.items() if arguments.get(name) is None}
    if not missing:
        return arguments
    for name, value in missing.items():
        notes.append(f"{name} not given: read as {value!r}")
    return {**arguments, **missing}


def _renamed(node: Any, alias: str, name: Any, where: str, notes: list[str]) -> Any:
    """One object of the arguments (at ``where``) with ``alias`` read as ``name``."""
    if not isinstance(node, Mapping) or node.get(alias) is None:
        return node
    meant = name(node) if callable(name) else name
    if meant is None or meant == alias:
        return node
    field = f"{where}.{alias}" if where else alias
    if node.get(meant) is not None:
        raise ToolError("invalid_arguments", f"{alias} and {meant} say the same here; "
                        f"give {meant} only", field=field, valid_options=[meant])
    node = dict(node)
    node[meant] = node.pop(alias)
    notes.append(f"{field} read as {meant}")
    return node


def _require_session(session: Any) -> None:
    """Refuse a ``session`` that is neither a :class:`Session` nor a :class:`SessionView`
    (an object wrapping one): the view is how the toolbox knows who calls and what they may
    do, so nothing stands in for it.  The application's mistake, a ``TypeError`` with the way
    out -- one view per agent, its own words about the caller in ``context``."""
    if isinstance(session, (Session, SessionView)):
        return
    raise TypeError(
        f"tools are dispatched on a Session or a SessionView, not a {type(session).__name__}: "
        "pass session.view(roles=..., context={...}) -- its context reaches every handler of its "
        "calls as the caller -- instead of an object wrapping the session")


def _on_host(session: Session | SessionView) -> bool:
    """Whether ``session`` (a view's own) is the Rust host's (:mod:`.hosted`)."""
    base = session.session if isinstance(session, SessionView) else session
    return isinstance(base, hosted.HostedSession)


def _caller(session: Session | SessionView, roles: Any,
            context: Mapping[str, Any] | None) -> tuple[Session, tuple[str, ...],
                                                         Mapping[str, Any]]:
    """The session a dispatch runs on (a view's own), and the roles and context of its
    calls: the session's or view's, narrowed by ``roles`` and added to by ``context``.  A
    view's roles are checked against its session's again (narrowed since it was made)."""
    if isinstance(session, SessionView):
        base = session.session
        found, caller = narrowed(base.roles, NO_CONTEXT, session.roles, session.context)
    else:
        base, found, caller = session, tuple(session.roles), NO_CONTEXT
    found, caller = narrowed(found, caller, roles, context)
    return base, found, caller


def _context(roles: Sequence[str], caller: Mapping[str, Any]) -> CallContext:
    """A dispatch's :class:`CallContext`, with the roles and context of its calls."""
    context = CallContext()
    context.roles = tuple(roles)
    context.caller = caller
    return context


def _offers_own(sent: Iterable[Tool], kind: str) -> bool:
    """Whether ``sent`` holds a tool of the ``kind`` format's own: one with a handler for the
    kind that is no shared tool (``describe``, ``batch``... any format's)."""
    return any(kind in tool.handlers and tool.name not in SHARED_SPECS for tool in sent)


def _needs(tool: Tool, role: str) -> bool:
    """Whether some call of ``tool`` needs ``role`` itself (not every role's)."""
    return tool.base_role == role or role in tool.action_roles.values()


def _check_role(tool: Tool, arguments: Mapping[str, Any] | None, roles: Sequence[str], *,
                field: str | None = None) -> None:
    """Refuse a call outside ``roles``: with ``arguments`` ``None``, a tool in none of the
    roles' toolsets; else the call's own role (:meth:`Tool.role_of`)."""
    if arguments is None:
        if tool.roles & set(roles):
            return
        needed = sorted(tool.roles, key=lambda role: (role != EDIT, role))[0]
        action = None
    else:
        needed = tool.role_of(arguments)
        if needed == ANY_ROLE or needed in roles:
            return
        action = arguments.get("action") if isinstance(arguments.get("action"), str) else None
    if arguments is not None and tool.call_role is not None and tool.call_role(arguments):
        what = f"this {tool.name} call"     # its action's role is loaded, not this one's
    elif action and tool.actions:
        what = f"{tool.name} {action}"
    else:
        what = tool.name
    message = (f"{what} needs the {needed} role; this session has "
               f"{', '.join(roles)}. ")
    if needed == EDIT:
        message += ("Do not make the change: report it with the call that would make it "
                    "(tool and arguments).")
    elif needed == RESOLVE:
        message += "Leave the thread as it is and say it should be resolved."
    elif needed == ACCEPT:
        message += ("Leave the tracked changes as they are and say which should be accepted "
                    "or rejected.")
    else:
        message += "Reading needs the review role."
    allowed = tool.actions_for(roles) if action else []
    raise ToolError("refused", message, field=field or ("action" if action else None),
                    valid_options=allowed, details={"role": needed, "roles": list(roles)})


def _walk(node: Any, parts: list[str], where: str, resolve: Callable[[Any, str], Any]) -> Any:
    """``node`` with ``resolve(value, where)`` applied at the argument path ``parts``
    (``items[].target`` split at the dots), each value named by where it is."""
    if not parts:
        if isinstance(node, list):
            return [resolve(item, f"{where}[{i}]") for i, item in enumerate(node)]
        return resolve(node, where)
    part, rest = parts[0], parts[1:]
    many = part.endswith("[]")
    name = part[:-2] if many else part
    if not isinstance(node, Mapping) or name not in node:
        return node
    node = dict(node)
    path = f"{where}.{name}" if where else name
    if many and isinstance(node[name], list):
        if rest:
            node[name] = [_walk(item, rest, f"{path}[{i}]", resolve)
                          for i, item in enumerate(node[name])]
        else:
            node[name] = [resolve(item, f"{path}[{i}]") for i, item in enumerate(node[name])]
    else:
        node[name] = _walk(node[name], rest, path, resolve)
    return node


def _stale_warning(entry: DatasetEntry) -> str:
    if not entry._own_stale():
        # stale through another source it read (DatasetEntry.also): that one says why
        for other in entry.also:
            if other.stale:
                return f"{entry.address} is stale: {_stale_reason(other)} (a source it also read)"
    return f"{entry.address} is stale: {_stale_reason(entry)}"


def _stale_reason(entry: DatasetEntry) -> str:
    if not entry._own_stale():
        for other in entry.also:
            if other.stale:
                return _stale_reason(other)
    if entry.closed:
        return f"{entry.doc} changed after it was derived, before it was closed"
    if entry.version is not None and entry.source_version is not None \
            and entry.version != entry.source_version:
        return (f"{entry.doc} has changed since it was derived (version {entry.version}, now "
                f"{entry.source_version}); derive it again for current values")
    if entry.dataset.invalidated:
        return ("it was computed from formula values whose cache is invalidated "
                f"({(entry.dataset.cache or {})['invalidated']} cell(s)): they are as last "
                "saved, and nothing here recalculates; recalculate the source in its "
                "application, then derive it again")
    return (f"{entry.doc} was changed after it was derived in the same batch; derive it "
            "again for current values")


#: ``\v`` in JSON text, not itself escaped: no JSON escape, but what a model writes for U+000B.
_VERTICAL_TAB = re.compile(r"(?<!\\)((?:\\\\)*)\\v")


def _json_strings(schema: Mapping[str, Any], arguments: Any) -> Any:
    """``arguments`` with an array or object argument that came as a JSON string parsed.

    A model sometimes writes a non-strict tool's array as a string holding the JSON
    (``batch``'s ``ops: "[{...}]"``, a long ``items``), as the OpenAI APIs send a whole
    call's arguments.  Only a top-level property whose schema is an array or object, and
    only when the string parses to that type, is taken; anything else is left for the
    validator to refuse.  Inside such a string a model writes a line break as ``\\v``, which
    JSON has no escape for: it is read as U+000B, the line break the text tools take."""
    if not isinstance(arguments, Mapping):
        return arguments
    properties = schema.get("properties") or {}
    fixed = None
    for name, value in arguments.items():
        kind = (properties.get(name) or {}).get("type")
        if kind not in ("array", "object") or not isinstance(value, str):
            continue
        text = value.strip()
        if not text.startswith("[" if kind == "array" else "{"):
            continue
        try:
            parsed = json.loads(text)
        except ValueError:
            try:
                parsed = json.loads(_VERTICAL_TAB.sub(r"\1\\u000b", text))
            except ValueError:
                continue
        if isinstance(parsed, list if kind == "array" else dict):
            fixed = dict(arguments) if fixed is None else fixed
            fixed[name] = parsed
    return arguments if fixed is None else fixed


def _message(exc: BaseException) -> str:
    if isinstance(exc, KeyError) and exc.args:
        return str(exc.args[0])
    return str(exc) or type(exc).__name__


def _report_facts(call: Call, result: Result) -> None:
    """The values a call wrote for references, in its result's ``data.facts``: each
    reference, the text written and its sources."""
    if not call.facts or not result.ok:
        return
    said = textfacts.briefs(call.facts)
    if result.data is None:
        result.data = {"facts": said}
    elif isinstance(result.data, dict) and "facts" not in result.data:
        result.data["facts"] = said


def _as_result(returned: Any, built: Result) -> Result:
    if isinstance(returned, Result):
        returned.images = built.images + returned.images
        returned.warnings = built.warnings + returned.warnings
        returned.refs = {**built.refs, **returned.refs}
        returned.datasets = list(dict.fromkeys(built.datasets + returned.datasets))
        return returned
    if returned is not None:
        built.data = returned
    return built


# -- warnings, per thread ----------------------------------------------------------------------

_local = threading.local()
_install_lock = threading.Lock()


def _route(message: Any, category: Any, filename: str, lineno: int, file: Any = None,
           line: Any = None) -> None:
    stack = getattr(_local, "collectors", None)
    if stack:
        stack[-1].append(f"{category.__name__}: {message}")
        return
    _route.previous(message, category, filename, lineno, file, line)  # type: ignore[attr-defined]


@contextmanager
def collect_warnings() -> Iterator[list[str]]:
    """Collect the warnings raised in this thread into a list, instead of printing them.

    ``warnings.catch_warnings`` is process-wide and not thread-safe; this routes through
    one hook that looks up the current thread's collector, so concurrent calls on
    different documents each get their own warnings.
    """
    with _install_lock:
        if warnings.showwarning is not _route:
            _route.previous = warnings.showwarning  # type: ignore[attr-defined]
            warnings.showwarning = _route
    stack = getattr(_local, "collectors", None)
    if stack is None:
        stack = _local.collectors = []
    caught: list[str] = []
    stack.append(caught)
    try:
        yield caught
    finally:
        stack.pop()

