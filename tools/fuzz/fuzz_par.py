#!/usr/bin/env python3
"""Differential fuzzer for the parallel features: random programs that use `for ... in parallel(...)`, sort(),
par_sort(), sum() and par_sum() on lists around the sizes where the pool takes over are run with SETO_THREADS=1
(everything sequential), 3 and 12; stdout, stderr and the exit code must be identical, traps included. A
program is generated to fail in at most one way (one kind of trap), because which of two different failures
a parallel run reaches first is not defined. Usage: tools/fuzz/fuzz_par.py [first_seed] [count]."""
import os, random, re, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SETOC = os.path.join(ROOT, "target", "debug", "setoc")
CONSTS = [1, 2, 3, 5, 7, 10, 16, 31, 100, 255, 1000]
SIZES = [0, 1, 2, 7, 100, 4095, 4096, 4097, 19999, 20000, 20001, 65535, 65536, 65537, 90001]


def iexpr(rng, depth, vars_, trap):
    """An i64 expression over i (the loop index) and the body's own variables. `trap` is the one kind of
    failure this program may have: None, "div" or "ovf"."""
    if depth == 0 or rng.random() < 0.25:
        pool = vars_ + ["i"]
        if rng.random() < 0.7:
            return rng.choice(pool)
        return str(rng.choice(CONSTS))
    a = iexpr(rng, depth - 1, vars_, trap)
    b = iexpr(rng, depth - 1, vars_, trap)
    r = rng.random()
    if r < 0.15:
        return f"({a} + {b})"
    if r < 0.28:
        return f"({a} - {b})"
    if r < 0.4:
        return f"(({a} % 1000) * ({b} % 1000))"
    if r < 0.5:
        return f"({a} // {rng.choice(CONSTS)})"
    if r < 0.6:
        return f"({a} % {rng.choice(CONSTS)})"
    if r < 0.68:
        return f"({a} & {b})"
    if r < 0.74:
        return f"({a} ^ {b})"
    if r < 0.8:
        return f"abs({a} - {b})"
    if r < 0.86:
        return f"helper({a} % 977, {b} % 31)"
    if r < 0.9 and trap == "div":
        return f"({a} // ({b} - {b} + (i % 50) - 49))"     # zero for i == 49 (mod 50)
    if r < 0.94 and trap == "ovf":
        return f"(({a} + 4611686018427387904) * 2)"        # overflows i64 whenever a >= 0
    return f"({a} + {b})"


def fexpr(rng, depth, vars_):
    if depth == 0 or rng.random() < 0.3:
        if rng.random() < 0.6:
            return f"f64({rng.choice(vars_ + ['i'])} % 1000)"
        return rng.choice(["0.5", "1.25", "3.0", "0.001"])
    a = fexpr(rng, depth - 1, vars_)
    b = fexpr(rng, depth - 1, vars_)
    r = rng.random()
    if r < 0.2:
        return f"({a} + {b})"
    if r < 0.35:
        return f"({a} * {b})"
    if r < 0.45:
        return f"({a} - {b})"
    if r < 0.6:
        return f"sqrt(abs({a}))"
    if r < 0.7:
        return f"sin({a})"
    if r < 0.8:
        return f"({a} / ({b} * {b} + 1.0))"
    return f"({a} + {b})"


def body(rng, trap, floats):
    lines = []
    vars_ = []
    for k in range(rng.randint(1, 4)):
        name = f"t{k}"
        if floats:
            lines.append(f"{name} = {fexpr(rng, 2, [v for v in vars_ if False])}" if not vars_ else f"{name} = {fexpr(rng, 2, [])}")
            vars_.append(name)
        else:
            lines.append(f"{name} = {iexpr(rng, 3, vars_, trap)}")
            vars_.append(name)
    if not floats and rng.random() < 0.5:
        lines.append("acc = 0")
        lines.append(f"for j in range({rng.randint(1, 6)}):")
        lines.append(f"    acc += {iexpr(rng, 2, vars_, trap)} % 97 + j")
        vars_.append("acc")
    if not floats and rng.random() < 0.4:
        cond = f"{iexpr(rng, 2, vars_, trap)} % 3 == 0"
        lines.append(f"if {cond}:")
        lines.append(f"    t0 = t0 + {rng.choice(CONSTS)}")
        lines.append("else:")
        lines.append(f"    t0 = t0 - {rng.choice(CONSTS)}")
    if not floats and rng.random() < 0.2:
        lines.append(f"if i % {rng.choice([3, 5, 7])} == 0:")
        lines.append("    continue")
    final = fexpr(rng, 3, vars_ if False else []) if floats else iexpr(rng, 2, vars_, trap)
    return lines, final


