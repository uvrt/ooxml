# Using the deck tools with a model provider

The tools in `pptx_agent.tools` are defined once, in a provider-neutral canonical schema
([`ooxml_edit.tools`](https://github.com/uvrt/ooxml-edit/blob/main/docs/TOOLS.md)). A
`Toolbox` turns them into each provider's definitions, runs the model's calls with
`toolbox.dispatch(session, name, arguments)`, and turns the results back into that
provider's messages. What the tools do: [SUPPORTED.md](SUPPORTED.md); how to use the facts
they return: [GUIDANCE.md](GUIDANCE.md).

| Call | Sends |
| --- | --- |
| `definitions("anthropic")` | every tool, strict on as many as Claude's limits allow (writing tools first); the non-core groups deferred behind the BM25 tool-search tool, `cache_control` on the last core tool |
| `definitions("openai-responses")` | the Responses API (GPT-6): the core as functions, each other group a deferred `namespace`, and `tool_search` |
| `definitions("openai-chat", groups=[...])` | Chat Completions, which has no tool search: the core and the groups named; `toolbox.allowed_tools([...], provider="openai-chat")` narrows a turn's calls without changing `tools` |

**Status.** This repository's own model trials ran on Claude. A production user ran these
tools live on Azure OpenAI's Responses API (October 2026: the default
`definitions("openai-responses")`, `store=False` with
`include=["reasoning.encrypted_content"]`, images in the outputs and in a user message), and
every task completed with the loop below as written. `items += response.output` passes the
reasoning items (with their `encrypted_content`) and a hosted tool search's
`tool_search_call` / `tool_search_output` back as they came; only `function_call` items are
dispatched, by their bare `name` (a deferred tool's group arrives separately, as
`namespace`). The OpenAI definitions and results are also checked offline against OpenAI's
documented rules (`ooxml_edit.tools.adapters.openai_problems`, `openai_input_problems`, and
ooxml-edit's Responses round-trip test). Chat Completions has not been run live.

## Groups

| Group | Tools |
| --- | --- |
| `core` (always loaded) | `open_document`, `new_document`, `save_document`, `undo`, `find_text`, `replace_text`, `render`, `check`, `describe`, `ppt_read_slides`, `ppt_set_text`, `ppt_set_shape`, `batch`, `read_batch` |
| `shared_misc` | `close_document`, `read_blob`, `set_properties`, `edit_chart`, `edit_smartart`, `style_by_value` |
| `ppt_text` | `ppt_format_text`: runs, paragraphs, frames, table cells, a whole table or a row or column |
| `ppt_graphics` | `ppt_add_shape`, `ppt_tiles`, `ppt_add_svg`, `ppt_add_connector`, `ppt_arrange`, `ppt_design_facts` |
| `ppt_objects` | `ppt_add_picture`, `ppt_add_table`, `ppt_edit_table`; `ppt_find_asset` with an asset catalogue configured |
| `ppt_review` | `ppt_comments` |
| `ppt_slides` | `ppt_add_slide`, `ppt_draft_slides`, `ppt_manage_slides`, `ppt_set_theme`, `ppt_edit_master`, `ppt_compare_slides`, `ppt_follow_sample` |

## Setup (every provider)

```python
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS

toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS)   # toolbox.close() when done
session = toolbox.session()
session.open(deck_bytes, name="q3-review.pptx")             # the model calls it "d1"
system = toolbox.system_prompt(extra=HOUSE_RULES)          # your guidance after the tools'
task = "In d1, make the title of slide 1 read 'Q3 review', then save it as q3.pptx."
```

If you send an agent only some of the tools, give `system_prompt(tools=[...])` the same ones: it then names no
other (TOOLS.md, "The prompt follows the tools").

**Your own fonts.** Faces kept in a folder of the application's own (licensed fonts the
system does not search) are named once, as configuration -- never by the model:

```python
toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, font_dirs=["/srv/app/fonts"])
session = toolbox.session()                          # the toolbox's folders
other = toolbox.session(font_dirs=["/srv/b/fonts"])  # or a session's own
```

Every render and every measurement of text -- `check`'s fit,
overflow and near-wrap, a table's row heights, the facts each changing call and
`save_document` return, the design facts -- then finds those faces: a family's regular and
bold, and each weight by its own name (`Open Sans Light`, `Semibold` or `SemiBold`), from a file
of its own or a variable font. Your file of a face goes before the font package's copy of it, face
by face: with only the regular in your folder, the bold is still the package's. Fonts that are only
installed on the computer are not used. Where neither has a face, `render` and `check` say in one
line what stands in for it ([more](../../../../ooxml-common/docs/fonts.md)). Without `font_dirs` the environment variable `OOXML_FONT_DIRS` (folders
separated by `os.pathsep`) is read where the toolbox runs; `font_dirs=[]` reads neither.
No tool definition or prompt changes.

**Superscript and subscript** are measured and drawn at PowerPoint's size and height. Two limits:
an underlined superscript beside underlined text keeps a line of its own, where PowerPoint draws
one line under both; and Firefox shows the letters of an SVG view small but not raised.

**Text in capitals** (`All Caps`, `Small Caps`, on the text or from its layout or master) is measured
and drawn in capitals, as PowerPoint shows it; every tool reads, finds and returns it as typed, and
none says that it shows in capitals. Limits: text in charts keeps the letters typed; a diagram that
has no stored drawing gets its text size for the letters typed; a letter whose capital is several letters (`ß`, `ﬁ`) stays as typed.

**The user's locale.** The regional settings a deck is drawn and edited in -- an
`ooxml_common.locales.Locale` -- are configuration too, per toolbox or per session:

```python
from ooxml_common.locales import Locale

dutch = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy",
               language="nl-NL", list_separator=";")
toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, locale=dutch)
other = toolbox.session(locale=None)                 # en-US
```

Every drawing (`render`, a template's view, the live view) is in it -- a chart's decimal and
thousands separators, whatever language the chart or a format code states, as PowerPoint
follows the computer's; the language a date field with none is drawn in -- and the deck
edits in it: a new deck's language, the language of new text in a deck that states none,
a new chart's `c:lang`, a new date field's cached text. Without one it is en-US, never the
server's own. No tool definition or prompt changes.

**Your brand assets.** An icon set or logo library of the application's own -- a folder of
SVGs (or bitmaps) and an index of their keywords -- is configuration as well, a setting of
the format:

```python
from ooxml_edit.tools import FolderCatalogue
from pptx_agent.tools import deck_format

icons = FolderCatalogue("/srv/app/brand-icons")      # its index.json or index.csv
toolbox = Toolbox(TOOLS, formats=[deck_format(assets=icons)], groups=GROUPS)
```

With it the model gets `ppt_find_asset` (deferred, in `ppt_objects`), described in ooxml-edit's
`TOOLS.md`, "Asset catalogues": `query`, or up to 12 `queries` in one call, and a `style` such as
`line`; `{id, name, keywords}` out, best first; and `ppt_add_picture` takes `asset`, one of those
ids, in place of `image` -- to insert, or with `target` to replace a picture's image; a drawing of
`ppt_add_svg` names one as `<image href="asset:arrow-up"/>`.
The bytes go from the catalogue into the deck; the model never sees a path. Without a
catalogue neither is sent (with one: about 210 estimated tokens more, all deferred). The
index is a JSON list, `[{"id": "arrow-up", "file": "arrows/arrow-up.svg", "name": "Arrow
up", "keywords": ["arrow", "up"]}]`, or a CSV with the columns `id,file,name,keywords`
(keywords separated by `;`); `file` is required and stays in the folder, `id` defaults to
its name without the extension ([`ooxml_edit.tools.assets`](https://github.com/uvrt/ooxml-edit/blob/main/src/ooxml_edit/tools/assets.py)).
Only a folder with its index is taken: `deck_format(assets=...)` refuses any other object
(`ValueError`), since the Rust host reads the catalogue itself and calls no application object.
Icons from a search service, a database or a DAM go into such a folder first, or into the deck
as image blobs (`image`).

An inserted SVG icon is recoloured with `ppt_set_shape`'s `fill` (`"accent2"`, `"#1F4E79"`,
`"accent2 alpha=50%"`) and outlined with its `line` colour and width, as PowerPoint's
Graphics Fill and Outline do it (`Shape.recolor`); on a bitmap picture `fill` and `line` stay
its background fill and border, as in PowerPoint.

**Formats named once.** A page with one look in many places gives its formats once a call
(`ppt_set_text`, `ppt_add_shape`), and each paragraph or run names one:

```json
{"styles": {"head": {"bold": true, "size": 13, "space_after": 3}, "note": {"size": 10.5, "color": "#595959"}},
 "items": [{"target": "256.7/cell1,0", "paragraphs": [
   {"style": "head", "text": "Late vans."},
   {"style": "note", "runs": [{"text": "Risk: ", "bold": true}, {"symbol": "Wingdings F06E", "repeat": 3, "color": "accent2"}]}]}]}
```

A style holds any field of a run or a paragraph. A run's format comes from the run, then its style, then
its paragraph's style. The names last for the call: another agent on the deck, or a call beside this
one, cannot change them, and nothing of them is in the saved deck. `repeat` writes a symbol or a text 0
to 200 times in one run (a text of 20 characters at most). PowerPoint breaks a line after the dash of `0–3 months` whatever is put around it;
U+2011 or U+2212 typed for the dash keeps the two together, but a search for the dash then misses it. Since the names are the model's own, both tools are never sent strict on any
provider; every call is checked by the host as before.

**A page like this one.** `ppt_read_slides` with `detail: "write"` gives the texts of slides, shapes,
tables, cells (`targets`) and notes with their formats, as `ppt_set_text` takes them:

```json
{"styles": {"a": {"bold": true, "size": 13, "space_after": 3}, "b": {"size": 10.5, "color": "#595959"}},
 "items": [{"target": "256.2", "text": "Three depots need a van"},
  {"target": "256.7/cell1,0", "paragraphs": [{"style": "a", "text": "Two vans came late."},
   {"runs": [{"text": "Risk: ", "bold": true, "size": 10.5}, {"symbol": "Wingdings F06E", "repeat": 3, "size": 10, "color": "accent2"},
    {"style": "b", "text": " 40 m2"}]}]}],
 "kept": {"256.7/cell1,0": ["'2' raised"]}, "empty": ["256.7/cell2,0"], "elsewhere": {"256.9": "a chart: edit_chart"}}
```

One batch then fills a copy: `ppt_manage_slides` `duplicate` with `ref: "copy"`, and `ppt_set_text` with
those styles and items, other words in them, and `$copy.7/cell1,0` for `256.7/cell1,0` (a copy keeps the
shapes' numbers).

- **Formats** are those the text states itself, also where its place gives the same; colours as the deck
  names them. What is left out comes from the place. A format is in `styles` where that is shorter, by one
  name on every page of the reply.
- **`text`** alone means the text states no format. It keeps the look in the same place or its copy only:
  elsewhere the other place's formats hold.
- **`kept`** is what a text has and an item has no word for (raised, in capitals, a field, a bullet of its
  own; `p1` is the second paragraph). An item sent back as it was read writes nothing, so all of it stays.
  With other words in it, the words that stay keep it, but not space in percent of a line, a colour of
  another kind or a link's tip.
- **`empty`** lists the cells and placeholders that wait for words. The page's number, date and footer are
  given only where `targets` names them.
- **`elsewhere`** are texts `ppt_set_text` does not write, with the tool that does.

**Icons in a table.** `ppt_add_picture` takes its pictures as `items`, each on a slide (`box`), in
a table's cell (`target: "$t/cell2,0"`), or in place of a picture or in a placeholder (`target`). In
a cell an icon stands in the middle, or where `anchor` says, by the row as PowerPoint draws it; a
merged cell is one place. Without a `size` it is as large as the text of its row, the same for all
icons of a call. `fill` colours an SVG as it is placed. `tile` puts a shape behind it (`preset` and
`fill` as in `ppt_add_shape`), 1.5 times as large, or as large as the `box`; the two are one group,
and with `ref: "go"` the group is `$go`, its members `$go_icon` and `$go_tile`. The alternative text
is on the icon and on the group, which PowerPoint's reading order lists as one object:

```json
{"items": [{"asset": "route", "target": "$t/cell1,0", "fill": "bg1", "tile": {"fill": "accent1"}},
           {"asset": "boat", "target": "$t/cell2,0", "fill": "bg1", "tile": {"fill": "accent1"}}]}
```

The icon stays with its cell. It moves along when a text makes a row taller, when rows or columns are
put in, taken out or sized, and when the table moves, whichever tool did it and in the same undo step,
and it goes when its row, column or table is deleted. The reply says so in `checks.icons`. One moved by
hand inside its cell keeps its distance from where the cell puts it; one moved out of it is let go. What
a person changes in PowerPoint it follows at the next edit of that table, and until then `check` tells
it (`icons`, with a `fix`). In a group with other shapes it is not moved.

A row, a column or a whole table as `target` is refused with its cells, the empty ones first. A call
of one picture without `items` (`image` and `slide` or `target`), which the definition no longer
shows, is taken as before.

**Roles: a reviewer's tools.** A toolbox or session loads roles, additive toolsets
(ooxml-edit 0.45.0, [TOOLS.md, "Roles"](https://github.com/uvrt/ooxml-edit/blob/main/docs/TOOLS.md)):
`review` reads, checks, compares, renders and adds and replies to comments; `resolve`
resolves, reopens and deletes them; `edit` makes every other change (and `accept`, which
accepts and rejects tracked changes, has no deck tool). Editing a comment's text is every
role's. The default is all four, the toolbox as without roles.

```python
reviewer = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, roles=["review"])
tools = reviewer.definitions("anthropic")       # 15 tools; ppt_comments list/add/reply/edit
system = reviewer.system_prompt(extra=HOUSE_RULES)
session = reviewer.session()                    # ppt_set_text here is refused
second_pass = toolbox.session(roles=["review", "resolve"])   # per session, same toolbox
```

A reviewer's core is open, save, `describe`, `ppt_read_slides`, `find_text`, `render`,
`check`, `batch`, `read_batch`, `ppt_compare_slides` and `ppt_comments` (2,536 estimated
tokens against the full core's 3,729); edit_chart offers only `read`, `ppt_manage_slides`
only `find_by_title`. `read_batch` (ooxml-edit 0.78.0) reads many things in one call --
slides, design facts, a check -- each answered as alone, within its own size budget. A call outside the session's roles -- in a `batch` too, op by op -- is
refused naming the role it needs; a reviewer reports each finding with the call that would
fix it, for a writer (`roles=["review", "edit"]`, or the default) to apply in one batch.

**A new slide in one batch.** `ppt_add_slide` with `ref: "page"`, and later ops of the batch
write to it before any reply has given its shape ids: `$page/title`, `$page/2`,
`$page/Content Placeholder 3`. The word after the slide is read as a placeholder's type, then
its idx, then its name (`body` and `content` stand for each other where a slide has only one
kind); `describe` lists each layout's types and idx. One word for several placeholders, or for
none, is refused with the slide's placeholders and their addresses. `$page.2` is a shape by
id, `$page/notes` the notes. A picture placed in a placeholder keeps its address.

**What a batch tells.** A batch with an op of one of these tools answers with what its calls did not say;
`detail: "full"` gives every op's whole answer. (The rule, and what your own code reads: ooxml-edit's
[TOOLS.md](https://github.com/uvrt/ooxml/blob/main/python/ooxml-edit/docs/TOOLS.md), "Refs and batches".)

| Op | What it tells besides new ids, where there is any |
|---|---|
| any of them | `unchanged`, the targets that had some of what was given already; `facts`, the values its references wrote |
| `ppt_add_slide` | without a ref, its placeholders' ids; for each layout used, once in `data.layouts`, the content area and what follows `$page/` (`title`, `1`, `2`) |
| `ppt_add_table` | `frame_h`, its height, unless it is the box's; `row_h`, or `heights` where the rows differ; `note`, how far it passes its box; `placed`, where it is without a `box`; its text and size from a `from`; with `continue` its `pages` |
| `ppt_edit_table`, `ppt_set_text` | `row_changes`; what `fit_rows` set (`fit`), or with `end` its whole answer; `frame_h` from and to, where rows changed it |
| `ppt_add_shape`, `ppt_add_connector` | `heights` of `fit_height`, the `boxes` of a `path`, the member of a group an end was `joined` to |
| `ppt_set_shape`, `ppt_add_picture` | a box that is not as sent; a picture's `native_px` where it is not in its proportions; of `items`, one entry for each with news, by its place in the call (`item`), with the `tile` and `icon` of a group that has no ref |
| `ppt_arrange` | the `boxes` that moved (`align`, `distribute`, `flow`); with a table's row as `to` the `cells` each shape is tied to, and what is `not_tied`; a grid's `cell`, `columns` or `rows`, and the boxes of what does not fill its cell; the `area` where the call gave none |
| `ppt_manage_slides`, `ppt_edit_master` | an import's layout, theme and lost links, the placeholders kept, a new layout's name and `shapes`, the slides `moved` off a deleted one |
| `edit_smartart`, `set_properties` | the `nodes` after one was added or removed; what `clear` took out (`cleared`) |
| `edit_chart` | with `from`, what the source gave: a new chart's `categories`, `series` and `blank_points`; of a series its `values`, and its `name` where the call gave none. `matched`, what the chart calls a series or a category the call named by number or in other letters (`{"category 3": "August"}`). What the library made of the call: the end of an axis it left out (`scales`; null: automatic), the format of labels given none (`number_formats`), the look of a series drawn as another kind, a colour the chart writes otherwise (`tx2` for `Text 2`), the points that kept their own (`series_format`). And what a series took besides, its place on the `second_axis` or `data_labels`, or lost (`gone`: `{"second_axis": ["South"]}`, `{"point_labels": ["North"]}`) |
| `ppt_format_text`, `ppt_comments` | nothing of their own |

Its `checks` say how many slides they looked at and what they found: `{"slides": 16, "found": 0}`, or the facts
([GUIDANCE.md](GUIDANCE.md)) and no field that is empty. What a `check` later in the batch tells is not told
twice: `{"slides": 3, "told_by_ops": [4]}`.

**Texts a copy still has.** One agent makes the first slide of a kind, others fill its copies, and a
sentence of the first slide stays behind on one of them. `ppt_compare_slides` with `texts` finds it:
`{"doc": "d1", "slides": ["s:260", "s:261", "s:262"], "texts": true}`. It compares with the slide the
copies were made from, which each copy keeps in the file, or with the `reference` you give, in another
open deck too. It reads shapes and groups, table cells, diagrams, charts, alternative texts and speaker
notes, and leaves out footers, dates and slide numbers. Capitals and spaces make no difference.

| List | What it holds |
|---|---|
| `unfilled` | a copy on which nothing was changed (`untouched`), or on which three quarters of the texts that other copies changed are `old`; its texts are not listed again |
| `left` | a text that some copies still have and another copy changed, with its places; a whole table column or row (`262.7/col2`), shape or chart is one entry |
| `maybe` | the same for up to three words ("Open", "3 days"), which may be right: the rarest first, at most 8 (`maybe_more` counts the others) |
| `on_all` | a text that no copy changed, by its place on the first slide: a label, or a text nobody filled. The tool cannot tell which, so read this list |

`from` names the copy a text comes from, where a slide was copied from an already filled one. Asked for
one copy alone, `on_all` holds everything it still has of the first slide.

**Spacing in a review.** A reviewer judging gaps by eye passes the tight ones; `check` with
`spacing` measures them. `{"doc": "d1", "slides": [1], "spacing": 8}` adds `spacing`, the
gaps below 8 pt nearest first -- `{"between": ["257.3", "257.4"], "axis": "y", "gap": 4.0}`
(a heading 4 pt under a panel), `{"inside": "257.5", "shape": "257.7", "edge": "bottom",
"padding": 4.0}` (a chip 4 pt from its card's edge), `{"clearance": "footer", "shape":
"257.5", "gap": 6.5}` -- text measured where it is drawn, not by its box. A gap that repeats is
one entry, `{"count": 16, "axis": "y", "gap": 3.0, "pairs": [["257.8", "257.9"], ...]}` (dots
and their labels), so the gap that occurs once is seen beside it; check one slide for a longer
list. Measurements only: put the threshold in the house rules and have the reviewer cite the entry.

**Contrast in a review.** `{"doc": "d1", "slides": [3], "contrast": 4.5}` adds
`contrast`, text below 4.5:1 against what is behind it, lowest first --
`{"shape": "258.7", "text": "Hello", "color": "#FFFFFF", "behind": "#FFFFFF", "ratio":
1.0, "source": "defaultTextStyle lvl1", "over": "background"}` -- the colour as PowerPoint
draws it and where it comes from (the same as `ppt_read_slides`' `text_color` and
`color_source`). `text` is the words drawn in that colour, not the whole shape's. A run of symbols
alone (a coloured square, a check mark) is a graphic, held to 3:1: its entry has `symbol` and `as`
in place of `text`, `beside` where words stand by it, and is one a slide for alike ones (`more`).
Over a picture an entry carries `sampled` (`"7 of 18 cells below"`): an
estimate from the picture's colours behind the text's lines. Text over a chart, a table or a
picture that cannot be sampled is under `contrast_unknown` instead, counted apart: not
measured, not known to be low. Measurements only. A table cell is an entry of its own
(`258.7/cell1,0`), a chart's text one for all alike in it (`{"shape": "258.9", "part":
"axis:category", "count": 12, ..., "fix": {"action": "set_text_style", ...}}`). With the application's `deck_format(min_contrast=4.5)` the call that makes
such text says so itself ([GUIDANCE.md](GUIDANCE.md)).

Several agents on one deck at once share one session -- the deck, its undo history, refs
and outputs -- each through a view with roles of its own (ooxml-edit 0.46.0); a view
narrows the session's roles, never widens them, and its `context` reaches the handlers of
the application's own tools as `call.caller`:

```python
session = toolbox.session()                     # every role
reviewer = session.view(roles=["review"], context={"agent": "reviewer-1"})
writer = session.view(roles=["review", "edit"], context={"agent": "writer-1"})
toolbox.dispatch(reviewer, "ppt_set_text", args)   # refused: needs the edit role
sent = toolbox.definitions("anthropic", roles=["review"])
system = toolbox.system_prompt(roles=["review"], tools=sent)   # the prompt follows `sent`
```

**What a call changed, for a live view.** Every result carries `result.touched`
(ooxml-edit 0.57.0), for the application and never in what the model reads: what the call
changed in the deck's own addresses, from the bytes that changed -- so every tool, `undo`
and `redo` included, and nothing a call only read (a `like`, the shape or slide a copy was
made from):

```python
{"doc": "d1", "slide": "s:258", "shapes": ["258.7", "258.9"]}       # shapes redrawn
{"doc": "d1", "slide": "s:258", "shapes": ["258.12"], "created": ["258.12"]}
{"doc": "d1", "slide": "s:258", "shapes": ["258.3"], "removed": ["258.3"]}
{"doc": "d1", "slide": "s:258", "whole": True}       # background, layout, transition, hidden
{"doc": "d1", "slide": "s:258", "notes": True}       # speaker notes; "comments": True
{"doc": "d1", "slide": "s:300", "created": ["s:300"]}               # or "removed"
{"doc": "d1", "layout": "L2", "shapes": ["L2.2"], "affects": ["s:257", "s:259"]}
{"doc": "d1", "master": "M0", "shapes": ["M0.7"], "affects": [...every slide on it]}
{"doc": "d1", "theme": "M0", "affects": [...]}      # the theme of master M0
{"doc": "d1", "deck": ["order"], "affects": ["s:257", "s:258"]}     # slides renumbered
{"doc": "d1", "part": "ppt/..."}                     # anything else, never left out
```

A shape is listed when its own XML changed (a group's without its members), when it moved
into or out of a group, or when it moved among its siblings (the fewest that explain the
new order); a part it draws from -- a chart, its workbook, a picture's image -- counts as a
change to it. A layout's or master's `affects` are the slides built on it, which show the
change; they are not listed again. `deck` also says `size` and `text_styles` (every slide
affected), `sections`, `table_styles` (the slides with tables), `document_properties`, and
the relationship name of any other deck-level part (`authors`, `notesMaster`). A `batch`
has the union, and `result.touched_by_op` each op's (`{0: [...], 2: [...]}`).

**What a call changed, for a co-authoring client.** Beside `touched`, every result carries
`result.changed_parts` (ooxml-edit; the application's, never the model's): the zip parts the
call changed, `{"doc": "d1", "part": "ppt/slides/slide1.xml"}` each, by name -- what the
client uploads after the call and checks an incoming change against; `[]` for a read, a
save, an error. `docProps/app.xml` is the save's: brought up to date when the slides' counts
or titles changed, left as read when they did not. A save copies every entry whose bytes did not change as it read it, byte for byte -- its local header, data, data descriptor if it has one, and central directory record -- so a deck, workbook or document saved without an edit is the bytes it was opened from, and each saved entry keeps its MS-FSSHTTPD chunk signature; entries keep their order, and a part written anew has no data descriptor and no ZIP64 record where no size needs one.

### A shape of one's own: `path`

`ppt_add_shape` takes `path`, SVG path data in slide points, in place of `preset` and `box`: a
ribbon that narrows, a flow that splits, the area under a line, a road. PowerPoint has it as an
editable freeform (Edit Points), and every tool takes it as any other shape; its text's box is
the freeform's box, not its outline.

```json
{"doc": "d1", "slide": "s:256", "items": [
  {"path": "M 60 200 C 200 200 260 240 400 240 L 400 280 C 260 280 200 320 60 320 Z", "fill": "accent2"},
  {"path": "M 60 400 C 200 280 420 500 600 360", "line": {"color": "#808080", "width": 20}}]}
```

- Every command is read, absolute or relative (`M L H V C S Q T A Z`); an arc becomes curves.
- A path no part of which is closed is a line: no fill unless one is given. Parts that overlap
  are holes, as PowerPoint fills them.
- The reply's `data.boxes` has the box of each. A `box` with a size stretches the path into it
  (0 for one side keeps the proportions).
- At most 10,000 characters, 1,000 steps and coordinates to 10,000; anything wrong is refused
  whole, with its place.
- `ppt_read_slides` `geometry` gives a freeform's outline as such a `path` (up to 1,000
  characters), in the points of its `box`: before the rotation, flips and group `path_frame`
  names. `path_unread` says why where another program's geometry has no exact path data.
- Changing the outline of a shape that is there takes a new shape; `ppt_set_shape` moves,
  stretches, turns and recolours it.

### Default text for new shapes

`ppt_set_theme` takes the size and font that new text boxes and shapes get where nothing else is said, so
calls need not repeat them:

```json
{"doc": "d1", "default_text": {"font": "theme", "size": 12}}
```

- **Who takes it.** Text boxes and shapes made after it by `ppt_add_shape`, plain tiles of `ppt_tiles`, and by a
  person in PowerPoint. Text of `ppt_add_svg` that names no family takes the font; its size is the SVG's. A size or
  font in the call, or `like`, wins. A new table without `size` takes the size, not the font: it is written on its text and
  its empty cells, since PowerPoint gives no table this default. Charts and placeholders do not take it, nor do arcs, as in PowerPoint,
  nor brackets and open paths (inferred from the arc, not measured). Nothing already on a slide changes.
- **Values.** `font` is `theme` (the body font), a typeface, or `none`; `size` 0 takes the size away. One left out stays
  as it was. It is written for every slide master: the reply's `default_text.masters` counts them.
- **Templates.** A template's own default for text boxes or shapes is followed too, in its size and font only: a bold,
  colour, inset, alignment or autofit it states is kept in the file, for PowerPoint, but our tools do not copy it.
- **Reading it.** `describe` gives `theme.default_text`, the size and font a new text box really gets, where they are
  not 18 pt and the theme's body font: `{"size": 7, "font": "Acme Light", "shapes": {"size": 7}, "from": "presentation"}`.
  `shapes` is there where other shapes get something else (`null`: 18 pt and the body font). `from: presentation` says
  that the presentation's own text style gives them, not this default, as in a template whose text boxes come out
  light and tiny; setting `default_text` puts that right for new shapes. Taken away, the presentation's apply again.
  A master whose slides get something else than the first's has its own `default_text`. `check` takes the default font for the deck's choice: it is not in `non_theme_fonts`.

### A table style of the deck's own

`ppt_set_theme` makes a table style, changes one, or sets the one new tables get:

```json
{"doc": "d1", "table_style": {"name": "House table", "default": true, "regions": [
  {"region": "header", "fill": "accent2", "text": "bg1", "bold": true},
  {"region": "whole", "borders": [{"side": "inside_h", "width": 0.75, "color": "#C9D6CD"}]},
  {"region": "first_column", "bold": true}]}}
```

- **It is a real style.** It is in the file, for a person's tables in PowerPoint too. `ppt_add_table` and `ppt_draft_slides` use the
  default where a call names no style.
- **The same name again changes it**, and every table in it follows. What the call leaves out stays. `fill` or `text`
  `inherit` takes away what a region states; a border of width 0 is no line. In `borders`, `all` goes first, then the sides
  named beside it. A template's own style changes the same way, by its id where it has no name.
- **PowerPoint's own styles** can be the default (`{"name": "Medium Style 2 - Accent 1", "default": true}`), but are never changed.
- **What a table shows.** A new table has a header row and banded rows, as in PowerPoint. The look of a total row, a first or
  last column or banded columns shows on a table that asks for it: the reply's `to_show` is the call, for each such table
  (`ppt_edit_table`, `set_flags`).
- **`describe` lists them** in `theme.table_styles.own`, the default first: `{"style": "House table", "look": "whole: inside_h #C9D6CD 0.75 |
  header: fill accent2; text bg1 bold"}`. A style without a name, or with a name another has too, comes with its `id`. At most 8 are
  listed; `more` says how many there are beside them.
- **The reply** says how many `tables` follow, and how many of their cells have a fill or border of their own, which
  stays over the style.

### Named looks for shapes

`ppt_set_theme` keeps a deck's few looks for shapes, each a name and one line of words:

```json
{"doc": "d1", "looks": [
  {"name": "card", "look": "fill bg1; line #DDE5DF 0.75; corner 6; shadow #000000 alpha=16% blur 10 distance 3 angle 90; text tx1 14"},
  {"name": "banner", "look": "fill accent1 > accent2 90; line none; text bg1 24 bold"}]}
```

- **The pieces** are `fill`, `line`, `corner` (points), `shadow` and `text`, each with its colour first. `>` between
  colours is a gradient, with its angle after them (a line's width after that). A theme colour follows the theme.
- **The same name again changes it**: what the call says changes, the rest stays. `none` says a piece is not there (`line none`);
  `inherit` takes it out of the look: what lies under it, the template's default, shows.
- **Shapes that have the look follow it**, on slides, layouts and masters, in groups too, piece by piece. A piece the call that
  made the shape said itself stays, and so does one changed since, by a call or by a person in PowerPoint: the reply names
  up to five such shapes. A shape that keeps a fill of its own
  keeps its text's colour with it. A run that states its own size or colour keeps it. A corner is as many points at the size the
  shape has now. A shape pasted in PowerPoint with its source's formatting follows nothing.
- **`"look": "remove"`** takes a look out of the deck: its shapes stay as they are and follow nothing any more.
- **Giving a shape one**: `look` in an item of `ppt_add_shape`, `{"preset": "rect", "box": {"x": 40, "y": 90, "w": 200, "h": 80}, "look": "card"}`.
  What the item states itself goes over the look, piece by piece, and the look over the template's default for new shapes. Only a
  rectangle takes the corner, as many points on any size; a line takes the look's line and shadow alone.
  A shape resized by a tool, or a member of a resized group, keeps the corner's points.
- **Giving it to shapes that are there**: `look` in an item of `ppt_set_shape`, `{"targets": ["256.5", "256.7"], "look": "card"}`, for
  shapes a person drew or a deck older than its looks. The look takes the place of what the shape has, the item's own fields go over it, and
  the shape follows the look from then on. What the look does not say stays. A format that the whole text has gives way to the look's, one
  bold word or coloured number stays. The same look again undoes what was changed since. `"look": "none"` leaves the formatting and ends the
  following. An SVG icon takes the icon's colour and size, with the tile behind it where the group is just those two; no tile is made.
  A placeholder takes the corner only where it has a place of its own. A group is refused with the call that names its shapes. `looks` in
  the reply counts the shapes that changed.
- **A fill beside a look**: where the fill or gradient a call gives leaves the text in its look's colour below the application's
  `min_contrast`, else 4.5:1 (large text 3:1), the reply warns in one line for all shapes of the call:
  `256.7 and 2 more: the look's text on the fill you gave has contrast 1.6:1 (256.7), under 4.5; ...`. The look's colour stays. Not where
  the call's own `contrast` check names the shape.
- **A shape from another deck**, imported or following a sample there, takes this deck's look of the same name, but for what
  is its own; the reply counts them in `looks`. Without one here, or on a slide that keeps its own master, the formatting stays.
- **In a drawing**: `look="card"` on an element of `ppt_add_svg` or on a `g`. With `display:flex` or `grid` the `g` draws its box in the look and
  gives its text to the texts inside, which are measured in it; a plain `g` has the look on its rearmost filled shape and its texts. A text that
  says nothing itself and stands wholly on a shape with a look has that shape's text. What the element, its class or its style says goes over
  the look. `ppt_tiles` takes `look` for its new shapes, not beside `like` or `targets`, whose format they would have.
- **The one new shapes get**: `default_shape: "card"` in `ppt_set_theme`. `ppt_add_shape` and `ppt_tiles` give it to each new shape that names no `look`;
  `"look": "none"` gives the template's own default. It is also the default of every master's theme, so a shape a person draws in
  PowerPoint has its fill, line, shadow and text. It has no corner there, and does not follow the look later. Text boxes and lines do not get it.
  `none` puts the template's default back. A default a person sets in PowerPoint since stays until `default_shape` is given again.
- **Reading them.** `describe` gives `theme.looks`, each in the words that make it, and `theme.default_shape`.
- **They are in the file**, in its first theme. PowerPoint keeps them, but shows them nowhere.

### Angles of arcs, pies and circular arrows

A preset's `adjustments` take a `unit`. In `degrees` an angle goes clockwise from 0 at the right;
for `arc`, `pie`, `chord` and `blockArc`, `adj1` is the start and `adj2` the end. A quarter circle:

```json
{"preset": "other", "preset_name": "arc", "box": {"x": 60, "y": 60, "w": 200, "h": 200},
 "adjustments": [{"name": "adj1", "value": 0, "unit": "degrees"}, {"name": "adj2", "value": 90, "unit": "degrees"}]}
```

- `raw`, or no `unit`, is the file's own number: 1/100000 of a side (mostly the shorter; a
  callout's of its width and height), and for an angle 1/60000 of a degree.
- An adjustment left out keeps the preset's default (an arc's start: 270), which a warning names
  where another angle is given; in `ppt_set_shape`, the shape's own value.
- A value the preset does not take at the shape's size is written as given, with a warning that
  says what PowerPoint draws it as. Degrees round a full circle wrap (-90 is 270); degrees for
  what is not an angle are refused.
- `ppt_read_slides` `geometry` gives a preset's stated `adjustments` as the tools take them, and beside a
  text's `sizes` whether it is `bold` and `italic`: `true`, `mixed`, or left out where none of it is.

### A slide drawn as SVG: `ppt_add_svg`

A model writes SVG well, so a first design can be one call: the drawing becomes the slide's own
shapes, to be edited like any other. A `rect` is a rectangle (rounded with `rx`), a `circle` an
ellipse, a `line` a line with its arrowheads, a `path` a freeform (or the rectangle, diamond or
line it draws), `text` text, an `image` a picture, a `g` with an id a group. Fills, gradients, outlines, dashes,
opacity, drop shadows, blurs, transforms, `use` and CSS in `<style>` are read. `ppt_add_picture` still
places an SVG as a picture.

```json
{"doc": "d1", "slide": "s:256", "svg": "<svg viewBox='0 0 960 540'><rect id='card' x='60' y='60' width='240' height='90' rx='10' fill='var(--accent1)'/><text id='head' x='180' y='111' text-anchor='middle' font-size='18' fill='white'>Water</text></svg>"}
```

- **Place.** A `viewBox` as large as the slide in points places everything where the numbers say;
  another is fitted into the slide, or into `box`, its proportions kept.
- **Text in its shape.** Text centred in a filled shape becomes that shape's text, its lines kept
  when the shape gets wider. `text_apart` counts text left as a text box over a shape, by reason
  (several texts over it, not centred, turned, does not fit); `text: separate` moves none.
- **Theme.** `var(--accent1)` or `accent1` is the theme's colour, and so is a hex that is exactly
  one theme colour of the slide. Text with no `fill` takes the slide's text colour. The theme's
  fonts by their names are the theme's, and follow it. A family the deck has not is the next one
  named, else kept by name for a machine that has it; `fonts` says which. Text that names none, or only
  `sans-serif` or `system-ui`, is in the deck's default font for new text (`ppt_set_theme(default_text=...)`),
  else in the text boxes' own.
- **Text that wraps.** `style="inline-size:300px"` on a `text` wraps it at that width, from `x`, around
  it or up to it as `text-anchor` says, the first baseline at `y`, lines `line-height` apart. `tspan`s
  with a place of their own are line breaks in the same box. Its row in `made` gives its lines and its box:
  what comes below begins at top + height. Over a shape without room for it the row says
  `does not fit`; without those words it fits.
- **Groups that place their children.** A `g` (or the `svg` itself) with `display:flex` or `display:grid`
  measures its texts and places what is in it, so that a heading stands under a text of two lines or of three:

  ```svg
  <g id="floors" transform="translate(40 60)" style="display:flex; gap:24px; width:560px">
    <g style="display:flex; flex-direction:column; gap:6px; flex:1; padding:14px; background:#EEF2F7">
      <text font-size="14" font-weight="bold">Rooms</text>
      <text font-size="12">Every room is open, clean and equipped.</text>
    </g>
    <g style="display:flex; flex-direction:column; gap:6px; flex:1; padding:14px; background:#EEF2F7">
      <text font-size="14" font-weight="bold">Rules</text>
      <text font-size="12">Nobody wrote down who goes first.</text>
    </g>
  </g>
  ```

  It is CSS, with CSS's defaults (a row, its cells as tall as the tallest). Read on the group: `flex-direction`,
  `gap`, `padding`, `width`, `height`, `align-items` (`baseline` too), `justify-content`, `justify-items`,
  `text-align`, `grid-template-columns` and `-rows` (lengths, `%`, `fr`, `auto`, `repeat()`); on a child: `flex` and
  its parts, `width`, `height`, `margin` (`auto` too), `align-self`, `grid-column: span 2`. A width or height
  includes padding and border, unless `box-sizing:content-box` says otherwise. The reply names any other
  (`flex-wrap`, `order`, `max-width`, `box-shadow`, a border on one side) with what to write instead.
  - A text wraps at the width of its cell; the top of its box is the cell's. A plain `g`, such as a circle with a
    number in it, is one child, as large as what it draws. A `rect` without a width or height takes the room there
    is, and so does a `line` with `x2="100%"` or `flex:1`: a divider, a timeline.
  - `background`, `border` and `border-radius` make one rectangle behind the content, first in the group; so does a
    `rect` with `width="100%" height="100%"`, and an `image` so large is the picture behind it.
  - A child with a place of its own (`x`, `y`, `cx`, `cy` away from the group's corner, a transform that moves, or
    `position:absolute`) stays there, and the reply says so.
  - `overflow` in the reply names each group with less room than it needs: `{"group": "$floors", "needs": [560,
    140], "has": [560, 120], "largest": {"part": "$rules", "size": [268, 112]}}`, points. The room is the width and
    height it states, else up to the slide's edge. `largest` is what takes most of it: its `$ref`, the start of its
    text, or the id of a shape the slide had, for a table with `tallest_row`, its number from 1 and its height. A
    word wider than its cell is not broken: the group needs more width.
- **Shapes the slide has already.** `<use href="$gaps"/>` (or `href="256.7"`) in such a group places a table, chart,
  SmartArt, picture, shape or group of the same slide like any other child. That shape itself is moved and sized,
  never copied: it keeps its data, its look and its place in the drawing order. One batch adds a table and places it:

  ```json
  {"ops": [
    {"tool": "ppt_add_table", "arguments": {"doc": "d1", "slide": "s:256", "ref": "gaps",
      "data": [["Door", "State"], ["North", "Closed"], ["South", "Open"]]}},
    {"tool": "ppt_add_svg", "arguments": {"doc": "d1", "slide": "s:256", "svg": "<svg viewBox='0 0 960 540'><g transform='translate(40 100)' style='display:flex; flex-direction:column; gap:12px; width:560px'><text font-size='20'>Open gaps</text><use href='$gaps'/><text font-size='12'>Counted on Monday.</text></g></svg>"}}
  ]}
  ```

  - A table is as wide as its place, its columns in the shares they had, and as tall as its text there; what comes
    below moves down. Row heights set before give way to the text's. With `flex:1` or a `height` its body rows share
    what is left, as with `fill_box`. No row gets lower than its text: a table with less room keeps its height, and
    `overflow` says so.
  - A chart, SmartArt or shape keeps its size, or takes its share with `flex:1`, `width` and `height`. A picture or a
    group keeps its proportions.
  - Outside such a group give the `use` `x`, `y` and `width` (`height` too, but for a table).
  - `placed` has a row for each: `["$gaps", "256.7", "table", [40, 136, 560, 64.8]]`. Their ids are in `changed`, not
    in `created`: deleting what the drawing made leaves them. A later drawing may place them again.
  - A shape on another slide, in a group, turned or mirrored, a connector, and one named twice are refused. An SVG given as
    a blob (`image`) places none.
- **Pictures.** An `image` is a picture of an image blob (`href="b1"`, or the blob's name) or of an asset of your
  catalogue (`href="asset:key"`), so an icon and its text are one card in one call:

  ```svg
  <g id="card" transform="translate(40 130)" style="display:flex; gap:8px; align-items:center">
    <image id="mark" href="asset:key" width="24" height="24" fill="var(--accent1)"/>
    <text font-size="14">Access</text>
  </g>
  ```

  - Its size is in the drawing's units. A side left out follows the image's proportions; without either it is the image's
    own size. With a `viewBox` as large as the slide an icon of 24 pixels is then 24 points (`ppt_add_picture` makes it
    18). The image is fitted, never stretched; `preserveAspectRatio` with `slice` (or `object-fit:cover`) fills the frame
    and crops, `none` stretches.
  - No row or column stretches it. With `width="100%"` or `flex:1` it takes the room there is, and may get narrower than
    its own size, which CSS does not allow.
  - `fill` colours an SVG where the `image` itself states it; a group's `fill` leaves a logo in it alone. `opacity`, turned
    and mirrored groups and `border-radius` (50%: an ellipse) are PowerPoint's own.
  - Its alternative text is its `title`, else `aria-label` or `alt`. A `g` of a tile and a picture alone has it too.
  - A name that is not there refuses the call, with those nearest it. A web address, a file and `data:` are not opened:
    `not_made` says so, and the rest is made.
- **What was made.** `made` has a row per shape, in drawing order, a group before its members:
  `["Room bookings", "261.5", "text", [70, 236, 108, 20], "16 bold"]`. First its `$ref`, else the start of
  its text (in quotes where it begins with `$`), else `""`, as where another caller has the ref already; its
  id; what it is (a preset's name, `freeform`, `line`, `text`, `picture`, `group`); its box (left, top, width, height;
  before it is turned) in points of the slide, whatever the `viewBox`; and for a shape with text its size
  (`11/14` where it has several), `bold` or `part bold`, and its lines where it wraps or has several. At most 60 rows: the texts stay first, then the shapes with an id;
  `made_left_out` counts the rest and gives the call that reads them.
- **Text at an edge.** `edges` names a text that runs `past` the filled or outlined shape it is set on (`of`),
  or has little to `spare` there or before the slide's edge, in points. The edge is the one it grows towards:
  right, else `side` says `left` (text that ends at its place) or `bottom` (text that wraps). Little is less
  than half its size and half its margin at the other side, so an even, small margin is not named. A text over a
  photo is judged by the photo, one over an SVG picture by what is behind that. A freeform
  or an ellipse is judged by its box, and shapes that were on the slide before are not looked at. At most
  12; `edges_left_out` counts the rest. Text past the slide's edge is in `checks.off_slide`.
- **Letter spacing.** `letter-spacing` is PowerPoint's own character spacing, in points of the slide:
  px, em of the font size where it is stated, %, or pt. The text's width and line breaks count it.
- **Rings and dashes.** A circle or ellipse of which `stroke-dasharray` leaves one line (a progress
  ring) is an arc, whose ends can be dragged; other patterns keep their own lengths and offset,
  `pathLength` read. With round ends the dashes begin with the line. A dash 0 long draws nothing and
  is in `not_made`.
- **Gradients.** On fills and outlines, a circle's middle, focus and radius where the SVG has them.
  An elliptical one is an ellipse's own rings, on another shape circles (`approximated`). Along an
  outline with an arrowhead it runs on past the head.
- **Blur.** `feGaussianBlur` alone, or `blur()`, on a filled shape is a soft edge three deviations
  wide on a shape as much larger; on text, lines and groups it is not made.
- **Alternative text.** An element's `title` or `desc` is its alternative text; with both, the `desc`
  is, and the `title` its title. A `g` with one is a group, with an id or without.
- **Ids.** Each id names its shape and is a ref: `$card` in later calls, and in later ops of the
  same batch (`boxA` is `$box_a`). An id used twice has no ref; one a shape of the slide is named
  by already gives `card 2`, and `$card` is the new shape. A ref another caller has stays theirs.
  The reply says each of these.
- **What is not made** is in `not_made` and `approximated`, by element: HTML, clips,
  masks, patterns, filters other than a drop shadow or a blur, `word-spacing`, and any attribute or CSS
  property nothing here reads, by its name. Each names its five largest elements and counts the rest.
  Nothing outside the SVG is read.
- **Limits:** 1 MiB, 2,000 elements (each one a `use` draws counted), 32 deep, 400 shapes,
  100,000 bytes of text, 500 style rules; the PNGs behind its SVG pictures, drawn once for each image, colour and
  size, 64 million pixels in all. Past one the call is refused and changes nothing.

### A shape per row: `ppt_tiles`

A heatmap or a set of cards in one call: `from` is a dataset (or some of its rows) or a table
of another open document, `text` a pattern over its columns (`"{name}\n{score}"`), `grid` the
columns, gap and box (default: the layout's content area). Values are written by the
references' rule, so a percent column's 0.5 is `50%`, where a table of the same rows shows
`0.5` (General); `{share:0.0}` gives a format of its own. Each value keeps its source, so
`style_by_value` with the target `{{d:x/*/score}}` colours the tiles and `check` holds them
to it. `like` names a shape whose geometry, colours and text format each tile takes, line by
line; `group_by` starts a new line of the grid per value. At most 200 rows; all the tiles are
one undo step; `preview` adds nothing.

```json
{"doc": "d1", "slide": "s:256", "from": "d:areas", "text": "{name}\n{score}",
 "grid": {"columns": 9, "gap": 4}, "group_by": "region"}
```

With `targets` in place of `slide`, `grid`, `like` and `group_by` it fills shapes the deck has,
row k into target k: text boxes, shapes and text placeholders, inside a group or on several
slides. Each keeps its place, size, turn, look, name, alt text, link, animation and text frame,
and line k of the text the format of its own paragraph k. Its old text goes, with the links on
it and every source kept of its values, so the same shapes can be filled again from another
dataset. As many targets as rows, each shape once; tables, pictures, groups, connectors, and
date, footer and slide-number placeholders are refused. `not_fitting` lists shapes the text is
too tall for; `autofit` those PowerPoint fits when it next edits them (it shrinks the text, or
grows the shape). An animation by paragraph stays as it is, also for paragraphs that are gone.
`changed` lists the shapes whose text or kept sources changed; where none did, the summary says
so and there is no undo step.

```json
{"doc": "d1", "targets": ["256.4", "256.5"], "from": "d:areas/#1:#2", "text": "{name}\n{score}"}
```

### New text over old

`text` keeps the formatting by words. A word that stays keeps its format, a new one takes that of the words it
replaces, and a format ends where it did: at its colon, dash, bracket or line break. **Open points:** two keys with the
text `Open points today: Two locks` is **Open points today:** Two locks. A line added is like the last one, its label and
the space between lines too. Where the old text does not say which new words are bold, a `warnings` line does
(`256.3: nothing is bold now ('Open points:' was); send paragraphs to set it`).

`paragraphs` states the formatting. What it leaves out comes from the shape, cell or placeholder, but for what all of the
old text had:

| Left out | Taken of the old text |
|---|---|
| a run's `size`, `font`, `color` | where every part of the old paragraph has one of its own: that one, or, where they differ, that of its plain text |
| `bold`, `italic`, `underline`, `hyperlink` | the same, where no run of the item states it |
| a paragraph's `align` | what the old paragraphs of its kind (level, bullet, format) all have |
| its `level`, `bullet` and spacing | the same, where no paragraph of the item states it |

A line break (`\v`) has the format of the run it is in; between two breaks its size is the empty line's height. A paragraph without text is as tall as its empty run says
(`{"text": "", "size": 6}`). A link or bullets kept without being stated are named in `warnings`.

`replace_text` changes the matches alone: each takes the format of its first character, every other character stays as it
was.

### How much text fits

A text that overflows says how much of it fits, in `checks`' `overflows`, in `check` and in
`ppt_set_text`'s `fits`:

```json
{"fits": false, "needed": 180.0, "available": 60.0, "lines": [8], "overflow": 120.0,
 "room": {"characters": 37, "lines": 2, "at": 18.0}, "cut": 128}
```

The text cut at or before `characters` fits; other words of as many characters may take a line
more. Characters are counted as typed: every Unicode character, a paragraph's end (`\n`) and a
line break (`\v`) one each; a count never falls inside a letter with its accents or an emoji.
The number may be a line or two low where one paragraph mixes sizes, and up to three where the
text stands in columns. `no_room` says why there is none: a shape that grows with its text, stacked
letters, or a box too low for one line.

`set_cells`, and `ppt_set_text` on cells, tell the rows whose height the text changed, as PowerPoint
draws them (the table's `heights` are the stored minimums):

```json
"row_changes": [{"row": 1, "height": 79.2, "was": 21.6, "set_by": "cell1,1", "next": 21.6, "cut": 132}]
```

`set_by` is the cell whose text sets the height (left out where the stored height does), `next` the
height without it, `cut` the characters it must lose for the old height. `ppt_set_text` gives them
by table (`{"256.7": [...]}`). At most 40 rows a table; a last `{"more": n}` counts the rest.
`set_cells` with `fit_rows: true` also stores the written rows' heights, in the same undo step, and
answers with `row_changes` and the frame's height (`frame_h`) without the table.

Before anything is written, `ppt_read_slides` with `detail: "room"` tells about how much text
`targets` hold -- shapes, cells (`256.7/cell1,1`) or a table's columns (`256.7/col2`) -- at their own
size or at `size`:

```json
{"doc": "d1", "detail": "room", "targets": ["256.7/col1"], "size": 12}
{"target": "256.7/col1", "per_line": 30, "from": "the text there now",
 "rows": [{"row": 0, "to": 4, "room": {"characters": 25, "lines": 1, "at": 12.0}}]}
```

For a cell or a row it is what keeps the row as tall as it is drawn now. It is an estimate: the place
is filled with the text there now, where that has four words or more, else with a sample sentence in
its language (English where there is none for it), and laid out.

### A chart coloured by value

A chart is a target of `style_by_value` as a tile or a cell is: each bar, slice, bubble or
marker gets the fill of the step its number falls in. `"256.7"` is every series of the chart,
`"256.7/series0"` one of them (from 0), and `"$ref"` a chart made earlier in the same batch:

```json
{"ops": [
  {"tool": "edit_chart", "ref": "scores", "arguments": {"doc": "d1", "target": "256", "action": "add",
   "chart_type": "bar", "box": {"x": 40, "y": 90, "w": 600, "h": 340}, "from": "d:areas",
   "columns": ["code", "score"], "renames": [{"category": "K1", "text": "Access"}]}},
  {"tool": "style_by_value", "arguments": {"doc": "d1", "scale": {
   "steps": [{"min": 1, "fill": "C62828"}, {"min": 3, "fill": "2E7D32"}], "targets": ["$scores"]}}}]}
```

A number is read as the chart shows it: 0.85 is 85 where the labels, the values or the value
axis have a percent format, else 0.85. A point with no value, and a series with no points of its
own to colour (a line without markers, an area), is reported with why; so is which series were
coloured where there are several. The colours are not kept as a rule: after `set_values`, `check`
with the same `scale` lists the points now wrong and the same `style_by_value` sets them.

`edit_chart add` takes `colors` as one per value where the chart has one series, and
`format_point` several points in `categories`. A category is its label or its number from 0; a
label that is itself a number (`2024`) comes first. On a series that shows only markers `fill` is
the markers' fill.

A dot chart lies down with `orientation: "horizontal"`: the category names down the side, the
first on top, the values along the bottom. `connector` draws a line to the dots of any dot chart:
`"axis"` from the axis to each dot (a lollipop chart), `"range"` from a category's lowest dot to
its highest (two series or more). `format_series` with `line`, `line_width` or `dash` styles it.

```json
{"tool": "edit_chart", "arguments": {"doc": "d1", "target": "256", "action": "add", "chart_type": "dot",
 "orientation": "horizontal", "connector": "range", "box": {"x": 40, "y": 90, "w": 600, "h": 340},
 "categories": ["North", "South"], "data": [{"name": "2025", "values": [4, 7]}, {"name": "2026", "values": [6, 5]}]}}
```

PowerPoint has no such chart of its own, so the file holds bars nobody sees and a scatter, with the
dots' places as formulas beside the table in the chart's workbook. The tools read and edit it as the
dot chart it is (`type` `dot`, `orientation`, `connector`). Where someone takes those parts apart in
PowerPoint, `read` gives the bars and scatter that are left and an edit is refused, saying why.

### Tables from data

`ppt_add_table` and `ppt_edit_table`'s `set_cells` take a table's text from a source, as
`edit_chart` takes a chart's (ooxml-edit 0.22.0): `from` is a dataset (`d:<id>`) or a table of
another open document (`t:<name>`), `from_columns` picks its columns by name, in the order
placed (default: all), and every row is placed. A header row of the column names goes
above them unless `header` gives its texts, or `[]` for none. Numbers are written as a
chart's category labels write them (General, the session locale's decimal separator),
dates as the source gives them, a blank as an empty cell. `ppt_add_table` sizes the table
to fit; `set_cells` writes from row `index` (default 0), column 0, and refuses a source
the table has no room for. Nothing is cut: past 200 rows, 50 columns or 5,000 cells the call
is refused (`limit`).

```json
{"doc": "d1", "slide": "s:256", "box": {"x": 40, "y": 100, "w": 880, "h": 300},
 "from": "d:checks", "from_columns": ["check", "rating", "due"]}
```

The result's `data.from` says where every placed value came from -- the source, its
document and version, `header_row` and `first_row` (table rows from 0; source row `n`,
from 1, is table row `first_row + n - 1`), and per column its table column, source column,
source rows as runs and their sources:

```json
{"source": "d:checks", "doc": "d2", "version": 3, "header_row": 0, "first_row": 1,
 "columns": [{"col": 1, "column": "rating", "rows": "1-12",
              "sources": ["Checks!C2:C13"]}, ...]}
```

The deck keeps it too, in the table's frame (the source without the session's document
handle, and the source document's name added), as `edit_chart` with `from`
keeps a chart's -- a `UVRT_PROVENANCE` tag in the graphic frame's tags part
(`p:nvPr/p:custDataLst/p:tags` -> `ppt/tags/tagN.xml`), which PowerPoint keeps through
open, edit and save. It is read back after a save with `session.provenance(doc)` ->
`{frame address: record}`. A table edit keeps the
record true or drops what it no longer says: a cell of the block written without a source
(`set_cells`, `ppt_set_text`, `replace_text`, `merge`) drops its column; a row inserted or
deleted above the block moves it, inside it drops the record; a column inserted or deleted
moves the columns' entries (and drops the deleted one's). Copies of the frame, its slide
or its shapes have their own copy of the tags part; deleting the frame or the slide
deletes it.

A figure in text keeps its source the same way. The text tools (`ppt_set_text`,
`ppt_add_shape`, `ppt_draft_slides`, `ppt_add_table`'s `data`, `set_cells`, `replace_text`'s `replace`) take a
reference to one value, `{{d:by_topic/door/mean}}` or `{{t:checks/N-1/rating}}` (`#3` names
a row by position; `:0.0`, `:#,##0`, `:0%` after it format a number), and write the value in
the session's locale; the result lists each (`data.facts`: `from`, `text`, `sources`). The
deck keeps them in a `UVRT_TEXT_FACTS` tag of the shape's tags part (a table's frame for its
cells), each with its place -- `p`, `at`, a table's `cell` -- and `session.provenance(doc)`
lists them under the shape's address (`facts`) while their text is where they say: an edit
drops the facts it touches and moves the rest. `\{{` writes a reference literally.

A slide made from another (`ppt_manage_slides` duplicate or import) keeps what it was made
with in a slide tag, `UVRT_SAMPLE`, by shape id, for up to 3 samples and 32 KB: the colours
(each shape's fill, outline and text, each table cell's) and the numbers its shapes are drawn
by (box, turn, flips, preset with its adjustments or a freeform's digest, line width and ends,
crop, a table's columns and rows), and how its texts are formatted (each frame's, paragraph's
and run's size, weight, face, alignment, spacing, bullet, margins, anchor, autofit; each
format once). Never a text. The numbers are those of the sample's shapes,
in the file already: a bar's width tells no more there than on the slide. Past 32 KB the
texts' formats go first, then the older samples, then the numbers. That is how `ppt_follow_sample` tells a colour, size,
place or text format the copy set itself from one the sample's revision changed; following renews it.

A revision may be another slide than the one the copies were made from: a duplicate of it,
the old version kept beside it. The duplicate's record names the slide it was made from, and
`from` the slides before that (ids only, up to 16), so `ppt_follow_sample` compares each copy
with what it was made from or last followed: a later version, an earlier one, or another
duplicate of the same slide, also where one between was deleted, or in another open deck.

- `was` names that slide (one of `sample_doc`) where the revision does not know: PowerPoint's
  Duplicate Slide, a slide built anew. It is needed once; the copies remember it. It wins over
  what is recorded of the sample. A copy without any record is compared with `was` as it looks
  now, if it has at least half of its shapes. A copy made from another slide has the call
  refused, with each such copy and its slide, and nothing changed.
- Slides are told by their ids, never by likeness. Where nothing tells, the copies keep their
  own as below, and the summary names `was`.
- A copy made from a later version, asked to follow an earlier one it never followed, keeps
  what the later one changed; a warning gives the `was` that moves it.
- With `copies` left out, the slides the sample came from, and versions the copies followed, are
  left as they are in the copies' deck, with a warning; named in `copies`, they follow. Another
  duplicate that no copy followed yet cannot be told from a copy: name `copies` where the
  deck holds one.
- A copy filled with values of its own and named as `sample` is a revision like any other: the
  sizes it set go to the copies that did not set theirs.

- One rule for both: only the copy changed it, the copy keeps its own; only the sample did,
  the copies follow; both did, or nothing records it, the copies keep theirs and the reply
  says so (`not_followed` kinds `colours` and `boxes`). Numbers are weighed one by one: a bar
  with its own width follows the sample's `y`. Under 0.1 pt is rounding, not a change.
- A text's formats go one property at a time by the same rule, but one copy's own does not
  hold back the others. A copy's text laid out as the sample's (as many paragraphs, each of
  as many runs) follows place by place. Any other follows by the value replaced: a run of 28
  points becomes 32 where every run of the sample that was 28, in the paragraph in its place
  or at its level, became 32. Where they became different sizes nothing is spread, and the
  change is said. Sizes, weights, slants, lines and faces are compared as drawn, inherited or
  stated alike; a value the copy set itself that is the sample's old one by chance follows.
  What is kept is said in `not_followed`, kind `text`, once per copy; the copy counts under
  `text_kept` where nothing else changed on it. A record of an earlier release has no text
  formats: a paragraph's and a frame's then follow, and a size a run states is kept and said,
  once. Where that copy's sample is still beside its revision, as recorded, its texts tell.
- One copy with an own number keeps that number on every copy, since a value may equal the
  sample's by chance. `kept_boxes` says it once per shape of the sample, with both numbers and
  the copies that have their own; `take: ["258.4"]` gives all of them the sample's.
- The tag also holds the slide's own id and `p14:creationId` (`on`), and a slide made here
  gets such an id where PowerPoint has it, in `p:cSld`. So PowerPoint's Duplicate Slide keeps
  following, while a slide pasted into another deck is not taken for a copy of the slide that
  has the sample's id there: it counts as not recorded.
- A slide without a record (made by an earlier version, whose record had no `on`, by another
  program, or past the limit) keeps its own colours, sizes and places the first time, listed,
  and has a record from then on. A shape the sample really moved is not followed there without `take`.

The tag is no change of the slide in any reply, and a redline copy does not carry it.

A slide's number is a reference too: `{{slide:s:262}}` (or `{{slide:$results}}`, a ref to a
slide) writes the number that slide's slide-number field shows -- its position plus
`firstSlideNum` minus one, hidden slides counted -- and keeps it as a fact (`source`
`slide:s:262`, `slide` 262). After every change to the slide order (adding, deleting,
moving, duplicating slides; a batch at its end) the deck rewrites the numbers that moved,
in the same undo step, and the checks list them (`slide_numbers`: `shape`, `slide`,
`text`, `was`); `save_document` rewrites them all first, which catches a
deck PowerPoint reordered. A reference whose slide was deleted keeps its last number, is
marked `gone` (a later slide with the same id is never taken for it) and is listed as
`missing_slides` by `check` and `save_document`. `{{slide:3}}` is refused with the slide
that is number 3. PowerPoint has no field that shows another slide's number: in a deck
edited in PowerPoint the numbers are plain text and stay stale until the tools next
save it.

### Measuring a table before placing it

`ppt_add_connector` takes a group as an end. A group has no connection sites, and PowerPoint
leaves a line that names a group behind when the group moves, so the line is glued to the
member that faces the other end; `data.joined` names it. Where no member has a site, the end
is a free point at the group's edge, which does not follow the group; `joined` says so.

`ppt_add_table` with `measure: true` builds nothing: it takes the same arguments as an add
(`from`, `from_columns`, `header` or literal `data`, `style`, and `size` -- every cell's
text size -- and `widths` -- the column widths -- which an add takes too) and returns each
row's height as PowerPoint draws it, the table's height, whether it fits, and the pages its
rows split into with the header row repeated on each. A page's room is the box's `h`, or the
slide's content area height when `h` is 0; `pages` number the rows below the header from 1
(with `from`, its source rows) and give each page's table height, header included:

```json
{"heights": [28.8, 28.8, 50.4, ...], "height": 1022.4, "page_height": 342.63,
 "fits": false, "header": 28.8,
 "pages": [{"rows": "1-9", "h": 309.6}, {"rows": "10-18", "h": 331.2}, ...]}
```

The table is built on a copy of the deck and measured as `Table.drawn_row_heights`
measures a placed one, so a table placed with these arguments and a box `h` of 0 is drawn
at exactly these heights; the deck is not changed (no version, no undo step). A row too
tall for a page under the header gets a page of its own and is listed in `too_tall`. The
library call is `Slide.measure_table(...)`, a `TableMeasure`.

### A long table on the next slides, and fewer rows

`ppt_add_table` with `continue: true` places every row: it measures the pages as `measure`
does, places the first on the target slide and each next one on a new slide right after
it -- on the target slide's layout, its title the target's title text (as it is; retitle
them with `ppt_set_text` if you like), its other empty placeholders deleted -- in the same
box, the header row repeated. Each table's rows are set to their measured heights, so a
page is drawn as measured rather than stretched by the box's height shared evenly among
rows. One call, one undo step. The result lists the pages, and each table keeps the record
of its own rows (`first_row` is the table row of the page's first source row):

```json
{"pages": [{"slide": "s:256", "table": "256.4", "rows": "1-9", "h": 309.6, "from": {...}},
           {"slide": "s:259", "table": "259.4", "rows": "10-18", "h": 331.2, "from": {...}}]}
```

### One change for many shapes

`ppt_set_shape` and `ppt_format_text` take `targets`, a list: the item's change for each of
them, all or none. (`ppt_set_shape`'s definition shows `targets` alone, one shape a list of
one; a call with `target` is still read. `ppt_format_text` shows both.) `ppt_arrange` makes `count` copies of its targets (at most 200
a call), copy k offset by k times `dx`, `dy`, and moves shapes with `move` (a table and its icons
copied in one call stay tied):

```json
{"items": [{"targets": ["256.3", "256.9", "256.14"], "fill": "F4B183"}]}
{"action": "duplicate", "targets": ["256.3"], "count": 44}
{"action": "move", "targets": ["256.3", "256.9"], "dx": 0, "dy": 20}
```

`changed` lists the shapes the call changed, and `unchanged` what already had the value given,
grouped by the properties: `[{"set": ["fill"], "targets": ["256.9"]}]` (past 200 shapes in a
group, `left_out` counts the rest). It is judged on what is written: `accent2` over the same
colour as RGB is a change, and recolouring an SVG picture always counts as one. A call that
changes nothing makes no version and no undo step, and its summary says so.

### Shadow, soft edge, gradients from the middle

`ppt_add_shape` and `ppt_set_shape` give a shape a `shadow`, a `soft_edge` (points) and a
`gradient`; `ppt_set_shape` also a picture, a connector and a group (a picture after
`ppt_add_picture`):

```json
{"targets": ["256.3", "256.9"], "shadow": {"color": "000000 alpha=30%", "blur": 12, "distance": 4, "angle": 90}}
{"targets": ["256.3"], "gradient": {"kind": "circle", "stops": [{"position": 0, "color": "accent1"}, {"position": 100, "color": "accent1 lumMod=50%"}]}}
{"targets": ["256.3"], "shadow": {"color": "none"}, "soft_edge": 0}
```

A part of a shadow left out is PowerPoint's first preset's: `000000 alpha=40%`, 4 pt of blur, 3 pt
away, at 45 degrees. `angle` is to the page: a turned shape's shadow falls where the others' do.
A colour of `none` takes the shadow off, the theme's too; `inherit` gives the theme's back.
Every other effect of the shape (glow, reflection, inner shadow) stays. A shape that shows its
theme's effects states them itself from its first change on, as PowerPoint writes it.

`kind` is `linear` (with `angle`), `circle`, `rect` or `shape`: the last three go from position
0 in the middle outwards. A line fades with several colours in its `color`, evenly spread
(`accent1 > accent1 alpha=0%`): from its start to its end, an outline downwards.
`ppt_read_slides` (`geometry`) gives `gradient`, `shadow` and
`soft_edge` in the words the tools take, `effects_from: "theme"` where the shape states none of
its own, and `other_effects` by name; `describe` gives a background's `background_gradient`.
`ppt_compare_slides` compares `shadow` and `soft_edge`. A table, chart or diagram has none of its
own here: put a shape behind it.

### A table without a box

`ppt_add_table` without `box` puts the table in the slide's content area, for a drawing to place (`<use
href="$ref"/>` in `ppt_add_svg`), or to stay there. The summary says where: `no box given: put in the content area,
from x 40, y 120`. Empty placeholders there are deleted (`removed`), but a title and one that draws a box. On a layout
or master a box is needed.

### Row heights: the box is an upper bound

A row's height is a minimum (PowerPoint draws a row whose text needs more taller), so
`ppt_add_table` sets each row to its text's height and the frame to their sum; the box's
`h` is the most the table may take, and the summary says how much it does: `Added a 5x3
table 256.3: it takes 96 pt of the 276 pt box, each row its text's height (header row
19.2 pt); fill_box: true shares the rest among the body rows`. With `fill_box: true` the
body rows share the box (`its body rows share the 276 pt box (header row 19.2 pt)`); the
header keeps its text's height. Rows taller together than the box run past it, as they
always did: `it takes 340 pt, 64 pt past the 276 pt box, each row its text's height;
continue: true goes on over the next slides`. `insert_row` copies its `like` row's height
and `delete_row` takes its row's out of the frame; no other row changes. `set_heights` with
`rows` sets only those rows (`"rows": [0], "sizes": [24]`), `set_widths` with `columns`
only those columns. `ppt_set_shape`'s `h` on a table still rescales every row in
proportion and warns, naming the header row's new height.

Rows copied from a sample row keep its height, and PowerPoint keeps a row's stored height
when its text gets shorter (measured, round 54: `tools/table_fit_probe.py`), so a short
item leaves a wider gap than a long one. `check`, and the checks after a changing call,
name such a table in `row_slack` -- its rows stored taller than their text, when the gaps
differ from row to row -- with the fixing call: `{"tool": "ppt_edit_table", "target":
"256.3", "action": "fit_rows"}`. Rows of one height under a header as tall as its text, taller
only where a text needs it, are a design and are not named. `fit_rows` sets every row (or those
`rows` names) to its text's height and the frame to the rows' sum: `fit_rows on table 256.3: 5 row(s) set to
their text's height; frame 310 -> 208.8 pt`, with `fit` listing each row changed
(`{"row": 0, "from": 62.0, "to": 28.8}`, up to 40; `rows_left_out` counts the rest) and
`frame_h`; rows that already fit are no change. Any row height change keeps the frame's
height at the rows' sum as drawn, as PowerPoint writes it: rows set to 0 draw at their
text's height and the frame takes that, not 0.

**A table that ends at a line.** With `end`, `fit_rows` makes the last row end at that y on the slide:

```json
{"doc": "d1", "target": "256.7", "action": "fit_rows", "end": 262}
{"heights": [19.8, 57.6, 26.1, 32.4, 26.1], "end": 262.0, "text": "10.5 pt, 1.5 smaller"}
```

The header keeps its text's height; the other rows (or those `rows` names) share the rest, alike but for one
whose text needs more. Text that does not fit gets smaller by half points, all of it by as much and with the
space around its paragraphs, as little as it must: not below `deck_format(min_text_size=...)` for tables, or
8 pt without one. It never gets larger than it was, and a later, larger `end` does not bring it back: the deck
does not say what it was. Where the smallest text is still too tall, the rows are as low as it allows, `past`
says by how much, and `note` which cell to shorten by how many characters. `targets` gives tables side by side
the same rows and one text size: `{"targets": ["256.7", "256.9"], "action": "fit_rows", "end": 420}`; they must
start at one height and have as many rows.

A line that `format_cells` asks for is seen along the whole edge, whichever cell of a merge is
named: PowerPoint draws what the upper (left) cell states, beside a merged cell sometimes what the
cells across the edge state, and never asks a covered cell (measured, decision
table-lines-2026-12-29), so the line is written on all it may ask. `check`, and the checks after a
changing call, name a line that only a cell PowerPoint does not ask states in `hidden_lines`, with the
`format_cells` call that draws it.

`inherit` takes away what a cell has of its own, so that its table style shows again: `"fill": "inherit"`, and for a line
`{"side": "all", "width": 0, "color": "inherit"}`, which goes from both cells of the edge. `none` and width 0 alone are
something of its own: no fill, no line. A cell that `style_by_value` coloured has a text colour too; the reply then names
the call that takes it away, `ppt_format_text` with `"color": "inherit"`, which works on any text: that of a shape with a
look has the look's colour again, and follows it.

`ppt_read_slides` `geometry` says where a table's rows and columns are, as drawn: `row_y` and `column_x` in
the entry's `table`, each with the end of the last, so a line or a marker goes there without arithmetic.

To place fewer rows, name them: a row range of the source, `t:items/#1:#9` (rows 1 to 9,
from 1, the last included) or `d:by_region/#10:` (row 10 to the last); each value keeps
its sources. `rows` smaller than the source is refused saying so: nothing is cut.

The provider SDKs read their keys from the environment (`ANTHROPIC_API_KEY`,
`OPENAI_API_KEY`). When the loop ends, `session.take_outputs()` holds what `save_document`
wrote, as bytes.

## Claude (Messages API)

```python
import anthropic

client = anthropic.Anthropic()
tools = toolbox.definitions("anthropic")
messages = [{"role": "user", "content": task}]
while True:
    response = client.messages.create(model="claude-sonnet-5-5", max_tokens=8000,
                                      system=system, tools=tools, messages=messages)
    messages.append({"role": "assistant", "content": response.content})
    calls = [block for block in response.content if block.type == "tool_use"]
    if not calls:
        break
    results = [(c.id, toolbox.dispatch(session, c.name, c.input)) for c in calls]
    messages.append(toolbox.render_results("anthropic", results))   # tool_result blocks
```

## OpenAI (Responses API)

```python
from openai import OpenAI

client = OpenAI()
tools = toolbox.definitions("openai-responses")
items = [{"role": "user", "content": task}]
while True:
    response = client.responses.create(model="gpt-6", instructions=system, tools=tools,
                                       input=items)
    items += response.output
    calls = [item for item in response.output if item.type == "function_call"]
    if not calls:
        break
    results = [(c.call_id, toolbox.dispatch(session, c.name, c.arguments)) for c in calls]
    items += toolbox.render_results("openai-responses", results)    # function_call_output items
```

## OpenAI (Chat Completions)

```python
from openai import OpenAI

client = OpenAI()
tools = toolbox.definitions("openai-chat", groups=["ppt_graphics", "ppt_objects"])
messages = [{"role": "system", "content": system}, {"role": "user", "content": task}]
while True:
    reply = client.chat.completions.create(model="gpt-6", tools=tools,
                                           messages=messages).choices[0].message
    messages.append(reply)
    if not reply.tool_calls:
        break
    results = [(c.id, toolbox.dispatch(session, c.function.name, c.function.arguments))
               for c in reply.tool_calls]
    messages += toolbox.render_results("openai-chat", results)
```

A Chat Completions tool message is text only, so `render_results` follows the tool
messages with one user message carrying the images (a `render`'s PNGs), each labelled with
its call. `dispatch` takes the arguments as a dict or as the JSON string OpenAI sends, and
never raises for the model's mistakes: an error comes back as a result the model can read,
naming the valid options where there are some.
