#!/bin/sh
# Who gets Rust installed by asking for it: not pip, which only reports the version and gives up after half a second, but
# everybody who waits for the answer. With the real on-demand, and stand-ins for what it installs: a few seconds, no machine.
set -eu
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/lib/rust" "$work/usr" "$work/games"
cp os/rootfs/usr/local/lib/winfer-os/on-demand.list "$work/lib/"
sed "s|/usr/local/lib/winfer-os|$work/lib|; s|/usr/bin/|$work/usr/|" os/rootfs/usr/local/lib/winfer-os/on-demand > "$work/lib/on-demand"
chmod +x "$work/lib/on-demand"
for name in rustc cargo; do ln -s "$work/lib/on-demand" "$work/games/$name"; done
# Installing brings a rustup, which brings a toolchain.
cat > "$work/bin/winfer-install" <<STUB
#!/bin/sh
sleep 0.7
echo "install" >> "$work/log"
for n in rustc cargo; do printf '#!/bin/sh\necho "%s 1.99.0 (\$*)"\n' \$n > "$work/lib/rust/\$n"; chmod +x "$work/lib/rust/\$n"; done
STUB
cat > "$work/bin/rustup" <<STUB
#!/bin/sh
[ "\$1" != toolchain ] || echo "toolchain" >> "$work/log"
mkdir -p "$work/home/.rustup"; echo 'default_toolchain = "stable"' > "$work/home/.rustup/settings.toml"
STUB
# macOS has no flock; nobody else installs here.
printf '#!/bin/sh\n' > "$work/bin/flock"
chmod +x "$work/bin/"*
export HOME="$work/home" PATH="$work/bin:/usr/bin:/bin:$work/games"
unset RUSTUP_HOME

failed=0
fresh() { rm -rf "${work:?}/home" "$work/log" "$work/lib/rust/"*; mkdir "$work/home"; : > "$work/log"; }
is() { # <what> <installed now> <wanted>
  if [ "$2" = "$3" ]; then echo "ok      $1"; else echo "FAILED  $1: '$2' instead of '$3'"; failed=1; fi
}
installed() { tr '\n' ' ' < "$work/log"; }
# Word for word what pip does (_internal/network/session.py), and then the time an installation would need to show.
pip_asks() {
  python3 -c '
import subprocess
try: print(subprocess.check_output(["rustc", "--version"], stderr=subprocess.STDOUT, timeout=0.5))
except Exception as e: print(type(e).__name__)'
  sleep 3
}

fresh
is "pip gives up on Rust's version" "$(pip_asks)" TimeoutExpired
is "and nothing gets installed" "$(installed)" ""
"$work/bin/winfer-install"; : > "$work/log"
is "nor with rustup there and no toolchain yet" "$(pip_asks) $(installed)" "TimeoutExpired "
fresh
is "who waits for the version gets the real one" "$(rustc --version 2>/dev/null)" "rustc 1.99.0 (--version)"
is "by installing Rust" "$(installed)" "install toolchain "
is "which answers pip, too, from then on" "$(pip_asks)" "b'rustc 1.99.0 (--version)\\n'"
# setuptools-rust, maturin and CMake, and a person with a file. Without a wait: each in a second or so.
for asked in "rustc -V" "rustc -vV" "rustc --version --verbose" "rustc main.rs" "cargo --version" "cargo build"; do
  fresh
  started="$(date +%s)"
  # shellcheck disable=SC2086
  out="$($asked 2>/dev/null)"
  is "$asked installs Rust at once" "$out $(installed)$([ $(($(date +%s) - started)) -le 1 ] || echo late)" "${asked%% *} 1.99.0 (${asked#* }) install toolchain "
done
exit "$failed"
