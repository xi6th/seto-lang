#!/usr/bin/env bash
# How much faster the parallel seto is: the same work with -j1 and with -j<cores>, on a package with
#   * 30 dependencies from a registry (cold download cache): `seto fetch`
#   * 40 test programs: `seto test`
#   * a library and a program: `seto build`
# Uses the release build of seto and setoc. Prints the best of RUNS runs of each, in milliseconds.
#   tests/pkg/bench_parallel.sh [runs]     (default 5)
set -u
cd "$(dirname "$0")/../.."
cargo build --release -q || exit 1
S=$PWD/target/release/seto
export SETOC=$PWD/target/release/setoc
RUNS=${1:-5}
JOBS=$(nproc)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
export SETO_HOME=$tmp/home
unset SETO_REGISTRY
REG=$tmp/reg; mkdir -p "$REG"
cd "$tmp"

now() { date +%s%N; }
# best <runs> <command...>: the fastest of several runs, in ms
best() {
    local n=$1; shift
    local b=999999999 i t0 t1 ms
    for i in $(seq 1 "$n"); do
        t0=$(now); "$@" >/dev/null 2>&1; t1=$(now)
        ms=$(( (t1 - t0) / 1000000 ))
        [ "$ms" -lt "$b" ] && b=$ms
    done
    echo "$b"
}
mkpkg() { mkdir -p "$1/src"; printf '[package]\nname = "%s"\nversion = "1.0.0"\n' "$2" > "$1/seto.toml"; printf 'def %s_value() -> i64:\n    return 1\n' "$2" > "$1/src/lib.seto"; }

# 30 registry packages, each with a few hundred KB of data to verify and unpack
deps=""
for i in $(seq -w 1 30); do
    mkpkg pk/dep$i dep$i
    head -c 250000 /dev/urandom | od -An -tx1 > pk/dep$i/src/data.txt
    (cd pk/dep$i && SETO_REGISTRY=$REG "$S" publish >/dev/null 2>&1) || exit 1
    deps="${deps}dep$i = \"1.0\"\n"
done
mkdir -p app/src app/tests
printf '[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\n%b' "$deps" > app/seto.toml
printf 'def twice(n: i64) -> i64:\n    return n * 2\n' > app/src/lib.seto
printf 'from app import twice\nprint(twice(21))\n' > app/src/main.seto
for i in $(seq -w 1 40); do
    printf 'from app import twice\ntotal = 0\nfor i in range(200000):\n    total += twice(i) %% 7\nif total < 0:\n    exit(1)\n' > app/tests/t$i.seto
done
export SETO_REGISTRY=$REG
(cd app && "$S" fetch -j1 >/dev/null 2>&1) || exit 1   # resolves and writes seto.lock

cold() { # cold <jobs>: time of one cold fetch (the cache is removed outside the timing)
    local b=999999999 i t0 t1 ms
    for i in $(seq 1 "$RUNS"); do
        rm -rf "$SETO_HOME/pkg"
        t0=$(now); (cd app && "$S" fetch -j"$1" --locked) >/dev/null 2>&1; t1=$(now)
        ms=$(( (t1 - t0) / 1000000 )); [ "$ms" -lt "$b" ] && b=$ms
    done
    echo "$b"
}
f1=$(cold 1); fn=$(cold "$JOBS")
(cd app && "$S" fetch -j"$JOBS" --locked >/dev/null 2>&1)   # warm for the next two
t1=$(best "$RUNS" sh -c "cd app && '$S' test -j1")
tn=$(best "$RUNS" sh -c "cd app && '$S' test -j$JOBS")
b1=$(best "$RUNS" sh -c "cd app && '$S' build -j1")
bn=$(best "$RUNS" sh -c "cd app && '$S' build -j$JOBS")

row() { awk -v n="$1" -v a="$2" -v b="$3" 'BEGIN { printf "%-34s %8d %10d %8.2fx\n", n, a, b, a / b }'; }
echo "milliseconds, best of $RUNS; -j1 against -j$JOBS"
printf '%-34s %8s %10s %9s\n' "" "-j1" "-j$JOBS" "speedup"
row "fetch 30 registry packages (cold)" "$f1" "$fn"
row "test 40 programs" "$t1" "$tn"
row "build (library + program)" "$b1" "$bn"
