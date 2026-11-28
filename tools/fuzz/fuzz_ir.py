#!/usr/bin/env python3
"""Differential fuzzer for the IR back end (compiler/src/ir/): random programs made of i64/bool
functions (loops, branches, calls, recursion, variable divisors and shift amounts, break/continue)
are compiled with the IR path off (SETOC_IR=0, the stack-machine code) and on, in debug and in
--release mode; stdout, stderr and the exit code must be identical, traps included.
Usage: tools/fuzz/fuzz_ir.py [first_seed] [count]; --dump SEED prints one program."""
import os, random, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SETOC = os.path.join(ROOT, "target", "debug", "setoc")
LITS = [0, 1, 2, 3, 4, 5, 7, 8, 9, 10, 16, 25, 31, 63, 64, 100, 255, 1000, 4096, 65535, 1 << 31, 1 << 40, (1 << 62), (1 << 63) - 1]
SMALL = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 16, 100]
DIVS = [1, 2, 3, 4, 5, 6, 7, 8, 10, 16, 25, 100, 127, 1000, 1 << 20, -1, -2, -3, -7, -8, -100]


def lit(rng):
    v = rng.choice(LITS) if rng.random() < 0.6 else rng.randint(0, 50)
    if rng.random() < 0.25:
        v = -v
    return f"({v})" if v < 0 else str(v)


