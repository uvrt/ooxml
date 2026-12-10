"""The deck and workbook forms refused as not supported yet are declared, both ways.

Word's ``[[not_supported]]`` list (crates/ooxml-oracle/known-differences.toml) is held to
what the Rust tools answer by the gates: a refusal in a form no entry names fails a shard, and
an entry no refusal matched is reported.  No gate calls the deck and workbook tools, so this
test holds their lists (tools/not-supported/pptx.toml and xlsx.toml) to the source of the
crates that refuse for them instead -- the format's own crates (SOURCES) and those every
format shares (SHARED: the session, the host, the chart tools):

- every form the format's own crates refuse in is matched by a declared glob;
- every form the shared crates refuse in is matched by a declared glob, or NOT_REACHED says
  why the format never answers it;
- every declared glob, and every NOT_REACHED entry, matches a form the source refuses in.

The forms are read from the calls that make such a refusal (``ToolError::not_supported``,
``details.not_supported`` set with ``with_detail``, and the crates' helpers around them): a
string literal as written, a name bound to one (``let what = "..."``, ``const TOOL``), a
``format!``'s braces and any other expression as ``*``.  A helper's own parameter (``form``,
``what``, ``why``) passes on a form made where it was called, and is read there.  A mention of
``not_supported`` the scan cannot place -- a helper it does not know, a form it cannot read --
fails the test, so the scan is taught it rather than the form missed.  ooxml-tools, which
defines the refusal and knows no format, is not read.  Standard library only.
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
#: The crates whose source refuses each package's own forms (src/ only; tests aside).
SOURCES = {
    "pptx-agent": ("crates/ooxml-tools-slides/src", "crates/ooxml-session-slides/src"),
    "xlsx-agent": ("crates/ooxml-tools-sheets/src", "crates/ooxml-session-sheets/src"),
}
#: The crates every format's calls go through.
SHARED = ("crates/ooxml-session/src", "crates/ooxml-host/src", "crates/ooxml-tools-chart/src")
#: The shared forms a package never answers (a glob on the form as the scan reads it), and why.
NOT_REACHED = {
    "pptx-agent": {
        "another editor's version of a * document": "decks take another editor's version "
                                                    "(ooxml-session-slides refresh.rs)",
        "the changes feed of a * document": "decks have a changes feed",
        "* (withdrawn)": "only Word withdraws tools",
        "* (Rust host)": "the host's own tools: undo, batch and read_batch are answered before; "
                         "a catalogue search is offered only with a catalogue",
        "placing at a heading's range by reference": "h: ids are Word's headings",
    },
    "xlsx-agent": {
        "* (withdrawn)": "only Word withdraws tools",
        "* (Rust host)": "the host's own tools: undo, batch and read_batch are answered before; "
                         "a catalogue search is offered only with a catalogue",
        "placing at a heading's range by reference": "h: ids are Word's headings",
        "edit_chart*": "no workbook tool edits a chart (ooxml-tools-sheets serves no edit_chart)",
    },
}
#: The refusals whose form the source makes from the call (``not_supported(call)``: the tool,
#: with its action where it has one), by file: the forms of its such calls, in order.
DYNAMIC = {
    "crates/ooxml-tools-slides/src/slides.rs": ["ppt_manage_slides * on a deck"],  # managed()
}
#: A helper's parameter that passes on a form made where it was called.
PASSED_ON = {"form", "what", "why"}

_STR = r'"((?:[^"\\]|\\.)*)"'
#: A form argument: a string literal, ``&format!("...", ...)``, or another expression.
_ARG = rf'(?:{_STR}|&?format!\(\s*{_STR}[^;]*?\)|(&?[\w.]+(?:\([^()]*\))?(?:\.\w+(?:\([^()]*\))?)*))'
#: The helpers that refuse a form, by the crate they belong to (every crate: ``""``), then by
#: name: how many arguments they take and how the form is made of them (``{0}`` the first's
#: text, ``{1}`` the second's).
HELPERS = {
    "": {"ToolError::not_supported": (1, "{0}")},
    "crates/ooxml-tools-slides/": {
        "waiting_form": (2, "{0} {1} on a deck"),  # text.rs
        "not_served": (1, "{0}"),  # render.rs
    },
    "crates/ooxml-tools-chart/": {  # the forms its errors carry to ToolError::not_supported
        "Unreadable": (1, "{0}"),
        "Named::NotSupported": (1, "{0}"),
        "Stop::NotSupported": (1, "{0}"),
        "GraphicError::Unsupported": (1, "{0}"),
    },
}
#: ``details.not_supported`` set by hand: ``.with_detail("not_supported", Value::from(form))``.
_DETAIL = re.compile(rf'with_detail\(\s*(?:"not_supported"|(?:ooxml_tools::)?NOT_SUPPORTED)\s*,\s*'
                     rf'(?:serde_json::)?Value::from\(\s*{_ARG}\s*\)\s*\)')
#: A file's own wrapper of waiting_form: ``fn waiting(form: &str) -> ToolError { waiting_form("tool", form) }``.
_WRAPPER = re.compile(rf'fn (\w+)\(form: &str\) -> ToolError \{{\s*waiting_form\({_STR}, form\)\s*\}}')
#: ooxml-tools-sheets' ``refusal(form)`` (call.rs), where a file takes it from there.
_SHEETS_REFUSAL = re.compile(r'use (?:crate::call|ooxml_tools_sheets)::\{[^}]*\brefusal\b')
#: ooxml-tools-chart's ``keeper::not_supported(what)`` (``edit_chart: <what>``), where a file
#: takes it from there, under its own name or another.
_KEEPER = re.compile(r'use crate::keeper::\{[^}]*\bnot_supported\b(?:\s+as\s+(\w+))?')


def _code(text: str) -> str:
    """``text`` without its comments and inline test modules."""
    text = re.sub(r"#\[cfg\(test\)\]\s*mod \w+ \{.*", "", text, flags=re.S)
    return "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("//"))


def _value(match: re.Match, at: int, code: str, consts: dict[str, str]) -> str | None:
    """The text of the argument matched at group ``at`` (``_ARG``'s three groups): a literal as
    written, a ``format!``'s text with ``*`` for each brace, a name bound to a literal as that
    literal (``let what = "..."``, ``const TOOL: &str = "..."``), any other expression as ``*``;
    ``None`` for a form passed on (PASSED_ON, or a ``format!`` of one): a helper's
    definition, not a use."""
    literal, formatted, expr = match.group(at), match.group(at + 1), match.group(at + 2)
    if literal is not None:
        return literal
    if formatted is not None:
        return None if re.search(r"\{(?:form|what|why)\}", formatted) else re.sub(r"\{[^}]*\}", "*", formatted)
    name = expr.lstrip("&")
    bound = re.findall(rf'let {re.escape(name)} = {_STR};', code[:match.start()])
    if bound:
        return bound[-1]
    if name in consts:
        return consts[name]
    return None if re.match(r"\w+", name).group(0) in PASSED_ON else "*"


def source_forms(path: Path, rel: str) -> list[str]:
    """The forms ``path``'s code refuses in (see the module's text).

    Raises ValueError for a refusal the scan cannot read."""
    code = _code(path.read_text(encoding="utf-8"))
    consts = dict(re.findall(rf'const (\w+): &str = {_STR};', code))
    found: list[str] = []
    read: list[tuple[int, int]] = []  # the spans read, so that a mention inside one is placed

    def take(m: re.Match, template: str, values: list[str | None]) -> None:
        read.append(m.span())
        if all(v is not None for v in values):
            found.append(template.format(*values))

    helpers = {name: how for crate, named in HELPERS.items() if rel.startswith(crate) for name, how in named.items()}
    for name, tool in _WRAPPER.findall(code):
        helpers[name] = (1, tool + " {0} on a deck")
    if _SHEETS_REFUSAL.search(code) or rel.endswith("ooxml-tools-sheets/src/call.rs"):
        helpers["refusal"] = (1, "{0}")
    keeper = _KEEPER.search(code)
    if keeper or rel.endswith("ooxml-tools-chart/src/keeper.rs"):
        helpers[keeper.group(1) or "not_supported" if keeper else "not_supported"] = (1, "edit_chart: {0}")
    if re.search(r'\bfn not_supported\(args: &EditChart, what: &str\)', code):
        helpers["not_supported"] = (2, "{1}")  # ooxml-tools-chart edit_chart.rs
    for name, (count, template) in helpers.items():
        args = r"\s*,\s*".join([_ARG] * count)
        for m in re.finditer(rf'(?<![\w:]){re.escape(name)}\(\s*{args}\s*[,)]', code):
            take(m, template, [_value(m, 1 + 3 * k, code, consts) for k in range(count)])
    for m in _DETAIL.finditer(code):
        take(m, "{0}", [_value(m, 1, code, consts)])
    dynamic = list(re.finditer(r'(?<![\w:])not_supported\(\s*call\s*\)', code))
    if dynamic:
        forms = DYNAMIC.get(rel, [])
        if len(forms) != len(dynamic):
            raise ValueError(f"{rel}: {len(dynamic)} not_supported(call) refusals; DYNAMIC says the forms of "
                             f"{len(forms)}")
        found += forms
        read += [m.span() for m in dynamic]
    # every other mention of the refusal is its definition, an import, or a closure's name
    uses = [m.span() for m in re.finditer(r'\buse [^;]*;', code)]
    for m in re.finditer(r'\bnot_supported\b|\bNOT_SUPPORTED\b', code):
        line = code[code.rfind("\n", 0, m.start()) + 1:code.find("\n", m.start())]
        if (any(a <= m.start() < b for a, b in read + uses) or re.search(r'\bfn not_supported\(', line)
                or re.match(r'\s*(?:let not_supported\b|return not_supported\(\);)', line)
                or code[m.end():].startswith("()")):
            continue
        raise ValueError(f"{rel}: a not-supported refusal tools/test_release_refusals.py cannot read: {line.strip()}")
    return found


def _forms_in(folders: tuple[str, ...]) -> list[str]:
    out = []
    for folder in folders:
        for path in sorted((ROOT / folder).rglob("*.rs")):
            rel = path.relative_to(ROOT).as_posix()
            if path.name == "tests.rs" or "/tests/" in rel:
                continue
            out += source_forms(path, rel)
    return out


def _matches(form: str, glob: str) -> bool:
    """Whether ``glob`` names ``form``; a ``*`` in a form read from the source (a part made from
    the call) takes any text too."""
    return fnmatch.fnmatchcase(form, glob) or fnmatch.fnmatchcase(glob, form)


def forms_of(package: str) -> tuple[list[str], list[str]]:
    """The forms the crates of ``package`` refuse in, and those of the crates every format shares."""
    return _forms_in(SOURCES[package]), _forms_in(SHARED)


class DeclaredBothWays(unittest.TestCase):
    def test_each_form_the_source_refuses_in_is_declared_and_each_declared_form_refused(self) -> None:
        for package in SOURCES:
            path, reader = release_refusals.READERS[package]
            with self.subTest(package):
                declared = release_refusals.forms(ROOT / path)
                own, shared = forms_of(package)
                self.assertTrue(own and shared)
                skipped = NOT_REACHED[package]
                undeclared = [f for f in own if not any(_matches(f, g) for g in declared)]
                undeclared += [f for f in shared if not any(_matches(f, g) for g in [*declared, *skipped])]
                self.assertEqual(undeclared, [], f"forms refused in the source that {path} does not declare: "
                                                 "add a [[not_supported]] entry (and say it in release_refusals), "
                                                 "or, for a shared crate's form the format never answers, a "
                                                 "NOT_REACHED entry")
                idle = [g for g in [*declared, *skipped] if not any(_matches(f, g) for f in own + shared)]
                self.assertEqual(idle, [], f"forms {path} or NOT_REACHED names that the source no longer "
                                           "refuses in: remove the entry (and in release_refusals)")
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
    e.with_detail("not_supported", Value::from(format!("{bare} (withdrawn)")));
    ToolError::not_supported(&why.said("read"), way_out);
}
#[cfg(test)]
mod tests {
    fn t() { waiting("in a test"); }
}
'''
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "x.rs"
            path.write_text(source, encoding="utf-8")
            self.assertEqual(sorted(source_forms(path, "crates/ooxml-tools-slides/src/x.rs")), sorted([
                "ppt_format_text on nodes on a deck", "replace_text in a node on a deck",
                "ppt_edit_table fit_rows on a master on a deck", "* on a * on a deck",
                "ppt_add_picture without blobs", "* on a dataset", "* (withdrawn)"]))
            path.write_text('use crate::keeper::{\n    not_supported as gone, refused,\n};\n'
                            'fn k() { gone("a cell off the sheet"); Unreadable("edit_chart read: x"); }\n',
                            encoding="utf-8")
            self.assertEqual(sorted(source_forms(path, "crates/ooxml-tools-chart/src/x.rs")),
                             ["edit_chart read: x", "edit_chart: a cell off the sheet"])
            path.write_text("fn b() { not_supported(call) }\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "DYNAMIC"):
                source_forms(path, "x.rs")
            path.write_text('fn c() { e.with_detail(NOT_SUPPORTED, v) }\n', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "cannot read"):
                source_forms(path, "x.rs")


if __name__ == "__main__":
    unittest.main()
