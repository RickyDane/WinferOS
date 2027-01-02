#!/bin/bash
# Clones and warms the five repositories of the "repos" tasks: prep.sh <folder>
set -e
W=$1; mkdir -p "$W/t" "$W/store"; cd "$W"
get() { [ -d "$1" ] || { git init -q "$1"; git -C "$1" config core.autocrlf false; git -C "$1" config core.longpaths true; git -C "$1" fetch -q --depth 1 "https://github.com/$2" "$3"; git -C "$1" checkout -q FETCH_HEAD; }; }
get hono honojs/hono e5918fd32b515eae9fdc6660b2213e301ff51aaf
get zustand pmndrs/zustand 6fd8b3920fcfeab8d3b977db40e548ff66e5264b
get click pallets/click fb0a8e1a6283e5267478120a6cc0a01909fff3b0
get cobra spf13/cobra 7e347144575b042e329f09a3d14110197f6d293a
get hexyl sharkdp/hexyl 6ecc29b9c8c84d08a7e860f7f69c22b113b480ea
(cd hono && pnpm install --frozen-lockfile --store-dir "$W/store" >/dev/null && pnpm run build >/dev/null 2>&1)
(cd zustand && pnpm install --frozen-lockfile --store-dir "$W/store" >/dev/null)
(cd cobra && go vet ./... && go test ./... >/dev/null)
(cd hexyl && cargo fetch -q --locked && cargo clippy --version && cargo fmt --version)
echo "ready: $(du -sm "$W" | cut -f1) MB; node $(node --version), $(python3 --version), $(go version), $(cargo --version)"
