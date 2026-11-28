#!/usr/bin/env bash
# Regression tests: compile each tests/run-pass/*.seto and diff against .out (also checking for leaks);
# tests/compile-fail/*.seto must fail to compile, and tests/run-fail/*.seto must fail at run time, with the
# message in the first-line "# expect: ..." comment.
set -u
cd "$(dirname "$0")/.."
cargo build -q || exit 1
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fail=0
for f in tests/run-pass/*.seto; do
    # Passing programs must also finish without leaking heap objects and without stderr output.
    flags=$(head -1 "$f" | sed -n 's/^# flags: //p')
    # shellcheck disable=SC2086
    if ./target/debug/setoc "$f" $flags -o "$tmp/t" 2>"$tmp/err" && SETO_DEBUG_LEAKS=1 timeout 60 "$tmp/t" </dev/null >"$tmp/out" 2>>"$tmp/err" \
        && diff -u "${f%.seto}.out" "$tmp/out" && [ ! -s "$tmp/err" ]; then
        echo "ok    $f"
    else echo "FAIL  $f"; cat "$tmp/err"; fail=1; fi
done
for f in tests/compile-fail/*.seto; do
    want=$(head -1 "$f" | sed -n 's/^# expect: //p')
    if ./target/debug/setoc "$f" -o "$tmp/t" 2>"$tmp/err"; then echo "FAIL  $f (compiled)"; fail=1
    elif grep -qF -- "$want" "$tmp/err"; then echo "ok    $f"
    else echo "FAIL  $f: wanted '$want', got: $(cat "$tmp/err")"; fail=1; fi
done
# Programs that compile but must stop at run time with the expected message and a non-zero exit.
for f in tests/run-fail/*.seto; do
    want=$(head -1 "$f" | sed -n 's/^# expect: //p')
    if ! ./target/debug/setoc "$f" -o "$tmp/t" 2>"$tmp/err"; then echo "FAIL  $f (did not compile)"; fail=1
    elif timeout 60 "$tmp/t" </dev/null >/dev/null 2>"$tmp/err"; then echo "FAIL  $f (ran successfully)"; fail=1
    elif grep -qF -- "$want" "$tmp/err"; then echo "ok    $f"
    else echo "FAIL  $f: wanted '$want', got: $(cat "$tmp/err")"; fail=1; fi
done
# Multi-file programs: tests/modules/<case>/main.seto, with expected.out (its output) or
# expected.err (a message the compiler must print).
# A case may hold a `flags` file with extra setoc arguments (e.g. --package dep=../dep); the compiler
# then runs inside the case directory so the paths are relative to it.
root=$PWD
modcc() { # modcc <case dir> <setoc args...>
    local d=$1; shift
    if [ -f "$d/flags" ]; then (cd "$d" && "$root/target/debug/setoc" main.seto $(cat flags) "$@")
    else "$root/target/debug/setoc" "$d/main.seto" "$@"; fi
}
export SETO_PATH="$PWD/tests/modules/_lib"   # a directory of shared modules, for the `path` case
for d in tests/modules/*/; do
    if [ ! -f "$d/expected.out" ] && [ ! -f "$d/expected.err" ]; then continue; fi
    if [ -f "$d/expected.out" ]; then
        if modcc "$d" -o "$tmp/t" 2>"$tmp/err" && SETO_DEBUG_LEAKS=1 "$tmp/t" >"$tmp/out" 2>>"$tmp/err" \
            && diff -u "$d/expected.out" "$tmp/out" && [ ! -s "$tmp/err" ]; then echo "ok    $d"
        else echo "FAIL  $d"; cat "$tmp/err"; fail=1; fi
    else
        want=$(cat "$d/expected.err")
        if modcc "$d" -o "$tmp/t" 2>"$tmp/err"; then echo "FAIL  $d (compiled)"; fail=1
        elif grep -qF -- "$want" "$tmp/err"; then echo "ok    $d"
        else echo "FAIL  $d: wanted '$want', got: $(cat "$tmp/err")"; fail=1; fi
    fi
done
exit $fail
