"""tools/nightly_issue.py: findings from job logs, signatures, and which issue each post goes to.

The fixtures under tools/testdata/nightly/ are trimmed logs of our own nightly jobs (Rust fuzz
2026-12-12, CI docx-agent shard and its "required" aggregator 2026-12-14); the rest is made up.
Nothing here calls gh: the dry run is tested with the gh calls replaced.
"""
from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import nightly_issue as ni  # noqa: E402

DATA = Path(__file__).resolve().parent / "testdata" / "nightly"
FUZZ_JOB = "fuzz (4 minutes per target)"
PYTEST_JOB = "test / docx-agent (ubuntu-latest, 3.10, 4/4)"
REQUIRED_JOB = "required (ubuntu, build)"
RUN = "https://github.com/o/r/actions/runs/1"


def log(name: str) -> str:
    return (DATA / f"{name}.log").read_text(encoding="utf-8")


def stamp(lines: list[str]) -> str:
    return "\n".join(f"2026-12-01T01:02:03.4567890Z {l}" for l in lines)


class Findings(unittest.TestCase):
    def test_fuzz_crashes_name_the_target_and_the_panic_line(self):
        found = ni.findings(FUZZ_JOB, log("fuzz-crash"))
        self.assertEqual(
            [f.signature("Rust") for f in found],
            ["Rust | fuzz (4 minutes per target) | fuzz crash | opc_import | fuzz_targets/opc_import.rs:23",
             "Rust | fuzz (4 minutes per target) | fuzz crash | data_import | fuzz_targets/data_import.rs:70"])
        self.assertIn("panicked at fuzz_targets/opc_import.rs:23:9:", found[0].excerpt[0])
        self.assertEqual(found[0].excerpt[1], "ppt/theme/theme2.xml")
        self.assertEqual(found[1].excerpt[1], "an expanded column is replaced")
        self.assertEqual(found[0].title("Rust"), "Nightly Rust: fuzz (4 minutes per target) opc_import")

    def test_a_slow_unit_is_not_a_failure(self):
        found = ni.findings(FUZZ_JOB, log("fuzz-crash"))
        self.assertNotIn("metafile_draw", [f.subject for f in found])

    def test_pytest_summary_names_the_test_and_its_cause(self):
        (f,) = ni.findings(PYTEST_JOB, log("pytest-error"))
        self.assertEqual((f.kind, f.subject, f.generic), ("test", "tests/test_release_refusals.py", False))
        self.assertEqual(f.excerpt[-1], "E   ModuleNotFoundError: No module named 'tomllib'")

    def test_an_aggregator_has_only_the_generic_exit_line_and_the_lines_before_it(self):
        (f,) = ni.findings(REQUIRED_JOB, log("required"))
        self.assertTrue(f.generic)
        self.assertEqual(f.location, "Process completed with exit code N.")
        self.assertIn("plan, test (ubuntu), build: success failure success", f.excerpt)

    def test_rust_tests_take_their_threads_panic_location(self):
        text = stamp([
            "running 3 tests",
            "test style::keeps_the_name ... ok",
            "test table::rows_split ... FAILED",
            "test table::cells_merge ... FAILED",
            "failures:",
            "---- table::rows_split stdout ----",
            "thread 'table::rows_split' (412) panicked at crates/demo/tests/table.rs:88:5:",
            "assertion `left == right` failed",
            "  left: 3",
            "---- table::cells_merge stdout ----",
            "thread 'table::cells_merge' panicked at crates/demo/src/merge.rs:17:9:",
            "a merged cell is empty",
            "##[error]Process completed with exit code 101.",
        ])
        found = ni.findings("rust (test)", text)
        self.assertEqual([(f.subject, f.location) for f in found],
                         [("table::rows_split", "crates/demo/tests/table.rs:88"),
                          ("table::cells_merge", "crates/demo/src/merge.rs:17")])
        self.assertEqual(found[0].excerpt[1], "assertion `left == right` failed")

    def test_a_fuzz_timeout_without_a_panic_is_its_own_kind(self):
        text = stamp([
            "INFO: Running with entropic power schedule (0xFF, 100).",
            "ALARM: working on the last Unit for 21 seconds",
            "==77== ERROR: libFuzzer: timeout after 21 seconds",
            "SUMMARY: libFuzzer: timeout",
            "artifact_prefix='/home/runner/work/_temp/crashes/glyph_ink/'; Test unit written to "
            "/home/runner/work/_temp/crashes/glyph_ink/timeout-0123456789abcdef0123456789abcdef01234567",
            "##[error]glyph_ink failed",
        ])
        (f,) = ni.findings(FUZZ_JOB, text)
        self.assertEqual((f.kind, f.subject, f.location), ("fuzz timeout", "glyph_ink", ""))

    def test_the_last_specific_error_line_wins_over_the_exit_code(self):
        text = stamp(["##[error]first thing", "##[error]bench tools-word over budget: 812 ms > 700 ms",
                      "##[error]Process completed with exit code 1."])
        (f,) = ni.findings("bench", text)
        self.assertEqual((f.location, f.generic), ("bench tools-word over budget: N ms > N ms", False))

    def test_normalise_drops_run_specific_parts(self):
        self.assertEqual(
            ni.normalise("\x1b[31mfailed\x1b[0m  at /home/runner/work/_temp/x/y.bin after 0123abcd4567ef89 in 12.5 s"),
            "failed at <tmp> after <hex> in N.N s")
        self.assertEqual(len(ni.normalise("x" * 500)), ni.SIGNATURE_MESSAGE_CHARS)

    def test_excerpts_are_bounded(self):
        text = stamp(["thread 'big' panicked at src/a.rs:1:1:"] + ["y" * 1000] * 30)
        (f,) = ni.findings("job", text)
        self.assertLessEqual(len(f.excerpt), ni.EXCERPT_LINES + 1)
        self.assertLessEqual(sum(len(l) for l in f.excerpt), ni.EXCERPT_CHARS + 10)


