from pathlib import Path

import pytest

FIXTURE_DIR = Path(__file__).parent / "fixtures"


def fixture_paths() -> list[Path]:
    """Every deck of the corpus, the generated trial decks too."""
    return sorted(FIXTURE_DIR.rglob("*.pptx"))


@pytest.fixture(params=fixture_paths(), ids=lambda path: path.stem)
def pptx_path(request) -> Path:
    """Every fixture in turn -- the corpus a test must hold for, not just one happy deck."""
    return request.param
