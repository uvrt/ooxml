# Font files

Back to the [README](../README.md).

The `[fonts]` extra is the **`ooxml-fonts`** distribution: the OFL-licensed font
files slides are drawn with (`python/ooxml-fonts`), which ooxml-core depends
on. `ooxml_common.fonts` finds it by import name alone. It is not on PyPI; install it from
the checkout:

```sh
pip install -e ../ooxml-fonts
```

The tests that need the files skip with a reason when it is absent.

No Microsoft font file enters this repository in any form. The measured tables
([tools/office-tables](../../../tools/office-tables/README.md)) record measurements of those
designs, which are facts; the files are not ours to redistribute.

## An application's own font folders

An application that keeps licensed faces in a folder of its own -- not one the
operating system searches -- names it in one of two ways:

- **explicitly**, `font_dirs=[...]` (docx2svg's `ConvertOptions`, its PNG functions and
  `--font-dir`; `Toolbox(font_dirs=...)` in the agent tool layer);
- **in the environment**, `OOXML_FONT_DIRS`: folders separated by `os.pathsep` (`:` on
  macOS and Linux, `;` on Windows).

Precedence: the explicit argument, else `OOXML_FONT_DIRS`, else none. An explicit empty
list means none: the variable is not read. Whichever applies is **added** to what is
searched, **before** it; nothing is taken away. Folders under a named folder are read too,
after the folder itself.

What such a folder holds is used first, for line breaks and for pictures alike:

- **Decks**: the application's face, then the font package's, then PowerPoint's measured
  widths. A font that is only installed on the computer is never used.
- **Word**: the application's face, then the ones installed where Word looks for them.
  Naming the system's own font folder makes all its fonts the application's, so they go first.
- **Charts and drawings** in either, as the text around them. Workbooks take no folder: a
  column's width is measured with the font package's faces and Office's widths.

It goes **by face**, not by family. A folder with only the regular of Open Sans gives the
regular; the bold and the italics stay the font package's. A variable font gives every weight
on its axis. Light and SemiBold are faces of their own, and so are Display, Text and Small cuts. A Calibri or Aptos you are licensed for
is measured from your file, not from our table. Of two files with the same face the first is used:
the first folder named, then the folder before the ones under it, then by file name. A character
your file lacks comes from the font PowerPoint or Word falls back to, not from our copy.

On the logger `ooxml_core.fonts` a file that cannot be used (damaged, cut short) is warned about once,
and at level `INFO` one line per family says which file and version each cut comes from.

The Rust core resolves it, with which folders Word searches on a machine, the folder walks
kept per process and the warning for a folder on a slow file system (logger
`ooxml_core.fonts`): ooxml-fonts' `machine` and `slowfs` modules, reached from Python as
`ooxml_core.user_font_dirs` and `ooxml_core.word_font_folders`. As with every installed
face, the files are read where they are; none is copied.
