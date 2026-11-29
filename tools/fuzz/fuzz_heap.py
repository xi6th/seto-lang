#!/usr/bin/env python3
"""Differential fuzzer for the heap part of the IR back end (compiler/src/ir/lower.rs): random programs that use a class
with integer, float and bool fields and methods that read and write them, an enum matched with captures, guards and
wildcards, lists of integers, floats and objects (append, index, assignment, len, negative and out-of-range indexes),
and top-level loops over all of them. Each program is compiled with the IR path off (SETOC_IR=0, the stack-machine code)
and on, in debug and in --release mode; stdout, stderr and the exit code must be identical, traps included.
Usage: tools/fuzz/fuzz_heap.py [first_seed] [count]; --dump SEED prints one program."""
import os, random, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SETOC = os.path.join(ROOT, "target", "debug", "setoc")
LITS = [0, 1, 2, 3, 5, 7, 9, 10, 31, 100, 1000, 65537, 1 << 31, 1 << 40, (1 << 62), (1 << 63) - 1]
SMALL = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 16, 30]


def lit(rng):
    v = rng.choice(LITS) if rng.random() < 0.5 else rng.randint(0, 40)
    if rng.random() < 0.2:
        v = -v
    return f"({v})" if v < 0 else str(v)


def small(rng):
    return str(rng.choice([0, 1, 2, 3, 4, 5, 7, 11]))


class G:
    def __init__(self, rng):
        self.rng = rng

    def iexpr(self, vs, d=2):
        r = self.rng
        if d == 0 or r.random() < 0.3:
            return r.choice(vs) if vs and r.random() < 0.7 else (small(r) if r.random() < 0.7 else lit(r))
        a, b = self.iexpr(vs, d - 1), self.iexpr(vs, d - 1)
        op = r.choice(["+", "-", "*", "+", "-", "&", "|", "^", "%", "//"])
        if op in ("%", "//"):
            b = str(r.choice([2, 3, 5, 7, 10, 16, 100]))
        return f"({a} {op} {b})"

    def bexpr(self, vs):
        r = self.rng
        op = r.choice(["<", ">", "<=", ">=", "==", "!="])
        return f"{self.iexpr(vs, 1)} {op} {self.iexpr(vs, 1)}"


