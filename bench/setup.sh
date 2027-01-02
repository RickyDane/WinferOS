#!/bin/bash
# Lays out the benchmark on a machine: setup.sh <checkout of github.com/RickyDane/winfer>
# Makes ~/winferos-bench with these scripts, harness-bench's tasks and the five repositories.
set -e
winfer=$1 here=$(cd "$(dirname "$0")" && pwd) to=${BENCH_TO:-$HOME/winferos-bench}
[ -d "$winfer/plugins-src/harness-bench/suites" ] || { echo "usage: setup.sh <checkout of winfer>" >&2; exit 2; }
mkdir -p "$to/harness"
cp "$here"/*.py "$here"/*.sh "$here"/*.mjs "$here"/*.json "$to/harness/"
cp "$winfer"/plugins/harness-bench/bench/{run.py,harnesses.json} "$to/harness/"
[ -d "$to/suites" ] || cp -R "$winfer/plugins-src/harness-bench/suites" "$to/suites"
[ "$2" = --no-repos ] || bash "$to/harness/prep.sh" "$to/work"
echo "next: python3 $to/harness/osbench.py verify"
