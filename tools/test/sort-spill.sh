#!/bin/bash
# sort-spill.sh <agent-tools>: input bigger than the budget goes to Debian's sort (/usr/bin/sort.gnu), which spills to disk. The
# budget is forced with SORT_TEST_BUDGET, so the hand-over happens on small files: the output, the errors and the exit status must be
# GNU's, and strace must show the exec of /usr/bin/sort.gnu exactly when the input is bigger than the budget. Also: a pipe past the
# budget is relayed, a signal to us ends Debian's sort too, and without /usr/bin/sort.gnu the sort is 2.2's own.
# Needs Debian 13 with GNU's sort at /usr/bin/sort and, for the hand-over, at /usr/bin/sort.gnu (base.sh keeps it there).
#
#   GNU=/usr/bin/   where GNU's are
set -u
ours="$1"
[ -x "$ours" ] || { echo "$ours can't be run" >&2; exit 2; } # the PATH would give another sort
command -v strace > /dev/null && [ -x /usr/bin/sort.gnu ] || { echo "sort-spill.sh needs strace, and Debian's sort at /usr/bin/sort.gnu" >&2; exit 2; }
gnu="${GNU:-/usr/bin/}sort"
work="$(mktemp -d)"
tmp="$work/tmp"
mkdir "$tmp"
trap 'rm -rf "$work"' EXIT
cd "$work" || exit 1
# The tool is called as sort, from the PATH, as a user calls it: a link of that name (the tool is chosen by the name it is called by).
mkdir bin && ln -s "$(readlink -f "$ours")" bin/sort && ours="sort" && export PATH="$work/bin:$PATH"
# GNU's, the same way (its messages name the program as it was called).
mkdir gbin && ln -s "$(readlink -f "$gnu")" gbin/sort
failed=0
fail() { echo "FAILED: $*"; failed=1; }
# Runs the command under strace: the exec of Debian's sort is in trace.log. Output in got and err, status in rg.
traced() { : > trace.log; strace -f -e trace=execve -o trace.log "$@" > got 2> err; rg=$?; }
handed() { grep -q 'execve("/usr/bin/sort.gnu".*= 0$' trace.log; }

python3 -I - <<'P' || exit 1
import random
r = random.Random(11)
with open('mid', 'w') as f:  # about 3 MB of short lines with many repeats
    for _ in range(60000): f.write('%d %s x%d\n' % (r.randrange(5000), r.choice(['alpha', 'beta', 'gamma', 'delta']), r.randrange(30)))
with open('nonl', 'w') as f: f.write('b\na\nc')  # no end at the end
with open('long', 'w') as f:  # a line bigger than the buffer, among short ones
    f.write('zz\n' + 'y' * 300000 + '\n' + 'aa\n' + 'm' * 200000)
with open('zero', 'wb') as f: f.write(b'b\0a\0c\0a\0')
with open('bad', 'wb') as f: f.write(b'\xff\xfe b\n\xc3(\na\n\xe2\x82\n')  # invalid UTF-8
P

# Every option set and file, in each locale, with the budget at 64 KiB and at 0 (where every non-empty file is bigger).
# Files bigger than the budget must reach Debian's sort; the others must not. -c and -C are never handed over.
for args in "" "-n" "-u" "-s -k2,2" "-r" "-k2,2 -k1,1n" "-f -u" "-k2 -t ' '" "-V" "-M -r" "-h" "-g" "-z" "--batch-size=2 -k3,3r -k1,1n" "-S 1K -T $tmp" "-o out_x" "-C" "-c"; do
  eval "set -- $args"
  case " $args " in *" -c "* | *" -C "*) checking=yes ;; *) checking=no ;; esac
  for f in mid nonl long zero bad; do
    size=$(stat -c %s "$f")
    for lang in "" C C.UTF-8 de_DE.UTF-8; do
      # Ours sorts by bytes in every locale, so an installed one is compared with GNU's in C.UTF-8.
      as="$lang"; if [ "$lang" = de_DE.UTF-8 ] && locale -a | grep -qix 'de_DE.utf-\?8'; then as=C.UTF-8; fi
      env PATH="$work/gbin" LC_ALL="$as" sort "$@" "$f" > want 2> wanterr; rw=$?
      for b in 65536 0; do
        traced env LC_ALL="$lang" SORT_TEST_BUDGET="$b" "$ours" "$@" "$f"
        { cmp -s want got && cmp -s wanterr err && [ "$rw" = "$rg" ]; } || fail "[$args] $f lang=$lang budget $b: differs from GNU's (exit $rg, GNU's $rw): $(head -c 200 err)"
        big=no; [ "$size" -gt "$b" ] && big=yes
        if [ "$checking" = yes ]; then big=no; fi
        if [ "$big" = yes ] && ! handed; then fail "[$args] $f budget $b: not handed over"; fi
        if [ "$big" = no ] && handed; then fail "[$args] $f budget $b: handed over, though it fits"; fi
      done
    done
  done
done
# Input in a pipe: past the budget it is relayed (sent to Debian's sort after what was read); under it, nothing is handed over.
env PATH="$work/gbin" sort -n mid > want
traced bash -c "cat mid | SORT_TEST_BUDGET=65536 $ours -n"; cmp -s want got || fail "a pipe past the budget"; handed || fail "a pipe past the budget was not relayed"
traced bash -c "cat nonl | SORT_TEST_BUDGET=65536 $ours -n"; handed && fail "a small pipe was handed over"
# Standard input as a file past the budget is handed over with it, unread.
traced env SORT_TEST_BUDGET=65536 "$ours" -n < mid; cmp -s want got || fail "standard input as a file"; handed || fail "a file on standard input was not handed over"