def program(seed):
    rng = random.Random(seed)
    g = G(rng)
    L = []
    safe = rng.random() < 0.6  # keep the arithmetic small so that the run goes on to the end
    mod = rng.choice([1000003, 65521, 9973])

    def wrap(e):
        return f"(({e}) % {mod})" if safe else e

    # ---- the class
    L += ["class Acc:", "    def __init__(self):", "        self.n = 0", "        self.f = 1.5", "        self.ok = True", "        self.m = 7", ""]
    L += ["    def bump(self: mut[Acc], k: i64):", f"        self.n = {wrap('self.n + k')}", ""]
    L += ["    def mix(self: mut[Acc], k: i64):", f"        self.n = {wrap('self.n * 3 + k')}", "        self.m = self.m ^ (k & 255)", ""]
    L += ["    def scale(self: mut[Acc], k: f64):", "        self.f = self.f * k - 0.25", "        self.ok = self.f > 0.0", ""]
    L += ["    def get(self) -> i64:", "        return self.n", ""]
    L += ["    def both(self) -> i64:", "        if self.ok and self.m > 3:", "            return self.n + self.m", "        return self.n - self.m", ""]
    L += ["    def fget(self) -> f64:", "        return self.f", ""]
    # ---- the enum
    L += ["class Shape(Enum):", "    Circle: i64", "    Sq: i64", "    Pt: None", "    Flag: bool", "    Dbl: f64", ""]
    guard = rng.choice(["", " if r > 4", " if r % 2 == 0"])
    L += ["def area(s: ref[Shape]) -> i64:", "    match s:", f"        case Shape.Circle(r){guard}:", f"            return {wrap('r * r * 3')}"]
    L += ["        case Shape.Sq(w):", f"            return {wrap('w * w')}", "        case Shape.Pt:", "            return 0", "        case Shape.Dbl(x):", "            return i64(x * 2.0)"]
    L += ["        case Shape.Flag(b):", "            if b:", "                return 1", "            return 2"]
    if guard:
        L += ["        case Shape.Circle(r):", "            return r"]
    L += [""]
    # ---- list functions
    L += ["def fill(xs: mut[list[i64]], n: i64):", "    for i in range(n):", f"        xs.append({wrap('i * i - 3')})", ""]
    L += ["def total(xs: ref[list[i64]]) -> i64:", "    t = 0", "    for i in range(len(xs)):", f"        t = {wrap('t + xs[i]')}", "    return t", ""]
    off = rng.choice(["0", "0", "-1"] if safe else ["0", "0", "-1", "1", "len(xs)"])
    L += ["def poke(xs: mut[list[i64]], i: i64, v: i64):", f"    xs[i + {off}] = v", ""]
    L += ["def fsum(fs: ref[list[f64]]) -> f64:", "    t = 0.0", "    for i in range(len(fs)):", "        t = t + fs[i] * 0.5", "    return t", ""]
    L += ["def pick(shapes: ref[list[Shape]], i: i64) -> i64:", "    return area(shapes[i])", ""]

    # ---- top level
    L += ["a = Acc()", "xs: list[i64] = []", "fs: list[f64] = []", "bs: list[bool] = []"]
    L += ["shapes = [Shape.Circle(3), Shape.Sq(4), Shape.Pt, Shape.Flag(True), Shape.Circle(8), Shape.Dbl(2.5)]"]
    L += ["acc = 0", "cnt = 0"]
    L += [f"fill(xs, {rng.choice(SMALL)})"]
    nloops = rng.randint(2, 4)
    for k in range(nloops):
        n = rng.choice(SMALL + [50, 200])
        lo = rng.choice(["0", "0", "1"])
        vs = ["i", "acc", "cnt"]
        L += [f"for i in range({lo}, {n}):"]
        body = []
        for _ in range(rng.randint(1, 4)):
            c = rng.randint(0, 11)
            if c == 0:
                body.append(f"a.bump({g.iexpr(vs, 1)})")
            elif c == 1:
                body.append(f"a.mix({g.iexpr(vs, 1)})")
            elif c == 2:
                body.append(f"a.scale({rng.choice(['0.5', '1.5', '2.0', '0.9'])})")
            elif c == 3:
                body.append(f"acc = {wrap('acc + a.get()')}")
            elif c == 4:
                body.append(f"acc = {wrap('acc + a.both()')}")
            elif c == 5:
                body.append(f"xs.append({wrap(g.iexpr(vs, 1))})")
            elif c == 6:
                idx = rng.choice(["i % len(xs)", "-1", "0", "-(i % len(xs)) - 1"] if safe else ["i", "i % 3", "i - 2", "-1", "-i", "i % 5", "0"])
                body.append(f"acc = {wrap(f'acc + xs[{idx}]')}")
            elif c == 7:
                idx = rng.choice(["i % len(xs)", "-1", "0", "-(i % len(xs)) - 1"] if safe else ["i", "i % 3", "i - 2", "-1", "0"])
                body.append(f"xs[{idx}] = {g.iexpr(vs, 1)}")
            elif c == 8:
                body.append(f"acc = {wrap(f'acc + pick(shapes, i % 6)')}")
            elif c == 9:
                body.append(f"fs.append(f64(i) * a.fget())")
            elif c == 10:
                body.append(f"if {g.bexpr(vs)}:\n        cnt += 1")
            else:
                body.append(f"acc = {wrap('acc + len(xs)')}")
        for b in body:
            for ln in b.split("\n"):
                L.append("    " + ln)
        L += ["print(acc)", "print(cnt)", "print(a.get())", "print(len(xs))"]
    L += ["print(total(xs))", "print(fsum(fs))", "print(a.fget())"]
    for _ in range(rng.randint(0, 2)):
        L += [f"poke(xs, {rng.choice(['0', '-1'] if safe else ['0', '1', '-1', '3', '1000'])}, {lit(rng)})"]
    L += ["print(total(xs))"]
    return "\n".join(L) + "\n"


def run(src, ir, release):
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "p.seto")
        open(p, "w").write(src)
        env = dict(os.environ, SETOC_IR=ir)
        args = [SETOC, p, "-o", os.path.join(d, "p")] + (["--release"] if release else [])
        c = subprocess.run(args, capture_output=True, text=True, env=env)
        if c.returncode != 0:
            return ("compile-error", c.stderr.replace(p, "p"))
        try:
            r = subprocess.run([os.path.join(d, "p")], capture_output=True, text=True, timeout=20)
        except subprocess.TimeoutExpired:
            return ("timeout", "", "")
        return (r.returncode, r.stdout, r.stderr)


def main():
    if len(sys.argv) > 2 and sys.argv[1] == "--dump":
        print(program(int(sys.argv[2])), end="")
        return
    first = int(sys.argv[1]) if len(sys.argv) > 1 else 0
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 100
    bad = traps = errors = skipped = 0
    for seed in range(first, first + count):
        src = program(seed)
        for release in (False, True):
            a, b = run(src, "0", release), run(src, "1", release)
            if any(x[0] in (139, -11, -6, 134) for x in (a, b)):
                skipped += 1
                print(f"CRASH seed={seed} release={release} off={a[0]} on={b[0]}")
                open(f"/tmp/fuzz_heap_{seed}.seto", "w").write(src)
                continue
            if a != b:
                bad += 1
                print(f"MISMATCH seed={seed} release={release}")
                open(f"/tmp/fuzz_heap_{seed}.seto", "w").write(src)
                break
            if a[0] == "compile-error":
                errors += 1
                print(f"COMPILE ERROR seed={seed}: {a[1][:200]}")
                open(f"/tmp/fuzz_heap_{seed}.seto", "w").write(src)
                break
            elif a[0] != 0:
                traps += 1
    print(f"{count} programs, {bad} mismatches, {traps} runs ended in the same trap, {errors} did not compile, {skipped} crashed")
    sys.exit(1 if bad or errors or skipped else 0)


main()
