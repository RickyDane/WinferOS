#!/bin/bash
# Checks every shell script in here with shellcheck, and what install.sh does before it changes anything.
set -euo pipefail
cd "$(dirname "$0")/.."

mapfile -t scripts < <(grep -rlE '^#!/bin/(ba)?sh' install.sh os image test tools/build.sh tools/test)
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

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
ssh-keygen -q -t ed25519 -N "" -f "$work/key"
exits 2 "a private key is refused right here" --here --yes --ssh-key "$work/key"
exits 2 "unknown agents are refused before anything changes" --here --yes --agents gemini
exits 2 "so is root as the agents' user" --here --yes --user root
exits 0 "--dry-run also holds for pairing" --here --pair-only link --dry-run --json
jq -e '.dryRun' <<< "$out" >/dev/null

# With stand-ins for the programs that would do something.
mkdir "$work/bin"
stub() { printf '#!/bin/sh\n%s\n' "$2" > "$work/bin/$1"; chmod +x "$work/bin/$1"; }
PATH="$work/bin:$PATH"
stub ssh 'echo "Host key verification failed." >&2; exit 255'
exits 1 "an unknown server is named as such" --host root@example.org --yes --json
jq -e '.error | contains("host key")' <<< "$out" >/dev/null
stub ssh 'echo "root@example.org: Permission denied (publickey,password)." >&2; exit 255'
exits 1 "so is one without a key of ours" --host root@example.org --yes --json
jq -e '.error | contains("ssh-copy-id")' <<< "$out" >/dev/null
stub ssh 'case "$*" in *authorized_keys*) exit 255 ;; esac'
stub sleep ''
exits 1 "a lost connection isn't taken for a missing key" --host root@example.org --yes --json
jq -e '.error | contains("lost the SSH connection")' <<< "$out" >/dev/null

# Piped, in a folder that has files like ours.
stub curl 'exit 22'
stub sudo 'touch "$0.used"; exit 1'
mkdir -p "$work/elsewhere/os"
echo 'exit 1' > "$work/elsewhere/os/base.sh"
installer="$PWD/install.sh"
out="$(cd "$work/elsewhere" && sh -s -- --here --yes --json --ssh-key "$work/key.pub" 2>/dev/null < "$installer")" && { echo "FAILED  it installed something"; exit 1; }
jq -e '.ok == false and (.error | contains("download"))' <<< "$out" >/dev/null || { echo "FAILED  a failed download isn't reported: $out"; exit 1; }
[ ! -e "$work/bin/sudo.used" ] || { echo "FAILED  it became root before it had its files"; exit 1; }
echo "ok      a piped installer only uses the release's files, and says so when it can't get them"
