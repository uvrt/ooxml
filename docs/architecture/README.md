# Architecture: one Rust core for Word, PowerPoint and Excel, Python as a thin layer

This document describes the design as it is: what the parts are, what each owns, what may depend on what,
and how a file becomes an edit, a picture and a saved file. Every change is held to it. Where it and the code
disagree on a rule, fix one of them in the same pull request.

- Why the less usual choices were made is in [decisions/](decisions/), one short record each. Code cites them by
  number (ADR-003).
- What one crate or module owns, and must not do, is in the header of its own source file. This document links
  there and does not repeat it.
- What changed and when is in git and in each package's `CHANGELOG.md`.
- Sections 1 to 12 are cited by number in the code. Keep the numbers.

## How a file moves through

```
bytes ─► package ─► version ─► tool call ─► new version ─► save ─► bytes
         (parts,    (immutable   (a read, or    (committed     (untouched parts copied raw,
          raw until   snapshot)    a transaction)  by the store)  touched parts written)
          read)          │
                         └─► resolve ─► lay out ─► paint ─► SVG ─► PNG
```

1. **Open.** `ooxml-zip` reads the archive within its limits. `ooxml-opc` makes a package of it, each part raw
   until something reads it. The host (`ooxml-host`) finds the format, and the session (`ooxml-session`) holds the
   document as that format keeps it, over one `ooxml-store` store.
2. **Read.** A tool call names a document. The host pins the version the call reads, and the format's handler
   (`ooxml-tools-word`, `-slides` or `-sheets`) runs on that version. No writer can change it meanwhile.
3. **Edit.** An editing handler prepares a transaction on its version and records what it read. The store commits
   it as a new version, or runs it again when another commit changed something it had read (section 5).
4. **Picture.** A version is resolved, laid out and painted to a display list. That is written as SVG, and a PNG is
   drawn from the SVG (section 8). What an edit did not change is reused (section 7).
5. **Save.** Parts no edit touched are copied as stored. Touched parts are written from their trees in one fixed form
   (section 4). A Word document with problems it did not open with is refused (`Session::save_checked`).

## 1. Goals and non-goals

**Goals**
- All document work runs in the Rust core. Python declares the tools to the model providers, adapts to each
  provider, and gives applications their sessions.
- The CPU an edit costs is in proportion to the change, not to the document, with many writers on one document.
- Results are what Office does, as measured
  ([ADR-019](decisions/019-measured-office-over-the-frozen-reference.md)). A behaviour that is not measured is refused
  or reported, not guessed.
- One code path per behaviour, in layered crates with typed errors.

**Non-goals**
- An MCP server, or tools that let a model run code.
- A formula calculator that guesses. A formula gives Excel's value, or says why it is not calculated
  ([`ooxml-formula`](../../crates/ooxml-formula/src/lib.rs)).
