#!/bin/bash
# Checks every shell script in here with shellcheck, and what install.sh does before it changes anything.
set -euo pipefail
cd "$(dirname "$0")/.."

mapfile -t scripts < <(grep -rlE '^#!/bin/(ba)?sh' install.sh os image test)
shellcheck -x -S warning "${scripts[@]}"
echo "ok      ${#scripts[@]} scripts pass shellcheck"

exits() { # <code> <what> <arguments...>
  local want="$1" what="$2" got=0
  shift 2
  out="$(sh install.sh "$@" 2>/dev/null < /dev/null)" || got=$?
  [ "$got" = "$want" ] || { echo "FAILED  $what: exit code $got instead of $want: $out"; exit 1; }
  echo "ok      $what"
}
exits 2 "unknown options are refused" --nope
exits 2 "a missing value is refused" --name
exits 2 "names can't be paths" --here --name ../x
exits 2 "a host can't be an option of ssh" --host -oProxyCommand=true
exits 2 "sizes are numbers" --cpus many
exits 3 "it does nothing without --yes when there's nobody to ask" --here
exits 0 "--dry-run only says what it would do" --here --dry-run --json
jq -e '.dryRun' <<< "$out" >/dev/null
exits 2 "errors come as JSON, too" --json --nope
jq -e '.ok == false and (.error | contains("--nope"))' <<< "$out" >/dev/null
