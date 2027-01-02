#!/bin/sh
# Turns a stock Debian 13 into WinferOS: packages, settings, WinferOS's own commands. Nothing in here
# belongs to one machine; user, keys, winferd and agents come from rootfs/usr/local/lib/winfer-os/setup.
#
#   sh base.sh           on a running Debian 13, as root (install.sh does this for servers)
#   sh base.sh --image   in the image's file tree, where nothing runs (image/build.sh)
#
# Running it again is safe, and is how a server gets a newer WinferOS.
set -eu
# What it writes is for everyone on the machine to read, also where root's own files aren't.
umask 022

OS_VERSION="2.2"
HERE="$(cd "$(dirname "$0")" && pwd)"
IMAGE=0
[ "${1:-}" != --image ] || IMAGE=1

step() { printf '==> %s\n' "$*" >&2; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

[ "$(id -u)" = 0 ] || die "run this as root"
# shellcheck disable=SC1091,SC2153
os="$(. /etc/os-release && printf '%s %s' "${ID:-}" "${VERSION_ID:-}")"
[ "$os" = "debian 13" ] || die "this is for Debian 13, not $os"
[ "$IMAGE" = 1 ] || [ -d /run/systemd/system ] || die "needs systemd (a VM or a real machine, not a plain container)"

# --- Files ---

step "WinferOS $OS_VERSION"
# First, as apt and dpkg follow some of them. Without the owner they have here.
cp -R --preserve=mode,links "$HERE/rootfs/." /
# The 16 KB kernel (the image for Apple chips) kills programs while memory is free unless its reserve for fragmentation
# is off. image/ sets that for new machines; this is for those made before. 4 KB kernels keep the default.
if [ "$(getconf PAGESIZE)" = 16384 ]; then printf 'vm.watermark_boost_factor = 0\n' > /etc/sysctl.d/61-winfer-os-16k.conf; fi
# Images before 2.3 came without the driver that logind hears the power button through, so a VM that was asked to shut
# down didn't, and lost its power half a minute later. Later kernels bring it, and this gets it for those that are here.
image_files=/etc/dpkg/dpkg.cfg.d/winfer-os-image
if [ -f "$image_files" ] && ! grep -q evdev "$image_files"; then
  printf 'path-include=/usr/lib/modules/*/kernel/drivers/input/evdev.ko*\n' >> "$image_files"
fi
# Some packages, Java's for one, link their man pages without asking whether there's a place for them.
for n in 1 2 3 4 5 6 7 8 9; do mkdir -p "/usr/share/man/man$n"; done

# --- Text tools ---

# WinferOS has its own, one program for all of these (tools/ in the repo). GNU's go, and when Debian updates
# their packages, dpkg leaves them out (path-exclude) and ours alone (dpkg-divert; it would delete them as files
# the package no longer has). Back to GNU's: delete the file in dpkg.cfg.d, `dpkg-divert --local --no-rename
# --remove /usr/bin/<name>` for each, then `apt-get install --reinstall coreutils findutils grep sed`.
arch="$(dpkg --print-architecture)"
case "$arch" in arm64 | amd64) [ -f "$HERE/tools/$arch/agent-tools" ] || die "no text tools for $arch in here: a checkout needs tools/build.sh first" ;; esac
if [ -f "$HERE/tools/$arch/agent-tools" ]; then
  step "Text tools"
  names="cat cut dir egrep fgrep find grep head ls nl sed sort tail uniq vdir wc"
  install -m 0755 "$HERE/tools/$arch/agent-tools" /usr/bin/agent-tools.new
  # Nothing works without them, so they have to run here before they take over.
  try="$(mktemp -d)"
  ln -s /usr/bin/agent-tools.new "$try/sed"
  [ "$(echo a | "$try/sed" s/a/b/)" = b ] || die "the text tools don't run on this machine"
  rm -r "$try"
  mv -f /usr/bin/agent-tools.new /usr/bin/agent-tools
  {
    echo "# WinferOS has its own (/usr/bin/agent-tools). Written by its installer."
    for n in $names; do printf 'path-exclude=/usr/bin/%s\npath-exclude=/bin/%s\n' "$n" "$n"; done
  } > /etc/dpkg/dpkg.cfg.d/winfer-os-tools
  # Each in one go: there's no moment without a `cat`.
  for n in $names; do
    dpkg-divert --quiet --local --no-rename --divert "/usr/bin/$n.gnu" --add "/usr/bin/$n"
    ln -sf agent-tools "/usr/bin/$n.new" && mv -fT "/usr/bin/$n.new" "/usr/bin/$n"
  done
