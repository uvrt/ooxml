"""The CMYK JPEG probes' pictures (PowerPoint's ``cmyk_jpeg_probe.py`` and Word's
``word/probes/cmyk_jpeg_probe.py``): eight flat patches of known inks, written as a four-channel
JPEG in each of the ways one is met, and the colours the candidate conversions make of them.
Imports nothing of an oracle's, so either probe can use it.

The pictures are written by this module's own baseline encoder: every patch is a whole number of
8 x 8 blocks of one value, so each block is its DC coefficient alone (quantised by 1: exact), and
the variants differ only in what the file says about its samples:

* ``adobe``: Adobe's APP14 (transform 0), the samples inverted (255 - ink), as Photoshop and
  Pillow write a CMYK JPEG;
* ``adobe-icc``: the same, with a CMYK profile embedded (APP2 ``ICC_PROFILE``), given by the
  probe's ``--profile PATH`` (``use_embedded``) and never kept here: one that draws visibly
  otherwise than macOS's Generic CMYK, such as Adobe's Euroscale Coated (installed with Adobe's
  applications);
* ``plain``: no APP14, the samples the inks themselves;
* ``ycck``: Adobe's APP14 (transform 2): the Adobe-inverted samples' complements (the inks C, M,
  Y) taken as RGB and stored as YCbCr (JFIF's matrix), the key inverted, as libjpeg's
  ``cmyk_ycck_convert`` (Photoshop's YCCK) writes one.
"""

from __future__ import annotations

import io
import struct
from pathlib import Path

import numpy as np

#: The patches' inks (C, M, Y, K, 0..255), four across and two down, each 64 px square.
INKS = [(0, 0, 0, 0), (255, 0, 0, 0), (0, 255, 0, 0), (0, 0, 255, 0),
        (0, 0, 0, 128), (243, 106, 15, 0), (40, 80, 0, 30), (100, 30, 180, 60)]
PATCH = 64
ACROSS, DOWN = 4, 2
SIZE = (ACROSS * PATCH, DOWN * PATCH)
VARIANTS = ("adobe", "adobe-icc", "plain", "ycck")
#: macOS's default CMYK profile.
PROFILE = Path("/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc")
#: The profile ``adobe-icc`` embeds: the probe's ``--profile`` (``use_embedded``).
EMBEDDED: Path | None = None


def use_embedded(profile: Path) -> None:
    """``profile`` is the CMYK profile ``adobe-icc`` embeds and ``embedded`` draws through."""
    global EMBEDDED
    EMBEDDED = profile


def _embedded() -> Path:
    if EMBEDDED is None:
        raise SystemExit("the adobe-icc variant needs a CMYK profile to embed: --profile PATH")
    return EMBEDDED

# Annex K.3.1: the luminance DC table (categories 0 to 11)
_DC_BITS = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0]
_DC_VALUES = list(range(12))


def _codes(bits: list[int], values: list[int]) -> dict[int, tuple[int, int]]:
    """Canonical Huffman codes: symbol -> (code, length)."""
    out, code, k = {}, 0, 0
    for length, count in enumerate(bits, 1):
        for _ in range(count):
            out[values[k]] = (code, length)
            code += 1
            k += 1
        code <<= 1
    return out


_DC = _codes(_DC_BITS, _DC_VALUES)


class _Bits:
    def __init__(self) -> None:
        self.out, self.acc, self.n = bytearray(), 0, 0

    def put(self, value: int, length: int) -> None:
        for i in range(length - 1, -1, -1):
            self.acc = (self.acc << 1) | ((value >> i) & 1)
            self.n += 1
            if self.n == 8:
                self.out.append(self.acc)
                if self.acc == 0xFF:
                    self.out.append(0)
                self.acc, self.n = 0, 0

    def finish(self) -> bytes:
        if self.n:
            self.put((1 << (8 - self.n)) - 1, 8 - self.n)
        return bytes(self.out)


def _segment(marker: int, body: bytes) -> bytes:
    return struct.pack(">HH", marker, len(body) + 2) + body


def _ycc(rgb: tuple[int, int, int]) -> tuple[int, int, int]:
    r, g, b = rgb
    clip = lambda v: int(min(255, max(0, round(v))))  # noqa: E731
    return (clip(0.299 * r + 0.587 * g + 0.114 * b), clip(128 - 0.168736 * r - 0.331264 * g + 0.5 * b),
            clip(128 + 0.5 * r - 0.418688 * g - 0.081312 * b))


def samples(variant: str, ink: tuple[int, int, int, int]) -> tuple[int, int, int, int]:
    """The four stored samples of a patch of ``ink`` in ``variant``."""
    c, m, y, k = ink
    if variant in ("adobe", "adobe-icc"):
        return (255 - c, 255 - m, 255 - y, 255 - k)
    if variant == "plain":
        return (c, m, y, k)
    if variant == "ycck":
        return (*_ycc((c, m, y)), 255 - k)
    raise ValueError(variant)


def jpeg(variant: str) -> bytes:
    """The patches as a baseline four-component JPEG in ``variant``."""
    return encode(variant, SIZE, PATCH, ACROSS, INKS)


#: The grid's steps an ink (0, 32, ..., 255) and its patches' side in pixels.
GRID_STEPS = 9
GRID_PATCH = 16


def grid_inks(steps: int = GRID_STEPS) -> list[tuple[int, int, int, int]]:
    """Every combination of ``steps`` levels an ink, C slowest, K fastest."""
    levels = [round(255 * n / (steps - 1)) for n in range(steps)]
    return [(c, m, y, k) for c in levels for m in levels for y in levels for k in levels]


