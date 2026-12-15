"""The machine's font folders as the Rust core gives them to Python (ooxml-fonts' ``machine``):
an application's own folders (``font_dirs``, else ``OOXML_FONT_DIRS``) and the folders Word's
layout searches, ending with them. Made-up folder trees in temporary folders; the machine's own
folders come first and are not asserted (they differ from machine to machine)."""
from __future__ import annotations

import os
from pathlib import Path

import ooxml_core
import pytest


@pytest.fixture(autouse=True)
def _fresh(monkeypatch):
    monkeypatch.delenv(ooxml_core.FONT_DIRS_ENV, raising=False)
    ooxml_core.refresh_font_dirs()
    yield
    ooxml_core.refresh_font_dirs()


@pytest.fixture
def tree(tmp_path) -> Path:
    root = tmp_path / "app-fonts"
    for path in ("a", "a/deep", "b"):
        (root / path).mkdir(parents=True)
    return root


def _bump(folder: Path) -> None:
    """Move a folder's time on by a second (what adding a file to it does), so the test does
    not depend on the file system's time resolution."""
    stamp = os.stat(folder).st_mtime_ns + 1_000_000_000
    os.utime(folder, ns=(stamp, stamp))


def test_the_environment_variable_is_a_path_list(monkeypatch, tmp_path):
    assert ooxml_core.FONT_DIRS_ENV == "OOXML_FONT_DIRS"
    first, second = tmp_path / "a", tmp_path / "b"
    monkeypatch.setenv("OOXML_FONT_DIRS", os.pathsep.join([str(first), "", f" {second} "]))
    assert ooxml_core.user_font_dirs() == [str(first), str(second)]
    monkeypatch.delenv("OOXML_FONT_DIRS")
    assert ooxml_core.user_font_dirs() == []


def test_an_explicit_argument_wins_even_empty(monkeypatch, tmp_path):
    monkeypatch.setenv("OOXML_FONT_DIRS", str(tmp_path / "env"))
    assert ooxml_core.user_font_dirs([tmp_path / "given"]) == [str(tmp_path / "given")]
    assert ooxml_core.user_font_dirs(str(tmp_path / "one")) == [str(tmp_path / "one")]
    assert ooxml_core.user_font_dirs(tmp_path / "path") == [str(tmp_path / "path")]
    assert ooxml_core.user_font_dirs([]) == []


def test_words_folders_end_with_the_applications_and_the_folders_under_them(tree):
    own = ooxml_core.word_font_folders([str(tree), str(tree.parent / "absent")])
    assert own[-4:] == [("folder", str(tree)), ("folder", str(tree / "a")), ("folder", str(tree / "a" / "deep")),
                        ("folder", str(tree / "b"))]
    machine = ooxml_core.word_font_folders([])
    assert own[:-4] == machine
    assert all(location in ("folder", "bundle") for location, _ in machine)


def test_a_new_folder_at_any_depth_is_seen_by_the_next_lookup(tree):
    def walked():
        return [path for _, path in ooxml_core.word_font_folders([str(tree)]) if path.startswith(str(tree))]

    assert len(walked()) == 4
    (tree / "a" / "deep" / "new").mkdir()
    _bump(tree / "a" / "deep")
    assert str(tree / "a" / "deep" / "new") in walked()
    ooxml_core.refresh_font_dirs()
    assert len(walked()) == 5
