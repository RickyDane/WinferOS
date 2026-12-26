#!/bin/sh
# Installs WinferOS, a machine of their own for coding agents: in a VM on this Mac, on a Debian 13
# server over SSH, or right here on Debian 13. winfer runs this for you: /os in a chat.
#
#   curl -fsSL https://github.com/RickyDane/WinferOS/releases/latest/download/install.sh | sh
#
# In a terminal it asks what it needs. Agents and scripts pass options instead:
#
#   … | sh -s -- --yes --json --pair '<link>'
#
# Where (default: --vm on a Mac, --here on Debian 13):
#   --vm                   a VM on this Mac (made with Lima, which it installs if missing)
#   --host <[user@]host>   a Debian 13 server you reach over SSH, as root or with sudo
#   --here                 this Debian 13 machine (as root or with sudo)
# What:
#   --name <name>          the machine's name, also in winfer (default for a VM: winfer-os)
#   --pair <link>          pair it with winfer (Settings → WinferConnect; valid for 10 minutes)
#   --agents <list>        claude, codex (default: claude,codex), or none
#   --cpus <n> --memory <GB> --disk <GB>
#                          the VM's size (default: all cores, a quarter of the memory but 2 to 8, 40;
#                          it only takes from the Mac what it uses)
#   --image <file|url>     start the VM from this disk image instead of the release's
#   --no-browser, --lan, --passwordless-sudo, --user <name>, --ssh-key <key|file>, --winferd-version <tag>
#                          see README.md
# How:
#   --yes                  don't ask, take the defaults
#   --json                 the result as one line of JSON on stdout; all else goes to stderr
#   --dry-run              only say what it would do
#   --pair-only <link>     only pair a machine that's set up already
#   --status               what the VM (--name), --host or this machine is and whether it's ready, as JSON
#   --remove               delete the VM --name and everything in it (needs --yes, or asks)
#
# Running it again on the same machine is safe: it updates WinferOS and applies changed options.
# Exit codes: 0 done, 1 failed, 2 wrong options, 3 needs --yes (nobody to ask).
set -eu

RELEASE="${WINFER_OS_VERSION:-}"
REPO="RickyDane/WinferOS"
MODE="" HOST="" NAME="" PAIR="" AGENTS="claude,codex" CPUS="" MEMORY="" DISK="" IMAGE=""
USER_NAME="agent" SSH_KEY="" WINFERD_VERSION="" BROWSER=1 LAN=0 NOPASSWD=0
YES=0 JSON=0 DRY=0 ACTION=install

say() { printf '%s\n' "$*" >&2; }
step() { say "${B}==>${R} $*"; }
json_text() { printf '%s' "$1" | tr '\n\t' '  ' | sed 's/\\/\\\\/g; s/"/\\"/g'; }
fail() { # <exit code> <message>
  say "error: $2"
  [ "$JSON" = 0 ] || printf '{"ok":false,"error":"%s"}\n' "$(json_text "$2")"
  exit "$1"
}
die() { fail 1 "$*"; }
C="" B="" D="" R=""
if [ -t 2 ]; then E="$(printf '\033')"; C="${E}[38;5;105m" B="${E}[1m" D="${E}[2m" R="${E}[0m"; fi

for arg in "$@"; do [ "$arg" != --json ] || JSON=1; done
while [ $# -gt 0 ]; do
  case "$1" in
    --host | --name | --pair | --pair-only | --agents | --cpus | --memory | --disk | --image | --user | --ssh-key | --winferd-version)
      [ $# -ge 2 ] || fail 2 "$1 needs a value" ;;
  esac
  case "$1" in
    --vm) MODE=vm; shift ;;
    --here) MODE=here; shift ;;
    --host) MODE=host; HOST="$2"; shift 2 ;;
    --name) NAME="$2"; shift 2 ;;
    --pair) PAIR="$2"; shift 2 ;;
    --pair-only) ACTION=pair; PAIR="$2"; shift 2 ;;
    --agents) AGENTS="$2"; shift 2 ;;
    --cpus) CPUS="$2"; shift 2 ;;
    --memory) MEMORY="$2"; shift 2 ;;
    --disk) DISK="$2"; shift 2 ;;
    --image) IMAGE="$2"; shift 2 ;;
    --user) USER_NAME="$2"; shift 2 ;;
    --ssh-key) SSH_KEY="$2"; shift 2 ;;
    --winferd-version) WINFERD_VERSION="$2"; shift 2 ;;
    --no-browser) BROWSER=0; shift ;;
    --lan) LAN=1; shift ;;
    --passwordless-sudo) NOPASSWD=1; shift ;;
    --yes | -y) YES=1; shift ;;
    --json) shift ;;
    --dry-run) DRY=1; shift ;;
    --status) ACTION=status; shift ;;
    --remove) ACTION=remove; shift ;;
    --help | -h) say "Options: https://github.com/$REPO#options"; exit 0 ;;
    *) fail 2 "unknown option: $1" ;;
  esac
