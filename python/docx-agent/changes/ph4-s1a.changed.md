- `docx_agent.tools.hosting.WordHosting` gives its settings (`settings()`) and its `kind` to
  ooxml-edit's one host per toolbox (`ooxml_edit.tools.hosted.HostMakers`), which every hosted
  format's settings make; it no longer makes the host itself (`make`, `held_kinds` and `refused` are
  gone). `docx_agent.tools.specs.tool_of` is ooxml-edit's `tool_of` with Word's place aliases. The
  replies are unchanged.
