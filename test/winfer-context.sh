#!/bin/bash
# Checks the parts of winfer-context's hook: that they give the same text in any order and whenever they come, that a
# turn leaves nothing behind, and that a part which can't use the others' text looks the prompt up by itself. Speed isn't
# checked to a number, as CI is noisy: only that no part waits for a dead or killed owner longer than a generous limit.
# Needs Node, Git, ripgrep, jq and sha256sum.
set -euo pipefail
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
# A git that counts the look-ups: each one lists the files of the repository once.
mkdir -p "$work/bin" && printf '#!/bin/sh\n[ "$1" = ls-files ] && echo x >> "%s"\nexec "%s" "$@"\n' "$work/lookups" "$(command -v git)" > "$work/bin/git" && chmod +x "$work/bin/git"
export PATH="$work/bin:$PATH"
lookups() { if [ -f "$work/lookups" ]; then wc -l < "$work/lookups" | tr -d ' '; else echo 0; fi; }

prompt='Rename resolveCallback to resolveHtmlCallback everywhere in the repository'
TURN=ref # the prompt_id Claude Code gives the three parts of one prompt; unset: no prompt_id
event() { # <session>: the hook's input
  local extra=''
  [ -z "${TURN:-}" ] || extra=",\"prompt_id\":\"$TURN\""
  printf '{"prompt":"%s","cwd":"%s","session_id":"%s"%s}' "$prompt" "$repo" "$1" "$extra"
}
part() { event "$1" | "$script" --hook "$2" > "$work/out/$1.$2"; } # <session> <part>: the output goes to out/
text() { jq -r '.hookSpecificOutput.additionalContext // ""' "$work/out/$1"; } # <session>.<part>
left() { find "$XDG_RUNTIME_DIR/winfer-context" -mindepth 1 2>/dev/null | grep -vE '/[0-9a-f]{16}\.json$' || true; } # what's left, not the sessions
folder() { # <session> <turn>: the folder of a turn, as the script names it
  local key tid
  key="$(printf '%s' "$1" | sha256sum | cut -c1-16)"
  tid="$(printf '%s' "$2" | sha256sum | cut -c1-16)"
  printf '%s/winfer-context/%s.%s' "$XDG_RUNTIME_DIR" "$key" "$tid"
}
fail() { echo "FAILED  $1"; exit 1; }
ok() { echo "ok      $1"; }
parts3() { # <session> <what> <part>...: the parts at once, in the order given; the turn's folder is gone after
  local s="$1" what="$2" i; shift 2
  for i in "$@"; do part "$s" "$i" & done
  wait
  [ -z "$(left)" ] || fail "$what: left in the folder: $(left)"
  ok "$what"
}
REF=ref # the session whose text the others must have: taken again once the repository changes
same() { # <session> <what>: the text of each part is the reference's
  local i
  for i in 1 2 3; do [ "$(text "$1.$i")" = "$(text "$REF.$i")" ] || fail "$2: part $i differs from the reference"; done
  ok "$2"
}

# The reference: all three parts of a new session, at once.
parts3 ref "reference: the parts at once, and the folder is gone after" 1 2 3
[ -n "$(text ref.1)" ] || fail "the reference has no text"
[ "$(lookups)" = 1 ] || fail "the three parts of a turn looked up $(lookups) times, not once"
ok "the three parts of a turn look up once"

TURN=order; parts3 s-order "the parts meet at once, in any order" 3 1 2
same s-order "in any order, the same text"

# Parts seconds apart.
TURN=apart; part s-apart 1; sleep 2; part s-apart 2; sleep 2; part s-apart 3
[ -z "$(left)" ] || fail "parts apart left something: $(left)"
same s-apart "parts seconds apart give the same text, and leave nothing"

# Two sessions with the same prompt at once.
TURN=two; for s in s-two-a s-two-b; do for i in 1 2 3; do part "$s" "$i" & done; done; wait
[ -z "$(left)" ] || fail "two sessions left something: $(left)"
same s-two-a "two sessions with the same prompt: the first one's text"
same s-two-b "two sessions with the same prompt: the second one's text"

