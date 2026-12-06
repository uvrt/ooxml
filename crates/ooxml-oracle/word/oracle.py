"""Driving Microsoft Word -- one instance per machine -- as the oracle.

Word is the only authoritative answer to "will this file open?", and there is one of it.
Other measuring work (pptx2svg's, the probes') drives the same Word, and a recovery path
kills Word and deletes ``~$`` lock files, which would destroy an export of ours in flight,
and ours would destroy one of its.  So (ROADMAP.md, "Word is one instance per machine"):

* **One machine-wide lock.**  Every launch, export, save and recovery happens while holding
  an advisory ``flock`` on :data:`LOCK`, a file in the Office group container.  docx2svg's
  former oracle took the same lock (blocking, for up to 600 s) around its own Word work, and never
  quits a Word it did not start.  Here it is not waited for: if someone holds it, the
  oracle is skipped.
* **Word already running means someone is using it** -- a person, or a tool that does not
  take the lock -- so :func:`session` still refuses to start when Word is running, rather
  than wait, kill or share, and the tests skip with "Word is in use".  The one exception is
  a Word the oracle itself left behind (:func:`_left_behind_recovered`): every document it
  holds open is in the staging folder and it has no other window; it is quit gracefully.
* **Recovery only under the lock**, and only of what this helper started: quitting the Word
  it launched, deleting ``~$`` files in its own staging directory.  A session ended by a
  signal (``SIGTERM`` or ``SIGHUP``: a ``timeout`` around the run, a cancelled job) recovers
  too, before the lock goes (:func:`_signals_end_the_session`).  Before that, such a signal
  ended the process at once, and the lock went with it while the Word it had launched kept
  running, so every later session refused it as "Word is in use" (lane fix-final-grid,
  2026-11-28).
* **Cached by content.**  Exports and re-saves are cached by the SHA-256 of the input, in
  :data:`ORACLE_DIR` (outside the repository: a Word PDF carries font subsets).  The cache is
  bounded (:func:`evict`, at the start of every session, under the lock): the answers least
  recently used go first once it holds more than :data:`CACHE_FILES` files or
  :data:`CACHE_BYTES` bytes; a hit counts as a use.
* **Paths under the sandbox.**  Word may read and write the Office group container without
  a grant; documents are staged there.

**Visual questions are answered from the screen** (:meth:`Session.capture_window`): a document
opened and shown by a script, its window captured by ScreenCaptureKit (``../capture/``, shared
with PowerPoint's oracle) while ``caffeinate -d -i -u`` keeps the display awake.

The AppleScripts are in ``scripts/`` beside this module (``word_export_pdf.applescript``,
whose third argument ``final`` exports Word's final view of a document with revisions or
comments, and ``word_save_docx.applescript``; docx2svg's until lane svg-thin), or where
``DOCX2SVG_ORACLE_SCRIPT`` names the export script (the save script beside it).
"""

from __future__ import annotations

import contextlib
import hashlib
import os
import signal
import subprocess
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Iterator

try:
    import fcntl
except ImportError:  # Windows: there is no Word oracle there (it drives Word on macOS)
    fcntl = None

WORD_APP = Path("/Applications/Microsoft Word.app")
EXPORT_SCRIPT = Path(
    os.environ.get("DOCX2SVG_ORACLE_SCRIPT")
    or Path(__file__).resolve().parent / "scripts" / "word_export_pdf.applescript"
)
SAVE_SCRIPT = EXPORT_SCRIPT.with_name("word_save_docx.applescript")
#: Word's bundle id, whose windows :meth:`Session.capture_window` captures.
BUNDLE_ID = "com.microsoft.Word"

GROUP_CONTAINER = Path.home() / "Library" / "Group Containers" / "UBF8T346G9.Office"
#: The machine-wide Word lock (ROADMAP.md, "One machine-wide lock").
LOCK = GROUP_CONTAINER / "word-oracle.lock"
#: Where documents are staged for Word and its answers cached.
ORACLE_DIR = GROUP_CONTAINER / "docx-agent-oracle"
#: The cache's bounds (:func:`evict`): a full run of the Word suite and the probes' answers fit.
CACHE_FILES = 1000
CACHE_BYTES = 512 * 2 ** 20

