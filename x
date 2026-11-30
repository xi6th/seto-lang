#!/usr/bin/env bash
# One entry point for the common tasks, in the spirit of rustc's ./x.
set -u
cd "$(dirname "$0")"
cmd=${1:-help}; shift || true
case "$cmd" in
    build)  cargo build --release "$@" ;;
    test)   tests/run.sh "$@" ;;
    modes)  tests/run_modes.sh ;;
    install) ./install.sh "$@" ;;
    docs)   tests/check_docs.sh ;;
    book)   mdbook build book && echo "open target/book/index.html" ;;
    pkg)    tests/pkg/run.sh ;;
    cache)  tests/cold_cache.sh "$@" ;;
    par)    tests/run_par.sh ;;
    stress) tests/stress_conc.sh "$@" ;;
    bench)  bench/run.sh "$@" ;;
    fuzz)   cargo build -q && python3 tools/fuzz/fuzz_opt.py "${1:-0}" "${2:-40}" && python3 tools/fuzz/fuzz_ir.py "${1:-0}" "${2:-40}" && python3 tools/fuzz/fuzz_par.py "${1:-0}" "${2:-20}" && python3 tools/fuzz/gen_fuzz.py "${3:-50}" ;;
    unit)   cargo test --workspace "$@" ;;
    lint)   cargo clippy --workspace --all-targets -- -D warnings ;;
    all)    cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && tests/run_modes.sh \
                && tests/run_par.sh && tests/pkg/run.sh && tests/cold_cache.sh && tests/check_docs.sh ;;
    *)      cat <<'USAGE'
usage: ./x <command>
  build   release build of setoc and seto     test   compile and run every test program
  modes   test suite with the optimizer on/off
  docs    compile the examples in the docs    book   build the website with mdBook
  pkg     package manager integration tests   unit   unit tests of the Rust crates   install  install seto and setoc
  bench   benchmarks against C and Python     fuzz   optimizer and ownership fuzzers
  stress  concurrency tests, many repetitions  (./x stress 200)
  cache   many setoc processes on a cold runtime cache  (./x cache 16)
  par     parallel-loop, sort and sum tests at 1, 2, 4, 7 and all threads
  lint    clippy                              all    everything CI runs
USAGE
    ;;
esac
