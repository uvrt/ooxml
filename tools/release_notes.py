"""Release notes for a GitHub Release of this repository.

    python tools/release_notes.py TAG [DIST_DIR] [--since REF] [--preview] [--assets OUT_DIR]

Prints Markdown, for the team that calls the tools:

- **Removed, and what to call instead**: each package's ``### Removed`` entries in its
  CHANGELOG.md section for TAG (``## <version> -- TAG``), the ``*.removed.md`` fragments
  still waiting (a preview), and those of a retired package (``tools/changelog.py``: its
  files deleted, no CHANGELOG.md) that the release deleted since REF (retired_removals);
  ``tools/changelog.py check`` holds every such fragment to an ``Instead:`` line.
- **Changed and fixed**: per package (TOOL_PACKAGES first), one line for each entry of
  its ``### Fixed``, ``### Added`` and ``### Changed`` sections for TAG and of its fragments
  still waiting (a preview), in that order, an entry that says "Nothing the package does
  changes" last: its bold lead, else its first sentence, without parentheses (headline).
- **Tool definitions that changed**: per package, what its committed definitions (SPECS,
  one JSON per tool, each folder held to what the package sends by a test) changed since REF
  (default: the release tag before TAG, or before HEAD when TAG is not tagged yet): tools
  withdrawn or new, and in each tool's argument tree (arguments), arguments at any depth
  removed or added, a type changed, a required argument, an enum's values; a package with
  no definitions at REF gets its count.  Then the tools a package offers only with an
  option (CONDITIONAL, a folder of the definitions the option adds or changes), when those
  changed since REF: each with what it adds over the plain definitions, and how it changed.
- **Refused at this release, returning later**: per package, the forms its ``[[not_supported]]``
  file declares that a call through its Toolbox is refused in, each said for the team
  (release_refusals.READERS, not the cause written for whoever ports it); the refusal itself
  names the call that works.
- links to the support matrices (SUPPORTED);
- a table of the distributions (the six packages, the font bundle and ooxml-core), each
  with the version its pyproject.toml names, those the release does not raise marked as
  from an earlier release, then how to install.  A preview shows the versions
  ``tools/changelog.py release`` will set (from the newest release tag, or ``--since``), not
  today's.

A release carries only the distributions whose version it raises (raised: the version
differs from the one at the release before, or the distribution is new).  Every release's
files stay on the package index (tools/simple_index.py), so an unchanged version keeps the
file, and the hash, it was first published with: a rebuild of the same version never has the
same bytes.  ``--assets OUT_DIR`` links the raised distributions' files from DIST_DIR into
OUT_DIR, the files release.yml attaches to the release.

With DIST_DIR, every distribution named must have a wheel and an sdist there, so the notes
never list a file the release lacks.  For a release tag (TAG_PATTERN, as release.yml's
tags), no changelog fragment may be waiting: a release is cut after
`tools/changelog.py release TAG` wrote them into the CHANGELOG.md files (README.md,
Development); ``--preview`` (the notes sent to the team the day before the tag) lets them
wait.

Standard library only.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import tomllib
from collections.abc import Callable
from pathlib import Path

import changelog
import release_refusals

ROOT = Path(__file__).resolve().parent.parent
REPO = "uvrt/ooxml"
INDEX = "https://uvrt.github.io/ooxml/simple/"  # GitHub Pages, tools/simple_index.py
#: The last release for a system older than the packages support now (README.md, Installing).
LAST_FOR_OLDER = "v2026.12.25.1"
#: release.yml's tags: `v<YYYY>.<MM>.<DD>`, `.<N>` for a second release the same day.
TAG_PATTERN = re.compile(r"v\d{4}\.\d\d\.\d\d(\.\d+)?")
#: Each package's committed tool definitions, one ``<tool>.json`` each: the Word tools' Rust
#: exports (ooxml-session-word's tests/integration/registry.rs), the others' Claude definitions
#: (their tests/test_tool_specs.py).
SPECS = {"docx-agent": "crates/ooxml-tools-word/tests/golden",
         "pptx-agent": "python/pptx-agent/tests/specs",
         "xlsx-agent": "python/xlsx-agent/tests/specs"}
#: Each package's document kind: a Rust export's shared definition lists, in ``kind_fields``,
#: the arguments only some kinds are sent (``{"max_tokens": ["xlsx"]}``); the package's
#: notes compare only what its kind is sent.
KINDS = {"docx-agent": "docx", "pptx-agent": "pptx", "xlsx-agent": "xlsx"}
#: The definitions a package's tools take only with an option, by the option, said for the
#: team: the definitions it adds or changes, each folder held to the package by a test
#: (ooxml-session-word's tests/integration/registry.rs for docx-agent's catalogue,
#: xlsx-agent's tests/test_tool_specs.py for its data tools).
CONDITIONAL = {"docx-agent": {"with an asset catalogue (`docx_format(assets=...)`)":
                              "crates/ooxml-tools-word/tests/golden/assets"},
               "xlsx-agent": {"with the data tools (`Toolbox([*TOOLS, *DATA_TOOLS], ..., data_dir=...)`)":
                              "python/xlsx-agent/tests/specs/data"}}
#: The support matrices the notes link to.
SUPPORTED = ["python/docx-agent/src/docx_agent/tools/SUPPORTED.md",
             "python/pptx-agent/src/pptx_agent/tools/SUPPORTED.md",
             "python/xlsx-agent/src/xlsx_agent/tools/SUPPORTED.md"]

#: The packages the team calls, and the Rust core their tools run on: their changes lead
#: "Changed and fixed".
TOOL_PACKAGES = ("docx-agent", "pptx-agent", "xlsx-agent", "ooxml-core")
#: The kinds "Changed and fixed" lists, most visible to a caller first (``removed`` has its
#: own section).
CHANGED_KINDS = ("fixed", "added", "changed")
#: What an entry that changes nothing a caller sees says: it is listed last.
INTERNAL = "Nothing the package does changes"

#: The distributions a release carries, in dependency order, by their pyproject.toml.
DISTRIBUTIONS = [
    "python/ooxml-common",
    "python/ooxml-edit",
    "python/docx2svg",
    "python/docx-agent",
    "python/pptx-agent",
    "python/xlsx-agent",
    "python/ooxml-fonts",
    "python/ooxml-core",
]


def versions(raised: dict[str, str] | None = None) -> list[tuple[str, str]]:
    """Each distribution's name and version: its pyproject.toml's, or ``raised``'s by name."""
    out = []
    for rel in DISTRIBUTIONS:
        path = ROOT / rel / "pyproject.toml"
        if not path.exists():
            continue
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        project = data["project"]
        version = project.get("version")
        if version is None:  # maturin: the version of the crate its manifest-path names
            manifest = ROOT / rel / data["tool"]["maturin"]["manifest-path"]
            version = tomllib.loads(manifest.read_text(encoding="utf-8"))["package"]["version"]
        out.append((project["name"], (raised or {}).get(project["name"], version)))
    return out