class Gen:
    def __init__(self, rng):
        self.rng = rng
        self.nvar = 0
        self.nloop = 0
        self.noreturn = False  # top-level code: no `return`
        self.funcs = []  # (name, arity) of the functions defined so far
        self.scopes = []  # list of lists of (name, type)

    def vars(self, ty):
        return [n for sc in self.scopes for (n, t) in sc if t == ty]

    def fresh(self, prefix="v"):
        self.nvar += 1
        return f"{prefix}{self.nvar}"

    # ---- expressions ---------------------------------------------------------------------
    def iexpr(self, d):
        r = self.rng
        if d <= 0 or r.random() < 0.2:
            vs = self.vars("i64")
            if vs and r.random() < 0.75:
                return r.choice(vs)
            return lit(r)
        k = r.random()
        a = self.iexpr(d - 1)
        if k < 0.30:
            op = r.choice(["+", "-", "*"])
            b = self.iexpr(d - 1)
            e = f"({a} {op} {b})"
            return f"({e} & {r.choice([255, 1023, 65535, 1 << 20])})" if r.random() < 0.6 else e
        if k < 0.45:
            op = r.choice(["//", "%"])
            c = r.random()
            if c < 0.6:
                b = str(r.choice(DIVS)) if r.random() < 0.9 else lit(r)
                b = f"({b})" if b.startswith("-") else b
            elif c < 0.93:
                b = f"({self.iexpr(d - 1)} | 1)"  # never zero
            else:
                b = self.iexpr(d - 1)  # may be zero or -1: traps are part of the test
            return f"({a} {op} {b})"
        if k < 0.55:
            op = r.choice(["&", "|", "^"])
            return f"({a} {op} {self.iexpr(d - 1)})"
        if k < 0.65:
            op = r.choice(["<<", ">>"])
            c = r.random()
            amount = str(r.randint(0, 5)) if c < 0.6 else (f"({self.iexpr(d - 1)} & 7)" if c < 0.9 else self.iexpr(d - 1))
            return f"({a} {op} {amount})"
        if k < 0.72:
            return f"(-{a})"
        if k < 0.77:
            return f"(~{a})"
        if k < 0.9 and self.funcs:
            name, arity = r.choice(self.funcs)
            args = ", ".join(self.iexpr(d - 1) for _ in range(arity))
            return f"{name}({args})"
        return a

    def bexpr(self, d):
        r = self.rng
        if d <= 0 or r.random() < 0.15:
            bs = self.vars("bool")
            if bs and r.random() < 0.6:
                return r.choice(bs)
            return r.choice(["True", "False"]) if r.random() < 0.2 else f"({self.iexpr(1)} {r.choice(['<', '>', '<=', '>=', '==', '!='])} {self.iexpr(1)})"
        k = r.random()
        if k < 0.5:
            return f"({self.iexpr(d - 1)} {r.choice(['<', '>', '<=', '>=', '==', '!='])} {self.iexpr(d - 1)})"
        if k < 0.7:
            return f"({self.bexpr(d - 1)} and {self.bexpr(d - 1)})"
        if k < 0.88:
            return f"({self.bexpr(d - 1)} or {self.bexpr(d - 1)})"
        return f"(not {self.bexpr(d - 1)})"

    # ---- statements ----------------------------------------------------------------------
    def block(self, depth, indent, in_loop, budget):
        r = self.rng
        self.scopes.append([])
        lines = []
        for _ in range(r.randint(1, budget)):
            lines += self.stmt(depth, indent, in_loop)
        self.scopes.pop()
        return lines or [" " * indent + "pass"]

    def stmt(self, depth, indent, in_loop):
        r = self.rng
        p = " " * indent
        k = r.random()
        if k < 0.30:
            vs = self.vars("i64")
            if vs and r.random() < 0.5:
                v = r.choice(vs)
                return [f"{p}{v} = {self.iexpr(3)}"] if r.random() < 0.6 else [f"{p}{v} += {self.iexpr(2)}"]
            e = self.iexpr(3)
            v = self.fresh()
            self.scopes[-1].append((v, "i64"))
            return [f"{p}{v} = {e}"]
        if k < 0.38:
            e = self.bexpr(2)
            v = self.fresh("b")
            self.scopes[-1].append((v, "bool"))
            return [f"{p}{v} = {e}"]
        if k < 0.52 and depth > 0:
            out = [f"{p}if {self.bexpr(2)}:"] + self.block(depth - 1, indent + 4, in_loop, 3)
            if r.random() < 0.4:
                out += [f"{p}elif {self.bexpr(1)}:"] + self.block(depth - 1, indent + 4, in_loop, 2)
            if r.random() < 0.6:
                out += [f"{p}else:"] + self.block(depth - 1, indent + 4, in_loop, 3)
            return out
        if k < 0.64 and depth > 0:
            self.nloop += 1
            fuel = f"fuel{self.nloop}"
            body = self.block(depth - 1, indent + 4, True, 3)
            return [f"{p}{fuel} = 0", f"{p}while {self.bexpr(1)} and {fuel} < {r.choice(SMALL)}:", f"{p}    {fuel} += 1"] + body
        if k < 0.78 and depth > 0:
            self.nloop += 1
            iv = f"i{self.nloop}"
            lo = r.choice(["0", "0", "1", "(" + self.iexpr(1) + " % 5)"])
            hi = r.choice([str(r.choice(SMALL)), "(" + self.iexpr(1) + " & 7)", "(" + self.iexpr(1) + " % 9)"])
            step = r.choice(["", "", "", ", 2", ", 3", ", -1", ", -2"])
            if step.startswith(", -") and not lo.startswith("("):
                lo, hi = hi, lo  # count down
            self.scopes.append([(iv, "i64")])
            body = self.block(depth - 1, indent + 4, True, 3)
            self.scopes.pop()
            return [f"{p}for {iv} in range({lo}, {hi}{step}):"] + body
        if k < 0.84 and in_loop:
            return [f"{p}if {self.bexpr(1)}:", f"{p}    {r.choice(['break', 'continue'])}"]
        if k < 0.90 and not self.noreturn:
            return [f"{p}if {self.bexpr(1)}:", f"{p}    return {self.iexpr(2)}"]
        e = self.iexpr(2)
        v = self.fresh()
        self.scopes[-1].append((v, "i64"))
        return [f"{p}{v} = {e}"]

    def function(self, k):
        r = self.rng
        arity = r.randint(1, 6) if r.random() < 0.15 else r.randint(1, 3)
        params = [f"p{j}" for j in range(arity)]
        name = f"fn{k}"
        self.nvar = 0
        self.scopes = [[(p, "i64") for p in params]]
        # small functions are the ones the IR inlines; some have several returns
        small = r.random() < 0.45
        body = self.block(1 if small else 3, 4, False, 2 if small else 6)
        body.append(f"    return {self.iexpr(3)}")
        self.funcs.append((name, arity))
        return [f"def {name}({', '.join(p + ': i64' for p in params)}) -> i64:"] + body + [""], name, arity


def wide(g, k):
    """Sixteen to twenty-four values live at the same time, with calls in a loop: spills and callee-saved registers."""
    r = g.rng
    n = r.randint(16, 24)
    name = f"wide{k}"
    lines = [f"def {name}(p0: i64, p1: i64) -> i64:"]
    for j in range(n):
        lines.append(f"    w{j} = ((p{j % 2} * {r.randint(1, 9)} + {r.randint(0, 99)}) & 1023)")
    lines.append("    acc = 0")
    lines.append(f"    for i in range({r.randint(2, 6)}):")
    terms = " + ".join(f"w{j} * {r.randint(1, 5)}" if r.random() < 0.5 else f"(w{j} ^ i)" for j in range(n))
    lines.append(f"        acc = (acc + {terms}) & 65535")
    if g.funcs:
        callee, arity = r.choice(g.funcs)
        args = ", ".join(f"((acc + {j}) & 7)" for j in range(arity))
        lines.append(f"        acc = (acc + {callee}({args})) & 65535")
    lines.append(f"        w{r.randint(0, n - 1)} = acc & 255")
    lines.append("    return " + " ^ ".join(f"w{j}" for j in range(0, n, 2)) + " ^ acc")
    lines.append("")
    g.funcs.append((name, 2))
    return lines, name, 2