# No session at all.
TURN=nosess; parts3 "" "a prompt with no session" 1 2 3
same "" "with no session, the same text"

# Codex: one hook without a part number gives all of the text at once, and makes no folder.
TURN=codex; event s-codex | "$script" --hook > "$work/out/s-codex"
expected="$(for i in 1 2 3; do [ -z "$(text "ref.$i")" ] || printf '%s\n' "$(text "ref.$i")"; done)"
[ "$(text s-codex)" = "$expected" ] || fail "codex's hook doesn't give the text of the three parts"
[ -z "$(left)" ] || fail "codex's hook left something: $(left)"
ok "codex's one hook gives the same text, and leaves nothing"

# No prompt_id: each part looks the prompt up by itself, which gives the same text and leaves no folder.
: > "$work/lookups"; TURN=''; for i in 1 2 3; do part s-noid "$i" & done; wait
same s-noid "without a prompt_id, each part gives the same text"
[ "$(lookups)" = 3 ] || fail "without a prompt_id the parts looked up $(lookups) times, not 3 (each by itself)"
[ -z "$(left)" ] || fail "without a prompt_id something was left: $(left)"
TURN=ref

# The same prompt sent again after a cancelled turn (part 3 never came): the new turn finds the new file, and does not wait.
TURN=cancel1; part s-again 1; part s-again 2
[ -n "$(left)" ] || fail "a cancelled turn left no folder: nothing would be swept"
printf 'export function resolveCallback(b: number) { return b }\n' > "$repo/src/callback2.ts"
TURN=cancel2; start=$(date +%s)
for i in 1 2 3; do part s-again "$i" & done; wait
[ "$(( $(date +%s) - start ))" -lt 10 ] || fail "the same prompt after a cancelled turn waited"
grep -q callback2 <<< "$(for i in 1 2 3; do text "s-again.$i"; done)" || fail "the same prompt after a cancelled turn didn't find the new file"
[ ! -e "$(folder s-again cancel2)" ] || fail "the new turn's folder is still there"
ok "the same prompt sent again after a cancelled turn looks up again, without waiting"
# The cancelled turn's folder goes once it is ten minutes old: any later turn of the session sweeps it.
node -e 'const t = (Date.now() - 1_200_000) / 1000; require("node:fs").utimesSync(process.argv[1], t, t)' "$(folder s-again cancel1)"
TURN=later; parts3 s-again "a later turn sweeps a cancelled turn's folder of ten minutes" 1 2 3
[ ! -e "$(folder s-again cancel1)" ] || fail "the cancelled turn's folder is still there"
TURN=ref
REF=ref-after-change; TURN=$REF; parts3 "$REF" "reference after the change" 1 2 3
REF=$REF

# A folder whose owner is dead (killed while it gathered, no parts): the parts look up at once, with the same text.
sleep 0 & dead=$!
wait "$dead"
TURN=dead; mkdir -p "$(folder s-dead "$TURN")" && printf '%s ' "$dead" > "$(folder s-dead "$TURN")/owner"
start=$(date +%s)
for i in 1 2 3; do part s-dead "$i" & done; wait
[ "$(( $(date +%s) - start ))" -lt 10 ] || fail "a dead owner held the parts for $(( $(date +%s) - start )) s"
same s-dead "a dead owner's folder: the parts look up at once, with the same text"
rm -rf "$(folder s-dead "$TURN")"; TURN=ref

# The owner is dead, one part took over and is done, and only then the last one starts: it isn't left with nothing.
TURN=late; mkdir -p "$(folder s-late "$TURN")" && printf '%s %s' "$dead" 1 > "$(folder s-late "$TURN")/owner"
part s-late 1; part s-late 2; part s-late 3
same s-late "parts that start one after the other after a dead owner have the reference's text"
TURN=ref

