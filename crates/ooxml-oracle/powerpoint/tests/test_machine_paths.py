"""Every Office oracle's detail is kept without the machine it ran on (``../shared/machine_paths.py``,
applied as each ``Outcome`` is made): a probe's record cannot hold a raw path or account name."""

from __future__ import annotations

import importlib.util
import sys
from pathlib import Path

import pytest

ORACLES = Path(__file__).resolve().parents[2]


def _load(office: str):
    """``<office>/oracle.py`` under a name of its own (several are loaded in one run)."""
    spec = importlib.util.spec_from_file_location(f"{office}_oracle_paths", ORACLES / office / "oracle.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


@pytest.mark.parametrize("office", ["powerpoint", "word", "excel"])
def test_an_outcomes_detail_keeps_no_machine_paths(office):
    oracle = _load(office)
    root = oracle.machine_paths.REPO_ROOT
    raw = (f"{root}/crates/ooxml-oracle/{office}/scripts/x.applescript:5:9: execution error: "
           f"no file matched {Path.home()}/oracle-in.pptx")
    made = oracle.Outcome("error", raw) if office == "excel" else oracle.Outcome(False, "error", None, raw)
    assert made.detail == (f"crates/ooxml-oracle/{office}/scripts/x.applescript:5:9: execution error: "
                           "no file matched ~/oracle-in.pptx")
    assert str(Path.home()) not in made.detail


def test_a_detail_without_paths_is_kept_as_it_is():
    machine_paths = _load("word").machine_paths
    assert machine_paths.cleaned("Word did not answer (-1712)") == "Word did not answer (-1712)"
    assert machine_paths.cleaned(None) == ""
