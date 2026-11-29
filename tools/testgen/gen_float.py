#!/usr/bin/env python3
"""Generate tests/runtime/float_text, float_parse and float_fmt (.seto + .out) for the Seto runtime's
number code (runtime/core/{dtoa,strtod,fmt}.seto), against independent oracles:

  float_text   the shortest text of a double, laid out like Rust's {:?}: the expected text comes from
               REAL Rust (rustc, `{:?}`), over powers of two and their neighbours, subnormals, the
               limits, short decimals, integers, ties and random bit patterns.
  float_parse  strtod: the expected bits come from Python's float() / float.fromhex(), which round
               correctly: random doubles written with 17 digits and with their exact expansion,
               exact midpoints between neighbours and values just beside them, 800-digit strings,
               extreme exponents, hex floats, inf/nan and prefixes with the length strtod consumes.
  float_fmt    {:d} {:x} {:b}, {:.Nf}, {:e}, string padding and truncation: the expected text comes
               from tools/testgen/ref_numfmt.cpp, the C++ these functions replaced (so the behaviour is
               byte for byte the old one), and every plain {:.Nf}/{:e} result is cross-checked with
               Python's own exactly rounded formatting.

The generated files are committed; rerun `python3 tools/testgen/gen_float.py [seed]` only to regenerate
them (it needs rustc, g++ and python3). Usage: gen_float.py [seed]
"""
import math
import os
import random
import struct
import subprocess
import sys
import tempfile
from decimal import Decimal, getcontext

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
OUT = os.path.join(ROOT, "tests", "runtime")
SEED = int(sys.argv[1]) if len(sys.argv) > 1 else 20261128
rng = random.Random(SEED)
getcontext().prec = 2500


def bits_of(x):
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def from_bits(b):
    return struct.unpack("<d", struct.pack("<Q", b))[0]


def signed(b):
    return b - (1 << 64) if b >= 1 << 63 else b


def run(cmd, inp=None):
    return subprocess.run(cmd, input=inp, capture_output=True, text=True, check=True).stdout


# ---------------------------------------------------------------------------------------------
# the oracles
tmp = tempfile.mkdtemp()
with open(os.path.join(tmp, "oracle.rs"), "w") as f:
    f.write('use std::io::BufRead;\nfn main() { for l in std::io::stdin().lock().lines() { let b: u64 = l.unwrap().trim().parse().unwrap(); println!("{:?}", f64::from_bits(b)); } }\n')
run(["rustc", "-O", "-o", os.path.join(tmp, "oracle"), os.path.join(tmp, "oracle.rs")])
run(["g++", "-O1", "-o", os.path.join(tmp, "ref"), os.path.join(HERE, "ref_numfmt.cpp")])


def rust_text(bit_list):
    out = run([os.path.join(tmp, "oracle")], "".join(f"{b}\n" for b in bit_list)).split("\n")
    return out[: len(bit_list)]


def ref_run(lines):
    out = run([os.path.join(tmp, "ref")], "".join(l + "\n" for l in lines))
    res = out.split("\n")
    return res[: len(lines)]


EXTERN_HEADER = '''@extern("rt_write")
def write(fd: i64, p: ptr, n: i64) -> i64:
    pass

@extern("rt_alloc")
def alloc(n: i64) -> ptr:
    pass

@extern("rt_free")
def free(p: ptr):
    pass

@extern("rt_print_int")
def print_int(v: i64):
    pass

'''

