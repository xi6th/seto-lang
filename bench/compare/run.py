#!/usr/bin/env python3
"""Compare Seto, C++, Rust and Python on the same workloads.

Each workload exists as NAME.seto, NAME.cpp, NAME.rs and NAME.py and prints the same answer. This script
compiles them, checks that every language printed the same answer, then times each program (best of N runs,
pinned to one CPU when taskset is available; CPU time, not wall time) and prints a table.

    bench/compare/run.py [-n RUNS] [workload ...]

Columns: seto = default (overflow-checked) build, seto_rel = `seto --release`, cpp = g++ -O2,
rust = rustc -O, python = python3 (the interpreter). `x cpp` is the time divided by the C++ time.
"""
import argparse, os, resource, shutil, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
WORKLOADS = ["fib", "sieve", "collatz", "mandelbrot", "matmul"]
TASKSET = ["taskset", "-c", "3"] if shutil.which("taskset") else []


def find_seto():
    for p in (os.path.join(ROOT, "target", "release", "seto"), shutil.which("seto")):
        if p and os.path.exists(p):
            return p
    sys.exit("run.py: seto not found (build it with ./x build)")


def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)


def build(name, tmp, seto):
    exes = {}
    src = lambda ext: os.path.join(HERE, f"{name}.{ext}")
    for key, flags in (("seto", []), ("seto_rel", ["--release"])):
        out = os.path.join(tmp, f"{name}.{key}")
        r = sh([seto, "build", src("seto"), "-o", out] + flags)
        if r.returncode:
            sys.exit(f"{name}.seto ({key}): {r.stderr}")
        exes[key] = [out]
    out = os.path.join(tmp, f"{name}.cpp.out")
    r = sh(["g++", "-O2", "-std=c++17", src("cpp"), "-o", out])
    if r.returncode:
        sys.exit(f"{name}.cpp: {r.stderr}")
    exes["cpp"] = [out]
    out = os.path.join(tmp, f"{name}.rust.out")
    r = sh(["rustc", "-O", "--edition", "2021", src("rs"), "-o", out])
    if r.returncode:
        sys.exit(f"{name}.rs: {r.stderr}")
    exes["rust"] = [out]
    exes["python"] = [sys.executable, src("py")]
    return exes


def timed(cmd):
    """CPU seconds (user + system) of one run, so other load on the machine matters less than with the wall clock."""
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    r = subprocess.run(TASKSET + cmd, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    return (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime), r


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("-n", type=int, default=3, help="runs per program; the best is reported")
    ap.add_argument("names", nargs="*", default=WORKLOADS)
    args = ap.parse_args()
    seto = find_seto()
    langs = ["seto", "seto_rel", "cpp", "rust", "python"]
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        for name in args.names:
            exes = build(name, tmp, seto)
            answers, best = {}, {}
            for lang in langs:
                times = []
                for _ in range(1 if lang == "python" and args.n > 1 else args.n):
                    dt, r = timed(exes[lang])
                    if r.returncode:
                        sys.exit(f"{name} ({lang}) failed: {r.stderr}")
                    answers[lang] = r.stdout.strip()
                    times.append(dt)
                best[lang] = min(times)
            if len(set(answers.values())) != 1:
                sys.exit(f"{name}: the languages disagree: {answers}")
            rows.append((name, answers["cpp"], best))
            print(f"{name}: answer {answers['cpp']} ok in all five", file=sys.stderr)

    print()
    head = f"{'workload':<12}{'answer':<16}" + "".join(f"{l:>10}" for l in langs) + f"{'seto x cpp':>12}{'rust x cpp':>12}{'py x cpp':>10}"
    print(head)
    print("-" * len(head))
    for name, ans, b in rows:
        cells = "".join(f"{b[l]:>10.3f}" for l in langs)
        print(f"{name:<12}{ans:<16}{cells}{b['seto'] / b['cpp']:>12.2f}{b['rust'] / b['cpp']:>12.2f}{b['python'] / b['cpp']:>10.0f}")
    print("\nseconds, best of", args.n, "(python: one run); lower is faster")


main()
