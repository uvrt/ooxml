from __future__ import annotations

import zipfile
from pathlib import Path

import pytest

#: The workbooks xlsx-agent 0.1's own tests opened, as the frozen reference keeps them.
INPUTS = Path(__file__).resolve().parents[3] / "crates" / "ooxml-oracle" / "frozen" / "xlsx-agent" / "streams" / "inputs"


def _a_workbook(path: Path) -> bool:
    """Whether ``path`` is a workbook package (the inputs hold the files 0.1 refused too)."""
    if not zipfile.is_zipfile(path):
        return False
    with zipfile.ZipFile(path) as archive:
        return "xl/workbook.xml" in archive.namelist()


def workbook_paths() -> list[Path]:
    """Every workbook of the frozen streams' inputs (.xlsx, .xlsm, .xltx)."""
    return sorted(p for p in INPUTS.iterdir() if p.suffix in (".xlsx", ".xlsm", ".xltx") and _a_workbook(p))


@pytest.fixture(params=workbook_paths(), ids=lambda path: path.stem[:12])
def xlsx_path(request) -> Path:
    """Every workbook in turn -- the corpus a test must hold for, not just one happy workbook."""
    return request.param
