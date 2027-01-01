#!/bin/bash
# long.sh <folder with the tools>: one very long line with many matches (a minified bundle) takes as long as the text is,
# not its square, and sed's lines of the same length in the same place aren't taken for each other. Compared with GNU's.
set -euo pipefail
tools="$1"; gnu="${GNU:-/usr/bin/}"; export LC_ALL=C.UTF-8
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
python3 -c '
import random, sys
r = random.Random(1); words = ["function", "name", "const x=", "return", "(a,b)=>", "window.foo", "null"]
line = "".join(r.choice(words) + r.choice(";, .") for _ in range(300000))[:2000000]
open(sys.argv[1] + "/ascii", "w").write(line + "\n"); open(sys.argv[1] + "/utf8", "w").write(line[:1000] + "é " + line[1000:] + "\n")' "$work"
failed=0
for f in ascii utf8; do
  for call in 'grep -o \w\+' 'grep -ow name' 'grep --color=always \bname\b' 'sed s/\bname\b/X/g' 'sed s/\w\+/X/g'; do
    read -r tool args <<< "$call"
    # shellcheck disable=SC2086
    "$gnu$tool" $args "$work/$f" > "$work/theirs"
    # shellcheck disable=SC2086
    timeout 3 "$tools/$tool" $args "$work/$f" > "$work/ours" || { echo "FAILED: $call on a line of 2 MB ($f) takes more than 3 seconds"; failed=1; continue; }
    cmp -s "$work/theirs" "$work/ours" || { echo "FAILED: $call on a line of 2 MB ($f) differs from GNU's"; failed=1; }
  done
done
printf '....\n\303\251xd\nab.cd\n\303\251.\303\251\nabcde\n' > "$work/lines"
for e in 's/\b[[:alpha:]]\+/X/' 's/\w\+/X/g' '/\w/s//X/g' 'N;s/\w\+/X/g;P;D'; do
  [ "$("${gnu}sed" "$e" "$work/lines")" = "$("$tools/sed" "$e" "$work/lines")" ] || { echo "FAILED: sed '$e' on lines of the same length differs from GNU's"; failed=1; }
done
[ "$failed" = 0 ] && echo "long lines: ok" || exit 1
