# ooxml-edit

The format-neutral half of an Office Open XML *editor*: the OPC package read and written
back losslessly, parts added, copied, removed and reaped, schema-ordered insertion, undo and
redo with batches. What a `.pptx`, a `.docx` and an `.xlsx` editor all need, and nothing any one of them needs alone.

Depends on **lxml** and **[ooxml-common](../ooxml-common)** (standard library only: the
reading of number format codes, the measured date names and the locale that every library
shares).

> A part that was never parsed is written back as the exact bytes that were read.

## Install

See [Installing](../../README.md#installing) in the repository README. From a checkout,
`pip install -e '.[dev]'` adds pytest.

## Example

```python
from ooxml_edit.history import History
from ooxml_edit.opc import OpcPackage
from ooxml_edit.xml import make, append_in_order, register_child_order, register_namespaces

register_namespaces({"my": "urn:example:my-format"})
register_child_order({"my:props": ("my:name", ("my:item", "my:note"), "my:extLst")})

package = OpcPackage.open("in.zip")
history = History(package)

part = package.main_document_part()
history.checkpoint()                      # before every mutation
append_in_order(package.tree(part), make("my:item", val="1"))
package.mark_dirty(part)

history.undo()                            # the original bytes again
package.save("out.zip")
```

## What it covers

- **Core** (`ooxml_edit.opc`, `.xml`, `.history`, `.provenance`, `.dates`, `.errors`):
  lossless OPC packages, parts and relationships, safe removal (`release`/`reap`), embedded
  packages, schema-ordered insertion, undo/redo with batches and versions, the record of
  where placed values came from, and date patterns in measured month names.
  See [docs/CORE.md](docs/CORE.md).
- **`ooxml_edit.tools`** (optional): the plumbing of an agent tool layer -- the
  `Toolbox` and its sessions, tool definitions for the Anthropic and OpenAI APIs, refs and
  batches. A format whose documents the Rust core holds (Word) is served through it, so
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

The tests build the small packages they need (`tests/synthetic.py`); no
Office document is committed here. `tests/test_public_api.py` holds the names the
agents import from here ([docs/USED-BY.md](docs/USED-BY.md)), so a rename fails here
first. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

MIT; see [LICENSE](LICENSE).
