#!/usr/bin/env bash
# Time each benchmark: Seto (setoc), C (gcc -O2) and Python 3, for context.
# Usage: bench/run.sh [setoc flags, e.g. --no-opt]. Python runs a smaller input (see its file); its
# time is scaled up to the Seto input size, so treat that column as a rough comparison only.
set -u
cd "$(dirname "$0")/.."
cargo build --release -q || exit 1
SETOC=./target/release/setoc
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
secs() { python3 - "$@" <<'EOF'
import subprocess, sys, time
best = 1e9
for _ in range(3):
    t = time.perf_counter()
    subprocess.run(sys.argv[1:], stdout=subprocess.DEVNULL, check=True)
    best = min(best, time.perf_counter() - t)
print(f"{best:.3f}")
EOF
}
declare -A SCALE=([loop_sum]=10 [nested]=25 [fib]=29 [float_math]=10 [list_ops]=5 [string_build]=1 [class_calls]=10 [match_heavy]=10)
printf "%-14s %9s %9s %14s\n" benchmark seto_s c_s python_s_scaled
for f in bench/*.seto; do
    n=$(basename "$f" .seto)
    "$SETOC" "$f" "$@" -o "$tmp/$n" || { echo "$n: setoc failed"; continue; }
    gcc -O2 "bench/c/$n.c" -o "$tmp/$n.c.out"
    s=$(secs "$tmp/$n"); c=$(secs "$tmp/$n.c.out"); p=$(secs python3 "bench/py/$n.py")
    ps=$(python3 -c "print(f'{$p * ${SCALE[$n]}:.1f}')")
    printf "%-14s %9s %9s %14s\n" "$n" "$s" "$c" "$ps"
done
