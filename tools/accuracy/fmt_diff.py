#!/usr/bin/env python3
"""Compare the Seto runtime's {:.Nf}, {:.Ne}, {:.NE} formatting (rt_fmt_float, runtime/core/fmt.seto) with
Python's % formatting, which prints the exact decimal expansion correctly rounded (ties to even), like
glibc's printf. Random doubles of every magnitude, decimal-looking values with ties (0.125, 2.5, 1.005
...), integers, and every precision from 0 to 30 plus a few large ones.

Usage: fmt_diff.py [count] [seed]      (needs the built setoc). Exit status 1 on any difference.
"""
import math
import os
import random
import struct
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SETOC = os.environ.get("SETOC", os.path.join(ROOT, "target", "debug", "setoc"))
COUNT = int(sys.argv[1]) if len(sys.argv) > 1 else 100000
rng = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 1)

DRIVER = '''@extern("rt_read")
def read(fd: i64, p: ptr, n: i64) -> i64:
    pass
@extern("rt_write")
def write(fd: i64, p: ptr, n: i64) -> i64:
    pass
@extern("rt_alloc")
def alloc(n: i64) -> ptr:
    pass
@extern("rt_fmt_float")
def fmt_float(bits: i64, fill: i64, align: i64, width: i64, prec: i64, flags: i64) -> ptr:
    pass
@extern("rt_num_release")
def release(s: ptr):
    pass

# stdin: 8 bytes n, then n records of three words (bits, precision, type letter).
# stdout: for each record a 2048-byte slot: the length of the text, then the text.
@export("main")
def main() -> i64:
    hdr = alloc(8)
    got = 0
    while got < 8:
        r = read(0, hdr + got, 8 - got)
        if r <= 0:
            return 2
        got += r
    n = i64(load64(hdr))
    inp = alloc(24 * n + 16)
    got = 0
    while got < 24 * n:
        r = read(0, inp + got, 24 * n - got)
        if r <= 0:
            return 2
        got += r
    slot = alloc(2048)
    i = 0
    while i < n:
        s = fmt_float(i64(load64(inp + 24 * i)), 32, 0, 0, i64(load64(inp + 24 * i + 8)), i64(load64(inp + 24 * i + 16)) << 8)
        len = i64(load64(s + 16))
        store64(slot, len)
        memcpy(slot + 8, s + 24, len)
        write(1, slot, 2048)
        release(s)
        i += 1
    return 0
'''


def bits(x):
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def from_bits(b):
    return struct.unpack("<d", struct.pack("<Q", b))[0]


def value():
    r = rng.random()
    if r < 0.35:
        x = from_bits(rng.getrandbits(64))
        return value() if math.isnan(x) or math.isinf(x) else x
    if r < 0.55:
        return round(rng.uniform(-1, 1) * 10 ** rng.randint(-12, 15), rng.randint(0, 8))
    if r < 0.70:
        return rng.randint(-10**6, 10**6) / (1 << rng.randint(0, 12))      # exact ties after rounding
    if r < 0.80:
        return float(rng.randint(-10**15, 10**15))
    if r < 0.90:
        return rng.choice([0.5, 1.5, 2.5, 0.125, 0.375, 1.005, 2.675, 0.045, 9.995, 99.5, 0.05, 0.95]) * 10 ** rng.randint(-5, 5)
    return rng.uniform(-1e6, 1e6)


def main():
    tmp = tempfile.mkdtemp()
    src = os.path.join(tmp, "fmt_driver.seto")
    open(src, "w").write(DRIVER)
    exe = os.path.join(tmp, "fmt_driver")
    r = subprocess.run([SETOC, src, "--runtime", "--no-libc", "-o", exe], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit("cannot compile the driver:\n" + r.stdout + r.stderr)
    cases = []
    for _ in range(COUNT):
        x = value()
        prec = rng.choice([0, 1, 2, 3, 4, 6, 8, 10, 12, 15, 17, 19, 20, 25, 30, 40]) if rng.random() < 0.85 else rng.randint(0, 120)
        typ = rng.choice("fffeE")
        if typ == "f" and abs(x) > 1e30 and prec > 40:
            prec = 6
        cases.append((x, prec, typ))
    inp = struct.pack("<Q", len(cases)) + b"".join(struct.pack("<QQQ", bits(x), prec, ord(t)) for x, prec, t in cases)
    out = subprocess.run([exe], input=inp, capture_output=True, check=True).stdout
    bad = 0
    for i, (x, prec, typ) in enumerate(cases):
        slot = out[2048 * i:2048 * (i + 1)]
        n = struct.unpack("<Q", slot[:8])[0]
        got = slot[8:8 + n].decode()
        want = ("%." + str(prec) + typ) % x
        if got != want:
            bad += 1
            if bad <= 8:
                print(f"DIFF  %.{prec}{typ} of {x!r}: got {got!r} want {want!r}")
    print(f"{len(cases)} formats: {bad} differences")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
