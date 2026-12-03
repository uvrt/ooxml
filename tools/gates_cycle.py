"""``tools/gates.py cycle``: record, bless and confirm the goldens in one command.

Without it a change that moves some answers takes three steps: dispatch a recording gate
(``record=true``) on the branch's full sha, bless its records (``tools/gates.py bless``), and
dispatch a confirming gate on the commit of the bless.  ``cycle --source "<reason>"``:

1. refuses a checkout with uncommitted changes, or a branch that is not exactly its remote
   branch (behind it: merge first; ahead of it: push first -- the gate runs a pushed sha);
2. dispatches the recording gate on HEAD's full sha and waits for it (``--timeout``);
3. a recording that passed changed nothing: the cycle confirms on that same full sha only the
   gates the recording did not run (below);
4. otherwise it downloads the records and blesses the cases whose answers changed (a gate on
   goldens records only those), with ``--source`` as the source of every answer whose record
   has none, commits the bless (the goldens and the case lists, with ``--trailer`` lines) and
   pushes it;
5. dispatches the confirming gate on the new full sha -- all of ``--gates`` -- and waits for it
   (``--timeout``).

A recording that passed is the gates it ran (RECORDING) on its sha: a recording run differs
from a confirming one only in writing and uploading records.  On goldens (golden_gate.py) a
case is recorded only where it differs, a difference fails its shard (``tools/gates.py diff``),
and the judging, the known differences, the plan's modes, fixtures and shards, the summary and
the reference cache take no account of ``record``.  So a recording that passed has nothing to
bless, and running fixtures, corpus and reads again on that sha would repeat it; the confirming
run there is the rest of ``--gates`` (by default seeds, bench and frozen), and none at all when
the recording ran every gate asked.  This is decided from the run's conclusion: no artifact is
downloaded (GitHub's artifact egress has a limit).  Records are downloaded only from a
recording that failed, the one that may have something to bless; a download that fails stops
the cycle with a message.

The cycle ends with the evidence, on one full sha: the recording run (``no differences``, or
the commit its bless made) and the confirming run with the gates it ran and its result, which is
the exit code.  The cycle never exits 0 without a passing gate: a recording that failed and
whose bless changed no file fails it.

A dispatched run is found by its title (gates.yml's run-name: the full sha, and ``record`` for a
recording) among the workflow's runs created since the dispatch -- not among those filtered by
event, which GitHub lists many minutes late -- waiting up to FIND_FOR for it to be listed.
``--resume RUN`` takes up a run already dispatched on HEAD's full sha instead of dispatching one:
a recording run goes on as from step 3, a confirming run is waited for and reported.  So a cycle
that stopped (a run listed too late, a wait that timed out) is resumed rather than dispatched
again, and leaves no run behind.  The gates, modes, fixtures and tools are the dispatch's
(gates.yml); the recording runs the gates that record (RECORDING), the confirming gate after a
bless all of ``--gates`` (by default FULL: every gate gates.yml runs by default, seeds, bench
and frozen included -- a full gate is every mode).  Each progress line is flushed as it is
printed, so a redirected log shows the run ids while the runs go.

Each run is dispatched from the branch's own gates.yml (``gh workflow run --ref <branch>``), not
from main's: a branch that changes gates.yml or a job in it (the frozen job, say) is gated by the
workflow it will merge.  The refusal above makes the branch's remote head the sha the run
checks out (the recording's; the bless's for the confirming run, pushed just before), so the
workflow and the code under test are the same commit's.

Standard library only; ``gh`` and ``git`` do the work.
"""

from __future__ import annotations

import datetime as dt
import json
import subprocess
import tempfile
import time
from collections.abc import Callable
from pathlib import Path

import gates_goldens

ROOT = Path(__file__).resolve().parents[1]
REPO = "uvrt/ooxml"
WORKFLOW = "gates.yml"
#: The gates whose differential jobs record answers for goldens.
RECORDING = ("fixtures", "corpus", "reads")
#: Every gate gates.yml runs by default (its ``gates`` input's default): the confirming gate's
#: default, so the cycle ends on the full gate (test_gates_cycle.py keeps the two the same).
FULL = ("fixtures", "corpus", "reads", "seeds", "bench", "frozen")
#: What a bless writes: the goldens, their pending answers, and the case lists and inputs.
BLESSED = ("crates/ooxml-oracle/goldens", "crates/ooxml-oracle/cases")
#: How long a dispatched run may take to be listed, seconds.
FIND_FOR = 900
#: A recording run that ended so has no records to trust.
UNFINISHED = ("cancelled", "timed_out", "startup_failure", "stale")

