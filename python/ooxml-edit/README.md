# ooxml-edit

The format-neutral half of the OOXML agents: the plumbing of their tool layer (the
`Toolbox`, sessions, tool definitions for the Anthropic and OpenAI APIs, refs, batches and
the facade to the Rust host that holds every document), and what every format reads the
same way. What a `.pptx`, a `.docx` and an `.xlsx` agent all need, and nothing any one of
them needs alone.

Depends on **ooxml-core** (the Rust host: the package, its XML, undo and save) and
**[ooxml-common](../ooxml-common)** (standard library only: the reading of number format
codes, the measured date names and the locale that every library shares).

## Install

See [Installing](../../README.md#installing) in the repository README. From a checkout,
`pip install -e '.[dev]'` adds pytest.

## What it covers

- **Core** (`ooxml_edit.provenance`, `.dates`, `.errors`, `.contrast`, `.chunks`): the
  record of where placed values came from, date patterns in measured month names, the
  libraries' refusals, contrast, and a saved file's chunks for a co-authoring host.
  See [docs/CORE.md](docs/CORE.md).
- **`ooxml_edit.tools`**: the plumbing of an agent tool layer -- the
  `Toolbox` and its sessions, tool definitions for the Anthropic and OpenAI APIs, refs and
  batches. Every format's documents are held by the Rust core and served through it, so
  applications reach the core only through this facade.
  See [docs/TOOLS.md](docs/TOOLS.md) and [docs/TOOLS-ROADMAP.md](docs/TOOLS-ROADMAP.md).

Not in it: any one format's vocabulary in the core (no PresentationML, WordprocessingML or
SpreadsheetML outside the optional subpackages -- `tests/test_neutrality.py` checks this), rendering (that is
[ooxml-common](../ooxml-common)'s), and any one format's tools.
Why, and how it relates to ooxml-common: [docs/DESIGN.md](docs/DESIGN.md).

## Changes

[CHANGELOG.md](CHANGELOG.md). The version is in `pyproject.toml`.

## Tests

```sh
python -m pytest -q
python -m pytest -m provider     # online checks; need ANTHROPIC_API_KEY (and
                                 # ANTHROPIC_WORKSPACE_ID for a key without a workspace)
```

No Office document is committed here. `tests/test_public_api.py` holds the names the
agents import from here ([docs/USED-BY.md](docs/USED-BY.md)), so a rename fails here
first. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

MIT; see [LICENSE](LICENSE).
