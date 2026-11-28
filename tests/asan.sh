#!/usr/bin/env bash
# Run every passing test program under AddressSanitizer + UndefinedBehaviorSanitizer. The runtime's own
# allocator is swapped for malloc here, so the sanitizer still sees every heap block.
set -u
cd "$(dirname "$0")/.."
cargo build -q || exit 1
# shellcheck source=net/env.sh
source tests/net/env.sh
tmp=$(mktemp -d); trap 'net_stop; rm -rf "$tmp"' EXIT
net_start "$tmp"
export SETO_TEST_VAR=from_env SETO_TEST_VAR2=other SETO_TEST_EMPTY= SETO_TEST_EQ=a=b=c
if [ "$(id -u)" = 0 ]; then export SETO_TEST_ROOT=1; fi
# The Seto part of the runtime, with its allocator replaced by malloc (see tests/asan_alloc.cpp).
./target/debug/setoc --emit-runtime -o "$tmp/rtseto.s" || exit 1
as "$tmp/rtseto.s" -o "$tmp/rtseto.o" || exit 1
objcopy --weaken-symbol=rt_alloc --weaken-symbol=rt_calloc --weaken-symbol=rt_realloc --weaken-symbol=rt_free "$tmp/rtseto.o" || exit 1
as runtime/thread.s -o "$tmp/thread.o" || exit 1
g++ -O1 -g -fsanitize=address,undefined -c tests/asan_alloc.cpp -o "$tmp/asan_alloc.o" || exit 1
g++ -O1 -g -fsanitize=address,undefined -c runtime/rt.cpp -o "$tmp/rt.o" || exit 1
g++ -O1 -g -pthread -fsanitize=address,undefined -c runtime/conc.cpp -o "$tmp/conc.o" || exit 1
g++ -O1 -g -fsanitize=address,undefined -c runtime/fmt.cpp -o "$tmp/fmt.o" || exit 1
fail=0
for f in tests/run-pass/*.seto; do
    if net_skipped "$f"; then continue; fi
    flags=$(head -1 "$f" | sed -n 's/^# flags: //p')
    in=${f%.seto}.in; [ -f "$in" ] || in=/dev/null
    pargs=(); [ -f "${f%.seto}.args" ] && mapfile -t pargs <"${f%.seto}.args"
    # shellcheck disable=SC2086
    if ./target/debug/setoc "$f" $flags --emit-asm -o "$tmp/t.s" 2>"$tmp/err" \
        && as "$tmp/t.s" -o "$tmp/t.o" \
        && g++ -fsanitize=address,undefined "$tmp/t.o" "$tmp/rtseto.o" "$tmp/thread.o" "$tmp/asan_alloc.o" "$tmp/rt.o" "$tmp/conc.o" "$tmp/fmt.o" -pthread -o "$tmp/t" \
        && net_run "$f" env SETO_DEBUG_LEAKS=1 "$tmp/t" "${pargs[@]}" <"$in" >/dev/null 2>"$tmp/err" && [ ! -s "$tmp/err" ]; then
        :
    else
        echo "FAIL  $f"; head -5 "$tmp/err"; fail=1
    fi
done
root=$PWD
export SETO_PATH="$PWD/tests/modules/_lib"
for d in tests/modules/*/; do
    [ -f "$d/expected.out" ] || continue
    if { if [ -f "$d/flags" ]; then (cd "$d" && "$root/target/debug/setoc" main.seto $(cat flags) --emit-asm -o "$tmp/t.s"); \
         else ./target/debug/setoc "$d/main.seto" --emit-asm -o "$tmp/t.s"; fi; } 2>"$tmp/err" \
        && as "$tmp/t.s" -o "$tmp/t.o" \
        && g++ -fsanitize=address,undefined "$tmp/t.o" "$tmp/rtseto.o" "$tmp/thread.o" "$tmp/asan_alloc.o" "$tmp/rt.o" "$tmp/conc.o" "$tmp/fmt.o" -pthread -o "$tmp/t" \
        && SETO_DEBUG_LEAKS=1 "$tmp/t" </dev/null >/dev/null 2>"$tmp/err" && [ ! -s "$tmp/err" ]; then
        :
    else
        echo "FAIL  $d"; head -5 "$tmp/err"; fail=1
    fi
done
[ $fail = 0 ] && echo "asan: all clean"
exit $fail
