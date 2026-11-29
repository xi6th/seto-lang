#!/usr/bin/env bash
# Many setoc processes starting at once on a cold runtime cache (the setoc-rt-<hash> directory in the temp dir):
# every one must compile and run its program, the cache must end up with exactly one complete set of objects,
# and no half-written file may be left behind. This is what happens when `seto build`, `seto test` or a parallel
# test run starts several compiles on a machine that has never run setoc.
#   tests/cold_cache.sh [processes]     (default 8)
set -u
cd "$(dirname "$0")/.."
cargo build -q || exit 1
SETOC=$PWD/target/debug/setoc
N=${1:-8}
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
export TMPDIR=$tmp/tmp
mkdir -p "$TMPDIR"
printf 'print("cold cache ok")\n' > "$tmp/p.seto"
fail=0

round() { # round <label> [env assignments...]: start N compiles at once
    local label=$1; shift
    local i bad=0
    for i in $(seq 1 "$N"); do
        ( env "$@" "$SETOC" "$tmp/p.seto" -o "$tmp/$label$i" 2>"$tmp/$label$i.err" ) &
    done
    wait
    for i in $(seq 1 "$N"); do
        if [ -x "$tmp/$label$i" ] && [ "$("$tmp/$label$i")" = "cold cache ok" ]; then :; else
            echo "FAIL  $label: process $i did not produce a working program"; cat "$tmp/$label$i.err"; bad=1
        fi
    done
    if [ $bad = 0 ]; then echo "ok    $label: $N concurrent compiles"; else fail=1; fi
}

round cold X=1
dirs=("$TMPDIR"/setoc-rt-*)
if [ ${#dirs[@]} = 1 ] && [ -d "${dirs[0]}" ]; then echo "ok    one cache directory"; else echo "FAIL  expected one cache directory, found: ${dirs[*]}"; fail=1; fi
for o in rtseto start thread; do
    [ -s "${dirs[0]}/$o.o" ] || { echo "FAIL  the cache lacks $o.o"; fail=1; }
done
if ls "${dirs[0]}" | grep -q '^part\.'; then echo "FAIL  half-written files left in the cache: $(ls "${dirs[0]}")"; fail=1; else echo "ok    no half-written files left"; fi
sums=$(cd "${dirs[0]}" && sha256sum ./*.o)
round warm X=1
if [ "$sums" = "$(cd "${dirs[0]}" && sha256sum ./*.o)" ]; then echo "ok    the cached objects did not change"; else echo "FAIL  the cached objects changed"; fail=1; fi

# a second configuration has its own cache directory, again from cold
round cold_noopt SETOC_OPT=0
if [ "$(ls -d "$TMPDIR"/setoc-rt-* | wc -l)" = 2 ]; then echo "ok    each configuration has its own cache"; else echo "FAIL  expected two cache directories: $(ls "$TMPDIR")"; fail=1; fi
exit $fail