# ---------------------------------------------------------------------------------------------
# float_text
def text_cases():
    cases = set()
    # powers of two and their neighbours, every exponent
    for e in range(2047):
        for m in (0, 1, (1 << 52) - 1):
            cases.add((e << 52) | m)
    cases.update([0, 1 << 63, 0x7FF0000000000000, 0xFFF0000000000000, 0x7FF8000000000000, 0xFFF8000000000000,
                  0x7FEFFFFFFFFFFFFF, 0x0010000000000000, 0x000FFFFFFFFFFFFF, 1, 2, 3])
    # integers, halves, quarters, short decimals
    for _ in range(400):
        cases.add(bits_of(float(rng.randint(-10**6, 10**6))))
        cases.add(bits_of(float(rng.randint(0, 2**60))))
        cases.add(bits_of(rng.randint(-10**6, 10**6) / 4.0))
        d = rng.randint(1, 8)
        cases.add(bits_of(float(f"{rng.randint(1, 10**d)}e{rng.randint(-25, 25)}")))
        cases.add(bits_of(float(f"{rng.randint(1, 10**17)}e{rng.randint(-330, 300)}")))
    for k in range(-10, 30):
        cases.add(bits_of(10.0 ** k))
        cases.add(bits_of(5.0 * 10.0 ** k))
        cases.add(bits_of(9.5 * 10.0 ** k))
    for _ in range(1500):
        cases.add(rng.getrandbits(64))
    for _ in range(300):  # doubles that are exactly halfway between two short decimals (ties)
        cases.add(bits_of(rng.randint(1, 1 << 20) / (1 << rng.randint(1, 30))))
    return sorted(cases)


def gen_text():
    cases = text_cases()
    expected = rust_text(cases)
    # the old C++ printer, for information: where does it differ from Rust?
    old = ref_run([f"t {signed(b)}" for b in cases])
    diffs = [(b, o, r) for b, o, r in zip(cases, old, expected) if o != r]
    if diffs:
        print(f"note: the old C++ printer differs from Rust on {len(diffs)} of {len(cases)} cases, e.g.",
              [(hex(b), o, r) for b, o, r in diffs[:3]])
    src = ["# generated by tools/testgen/gen_float.py; the expected text is what Rust prints for {:?}",
           "# Shortest round-trip printing of doubles (runtime/core/dtoa.seto), over %d bit patterns." % len(cases),
           "", EXTERN_HEADER.rstrip(), "", '@extern("rt_float_text")', "def float_text(bits: i64, buf: ptr) -> i64:", "    pass", "",
           "BITS: ptr = table64([" + ", ".join(str(b) for b in cases) + "])", "",
           "@export(\"main\")", "def main() -> i64:", "    buf = alloc(64)", "    i = 0",
           f"    while i < {len(cases)}:", "        n = float_text(i64(load64(BITS + 8 * i)), buf)",
           "        store8(buf + n, 10)", "        write(1, buf, n + 1)", "        i += 1", "    free(buf)", "    return 0", ""]
    open(os.path.join(OUT, "float_text.seto"), "w").write("\n".join(src))
    open(os.path.join(OUT, "float_text.out"), "w").write("\n".join(expected) + "\n")


# ---------------------------------------------------------------------------------------------
# float_parse
def exact(x):
    return format(Decimal(x), "f")


