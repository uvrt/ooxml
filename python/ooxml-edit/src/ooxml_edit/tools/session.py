"""A session: the inputs, outputs and datasets of one conversation, all in memory.

Every format's documents are the Rust host's (:attr:`DocumentFormat.host`): a toolbox with a
format makes a :class:`~.hosted.HostedSession`, which opens, holds, undoes and saves them
(``session.open(data, name)`` -> ``"d1"``).  :class:`Session` is what both share: the blobs
the application registers (:meth:`Session.add_blob` -> ``"b1"``), the outputs a tool saves
(:attr:`Session.outputs`, or the ``on_output`` callback: bytes for the application; the model
sees their name and size), the datasets, the image budgets, the call log, the clock and the
application's settings.  A toolbox of an application's own tools alone makes a plain
:class:`Session`, which holds no document.  Nothing in a session is a path.

Fonts.  :attr:`Session.font_dirs` is the application's own font folders, for every render
and every measurement of text the session's documents make: application configuration,
never a tool argument.  ``None`` (the default) leaves it to the renderers, which read
``OOXML_FONT_DIRS`` and the operating system's folders.

Datasets.  :attr:`Session.datasets` holds the tables of values calls derived, by id
(``d:by_region``): session state, not any document's (:mod:`.datasets`).

Locale.  :attr:`Session.locale` is the regional settings the session's documents are drawn
and edited in -- decimal and thousands separators, date order, language, list separator --
for every render and every measurement, as :attr:`~Session.font_dirs` is: application
configuration (per user or per client), never a tool argument, and never read from the
operating system.  The session keeps the object it was given -- an
:class:`ooxml_common.locales.Locale`, which the application imports -- and checks only that
it has a locale's attributes (:func:`locale_of`).  Not given, it is
:data:`DEFAULT_LOCALE`, which is :data:`ooxml_common.locales.EN_US`.

Views.  Several agents may work in one session at once, each with roles of its own:
:meth:`Session.view` gives one a :class:`SessionView`, the session with narrower roles and
the application's ``context`` for its calls (``{"agent": "reviewer-1"}``), which a handler
reads as :attr:`~.dispatch.Call.caller`.  A view holds no state of its own beyond those two:
every other attribute and method is the session's, and a view goes wherever a session goes
(``Toolbox.dispatch``, ``dispatch_many``).  A view narrows, never widens: its roles are some
of its session's.

Refs (round 23, V5).  A creating call may name what it made (``ref``); later calls write
``$name`` for it.  The application reads a document's refs on the host
(:meth:`~.hosted.HostedSession.refs`, :meth:`~.hosted.HostedSession.resolve_ref`).
"""

from __future__ import annotations

import datetime as _dt
import itertools
import re
import threading
import uuid
from dataclasses import dataclass, field
from os import PathLike, fspath
from types import MappingProxyType
from typing import Any, Callable, Iterable, Mapping, Sequence

from ooxml_common.locales import EN_US, Locale

from .datasets import DATASET_PREFIX, DatasetEntry, dataset_id
from .limits import LimitError, Limits, check_declared_type, check_image, check_package
from .logs import CallRecord
from .registry import role_set
from .results import ToolError
from ..errors import ArgumentError, ArgumentTypeError

Clock = Callable[[], _dt.datetime]


#: A ref's name: what ``$name`` may say.
REF = re.compile(r"^[a-z][a-z0-9_]{0,31}$")
#: A ref used in an argument: ``$name``, or ``$name/rest`` (an address inside it).
REF_USE = re.compile(r"^\$([a-z][a-z0-9_]{0,31})(/.*)?$")
#: What :func:`fold_ref` folds: letters, digits, ``_`` and ``-``, from a letter.
_FOLDABLE = re.compile(r"^[A-Za-z][A-Za-z0-9_-]*$")


def fold_ref(name: Any) -> str | None:
    """The ref name a camelCase or hyphenated name stands for: ``recNow`` -> ``rec_now``,
    ``scale-note`` -> ``scale_note``, ``HTTPLink`` -> ``http_link``; ``None`` when it
    folds to no ref name, holds anything but letters, digits, ``_`` and ``-``, or has no
    lowercase letter (``A1`` is an address, not a ref)."""
    if not isinstance(name, str) or not _FOLDABLE.match(name) or not re.search("[a-z]", name):
        return None
    folded = re.sub(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])", "_", name)
    folded = folded.replace("-", "_").lower()
    return folded if REF.match(folded) else None


