#!/bin/bash
# sort-spill.sh <agent-tools>: sort's way for input that doesn't fit in memory (sorted runs in temporary files, merged), with inputs
# big enough to make many runs. GNU's output is the reference, except for -R (which has its own order). Also: nothing is left in the
# temporary folder, not even after a kill, and a folder that doesn't exist is an error with exit code 2.
#
#   GNU=/usr/bin/   where GNU's are
set -u
ours="$1"
gnu="${GNU:-/usr/bin/}sort"
work="$(mktemp -d)"
tmp="$work/tmp"
mkdir "$tmp"
trap 'rm -rf "$work"' EXIT
cd "$work" || exit 1
# The tool is called as sort: a link of that name (the tool is chosen by the name it is called by).
mkdir bin && ln -s "$(readlink -f "$ours")" bin/sort && ours="$work/bin/sort"
# SORT_TEST_BUDGET (bytes) is sort's budget for the tests: it is used as it is, whatever -S says, as -S is raised to 16 MiB.
export SORT_TEST_BUDGET=65536
failed=0
fail() { echo "FAILED: $*"; failed=1; }
# True when a run refused for a folder that is missing: exit code 2, nothing on the output, a message that says so.
refused() { [ "$1" = 2 ] && [ ! -s got ] && grep -q "cannot create temporary file" err; }
# True when the folder is empty.
empty() { [ -z "$(find "$1" -mindepth 1 -print -quit)" ]; }

python3 -I - <<'P' || exit 1
import random
r = random.Random(11)
with open('mid', 'w') as f:  # about 3 MB of short lines with many repeats
    for _ in range(60000): f.write('%d %s x%d\n' % (r.randrange(5000), r.choice(['alpha', 'beta', 'gamma', 'delta']), r.randrange(30)))
with open('nonl', 'w') as f: f.write('b\na\nc')  # no end at the end
with open('long', 'w') as f:  # a line bigger than the buffer, among short ones
    f.write('zz\n' + 'y' * 300000 + '\n' + 'aa\n' + 'm' * 200000)
with open('zero', 'wb') as f: f.write(b'b\0a\0c\0a\0')
P

# Forced with a budget of 64 KiB: the input is about 50 times that, so runs merge in levels; --batch-size=2 merges two at a time.
for args in "" "-n" "-u" "-s -k2,2" "-r" "-k2,2 -k1,1n" "-f -u" "-k2 -t ' '" "-V" "-M -r" "-h" "-g" "-z" "--batch-size=2 -k3,3r -k1,1n"; do
  for f in mid nonl long zero; do
    eval "set -- $args"
    "$gnu" "$@" "$f" > want 2>&1; rw=$?
    for s in 65536 1048576; do
      SORT_TEST_BUDGET="$s" TMPDIR="$tmp" "$ours" "$@" "$f" > got 2>&1; rg=$?
      if ! { cmp -s want got && [ "$rw" = "$rg" ]; }; then fail "[$args] $f budget $s: differs from GNU's (exit $rg, GNU's $rw)"; fi
    done
    "$ours" "$@" "$f" > got 2>&1; cmp -s want got || fail "[$args] $f: in memory differs from GNU's"
  done
done

# -o onto the input, which is read in full before the output is cut: spilled and not.
for opt in "" "-u"; do
  cp mid a; cp mid b
  "$gnu" $opt -S 1M -o a a; TMPDIR="$tmp" "$ours" $opt -S 64K -o b b
  cmp -s a b || fail "-o onto the input $opt"
done

# -m over two sorted inputs, streamed; and onto one of them, which is copied first.
"$gnu" -n mid > sorted
head -n 30000 sorted > sa; tail -n +30001 sorted > sb
"$gnu" -m -n sa sb > want 2>&1; TMPDIR="$tmp" "$ours" -m -n -S 1 sa sb > got 2>&1; cmp -s want got || fail "-m over two sorted inputs"
cp sa a1; cp sa a2
"$gnu" -m -n -o a1 a1 sb; TMPDIR="$tmp" "$ours" -m -n -S 1 -o a2 a2 sb; cmp -s a1 a2 || fail "-m onto one of its inputs"

