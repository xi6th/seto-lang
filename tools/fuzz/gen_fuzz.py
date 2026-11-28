#!/usr/bin/env python3
"""Ownership fuzzer: random valid programs mixing strings, lists, classes, moves, borrows, match,
try_ and loops with break/continue. Every program must compile, run, and finish without leaking
(SETO_DEBUG_LEAKS=1) and without stderr output. Usage: gen_fuzz.py [count] [seed]"""
import os, random, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SETOC = os.path.join(ROOT, "target/debug/setoc")

PRELUDE = """class Item:
    def __init__(self, name: str, n: i64):
        self.name = name
        self.n = n
    def label(self) -> str:
        return self.name + "#" + str(self.n)

class Shape(Enum):
    Circle: i64
    Rect: i64
    Named: str

def area(s: ref[Shape]) -> i64:
    match s:
        case Shape.Circle(r):
            return r * 3
        case Shape.Rect(w):
            return w * 2
        case Shape.Named(n):
            return len(n)
    return 0

def mk(n: i64) -> Item:
    return Item("i" + str(n), n)

def parse(s: str) -> Result[i64, str]:
    if len(s) > 2:
        return Err("long " + s)
    return Ok(len(s))

def chain(s: str) -> Result[i64, str]:
    a = parse(s.clone()).try_()
    b = parse(s + "x").try_()
    return Ok(a + b)

def take(xs: list[str]) -> i64:
    return len(xs)

def bump(n: mut[i64]):
    n += 1
"""


class G:
    def __init__(self, rnd):
        self.r = rnd
        self.k = 0
        self.strs, self.lists, self.items = [], [], []

    def fresh(self, p):
        self.k += 1
        return f"{p}{self.k}"

    def stmt(self, ind, depth, in_loop):
        r, pad = self.r, "    " * ind
        c = r.randrange(16)
        out = []
        if c == 0:
            v = self.fresh("s"); self.strs.append(v)
            out.append(f'{pad}{v} = "v{r.randrange(9)}" + "{"x" * r.randrange(3)}"')
        elif c == 1:
            v = self.fresh("l"); self.lists.append(v)
            items = ", ".join(f'"e{r.randrange(9)}"' for _ in range(r.randrange(4)))
            out.append(f"{pad}{v}: list[str] = [{items}]")
        elif c == 2:
            v = self.fresh("o"); self.items.append(v)
            out.append(f"{pad}{v} = mk({r.randrange(9)})")
        elif c == 3 and self.strs:
            out.append(f"{pad}print({r.choice(self.strs)})")
        elif c == 4 and self.strs and self.lists:
            out.append(f"{pad}{r.choice(self.lists)}.append({r.choice(self.strs)}.clone())")
        elif c == 5 and self.lists:
            out.append(f"{pad}print(take({r.choice(self.lists)}.clone()))")
        elif c == 6 and self.items:
            out.append(f"{pad}print({r.choice(self.items)}.label())")
        elif c == 7:
            out.append(f'{pad}print(chain("{"a" * r.randrange(4)}"))')
        elif c == 8:
            shape = r.choice([f"Shape.Circle({r.randrange(5)})", f"Shape.Rect({r.randrange(5)})", 'Shape.Named("zz")'])
            v = self.fresh("sh")
            out.append(f"{pad}{v} = {shape}")
            out.append(f"{pad}print(area({v}))")
        elif c == 9 and depth < 2:
            out.append(f"{pad}for i in range({r.randrange(1, 4)}):")
            saved = (len(self.strs), len(self.lists), len(self.items))
            out += self.block(ind + 1, depth + 1, True)
            self.strs, self.lists, self.items = self.strs[:saved[0]], self.lists[:saved[1]], self.items[:saved[2]]
        elif c == 10 and in_loop:
            v = self.fresh("t")
            out.append(f'{pad}{v} = "tmp" + str({r.randrange(9)})')
            out.append(f"{pad}if {r.choice(['i == 1', 'i > 0', 'i == 0'])}:")
            out.append(f"{pad}    {r.choice(['break', 'continue'])}")
            out.append(f"{pad}print({v})")
        elif c == 11 and depth < 2:
            out.append(f"{pad}if {r.choice(['True', 'False'])}:")
            saved = (len(self.strs), len(self.lists), len(self.items))
            out += self.block(ind + 1, depth + 1, in_loop)
            self.strs, self.lists, self.items = self.strs[:saved[0]], self.lists[:saved[1]], self.items[:saved[2]]
        elif c == 12 and self.strs and depth == 0:
            v = self.fresh("m")
            out.append(f"{pad}{v} = {self.strs.pop(r.randrange(len(self.strs)))}")  # move
            self.strs.append(v)
        elif c == 13:
            v = self.fresh("n")
            out.append(f"{pad}{v} = {r.randrange(9)}")
            out.append(f"{pad}bump({v})")
            out.append(f"{pad}print({v})")
        elif c == 14 and self.items:
            out.append(f"{pad}print({r.choice(self.items)}.n + {r.randrange(5)})")
        elif c == 15:
            match_arg = f'"{"b" * r.randrange(5)}"'
            out.append(f"{pad}match parse({match_arg}):")
            out.append(f"{pad}    case Ok(v):")
            out.append(f"{pad}        print(v)")
            out.append(f"{pad}    case Err(e):")
            out.append(f"{pad}        print(e)")
        if not out:
            out.append(f"{pad}pass")
        return out

    def block(self, ind, depth, in_loop):
        out = []
        for _ in range(self.r.randrange(2, 6)):
            out += self.stmt(ind, depth, in_loop)
        return out


def program(seed):
    g = G(random.Random(seed))
    body = []
    for _ in range(g.r.randrange(4, 10)):
        body += g.stmt(0, 0, False)
    return PRELUDE + "\n" + "\n".join(body) + "\n"


def main():
    if len(sys.argv) > 2 and sys.argv[1] == "--dump":
        print(program(int(sys.argv[2])))
        return
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 50
    seed0 = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    bad = 0
    with tempfile.TemporaryDirectory() as tmp:
        for s in range(seed0, seed0 + count):
            src = os.path.join(tmp, "f.seto")
            open(src, "w").write(program(s))
            c = subprocess.run([SETOC, src, "-o", os.path.join(tmp, "f")], capture_output=True, text=True)
            if c.returncode:
                print(f"seed {s}: compile error: {c.stderr.strip().splitlines()[0]}")
                bad += 1
                continue
            env = dict(os.environ, SETO_DEBUG_LEAKS="1")
            p = subprocess.run([os.path.join(tmp, "f")], capture_output=True, text=True, env=env, timeout=30)
            if p.returncode or p.stderr:
                print(f"seed {s}: exit {p.returncode}: {p.stderr.strip()[:200]}")
                bad += 1
    print(f"{count - bad}/{count} programs clean")
    sys.exit(1 if bad else 0)


main()
