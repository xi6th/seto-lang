#!/usr/bin/env python3
"""Measure the true relative error of the libm fast paths (runtime/core/math.seto, "fast paths").

Every fast path ends in Ziv's test with an error bound `err` it claims. This script checks the claim: it
patches the runtime in place so the point of the test records the pair (hi, lo) it was about to round,
rebuilds setoc, feeds it the sample inputs of math_diff.py, and compares hi + lo (scaled by the power of
two exp and pow apply afterwards) with the exact value (math_exact.py, ~300 bits). For each function it
prints how many calls took a fast path, the largest relative error seen as a power of two, and the claim
it has to stay under. The patch is removed and setoc rebuilt at the end, also after an error.

STAGE=1 measures the first, cheaper try of exp instead of the main one (claimed 2^-58).

Usage: math_fast_err.py [samples_per_function] [seed] [function ...]
"""
import math
import os
import shutil
import struct
import subprocess
import sys
import tempfile
from decimal import Decimal, localcontext

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
MATH = os.path.join(ROOT, "runtime", "core", "math.seto")
SETOC = os.path.join(ROOT, "target", "debug", "setoc")
N = int(sys.argv[1]) if len(sys.argv) > 1 else 3000
SEED = sys.argv[2] if len(sys.argv) > 2 else "1"
ONLY = sys.argv[3:]
sys.argv = [sys.argv[0], str(N), SEED]
sys.path.insert(0, HERE)
import math_diff  # noqa: E402  (its input generators; it parses sys.argv as above)
import math_exact  # noqa: E402

HOOK_DEFS = '''
DBG_H: i64 = 0
DBG_L: i64 = 0

@export("rt_dbg_h")
def rt_dbg_h() -> i64:
    return DBG_H

@export("rt_dbg_l")
def rt_dbg_l() -> i64:
    return DBG_L

@export("rt_dbg_reset")
def rt_dbg_reset():
    global DBG_H
    global DBG_L
    DBG_H = 0
    DBG_L = 0

def dbg_record(hi: f64, lo: f64):
    global DBG_H
    global DBG_L
    DBG_H = f64_bits(hi)
    DBG_L = f64_bits(lo)

'''
CLAIM = {"exp": -58 if os.environ.get("STAGE") == "1" else -64, "log": -62, "log2": -62, "log10": -62, "sin": -62, "cos": -62, "tan": -61, "atan": -62,
         "atan2": -62, "asin": -62, "acos": -62, "pow": -62}


def patch(src):
    mark = "# returned instead of a result when the fast path cannot decide"
    assert mark in src
    src = src.replace(mark, HOOK_DEFS + mark, 1)
    # the Ziv test of lm_ziv and the one inside lm_exp_dd
    a = "def lm_ziv(hi: f64, lo: f64, err: f64) -> i64:\n"
    assert a in src
    src = src.replace(a, a + "    dbg_record(hi, lo)\n", 1)
    c = "    a1 = hi1 + (lo1 + err1)\n"            # the first try of exp: only with STAGE=1
    assert src.count(c) == 1
    if os.environ.get("STAGE") == "1":
        return src.replace(c, "    dbg_record(hi1, lo1)\n" + c, 1)
    b = "    err = hi * ("
    assert src.count(b) == 1
    src = src.replace(b, "    dbg_record(hi, lo)\n" + b, 1)
    return src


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
@extern("rt_dbg_h")
def dbg_h() -> i64:
    pass
@extern("rt_dbg_l")
def dbg_l() -> i64:
    pass
@extern("rt_dbg_reset")
def dbg_reset():
    pass
@extern("%(sym)s")
def f(%(params)s) -> i64:
    pass

def read_all(p: ptr, n: i64):
    got = 0
    while got < n:
        r = read(0, p + got, n - got)
        if r <= 0:
            quit(2)
        got += r

@export("main")
def main() -> i64:
    hdr = alloc(8)
    read_all(hdr, 8)
    n = i64(load64(hdr))
    inp = alloc(16 * n + 16)
    out = alloc(24 * n + 16)
    read_all(inp, 16 * n)
    i = 0
    while i < n:
        a = i64(load64(inp + 16 * i))
        b = i64(load64(inp + 16 * i + 8))
        dbg_reset()
        store64(out + 24 * i, f(%(args)s))
        store64(out + 24 * i + 8, dbg_h())
        store64(out + 24 * i + 16, dbg_l())
        i += 1
    write(1, out, 24 * n)
    return 0
'''


def run(exe, samples, two):
    buf = bytearray(struct.pack("<Q", len(samples)))
    for s in samples:
        buf += struct.pack("<dd", s[0], s[1] if two else 0.0)
    out = subprocess.run([exe], input=bytes(buf), capture_output=True, check=True).stdout
    return [struct.unpack_from("<Qdd", out, 24 * i) for i in range(len(samples))]


def main():
    shutil.copy(MATH, MATH + ".orig")
    status = 0
    try:
        src = open(MATH).read()
        open(MATH, "w").write(patch(src))
        subprocess.run(["cargo", "build", "-q"], cwd=ROOT, check=True)
        tmp = tempfile.mkdtemp()
        print(f"{'function':8} {'samples':>8} {'fast':>7} {'max rel error':>14} {'claimed':>8}")
        for name in CLAIM:
            if ONLY and name not in ONLY:
                continue
            two = name in math_diff.TWO
            samples = math_diff.inputs_two(name) if two else math_diff.inputs_one(name)
            sym = math_diff.SYM.get(name, "rt_" + name)
            path = os.path.join(tmp, name + ".seto")
            open(path, "w").write(DRIVER % {"sym": sym, "params": "a: i64, b: i64" if two else "a: i64", "args": "a, b" if two else "a"})
            exe = os.path.join(tmp, name)
            subprocess.run([SETOC, path, "--runtime", "--no-libc", "-o", exe], check=True)
            got = run(exe, samples, two)
            fast = 0
            worst = 0.0
            for s, (r, h, l) in zip(samples, got):
                if h == 0.0:
                    continue                       # no fast path was tried, or it gave up before the test
                try:
                    v = math_exact.exact(name, s)
                except Exception:
                    continue
                if v is None or v == 0:
                    continue
                fast += 1
                with localcontext() as c:
                    c.prec = 60
                    c.Emax, c.Emin = 999999, -999999
                    approx = Decimal(h) + Decimal(l)
                    ratio = abs(v) / abs(approx) if approx != 0 else Decimal(0)
                    k = round(math.log2(float(ratio))) if ratio > 0 and ratio != 1 else 0
                    rel = abs(abs(approx) * Decimal(2) ** k / abs(v) - 1)
                if rel > 0 and float(rel) > worst:
                    worst = float(rel)
                    worst_in = s
                    if os.environ.get("SHOW_WORST"):
                        print(f"    {name}{s}: rel {float(rel):.3e}")
            lg = math.log2(worst) if worst else float("-inf")
            flag = "" if lg <= CLAIM[name] - 1 else "   <-- too close to the claim"
            print(f"{name:8} {len(samples):8} {fast:7} {'2^%.1f' % lg:>14} {'2^%d' % CLAIM[name]:>8}{flag}")
            if flag:
                status = 1
    finally:
        shutil.move(MATH + ".orig", MATH)
        subprocess.run(["cargo", "build", "-q"], cwd=ROOT, check=True)
    return status


if __name__ == "__main__":
    sys.exit(main())
