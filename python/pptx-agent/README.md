# pptx-agent

PowerPoint (`.pptx`) decks for a model: it reads a deck, changes it and saves it, through tool
calls. The counterpart of [docx-agent](../docx-agent) for decks.

The deck is held by the Rust core, reached through [ooxml-edit](../ooxml-edit)'s `Toolbox`: it
opens, holds, undoes and saves the deck, and runs every call of a deck tool. pptx-agent is the
deck tool layer on it (`pptx_agent.tools`): the tools' definitions, the format and its settings.
There is no Python deck API; everything goes through the tools.

To give a model the deck as tool calls (Claude, or OpenAI's Responses and Chat Completions
APIs): [using the tools with a model provider](src/pptx_agent/tools/README.md). What the tools
serve for decks: [SUPPORTED.md](src/pptx_agent/tools/SUPPORTED.md).

## Install

See [Installing](../../README.md#installing) in the repository README.

## Example

```python
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS

with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as toolbox:
    session = toolbox.session()
    d1 = session.open(deck_bytes, name="q3-review.pptx")
    tools = toolbox.definitions("anthropic")             # what the model is sent
    result = toolbox.dispatch(session, "describe", {"doc": d1})
    saved = session.save(d1).data                        # the deck's bytes
```

A toolbox holds decks beside Word documents (docx-agent's `TOOLS` and `FORMAT` with these): one
Rust host holds both. The application's own settings of the format -- a minimum text size, a
minimum contrast, an asset catalogue of icons and logos -- are `deck_format(min_text_size=...,
min_contrast=..., assets=...)`, never tool arguments.

## Documentation

- [tools/README.md](src/pptx_agent/tools/README.md), [SUPPORTED.md](src/pptx_agent/tools/SUPPORTED.md), [GUIDANCE.md](src/pptx_agent/tools/GUIDANCE.md) -- the agent tools
- [docs/convert.md](docs/convert.md) -- a deck's slides as Markdown, a slide at a time (`pptx_agent.convert`)
- [docs/liveview.md](docs/liveview.md) -- a deck's live view: the changes feed and its client
- [docs/redline.md](docs/redline.md) -- a deck's redline: hidden copies of its changed slides, written as it is saved
- [ROADMAP.md](ROADMAP.md) -- what was planned and measured for decks
- [CHANGELOG.md](CHANGELOG.md) -- what changed in each version
- [CONTRIBUTING.md](CONTRIBUTING.md) -- running the tests

## License

MIT, see [LICENSE](LICENSE). Six sample decks in `tests/fixtures/` come from
[pptx-glimpse](https://github.com/hirokisakabe/pptx-glimpse) (MIT) and are not covered by
it; see [tests/fixtures/README.md](tests/fixtures/README.md).
