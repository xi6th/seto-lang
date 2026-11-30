#!/usr/bin/env bash
# Parallel speed-ups: each program runs with SETO_THREADS=1 (everything sequential) and with every CPU, best of N.
#   bench/parallel/run.sh [runs]       (default 5)
set -u
cd "$(dirname "$0")/../.."
cargo build --release -q || exit 1
runs=${1:-5}
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cpus=$(nproc)
best() { # best <threads> <binary>: the shortest wall time of $runs runs, in seconds
    python3 - "$1" "$2" "$runs" <<'EOF'
import os, subprocess, sys, time
t, exe, runs = sys.argv[1], sys.argv[2], int(sys.argv[3])
env = dict(os.environ, SETO_THREADS=t)
best = 1e9
for _ in range(runs):
    s = time.perf_counter()
    r = subprocess.run([exe], env=env, stdout=subprocess.PIPE, stdin=subprocess.DEVNULL)
    best = min(best, time.perf_counter() - s)
print(f"{best:.3f}", r.stdout.decode().strip().replace("\n", " "))
EOF
}
printf "%-12s %10s %10s %9s   %s\n" program "1 thread" "$cpus threads" speedup answer
for f in bench/parallel/*.seto; do
    n=$(basename "$f" .seto)
    ./target/release/setoc "$f" -o "$tmp/$n" || { echo "$n: setoc failed"; continue; }
    read -r one a1 <<<"$(best 1 "$tmp/$n")"
    read -r all a2 <<<"$(best "$cpus" "$tmp/$n")"
    [ "$a1" = "$a2" ] || echo "WARNING: $n answers differ: $a1 / $a2"
    printf "%-12s %10s %10s %8.1fx   %s\n" "$n" "$one" "$all" "$(python3 -c "print($one / $all)")" "$a1"
done
