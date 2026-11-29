#!/usr/bin/env bash
# Build the release tarball: static (musl) seto and setoc, the VS Code extension, README and LICENSE.
#   tools/release/package.sh [outdir]      writes outdir/seto-x86_64-linux.tar.gz and .sha256 (default: dist/)
set -eu
cd "$(dirname "$0")/../.."
out="${1:-dist}"
target=x86_64-unknown-linux-musl
rustup target add "$target" >/dev/null 2>&1 || true
cargo build --release --locked --target "$target" -q
bin="target/$target/release"

stage="$(mktemp -d)/seto"
mkdir -p "$stage/bin"
cp "$bin/seto" "$bin/setoc" "$stage/bin/"
strip "$stage/bin/seto" "$stage/bin/setoc" 2>/dev/null || true
python3 editors/vscode/build-vsix.py "$stage/seto.vsix" >/dev/null
cp README.md LICENSE "$stage/"
version="$("$stage/bin/seto" --version | awk '{print $2}')"
echo "$version" > "$stage/VERSION"

mkdir -p "$out"
name=seto-x86_64-linux
tar -C "$(dirname "$stage")" -czf "$out/$name.tar.gz" seto
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "built $out/$name.tar.gz (seto $version)"