# A live owner killed while the others wait for it: they don't wait for the full time.
if [ -r /proc/self/stat ]; then
  sleep 600 & owner=$!
  TURN=killed; mkdir -p "$(dirname "$(folder s-killed "$TURN")")"
  mkdir "$(folder s-killed "$TURN")" && printf '%s %s' "$owner" "$(cut -d' ' -f22 "/proc/$owner/stat")" > "$(folder s-killed "$TURN")/owner"
  ( part s-killed 2 ) & ( part s-killed 3 ) &
  sleep 1; kill -9 "$owner"; wait "$owner" 2>/dev/null || true
  start=$(date +%s)
  wait
  [ "$(( $(date +%s) - start ))" -lt 12 ] || fail "parts waited for a killed owner"
  [ "$(text s-killed.2)" = "$(text "$REF.2")" ] && [ "$(text s-killed.3)" = "$(text "$REF.3")" ] || fail "the parts after a killed owner differ from the reference"
  ok "a killed owner doesn't hold the others, and they give the reference's text"
  rm -rf "$(folder s-killed "$TURN")"; TURN=ref
fi

# Faults: each one ends in the part's own look-up, with the same text.
alive=$$ # this shell: an owner that is alive, and has no parts
TURN=broken; mkdir -p "$(folder s-broken "$TURN")" && printf '%s ' "$alive" > "$(folder s-broken "$TURN")/owner"
printf 'not json' > "$(folder s-broken "$TURN")/parts.json"
for i in 1 2 3; do part s-broken "$i" & done; wait
same s-broken "broken parts.json: each part looks up by itself, with the same text"
rm -rf "$(folder s-broken "$TURN")"

TURN=gone; mkdir -p "$(folder s-gone "$TURN")" && printf '%s ' "$alive" > "$(folder s-gone "$TURN")/owner"
part s-gone 2 & waiter=$!
sleep 1; rm -rf "$(folder s-gone "$TURN")"
start=$(date +%s); wait "$waiter"
[ "$(( $(date +%s) - start ))" -lt 5 ] || fail "a part waited after its folder was removed"
[ "$(text s-gone.2)" = "$(text "$REF.2")" ] || fail "a part whose folder was removed differs from the reference"
ok "a folder removed while a part waits: the part looks up by itself, with the same text"
TURN=ref

# A runtime folder that is a file, so none can be made: each part still gives the text.
printf x > "$work/notdir"
for i in 1 2 3; do XDG_RUNTIME_DIR="$work/notdir" part s-nodir "$i" & done; wait
same s-nodir "without a usable folder, each part gives the same text"

# A read-only folder, unless we are root, who can write anywhere.
if [ "$(id -u)" != 0 ]; then
  mkdir -p "$work/ro/winfer-context" && chmod 500 "$work/ro/winfer-context"
  XDG_RUNTIME_DIR="$work/ro" part s-ro 2
  chmod 700 "$work/ro/winfer-context"
  [ "$(text s-ro.2)" = "$(text "$REF.2")" ] || fail "a read-only folder changes part 2"
  ok "a read-only folder: part 2 has the reference's text"
fi

# No XDG_RUNTIME_DIR: the cache of the home folder is used.
(unset XDG_RUNTIME_DIR; part s-cache 1)
[ "$(text s-cache.1)" = "$(text "$REF.1")" ] && [ -d "$HOME/.cache/winfer-context" ] || fail "without XDG_RUNTIME_DIR the cache isn't used"
ok "without XDG_RUNTIME_DIR, the cache of the home folder is used"

# A clock that jumps an hour forward in the middle of a turn: the owner's sweep would take every folder for old, its own too.
printf 'const jump = 3600e3, t0 = performance.now(), real = Date.now.bind(Date)\nDate.now = () => real() + (performance.now() - t0 > 0 ? jump : 0)\n' > "$work/clock.js"
TURN=jump; for i in 1 2 3; do NODE_OPTIONS="--require $work/clock.js" part s-jump "$i" & done; wait
same s-jump "a clock that jumps an hour forward: the same text"
[ -z "$(left)" ] || fail "a clock that jumps forward left something: $(left)"

