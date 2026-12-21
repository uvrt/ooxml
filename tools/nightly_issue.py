#!/usr/bin/env python3
"""The nightly failure issues (nightly-issue.yml): a new failure must look new.

Every scheduled workflow (ci.yml, rust.yml, gates.yml, freethreading.yml) ends with a job
that runs this once, pass or fail:

    python3 tools/nightly_issue.py --repo OWNER/REPO --run-id ID --workflow NAME --sha SHA \
        --needs '<the calling job's needs context as JSON>' [--dry-run]

A failed run (a job failed, or was cancelled after it started: past its time limit, as a rule,
since nothing cancels a scheduled run; a job no runner took has no steps and is not one): each
such job's log (``gh api .../actions/jobs/<id>/logs``; the run is still in
progress, so ``gh run view --log-failed`` would refuse) gives its findings, the first useful
failure lines:

- a libFuzzer crash: the target (from "Test unit written to .../<target>/crash-...") and the
  panic line ("panicked at fuzz_targets/x.rs:N:M:" and its message), or the libFuzzer error
  (timeout, out-of-memory) when nothing panicked;
- failing tests: Rust's "test a::b ... FAILED" (with the test thread's panic location) and
  pytest's short summary ("FAILED path::test - msg", "ERROR path - msg");
- else the job's last "##[error]" line, with the lines before it when that is only
  "Process completed with exit code N";
- of a job cancelled after it started, also the step it was in ("cancelled").

A job whose only finding is that generic exit-code line (an aggregator such as "required
(...)") is listed under "also failed" when another job of the run has a finding of its own.

Each finding has a signature, ``workflow | job | kind | target or test | location``:
the location is ``path:line`` (the column dropped); a kind without one (an ``error``) uses the
error line instead, normalised: terminal escape sequences and timestamps gone, runner temp paths ``<tmp>``,
hex runs of 8 or more ``<hex>``, digit runs ``N``, whitespace collapsed, at most 120 characters.
The panic message is shown but is not part of the signature (it often names run data).

An open issue whose body carries ``<!-- nightly-signature: S -->`` (or, without any marker,
whose title is the one S would get) is commented on; a new S opens "Nightly <workflow>: <job>
<target or test>".  At most MAX_POSTS issues are posted to per run; the findings past that are
listed by name in the last post.  Issues made before signatures (no marker, "Nightly <workflow>
failed") never match a failure, so a new failure opens an issue of its own.

A run whose only trouble is jobs no runner took is neither: nothing is posted.  A passed run
(every needed job succeeded or was skipped) comments "Nightly <workflow> passed on
<sha>" on each open nightly issue of that workflow whose latest comment is not already such a
note.  Nothing is ever closed or edited: a person closes the issue.

``--dry-run`` only reads (jobs, logs, open issues) and prints what it would post.
"""
from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from dataclasses import dataclass, field

#: Issues opened or commented on per run at most; findings past it are listed in the last post.
MAX_POSTS = 6
#: The most of one job's log read (its end: failures are reported last).
MAX_LOG_BYTES = 20_000_000
#: One finding's excerpt: at most this many lines, each at most LINE_CHARS, EXCERPT_CHARS in all.
EXCERPT_LINES = 12
LINE_CHARS = 240
EXCERPT_CHARS = 1500
#: A post's body (GitHub's limit is 65,536).
MAX_BODY_CHARS = 60_000
#: The longest normalised error line in a signature.
SIGNATURE_MESSAGE_CHARS = 120
#: Job conclusions that are failures.
FAILED = ("failure", "timed_out")

_TIMESTAMP = re.compile(r"^\ufeff?\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z ?")
#: Terminal escape sequences: CSI (colours, cursor), OSC (titles, links), DCS and their like, the
#: short ones, then any control character left.
_ESCAPES = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?|\x1b[PX^_][^\x1b]*(?:\x1b\\)?"
                      r"|\x1b[ -/]*[0-~]|[\x00-\x08\x0b-\x1f\x7f-\x9f]")