def folded_warning(name: str, folded: str) -> str:
    """The warning of a call whose ref ``name`` is kept as ``folded`` (:func:`fold_ref`)."""
    return f"ref {name!r} read as {folded!r}: write ${folded}"


def _folded_use(value: Any, known: Mapping[str, str],
                failed: Mapping[str, int] | None = None) -> str | None:
    """``$recNow`` (or ``$recNow/rest``) as ``$rec_now`` when it folds (:func:`fold_ref`)
    to a known ref -- or one a failed op of the batch would have made, whose refusal then
    says so; ``None`` for anything else."""
    if not isinstance(value, str) or not value.startswith("$"):
        return None
    head, slash, rest = value[1:].partition("/")
    folded = fold_ref(head)
    if folded is None or folded == head or (folded not in known and folded not in (failed or {})):
        return None
    return f"${folded}{slash}{rest}"


def _misspelt_ref(value: Any, known: Mapping[str, str]) -> str | None:
    """The known ref a ``$Name`` that is no ref name stands for (``$catChart`` for a ref
    ``catchart`` or ``cat_chart``); ``None`` for anything else, which stays an address."""
    if not isinstance(value, str) or not value.startswith("$"):
        return None
    head = value[1:].split("/", 1)[0]
    folded = head.lower().replace("_", "").replace("-", "")
    found = [name for name in known if name.replace("_", "") == folded]
    return found[0] if len(found) == 1 else None


def utc_now() -> _dt.datetime:
    return _dt.datetime.now(_dt.timezone.utc).replace(microsecond=0)


def fixed_moment(moment: _dt.datetime) -> _dt.datetime:
    """``moment`` as a session's fixed clock keeps it: UTC (a naive one read as UTC), to the
    second."""
    if moment.tzinfo is None:
        moment = moment.replace(tzinfo=_dt.timezone.utc)
    return moment.astimezone(_dt.timezone.utc).replace(microsecond=0)


@dataclass(frozen=True)
class DocumentFormat:
    """What a format library tells the tool layer about its documents: how to recognise
    them, the Rust host that holds them and runs their tools, and what its tools are sent
    with.  The tool layer holds no document of its own: a format without a ``host`` is
    refused (``ArgumentError``)."""

    #: The kind tools are written for (``Tool.kinds``) and results report.
    kind: str
    #: Whether bytes (with their name) are a document of this kind.
    detect: Callable[[bytes, str], bool]
    #: Warning categories the library raises; collected into results, never printed.
    warnings: tuple[type[Warning], ...] = ()
    #: The format's system-prompt fragment, appended after the shared one: a
    #: :class:`~.prompts.Fragment`, which prints each sentence where its tools are there, or a
    #: plain string, printed as it is.
    prompt: str = ""
    #: The format's tools in the order they should get ``strict: true`` on Claude, whose
    #: per-request limits (20 tools, 24 optional parameters) allow only some: its most-used
    #: writing tools first.  Tools not named follow, writing tools first.
    strict_first: tuple[str, ...] = ()
    #: Tools the format offers only by the application's configuration -- an asset
    #: catalogue's search (:mod:`.assets`) -- so a toolbox without it sends no definition
    #: for them.  The toolbox adds each after its own tools; one named like a toolbox tool
    #: replaces it (the same tool with what the configuration adds: an ``asset`` argument),
    #: which must then serve this format's kind alone.
    tools: tuple[Any, ...] = ()
    #: Tool names a model writes for one of this format's tools, or an action of one, that
    #: the toolbox's own reading of names misses (:mod:`.hints`): ``{name: "tool"}`` or
    #: ``{name: "tool action"}``.  A key also stands for its spellings with another verb,
    #: a plural or another prefix.  Only wording: the call still fails, its message naming
    #: the tool to use.  An entry naming a tool or action the toolbox lacks is ignored.
    tool_hints: dict[str, str] = field(default_factory=dict)
    #: Tools the format no longer serves, by name, each with what to call instead (a
    #: sentence the refusal ends with).  A call of one is refused ``refused``, with
    #: ``details.not_supported`` ``"<name> (withdrawn)"`` and that way out, never answered
    #: as an unknown tool nor read as another tool's name.  A name the toolbox has as a
    #: tool (another format's) is served as usual.
    withdrawn: dict[str, str] = field(default_factory=dict)
    #: The Rust host that holds the format's documents and runs its tools (:mod:`.hosted`:
    #: ``settings``, ``pages``, ``catalogue``, ``opened``).  Required.
    host: Any = None

    def __post_init__(self) -> None:
        if self.host is None:
            raise ArgumentError(
                f"the {self.kind} format gives no host: every document is held by the Rust host "
                "(ooxml_edit.tools.hosted), so a format says which with host=; an application's "
                "own tools need no format (Toolbox(tools) without formats=)")


