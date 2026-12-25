"""Made-up TIFFs for tests/tiff.rs: every compression and layout prepare reads, and the kinds
it refuses. Each picture is 37 x 23 and its samples follow formulas tests/tiff.rs repeats:

    ramp(x, y, c, top)  channel c of (x, y) at depth top = 2^bits - 1:
                        c 0: x * top // 36, c 1: y * top // 22, c 2: (x + y) * top // 58,
                        c 3: (x * 3 + y * 5) * top // 218
    ink(x, y)           a bilevel pixel: 1 (black) where (x * 3 + y * 7) % 11 < 4 or x == y
    index(x, y)         a palette index: (x + 2 * y) % n, palette entry i = (i * 17, 255 - i * 13, i * 29 % 256)

The files written by Pillow (13, with libtiff) are checked to read back to exactly these
samples by Pillow itself; the ones Pillow does not write (tiles, planar, 2 and 4 bits,
premultiplied alpha, data before the IFD, the refused kinds) are written by `tiff()` here,
and Pillow reads those back too where it reads the kind. The JPEG ones are lossy: their
Pillow decode is saved beside them (<name>.png) and compared within a tolerance.

    ~/Documents/agent-work/venvs/r72-r4b/bin/python -I generate.py   # in this folder
"""

import io
import os
import struct
import zlib

import numpy as np
from PIL import Image

W, H = 37, 23