_MARKUP = (b"<w:ins ", b"<w:del ", b"<w:moveFrom ", b"<w:moveTo ", b"<w:commentReference",
           b"Change>", b"<w:commentRangeStart")


def evict(folder: Path | None = None, *, files: int = CACHE_FILES, size: int = CACHE_BYTES) -> list[Path]:
    """Keep the cache within ``files`` files and ``size`` bytes: delete the answers least
    recently used (by modification time; a hit touches its file) until it is.  Only the
    folder's own files are cached answers: a folder in it (the probes' ``measured`` tables) is
    kept.  Runs under the lock (:func:`session`), so no export of another job is in flight.
    Returns what was deleted."""
    folder = ORACLE_DIR if folder is None else folder
    entries = []
    for path in folder.iterdir():
        try:
            stat = path.lstat()
        except FileNotFoundError:
            continue
        if path.is_file() and not path.is_symlink():
            entries.append((stat.st_mtime, stat.st_size, path))
    entries.sort(key=lambda entry: (entry[0], entry[2].name))
    total = sum(entry[1] for entry in entries)
    deleted = []
    for count, (_, bytes_, path) in zip(range(len(entries), 0, -1), entries):
        if count <= files and total <= size:
            break
        path.unlink(missing_ok=True)
        total -= bytes_
        deleted.append(path)
    return deleted


def _used(path: Path) -> Path:
    """A cached answer, marked as just used (:func:`evict` keeps it longest)."""
    os.utime(path)
    return path


def _shared(name: str, relative: str):
    """A module the Office oracles share (``../<relative>``), loaded under ``name``, a name of
    its own (the oracles are not a package)."""
    import importlib.util
    import sys

    if name not in sys.modules:
        spec = importlib.util.spec_from_file_location(name, Path(__file__).resolve().parents[1] / relative)
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        spec.loader.exec_module(module)
    return sys.modules[name]


window_capture = _shared("office_window_capture", "capture/window_capture.py")
machine_paths = _shared("office_machine_paths", "shared/machine_paths.py")


class WordBusy(RuntimeError):
    """Word is in use by someone else (or the lock is held): the oracle does not run."""


def available() -> bool:
    return WORD_APP.exists() and EXPORT_SCRIPT.exists() and SAVE_SCRIPT.exists()


def word_running() -> bool:
    return subprocess.run(["pgrep", "-x", "Microsoft Word"], capture_output=True).returncode == 0


#: The document files Word may hold open, by extension.
_DOCUMENT_SUFFIXES = (".docx", ".docm", ".dotx", ".dotm", ".doc", ".dot", ".rtf", ".odt", ".pdf", ".txt")


def _word_documents() -> list[Path] | None:
    """The document files a running Word holds open (``lsof``), or ``None`` where that cannot
    be read."""
    found = subprocess.run(["pgrep", "-x", "Microsoft Word"], capture_output=True, text=True)
    pids = found.stdout.split()
    if found.returncode != 0 or len(pids) != 1:
        return None
    try:
        listing = subprocess.run(["lsof", "-p", pids[0], "-Fn"], capture_output=True, text=True, timeout=30)
    except subprocess.TimeoutExpired:
        return None
    paths = [Path(line[1:]) for line in listing.stdout.splitlines() if line.startswith("n/")]
    return [p for p in paths if p.suffix.lower() in _DOCUMENT_SUFFIXES and ".app/" not in str(p)]


def _word_windows() -> int | None:
    """How many windows a running Word has, or ``None`` where it does not answer."""
    try:
        answer = subprocess.run(["osascript", "-e", 'tell application "Microsoft Word" to count windows'],
                                capture_output=True, text=True, timeout=20)
    except subprocess.TimeoutExpired:
        return None
    return int(answer.stdout.strip()) if answer.returncode == 0 and answer.stdout.strip().isdigit() else None