def parse_cases():
    out = []  # (text, consumed, bits)

    def add(text, value=None, consumed=None):
        if value is None:
            value = float(text.strip())
        out.append((text, len(text) if consumed is None else consumed, bits_of(value)))

    for _ in range(500):
        x = from_bits(rng.getrandbits(64))
        if math.isnan(x) or math.isinf(x):
            continue
        add(repr(x))
        add("%.17g" % x)
        add(exact(abs(x)) if len(exact(abs(x))) < 1500 else repr(x))
    for _ in range(300):
        e = rng.randint(1, 2045)
        x = from_bits((e << 52) | rng.getrandbits(52))
        y = from_bits(bits_of(x) + 1)
        mid = (Decimal(x) + Decimal(y)) / 2
        s = format(mid, "f")
        add(s)
        add(s + "1")                       # just above the midpoint
        add(s[:-1] + ("0" if s[-1] != "0" else "1"))
        add(format(mid, "e"))
    for _ in range(100):  # subnormals and their midpoints
        m = rng.getrandbits(rng.randint(1, 52)) or 1
        x = from_bits(m)
        y = from_bits(m + 1)
        mid = (Decimal(x) + Decimal(y)) / 2
        add(format(mid, "e"))
        add(format(Decimal(x), "e"))
    for _ in range(200):
        digits = "".join(rng.choice("0123456789") for _ in range(rng.randint(1, 30)))
        pt = rng.randint(0, len(digits))
        text = digits[:pt] + "." + digits[pt:]
        if rng.random() < 0.7:
            text += "e" + str(rng.randint(-340, 320))
        if text.startswith("."):
            text = "0" + text
        try:
            add(text)
        except ValueError:
            pass
    for text in ["0", "-0", "+0", "0.0", "00012.5", "-.5", "+.5", "5.", ".5E-3", "1e5", "1E5", "1e+5", "1e-5", "123456789012345678901234567890",
                 "0.000000000000000000000000000001", "1e308", "1.7976931348623157e308", "1.7976931348623158e308", "1.7976931348623159e308",
                 "1e309", "-1e309", "4.9e-324", "2.5e-324", "2.4e-324", "2.4703282292062327e-324", "2.4703282292062328e-324", "1e-400", "1e-5000",
                 "9007199254740993", "9007199254740992.5", "9007199254740993.0000000000000001", "0.1", "0.2", "0.3", "1e22", "1e23", "8.5e-5",
                 "123456789e-30", "1e0", "1e-0", "100000000000000000000", "3.14159265358979323846264338327950288"]:
        add(text)
    # long strings: 800+ digits plus a sticky tail
    base = Decimal(from_bits(0x3FF0000000000001)) + Decimal(from_bits(0x3FF0000000000002))
    base = format(base / 2, "f")
    add(base)
    add(base + "0" * 300 + "1")
    add(base + "0" * 900)
    add("0." + "0" * 400 + "1" + "0" * 400 + "5")
    add("1" + "0" * 400 + "e-400")
    add("1" + "0" * 700)
    add("0." + "9" * 800)
    add("1." + "0" * 770 + "1")
    # whitespace
    add("  1.5", 1.5)
    add("\t\n 2.5e1", 25.0)
    # hex floats
    for _ in range(200):
        mant = "".join(rng.choice("0123456789abcdef") for _ in range(rng.randint(1, 20)))
        pt = rng.randint(0, len(mant))
        text = "0x" + mant[:pt] + "." + mant[pt:] + "p" + str(rng.randint(-1100, 1000))
        try:
            add(text, float.fromhex(text))
        except OverflowError:
            out.append((text, len(text), 0x7FF0000000000000))
    for text in ["0x10", "0x1p3", "0X1.8P1", "0x.8", "0x0", "-0x1p-1074", "0x1p-1075", "0x1.8p-1075", "0x1.0000000000001p0", "0x1.00000000000008p0",
                 "0x1.00000000000018p0", "0x1fffffffffffffp0", "0x1p1023", "0x1p1024", "0xffffffffffffffffffp0"]:
        try:
            add(text, float.fromhex(text))
        except OverflowError:
            out.append((text, len(text), 0x7FF0000000000000))
    # inf, nan
    for text, bits in [("inf", 0x7FF0000000000000), ("-inf", 0xFFF0000000000000), ("Infinity", 0x7FF0000000000000), ("-INFINITY", 0xFFF0000000000000),
                       ("nan", 0x7FF8000000000000), ("-nan", 0xFFF8000000000000), ("NaN", 0x7FF8000000000000), ("nan(abc_1)", 0x7FF8000000000000)]:
        out.append((text, len(text), bits))
    # prefixes: the text, how much strtod consumes, the value of what it consumed
    for text, n in [("1.5abc", 3), ("1e", 1), ("1e+", 1), ("1e-x", 1), ("0x", 1), ("0xg", 1), (".e5", 0), (".", 0), ("-", 0), ("e5", 0), ("1.2.3", 3), ("12 34", 2),
                    ("infinit", 3), ("nan(ab", 3), ("nanx", 3), ("--1", 0), ("+-1", 0), ("0x1p", 3), ("0x1.8pz", 5), ("", 0), (" ", 0), ("abc", 0), ("1,5", 1)]:
        if n == 0:
            out.append((text, 0, 0))
        else:
            prefix = text[:n]
            if prefix.startswith("nan"):
                bits = 0x7FF8000000000000
            elif prefix.startswith("inf"):
                bits = 0x7FF0000000000000
            elif prefix.lower().startswith(("0x", "-0x", "+0x")):
                bits = bits_of(float.fromhex(prefix))
            else:
                bits = bits_of(float(prefix))
            out.append((text, n, bits))
    return out


