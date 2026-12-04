"""CPython's repr of doubles, the oracle for ooxml-base's `repr_float`.

`python3 sweep.py [N [SEED]] [FILE...]` writes `<the double's bits, 16 hex digits> <repr>`
per line:
- N doubles of random bits (every exponent);
- N random decimals of 1 to 17 significant digits;
- N ties: doubles whose repr is one of two shortest digit strings equally near it, where
  Python picks the even one (Rust's `{:e}` picks the greater);
- the `want` of every line of the vector FILEs given (generate.py's).

The checked-in fixture is `python3 sweep.py 600 > repr.txt` (seed 20261204).
"""
import json
import random
import struct
import sys
from decimal import Decimal


def bits(x):
    return struct.unpack('<Q', struct.pack('<d', x))[0]


def line(x):
    return f"{bits(x):016x} {x!r}"


def tied(x):
    """Whether another shortest digit string reads back as x too (the last digit one off)."""
    sign, digits, exponent = Decimal(repr(x)).as_tuple()
    last = Decimal((0, (1,), exponent))
    value = Decimal(repr(x))
    return any(float(value + step) == x for step in (last, -last)) and len(digits) > 1


def main():
    args = sys.argv[1:]
    n = int(args.pop(0)) if args and args[0].isdigit() else 600
    seed = int(args.pop(0)) if args and args[0].isdigit() else 20261204
    r = random.Random(seed)
    for _ in range(n):
        x = struct.unpack('<d', struct.pack('<Q', r.getrandbits(64)))[0]
        if x == x and abs(x) != float('inf'):
            print(line(x))
    for _ in range(n):
        digits = r.randrange(1, 18)
        x = float(f"{r.randrange(10**(digits - 1), 10**digits)}e{r.randrange(-330, 310)}")
        if abs(x) != float('inf'):
            print(line(-x if r.random() < 0.5 else x))
    found = 0
    while found < n:
        # ties are common where a double has few bits below the point: 2^44 to 2^56
        x = float(r.randrange(2**52, 2**53)) * 2.0 ** r.randrange(-9, 4)
        if tied(x):
            print(line(-x if r.random() < 0.5 else x))
            found += 1
    for path in args:
        for text in open(path):
            print(line(float(json.loads(text)["want"])))


if __name__ == "__main__":
    main()
