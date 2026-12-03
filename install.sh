#!/usr/bin/env bash
# Build Seto and install the `seto` command (with the compiler next to it).
#
#   ./install.sh                 installs into ~/.local/bin
#   PREFIX=/usr/local ./install.sh   installs into /usr/local/bin (needs write access)
#   ./install.sh --no-editor     skip the VS Code extension
#
# If VS Code (or VSCodium, or Cursor) is installed, the Seto extension is installed into it too.
#
# Afterwards: `seto hello.seto` compiles and runs a file, `seto new app` starts a project.
set -eu
cd "$(dirname "$0")"
need() { command -v "$1" >/dev/null 2>&1 || { echo "install: '$1' not found. $2" >&2; exit 1; }; }
need cargo "Install Rust from https://rustup.rs"
need as    "Install binutils (Debian/Ubuntu: sudo apt install binutils)"
need ld    "Install binutils (Debian/Ubuntu: sudo apt install binutils)"

echo "building..."
cargo build --release -q

bin="${PREFIX:-$HOME/.local}/bin"
mkdir -p "$bin"
# Copies, not links: the compiler carries its runtime inside, so the repository can be moved or deleted.
# `seto` looks for `setoc` in its own folder, so the two always go together.
install -m 755 target/release/setoc target/release/seto "$bin/"
echo "installed seto and setoc to $bin"

# The editor extension: highlighting, snippets, error squiggles and a Run button.
if [ "${1:-}" != "--no-editor" ]; then
  vsix="$(mktemp -d)/seto.vsix"
  if python3 editors/vscode/build-vsix.py "$vsix" >/dev/null 2>&1; then :; else vsix="editors/vscode/seto-0.1.0.vsix"; fi
  done_editor=""
  for ed in code codium cursor; do
    if command -v "$ed" >/dev/null 2>&1; then
      if "$ed" --install-extension "$vsix" --force >/dev/null 2>&1; then
        echo "installed the Seto extension into $ed (reload its window)"; done_editor=1
      else
        echo "note: could not install the extension into $ed; install it with: $ed --install-extension $vsix"
      fi
    fi
  done
  [ -n "$done_editor" ] || echo "no VS Code found; the extension is at editors/vscode/seto-0.1.0.vsix (code --install-extension <file>)"
fi

case ":$PATH:" in
  *":$bin:"*) ;;
  *) echo "note: $bin is not on your PATH. Add this to ~/.bashrc:  export PATH=\"$bin:\$PATH\"" ;;
esac
echo "try:  seto $(pwd)/examples/first.seto"
