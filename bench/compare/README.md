# Four-language benchmark

The same five programs in Seto, C++, Rust and Python. `run.py` compiles them, checks that every language prints
the same answer, and times each (best of N runs, pinned to one CPU).

```sh
cargo build --release          # or ./x build
python3 bench/compare/run.py -n 5
```

Needs `g++`, `rustc` and `python3`. Seto is timed twice: the default build (integer overflow stops the program)
and `--release` (wraps). C++ is `g++ -O2`, Rust is `rustc -O`, Python is CPython 3.13.

| workload | what it does | Seto | Seto `--release` | C++ | Rust | Python |
|---|---|---:|---:|---:|---:|---:|
| fib | `fib(38)`, recursion | 0.070 | 0.072 | 0.066 | 0.098 | 4.763 |
| sieve | primes below 10M in a list | 0.138 | 0.132 | 0.138 | 0.140 | 3.184 |
| collatz | longest chain below 300k | 0.051 | 0.060 | 0.048 | 0.027 | 4.418 |
| mandelbrot | 600x600 grid, 200 iterations, `f64` | 0.060 | 0.059 | 0.062 | 0.058 | 5.829 |
| matmul | 250x250 integer matrix product | 0.016 | 0.015 | 0.011 | 0.010 | 2.717 |

CPU seconds, i7-10750H pinned to one core, best of 11. Seto is ahead of C++ on `mandelbrot`, level on `sieve`, within 6% on
`fib` and `collatz`, and 1.5x slower on `matmul`, where the inner loop does two overflow checks per element that C++ does not.
Seto's default build checks integer overflow and list indexes. Python is 20 to 250 times slower than C++.