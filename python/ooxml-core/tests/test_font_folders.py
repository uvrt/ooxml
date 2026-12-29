"""The machine's font folders as the Rust core gives them to Python (ooxml-fonts' ``machine``):
an application's own folders (``font_dirs``, else ``OOXML_FONT_DIRS``) and the folders Word's
layout searches, starting with them. Made-up folder trees in temporary folders; the machine's own
folders come after and are not asserted (they differ from machine to machine). And what is said of the
application's font files on the ``ooxml_core.fonts`` logger."""
from __future__ import annotations

import logging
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


def test_words_folders_start_with_the_applications_and_the_folders_under_them(tree):
    own = ooxml_core.word_font_folders([str(tree), str(tree.parent / "absent")])
    assert own[:4] == [("application", str(path)) for path in (tree, tree / "a", tree / "a" / "deep", tree / "b")]
    machine = ooxml_core.word_font_folders([])
    assert own[4:] == machine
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


def test_a_file_that_cannot_be_used_is_warned_about_once(tree, caplog):
    (tree / "a" / "damaged.ttf").write_bytes(b"no font")
    folders = [("application", str(tree / "a"))]
    with caplog.at_level(logging.WARNING, logger="ooxml_core.fonts"):
        for _ in range(3):
            ooxml_core.WordFonts(folders)
    said = [record.getMessage() for record in caplog.records]
    assert len(said) == 1 and str(tree / "a" / "damaged.ttf") in said[0]


def test_which_file_a_face_comes_from_is_said_once(tree, caplog):
    bundle = Path(ooxml_core.FONT_BUNDLE)
    (tree / "b" / "OpenSans-Regular.ttf").write_bytes((bundle / "OpenSans-Regular.ttf").read_bytes())
    folders = [("application", str(tree / "b"))]
    with caplog.at_level(logging.INFO, logger="ooxml_core.fonts"):
        for _ in range(2):
            ooxml_core.WordFonts(folders)
    said = [record.getMessage() for record in caplog.records]
    assert len(said) == 1, said
    assert f"Open Sans: regular from {tree / 'b' / 'OpenSans-Regular.ttf'} (Version 3.003)" in said[0]
    assert "from the font package: bold, bold italic, italic" in said[0]
