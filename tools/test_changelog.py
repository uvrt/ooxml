"""Tests of tools/changelog.py (changelog fragments) on made-up packages, and of tools/ci.py's
refusal of a direct CHANGELOG.md edit.  Standard library only; ci.yml's plan job runs them
(`python3 -m unittest discover -s tools -p 'test_*.py'`)."""

from __future__ import annotations

import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import changelog  # noqa: E402
import ci  # noqa: E402
import release_notes  # noqa: E402
import release_refusals  # noqa: E402

HEAD = "# Changelog\n\nWhat this package is.\n\n"


def make_package(py: Path, name: str, version: str, changelog_text: str, module_version: str | None = None) -> Path:
    folder = py / name
    (folder / "src" / name.replace("-", "_")).mkdir(parents=True)
    (folder / "pyproject.toml").write_text(f'[project]\nname = "{name}"\nversion = "{version}"\n\n[tool.x]\n'
                                           f'version = "9.9"\n', encoding="utf-8")
    init = folder / "src" / name.replace("-", "_") / "__init__.py"
    init.write_text(f'__version__ = "{module_version or version}"\n', encoding="utf-8")
    (folder / "CHANGELOG.md").write_text(changelog_text, encoding="utf-8")
    return folder


def add(folder: Path, name: str, text: str) -> Path:
    (folder / changelog.CHANGES).mkdir(parents=True, exist_ok=True)
    path = folder / changelog.CHANGES / name
    path.write_text(text, encoding="utf-8")
    return path


class ChangelogTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.py = Path(self.tmp.name)

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_check_the_version_against_the_top_section(self) -> None:
        pkg = make_package(self.py, "pkg", "1.2.0", HEAD + "## Unreleased\n\nold\n\n## 1.2.0 -- unreleased\n\nx\n")
        self.assertEqual(changelog.problems(pkg), [])
        # A raised version needs a fragment that says what changed.
        pkg = make_package(self.py, "raised", "1.3.0", HEAD + "## 1.2.0 -- unreleased\n\nx\n")
        self.assertIn("add a fragment", changelog.problems(pkg)[0])
        add(pkg, "lane-a.added.md", "Something new.\n")
        self.assertEqual(changelog.problems(pkg), [])
        # Older than the changelog, or a module that disagrees.
        pkg = make_package(self.py, "older", "1.1.0", HEAD + "## 1.2.0 -- unreleased\n\nx\n")
        self.assertIn("older than", changelog.problems(pkg)[0])
        pkg = make_package(self.py, "module", "1.2.0", HEAD + "## 1.2.0\n", module_version="1.1.0")
        self.assertIn("__version__", changelog.problems(pkg)[0])

    def test_fragment_names_and_content(self) -> None:
        pkg = make_package(self.py, "pkg", "1.0.0", HEAD + "## 1.0.0\n")
        add(pkg, "Lane.added.md", "x")
        add(pkg, "lane.improved.md", "x")
        add(pkg, "lane-b.fixed.md", "  \n")
        add(pkg, "lane-c.removed.md", "Gone.\n\nInstead: `other`.")
        add(pkg, "lane-d.removed.md", "Gone, nothing said.")
        found, wrong = changelog.fragments(pkg)
        self.assertEqual([f.path.name for f in found], ["lane-c.removed.md"])
        self.assertEqual(len(wrong), 4)
        self.assertTrue(any("lane-d.removed.md" in w and "Instead:" in w for w in wrong), wrong)
        self.assertEqual(len(changelog.problems(pkg)), 4)

    def test_release_into_a_new_section(self) -> None:
        pkg = make_package(self.py, "pkg", "1.3.0", HEAD + "## 1.2.0 -- unreleased\n\nOld text.\n")
        add(pkg, "zeta.fixed.md", "Fixed z.\n")
        add(pkg, "beta.added.md", "- Added b,\n  two lines.\n")
        add(pkg, "alpha.added.md", "Added a.\n")
        other = make_package(self.py, "other", "2.0.0", HEAD + "## 2.0.0\n")
        done = changelog.release("v2026.11.22", changelog.packages(self.py), {"pkg": "1.2.0"}, locks=[])
        self.assertEqual(len(done), 3)
        self.assertEqual(changelog.pending([pkg, other]), [])
        self.assertEqual((pkg / "CHANGELOG.md").read_text(encoding="utf-8"), HEAD + (
            "## 1.3.0 -- v2026.11.22\n\n### Added\n\nAdded a.\n\n- Added b,\n  two lines.\n\n"
            "### Fixed\n\nFixed z.\n\n## 1.2.0 -- unreleased\n\nOld text.\n"))
        self.assertEqual((other / "CHANGELOG.md").read_text(encoding="utf-8"), HEAD + "## 2.0.0\n")
        self.assertEqual(changelog.problems(pkg), [])

    def test_release_into_the_versions_own_section(self) -> None:
        text = HEAD + "## 1.2.0 -- unreleased\n\nEarlier text.\n\n\n## 1.1.0 -- unreleased\n\nOlder.\n"
        pkg = make_package(self.py, "pkg", "1.2.0", text)
        add(pkg, "lane.changed.md", "Changed c.\n")
        # 1.2.0 was raised by hand past 1.1.0's next version (1.1.1), so it is kept.
        changelog.release("v2026.11.22", [pkg], {"pkg": "1.1.0"}, locks=[])
        self.assertEqual((pkg / "CHANGELOG.md").read_text(encoding="utf-8"), HEAD + (
            "## 1.2.0 -- unreleased\n\nEarlier text.\n\n### Changed\n\nChanged c.\n\n\n"
            "## 1.1.0 -- unreleased\n\nOlder.\n"))
        # At the end of the file too.
        pkg = make_package(self.py, "last", "1.0.0", HEAD + "## 1.0.0\n\nText.\n")
        add(pkg, "lane.removed.md", "Removed r. Instead: s.")
        changelog.release("v2026.11.22", [pkg], {"last": "0.9.0"}, locks=[])
        self.assertEqual((pkg / "CHANGELOG.md").read_text(encoding="utf-8"),
                         HEAD + "## 1.0.0\n\nText.\n\n### Removed\n\nRemoved r. Instead: s.\n")

    def test_a_wrong_fragment_writes_nothing(self) -> None:
        good = make_package(self.py, "good", "1.0.0", HEAD + "## 1.0.0\n")
        add(good, "lane.added.md", "Added.\n")
        bad = make_package(self.py, "bad", "1.0.0", HEAD + "## 1.0.0\n")
        add(bad, "lane.misc.md", "x")
        with self.assertRaises(ValueError):
            changelog.release("v2026.11.22", changelog.packages(self.py), locks=[])
        self.assertEqual((good / "CHANGELOG.md").read_text(encoding="utf-8"), HEAD + "## 1.0.0\n")
        self.assertTrue((good / changelog.CHANGES / "lane.added.md").exists())

    def test_a_new_package_is_first_released_at_its_version(self) -> None:
        # A new package: no CHANGELOG.md (its pull request may not write one), a fragment.
        new = make_package(self.py, "new", "0.1.0", "")
        (new / "CHANGELOG.md").unlink()
        (new / changelog.CHANGES).mkdir()
        self.assertEqual(changelog.packages(self.py), [new])
        self.assertEqual(changelog.problems(new), ["CHANGELOG.md has no version section and changes/ no fragment "
                                                   "for 0.1.0"])
        add(new, "lane.added.md", "The first version.\n")
        self.assertEqual(changelog.problems(new), [])
        # Not raised to 0.1.1: the first release keeps pyproject.toml's version (no base at the tag).
        self.assertEqual(changelog.release_versions([new], {}), {new: ("0.1.0", "0.1.0")})
        changelog.release("v2026.12.08", [new], {}, locks=[])
        self.assertEqual((new / "CHANGELOG.md").read_text(encoding="utf-8"),
                         "# Changelog\n\n## 0.1.0 -- v2026.12.08\n\n### Added\n\nThe first version.\n")
        self.assertFalse((new / changelog.CHANGES / "lane.added.md").exists())
        # From then on, an ordinary package.
        add(new, "lane-2.fixed.md", "Fixed.\n")
        self.assertEqual(changelog.release_versions([new], {"new": "0.1.0"}), {new: ("0.1.0", "0.1.1")})

    def test_a_retired_package_is_released_with_nothing_to_write_or_build(self) -> None:
        # A retired package: its files deleted, only changes/ kept, holding what replaces it.
        gone = self.py / "gone"
        add(gone, "lane.removed.md", "gone is deleted.\n\nInstead: `other`.\n")
        other = make_package(self.py, "other", "1.0.0", HEAD + "## 1.0.0\n")
        add(other, "lane.fixed.md", "Fixed.\n")
        self.assertTrue(changelog.retired(gone))
        self.assertFalse(changelog.retired(other))
        self.assertEqual(changelog.packages(self.py), [gone, other])
        self.assertEqual(changelog.problems(gone), [])
        self.assertEqual(changelog.project_name(gone), "gone")
        self.assertIsNone(changelog.project_version(gone))
        # No version to set: only the package that ships is raised.
        self.assertEqual(changelog.release_versions([gone, other], {}), {other: ("1.0.0", "1.0.1")})
        # Only removed fragments, each saying what to use instead.
        wrong = add(gone, "lane-2.fixed.md", "Fixed.\n")
        self.assertIn("lane-2.fixed.md: a retired package's fragments are removed ones", changelog.problems(gone)[0])
        with self.assertRaises(ValueError):
            changelog.release("v2026.12.09", changelog.packages(self.py), {}, locks=[])
        self.assertTrue((gone / changelog.CHANGES / "lane.removed.md").exists())
        wrong.unlink()
        # The release writes no CHANGELOG.md for it and deletes its fragment, and with it the folder.
        done = changelog.release("v2026.12.09", changelog.packages(self.py), {"other": "1.0.0"}, locks=[],
                                 changed=["python/gone/src/gone/x.py"])
        self.assertIn(gone / changelog.CHANGES / "lane.removed.md", done)
        self.assertFalse(gone.exists())
        self.assertEqual(changelog.packages(self.py), [other])
        self.assertIn("## 1.0.1 -- v2026.12.09", (other / "CHANGELOG.md").read_text(encoding="utf-8"))
        # A retired package holds no marker: nothing would release it.
        add(gone, "lane.none.md", "x\n")
        self.assertEqual(changelog.problems(gone), ["changes/lane.none.md: a retired package's fragments are "
                                                    "removed ones (<topic>.removed.md)"])

    def test_next_version(self) -> None:
        self.assertEqual(changelog.next_version("0.1.140", {"fixed", "added", "changed"}), "0.1.141")
        self.assertEqual(changelog.next_version("0.1.140", {"fixed", "removed"}), "0.2.0")
        self.assertEqual(changelog.next_version("1.4.2", {"removed"}), "2.0.0")
        self.assertEqual(changelog.next_version("1.4.2", {"added"}), "1.4.3")
        self.assertEqual(changelog.next_version("0.3", {"fixed"}), "0.3.1")

    def test_a_pull_request_needs_no_raised_version(self) -> None:
        pkg = make_package(self.py, "pkg", "0.4.0", HEAD + "## 0.4.0 -- v2026.11.22\n\nx\n")
        add(pkg, "lane-a.fixed.md", "Fixed.\n")
        self.assertEqual(changelog.problems(pkg), [])

    def test_release_sets_versions_and_floors(self) -> None:
        low = make_package(self.py, "low", "0.4.0", HEAD + "## 0.4.0\n")
        add(low, "a.removed.md", "Gone. Instead: x.\n")
        mid = make_package(self.py, "mid", "1.0.0", HEAD + "## 1.0.0\n")
        add(mid, "b.fixed.md", "Fixed.\n")
        (mid / "pyproject.toml").write_text(
            '[project]\nname = "mid"\nversion = "1.0.0"\ndependencies = ["low>=0.3.0", "lowly>=0.1", "x>=1"]\n'
            '[project.optional-dependencies]\npng = ["low[png]>=0.3.5"]\ndev = ["low"]\n', encoding="utf-8")
        same = make_package(self.py, "same", "2.0.0", HEAD + "## 2.0.0\n")
        (same / "pyproject.toml").write_text('[project]\nname = "same"\nversion = "2.0.0"\n'
                                             'dependencies = ["low>=0.3.0"]\n', encoding="utf-8")
        changelog.release("v2026.11.24", changelog.packages(self.py), locks=[])
        self.assertEqual(changelog.project_version(low), "0.5.0")
        self.assertIn('__version__ = "0.5.0"', (low / "src/low/__init__.py").read_text(encoding="utf-8"))
        self.assertIn('version = "9.9"', (low / "pyproject.toml").read_text(encoding="utf-8"))
        self.assertTrue((low / "CHANGELOG.md").read_text(encoding="utf-8").startswith(HEAD + "## 0.5.0 -- v2026.11.24"))
        text = (mid / "pyproject.toml").read_text(encoding="utf-8")
        self.assertIn('version = "1.0.1"', text)
        self.assertIn('["low>=0.5.0", "lowly>=0.1", "x>=1"]', text)
        self.assertIn('["low[png]>=0.5.0"]', text)
        self.assertIn('["low"]', text)
        # A package with nothing to release keeps its version and its floors.
        self.assertIn('["low>=0.3.0"]', (same / "pyproject.toml").read_text(encoding="utf-8"))
        self.assertEqual(changelog.project_version(same), "2.0.0")
        for folder in (low, mid, same):
            self.assertEqual(changelog.problems(folder), [], folder.name)

    def test_an_exact_pin_follows_its_package_and_its_pinned_file(self) -> None:
        fonts = make_package(self.py, "fonts", "0.1.0", HEAD + "## 0.1.0\n")
        add(fonts, "a.added.md", "New faces.\n")
        core = make_package(self.py, "core", "1.0.0", HEAD + "## 1.0.0\n")
        (core / "pyproject.toml").write_text('[project]\nname = "core"\nversion = "1.0.0"\n'
                                             'dependencies = ["fonts==0.1.0"]\n', encoding="utf-8")
        pin = self.py / "bundle-pin.tsv"
        pin.write_text("# made up\nversion\t0.1.0\nA-Regular.ttf\t1\t" + "0" * 64 + "\n", encoding="utf-8")
        # the pinned package alone: refused, nothing written
        with self.assertRaisesRegex(ValueError, "core pins fonts==0.1.0, which this release raises to 0.1.1"):
            changelog.release("v1", changelog.packages(self.py), locks=[], pinned_files={"fonts": [pin]})
        self.assertEqual(changelog.project_version(fonts), "0.1.0")
        self.assertIn("version\t0.1.0\n", pin.read_text(encoding="utf-8"))
        # with its pinner: the pin and the pinned file follow
        add(core, "b.changed.md", "Pinned to the new fonts.\n")
        changelog.release("v1", changelog.packages(self.py), locks=[], pinned_files={"fonts": [pin]})
        self.assertIn('["fonts==0.1.1"]', (core / "pyproject.toml").read_text(encoding="utf-8"))
        self.assertIn("version\t0.1.1\nA-Regular.ttf", pin.read_text(encoding="utf-8"))
        self.assertEqual(changelog.exact_pins(core), {"fonts": "0.1.1"})

    def test_release_versions_from_the_last_release(self) -> None:
        pkg = make_package(self.py, "pkg", "0.1.25", HEAD + "## 0.1.24\n")
        add(pkg, "a.fixed.md", "Fixed.\n")
        # Raised by hand since 0.1.24 (before versions were set at release): kept.
        self.assertEqual(changelog.release_versions([pkg], {"pkg": "0.1.24"}), {pkg: ("0.1.25", "0.1.25")})
        self.assertEqual(changelog.release_versions([pkg]), {pkg: ("0.1.25", "0.1.26")})
        add(pkg, "b.removed.md", "Gone. Instead: c.\n")
        self.assertEqual(changelog.release_versions([pkg], {"pkg": "0.1.24"}), {pkg: ("0.1.25", "0.2.0")})

    def test_a_crates_version_and_its_lock(self) -> None:
        folder = self.py / "core"
        (folder / "crate").mkdir(parents=True)
        (folder / "pyproject.toml").write_text('[project]\nname = "core"\ndynamic = ["version"]\n\n'
                                               '[tool.maturin]\nmanifest-path = "crate/Cargo.toml"\n', encoding="utf-8")
        (folder / "crate" / "Cargo.toml").write_text('[package]\nname = "core-py"\nversion = "0.10.0"\n\n'
                                                     '[dependencies]\nx = { version = "0.10.0" }\n', encoding="utf-8")
        (folder / "CHANGELOG.md").write_text(HEAD + "## 0.10.0\n", encoding="utf-8")
        lock = self.py / "Cargo.lock"
        lock.write_text('[[package]]\nname = "core"\nversion = "0.10.0"\n\n'
                        '[[package]]\nname = "core-py"\nversion = "0.10.0"\n', encoding="utf-8")
        add(folder, "a.added.md", "New.\n")
        changelog.release("v2026.11.24", [folder], locks=[lock])
        self.assertEqual(changelog.project_version(folder), "0.10.1")
        self.assertIn('x = { version = "0.10.0" }', (folder / "crate" / "Cargo.toml").read_text(encoding="utf-8"))
        self.assertEqual(lock.read_text(encoding="utf-8"), '[[package]]\nname = "core"\nversion = "0.10.0"\n\n'
                         '[[package]]\nname = "core-py"\nversion = "0.10.1"\n')

    def test_a_none_marker_raises_no_version_and_is_dropped(self) -> None:
        pkg = make_package(self.py, "pkg", "1.0.0", HEAD + "## 1.0.0 -- v1\n")
        marker = add(pkg, "refactor.none.md", "A refactor: nothing the package does changes.\n")
        self.assertEqual(changelog.problems(pkg), [])
        self.assertEqual(changelog.release_versions([pkg]), {})
        both = make_package(self.py, "both", "1.0.0", HEAD + "## 1.0.0 -- v1\n")
        add(both, "a.none.md", "Tests only.\n")
        add(both, "b.fixed.md", "Fixed.\n")
        done = changelog.release("v2", [pkg, both], locks=[])
        self.assertEqual(len(done), 3)
        self.assertFalse(marker.exists())
        self.assertEqual((pkg / "CHANGELOG.md").read_text(encoding="utf-8"), HEAD + "## 1.0.0 -- v1\n")
        self.assertEqual(changelog.project_version(pkg), "1.0.0")
        self.assertEqual((both / "CHANGELOG.md").read_text(encoding="utf-8"),
                         HEAD + "## 1.0.1 -- v2\n\n### Fixed\n\nFixed.\n\n## 1.0.0 -- v1\n")
        add(pkg, "empty.none.md", "\n")
        self.assertEqual(changelog.problems(pkg), ["changes/empty.none.md is empty"])

    def test_release_refuses_shipped_changes_without_a_fragment(self) -> None:
        make_package(self.py, "quiet", "1.0.0", HEAD + "## 1.0.0 -- v1\n")
        noted = make_package(self.py, "noted", "1.0.0", HEAD + "## 1.0.0 -- v1\n")
        add(noted, "a.fixed.md", "Fixed.\n")
        marked = make_package(self.py, "marked", "1.0.0", HEAD + "## 1.0.0 -- v1\n")
        add(marked, "a.none.md", "Refactor.\n")
        changed = ["python/quiet/src/quiet/x.py", "python/noted/src/noted/x.py", "python/marked/src/marked/x.py"]
        folders = changelog.packages(self.py)
        with self.assertRaisesRegex(ValueError, r"^quiet: shipped files changed"):
            changelog.release("v2", folders, locks=[], changed=changed)
        self.assertTrue((noted / changelog.CHANGES / "a.fixed.md").exists())  # nothing written
        self.assertEqual(changelog.project_version(noted), "1.0.0")
        # Its tests, notes and tools are not shipped.
        changed[0] = "python/quiet/tests/test_x.py"
        self.assertEqual(changelog.unreleased(changed + ["python/quiet/ROADMAP.md", "python/quiet/tools/a.py"],
                                              folders), [])
        changelog.release("v2", folders, locks=[], changed=changed)
        self.assertEqual(changelog.project_version(noted), "1.0.1")

    def test_shipped_files(self) -> None:
        self.assertEqual(changelog.shipped_by("python/docx2svg/src/docx2svg/layout.py"), "docx2svg")
        self.assertEqual(changelog.shipped_by("python/docx-agent/src/docx_agent/tools/SUPPORTED.md"), "docx-agent")
        self.assertEqual(changelog.shipped_by("python/ooxml-fonts/src/ooxml_fonts/files/Lato-Regular.ttf"), "ooxml-fonts")
        for path in ("crates/ooxml-store/src/lib.rs", "Cargo.lock", "crates/ooxml-text/data/x.bin",
                     "python/ooxml-core/pyproject.toml"):
            self.assertEqual(changelog.shipped_by(path), "ooxml-core", path)
        for path in ("python/docx2svg/tests/test_x.py", "python/docx2svg/pyproject.toml",
                     "crates/ooxml-oracle/src/a.rs", "crates/ooxml-store/tests/loom.rs", "crates/ooxml-text/README.md", "tools/gates.py",
                     "python/ooxml-core/changes/a.fixed.md", "python/ooxml-fonts/tests/x.py"):
            self.assertIsNone(changelog.shipped_by(path), path)

    def test_the_repository_agrees(self) -> None:
        for folder in changelog.packages():
            self.assertEqual(changelog.problems(folder), [], folder.name)


