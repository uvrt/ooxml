- The shared `batch` takes `detail` (`short`, `full`) for decks, whose batches answer short by default (see pptx-agent). Its
  definition for documents and workbooks is unchanged. `Result.summary`, `created`, `changed`, `removed` and `checks`
  are the whole reply's in any case; `to_json()`, `to_text()` and `data` are what the model reads. docs/TOOLS.md, "Refs and batches".
