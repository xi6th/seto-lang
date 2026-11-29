# Seto documentation

The source of *The Seto Programming Language*, the guide to Seto, a statically typed language that compiles
straight to x86-64 machine code. The published site is https://seto-docs-e56287.gitlab.io/ and is built from this repository as a
[Next.js](https://nextjs.org/) static site on GitLab Pages.

```text
site/    the Next.js application that renders the book
book/    the book's Markdown: src/ (chapters ch01-.. ch11-..), SUMMARY.md; book.toml and theme/ are for mdBook
docs/    the reference pages the book includes: install, packages, runtime, compiler
```

Build it locally: `cd site && npm install && npm run build` (the site is written to `site/out`), or
`npm run dev` while editing. `mdbook build book` still works as a plain alternative.

This repository is a copy. The documentation is written in the Seto repository
(`book/` and `docs/`) and synced here with `tools/release/sync-docs.sh`, so send changes there.