done
for n in "$CPUS" "$MEMORY" "$DISK"; do
  case "$n" in *[!0-9]*) fail 2 "--cpus, --memory and --disk take whole numbers" ;; esac
done
[ -z "$DISK" ] || [ "$DISK" -ge 32 ] || fail 2 "--disk takes 32 or more; the VM only takes up what it uses"
if [ -n "$NAME" ]; then
  printf '%s' "$NAME" | grep -Eqx '[A-Za-z0-9][A-Za-z0-9-]{0,39}' || fail 2 "--name takes letters, digits and dashes"
fi
case "$HOST" in -*) fail 2 "not a host: $HOST" ;; esac

if [ -z "$MODE" ]; then
  case "$(uname -s)" in
    Darwin) MODE=vm ;;
    Linux) MODE=here ;;
    *) fail 2 "run this on macOS or Debian 13, or pass --host" ;;
  esac
fi
if [ "$MODE" = vm ]; then
  [ "$(uname -s)" = Darwin ] || fail 2 "--vm is for macOS; on Debian 13 use --here, for a server --host"
  [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 13 ] || die "the VM needs macOS 13 or newer"
  NAMED="$NAME"
  : "${NAME:=winfer-os}"
fi
case "$(uname -m)" in arm64 | aarch64) ARCH=arm64 LIMA_ARCH=aarch64 ;; *) ARCH=amd64 LIMA_ARCH=x86_64 ;; esac
TOOLS="$HOME/.local/share/winfer-os"
PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:$TOOLS/lima/bin"

# A person at a terminal gets asked; the script itself may come in through stdin.
ASK=0
if [ "$YES" = 0 ] && [ "$JSON" = 0 ] && [ -t 2 ] && (: < /dev/tty) 2>/dev/null; then ASK=1; fi
ask() { # <question> <default>
  printf '%s %s ' "$1" "${2:+${D}[$2]$R}" >&2
  IFS= read -r answer < /dev/tty || answer=""
  [ -n "$answer" ] || answer="$2"
}
sure() { # <question>: yes, or stop
  [ "$YES" = 0 ] || return 0
  [ "$ASK" = 1 ] || fail 3 "nothing done yet: pass --yes to go ahead"
  ask "$1" "y/N"
  case "$answer" in y | Y | yes) ;; *) say "Nothing changed."; exit 0 ;; esac
}

vm_exists() { command -v limactl >/dev/null 2>&1 && limactl list -q 2>/dev/null | grep -qxF "$NAME"; }
vm_status() { limactl list -f '{{.Status}}' "$NAME" 2>/dev/null; }
# Only a VM this script made: its settings begin with this line.
MARK="# WinferOS, made by its installer"
vm_ours() { limactl list -f '{{.Dir}}' "$NAME" 2>/dev/null | { read -r dir && grep -q "^$MARK" "$dir/lima.yaml"; }; }
in_vm() { limactl shell --workdir / "$NAME" "$@"; }

