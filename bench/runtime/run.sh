#!/usr/bin/env bash
# Time the numeric runtime (float printing, parsing, formatting, math) against another compiler's
# runtime, e.g. the C++/glibc one from before the port:
#   OLD_SETOC=/path/to/old/setoc bench/runtime/run.sh
# Best of three, release mode. The programs print a checksum; the two runtimes should print the same
# (the math sum may differ in its last digits where glibc is not correctly rounded).
set -u
cd "$(dirname "$0")/../.."
cargo build -q || exit 1
NEW=./target/debug/setoc
OLD=${OLD_SETOC:-}
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
best() { python3 - "$@" <<'PY'
import subprocess, sys, time
best = 1e9
for _ in range(3):
    t = time.perf_counter()
    subprocess.run(sys.argv[1:], stdout=subprocess.DEVNULL, check=True)
    best = min(best, time.perf_counter() - t)
print(f"{best:.3f}")
PY
}
printf "%-12s %10s %10s\n" benchmark new_s old_s
for f in bench/runtime/*.seto; do
    n=$(basename "$f" .seto)
    "$NEW" "$f" --release -o "$tmp/$n.new" || { echo "$n: setoc failed"; continue; }
    s=$(best "$tmp/$n.new")
    o="-"
    if [ -n "$OLD" ]; then
        "$OLD" "$f" --release -o "$tmp/$n.old" && o=$(best "$tmp/$n.old")
        if [ "$("$tmp/$n.new")" != "$("$tmp/$n.old")" ]; then echo "  note: $n prints different output with the two runtimes"; fi
    fi
    printf "%-12s %10s %10s\n" "$n" "$s" "$o"
done
