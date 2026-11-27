#!/usr/bin/env bash
# Run the whole test-suite twice: with the peephole optimizer on (the default) and off (SETOC_OPT=0).
# Both must pass, which shows the optimizer changes nothing observable.
set -u
cd "$(dirname "$0")/.."
fail=0
for mode in 1 0; do
    echo "== optimizer $([ $mode = 1 ] && echo on || echo off)"
    SETOC_OPT=$mode tests/run.sh | grep -E "^FAIL|^---|^[+-][^+-]" ; [ ${PIPESTATUS[0]} = 0 ] || fail=1
done
[ $fail = 0 ] && echo "both modes pass"
exit $fail
