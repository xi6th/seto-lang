#!/usr/bin/env python3
"""Compare the Seto runtime's math functions (runtime/core/math.seto) with glibc's libm.

Compiles a small runtime-mode driver (no libc) with setoc, feeds it millions of inputs on stdin as raw
doubles, and compares every result with the same function in the system libm (through ctypes), bit for
bit. Prints, per function, the number of samples, how many differ from glibc at all, how many by more
than 1 ulp, and the largest difference in ulps. Inputs cover each function's whole domain: uniform and
log-uniform ranges, tiny and huge values, the neighbourhood of multiples of pi/2, of 1, of +-1, the
overflow and underflow limits, and the special values (nan, inf, signed zero, domain errors).

Usage: math_diff.py [samples_per_function] [seed] [function ...]      (needs the built setoc)
Exit status 1 if any function differs from glibc by more than 1 ulp, or in a special case.
"""
import ctypes
import math
import os
import random
import struct
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import math_exact

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SETOC = os.environ.get("SETOC", os.path.join(ROOT, "target", "debug", "setoc"))
REF = os.environ.get("SETOC_REF")            # a setoc with the slow libm: the results must then match it bit for bit
N = int(sys.argv[1]) if len(sys.argv) > 1 else 20000
SEED = int(sys.argv[2]) if len(sys.argv) > 2 else 1
ONLY = sys.argv[3:]
rng = random.Random(SEED)

libm = ctypes.CDLL("libm.so.6")
ONE = ["sin", "cos", "tan", "asin", "acos", "atan", "exp", "log", "log2", "log10", "sqrt", "floor", "ceil", "trunc", "fabs", "round"]
TWO = ["pow", "atan2", "hypot", "fmod"]
SYM = {"fmod": "rt_float_rem"}                    # the runtime name when it is not rt_<name>
for name in ONE:
    f = getattr(libm, name)
    f.restype, f.argtypes = ctypes.c_double, [ctypes.c_double]
for name in TWO:
    f = getattr(libm, name)
    f.restype, f.argtypes = ctypes.c_double, [ctypes.c_double, ctypes.c_double]
FUNCS = ONE + TWO

INF = float("inf")
NAN = float("nan")


def from_bits(b):
    return struct.unpack("<d", struct.pack("<Q", b))[0]


def bits(x):
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def ordered(b):  # map the bit pattern to an integer that increases with the value
    return b if b < 1 << 63 else (1 << 63) - b


def loguniform(lo, hi):
    return math.exp(rng.uniform(math.log(lo), math.log(hi)))


def rand_sign(x):
    return -x if rng.random() < 0.5 else x


