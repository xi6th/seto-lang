#!/usr/bin/env python3
"""Benchmark harness: Seto (checked and --release) against C -O2 (plain and overflow-checked).

Usage: bench/harness.py [-n RUNS] [-c CPU] [--only NAME[,NAME]] [--python] [-- setoc flags]

Every program is pinned to one core with taskset and the variants are run interleaved
(round 1: all variants of all benchmarks, round 2: ...), so a slow patch of the machine hits every
variant alike. The reported time is the minimum over RUNS (default 15); the median is shown beside it
so a noisy run is visible. Outputs of all variants are compared and a mismatch is an error.

Columns:
  seto      setoc default: overflow, division and bounds checks on (the bar: this against plain C)
  seto_rel  setoc --release: checks off, integer arithmetic wraps
  c         gcc -O2, no checks (what the plain C source does)
  c_chk     gcc -O2 with __builtin_*_overflow and bounds checks on the same operations Seto checks
  seto/c    seto / c: below 1.00 means Seto wins against plain C
  seto/chk  seto / c_chk: the like-for-like comparison
"""
import argparse, os, resource, shutil, statistics, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NAMES = ["class_calls", "fib", "float_math", "list_ops", "loop_sum", "match_heavy", "nested", "string_build"]


def run(cmd, cpu):
    """CPU time (user + system) of the child: unlike wall-clock time it does not include the time the process
    spent waiting for the core, which varies a lot on a loaded machine."""
    r0 = resource.getrusage(resource.RUSAGE_CHILDREN)
    p = subprocess.run(["taskset", "-c", str(cpu)] + cmd, stdout=subprocess.PIPE, check=True)
    r1 = resource.getrusage(resource.RUSAGE_CHILDREN)
    return (r1.ru_utime - r0.ru_utime) + (r1.ru_stime - r0.ru_stime), p.stdout


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("-n", type=int, default=int(os.environ.get("BENCH_N", "15")))
    ap.add_argument("-c", type=int, default=int(os.environ.get("BENCH_CPU", "3")))
    ap.add_argument("--only", default="")
    ap.add_argument("--python", action="store_true")
    ap.add_argument("--setoc", default=os.path.join(ROOT, "target/release/setoc"))
    ap.add_argument("flags", nargs="*")
    a = ap.parse_args()
    names = a.only.split(",") if a.only else NAMES
    tmp = tempfile.mkdtemp(prefix="seto-bench-")
    try:
        variants = {}
        for n in names:
            src = os.path.join(ROOT, "bench", n + ".seto")
            v = {}
            for label, extra in (("seto", []), ("seto_rel", ["--release"])):
                out = os.path.join(tmp, f"{n}.{label}")
                subprocess.run([a.setoc, src] + a.flags + extra + ["-o", out], check=True)
                v[label] = [out]
            for label, cs in (("c", f"bench/c/{n}.c"), ("c_chk", f"bench/c/checked/{n}.c")):
                out = os.path.join(tmp, f"{n}.{label}")
                subprocess.run(["gcc", "-O2", os.path.join(ROOT, cs), "-o", out], check=True)
                v[label] = [out]
            if a.python:
                v["py"] = ["python3", os.path.join(ROOT, f"bench/py/{n}.py")]
            variants[n] = v
        times = {n: {k: [] for k in variants[n]} for n in names}
        outs = {n: {} for n in names}
        for _ in range(a.n):
            for n in names:
                for k, cmd in variants[n].items():
                    if k == "py" and _ > 0:
                        continue
                    dt, o = run(cmd, a.c)
                    times[n][k].append(dt)
                    outs[n][k] = o
        bad = 0
        print(f"pinned to cpu {a.c}, {a.n} interleaved runs, min (median) CPU seconds (user + system)")
        print(f"{'benchmark':<13}{'seto':>14}{'seto_rel':>14}{'c':>14}{'c_chk':>14}{'seto/c':>8}{'seto/chk':>9}")
        for n in names:
            t = times[n]
            ref = outs[n]["c"].split()
            for k, o in outs[n].items():
                if k in ("py",):
                    continue
                # float_math prints with different precision between C and Seto: compare numerically
                try:
                    same = [float(x) for x in o.split()] == [float(x) for x in ref] or all(
                        abs(float(x) - float(y)) <= 1e-9 * max(1.0, abs(float(y))) for x, y in zip(o.split(), ref))
                except ValueError:
                    same = o.split() == ref
                if not same:
                    print(f"  !! {n}: output of {k} differs from C", file=sys.stderr)
                    bad += 1

            def f(k):
                return f"{min(t[k]):.3f} ({statistics.median(t[k]):.3f})"
            r1 = min(t["seto"]) / min(t["c"])
            r2 = min(t["seto"]) / min(t["c_chk"])
            print(f"{n:<13}{f('seto'):>14}{f('seto_rel'):>14}{f('c'):>14}{f('c_chk'):>14}{r1:>8.2f}{r2:>9.2f}")
        return 1 if bad else 0
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


sys.exit(main())
