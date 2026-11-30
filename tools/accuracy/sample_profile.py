#!/usr/bin/env python3
"""A tiny sampling profiler for Seto programs (there is no `perf` on every machine).

    tools/accuracy/sample_profile.py PROGRAM [args...]        flat profile by function
    tools/accuracy/sample_profile.py -t 3 PROGRAM             take ~3 seconds of samples at most

It starts the program under ptrace, stops it every ~0.3 ms, reads the instruction pointer, and maps it to a symbol
with `nm` (programs are static and keep their symbols). Output: function, share of samples. Needs permission to
ptrace a child, which an ordinary user has.
"""
import argparse, ctypes, os, signal, subprocess, sys, time, bisect, collections

libc = ctypes.CDLL(None, use_errno=True)
libc.ptrace.restype = ctypes.c_long
libc.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]
PTRACE_TRACEME, PTRACE_CONT, PTRACE_GETREGS, PTRACE_KILL = 0, 7, 12, 8
RIP_INDEX = 16  # user_regs_struct: r15 r14 r13 r12 rbp rbx r11 r10 r9 r8 rax rcx rdx rsi rdi orig_rax rip ...


def symbols(path):
    out = subprocess.run(["nm", "-n", "--defined-only", path], capture_output=True, text=True).stdout
    addrs, names = [], []
    for line in out.splitlines():
        p = line.split()
        if len(p) == 3 and p[1] in "tTwW":
            addrs.append(int(p[0], 16))
            names.append(p[2])
    return addrs, names


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("-t", type=float, default=20.0, help="stop sampling after this many seconds")
    ap.add_argument("-i", type=float, default=0.0003, help="interval between samples in seconds")
    ap.add_argument("-k", type=int, default=25, help="rows to print")
    ap.add_argument("cmd", nargs="+")
    a = ap.parse_args()
    exe = os.path.abspath(a.cmd[0])
    addrs, names = symbols(exe)
    pid = os.fork()
    if pid == 0:
        libc.ptrace(PTRACE_TRACEME, 0, None, None)
        os.dup2(os.open(os.devnull, os.O_WRONLY), 1)
        os.execv(exe, a.cmd)
    os.waitpid(pid, 0)
    regs = (ctypes.c_ulonglong * 27)()
    counts = collections.Counter()
    total = 0
    t_end = time.time() + a.t
    libc.ptrace(PTRACE_CONT, pid, None, None)
    while time.time() < t_end:
        time.sleep(a.i)
        os.kill(pid, signal.SIGSTOP)
        _, status = os.waitpid(pid, 0)
        if os.WIFEXITED(status) or os.WIFSIGNALED(status):
            break
        libc.ptrace(PTRACE_GETREGS, pid, None, ctypes.byref(regs))
        rip = regs[RIP_INDEX]
        i = bisect.bisect_right(addrs, rip) - 1
        counts[names[i] if i >= 0 else "?"] += 1
        total += 1
        libc.ptrace(PTRACE_CONT, pid, None, None)
    else:
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
    for name, n in counts.most_common(a.k):
        print(f"{100.0 * n / total:6.1f}%  {name}")
    print(f"({total} samples)", file=sys.stderr)


main()