def release_versions(since: str | None, folders: list[Path] | None = None) -> dict[str, str]:
    """The version ``tools/changelog.py release`` sets, by package name, of each package with
    fragments waiting among ``folders`` (default: every package): from its version at
    ``since`` (default: the newest release tag)."""
    folders = changelog.packages() if folders is None else folders
    since = since or changelog.last_release()
    bases = changelog.bases_at(since, folders) if since else {}
    return {changelog.project_name(folder): new
            for folder, (_, new) in changelog.release_versions(folders, bases).items()}


def raised(since: str | None, at: str | None = None) -> set[str]:
    """The distributions (by name) whose version at ``at`` (default: the tree's) differs from
    the one at ``since`` (the release before), or that ``since`` did not have; every one
    without ``since``."""
    folders = [ROOT / rel for rel in DISTRIBUTIONS if (ROOT / rel / "pyproject.toml").exists()]
    before = changelog.bases_at(since, folders) if since else {}
    now = changelog.bases_at(at, folders) if at else {f.name: changelog.project_version(f) for f in folders}
    names = dict(zip((folder.name for folder in folders), (name for name, _ in versions())))
    return {names[folder.name] for folder in folders
            if folder.name in now and before.get(folder.name) != now[folder.name]}


def link_assets(dist_dir: Path, items: list[tuple[str, str]], names: set[str], out: Path) -> list[Path]:
    """Links the wheels and sdist of each of ``items`` named in ``names`` from ``dist_dir``
    into ``out``; returns the links."""
    out.mkdir(parents=True, exist_ok=True)
    done = []
    for name, version in items:
        if name not in names:
            continue
        stem = f"{_norm(name)}-{version}"
        for path in sorted(dist_dir.iterdir()):
            if path.name == f"{stem}.tar.gz" or path.name.startswith(f"{stem}-") and path.name.endswith(".whl"):
                target = out / path.name
                target.hardlink_to(path)
                done.append(target)
    return done