fi

# --- Packages ---

step "Packages"
export DEBIAN_FRONTEND=noninteractive
# What the machine itself needs. procps: winferd finds leftover browsers with ps.
packages="ca-certificates curl openssh-server openssh-client nftables sudo libpam-systemd dbus procps iproute2 tzdata systemd-zram-generator"
# What nearly every task uses. Everything else comes on first use, see on-demand.list.
packages="$packages git nodejs ripgrep fd-find jq python3 python3-venv patch xxd xz-utils zstd zip unzip"
apt_get() { apt-get -qq -o DPkg::Lock::Timeout=300 "$@" >/dev/null; }
apt_get update
apt_get install -y ca-certificates curl
# Node from NodeSource: Debian 13 has version 20, which gets no fixes any more.
# Gives up on a download that moves less than 1 KB/s for 30 s, or stalls, and tries again up to 3 times.
curl_net() { curl -fsSL --connect-timeout 20 --speed-time 30 --speed-limit 1000 --retry 3 "$@"; }
mkdir -p /etc/apt/keyrings
curl_net https://deb.nodesource.com/gpgkey/nodesource.gpg.key -o /etc/apt/keyrings/nodesource.asc.new ||
  die "couldn't download NodeSource's key"
mv -f /etc/apt/keyrings/nodesource.asc.new /etc/apt/keyrings/nodesource.asc
chmod 0644 /etc/apt/keyrings/nodesource.asc
echo "deb [signed-by=/etc/apt/keyrings/nodesource.asc] https://deb.nodesource.com/node_24.x nodistro main" > /etc/apt/sources.list.d/nodesource.list
apt_get update
# Debian's own npm doesn't go with NodeSource's Node, which brings its own.
if dpkg-query -W npm >/dev/null 2>&1; then apt_get purge -y npm; fi
# shellcheck disable=SC2086
apt_get install -y $packages
# Rust from before 2.1 came without its faster linker.
[ ! -x /usr/bin/rustup ] || apt_get install -y mold
if [ "$IMAGE" = 0 ] && [ -f "$image_files" ]; then
  for kernel in /usr/lib/modules/*; do
    kernel="${kernel##*/}"
    ! modprobe -qn -S "$kernel" evdev || continue
    step "The power button's driver for $kernel"
    dir="$(mktemp -d /var/tmp/winfer-os-kernel.XXXXXX)"
    # Debian keeps only the newest few kernels. Without this one's package, the next kernel has to do.
    { (cd "$dir" && apt-get -qq -o APT::Sandbox::User=root download "linux-image-$kernel" && dpkg-deb -x ./*.deb x) 2>/dev/null &&
      install -D -m 0644 -t "/usr/lib/modules/$kernel/kernel/drivers/input" "$dir/x/usr/lib/modules/$kernel/kernel/drivers/input/evdev.ko"* &&
      depmod "$kernel"; } || step "not to be had: it comes with the next kernel"
    rm -rf "$dir"
  done
  modprobe -q evdev || true
fi
apt-get clean
# A server may have its own there.
for link in fd=fdfind python=python3; do
  at="/usr/local/bin/${link%%=*}"
  [ -e "$at" ] || [ -L "$at" ] || ln -s "/usr/bin/${link#*=}" "$at"
done
# 2.0's image left out Python's compiled files, and an agent can't write them.
for d in /usr/lib/python3.[0-9]*; do [ "$(find "$d" -name '*.pyc' | wc -l)" -gt 500 ] || python3 -m compileall -q "$d" >/dev/null || true; done
# pnpm and yarn in the version each project asks for.
corepack enable

# The native type checker: winfer-check uses it where it finds the same as the project's own.
lib=/usr/local/lib/winfer-os
TYPESCRIPT=7.1.2
case "$arch" in
  arm64) cpu=arm64 sha512=cead246047890b6dc37e01aa87c9aec4e2440213716d6a6c1e98f3d6249ec7bb0eee65f9b4666c2cf9881903bb22424f41834bc524115f8147a6f1f4f78b93d7 ;;
  amd64) cpu=x64 sha512=2d2bff26d3793961426e9b51381525aa019a605d5fee817c8c30afad988621440965911f09623a40f5735772ffa3c6add0f6af3d2ceb8d585f50f76926f83472 ;;
  *) cpu="" ;;
esac
if [ -n "$cpu" ] && [ "$(jq -r .version "$lib/typescript/package.json" 2>/dev/null)" != "$TYPESCRIPT" ]; then
  rm -rf "$lib/typescript" "$lib/typescript.new"
  mkdir -p "$lib/typescript.new"
  curl_net "https://registry.npmjs.org/@typescript/typescript-linux-$cpu/-/typescript-linux-$cpu-$TYPESCRIPT.tgz" -o "$lib/typescript.tgz" ||
    die "couldn't download TypeScript"
  echo "$sha512  $lib/typescript.tgz" | sha512sum -c --quiet || die "the downloaded TypeScript isn't the expected one"
  tar -xzf "$lib/typescript.tgz" -C "$lib/typescript.new" --strip-components=1 --no-same-owner
  rm "$lib/typescript.tgz"
  mv "$lib/typescript.new" "$lib/typescript"
fi

# --- Commands that install themselves on first use ---

# /usr/games is the last folder in every PATH of Debian's (login, ssh, sudo's aside), so the real
# command wins as soon as it's there, and nobody's PATH needs changing.
mkdir -p /usr/games "$lib/rust"
# Rust's go to a folder of their own, from where on-demand runs them: links to the rustup beside them. A
# server may have them already.
ln -sfn /usr/bin/rustup "$lib/rust/rustup"
for name in cargo rustc rustdoc rustfmt cargo-clippy cargo-fmt; do
  [ -e "/usr/bin/$name" ] || dpkg-divert --quiet --local --no-rename --divert "$lib/rust/$name" --add "/usr/bin/$name"
done
find /usr/games -lname "$lib/on-demand" -delete
sed -n 's/^[^#:]*: *//p' "$lib/on-demand.list" | tr ' ' '\n' | while read -r name; do
  case "$name" in *-linux-gnu-*) [ "${name%%-*}" = "$(uname -m)" ] || continue ;; esac
  [ -z "$name" ] || [ -e "/usr/games/$name" ] || ln -s "$lib/on-demand" "/usr/games/$name"
done

# --- The rest of the settings ---

# winferd's processes get environment.d through systemd; ssh and sudo read this file instead.
touch /etc/environment
sed -n 's/^\([A-Za-z_]*\)=.*/&/p' /etc/environment.d/90-winfer-os.conf | while IFS= read -r line; do
  grep -q "^${line%%=*}=" /etc/environment || printf '%s\n' "$line" >> /etc/environment
done

# Git leaves it to the kernel when a commit reaches the disk. On XFS a crash within half a minute then leaves
# empty objects, and with them a repository that can't be read; 2 ms more for each commit prevent that.
# Git writes a checkout's files one after the other, and every agent's worktree is one. With 0 it writes them on
# all cores: on 8 cores a worktree of vscode takes 1033 -> 415 ms (n=10), linux 3.8 -> 1.9 s (n=8), hono 22 -> 16 ms
# (n=40). On one core it's no slower: linux 5.94 -> 5.92 s (n=8), hono 26.6 -> 26.6 ms (n=40). Git's manual calls
# sequential the better one for few cores, so this is only a default: a value that somebody set stays.
for setting in "core.fsync all" "core.fsyncMethod batch" "checkout.workers 0"; do
  git config --system --get "${setting% *}" >/dev/null || git config --system "${setting% *}" "${setting#* }"
done

# The guide for agents; one that somebody else put there stays.
MARK="Written by WinferOS"
mkdir -p /etc/claude-code
if [ ! -s /etc/claude-code/CLAUDE.md ] || grep -qF "$MARK" /etc/claude-code/CLAUDE.md; then
  install -m 0644 "$lib/AGENTS.md" /etc/claude-code/CLAUDE.md
fi
# Claude Code and Codex look up what a prompt is about before the model gets it. Beside other rules for
# Claude Code, ours leave out what could loosen those; Codex takes one file, so another one stays as it is.
settings=/etc/claude-code/managed-settings.d
mkdir -p "$settings" /etc/codex
if [ -n "$(find /etc/claude-code/managed-settings.json "$settings" -name '*.json' ! -name 50-winfer-os.json 2>/dev/null)" ]; then
  jq 'del(.parentSettingsBehavior)' "$lib/claude-settings.json" > "$settings/50-winfer-os.json"
else
  install -m 0644 "$lib/claude-settings.json" "$settings/50-winfer-os.json"
fi
if [ ! -s /etc/codex/requirements.toml ] || grep -qF "$MARK" /etc/codex/requirements.toml; then
  install -m 0644 "$lib/codex-requirements.toml" /etc/codex/requirements.toml
fi

# The name, where systems show it. ID stays debian, as installers go by it. Debian's own link goes to
# another name from now on, so its updates don't undo this.
dpkg-divert --quiet --local --no-rename --divert /etc/os-release.debian --add /etc/os-release
{
  grep -Ev '^(NAME|PRETTY_NAME|VARIANT|VARIANT_ID|IMAGE_ID|IMAGE_VERSION|HOME_URL|SUPPORT_URL|BUG_REPORT_URL)=' /usr/lib/os-release
  cat <<EOF
NAME="WinferOS"
PRETTY_NAME="WinferOS $OS_VERSION (Debian 13)"
VARIANT="WinferOS"
VARIANT_ID=winfer-os
IMAGE_ID=winfer-os
IMAGE_VERSION=$OS_VERSION
HOME_URL="https://github.com/RickyDane/WinferOS"
EOF
} > /etc/os-release.new
# The new version is only there when all before it is on the disk: after a power cut, an update starts again.
sync
mv -f /etc/os-release.new /etc/os-release # replaces the link; writing through it would change Debian's file
# Nobody reads greetings here.
: > /etc/motd
[ ! -d /etc/update-motd.d ] || find /etc/update-motd.d -type f -exec chmod -x {} +

# --- Services ---

grep -qxF 'include "/etc/nftables.d/*.nft"' /etc/nftables.conf || printf '\ninclude "/etc/nftables.d/*.nft"\n' >> /etc/nftables.conf
# Ours updates the system instead, once a day and without a Python process waiting for it.
[ "$IMAGE" = 1 ] || systemctl stop apt-daily.timer apt-daily-upgrade.timer 2>/dev/null || true
systemctl mask -q apt-daily.timer apt-daily-upgrade.timer
systemctl enable -q ssh nftables winfer-os-update.timer winfer-trim.timer

if [ "$IMAGE" = 0 ]; then
  systemctl daemon-reload
  systemctl reset-failed apt-daily.timer apt-daily-upgrade.timer 2>/dev/null || true
  systemctl start winfer-os-update.timer winfer-trim.timer
  sysctl -q --system >/dev/null
  systemctl try-reload-or-restart systemd-journald
  if [ -z "$(swapon --noheadings --show)" ]; then systemctl start systemd-zram-setup@zram0 || step "no compressed swap: the kernel has no zram"; fi

  mkdir -p /run/sshd
  sshd -t
  # sshd takes the first value it reads; ours has to be it.
  sshd -T | grep -qx 'passwordauthentication no' || die "sshd still allows passwords: does /etc/ssh/sshd_config include sshd_config.d first?"
  # The firewall lets SSH in where sshd listens (ListenAddress can name ports, too), and where it came in now.
  ports="$({ sshd -T | sed -n 's/^listenaddress .*://p'; echo "${SSH_CONNECTION:-}" | cut -s -d' ' -f4; } | sort -nu | paste -sd, -)"
  sed -i "s/^define ssh_ports = .*/define ssh_ports = { $ports }/" /etc/nftables.d/50-winfer-os.nft
  systemctl reload-or-restart ssh
  nft -c -f /etc/nftables.conf
  # Loads only our tables: (re)starting the service would flush everyone's rules.
  for f in /etc/nftables.d/*.nft; do nft -f "$f"; done
fi