Run = Callable[[list[str]], str]


def say(line: str) -> None:
    """Prints a progress line now, also when the output is redirected (a log shows the run ids
    while the cycle waits)."""
    print(line, flush=True)


def shell(command: list[str]) -> str:
    """Runs ``command`` in the repository; its output, or CalledProcessError."""
    return subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True).stdout


def refusal(run: Run) -> str | None:
    """Why the checkout cannot be cycled, or None: uncommitted changes, no remote branch, or a
    branch behind or ahead of it (after fetching it)."""
    if run(["git", "status", "--porcelain"]).strip():
        return "the checkout has uncommitted changes: commit them (the gate runs a pushed commit)"
    branch = run(["git", "rev-parse", "--abbrev-ref", "HEAD"]).strip()
    if branch == "HEAD":
        return "HEAD is detached: check out the branch to cycle"
    try:
        upstream = run(["git", "rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]).strip()
    except subprocess.CalledProcessError:
        return f"{branch} has no remote branch: push it first"
    remote, _, name = upstream.partition("/")
    run(["git", "fetch", "--quiet", remote, name])
    behind = int(run(["git", "rev-list", "--count", "HEAD..@{u}"]).strip())
    ahead = int(run(["git", "rev-list", "--count", "@{u}..HEAD"]).strip())
    if behind:
        return f"{branch} is {behind} commit(s) behind {upstream}: merge it first"
    if ahead:
        return f"{branch} is {ahead} commit(s) ahead of {upstream}: push first (the gate runs a pushed commit)"
    return None


def remote_branch(run: Run) -> str:
    """The name of HEAD's remote branch (``lane-x`` for ``origin/lane-x``): the ref whose
    gates.yml each run is dispatched from."""
    upstream = run(["git", "rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]).strip()
    return upstream.partition("/")[2]


def title_matches(title: str, sha: str, record: bool) -> bool:
    """Whether a gates run's title (gates.yml's run-name) is of a dispatch on ``sha``, a
    recording one where ``record``."""
    return title.startswith(f"Gates {sha} ") and title.endswith(" record") == record


def found(listed: list[dict], sha: str, record: bool, since: dt.datetime) -> int | None:
    """The id of the run in ``listed`` (``gh run list``'s databaseId, displayTitle, createdAt)
    that is a dispatch on the full ``sha`` of the kind ``record``, created at ``since`` or after;
    the newest where several are, None where none is."""
    ids = [(dt.datetime.fromisoformat(item["createdAt"].replace("Z", "+00:00")), int(item["databaseId"]))
           for item in listed if title_matches(item["displayTitle"], sha, record)]
    ids = [(created, run_id) for created, run_id in ids if created >= since]
    return max(ids)[1] if ids else None


def dispatch(run: Run, sha: str, inputs: dict[str, str], *, branch: str = "main",
             sleep: Callable[[float], None] = time.sleep,
             now: Callable[[], dt.datetime] = lambda: dt.datetime.now(dt.timezone.utc),
             find_for: float = FIND_FOR) -> int:
    """Dispatches ``branch``'s gates.yml on ``sha`` with ``inputs`` and returns the run's id
    (:func:`found` among the runs created since, waiting up to ``find_for`` seconds for it to be
    listed).  Where it is not listed by then, TimeoutError says how to take it up once it is."""
    since = now() - dt.timedelta(seconds=30)  # the runner's clock and GitHub's differ a little
    fields = [arg for key, value in {"ref": sha, **inputs}.items() for arg in ("-f", f"{key}={value}")]
    run(["gh", "workflow", "run", WORKFLOW, "--repo", REPO, "--ref", branch, *fields])
    record = inputs.get("record") == "true"
    waited = 0.0
    while True:
        # No --event filter: GitHub lists a run under event=workflow_dispatch many minutes late
        # (2026-12-02: 18 minutes and counting), the plain listing at once; the title (a full
        # sha) is a dispatch's alone, the nightly's names main.
        listed = json.loads(run(["gh", "run", "list", "--repo", REPO, "--workflow", WORKFLOW, "--limit", "100",
                                 "--json", "databaseId,displayTitle,createdAt"]))
        run_id = found(listed, sha, record, since)
        if run_id is not None:
            return run_id
        if waited >= find_for:
            raise TimeoutError(f"no gates run on {sha} was listed within {find_for:.0f} s of the dispatch: once "
                               f"`gh run list --workflow {WORKFLOW}` shows it, take it up with "
                               f"`tools/gates.py cycle --resume <its id>` (do not dispatch again)")
        sleep(15)
        waited += 15


def wait(run: Run, run_id: int, timeout: float, *, sleep: Callable[[float], None] = time.sleep,
         every: float = 30) -> str:
    """The run's conclusion once it completes; TimeoutError after ``timeout`` seconds."""
    waited = 0.0
    while True:
        state = json.loads(run(["gh", "run", "view", str(run_id), "--repo", REPO, "--json", "status,conclusion"]))
        if state["status"] == "completed":
            return state["conclusion"] or ""
        if waited >= timeout:
            raise TimeoutError(f"run {run_id} still {state['status']} after {timeout:.0f} s (it keeps running)")
        sleep(every)
        waited += every


def download_records(run: Run, run_id: int, folder: Path) -> bool:
    """Downloads the run's record artifacts into ``folder``; whether it had any.  A download
    that fails otherwise (GitHub's artifact egress over its limit: HTTP 503) raises
    DownloadFailed."""
    try:
        run(["gh", "run", "download", str(run_id), "--repo", REPO, "--pattern", "record-*", "--dir", str(folder)])
    except subprocess.CalledProcessError as error:
        stderr = error.stderr or ""
        if "no valid artifacts" in stderr or "no artifact" in stderr.lower():
            return False
        raise DownloadFailed(stderr.strip().splitlines()[-1] if stderr.strip() else f"exit {error.returncode}") \
            from error
    return any(folder.rglob(gates_goldens.RECORD))


class DownloadFailed(Exception):
    """``gh run download`` failed (not for want of artifacts): its last error line."""


def commit_bless(run: Run, run_id: int, source: str, trailers: list[str]) -> str | None:
    """Commits what the bless wrote (BLESSED) and pushes it; the new full sha, or None when
    the bless changed no file."""
    run(["git", "add", "--", *BLESSED])
    if not run(["git", "diff", "--cached", "--name-only"]).strip():
        return None
    message = [f"Goldens blessed from gates run {run_id}", "",
               f"Source of the changed answers: {source}",
               f"Recorded by https://github.com/{REPO}/actions/runs/{run_id}"]
    run(["git", "commit", "--quiet", "-m", "\n".join(message), *(arg for t in trailers for arg in ("--trailer", t))])
    run(["git", "push", "--quiet"])
    return run(["git", "rev-parse", "HEAD"]).strip()


def dispatch_and_wait(run: Run, sha: str, inputs: dict[str, str], name: str, timeout: float, print_,
                      sleep: Callable[[float], None], branch: str = "main") -> tuple[int, str]:
    """Dispatches the ``name`` gate on ``sha`` from ``branch``'s gates.yml, waits for it and
    prints each step; its run id and conclusion."""
    print_(f"{name}: dispatching gates {inputs['gates']} on {sha} (gates.yml of {branch})")
    run_id = dispatch(run, sha, inputs, branch=branch, sleep=sleep)
    print_(f"{name}: run {run_id} on {sha} (https://github.com/{REPO}/actions/runs/{run_id})")
    print_(f"{name}: waiting for run {run_id} (timeout {timeout:.0f} s)")
    conclusion = wait(run, run_id, timeout, sleep=sleep)
    print_(f"{name}: run {run_id} ended {conclusion}")
    return run_id, conclusion


def resumed(run: Run, run_id: int, sha: str) -> bool | None:
    """Whether run ``run_id`` is a recording (True) or a confirming (False) gates run on the full
    ``sha``, or None where it is neither."""
    title = json.loads(run(["gh", "run", "view", str(run_id), "--repo", REPO, "--json", "displayTitle"]))["displayTitle"]
    for record in (True, False):
        if title_matches(title, sha, record):
            return record
    return None


def take_up(run: Run, run_id: int, sha: str, name: str, timeout: float, print_,
            sleep: Callable[[float], None]) -> tuple[int, str]:
    """Waits for run ``run_id``, already dispatched, as the ``name`` gate; its id and conclusion."""
    print_(f"{name}: taking up run {run_id} on {sha} (https://github.com/{REPO}/actions/runs/{run_id})")
    conclusion = wait(run, run_id, timeout, sleep=sleep)
    print_(f"{name}: run {run_id} ended {conclusion}")
    return run_id, conclusion


def gates_of(title: str) -> str:
    """The gates of a gates run's title (gates.yml's run-name: ``Gates <ref> [<gates> / ...``)."""
    return title.partition("[")[2].partition(" / ")[0]


def evidence(first: int, sha: str, recorded: str, second: int | None, confirmed_sha: str, gates: list[str],
             confirmed: str, print_) -> int:
    """The cycle's last lines -- the recording run and the confirming run with the gates it ran
    -- and its exit code (the confirming run's result)."""
    print_(f"recording run: {first} ({sha}) {recorded}")
    if second is None:
        print_(f"confirming run: none ({confirmed_sha}): the recording ran every gate asked")
        return 0
    print_(f"confirming run: {second} ({confirmed_sha}) gates {','.join(gates)}: {confirmed}")
    return 0 if confirmed == "success" else 1


def cycle(args, run: Run = shell, print_=say, sleep: Callable[[float], None] = time.sleep,
          default_per_tool: Callable[[str], int] = lambda gate: 0) -> int:
    """The command (module docstring); 0 once the confirming gate passed on the final full sha:
    the rest of the gates after a recording that changed nothing, all of them after a bless."""
    refused = refusal(run)
    if refused:
        print_(f"refused: {refused}")
        return 1
    sha = run(["git", "rev-parse", "HEAD"]).strip()
    branch = remote_branch(run)
    gates = [g.strip() for g in args.gates.split(",") if g.strip()]
    recording = [g for g in gates if g in RECORDING]
    if not recording:
        print_(f"refused: --gates {args.gates} has no gate that records ({', '.join(RECORDING)})")
        return 1
    rest = [g for g in gates if g not in RECORDING]
    common = {"modes": args.modes, "fixtures": args.fixtures, **({"tools": args.tools} if args.tools else {})}

    def confirming(only: list[str]) -> dict[str, str]:
        return {"gates": ",".join(only), "record": "false", **common}

    resume = getattr(args, "resume", None)
    if resume is not None:
        kind = resumed(run, resume, sha)
        if kind is None:
            print_(f"refused: run {resume} is not a gates run on HEAD's full sha {sha}")
            return 1
        if not kind:
            title = json.loads(run(["gh", "run", "view", str(resume), "--repo", REPO, "--json", "displayTitle"]))
            second, confirmed = take_up(run, resume, sha, "confirming", args.timeout, print_, sleep)
            print_(f"confirming run: {second} ({sha}) gates {gates_of(title['displayTitle'])}: {confirmed}")
            return 0 if confirmed == "success" else 1
        first, conclusion = take_up(run, resume, sha, "recording", args.timeout, print_, sleep)
    else:
        first, conclusion = dispatch_and_wait(run, sha, confirming(recording) | {"record": "true"},
                                              "recording", args.timeout, print_, sleep, branch)
    if conclusion in UNFINISHED:
        print_(f"refused: the recording run {first} ended {conclusion}")
        return 1
    if conclusion == "success":
        # it passed: no case differs, so nothing was recorded (module docstring)
        print_(f"the recording run {first} passed: no differences, nothing to bless; confirming "
               f"{','.join(rest) or 'nothing more'} on the same sha")
        if not rest:
            return evidence(first, sha, "no differences", None, sha, [], "success", print_)
        second, confirmed = dispatch_and_wait(run, sha, confirming(rest), "confirming", args.timeout, print_, sleep,
                                              branch)
        return evidence(first, sha, "no differences", second, sha, rest, confirmed, print_)
    with tempfile.TemporaryDirectory() as tmp:
        try:
            had = download_records(run, first, Path(tmp))
        except DownloadFailed as error:
            print_(f"refused: the records of the recording run {first} ({conclusion}) could not be downloaded "
                   f"({error}); once `gh run download {first} --repo {REPO} --pattern 'record-*'` works, take it "
                   f"up with `tools/gates.py cycle --resume {first}`")
            return 1
        if not had:
            print_(f"the recording run {first} ({conclusion}) recorded no changed answer: nothing to bless")
            return 1
        code, lines = gates_goldens.bless(Path(tmp), args.source, f"https://github.com/{REPO}/actions/runs/{first}",
                                          default_per_tool=default_per_tool)
    for line in lines:
        print_(line)
    if code:
        print_("refused: the bless wrote nothing")
        return code
    new = commit_bless(run, first, args.source, args.trailer)
    if new is None:
        # the recording failed and its bless changed nothing: no gate passed on this sha
        print_(f"refused: the recording run {first} ({conclusion}) failed and its bless changed no file: no "
               f"passing gate exists for {sha}")
        return 1
    second, confirmed = dispatch_and_wait(run, new, confirming(gates), "confirming", args.timeout, print_, sleep, branch)
    return evidence(first, sha, f"blessed in {new}", second, new, gates, confirmed, print_)