def seto_str(s):
    assert all(32 <= ord(c) < 127 and c not in '"\\' or c in "\t\n" for c in s), s
    return '"' + s.replace("\t", "\\t").replace("\n", "\\n") + '"'


def gen_parse():
    cases = parse_cases()
    src = ["# generated by tools/testgen/gen_float.py; the expected bits come from Python's float() and float.fromhex(),",
           "# which round correctly. Each line is the number of bytes strtod consumed, then the double's bits.",
           "", EXTERN_HEADER.rstrip(), "", '@extern("rt_strtod")', "def strtod(p: ptr, n: i64, out: ptr) -> i64:", "    pass", "",
           "OUT: ptr = zeros(16)", "",
           "def t(s: ptr):", "    store64(OUT, 0)", "    n = strtod(s + 24, i64(load64(s + 16)), OUT)", "    print_int(n)", "    print_int(i64(load64(OUT)))", "",
           "@export(\"main\")", "def main() -> i64:"]
    exp = []
    for text, consumed, bits in cases:
        src.append(f"    t(lit({seto_str(text)}))")
        exp.append(str(consumed))
        exp.append(str(signed(bits)) if consumed > 0 else "0")
    src += ["    return 0", ""]
    open(os.path.join(OUT, "float_parse.seto"), "w").write("\n".join(src))
    open(os.path.join(OUT, "float_parse.out"), "w").write("\n".join(exp) + "\n")