def previous_tag(tag: str) -> str | None:
    """The release tag before ``tag`` (before HEAD when ``tag`` is not tagged yet), or None."""
    tagged = _git("rev-parse", "--verify", "--quiet", f"refs/tags/{tag}") is not None
    found = _git("describe", "--tags", "--abbrev=0", "--match", "v[0-9]*", f"{tag if tagged else 'HEAD'}^")
    return found.strip() if found else None


def _norm(name: str) -> str:
    return re.sub(r"[-_.]+", "_", name).lower()


def check(dist_dir: Path, items: list[tuple[str, str]]) -> list[str]:
    files = [p.name for p in dist_dir.iterdir()]
    missing = []
    for name, version in items:
        stem = f"{_norm(name)}-{version}"
        if not any(f.startswith(stem) and f.endswith(".whl") for f in files):
            missing.append(f"{name} {version}: no wheel")
        if not any(f == f"{stem}.tar.gz" for f in files):
            missing.append(f"{name} {version}: no sdist")
    return missing


def _git(*args: str) -> str | None:
    run = subprocess.run(["git", *args], check=False, cwd=ROOT, capture_output=True, text=True)
    return run.stdout if run.returncode == 0 else None


def tag_section(folder: Path, tag: str) -> dict[str, list[str]]:
    """The lines under each ``### <Kind>`` heading of the package's CHANGELOG.md section for
    ``tag`` (``## <version> -- <tag>``), by kind in lower case; empty without that section (or
    without a CHANGELOG.md: a new package before its first release writes it)."""
    heading = re.compile(r"^## \S+ -- " + re.escape(tag) + r"\s*$")
    path = folder / "CHANGELOG.md"
    lines = path.read_text(encoding="utf-8").splitlines() if path.is_file() else []
    start = next((i for i, line in enumerate(lines) if heading.match(line)), None)
    if start is None:
        return {}
    end = next((i for i in range(start + 1, len(lines)) if lines[i].startswith("## ")), len(lines))
    out: dict[str, list[str]] = {}
    kind = None
    for line in lines[start + 1:end]:
        if line.startswith("### "):
            kind = line[4:].strip().lower()
            out.setdefault(kind, [])
        elif kind is not None:
            out[kind].append(line)
    return out


def retired_removals(since: str, head: str,
                     git: Callable[..., str | None] | None = None) -> list[tuple[str, str]]:
    """``(package, entry)`` for each ``*.removed.md`` fragment of a retired package (no
    pyproject.toml at ``head``) that a commit in ``since..head`` deleted, as it read before:
    the release that says the package is gone wrote it into no CHANGELOG.md.  ``git``: runs
    git with its arguments, stdout or None (default: _git)."""
    git = git or _git
    log = git("log", "--diff-filter=D", "--name-only", "--format=commit %H", f"{since}..{head}", "--",
              f"python/*/{changelog.CHANGES}/*.removed.md") or ""
    out, commit = [], None
    for line in log.splitlines():
        if line.startswith("commit "):
            commit = line.split()[1]
        elif line.strip() and commit is not None:
            package = line.split("/")[1]
            if git("cat-file", "-e", f"{head}:python/{package}/pyproject.toml") is None:
                text = git("show", f"{commit}^:{line}")
                if text is not None and text.strip():
                    out.append((package, text.strip()))
    return sorted(out)


