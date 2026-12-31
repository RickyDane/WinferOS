#!/bin/bash
# run.sh <agent-tools> [seed]: compares the tools with GNU's on random calls with all of their options: output,
# errors, exit code and what became of the files. Needs Debian 13 with GNU's tools in /usr/bin, and Python.
#
#   CASES=5000   calls per tool
#   GNU=/usr/bin/   where GNU's are
#   SORT_TEST_BUDGET=bytes   for the tests only: sort's budget in bytes, used as it is, below the 16 MiB minimum that -S gets;
#                            sort-spill.sh sets it, and compare.py sets it for some of sort's calls, so that small inputs spill
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
seed="${2:-1}"
gnu="${GNU:-/usr/bin/}"
"${gnu}grep" --version | head -n 1 | grep -q '^grep (GNU grep)' || { echo "GNU's tools aren't in ${gnu} here" >&2; exit 2; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp "$1" "$work/agent-tools"
for t in cat head tail wc cut nl uniq sort grep egrep fgrep sed ls dir vdir find; do ln -s agent-tools "$work/$t"; done
failed=0
TOOLS="$work/" python3 "$here/compare.py" all "$seed" "${CASES:-5000}" || failed=1
TOOLS="$work/" python3 "$here/looks.py" "$seed" || failed=1
"$here/perl.sh" "$work" || failed=1
"$here/sort-spill.sh" "$work/agent-tools" || failed=1
[ "$failed" = 0 ] && echo "ok" || { echo "FAILED"; exit 1; }