@dataclass
class Blob:
    """An input the application registered, under a handle (``b1``)."""

    handle: str
    name: str
    mime: str
    data: bytes = field(repr=False)

    @property
    def size(self) -> int:
        return len(self.data)

    def describe(self) -> dict[str, Any]:
        return {"handle": self.handle, "name": self.name, "mime": self.mime, "size": self.size}


@dataclass
class Output:
    """A file a tool produced for the application: its bytes never reach the model."""

    name: str
    format: str
    data: bytes = field(repr=False)
    doc: str | None = None
    validate: dict[str, Any] | None = None
    #: The document's state beside these bytes (:attr:`SavedDocument.state`), when the
    #: output is the document itself and its format keeps one: store it with the bytes and
    #: pass it to :meth:`Session.open` (``state=``) to open them again.  Never in
    #: :meth:`describe`: the model does not see it.
    state: Any = field(default=None, repr=False)

    def describe(self) -> dict[str, Any]:
        return {"name": self.name, "format": self.format, "size": len(self.data),
                "doc": self.doc, "validate": self.validate}


@dataclass(frozen=True)
class RedlineSaved:
    """What a save of a document with a redline wrote (:attr:`SavedDocument.redline`)."""

    #: The hidden, marked copies of what changed that this save wrote.
    copies: int
    #: The copies the file opened (or a refresh's file) held, taken out as it came in.
    removed: int
    #: The marked copies in that file that a person had shown again, kept as part of the
    #: document.
    kept_from_file: int


@dataclass(frozen=True)
class SavedDocument:
    """An open document's bytes and the state to open them again with, taken at one
    version (:meth:`~.hosted.HostedSession.save`)."""

    doc: str
    name: str
    kind: str
    version: int
    data: bytes = field(repr=False)
    #: What the format keeps beside the bytes at :attr:`version`, for what the file cannot
    #: hold; ``None`` when it keeps nothing.  Opaque: store it as it is, beside :attr:`data`.
    state: Any = field(default=None, repr=False)
    #: What its redline wrote (a document opened with one, ``Session.open``'s ``redline``); ``None``
    #: when it has none.
    redline: RedlineSaved | None = None


_DOC_ID = re.compile(r"^d(\d+)$")


class StateRefused(ArgumentError):
    """:meth:`Session.open` refused the ``state`` it was given: not the state of these bytes,
    or one their format does not keep.  The message says what to pass instead."""


def doc_order(doc_id: str) -> tuple[int, str]:
    """The order locks are taken in: ``d2`` before ``d10``."""
    match = _DOC_ID.match(doc_id)
    return (int(match.group(1)) if match else 1 << 62, doc_id)


def font_dirs_of(font_dirs: Any) -> tuple[str, ...] | None:
    """``font_dirs`` as a session keeps it: ``None`` as given (the renderers' default),
    otherwise a tuple of path strings -- one path, or a sequence of them; picklable, so it
    crosses into a worker process, and hashable, so it can key a cache."""
    if font_dirs is None:
        return None
    if isinstance(font_dirs, (str, PathLike)):
        font_dirs = [font_dirs]
    out = []
    for path in font_dirs:
        if not isinstance(path, (str, PathLike)):
            raise ArgumentTypeError(f"font_dirs takes paths, not {type(path).__name__}")
        out.append(fspath(path))
    return tuple(out)


#: The attributes a locale has (:class:`ooxml_common.locales.Locale`'s fields), each a
#: string: all :func:`locale_of` checks of an object it is given.
LOCALE_FIELDS = ("decimal_separator", "thousands_separator", "date_order", "language",
                 "list_separator")

#: The old name of the default's class, kept for one release: the default is now
#: :data:`ooxml_common.locales.EN_US` itself, a :class:`~ooxml_common.locales.Locale`.
DefaultLocale = Locale

#: The locale of every session given none: en-US, always -- never the operating system's.
#: :data:`ooxml_common.locales.EN_US` itself.
DEFAULT_LOCALE = EN_US


