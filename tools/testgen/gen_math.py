#!/usr/bin/env python3
"""Generate tests/runtime/math_values.seto and .out: a regression test for the Seto runtime's libm
(runtime/core/math.seto). The inputs are the special values of C99 Annex F (nan, inf, signed zeros,
domain errors, exact results) and a seeded random sample of every function's domain; the expected result
bits are the CORRECTLY ROUNDED value from exact decimal arithmetic (tools/accuracy/math_exact.py), and for
the special values what glibc returns. A NaN result is printed as 1 (its sign and payload are not
specified). The generated files are committed; rerun `python3 tools/testgen/gen_math.py [seed]` only to
regenerate them. For the large comparison with glibc see tools/accuracy/math_diff.py.
"""
import ctypes
import math
import os
import random
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "accuracy"))
import math_exact  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(HERE))
OUT = os.path.join(ROOT, "tests", "runtime")
SEED = int(sys.argv[1]) if len(sys.argv) > 1 else 20261128
rng = random.Random(SEED)
libm = ctypes.CDLL("libm.so.6")
INF, NAN = float("inf"), float("nan")
ONE = ["sin", "cos", "tan", "asin", "acos", "atan", "exp", "log", "log2", "log10", "sqrt", "floor", "ceil", "trunc", "fabs", "round"]
TWO = ["pow", "atan2", "hypot", "fmod"]
SYM = {"fmod": "rt_float_rem"}                    # the runtime name when it is not rt_<name>
for n in ONE:
    f = getattr(libm, n)
    f.restype, f.argtypes = ctypes.c_double, [ctypes.c_double]
for n in TWO:
    f = getattr(libm, n)
    f.restype, f.argtypes = ctypes.c_double, [ctypes.c_double, ctypes.c_double]


def bits(x):
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def signed(b):
    return b - (1 << 64) if b >= 1 << 63 else b


def lg(lo, hi):
    return math.exp(rng.uniform(math.log(lo), math.log(hi)))


def sg(x):
    return -x if rng.random() < 0.5 else x


SPECIAL1 = [0.0, -0.0, 1.0, -1.0, 0.5, -0.5, 2.0, -2.0, 10.0, INF, -INF, NAN, 5e-324, -5e-324, 2.2250738585072014e-308, 1.7976931348623157e308,
            math.pi, math.pi / 2, math.e, 1e22, 0.7071067811865476, 8.0, 1000.0, 1e-5]
