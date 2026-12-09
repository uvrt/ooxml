"""Where Office for Mac finds a face, read in place: Word's lookup.

Office draws from three places, and only one of them is a place other programs look:

1. **The application's bundle** -- ``Microsoft Word.app/Contents/Resources/DFonts``
   (:data:`WORD_FONTS`), where Office keeps Aptos,
   Calibri, Cambria, Consolas and some two hundred other faces that macOS does not list;
2. **macOS's own fonts** -- ``/System/Library/Fonts`` (and ``Supplemental``),
   ``/Library/Fonts``, ``~/Library/Fonts`` (:data:`MACOS_FONT_DIRS`);
3. **Office's cloud-font cache** -- ``~/Library/Group Containers/UBF8T346G9.Office/
   FontCache/4/CloudFonts`` (:data:`OFFICE_CLOUD_FONTS`), one folder per family, where
   Office downloads faces on demand: Aptos Display, the heading face of every deck and
   document Office 365 makes, lives only here (:func:`cloud_font_dirs`).

**Which wins is per application, and measured** (:class:`Application`):

* **Word lays out with macOS's copy and draws with its bundle's** (docx2svg ROADMAP.md
  2.4): Times New Roman's line pitch and Greek kern pairs are macOS's v5.01, the outlines
  in its PDF the bundle's v7.00.  Symbol is the exception (:attr:`Application.prefer_bundle`):
  Word lays it out from its bundle -- a bullet line of ``sample-resume.docx`` is SymbolMT's
  1.2251 em, not the system Symbol's 1.0.  The cloud cache comes last.

No family is in both a bundle and the cloud cache, or in macOS and the cache, so the
cache's place is moot today; it comes last for both.

What is here:

* the locations, :func:`system_font_dirs` (elsewhere than macOS, the usual places) and
  :func:`cloud_font_dirs`, and an application's own folders (:func:`user_font_dirs`:
  given explicitly, or in ``OOXML_FONT_DIRS``), searched before all of them;
* a reader of the font tables a lookup and a layout need, standard library only
  (:class:`Face`: names, style, the ``cmap``, advances, the legacy ``kern`` table);
* the faces CSS font matching picks, as resvg's font database applies it
  (:func:`css_match`).

**Nothing is copied.**  Files are read where they are installed: a few header tables to
learn a face's names and style, and its advances and kern pairs when a layout needs them.
Only paths and numbers leave this module; no font file enters an SVG, a repository or any
file this library writes.  Where the folders are absent -- another operating system, a Mac
without Office, CI -- every function here answers "nothing found".
"""

from __future__ import annotations

import os
import struct
import sys
import threading
from dataclasses import dataclass
from pathlib import Path

__all__ = [
    "FONT_DIRS_ENV",
    "MACOS_FONT_DIRS",
    "OFFICE_CLOUD_FONTS",
    "WORD",
    "WORD_FONTS",
    "Application",
    "FontError",
    "cloud_font_dirs",
    "css_match",
    "env_font_dirs",
    "font_dirs",
    "refresh_font_dirs",
    "system_font_dirs",
    "user_font_dirs",
    "weight_order",
    "with_subfolders",
]

#: Word's own fonts, inside the application bundle.
WORD_FONTS = Path("/Applications/Microsoft Word.app/Contents/Resources/DFonts")

#: Where Office for Mac keeps the faces it downloads on demand, one folder per family.
OFFICE_CLOUD_FONTS = (
    Path.home() / "Library" / "Group Containers" / "UBF8T346G9.Office" / "FontCache" / "4"
    / "CloudFonts"
)

#: macOS's font folders, in the order its own font list reads them.
MACOS_FONT_DIRS = (
    Path("/System/Library/Fonts"),
    Path("/System/Library/Fonts/Supplemental"),
    Path("/Library/Fonts"),
    Path.home() / "Library" / "Fonts",
)

#: The environment variable naming an application's own font folders, ``os.pathsep``
#: separated (``:`` on macOS and Linux, ``;`` on Windows): read by docx2svg and the agents
#: wherever no ``font_dirs`` is given (:func:`user_font_dirs`).
FONT_DIRS_ENV = "OOXML_FONT_DIRS"


