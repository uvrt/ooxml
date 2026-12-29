"""The Rust host behind the :class:`~.dispatch.Toolbox` (Phase 3, E1): the facade's Rust path.

The Rust core's Python module (``ooxml_core``) is internal (decision D6): the facade reaches it
here, and a format library through this module's :func:`rust_host`, :func:`tool_specs`,
:func:`host_tools`, :func:`check_settings`, :func:`open_refusal` and :func:`user_font_dirs` (a format's tool
definitions from the host's specs: :func:`tool_of`); an application through the
:class:`~.dispatch.Toolbox`, its sessions (the live view: :meth:`HostedSession.live_view` and
:meth:`HostedSession.page_svg`; the changes feed: :meth:`HostedSession.changes`) and
:mod:`ooxml_edit.chunks`.

A format whose documents the Rust host holds says so with :attr:`~.session.DocumentFormat.host`
(a format library's): an object with

- ``kind``: the kind of its documents;
- ``settings(font_dirs) -> dict``: the application's settings of its format, as the core's
  ``Host`` takes them by keyword (each format's own names; ``assets``, the application's asset
  catalogue, which one host holds for every format that offers it), for the font folders of
  the host's sessions (the toolbox's, or a session's own; ``None``: ``OOXML_FONT_DIRS``);
- ``pages(font_dirs, locale) -> PageSetup | None``: what documents are laid out with for
  font folders and a locale (the toolbox's, or a session's own); ``None`` for a format that
  takes no page setup (one that lays out nothing, or that the host lays out with the font
  folders its ``settings`` give);
- ``catalogue() -> Sequence[str]``: the names of the host's tools that format offers;
- ``opened(session, doc)``: what the format says of a document the application opened (a
  warning), given the host's session and its id.

A toolbox that :func:`runs_on_host` makes one :class:`Hosting`: one host per
toolbox (decision D7; one per other set of limits, font folders or locale a session is given),
made with every hosted format's settings (:class:`HostMakers`: every Rust host holds every
format, and each format's object gives only its own settings and its pages), and a
:class:`HostedSession` -- today's :class:`~.session.Session`, its documents, blobs, outputs,
image budgets, datasets (:mod:`.hosted_data`) and log the Rust ``HostSession``'s -- per
:meth:`~.dispatch.Toolbox.session`.  Every document is the Rust host's (Phase 4: every format's).
Each call is routed (:meth:`Hosting.route`): an application's own tool
(``tool(...)``, decision D1) in the Python dispatcher -- refused when it names a document
(:meth:`HostedSession.held_in_python`), its datasets, outputs and images kept in the Rust session,
and inside a Rust ``batch`` or ``read_batch`` refused with the way out "call it alone" -- and
every other call in Rust, with the interpreter lock let go.

A :class:`~.results.Result` is built from the reply's JSON (:class:`HostResult`), its
``ToolError`` from the reply's error, and the call's record is appended to the session's log.

Nothing calls back from Rust into Python: the session clock's moment of a call is handed over
as a value (its writes' date), and the blobs are the host's own.

Must not: run a tool's work itself, or keep a copy of a document the host holds.
"""

from __future__ import annotations

import dataclasses
import datetime as _dt
import json
import threading
from concurrent.futures import Future, ThreadPoolExecutor
from contextlib import contextmanager
from typing import TYPE_CHECKING, Any, Iterable, Iterator, Mapping, Sequence

from ..errors import ArgumentError
from .hosted_data import HostDatasets, tool_error
from .limits import LimitError, Limits, warn_unread
from .logs import CallRecord, log_call, log_internal, logger
from .results import Image, Result, ToolError
from .session import (Blob, Output, RedlineSaved, SavedDocument, Session, SessionView, StateRefused,
                      _require_bytes, _resolve_in, fixed_moment, utc_now)

if TYPE_CHECKING:
    from .dispatch import Toolbox


# -- the Rust core, reached only here: ooxml_core is internal (decision D6) ---------------------


def rust_host(settings: str | None = None, *, pages: Any = None, **format_settings: Any) -> Any:
    """A Rust host (the core's ``Host``) for a format's :attr:`~.session.DocumentFormat.host`
    ``make``: ``settings`` as JSON text (:func:`_settings`' form; ``None``: the defaults),
    its documents laid out with ``pages`` (a ``PageSetup`` the format's renderer made), and the
    format's own settings by name (Word's ``min_text_size``, ``typography``, ``assets``)."""
    import ooxml_core

    if settings is None:
        return ooxml_core.Host()
    return ooxml_core.Host(settings, pages=pages, **format_settings)


def memory_held() -> dict[str, int]:
    """The bytes the process's caches hold now, by kind of cache (the core's
    ``memory_held``, round 70): a document's pictures decoded for drawing (as read, prepared
    and halved), the drawn backdrops pages share, the pictures' conversions, the fonts pages
    are drawn with, documents' embedded faces kept, and what sessions' documents keep against
    their budgets (``session_caches``, ``session_memos``), the facts documents' versions
    keep of a whole part, no content among them, the index and inflate marks of parts
    held as pieces of their stored bytes, and the values calculated for their formulas.  The public entry to the core's
    counts (``ooxml_core`` is internal).  Every cache is owned and goes with its owner:
    ownership follows references -- a toolbox holds its hosts until
    :meth:`~.dispatch.Toolbox.close`, each session holds its host until it is shut down
    (:meth:`HostedSession.shutdown`) or dropped, and the last one out frees the host with its
    fonts and picture cache -- so after both every count is back where it started.
    Counts of what is alive, not of the process's memory: what the allocator keeps after a
    cache lets go is not counted."""
    import ooxml_core

    return dict(ooxml_core.memory_held())


def user_font_dirs(font_dirs: Any = None) -> list[str]:
    """An application's own font folders, as strings (the core's ``user_font_dirs``):
    ``font_dirs`` when given (a path or a sequence of them; an empty one is "none", the
    environment not read), else ``OOXML_FONT_DIRS``; ``~`` expanded. A folder on a slow file
    system is warned about once, on the ``ooxml_core.fonts`` logger."""
    import ooxml_core

    return list(ooxml_core.user_font_dirs(font_dirs))


def tool_specs(kind: str, *, assets: bool = False) -> list[dict[str, Any]]:
    """The Rust host's tool definitions for documents of ``kind`` (each a tool's exported spec,
    which a format library makes its :class:`~.registry.Tool` definitions from); with an
    application's asset catalogue where ``assets`` (the placing tool's ``asset``, and the
    catalogue's search tool last)."""
    import ooxml_core

    return json.loads(ooxml_core.tool_specs(kind, assets=assets))


def data_tool_names() -> tuple[str, ...]:
    """The names of the data tools (:mod:`.data`), which the host offers with a data directory."""
    return tuple(spec["name"] for spec in tool_specs("data"))


def data_locales() -> tuple[list[tuple[str, str, str, str]], list[tuple[str, str]]]:
    """The locales the data tools know by tag alone, from the Rust table
    (``ooxml_data::locales``): ``(tag, decimal, group, date_order)`` each, in tag order; and
    each bare language's tag among them, ``(language, tag)``."""
    import ooxml_core

    return ooxml_core.data_locales(), ooxml_core.data_languages()


def limit_fields() -> tuple[str, ...]:
    """The fields of :class:`~.limits.Limits` the Rust host reads."""
    import ooxml_core

    return tuple(ooxml_core.LIMIT_FIELDS)