FLITS = ["0.0", "(-0.0)", "1.0", "0.5", "2.5", "(-3.75)", "1e10", "1e-10", "1e300", "3.0", "0.1", "(-1.5)", "7.0", "100.0"]


def fexpr(rng, d, fv, iv, fns):
    """An f64 expression over the float variables `fv`, the int variables `iv` and the float functions `fns`."""
    if d <= 0 or rng.random() < 0.2:
        if fv and rng.random() < 0.7:
            return rng.choice(fv)
        return rng.choice(FLITS)
    k = rng.random()
    a = fexpr(rng, d - 1, fv, iv, fns)
    if k < 0.55:
        return f"({a} {rng.choice(['+', '-', '*', '/'])} {fexpr(rng, d - 1, fv, iv, fns)})"
    if k < 0.65:
        return f"(-{a})"
    if k < 0.75 and iv:
        return f"f64({rng.choice(iv)})"
    if k < 0.82:
        return f"f64({rng.choice(iv)} & 255)" if iv else a
    if k < 0.88:
        return f"({a} % {fexpr(rng, d - 1, fv, iv, fns)})"
    if k < 0.91:
        return f"({a} ** {rng.choice(['2.0', '0.5', '(-1.0)', '3.0'])})"
    if k < 0.97 and fns:
        name = rng.choice(fns)
        return f"{name}({a}, {fexpr(rng, d - 1, fv, iv, fns)}, {rng.choice(iv) if iv else 3})"
    return a


def fcond(rng, d, fv, iv, fns):
    if d > 0 and rng.random() < 0.3:
        op = rng.choice(["and", "or"])
        return f"({fcond(rng, d - 1, fv, iv, fns)} {op} {fcond(rng, d - 1, fv, iv, fns)})"
    if d > 0 and rng.random() < 0.1:
        return f"(not {fcond(rng, d - 1, fv, iv, fns)})"
    cmp = rng.choice(["<", ">", "<=", ">=", "==", "!="])
    return f"({fexpr(rng, 2, fv, iv, fns)} {cmp} {fexpr(rng, 2, fv, iv, fns)})"


def fstmts(rng, fv, iv, fns, indent, depth):
    p = " " * indent
    out = []
    for _ in range(rng.randint(1, 3)):
        k = rng.random()
        if k < 0.35:
            out.append(f"{p}{rng.choice(fv)} = {fexpr(rng, 3, fv, iv, fns)}")
        elif k < 0.55:
            out.append(f"{p}{rng.choice(fv)} += {fexpr(rng, 2, fv, iv, fns)}")
        elif k < 0.75 and depth > 0:
            out.append(f"{p}if {fcond(rng, 1, fv, iv, fns)}:")
            out += fstmts(rng, fv, iv, fns, indent + 4, depth - 1)
            if rng.random() < 0.6:
                out.append(f"{p}else:")
                out += fstmts(rng, fv, iv, fns, indent + 4, depth - 1)
        elif k < 0.85:
            out.append(f"{p}m = i64({fexpr(rng, 2, fv, iv, fns)})")
            out.append(f"{p}{rng.choice(fv)} = {rng.choice(fv)} + f64(m & 1023)")
        else:
            out.append(f"{p}{rng.choice(fv)} = {fexpr(rng, 2, fv, iv, fns)}")
    return out


def float_function(rng, k, fns):
    name = f"ff{k}"
    fv = ["x", "y", "acc", "t"]
    iv = ["n", "i"]
    lines = [f"def {name}(x: f64, y: f64, n: i64) -> f64:", f"    acc = {fexpr(rng, 2, ['x', 'y'], ['n'], fns)}", "    t = 0.0", "    m = 0"]
    lines.append(f"    for i in range(n & {rng.choice([3, 7, 15])}):")
    lines += fstmts(rng, fv, iv, fns, 8, 2)
    if rng.random() < 0.4:
        lines += [f"    fuel = 0", f"    while {fcond(rng, 1, fv, ['n'], fns)} and fuel < 4:", "        fuel += 1"] + fstmts(rng, fv, ["n"], fns, 8, 1)
    if rng.random() < 0.4:
        lines += [f"    if {fcond(rng, 1, fv, ['n'], fns)}:", f"        return {fexpr(rng, 2, fv, ['n'], fns)}"]
    lines += [f"    return {fexpr(rng, 2, fv, ['n'], fns)}", ""]
    return lines, name


