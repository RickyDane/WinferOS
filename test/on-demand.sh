#!/bin/bash
# Installs everything that installs itself on first use, and checks that each command is there then.
# Takes about 4 GB and some minutes, so on a throwaway machine, as root:
#
#   limactl shell --workdir / <name> sudo bash -s < test/on-demand.sh
set -u
lib=/usr/local/lib/winfer-os
failed=0
user="$(. /etc/winfer-os.conf && echo "$USER_NAME")"
while IFS= read -r line; do
  packages="${line%%:*}"
  case "$packages" in *@*)
    for name in ${line#*:}; do
      out="$(su - "$user" -c "$name --version && hash -r && command -v $name" 2>&1 < /dev/null)"
      grep -q "/.local/bin/$name\$" <<< "$out" || { echo "FAILED  $name: ${out:0:300}"; failed=1; }
    done
    continue ;;
  esac
  # shellcheck disable=SC2086
  if ! out="$("$lib/install-packages" $packages 2>&1 < /dev/null)"; then echo "FAILED  $packages: ${out:0:300}"; failed=1; continue; fi
  for name in ${line#*:}; do
    case "$name" in *-linux-gnu-*) [ "${name%%-*}" = "$(uname -m)" ] || continue ;; esac
    if [ ! -L "/usr/games/$name" ]; then echo "FAILED  $name has no stand-in"; failed=1; fi
    if [ ! -x "/usr/bin/$name" ] && [ ! -x "$lib/rust/$name" ]; then echo "FAILED  $name isn't in $packages"; failed=1; fi
  done
done < <(grep -E '^[^#]+: ' "$lib/on-demand.list")
# Rust's toolchain comes with a user's first call; one made meanwhile waits for it.
for name in cargo rustc; do su - "$user" -c "$name --version" > "/tmp/$name.out" 2>&1 & done
wait
for name in cargo rustc; do grep -q "^$name 1" "/tmp/$name.out" || { echo "FAILED  $name: $(cat "/tmp/$name.out")"; failed=1; }; done
rm -f /tmp/cargo.out /tmp/rustc.out
# Its programs are linked by mold; what mold can't link goes to Debian's linker, whose errors show then. On
# x86_64 Rust brings a fast linker itself.
out="$(su - "$user" -c '
  d=$(mktemp -d) && trap "rm -rf $d" EXIT && cd "$d" && cargo init --quiet --name x . && cargo build --quiet && ./target/debug/x &&
  readelf -p .comment target/debug/x &&
  echo "fn main() { unsafe extern \"C\" { fn nowhere(); } unsafe { nowhere() } }" > src/main.rs; cargo build 2>&1' 2>&1)"
grep -q 'Hello, world' <<< "$out" && grep -qE 'mold|LLD' <<< "$out" && grep -q 'undefined .*nowhere' <<< "$out" || { echo "FAILED  Rust's linker: $out"; failed=1; }
out="$(zsh -fc 'autoload -Uz is-at-least && is-at-least 5' 2>&1)" || { echo "FAILED  zsh's functions: $out"; failed=1; }
[ "$failed" = 0 ] && echo "ALL OK: $(grep -cE '^[^#]+: ' "$lib/on-demand.list") lines"
exit "$failed"
