#!/usr/bin/env bash
# Data-parallelism tests. Every tests/par/*.seto is compiled once and run with SETO_THREADS=1 (everything
# sequential), 2, 4, 7 and with the default thread count; each run must print exactly the .out file, with
# nothing on stderr and no leaked object (SETO_DEBUG_LEAKS=1). The same output for every thread count is the
# promise of the parallel features: the program means the same thing however many CPUs run it.
#
#   tests/run_par.sh            run them
#   UPDATE=1 tests/run_par.sh   write the .out files from the single-thread run (check them by hand)
set -u
cd "$(dirname "$0")/.."
cargo build -q || exit 1
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fail=0
for f in tests/par/*.seto; do
    if ! ./target/debug/setoc "$f" -o "$tmp/t" 2>"$tmp/err"; then echo "FAIL  $f (did not compile)"; cat "$tmp/err"; fail=1; continue; fi
    if [ -n "${UPDATE:-}" ]; then
        SETO_THREADS=1 SETO_DEBUG_LEAKS=1 timeout 120 "$tmp/t" </dev/null >"${f%.seto}.out" || echo "note: $f exited with an error"
        echo "wrote ${f%.seto}.out"
        continue
    fi
    bad=""
    for t in 1 2 4 7 default; do
        if [ "$t" = default ]; then envv=(env -u SETO_THREADS); else envv=(env SETO_THREADS=$t); fi
        if ! "${envv[@]}" SETO_DEBUG_LEAKS=1 timeout 120 "$tmp/t" </dev/null >"$tmp/out" 2>"$tmp/err" \
            || ! diff -q "${f%.seto}.out" "$tmp/out" >/dev/null || [ -s "$tmp/err" ]; then
            bad="$bad $t"
            [ -s "$tmp/err" ] && echo "      threads=$t stderr: $(head -c 200 "$tmp/err")"
            diff -u "${f%.seto}.out" "$tmp/out" | head -8
        fi
    done
    if [ -z "$bad" ]; then echo "ok    $f"; else echo "FAIL  $f (threads:$bad)"; fail=1; fi
done
exit $fail
