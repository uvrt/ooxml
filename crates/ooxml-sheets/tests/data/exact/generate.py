"""Exact-arithmetic vectors for ooxml-sheets' `exact` module, from CPython itself: what
xlsx-agent 0.1's derive computes (derive.py: math.fsum over Shewchuk partials, Fractions of
the exact sums rounded once to the nearest double, and `_round`, half away from zero on
Decimal(repr(x))).  Deterministic: `python3 generate.py [CASES [SEED]] [--large] > vectors.jsonl` (the checked-in
fixture is the default: 1200 cases, seed 20261204).

Each line is {"op", "x": [values], ... , "want"}; values and results are written as repr
writes them (a double reads back from its repr exactly).
"""
import json
import math
import random
import sys
from decimal import ROUND_HALF_UP, Decimal, localcontext
from fractions import Fraction

MS_PER_DAY = 86_400_000
#: How many values a sum, mean, median or share takes; `--large` adds longer runs.
N = [1, 2, 3, 4, 5, 10, 20]


def add_partial(partials, x):       # profile.py `_add_partial`, verbatim
    i = 0
    for y in partials:
        if abs(x) < abs(y):
            x, y = y, x
        hi = x + y
        lo = y - (hi - x)
        if lo:
            partials[i] = lo
            i += 1
        x = hi
    partials[i:] = [x]


def kept(values):
    partials = []
    for v in values:
        add_partial(partials, float(v))
    return partials


def exact(values):                  # derive.py `_exact`, over the partials kept
    return sum((Fraction(p) for p in kept(values)), Fraction(0))


def round_away(x, digits):          # derive.py `_round`, verbatim
    if not math.isfinite(x):
        return x
    e = Decimal(repr(x))
    with localcontext() as context:
        context.prec = max(context.prec, e.adjusted() + digits + 3)
        rounded = e.quantize(Decimal(1).scaleb(-digits), rounding=ROUND_HALF_UP)
    return float(rounded) + 0.0


def median(values):                 # derive.py `_value`, median
    ordered = sorted(values)
    n = len(ordered)
    if n % 2:
        return float(Fraction(ordered[n // 2]))
    return float((Fraction(ordered[n // 2 - 1]) + Fraction(ordered[n // 2])) / 2)


def value(r):
    """One generated double, from the kinds a workbook holds."""
    kind = r.randrange(9)
    if kind == 0:   # currency
        return r.randrange(-10**9, 10**9) / 100
    if kind == 1:   # a percentage
        return r.randrange(-10**5, 10**5) / 10**4
    if kind == 2:   # a decimal of 0 to 6 places at magnitudes 1e-6 to 1e12
        places = r.randrange(7)
        return r.randrange(-10**r.randrange(1, 13), 10**r.randrange(1, 13)) / 10**places
    if kind == 3:   # any double of a moderate exponent
        return math.ldexp(r.random() * 2 - 1, r.randrange(-60, 80))
    if kind == 4:   # a whole number
        return float(r.randrange(-10**6, 10**6))
    if kind == 5:   # large, to cancel
        return r.choice([1e16, -1e16, 1e20, -1e20, 2.0**53, -(2.0**53), 1e308, -1e308])
    if kind == 6:   # tiny and subnormal
        return r.choice([5e-324, -5e-324, 2.2250738585072014e-308, 1e-300, -1e-300])
    if kind == 7:   # zeros
        return r.choice([0.0, -0.0])
    return r.choice([0.1, 0.2, 0.3, 1 / 3, 2 / 3, 0.7, 1.1, 2.675, 1.005, 0.125, 0.375])


def values(r, n):
    out = [value(r) for _ in range(n)]
    if any(abs(v) >= 1e300 for v in out) and r.random() < 0.8:
        out = [v for v in out if abs(v) < 1e300] or [1.0]   # mostly keep the sums finite
    return out


def tie(r):
    """A double whose repr ends in 5 at the rounding place: the half-away cases."""
    digits = r.randrange(-3, 8)
    k = r.randrange(-10**6, 10**6) * 10 + 5
    return float(Decimal(k).scaleb(-digits - 1)), digits


def cases(r, count):
    made = 0
    while made < count:
        try:
            case = next(one(r))
        except (OverflowError, ValueError):   # past the doubles (0.1 raises too)
            continue
        if not math.isfinite(case["want"]):   # past the doubles on the way (a workbook holds none)
            continue
        made += 1
        yield case


def one(r):
    while True:
        op = r.choice(["sum", "mean", "median", "share", "count_share", "round", "round_tie",
                       "serial_mean"])
        n = r.choice(N)
        if op == "sum":
            x = values(r, n)
            yield {"op": op, "x": x, "want": math.fsum(kept(x))}
        elif op == "mean":
            x = values(r, n)
            yield {"op": op, "x": x, "want": float(exact(x) / len(x))}
        elif op == "median":
            x = values(r, n)
            yield {"op": op, "x": x, "want": median(x)}
        elif op == "share":
            x = values(r, n)
            part = x[: r.randrange(1, len(x) + 1)]
            total = exact(x)
            if not total:
                continue
            yield {"op": op, "x": x, "part": len(part), "want": float(exact(part) / total)}
        elif op == "count_share":
            used = r.randrange(1, 10**7)
            k = r.randrange(1, used + 1)
            yield {"op": op, "n": k, "used": used, "want": float(Fraction(k, used))}
        elif op == "round":
            x = value(r)
            digits = r.randrange(-15, 16)
            yield {"op": "round", "x": [x], "digits": digits, "want": round_away(x, digits)}
        elif op == "round_tie":
            x, digits = tie(r)
            yield {"op": "round", "x": [x], "digits": digits, "want": round_away(x, digits)}
        else:   # a time or datetime mean: milliseconds over the day
            x = [float(r.randrange(0, 10**12)) for _ in range(n)]
            yield {"op": op, "x": x, "want": float(exact(x) / len(x) / MS_PER_DAY)}


def main():
    global N
    args = sys.argv[1:]
    if "--large" in args:
        args.remove("--large")
        N = N + [50, 200]
    count = int(args[0]) if args else 1200
    seed = int(args[1]) if len(args) > 1 else 20261204
    r = random.Random(seed)
    for case in cases(r, count):
        case["x"] = [repr(v) for v in case.get("x", [])]
        case["want"] = repr(case["want"])
        sys.stdout.write(json.dumps(case) + "\n")


if __name__ == "__main__":
    main()