@dataclass(frozen=True)
class Application:
    """One Office application's font order, as measured (the module docstring).

    ``layout`` and ``drawing`` are the locations searched, in order, for the copy of a
    face the application lays text out with and the copy it draws: its bundle (named
    after it, ``"powerpoint"`` or ``"word"``), ``"system"`` and ``"cloud"``.
    ``prefer_bundle`` names families (lowercased) laid out from the bundle although an
    earlier location has them.
    """

    name: str
    bundle: Path
    layout: tuple[str, ...]
    drawing: tuple[str, ...]
    prefer_bundle: frozenset = frozenset()

    def order(self, purpose: str = "layout") -> tuple[str, ...]:
        if purpose not in ("layout", "drawing"):
            raise ValueError(f"no font order for {purpose!r}; 'layout' or 'drawing'")
        return self.layout if purpose == "layout" else self.drawing


#: Word lays out with macOS's copy -- Symbol from its bundle -- and draws with its bundle's.
WORD = Application("word", WORD_FONTS, ("system", "word", "cloud"), ("word", "system", "cloud"),
                   prefer_bundle=frozenset({"symbol"}))


def system_font_dirs() -> tuple[Path, ...]:
    """The operating system's font folders that exist here.

    macOS's are the ones measured against Office.  Elsewhere they are the usual places,
    every folder under them included, so a host face is measured from the same file the
    rasteriser draws it with; no Office runs there to say otherwise.
    """
    if sys.platform == "darwin":
        return tuple(path for path in MACOS_FONT_DIRS if path.is_dir())
    home = Path.home()
    if os.name == "nt":
        windir = Path(os.environ.get("WINDIR", "C:/Windows"))
        roots = [windir / "Fonts", home / "AppData/Local/Microsoft/Windows/Fonts"]
    else:
        roots = [Path("/usr/share/fonts"), Path("/usr/local/share/fonts"),
                 home / ".local/share/fonts", home / ".fonts"]
    out: list[Path] = []
    for root in roots:
        out.extend(_folders_under(root))
    return tuple(out)


def cloud_font_dirs(root: Path | None = None) -> tuple[Path, ...]:
    """The family folders of Office's cloud-font cache (:data:`OFFICE_CLOUD_FONTS`, or
    ``root``), sorted; none where it is absent or unreadable.  Listed once and kept while
    the cache folder's modification time stands (a family Office downloads is a new
    folder in it); :func:`refresh_font_dirs` forgets it."""
    root = Path(root or OFFICE_CLOUD_FONTS)
    try:
        stamp = os.stat(root).st_mtime_ns
    except OSError:
        return ()
    with _CACHE_LOCK:
        cached = _CLOUD_CACHE.get(root)
    if cached is not None and cached[0] == stamp:
        return cached[1]
    try:
        found = tuple(sorted(path for path in root.iterdir() if path.is_dir()))
    except OSError:
        return ()
    with _CACHE_LOCK:
        _CLOUD_CACHE[root] = (stamp, found)
    return found


def env_font_dirs(environ=None) -> tuple[Path, ...]:
    """The folders :data:`FONT_DIRS_ENV` names, in its order (``~`` expanded, empty
    entries skipped); none where it is unset.  ``environ`` is :data:`os.environ` by
    default."""
    value = (os.environ if environ is None else environ).get(FONT_DIRS_ENV, "")
    return tuple(Path(part.strip()).expanduser() for part in value.split(os.pathsep) if part.strip())


def user_font_dirs(font_dirs=None, *, environ=None) -> tuple[Path, ...]:
    """An application's own font folders: ``font_dirs`` when it is given -- a sequence of
    paths, or one path; an empty sequence is "none", and the environment is not read --
    and otherwise :func:`env_font_dirs`.

    **Precedence**: the explicit argument, then :data:`FONT_DIRS_ENV`; whichever applies
    is *added* to the operating system's folders and searched before them, never in
    place of them.  The folders are returned as given; :func:`with_subfolders` lists
    what a one-level index must read."""
    if font_dirs is None:
        found = env_font_dirs(environ)
    else:
        if isinstance(font_dirs, (str, os.PathLike)):
            font_dirs = [font_dirs]
        found = tuple(Path(os.fspath(path)).expanduser() for path in font_dirs)
    # Once per process per folder: said when a folder (or the library) is on WSL's mount of
    # a Windows drive or a network file system, where every font file opened is slow.
    from . import slowfs

    slowfs.check_package()
    if found:
        slowfs.warn_if_slow(found)
    return found


