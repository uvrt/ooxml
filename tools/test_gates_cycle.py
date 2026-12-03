"""Tests of tools/gates_cycle.py (``tools/gates.py cycle``) with git and gh played by a fake.
Standard library only; ci.yml's plan job runs them (`python3 -m unittest discover -s tools -p
'test_*.py'`)."""

from __future__ import annotations

import argparse
import io
import json
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import gates_cycle  # noqa: E402

SHA = "a" * 40
NEW = "b" * 40
NOW = "2026-12-01T10:00:00Z"


class Fake:
    """git and gh: a clean branch level with its remote, runs that show once dispatched."""

    def __init__(self, *, status: str = "", behind: int = 0, ahead: int = 0, upstream: bool = True,
                 conclusion: str = "failure", confirmed: str = "success", records: bool = True,
                 staged: str = "crates/ooxml-oracle/goldens/x", egress: bool = False) -> None:
        self.calls: list[list[str]] = []
        self.status, self.behind, self.ahead, self.upstream = status, behind, ahead, upstream
        self.conclusion, self.confirmed, self.records, self.staged = conclusion, confirmed, records, staged
        self.egress = egress
        self.runs: list[dict] = []
        self.head = SHA

    def __call__(self, command: list[str]) -> str:
        self.calls.append(command)
        line = " ".join(command)
        if line == "git status --porcelain":
            return self.status
        if line == "git rev-parse --abbrev-ref HEAD":
            return "lane-x\n"
        if "@{u}" in line and "rev-parse" in line:
            if not self.upstream:
                raise subprocess.CalledProcessError(128, command)
            return "origin/lane-x\n"
        if line.startswith("git fetch"):
            return ""
        if line == "git rev-list --count HEAD..@{u}":
            return f"{self.behind}\n"
        if line == "git rev-list --count @{u}..HEAD":
            return f"{self.ahead}\n"
        if line == "git rev-parse HEAD":
            return self.head + "\n"
        if line.startswith("gh workflow run"):
            fields = dict(command[i + 1].split("=", 1) for i, arg in enumerate(command) if arg == "-f")
            self.dispatched_from = [*getattr(self, "dispatched_from", []), command[command.index("--ref") + 1]]
            title = f"Gates {fields['ref']} [{fields['gates']} / {fields['modes']} / fixtures {fields['fixtures']}]"
            title += " record" if fields.get("record") == "true" else ""
            self.runs.append({"databaseId": 100 + len(self.runs), "displayTitle": title, "createdAt": NOW,
                              "fields": fields})
            return ""
        if line.startswith("gh run list"):
            older = {"databaseId": 7, "displayTitle": f"Gates {SHA} [x / all / fixtures all] record",
                     "createdAt": "2026-11-30T10:00:00Z"}
            return json.dumps([older, *({k: r[k] for k in ("databaseId", "displayTitle", "createdAt")}
                                        for r in reversed(self.runs))])
        if line.startswith("gh run view"):
            recording = command[3] == "100"     # the first dispatch is the recording one
            return json.dumps({"status": "completed", "conclusion": self.conclusion if recording else self.confirmed})
        if line.startswith("gh run download"):
            if self.egress:     # GitHub's artifact egress over the account's limit
                raise subprocess.CalledProcessError(1, command, stderr="error downloading record-x\n"
                                                    "HTTP 503: Service Unavailable")
            if not self.records:
                raise subprocess.CalledProcessError(1, command, stderr="no valid artifacts found to download")
            folder = Path(command[command.index("--dir") + 1]) / "record-x"
            folder.mkdir(parents=True)
            (folder / gates_cycle.gates_goldens.RECORD).write_bytes(b"")
            return ""
        if line.startswith("git add"):
            return ""
        if line == "git diff --cached --name-only":
            return self.staged
        if line.startswith("git commit"):
            self.head = NEW
            return ""
        if line.startswith("git push"):
            return ""
        raise AssertionError(f"unexpected command: {line}")


def args(**more) -> argparse.Namespace:
    return argparse.Namespace(**{"source": "rule 1: the new answer", "gates": ",".join(gates_cycle.FULL),
                                 "modes": "all", "fixtures": "all", "tools": "", "timeout": 60,
                                 "trailer": ["Co-Authored-By: X <x@y>"], **more})


