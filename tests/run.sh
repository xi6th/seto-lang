#!/usr/bin/env bash
# Regression tests: compile each tests/run-pass/*.seto and diff against .out (also checking for leaks);
# tests/compile-fail/*.seto must fail to compile, and tests/run-fail/*.seto must fail at run time, with the
# message in the first-line "# expect: ..." comment. The network tests (net_*) run against local servers started
# here (tests/net/server.py); they are skipped when python3 is missing.
#
# The tests run in parallel, one job per CPU core (JOBS=4 tests/run.sh for another number, JOBS=1 for one at a
# time). Every test has its own scratch directory, and the results are printed in a fixed order at the end.
set -u
cd "$(dirname "$0")/.."
cargo build -q || exit 1
JOBS=${JOBS:-$(nproc 2>/dev/null || echo 4)}
tmp=$(mktemp -d); trap 'net_stop; rm -rf "$tmp"' EXIT
mkdir -p "$tmp/res"
# The local servers of the network tests (tests/net/server.py), and the environment the I/O tests expect.
# shellcheck source=net/env.sh
source tests/net/env.sh
net_start "$tmp"
export SETO_TEST_VAR=from_env SETO_TEST_VAR2=other SETO_TEST_EMPTY= SETO_TEST_EQ=a=b=c
if [ "$(id -u)" = 0 ]; then export SETO_TEST_ROOT=1; fi
root=$PWD
export SETO_PATH="$PWD/tests/modules/_lib"   # a directory of shared modules, for the `path` case

# ---- the job pool ------------------------------------------------------------------------------------------------
# job <function> <args>... runs the function in the background (at most $JOBS at a time). The function writes its
# result lines with say and marks a failure with bad; both go to files named after the job's number.
JOBN=0
PIDS=()
job() {
    # wait for a free slot; the test servers are background jobs of this shell too, so they are not counted
    while [ "$(jobs -rp | grep -vx -- "${NET_PID:-0}" | wc -l)" -ge "$JOBS" ]; do sleep 0.02; done
    JOBN=$((JOBN + 1))
    local k=$JOBN
    (
        out="$tmp/res/$k.out"; : >"$out"; failed="$tmp/res/$k.fail"
        d=$(mktemp -d "$tmp/j.XXXXXX")          # this test's scratch directory
        "$@"
        rm -rf "$d"
    ) &
    PIDS+=($!)
}
say() { printf '%s\n' "$*" >>"$out"; }
bad() { : >"$failed"; }

