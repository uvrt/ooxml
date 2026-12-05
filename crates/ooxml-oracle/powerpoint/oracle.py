"""Driving Microsoft PowerPoint -- one instance per machine -- as the oracle (Phase 4).

PowerPoint is the oracle for decks: where the frozen reference (pptx-agent 0.1, pptx2svg 0.3)
and PowerPoint differ, PowerPoint wins.  There is one of it, and the scripts that measure in it
(pptx2svg's probes, pptx-agent's oracle tests, a lane's measurements) used to drive it each in
their own way, without a lock: two at once destroy each other's work, since a recovery
force-quits PowerPoint.  This is the one driver, with Word's discipline (``word/oracle.py``):

* **One machine-wide lock.**  Every launch, export, save and recovery happens while holding an
  advisory ``flock`` on :data:`LOCK` (``powerpoint-oracle.lock`` in the Office group container,
  the file the measurement scripts already took).  It is not waited for: if someone holds it,
  :func:`session` refuses (:class:`PowerPointBusy`).
* **PowerPoint already running means someone is using it**, so :func:`session` refuses to start
  rather than wait, kill or share.
* **Recovery only of what it started, only under the lock**: a repair dialog dismissed (its
  Cancel button, localised), else PowerPoint force-quit; PowerPoint quit when the session ends,
  a session ended by ``SIGTERM`` or ``SIGHUP`` too (Word's lane fix-final-grid lesson).
* **Staged in the home folder.**  PowerPoint's sandbox times out on decks under ``~/Documents``
  and refuses ``/tmp``; decks staged directly in ``~`` open and save (measured 2026-10-15 and
  2026-10-21).  Every staged file is removed again; the answers are kept in :data:`ORACLE_DIR`.
* **Cached by content**: an export or a save is kept under the SHA-256 of its input (and
  script), so a measurement run again asks PowerPoint nothing.

* **Visual questions are answered from the screen** (:meth:`Session.capture_window`): a deck
  opened and shown by a script, its window captured by ScreenCaptureKit
  (``../capture/capture.swift``, shared with Word's oracle, built once per source) while ``caffeinate -d -i -u`` keeps the
  display awake -- with the display asleep ScreenCaptureKit lists no display; a locked screen
  with the display awake works (measured 2026-12-02).  A PDF answers geometry only where it
  agrees with the screen.

* **A locale per launch** (:meth:`Session.launch`): PowerPoint started by the session with
  ``-AppleLocale`` and ``-AppleLanguages`` for that run only (the argument domain; nothing is
  written to the machine's or PowerPoint's settings), as Excel's oracle does.  Without it, the
  first script starts PowerPoint as the machine is set.
* **Steps through the user interface** (:meth:`Session.insert_table`, :meth:`Session.insert_row`):
  what a person does in PowerPoint, through System Events -- Insert > Table..., and the table
  Layout tab's Insert Below and Insert Above.  They need the screen **unlocked** (and the
  terminal's Accessibility permission): with the screen locked, System Events sees no window
  of PowerPoint's, even with the display kept awake, so the dialog and the ribbon cannot be
  reached (measured 2026-12-04).  :func:`screen_locked` says which; a step asked while locked
  is ``rejected`` without starting.  PowerPoint's object model (AppleScript, ``run_script``)
  works locked.

The export script is ``scripts/powerpoint_export_pdf.applescript`` (pptx2svg's, as of
v2026.12.01).  Opt-in tests drive it; the tests of the lock run anywhere on macOS, PowerPoint or
not (``tests/test_powerpoint_oracle_lock.py``).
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
except ImportError:  # Windows: there is no PowerPoint oracle there (it drives PowerPoint on macOS)
    fcntl = None

POWERPOINT_APP = Path("/Applications/Microsoft PowerPoint.app")
EXPORT_SCRIPT = Path(__file__).resolve().parent / "scripts" / "powerpoint_export_pdf.applescript"
#: PowerPoint's bundle id, whose windows :meth:`Session.capture_window` captures.
BUNDLE_ID = "com.microsoft.Powerpoint"
GROUP_CONTAINER = Path.home() / "Library" / "Group Containers" / "UBF8T346G9.Office"
#: The machine-wide PowerPoint lock.
LOCK = GROUP_CONTAINER / "powerpoint-oracle.lock"
#: Where the answers are kept (outside the repository: PowerPoint's PDFs carry font subsets).
ORACLE_DIR = GROUP_CONTAINER / "powerpoint-oracle"
#: Where inputs and outputs are staged for PowerPoint: the home folder itself (see the notes).
STAGING = Path.home()
#: The prefix of every file staged, so a left-over one is known as the oracle's.
PREFIX = "ppt-oracle-"

#: "Cancel" as the repair dialog spells it (Cancel gives a verdict; Repair fixes the file).
CANCEL_LABELS = ("Annuleren", "Cancel", "Abbrechen", "Annuler", "Cancelar", "Annulla",
                 "Avbryt", "Anuluj", "Отмена", "キャンセル", "取消", "취소")

_DISMISS_SCRIPT = """
tell application "System Events"
  tell process "Microsoft PowerPoint"
    repeat with w in windows
      repeat with label in {%s}
        try
          click button label of w
          return "clicked"
        end try
      end repeat
      try
        if (name of w) is "" and (count of buttons of w) is 2 then
          click button 1 of w
          return "clicked"
        end if
      end try
    end repeat
    return "none"
  end tell