# A list of files on standard input has been read by us, so it can't be handed over.
printf 'mid\0nonl\0' > list; env PATH="$work/gbin" sort mid nonl > want
traced env SORT_TEST_BUDGET=1 "$ours" --files0-from=- < list; { cmp -s want got && [ "$rg" = 0 ]; } || fail "--files0-from=-: $(head -c 200 err)"
traced env SORT_TEST_BUDGET=1 "$ours" --files0-from=list; { cmp -s want got && handed; } || fail "--files0-from=list"
# In a language's locale the order doesn't depend on the size: by bytes, handed over (file, pipe) or not.
lang="$(locale -a | grep -im1 '^[a-z][a-z]_.*utf-\?8')"
if [ -n "$lang" ]; then
  printf 'b\nA\na\nB\n-x\nx\n1,5\n1.4\n' > words
  for v in LC_ALL LANG LC_COLLATE LC_NUMERIC; do
    for opt in "" -n -f; do
      env -u LC_ALL -u LANG "$v=$lang" SORT_TEST_BUDGET=99999 "$ours" $opt words > want
      traced env -u LC_ALL -u LANG "$v=$lang" SORT_TEST_BUDGET=1 "$ours" $opt words; { cmp -s want got && handed; } || fail "$v=$lang $opt: big input in another order"
      traced env -u LC_ALL -u LANG "$v=$lang" SORT_TEST_BUDGET=1 bash -c "cat words | $ours $opt"; { cmp -s want got && handed; } || fail "$v=$lang $opt: a big pipe in another order"
    done
  done
else echo "a language's locale: skipped (none installed)"; fi

# -o onto an input: GNU's result, handed over or not.
for opt in "" "-u"; do
  cp mid a; cp mid b
  env PATH="$work/gbin" sort $opt -o a a; SORT_TEST_BUDGET=65536 "$ours" $opt -o b b
  cmp -s a b || fail "-o onto the input $opt"
done
# -m is 2.2's (never handed over), and GNU's output.
env PATH="$work/gbin" sort -n mid > sorted; head -n 30000 sorted > sa; tail -n +30001 sorted > sb
env PATH="$work/gbin" sort -m -n sa sb > want 2>&1; SORT_TEST_BUDGET=1 "$ours" -m -n sa sb > got 2>&1; cmp -s want got || fail "-m over two sorted inputs"

# Closed output: the status is GNU's (a signal shows as the same status).
g=$(bash -c "env PATH='$work/gbin' sort -n mid | head -c 10 > /dev/null; echo \${PIPESTATUS[0]}")
o=$(bash -c "SORT_TEST_BUDGET=65536 '$ours' -n mid | head -c 10 > /dev/null; echo \${PIPESTATUS[0]}")
[ "$g" = "$o" ] || fail "status with the output closed: GNU $g, ours $o"
# Killed while Debian's sort reads a pipe: no Debian's sort is left running.
for sig in TERM KILL; do
  SORT_TEST_BUDGET=65536 "$ours" -n < <(cat mid; sleep 30) > /dev/null 2>&1 & pid=$!
  sleep 1; kill -$sig $pid; wait $pid 2> /dev/null; sleep 1
  left="$(for e in /proc/[0-9]*/exe; do [ "$(readlink "$e" 2> /dev/null)" = /usr/bin/sort.gnu ] && echo "$e"; done)"
  for e in $left; do d="${e%/exe}"; fail "Debian's sort still running after SIG$sig to us: $d (state $(awk '/State/{print $2}' "$d/status" 2> /dev/null), parent $(awk '/PPid/{print $2}' "$d/status" 2> /dev/null), args $(tr '\0' ' ' < "$d/cmdline" 2> /dev/null))"; done
done
# Errors of Debian's sort, as GNU's: a missing input, a missing output folder, a missing temporary folder, a bad -S.
for args in "-n mid nosuch" "-n -o /nonexistent/x mid" "-n -T $work/none mid" "-n -S 1 mid" "-n -S 9Q mid"; do
  eval "set -- $args"
  env PATH="$work/gbin" sort "$@" > want 2> wanterr; rw=$?
  traced env SORT_TEST_BUDGET=65536 "$ours" "$@"
  { cmp -s want got && cmp -s wanterr err && [ "$rw" = "$rg" ]; } || fail "[$args]: differs from GNU's (exit $rg, GNU's $rw): $(head -c 200 err)"
done

# Without Debian's sort: 2.2's own sort, the same output, nothing handed over. Moving it needs root.
if [ "$(id -u)" = 0 ] && [ -e /usr/bin/sort.gnu ]; then
  mv /usr/bin/sort.gnu /usr/bin/sort.gnu.off; trap 'mv -f /usr/bin/sort.gnu.off /usr/bin/sort.gnu 2> /dev/null; rm -rf "$work"' EXIT
  env PATH="$work/gbin" sort -n mid > want
  traced env SORT_TEST_BUDGET=65536 "$ours" -n mid; cmp -s want got && [ "$rg" = 0 ] || fail "without sort.gnu: not 2.2's output"; handed && fail "without sort.gnu: handed over"
  cat mid | SORT_TEST_BUDGET=65536 "$ours" -n > got; cmp -s want got || fail "without sort.gnu, a pipe"
  mv /usr/bin/sort.gnu.off /usr/bin/sort.gnu; trap 'rm -rf "$work"' EXIT
  echo "without sort.gnu: checked"
else
  echo "without sort.gnu: skipped (needs root, and Debian's sort at /usr/bin/sort.gnu)"
fi

if [ "$failed" = 0 ]; then echo "sort-spill: ok"; else echo "sort-spill: FAILED"; exit 1; fi
