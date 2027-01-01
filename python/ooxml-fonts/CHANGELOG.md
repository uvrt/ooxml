# Changelog

## 0.1.4 -- v2027.01.01.1

### Added

- Noto Sans Math 3.000 (`NotoSansMath-Regular.ttf`, byte for byte from Google Fonts' `ofl/notosansmath`, SIL OFL 1.1, licence in
  `licenses/NotoSansMath-OFL.txt`), for arrows and maths signs none of the other fonts has. It is asked last, so no other character changes. The
  installed fonts grow by about 1 MB.

## 0.1.3 -- v2026.12.26

### Changed

- **Python 3.11 or later is required** (it was 3.10), as in every package of this release.
  ooxml-core's wheels also need glibc 2.28 or later.

## 0.1.2 -- v2026.12.25

### Added

- Open Sans Light and SemiBold, each with its italic (Version 3.003, byte for byte from
  googlefonts/opensans at commit `bd7e37632246`, SIL OFL 1.1). Slide text named `Open Sans Light`,
  `Open Sans SemiBold` or `Open Sans Semibold` is laid out, checked and drawn in them without a file
  of yours in `font_dirs`; where `font_dirs` has a copy, the package's is used, as for its other
  fonts. The installed fonts grow by about 600 KB.

## 0.1.1 -- v2026.12.18

### Added

- Open Sans: its static Regular and Bold (Version 3.003, byte for byte from googlefonts/opensans at commit `bd7e37632246`, SIL OFL 1.1, licence in `licenses/OpenSans-OFL.txt`), and "Open Sans" in `FAMILIES`. The wheel grows by about 300 KB.

- Open Sans Italic and Bold Italic (Version 3.003, byte for byte from googlefonts/opensans at commit `bd7e37632246`, SIL OFL 1.1): italic Open Sans text is laid out and drawn with its own italic faces, as PowerPoint lays it out where they are installed, instead of slanted from the upright ones. The wheel grows by about 300 KB.

## 0.1.0 -- v2026.12.10

### Added

- The first version: pptx2svg-fonts 0.2.0's files and licences, unchanged, under the name
  `ooxml-fonts` (module `ooxml_fonts`). ooxml-core depends on it and draws a deck's slides
  with it by default; `pptx2svg-fonts` is not published again.