def redline_modes() -> tuple[str, str]:
    """The modes a document's redline opens in, from the Rust core: the one that keeps it,
    then ``"off"``.  Which kinds keep one is the format's."""
    import ooxml_core

    return tuple(ooxml_core.REDLINE_MODES)


def check_settings(check: str, settings: Mapping[str, Any], **keywords: Any) -> None:
    """A format's settings (``settings``, JSON-able) checked for their form by the Rust core's
    function ``check`` (a format library's, by name), with ``keywords``; the core's
    ``ValueError`` where they are not in the form."""
    import ooxml_core

    getattr(ooxml_core, check)(json.dumps(settings), **keywords)


def read_rows(rust: Any, doc: str, target: str, options: Mapping[str, Any] | None = None, *,
              form: str, page_rows: int, roles: Sequence[str] | None = None,
              context: str | None = None,
              now: tuple[int, int, int] | None = None) -> Iterator[Any]:
    """The Rust host's (``rust``) paged read of the rows of ``target`` in the document ``doc``
    (``HostSession.read_rows``; a format's that reads rows, refused for any other): its
    ``RowsPage`` objects, a page at a time, every page of the version the read started on.
    ``options`` are the format's read arguments; ``form`` the rows' form; ``page_rows`` the
    rows a page holds at most; ``now`` the read's one moment (:func:`call_moment`).  The
    read's refusal is raised as a ``ToolError``, when the read
    starts or at the page it concerns; the host's stream is closed when the iterator is."""
    import ooxml_core

    try:
        stream = rust.read_rows(doc, target, json.dumps(dict(options)) if options else None,
                                form=form, page_rows=page_rows,
                                roles=list(roles) if roles is not None else None, context=context,
                                now=now)
    except ooxml_core.RowsRefused as refused:
        raise tool_error(refused.args[1]) from None
    return _RowsPages(stream, ooxml_core.RowsRefused)


class _RowsPages:
    """The pages of ``stream`` (``ooxml_core.RowsStream``), its refusals raised as a
    ``ToolError``; :meth:`close` ends the read, a page being read in another thread too."""

    def __init__(self, stream: Any, refused: type[Exception]) -> None:
        self._stream, self._refused = stream, refused

    def __iter__(self) -> Iterator[Any]:
        return self

    def __next__(self) -> Any:
        try:
            return next(self._stream)
        except self._refused as error:
            raise tool_error(error.args[1]) from None

    def close(self) -> None:
        self._stream.close()


def on_host(call: Any, **arguments: Any) -> Result:
    """The handler of every tool of a format the Rust host holds: never reached -- its calls
    run on the Rust host."""
    raise ToolError("internal", f"{call.tool.name} runs on the Rust host, never in the tool layer")


def tool_of(export: Mapping[str, Any], kind: str | None) -> Any:
    """A :class:`~.registry.Tool` from one of the host's tool specs (:func:`tool_specs`'
    exports), serving documents of ``kind`` (``None``: a tool of no document's, as the data
    tools are): its definition only.  Its calls run on the Rust host, which reads the names
    it takes for its parameters (the export's ``aliases``) itself; the tool layer holds none."""
    from .registry import Tool

    return Tool(name=export["name"], description=export["description"], schema=export["schema"],
                handlers={kind: on_host}, group=export["group"], mutates=export["mutates"],
                strict=export["strict"], batchable=export["batchable"],
                read_batchable=export["read_batchable"], retry_key=export["retry_key"],
                role=export["role"], priority=export["priority"], route=export["route"],
                documents=tuple(export["documents"]),
                exactly_one=tuple(tuple(group) for group in export["exactly_one"]),
                refs=tuple(export["refs"]), datasets=tuple(export["datasets"]),
                sources=tuple(export["sources"]), facts=tuple(export["facts"]),
                defaults=export["defaults"],
                kind_fields={k: tuple(v) for k, v in export["kind_fields"].items()},
                kind_neutral={k: tuple(v) for k, v in export["kind_neutral"].items()},
                kind_values={k: {v: tuple(kinds) for v, kinds in values.items()}
                             for k, values in export["kind_values"].items()},
                kind_descriptions=export["kind_descriptions"])


def host_tools() -> tuple[str, ...]:
    """The names of the Rust host's tools (its formats' and the session's own)."""
    return tuple(rust_host().tools())


def open_refusal(exc: BaseException) -> "tuple[str, str] | None":
    """An open the Rust host refused, read: ``(why, message)``, ``why`` one of
    ``argument``, ``limit``, ``unreadable``, ``state``, ``refused`` (the format refused it as
    a tool's error, its JSON the message: an open not supported yet); ``None`` for any other
    exception.  A ``limit``'s numbers are :func:`limit_details`'."""
    import ooxml_core

    if isinstance(exc, ooxml_core.OpenRefused):
        message, why, *more = exc.args
        if why == "refused":
            return why, more[0]
        return why, message
    if isinstance(exc, ooxml_core.StateRefused):
        return "state", str(exc)
    return None


def limit_details(exc: BaseException) -> dict[str, Any]:
    """The numbers of a limit the Rust host refused an open for (:func:`open_refusal`'s
    ``limit``): ``{limit, given, setting}``, as the tool's refusal has them; empty where it
    has none."""
    import ooxml_core

    if isinstance(exc, ooxml_core.OpenRefused) and len(exc.args) == 3 and exc.args[1] == "limit":
        return json.loads(exc.args[2])
    return {}


class UnknownToken(LookupError):
    """A token :meth:`HostedSession.page_svg` was given that names no version kept for the
    document."""


@contextmanager
def _viewing() -> Iterator[None]:
    """The live view's errors in the facade's words: an unknown token as
    :class:`UnknownToken`, a version or mode not drawn yet as the host's refusal (a
    :class:`~.results.ToolError`)."""
    import ooxml_core

    try:
        yield
    except ooxml_core.UnknownToken as error:
        raise UnknownToken(str(error)) from error
    except ooxml_core.ViewRefused as error:
        raise tool_error(error.args[2]) from error


def runs_on_host(toolbox: "Toolbox") -> bool:
    """Whether ``toolbox``'s sessions run on the Rust host: it has a format, and every
    format's documents are the Rust host's (:attr:`~.session.DocumentFormat.host`).  The
    application's own tools run beside it, in the facade (decision D1), their datasets,
    outputs and images the Rust session's.  A toolbox of an application's own tools alone
    keeps the plain :class:`~.session.Session`, which holds no document."""
    return bool(toolbox.formats)


def own_tools(toolbox: "Toolbox") -> list[str]:
    """The tools of ``toolbox`` the application registered itself: none of its formats'
    host's catalogue."""
    hosted = set(_hosting(toolbox).catalogue())
    if toolbox.data_dir is not None:
        hosted.update(data_tool_names())
    return [name for name in toolbox.tools if name not in hosted]


def _hosting(toolbox: "Toolbox") -> "HostMakers":
    """The one host maker of the formats the Rust host holds."""
    return HostMakers([fmt.host for fmt in toolbox.formats.values() if fmt.host is not None])