def locale_of(locale: Any) -> Any:
    """``locale`` as a session keeps it: ``None`` is :data:`DEFAULT_LOCALE` (en-US); a BCP 47
    tag alone (``"nl-BE"``) is ``Locale(language=tag)`` -- the language of the words the
    application writes, en-US's separators and date order, which a document's own locale
    data is measured for and not taken from a table (the data tools read a tag's ways from
    the CLDR: :meth:`HostedSession.register_data`); anything else is kept as given --
    normally an :class:`ooxml_common.locales.Locale`, which validates its values, is frozen
    and pickles into a worker process -- once it has the :data:`LOCALE_FIELDS`, each a
    string.  Raises :class:`ArgumentError` for a string that is not a tag,
    :class:`ArgumentTypeError` otherwise."""
    if locale is None:
        return DEFAULT_LOCALE
    if isinstance(locale, str):
        from ooxml_common.locales import Locale

        try:
            return Locale(language=locale)
        except ValueError as exc:
            raise ArgumentError(f"locale: {exc}") from None
    missing = [name for name in LOCALE_FIELDS
               if not isinstance(getattr(locale, name, None), str)]
    if missing:
        raise ArgumentTypeError(f"locale takes an ooxml_common.locales.Locale, a BCP 47 tag (or an object "
                                f"with string {', '.join(LOCALE_FIELDS)}), not {type(locale).__name__}: "
                                f"no {', '.join(missing)}")
    return locale


def time_zone_of(given: Any) -> _dt.tzinfo | None:
    """The time zone ``given`` is (``Toolbox(time_zone=)``, ``session(time_zone=)``): an IANA
    name (``"Europe/Amsterdam"``), read by :mod:`zoneinfo`, or a ``tzinfo``; ``None``: none,
    and nothing guesses one.  A name that is no zone is refused, and so is any name where
    Python finds no time zone data."""
    if given is None or isinstance(given, _dt.tzinfo):
        return given
    if not isinstance(given, str):
        raise ArgumentTypeError('time_zone is an IANA time zone name ("Europe/Amsterdam") or a '
                                f"datetime.tzinfo, not {type(given).__name__}")
    import zoneinfo

    try:
        return zoneinfo.ZoneInfo(given)
    except (ValueError, OSError):           # (ZoneInfoNotFoundError is a KeyError)
        pass
    except KeyError:
        if not zoneinfo.available_timezones():
            raise ArgumentError(f"time_zone: no time zone data here to read {given!r} from: install "
                                "the system's (tzdata), or Python's tzdata package") from None
    raise ArgumentError(f"time_zone: {given!r} is no IANA time zone name (\"Europe/Amsterdam\", "
                        '"UTC")')


#: The fields of ``numbers`` (the rules of ``check``'s numbers) the Rust host takes.
NUMBER_FIELDS = ("ignore", "whole_numbers", "texts", "per_text")


def number_rules(given: Any) -> dict[str, Any] | None:
    """The rules of ``check``'s numbers as the application gave them (``Toolbox(numbers=)``,
    ``session(numbers=)``), for the Rust host, which alone reads their fields and refuses
    any it does not take: ``None`` (the host's defaults) or a mapping, copied.  Anything
    else is refused with the form."""
    if given is None:
        return None
    if isinstance(given, Mapping):
        return {str(key): list(value) if isinstance(value, (list, tuple)) else value
                for key, value in given.items()}
    raise ArgumentError(f"numbers is a mapping of {', '.join(NUMBER_FIELDS)} "
                        '(e.g. {"ignore": ["2026"], "whole_numbers": true}), or None for the '
                        f"defaults; not {type(given).__name__}")


