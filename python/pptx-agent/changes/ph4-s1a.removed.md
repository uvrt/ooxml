- **The Python implementation of decks is gone** (Phase 4, S1). Every deck is held by the Rust core
  through ooxml-edit's `Toolbox`: it opens, holds, undoes and saves the deck, and runs every call of a
  deck tool. pptx-agent is `pptx_agent.tools`: `TOOLS`, `FORMAT`, `GROUPS`, `PROMPT`, `STRICT_FIRST`,
  `TOOL_HINTS`, `detect` and `deck_format`. The tools' definitions are unchanged, for every provider.
  - Removed: the `Document` API and everything under it -- `pptx_agent.Document`, `Slide`, `Shape`
    and the rest of the package's top level, `pptx_agent.core`, `pptx_agent.oxml`, `pptx_agent.edit`,
    `pptx_agent.outline`, `pptx_agent.fullstate` and `pptx_agent.validate` -- with the Python tool
    handlers in `pptx_agent.tools`.
  - Every deck tool, `new_document` of a deck, and the shared tools on a deck (`describe`,
    `find_text`, `replace_text`, `render`, `check`, `save_document`, `set_properties`, `edit_chart`,
    `edit_smartart`, `style_by_value`) answer `refused`: `details.not_supported` names the tool and
    its action (`"ppt_manage_slides move on a deck"`), and nothing changes. `open_document`,
    `close_document`, `read_blob`, `undo` and the application's `session.save(doc)` are served; a
    deck saves every part as the file stored it.
  - `deck_format(assets=...)` takes the catalogue as a folder's path or an `ooxml_edit`
    `FolderCatalogue` (the Rust core reads it), no longer any object with `search` and `get`.
  - The `render` and `png` extras, and the dependencies on lxml, markdown-it-py, mdit-py-plugins,
    ooxml-common and pptx2svg, are gone.

  Instead: the tools, through `ooxml_edit.tools.Toolbox` with `pptx_agent.tools`' `TOOLS` and `FORMAT`.