class HostMakers:
    """The formats' hosts as one: every Rust host holds every format, so a toolbox's host is
    made once with each hosted format's own settings (:attr:`~.session.DocumentFormat.host`'s
    ``settings``), its documents laid out with the pages of the format that lays out."""

    def __init__(self, makers: Sequence[Any]) -> None:
        if not makers:
            raise ArgumentError("no format of the toolbox is held by the Rust host")
        kinds = [maker.kind for maker in makers]
        if len(set(kinds)) != len(kinds):
            raise ArgumentError(f"two formats of the toolbox hold {sorted(k for k in kinds if kinds.count(k) > 1)[0]!r} "
                                "documents; one format per kind")
        self.makers = list(makers)

    def settings(self, font_dirs: Any) -> dict[str, Any]:
        """Every format's settings for the sessions' ``font_dirs``, by keyword; one asset
        catalogue for the formats that offer it (``asset_kinds``)."""
        merged: dict[str, Any] = {}
        offered: list[str] = []
        for maker in self.makers:
            for key, value in maker.settings(font_dirs).items():
                if key == "assets":
                    if value is None:
                        continue
                    if merged.get("assets") not in (None, value):
                        raise ArgumentError("the formats name two asset catalogues; one host reads one "
                                            "catalogue for every format: give each format the same one")
                    offered.append(maker.kind)
                merged[key] = value
        if offered:
            merged["asset_kinds"] = offered
        # (the host's formats of other kinds hold their documents with no tools: neither their
        # tools nor their names are this toolbox's)
        merged["kinds"] = [maker.kind for maker in self.makers]
        return merged

    def make(self, settings: str, pages: Any, font_dirs: Any) -> Any:
        """The Rust host of a toolbox: ``settings`` (JSON text) as :func:`_settings` writes them,
        its documents laid out with ``pages``, each format's own settings with it for its
        sessions' ``font_dirs``."""
        return rust_host(settings, pages=pages, **self.settings(font_dirs))

    def pages(self, font_dirs: Any, locale: Any) -> Any:
        """What the documents of the format that lays out are laid out with (``None``: no
        format lays out)."""
        for maker in self.makers:
            found = maker.pages(font_dirs, locale)
            if found is not None:
                return found
        return None

    def catalogue(self) -> tuple[str, ...]:
        """The names of the host's tools: each format's, once, in their order."""
        return tuple(dict.fromkeys(name for maker in self.makers for name in maker.catalogue()))

    def opened(self, session: Any, doc: str) -> None:
        """What the format of the document the application opened says of it."""
        for maker in self.makers:
            maker.opened(session, doc)

    def refused(self, exc: BaseException) -> "tuple[str, str] | None":
        """An open the host refused, read: ``(why, message)``; ``None`` for anything else."""
        return open_refusal(exc)


def _settings(toolbox: "Toolbox", limits: Limits, own: Sequence[str]) -> str:
    """The host's settings as JSON text: the toolbox's (with ``limits``)."""
    given = {"limits": dataclasses.asdict(limits), "roles": list(toolbox.roles),
             "log_arguments": bool(toolbox.log_arguments),
             "allow_new_problems": bool(toolbox.allow_new_problems),
             "numbers": toolbox.numbers, "own_tools": list(own), "redline": toolbox.redline}
    if toolbox.data_dir is not None:
        given["data"] = {"dir": str(toolbox.data_dir)}
    return json.dumps(given)


def _call_date(session: "HostedSession") -> str | None:
    """The moment a call's writes are dated by, where the application's clock gives it: a
    callable clock's moment (:func:`_date`).  ``None`` for the system's time (the default,
    :func:`~.session.utc_now`) and for a fixed clock (:attr:`~.session.Session.fixed_time`):
    the Rust session's own setting dates the call."""
    clock = session.clock
    if clock is utc_now or session.fixed_time is not None:
        return None
    return _date(clock())


def call_moment(session: "HostedSession") -> tuple[int, int, int] | None:
    """The moment of a call that ``TODAY`` and ``NOW`` give, as the Rust host takes it:
    seconds since 1970 UTC, microseconds, and the session's time zone's seconds past UTC then.
    ``None`` where the application gave no zone."""
    return _moments(session)[1]


def _moments(session: "HostedSession") -> tuple[str | None, tuple[int, int, int] | None]:
    """What a call's writes are dated by (:func:`_call_date`) and what it calculates with
    (:func:`call_moment`), from one reading of the session's clock."""
    zone = session.time_zone
    if zone is None:
        return _call_date(session), None
    # (the default clock is cut to the second)
    moment = _dt.datetime.now(_dt.timezone.utc) if session.clock is utc_now else session.clock()
    if moment.tzinfo is None:
        moment = moment.replace(tzinfo=_dt.timezone.utc)
    moment = moment.astimezone(_dt.timezone.utc)
    past = moment - _dt.datetime(1970, 1, 1, tzinfo=_dt.timezone.utc)
    offset = moment.astimezone(zone).utcoffset()
    if offset is None:
        raise ArgumentError(f"time_zone: {zone!r} gives no offset from UTC")
    date = None if session.fixed_time is not None else _date(moment)
    return date, (past.days * 86_400 + past.seconds, past.microseconds,
                  offset.days * 86_400 + offset.seconds)


def _date(moment: _dt.datetime) -> str:
    """The moment a call's writes are dated by: UTC, to the second."""
    if moment.tzinfo is not None:
        moment = moment.astimezone(_dt.timezone.utc)
    return f"{moment.year:04d}-{moment.month:02d}-{moment.day:02d}T{moment.hour:02d}:{moment.minute:02d}:{moment.second:02d}Z"


def _side_by_side(box: "Toolbox", name: str, arguments: Any) -> bool:
    """Whether a call of a turn only reads its documents, so it may run beside the turn's
    other reads of them (:meth:`Hosting.dispatch_many`): a reading call of a tool of no role of
    its own (not a session tool: undo, close_document, save_document) that takes no datasets,
    sources or text facts, whose values an earlier call of the turn may make.  Anything that
    cannot be told is ``False``: in order, as before."""
    try:
        tool = box.tools[box.tool_named(name)]
        parsed = json.loads(arguments) if isinstance(arguments, str) else arguments
        if not isinstance(parsed, Mapping) or tool.composite or tool.role is not None:
            return False
        if tool.datasets or tool.sources or tool.facts:
            return False
        return not tool.changes(parsed)
    except Exception:  # noqa: BLE001 -- the call will fail on its own, in order
        return False


class SessionShutDown(RuntimeError):
    """A session used after it was shut down (:meth:`HostedSession.shutdown`: its documents are
    closed and what it kept is let go), or a session asked of a closed toolbox
    (:meth:`~.dispatch.Toolbox.close`).  The application's mistake: make a new session (with a
    new toolbox, where it was closed)."""


class _ShutDown:
    """What a shut-down session's :attr:`HostedSession.rust` is: any use refused, naming
    what shut it down and the way out."""

    __slots__ = ("why",)

    def __init__(self, why: str) -> None:
        self.why = why

    def __getattr__(self, name: str) -> Any:
        raise SessionShutDown(
            f"this session was shut down ({self.why}): its documents are closed and what it kept "
            f"is let go; make a new session with toolbox.session()")