def _left_behind_recovered() -> bool:
    """Whether a Word running with no one holding the lock (the caller holds it) was the
    oracle's own, left behind by a session that could not clean up (SIGKILL, a crash of the
    helper), and is now quit.  It is the oracle's only when every document it holds open is
    in :data:`ORACLE_DIR` (at least one) and it has no other window; it is then quit
    gracefully (``quit saving no``, up to 60 s) and the quitting logged.  Anything else is
    someone's Word: left alone, and the session refuses as "Word is in use"."""
    import sys

    documents = _word_documents()
    if not documents:
        return False
    staging = ORACLE_DIR.resolve()
    if not all(staging in p.resolve().parents for p in documents):
        return False
    windows = _word_windows()
    if windows is None or windows > len(documents):
        return False
    print(f"oracle: quitting a Word the oracle left behind (holding {', '.join(p.name for p in documents)})",
          file=sys.stderr)
    try:
        subprocess.run(["osascript", "-e", 'tell application "Microsoft Word" to quit saving no'],
                       capture_output=True, timeout=60)
    except subprocess.TimeoutExpired:
        return False
    for _ in range(300):
        if not word_running():
            Session._clear_locks()
            return True
        time.sleep(0.2)
    return False


@contextlib.contextmanager
def _signals_end_the_session() -> Iterator[None]:
    """While a session runs, ``SIGTERM`` and ``SIGHUP`` raise :class:`SystemExit` (exit
    status 128 + the signal), so the session's clean-up runs (it quits the Word it started)
    before its lock is released.  Python's default for both ends the process without it.
    The handlers are set only in the main thread, which is the only thread that can set them."""
    if threading.current_thread() is not threading.main_thread():
        yield
        return

    def end(signum, _frame):
        raise SystemExit(128 + signum)

    previous = {number: signal.signal(number, end) for number in (signal.SIGTERM, signal.SIGHUP)}
    try:
        yield
    finally:
        for number, handler in previous.items():
            signal.signal(number, handler)


@contextlib.contextmanager
def session(locale: str | None = None) -> Iterator["Session"]:
    """Hold the machine-wide lock for a run of Word work; :class:`WordBusy` if Word or the
    lock is taken.  Word is left not running on exit.  ``locale`` (``en_US``): every run
    launches Word in that locale and its language (``-AppleLocale``, ``-AppleLanguages``),
    whatever the machine's are."""
    if not available():
        raise WordBusy("Microsoft Word or the Word oracle's scripts are not available")
    GROUP_CONTAINER.mkdir(parents=True, exist_ok=True)
    handle = open(LOCK, "a+")
    try:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise WordBusy("another job holds the Word lock") from None
        if word_running() and not _left_behind_recovered():
            raise WordBusy("Word is in use")
        ORACLE_DIR.mkdir(exist_ok=True)
        with _signals_end_the_session():
            evict()
            current = Session(locale)
            try:
                yield current
            finally:
                current.recover()
    finally:
        fcntl.flock(handle, fcntl.LOCK_UN)
        handle.close()


@dataclass
class Outcome:
    ok: bool
    #: ``done``, ``rejected`` (Word blocked: a dialog, which for a file means a repair
    #: prompt) or ``error``.
    outcome: str
    path: Path | None = None
    detail: str = ""
    seconds: float = 0.0

    def __bool__(self) -> bool:
        return self.ok

    def __post_init__(self) -> None:
        # The one way a detail is kept: without this machine's paths (``../shared/machine_paths.py``).
        self.detail = machine_paths.cleaned(self.detail)


