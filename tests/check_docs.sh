#!/usr/bin/env bash
# Compile and run every ```seto block in the docs, so the examples cannot go stale.
set -u
cd "$(dirname "$0")/.."
cargo build -q || exit 1
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fail=0; n=0
for doc in README.md docs/*.md book/src/*.md; do
    [ -f "$doc" ] || continue
    awk -v dir="$tmp" -v base="$(basename "$doc" .md)" '
        /^```seto/ { inblock = 1; n++; file = sprintf("%s/%s_%02d.seto", dir, base, n); next }
        /^```/ { inblock = 0; next }
        inblock { print > file }
    ' "$doc"
done
for f in "$tmp"/*.seto; do
    [ -f "$f" ] || continue
    n=$((n + 1))
    if ./target/debug/setoc "$f" -o "$tmp/prog" 2>"$tmp/err" && SETO_DEBUG_LEAKS=1 "$tmp/prog" </dev/null >/dev/null 2>>"$tmp/err" && [ ! -s "$tmp/err" ]; then
        echo "ok    $(basename "$f")"
    else
        echo "FAIL  $(basename "$f")"; cat "$tmp/err"; fail=1
    fi
done
exit $fail