class Hosting:
    """A toolbox's Rust host and how its calls are routed."""

    def __init__(self, toolbox: "Toolbox") -> None:
        self.toolbox = toolbox
        self.maker = _hosting(toolbox)
        #: The application's own tools, which run here (decision D1).
        self.own = frozenset(own_tools(toolbox))
        #: The host's tools (the data tools among them with a data directory).
        self.catalogue = frozenset(self.maker.catalogue()) | (
            frozenset(data_tool_names()) if toolbox.data_dir is not None else frozenset())
        self._hosts: dict[tuple[str, Any, str], Any] = {}
        self._closed = False
        self._lock = threading.Lock()

    def host(self, limits: Limits, font_dirs: Any, locale: Any) -> Any:
        """The host of sessions with ``limits``, laying their documents out with
        ``font_dirs`` and ``locale``: the toolbox's one (made on first use), or one for each
        other set a session is given."""
        settings = _settings(self.toolbox, limits, sorted(self.own))
        key = (settings, font_dirs, repr(locale))
        with self._lock:
            if self._closed:
                raise SessionShutDown("this toolbox was closed (Toolbox.close()): it makes no "
                                      "session any more; make a new Toolbox")
            found = self._hosts.get(key)
            if found is None:
                warn_unread(limits, limit_fields())
                found = self._hosts[key] = self.maker.make(settings, self.maker.pages(font_dirs, locale), font_dirs)
            return found

    def session(self, **given: Any) -> "HostedSession":
        """:meth:`~.dispatch.Toolbox.session`'s session, on the host."""
        return HostedSession(self, self.toolbox.formats.values(), **given)

    def close(self) -> None:
        """Let the hosts go (:meth:`~.dispatch.Toolbox.close`): the toolbox keeps none, and a
        later session is refused.  A session made before goes on, holding its host -- its
        fonts and picture cache -- until it is shut down (:meth:`HostedSession.shutdown`) or
        dropped.  Closing again does nothing."""
        with self._lock:
            self._closed = True
            self._hosts.clear()

    # -- routing -------------------------------------------------------------------------------

    def route(self, name: Any) -> str:
        """Where a call of ``name`` runs: ``"python"`` -- the facade's Python dispatcher -- for
        an application's own tool (decision D1), else ``"rust"``: the host reads every other
        name, an unknown one too, with its hints, and refuses an application's own tool among
        a batch's ops ("call it alone")."""
        if not self.own:
            return "rust"                       # (every tool the host's: an unknown one too)
        if type(name) is str and name in self.own:
            return "python"
        tool = self._tool(name)
        return "python" if tool is not None and tool.name in self.own else "rust"

    def _tool(self, name: Any) -> Any:
        if not isinstance(name, str):
            return None
        found = self.toolbox.tools.get(name)
        if found is not None:
            return found                        # (the common call: a tool's own name)
        try:
            return self.toolbox.tools[self.toolbox.tool_named(name)]
        except (ToolError, KeyError):
            return None

    def dispatch(self, session: "Session | SessionView", name: Any, arguments: Any, *,
                 roles: Any = None, context: Mapping[str, Any] | None = None) -> Result:
        """One call (:meth:`~.dispatch.Toolbox.dispatch`), routed (:meth:`route`)."""
        from .dispatch import _caller

        base, found, caller = _caller(session, roles, context)
        assert isinstance(base, HostedSession), "a session of the toolbox's host"
        if self.route(name) == "python":
            return self.toolbox._dispatch(session, name, arguments, roles=roles, context=context)
        return self.call(base, name, arguments, found, caller)

    def call(self, base: "HostedSession", name: Any, arguments: Any, roles: Sequence[str],
             caller: Mapping[str, Any], *, logged: bool = True) -> "HostResult":
        """A call the Rust host runs; ``logged``: its record kept in the session's log."""
        comments: list[dict[str, Any]] = []
        text = _arguments_text(arguments, comments)
        narrowed = list(roles) if tuple(roles) != tuple(base.roles) else None
        given_name = name if isinstance(name, str) else json.dumps(name)
        context = json.dumps(dict(caller), default=str) if caller else None
        date, now = _moments(base)
        result = HostResult.of(*base.rust.call(given_name, text, roles=narrowed, context=context,
                                               date=date, now=now))
        if result.ok and result.tool == "describe" and result.doc is not None:
            result.memory = base.memory_now(result.doc)
        if logged:
            base.kept(result, comments)
        return result

    def dispatch_many(self, session: "Session | SessionView", calls: Sequence[tuple[str, Any]], *,
                      max_workers: int = 8, roles: Any = None,
                      context: Mapping[str, Any] | None = None) -> list[Result]:
        """One turn's calls (:meth:`~.dispatch.Toolbox.dispatch_many`): a thread pool over
        :meth:`dispatch`, the Rust work with the interpreter lock let go.  A call waits for the
        turn's earlier calls of its documents (both only reading: side by side), so every
        result is the one the calls in the order given would have."""
        if not calls:
            return []
        box = self.toolbox
        documents = [_documents_named(arguments) for _name, arguments in calls]
        reads = [bool(documents[i]) and _side_by_side(box, name, arguments)
                 for i, (name, arguments) in enumerate(calls)]
        futures: list[Future[Result]] = []
        with ThreadPoolExecutor(max_workers=max(1, min(max_workers, len(calls)))) as executor:
            for index, (name, arguments) in enumerate(calls):
                earlier = [futures[j] for j in range(index)
                           if not (documents[j] and documents[index] and not documents[j] & documents[index])
                           and not (reads[j] and reads[index])]
                futures.append(executor.submit(self._after, earlier, session, name, arguments, roles,
                                               context))
            return [future.result() for future in futures]

    def _after(self, earlier: list[Future[Result]], session: Any, name: Any, arguments: Any, roles: Any,
               context: Any) -> Result:
        for future in earlier:
            future.exception()      # wait; its outcome is its own
        return self.dispatch(session, name, arguments, roles=roles, context=context)


def _arguments_text(arguments: Any, comments: list[dict[str, Any]]) -> str:
    """A call's arguments as JSON text, a batch's ops' comments taken out for the log (as
    the Python host keeps them, :func:`~.dispatch._op_comments`)."""
    from .dispatch import _op_comments

    if type(arguments) is dict and "ops" not in arguments:     # (the common call: no batch)
        try:
            return json.dumps(arguments, ensure_ascii=False)
        except (TypeError, ValueError):
            return json.dumps(arguments, ensure_ascii=False, default=str)
    if isinstance(arguments, str):
        try:
            parsed = json.loads(arguments)
        except ValueError:
            return arguments            # (the host refuses it, in its words)
    else:
        parsed = arguments
    if isinstance(parsed, dict) and "ops" in parsed:
        parsed = _op_comments(parsed, comments)
    try:
        return json.dumps(parsed, ensure_ascii=False)
    except (TypeError, ValueError):
        return json.dumps(parsed, ensure_ascii=False, default=str)


def _documents_named(arguments: Any) -> frozenset[str]:
    """The documents a call names, as far as can be told before the host reads it: its
    ``doc`` and its ops' (a batch's)."""
    try:
        parsed = json.loads(arguments) if isinstance(arguments, str) else arguments
    except ValueError:
        return frozenset()
    if not isinstance(parsed, Mapping):
        return frozenset()
    found = {parsed["doc"]} if isinstance(parsed.get("doc"), str) else set()
    for op in parsed.get("ops") or ():
        given = op.get("arguments") if isinstance(op, Mapping) else None
        if isinstance(given, Mapping) and isinstance(given.get("doc"), str):
            found.add(given["doc"])
    return frozenset(found)


#: An envelope's fields a :class:`HostResult` reads, as :class:`~.results.Result` names them.
_ENVELOPE_FIELDS = ("doc", "version", "summary", "changed", "created", "removed", "renamed", "warnings",
                    "checks", "data", "next_cursor", "refs", "datasets", "total")


