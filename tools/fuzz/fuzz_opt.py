#!/usr/bin/env python3
"""Differential fuzzer for the peephole optimizer: random programs are compiled with the
optimizer on and off (SETOC_OPT=1/0, also in --release mode); stdout, stderr and the exit code
must be identical (traps included). Usage: tools/fuzz/fuzz_opt.py [first_seed] [count]."""
import os, random, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SETOC = os.path.join(ROOT, "target", "debug", "setoc")
TYPES = ["i64", "i32", "i16", "i8", "u64", "u32", "u8"]
LIMITS = {"i64": (-(1 << 63), (1 << 63) - 1), "i32": (-(1 << 31), (1 << 31) - 1), "i16": (-32768, 32767), "i8": (-128, 127),
          "u64": (0, (1 << 64) - 1), "u32": (0, (1 << 32) - 1), "u8": (0, 255)}
CONSTS = [1, 2, 3, 4, 5, 7, 8, 10, 16, 25, 100, 127, 255, 1000]


def lit(rng, ty):
    lo, hi = LIMITS[ty]
    c = rng.random()
    if c < 0.5:
        return rng.choice([v for v in CONSTS if lo <= v <= hi])
    if c < 0.7:
        return rng.randint(max(lo, -50), min(hi, 50))
    return rng.randint(lo, hi) if rng.random() < 0.3 else rng.randint(max(lo, -2000), min(hi, 2000))


def expr(rng, ty, vars_, depth):
    if depth == 0 or rng.random() < 0.25:
        pool = [v for v, t in vars_ if t == ty]
        if pool and rng.random() < 0.7:
            return rng.choice(pool)
        v = lit(rng, ty)
        return str(v) if v >= 0 else f"({v})"
    a = expr(rng, ty, vars_, depth - 1)
    b = expr(rng, ty, vars_, depth - 1)
    r = rng.random()
    if r < 0.12:
        return f"({a} + {b})"
    if r < 0.22:
        return f"({a} - {b})"
    if r < 0.32:
        return f"({a} * {b})"
    if r < 0.5:
        return f"({a} // {rng.choice([v for v in CONSTS if LIMITS[ty][0] <= v <= LIMITS[ty][1]])})"
    if r < 0.6:
        return f"({a} % {rng.choice([v for v in CONSTS if LIMITS[ty][0] <= v <= LIMITS[ty][1]])})"
    if r < 0.66:
        return f"({a} & {b})"
    if r < 0.72:
        return f"({a} | {b})"
    if r < 0.78:
        return f"({a} ^ {b})"
    if r < 0.82:
        return f"({a} << {rng.randint(0, 3)})"
    if r < 0.86:
        return f"({a} >> {rng.randint(0, 3)})"
    if r < 0.9 and ty.startswith("i"):
        return f"(-{a})"
    if r < 0.95:
        return f"f_{ty}({a}, {b})"
    return f"({a} // {b})" if rng.random() < 0.3 else f"({a} + {b})"


def cond(rng, vars_):
    ty = rng.choice(TYPES)
    ops = ["<", "<=", ">", ">=", "==", "!="]
    c = f"{expr(rng, ty, vars_, 2)} {rng.choice(ops)} {expr(rng, ty, vars_, 2)}"
    r = rng.random()
    if r < 0.2:
        d = f"{expr(rng, ty, vars_, 1)} {rng.choice(ops)} {expr(rng, ty, vars_, 1)}"
        return f"{c} {rng.choice(['and', 'or'])} {d}"
    if r < 0.3:
        return f"not ({c})"
    return c


def program(seed):
    rng = random.Random(seed)
    lines = []
    for ty in TYPES:
        lines += [f"def f_{ty}(a: {ty}, b: {ty}) -> {ty}:", f"    return a ^ b", ""]
    vars_ = []
    for k in range(rng.randint(4, 8)):
        ty = rng.choice(TYPES)
        name = f"g{k}"
        lines.append(f"{name}: {ty} = {lit(rng, ty)}")
        vars_.append((name, ty))
    for k in range(rng.randint(3, 6)):
        body = []
        local = list(vars_)
        for j in range(rng.randint(2, 6)):
            ty = rng.choice(TYPES)
            nm = f"v{j}"
            body.append(f"    {nm}: {ty} = {expr(rng, ty, local, 3)}")
            local.append((nm, ty))
            r = rng.random()
            if r < 0.4:
                body.append(f"    print({nm})")
            elif r < 0.7:
                body.append(f"    if {cond(rng, local)}:\n        print({nm})\n    else:\n        print(0)")
            else:
                body.append(f"    print({cond(rng, local)})")
        n = rng.randint(1, 20)
        body.append(f"    for i in range({n}):\n        t: i64 = {expr(rng, 'i64', local + [('i', 'i64')], 3)}\n        if {cond(rng, local)}:\n            print(t)")
        lines += [f"def fn{k}():"] + body + [""]
        lines.append(f"fn{k}()")
    return "\n".join(lines) + "\n"


def run(src, opt, release):
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "p.seto")
        open(p, "w").write(src)
        env = dict(os.environ, SETOC_OPT=opt)
        args = [SETOC, p, "-o", os.path.join(d, "p")] + (["--release"] if release else [])
        c = subprocess.run(args, capture_output=True, text=True, env=env)
        if c.returncode != 0:
            return ("compile-error", c.stderr.replace(p, "p"))
        r = subprocess.run([os.path.join(d, "p")], capture_output=True, text=True)
        return (r.returncode, r.stdout, r.stderr)


def main():
    first = int(sys.argv[1]) if len(sys.argv) > 1 else 0
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 100
    bad = 0
    traps = 0
    for seed in range(first, first + count):
        src = program(seed)
        for release in (False, True):
            a, b = run(src, "0", release), run(src, "1", release)
            if a != b:
                bad += 1
                print(f"MISMATCH seed={seed} release={release}")
                open(f"/tmp/fuzz_opt_{seed}.seto", "w").write(src)
                break
            if a[0] not in (0, "compile-error"):
                traps += 1
    print(f"{count} programs, {bad} mismatches, {traps} runs ended in the same trap")
    sys.exit(1 if bad else 0)


main()
