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
    if [ ! -x "/usr/bin/$name" ] && [ ! -x "$lib/rust/$name" ]; then echo "FAILED  $name isn't in $packages"; failed=1; fi
  done
done < <(grep -E '^[^#]+: ' "$lib/on-demand.list")
# Rust's toolchain comes with a user's first call; one made meanwhile waits for it.
user="$(. /etc/winfer-os.conf && echo "$USER_NAME")"
for name in cargo rustc; do su - "$user" -c "$name --version" > "/tmp/$name.out" 2>&1 & done
wait
for name in cargo rustc; do grep -q "^$name 1" "/tmp/$name.out" || { echo "FAILED  $name: $(cat "/tmp/$name.out")"; failed=1; }; done
rm -f /tmp/cargo.out /tmp/rustc.out
[ "$failed" = 0 ] && echo "ALL OK: $(grep -cE '^[^#]+: ' "$lib/on-demand.list") lines"
exit "$failed"
