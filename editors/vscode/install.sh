#!/usr/bin/env bash
# Install the extension into VS Code by copying it to the user extensions folder.
set -e
dest="${HOME}/.vscode/extensions/seto-lang.seto-0.1.0"
rm -rf "$dest"; mkdir -p "$dest"
cp -r "$(dirname "$0")"/{package.json,extension.js,icons,language-configuration.json,syntaxes,snippets,README.md} "$dest"
echo "installed to $dest; reload VS Code (Developer: Reload Window)"