SPECIAL2 = [(0.0, 0.0), (-0.0, 0.0), (0.0, -0.0), (-0.0, -0.0), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (INF, INF), (INF, -INF), (-INF, INF), (-INF, -INF),
            (1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (-1.0, 0.0), (NAN, 1.0), (1.0, NAN), (NAN, 0.0), (0.0, NAN), (2.0, 0.5), (2.0, 10.0), (10.0, 2.0), (-8.0, 3.0),
            (-8.0, 1 / 3), (-8.0, -3.0), (-2.0, 2.0), (0.0, 3.0), (-0.0, 3.0), (-0.0, -3.0), (0.0, -3.0), (-0.0, 2.0), (-0.0, -2.0), (INF, 2.0), (-INF, 3.0),
            (-INF, -3.0), (-INF, 2.0), (2.0, INF), (0.5, INF), (2.0, -INF), (0.5, -INF), (-1.0, INF), (-1.0, -INF), (1e300, 2.0), (1e-300, 2.0), (5e-324, 0.5),
            (2.0, 1023.0), (2.0, 1024.0), (2.0, -1074.0), (2.0, -1075.0), (10.0, 308.0), (10.0, 309.0), (3.0, 4.0), (1.0, 1e300)]


def sample1(name, n):
    out = []
    for _ in range(n):
        r = rng.random()
        if name in ("sin", "cos", "tan"):
            x = rng.uniform(-10, 10) if r < 0.4 else sg(lg(1e-300, 1e6)) if r < 0.6 else sg(lg(1e6, 1e300)) if r < 0.8 else rng.randint(1, 10**6) * (math.pi / 2) + sg(1e-9)
        elif name == "exp":
            x = rng.uniform(-745, 709.7) if r < 0.6 else rng.uniform(-3, 3) if r < 0.9 else sg(lg(1e-30, 1e-3))
        elif name in ("log", "log2", "log10"):
            x = lg(1e-320, 1e308) if r < 0.5 else 1.0 + sg(lg(1e-16, 0.5)) if r < 0.8 else rng.uniform(0, 100)
        elif name in ("asin", "acos"):
            x = rng.uniform(-1, 1) if r < 0.6 else sg(1 - lg(1e-16, 0.3)) if r < 0.8 else sg(lg(1e-300, 1e-2))
        elif name == "atan":
            x = rng.uniform(-3, 3) if r < 0.4 else sg(lg(1e-300, 1e300))
        else:
            x = rng.uniform(-100, 100) if r < 0.5 else rng.randint(-50, 50) + rng.choice([0, 0.5, -0.5, 0.25, 0.4999999999999999, 0.5000000000000001])
        out.append((x,))
    return out


def sample2(name, n):
    out = []
    for _ in range(n):
        r = rng.random()
        if name == "pow":
            p = (lg(1e-10, 1e10), rng.uniform(-30, 30)) if r < 0.5 else (-lg(1e-3, 1e3), float(rng.randint(-40, 40))) if r < 0.65 else (float(rng.randint(1, 100)), float(rng.randint(-20, 20))) if r < 0.8 else (1.0 + sg(lg(1e-15, 1e-3)), sg(lg(1, 1e15)))
        elif name == "atan2":
            p = (rng.uniform(-10, 10), rng.uniform(-10, 10)) if r < 0.5 else (sg(lg(1e-300, 1e300)), sg(lg(1e-300, 1e300)))
        elif name == "fmod":
            p = (sg(lg(1e-10, 1e10)), sg(lg(1e-10, 1e10))) if r < 0.4 else (sg(lg(1e-320, 1e308)), sg(lg(1e-320, 1e308))) if r < 0.8 else (sg(rng.uniform(0, 100)), sg(rng.uniform(0.01, 10)))
        else:
            p = (sg(lg(1e-10, 1e10)), sg(lg(1e-10, 1e10))) if r < 0.5 else (sg(lg(1e-320, 1e308)), sg(lg(1e-320, 1e308)))
        out.append(p)
    return out


def expected(name, args):
    """The result bits: the correctly rounded exact value when the input is an ordinary one, glibc's otherwise."""
    f = getattr(libm, name)
    g = bits(f(*args))
    if name in ("floor", "ceil", "trunc", "fabs", "round", "fmod"):
        return g                                            # exact functions: glibc is exact too
    try:
        v = math_exact.exact(name, args)
    except Exception:
        v = None
    d = math_exact.to_double(v) if v is not None else None
    if d is None or math.isinf(d) or math.isnan(d):
        return g
    return bits(d)


def norm(b):                                                 # a NaN result prints as 1
    return 1 if (b & 0x7FFFFFFFFFFFFFFF) > 0x7FF0000000000000 else signed(b)


inputs, outs, sections = [], [], []
for name in ONE:
    xs = [(x,) for x in SPECIAL1] + sample1(name, 70)
    sections.append((name, len(xs), 1))
    for a in xs:
        inputs.append(bits(a[0]))
        outs.append(norm(expected(name, a)))
for name in TWO:
    ps = list(SPECIAL2) + sample2(name, 70)
    sections.append((name, len(ps), 2))
    for a in ps:
        inputs += [bits(a[0]), bits(a[1])]
        outs.append(norm(expected(name, a)))

src = ["# generated by tools/testgen/gen_math.py: the libm of the Seto runtime (runtime/core/math.seto).",
       "# Expected: the correctly rounded value from exact arithmetic; for the special values what glibc returns;",
       "# a NaN result prints as 1.", "",
       '@extern("rt_print_int")', "def print_int(v: i64):", "    pass", ""]
for name, _, arity in sections:
    src += [f'@extern("{SYM.get(name, "rt_" + name)}")', f'def f_{name}({"a: i64, b: i64" if arity == 2 else "a: i64"}) -> i64:', "    pass", ""]
src += ["def show(r: i64):", "    if (u64(r) & 0x7FFFFFFFFFFFFFFF) > 0x7FF0000000000000:", "        print_int(1)", "    else:",
        "        print_int(r)", "", "IN: ptr = table64([" + ", ".join(str(b) for b in inputs) + "])", "", '@export("main")', "def main() -> i64:", "    i = 0", "    n = 0"]
for name, count, arity in sections:
    call = f"f_{name}(i64(load64(IN + 8 * i)), i64(load64(IN + 8 * i + 8)))" if arity == 2 else f"f_{name}(i64(load64(IN + 8 * i)))"
    src += ["    n = 0", f"    while n < {count}:", f"        show({call})", f"        i += {arity}", "        n += 1"]
src += ["    return 0", ""]
open(os.path.join(OUT, "math_values.seto"), "w").write("\n".join(src))
open(os.path.join(OUT, "math_values.out"), "w").write("\n".join(str(o) for o in outs) + "\n")
print("generated math_values:", len(outs), "results")
