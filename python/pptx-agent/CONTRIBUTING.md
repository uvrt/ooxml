# Contributing

## Running the tests

With sibling checkouts next to this one, and the Rust core built into the environment
(`maturin develop` in `../ooxml-core`):

```bash
python3 -m venv .venv
.venv/bin/pip install -e ../ooxml-common -e ../ooxml-edit -e ../docx2svg -e ../docx-agent -e '.[dev]'
.venv/bin/python -m pytest -q
```

The suite holds the facade: the definitions a toolbox sends are pptx-agent 0.1.27's for every
provider (the frozen reference's, `crates/ooxml-oracle/frozen/pptx-agent/definitions`), every
fixture deck opens and saves on the Rust host byte for byte, every deck tool not served is
refused as not supported with nothing changed, and a toolbox holds decks beside Word documents.
What each tool does once served is proved against the frozen reference's streams by the gates
(`crates/ooxml-oracle/python/frozen_streams.py`), and against PowerPoint where the reference may
be wrong.

## What never goes into the repository

- **No Microsoft font file**, in any form, and no other font data beyond what a
  documented third-party fixture already carries.
- **No Office output**: no PDF or raster PowerPoint exported.
- **No third-party document** without a licence that allows redistribution, recorded in
  [tests/fixtures/README.md](tests/fixtures/README.md) or a `PROVENANCE.md` beside it.
- No API keys or other secrets.

## Pull requests

Open pull requests against `main`. CI runs the suite on Linux, Python 3.10 to 3.15.

## Versions

Note a change in a changelog fragment, `changes/<topic>.<kind>.md` (kind `added`,
`changed`, `fixed` or `removed`), never in [CHANGELOG.md](CHANGELOG.md): the release
writes the fragments into it (`tools/changelog.py` at the repository root; its README,
Development). The release sets `pyproject.toml`'s version and `pptx_agent.__version__`
with it (`tools/changelog.py check`).

## Dependencies

`pyproject.toml` names versions, never URLs, since PyPI refuses a distribution whose
dependencies name one. Each floor is the first version with what this package uses; what
each earlier version added is in that package's CHANGELOG.

- `ooxml-edit>=0.130.0`: the tool layer (`Toolbox`, the shared tools, the provider adapters)
  and the facade over the Rust host (`ooxml_edit.tools.hosted`: `tool_specs`, `tool_of`, one
  host per toolbox from every hosted format's settings).
- `ooxml-core>=0.13.0`: the Rust core (built from this repository's `crates/`, prebuilt wheels
  on GitHub Releases), which holds every deck and defines every deck tool. There is no Python
  path without it.
- `docx-agent` (`dev` extra): `tests/test_mixed.py`, a toolbox of decks and Word documents.
