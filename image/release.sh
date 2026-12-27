#!/bin/bash
# image/release.sh <tag> <folder with the images>: adds what else a release has to the folder. The text tools
# for both architectures have to be in os/tools.
set -euo pipefail
tag="$1"
cd "$(dirname "$0")/.."
root="$PWD"
cd "$2"
sha256sum -c ./*.qcow2.sha256
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -R "$root/os" "$work/os"
chmod 0755 "$work"/os/tools/{arm64,amd64}/agent-tools
sed -i "s/^OS_VERSION=.*/OS_VERSION=\"${tag#v}\"/" "$work/os/base.sh"
grep -qxF "OS_VERSION=\"${tag#v}\"" "$work/os/base.sh"
tar -C "$work" --owner=0 --group=0 -czf winfer-os.tar.gz os
sha256sum winfer-os.tar.gz > winfer-os.tar.gz.sha256
# This release's installer takes the other files from this release, not from a newer one.
sed "s/^RELEASE=.*/RELEASE=\"\${WINFER_OS_VERSION:-$tag}\"/" "$root/install.sh" > install.sh
grep -qxF "RELEASE=\"\${WINFER_OS_VERSION:-$tag}\"" install.sh