# An owner that is alive and never writes its parts: the others wait for it 18 s at most, then look up by themselves.
sleep 300 & silent=$!
TURN=silent; mkdir -p "$(folder s-silent "$TURN")" && printf '%s %s' "$silent" "$(cut -d' ' -f22 "/proc/$silent/stat" 2>/dev/null || true)" > "$(folder s-silent "$TURN")/owner"
start=$(date +%s)
part s-silent 2 & a=$!; part s-silent 3 & b=$!; wait "$a" "$b"
[ "$(( $(date +%s) - start ))" -lt 25 ] || fail "parts waited $(( $(date +%s) - start )) s for a silent owner"
[ "$(text s-silent.2)" = "$(text "$REF.2")" ] && [ "$(text s-silent.3)" = "$(text "$REF.3")" ] || fail "parts of a silent owner differ from the reference"
ok "a silent owner: the others look up by themselves after at most 18 s, with the same text"
kill "$silent" 2>/dev/null || true; wait "$silent" 2>/dev/null || true
rm -rf "$(folder s-silent "$TURN")"; TURN=ref

# The same prompt again in the same session, with a new prompt_id and a new file: it gathers again.
printf 'export function resolveCallback(c: number) { return c }\n' > "$repo/src/callback3.ts"
TURN=again; parts3 s-order "the same prompt again in a session, with a new prompt_id, gathers again" 1 2 3
grep -q callback3 <<< "$(for i in 1 2 3; do text "s-order.$i"; done)" || fail "the same prompt again didn't find the new file"
ok "the same prompt again finds the new file"

# --- A file that changed, repeated places blocks, and damaged state ---
# The repository is changed in place below; each check says what it expects after each change.
all() { for i in 1 2 3; do text "$1.$i"; done; }
count() { all "$1" | grep -c "$2" || true; } # <session> <what>: how many times it's in the text of the three parts
key_of() { printf '%s' "$1" | sha256sum | cut -c1-16; }
state() { printf '%s/winfer-context/%s.json' "$XDG_RUNTIME_DIR" "$(key_of "$1")"; }
printf 'export function resolveCallback(a: string) { return a }\n' > "$repo/src/callback.ts"

# Stale: given, then changed, then named again: the new text is given once, marked as changed; the next prompt gives nothing.
TURN=st1; parts3 s-stale "a file is given at the first prompt" 1 2 3
[ "$(count s-stale '^## src/callback.ts (complete)')" = 1 ] || fail "the file wasn't given at the first prompt"
printf 'export function resolveCallback(a: string) { return a + "!" }\n' > "$repo/src/callback.ts"
TURN=st2; parts3 s-stale "a changed file, named again" 1 2 3
[ "$(count s-stale '^## src/callback.ts (changed since it was given; complete)')" = 1 ] || fail "the changed file isn't given again, marked as changed"
grep -q 'a + "!"' <<< "$(all s-stale)" || fail "the changed file's new text isn't given"
[ "$(count s-stale '^## src/app.ts (')" = 0 ] || fail "a file that didn't change is given again"
TURN=st3; parts3 s-stale "the same file again, unchanged" 1 2 3
[ "$(count s-stale 'changed since')" = 0 ] && [ "$(count s-stale '^## src/callback.ts (')" = 0 ] || fail "an unchanged file is given again"
ok "a changed file is given again, marked as changed; an unchanged one is not"

# Repeat: the places block of a name is given once, and again only when its lines changed.
TURN=pl1; parts3 s-pl "places at the first prompt" 1 2 3
[ "$(count s-pl 'Every line with the word resolveCallback')" = 1 ] || fail "the places block wasn't given at the first prompt"
TURN=pl2; parts3 s-pl "places, unchanged" 1 2 3
[ "$(count s-pl 'Every line with the word')" = 0 ] || fail "an unchanged places block is given again"
printf 'import { resolveCallback } from "./callback"\nexport const x = resolveCallback("a")\nexport const z = resolveCallback("c")\n' > "$repo/src/app.ts"
TURN=pl3; parts3 s-pl "places, a line changed" 1 2 3
[ "$(count s-pl 'Every line with the word resolveCallback')" = 1 ] && grep -q 'resolveCallback("c")' <<< "$(all s-pl)" || fail "a changed places block isn't given"
ok "a places block is given once, and again when its lines changed"

