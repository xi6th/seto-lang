#!/usr/bin/env bash
# Run the concurrency tests over and over to flush out races: tests/stress_conc.sh [iterations]
# (default 100). The runtime-mode tests (linked without libc) and two ordinary programs, the latter
# with the leak counter on, must give exactly their expected output every single time.
set -u
cd "$(dirname "$0")/.."
n=${1:-100}
cargo build -q || exit 1
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0
repeat() { # repeat <name> <expected .out> <binary>
    local bad=0 i
    for i in $(seq "$n"); do
        if ! SETO_DEBUG_LEAKS=1 timeout 60 "$3" </dev/null >"$tmp/out" 2>"$tmp/err" || ! cmp -s "$tmp/out" "$2" || [ -s "$tmp/err" ]; then
            bad=$((bad + 1))
            [ "$bad" = 1 ] && { echo "  first failure, run $i:"; diff "$2" "$tmp/out" | head -5; head -3 "$tmp/err"; }
        fi
    done
    if [ "$bad" = 0 ]; then echo "ok    $1 x $n"; else echo "FAIL  $1: $bad of $n runs differed"; fail=1; fi
}
for t in conc_tasks conc_channels conc_contention; do
    ./target/debug/setoc "tests/runtime/$t.seto" --runtime --no-libc -o "$tmp/$t" || { fail=1; continue; }
    repeat "tests/runtime/$t" "tests/runtime/$t.out" "$tmp/$t"
done
for t in conc_stress threads; do
    ./target/debug/setoc "tests/run-pass/$t.seto" -o "$tmp/$t" || { fail=1; continue; }
    repeat "tests/run-pass/$t" "tests/run-pass/$t.out" "$tmp/$t"
done
# The worker pool and the data-parallel features, with a few thread counts (the output must not depend on it).
for t in par_pool par_sort; do
    ./target/debug/setoc "tests/runtime/$t.seto" --runtime --no-libc -o "$tmp/$t" || { fail=1; continue; }
    repeat "tests/runtime/$t" "tests/runtime/$t.out" "$tmp/$t"
done
for t in range_basic shared elements floats calls; do
    ./target/debug/setoc "tests/par/$t.seto" -o "$tmp/$t" || { fail=1; continue; }
    for threads in 3 12; do
        export SETO_THREADS=$threads
        repeat "tests/par/$t (SETO_THREADS=$threads)" "tests/par/$t.out" "$tmp/$t"
    done
    unset SETO_THREADS
done
exit $fail