def at(fake: Fake) -> object:
    return mock.patch.object(gates_cycle.dt, "datetime", wraps=gates_cycle.dt.datetime,
                             **{"now.return_value": gates_cycle.dt.datetime(2026, 12, 1, 10, 0, 5,
                                                                             tzinfo=gates_cycle.dt.timezone.utc)})


class CycleTest(unittest.TestCase):
    def cycle(self, fake: Fake, bless=(0, ["| all | | 3 |"]), **more) -> tuple[int, list[str]]:
        out: list[str] = []
        with at(fake), mock.patch.object(gates_cycle.gates_goldens, "bless", return_value=bless) as blessed:
            code = gates_cycle.cycle(args(**more), run=fake, print_=out.append, sleep=lambda s: None)
        self.blessed = blessed
        return code, out

    def test_records_blesses_commits_and_confirms(self) -> None:
        fake = Fake()
        code, out = self.cycle(fake)
        self.assertEqual(code, 0, out)
        self.assertEqual([r["fields"] for r in fake.runs], [
            {"ref": SHA, "gates": "fixtures,corpus,reads", "record": "true", "modes": "all", "fixtures": "all"},
            {"ref": NEW, "gates": "fixtures,corpus,reads,seeds,bench,frozen", "record": "false", "modes": "all",
             "fixtures": "all"}])
        self.assertEqual(out[-2:], [f"recording run: 100 ({SHA}) blessed in {NEW}",
                                    f"confirming run: 101 ({NEW}) gates fixtures,corpus,reads,seeds,bench,frozen: success"])
        self.assertIn(["gh", "run", "view", "101", "--repo", gates_cycle.REPO, "--json", "status,conclusion"],
                      fake.calls)
        self.assertEqual(self.blessed.call_args.args[1], "rule 1: the new answer")
        commit = next(c for c in fake.calls if c[:2] == ["git", "commit"])
        self.assertIn("--trailer", commit)
        self.assertIn("Goldens blessed from gates run 100", commit[commit.index("-m") + 1])
        self.assertIn(["git", "add", "--", *gates_cycle.BLESSED], fake.calls)
        self.assertFalse([c for c in fake.calls if "--force" in c or "-f" in c and c[:2] == ["git", "push"]])

    def test_a_failed_full_gate_after_a_bless_fails_the_cycle(self) -> None:
        fake = Fake(confirmed="failure")
        code, out = self.cycle(fake)
        self.assertEqual(code, 1)
        self.assertEqual(out[-1], f"confirming run: 101 ({NEW}) gates fixtures,corpus,reads,seeds,bench,frozen: failure")
        self.assertIn("confirming: waiting for run 101 (timeout 60 s)", out)
        self.assertIn("confirming: run 101 ended failure", out)

    def test_the_full_gate_after_a_bless_has_the_timeout(self) -> None:
        fake = Fake()
        recorded = fake.__call__

        def running(command: list[str]) -> str:
            if command[:3] == ["gh", "run", "view"] and command[3] != "100":
                return json.dumps({"status": "in_progress", "conclusion": None})
            return recorded(command)
        out: list[str] = []
        with at(fake), mock.patch.object(gates_cycle.gates_goldens, "bless", return_value=(0, [])), \
                self.assertRaisesRegex(TimeoutError, "run 101 still in_progress after 60 s"):
            gates_cycle.cycle(args(), run=running, print_=out.append, sleep=lambda s: None)
        self.assertIn(f"confirming: run 101 on {NEW} (https://github.com/{gates_cycle.REPO}/actions/runs/101)", out)

    def test_each_run_is_dispatched_from_the_branchs_gates_yml(self) -> None:
        # a branch that changes gates.yml (the frozen job, say) is gated by the workflow it merges
        for fake in (Fake(), Fake(conclusion="success", records=False)):
            code, out = self.cycle(fake)
            self.assertEqual(code, 0, out)
            self.assertEqual(fake.dispatched_from, ["lane-x", "lane-x"])
            self.assertIn(f"recording: dispatching gates fixtures,corpus,reads on {SHA} (gates.yml of lane-x)", out)

    def test_the_full_gate_is_every_gate_gates_yml_runs_by_default(self) -> None:
        workflow = (Path(__file__).resolve().parents[1] / ".github" / "workflows" / "gates.yml").read_text()
        inputs = workflow[workflow.index("workflow_dispatch:"):]
        gates = inputs[inputs.index("      gates:"):]
        default = next(line for line in gates.splitlines() if line.strip().startswith("default:"))
        self.assertEqual(tuple(default.split(":", 1)[1].strip().split(",")), gates_cycle.FULL)
        self.assertIn("frozen", gates_cycle.FULL)

    def test_a_scoped_cycle_passes_its_tools(self) -> None:
        fake = Fake()
        self.cycle(fake, tools="word_lists")
        self.assertEqual({r["fields"]["tools"] for r in fake.runs}, {"word_lists"})

    def test_refusals(self) -> None:
        for fake, why in ((Fake(status=" M tools/x.py\n"), "uncommitted"), (Fake(behind=2), "2 commit(s) behind"),
                          (Fake(ahead=1), "push first"), (Fake(upstream=False), "no remote branch")):
            code, out = self.cycle(fake)
            self.assertEqual(code, 1)
            self.assertIn(why, out[0])
            self.assertEqual(fake.runs, [])     # nothing dispatched
        fake = Fake()
        code, out = self.cycle(fake, gates="seeds,bench")
        self.assertEqual((code, fake.runs), (1, []))
        self.assertIn("no gate that records", out[0])

    def test_a_recording_with_nothing_changed_is_confirmed_by_the_other_gates_on_its_sha(self) -> None:
        # records=True: a passing recording is not downloaded at all, records or not
        fake = Fake(conclusion="success", records=True)
        code, out = self.cycle(fake)
        self.assertEqual(code, 0, out)
        # the confirming run is the gates the recording did not run, on the same sha
        self.assertEqual([r["fields"] for r in fake.runs], [
            {"ref": SHA, "gates": "fixtures,corpus,reads", "record": "true", "modes": "all", "fixtures": "all"},
            {"ref": SHA, "gates": "seeds,bench,frozen", "record": "false", "modes": "all", "fixtures": "all"}])
        self.assertTrue(any("no differences, nothing to bless" in line for line in out))
        self.assertEqual(out[-2:], [f"recording run: 100 ({SHA}) no differences",
                                    f"confirming run: 101 ({SHA}) gates seeds,bench,frozen: success"])
        # it was waited for; nothing was downloaded, blessed, committed or pushed
        self.assertIn(["gh", "run", "view", "101", "--repo", gates_cycle.REPO, "--json", "status,conclusion"],
                      fake.calls)
        self.assertFalse([c for c in fake.calls if c[:3] == ["gh", "run", "download"]])
        self.blessed.assert_not_called()
        self.assertFalse([c for c in fake.calls if c[:2] in (["git", "commit"], ["git", "push"])])

    def test_a_recording_of_every_gate_asked_needs_no_confirming_run(self) -> None:
        fake = Fake(conclusion="success")
        code, out = self.cycle(fake, gates="fixtures,reads")
        self.assertEqual(code, 0, out)
        self.assertEqual([r["fields"]["gates"] for r in fake.runs], ["fixtures,reads"])
        self.assertEqual(out[-2:], [f"recording run: 100 ({SHA}) no differences",
                                    f"confirming run: none ({SHA}): the recording ran every gate asked"])

    def test_a_failed_other_gate_after_no_change_fails_the_cycle(self) -> None:
        fake = Fake(conclusion="success", confirmed="failure")
        code, out = self.cycle(fake)
        self.assertEqual(code, 1)
        self.assertEqual(out[-1], f"confirming run: 101 ({SHA}) gates seeds,bench,frozen: failure")

    def test_records_that_cannot_be_downloaded_stop_the_cycle_with_a_message(self) -> None:
        fake = Fake(conclusion="failure", egress=True)
        code, out = self.cycle(fake)
        self.assertEqual(code, 1)
        self.assertEqual(len(fake.runs), 1)
        self.assertIn("could not be downloaded (HTTP 503: Service Unavailable)", out[-1])
        self.assertIn("--resume 100", out[-1])
        self.blessed.assert_not_called()
        self.assertFalse([c for c in fake.calls if c[:2] in (["git", "commit"], ["git", "push"])])

    def test_a_failed_recording_without_records_confirms_nothing(self) -> None:
        fake = Fake(conclusion="failure", records=False)
        code, out = self.cycle(fake)
        self.assertEqual(code, 1)
        self.assertEqual(len(fake.runs), 1)
        self.assertIn("nothing to bless", out[-1])

    def test_the_full_gate_after_no_change_has_the_timeout(self) -> None:
        fake = Fake(conclusion="success", records=False)
        recorded = fake.__call__

        def running(command: list[str]) -> str:
            if command[:3] == ["gh", "run", "view"] and command[3] != "100":
                fake.calls.append(command)
                return json.dumps({"status": "in_progress", "conclusion": None})
            return recorded(command)
        out: list[str] = []
        with at(fake), self.assertRaisesRegex(TimeoutError, "run 101 still in_progress after 60 s"):
            gates_cycle.cycle(args(), run=running, print_=out.append, sleep=lambda s: None)
        # the run ids were printed before the wait
        self.assertIn("confirming: run 101", "\n".join(out))

    def test_each_progress_line_is_flushed_as_printed(self) -> None:
        class Stream(io.StringIO):
            """Notes what was written by each flush."""

            def __init__(self) -> None:
                super().__init__()
                self.flushed: list[str] = []

            def flush(self) -> None:
                self.flushed.append(self.getvalue())
                super().flush()
        stream = Stream()
        fake = Fake(conclusion="success", records=False)
        with at(fake), mock.patch.object(sys, "stdout", stream):
            gates_cycle.cycle(args(), run=fake, sleep=lambda s: None)
        lines = stream.getvalue().splitlines()
        # every line is out by a flush of its own, the run ids before their waits
        self.assertEqual([f.splitlines()[-1] for f in stream.flushed if f], lines)
        for kind, run_id in (("recording", 100), ("confirming", 101)):
            found = lines.index(f"{kind}: run {run_id} on {SHA} (https://github.com/{gates_cycle.REPO}/actions/runs/{run_id})")
            self.assertEqual(lines[found + 1], f"{kind}: waiting for run {run_id} (timeout 60 s)")
            self.assertIn(f"{kind}: dispatching gates", lines[found - 1])
            self.assertEqual(lines[found + 2], f"{kind}: run {run_id} ended success")

    def test_a_refused_bless_commits_nothing(self) -> None:
        fake = Fake()
        code, out = self.cycle(fake, bless=(1, ["Refused: 2 answers without a source"]))
        self.assertEqual(code, 1)
        self.assertEqual(out[-2:], ["Refused: 2 answers without a source", "refused: the bless wrote nothing"])
        self.assertFalse([c for c in fake.calls if c[:2] in (["git", "commit"], ["git", "push"])])
        self.assertEqual(len(fake.runs), 1)

    def test_a_failed_recording_whose_bless_changes_no_file_fails_the_cycle(self) -> None:
        fake = Fake(conclusion="failure", staged="")
        code, out = self.cycle(fake)
        self.assertEqual(code, 1)
        self.assertEqual(out[-1], f"refused: the recording run 100 (failure) failed and its bless changed no file: "
                                  f"no passing gate exists for {SHA}")
        self.assertEqual(len(fake.runs), 1)     # nothing confirmed
        self.assertFalse([c for c in fake.calls if c[:2] in (["git", "commit"], ["git", "push"])])

    def test_a_cancelled_recording_is_not_blessed(self) -> None:
        fake = Fake(conclusion="cancelled")
        code, out = self.cycle(fake)
        self.assertEqual(code, 1)
        self.assertIn("ended cancelled", out[-1])
        self.assertFalse([c for c in fake.calls if c[:3] == ["gh", "run", "download"]])

    def test_the_run_is_found_by_its_sha_and_kind(self) -> None:
        self.assertTrue(gates_cycle.title_matches(f"Gates {SHA} [a / all / fixtures all] record", SHA, True))
        self.assertFalse(gates_cycle.title_matches(f"Gates {SHA} [a / all / fixtures all]", SHA, True))
        self.assertFalse(gates_cycle.title_matches(f"Gates {SHA} [a / all / fixtures all] record", SHA, False))
        self.assertFalse(gates_cycle.title_matches(f"Gates {NEW} [a / all / fixtures all]", SHA, False))

    def test_waits_have_a_timeout(self) -> None:
        running = lambda command: json.dumps({"status": "in_progress", "conclusion": None})  # noqa: E731
        with self.assertRaisesRegex(TimeoutError, "still in_progress after 60 s"):
            gates_cycle.wait(running, 5, 60, sleep=lambda s: None)
        with at(Fake()), self.assertRaisesRegex(TimeoutError, "no gates run"):
            gates_cycle.dispatch(lambda command: "[]", SHA, {"gates": "fixtures"}, sleep=lambda s: None, find_for=20)

    def test_the_run_found_is_the_dispatch_on_the_full_sha_of_its_kind_since_the_dispatch(self) -> None:
        since = gates_cycle.dt.datetime(2026, 12, 1, 10, 0, 0, tzinfo=gates_cycle.dt.timezone.utc)

        def item(run_id: int, sha: str, created: str, record: bool = True) -> dict:
            return {"databaseId": run_id, "createdAt": created,
                    "displayTitle": f"Gates {sha} [fixtures / all / fixtures all]" + (" record" if record else "")}

        listed = [item(1, SHA, "2026-12-01T09:59:59Z"),            # before the dispatch: an older run
                  item(2, SHA[:12], "2026-12-01T10:01:00Z"),       # a short sha is not the full sha
                  item(3, NEW, "2026-12-01T10:01:00Z"),            # another sha
                  item(4, SHA, "2026-12-01T10:01:00Z", record=False),  # the other kind
                  item(5, SHA, "2026-12-01T10:02:00Z"),
                  item(6, SHA, "2026-12-01T10:03:00Z")]
        self.assertEqual(gates_cycle.found(listed, SHA, True, since), 6)
        self.assertEqual(gates_cycle.found(listed, SHA, False, since), 4)
        self.assertIsNone(gates_cycle.found(listed[:4], SHA, True, since))
        self.assertIsNone(gates_cycle.found(listed, "c" * 40, True, since))

    def test_a_run_listed_minutes_after_its_dispatch_is_found(self) -> None:
        fake = Fake()
        lists = {"n": 0}

        def slow(command: list[str]) -> str:
            if " ".join(command).startswith("gh run list"):
                lists["n"] += 1
                if lists["n"] <= 40:        # 40 polls of 15 s: listed after ten minutes
                    return "[]"
            return fake(command)

        with at(fake):
            run_id = gates_cycle.dispatch(slow, SHA, {"gates": "fixtures", "modes": "all", "fixtures": "all",
                                                      "record": "true"}, sleep=lambda s: None)
        self.assertEqual(run_id, 100)
        self.assertEqual(len([c for c in fake.calls if c[:3] == ["gh", "workflow", "run"]]), 1)

    def resume(self, title: str, conclusion: str = "success") -> tuple[int, list[str], Fake]:
        fake = Fake(conclusion=conclusion, records=False)

        def with_view(command: list[str]) -> str:
            if command[:3] == ["gh", "run", "view"] and command[3] == "900":
                if "displayTitle" in command:
                    return json.dumps({"displayTitle": title})
                return json.dumps({"status": "completed", "conclusion": conclusion})
            return fake(command)

        out: list[str] = []
        with at(fake):
            code = gates_cycle.cycle(args(resume=900), run=with_view, print_=out.append, sleep=lambda s: None)
        return code, out, fake

    def test_a_recording_run_is_taken_up_not_dispatched_again(self) -> None:
        code, out, fake = self.resume(f"Gates {SHA} [fixtures,corpus,reads / all / fixtures all] record")
        self.assertEqual(code, 0)
        dispatched = [c for c in fake.calls if c[:3] == ["gh", "workflow", "run"]]
        self.assertEqual(len(dispatched), 1)            # the confirming gate only: the gates not recorded
        self.assertIn("record=false", dispatched[0])
        self.assertIn("gates=seeds,bench,frozen", dispatched[0])
        self.assertIn(f"ref={SHA}", dispatched[0])
        self.assertIn("recording: taking up run 900", out[0])

    def test_a_confirming_run_is_taken_up_and_reported(self) -> None:
        code, out, fake = self.resume(f"Gates {SHA} [fixtures,corpus,reads,seeds,bench,frozen / all / fixtures all]")
        self.assertEqual(code, 0)
        self.assertFalse([c for c in fake.calls if c[:3] == ["gh", "workflow", "run"]])
        self.assertEqual(out[-1], f"confirming run: 900 ({SHA}) gates fixtures,corpus,reads,seeds,bench,frozen: success")

    def test_a_run_on_another_sha_is_not_taken_up(self) -> None:
        code, out, fake = self.resume(f"Gates {NEW} [fixtures / all / fixtures all] record")
        self.assertEqual(code, 1)
        self.assertIn("is not a gates run on HEAD's full sha", out[-1])
        self.assertFalse([c for c in fake.calls if c[:3] == ["gh", "workflow", "run"]])


if __name__ == "__main__":
    unittest.main()
