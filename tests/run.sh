#!/usr/bin/env bash
# Regression tests: compile each tests/ok/*.seto and diff against .out; each tests/err/*.seto must
# fail to compile with the message in its first-line "# expect: ..." comment.
set -u
cd "$(dirname "$0")/.."
cargo build -q || exit 1
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fail=0
for f in tests/ok/*.seto; do
    if ./target/debug/setoc "$f" -o "$tmp/t" 2>"$tmp/err" && "$tmp/t" >"$tmp/out" && diff -u "${f%.seto}.out" "$tmp/out"; then
        echo "ok    $f"
    else echo "FAIL  $f"; cat "$tmp/err"; fail=1; fi
done
for f in tests/err/*.seto; do
    want=$(head -1 "$f" | sed -n 's/^# expect: //p')
    if ./target/debug/setoc "$f" -o "$tmp/t" 2>"$tmp/err"; then echo "FAIL  $f (compiled)"; fail=1
    elif grep -qF -- "$want" "$tmp/err"; then echo "ok    $f"
    else echo "FAIL  $f: wanted '$want', got: $(cat "$tmp/err")"; fail=1; fi
done
exit $fail