class RefusalTest(unittest.TestCase):
    """tools/ci.py plan refuses a pull request's CHANGELOG.md edit, but a release branch's."""

    def test_pull_request(self) -> None:
        refused = ci.changelog_refusal("pull_request", ["python/docx-agent/CHANGELOG.md", "x.py"], "lane-x")
        self.assertIn("python/docx-agent/CHANGELOG.md", refused or "")
        self.assertIsNone(ci.changelog_refusal("pull_request", ["python/docx-agent/CHANGELOG.md"],
                                               "release/v2026.11.22"))
        self.assertIsNone(ci.changelog_refusal("pull_request", ["python/docx-agent/changes/x.fixed.md"], "lane-x"))
        self.assertIsNone(ci.changelog_refusal("push", ["python/docx-agent/CHANGELOG.md"], None))
        # Another file of that name is not a package's changelog.
        self.assertIsNone(ci.changelog_refusal("pull_request", ["crates/x/CHANGELOG.md"], None))

    def test_shipped_code_needs_a_fragment(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for path in ("python/docx2svg/changes/lane.fixed.md", "python/ooxml-core/changes/lane.none.md"):
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text("x\n", encoding="utf-8")
            code = ["python/docx2svg/src/docx2svg/a.py", "crates/ooxml-word-layout/src/b.rs",
                    "python/pptx-agent/src/pptx_agent/c.py", "python/xlsx-agent/tests/test_d.py"]
            self.assertEqual(changelog.missing_fragments(code, root), ["docx2svg", "ooxml-core", "pptx-agent"])
            noted = code + ["python/docx2svg/changes/lane.fixed.md", "python/ooxml-core/changes/lane.none.md",
                            # deleted (not in the tree), and misnamed: neither counts
                            "python/pptx-agent/changes/gone.fixed.md", "python/pptx-agent/changes/x.misc.md"]
            self.assertEqual(changelog.missing_fragments(noted, root), ["pptx-agent"])
        refused = ci.changelog_refusal("pull_request", ["python/xlsx-agent/src/xlsx_agent/x.py"], "lane-x")
        self.assertIn("xlsx-agent: this pull request changes what the package ships", refused or "")
        self.assertIsNone(ci.changelog_refusal("pull_request", ["python/xlsx-agent/src/xlsx_agent/x.py"],
                                               "release/v2026.12.02"))
        self.assertIsNone(ci.changelog_refusal("push", ["python/xlsx-agent/src/xlsx_agent/x.py"], None))
        self.assertIsNone(ci.changelog_refusal("pull_request", ["python/xlsx-agent/tests/test_x.py",
                                                                "crates/ooxml-oracle/src/lib.rs"], "lane-x"))

    def test_retiring_a_package_deletes_its_changelog(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            gone = root / "python" / "gone"
            add(gone, "lane.removed.md", "gone is deleted.\n\nInstead: `other`.\n")
            retiring = ["python/gone/CHANGELOG.md", "python/gone/src/gone/x.py", "python/gone/changes/lane.removed.md"]
            with mock.patch.object(ci, "ROOT", root), mock.patch.object(ci, "PY", root / "python"):
                self.assertEqual(changelog.direct_edits(retiring, root), [])
                self.assertIsNone(ci.changelog_refusal("pull_request", retiring, "lane-x"))
                # Its fragments still say what to use instead.
                add(gone, "lane-2.removed.md", "Also gone.\n")
                refused = ci.changelog_refusal("pull_request", retiring, "lane-x")
                self.assertIn("python/gone (retired): changes/lane-2.removed.md says what is removed", refused or "")

    def test_main_fails_the_plan(self) -> None:
        self.assertEqual(ci.main(["plan", "--event", "pull_request", "--changed", "python/pptx-agent/CHANGELOG.md",
                                  "--head-ref", "lane-x"]), 1)

    def test_fragments_are_notes(self) -> None:
        self.assertEqual(ci.affected(["python/docx-agent/changes/lane.added.md"]), [])
        self.assertEqual(ci.built(["python/docx-agent/changes/lane.added.md"]), ["docx-agent"])
        self.assertFalse(ci.module_input("python/ooxml-core/changes/lane.added.md"))
        self.assertEqual(ci.built(["tools/changelog.py"]), list(ci.PACKAGES))

    def test_release_notes_refuse_waiting_fragments(self) -> None:
        self.assertTrue(release_notes.TAG_PATTERN.fullmatch("v2026.11.22.1"))
        self.assertFalse(release_notes.TAG_PATTERN.fullmatch("check-only"))


class ReleaseNotesTest(unittest.TestCase):
    """tools/release_notes.py's sections above the versions table."""

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.py = Path(self.tmp.name)

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_removed_entries(self) -> None:
        text = HEAD + ("## 0.3.0 -- v2026.11.24\n\n### Changed\n\nC.\n\n### Removed\n\nTool x is gone.\n"
                       "Instead: y.\n\n## 0.2.0 -- v2026.11.23\n\n### Removed\n\nOlder.\n")
        pkg = make_package(self.py, "pkg", "0.3.0", text)
        add(pkg, "w.removed.md", "Waiting z. Instead: q.\n")
        add(pkg, "w.fixed.md", "Fixed.\n")
        self.assertEqual(release_notes.removed_entries("v2026.11.24", [pkg]),
                         [("pkg", "Tool x is gone.\nInstead: y."), ("pkg", "Waiting z. Instead: q.")])
        self.assertEqual(release_notes.removed_entries("v2026.11.25", [pkg]), [("pkg", "Waiting z. Instead: q.")])
        # A new package before its first release: no CHANGELOG.md, only its fragments.
        (pkg / "CHANGELOG.md").unlink()
        self.assertEqual(release_notes.removed_entries("v2026.11.24", [pkg]), [("pkg", "Waiting z. Instead: q.")])

    def test_a_retired_package_s_removal_is_read_from_the_release(self) -> None:
        # The release deleted the fragment (no CHANGELOG.md took it): read as it was before.
        answers = {
            ("log", "--diff-filter=D", "--name-only", "--format=commit %H", "v1..v2", "--",
             "python/*/changes/*.removed.md"): "commit abc\n\npython/gone/changes/lane.removed.md\n"
                                               "python/kept/changes/lane.removed.md\n",
            ("cat-file", "-e", "v2:python/kept/pyproject.toml"): "",
            ("show", "abc^:python/gone/changes/lane.removed.md"): "gone is deleted.\n\nInstead: `other`.\n",
        }
        found = release_notes.retired_removals("v1", "v2", lambda *args: answers.get(args))
        self.assertEqual(found, [("gone", "gone is deleted.\n\nInstead: `other`.")])
        self.assertEqual(release_notes.removed_entries("v2", [], found), found)

    def test_spec_changes(self) -> None:
        def tree(*names: str) -> dict:
            return {n: ("string", False, ()) for n in names}

        before = {"a": tree("x", "y"), "b": tree("x"), "gone": {}}
        after = {"a": tree("x", "z"), "b": tree("x"), "new": tree("p")}
        self.assertEqual(release_notes.spec_changes(before, after), [
            "- `gone`: withdrawn", "- `a`: argument `y` removed", "- `a`: argument `z` added", "- `new`: new tool"])
        self.assertEqual(release_notes.spec_changes(after, after), [])
        # a package the base release had no definitions for: a count, not every tool as new
        self.assertEqual(release_notes.spec_changes({}, after), ["- first snapshot of 3 tools; no comparison"])
        self.assertEqual(release_notes.spec_changes({}, {}), [])

    def test_a_rust_export_is_compared_as_its_kind_is_sent(self) -> None:
        spec = {"name": "describe", "kind_fields": {"max_tokens": ["xlsx"], "clear": ["pptx", "docx"]},
                "schema": {"type": "object", "required": ["doc", "max_tokens"], "properties": {
                    "doc": {"type": "string"}, "max_tokens": {"type": "integer"}, "clear": {"type": "boolean"}}}}
        self.assertEqual(sorted(release_notes.arguments(release_notes.for_kind(spec, "docx"))), ["clear", "doc"])
        self.assertEqual(release_notes.for_kind(spec, "docx")["required"], ["doc"])
        self.assertEqual(sorted(release_notes.arguments(release_notes.for_kind(spec, "xlsx"))), ["doc", "max_tokens"])
        # no kind, or a Claude definition (no kind_fields): as it is
        self.assertIs(release_notes.for_kind(spec, None), spec["schema"])
        claude = {"name": "check", "input_schema": {"type": "object", "properties": {"doc": {"type": "string"}}}}
        self.assertIs(release_notes.for_kind(claude, "pptx"), claude["input_schema"])

    def test_argument_trees(self) -> None:
        old = {"type": "object", "required": ["doc"], "properties": {
            "doc": {"type": "string"},
            "action": {"type": "string", "enum": ["add", "remove", "level"]},
            "style": {"type": "object", "properties": {"font": {"type": "string"}, "size": {"type": "number"}}},
            "rows": {"type": "array", "items": {"type": "object", "properties": {"cells": {"type": "array"}}}},
            "gone": {"type": "object", "properties": {"inner": {"type": "string"}}}}}
        new = {"type": "object", "required": ["doc", "action"], "properties": {
            "doc": {"type": "string"},
            "action": {"type": "string", "enum": ["add", "level", "format"]},
            "style": {"type": "object", "properties": {"font": {"type": "string"}, "size": {"type": "integer"},
                                                       "colour": {"type": "string"}}},
            "rows": {"type": "array", "items": {"type": "object", "properties": {"cells": {"type": "array"},
                                                                                 "height": {"type": "number"}}}},
            "kinds": {"type": "array", "items": {"type": "string", "enum": ["a", "b"]}}}}
        flat = release_notes.arguments(old)
        self.assertEqual(sorted(flat), ["action", "doc", "gone", "gone.inner", "rows", "rows[].cells", "style",
                                        "style.font", "style.size"])
        self.assertEqual(flat["doc"], ("string", True, ()))
        self.assertEqual(release_notes.argument_changes(flat, release_notes.arguments(new)), [
            "argument `gone` removed",  # its inner argument is not listed again
            "argument `kinds` added", "argument `rows[].height` added", "argument `style.colour` added",
            "argument `action` is now required", "argument `action` no longer takes `remove`",
            "argument `action` now takes `format`", "argument `style.size` is now integer (was number)"])

    def test_conditional_tools(self) -> None:
        plain = {"word_drawings": {"image": ("string", False, ())}}
        option = "with an asset catalogue"
        with_after = {"word_drawings": {"image": ("string", False, ()), "asset": ("string", False, ())},
                      "word_find_asset": {"words": ("string", True, ())}}
        lines = release_notes.conditional_lines(plain, option, {}, with_after)
        self.assertEqual(lines, ["- with an asset catalogue:", "  - `word_drawings`: argument `asset` added",
                                 "  - `word_find_asset`: offered only then"])
        self.assertEqual(release_notes.conditional_lines(plain, option, with_after, with_after), [])
        later = {**with_after, "word_find_asset": {"words": ("string", True, ()), "limit": ("integer", False, ())}}
        self.assertEqual(release_notes.conditional_lines(plain, option, with_after, later)[-1],
                         "  - `word_find_asset`: argument `limit` added")
        self.assertEqual(release_notes.conditional_lines(plain, option, {}, {}), [])

    def test_removed_entries_stand_under_their_package(self) -> None:
        pkg = make_package(self.py, "docx-agent", "0.3.0", HEAD)
        add(pkg, "w.removed.md", "- **`x` is internal** (D6). Gone.\n  Instead: `y`.\n")
        with mock.patch.object(changelog, "packages", return_value=[pkg]):
            text = release_notes.changes("v9999.01.01", "HEAD")
        self.assertIn("## Removed, and what to call instead\n\n**docx-agent**\n\n- **`x` is internal** (D6). Gone.\n"
                      "  Instead: `y`.\n\n## Changed and fixed", text)

    def test_refused_forms(self) -> None:
        path = self.py / "known.toml"
        path.write_text('[[not_supported]]\nform = "word_read *"\ncause = "c (deferred, lane Q)"\n\n'
                        '[[not_supported]]\nform = "no layout"\ncause = "c"\n\n'
                        '[[not_supported]]\nform = "a field update that needs the layout"\ncause = "c"\n\n'
                        '[[difference]]\nmode = "m"\n', encoding="utf-8")
        said = {"word_read *": "`word_read` of x", "no layout": "y", "a field update that needs the layout": "y"}
        # the reader's words, not the cause; two forms said alike, said once
        self.assertEqual(release_refusals.said(path, said), ["`word_read` of x", "y"])
        none = {**said, "no layout": None, "a field update that needs the layout": None}
        self.assertEqual(release_refusals.said(path, none), ["`word_read` of x"])  # None: not listed
        path.write_text('[[not_supported]]\nform = "unsaid *"\ncause = "c"\n', encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "unsaid"):
            release_refusals.said(path, said)

    def test_every_refused_form_is_said_for_the_team(self) -> None:
        for package, (path, reader) in release_refusals.READERS.items():
            with self.subTest(package):
                forms = release_refusals.forms(release_notes.ROOT / path)
                self.assertEqual(sorted(reader), sorted(forms),
                                 f"tools/release_refusals.py READERS[{package!r}] names exactly {path}'s "
                                 "[[not_supported]] forms: add or remove an entry with the form")
                for text in release_refusals.listed()[package]:
                    # no internal causes: who ports it, the host, the Python package
                    for word in ("deferred", "lane", "docx-agent", "pptx-agent", "xlsx-agent", "the host",
                                 "objects O", "p4e", "ported"):
                        self.assertNotIn(word, text)
        self.assertTrue(release_refusals.listed()["docx-agent"])

    def test_the_notes_list_each_package_s_refusals(self) -> None:
        listed = {"docx-agent": ["`a` of b"], "pptx-agent": [], "xlsx-agent": ["`c`"]}
        with mock.patch.object(release_refusals, "listed", return_value=listed), \
                mock.patch.object(changelog, "packages", return_value=[]):
            text = release_notes.changes("v9999.01.01", "HEAD")
        self.assertIn("**docx-agent**\n\n- `a` of b.\n\n**pptx-agent**\n\n- none\n\n**xlsx-agent**\n\n- `c`.\n\n"
                      "Other, rarer forms", text)
        self.assertIn("python/xlsx-agent/src/xlsx_agent/tools/SUPPORTED.md", text)

    def test_entries_and_headlines(self) -> None:
        lines = ["- **Bold lead (round 60, R1).** More text", "  continued.", "- `tool` is faster on long",
                 "  documents: the cache. On a report: 68 s -> 21 s.", "", "Lane E1b: `x` `sync` is served by",
                 "the session: rows (`key`, `remove`) kept.", "", "  ", "Phase P2, lane P2e1: a refusal is not a",
                 "fallback.", "- `DocumentFormat.withdrawn` (lane ph1): tools a format no longer serves, each",
                 "  with what to call instead."]
        found = release_notes.entries(lines)
        self.assertEqual(found, [
            "**Bold lead (round 60, R1).** More text continued.",
            "`tool` is faster on long documents: the cache. On a report: 68 s -> 21 s.",
            "Lane E1b: `x` `sync` is served by the session: rows (`key`, `remove`) kept.",
            "Phase P2, lane P2e1: a refusal is not a fallback.",
            "`DocumentFormat.withdrawn` (lane ph1): tools a format no longer serves, each with what to call instead."])
        self.assertEqual([release_notes.headline(entry) for entry in found], [
            "Bold lead.",
            "`tool` is faster on long documents.",
            "`x` `sync` is served by the session.",
            "A refusal is not a fallback.",
            "`DocumentFormat.withdrawn`: tools a format no longer serves, each with what to call instead."])
        # a period or parenthesis inside code is the code's
        self.assertEqual(release_notes.headline("`a.b (c)` grew (see x). Then y."), "`a.b (c)` grew.")

    def test_changed_entries(self) -> None:
        text = HEAD + ("## 0.3.0 -- v2026.11.24\n\n### Added\n\n- New x.\n\n### Changed\n\n"
                       "- **Moved probes** (lane Z). Nothing the package does changes.\n- Faster y.\n\n"
                       "### Fixed\n\n- Fixed z.\n\n### Removed\n\nGone. Instead: q.\n\n"
                       "## 0.2.0 -- v2026.11.23\n\n### Fixed\n\n- Older.\n")
        library = make_package(self.py, "ooxml-common", "0.3.0", HEAD)
        add(library, "a.fixed.md", "- Library fix.\n")
        tools = make_package(self.py, "docx-agent", "0.3.0", text)
        add(tools, "w.changed.md", "- Waiting change.\n")
        add(tools, "w.removed.md", "Waiting z. Instead: q.\n")
        self.assertEqual(release_notes.changed_entries("v2026.11.24", [library, tools]), [
            ("docx-agent", "Fixed z."), ("docx-agent", "New x."), ("docx-agent", "Faster y."),
            ("docx-agent", "Waiting change."), ("docx-agent", "Moved probes."), ("ooxml-common", "Library fix.")])

    def test_preview_versions_are_the_release_s(self) -> None:
        fixed = make_package(self.py, "pkg-a", "0.3.0", HEAD + "## 0.3.0 -- v1\n")
        add(fixed, "x.fixed.md", "Fixed.\n")
        removed = make_package(self.py, "pkg-b", "0.3.0", HEAD + "## 0.3.0 -- v1\n")
        add(removed, "x.removed.md", "Gone. Instead: y.\n")
        make_package(self.py, "pkg-c", "0.3.0", HEAD + "## 0.3.0 -- v1\n")
        with mock.patch.object(changelog, "last_release", return_value=None):  # no release yet: from today's
            raised = release_notes.release_versions(None, changelog.packages(self.py))
        self.assertEqual(raised, {"pkg-a": "0.3.1", "pkg-b": "0.4.0"})
        items = release_notes.versions({"docx-agent": "9.9.9"})
        self.assertEqual(dict(items)["docx-agent"], "9.9.9")
        self.assertEqual({name for name, _ in items}, {name for name, _ in release_notes.versions()})

    def test_a_release_carries_only_the_raised_distributions(self) -> None:
        dist, out = self.py / "dist", self.py / "assets"
        dist.mkdir()
        for name in ("ooxml_common-1.0.0-py3-none-any.whl", "ooxml_common-1.0.0.tar.gz",
                     "ooxml_core-0.2.0-cp311-abi3-manylinux_2_28_x86_64.whl", "ooxml_core-0.2.0.tar.gz",
                     "docx_agent-0.3.0-py3-none-any.whl", "docx_agent-0.3.0.tar.gz", "docx_agent_x-0.3.0.tar.gz"):
            (dist / name).write_text(name, encoding="utf-8")
        items = [("ooxml-common", "1.0.0"), ("ooxml-core", "0.2.0"), ("docx-agent", "0.3.0")]
        linked = release_notes.link_assets(dist, items, {"ooxml-core", "docx-agent"}, out)
        self.assertEqual(sorted(p.name for p in out.iterdir()), sorted(p.name for p in linked))
        self.assertEqual(sorted(p.name for p in linked), [
            "docx_agent-0.3.0-py3-none-any.whl", "docx_agent-0.3.0.tar.gz",
            "ooxml_core-0.2.0-cp311-abi3-manylinux_2_28_x86_64.whl", "ooxml_core-0.2.0.tar.gz"])
        if release_notes._git("rev-parse", "--verify", "--quiet", "refs/tags/v2026.11.27") is not None:
            # (CI's plan job fetches no tags.)  v2026.12.01 raised all but ooxml-common, pptx2svg
            # and the font bundle, which it rebuilt and published again under their old versions.
            self.assertEqual(release_notes.raised("v2026.11.27", "v2026.12.01"), {
                "ooxml-edit", "docx2svg", "docx-agent", "pptx-agent", "xlsx-agent", "ooxml-core"})
        table = release_notes.notes([("ooxml-common", "1.0.0"), ("docx-agent", "0.3.0")], {"docx-agent"})
        self.assertIn("| ooxml-common | 1.0.0 | an earlier release |\n| docx-agent | 0.3.0 | this release |", table)
        self.assertIn("uv pip install --index https://uvrt.github.io/ooxml/simple/ docx-agent==0.3.0", table)
        self.assertNotIn("--find-links", table)
        self.assertIn(f"{release_notes.LAST_FOR_OLDER} is the last release for older systems", table)
        readme = (Path(__file__).resolve().parent.parent / "README.md").read_text(encoding="utf-8")
        self.assertIn(f"{release_notes.LAST_FOR_OLDER} is the last release for Python 3.10", readme)

    def test_the_specs_are_read_at_a_commit(self) -> None:
        specs = release_notes.specs_at("HEAD", release_notes.SPECS["docx-agent"])
        self.assertIn("describe", specs)
        self.assertIn("word_read", specs)
        self.assertIn("doc", specs["word_read"])
        self.assertTrue(any("." in path or "[]" in path for tree in specs.values() for path in tree))
        # a Claude definition's input_schema too
        self.assertIn("doc", release_notes.specs_at("HEAD", release_notes.SPECS["pptx-agent"])["check"])


if __name__ == "__main__":
    unittest.main()
