#!/bin/sh
# Install a prebuilt Seto: no Rust, no cargo. Needs `as` and `ld` (GNU binutils) to compile programs.
#
#   curl -fsSL https://github.com/xi6th/seto-lang/releases/latest/download/get.sh | sh
#
# Options (environment):  PREFIX=/usr/local   install into $PREFIX/bin (default ~/.local/bin)
#                         SETO_VERSION=v0.1.0 a specific release instead of the latest
#                         NO_EDITOR=1          skip the VS Code extension
set -eu
repo="xi6th/seto-lang"
asset="seto-x86_64-linux.tar.gz"
if [ -n "${SETO_VERSION:-}" ]; then base="https://github.com/$repo/releases/download/$SETO_VERSION"
else base="https://github.com/$repo/releases/latest/download"; fi
base="${SETO_BASE_URL:-$base}"

[ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || { echo "get.sh: prebuilt Seto is for x86-64 Linux only" >&2; exit 1; }
for t in as ld; do command -v $t >/dev/null 2>&1 || echo "note: '$t' not found; install binutils (Debian/Ubuntu: sudo apt install binutils)" >&2; done

tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
echo "downloading $asset..."
curl -fsSL "$base/$asset" -o "$tmp/$asset"
curl -fsSL "$base/$asset.sha256" -o "$tmp/$asset.sha256"
(cd "$tmp" && sha256sum -c "$asset.sha256" >/dev/null) || { echo "get.sh: checksum mismatch, nothing installed" >&2; exit 1; }
tar -xzf "$tmp/$asset" -C "$tmp"

bin="${PREFIX:-$HOME/.local}/bin"
mkdir -p "$bin"
install -m 755 "$tmp/seto/bin/seto" "$tmp/seto/bin/setoc" "$bin/"
echo "installed seto $(cat "$tmp/seto/VERSION") to $bin"

if [ -z "${NO_EDITOR:-}" ]; then
  for ed in code codium cursor; do
    if command -v "$ed" >/dev/null 2>&1 && "$ed" --install-extension "$tmp/seto/seto.vsix" --force >/dev/null 2>&1; then
      echo "installed the Seto extension into $ed (reload its window)"
    fi
  done
fi
case ":$PATH:" in *":$bin:"*) ;; *) echo "note: $bin is not on your PATH. Add to ~/.bashrc:  export PATH=\"$bin:\$PATH\"" ;; esac
echo "try:  echo 'print(\"hello\")' > hello.seto && seto hello.seto"
