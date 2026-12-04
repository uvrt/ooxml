"""The PowerPoint oracle driver's machine-wide lock (``powerpoint/oracle.py``), without PowerPoint: a
held lock or a running PowerPoint means "skip", never wait; a session ends with PowerPoint quit
and nothing left staged, a signal too."""

from __future__ import annotations

import os
import signal
import sys
from pathlib import Path

import pytest

fcntl = pytest.importorskip("fcntl")  # flock is POSIX's; the PowerPoint oracle runs on macOS


def _load():
    """``powerpoint/oracle.py`` under a name of its own (``word/oracle.py`` is ``oracle`` in the
    same pytest run)."""
    import importlib.util

    spec = importlib.util.spec_from_file_location("powerpoint_oracle",
                                                  Path(__file__).resolve().parents[1] / "oracle.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


oracle = _load()

pytestmark = pytest.mark.skipif(sys.platform != "darwin", reason="PowerPoint's group container is macOS's")


@pytest.fixture
def sandbox(monkeypatch, tmp_path):
    """The driver on its own lock and folders, PowerPoint not running, nothing quit for real."""
    monkeypatch.setattr(oracle, "available", lambda: True)
    monkeypatch.setattr(oracle, "running", lambda: False)
    monkeypatch.setattr(oracle, "GROUP_CONTAINER", tmp_path)
    monkeypatch.setattr(oracle, "LOCK", tmp_path / "powerpoint-oracle.lock")
    monkeypatch.setattr(oracle, "ORACLE_DIR", tmp_path / "answers")
    monkeypatch.setattr(oracle, "STAGING", tmp_path / "home")
    (tmp_path / "home").mkdir()
    return tmp_path


def test_a_held_lock_is_powerpoint_in_use(sandbox):
    with open(oracle.LOCK, "a+") as other:
        fcntl.flock(other, fcntl.LOCK_EX | fcntl.LOCK_NB)
        try:
            with pytest.raises(oracle.PowerPointBusy, match="lock"):
                with oracle.session():
                    pass
        finally:
            fcntl.flock(other, fcntl.LOCK_UN)


def test_a_running_powerpoint_is_in_use(sandbox, monkeypatch):
    monkeypatch.setattr(oracle, "running", lambda: True)
    with pytest.raises(oracle.PowerPointBusy, match="PowerPoint is in use"):
        with oracle.session():
            pass


def test_the_lock_is_free_again_after_a_session(sandbox):
    with oracle.session():
        pass
    with open(oracle.LOCK, "a+") as other:
        fcntl.flock(other, fcntl.LOCK_EX | fcntl.LOCK_NB)
        fcntl.flock(other, fcntl.LOCK_UN)


def test_a_signal_ends_the_session_with_its_clean_up(sandbox, monkeypatch):
    quit_calls = []
    monkeypatch.setattr(oracle.Session, "quit", lambda self: quit_calls.append(True))
    before = signal.getsignal(signal.SIGTERM)
    with pytest.raises(SystemExit) as ended:
        with oracle.session():
            os.kill(os.getpid(), signal.SIGTERM)
    assert ended.value.code == 128 + signal.SIGTERM
    assert quit_calls == [True]
    assert signal.getsignal(signal.SIGTERM) is before


def test_an_answer_is_kept_by_content_and_nothing_stays_staged(sandbox, monkeypatch):
    calls = []

    def osascript(command, **_kwargs):
        calls.append(command)
        Path(command[-1]).write_bytes(b"%PDF-1.7 fake")

        class Done:
            returncode, stdout, stderr = 0, "", ""
        return Done()

    monkeypatch.setattr(oracle.subprocess, "run", osascript)
    with oracle.session() as powerpoint:
        first = powerpoint.export_pdf(b"PK deck", name="probe")
        again = powerpoint.export_pdf(b"PK deck", name="probe")
    assert first.ok and again.ok and first.path == again.path
    assert first.path.parent == oracle.ORACLE_DIR and first.path.read_bytes() == b"%PDF-1.7 fake"
    assert len(calls) == 1                                          # the second is the kept answer
    assert Path(calls[0][2]).parent == oracle.STAGING               # staged in the home folder
    assert not list(oracle.STAGING.iterdir())


def test_a_capture_is_kept_by_content_and_opens_the_deck_until_kept(sandbox, monkeypatch):
    """A capture not kept runs the script again, an earlier answer of it notwithstanding; the
    PNG of the window titled as the staged deck is kept; asked again, it is the kept one."""
    monkeypatch.setattr(oracle, "capture_tool", lambda: Path("/capture"))
    calls = []

    class Awake:
        def kill(self):
            calls.append("woke")

        def wait(self):
            return 0

    monkeypatch.setattr(oracle.subprocess, "Popen", lambda command: calls.append(command[0]) or Awake())

    def run(command, **_kwargs):
        calls.append(command[0])

        class Done:
            returncode, stdout, stderr = 0, "", ""
        if command[0] == "osascript":
            Path(command[-1]).write_text("40|60|1100|760")
            Done.stdout = ""
        else:
            prefix, width, height, bundle = command[1:]
            assert (width, height, bundle) == ("1100", "760", "com.microsoft.Powerpoint")
            ours = Path(f"{prefix}-w7.png")
            ours.write_bytes(b"PNG ours")
            Path(f"{prefix}-w8.png").write_bytes(b"PNG other")
            title = Path(next(oracle.ORACLE_DIR.glob("*-bounds.txt")).name.replace("-bounds.txt", "-in")).name
            Done.stdout = (f'RESULT {{"ok": true, "path": "{ours}", "title": "{oracle.PREFIX}{title}"}}\n'
                           f'RESULT {{"ok": true, "path": "{prefix}-w8.png", "title": "Presentation1"}}\n')
        return Done()

    monkeypatch.setattr(oracle.subprocess, "run", run)
    with oracle.session() as powerpoint:
        first = powerpoint.capture_window("on run argv\nend run", b"PK deck", name="probe")
        again = powerpoint.capture_window("on run argv\nend run", b"PK deck", name="probe")
    assert first.ok and again.ok and first.path == again.path
    assert first.path.read_bytes() == b"PNG ours"
    assert calls == ["caffeinate", "osascript", "/capture", "woke"]
    assert not list(oracle.STAGING.iterdir())