class Session:
    """Word work under the lock.  Every method stages its input in :data:`ORACLE_DIR`."""

    def __init__(self, locale: str | None = None) -> None:
        #: The locale Word is launched in for every run, or ``None`` for the machine's.
        self.locale = locale

    def _digest(self, key: bytes) -> str:
        """A cache key's digest: ``key`` and the locale Word runs in, when one is set."""
        return hashlib.sha256(key + (f"\0{self.locale}".encode() if self.locale else b"")).hexdigest()[:16]

    def export_pdf(self, data: bytes, *, name: str = "doc", timeout: int = 150, suffix: str = ".docx") -> Outcome:
        """Word's PDF of ``data``, in its final view when the document has revisions or
        comments; cached by content.  ``suffix``: the extension the file is staged under
        (``.dotx``, ``.docm``...: Word holds a file's kind to its extension)."""
        final = _zip_has_markup(data)
        digest = self._digest(data + suffix.encode() if suffix != ".docx" else data)
        pdf = ORACLE_DIR / f"{name}-{digest}{'-final' if final else ''}.pdf"
        if pdf.exists():
            return Outcome(True, "done", _used(pdf))
        return self._run([str(EXPORT_SCRIPT)], data, pdf, name, digest, timeout,
                         extra=["final"] if final else [], suffix=suffix)

    def resave(self, data: bytes, *, name: str = "doc", timeout: int = 150) -> Outcome:
        """``data`` opened and saved again by Word as a .docx; cached by content."""
        digest = self._digest(data)
        saved = ORACLE_DIR / f"{name}-{digest}-saved.docx"
        if saved.exists():
            return Outcome(True, "done", _used(saved))
        return self._run([str(SAVE_SCRIPT)], data, saved, name, digest, timeout)

    def run_script(self, script: str, data: bytes | None, *, name: str, tag: str,
                   args: list[str] = (), timeout: int = 150) -> Outcome:
        """Run an AppleScript given as text with ``(input .docx, output .docx, *args)``;
        with ``data`` ``None`` there is no input (the script makes its own document)."""
        digest = self._digest((data or b"") + script.encode() + "\0".join(args).encode())
        out = ORACLE_DIR / f"{name}-{digest}-{tag}.docx"
        if out.exists():
            return Outcome(True, "done", _used(out))
        return self._run(["-e", script], data, out, name, digest, timeout, extra=list(args))

    def capture_window(self, script: str, data: bytes, *, name: str, args: list[str] = (),
                       timeout: int = 200) -> Outcome:
        """The document ``data`` opened and shown by ``script`` -- an AppleScript run with
        ``(input .docx, output file, *args)`` that leaves the document open and writes its
        window's bounds in points, ``left|top|width|height``, to the output file -- and that
        window captured on screen: a PNG of the bounds' size times the display's pointPixelScale.
        Word is quit afterwards.

        Cached by content (the document, the script, ``args`` and the capture tool's source): a
        capture asked again is the kept PNG.  ``caffeinate -d -i -u`` runs for the whole of it."""
        tool = window_capture.tool(ORACLE_DIR)
        key = data + script.encode() + "\0".join(args).encode() + window_capture.SOURCE.read_bytes()
        digest = self._digest(key)
        kept = ORACLE_DIR / f"{name}-{digest}-window.png"
        if kept.exists():
            return Outcome(True, "done", _used(kept))
        bounds = ORACLE_DIR / f"{name}-{digest}-bounds.txt"
        bounds.unlink(missing_ok=True)
        start = time.monotonic()
        awake = subprocess.Popen(["caffeinate", "-d", "-i", "-u"])
        try:
            shown = self._run(["-e", script], data, bounds, name, digest, timeout, extra=list(args))
            if not shown:
                return shown
            try:
                width, height = bounds.read_text().strip().split("|")[2:4]
            except ValueError:
                return Outcome(False, "error", None, f"no window bounds: {bounds.read_text()!r}")
            failed = window_capture.window(tool, BUNDLE_ID, width, height, f"{name}-{digest}-in", kept)
            if failed is not None:
                return Outcome(False, "error", None, failed)
        finally:
            awake.kill()
            awake.wait()
            bounds.unlink(missing_ok=True)
            self.recover()
        return Outcome(True, "done", kept, "", time.monotonic() - start)

    def _run(self, command: list[str], data: bytes | None, out: Path, name: str, digest: str,
             timeout: int, extra: list[str] = (), suffix: str = ".docx") -> Outcome:
        staged = ORACLE_DIR / f"{name}-{digest}-in{suffix}"
        if data is not None:
            staged.write_bytes(data)
        # The previous run's Word may still be quitting; launching into it fails with -609
        # or -1712 and nothing else to show for it (docx2svg's former tools/oracle.py measured).
        for _ in range(150):
            if not word_running():
                break
            time.sleep(0.1)
        if self.locale:
            self._launch()
        start = time.monotonic()
        try:
            completed = subprocess.run(["osascript", *command, str(staged), str(out), *extra],
                                       capture_output=True, text=True, timeout=timeout)
            detail, timed_out = (completed.stderr or completed.stdout).strip(), False
        except subprocess.TimeoutExpired:
            detail, timed_out = f"osascript did not return within {timeout}s", True
        seconds = time.monotonic() - start
        ok = not timed_out and out.exists() and out.stat().st_size > 0
        if not ok:
            self.recover()
        staged.unlink(missing_ok=True)
        self._clear_locks()
        if ok:
            return Outcome(True, "done", out, detail, seconds)
        blocked = timed_out or "-1712" in detail
        out.unlink(missing_ok=True)
        return Outcome(False, "rejected" if blocked else "error", None, detail, seconds)

    def _launch(self) -> None:
        """Word started in :attr:`locale` and its language, ready for a script (the
        script's ``activate`` then finds it running)."""
        if word_running():
            # Still running from the last run (in whatever locale): quit politely, never killed,
            # so this launch's locale applies.
            subprocess.run(["osascript", "-e", 'tell application "Microsoft Word" to quit saving no'],
                           capture_output=True, timeout=60)
            for _ in range(300):
                if not word_running():
                    break
                time.sleep(0.1)
            else:
                raise WordBusy(f"Word did not quit, so it cannot be started in {self.locale}")
        language = self.locale.replace("_", "-")
        subprocess.run(["open", "-g", "-a", str(WORD_APP), "--args", "-AppleLocale", self.locale,
                        "-AppleLanguages", f"({language})"], check=True)
        for _ in range(300):
            if word_running():
                break
            time.sleep(0.1)
        time.sleep(8)  # Word answers Apple events only once it has finished starting

    def recover(self) -> None:
        """Quit the Word this session started, and remove the ``~$`` locks it left."""
        if word_running():
            try:
                subprocess.run(["osascript", "-e", 'tell application "Microsoft Word" to quit saving no'],
                               capture_output=True, timeout=30)
            except subprocess.TimeoutExpired:
                pass  # blocked on a dialog: killed below
            for _ in range(50):
                if not word_running():
                    break
                time.sleep(0.2)
            if word_running():
                subprocess.run(["pkill", "-x", "Microsoft Word"], check=False)
                for _ in range(100):
                    if not word_running():
                        break
                    time.sleep(0.1)
            if word_running():
                # Seen once (E5): a Word hung on a dialog ignores the polite signal.
                subprocess.run(["pkill", "-9", "-x", "Microsoft Word"], check=False)
                for _ in range(100):
                    if not word_running():
                        break
                    time.sleep(0.1)
        self._clear_locks()

    @staticmethod
    def _clear_locks() -> None:
        for lock in ORACLE_DIR.glob("~$*"):
            lock.unlink(missing_ok=True)


