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
list means none: the variable is not read. Whichever applies is **added** to the
operating system's folders and searched **before** them; nothing is taken away. Folders
under a named folder are read too, as a rasteriser reads them.

The Rust core resolves it, with which folders Word searches on a machine, the folder walks
kept per process and the warning for a folder on a slow file system (logger
`ooxml_core.fonts`): ooxml-fonts' `machine` and `slowfs` modules, reached from Python as
`ooxml_core.user_font_dirs` and `ooxml_core.word_font_folders`. As with every installed
face, the files are read where they are; none is copied.