end tell
"""

#: Open a deck and save it again (.pptx, or a template): what PowerPoint keeps of a file, it
#: writes back.  The deck is matched by its full path; one the user has open is never touched.
SAVE_SCRIPT = """
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set inFile to POSIX file inputPath
  set outFile to POSIX file outputPath
  with timeout of 600 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      if opened is missing value then error "no presentation matched " & inputPath
      if (item 3 of argv) is "potx" then
        save opened in outFile as save as Open XML template
      else
        save opened in outFile as save as Open XML presentation
      end if
      repeat with i from (count of presentations) to 1 by -1
        set candidate to presentation i
        if (full name of candidate as text) is in {inputPath, outputPath} then
          close candidate saving no
        end if
      end repeat
    end tell
  end timeout
end run
"""


#: Insert > Table... on slide 1 of the deck, its dialog confirmed as it opens (PowerPoint's
#: default size), and the deck saved: what a person's new table is.  Needs an unlocked screen.
INSERT_TABLE_SCRIPT = """
on run argv
  set inFile to POSIX file (item 1 of argv)
  set outFile to POSIX file (item 2 of argv)
  tell application "Microsoft PowerPoint"
    activate
    open inFile
    delay 4
    set p to active presentation
    set countBefore to count of shapes of slide 1 of p
  end tell
  tell application "System Events"
    tell process "Microsoft PowerPoint"
      set frontmost to true
      click menu item "Table..." of menu 1 of menu bar item "Insert" of menu bar 1
      delay 2
      try
        click button "OK" of front window
      on error
        key code 36
      end try
      delay 2
    end tell
  end tell
  tell application "Microsoft PowerPoint"
    if (count of shapes of slide 1 of p) is not countBefore + 1 then error "Insert Table made no table"
    save p in outFile as save as Open XML presentation
    close p saving no
  end tell
end run
"""

#: The cursor put in a table cell (slide 1, shape ``item 3``, row ``item 4``, column ``item 5``,
#: from 1), then the table Layout tab's button ``item 6`` (``Insert Below``, ``Insert Above``...)
#: clicked, and the deck saved.  The tab and the button are found by their names in the
#: window's contents.  Needs an unlocked screen.
TABLE_LAYOUT_SCRIPT = """
on clickNamed(w, roleName, wanted)
  tell application "System Events"
    repeat with e in (entire contents of w)
      try
        if role of e is roleName then
          if (name of e is wanted) or (description of e is wanted) then
            click e
            return true
          end if
        end if
      end try
    end repeat
  end tell
  return false
end clickNamed

on run argv
  set inFile to POSIX file (item 1 of argv)
  set outFile to POSIX file (item 2 of argv)
  set shapeIndex to (item 3 of argv) as integer
  set rowIndex to (item 4 of argv) as integer
  set columnIndex to (item 5 of argv) as integer
  set buttonName to item 6 of argv
  tell application "Microsoft PowerPoint"
    activate
    open inFile
    delay 4
    set p to active presentation
    set t to table object of shape shapeIndex of slide 1 of p
    set countBefore to count of rows of t
    set c to get cell from t row rowIndex column columnIndex
    select text range of text frame of shape of c
  end tell
  delay 1
  tell application "System Events"
    tell process "Microsoft PowerPoint"
      set frontmost to true
      set w to front window
    end tell
  end tell
  if not my clickNamed(w, "AXRadioButton", "Layout") then error "no Layout tab"
  delay 1
  if not my clickNamed(w, "AXButton", buttonName) then error "no button " & buttonName
  delay 2
  tell application "Microsoft PowerPoint"
    set t to table object of shape shapeIndex of slide 1 of p
    if (count of rows of t) is countBefore then error buttonName & " added no row"
    save p in outFile as save as Open XML presentation
    close p saving no
  end tell
