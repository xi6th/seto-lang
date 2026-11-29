#!/usr/bin/env python3
"""Runtime microbenchmarks: allocation, strings, dictionaries, number formatting, sorting, copying.

    bench/micro/run.py [-n RUNS] [-c CPU] [--setoc PATH] [--vs OTHER_SETOC] [--save FILE] [--against FILE] [name ...]

Each program prints a checksum; the reported time is the minimum CPU time (user + system) of RUNS runs
pinned to one core. --vs builds every program with a second compiler (for example a checkout of an older
commit) and alternates the runs of the two, so a slow patch of the machine hits both alike; the speedup column
is then other / this (above 1.00 means this build is faster) and a differing checksum is an error.
--save writes the numbers as JSON; --against compares with a saved file the same way.
"""
import argparse, glob, json, os, resource, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))


def cpu_run(cmd, cpu):
    r0 = resource.getrusage(resource.RUSAGE_CHILDREN)
    p = subprocess.run(["taskset", "-c", str(cpu)] + cmd, stdout=subprocess.PIPE, check=True, stdin=subprocess.DEVNULL)
    r1 = resource.getrusage(resource.RUSAGE_CHILDREN)
    return (r1.ru_utime - r0.ru_utime) + (r1.ru_stime - r0.ru_stime), p.stdout.decode().strip()


def compile_with(setoc, name, tag, tmp):
    exe = os.path.join(tmp, f"{name}.{tag}")
    subprocess.run([setoc, "build", os.path.join(HERE, name + ".seto"), "-o", exe], check=True)
    return exe


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("-n", type=int, default=7)
    ap.add_argument("-c", type=int, default=3)
    ap.add_argument("--setoc", default=os.path.join(ROOT, "target", "release", "setoc"))
    ap.add_argument("--vs")
    ap.add_argument("--save")
    ap.add_argument("--against")
    ap.add_argument("names", nargs="*")
    a = ap.parse_args()
    names = a.names or sorted(os.path.basename(f)[:-5] for f in glob.glob(os.path.join(HERE, "*.seto")))
    old = json.load(open(a.against)) if a.against else {}
    result = {}
    tmp = tempfile.mkdtemp(prefix="seto-micro-")
    head = f"{'benchmark':<16}{'seconds':>10}"
    if old or a.vs:
        head += f"{'before':>10}{'speedup':>10}"
    print(head)
    bad = False
    for n in names:
        exe = compile_with(a.setoc, n, "new", tmp)
        other = compile_with(a.vs, n, "old", tmp) if a.vs else None
        best, out = 1e9, None
        best_old, out_old = 1e9, None
        for _ in range(a.n):
            t, out = cpu_run([exe], a.c)
            best = min(best, t)
            if other:
                t, out_old = cpu_run([other], a.c)
                best_old = min(best_old, t)
        result[n] = {"seconds": best, "output": out}
        line = f"{n:<16}{best:>10.3f}"
        if other:
            line += f"{best_old:>10.3f}{best_old / best:>10.2f}"
            if out_old != out:
                line += "   OUTPUT CHANGED"
                bad = True
        elif n in old:
            o = old[n]
            line += f"{o['seconds']:>10.3f}{o['seconds'] / best:>10.2f}"
            if o["output"] != out:
                line += "   OUTPUT CHANGED"
                bad = True
        print(line)
    if a.save:
        json.dump(result, open(a.save, "w"), indent=1)
    sys.exit(1 if bad else 0)


main()