def fuzz_findings():
    return ni.findings(FUZZ_JOB, log("fuzz-crash"))


class Issues(unittest.TestCase):
    LEGACY = {"number": 487, "title": "Nightly Rust failed", "body": "The nightly Rust run failed", "comments": []}

    def test_new_signatures_open_new_issues_even_with_a_legacy_issue_open(self):
        actions = ni.plan_failure("Rust", "6895e03863c8", RUN, fuzz_findings(), [self.LEGACY])
        self.assertEqual([a.issue for a in actions], [None, None])
        self.assertEqual(actions[0].title, "Nightly Rust: fuzz (4 minutes per target) opc_import")
        self.assertIn("<!-- nightly-signature: Rust | fuzz (4 minutes per target) | fuzz crash | opc_import | "
                      "fuzz_targets/opc_import.rs:23 -->", actions[0].body)
        self.assertIn("ppt/theme/theme2.xml", actions[0].body)
        self.assertIn("data_import", actions[0].body)  # the run's other failure is listed

    def test_a_known_signature_gets_a_comment(self):
        first = ni.plan_failure("Rust", "6895e038", RUN, fuzz_findings(), [])
        open_ = [{"number": 900 + n, "title": a.title, "body": a.body, "comments": []} for n, a in enumerate(first)]
        again = ni.plan_failure("Rust", "dc033973", RUN, fuzz_findings(), open_)
        self.assertEqual([a.issue for a in again], [900, 901])
        self.assertTrue(again[0].body.startswith("Failed again on dc033973"))
        self.assertNotIn("nightly-signature", again[0].body)

    def test_a_new_panic_location_in_the_same_target_is_new(self):
        first = ni.plan_failure("Rust", "6895e038", RUN, fuzz_findings()[:1], [])
        moved = fuzz_findings()[:1]
        moved[0].location = "fuzz_targets/opc_import.rs:31"
        open_ = [{"number": 900, "title": first[0].title, "body": first[0].body, "comments": []}]
        (action,) = ni.plan_failure("Rust", "dc033973", RUN, moved, open_)
        self.assertIsNone(action.issue)

    def test_an_issue_without_a_marker_matches_by_its_title(self):
        f = fuzz_findings()[0]
        open_ = [{"number": 12, "title": f.title("Rust"), "body": "opened by hand", "comments": []}]
        (action, _) = ni.plan_failure("Rust", "6895e038", RUN, fuzz_findings(), open_)
        self.assertEqual(action.issue, 12)

    def test_aggregators_are_folded_when_another_job_has_a_finding(self):
        found = ni.findings(PYTEST_JOB, log("pytest-error")) + ni.findings(REQUIRED_JOB, log("required"))
        (action,) = ni.plan_failure("CI", "dc033973", RUN, found, [])
        self.assertEqual(action.title, f"Nightly CI: {PYTEST_JOB} tests/test_release_refusals.py")
        self.assertIn(f"Also failed, with no failure line of their own: `{REQUIRED_JOB}`", action.body)

    def test_an_aggregator_alone_still_gets_an_issue(self):
        (action,) = ni.plan_failure("CI", "dc033973", RUN, ni.findings(REQUIRED_JOB, log("required")), [])
        self.assertEqual(action.title, f"Nightly CI: {REQUIRED_JOB} Process completed with exit code N.")

    def test_posts_are_capped_and_the_rest_listed(self):
        found = [ni.Finding("rust (test)", "test", f"t::case_{n}", "", ["x"]) for n in range(9)]
        actions = ni.plan_failure("Rust", "abc", RUN, found, [])
        self.assertEqual(len(actions), ni.MAX_POSTS)
        self.assertIn("t::case_8", actions[-1].body)
        self.assertIn("3 more not posted separately", actions[-1].body)

    def test_a_pass_notes_each_open_issue_of_the_workflow_once(self):
        issues = [
            self.LEGACY,
            {"number": 900, "title": "Nightly Rust: fuzz (4 minutes per target) opc_import", "body": "", "comments": []},
            {"number": 901, "title": "Nightly Rust: rust (test) t::a", "body": "",
             "comments": [{"body": "Nightly Rust passed on 11111111: x"}]},
            {"number": 470, "title": "Nightly CI failed", "body": "", "comments": []},
            {"number": 13, "title": "Nightly Rustdoc: x", "body": "", "comments": []},
        ]
        actions = ni.plan_pass("Rust", "dc033973aa", RUN, issues)
        self.assertEqual([a.issue for a in actions], [487, 900])
        self.assertTrue(actions[0].body.startswith(f"Nightly Rust passed on dc033973: {RUN}"))

    def test_outcome(self):
        self.assertEqual(ni.outcome({"a": {"result": "success"}, "b": {"result": "skipped"}}), "passed")
        self.assertEqual(ni.outcome({"a": {"result": "failure"}, "b": {"result": "cancelled"}}), "failed")
        self.assertEqual(ni.outcome({"a": {"result": "cancelled"}}), "neither")


