"""The deck and workbook forms refused as not supported yet are declared, both ways.

Word's ``[[not_supported]]`` list (crates/ooxml-oracle/known-differences.toml) is held to
what the Rust tools answer by the gates: a refusal in a form no entry names fails a shard, and
an entry no refusal matched is reported.  No gate calls the deck and workbook tools, so this
test holds their lists (tools/not-supported/pptx.toml and xlsx.toml) to the source of the
crates that refuse for them instead: every form those crates can refuse in is matched by a
declared glob, and every declared glob matches a form the source refuses in.

The forms are read from the calls that make such a refusal (``ToolError::not_supported`` and
the crates' helpers around it), a string literal as written, a ``format!`` argument or a name
that is not a literal as ``*``.  A refusal made in any other way -- a helper the scan does not
know, a form it cannot read, ``details.not_supported`` written by hand -- fails the test, so
the scan is taught it rather than the form missed.  Standard library only.
"""

from __future__ import annotations

import fnmatch
import re
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import release_refusals  # noqa: E402

ROOT = release_refusals.ROOT
#: The crates whose source refuses each package's forms (src/ only; tests aside).
SOURCES = {
    "pptx-agent": ("crates/ooxml-tools-slides/src", "crates/ooxml-session-slides/src"),
    "xlsx-agent": ("crates/ooxml-tools-sheets/src", "crates/ooxml-session-sheets/src"),
}
#: The refusals whose form the source makes from the call (``not_supported(call)``: the tool,
#: with its action where it has one), by file: the forms of its such calls, in order.
DYNAMIC = {
    "crates/ooxml-tools-slides/src/slides.rs": ["ppt_manage_slides * on a deck"],  # managed()
}

_STR = r'"((?:[^"\\]|\\.)*)"'
#: A form argument: a string literal, ``&format!("...", ...)``, or a name.
_ARG = rf'(?:{_STR}|&?format!\(\s*{_STR}[^;]*?\)|&?(\w+))'
#: The helpers that refuse a form, by name: how the form is made of their arguments.  ``{0}``
#: is the first argument's text, ``{1}`` the second's.
HELPERS = {
    "waiting_form": (2, "{0} {1} on a deck"),  # ooxml-tools-slides text.rs
    "not_served": (1, "{0}"),  # ooxml-tools-slides render.rs
    "ToolError::not_supported": (1, "{0}"),
}
#: A file's own wrapper of waiting_form: ``fn waiting(form: &str) -> ToolError { waiting_form("tool", form) }``.
_WRAPPER = re.compile(rf'fn (\w+)\(form: &str\) -> ToolError \{{\s*waiting_form\({_STR}, form\)\s*\}}')
#: ooxml-tools-sheets' ``refusal(form)`` (call.rs), where a file takes it from there.
_SHEETS_REFUSAL = re.compile(r'use (?:crate::call|ooxml_tools_sheets)::\{[^}]*\brefusal\b')


def _code(text: str) -> str:
    """``text`` without its comments and inline test modules."""
    text = re.sub(r"#\[cfg\(test\)\]\s*mod \w+ \{.*", "", text, flags=re.S)
    return "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("//"))


def _value(match: re.Match, at: int, code: str, consts: dict[str, str]) -> str | None:
    """The text of the argument matched at group ``at`` (``_ARG``'s three groups): a literal as
    written, a ``format!``'s pieces outside braces with ``*`` for each, a name as the literal
    it was bound to (``let what = "..."``, ``const TOOL: &str = "..."``), else ``*``;
    ``None`` for the helper's own ``form`` parameter (its definition, not a use)."""
    literal, formatted, name = match.group(at), match.group(at + 1), match.group(at + 2)
    if literal is not None:
        return literal
    if formatted is not None:
        return None if "{form}" in formatted else re.sub(r"\{[^}]*\}", "*", formatted)
    if name == "form":
        return None
    bound = re.findall(rf'let {name} = {_STR};', code[:match.start()])
    return bound[-1] if bound else consts.get(name, "*")


