- `FolderCatalogue.index`: the index file it read, so docx-agent's Rust host reads the same folder
  and index (`docx_format(assets=FolderCatalogue(...))`). `hosted.tool_specs(kind, assets=True)`
  gives the definitions with an asset catalogue (the placing tool's `asset`, and the search tool).