def program(rng):
    trap = rng.choice([None, None, None, "div", "ovf"])
    n = rng.choice(SIZES)
    n = min(n, 5000) if rng.random() < 0.6 else n
    out = ["def helper(a: i64, b: i64) -> i64:", "    r = a", "    for k in range(b % 5):", "        r = r * 3 % 10007 + k", "    return r", ""]
    kinds = []
    # a parallel loop that fills a list of i64 (or f64)
    floats = rng.random() < 0.3
    ty = "f64" if floats else "i64"
    out.append(f"n = {n}")
    out.append(f"res: list[{ty}] = []")
    out.append("for q in range(n):")
    out.append("    res.append(0.0)" if floats else "    res.append(0)")
    out.append("for i in parallel(range(n)):")
    lines, final = body(rng, None if floats else trap, floats)
    for ln in lines:
        out.append("    " + ln)
    out.append(f"    res[i] = {final}")
    if floats:
        out += ["s = 0.0", "for v in res:", "    s += v", "print(s)"]
    else:
        out += ["s = 0", "for k in range(len(res)):", "    s = (s * 31 + res[k] % 1000003) % 1000000007", "print(s)"]
    # sorting and summing lists around the thresholds
    for block in range(rng.randint(1, 3)):
        start = len(out)
        m = rng.choice(SIZES)
        kind = rng.choice(["int", "int", "float", "str"])
        mod = rng.choice([3, 50, 100000, 1 << 30])
        seed = rng.randint(1, 1 << 20)
        out.append(f"x = u64({seed})")
        if kind == "int":
            out.append("ys: list[i64] = []")
            out.append(f"for q in range({m}):")
            out.append("    x = (x * 1103515245 + 12345) % 2147483648")
            out.append(f"    ys.append(i64(x) % {mod} - {mod // 3})")
            out.append("zs = sorted(ys)")
            out.append("ys.par_sort()" if rng.random() < 0.5 else "ys.sort()")
            out.append("print(ys == zs, len(ys), sum(ys), par_sum(ys))")
            out.append("if len(ys) > 0:")
            out.append("    print(ys[0], ys[len(ys) // 2], ys[len(ys) - 1])")
        elif kind == "float":
            out.append("ys: list[f64] = []")
            out.append(f"for q in range({m}):")
            out.append("    x = (x * 1103515245 + 12345) % 2147483648")
            out.append(f"    ys.append(f64(i64(x) % {mod}) / 3.0)")
            out.append("ys.sort()")
            out.append("print(len(ys), par_sum(ys), par_sum(ys) == par_sum(ys))")
            out.append("if len(ys) > 0:")
            out.append("    print(ys[0], ys[len(ys) - 1])")
        else:
            out.append("ys: list[str] = []")
            out.append(f"for q in range({m}):")
            out.append("    x = (x * 1103515245 + 12345) % 2147483648")
            out.append(f"    ys.append(\"k\" + str(i64(x) % {min(mod, 5000)}))")
            out.append("ys.sort()")
            out.append("d = 0")
            out.append("for q in range(1, len(ys)):")
            out.append("    if ys[q - 1] != ys[q]:")
            out.append("        d += 1")
            out.append("print(len(ys), d)")
            out.append("if len(ys) > 0:")
            out.append("    print(ys[0], ys[len(ys) - 1])")
        # every block has variables of its own (the same name cannot change type)
        for k in range(start, len(out)):
            out[k] = re.sub(r"\b(ys|zs|d)\b", lambda mt: f"{mt.group(1)}{block}", out[k])
    # a sum that may overflow
    if rng.random() < 0.3:
        big = rng.choice(["9223372036854775807", "4611686018427387904", "1000000000000"])
        m = rng.choice([100, 20000, 70000, 90000])
        pos = rng.randint(0, m - 1)
        out.append("big: list[i64] = []")
        out.append(f"for q in range({m}):")
        out.append(f"    if q == {pos} or q == {(pos * 7 + 3) % m}:")
        out.append(f"        big.append({big})")
        out.append("    else:")
        out.append("        big.append((q % 3) - 1)")
        out.append("print(sum(big))")
    return "\n".join(out) + "\n"


def run(exe, threads):
    env = dict(os.environ, SETO_DEBUG_LEAKS="1")
    if threads:
        env["SETO_THREADS"] = str(threads)
    r = subprocess.run([exe], env=env, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=120)
    return r.returncode, r.stdout, r.stderr


def main():
    first = int(sys.argv[1]) if len(sys.argv) > 1 else 0
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 20
    bad = traps = skipped = 0
    with tempfile.TemporaryDirectory() as tmp:
        for seed in range(first, first + count):
            src = program(random.Random(seed))
            path = os.path.join(tmp, "p.seto")
            exe = os.path.join(tmp, "p")
            open(path, "w").write(src)
            c = subprocess.run([SETOC, path, "-o", exe], capture_output=True, text=True)
            if c.returncode:
                print(f"seed {seed}: does not compile: {c.stderr.strip()[:300]}")
                bad += 1
                continue
            results = {t: run(exe, t) for t in (1, 3, 12)}
            if results[1][0] != 0:
                traps += 1
            ref = results[1]
            for t, got in results.items():
                if got != ref:
                    print(f"seed {seed}: threads={t} differs from threads=1\n  1: {ref[:1]} {ref[1][:200]!r} {ref[2][:200]!r}\n  {t}: {got[:1]} {got[1][:200]!r} {got[2][:200]!r}")
                    open(f"/tmp/fuzz_par_{seed}.seto", "w").write(src)
                    bad += 1
                    break
    print(f"{count} programs, {bad} mismatches, {traps} runs ended in the same trap")
    sys.exit(1 if bad else 0)


main()
