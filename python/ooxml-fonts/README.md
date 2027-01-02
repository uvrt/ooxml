# ooxml-fonts

The open fonts the ooxml packages draw slides with. ooxml-core depends on it, so

```sh
pip install ooxml-core
```

installs it too; nothing imports it by hand. A deck's slides are drawn with these files and
no system font, so the same deck gives the same pixels on every machine.

## What is in here

| Family | Stands in for | Licence |
| --- | --- | --- |
| Carlito | Calibri, Calibri Light (same advance widths) | SIL OFL 1.1 |
| Arimo | Arial, Helvetica, Liberation Sans (same advance widths) | SIL OFL 1.1 |
| Tinos | Times New Roman, Times, Liberation Serif (same advance widths) | SIL OFL 1.1 |
| Cousine | Courier New, Courier, Liberation Mono (same advance widths) | SIL OFL 1.1 |
| Caladea | Cambria (drawn only: its widths differ) | SIL OFL 1.1 |
| Noto Sans JP | Japanese and Chinese text: MS Gothic, Meiryo, Yu Gothic, MS Mincho, SimSun... (no Hangul) | SIL OFL 1.1 |
| Lato | itself | SIL OFL 1.1 |
| Raleway | itself | SIL OFL 1.1 |
| Open Sans | itself (static Light, Regular, SemiBold and Bold, each with its italic) | SIL OFL 1.1 |
| Noto Sans Symbols 2 | Wingdings, Webdings, Symbol when absent: their pictures drawn as the Unicode characters they stand for | SIL OFL 1.1 |
| Noto Sans Math | no font: draws the arrows (⟶ ↻ ⇑ ⟹ ↩) and maths signs none of the others has | SIL OFL 1.1 |

An application's own font folders (`font_dirs`, `OOXML_FONT_DIRS`) are read before these.

Windows and Office have Open Sans 1.10, not the 3.003 shipped here. A slide's text in the files here is measured by 1.10's
advances and letter pairs, so its lines break where PowerPoint breaks them, and is drawn with 3.003's letters. To draw with 1.10
as well, or to measure by another version, put its files in a folder of `font_dirs`: a file found there goes by its own numbers.

## Licences

The Python module is MIT. **The font files are not.** Each family is licensed under the
SIL Open Font License 1.1 and its full licence text ships alongside it in
`src/ooxml_fonts/licenses/` (`<Family>-OFL.txt`), with its copyright line -- among them:

* **Noto Sans JP** — Copyright 2014–2021 Adobe (<http://www.adobe.com/>), with Reserved
  Font Name 'Source'.
* **Carlito** — Copyright 2013 The Carlito Project Authors, with Reserved Font Name
  "Carlito".
* **Lato** — Copyright (c) 2010–2014 by tyPoland Łukasz Dziedzic
  (<team@latofonts.com>), with Reserved Font Name "Lato".
* **Raleway** — Copyright 2010 The Raleway Project Authors (<impallari@gmail.com>), with
  Reserved Font Name "Raleway".
* **Arimo, Tinos, Cousine** (The Arimo, Tinos and Cousine Project Authors),
  **Caladea** (The Caladea Project Authors), **Open Sans** (Copyright 2020 The Open Sans
  Project Authors, no Reserved Font Name), **Noto Sans Symbols 2** and **Noto Sans Math**
  (The Noto Project Authors).

The files are redistributed byte-for-byte as published on
[Google Fonts](https://github.com/google/fonts); none has been subsetted, renamed or
otherwise modified, so the Reserved Font Name clauses are satisfied. Open Sans is the
exception to the source, not to the rule: Google Fonts publishes it only as variable files,
so its eight static faces come byte-for-byte from its upstream,
[googlefonts/opensans](https://github.com/googlefonts/opensans) `fonts/ttf/` at commit
`bd7e37632246` (Version 3.003, the commit Google Fonts pins), SHA-256:

| File | SHA-256 |
| --- | --- |
| `OpenSans-Light.ttf` | `3472097ec4d9e57228cbfad3c9911e53923664d3df86568d0b05d674399e034e` |
| `OpenSans-LightItalic.ttf` | `548dc557bcef26267d16f1afaf0770814a329c9f04a0168d396ca9d1ceafb16f` |
| `OpenSans-Regular.ttf` | `c53aceea2dcf5b4098099c0c4d0a061d17e178a049317b42a422b1a9f7f8eb59` |
| `OpenSans-SemiBold.ttf` | `4a413711684a9dd564ef0f1c10cb62b5d9f7eb6df2cff962f5341a6ecd5f64ae` |
| `OpenSans-SemiBoldItalic.ttf` | `c646a9aefc0e964f66487260639e375685328a6280856faea3e012c43fe9c56d` |
| `OpenSans-Bold.ttf` | `27da758f4dcac9a65abe914c13b463b42982b9909bc65713424099f4810bd1e6` |
| `OpenSans-Italic.ttf` | `93bc1bb6abf4e6b7c75d7131714061d5b57cc478abcabe4cb3519bb38fb917aa` |
| `OpenSans-BoldItalic.ttf` | `d672a770037104b6af45e1336b3d3c1729c8aea940f81e010f5a8a7319c29a21` |

Static, not variable, because a deck is laid out with each face's own advances: italic text
with the italic faces' (about 5% narrower than the upright's), as PowerPoint lays it out where
the italics are installed.

### The licensing boundary

**No Microsoft font is bundled or committed, ever.** Not in the wheel, not in the
repository, not in a test fixture. What the ooxml packages do publish is *measurements*:
advance widths, which are facts about a design -- the footing on which Carlito, Arimo and
Liberation exist at all. No outline, table or file of a Microsoft font is here.

**Everything this distribution ships is OFL.** It declares `MIT AND OFL-1.1`. A face is in
it only if it can be redistributed inside a wheel.

## Debian

The same faces are packaged as `fonts-crosextra-carlito`, `fonts-crosextra-caladea`,
`fonts-croscore`, `fonts-noto-cjk`, `fonts-lato`, `fonts-raleway` and `fonts-open-sans`. Those work when named
in `font_dirs`, but they are whatever version the distribution shipped; only this
distribution pins the exact files, and only pinned files give byte-identical PNGs across
machines.
