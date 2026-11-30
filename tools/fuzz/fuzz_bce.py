#!/usr/bin/env python3
"""Differential fuzzer for loop versioning (compiler/src/ir/versioning.rs): counted loops, nested up to three deep, that
read and write lists through affine index expressions (`i*n + k`, `k*m + j - 3`, ...) whose parts are loop counters
and loop-invariant values of every size (zero, negative, around 2^29 where the guard's range test flips, far beyond it).
The lists are sometimes too short, so the guard fails and the original loop has to trap, or take a negative index
through the slow path, exactly as the unversioned code does. The same loops are generated at the top level of the
program (outlined by the IR) and inside a function. Each program is compiled with the IR off (SETOC_IR=0) and on, in
debug and in --release mode; stdout, stderr and the exit code must be identical, traps included.
Usage: tools/fuzz/fuzz_bce.py [first_seed] [count]; --dump SEED prints one program."""
import os, random, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SETOC = os.path.join(ROOT, "target", "debug", "setoc")
SMALL = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 3, 4, 5]
BIG = [(1 << 28), (1 << 29) - 1, (1 << 29), (1 << 30), (1 << 31), (1 << 40), -1, -2, -5, -(1 << 29), -(1 << 35)]


def lit(v):
    return f"({v})" if v < 0 else str(v)


def invariant_value(rng, mostly_small=True):
    if mostly_small and rng.random() < 0.9:
        return rng.choice(SMALL)
    return rng.choice(BIG) if rng.random() < 0.6 else rng.randint(-20, 40)


def affine(rng, counters, invs):
    """A random sum of terms: counter, counter * invariant, invariant, constant."""
    terms = []
    for _ in range(rng.randint(1, 4)):
        kind = rng.random()
        if kind < 0.35:
            t = rng.choice(counters)
        elif kind < 0.7:
            t = rng.choice(counters) + " * " + rng.choice(invs)
        elif kind < 0.8:
            t = rng.choice(counters) + " * " + lit(rng.choice([2, 3, 4, -1, -2]))
        elif kind < 0.9:
            t = rng.choice(invs)
        else:
            t = lit(rng.choice([0, 1, 2, 3, -1, -2, 7]))
        terms.append(t)
    e = terms[0]
    for t in terms[1:]:
        e = "(" + e + " " + rng.choice(["+", "+", "-"]) + " " + t + ")"
    return e


def program(seed):
    rng = random.Random(seed)
    nvars = {"n": invariant_value(rng), "m": invariant_value(rng), "x": invariant_value(rng, mostly_small=False)}
    lens = {}
    for name in ("a", "b", "c"):
        lens[name] = rng.choice([100, 200, 400, 600]) if rng.random() < 0.7 else rng.choice([0, 1, 5, 12, 30, 64, rng.randint(0, 300)])
    invs = ["n", "m", "x"] if rng.random() < 0.3 else ["n", "m"]
    depth = rng.randint(1, 3)
    names = ["i", "j", "k"][:depth]
    # trip counts: small constants, a small invariant, or a range with a start
    bounds = []
    for _ in range(depth):
        r = rng.random()
        if r < 0.5:
            bounds.append("range(" + str(rng.randint(0, 9)) + ")")
        elif r < 0.7:
            bounds.append("range(n)" if 0 <= nvars["n"] < 12 else "range(4)")
        elif r < 0.9:
            lo = rng.randint(0, 3)
            bounds.append("range(" + str(lo) + ", " + str(lo + rng.randint(0, 8)) + ")")
        else:
            bounds.append("range(" + str(rng.randint(-2, 5)) + ")")
    body = []
    first = rng.choice(["s += a[IA]", "s += a[IA] * b[IB]", "s += a[IA] - b[IB]", "s = s + a[IA] + 1"])
    body.append(first.replace("IA", affine(rng, names, invs)).replace("IB", affine(rng, names, invs)))
    if rng.random() < 0.6:
        body.append("c[" + affine(rng, names, invs) + "] = s")
    if rng.random() < 0.3:
        body.append("c[" + affine(rng, names, invs) + "] = c[" + affine(rng, names, invs) + "] + " + str(rng.randint(0, 5)))
    if rng.random() < 0.15:
        body.append("t = a[" + affine(rng, names, invs) + "]")
        body.append("s += t")
    big_elems = rng.random() < 0.15

    def loops(indent):
        L = []
        for d in range(depth):
            L.append("    " * (indent + d) + "for " + names[d] + " in " + bounds[d] + ":")
        for b in body:
            L.append("    " * (indent + depth) + b)
        return L

    out = []
    # a function that owns its lists (created with `[]`, appended to, indexed, iterated with `for v in c`, dropped when it
    # returns), sometimes leaving early from inside the loops
    early = rng.random() < 0.3
    out += ["def own(n: i64, m: i64, x: i64) -> i64:"]
    for name in ("a", "b", "c"):
        elem = "q * 3000000000000000000" if big_elems else "q * 3 - 5"
        out += ["    " + name + ": list[i64] = []", "    for q in range(" + str(lens[name]) + "):", "        " + name + ".append(" + elem + ")"]
    out += ["    s = 0"]
    own_loops = loops(1)
    if early:
        own_loops.append("    " * (1 + depth) + "if s > " + str(rng.randint(-50, 400)) + ":")
        own_loops.append("    " * (2 + depth) + "return s")
    out += own_loops
    out += ["    for v in c:", "        s += v", "    return s", ""]
    # a function version
    out += ["def work(a: ref[list[i64]], b: ref[list[i64]], c: mut[list[i64]], n: i64, m: i64, x: i64) -> i64:", "    s = 0"]
    out += loops(1)
    out += ["    return s", ""]
    # the top-level version
    out += ["n = " + lit(nvars["n"]), "m = " + lit(nvars["m"]), "x = " + lit(nvars["x"])]
    for name in ("a", "b", "c"):
        out += [name + ": list[i64] = []"]
        elem = "q * 3000000000000000000" if big_elems else "q * 3 - 5"
        out += ["for q in range(" + str(lens[name]) + "):", "    " + name + ".append(" + elem + ")"]
    out += ["print(work(a, b, c, n, m, x))", "print(own(n, m, x))", "s = 0"]
    out += loops(0)
    out += ["print(s)"]
    out += ["t0 = 0", "for q in range(" + str(lens["c"]) + "):", "    t0 += c[q]", "print(t0)"]
    return "\n".join(out) + "\n"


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
                print("CRASH seed=" + str(seed) + " release=" + str(release) + " off=" + str(a[0]) + " on=" + str(b[0]))
                open("/tmp/fuzz_bce_" + str(seed) + ".seto", "w").write(src)
                continue
            if a != b:
                bad += 1
                print("MISMATCH seed=" + str(seed) + " release=" + str(release))
                open("/tmp/fuzz_bce_" + str(seed) + ".seto", "w").write(src)
                break
            if a[0] == "compile-error":
                errors += 1
                print("COMPILE ERROR seed=" + str(seed) + ": " + a[1][:200])
                open("/tmp/fuzz_bce_" + str(seed) + ".seto", "w").write(src)
                break
            elif a[0] != 0:
                traps += 1
    print(str(count) + " programs, " + str(bad) + " mismatches, " + str(traps) + " runs ended in the same trap, " + str(errors) + " did not compile, " + str(skipped) + " crashed")
    sys.exit(1 if bad or errors or skipped else 0)


main()