# ---------------------------------------------------------------------------------------------
# float_fmt
def gen_fmt():
    lines, kinds = [], []
    fills = [32, 42, 48, 45, 95]
    aligns = [0, 60, 62, 94]

    def spec():
        return rng.choice(fills), rng.choice(aligns), rng.choice([0, 0, 1, 5, 8, 12, 20, 33])

    for v in [0, 1, -1, 7, -7, 255, -255, 65535, 2**31, -2**31, 2**63 - 1, -2**63, 123456789, -123456789, 1000, 999, 1000000]:
        for typ in [0, ord("x"), ord("X"), ord("b"), ord("o")]:
            for flags in [0, 1, 2, 4, 8, 3, 6, 5, 7]:
                fill, align, width = spec()
                lines.append(f"i {v} {fill} {align} {width} {flags | (typ << 8)}")
    for _ in range(300):
        v = rng.randint(-2**63, 2**63 - 1)
        fill, align, width = spec()
        lines.append(f"i {v} {fill} {align} {width} {rng.choice([0, 1, 2, 4, 8, 6, 7, 3]) | (rng.choice([0, 0, 120, 88, 98, 111]) << 8)}")
    nice = [0.0, -0.0, 1.0, -1.0, 0.5, 1.5, 2.5, 0.125, 0.1, 0.2, 0.3, 1 / 3, 2 / 3, 100.0, 1e15, 1e16, 1e17, 123456.789, 99.995, 9.995, 0.995, 0.0049999, 0.005, 999999.5,
            1e-5, 1.5e-7, 5e-324, 1.7976931348623157e308, 2.0**62, 2.0**-30, 12345678.9, 0.045, 1.005, 2.675, 8.5, 9.5, 0.25, 0.75]
    nan, inf = 0x7FF8000000000000, 0x7FF0000000000000
    for x in nice:
        b = bits_of(x)
        for prec in [-1, 0, 1, 2, 3, 6, 10, 17, 25]:
            for typ in [0, ord("f"), ord("e"), ord("E")]:
                fill, align, width = spec()
                flags = rng.choice([0, 0, 1, 2, 4, 3, 6, 7]) | (typ << 8)
                lines.append(f"f {signed(b)} {fill} {align} {width} {prec} {flags}")
    for b in [nan, inf, inf | 1 << 63]:
        for prec in [-1, 0, 2]:
            for typ in [0, ord("f"), ord("e"), ord("E")]:
                lines.append(f"f {signed(b)} 32 0 8 {prec} {typ << 8 | rng.choice([0, 1, 2, 4])}")
    for _ in range(1200):
        x = from_bits(rng.getrandbits(64))
        if math.isnan(x):
            continue
        if rng.random() < 0.5:
            x = round(rng.uniform(-1, 1) * 10 ** rng.randint(-8, 12), rng.randint(0, 9))
        b = bits_of(x)
        prec = rng.choice([-1, 0, 1, 2, 3, 4, 6, 8, 12, 15, 20, 30])
        if abs(x) >= 1e200 and prec > 50:
            prec = 6
        typ = rng.choice([0, ord("f"), ord("f"), ord("e"), ord("E")])
        if abs(x) > 1e150 and typ in (0, ord("f")) and prec >= 0:
            prec = min(prec, 20)
        fill, align, width = spec()
        flags = rng.choice([0, 0, 1, 2, 4, 3, 6, 7]) | (typ << 8)
        lines.append(f"f {signed(b)} {fill} {align} {width} {prec} {flags}")
    words = ["", "a", "hello", "x" * 15, "h\u00e9llo w\u00f6rld", "\u65e5\u672c\u8a9e\u30c6\u30b9\u30c8", "caf\u00e9", "tab\there", "emoji \U0001F600 ok"]
    for w in words:
        for prec in [-1, 0, 1, 3, 5, 100]:
            fill, align, width = spec()
            lines.append(f"s {w.encode().hex() if w else '-'} {fill} {align} {width} {prec}")
    results = ref_run(lines)
    # cross-check the plain fixed/exp results with Python's exact formatting
    for ln, res in zip(lines, results):
        p = ln.split()
        if p[0] != "f":
            continue
        bits, width, prec, flags = int(p[1]) & (2**64 - 1), int(p[4]), int(p[5]), int(p[6])
        typ = (flags >> 8) & 255
        x = from_bits(bits)
        if width == 0 and flags & 7 == 0 and prec >= 0 and not math.isnan(x) and not math.isinf(x):
            want = ("%.*" + {ord("f"): "f", ord("e"): "e", ord("E"): "E", 0: "f"}[typ]) % (prec, x)
            if want != res:
                sys.exit(f"the reference formatter and Python disagree on {ln!r}: {res!r} vs {want!r}")
    src = ["# generated by tools/testgen/gen_float.py; the expected text comes from tools/testgen/ref_numfmt.cpp, the C++ these",
           "# formatting functions replaced (and plain {:.Nf} / {:e} results are cross-checked with Python).", "",
           EXTERN_HEADER.rstrip(), "",
           '@extern("rt_fmt_int")', "def fmt_int(v: i64, fill: i64, align: i64, width: i64, flags: i64) -> ptr:", "    pass", "",
           '@extern("rt_fmt_float")', "def fmt_float(bits: i64, fill: i64, align: i64, width: i64, prec: i64, flags: i64) -> ptr:", "    pass", "",
           '@extern("rt_fmt_str")', "def fmt_str(s: ptr, fill: i64, align: i64, width: i64, prec: i64) -> ptr:", "    pass", "",
           '@extern("rt_num_release")', "def release(s: ptr):", "    pass", "",
           "def emit(s: ptr):", "    n = i64(load64(s + 16))", "    store8(s + 24 + n, 10)", "    write(1, s + 24, n + 1)", "    release(s)", "",
           "@export(\"main\")", "def main() -> i64:"]
    for ln in lines:
        p = ln.split()
        if p[0] == "i":
            src.append(f"    emit(fmt_int({p[1]}, {p[2]}, {p[3]}, {p[4]}, {p[5]}))")
        elif p[0] == "f":
            src.append(f"    emit(fmt_float({p[1]}, {p[2]}, {p[3]}, {p[4]}, {p[5]}, {p[6]}))")
        else:
            text = bytes.fromhex(p[1]).decode() if p[1] != "-" else ""
            lit = "".join(c if c not in '"\\' else "\\" + c for c in text)
            src.append(f"    emit(fmt_str(lit(\"{lit}\"), {p[2]}, {p[3]}, {p[4]}, {p[5]}))")
    src += ["    return 0", ""]
    open(os.path.join(OUT, "float_fmt.seto"), "w").write("\n".join(src))
    open(os.path.join(OUT, "float_fmt.out"), "w").write("\n".join(results) + "\n")


if __name__ == "__main__":
    gen_text()
    gen_parse()
    gen_fmt()
    print("generated float_text, float_parse and float_fmt in", OUT)