def removed_entries(tag: str, folders: list[Path],
                    retired: list[tuple[str, str]] | None = None) -> list[tuple[str, str]]:
    """``(package, entry)`` for each ``### Removed`` text in a package's section for ``tag``,
    each ``*.removed.md`` fragment still waiting, and ``retired`` (retired_removals)."""
    out = list(retired or [])
    for folder in folders:
        text = "\n".join(tag_section(folder, tag).get("removed", [])).strip()
        if text:
            out.append((folder.name, text))
        for fragment in changelog.fragments(folder)[0]:
            if fragment.kind == "removed":
                out.append((folder.name, fragment.path.read_text(encoding="utf-8").strip()))
    return out


def entries(lines: list[str]) -> list[str]:
    """The entries of a section's or a fragment's lines, each on one line: each top-level list
    item (with the lines indented under it) and each other paragraph."""
    out: list[str] = []
    last = None  # what out[-1] is: "item", "paragraph", or None once a blank line closed it
    for line in lines:
        if not line.strip():
            last = "item" if last == "item" else None  # an indented line may still continue an item
        elif line.startswith(("- ", "* ")):
            out.append(line[2:])
            last = "item"
        elif (last == "item" and line[0].isspace()) or last == "paragraph":
            out[-1] += " " + line
        else:
            out.append(line)
            last = "paragraph"
    return [" ".join(entry.split()) for entry in out]


def _plain(text: str) -> str:
    """``text`` without its parenthesised asides (outside code spans) and the space before them."""
    out: list[str] = []
    depth, code = 0, False
    for char in text:
        if char == "`" and depth == 0:
            code = not code
        elif not code and char == "(":
            depth += 1
            if depth == 1:
                while out and out[-1] == " ":
                    out.pop()
            continue
        elif not code and char == ")" and depth:
            depth -= 1
            continue
        if depth == 0:
            out.append(char)
    return "".join(out)


def _cut(text: str, marks: str) -> int | None:
    """Where the first of ``marks`` followed by a space (or the end) stands outside code spans."""
    code = False
    for at, char in enumerate(text):
        if char == "`":
            code = not code
        elif not code and char in marks and (at + 1 == len(text) or text[at + 1] == " "):
            return at
    return None


def headline(entry: str) -> str:
    """One line for an entry: its bold lead (``**...**``), else its first sentence -- up to its
    first colon where that leaves five words or more -- capitalised, without a ``Lane X:`` prefix or
    parenthesised asides (who did it, measurements, examples)."""
    text = re.sub(r"^(Phase [\w.-]+, )?[Ll]ane [\w-]+:\s*", "", entry.strip())
    lead = re.match(r"\*\*(.+?)\*\*", text)
    text = _plain(lead.group(1) if lead else text).strip()
    if not lead:
        end = _cut(text, ".")
        text = text if end is None else text[:end]
        colon = _cut(text, ":;")
        if colon is not None and len(text[:colon].split()) >= 5:
            text = text[:colon]
    text = text.rstrip(" .:;")
    return text[:1].upper() + text[1:] + "."


def changed_entries(tag: str, folders: list[Path]) -> list[tuple[str, str]]:
    """``(package, line)`` of each fixed, added or changed entry in a package's section for
    ``tag`` and in its fragments still waiting: TOOL_PACKAGES first, then the others in
    DISTRIBUTIONS' order; in a package CHANGED_KINDS' order, an entry saying INTERNAL last."""
    order = [*TOOL_PACKAGES, *(Path(rel).name for rel in DISTRIBUTIONS)]
    out = []
    for folder in sorted(folders, key=lambda f: order.index(f.name) if f.name in order else len(order)):
        found = [(kind, entry) for kind, lines in tag_section(folder, tag).items() for entry in entries(lines)]
        found += [(f.kind, entry) for f in changelog.fragments(folder)[0]
                  for entry in entries(f.path.read_text(encoding="utf-8").splitlines())]
        found = [(kind, entry) for kind, entry in found if kind in CHANGED_KINDS]
        found.sort(key=lambda k: (INTERNAL in k[1], CHANGED_KINDS.index(k[0])))
        out += [(folder.name, headline(entry)) for _, entry in found]
    return out