end run
"""


#: The repository's root (this module is ``crates/ooxml-oracle/powerpoint/oracle.py``).
REPO_ROOT = Path(__file__).resolve().parents[3]


def recorded(detail: str | None, limit: int | None = None) -> str:
    """An outcome's detail as an observation records it: a path in the repository relative to
    its root, any other path under the home folder (:data:`STAGING`, say) from ``~``, cut to
    ``limit`` characters where one is given.  No machine's paths or account name are kept."""
    text = (detail or "").replace(f"{REPO_ROOT}/", "").replace(str(Path.home()), "~")
    return text if limit is None else text[:limit]

def screen_locked() -> bool:
    """Whether the console session's screen is locked (``CGSSessionScreenIsLocked``): System
    Events then sees no window of PowerPoint's, so the steps through the user interface
    cannot run."""
    try:
        listed = subprocess.run(["ioreg", "-n", "Root", "-d1", "-a"], capture_output=True, timeout=30).stdout
        import plistlib

        users = plistlib.loads(listed).get("IOConsoleUsers") or []
    except Exception:  # noqa: BLE001 - no answer: not known to be locked
        return False
    return any(user.get("CGSSessionScreenIsLocked") for user in users)


class PowerPointBusy(RuntimeError):
    """PowerPoint is in use by someone else (or the lock is held): the oracle does not run."""


@dataclass
class Outcome:
    ok: bool
    #: ``done``, ``rejected`` (PowerPoint blocked: a dialog, which for a file means a repair
    #: prompt) or ``error``.
    outcome: str
    path: Path | None = None
    detail: str = ""
    seconds: float = 0.0

    def __bool__(self) -> bool:
        return self.ok


def _window_capture():
    """The shared window capture (``../capture/window_capture.py``), loaded under a name of its
    own (both oracles load it)."""
    import importlib.util
    import sys

    name = "office_window_capture"
    if name not in sys.modules:
        spec = importlib.util.spec_from_file_location(
            name, Path(__file__).resolve().parents[1] / "capture" / "window_capture.py")
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        spec.loader.exec_module(module)
    return sys.modules[name]


window_capture = _window_capture()
#: The ScreenCaptureKit window capture's source (:meth:`Session.capture_window`).
CAPTURE_SOURCE = window_capture.SOURCE


def capture_tool() -> Path:
    """The capture tool, kept in :data:`ORACLE_DIR` (built once per source)."""
    return window_capture.tool(ORACLE_DIR)


def available() -> bool:
    return fcntl is not None and POWERPOINT_APP.exists() and EXPORT_SCRIPT.exists()


def running() -> bool:
    return subprocess.run(["pgrep", "-x", "Microsoft PowerPoint"], capture_output=True).returncode == 0


@contextlib.contextmanager
def _signals_end_the_session() -> Iterator[None]:
    """While a session runs, ``SIGTERM`` and ``SIGHUP`` raise :class:`SystemExit` (128 + the
    signal), so its clean-up (PowerPoint quit) runs before the lock goes.  Main thread only."""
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
def session() -> Iterator["Session"]:
    """Hold the machine-wide lock for a run of PowerPoint work; :class:`PowerPointBusy` if
    PowerPoint or the lock is taken.  PowerPoint is left not running on exit."""
    if not available():
        raise PowerPointBusy("Microsoft PowerPoint or the PowerPoint oracle's script is not available")
    GROUP_CONTAINER.mkdir(parents=True, exist_ok=True)
    handle = open(LOCK, "a+")
    try:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise PowerPointBusy("another job holds the PowerPoint lock") from None
        if running():
            raise PowerPointBusy("PowerPoint is in use")
        ORACLE_DIR.mkdir(exist_ok=True)
        with _signals_end_the_session():
            current = Session()
            try:
                yield current
            finally:
                current.quit()
    finally:
        fcntl.flock(handle, fcntl.LOCK_UN)
        handle.close()


