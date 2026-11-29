#!/usr/bin/env bash
# Time each benchmark: Seto (checked and --release) against C -O2 (plain and overflow-checked).
# Pinned to one core, variants interleaved, minimum of BENCH_N runs (default 15); see bench/harness.py.
# Usage: bench/run.sh [-n RUNS] [-c CPU] [--only a,b] [--python] [setoc flags, e.g. --no-opt]
# `bench/run.sh --python` also times Python (a smaller input, one run, for rough context only).
set -u
cd "$(dirname "$0")/.."
cargo build --release -q || exit 1
exec python3 bench/harness.py "$@"