class DryRun(unittest.TestCase):
    def run_main(self, needs: dict, jobs, issues):
        logs = {1: log("fuzz-crash")}
        out = io.StringIO()
        with mock.patch.object(ni, "failed_jobs", return_value=[ni.Job(*job) for job in jobs]), \
                mock.patch.object(ni, "job_log", side_effect=lambda repo, i: logs[i]), \
                mock.patch.object(ni, "open_issues", return_value=issues), \
                mock.patch.object(ni, "post") as post, contextlib.redirect_stdout(out):
            ni.main(["--repo", "o/r", "--run-id", "1", "--workflow", "Rust", "--sha", "6895e038abc",
                     "--needs", json.dumps(needs), "--dry-run"])
        post.assert_not_called()
        return out.getvalue()

    def test_a_failed_run_prints_its_posts_and_posts_nothing(self):
        text = self.run_main({"fuzz": {"result": "failure"}}, [(1, FUZZ_JOB)], [])
        self.assertEqual(text.count("=== would post: new issue:"), 2)
        self.assertIn("Nightly Rust: fuzz (4 minutes per target) data_import", text)

    def test_a_passed_run_prints_its_notes(self):
        text = self.run_main({"fuzz": {"result": "success"}}, [], [Issues.LEGACY])
        self.assertIn("=== would post: comment on #487: Nightly Rust failed", text)

    def test_a_cancelled_run_posts_nothing(self):
        text = self.run_main({"fuzz": {"result": "cancelled"}}, [], [Issues.LEGACY])
        self.assertIn("nothing to post", text)

    def test_a_job_cancelled_after_it_started_is_posted_with_what_its_log_shows(self):
        text = self.run_main({"fuzz": {"result": "cancelled"}}, [(1, FUZZ_JOB, "Fuzz")], [Issues.LEGACY])
        self.assertEqual(text.count("=== would post: new issue:"), 3)  # the log's two crashes, and the step
        self.assertIn(f"Rust | {FUZZ_JOB} | cancelled | Fuzz | -", text)