# Damaged or old-format state: no fault, the text is as before; an old state keeps what it gave.
printf 'not json' > "$(state s-dmg)"
printf '{"given":"abc","sums":5,"places":null}' > "$(state s-odd)"
printf '{"given":["src/callback.ts","src/app.ts"]}' > "$(state s-old)"
TURN=dm1; parts3 s-dmg "damaged state: the prompt gives its text" 1 2 3
TURN=dm1; parts3 s-odd "odd state: the prompt gives its text" 1 2 3
[ -n "$(all s-odd)" ] || fail "an odd state gives nothing"
TURN=dm1; parts3 s-old "old-format state: the prompt" 1 2 3
[ "$(count s-old '^## src/callback.ts (')" = 0 ] || fail "an old-format state gives a file it has given before"
ok "damaged and old-format states don't fail the prompt"

# Parallel: two sessions, a file that changed, all parts at once: each session gets the change once, the same in each part.
printf 'export function resolveCallback(a: string) { return a }\n' > "$repo/src/callback.ts"
TURN=pa1; for s in s-pa-a s-pa-b; do parts3 "$s" "parallel: first prompt" 1 2 3; done
printf 'export function resolveCallback(a: string) { return a + "?" }\n' > "$repo/src/callback.ts"
TURN=pa2; for s in s-pa-a s-pa-b; do for i in 1 2 3; do part "$s" "$i" & done; done; wait
[ -z "$(left)" ] || fail "parallel sessions left something: $(left)"
for s in s-pa-a s-pa-b; do
  [ "$(count "$s" 'changed since')" = 1 ] || fail "parallel: $s doesn't give the change once"
done
[ "$(all s-pa-a)" = "$(all s-pa-b)" ] || fail "parallel: the two sessions differ"
ok "parallel sessions, a changed file: each gives the change once, with the same text"


# The first prompt of a session gives what it gives today: fresh sessions agree with the reference.
TURN=fin; parts3 s-fin "the first prompt of a new session" 1 2 3
TURN=fin2; parts3 s-fin2 "the first prompt of another new session" 1 2 3
[ "$(all s-fin)" = "$(all s-fin2)" ] || fail "two new sessions differ"
ok "new sessions give the same text"

# A session's file goes after a week without a change, and only then: the folder is in memory.
age() { node -e 'const t = Date.now() / 1000 - process.argv[2] * 86400; require("node:fs").utimesSync(process.argv[1], t, t)' "$(state "$1")" "$2"; }
age s-fin 8; age s-fin2 6
TURN=week; parts3 s-week "a prompt after a week" 1 2 3
[ ! -e "$(state s-fin)" ] && [ -e "$(state s-fin2)" ] && [ -e "$(state s-week)" ] && [ -z "$(left)" ] || fail "session files after a week: $(ls "$XDG_RUNTIME_DIR/winfer-context")"
ok "a session's file goes after a week, and a newer one stays"
TURN=late; parts3 s-fin "a session that goes on after its file is gone" 1 2 3
[ "$(all s-fin)" = "$(all s-fin2)" ] || fail "a session that goes on after a week doesn't get its files once more"
ok "and that session gets its files once more"