_PANIC = re.compile(r"^thread '([^']*)'(?: \(\d+\))? panicked at (.+?):(\d+):\d+:\s*(.*)$")
_LIBFUZZER = re.compile(r"ERROR: libFuzzer: (.+?)\s*$")
_UNIT = re.compile(r"Test unit written to (\S+)/(?:crash|timeout|oom|leak)-[0-9a-f]+")
_TARGET_FAILED = re.compile(r"^##\[error\](\S+) failed$")
_RUST_TEST = re.compile(r"^test (\S+) \.\.\. FAILED$")
_PYTEST = re.compile(r"^(FAILED|ERROR) (\S+)(?: - (.*))?$")
_ERROR = re.compile(r"^##\[error\](.*)$")
_EXIT = re.compile(r"^Process completed with exit code \d+\.?$")
_MARKER = re.compile(r"<!-- nightly-signature: (.*?) -->")


@dataclass
class Finding:
    """One failure of one job: what failed, where, and the lines that show it."""

    job: str
    kind: str  # "fuzz crash", "fuzz timeout", ..., "panic", "test", "cancelled", "error"
    subject: str = ""  # the fuzz target or test; "" for an error
    location: str = ""  # path:line, or the normalised error line
    excerpt: list[str] = field(default_factory=list)
    generic: bool = False  # only "Process completed with exit code N"

    def signature(self, workflow: str) -> str:
        return " | ".join((workflow, self.job, self.kind, self.subject or "-", self.location or "-"))

    def title(self, workflow: str) -> str:
        what = self.subject or self.location
        return f"Nightly {workflow}: {self.job} {what}".strip()[:200]


def clean(line: str) -> str:
    """A log line without its timestamp, terminal escape sequences and line end."""
    return _ESCAPES.sub("", _TIMESTAMP.sub("", line.rstrip("\r\n")))


def normalise(message: str) -> str:
    """An error line without its run-specific parts, for a signature."""
    text = _ESCAPES.sub("", message)
    text = re.sub(r"/home/runner/work/_temp/\S*|/tmp/\S*|[A-Z]:\\a\\_temp\\\S*", "<tmp>", text)
    text = re.sub(r"\b[0-9a-fA-F]{8,}\b", "<hex>", text)
    text = re.sub(r"\d+", "N", text)
    return " ".join(text.split())[:SIGNATURE_MESSAGE_CHARS]


def _excerpt(lines: list[str]) -> list[str]:
    out: list[str] = []
    total = 0
    for line in lines[:EXCERPT_LINES]:
        line = line if len(line) <= LINE_CHARS else line[: LINE_CHARS - 1] + "…"
        if total + len(line) > EXCERPT_CHARS:
            out.append("…")
            break
        out.append(line)
        total += len(line) + 1
    return out


def _panic_message(lines: list[str], start: int) -> list[str]:
    """The panic line at ``start`` and its message, up to the backtrace note."""
    out = [lines[start]]
    for line in lines[start + 1 : start + 6]:
        if line.startswith("note: run with") or line.startswith("==") or not line.strip():
            break
        out.append(line)
    return out


def _fuzz_findings(job: str, lines: list[str], used: set[int]) -> list[Finding]:
    found = []
    for i, line in enumerate(lines):
        m = _LIBFUZZER.search(line)
        if not m:
            continue
        error = m.group(1)
        target = ""
        for j in range(i + 1, min(i + 60, len(lines))):
            unit = _UNIT.search(lines[j])
            named = _TARGET_FAILED.match(lines[j])
            if unit or named:
                target = unit.group(1).rstrip("/").rsplit("/", 1)[-1] if unit else named.group(1)
                break
        panic = None
        for j in range(i - 1, max(i - 30, -1), -1):
            if _PANIC.match(lines[j]):
                panic = j
                break
            if "INFO: Running with" in lines[j] or "Done " in lines[j]:
                break
        if panic is not None:
            p = _PANIC.match(lines[panic])
            used.add(panic)
            excerpt = _panic_message(lines, panic) + [line]
            found.append(Finding(job, "fuzz crash", target, f"{p.group(2)}:{p.group(3)}", _excerpt(excerpt)))
        else:
            kind = "fuzz " + normalise(error.split(" after ")[0].split(" (")[0]).lower()
            found.append(Finding(job, kind, target, "", _excerpt([line] + lines[i + 1 : i + 4])))
    return found


