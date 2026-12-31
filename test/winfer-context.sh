#!/bin/bash
# Checks the three parts of winfer-context's hook: that they meet in whatever order and whenever they come, give the same
# text, and leave nothing behind, however a part was ended. Speed isn't checked to a number, as CI is noisy: only that no
# part waits for a fixed time, or for an owner that is gone, longer than a generous limit.
# Needs Node, Git, ripgrep, jq and sha256sum.
set -euo pipefail
for tool in node git rg jq sha256sum; do command -v "$tool" >/dev/null || { echo "FAILED  this test needs $tool" >&2; exit 2; }; done
script="$(cd "$(dirname "$0")/.." && pwd)/os/rootfs/usr/local/bin/winfer-context"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export XDG_RUNTIME_DIR="$work/run" HOME="$work/home"
mkdir -p "$HOME" "$work/out"
repo="$work/repo"
mkdir -p "$repo/src"
git -C "$repo" init -q
printf 'export function resolveCallback(a: string) { return a }\n' > "$repo/src/callback.ts"
printf 'import { resolveCallback } from "./callback"\nexport const x = resolveCallback("a")\n' > "$repo/src/app.ts"
git -C "$repo" add -A && git -C "$repo" -c user.name=t -c user.email=t@t commit -qm init

prompt='Rename resolveCallback to resolveHtmlCallback everywhere in the repository'
event() { printf '{"prompt":"%s","cwd":"%s","session_id":"%s"}' "${P:-$prompt}" "$repo" "$1"; } # P: another prompt, if set
part() { event "$1" | "$script" --hook "$2" > "$work/out/$1.$2"; } # <session> <part>: the output goes to out/
text() { jq -r '.hookSpecificOutput.additionalContext // ""' "$work/out/$1"; } # <session>.<part>
left() { find "$XDG_RUNTIME_DIR/winfer-context" -mindepth 1 2>/dev/null | grep -vE '/[0-9a-f]{16}\.json$' || true; } # what's left, not the sessions
turn() { # <session> <prompt>: the first folder of a prompt, as the script names it
  local key
  key="$(printf '%s' "$1" | sha256sum | cut -c1-16)"
  printf '%s/winfer-context/%s.%s.1' "$XDG_RUNTIME_DIR" "$key" "$(printf '["%s","%s"]' "$2" "$repo" | sha256sum | cut -c1-16)"
}
fail() { echo "FAILED  $1"; exit 1; }
ok() { echo "ok      $1"; }
parts3() { # <session> <what> <part>...: the parts at once, in the order given; none may leave anything in the folder
  local s="$1" what="$2" i; shift 2
  for i in "$@"; do part "$s" "$i" & done
  wait
  [ -z "$(left)" ] || fail "$what: left in the folder: $(left)"
  ok "$what"
}
same() { # <session> <what>: the text of each part is the reference's
  local i
  for i in 1 2 3; do [ "$(text "$1.$i")" = "$(text "ref.$i")" ] || fail "$2: part $i differs from the reference"; done
  ok "$2"
}

# The reference: all three parts of a new session, at once.
parts3 ref "reference" 1 2 3
[ -n "$(text ref.1)" ] || fail "the reference has no text"

parts3 s-order "the parts meet at once, in any order" 3 1 2
same s-order "in any order, the same text"

# Parts seconds apart.
part s-apart 1; sleep 2; part s-apart 2; sleep 2; part s-apart 3
[ -z "$(left)" ] || fail "parts apart left something: $(left)"
same s-apart "parts seconds apart give the same text, and leave nothing"

# Two sessions with the same prompt at once.
for s in s-two-a s-two-b; do for i in 1 2 3; do part "$s" "$i" & done; done; wait
[ -z "$(left)" ] || fail "two sessions left something: $(left)"
same s-two-a "two sessions with the same prompt: the first one's text"
same s-two-b "two sessions with the same prompt: the second one's text"

# No session at all.
parts3 "" "a prompt with no session" 1 2 3
same "" "with no session, the same text"

# Codex: one hook without a part number gives all of the text at once.
event s-codex | "$script" --hook > "$work/out/s-codex"
expected="$(for i in 1 2 3; do if [ -n "$(text ref.$i)" ]; then text ref.$i; fi; done)"
[ "$(text s-codex)" = "$expected" ] || fail "codex's hook doesn't give the text of the three parts"
[ -z "$(left)" ] || fail "codex's hook left something: $(left)"
ok "codex's one hook gives the same text, and leaves nothing"

# A folder whose owner is dead (killed while it gathered): the parts go on at once, with the text.
sleep 0 & dead=$!
wait "$dead"
mkdir -p "$(dirname "$(turn s-dead "$prompt")")"
mkdir "$(turn s-dead "$prompt")" && printf '%s ' "$dead" > "$(turn s-dead "$prompt")/owner"
start=$(date +%s)
parts3 s-dead "a folder of a dead owner is taken over" 1 2 3
[ "$(( $(date +%s) - start ))" -lt 10 ] || fail "a dead owner held the parts for $(( $(date +%s) - start )) s"
same s-dead "a dead owner's folder: the same text"