# --- Folders that are no repository, and a long prompt ---
# Each check runs the hook on a folder of its own, with the prompt's own cwd. The old code gives nothing for these folders.
loose() { # <cwd> <prompt> <session>: the hook's text for one prompt, all parts at once
  local ev
  ev="$(jq -cn --arg p "$2" --arg c "$1" --arg s "$3" '{prompt:$p, cwd:$c, session_id:$s}')"
  printf '%s' "$ev" | "$script" --hook | jq -r '.hookSpecificOutput.additionalContext // ""'
}
plain="$work/plain"; mkdir -p "$plain/src"
printf 'export function resolveCallback(a: string) { return a }\n' > "$plain/src/callback.ts"
printf 'import { resolveCallback } from "./callback"\n' > "$plain/src/app.ts"
printf 'API_KEY=secret-value-here\nresolveCallback=1\n' > "$plain/.env"
printf 'resolveCallback = "private-token"\n' > "$plain/.settings"
out="$(loose "$plain" 'Rename resolveCallback to resolveHtmlCallback everywhere in the folder' nogit)"
grep -q 'src/callback.ts' <<< "$out" || fail "a folder without git: the file that has the name isn't named: $out"
grep -q 'Not a git repository' <<< "$out" || fail "a folder without git doesn't say so"
grep -q 'secret-value-here' <<< "$out" && fail "a secret file's content is given"
grep -q 'private-token\|\.settings' <<< "$out" && fail "a hidden file is given"
grep -q '^## \.env' <<< "$out" && fail "a secret file is given as a block"
grep -q 'Also found: .*\.env' <<< "$out" && fail "a secret file is in the list of files" || true
ok "a folder without git: the files with the name are given, secret files are not"

multi="$work/multi"; mkdir -p "$multi/app/src" "$multi/other/src"
git -C "$multi/app" init -q && git -C "$multi/other" init -q
printf 'export function resolveCallback(a: string) { return a }\n' > "$multi/app/src/callback.ts"
printf 'export const other = 1\n' > "$multi/other/src/other.ts"
git -C "$multi/app" add -A && git -C "$multi/app" -c user.name=t -c user.email=t@t commit -qm init
git -C "$multi/other" add -A && git -C "$multi/other" -c user.name=t -c user.email=t@t commit -qm init
out="$(loose "$multi" 'Rename resolveCallback to resolveHtmlCallback everywhere in the app' multi)"
grep -q 'app/src/callback.ts' <<< "$out" || fail "a folder with repositories: the file in the repository isn't named with its folder: $out"
grep -q 'git in app' <<< "$out" || fail "a folder with repositories: the git state of the repository the prompt is about is missing"
grep -q 'git in other' <<< "$out" && fail "a folder with repositories: the git state of a repository the prompt isn't about is given"
ok "a folder with repositories: their files with the folder in front, and the git state of the one the prompt is about only"

big="$work/big"; mkdir -p "$big"
seq -f "$big/f%g" 1 20001 | xargs touch
out="$(loose "$big" 'Rename resolveCallback to resolveHtmlCallback everywhere in the folder' big)"
[ -z "$out" ] || [ "$(grep -c '^## ' <<< "$out")" = 0 ] || fail "a folder over the file limit gave files"
ok "a folder over the file limit gives no files"

home_dir="$work/home"; printf 'resolveCallback\n' > "$home_dir/notes.txt"
out="$(loose "$HOME" 'Rename resolveCallback to resolveHtmlCallback everywhere in the folder' home)"
grep -q 'notes.txt' <<< "$out" && fail "the home folder itself was looked through"
mkdir -p "$HOME/.tool/src"; printf 'resolveCallback\n' > "$HOME/.tool/src/notes.txt"
out="$(loose "$HOME/.tool/src" 'Rename resolveCallback to resolveHtmlCallback everywhere in the folder' hidden)"
grep -q 'notes.txt' <<< "$out" && fail "a hidden folder of the home folder was looked through"
ok "the home folder itself and what's hidden in it are never looked through"

# A long prompt: the point at the end, after filler, which uses up the old 40 terms. The point at the start is kept too.
words=(meeting notes agenda quarter budget vendor schedule office kitchen parking coffee report weekend garden window traffic bridge harbor lunch holiday train letter painting concert ticket museum library market bicycle recipe weather forecast mountain river island candle blanket)
filler() { local i; for ((i = 0; i < 5000; i++)); do printf '%s ' "${words[(i * i + 3 * i) % ${#words[@]}]}"; done; }
ledger="$work/ledger"; mkdir -p "$ledger/src"; git -C "$ledger" init -q
printf 'export function roundCents(x: number) { return Math.round(x * 100) / 100 }\n' > "$ledger/src/ledgerfmt.ts"
git -C "$ledger" add -A && git -C "$ledger" -c user.name=t -c user.email=t@t commit -qm init
out="$(loose "$ledger" "$(filler)