# Random order: the same salt gives the same order in memory and spilled. (GNU's differs; see README.md.)
head -c 64 /dev/urandom > salt 2>/dev/null
"$ours" --random-source=salt -R mid > want 2>&1; TMPDIR="$tmp" "$ours" --random-source=salt -R -S 64K mid > got 2>&1
cmp -s want got || fail "-R with the same salt: spilled differs from in memory"

# A temporary folder that isn't there: exit code 2, and nothing on the output.
"$ours" -S 64K -T "$work/none" mid > got 2> err; r=$?
refused "$r" "missing -T folder" || fail "missing -T folder: exit $r"
TMPDIR="$work/none" "$ours" -S 64K mid > got 2> err; r=$?
refused "$r" "missing TMPDIR" || fail "missing TMPDIR: exit $r"
# In memory it doesn't need one.
"$gnu" mid > want
if env -u SORT_TEST_BUDGET TMPDIR="$work/none" "$ours" mid > got 2> err && cmp -s got want; then :; else fail "in memory with a missing TMPDIR"; fi

# Nothing is left in the folder after a sort, nor after one killed midway (the runs are unlinked files).
empty "$tmp" || fail "runs left in the folder after a sort"
"$ours" -S 64K -T "$tmp" -o /dev/null mid; empty "$tmp" || fail "runs left in the folder after -o /dev/null"
"$ours" -S 64K -T "$tmp" mid | head -c 100 > /dev/null; empty "$tmp" || fail "runs left after a closed pipe"
# Killed while it still reads: the input comes late, so sort is midway, with runs open.
( cat mid mid; sleep 3 ) | TMPDIR="$tmp" "$ours" -S 64K > /dev/null & pid=$!
sleep 1
readlink /proc/$pid/fd/* 2> /dev/null | grep -q "^$tmp" || fail "no run open while sort reads"
kill -9 "$pid"; wait "$pid" 2> /dev/null
empty "$tmp" || fail "runs left after a kill"

# A closed pipe ends the sort at once, as before.
TMPDIR="$tmp" timeout 20 "$ours" -S 64K mid | head -n 1 > /dev/null; [ "${PIPESTATUS[0]}" -ne 124 ] || fail "sort | head did not end"

# -c and --debug are unchanged: -c reads everything in memory, --debug prints the same as GNU's in the C locale.
LC_ALL=C "$gnu" --debug -k2,2 mid > want 2>&1; LC_ALL=C TMPDIR="$tmp" "$ours" --debug -S 64K -k2,2 mid > got 2>&1; sed -i 's#^[^ ]*/sort:#sort:#' got
cmp -s want got || fail "--debug with spilling"

if [ "$failed" = 0 ]; then echo "sort-spill: ok"; else echo "sort-spill: FAILED"; exit 1; fi

# -S as GNU reads it, with the same output for the sizes it takes (the messages for the others differ, so only the exit status is compared).
for z in 1 1b 1K 1k 1m 2M 1g 16383P 0 +3 1% 50%; do
  "$gnu" -S "$z" -n mid > want 2>&1; rw=$?; env -u SORT_TEST_BUDGET "$ours" -S "$z" -n mid > got 2>&1; rg=$?
  { cmp -s want got && [ "$rw" = "$rg" ]; } || fail "-S $z: differs from GNU's (exit $rg, GNU's $rw)"
done
for z in 1B 1Y 1Z 1r 1kB 99999999999999999999 x -1 '' 1.5; do
  env -u SORT_TEST_BUDGET "$ours" -S "$z" mid > /dev/null 2>&1; rg=$?; [ "$rg" = 2 ] || fail "-S '$z': exit $rg, not 2"
done

# -S counts only for input that has to go to disk: input that fits in memory is sorted there, whatever -S says, so it needs no temporary folder.
"$gnu" mid > want; env -u SORT_TEST_BUDGET TMPDIR="$work/none" "$ours" -S 1K mid > got 2> err; r=$?
{ [ "$r" = 0 ] && cmp -s want got; } || fail "-S 1K with input that fits: exit $r"
# Input of a known size that doesn't fit in memory, into a folder that has no room: refused at once, nothing left behind.
truncate -s 1T big; env -u SORT_TEST_BUDGET "$ours" -T "$tmp" big > got 2> err; r=$?
{ [ "$r" = 2 ] && [ ! -s got ] && grep -q "not enough room" err; } || fail "no room for the runs: exit $r"
empty "$tmp" || fail "runs left after the room check"
rm -f big
