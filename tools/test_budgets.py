"""tools/budgets.py: its table, its verdicts and the inputs it makes without the packages."""

from __future__ import annotations

import io
import tempfile
import unittest
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

import budgets
from budgets import Budget, judge, load


def write(text: str) -> Path:
    path = Path(tempfile.mkdtemp()) / "budgets.toml"
    path.write_text(text, encoding="utf-8")
    return path


ROW = '[[budget]]\ncase = "c"\nmetric = "m"\nkind = "memory"\nfloor = 10\nunit = "MB"\nmeasured = 8\nsource = "run 1"\n'


class Table(unittest.TestCase):
    def test_the_committed_table_loads_and_names_known_cases(self) -> None:
        for b in load():
            self.assertIn(b.case, budgets.CASES, b.name)
            self.assertTrue(b.source, b.name)

    def test_refusals(self) -> None:
        for text, words in ((ROW.replace('"memory"', '"speed"'), "kind"),
                            (ROW.replace("floor = 10", "floor = 7"), "below its measured"),
                            (ROW + ROW, "listed twice"),
                            (ROW.replace('source = "run 1"\n', ""), "fields"),
                            (ROW + 'extra = 1\n', "fields")):
            with self.subTest(words), self.assertRaisesRegex(ValueError, words):
                load(write(text))
        self.assertEqual([b.name for b in load(write(ROW + 'target = "<= 5"\n'))], ["c.m"])


class Verdicts(unittest.TestCase):
    def test_memory_fails_time_warns_missing_fails(self) -> None:
        mem = Budget("c", "mem", "memory", 10, "MB", 8, "run 1")
        cpu = Budget("c", "cpu", "time", 1, "s", 0.5, "run 1")
        gone = Budget("d", "cpu", "time", 1, "s", 0.5, "run 1")
        got = judge([mem, cpu, gone], {"c": {"mem": 11, "cpu": 2}})
        self.assertEqual([v.result for v in got], ["FAIL", "over", "FAIL"])
        got = judge([mem, cpu], {"c": {"mem": 10, "cpu": 0.2}})
        self.assertEqual([v.result for v in got], ["ok", "ok"])
        self.assertIn("| c.mem | memory | 10 | 10 | MB | - | ok |", budgets.table(got))

    def test_an_alloc_floor_fails_and_each_build_judges_its_own_kinds(self) -> None:
        count = Budget("c", "live", "alloc", 5, "MB", 4, "run 1")
        self.assertEqual([v.result for v in judge([count], {"c": {"live": 6}})], ["FAIL"])
        self.assertEqual(budgets.JUDGED, {False: ("memory", "time"), True: ("alloc",)})
        self.assertEqual(set(budgets.KINDS), {k for kinds in budgets.JUDGED.values() for k in kinds})


class Inputs(unittest.TestCase):
    def test_the_workbook_is_well_formed_with_every_row(self) -> None:
        with zipfile.ZipFile(io.BytesIO(budgets.book(400))) as z:
            parts = {n: ET.fromstring(z.read(n)) for n in z.namelist()}
        rows = parts["xl/worksheets/sheet1.xml"].findall(f".//{{{budgets.SML}}}row")
        self.assertEqual(len(rows), 40)
        self.assertEqual(len(rows[-1]), 10)

    def test_the_picture_is_a_png_of_its_size(self) -> None:
        data = budgets.png(1, 40, 20)
        self.assertEqual((data[:8], int.from_bytes(data[16:20], "big"), int.from_bytes(data[20:24], "big")),
                         (b"\x89PNG\r\n\x1a\n", 40, 20))


if __name__ == "__main__":
    unittest.main()