Now the request: the ledgerfmt rounding is wrong for negative amounts." long-end)"
grep -q 'src/ledgerfmt.ts' <<< "$out" || fail "a long prompt with the point at the end: its file isn't given"
ok "a long prompt with the point at the end: the file is given"
out="$(loose "$ledger" "Now the request: the ledgerfmt rounding is wrong for negative amounts.

$(filler)" long-start)"
grep -q 'src/ledgerfmt.ts' <<< "$out" || fail "a long prompt with the point at the start: its file isn't given"
ok "a long prompt with the point at the start: the file is given"

# Text in quotes: looked for as it is when the code has it, by its words when it hasn't (an issue's title).
out="$(loose "$ledger" 'Fix this issue: "the ledgerfmt rounding is wrong for negative amounts"' quote-title)"
grep -q 'src/ledgerfmt.ts' <<< "$out" || fail "a quoted title that's nowhere in the code: its words don't count"
ok "a quoted title that's nowhere in the code counts by its words"
printf 'The ledgerfmt rounding is wrong for negative amounts\n' > "$ledger/CHANGELOG.md"; git -C "$ledger" add -A
out="$(loose "$ledger" 'Fix this issue: "ledgerfmt rounding is wrong for negative amounts"' quote-changelog)"
grep -q 'src/ledgerfmt.ts' <<< "$out" || fail "a quoted title that only the changelog has: its words don't count"
ok "nor does a changelog that has it change that"
out="$(loose "$ledger" "It doesn't work: ledgerfmt is wrong for negative amounts and I can't see why." contractions)"
grep -q 'src/ledgerfmt.ts' <<< "$out" || fail "what stands between two apostrophes was taken for a quote"
ok "what stands between two apostrophes (doesn't ... can't) isn't a quote"
printf 'throw new Error("amount out of range: too large")\n' > "$ledger/src/limits.ts"; printf 'export const amount = 1, range = 2, large = 3\n' > "$ledger/src/other.ts"; git -C "$ledger" add -A; git -C "$ledger" -c user.name=t -c user.email=t@t commit -qm more
out="$(loose "$ledger" "It fails with 'amount out of range: too large.' since today" quote-exact)"
grep -q 'src/limits.ts' <<< "$out" && ! grep -q 'src/other.ts' <<< "$out" || fail "a quoted message that the code has isn't looked for as it is"
ok "a quoted message that the code has is looked for as it is"

# What a prompt starts with: a pasted issue's heading, its number or a path is a task, an agent's own command isn't.
n=0
for start in '## Describe the bug
' '# ' '#4798 ' '/home/me/ledger: '; do
  n=$((n + 1)); out="$(loose "$ledger" "${start}The ledgerfmt rounding is wrong for negative amounts" "start-$n")"
  grep -q 'src/ledgerfmt.ts' <<< "$out" || fail "a prompt that starts with '$start' gets no files"
done
ok "a prompt that starts with a heading, an issue's number or a path gets its files"
for start in '/review ' '/fix-issue ' '!cat '; do
  n=$((n + 1)); out="$(loose "$ledger" "${start}the ledgerfmt rounding for negative amounts" "start-$n")"
  [ -z "$out" ] || fail "a command ('$start') was taken for a task"
done
ok "an agent's own command (/review, !cat) isn't a task"

