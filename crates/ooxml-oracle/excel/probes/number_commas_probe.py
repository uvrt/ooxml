#!/usr/bin/env python3
"""What do commas in a number format do before the decimal point, after the last digit and among
literals, and how does Excel write ``General``: a made-up workbook, one row per value and code
(``number_text_probe``'s), each cell's text read as Excel started in en_US shows it.

    python crates/ooxml-oracle/excel/probes/number_commas_probe.py

writes crates/ooxml-oracle/excel/observations/number-commas-excel-en_US.json.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
import number_text_probe as ntp  # noqa: E402

OUT = HERE.parent / "observations" / "number-commas-excel-en_US.json"
VALUES = (0, 0.5, 12, 999.5, 1234.5678, -1234.5678, 1234567.891, -1234567.891, 9876543210.5)
#: Commas before the point, after the last digit, at both; with a percent sign, an exponent, a
#: fraction; among literals; several sections, by condition too, and one of text.  No code stands here that Excel repairs a file for.
CODES = (
    "0,.0", "#,##0,.0", "0,,.00", "#,##0,,.00", "0,.", "0,.#", "#,.#", "#,##0,.0,", "0.0,", "0,.0,,", "0.,0", "0.0,0",
    "0.0,0,", "0,.0%", "0%,", "0,%", "0.0%,", "%0,.0", "0.0,%", "0,.0E+00", "0.0,E+00", "0,E+00", "0.0E+00,", "#,##0.0E+00",
    "##0,.0E+0", "# ?/?,", "#, ?/?", "#,# ?/?", "0,/8", "0,\\k", "0,\"k\"", "0\"k\",", "0\"k\",.0", "0,\"k\".0", "0,\"k\"0", "0,\"k\"0.0",
    "0,.0\"k\"", "0,.0\"k\",", "0.0\"k\",", "0.0,\"k\"", "0.0,\"k\",", "0.0\"k\",0", "0,\"k\",.0", "0 ,", "0, ,", "0.0 ,", "0,-0", "0-,0", "0-0,",
    "0,-,0", "\"k\",0", ",0", ",0.0", ",,0.0", "\"a\",0,.0", ".0,", "#.0,", ",.0", "0_),", "0,_)", "0_),.0", "0,_).0", "[Red]0,.0", "$#,##0,.0",
    "#,##0,.0;(#,##0,.0)", "0,.0;-0,.0;\"nil\"", "0,.0;0.0;0", "[>=1000]0,.0\"k\";0.0", "[>=1000000]0,,.0\"M\";[>=1000]0,.0\"k\";0",
    "00,000,.00", "0,000,.0", "0,0,.0", "0,,0", "0,,0.0", "0,,0,.0", "?,.?", "???,.??", "0.?,", "0.??,,", "General,", "0,.0,0", "0.0.0,", "0,.0.0",
    "0\"k\",,", ",,,0", "0\"k\",,0", "0 ,,.0", "0.,", "0.,,", ". 0", "\"a\". 0", ".00", "\"a\".00", "0,. 0", "0,\"k\".", "0,.\"k\"", "0 .0,", "0, .0",
    "0.0 0,", "General\"k\"", ",", ",General", "0%%,.0", "0,.0;;", "#,##0;-0,.0", "#,.##", "0,0\"k\",.0", "00E+00", ",0.0,E+00", "0,.%", "\"nil\"", "\"nil\";\"minus\"", "\"nil\",", "\"kr\". #,##0", "\"kr\". #,##0.00", "\\k\\r.#,##0,", "\"kr\".\\ 0",
    "#,##0_);(#,##0,.0)", ".0E+00", "#,##0 ?/?", "# ?/?,,", "0,.0\\ \"k\"", ".#,",
    "[<0]0.0;0", "[<=0]0.0;0", "[<-1000]0.0;0", "[<=-1000]0.0;[<0]0.00;0", "[<100]0.0;0", "[>=0]0.0;0", "[>0]0.0;[<0]0.00;0", "[>5000]0;0.0", "[>-5000]0.0;0",
    "[=0]0;0.0", "[<>0]0.0;0", "[<0]\\-0.0", "[<0]General;0.0", "[>5000]0.0;[<100]0.00;0", "[>=0]0.0;[<0]\"n\"0", "[>5000]0", "\"t:\"@", "@\"x\"", "@ @", "0;\"t:\"@",
    "0;-0;0;\"t:\"@", "0;-0;\"t:\"@", "[>0]0.0;0", "[>=0]0.0;[<-5000]0.00;0", "[Red]@",
)
GENERAL = (0.1 + 0.2, 1 / 3, 2 / 3, -2 / 3, 1234.5678, 123456.789012, 1234567.891, 12345678.9012, 99999999.995, 1e10, 12345678901, 99999999999,
           123456789012, 1.5e11, 1e15, 1.23456789e20, 1e100, 0.1, 0.01234567891, 0.001234567891, 0.0001, 0.0001234, 0.00012345678, 0.00001, 1e-9,
           1e-10, 1.5e-10, 0.99999999999, 9.9999999999, 9999999999.5, 99999999999.5, 1e-20, -1234567890.123, -0.00001234, -1e-9)

#: ``General`` where the decimals that fit keep fewer digits than the scientific form, and signs with it.
GENERAL_MORE = (1.23456789e-5, 1.23456789e-6, 1.5e-5, 2.34e-9, 2.5e-10, 1.25e-9, 1.23456789e100, 1.5e-100, -1.23456789e11, -1.23456789e-5,
                -1.23456789e100, 123456789.987, 0.000099999999, 0.00000999999999, 9.999995e11, 9.99999999e-5, -1e10, -98765432101, 1.23456789e-100,
                1.23456e-5, 1.2345e-5, 1.23456e-6, 1.234e-7, 1.234e-8, -1.234e-7, -1.2345e-5, 99999.999999, 0.000123456, 1.0000001, 1.00000000049)

#: Codes a text shows through.
TEXT_CODES = ("0;\"t:\"@", "0;-0;\"t:\"@", "\"t:\"@", "@ @", "0;-0", "0,.0")
#: Rows per workbook: each run is read within the session's time limit.
CHUNK = 700


def cases() -> list[tuple[str, object, str]]:
    return ([("number", v, code) for code in CODES for v in VALUES]
            + [("number", v, "General") for v in (*GENERAL, *GENERAL_MORE)]
            + [("text", "abc", code) for code in TEXT_CODES])


def main() -> int:
    rows = cases()
    shown: dict[int, str] = {}
    with oracle.session() as excel:
        excel.launch("en_US", "en-US")
        for start in range(0, len(rows), CHUNK):
            part = rows[start:start + CHUNK]
            shown_file = oracle.ORACLE_DIR / f"number-commas-{start}-shown.txt"
            outcome = excel.operate(ntp.workbook(part), [f"text|Fmt|B1:B{len(part)}|{shown_file}"],
                                    name=f"number-commas-{start}", script=oracle.VALUES_SCRIPT)
            if outcome.outcome != "ok" or not shown_file.exists():
                print(f"Excel: {outcome.outcome} {outcome.detail}")
                return 1
            lines = [line.partition("\t") for line in shown_file.read_text(encoding="utf-8").splitlines()]
            shown |= {start + int(address[1:]): text for address, _, text in lines if address.startswith("B")}
    observed = {
        "_about": " ".join(__doc__.split("\n\n")[0].split()) + " Generated by probes/number_commas_probe.py.",
        "excel": ntp.oracle_version(), "locale": "en_US", "launched": True,
        "cases": [{"kind": kind, "value": value, "code": code, "shown": shown.get(n)}
                  for n, (kind, value, code) in enumerate(rows, 1)],
    }
    OUT.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {OUT.name}: {len(rows)} cases")
    return 0


if __name__ == "__main__":
    sys.exit(main())
