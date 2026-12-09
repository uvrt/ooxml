"""An application's own font folders: given explicitly, or in ``OOXML_FONT_DIRS``.

The precedence both renderers follow: an explicit ``font_dirs`` (even an empty one), else
the environment variable, else nothing -- and whichever applies is searched before the
operating system's folders, added to them, never in their place.
"""

from __future__ import annotations

import os

from ooxml_common.fonts import office


def test_the_environment_variable_is_a_path_list(monkeypatch, tmp_path):
    first, second = tmp_path / "a", tmp_path / "b"
    monkeypatch.setenv(office.FONT_DIRS_ENV, os.pathsep.join([str(first), "", f" {second} "]))
    assert office.FONT_DIRS_ENV == "OOXML_FONT_DIRS"
    assert office.env_font_dirs() == (first, second)
    assert office.user_font_dirs() == (first, second)
    monkeypatch.delenv(office.FONT_DIRS_ENV)
    assert office.env_font_dirs() == ()
    assert office.env_font_dirs({office.FONT_DIRS_ENV: str(first)}) == (first,)


def test_an_explicit_argument_wins_over_the_environment(monkeypatch, tmp_path):
    monkeypatch.setenv(office.FONT_DIRS_ENV, str(tmp_path / "env"))
    assert office.user_font_dirs([tmp_path / "given"]) == (tmp_path / "given",)
    assert office.user_font_dirs(str(tmp_path / "one")) == (tmp_path / "one",)
    # An empty sequence is "none", not "read the environment".
    assert office.user_font_dirs([]) == ()


def test_subfolders_are_read_as_a_rasteriser_reads_them(tmp_path):
    (tmp_path / "fonts" / "licensed" / "deep").mkdir(parents=True)
    found = office.with_subfolders([tmp_path / "fonts", tmp_path / "absent", tmp_path / "fonts"])
    assert found == (tmp_path / "fonts", tmp_path / "fonts" / "licensed",
                     tmp_path / "fonts" / "licensed" / "deep")
