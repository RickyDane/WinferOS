#!/bin/sh
# tools/build.sh [arm64|amd64...]: builds the text tools into os/tools/<arch>, where image/build.sh and
# image/release.sh take them from. Without an architecture, for this machine's. Needs Linux and rustup.
set -eu
cd "$(dirname "$0")"
[ $# -gt 0 ] || case "$(uname -m)" in aarch64) set -- arm64 ;; *) set -- amd64 ;; esac
for arch in "$@"; do
  case "$arch" in
    arm64) target=aarch64-unknown-linux-musl ;;
    amd64) target=x86_64-unknown-linux-musl ;;
    *) echo "not for $arch" >&2; exit 2 ;;
  esac
  rustup target add "$target" >/dev/null 2>&1 || { echo "rustup can't add $target" >&2; exit 1; }
  # Rust's own linker, as the system's knows only one architecture.
  cargo rustc --release --locked --target "$target" -- -C linker=rust-lld -C linker-flavor=ld.lld
  mkdir -p "../os/tools/$arch"
  install -m 0755 "target/$target/release/agent-tools" "../os/tools/$arch/agent-tools"
  ls -l "../os/tools/$arch/agent-tools"
done
