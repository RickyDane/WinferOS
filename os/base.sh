#!/bin/sh
# Turns a stock Debian 13 into WinferOS: packages, settings, WinferOS's own commands. Nothing in here
# belongs to one machine; user, keys, winferd and agents come from rootfs/usr/local/lib/winfer-os/setup.
#
#   sh base.sh           on a running Debian 13, as root (install.sh does this for servers)
#   sh base.sh --image   in the image's file tree, where nothing runs (image/build.sh)
#
# Running it again is safe, and is how a server gets a newer WinferOS.
set -eu

OS_VERSION="2.0"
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
# Some packages, Java's for one, link their man pages without asking whether there's a place for them.
for n in 1 2 3 4 5 6 7 8 9; do mkdir -p "/usr/share/man/man$n"; done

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
mkdir -p /etc/apt/keyrings
curl -fsSL --retry 3 https://deb.nodesource.com/gpgkey/nodesource.gpg.key -o /etc/apt/keyrings/nodesource.asc.new ||
  die "couldn't download NodeSource's key"
mv -f /etc/apt/keyrings/nodesource.asc.new /etc/apt/keyrings/nodesource.asc
chmod 0644 /etc/apt/keyrings/nodesource.asc
echo "deb [signed-by=/etc/apt/keyrings/nodesource.asc] https://deb.nodesource.com/node_24.x nodistro main" > /etc/apt/sources.list.d/nodesource.list
apt_get update
# Debian's own npm doesn't go with NodeSource's Node, which brings its own.
if dpkg-query -W npm >/dev/null 2>&1; then apt_get purge -y npm; fi
# shellcheck disable=SC2086
apt_get install -y $packages
apt-get clean
ln -sf /usr/bin/fdfind /usr/local/bin/fd
# pnpm and yarn in the version each project asks for.
corepack enable

# --- Commands that install themselves on first use ---

# /usr/games is the last folder in every PATH of Debian's (login, ssh, sudo's aside), so the real
# command wins as soon as it's there, and nobody's PATH needs changing.
lib=/usr/local/lib/winfer-os
mkdir -p /usr/games "$lib/rust"
# Rust's go to a folder of their own, from where on-demand runs them: links to the rustup beside them. A
# server may have them already.
ln -sfn /usr/bin/rustup "$lib/rust/rustup"
for name in cargo rustc rustdoc rustfmt cargo-clippy cargo-fmt; do
  [ -e "/usr/bin/$name" ] || dpkg-divert --quiet --local --no-rename --divert "$lib/rust/$name" --add "/usr/bin/$name"
done
find /usr/games -lname "$lib/on-demand" -delete
sed -n 's/^[^#:]*: *//p' "$lib/on-demand.list" | tr ' ' '\n' | while read -r name; do
  [ -z "$name" ] || [ -e "/usr/games/$name" ] || ln -s "$lib/on-demand" "/usr/games/$name"
done

# --- The rest of the settings ---

# winferd's processes get environment.d through systemd; ssh and sudo read this file instead.
touch /etc/environment
sed -n 's/^\([A-Za-z_]*\)=.*/&/p' /etc/environment.d/90-winfer-os.conf | while IFS= read -r line; do
  grep -q "^${line%%=*}=" /etc/environment || printf '%s\n' "$line" >> /etc/environment
done

# The guide for agents; one that somebody else put there stays.
MARK="Written by WinferOS"
mkdir -p /etc/claude-code
if [ ! -e /etc/claude-code/CLAUDE.md ] || grep -qF "$MARK" /etc/claude-code/CLAUDE.md; then
  install -m 0644 "$lib/AGENTS.md" /etc/claude-code/CLAUDE.md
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
mv -f /etc/os-release.new /etc/os-release # replaces the link; writing through it would change Debian's file
# Nobody reads greetings here.
: > /etc/motd
[ ! -d /etc/update-motd.d ] || find /etc/update-motd.d -type f -exec chmod -x {} +

# --- Services ---

grep -qxF 'include "/etc/nftables.d/*.nft"' /etc/nftables.conf || printf '\ninclude "/etc/nftables.d/*.nft"\n' >> /etc/nftables.conf
# Ours updates the system instead, once a day and without a Python process waiting for it.
[ "$IMAGE" = 1 ] || systemctl stop apt-daily.timer apt-daily-upgrade.timer 2>/dev/null || true
systemctl mask -q apt-daily.timer apt-daily-upgrade.timer
systemctl enable -q ssh nftables winfer-os-update.timer

if [ "$IMAGE" = 0 ]; then
  systemctl daemon-reload
  systemctl reset-failed apt-daily.timer apt-daily-upgrade.timer 2>/dev/null || true
  systemctl start winfer-os-update.timer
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
