# Font files

Back to the [README](../README.md).

The `[fonts]` extra is the **`ooxml-fonts`** distribution: the OFL-licensed font
files the metric tables were measured from (`python/ooxml-fonts`), which ooxml-core depends
on. `ooxml_common.fonts` finds it by import name alone. It is not on PyPI; install it from
the checkout:

```sh
pip install -e ../ooxml-fonts
```

The tests that need the files skip with a reason when it is absent.

No Microsoft font file enters this repository in any form. The tables record
measurements of those designs, which are facts; the files are not ours to redistribute.
`ooxml_common.fonts.office` reads installed faces where they are, in memory, and only
numbers and paths leave it.

## An application's own font folders

An application that keeps licensed faces in a folder of its own -- not one the
operating system searches -- names it in one of two ways:

- **explicitly**, `font_dirs=[...]` (docx2svg's `ConvertOptions`, its PNG functions and
  `--font-dir`; `Toolbox(font_dirs=...)` in the agent tool layer);
- **in the environment**, `OOXML_FONT_DIRS`: folders separated by `os.pathsep` (`:` on
  macOS and Linux, `;` on Windows).

Precedence: the explicit argument, else `OOXML_FONT_DIRS`, else none. An explicit empty
list means none: the variable is not read. Whichever applies is **added** to the
operating system's folders and searched **before** them; nothing is taken away. Folders
under a named folder are read too, as a rasteriser reads them.

The Rust core resolves it, with which folders Word searches on a machine, the folder walks
kept per process and the warning for a folder on a slow file system (logger
`ooxml_core.fonts`): ooxml-fonts' `machine` and `slowfs` modules, reached from Python as
`ooxml_core.user_font_dirs` and `ooxml_core.word_font_folders`. As with every installed
face, the files are read where they are; none is copied.

## What the rasteriser is handed

`ooxml_common.fonts.rasterdb`'s `load_order()` is every file resvg loads for the files and
folders it is handed, in its order -- the files as named, then each folder walked -- and
`file_stamps()` the same with each file's time and size, which a cache of rasterisations
keys on. Nothing is copied: the files are named where they are.

## Text as outlines

`ooxml_common.outlines.outline_text(svg, fonts)` writes every `<text>` of an SVG as the
paths of its glyphs, so the SVG needs no font where it is viewed: a browser that cannot
be sent a face (its licence does not allow serving it as a web font) still draws the
page as the PNG draws it. The renderers call it for `ConvertOptions(text="outlines")`;
`fonts` is the `FontSetup` a rasterisation is handed (files, folders, whether the
system's fonts are loaded, the generic families), or a function giving it per
`font-family` value for a page drawn in passes.

**The PNG's faces, shaping and positions.** It follows resvg 0.48 (resvg-py 0.5), read
from its source: resvg's font database -- the system's fonts, then the files, then the
folders, each face under its typographic family, the CSS best match of the first family
of a stack any face answers to -- and usvg's fallback to the first loaded face that maps a
character the face lacks; harfrust's shaping (the default features: ligatures, contextual
alternates, kerning from `GPOS` or the legacy `kern` table, mark positioning; a variable
face at the weight, width and optical size asked for); usvg's layout (text chunks at each
positioned character, `text-anchor`, `dx`/`dy`, `baseline-shift`, `letter-spacing`,
`word-spacing`, `textLength`, underline and line-through from the face's own metrics);
TrueType outlines, components and `gvar` variations, and CFF. Rasterised with resvg, an
outlined page draws the pixels the text draws: over the pptx2svg and docx2svg corpora the
largest difference is an anti-aliased edge pixel or two (pptx2svg's and docx2svg's
CHANGELOGs have the numbers).

**What stays text**, reported as a `KeptText` with why: right-to-left and complex-script
text (Arabic, Hebrew, the Indic scripts, Thai...), a face whose glyphs are pictures (an
emoji face: `COLR`, `sbix`, `CBDT`, `SVG`) or `CFF2` outlines, a span no loaded face
answers to, `textPath`, `rotate`, vertical writing, small caps, and an SVG with a
`<style>` sheet. Text no face has a glyph for is drawn as the face's missing-glyph box,
as resvg draws it (`Outlined.missing`).

**Size.** A glyph is defined once, in font units, and every use of it is a reference
(`<use>`) in a group scaled by its run's size: repeated letters cost a reference each
(about 31 bytes), and the characters of a line placed one by one are one group. A run with
a stroke, a translucent fill or a paint server is one path, as resvg draws it. Path data is
relative, rounded once, with `t`/`s` for smooth curves and separators only where needed.
A page carries its own definitions, unless the pages share one set: `outline_text(svg,
fonts, glyphs={})` puts them into the caller's dict and the page only references them;
`glyph_sheet(glyphs)` is the set as one hidden `<svg>` to put once in an HTML page that
shows the pages inline, and `embed_glyphs(svg, glyphs)` makes one page standalone again
(the renderers: `ConvertOptions(glyphs={})`). A made-up 49-slide deck's outlines are 3.1
times its text with one set (4.1 times gzipped), a 24-page report's 2.3 times (1.2).

**Ids that do not move.** A glyph's id is made of its outline (`glyph_id`: `g` and six
base 62 digits of its path data's hash, one more where a shorter one is another outline's),
so it is the same on every page, in every render and whatever folder the face was read
from; two definitions under one id are the same path, so pages inlined together cannot
draw each other's glyphs wrongly. A page's `<defs data-outline-glyphs="">` lists them in
the order of their first use; a viewer that splits a page by shape orders each shape's by its own first use, so that an edit elsewhere does
not change it.

**Selectable text.** `selectable=True` (`ConvertOptions(selectable_text=True)`) keeps
each text after its outlines, transparent (`fill-opacity` and `stroke-opacity` 0, marked
`data-text-layer`), so a viewer can select, search and copy it; the outlines are
`aria-hidden`. A browser lays that text out with its own fonts, so a selection follows
the drawn glyphs only approximately.

**What goes into the SVG: glyph shapes, not fonts.** The outlines are the shapes of the
glyphs the page uses, as paths; no font file, and no table of one (no character map, no
hinting, no kerning), is copied into the SVG, and the text cannot be set again in that
face from it. Whether a face's licence allows its glyphs to be shown as outlines in a
document is the licence's question, as it is for a PDF that draws them; this package
does not answer it.