@dataclasses.dataclass
class HostResult(Result):
    """A Rust call's reply as a :class:`~.results.Result`: :meth:`to_json` is the envelope
    the host wrote, key for key (``try_call`` included), so :meth:`~.results.Result.to_text`
    and the adapters send exactly it; what only the application reads is the reply's
    application part, and :attr:`record` the host's record of the call (its fields as
    ``HostSession.call`` gives them).  Where the reply is short (a deck's ``batch``), its
    summary and its ids changed, created and removed are the whole reply's here, and the
    envelope's are what the model reads."""

    envelope: dict[str, Any] = dataclasses.field(default_factory=dict)
    record: tuple | None = dataclasses.field(default=None, repr=False)

    @classmethod
    def of(cls, text: str, files: Sequence[tuple[str, str, bytes]], app: tuple) -> "HostResult":
        touched, by_op, changed_parts, timing, memory, budget, ask, record, whole = app
        envelope = json.loads(text)
        fields: dict[str, Any] = {key: envelope[key] for key in _ENVELOPE_FIELDS if key in envelope}
        error = envelope.get("error")
        if error is not None:
            fields["error"] = ToolError(error["code"], error["message"], field=error.get("field"),
                                        valid_options=error.get("valid_options"),
                                        details=error.get("details"), try_call=error.get("try_call"))
            fields["summary"] = error["message"]
        if files:
            described = {image.get("label"): image for image in envelope.get("images") or ()}
            images = []
            for name, format, data in files:
                image = described.get(name)
                if format == "png" and image is not None:
                    images.append(Image(bytes(data), image["width"], image["height"], label=name))
            fields["images"] = images
        if touched is not None:
            fields["touched"] = json.loads(touched)
        if by_op is not None:
            fields["touched_by_op"] = {int(op): list(t) for op, t in json.loads(by_op).items()}
        if changed_parts is not None:
            fields["changed_parts"] = json.loads(changed_parts)
        if timing is not None:
            total, lock_wait, work, held, cpu = timing
            fields["duration"] = total
            fields["timing"] = {"total": total, "lock_wait": lock_wait, "work": work, "cpu": cpu, "held": held}
        if memory is not None:
            fields["memory"] = json.loads(memory)
        if ask is not None:
            fields["ask"] = json.loads(ask)
        if whole is not None:
            fields.update(json.loads(whole))
        return cls(envelope=envelope, record=record, ok=envelope["ok"] is True, tool=record[0], budget=budget,
                   **fields)

    def to_json(self) -> dict[str, Any]:
        # A new envelope whose values are the reply's own, as :meth:`Result.to_json` gives
        # its fields: no copy of the data (round 70 B2; :meth:`to_text` replaces keys only).
        return dict(self.envelope)


#: How a refused open reads in Python: the host's reason (:meth:`maker.refused`) as the Python
#: host's exception.
_REFUSALS = {"argument": ArgumentError, "limit": LimitError, "unreadable": ArgumentError,
             "state": StateRefused}


@dataclasses.dataclass(frozen=True)
class HostDocument:
    """A document the Rust host holds, as the Python dispatcher lists the open documents
    (:attr:`HostedSession.documents`): its id, kind and name; no Python entry of it."""

    doc_id: str
    kind: str
    name: str


class _Documents(Mapping):
    """:attr:`HostedSession.documents`: the Rust session's ids in the order opened, each a
    :class:`HostDocument`."""

    def __init__(self, session: "HostedSession") -> None:
        self._session = session
        self._ids = list(session.rust.documents())

    def __getitem__(self, doc: str) -> Any:
        if doc not in self._ids:
            raise KeyError(doc)
        kind, name, _version, _file = self._session.rust.document(doc)
        return HostDocument(doc, kind, name)

    def __iter__(self) -> Any:
        return iter(self._ids)

    def __len__(self) -> int:
        return len(self._ids)

    def __contains__(self, doc: object) -> bool:
        return doc in self._ids


