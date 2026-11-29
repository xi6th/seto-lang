#!/usr/bin/env bash
# A stand-in for setoc used by tests/pkg/run.sh: it records its arguments and produces a
# program that prints them, so the package manager can be tested without the real compiler.
#   FAKE_SETOC_LOG        file that receives one line per invocation
#   FAKE_SETOC_FAIL       if the entry file matches this glob, "compilation" fails
#   FAKE_SETOC_RUNFAIL    if the entry file matches this glob, the produced program exits 1
echo "$*" >> "${FAKE_SETOC_LOG:-/dev/null}"
entry=""; out=""; asm=0
while [ $# -gt 0 ]; do
    case "$1" in
        build) ;;
        -o) out=$2; shift ;;
        --emit-asm) asm=1 ;;
        --release|--package) [ "$1" = "--package" ] && shift ;;
        *) [ -z "$entry" ] && entry=$1 ;;
    esac
    shift
done
#   FAKE_SETOC_PEAK       path prefix: every invocation records how many were running at the same moment
#                         (in PREFIX.counts) and sleeps FAKE_SETOC_SLEEP seconds (default 0.3) so they overlap
if [ -n "${FAKE_SETOC_PEAK:-}" ]; then
    : > "$FAKE_SETOC_PEAK.run.$$"
    echo "$(ls "$FAKE_SETOC_PEAK".run.* 2>/dev/null | wc -l)" >> "$FAKE_SETOC_PEAK.counts"
    sleep "${FAKE_SETOC_SLEEP:-0.3}"
    rm -f "$FAKE_SETOC_PEAK.run.$$"
fi
if [ -n "${FAKE_SETOC_FAIL:-}" ] && [[ "$entry" == $FAKE_SETOC_FAIL ]]; then
    echo "fake setoc: error in $entry" >&2
    exit 1
fi
if [ "$asm" = 1 ]; then
    echo "; fake assembly for $entry" > "$out"
else
    code=0
    if [ -n "${FAKE_SETOC_RUNFAIL:-}" ] && [[ "$entry" == $FAKE_SETOC_RUNFAIL ]]; then code=1; fi
    printf '#!/bin/sh\necho "fake program: $*"\nexit %s\n' "$code" > "$out"
    chmod +x "$out"
fi