# A folder without an owner, as a removal that was cut short could leave: nobody waits for one.
mkdir "$(turn s-bare "$prompt")"
start=$(date +%s)
parts3 s-bare "a folder without an owner is taken over" 1 2 3
[ "$(( $(date +%s) - start ))" -lt 10 ] || fail "a folder without an owner held the parts for $(( $(date +%s) - start )) s"
same s-bare "a folder without an owner: the same text"

# A live owner killed while the others wait for it: they don't wait for the full time.
if [ -r /proc/self/stat ]; then
  sleep 600 & owner=$!
  mkdir -p "$(dirname "$(turn s-killed "$prompt")")"
  mkdir "$(turn s-killed "$prompt")" && printf '%s %s' "$owner" "$(cut -d' ' -f22 "/proc/$owner/stat")" > "$(turn s-killed "$prompt")/owner"
  ( part s-killed 2 ) & ( part s-killed 3 ) &
  sleep 1; kill -9 "$owner"; wait "$owner" 2>/dev/null || true
  start=$(date +%s)
  wait
  [ "$(( $(date +%s) - start ))" -lt 12 ] || fail "parts waited for a killed owner"
  # The owner's own part is the one not asked for; the two others have the reference's text.
  [ "$(text s-killed.2)" = "$(text ref.2)" ] && [ "$(text s-killed.3)" = "$(text ref.3)" ] || fail "the parts after a killed owner differ from the reference"
  ok "a killed owner doesn't hold the others, and they give the reference's text"
  # Its folder waits for the session's next prompt, which takes it away with the others'.
  [ -n "$(left)" ] || fail "a folder with a part that never read is gone already"
  P="another prompt in the same session" parts3 s-killed "the session's next prompt takes away the folder of a killed part" 1 2 3
  [ -z "$(left)" ] || fail "left after the next prompt"
fi

# A part that never came (its hook was cancelled): the others give their text, and the folder is swept later.
part s-cancel 1; part s-cancel 2
[ -n "$(left)" ] || fail "a cancelled prompt left no folder: nothing would be swept"
old="$(turn s-cancel "$prompt")"
node -e 'const t = (Date.now() - 1_200_000) / 1000; require("node:fs").utimesSync(process.argv[1], t, t)' "$old" # 20 minutes old
parts3 s-later "a later prompt sweeps the folder of a prompt that never completed" 1 2 3
[ ! -e "$old" ] || fail "the cancelled prompt's folder is still there"
same s-later "the later prompt has the reference's text"
# The same prompt straight after a cancelled turn of the same session: the parts go on without waiting. A part can
# take the cancelled turn's folder for its own; what that leaves waits for the session's next prompt, and nothing waits on it.
part s-cancel 1; part s-cancel 2
start=$(date +%s)
for i in 1 2 3; do part s-cancel "$i" & done
wait
[ "$(( $(date +%s) - start ))" -lt 10 ] || fail "the same prompt after a cancelled turn waited"
ok "the same prompt straight after a cancelled turn goes on without waiting"
P="another prompt in the same session" parts3 s-cancel "the session's next prompt takes away what a cancelled turn left" 1 2 3

# A folder that can't be used: each part still gives the text, as with a folder.
printf x > "$work/notdir"
for i in 1 2 3; do XDG_RUNTIME_DIR="$work/notdir" part s-nodir "$i" & done; wait
same s-nodir "without a usable folder, each part gives the same text"

# A read-only folder, unless we are root, who can write anywhere.
if [ "$(id -u)" != 0 ]; then
  mkdir -p "$work/ro" && chmod 500 "$work/ro"
  XDG_RUNTIME_DIR="$work/ro/run" part s-ro 2
  chmod 700 "$work/ro"
  [ "$(text s-ro.2)" = "$(text ref.2)" ] || fail "a read-only folder changes part 2"
  ok "a read-only folder: part 2 has the reference's text"
fi

# No XDG_RUNTIME_DIR: the cache of the home folder is used.
(unset XDG_RUNTIME_DIR; part s-cache 1)
[ "$(text s-cache.1)" = "$(text ref.1)" ] && [ -d "$HOME/.cache/winfer-context" ] || fail "without XDG_RUNTIME_DIR the cache isn't used"
ok "without XDG_RUNTIME_DIR, the cache of the home folder is used"

# The same prompt again in the same session, after a file came in: it gathers again.
printf 'export function resolveCallback(b: number) { return b }\n' > "$repo/src/callback2.ts"
parts3 s-order "the same prompt again in a session gathers again" 1 2 3
all="$(for i in 1 2 3; do text "s-order.$i"; done)"
grep -q callback2 <<< "$all" || fail "the same prompt again didn't find the new file"
ok "the same prompt again finds the new file"