# Text for a shell on the other side.
quote() { printf "'%s' " "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }
# Runs a shell script as root on the machine; this script's stdin goes to it.
# shellcheck disable=SC2016,SC2029
as_root() {
  case "$MODE" in
    vm) in_vm sudo sh -c "$1" ;;
    host) ssh -o ConnectTimeout=15 "$HOST" 'if [ "$(id -u)" = 0 ]; then s=; else s="sudo -n"; fi; $s sh -c '"$(quote "$1")" ;;
    here) if [ "$(id -u)" = 0 ]; then sh -c "$1"; else sudo sh -c "$1"; fi ;;
  esac
}
status() { as_root "winfer-os" < /dev/null; }
reachable() { # or stop, saying why
  case "$MODE" in
    vm)
      vm_exists || die "there is no VM named $NAME"
      [ "$(vm_status)" = Running ] || die "the VM $NAME is stopped: limactl start $NAME" ;;
    host) as_root true < /dev/null 2>/dev/null || die "can't log in to $HOST with a key, or it asks for a sudo password: log in as root, or run this on the server" ;;
  esac
}
# A command of winferd's, as its user, from the settings that setup left there.
winferd() { # <command> [argument]
  as_root ". /etc/winfer-os.conf; h=\$(getent passwd \"\$USER_NAME\" | cut -d: -f6); cd /; runuser -u \"\$USER_NAME\" -- env HOME=\"\$h\" \"\$h/.local/bin/winferd\" $1 ${2:+$(quote "$2")}" < /dev/null
}
pair() {
  if out="$(winferd pair "$PAIR" 2>&1)"; then say "$out"; return 0; fi
  other="$(printf '%s\n' "$out" | sed -n 's/.*Already paired with \(.*\)\.$/\1/p' | head -n 1)"
  [ -n "$other" ] || { say "$out"; return 1; }
  # That winfer just made the link, so it's running. If it isn't connected, it has forgotten this machine.
  case "$(winferd status | grep -F "  $other (")" in *offline*) ;; *) return 0 ;; esac
  winferd unpair "$other" >&2 && winferd pair "$PAIR" >&2
}

# --- Everything but installing ---

case "$ACTION" in
  status) reachable; status; exit ;;
  pair)
    reachable
    pair || die "pairing failed: is the link older than 10 minutes, or used already?"
    [ "$JSON" = 0 ] || printf '{"ok":true,"status":%s}\n' "$(status)"
    exit 0 ;;
  remove)
    [ "$MODE" = vm ] || fail 2 "--remove deletes VMs only"
    vm_exists || die "there is no VM named $NAME"
    vm_ours || die "$NAME wasn't made by this installer; delete it with: limactl delete $NAME"
    sure "Delete the VM $NAME and everything in it? This can't be undone."
    limactl delete -f "$NAME" >&2
    [ "$JSON" = 0 ] || printf '{"ok":true,"removed":"%s"}\n' "$NAME"
    exit 0 ;;
esac

# --- What to do ---

say ""
say "  ${C}╭────╮╭─────╮$R"
say "  ${C}│    ││▂▅▃▇▄│$R   ${B}WinferOS$R"
say "  ${C}│ ❯_ │╰─────╯$R   A machine of their own for your coding agents"
say "  ${C}│    │╭─────╮$R"
say "  ${C}╰────╯╰─ ━━ ╯$R"
say ""

exists=0
case "$MODE" in
  vm)
    # Without a name: past VMs that aren't ours. A person gets offered one that's free.
    if [ -z "$NAMED" ]; then
      n=2
      while vm_exists && { [ "$ASK" = 1 ] || ! vm_ours; }; do NAME="winfer-os-$n"; n=$((n + 1)); done
    fi
    if vm_exists; then
      vm_ours || die "a VM named $NAME exists and wasn't made by this installer: take another name (--name)"
      exists=1
    fi
    if [ "$ASK" = 1 ] && [ "$exists" = 0 ]; then
      ask "Name of the machine?" "$NAME"
      printf '%s' "$answer" | grep -Eqx '[A-Za-z0-9][A-Za-z0-9-]{0,39}' || fail 2 "a name takes letters, digits and dashes"
      NAME="$answer"
      ! vm_exists || die "a VM named $NAME exists already: pass --name $NAME to set it up again"
    fi
    : "${CPUS:=$(sysctl -n hw.logicalcpu)}" "${DISK:=40}"
    if [ -z "$MEMORY" ]; then
      MEMORY=$(($(sysctl -n hw.memsize) / 4294967296))
      [ "$MEMORY" -ge 2 ] || MEMORY=2
      [ "$MEMORY" -le 8 ] || MEMORY=8
    fi
    if [ "$exists" = 1 ]; then what="update the VM $NAME"; else what="make the VM $NAME ($CPUS CPUs, $MEMORY GB memory, up to $DISK GB disk)"; fi ;;
  host) what="set up $HOST" ;;
  here) what="set up this machine" ;;
