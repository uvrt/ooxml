# Tools for an agent

`docx_agent.tools` gives a model a Word document as tool calls on the Rust host (which holds the
document: docx-agent 0.2.0 has no Python view), for the tool layer
in [`ooxml-edit`](https://github.com/uvrt/ooxml-edit) (`ooxml_edit.tools`, 0.4 or later): the
model never runs Python and never sees a path. The application opens documents from bytes,
registers other inputs (a template, Markdown, an image) as blobs, sends the definitions to
Claude (or, through the same canonical schemas, OpenAI) and runs the calls:

```python
from ooxml_edit.tools import Toolbox
from docx_agent.tools import FORMAT, GROUPS, TOOLS

with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as toolbox:
    session = toolbox.session(clock=my_clock)          # dates written come from here
    d1 = session.open(docx_bytes, name="agreement.docx")
    tools = toolbox.definitions("anthropic")   # core loaded, the rest by tool search (the default)
    system = toolbox.system_prompt(extra=my_guidance)  # mechanics only; house style is yours
    result = toolbox.dispatch(session, "describe", {"doc": d1})
    for output in session.take_outputs():              # what save_document wrote, as bytes
        store(output.name, output.data)
```

- **The tools:** the Word handlers of the shared tools (`open_document`, `new_document`,
  `save_document`, `undo`, `describe`, `find_text`, `replace_text`, `render`, `check`,
  charts, properties, `close_document`, `read_blob`, `batch`) and 27 Word tools:
  `word_read` (Markdown with ids,
  paged: only the page asked for is read, and the last page's `total` is the Markdown's
  length in characters), `word_set_text`, `word_insert_text`, `word_delete`, `word_insert_markdown`,
  `word_format` (every run and paragraph property, in points; or the look of a given paragraph, `like`: its style, list level, indents and keeps), tracking mode, tracked
  changes (list, accept, reject), comments, moving and copying sections, sections, headers
  and footers, fields and the TOC, notes, links, lists, styles (a table style's formatting per Table Design region, `regions`), tables (a new one is Markdown,
  through `word_insert_markdown` -- in another table's frame with `like` that table -- or a dataset's or another document's table's rows with its
  `from`, as `word_edit_table`'s `set_cells` takes them, and kept in step with one by key with its `sync` (keys spelled differently -- `K7-12.3` / `k7_12_03` -- matched with `loose`: case, spacing, the separators `. - _ /` between runs and leading zeros aside, as `ooxml_edit.tools.loose_key` documents; or paired with `match`. xlsx-agent's filter `loose` is a smaller rule for text, white space and case only); one text field of one row as its Markdown, `from: d:<id>/#12/<column>`), pictures and other drawings, content controls and the
  compatibility mode; a template's design facts (`word_design_facts`; every declared style resolved with `include: ["declared_styles"]`, paged); blocks compared with a sample block, the fixes as calls (`word_compare_blocks`); copies made to follow a revised sample in one call, with a preview and per copy what could not follow, why and its kind (`own`, `changed_by_copy`, `structure`; `report: "actionable"` leaves the copies' own out) (`word_follow_sample`). Core: `describe`, `word_read`, `word_set_text` and the shared core;
  the rest load on demand in five groups. What is supported and what is not:
  [SUPPORTED.md](../src/docx_agent/tools/SUPPORTED.md); for the application's thinking layer:
  [GUIDANCE.md](../src/docx_agent/tools/GUIDANCE.md).
- **Ids are durable from the first read** (stamp on open): every paragraph, table and row has
  one (`p:<paraId>`, `t:<paraId>`, `tr:<paraId>`, prefixed with its story outside the body),
  given in memory when the document is opened where the file has none, and written with the
  first edit. Names by place (`p@body/3`, `t:X/r1`, `p:X#1`, `s@body/3`) are not given and are
  refused (`invalid_arguments`) with the way on: read the ids first (`word_inspect` or
  `word_read`). A reply's `renamed` lists only a command's own renames.