def inputs_one(name):
    xs = [0.0, -0.0, 1.0, -1.0, 0.5, -0.5, 2.0, 10.0, INF, -INF, NAN, 5e-324, -5e-324, 2.2250738585072014e-308, 1.7976931348623157e308,
          math.pi, math.pi / 2, math.pi / 4, math.e, 0.1, 1e-10, 1e10, 1e22, 1e100, 2.0**52, 2.0**53, 0.7071067811865476, 1.4142135623730951]
    n = N
    if name in ("sin", "cos", "tan"):
        for _ in range(n):
            r = rng.random()
            if r < 0.3:
                xs.append(rng.uniform(-10, 10))
            elif r < 0.5:
                xs.append(rand_sign(loguniform(1e-300, 1e6)))
            elif r < 0.6:
                xs.append(rand_sign(loguniform(1e6, 1e300)))
            elif r < 0.9:  # next to a multiple of pi/2: the reduction has to be exact
                k = rng.randint(1, 10**rng.randint(1, 8))
                xs.append(k * (math.pi / 2) + rng.choice([-1, 1]) * rng.random() * 1e-9)
            else:
                xs.append(from_bits(rng.getrandbits(64)))
    elif name == "exp":
        for _ in range(n):
            r = rng.random()
            if r < 0.5:
                xs.append(rng.uniform(-745.2, 709.9))
            elif r < 0.8:
                xs.append(rng.uniform(-2, 2))
            elif r < 0.9:
                xs.append(rand_sign(loguniform(1e-30, 1e-3)))
            else:
                xs.append(rng.choice([709.78, 709.79, -745.13, -745.14, 710.0, -708.4, -746.0]) + rng.uniform(-0.02, 0.02))
    elif name in ("log", "log2", "log10"):
        for _ in range(n):
            r = rng.random()
            if r < 0.5:
                xs.append(loguniform(1e-320, 1e308))
            elif r < 0.7:
                xs.append(1.0 + rand_sign(loguniform(1e-17, 0.5)))
            elif r < 0.85:
                xs.append(rng.uniform(0, 100))
            elif r < 0.95:
                xs.append(2.0 ** rng.randint(-1074, 1023) * (1 + rng.choice([0, 0, 1e-16, -1e-16])))
            else:
                xs.append(10.0 ** rng.randint(-300, 300))
        xs += [-1.0, -5e-324, 1e-300, 8.0, 1000.0, 1e15, 1e-5]
    elif name in ("asin", "acos"):
        for _ in range(n):
            r = rng.random()
            if r < 0.5:
                xs.append(rng.uniform(-1, 1))
            elif r < 0.7:
                xs.append(rand_sign(1 - loguniform(1e-17, 0.3)))
            elif r < 0.85:
                xs.append(rand_sign(loguniform(1e-300, 1e-2)))
            else:
                xs.append(rand_sign(rng.uniform(1, 3)))
    elif name == "atan":
        for _ in range(n):
            r = rng.random()
            if r < 0.4:
                xs.append(rng.uniform(-3, 3))
            elif r < 0.9:
                xs.append(rand_sign(loguniform(1e-300, 1e300)))
            else:
                xs.append(from_bits(rng.getrandbits(64)))
    else:  # sqrt floor ceil trunc fabs round
        for _ in range(n):
            r = rng.random()
            if r < 0.5:
                xs.append(rng.uniform(-100, 100))
            elif r < 0.7:
                xs.append(rng.randint(-1000, 1000) + rng.choice([0, 0.5, -0.5, 0.25, 0.4999999999999999, 0.5000000000000001]))
            else:
                xs.append(from_bits(rng.getrandbits(64)))
    return [(x,) for x in xs]