esac
if [ "$ASK" = 1 ] && [ -z "$PAIR" ]; then
  say "To use it from winfer, make a pair link there: Settings → WinferConnect."
  ask "Pair link? (Enter to do it later)" ""
  PAIR="$answer"
fi

say "This will $what:"
if [ "$MODE" = vm ] && ! command -v limactl >/dev/null 2>&1; then say "  - install Lima, which runs the VM"; fi
say "  - Debian 13 with winferd, agents: $AGENTS, Node 24, Python and search tools; the rest on first use"
say "  - SSH with keys only (password login is turned off), a firewall, daily updates"
[ -z "$PAIR" ] || say "  - pair it with winfer"
if [ "$DRY" = 1 ]; then
  [ "$JSON" = 0 ] || printf '{"ok":true,"dryRun":true,"plan":"%s"}\n' "$(json_text "$what")"
  exit 0
fi
sure "Go ahead?"
started="$(date +%s)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# --- Files of the release ---

if [ -n "$RELEASE" ]; then base="https://github.com/$REPO/releases/download/$RELEASE"; else base="https://github.com/$REPO/releases/latest/download"; fi
base="${WINFER_OS_BASE_URL:-$base}"
here="$(cd "$(dirname "$0")" 2>/dev/null && pwd)" || here=""
[ -n "$here" ] && [ -f "$here/os/base.sh" ] || here=""
sha256() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }
fetch() { curl -fsSL --retry 3 "$1" -o "$2" || die "couldn't download $1"; }
published() { fetch "$base/$1.sha256" "$tmp/$1.sha256"; cut -d' ' -f1 "$tmp/$1.sha256"; }

# Puts WinferOS on a Debian that runs already, or a newer one over an older.
put_os() {
  if [ -n "$here" ]; then
    # Without macOS's file attributes, which Linux's tar complains about.
    if [ "$(uname -s)" = Darwin ]; then COPYFILE_DISABLE=1 tar --no-xattrs -C "$here" -czf "$tmp/winfer-os.tar.gz" os; else tar -C "$here" -czf "$tmp/winfer-os.tar.gz" os; fi
  else
    step "Downloading WinferOS"
    fetch "$base/winfer-os.tar.gz" "$tmp/winfer-os.tar.gz"
    [ "$(sha256 "$tmp/winfer-os.tar.gz")" = "$(published winfer-os.tar.gz)" ] || die "checksum mismatch: not installing"
  fi
  # shellcheck disable=SC2016
  as_root 'set -e; d=$(mktemp -d); trap "rm -rf $d" EXIT; tar -xzf - --no-same-owner -C "$d"; sh "$d/os/base.sh"' < "$tmp/winfer-os.tar.gz" >&2 ||
    die "putting WinferOS on it failed; it's safe to run this again"
}

# --- Install ---

if [ "$MODE" = vm ]; then
  if ! command -v limactl >/dev/null 2>&1; then
    step "Installing Lima"
    if command -v brew >/dev/null 2>&1; then
      HOMEBREW_NO_AUTO_UPDATE=1 brew install --quiet lima >&2 || die "Homebrew couldn't install Lima"
    else
      lima=https://github.com/lima-vm/lima/releases
      tag="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$lima/latest" | sed 's|.*/v||')"
      file="lima-$tag-Darwin-$(uname -m).tar.gz"
      fetch "$lima/download/v$tag/$file" "$tmp/$file"
      fetch "$lima/download/v$tag/SHA256SUMS" "$tmp/lima.sums"
      [ "$(sha256 "$tmp/$file")" = "$(awk -v f="$file" '$2 == f || $2 == "*" f { print $1 }' "$tmp/lima.sums")" ] || die "Lima's checksum doesn't match"
      mkdir -p "$TOOLS/lima"
      tar -xzf "$tmp/$file" -C "$TOOLS/lima"
    fi
  fi
  if [ "$exists" = 0 ]; then
    image="winfer-os-$ARCH.qcow2"
    digest=""
    if [ -z "$IMAGE" ]; then
      IMAGE="$base/$image"
      digest="$(published "$image")"
    fi
    # Nothing of the Mac in the VM, and nothing of Lima's: no shared folders, forwarded ports or guest
    # agent ("plain"). The address of its own is one the Mac reaches it by.
    cat > "$tmp/lima.yaml" <<EOF