def source_forms(path: Path, rel: str) -> list[str]:
    """The forms ``path``'s code refuses in (see the module's text).

    Raises ValueError for a refusal the scan cannot read."""
    code = _code(path.read_text(encoding="utf-8"))
    consts = dict(re.findall(rf'const (\w+): &str = {_STR};', code))
    found: list[str] = []
    seen: set[int] = set()  # where a helper call starts, so ``not_supported`` is not read twice

    def take(start: int, template: str, values: list[str | None]) -> None:
        seen.add(start)
        if any(v is None for v in values):
            return  # the helper's definition
        found.append(template.format(*values))

    helpers = dict(HELPERS)
    for name, tool in _WRAPPER.findall(code):
        helpers[name] = (1, tool + " {0} on a deck")
    if _SHEETS_REFUSAL.search(code) or rel.endswith("ooxml-tools-sheets/src/call.rs"):
        helpers["refusal"] = (1, "{0}")
    for name, (count, template) in helpers.items():
        args = r"\s*,\s*".join([_ARG] * count)
        for m in re.finditer(rf'(?<![\w:]){re.escape(name)}\(\s*{args}\s*[,)]', code):
            take(m.start(), template, [_value(m, 1 + 3 * k, code, consts) for k in range(count)])
    dynamic = [m.start() for m in re.finditer(r'(?<![\w:])not_supported\(\s*call\s*\)', code)]
    if dynamic:
        forms = DYNAMIC.get(rel, [])
        if len(forms) != len(dynamic):
            raise ValueError(f"{rel}: {len(dynamic)} not_supported(call) refusals; DYNAMIC says the forms of "
                             f"{len(forms)}")
        found += forms
        seen.update(dynamic)
    # every other mention of the refusal is its definition, an import or a reading of it
    for m in re.finditer(r'\bnot_supported\b|\bNOT_SUPPORTED\b', code):
        line = code[code.rfind("\n", 0, m.start()) + 1:code.find("\n", m.start())]
        start = m.start() - len("ToolError::") if code[:m.start()].endswith("ToolError::") else m.start()
        if (start in seen or re.search(r'\bfn not_supported\(', line) or line.lstrip().startswith(("use ", "pub use "))
                or m.group(0) == "not_supported" and code[m.end():].startswith("_form")):
            continue
        raise ValueError(f"{rel}: a not-supported refusal tools/test_release_refusals.py cannot read: {line.strip()}")
    return found


def forms_of(package: str) -> list[str]:
    """The forms the crates of ``package`` refuse in."""
    out = []
    for folder in SOURCES[package]:
        for path in sorted((ROOT / folder).rglob("*.rs")):
            rel = path.relative_to(ROOT).as_posix()
            if path.name == "tests.rs" or "/tests/" in rel:
                continue
            out += source_forms(path, rel)
    return out


class DeclaredBothWays(unittest.TestCase):
    def test_each_form_the_source_refuses_in_is_declared_and_each_declared_form_refused(self) -> None:
        for package in SOURCES:
            path, reader = release_refusals.READERS[package]
            with self.subTest(package):
                declared = release_refusals.forms(ROOT / path)
                refused = forms_of(package)
                self.assertTrue(refused)
                undeclared = [f for f in refused if not any(fnmatch.fnmatchcase(f, g) for g in declared)]
                self.assertEqual(undeclared, [], f"forms refused in the source that {path} does not declare: "
                                                 "add a [[not_supported]] entry, and say it in release_refusals")
                idle = [g for g in declared if not any(fnmatch.fnmatchcase(f, g) for f in refused)]
                self.assertEqual(idle, [], f"forms {path} declares that the source no longer refuses in: "
                                           "remove the entry here and in release_refusals")
                self.assertEqual(sorted(reader), sorted(declared))

    def test_the_scan_reads_each_way_a_form_is_made(self) -> None:
        source = '''use crate::call::{refusal, BookCall};
const TOOL: &str = "replace_text";
fn waiting(form: &str) -> ToolError {
    waiting_form("ppt_format_text", form)
}
pub(crate) fn waiting_form(tool: &str, form: &str) -> ToolError {
    ToolError::not_supported(&format!("{tool} {form} on a deck"), way_out)
}
fn a(kind: &str) {
    // waiting_form("commented", "out")
    waiting("on nodes");
    waiting_form(TOOL, "in a node");
    waiting_form(
        "ppt_edit_table",
        "fit_rows on a master",
    );
    waiting_form(tool, &format!("on a {kind}"));
    let what = "ppt_add_picture without blobs";
    ToolError::not_supported(what, WayOut::call(retry.clone()));
    refusal(&format!("{tool} on a dataset"));
    error.not_supported_form();
}
#[cfg(test)]
mod tests {
    fn t() { waiting("in a test"); }
}
'''
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "x.rs"
            path.write_text(source, encoding="utf-8")
            self.assertEqual(sorted(source_forms(path, "x.rs")), sorted([
                "ppt_format_text on nodes on a deck", "replace_text in a node on a deck",
                "ppt_edit_table fit_rows on a master on a deck", "* on a * on a deck",
                "ppt_add_picture without blobs", "* on a dataset"]))
            path.write_text("fn b() { not_supported(call) }\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "DYNAMIC"):
                source_forms(path, "x.rs")
            path.write_text('fn c() { e.with_detail(ooxml_tools::NOT_SUPPORTED, v) }\n', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "cannot read"):
                source_forms(path, "x.rs")


if __name__ == "__main__":
    unittest.main()
