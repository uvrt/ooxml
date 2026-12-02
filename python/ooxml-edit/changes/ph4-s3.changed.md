- **Workbooks are held by the Rust host** (Phase 4, S3). A toolbox with xlsx-agent's format runs on
  the Rust host as one with docx-agent's or pptx-agent's does, so a toolbox of workbooks, decks and
  Word documents holds them all in Rust. The Python host of workbooks and its values channel are
  gone: `HostedSession` holds no Python document (`adopt` is refused), `host_held_kinds` and the
  `held`/`format_tools` host settings are removed, and a toolbox holding a hosted format beside a
  format held in Python is refused (`ValueError`), naming the Python-held format.