- **`word_inspect` takes `detail` and `cursor`** (round 70): `detail: "outline"` gives each
  block's id, style, construct and level and the first 48 characters of its text (a table's
  `shape`, rows and columns; a content control with its blocks' outlines), nothing of its
  formatting -- a tenth to a fifth of the full reply on a long report; `full`, the default,
  is the reply as before. With `cursor` the reply is paged: `""` asks for the first page,
  each page holds whole top-level blocks within the reply's budget, with the styles,
  notes, comments and revisions they reference, its `total` the blocks there are and
  `next_cursor` the next page's. The pages joined are the reply unpaged. The body or a
  span of blocks is read a page at a time (only the blocks the page holds, so each page
  costs about the same wherever it is); a section, a cell, a text range or a notes part
  is read whole on each call and then paged. A cursor is of the target and the version it
  was given for: another version's is refused (`refused`, with the first page's call). Without `cursor` the reply is whole, as before;
  one over the budget is cut by the envelope, whose `try_call` is now the paged call.
- **Every changing call** is one undo step (all of a `batch` is one: a failing op is skipped
  with its error and the rest apply; `atomic: true` for all or none), written as tracked
  changes while `word_set_tracking` is on, and returns `checks`: the validation delta
  against the document as opened and, once the document was laid out, the pages the change
  reflowed (for 20 pages or fewer; beyond, `check` reports them).
- **`check` (with `reflow`), `render` and `save_document` return `coverage`**: how much
  the layout covers. `complete` is false when a block, a header or footer, or a face
  could not be laid out. Coverage also gives the stop and the faces substituted with open
  ones. A check on a partial layout is not a passed check.
