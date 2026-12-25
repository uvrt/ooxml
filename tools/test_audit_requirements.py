"""tools/audit_requirements.py: what pip-audit is given."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))


@unittest.skipIf(sys.version_info < (3, 11), "tomllib")
class AuditRequirementsTest(unittest.TestCase):
    def _root(self, folder: str, **projects: str) -> Path:
        for name, text in projects.items():
            path = Path(folder) / name / "pyproject.toml"
            path.parent.mkdir()
            path.write_text(text, encoding="utf-8")
        return Path(folder)

    def test_ours_are_never_asked_of_pypi(self) -> None:
        from audit_requirements import requirements

        with tempfile.TemporaryDirectory() as folder:
            root = self._root(
                folder,
                one='[build-system]\nrequires = ["setuptools>=68"]\n[project]\nname = "one-lib"\ndependencies = []\n',
                two='[build-system]\nrequires = ["hatchling"]\n[project]\nname = "two"\n'
                    'dependencies = ["One_Lib>=1.0"]\n[project.optional-dependencies]\n'
                    'dev = ["pytest>=7", "one-lib"]\ntable = ["Table_Lib>=2.1,<9; python_version > \'3.10\'"]\n')
            self.assertEqual(requirements("newest", root),
                             ["Table_Lib>=2.1,<9; python_version > '3.10'", "hatchling", "pytest>=7", "setuptools>=68"])
            self.assertEqual(requirements("oldest", root), ["table-lib==2.1"])

    def test_a_shipped_requirement_names_its_oldest_version(self) -> None:
        from audit_requirements import requirements

        with tempfile.TemporaryDirectory() as folder:
            root = self._root(folder, one='[build-system]\nrequires = []\n[project]\nname = "one"\n'
                                          'dependencies = ["loose"]\n')
            with self.assertRaisesRegex(ValueError, "loose"):
                requirements("oldest", root)

    def test_the_repository(self) -> None:
        from audit_requirements import requirements

        self.assertTrue(any(r.startswith("pyarrow==") for r in requirements("oldest")))
        self.assertFalse([r for r in requirements("newest") if r.startswith(("ooxml", "docx", "pptx", "xlsx"))])


if __name__ == "__main__":
    unittest.main()
