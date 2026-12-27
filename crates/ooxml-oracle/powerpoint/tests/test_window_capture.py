"""``window_capture.window``'s other try after macOS refuses a capture, with a stand-in for the tool: no screen."""

import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "capture"))
import window_capture

REFUSAL = "SCShareableContent failed: Error Domain=com.apple.ScreenCaptureKit.SCStreamErrorDomain Code=-3801"


@pytest.fixture
def capture(tmp_path, monkeypatch):
    """``capture(answers)``: one capture by a tool that gives ``answers`` run by run (``good``, or what it says as it
    fails); what the capture gave, how often the tool ran and what was waited."""
    waited = []
    monkeypatch.setattr(window_capture, "sleep", waited.append)

    def run(*answers):
        said, count = tmp_path / "answers.json", tmp_path / "count"
        said.write_text(json.dumps(answers))
        count.write_text("0")
        tool = tmp_path / "tool"
        tool.write_text(f"""#!{sys.executable}
import json, os, pathlib, sys, time
count = pathlib.Path({str(count)!r})
at = int(count.read_text())
count.write_text(str(at + 1))
answer = json.loads(pathlib.Path({str(said)!r}).read_text())[at]
if answer == "good":
    shot = sys.argv[1] + "-0.png"
    pathlib.Path(shot).write_text("picture")
    print("RESULT " + json.dumps({{"ok": True, "title": "staged", "path": shot}}), flush=True)
else:
    print(answer, file=sys.stderr, flush=True)
# Still running once its output is closed: subprocess then waits for the exit with sleeps of its own.
os.close(1)
os.close(2)
time.sleep(0.2)
os._exit(answer != "good")
""")
        tool.chmod(0o755)
        kept = tmp_path / "kept.png"
        kept.unlink(missing_ok=True)
        failed = window_capture.window(tool, "app", "10", "10", "staged", kept)
        assert kept.exists() == (failed is None)
        return failed, int(count.read_text()), waited

    return run


def test_a_refused_capture_is_tried_once_more(capture):
    assert capture(REFUSAL, "good") == (None, 2, [window_capture.REFUSED_WAIT])


def test_a_second_refusal_stands(capture):
    failed, runs, _ = capture(REFUSAL, REFUSAL, "good")
    assert REFUSAL in failed and runs == 2


def test_another_failure_is_not_tried_again(capture):
    failed, runs, waited = capture("no window", "good")
    assert "no window" in failed and (runs, waited) == (1, [])