def grid_side(steps: int = GRID_STEPS) -> int:
    """The grid's patches a row (and rows): a square of at least ``steps ** 4``."""
    return steps * steps


def grid_jpeg(steps: int = GRID_STEPS) -> bytes:
    """The CMYK grid (Adobe's inverted CMYK, no profile): ``grid_inks`` row by row, each patch
    ``GRID_PATCH`` px square, ``grid_side`` across: the samples Office's default CMYK
    conversion is measured on."""
    side = grid_side(steps)
    return encode("adobe", (side * GRID_PATCH, side * GRID_PATCH), GRID_PATCH, side, grid_inks(steps))


def encode(variant: str, size: tuple[int, int], patch: int, across: int,
           inks: list[tuple[int, int, int, int]]) -> bytes:
    """A baseline four-component JPEG in ``variant`` of ``size`` px: ``inks`` as square patches of
    ``patch`` px (a multiple of 8), ``across`` a row; past the last ink, white."""
    assert patch % 8 == 0 and size[0] % 8 == 0 and size[1] % 8 == 0
    width, height = size
    head = b"\xff\xd8"
    if variant != "plain":
        transform = 2 if variant == "ycck" else 0
        head += _segment(0xFFEE, b"Adobe" + struct.pack(">HHHB", 100, 0, 0, transform))
    if variant == "adobe-icc":
        profile = _embedded().read_bytes()
        chunks = [profile[i:i + 65000] for i in range(0, len(profile), 65000)]
        for n, chunk in enumerate(chunks, 1):
            head += _segment(0xFFE2, b"ICC_PROFILE\0" + bytes([n, len(chunks)]) + chunk)
    head += _segment(0xFFDB, b"\x00" + bytes([1] * 64))  # table 0: every step 1
    head += _segment(0xFFC0, struct.pack(">BHHB", 8, height, width, 4)
                     + b"".join(bytes([i, 0x11, 0]) for i in range(1, 5)))
    head += _segment(0xFFC4, b"\x00" + bytes(_DC_BITS) + bytes(_DC_VALUES))
    head += _segment(0xFFC4, b"\x10" + bytes([1] + [0] * 15) + b"\x00")  # AC: end of block only
    head += _segment(0xFFDA, b"\x04" + b"".join(bytes([i, 0x00]) for i in range(1, 5)) + b"\x00\x3f\x00")
    bits, previous = _Bits(), [0, 0, 0, 0]
    for by in range(height // 8):
        for bx in range(width // 8):
            n = (by * 8 // patch) * across + bx * 8 // patch
            ink = inks[n] if n < len(inks) else (0, 0, 0, 0)
            for comp, value in enumerate(samples(variant, ink)):
                dc = 8 * (value - 128)  # a flat block's DC with every step 1
                diff, previous[comp] = dc - previous[comp], dc
                size = abs(diff).bit_length()
                code, length = _DC[size]
                bits.put(code, length)
                if size:
                    bits.put(diff if diff > 0 else diff + (1 << size) - 1, size)
                bits.put(0, 1)  # end of block
    return head + bits.finish() + b"\xff\xd9"


def naive(ink: tuple[int, int, int, int]) -> tuple[int, int, int]:
    """sRGB as (255 - ink)(255 - key) / 255, no profile."""
    c, m, y, k = ink
    return tuple(round((255 - v) * (255 - k) / 255) for v in (c, m, y))


def through(profile: Path, ink: tuple[int, int, int, int]) -> tuple[int, int, int]:
    """sRGB of ``ink`` through a CMYK ``profile`` (Pillow's ImageCms, perceptual)."""
    from PIL import Image, ImageCms

    patch = Image.new("CMYK", (1, 1), ink)
    srgb = ImageCms.createProfile("sRGB")
    done = ImageCms.profileToProfile(patch, ImageCms.ImageCmsProfile(str(profile)), srgb, outputMode="RGB")
    return tuple(done.getpixel((0, 0)))


def profiled(ink: tuple[int, int, int, int]) -> tuple[int, int, int]:
    """sRGB through macOS's Generic CMYK profile."""
    return through(PROFILE, ink)


def embedded(ink: tuple[int, int, int, int]) -> tuple[int, int, int]:
    """sRGB through the profile ``adobe-icc`` embeds."""
    return through(_embedded(), ink)


def centres() -> list[tuple[float, float]]:
    """Each patch's centre as a fraction of the picture (x, y), in ``INKS`` order."""
    return [((i % ACROSS + 0.5) / ACROSS, (i // ACROSS + 0.5) / DOWN) for i in range(len(INKS))]


def read(image: np.ndarray) -> list[list[int]]:
    """The mean colour of the middle half of each patch of a drawn picture ``image``."""
    h, w = image.shape[:2]
    out = []
    for fx, fy in centres():
        x, y = fx * w, fy * h
        rx, ry = w / ACROSS / 4, h / DOWN / 4
        cut = image[round(y - ry):round(y + ry), round(x - rx):round(x + rx), :3]
        out.append([round(float(v)) for v in cut.reshape(-1, 3).mean(axis=0)])
    return out


def nearest(seen: list[int], candidates: dict[str, tuple[int, int, int]]) -> str:
    return min(candidates, key=lambda k: sum((a - b) ** 2 for a, b in zip(seen, candidates[k])))


if __name__ == "__main__":  # the pictures as decoders read them
    from PIL import Image

    for variant in VARIANTS:
        image = Image.open(io.BytesIO(jpeg(variant)))
        rgb = np.asarray(image.convert("RGB"))
        print(variant, image.mode, image.info.get("adobe_transform"), read(rgb))
    print("naive   ", [naive(i) for i in INKS])
    print("profiled", [profiled(i) for i in INKS])