def _zip_has_markup(data: bytes) -> bool:
    import io
    import zipfile

    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        for name in archive.namelist():
            if name.startswith("word/") and name.endswith(".xml"):
                part = archive.read(name)
                if any(mark in part for mark in _MARKUP):
                    return True
    return False


def pdf_pages(pdf: Path) -> list[str]:
    """The text of every page of a PDF (pypdfium2)."""
    import pypdfium2

    document = pypdfium2.PdfDocument(str(pdf))
    try:
        return [page.get_textpage().get_text_range() for page in document]
    finally:
        document.close()


@dataclass(frozen=True)
class PdfChar:
    """One character of a PDF page as pdfium reads it: what it is, the size it is drawn at
    in points, weight (400 regular, 700 bold; 0 or -1 when the font does not say -- Word's
    subsets do not, their names do), fill colour and font name."""

    char: str
    size: float
    weight: int
    color: tuple[int, int, int]
    font: str
    #: Filled and stroked (text render mode 2): how Word draws bold in a face without a bold
    #: variant (Calibri Light).
    stroked: bool = False


def pdf_chars(pdf: Path) -> list[list[PdfChar]]:
    """Every character of every page, with how it is drawn (pypdfium2)."""
    import ctypes

    import pypdfium2
    import pypdfium2.raw as raw

    document = pypdfium2.PdfDocument(str(pdf))
    pages: list[list[PdfChar]] = []
    try:
        for page in document:
            textpage = page.get_textpage()
            chars = []
            for index in range(textpage.count_chars()):
                code = raw.FPDFText_GetUnicode(textpage.raw, index)
                red, green, blue, alpha = (ctypes.c_uint(), ctypes.c_uint(), ctypes.c_uint(), ctypes.c_uint())
                raw.FPDFText_GetFillColor(textpage.raw, index, red, green, blue, alpha)
                buffer = ctypes.create_string_buffer(256)
                flags = ctypes.c_int()
                raw.FPDFText_GetFontInfo(textpage.raw, index, buffer, 256, flags)
                matrix = raw.FS_MATRIX()
                raw.FPDFText_GetMatrix(textpage.raw, index, matrix)
                # Word's PDF sets text at 1 pt and scales it by the text matrix.
                scale = (matrix.a ** 2 + matrix.b ** 2) ** 0.5 or 1.0
                size = raw.FPDFText_GetFontSize(textpage.raw, index) * scale
                obj = raw.FPDFText_GetTextObject(textpage.raw, index)
                mode = raw.FPDFTextObj_GetTextRenderMode(obj) if obj else 0
                chars.append(PdfChar(chr(code) if code else "", round(size, 2),
                                     raw.FPDFText_GetFontWeight(textpage.raw, index),
                                     (red.value, green.value, blue.value), buffer.value.decode("latin-1"),
                                     mode == 2))
            pages.append(chars)
    finally:
        document.close()
    return pages