# A program may come with NAME.in (its standard input; /dev/null otherwise) and NAME.args (its arguments,
# one per line).
t_pass() {
    local f=$1
    if net_skipped "$f"; then say "skip  $f"; return; fi
    # Passing programs must also finish without leaking heap objects and without stderr output.
    local flags in pargs=()
    flags=$(head -1 "$f" | sed -n 's/^# flags: //p')
    in=${f%.seto}.in; [ -f "$in" ] || in=/dev/null
    [ -f "${f%.seto}.args" ] && mapfile -t pargs <"${f%.seto}.args"
    # shellcheck disable=SC2086
    if ./target/debug/setoc "$f" $flags -o "$d/t" 2>"$d/err" && net_run "$f" env SETO_DEBUG_LEAKS=1 timeout 60 "$d/t" "${pargs[@]}" <"$in" >"$d/out" 2>>"$d/err" \
        && diff -u "${f%.seto}.out" "$d/out" >"$d/diff" && [ ! -s "$d/err" ]; then
        say "ok    $f"
    else say "FAIL  $f"; [ -f "$d/diff" ] && say "$(cat "$d/diff")"; say "$(cat "$d/err")"; bad; fi
}
t_cfail() {
    local f=$1 want
    want=$(head -1 "$f" | sed -n 's/^# expect: //p')
    if ./target/debug/setoc "$f" -o "$d/t" 2>"$d/err"; then say "FAIL  $f (compiled)"; bad
    elif grep -qF -- "$want" "$d/err"; then say "ok    $f"
    else say "FAIL  $f: wanted '$want', got: $(cat "$d/err")"; bad; fi
}
# Programs that compile but must stop at run time with the expected message and a non-zero exit.
t_rfail() {
    local f=$1 want in pargs=()
    want=$(head -1 "$f" | sed -n 's/^# expect: //p')
    in=${f%.seto}.in; [ -f "$in" ] || in=/dev/null
    [ -f "${f%.seto}.args" ] && mapfile -t pargs <"${f%.seto}.args"
    if ! ./target/debug/setoc "$f" -o "$d/t" 2>"$d/err"; then say "FAIL  $f (did not compile)"; bad
    elif timeout 60 "$d/t" "${pargs[@]}" <"$in" >/dev/null 2>"$d/err"; then say "FAIL  $f (ran successfully)"; bad
    elif grep -qF -- "$want" "$d/err"; then say "ok    $f"
    else say "FAIL  $f: wanted '$want', got: $(cat "$d/err")"; bad; fi
}
# Multi-file programs: tests/modules/<case>/main.seto, with expected.out (its output) or
# expected.err (a message the compiler must print).
# A case may hold a `flags` file with extra setoc arguments (e.g. --package dep=../dep); the compiler
# then runs inside the case directory so the paths are relative to it.
modcc() { # modcc <case dir> <setoc args...>
    local cd=$1; shift
    if [ -f "$cd/flags" ]; then (cd "$cd" && "$root/target/debug/setoc" main.seto $(cat flags) "$@")
    else "$root/target/debug/setoc" "$cd/main.seto" "$@"; fi
}
t_module() {
    local c=$1 want
    if [ -f "$c/expected.out" ]; then
        if modcc "$c" -o "$d/t" 2>"$d/err" && SETO_DEBUG_LEAKS=1 "$d/t" </dev/null >"$d/out" 2>>"$d/err" \
            && diff -u "$c/expected.out" "$d/out" >"$d/diff" && [ ! -s "$d/err" ]; then say "ok    $c"
        else say "FAIL  $c"; [ -f "$d/diff" ] && say "$(cat "$d/diff")"; say "$(cat "$d/err")"; bad; fi
    else
        want=$(cat "$c/expected.err")
        if modcc "$c" -o "$d/t" 2>"$d/err"; then say "FAIL  $c (compiled)"; bad
        elif grep -qF -- "$want" "$d/err"; then say "ok    $c"
        else say "FAIL  $c: wanted '$want', got: $(cat "$d/err")"; bad; fi
    fi
}
# Runtime-mode programs (the low-level layer of docs/RUNTIME.md), linked without libc: tests/runtime/*.seto.
# A program whose first line is "# expect: message" must stop with that message; the others must print
# their .out file. Each runs twice: normally and in debug mode (SETO_DEBUG_LEAKS=1: the allocator poisons
# freed memory and counts blocks). They get the arguments `one two`, SETO_TEST_VAR=from_env and an empty stdin.
runrt() { # runrt <debug: 1 or empty> <program>   (rtname: the test's file, rtin: its stdin)
    if [ -n "$1" ]; then net_run "$rtname" env SETO_DEBUG_LEAKS=1 SETO_TEST_VAR=from_env timeout 60 "$2" one two <"$rtin"
    else net_run "$rtname" env -u SETO_DEBUG_LEAKS SETO_TEST_VAR=from_env timeout 60 "$2" one two <"$rtin"; fi
}
t_runtime() {
    local f=$1 want dbg mode
    if net_skipped "$f"; then say "skip  $f"; return; fi
    want=$(head -1 "$f" | sed -n 's/^# expect: //p')
    rtname=$f
    rtin=${f%.seto}.in; [ -f "$rtin" ] || rtin=/dev/null
    if ! ./target/debug/setoc "$f" --runtime --no-libc -o "$d/t" 2>"$d/err"; then say "FAIL  $f (did not compile)"; say "$(cat "$d/err")"; bad; return; fi
    for dbg in "" 1; do
        mode=${dbg:+ (debug mode)}
        if [ -n "$want" ]; then
            if runrt "$dbg" "$d/t" >/dev/null 2>"$d/err"; then say "FAIL  $f$mode (ran successfully)"; bad
            elif grep -qF -- "$want" "$d/err"; then say "ok    $f$mode"
            else say "FAIL  $f$mode: wanted '$want', got: $(cat "$d/err")"; bad; fi
        elif runrt "$dbg" "$d/t" >"$d/out" 2>"$d/err" && diff -u "${f%.seto}.out" "$d/out" >"$d/diff" && [ ! -s "$d/err" ]; then say "ok    $f$mode"
        else say "FAIL  $f$mode"; [ -f "$d/diff" ] && say "$(cat "$d/diff")"; say "$(cat "$d/err")"; bad; fi
    done
}

for f in tests/run-pass/*.seto;    do job t_pass "$f"; done
for f in tests/compile-fail/*.seto; do job t_cfail "$f"; done
for f in tests/run-fail/*.seto;    do job t_rfail "$f"; done
for c in tests/modules/*/; do
    [ -f "$c/expected.out" ] || [ -f "$c/expected.err" ] || continue
    job t_module "${c%/}"
done
for f in tests/runtime/*.seto;     do job t_runtime "$f"; done
wait "${PIDS[@]}"

# the results, in the order the jobs were started
fail=0
for ((k = 1; k <= JOBN; k++)); do
    cat "$tmp/res/$k.out"
    [ -f "$tmp/res/$k.fail" ] && fail=1
done
exit $fail
