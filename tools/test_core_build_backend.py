"""Tests of python/ooxml-core/build_backend.py: which systems it stops on, and before which hooks.
maturin is a stand-in.  Standard library only; ci.yml's plan job runs them."""

from __future__ import annotations

import importlib.util
import re
import sys
import tomllib
import types
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
CORE = ROOT / "python" / "ooxml-core"
WHEEL_HOOKS = ("get_requires_for_build_wheel", "prepare_metadata_for_build_wheel", "build_wheel",
               "get_requires_for_build_editable", "prepare_metadata_for_build_editable", "build_editable")
SDIST_HOOKS = ("get_requires_for_build_sdist", "build_sdist")


def _load():
    maturin = types.ModuleType("maturin")
    for hook in WHEEL_HOOKS + SDIST_HOOKS:
        setattr(maturin, hook, lambda *args, _hook=hook, **kwargs: (_hook, args, kwargs))
    spec = importlib.util.spec_from_file_location("ooxml_core_build_backend", CORE / "build_backend.py")
    module = importlib.util.module_from_spec(spec)
    with mock.patch.dict(sys.modules, {"maturin": maturin}):
        spec.loader.exec_module(module)
    return module


class BuildBackendTest(unittest.TestCase):
    def setUp(self) -> None:
        self.backend = _load()

    def call(self, hook: str, libc: tuple[str, str], system: str = "linux"):
        with mock.patch.object(self.backend.platform, "libc_ver", return_value=libc), mock.patch("sys.platform", system):
            return getattr(self.backend, hook)("dir", config_settings=None)

    def test_an_older_glibc_stops_every_hook_that_leads_to_a_wheel(self) -> None:
        for hook in WHEEL_HOOKS:
            for version in ("2.17", "2.27"):
                with self.assertRaises(SystemExit) as stopped:
                    self.call(hook, ("glibc", version))
                self.assertIn(f"needs glibc 2.28 or later, and this system has glibc {version}", stopped.exception.code)

    def test_every_other_system_goes_on_to_maturin(self) -> None:
        for hook in WHEEL_HOOKS:
            for libc, system in ((("glibc", "2.28"), "linux"), (("glibc", "2.43"), "linux"), (("glibc", "3.0"), "linux"),
                                 (("", ""), "linux"), (("glibc", ""), "linux"), (("musl", "1.2"), "linux"),
                                 (("", ""), "darwin"), (("", ""), "win32")):
                self.assertEqual(self.call(hook, libc, system), (hook, ("dir",), {"config_settings": None}))

    def test_an_sdist_is_made_anywhere(self) -> None:
        for hook in SDIST_HOOKS:
            self.assertEqual(self.call(hook, ("glibc", "2.17"))[0], hook)

    def test_the_minimum_is_the_wheels(self) -> None:
        text = (ROOT / ".github" / "workflows" / "rust-wheels.yml").read_text(encoding="utf-8")
        found = re.findall(r"^\s*manylinux: .*?'([^']*_[^']*)'", text, re.M)
        self.assertEqual(found, ["_".join(map(str, self.backend.GLIBC))] * 2)

    def test_the_sdist_carries_and_uses_it(self) -> None:
        project = tomllib.loads((CORE / "pyproject.toml").read_text(encoding="utf-8"))
        self.assertEqual(project["build-system"]["build-backend"], "build_backend")
        self.assertEqual(project["build-system"]["backend-path"], ["."])
        self.assertIn({"path": "build_backend.py", "format": "sdist"}, project["tool"]["maturin"]["include"])


if __name__ == "__main__":
    unittest.main()
