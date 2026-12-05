"""The EXIF orientation probes' picture (PowerPoint's ``exif_orientation_probe.py`` and Word's
``word/probes/exif_orientation_probe.py``): a 240 x 160 px JPEG whose quadrants are red, green,
blue and yellow (top left, top right, bottom left, bottom right; the eight turnings of four
distinct corners are all distinct), with an EXIF ``Orientation`` (0x0112), and how to read which
way it was drawn. Imports nothing of an oracle's, so either probe can use it.
"""

from __future__ import annotations

import io

import numpy as np
from PIL import Image, ImageOps

#: The quadrant colours, top left, top right, bottom left, bottom right.
COLOURS = {"R": (220, 30, 30), "G": (30, 180, 30), "B": (30, 30, 220), "Y": (230, 210, 20)}
#: The stored pixels' size.
STORED = (240, 160)


def quadrants() -> Image.Image:
    w, h = STORED
    pixels = np.zeros((h, w, 3), np.uint8)
    for (top, left), name in zip([(0, 0), (0, 1), (1, 0), (1, 1)], "RGBY"):
        pixels[top * h // 2:(top + 1) * h // 2, left * w // 2:(left + 1) * w // 2] = COLOURS[name]
    return Image.fromarray(pixels)


def jpeg(orientation: int) -> bytes:
    """The picture as a JPEG (quality 95) whose EXIF says ``orientation``."""
    exif = Image.Exif()
    exif[0x0112] = orientation
    out = io.BytesIO()
    quadrants().save(out, "JPEG", quality=95, exif=exif.tobytes())
    return out.getvalue()


def named(rgb) -> str:
    return min(COLOURS, key=lambda k: sum((int(a) - b) ** 2 for a, b in zip(rgb, COLOURS[k])))


def corners(image: np.ndarray) -> str:
    """The colours at the centres of ``image``'s quadrants: top left, top right, bottom left,
    bottom right."""
    h, w = image.shape[:2]
    return "".join(named(image[round(y * h), round(x * w), :3]) for y, x in
                   [(0.25, 0.25), (0.25, 0.75), (0.75, 0.25), (0.75, 0.75)])


def expected(orientation: int) -> dict[str, str]:
    """The corners drawn from the stored pixels (``ignored``) and turned as the EXIF says
    (Pillow's ``ImageOps.exif_transpose``, ``applied``)."""
    stored = Image.open(io.BytesIO(jpeg(orientation)))
    return {"ignored": corners(np.asarray(stored.convert("RGB"))),
            "applied": corners(np.asarray(ImageOps.exif_transpose(stored).convert("RGB")))}


def verdict(seen: str, wants: dict[str, str]) -> str:
    return next((k for k, v in wants.items() if v == seen), "neither")
