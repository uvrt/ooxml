- The core's `Host` holds workbooks itself (`workbook=`: xlsx-agent's `format(...)` settings as
  JSON, checked for their form), and a session takes its own workbook settings
  (`HostSession.set_workbook_settings`: declared tables and write policies). `check_workbook_settings`
  checks either for its form. The application's own host's documents are gone from the core:
  `Host.held_kinds`, `HostSession.hold` and `held_moved`, the `held` and `format_tools` settings, and
  `HostSession.call`'s `held`, `holding` and `merges` keywords are removed.
- A call that reads a workbook's table -- its rows (`from`), one of its values (`{{t:...}}`), or the
  tables a check of numbers compares with -- is refused as not supported until workbook sources are
  served; a table that cannot be read for another reason is noted as before. A table or name the
  workbook does not have is `not_found`, naming the ones it has, so a call naming its own document's
  table is told so as before.
- A source refused because its document takes no such address (`from: "d1/t:Stock"` of a Word
  document) offers the sources there are -- the session's datasets and the open documents' tables --
  in place of no option at all.