$MARK: https://github.com/$REPO
minimumLimaVersion: 2.0.0
vmType: vz
arch: $LIMA_ARCH
images:
- location: "$IMAGE"
  arch: $LIMA_ARCH${digest:+
  digest: "sha256:$digest"}
cpus: $CPUS
memory: ${MEMORY}GiB
disk: ${DISK}GiB
plain: true
mounts: []
containerd: {system: false, user: false}
networks:
- vzNAT: true
EOF
    step "Making the VM (downloads its disk the first time)"
    limactl start --tty=false --log-level=warn --name "$NAME" "$tmp/lima.yaml" >&2 ||
      die "couldn't start the VM; see: limactl list, and remove it with --remove"
  else
    if [ "$(vm_status)" != Running ]; then
      step "Starting the VM"
      limactl start --tty=false --log-level=warn "$NAME" >&2 || die "couldn't start the VM"
    fi
    step "Updating WinferOS"
    put_os
  fi
  : "${SSH_KEY:=$HOME/.lima/_config/user.pub}"
else
  reachable
  # A user made on the server needs a key; yours, unless you named one.
  if [ "$MODE" = host ] && [ -z "$SSH_KEY" ]; then
    for f in "$HOME/.ssh/id_ed25519.pub" "$HOME/.ssh/id_ecdsa.pub" "$HOME/.ssh/id_rsa.pub"; do
      [ ! -f "$f" ] || { SSH_KEY="$f"; break; }
    done
  fi
  step "Putting WinferOS on it"
  put_os
fi

if [ -n "$SSH_KEY" ] && [ -f "$SSH_KEY" ]; then SSH_KEY="$(cat "$SSH_KEY")"; fi
setup="/usr/local/lib/winfer-os/setup --user $(quote "$USER_NAME") --agents $(quote "$AGENTS")"
[ -z "$SSH_KEY" ] || setup="$setup --ssh-key $(quote "$SSH_KEY")"
[ -z "$NAME" ] || setup="$setup --name $(quote "$NAME")"
[ -z "$WINFERD_VERSION" ] || setup="$setup --winferd-version $(quote "$WINFERD_VERSION")"
[ "$BROWSER" = 1 ] || setup="$setup --no-browser"
[ "$LAN" = 0 ] || setup="$setup --lan"
[ "$NOPASSWD" = 0 ] || setup="$setup --passwordless-sudo"
as_root "$setup" < /dev/null >&2 || die "the setup failed; it's safe to run this again"
# Not a reason to call the whole install failed: the link may have run out by now.
paired=1
if [ -n "$PAIR" ]; then
  step "Pairing"
  pair || { paired=0; say "Pairing failed. Make a new link and pass it with --pair-only."; }
fi

# --- Result ---

result="$(status)" || die "winferd isn't running"
case "$MODE" in
  vm) address="$(in_vm ip -4 route get 1.1.1.1 < /dev/null | sed -n 's/.* src \([^ ]*\).*/\1/p')"; key="-i ~/.lima/_config/user " ;;
  host) address="${HOST#*@}" key="" ;;
  here) address="$(hostname -I | cut -d' ' -f1)" key="" ;;
esac
login="ssh $key$USER_NAME@$address"
seconds=$(($(date +%s) - started))
if [ "$JSON" = 1 ]; then
  printf '{"ok":true,"kind":"%s","address":"%s","ssh":"%s","seconds":%s,"pairingFailed":%s,"status":%s}\n' \
    "$MODE" "$address" "$(json_text "$login")" "$seconds" "$([ "$paired" = 1 ] && echo false || echo true)" "$result"
  exit 0
fi
say ""
say "${B}WinferOS is ready.$R $D($seconds s)$R"
say "  Log in     $login"
[ "$MODE" != vm ] || say "  Stop       limactl stop $NAME   $D(start again: limactl start $NAME)$R"
[ -n "$PAIR" ] || say "  Pair       winfer → Settings → WinferConnect, then there: winferd pair '<link>'"
[ "$AGENTS" = none ] || say "  Sign in    once, after logging in: $(printf '%s' "$AGENTS" | sed 's/,/, /g')"