def _test_findings(job: str, lines: list[str], used: set[int]) -> list[Finding]:
    found: dict[str, Finding] = {}
    panics: dict[str, tuple[int, str]] = {}
    for i, line in enumerate(lines):
        p = _PANIC.match(line)
        if p and i not in used and p.group(1) not in panics:
            panics[p.group(1)] = (i, f"{p.group(2)}:{p.group(3)}")
    for line in lines:
        m = _RUST_TEST.match(line)
        if m and m.group(1) not in found:
            name = m.group(1)
            at = panics.get(name)
            excerpt = _panic_message(lines, at[0]) if at else [line]
            found[name] = Finding(job, "test", name, at[1] if at else "", _excerpt(excerpt))
    for i, line in enumerate(lines):
        m = _PYTEST.match(line)
        if m and m.group(2) not in found:
            excerpt = [line] + [l for l in lines[i + 1 : i + 40] if l.startswith("E ")][-4:]
            found[m.group(2)] = Finding(job, "test", m.group(2), "", _excerpt(excerpt))
    # a panic outside any test (a binary, a build script): its thread and location
    for name, (i, location) in panics.items():
        if name not in found and i not in used:
            found[f"panic {name}"] = Finding(job, "panic", name, location, _excerpt(_panic_message(lines, i)))
    return list(found.values())


def _error_finding(job: str, lines: list[str]) -> Finding:
    errors = [(i, m.group(1)) for i, l in enumerate(lines) if (m := _ERROR.match(l))]
    specific = [(i, e) for i, e in errors if not _EXIT.match(e.strip())]
    if specific:
        i, error = specific[-1]
        return Finding(job, "error", "", normalise(error), _excerpt([lines[i]]))
    if errors:
        i, error = errors[-1]
        before = [l for l in lines[max(0, i - 40) : i] if l.strip() and not l.startswith("##[")][-6:]
        return Finding(job, "error", "", normalise(error), _excerpt(before + [lines[i]]), generic=True)
    return Finding(job, "error", "", "the job failed without an error line", [], generic=True)


def findings(job: str, log: str) -> list[Finding]:
    """The failures one job's log shows, first-useful-line first."""
    lines = [clean(l) for l in log.splitlines()]
    used: set[int] = set()
    found = _fuzz_findings(job, lines, used)
    found += _test_findings(job, lines, used)
    return found or [_error_finding(job, lines)]


@dataclass
class Action:
    """One post: a new issue (``issue`` None) or a comment on ``issue``."""

    issue: int | None
    title: str
    body: str


def _block(f: Finding) -> str:
    head = f"**{f.job}**: {f.kind}" + (f" in `{f.subject}`" if f.subject else "")
    head += f" at `{f.location}`" if f.location and f.kind != "error" else ""
    text = "\n".join(f.excerpt).replace("```", "'''")
    return head + (f"\n\n```text\n{text}\n```" if text else "")


def _body(lead: str, f: Finding, workflow: str, others: list[Finding], also: list[str], marker: bool) -> str:
    sig = f.signature(workflow)
    parts = [lead, _block(f), f"Signature: `{sig}`"]
    if others:
        parts.append("Other failures in this run:\n" + "\n".join(f"- `{o.signature(workflow)}`" for o in others))
    if also:
        parts.append("Also failed, with no failure line of their own: " + ", ".join(f"`{j}`" for j in also))
    if marker:
        parts.append(f"<!-- nightly-signature: {sig} -->")
    body = "\n\n".join(parts)
    return body if len(body) <= MAX_BODY_CHARS else body[: MAX_BODY_CHARS - 40] + "\n\n… (cut at the body cap)"