#: One argument of a tool's argument tree: its JSON type, whether it is required, its enum's
#: values (empty without one).
Argument = tuple[str, bool, tuple[str, ...]]


def arguments(schema: dict, prefix: str = "") -> dict[str, Argument]:
    """The argument tree of a JSON schema, flat: each property at any depth by its path
    (``a.b``; ``a[]`` for an array's items, ``a[].b`` for their properties)."""
    out: dict[str, Argument] = {}
    required = set(schema.get("required", []))
    for name, sub in (schema.get("properties") or {}).items():
        if not isinstance(sub, dict):
            continue
        path = f"{prefix}{name}"
        kind = sub.get("type", "")
        out[path] = (" | ".join(kind) if isinstance(kind, list) else str(kind), name in required,
                     tuple(map(str, sub.get("enum", []))))
        out.update(arguments(sub, f"{path}."))
        items = sub.get("items")
        if isinstance(items, dict):
            if "properties" in items:
                out.update(arguments(items, f"{path}[]."))
            elif "enum" in items:
                out[f"{path}[]"] = (str(items.get("type", "")), False, tuple(map(str, items["enum"])))
    return out


def for_kind(spec: dict, kind: str | None) -> dict:
    """A Rust export's ``schema`` without the arguments its ``kind_fields`` give only other
    kinds than ``kind`` (what a toolbox of that kind is sent); as it is without a kind."""
    schema = spec.get("schema")
    only = spec.get("kind_fields")
    if kind is None or not isinstance(schema, dict) or not isinstance(only, dict):
        return spec.get("schema", spec.get("input_schema"))
    others = {name for name, kinds in only.items() if kind not in kinds}
    properties = {name: sub for name, sub in (schema.get("properties") or {}).items() if name not in others}
    required = [name for name in schema.get("required", []) if name not in others]
    return {**schema, "properties": properties, "required": required}


def specs_at(ref: str, folder: str, kind: str | None = None) -> dict[str, dict[str, Argument]]:
    """Each tool's argument tree (arguments) in its definition in ``folder`` at ``ref`` (read
    with one ``git cat-file --batch``): its ``schema`` (a Rust export, only what ``kind`` is
    sent: for_kind) or ``input_schema`` (a Claude definition)."""
    listing = _git("ls-tree", "--name-only", f"{ref}:{folder}")
    names = [name for name in (listing or "").split() if name.endswith(".json")]
    if not names:
        return {}
    request = "".join(f"{ref}:{folder}/{name}\n" for name in names).encode()
    run = subprocess.run(["git", "cat-file", "--batch"], check=False, cwd=ROOT, input=request, capture_output=True)
    data, at, out = run.stdout, 0, {}
    for name in names:
        end = data.index(b"\n", at)
        header = data[at:end].split()
        at = end + 1
        if len(header) != 3:  # "<ref:path> missing"
            continue
        size = int(header[2])
        text, at = data[at:at + size], at + size + 1
        try:
            spec = json.loads(text)
        except (json.JSONDecodeError, UnicodeDecodeError):
            continue
        schema = for_kind(spec, kind) if isinstance(spec, dict) else None
        if spec.get("name") == name[:-5] and isinstance(schema, dict):
            out[name[:-5]] = arguments(schema)
    return out


def _values(values: tuple[str, ...]) -> str:
    return ", ".join(f"`{v}`" for v in values)


