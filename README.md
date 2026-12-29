# ooxml

Reading, laying out, rendering and editing Office Open XML documents (Word, PowerPoint,
Excel), in one repository: a Rust core (a Cargo workspace, `crates/`) and the Python
packages built on it (`python/`).

## Packages

Each package lives under `python/<package>/` with its own `pyproject.toml` (its version
and dependencies), `CHANGELOG.md` (what changed in each version) and tests.

| Distribution | Import | What it is |
|---|---|---|
| docx-agent | `docx_agent` | tools for reading and editing Word documents, for a model |
| pptx-agent | `pptx_agent` | tools for reading and editing PowerPoint decks, for a model |
| xlsx-agent | `xlsx_agent` | tools for reading, querying and editing Excel workbooks, for a model |
| ooxml-edit | `ooxml_edit` | the editing layer and the tool plumbing (`Toolbox`, sessions) the agents share |
| docx2svg | `docx2svg` | Word documents to SVG and PNG, page by page |
| ooxml-common | `ooxml_common` | what the Python packages share: regional settings (`Locale`), the font bundle's folder, units |
| ooxml-core | `ooxml_core` | internal: the Rust core as a Python module. Reach it through ooxml-edit's `Toolbox` and docx2svg; never import it directly |
| ooxml-fonts | `ooxml_fonts` | the open fonts (OFL) slides are drawn with, a dependency of ooxml-core |

What each part owns and how they fit together is in the
[architecture](docs/architecture/README.md). Each package's `CHANGELOG.md` records when a change shipped.

## Installing

Prebuilt packages are on this repository's
[GitHub Releases](https://github.com/uvrt/ooxml/releases), not on PyPI. Each release is
tagged with its date, `v<YYYY>.<MM>.<DD>` (`.<N>` for a second one that day). It carries a
wheel and an sdist of each package whose version it raises, and its notes list every
package's version. Every package needs Python 3.11 or later.

ooxml-core has prebuilt wheels for Linux only, x86_64 and aarch64, on glibc 2.28 or later
(Debian 10, Ubuntu 20.04, RHEL 8). Elsewhere, as on macOS, pip builds it from its sdist.
That takes minutes, and when `cargo` is missing the build downloads a Rust toolchain by
itself.

v2026.12.25.2 is the last release for Python 3.10 and for a glibc from 2.17 to 2.27. On
Python 3.10, pip and uv take the newest version that still allows it. On an older glibc the
build of ooxml-core stops with a message. This installs the newest version that has a wheel
for that system:

```
pip install --only-binary ooxml-core --extra-index-url https://uvrt.github.io/ooxml/simple/ docx-agent
```

The newest release comes from the package index, one fixed address that lists every
release's files. Prefer uv: it takes a package from the first index that has it, so these
names can never be taken from PyPI instead (dependency confusion):

```
uv pip install --index https://uvrt.github.io/ooxml/simple/ docx-agent
```

With pip, `--extra-index-url` works too. But pip takes the highest version it finds on
either index:

```
pip install --extra-index-url https://uvrt.github.io/ooxml/simple/ docx-agent
```

To pin a release, give the version with `==`, for example `docx-agent==<version>`. Each
release's notes list its versions. A package's extras (`[png]` and others) are listed in
its `pyproject.toml`.

From a checkout, install what you need from `python/`, dependencies first. For example:
`pip install ./python/ooxml-common ./python/ooxml-core ./python/ooxml-edit ./python/docx2svg -e ./python/docx-agent[dev]`.

## Development

- **Tests.** Rust: `cargo test --workspace`. A Python package: `cd python/<package> &&
  python -m pytest`.
- **Building one format.** `slides`, `word` and `sheets` are features of `ooxml-oracle`, all on by
  default. With one alone the other formats are not compiled.
  - A format's tests: `cargo test -p ooxml-oracle --no-default-features --features slides --test integration`.
    What goes from one format to another needs both: `--features slides,sheets`.
  - A program run over many files: `cargo run --profile lane -p ooxml-oracle --no-default-features --features slides -- <command>`.
    `lane` is optimised, but quick to build again after an edit.
  - A speed number: `--release`, never `--profile lane`.
- **CI.** `tools/ci.py` decides which packages and Rust jobs a change runs, and on which
  platforms and Pythons. Its docstring explains the rules, and
  `python tools/ci.py affected <paths>` shows what a change selects. The workflows are in
  `.github/workflows/`. The end-to-end gates (`gates.yml`, `tools/gates.py`) run nightly
  and by hand on a commit, given by its full sha.
- **Changelogs.** A pull request never edits a `CHANGELOG.md` and never raises a version.
  It adds a fragment, `python/<package>/changes/<topic>.<kind>.md`, and the release writes
  the fragments into the changelog. The rules are in the docstring of `tools/changelog.py`.
- **Releases.** On a branch `release/<tag>` from main, run
  `python tools/changelog.py release <tag>`. It sets each version from the fragments
  waiting and writes the changelogs. Merge that pull request, then tag the merge commit.
  The tag's workflow (`release.yml`) builds every package, publishes the release and the
  package index, and writes the notes (`tools/release_notes.py`, `tools/release_refusals.py`).

## Writing these docs

To keep the docs true without upkeep:

- **No version numbers, release dates or progress ("not yet", "since 0.2", "phase N is
  under way") in a README.** Versions are in `pyproject.toml`, and changes in
  `CHANGELOG.md`.
- **Each fact has one home, and other docs link to it.** Installing is here. CI is
  `tools/ci.py`. The release process is `tools/changelog.py`. Fonts for Word layout are in
  docx2svg's README. A generator of measured or compiled data lives in `tools/` of the
  crate whose data it writes (`crates/ooxml-fonts/tools`, `crates/ooxml-drawingml/tools`),
  and its docstring says how to run it. The measured tables those data files are written
  from are in [tools/office-tables](tools/office-tables/README.md).
- **A package README says what the package is and what it is for, with an example.** What
  it supports in detail goes in its `SUPPORTED.md` or `docs/`, next to the tests that
  check it.
- **Measurements carry what they were measured on** (a version, a date or a document),
  so they stay true as a record.

## History

Each package came in from its former repository with a merge commit
(`Import <package> at <sha> with its history`), which leaves the old commits as they were.
The old history is that merge's second parent, with the paths as they were then:

```
git log --oneline <import-merge>^2            # the package's history before the import
git log --oneline -- python/<package>         # its history since
```

`tools/sync-from-old.sh <package>` brings in a fix that landed in an old repository, again
as a merge commit.

## Architecture

The design of the shared Rust core, with Python as a thin layer, and the decisions behind
it: [docs/architecture/README.md](docs/architecture/README.md) and its
[decision records](docs/architecture/decisions/README.md).
