# Build Options

Choose an input near an integer limit before comparing the build modes. A small input may give
identical answers in both. The boundary input makes the change in overflow behavior visible.

## Pick an overflow policy

A default build checks integer overflow. `seto build --release` makes integer arithmetic
wrap and writes package executables under `target/release/`. Test boundary inputs in the mode
you will ship when code depends on overflow behavior.

## Isolate compiler transformations

Use `setoc --no-opt hello.seto -o hello` when investigating optimizer behavior.
Optimizer selection and overflow checking are separate compiler options.
Use `setoc --emit-asm hello.seto` when you want to inspect the assembly, and see
[Reading Assembly](ch11-06-reading-assembly.md) for a walkthrough.