def ramp(channels, bits):
    top = (1 << bits) - 1
    y, x = np.mgrid[0:H, 0:W]
    planes = [x * top // 36, y * top // 22, (x + y) * top // 58, (x * 3 + y * 5) * top // 218]
    return np.stack(planes[:channels], axis=-1).astype(np.uint16 if bits > 8 else np.uint8)


def ink():
    y, x = np.mgrid[0:H, 0:W]
    return ((x * 3 + y * 7) % 11 < 4) | (x == y)


def palette(n):
    return [c for i in range(n) for c in (i * 17 % 256, (255 - i * 13) % 256, i * 29 % 256)]


def index(n):
    y, x = np.mgrid[0:H, 0:W]
    return ((x + 2 * y) % n).astype(np.uint8)


def check(name, expected):
    got = np.array(Image.open(name))
    assert got.shape == expected.shape and (got == expected).all(), name


def pillow(name, image, expected, **kw):
    image.save(name, **kw)
    check(name, expected)


# --- Pillow (libtiff for every compression) -------------------------------------------
rgb = ramp(3, 8)
for name, kw in {
    "rgb8_none": {"compression": "raw", "tiffinfo": {278: 5}},
    "rgb8_packbits": {"compression": "packbits"},
    "rgb8_lzw": {"compression": "tiff_lzw", "tiffinfo": {278: 4}},
    "rgb8_lzw_predictor": {"compression": "tiff_lzw", "tiffinfo": {317: 2, 278: 6}},
    "rgb8_deflate": {"compression": "tiff_adobe_deflate"},
    "rgb8_deflate_predictor": {"compression": "tiff_adobe_deflate", "tiffinfo": {317: 2}},
}.items():
    pillow(f"{name}.tif", Image.fromarray(rgb), rgb, **kw)
grey = ramp(1, 8)[..., 0]
pillow("grey8_lzw.tif", Image.fromarray(grey), grey, compression="tiff_lzw")
grey16 = ramp(1, 16)[..., 0]
pillow("grey16_none.tif", Image.fromarray(grey16), grey16, compression="raw")
pillow("grey16_lzw_predictor.tif", Image.fromarray(grey16), grey16, compression="tiff_lzw", tiffinfo={317: 2})
pillow("grey16_deflate_predictor.tif", Image.fromarray(grey16), grey16, compression="tiff_adobe_deflate",
       tiffinfo={317: 2})
p = Image.fromarray(index(16), "P")
p.putpalette(palette(16) + [0] * (768 - 48))
# palette pages are decompressed by prepare itself (tiff 0.11.3 does not decode them)
for name, kw in {
    "palette8_lzw": {"compression": "tiff_lzw"},
    "palette8_lzw_predictor": {"compression": "tiff_lzw", "tiffinfo": {317: 2, 278: 5}},
    "palette8_packbits": {"compression": "packbits", "tiffinfo": {278: 7}},
    "palette8_deflate_predictor": {"compression": "tiff_adobe_deflate", "tiffinfo": {317: 2}},
}.items():
    pillow(f"{name}.tif", p, index(16), **kw)
rgba = ramp(4, 8)
pillow("rgba8_lzw.tif", Image.fromarray(rgba, "RGBA"), rgba, compression="tiff_lzw")
la = ramp(2, 8)
pillow("greyalpha8_deflate.tif", Image.fromarray(la, "LA"), la, compression="tiff_adobe_deflate")
cmyk = ramp(4, 8)
pillow("cmyk8_lzw.tif", Image.fromarray(cmyk, "CMYK"), cmyk, compression="tiff_lzw")
bilevel = Image.fromarray(~ink())  # Pillow's "1": True is white
for compression in ("raw", "packbits", "tiff_ccitt", "group3", "group4"):
    # FillOrder 2 (bits lowest first) as libtiff writes it, for the CCITT codings: Pillow's
    # own writer (raw, packbits) does not reverse the bits it says are reversed
    for fill in (1, 2) if compression in ("tiff_ccitt", "group3", "group4") else (1,):
        name = f"bilevel_{compression.removeprefix('tiff_')}_fill{fill}.tif"
        pillow(name, bilevel, ~ink(), compression=compression, tiffinfo={266: fill, 278: 9})
# WhiteIsZero, as faxes usually are (Pillow reads 0 as white)
for compression in ("raw", "tiff_ccitt", "group4"):
    pillow(f"bilevel_{compression.removeprefix('tiff_')}_white_is_zero.tif", bilevel, ~ink(), compression=compression,
           tiffinfo={262: 0, 278: 9})
pages = [Image.fromarray(rgb), Image.fromarray(255 - rgb)]
pages[0].save("two_pages.tif", save_all=True, append_images=pages[1:], compression="tiff_lzw")
check("two_pages.tif", rgb)
for name, mode, source in (("jpeg_rgb", "RGB", rgb), ("jpeg_grey", "L", grey)):
    Image.fromarray(source, mode).save(f"{name}.tif", compression="jpeg", quality=90)
    Image.open(f"{name}.tif").convert("RGB").save(f"{name}.png")


# --- tiff(): what Pillow does not write ----------------------------------------------
def tiff(name, samples, photometric, bits, *, tile=None, rows=None, planar=False, compression=1,
         tags=(), packed=None, data_first=False, raw=None):
    """A little-endian TIFF of `samples` (H x W x n), uncompressed or Deflate (compression 8),
    in strips of `rows` rows or tiles of `tile` pixels, chunky or planar; `packed` gives the
    bytes of a row where samples are under 8 bits; `data_first` puts the IFD after the data."""
    n = samples.shape[2]
    planes = [samples[..., c:c + 1] for c in range(n)] if planar else [samples]
    chunks = []
    for plane in planes:
        if tile:
            for ty in range(0, H, tile):
                for tx in range(0, W, tile):
                    block = np.zeros((tile, tile, plane.shape[2]), plane.dtype)
                    part = plane[ty:ty + tile, tx:tx + tile]
                    block[:part.shape[0], :part.shape[1]] = part
                    chunks.append(block)
        else:
            chunks += [plane[y:y + (rows or H)] for y in range(0, H, rows or H)]
    data = raw or [packed(c) if packed else c.astype(c.dtype.newbyteorder("<")).tobytes() for c in chunks]
    if compression == 8:
        data = [zlib.compress(d) for d in data]
    entries = {256: (3, [W]), 257: (3, [H]), 258: (3, [bits] * n), 259: (3, [compression]),
               262: (3, [photometric]), 277: (3, [n]), 284: (3, [2 if planar else 1])}
    if tile:
        entries.update({322: (3, [tile]), 323: (3, [tile])})
    else:
        entries[278] = (3, [rows or H])
    entries.update(dict(tags))
    blob, at = bytearray(b"II*\0\0\0\0\0"), 8
    if data_first:
        offsets = []
        for d in data:
            offsets.append(len(blob))
            blob += d
    else:
        offsets = None
    counts = [len(d) for d in data]
    entries[324 if tile else 273] = (4, offsets or [0] * len(data))
    entries[325 if tile else 279] = (4, counts)
    ifd_at = len(blob) + len(blob) % 2
    blob += b"\0" * (ifd_at - len(blob))
    values_at = ifd_at + 2 + 12 * len(entries) + 4
    ifd, values = bytearray(struct.pack("<H", len(entries))), bytearray()
    for tag in sorted(entries):
        kind, vals = entries[tag]
        fmt = {3: "H", 4: "I", 7: "B", 11: "f"}[kind]
        raw = struct.pack(f"<{len(vals)}{fmt}", *vals)
        if len(raw) <= 4:
            ifd += struct.pack("<HHI", tag, kind, len(vals)) + raw.ljust(4, b"\0")
        else:
            ifd += struct.pack("<HHII", tag, kind, len(vals), values_at + len(values))
            values += raw + b"\0" * (len(raw) % 2)
    ifd += b"\0\0\0\0"
    blob += ifd + values
    if not data_first:
        offsets = []
        for d in data:
            offsets.append(len(blob))
            blob += d
        # the offsets now known: rewrite them
        entry = sorted(entries).index(324 if tile else 273)
        field = ifd_at + 2 + 12 * entry
        count = len(offsets)
        where = field + 8 if count == 1 else struct.unpack_from("<I", blob, field + 8)[0]
        struct.pack_into(f"<{count}I", blob, where, *offsets)
    struct.pack_into("<I", blob, 4, ifd_at)
    with open(name, "wb") as f:
        f.write(blob)


def bits_of(bits):
    def packed(chunk):
        rows = (np.unpackbits(row.astype(np.uint8)[:, None], axis=1)[:, 8 - bits:].ravel() for row in chunk[..., 0])
        return b"".join(np.packbits(row).tobytes() for row in rows)
    return packed


tiff("tiled_rgb8.tif", rgb, 2, 8, tile=16)
check("tiled_rgb8.tif", rgb)
tiff("tiled_rgb8_deflate.tif", rgb, 2, 8, tile=16, compression=8)
check("tiled_rgb8_deflate.tif", rgb)
tiff("planar_rgb8.tif", rgb, 2, 8, rows=7, planar=True)
check("planar_rgb8.tif", rgb)
rgb16 = ramp(3, 16)
tiff("planar_rgb16_deflate.tif", rgb16, 2, 16, rows=5, planar=True, compression=8)
tiff("rgb8_data_first.tif", rgb, 2, 8, rows=3, data_first=True)
check("rgb8_data_first.tif", rgb)
for bits in (2, 4):
    tiff(f"grey{bits}.tif", ramp(1, bits), 1, bits, rows=10, packed=bits_of(bits))
    check(f"grey{bits}.tif", ramp(1, bits)[..., 0] * (255 // ((1 << bits) - 1)))
for bits, compression in ((1, 1), (2, 1), (4, 1), (4, 8)):
    n = 1 << bits
    name = f"palette{bits}{'_deflate' if compression == 8 else ''}.tif"
    tiff(name, index(n)[..., None], 3, bits, packed=bits_of(bits), rows=6, compression=compression,
         tags={320: (3, [v * 257 for v in palette(n)[0::3] + palette(n)[1::3] + palette(n)[2::3]])})
    check(name, index(n))
palettes = {320: (3, [v * 257 for v in palette(16)[0::3] + palette(16)[1::3] + palette(16)[2::3]])}
tiff("palette4_tiled.tif", index(16)[..., None], 3, 4, packed=bits_of(4), tile=16, compression=8, tags=palettes)
check("palette4_tiled.tif", index(16))
premultiplied = ramp(4, 8).astype(np.uint32)
premultiplied[..., :3] = (premultiplied[..., :3] * premultiplied[..., 3:] + 127) // 255
tiff("rgba8_premultiplied.tif", premultiplied.astype(np.uint8), 2, 8, tags={338: (3, [1])})
# uncompressed bilevel stored lowest bit first (FillOrder 2), which Pillow's writer does not do
reversed_bits = lambda chunk: bytes(int(f"{b:08b}"[::-1], 2) for b in bits_of(1)(chunk))
tiff("bilevel_raw_fill2.tif", (~ink()).astype(np.uint8)[..., None], 1, 1, rows=9, packed=reversed_bits,
     tags={266: (3, [2])})
check("bilevel_raw_fill2.tif", ~ink())
# CCITT tiles wider than 16 bits count, the page in their first pixels and white past it: each
# tile's data is the one strip of a page of its size
for compression, coding in (("tiff_ccitt", 2), ("group3", 3), ("group4", 4)):
    page = np.ones((32, 65_552), bool)
    page[:H, :W] = ~ink()
    strip = io.BytesIO()
    Image.fromarray(page).save(strip, "tiff", compression=compression, tiffinfo={278: 32})
    of = Image.open(strip)
    at, size = of.tag_v2[273][0], of.tag_v2[279][0]
    name = f"bilevel_{compression.removeprefix('tiff_')}_wide_tile.tif"
    tiff(name, page[..., None], of.tag_v2[262], 1, tile=16, compression=coding, raw=[strip.getvalue()[at:at + size]],
         tags={322: (4, [65_552]), 323: (4, [32])})
    check(name, ~ink())
# YCbCr JPEG (4:2:0, as most JPEG TIFFs are): a baseline JPEG as the one strip, no tables
Image.fromarray(rgb).save("strip.jpg", quality=90, subsampling="4:2:0")
with open("strip.jpg", "rb") as f:
    tiff("jpeg_ycbcr.tif", rgb, 6, 8, compression=7, raw=[f.read()], tags={530: (3, [2, 2])})
Image.open("jpeg_ycbcr.tif").convert("RGB").save("jpeg_ycbcr.png")
assert np.abs(np.array(Image.open("jpeg_ycbcr.png")).astype(int) - np.array(Image.open("strip.jpg"))).max() <= 1
os.remove("strip.jpg")
# refused kinds (tiny, only their tags matter)
tiny = np.zeros((H, W, 1), np.uint8)
tiff("refused_float.tif", np.zeros((H, W, 1), np.float32), 1, 32, tags={339: (3, [3])})
tiff("refused_lab.tif", np.zeros((H, W, 3), np.uint8), 8, 8)
tiff("refused_g3_2d.tif", tiny, 0, 1, compression=3, tags={292: (4, [1])})
tiff("refused_old_jpeg.tif", tiny, 1, 8, compression=6)
tiff("refused_ycbcr_raw.tif", np.zeros((H, W, 3), np.uint8), 6, 8)
tiff("refused_lzw_fill2.tif", tiny, 1, 8, compression=5, tags={266: (3, [2])})