def argument_changes(before: dict[str, Argument], after: dict[str, Argument]) -> list[str]:
    """What changed in one tool's argument tree, each a phrase: arguments removed and added
    (an argument under one removed or added is not listed again), a type changed, required
    or no longer, an enum's values removed and added."""
    def top(paths: set[str]) -> list[str]:
        return sorted(p for p in paths if not any(p.startswith((q + ".", q + "[]")) for q in paths if q != p))

    out = [f"argument `{p}` removed" for p in top(set(before) - set(after))]
    out += [f"argument `{p}` added" + (" (required)" if after[p][1] else "") for p in top(set(after) - set(before))]
    for path in sorted(set(before) & set(after)):
        (kind0, req0, enum0), (kind1, req1, enum1) = before[path], after[path]
        if kind0 != kind1:
            out.append(f"argument `{path}` is now {kind1 or 'untyped'} (was {kind0 or 'untyped'})")
        if req0 != req1:
            out.append(f"argument `{path}` is {'now required' if req1 else 'no longer required'}")
        gone, new = [v for v in enum0 if v not in enum1], [v for v in enum1 if v not in enum0]
        if gone:
            out.append(f"argument `{path}` no longer takes {_values(tuple(gone))}")
        if new:
            out.append(f"argument `{path}` now takes {_values(tuple(new))}")
    return out


def spec_changes(before: dict[str, dict[str, Argument]], after: dict[str, dict[str, Argument]]) -> list[str]:
    """The tools gone or new between two sets of definitions, and what changed in the argument
    trees of the others, as list lines; a count where there were no definitions before
    (nothing to compare with)."""
    if not before and after:
        return [f"- first snapshot of {len(after)} tools; no comparison"]
    lines = [f"- `{name}`: withdrawn" for name in sorted(set(before) - set(after))]
    for name in sorted(set(before) & set(after)):
        lines += [f"- `{name}`: {change}" for change in argument_changes(before[name], after[name])]
    lines += [f"- `{name}`: new tool" for name in sorted(set(after) - set(before))]
    return lines


def conditional_lines(plain: dict[str, dict[str, Argument]], option: str,
                      with_before: dict[str, dict[str, Argument]],
                      with_after: dict[str, dict[str, Argument]]) -> list[str]:
    """The tools offered or changed only ``option`` (with_after, the definitions it adds or
    changes) as list lines, when they changed since the release before (with_before; or that
    release had none): each with what it adds over the plain definitions (``plain``, the same
    release's), then how they changed since that release (when it had them)."""
    if not with_after or with_before == with_after:
        return []
    lines = [f"- {option}:"]
    for name in sorted(with_after):
        if name not in plain:
            lines.append(f"  - `{name}`: offered only then")
        else:
            lines += [f"  - `{name}`: {change}" for change in argument_changes(plain[name], with_after[name])]
    if with_before:
        lines += [f"  {line}" for line in spec_changes(with_before, with_after)]
    return lines


