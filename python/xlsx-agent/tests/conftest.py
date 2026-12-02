"""Test options: ``--run-slow`` also runs the tests marked ``slow`` (as docx-agent's).  The
Excel oracle's tests (marked ``oracle``) are left out unless asked for (``pytest -m
oracle``, pyproject's ``addopts``), and never run under xdist's parallel workers: there is
one Excel (the Excel oracle's driver, crates/ooxml-oracle/excel/oracle.py, which this puts on the
path: the tests ``import oracle``)."""

import os
import sys
from pathlib import Path

import pytest

# 0.117.0 (lane G): every kept serialization of an edited part is compared with the tree
# written out again, at every use (ooxml_edit.opc.OpcPackage.keep_serialized).
os.environ.setdefault("OOXML_EDIT_VERIFY_SERIALIZED", "1")

# docx-agent 0.1.120 (lane J): a Word document's edits beside other edits go on drafts here,
# as before, with the interpreter lock or without (test_derive_sync_draft.py drafts them).
os.environ.setdefault("DOCX_AGENT_DRAFTS", "1")


#: The Excel oracle's driver, beside Word's and PowerPoint's (Phase 4 F0).
sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "crates" / "ooxml-oracle" / "excel"))


def pytest_addoption(parser):
    parser.addoption("--run-slow", action="store_true", default=False,
                     help="also run the tests marked slow (the 200,000-row memory measurement)")


def pytest_collection_modifyitems(config, items):
    if os.environ.get("PYTEST_XDIST_WORKER"):
        serial = pytest.mark.skip(reason="the Excel oracle runs serially: pytest -m oracle, "
                                  "without -n")
        for item in items:
            if item.get_closest_marker("oracle") is not None:
                item.add_marker(serial)
    if config.getoption("--run-slow"):
        return
    later = pytest.mark.skip(reason="slow: run with --run-slow")
    for item in items:
        if item.get_closest_marker("slow") is not None:
            item.add_marker(later)