class Session:
    """PowerPoint work under the lock.  Every method stages its input in :data:`STAGING` and
    keeps its answer in :data:`ORACLE_DIR`."""

    def launch(self, locale: str = "en_US", language: str = "en-US") -> None:
        """PowerPoint started now, in the background, with ``locale`` and ``language`` as its
        region and language for this run only (``-AppleLocale``, ``-AppleLanguages``); the
        work after it talks to that PowerPoint.  Only before any work: the session began with
        no PowerPoint running."""
        if running():
            raise PowerPointBusy("PowerPoint is running: it cannot be started in another locale")
        subprocess.run(["open", "-g", "-a", str(POWERPOINT_APP), "--args", "-AppleLocale", locale,
                        "-AppleLanguages", f"({language})"], check=True, timeout=30)
        deadline = time.monotonic() + 60
        while not running():
            if time.monotonic() > deadline:
                raise PowerPointBusy("PowerPoint did not start")
            time.sleep(0.5)
        time.sleep(8)          # done launching before the first AppleEvent

    def insert_table(self, data: bytes, *, name: str = "deck", timeout: int = 150) -> Outcome:
        """The deck ``data`` with a table made on slide 1 as a person makes one (Insert >
        Table..., its dialog's size), saved; cached by content.  Needs an unlocked screen:
        ``rejected`` without starting where it is locked."""
        if screen_locked():
            return Outcome(False, "rejected", None, "the screen is locked: the user interface cannot be reached")
        return self.run_script(INSERT_TABLE_SCRIPT, data, name=name, tag="inserted-table", timeout=timeout)

    def insert_row(self, data: bytes, row: int, column: int, button: str = "Insert Below", *, shape: int = 1,
                   name: str = "deck", timeout: int = 300) -> Outcome:
        """The deck ``data`` with the table ``shape`` of slide 1 (from 1) given a row as a person
        gives one: the cursor in its cell ``(row, column)`` (from 1), then the table Layout tab's
        ``button`` (``Insert Below``, ``Insert Above``), saved; cached by content.  Needs an
        unlocked screen: ``rejected`` without starting where it is locked."""
        if screen_locked():
            return Outcome(False, "rejected", None, "the screen is locked: the user interface cannot be reached")
        return self.run_script(TABLE_LAYOUT_SCRIPT, data, name=name, tag="inserted-row",
                               args=[str(shape), str(row), str(column), button], timeout=timeout)

    def export_pdf(self, data: bytes, *, name: str = "deck", timeout: int = 150) -> Outcome:
        """PowerPoint's PDF of the deck ``data``; cached by content."""
        digest = hashlib.sha256(data).hexdigest()[:16]
        return self._run([str(EXPORT_SCRIPT)], data, f"{name}-{digest}.pdf", name, digest, timeout)

    def save_as(self, data: bytes, kind: str = "pptx", *, name: str = "deck", timeout: int = 150) -> Outcome:
        """The deck ``data`` opened and saved again by PowerPoint, as ``kind`` (``pptx`` or
        ``potx``); cached by content."""
        if kind not in ("pptx", "potx"):
            raise ValueError(f"PowerPoint saves pptx or potx here, not {kind!r}")
        digest = hashlib.sha256(data + kind.encode()).hexdigest()[:16]
        return self._run(["-e", SAVE_SCRIPT], data, f"{name}-{digest}-saved.{kind}", name, digest, timeout,
                         extra=[kind])

    def run_script(self, script: str, data: bytes | None, *, name: str, tag: str, suffix: str = ".pptx",
                   args: list[str] = (), timeout: int = 150) -> Outcome:
        """An AppleScript given as text, run with ``(input deck, output file, *args)``; with
        ``data`` ``None`` there is no input (the script makes its own deck)."""
        digest = hashlib.sha256((data or b"") + script.encode() + "\0".join(args).encode()).hexdigest()[:16]
        return self._run(["-e", script], data, f"{name}-{digest}-{tag}{suffix}", name, digest, timeout,
                         extra=list(args))

    def capture_window(self, script: str, data: bytes | None, *, name: str, args: list[str] = (),
                       timeout: int = 200) -> Outcome:
        """The deck ``data`` opened and shown by ``script`` -- an AppleScript run with ``(input
        deck, output file, *args)`` that leaves the deck open and writes its document window's
        bounds in points, ``left|top|width|height``, to the output file -- and that window
        captured on screen: a PNG of the bounds' size times the display's pointPixelScale.

        Cached by content (the deck, the script, ``args`` and the capture tool's source): a
        capture asked again is the kept PNG; one not kept opens the deck again, whatever any
        earlier run of the script answered.  ``caffeinate -d -i -u`` runs for the whole of it."""
        tool = capture_tool()
        key = (data or b"") + script.encode() + "\0".join(args).encode() + CAPTURE_SOURCE.read_bytes()
        digest = hashlib.sha256(key).hexdigest()[:16]
        kept = ORACLE_DIR / f"{name}-{digest}-window.png"
        if kept.exists():
            os.utime(kept)
            return Outcome(True, "done", kept)
        bounds = f"{name}-{digest}-bounds.txt"
        (ORACLE_DIR / bounds).unlink(missing_ok=True)
        start = time.monotonic()
        awake = subprocess.Popen(["caffeinate", "-d", "-i", "-u"])
        try:
            shown = self._run(["-e", script], data, bounds, name, digest, timeout, extra=list(args))
            if not shown:
                return shown
            try:
                width, height = shown.path.read_text().strip().split("|")[2:4]
            except ValueError:
                return Outcome(False, "error", None, f"no window bounds: {shown.path.read_text()!r}")
            failed = window_capture.window(tool, BUNDLE_ID, width, height, f"{PREFIX}{name}-{digest}-in", kept)
            if failed is not None:
                return Outcome(False, "error", None, failed)
        finally:
            awake.kill()
            awake.wait()
        return Outcome(True, "done", kept, "", time.monotonic() - start)

    def _run(self, command: list[str], data: bytes | None, answer: str, name: str, digest: str,
             timeout: int, extra: list[str] = ()) -> Outcome:
        kept = ORACLE_DIR / answer
        if kept.exists():
            os.utime(kept)
            return Outcome(True, "done", kept)
        staged = STAGING / f"{PREFIX}{name}-{digest}-in.pptx"
        out = STAGING / f"{PREFIX}{answer}"
        if data is not None:
            staged.write_bytes(data)
        out.unlink(missing_ok=True)
        start = time.monotonic()
        try:
            completed = subprocess.run(["osascript", *command, str(staged), str(out), *extra],
                                       capture_output=True, text=True, timeout=timeout)
            detail, timed_out = (completed.stderr or completed.stdout).strip(), False
        except subprocess.TimeoutExpired:
            detail, timed_out = f"osascript did not return within {timeout}s", True
        seconds = time.monotonic() - start
        ok = not timed_out and out.exists() and out.stat().st_size > 0
        if ok:
            os.replace(out, kept)
        blocked = timed_out or "-1712" in detail or "-9074" in detail
        if not ok and blocked:
            self.recover()
        self._clear_staged()
        if ok:
            return Outcome(True, "done", kept, detail, seconds)
        return Outcome(False, "rejected" if blocked else "error", None, detail, seconds)

    def recover(self) -> None:
        """Clear a stuck PowerPoint: its repair dialog cancelled, else PowerPoint force-quit
        (a graceful quit is refused while the dialog is up)."""
        if self._dismiss_dialog():
            return
        self._kill()

    def quit(self) -> None:
        """PowerPoint quit (it is running only because this session started it), and the files
        staged removed."""
        if running():
            try:
                subprocess.run(["osascript", "-e", 'tell application "Microsoft PowerPoint" to quit saving no'],
                               capture_output=True, timeout=30)
            except subprocess.TimeoutExpired:
                pass  # blocked on a dialog: killed below
            for _ in range(50):
                if not running():
                    break
                time.sleep(0.2)
            if running():
                self._kill()
        self._clear_staged()

    @staticmethod
    def _dismiss_dialog() -> bool:
        labels = ", ".join(f'"{label}"' for label in CANCEL_LABELS)
        try:
            done = subprocess.run(["osascript", "-e", _DISMISS_SCRIPT % labels], capture_output=True, text=True,
                                  timeout=30)
        except subprocess.TimeoutExpired:
            return False
        if done.returncode != 0 or done.stdout.strip() != "clicked":
            return False
        time.sleep(1)
        return True

    @staticmethod
    def _kill() -> None:
        for flags in (["-x"], ["-9", "-x"]):
            subprocess.run(["pkill", *flags, "Microsoft PowerPoint"], check=False, capture_output=True)
            for _ in range(50):
                if not running():
                    return
                time.sleep(0.2)

    @staticmethod
    def _clear_staged() -> None:
        for path in STAGING.glob(f"{PREFIX}*"):
            path.unlink(missing_ok=True)
        for path in STAGING.glob(f"~${PREFIX}*"):
            path.unlink(missing_ok=True)
