"""ooxml-prepare's JPEG writer against libjpeg (through Pillow) at the same quality, on made-up
pictures: size and PSNR (each decoded by Pillow), and the writer's speed.  With `decode`, its
JPEG reader against libjpeg-turbo's decode of the JPEGs named (made-up ones), at 1/1 to 1/8
(Pillow scales a baseline JPEG only; a progressive one is compared at 1/1):
the largest and mean difference per channel (CMYK through the reader's inks-to-sRGB rule).

LOCAL ONLY: Pillow is not a dependency of any package, nor in any requirements, nor run in
CI.  Run it from a venv that has Pillow, after building the example:

    cargo build --release -p ooxml-prepare --example jpeg_encode
    python3 tools/jpeg_vs_pillow.py "$CARGO_TARGET_DIR/release/examples/jpeg_encode" [WORKDIR]
    cargo build --release -p ooxml-prepare --example jpeg_decode
    python3 tools/jpeg_vs_pillow.py decode "$CARGO_TARGET_DIR/release/examples/jpeg_decode" A.jpg [B.jpg ...]

Prints one JSON line per picture and quality.
"""

from __future__ import annotations

import io
import json
import math
import random
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter  # local venv only (see above)


def photo(width: int, height: int, seed: int) -> Image.Image:
    """Smooth light, soft shapes and grain: a made-up photo."""
    rng = random.Random(seed)
    small = Image.new("RGB", (max(width // 32, 2), max(height // 32, 2)))
    small.putdata([(rng.randrange(256), rng.randrange(256), rng.randrange(256))
                   for _ in range(small.width * small.height)])
    base = small.resize((width, height), Image.BICUBIC)
    draw = ImageDraw.Draw(base)
    for _ in range(40):
        x, y, r = rng.randrange(width), rng.randrange(height), rng.randrange(8, max(width // 8, 9))
        draw.ellipse((x - r, y - r, x + r, y + r), fill=(rng.randrange(256), rng.randrange(256), rng.randrange(256)))
    base = base.filter(ImageFilter.GaussianBlur(2))
    grain = Image.effect_noise((width, height), 12).convert("RGB")
    return Image.blend(base, grain, 0.08)


def screenshot(width: int, height: int) -> Image.Image:
    """Flat panels, lines and text: a made-up screenshot."""
    image = Image.new("RGB", (width, height), (246, 246, 248))
    draw = ImageDraw.Draw(image)
    draw.rectangle((0, 0, width, 48), fill=(40, 80, 160))
    draw.rectangle((0, 48, 220, height), fill=(230, 232, 236))
    for row in range(60, height - 20, 22):
        draw.text((240, row), f"Row {row // 22}: quarterly total 1,234.{row % 100:02d} for region North", fill=(20, 20, 20))
        draw.line((230, row + 19, width - 10, row + 19), fill=(210, 210, 215))
    for row in range(70, height - 20, 30):
        draw.text((16, row), f"Menu item {row // 30}", fill=(60, 60, 70))
    return image


def psnr(a: Image.Image, b: Image.Image) -> float:
    pa, pb = a.convert("RGB").tobytes(), b.convert("RGB").tobytes()
    mse = sum((x - y) ** 2 for x, y in zip(pa, pb)) / len(pa)
    return math.inf if mse == 0 else 10 * math.log10(255 * 255 / mse)


def decode(decoder: str, paths: list[str]) -> None:
    for path in paths:
        for denominator in (1, 2, 4, 8):
            image = Image.open(path)
            if denominator > 1:  # Pillow picks the scale whose size is at least the one asked
                image.draft(image.mode, (-(-image.width // denominator), -(-image.height // denominator)))
            image.load()
            with tempfile.NamedTemporaryFile() as raw:
                run = subprocess.run([decoder, path, str(denominator), raw.name], capture_output=True, text=True)
                ours = Path(raw.name).read_bytes()
            if run.returncode:  # one the reader does not read (arithmetic, lossless...): its reason
                print(json.dumps({"picture": Path(path).name, "refused": run.stderr.strip().splitlines()[-1:]}))
                break
            size = json.loads(run.stdout)
            if (size["width"], size["height"]) != image.size:
                continue  # too small for Pillow to scale this far
            if image.mode == "CMYK":  # Pillow's samples are the inks (Adobe's inverted ones turned back)
                px = image.tobytes()
                theirs = bytes((255 - v) * (255 - px[i + 3]) // 255 for i in range(0, len(px), 4) for v in px[i:i + 3])
            else:
                theirs = image.convert("RGB").tobytes()
            diff = [abs(a - b) for a, b in zip(ours, theirs)]
            print(json.dumps({"picture": Path(path).name, "scale": f"1/{denominator}", "size": image.size,
                              "max": max(diff), "mean": round(sum(diff) / len(diff), 5),
                              "seconds": size["seconds"]}))


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    if sys.argv[1] == "decode":
        decode(sys.argv[2], sys.argv[3:])
        return
    encoder = sys.argv[1]
    work = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(tempfile.mkdtemp())
    work.mkdir(parents=True, exist_ok=True)
    cases = [("photo-1536", photo(1536, 1536, 1)), ("photo-2048x1365", photo(2048, 1365, 2)),
             ("screenshot-1600x1000", screenshot(1600, 1000))]
    for name, image in cases:
        raw = work / f"{name}.rgb"
        raw.write_bytes(image.tobytes())
        png = io.BytesIO()
        image.save(png, "PNG")
        for quality in (50, 75, 85, 95):
            out = work / f"{name}-q{quality}.jpg"
            run = subprocess.run([encoder, str(raw), str(image.width), str(image.height), str(quality), "420", str(out)],
                                 check=True, capture_output=True, text=True)
            ours = json.loads(run.stdout)
            theirs = io.BytesIO()
            image.save(theirs, "JPEG", quality=quality, subsampling="4:2:0")
            print(json.dumps({
                "picture": name, "quality": quality, "png_bytes": len(png.getvalue()),
                "ours_bytes": ours["bytes"], "libjpeg_bytes": len(theirs.getvalue()),
                "ours_psnr": round(psnr(image, Image.open(out)), 2),
                "libjpeg_psnr": round(psnr(image, Image.open(io.BytesIO(theirs.getvalue()))), 2),
                "ours_mpx_per_s": ours["mpx_per_s"],
            }))


if __name__ == "__main__":
    main()