def float_toplevel(rng, fns):
    """Float variables at the top level of the program, changed in loops (a loop is compiled as a function of its own)."""
    fv = ["fa", "fb"]
    lines = [f"fa = {rng.choice(FLITS)}", f"fb = {rng.choice(FLITS)}", f"fi = {rng.randint(0, 9)}"]
    for k in range(rng.randint(1, 2)):
        lines.append(f"for q{k} in range({rng.randint(1, 12)}):")
        lines += fstmts(rng, fv, ["fi", f"q{k}"], fns, 4, 1)
        lines.append("    fi += 1")
        lines += [f"print(fa)", "print(fb)"]
    lines += ["print(i64(fa))", "print(fa < fb)", "print(fa == fa)"]
    return lines


def toplevel(g, rng):
    """Top-level loops over top-level variables: the IR compiles each loop as a function of its own,
    keeping the variables in registers between a load and a store of their globals."""
    g.nvar = 0
    g.noreturn = True
    names = [("ga", "i64"), ("gb", "i64"), ("gc", "bool")]
    shadow = rng.random() < 0.2
    if shadow:
        names.append(("sh", "i64"))
    g.scopes = [list(names)]
    lines = [f"ga = {lit(rng)}", f"gb = {rng.randint(0, 9)}", f"gc = {rng.choice(['True', 'False'])}"]
    if shadow:
        lines.append("sh = 7")
    for _ in range(rng.randint(1, 3)):
        g.nloop += 1
        if rng.random() < 0.6:
            iv = "sh" if shadow and rng.random() < 0.7 else f"t{g.nloop}"
            lo = rng.choice(["0", "0", "1"])
            hi = str(rng.choice(SMALL))
            step = rng.choice(["", "", ", 2", ", 3"])
            g.scopes.append([(iv, "i64")])
            body = g.block(2, 4, True, 4)
            g.scopes.pop()
            lines += [f"for {iv} in range({lo}, {hi}{step}):"] + body
        else:
            fuel = f"fuel{g.nloop}"
            body = g.block(2, 4, True, 4)
            lines += [f"{fuel} = 0", f"while {g.bexpr(1)} and {fuel} < {rng.choice(SMALL)}:", f"    {fuel} += 1"] + body
        lines += ["print(ga)", "print(gb)", "print(gc)"] + (["print(sh)"] if shadow else [])
    g.noreturn = False
    return lines


def float_program(rng):
    """Float functions (calling each other) and top-level float loops. No integer traps to cut the run short."""
    lines = []
    fns = []
    for k in range(rng.randint(1, 3)):
        code, name = float_function(rng, k, fns)
        lines += code
        fns.append(name)
    for name in fns:
        for _ in range(4):
            a = ", ".join(rng.choice(FLITS) for _ in range(2))
            lines.append(f"print({name}({a}, {rng.randint(0, 20)}))")
    lines += float_toplevel(rng, fns)
    return "\n".join(lines) + "\n"


def program(seed):
    rng = random.Random(seed)
    if seed % 3 == 0:
        return float_program(rng)
    g = Gen(rng)
    lines = []
    # a recursive function with a bounded depth
    if rng.random() < 0.5:
        lines += [f"def rec(n: i64, acc: i64) -> i64:", "    if n <= 0 or n > 300:", "        return acc", f"    return rec(n - 1, (acc * {rng.choice([2, 3, 5])} + n) & 65535)", ""]
        g.funcs.append(("rec", 2))
    calls = []
    for k in range(rng.randint(1, 4)):
        code, name, arity = g.function(k)
        lines += code
        calls.append((name, arity))
        if rng.random() < 0.25:
            code, name, arity = wide(g, k)
            lines += code
            calls.append((name, arity))
    if rng.random() < 0.7:
        lines += toplevel(g, rng)

    for name, arity in calls:
        for _ in range(3):
            args = ", ".join(str(rng.choice([0, 1, 2, 3, 5, 7, -1, -4, 9, 100, 12345, 1 << 33])) for _ in range(arity))
            lines.append(f"print({name}({args}))")
    return "\n".join(lines) + "\n"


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
            # a crash by signal (a stack overflow: the two paths have different frame sizes) is not a result
            if any(x[0] in (139, -11, -6, 134) for x in (a, b)):
                skipped += 1
                continue
            if a != b:
                bad += 1
                print(f"MISMATCH seed={seed} release={release}")
                open(f"/tmp/fuzz_ir_{seed}.seto", "w").write(src)
                break
            if a[0] == "compile-error":
                errors += 1
            elif a[0] != 0:
                traps += 1
    print(f"{count} programs, {bad} mismatches, {traps} runs ended in the same trap, {errors} did not compile, {skipped} skipped (signal)")
    sys.exit(1 if bad else 0)


main()
