#!/usr/bin/env bash
# Compile and run one runtime-mode test, and compare with its .out when there is one.
#   tests/runtime/run_one.sh NAME [NAME ...]        (names without the .seto)
cd "$(dirname "$0")/../.." || exit 1
status=0
for n in "$@"; do
    out=$(mktemp)
    if ! ./target/release/setoc "tests/runtime/$n.seto" --runtime --no-libc -o "$out.bin" 2>"$out.err"; then
        echo "FAIL  $n (did not compile)"; cat "$out.err"; status=1; continue
    fi
    timeout 120 "$out.bin" >"$out" 2>"$out.err"
    code=$?
    if [ -f "tests/runtime/$n.out" ]; then
        if diff -q "$out" "tests/runtime/$n.out" >/dev/null; then echo "ok    $n (exit $code)"; else echo "FAIL  $n (output differs, exit $code)"; status=1; fi
    else
        echo "ran   $n (exit $code) $(head -c 100 "$out.err")"
    fi
    rm -f "$out" "$out.bin" "$out.err"
done
exit $status