# --------------------------------------------------------------------------------------
# The folder walks, cached per process
# --------------------------------------------------------------------------------------
#
# Every text measurement asks for the application's folders and the folders under them,
# and a walk reads every entry of every folder (a stat each, where the entry type is not
# in the listing): on a slow mount -- a network share, WSL's 9p -- that was most of an
# agent's run.  So a root's walk is kept, with the modification time of every folder it
# found, and reused while those times stand: one stat per folder, none per file.  A file
# added to or removed from any folder, however deep, changes that folder's time (not its
# parent's -- which is why every folder is checked, not just the root); a new subfolder
# changes its parent's.  Then the root is walked again, so the next lookup sees the folder
# as it is now.
#
# What a folder's time does not show -- a font file rewritten in place under the same
# name, or a change within the same tick on a file system whose times are coarse (FAT's
# two seconds) -- :func:`refresh_font_dirs` picks up: it forgets every walk.
# The cache is keyed by each folder as given, so two sessions with different folders
# never see each other's faces.

_CACHE_LOCK = threading.Lock()
#: root -> (((folder, st_mtime_ns), ...) for the root and every folder under it, the folders)
_WALK_CACHE: dict[Path, tuple[tuple[tuple[Path, int], ...], tuple[Path, ...]]] = {}
#: cloud cache root -> (st_mtime_ns, its family folders)
_CLOUD_CACHE: dict[Path, tuple[int, tuple[Path, ...]]] = {}


def _walk(root: Path) -> tuple[Path, ...]:
    """``root`` and every folder under it, sorted after the root -- as ``root.rglob("*")``
    filtered by ``is_dir()`` lists them (a link to a folder is listed, not descended) --
    from one listing per folder, the entry types the listing gives."""
    found: list[Path] = []
    pending = [root]
    while pending:
        folder = pending.pop()
        try:
            with os.scandir(folder) as entries:
                for entry in entries:
                    try:
                        if not entry.is_dir():
                            continue
                        path = Path(entry.path)
                        found.append(path)
                        if not entry.is_symlink():
                            pending.append(path)
                    except OSError:
                        continue
        except OSError:
            continue
    return (root, *sorted(found))


def _stamps(folders) -> tuple[tuple[Path, int], ...] | None:
    """``(folder, st_mtime_ns)`` for each of ``folders``; ``None`` if one cannot be read."""
    try:
        return tuple((folder, os.stat(folder).st_mtime_ns) for folder in folders)
    except OSError:
        return None


def _still(stamps) -> bool:
    try:
        return all(os.stat(folder).st_mtime_ns == stamp for folder, stamp in stamps)
    except OSError:
        return False


def _folders_under(root) -> tuple[Path, ...]:
    """``root`` and every folder under it (:func:`_walk`), from the cache while no folder
    of it has changed; none where ``root`` is not a folder."""
    root = Path(root)
    with _CACHE_LOCK:
        cached = _WALK_CACHE.get(root)
    if cached is not None and _still(cached[0]):
        return cached[1]
    if not root.is_dir():
        with _CACHE_LOCK:
            _WALK_CACHE.pop(root, None)
        return ()
    folders = _walk(root)
    stamps = _stamps(folders)
    with _CACHE_LOCK:
        if stamps is not None:
            _WALK_CACHE[root] = (stamps, folders)
        else:
            _WALK_CACHE.pop(root, None)
    return folders


def refresh_font_dirs() -> None:
    """Forget every cached folder walk and cloud-cache listing, so the next lookup reads the
    folders afresh.

    Not needed for a font added to or removed from an application's folder or one under
    it: a folder whose modification time changed is walked again by itself (one stat per
    folder per lookup).  It is for what a folder's time does not show -- a file rewritten
    in place under the same name, a change on a file system with coarse times.  The
    rasteriser's folder walks (:mod:`ooxml_common.fonts.rasterdb`) are forgotten too."""
    with _CACHE_LOCK:
        _WALK_CACHE.clear()
        _CLOUD_CACHE.clear()
    from . import rasterdb

    rasterdb.forget()


