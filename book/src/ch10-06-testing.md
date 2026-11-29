# Testing

A small test is most helpful when the expected result is easy to tell by inspection. Run it
once with a deliberately wrong expectation, then restore the correct value. This shows you
what the failure looks like while the example is still small.

## Write a test program

Save the example as `tests/arithmetic.seto` inside a package.

```seto
assert_eq(6 * 7, 42)
```

Run `seto test` from the package root. Each file directly under `tests/` runs as
a program. A failing assertion causes that test to exit unsuccessfully.

## Test the library through imports

Import your package in a test to exercise the same entry point callers use. Pick a
normal input and an edge case for each behavior. Use `seto test arithmetic` to focus on
matching tests while debugging. Dependencies needed only by tests belong in
`[dev-dependencies]`.
