# What the siblings import

Back to the [README](../README.md).

The agents (pptx-agent, docx-agent, xlsx-agent) import these names from ooxml-edit, in
their `src`, `tests` and `tools` (docx2svg and ooxml-common import none). They are its surface across
repositories: their CI installs ooxml-edit from `main`, so renaming or removing one breaks
a sibling at its next run, not on the pull request that made the change.
`tests/test_public_api.py` lists the same names, each with the siblings that use it, and
fails when one is gone -- or when this page and that list disagree.

To rename one, keep the old name as an alias for one release (the test says who it is kept
for), and move the sibling to the new name. A sibling that starts importing a name
adds it here and to the test.

Each line is a module, then which siblings import what from it.

- `ooxml_edit.chunks` -- docx-agent: `chunk_file`, `file_changes`
- `ooxml_edit.convert` -- docx-agent, pptx-agent, xlsx-agent: `Converter`, `Describer`, `Embedded`, `LIMIT_SETTINGS`, `Media`, `PartReader`, `Picture`, `limits_of`
- `ooxml_edit.streams` -- docx-agent, pptx-agent, xlsx-agent: `EncryptedDocumentError`, `GridTile`, `Image`, `NotAPackageError`, `NotAWordPackageError`, `PackageLimitError`, `PackageStream`, `Prepared`, `PreparedTiles`, `Source`, `Tile`, `open_stream`
- `ooxml_edit.errors` -- docx-agent, xlsx-agent: `ArgumentError`; docx-agent: `UnitError`
- `ooxml_edit.tools` -- docx-agent, pptx-agent, xlsx-agent: `DocumentFormat`, `ToolError`, `ToolGroup`, `Toolbox`, `shared`; docx-agent, pptx-agent: `REVIEW`; docx-agent, xlsx-agent: `CORE`, `Dataset`, `DatasetEntry`; pptx-agent, xlsx-agent: `offered_by`; docx-agent: `ACCEPT`, `FolderCatalogue`, `LimitError`, `Limits`, `ROLES`, `Result`, `StateRefused`, `SubprocessPool`, `Tool`, `adapters`, `hosted`, `strict_problems`, `string`, `tool`; xlsx-agent: `prompts`
- `ooxml_edit.tools.adapters` -- docx-agent: `anthropic_problems`, `anthropic_strict_plan`, `anthropic_tool_result`, `openai_function_call_output`, `openai_problems`, `openai_strict_schema`, `results_for`, `to_anthropic`, `to_openai_chat`, `to_openai_responses`
- `ooxml_edit.tools.assets` -- docx-agent, pptx-agent: `FolderCatalogue`
- `ooxml_edit.tools.data` -- xlsx-agent: `LANGUAGES`, `LOCALES`, `PROMPT`, `TOOLS`
- `ooxml_edit.tools.datasets` -- xlsx-agent: `Dataset`, `DatasetEntry`
- `ooxml_edit.tools.hints` -- docx-agent: `tool_hints`
- `ooxml_edit.tools.hosted` -- docx-agent, pptx-agent, xlsx-agent: `host_tools`, `on_host`, `tool_of`, `tool_specs`; docx-agent: `HostResult`, `HostedSession`; xlsx-agent: `check_settings`, `tool_error`
- `ooxml_edit.tools.hosted_data` -- docx-agent: `HostDatasets`, `OtherValue`
- `ooxml_edit.tools.limits` -- xlsx-agent: `Limits`
- `ooxml_edit.tools.prompts` -- docx-agent, pptx-agent, xlsx-agent: `EDITOR`, `Fragment`, `bullet`, `either`, `fragment_problems`, `part`, `section`, `tools_named`; docx-agent: `CHANGER`
- `ooxml_edit.tools.results` -- docx-agent, xlsx-agent: `ToolError`
- `ooxml_edit.tools.schema` -- docx-agent: `CallError`, `example_arguments`, `is_path_name`, `subset_problems`, `validate_call`, `walk_properties`
- `ooxml_edit.tools.session` -- docx-agent: `Output`