class Session:
    """The documents, blobs and outputs of one conversation.

    ``font_dirs`` is the application's own font folders for every render and measurement
    of the session's documents (see the module's notes); ``None`` leaves the renderers'
    default -- ``OOXML_FONT_DIRS``, then the operating system's folders.  ``locale`` is
    the regional settings of every render and measurement (an
    :class:`ooxml_common.locales.Locale`); ``None``, the default, is en-US.  ``roles`` is
    what the session's calls may do (:data:`~.registry.ROLES`, any of ``review``,
    ``resolve``, ``accept`` and ``edit``); ``None``, the default, is all four: every tool.
    ``numbers`` is the application's rules for ``check``'s numbers, a mapping of the Rust
    host's fields (:func:`number_rules`); ``None``, the default, is the host's defaults.
    :meth:`view` gives an agent the same session with fewer roles.

    ``clock`` is the time every document the session makes or edits is dated by -- a new
    document's creation, tracked changes, comments, the day a date field shows: a
    ``datetime``, a fixed clock (:attr:`fixed_time`: every write of the session carries that
    moment, whatever the format), or a callable read at each call; ``None``, the default, is
    the system's time.  With a fixed clock and a ``locale`` (its language and number
    separators are those of every document the session makes), the same edits save
    byte-identical documents in any session.

    ``time_zone`` is where the user's day begins: an IANA name or a ``tzinfo``
    (:func:`time_zone_of`).  With it ``TODAY()`` and ``NOW()``, and every formula that rests
    on them, are calculated from the session's ``clock`` read once for each call -- one moment
    for a whole batch, and for every page of one ``read_rows``.  ``None``, the default: they
    are not calculated, and a reply says why (``time_zone``); the zone is never guessed.
    """

    #: The application's context of the calls made here: none (a :class:`SessionView`
    #: carries one).
    context: Mapping[str, Any] = MappingProxyType({})

    def __init__(self, formats: Iterable[DocumentFormat] = (), *, clock: Clock | _dt.datetime | None = None,
                 limits: Limits | None = None, on_output: Callable[[Output], None] | None = None,
                 session_id: str | None = None, font_dirs: Any = None,
                 locale: Any = None, roles: Any = None, numbers: Any = None,
                 time_zone: Any = None) -> None:
        self.id = session_id or uuid.uuid4().hex[:12]
        #: The roles whose calls the toolbox runs here; a call outside them is refused.
        self.roles: tuple[str, ...] = role_set(roles)
        #: The application's own font folders, as path strings; ``None``: the default.
        self.font_dirs: tuple[str, ...] | None = font_dirs_of(font_dirs)
        #: The regional settings of the session's documents; en-US unless given.
        self.locale: Any = locale_of(locale)
        #: The time zone ``TODAY`` and ``NOW`` are calculated in (:func:`time_zone_of`).
        self.time_zone: _dt.tzinfo | None = time_zone_of(time_zone)
        #: The application's rules for ``check``'s numbers, as the Rust host reads them
        #: (:func:`number_rules`).
        self.numbers: dict[str, Any] | None = number_rules(numbers)
        #: The moment every write of the session is dated by, where its clock is fixed (UTC,
        #: to the second); ``None``: its clock is read at each call.
        self.fixed_time: _dt.datetime | None = None
        if isinstance(clock, _dt.datetime):
            fixed = self.fixed_time = fixed_moment(clock)
            clock = lambda: fixed   # noqa: E731 -- the fixed clock, read as any other
        self.clock: Clock = clock or utc_now
        self.created_at = self.clock()
        self.limits = limits or Limits()
        self.on_output = on_output
        self.formats: dict[str, DocumentFormat] = {fmt.kind: fmt for fmt in formats}
        #: No document is held here: the Rust host holds them (:class:`~.hosted.HostedSession`).
        self.documents: Mapping[str, Any] = {}
        self.blobs: dict[str, Blob] = {}
        self.outputs: list[Output] = []
        #: Datasets by id (without ``d:``), in the order defined: :mod:`.datasets`.
        self.datasets: dict[str, DatasetEntry] = {}
        self.log: list[CallRecord] = []
        #: Images returned this session, and since the last :meth:`new_round`.
        self.images_used = 0
        self.images_this_round = 0
        self.rounds = 1
        self._lock = threading.RLock()
        self._blob_numbers = itertools.count(1)

    def view(self, *, roles: Any = None, context: Mapping[str, Any] | None = None,
             ) -> "SessionView":
        """This session for one agent: the same documents, history, refs, datasets, outputs
        and locks, with ``roles`` -- some of :attr:`roles` (``None``: all of them) -- and
        ``context``, the application's own words about the caller (``{"agent":
        "reviewer-1"}``), which reach every handler of its calls as
        :attr:`~.dispatch.Call.caller`.  Pass the view to :meth:`.Toolbox.dispatch` as the
        session.  Roles outside the session's are a ``ValueError``: a view narrows, never
        widens (see :class:`SessionView`)."""
        return SessionView(self, roles=roles, context=context)

    # -- documents ---------------------------------------------------------------------------

    def held_in_python(self, tool: Any, doc_ids: Iterable[str]) -> None:
        """Refuse a call of ``tool`` (a :class:`~.registry.Tool`) the Python dispatcher runs
        that names a document: this session holds none (a toolbox with a format holds its
        documents on the Rust host, :class:`~.hosted.HostedSession`)."""
        named = list(doc_ids)
        if named:
            raise ToolError("not_found", f"no open document {named[0]!r}: this session holds no "
                            f"documents, and {tool.name} is the application's own tool, which reads "
                            "none; give the toolbox a document format to open documents on the Rust host",
                            field=tool.documents[0] if not callable(tool.documents) and tool.documents
                            else None, valid_options=[])

    # -- blobs -------------------------------------------------------------------------------

    def add_blob(self, data: bytes, name: str, mime: str | None = None) -> str:
        """Register an input and return its handle (``b1``).

        The bytes are checked first: the size limits, that they are what ``mime`` claims
        (and the type is found from them when it is not given), an image's decoded size,
        and a ZIP package's central directory.  Raises :class:`~.limits.LimitError`.
        """
        data = _require_bytes(data, "add_blob")
        mime = check_declared_type(data, name, mime)
        limits = self.limits
        if len(data) > limits.max_blob_bytes:
            raise LimitError(f"{name} is {len(data)} bytes; at most {limits.max_blob_bytes}")
        if mime.startswith("image/"):
            check_image(data, limits, name)
        elif data.startswith(b"PK"):
            check_package(data, limits, name)
        elif mime.startswith("text/") and len(data.decode("utf-8")) > limits.max_markdown_chars:
            raise LimitError(f"{name} is over {limits.max_markdown_chars} characters")
        with self._lock:
            used = sum(blob.size for blob in self.blobs.values())
            if used + len(data) > limits.max_total_blob_bytes:
                raise LimitError(f"the session's blobs would be {used + len(data)} bytes; at "
                                 f"most {limits.max_total_blob_bytes}")
            handle = f"b{next(self._blob_numbers)}"
            self.blobs[handle] = Blob(handle, name, mime, data)
        return handle

    def blob(self, handle: str) -> Blob:
        """The blob ``handle``; ``not_found`` lists the handles there are."""
        with self._lock:
            blob = self.blobs.get(handle)
            if blob is None:
                raise ToolError("not_found", f"no blob {handle!r}",
                                valid_options=[f"{b.handle} ({b.name})"
                                               for b in self.blobs.values()])
            return blob

    # -- refs --------------------------------------------------------------------------------

    # -- datasets ----------------------------------------------------------------------------

    def dataset(self, address: str, *, field: str | None = None) -> DatasetEntry:
        """The dataset ``address`` names (``d:by_region``, ``d:by_region[total]``, or the
        bare id); ``not_found`` lists the ids there are."""
        found = dataset_id(address) if isinstance(address, str) and address.startswith(
            DATASET_PREFIX) else address
        with self._lock:
            entry = self.datasets.get(found) if isinstance(found, str) else None
            if entry is None:
                raise ToolError("not_found", f"no dataset {DATASET_PREFIX}{found}",
                                field=field, valid_options=self.dataset_ids())
            return entry

    def dataset_ids(self) -> list[str]:
        """Every dataset's address, ``d:`` and its id, in the order defined."""
        with self._lock:
            return [entry.address for entry in self.datasets.values()]

    def dataset_entries(self) -> list[DatasetEntry]:
        """Every dataset, in the order defined."""
        with self._lock:
            return list(self.datasets.values())

    def keep_datasets(self, entries: Iterable[DatasetEntry]) -> None:
        """Keep datasets a call defined: all, or none and ``limit``.  An id that exists is
        replaced; a new one needs room under ``Limits.max_datasets``."""
        entries = list(entries)
        if not entries:
            return
        limits = self.limits
        with self._lock:
            new = {entry.id for entry in entries} - set(self.datasets)
            if len(self.datasets) + len(new) > limits.max_datasets:
                raise ToolError("limit", f"{len(self.datasets)} datasets are kept; at most "
                                f"{limits.max_datasets}: reuse an id to replace one",
                                valid_options=self.dataset_ids())
            for entry in entries:
                for doc in {source.doc for source in (entry, *entry.also)}:
                    if doc is not None and doc not in self.documents:
                        entry.document_closed(doc)   # closed while the call ran (a batch)
                self.datasets.pop(entry.id, None)
                self.datasets[entry.id] = entry

    def drop_dataset(self, address: str) -> None:
        """Forget a dataset (the application's housekeeping; no tool does this)."""
        entry = self.dataset(address)
        with self._lock:
            self.datasets.pop(entry.id, None)

    # -- outputs -----------------------------------------------------------------------------

    def add_output(self, output: Output) -> None:
        if self.on_output is not None:
            self.on_output(output)
            return
        with self._lock:
            self.outputs.append(output)

    def take_outputs(self) -> list[Output]:
        """The outputs saved since the last call, handed over and forgotten."""
        with self._lock:
            outputs, self.outputs = self.outputs, []
        return outputs

    # -- budgets and the clock -----------------------------------------------------------------

    def new_round(self) -> None:
        """Start a round (the application calls this per user message, say): the per-round
        image budget (``Limits.image_budget_per_round``) starts again; the session's does not."""
        with self._lock:
            self.images_this_round = 0
            self.rounds += 1

    def images_remaining(self) -> int | None:
        """Images still allowed now: the smaller of what the session's and the round's
        budgets leave; ``None`` when neither caps."""
        with self._lock:
            left = [budget - used for budget, used in (
                (self.limits.image_budget, self.images_used),
                (self.limits.image_budget_per_round, self.images_this_round))
                if budget is not None]
            return max(0, min(left)) if left else None

    def check_images(self, count: int) -> None:
        """Refuse with ``limit``, as :meth:`reserve_images` would, when ``count`` images
        would pass the session's or the round's budget -- counting none: a format asks
        before it renders, so a call that will be refused costs nothing."""
        limits = self.limits
        with self._lock:
            if limits.image_budget is not None and self.images_used + count > limits.image_budget:
                self._over_budget("session", limits.image_budget, self.images_used)
            per_round = limits.image_budget_per_round
            if per_round is not None and self.images_this_round + count > per_round:
                self._over_budget("round", per_round, self.images_this_round)

    def _over_budget(self, which: str, limit: int, used: int) -> None:
        if which == "session":
            raise ToolError("limit", f"the session's image budget is {limit} and {used} are "
                            "used; work from text (describe, check) from here", details={
                                "budget": "session", "limit": limit,
                                "remaining": max(0, limit - used)})
        raise ToolError("limit", f"this round's image budget is {limit} and {used} are used; "
                        "render again next round",
                        details={"budget": "round", "limit": limit,
                                 "remaining": max(0, limit - used)})

    def reserve_images(self, count: int) -> None:
        """Count ``count`` images against the session's and the round's budgets, or refuse
        with ``limit``."""
        with self._lock:
            self.check_images(count)
            self.images_used += count
            self.images_this_round += count

    def release_images(self, count: int) -> None:
        """Give back ``count`` images :meth:`reserve_images` counted that the model is never
        sent (a ``read_batch`` op's that did not fit its reply, round 35): the budgets count
        what is shown."""
        with self._lock:
            self.images_used = max(0, self.images_used - count)
            self.images_this_round = max(0, self.images_this_round - count)

    def now(self) -> _dt.datetime:
        """The session clock's time: every date a tool writes comes from here."""
        return self.clock()

    def describe(self) -> dict[str, Any]:
        with self._lock:
            data: dict[str, Any] = {"blobs": [blob.describe() for blob in self.blobs.values()]}
            if self.datasets:
                data["datasets"] = [entry.describe() for entry in self.datasets.values()]
            return data

    # -- internals ---------------------------------------------------------------------------


