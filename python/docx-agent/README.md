# docx-agent

An AI-editable Word (`.docx`) layer: a model reads a document, changes it (optionally as
tracked changes), checks the pages and saves it, through tool calls. The counterpart of
[pptx-agent](../pptx-agent) for Word.

The document is held by the Rust core, reached through [ooxml-edit](../ooxml-edit)'s
`Toolbox`: it opens, edits, lays out, checks, renders and saves the document. docx-agent is
the Word tool layer on it (`docx_agent.tools`) and the live view (`docx_agent.liveview`).
There is no Python document API; everything goes through the tools.

To give a model the document as tool calls (Claude, or OpenAI's Responses and Chat
Completions APIs): [using the tools with a model provider](src/docx_agent/tools/README.md).

## Install

See [Installing](../../README.md#installing) in the repository README.

## Fonts

`check`, `render` and the live view lay the document out with the same engine as docx2svg,
measuring every glyph with the face Word uses. Which faces to install, the measured
substitutes and `OOXML_FONT_DIRS` are described once, in
[docx2svg's README](../docx2svg/README.md#fonts).

`check` (with `reflow`), `render` and `save_document` return the layout's **coverage**,
so a check that passed can be told apart from one that could not see everything: whether
the layout is complete, the blocks laid out, the faces substituted or missing, and what
was drawn as a placeholder or laid out by an approximate rule. docx2svg's README describes
the coverage once ([Coverage](../docx2svg/README.md#fonts)).

`check` with `layout` (or `min_size`, `styles`) measures the pages from that same layout --
text below a size by kind, direct formatting over the style with the call that clears it,
styles not in an allowed list, empty paragraphs used as space, keep-with-next paragraphs at
a page's foot, rows split across pages and header rows that do not repeat, table columns
that leave room beside one that wraps (with widths that fit), pictures and tables past the
margins, and the pages a reviewer cannot judge from the render -- as facts
with block ids and pages.
A Word toolbox is sent the shared tools with a document's parameters only: `check` has
`pages`, `include` (`validate`, `reflow`, `fields`, `layout`, `app`), `min_size` and
`styles`, and `find_text`, `replace_text` and `render` have no `slides` (ooxml-edit's
`Tool.kind_fields`), and `undo` no `scope`. A call that still passes a deck's parameter gets the answer it always
got (`render`'s and `check`'s `slides` read as `pages`, with a warning).

Refs (`$name`) live in the tools' session, not the document. Outside a call the application
reads them with `session.refs("d1")` (`{name: address}`, a copy) and finds the top-level
block holding one with `docx_agent.tools.block_of(session, "d1", "$intro")` or the blocks
between two with `blocks_between(session, "d1", "$intro", "$closing")`; a handler passes
its `call` instead (`block_of(call, "$intro")`).

The user's regional settings -- the separator a decimal tab stop aligns on, a chart's
decimal and thousands separators, the language of new chart text in a document that states
none, a new document's language and number separators -- are `Toolbox(locale=...)`, an `ooxml_common.locales.Locale`; en-US unless given, never the
server's own.

## Example

```python
from ooxml_edit.tools import Toolbox
from docx_agent.tools import FORMAT, GROUPS, TOOLS

with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as toolbox:
    session = toolbox.session()
    d1 = session.open(docx_bytes, name="agreement.docx")
    print(toolbox.dispatch(session, "word_read", {"doc": d1}).to_json())   # Markdown, an id before each block
    toolbox.dispatch(session, "word_set_text", {"doc": d1, "target": "p:3B212964",
                                                "text": "The supplier will host the portal for 36 months."})
    toolbox.dispatch(session, "save_document", {"doc": d1})
    for output in session.take_outputs():          # what save_document wrote, as bytes
        store(output.name, output.data)
```

A table or chart placed from a source by the tools (`from`) keeps where its values came
from in the saved file, in a custom XML item Word keeps.

More: [docs/tools.md](docs/tools.md).

## What is supported

- **Agent tools** (`docx_agent.tools`, on `ooxml_edit.tools`): the document through tool
  calls for a model; it never runs Python and never sees a path
  ([docs/tools.md](docs/tools.md)). What is supported and what is not:
  [SUPPORTED.md](src/docx_agent/tools/SUPPORTED.md); guidance for the application's
  thinking layer: [GUIDANCE.md](src/docx_agent/tools/GUIDANCE.md).
- **Converting a document to Markdown** (`docx_agent.convert`): a large document's body
  read where the file lies, with memory that does not grow with it
  ([docs/convert.md](docs/convert.md)).

## Memory on Linux

A document's undo history, read copy and layouts live in the process that opened it, and
its layouts in the toolbox's workers. `Session.close` lets go of all of it, in both, and
hands the freed pages back to the system (`malloc_trim` on glibc). Two settings matter for
an application that keeps running:

- **`MALLOC_ARENA_MAX=2`** for a process whose threads edit documents (several writers and
  readers on one document, a live view beside them). glibc gives each thread an arena of
  its own (up to eight per core) and keeps what is freed in each; with two the process
  stays smaller. Measured on a made-up 340-page report (0.1.x, CHANGELOG.md; 12 writers, 2 readers, a live view, about 160 edits, Python 3.15): the calling process
  peaked at 1.84 GB with glibc's default arenas (31 of them) and at 1.35 GB with
  `MALLOC_ARENA_MAX=2` (6). Set it in the environment before Python starts.
- **Close documents you are done with** (`session.close(doc)`). What a closed document
  leaves is the allocators' free space: Python's own (`pymalloc`) keeps a 1 MB arena while
  any object in it lives, so the process does not shrink back to where it started; it
  reuses that space for the next document.

## Testing against Word

The Microsoft Word oracle tests run locally only (macOS with Word) and skip elsewhere,
CI included.

## Documentation

- [docs/tools.md](docs/tools.md) -- the tool layer for a model
- [docs/convert.md](docs/convert.md) -- a document's body as Markdown, streamed
- [tools/README.md](src/docx_agent/tools/README.md), [SUPPORTED.md](src/docx_agent/tools/SUPPORTED.md), [GUIDANCE.md](src/docx_agent/tools/GUIDANCE.md) -- the agent tools
- [ROADMAP.md](ROADMAP.md) -- decisions and what Word was measured to write
- [CHANGELOG.md](CHANGELOG.md) -- what changed in each version
- [CONTRIBUTING.md](CONTRIBUTING.md) -- running the tests

## License

MIT, see [LICENSE](LICENSE). `tests/corpus/commonmark/` (examples of the CommonMark Spec)
is under CC BY-SA 4.0, and the third-party fixtures keep their own terms; each directory's
`PROVENANCE.md` says which.
