# tools

| Folder | What |
|---|---|
| `seto/` | the `seto` command: package manager and single-file driver (Rust) |
| `fuzz/` | random-program fuzzers: `fuzz_opt.py` (optimizer on and off must agree), `fuzz_ir.py` (IR back end on and off), `gen_fuzz.py` (ownership and moves) |
| `testgen/` | generators of the committed programs in `tests/`; the expected output comes from an independent oracle (Rust, C, or Python), so rerun them only to regenerate |
| `tables/` | generators of the runtime's constant tables (`runtime/core/math_tables.seto`, `strtod_table.seto`, the `strerror` text) and `check_math_literals.py`, which re-derives the literals used in `math.seto` |
| `accuracy/` | long-running comparisons: libm against exact values and glibc, float printing and parsing against the C library |
