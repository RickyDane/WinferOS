#!/bin/sh
# What a person types to make a plain Debian 13 ready for coding agents: root part. The tools WinferOS's image has for agents, and
# Node 24 from NodeSource, as WinferOS has it. host.py runs it and then installs the agents, side by side, as WinferOS does.
set -eu
export DEBIAN_FRONTEND=noninteractive
# In Debian's favour: with its cloud image's https mirrors, apt stood still for 30 s in the middle of nearly every larger download
# (gcc: 33 s instead of 3.4). One request at a time avoids that. WinferOS gets its packages over http and doesn't have it.
echo 'Acquire::http::Pipeline-Depth "0";' > /etc/apt/apt.conf.d/99wow-no-pipeline
apt-get update -qq
apt-get install -y -qq git ripgrep fd-find jq python3-venv patch xxd xz-utils zstd zip unzip curl ca-certificates
curl -fsSL https://deb.nodesource.com/setup_24.x | bash -
apt-get install -y -qq nodejs
