"""Size limits, timeouts and budgets, and the checks run when bytes come in.

Everything the application registers -- a document to open, an image, a template, a
Markdown file -- is checked here before any library sees it: its size, what its first bytes
say it is, an image's decoded size read from its header, and a ZIP's central directory for
the signs of a zip bomb.  Nothing is decompressed to check it.
"""

from __future__ import annotations

import io
import re
import struct
import warnings
import zipfile
from collections.abc import Iterable, Mapping
from dataclasses import dataclass, fields
from typing import Any

MB = 1024 * 1024


@dataclass(frozen=True)
class Limits:
    """Every limit of a session; all configurable by the application.

    A field is read by the Rust host, by the pool of the application's own tools
    (:data:`POOL_FIELDS`), or by nothing (:data:`UNREAD_FIELDS`: kept so that applications
    setting it are not refused; a toolbox given one with another value than its default warns
    once)."""

    # documents and inputs
    max_documents: int = 4
    max_package_bytes: int = 200 * MB
    #: Two packages of ``max_package_bytes`` (user ruling 2026-12-09).
    max_total_document_bytes: int = 400 * MB
    max_parts: int = 2000
    #: What a package's parts may expand to, together: for a document, a blob, another
    #: editor's version (``refresh``), a redline's base and a package inside a document.  A zip
    #: of data exports is streamed, never held whole, so it has the data tools' own limits (2 GiB
    #: and 1,000 times) while this and ``max_compression_ratio`` have their default values; any
    #: other value holds for it too.
    max_uncompressed_bytes: int = 500 * MB
    #: A part may expand at most this many times (checked on parts over 1 MB uncompressed);
    #: for the same packages.
    max_compression_ratio: int = 200
    #: A package of ``max_package_bytes`` is sent as a blob, and two of them fit (user ruling
    #: 2026-12-09).
    max_blob_bytes: int = 200 * MB
    max_total_blob_bytes: int = 400 * MB
    max_image_bytes: int = 20 * MB
    max_image_pixels: int = 40_000_000
    max_markdown_chars: int = 200_000
    # results
    max_result_chars: int = 24_000
    max_list_items: int = 50
    max_images_per_call: int = 4
    max_image_edge: int = 2576
    #: The cells one call that writes cells writes at most.  5,000 is the model's default; an
    #: application writing large blocks itself may raise it (round 63, R3.9).  A call over it,
    #: or with any cell refused, is refused whole: nothing is written, so a write is never left
    #: half done.
    max_cells_per_write: int = 5_000
    #: The cells one application's whole read of cells (``read_cells``) gives at most;
    #: ``None``: no cap.  A service may set it so that one read cannot hold a huge target in
    #: memory at once; past it the read is refused (``limit``), naming the paged read that
    #: holds one page at a time (round 69).
    max_read_cells: int | None = None
    #: The pages one ``render`` draws at most (each format's own page; the libraries' READMEs
    #: say which); 4 is the model's default.
    max_pages_per_render: int = 4
    #: Images a session may return in all, every round together; ``None``: no cap.  At
    #: 1280x720 px an image is about 1,200 tokens, so 40 is about 48,000 of context.
    image_budget: int | None = 40
    #: Images per round, where the application starts each round (a user message, say)
    #: with :meth:`~.session.Session.new_round`; ``None``: no per-round cap.  With it, a long
    #: conversation can lift ``image_budget`` (or set ``None``) and still bound each round.
    image_budget_per_round: int | None = None
    # batches
    max_batch_ops: int = 200
    #: The whole reply of one ``read_batch`` (round 32, R15), in characters: each op is
    #: answered within ``max_result_chars``, as if called alone, and its answers together
    #: within this; what does not fit is listed, with the call that asks for it.  At most
    #: about 24,000 tokens.  Never less than ``max_result_chars``.
    max_read_batch_chars: int = 96_000
    # datasets (``d:<id>``, :mod:`.datasets`)
    #: Datasets a session keeps at once; defining an id that exists replaces it.
    max_datasets: int = 50
    #: Values (rows times columns) in one dataset; its sources are not counted.
    max_dataset_cells: int = 50_000
    # data exports (the data tools, ``Toolbox(data_dir=...)``)
    #: The bytes of one field of an export (a CSV field, a JSON value), read whole up to it;
    #: an export with a longer field is refused naming its whole length, its record and its
    #: column, and this setting (round 65, L1).  An application raises or lowers it.
    max_field_bytes: int = 2 * MB
    # deadlines, in seconds
    #: The deadline of an application's own task in the pool (:meth:`~.dispatch.Call.run`)
    #: that is given none; :meth:`render_timeout_for` gives a task of many items more.
    #: Starting a worker and warming it never counts against it (``worker_start_timeout``
    #: bounds that).  The Rust host does not read it: a format's ``render`` runs there.
    render_timeout: float = 20.0
    #: How long laying a document out may take in one call, from the call's start: past it,
    #: what reads the layout says so and the call goes on (the Rust host's).
    layout_timeout: float = 30.0
    #: Not read by anything.  Kept so that applications setting it are not refused.
    soft_deadline: float = 10.0
    #: The whole of one ``batch`` call: its ops and the checks after them.
    batch_timeout: float = 120.0
    #: Not read by anything, nor is ``block_redo_cpu``: the Rust host has its own rule for a
    #: change another call's change came before.  Kept so that applications setting them are
    #: not refused.
    block_tries: int = 3
    block_redo_cpu: float = 2.0
    #: Starting one worker process of the pool and running its ``warm_up``, apart from any
    #: call's deadline.
    worker_start_timeout: float = 120.0
    #: Waiting for a free worker, for a task whose own deadline counts from when a worker takes
    #: it (:meth:`~.dispatch.Call.run` with ``queued=True`` or in the render lane), so a busy
    #: pool does not time out work that never started.
    worker_queue_timeout: float = 300.0
    #: Not read by anything: checks run on the Rust host.  Kept so that applications setting it
    #: are not refused.
    snapshot_workers: int | None = None
    #: How many workers the pool's render lane (an application's own long tasks,
    #: :mod:`.worker`'s notes) may hold at once; ``None``: all of them.  Its tasks already
    #: yield to every other task waiting for a worker; a number keeps the other workers free
    #: of them.  The Rust host's renders are not counted.
    render_workers: int | None = None
    #: Tasks past their deadline a ``runner="threads"`` toolbox lets run on before it refuses
    #: new work (:class:`~.worker.ThreadRunner`'s ``max_abandoned``); ``None``: its size.
    max_abandoned_threads: int | None = None
    # caches, in entries per document
    #: Not read by anything, nor is ``check_cache_size``: the Rust host keeps what it draws and
    #: checks within its own budgets, by bytes.  Kept so that applications setting them are
    #: not refused.
    render_cache_size: int = 16
    check_cache_size: int = 16
    #: Rendered images (PNG) kept in memory by their content, per open document, in bytes:
    #: 128 MB holds a few hundred views at 1,280 px.  They go when the document closes.
    #: Nothing is written to disk.
    image_cache_bytes: int = 128 * MB
    #: Not read: the Rust host keeps a document's embedded fonts with the document, within
    #: its own budget.  Kept so that applications setting it are not refused.
    font_cache_bytes: int = 32 * MB
    #: Decoded pictures the host keeps for drawing pages as images, in bytes: one cache per
    #: host (per toolbox, for each set of session font folders and limits), every session's
    #: documents together, so a picture repeated across pages and renders is decoded once
    #: (the formats' docs say which draw with it).  The least recently used go first; the
    #: cache goes when the toolbox is closed (:meth:`~.dispatch.Toolbox.close`).  A picture
    #: takes about 3 MB at 1,280 px.
    picture_cache_bytes: int = 64 * MB
    #: Per open document, in bytes: its versions as the Rust host read them (their parts'
    #: lists and links, the parsed parts aside), kept so one call does not read the same
    #: version again for its edit, its checks and what it touched; the oldest let go first.
    version_cache_bytes: int = 32 * MB

    def render_timeout_for(self, count: int) -> float:
        """A deadline for one own task of ``count`` items (images it draws, say):
        ``render_timeout`` per :data:`RENDER_ITEMS` begun, so a long task is not killed for
        its length."""
        return self.render_timeout * max(1, -(-int(count) // RENDER_ITEMS))

    def stated(self) -> dict[str, str]:
        """The numbers a tool's definition states of these limits, by the place its text
        holds for each (``{max_batch_ops}``: :func:`in_places`).  A definition states a limit's number in no other way, so it is true of
        the toolbox it is sent for."""
        # (a format's render holds to the images alone, or to the pages too: what both allow)
        numbers = {"images_per_render": min(self.max_images_per_call, self.max_pages_per_render),
                   "rows_per_page": min(self.max_list_items, MAX_ROWS),
                   "max_batch_ops": self.max_batch_ops,
                   "max_cells_per_write": self.max_cells_per_write}
        return {place: f"{number:,}" for place, number in numbers.items()}


#: The fields the pool of the application's own tools reads (:mod:`.worker`,
#: :meth:`~.dispatch.Call.run`); the Rust host reads every other field but
#: :data:`UNREAD_FIELDS`.
POOL_FIELDS = frozenset({"render_timeout", "worker_start_timeout", "worker_queue_timeout",
                         "render_workers", "max_abandoned_threads"})

#: The fields nothing reads any more, each with what holds instead.
UNREAD_FIELDS: Mapping[str, str] = {
    "soft_deadline": "a call has no soft deadline",
    "block_tries": "the Rust host has its own rule for changes that meet",
    "block_redo_cpu": "the Rust host has its own rule for changes that meet",
    "snapshot_workers": "checks run on the Rust host",
    "render_cache_size": "image_cache_bytes bounds what is kept",
    "check_cache_size": "the Rust host keeps checks within its own budget",
    "font_cache_bytes": "the Rust host keeps a document's fonts within its own budget",
}

_warned: set[str] = set()


def warn_unread(limits: Limits, host_fields: Iterable[str]) -> None:
    """Warn, once per field and process, of a value ``limits`` sets that nothing keeps: a
    field of :data:`UNREAD_FIELDS`, or one neither the Rust host (``host_fields``) nor the pool
    reads (an application's own subclass's)."""
    read = POOL_FIELDS.union(host_fields)
    for field in fields(limits):
        if field.name in read or field.name in _warned or getattr(limits, field.name) == field.default:
            continue
        _warned.add(field.name)
        why = UNREAD_FIELDS.get(field.name, "no such limit is known")
        warnings.warn(f"Limits.{field.name} is set, and nothing reads it: {why}", UserWarning, stacklevel=2)


#: The most rows one page of a read holds, whatever ``Limits.max_list_items``.
MAX_ROWS = 500

_PLACE = re.compile(r"\{([a-z_]+)\}")


def in_places(value: Any, numbers: Mapping[str, str]) -> Any:
    """``value`` (a text, or a schema) with each place of ``numbers`` in its texts filled;
    any other braces are kept."""
    if isinstance(value, str):
        return _PLACE.sub(lambda found: numbers.get(found[1], found[0]), value)
    if isinstance(value, Mapping):
        return {key: in_places(item, numbers) for key, item in value.items()}
    if isinstance(value, list):
        return [in_places(item, numbers) for item in value]
    return value


#: The items one ``render_timeout`` covers (:meth:`Limits.render_timeout_for`).
RENDER_ITEMS = 4


class LimitError(ValueError):
    """Bytes the application registered that break a limit or are not what they claim.

    Raised to the application, which registered them; a tool that meets one reports the
    ``limit`` error code instead.  A broken limit carries its numbers, as the tool's refusal
    does: ``limit`` (the most it allows), ``given`` (what was given) and ``setting`` (the
    :class:`Limits` field that sets it), each ``None`` for bytes that are not what they claim;
    :attr:`details` holds them as a dict.
    """

    def __init__(self, message: str, *, limit: int | None = None, given: int | None = None,
                 setting: str | None = None) -> None:
        super().__init__(message)
        self.limit = limit
        self.given = given
        self.setting = setting

    @classmethod
    def from_details(cls, message: str, details: Mapping[str, Any]) -> "LimitError":
        """The error of ``message`` with a refusal's ``details`` (``{limit, given, setting}``,
        or empty)."""
        return cls(message, limit=details.get("limit"), given=details.get("given"),
                   setting=details.get("setting"))

    @property
    def details(self) -> dict[str, Any]:
        """``{limit, given, setting}``, as a tool's ``limit`` refusal has them; empty where
        no limit was broken."""
        if self.setting is None:
            return {}
        return {"limit": self.limit, "given": self.given, "setting": self.setting}

    def __reduce__(self) -> Any:
        # Pickles whole, so one raised in a worker process keeps its numbers.
        return (_rebuild_limit, (str(self), self.details))


def _rebuild_limit(message: str, details: dict[str, Any]) -> LimitError:
    return LimitError.from_details(message, details)


#: First bytes and the type they announce.
_MAGIC: tuple[tuple[bytes, str], ...] = (
    (b"\x89PNG\r\n\x1a\n", "image/png"),
    (b"\xff\xd8\xff", "image/jpeg"),
    (b"GIF87a", "image/gif"),
    (b"GIF89a", "image/gif"),
    (b"BM", "image/bmp"),
    (b"II*\x00", "image/tiff"),
    (b"MM\x00*", "image/tiff"),
    (b"PK\x03\x04", "application/zip"),
    (b"PK\x05\x06", "application/zip"),
    (b"%PDF-", "application/pdf"),
    (b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", "application/x-ole-storage"),
)

#: Types whose content is text, recognised by extension and checked to decode as UTF-8.
TEXT_TYPES = {".md": "text/markdown", ".markdown": "text/markdown", ".txt": "text/plain",
              ".csv": "text/csv", ".json": "application/json", ".svg": "image/svg+xml"}


def sniff(data: bytes, name: str = "") -> str:
    """The type ``data`` is, from its first bytes; text types from the name's extension."""
    for magic, mime in _MAGIC:
        if data.startswith(magic):
            return mime
    if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        return "image/webp"
    if data[:4] in (b"\x01\x00\x00\x00", b"\xd7\xcd\xc6\x9a"):
        return "image/x-emf" if data[40:44] == b" EMF" else "image/x-wmf"
    extension = "." + name.rpartition(".")[2].lower() if "." in name else ""
    if extension in TEXT_TYPES:
        try:
            data.decode("utf-8")
        except UnicodeDecodeError:
            return "application/octet-stream"
        return TEXT_TYPES[extension]
    return "application/octet-stream"


def check_declared_type(data: bytes, name: str, declared: str | None) -> str:
    """The blob's type: what its bytes say, which must agree with what the caller declared.

    A declared ZIP-based type (an Office package) is accepted for ZIP bytes; a declared
    type the bytes cannot confirm is refused, so a renamed executable is not an image.
    """
    found = sniff(data, name)
    if declared is None:
        return found
    if declared == found:
        return declared
    if found == "application/zip" and (declared.endswith("+zip") or "officedocument" in declared
                                       or declared.startswith("application/vnd.")):
        return declared
    if found == "image/x-emf" and declared in ("image/emf", "image/x-emf"):
        return declared
    if found == "image/x-wmf" and declared in ("image/wmf", "image/x-wmf"):
        return declared
    raise LimitError(f"{name or 'the blob'} is declared {declared} but its bytes are {found}")


def image_size(data: bytes) -> tuple[int, int] | None:
    """An image's pixel size from its header (PNG, JPEG, GIF, BMP, WebP), or ``None``."""
    try:
        if data.startswith(b"\x89PNG\r\n\x1a\n") and data[12:16] == b"IHDR":
            return struct.unpack(">II", data[16:24])
        if data[:6] in (b"GIF87a", b"GIF89a"):
            return struct.unpack("<HH", data[6:10])
        if data.startswith(b"BM"):
            width, height = struct.unpack("<ii", data[18:26])
            return abs(width), abs(height)
        if data.startswith(b"\xff\xd8"):
            return _jpeg_size(data)
        if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
            return _webp_size(data)
    except struct.error:
        return None
    return None


def _jpeg_size(data: bytes) -> tuple[int, int] | None:
    index = 2
    while index + 9 < len(data):
        if data[index] != 0xFF:
            index += 1
            continue
        marker = data[index + 1]
        if marker in (0xD8, 0x01) or 0xD0 <= marker <= 0xD7 or marker == 0xFF:
            index += 1 if marker == 0xFF else 2
            continue
        length = struct.unpack(">H", data[index + 2:index + 4])[0]
        if 0xC0 <= marker <= 0xCF and marker not in (0xC4, 0xC8, 0xCC):
            height, width = struct.unpack(">HH", data[index + 5:index + 9])
            return width, height
        index += 2 + length
    return None


def _webp_size(data: bytes) -> tuple[int, int] | None:
    chunk = data[12:16]
    if chunk == b"VP8X":
        width = int.from_bytes(data[24:27], "little") + 1
        height = int.from_bytes(data[27:30], "little") + 1
        return width, height
    if chunk == b"VP8 ":
        width, height = struct.unpack("<HH", data[26:30])
        return width & 0x3FFF, height & 0x3FFF
    if chunk == b"VP8L":
        bits = int.from_bytes(data[21:25], "little")
        return (bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1
    return None


def check_image(data: bytes, limits: Limits, name: str = "") -> tuple[int, int] | None:
    """Refuse an image over the byte or decoded-pixel limit; return its size if known."""
    label = name or "the image"
    if len(data) > limits.max_image_bytes:
        raise LimitError(f"{label} is {len(data)} bytes; at most {limits.max_image_bytes}")
    size = image_size(data)
    if size and size[0] * size[1] > limits.max_image_pixels:
        raise LimitError(f"{label} is {size[0]}x{size[1]} pixels; at most "
                         f"{limits.max_image_pixels} decoded")
    return size


def check_package(data: bytes, limits: Limits, name: str = "") -> None:
    """Refuse a ZIP package that is too large, has too many parts, or looks like a bomb.

    Reads only the central directory: the declared sizes are what the archive would expand
    to, and :mod:`zipfile` refuses to read past a declared size, so they bound the real one.
    """
    label = name or "the package"
    if len(data) > limits.max_package_bytes:
        raise LimitError(f"{label} is {len(data)} bytes; at most {limits.max_package_bytes}")
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            infos = archive.infolist()
    except (zipfile.BadZipFile, ValueError, EOFError) as exc:
        raise LimitError(f"{label} is not a readable ZIP package: {exc}") from None
    if len(infos) > limits.max_parts:
        raise LimitError(f"{label} has {len(infos)} parts; at most {limits.max_parts}")
    total = sum(info.file_size for info in infos)
    if total > limits.max_uncompressed_bytes:
        raise LimitError(f"{label} expands to {total} bytes; at most "
                         f"{limits.max_uncompressed_bytes}")
    for info in infos:
        if info.file_size > MB and info.file_size > limits.max_compression_ratio * max(
                info.compress_size, 1):
            raise LimitError(f"{label}: {info.filename} expands {info.file_size} bytes from "
                             f"{info.compress_size}; over the ratio limit")