class SessionView:
    """A session as one agent uses it: :meth:`Session.view`.

    It is the session -- every attribute and method but :attr:`roles` and :attr:`context`
    is the session's own, read through, so documents, undo history, refs, datasets,
    outputs, the call log and every lock are shared with the session and its other views
    -- with roles and a context of its own, both fixed when it is made.  So threads may use
    views of one session at once exactly as they may use the session: a call locks its
    documents, whichever view it came through.  Nothing is set on a view (set it on
    :attr:`session`).

    Its roles are some of its session's: a view narrows, never widens.  The session's
    roles are the most the application allows anything in the conversation; a view handed
    to an agent -- and any view made of that view -- can only take away from them, so no
    holder of a view can give itself a role it was not given.  ``context`` adds to the
    context of the view it is made from (its keys win).  The view's roles are taken when it
    is made: a session whose :attr:`Session.roles` is narrowed later refuses, at its next
    call, a view's role it no longer has (``ValueError``).
    """

    __slots__ = ("session", "roles", "context")

    def __init__(self, session: "Session | SessionView", *, roles: Any = None,
                 context: Mapping[str, Any] | None = None) -> None:
        base = session.session if isinstance(session, SessionView) else session
        if not isinstance(base, Session):
            raise ArgumentTypeError(f"a view is of a Session, not {type(session).__name__}")
        given_roles, given_context = narrowed(session.roles, session.context, roles, context)
        object.__setattr__(self, "session", base)
        object.__setattr__(self, "roles", given_roles)
        object.__setattr__(self, "context", given_context)

    def view(self, *, roles: Any = None, context: Mapping[str, Any] | None = None,
             ) -> "SessionView":
        """A narrower view: ``roles`` some of this view's, ``context`` added to its."""
        return SessionView(self, roles=roles, context=context)

    def undo(self, doc_id: str, steps: int = 1, *, scope: str | None = None) -> int:
        """The session's ``undo`` (:meth:`~.hosted.HostedSession.undo`) as this view's
        caller: its own changes when it has a context, the latest whoever made them when it
        has none."""
        return self.session.undo(doc_id, steps, scope=scope, caller=self.context)

    def redo(self, doc_id: str, steps: int = 1, *, scope: str | None = None) -> int:
        """The session's ``redo`` as this view's caller (see :meth:`undo`)."""
        return self.session.redo(doc_id, steps, scope=scope, caller=self.context)

    def __getattr__(self, name: str) -> Any:
        return getattr(object.__getattribute__(self, "session"), name)

    def __setattr__(self, name: str, value: Any) -> None:
        raise AttributeError(f"a session view sets nothing: set {name} on its session "
                             "(view.session), or make another view")

    def __repr__(self) -> str:
        return (f"<SessionView of {self.session.id} roles={list(self.roles)} "
                f"context={dict(self.context)}>")


