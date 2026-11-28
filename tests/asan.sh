#!/usr/bin/env bash
# Run every passing test program under AddressSanitizer + UndefinedBehaviorSanitizer.
set -u
cd "$(dirname "$0")/.."
cargo build -q || exit 1
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
as runtime/sys.s -o "$tmp/sys.o" || exit 1
g++ -O1 -g -fsanitize=address,undefined -c runtime/rt.cpp -o "$tmp/rt.o" || exit 1
g++ -O1 -g -pthread -fsanitize=address,undefined -c runtime/conc.cpp -o "$tmp/conc.o" || exit 1
g++ -O1 -g -fsanitize=address,undefined -c runtime/fmt.cpp -o "$tmp/fmt.o" || exit 1
fail=0
for f in tests/run-pass/*.seto; do
    flags=$(head -1 "$f" | sed -n 's/^# flags: //p')
    # shellcheck disable=SC2086
    if ./target/debug/setoc "$f" $flags --emit-asm -o "$tmp/t.s" 2>"$tmp/err" \
        && as "$tmp/t.s" -o "$tmp/t.o" \
        && g++ -fsanitize=address,undefined "$tmp/t.o" "$tmp/sys.o" "$tmp/rt.o" "$tmp/conc.o" "$tmp/fmt.o" -pthread -o "$tmp/t" \
        && SETO_DEBUG_LEAKS=1 "$tmp/t" >/dev/null 2>"$tmp/err" && [ ! -s "$tmp/err" ]; then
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
        && g++ -fsanitize=address,undefined "$tmp/t.o" "$tmp/sys.o" "$tmp/rt.o" "$tmp/conc.o" "$tmp/fmt.o" -pthread -o "$tmp/t" \
        && SETO_DEBUG_LEAKS=1 "$tmp/t" >/dev/null 2>"$tmp/err" && [ ! -s "$tmp/err" ]; then
        :
    else
        echo "FAIL  $d"; head -5 "$tmp/err"; fail=1
    fi
done
[ $fail = 0 ] && echo "asan: all clean"
exit $fail