def find_in_pdf(pages: list[list[PdfChar]], text: str) -> list[PdfChar] | None:
    """The characters of the first place ``text`` is drawn, or ``None``.  Whitespace is
    collapsed: Word's PDF separates justified words with tabs and lines with CRLF."""
    wanted = " ".join(text.split())
    for chars in pages:
        kept: list[PdfChar] = []
        joined = []
        for c in chars:
            if c.char.isspace():
                if joined and joined[-1] != " ":
                    joined.append(" ")
                    kept.append(c)
            else:
                joined.append(c.char)
                kept.append(c)
        at = "".join(joined).find(wanted)
        if at >= 0:
            return kept[at:at + len(wanted)]
    return None


def word_script(lines: list[str]) -> str:
    """An AppleScript for :func:`run_script`: Word opens the input, runs ``lines`` on it
    (the document is ``d``), saves it to the output and quits (once ``crates/ooxml-oracle/word/probes/e3_probe.py``)."""
    body = "\n      ".join(line.replace("\n", "\n      ") for line in lines)
    return f'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  with timeout of 170 seconds
    tell application "Microsoft Word"
      activate
      open (POSIX file inputPath)
      set d to active document
      {body}
      save as d file name outputPath file format format document
      close d saving no
      quit saving no
    end tell
  end timeout
end run
'''


def review_script(action: str) -> str:
    """Word's Accept All (``action`` "accept") or Reject All ("reject")."""
    return word_script([f"{action} all revisions d"])