def _match(f: Finding, workflow: str, issues: list[dict]) -> int | None:
    sig, title = f.signature(workflow), f.title(workflow)
    for issue in issues:
        if sig in _MARKER.findall(issue.get("body") or ""):
            return issue["number"]
    for issue in issues:
        if not _MARKER.search(issue.get("body") or "") and issue["title"] == title:
            return issue["number"]
    return None


def plan_failure(workflow: str, sha: str, run_url: str, found: list[Finding], issues: list[dict]) -> list[Action]:
    """The posts for a failed run: one per distinct signature, MAX_POSTS at most."""
    specific = [f for f in found if not f.generic]
    also = [f.job for f in found if f.generic] if specific else []
    chosen = specific or found
    unique: dict[str, Finding] = {}
    for f in chosen:
        unique.setdefault(f.signature(workflow), f)
    chosen = list(unique.values())
    posted, rest = chosen[:MAX_POSTS], chosen[MAX_POSTS:]
    actions = []
    for n, f in enumerate(posted):
        others = [o for o in chosen if o is not f] if n == len(posted) - 1 else [o for o in posted if o is not f]
        number = _match(f, workflow, issues)
        if number is None:
            lead = f"The nightly {workflow} run of {sha[:8]} failed: {run_url}"
            body = _body(lead, f, workflow, others, also, marker=True)
            body += "\n\nTriage within a day: fix it, or name the owner here."
            actions.append(Action(None, f.title(workflow), body))
        else:
            lead = f"Failed again on {sha[:8]}: {run_url}"
            actions.append(Action(number, f.title(workflow), _body(lead, f, workflow, others, also, marker=False)))
    if rest:
        note = f"\n\n{len(rest)} more not posted separately (at most {MAX_POSTS} posts per run); listed above."
        actions[-1].body += note
    return actions


def passed_note(workflow: str) -> str:
    return f"Nightly {workflow} passed on "


def plan_pass(workflow: str, sha: str, run_url: str, issues: list[dict]) -> list[Action]:
    """The notes for a passed run: each open nightly issue of the workflow, once per green spell."""
    ours = re.compile(rf"^Nightly {re.escape(workflow)}(?: failed$|: )")
    actions = []
    for issue in issues:
        if not ours.match(issue["title"]):
            continue
        comments = issue.get("comments") or []
        if comments and (comments[-1].get("body") or "").startswith(passed_note(workflow)):
            continue
        body = f"{passed_note(workflow)}{sha[:8]}: {run_url}\n\nNo job of this run failed. Close this issue once the fix is confirmed."
        actions.append(Action(issue["number"], issue["title"], body))
    return actions


def outcome(needs: dict) -> str:
    """"failed", "passed" or "neither" (cancelled) from the calling job's ``needs``."""
    results = [v.get("result") for v in needs.values()]
    if "failure" in results:
        return "failed"
    return "passed" if all(r in ("success", "skipped") for r in results) else "neither"


# --- GitHub (gh) -------------------------------------------------------------------------

def _gh(*args: str, stdin: str | None = None) -> str:
    done = subprocess.run(["gh", *args], input=stdin, capture_output=True, text=True, check=False)
    if done.returncode:
        raise SystemExit(f"gh {' '.join(args[:3])} failed: {done.stderr.strip()}")
    return done.stdout


@dataclass
class Job:
    """A job that failed, or was cancelled after it started (``cancelled_in``: the step it was in)."""

    id: int
    name: str
    cancelled_in: str = ""


def bad_jobs(jobs: list[dict]) -> list[Job]:
    """The failed jobs, and the cancelled ones that had started, of the API's ``jobs``."""
    out = []
    for job in jobs:
        steps = job.get("steps") or []
        if job["conclusion"] in FAILED:
            out.append(Job(job["id"], job["name"]))
        elif job["conclusion"] == "cancelled" and steps:
            step = next((s["name"] for s in steps if s.get("conclusion") == "cancelled"), steps[-1]["name"])
            out.append(Job(job["id"], job["name"], step))
    return out


