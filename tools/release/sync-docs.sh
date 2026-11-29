#!/usr/bin/env bash
# Copy the documentation (site/, the Next.js app, book/ and the docs/ pages it includes) into a separate docs repository, commit it,
# and optionally push. The source of truth stays in this repository.
#   tools/release/sync-docs.sh <docs-repo-dir> [--push]
set -eu
src="$(cd "$(dirname "$0")/../.." && pwd)"
dest="${1:?usage: sync-docs.sh <docs-repo-dir> [--push]}"
mkdir -p "$dest"
cd "$dest"
[ -d .git ] || git init -q -b main

rm -rf book docs site
mkdir -p docs site
cp -r "$src/book" book
(cd "$src/site" && tar --exclude=node_modules --exclude=.next --exclude=out --exclude='*.tsbuildinfo' --exclude=next-env.d.ts -cf - .) | tar -xf - -C site
cp "$src"/docs/*.md docs/
cp "$src/LICENSE" LICENSE
cp "$src/tools/release/docs-repo/.gitlab-ci.yml" "$src/tools/release/docs-repo/README.md" "$src/tools/release/docs-repo/.gitignore" .

git add -A
if git diff --cached --quiet; then echo "docs repository already up to date"; exit 0; fi
git commit -q -m "Sync the documentation from seto-lang $(git -C "$src" rev-parse --short HEAD)"
echo "committed"
[ "${2:-}" = "--push" ] && git push origin main
exit 0