def with_subfolders(dirs) -> tuple[Path, ...]:
    """Every folder in ``dirs`` that exists, each followed by the folders under it,
    sorted -- what a rasteriser reads when it is handed a folder (resvg's font database
    walks it), for an index that reads one level at a time.  Each folder once.

    Cached per process for each folder of ``dirs``, and checked with one stat per folder
    (not per file) on every call: a font added anywhere under a folder is seen by the next
    call (the cache notes above :func:`refresh_font_dirs`)."""
    out: list[Path] = []
    seen: set[Path] = set()
    for directory in dirs:
        for path in _folders_under(directory):
            if path not in seen:
                seen.add(path)
                out.append(path)
    return tuple(out)


def font_dirs(application: Application = WORD, purpose: str = "layout") -> tuple[Path, ...]:
    """Every folder ``application`` searches for ``purpose``, in its order, macOS's four
    whether or not they exist -- the flat list a per-style lookup walks
    (docx2svg's ``installed_index``)."""
    places = {"system": MACOS_FONT_DIRS, application.name: (application.bundle,), "cloud": cloud_font_dirs()}
    return tuple(path for location in application.order(purpose) for path in places[location])


# --------------------------------------------------------------------------------------
# The font tables, standard library only
# --------------------------------------------------------------------------------------


class FontError(Exception):
    """A font file could not be read."""


def font_offsets(data: bytes) -> list[int]:
    """The offset of every font in a file: one, or each of a collection's."""
    if data[:4] == b"ttcf":
        count = struct.unpack_from(">I", data, 8)[0]
        return list(struct.unpack_from(f">{count}I", data, 12))
    return [0]


def table_directory(data: bytes, offset: int) -> dict[bytes, tuple[int, int]]:
    """``tag -> (offset, length)`` of the font at ``offset`` in ``data``."""
    if len(data) < offset + 12:
        raise FontError("too short for an offset table")
    count = struct.unpack_from(">H", data, offset + 4)[0]
    out: dict[bytes, tuple[int, int]] = {}
    for i in range(count):
        entry = offset + 12 + 16 * i
        tag = data[entry:entry + 4]
        table_offset, length = struct.unpack_from(">II", data, entry + 8)
        out[tag] = (table_offset, length)
    return out


def decode_name(platform: int, encoding: int, raw: bytes) -> str | None:
    """A name record as ``fontTools``' ``toUnicode`` reads it, or ``None`` where that
    would fail."""
    try:
        if platform == 0 or (platform == 3 and encoding in (0, 1, 10)):
            return raw.decode("utf-16-be")
        if platform == 1 and encoding == 0:
            return raw.decode("mac_roman")
        if platform == 3 and encoding == 2:
            return raw.decode("shift_jis")
        if platform == 3 and encoding == 3:
            return raw.decode("gb2312")
        if platform == 3 and encoding == 4:
            return raw.decode("big5")
        if platform == 3 and encoding == 5:
            return raw.decode("euc_kr")
        if platform == 3 and encoding == 6:
            return raw.decode("johab")
    except (UnicodeDecodeError, LookupError):
        return None
    return None


#: The most code points a format 12 or 13 subtable maps (Unicode has 0x110000): a group
#: wider than this is skipped, and a subtable whose groups claim more than this in all is
#: refused.  The format states its groups sorted and apart, so only groups laid over each
#: other again and again can -- an untrusted font's way to ask for billions of insertions.
CMAP_MOST_CODES = 0x110000

#: The most codes a format 4 subtable maps (its codes are 16-bit): one whose segments
#: claim more in all is refused, as :data:`CMAP_MOST_CODES`.
CMAP_MOST_CODES_16 = 0x10000