def job_findings(job: Job, log: str) -> list[Finding]:
    """:func:`findings`, and for a cancelled job the step it was in beside what its log shows."""
    found = findings(job.name, log)
    if job.cancelled_in:
        found = [f for f in found if f.kind != "error"]
        found.append(Finding(job.name, "cancelled", job.cancelled_in, "",
                             ["The job was cancelled in this step: past its time limit, or by a person."]))
    return found


def failed_jobs(repo: str, run_id: str) -> list[Job]:
    out = _gh("api", "--paginate", f"repos/{repo}/actions/runs/{run_id}/jobs?per_page=100",
              "--jq", ".jobs[] | {id, name, conclusion, steps: [.steps[]? | {name, conclusion}]} | @json")
    return bad_jobs([json.loads(l) for l in out.splitlines() if l.strip()])


def job_log(repo: str, job_id: int) -> str:
    """The end of one job's log.  A newer gh refuses to hand over a log's escape sequences (its
    colours) without the flag, an older one does not know the flag; clean() drops them."""
    command = ["gh", "api", f"repos/{repo}/actions/jobs/{job_id}/logs"]
    done = subprocess.run([*command, "--allow-escape-sequences"], capture_output=True, check=False)
    if done.returncode and b"unknown flag" in done.stderr:
        done = subprocess.run(command, capture_output=True, check=False)
    if done.returncode:
        return f"##[error]the job's log could not be read: {done.stderr.decode(errors='replace').strip()}"
    return done.stdout[-MAX_LOG_BYTES:].decode(errors="replace")


def open_issues(repo: str) -> list[dict]:
    out = _gh("issue", "list", "-R", repo, "--state", "open", "--search", "Nightly in:title",
              "--limit", "200", "--json", "number,title,body,comments")
    return [i for i in json.loads(out) if i["title"].startswith("Nightly ")]


def post(repo: str, action: Action) -> None:
    if action.issue is None:
        _gh("issue", "create", "-R", repo, "--title", action.title, "--body-file", "-", stdin=action.body)
    else:
        _gh("issue", "comment", str(action.issue), "-R", repo, "--body-file", "-", stdin=action.body)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--repo", required=True)
    ap.add_argument("--run-id", required=True)
    ap.add_argument("--workflow", required=True)
    ap.add_argument("--sha", required=True)
    ap.add_argument("--needs", help="the calling job's needs as JSON; without it, the run's jobs decide")
    ap.add_argument("--server", default="https://github.com")
    ap.add_argument("--dry-run", action="store_true", help="read only: print what would be posted")
    args = ap.parse_args(argv)
    run_url = f"{args.server}/{args.repo}/actions/runs/{args.run_id}"
    jobs = failed_jobs(args.repo, args.run_id)
    state = outcome(json.loads(args.needs)) if args.needs else ("failed" if jobs else "passed")
    if state == "neither" and jobs:
        state = "failed"  # a job was cancelled after it started
    if state == "neither":
        print("The run neither passed nor failed (a job no runner took): nothing to post.")
        return 0
    issues = open_issues(args.repo)
    if state == "passed":
        actions = plan_pass(args.workflow, args.sha, run_url, issues)
    else:
        found = [f for job in jobs for f in job_findings(job, job_log(args.repo, job.id))]
        if not found:  # a failed need the jobs list does not show
            found = [Finding("(unknown)", "error", "", "a needed job failed; its log was not found", [], True)]
        actions = plan_failure(args.workflow, args.sha, run_url, found, issues)
    if not actions:
        print("Nothing to post.")
    for action in actions:
        where = "new issue" if action.issue is None else f"comment on #{action.issue}"
        if args.dry_run:
            print(f"=== would post: {where}: {action.title}\n{action.body}\n")
        else:
            post(args.repo, action)
            print(f"posted: {where}: {action.title}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
