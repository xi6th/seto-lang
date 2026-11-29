# Seto documentation

The source of *The Seto Programming Language*, the guide to Seto, a statically typed language that compiles
straight to x86-64 machine code. The published site is https://seto-docs-e56287.gitlab.io/ and is built from this repository with
[mdBook](https://rust-lang.github.io/mdBook/) and GitLab Pages.

```text
book/    the book: book.toml, src/ (chapters ch01-.. ch11-..), theme/
docs/    the reference pages the book includes: install, packages, runtime, compiler
```

Build it locally: `mdbook build book`, then open `target/book/index.html` (or `mdbook serve book`).

This repository is a copy. The documentation is written in the Seto repository
(`book/` and `docs/`) and synced here with `tools/release/sync-docs.sh`, so send changes there.
