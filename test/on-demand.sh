#!/bin/bash
# Installs everything that installs itself on first use, and checks that each command is there then.
# Takes about 4 GB and some minutes, so on a throwaway machine, as root:
#
#   limactl shell --workdir / <name> sudo bash -s < test/on-demand.sh
set -u
lib=/usr/local/lib/winfer-os
failed=0
while IFS= read -r line; do
  packages="${line%%:*}"
  # shellcheck disable=SC2086
  if ! out="$("$lib/install-packages" $packages 2>&1 < /dev/null)"; then echo "FAILED  $packages: ${out:0:300}"; failed=1; continue; fi
  for name in ${line#*:}; do
    if [ ! -L "/usr/games/$name" ]; then echo "FAILED  $name has no stand-in"; failed=1; fi
    if [ ! -x "/usr/bin/$name" ]; then echo "FAILED  $name isn't in $packages"; failed=1; fi
  done
done < <(grep -E '^[^#]+: ' "$lib/on-demand.list")
[ "$failed" = 0 ] && echo "ALL OK: $(grep -cE '^[^#]+: ' "$lib/on-demand.list") lines"
exit "$failed"