def inputs_two(name):
    ps = [(0.0, 0.0), (-0.0, 0.0), (0.0, -0.0), (-0.0, -0.0), (1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (INF, INF), (INF, -INF), (-INF, INF), (-INF, -INF),
          (1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (-1.0, 0.0), (NAN, 1.0), (1.0, NAN), (NAN, 0.0), (0.0, NAN), (1.0, NAN), (2.0, 0.5), (2.0, 10.0), (10.0, 2.0),
          (-8.0, 3.0), (-8.0, 1 / 3), (-8.0, -3.0), (-2.0, 2.0), (0.0, 3.0), (-0.0, 3.0), (-0.0, -3.0), (0.0, -3.0), (-0.0, 2.0), (-0.0, -2.0), (INF, 2.0),
          (-INF, 3.0), (-INF, -3.0), (-INF, 2.0), (2.0, INF), (0.5, INF), (2.0, -INF), (0.5, -INF), (-1.0, INF), (-1.0, -INF), (1e300, 2.0), (1e-300, 2.0),
          (5e-324, 0.5), (INF, 0.0), (5.0, INF), (1.5, 1074.0), (2.0, -1074.0), (2.0, -1075.0), (2.0, 1023.0), (2.0, 1024.0), (10.0, 308.0), (10.0, 309.0)]
    if name == "pow":
        for _ in range(N):
            r = rng.random()
            if r < 0.4:
                ps.append((loguniform(1e-10, 1e10), rng.uniform(-30, 30)))
            elif r < 0.55:
                ps.append((rng.uniform(0, 5), rng.uniform(-5, 5)))
            elif r < 0.7:
                ps.append((-loguniform(1e-3, 1e3), float(rng.randint(-40, 40))))
            elif r < 0.8:
                ps.append((float(rng.randint(1, 100)), float(rng.randint(-20, 20))))
            elif r < 0.9:
                ps.append((loguniform(1e-300, 1e300), rng.uniform(-3, 3)))
            else:
                ps.append((1.0 + rand_sign(loguniform(1e-15, 1e-3)), rand_sign(loguniform(1, 1e15))))
    elif name == "atan2":
        for _ in range(N):
            r = rng.random()
            if r < 0.5:
                ps.append((rng.uniform(-10, 10), rng.uniform(-10, 10)))
            elif r < 0.8:
                ps.append((rand_sign(loguniform(1e-300, 1e300)), rand_sign(loguniform(1e-300, 1e300))))
            elif r < 0.9:
                ps.append((rng.choice([0.0, -0.0, 1.0, -1.0]) * rng.choice([1, 1e-300, 1e300]), rand_sign(loguniform(1e-10, 1e10))))
            else:
                ps.append((from_bits(rng.getrandbits(64)), from_bits(rng.getrandbits(64))))
    elif name == "fmod":
        for _ in range(N):
            r = rng.random()
            if r < 0.4:
                ps.append((rand_sign(loguniform(1e-10, 1e10)), rand_sign(loguniform(1e-10, 1e10))))
            elif r < 0.8:
                ps.append((rand_sign(loguniform(1e-320, 1e308)), rand_sign(loguniform(1e-320, 1e308))))
            else:
                ps.append((rand_sign(rng.uniform(0, 100)), rand_sign(rng.uniform(0.01, 10))))
    else:  # hypot
        for _ in range(N):
            r = rng.random()
            if r < 0.5:
                ps.append((rand_sign(loguniform(1e-10, 1e10)), rand_sign(loguniform(1e-10, 1e10))))
            elif r < 0.8:
                ps.append((rand_sign(loguniform(1e-320, 1e308)), rand_sign(loguniform(1e-320, 1e308))))
            else:
                ps.append((rand_sign(rng.uniform(0, 10)), rand_sign(rng.uniform(0, 10))))
    return ps


DRIVER = '''@extern("rt_read")
def read(fd: i64, p: ptr, n: i64) -> i64:
    pass
@extern("rt_write")
def write(fd: i64, p: ptr, n: i64) -> i64:
    pass
@extern("rt_alloc")
def alloc(n: i64) -> ptr:
    pass
@extern("rt_exit")
def quit(code: i64):
    pass
%(externs)s

def read_all(p: ptr, n: i64):
    got = 0
    while got < n:
        r = read(0, p + got, n - got)
        if r <= 0:
            quit(2)
        got += r

@export("main")
def main() -> i64:
    hdr = alloc(16)
    read_all(hdr, 16)
    fid = i64(load64(hdr))
    n = i64(load64(hdr + 8))
    inp = alloc(16 * n + 16)
    out = alloc(8 * n + 16)
    read_all(inp, %(width)s)
    i = 0
    while i < n:
        a = i64(load64(inp + %(stride)s * i))
        b = i64(load64(inp + %(stride)s * i + %(second)s))
        r = 0
%(dispatch)s
        store64(out + 8 * i, r)
        i += 1
    write(1, out, 8 * n)
    return 0
'''


def build_driver(tmp, setoc=None, tag=""):
    externs, dispatch = [], []
    for k, name in enumerate(FUNCS):
        two = name in TWO
        externs.append(f'@extern("{SYM.get(name, "rt_" + name)}")\ndef f_{name}({"a: i64, b: i64" if two else "a: i64"}) -> i64:\n    pass')
        call = f"f_{name}(a, b)" if two else f"f_{name}(a)"
        dispatch.append(f"        {'if' if k == 0 else 'elif'} fid == {k}:\n            r = {call}")
    # the stride depends on the arity, so the driver reads pairs for the last three ids only
    src = DRIVER % {"externs": "\n".join(externs), "width": "16 * n", "stride": "16", "second": "8", "dispatch": "\n".join(dispatch)}
    path = os.path.join(tmp, "math_driver" + tag + ".seto")
    open(path, "w").write(src)
    exe = os.path.join(tmp, "math_driver" + tag)
    r = subprocess.run([setoc or SETOC, path, "--runtime", "--no-libc", "-o", exe], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit("cannot compile the driver:\n" + r.stdout + r.stderr)
    return exe


def run_fn(exe, name, samples):
    two = name in TWO
    k = FUNCS.index(name)
    buf = bytearray(struct.pack("<QQ", k, len(samples)))
    for s in samples:
        buf += struct.pack("<dd", s[0], s[1] if two else 0.0)
    out = subprocess.run([exe], input=bytes(buf), capture_output=True, check=True).stdout
    return struct.unpack(f"<{len(samples)}Q", out)


EXACT_N = int(os.environ.get("EXACT_N", "400"))
math_exact_names = {"sqrt", "exp", "log", "log2", "log10", "pow", "sin", "cos", "tan", "atan", "asin", "acos", "atan2", "hypot"}


def lm_nan(b):
    return math.isnan(from_bits(b))


def ulps(a_bits, b_bits):
    """Distance in ulps between two bit patterns of finite doubles (a huge number if the signs differ)."""
    if (a_bits >> 63) != (b_bits >> 63) and from_bits(a_bits) != 0 and from_bits(b_bits) != 0:
        return 1 << 40
    return abs(ordered(a_bits) - ordered(b_bits))


def main():
    tmp = tempfile.mkdtemp()
    exe = build_driver(tmp)
    ref_exe = build_driver(tmp, REF, "_ref") if REF else None
    bad = False
    print(f"{'function':8} {'samples':>8} {'differ':>7} {'>1 ulp':>7} {'max ulp':>8}   (vs glibc; then both vs the correctly rounded value)")
    for name in FUNCS:
        if ONLY and name not in ONLY:
            continue
        samples = inputs_two(name) if name in TWO else inputs_one(name)
        got = run_fn(exe, name, samples)
        f = getattr(libm, name)
        refdiff = 0
        if ref_exe:
            want_ref = run_fn(ref_exe, name, samples)
            for g, w in zip(got, want_ref):
                if g != w and not (lm_nan(g) and lm_nan(w)):
                    refdiff += 1
                    if refdiff <= 3:
                        print(f"  REF MISMATCH {name}: got {from_bits(g)!r} slow path {from_bits(w)!r}")
            if refdiff:
                bad = True
        differ = over = 0
        worst = (0, None)
        for s, g in zip(samples, got):
            want = bits(f(*s))
            if g == want:
                continue
            gx, wx = from_bits(g), from_bits(want)
            if math.isnan(gx) and math.isnan(wx):
                continue
            if math.isnan(gx) != math.isnan(wx) or math.isinf(gx) != math.isinf(wx) or (gx == 0) != (wx == 0) or (g >> 63) != (want >> 63) and gx != 0:
                differ += 1
                over += 1
                bad = True
                if over <= 3:
                    print(f"  SPECIAL {name}{s}: got {gx!r} want {wx!r}")
                continue
            u = abs(ordered(g) - ordered(want))
            differ += 1
            if u > 1:
                over += 1
            if u > worst[0]:
                worst = (u, s)
        if over:
            bad = True
        extra = ""
        if name in math_exact_names:
            n_ex = ours = theirs = top = 0
            for s, g in list(zip(samples, got))[:EXACT_N]:
                try:
                    v = math_exact.exact(name, s)
                except Exception:
                    continue
                d = math_exact.to_double(v) if v is not None else None
                if d is None or math.isinf(d) or math.isnan(d):
                    continue
                wb = bits(d)
                gb = bits(f(*s))
                u_ours = ulps(g, wb)
                u_glibc = ulps(gb, wb)
                n_ex += 1
                if u_ours and os.environ.get("SHOW_WRONG") and ours < 3:
                    print(f"  wrong: {name}{s}: ours {from_bits(g)!r}, glibc {from_bits(gb)!r}, exact {d!r}")
                ours += u_ours != 0
                theirs += u_glibc != 0
                top = max(top, u_ours)
            if n_ex:
                extra = f"   vs exact ({n_ex}): ours wrong {ours} (max {top} ulp), glibc wrong {theirs}"
        if ref_exe:
            extra += f"   vs the slow libm: {refdiff} differ"
        print(f"{name:8} {len(samples):8} {differ:7} {over:7} {worst[0]:8}{extra}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