def cmap_subtable_claim(table: bytes, offset: int) -> int:
    """How many codes the subtable at ``offset`` of a ``cmap`` claims, each a map insertion
    when it is read: formats 0 and 6 their entries, format 4 its segments' codes, formats
    12 and 13 their groups' codes (as far as the table holds them, a group wider than
    :data:`CMAP_MOST_CODES` skipped); 0 for a format not read.  Read without inserting
    anything; a format 4 header cut short raises :class:`struct.error`."""
    fmt = struct.unpack_from(">H", table, offset)[0]
    if fmt == 0:
        return 256
    if fmt == 4:
        segments = struct.unpack_from(">H", table, offset + 6)[0] // 2
        ends = struct.unpack_from(f">{segments}H", table, offset + 14)
        starts = struct.unpack_from(f">{segments}H", table, offset + 16 + 2 * segments)
        return sum(end - start + 1 for start, end in zip(starts, ends) if start != 0xFFFF and end >= start)
    if fmt == 6:
        return struct.unpack_from(">H", table, offset + 8)[0]
    if fmt in (12, 13):
        groups = struct.unpack_from(">I", table, offset + 12)[0]
        claimed = 0
        for i in range(min(groups, max(0, (len(table) - offset - 16) // 12))):
            start, end, _ = struct.unpack_from(">III", table, offset + 16 + 12 * i)
            if start <= end and end - start < CMAP_MOST_CODES:
                claimed += end - start + 1
        return claimed
    return 0


def cmap_subtable_refused(table: bytes, offset: int) -> bool:
    """Whether the subtable at ``offset`` claims more codes than its codespace holds in
    all (:data:`CMAP_MOST_CODES`, :data:`CMAP_MOST_CODES_16`): ranges laid over each
    other, refused before any is read."""
    fmt = struct.unpack_from(">H", table, offset)[0]
    if fmt == 4:
        return cmap_subtable_claim(table, offset) > CMAP_MOST_CODES_16
    if fmt in (12, 13):
        return cmap_subtable_claim(table, offset) > CMAP_MOST_CODES
    return False


def _cmap_subtable(table: bytes, offset: int) -> dict[int, int]:
    """One subtable's code point -> glyph id; ``{}`` for one whose ranges claim more than
    its codespace (:func:`cmap_subtable_refused`)."""
    fmt = struct.unpack_from(">H", table, offset)[0]
    out: dict[int, int] = {}
    if fmt in (4, 12, 13) and cmap_subtable_refused(table, offset):
        return out
    if fmt == 0:
        for code, glyph in enumerate(table[offset + 6:offset + 262]):
            if glyph:
                out[code] = glyph
    elif fmt == 4:
        segments = struct.unpack_from(">H", table, offset + 6)[0] // 2
        ends = struct.unpack_from(f">{segments}H", table, offset + 14)
        starts_at = offset + 16 + 2 * segments
        starts = struct.unpack_from(f">{segments}H", table, starts_at)
        deltas = struct.unpack_from(f">{segments}h", table, starts_at + 2 * segments)
        ranges_at = starts_at + 4 * segments
        ranges = struct.unpack_from(f">{segments}H", table, ranges_at)
        for k in range(segments):
            start, end, delta, range_offset = starts[k], ends[k], deltas[k], ranges[k]
            if start == 0xFFFF:
                continue
            for code in range(start, end + 1):
                if range_offset == 0:
                    glyph = (code + delta) & 0xFFFF
                else:
                    at = ranges_at + 2 * k + range_offset + 2 * (code - start)
                    if at + 2 > len(table):
                        continue
                    glyph = struct.unpack_from(">H", table, at)[0]
                    if glyph:
                        glyph = (glyph + delta) & 0xFFFF
                if glyph:
                    out[code] = glyph
    elif fmt == 6:
        first, count = struct.unpack_from(">HH", table, offset + 6)
        for i, glyph in enumerate(struct.unpack_from(f">{count}H", table, offset + 10)):
            if glyph:
                out[first + i] = glyph
    elif fmt in (12, 13):
        groups = struct.unpack_from(">I", table, offset + 12)[0]
        for i in range(groups):
            start, end, glyph = struct.unpack_from(">III", table, offset + 16 + 12 * i)
            if end - start >= CMAP_MOST_CODES:
                continue
            for code in range(start, end + 1):
                value = glyph if fmt == 13 else glyph + (code - start)
                if value:
                    out[code] = value
    return out


def read_legacy_kern(table: bytes) -> dict[tuple[int, int], int]:
    """The legacy ``kern`` table's horizontal format 0 pairs, glyph id to glyph id, the
    first subtable's value winning -- the table PowerPoint and Word charge for a static
    face (:mod:`ooxml_common.text.kerning`)."""
    out: dict[tuple[int, int], int] = {}
    if len(table) < 4:
        return out
    version = struct.unpack_from(">H", table, 0)[0]
    # A well-formed table states each pair once, in 6 bytes of its own: more pairs than
    # that can only be the same bytes read again (subtables whose lengths lay them over
    # each other), and the table is read no further.
    budget = len(table) // 6
    try:
        if version == 0:
            count = struct.unpack_from(">H", table, 2)[0]
            at = 4
            for _ in range(count):
                _, length, coverage = struct.unpack_from(">HHH", table, at)
                if coverage >> 8 == 0:
                    pairs = struct.unpack_from(">H", table, at + 6)[0]
                    read = min(pairs, budget)
                    budget -= read
                    for i in range(read):
                        left, right, value = struct.unpack_from(">HHh", table, at + 14 + 6 * i)
                        out.setdefault((left, right), value)
                    if read < pairs:
                        break
                at += length
        else:
            # Apple's version 1.0 header: a 32-bit version and a 32-bit count.
            count = struct.unpack_from(">I", table, 4)[0]
            at = 8
            for _ in range(count):
                length, coverage = struct.unpack_from(">IH", table, at)
                if coverage & 0xFF == 0:
                    pairs = struct.unpack_from(">H", table, at + 8)[0]
                    read = min(pairs, budget)
                    budget -= read
                    for i in range(read):
                        left, right, value = struct.unpack_from(">HHh", table, at + 16 + 6 * i)
                        out.setdefault((left, right), value)
                    if read < pairs:
                        break
                # A subtable holds at least its 8-byte header: a shorter length lays the
                # next one over it (the count is 32-bit: billions of the same subtable).
                if length < 8:
                    break
                at += length
    except struct.error:
        # A subtable whose length field overflowed past what is there: keep what was read.
        pass
    return out


# --------------------------------------------------------------------------------------
# What a rasteriser draws for a CSS font query (resvg's font database)
# --------------------------------------------------------------------------------------

def weight_order(desired: int, weights) -> list[int]:
    """CSS Fonts 3 (5.2, step 4d), as resvg's font database applies it: the weights
    tried for ``desired``, best first."""
    available = sorted(set(weights))
    if 400 <= desired <= 500:
        return ([w for w in available if desired <= w <= 500] + [w for w in reversed(available) if w < desired]
                + [w for w in available if w > 500])
    if desired < 400:
        return [w for w in reversed(available) if w <= desired] + [w for w in available if w > desired]
    return [w for w in available if w >= desired] + [w for w in reversed(available) if w < desired]


def css_match(faces: list, stretch: int, style: str, weight: int) -> list:
    """The faces CSS font matching ends with, for ``(usWidthClass, style, weight)``
    among ``faces`` (each with a ``css`` key, :attr:`Face.css`): one, or several that tie
    -- which one a rasteriser then draws is its load order, not anything an SVG can say."""
    if not faces:
        return []
    widths = sorted({face.css[1] for face in faces})
    if stretch in widths:
        chosen_width = stretch
    elif stretch <= 5:
        narrower = [w for w in reversed(widths) if w < stretch]
        chosen_width = narrower[0] if narrower else [w for w in widths if w > stretch][0]
    else:
        wider = [w for w in widths if w > stretch]
        chosen_width = wider[0] if wider else [w for w in reversed(widths) if w < stretch][0]
    faces = [face for face in faces if face.css[1] == chosen_width]
    order = {"italic": ("italic", "oblique", "normal"), "oblique": ("oblique", "italic", "normal"),
             "normal": ("normal", "oblique", "italic")}[style]
    present = {face.css[2] for face in faces}
    chosen_style = next(s for s in order if s in present)
    faces = [face for face in faces if face.css[2] == chosen_style]
    chosen_weight = weight_order(weight, [face.css[0] for face in faces])[0]
    return [face for face in faces if face.css[0] == chosen_weight]