- **`check` and `render` take `range`** (round 35): one or several blocks, spans
  (`p:A..t:B`), cells or sections; `check` reports the facts about those blocks on the
  pages they fall on, the problems found in them and each range's pages, `render` draws
  those pages; each range of whole blocks says whether it is on one page (`one_page`),
  set to stay so (`kept`, as `word_format` `keep_together` keeps a span), where it breaks
  and the call that keeps it -- with what that call does, laid out (round 40, `if_kept`:
  where the range then starts, how much of the page before it is left blank, the page
  count and the page what follows starts on, now and then); a kept range that starts a page
  because of its keep says what releasing it gives (`if_released`, with that call). Each
  range is tried alone, at most four a check (`effect_left_out` past them). **`check` takes `copies`**: each copy (a block or span) compared with the
  reference it was made from, here or in another open document -- whether it follows,
  what differs with its fix and kind, where the reference's example text is still in it,
  and one `word_follow_sample` call per reference to make the copies follow. Each list item
  and paragraph is also compared as Word applies it (round 42): its list level, its label
  (`list_format`, e.g. `bullet •` beside `bullet –`), where its numbering starts
  (`list_numbering`: `continues`, `starts at 3` -- compared only where the sample's own
  numbered list begins inside the sample; a heading numbered by the outline, or a list that
  runs on from before the sample, compares by level and label alone, round 43), its indents and its keeps and widow
  control, with the `word_lists` or `word_format` call that fixes each (`list_fix`: every
  copy's list calls together); two items that look the same never differ. A comparison
  is kept while neither side's blocks, nor the list items before them, change. Where one
  numbered list is meant to count on through the copies of a sample (1-2 in the first,
  3-4 in the next: rare, and never inferred -- in Word's XML it looks the same as a copy
  that should have begun again), say so on each copy: `"lists": "run_on"` (round 43;
  `sample`, the default, numbers each copy as its sample shows). The copies of one
  reference stated so are a run, in document order: its first numbers as the sample, each
  later one goes on from the copy before it in the same list (`runs_on_from` names it). A
  copy that restarts, or starts a list of its own, is `list_numbering` `starts at 1`
  against `runs on`, fixed by `word_lists` `continue` with `join` (a paragraph of the
  list to go on from) -- never a restart; no restart is offered inside a running list.
  Name the whole run in one check (a run of one copy is said in `note`):

  ```json
  {"tool": "check", "doc": "d1", "include": [], "copies": [
    {"blocks": "p:1A..p:2B", "reference": {"doc": "d2", "block": "p:9..p:C"}, "lists": "run_on"},
    {"blocks": "p:3C..p:4D", "reference": {"doc": "d2", "block": "p:9..p:C"}, "lists": "run_on"}]}
  ```
- **`render` takes `fast`** (round 39): while building, a page for about a third of the CPU:
  the same layout and page breaks, the text drawn as outlines in one raster pass, the
  pixels approximate along glyph edges. The result says so (`"approximate": ["pixels"]`,
  `approximate_pages`, labels `page 3 (approximate)`); render without `fast` for the exact
  image (a review's, a final one). A page whose exact image is held is returned exact.
- **Text is spaced as its language wants** (round 35): what a call writes in French gets a
  no-break space before `: ; ! ?` and inside `« »` (measured in Word: an ordinary space lets
  the mark start the next line), and the result says how many; text already there is not
  changed. `check`'s `punctuation_spacing` lists what is left, and the spaces English,
  German, Dutch, Spanish, Italian and Portuguese proofing flags, with `replace_text` fixes.
  `docx_format(typography=False)` turns the writing off.
- **Layout, validation and each version's passes are the Rust session's** (0.2.0). The Python switches of 0.1 (`DOCX_AGENT_LAYOUT_MEMORY`, `DOCX_AGENT_INCREMENTAL`, `DOCX_AGENT_FULL_VALIDATE`,
  `DOCX_AGENT_DRAFTS`, `DOCX_AGENT_VALIDATE_STATS`) are gone with the code they switched.
- **Saving refuses new validation problems**; only the application may allow them
  (`Toolbox(allow_new_problems=True)`). Check before save: every `check` carries
  `validation` (ooxml-edit 0.111.0, round 53) -- the problems the save would refuse as new,
  the count the document opened with -- over the whole document, whatever its `include` or
  `range` (a scoped `validate` names only the range's and counts the rest `elsewhere`);
  `validate`'s delta and the call's `checks` read the same comparison, kept per version. `save_document` with `clean: true` takes out of
  the file saved what Word keeps but never draws -- orphaned parts (`[trash]/0000.dat`, a
  part nothing reaches), every `w:rsid*` attribute and settings' rsid list, webSettings'
  pasted web divisions (unless one sets a margin or a border), an external
  `attachedTemplate` -- and reports each kind's count and bytes and the file's sizes as
  `cleaned`; the document in the session is unchanged.
- **Every result's `touched`** (the application's, never in what the model reads) names
  what the call changed: a body change by its **heading section** --
  `{"doc", "part": "word/document.xml", "heading": "p:301", "level": 2, "blocks":
  ["p:301", "t:7"]}`, the innermost heading before each changed block and the first and
  last block of the section it owns (`heading: null, level: 0` before the first heading)
  -- every other part as `{"doc", "part"}` (`docx_agent.tools.touched`). Pages are not
  named: which pages moved is known only from a new layout; render after the change and
  compare the pages' images by content instead.
- **Every result's `changed_parts`** (the application's too, beside `touched`) lists the
  zip parts the call changed, `{"doc": "d1", "part": "word/document.xml"}` each, by name:
  the parts the Rust store's commit changed (the step's versions compared by identity, not
  a diff). A co-authoring client uploads those after the call and checks an incoming
  change against them. `docProps/app.xml` is the save's: a save writes Word's measured
  page, line, word and character counts there when they changed, and leaves the part as
  read when they did not. A save copies every entry whose bytes did not change as it read it, byte for byte -- its local header, data, data descriptor if it has one, and central directory record -- so a deck, workbook or document saved without an edit is the bytes it was opened from, and each saved entry keeps its MS-FSSHTTPD chunk signature; entries keep their order, and a part written anew has no data descriptor and no ZIP64 record where no size needs one.

`tests/goldens/transcripts` hold the end-to-end trial's Word tasks done with the tools alone,
and w10-w13 (a board pack from five reports, a contract form, a picture with alt text, a
legacy document tidied);
`tests/test_tools_goldens.py` replays them to byte-identical outputs that pass the trial's
own checks (where Office's faces are installed; elsewhere it compares every result less what
the layout measures, CONTRIBUTING.md "Golden transcripts"), and the Word-oracle suite (`crates/ooxml-oracle/word/suite`, `pytest -m word`) has Word open each.
