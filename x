#!/usr/bin/env bash
# One entry point for the common tasks, in the spirit of rustc's ./x.
set -u
cd "$(dirname "$0")"
cmd=${1:-help}; shift || true
case "$cmd" in
    build)  cargo build --release "$@" ;;
    test)   tests/run.sh "$@" ;;
    modes)  tests/run_modes.sh ;;
    asan)   tests/asan.sh ;;
    docs)   tests/check_docs.sh ;;
    pkg)    tests/pkg/run.sh ;;
    stress) tests/stress_conc.sh "$@" ;;
    bench)  bench/run.sh "$@" ;;
    fuzz)   cargo build -q && python3 tools/fuzz/fuzz_opt.py "${1:-0}" "${2:-40}" && python3 tools/fuzz/fuzz_ir.py "${1:-0}" "${2:-40}" && python3 tools/fuzz/gen_fuzz.py "${3:-50}" ;;
    lint)   cargo clippy --workspace --all-targets -- -D warnings ;;
    all)    cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && tests/run_modes.sh \
                && tests/pkg/run.sh && tests/check_docs.sh && tests/asan.sh ;;
    *)      cat <<'USAGE'
usage: ./x <command>
  build   release build of setoc and seto     test   compile and run every test program
  modes   test suite with the optimizer on/off asan   AddressSanitizer + UBSan run
  docs    compile the examples in the docs    pkg    package manager integration tests
  bench   benchmarks against C and Python     fuzz   optimizer and ownership fuzzers
  stress  concurrency tests, many repetitions  (./x stress 200)
  lint    clippy                              all    everything CI runs
USAGE
    ;;
esac