class HostedSession(Session):
    """A :class:`~.session.Session` whose documents, blobs, outputs, image budgets, datasets
    and call log the Rust host's session (:attr:`rust`, the core's ``HostSession``) holds:
    today's signatures, its work done in Rust.  The application's own tools, which run here
    (decision D1), keep their datasets and outputs and count their images in it too."""

    def __init__(self, hosting: Hosting, formats: Iterable[Any], **given: Any) -> None:
        self.hosting = hosting
        from .session import font_dirs_of, locale_of

        limits = given.get("limits") or hosting.toolbox.limits
        font_dirs, locale = font_dirs_of(given.get("font_dirs")), given.get("locale")
        # (the user's locale for the data tools: only one the application gave decides)
        data_locale = given.pop("data_locale", None)
        # (the tools the application sends: a refusal names no other)
        tools = given.pop("tools", None)
        clock = given.get("clock")
        fixed = fixed_moment(clock) if isinstance(clock, _dt.datetime) else None
        #: The Rust host's session: its locale and, where the clock is fixed, its fixed time.
        self.rust = hosting.host(limits, font_dirs, locale_of(locale)).session(
            locale=locale, fixed_time=None if fixed is None else int(fixed.timestamp()),
            data_locale=data_locale, tools=tools)
        #: The session's datasets, the Rust session's (:mod:`.hosted_data`).
        self.data = HostDatasets(self.rust)
        super().__init__(formats, **given)
        if self.numbers != hosting.toolbox.numbers:
            self.rust.set_number_rules(json.dumps(self.numbers))

    # The open documents: the Rust session holds them all.
    @property                               # type: ignore[override]
    def documents(self) -> Mapping[str, Any]:
        """The open documents by id, in the order opened, each a :class:`HostDocument`."""
        return _Documents(self)

    @documents.setter
    def documents(self, value: Any) -> None:
        if value:                           # (Session.__init__ starts it empty)
            raise AttributeError("a session on the Rust host opens its documents with open()")

    # The roles are the Rust session's (it holds every call to them).
    @property                               # type: ignore[override]
    def roles(self) -> tuple[str, ...]:
        return self._roles

    @roles.setter
    def roles(self, value: Any) -> None:
        from .registry import role_set

        roles = role_set(value)
        self.rust.set_roles(list(roles))
        self._roles = roles                 # (as the Rust session holds them: read per call)

    # -- documents -------------------------------------------------------------------------------

    def open(self, data: bytes, name: str, *, kind: str | None = None, source: str = "app",
             doc_id: str | None = None, state: Any = None, redline: str | None = None,
             redline_base: bytes | None = None) -> str:
        """Open a document from bytes, held by the Rust host, and return its id (``d1``).

        ``doc_id`` reopens it under an id of the application's choosing -- the one a resumed
        run's saved conversation names -- instead of the next one counted (``d3``); an id
        that is open is refused.  ``state`` is what was saved beside these bytes
        (:meth:`save`'s :attr:`~.session.SavedDocument.state`, a save tool's
        :attr:`~.session.Output.state`): the document goes on from where it was; a state that
        is not these bytes' is refused (:class:`~.session.StateRefused`).

        ``redline`` -- one of :func:`redline_modes`; ``None`` (the default) is the toolbox's
        ``redline`` for a kind that keeps one, off for any other -- keeps the document's
        redline: as it is saved (:meth:`save`, the agent's ``save_document``) what changed
        since its base is written again as hidden, marked copies, and as it is opened the
        copies a file holds are taken out, so the document the tools see never has them
        (the format's docs say how).  ``redline_base`` is the bytes of the version the changes
        are shown against (its copies taken out too); ``None``, the version opened.  Given
        alone it asks for the redline.  A redline of another kind is refused
        (``ArgumentError``), as is a ``redline_base`` that is no bytes (a token: send the
        bytes of the base version).  :meth:`redline` lists, accepts and turns it off."""
        data = _require_bytes(data, "open")
        if redline_base is not None and not isinstance(redline_base, (bytes, bytearray, memoryview)):
            raise ArgumentError(
                f"redline_base is the bytes of the version the redline shows changes against, "
                f"not {type(redline_base).__name__}: pass redline_base=<bytes of the base version>")
        if isinstance(state, (str, bytes, dict, list, tuple)) and not state:
            state = None
        try:
            doc = self.rust.open(data, name=name, kind=kind, source=source, doc_id=doc_id, state=state,
                                 redline=redline,
                                 redline_base=None if redline_base is None else bytes(redline_base))
        except Exception as exc:  # noqa: BLE001 -- the host's refusal, read by its maker
            raise self._refused(exc) from None
        self.hosting.maker.opened(self.rust, doc)
        return doc

    def _refused(self, exc: Exception) -> Exception:
        refused = self.hosting.maker.refused(exc)
        if refused is None:
            return exc
        why, message = refused
        if why == "refused":                # (the format's refusal, a tool's error)
            return tool_error(message)
        if why == "limit":
            return LimitError.from_details(message, limit_details(exc))
        return _REFUSALS.get(why, ArgumentError)(message)

    def _named(self, doc_id: str) -> str:
        """``doc_id``, an open document's; else ``not_found`` naming the open ones (as
        a missing id is refused)."""
        open_now = self.rust.documents()
        if doc_id not in open_now:
            raise ToolError("not_found", f"no open document {doc_id!r}", field="doc", valid_options=open_now)
        return doc_id

    def held_in_python(self, tool: Any, doc_ids: Iterable[str]) -> None:
        """Refuse a call the Python dispatcher runs that names a document the Rust host holds:
        there is no Python document of it to hold.  A format's tool is refused as on any
        document of another kind; an application's own tool (decision D1) with the way out."""
        open_now = set(self.rust.documents())
        held = [doc for doc in doc_ids if doc in open_now]
        if not held:
            return
        kind = self.kind_of(held[0])
        if any(found for found in tool.handlers if found is not None) and tool.handler_for(kind) is None:
            raise ToolError("invalid_arguments", f"{tool.name} does not work on a {kind} document",
                            field=tool.documents[0] if not callable(tool.documents) and tool.documents else None,
                            valid_options=[f"{e.doc_id} ({e.kind})" for e in self.documents.values()
                                           if tool.handler_for(e.kind) is not None])
        raise ToolError(
            "refused", f"{tool.name} is the application's own tool, and {', '.join(held)} is held by the "
            "Rust host, which keeps no Python document of it: read or change it with the host's tools (an "
            "application's tool that needs a document's bytes names no document and reads them with "
            "session.save)", field="doc", details={"held_by_host": held})

    def kind_of(self, doc_id: str) -> str:
        """The kind of the open document ``doc_id``, as its format names it."""
        return self.rust.document(self._named(doc_id))[0]

    def entry(self, doc_id: str) -> Any:
        self._named(doc_id)
        raise ArgumentError(f"{doc_id} is held by the Rust host, which keeps no Python entry of it: "
                            "read it with a tool, or save it; to keep a dataset made from it, give "
                            f"keep_datasets a DatasetEntry(id, dataset, doc={doc_id!r}) -- the host "
                            "takes its kind, name and version")

    def opening_warnings(self, doc_id: str) -> list[str]:
        """What opening the document ``doc_id`` noticed and accepted, a sentence each, for any
        format: empty where there was nothing, and the same as long as it is open, whatever is
        edited since.  What a format says there is in its own documentation; it never quotes
        the document's content.  ``open_document``'s reply has them in its ``warnings`` too.
        They go with the document: once it is closed this is ``not_found``, as for any
        document that is not open."""
        return list(self.rust.opening_warnings(self._named(doc_id)))

    def provenance(self, doc_id: str) -> dict[str, dict[str, Any]]:
        """Where the values placed in ``doc_id`` from sources came
        from, as the host reads the records its head keeps: ``{address: record}``, each
        address as the document's format names the place (a shape's, a table's key); empty
        for a document whose format keeps none."""
        found = json.loads(self.rust.provenance(self._named(doc_id)))
        return {str(address): dict(record) for address, record in found}

    def refs(self, doc_id: str) -> dict[str, str]:
        """The refs of the open document ``doc_id``: ``{name: address}``, each ``$name`` its
        calls defined and the address it stands for, as they are now (the version
        committed) -- an undo takes back the refs of what it undoes.  A copy: changing it
        changes nothing.  ``not_found`` names the open documents."""
        return json.loads(self.rust.refs(self._named(doc_id)))

    def read_refs(self, doc_id: str) -> dict[str, str]:
        """:meth:`refs`: the host's refs are those of the version committed."""
        return self.refs(doc_id)

    def resolve_ref(self, doc_id: str, value: str) -> str:
        """``value`` as an address in ``doc_id``: a leading ``$name`` replaced by the address
        it names, ``$name/rest`` by that address and ``/rest``; any other value as given.  A
        camelCase or hyphenated ``$recNow`` that folds to a ref (:func:`~.session.fold_ref`)
        is that ref, and a ``$Name`` that is no ref name but stands for one (``$catChart``
        for ``catchart``) is ``not_found`` asking whether that one was meant; ``not_found``
        for a name the document has not, with its refs as the valid options."""
        if not isinstance(value, str):
            return value
        return _resolve_in(doc_id, value, self.refs(doc_id))

    def read_resolve_ref(self, doc_id: str, value: str) -> str:
        """:meth:`resolve_ref` (the host's refs are those of the version committed)."""
        return self.resolve_ref(doc_id, value)

    def save(self, doc_id: str) -> SavedDocument:
        """The open document ``doc_id``'s bytes and the state to open them again with, both
        of one version: store the two together, and reopen with ``open(saved.data,
        saved.name, doc_id=saved.doc, state=saved.state)``.  Formulas that ask for
        today's date are saved as of this moment, where the session has a time zone."""
        doc, name, kind, version, data, state, redline = self.rust.save(self._named(doc_id),
                                                                        now=call_moment(self))
        return SavedDocument(doc=doc, name=name, kind=kind, version=version, data=bytes(data), state=state,
                             redline=None if redline is None else RedlineSaved(*redline))

    def redline(self, doc_id: str, action: str = "list", *, of: Sequence[str] | None = None) -> dict[str, Any]:
        """The application's ask of the document ``doc_id``'s redline (:meth:`open`'s
        ``redline``), never the model's; the format's docs say what its answer holds:

        * ``"list"`` -- what the next save would write (``copies``, each with its ``kind``:
          ``changed``, ``new`` or ``removed``), the copies taken out of the files taken in
          (``cleaned``), and the marked copies a person had shown again, kept
          (``kept_from_file``).
        * ``"accept"`` -- the head becomes the base: of the whole document, or only of the
          parts ``of`` names, by the addresses the tools give them; one the document does
          not have is refused (``not_found``, naming those it has).
        * ``"off"`` -- no copies from now on; what was taken out of the files is forgotten.

        A document with no redline is refused (``refused``; ``not_supported`` for a kind
        that keeps none)."""
        if isinstance(of, str):
            of = [of]
        with _viewing():
            text = self.rust.redline(self._named(doc_id), action,
                                     of=None if of is None else [str(s) for s in of])
        return json.loads(text)

    def close(self, doc_id: str) -> list[str]:
        """Close a document; the addresses of the datasets derived from it, which stay."""
        return list(self.rust.close(self._named(doc_id)))

    def shutdown(self) -> None:
        """End the session (round 70): every call in flight stopped, every document closed,
        and what the session keeps -- its documents' caches, blobs, outputs, datasets, the call
        log -- let go now, not when the last reference to it goes.  The toolbox and its other
        sessions go on.  A later use of the session is refused (:class:`SessionShutDown`,
        naming this); shutting down again does nothing.  A host lives as long as its toolbox
        is open or a session of it lives: after :meth:`~.dispatch.Toolbox.close` and this, it
        and its caches are let go."""
        rust = self.__dict__.get("rust")
        if rust is None or isinstance(rust, _ShutDown):
            return
        closed = _ShutDown("Session.shutdown()")
        self.rust = closed
        self.data = HostDatasets(closed)
        rust.shutdown()

    def undo(self, doc_id: str, steps: int = 1, *, scope: str | None = None,
             caller: Mapping[str, Any] | None = None) -> int:
        """Undo up to ``steps`` calls; the number undone.  ``scope``: only the calls that
        changed it (a page); ``caller`` (a call's non-empty context): only that caller's
        own changes (a :class:`~.session.SessionView` passes its own)."""
        return self._rust_history(doc_id, steps, scope, False, caller)

    def redo(self, doc_id: str, steps: int = 1, *, scope: str | None = None,
             caller: Mapping[str, Any] | None = None) -> int:
        """Redo up to ``steps`` undone calls, as :meth:`undo` takes them."""
        return self._rust_history(doc_id, steps, scope, True, caller)

    def _rust_history(self, doc_id: str, steps: int, scope: str | None, redo: bool,
                      caller: Mapping[str, Any] | None) -> int:
        count, error = self.rust.history(self._named(doc_id), steps, redo=redo,
                                         context=json.dumps(dict(caller), default=str) if caller else None,
                                         scope=scope)
        if error is not None:
            raise tool_error(error)
        return count

    # -- datasets: the Rust session's (decision D3; :mod:`.hosted_data`) ----------------------

    @property                               # type: ignore[override]
    def datasets(self) -> Mapping[str, Any]:
        """The datasets by id, each read from the Rust session when asked for."""
        return self.data.mapping()

    @datasets.setter
    def datasets(self, value: Any) -> None:
        if value:                           # (Session.__init__ starts it empty)
            raise AttributeError("a session on the Rust host keeps its datasets with keep_datasets()")

    def keep_datasets(self, entries: Iterable[Any]) -> None:
        """:meth:`Session.keep_datasets`, in the Rust session's store.  A dataset made from a
        document the host holds names it by handle alone --
        ``DatasetEntry(id, dataset, doc="d1")``, no ``source`` --: the host gives it the
        document's kind, name and version now, so it goes stale when the document changes
        (``closed`` once it is closed, or when ``doc`` names no open document)."""
        self.data.keep(entries)

    def dataset(self, address: str, *, field: str | None = None) -> Any:
        return self.data.get(address, field=field)

    def dataset_ids(self) -> list[str]:
        return self.data.ids()

    def dataset_entries(self) -> list[Any]:
        return list(self.data.entries())

    def drop_dataset(self, address: str) -> None:
        self.data.drop(address)

    # -- images: the Rust session's budgets -----------------------------------------------------

    def images_remaining(self) -> int | None:
        return self.rust.images_remaining()

    def check_images(self, count: int) -> None:
        refused = self.rust.images(count)
        if refused is not None:
            raise tool_error(refused)

    def reserve_images(self, count: int) -> None:
        refused = self.rust.images(count, reserve=True)
        if refused is not None:
            raise tool_error(refused)

    def release_images(self, count: int) -> None:
        self.rust.release_images(count)

    # -- blobs and outputs -----------------------------------------------------------------------

    def register_data(self, name: str, path: Any, key: str | None = None, *, locale: Any = None) -> None:
        """Register the export at ``path`` (a CSV, TSV, JSON or NDJSON file, or a zip of
        them) under ``name``, which the data tools (:mod:`.data`) name it by; the model never
        sees ``path``.  A name registered again names the new file and closes its open
        exports.

        ``key``: the SHA-256 hex digest the application holds for the file's bytes (the file
        at ``path`` as given: a ``.zst`` or zip is keyed as that file).  It is trusted, never
        checked: a store built from a file registered with this key opens from ``data_dir``
        without reading the file, even with the file gone; a wrong key opens that key's
        stores.  Without a key, each open reads the file to find its store.

        ``locale`` -- a BCP 47 tag (``"nl-BE"``, its decimal mark and date order from the
        CLDR) or an :class:`ooxml_common.locales.Locale` -- is the user's locale for this
        export alone: it settles its columns that read both ways, where the export itself
        does not; the session's locale stays its documents'.  ``None``: the session's.

        ``ArgumentError`` (a ``ValueError``): the toolbox has no ``data_dir``, a name that is
        not one (empty, past 200 characters, or holding ``/``), a key that is not 64 hex
        digits, without a key a file that cannot be read, a tag whose ways are not known (the
        message names the known ones)."""
        import os

        try:
            self.rust.register_data(name, os.fspath(path), key, locale=locale)
        except ValueError as exc:
            raise ArgumentError(str(exc)) from None

    def add_blob(self, data: bytes, name: str, mime: str | None = None) -> str:
        data = _require_bytes(data, "add_blob")
        try:
            return self.rust.add_blob(data, name, mime)
        except ValueError as exc:
            # (the host's: ``(message, details)``, the details JSON text)
            message, details = exc.args if len(exc.args) == 2 else (str(exc), "{}")
            raise LimitError.from_details(message, json.loads(details)) from None

    def add_output(self, output: Output) -> None:
        """A file a tool of the application's own host saved: handed to ``on_output``, else
        kept in the Rust session until taken."""
        if self.on_output is not None:
            self.on_output(output)
            return
        if output.state is not None and not isinstance(output.state, str):
            raise TypeError("an output's state on the Rust host is text (its format's)")
        self.rust.add_output(output.name, output.format, output.data, doc=output.doc,
                             validate=json.dumps(output.validate) if output.validate is not None else None,
                             state=output.state)

    def take_outputs(self) -> list[Output]:
        """The outputs saved since the last take, handed over and forgotten."""
        return self._outputs(keep=False)

    @property                               # type: ignore[override]
    def outputs(self) -> list[Output]:
        """The outputs saved since the last take, kept in the Rust session (a copy)."""
        return self._outputs(keep=True)

    @outputs.setter
    def outputs(self, value: Any) -> None:
        if value:                           # (Session.__init__ starts it empty)
            raise AttributeError("a session on the Rust host keeps its outputs: add_output() adds one")

    def _outputs(self, *, keep: bool) -> list[Output]:
        return [Output(name, format, bytes(data), doc=doc, validate=json.loads(validate) if validate else None,
                       state=state)
                for name, format, doc, data, validate, state in self.rust.take_outputs(keep=keep)]

    def blob(self, handle: str) -> Blob:
        found = self.rust.blob(handle)
        if found is None:
            raise ToolError("not_found", f"no blob {handle!r}",
                            valid_options=[f"{h} ({n})" for h, n, _m, _s in self.rust.blobs()])
        name, mime, data = found
        return Blob(handle, name, mime, bytes(data))

    # -- the live view (an application's, not a tool) -----------------------------------------

    def live_view(self, doc_id: str, since: str | None = None) -> dict[str, Any]:
        """The live view of the Word document ``doc_id``: ``token`` (this version's), ``pages``
        (``(number, blocks, width, height)`` each), the pages ``changed`` since the view whose
        token is ``since`` (every page without one, or with a ``stale`` one: ``note`` says
        why) and the state number laid out (``version``), laid out by the document's own engine
        within the session's limits.  Raises the host's refusal (a ``ToolError``) for a version
        it does not lay out yet, ``TimeoutError`` past the limit on laying out."""
        with _viewing():
            return dict(self.rust.view(doc_id, since))

    def page_svg(self, doc_id: str, page: int, token: str, *, text: str = "text") -> tuple[str, list[str]]:
        """Page ``page`` (1-based) of the version a view's ``token`` names, as SVG (its
        paragraph groups carry that version's ids), with what was not drawn as Word draws it.
        Raises :class:`UnknownToken` for a token no view gave or kept, ``IndexError`` for a
        page the version does not have, ``ValueError`` for a text mode there is none of."""
        with _viewing():
            svg, warnings = self.rust.page_svg(doc_id, page, token, text=text)
        return svg, list(warnings)

    def changes(self, doc_id: str, since: str | None = None, *, pages: bool = True) -> dict[str, Any]:
        """What changed in the document ``doc_id`` after ``since`` (the changes feed): a dict of
        ``version`` (the store's seq), ``state``, ``session``, ``token`` (the next ``since``),
        ``since``, ``full`` (everything is sent: no ``since``, or one the feed cannot answer
        exactly), ``behind`` (where present: the head's seq, the answer being of an earlier
        version while another caller advanced the feed), ``parts``, ``blocks`` (``changed``,
        ``came``, ``gone``) and, with ``pages``, ``pages`` (``list``: every page's frame where
        the list changed; ``changed``: each changed page's ``order``, ``groups`` (``{id: {dy,
        svg}}``), ``moved`` (``{id: dy}``), ``removed``, ``defs`` and ``pictures``); and
        ``pictures``: the bytes of the pictures new since ``since``, ``{hash: (mime, bytes)}``,
        each sent once.  ``pages=False`` never lays out.  A format library's live-view client
        applies the answers.  Readable from another thread while agents edit.  Raises the host's
        refusal (a ``ToolError``: ``not_supported`` for a format with no feed, a version not
        laid out yet), ``TimeoutError`` past the limit on laying out."""
        with _viewing():
            text, pictures = self.rust.changes(doc_id, since, pages=pages)
        answer = json.loads(text)
        answer["pictures"] = {hash_: (mime, bytes(data)) for hash_, mime, data in pictures}
        return answer

    def refresh(
        self,
        doc_id: str,
        data: bytes,
        *,
        base: str | None = None,
        base_data: bytes | None = None,
        editor: str,
    ) -> dict[str, Any]:
        """Take in another editor's version of the document ``doc_id`` (co-authoring refresh):
        ``data``, their file, made from the version ``base`` names (a ``token`` of
        :meth:`changes`) or ``base_data`` holds (the bytes of the file their save was made
        from), committed as one step by ``editor``, so the changes feed shows it as an
        ordinary version.  A ``base`` this session holds wins; else ``base_data`` is found as
        a file this session saved, else as what a version it keeps holds (``docProps`` stamps
        set aside), else as a version it never had: their change from it is merged onto ours
        three ways.  This session's steps since that version that touched what it changed are
        taken back first (each an undo of its own, which can be redone by hand) and named.
        A dict of ``version`` (the store's seq), ``token`` (the next ``base``), ``changed``,
        ``parts`` (the package parts it changed), ``blocks`` (the blocks it changed, by id, as
        :meth:`changes` names them; never a package part), ``base`` (how the version was
        found: ``token``, ``saved``, ``kept`` or ``foreign``), for ``foreign``
        ``history_from`` (the version whose later steps were weighed: none older can be handed
        back), ``renumbered`` (each address this session gave that no longer names what it was
        given for, as ``was`` and ``now``, ``None`` where that is gone; it stands for every address
        that starts with it: tell your callers, as a change sent to ``was`` is refused, naming
        both, and keep the ``state`` a save returns, which holds them for the next open), and ``handed_back``: each step taken back, newest first, as ``step`` and
        ``undo`` (state numbers), ``caller``, ``tool``, ``context`` and ``blocks``, so the
        host tells those callers.  Raises the host's refusal (a ``ToolError``:
        ``invalid_arguments`` for neither ``base`` nor ``base_data``, ``not_found`` for a
        ``base`` this session does not hold with no ``base_data``, each naming both ways;
        ``not_supported`` for a format that takes none; ``entangled`` where a step of this
        session's cannot be taken back first, nothing changed; ``limit`` for a file past the
        session's limits on a package, ``details.setting`` naming the one)."""
        with _viewing():
            text = self.rust.refresh(
                self._named(doc_id),
                bytes(data),
                base=base,
                base_data=None if base_data is None else bytes(base_data),
                editor=editor,
            )
        return json.loads(text)

    def memory_now(self, doc_id: str) -> dict[str, float]:
        """What this process holds, in MB (``describe``'s, the application's): ``document``,
        what the host keeps of the document, and the process's own (:func:`.memory.process_memory`)."""
        from .memory import process_memory

        return {"document": round(self.rust.document_memory(doc_id) / 2 ** 20, 1), **process_memory()}

    def new_round(self) -> None:
        self.rust.new_round()

    def kept(self, result: Result, comments: Sequence[Mapping[str, Any]]) -> None:
        """What a call answered kept here: the files its tools saved, as outputs; its record,
        in the log (logged as the Python host logs it)."""
        if result.tool == "save_document" and self.on_output is not None:
            # (the one tool that saves files for the application: handed over now, as the
            # application asked; else the Rust session keeps them until taken)
            for output in self.take_outputs():
                self.on_output(output)
        made = _record_of(result, comments)
        if made is None:
            return
        self.log.append(made)
        if logger.isEnabledFor(20):     # logging.INFO
            log_call(made)
        if result.error is not None and result.error.code == "internal":
            log_internal(made, result.error.message, result.error.details.get("trace"))


def _record_of(result: Result, comments: Sequence[Mapping[str, Any]]) -> CallRecord | None:
    """The host's record of ``result``'s call as :class:`~.logs.CallRecord`."""
    record = getattr(result, "record", None)
    if record is None:
        return None
    tool, docs, digest, shape, ok, code, summary, duration, version, arguments, roles, context = record
    return CallRecord(tool=tool, docs=list(docs), digest=digest, shape=json.loads(shape), ok=ok, code=code,
                      summary=summary, duration=duration, version=version,
                      arguments=json.loads(arguments) if arguments is not None else None, roles=roles,
                      context=json.loads(context) if context is not None else None,
                      comments=[dict(c) for c in comments] or None)


__all__ = ["HostResult", "HostedSession", "Hosting", "UnknownToken", "check_settings", "host_tools", "limit_details", "open_refusal", "read_rows",
           "own_tools", "runs_on_host", "rust_host", "tool_specs"]