def changes(tag: str, since: str | None) -> str:
    """The notes' sections above the versions table."""
    tagged = _git("rev-parse", "--verify", "--quiet", f"refs/tags/{tag}") is not None
    head = tag if tagged else "HEAD"
    since = since or previous_tag(tag)
    parts = ["## Removed, and what to call instead", ""]
    removed = removed_entries(tag, changelog.packages(), retired_removals(since, head) if since else [])
    # The package on a line of its own: an entry may start with a list or a heading-like lead.
    parts += [line for package, text in removed for line in (f"**{package}**", "", text, "")] or [
        "Nothing removed.", ""]
    parts += ["## Changed and fixed", ""]
    changed = changed_entries(tag, changelog.packages())
    for package in dict.fromkeys(package for package, _ in changed):
        parts += [f"**{package}**", "", *(f"- {line}" for p, line in changed if p == package), ""]
    if not changed:
        parts += ["Nothing else changed.", ""]
    parts += ["## Tool definitions that changed", ""]
    if since is None:
        parts += ["(no earlier release tag to compare with)", ""]
    else:
        parts += [f"Against {since}:", ""]
        for package, folder in SPECS.items():
            kind = KINDS.get(package)
            plain = specs_at(head, folder, kind)
            diff = spec_changes(specs_at(since, folder, kind), plain)
            for option, extra in CONDITIONAL.get(package, {}).items():
                diff += conditional_lines(plain, option, specs_at(since, extra, kind), specs_at(head, extra, kind))
            parts += [f"**{package}**", "", *(diff or ["- none"]), ""]
    parts += ["## Refused at this release, returning later", "",
              ("The tools refuse these calls as not supported yet (code `refused`, the form in "
               "`details.not_supported`); each refusal names a call that works instead (`try_call`) or "
               "lists what is supported (`valid_options`)."), ""]
    for package, said in release_refusals.listed().items():
        parts += [f"**{package}**", "", *([f"- {text}." for text in said] or ["- none"]), ""]
    parts += [("Other, rarer forms may be refused too; each such refusal names the form and its way out. "
                   "Each tool's SUPPORTED.md, linked below, is the full list.")]
    links = [f"[{Path(p).parts[1]}](https://github.com/{REPO}/blob/{tag if tagged else 'main'}/{p})"
             for p in SUPPORTED if (ROOT / p).exists()]
    parts += ["", "What each tool supports: " + ", ".join(links) + ".", ""]
    return "\n".join(parts) + "\n"


def notes(items: list[tuple[str, str]], new: set[str]) -> str:
    """The versions table, with where each distribution's files are (this release for those in
    ``new``, else an earlier one), then how to install."""
    rows = "\n".join(f"| {name} | {version} | {'this release' if name in new else 'an earlier release'} |"
                     for name, version in items)
    example = dict(items).get("docx-agent", "<version>")
    return f"""\
| Distribution | Version | Files from |
|---|---|---|
{rows}

This release carries the distributions whose version it raises; the others keep the files
of the release that first published their version. Every package needs Python 3.11 or later,
and on Linux glibc 2.28 or later. {LAST_FOR_OLDER} is the last release for older systems
([README](https://github.com/uvrt/ooxml#installing)).

Install from the package index, which
lists every release's files. uv takes these packages only from the index (they are not on
PyPI), so their names can never be taken from PyPI instead:

```
uv pip install --index {INDEX} docx-agent=={example}
```

With pip, `--extra-index-url` works too, but pip takes the highest version it finds on either index:

```
pip install --extra-index-url {INDEX} docx-agent=={example}
```
"""


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("tag")
    parser.add_argument("dist", nargs="?", type=Path)
    parser.add_argument("--since", help="the release to compare the tools' definitions with")
    parser.add_argument("--preview", action="store_true",
                        help="changelog fragments may still wait; the versions are those the release will set")
    parser.add_argument("--assets", type=Path,
                        help="link the raised distributions' files from DIST_DIR here (the release's files)")
    args = parser.parse_args(argv)
    if TAG_PATTERN.fullmatch(args.tag) and not args.preview:
        waiting = changelog.pending(changelog.packages())
        if waiting:
            print(f"changelog fragments not yet in CHANGELOG.md (run tools/changelog.py release {args.tag} "
                  "on a release branch first):\n  " + "\n  ".join(str(p.relative_to(ROOT)) for p in waiting),
                  file=sys.stderr)
            return 1
    preview = release_versions(args.since) if args.preview else None
    items = versions(preview)
    since = args.since or previous_tag(args.tag)
    new = raised(since) | set(preview or {})
    if args.dist is not None:
        missing = check(args.dist, items)
        if missing:
            print("missing from the release:\n  " + "\n  ".join(missing), file=sys.stderr)
            return 1
    if args.assets is not None:
        if args.dist is None:
            parser.error("--assets needs DIST_DIR")
        linked = link_assets(args.dist, items, new, args.assets)
        print(f"{len(linked)} files of {', '.join(sorted(new)) or 'no distribution'} in {args.assets}",
              file=sys.stderr)
    print(changes(args.tag, args.since) + notes(items, new), end="")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
