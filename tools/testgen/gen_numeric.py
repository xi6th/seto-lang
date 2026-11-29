#!/usr/bin/env python3
"""Generate tests/run-pass/numeric_gen.seto and .out by running equivalent Rust as the oracle.

Each case is emitted twice: as Rust using checked_* operations and `as` casts, and as a Seto
function. The Rust program says what every case should print; cases that overflow in Rust print
OVF and are left out of the Seto program (overflow traps are covered by tests/run-fail). The
generated files are committed, so running the test-suite does not need rustc; rerun this script
(python3 tools/testgen/gen_numeric.py) only to regenerate them.
"""
import random, subprocess, sys, tempfile, os, struct

random.seed(20260101)
TYPES = {"i8": (8, True), "i16": (16, True), "i32": (32, True), "i64": (64, True),
         "u8": (8, False), "u16": (16, False), "u32": (32, False), "u64": (64, False)}

def rng(t):
    b, s = TYPES[t]
    return (-(1 << (b - 1)), (1 << (b - 1)) - 1) if s else (0, (1 << b) - 1)

def pick(t):
    lo, hi = rng(t)
    special = [0, 1, 2, 3, 7, 10, 100, lo, hi, lo + 1, hi - 1, hi // 2, -1, -2, -7]
    c = [v for v in special if lo <= v <= hi]
    return random.choice(c) if random.random() < 0.6 else random.randint(lo, hi)

def lit(v):                      # Rust and Seto agree on integer literal text
    return str(v)

def flit(x):                     # shortest round-trip decimal; Rust and Seto both read it exactly
    return repr(x)

cases = []   # (rust_stmts, seto_stmts) each ends by printing exactly one line

def int_case():
    t = random.choice(list(TYPES))
    a, b = pick(t), pick(t)
    kind = random.choice(["add", "sub", "mul", "div", "rem", "and", "or", "xor", "shl", "shr",
                          "lt", "gt", "le", "ge", "eq", "ne", "neg", "not", "cast"])
    decl_r = f"let a: {t} = {lit(a)}; let b: {t} = {lit(b)};"
    decl_s = [f"a: {t} = {lit(a)}", f"b: {t} = {lit(b)}"]
    chk = {"add": "checked_add", "sub": "checked_sub", "mul": "checked_mul",
           "div": "checked_div", "rem": "checked_rem"}
    sym = {"add": "+", "sub": "-", "mul": "*", "div": "//", "rem": "%", "and": "&", "or": "|", "xor": "^",
           "lt": "<", "gt": ">", "le": "<=", "ge": ">=", "eq": "==", "ne": "!="}
    if kind in chk:
        r = f"{decl_r} match a.{chk[kind]}(b) {{ Some(v) => println!(\"{{}}\", v), None => println!(\"OVF\") }}"
        s = decl_s + [f"print(a {sym[kind]} b)"]
    elif kind in ("and", "or", "xor"):
        op = {"and": "&", "or": "|", "xor": "^"}[kind]
        r = f"{decl_r} println!(\"{{}}\", a {op} b);"
        s = decl_s + [f"print(a {sym[kind]} b)"]
    elif kind in ("lt", "gt", "le", "ge", "eq", "ne"):
        r = f"{decl_r} println!(\"{{}}\", a {sym[kind]} b);"
        s = decl_s + [f"print(a {sym[kind]} b)"]
    elif kind in ("shl", "shr"):
        amt = random.randint(0, TYPES[t][0] + 2)
        fn = "checked_shl" if kind == "shl" else "checked_shr"
        r = f"let a: {t} = {lit(a)}; let s: u32 = {amt}; match a.{fn}(s) {{ Some(v) => println!(\"{{}}\", v), None => println!(\"OVF\") }}"
        s = [f"a: {t} = {lit(a)}", f"s: u32 = {amt}", f"print(a {'<<' if kind == 'shl' else '>>'} s)"]
    elif kind == "neg":
        if not TYPES[t][1]:
            return int_case()
        r = f"let a: {t} = {lit(a)}; match a.checked_neg() {{ Some(v) => println!(\"{{}}\", v), None => println!(\"OVF\") }}"
        s = [f"a: {t} = {lit(a)}", "print(-a)"]
    elif kind == "not":
        r = f"let a: {t} = {lit(a)}; println!(\"{{}}\", !a);"
        s = [f"a: {t} = {lit(a)}", "print(~a)"]
    else:
        u = random.choice(list(TYPES))
        r = f"let a: {t} = {lit(a)}; println!(\"{{}}\", a as {u});"
        s = [f"a: {t} = {lit(a)}", f"print({u}(a))"]
    cases.append((r, s))

def float_case():
    def fv():
        c = random.random()
        if c < .3: return random.choice([0.0, -0.0, 1.0, -1.0, 0.5, 2.5, 1e16, 1e-5, 123456789.125, 0.1, 0.2, 3.0, 1e300, 5e-324])
        if c < .6: return round(random.uniform(-1000, 1000), random.randint(0, 8))
        return random.uniform(-1e6, 1e6) * 10 ** random.randint(-8, 8)
    a, b = fv(), fv()
    kind = random.choice(["add", "sub", "mul", "div", "rem", "lt", "gt", "le", "ge", "eq", "ne", "neg", "show",
                          "to_i64", "to_u8", "to_i32", "to_u64", "to_i8", "to_u32"])
    ops = {"add": "+", "sub": "-", "mul": "*", "div": "/", "rem": "%", "lt": "<", "gt": ">", "le": "<=", "ge": ">=", "eq": "==", "ne": "!="}
    decl_r = f"let a: f64 = {flit(a)}; let b: f64 = {flit(b)};"
    decl_s = [f"a: f64 = {flit(a)}", f"b: f64 = {flit(b)}"]
    if kind in ops:
        fmt = "{}" if kind in ("lt", "gt", "le", "ge", "eq", "ne") else "{:?}"
        r = f"{decl_r} println!(\"{fmt}\", a {ops[kind]} b);"
        s = decl_s + [f"print(a {ops[kind]} b)"]
    elif kind == "neg":
        r = f"{decl_r} println!(\"{{:?}}\", -a);"; s = decl_s + ["print(-a)"]
    elif kind == "show":
        r = f"{decl_r} println!(\"{{:?}}\", a);"; s = decl_s + ["print(a)"]
    else:
        u = kind[3:]
        r = f"{decl_r} println!(\"{{}}\", a as {u});"; s = decl_s + [f"print({u}(a))"]
    cases.append((r, s))

for _ in range(2200): int_case()
for _ in range(500): float_case()
for t in TYPES:                      # int -> float casts
    a = pick(t)
    cases.append((f"let a: {t} = {lit(a)}; println!(\"{{:?}}\", a as f64);", [f"a: {t} = {lit(a)}", "print(f64(a))"]))

rust = "fn main() {\n" + "\n".join("    { " + r + " }" for r, _ in cases) + "\n}\n"
d = tempfile.mkdtemp()
open(f"{d}/o.rs", "w").write(rust)
if subprocess.run(["rustc", "-O", "--cap-lints", "allow", "-o", f"{d}/o", f"{d}/o.rs"]).returncode:
    sys.exit("rustc failed")
out = subprocess.run([f"{d}/o"], capture_output=True, text=True).stdout.split("\n")[:-1]
assert len(out) == len(cases), (len(out), len(cases))

seto, expected, calls = ["# generated by tools/testgen/gen_numeric.py; expected output comes from equivalent Rust\n"], [], []
n = 0
for (r, s), o in zip(cases, out):
    if o == "OVF":
        continue
    seto.append(f"def t{n}():\n" + "".join(f"    {line}\n" for line in s))
    calls.append(f"t{n}()")
    expected.append(o)
    n += 1
seto.append("\n".join(calls) + "\n")
here = os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "tests")
open(f"{here}/run-pass/numeric_gen.seto", "w").write("\n".join(seto))
open(f"{here}/run-pass/numeric_gen.out", "w").write("\n".join(expected) + "\n")
print(f"{n} cases kept, {len(cases) - n} overflow cases left out")
