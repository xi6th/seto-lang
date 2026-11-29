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
| fib | `fib(38)`, recursion | 0.070 | 0.069 | 0.064 | 0.096 | 4.739 |
| sieve | primes below 10M in a list | 0.180 | 0.179 | 0.123 | 0.123 | 3.079 |
| collatz | longest chain below 300k | 0.063 | 0.072 | 0.049 | 0.028 | 4.464 |
| mandelbrot | 600x600 grid, 200 iterations, `f64` | 0.062 | 0.063 | 0.062 | 0.058 | 6.456 |
| matmul | 250x250 integer matrix product | 0.064 | 0.058 | 0.011 | 0.010 | 2.612 |

Seconds, i7-10750H pinned to one core. Seto is level with C++ on `fib` and `mandelbrot`, 1.3 to 1.5x slower on
`sieve` and `collatz`, and 5.7x slower on `matmul`, where `g++` unrolls and vectorizes the inner loop and Seto
checks every list index. Python is 25 to 230 times slower than C++ on all five.