def narrowed(roles: Sequence[str], context: Mapping[str, Any], wanted: Any = None,
             more: Mapping[str, Any] | None = None) -> tuple[tuple[str, ...],
                                                              Mapping[str, Any]]:
    """``roles`` and ``context`` narrowed by ``wanted`` -- a role set (``None``: as they
    are), which must be some of ``roles`` -- and added to by ``more``: a ``ValueError``
    for a role ``roles`` does not have, a ``TypeError`` for a context that is no mapping."""
    if wanted is None:
        found = tuple(roles)
    else:
        found = role_set(wanted)
        extra = [role for role in found if role not in roles]
        if extra:
            raise ArgumentError(f"{', '.join(extra)} is not among this session's roles "
                                f"({', '.join(roles)}): a view or a call narrows the session's "
                                "roles, never widens them -- make the session with every role "
                                "its agents need (toolbox.session(roles=...)) and give each "
                                "agent a view of some of them")
    if more is None:
        return found, context
    if not isinstance(more, Mapping):
        raise ArgumentTypeError(f"context takes a mapping (a dict), not {type(more).__name__}")
    return found, MappingProxyType({**context, **more})


#: No context: what a call made on a session itself sees.
NO_CONTEXT: Mapping[str, Any] = Session.context


def _resolve_in(doc_id: str, value: str, known: Mapping[str, str]) -> str:
    """``value`` as an address in ``doc_id`` whose refs are ``known``
    (:meth:`Session.resolve_ref`)."""
    match = REF_USE.match(value)
    if match is None:
        folded = _folded_use(value, known)
        if folded is not None:
            match = REF_USE.match(folded)
    if match is None:
        meant = _misspelt_ref(value, known)
        if meant is not None:
            raise ToolError("not_found", f"{value!r} is no ref; did you mean ${meant}? "
                            "A ref is lowercase",
                            valid_options=[f"${key}" for key in sorted(known)])
        return value
    name, rest = match.group(1), match.group(2) or ""
    if name not in known:
        raise ToolError("not_found", f"no ref ${name} in {doc_id}",
                        valid_options=[f"${key}" for key in sorted(known)])
    return known[name] + rest


def _require_bytes(data: Any, what: str) -> bytes:
    """Bytes only: a path, a string or a file object is refused, by design (no paths)."""
    if isinstance(data, (bytearray, memoryview)):
        return bytes(data)
    if not isinstance(data, bytes):
        kind = "a path" if isinstance(data, (str, PathLike)) else type(data).__name__
        raise ArgumentTypeError(f"{what} takes bytes, not {kind}: the tool layer reads no files")
    return data

