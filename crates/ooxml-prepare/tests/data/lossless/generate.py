"""Made-up lossless JPEGs (and the JPEGs prepare still refuses) for tests/lossless.rs.

Each picture is a 37 x 23 gradient of the depth: sample (x, y) is, channel by channel,
x * max // 36, y * max // 22 and (x + y) * max // 58 (grey: the first), max = 2^bits - 1.
The files are written by libjpeg-turbo's cjpeg (3.1.2 made the ones checked in):

    python3 generate.py            # in this folder, cjpeg on PATH

grey_<bits>.jpg / rgb_<bits>.jpg   lossless (SOF3), predictor 1, at 4, 8, 12 and 16 bits
arithmetic.jpg                     arithmetic-coded sequential (SOF9), 8-bit
arithmetic_progressive.jpg         arithmetic-coded progressive (SOF10), 8-bit
dct_12.jpg                         12-bit extended sequential DCT (SOF1)

How a deeper sample is shown at 8 bits (measured, not run in CI): djpeg writes the samples
as a PNM whose maxval is 2^bits - 1, and Pillow 13 reads that PNM to 8 bits as
round(v * 255 / max), half up; Pillow does not open a lossless JPEG of any depth but 8.
"""

import struct
import subprocess

W, H = 37, 23


def pnm(path, channels, bits):
    top = (1 << bits) - 1
    with open(path, "wb") as f:
        f.write(f"{'P5' if channels == 1 else 'P6'}\n{W} {H}\n{top}\n".encode())
        for y in range(H):
            for x in range(W):
                values = [x * top // (W - 1), y * top // (H - 1), (x + y) * top // (W + H - 2)]
                for v in values[:channels]:
                    f.write(struct.pack(">H", v) if top > 255 else bytes([v]))


def cjpeg(source, out, *args):
    subprocess.run(["cjpeg", *args, "-outfile", out, source], check=True)


for bits in (4, 8, 12, 16):
    pnm("grey.pgm", 1, bits)
    pnm("rgb.ppm", 3, bits)
    cjpeg("grey.pgm", f"grey_{bits}.jpg", "-precision", str(bits), "-lossless", "1")
    cjpeg("rgb.ppm", f"rgb_{bits}.jpg", "-precision", str(bits), "-lossless", "1")
    if bits == 8:
        cjpeg("rgb.ppm", "arithmetic.jpg", "-arithmetic")
        cjpeg("rgb.ppm", "arithmetic_progressive.jpg", "-arithmetic", "-progressive")
    if bits == 12:
        cjpeg("rgb.ppm", "dct_12.jpg", "-precision", "12")