- PyPI. Releases are on GitHub ([Installing](../../README.md#installing)).
- Relying on free-threaded Python for speed: heavy work runs outside the interpreter lock on either build
  ([ADR-017](decisions/017-two-wheels.md)).

## 2. Standards

Rules marked *reviewed* have no automatic check.

1. **Layers.** Each crate has a place in the layer map and depends only on lower places (section 3). Checked by
   `cargo xtask check-layers`. Its list of exceptions is empty, and an exception needs a decision record.
2. **One owner per concept.** For example one sfnt reader, one line-filling loop with each application's rules as
   data, one colour engine and one address resolver per format. `cargo xtask check-helpers` holds this for the
   helpers that copy Python's behaviour, the CRC-32 and the XML escape tables. The rest is *reviewed*.
3. **Ports.** The core gets fonts, stored parts, the clock, the cache budget and cancellation through traits, carried
   with the limits and the locale in a `Context` ([`context.rs`](../../crates/ooxml-base/src/context.rs)). Adapters live
   in leaf crates.
4. **No global mutable state** (*reviewed*). Configuration is a value, never an environment variable read inside the
   core. A cache belongs to a document, session or host and goes with it. What is allowed as a `static`: tables
   made once from compiled-in data, counters, and a thread's scratch buffer. `ooxml-python-session` also keeps the
   font bundle's folder, the machine's font-folder scans and its slow-disk checks per process, and is where the
   environment is read.
5. **Typed errors.** Each crate has its own error type. In library code `unwrap`, `expect`, `panic!`, `todo!` and
   unchecked indexing are denied (`[workspace.lints]` in [`Cargo.toml`](../../Cargo.toml)). Tests may use them.
   A panic in a call is caught and answered (section 10).
6. **No unsafe code.** `unsafe_code` is forbidden in the whole workspace. Loosening it needs the owner's approval
   first. Never read another library's private memory layout.
7. **Dependencies.** Each has a line in [`DEPENDENCIES.md`](../../DEPENDENCIES.md) saying why, and a new one is asked
   for first. [`deny.toml`](../../deny.toml) checks licences, advisories, sources and duplicate versions. Copyleft is
   refused. MPL-2.0 would be acceptable only at file level, for the MTX decoder, and `deny.toml` allows no such crate.
   `Cargo.lock` is committed.
8. **Lints and documentation.** rustfmt, and clippy with warnings as errors, public items without documentation
   included. Every module's header says what it owns and what it must not do (*reviewed*).
9. **Size.**
   - A new Rust file has at most 800 lines, inline tests not counted. Checked by `cargo xtask check-file-length`. Longer
     files are listed in `xtask/long-files.txt`: each may be at most 20 lines over its row, and rows only go down.
   - A function has at most 80 lines and 7 arguments ([`clippy.toml`](../../clippy.toml)). An exception is an `allow` on
     that function. For arguments these are the Python bindings, whose keywords are the arguments
     (`ooxml-python-session`), and single functions in `ooxml-host`, `ooxml-prepare`, `ooxml-session`, `ooxml-tools-chart`,
     `ooxml-tools-sheets`, `ooxml-tools-slides` and `ooxml-tools-word`. Do not add to them.
10. **Generated code** is checked in, and a test fails when `cargo xtask codegen` would write something else
    ([ADR-005](decisions/005-generated-views.md)). Measured Office data is generated into data files and compiled in,
    never typed into Rust source. The tables of fonts, preset shapes, patterns and style names they are written from are in
    [`tools/office-tables`](../../tools/office-tables/README.md).
11. **No switches that choose a code path** (*reviewed*). A second way of computing something is a test's oracle and
    lives in the tests.

## 3. Crates and layers

A crate may depend only on a crate in a lower layer, or at a lower rank in its own layer. The map in
[`xtask/src/layers.rs`](../../xtask/src/layers.rs) is the authority; this is it in words. Each name links to the
header that says what the crate owns, what its API is and what it must not do.

**Layer 0: no format, no Office**

| Rank | Crate | What it is |
|---|---|---|
| 0 | [`ooxml-base`](../../crates/ooxml-base/src/lib.rs) | units, exact arithmetic, digests, limits, locale, the ports, Python's text and number rules |
| 1 | [`ooxml-xml`](../../crates/ooxml-xml/src/lib.rs) | the lossless immutable XML tree: parser, writer, patches, diff |
| 1 | [`ooxml-zip`](../../crates/ooxml-zip/src/lib.rs) | ZIP archives with raw copies; a saved file's chunks for a co-authoring host |
| 1 | [`ooxml-store`](../../crates/ooxml-store/src/lib.rs) | versions, transactions, history of one document of any format |
| 1 | [`ooxml-derive`](../../crates/ooxml-derive/src/lib.rs) | what every incrementally kept fact is built from |

**Layer 1: shared by the formats**

| Rank | Crate | What it is |
|---|---|---|
| 0 | [`ooxml-opc`](../../crates/ooxml-opc/src/lib.rs) | the package: parts, relationships, content types, save |
| 0 | [`ooxml-schema`](../../crates/ooxml-schema/src/lib.rs) | generated views of the shared namespaces, and child orders |
| 0 | [`ooxml-fonts`](../../crates/ooxml-fonts/src/lib.rs) | font files, Office's measured tables, which face a name means |
| 0 | [`ooxml-text`](../../crates/ooxml-text/src/lib.rs) | advances, break opportunities, line filling, hyphenation |
| 0 | [`ooxml-colour`](../../crates/ooxml-colour/src/lib.rs) | theme colours, transforms, contrast |
| 0 | [`ooxml-numfmt`](../../crates/ooxml-numfmt/src/lib.rs) | number formats, dates, locales |
| 0 | [`ooxml-style-names`](../../crates/ooxml-style-names/src/lib.rs) | Word's built-in style names in its languages |
| 0 | [`ooxml-markdown`](../../crates/ooxml-markdown/src/lib.rs) | Markdown in and out, without any document model |
| 0 | [`ooxml-provenance`](../../crates/ooxml-provenance/src/lib.rs) | records of where placed values came from |
| 1 | [`ooxml-data`](../../crates/ooxml-data/src/lib.rs) | the column store of CSV, TSV and JSON exports; knows no OOXML |

**Layer 2: drawing and calculating**

| Rank | Crate | What it is |
|---|---|---|
| 0 | [`ooxml-drawingml`](../../crates/ooxml-drawingml/src/lib.rs) | shapes, text bodies and SmartArt: read, resolved, laid out, edited |
| 0 | [`ooxml-formula`](../../crates/ooxml-formula/src/lib.rs) | Excel's formulas, over a host's cells |
| 0 | [`ooxml-scene`](../../crates/ooxml-scene/src/lib.rs) | the display list and its SVG writers |
| 1 | [`ooxml-metafile`](../../crates/ooxml-metafile/src/lib.rs) | EMF, EMF+ and WMF played into a scene |
| 1 | [`ooxml-chart`](../../crates/ooxml-chart/src/lib.rs) | charts: read, edited, laid out |
| 1 | [`ooxml-render`](../../crates/ooxml-render/src/lib.rs) | the DrawingML painter |
| 1 | [`ooxml-raster`](../../crates/ooxml-raster/src/lib.rs) | PNG from the written SVG, through resvg |
| 2 | [`ooxml-prepare`](../../crates/ooxml-prepare/src/lib.rs) | a picture part made ready for a vision model |

**Layer 3: one format's document**

| Rank | Word | PowerPoint | Excel |
|---|---|---|---|
| 0 | [`ooxml-word-model`](../../crates/ooxml-word-model/src/lib.rs): read, resolved, addressed | [`ooxml-slides`](../../crates/ooxml-slides/src/lib.rs): the deck model and its ids | [`ooxml-sheets`](../../crates/ooxml-sheets/src/lib.rs): the workbook read, calculated and written |
| 1 | [`ooxml-word-layout`](../../crates/ooxml-word-layout/src/lib.rs): lines and pages; [`ooxml-word-edit`](../../crates/ooxml-word-edit/src/lib.rs): the edits | [`ooxml-slides-layout`](../../crates/ooxml-slides-layout/src/lib.rs): the one inheritance resolver, fit, checks | |
| 2 | [`ooxml-word-pages`](../../crates/ooxml-word-pages/src/lib.rs): a document's laid-out pages, kept between versions | [`ooxml-slides-render`](../../crates/ooxml-slides-render/src/lib.rs): slides painted | |

**Layer 4: the tools**

| Rank | Crate | What it is |
|---|---|---|
| 0 | [`ooxml-tools-derive`](../../crates/ooxml-tools-derive/src/lib.rs) | the macro that makes a tool's schema from a struct |
| 1 | [`ooxml-tools`](../../crates/ooxml-tools/src/lib.rs) | the tool contract: specs, validation, results, refusals |
| 2 | [`ooxml-tools-shared`](../../crates/ooxml-tools-shared/src/lib.rs) | definitions of the tools every format serves |
| 2 | [`ooxml-tools-chart`](../../crates/ooxml-tools-chart/src/lib.rs) | the chart tools, over any format's document |
| 2 | [`ooxml-tools-pictures`](../../crates/ooxml-tools-pictures/src/lib.rs) | what a tool that places a picture reads |
| 2 | [`ooxml-tools-data`](../../crates/ooxml-tools-data/src/lib.rs) | the data tools over `ooxml-data` |
| 3 | [`ooxml-tools-word`](../../crates/ooxml-tools-word/src/lib.rs), [`ooxml-tools-slides`](../../crates/ooxml-tools-slides/src/lib.rs), [`ooxml-tools-sheets`](../../crates/ooxml-tools-sheets/src/lib.rs) | each format's tools |

**Layer 5: sessions**

| Rank | Crate | What it is |
|---|---|---|
| 0 | [`ooxml-session`](../../crates/ooxml-session/src/lib.rs) | open documents of any format, the tool registry, dispatch, memory |
| 1 | [`ooxml-session-word`](../../crates/ooxml-session-word/src/lib.rs), [`ooxml-session-slides`](../../crates/ooxml-session-slides/src/lib.rs), [`ooxml-session-sheets`](../../crates/ooxml-session-sheets/src/lib.rs) | each format as the session holds it |
| 2 | [`ooxml-host`](../../crates/ooxml-host/src/lib.rs) | a call from the name a model wrote to the reply it reads |

**Layer 6: outside**

| Rank | Crate | What it is |
|---|---|---|
| 0 | [`ooxml-python-session`](../../crates/ooxml-python-session/src/lib.rs) | the classes and functions of the Python module |
| 0 | [`xtask`](../../xtask/src/main.rs) | the workspace's own checks and code generation |
| 1 | [`ooxml-python`](../../crates/python/src/lib.rs) (`crates/python`) | the extension module `ooxml_core` |

[`ooxml-oracle`](../../crates/ooxml-oracle/src/lib.rs) is test support. It may depend on any crate, and only tests may
depend on it. `fuzz/` is a workspace of its own. `third_party/` holds the patched resvg and usvg
([PATCHES.md](../../third_party/PATCHES.md)).

A session knows no format. It reaches each through the `Format` and `FormatDoc` traits
([`format.rs`](../../crates/ooxml-session/src/format.rs)), and only `ooxml-host` puts the formats together.

## 4. The document model

**The tree.** Every XML part is an immutable, lossless tree ([ADR-003](decisions/003-persistent-tree.md)). An edit copies
the path from the root to the changed node and shares everything else, so a version is a cheap value. Parents and
positions come from cursors, not from the nodes. CDATA becomes text. Comments and processing instructions stay.

**Packages.** A package is a persistent map from part name to part. A part is raw until it is read, and is parsed once.
- A save keeps every part no edit changed byte for byte, its archive entry included, and keeps the order.
  Two saves with no edit between them are identical. `save_contract.rs` in `ooxml-session-word` holds every Word fixture
  to this.
- A touched part is written in one fixed form ([ADR-004](decisions/004-write-contract.md)).
- Archive entries that are not parts are kept. Two entries that name one part are refused.
- A format's save may bring derived parts up to date, such as a deck's `app.xml` or a workbook's calculated values.

**Views.** Generated types read a node and insert children in schema order
([ADR-005](decisions/005-generated-views.md)). They never rebuild what they do not change, so unknown content survives.

**Ids.** Each format has one address resolver: Word's
[`address`](../../crates/ooxml-word-model/src/address/mod.rs), a deck's [`ids`](../../crates/ooxml-slides/src/ids.rs) and a
workbook's [`address`](../../crates/ooxml-sheets/src/address/mod.rs).
- An address resolves on a version, or is refused with the options there are.
- An id once given is never given again, also after undo and after a reopen. The document keeps the ledger of ids it
  has had, and undo does not take it back.
- Reading never writes an id into a file. An edit does.

**Tracked changes are a strategy, not branches.** Every Word edit writes through one seam,
[`EditSink`](../../crates/ooxml-word-edit/src/sink/mod.rs). A `RevisionPolicy` decides there whether a change is written
as it is or as tracked changes, so each edit is written once. The final view is the result of accepting all changes.

**Formulas.** A workbook's formula values come from `ooxml-formula`. Where one is not calculated, the reply says so and
why. Nothing hides that, not even `IFERROR`, and only the branch taken by an `IF` counts. The rest of the rules are in the
headers of [`source`](../../crates/ooxml-sheets/src/source/mod.rs) and
[`calculated`](../../crates/ooxml-sheets/src/calculated/mod.rs).

## 5. Edits as transactions

Every edit is a transaction of `ooxml-store` ([ADR-006](decisions/006-edits-as-transactions.md)). The store knows no
format. A format supplies its model (`DocModel`): what a key, a change and a document are.

1. **Prepare** on a snapshot. The edit records every key it read and stages its changes. It may run more than once, so it
   has no effect outside the transaction.
2. **Commit.** The keys it read are compared with those written since its snapshot. Without a conflict its changes are
   moved past the other commits and published. The commit lock is held for the publish only.
3. **On a conflict** it is prepared again on the new version. After three tries (one, if it read the whole document) it
   runs behind the document's gate, where other commits wait and readers do not.

The contract that makes this correct: *everything an outcome depends on, applied or refused, is read through the
transaction*. Then every run equals running the edits one after another in commit order. For Word that means the target
blocks, the neighbours an ordering rule looks at, the list a number belongs to, the styles it resolves, and
the bookmarks and fields that reach into its range. Where a name or a text is looked up, the edit reads by condition
(`ReadPredicate`) instead of reading the whole document.

- **New ids** drawn while preparing are stand-ins. They are drawn again where the commit lands, so two writers who
  both add blocks do not conflict ([`drawn.rs`](../../crates/ooxml-word-edit/src/drawn.rs)).
- **Results.** What a change touched, the ids it made and its validation come from the change set, not from reading
  the document again.
- **A batch** is one transaction and one history step. A failed op is taken back alone, or refuses the whole batch
  when it is atomic ([`batch.rs`](../../crates/ooxml-host/src/batch.rs)).
- **Undo** makes a new version, and a version's sequence number (`Seq`) is never given twice. A caller can undo its own
  latest change, or the latest change to one slide or sheet, and is refused (`Entangled`) when later changes rest on it.
- **Another editor's version** of an open document comes in as one step by that editor
  ([`refresh.rs`](../../crates/ooxml-session/src/refresh.rs)). Theirs is the truth: our later steps that touched the same
  things are taken back and named, never merged silently. No undo of ours takes their step back.

## 6. Concurrency and memory

**Threads in the caller's process.** The core starts no processes, and Python calls it with the interpreter lock
released ([ADR-001](decisions/001-one-rust-core.md)). Every shared value is safe from any number of threads, and nothing
relies on the interpreter lock for safety.

- **Readers never wait.** They load the latest version without a lock and keep it as long as they need it.
- **Writers** prepare side by side. Locks are per document. A batch over several documents takes them in document order.
- **Layout runs when something asks for it.** One caller at a time uses a document's page engine.
- **Lanes inside a call**, such as drawing the pieces of a page, are scoped threads that end with the call.

**Memory.** A session has one `MemoryBudget` with an account per document
([`memory.rs`](../../crates/ooxml-session/src/memory.rs)). It bounds what can be made again, like painted pages. What
the versions in use need is counted beside it and never refused. Old versions live as long as the history or a reader
holds them, and the history keeps 50 steps unless configured.

**Cancelling.** A call stops at its deadline or when it is cancelled, by checking the `Cancel` port in its loops. It then
answers `timeout` and has changed nothing. Rust code cannot be killed from outside, so every loop must check, or be
bounded by the input limits (section 11).

## 7. Derived data

Every derived fact is a function of a version ([ADR-008](decisions/008-incremental-facts.md)). There are three kinds:

- **Per block:** remembered by the block's content. A changed block is a new key, so nothing is invalidated by hand.
- **Order-dependent**, such as list labels: kept in a `MonoidTree`, where one change costs O(log n).
- **Whole document**, such as counts of the ids in use: kept up to date from each change set.

A fact lives with its format, and a test compares it with the same fact computed from scratch.

**Identity comes from the index, never from a pointer.** Equal subtrees are shared, so two empty paragraphs can be one
element in memory. A block is named by its place and id in its part's index (`BlockKey`). An element's address may only
be the key of a memo whose value depends on that element's content alone. The other way round, a `BlockKey` is never the
key of a memo.

## 8. Layout and drawing

```
version ─► resolve    styles, numbering, inheritance, fields
        ─► measure    text shaped, lines broken
        ─► paginate   Word only: from the first changed page until pages agree again
        ─► geometry   where everything stands, per page or slide
        ─► paint      a display list
        ─► SVG        the typed writer ─► PNG (resvg)
```

- **Resolve once.** Render and edit use the same resolver: `ooxml-word-model` for Word and `ooxml-slides-layout` for decks.
- **Laying out again equals laying out in full**, byte for byte in the SVG. `relayout.rs` in `ooxml-word-layout` tests it.
- **Exact arithmetic.** Word's pagination uses integers and rationals. No floating-point number decides where a page ends.
- **One text engine.** `ooxml-fonts` says which face a name means and `ooxml-text` breaks the lines, under Word's rules or
  DrawingML's. A deck's face is answered in one place, `FaceResolver`, for layout, checks and drawing alike. A
  substituted face is reported.
- **Charts and metafiles** become drawable elements or a scene, not SVG text.
- **SVG is an output in its own right**: applications show it and tools return it. It is never changed to suit the PNG.
  A PNG is one more step, made by parsing that SVG in memory. No other code parses SVG we wrote
  ([ADR-010](decisions/010-png-from-the-svg.md)).
- **What cannot be laid out** as Office does is refused with the reason, not laid out another way.

## 9. The tools and Python

**A tool is one Rust struct.** `#[derive(ToolArgs)]` makes its schema, its validation and its tolerance for how models
write arguments. Its description is a Markdown file beside it. Its handler is a function of the arguments and a
version, or of the arguments and the document's editor. The attributes and their meaning are in
[`ooxml-tools-derive`](../../crates/ooxml-tools-derive/src/lib.rs) and
[`ooxml-tools`](../../crates/ooxml-tools/src/lib.rs). A tool registers itself where it is defined, and
[`registry.rs`](../../crates/ooxml-session/src/registry.rs) says what to touch to add one.

**One call, one pipeline.** The steps, from the name as written to the reply's warnings, are in the header of
[`pipeline.rs`](../../crates/ooxml-host/src/pipeline.rs). What a reply must do:

- a refusal carries a way out: the valid options, or a call that would work (`WayOut`);
- nothing is cut silently: what did not fit is said, with the call that asks for it;
- an edit that changes nothing succeeds and says so;
- what only the application needs, such as `touched` and timing, is kept out of the model's JSON.

**Tool calls are JSON in and out** ([ADR-011](decisions/011-json-across-the-boundary.md)). Images and files travel beside
it as bytes.

**`ooxml_core` is internal.** Only `ooxml-edit` and `docx2svg` import it, along with the core's own tests, the oracle
and two release tools. `tools/test_core_boundary.py` checks this. Applications use `ooxml_edit.tools`. One toolbox has
one Rust host, which holds every format. A set of limits, font folders or a locale of a session's own gets a host of
its own ([`hosted.py`](../../python/ooxml-edit/src/ooxml_edit/tools/hosted.py)).

**What stays in Python:**
- the provider adapters, which turn the exported specs and the replies into each provider's form;
- `Toolbox` and its sessions, the system prompt, the roles and the logging;
- each format package's definitions and settings, and its reading of files as Markdown;
- **the runners for an application's own tools:** `WorkerPool`, `SubprocessPool`, `InProcess` and `ThreadRunner`, chosen
  with `Toolbox(runner=...)`. The core needs none of them, but they are public API: applications run their own Python
  tools through the toolbox. Do not remove them as leftovers.
  ([TOOLS.md](../../python/ooxml-edit/docs/TOOLS.md))

**Applications can follow a document** without polling its files: a live view and a changes feed give the pages or slides
that changed since a token ([Word's](../../crates/ooxml-session-word/src/feed/mod.rs),
[a deck's](../../crates/ooxml-session-slides/src/feed.rs)).

**Wheels.** `ooxml-core` is built once for all ordinary Pythons and once for free-threaded Python
([ADR-017](decisions/017-two-wheels.md)). The other packages are pure Python.

## 10. Errors

- A crate's own error becomes a `ToolError` in its format's tool crate. There are eleven codes
  ([`error.rs`](../../crates/ooxml-tools/src/error.rs)). `not_found`, `invalid_arguments`, `ambiguous` and `refused`
  cannot be made without a way out.
- **A panic never reaches the host.** The session and the host catch it and answer `internal`, saying whether the document
  changed, with the same call as the way out ([`panics.rs`](../../crates/ooxml-session/src/panics.rs)). It is counted in
  `SessionStats::panics`, and the gates fail on any.
- Warnings and facts are typed values in the reply, not log lines.
- `ooxml-edit` logs each call, and every `internal` reply at ERROR, in one place
  ([`logs.py`](../../python/ooxml-edit/src/ooxml_edit/tools/logs.py)). Arguments are logged only when the application asks
  for it.
- Counters are read from the session (`SessionStats`) and from each store (`StoreStats`).

## 11. Untrusted input

Every document, picture, font and data file is untrusted. Limits are values with defaults
([`limits.rs`](../../crates/ooxml-base/src/limits.rs)):

- **ZIP:** entries, sizes and compression ratio. A nested package counts against the package it is in.
- **XML:** depth, attributes, name and text length, nodes. External references are never fetched and a DTD is never
  expanded. An internal DTD subset, and an entity reference in an attribute, are refused.
- **Pictures** are charged against a budget by the size in their header, before decoding
  ([`budget.rs`](../../crates/ooxml-raster/src/budget.rs)). A picture an SVG links to outside itself is never opened.
- **Metafiles:** records, points, pixels, nesting and output.
- **Formulas:** length, depth and the cells one calculation reads. Past them the value is "not calculated".
- **Calls:** a deadline and a cancellation (section 6).

The fuzz targets in [`fuzz/fuzz_targets`](../../fuzz/fuzz_targets) run every night. A parser of untrusted bytes gets one,
and a crash becomes a test (*reviewed*).

## 12. Tests

- **Properties.** The store against a serial replay, and its commit under loom. Every derived fact against a full
  computation. Laying out again against laying out in full. The XML writer against the frozen Python
  (`tools/rust_oracles.py`).
- **The frozen reference.** `ooxml-oracle` compares tools and renders with recorded answers of the earlier Python packages.
  Each difference is registered with its reason: a measurement or a ruling
  ([`decisions.toml`](../../crates/ooxml-oracle/decisions.toml)). The format of the cases is in
  [cases/README.md](../../crates/ooxml-oracle/cases/README.md).
- **Office's behaviour is measured, not transcribed** ([ADR-019](decisions/019-measured-office-over-the-frozen-reference.md)).
  The probes and what they observed are in `crates/ooxml-oracle/word`, `powerpoint` and `excel`. EMF and WMF follow
  Windows. Where a screenshot and a PDF from Office differ, the screenshot counts.
- **Which test runs when** is in the workflows and [`tools/ci.py`](../../tools/ci.py). The end-to-end gates are
  [`tools/gates.py`](../../tools/gates.py). Nightly budgets hold memory and allocations
  ([`tools/budgets.py`](../../tools/budgets.py)). Their times only warn.
- **One integration-test program per crate** (*reviewed*). Each file directly in `tests/` is a program of its own, linked
  again after every change below it.
  - Add a module to `tests/integration/main.rs` instead, and keep shared helpers there once.
  - Run one module with a filter: `cargo test -p ooxml-word-layout --test integration relayout::`.
  - A test that needs its own process stays a file of its own: loom, allocation and memory counts, benchmarks, tests that
    start processes.
  - `ooxml-formula`, `ooxml-prepare` and `ooxml-raster` have several ordinary programs. Do not add more.
