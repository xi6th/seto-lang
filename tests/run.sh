#!/usr/bin/env bash
# Regression tests: compile each tests/run-pass/*.seto and diff against .out (also checking for leaks);
# tests/compile-fail/*.seto must fail to compile, and tests/run-fail/*.seto must fail at run time, with the
# message in the first-line "# expect: ..." comment. The network tests (net_*) run against local servers started
# here (tests/net/server.py); they are skipped when python3 is missing.
set -u
cd "$(dirname "$0")/.."
cargo build -q || exit 1
tmp=$(mktemp -d); trap 'net_stop; rm -rf "$tmp"' EXIT
fail=0
# The local servers of the network tests (tests/net/server.py), and the environment the I/O tests expect.
# shellcheck source=net/env.sh
source tests/net/env.sh
net_start "$tmp"
export SETO_TEST_VAR=from_env SETO_TEST_VAR2=other SETO_TEST_EMPTY= SETO_TEST_EQ=a=b=c
if [ "$(id -u)" = 0 ]; then export SETO_TEST_ROOT=1; fi
# A program may come with NAME.in (its standard input; /dev/null otherwise) and NAME.args (its arguments,
# one per line).
for f in tests/run-pass/*.seto; do
    if net_skipped "$f"; then echo "skip  $f"; continue; fi
    # Passing programs must also finish without leaking heap objects and without stderr output.
    flags=$(head -1 "$f" | sed -n 's/^# flags: //p')
    in=${f%.seto}.in; [ -f "$in" ] || in=/dev/null
    pargs=(); [ -f "${f%.seto}.args" ] && mapfile -t pargs <"${f%.seto}.args"
    # shellcheck disable=SC2086
    if ./target/debug/setoc "$f" $flags -o "$tmp/t" 2>"$tmp/err" && net_run "$f" env SETO_DEBUG_LEAKS=1 timeout 60 "$tmp/t" "${pargs[@]}" <"$in" >"$tmp/out" 2>>"$tmp/err" \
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
    in=${f%.seto}.in; [ -f "$in" ] || in=/dev/null
    pargs=(); [ -f "${f%.seto}.args" ] && mapfile -t pargs <"${f%.seto}.args"
    if ! ./target/debug/setoc "$f" -o "$tmp/t" 2>"$tmp/err"; then echo "FAIL  $f (did not compile)"; fail=1
    elif timeout 60 "$tmp/t" "${pargs[@]}" <"$in" >/dev/null 2>"$tmp/err"; then echo "FAIL  $f (ran successfully)"; fail=1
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
        if modcc "$d" -o "$tmp/t" 2>"$tmp/err" && SETO_DEBUG_LEAKS=1 "$tmp/t" </dev/null >"$tmp/out" 2>>"$tmp/err" \
            && diff -u "$d/expected.out" "$tmp/out" && [ ! -s "$tmp/err" ]; then echo "ok    $d"
        else echo "FAIL  $d"; cat "$tmp/err"; fail=1; fi
    else
        want=$(cat "$d/expected.err")
        if modcc "$d" -o "$tmp/t" 2>"$tmp/err"; then echo "FAIL  $d (compiled)"; fail=1
        elif grep -qF -- "$want" "$tmp/err"; then echo "ok    $d"
        else echo "FAIL  $d: wanted '$want', got: $(cat "$tmp/err")"; fail=1; fi
    fi
done
# Runtime-mode programs (the low-level layer of docs/RUNTIME.md), linked without libc: tests/runtime/*.seto.
# A program whose first line is "# expect: message" must stop with that message; the others must print
# their .out file. Each runs twice: normally and in debug mode (SETO_DEBUG_LEAKS=1: the allocator poisons
# freed memory and counts blocks). They get the arguments `one two`, SETO_TEST_VAR=from_env and an empty stdin.
runrt() { # runrt <debug: 1 or empty> <program>   (rtname: the test's file, rtin: its stdin)
    if [ -n "$1" ]; then net_run "$rtname" env SETO_DEBUG_LEAKS=1 SETO_TEST_VAR=from_env timeout 60 "$2" one two <"$rtin"
    else net_run "$rtname" env -u SETO_DEBUG_LEAKS SETO_TEST_VAR=from_env timeout 60 "$2" one two <"$rtin"; fi
}
for f in tests/runtime/*.seto; do
    if net_skipped "$f"; then echo "skip  $f"; continue; fi
    want=$(head -1 "$f" | sed -n 's/^# expect: //p')
    rtname=$f
    rtin=${f%.seto}.in; [ -f "$rtin" ] || rtin=/dev/null
    if ! ./target/debug/setoc "$f" --runtime --no-libc -o "$tmp/t" 2>"$tmp/err"; then echo "FAIL  $f (did not compile)"; cat "$tmp/err"; fail=1; continue; fi
    for dbg in "" 1; do
        mode=${dbg:+ (debug mode)}
        if [ -n "$want" ]; then
            if runrt "$dbg" "$tmp/t" >/dev/null 2>"$tmp/err"; then echo "FAIL  $f$mode (ran successfully)"; fail=1
            elif grep -qF -- "$want" "$tmp/err"; then echo "ok    $f$mode"
            else echo "FAIL  $f$mode: wanted '$want', got: $(cat "$tmp/err")"; fail=1; fi
        elif runrt "$dbg" "$tmp/t" >"$tmp/out" 2>"$tmp/err" && diff -u "${f%.seto}.out" "$tmp/out" && [ ! -s "$tmp/err" ]; then echo "ok    $f$mode"
        else echo "FAIL  $f$mode"; cat "$tmp/err"; fail=1; fi
    done
done
exit $fail