class Jobs(unittest.TestCase):
    def test_a_cancelled_job_counts_only_once_it_started(self):
        steps = [{"name": "Build", "conclusion": "success"}, {"name": "Fuzz", "conclusion": "cancelled"}]
        jobs = [{"id": 1, "name": "ok", "conclusion": "success", "steps": steps[:1]},
                {"id": 2, "name": "bad", "conclusion": "failure", "steps": []},
                {"id": 3, "name": "no runner", "conclusion": "cancelled", "steps": []},
                {"id": 4, "name": "too long", "conclusion": "cancelled", "steps": steps},
                {"id": 5, "name": "running", "conclusion": None, "steps": steps[:1]}]
        self.assertEqual(ni.bad_jobs(jobs), [ni.Job(2, "bad"), ni.Job(4, "too long", "Fuzz")])

    def test_a_cancelled_job_without_a_finding_says_the_step_only(self):
        (f,) = ni.job_findings(ni.Job(4, "too long", "Fuzz"), "##[error]The operation was canceled.\n")
        self.assertEqual(f.signature("Rust"), "Rust | too long | cancelled | Fuzz | -")

    def test_escape_sequences_never_reach_a_post(self):
        raw = ("2026-12-21T09:00:00.0000000Z \x1b[31mFAILED\x1b[0m tests/test_a.py::test_b - "
               "\x1b]8;;http://x\x07link\x1b]8;;\x1b\\ \x1b[?25l\x1b(B\x1bPq\x1b\\\x1b=\x9b\x07\x00bad\x1b[1;2H\r")
        self.assertEqual(ni.clean(raw), "FAILED tests/test_a.py::test_b - link bad")
        (f,) = ni.findings("job", raw)
        self.assertEqual((f.kind, f.subject), ("test", "tests/test_a.py::test_b"))
        (action,) = ni.plan_failure("CI", "abc", RUN, [f], [])
        self.assertNotRegex(action.title + action.body, r"[\x00-\x09\x0b-\x1f\x7f-\x9f]")

    def test_a_log_is_asked_for_with_the_flag_then_without_where_gh_does_not_know_it(self):
        def done(code, out=b"", err=b""):
            return subprocess.CompletedProcess([], code, out, err)

        flag, unknown = "--allow-escape-sequences", done(1, err=b"unknown flag: --allow-escape-sequences\n")
        gone = "##[error]the job's log could not be read: gh: HTTP 404"
        for answers, flagged, text in (([done(0, b"log")], [True], "log"),
                                       ([unknown, done(0, b"log")], [True, False], "log"),
                                       ([done(1, err=b"gh: HTTP 404")], [True], gone)):
            with mock.patch.object(ni.subprocess, "run", side_effect=answers) as run:
                self.assertEqual(ni.job_log("o/r", 7), text)
            self.assertEqual([flag in call.args[0] for call in run.call_args_list], flagged)


if __name__ == "__main__":
    unittest.main()
