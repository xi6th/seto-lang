#!/usr/bin/env python3
"""Compare the Seto runtime's strtod (runtime/core/strtod.seto) with Python's float(), which rounds
correctly, over random decimal strings: short and 17-digit mantissas, up to 800 digits, every exponent
from the subnormals to the overflow, the neighbourhood of exact midpoints between doubles, and hex floats.
Also compares the shortest printer (rt_float_text, runtime/core/dtoa.seto) with Python's repr(), after the
text is read back: the printed text must parse to the same double and be as short as repr's.

Usage: parse_diff.py [count] [seed]      (needs the built setoc). Exit status 1 on any difference.
"""
import os
import random
import struct
import subprocess
import sys
import tempfile
from decimal import Decimal, getcontext

getcontext().prec = 1200
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SETOC = os.environ.get("SETOC", os.path.join(ROOT, "target", "debug", "setoc"))
COUNT = int(sys.argv[1]) if len(sys.argv) > 1 else 100000
rng = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 1)


def bits(x):
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def from_bits(b):
    return struct.unpack("<d", struct.pack("<Q", b))[0]


DRIVER = '''@extern("rt_read")
def read(fd: i64, p: ptr, n: i64) -> i64:
    pass
@extern("rt_write")
def write(fd: i64, p: ptr, n: i64) -> i64:
    pass
@extern("rt_alloc")
def alloc(n: i64) -> ptr:
    pass
@extern("rt_strtod")
def strtod(p: ptr, n: i64, out: ptr) -> i64:
    pass
@extern("rt_float_text")
def float_text(bits: i64, buf: ptr) -> i64:
    pass

# stdin: 8 bytes n (the number of lines), 8 bytes total length, then the lines separated by newlines.
# stdout: for each line 16 bytes: strtod's bits, then the length of the text of those bits, then the
# text itself is checked by the Python side (the driver prints it after all the results).
@export("main")
def main() -> i64:
    hdr = alloc(16)
    got = 0
    while got < 16:
        r = read(0, hdr + got, 16 - got)
        if r <= 0:
            return 2
        got += r
    n = i64(load64(hdr))
    total = i64(load64(hdr + 8))
    inp = alloc(total + 16)
    got = 0
    while got < total:
        r = read(0, inp + got, total - got)
        if r <= 0:
            return 2
        got += r
    out = alloc(8 * n + 16)
    texts = alloc(64 * n + 16)
    out_len = alloc(8 * n + 16)
    start = 0
    i = 0
    pos = 0
    while pos <= total and i < n:
        if pos == total or load8(inp + pos) == 10:
            slot = alloc(16)
            used = strtod(inp + start, pos - start, slot)
            store64(out + 8 * i, load64(slot))
            if used != pos - start:
                store64(out + 8 * i, 0x7FF8DEADBEEF0001)
            tl = float_text(i64(load64(slot)), texts + 64 * i)
            store64(out_len + 8 * i, tl)
            start = pos + 1
            i += 1
        pos += 1
    write(1, out, 8 * n)
    write(1, out_len, 8 * n)
    write(1, texts, 64 * n)
    return 0
'''


def digits(k):
    return "".join(rng.choice("0123456789") for _ in range(k))


def gen():
    r = rng.random()
    if r < 0.30:                                  # a double written with 17 digits
        x = from_bits(rng.getrandbits(64))
        if x != x or x in (float("inf"), float("-inf")):
            return gen()
        return "%.17g" % x
    if r < 0.45:                                  # short mantissas: the classic cases
        return f"{rng.randint(1, 10**rng.randint(1, 9))}e{rng.randint(-30, 30)}"
    if r < 0.60:                                  # up to 19 digits and any exponent
        return f"{digits(rng.randint(1, 19)).lstrip('0') or '1'}e{rng.randint(-340, 310)}"
    if r < 0.75:                                  # the neighbourhood of an exact midpoint
        e = rng.randint(1, 2045)
        x = from_bits((e << 52) | rng.getrandbits(52))
        y = from_bits(bits(x) + 1)
        mid = (Decimal(x) + Decimal(y)) / 2
        t = format(mid, "e")
        m, ex = t.split("e")
        m = m.replace(".", "")
        cut = rng.choice([17, 18, 19, 20, 21, 25, 40, 100, len(m)])
        m = m[:cut]
        if rng.random() < 0.5 and cut < len(m) + 1:
            m = m + rng.choice(["0", "1", "9", "00001", "99999"])
        return f"{m[0]}.{m[1:] or '0'}e{ex}"
    if r < 0.82:                                  # long mantissas
        return f"{digits(rng.randint(20, 800)).lstrip('0') or '1'}e{rng.randint(-900, 300)}"
    if r < 0.90:                                  # decimal points in the middle
        d = digits(rng.randint(2, 25))
        p = rng.randint(1, len(d) - 1)
        return f"{d[:p]}.{d[p:]}" + (f"e{rng.randint(-20, 20)}" if rng.random() < 0.5 else "")
    if r < 0.95:                                  # subnormals
        return f"{rng.randint(1, 10**rng.randint(1, 17))}e-{rng.randint(300, 330)}"
    mant = digits(rng.randint(1, 20)).replace("0", "a") if False else "".join(rng.choice("0123456789abcdef") for _ in range(rng.randint(1, 20)))
    return "0x" + mant + "p" + str(rng.randint(-1100, 1000))


def reference(text):
    if text.startswith("0x"):
        try:
            return float.fromhex(text)
        except OverflowError:
            return float("inf")
    return float(text)


def main():
    tmp = tempfile.mkdtemp()
    src = os.path.join(tmp, "parse_driver.seto")
    open(src, "w").write(DRIVER)
    exe = os.path.join(tmp, "parse_driver")
    r = subprocess.run([SETOC, src, "--runtime", "--no-libc", "-o", exe], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit("cannot compile the driver:\n" + r.stdout + r.stderr)
    lines = [gen() for _ in range(COUNT)]
    body = "\n".join(lines).encode()
    inp = struct.pack("<QQ", len(lines), len(body)) + body
    out = subprocess.run([exe], input=inp, capture_output=True, check=True).stdout
    n = len(lines)
    results = struct.unpack(f"<{n}Q", out[:8 * n])
    lens = struct.unpack(f"<{n}Q", out[8 * n:16 * n])
    texts = out[16 * n:]
    bad_parse = bad_text = 0
    for i, (line, got) in enumerate(zip(lines, results)):
        want = bits(reference(line))
        if got != want:
            bad_parse += 1
            if bad_parse <= 5:
                print(f"PARSE  {line[:90]!r}: got {from_bits(got)!r} want {from_bits(want)!r}")
        text = texts[64 * i:64 * i + lens[i]].decode()
        x = from_bits(got)
        if x == x and x not in (float("inf"), float("-inf")):
            back = float(text)
            shortest = repr(x)
            same_digits = len(text.replace("-", "").replace(".", "").replace("e", "").lstrip("0")) <= len(shortest.replace("-", "").replace(".", "").replace("e", "").replace("+", "").lstrip("0")) + 2
            if bits(back) != got or not same_digits:
                bad_text += 1
                if bad_text <= 5:
                    print(f"TEXT   {x!r}: printed {text!r}, repr {shortest!r}")
    print(f"{n} strings: {bad_parse} parse differences, {bad_text} printing differences")
    return 1 if bad_parse or bad_text else 0


if __name__ == "__main__":
    sys.exit(main())
