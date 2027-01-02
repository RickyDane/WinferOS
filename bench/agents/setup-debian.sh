#!/bin/bash
# A plain Debian 13 with the tools of the first benchmark. As root in the VM. The versions are those that WinferOS 2.2 had there, which is
# Debian underneath: Python, git and Go are Debian's own, and Node, Rust and pnpm are the same releases.
# setup-debian.sh <node> <its sha256> <claude> <sha256> <rustup> <sha256> <rust> <pnpm>
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
echo 'Acquire::http::Pipeline-Depth "0";' > /etc/apt/apt.conf.d/99wow-no-pipeline
apt-get update -qq
apt-get install -y -qq git ripgrep fd-find jq python3-venv python3-pip patch xxd xz-utils zstd zip unzip curl ca-certificates gcc libc6-dev make pkg-config golang-go procps file sudo >/dev/null
id agent >/dev/null 2>&1 || useradd -m -s /bin/bash agent
echo 'agent ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/agent
get() { curl -fsSL --retry 3 "$1" -o "$3"; echo "$2  $3" | sha256sum -c --quiet; }
d=$(mktemp -d); cd "$d"
get "https://nodejs.org/dist/v$1/node-v$1-linux-arm64.tar.xz" "$2" node.tar.xz
tar -xJf node.tar.xz -C /usr/local --strip-components=1 --exclude='*.md' --exclude=LICENSE
get "https://downloads.claude.ai/claude-code-releases/$3/linux-arm64/claude" "$4" claude
install -D -o agent -g agent -m 755 claude /home/agent/.local/bin/claude; chown -R agent: /home/agent/.local
get "https://static.rust-lang.org/rustup/archive/$5/aarch64-unknown-linux-gnu/rustup-init" "$6" rustup-init
chmod 755 "$d" rustup-init
sudo -iu agent "$d/rustup-init" -y -q --profile minimal --default-toolchain "$7" --component clippy --component rustfmt
npm install -g --silent "pnpm@$8"
cd /; rm -rf "$d"
sudo -iu agent bash -lc 'git config --global user.name agent; git config --global user.email agent@localhost; for t in claude node pnpm python3 git cargo rg; do printf "%s: " $t; $t --version | head -1; done; go version'