# A data file of many megabytes that the prompt names: only its name, as reading it would take seconds and gigabytes.
awk 'BEGIN { for (i = 0; i < 400000; i++) print i ",ledgerfmt,some,more,data" }' > "$ledger/rates.csv"; git -C "$ledger" add -A; git -C "$ledger" -c user.name=t -c user.email=t@t commit -qm data
out="$(loose "$ledger" 'The ledgerfmt import of rates.csv skips the last row' big-file)"
grep -q 'rates.csv' <<< "$out" && grep -q 'src/ledgerfmt.ts' <<< "$out" && ! grep -q '7,ledgerfmt,some' <<< "$out" || fail "a data file of 10 MB: not its name only"
ok "of a data file of 10 MB only the name is given"

# Codex has one hook for the whole text, without a part: where no folder for the state is there yet, it's made.
whole="$(mktemp -d)"; git -C "$whole" init -q; printf 'export function roundCents(x) { return x }\n' > "$whole/cents.js"; mkdir "$whole/.run"
git -C "$whole" add cents.js; git -C "$whole" -c user.name=t -c user.email=t@t commit -qm init
codex() { printf '{"prompt":"roundCents is wrong for negative amounts","cwd":"%s","session_id":"codex"}' "$whole" | XDG_RUNTIME_DIR="$whole/.run" "$script" --hook; }
grep -q 'cents.js (complete)' <<< "$(codex)" || fail "a hook without parts doesn't give the file"
grep -q 'cents.js (complete)' <<< "$(codex)" && fail "a hook without parts gives the same file with every prompt"
rm -rf -- "$whole"
ok "a hook without parts (Codex) gives a file once, also in the first session"

# Later in a session: a new task gets its files without a name from the code, an answer gets nothing, a big file's other
# parts come when a prompt is about them, and after a compaction everything is new again.
long="$(mktemp -d)"; git -C "$long" init -q; mkdir -p "$long/src" "$long/.run"
printf 'export const parser = 1 // the config parser reads quoted values\n' > "$long/src/config.js"
printf '// retry the upload after a timeout\nexport const wait = 1 // seconds before an upload is tried again after a timeout\n' > "$long/src/transfer.js"
for n in $(seq 30); do echo "export const filler$n = $n" > "$long/src/f$n.js"; done
{ for n in $(seq 900); do echo "const row$n = $n // nothing to see in this line of the table"; done; echo 'function invoiceTotal() {}'; for n in $(seq 900); do echo "const line$n = $n // nothing to see in this line of the table"; done; echo 'function shippingLabel() {}'; for n in $(seq 300); do echo "const last$n = $n // nothing to see in this line"; done; } > "$long/src/shop.js"
git -C "$long" add src; git -C "$long" -c user.name=t -c user.email=t@t commit -qm init
say() { jq -n --arg p "$2" --arg c "$long" --arg s "$1" '{prompt: $p, cwd: $c, session_id: $s}' | XDG_RUNTIME_DIR="$long/.run" "$script" --hook; }
say later 'The config parser breaks on quoted values' > /dev/null
grep -q 'src/transfer.js (complete)' <<< "$(say later 'Please retry the upload after a timeout, it takes too many seconds')" || fail "a second task in a session gets no files"
ok "a second task in a session gets its files"
[ -z "$(say later 'Yes, looks good, please go ahead and do it like that')" ] || fail "an answer was taken for a task"
ok "an answer (yes, go ahead) gets nothing"
grep -q 'function invoiceTotal' <<< "$(say parts 'invoiceTotal is wrong by one cent')" || fail "a big file's part isn't given"
out="$(say parts 'shippingLabel prints the wrong street')"
grep -q 'more parts' <<< "$out" && grep -q 'function shippingLabel' <<< "$out" || fail "a big file's other part isn't given later"
ok "a later prompt about another part of a big file gets that part"
[ -z "$(say parts 'shippingLabel prints the wrong street')" ] || fail "the same parts are given twice"
ok "and no part is given twice"
echo '{"session_id":"later","source":"compact"}' | XDG_RUNTIME_DIR="$long/.run" "$script" --forget
grep -q 'src/transfer.js (complete)' <<< "$(say later 'Please retry the upload after a timeout, it takes too many seconds')" || fail "after a compaction the files aren't given again"
ok "after a compaction the files are given again"
rm -rf -- "$long"
